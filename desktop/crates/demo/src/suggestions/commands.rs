//! The commands over the field, with the hint for the chosen one beside
//! them: the web's `CommandList` with `useComposerCommands`. The list opens
//! from the plus, or by itself while a slash that opens the draft is
//! followed by the word under the caret. The keys stay in the field.
use super::bot_name::BotName;
use super::matching::Match;
use super::people::{RISE, floating, scroll_mark};
use super::registry::{Entry, Group, What};
use super::*;
use crate::accessibility::live::Line as Told;
use accesskit::Live;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{Calm, FAST, Keyframes, Pose, STANDARD};
use stellarr_ui::text::{LineBox, mono};

/// Heights are kept in hundredths of a pixel, as the browser adds them up.
/// Each edge is rounded where it is drawn, and each line of text where it
/// stands.
pub(super) const fn px(v: i32) -> i32 {
    (v + 50).div_euclid(100)
}
/// Widths are kept in 64ths of a pixel, which the browser lays text out in.
const fn across(v: i32) -> i32 {
    (v + 32).div_euclid(64)
}
/// How wide `text` is, in 64ths of a pixel, which the browser rounds up to.
pub(super) fn wide(face: Face, text: &str) -> i32 {
    face.run_advance(text) as i32 + i32::from(!text.is_empty())
}
/// A line of `size` px at 1.6 in the middle of what is `high` hundredths
/// tall and starts at `top`.
fn middle(size: u32, top: i32, high: i32) -> LineBox {
    let line = 160 * size;
    LineBox::below(size, line, 0, top + (high - line as i32) / 2)
}

/// `.card`: 4 px of room inside its edge, at most 440 px wide and 420 high.
const WIDE: u32 = 440;
const HIGH: i32 = 420;
const PAD: i32 = 4;
/// A line of 12 px at 1.6, which the browser cuts to 64ths of a pixel.
const SMALL: i32 = 1919;
/// `.caption`: such a line with 8 px over it and 4 under it.
const CAPTION: i32 = SMALL + 1200;
/// A line of the keys under the list. The caps' smaller line hangs lower
/// than the words' own and makes it taller.
const KEYS: i32 = 1959;
/// `.hint`, and the room between it and the list.
const HINT: u32 = 300;
const GAP: i32 = 8;
/// The hint stands beside the list only over a box this wide.
const ROOM_FOR_HINT: u32 = 760;
/// What the web's scrollbar takes from the rows.
const BAR: u32 = 8;

/// `slideOut`: from 6 px to the left while it fades in.
pub(super) const SLIDE: Keyframes<Pose> = Keyframes::new(
    140,
    STANDARD,
    Pose::REST,
    &[(0., Pose::faded(0.).moved(-6., 0.)), (1., Pose::REST)],
)
.calm(Calm::None);

/// The draft a command leaves behind, and where the caret goes in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Base {
    pub text: String,
    pub caret: usize,
}
impl Base {
    pub fn of(draft: &Draft) -> Self {
        Self {
            text: draft.body.clone(),
            caret: draft.caret,
        }
    }
    pub fn draft(&self) -> Draft {
        Draft {
            body: self.text.clone(),
            caret: self.caret,
            ..Draft::default()
        }
    }
}

pub(super) struct Item {
    pub entry: Entry,
    pub found: Match,
}

