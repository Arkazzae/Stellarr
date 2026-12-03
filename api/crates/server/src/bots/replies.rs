//! What the worker answers an invocation with: `interaction.reply` and
//! `interaction.decline` (`sdk/BOT-CONTRACT.md`, section 4 points 4, 5 and 7,
//! *Revocation*, and section 5). The gateway reads the envelope and hands the
//! frame to the two functions here, which answer the frame to send back on the
//! same connection, if any.
//!
//! Each frame is settled in one write transaction, which holds the single
//! writer: after a change of membership, a role, an override or a grant has
//! committed, no reply commits in the scope it revoked.
//!
//! A reply
//!
//! - is a frame of `type`, `interactionId` and `text` and nothing else, the
//!   text of 1 to 2,000 UTF-16 units and not blank after trimming
//!   (`invalid_reply`), measured after trimming Unicode white space, and stored
//!   and digested trimmed; the destination and the author are the instance's,
//!   so a frame that names either is such a frame;
//! - belongs to an interaction of the application that sent it
//!   (`unknown_interaction` for any other id);
//! - on a pending row inside its window, re-runs the checks of point 2 for the
//!   invoker and reads the journal (`journal`). If anything fails the row ends
//!   `invalid` and the answer is `access_revoked`; otherwise the message is
//!   stored as the installation's author row, marked with the invoker and the
//!   command, and the row ends `answered`, in that transaction;
//! - on a pending row at or past its expiry settles the row first, as the timer
//!   would (`invalid` when the journal says so, else `timeout`), and answers
//!   `expired` (`access_revoked` if it was invalid);
//! - on a row that has ended answers from the row: the same text within the
//!   receipt window of an answer, whether or not the message still exists, the
//!   first `messageId` again, but only while the installation still exists with
//!   the channel selected and its application is enabled (`access_revoked`
//!   otherwise); another text `conflict`; after the window `expired`. A
//!   declined row is `conflict`, a `timeout` row `expired` and an `invalid` row
//!   `access_revoked`.
//!
//! A decline is `type`, `interactionId` and an optional `reason` of up to 200
//! units without a control character. On a pending row inside its window it ends
//! the row `declined`, keeping the reason on the row, and gives the slow-mode
//! time back (`endings`); a pending row whose journal shows a change that
//! concerns it ends `invalid` instead, as the first of the three places that
//! settle a row. A repeat of a decline answers the same result. A decline of an
//! answered row is `conflict`, and the other rows answer as for a reply.
//!
//! After the commit: `post::announce` for a stored message, `CommandFinished` to
//! the invoker (`endings::finished`) for every row this frame ended, and the
//! answer frame.

use serde::Serialize;
use serde_json::{Map, Value};

use super::commands;
use super::digest;
use super::endings::{self, End, Ended};
use super::interactions::{self, Interaction, State as Phase};
use super::journal;
use crate::http::ApiError;
use crate::messages::post::{self, Marker, Stored};
use crate::messages::{Reason, Stop, trimmed, units};
use crate::state::AppState;
use crate::values::{Id, Timestamp};

/// The most UTF-16 units of a reply's text.
const MAX_REPLY_UNITS: usize = 2_000;
/// The most UTF-16 units of a decline's reason.
const MAX_REASON_UNITS: usize = 200;

/// `interaction.error` has a code for a rate limit, `rate_limited`, which
/// carries a positive `retryAfterMs`. Nothing sends it in v1: the contract
/// gives no limit for replies or declines (its limits are on invocations, and
/// those answer the member over HTTP). The code stays defined so that a worker
/// that handles it today keeps working when a limit is added.
pub const RATE_LIMITED: &str = "rate_limited";

/// A frame of the worker whose `type` is `interaction.reply` or
/// `interaction.decline`, once it is known to be a JSON object.
#[derive(Debug, Clone)]
pub struct Frame {
    /// The frame's `interactionId` when it is a string.
    pub interaction_id: Option<String>,
    /// Every member of the frame, `type` and `interactionId` included. Nothing
    /// else has been checked.
    pub fields: Map<String, Value>,
}

/// A frame of the instance about an interaction: `interaction.error` or
/// `interaction.result`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub interaction_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_id: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub declined: Option<bool>,
}

