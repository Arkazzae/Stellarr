//! The bots that play in voice channels (`sdk/BOT-CONTRACT.md`, section 5,
//! *Playing in a voice channel*).
//!
//! A bot plays and hears nothing. It has no seat: the presence tracker knows
//! nothing of it, so whatever counts the people in a room, for the user limit,
//! an event or the end of a call, counts people. What lists them, the
//! occupancy of a room and the bootstrap, adds the bot from here. In the media
//! server it is a source and not a session, so there is nothing it could be
//! sent.
//!
//! [`Players`] is who plays where, behind a `std` mutex that is never held
//! across an await, so that the hooks of the catalog, which are not async, can
//! end a session at once: a session that is out of it is over, whatever its
//! task still has to do. The task is in [`session`], and what a bot may send it
//! in [`sound`]. Whether a bot may play at all is decided elsewhere
//! (`bots/playing.rs`).

mod session;
mod sound;

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde::Serialize;
use tokio::sync::mpsc;
use tokio::time::Instant;

pub use self::session::{Feed, begin, connect, open};
pub use self::sound::MAX_MESSAGE_BYTES;
use crate::auth::tokens;
use crate::http::WindowLimiter;
use crate::settings::BotVoiceTiming;
use crate::state::AppState;
use crate::values::Id;

/// How often one installation may ask to join in [`JOIN_WINDOW`].
const JOINS: u32 = 10;
const JOIN_WINDOW: Duration = Duration::from_secs(60);

/// Whose session it is.
#[derive(Debug, Clone)]
pub struct Who {
    pub app: Id,
    pub installation: Id,
    pub server: Id,
    /// The account the bot is shown as.
    pub author: Id,
    /// What the installation's owner had accepted when the session began. Only
    /// `bots/playing.rs` reads it, to tell whether that has changed.
    pub accepted: String,
}

/// Why a session ended, as `voice.left` says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The bot left.
    Left,
    /// A moderator removed it.
    Kicked,
    /// Nobody was there to listen for two minutes.
    Empty,
    /// It may no longer play there.
    Revoked,
    /// The media server or the bot's own worker was gone.
    Error,
}

impl Reason {
    fn word(self) -> &'static str {
        match self {
            Reason::Left => "left",
            Reason::Kicked => "kicked",
            Reason::Empty => "empty",
            Reason::Revoked => "revoked",
            Reason::Error => "error",
        }
    }
}

impl Serialize for Reason {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.word())
    }
}

/// The frames of the instance about a session.
#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all_fields = "camelCase")]
pub enum News {
    #[serde(rename = "voice.joined")]
    Joined {
        interaction_id: String,
        session_id: Id,
        installation_id: Id,
        channel_id: Id,
        ticket: String,
        listeners: usize,
    },
    /// The answer to a `voice.join` that is refused, or to a `voice.now` that
    /// cannot be shown.
    #[serde(rename = "voice.error")]
    Error {
        interaction_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        session_id: Option<String>,
        code: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        retry_after_ms: Option<u64>,
    },
    #[serde(rename = "voice.ticket")]
    Ticket { session_id: Id, ticket: String },
    #[serde(rename = "voice.state")]
    State {
        session_id: Id,
        installation_id: Id,
        channel_id: Id,
        listeners: usize,
        muted: bool,
    },
    #[serde(rename = "voice.left")]
    Left { session_id: Id, reason: Reason },
}

impl News {
    pub fn refused(interaction_id: Option<String>, code: &'static str) -> News {
        News::Error {
            interaction_id,
            session_id: None,
            code,
            retry_after_ms: None,
        }
    }
}

/// What the task of a session is asked from outside.
enum Order {
    Mute(bool),
    Move(Id),
    /// What the room is shown of the bot changed.
    Show,
    /// The bot opened its sound connection.
    Sound(session::Connection),
    /// The connection of the bot's worker to the gateway is there again, or
    /// is not.
    Worker(bool),
    End(Reason),
}

/// The orders of one session, for its task.
pub struct Orders(mpsc::UnboundedReceiver<Order>);

