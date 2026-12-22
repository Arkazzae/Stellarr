//! You at the foot of the rail, as the web's `AccountRow` and `AccountPanel`:
//! your face, name and state beside the way to the settings, and the panel
//! the row opens over itself, with your status line, your availability and
//! signing out. Both rails have the row. The panel takes what lands on it;
//! a press beside it closes it and still counts where it landed.
mod access;
use super::*;
use crate::{
    editor::Under,
    face,
    social::EmojiPicker,
    transcript::pictographic,
    view::{label_face, presence_mark},
};
use std::ops::Range;
use stellarr_ui::{
    icons::draw as icon,
    motion::{BASE, Calm, FAST, Keyframes, Pose, STANDARD},
    text::{Face, bidi, centred, centred_in},
};
use unicode_segmentation::UnicodeSegmentation;

/// `--dock-h`: the band at a rail's foot.
const BAND: i32 = 78;
/// The longest status, in the UTF-16 units the server counts, and from
/// where the count shows.
const MOST: usize = 128;
const COUNT_FROM: usize = 100;
/// How long the tick of a saved line stands in for clearing it.
const SAVED_MS: u64 = 1500;
/// The four choices in the web's order, as the hub names them.
const CHOICES: [&str; 4] = ["online", "idle", "dnd", "offline"];

/// `msgIn 140ms var(--ease-standard)`.
const RISE: Keyframes<Pose> = Keyframes::new(
    140,
    STANDARD,
    Pose::REST,
    &[(0., Pose::faded(0.).moved(0., 8.)), (1., Pose::REST)],
)
.calm(Calm::None);

fn choice_label(i: u8) -> &'static str {
    match i {
        0 => web!("account.presence.onlineLabel"),
        1 => web!("account.presence.idleLabel"),
        2 => web!("account.presence.dndLabel"),
        _ => web!("account.presence.offlineLabel"),
    }
}

/// The panel's controls, in the order Tab takes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Part {
    Emoji,
    Field,
    /// The field's one action: saves what is written, or clears what is set.
    Act,
    Pick(u8),
    Out,
}
/// What the field's end shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Save,
    /// Not a button: the second press of a double click lands here and must
    /// not clear what the first one saved.
    Saved,
    Clear,
}

/// The panel and the line written in it, which waits while it is closed.
#[derive(Default)]
pub(crate) struct AccountPanel {
    open: bool,
    /// The emoji the line starts with has a place of its own.
    emoji: Option<String>,
    words: Draft,
    /// The status the line started from. Once another is set, as from the
    /// web, the line starts over.
    status: String,
    saved: Option<u64>,
    pointer: Option<(i32, i32)>,
    hover: Option<Part>,
    pressed: Option<Part>,
    focus: Option<Part>,
    scroll: i32,
    picker: EmojiPicker,
}
impl AccountPanel {
    /// The line as it would be saved.
    fn line(&self) -> String {
        join(self.emoji.as_deref(), &self.words.body)
            .trim()
            .to_owned()
    }
    fn dirty(&self) -> bool {
        self.line() != self.status.trim()
    }
    fn act(&self) -> Option<Act> {
        if self.dirty() {
            Some(Act::Save)
        } else if self.saved.is_some() {
            Some(Act::Saved)
        } else {
            (!self.status.trim().is_empty()).then_some(Act::Clear)
        }
    }
}

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}
/// The start of `text` that takes at most `room` UTF-16 units.
fn cut(text: &str, room: usize) -> &str {
    let mut taken = 0;
    for (i, c) in text.char_indices() {
        taken += c.len_utf16();
        if taken > room {
            return &text[..i];
        }
    }
    text
}
/// How many UTF-16 units the words may take beside the emoji.
fn room(emoji: Option<&str>) -> usize {
    MOST.saturating_sub(emoji.map_or(0, |e| units(e) + 1))
}
/// One line on the wire: the emoji, a space, the words. An emoji put into a
/// full line takes its room from the end of the words.
fn join(emoji: Option<&str>, words: &str) -> String {
    let words = cut(words, room(emoji));
    emoji.map_or_else(|| words.to_owned(), |e| format!("{e} {words}"))
}
/// The code of a `:shortcode:` that `text` starts with.
fn shortcode(text: &str) -> Option<&str> {
    let rest = text.strip_prefix(':')?;
    let code = &rest[..rest.find(':')?];
    let fits = (2..=64).contains(&code.len())
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'));
    fits.then_some(code)
}
/// The emoji a status starts with and its words. A whole grapheme, so a flag
/// or a joined sequence stays one; a `:shortcode:` only when the server has
/// a picture for it, else it is words.
fn split(status: &str, known: impl Fn(&str) -> bool) -> (Option<&str>, &str) {
    let emoji = match shortcode(status) {
        Some(code) => known(code).then(|| &status[..code.len() + 2]),
        None => status
            .graphemes(true)
            .next()
            .filter(|g| g.chars().next().is_some_and(pictographic)),
    };
    let words = emoji.map_or(status, |e| status[e.len()..].trim_start());
    (emoji, words)
}

/// The lines of `text` as a textarea breaks them: after the last space that
/// fits, and inside a word that is longer than the line.
fn lines(text: &str, face: Face, width: u32) -> Vec<Range<usize>> {
    let mut lines = vec![];
    let (mut start, mut space) = (0, None);
    for (i, cluster) in text.grapheme_indices(true) {
        let end = i + cluster.len();
        if cluster.chars().all(char::is_whitespace) {
            space = Some(end);
            continue;
        }
        while i > start && face.run_advance(&text[start..end]) > u64::from(width) << 6 {
            let at = space.take().filter(|&at| at > start).unwrap_or(i);
            lines.push(start..at);
            start = at;
        }
    }
    lines.push(start..text.len());
    lines
}