impl Answer {
    /// `{"type":"interaction.error","interactionId":…,"code":…}`.
    pub fn error(interaction_id: Option<String>, code: &'static str) -> Answer {
        Answer {
            kind: "interaction.error",
            interaction_id,
            code: Some(code),
            retry_after_ms: None,
            message_id: None,
            declined: None,
        }
    }

    /// `{"type":"interaction.result","interactionId":…,"messageId":…}`.
    pub fn stored(interaction_id: String, message: Id) -> Answer {
        Answer {
            kind: "interaction.result",
            interaction_id: Some(interaction_id),
            code: None,
            retry_after_ms: None,
            message_id: Some(message),
            declined: None,
        }
    }

    /// `{"type":"interaction.result","interactionId":…,"declined":true}`.
    pub fn declined(interaction_id: String) -> Answer {
        Answer {
            kind: "interaction.result",
            interaction_id: Some(interaction_id),
            code: None,
            retry_after_ms: None,
            message_id: None,
            declined: Some(true),
        }
    }
}

/// What a transaction came to, for after its commit.
struct Settled {
    answer: Answer,
    /// The row this frame ended: the invoker is told.
    ended: Option<Interaction>,
    /// The message this frame stored: the channel is told.
    posted: Option<Posted>,
}

struct Posted {
    stored: Stored,
    server: Id,
    author: Id,
}

impl Settled {
    fn answer(answer: Answer) -> Settled {
        Settled {
            answer,
            ended: None,
            posted: None,
        }
    }

    fn ended(answer: Answer, ended: Interaction) -> Settled {
        Settled {
            answer,
            ended: Some(ended),
            posted: None,
        }
    }
}

/// The worker replied to an interaction of `app`.
pub async fn on_reply(state: &AppState, app: Id, frame: Frame) -> Option<Answer> {
    let Some(shown) = frame.interaction_id.clone() else {
        return Some(Answer::error(None, "invalid_reply"));
    };
    let Some(text) = reply_text(&frame) else {
        return Some(Answer::error(Some(shown), "invalid_reply"));
    };
    let Some(id) = Id::parse(&shown) else {
        return Some(Answer::error(Some(shown), "unknown_interaction"));
    };
    let working = state.clone();
    let reading = shown.clone();
    let settled = state
        .database()
        .write(move |tx| -> Result<Settled, ApiError> { reply(tx, &working, app, id, &reading, &text) })
        .await;
    conclude(state, settled, shown).await
}

/// The worker declined an interaction of `app`.
pub async fn on_decline(state: &AppState, app: Id, frame: Frame) -> Option<Answer> {
    let Some(shown) = frame.interaction_id.clone() else {
        return Some(Answer::error(None, "invalid_reply"));
    };
    let Some(reason) = decline_reason(&frame) else {
        return Some(Answer::error(Some(shown), "invalid_reply"));
    };
    let Some(id) = Id::parse(&shown) else {
        return Some(Answer::error(Some(shown), "unknown_interaction"));
    };
    let working = state.clone();
    let reading = shown.clone();
    let settled = state
        .database()
        .write(move |tx| -> Result<Settled, ApiError> {
            decline(tx, &working, app, id, &reading, reason.as_deref())
        })
        .await;
    conclude(state, settled, shown).await
}

/// What happens after the commit, and the frame to answer. A transaction that
/// failed changed nothing; the worker is sent no answer and, if it still holds
/// the reply, tries again within the window or finds the interaction ended.
async fn conclude(state: &AppState, settled: Result<Settled, ApiError>, shown: String) -> Option<Answer> {
    let settled = match settled {
        Ok(settled) => settled,
        Err(error) => {
            tracing::error!("a bot's answer to interaction {shown} could not be settled: {error:?}");
            return None;
        }
    };
    if let Some(Posted { stored, server, author }) = &settled.posted {
        // The message is stored: failing to tell people of it is no reason to
        // tell the worker that it was not.
        if let Err(error) = post::announce(state, *server, *author, stored).await {
            tracing::warn!("a bot's reply was stored but could not be announced: {error:?}");
        }
    }
    if let Some(row) = &settled.ended {
        endings::finished(state, row);
    }
    Some(settled.answer)
}

