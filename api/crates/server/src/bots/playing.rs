//! What lets a bot into a voice channel, and what takes it out again
//! (`sdk/BOT-CONTRACT.md`, section 5, *Playing in a voice channel*). What it
//! does there is `voice/players`.
//!
//! A bot comes when a member calls it from the voice channel they sit in. The
//! worker answers an interaction with `voice.join`, and the instance decides:
//! the channel is the one the member who called sits in at that moment, so a
//! bot never names one, and everything is asked again in the write transaction
//! that enters the session:
//!
//! 1. the credential of the connection is still the application's, and the
//!    interaction is one of its own, pending or answered a minute ago at most
//!    (`unknown_interaction`);
//! 2. the installation may play: both its revision and the current one have
//!    [`PERMISSION`], and neither the operator nor a limit suspends it
//!    (`not_permitted`);
//! 3. the member sits in a voice channel of that server (`not_in_voice`), and
//!    holds there what it takes to be seated and speak (`not_permitted`); one a
//!    moderator moved where they could not go themselves calls nobody there.
//!
//! One bot plays in a channel, and an installation in one channel (`busy`).
//! Asked again for the channel it plays in, it is given the same session.
//!
//! What a session rests on is looked at again whenever it may have changed
//! ([`recheck`]). An installation whose owner accepted another revision or
//! operator meanwhile begins anew, so what is accepted counts from then on.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::{Map, Value};
use stellarr_messages::MessageKey;

use super::gateway;
use super::interactions::{self, State as Phase};
use super::sends::Standing;
use super::store::{self, Held};
use crate::http::ApiError;
use crate::messages::{trimmed, units};
use crate::permissions::audit::{self, AuditChange, AuditEvent};
use crate::permissions::privileges::CONNECT;
use crate::permissions::visibility::ChannelKind;
use crate::realtime::presence::PresenceTracker;
use crate::state::AppState;
use crate::values::{Id, Timestamp};
use crate::voice::players::{self, Claim, News, Orders, Reason, Who};
use crate::voice::rooms;

/// The permission a manifest asks for, and the name `ready.features` has for
/// the frames of this module.
pub const PERMISSION: &str = "voice.play";
/// The most UTF-16 units of what a bot says it plays.
const MAX_NOW_PLAYING: usize = 128;

/// `voice` of an invocation: where the member who called sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Seat {
    channel_id: Id,
}

/// The voice channel of the server that the member sits in now.
fn seat(
    db: &Connection,
    presence: Option<&PresenceTracker>,
    server: Id,
    user: Id,
) -> rusqlite::Result<Option<Seat>> {
    let Some(room) = presence.and_then(|presence| presence.voice_room_of(user)) else {
        return Ok(None);
    };
    Ok(is_voice_channel(db, server, room)?.then_some(Seat { channel_id: room }))
}

/// `voice` of an invocation: left out for a bot that may not play, so that it
/// is not told where a member sits, and null for a member who sits nowhere on
/// that server.
pub fn told(
    db: &Connection,
    state: &AppState,
    plays: bool,
    server: Id,
    user: Id,
) -> rusqlite::Result<Option<Option<Seat>>> {
    if !plays {
        return Ok(None);
    }
    let presence = state.realtime().map(|hub| hub.presence());
    seat(db, presence, server, user).map(Some)
}

fn is_voice_channel(db: &Connection, server: Id, room: Id) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS (SELECT 1 FROM \"Channels\" WHERE \"Id\" = ?1 AND \"ServerId\" = ?2 AND \"Kind\" = ?3)",
        params![room, server, ChannelKind::Voice],
        |row| row.get(0),
    )
}

/// A bot of a server, as an account of a voice channel names it.
pub struct Installed {
    pub id: Id,
    pub name: String,
}

