//! What a row of the rail or of the people list says beside its name: the
//! marks drawn on it, in the web's words. And how the call's controls stand.
use super::*;
use crate::accessibility::{Snapshot, Target};
use accesskit::{HasPopup, Node, Role, Toggled};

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
    /// A control of the call as the web has it: pressed or not, one choice
    /// of several, or the way to a panel, open or not.
    pub(crate) fn call_state(&self, c: Control, node: &mut Node) {
        let (Control::Call(call), Some(v)) = (c, &self.voice) else {
            return;
        };
        if let Some(on) = call.pressed(v) {
            node.set_toggled(Toggled::from(on));
        }
        if matches!(call, media::Call::Pick(_)) {
            node.set_role(Role::RadioButton)
        }
        if let Some(open) = self.popover_open(c) {
            node.set_has_popup(HasPopup::Dialog);
            node.set_expanded(open);
        }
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
    c.voice.as_mut().unwrap().muted = false;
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
    // The microphone's panel: one quality and one noise mode in force.
    let caret = |x: &Control| matches!(x, Control::Call(media::Call::Menu(_)));
    let caret = c.controls().into_iter().map(|x| x.0).find(caret).unwrap();
    c.activate(caret);
    let radios = read(&c);
    let radios = radios.iter().map(|i| &i.node);
    let on = radios.filter(|n| n.role() == Role::RadioButton && n.toggled() == Some(Toggled::True));
    assert_eq!(on.count(), 2);
}
