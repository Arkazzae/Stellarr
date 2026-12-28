//! What a row of the rail or of the people list says beside its name: the
//! marks drawn on it, in the web's words. How the call's controls stand, and
//! the question before a screen is shared.
use super::*;
use crate::accessibility::{Snapshot, Target, live::Line};
use accesskit::{HasPopup, Live, Node, Role, Toggled};

impl ChatScene {
    /// The room's name and its topic, whole however little of it is drawn,
    /// as the web's `RoomHeader` has them before the messages.
    pub(crate) fn accessible_title(&self, tree: &mut Snapshot) {
        let (_, name, topic) = self.room_title();
        let x = self.geometry.viewport.x;
        let r = Rect::new(x, 0, (self.header_end() - x).max(0) as u32, TOP as u32);
        let mut node = Node::new(Role::Heading);
        node.set_level(2);
        node.set_label(name);
        tree.plain(Target::Read, r, node);
        if !topic.is_empty() {
            let mut node = Node::new(Role::Label);
            node.set_value(topic);
            tree.plain(Target::Read, r, node);
        }
    }
    pub(crate) fn row_state(&self, c: Control) -> Option<String> {
        let mut words: Vec<String> = vec![];
        match c {
            Channel(i) => {
                let muted = |id: &str| self.shell.muted.contains(id);
                if self.rail_room_id(c).is_some_and(muted) {
                    words.push(web!("channel.notificationsMuted").into());
                }
                let count = self.shell.unread.get(i).copied().unwrap_or(0);
                if count > 0 && i != self.active {
                    words.push(tr_fmt!(
                        "Nieprzeczytane: {count}",
                        "Unread: {count}",
                        "Ungelesen: {count}"
                    ));
                }
            }
            Voice(i) => {
                let v = self.voice.as_ref()?;
                let count = v.members.get(&v.rooms.get(i)?.id).map_or(0, Vec::len);
                if count > 0 {
                    words.push(tr_fmt!(
                        "{count} osób w rozmowie",
                        "{count} people in call",
                        "{count} Personen im Anruf"
                    ));
                }
            }
            Occupant(i, n) => {
                let v = self.voice.as_ref()?;
                let m = v.members.get(&v.rooms.get(i)?.id)?.get(n)?;
                let marks = self.occupant_marks(i, n);
                if marks.camera {
                    words.push(web!("shell.cameraOn").into());
                }
                if marks.live {
                    words.push(web!("share.live").into());
                }
                let state = if self.person_moving(&m.user_id) {
                    web!("shell.moving")
                } else if m.muted {
                    web!("shell.muted")
                } else {
                    heard(marks.speaking)
                };
                words.push(state.into());
            }
            Person(i) => {
                let m = self.shell.members.get(i)?;
                let state = if self.call_name(&m.id).is_some() {
                    heard(self.speaking(&m.id))
                } else {
                    roster::state(m)
                };
                words.push(state.into());
            }
            _ => {}
        }
        (!words.is_empty()).then(|| words.join(", "))
    }
    /// A control of the call as the web has it: pressed or not, whether what
    /// it folds is open, and a camera that is opening or that cannot.
    pub(crate) fn call_state(&self, c: Control, node: &mut Node) {
        let Some(v) = &self.voice else { return };
        let on = match c {
            Control::Cinema => Some(self.cinema()),
            Control::FullStage => Some(self.shell.stage_full),
            Control::ScreenFull => Some(self.screen_full()),
            Control::Strip => {
                node.set_expanded(!v.strip_hidden());
                None
            }
            _ => dock_twin(c).and_then(|call| call.pressed(v)),
        };
        if let Some(on) = on {
            node.set_toggled(Toggled::from(on));
        }
        if dock_twin(c) == Some(Call::Camera) {
            if v.camera_pending() {
                node.set_busy();
            }
            if v.camera_pending() || !v.camera_supported() {
                node.set_disabled();
            }
        }
    }
    /// The name of a control of the stage that the dock has too, which keeps
    /// it whether pressed or not, and what a press does now.
    pub(crate) fn stage_words(&self, c: Control) -> Option<(&'static str, Option<String>)> {
        let call = dock_twin(c).filter(|_| !matches!(c, Control::Call(_)))?;
        let v = self.voice.as_ref()?;
        Some((call.label(v), call.about(v)))
    }
    /// The question before a share for a reader, alone as it lies over
    /// everything: what is picked and whether sound goes with it is told
    /// again as either changes. False while nothing is asked.
    pub(crate) fn accessible_share(&self, tree: &mut Snapshot) -> bool {
        let Some(v) = self.voice.as_ref().filter(|_| self.shell.share_warning) else {
            return false;
        };
        let notes = media::share_notes(v);
        let mut card = Node::new(Role::Dialog);
        card.set_modal();
        card.set_label(v.share_title());
        card.set_description(notes[0]);
        let on = self.shell.media_focus;
        let buttons = self.media_buttons();
        let held = buttons.iter().any(|(c, ..)| on == Some(*c));
        tree.push(Target::Read, self.media_rect(), card, !held);
        tree.enter();
        for (c, r, name) in buttons {
            let (role, name, set) = match c {
                Control::ShareTarget(i) => {
                    let picked = v.share_picked() == Some(i.into());
                    (Role::RadioButton, v.share_name(i.into()), Some(picked))
                }
                Control::ShareAudio => (Role::CheckBox, name, Some(v.shares_audio())),
                _ => (Role::Button, name, None),
            };
            let node = tree.control(Target::Shell(c), r, role, name, on == Some(c));
            if let Some(set) = set {
                node.add_action(accesskit::Action::Click);
                node.set_toggled(set.into());
            }
        }
        let picked = v.share_name(v.share_picked().unwrap_or(0));
        let told = [&[picked], &notes[1..]].concat().join(". ");
        tree.live(Line::Share, &told, Live::Polite);
        true
    }
    /// A reader moved the focus to an answer of the question.
    pub(crate) fn focus_share(&mut self, c: Control) -> bool {
        let there = self.media_buttons().iter().any(|(b, ..)| *b == c);
        if there {
            self.shell.media_focus = Some(c);
        }
        there
    }
    /// What a panel hangs off says so, and whether the panel is out.
    pub(crate) fn opens_panel(&self, c: Control, node: &mut Node) -> bool {
        let Some(open) = self.popover_open(c) else {
            return false;
        };
        // The web's `aria-haspopup` of the call's panels is a plain `true`.
        node.set_has_popup(match c {
            Control::Call(_) | Control::Tune(..) => HasPopup::Menu,
            _ => HasPopup::Dialog,
        });
        node.set_expanded(open);
        true
    }
}
/// The control of the dock that this one of the call's is as well.
fn dock_twin(c: Control) -> Option<Call> {
    match c {
        Control::Call(call) => Some(call),
        Control::MicToggle => Some(Call::Mic),
        Control::SoundToggle => Some(Call::Sound),
        Control::Camera => Some(Call::Camera),
        Control::Share | Control::StopScreen => Some(Call::Screen),
        _ => None,
    }
}
fn heard(speaking: bool) -> &'static str {
    if speaking {
        web!("roster.speaking")
    } else {
        web!("roster.silent")
    }
}