/// The words as they stand in the field, with what an input method is
/// still composing.
struct Written {
    text: String,
    lines: Vec<Range<usize>>,
    caret: usize,
    composing: Range<usize>,
    face: Face,
    line: u32,
}
impl Written {
    fn at(&self, caret: usize) -> usize {
        self.lines.partition_point(|l| l.start <= caret) - 1
    }
    fn x(&self, line: usize, at: usize) -> i32 {
        let text = &self.text[self.lines[line].clone()];
        let at = at - self.lines[line].start;
        if bidi::directional(text) {
            bidi::caret_x(text, self.face.size(), at) as i32
        } else {
            self.face.caret_x(text, at) as i32
        }
    }
    /// What is at `(x, y)` of the field in `box_`.
    fn under(&self, box_: Rect, (x, y): (i32, i32)) -> Under<'_> {
        let row = (y - box_.y).div_euclid(self.line as i32);
        let row = row.clamp(0, self.lines.len() as i32 - 1);
        let x = (x - box_.x).max(0);
        let at = self.on(row, x as u32);
        let past = self.x(row as usize, at) > x;
        Under::new(&self.text, self.lines[row as usize].start, at, past)
    }
    fn on(&self, row: i32, x: u32) -> usize {
        let row = row.clamp(0, self.lines.len() as i32 - 1) as usize;
        let range = &self.lines[row];
        let text = &self.text[range.clone()];
        let at = self.face.caret_at(text, x);
        // The space a line breaks after hangs past its end, and a caret
        // behind it would already be on the next line.
        let last = row + 1 == self.lines.len();
        let end = if last {
            text.len()
        } else {
            text.trim_end().len()
        };
        range.start + at.min(end)
    }
}

/// Where everything in the panel is, scrolled as it stands.
struct Laid {
    panel: Rect,
    field: Rect,
    emoji: Rect,
    words: Rect,
    written: Written,
    act: Option<(Act, Rect)>,
    count: Option<(String, i32)>,
    rules: [i32; 2],
    picks: [Rect; 4],
    out: Rect,
    /// The rows' true height and tops, the four choices' and signing out's:
    /// what stands in the middle of one is rounded once, not after its row.
    item: f32,
    tops: [f32; 5],
    most: i32,
}
impl Laid {
    /// Where something `size` px tall starts in the middle of row `i`.
    fn middle(&self, i: usize, size: u32) -> i32 {
        (self.tops[i] + (self.item - size as f32) / 2.).round() as i32
    }
    fn parts(&self) -> impl Iterator<Item = (Part, Rect)> + '_ {
        let act = self
            .act
            .filter(|(a, _)| *a != Act::Saved)
            .map(|(_, r)| (Part::Act, r));
        let picks = (0..4).map(|i| (Part::Pick(i), self.picks[usize::from(i)]));
        [(Part::Emoji, self.emoji), (Part::Field, self.words)]
            .into_iter()
            .chain(act)
            .chain(picks)
            .chain([(Part::Out, self.out)])
    }
    fn rect(&self, part: Part) -> Option<Rect> {
        self.parts().find(|(p, _)| *p == part).map(|(_, r)| r)
    }
    fn part_at(&self, at: Option<(i32, i32)>) -> Option<Part> {
        let (x, y) = at.filter(|&(x, y)| self.panel.contains(x, y))?;
        self.parts()
            .find(|(_, r)| r.contains(x, y))
            .map(|(p, _)| p)
            // The rest of the field is no button, but the words take a
            // press beside them.
            .or_else(|| self.field.contains(x, y).then_some(Part::Field))
    }
}

/// One control in the panel, for a screen reader.
pub(crate) struct Spoken {
    pub part: Part,
    pub rect: Rect,
    pub name: &'static str,
    pub focused: bool,
    /// Whether an availability is the one in force, or the emoji grid is open.
    pub on: Option<bool>,
}

