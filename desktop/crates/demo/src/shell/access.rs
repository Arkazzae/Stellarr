//! What a row of the rail or of the people list says beside its name: the
//! marks drawn on it, in the web's words.
use super::*;

impl ChatScene {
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
    let tree = crate::accessibility::Snapshot::new(1., None, Some(&c));
    let said = |name: &str| {
        let named = |i: &&crate::accessibility::Item| i.node.label() == Some(name);
        let item = tree.items.iter().find(named);
        item.unwrap_or_else(|| panic!("{name}")).node.description()
    };
    assert_eq!(said("Ola"), Some("Kamera włączona, Cisza"));
    assert_eq!(said("Piotr"), Some("Na żywo, Wyciszony"));
    assert_eq!(said("Planowanie"), Some("2 osób w rozmowie"));
    assert_eq!(said(c.channel(0)), Some("Nieprzeczytane: 7"));
}
