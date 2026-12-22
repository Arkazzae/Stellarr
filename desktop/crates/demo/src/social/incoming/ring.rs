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
    /// Tab brought it here from the page, which is left without a focus.
    tabbed: bool,
}

impl ChatScene {
    /// Whether the keyboard is on **Odrzuć**, or on **Odbierz**.
    pub(super) fn ring_held(&self) -> Option<bool> {
        let held = self.social.ring.as_ref()?;
        self.banner()?;
        (self.ringing_channel() == Some(held.call.as_str())).then_some(held.decline)
    }
    fn ring_answers(&self) -> bool {
        let call = self.ringing_conversation();
        call.is_some_and(|c| !self.unanswerable(c))
    }
    fn hold_ring(&mut self, decline: bool, tabbed: bool) -> bool {
        let call = self.banner().and_then(|_| self.ringing_channel());
        let Some(call) = call.map(str::to_owned) else {
            return false;
        };
        self.social.ring = Some(Held {
            call,
            decline: decline || !self.ring_answers(),
            tabbed,
        });
        true
    }
    /// A reader moved to one of the buttons. Never to the other one: the
    /// press that follows would then decline what was to be answered.
    pub(crate) fn take_ring(&mut self, decline: bool) -> bool {
        (decline || self.ring_answers()) && self.hold_ring(decline, false)
    }
    /// Tab went past the page's last control, or back past its first: the
    /// call stands after the page, as on the web.
    pub(crate) fn tab_into_ring(&mut self, reverse: bool) -> bool {
        let there = self.hold_ring(reverse, true);
        if there {
            self.focus = Focus::default();
            self.blur_panel();
        }
        there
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
            Event::Tab { reverse } if *reverse == decline && (!decline || self.ring_answers()) => {
                if let Some(held) = &mut self.social.ring {
                    held.decline = !decline;
                }
                true
            }
            // On from here the page goes on where Tab left it.
            Event::Tab { reverse } => {
                let tabbed = self.social.ring.take().is_some_and(|held| held.tabbed);
                tabbed
                    && if *reverse {
                        self.tab_into_panel(true)
                    } else {
                        // The stage is behind it, not the page's beginning.
                        self.stage_panel() && self.tab_to_rest(false)
                    }
            }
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
    fn tab(scene: &mut ChatScene, reverse: bool) {
        scene.event(Event::Tab { reverse }, 0);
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
        // The channel stays, and Tab does not jump to the call.
        assert!(at(&Target::Shell(Control::Input)).is_some_and(|i| i < card));
        scene.focus = Focus::default();
        tab(&mut scene, false);
        assert_eq!(scene.ring_held(), None);
        // Back past the page's first control come its two buttons.
        tab(&mut scene, true);
        assert_eq!(scene.ring_held(), Some(true));
        tab(&mut scene, true);
        assert_eq!(scene.ring_held(), Some(false));
        let lit: Vec<_> = tree(&scene)
            .items
            .into_iter()
            .filter(|i| i.focused)
            .collect();
        assert!(lit.len() == 1 && *lit[0].target() == Target::Ring(false));
        // And on from them the page begins again.
        tab(&mut scene, false);
        tab(&mut scene, false);
        assert_eq!(scene.ring_held(), None);
        assert_eq!(scene.focus.focused, scene.next(None, false));
        // Another call starts without the keyboard.
        assert!(scene.take_ring(false));
        ring(&mut scene, 2, false);
        ring(&mut scene, 3, true);
        assert!(scene.banner().is_some() && scene.ring_held().is_none());
    }

    /// From your own call's stage Tab comes to the one that rings, then to
    /// the rest of the window, and the same way back.
    #[test]
    fn a_call_that_rings_stands_after_the_stage() {
        use stellarr_client::voice::{Update, fixture};
        #[derive(Clone, Copy, Debug, PartialEq)]
        enum Stop {
            Stage(Control),
            Ring(bool),
            Rest(Control),
        }
        fn walk(scene: &mut ChatScene, reverse: bool) -> Vec<Stop> {
            let mut stops = vec![];
            loop {
                tab(scene, reverse);
                let at = [
                    scene.shell.media_focus.map(Stop::Stage),
                    scene.ring_held().map(Stop::Ring),
                    scene.focus.focused.map(Stop::Rest),
                ];
                let mut at = at.into_iter().flatten();
                let stop = at.next().expect("somewhere");
                assert_eq!(at.next(), None, "in one place, not {stop:?} alone");
                if stops.first() == Some(&stop) {
                    return stops;
                }
                stops.push(stop);
                assert!(stops.len() < 300, "never comes round: {stops:?}");
            }
        }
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
            scene.shell.media_focus = None;
            scene.focus = Focus::default();
            assert!(scene.stage_panel() && scene.stage_fullscreen() == full);
            assert!(scene.banner().is_some());
            let there = walk(&mut scene, false);
            let part = |s: &Stop| match s {
                Stop::Stage(_) => 0,
                Stop::Ring(_) => 1,
                Stop::Rest(_) => 2,
            };
            let mut parts: Vec<_> = there.iter().map(part).collect();
            parts.dedup();
            let all: &[i32] = if full { &[0, 1] } else { &[0, 1, 2] };
            assert_eq!(parts, all, "{there:?}");
            let rings: Vec<_> = there.iter().filter(|s| part(s) == 1).collect();
            assert_eq!(rings, [&Stop::Ring(false), &Stop::Ring(true)]);
            let tree = crate::accessibility::Snapshot::new(1., None, Some(&scene));
            let read = |name| tree.items.iter().any(|i| i.node.label() == Some(name));
            assert!(
                read(web!("dm.answer")) && read(web!("dm.decline")),
                "{full}"
            );
            let mut back = walk(&mut scene, true);
            back.reverse();
            let first = back.iter().position(|s| *s == there[0]).unwrap();
            back.rotate_left(first);
            // The launcher unfolds its tiles once the keyboard is on its own,
            // which they follow: only the way there passes them.
            let mut there = there;
            there.retain(|s| !matches!(s, Stop::Rest(Control::Launch(_))));
            assert_eq!(back, there);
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
