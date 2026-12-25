//! Records that are well past use: those of signing in, and scheduled
//! messages that could not be sent. The durable history of an account's
//! security stays; only what had a lifetime of minutes or days is removed,
//! and only once it is long gone. A failed scheduled message is kept for its
//! author to see why; once it goes, its files are orphans like any other.
//! The accounts that author a webhook's or a bot's messages go when nothing
//! refers to them any more, and only with automatic cleanup on. The idempotency
//! keys of a webhook's posts once their five minutes are over, those of a
//! bot's messages after their day, and the interactions of bots once they have
//! ended and their receipt window has passed, go on every run: they are
//! correctness and not retention.

use std::time::Duration;

use super::Stopping;
use crate::database::DbError;
use crate::state::AppState;
use crate::values::Timestamp;

/// One kind of record, and what makes one of them expired.
struct Kind {
    table: &'static str,
    /// A condition on the row, using `?1` for the moment it must be older than.
    expired: &'static str,
    /// How long after its end a record is kept: a day for a challenge, thirty
    /// for the rest, nothing for an idempotency key, which is expired by its
    /// own age.
    grace: Duration,
}

const DAY: Duration = Duration::from_secs(86_400);
const MONTH: Duration = Duration::from_secs(30 * 86_400);

/// The kinds that are retention: kept for a time and then removed, and only
/// when the operator left automatic cleanup on.
const KINDS: [Kind; 9] = [
    Kind {
        table: "AuthChallenges",
        expired: "\"ExpiresAt\" < ?1",
        grace: DAY,
    },
    Kind {
        table: "EmailOtpCodes",
        expired: "\"ExpiresAt\" < ?1",
        grace: DAY,
    },
    Kind {
        table: "CliRecoveryCredentials",
        expired: "\"ExpiresAt\" < ?1",
        grace: DAY,
    },
    Kind {
        table: "PendingExternalIdentities",
        expired: "\"ExpiresAt\" < ?1",
        grace: DAY,
    },
    Kind {
        table: "TrustedDevices",
        expired: "\"ExpiresAt\" < ?1",
        grace: MONTH,
    },
    Kind {
        table: "RecoveryCodes",
        expired: "\"UsedAt\" IS NOT NULL AND \"UsedAt\" < ?1",
        grace: MONTH,
    },
    Kind {
        table: "SecurityNotifications",
        expired: "\"SentAt\" IS NOT NULL AND \"SentAt\" < ?1",
        grace: MONTH,
    },
    Kind {
        table: "ScheduledMessages",
        expired: "\"FailedAt\" IS NOT NULL AND \"FailedAt\" < ?1",
        grace: Duration::from_secs(crate::scheduled::FAILED_KEPT_DAYS * 86_400),
    },
    // The accounts of webhooks and bots that are gone and whose messages are
    // gone. Nothing about them is timed: a webhook or an installation and its
    // author row are made in one transaction, so a row nothing names was left
    // by a delete.
    Kind {
        table: "Users",
        expired: crate::integrations::UNNAMED_AUTHORS,
        grace: Duration::ZERO,
    },
];

/// The kinds that are due whatever the operator chose for automatic cleanup:
/// the contract has housekeeping delete them once their window has passed (a
/// declined interaction keeps the bot's reason until then), so they are
/// correctness and not retention.
const DUE: [Kind; 3] = [
    // A key stops counting five minutes after it was written (the post that
    // finds it past that treats it as not there), so this only keeps the
    // table from growing.
    Kind {
        table: "WebhookIdempotencyKeys",
        expired: "\"CreatedAt\" < ?1",
        grace: crate::webhooks::IDEMPOTENCY_WINDOW,
    },
    // The same for the keys of what bots sent on their own.
    Kind {
        table: "BotMessageKeys",
        expired: "\"CreatedAt\" < ?1",
        grace: crate::bots::sends::KEY_WINDOW,
    },
    // An interaction of a bot that has ended. It still answers a repeat of its
    // request id and a retry of its reply for the receipt window of five
    // minutes (and the 15 seconds of its own window, which a repeat counts
    // from the acceptance), so it stays that long after its end. A pending row
    // has no end and is never touched: the worker `bot-interactions` ends it.
    Kind {
        table: "BotInteractions",
        expired: "\"State\" <> 0 AND \"EndedAt\" IS NOT NULL AND \"EndedAt\" < ?1",
        grace: Duration::from_secs(5 * 60 + 15),
    },
];

/// Deletes the records whose window has passed, whatever the operator chose
/// for automatic cleanup. Each kind goes a thousand rows at a time in short
/// transactions of their own.
pub async fn delete_due(
    state: &AppState,
    now: Timestamp,
    stop: Stopping<'_>,
) -> Result<(), DbError> {
    sweep(&DUE, state, now, stop).await
}

/// Deletes the expired records of the retention kinds, which only a run with
/// automatic cleanup on reaches, in the same way.
pub async fn delete(state: &AppState, now: Timestamp, stop: Stopping<'_>) -> Result<(), DbError> {
    sweep(&KINDS, state, now, stop).await
}

async fn sweep(
    kinds: &[Kind],
    state: &AppState,
    now: Timestamp,
    stop: Stopping<'_>,
) -> Result<(), DbError> {
    for kind in kinds {
        let before = now.minus(kind.grace);
        super::journal::delete_in_chunks(state, kind.table, "rowid", kind.expired, before, stop)
            .await?;
    }
    Ok(())
}
