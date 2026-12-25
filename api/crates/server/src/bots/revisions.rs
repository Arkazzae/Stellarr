//! The worker `bot-revisions`: it notices that the limit of a superseded
//! revision has run out (`sdk/BOT-CONTRACT.md`, section 3, *Pinned revisions*)
//! and says so, since an installation past its limit exposes no command.
//!
//! It changes no row. Whether an installation waits for its owner to accept a
//! revision is worked out from the clock whenever it is read
//! (`installations::standing`), so all the worker adds is the news: the
//! servers whose members read the command list again, and the application
//! whose worker is told which revisions to serve.
//!
//! It sleeps to the nearest limit. A request that moves one rings the state's
//! alarm (an approval, an acceptance, an uninstall, the grace setting), and the
//! longest sleep covers a setting that the command line wrote.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use tracing::warn;

use super::{events, hooks, store};
use crate::background::Worker;
use crate::database::DbError;
use crate::state::AppState;
use crate::values::{Id, Timestamp};

const TARGET: &str = "Stellarr.Api.BotRevisions";

/// The longest the worker sleeps without looking.
const LONGEST_SLEEP: Duration = Duration::from_secs(60);

/// Where an installation is, for the news about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Place {
    app: Id,
    server: Id,
}

/// Which installations are behind the current revision, and which of those are
/// past their limit; and when the next limit that is not yet runs out.
#[derive(Debug, Default)]
struct Reading {
    past: HashMap<Id, Place>,
    waiting: HashSet<Id>,
    next: Option<Timestamp>,
}

pub fn workers() -> Vec<Worker> {
    vec![Worker::new("bot-revisions", |state, stop| async move {
        // What the last look found past its limit. The first look only learns
        // it: a restart must not tell every server again what it already knew.
        let mut known: Option<HashMap<Id, Place>> = None;
        loop {
            let wait = match look(&state, &mut known, Timestamp::now()).await {
                Ok(next) => next.map_or(LONGEST_SLEEP, |at| {
                    Timestamp::now().until(at).min(LONGEST_SLEEP)
                }),
                Err(error) => {
                    warn!(target: TARGET, "Looking at the limits of bot revisions failed: {error}");
                    LONGEST_SLEEP
                }
            };
            tokio::select! {
                () = state.bot_revisions_alarm().rung() => {}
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

/// Reads where every installation stands at `now`, tells whom it concerns about
/// what changed since `known`, and answers when the next limit runs out.
///
/// An installation news is made about is one that is past its limit and was not
/// before (the limit ran out, or a shorter setting brought it forward), and one
/// that is behind the current revision and no longer past its limit (a longer
/// setting). One that left because it accepted or was uninstalled is told by the
/// route that did it.
async fn look(
    state: &AppState,
    known: &mut Option<HashMap<Id, Place>>,
    now: Timestamp,
) -> Result<Option<Timestamp>, DbError> {
    let reading = state
        .database()
        .read(move |db| -> Result<Reading, DbError> { Ok(read(db, now)?) })
        .await?;
    if let Some(before) = known.as_ref() {
        let mut told: Vec<Place> = Vec::new();
        for (id, place) in &reading.past {
            if !before.contains_key(id) {
                told.push(*place);
            }
        }
        for (id, place) in before {
            if !reading.past.contains_key(id) && reading.waiting.contains(id) {
                told.push(*place);
            }
        }
        if !told.is_empty() {
            let servers: Vec<Id> = told.iter().map(|place| place.server).collect();
            events::commands_changed(state, &servers);
            let mut apps = HashSet::new();
            for place in &told {
                if apps.insert(place.app) {
                    hooks::installations_changed(state, place.app);
                }
            }
        }
    }
    *known = Some(reading.past);
    Ok(reading.next)
}

fn read(db: &rusqlite::Connection, now: Timestamp) -> rusqlite::Result<Reading> {
    let grace = store::grace(db)?;
    let apps: HashMap<Id, store::App> = store::list(db)?.into_iter().map(|app| (app.id, app)).collect();
    let mut reading = Reading::default();
    for held in store::held_everywhere(db)? {
        let Some(app) = apps.get(&held.app) else {
            continue;
        };
        let Some(limit) = store::limit(db, &held, app, grace)? else {
            continue;
        };
        if limit <= now {
            reading.past.insert(
                held.id,
                Place {
                    app: held.app,
                    server: held.server,
                },
            );
        } else {
            reading.waiting.insert(held.id);
            reading.next = Some(reading.next.map_or(limit, |next| next.min(limit)));
        }
    }
    Ok(reading)
}
