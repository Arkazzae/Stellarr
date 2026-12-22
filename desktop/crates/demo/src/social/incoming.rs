//! The receiving half of a direct call, as the web's `dm-call-banner`: the
//! caller's face and name, "calling you", then round answer and decline
//! buttons, over whatever is open until the call is answered, declined or
//! over. Only a card asking for keys lies over it. Answering joins straight
//! away only where the conversation's own checks allow a call: a plain
//! conversation, or an encrypted one open and unlocked. A locked one is
//! opened and unlocked first, once what is on its way has its answer.
use super::*;
use accessibility::{Snapshot, Target};
use accesskit::{Node, Role};
use stellarr_ui::text::{Face, LineBox};

mod ring;
pub(super) use ring::Held;

/// `.dm-call-copy span`: 12 px at 1.25.
const LINE_H: i32 = 15;

impl ChatScene {
    /// The banner, its answer button and its decline button, where they can
    /// be pressed.
    pub(crate) fn banner(&self) -> Option<(Rect, Rect, Rect)> {
        // The cards of an encrypted conversation lie over it, as on web.
        let covered = self.social.open && self.social.security.is_some();
        self.ring_place().filter(|_| !covered)
    }
    fn ring_place(&self) -> Option<(Rect, Rect, Rect)> {
        if self.social.ringing.is_empty() {
            return None;
        }
        let c = self.ringing_conversation()?;
        let w = self.geometry.w.saturating_sub(24).min(420);
        if w < 200 {
            return None;
        }
        let x = (self.geometry.w - w) as i32 / 2;
        let side = if self.shell.coarse || self.geometry.w < 768 {
            44
        } else {
            38
        };
        let decline = x + w as i32 - 13 - side as i32;
        let answer = decline - 11 - side as i32;
        let left = x + 13 + 40 + 11;
        let words = self.ring_words(c);
        let lines = wrap(&words, 12, (answer - 11 - left).max(0) as u32).count() as i32;
        let copy = 19 + LINE_H * lines;
        let h = (copy.max(side as i32) + 22).max(68);
        let card = Rect::new(x, 16, w, h as u32);
        let mid = card.y + (h - side as i32) / 2;
        Some((
            card,
            Rect::new(answer, mid, side, side),
            Rect::new(decline, mid, side, side),
        ))
    }

