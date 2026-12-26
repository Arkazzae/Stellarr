//! A message that calls a bot: one that names it as `@<id>`, or that replies to
//! one of its messages (`sdk/BOT-CONTRACT.md`, section 5, *Conversations*).
//!
//! [`consider`] is called by the route that posts a member's message, once the
//! message is stored and its channel has been told. Nothing else calls it, so
//! an edit, a scheduled message, a notice of the instance and whatever a
//! webhook or a bot posts call nobody. The rest runs in a task of its own: the
//! author's answer is on its way by then, and no fault here can refuse a message
//! or lose one.
//!
//! A message without a name and without a reply costs nothing. Another costs one
//! read, which ends at its first statement in a channel no bot was given. Only
//! when a bot is really meant is the single writer taken, and everything is
//! decided again there:
//!
//! 1. the message is still in the channel;
//! 2. its author may invoke there, and the bots are exposed there with
//!    `mentions.respond` (the checks of `commands`), at most [`MOST`] of them,
//!    the one replied to first and then by slug;
//! 3. for each, that its worker is there and answers, and the limits of
//!    `invoke`. A bot that fails one of these is not called, and the author
//!    alone is told [`endings::UNAVAILABLE`];
//! 4. the row, with 5 minutes to answer in. It takes no slow-mode time: the
//!    message has.
//!
//! After the commit each worker is sent `message.invoke`, once, and the channel
//! is told that the bot is writing (`typing`).
//!
//! A message written to a bot in private is considered by `private`, which calls
//! the bot the same way: [`take`] is points 3 and 4, and [`send`] what follows
//! the commit.
//!
//! Who `@name` is: the names are those `stellarr-mentions` reads. A name of a
//! member of the server is that member and a group's word is the group, so
//! neither calls a bot with the same slug.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::commands::{self, Exposed};
use super::endings::{self, Finished, Place};
use super::gateway::{self, Presence};
use super::interactions::{self, Acceptance, Interaction, Named, Trigger};
use super::invoke::{actor_id, limited};
use super::playing::{self, Seat};
use super::{hooks, store};
use crate::http::ApiError;
use crate::integrations::Kind;
use crate::messages::dto::MessageDto;
use crate::messages::mentions::is_group_name;
use crate::state::AppState;
use crate::values::{Id, Timestamp};

/// The most bots one message calls.
const MOST: usize = 3;

/// The frame a worker is sent for a message that called it, and nothing else:
/// what the message says is asked for (`reading`).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct MessageInvoke {
    #[serde(rename = "type")]
    kind: &'static str,
    interaction_id: Id,
    installation_id: Id,
    server_id: Id,
    /// Null for a message written in private.
    channel_id: Option<Id>,
    /// Left out for any other.
    #[serde(skip_serializing_if = "Option::is_none")]
    conversation_id: Option<Id>,
    message_id: Id,
    trigger: &'static str,
    actor_id: String,
    manifest_version: String,
    /// Where the author sits, for a bot that may play there and no other.
    #[serde(skip_serializing_if = "Option::is_none")]
    voice: Option<Option<Seat>>,
    expires_at: Timestamp,
    ttl_ms: u64,
}

/// A stored message, as far as it may call a bot.
#[derive(Debug, Clone)]
struct Message {
    id: Id,
    server: Id,
    channel: Id,
    author: Id,
    /// The names it mentions, upper-cased.
    names: Vec<String>,
    reply_to: Option<Id>,
}

/// An installation a message means, and how.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Meant {
    installation: Id,
    trigger: Trigger,
    /// Whether the message replies to it, whatever `trigger` says.
    replied: bool,
}

struct Accepted {
    row: Interaction,
    frame: MessageInvoke,
}

/// What the transaction came to, for [`send`].
#[derive(Default)]
pub(super) struct Called {
    accepted: Vec<Accepted>,
    unavailable: Vec<Finished>,
}

/// One bot called by one message.
#[derive(Clone, Copy)]
pub(super) struct Call {
    pub trigger: Trigger,
    pub message: Id,
    pub author: Id,
    /// The channel, or the conversation.
    pub place: Id,
}