impl ChatScene {
    /// The band the account row stands in, on whichever rail is on screen.
    fn account_band(&self) -> Rect {
        let dm = self.social.open;
        let (x, width) = self.footer_span(dm);
        let bottom = self.geometry.h as i32;
        // Beside the room a line runs down the rail's edge; the drawer has
        // a shadow there.
        let edge = u32::from(self.geometry.w >= 768);
        Rect::new(x, bottom - BAND, width.saturating_sub(edge), BAND as u32)
    }
    /// The row, the panel's handle, and the gear beside it.
    pub(crate) fn account_controls(&self, list: &mut Vec<(Control, Rect)>) {
        let b = self.account_band();
        let side = if self.shell.coarse { 44 } else { 32 };
        let mid = b.y + 39;
        let gear = b.x + b.width as i32 - 12 - side;
        let tall = if self.shell.coarse { 44 } else { 33 };
        let width = (gear - 6 - b.x - 12).max(0) as u32;
        list.push((
            AccountMenu,
            Rect::new(b.x + 12, mid - tall / 2, width, tall as u32),
        ));
        list.push((
            Admin,
            // Half a pixel off the middle, which the browser rounds down.
            Rect::new(gear, mid + 1 - side / 2, side as u32, side as u32),
        ));
    }
    fn account_me(&self) -> Option<&stellarr_client::Member> {
        let me = &self.shell.me_id;
        self.shell.members.iter().find(|m| &m.id == me)
    }
    /// The second line of the row, and whether it says that nobody hears you.
    fn account_state(&self) -> (&str, bool) {
        if self.live.is_none() {
            let demo = tr!(
                "Demo · Esc: wróć",
                "Demo · Esc to return",
                "Demo · Esc zurück"
            );
            return (demo, false);
        }
        if self.voice.as_ref().is_some_and(|v| v.connected && v.muted) {
            return (web!("shell.micOff"), true);
        }
        // The web says nothing here of the connection.
        let Some(me) = self.account_me() else {
            return ("", false);
        };
        let own = me.custom_status.as_deref().filter(|t| !t.trim().is_empty());
        (own.unwrap_or_else(|| roster::own_state(me)), false)
    }
    /// Where the row's second line stands, and all of what it says.
    pub(super) fn account_status_line(&self) -> Option<(Rect, &str)> {
        let mut list = vec![];
        self.account_controls(&mut list);
        let (_, row) = list.first()?;
        let x = row.x + 38;
        let wide = (row.x + row.width as i32 - x).max(0) as u32;
        let r = Rect::new(x, self.account_band().y + 40, wide, 16);
        Some((r, self.account_state().0))
    }
    /// The panel's icon under the pointer, and what it does.
    pub(super) fn account_title(&self) -> Option<(Rect, &'static str)> {
        let p = &self.shell.account;
        let (x, y) = p.pointer?;
        let l = self.account_layout()?;
        if p.hover == Some(Part::Emoji) {
            let words = match p.emoji {
                None => web!("account.addEmoji"),
                Some(_) => web!("account.chooseEmoji"),
            };
            return Some((l.emoji, words));
        }
        let (act, r) = l.act.filter(|(_, r)| r.contains(x, y))?;
        let words = match act {
            Act::Save => web!("common.save"),
            Act::Saved => web!("common.saved"),
            Act::Clear => web!("account.clearStatus"),
        };
        Some((r, words))
    }
    /// The row as a screen reader has it: who, and what is said of them.
    pub(crate) fn account_words(&self) -> (&str, &str) {
        let me = self.live.as_ref().map_or(PEOPLE[4].0, |l| l.me.as_str());
        (me, self.account_state().0)
    }
    pub(crate) fn paint_account(&self, s: &mut Surface) {
        let b = self.account_band();
        s.border_start(
            Rect::new(b.x, b.y, b.width, 1),
            self.appearance.tones.line_subtle,
        );
        let mut controls = vec![];
        if self.live.is_some() {
            self.account_controls(&mut controls);
        }
        let (name, _) = self.account_words();
        let (state, silent) = self.account_state();
        let id = if self.shell.me_id.is_empty() {
            name
        } else {
            &self.shell.me_id
        };
        let at = Rect::new(b.x + 12, b.y + 23, 32, 32);
        let speaking = !silent && self.speaking(id);
        self.speaking_ring(s, "account", at, id, speaking);
        let presence = self.account_me().map_or("online", |m| m.presence.as_str());
        // `.acc-av.muted .av`: the face steps back while nobody hears you.
        let back = Pose::faded(if silent { 0.55 } else { 1. });
        s.group(back, at, |s| {
            self.person_face(s, at, id, Some(presence), PANEL)
        });
        if silent {
            self.paint_mic_off(s, at);
        }
        let end = controls
            .first()
            .map_or(b.x + b.width as i32 - 12, |(_, r)| r.x + r.width as i32);
        let x = b.x + 50;
        label_face(s, x, b.y + 23, end, name, Face::new(13, 550), INK);
        let ink = s.ease("account.state", (), if silent { RED } else { DIM }, BASE);
        self.paint_status_line(s, x, b.y + 40, end, state, ink);
        for (c, r) in controls {
            if c == Admin {
                let hover = self.rail_hover(c);
                self.rail_wash(s, r, 6, OVER, hover);
                let inset = (r.width as i32 - 16) / 2;
                let ink = self.rail_lit(DIM, INK, hover);
                icon(s, "gear", r.x + inset, r.y + inset, 16, ink);
            }
            self.rail_focus(s, c, r);
        }
    }
    /// `.acc-mic`: the crossed microphone where the presence dot sits.
    fn paint_mic_off(&self, s: &mut Surface, face: Rect) {
        let (x, y) = (face.x + 19, face.y + 19);
        s.rounded(Rect::new(x - 2, y - 2, 21, 21), 10, PANEL);
        // `--danger-line` at 24% over the rail.
        let mut danger = self.appearance.tones.danger_soft;
        danger.a = 61;
        s.rounded(Rect::new(x, y, 17, 17), 8, danger);
        icon(s, "micSlash", x + 3, y + 3, 10, RED);
    }
    /// A status on one line, the server's emoji in it as pictures of 1.3 em.
    fn paint_status_line(&self, s: &mut Surface, x: i32, y: i32, end: i32, text: &str, ink: Color) {
        let icons = &self.images.emoji;
        let known = |code: &str| icons.contains_key(code);
        let picture = text
            .match_indices(':')
            .find_map(|(i, _)| shortcode(&text[i..]).filter(|c| known(c)).map(|c| (i, c)));
        let face = Face::new(12, 400);
        let Some((i, code)) = picture else {
            return label_face(s, x, y, end, text, face, ink);
        };
        let words = &text[..i];
        if !words.is_empty() {
            label_face(s, x, y, end, words, face, ink);
        }
        let at = x + face.width(words) as i32;
        if at + 16 <= end {
            images::draw_emoji(s, icons, code, Rect::new(at, y, 16, 16));
            let rest = &text[i + code.len() + 2..];
            self.paint_status_line(s, at + 17, y, end, rest, ink);
        }
    }

    /// The panel follows the status the account has: one set elsewhere
    /// starts the line over.
    pub(crate) fn account_heard(&mut self) {
        let status = self
            .account_me()
            .and_then(|m| m.custom_status.clone())
            .unwrap_or_default();
        if self.shell.account.status != status {
            self.shell.account.status.clone_from(&status);
            if self.shell.account.line() != status.trim() {
                self.account_write(&status);
            }
        }
    }
    /// Puts a whole status into the field, its emoji in the place for it.
    fn account_write(&mut self, status: &str) {
        let icons = &self.images.emoji;
        let (emoji, words) = split(status, |code| icons.contains_key(code));
        let p = &mut self.shell.account;
        p.emoji = emoji.map(str::to_owned);
        p.words = Draft::kept(words);
    }
    /// Reads the line again after an edit, so an emoji typed at its start
    /// moves to its place. The caret stays by the words it was at.
    fn account_edited(&mut self) {
        let icons = &self.images.emoji;
        let p = &mut self.shell.account;
        let line = join(p.emoji.as_deref(), &p.words.body);
        let (emoji, words) = split(&line, |code| icons.contains_key(code));
        if words != p.words.body {
            let gone = if p.words.body.ends_with(words) {
                p.words.body.len() - words.len()
            } else {
                0
            };
            p.words.caret = p.words.caret.saturating_sub(gone).min(words.len());
            p.words.anchor = None;
            p.words.body = words.to_owned();
        }
        p.emoji = emoji.map(str::to_owned);
    }