/// The bot installed on the server that the account `author` stands for.
pub fn installed(db: &Connection, server: Id, author: Id) -> rusqlite::Result<Option<Installed>> {
    db.query_row(
        "SELECT n.\"Id\", u.\"DisplayName\" FROM \"BotInstallations\" n JOIN \"Users\" u ON u.\"Id\" = n.\"AuthorId\"
         WHERE n.\"ServerId\" = ?1 AND n.\"AuthorId\" = ?2",
        params![server, author],
        |row| {
            Ok(Installed {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        },
    )
    .optional()
}

/// A member's call that a bot may follow into a channel.
struct Call {
    invoker: Id,
    held: Held,
    room: Id,
}

/// Who asks to be let in, and for which interaction.
#[derive(Clone)]
struct Asked {
    app: Id,
    /// The hash of the credential its connection was let in with.
    hash: String,
    interaction: Id,
}

/// The checks of the module's text. The error is a code of `voice.error`.
fn call(db: &Connection, state: &AppState, asked: &Asked) -> Result<Result<Call, &'static str>, ApiError> {
    let now = Timestamp::now();
    let app = if store::credential_stands(db, asked.app, &asked.hash)? {
        store::find(db, asked.app)?
    } else {
        None
    };
    let row = interactions::find(db, asked.interaction)?.filter(|row| row.app == asked.app);
    let (Some(app), Some(row)) = (app, row) else {
        return Ok(Err("unknown_interaction"));
    };
    // A private message never grants access to the member's voice channel.
    if row.trigger == interactions::Trigger::Direct {
        return Ok(Err("not_permitted"));
    }
    let answered_until = row.ended_at.map(|ended| ended.plus(state.settings().bot_voice.call));
    let open = match row.state {
        Phase::Pending => now < row.expires_at,
        Phase::Answered => answered_until.is_some_and(|until| now < until),
        _ => false,
    };
    if !open {
        return Ok(Err("unknown_interaction"));
    }

    let Some(held) = store::held_by_id(db, app.id, row.installation)? else {
        return Ok(Err("not_permitted"));
    };
    if !Standing::of(db, &app, PERMISSION, now)?.may(db, &held)? {
        return Ok(Err("not_permitted"));
    }

    let presence = state.realtime().map(|hub| hub.presence());
    let (Some(presence), Some(seat)) = (presence, seat(db, presence, held.server, row.invoker)?) else {
        return Ok(Err("not_in_voice"));
    };
    let room = seat.channel_id;
    let access = rooms::access(db, presence, room, row.invoker)?;
    if !access.allowed {
        return Ok(Err("not_in_voice"));
    }
    let rights = rooms::held_in(db, &access, room, row.invoker)?;
    if !rights.views() || !rights.has(CONNECT) {
        return Ok(Err("not_permitted"));
    }
    Ok(Ok(Call {
        invoker: row.invoker,
        held,
        room,
    }))
}

/// Everything of an installation that its owner accepts.
fn accepted(held: &Held) -> String {
    format!("{}\n{}\n{}", held.version, held.operator_name, held.operator_url)
}

/// The text of `name` in a frame that has no members but `type`, `name` and
/// `also`.
fn member<'a>(fields: &'a Map<String, Value>, name: &str, also: Option<&str>) -> Option<&'a str> {
    let known = |key: &String| key == "type" || key == name || Some(key.as_str()) == also;
    fields.get(name).and_then(Value::as_str).filter(|_| fields.keys().all(known))
}

/// The worker of `app`, connected with the credential whose hash is `hash`,
/// asks to join with `voice.join`. None when the answer comes later: making the
/// source in the media server takes a moment, and the connection goes on
/// meanwhile.
pub async fn on_join(state: &AppState, app: Id, hash: &str, fields: &Map<String, Value>) -> Option<News> {
    let shown = fields.get("interactionId").and_then(Value::as_str).map(str::to_string);
    let refused = |code| Some(News::refused(shown.clone(), code));
    let Some(named) = member(fields, "interactionId", None) else {
        return refused("invalid_frame");
    };
    let Some(interaction) = Id::parse(named) else {
        return refused("unknown_interaction");
    };
    let asked = Asked {
        app,
        hash: hash.to_string(),
        interaction,
    };
    let (reading, asking) = (state.clone(), asked.clone());
    let found = state
        .database()
        .read(move |db| -> Result<_, ApiError> { call(db, &reading, &asking) })
        .await;
    let call = match found {
        Ok(Ok(call)) => call,
        Ok(Err(code)) => return refused(code),
        Err(error) => {
            tracing::error!("whether a bot may play could not be read: {error:?}");
            return refused("unavailable");
        }
    };

    let playing = state.voice().players();
    let installation = call.held.id;
    if let Err(wait) = playing.joins().try_acquire(installation) {
        return Some(News::Error {
            interaction_id: shown,
            session_id: None,
            code: "rate_limited",
            retry_after_ms: Some(u64::try_from(wait.as_millis()).unwrap_or(u64::MAX).saturating_add(1)),
        });
    }
    if let Some((session, room)) = playing.session_of(installation)
        && room == call.room
        && let Some(ticket) = playing.ticket(session)
    {
        return Some(News::Joined {
            interaction_id: named.to_string(),
            session_id: session,
            installation_id: installation,
            channel_id: room,
            ticket,
            listeners: state.realtime().map_or(0, |hub| hub.presence().voice_users(room).len()),
        });
    }
    let Some(claim) = players::claim(state, installation, call.room) else {
        return refused("busy");
    };
    let (state, named) = (state.clone(), named.to_string());
    tokio::spawn(async move {
        if let Err(code) = start(&state, &asked, call, claim, &named).await {
            gateway::send(&state, asked.app, &News::refused(Some(named), code));
        }
    });
    None
}

