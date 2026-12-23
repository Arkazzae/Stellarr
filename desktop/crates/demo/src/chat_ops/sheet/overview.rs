//! The server's overview: the server as somebody with its link meets it,
//! then what it is called and shows, whether it is public and whose it is.
use super::frame::{Frame, Paint};
use super::panes::{Block, Control, Tone, button};
use super::piece::{Drawn, Piece, Said};
use super::*;
use crate::appearance::rows::{SENTENCE, Words, px, snap};
use crate::controls::{self, Look, Place, State};
use crate::view::initials;
use stellarr_client::chat_ops::agenda::clock;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{Calm, FAST, Pose};
use stellarr_ui::text::{Face, LineBox};

/// `.ss-meet-k`, the name, how many people there are, and the description.
const KEY: Words = Words::new(12, 600, 160, DIM);
const NAME: Words = Words::new(18, 650, 120, INK);
const PEOPLE: Words = Words::new(13, 400, 160, DIM);
const ABOUT: Words = Words::new(13, 400, 150, BODY);
/// `.ss-meet-txt > b`, and a chip under its sentence.
const TITLE: Words = Words::new(15, 600, 160, INK);
const CHIP: Words = Words::new(12, 550, 160, BODY);
/// `--veil` and `--on-veil`.
const VEIL: Color = Color::rgba(9, 9, 11, 191);
const ON_VEIL: Color = rgb(244, 244, 245);
/// The card, and what is between it and the words beside it.
const CARD_WIDE: u32 = 380;
const APART: u32 = 28;
/// The least room the words can be read in beside the card. The web lets
/// them shrink to a word a line in windows a little wider than a phone.
const LEAST: u32 = 160;

