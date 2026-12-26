//! The worker `bot-typing`: while a bot has a message to answer, its channel
//! sees that it is writing (`sdk/BOT-CONTRACT.md`, section 5, *Conversations*),
//! or in private the member who wrote to it.
//!
//! It is the notice of a member who types, `TypingChanged`, for the
//! installation's author row. Nobody has to say it: the pending rows do. The
//! worker sleeps while there are none, looks when `calls` rings its alarm, and
//! then again every [`EVERY`], which is inside the life of a notice, so the
//! bot stays shown until its interaction has ended and the last notice has run
//! out. A bot whose worker has gone for good is not writing, whatever is still
//! pending.

use std::time::Duration;

use tracing::warn;

use super::gateway::{self, Presence};
use crate::background::Worker;
use crate::channels::hub::Typing;
use crate::database::DbError;
use crate::events::{Audience, Event};
use crate::permissions::visibility;
use crate::state::AppState;
use crate::values::{Id, Timestamp};

const TARGET: &str = "Stellarr.Api.BotTyping";

/// How often a channel is told again.
const EVERY: Duration = Duration::from_secs(4);

/// The longest the worker sleeps while nothing is pending, as far as it knows.
const LONGEST_SLEEP: Duration = Duration::from_secs(60);

pub fn workers() -> Vec<Worker> {
    vec![Worker::new("bot-typing", |state, stop| async move {
        loop {
            let wait = match pass(&state, Timestamp::now()).await {
                Ok(true) => EVERY,
                Ok(false) => LONGEST_SLEEP,
                Err(error) => {
                    warn!(target: TARGET, "Telling channels that a bot is writing failed: {error}");
                    LONGEST_SLEEP
                }
            };
            tokio::select! {
                () = state.bot_typing_alarm().rung() => {}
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

/// A bot with something to answer in a channel or a conversation.
struct Writer {
    app: Id,
    author: Id,
    name: String,
    channel: Id,
    audience: Audience,
}

/// Tells each channel in which a bot has a message to answer at `now`, and
/// answers whether there was any.
async fn pass(state: &AppState, now: Timestamp) -> Result<bool, DbError> {
    let writers = state
        .database()
        .read(move |db| -> Result<Vec<Writer>, DbError> {
            let mut statement = db.prepare_cached(
                "SELECT DISTINCT i.\"AppId\", n.\"AuthorId\", u.\"DisplayName\", i.\"ServerId\", i.\"ChannelId\",
                        CASE WHEN i.\"Kind\" = 3 THEN i.\"InvokerId\" END
                 FROM \"BotInteractions\" i
                 JOIN \"BotInstallations\" n ON n.\"Id\" = i.\"InstallationId\"
                 JOIN \"Users\" u ON u.\"Id\" = n.\"AuthorId\"
                 WHERE i.\"State\" = 0 AND i.\"ExpiresAt\" > ?1 AND i.\"Kind\" <> 0",
            )?;
            let found: Vec<(Id, Id, String, Id, Id, Option<Id>)> = statement
                .query_map([now], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?))
                })?
                .collect::<rusqlite::Result<_>>()?;
            found
                .into_iter()
                .map(|(app, author, name, server, channel, member)| {
                    Ok(Writer {
                        app,
                        author,
                        name,
                        channel,
                        audience: match member {
                            Some(member) => Audience::Users(vec![member]),
                            None => visibility::audience_of(db, server, channel)?,
                        },
                    })
                })
                .collect()
        })
        .await?;
    let any = !writers.is_empty();
    for writer in writers {
        if gateway::presence(state, writer.app) == Presence::Offline {
            continue;
        }
        state.events().publish(Event::new(
            writer.audience,
            "TypingChanged",
            &Typing::now(writer.channel, writer.author, writer.name),
        ));
    }
    Ok(any)
}