async fn start(
    state: &AppState,
    asked: &Asked,
    first: Call,
    claim: Claim,
    interaction: &str,
) -> Result<(), &'static str> {
    let Call { held, room, .. } = first;
    let feed = players::open(state, room, held.id, held.author).await.map_err(|error| {
        tracing::warn!("A bot could not play in a voice channel: {error}");
        "unavailable"
    })?;
    let session = Id::random();
    let (working, asking) = (state.clone(), asked.clone());
    let entered = state
        .database()
        .write(move |tx| -> Result<Result<(Claim, Who, Orders), &'static str>, ApiError> {
            let call = match call(tx, &working, &asking)? {
                Ok(call) if call.room == room => call,
                Ok(_) => return Ok(Err("not_in_voice")),
                Err(code) => return Ok(Err(code)),
            };
            note(tx, &working, &call)?;
            let who = Who {
                app: asking.app,
                installation: call.held.id,
                server: call.held.server,
                author: call.held.author,
                accepted: accepted(&call.held),
            };
            // Inside the transaction: whoever takes something away after it
            // finds the session.
            let orders = working.voice().players().admit(&claim, session, who.clone());
            Ok(Ok((claim, who, orders)))
        })
        .await;
    match entered {
        Ok(Ok((claim, who, orders))) => {
            players::begin(state.clone(), session, who, claim, feed, orders, interaction.to_string());
            Ok(())
        }
        Ok(Err(code)) => Err(code),
        Err(error) => {
            state.voice().players().end(session, Reason::Error);
            tracing::error!("a bot could not be let into a voice channel: {error:?}");
            Err("unavailable")
        }
    }
}

/// The line of the audit log: who called which bot to which channel, and never
/// what it plays.
fn note(tx: &Connection, state: &AppState, call: &Call) -> Result<(), ApiError> {
    let channel: String = tx.query_row(
        "SELECT \"Name\" FROM \"Channels\" WHERE \"Id\" = ?1",
        [call.room],
        |row| row.get(0),
    )?;
    let name = crate::instance::users::User::display_name(tx, call.held.author)?;
    let sentence = state
        .messages()
        .get(MessageKey::AuditBotPlaying, &[("name", &name), ("channel", &channel)])?;
    audit::record(
        tx,
        call.held.server,
        call.invoker,
        &AuditEvent {
            action: "bot.play".to_string(),
            sentence,
            target_type: Some("bot".to_string()),
            target_id: Some(call.held.id),
            target_name: Some(name),
            changes: vec![AuditChange {
                field: "channel".to_string(),
                to: Some(channel),
                ..AuditChange::default()
            }],
        },
    )?;
    Ok(())
}

/// The session a frame names, when it is one of the application's.
fn session_in(state: &AppState, app: Id, fields: &Map<String, Value>, also: Option<&str>) -> Session {
    let Some(named) = member(fields, "sessionId", also) else {
        return Session::Unreadable;
    };
    match Id::parse(named) {
        Some(id) if state.voice().players().is_of(id, app) => Session::Live(id),
        Some(id) => Session::Over(id),
        None => Session::Unreadable,
    }
}

enum Session {
    Live(Id),
    /// It ended, or was never one of the application's.
    Over(Id),
    Unreadable,
}

fn unreadable(fields: &Map<String, Value>) -> News {
    News::Error {
        interaction_id: None,
        session_id: fields.get("sessionId").and_then(Value::as_str).map(str::to_string),
        code: "invalid_frame",
        retry_after_ms: None,
    }
}

