//! The conversation field's keyboard, as the web's composer has it: Tab
//! goes from the plus, and the draft's time when it has one, to the field
//! and on to the field's buttons and Send, and a paste brings files when the
//! field has the keyboard.
use super::*;

/// The places of `buttons` in the web's order for the conversation field:
/// the field comes right after the plus. The hit list keeps the field last
/// so the buttons drawn over it win a press; only the keyboard's order
/// moves it.
pub(super) fn field_order(buttons: &[&Button], composing: bool) -> Vec<usize> {
    let mut order: Vec<usize> = (0..buttons.len()).collect();
    if composing
        && let Some(field) = buttons.iter().position(|b| **b == Button::Input)
        && let Some(plus) = (buttons.iter())
            .position(|b| **b == Button::Write(Control::Language))
            .or(buttons.iter().position(|b| **b == Button::Browse))
        && plus < field
    {
        // The draft's time stands between the plus and the words, as the
        // web's chip does; over code the language stands in the plus's place.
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
    /// Tab's stops on this side in their order, and where the keyboard is
    /// among them.
    pub(super) fn dm_ring(
        &self,
        controls: &[(Button, Rect, &'static str)],
    ) -> (Vec<Button>, Option<usize>) {
        let stops = self.stops(controls);
        let ring: Vec<_> = field_order(&stops.iter().collect::<Vec<_>>(), self.dm_composing())
            .into_iter()
            .map(|i| stops[i].clone())
            .collect();
        // The conversation's field holds the keyboard by itself, though what
        // answers a ringing call comes before it.
        let home = &self.social.home;
        let own = self.dm_composing() && ring.first() != Some(&Button::Answer);
        let field = home.typing || self.field_has_keys() && (self.chat_open() || own);
        let from = (home.focus.as_ref())
            .or(home.find.then_some(&Button::Find))
            .or(field.then_some(&Button::Input));
        let at = ring.iter().position(|b| Some(b) == from);
        (ring, at)
    }
    pub(super) fn dm_tab_to(&mut self, b: Button) {
        self.focus_on(b)
    }
    /// The next Tab would go round to the first stop.
    pub(crate) fn dm_ring_ends(&self, reverse: bool) -> bool {
        let (ring, at) = self.dm_ring(&self.social_buttons());
        at.is_none_or(|i| if reverse { i == 0 } else { i + 1 == ring.len() })
    }
    /// Tab comes in at the first stop, or Shift+Tab at the last.
    pub(crate) fn dm_tab_in(&mut self, reverse: bool) {
        let (ring, _) = self.dm_ring(&self.social_buttons());
        let stop = if reverse { ring.last() } else { ring.first() };
        if let Some(b) = stop.cloned() {
            self.dm_tab_to(b)
        }
    }
}

impl Panel {
    /// Adds a file to the open conversation's message, unless it is there
    /// already or the message is full.
    pub(crate) fn add_file(&mut self, source: Source) {
        if self.files.iter().any(|file| file.source == source) {
            self.notice = tr!(
                "Ten plik jest już na liście.",
                "File already added.",
                "Datei bereits hinzugefügt."
            );
            return;
        }
        if self.files.len() >= stellarr_client::social::MAX_ATTACHMENTS {
            self.notice = web!("pwa.shareFull");
            return;
        }
        self.notice = "";
        self.files.push(source.into());
        self.retry = None;
    }
}

impl ChatScene {
    /// Whether a paste in the conversation brings files: the field has the
    /// keyboard and takes them as a drop would.
    pub(crate) fn dm_pastes(&self) -> bool {
        let p = &self.social;
        self.dm_composing()
            && !p.extra.open()
            && self.field_has_keys()
            && !self.floating()
            && !p.pending
            && matches!(p.home.focus, None | Some(Button::Input))
            && !p.home.find
            && !p.home.drawer
            && p.current().is_some_and(|c| p.can_call(c))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::{Snapshot, Target};

    #[test]
    fn tab_goes_from_the_plus_to_the_field_and_names_follow_the_web() {
        let mut scene = super::super::composer::dm_plain(960, 640);
        scene.social.home.focus = Some(Button::Browse);
        scene.event(Event::Tab { reverse: false }, 0);
        assert!(scene.social.home.focus == Some(Button::Input));
        assert!(scene.dm_pastes());
        // Also once something is written in it.
        scene.event(Event::Text("Hej".into()), 0);
        scene.event(Event::Tab { reverse: false }, 0);
        assert!(scene.social.home.focus == Some(Button::Write(Control::Format)));
        assert!(!scene.dm_pastes());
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
        scene.event(Event::Tab { reverse: true }, 0);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(matches!(
            scene.take_action(),
            Some(Action::Social(Op::Send { .. }))
        ));
    }
}