    fn ringing_conversation(&self) -> Option<&Conversation> {
        let id = self.ringing_channel()?;
        self.social.list.conversations.iter().find(|c| c.id == id)
    }
    /// The conversation is the open one.
    pub(super) fn is_open(&self, c: &Conversation) -> bool {
        self.social.open && self.social.current().is_some_and(|o| o.id == c.id)
    }
    /// The call can be joined as things stand. What was unlocked is the open
    /// conversation, never another one that rings.
    pub(super) fn answerable(&self, c: &Conversation) -> bool {
        if self.is_open(c) {
            self.social.callable(c)
        } else {
            c.plain()
        }
    }
    /// Not encrypted, and the person has not agreed here to go on that way:
    /// nothing pressed here answers it.
    fn unanswerable(&self, c: &Conversation) -> bool {
        !encrypted(c) && !c.plain()
    }
    /// The line under the caller's name.
    fn ring_words(&self, c: &Conversation) -> std::borrow::Cow<'static, str> {
        if self.unanswerable(c) {
            room::unsettled().into()
        } else if encrypted(c) {
            format!("{} · {}", web!("dm.callingYou"), web!("dm.callEncrypted")).into()
        } else {
            web!("dm.callingYou").into()
        }
    }
    /// The two answers for the keyboard and a screen reader. A press is
    /// taken before the panel sees it, see `banner_event`.
    pub(super) fn banner_controls(&self) -> Vec<(Button, Rect, &'static str)> {
        let Some((_, answer, decline)) = self.banner() else {
            return vec![];
        };
        let Some(c) = self.ringing_conversation() else {
            return vec![];
        };
        let mut out = vec![];
        if !self.unanswerable(c) {
            out.push((Button::Answer, answer, "phone"));
        }
        let decline_op = Button::Run(Op::Decline(c.id.clone()));
        out.push((decline_op, decline, "phoneX"));
        out
    }
    /// The card itself, named after the caller, and its place in the tree.
    pub(super) fn accessible_banner(&self, tree: &mut Snapshot) -> Option<usize> {
        let (card, ..) = self.banner()?;
        let c = self.ringing_conversation()?;
        let mut node = Node::new(Role::Dialog);
        node.set_label(ring_name(c));
        node.set_description(self.ring_words(c).into_owned());
        tree.push(Target::Ringing, card, node, false);
        Some(tree.items.len() - 1)
    }

    pub(crate) fn draw_incoming(&self, s: &mut Surface) {
        if self.banner().is_some() {
            self.paint_ring(s)
        }
    }
    /// The card, also under one that asks for keys.
    pub(super) fn paint_ring(&self, s: &mut Surface) {
        let Some((r, answer, decline)) = self.ring_place() else {
            return;
        };
        let Some(c) = self.ringing_conversation() else {
            return;
        };
        let tones = self.appearance.tones;
        self.modal_shadow(s, r, 14);
        s.rounded(r, 14, PANEL);
        s.border(r, 14, 1, tones.line_strong);
        let u = self.social.user(&c.peer.id).unwrap_or(&c.peer);
        let face = Rect::new(r.x + 13, r.y + (r.height as i32 - 40) / 2, 40, 40);
        self.person_face(s, face, &u.id, Some(&u.presence), PANEL);
        let left = r.x + 13 + 40 + 11;
        let end = answer.x - 11;
        let room = (end - left).max(0) as u32;
        let words = self.ring_words(c);
        let lines: Vec<_> = wrap(&words, 12, room).collect();
        let copy = 19 + LINE_H * lines.len() as i32;
        let mut y = r.y + (r.height as i32 - copy) / 2;
        // `.dm-call-copy b`: a bare `<b>` at the body's 15 px, so 700.
        let face = Face::new(15, 700);
        let name = crate::shell::ellipsize_face(&u.display_name, face, room);
        let top = LineBox::centred_in(15, 1875, y, 19);
        view::label_face(s, left, top, end, &name, face, INK);
        y += 19;
        for line in lines {
            let top = LineBox::centred_in(12, 1500, y, LINE_H as u32);
            label(s, left, top, end, line, 12, BODY);
            y += LINE_H;
        }
        let pointer = self.social.call_pointer;
        let focus = self.social.home.focus.as_ref();
        let focus = focus.filter(|_| self.keyed(self.social.open));
        let held = self.ring_held().filter(|_| self.keyboard_led());
        let refused = self.unanswerable(c);
        for (area, glyph, ground, on) in [
            (
                answer,
                "phone",
                BRAND,
                focus == Some(&Button::Answer) || held == Some(false),
            ),
            (
                decline,
                "phoneX",
                tones.danger_line,
                matches!(focus, Some(Button::Run(Op::Decline(_)))) || held == Some(true),
            ),
        ] {
            let over = pointer.is_some_and(|(x, y)| area.contains(x, y));
            let (ground, ink) = match glyph {
                "phone" if refused => (OVER, DIM),
                "phone" if over => (tones.accent_hover, ON_BRAND),
                _ => (ground, ON_BRAND),
            };
            s.rounded(area, area.width / 2, ground);
            let at = (area.width as i32 - 18) / 2;
            stellarr_ui::icons::draw(s, glyph, area.x + at, area.y + at, 18, ink);
            if on {
                self.focus_ring(s, area, area.width / 2);
            }
        }
        for (area, words) in [(answer, web!("dm.answer")), (decline, web!("dm.decline"))] {
            let over = pointer.is_some_and(|(x, y)| area.contains(x, y));
            if over && !self.shell.coarse && self.social.call_press.is_none() {
                self.title_note(s, words, area, words);
            }
        }
    }

    pub(crate) fn banner_hover(&self) -> bool {
        self.social.call_pointer.is_some_and(|(x, y)| {
            self.banner()
                .is_some_and(|(_, a, b)| a.contains(x, y) || b.contains(x, y))
        })
    }

    /// Joins the call, or opens and unlocks the conversation whose keys it
    /// needs and joins it then.
    pub(super) fn answer_call(&mut self) {
        let call = self.ringing_conversation();
        let Some(c) = call.filter(|c| !self.unanswerable(c)) else {
            return;
        };
        let (id, encrypted) = (c.id.clone(), encrypted(c));
        let (name, peer) = (c.peer.display_name.clone(), c.peer.id.clone());
        let (ready, open) = (self.answerable(c), self.is_open(c));
        // The last one answered is the one to join.
        self.social.answer = None;
        if ready {
            if let Some(v) = self.voice.as_mut() {
                v.call(&id, &name, &peer, encrypted);
                self.relayout();
            }
        } else if open {
            self.call_here(Some(Wanted::Answer));
        } else {
            self.social.answer = Some(id);
            self.answer_waiting();
        }
    }
    /// Goes on with an answer whose conversation has to open first, over
    /// whatever else is there. One thing is on its way at a time: a message,
    /// a file or a step of the encryption in the open conversation has its
    /// answer first, and what is written there waits, as when the rail opens
    /// another one.
    pub(crate) fn answer_waiting(&mut self) {
        let Some(id) = self.social.answer.take() else {
            return;
        };
        let rings = self.ringing_conversation().filter(|c| c.id == id);
        let Some(c) = rings else {
            // They hung up, or it was declined.
            return;
        };
        let (peer, open) = (c.peer.id.clone(), self.is_open(c));
        let p = &self.social;
        let under_way = p.busy() || p.transferring || p.security.is_some();
        if self.action.is_some() || p.open && under_way {
            self.social.answer = Some(id);
            return;
        }
        if open {
            return self.call_here(Some(Wanted::Answer));
        }
        let read = Op::Read(id, None);
        if self.social.open {
            self.send_private(read);
        } else {
            self.open_social();
            self.social.friends.asked = vec![read.clone()];
            self.action = Some(Action::Social(read));
        }
        self.social.friends.call = Some(peer);
        self.social.wanted = Some(Wanted::Answer);
        self.relayout();
    }
    /// Declines the call: its card goes at once and stays away until the
    /// caller has hung up.
    pub(super) fn decline_call(&mut self, id: String) {
        if self.quietly(Op::Decline(id.clone())) {
            self.social.declined = Some(id);
        }
    }

    pub(crate) fn banner_event(&mut self, event: &Event) -> bool {
        match event {
            Event::Move(x, y) => self.social.call_pointer = Some((*x, *y)),
            Event::Blur | Event::Leave => {
                self.social.call_pointer = None;
                self.social.call_press = None;
            }
            _ => {}
        }
        let hit = self.banner().and_then(|(r, answer, decline)| {
            let (x, y) = self.social.call_pointer?;
            r.contains(x, y)
                .then_some((answer.contains(x, y), decline.contains(x, y)))
        });
        match event {
            Event::Down if hit.is_some() => {
                let (answer, decline) = hit.unwrap();
                if answer || decline {
                    self.social.call_press =
                        self.ringing_channel().map(|id| (id.to_owned(), decline))
                }
                true
            }
            Event::Up if self.social.call_press.is_some() => {
                let (id, decline) = self.social.call_press.take().unwrap();
                if self.ringing_channel() == Some(&id)
                    && hit == Some((!decline, decline))
                    && self.action.is_none()
                {
                    if decline {
                        self.decline_call(id);
                    } else {
                        self.answer_call();
                    }
                }
                true
            }
            _ => false,
        }
    }
}