/// `.ss-meet`: the card of an invitation, beside what it says. It follows the
/// form before that is saved.
pub(super) struct Meet {
    name: String,
    icon: Option<String>,
    /// Empty without a description.
    about: String,
    people: String,
    /// What is told of the server, and whether it stands out.
    chips: Vec<(String, bool)>,
    /// [`Frame::rest`] where it is placed.
    rest: i32,
    /// The card stands over the words, as wide as they are: the web's way
    /// under 768 px.
    stacked: bool,
}
/// Where it all stands, down from the top in 64ths of a pixel.
struct Met {
    card: (i32, i32),
    inner: u32,
    identity: i32,
    about: i32,
    join: i32,
    copy: Rect,
    copy_top: i32,
    detail: i32,
    /// Each from its left end to its right, and how far down.
    chips: Vec<(i32, i32, i32)>,
    tall: i32,
}
impl Meet {
    fn new(c: &Context, form: &Form) -> Self {
        let server = &c.menu.server;
        let name = match form.value(0) {
            "" => server.name.clone(),
            typed => typed.to_owned(),
        };
        let people = roles::people(c.members.len());
        let rooms = channels::rooms(c.menu.channels.len());
        let open = if server.is_public {
            web!("srv.public")
        } else {
            web!("srv.inviteOnly")
        };
        let mut chips = vec![
            (people.clone(), false),
            (rooms, false),
            (open.to_owned(), server.is_public),
        ];
        let made = clock::short_date(&server.created_at);
        if !made.is_empty() {
            let since = language::filled(web_form!("srv.since"), &[("date", &made)]);
            chips.push((since, false));
        }
        Self {
            name,
            icon: server.icon_url.clone(),
            about: form.value(1).to_owned(),
            people,
            chips,
            rest: 0,
            stacked: false,
        }
    }
    fn about(&self) -> &str {
        match self.about.as_str() {
            "" => web!("srv.noDescription"),
            about => about,
        }
    }
    fn lay(&self, w: u32) -> Met {
        let beside = !self.stacked && w >= CARD_WIDE + APART + LEAST;
        let wide = if beside { CARD_WIDE } else { w };
        let inner = wide.saturating_sub(42);
        // The card: 20 px in from its line all round, 12 px between its parts.
        let named = NAME.tall(&self.name, inner.saturating_sub(60)) + px(2) + PEOPLE.line();
        let identity = px(21) + KEY.line() + px(12);
        let about = identity + named.max(px(48)) + px(12);
        let join = about + ABOUT.tall(self.about(), inner) + px(12);
        let card = join + px(38 + 21);
        // The words beside it, or under it.
        let (x, room) = if beside {
            ((CARD_WIDE + APART) as i32, w - CARD_WIDE - APART)
        } else {
            (0, w)
        };
        let detail = TITLE.tall(web!("srv.invitePreview.title"), room) + px(6);
        let sentence = SENTENCE.tall(web!("srv.invitePreview.detail"), room);
        let mut at = (0, detail + sentence + px(6 + 8));
        let row = CHIP.line() + px(6);
        let mut chips = vec![];
        for (chip, _) in &self.chips {
            let chip = CHIP.face().run_advance(chip) as i32 + px(20);
            let chip = chip.min(px(room as i32));
            if at.0 > 0 && at.0 + chip > px(room as i32) {
                at = (0, at.1 + row + px(6));
            }
            chips.push((at.0, at.0 + chip, at.1));
            at.0 += chip + px(6);
        }
        let copy = at.1 + row;
        let (card_top, copy_top, tall) = if beside {
            let tall = card.max(copy);
            ((tall - card) / 2, (tall - copy) / 2, tall)
        } else {
            (0, card + px(16), card + px(16) + copy)
        };
        Met {
            card: (card_top, card),
            inner,
            identity,
            about,
            join,
            copy: Rect::new(x, 0, room, 0),
            copy_top,
            detail,
            chips,
            tall,
        }
    }
}
impl Piece for Meet {
    fn place(mut self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        (self.rest, self.stacked) = (f.rest, f.full);
        let end = self.rest + self.lay(at.width).tall;
        let r = Rect::new(at.x, at.y, at.width, snap(end) as u32);
        f.paint.push(Paint::Own(r, self));
        let end = end + px(24);
        f.spare = end - px(snap(end)) - f.rest;
        snap(end) as u32
    }
    #[cfg(test)]
    fn words(&self) -> String {
        let chips: Vec<_> = self.chips.iter().map(|c| c.0.as_str()).collect();
        format!("{} | {} | {}", self.name, self.about(), chips.join(" | "))
    }
}
impl Drawn for Meet {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, _: State) {
        let met = self.lay(r.width);
        let tones = &c.appearance.tones;
        let top = px(r.y) + self.rest + met.card.0;
        let end = snap(top + met.card.1);
        let card = Rect::new(r.x, snap(top), met.inner + 42, (end - snap(top)) as u32);
        s.rounded(card, 14, CARD);
        s.border(card, 14, 1, tones.line_subtle);
        let x = r.x + 21;
        let label = web!("srv.invitePreview.label");
        KEY.face().draw(s, x, KEY.at(top + px(21)), label, DIM);
        // The tile, and the name over the people in the middle of it.
        let y = top + met.identity;
        let tall = NAME.tall(&self.name, met.inner - 60) + px(2) + PEOPLE.line();
        let row = tall.max(px(48));
        let tile = Rect::new(x, snap(y + (row - px(48)) / 2), 48, 48);
        let icon = self.icon.as_deref();
        if !icon.is_some_and(|path| c.paint_square(s, path, tile, 15)) {
            s.rounded(tile, 15, tones.accent_soft);
            letters(s, tile, &self.name, Face::new(16, 700).tracking(10), INK);
        }
        let mut y = y + (row - tall) / 2;
        for (at, line) in NAME.lines(&self.name, y, met.inner - 60) {
            NAME.face().draw(s, x + 60, at, line, INK);
        }
        y += NAME.tall(&self.name, met.inner - 60) + px(2);
        let people = PEOPLE.at(y);
        PEOPLE.face().draw(s, x + 60, people, &self.people, DIM);
        let ink = if self.about.is_empty() { DIM } else { BODY };
        for (at, line) in ABOUT.lines(self.about(), top + met.about, met.inner) {
            ABOUT.face().draw(s, x, at, line, ink);
        }
        // It joins nothing here, and is a picture of the one that does.
        let from = top + met.join;
        let join = Rect::new(x, snap(from), met.inner, 38);
        let deed = controls::Button {
            rest: from - px(join.y),
            ..controls::Button::new(Look::Primary, web!("shell.joinServer"))
        };
        let at = State {
            hot: c.sheet_points_at(join),
            ..State::default()
        };
        c.kit(Place::Sheet, CARD).button(s, join, &deed, at);

