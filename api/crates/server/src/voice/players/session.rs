//! One bot that plays: the task that owns its connection to the media server
//! and its sound connection, from the moment it is let in to its end.
//!
//! The task keeps no time for the sound. It hands the media server what the
//! bot sends, up to ten seconds ahead, and the media server lets one packet go
//! every 20 ms. While those ten seconds are full the bot's connection is not
//! read, so the sender waits and nothing is refused or lost. What a bot does
//! with its connection cannot hold the task up either: what the task says is
//! written by a task of the connection's own, so an order of a moderator is
//! carried out at once whether or not the bot reads.

use std::time::Duration;

use bytes::{Bytes, BytesMut};
use serde::Serialize;
use stellarr_outbound::Upgraded;
use stellarr_websocket::{Event, MessageKind, Receiver, Sender, Upgrade, status};
use tokio::io::{AsyncReadExt, AsyncWriteExt, ReadHalf, WriteHalf};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, MissedTickBehavior, interval, timeout};

use super::sound::{Allowance, Command, Packets};
use super::{Claim, News, Order, Orders, Players, Reason, Who};
use crate::bots::gateway;
use crate::state::AppState;
use crate::values::Id;
use crate::voice::control::Unavailable;
use crate::voice::rooms::broadcast_snapshot;

/// The most packets and ends the media server holds for one source.
const MOST_HELD: u64 = 500;
/// How long one packet lasts.
const PACKET_MS: u64 = 20;

/// How often the task looks at the clock and at who listens.
const TICK: Duration = Duration::from_millis(200);
/// How often a bot is told how much it is ahead.
const BUFFER_EVERY: Duration = Duration::from_secs(1);
/// The room is shown at most one change of the bot in this time.
const SHOW_EVERY: Duration = Duration::from_secs(1);
/// A bot that has nothing to play for less than this is still shown playing.
const PAUSE_SHOWN: Duration = Duration::from_secs(1);
/// How long a write may take before the other end is taken to be gone.
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a close may wait for the bot's answer.
const CLOSE_GRACE: Duration = Duration::from_secs(3);

/// The close code of a sound connection whose session is over; the reason is
/// that of `voice.left`.
const OVER: u16 = 4000;
/// A newer sound connection of the same session took its place.
const SUPERSEDED: u16 = 4001;

// What the media server is written beside packets (`media/src/feed.rs`).
const END: [u8; 2] = [0xff, 1];
const FLUSH: [u8; 2] = [0xff, 2];
const PAUSE: [u8; 2] = [0xff, 3];
const RESUME: [u8; 2] = [0xff, 4];

/// How far the media server has come with what it was given.
#[derive(Debug, Clone, Copy, Default)]
struct Level {
    /// Packets and ends that were played or dropped.
    gone: u64,
    /// How many of them were ends.
    ended: u64,
}

/// A source in the media server. It is there as long as this is.
pub struct Feed {
    source: String,
    /// It began muted, as a moderator left the bot.
    muted: bool,
    writer: WriteHalf<Upgraded>,
    levels: watch::Receiver<Level>,
    reader: JoinHandle<()>,
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

/// Makes the source that the bot is to play in the room with.
pub async fn open(state: &AppState, room: Id, installation: Id, author: Id) -> Result<Feed, Unavailable> {
    let voice = state.voice();
    if !voice.plane().is_ready() {
        return Err(Unavailable::out_of_step());
    }
    let source = voice.control().create_source(room, author).await?;
    let connection = voice.control().connect_source(&source).await?;
    // Nobody can change this while the bot is in no room.
    let muted = voice.players().is_muted(installation);
    if muted {
        voice.control().mute_source(&source, true).await?;
    }
    let (reader, writer) = tokio::io::split(connection);
    let (told, levels) = watch::channel(Level::default());
    Ok(Feed {
        source,
        muted,
        writer,
        levels,
        reader: tokio::spawn(follow(reader, told)),
    })
}

/// Reads the levels until the media server is gone, which whoever waits for
/// the next one sees.
async fn follow(mut reader: ReadHalf<Upgraded>, told: watch::Sender<Level>) {
    while let (Ok(gone), Ok(ended)) = (reader.read_u64().await, reader.read_u64().await) {
        let _ = told.send(Level { gone, ended });
    }
}

/// The sound connection of a bot, as the session's task has it.
pub(super) struct Connection {
    /// One message at a time, so that a bot that is not listened to is not
    /// read either.
    heard: mpsc::Receiver<Heard>,
    said: mpsc::UnboundedSender<Said>,
}

struct Heard {
    kind: MessageKind,
    bytes: Bytes,
}

enum Said {
    Text(String),
    Close(u16, &'static str),
}

impl Connection {
    fn say<T: Serialize>(&self, message: &T) {
        if let Ok(text) = serde_json::to_string(message) {
            let _ = self.said.send(Said::Text(text));
        }
    }

