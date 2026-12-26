//! How a pending interaction ends, for every place that ends one: the reply and
//! the decline (`replies`), and the expiry worker (`timeouts`), the watcher and the
//! invalidation of a grant change (`hooks::invalidate_pending`)
//! (`sdk/BOT-CONTRACT.md`, section 5, *How an interaction ends*).
//!
//! [`end`] runs in the write transaction of the caller, whatever ends the row.
//! It leaves a pending row once: `State` and `EndedAt` are set by a statement
//! that matches only a pending row, so of two ends that race, the one that
//! runs second finds the row ended and changes nothing ([`Ended::Already`]).
//! Every end but an answer gives the invoker's slow-mode time back
//! ([`interactions`](super::interactions), at the top, says how it is recorded).
//!
//! After the commit the caller tells the invoker's connections with
//! [`finished`]. Nothing else is told: the reply itself reaches the channel as
//! the message's own event.

use rusqlite::{Connection, params};
use serde::Serialize;
use tokio::time::Instant;

use super::gateway;
use super::interactions::{self, Interaction, Named, State, Trigger};
use super::{journal, private};
use crate::database::DbError;
use crate::events::{Audience, Event};
use crate::state::AppState;
use crate::values::{Id, Timestamp};

/// What a pending interaction comes to.
#[derive(Debug, Clone, Copy)]
pub enum End<'a> {
    /// A reply was stored as `message`, whose text has the keyed digest.
    Answered { message: Id, digest: &'a str },
    /// The worker declined, with a reason of up to 200 units or none.
    Declined { reason: Option<&'a str> },
    /// The window ran out with no answer, and the journal says nothing changed.
    Timeout,
    /// A grant or access changed, so the interaction can no longer be answered.
    Invalid,
}

impl End<'_> {
    fn state(self) -> State {
        match self {
            End::Answered { .. } => State::Answered,
            End::Declined { .. } => State::Declined,
            End::Timeout => State::Timeout,
            End::Invalid => State::Invalid,
        }
    }
}

/// What [`end`] found.
#[derive(Debug, Clone)]
pub enum Ended {
    /// The row was pending and now has the end; this is the row as stored.
    Now(Box<Interaction>),
    /// The row was not pending, so nothing was changed. This is the row as it
    /// is, which says how it ended and when.
    Already(Box<Interaction>),
    /// There is no such row.
    Missing,
}

/// Ends the pending interaction `id` as `how`, at `now`, in the caller's write
/// transaction. For an end without a message the invoker's slow-mode time is
/// given back in the same transaction.
pub fn end(tx: &Connection, id: Id, how: End<'_>, now: Timestamp) -> rusqlite::Result<Ended> {
    let (message, digest, reason) = match how {
        End::Answered { message, digest } => (Some(message), Some(digest), None),
        End::Declined { reason } => (None, None, reason),
        End::Timeout | End::Invalid => (None, None, None),
    };
    let changed = tx.execute(
        "UPDATE \"BotInteractions\"
         SET \"State\" = ?2, \"EndedAt\" = ?3, \"MessageId\" = ?4, \"ReplyDigest\" = ?5, \"DeclineReason\" = ?6
         WHERE \"Id\" = ?1 AND \"State\" = 0",
        params![id, how.state(), now, message, digest, reason],
    )?;
    let Some(row) = interactions::find(tx, id)? else {
        return Ok(Ended::Missing);
    };
    if changed == 0 {
        return Ok(Ended::Already(Box::new(row)));
    }
    if message.is_none() {
        give_back(tx, &row)?;
    }
    Ok(Ended::Now(Box::new(row)))
}

/// Ends a pending interaction whose window is over, as the timer at expiry
/// does and as a reply that arrives too late must: `invalid` when the journal
/// shows a change that concerns it, `timeout` otherwise, so that a revoked
/// interaction is never reported or counted as a timeout.
pub fn settle_late(tx: &Connection, row: &Interaction, now: Timestamp) -> rusqlite::Result<Ended> {
    let how = if journal::invalidates(tx, row)? { End::Invalid } else { End::Timeout };
    end(tx, row.id, how, now)
}

/// Gives the invoker the slow-mode time the acceptance took: the post time the
/// acceptance replaced comes back, or the row goes when there was none, only
/// while the stored time is still the one the acceptance wrote. A later
/// message of the invoker's own has moved it on, and that stands.
pub fn give_back(tx: &Connection, row: &Interaction) -> rusqlite::Result<()> {
    let Some(wrote) = row.wrote_post_time else {
        return Ok(());
    };
    match row.replaced_post_time {
        Some(replaced) => tx.execute(
            "UPDATE \"ChannelPostTimes\" SET \"LastPostedAt\" = ?4
             WHERE \"ChannelId\" = ?1 AND \"UserId\" = ?2 AND \"LastPostedAt\" = ?3",
            params![row.channel, row.invoker, wrote, replaced],
        )?,
        None => tx.execute(
            "DELETE FROM \"ChannelPostTimes\" WHERE \"ChannelId\" = ?1 AND \"UserId\" = ?2 AND \"LastPostedAt\" = ?3",
            params![row.channel, row.invoker, wrote],
        )?,
    };
    Ok(())
}

