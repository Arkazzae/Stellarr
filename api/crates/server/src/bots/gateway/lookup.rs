//! What the gateway reads and writes in the database.

use std::cmp::Ordering;

use rusqlite::{Connection, OptionalExtension, params};

use super::frames::Revisions;
use crate::bots::manifest::compare_versions;
use crate::instance::operations::DEFAULT_BOT_REVISION_GRACE_DAYS;
use crate::permissions::membership::instance_server;
use crate::values::{Id, Timestamp};

/// An application as a credential finds it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Found {
    pub app: Id,
    pub enabled: bool,
}

/// The application whose credential has this hash (`tokens::hash` of the
/// token). A revoked or rotated credential has no row.
pub(super) fn find(db: &Connection, hash: &str) -> rusqlite::Result<Option<Found>> {
    db.query_row(
        "SELECT \"Id\", \"IsEnabled\" FROM \"BotApps\" WHERE \"CredentialHash\" = ?1",
        [hash],
        |row| {
            Ok(Found {
                app: row.get(0)?,
                enabled: row.get(1)?,
            })
        },
    )
    .optional()
}

/// What a credential is worth now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Standing {
    /// Unknown, revoked or rotated.
    Void,
    Disabled,
    Good,
}

/// Whether `hash` is still the credential of `app` and the application is
/// enabled; and, when it is, the first connection completes pairing.
pub(super) fn settle(
    tx: &Connection,
    app: Id,
    hash: &str,
    now: Timestamp,
) -> rusqlite::Result<Standing> {
    let row: Option<(Option<String>, bool)> = tx
        .query_row(
            "SELECT \"CredentialHash\", \"IsEnabled\" FROM \"BotApps\" WHERE \"Id\" = ?1",
            [app],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    Ok(match row {
        Some((Some(stored), enabled)) if stored == hash => {
            if !enabled {
                Standing::Disabled
            } else {
                tx.execute(
                    "UPDATE \"BotApps\" SET \"PairedAt\" = ?2
                     WHERE \"Id\" = ?1 AND \"PairedAt\" IS NULL",
                    params![app, now],
                )?;
                Standing::Good
            }
        }
        _ => Standing::Void,
    })
}

/// The current revision of `app` and every version an installation is pinned
/// to, oldest first by SemVer precedence. `None` when the application is gone.
pub(super) fn revisions(db: &Connection, app: Id) -> rusqlite::Result<Option<Revisions>> {
    let current: Option<String> = db
        .query_row(
            "SELECT \"CurrentVersion\" FROM \"BotApps\" WHERE \"Id\" = ?1",
            [app],
            |row| row.get(0),
        )
        .optional()?;
    let Some(current) = current else {
        return Ok(None);
    };
    let mut pinned: Vec<String> = db
        .prepare(
            "SELECT DISTINCT \"Version\" FROM \"BotInstallations\" WHERE \"AppId\" = ?1",
        )?
        .query_map([app], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    pinned.sort_by(|left, right| {
        compare_versions(left, right)
            .unwrap_or(Ordering::Equal)
            .then_with(|| left.cmp(right))
    });
    Ok(Some(Revisions { current, pinned }))
}

/// How many days a superseded revision stays supported, as Cockpit has it.
pub(super) fn grace_days(db: &Connection) -> rusqlite::Result<i64> {
    let Some(server) = instance_server(db)? else {
        return Ok(DEFAULT_BOT_REVISION_GRACE_DAYS);
    };
    let days: Option<Option<i64>> = db
        .query_row(
            "SELECT \"BotRevisionGraceDays\" FROM \"OperationsSettings\" WHERE \"ServerId\" = ?1",
            [server],
            |row| row.get(0),
        )
        .optional()?;
    Ok(days.flatten().unwrap_or(DEFAULT_BOT_REVISION_GRACE_DAYS))
}
