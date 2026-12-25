//! The incoming call for a screen reader, whatever it lies over, and for the
//! keyboard wherever the conversations are not in front: those have its two
//! buttons among their own (`banner_controls`).
use super::*;
use crate::accessibility::live::Line;
use accesskit::Live;

/// Which of its buttons has the keyboard, for the call it was put on:
/// another one starts without it.
pub(in crate::social) struct Held {
    pub(in crate::social) call: String,
    decline: bool,
}

impl ChatScene {
    /// Whether the keyboard is on **Odrzuć**, or on **Odbierz**.
    pub(crate) fn ring_held(&self) -> Option<bool> {
        let held = self.social.ring.as_ref()?;
        self.banner()?;
        (self.ringing_channel() == Some(held.call.as_str())).then_some(held.decline)
    }
    fn ring_answers(&self) -> bool {
        let call = self.ringing_conversation();
        call.is_some_and(|c| !self.unanswerable(c))
    }
    /// A reader moved to one of the buttons. Never to the other one: the
    /// press that follows would then decline what was to be answered.
    pub(crate) fn take_ring(&mut self, decline: bool) -> bool {
        if !decline && !self.ring_answers() {
            return false;
        }
        let call = self.banner().and_then(|_| self.ringing_channel());
        let Some(call) = call.map(str::to_owned) else {
            return false;
        };
        self.social.ring = Some(Held { call, decline });
        true
    }
    /// The keys while one of the buttons has them, before anything else
    /// takes them.
    pub(crate) fn ring_key(&mut self, event: &Event) -> bool {
        let Some(decline) = self.ring_held() else {
            return false;
        };
        let press = match event {
            Event::Key(Key::Enter) => true,
            Event::Text(t) => t == " ",
            _ => false,
        };
        if press {
            let call = self.social.ring.take().map(|held| held.call);
            if self.action.is_none() {
                match call {
                    Some(id) if decline => self.decline_call(id),
                    _ => self.answer_call(),
                }
            }
            return true;
        }
        match event {
            Event::Key(Key::Escape) => {
                self.social.ring = None;
                true
            }
            Event::Down | Event::Key(_) | Event::Text(_) | Event::Preedit(_) => {
                self.social.ring = None;
                false
            }
            _ => false,
        }
    }