struct Player {
    who: Who,
    room: Id,
    playing: bool,
    now_playing: Option<String>,
    /// The hash of the ticket that opens the sound connection, and until when.
    ticket: Option<(String, Instant)>,
    orders: mpsc::UnboundedSender<Order>,
}

#[derive(Default)]
struct State {
    players: HashMap<Id, Player>,
    /// The installations and rooms of sessions that are about to begin.
    claims: Vec<(Id, Id)>,
    /// The installations a moderator muted, which they stay until a moderator
    /// lets them be heard again, in whatever session.
    muted: HashSet<Id>,
}

impl State {
    fn taken(&self, installation: Id, room: Id, but: Option<Id>) -> bool {
        self.claims.iter().any(|(who, place)| *who == installation || *place == room)
            || self
                .players
                .iter()
                .filter(|(id, _)| Some(**id) != but)
                .any(|(_, player)| player.who.installation == installation || player.room == room)
    }

    fn at(&mut self, room: Id, author: Id) -> Option<(Id, &mut Player)> {
        self.players
            .iter_mut()
            .find(|(_, player)| player.room == room && player.who.author == author)
            .map(|(id, player)| (*id, player))
    }
}

/// A bot as the lists of a room show it.
pub struct Listed {
    pub author: Id,
    pub muted: bool,
    pub playing: bool,
    pub now_playing: Option<String>,
}

/// What came of moving a bot to another room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moved {
    Done,
    /// It was not in the room it was to be moved from.
    NotThere,
    /// Another bot plays where it was to go.
    Taken,
}

pub struct Players {
    state: Mutex<State>,
    joins: WindowLimiter<Id>,
    timing: BotVoiceTiming,
}

/// An installation and a room that no other session can have while a session is
/// being made for them. Given back when it is dropped.
pub struct Claim {
    state: AppState,
    installation: Id,
    room: Id,
}

impl Drop for Claim {
    fn drop(&mut self) {
        let mine = (self.installation, self.room);
        self.state.voice().players().lock().claims.retain(|claim| *claim != mine);
    }
}

/// Claims the room for the installation. None when a bot plays in the room or
/// the installation plays anywhere.
pub fn claim(state: &AppState, installation: Id, room: Id) -> Option<Claim> {
    let mut held = state.voice().players().lock();
    if held.taken(installation, room, None) {
        return None;
    }
    held.claims.push((installation, room));
    Some(Claim {
        state: state.clone(),
        installation,
        room,
    })
}

