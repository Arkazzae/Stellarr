//! A member's private conversation with a bot (`sdk/BOT-CONTRACT.md`, section 5,
//! *In private*): a conversation of two people, the member and the
//! installation's author row, in which every message of the member calls the
//! bot.
//!
//! The rest of the server asks here whether somebody in a conversation is a bot
//! ([`is_bot`]), and whether that bot is available to a member ([`available`]):
//! its installation is active, whatever channels it has, both revisions ask for
//! `direct.respond`, the member belongs to its server, and neither has blocked
//! the other. Whether its worker is there is not part of that.
//!
//! [`consider`] calls the bot. It runs after every message the member sends
//! there, a scheduled one too, and again when a call there has ended. One call
//! of a conversation is pending at a time, so in the transaction that would
//! accept one:
//!
//! 1. nothing is called while one is pending;
//! 2. what calls is the member's newest message, unless it called before. The
//!    ones since the last call are in what the bot reads.
//!
//! The rest is as for a mention (`calls`). In the row of the interaction the
//! channel is the conversation and the server that of the installation.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::calls::{self, Call, Called};
use super::catalog::Party;
use super::commands::{self, Exposed};
use super::interactions::{self, Trigger};
use super::manifest::DIRECT;
use super::{hooks, store};
use crate::database::DbError;
use crate::http::ApiError;
use crate::integrations::Kind;
use crate::permissions::membership::is_member;
use crate::scheduled::store::author_may_post;
use crate::social;
use crate::state::AppState;
use crate::values::{Id, Timestamp, json_ids};

/// Whether `user` is the author row of a bot, installed or not any more.
pub fn is_bot(db: &Connection, user: Id) -> rusqlite::Result<bool> {
    db.prepare_cached("SELECT EXISTS (SELECT 1 FROM \"IntegrationAuthors\" WHERE \"UserId\" = ?1 AND \"Kind\" = ?2)")?
        .query_row(params![user, Kind::Bot.code()], |row| row.get(0))
}

/// The bot behind `author`, when `member` may write to it in private and be
/// answered. It has no command there, and reads the whole conversation.
pub(super) fn open_to(
    db: &Connection,
    author: Id,
    member: Id,
    now: Timestamp,
) -> Result<Option<Exposed>, ApiError> {
    let Some(installation) = store::held_by_author(db, author)? else {
        return Ok(None);
    };
    if !is_member(db, installation.server, member)? || social::is_blocked(db, member, author)? {
        return Ok(None);
    }
    let Some(app) = store::find(db, installation.app)? else {
        return Ok(None);
    };
    let revisions = commands::active(db, &installation, &app, true, store::grace(db)?, now)?;
    Ok(revisions
        .filter(|(pinned, current)| pinned.may(DIRECT) && current.may(DIRECT))
        .map(|(pinned, _)| Exposed {
            installation,
            app,
            pinned,
            commands: Vec::new(),
            mentions: false,
            history: true,
            plays: false,
        }))
}

/// Whether `member` may open a conversation with the bot behind `author` and
/// write in it now.
pub fn available(db: &Connection, author: Id, member: Id) -> Result<bool, ApiError> {
    Ok(open_to(db, author, member, Timestamp::now())?.is_some())
}

/// The bot a member has a conversation with, in the state of the friends
/// screen.
#[derive(Debug, Serialize)]
pub struct Peer {
    slug: String,
    /// Who runs it: the operator the server's owner accepted last.
    operator: Party,
    available: bool,
}