/// The card's name: who calls.
fn ring_name(c: &Conversation) -> String {
    let name = &c.peer.display_name;
    tr_fmt!(
        "Połączenie od {name}",
        "Call from {name}",
        "Anruf von {name}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::social::{Encryption, State, User, View};
    use stellarr_client::voice::{self, Member, Roster, Update};

    #[test]
    fn incoming_call_answers_a_plain_conversation_at_once() {
        let mut scene = ChatScene::connected(
            960,
            640,
            "Klub".into(),
            "Leon".into(),
            vec!["ogólny".into()],
        );
        scene.voice = Some(voice::fixture());
        scene.social_result(View::Sync(State {
            conversations: vec![Conversation {
                id: "dm".into(),
                peer: User {
                    id: "maja".into(),
                    display_name: "Maja Nowak".into(),
                    ..Default::default()
                },
                unread: 0,
                encryption: Some(Encryption {
                    state: "off".into(),
                    requested_by_id: None,
                    enabled_at: None,
                    current_epoch_id: None,
                }),
                last_message: None,
                held: false,
            }],
            ..Default::default()
        }));
        scene.incoming_call(&Update::Roster(Roster {
            channel_id: "dm".into(),
            sequence: 1,
            participants: vec![Member {
                user_id: "maja".into(),
                display_name: "Maja Nowak".into(),
                muted: false,
                ..Default::default()
            }],
        }));
        let (card, answer, decline) = scene.banner().unwrap();
        // The web's banner: 420 px wide at most, centred, buttons on the right.
        assert_eq!((card.width, card.x), (420, 270));
        assert!(answer.x < decline.x && decline.x + 38 + 13 == card.x + 420);
        for e in [
            Event::Move(answer.x + 19, answer.y + 19),
            Event::Down,
            Event::Up,
        ] {
            scene.event(e, 0);
        }
        assert!(scene.take_action().is_none());
        assert_eq!(scene.voice.as_ref().unwrap().direct(), Some("dm"));
        assert!(scene.banner().is_none());
    }

    /// `dm`, whose peer rings, and `other`, which is open.
    fn ringing_over(ringing: Encryption, open: Encryption) -> ChatScene {
        let mut scene = crate::social::tests::chat();
        scene.voice = Some(voice::fixture());
        scene.open_social();
        scene.take_action();
        let mut list = crate::social::tests::state();
        list.conversations[0].encryption = Some(ringing);
        list.conversations.push(Conversation {
            id: "other".into(),
            peer: crate::social::tests::person("leon"),
            unread: 0,
            encryption: Some(open),
            last_message: None,
            held: false,
        });
        let page = crate::social::tests::page(false);
        scene.social_result(View::Conversation(list, "other".into(), page));
        scene.take_action();
        ring(&mut scene, 1, true);
        scene
    }
    fn set(state: &str) -> Encryption {
        Encryption {
            state: state.into(),
            requested_by_id: (state == "requested").then(|| "maja".into()),
            enabled_at: None,
            current_epoch_id: None,
        }
    }
    pub(super) fn ring(scene: &mut ChatScene, sequence: i64, there: bool) {
        scene.incoming_call(&Update::Roster(Roster {
            channel_id: "dm".into(),
            sequence,
            participants: there
                .then(|| Member {
                    user_id: "maja".into(),
                    display_name: "Maja Nowak".into(),
                    ..Default::default()
                })
                .into_iter()
                .collect(),
        }));
    }
    fn press(scene: &mut ChatScene, r: Rect) {
        for e in [Event::Move(r.x + 9, r.y + 9), Event::Down, Event::Up] {
            scene.event(e, 0);
        }
    }

    #[test]
    fn the_card_lies_over_an_open_conversation_until_it_is_answered() {
        for w in [360, 767, 960] {
            let mut scene = ringing_over(set("off"), set("off"));
            scene.resize(w, 640);
            scene.social.field.body = "szkic".into();
            // A send under way does not hide it either.
            scene.social.pending = true;
            let (_, answer, _) = scene.banner().expect("shown over the conversation");
            assert_eq!(answer.width, if w < 768 { 44 } else { 38 });
            let mut s = Surface::new(w, 640);
            scene.draw(&mut s);
            press(&mut scene, answer);
            assert_eq!(scene.voice.as_ref().unwrap().direct(), Some("dm"));
            assert!(scene.banner().is_none());
            assert_eq!(scene.social.field.body, "szkic");
        }
    }

    #[test]
    fn tab_reaches_the_card_over_a_conversation_and_over_the_lists() {
        for w in [360, 768, 1440] {
            for lists in [false, true] {
                let mut scene = ringing_over(set("off"), set("off"));
                scene.resize(w, 640);
                if lists {
                    scene.social.leave_conversation();
                }
                let (stops, _) = scene.dm_ring(&scene.social_buttons());
                let decline = Button::Run(Op::Decline("dm".into()));
                for b in [Button::Answer, decline] {
                    let times = stops.iter().filter(|s| **s == b).count();
                    assert_eq!(times, 1, "{w} {lists}");
                }
            }
        }
    }

    #[test]
    fn a_declined_call_stays_away_until_its_caller_hangs_up() {
        let mut scene = ringing_over(set("off"), set("off"));
        let (.., decline) = scene.banner().unwrap();
        press(&mut scene, decline);
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(Op::Decline("dm".into())))
        );
        assert!(scene.banner().is_none() && !scene.social.pending);
        // They are still in the room, muted now: it does not ring again.
        ring(&mut scene, 2, true);
        scene.social_result(View::Declined("dm".into()));
        assert!(scene.banner().is_none());
        ring(&mut scene, 3, false);
        ring(&mut scene, 4, true);
        assert!(scene.banner().is_some());
    }

    #[test]
    fn answering_an_encrypted_call_opens_and_unlocks_its_conversation() {
        // What is open is unlocked; the one that rings is not.
        let mut scene = ringing_over(set("on"), set("on"));
        scene.social_result(View::Unlocked("other".into(), {
            crate::social::tests::page(true)
        }));
        scene.take_action();
        let (_, answer, _) = scene.banner().unwrap();
        press(&mut scene, answer);
        assert!(scene.voice.as_ref().unwrap().current.is_none());
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(Op::Read("dm".into(), None)))
        );
        let list = std::mem::take(&mut scene.social.list);
        let page = crate::social::tests::page(false);
        scene.social_result(View::Conversation(list, "dm".into(), page));
        assert!(matches!(
            scene.take_action(),
            Some(Action::Social(Op::Unlock(..)))
        ));
        assert!(scene.banner().is_some());
        let unlocked = |scene: &mut ChatScene| {
            scene.social_result(View::Unlocked(
                "dm".into(),
                crate::social::tests::page(true),
            ));
        };
        // They hung up before the key was there: nobody is called back.
        ring(&mut scene, 2, false);
        unlocked(&mut scene);
        assert!(scene.voice.as_ref().unwrap().current.is_none());
        scene.take_action();
        // Still ringing, it is joined.
        ring(&mut scene, 3, true);
        scene.social.unlocked = false;
        let (_, answer, _) = scene.banner().unwrap();
        press(&mut scene, answer);
        scene.take_action();
        unlocked(&mut scene);
        let voice = scene.voice.as_ref().unwrap();
        assert!(voice.direct() == Some("dm") && voice.encrypted());
    }

    /// The answer opens another conversation, and one thing is on its way at
    /// a time: it waits for that instead of being lost.
    #[test]
    fn an_answer_pressed_while_something_is_on_its_way_follows_it() {
        let busy = || {
            let mut scene = ringing_over(set("on"), set("off"));
            scene.social.field.body = "szkic".into();
            (scene.social.keyless, scene.social.pending) = (false, true);
            let (_, answer, _) = scene.banner().unwrap();
            press(&mut scene, answer);
            assert!(scene.take_action().is_none());
            scene
        };
        let read = Some(Action::Social(Op::Read("dm".into(), None)));
        let mut scene = busy();
        scene.social_result(View::Error("x"));
        assert_eq!(scene.take_action(), read);
        let list = std::mem::take(&mut scene.social.list);
        let page = crate::social::tests::page(false);
        scene.social_result(View::Conversation(list, "dm".into(), page));
        assert!(matches!(
            scene.take_action(),
            Some(Action::Social(Op::Unlock(id, ..))) if id == "dm"
        ));
        scene.social_result(View::Unlocked(
            "dm".into(),
            crate::social::tests::page(true),
        ));
        assert_eq!(scene.voice.as_ref().unwrap().direct(), Some("dm"));

        // They hung up before that: their next call is not answered by it.
        let mut scene = busy();
        ring(&mut scene, 2, false);
        assert!(scene.take_action().is_none());
        ring(&mut scene, 3, true);
        scene.social_result(View::Error("x"));
        assert!(scene.take_action().is_none());
        assert_eq!(scene.social.field.body, "szkic");
    }

    /// The conversation opens under what lies over the page, as on the web.
    #[test]
    fn an_encrypted_call_is_answered_over_the_settings() {
        for direct in [false, true] {
            let mut scene = ringing_over(set("on"), set("off"));
            if !direct {
                assert!(scene.show_server_side());
            }
            scene.open_appearance();
            scene.take_action();
            let (_, answer, _) = scene.banner().unwrap();
            press(&mut scene, answer);
            let read = Some(Action::Social(Op::Read("dm".into(), None)));
            assert_eq!(scene.take_action(), read, "{direct}");
            assert!(scene.social.open && scene.appearance.open);
        }
    }

    #[test]
    fn a_call_shows_behind_a_card_that_asks_for_keys() {
        let mut scene = ringing_over(set("off"), set("on"));
        let bytes = |scene: &ChatScene| {
            let mut s = Surface::new(960, 640);
            scene.draw(&mut s);
            s.pixels().to_vec()
        };
        scene.social.security = Some(Security::Unlock);
        assert!(scene.banner().is_none() && scene.banner_controls().is_empty());
        let ringing = bytes(&scene);
        ring(&mut scene, 2, false);
        assert!(ringing != bytes(&scene));
        ring(&mut scene, 3, true);
        scene.social.security = None;
        assert!(scene.banner().is_some());
    }

    #[test]
    fn a_call_in_the_clear_is_answered_while_encryption_is_only_asked_for() {
        let mut scene = ringing_over(set("requested"), set("off"));
        assert!(scene.ring_words(scene.ringing_conversation().unwrap()) == web!("dm.callingYou"));
        let (_, answer, _) = scene.banner().unwrap();
        press(&mut scene, answer);
        let voice = scene.voice.as_ref().unwrap();
        assert!(voice.direct() == Some("dm") && !voice.encrypted());
    }

    #[test]
    fn a_call_that_cannot_be_answered_says_why_in_the_card() {
        let mut scene = ringing_over(set("requested"), set("off"));
        // Encrypted before, and not agreed to go on without it.
        scene.social.list.conversations[0].held = true;
        let (card, answer, decline) = scene.banner().unwrap();
        assert!(card.height > 68, "the reason wraps");
        assert!(scene.ring_words(scene.ringing_conversation().unwrap()) == room::unsettled());
        press(&mut scene, answer);
        assert!(scene.take_action().is_none());
        assert!(scene.voice.as_ref().unwrap().current.is_none());
        let answers: Vec<_> = scene.banner_controls().into_iter().map(|b| b.0).collect();
        assert!(answers.len() == 1 && !answers.contains(&Button::Answer));
        press(&mut scene, decline);
        assert!(scene.banner().is_none());
    }

    #[test]
    fn the_keyboard_and_a_screen_reader_reach_the_card() {
        let mut scene = ringing_over(set("off"), set("off"));
        let tree = Snapshot::new(1., None, Some(&scene));
        let named = |name: &str| tree.items.iter().any(|i| i.node.label() == Some(name));
        assert!(named("Połączenie od Maja Nowak"));
        assert!(named(web!("dm.answer")) && named(web!("dm.decline")));
        scene.event(Event::Tab { reverse: false }, 0);
        assert!(scene.social.home.focus == Some(Button::Answer));
        scene.event(Event::Key(Key::Enter), 0);
        assert_eq!(scene.voice.as_ref().unwrap().direct(), Some("dm"));
    }
}