#[derive(Default)]
pub(super) struct Listing {
    /// The draft the plus opened the list over. It lasts until the draft
    /// changes: typing is writing the message again.
    plus: Option<Base>,
    /// The draft on which Escape put a typed list away.
    dismissed: Option<String>,
    /// The draft as it was last looked at.
    seen: String,
    /// What the rows answer: whether the plus asked, and the typed word.
    key: Option<(bool, String)>,
    pub items: Vec<Item>,
    /// What the draft becomes once a command is chosen, and where the word
    /// typed for it ends.
    base: Base,
    end: usize,
    /// More than one command is called what was typed, so none is chosen
    /// until the person says which.
    same: bool,
    pub selected: Option<usize>,
    /// The person chose the row, rather than the first one being it.
    moved: bool,
    pressed: Option<Press>,
    /// A reader moved to the bot's name in the hint, which the next Enter
    /// presses.
    held: bool,
    scroll: i32,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Press {
    Row(usize),
    /// The plus, while the list it opened is out.
    Plus,
    /// The bot's name in the hint.
    Bot,
    /// The hint, or the list between its rows.
    Card,
}

enum Line {
    Caption(Group),
    Row(usize),
}

/// Where the list's parts are: rectangles in whole pixels, the rest in
/// hundredths.
struct Laid {
    card: Rect,
    top: i32,
    /// The rows' own window, which scrolls.
    view: Rect,
    from: i32,
    high: i32,
    row: i32,
    keys: Option<i32>,
}

impl Listing {
    fn query(&self) -> &str {
        self.key.as_ref().map_or("", |(_, query)| query)
    }
    /// Nothing is offered any more.
    fn shut(&mut self) {
        self.key = None;
        self.plus = None;
        self.items.clear();
        self.pressed = None;
        self.selected = None;
        self.moved = false;
    }
    /// The words of a field just come to open no list by themselves.
    pub fn enter(&mut self, text: String) {
        self.shut();
        self.dismissed = Some(text.clone());
        self.seen = text;
    }
    /// The words were put there for the person, not typed.
    fn written(&mut self, text: &str) {
        self.shut();
        self.dismissed = None;
        self.seen = text.to_owned();
    }
    /// Whether the plus opened what is out.
    pub fn by_plus(&self) -> bool {
        self.plus.is_some()
    }
    /// Keeps the rows that answer `query`, best first; unfiltered they stay
    /// in their groups.
    fn fill(&mut self, query: &str, base: Base, end: usize, entries: Vec<Entry>) {
        let answers = |entry: Entry| {
            let found = matching::matched(query, &entry.name, &entry.alias)?;
            Some(Item { entry, found })
        };
        let items = entries.into_iter().filter_map(answers).collect();
        let before = std::mem::replace(&mut self.items, items);
        if !query.is_empty() {
            self.items.sort_by_key(|item| item.found.rank);
        }
        if let Some(Press::Row(i)) = self.pressed {
            // Other commands came around it; a press stays with its own.
            let held = before.get(i).map(|item| &item.entry);
            let same = |item: &Item| held.is_some_and(|held| held.same(&item.entry));
            self.pressed = self.items.iter().position(same).map(Press::Row);
        }
        let named = |item: &&Item| matching::names(query, &item.entry.name, &item.entry.alias);
        self.same = !query.is_empty() && self.items.iter().filter(named).count() > 1;
        (self.base, self.end) = (base, end);
        let plus = self.plus.is_some();
        if !matches!(&self.key, Some((p, q)) if *p == plus && q == query) {
            self.key = Some((plus, query.to_owned()));
            self.moved = false;
            self.scroll = 0;
            self.pressed = None;
        }
        let last = self.items.len().checked_sub(1);
        self.selected = if self.moved {
            self.selected.zip(last).map(|(i, last)| i.min(last))
        } else if self.same {
            None
        } else {
            let ready = |item: &Item| item.entry.blocked.is_none();
            last.map(|_| self.items.iter().position(ready).unwrap_or(0))
        };
    }
    /// The rows and the captions over their groups, each with its top in
    /// hundredths of a pixel.
    fn lines(&self, row: i32) -> (Vec<(Line, i32)>, i32) {
        let mut lines = Vec::with_capacity(self.items.len() + 4);
        let (mut y, mut group) = (0, None);
        for (i, item) in self.items.iter().enumerate() {
            if self.query().is_empty() && group != Some(item.entry.group) {
                group = Some(item.entry.group);
                lines.push((Line::Caption(item.entry.group), y));
                y += CAPTION;
            }
            lines.push((Line::Row(i), y));
            y += row;
        }
        (lines, y)
    }
    fn same_words(&self) -> String {
        let name = format!("/{}", self.query());
        tr_fmt!(
            "Więcej niż jedna komenda nazywa się {name}. Wybierz tę, o którą chodzi.",
            "More than one command is called {name}. Pick the one you mean.",
            "Mehr als ein Befehl heißt {name}. Wählen Sie den gemeinten aus."
        )
    }
    /// The list over the box `over` in a window `high` tall. A window too
    /// low for it keeps the list's top in sight, and its rows scroll.
    fn lay(&self, over: Rect, high: u32, touch: bool) -> Laid {
        let wide = over.width.saturating_sub(2).min(WIDE);
        let row = if touch { 4800 } else { 4200 };
        let head = if self.query().is_empty() { 0 } else { CAPTION };
        let same = if self.same {
            let space = wide.saturating_sub(30);
            1000 + SMALL * Face::new(12, 400).line_count(&self.same_words(), space) as i32
        } else {
            0
        };
        let foot = if touch {
            0
        } else {
            let lines = key_lines(wide.saturating_sub(30));
            400 + 100 + 800 + KEYS * lines + 400 * (lines - 1) + 600
        };
        let edge = 100 * (PAD + 1);
        let around = 2 * edge + head + same + foot;
        let bottom = over.y - 7;
        let most = 100 * HIGH.min(high as i32 - 160).min(bottom - 4);
        let tall = (self.lines(row).1 + around).min(most.max(around + row));
        let top = 100 * bottom - tall;
        let from = top + edge + head + same;
        let end = 100 * bottom - edge - foot;
        let slab = |x: i32, from: i32, end: i32, wide: u32| {
            Rect::new(x, px(from), wide, (px(end) - px(from)).max(0) as u32)
        };
        let (x, inner) = (over.x + 1, wide.saturating_sub(2 * (PAD as u32 + 1)));
        Laid {
            card: slab(x, top, 100 * bottom, wide),
            top,
            view: slab(x + 1 + PAD, from, end, inner),
            from,
            high: end - from,
            row,
            keys: (!touch).then_some(end),
        }
    }
    fn max(&self, laid: &Laid) -> i32 {
        px(self.lines(laid.row).1 - laid.high).max(0)
    }
    fn at(&self, laid: &Laid, (x, y): (i32, i32)) -> Option<usize> {
        if !laid.view.contains(x, y) {
            return None;
        }
        let y = 100 * (y + self.scroll.min(self.max(laid))) + 50 - laid.from;
        self.lines(laid.row).0.into_iter().find_map(|(line, top)| {
            let Line::Row(i) = line else { return None };
            (top..top + laid.row).contains(&y).then_some(i)
        })
    }
    /// The row whose top is `top` on the window, `wide` pixels wide.
    fn row_rect(&self, laid: &Laid, top: i32, wide: u32) -> Rect {
        let top = laid.from + top - 100 * self.scroll.min(self.max(laid));
        let y = px(top);
        Rect::new(laid.view.x, y, wide, (px(top + laid.row) - y) as u32)
    }
    /// Chooses a row, which always comes into sight.
    fn select(&mut self, laid: &Laid, i: usize) {
        self.selected = Some(i);
        self.moved = true;
        let lines = self.lines(laid.row).0;
        let top = lines
            .iter()
            .find_map(|(line, top)| matches!(line, Line::Row(n) if *n == i).then_some(*top));
        let top = top.unwrap_or(0);
        let low = px(top + laid.row - laid.high);
        self.scroll = self.scroll.min(px(top)).max(low).clamp(0, self.max(laid));
    }
    /// Adds to a row's node that it cannot be used now, and to the chosen
    /// one's what the hint says.
    pub fn tell(&self, node: &mut Node, i: usize) {
        let entry = &self.items[i].entry;
        if entry.blocked.is_some() {
            node.set_disabled();
        }
        if self.selected == Some(i) {
            node.set_description(hint_words(entry));
        }
    }
    /// The next row or the one before, round the ends.
    fn step(&mut self, laid: &Laid, down: bool) {
        let n = self.items.len();
        let next = match (self.selected, down) {
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
            (None, true) => 0,
            (None, false) => n - 1,
        };
        self.select(laid, next)
    }
}

/// The keys the list answers to, each with what it does.
fn keys() -> [(&'static [&'static str], &'static str); 4] {
    [
        (&["↑", "↓"], web!("composer.commands.keySelect")),
        (&["Enter"], web!("composer.commands.keyUse")),
        (&["Tab"], web!("composer.commands.keyComplete")),
        (&["Esc"], web!("composer.commands.keyClose")),
    ]
}
const LEGEND: Face = Face::new(12, 400);
const CAP: Face = Face::new(11, 400);
/// A cap with 6 px on both sides of its letters, in 64ths of a pixel.
fn cap_width(cap: &str) -> i32 {
    wide(CAP, cap) + 12 * 64
}
/// Where each of the keys starts in its line, in 64ths of a pixel, and the
/// line it is on: `.keys` wraps with 14 px between its entries.
fn key_places(space: u32) -> [(i32, i32); 4] {
    let (mut line, mut x) = (0, 0);
    keys().map(|(caps, does)| {
        let caps: i32 = caps.iter().map(|cap| cap_width(cap) + 3 * 64).sum();
        let w = caps + wide(LEGEND, &format!(" {does}"));
        if x > 0 && x + w > 64 * space as i32 {
            (line, x) = (line + 1, 0);
        }
        let at = (x, line);
        x += w + 14 * 64;
        at
    })
}
fn key_lines(space: u32) -> i32 {
    key_places(space)[3].1 + 1
}

/// A name after its slash, with the part that answered in the accent.
/// Gives how wide it is, in 64ths of a pixel, as `x` is.
fn name_line(
    s: &mut Surface,
    (x, y): (i32, LineBox),
    name: &str,
    mark: &std::ops::Range<usize>,
    size: u32,
    (ink, plain): (Color, u16),
) -> i32 {
    let bold = Face::new(size, 650);
    let plain = Face::new(size, plain);
    let mut end = x;
    let (before, found) = name[..mark.end].split_at(mark.start);
    let (mut start, rest) = (format!("/{before}"), &name[mark.end..]);
    // Nothing marked, so the name is one run of text.
    let rest = if found.is_empty() {
        start += rest;
        ""
    } else {
        rest
    };
    for (text, face, color) in [
        (start.as_str(), plain, ink),
        (found, bold, LILAC),
        (rest, plain, ink),
    ] {
        face.draw_run(s, end.into(), y, text, color);
        end += wide(face, text);
    }
    end - x
}
/// The tile a command's icon stands on.
pub(super) fn icon_tile(s: &mut Surface, r: Rect, name: &str, ground: Color, ink: Color) {
    s.rounded(r, 6, ground);
    if name == "GIF" {
        let face = Face::new(10, 700).tracking(10);
        let x = 64 * r.x + (64 * r.width as i32 - wide(face, name)) / 2;
        return face.draw_run(s, x.into(), face.line(r.y, r.height), name, ink);
    }
    let size = if name == "textFormat" { 18 } else { 16 };
    let inset = (r.width as i32 - size) / 2;
    icon(s, name, r.x + inset, r.y + inset, size as u32, ink)
}

impl Item {
    /// The row read out, part by part as it is drawn.
    fn spoken(&self) -> String {
        let entry = &self.entry;
        let mut words = vec![format!("/{}", entry.name)];
        if self.found.alias {
            words.push(format!("/{}", entry.alias));
        }
        words.push(entry.summary.to_string());
        if !entry.args.is_empty() {
            let labels: Vec<_> = entry.args.iter().map(|arg| arg.label.as_ref()).collect();
            words.push(labels.join(", "));
        }
        words.extend(entry.owner());
        words.join(" ")
    }
    /// `top` and `high` are the row's in hundredths of a pixel. The chosen
    /// row gives its icon `on`, the soft accent, for a ground.
    fn paint(&self, s: &mut Surface, r: Rect, (top, high): (i32, i32), on: Option<Color>) {
        if on.is_some() {
            s.rounded(r, 10, OVER)
        }
        let entry = &self.entry;
        let tile = Rect::new(r.x + 10, px(top + (high - 2800) / 2), 28, 28);
        let (ground, ink) = on.map_or((OVER, BODY), |soft| (soft, LILAC));
        icon_tile(s, tile, entry.icon, ground, ink);
        let mut x = 64 * (tile.x + 38);
        let small = Face::new(12, 400);
        let own = if self.found.alias {
            0..0
        } else {
            self.found.mark.clone()
        };
        let line = |size| middle(size, top, high);
        x += name_line(s, (x, line(14)), &entry.name, &own, 14, (INK, 550)) + 640;
        if self.found.alias {
            let mark = &self.found.mark;
            x += name_line(s, (x, line(12)), &entry.alias, mark, 12, (DIM, 400)) + 640;
        }
        let mut end = 64 * (r.x + r.width as i32 - 10);
        let mut right = |s: &mut Surface, text: &str| {
            end -= wide(small, text);
            small.draw_run(s, end.into(), line(12), text, DIM);
            end -= 640;
        };
        if let Some(owner) = entry.owner() {
            right(s, &shell::ellipsize_face(&owner, small, 168))
        }
        if !entry.args.is_empty() {
            let labels: Vec<_> = entry.args.iter().map(|arg| arg.label.as_ref()).collect();
            right(s, &labels.join(", "))
        }
        let face = Face::new(13, 400);
        let room = across(end - x).max(0) as u32;
        let summary = shell::ellipsize_face(&entry.summary, face, room);
        face.draw_run(s, x.into(), line(13), &summary, DIM);
    }
}

/// A run of text in a [`Flow`].
struct Text {
    /// In 64ths of a pixel.
    left: i32,
    /// The line it stands on: its size, and its height and its top in
    /// hundredths of a pixel.
    line: (u32, u32, i32),
    text: String,
    face: Face,
    color: Color,
}
/// Text laid out in a card, line by line down from its top.
#[derive(Default)]
pub(super) struct Flow {
    texts: Vec<Text>,
    /// Source code on its own ground.
    codes: Vec<(i32, i32, String)>,
    rules: Vec<i32>,
    /// The bot's name, which is a button, and its top.
    bot: Option<(String, i32)>,
    /// In hundredths of a pixel, as every height here.
    y: i32,
}
impl Flow {
    /// `gap` between what is laid out so far and what comes.
    pub fn gap(&mut self, gap: i32) {
        self.y += gap * 100
    }
    fn put(&mut self, left: i32, line: (u32, u32, i32), text: &str, face: Face, color: Color) {
        self.texts.push(Text {
            left,
            line,
            text: text.to_owned(),
            face,
            color,
        })
    }
    /// A paragraph at a line-height of 1.5, `left` in 64ths of a pixel.
    pub fn text(&mut self, left: i32, space: u32, text: &str, face: Face, color: Color) {
        let line = 150 * face.size();
        for part in face.wrap(text, space) {
            self.put(left, (face.size(), line, self.y), part, face, color);
            self.y += line as i32;
        }
    }
    /// `.syntax`: a name at 15/650 and what comes with it at 13/450 on its
    /// baseline, 8 px apart and 4 px between the lines it wraps to.
    pub fn syntax<'a>(&mut self, space: u32, name: &str, with: impl Iterator<Item = &'a str>) {
        let (title, face) = (Face::new(15, 650), Face::new(13, 450));
        let name = shell::ellipsize_face(name, title, space);
        let mut line = (15, 150 * 15, self.y);
        let mut x = wide(title, &name) + 8 * 64;
        self.put(0, line, &name, title, INK);
        self.y += line.1 as i32;
        for text in with {
            let long = wide(face, text);
            if x > 0 && x + long > 64 * space as i32 {
                self.gap(4);
                line = (13, 150 * 13, self.y);
                self.y += line.1 as i32;
                x = 0;
            }
            self.put(x, line, text, face, DIM);
            x += long + 8 * 64;
        }
    }
    /// `.botCard`.
    fn bot(&mut self, words: String) {
        self.bot = Some((words, self.y));
        self.y += BotName::HIGH;
    }
    /// `.example`: under a rule, the words and the command as typed.
    fn example(&mut self, space: u32, code: &str) {
        let face = Face::new(12, 400);
        self.rules.push(self.y);
        self.y += 1100;
        let words = web!("composer.commands.forExample");
        self.put(0, (12, 1800, self.y), words, face, DIM);
        let mut x = across(wide(face, &format!("{words} ")));
        let mut line = String::new();
        for word in crate::lines::words(code) {
            let long = mono::width(line.trim_end(), 12) + mono::width(word, 12);
            if !line.is_empty() && x + long as i32 + 12 > space as i32 {
                self.codes.push((x, self.y, std::mem::take(&mut line)));
                self.y += 1800;
                x = 0;
            }
            line += word;
        }
        self.codes.push((x, self.y, line));
        self.y += 1800;
    }
}

