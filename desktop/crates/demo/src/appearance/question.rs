//! The question before something takes the place of the person's own
//! palette, as `PaletteBoard.tsx` and `ThemeFileRow.tsx` ask it: there is one
//! such palette, so a copy of a ready one and a theme from a file both
//! replace it. Cancel comes first and has the focus; Escape and a press
//! beside the card answer the same. Nothing changes until "Replace".
use super::*;
use crate::accessibility::{Snapshot, Target as Access, public_text};
use accesskit::{Node, Role};
use stellarr_client::chat_ops::appearance::Imported;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, centred, centred_in};

/// What would take the palette's place.
pub(super) enum Replacement {
    /// A copy of this ready palette, to change its colours.
    Copy(usize),
    /// The theme of a file that was read and holds.
    File(Box<Imported>),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Spot {
    Cancel,
    Replace,
    Card,
    Beside,
}
pub(super) struct Question {
    with: Replacement,
    /// The palette that would be lost.
    name: String,
    /// Whether the keyboard is on "Replace" and not on "Cancel".
    replace: bool,
    /// The pointer, kept from the pane under the card while it is open.
    pointer: Option<(i32, i32)>,
    down: Option<Spot>,
}
impl Question {
    fn detail(&self) -> &'static str {
        match self.with {
            Replacement::Copy(_) => web!("theme.custom.replaceDetail"),
            Replacement::File(_) => web!("theme.file.replaceDetail"),
        }
    }
}
/// The card's boxes, and where its lines stand in `body`.
struct Card {
    frame: Rect,
    radius: u32,
    body: Rect,
    title: Vec<(i32, &'static str)>,
    detail: Vec<(i32, &'static str)>,
    subject: Rect,
    cancel: Rect,
    replace: Rect,
}
impl Card {
    fn spot(&self, (x, y): (i32, i32)) -> Spot {
        if self.cancel.contains(x, y) {
            Spot::Cancel
        } else if self.replace.contains(x, y) {
            Spot::Replace
        } else if self.frame.contains(x, y) {
            Spot::Card
        } else {
            Spot::Beside
        }
    }
}
fn title_face() -> Face {
    Face::new(20, 700)
}

impl ChatScene {
    /// Asks before `with` takes the place of the person's own palette, or
    /// does it at once where there is none to lose.
    pub(super) fn ask_to_replace(&mut self, with: Replacement) {
        let Some(mine) = self.appearance.current.custom.clone() else {
            return self.replace_palette(with);
        };
        let name = if mine.name.is_empty() {
            web!("theme.custom.untitled").to_owned()
        } else {
            mine.name.clone()
        };
        let pointer = self.pointer.take();
        self.appearance.pressed = None;
        self.appearance.board.question = Some(Question {
            with,
            name,
            replace: false,
            pointer,
            down: None,
        });
    }
    fn replace_palette(&mut self, with: Replacement) {
        match with {
            Replacement::Copy(preset) => self.copy_palette(preset),
            Replacement::File(theme) => self.take_theme(*theme),
        }
    }
    fn answer_question(&mut self, replace: bool) {
        let Some(q) = self.appearance.board.question.take() else {
            return;
        };
        self.pointer = q.pointer;
        if replace {
            self.replace_palette(q.with)
        }
    }
    fn question_card(&self, q: &Question) -> Card {
        let (width, height) = (self.geometry.w, self.geometry.h);
        // On a phone the card lies at the window's foot, and under 561 px
        // the answers are stacked, the harmless one nearest the thumb.
        let narrow = width < 768;
        let stacked = width <= 560;
        let (side, above, below) = if narrow { (12, 16, 12) } else { (24, 24, 24) };
        let (pad, top, end) = if narrow { (18, 20, 16) } else { (24, 24, 24) };
        let w = width
            .saturating_sub(2 * side)
            .min(if narrow { 520 } else { 440 });
        let inner = w.saturating_sub(2 * (pad + 1)).max(1);
        let mut y = 0;
        let mut lines = |face: Face, text: &'static str, line: i32| -> Vec<_> {
            face.wrap(text, inner)
                .map(|row| {
                    y += line;
                    (y - line, row)
                })
                .collect()
        };
        let title = lines(title_face(), web!("theme.custom.replaceTitle"), 25);
        let mut detail = lines(Face::new(14, 400), q.detail(), 21);
        for (y, _) in &mut detail {
            *y += 6;
        }
        let subject = y + 6 + 16;
        let whole = (subject + 58) as u32;
        let foot = if stacked { 2 * 46 + 8 } else { 40 };
        let rest = 1 + top + 24 + foot + end + 1;
        // The answers stay in reach: a short window cuts the text instead.
        let body = whole.min(height.saturating_sub(above + below + rest));
        let h = body + rest;
        let x = ((width - w) / 2) as i32;
        let y = if narrow {
            height.saturating_sub(below + h) as i32
        } else {
            (height.saturating_sub(h) / 2) as i32
        };
        let left = x + (pad + 1) as i32;
        let body = Rect::new(left, y + (1 + top) as i32, inner, body);
        let foot = body.y + body.height as i32 + 24;
        let half = inner.saturating_sub(10) / 2;
        let (cancel, replace) = if stacked {
            (
                Rect::new(left, foot + 54, inner, 46),
                Rect::new(left, foot, inner, 46),
            )
        } else {
            (
                Rect::new(left, foot, half, 40),
                Rect::new(left + (inner - half) as i32, foot, half, 40),
            )
        };
        Card {
            frame: Rect::new(x, y, w, h),
            radius: if narrow { 18 } else { 16 },
            body,
            title,
            detail,
            subject: Rect::new(left, body.y + subject, inner, 58),
            cancel,
            replace,
        }
    }
    /// While the card is open it takes every input of the sheet.
    pub(super) fn question_event(&mut self, e: &Event) -> bool {
        let Some(q) = &self.appearance.board.question else {
            return false;
        };
        let card = self.question_card(q);
        let mut answer = None;
        let Some(q) = &mut self.appearance.board.question else {
            return false;
        };
        let spot = q.pointer.map(|at| card.spot(at));
        match e {
            Event::Move(x, y) => q.pointer = Some((*x, *y)),
            Event::Leave | Event::Blur => {
                q.pointer = None;
                q.down = None;
            }
            Event::Down => {
                q.down = spot;
                match spot {
                    Some(Spot::Cancel) => q.replace = false,
                    Some(Spot::Replace) => q.replace = true,
                    _ => {}
                }
            }
            // A press has to end where it began, beside the card too.
            Event::Up => match q.down.take().filter(|s| Some(*s) == spot) {
                Some(Spot::Cancel | Spot::Beside) => answer = Some(false),
                Some(Spot::Replace) => answer = Some(true),
                _ => {}
            },
            Event::Tab { .. } => q.replace = !q.replace,
            Event::Key(Key::Enter) => answer = Some(q.replace),
            Event::Text(text) if text == " " => answer = Some(q.replace),
            Event::Key(Key::Escape) => answer = Some(false),
            _ => {}
        }
        if let Some(replace) = answer {
            self.answer_question(replace)
        }
        true
    }
    pub(super) fn paint_palette_question(&self, s: &mut Surface) {
        let Some(q) = &self.appearance.board.question else {
            return;
        };
        let tones = &self.appearance.tones;
        let light = self.appearance.light();
        let Color { r, g, b, .. } = tones.scrim;
        let cast = |dark, pale| Color::rgba(r, g, b, if light { pale } else { dark });
        let card = self.question_card(q);
        // `--scrim-strong` and `--elev-modal`.
        s.fill(
            Rect::new(0, 0, self.geometry.w, self.geometry.h),
            cast(140, 97),
        );
        s.shadow(card.frame, card.radius, 34, 90, cast(158, 61));
        s.rounded(card.frame, card.radius, ROOM);
        s.border(card.frame, card.radius, 1, tones.line_subtle);
        s.with_clip(card.body, |s| {
            let Rect { x, y, .. } = card.body;
            for (dy, line) in &card.title {
                let at = y + dy + centred_in(20, 2500, 25);
                title_face().draw(s, x, at, line, INK);
            }
            for (dy, line) in &card.detail {
                draw(s, x, y + dy + centred_in(14, 2100, 21), line, 14, BODY);
            }
            let r = card.subject;
            s.rounded(r, 10, FIELD);
            s.border(r, 10, 1, tones.line_subtle);
            s.rounded(Rect::new(r.x + 13, r.y + 11, 36, 36), 10, OVER);
            icon(s, "palette", r.x + 22, r.y + 20, 18, BODY);
            view::label_face(
                s,
                r.x + 61,
                r.y + centred(14, r.height),
                r.x + r.width as i32 - 13,
                &q.name,
                Face::new(14, 600),
                INK,
            );
        });
        let spot = q.pointer.map(|at| card.spot(at));
        for (r, is, label) in [
            (card.cancel, Spot::Cancel, web!("common.cancel")),
            (
                card.replace,
                Spot::Replace,
                web!("theme.custom.replaceConfirm"),
            ),
        ] {
            let hot = spot == Some(is);
            let (face, ink) = if is == Spot::Cancel {
                (self.tint(if hot { 33 } else { 20 }), INK)
            } else {
                (if hot { tones.accent_hover } else { BRAND }, ON_BRAND)
            };
            s.rounded(r, 8, face);
            if q.replace == (is == Spot::Replace) {
                self.rail_ring(s, r, 8, 0, false);
            }
            let words = Face::new(14, 550);
            let x = r.x + r.width.saturating_sub(words.width(label)) as i32 / 2;
            words.draw(s, x, r.y + centred(14, r.height), label, ink);
        }
    }
    /// The card alone, for a reader: nothing under it can be reached.
    pub(super) fn accessible_question(&self, tree: &mut Snapshot) -> bool {
        let Some(q) = &self.appearance.board.question else {
            return false;
        };
        let card = self.question_card(q);
        let mut node = Node::new(Role::AlertDialog);
        node.set_modal();
        node.set_label(web!("theme.custom.replaceTitle"));
        node.set_description(if public_text(&q.name) {
            format!("{} {}", q.detail(), q.name)
        } else {
            q.detail().to_owned()
        });
        tree.plain(Access::Settings, card.frame, node);
        for (k, (r, label)) in [
            (card.cancel, web!("common.cancel")),
            (card.replace, web!("theme.custom.replaceConfirm")),
        ]
        .into_iter()
        .enumerate()
        {
            tree.control(
                Access::Setting(k),
                r,
                Role::Button,
                label,
                q.replace == (k == 1),
            );
        }
        true
    }
    /// Moves the card's focus to its `k`-th answer; None without a card.
    pub(super) fn question_focus(&mut self, k: usize) -> Option<bool> {
        let q = self.appearance.board.question.as_mut()?;
        if k < 2 {
            q.replace = k == 1;
        }
        Some(k < 2)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{open, scene};
    use super::*;

    /// The pane over a ready palette, beside one of the person's own.
    fn with_own(w: u32, h: u32) -> (ChatScene, Theme) {
        let mut mine = Custom::fork(3);
        mine.rename("Laguna");
        let theme = Theme {
            preset: 4,
            custom: Some(mine.into()),
            ..Default::default()
        };
        let mut c = scene(w, h);
        c.receive_theme(Some(theme.clone()));
        (c, theme)
    }
    fn asked(c: &ChatScene) -> Option<Card> {
        let q = c.appearance.board.question.as_ref()?;
        Some(c.question_card(q))
    }
    fn click(c: &mut ChatScene, (x, y): (i32, i32)) {
        for e in [Event::Move(x, y), Event::Down, Event::Up] {
            c.event(e, 0);
        }
    }
    fn middle(r: Rect) -> (i32, i32) {
        (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2)
    }
    /// The theme in use, with or without a wallpaper, as a file.
    struct File(std::path::PathBuf);
    impl File {
        fn new(theme: &Theme, wallpaper: bool) -> Self {
            let path = std::env::temp_dir().join(format!(
                "{}.stellarr-theme.json",
                stellarr_client::new_message_id()
            ));
            theme.export(&path).unwrap();
            if wallpaper {
                const DOT: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
                let text = std::fs::read_to_string(&path).unwrap();
                let open = text.trim_end().strip_suffix('}').unwrap();
                let image = format!(
                    r#"{open},"wallpaper":{{"image":"data:image/png;base64,{DOT}","shade":35,"blur":4}}}}"#
                );
                std::fs::write(&path, image).unwrap();
            }
            Self(path)
        }
        fn load(&self, c: &mut ChatScene) {
            let (tx, rx) = std::sync::mpsc::channel();
            c.theme_file(self.0.clone(), false, move || tx.send(()).unwrap());
            rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
            assert!(c.receive_theme_file());
        }
    }
    impl Drop for File {
        fn drop(&mut self) {
            std::fs::remove_file(&self.0).unwrap();
        }
    }

    #[test]
    fn every_way_of_saying_no_keeps_the_own_palette_and_the_sheet() {
        for (w, h) in [(1280, 800), (680, 680), (320, 320)] {
            for way in 0..4 {
                let (mut c, theme) = with_own(w, h);
                c.activate_setting(Target::Edit);
                let card = asked(&c).unwrap();
                let window = Rect::new(0, 0, w, h);
                for r in [card.frame, card.cancel, card.replace] {
                    assert_eq!(r.intersection(window), Some(r), "{w}");
                }
                match way {
                    0 => _ = c.event(Event::Key(Key::Escape), 0),
                    // The keyboard starts on Cancel.
                    1 => _ = c.event(Event::Key(Key::Enter), 0),
                    2 => click(&mut c, middle(card.cancel)),
                    _ => click(&mut c, (1, 1)),
                }
                assert!(asked(&c).is_none(), "{w} {way}");
                assert!(c.appearance.open && !c.appearance.board.open);
                assert_eq!(c.appearance.current, theme);
                assert!(c.take_action().is_none());
            }
        }
    }
    #[test]
    fn replacing_copies_the_ready_palette_and_opens_it() {
        for keys in [true, false] {
            let (mut c, _) = with_own(1280, 800);
            c.activate_setting(Target::Edit);
            if keys {
                c.event(Event::Tab { reverse: false }, 0);
                c.event(Event::Key(Key::Enter), 0);
            } else {
                let replace = asked(&c).unwrap().replace;
                click(&mut c, middle(replace));
            }
            let a = &c.appearance;
            assert!(a.board.open && a.board.question.is_none());
            assert_eq!(a.current.selected(), Some(&Custom::fork(4)));
        }
        // Without a palette to lose there is nothing to ask.
        let mut c = scene(1280, 800);
        c.activate_setting(Target::Edit);
        assert!(asked(&c).is_none() && c.appearance.current.own);
    }
    #[test]
    fn a_file_replaces_the_own_palette_only_when_told_to() {
        let file = File::new(
            &Theme {
                preset: 2,
                ..Default::default()
            },
            true,
        );
        let (mut c, theme) = with_own(1280, 800);
        file.load(&mut c);
        c.event(Event::Key(Key::Escape), 0);
        assert_eq!(c.appearance.current, theme);
        assert!(c.appearance.open && !c.appearance.board.open);
        assert!(c.appearance.board.preview.is_none());

        file.load(&mut c);
        let replace = asked(&c).unwrap().replace;
        click(&mut c, middle(replace));
        assert_eq!(c.appearance.current.selected().unwrap().name, "Evergreen");
        assert_eq!(c.appearance.current.wallpaper.shade, 35);
        assert!(c.appearance.board.preview.is_some());
    }
    #[test]
    fn a_file_that_does_not_hold_is_refused_without_a_question() {
        let file = File::new(&Theme::default(), false);
        std::fs::write(&file.0, "{}").unwrap();
        let (mut c, theme) = with_own(1280, 800);
        file.load(&mut c);
        assert!(asked(&c).is_none() && c.appearance.error.is_some());
        assert_eq!(c.appearance.current, theme);
    }
    #[test]
    fn a_question_left_open_is_gone_when_the_sheet_opens_again() {
        let (mut c, theme) = with_own(1280, 800);
        c.activate_setting(Target::Edit);
        c.close_settings();
        open(&mut c, Some(Page::Appearance));
        assert!(asked(&c).is_none());
        assert_eq!(c.appearance.current, theme);
    }
    #[test]
    fn a_reader_gets_the_card_alone_and_can_answer_it() {
        let (mut c, _) = with_own(1280, 800);
        c.activate_setting(Target::Edit);
        let tree = Snapshot::new(1., None, Some(&c));
        assert_eq!(tree.items.len(), 3);
        let card = &tree.items[0].node;
        assert_eq!(card.role(), Role::AlertDialog);
        assert!(card.description().unwrap().contains("Laguna"));
        assert!(tree.items[1].focused);
        assert!(tree.items[2].focus(None, Some(&mut c)));
        c.event(Event::Key(Key::Enter), 0);
        assert!(c.appearance.current.own && c.appearance.board.open);
    }
}