/// The text of a reply frame, when the frame is one: `type`, `interactionId`
/// and `text` only. The text is measured as an ordinary message's and a
/// webhook's is: trimmed of Unicode white space, it is 1 to 2,000 UTF-16 units
/// (so it is not blank). What is stored, and what the digest is of, is the
/// trimmed text, so a retry that differs only in the white space around it is
/// the same reply.
fn reply_text(frame: &Frame) -> Option<String> {
    let only = frame.fields.keys().all(|key| matches!(key.as_str(), "type" | "interactionId" | "text"));
    let Some(Value::String(text)) = frame.fields.get("text") else {
        return None;
    };
    let text = trimmed(text);
    (only && (1..=MAX_REPLY_UNITS).contains(&units(text))).then(|| text.to_string())
}

/// The reason of a decline frame: `Some(None)` for none, `None` when the frame
/// is not a decline. An empty reason is none.
fn decline_reason(frame: &Frame) -> Option<Option<String>> {
    if !frame.fields.keys().all(|key| matches!(key.as_str(), "type" | "interactionId" | "reason")) {
        return None;
    }
    match frame.fields.get("reason") {
        None => Some(None),
        Some(Value::String(text)) if units(text) <= MAX_REASON_UNITS && !text.chars().any(char::is_control) => {
            Some((!text.is_empty()).then(|| text.clone()))
        }
        Some(_) => None,
    }
}

fn unknown(shown: &str) -> Settled {
    Settled::answer(Answer::error(Some(shown.to_string()), "unknown_interaction"))
}

/// The installation's author row, when the invoker may still invoke the
/// command the interaction is for: the checks of point 2, as the invocation
/// ran them. `None` when anything fails.
fn standing(tx: &rusqlite::Connection, row: &Interaction, now: Timestamp) -> Result<Option<Id>, ApiError> {
    let Some(ground) = commands::ground(tx, row.invoker, row.server, row.channel)? else {
        return Ok(None);
    };
    if !ground.may_invoke {
        return Ok(None);
    }
    Ok(commands::exposed(tx, &ground, now)?
        .into_iter()
        .find(|bot| {
            bot.installation.id == row.installation
                && bot.app.id == row.app
                && bot.commands.iter().any(|command| command.name == row.command)
        })
        .map(|bot| bot.installation.author))
}

/// The answer to a frame for a row that is not pending, or that this frame
/// has just ended without its message: from what the row says.
///
/// `installed` is whether the installation still exists with the channel
/// selected and its application enabled ([`still_installed`]): an identical
/// retry of an answered reply gets the first `messageId` only while it is, and
/// `access_revoked` otherwise ("while still authorized").
fn after_end(row: &Interaction, how: Asked, now: Timestamp, receipt: std::time::Duration, installed: bool) -> Answer {
    let shown = how.shown;
    match (row.state, how.kind) {
        (Phase::Timeout, _) => Answer::error(Some(shown), "expired"),
        (Phase::Invalid, _) => Answer::error(Some(shown), "access_revoked"),
        (Phase::Declined, Kind::Reply(_)) => Answer::error(Some(shown), "conflict"),
        (Phase::Declined, Kind::Decline) => Answer::declined(shown),
        (Phase::Answered, Kind::Decline) => Answer::error(Some(shown), "conflict"),
        (Phase::Answered, Kind::Reply(digest)) => {
            let ended = row.ended_at.unwrap_or(row.created_at);
            match row.message_id {
                _ if ended.plus(receipt) <= now => Answer::error(Some(shown), "expired"),
                Some(_) if row.reply_digest.as_deref() == Some(digest) && !installed => {
                    Answer::error(Some(shown), "access_revoked")
                }
                Some(message) if row.reply_digest.as_deref() == Some(digest) => Answer::stored(shown, message),
                _ => Answer::error(Some(shown), "conflict"),
            }
        }
        (Phase::Pending, _) => Answer::error(Some(shown), "unknown_interaction"),
    }
}

/// Whether the interaction's installation still exists with its channel
/// selected and its application enabled: what a retry of an answered reply
/// needs to be answered with the first message again. Less than [`standing`],
/// which asks the invoker's own access too: the receipt is the bot's, and the
/// contract names the grant ("while still authorized").
fn still_installed(tx: &rusqlite::Connection, row: &Interaction) -> Result<bool, ApiError> {
    Ok(tx.query_row(
        "SELECT EXISTS (
             SELECT 1 FROM \"BotInstallations\" AS installation
             JOIN \"BotInstallationChannels\" AS channel ON channel.\"InstallationId\" = installation.\"Id\"
             JOIN \"BotApps\" AS app ON app.\"Id\" = installation.\"AppId\"
             WHERE installation.\"Id\" = ?1 AND channel.\"ChannelId\" = ?2 AND app.\"IsEnabled\" = 1)",
        rusqlite::params![row.installation, row.channel],
        |found| found.get(0),
    )?)
}