/// The outcome of a message that called a bot which could not be called: it was
/// offline, had stopped answering, or a limit was reached. No row has it.
pub const UNAVAILABLE: &str = "unavailable";

/// Where an interaction is: a channel, or a member's conversation with the bot.
/// The other is `null`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    pub channel_id: Option<Id>,
    pub conversation_id: Option<Id>,
}

impl Place {
    pub fn of(trigger: Trigger, id: Id) -> Place {
        let private = trigger == Trigger::Direct;
        Place {
            channel_id: (!private).then_some(id),
            conversation_id: private.then_some(id),
        }
    }
}

/// The body of `CommandFinished` (Appendix C.3), which is also what
/// `GET /api/interactions/{interactionId}` answers. `messageId` and `reason`
/// are `null` when the outcome has none, and `sourceMessageId` for a command.
/// The caller of a mention started nothing that could tell them which bot it
/// was, so the body names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finished {
    pub interaction_id: Id,
    #[serde(flatten)]
    pub place: Place,
    pub outcome: &'static str,
    pub message_id: Option<Id>,
    pub reason: Option<String>,
    pub kind: &'static str,
    pub source_message_id: Option<Id>,
    pub installation_id: Id,
    pub bot: Option<Named>,
}

impl Finished {
    /// What the row says now (`pending` while it is pending).
    pub fn of(row: &Interaction) -> Finished {
        Finished {
            interaction_id: row.id,
            place: Place::of(row.trigger, row.channel),
            outcome: row.state.word(),
            message_id: row.message_id,
            reason: row.decline_reason.clone(),
            kind: row.trigger.word(),
            source_message_id: row.source_message,
            installation_id: row.installation,
            bot: row.bot.clone(),
        }
    }
}

/// Tells one member's connections, and nobody else's, what came of what they
/// asked a bot.
pub(super) fn tell(state: &AppState, invoker: Id, body: &Finished) {
    state
        .events()
        .publish(Event::new(Audience::Users(vec![invoker]), "CommandFinished", body));
}

/// Tells the invoker's own connections, and nobody else's, that the
/// interaction ended, and tells the breaker (`breaker`), which counts the
/// timeouts and answers of an application, and the reads (`reading`), which cut
/// off what the bot is still being sent. In a private conversation the bot is
/// then called for what the member wrote meanwhile. Call it after the
/// transaction of the end has committed, once for each row an end changed.
pub fn finished(state: &AppState, row: &Interaction) {
    tell(state, row.invoker, &Finished::of(row));
    state.bot_reads().ended(row.id);
    state.bot_gateway().breaker().ended(
        row.app,
        row.id,
        row.state,
        gateway::connection(state, row.app),
        &state.settings().bot_dispatch,
        Instant::now(),
    );
    if row.trigger == Trigger::Direct {
        private::consider(state, row.channel, None);
    }
}

