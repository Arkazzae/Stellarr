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
