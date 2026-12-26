//! The accounts that stand for the author of a message an integration posts:
//! one per webhook, one per bot installation.
//!
//! An author row is a `Users` row of the kind the Discord import makes for its
//! placeholders: `Origin` is `webhook` or `bot`, it is disabled, has no
//! password and no address, and belongs to no server as a member. Every route
//! that finds a person answers it as an account that is not there; the
//! username has a colon, which registration allows in no name, so nobody can
//! hold or take it. What the row is, and the server it belongs to, are in
//! `IntegrationAuthors`, which outlives the webhook or installation, and the
//! server, for as long as a message or a member's private conversation with the
//! bot refers to the row.
//!
//! This module makes, renames, describes and retires the rows, serves the
//! card a client shows when an author's name is opened, and says which rows
//! nothing refers to any more (the housekeeping's sweep). Posting as one is
//! [`crate::messages::post::post_integration`].

mod card;
#[cfg(test)]
mod tests;

use rusqlite::{Connection, params};

use crate::http::Endpoints;
use crate::values::{Id, Timestamp};

/// What an author row stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Webhook,
    Bot,
}

impl Kind {
    /// What `IntegrationAuthors.Kind` and `Messages.IntegrationKind` hold.
    pub const fn code(self) -> i64 {
        match self {
            Kind::Webhook => 1,
            Kind::Bot => 2,
        }
    }

    pub const fn from_code(code: i64) -> Option<Kind> {
        match code {
            1 => Some(Kind::Webhook),
            2 => Some(Kind::Bot),
            _ => None,
        }
    }

    /// The `Origin` of the account, and the label on the wire.
    pub const fn name(self) -> &'static str {
        match self {
            Kind::Webhook => "webhook",
            Kind::Bot => "bot",
        }
    }

    /// The generated username of the row, which no registration can produce:
    /// a colon is not a name character. `owner` is the id of the webhook or of
    /// the installation.
    pub fn username(self, owner: Id) -> String {
        format!("{}:{owner}", self.name())
    }
}

/// The operator a bot's installation was last accepted for, as the card names
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Operator {
    pub name: String,
    pub url: String,
}

/// Which accounts the housekeeping may delete: the author rows of webhooks
/// that no webhook names and of bots that no installation names, when no
/// message has them as its author and nobody a conversation with them. A condition on a `Users` row, for
/// `housekeeping::expired`. No trigger deletes an author row: a deleted
/// channel or server takes its messages and its webhooks and installations
/// through triggers and cascades whose order is not promised, so this sweep
/// collects what the routes' own [`retire_author`] did not.
pub(crate) const UNNAMED_AUTHORS: &str = "(
        (\"Origin\" = 'webhook'
            AND NOT EXISTS (SELECT 1 FROM \"Webhooks\" w WHERE w.\"AuthorId\" = \"Users\".\"Id\"))
        OR (\"Origin\" = 'bot'
            AND NOT EXISTS (SELECT 1 FROM \"BotInstallations\" b WHERE b.\"AuthorId\" = \"Users\".\"Id\"))
    )
    AND NOT EXISTS (SELECT 1 FROM \"Messages\" m WHERE m.\"AuthorId\" = \"Users\".\"Id\")
    AND NOT EXISTS (SELECT 1 FROM \"DirectConversations\" c WHERE c.\"UserAId\" = \"Users\".\"Id\" OR c.\"UserBId\" = \"Users\".\"Id\")";

/// Makes the account that authors the messages of a webhook or a bot
/// installation of `server`, and returns its id. `owner` is the id of that
/// webhook or installation, which the username carries, and `name` is the name
/// it posts under (the caller has checked it: at most 64 UTF-8 bytes). Runs in
/// the caller's transaction.
///
/// Every column of `Users` that has no default is filled as the Discord
/// import fills a placeholder's: nothing to sign in with, nothing to be found
/// by.
pub fn create_author(
    db: &Connection,
    kind: Kind,
    server: Id,
    owner: Id,
    name: &str,
) -> rusqlite::Result<Id> {
    let id = Id::random();
    let username = kind.username(owner);
    db.execute(
        "INSERT INTO \"Users\" (\"Id\", \"Username\", \"NormalizedUsername\", \"DisplayName\", \"PasswordHash\", \"Email\", \"NormalizedEmail\",
             \"ProviderVerifiedEmail\", \"IsDisabled\", \"SessionVersion\", \"SecurityRecoveryRequired\", \"AvatarColor\", \"CreatedAt\",
             \"AvatarUrl\", \"BannerUrl\", \"WallpaperUrl\", \"CustomStatus\", \"Bio\", \"Pronouns\", \"Origin\")
         VALUES (?1, ?2, ?3, ?4, NULL, NULL, NULL, NULL, 1, 0, 0, ?5, ?6, NULL, NULL, NULL, NULL, NULL, NULL, ?7)",
        params![
            id,
            username,
            stellarr_unicode::to_upper(&username),
            name,
            format!("oklch(0.58 0.14 {})", crate::accounts::avatar_hue(id)),
            Timestamp::now(),
            kind.name()
        ],
    )?;
    db.execute(
        "INSERT INTO \"IntegrationAuthors\" (\"UserId\", \"ServerId\", \"Kind\", \"Slug\", \"OperatorName\", \"OperatorUrl\")
         VALUES (?1, ?2, ?3, NULL, NULL, NULL)",
        params![id, server, kind.code()],
    )?;
    Ok(id)
}

/// Gives the author row a new name. Messages it already posted show it from
/// now on, as an account's name does. A row that is not an author row is left
/// as it is.
pub fn rename_author(db: &Connection, author: Id, name: &str) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE \"Users\" SET \"DisplayName\" = ?2
         WHERE \"Id\" = ?1 AND \"Origin\" IN ('webhook', 'bot')",
        params![author, name],
    )?;
    Ok(())
}

/// Records the slug and the operator that a bot's card shows: the catalog slug
/// of the application, and the operator its installation's owner accepted.
pub fn describe_author(
    db: &Connection,
    author: Id,
    slug: &str,
    operator: &Operator,
) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE \"IntegrationAuthors\" SET \"Slug\" = ?2, \"OperatorName\" = ?3, \"OperatorUrl\" = ?4
         WHERE \"UserId\" = ?1",
        params![author, slug, operator.name, operator.url],
    )?;
    Ok(())
}

/// Ends the author row of a webhook or an installation that is going. The row
/// is deleted when no message has it as its author and no member a conversation
/// with it, and says so; otherwise it stays, with its last name and its
/// description, for as long as one does (`Messages.AuthorId` is a restricting
/// foreign key, and a conversation would go with it), and the housekeeping
/// collects it after the last of them.
pub fn retire_author(db: &Connection, author: Id) -> rusqlite::Result<bool> {
    let deleted = db.execute(
        "DELETE FROM \"Users\"
         WHERE \"Id\" = ?1 AND \"Origin\" IN ('webhook', 'bot')
           AND NOT EXISTS (SELECT 1 FROM \"Messages\" m WHERE m.\"AuthorId\" = ?1)
           AND NOT EXISTS (SELECT 1 FROM \"DirectConversations\" c WHERE c.\"UserAId\" = ?1 OR c.\"UserBId\" = ?1)",
        [author],
    )?;
    Ok(deleted > 0)
}

pub fn routes() -> Endpoints {
    Endpoints::new()
        .get("/api/integrations/{id}", card::read)
        .authorized()
}