/// `.hint`: a card with 14 px over and under what it says and 16 beside it.
pub(super) struct Hint {
    pub rect: Rect,
    /// In hundredths of a pixel.
    top: i32,
    flow: Flow,
}
impl Hint {
    pub fn new(x: i32, top: i32, wide: u32, flow: Flow) -> Self {
        let mut hint = Self {
            rect: Rect::new(x, 0, wide, 0),
            top,
            flow,
        };
        hint.move_to(top);
        hint
    }
    /// How tall a card with `flow` in it is, in hundredths of a pixel.
    pub const fn high(flow: &Flow) -> i32 {
        flow.y + 3000
    }
    fn move_to(&mut self, top: i32) {
        self.top = top;
        self.rect.y = px(top);
        self.rect.height = (px(top + Self::high(&self.flow)) - self.rect.y) as u32;
    }
    /// The bot's name, where the command is a bot's.
    fn bot(&self) -> Option<BotName> {
        let (words, y) = self.flow.bot.as_ref()?;
        let (x, top) = (64 * (self.rect.x + 17), self.top + 1500 + y);
        Some(BotName::at(words.clone(), x, top))
    }
    pub fn paint(&self, s: &mut Surface, scene: &ChatScene) {
        let (tones, flow) = (&scene.appearance.tones, &self.flow);
        floating(s, tones, self.rect);
        let (x, top) = (self.rect.x + 17, self.top + 1500);
        for y in &flow.rules {
            let wide = self.rect.width.saturating_sub(34);
            s.border_start(Rect::new(x, px(top + y), wide, 1), tones.line_subtle)
        }
        for (left, y, code) in &flow.codes {
            let code = code.trim_end();
            let r = Rect::new(x + left, px(top + y), mono::width(code, 12) + 12, 18);
            s.rounded(r, 5, OVER);
            let line = LineBox::centred(12, r.y, r.height);
            mono::draw(s, r.x + 6, line, code, 12, BODY);
        }
        for t in &flow.texts {
            let (size, line, y) = t.line;
            let line = LineBox::below(size, line, 0, top + y);
            let x = i64::from(64 * x + t.left);
            t.face.draw_run(s, x, line, &t.text, t.color)
        }
        if let Some(name) = self.bot() {
            scene.paint_command_bot(s, &name, false)
        }
    }
}
/// What a command does, what it takes, an example and where it works.
fn hint(entry: &Entry, warn: Color) -> Flow {
    let space = HINT - 34;
    let mut flow = Flow::default();
    let (plain, small) = (Face::new(13, 400), Face::new(12, 400));
    let labels = entry.args.iter().map(|arg| arg.label.as_ref());
    flow.syntax(space, &format!("/{}", entry.name), labels);
    flow.gap(10);
    flow.text(0, space, &entry.detail, plain, BODY);
    if let Some(words) = BotName::words(entry, space) {
        flow.gap(10);
        flow.bot(words);
    }
    for (i, arg) in entry.args.iter().enumerate() {
        flow.gap(if i == 0 { 10 } else { 6 });
        let title = Face::new(13, 550);
        let top = flow.y;
        flow.text(0, space, &arg.label, title, INK);
        let under = std::mem::replace(&mut flow.y, top);
        let x = wide(title, &arg.label) + 10 * 64;
        let words = arg.about();
        let room = (64 * space as i32 - x).max(0) as u32 / 64;
        flow.text(x, room, &words, plain, DIM);
        flow.y = flow.y.max(under);
    }
    if let Some(example) = entry.example {
        flow.gap(10);
        flow.example(space, example);
    }
    flow.gap(10);
    flow.text(0, space, &entry.place, small, DIM);
    if let Some(why) = entry.blocked {
        flow.gap(10);
        flow.text(0, space, why, small, warn);
    }
    flow
}
/// The hint read out, which a reader has whether it is drawn or not.
fn hint_words(entry: &Entry) -> String {
    let mut words = vec![format!("/{}", entry.name)];
    words.extend(entry.args.iter().map(|arg| arg.label.to_string()));
    words.push(entry.detail.to_string());
    let args = entry.args.iter();
    words.extend(args.map(|arg| format!("{} {}", arg.label, arg.about())));
    if let Some(example) = entry.example {
        words.push(format!(
            "{} {example}",
            web!("composer.commands.forExample")
        ));
    }
    words.push(entry.place.to_string());
    words.extend(entry.blocked.map(str::to_owned));
    words.join(" ")
}

