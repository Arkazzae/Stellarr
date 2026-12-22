//! States of the web's elements that a platform does not pass on as they
//! are, said in the way each of them hears.
use accesskit::{AriaCurrent, Invalid, Node};

/// Whether what the button leads to is the open one, the web's
/// `aria-current="page"`. Windows hears that word, Linux the chosen one.
pub(crate) fn current(node: &mut Node, on: bool) {
    node.set_selected(on);
    if on {
        node.set_aria_current(AriaCurrent::Page);
    }
}

/// What stands in the field was refused, the web's `aria-invalid`, and `why`,
/// after what is said of the field otherwise. Neither platform hears the
/// first yet, so the words have to say it.
pub(crate) fn refuse(node: &mut Node, why: &str) {
    node.set_invalid(Invalid::True);
    let said: Vec<_> = node.description().into_iter().chain([why]).collect();
    let said = said.join(" ");
    node.set_description(said);
}
