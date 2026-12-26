//! The seams of the catalog and the installations towards the gateway and the
//! endings: what they call wherever `sdk/BOT-CONTRACT.md` requires that a
//! connection closes, that a worker is told, that pending interactions end, or
//! that an invocation is let in.

use std::time::Duration;

use rusqlite::Connection;
use tokio::time::Instant;

use super::endings::{self, End, Ended};
use super::interactions::{self, Interaction};
use crate::state::AppState;
use crate::values::{Id, Timestamp};

/// What a set of pending interactions to invalidate is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Every pending interaction of the application, on every server.
    Application(Id),
    /// Every pending interaction of one installation, in every channel.
    Installation(Id),
    /// The pending interactions of one installation in one channel, or in one
    /// member's conversation with it.
    Channel { installation: Id, channel: Id },
    /// The pending interactions that one message called for.
    Message(Id),
}

/// What the application's worker is told of its installations changed: the
/// revisions they are pinned to or the current one (an approval, an
/// acceptance, an uninstall, a limit that ran out), or where it may post (those
/// and a change of the channels). The gateway reads both again and sends the
/// connected worker `revisions.changed` and `destinations.changed` for what is
/// different.
pub fn installations_changed(state: &AppState, app: Id) {
    super::gateway::look_again(state, app);
    super::playing::recheck(state, Some(app));
}

/// A channel or a server is gone, and with it whatever bots had there. Every
/// connected worker's news is looked at again, since the rows that said whose
/// it was went with it. Called after the commit.
pub fn places_gone(state: &AppState) {
    super::gateway::look_again_all(state);
    super::playing::recheck(state, None);
}

/// Closes the connection of the application's worker with `code`: 4401 after a
/// rotation, a change of operator and a removal, 4403 after a disable. Its bot
/// leaves the voice channels it plays in. Called after the change has
/// committed. Filled by the gateway package (B5).
pub fn close_connection(state: &AppState, app: Id, code: u16) {
    super::gateway::close(state, app, code);
    super::playing::end_all(state, app);
}

/// Marks the pending interactions of `scope` invalid, in the transaction of the
/// change that makes them so (a disable, a change of operator, a rotation, a
/// removal, an uninstall, a deselected channel, the deletion of the message that
/// called a bot), so that a reply cannot commit after it. Each one gives the
/// invoker's slow-mode time back (`endings::end`).
///
/// It answers the rows it ended, which the caller hands to [`tell_invokers`]
/// after its transaction has committed: nothing is told from inside it.
pub fn invalidate_pending(tx: &Connection, scope: Scope) -> rusqlite::Result<Vec<Interaction>> {
    let pending = match scope {
        Scope::Application(app) => interactions::pending_of_application(tx, app)?,
        Scope::Installation(installation) => interactions::pending_of_installation(tx, installation)?,
        Scope::Channel { installation, channel } => interactions::pending_in_channel(tx, installation, channel)?,
        Scope::Message(message) => interactions::pending_of_message(tx, message)?,
    };
    let now = Timestamp::now();
    let mut ended = Vec::new();
    for row in pending {
        if let Ended::Now(row) = endings::end(tx, row.id, End::Invalid, now)? {
            ended.push(*row);
        }
    }
    Ok(ended)
}

/// Tells the invokers of interactions that [`invalidate_pending`] ended, each
/// `CommandFinished` with the outcome `invalid`. Called after the commit.
pub fn tell_invokers(state: &AppState, ended: &[Interaction]) {
    for row in ended {
        endings::finished(state, row);
    }
}

/// Whether the application's worker is connected now. A worker whose
/// connection closed a moment ago is not (`gateway::presence` tells that
/// apart).
pub fn is_online(state: &AppState, app: Id) -> bool {
    super::gateway::presence(state, app) == super::gateway::Presence::Online
}

/// Whether the application's worker answers its invocations: false from the
/// moment the breaker (`breaker`) has stopped dispatching to it until an answer
/// closes it again, the pause being over or not. Cockpit's `answering`.
pub fn is_answering(state: &AppState, app: Id) -> bool {
    state.bot_gateway().breaker().answering(app)
}

/// Whether an invocation of the application is let in now: the breaker is
/// closed, or its pause is over and no trial is under way. Asking claims
/// nothing; [`claim_trial`] does, once the invocation has been accepted.
pub fn may_dispatch(state: &AppState, app: Id) -> bool {
    state.bot_gateway().breaker().may_dispatch(app, Instant::now())
}

/// The invocation `interaction` was accepted with `window` to be answered in:
/// when the breaker is open it is the trial. Called in the transaction that
/// accepted it.
pub fn claim_trial(state: &AppState, app: Id, interaction: Id, window: Duration) {
    state.bot_gateway().breaker().claim(app, interaction, window, Instant::now());
}
