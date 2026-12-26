//! The questions of private conversations: before somebody leaves the
//! friends, before a block and before encryption goes off. The card closes
//! with its answer; what became of it shows where it was asked.
use super::*;
use crate::accessibility::Snapshot;
use crate::chat_ops::confirm::{About, Confirm, Heard, Words};
use crate::controls::{Answer, Stop};

/// What is asked before `op`, and about whom. None where nothing is.
fn words(op: &Op) -> Option<(Words, &str)> {
    let encryption = |title, detail, yes| Words {
        title,
        detail,
        yes,
        busy: "",
        failure: "",
        danger: false,
    };
    Some(match op {
        Op::Block(id) => (Words::block(), id),
        Op::Remove(id) => (Words::remove_friend(), id),
        Op::Disable(_, id, _) => {
            let words = encryption(
                web!("e2ee.disable.title"),
                web!("e2ee.disable.detail"),
                web!("e2ee.disable.confirm"),
            );
            (words, id)
        }
        _ => return None,
    })
}

impl ChatScene {
    /// Asks before `op`, which "yes" then sends. The menu it was picked from
    /// closes.
    pub(super) fn ask_in_private(&mut self, op: Op) {
        let p = &mut self.social;
        let Some((mut words, id)) = words(&op) else {
            return;
        };
        let person = p.user(id);
        let bot = person.and_then(|u| p.bot_of(u));
        if bot.is_some() {
            words = Words::block_bot();
        }
        let about = person.map(|u| {
            let handle = bot.map_or(&*u.username, Conversation::handle);
            About::person(&u.id, &u.display_name, handle)
        });
        let asked = Confirm::new(words, op);
        p.friends.ask = Some(match about {
            Some(about) => asked.about(about),
            None => asked,
        });
        let menu = p.friends.menu.take();
        let from = p.home.focus.take();
        p.friends.back = from.map(|at| menu.map_or(at, Button::Menu));
        p.notice = "";
        self.settle();
    }
    /// An open question takes every input.
    pub(super) fn private_question_event(&mut self, e: &Event) -> bool {
        let Some(mut asked) = self.social.friends.ask.take() else {
            return false;
        };
        let yes = match self.hear_confirm(&mut asked, e) {
            Heard::Answered(Answer::No) => false,
            // It waits for what is under way.
            Heard::Answered(Answer::Yes) if !self.social.busy() => true,
            _ => {
                self.social.friends.ask = Some(asked);
                return true;
            }
        };
        // The keyboard goes back to what asked.
        let keyed = self.keyboard_led();
        let p = &mut self.social;
        p.home.focus = p.friends.back.take().filter(|_| keyed);
        self.settle();
        if yes {
            let p = &mut self.social;
            if matches!(asked.deed, Op::Disable(..)) {
                p.later = Default::default();
            }
            self.send_private(asked.deed);
        }
        true
    }
    /// Asked for every frame, so that a closed one leaves as it came.
    pub(super) fn paint_private_question(&self, s: &mut Surface) {
        let asked = self.social.friends.ask.as_ref();
        self.paint_confirm(s, "private question", asked, false)
    }
    /// The open question for a reader.
    pub(super) fn accessible_private_question(&self, tree: &mut Snapshot) {
        if let Some(asked) = &self.social.friends.ask {
            asked.read(tree, self.screen(), None)
        }
    }
    pub(crate) fn private_question_cursor(&self) -> Option<Cursor> {
        let asked = self.social.friends.ask.as_ref()?;
        Some(asked.cursor(self.screen(), self.pointer))
    }
    /// A reader moved to an answer.
    pub(crate) fn private_question_focus(&mut self, stop: Stop) -> bool {
        let p = &mut self.social;
        let asked = p.friends.ask.as_mut().filter(|_| p.open);
        asked.is_some_and(|asked| asked.stand(stop))
    }
    /// Presses an answer of the open question.
    #[cfg(test)]
    pub(super) fn answer_in_private(&mut self, yes: bool) {
        let asked = self.social.friends.ask.as_ref().expect("a question");
        let l = asked.laid(self.screen());
        let at = if yes { l.yes.unwrap() } else { l.no };
        crate::social::tests::click(self, at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::Target;
    use crate::social::tests::{chat, friends, page};

    fn asked(w: u32, h: u32, op: Op) -> ChatScene {
        let mut scene = chat();
        scene.resize(w, h);
        scene.open_social();
        scene.take_action();
        scene.social_result(View::List(friends()));
        scene.friends_nav(&Button::Ask(op));
        scene
    }

    #[test]
    fn a_reader_hears_who_the_question_is_about_and_nothing_under_it() {
        let mut scene = asked(1280, 800, Op::Block("maja".into()));
        let tree = Snapshot::new(1., None, Some(&scene));
        let card = tree
            .items
            .iter()
            .find(|i| *i.target() == Target::Question(None));
        let card = card.expect("the question");
        assert_eq!(card.node.label(), Some(web!("confirm.blockTitle")));
        let told = card.node.description().unwrap();
        assert!(told.contains("Maja") && told.contains("@maja"), "{told}");
        let under = |t: &Target| matches!(t, Target::Social(_));
        assert!(!tree.items.iter().any(|i| under(i.target())));
        let yes =
            |i: &&crate::accessibility::Item| *i.target() == Target::Question(Some(Stop::Yes));
        let yes = tree.items.iter().find(yes).expect("yes");
        assert!(yes.focus(None, Some(&mut scene)));
        scene.event(Event::Key(Key::Enter), 0);
        let sent = Some(Action::Social(Op::Block("maja".into())));
        assert_eq!(scene.take_action(), sent);
    }

    #[test]
    fn the_keyboard_goes_back_to_what_asked() {
        let mut scene = asked(1280, 800, Op::Open("maja".into()));
        assert!(scene.social.friends.ask.is_none(), "nothing to ask");
        let menu = Button::Menu("maja".into());
        scene.social.home.focus = Some(menu.clone());
        scene.friends_nav(&menu);
        assert!(matches!(scene.social.home.focus, Some(Button::Ask(_))));
        scene.friends_nav(&Button::Ask(Op::Remove("maja".into())));
        assert!(scene.social.home.focus.is_none());
        scene.event(Event::Key(Key::Escape), 0);
        assert!(scene.social.friends.ask.is_none());
        assert!(scene.social.home.focus == Some(menu));
    }

    #[test]
    fn the_drawer_stays_behind_the_question_asked_from_it() {
        let shown = |drawer| {
            let mut scene = chat();
            scene.resize(900, 700);
            scene.open_social();
            scene.take_action();
            scene.social_result(View::Conversation(friends(), "dm".into(), page(false)));
            if drawer {
                scene.friends_nav(&Button::Who);
            }
            assert_eq!(scene.floating(), drawer);
            scene.friends_nav(&Button::Ask(Op::Block("maja".into())));
            let mut s = Surface::new(900, 700);
            scene.draw(&mut s);
            // In the drawer's top corner, beside its header's words.
            let at = 4 * (900 * 3 + 900 - panel::COLUMN as usize + 3);
            s.pixels()[at..at + 3].to_vec()
        };
        assert_ne!(shown(true), shown(false));
    }

    #[test]
    fn an_answered_question_stays_to_leave() {
        use stellarr_ui::motion::{Reduce, STANDARD};
        let mut scene = asked(1280, 800, Op::Block("maja".into()));
        let mut s = Surface::recorder(1280, 800);
        // Its scrim and its card, half way out.
        let mut leaving = |scene: &ChatScene, now| {
            s.frame(now, Reduce::Off);
            s.reset();
            scene.draw(&mut s);
            let half = 1. - STANDARD.at(0.5);
            let half = |l: &&stellarr_ui::paint::Layer| (l.opacity - half).abs() < 0.001;
            s.layers().iter().filter(half).count()
        };
        leaving(&scene, 0);
        assert_eq!(leaving(&scene, 1000), 0);
        scene.answer_in_private(false);
        assert!(scene.social.friends.ask.is_none());
        leaving(&scene, 2000);
        assert_eq!(leaving(&scene, 2070), 2);
        assert_eq!(leaving(&scene, 2200), 0);
    }
}