    /// The panel is out: opened, and its rail on screen with nothing over it.
    pub(crate) fn account_open(&self) -> bool {
        let dm = self.social.open;
        self.shell.account.open
            && self.live.is_some()
            && self.footer_shown_at(self.geometry.w, dm)
            && !(dm && self.dm_rail_covered())
            && !self.appearance.open
            && !self.tools.is_open()
            && !self.sheet.open
            && !self.stage_fullscreen()
    }
    /// The row pressed: opens the panel over itself, or closes it.
    pub(crate) fn toggle_account(&mut self) {
        if self.account_open() {
            self.close_account(false);
        } else {
            let line = self.shell.account.line();
            // The server's emoji may have come since the line was read.
            self.account_write(&line);
            let p = &mut self.shell.account;
            p.open = true;
            p.scroll = 0;
            p.focus = None;
            p.hover = None;
            p.pressed = None;
        }
    }
    /// `/status`: the panel with the keyboard on the choice in force, from
    /// the drawer where the rail is one.
    pub(crate) fn reveal_account(&mut self) {
        if self.geometry.w < 768 {
            self.close_drawers();
            self.shell.drawer = true;
            self.relayout();
        }
        if !self.account_open() {
            self.toggle_account();
        }
        let now = self.account_me().map_or("online", |m| m.presence.as_str());
        let i = CHOICES.iter().position(|c| *c == now).unwrap_or(0);
        self.shell.account.focus = Some(Part::Pick(i as u8));
        self.rail_keyboard(true);
        self.account_take_focus();
    }
    /// Closes the panel; `back` gives the keyboard to the row.
    pub(crate) fn close_account(&mut self, back: bool) {
        let p = &mut self.shell.account;
        if !p.open {
            return;
        }
        p.open = false;
        p.focus = None;
        p.hover = None;
        p.pressed = None;
        p.pointer = None;
        p.picker.close();
        self.preedit.clear();
        if back {
            self.set_rail_focus(Some(AccountMenu));
        }
    }
    /// What has the keyboard under the panel gives it up.
    fn account_take_focus(&mut self) {
        self.blur_panel();
        self.blur_activity();
        self.set_rail_focus(None);
        self.focus.pressed = None;
        self.preedit.clear();
    }
    pub(crate) fn set_rail_focus(&mut self, c: Option<Control>) {
        if self.social.open {
            self.dm_footer_focus(c);
        } else {
            self.focus.focused = c;
        }
    }

    fn account_layout(&self) -> Option<Laid> {
        if !self.account_open() {
            return None;
        }
        let g = &self.geometry;
        let p = &self.shell.account;
        let coarse = self.shell.coarse;
        let narrow = g.w < 768;
        let band = self.account_band();
        // Under 768 px it borrows the server column and the room beside.
        let (x, width) = if narrow {
            (12, g.w.saturating_sub(24).min(420))
        } else {
            (band.x, band.width + 1)
        };
        let button = if coarse { 44 } else { 28 };
        let (size, line, pad) = match (coarse, narrow) {
            (true, _) => (16, 22, 9),
            (_, true) => (16, 22, 5),
            _ => (13, 18, 5),
        };
        let inner = width.saturating_sub(8);
        let act = p.act();
        let column = inner.saturating_sub(10 + (button + 2) * if act.is_some() { 2 } else { 1 });
        let ime = if p.focus == Some(Part::Field) {
            self.preedit.as_str()
        } else {
            ""
        };
        let mut text = p.words.body.clone();
        text.insert_str(p.words.caret, ime);
        let face = Face::new(size, 400);
        let written = Written {
            lines: lines(&text, face, column.saturating_sub(5)),
            text,
            caret: p.words.caret + ime.len(),
            composing: p.words.caret..p.words.caret + ime.len(),
            face,
            line,
        };
        let tall = (2 * pad + line * written.lines.len() as u32).max(button);
        let length = units(&join(p.emoji.as_deref(), &p.words.body));
        // Rows are 20.8 px of text in 8 px of padding, and Chrome rounds
        // each edge on its own.
        let item = if coarse { 44. } else { 36.8 };
        let counted = if length >= COUNT_FROM { 21.6 } else { 0. };
        let field = 10. + tall as f32;
        let content = field + counted + 9. + 4. * item + 9. + item;
        let limit = g.h.saturating_sub(if narrow { 88 } else { 120 }) as f32;
        let height = (content + 8.).min(limit);
        let bottom = band.y + 15;
        let panel = Rect::new(
            x,
            bottom - height.round() as i32,
            width,
            height.round() as u32,
        );
        let most = (content + 8. - height).ceil().max(0.) as i32;
        let top = bottom as f32 - height + 4. - p.scroll.clamp(0, most) as f32;
        let px = |dy: f32| (top + dy).round() as i32;
        let left = x + 4;
        let row = |dy: f32| Rect::new(left, px(dy), inner, (px(dy + item) - px(dy)) as u32);
        let field = Rect::new(left, px(0.), inner, 10 + tall);
        let emoji = Rect::new(left + 5, field.y + 5, button, button);
        let rule = field.height as f32 + counted + 4.;
        let picks = rule + 5.;
        let second = picks + 4. * item + 4.;
        let rows = [0., 1., 2., 3.].map(|i| picks + i * item);
        let out = second + 5.;
        Some(Laid {
            panel,
            field,
            emoji,
            words: Rect::new(
                emoji.x + button as i32 + 5,
                field.y + 5 + pad as i32,
                column.saturating_sub(5),
                line * written.lines.len() as u32,
            ),
            written,
            act: act.map(|a| {
                let end = left + inner as i32 - 5 - button as i32;
                (a, Rect::new(end, emoji.y, button, button))
            }),
            count: (length >= COUNT_FROM)
                .then(|| (format!("{length}/{MOST}"), px(field.height as f32 + 4.))),
            rules: [px(rule), px(second)],
            picks: rows.map(row),
            out: row(out),
            item,
            tops: [rows[0], rows[1], rows[2], rows[3], out].map(|dy| top + dy),
            most,
        })
    }
    /// The emoji grid beside its button, as the web's `AnchoredCard` finds
    /// room for it: to the right, to the left, or over or under it.
    fn account_grid(&self, l: &Laid) -> Option<Rect> {
        if !self.shell.account.picker.is_open() {
            return None;
        }
        let (vw, vh) = (self.geometry.w as i32, self.geometry.h as i32);
        let (w, h) = ((vw - 32).clamp(1, 392), (vh - 124).clamp(1, 438));
        let a = l.emoji;
        let (right, left) = (a.x + a.width as i32 + 8, a.x - 8 - w);
        let (x, y) = if right + w <= vw - 12 {
            (right, a.y)
        } else if left >= 12 {
            (left, a.y)
        } else {
            let (below, above) = (a.y + a.height as i32 + 8, a.y - 8 - h);
            let under = vh - 12 - below;
            let y = if under >= h || under >= a.y - 20 {
                below
            } else {
                above
            };
            (a.x, y)
        };
        Some(Rect::new(
            x.min(vw - 12 - w).max(12),
            y.min(vh - 12 - h).max(12),
            w as u32,
            h as u32,
        ))
    }

