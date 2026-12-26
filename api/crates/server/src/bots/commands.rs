//! What a member may invoke in a channel now, and which bots they can call
//! there (`sdk/BOT-CONTRACT.md`, section 4 point 2, section 5, *Conversations*,
//! and Appendix C.1), and the route that lists both:
//! `GET /api/channels/{channelId}/commands`.
//!
//! [`ground`] and [`exposed`] are the checks, which the listing, the
//! invocation (`invoke`), a message that calls a bot (`calls`) and a read
//! (`reading`) share, so that a command or a bot is callable exactly when it is
//! listed, bar the one thing the listing adds: a worker that is not there.
//!
//! A command is exposed when:
//!
//! - the channel is a text channel the caller sees, and the caller holds
//!   `sendMessages` in it, and their account is enabled and not held for
//!   security recovery (the reply commits without their session);
//! - the application is enabled, and its installation is `active`
//!   ([`installations::standing`]: the accepted operator is the recorded one,
//!   the pinned revision is inside its limit, a channel is selected) with this
//!   channel among the selected ones;
//! - the pinned revision has the command and the current revision still names
//!   it. The command is then in the pinned revision's shape, options included.
//!
//! A bot can be mentioned, and may read the recent messages while it answers,
//! when the first two hold and both revisions ask for the permission.
//!
//! Whether the worker is there is not part of that: it decides what the
//! listing shows (`Offline` hides the bot's commands) and whether an invocation
//! is answered 503, but not whether the command exists.

use std::time::Duration;

use axum::extract::State;
use serde::Serialize;

use super::{installations, playing};
use super::manifest::{BotCommand, BotManifest, BotOption, HISTORY, MENTIONS};
use super::store::{self, App, Held as Installation};
use crate::auth::Caller;
use crate::http::{ApiError, ApiResult, Json, Path};
use crate::permissions::authorization::{Held, held_in_channel};
use crate::permissions::membership::ActiveServer;
use crate::permissions::privileges::SEND_MESSAGES;
use crate::permissions::visibility::{self, ChannelKind, ChannelPlace};
use crate::scheduled::store::author_may_post;
use crate::state::AppState;
use crate::values::{Id, Timestamp};

/// A text channel the caller sees, and what they may do in it.
pub struct Ground {
    pub place: ChannelPlace,
    /// What the caller holds there.
    pub held: Held,
    /// Whether the caller may invoke a command at all: they may send messages
    /// there and their account may speak.
    pub may_invoke: bool,
}

/// The channel as the caller stands in it, or none when they do not see a text
/// channel of `server` by that id (the answer is then 404).
pub fn ground(
    db: &rusqlite::Connection,
    user: Id,
    server: Id,
    channel: Id,
) -> rusqlite::Result<Option<Ground>> {
    let Some(place) = visibility::find(db, user, server, channel, Some(ChannelKind::Text))? else {
        return Ok(None);
    };
    let held = held_in_channel(db, user, &place)?;
    let may_invoke = held.views() && held.has(SEND_MESSAGES) && author_may_post(db, user)?;
    Ok(Some(Ground {
        place,
        held,
        may_invoke,
    }))
}

/// An installation that members can call in the channel, by a command or by a
/// mention, or that one of them can write to in private (`private`).
pub struct Exposed {
    pub installation: Installation,
    pub app: App,
    /// The revision the installation is pinned to.
    pub pinned: BotManifest,
    /// The commands of the pinned revision that the current one still names.
    pub commands: Vec<BotCommand>,
    /// Whether a mention or a reply calls it.
    pub mentions: bool,
    /// Whether it may read the recent messages of the channel, or of the
    /// conversation, while it answers.
    pub history: bool,
    /// Whether it may play in the voice channel of a member who calls it.
    pub plays: bool,
}

/// The revision an installation is pinned to and the current one, while the
/// installation is active and its application is enabled. `placed` is whether it
/// has somewhere to be called.
pub(super) fn active(
    db: &rusqlite::Connection,
    installation: &Installation,
    app: &App,
    placed: bool,
    grace: Duration,
    now: Timestamp,
) -> Result<Option<(BotManifest, BotManifest)>, ApiError> {
    if !app.enabled {
        return Ok(None);
    }
    let limit = store::limit(db, installation, app, grace)?;
    if installations::standing(installation, app, limit, placed, now) != "active" {
        return Ok(None);
    }
    let pinned = store::revision(db, app.id, &installation.version)?
        .ok_or_else(|| {
            ApiError::internal(format!(
                "installation {} is pinned to a revision that is gone",
                installation.id
            ))
        })?
        .manifest()?;
    Ok(Some((pinned, store::current(db, app)?.manifest()?)))
}