/// What a frame is, for [`after_end`]: a reply with the keyed digest of its
/// text, or a decline.
enum Kind<'a> {
    Reply(&'a str),
    Decline,
}

struct Asked<'a> {
    shown: String,
    kind: Kind<'a>,
}

fn reply(
    tx: &rusqlite::Connection,
    state: &AppState,
    app: Id,
    id: Id,
    shown: &str,
    text: &str,
) -> Result<Settled, ApiError> {
    let limits = &state.settings().bot_dispatch;
    let now = Timestamp::now();
    let Some(row) = interactions::find(tx, id)?.filter(|row| row.app == app) else {
        return Ok(unknown(shown));
    };
    let digest = digest::reply(state.sealer(), text);
    let frame = || Asked {
        shown: shown.to_string(),
        kind: Kind::Reply(&digest),
    };

    if row.state != Phase::Pending {
        let installed = row.state != Phase::Answered || still_installed(tx, &row)?;
        return Ok(Settled::answer(after_end(&row, frame(), now, limits.receipt, installed)));
    }
    // A first reply at or after the expiry fails; the row is settled first, so
    // that a revoked interaction is never a timeout.
    if row.expires_at <= now {
        return Ok(match endings::settle_late(tx, &row, now)? {
            Ended::Now(ended) => {
                let answer = after_end(&ended, frame(), now, limits.receipt, true);
                Settled::ended(answer, *ended)
            }
            Ended::Already(ended) => Settled::answer(after_end(&ended, frame(), now, limits.receipt, true)),
            Ended::Missing => unknown(shown),
        });
    }

    // Inside the window: the checks of point 2 again, and the journal.
    let author = if journal::invalidates(tx, &row)? { None } else { standing(tx, &row, now)? };
    let stored = match author {
        None => None,
        Some(author) => {
            match post::post_integration(
                tx,
                state.messages(),
                row.server,
                author,
                row.channel,
                text,
                &Marker::bot(row.invoker, &row.command),
            ) {
                Ok(stored) => Some((stored, author)),
                // The channel went in a way no trigger has reached yet.
                Err(Stop::Refused(Reason::Gone, _)) => None,
                Err(other) => return Err(ApiError::internal(format!("a bot's reply was refused: {other:?}"))),
            }
        }
    };
    let Some((stored, author)) = stored else {
        // A check failed, or the channel went: the row ends invalid, in this
        // transaction, and the slow-mode time comes back.
        return Ok(match endings::end(tx, row.id, End::Invalid, now)? {
            Ended::Now(ended) => Settled::ended(Answer::error(Some(shown.to_string()), "access_revoked"), *ended),
            Ended::Already(ended) => Settled::answer(after_end(&ended, frame(), now, limits.receipt, true)),
            Ended::Missing => unknown(shown),
        });
    };
    let message = stored.message.id;
    let ended = match endings::end(tx, row.id, End::Answered { message, digest: &digest }, now)? {
        Ended::Now(ended) => *ended,
        _ => return Err(ApiError::internal("a pending interaction was not pending in its own transaction")),
    };
    Ok(Settled {
        answer: Answer::stored(shown.to_string(), message),
        ended: Some(ended),
        posted: Some(Posted {
            stored,
            server: row.server,
            author,
        }),
    })
}