    fn close(self, code: u16, reason: &'static str) {
        let _ = self.said.send(Said::Close(code, reason));
    }
}

/// Gives the session a connection that its ticket has opened.
pub fn connect(state: &AppState, id: Id, sender: Sender<Upgrade>, receiver: Receiver<Upgrade>) {
    let (queue, heard) = mpsc::channel(1);
    let (said, words) = mpsc::unbounded_channel();
    let reader = tokio::spawn(read(receiver, queue));
    tokio::spawn(write(sender, words, reader));
    let connection = Connection { heard, said };
    if let Err(late) = state.voice().players().hand_over(id, connection) {
        late.close(OVER, "error");
    }
}

async fn read(mut receiver: Receiver<Upgrade>, queue: mpsc::Sender<Heard>) {
    let mut message = BytesMut::new();
    // After an error or a close there is nothing more to read.
    while let Ok(event) = receiver.next().await {
        match event {
            Event::Data { kind, bytes, end } => {
                message.extend_from_slice(&bytes);
                if end {
                    // Nobody takes it once the connection is being closed, and
                    // then only the bot's own close is waited for.
                    let bytes = message.split().freeze();
                    let _ = queue.send(Heard { kind, bytes }).await;
                }
            }
            Event::Ping | Event::Pong => {}
            Event::Close(_) => return,
        }
    }
}

async fn write(
    sender: Sender<Upgrade>,
    mut words: mpsc::UnboundedReceiver<Said>,
    mut reader: JoinHandle<()>,
) {
    while let Some(said) = words.recv().await {
        let written = match said {
            Said::Text(text) => timeout(WRITE_TIMEOUT, sender.send_text(text.as_bytes())).await,
            Said::Close(code, reason) => {
                let _ = timeout(WRITE_TIMEOUT, sender.close(code, reason)).await;
                let _ = timeout(CLOSE_GRACE, &mut reader).await;
                break;
            }
        };
        if !matches!(written, Ok(Ok(()))) {
            break;
        }
    }
    reader.abort();
}

/// What the instance says on the sound connection.
#[derive(Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Told {
    /// How much sound waits to be played; how many packets and commands of the
    /// bot have been taken since the session began, so that a bot whose
    /// connection broke knows what to send again; and how many of its ends
    /// have been reached.
    Buffer { ms: u64, received: u64, ended: u64 },
    /// The sound before an `end` has been played, or dropped by a flush.
    Drained { ended: u64 },
}

/// What the bot's worker was last told of its session.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Place {
    room: Id,
    listeners: usize,
    muted: bool,
}

struct Session {
    state: AppState,
    id: Id,
    who: Who,
    place: Place,
    feed: Feed,
    level: Level,
    /// What the media server was given: packets and ends, and the ends alone.
    sent: u64,
    ends: u64,
    /// The packets and commands taken from the bot.
    received: u64,
    paused: bool,
    connection: Option<Connection>,
    allowance: Allowance,
    /// The rest of a message there was no room for.
    waiting: Option<Packets>,
    buffer_said: Instant,
    /// Whether the room is shown the bot playing, and since when it has had
    /// nothing to play while it is.
    playing: bool,
    quiet_since: Option<Instant>,
    /// Something of the bot changed that the room has not been shown.
    unseen: bool,
    shown: Instant,
    alone_since: Option<Instant>,
    worker_gone: Option<Instant>,
}

/// Starts the task of a session that [`Players::admit`] entered, and tells the
/// bot's worker that it has joined.
pub fn begin(state: AppState, id: Id, who: Who, claim: Claim, feed: Feed, orders: Orders, interaction: String) {
    let now = Instant::now();
    let session = Session {
        place: Place {
            room: claim.room,
            listeners: 0,
            muted: feed.muted,
        },
        id,
        who,
        feed,
        level: Level::default(),
        sent: 0,
        ends: 0,
        received: 0,
        paused: false,
        connection: None,
        allowance: Allowance::default(),
        waiting: None,
        buffer_said: now,
        playing: false,
        quiet_since: None,
        unseen: false,
        shown: now,
        alone_since: None,
        worker_gone: None,
        state,
    };
    // The session is in the list, which is what keeps others out now.
    drop(claim);
    tokio::spawn(session.run(orders.0, interaction));
}

/// The next message of the bot. For ever, when it has no connection.
async fn hear(connection: &mut Option<Connection>) -> Option<Heard> {
    match connection {
        Some(connection) => connection.heard.recv().await,
        None => std::future::pending().await,
    }
}