    /// What the panel lies over: its box, or the open grid's.
    pub(crate) fn account_over(&self) -> Option<Rect> {
        let l = self.account_layout()?;
        Some(self.account_grid(&l).unwrap_or(l.panel))
    }

    /// Input while the panel is out. What it leaves goes on to the scene.
    pub(crate) fn account_event(&mut self, e: Event, now: u64) -> Option<Event> {
        if !self.shell.account.open {
            return Some(e);
        }
        let Some(l) = self.account_layout() else {
            // Its rail is gone, or something opened over it.
            self.close_account(false);
            return Some(e);
        };
        if self.account_grid(&l).is_some() {
            return self.account_grid_event(e, &l);
        }
        match e {
            Event::Move(x, y) => {
                let inside = l.panel.contains(x, y);
                let p = &mut self.shell.account;
                p.pointer = Some((x, y));
                p.hover = l.part_at(p.pointer);
                if p.pressed == Some(Part::Field) {
                    let under = l.written.under(l.words, (x, y));
                    p.words.pick(self.clicks.drag(&under));
                } else if !inside {
                    return Some(e);
                }
                // Nothing under the panel stays lit.
                Some(Event::Leave)
            }
            Event::Leave | Event::Blur => {
                let p = &mut self.shell.account;
                p.pointer = None;
                p.hover = None;
                p.pressed = None;
                Some(e)
            }
            Event::Down => self.account_press(&l),
            Event::Up => {
                let p = &mut self.shell.account;
                let pressed = p.pressed.take();
                if let Some(part) = pressed.filter(|&part| Some(part) == l.part_at(p.pointer)) {
                    self.account_activate(part, now, false);
                } else if pressed.is_none() && !self.account_under(&l) {
                    return Some(e);
                }
                None
            }
            Event::Secondary if self.account_under(&l) => None,
            Event::Scroll(d) if self.account_under(&l) => {
                let p = &mut self.shell.account;
                p.scroll = (p.scroll + d.clamp(-640, 640) as i32).clamp(0, l.most);
                None
            }
            Event::Tab { reverse } => self.account_tab(&l, reverse),
            Event::Key(Key::Escape) => {
                self.rail_keyboard(true);
                self.close_account(true);
                None
            }
            Event::Text(_) | Event::Preedit(_) | Event::Key(_) | Event::Extend(_)
                if self.shell.account.focus.is_some() =>
            {
                self.account_key(e, &l, now);
                None
            }
            e => Some(e),
        }
    }
    fn account_under(&self, l: &Laid) -> bool {
        self.shell
            .account
            .pointer
            .is_some_and(|(x, y)| l.panel.contains(x, y))
    }
    fn account_press(&mut self, l: &Laid) -> Option<Event> {
        if !self.account_under(l) {
            // The row closes the panel itself.
            let row = self.account_row();
            let p = &self.shell.account;
            if !p.pointer.is_some_and(|(x, y)| row.contains(x, y)) {
                self.close_account(false);
            }
            return Some(Event::Down);
        }
        self.rail_keyboard(false);
        self.account_take_focus();
        let p = &mut self.shell.account;
        let part = l.part_at(p.pointer);
        p.pressed = part;
        // The field's action leaves the caret where it was.
        if part != Some(Part::Act) || p.focus != Some(Part::Field) {
            p.focus = part;
        }
        if part == Some(Part::Field)
            && let Some(at) = p.pointer
        {
            let under = l.written.under(l.words, at).held(p.words.held());
            p.words.pick(self.clicks.press(&under));
        }
        None
    }
    fn account_row(&self) -> Rect {
        let mut list = vec![];
        self.account_controls(&mut list);
        list[0].1
    }
    /// Tab goes from the row through the panel to the gear, and back.
    fn account_tab(&mut self, l: &Laid, reverse: bool) -> Option<Event> {
        self.rail_keyboard(true);
        let stops: Vec<Part> = l.parts().map(|(p, _)| p).collect();
        let at = match self.shell.account.focus {
            Some(part) => {
                let i = stops.iter().position(|p| *p == part).unwrap_or(0);
                if reverse {
                    i.checked_sub(1)
                } else {
                    Some(i + 1).filter(|&i| i < stops.len())
                }
            }
            None => match self.shell_focus() {
                Some(AccountMenu) if !reverse => Some(0),
                Some(Admin) if reverse => Some(stops.len() - 1),
                _ => return Some(Event::Tab { reverse }),
            },
        };
        self.account_take_focus();
        self.shell.account.focus = at.map(|i| stops[i]);
        if at.is_none() {
            self.set_rail_focus(Some(if reverse { AccountMenu } else { Admin }));
        }
        None
    }
    fn account_key(&mut self, e: Event, l: &Laid, now: u64) {
        let p = &mut self.shell.account;
        if p.focus != Some(Part::Field) {
            if matches!(&e, Event::Key(Key::Enter | Key::Submit))
                || matches!(&e, Event::Text(t) if t == " ")
            {
                let part = p.focus.unwrap_or(Part::Out);
                self.account_activate(part, now, true);
            }
            return;
        }
        match e {
            Event::Preedit(text) => self.preedit = text,
            Event::Text(text) => {
                self.preedit.clear();
                self.account_type(&text);
            }
            // While something is composed, the keys belong to it.
            Event::Key(_) | Event::Extend(_) if !self.preedit.is_empty() => {}
            Event::Key(Key::Enter | Key::Submit) => self.account_save(now),
            Event::Key(key)
                if key.near() == Key::Backspace
                    && p.words.caret == 0
                    && p.words.selection().is_empty()
                    && p.emoji.is_some() =>
            {
                p.emoji = None
            }
            Event::Key(key @ (Key::Copy | Key::Cut)) => {
                let picked = p.words.body[p.words.selection()].to_owned();
                if picked.is_empty() {
                    return;
                }
                if key == Key::Cut {
                    p.words.insert("");
                    self.account_edited();
                }
                self.action = Some(Action::Copy(picked));
            }
            Event::Key(Key::SelectAll) => {
                p.words.anchor = Some(0);
                p.words.caret = p.words.body.len();
            }
            Event::Key(key) => self.account_move(key, l, false),
            Event::Extend(key) => self.account_move(key, l, true),
            _ => {}
        }
    }
    fn account_move(&mut self, key: Key, l: &Laid, extend: bool) {
        let p = &mut self.shell.account;
        let w = &l.written;
        let row = w.at(w.caret);
        let to = match key {
            Key::Home => w.lines[row].start,
            Key::End => w.on(row as i32, u32::MAX),
            Key::Up if row == 0 => 0,
            Key::Down if row + 1 == w.lines.len() => w.text.len(),
            Key::Up => w.on(row as i32 - 1, w.x(row, w.caret) as u32),
            Key::Down => w.on(row as i32 + 1, w.x(row, w.caret) as u32),
            Key::Far(Far::EraseLine) => {
                p.words.go(key, w.lines[row].start, false);
                self.account_edited();
                return;
            }
            Key::Left | Key::Right | Key::Backspace | Key::Delete | Key::Far(_) => {
                p.words.move_key(key, extend);
                if key.erases() {
                    self.account_edited();
                }
                return;
            }
            _ => return,
        };
        p.words.anchor = extend.then_some(p.words.anchor.unwrap_or(p.words.caret));
        p.words.caret = to;
    }
    /// Types or pastes into the words, as much as there is room for.
    fn account_type(&mut self, text: &str) {
        let p = &mut self.shell.account;
        let mut text = text.replace("\r\n", "\n").replace(['\n', '\r', '\t'], " ");
        text.retain(|c| !c.is_control());
        let kept = units(&p.words.body) - units(&p.words.body[p.words.selection()]);
        let mut room = room(p.emoji.as_deref()).saturating_sub(kept);
        // Half of a joined emoji would be another one.
        let whole = text.graphemes(true).take_while(|g| {
            let fits = units(g) <= room;
            room = room.saturating_sub(units(g));
            fits
        });
        let end = whole.map(str::len).sum();
        p.words.insert(&text[..end]);
        self.account_edited();
    }
    fn account_save(&mut self, now: u64) {
        let p = &mut self.shell.account;
        if p.dirty() {
            p.saved = Some(now + SAVED_MS);
            self.action = Some(Action::CustomStatus(p.line()));
        }
    }
    fn account_activate(&mut self, part: Part, now: u64, keyboard: bool) {
        match part {
            Part::Emoji => self.open_account_grid(),
            Part::Field => {}
            Part::Act => {
                match self.shell.account.act() {
                    Some(Act::Save) => self.account_save(now),
                    Some(Act::Clear) => self.action = Some(Action::CustomStatus(String::new())),
                    _ => {}
                }
                // The button that was pressed goes with what it did.
                if keyboard {
                    self.shell.account.focus = Some(Part::Field);
                }
            }
            // The panel stays: the dot beside the name confirms the choice.
            Part::Pick(i) => self.action = Some(Action::Presence(CHOICES[usize::from(i)])),
            Part::Out => {
                self.close_account(false);
                self.action = Some(Action::Logout);
            }
        }
    }

