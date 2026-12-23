//! The dialog's card: where everything stands, after the web's
//! `BetterDiscordDialog.module.css`, how it is painted and what a reader
//! gets. The card scrolls whole once the window is too low for it.
use super::*;
use crate::accessibility::typed::Wrap;
use crate::accessibility::{Snapshot, Target as Access};
use crate::appearance::looks::css::{foot_answers, foot_height};
use crate::appearance::rows::{Rows, Words, px, snap};
use crate::controls::{Button, Look, Place, SWITCH, Screen, State, Well, spinner};
use crate::dialog::{QUESTION, show};
use crate::editor::Under;
use crate::suggestions::people::scroll_mark;
use accesskit::{Live, Node, Role, Toggled};
use stellarr_client::chat_ops::appearance::better_discord::{
    Backgrounds, Choice, Provider, SearchProblem,
};
use stellarr_ui::text::{Face, baseline, centred, centred_in, in_input};

const TITLE: Words = Words::new(20, 700, 125, INK).tight(-5);
const INTRO: Words = Words::new(14, 400, 150, BODY);
const STATUS: Words = Words::new(13, 400, 150, BODY);
const PLAIN: Words = Words::new(13, 400, 160, BODY);
const NAME: Words = Words::new(13, 400, 160, INK);
const UNDER: Words = Words::new(12, 400, 160, BODY);
const HEAD: Words = Words::new(12, 600, 160, DIM);
const POINT: Words = Words::new(13, 400, 145, BODY).after(16);
const PICTURE: Words = Words::new(14, 400, 160, INK);
const SMALL: Words = Words::new(12, 400, 145, DIM);
/// `.address .set-input`: 13 px type, 8 px above and below it and a border.
const FIELD_TALL: i32 = px(38) + 51;
const FIELD_PAD: i32 = 15;
/// The height of the caret in it.
const TALL: u32 = 19;
/// `.searchGroup ul` between its two lines.
const LIST: i32 = 222;
/// `.preview .ap-stage`.
const STAGE: u32 = 220;

/// The found themes of one group, by its place among the groups.
struct List {
    group: usize,
    /// Where they show, as a place in the card's content.
    view: Rect,
    high: i32,
    /// How far they are scrolled.
    from: i32,
    rows: Vec<Decor>,
}
/// The card as it stands. What is in it is placed from the top of its
/// content; `shift` leads from there to the window.
pub(super) struct Laid {
    pub frame: Rect,
    pub spots: Vec<(Spot, Rect)>,
    /// The switch takes a finger a little above and below its track.
    touch: bool,
    radius: u32,
    shift: i32,
    /// How far the content goes on under the card's foot.
    most: i32,
    parts: Vec<Decor>,
    lists: Vec<List>,
    dots: Vec<(i32, i32)>,
    stage: Option<Rect>,
    ring: Option<Rect>,
}
impl Laid {
    fn inside(&self) -> Rect {
        let Rect {
            x,
            y,
            width,
            height,
        } = self.frame;
        let less = |n: u32| n.saturating_sub(2);
        Rect::new(x + 1, y + 1, less(width), less(height))
    }
    pub(super) fn moved(&self, r: Rect) -> Rect {
        Rect::new(r.x, r.y + self.shift, r.width, r.height)
    }
    /// The part of the window a control shows in.
    fn clip(&self, spot: Spot) -> Rect {
        let inside = self.inside();
        let Spot::Choice(i, _) = spot else {
            return inside;
        };
        let list = self.lists.iter().find(|list| list.group == i);
        let seen = list.and_then(|list| self.moved(list.view).intersection(inside));
        seen.unwrap_or(Rect::new(0, 0, 0, 0))
    }
    fn rect(&self, spot: Spot) -> Option<Rect> {
        let at = self.spots.iter().find(|(s, _)| *s == spot);
        at.map(|(_, r)| self.moved(*r))
    }
    pub fn under(&self, (x, y): (i32, i32)) -> Option<Spot> {
        let holds = |(spot, r): &&(Spot, Rect)| {
            let mut r = self.moved(*r);
            if self.touch && *spot == Spot::Picture {
                r = Rect::new(r.x, r.y - 9, r.width, r.height + 18);
            }
            r.contains(x, y) && self.clip(*spot).contains(x, y)
        };
        self.spots.iter().find(holds).map(|(spot, _)| *spot)
    }
}