impl Players {
    pub fn new(timing: BotVoiceTiming) -> Players {
        Players {
            state: Mutex::default(),
            joins: WindowLimiter::new(JOINS, JOIN_WINDOW),
            timing,
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// How often each installation has asked to join lately.
    pub fn joins(&self) -> &WindowLimiter<Id> {
        &self.joins
    }

    /// Enters the session `id` in the claimed room. From here on whatever
    /// takes away what it rests on finds it. [`begin`] starts its task.
    pub fn admit(&self, claim: &Claim, id: Id, who: Who) -> Orders {
        let (orders, receiver) = mpsc::unbounded_channel();
        self.lock().players.insert(
            id,
            Player {
                who,
                room: claim.room,
                playing: false,
                now_playing: None,
                ticket: None,
                orders,
            },
        );
        Orders(receiver)
    }

    /// The bot in the room, for whoever lists who is there.
    pub fn in_room(&self, room: Id) -> Option<Listed> {
        let state = self.lock();
        let player = state.players.values().find(|player| player.room == room)?;
        Some(Listed {
            author: player.who.author,
            muted: state.muted.contains(&player.who.installation),
            playing: player.playing,
            now_playing: player.now_playing.clone(),
        })
    }

    /// Whether the bot `author` plays in the room.
    pub fn is_at(&self, room: Id, author: Id) -> bool {
        self.lock().at(room, author).is_some()
    }

    /// The session of an installation, and its room.
    pub fn session_of(&self, installation: Id) -> Option<(Id, Id)> {
        self.lock()
            .players
            .iter()
            .find(|(_, player)| player.who.installation == installation)
            .map(|(id, player)| (*id, player.room))
    }

    /// Whether the session is one of the application's.
    pub fn is_of(&self, id: Id, app: Id) -> bool {
        self.lock().players.get(&id).is_some_and(|player| player.who.app == app)
    }

    /// Every session of the application, or of all of them, with its room.
    pub fn sessions(&self, app: Option<Id>) -> Vec<(Id, Who, Id)> {
        self.lock()
            .players
            .iter()
            .filter(|(_, player)| app.is_none_or(|app| player.who.app == app))
            .map(|(id, player)| (*id, player.who.clone(), player.room))
            .collect()
    }

    /// Makes the ticket that opens the sound connection of the session, in
    /// place of the one before.
    pub fn ticket(&self, id: Id) -> Option<String> {
        let token = tokens::random(32);
        let until = Instant::now() + self.timing.ticket;
        self.lock().players.get_mut(&id)?.ticket = Some((tokens::hash(&token), until));
        Some(token)
    }

    /// The session a ticket is for. It opens one connection.
    pub fn redeem(&self, token: &str) -> Option<Id> {
        let hash = tokens::hash(token);
        let mut state = self.lock();
        let (id, player) = state
            .players
            .iter_mut()
            .find(|(_, player)| player.ticket.as_ref().is_some_and(|(held, _)| *held == hash))?;
        let (_, until) = player.ticket.take()?;
        (Instant::now() < until).then_some(*id)
    }

    /// Says what the bot plays, or that it does not say.
    pub fn show(&self, id: Id, now_playing: Option<String>) {
        if let Some(player) = self.lock().players.get_mut(&id)
            && player.now_playing != now_playing
        {
            player.now_playing = now_playing;
            let _ = player.orders.send(Order::Show);
        }
    }

    /// Mutes the bot `author` in the room for everybody, or lets it be heard.
    /// False when it is not there.
    pub fn mute(&self, room: Id, author: Id, muted: bool) -> bool {
        let mut state = self.lock();
        let Some((_, player)) = state.at(room, author) else {
            return false;
        };
        let _ = player.orders.send(Order::Mute(muted));
        let installation = player.who.installation;
        if muted {
            state.muted.insert(installation);
        } else {
            state.muted.remove(&installation);
        }
        true
    }

    /// Moves the bot `author` from one room to another.
    pub fn relocate(&self, from: Id, author: Id, to: Id) -> Moved {
        let mut state = self.lock();
        let Some((id, player)) = state.at(from, author) else {
            return Moved::NotThere;
        };
        let installation = player.who.installation;
        if state.taken(installation, to, Some(id)) {
            return Moved::Taken;
        }
        if let Some(player) = state.players.get_mut(&id) {
            player.room = to;
            let _ = player.orders.send(Order::Move(to));
        }
        Moved::Done
    }

    /// Removes the bot `author` from the room. False when it is not there.
    pub fn kick(&self, room: Id, author: Id) -> bool {
        let id = self.lock().at(room, author).map(|(id, _)| id);
        id.is_some_and(|id| self.end(id, Reason::Kicked))
    }

    /// Ends the session: it is in no list any more when this returns. False
    /// when it had ended.
    pub fn end(&self, id: Id, reason: Reason) -> bool {
        match self.lock().players.remove(&id) {
            Some(player) => {
                let _ = player.orders.send(Order::End(reason));
                true
            }
            None => false,
        }
    }

    /// Tells the sessions of the application whether its worker is there.
    pub fn worker(&self, app: Id, there: bool) {
        for player in self.lock().players.values().filter(|player| player.who.app == app) {
            let _ = player.orders.send(Order::Worker(there));
        }
    }

    fn set_playing(&self, id: Id, playing: bool) {
        if let Some(player) = self.lock().players.get_mut(&id) {
            player.playing = playing;
        }
    }

    fn is_muted(&self, installation: Id) -> bool {
        self.lock().muted.contains(&installation)
    }

    /// Hands the session's task the connection; it comes back when the session
    /// has ended.
    fn hand_over(&self, id: Id, connection: session::Connection) -> Result<(), session::Connection> {
        let state = self.lock();
        let Some(player) = state.players.get(&id) else {
            return Err(connection);
        };
        player.orders.send(Order::Sound(connection)).map_err(|refused| match refused.0 {
            Order::Sound(connection) => connection,
            _ => unreachable!("the order that was sent comes back"),
        })
    }
}