/// What the media server would not do for a source leaves nothing to go on
/// with: a bot that could not be muted is not heard either.
fn lost(error: &Unavailable) -> Reason {
    tracing::warn!("A bot stopped playing in a voice channel: {error}");
    Reason::Error
}

impl Session {
    fn players(&self) -> &Players {
        self.state.voice().players()
    }

    async fn run(mut self, mut orders: mpsc::UnboundedReceiver<Order>, interaction: String) {
        // None when what the session rests on was taken away meanwhile.
        let Some(ticket) = self.players().ticket(self.id) else {
            self.tell(&News::refused(Some(interaction), "not_permitted"));
            return;
        };
        if gateway::connection(&self.state, self.who.app).is_none() {
            self.worker_gone = Some(Instant::now());
        }
        self.place.listeners = self.listeners();
        self.tell(&News::Joined {
            interaction_id: interaction,
            session_id: self.id,
            installation_id: self.who.installation,
            channel_id: self.place.room,
            ticket,
            listeners: self.place.listeners,
        });
        if self.place.muted {
            self.tell_place();
        }
        self.broadcast(self.place.room);
        let reason = self.play(&mut orders).await;
        self.leave(reason);
        // A connection that was opened just now is told so too.
        orders.close();
        while let Ok(order) = orders.try_recv() {
            if let Order::Sound(connection) = order {
                connection.close(OVER, reason.word());
            }
        }
    }