/// How far the address goes to the left for its caret to show.
fn shift(address: &Draft, field: Rect) -> i32 {
    let room = field.width as i32 - 2 * FIELD_PAD;
    let caret = Face::regular(13).caret_x(&address.body, address.caret);
    (caret as i32 - room + 1).max(0)
}

impl Dialog {
    /// What of the address is at `x`.
    pub(super) fn under(&self, laid: &Laid, x: i32) -> Option<Under<'_>> {
        let r = laid.rect(Spot::Address)?;
        let x = (x - r.x - FIELD_PAD + self.shift(r)).max(0) as u32;
        let (face, body) = (Face::regular(13), &self.address.body);
        let at = face.caret_at(body, x);
        let under = Under::new(body, 0, at, face.caret_x(body, at) > x);
        Some(under.held(self.address.held()))
    }
    fn shift(&self, field: Rect) -> i32 {
        shift(&self.address, field)
    }
    /// The list under the pointer scrolls until its end, and then the card.
    pub(super) fn roll(&mut self, laid: &Laid, pointer: Option<(i32, i32)>, by: i64) {
        let turned = |from: i32, most: i32| {
            let to = i64::from(from).saturating_add(by);
            to.clamp(0, i64::from(most.max(0))) as i32
        };
        let under = |list: &&List| {
            let view = laid.moved(list.view);
            pointer.is_some_and(|(x, y)| view.contains(x, y))
        };
        if let Some(list) = laid.lists.iter().find(under) {
            let to = turned(list.from, list.high - list.view.height as i32);
            if to != list.from {
                self.lists[list.group] = to;
                return;
            }
        }
        self.scroll = turned(self.scroll.min(laid.most), laid.most);
    }
    /// Scrolls the control with the keyboard into sight.
    pub(super) fn show(&mut self, laid: &Laid) {
        // The least way that brings `r` into `view`, its top first.
        let into = |from: i32, r: Rect, view: Rect, room: i32| {
            let above = r.y - room - view.y;
            let below = r.y + r.height as i32 + room - view.y - view.height as i32;
            from + if above < 0 { above } else { below.max(0) }
        };
        let Some(mut r) = laid.rect(self.on) else {
            return;
        };
        if let Spot::Choice(i, _) = self.on
            && let Some(list) = laid.lists.iter().find(|list| list.group == i)
        {
            let to = into(list.from, r, laid.moved(list.view), 0);
            r.y -= to - list.from;
            self.lists[i] = to;
        }
        let from = self.scroll.min(laid.most);
        self.scroll = into(from, r, laid.inside(), 12).clamp(0, laid.most);
    }
}

fn provider(of: Provider) -> &'static str {
    match of {
        Provider::BetterDiscord => web!("theme.bd.provider.betterDiscord"),
        Provider::Github => web!("theme.bd.provider.github"),
        Provider::Files => web!("theme.bd.provider.files"),
    }
}
/// What stands in place of a group's themes.
fn instead(group: &Group) -> Option<&'static str> {
    match (group.problem, group.provider) {
        (Some(SearchProblem::RateLimited), _) => Some(web!("theme.bd.rateLimited")),
        (Some(SearchProblem::Unavailable), _) => Some(web!("theme.bd.searchUnavailable")),
        _ if !group.choices.is_empty() => None,
        (_, Provider::Files) => Some(web!("theme.bd.noFiles")),
        _ => Some(web!("theme.bd.noResults")),
    }
}
fn theme_called(theme: &Conversion) -> &str {
    let name = theme.meta.name.as_deref();
    name.unwrap_or(web!("theme.custom.untitled"))
}
fn picture_name(host: Option<&str>) -> String {
    host.map_or_else(
        || web!("theme.bd.pictureEmbedded").to_owned(),
        |host| language::filled(web_form!("theme.bd.picture"), &[("host", host)]),
    )
}
/// What came across; a picture only where there is an account to keep it.
fn taken(theme: &Conversion, account: bool) -> Vec<&'static str> {
    let mut taken = vec![];
    if theme.palette.is_some() {
        taken.push(match theme.backgrounds {
            Backgrounds::Colours => web!("theme.bd.takenPalette"),
            Backgrounds::Shaded => web!("theme.bd.takenShadedPalette"),
            Backgrounds::Unshaded => web!("theme.bd.takenUnshadedPalette"),
        });
    }
    if theme.accent.is_some() {
        taken.push(web!("theme.bd.takenAccent"));
    }
    if theme.wallpaper.is_some() && account {
        taken.push(web!("theme.bd.takenWallpaper"));
    }
    taken
}
/// What did not.
fn left_out(theme: &Conversion) -> Vec<String> {
    let mut left = vec![web!("theme.bd.leftLayout").to_owned()];
    if theme.palette.is_none() {
        left.push(web!("theme.bd.leftPalette").to_owned());
    }
    if let Some(font) = &theme.skipped_font {
        let form = web_form!("theme.bd.leftFont");
        left.push(language::filled(form, &[("font", font)]));
    }
    if theme.filled {
        left.push(web!("theme.bd.leftFilled").to_owned());
    }
    if theme.skipped > 0 {
        let (form, count) = (web_form!("theme.bd.leftImports"), theme.skipped.to_string());
        left.push(language::filled(form, &[("count", &count)]));
    }
    left
}

