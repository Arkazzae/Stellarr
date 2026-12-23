//! The web's `title`s of the frame: what an icon in the rails, the header,
//! the members list or a panel beside them does, and what a mark on a row
//! means, said once the pointer has rested on it for a while.
use super::*;
use crate::language::filled;

impl ChatScene {
    /// What the pointer rests on that has a `title`, and its words.
    pub(crate) fn frame_title(&self) -> Option<(Rect, String)> {
        let own = self.account_title().or_else(|| self.panel_title());
        if own.is_some() {
            return own.map(|(r, words)| (r, words.into()));
        }
        let Some(c) = self.column_hot().or_else(|| self.shell_hover()) else {
            return self.bell_title();
        };
        let faces = self.geometry.roster.width == 60;
        let words: String = match c {
            Server(i) => self.shell.servers.get(i)?.clone(),
            Social => web!("shell.friendsAndMessages").into(),
            // Its tiles are out by then, where the words would stand.
            Directory if self.launcher_open() => return None,
            Directory => web!("shell.addServerMore").into(),
            Launch(k) => match Self::launch_item(k) {
                (_, name, Some(hint)) => format!("{name}. {hint}"),
                (_, name, None) => name.into(),
            },
            RailSettings(None) => web!("channel.create").into(),
            RailSettings(Some(i)) if self.section_heading(i) => {
                web!("settings.sectionSettings").into()
            }
            RailSettings(Some(_)) => web!("shell.createChannel").into(),
            Group(i) if self.loose_kind(i) == Some("text") => {
                let sorts = self.suggestions.allowed("manageChannels");
                sorts.then_some(web!("shell.dragChannel"))?.into()
            }
            Manage => web!("shell.editServer").into(),
            Invite => web!("shell.inviteToServer").into(),
            ThreadList(i) => {
                let form = if self.listed_threads(i) > 0 {
                    web_form!("shell.hideChannelThreads")
                } else {
                    web_form!("shell.showChannelThreads")
                };
                filled(form, &[("name", self.channel(i))])
            }
            ChannelCog(_) | VoiceCog(_) => web!("voiceBar.channelSettings").into(),
            VoiceMark(i) => self.voice_mark_words(i)?,
            History => web!("room.channelPanel").into(),
            Notifications => return self.bell_title(),
            Roster if !self.roster_shown() => web!("room.people").into(),
            Roster if faces => web!("roster.expand").into(),
            Roster => web!("roster.collapse").into(),
            Person(i) if faces => self.face_words(i)?,
            RailUpdateClose => self.rail_update_names()?.1.into(),
            Admin => web!("common.openSettings").into(),
            Channel(_) | Occupant(..) | AccountMenu => return self.mark_title(c),
            _ => return None,
        };
        Some((self.control_place(c)?, words))
    }
    /// What the part of a row under the pointer says: the row itself has its
    /// name on it.
    fn mark_title(&self, c: Control) -> Option<(Rect, String)> {
        let (x, y) = self.pointer?;
        let (r, words) = match c {
            Channel(i) => {
                let row = self.control_place(c)?;
                let bell = self.row_end(i, row).bell?;
                (bell, web!("channel.notificationsMuted"))
            }
            Occupant(i, n) => {
                let row = self.control_place(c)?;
                let camera = self.seat_camera(i, n, row);
                match camera.filter(|r| r.contains(x, y)) {
                    Some(r) => (r, web!("shell.cameraOn")),
                    None if self.carriable(c) => (row, web!("shell.dragVoiceMember")),
                    None => return None,
                }
            }
            _ => self.account_status_line()?,
        };
        r.contains(x, y).then(|| (r, words.into()))
    }
    fn bell_title(&self) -> Option<(Rect, String)> {
        let ((x, y), r) = self.pointer.zip(self.bell_place())?;
        let there = r.contains(x, y) && !self.inbox_open();
        there.then(|| (r, self.bell_words()))
    }
    /// Where a control of the frame is, on the side on screen.
    fn control_place(&self, c: Control) -> Option<Rect> {
        let mut list = vec![];
        if !self.social.open {
            list = self.controls()
        } else if matches!(c, AccountMenu | Admin) {
            self.account_controls(&mut list)
        } else {
            return self.dm_tile_place(c);
        }
        list.into_iter().find(|(k, _)| *k == c).map(|(_, r)| r)
    }
    /// Follows the pointer. True when it came onto something with a title
    /// or left it.
    pub(crate) fn title_pointed(&mut self) -> bool {
        let title = self.inbox_title().or_else(|| self.frame_title());
        let at = title.map(|(r, _)| r);
        std::mem::replace(&mut self.shell.titled, at) != at
    }
    /// Writes `title` beside what it belongs to.
    pub(crate) fn paint_frame_title(&self, s: &mut Surface, title: Option<(Rect, String)>) {
        if self.focus.pressed.is_some() {
            return;
        }
        if let Some((r, words)) = title.filter(|(r, _)| Some(*r) == self.shell.titled) {
            self.title_note(s, ("frame", r.x, r.y), r, &words)
        }
    }
    /// The words of every `title` under the pointer, whichever part of the
    /// window writes it.
    fn titles(&self) -> Vec<String> {
        let stage = self.stage_told();
        if self.in_popout() {
            return stage.into_iter().collect();
        }
        let side = if self.social.open {
            self.dm_titled()
        } else {
            self.box_titled()
        };
        let rest = [
            self.inbox_title(),
            self.frame_title(),
            self.activity_hint(),
            self.dock_note(),
            side,
        ];
        let rest = rest.into_iter().flatten().map(|(_, words)| words);
        rest.chain(stage).collect()
    }
    fn title_on(&self) -> On {
        let control = self.column_hot().or_else(|| self.shell_hover());
        (self.panel_hover(), control)
    }
    /// A press takes the words away from what the pointer is on, before it
    /// does anything there.
    pub(crate) fn hush_titles(&mut self, held: bool) {
        self.shell.hush = Hush {
            on: self.title_on(),
            words: self.titles(),
            held,
        }
    }
    /// The words may come again once the pointer is on something else, or
    /// on something that says something else by now.
    pub(crate) fn unhush_titles(&mut self, let_go: bool) {
        let hush = &mut self.shell.hush;
        hush.held &= !let_go;
        if hush.held || hush.words.is_empty() {
            return;
        }
        let hush = &self.shell.hush;
        if self.title_on() != hush.on || self.titles() != hush.words {
            self.shell.hush = Hush::default()
        }
    }
    pub(crate) fn title_hushed(&self, words: &str) -> bool {
        self.shell.hush.words.iter().any(|w| w == words)
    }
}