#[test]
fn rows_say_the_marks_drawn_on_them() {
    use stellarr_client::voice::{Member, Roster, Update, fixture};
    let seat = |id: &str, camera: bool, muted: bool| Member {
        user_id: id.into(),
        display_name: id.into(),
        camera,
        sharing: !camera,
        bot: false,
        muted,
    };
    let mut c = ChatScene::new(1280, 800, 4);
    c.voice = Some(fixture());
    c.voice_update(Update::Roster(Roster {
        channel_id: "Planowanie".into(),
        sequence: 1,
        participants: vec![seat("Ola", true, false), seat("Piotr", false, true)],
    }));
    c.shell.unread = vec![0; c.rooms.len()];
    c.shell.unread[0] = 7;
    let tree = Snapshot::new(1., None, Some(&c));
    let said = |name: &str| {
        let named = |i: &&crate::accessibility::Item| i.node.label() == Some(name);
        let item = tree.items.iter().find(named);
        item.unwrap_or_else(|| panic!("{name}")).node.description()
    };
    assert_eq!(said("Ola"), Some("Kamera włączona, Cisza"));
    assert_eq!(said("Piotr"), Some("Na żywo, Wyciszony"));
    assert_eq!(said("Planowanie"), Some("2 osób w rozmowie"));
    assert_eq!(said(c.channel(0)), Some("Nieprzeczytane: 7"));
    // The room's own name stands before its messages.
    let title = |i: &&crate::accessibility::Item| i.node.role() == Role::Heading;
    let title = tree.items.iter().find(title).unwrap();
    assert_eq!(title.node.label(), Some(c.channel(c.active)));
}