    async fn play(&mut self, orders: &mut mpsc::UnboundedReceiver<Order>) -> Reason {
        let mut clock = interval(TICK);
        clock.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            let open = self.waiting.is_none() && self.held() < MOST_HELD;
            let done = tokio::select! {
                order = orders.recv() => match order {
                    Some(order) => self.on_order(order).await,
                    None => Err(Reason::Error),
                },
                told = self.feed.levels.changed() => match told {
                    Ok(()) => self.on_level().await,
                    Err(_) => Err(Reason::Error),
                },
                heard = hear(&mut self.connection), if open => match heard {
                    Some(heard) => self.on_message(heard).await,
                    None => {
                        self.connection = None;
                        Ok(())
                    }
                },
                _ = clock.tick() => self.on_tick(),
            };
            if let Err(reason) = done {
                return reason;
            }
        }
    }

    /// Ends the session for everybody. The media server ends the source with
    /// its connection, which goes with the task.
    fn leave(mut self, reason: Reason) {
        self.players().end(self.id, reason);
        if let Some(connection) = self.connection.take() {
            connection.close(OVER, reason.word());
        }
        self.tell(&News::Left {
            session_id: self.id,
            reason,
        });
        self.broadcast(self.place.room);
    }

    async fn on_order(&mut self, order: Order) -> Result<(), Reason> {
        match order {
            Order::Mute(muted) => {
                let control = self.state.voice().control();
                let done = control.mute_source(&self.feed.source, muted).await;
                done.map_err(|error| lost(&error))?;
                self.place.muted = muted;
                self.tell_place();
                self.broadcast(self.place.room);
            }
            Order::Move(room) => {
                let left = std::mem::replace(&mut self.place.room, room);
                self.broadcast(left);
                let control = self.state.voice().control();
                let done = control.move_source(&self.feed.source, room).await;
                done.map_err(|error| lost(&error))?;
                self.alone_since = None;
                self.place.listeners = self.listeners();
                self.tell_place();
                self.broadcast(room);
            }
            Order::Show => self.unseen = true,
            Order::Sound(connection) => {
                if let Some(old) = self.connection.replace(connection) {
                    old.close(SUPERSEDED, "superseded");
                }
                self.say_buffer();
            }
            Order::Worker(true) => {
                self.worker_gone = None;
                self.tell_place();
            }
            Order::Worker(false) => self.worker_gone = Some(Instant::now()),
            Order::End(reason) => return Err(reason),
        }
        Ok(())
    }

    async fn on_level(&mut self) -> Result<(), Reason> {
        let level = *self.feed.levels.borrow_and_update();
        let ended = level.ended > self.level.ended;
        self.level = level;
        if ended && let Some(connection) = &self.connection {
            connection.say(&Told::Drained { ended: level.ended });
        }
        self.pass_on().await?;
        self.say_buffer();
        Ok(())
    }

    async fn on_message(&mut self, heard: Heard) -> Result<(), Reason> {
        let refused = match heard.kind {
            MessageKind::Binary => match Packets::check(heard.bytes, &mut self.allowance) {
                Ok(packets) => {
                    self.received += packets.count() as u64;
                    self.waiting = Some(packets);
                    return self.pass_on().await;
                }
                Err(refused) => refused,
            },
            MessageKind::Text => match Command::read(&heard.bytes) {
                Ok(command) => return self.obey(command).await,
                Err(refused) => refused,
            },
        };
        if let Some(connection) = self.connection.take() {
            connection.close(status::PROTOCOL_ERROR, refused);
        }
        Ok(())
    }

    async fn obey(&mut self, command: Command) -> Result<(), Reason> {
        self.received += 1;
        let bytes = match command {
            Command::Flush => FLUSH,
            Command::Pause => {
                self.paused = true;
                PAUSE
            }
            Command::Resume => {
                self.paused = false;
                RESUME
            }
            Command::End => {
                self.sent += 1;
                self.ends += 1;
                END
            }
        };
        self.write(&bytes).await
    }

    /// Hands the media server as much of what waits as it has room for.
    async fn pass_on(&mut self) -> Result<(), Reason> {
        let room = MOST_HELD.saturating_sub(self.held());
        let Some(waiting) = &mut self.waiting else {
            return Ok(());
        };
        let (count, bytes) = waiting.take(room as usize);
        if waiting.count() == 0 {
            self.waiting = None;
        }
        if count == 0 {
            return Ok(());
        }
        self.sent += count as u64;
        self.write(&bytes).await
    }

    async fn write(&mut self, bytes: &[u8]) -> Result<(), Reason> {
        match timeout(WRITE_TIMEOUT, self.feed.writer.write_all(bytes)).await {
            Ok(Ok(())) => Ok(()),
            _ => Err(Reason::Error),
        }
    }

    fn on_tick(&mut self) -> Result<(), Reason> {
        let now = Instant::now();
        let timing = self.players().timing;

        let listeners = self.listeners();
        if listeners != self.place.listeners {
            self.place.listeners = listeners;
            self.tell_place();
        }
        if listeners > 0 {
            self.alone_since = None;
        } else if now - *self.alone_since.get_or_insert(now) >= timing.empty {
            return Err(Reason::Empty);
        }
        if self.worker_gone.is_some_and(|since| now - since >= timing.worker) {
            return Err(Reason::Error);
        }

        if self.sounds() {
            self.quiet_since = None;
            self.show_playing(true);
        } else if self.playing && now - *self.quiet_since.get_or_insert(now) >= PAUSE_SHOWN {
            self.show_playing(false);
        }
        if self.unseen && now - self.shown >= SHOW_EVERY {
            self.broadcast(self.place.room);
        }
        if now - self.buffer_said >= BUFFER_EVERY {
            self.say_buffer();
        }
        Ok(())
    }

    /// The packets and ends the media server has not come to.
    fn held(&self) -> u64 {
        self.sent.saturating_sub(self.level.gone)
    }

    /// How long the sound lasts that waits to be played.
    fn held_ms(&self) -> u64 {
        let ends = self.ends.saturating_sub(self.level.ended);
        let waiting = self.waiting.as_ref().map_or(0, Packets::count);
        (self.held().saturating_sub(ends) + waiting as u64) * PACKET_MS
    }

    fn sounds(&self) -> bool {
        !self.paused && self.held_ms() > 0
    }

    fn listeners(&self) -> usize {
        self.state
            .realtime()
            .map_or(0, |hub| hub.presence().voice_users(self.place.room).len())
    }

    fn say_buffer(&mut self) {
        self.buffer_said = Instant::now();
        if let Some(connection) = &self.connection {
            connection.say(&Told::Buffer {
                ms: self.held_ms(),
                received: self.received,
                ended: self.level.ended,
            });
        }
    }

    fn tell(&self, news: &News) {
        gateway::send(&self.state, self.who.app, news);
    }

    fn tell_place(&self) {
        self.tell(&News::State {
            session_id: self.id,
            installation_id: self.who.installation,
            channel_id: self.place.room,
            listeners: self.place.listeners,
            muted: self.place.muted,
        });
    }

    fn show_playing(&mut self, playing: bool) {
        if std::mem::replace(&mut self.playing, playing) != playing {
            self.players().set_playing(self.id, playing);
            self.unseen = true;
        }
    }

    /// Shows a room who is in it, in a task of its own: the names are read from
    /// the database, which the sound does not wait for.
    fn broadcast(&mut self, room: Id) {
        self.unseen = false;
        self.shown = Instant::now();
        let state = self.state.clone();
        tokio::spawn(async move {
            if let Err(error) = broadcast_snapshot(&state, room).await {
                tracing::warn!(%error, "a room was not told of the bot that plays there");
            }
        });
    }
}