/// The control under the pointer, itself and not its place: a tab grows by
/// its name as it is pressed, and a window moves with its bar.
type On = (Option<crate::channel_panel::Target>, Option<Control>);

/// What was pressed and says no more until the pointer has left it, as in a
/// browser.
#[derive(Default)]
pub(crate) struct Hush {
    on: On,
    words: Vec<String>,
    /// The button is still down, and nothing says anything.
    held: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use stellarr_client::Member;
    use stellarr_client::chat_ops::admin::{Room, access::Section, order::Layout};
    use stellarr_ui::motion::Reduce;

    /// A manager's server with a call in it, both of its text channels and
    /// the voice one out of any section but the last.
    fn scene(w: u32) -> ChatScene {
        let names = ["ogólny", "wypady"].map(str::to_owned);
        let mut c = ChatScene::connected(w, 800, "Klub".into(), "Ja".into(), names.to_vec());
        c.servers(vec!["Klub".into(), "Nocny".into()], 0);
        c.voice = Some(stellarr_client::voice::fixture());
        c.me_id("ja".into());
        let rooms = [
            ("ogólny", "text", None),
            ("Przy ognisku", "voice", None),
            ("wypady", "text", Some("a")),
        ];
        let rooms = rooms.map(|(name, kind, section)| Room {
            id: name.into(),
            kind: kind.into(),
            name: name.into(),
            section_id: section.map(str::to_owned),
            topic: String::new(),
            user_limit: 0,
        });
        let sections = vec![Section {
            id: "a".into(),
            name: "Wyjazdy".into(),
        }];
        let rooms = rooms.to_vec();
        c.navigation(Arc::new(Layout { rooms, sections }), &names);
        let person = |id: &str, name: &str, presence: &str| Member {
            id: id.into(),
            display_name: name.into(),
            presence: presence.into(),
            ..Default::default()
        };
        c.roster_members(&[
            person("ja", "Ja", "online"),
            person("maja", "Maja Nowak", "idle"),
        ]);
        c.composer_permissions(
            ["manageChannels", "manageServer", "moderateMembers"]
                .map(str::to_owned)
                .to_vec(),
        );
        c
    }
    /// The words the pointer at `x`, `y` is told.
    fn at(c: &mut ChatScene, (x, y): (i32, i32)) -> Option<String> {
        c.event(Event::Move(x, y), 0);
        c.frame_title().map(|(r, words)| {
            assert!(r.contains(x, y), "{words}");
            words
        })
    }
    /// And at the middle of `control`.
    fn told(c: &mut ChatScene, control: Control) -> Option<String> {
        // A row's cog is there once the pointer is on the row.
        let row = match control {
            ChannelCog(i) => Channel(i),
            VoiceCog(i) => Voice(i),
            _ => control,
        };
        // A voice channel's box holds its people under the row.
        let middle = |r: Rect| (r.x + r.width as i32 / 2, r.y + r.height.min(44) as i32 / 2);
        let r = c.control_place(row).unwrap();
        at(c, middle(r));
        let r = c.control_place(control).unwrap();
        at(c, middle(r))
    }
    /// And on the second line of the account row, which may be cut there.
    fn state(c: &mut ChatScene) -> Option<String> {
        let (r, _) = c.account_status_line().unwrap();
        at(c, (r.x + 5, r.y + 5))
    }