/// Calls the bots that `message` means, if any, in a task of its own. The
/// message is stored and `author`'s own.
pub(crate) fn consider(state: &AppState, server: Id, author: Id, message: &MessageDto) {
    // A poll or the card of an event is no question to a bot.
    if message.poll.is_some() || message.event.is_some() || message.integration.is_some() {
        return;
    }
    let names: Vec<String> = if message.content.contains('@') {
        stellarr_mentions::extract_normalized_usernames(&message.content).into_iter().collect()
    } else {
        Vec::new()
    };
    let reply_to = message.reply_to.as_ref().map(|target| target.id);
    if names.is_empty() && reply_to.is_none() {
        return;
    }
    let message = Message {
        id: message.id,
        server,
        channel: message.channel_id,
        author,
        names,
        reply_to,
    };
    let state = state.clone();
    tokio::spawn(async move {
        let id = message.id;
        if let Err(error) = call(&state, message).await {
            tracing::error!("the bots that message {id} calls could not be called: {error:?}");
        }
    });
}

async fn call(state: &AppState, message: Message) -> Result<(), ApiError> {
    let author = message.author;
    let reading = message.clone();
    let meant = state
        .database()
        .read(move |db| -> Result<Vec<Meant>, ApiError> { Ok(meant(db, &reading)?) })
        .await?;
    if meant.is_empty() {
        return Ok(());
    }
    let working = state.clone();
    let called = state
        .database()
        .write(move |tx| -> Result<Called, ApiError> { accept(tx, &working, &message, &meant) })
        .await?;
    send(state, author, called);
    Ok(())
}

/// Sends the workers of the bots that were called their frames, and tells the
/// author of the message which could not be. After the commit.
pub(super) fn send(state: &AppState, author: Id, called: Called) {
    for Accepted { row, mut frame } in called.accepted {
        // As for a command: what the worker is told is the time that is left
        // now, and the breaker keeps the connection the frame went to.
        frame.ttl_ms = u64::try_from(Timestamp::now().until(row.expires_at).as_millis()).unwrap_or(0);
        if let Some(connection) = gateway::send_on(state, row.app, &frame) {
            state.bot_gateway().breaker().sent(row.app, row.id, connection);
        }
        state.bot_interactions_alarm().ring();
        state.bot_typing_alarm().ring();
    }
    for body in &called.unavailable {
        endings::tell(state, author, body);
    }
}

/// The bots given the message's channel that it means, the one it replies to
/// first and then by slug. Whether each may be called at all is asked later.
fn meant(db: &Connection, message: &Message) -> rusqlite::Result<Vec<Meant>> {
    // Every bot given the channel: the installation, its author row, its slug.
    let given: Vec<(Id, Id, String)> = db
        .prepare_cached(
            "SELECT n.\"Id\", n.\"AuthorId\", a.\"Slug\" FROM \"BotInstallationChannels\" c
             JOIN \"BotInstallations\" n ON n.\"Id\" = c.\"InstallationId\"
             JOIN \"BotApps\" a ON a.\"Id\" = n.\"AppId\"
             WHERE c.\"ChannelId\" = ?1 ORDER BY a.\"Slug\"",
        )?
        .query_map([message.channel], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    if given.is_empty() {
        return Ok(Vec::new());
    }
    let replied_to: Option<Id> = match message.reply_to {
        None => None,
        Some(target) => db
            .query_row(
                "SELECT \"AuthorId\" FROM \"Messages\" WHERE \"Id\" = ?1 AND \"ChannelId\" = ?2 AND \"IntegrationKind\" = ?3",
                params![target, message.channel, Kind::Bot.code()],
                |row| row.get(0),
            )
            .optional()?,
    };
    let mut meant = Vec::new();
    for (installation, author, slug) in given {
        let replied = replied_to == Some(author);
        let named = names(db, message, &slug)?;
        if named || replied {
            meant.push(Meant {
                installation,
                trigger: if named { Trigger::Mention } else { Trigger::Reply },
                replied,
            });
        }
    }
    meant.sort_by_key(|bot| !bot.replied);
    Ok(meant)
}

/// Whether the message names the bot. The reader of mentions takes a full stop
/// as part of a name, and a sentence often ends on one, so it is left out here,
/// as it is for a group's word. A slug holds none.
fn names(db: &Connection, message: &Message, slug: &str) -> rusqlite::Result<bool> {
    let slug = slug.to_ascii_uppercase();
    let Some(name) = message.names.iter().find(|name| name.trim_end_matches('.') == slug) else {
        return Ok(false);
    };
    if is_group_name(&slug) {
        return Ok(false);
    }
    let member: bool = db
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM \"Users\" u JOIN \"ServerMembers\" m ON m.\"UserId\" = u.\"Id\"
             WHERE m.\"ServerId\" = ?1 AND u.\"NormalizedUsername\" IN (?2, ?3))",
        )?
        .query_row(params![message.server, name, slug], |row| row.get(0))?;
    Ok(!member)
}

