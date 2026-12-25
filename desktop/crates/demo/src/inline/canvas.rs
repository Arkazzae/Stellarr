//! One walk over a message's words, for whoever asks: it draws them, finds
//! what lies under the pointer and says where the keyboard's stops are.
use super::layout::{CODE, Laid, Line, Piece, SPOILER_PAD, Set};
use super::listing::{Button, Listing, Plan};
use super::*;
use crate::appearance::Tones;
use crate::select::Part;
use crate::transcript::EntryKey;
use stellarr_ui::motion::{EASE, Pose, Timing};
use stellarr_ui::text::{Face, LineBox, baseline, mono};

/// How a message's words are drawn, beyond what they are.
#[derive(Clone, Copy)]
pub(crate) struct Look<'a> {
    pub tones: &'a Tones,
    /// The message, for what moves on it.
    pub key: EntryKey<'a>,
    /// What of it is selected.
    pub part: Option<Part>,
    /// What of it is under the pointer.
    pub lit: Option<Touch>,
    /// The block of code whose languages are listed.
    pub asks: Option<usize>,
}

/// A part of the words that answers the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Touch {
    /// A covered spoiler, which lights up.
    Spoiler(usize),
    /// A run with a note: a name, an emoji or the edited mark, by its block
    /// and its place there.
    Noted(usize, usize),
    /// The name of a bot, which opens its card, by the same two.
    Bot(usize, usize),
    /// What unfolds a long block of words.
    Fold(usize),
    /// A button of a block of code.
    Button(usize, Button),
    /// The thumb of a scrollbar of a block of code: the one along its foot,
    /// or the one at its side.
    Thumb(usize, bool),
    /// The button of the line under the words.
    Translation,
}

/// `.msg-long-text`: more than eight lines are cut at 12.8 em under a fade,
/// over a button that shows them all.
pub(super) struct Fold {
    /// The height of all the lines and of what shows of them.
    all: i32,
    cut: i32,
    /// The button's height, 3 px under the lines.
    button: i32,
    /// The least width it answers in.
    least: u32,
}
/// The letters of the button.
const FOLD: Face = Face::new(12, 600);
impl Fold {
    pub fn of(set: Set, style: Type, all: Tall) -> Option<Self> {
        // 19.2 px of text and 1 px over and under it.
        let (button, least) = if style.touch { (44, 44) } else { (21, 0) };
        (all > Tall::parts(8 * set.leading) + Tall::px(1)).then(|| Self {
            all: all.rounded() as i32,
            cut: ((128 * set.em / 10 + 32) >> 6) as i32,
            button,
            least,
        })
    }
    pub fn label(open: bool) -> &'static str {
        if open {
            web!("message.showLess")
        } else {
            web!("message.showMore")
        }
    }
    /// How tall words are at least that have a button to fold or unfold.
    pub fn least(set: Set, style: Type) -> u32 {
        let fold = Self::of(set, style, Tall::parts(8 * set.leading) + Tall::px(2));
        fold.map_or(0, |fold| fold.end(false).min(fold.end(true)) as u32)
    }
    /// How much of the lines shows while they are folded.
    pub fn cut(&self) -> i32 {
        self.cut
    }
    fn shown(&self, open: bool) -> i32 {
        if open { self.all } else { self.cut }
    }
    /// The height of the words and the button.
    pub fn end(&self, open: bool) -> i32 {
        self.shown(open) + 3 + self.button
    }
}

/// Where words `tall` end that start at pixel `y` and `rest` 1/64 px: the
/// pixel nearest to that, and what is left to it.
pub(super) fn past((y, rest): (i32, i32), tall: Tall) -> (i32, i32) {
    let end = rest + tall.in_parts() as i32;
    let down = (end + 32) >> 6;
    (y + down, end - (down << 6))
}

/// Draws `letters` leaning a quarter of their height about the baseline
/// `base`, which they reach `over` px over and `under` it. They are asked
/// for in bands, each moved right by so many 1/64 px.
pub(super) fn lean(
    s: &mut Surface,
    r: Rect,
    base: i32,
    (over, under): (i32, i32),
    letters: impl Fn(&mut Surface, i64),
) {
    let mut up = (over + 3) & !1;
    while up > -under - 2 {
        let band = Rect::new(r.x - 8, base - up, r.width + 16, 2);
        s.with_clip(band, |s| letters(s, 16 * i64::from(up - 1)));
        up -= 2;
    }
}

