//! The commands over the field, with the hint for the chosen one beside
//! them: the web's `CommandList` with `useComposerCommands`. The list opens
//! from the plus, or by itself while a slash that opens the draft is
//! followed by the word under the caret. The keys stay in the field.
use super::matching::Match;
use super::people::{RISE, floating, scroll_mark};
use super::registry::{Entry, Group, What};
use super::*;
use crate::accessibility::live::Line as Told;
use accesskit::Live;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{Calm, FAST, Keyframes, Pose, STANDARD};
use stellarr_ui::text::{LineBox, centred, centred_in, mono};

/// `.card`: 4 px of room inside its edge, at most 440 px wide and 420 high.
const WIDE: u32 = 440;
const HIGH: i32 = 420;
const PAD: i32 = 4;
/// `.caption`: a line of 12 px with 8 px over it and 4 under it.
const CAPTION: i32 = 31;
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
    scroll: i32,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Press {
    Row(usize),
    /// The plus, while the list it opened is out.
    Plus,
    /// The hint, or the list between its rows.
    Card,
}

enum Line {
    Caption(Group),
    Row(usize),
}

/// Where the list's parts are.
struct Laid {
    card: Rect,
    /// The rows' own window, which scrolls.
    view: Rect,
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
        self.items = entries.into_iter().filter_map(answers).collect();
        if !query.is_empty() {
            self.items.sort_by_key(|item| item.found.rank);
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
    /// The rows and the captions over their groups, each with its top.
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
        let row = if touch { 48 } else { 42 };
        let head = if self.query().is_empty() { 0 } else { CAPTION };
        let same = if self.same {
            let space = wide.saturating_sub(30);
            10 + 19 * Face::new(12, 400).line_count(&self.same_words(), space) as i32
        } else {
            0
        };
        let foot = if touch {
            0
        } else {
            let lines = key_lines(wide.saturating_sub(30));
            4 + 1 + 8 + 19 * lines + 4 * (lines - 1) + 6
        };
        let around = 2 * (PAD + 1) + head + same + foot;
        let bottom = over.y - 7;
        let most = HIGH.min(high as i32 - 160).min(bottom - 4);
        let tall = (self.lines(row).1 + around).min(most.max(around + row));
        let card = Rect::new(over.x + 1, bottom - tall, wide, tall as u32);
        Laid {
            card,
            view: Rect::new(
                card.x + 1 + PAD,
                card.y + 1 + PAD + head + same,
                wide.saturating_sub(2 * (PAD as u32 + 1)),
                (tall - around) as u32,
            ),
            row,
            keys: (!touch).then_some(card.y + tall - 1 - PAD - foot),
        }
    }
    fn max(&self, laid: &Laid) -> i32 {
        (self.lines(laid.row).1 - laid.view.height as i32).max(0)
    }
    fn at(&self, laid: &Laid, (x, y): (i32, i32)) -> Option<usize> {
        if !laid.view.contains(x, y) {
            return None;
        }
        let y = y - laid.view.y + self.scroll.min(self.max(laid));
        self.lines(laid.row).0.into_iter().find_map(|(line, top)| {
            let Line::Row(i) = line else { return None };
            (top..top + laid.row).contains(&y).then_some(i)
        })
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
        let low = top + laid.row - laid.view.height as i32;
        self.scroll = self.scroll.min(top).max(low).clamp(0, self.max(laid));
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
fn cap_width(cap: &str) -> i32 {
    CAP.width(cap) as i32 + 12
}
fn key_width((caps, does): (&[&str], &str)) -> i32 {
    let caps: i32 = caps.iter().map(|cap| cap_width(cap) + 3).sum();
    caps + LEGEND.width(" ") as i32 + LEGEND.width(does) as i32
}
/// `.keys` wraps with 14 px between its entries.
fn key_lines(space: u32) -> i32 {
    let (mut lines, mut x) = (1, 0);
    for key in keys() {
        let w = key_width(key);
        if x > 0 && x + w > space as i32 {
            (lines, x) = (lines + 1, 0);
        }
        x += w + 14;
    }
    lines
}

/// A name after its slash, with the part that answered in the accent.
/// Gives how wide it is.
fn name_line(
    s: &mut Surface,
    (x, y): (i32, i32),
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
        face.draw(s, end, y, text, color);
        end += face.width(text) as i32;
    }
    end - x
}
/// The tile a command's icon stands on.
pub(super) fn icon_tile(s: &mut Surface, r: Rect, name: &str, ground: Color, ink: Color) {
    s.rounded(r, 6, ground);
    if name == "GIF" {
        let face = Face::new(10, 700).tracking(10);
        let x = r.x + (r.width as i32 - face.width(name) as i32) / 2;
        return face.draw(s, x, r.y + centred(10, r.height), name, ink);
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
    /// The chosen row gives its icon `on`, the soft accent, for a ground.
    fn paint(&self, s: &mut Surface, r: Rect, on: Option<Color>) {
        if on.is_some() {
            s.rounded(r, 10, OVER)
        }
        let h = r.height;
        let entry = &self.entry;
        let tile = Rect::new(r.x + 10, r.y + (h as i32 - 28) / 2, 28, 28);
        let (ground, ink) = on.map_or((OVER, BODY), |soft| (soft, LILAC));
        icon_tile(s, tile, entry.icon, ground, ink);
        let mut x = tile.x + 38;
        let small = Face::new(12, 400);
        let own = if self.found.alias {
            0..0
        } else {
            self.found.mark.clone()
        };
        let y = r.y + centred(14, h);
        x += name_line(s, (x, y), &entry.name, &own, 14, (INK, 550)) + 10;
        if self.found.alias {
            let y = r.y + centred(12, h);
            x += name_line(s, (x, y), &entry.alias, &self.found.mark, 12, (DIM, 400)) + 10;
        }
        let mut end = r.x + r.width as i32 - 10;
        let mut right = |s: &mut Surface, text: &str| {
            end -= small.width(text) as i32;
            small.draw(s, end, r.y + centred(12, h), text, DIM);
            end -= 10;
        };
        if let Some(owner) = entry.owner() {
            right(s, &shell::ellipsize_face(&owner, small, 168))
        }
        if !entry.args.is_empty() {
            let labels: Vec<_> = entry.args.iter().map(|arg| arg.label.as_ref()).collect();
            right(s, &labels.join(", "))
        }
        let face = Face::new(13, 400);
        let summary = shell::ellipsize_face(&entry.summary, face, (end - x).max(0) as u32);
        face.draw(s, x, r.y + centred(13, h), &summary, DIM);
    }
}

/// Text laid out in a card, line by line down from its top.
#[derive(Default)]
pub(super) struct Flow {
    texts: Vec<(i32, i32, String, Face, Color)>,
    /// Source code on its own ground.
    codes: Vec<(i32, i32, String)>,
    rules: Vec<i32>,
    /// In hundredths of a pixel, as the browser adds its lines up.
    y: i32,
}
impl Flow {
    fn top(&self, size: u32, line: i32) -> i32 {
        let top = self.y.div_euclid(100);
        top + centred_in(
            size,
            line as u32,
            (line + self.y.rem_euclid(100)) as u32 / 100,
        )
    }
    /// `gap` between what is laid out so far and what comes.
    pub fn gap(&mut self, gap: i32) {
        self.y += gap * 100
    }
    /// A paragraph at a line-height of 1.5.
    pub fn text(&mut self, x: i32, space: u32, text: &str, face: Face, color: Color) {
        let line = 150 * face.size() as i32;
        for part in face.wrap(text, space) {
            let y = self.top(face.size(), line);
            self.texts.push((x, y, part.to_owned(), face, color));
            self.y += line;
        }
    }
    /// `.syntax`: a name at 15/650 and what comes with it at 13/450 on its
    /// baseline, 8 px apart and 4 px between the lines it wraps to.
    pub fn syntax<'a>(&mut self, space: u32, name: &str, with: impl Iterator<Item = &'a str>) {
        let (title, face) = (Face::new(15, 650), Face::new(13, 450));
        let title_line = 150 * 15;
        let name = shell::ellipsize_face(name, title, space);
        let y = self.top(15, title_line);
        let mut x = title.width(&name) as i32 + 8;
        self.texts.push((0, y, name, title, INK));
        let mut low = y + baseline(15) - baseline(13);
        self.y += title_line;
        for text in with {
            let wide = face.width(text) as i32;
            if x > 0 && x + wide > space as i32 {
                self.gap(4);
                low = self.top(13, 1950);
                self.y += 1950;
                x = 0;
            }
            self.texts.push((x, low, text.to_owned(), face, DIM));
            x += wide + 8;
        }
    }
    /// `.example`: under a rule, the words and the command as typed.
    fn example(&mut self, space: u32, code: &str) {
        let face = Face::new(12, 400);
        self.rules.push(self.y.div_euclid(100));
        self.y += 1100;
        let words = web!("composer.commands.forExample");
        let y = self.top(12, 1800);
        self.texts.push((0, y, words.to_owned(), face, DIM));
        let mut x = face.width(words) as i32 + face.width(" ") as i32;
        let mut line = String::new();
        for word in code.split_inclusive(' ') {
            let wide = mono::width(line.trim_end(), 12) + mono::width(word, 12);
            if !line.is_empty() && x + wide as i32 + 12 > space as i32 {
                let y = self.y.div_euclid(100);
                self.codes.push((x, y, std::mem::take(&mut line)));
                self.y += 1800;
                x = 0;
            }
            line += word;
        }
        self.codes.push((x, self.y.div_euclid(100), line));
        self.y += 1800;
    }
    pub fn high(&self) -> u32 {
        ((self.y + 50) / 100).max(0) as u32
    }
    pub fn paint(&self, s: &mut Surface, (x, y): (i32, i32), space: u32, rule: Color) {
        for top in &self.rules {
            s.fill(Rect::new(x, y + top, space, 1), rule)
        }
        for (left, top, code) in &self.codes {
            let code = code.trim_end();
            let r = Rect::new(x + left, y + top, mono::width(code, 12) + 12, 18);
            s.rounded(r, 5, OVER);
            let line = LineBox::centred(12, r.y, r.height);
            mono::draw(s, r.x + 6, line, code, 12, BODY);
        }
        for (left, top, text, face, color) in &self.texts {
            face.draw(s, x + left, y + top, text, *color)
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
    for (i, arg) in entry.args.iter().enumerate() {
        flow.gap(if i == 0 { 10 } else { 6 });
        let title = Face::new(13, 550);
        let top = flow.y;
        flow.text(0, space, &arg.label, title, INK);
        let under = std::mem::replace(&mut flow.y, top);
        let x = title.width(&arg.label) as i32 + 10;
        let words = arg.about();
        flow.text(x, space.saturating_sub(x as u32), &words, plain, DIM);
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
    fn hint_laid(&self, laid: &Laid) -> Option<(Rect, Flow)> {
        let list = &self.suggestions.list;
        let entry = &list.items.get(list.selected?)?.entry;
        if self.field_box().width < ROOM_FOR_HINT + 2 {
            return None;
        }
        let flow = hint(entry, self.appearance.tones.warn_text);
        let card = laid.card;
        let high = flow.high() as i32 + 30;
        let lines = list.lines(laid.row).0;
        let row = lines.iter().find_map(|(line, top)| {
            matches!(line, Line::Row(i) if Some(*i) == list.selected).then_some(*top)
        })?;
        let top = laid.view.y + row - list.scroll.min(list.max(laid));
        let y = if high >= card.height as i32 {
            card.y + card.height as i32 - high
        } else {
            top.clamp(card.y, card.y + card.height as i32 - high)
        };
        let x = card.x + card.width as i32 + GAP;
        Some((Rect::new(x, y.max(4), HINT, high as u32), flow))
    }
    /// What the list and its hint cover.
    pub(super) fn list_rect(&self) -> Rect {
        let laid = self.list_laid();
        match self.hint_laid(&laid) {
            Some((hint, _)) => {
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
        let (view, scroll) = (laid.view, list.scroll.min(list.max(&laid)));
        let row = |(line, top): (Line, i32)| {
            let Line::Row(i) = line else { return None };
            let r = Rect::new(view.x, view.y + top - scroll, view.width, laid.row as u32);
            Some((r.intersection(view), list.items[i].spoken()))
        };
        let rows = list.lines(laid.row).0.into_iter().filter_map(row);
        (view, rows.collect())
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
        let hint = self.hint_laid(&laid).map(|(r, _)| r);
        let covers = |x: i32, y: i32| {
            laid.card.contains(x, y) || hint.is_some_and(|hint| hint.contains(x, y))
        };
        let inside = over.is_some_and(|(x, y)| covers(x, y));
        let plus = self.suggestions.list.by_plus();
        match event {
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
                let press = row(self).map_or(Press::Card, Press::Row);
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
        let tones = &self.appearance.tones;
        let laid = self.list_laid();
        if let Some((r, flow)) = self.hint_laid(&laid) {
            let i = list.selected.unwrap_or(0);
            let name = &list.items[i].entry.name;
            let id = (name.as_ref(), i);
            let y = s.ease("command.hint.y", id, r.y as f32, FAST.calm(Calm::None));
            let r = Rect::new(r.x, y.round() as i32, r.width, r.height);
            let pose = s.play("command.hint", id, &SLIDE);
            s.group(pose, r, |s| {
                floating(s, tones, r);
                flow.paint(s, (r.x + 17, r.y + 15), HINT - 34, tones.line_subtle)
            });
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
        let mut y = card.y + 1 + PAD;
        if !list.query().is_empty() {
            let words = web!("composer.commands.list");
            let top = y + 8 + centred(12, 19);
            caption.draw(s, view.x + 10, top, words, DIM);
            let x = view.x + 16 + caption.width(words) as i32;
            small.draw(s, x, top, &list.items.len().to_string(), DIM);
            y += CAPTION;
        }
        if list.same {
            let words = list.same_words();
            for (i, line) in small
                .wrap(&words, view.width.saturating_sub(20))
                .enumerate()
            {
                let top = y + 4 + 19 * i as i32 + centred(12, 19);
                small.draw(s, view.x + 10, top, line, tones.warn_text)
            }
        }
        let max = list.max(laid);
        let scroll = list.scroll.min(max);
        let wide = view.width.saturating_sub(if max > 0 { BAR } else { 0 });
        s.with_clip(view, |s| {
            for (line, top) in list.lines(laid.row).0 {
                let y = view.y + top - scroll;
                if y >= view.y + view.height as i32 || y + laid.row <= view.y {
                    continue;
                }
                match line {
                    Line::Caption(group) => {
                        let top = y + 8 + centred(12, 19);
                        caption.draw(s, view.x + 10, top, group.caption(), DIM)
                    }
                    Line::Row(i) => {
                        let r = Rect::new(view.x, y, wide, laid.row as u32);
                        let item = &list.items[i];
                        let on = (list.selected == Some(i)).then_some(tones.accent_soft);
                        if item.entry.blocked.is_some() {
                            s.group(Pose::faded(0.5), r, |s| item.paint(s, r, on))
                        } else {
                            item.paint(s, r, on)
                        }
                    }
                }
            }
        });
        scroll_mark(s, view, max + view.height as i32, scroll);
        if let Some(y) = laid.keys {
            paint_keys(s, tones, Rect::new(view.x, y + 4, view.width, 0))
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
fn paint_keys(s: &mut Surface, tones: &crate::appearance::Tones, r: Rect) {
    s.fill(Rect::new(r.x, r.y, r.width, 1), tones.line_subtle);
    let space = r.width as i32 - 20;
    let (mut x, mut y) = (0, r.y + 9);
    for (caps, does) in keys() {
        let wide = key_width((caps, does));
        if x > 0 && x + wide > space {
            (x, y) = (0, y + 23);
        }
        let mut at = r.x + 10 + x;
        for cap in caps {
            let key = Rect::new(at, y, cap_width(cap) as u32, 19);
            s.rounded(key, 4, tones.surface_pop);
            s.border(key, 4, 1, LINE);
            CAP.draw(s, at + 6, y + centred(11, 19), cap, BODY);
            at += key.width as i32 + 3;
        }
        at += LEGEND.width(" ") as i32;
        LEGEND.draw(s, at, y + centred(12, 19), does, DIM);
        x += wide + 14;
    }
}