fn decline(
    tx: &rusqlite::Connection,
    state: &AppState,
    app: Id,
    id: Id,
    shown: &str,
    reason: Option<&str>,
) -> Result<Settled, ApiError> {
    let limits = &state.settings().bot_dispatch;
    let now = Timestamp::now();
    let Some(row) = interactions::find(tx, id)?.filter(|row| row.app == app) else {
        return Ok(unknown(shown));
    };
    let frame = || Asked {
        shown: shown.to_string(),
        kind: Kind::Decline,
    };

    if row.state != Phase::Pending {
        return Ok(Settled::answer(after_end(&row, frame(), now, limits.receipt, true)));
    }
    let ended = if row.expires_at <= now {
        endings::settle_late(tx, &row, now)?
    } else if journal::invalidates(tx, &row)? {
        endings::end(tx, row.id, End::Invalid, now)?
    } else {
        endings::end(tx, row.id, End::Declined { reason }, now)?
    };
    Ok(match ended {
        Ended::Now(ended) => {
            let answer = after_end(&ended, frame(), now, limits.receipt, true);
            Settled::ended(answer, *ended)
        }
        Ended::Already(ended) => Settled::answer(after_end(&ended, frame(), now, limits.receipt, true)),
        Ended::Missing => unknown(shown),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn frame(value: Value) -> Frame {
        let Value::Object(fields) = value else { panic!("an object") };
        Frame {
            interaction_id: fields.get("interactionId").and_then(Value::as_str).map(str::to_string),
            fields,
        }
    }

    #[test]
    fn a_reply_holds_type_id_and_text_and_nothing_else() {
        let reply = |value: Value| reply_text(&frame(value));
        assert_eq!(
            reply(json!({ "type": "interaction.reply", "interactionId": "q", "text": "8" })).as_deref(),
            Some("8")
        );
        for bad in [
            json!({ "type": "interaction.reply", "interactionId": "q" }),
            json!({ "type": "interaction.reply", "interactionId": "q", "text": 8 }),
            json!({ "type": "interaction.reply", "interactionId": "q", "text": "8", "channelId": "c" }),
            json!({ "type": "interaction.reply", "interactionId": "q", "text": "8", "authorId": "a" }),
            json!({ "type": "interaction.reply", "interactionId": "q", "text": "8", "replyTo": null }),
            json!({ "type": "interaction.reply", "interactionId": "q", "text": "" }),
            json!({ "type": "interaction.reply", "interactionId": "q", "text": " \n\u{a0}\t" }),
        ] {
            assert_eq!(reply(bad.clone()), None, "{bad}");
        }
    }

    #[test]
    fn a_reply_is_at_most_2000_utf16_units() {
        let reply = |text: &str| reply_text(&frame(json!({ "type": "t", "interactionId": "q", "text": text })));
        assert!(reply(&"a".repeat(2000)).is_some());
        assert!(reply(&"a".repeat(2001)).is_none());
        // A character outside the BMP is two units: 1,999 and one of them is 2,001.
        assert!(reply(&format!("{}{}", "a".repeat(1998), "😀")).is_some());
        assert!(reply(&format!("{}{}", "a".repeat(1999), "😀")).is_none());
    }

    #[test]
    fn the_length_is_measured_after_trimming_and_the_trimmed_text_is_what_is_kept() {
        let reply = |text: &str| reply_text(&frame(json!({ "type": "t", "interactionId": "q", "text": text })));
        assert_eq!(reply("  2d6 → 8 \n\u{a0}").as_deref(), Some("2d6 → 8"));
        assert_eq!(reply(&format!(" {} ", "a".repeat(2000))), Some("a".repeat(2000)));
        assert!(reply(&format!(" {} ", "a".repeat(2001))).is_none());
        assert!(reply(&format!("\n{}\u{2003}", "a".repeat(2000))).is_some(), "white space is not counted");
        assert_eq!(reply("\t8"), reply("8 "), "a retry that differs in the white space is the same reply");
    }

    #[test]
    fn a_decline_reason_is_optional_short_and_has_no_control_character() {
        let reason = |value: Value| decline_reason(&frame(value));
        let base = |extra: Value| {
            let mut value = json!({ "type": "interaction.decline", "interactionId": "q" });
            if let Value::Object(fields) = extra {
                value.as_object_mut().unwrap().extend(fields);
            }
            value
        };
        assert_eq!(reason(base(json!({}))), Some(None));
        assert_eq!(reason(base(json!({ "reason": "Use 2d6." }))), Some(Some("Use 2d6.".to_string())));
        assert_eq!(reason(base(json!({ "reason": "" }))), Some(None));
        assert_eq!(reason(base(json!({ "reason": "a".repeat(200) }))), Some(Some("a".repeat(200))));
        assert_eq!(reason(base(json!({ "reason": "a".repeat(201) }))), None);
        assert_eq!(reason(base(json!({ "reason": format!("{}😀", "a".repeat(199)) }))), None);
        for bad in [json!("a\nb"), json!("a\u{0}"), json!("a\u{7f}"), json!("a\u{85}"), json!(5), json!(null)] {
            assert_eq!(reason(base(json!({ "reason": bad.clone() }))), None, "{bad}");
        }
        assert_eq!(reason(base(json!({ "text": "x" }))), None);
    }
}