pub(super) struct Canvas<'a> {
    pub x: i32,
    pub y: i32,
    /// How far past `y` the words over it end, or short of it, in 1/64 px.
    pub rest: i32,
    pub set: Set,
    pub style: Type,
    /// What words without a colour of their own are drawn in.
    pub ink: Color,
    /// Whether links are underlined.
    pub underlines: bool,
    /// The block being laid out.
    pub block: usize,
    /// What of the words is selected where they have no `look`.
    pub part: Option<Part>,
    pub surface: Option<&'a mut Surface>,
    /// The part of the surface that is drawn on, when it is not all of it.
    clip: Option<Rect>,
    pub look: Option<Look<'a>>,
    pub pointer: Option<(i32, i32)>,
    pub hit: Option<Hit>,
    pub touch: Option<(Touch, Rect)>,
    /// The code under the pointer, by its block.
    pub code: Option<(usize, Plan)>,
    /// Where the words lie, when a layout is asked for that.
    pub stops: Option<stops::Laid>,
}
impl<'a> Canvas<'a> {
    pub fn new(x: i32, y: i32, column: u32, style: Type) -> Self {
        Self::set_in(x, y, Set::of(style, column), style)
    }
    pub fn set_in(x: i32, y: i32, set: Set, style: Type) -> Self {
        Self {
            x,
            y,
            rest: 0,
            set,
            style,
            ink: INK,
            underlines: false,
            block: 0,
            part: None,
            surface: None,
            clip: None,
            look: None,
            pointer: None,
            hit: None,
            touch: None,
            code: None,
            stops: None,
        }
    }
    /// The selected bytes of a line of the block's `text`, and whether the
    /// break after it is selected too.
    fn picked_on(&self, text: &str, line: Range<usize>) -> Option<(Range<usize>, bool)> {
        let part = self.part.or_else(|| self.look?.part)?;
        part.on_line(self.block, text, line)
    }
    fn on(&self, r: Rect) -> bool {
        self.pointer.is_some_and(|(x, y)| r.contains(x, y))
    }
    fn touched(&mut self, touch: Touch, r: Rect) {
        self.touch = Some((touch, r));
    }
    /// Whether anybody asks about a line `height` tall at `y`.
    fn wanted(&self, y: i32, height: u32) -> bool {
        let end = y + height as i32;
        let drawn = |s: &&mut Surface| {
            let (from, to) = match self.clip {
                Some(r) => (r.y, r.y + r.height as i32),
                None => (0, s.height() as i32),
            };
            end + 8 >= from && y - 8 < to
        };
        self.pointer.is_some_and(|(_, at)| (y..end).contains(&at))
            || self.surface.as_ref().is_some_and(drawn)
            || self.stops.is_some()
    }
    /// The lines that start less than `cut` px down.
    fn lines(&mut self, p: &Prose, laid: &Laid, cut: i32, revealed: &[bool]) {
        for line in laid.lines.iter().take_while(|line| line.y < cut) {
            if self.wanted(self.y + line.y, line.height) {
                self.line(p, laid, line, revealed);
            }
        }
    }
    /// The words of a message, folded when they are long.
    fn text(&mut self, p: &Prose, revealed: &[bool]) {
        let laid = p.laid(self.set);
        self.folding(laid.tall, p.open, |canvas, cut| {
            canvas.lines(p, &laid, cut, revealed)
        });
    }
    /// Goes past words `all` tall, whose lines from the top down to `cut`
    /// px `lines` walks.
    fn folding(&mut self, all: Tall, open: bool, lines: impl Fn(&mut Canvas, i32)) {
        let Some(fold) = Fold::of(self.set, self.style, all) else {
            lines(self, i32::MAX);
            (self.y, self.rest) = past((self.y, self.rest), all);
            return;
        };
        let top = self.y;
        let shown = fold.shown(open);
        if open {
            lines(self, i32::MAX);
        } else {
            // What is cut off answers nobody.
            let pointer = self.pointer.filter(|&(_, y)| y < top + shown);
            let pointer = std::mem::replace(&mut self.pointer, pointer);
            let surface = self.surface.take();
            lines(self, shown);
            self.pointer = pointer;
            self.surface = surface;
            self.fade(top, shown, &lines);
        }
        self.fold_button(Fold::label(open), top + shown + 3, &fold);
        self.y = top + fold.end(open);
    }
    /// Draws the lines of folded words `height` px tall, whose last 22 % go
    /// out.
    fn fade(&mut self, top: i32, height: i32, lines: &impl Fn(&mut Canvas, i32)) {
        let (x, set, style) = (self.x, self.set, self.style);
        let (block, look) = (self.block, self.look);
        let Some(s) = self.surface.as_deref_mut() else {
            return;
        };
        if top >= s.height() as i32 || top + height <= 0 {
            return;
        }
        // Slanted letters and pictures reach past the column's edges.
        let strip =
            |from: i32, to: i32| Rect::new(x - 8, top + from, set.column + 16, (to - from) as u32);
        let part = |s: &mut Surface, r: Rect| {
            s.with_clip(r, |s| {
                let mut canvas = Canvas::set_in(x, top, set, style);
                canvas.block = block;
                canvas.look = look;
                canvas.clip = Some(r);
                canvas.surface = Some(s);
                lines(&mut canvas, height);
            })
        };
        let solid = height * 78 / 100;
        part(s, strip(0, solid));
        let mut from = solid;
        while from < height {
            let to = (from + 2).min(height);
            let left = (height - (from + to) / 2) as f32 / (height - solid) as f32;
            let r = strip(from, to);
            s.group(Pose::faded(left), r, |s| part(s, r));
            from = to;
        }
    }
    fn fold_button(&mut self, label: &str, y: i32, fold: &Fold) {
        let width = FOLD.width(label);
        let r = Rect::new(self.x, y, width.max(fold.least), fold.button as u32);
        let touch = Touch::Fold(self.block);
        if let Some(stops) = &mut self.stops {
            stops.add(stops::FOLD, r);
        }
        if self.on(r) {
            self.hit = Some(Hit::Fold(self.block));
            self.touched(touch, r);
        }
        let lit = self.look.is_some_and(|look| look.lit == Some(touch));
        if let Some(s) = self.surface.as_deref_mut() {
            let line = LineBox::centred(12, r.y, r.height);
            FOLD.draw(s, r.x, line, label, LILAC);
            if lit {
                let base = r.y + (r.height as i32 - 16) / 2 + baseline(12);
                s.fill(Rect::new(r.x, base + 2, width, 1), LILAC);
            }
        }
    }
    pub fn line(&mut self, p: &Prose, laid: &Laid, line: &Line, revealed: &[bool]) {
        let top = self.y + line.y;
        let left = i64::from(self.x) << 6;
        let px = |at: i64| ((left + at + 32) >> 6) as i32;
        let across = |from: i64, to: i64| {
            let (from, to) = (px(from), px(to));
            Rect::new(from, top, (to - from).max(0) as u32, line.height)
        };
        let base = top + line.base;
        // All of a line stand on one baseline, whatever their size.
        let y = self.set.line(base, self.rest + line.rest);
        // A box round the letters: their own height and `more` over and under.
        let (ascent, descent) = (self.set.ascent(), self.set.descent());
        let round = |r: Rect, ascent: i32, descent: i32| {
            Rect::new(r.x, base - ascent, r.width, (ascent + descent) as u32)
        };
        let pieces = laid.pieces(line);
        // One box for a spoiler, whatever stands in it.
        let spoiler = |piece: &Piece| p.runs[piece.run].style.spoiler;
        for part in pieces.chunk_by(|a, b| spoiler(a) == spoiler(b)) {
            let (Some(n), [first, ..], [.., last]) = (spoiler(&part[0]), part, part) else {
                continue;
            };
            let r = across(
                first.x - first.left - SPOILER_PAD,
                last.x + last.width + last.right + SPOILER_PAD,
            );
            let covered = !revealed[n];
            if covered && self.on(r) {
                self.hit = Some(Hit::Spoiler(n));
                self.touched(Touch::Spoiler(n), r);
            }
            if let Some(s) = self.surface.as_deref_mut() {
                let color = match (covered, self.look.and_then(|look| look.lit)) {
                    (false, _) => OVER,
                    (true, Some(Touch::Spoiler(lit))) if lit == n => BODY,
                    (true, _) => DIM,
                };
                let color = match self.look {
                    Some(look) => s.ease("spoiler", (look.key, n), color, Timing::new(120, EASE)),
                    None => color,
                };
                s.rounded(round(r, ascent, descent), 4, color);
            }
        }
        let picked = self.picked_on(p.words(), line.range.clone());
        for piece in pieces {
            let run = &p.runs[piece.run];
            let st = run.style;
            let covered = st.spoiler.is_some_and(|n| !revealed[n]);
            let r = across(piece.x - piece.left, piece.x + piece.width + piece.right);
            if let Some(stops) = &mut self.stops {
                let round = round(r, ascent, descent);
                let pad = if covered { SPOILER_PAD as i32 >> 6 } else { 0 };
                let wide = round.width + 2 * pad as u32;
                stops.add(
                    run.range.start,
                    Rect::new(round.x - pad, round.y, wide, round.height),
                );
            }
            // Covered letters never reach the surface: painted and clipped,
            // they could be read from what was recorded.
            if covered {
                continue;
            }
            if self.on(r) {
                if let Some(href) = &run.href {
                    let shown = p.text[run.range.clone()].to_owned();
                    self.hit = Some(Hit::Link(href.clone(), shown));
                } else if run.bot.is_some() {
                    self.hit = Some(Hit::Bot(self.block, run.range.start));
                }
                if run.bot.is_some() {
                    self.touched(Touch::Bot(self.block, piece.run), r);
                } else if run.noted() {
                    self.touched(Touch::Noted(self.block, piece.run), r);
                }
            }
            let (set, look) = (self.set, self.look);
            let lit = Some(Touch::Bot(self.block, piece.run));
            let underlined = self.underlines && run.href.is_some()
                || run.bot.is_some() && look.is_some_and(|look| look.lit == lit);
            let mut ink = if st.strong { INK } else { self.ink };
            let Some(s) = self.surface.as_deref_mut() else {
                continue;
            };
            let tone = |of: fn(&Tones) -> Color, or| look.map_or(or, |look| of(look.tones));
            if let Some(me) = st.call {
                let (ground, on) = if me {
                    (BRAND, ON_BRAND)
                } else {
                    (tone(|t| t.accent_soft, SOFT), LILAC)
                };
                s.rounded(round(r, ascent + 1, descent + 1), 4, ground);
                ink = on;
            } else if st.code {
                // The box goes on past the end of a line that cuts it.
                let r = round(r, 14, 5);
                let from = 8 * i32::from(piece.range.start != run.range.start);
                let to = 8 * u32::from(piece.range.end != run.range.end);
                let whole = Rect::new(r.x - from, r.y, r.width + from as u32 + to, r.height);
                let edge = tone(|t| t.line_subtle, LINE);
                s.with_clip(r, |s| {
                    s.rounded(whole, 6, PANEL);
                    s.border(whole, 6, 1, edge);
                });
            } else if st.mark {
                ink = DIM;
            } else if run.href.is_some() {
                ink = LILAC;
            }
            let r = across(piece.x, piece.x + piece.width);
            let value = &p.text[piece.range.clone()];
            let face = run.face(&set);
            let start = left + piece.x;
            let letters = |s: &mut Surface, on: Option<Color>| {
                let ink = on.unwrap_or(ink);
                if let Some((icon, _)) = &run.icon {
                    let (side, margin) = set.emoji();
                    let mut at = across(piece.x + margin, piece.x + margin + side);
                    at.y = (base - set.emoji_top()).max(top);
                    at.height = ((side + 32) >> 6) as u32;
                    images::paint_icon(s, icon, at);
                } else if value == "\t" {
                } else if st.code {
                    mono::draw_beside(s, start, y, value, CODE, ink);
                } else if st.italic {
                    lean(s, r, base, (ascent, descent), |s, by| {
                        face.draw_run(s, start + by, y, value, ink)
                    });
                } else {
                    face.draw_run(s, start, y, value, ink);
                }
                if underlined {
                    s.fill(Rect::new(r.x, base + 2, r.width, 1), ink);
                }
                if st.strike {
                    let up = ((2 * set.em / 5) >> 6) as i32;
                    s.fill(Rect::new(r.x, base - up, r.width, 1), on.unwrap_or(INK));
                }
            };
            let part = picked.as_ref().and_then(|(bytes, _)| {
                let from = bytes.start.max(piece.range.start);
                let to = bytes.end.min(piece.range.end);
                (from < to).then(|| from - piece.range.start..to - piece.range.start)
            });
            match part {
                None => letters(s, None),
                Some(_) if run.icon.is_some() => {
                    letters(s, None);
                    select::tint(s, r)
                }
                Some(part) => {
                    let whole = r.x..r.x + r.width as i32;
                    let bands = if value == "\t" {
                        vec![whole]
                    } else if st.code {
                        let to = |at: usize| mono::run_advance(&value[..at], CODE) as i64;
                        let edge = |at: usize| ((start + to(at) + 32) >> 6) as i32;
                        let band = edge(part.start)..edge(part.end);
                        vec![band]
                    } else {
                        select::bands(face, value, r.x, part)
                    };
                    select::over(s, r, &bands, letters)
                }
            }
        }
        if let Some((_, true)) = picked
            && let Some(s) = self.surface.as_deref_mut()
        {
            let space = self.set.face.width(" ");
            select::line_break(s, px(line.end), top, line.height, space);
        }
    }
    fn listing(&mut self, info: &str, source: &str, listing: &Listing) {
        let at = (self.x, self.y);
        let plan = listing.plan(info, source, at, (self.set.column, self.style));
        let frame = plan.frame;
        let end = frame.y + frame.height as i32;
        let rest = self.rest + self.style.boxed() + self.style.parts(plan.rest);
        (self.y, self.rest) = past((end, rest), Tall::default());
        if let Some(stops) = &mut self.stops {
            for (button, r) in plan.buttons() {
                stops.add(button as usize, r);
            }
            stops.add(stops::VIEW, plan.view);
        }
        let under = plan.buttons().find(|(_, r)| self.on(*r));
        if let Some((button, r)) = under {
            self.hit = Some(Hit::Button(self.block, button));
            self.touched(Touch::Button(self.block, button), r);
        }
        let seen = |s: &Surface| self.y >= 0 && frame.y < s.height() as i32;
        if let Some(s) = self.surface.as_deref_mut().filter(|s| seen(s))
            && let Some(look) = self.look
        {
            listing.paint(s, &plan, (info, source), self.block, look);
        }
        if self.on(plan.view) {
            if let Some(at) = self.pointer
                && let Some((across, true)) = plan.bar_at(at)
            {
                self.touched(Touch::Thumb(self.block, across), plan.view);
            }
            self.code = Some((self.block, plan));
        }
    }
    pub fn layout(&mut self, row: &Row) {
        match &row.rich {
            Some(rich) => self.rich(rich),
            None => self.plain(&row.body),
        }
        self.translation(row.line);
    }
    fn rich(&mut self, rich: &Rich) {
        for (n, block) in rich.blocks.iter().enumerate() {
            self.block = n;
            if let Some(stops) = &mut self.stops {
                stops.block = n;
            }
            match block {
                Block::Text(p) => self.text(p, &rich.revealed),
                Block::Code {
                    lang,
                    source,
                    listing,
                } => self.listing(lang, source, listing),
            }
        }
    }
    /// Words with nothing in them to style, which need no layout kept.
    fn plain(&mut self, body: &str) {
        let (face, style) = (self.set.face, self.style);
        let lines: Vec<&str> = face.wrap(body, self.set.column).collect();
        let all = Tall::parts(lines.len() as u32 * style.leading);
        self.folding(all, false, |canvas, cut| {
            let first = canvas.y;
            for (n, line) in (0..).zip(&lines) {
                let past = Tall::parts(n * style.leading);
                let down = past.rounded();
                if down as i32 >= cut {
                    break;
                }
                let (y, leading) = (first + down as i32, style.lines(n + 1) - down);
                if !canvas.wanted(y, leading) {
                    continue;
                }
                let from = line.as_ptr() as usize - body.as_ptr() as usize;
                let picked = canvas.picked_on(body, from..from + line.len());
                let rest = canvas.rest + past.past_pixel();
                let text = canvas.set.line(y + canvas.set.base, rest);
                let x = canvas.x;
                let Some(s) = canvas.surface.as_deref_mut() else {
                    continue;
                };
                match picked {
                    None => face.draw(s, x, text, line, INK),
                    Some((bytes, past)) => {
                        let bytes = bytes.start - from..bytes.end - from;
                        let at = Rect::new(x, y, 0, leading);
                        select::over_plain(s, at, line, face, text, bytes, past)
                    }
                }
            }
        });
    }
}