/// Ends every pending interaction that the journal now says is invalid, which
/// is what the watcher does when it applies journal rows: the first of the
/// three places that settle a row (the reply's commit and the timer at expiry
/// are the others), so that a revoked interaction is never reported as a
/// timeout. The pending rows are read first and the write transaction is taken
/// only when one of them is invalid; each is read again in it, since another
/// place may have settled it meanwhile. The callers are told after the commit.
pub async fn end_invalidated(state: &AppState) -> Result<(), DbError> {
    let any = state
        .database()
        .read(|db| -> Result<bool, DbError> {
            for row in interactions::pending(db)? {
                if journal::invalidates(db, &row)? {
                    return Ok(true);
                }
            }
            Ok(false)
        })
        .await?;
    if !any {
        return Ok(());
    }
    let ended = state
        .database()
        .write(|tx| -> Result<Vec<Interaction>, DbError> {
            let now = Timestamp::now();
            let mut ended = Vec::new();
            for row in interactions::pending(tx)? {
                if journal::invalidates(tx, &row)?
                    && let Ended::Now(row) = end(tx, row.id, End::Invalid, now)?
                {
                    ended.push(*row);
                }
            }
            Ok(ended)
        })
        .await?;
    for row in &ended {
        finished(state, row);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::bots::interactions::{Acceptance, Trigger};
    use crate::permissions::fixture::World;

    fn at(seconds: u64) -> Timestamp {
        Timestamp::parse("2026-12-03 12:00:00").unwrap().plus(Duration::from_secs(seconds))
    }

    /// A pending interaction of Ada's in `general`, accepted at `at(0)`, which
    /// replaced the post time `replaced`.
    fn accepted(world: &World, replaced: Option<Timestamp>) -> Id {
        let id = Id::random();
        world
            .db
            .execute(
                "INSERT INTO \"ChannelPostTimes\" (\"ChannelId\", \"UserId\", \"LastPostedAt\") VALUES (?1, ?2, ?3)
                 ON CONFLICT (\"ChannelId\", \"UserId\") DO UPDATE SET \"LastPostedAt\" = excluded.\"LastPostedAt\"",
                params![world.general, world.ada, at(0)],
            )
            .unwrap();
        interactions::insert(
            &world.db,
            &Acceptance {
                id,
                server: world.server,
                installation: Id::random(),
                app: Id::random(),
                channel: world.general,
                invoker: world.ada,
                trigger: Trigger::Command,
                source_message: None,
                request_id: "r1",
                command: "rzut",
                arguments_digest: "D",
                accepted_at: at(0),
                expires_at: at(15),
                journal_seq: interactions::journal_mark(&world.db).unwrap(),
                wrote_post_time: Some(at(0)),
                replaced_post_time: replaced,
            },
        )
        .unwrap();
        id
    }

    fn post_time(world: &World) -> Option<Timestamp> {
        world
            .db
            .query_row(
                "SELECT \"LastPostedAt\" FROM \"ChannelPostTimes\" WHERE \"ChannelId\" = ?1 AND \"UserId\" = ?2",
                params![world.general, world.ada],
                |row| row.get(0),
            )
            .ok()
    }

    #[test]
    fn a_row_leaves_pending_once() {
        let world = World::new();
        let id = accepted(&world, None);

        let Ended::Now(first) = end(&world.db, id, End::Declined { reason: Some("no") }, at(3)).unwrap() else {
            panic!("the row was pending");
        };
        assert_eq!((first.state, first.ended_at), (State::Declined, Some(at(3))));
        assert_eq!(first.decline_reason.as_deref(), Some("no"));

        let Ended::Already(second) = end(&world.db, id, End::Timeout, at(20)).unwrap() else {
            panic!("the row had ended");
        };
        assert_eq!((second.state, second.ended_at), (State::Declined, Some(at(3))));
        assert!(matches!(end(&world.db, Id::random(), End::Timeout, at(20)).unwrap(), Ended::Missing));
    }

    #[test]
    fn an_end_without_a_message_restores_the_time_it_replaced_or_removes_the_one_it_wrote() {
        for how in [End::Declined { reason: None }, End::Timeout, End::Invalid] {
            let world = World::new();
            let id = accepted(&world, Some(at(0) .minus(Duration::from_secs(100))));
            assert_eq!(post_time(&world), Some(at(0)));
            end(&world.db, id, how, at(5)).unwrap();
            assert_eq!(post_time(&world), Some(at(0).minus(Duration::from_secs(100))), "{how:?}");

            let id = accepted(&world, None);
            end(&world.db, id, how, at(5)).unwrap();
            assert_eq!(post_time(&world), None, "{how:?}");
        }
    }

    #[test]
    fn the_time_stays_when_the_member_posted_since_and_when_the_end_is_an_answer() {
        let world = World::new();
        let id = accepted(&world, None);
        world
            .db
            .execute(
                "UPDATE \"ChannelPostTimes\" SET \"LastPostedAt\" = ?3 WHERE \"ChannelId\" = ?1 AND \"UserId\" = ?2",
                params![world.general, world.ada, at(9)],
            )
            .unwrap();
        end(&world.db, id, End::Timeout, at(16)).unwrap();
        assert_eq!(post_time(&world), Some(at(9)));

        let id = accepted(&world, None);
        end(&world.db, id, End::Answered { message: Id::random(), digest: "H" }, at(2)).unwrap();
        assert_eq!(post_time(&world), Some(at(0)), "an answer keeps what the acceptance wrote");
    }

    #[test]
    fn a_late_end_is_invalid_when_the_journal_has_a_change_and_a_timeout_otherwise() {
        let world = World::new();
        let id = accepted(&world, None);
        let row = interactions::find(&world.db, id).unwrap().unwrap();
        let Ended::Now(ended) = settle_late(&world.db, &row, at(16)).unwrap() else { panic!() };
        assert_eq!(ended.state, State::Timeout);

        let id = accepted(&world, None);
        let row = interactions::find(&world.db, id).unwrap().unwrap();
        world
            .db
            .execute(
                "INSERT INTO RealtimeChanges (Kind, Subject, ServerId) VALUES ('role', ?1, ?2)",
                params![Id::random(), world.server],
            )
            .unwrap();
        let Ended::Now(ended) = settle_late(&world.db, &row, at(16)).unwrap() else { panic!() };
        assert_eq!(ended.state, State::Invalid);
    }

    #[test]
    fn the_event_body_names_the_outcome_and_has_explicit_nulls() {
        let world = World::new();
        let id = accepted(&world, None);
        let row = interactions::find(&world.db, id).unwrap().unwrap();
        let body = serde_json::to_value(Finished::of(&row)).unwrap();
        assert_eq!(body["outcome"], "pending");
        assert!(body["messageId"].is_null() && body["reason"].is_null());
        assert_eq!(body["interactionId"], id.to_string());
        assert_eq!(body["channelId"], world.general.to_string());
        assert!(body["conversationId"].is_null());
        assert_eq!((&body["kind"], &body["sourceMessageId"]), (&"command".into(), &serde_json::Value::Null));
        assert!(body["bot"].is_null(), "the installation is not there");
    }
}
