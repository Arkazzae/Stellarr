//! The question before something that is not easily undone, as
//! `ConfirmDialog` on web: what is asked, what it costs, who it is about and
//! two answers. A sheet at the bottom edge on a phone. In a low window the
//! question scrolls and the answers stay.
use super::*;
use crate::controls::{Look, Place};
use stellarr_client::social::User;
use stellarr_ui::text::{Face, centred_in};

fn title_face() -> Face {
    Face::new(20, 700)
}

pub(super) struct Question<'a> {
    pub title: &'static str,
    pub detail: &'static str,
    pub subject: Option<&'a User>,
    /// The answer that does it, and whether that destroys something.
    pub agree: (Button, &'static str),
    pub danger: bool,
    pub cancel: Button,
}

struct Layout {
    card: Rect,
    /// The part over the answers, and what it holds.
    body: Rect,
    height: i32,
    title: Vec<String>,
    detail: Vec<String>,
    cancel: Rect,
    agree: Rect,
}

impl ChatScene {
    fn question_layout(&self, q: &Question) -> Layout {
        let (w, h) = (self.geometry.w as i32, self.geometry.h as i32);
        let phone = self.phone();
        // The border, the side padding and the space over and under.
        let (side, over, under) = if phone { (19, 21, 17) } else { (25, 25, 25) };
        let width = if phone {
            (w - 24).min(520)
        } else {
            (w - 48).min(440)
        };
        let inner = (width - 2 * side).max(40);
        let lines = |face: Face, t: &str| -> Vec<String> {
            face.wrap(t, inner as u32).map(str::to_owned).collect()
        };
        let title = lines(title_face(), q.title);
        let detail = lines(Face::regular(14), q.detail);
        let mut height = 25 * title.len() as i32 + 6 + 21 * detail.len() as i32;
        if q.subject.is_some() {
            height += 16 + 59;
        }
        // `.foot`: equal halves, or stacked with the harmless one below.
        let stacked = w <= 560;
        let foot = 24 + if stacked { 2 * 46 + 8 } else { 40 };
        let most = if phone { h - 28 } else { h - 48 };
        let shown = height.min((most - over - foot - under).max(0));
        let ch = over + shown + foot + under;
        let x = (w - width) / 2;
        let y = if phone { h - 12 - ch } else { (h - ch) / 2 };
        let left = x + side;
        let top = y + over + shown + 24;
        let (cancel, agree) = if stacked {
            (
                Rect::new(left, top + 54, inner as u32, 46),
                Rect::new(left, top, inner as u32, 46),
            )
        } else {
            let half = (inner - 10) / 2;
            (
                Rect::new(left, top, half as u32, 40),
                Rect::new(left + inner - half, top, half as u32, 40),
            )
        };
        Layout {
            card: Rect::new(x, y, width as u32, ch as u32),
            body: Rect::new(left, y + over, inner as u32, shown as u32),
            height,
            title,
            detail,
            cancel,
            agree,
        }
    }
    pub(super) fn question_controls(
        &self,
        q: &Question,
        out: &mut Vec<(Button, Rect, &'static str)>,
    ) {
        let l = self.question_layout(q);
        out.push((q.cancel.clone(), l.cancel, web!("common.cancel")));
        out.push((q.agree.0.clone(), l.agree, q.agree.1));
        out.push((Button::Card, l.card, ""));
    }
    /// The wheel turns the open question if it is too long for its card.
    pub(super) fn question_wheel(&mut self, delta: i64) {
        let Some(q) = self.ask_question() else { return };
        let l = self.question_layout(&q);
        let limit = (l.height - l.body.height as i32).max(0);
        let at = self.social.slide(q.title, limit) + delta.clamp(-640, 640) as i32;
        self.social.slid = (q.title.into(), at.clamp(0, limit));
    }
    /// The card itself; what it lies over is the caller's to dim.
    pub(super) fn draw_question(&self, s: &mut Surface, q: &Question) {
        let l = self.question_layout(q);
        let tones = &self.appearance.tones;
        let radius = if self.phone() { 18 } else { 16 };
        self.modal_shadow(s, l.card, radius);
        s.rounded(l.card, radius, ROOM);
        s.border(l.card, radius, 1, tones.line_subtle);
        let limit = l.height - l.body.height as i32;
        let at = self.social.slide(q.title, limit);
        let (x, w) = (l.body.x, l.body.width);
        s.with_clip(l.body, |s| {
            let mut y = l.body.y - at;
            for line in &l.title {
                title_face().draw(s, x, y + centred_in(20, 2500, 25), line, INK);
                y += 25;
            }
            y += 6;
            for line in &l.detail {
                draw(s, x, y + centred_in(14, 2100, 21), line, 14, BODY);
                y += 21;
            }
            let Some(u) = q.subject else { return };
            let row = Rect::new(x, y + 16, w, 59);
            s.rounded(row, 10, FIELD);
            s.border(row, 10, 1, tones.line_subtle);
            view::avatar(self, s, x + 13, row.y + 11, 36, &u.id, None);
            let (left, end) = (x + 13 + 36 + 12, x + w as i32 - 13);
            let room = (end - left).max(0) as u32;
            let face = Face::new(14, 600);
            let name = crate::shell::ellipsize_face(&u.display_name, face, room);
            let y = row.y + 11 + centred_in(14, 1750, 18);
            view::label_face(s, left, y, end, &name, face, INK);
            let handle = format!("@{}", u.username);
            let handle = crate::shell::ellipsize(&handle, 13, room);
            let y = row.y + 11 + 19 + centred_in(13, 1755, 18);
            label(s, left, y, end, &handle, 13, DIM);
        });
        if limit > 0 {
            let reach = Rect::new(x, l.body.y, w + 8, l.body.height);
            person::draw_thumb(s, reach, at, limit);
        }
        let kit = self.kit(Place::Dialog, ROOM);
        let agree = if q.danger {
            Look::Destroy
        } else {
            Look::Primary
        };
        for (b, r, text, look) in [
            (&q.cancel, l.cancel, web!("common.cancel"), Look::Plain),
            (&q.agree.0, l.agree, q.agree.1, agree),
        ] {
            kit.button(s, r, &controls::Button::new(look, text), self.held(b));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::social::tests::{chat, friends};

    fn asked(w: u32, h: u32) -> ChatScene {
        let mut scene = chat();
        scene.resize(w, h);
        scene.open_social();
        scene.take_action();
        scene.social_result(View::List(friends()));
        scene.friends_nav(&Button::Ask(Op::Block("maja".into())));
        scene
    }
    fn answers(scene: &ChatScene) -> (Rect, Rect) {
        let list = scene.social_buttons();
        let of = |b: Button| list.iter().find(|(c, ..)| *c == b).unwrap().1;
        (of(Button::Dismiss), of(Button::Agree))
    }

    #[test]
    fn the_answers_share_the_card_and_stack_on_a_phone() {
        let (cancel, agree) = answers(&asked(1280, 800));
        assert_eq!((cancel.width, cancel.height), (agree.width, agree.height));
        assert!(cancel.y == agree.y && cancel.x < agree.x && cancel.width == 190);
        let (cancel, agree) = answers(&asked(767, 720));
        assert!(
            cancel.y == agree.y && cancel.y > 600,
            "a sheet at the bottom"
        );
        let (cancel, agree) = answers(&asked(360, 720));
        assert!(cancel.y > agree.y && cancel.width == agree.width && agree.width == 298);
        assert_eq!(cancel.y + cancel.height as i32 + 17 + 12, 720);
    }

    #[test]
    fn the_drawer_stays_behind_the_question_asked_from_it() {
        let shown = |profile: Option<&str>| {
            let mut scene = asked(900, 700);
            scene.social.home.profile = profile.map(Into::into);
            assert_eq!(scene.floating(), profile.is_some());
            let mut s = Surface::new(900, 700);
            scene.draw(&mut s);
            // In the drawer's top corner, beside its header's words.
            let at = 4 * (900 * 3 + 900 - panel::COLUMN as usize + 3);
            s.pixels()[at..at + 3].to_vec()
        };
        assert_ne!(shown(Some("maja")), shown(None));
    }

    #[test]
    fn tab_stays_between_the_answers() {
        for (w, h) in [(1280, 800), (360, 720)] {
            let scene = asked(w, h);
            let (stops, _) = scene.dm_ring(&scene.social_buttons());
            assert!(stops == [Button::Dismiss, Button::Agree], "{w}×{h}");
        }
    }

    #[test]
    fn a_low_window_scrolls_the_question_and_keeps_the_answers() {
        for (w, h) in [(360, 300), (767, 230), (1280, 230)] {
            let mut scene = asked(w, h);
            let whole = Rect::new(0, 0, w, h);
            let (cancel, agree) = answers(&scene);
            for r in [cancel, agree] {
                assert_eq!(r.intersection(whole), Some(r), "{w}×{h}");
            }
            assert_eq!(scene.social.slid.1, 0);
            scene.event(Event::Scroll(40), 0);
            assert!(scene.social.slid.1 > 0, "{w}×{h}");
            let mut s = Surface::new(w, h);
            scene.draw(&mut s);
        }
    }
}
