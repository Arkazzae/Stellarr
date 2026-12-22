//! What an input method composes on this side: in a message, in the two
//! searches and in the name of a friend to add.
use super::*;

impl ChatScene {
    /// The foot of the caret in the field that has the keyboard, where the
    /// method puts its window. A recovery code takes none, as a password
    /// field in the browser.
    pub(crate) fn direct_ime(&self) -> Option<(i32, i32)> {
        if self.tools.is_open() || self.social.security.is_some() {
            return None;
        }
        if self.dm_composing() && self.talk_keys() {
            let (r, hand) = self.dm_words()?;
            return Some(self.draft_foot(r, &self.social.field, hand));
        }
        let b = self.side_writes()?;
        let buttons = self.social_buttons();
        let (_, r, _) = buttons.iter().find(|(c, ..)| *c == b)?;
        Some(self.side_line(&b, *r)?.foot())
    }
    /// The field of the lists or of the Friends page that what is typed goes
    /// to.
    fn side_writes(&self) -> Option<Button> {
        let p = &self.social;
        let under = p.security.is_some()
            || p.friends.ask.is_some()
            || p.friends.menu.is_some()
            || p.later.when.is_some();
        if under {
            return None;
        }
        if p.home.find {
            return Some(Button::Find);
        }
        let page = p.home.typing && p.conversation.is_none();
        (page && !self.rail_only() && !self.floating()).then_some(Button::Input)
    }
    /// What is composed in the field `b` of those.
    pub(super) fn side_ime(&self, b: &Button) -> &str {
        if self.preedit.is_empty() || self.side_writes().as_ref() != Some(b) {
            return "";
        }
        &self.preedit
    }
    /// Hears what is composed in one of these fields. True for what is the
    /// method's alone.
    pub(super) fn direct_composes(&mut self, event: &Event) -> bool {
        let news = matches!(event, Event::Preedit(_));
        if !news && self.preedit.is_empty() {
            return false;
        }
        if self.direct_ime().is_some() {
            return crate::editor::heard_composing(&mut self.preedit, event);
        }
        // Nothing is written in here any more.
        if news {
            self.preedit.clear()
        }
        news
    }
}

#[cfg(test)]
mod tests {
    use super::super::composer::dm_plain;
    use super::super::tests::{chat, click, friends, page};
    use super::*;

    fn press(scene: &mut ChatScene, b: &Button) -> Rect {
        let buttons = scene.social_buttons();
        let (_, r, _) = buttons.iter().find(|(c, ..)| c == b).expect("on screen");
        click(scene, *r);
        *r
    }
    fn compose(scene: &mut ChatScene, words: &str) {
        scene.event(Event::Preedit(words.into()), 0);
    }
    fn pixels(scene: &ChatScene) -> Vec<u8> {
        let mut s = Surface::new(scene.geometry.w, scene.geometry.h);
        scene.draw(&mut s);
        s.pixels().to_vec()
    }

    #[test]
    fn a_method_composes_in_the_searches_and_in_a_name_to_add() {
        for (field, tab) in [
            (Button::Find, Tab::Online),
            (Button::Input, Tab::All),
            (Button::Input, Tab::Add),
        ] {
            let mut scene = chat();
            scene.resize(1280, 720);
            scene.open_social();
            scene.take_action();
            scene.social_result(View::List(friends()));
            press(&mut scene, &Button::Tab(tab));
            // The channel's field is out of sight, and nothing here has the
            // keyboard yet.
            assert!(scene.ime_position().is_none());
            compose(&mut scene, "ni");
            assert!(scene.preedit.is_empty());

            let r = press(&mut scene, &field);
            scene.event(Event::Text("leon".into()), 0);
            scene.event(Event::Key(Key::Left), 0);
            let words = |c: &ChatScene| {
                let home = &c.social.home;
                match tab {
                    Tab::Online => home.recent.body.clone(),
                    Tab::Add => c.social.friends.add.body.clone(),
                    _ => home.query.body.clone(),
                }
            };
            let (before, y) = scene.ime_position().expect("a place for its window");
            assert!(r.contains(before, y - 1));
            let plain = pixels(&scene);
            compose(&mut scene, "ni");
            assert_eq!(words(&scene), "leon", "nothing is in the words yet");
            assert!(scene.ime_position().unwrap().0 > before);
            assert_ne!(pixels(&scene), plain);
            // The keys are the method's until it is done.
            scene.event(Event::Key(Key::Backspace), 0);
            assert_eq!(words(&scene), "leon");
            scene.event(Event::Text("日".into()), 0);
            assert_eq!(words(&scene), "leo日n");
            assert!(scene.preedit.is_empty());
            // One given up leaves the words as they were.
            compose(&mut scene, "ni");
            compose(&mut scene, "");
            scene.event(Event::Key(Key::Backspace), 0);
            assert_eq!(words(&scene), "leon");
        }
    }

    #[test]
    fn what_is_composed_in_a_long_name_shows_at_its_caret() {
        let mut scene = chat();
        scene.resize(960, 640);
        scene.open_social();
        scene.take_action();
        scene.social_result(View::List(friends()));
        press(&mut scene, &Button::Find);
        scene.event(Event::Text("szukana osoba ".repeat(9)), 0);
        compose(&mut scene, "nihongo");
        let buttons = scene.social_buttons();
        let r = buttons.iter().find(|(b, ..)| *b == Button::Find).unwrap().1;
        let line = scene.side_line(&Button::Find, r).unwrap();
        assert!(line.shown.ends_with("nihongo"));
        assert!(line.clip.contains(line.caret.x, line.y + 4));
        assert_eq!(scene.ime_position(), Some(line.foot()));
    }

    #[test]
    fn a_method_composes_in_a_private_message_and_not_in_a_code() {
        let mut scene = dm_plain(1280, 720);
        scene.take_action();
        let (r, _) = scene.dm_words().unwrap();
        let (before, y) = scene.ime_position().expect("a place for its window");
        assert!(r.contains(before, y - 1));
        compose(&mut scene, "ni");
        assert!(scene.ime_position().unwrap().0 > before);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(scene.take_action().is_none(), "Enter is the method's");
        scene.event(Event::Text("日".into()), 0);
        assert_eq!(scene.social.field.body, "日");
        // Another conversation begins with nothing composed.
        compose(&mut scene, "ni");
        scene.social_result(View::Conversation(friends(), "dm".into(), page(false)));
        assert!(scene.preedit.is_empty());

        press(&mut scene, &Button::Unlock);
        assert!(scene.typing() && scene.ime_position().is_none());
        compose(&mut scene, "ni");
        assert!(scene.preedit.is_empty());
    }
}