/// Whether the bot behind an author row answers mentions on its server now, and
/// whether it reads the recent messages when it is called: what its card says.
/// Neither, for an author whose installation is gone.
pub fn conversation_rights(db: &rusqlite::Connection, author: Id) -> Result<(bool, bool), ApiError> {
    let Some(installation) = store::held_by_author(db, author)? else {
        return Ok((false, false));
    };
    let Some(app) = store::find(db, installation.app)? else {
        return Ok((false, false));
    };
    let placed = !store::channels(db, installation.id)?.is_empty();
    let revisions = active(db, &installation, &app, placed, store::grace(db)?, Timestamp::now())?;
    Ok(revisions.map_or((false, false), |(pinned, current)| {
        let both = |permission: &str| pinned.may(permission) && current.may(permission);
        (both(MENTIONS), both(HISTORY))
    }))
}

/// Every installation that can be called in the channel by a caller who may
/// invoke (the caller has checked [`Ground::may_invoke`]), whether or not its
/// worker is there.
pub fn exposed(db: &rusqlite::Connection, ground: &Ground, now: Timestamp) -> Result<Vec<Exposed>, ApiError> {
    let grace = store::grace(db)?;
    let mut found = Vec::new();
    for installation in store::held_on(db, ground.place.server)? {
        let Some(app) = store::find(db, installation.app)? else {
            continue;
        };
        if !store::channels(db, installation.id)?.contains(&ground.place.id) {
            continue;
        }
        let Some((pinned, current)) = active(db, &installation, &app, true, grace, now)? else {
            continue;
        };
        let commands: Vec<BotCommand> = pinned
            .commands
            .iter()
            .filter(|command| current.commands.iter().any(|now| now.name == command.name))
            .cloned()
            .collect();
        let both = |permission: &str| pinned.may(permission) && current.may(permission);
        let (mentions, history, plays) = (both(MENTIONS), both(HISTORY), both(playing::PERMISSION));
        if commands.is_empty() && !mentions {
            continue;
        }
        found.push(Exposed {
            installation,
            app,
            pinned,
            commands,
            mentions,
            history,
            plays,
        });
    }
    Ok(found)
}

#[derive(Serialize)]
struct Bot {
    name: String,
    slug: String,
    #[serde(rename = "authorId")]
    author_id: Id,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Listed {
    installation_id: Id,
    bot: Bot,
    name: String,
    description: String,
    options: Vec<BotOption>,
}

/// A bot the caller can call in the channel.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Callable {
    installation_id: Id,
    name: String,
    slug: String,
    author_id: Id,
    mentions: bool,
    reads_history: bool,
    online: bool,
}

#[derive(Default, Serialize)]
pub(super) struct Listing {
    commands: Vec<Listed>,
    bots: Vec<Callable>,
}

/// The commands the caller may invoke in the channel now, and the bots they can
/// call there. A bot whose worker is gone for good (`Offline`) contributes no
/// command and is listed as not online; one inside the 30 seconds after its
/// connection closed, and one the instance has stopped dispatching to because
/// it answers nothing, keep both.
pub(super) async fn list(
    State(state): State<AppState>,
    caller: Caller,
    ActiveServer(server): ActiveServer,
    Path(channel): Path<Id>,
) -> ApiResult<Json<Listing>> {
    let reading = state.clone();
    let found = state
        .database()
        .read(move |db| -> Result<Option<Listing>, ApiError> {
            let Some(ground) = ground(db, caller.user, server, channel)? else {
                return Ok(None);
            };
            if !ground.may_invoke {
                return Ok(Some(Listing::default()));
            }
            let mut found = exposed(db, &ground, Timestamp::now())?;
            found.sort_by(|a, b| {
                (&a.pinned.name, &a.app.slug, a.installation.id).cmp(&(&b.pinned.name, &b.app.slug, b.installation.id))
            });
            let mut listing = Listing::default();
            for bot in found {
                let online =
                    super::gateway::presence(&reading, bot.app.id) != super::gateway::Presence::Offline;
                listing.bots.push(Callable {
                    installation_id: bot.installation.id,
                    name: bot.pinned.name.clone(),
                    slug: bot.app.slug.clone(),
                    author_id: bot.installation.author,
                    mentions: bot.mentions,
                    reads_history: bot.history,
                    online,
                });
                if !online {
                    continue;
                }
                for command in bot.commands {
                    listing.commands.push(Listed {
                        installation_id: bot.installation.id,
                        bot: Bot {
                            name: bot.pinned.name.clone(),
                            slug: bot.app.slug.clone(),
                            author_id: bot.installation.author,
                        },
                        name: command.name,
                        description: command.description,
                        options: command.options,
                    });
                }
            }
            Ok(Some(listing))
        })
        .await?;
    found.map(Json).ok_or_else(ApiError::not_found)
}
