//! What the catalog reads and writes in the database. Every function runs in
//! the caller's transaction or connection.

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::manifest::{self, BotManifest};
use crate::http::ApiError;
use crate::values::{Id, Timestamp};

/// An entry of the catalog, without its credential.
#[derive(Debug, Clone)]
pub struct App {
    pub id: Id,
    pub slug: String,
    pub current_version: String,
    pub operator_name: String,
    pub operator_url: String,
    pub paired: bool,
    pub enabled: bool,
}

const APP_COLUMNS: &str = "\"Id\", \"Slug\", \"CurrentVersion\", \"OperatorName\", \"OperatorUrl\",
    \"PairedAt\" IS NOT NULL, \"IsEnabled\"";

fn app_from(row: &Row<'_>) -> rusqlite::Result<App> {
    Ok(App {
        id: row.get(0)?,
        slug: row.get(1)?,
        current_version: row.get(2)?,
        operator_name: row.get(3)?,
        operator_url: row.get(4)?,
        paired: row.get(5)?,
        enabled: row.get(6)?,
    })
}

pub fn find(db: &Connection, id: Id) -> rusqlite::Result<Option<App>> {
    db.query_row(
        &format!("SELECT {APP_COLUMNS} FROM \"BotApps\" WHERE \"Id\" = ?1"),
        [id],
        app_from,
    )
    .optional()
}

pub fn find_by_slug(db: &Connection, slug: &str) -> rusqlite::Result<Option<App>> {
    db.query_row(
        &format!("SELECT {APP_COLUMNS} FROM \"BotApps\" WHERE \"Slug\" = ?1"),
        [slug],
        app_from,
    )
    .optional()
}

pub fn list(db: &Connection) -> rusqlite::Result<Vec<App>> {
    db.prepare(&format!(
        "SELECT {APP_COLUMNS} FROM \"BotApps\" ORDER BY \"Slug\""
    ))?
    .query_map([], app_from)?
    .collect()
}

/// A revision the operator approved: the bytes that were submitted and their
/// digest.
#[derive(Debug, Clone)]
pub struct Revision {
    pub digest: String,
    pub text: String,
}

impl Revision {
    /// The manifest the stored bytes make. They passed the parser when they
    /// were approved, so a failure here is a damaged row.
    pub fn manifest(&self) -> Result<BotManifest, ApiError> {
        manifest::parse(self.text.as_bytes())
            .map_err(|error| ApiError::internal(format!("a stored bot manifest: {error}")))
    }
}

pub fn revision(db: &Connection, app: Id, version: &str) -> rusqlite::Result<Option<Revision>> {
    db.query_row(
        "SELECT \"Digest\", \"Manifest\" FROM \"BotRevisions\"
         WHERE \"AppId\" = ?1 AND \"Version\" = ?2",
        params![app, version],
        |row| {
            Ok(Revision {
                digest: row.get(0)?,
                text: row.get(1)?,
            })
        },
    )
    .optional()
}

/// The revision an application is at, which has to exist.
pub fn current(db: &Connection, app: &App) -> Result<Revision, ApiError> {
    revision(db, app.id, &app.current_version)?.ok_or_else(|| {
        ApiError::internal(format!("bot {} has no revision {}", app.slug, app.current_version))
    })
}

pub fn add_revision(
    db: &Connection,
    app: Id,
    manifest: &BotManifest,
    digest: &str,
    text: &str,
    now: Timestamp,
) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO \"BotRevisions\" (\"AppId\", \"Version\", \"Digest\", \"Manifest\", \"ApprovedAt\")
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![app, manifest.version, digest, text, now],
    )?;
    Ok(())
}

/// An installation as far as the catalog needs to know it.
#[derive(Debug, Clone)]
pub struct Installation {
    pub id: Id,
    pub author: Id,
    pub version: String,
}

pub fn installations(db: &Connection, app: Id) -> rusqlite::Result<Vec<Installation>> {
    db.prepare(
        "SELECT \"Id\", \"AuthorId\", \"Version\" FROM \"BotInstallations\"
         WHERE \"AppId\" = ?1 ORDER BY \"CreatedAt\", \"Id\"",
    )?
    .query_map([app], |row| {
        Ok(Installation {
            id: row.get(0)?,
            author: row.get(1)?,
            version: row.get(2)?,
        })
    })?
    .collect()
}

/// The servers that have an installation of the application, each once.
pub fn servers(db: &Connection, app: Id) -> rusqlite::Result<Vec<Id>> {
    db.prepare("SELECT DISTINCT \"ServerId\" FROM \"BotInstallations\" WHERE \"AppId\" = ?1")?
        .query_map([app], |row| row.get(0))?
        .collect()
}