        let (x, w) = (r.x + met.copy.x, met.copy.width);
        let top = px(r.y) + self.rest + met.copy_top;
        for (at, line) in TITLE.lines(web!("srv.invitePreview.title"), top, w) {
            TITLE.face().draw(s, x, at, line, INK);
        }
        let detail = web!("srv.invitePreview.detail");
        for (at, line) in SENTENCE.lines(detail, top + met.detail, w) {
            SENTENCE.face().draw(s, x, at, line, DIM);
        }
        for ((chip, on), (left, right, down)) in self.chips.iter().zip(&met.chips) {
            let (from, to) = (snap(top + down), snap(top + down + CHIP.line() + px(6)));
            let (left, right) = (snap(*left), snap(*right));
            let r = Rect::new(x + left, from, (right - left) as u32, (to - from) as u32);
            let (ground, ink) = if *on {
                (tones.accent_soft, LILAC)
            } else {
                (OVER, BODY)
            };
            s.rounded(r, r.height / 2, ground);
            let face = CHIP.face();
            let chip = crate::shell::ellipsize_face(chip, face, r.width.saturating_sub(19));
            face.draw(s, r.x + 10, CHIP.at(top + down + px(3)), &chip, ink);
        }
    }
    /// The card is a picture of what the words beside it say.
    fn said(&self) -> Said {
        let chips: Vec<_> = self.chips.iter().map(|c| c.0.as_str()).collect();
        let detail = web!("srv.invitePreview.detail");
        Said {
            name: web!("srv.invitePreview.title").into(),
            detail: format!("{detail} {}", chips.join(", ")),
            ..Said::default()
        }
    }
}
/// A server's letters in the middle of its tile.
pub(super) fn letters(s: &mut Surface, r: Rect, name: &str, face: Face, ink: Color) {
    let letters = initials(name);
    let x = r.x + (r.width as i32 - face.width(&letters) as i32) / 2;
    let y = LineBox::centred(face.size(), r.y, r.height);
    face.draw(s, x, y, &letters, ink);
}

/// The server's picture among its settings, by what a press on it does.
pub(super) struct Icon(pub &'static str);
impl Drawn for Icon {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, at: State) {
        c.server_mark(s, r, 14, Face::new(15, 700));
        let up = if at.hot || at.focus { 1. } else { 0. };
        let up = s.ease("server icon veil", (), up, FAST.calm(Calm::None));
        if up > 0. {
            s.group(Pose::faded(up), r, |s| {
                s.rounded(r, 14, VEIL);
                icon(s, "camera", r.x + 13, r.y + 13, 18, ON_VEIL);
            });
        }
        if at.focus {
            c.kit(Place::Sheet, CARD).ring(s, r, 14);
        }
    }
    fn said(&self) -> Said {
        Said {
            name: self.0.into(),
            ..Said::default()
        }
    }
}
/// `.asset-count`: how many there are, after a heading.
pub(super) struct Count(pub String);
impl Count {
    pub const WORDS: Words = Words::new(11, 650, 160, DIM);
    /// The pill whose middle is `middle`, in 64ths of a pixel.
    pub fn at(&self, x: i32, middle: i32) -> Rect {
        let tall = Self::WORDS.line() + px(4);
        let (top, end) = (snap(middle - tall / 2), snap(middle + tall / 2));
        let wide = 14 + Self::WORDS.face().tabular().width(&self.0);
        Rect::new(x, top, wide, (end - top) as u32)
    }
}
impl Drawn for Count {
    fn draw(&self, _: &ChatScene, s: &mut Surface, r: Rect, _: State) {
        s.rounded(r, r.height / 2, OVER);
        let face = Self::WORDS.face().tabular();
        face.draw(s, r.x + 7, Self::WORDS.at(px(r.y + 2)), &self.0, DIM);
    }
}

