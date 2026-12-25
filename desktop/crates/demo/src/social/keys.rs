//! The conversation field among its controls, and whether a paste there
//! brings files.
use super::*;

/// The places of `buttons` in the web's order for the conversation field:
/// the field comes right after the plus. The hit list keeps the field last
/// so the buttons drawn over it win a press; only the order a screen reader
/// finds them in moves it.
pub(super) fn field_order(buttons: &[&Button], composing: bool) -> Vec<usize> {
    let mut order: Vec<usize> = (0..buttons.len()).collect();
    if composing
        && let Some(field) = buttons.iter().position(|b| **b == Button::Input)
        && let Some(plus) = (buttons.iter())
            .position(|b| **b == Button::Write(Control::CodeOff))
            .or(buttons
                .iter()
                .position(|b| **b == Button::Write(Control::Language)))
            .or(buttons.iter().position(|b| **b == Button::Browse))
        && plus < field
    {
        // The draft's time stands between the plus and the words, as the
        // web's chip does; over code its head stands in the plus's place.
        let lead = buttons
            .iter()
            .position(|b| **b == Button::DropTime)
            .filter(|&chip| plus < chip && chip < field)
            .unwrap_or(plus);
        order.remove(field);
        order.insert(lead + 1, field);
    }
    order
}

impl ChatScene {
    /// Whether a paste in the conversation brings files: the field has the
    /// keyboard and takes them as a drop would.
    pub(crate) fn dm_pastes(&self) -> bool {
        let p = &self.social;
        self.takes_files()
            && !self.grid_has_keys()
            && self.field_has_keys()
            && matches!(p.home.focus, None | Some(Button::Input))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::{Snapshot, Target};

    #[test]
    fn the_field_keeps_the_keyboard_and_names_follow_the_web() {
        let mut scene = super::super::composer::dm_plain(960, 640);
        scene.focus_on(Button::Input);
        assert!(scene.dm_pastes());
        // Also once something is written in it.
        scene.event(Event::Text("Hej".into()), 0);
        scene.event(Event::Tab { reverse: false }, 0);
        assert!(scene.dm_pastes() && scene.social.field.body == "Hej");
        let tree = Snapshot::new(1., None, Some(&scene));
        let label = |b: Button| {
            let i = scene
                .social_buttons()
                .iter()
                .position(|c| c.0 == b)
                .unwrap();
            let at = tree
                .items
                .iter()
                .position(|item| *item.target() == Target::Social(i))
                .unwrap();
            (at, tree.items[at].node.label().unwrap().to_owned())
        };
        let (plus, _) = label(Button::Browse);
        let (field, name) = label(Button::Input);
        let (emoji, emoji_name) = label(Button::Emoji);
        assert!(plus < field && field < emoji);
        assert!(name.starts_with("Napisz do @"), "{name}");
        assert_eq!(emoji_name, web!("emoji.open"));
        scene.event(Event::Key(Key::Enter), 0);
        assert!(matches!(
            scene.take_action(),
            Some(Action::Social(Op::Send { .. }))
        ));
    }
}