#[test]
fn the_calls_controls_say_how_they_stand() {
    use stellarr_client::voice::{Update, fixture};
    let mut c = ChatScene::new(1280, 800, 4);
    c.voice = Some(fixture());
    c.activate(Voice(0));
    c.voice_update(Update::Connected(1));
    c.leave_call_view();
    let read = |c: &ChatScene| Snapshot::new(1., None, Some(c)).items;
    let mic = |c: &ChatScene| {
        let named =
            |i: &crate::accessibility::Item| i.node.label() == Some(web!("voice.microphone"));
        let node = read(c).into_iter().find(named).unwrap().node;
        (node.toggled(), node.description().map(str::to_owned))
    };
    let hears = |on: bool, does: &str| (Some(Toggled::from(on)), Some(does.to_owned()));
    assert_eq!(mic(&c), hears(false, web!("voiceBar.mute")));
    c.activate(Control::Call(media::Call::Mic));
    assert_eq!(mic(&c), hears(true, web!("voiceBar.unmute")));
    // The camera goes by what a press does: one that is opening waits.
    let start = web!("voiceBar.cameraStart");
    let opens = web!("voiceBar.cameraStarting");
    let stop = web!("voiceBar.cameraStop");
    let camera = |c: &ChatScene, name: &str| {
        let named = |i: &crate::accessibility::Item| i.node.label() == Some(name);
        let node = read(c).into_iter().find(named).unwrap().node;
        let waits = node.is_busy() && node.is_disabled();
        assert_eq!(waits, name == opens);
        (
            node.toggled(),
            node.supports_action(accesskit::Action::Click),
        )
    };
    let on = |on: bool| (Some(Toggled::from(on)), true);
    for room in [false, true] {
        if room {
            c.open_call_view();
        }
        assert_eq!(camera(&c, start), on(false));
        c.voice.as_mut().unwrap().fixture_camera_opens();
        assert_eq!(camera(&c, opens), on(false));
        // Pressed meanwhile it goes on opening.
        c.activate(Control::Call(media::Call::Camera));
        assert_eq!(camera(&c, opens), on(false));
        c.voice.as_mut().unwrap().capture(None);
        c.activate(Control::Call(media::Call::Camera));
        assert_eq!(camera(&c, stop), on(true));
        c.activate(Control::Call(media::Call::Camera));
    }
}

