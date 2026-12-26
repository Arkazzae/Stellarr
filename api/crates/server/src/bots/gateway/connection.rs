//! One worker's connection, from the moment its upgrade is complete to its
//! end.
//!
//! Reading is a task of its own that hands whole messages over, because the
//! reader of the WebSocket crate must not be abandoned halfway through an
//! event (it may be writing a pong). The connection's task owns the writing
//! half and every timer: it listens to the reader, to what the rest of the
//! server asks of the connection (`Command`) and to the clock.

use bytes::{Bytes, BytesMut};
use serde::Serialize;
use stellarr_websocket::{Event, MessageKind, Receiver, Sender, Upgrade, status};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep_until, timeout};

use super::frames::{self, Incoming, Ping, Ready, Revisions, RevisionsChanged, Unreadable, Voice};
use super::lookup::{self, Standing};
use super::registry::{Admission, Command};
use super::{
    CLOSE_GRACE, CONVERSATIONS, DISABLED, GOING_AWAY, INTERNAL, MAX_WORKER_FRAME_BYTES, TOO_SOON, UNAUTHORIZED,
    WRITE_TIMEOUT,
};
use crate::bots::{playing, replies};
use crate::bots::sends::{self, Destinations, DestinationsChanged};
use crate::http::ApiError;
use crate::state::AppState;
use crate::values::{Id, Timestamp};

type Writer = Sender<Upgrade>;

/// What the reading task hands over.
enum Inbound {
    /// One whole text message.
    Message(Bytes),
    Binary,
    /// The peer closed, or the connection failed. The crate has already
    /// answered a close, and closed after a protocol fault.
    Ended,
}

async fn read(mut receiver: Receiver<Upgrade>, inbound: mpsc::Sender<Inbound>) {
    let mut message = BytesMut::new();
    let mut skipping = false;
    loop {
        match receiver.next().await {
            Ok(Event::Data { kind, bytes, end }) => {
                if skipping {
                    skipping = !end;
                    continue;
                }
                match kind {
                    MessageKind::Binary => {
                        let _ = inbound.send(Inbound::Binary).await;
                        skipping = !end;
                    }
                    MessageKind::Text => {
                        message.extend_from_slice(&bytes);
                        if end {
                            let _ = inbound.send(Inbound::Message(message.split().freeze())).await;
                        }
                    }
                }
            }
            // A protocol ping or pong counts for nothing: the liveness of the
            // contract is made of frames.
            Ok(Event::Ping | Event::Pong) => {}
            Ok(Event::Close(_)) | Err(_) => {
                let _ = inbound.send(Inbound::Ended).await;
                return;
            }
        }
    }
}

/// Closes a connection that is not let in (or is let out at once): the close
/// frame, then what the peer answers, for a moment.
pub(super) async fn refuse(sender: Writer, mut receiver: Receiver<Upgrade>, code: u16, reason: &str) {
    let _ = timeout(WRITE_TIMEOUT, sender.close(code, reason)).await;
    let _ = timeout(CLOSE_GRACE, async {
        while !matches!(receiver.next().await, Ok(Event::Close(_)) | Err(_)) {}
    })
    .await;
}

/// The place of a connection in the registry, given back when it ends however
/// it ends.
struct Registration {
    state: AppState,
    app: Id,
    id: u64,
    released: bool,
}

impl Registration {
    fn release(&mut self) {
        if !std::mem::replace(&mut self.released, true)
            && let Some(epoch) = self.state.bot_gateway().registry().release(self.app, self.id)
        {
            super::start_grace(self.state.clone(), self.app, epoch);
            self.state.voice().players().worker(self.app, false);
        }
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        self.release();
    }
}

/// How a connection ends.
enum Ending {
    /// We close, with this code and reason.
    Close(u16, &'static str),
    /// The peer is gone or went; nothing to say.
    Gone,
}

struct Connection {
    state: AppState,
    app: Id,
    /// The hash of the credential the connection was let in with.
    hash: String,
    writer: Writer,
    last_sent: Instant,
    /// What the worker was last told.
    revisions: Revisions,
    destinations: Destinations,
}

impl Connection {
    /// Writes one frame. False when it could not be written in time, which
    /// ends the connection.
    async fn write<T: Serialize>(&mut self, frame: &T) -> bool {
        let Ok(text) = serde_json::to_string(frame) else {
            return false;
        };
        self.write_text(text.as_bytes()).await
    }