/// How a row is chosen: Tab completes a command that takes nothing, where
/// Enter and a press run it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    Use,
    Complete,
}

impl ChatScene {
    /// The command list stands over the field.
    pub(super) fn choosing(&self) -> bool {
        let p = &self.suggestions;
        !p.list.items.is_empty() && p.active.is_none() && self.in_place()
    }
    /// The plus opened the list or the sheet, and closes it again.
    pub(crate) fn plus_open(&self) -> bool {
        self.command_sheet().is_some() || self.suggestions.list.by_plus() && self.choosing()
    }
    /// The word of a command is all `draft` holds while the list follows
    /// it, so it wears the list's accent.
    pub(crate) fn typed_command(&self, draft: &Draft) -> bool {
        let list = &self.suggestions.list;
        let whole = draft.body.len() == list.end && !list.by_plus();
        whole
            && self.choosing()
            && self
                .listed()
                .is_some_and(|field| std::ptr::eq(field, draft))
    }
    fn list_laid(&self) -> Laid {
        let (over, high) = (self.field_box(), self.geometry.h);
        self.suggestions.list.lay(over, high, self.shell.coarse)
    }
    /// The hint, where the box has room for it beside the list: at the
    /// chosen row, within the list's height.
    fn hint_laid(&self, laid: &Laid) -> Option<Hint> {
        let list = &self.suggestions.list;
        let entry = &list.items.get(list.selected?)?.entry;
        if self.field_box().width < ROOM_FOR_HINT + 2 {
            return None;
        }
        let flow = hint(entry, self.appearance.tones.warn_text);
        let card = laid.card;
        let bottom = card.y + card.height as i32;
        let high = Hint::high(&flow);
        let lines = list.lines(laid.row).0;
        let row = lines.iter().find_map(|(line, top)| {
            matches!(line, Line::Row(i) if Some(*i) == list.selected).then_some(*top)
        })?;
        // It hangs off the list's lower edge and is moved up to the row.
        let room = 100 * (px(100 * bottom - laid.top) - px(high)).max(0);
        let row = laid.from + row - 100 * list.scroll.min(list.max(laid)) - laid.top;
        let top = 100 * bottom - high - (room - row.clamp(0, room));
        let x = card.x + card.width as i32 + GAP;
        Some(Hint::new(x, top.max(400), HINT, flow))
    }
    /// The chosen command, where the hint shows its bot's name.
    pub(super) fn hinted_bot(&self) -> Option<(&Entry, Rect)> {
        let list = &self.suggestions.list;
        let entry = &list.items.get(list.selected?)?.entry;
        let at = self.hint_laid(&self.list_laid())?.bot()?.rect();
        Some((entry, at))
    }
    /// What the list and its hint cover.
    pub(super) fn list_rect(&self) -> Rect {
        let laid = self.list_laid();
        match self.hint_laid(&laid) {
            Some(Hint { rect: hint, .. }) => {
                let y = hint.y.min(laid.card.y);
                let right = hint.x + hint.width as i32;
                let bottom = laid.card.y + laid.card.height as i32;
                let x = laid.card.x;
                Rect::new(x, y, (right - x) as u32, (bottom - y) as u32)
            }
            None => laid.card,
        }
    }
    /// The rows' window with every row's place in sight and its words, for a
    /// reader, who is told when a name is not enough to choose by.
    pub(super) fn spoken_commands(
        &self,
        tree: &mut Snapshot,
    ) -> (Rect, Vec<(Option<Rect>, String)>) {
        let (list, laid) = (&self.suggestions.list, self.list_laid());
        if list.same {
            tree.live(Told::Commands, list.same_words(), Live::Polite);
        }
        let view = laid.view;
        let row = |(line, top): (Line, i32)| {
            let Line::Row(i) = line else { return None };
            let r = list.row_rect(&laid, top, view.width);
            Some((r.intersection(view), list.items[i].spoken()))
        };
        let rows = list.lines(laid.row).0.into_iter().filter_map(row);
        (view, rows.collect())
    }
    /// A reader moved to the bot's name in the hint.
    pub(super) fn point_hinted_bot(&mut self) -> bool {
        self.suggestions.list.held = self.hinted_bot().is_some();
        self.suggestions.list.held
    }
    /// A reader's choice of a row.
    pub(super) fn point_command(&mut self, i: usize) -> bool {
        let laid = self.list_laid();
        let there = i < self.suggestions.list.items.len();
        if there {
            self.suggestions.list.select(&laid, i);
        }
        there
    }
    pub(super) fn row_at(&self, at: (i32, i32)) -> Option<usize> {
        self.suggestions.list.at(&self.list_laid(), at)
    }
    /// Opens, narrows or closes the list once the words or the caret have
    /// changed, and takes up a command whose whole name a space follows.
    pub(super) fn follow_commands(&mut self) {
        if self.commanding() || !self.preedit.is_empty() {
            return;
        }
        let Some(draft) = self.live.as_ref().and_then(|_| self.listed()) else {
            return self.suggestions.list.shut();
        };
        let (text, caret) = (draft.body.as_str(), draft.selection().start);
        let list = &self.suggestions.list;
        let changed = list.seen != text;
        if changed && caret == text.len() {
            // Escape on the word said it is text: the space after it is
            // just a space.
            let word = text.strip_suffix(' ');
            let kept = word.is_some() && list.dismissed.as_deref() == word;
            if !kept && let Some(entry) = word.and_then(|word| self.whole_name(word)) {
                return self.begin(entry, Base::default(), true);
            }
        }
        let text = changed.then(|| text.to_owned());
        let list = &mut self.suggestions.list;
        if let Some(text) = text {
            list.seen = text;
            list.dismissed = None;
            list.plus = None;
        }
        let (query, base, end) = if let Some(base) = &list.plus {
            (String::new(), base.clone(), 0)
        } else if list.dismissed.is_none()
            && let Some((query, end)) = matching::slash(&list.seen, caret)
        {
            let rest = &list.seen[end..];
            let rest = rest.strip_prefix(char::is_whitespace).unwrap_or(rest);
            let base = Base {
                text: rest.to_owned(),
                caret: 0,
            };
            (query.to_owned(), base, end)
        } else {
            return list.shut();
        };
        let fresh = list.key.is_none();
        let entries = self.all_offered(&base.text);
        self.suggestions.list.fill(&query, base, end, entries);
        self.ask_for_bots(fresh);
    }
    /// Reads the channel's bot commands each time a list opens. The ones
    /// read before stand meanwhile.
    pub(super) fn ask_for_bots(&mut self, fresh: bool) {
        let p = &mut self.suggestions;
        let elsewhere = p.request.is_none_or(|(room, _)| room != self.active);
        let without = self.social.open || self.panel.reading();
        if without || self.action.is_some() || !(fresh || elsewhere) {
            return;
        }
        if elsewhere {
            p.bots.clear();
        }
        p.generation = p.generation.wrapping_add(1);
        p.request = Some((self.active, p.generation));
        self.action = Some(Action::Chat(self.active, Op::SuggestCommands(p.generation)));
    }
    /// The one command `word`, a slash and a name, calls whole and that has
    /// something to be told. A name that more than one command answers to
    /// waits for the person to pick.
    fn whole_name(&self, word: &str) -> Option<Entry> {
        let word = word.strip_prefix('/')?;
        if word.is_empty() || word.contains(char::is_whitespace) {
            return None;
        }
        let mut called = self.all_offered("");
        called.retain(|entry| matching::names(word, &entry.name, &entry.alias));
        let entry = called.pop().filter(|_| called.is_empty())?;
        (!entry.args.is_empty() && entry.blocked.is_none()).then_some(entry)
    }
    /// The plus beside the field: the list over it, or the sheet where the
    /// row is the phone's; pressed again, it puts them away.
    pub(crate) fn open_commands(&mut self) {
        if self.live.is_none() || self.wordless() {
            return;
        }
        self.enter_keys();
        self.preedit.clear();
        self.enter_field();
        if let Some(active) = self.suggestions.active.take() {
            let base = self.as_held(active.into_base());
            self.write_draft(&base);
        }
        let Some(draft) = self.listed() else {
            return;
        };
        let base = Base::of(draft);
        self.shell.format = false;
        let phone = self.phone_row();
        let list = &mut self.suggestions.list;
        if phone {
            // The sheet's search takes the keys, and the words under it
            // open no list of their own.
            list.enter(base.text.clone());
            return self.open_sheet(base);
        }
        list.written(&base.text);
        list.plus = Some(base);
        self.follow_commands();
    }
    /// The open composer's row is the phone's: what it has no button for is
    /// in the sheet.
    pub(crate) fn phone_row(&self) -> bool {
        self.compact_composer(&self.geometry) || self.social.open && self.talk_narrow()
    }
    /// The draft `base` as its field has it now. A message that was on its
    /// way when the command was chosen may have taken its words since.
    pub(super) fn as_held(&self, base: Base) -> Base {
        match self.desk_draft() {
            Some(draft) if draft.body != base.text => Base::of(draft),
            _ => base,
        }
    }
    /// Writes the open field's draft, as a command leaves it.
    pub(super) fn write_draft(&mut self, base: &Base) {
        let p = &mut self.suggestions;
        p.name = None;
        p.dismissed = false;
        p.people = People::default();
        p.list.written(&base.text);
        self.preedit.clear();
        self.write_desk(base.draft());
    }
    /// Puts the list away; a typed one stays away until the draft changes.
    fn close_list(&mut self) {
        let list = &mut self.suggestions.list;
        if !list.by_plus() {
            list.dismissed = Some(list.seen.clone());
        }
        list.shut();
    }
    fn choose_command(&mut self, i: usize, how: How) {
        let list = &self.suggestions.list;
        let Some(item) = list.items.get(i) else {
            return;
        };
        if item.entry.blocked.is_some() {
            return;
        }
        let (entry, base) = (item.entry.clone(), list.base.clone());
        let typed = !list.by_plus();
        let base = if typed { base } else { self.as_held(base) };
        if !entry.args.is_empty() {
            return self.begin(entry, base, typed);
        }
        if how == How::Complete && typed {
            let name = format!("/{}", entry.name);
            let caret = name.len();
            let text = name + &list.seen[list.end..];
            return self.write_draft(&Base { text, caret });
        }
        // A bot's stays until the server has taken it.
        if !matches!(entry.what, What::Bot(_)) {
            self.close_list();
        }
        self.run_command(&entry.what, &[], base);
    }
    /// The list's keys, its rows and the wheel over it.
    pub(super) fn command_list_event(&mut self, event: &Event, now: u64) -> bool {
        if !self.choosing() {
            return false;
        }
        let laid = self.list_laid();
        let over = self.list_pointer();
        let row = |scene: &Self| over.and_then(|at| scene.suggestions.list.at(&laid, at));
        let hint = self.hint_laid(&laid).map(|hint| hint.rect);
        let covers = |x: i32, y: i32| {
            laid.card.contains(x, y) || hint.is_some_and(|hint| hint.contains(x, y))
        };
        let inside = over.is_some_and(|(x, y)| covers(x, y));
        let plus = self.suggestions.list.by_plus();
        let held = std::mem::take(&mut self.suggestions.list.held);
        match event {
            Event::Key(Key::Enter | Key::Submit) if held => self.press_command_bot(),
            Event::Key(Key::Escape) => self.close_list(),
            Event::Key(Key::Up) => self.suggestions.list.step(&laid, false),
            Event::Key(Key::Down) => self.suggestions.list.step(&laid, true),
            Event::Key(Key::Enter | Key::Submit) => {
                if let Some(i) = self.suggestions.list.selected {
                    self.choose_command(i, How::Use)
                }
            }
            Event::Tab { reverse: false } => {
                if let Some(i) = self.suggestions.list.selected {
                    self.choose_command(i, How::Complete)
                }
            }
            Event::Move(x, y) if covers(*x, *y) && self.focus.pressed.is_none() => {
                if !inside {
                    self.leave_below(now);
                }
                let list = &mut self.suggestions.list;
                if let Some(i) = list.at(&laid, (*x, *y))
                    && list.selected != Some(i)
                {
                    list.select(&laid, i);
                }
                self.pointer = Some((*x, *y));
            }
            Event::Scroll(delta) if inside => {
                let list = &mut self.suggestions.list;
                let to = i64::from(list.scroll).saturating_add(*delta);
                list.scroll = to.clamp(0, list.max(&laid).into()) as i32;
            }
            Event::Down if inside => {
                let press = if self.over_command_bot() {
                    Press::Bot
                } else {
                    row(self).map_or(Press::Card, Press::Row)
                };
                self.suggestions.list.pressed = Some(press);
            }
            Event::Down if plus => {
                let on = |r: Rect| over.is_some_and(|(x, y)| r.contains(x, y));
                if on(self.plus_rect()) {
                    self.suggestions.list.pressed = Some(Press::Plus);
                    return true;
                }
                if !on(self.field_box()) {
                    self.close_list();
                }
                return false;
            }
            Event::Up if self.suggestions.list.pressed.is_some() => {
                let on = |r: Rect| over.is_some_and(|(x, y)| r.contains(x, y));
                match self.suggestions.list.pressed.take() {
                    Some(Press::Row(i)) if row(self) == Some(i) => self.choose_command(i, How::Use),
                    Some(Press::Plus) if on(self.plus_rect()) => self.close_list(),
                    Some(Press::Bot) if self.over_command_bot() => self.press_command_bot(),
                    _ => {}
                }
            }
            Event::Secondary if inside => {}
            _ => return false,
        }
        true
    }
    pub(super) fn paint_list(&self, s: &mut Surface) {
        let list = &self.suggestions.list;
        let laid = self.list_laid();
        if let Some(mut hint) = self.hint_laid(&laid) {
            let i = list.selected.unwrap_or(0);
            let name = &list.items[i].entry.name;
            let id = (name.as_ref(), i);
            let y = hint.top as f32;
            let y = s.ease("command.hint.y", id, y, FAST.calm(Calm::None));
            hint.move_to(y.round() as i32);
            let pose = s.play("command.hint", id, &SLIDE);
            s.group(pose, hint.rect, |s| hint.paint(s, self));
        }
        let pose = s.play("commands.in", (), &RISE.calm(Calm::None));
        s.group(pose, laid.card, |s| self.paint_card_of(s, &laid))
    }
    fn paint_card_of(&self, s: &mut Surface, laid: &Laid) {
        let list = &self.suggestions.list;
        let tones = &self.appearance.tones;
        let (card, view) = (laid.card, laid.view);
        floating(s, tones, card);
        let caption = Face::new(12, 600);
        let small = Face::new(12, 400);
        let mut y = laid.top + 100 * (PAD + 1);
        let line = |top| LineBox::below(12, SMALL as u32, 0, top);
        if !list.query().is_empty() {
            let words = web!("composer.commands.list");
            let top = line(y + 800);
            caption.draw(s, view.x + 10, top, words, DIM);
            let x = 64 * (view.x + 16) + wide(caption, words);
            small.draw_run(s, x.into(), top, &list.items.len().to_string(), DIM);
            y += CAPTION;
        }
        if list.same {
            let words = list.same_words();
            for (i, part) in small
                .wrap(&words, view.width.saturating_sub(20))
                .enumerate()
            {
                let top = line(y + 400 + SMALL * i as i32);
                small.draw(s, view.x + 10, top, part, tones.warn_text)
            }
        }
        let max = list.max(laid);
        let scroll = list.scroll.min(max);
        let room = view.width.saturating_sub(if max > 0 { BAR } else { 0 });
        s.with_clip(view, |s| {
            for (part, top) in list.lines(laid.row).0 {
                let r = list.row_rect(laid, top, room);
                if r.intersection(view).is_none() {
                    continue;
                }
                let top = laid.from + top - 100 * scroll;
                match part {
                    Line::Caption(group) => {
                        caption.draw(s, view.x + 10, line(top + 800), group.caption(), DIM)
                    }
                    Line::Row(i) => {
                        let (item, at) = (&list.items[i], (top, laid.row));
                        let on = (list.selected == Some(i)).then_some(tones.accent_soft);
                        if item.entry.blocked.is_some() {
                            s.group(Pose::faded(0.5), r, |s| item.paint(s, r, at, on))
                        } else {
                            item.paint(s, r, at, on)
                        }
                    }
                }
            }
        });
        scroll_mark(s, view, max + view.height as i32, scroll);
        if let Some(y) = laid.keys {
            paint_keys(s, tones, (view.x, y + 400), view.width)
        }
    }
    /// What lies under a list lets go of the pointer.
    pub(super) fn leave_below(&mut self, now: u64) {
        if self.social.open {
            return self.dm_pointer_left();
        }
        self.channel_panel_event(&Event::Leave, now);
        self.focus.hovered = None;
    }
}
/// The keys under the list, their rule `top` hundredths of a pixel down.
fn paint_keys(s: &mut Surface, tones: &crate::appearance::Tones, (x, top): (i32, i32), width: u32) {
    s.border_start(Rect::new(x, px(top), width, 1), tones.line_subtle);
    let places = key_places(width.saturating_sub(20));
    for ((caps, does), (left, line)) in keys().into_iter().zip(places) {
        let top = top + 900 + (KEYS + 400) * line;
        let words = LineBox::below(12, SMALL as u32, 0, top);
        // A cap is as tall as its letters, with 2 px over and under them.
        let (y, bottom) = (px(top + 100), px(top + 1900));
        let mut at = 64 * (x + 10) + left;
        for cap in caps {
            let end = at + cap_width(cap);
            let (from, wide) = (across(at), (across(end) - across(at)) as u32);
            let key = Rect::new(from, y, wide, (bottom - y) as u32);
            s.rounded(key, 4, tones.surface_pop);
            s.border(key, 4, 1, LINE);
            CAP.draw_run(s, i64::from(at + 6 * 64), words, cap, BODY);
            at = end + 3 * 64;
        }
        LEGEND.draw_run(s, at.into(), words, &format!(" {does}"), DIM);
    }
}
