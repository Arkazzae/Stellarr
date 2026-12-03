//! The worker `bot-interactions`: it ends the interactions that nobody
//! answered when their window runs out (`sdk/BOT-CONTRACT.md`, section 5, *How
//! an interaction ends*).
//!
//! The contract speaks of a timer for each pending row. This is one worker
//! that sleeps to the nearest `ExpiresAt` among the pending rows, as
//! `scheduled/worker.rs` sleeps to the next message, and looks again when the
//! acceptance of an invocation rings the state's alarm. When it starts it ends
//! every row that is already past its expiry, so a restart loses no outcome.
//!
//! A row is ended through `endings::settle_late`, in a write transaction: the
//! journal decides between `invalid` and `timeout`, so a revoked interaction is
//! never reported, or counted by the breaker, as a timeout. The invoker is told
//! after the commit (`endings::finished`). The first of the reply's commit, the
//! watcher and this worker to run settles the row; the others find it ended and
//! change nothing.

use std::time::Duration;

use tracing::warn;

use super::endings::{self, Ended};
use super::interactions::{self, Interaction};
use crate::background::Worker;
use crate::database::DbError;
use crate::state::AppState;
use crate::values::Timestamp;

const TARGET: &str = "Stellarr.Api.BotInteractions";

/// The longest the worker sleeps without looking: a row that another process
/// wrote, or a clock that jumped, is noticed within this.
const LONGEST_SLEEP: Duration = Duration::from_secs(60);

/// How many due rows one pass ends. More than that are ended by the next pass,
/// which follows at once.
const BATCH: i64 = 100;

pub fn workers() -> Vec<Worker> {
    vec![Worker::new("bot-interactions", |state, stop| async move {
        loop {
            let wait = match pass(&state, Timestamp::now()).await {
                Ok(next) => next.map_or(LONGEST_SLEEP, |at| Timestamp::now().until(at).min(LONGEST_SLEEP)),
                Err(error) => {
                    warn!(target: TARGET, "Ending the interactions that ran out failed: {error}");
                    LONGEST_SLEEP
                }
            };
            tokio::select! {
                () = state.bot_interactions_alarm().rung() => {}
                slept = stop.sleep(wait) => if !slept {
                    return;
                },
            }
            if stop.is_stopping() {
                return;
            }
        }
    })]
}

/// Ends what is past its expiry at `now`, tells the invokers, and answers when
/// the next pending interaction expires (`now` when more are due than one pass
/// takes).
pub async fn pass(state: &AppState, now: Timestamp) -> Result<Option<Timestamp>, DbError> {
    let due = state
        .database()
        .read(move |db| -> Result<bool, DbError> { Ok(!interactions::due(db, now, 1)?.is_empty()) })
        .await?;
    let mut more = false;
    if due {
        let ended = state
            .database()
            .write(move |tx| -> Result<(Vec<Interaction>, bool), DbError> {
                let rows = interactions::due(tx, now, BATCH)?;
                let more = i64::try_from(rows.len()).unwrap_or(BATCH) >= BATCH;
                let mut ended = Vec::new();
                for row in rows {
                    if let Ended::Now(row) = endings::settle_late(tx, &row, now)? {
                        ended.push(*row);
                    }
                }
                Ok((ended, more))
            })
            .await?;
        more = ended.1;
        for row in &ended.0 {
            endings::finished(state, row);
        }
    }
    if more {
        return Ok(Some(now));
    }
    state
        .database()
        .read(|db| -> Result<_, DbError> { Ok(interactions::next_expiry(db)?) })
        .await
}