    pub(crate) fn open_account_grid(&mut self) {
        let mut names: Vec<String> = self.images.emoji.keys().map(|k| format!(":{k}:")).collect();
        names.sort();
        let recent = self.recent_emoji().to_vec();
        let p = &mut self.shell.account;
        p.picker.recent(&recent);
        p.picker.server(names);
        p.picker.open();
        // The server's list, newest, replaces the one kept here.
        self.action = Some(Action::Social(stellarr_client::social::Op::Emoji));
    }
    /// The server's emoji arrived for the open grid.
    pub(crate) fn account_emoji(&mut self, names: &[String]) -> bool {
        let p = &mut self.shell.account;
        let open = p.open && p.picker.is_open();
        if open {
            p.picker.server(names.to_vec());
        }
        open
    }
    /// The grid takes the keys. A press beside it closes only it, and still
    /// counts where it landed; the button it hangs off closes it itself.
    fn account_grid_event(&mut self, e: Event, l: &Laid) -> Option<Event> {
        let grid = self.account_grid(l)?;
        let place = self.emoji_place(grid, false);
        match &e {
            Event::Move(x, y) => self.shell.account.pointer = Some((*x, *y)),
            Event::Leave => self.shell.account.pointer = None,
            _ => {}
        }
        let p = &mut self.shell.account;
        let inside = p.pointer.is_some_and(|(x, y)| grid.contains(x, y));
        match &e {
            Event::Key(Key::Escape) => {
                p.picker.close();
                p.focus = Some(Part::Emoji);
                return None;
            }
            Event::Down if !inside => {
                p.picker.close();
                if l.part_at(p.pointer) == Some(Part::Emoji) {
                    return None;
                }
                return if self.account_under(l) {
                    self.account_press(l)
                } else {
                    Some(e)
                };
            }
            Event::Up | Event::Secondary | Event::Scroll(_) if !inside => return None,
            _ => {}
        }
        if let Some(value) = p.picker.event(&e, place) {
            // Picked again, it comes off.
            let words = p.words.body.clone();
            let line = if p.emoji.as_ref() == Some(&value) {
                words
            } else {
                join(Some(&value), &words)
            };
            self.account_write(&line);
            self.shell.account.focus = Some(Part::Field);
            self.remember_emoji(&value);
        }
        if let Some(source) = self.shell.account.picker.take_preview() {
            self.emoji_gallery(source);
        }
        matches!(e, Event::Blur | Event::Leave).then_some(e)
    }