/// The card's content while it is laid out, from the top down.
struct Column<'a, 'p> {
    r: &'a mut Rows<'p>,
    screen: Screen,
    spots: Vec<(Spot, Rect)>,
    lists: Vec<List>,
    dots: Vec<(i32, i32)>,
    stage: Option<Rect>,
    ring: Option<Rect>,
}
impl Column<'_, '_> {
    /// `.source`: a file, or an address with its button. The address goes
    /// on in a line of its own where it is left less than 220 px.
    fn source(&mut self, read: u32) {
        let (x, w, top) = (self.r.x(), self.r.w(), self.r.fine());
        let pick = Place::Sheet.width(&pick()).min(w);
        let beside = pick + 10 + 220 <= w;
        // The field is at least as tall as the button beside it.
        let high = self.screen.button(32);
        let tall = FIELD_TALL.max(px(high as i32));
        let (from, down, at) = if beside {
            (pick + 10, (tall - px(high as i32)) / 2, top)
        } else {
            (0, 0, top + px(high as i32 + 10))
        };
        let button = Rect::new(x, snap(top + down), pick, high);
        let (y, end) = (snap(at), snap(at + tall));
        let wide = (w - from).saturating_sub(read + 8);
        let field = Rect::new(x + from as i32, y, wide, (end - y) as u32);
        let read = Rect::new(field.x + wide as i32 + 8, y, read, high);
        self.spots.extend([
            (Spot::Pick, button),
            (Spot::Address, field),
            (Spot::Read, read),
        ]);
        self.r.resume(at + tall);
    }
    fn reading(&mut self) {
        let (x, y, w) = (self.r.x(), self.r.y(), self.r.w() as i32);
        self.ring = Some(Rect::new(x, y, 24, 24));
        let words = web!("theme.bd.reading").into();
        let line = y + centred(13, 24);
        self.r.decor(Decor::Text(
            x + 32,
            line.into(),
            x + w,
            words,
            STATUS.face(),
            BODY,
        ));
        self.r.skip(24);
    }
    /// One provider's themes under its name.
    fn group(&mut self, i: usize, group: &Group, from: i32) {
        self.r.say(provider(group.provider), PLAIN);
        self.r.skip(6);
        if let Some(text) = instead(group) {
            self.r.say(text, PLAIN);
            self.r.skip(6);
            return;
        }
        let (x, w) = (self.r.x(), self.r.w());
        // A row's words are 8 px in from either side of the list.
        let mut pane = inside_of(x + 8, w.saturating_sub(16), self.screen.w);
        let mut rows = Rows::new(&mut pane, self.screen.w);
        let mut places = vec![];
        for (n, Choice { label, detail, .. }) in group.choices.iter().enumerate() {
            if n > 0 {
                rows.decor(Decor::Rule(Rect::new(x, rows.y(), w, 1)));
                rows.skip(1);
            }
            let top = rows.fine();
            rows.skip(8);
            rows.say(label, NAME);
            if let Some(detail) = detail {
                rows.skip(3);
                rows.say(detail, UNDER);
            }
            rows.skip(8);
            let end = rows.fine().max(top + px(44));
            rows.resume(end);
            places.push((snap(top), snap(end)));
        }
        let high = rows.y();
        self.r.rule();
        let view = Rect::new(x, self.r.y(), w, high.min(LIST) as u32);
        let from = from.clamp(0, high - view.height as i32);
        for (n, (top, end)) in places.into_iter().enumerate() {
            let r = Rect::new(x, view.y + top - from, w, (end - top) as u32);
            self.spots.push((Spot::Choice(i, n), r));
        }
        self.lists.push(List {
            group: i,
            view,
            high,
            from,
            rows: pane.decor,
        });
        self.r.skip(view.height as i32);
        self.r.rule();
    }
    /// `.meta`: the theme's name, who made it and its version, on as many
    /// lines as they take.
    fn meta(&mut self, theme: &Conversion) {
        let small = Face::regular(13);
        let by = |by: &String| language::filled(web_form!("theme.bd.by"), &[("author", by)]);
        let words = [
            (theme_called(theme).to_owned(), Face::new(14, 700), INK),
            (
                theme.meta.author.as_ref().map_or(String::new(), by),
                small,
                DIM,
            ),
            (theme.meta.version.clone().unwrap_or_default(), small, DIM),
        ];
        let (x, w) = (self.r.x(), self.r.w());
        let mut at = 0;
        for (text, face, ink) in words {
            if text.is_empty() {
                continue;
            }
            let wide = face.width(&text).min(w);
            if at > 0 && at + wide > w {
                self.r.resume(self.r.fine() + PICTURE.line() + px(4));
                at = 0;
            }
            // All of them stand on the name's line.
            let line = self.r.y() + centred_in(14, 2240, 22);
            let y = line + baseline(14) - baseline(face.size());
            let left = x + at as i32;
            let end = left + wide as i32 + 1;
            self.r
                .decor(Decor::Text(left, y.into(), end, text.into(), face, ink));
            at += wide + 10;
        }
        self.r.resume(self.r.fine() + PICTURE.line());
    }
    /// `.lists`: what came across beside what did not, or over it.
    fn both(&mut self, taken: &[&str], left: &[String]) {
        let (x, w, top) = (self.r.x(), self.r.w(), self.r.fine());
        let apart = self.screen.w > 560;
        let wide = if apart { w.saturating_sub(20) / 2 } else { w };
        let end = self.list(x, top, wide, web!("theme.bd.taken"), taken);
        let (x, y) = if apart {
            (x + (w - wide) as i32, top)
        } else {
            (x, end + px(14))
        };
        let left: Vec<_> = left.iter().map(String::as_str).collect();
        let last = self.list(x, y, wide, web!("theme.bd.left"), &left);
        self.r.resume(end.max(last));
    }
    fn list(&mut self, x: i32, y: i32, w: u32, name: &str, lines: &[&str]) -> i32 {
        let mut y = self.r.set(x, y, w, name, HEAD) + px(6);
        if lines.is_empty() {
            return self.r.set(x, y, w, web!("theme.bd.nothingTaken"), PLAIN);
        }
        for (i, line) in lines.iter().enumerate() {
            y += if i > 0 { px(4) } else { 0 };
            // Where the browser puts a list's disc.
            self.dots.push((x + 2, snap(y) + 8));
            y = self.r.set(x, y, w, line, POINT);
        }
        y
    }
    /// `.picture`: whether the wallpaper comes too.
    fn picture(&mut self, name: &str) {
        self.r.skip(16);
        self.r.rule();
        self.r.skip(14);
        let (x, w, top) = (self.r.x(), self.r.w(), self.r.fine());
        let room = w.saturating_sub(SWITCH.0 + 16);
        let detail = web!("theme.bd.pictureDetail");
        let words = PICTURE.tall(name, room) + px(3) + SMALL.tall(detail, room);
        let switch = px(SWITCH.1 as i32);
        let tall = words.max(switch);
        let y = self.r.set(x, top + (tall - words) / 2, room, name, PICTURE);
        self.r.set(x, y + px(3), room, detail, SMALL);
        let track = Rect::new(
            x + (w - SWITCH.0) as i32,
            snap(top + (tall - switch) / 2),
            SWITCH.0,
            SWITCH.1,
        );
        self.spots.push((Spot::Picture, track));
        self.r.resume(top + tall);
    }
}
/// A pane whose rows stand at `x` and are `w` wide: [Rows] keeps the border
/// and the padding of a settings group free around them.
fn inside_of(x: i32, w: u32, window: u32) -> Pane {
    let hem = if window < 768 { 17 } else { 21 };
    Pane::new(x - hem, 0, w + 2 * hem as u32)
}
fn pick() -> Button<'static> {
    let button = Button::new(Look::Plain, web!("theme.bd.pickFile"));
    button.icon("upload", 15).small()
}
fn read(dialog: &Dialog) -> Button<'static> {
    let label = if dialog.address.body.trim().is_empty() {
        web!("theme.bd.browse")
    } else {
        web!("theme.bd.read")
    };
    Button::new(Look::Plain, label).small()
}

