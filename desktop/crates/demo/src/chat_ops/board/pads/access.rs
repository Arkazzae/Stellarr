//! The panel for a screen reader: a dialog named like the button that opens
//! it, with its controls and its notes in the order they stand in.
use super::*;
use crate::accessibility::{Snapshot, Target, typed::Wrap};
use accesskit::{Node, Role};

impl ChatScene {
    pub(crate) fn accessible_board(&self, tree: &mut Snapshot) {
        let (Some(l), Some(v)) = (self.board_layout(), self.voice.as_ref()) else {
            return;
        };
        let p = &self.shell.board.panel;
        let sounds = self.shell.board.sounds.as_ref().map(|b| &b.sounds[..]);
        let sounds = sounds.unwrap_or_default();
        let mut node = Node::new(Role::Dialog);
        node.set_label(web!("voice.soundboard"));
        tree.plain(Target::Read, l.panel, node);
        let outer = tree.enter();
        let says = |tree: &mut Snapshot, text: String| {
            let mut node = Node::new(Role::Label);
            node.set_value(text);
            tree.plain(Target::Read, l.panel, node);
        };
        if v.board_cooldown() > 0 {
            says(tree, cooling(v.board_cooldown()));
        }
        // The line over locked pads, or the one in place of them.
        for size in [12, 13] {
            let lines = l.notes.iter().filter(|n| n.1 == size).map(|n| n.2);
            let text = lines.collect::<Vec<_>>().join(" ");
            if !text.is_empty() {
                says(tree, text);
            }
        }
        for &(part, r) in &l.parts {
            let Some(r) = l.seen(part, r) else { continue };
            let (role, name) = match part {
                Part::Back => (Role::Button, web!("voiceBar.backToCallOptions")),
                Part::Level => (Role::Button, web!("voice.soundboardVolume")),
                Part::Volume => (Role::Slider, web!("voice.soundboardVolume")),
                Part::Find => (Role::SearchInput, web!("voice.soundboardSearch")),
                Part::Pad(i) => (Role::Button, sounds[i].name.as_str()),
                Part::Manage if sounds.is_empty() => (Role::Button, web!("settings.addSound")),
                Part::Manage => (Role::Button, web!("voice.manageSounds")),
            };
            let focused = p.focus == Some(part);
            let node = tree.control(Target::Board(part), r, role, name, focused);
            match part {
                Part::Level => node.set_expanded(p.level),
                Part::Volume => {
                    node.set_numeric_value(f64::from(v.board_volume()));
                    node.set_min_numeric_value(0.);
                    node.set_max_numeric_value(100.);
                    node.set_numeric_value_step(5.);
                }
                Part::Pad(_) if !self.board_ready() => node.set_disabled(),
                Part::Find => tree.typed(&p.search, Wrap::One),
                _ => {}
            }
        }
        tree.leave(outer);
    }
    /// A screen reader's focus on a control of the panel.
    pub(crate) fn board_focus(&mut self, part: Part) -> bool {
        let Some(l) = self.board_layout().filter(|l| l.rect(part).is_some()) else {
            return false;
        };
        self.board_take_keys();
        self.board_reach(&l, part);
        true
    }
}