impl ChatScene {
    /// The server's picture, or its letters on the accent, `radius` round.
    pub(in crate::chat_ops) fn server_mark(
        &self,
        s: &mut Surface,
        r: Rect,
        radius: u32,
        face: Face,
    ) {
        let path = self.shell.server_icons.get(&self.shell.server);
        if path.is_some_and(|path| self.paint_square(s, path, r, radius)) {
            return;
        }
        s.rounded(r, radius, BRAND);
        let name = self.live.as_ref().map_or("", |l| l.server.as_str());
        letters(s, r, name, face, ON_BRAND);
    }
    pub(super) fn overview(&self, c: &Context, b: &mut Vec<Block>) {
        let (server, sheet) = (&c.menu.server, &self.sheet);
        // What the server refused is said under what was asked for.
        let unseen = sheet.error == web!("srv.visibilityFailed");
        b.push(Block::Loose(Box::new(Meet::new(c, &sheet.form))));
        b.push(Block::Section(web!("srv.profile").into()));
        b.push(Block::Row(
            web!("srv.name").into(),
            web!("settings.serverNameDetail").into(),
            Control::Input(0, ""),
        ));
        b.push(Block::Row(
            web!("srv.icon").into(),
            web!("srv.iconDetail").into(),
            Control::Picture(Act::PickIcon),
        ));
        b.push(Block::Row(
            web!("settings.description").into(),
            web!("srv.descriptionDetail").into(),
            Control::Counted(1, web!("settings.serverDescriptionPlaceholder"), ABOUT_MOST),
        ));
        if !unseen {
            sheet.refused(b);
        }
        b.push(Block::Section(web!("srv.visibility").into()));
        b.push(Block::Row(
            web!("settings.publicServer").into(),
            web!("srv.publicDetail").into(),
            Control::Switch(server.is_public, Some(Act::Public(!server.is_public))),
        ));
        if unseen {
            sheet.refused(b);
        }
        let Some(owner) = c.owner() else { return };
        b.push(Block::Section(web!("srv.ownership").into()));
        let (title, ends) = if self.owner() {
            let give = button(web!("srv.transfer.button"), Act::Transfer, Tone::Plain)
                .off(self.heirs().is_empty());
            (
                web!("srv.ownerYou").to_owned(),
                vec![rows::End::Button(give)],
            )
        } else {
            let name = [("name", owner.user.display_name.as_str())];
            (language::filled(web_form!("srv.ownerIs"), &name), vec![])
        };
        b.push(Block::Own(Box::new(rows::Row {
            face: Some((owner.user.id.clone(), true)),
            title,
            detail: web!("srv.ownerDetail").into(),
            ends,
            ..rows::Row::default()
        })));
    }
    /// What a press on the server's picture does.
    pub(super) fn icon_said(&self) -> &'static str {
        let c = self.sheet.context.as_ref();
        if c.is_some_and(|c| c.menu.server.icon_url.is_some()) {
            web!("srv.iconChange")
        } else {
            web!("srv.iconAdd")
        }
    }
}
/// How long a server's description, and a channel's topic, can be.
pub(super) const ABOUT_MOST: usize = 280;

#[cfg(test)]
mod tests {
    use super::super::frame::{HEADING, Hit};
    use super::super::tests::{ADMIN, click, full, next, opened, scoped, shown, typed};
    use super::*;

    #[test]
    fn the_card_follows_what_is_typed() {
        let mut s = opened(1280, 800, ADMIN, "owner", Pane::Overview);
        let open = web!("srv.inviteOnly");
        assert!(shown(&s).starts_with(&format!(
            "Ognisko | Przy ogniu | 3 osoby | 2 kanały | {open}"
        )));
        typed(&mut s, Hit::Field(0), "Klub");
        click(&mut s, Hit::Field(1));
        s.event(Event::Key(Key::SelectAll), 0);
        s.event(Event::Key(Key::Backspace), 0);
        let none = web!("srv.noDescription");
        assert!(shown(&s).starts_with(&format!("Klub | {none} | ")));
    }