impl ChatScene {
    pub(super) fn bring_laid(&self, dialog: &Dialog) -> Laid {
        // Its height leaves a fraction, and so does the place of its middle.
        let (_, rest) = self.bring_from(dialog, 0);
        self.bring_from(dialog, rest).0
    }
    /// The card laid out `rest` 64ths of a pixel after its whole pixel, and
    /// what its place asks for.
    fn bring_from(&self, dialog: &Dialog, rest: i32) -> (Laid, i32) {
        let (width, height) = (self.geometry.w, self.geometry.h);
        let screen = self.screen();
        // On a phone the card lies at the window's foot, as every question.
        let narrow = width < 768;
        let (side, pad, top, end) = if narrow {
            (12, 18, 20, 16)
        } else {
            (24, 24, 24, 24)
        };
        let w = width.saturating_sub(2 * side).min(640);
        let x = ((width - w) / 2) as i32;
        let left = x + 1 + pad as i32;
        let inner = w.saturating_sub(2 * (pad + 1)).max(1);
        let mut pane = inside_of(left, inner, width);
        let mut rows = Rows::new(&mut pane, width);
        let mut c = Column {
            r: &mut rows,
            screen,
            spots: vec![],
            lists: vec![],
            dots: vec![],
            stage: None,
            ring: None,
        };
        c.r.resume(px(top) + rest);
        c.r.say(web!("theme.bd.title"), TITLE);
        c.r.skip(6);
        c.r.say(web!("theme.bd.intro"), INTRO);
        // The words' part has 4 px more under it on a phone.
        c.r.skip(if narrow { 22 } else { 18 });
        c.source(Place::Sheet.width(&read(dialog)));
        match &dialog.step {
            Step::Idle => {}
            Step::Reading => {
                c.r.skip(14);
                c.reading()
            }
            Step::Failed(why) => {
                c.r.skip(14);
                c.r.say(why, STATUS.tint(RED))
            }
            Step::Results(groups) => {
                c.r.skip(18);
                for (i, (group, from)) in groups.iter().zip(dialog.lists).enumerate() {
                    if i > 0 {
                        c.r.skip(14)
                    }
                    c.group(i, group, from)
                }
            }
            Step::Ready(theme) => {
                c.r.skip(18);
                if theme.palette.is_some() {
                    c.stage = Some(Rect::new(left, c.r.y(), inner, STAGE));
                    c.r.skip(STAGE as i32 + 14);
                }
                c.meta(theme);
                c.r.skip(14);
                let account = self.live.is_some();
                c.both(&taken(theme, account), &left_out(theme));
                if let Some(picture) = theme.wallpaper.as_ref().filter(|_| account) {
                    c.picture(&picture_name(picture.host.as_deref()))
                }
            }
        }
        if let Some(problem) = dialog.problem {
            c.r.skip(14);
            c.r.say(problem, STATUS.tint(RED))
        }
        c.r.skip(24);
        let y = c.r.y();
        if dialog.applies() {
            let (no, yes) = foot_answers(screen, left, y, inner);
            c.spots.extend([(Spot::No, no), (Spot::Yes, yes)]);
            c.r.skip(foot_height(screen) as i32)
        } else {
            let tall = if width <= 560 { 46 } else { screen.button(40) };
            c.spots.push((Spot::No, Rect::new(left, y, inner, tall)));
            c.r.skip(tall as i32)
        }
        c.r.skip(end);
        let whole = c.r.fine() - rest + px(2);
        let Column {
            spots,
            lists,
            dots,
            stage,
            ring,
            ..
        } = c;
        let height = px(height as i32);
        let tall = whole.min(height - px(48)).max(px(1));
        let at = if narrow {
            height - px(side as i32) - tall
        } else {
            (height - tall) / 2
        };
        let (y, most) = (snap(at), snap(whole - tall));
        let laid = Laid {
            frame: Rect::new(x, y, w, (snap(at + tall) - y) as u32),
            spots,
            touch: screen.touch,
            radius: if narrow { 18 } else { 16 },
            shift: y + 1 - dialog.scroll.clamp(0, most),
            most,
            parts: pane.decor,
            lists,
            dots,
            stage,
            ring,
        };
        (laid, at - px(y))
    }
    /// Ask every frame: a closed dialog leaves as it came.
    pub(in crate::appearance::looks) fn paint_bring(&self, s: &mut Surface) {
        let open = self.appearance.looks.bring.as_ref();
        let open = open.map(|dialog| (self.bring_laid(dialog), dialog));
        let card = open.map(|(laid, dialog)| (laid.frame, (laid, dialog)));
        let scrim = self.appearance.tones.scrim_strong;
        show(
            s,
            "theme bring",
            &QUESTION,
            scrim,
            card,
            |s, (l, dialog)| self.paint_bring_card(s, &l, dialog),
        );
    }
    fn paint_bring_card(&self, s: &mut Surface, l: &Laid, dialog: &Dialog) {
        let tones = &self.appearance.tones;
        s.shadow(l.frame, l.radius, 34, 90, tones.elev_modal);
        s.rounded(l.frame, l.radius, ROOM);
        s.border(l.frame, l.radius, 1, tones.line_subtle);
        let inside = l.inside();
        s.with_clip(inside, |s| {
            for part in &l.parts {
                self.paint_decor_part(s, part, -l.shift)
            }
            for (x, y) in &l.dots {
                s.rounded(Rect::new(*x, y + l.shift, 4, 4), 2, BODY)
            }
            if let Some(ring) = l.ring {
                spinner(s, l.moved(ring), BODY)
            }
            if let Some((r, theme)) = l.stage.zip(dialog.conversion()) {
                self.paint_brought(s, l.moved(r), theme)
            }
            for list in &l.lists {
                self.paint_found(s, l, list, dialog)
            }
            for (spot, r) in &l.spots {
                self.paint_bring_spot(s, l, (*spot, l.moved(*r)), dialog)
            }
        });
        let whole = l.most + inside.height as i32;
        scroll_mark(s, inside, whole, l.frame.y + 1 - l.shift);
    }
    /// The miniature in the theme's own colours, on the dark scheme.
    fn paint_brought(&self, s: &mut Surface, r: Rect, theme: &Conversion) {
        let Some(mine) = &theme.palette else { return };
        let theme = Theme {
            own: true,
            custom: Some(mine.clone().into()),
            high: self.appearance.current.high,
            ..Theme::default()
        };
        let tones = Tones::of(&theme, false);
        let colors = palette(theme, false);
        let dress = Dress {
            tones: &tones,
            wall: false,
            rest: 0,
        };
        s.with_palette(colors, |s| self.paint_miniature(s, r, &dress))
    }
    fn paint_found(&self, s: &mut Surface, l: &Laid, list: &List, dialog: &Dialog) {
        let view = l.moved(list.view);
        let over = self.pointer.and_then(|at| l.under(at));
        s.with_clip(view, |s| {
            for (spot, r) in &l.spots {
                let here = matches!(spot, Spot::Choice(group, _) if *group == list.group);
                if here && (over == Some(*spot) || self.keyed(dialog.on == *spot)) {
                    s.fill(l.moved(*r), OVER)
                }
            }
            for part in &list.rows {
                self.paint_decor_part(s, part, list.from - view.y)
            }
        });
        scroll_mark(s, view, list.high, list.from);
    }
    fn paint_bring_spot(
        &self,
        s: &mut Surface,
        l: &Laid,
        (spot, r): (Spot, Rect),
        dialog: &Dialog,
    ) {
        let state = State {
            hot: self.pointer.and_then(|at| l.under(at)) == Some(spot),
            down: dialog.down == Some(Some(spot)),
            focus: self.keyed(dialog.on == spot),
            off: dialog.off(spot),
        };
        let sheet = self.kit(Place::Sheet, ROOM);
        let kit = self.kit(Place::Dialog, ROOM);
        match spot {
            Spot::Pick => sheet.button(s, r, &pick(), state),
            Spot::Read => sheet.button(s, r, &read(dialog), state),
            Spot::Picture => kit.switch(s, r, dialog.picture, state),
            Spot::No => kit.button(
                s,
                r,
                &Button::new(Look::Plain, web!("common.cancel")),
                state,
            ),
            Spot::Yes => {
                let whole = dialog.conversion().is_some_and(|c| c.palette.is_some());
                let label = if whole {
                    web!("theme.bd.apply")
                } else {
                    web!("theme.bd.applyPartial")
                };
                let button = Button::new(Look::Primary, label).busy(dialog.coming);
                kit.button(s, r, &button, state)
            }
            Spot::Address => {
                let writing = State {
                    focus: dialog.on == Spot::Address,
                    ..state
                };
                kit.field(s, r, Well::Set, writing, false);
                self.paint_address(s, r, dialog)
            }
            Spot::Choice(..) => {}
        }
    }
    fn paint_address(&self, s: &mut Surface, r: Rect, dialog: &Dialog) {
        let face = Face::regular(13);
        let writing = dialog.writes();
        let ime = if writing { self.preedit.as_str() } else { "" };
        let (words, own) = dialog.address.composing(ime);
        let line = r.y + in_input(13, r.height);
        let left = r.x + FIELD_PAD - if writing { shift(&words, r) } else { 0 };
        let across = |at: usize| left + face.caret_x(&words.body, at) as i32;
        let y = r.y + (r.height as i32 - TALL as i32) / 2;
        let wide = (r.width as i32 - 2 * FIELD_PAD + 2).max(0) as u32;
        let room = Rect::new(r.x + FIELD_PAD - 1, r.y + 1, wide, r.height - 2);
        s.with_clip(room, |s| {
            let chosen = words.selection();
            if writing && !chosen.is_empty() {
                let (from, to) = (across(chosen.start), across(chosen.end));
                s.fill(Rect::new(from, y, (to - from).max(0) as u32, TALL), BRAND);
            }
            if words.body.is_empty() {
                let hint = web!("theme.bd.addressPlaceholder");
                face.draw(s, left, line, hint, DIM);
            } else {
                face.draw(s, left, line, &words.body, INK);
            }
            let (from, to) = (across(own.start), across(own.end));
            if from < to {
                s.fill(Rect::new(from, y + 17, (to - from) as u32, 1), INK);
            }
            if writing && chosen.is_empty() && self.caret_lit(s) {
                let caret = left + face.caret_left(&words.body, words.caret) as i32;
                s.fill(Rect::new(caret, y, 1, TALL), INK);
            }
        });
    }
    /// Where an input method puts its window in the address.
    pub(in crate::appearance) fn bring_ime(&self) -> Option<(i32, i32)> {
        let dialog = self.appearance.looks.bring.as_ref()?;
        let r = self.bring_laid(dialog).rect(Spot::Address)?;
        let (words, _) = dialog.address.composing(&self.preedit);
        let along = Face::regular(13).caret_x(&words.body, words.caret) as i32;
        let x = r.x + FIELD_PAD - shift(&words, r) + along;
        (dialog.writes()).then_some((x, r.y + (r.height + TALL) as i32 / 2))
    }
}