/// `voice.leave`. The session's task says `voice.left`; for one that is over it
/// is said again.
pub fn on_leave(state: &AppState, app: Id, fields: &Map<String, Value>) -> Option<News> {
    match session_in(state, app, fields, None) {
        Session::Live(id) if state.voice().players().end(id, Reason::Left) => None,
        Session::Live(session_id) | Session::Over(session_id) => Some(News::Left {
            session_id,
            reason: Reason::Left,
        }),
        Session::Unreadable => Some(unreadable(fields)),
    }
}

/// `voice.resume`: a worker that lost its sound connection asks for a ticket
/// to another, or is told that the session is over.
pub fn on_resume(state: &AppState, app: Id, fields: &Map<String, Value>) -> News {
    let over = |session_id| News::Left {
        session_id,
        reason: Reason::Error,
    };
    match session_in(state, app, fields, None) {
        Session::Live(session_id) => match state.voice().players().ticket(session_id) {
            Some(ticket) => News::Ticket { session_id, ticket },
            None => over(session_id),
        },
        Session::Over(session_id) => over(session_id),
        Session::Unreadable => unreadable(fields),
    }
}

/// `voice.now`: what the room is shown that the bot plays, or null. For a
/// session that is over it says nothing: the worker has been told that.
pub fn on_now(state: &AppState, app: Id, fields: &Map<String, Value>) -> Option<News> {
    let text = match fields.get("text") {
        Some(Value::Null) => Some(None),
        Some(Value::String(text)) => now_playing(text).map(Some),
        _ => None,
    };
    let (Some(text), session) = (text, session_in(state, app, fields, Some("text"))) else {
        return Some(unreadable(fields));
    };
    match session {
        Session::Live(id) => {
            state.voice().players().show(id, text);
            None
        }
        Session::Over(_) => None,
        Session::Unreadable => Some(unreadable(fields)),
    }
}

/// One line of plain text, trimmed.
fn now_playing(text: &str) -> Option<String> {
    let text = trimmed(text);
    let fits = (1..=MAX_NOW_PLAYING).contains(&units(text)) && !text.chars().any(char::is_control);
    fits.then(|| text.to_string())
}

/// Looks again at what the sessions of the application, or of all of them,
/// rest on, and ends those that no longer have it. Called after the commit of
/// whatever may have changed it.
pub fn recheck(state: &AppState, app: Option<Id>) {
    let sessions = state.voice().players().sessions(app);
    if sessions.is_empty() {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        let all: Vec<Id> = sessions.iter().map(|(id, ..)| *id).collect();
        let over = state
            .database()
            .read(move |db| -> Result<Vec<Id>, ApiError> {
                let mut over = Vec::new();
                for (id, who, room) in sessions {
                    if !stands(db, &who, room)? {
                        over.push(id);
                    }
                }
                Ok(over)
            })
            .await;
        // Not knowing is no reason to let a bot play on.
        let over = over.unwrap_or_else(|error| {
            tracing::error!("whether bots may still play could not be read: {error:?}");
            all
        });
        for id in over {
            state.voice().players().end(id, Reason::Revoked);
        }
    });
}

fn stands(db: &Connection, who: &Who, room: Id) -> Result<bool, ApiError> {
    let (Some(app), Some(held)) = (
        store::find(db, who.app)?,
        store::held_by_id(db, who.app, who.installation)?,
    ) else {
        return Ok(false);
    };
    Ok(accepted(&held) == who.accepted
        && is_voice_channel(db, who.server, room)?
        && Standing::of(db, &app, PERMISSION, Timestamp::now())?.may(db, &held)?)
}

/// Ends every session of an application whose credential or operator changed,
/// or that was disabled or removed.
pub fn end_all(state: &AppState, app: Id) {
    let players = state.voice().players();
    for (id, ..) in players.sessions(Some(app)) {
        players.end(id, Reason::Revoked);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_playing_is_one_line_of_up_to_128_units() {
        assert_eq!(now_playing(" Maya Fischer - Low Tide ").as_deref(), Some("Maya Fischer - Low Tide"));
        assert!(now_playing(&"a".repeat(128)).is_some());
        for bad in ["", "  ", "a\nb", "a\u{0}", &"a".repeat(129), &"😀".repeat(65)] {
            assert_eq!(now_playing(bad), None, "{bad:?}");
        }
    }
}
