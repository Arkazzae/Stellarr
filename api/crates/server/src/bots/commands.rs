//! What a member may invoke in a channel now (`sdk/BOT-CONTRACT.md`, section 4
//! point 2, and Appendix C.1), and the route that lists it:
//! `GET /api/channels/{channelId}/commands`.
//!
//! [`ground`] and [`exposed`] are the checks, which the listing and the
//! invocation (`invoke`) share so that a command is callable exactly when it is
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
//! Whether the worker is there is not part of that: it decides what the
//! listing shows (`Offline` hides the bot's commands) and whether an invocation
//! is answered 503, but not whether the command exists.

use axum::extract::State;
use serde::Serialize;

use super::installations;
use super::manifest::{BotCommand, BotManifest, BotOption};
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

/// An installation that exposes commands in the channel.
pub struct Exposed {
    pub installation: Installation,
    pub app: App,
    /// The revision the installation is pinned to.
    pub pinned: BotManifest,
    /// The commands of the pinned revision that the current one still names.
    pub commands: Vec<BotCommand>,
}

/// Every installation that exposes commands in the channel to a caller who may
/// invoke (the caller has checked [`Ground::may_invoke`]), whether or not its
/// worker is there.
pub fn exposed(db: &rusqlite::Connection, ground: &Ground, now: Timestamp) -> Result<Vec<Exposed>, ApiError> {
    let grace = store::grace(db)?;
    let mut found = Vec::new();
    for installation in store::held_on(db, ground.place.server)? {
        let Some(app) = store::find(db, installation.app)? else {
            continue;
        };
        if !app.enabled {
            continue;
        }
        let channels = store::channels(db, installation.id)?;
        if !channels.contains(&ground.place.id) {
            continue;
        }
        let limit = store::limit(db, &installation, &app, grace)?;
        if installations::standing(&installation, &app, limit, channels.len(), now) != "active" {
            continue;
        }
        let pinned = store::revision(db, app.id, &installation.version)?
            .ok_or_else(|| {
                ApiError::internal(format!(
                    "installation {} is pinned to a revision that is gone",
                    installation.id
                ))
            })?
            .manifest()?;
        let current = store::current(db, &app)?.manifest()?;
        let commands: Vec<BotCommand> = pinned
            .commands
            .iter()
            .filter(|command| current.commands.iter().any(|now| now.name == command.name))
            .cloned()
            .collect();
        if commands.is_empty() {
            continue;
        }
        found.push(Exposed {
            installation,
            app,
            pinned,
            commands,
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

#[derive(Serialize)]
pub(super) struct Listing {
    commands: Vec<Listed>,
}

/// The commands the caller may invoke in the channel now. A bot whose worker
/// is gone for good (`Offline`) contributes none; one inside the 30 seconds
/// after its connection closed, and one the instance has stopped dispatching to
/// because it answers nothing, stay listed.
pub(super) async fn list(
    State(state): State<AppState>,
    caller: Caller,
    ActiveServer(server): ActiveServer,
    Path(channel): Path<Id>,
) -> ApiResult<Json<Listing>> {
    let reading = state.clone();
    let found = state
        .database()
        .read(move |db| -> Result<Option<Vec<Listed>>, ApiError> {
            let Some(ground) = ground(db, caller.user, server, channel)? else {
                return Ok(None);
            };
            if !ground.may_invoke {
                return Ok(Some(Vec::new()));
            }
            let mut found = exposed(db, &ground, Timestamp::now())?;
            found.retain(|bot| {
                super::gateway::presence(&reading, bot.app.id) != super::gateway::Presence::Offline
            });
            found.sort_by(|a, b| {
                (&a.pinned.name, &a.app.slug, a.installation.id).cmp(&(&b.pinned.name, &b.app.slug, b.installation.id))
            });
            let mut listed = Vec::new();
            for bot in found {
                for command in bot.commands {
                    listed.push(Listed {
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
            Ok(Some(listed))
        })
        .await?;
    found
        .map(|commands| Json(Listing { commands }))
        .ok_or_else(ApiError::not_found)
}