/// An entry of the catalog with what its answer needs: its current manifest
/// and how many installations an edit of the operator would suspend.
#[derive(Debug, Clone)]
pub struct Entry {
    pub app: App,
    pub manifest: BotManifest,
    pub installations: i64,
}

pub fn entry(db: &Connection, app: App) -> Result<Entry, ApiError> {
    let manifest = current(db, &app)?.manifest()?;
    let installations = db.query_row(
        "SELECT COUNT(*) FROM \"BotInstallations\" WHERE \"AppId\" = ?1",
        [app.id],
        |row| row.get(0),
    )?;
    Ok(Entry {
        app,
        manifest,
        installations,
    })
}

/// An installation of an application on a server, as the owner's routes and
/// the worker that watches the revision limits read it.
#[derive(Debug, Clone)]
pub struct Held {
    pub id: Id,
    pub server: Id,
    pub app: Id,
    pub author: Id,
    /// The revision the owner accepted.
    pub version: String,
    /// The operator the owner accepted.
    pub operator_name: String,
    pub operator_url: String,
}

const HELD_COLUMNS: &str = "\"Id\", \"ServerId\", \"AppId\", \"AuthorId\", \"Version\", \"OperatorName\", \"OperatorUrl\"";

fn held_from(row: &Row<'_>) -> rusqlite::Result<Held> {
    Ok(Held {
        id: row.get(0)?,
        server: row.get(1)?,
        app: row.get(2)?,
        author: row.get(3)?,
        version: row.get(4)?,
        operator_name: row.get(5)?,
        operator_url: row.get(6)?,
    })
}

/// The installation of the application on the server, if it has one.
pub fn held(db: &Connection, server: Id, app: Id) -> rusqlite::Result<Option<Held>> {
    db.query_row(
        &format!(
            "SELECT {HELD_COLUMNS} FROM \"BotInstallations\" WHERE \"ServerId\" = ?1 AND \"AppId\" = ?2"
        ),
        params![server, app],
        held_from,
    )
    .optional()
}

/// Every installation on the server.
pub fn held_on(db: &Connection, server: Id) -> rusqlite::Result<Vec<Held>> {
    db.prepare(&format!(
        "SELECT {HELD_COLUMNS} FROM \"BotInstallations\" WHERE \"ServerId\" = ?1"
    ))?
    .query_map([server], held_from)?
    .collect()
}

/// Every installation of the application, on every server.
pub fn held_of(db: &Connection, app: Id) -> rusqlite::Result<Vec<Held>> {
    db.prepare(&format!(
        "SELECT {HELD_COLUMNS} FROM \"BotInstallations\" WHERE \"AppId\" = ?1"
    ))?
    .query_map([app], held_from)?
    .collect()
}

/// One installation of the application, by its id.
pub fn held_by_id(db: &Connection, app: Id, id: Id) -> rusqlite::Result<Option<Held>> {
    db.query_row(
        &format!(
            "SELECT {HELD_COLUMNS} FROM \"BotInstallations\" WHERE \"Id\" = ?1 AND \"AppId\" = ?2"
        ),
        params![id, app],
        held_from,
    )
    .optional()
}

/// The installation an author row stands for, while it is there.
pub fn held_by_author(db: &Connection, author: Id) -> rusqlite::Result<Option<Held>> {
    db.query_row(
        &format!("SELECT {HELD_COLUMNS} FROM \"BotInstallations\" WHERE \"AuthorId\" = ?1"),
        [author],
        held_from,
    )
    .optional()
}

/// The key that derives the ids the installation's bot sees instead of an
/// account's (`invoke::actor_id`).
pub fn actor_key(db: &Connection, installation: Id) -> rusqlite::Result<Vec<u8>> {
    db.query_row(
        "SELECT \"ActorKey\" FROM \"BotInstallations\" WHERE \"Id\" = ?1",
        [installation],
        |row| row.get(0),
    )
}

/// Every installation of every server.
pub fn held_everywhere(db: &Connection) -> rusqlite::Result<Vec<Held>> {
    db.prepare(&format!("SELECT {HELD_COLUMNS} FROM \"BotInstallations\""))?
        .query_map([], held_from)?
        .collect()
}

/// The two lists of channels a server's owner keeps for an installation.
/// Neither gives the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// Where its commands can be invoked and answered.
    Commands,
    /// Where it may post on its own (`sends`).
    Messages,
}

impl Purpose {
    fn table(self) -> &'static str {
        match self {
            Purpose::Commands => "BotInstallationChannels",
            Purpose::Messages => "BotInstallationMessageChannels",
        }
    }
}

