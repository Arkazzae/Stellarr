//! The web's `title`s of this side: what an icon does and what a mark on a
//! row means, said once the pointer has rested on it for a while.
use super::*;
use friends::presence;
use rail::{call_mark, lock_mark, row_face};

impl ChatScene {
    /// What the pointer rests on that has a `title`, and its words.
    pub(crate) fn dm_titled(&self) -> Option<(Rect, String)> {
        let p = &self.social;
        let held = self.shell.coarse || p.pressed.is_some();
        if held || self.dm_rail_covered() || self.shell.card.is_some() {
            return None;
        }
        let (x, y) = p
            .home
            .mouse
            .filter(|&(x, y)| !self.field_pop_covers(x, y))?;
        if let Some(note) = self.field_titled() {
            return Some(note);
        }
        let b = p.hover.as_ref()?;
        match b {
            // The parts of a conversation's row speak for themselves.
            Button::Run(Op::Read(id, None)) => {
                let row = self.rail_place(b)?;
                let c = p.list.conversations.iter().find(|c| c.id == *id)?;
                let read = c.unread == 0;
                let mut marks = vec![];
                if c.bot().is_none() {
                    let state = presence(p.user(&c.peer.id).unwrap_or(&c.peer));
                    marks.push((row_face(row), state));
                }
                if self.wears_lock(c) {
                    marks.push((lock_mark(row, !read), web!("e2ee.lock")));
                }
                if read && self.dm_in_call(id) {
                    marks.push((call_mark(row), web!("shell.activeCall")));
                }
                let mark = marks.into_iter().find(|(r, _)| r.contains(x, y));
                return mark.map(|(r, words)| (r, words.into()));
            }
            Button::Near(id) => {
                let (r, line) = self.nearby_words(p.user(id)?)?;
                return r.contains(x, y).then_some((r, line));
            }
            _ => {}
        }
        let (_, r, label) = self.social_buttons().into_iter().find(|(c, ..)| c == b)?;
        let words = match (b, label) {
            (Button::NewChat, _) => web!("dm.newConversation").into(),
            (Button::Browse | Button::DropTime, _) => self.social_name(b, label)?,
            (Button::Write(c), _) => self.box_title(*c)?,
            (Button::Menu(_), "dots") => web!("voiceBar.more").into(),
            (Button::Run(Op::Accept(_)), "tick") => web!("friends.accept").into(),
            (Button::Run(Op::Dismiss(_)), "x") => web!("friends.decline").into(),
            (Button::Run(Op::Open(_)) | Button::WriteNear(_), "thread")
            | (Button::CallPerson(_), "phone") => self.social_name(b, label)?,
            _ => self.dm_title(b)?.into(),
        };
        Some((r, words))
    }
    /// What has a `title` in the message's box and is no button of this side:
    /// a command's two, and the microphone, which is off here.
    fn field_titled(&self) -> Option<(Rect, String)> {
        let (x, y) = self.talk_pointer().filter(|_| self.dm_composing())?;
        let mut notes = self.argument_titles();
        if notes.is_empty() {
            let area = self.social_area();
            let row = self.dm_row(area.x, area.width);
            let off = if row.send.is_some() {
                web!("composer.voiceMustBeSeparate")
            } else {
                web!("composer.recordingUnavailable")
            };
            let mut slots = row.slots.into_iter();
            notes.extend(slots.find(|(b, _)| b.is_none()).map(|(_, r)| (r, off)));
        }
        let (r, words) = notes.into_iter().find(|(r, _)| r.contains(x, y))?;
        Some((r, words.into()))
    }
    pub(crate) fn paint_dm_title(&self, s: &mut Surface) {
        if let Some((at, words)) = self.dm_titled() {
            self.title_note(s, ("dm", at.x, at.y, &words), at, &words)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::social::composer::{dm_plain, dm_press};
    use crate::social::tests::{chat, friends};

    /// The words the pointer at the middle of `r` is told.
    fn told(scene: &mut ChatScene, r: Rect) -> Option<String> {
        let at = Event::Move(r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
        scene.event(at, 0);
        scene.dm_titled().map(|(_, words)| words)
    }

    #[test]
    fn icons_and_marks_say_what_they_are_where_the_pointer_rests() {
        let mut scene = chat();
        scene.resize(1280, 800);
        scene.open_social();
        scene.take_action();
        let mut list = friends();
        // Encrypted, and read.
        list.conversations[0].unread = 0;
        let id = list.conversations[0].id.clone();
        scene.social_result(View::List(list));
        let row = Button::Run(Op::Read(id, None));
        let row = scene.rail_place(&row).unwrap();
        assert_eq!(
            told(&mut scene, row_face(row)).as_deref(),
            Some(web!("presence.online"))
        );
        assert_eq!(
            told(&mut scene, lock_mark(row, false)).as_deref(),
            Some(web!("e2ee.lock"))
        );
        assert!(told(&mut scene, row).is_none(), "the name says itself");
        for (b, words) in [
            (Button::NewChat, web!("dm.newConversation")),
            (Button::Menu("maja".into()), web!("voiceBar.more")),
            (
                Button::WriteNear("maja".into()),
                tr!(
                    "Napisz do Maja Nowak",
                    "Write to Maja Nowak",
                    "Maja Nowak schreiben"
                ),
            ),
        ] {
            let list = scene.social_buttons();
            let r = list.iter().find(|(c, ..)| *c == b).unwrap().1;
            assert_eq!(told(&mut scene, r).as_deref(), Some(words));
        }
        // What a person says of themselves, whole though the column cuts it.
        let (line, _) = scene
            .nearby_words(scene.social.user("maja").unwrap())
            .unwrap();
        assert_eq!(told(&mut scene, line).as_deref(), Some("W górach"));
        // A press puts the note away.
        scene.event(Event::Down, 0);
        assert!(scene.dm_titled().is_none());
    }

    #[test]
    fn the_box_of_a_conversation_says_what_a_channels_does() {
        let mut scene = dm_plain(1280, 800);
        let button = |scene: &ChatScene, b: Button| {
            let list = scene.social_buttons();
            list.iter().find(|(c, ..)| *c == b).unwrap().1
        };
        let mic = |scene: &ChatScene| {
            let area = scene.social_area();
            let slots = scene.dm_row(area.x, area.width).slots;
            slots.iter().find(|(b, _)| b.is_none()).unwrap().1
        };
        for (c, words) in [
            (Control::Format, web!("composer.format")),
            (Control::CodeMode, web!("composer.sendAsCode")),
        ] {
            let r = button(&scene, Button::Write(c));
            assert_eq!(told(&mut scene, r).as_deref(), Some(words));
        }
        let r = mic(&scene);
        let off = web!("composer.recordingUnavailable");
        assert_eq!(told(&mut scene, r).as_deref(), Some(off));
        scene.event(Event::Text("Hej".into()), 0);
        let r = mic(&scene);
        let apart = web!("composer.voiceMustBeSeparate");
        assert_eq!(told(&mut scene, r).as_deref(), Some(apart));
        // The grid of emoji stands on the box, and on a phone over it.
        dm_press(&mut scene, Button::Emoji);
        assert_eq!(told(&mut scene, r).as_deref(), Some(apart));
        scene.event(Event::Key(Key::Escape), 0);
        assert!(!scene.emoji.is_open());
        scene.resize(390, 800);
        let r = button(&scene, Button::Browse);
        assert!(told(&mut scene, r).is_some());
        dm_press(&mut scene, Button::Emoji);
        assert!(told(&mut scene, r).is_none());
    }

    #[test]
    fn the_header_and_the_profile_say_what_their_pictures_do() {
        let mut scene = dm_plain(1280, 800);
        scene.voice = Some(stellarr_client::voice::fixture());
        let mut said = |b: Button| {
            let list = scene.social_buttons();
            let r = list.iter().find(|(c, ..)| *c == b).unwrap().1;
            told(&mut scene, r)
        };
        for (b, words) in [
            (Button::Call, web!("dm.startCall")),
            (Button::Camera, web!("voiceBar.cameraStart")),
            (Button::Profile("maja".into()), web!("common.profile")),
        ] {
            assert_eq!(said(b).as_deref(), Some(words));
        }
        assert!(said(Button::Who).is_none(), "the name says itself");
        scene.social.calls.insert("dm".into(), vec!["maja".into()]);
        let r = scene.social_buttons();
        let r = r.iter().find(|(c, ..)| *c == Button::Call).unwrap().1;
        let join = web!("dm.joinCall");
        assert_eq!(told(&mut scene, r).as_deref(), Some(join));
    }

    #[test]
    fn a_note_waits_until_the_pointer_has_rested() {
        use stellarr_ui::motion::Reduce;
        let mut scene = chat();
        scene.resize(1280, 800);
        scene.open_social();
        scene.take_action();
        scene.social_result(View::List(friends()));
        let list = scene.social_buttons();
        let new = list.iter().find(|(b, ..)| *b == Button::NewChat).unwrap().1;
        assert!(told(&mut scene, new).is_some());
        let mut s = Surface::recorder(1280, 800);
        let mut drawn = |now| {
            s.frame(now, Reduce::Off);
            s.reset();
            scene.paint_dm_title(&mut s);
            s.commands().len()
        };
        assert_eq!([drawn(0), drawn(400)], [0, 0]);
        assert!(drawn(700) > 0);
    }
}