    async fn write_text(&mut self, text: &[u8]) -> bool {
        let written = matches!(
            timeout(WRITE_TIMEOUT, self.writer.send_text(text)).await,
            Ok(Ok(()))
        );
        self.last_sent = Instant::now();
        written
    }

    async fn write_destinations(&mut self, frames: &[DestinationsChanged]) -> bool {
        for frame in frames {
            if !self.write(frame).await {
                return false;
            }
        }
        true
    }

    /// Reads the revisions and the destinations again and says so when either
    /// is not what the worker was last told.
    async fn tell_changes(&mut self) -> bool {
        let app = self.app;
        let fresh = self
            .state
            .database()
            .read(move |db| -> Result<_, ApiError> {
                let destinations = sends::destinations(db, app, Timestamp::now())?;
                Ok(lookup::revisions(db, app)?.map(|revisions| (revisions, destinations)))
            })
            .await;
        let (revisions, destinations) = match fresh {
            Ok(Some(fresh)) => fresh,
            Ok(None) => return true,
            Err(error) => {
                tracing::warn!("what a bot's worker is told could not be read: {error:?}");
                return true;
            }
        };
        if revisions != self.revisions {
            let sent = self
                .write(&RevisionsChanged {
                    kind: "revisions.changed",
                    revisions: &revisions,
                })
                .await;
            self.revisions = revisions;
            if !sent {
                return false;
            }
        }
        let news = sends::news(&self.destinations, &destinations);
        self.destinations = destinations;
        self.write_destinations(&news).await
    }