/// The channels an installation has for `purpose`, in the order the server
/// lists them.
pub fn channels_for(
    db: &Connection,
    installation: Id,
    purpose: Purpose,
) -> rusqlite::Result<Vec<Id>> {
    db.prepare(&format!(
        "SELECT g.\"ChannelId\" FROM \"{}\" g
         LEFT JOIN \"Channels\" c ON c.\"Id\" = g.\"ChannelId\"
         WHERE g.\"InstallationId\" = ?1 ORDER BY c.\"Position\", g.\"ChannelId\"",
        purpose.table()
    ))?
    .query_map([installation], |row| row.get(0))?
    .collect()
}

/// The channels an installation may answer in, in the order the server lists
/// them.
pub fn channels(db: &Connection, installation: Id) -> rusqlite::Result<Vec<Id>> {
    channels_for(db, installation, Purpose::Commands)
}

/// The channels an installation may post in on its own, whether or not its
/// revision still lets it.
pub fn message_channels(db: &Connection, installation: Id) -> rusqlite::Result<Vec<Id>> {
    channels_for(db, installation, Purpose::Messages)
}

pub fn add_channel(
    db: &Connection,
    installation: Id,
    purpose: Purpose,
    channel: Id,
) -> rusqlite::Result<()> {
    db.execute(
        &format!(
            "INSERT INTO \"{}\" (\"InstallationId\", \"ChannelId\") VALUES (?1, ?2)",
            purpose.table()
        ),
        params![installation, channel],
    )?;
    Ok(())
}

pub fn remove_channel(
    db: &Connection,
    installation: Id,
    purpose: Purpose,
    channel: Id,
) -> rusqlite::Result<()> {
    db.execute(
        &format!(
            "DELETE FROM \"{}\" WHERE \"InstallationId\" = ?1 AND \"ChannelId\" = ?2",
            purpose.table()
        ),
        params![installation, channel],
    )?;
    Ok(())
}

/// Whether `hash` is still the application's credential and the application is
/// enabled: what a connection that was let in with it asks again before it
/// changes anything.
pub fn credential_stands(db: &Connection, app: Id, hash: &str) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS (SELECT 1 FROM \"BotApps\"
         WHERE \"Id\" = ?1 AND \"CredentialHash\" = ?2 AND \"IsEnabled\" = 1)",
        params![app, hash],
        |row| row.get(0),
    )
}

/// When the first revision newer than `pinned` was approved: the moment the
/// count of days a superseded revision stays supported starts. Versions are
/// approved in rising order, so the lowest version above `pinned` is the first
/// one approved after it. `None` when there is none.
pub fn first_newer_approval(
    db: &Connection,
    app: Id,
    pinned: &str,
) -> rusqlite::Result<Option<Timestamp>> {
    let revisions: Vec<(String, Timestamp)> = db
        .prepare("SELECT \"Version\", \"ApprovedAt\" FROM \"BotRevisions\" WHERE \"AppId\" = ?1")?
        .query_map([app], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut first: Option<(String, Timestamp)> = None;
    for (version, approved) in revisions {
        if manifest::compare_versions(&version, pinned) != Some(std::cmp::Ordering::Greater) {
            continue;
        }
        let earlier = first.as_ref().is_none_or(|(held, _)| {
            manifest::compare_versions(&version, held) == Some(std::cmp::Ordering::Less)
        });
        if earlier {
            first = Some((version, approved));
        }
    }
    Ok(first.map(|(_, approved)| approved))
}

/// How long a superseded revision stays supported: the days the instance owner
/// set in Cockpit (`BotRevisionGraceDays` of the instance server's operations
/// row), 30 when there are none.
pub fn grace(db: &Connection) -> rusqlite::Result<std::time::Duration> {
    let days: Option<Option<i64>> = db
        .query_row(
            "SELECT \"BotRevisionGraceDays\" FROM \"OperationsSettings\"
             WHERE \"ServerId\" = (SELECT \"Id\" FROM \"Servers\" ORDER BY \"CreatedAt\", \"Id\" LIMIT 1)",
            [],
            |row| row.get(0),
        )
        .optional()?;
    let days = days
        .flatten()
        .filter(|days| *days > 0)
        .unwrap_or(crate::instance::operations::DEFAULT_BOT_REVISION_GRACE_DAYS);
    Ok(std::time::Duration::from_secs(days as u64 * 86_400))
}

/// When the limit of the installation's pinned revision runs out, or `None`
/// while it is the current one.
pub fn limit(
    db: &Connection,
    held: &Held,
    app: &App,
    grace: std::time::Duration,
) -> rusqlite::Result<Option<Timestamp>> {
    if held.version == app.current_version {
        return Ok(None);
    }
    Ok(first_newer_approval(db, app.id, &held.version)?.map(|approved| approved.plus(grace)))
}