    #[test]
    fn every_icon_of_the_frame_says_what_it_does() {
        let mut c = scene(1280);
        for (control, words) in [
            (Server(1), "Nocny"),
            (Social, web!("shell.friendsAndMessages")),
            (Manage, web!("shell.editServer")),
            (Invite, web!("shell.inviteToServer")),
            (Group(0), web!("shell.dragChannel")),
            (RailSettings(Some(0)), web!("shell.createChannel")),
            (ChannelCog(0), web!("voiceBar.channelSettings")),
            (VoiceCog(0), web!("voiceBar.channelSettings")),
            (History, web!("room.channelPanel")),
            (Notifications, web!("notifications.open")),
            (Admin, web!("common.openSettings")),
        ] {
            assert_eq!(told(&mut c, control).as_deref(), Some(words), "{control:?}");
        }
        assert_eq!(
            state(&mut c).as_deref(),
            Some(web!("account.presence.onlineLabel"))
        );
        let section = (0..3).find(|&i| c.section_heading(i)).unwrap();
        assert_eq!(
            told(&mut c, RailSettings(Some(section))).as_deref(),
            Some(web!("settings.sectionSettings"))
        );
        // What has its name on it says nothing more.
        for control in [Group(section), Channel(0), Voice(0)] {
            assert_eq!(told(&mut c, control), None, "{control:?}");
        }
    }

    #[test]
    fn the_members_list_names_its_arrow_and_the_faces_alone() {
        let mut c = scene(1280);
        assert_eq!(c.geometry.roster.width, 60);
        assert_eq!(told(&mut c, Roster).as_deref(), Some(web!("roster.expand")));
        assert_eq!(
            told(&mut c, Person(1)),
            Some(format!("Maja Nowak, {}", web!("presence.idle")))
        );
        c.activate(Roster);
        assert_eq!(
            told(&mut c, Roster).as_deref(),
            Some(web!("roster.collapse"))
        );
        assert_eq!(told(&mut c, Person(1)), None);
        // Under 1024 px the header's button brings the list in.
        let mut c = scene(900);
        assert_eq!(told(&mut c, Roster).as_deref(), Some(web!("room.people")));
    }

    #[test]
    fn a_rows_marks_speak_for_themselves() {
        let mut c = scene(1280);
        c.muted_channels([&"wypady".to_owned()]);
        let row = c.control_place(Channel(1)).unwrap();
        let bell = c.row_end(1, row).bell.unwrap();
        // The cog comes under the pointer and moves the bell aside.
        at(&mut c, (bell.x - 40, bell.y));
        let bell = c.row_end(1, row).bell.unwrap();
        assert_eq!(
            at(&mut c, (bell.x + 5, bell.y + 5)).as_deref(),
            Some(web!("channel.notificationsMuted"))
        );
        assert_eq!(at(&mut c, (row.x + 40, bell.y + 5)), None);

        let id = c.voice.as_ref().unwrap().rooms[0].id.clone();
        let v = c.voice.as_mut().unwrap();
        v.members.get_mut(&id).unwrap()[1].camera = true;
        let seat = c.control_place(Occupant(0, 1)).unwrap();
        let camera = c.seat_camera(0, 1, seat).unwrap();
        assert_eq!(
            at(&mut c, (camera.x + 5, camera.y + 5)).as_deref(),
            Some(web!("shell.cameraOn"))
        );
        assert_eq!(
            at(&mut c, (seat.x + 40, camera.y + 5)).as_deref(),
            Some(web!("shell.dragVoiceMember"))
        );
        // Who may move nobody else is told so of nobody else.
        c.composer_permissions(vec![]);
        assert_eq!(at(&mut c, (seat.x + 40, camera.y + 5)), None);
    }

    #[test]
    fn a_note_waits_for_a_resting_pointer_and_goes_with_a_press() {
        let mut c = scene(1280);
        let mut s = Surface::recorder(1280, 800);
        let mut drawn = |c: &ChatScene, now| {
            s.frame(now, Reduce::Off);
            s.reset();
            c.paint_frame_title(&mut s, c.frame_title());
            !s.commands().is_empty()
        };
        assert!(told(&mut c, Invite).is_some());
        assert!(!drawn(&c, 0) && !drawn(&c, 400));
        assert!(drawn(&c, 700));
        c.event(Event::Down, 700);
        assert!(!drawn(&c, 710));
        c.event(Event::Up, 720);
        c.take_action();
        assert!(!drawn(&c, 2000), "not again before the pointer has left");
    }

    #[test]
    fn the_messages_side_names_the_servers_and_the_foot_too() {
        let mut c = scene(1280);
        c.open_social();
        c.take_action();
        for (control, words) in [
            (Server(1), "Nocny"),
            (Social, web!("shell.friendsAndMessages")),
            (Admin, web!("common.openSettings")),
        ] {
            assert_eq!(told(&mut c, control).as_deref(), Some(words), "{control:?}");
        }
        assert_eq!(
            state(&mut c).as_deref(),
            Some(web!("account.presence.onlineLabel"))
        );
    }
}