/// The dialog for assistive technology.
impl ChatScene {
    /// The dialog alone: nothing under it can be reached.
    pub(in crate::appearance) fn accessible_bring(&self, tree: &mut Snapshot) -> bool {
        let Some(dialog) = &self.appearance.looks.bring else {
            return false;
        };
        let l = self.bring_laid(dialog);
        let mut node = Node::new(Role::Dialog);
        node.set_modal();
        node.set_label(web!("theme.bd.title"));
        node.set_description(web!("theme.bd.intro"));
        tree.plain(Access::Settings, l.frame, node);
        tree.enter();
        for (k, (spot, r)) in l.spots.iter().enumerate() {
            accessible_bring_spot(tree, k, (*spot, l.moved(*r)), dialog)
        }
        if let Some((text, failed)) = self.bring_status(dialog) {
            let live = if failed {
                Live::Assertive
            } else {
                Live::Polite
            };
            tree.notice(l.frame, &text, live)
        }
        true
    }
    /// What the dialog says about the theme, and whether something failed.
    fn bring_status(&self, dialog: &Dialog) -> Option<(String, bool)> {
        if let Some(problem) = dialog.problem {
            return Some((problem.into(), true));
        }
        let said = match &dialog.step {
            Step::Idle => return None,
            Step::Failed(why) => return Some(((*why).into(), true)),
            Step::Reading => web!("theme.bd.reading").to_owned(),
            Step::Results(groups) => {
                let line = |group: &Group| {
                    let name = provider(group.provider);
                    match instead(group) {
                        Some(why) => format!("{name}: {why}"),
                        None => format!("{name}: {}", group.choices.len()),
                    }
                };
                groups.iter().map(line).collect::<Vec<_>>().join(" ")
            }
            Step::Ready(theme) => {
                let mut taken = taken(theme, self.live.is_some());
                if taken.is_empty() {
                    taken.push(web!("theme.bd.nothingTaken"))
                }
                format!(
                    "{}. {}: {} {}: {}",
                    theme_called(theme),
                    web!("theme.bd.taken"),
                    taken.join(" "),
                    web!("theme.bd.left"),
                    left_out(theme).join(" ")
                )
            }
        };
        Some((said, false))
    }
    /// Moves the dialog's focus to its `k`-th control; None without it.
    pub(in crate::appearance) fn bring_focus(&mut self, k: usize) -> Option<bool> {
        let laid = self.bring_laid(self.appearance.looks.bring.as_ref()?);
        let dialog = self.appearance.looks.bring.as_mut()?;
        let spot = laid.spots.get(k).map(|(spot, _)| *spot);
        if let Some(spot) = spot {
            dialog.on = spot;
            dialog.show(&laid);
        }
        Some(spot.is_some())
    }
}
fn accessible_bring_spot(tree: &mut Snapshot, k: usize, (spot, r): (Spot, Rect), dialog: &Dialog) {
    let found = match (&dialog.step, spot) {
        (Step::Results(groups), Spot::Choice(i, n)) => {
            groups.get(i).and_then(|group| group.choices.get(n))
        }
        _ => None,
    };
    let picture = dialog.conversion().and_then(|c| c.wallpaper.as_ref());
    let name = match spot {
        Spot::Pick => web!("theme.bd.pickFile").to_owned(),
        Spot::Address => web!("theme.bd.address").to_owned(),
        Spot::Read => read(dialog).label.to_owned(),
        Spot::Choice(..) => found.map_or(String::new(), |found| found.label.clone()),
        Spot::Picture => picture_name(picture.and_then(|p| p.host.as_deref())),
        Spot::No => web!("common.cancel").to_owned(),
        Spot::Yes => web!("theme.bd.apply").to_owned(),
    };
    let role = match spot {
        Spot::Address => Role::TextInput,
        Spot::Picture => Role::Switch,
        _ => Role::Button,
    };
    let node = tree.control(Access::Setting(k), r, role, &name, dialog.on == spot);
    if dialog.off(spot) {
        node.set_disabled()
    }
    if let Some(detail) = found.and_then(|found| found.detail.as_deref()) {
        node.set_description(detail)
    }
    if spot == Spot::Picture {
        node.set_toggled(Toggled::from(dialog.picture));
        node.set_description(web!("theme.bd.pictureDetail"))
    }
    if spot == Spot::Address {
        tree.typed(&dialog.address, Wrap::One)
    }
}