    /// The call said at once, and its card with the two buttons unless the
    /// conversations have read it among their own controls.
    pub(crate) fn accessible_ring(&self, tree: &mut Snapshot) {
        let Some((_, answer, decline)) = self.banner().filter(|_| !self.in_popout()) else {
            return;
        };
        let Some(c) = self.ringing_conversation() else {
            return;
        };
        let read = |i: &accessibility::Item| *i.target() == Target::Ringing;
        if !tree.items.iter().any(read) {
            self.accessible_banner(tree);
            let outer = tree.enter();
            let held = self.ring_held();
            for (r, no, name) in [
                (answer, false, web!("dm.answer")),
                (decline, true, web!("dm.decline")),
            ] {
                let on = held == Some(no);
                let node = tree.control(Target::Ring(no), r, Role::Button, name, on);
                if !no && self.unanswerable(c) {
                    node.set_disabled();
                }
            }
            tree.leave(outer);
        }
        let words = format!("{}. {}", ring_name(c), self.ring_words(c));
        tree.live(Line::Ring, words, Live::Assertive);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::ring;
    use super::*;
    use crate::social::tests::{chat, state};

    /// A channel on screen and Maja calling.
    fn called() -> ChatScene {
        let mut scene = chat();
        scene.voice = Some(stellarr_client::voice::fixture());
        scene.social_result(View::Sync(state()));
        scene.take_action();
        ring(&mut scene, 1, true);
        assert!(scene.banner().is_some() && !scene.social.open);
        scene
    }
    fn tree(scene: &ChatScene) -> Snapshot {
        Snapshot::new(1., None, Some(scene))
    }
    #[test]
    fn a_call_over_a_channel_is_said_and_stands_after_the_page() {
        let mut scene = called();
        let read = tree(&scene);
        let at = |t: &Target| read.items.iter().position(|i| i.target() == t);
        let card = at(&Target::Ringing).unwrap();
        assert_eq!(
            read.items[card].node.label(),
            Some("Połączenie od Maja Nowak")
        );
        for no in [false, true] {
            assert_eq!(
                read.items[at(&Target::Ring(no)).unwrap()].inside,
                Some(card)
            );
        }
        let line = &read.items[at(&Target::Live(Line::Ring)).unwrap()].node;
        assert_eq!(line.live(), Some(Live::Assertive));
        // The channel stays, and a reader finds the call's two buttons.
        assert!(at(&Target::Shell(Control::Input)).is_some_and(|i| i < card));
        assert_eq!(scene.ring_held(), None);
        let decline = &read.items[at(&Target::Ring(true)).unwrap()];
        assert!(decline.focus(None, Some(&mut scene)));
        assert_eq!(scene.ring_held(), Some(true));
        let answer = &read.items[at(&Target::Ring(false)).unwrap()];
        assert!(answer.focus(None, Some(&mut scene)));
        assert_eq!(scene.ring_held(), Some(false));
        let lit: Vec<_> = tree(&scene)
            .items
            .into_iter()
            .filter(|i| i.focused)
            .collect();
        assert!(lit.len() == 1 && *lit[0].target() == Target::Ring(false));
        // Another call starts without the keyboard.
        assert!(scene.take_ring(false));
        ring(&mut scene, 2, false);
        ring(&mut scene, 3, true);
        assert!(scene.banner().is_some() && scene.ring_held().is_none());
    }

    /// Over your own call's stage, small or over the whole screen, the one that
    /// rings is read once, each of its buttons too.
    #[test]
    fn a_call_that_rings_is_read_beside_the_stage() {
        use stellarr_client::voice::{Update, fixture};
        let mut scene = called();
        let mut v = fixture();
        v.select(Some(0));
        v.update(Update::Connected(1));
        v.fixture_crowd(3, 3);
        scene.voice = Some(v);
        scene.media_action(Control::Media);
        for full in [false, true] {
            if full {
                scene.media_action(Control::FullStage);
            }
            assert!(scene.stage_panel() && scene.stage_fullscreen() == full);
            assert!(scene.banner().is_some());
            let read = tree(&scene).items;
            for no in [false, true] {
                let of = |i: &&accessibility::Item| *i.target() == Target::Ring(no);
                assert_eq!(read.iter().filter(of).count(), 1, "{full}");
            }
        }
    }

    /// Your own call's stage has a window of its own, and the call that rings
    /// is not in it: a key pressed there neither answers nor declines.
    #[test]
    fn a_held_answer_takes_no_key_of_the_stages_window() {
        use stellarr_client::voice::{Update, fixture};
        for decline in [false, true] {
            let mut scene = called();
            let mut v = fixture();
            v.select(Some(0));
            v.update(Update::Connected(1));
            scene.voice = Some(v);
            scene.media_action(Control::Media);
            scene.media_action(Control::PopOut);
            assert!(scene.windows().popout && scene.take_ring(decline));
            scene.take_action();
            let (enter, space) = (Event::Key(Key::Enter), Event::Text(" ".into()));
            for pressed in [enter, space, Event::Key(Key::Escape)] {
                scene.popout_event(pressed, 0);
                assert_eq!(scene.take_action(), None);
                assert_eq!(scene.ring_held(), Some(decline));
            }
            scene.popout_event(Event::Tab { reverse: decline }, 0);
            assert_eq!(scene.ring_held(), Some(decline));
            // In its own window the same key is its answer.
            scene.event(Event::Key(Key::Enter), 0);
            assert_eq!(scene.ring_held(), None);
            let direct = scene.voice.as_ref().unwrap().direct().is_some();
            let action = scene.take_action();
            if decline {
                assert_eq!(action, Some(Action::Social(Op::Decline("dm".into()))));
            } else {
                assert!(direct || action.is_some());
            }
        }
    }

    /// Over the settings the page is not there to be walked past, yet a
    /// reader can press either button.
    #[test]
    fn a_reader_declines_a_call_over_the_settings() {
        let mut scene = called();
        scene.open_appearance();
        scene.take_action();
        let read = tree(&scene);
        assert!(read.items.iter().any(|i| *i.target() == Target::Settings));
        let button = |i: &&accessibility::Item| *i.target() == Target::Ring(true);
        let button = read.items.iter().find(button).unwrap();
        assert!(button.focus(None, Some(&mut scene)));
        scene.event(Event::Key(Key::Enter), 0);
        let declined = Some(Action::Social(Op::Decline("dm".into())));
        assert_eq!(scene.take_action(), declined);
        assert!(scene.banner().is_none() && scene.appearance.open);
        assert!(
            !tree(&scene)
                .items
                .iter()
                .any(|i| *i.target() == Target::Ringing)
        );
    }
}