    /// Lets go of the saved tick once its time is over.
    pub(crate) fn account_tick(&mut self, now: u64) -> bool {
        let saved = &mut self.shell.account.saved;
        let over = saved.is_some_and(|until| until <= now);
        if over {
            *saved = None;
        }
        over
    }
    pub(crate) fn account_deadline(&self) -> Option<u64> {
        self.shell.account.saved
    }
    /// The pointer over the panel; None leaves it to what is under it.
    pub(crate) fn account_cursor(&self) -> Option<Cursor> {
        let l = self.account_layout()?;
        let p = &self.shell.account;
        let grid = self.account_grid(&l);
        let (x, y) = p.pointer?;
        if grid.is_some_and(|r| r.contains(x, y)) {
            return Some(Cursor::Pointer);
        }
        match p.hover {
            Some(Part::Field) => Some(Cursor::Text),
            Some(_) => Some(Cursor::Pointer),
            None => l.panel.contains(x, y).then_some(Cursor::Default),
        }
    }
    /// The caret in the status field, for the input method's window.
    pub(crate) fn account_ime(&self) -> Option<(i32, i32)> {
        if self.shell.account.focus != Some(Part::Field) {
            return None;
        }
        let l = self.account_layout()?;
        if self.account_grid(&l).is_some() {
            return None;
        }
        let w = &l.written;
        let row = w.at(w.caret);
        let y = l.words.y + w.line as i32 * (row as i32 + 1);
        Some((l.words.x + w.x(row, w.caret), y))
    }

    /// The panel for a screen reader: its box and its controls.
    pub(crate) fn account_spoken(&self) -> Option<(Rect, Vec<Spoken>)> {
        let l = self.account_layout()?;
        let p = &self.shell.account;
        let now = self.account_me().map_or("online", |m| m.presence.as_str());
        let parts = l.parts().map(|(part, rect)| {
            let (name, on) = match part {
                Part::Emoji => (
                    if p.emoji.is_some() {
                        web!("account.chooseEmoji")
                    } else {
                        web!("account.addEmoji")
                    },
                    Some(p.picker.is_open()),
                ),
                Part::Field => (web!("account.yourStatus"), None),
                Part::Act if p.dirty() => (web!("common.save"), None),
                Part::Act => (web!("account.clearStatus"), None),
                Part::Pick(i) => (choice_label(i), Some(CHOICES[usize::from(i)] == now)),
                Part::Out => (web!("common.logout"), None),
            };
            Spoken {
                part,
                rect,
                name,
                focused: p.focus == Some(part),
                on,
            }
        });
        Some((l.panel, parts.collect()))
    }
    /// The status line as it is typed.
    pub(crate) fn account_typed(&self) -> &Draft {
        &self.shell.account.words
    }
    /// A screen reader's focus on a control of the panel.
    pub(crate) fn account_focus(&mut self, part: Part) -> bool {
        let there = self
            .account_layout()
            .is_some_and(|l| l.rect(part).is_some());
        if there {
            self.account_take_focus();
            self.shell.account.focus = Some(part);
        }
        there
    }