/// What a conversation of `member` with `peer` says of the bot that `peer` is;
/// none for a person.
pub fn peer(db: &Connection, peer: Id, member: Id) -> Result<Option<Peer>, ApiError> {
    let described: Option<(Option<String>, Option<String>, Option<String>)> = db
        .prepare_cached(
            "SELECT \"Slug\", \"OperatorName\", \"OperatorUrl\" FROM \"IntegrationAuthors\" WHERE \"UserId\" = ?1 AND \"Kind\" = ?2",
        )?
        .query_row(params![peer, Kind::Bot.code()], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .optional()?;
    let Some((slug, name, url)) = described else {
        return Ok(None);
    };
    Ok(Some(Peer {
        slug: slug.unwrap_or_default(),
        operator: Party {
            name: name.unwrap_or_default(),
            url: url.unwrap_or_default(),
        },
        available: available(db, peer, member)?,
    }))
}

/// The member and the bot of a conversation, when one of its two is a bot.
fn parties(db: &Connection, conversation: Id) -> rusqlite::Result<Option<(Id, Id)>> {
    db.prepare_cached(
        "SELECT CASE WHEN a.\"UserId\" = c.\"UserAId\" THEN c.\"UserBId\" ELSE c.\"UserAId\" END, a.\"UserId\"
         FROM \"DirectConversations\" c
         JOIN \"IntegrationAuthors\" a ON a.\"UserId\" IN (c.\"UserAId\", c.\"UserBId\") AND a.\"Kind\" = ?2
         WHERE c.\"Id\" = ?1",
    )?
    .query_row(params![conversation, Kind::Bot.code()], |row| Ok((row.get(0)?, row.get(1)?)))
    .optional()
}

/// The member of the conversation and its bot, while the bot may answer them
/// there: what a call, a read and an answer ask alike.
pub(super) fn standing(
    db: &Connection,
    conversation: Id,
    now: Timestamp,
) -> Result<Option<(Id, Exposed)>, ApiError> {
    let Some((member, author)) = parties(db, conversation)? else {
        return Ok(None);
    };
    if !author_may_post(db, member)? {
        return Ok(None);
    }
    Ok(open_to(db, author, member, now)?.map(|bot| (member, bot)))
}

/// Calls the bot of the conversation if the member has written something no
/// call was for, in a task of its own. `posted` is the message just stored;
/// without one, a call there has ended.
pub(crate) fn consider(state: &AppState, conversation: Id, posted: Option<Id>) {
    let state = state.clone();
    tokio::spawn(async move {
        let working = state.clone();
        let called = state
            .database()
            .write(move |tx| -> Result<_, ApiError> { accept(tx, &working, conversation, posted) })
            .await;
        match called {
            Ok(Some((member, called))) => calls::send(&state, member, called),
            Ok(None) => {}
            Err(error) => {
                tracing::error!("the bot of conversation {conversation} could not be called: {error:?}");
            }
        }
    });
}

fn accept(
    tx: &Connection,
    state: &AppState,
    conversation: Id,
    posted: Option<Id>,
) -> Result<Option<(Id, Called)>, ApiError> {
    let now = Timestamp::now();
    let Some((member, bot)) = standing(tx, conversation, now)? else {
        return Ok(None);
    };
    if !interactions::pending_in_channel(tx, bot.installation.id, conversation)?.is_empty() {
        return Ok(None);
    }
    let newest: Option<Id> = tx
        .query_row(
            "SELECT \"Id\" FROM \"DirectMessages\"
             WHERE \"ConversationId\" = ?1 AND \"AuthorId\" = ?2 AND \"SystemKind\" IS NULL
             ORDER BY \"CreatedAt\" DESC, \"Id\" DESC LIMIT 1",
            params![conversation, member],
            |row| row.get(0),
        )
        .optional()?;
    let Some(newest) = newest else {
        return Ok(None);
    };
    // A message sent since this one is considered for itself, so the member is
    // told once that the bot is not available, and of the later one.
    if posted.is_some_and(|posted| posted != newest)
        || interactions::last_source(tx, bot.installation.id, conversation)? == Some(newest)
    {
        return Ok(None);
    }
    let mut called = Called::default();
    calls::take(
        tx,
        state,
        &bot,
        Call {
            trigger: Trigger::Direct,
            message: newest,
            author: member,
            place: conversation,
        },
        now,
        &mut called,
    )?;
    Ok(Some((member, called)))
}

/// A block of the bot behind `author` by `member`, in its transaction: it ends
/// the call that is pending between them. The answer goes to
/// [`hooks::tell_invokers`] after the commit.
pub(crate) fn blocked(tx: &Connection, author: Id, conversation: Id) -> rusqlite::Result<Vec<interactions::Interaction>> {
    match store::held_by_author(tx, author)? {
        Some(installation) => hooks::invalidate_pending(
            tx,
            hooks::Scope::Channel {
                installation: installation.id,
                channel: conversation,
            },
        ),
        None => Ok(Vec::new()),
    }
}

/// Tells the members who have a conversation with a bot of one of `servers`
/// that it may be available, or not be any more: their clients read their
/// conversations again. Call it after the commit; it reads who they are in a
/// task of its own.
pub fn tell_members(state: &AppState, servers: &[Id]) {
    let (state, servers) = (state.clone(), json_ids(servers));
    tokio::spawn(async move {
        let members = state
            .database()
            .read(move |db| -> Result<Vec<Id>, DbError> {
                let mut statement = db.prepare_cached(
                    "SELECT DISTINCT CASE WHEN a.\"UserId\" = c.\"UserAId\" THEN c.\"UserBId\" ELSE c.\"UserAId\" END
                     FROM \"IntegrationAuthors\" a
                     JOIN \"DirectConversations\" c ON c.\"UserAId\" = a.\"UserId\" OR c.\"UserBId\" = a.\"UserId\"
                     WHERE a.\"Kind\" = ?1 AND a.\"ServerId\" IN (SELECT value FROM json_each(?2))",
                )?;
                Ok(statement
                    .query_map(params![Kind::Bot.code(), servers], |row| row.get(0))?
                    .collect::<rusqlite::Result<_>>()?)
            })
            .await;
        tell(&state, members);
    });
}

/// The same for whoever joined or left a server in the rows of the journal
/// after `after`, up to `until`.
pub(crate) async fn members_changed(state: &AppState, after: i64, until: i64) {
    let members = state
        .database()
        .read(move |db| -> Result<Vec<Id>, DbError> {
            let mut statement = db.prepare_cached(
                "SELECT DISTINCT r.Subject FROM RealtimeChanges r
                 JOIN \"IntegrationAuthors\" a ON a.\"ServerId\" = r.ServerId AND a.\"Kind\" = ?3
                 JOIN \"DirectConversations\" c ON (c.\"UserAId\" = r.Subject AND c.\"UserBId\" = a.\"UserId\")
                     OR (c.\"UserAId\" = a.\"UserId\" AND c.\"UserBId\" = r.Subject)
                 WHERE r.Seq > ?1 AND r.Seq <= ?2 AND r.Kind = 'member'",
            )?;
            Ok(statement
                .query_map(params![after, until, Kind::Bot.code()], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?)
        })
        .await;
    tell(state, members);
}

fn tell(state: &AppState, members: Result<Vec<Id>, DbError>) {
    match members {
        Ok(members) if members.is_empty() => {}
        Ok(members) => social::announce(state, &members),
        Err(error) => tracing::warn!("the members who write to a bot in private could not be read: {error}"),
    }
}
