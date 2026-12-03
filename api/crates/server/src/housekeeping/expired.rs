//! Records that are well past use: those of signing in, and scheduled
//! messages that could not be sent. The durable history of an account's
//! security stays; only what had a lifetime of minutes or days is removed,
//! and only once it is long gone. A failed scheduled message is kept for its
//! author to see why; once it goes, its files are orphans like any other.
//! The accounts that author a webhook's or a bot's messages go when nothing
//! refers to them any more, the idempotency keys of a webhook's posts once their
//! five minutes are over, and the interactions of bots once they have ended and
//! their receipt window has passed.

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

const KINDS: [Kind; 11] = [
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
    // A key stops counting five minutes after it was written (the post that
    // finds it past that treats it as not there), so this only keeps the
    // table from growing.
    Kind {
        table: "WebhookIdempotencyKeys",
        expired: "\"CreatedAt\" < ?1",
        grace: crate::webhooks::IDEMPOTENCY_WINDOW,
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

/// Deletes the expired records of every kind, each kind a thousand rows
/// at a time in short transactions of their own.
pub async fn delete(state: &AppState, now: Timestamp, stop: Stopping<'_>) -> Result<(), DbError> {
    for kind in KINDS {
        let before = now.minus(kind.grace);
        super::journal::delete_in_chunks(state, kind.table, "rowid", kind.expired, before, stop)
            .await?;
    }
    Ok(())
}
