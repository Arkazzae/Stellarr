//! The web's `title`s of this side: what an icon does and what a mark on a
//! row means, said once the pointer has rested on it for a while.
use super::*;
use friends::presence;
use rail::{call_mark, lock_mark, row_face};

impl ChatScene {
    /// What the pointer rests on that has a `title`, and its words.
    fn titled(&self) -> Option<(Rect, String)> {
        let p = &self.social;
        if p.pressed.is_some() || self.dm_rail_covered() || self.shell.card.is_some() {
            return None;
        }
        let (x, y) = p.home.mouse?;
        let b = p.hover.as_ref()?;
        match b {
            // The parts of a conversation's row speak for themselves.
            Button::Run(Op::Read(id, None)) => {
                let row = self.rail_place(b)?;
                let c = p.list.conversations.iter().find(|c| c.id == *id)?;
                let read = c.unread == 0;
                let mut marks = vec![(
                    row_face(row),
                    presence(p.user(&c.peer.id).unwrap_or(&c.peer)),
                )];
                if c.encryption.as_ref().is_some_and(|e| e.state == "on") {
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
            (Button::Menu(_), "dots") => web!("voiceBar.more").into(),
            (Button::Run(Op::Accept(_)), "tick") => web!("friends.accept").into(),
            (Button::Run(Op::Dismiss(_)), "x") => web!("friends.decline").into(),
            (Button::Run(Op::Open(_)) | Button::WriteNear(_), "thread")
            | (Button::CallPerson(_), "phone") => self.social_name(b, label)?,
            _ => return None,
        };
        Some((r, words))
    }
    pub(crate) fn paint_dm_title(&self, s: &mut Surface) {
        if let Some((at, words)) = self.titled() {
            self.title_note(s, ("dm", at.x, at.y, &words), at, &words)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::social::tests::{chat, friends};

    /// The words the pointer at the middle of `r` is told.
    fn told(scene: &mut ChatScene, r: Rect) -> Option<String> {
        let at = Event::Move(r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
        scene.event(at, 0);
        scene.titled().map(|(_, words)| words)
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
        assert!(scene.titled().is_none());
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