/// The decisions of the module's text, in the caller's write transaction.
fn accept(tx: &Connection, state: &AppState, message: &Message, meant: &[Meant]) -> Result<Called, ApiError> {
    let mut called = Called::default();
    let there: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM \"Messages\" WHERE \"Id\" = ?1 AND \"ChannelId\" = ?2)",
        params![message.id, message.channel],
        |row| row.get(0),
    )?;
    if !there {
        return Ok(called);
    }
    let Some(ground) = commands::ground(tx, message.author, message.server, message.channel)? else {
        return Ok(called);
    };
    if !ground.may_invoke {
        return Ok(called);
    }
    let now = Timestamp::now();
    let exposed = commands::exposed(tx, &ground, now)?;
    let bots = meant
        .iter()
        .filter_map(|meant| {
            let bot = exposed.iter().find(|bot| bot.installation.id == meant.installation)?;
            bot.mentions.then_some((meant, bot))
        })
        .take(MOST);
    for (meant, bot) in bots {
        let call = Call {
            trigger: meant.trigger,
            message: message.id,
            author: message.author,
            place: message.channel,
        };
        take(tx, state, bot, call, now, &mut called)?;
    }
    Ok(called)
}

/// Calls `bot`, which may be called, or finds that it is not available. In the
/// caller's write transaction.
pub(super) fn take(
    tx: &Connection,
    state: &AppState,
    bot: &Exposed,
    call: Call,
    now: Timestamp,
    called: &mut Called,
) -> Result<(), ApiError> {
    let id = Id::random();
    let (installation, server, app) = (bot.installation.id, bot.installation.server, bot.app.id);
    let place = Place::of(call.trigger, call.place);
    let free = gateway::presence(state, app) == Presence::Online
        && hooks::may_dispatch(state, app)
        && limited(tx, state, call.author, installation, app, now)?.is_none();
    if !free {
        called.unavailable.push(Finished {
            interaction_id: id,
            place,
            outcome: endings::UNAVAILABLE,
            message_id: None,
            reason: None,
            kind: call.trigger.word(),
            source_message_id: Some(call.message),
            installation_id: installation,
            bot: Some(Named {
                name: bot.pinned.name.clone(),
                slug: bot.app.slug.clone(),
                author_id: bot.installation.author,
            }),
        });
        return Ok(());
    }
    let window = state.settings().bot_dispatch.call_window;
    let expires_at = now.plus(window);
    interactions::insert(
        tx,
        &Acceptance {
            id,
            server,
            installation,
            app,
            channel: call.place,
            invoker: call.author,
            trigger: call.trigger,
            source_message: Some(call.message),
            request_id: &interactions::request_of_message(call.message),
            command: "",
            arguments_digest: "",
            accepted_at: now,
            expires_at,
            journal_seq: interactions::journal_mark(tx)?,
            wrote_post_time: None,
            replaced_post_time: None,
        },
    )?;
    state.bot_invocations().record(call.author);
    hooks::claim_trial(state, app, id, window);
    let row = interactions::find(tx, id)?
        .ok_or_else(|| ApiError::internal("an interaction was not found after it was stored"))?;
    called.accepted.push(Accepted {
        row,
        frame: MessageInvoke {
            kind: "message.invoke",
            interaction_id: id,
            installation_id: installation,
            server_id: server,
            channel_id: place.channel_id,
            conversation_id: place.conversation_id,
            message_id: call.message,
            trigger: call.trigger.word(),
            actor_id: actor_id(&store::actor_key(tx, installation)?, call.author),
            manifest_version: bot.pinned.version.clone(),
            voice: playing::told(tx, state, bot.plays, server, call.author)?,
            expires_at,
            ttl_ms: 0,
        },
    });
    Ok(())
}