    /// Under 768 px the web puts the card over what is said of it, also
    /// where there is room for both side by side.
    #[test]
    fn a_narrow_window_puts_the_card_over_its_words() {
        let tall = |w| {
            let s = opened(w, 800, ADMIN, "owner", Pane::Overview);
            let f = s.sheet_frame();
            let first = f.paint.iter().find_map(|p| match p {
                Paint::Own(r, _) => Some(*r),
                _ => None,
            });
            let first = first.unwrap();
            assert!(first.width >= CARD_WIDE + APART + LEAST);
            first.height
        };
        assert!(tall(767) > tall(1280) + 60);
    }

    #[test]
    fn a_refusal_stands_under_what_was_asked() {
        let mut s = opened(1280, 800, ADMIN, "owner", Pane::Overview);
        let said = |s: &ChatScene| {
            let mut under = String::new();
            for b in s.blocks() {
                match b {
                    Block::Section(title) => under = title,
                    Block::Alert(why) => return Some((under, why)),
                    _ => {}
                }
            }
            None
        };
        s.sheet_act(Act::Public(true));
        assert!(next(&mut s).is_some());
        s.chat_result(0, ResultView::Error("Brak uprawnień."));
        let why = web!("srv.visibilityFailed").to_owned();
        assert_eq!(said(&s), Some((web!("srv.visibility").into(), why)));
        typed(&mut s, Hit::Field(0), "Klub");
        s.save_sheet();
        assert!(said(&s).is_none());
        // The sheet reads again after the first refusal, then saves.
        for answer in [
            ResultView::Admin(Panel::Sheet(full(ADMIN))),
            ResultView::Error("Brak uprawnień."),
        ] {
            assert!(next(&mut s).is_some());
            s.chat_result(0, answer);
        }
        let why = web!("settings.serverSaveFailed").to_owned();
        assert_eq!(said(&s), Some((web!("srv.profile").into(), why)));
        assert_eq!(s.sheet.form.value(0), "Klub");
    }

    #[test]
    fn spaces_round_a_name_are_no_change() {
        let mut s = opened(1280, 800, ADMIN, "owner", Pane::Overview);
        typed(&mut s, Hit::Field(0), " Ognisko ");
        assert!(!s.sheet.dirty());
        typed(&mut s, Hit::Field(0), "Ognisko 2");
        assert!(s.sheet.dirty());
    }

    /// As many UTF-16 units as the browser's `maxlength` lets in.
    #[test]
    fn a_topic_has_lines_and_an_end() {
        let mut s = scoped(ADMIN, |s| s.open_channel_settings("c1"));
        typed(&mut s, Hit::Field(1), "Plany");
        s.event(Event::Key(Key::Enter), 0);
        s.event(Event::Text("i gry".into()), 0);
        assert_eq!(s.sheet.form.value(1), "Plany\ni gry");
        assert!(s.take_action().is_none());
        typed(&mut s, Hit::Field(1), &"🔥".repeat(200));
        assert_eq!(s.sheet.form.value(1).chars().count(), ABOUT_MOST / 2);
    }

    #[test]
    fn a_count_stands_beside_its_heading() {
        let s = opened(1280, 800, ADMIN, "owner", Pane::Members);
        let f = s.sheet_frame();
        let beside = f.paint.windows(2).find_map(|p| match p {
            [Paint::Own(pill, _), Paint::Heading(x, y, title)] => {
                let end = x + Face::new(14, 600).width(title) as i32;
                Some((*pill, end, y.top(14, 1.) + 7))
            }
            _ => None,
        });
        let (pill, end, middle) = beside.unwrap();
        assert_eq!(pill.x, end + 8);
        assert!((pill.y + pill.height as i32 / 2 - middle).abs() <= 2);
    }

    /// Chrome has the card from 121.55 to 324.23 at 1280 by 800, and the
    /// line of the heading after it from 348.23.
    #[test]
    fn the_card_begins_between_two_pixels_as_in_the_browser() {
        let f = opened(1280, 800, ADMIN, "me", Pane::Overview).sheet_frame();
        let first = f.paint.iter().find_map(|p| match p {
            Paint::Heading(_, y, _) => Some(y.top(14, 1.)),
            _ => None,
        });
        assert_eq!(first, Some(HEADING.at(px(348)).top(14, 1.)));
    }
}