#[test]
fn the_question_before_a_share_is_read_and_answered() {
    use stellarr_client::voice::{Update, fixture};
    crate::language::sign_in(crate::language::Locale::Pl);
    let mut c = ChatScene::new(1280, 800, 4);
    c.voice = Some(fixture());
    c.activate(Voice(0));
    c.voice_update(Update::Connected(1));
    let read = |c: &ChatScene| Snapshot::new(1., None, Some(c));
    let find = |c: &ChatScene, on: Control| {
        let mut items = read(c).items.into_iter();
        let item = items.find(|i| *i.target() == Target::Shell(on));
        item.unwrap_or_else(|| panic!("{on:?}"))
    };
    let press = |c: &mut ChatScene, on: Control| {
        assert!(find(c, on).focus(None, Some(c)), "{on:?}");
        c.event(Event::Key(Key::Enter), 0);
    };
    let behind = find(&c, Hangup);
    press(&mut c, Share);
    let tree = read(&c);
    let card = &tree.items[0];
    assert!(card.focused && card.node.is_modal());
    assert_eq!(tree.around(), Some("Co chcesz udostępnić?"));
    assert!(card.node.description().unwrap().contains("prywatne czaty"));
    let told = |c: &ChatScene| {
        let mut items = read(c).items.into_iter();
        let live = items.find(|i| *i.target() == Target::Live(Line::Share));
        live.unwrap().node.label().unwrap().to_owned()
    };
    assert_eq!(told(&c), "Wszystkie ekrany");
    // Nothing behind it takes the focus or a press.
    assert!(!behind.focus(None, Some(&mut c)));
    assert_eq!(find(&c, ShareAudio).node.label(), Some("Udostępnij dźwięk"));
    press(&mut c, ShareAudio);
    assert!(told(&c).contains("Słychać"));
    let audio = find(&c, ShareAudio);
    assert_eq!(audio.node.label(), Some("Udostępnij dźwięk"));
    assert_eq!(audio.node.toggled(), Some(accesskit::Toggled::True));
    assert!(audio.focused);
    // Cancelled, with Space as with Enter, it hands the keyboard back.
    assert!(find(&c, Media).focus(None, Some(&mut c)));
    c.event(Event::Text(" ".into()), 0);
    assert!(!c.shell.share_warning && find(&c, Share).focused);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::{Item, press_by_reader};
    use stellarr_client::voice::{Source, Update, fixture};

    #[test]
    fn a_readers_press_joins_a_call_and_shares_only_after_the_question() {
        let mut c = ChatScene::new(1600, 900, 4);
        c.voice = Some(fixture());
        // Who is there already has no press, as on the web.
        let seat = node(&c, Occupant(0, 0));
        assert!(!seat.supports_action(accesskit::Action::Click));
        press_by_reader(&mut c, Voice(0));
        assert_eq!(c.voice.as_ref().unwrap().current, Some(0));
        c.voice_update(Update::Connected(1));
        // It asks, and the same press again answers nothing.
        press_by_reader(&mut c, Share);
        assert!(c.shell.share_warning);
        assert_eq!(c.shell.media_focus, None);
        c.event(Event::Key(Key::Enter), 0);
        let source = |c: &ChatScene| c.voice.as_ref().unwrap().source();
        assert!(c.shell.share_warning && source(&c).is_none());
        press_by_reader(&mut c, ConfirmShare);
        assert_eq!(source(&c), Some(Source::Screen));
    }

    /// A call of four in its room.
    fn stage() -> ChatScene {
        let mut c = ChatScene::new(1600, 900, 12);
        c.voice = Some(fixture());
        c.activate(Voice(0));
        c.voice_update(Update::Connected(1));
        c.voice.as_mut().unwrap().fixture_crowd(3, 0);
        c.media_action(Media);
        c
    }
    fn read(c: &ChatScene) -> Vec<Item> {
        Snapshot::new(1., None, Some(c)).items
    }
    fn node(c: &ChatScene, control: Control) -> Node {
        let mut all = read(c).into_iter();
        let item = all.find(|i| *i.target() == Target::Shell(control));
        item.unwrap_or_else(|| panic!("no {control:?}")).node
    }

    #[test]
    fn the_stages_buttons_say_what_is_on() {
        for control in [SoundToggle, Cinema, FullStage] {
            let mut c = stage();
            assert_eq!(node(&c, control).toggled(), Some(Toggled::False));
            c.media_action(control);
            let on = node(&c, control);
            assert_eq!(on.toggled(), Some(Toggled::True), "{control:?}");
        }
        // As on the dock, the name stays and what a press does follows it.
        let mut c = stage();
        c.media_action(SoundToggle);
        let sound = node(&c, SoundToggle);
        assert_eq!(sound.label(), Some(web!("shell.muteSound")));
        assert_eq!(sound.description(), Some(web!("shell.unmuteSound")));
        // The strip of people under a tile folds.
        c.media_action(Tile(0));
        assert_eq!(node(&c, Strip).is_expanded(), Some(true));
        c.media_action(Strip);
        assert_eq!(node(&c, Strip).is_expanded(), Some(false));
    }

    #[test]
    fn a_calls_trouble_is_read_before_what_mends_it() {
        let mut c = stage();
        c.voice_update(Update::Unheard(1, true));
        let why = c.call_trouble().expect("a problem");
        let mends = |i: &Item| matches!(i.target(), Target::Shell(Control::Call(Call::Fix(_))));
        // On the stage, then in the dock.
        for _ in 0..2 {
            let all = read(&c);
            let said = |i: &Item| i.node.role() == Role::Label && i.node.value() == Some(&why);
            let (said, mend) = (all.iter().position(said), all.iter().position(mends));
            assert!(said.is_some() && said < mend, "{said:?} {mend:?}");
            c.leave_call_view();
        }
    }
}