    /// Over everything on its rail and the room, but under what opens over
    /// the whole window.
    pub(crate) fn paint_account_panel(&self, s: &mut Surface) {
        let Some(l) = self.account_layout() else {
            return;
        };
        let pose = s.play("account.panel", (), &RISE);
        s.group(pose, l.panel, |s| {
            s.shadow(l.panel, 14, 8, 24, self.appearance.tones.elev_drawer);
            s.rounded(l.panel, 14, PANEL);
            s.with_clip(l.panel, |s| {
                self.paint_status_field(s, &l);
                let inner = l.panel.width.saturating_sub(20);
                for y in l.rules {
                    let rule = self.appearance.tones.line_subtle;
                    s.border_start(Rect::new(l.panel.x + 10, y, inner, 1), rule);
                }
                for i in 0..4 {
                    self.paint_choice(s, &l, i);
                }
                self.paint_sign_out(s, &l);
            });
        });
        if let Some(grid) = self.account_grid(&l) {
            let place = self.emoji_place(grid, false);
            let picker = &self.shell.account.picker;
            let ink = self.emoji_ink(s);
            picker.draw(s, place, &ink, &self.images.emoji);
        }
    }
    /// How far a control of the panel is lit, and its outline while the
    /// keyboard is on it.
    fn account_lit(&self, s: &mut Surface, part: Part, r: Rect, radius: u32) -> f32 {
        let p = &self.shell.account;
        if p.focus == Some(part) && self.keyboard_led() {
            self.rail_ring(s, r, radius, 2, false);
        }
        let expanded = part == Part::Emoji && p.picker.is_open();
        let lit = p.hover == Some(part) || expanded;
        s.ease("account.lit", part, if lit { 1f32 } else { 0. }, FAST)
    }
    fn paint_status_field(&self, s: &mut Surface, l: &Laid) {
        let p = &self.shell.account;
        let tones = &self.appearance.tones;
        let level = |lit: f32| (lit * 255.).round() as u8;
        // The open grid has the keyboard, and it is no part of the field.
        let within =
            matches!(p.focus, Some(Part::Emoji | Part::Field | Part::Act)) && !p.picker.is_open();
        let on = s.ease("account.field", (), if within { 1f32 } else { 0. }, FAST);
        let f = l.field;
        if on > 0. {
            let ring = Rect::new(f.x - 3, f.y - 3, f.width + 6, f.height + 6);
            s.border(ring, 13, 2, fade(tones.accent_quiet, level(on)));
        }
        s.rounded(f, 10, FIELD);
        s.border(f, 10, 1, self.rail_lit(LINE, tones.line_strong, level(on)));

        let lit = level(self.account_lit(s, Part::Emoji, l.emoji, 6));
        self.rail_wash(s, l.emoji, 6, OVER, lit);
        // Half a pixel goes down and to the right, as in the browser.
        let mid = |r: Rect, size: u32| {
            let inset = (r.width as i32 - size as i32 + 1) / 2;
            (r.x + inset, r.y + inset)
        };
        let (x, y) = mid(l.emoji, 16);
        match p.emoji.as_deref() {
            None => icon(s, "smiley", x, y, 16, self.rail_lit(DIM, BODY, lit)),
            Some(e) if e.starts_with(':') => {
                images::draw_emoji(s, &self.images.emoji, e, Rect::new(x - 2, y - 2, 21, 21));
            }
            Some(e) => {
                let x = l.emoji.x + (l.emoji.width as i32 - width(e, 16) as i32) / 2;
                draw(
                    s,
                    x,
                    l.emoji.y + centred_in(16, 1600, l.emoji.height),
                    e,
                    16,
                    INK,
                );
            }
        }
        self.paint_status_words(s, l);
        if let Some((act, r)) = l.act {
            let lit = if act == Act::Saved {
                0
            } else {
                level(self.account_lit(s, Part::Act, r, r.width / 2))
            };
            self.rail_wash(s, r, r.width / 2, OVER, lit);
            let (name, size, ink) = match act {
                Act::Save => ("tick", 17, LILAC),
                Act::Saved => ("tick", 17, MINT),
                Act::Clear => ("x", 15, self.rail_lit(DIM, INK, lit)),
            };
            let (x, y) = mid(r, size);
            icon(s, name, x, y, size, ink);
        }
        if let Some((count, y)) = &l.count {
            let face = Face::new(11, 400).tabular();
            let x = f.x + f.width as i32 - 8 - face.width(count) as i32;
            face.draw(s, x, y + centred(11, 18), count, DIM);
        }
    }
    fn paint_status_words(&self, s: &mut Surface, l: &Laid) {
        let p = &self.shell.account;
        let w = &l.written;
        let (size, line) = (w.face.size(), w.line as i32);
        let drop = centred_in(size, 100 * w.line, w.line);
        if w.text.is_empty() {
            let hint = web!("account.statusPlaceholder");
            let end = l.words.x + l.words.width as i32;
            label_face(s, l.words.x, l.words.y + drop, end, hint, w.face, DIM);
        }
        let focused = p.focus == Some(Part::Field);
        let marked = if focused { p.words.selection() } else { 0..0 };
        for (i, range) in w.lines.iter().enumerate() {
            let y = l.words.y + line * i as i32;
            let text = &w.text[range.clone()];
            let mut mark = |span: &Range<usize>, top: i32, tall: u32, ink: Color| {
                let at = |p: usize| p.clamp(range.start, range.end) - range.start;
                let part = at(span.start)..at(span.end);
                if part.is_empty() {
                    return;
                }
                let mut fill =
                    |a: u32, b: u32| s.fill(Rect::new(l.words.x + a as i32, top, b - a, tall), ink);
                if bidi::directional(text) {
                    bidi::selection(text, size, part, |r| fill(r.start, r.end));
                } else {
                    fill(
                        w.face.caret_x(text, part.start),
                        w.face.caret_x(text, part.end),
                    );
                }
            };
            mark(&marked, y, w.line, BRAND);
            mark(&w.composing, y + line - 2, 1, INK);
            w.face.draw(s, l.words.x, y + drop, text, INK);
        }
        if focused && self.caret_lit(s) {
            let row = w.at(w.caret);
            // A caret is as tall as the font, on the middle of its line.
            let tall = size + (26 * size + 50) / 100;
            let y = l.words.y + line * row as i32 + (line - tall as i32) / 2;
            let ahead = w.lines[row].clone();
            let x = w
                .face
                .caret_left(&w.text[ahead.clone()], w.caret - ahead.start);
            s.fill(Rect::new(l.words.x + x as i32, y, 1, tall), INK);
        }
    }
    fn paint_choice(&self, s: &mut Surface, l: &Laid, i: u8) {
        let at = usize::from(i);
        let (r, value) = (l.picks[at], CHOICES[at]);
        let now = self.account_me().map_or("online", |m| m.presence.as_str());
        let on = value == now || face::away(value) && face::away(now);
        let lit = (self.account_lit(s, Part::Pick(i), r, 10) * 255.).round() as u8;
        self.rail_wash(s, r, 10, OVER, lit);
        // The dot's cut takes the colour it lies on.
        let ground = if self.shell.account.hover == Some(Part::Pick(i)) {
            OVER
        } else {
            PANEL
        };
        presence_mark(
            s,
            (r.x + 11, l.middle(at, 10)),
            (10, 0),
            value,
            ground,
            &self.appearance.tones,
        );
        let (face, ink) = if on {
            (Face::new(13, 550), self.rail_tone(LILAC))
        } else {
            (Face::new(13, 400), self.rail_lit(BODY, INK, lit))
        };
        let end = r.x + r.width as i32 - 8;
        let y = r.y + centred(13, r.height);
        label_face(s, r.x + 33, y, end - 25, choice_label(i), face, ink);
        if on {
            icon(s, "check", end - 16, l.middle(at, 16), 16, ink);
        }
    }
    fn paint_sign_out(&self, s: &mut Surface, l: &Laid) {
        let r = l.out;
        let lit = (self.account_lit(s, Part::Out, r, 10) * 255.).round() as u8;
        if lit > 0 {
            s.rounded(r, 10, fade(self.appearance.tones.danger_soft, lit));
        }
        let ink = self.rail_lit(DIM, RED, lit);
        icon(s, "signout", r.x + 8, l.middle(4, 16), 16, ink);
        let end = r.x + r.width as i32 - 8;
        let y = r.y + centred(13, r.height);
        let ink = self.rail_lit(BODY, RED, lit);
        let label = web!("common.logout");
        label_face(s, r.x + 33, y, end, label, Face::new(13, 400), ink);
    }
}

#[cfg(test)]
mod tests;
