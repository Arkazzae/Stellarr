//! The hub events of the bot catalog.

use std::collections::HashSet;

use serde::Serialize;

use crate::events::{Audience, Event};
use crate::state::AppState;
use crate::values::Id;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CommandsChanged {
    server_id: Id,
}

/// Tells every member connected to each of `servers` that the commands bots
/// offer there may have changed, so their clients read the list again
/// (Appendix C.1). Call it after the change has committed.
pub fn commands_changed(state: &AppState, servers: &[Id]) {
    let mut told = HashSet::new();
    for &server in servers {
        if told.insert(server) {
            state.events().publish(Event::new(
                Audience::Server(server),
                "ChannelCommandsChanged",
                &CommandsChanged { server_id: server },
            ));
        }
    }
}