    async fn on_message(&mut self, bytes: &[u8]) -> Option<Ending> {
        let answer = match frames::parse(bytes) {
            Ok(Incoming::Pong) => None,
            Ok(Incoming::Reply(frame)) => replies::on_reply(&self.state, self.app, frame).await,
            Ok(Incoming::Decline(frame)) => {
                replies::on_decline(&self.state, self.app, frame).await
            }
            Ok(Incoming::Send(fields)) => {
                let answer = sends::on_send(&self.state, self.app, &self.hash, &fields).await;
                return match answer {
                    Some(answer) if !self.write(&answer).await => Some(Ending::Gone),
                    _ => None,
                };
            }
            Ok(Incoming::Voice(voice, fields)) => {
                let (state, app) = (&self.state, self.app);
                let answer = match voice {
                    Voice::Join => playing::on_join(state, app, &self.hash, &fields).await,
                    Voice::Leave => playing::on_leave(state, app, &fields),
                    Voice::Resume => Some(playing::on_resume(state, app, &fields)),
                    Voice::Now => playing::on_now(state, app, &fields),
                };
                return match answer {
                    Some(answer) if !self.write(&answer).await => Some(Ending::Gone),
                    _ => None,
                };
            }
            Err(Unreadable::Envelope) => {
                return Some(Ending::Close(
                    status::PROTOCOL_ERROR,
                    "expected a JSON object with a string type",
                ));
            }
            Err(Unreadable::UnknownType) => {
                return Some(Ending::Close(status::PROTOCOL_ERROR, "unknown frame type"));
            }
        };
        match answer {
            Some(answer) if !self.write(&answer).await => Some(Ending::Gone),
            _ => None,
        }
    }
}

/// Runs a worker's connection to its end. `hash` is the credential it
/// presented.
pub(super) async fn serve(
    state: AppState,
    app: Id,
    hash: String,
    sender: Writer,
    receiver: Receiver<Upgrade>,
) {
    let gateway = state.bot_gateway();
    let timing = *gateway.timing();

    // Register first and read afterwards: whatever changes from here on
    // reaches this connection as a command, and whatever changed before is
    // in what is read.
    let (id, mut commands, returned) = match gateway.registry().admit(app, timing.supersede_guard)
    {
        Admission::Admitted {
            id,
            commands,
            returned,
        } => (id, commands, returned),
        Admission::TooSoon => {
            return refuse(sender, receiver, TOO_SOON, "superseding too soon").await;
        }
    };
    let mut registration = Registration {
        state: state.clone(),
        app,
        id,
        released: false,
    };

    let settled = {
        let hash = hash.clone();
        let now = Timestamp::now();
        state
            .database()
            .write(move |tx| -> Result<_, ApiError> {
                let standing = lookup::settle(tx, app, &hash, now)?;
                if standing != Standing::Good {
                    return Ok((standing, None));
                }
                let Some(revisions) = lookup::revisions(tx, app)? else {
                    return Ok((Standing::Void, None));
                };
                let destinations = sends::destinations(tx, app, now)?;
                Ok((standing, Some((revisions, destinations, lookup::grace_days(tx)?))))
            })
            .await
    };
    let (revisions, destinations, grace_days) = match settled {
        // Rotated or disabled between the lookup and now: the change had no
        // connection to close yet.
        Ok((Standing::Void, _) | (Standing::Good, None)) => {
            return refuse(sender, receiver, UNAUTHORIZED, "unauthorized").await;
        }
        Ok((Standing::Disabled, _)) => return refuse(sender, receiver, DISABLED, "disabled").await,
        Ok((Standing::Good, Some(found))) => found,
        Err(error) => {
            tracing::warn!("a bot connection could not be settled: {error:?}");
            return refuse(sender, receiver, INTERNAL, "internal error").await;
        }
    };
    let instance = match gateway.instance(&state).await {
        Some(instance) => instance,
        None => return refuse(sender, receiver, INTERNAL, "internal error").await,
    };

    let (queue, mut inbound) = mpsc::channel(16);
    let mut reader: JoinHandle<()> = tokio::spawn(read(receiver, queue));
    let mut connection = Connection {
        state: state.clone(),
        app,
        hash,
        writer: sender,
        last_sent: Instant::now(),
        revisions,
        destinations,
    };

    let told = connection.revisions.clone();
    let ready = Ready {
        kind: "ready",
        instance_id: instance,
        app_id: app,
        server_time: Timestamp::now(),
        ping_interval_ms: u64::try_from(timing.ping.as_millis()).unwrap_or(u64::MAX),
        max_frame_bytes: MAX_WORKER_FRAME_BYTES,
        revision_grace_days: grace_days,
        revisions: &told,
        features: [sends::PERMISSION, CONVERSATIONS, playing::PERMISSION],
    };
    let whole = sends::whole(&connection.destinations);
    let greeted = connection.write(&ready).await && connection.write_destinations(&whole).await;
    let mut ending = if greeted {
        None
    } else {
        Some(Ending::Gone)
    };
    if ending.is_none() {
        state.voice().players().worker(app, true);
    }
    if ending.is_none() && returned {
        super::tell_servers(&state, app).await;
    }

    let mut last_heard = Instant::now();
    while ending.is_none() {
        let ping_at = connection.last_sent + timing.ping;
        let silent_at = last_heard + timing.silence;
        tokio::select! {
            command = commands.recv() => {
                ending = match command {
                    Some(Command::Frame(text)) => {
                        (!connection.write_text(text.as_bytes()).await).then_some(Ending::Gone)
                    }
                    Some(Command::Look) => {
                        (!connection.tell_changes().await).then_some(Ending::Gone)
                    }
                    Some(Command::Close(code, reason)) => Some(Ending::Close(code, reason)),
                    None => Some(Ending::Close(INTERNAL, "internal error")),
                };
            }
            message = inbound.recv() => {
                ending = match message {
                    Some(Inbound::Message(bytes)) => {
                        last_heard = Instant::now();
                        connection.on_message(&bytes).await
                    }
                    Some(Inbound::Binary) => Some(Ending::Close(
                        status::PROTOCOL_ERROR,
                        "binary messages are not accepted",
                    )),
                    Some(Inbound::Ended) | None => Some(Ending::Gone),
                };
            }
            () = sleep_until(ping_at) => {
                ending = (!connection.write(&Ping { kind: "ping" }).await).then_some(Ending::Gone);
            }
            () = sleep_until(silent_at) => {
                ending = Some(Ending::Close(GOING_AWAY, "no frame for too long"));
            }
        }
    }

    if let Some(Ending::Close(code, reason)) = ending {
        let _ = timeout(WRITE_TIMEOUT, connection.writer.close(code, reason)).await;
        registration.release();
        // The peer's answer to the close ends the reader.
        drop(inbound);
        let _ = timeout(CLOSE_GRACE, &mut reader).await;
    }
    reader.abort();
}
