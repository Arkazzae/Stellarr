//! The seams of the catalog towards the parts of the bot feature that come
//! after it. Each function does nothing yet, or answers the neutral value, and
//! is called wherever `sdk/BOT-CONTRACT.md` requires what it will do. The
//! package that fills it replaces the body and leaves the call sites alone.

use rusqlite::Connection;

use crate::state::AppState;
use crate::values::Id;

/// What a set of pending interactions to invalidate is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Every pending interaction of the application, on every server.
    Application(Id),
    /// Every pending interaction of one installation, in every channel.
    Installation(Id),
    /// The pending interactions of one installation in one channel.
    Channel { installation: Id, channel: Id },
}

/// The list of manifest versions that installations are pinned to, or the
/// current one, changed: an approval now, and later an acceptance, an uninstall
/// and a limit that ran out. Filled by the gateway package (B5), which sends
/// the connected worker `revisions.changed`; the installation package (B4)
/// calls it at its own points.
pub fn revisions_changed(state: &AppState, app: Id) {
    super::gateway::revisions_changed(state, app);
}

/// Closes the connection of the application's worker with `code`: 4401 after a
/// rotation, a change of operator and a removal, 4403 after a disable. Called
/// after the change has committed. Filled by the gateway package (B5).
pub fn close_connection(state: &AppState, app: Id, code: u16) {
    super::gateway::close(state, app, code);
}

/// Marks the pending interactions of `scope` invalid, in the transaction of the
/// change that makes them so (a disable, a change of operator, a rotation, a
/// removal), so that a reply cannot commit after it. Filled by the endings
/// package (B8), which owns the interaction rows.
pub fn invalidate_pending(_tx: &Connection, _scope: Scope) -> rusqlite::Result<()> {
    Ok(())
}

/// Whether the application's worker is connected now. A worker whose
/// connection closed a moment ago is not (`gateway::presence` tells that
/// apart).
pub fn is_online(state: &AppState, app: Id) -> bool {
    super::gateway::presence(state, app) == super::gateway::Presence::Online
}

/// Whether the application's worker answers its invocations: false while the
/// breaker of the endings package (B8) has stopped dispatching to it. True
/// until then.
pub fn is_answering(_state: &AppState, _app: Id) -> bool {
    true
}
