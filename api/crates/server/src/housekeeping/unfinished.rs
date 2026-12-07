//! Objects of activity files whose upload never finished. The server notes a
//! file's object key in `ActivityFileUploads` before it writes the object,
//! and clears the note with the row that keeps the file or with the refusal
//! that takes the object back. A note that stays was left by a server that
//! stopped in between, or by a request cut short: its object, if it was
//! written at all, belongs to nothing.

use std::time::Duration;

use rusqlite::params;

use super::queue::enqueue;
use crate::database::DbError;
use crate::state::AppState;
use crate::values::Timestamp;

/// How long an upload may be under way before its note counts as left
/// behind: far longer than a file of 16 MiB takes to reach the store.
pub(crate) const GRACE: Duration = Duration::from_secs(60 * 60);

/// Queues for deletion the objects of up to `batch` uploads noted more than
/// [`GRACE`] before `now`, and drops their notes, in one transaction: an
/// upload that ends after this finds no note and keeps no row. Says how many
/// went.
pub async fn sweep(state: &AppState, now: Timestamp, batch: usize) -> Result<usize, DbError> {
    let cutoff = now.minus(GRACE);
    super::write(state, move |tx| -> Result<usize, DbError> {
        let keys: Vec<String> = tx
            .prepare(
                "SELECT \"ObjectKey\" FROM \"ActivityFileUploads\" WHERE \"StartedAt\" < ?1
                 ORDER BY \"StartedAt\" LIMIT ?2",
            )?
            .query_map(params![cutoff, batch as i64], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for key in &keys {
            enqueue(tx, key, now)?;
            tx.execute(
                "DELETE FROM \"ActivityFileUploads\" WHERE \"ObjectKey\" = ?1",
                [key],
            )?;
        }
        Ok(keys.len())
    })
    .await
}
