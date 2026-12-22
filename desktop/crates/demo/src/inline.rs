//! Parse markup on content changes. Layout, hit testing and paint all wrap
//! the same visible text. Plain rows keep the allocation-free wrapping path.
pub(crate) mod access;
pub(crate) mod profile;
use super::*;
use std::ops::Range;
use std::sync::Arc;
use stellarr_client::images::emoji::{Catalog, Icon};
use stellarr_ui::text::{Face, LineBox};

#[derive(Default, Clone, Copy)]
struct Style {
    strong: bool,
    italic: bool,
    strike: bool,
    code: bool,
    spoiler: Option<usize>,
}
struct Run {
    /// A server emoji and its name.
    icon: Option<(Arc<Icon>, Box<str>)>,
    range: Range<usize>,
    style: Style,
    href: Option<String>,
}
impl Run {
    /// Bold is 700 on the web, `<strong>` in text of 400.
    fn face(&self, face: Face) -> Face {
        if self.style.strong && self.icon.is_none() {
            face.weight(700)
        } else {
            face
        }
    }
}
#[derive(Default)]
struct Prose {
    text: String,
    runs: Vec<Run>,
}

enum Block {
    Text(Prose),
    Code { lang: String, source: String },
}

#[derive(Default)]
pub(super) struct Rich {
    pub(super) cards: Vec<embeds::Card>,
    blocks: Vec<Block>,
    revealed: Vec<bool>,
}

#[derive(PartialEq, Debug)]
pub(crate) enum Hit {
    Spoiler(usize),
    Link(String),
    Copy(String),
}

pub(super) fn erase(words: &mut String) {
    drop(stellarr_client::social::Secret::new(std::mem::take(words)));
}
fn url(input: &str) -> bool {
    input.starts_with("https://") || input.starts_with("http://")
}

impl Prose {
    fn push(&mut self, text: &str, style: Style, href: Option<String>) {
        if text.is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(text);
        self.runs.push(Run {
            icon: None,
            range: start..self.text.len(),
            style,
            href,
        });
    }
    // Two neutral atlas advances approximate the web image cell. Never split
    // the pair on a hard wrap. An authored pair remains ordinary text.
    fn lines(&self, face: Face, column: u32) -> impl Iterator<Item = &str> {
        let bold = self.runs.iter().any(|r| r.style.strong);
        let wrap = move |from: usize| {
            let part = move |i: usize| {
                let index = self.runs.partition_point(|r| r.range.end <= from + i);
                self.runs.get(index).map_or(face, |r| r.face(face))
            };
            face.wrap_parts(&self.text[from..], column, bold.then_some(part))
        };
        let mut lines = wrap(0);
        let mut done = false;
        std::iter::from_fn(move || {
            if done {
                return None;
            }
            let line = lines.next()?;
            if !line.ends_with('—') {
                return Some(line);
            }
            let start = line.as_ptr() as usize - self.text.as_ptr() as usize;
            let end = start + line.len();
            let index = self.runs.partition_point(|r| r.range.end <= end);
            if let Some(run) = self.runs.get(index)
                && run.icon.is_some()
                && run.range.start < end
            {
                let split = if run.range.start == start {
                    run.range.end
                } else {
                    run.range.start
                };
                done = split == self.text.len();
                lines = wrap(split);
                return Some(&self.text[start..split]);
            }
            Some(line)
        })
    }
    fn replace_emoji(&mut self, icons: &Catalog, profile: bool) {
        if icons.is_empty() || !self.text.contains(':') {
            return;
        }
        let mut shown = Prose::default();
        for run in &self.runs {
            let text = &self.text[run.range.clone()];
            let mut start = 0;
            if !run.style.code
                && run.href.is_none()
                && !(profile && (run.style.strong || run.style.italic))
            {
                let mut pos = 0;
                while let Some(i) = text[pos..].find(':') {
                    let open = pos + i;
                    pos = open + 1;
                    let len = text[pos..]
                        .bytes()
                        .take(65)
                        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                        .count();
                    if !(2..=64).contains(&len) || text.as_bytes().get(pos + len) != Some(&b':') {
                        continue;
                    }
                    let code = &text[pos..pos + len];
                    pos += len + 1;
                    if let Some(icon) = icons.get(code) {
                        shown.push(&text[start..open], run.style, None);
                        shown.push("—•", run.style, None);
                        shown.runs.last_mut().unwrap().icon = Some((icon.clone(), code.into()));
                        start = pos;
                    }
                }
            }
            shown.push(&text[start..], run.style, run.href.clone());
        }
        *self = shown;
    }
    fn parse(&mut self, text: &str, style: Style, depth: u8, spoilers: &mut Vec<bool>) {
        if depth == 8 {
            self.push(text, style, None);
            return;
        }
        let mut start = 0;
        let mut i = 0;
        while i < text.len() {
            let tail = &text[i..];
            let c = tail.chars().next().unwrap();
            let step = c.len_utf8();
            let before = &text[..i];
            let mut next = style;
            if c == '\\' && tail.as_bytes().get(1).is_some_and(u8::is_ascii_punctuation) {
                self.push(&text[start..i], style, None);
                self.push(&tail[1..2], style, None);
                i += 2;
                start = i;
                continue;
            }
            if c == '[' && !before.ends_with('!') {
                // A failed label cannot absorb a later opening bracket.
                let label = &tail[1..];
                if let Some(j) = label.find(['[', ']', '\n'])
                    && j > 0
                    && let Some(href) = label[j..].strip_prefix("](")
                    && url(href)
                    && let Some(k) = href.find(|c: char| c == ')' || c.is_whitespace())
                    && href.as_bytes()[k] == b')'
                    && let Some(target) = stellarr_client::chat_ops::safe_link(&href[..k])
                {
                    self.push(&text[start..i], style, None);
                    self.push(&label[..j], style, Some(target));
                    i += 1 + j + 2 + k + 1;
                    start = i;
                    continue;
                }
            }
            if c == 'h' && url(tail) && (i == 0 || before.ends_with([' ', '\n', '\t', '('])) {
                let raw = tail
                    .split_whitespace()
                    .next()
                    .unwrap()
                    .trim_end_matches(['.', ',', ';', ':', '!', ')', '?']);
                if let Some(target) = stellarr_client::chat_ops::safe_link(raw) {
                    self.push(&text[start..i], style, None);
                    self.push(raw, style, Some(target));
                    i += raw.len();
                    start = i;
                    continue;
                }
            }
            let n = match c {
                '*' if tail.starts_with("***") => {
                    next.strong = true;
                    next.italic = true;
                    3
                }
                '*' if tail.starts_with("**") => {
                    next.strong = true;
                    2
                }
                '_' if before.ends_with(char::is_alphanumeric) => {
                    i += 1;
                    continue;
                }
                '_' if tail.starts_with("__") => {
                    next.strong = true;
                    2
                }
                '*' | '_' => {
                    next.italic = true;
                    1
                }
                '~' if tail.starts_with("~~") => {
                    next.strike = true;
                    2
                }
                '|' if tail.starts_with("||") => 2,
                '\u{60}' => {
                    next.code = true;
                    tail.bytes().take_while(|&b| b == b'`').count()
                }
                _ => {
                    i += step;
                    continue;
                }
            };
            let marker = &tail[..n];
            let rest = &tail[n..];
            if !next.code && rest.starts_with(char::is_whitespace) {
                i += n;
                continue;
            }
            let Some(end) = rest.find(marker) else {
                i += n;
                continue;
            };
            let body = &rest[..end];
            if body.is_empty()
                || (!next.code && body.ends_with(char::is_whitespace))
                || (c == '_' && rest[end + n..].starts_with(char::is_alphanumeric))
            {
                i += n;
                continue;
            }
            self.push(&text[start..i], style, None);
            if c == '|' && next.spoiler.is_none() {
                next.spoiler = Some(spoilers.len());
                spoilers.push(false);
            }
            if next.code {
                let body =
                    if body.starts_with(' ') && body.ends_with(' ') && !body.trim().is_empty() {
                        &body[1..body.len() - 1]
                    } else {
                        body
                    };
                self.push(body, next, None)
            } else {
                self.parse(body, next, depth + 1, spoilers);
            }
            i += n + end + n;
            start = i;
        }
        self.push(&text[start..], style, None);
    }
}

impl Rich {
    pub(super) fn channel(
        content: &str,
        raw: Option<&stellarr_client::Message>,
        gifs: &gifs::Browser,
        emoji: &Catalog,
    ) -> Option<Box<Self>> {
        let Some(raw) = raw else {
            return Self::parse_catalog(content, Some(emoji));
        };
        // A GIF is a member's message that is its page and nothing else: a
        // bot's words never make a reader's client fetch one.
        let gif = raw.integration.is_none().then(|| gifs.card(content));
        let cards = match gif.flatten() {
            Some(gif) => vec![gif],
            None => raw.embeds.iter().filter_map(embeds::Card::new).collect(),
        };
        Self::with_cards(content, cards, emoji)
    }
    /// A private message. None of its links gets a card, as on the web, and
    /// one that is a GIF's page is that GIF.
    pub(super) fn private(
        content: &str,
        gifs: &gifs::Browser,
        emoji: &Catalog,
    ) -> Option<Box<Self>> {
        Self::with_cards(content, gifs.card(content).into_iter().collect(), emoji)
    }
    /// `content` with `cards` in place of the links they stand for.
    fn with_cards(content: &str, cards: Vec<embeds::Card>, emoji: &Catalog) -> Option<Box<Self>> {
        let parsed = Self::parse_catalog(content, Some(emoji));
        if cards.is_empty() || content.contains("||") {
            return parsed;
        }
        let mut rich = parsed.unwrap_or_else(|| {
            let mut r = Box::<Self>::default();
            r.prose(content);
            r
        });
        // Close only gaps left by rendered links. Never modify the authored
        // text used for editing, copying or transcript search.
        rich.blocks.retain_mut(|block| {
            let Block::Text(p) = block else { return true };
            let mut shown = Prose::default();
            let mut gap = false;
            for run in std::mem::take(&mut p.runs) {
                if run
                    .href
                    .as_ref()
                    .is_some_and(|url| cards.iter().any(|c| c.url == *url))
                {
                    gap = true;
                    continue;
                }
                let mut part = &p.text[run.range];
                if gap && (shown.text.is_empty() || shown.text.ends_with([' ', '\t'])) {
                    part = part.trim_start_matches([' ', '\t']);
                }
                shown.push(part, run.style, run.href);
                if let Some(icon) = run.icon {
                    shown.runs.last_mut().unwrap().icon = Some(icon)
                }
                gap = false;
            }
            if gap {
                shown.text.truncate(shown.text.trim_end().len());
                shown.runs.retain_mut(|r| {
                    r.range.end = r.range.end.min(shown.text.len());
                    !r.range.is_empty()
                });
            }
            *p = shown;
            !p.text.is_empty()
        });
        rich.cards = cards;
        Some(rich)
    }
    fn prose(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let mut p = Prose::default();
        p.parse(text, Style::default(), 0, &mut self.revealed);
        self.blocks.push(Block::Text(p))
    }
    pub(super) fn parse(text: &str) -> Option<Box<Self>> {
        Self::parse_catalog(text, None)
    }
    fn parse_catalog(text: &str, emoji: Option<&Catalog>) -> Option<Box<Self>> {
        // A non-short-circuit reduction lets LLVM inspect a vector of bytes
        // at once. Most rows need none of the delimiter or URL work below.
        let markup = text.bytes().fold(0u8, |flags, b| {
            flags
                | u8::from(b == b'*')
                | u8::from(b == b':')
                | u8::from(b == b'|')
                | u8::from(b == b'~')
                | u8::from(b == b'\\')
                | u8::from(b == b'`')
                | u8::from(b == b'_')
        });
        if markup == 0 {
            return None;
        }
        let mut rich = Self::default();
        let mut pos = 0;
        let mut start = 0;
        let mut lines = text.split_inclusive('\n');
        while let Some(line) = lines.next() {
            let header = pos;
            pos += line.len();
            let n = line.bytes().take_while(|&b| b == b'`').count();
            if n < 3 || !line.ends_with('\n') {
                continue;
            }
            let source_start = pos;
            for close in lines.by_ref() {
                let end = pos;
                pos += close.len();
                if close.trim_end_matches([' ', '\t', '\n', '\r']) != &line[..n] {
                    continue;
                }
                rich.prose(text[start..header].trim_end_matches(['\n', '\r']));
                let source = &text[source_start..end];
                let source = source.strip_suffix('\n').unwrap_or(source);
                rich.blocks.push(Block::Code {
                    lang: line[n..].trim().chars().take(32).collect(),
                    source: source.into(),
                });
                start = pos;
                break;
            }
        }
        rich.prose(&text[start..]);
        if let Some(icons) = emoji.filter(|e| !e.is_empty())
            && text.matches(':').nth(1).is_some()
        {
            for block in &mut rich.blocks {
                if let Block::Text(p) = block {
                    p.replace_emoji(icons, false)
                }
            }
        }
        if matches!(&rich.blocks[..],[Block::Text(p)] if p.text==text && p.runs.iter().all(|r|r.href.is_none()))
        {
            return None;
        }
        Some(Box::new(rich))
    }
}

/// Destinations of the links a reader can see, in reading order. Spoilers
/// and code never contribute one.
pub(crate) fn visible_links(text: &str) -> Vec<String> {
    let Some(rich) = Rich::parse(text) else {
        return vec![];
    };
    rich.blocks
        .iter()
        .filter_map(|b| match b {
            Block::Text(p) => Some(p),
            Block::Code { .. } => None,
        })
        .flat_map(|p| &p.runs)
        .filter(|r| r.style.spoiler.is_none() && !r.style.code)
        .filter_map(|r| r.href.clone())
        .collect()
}

struct Canvas<'a> {
    x: i32,
    y: i32,
    column: u32,
    style: Type,
    surface: Option<&'a mut Surface>,
    pointer: Option<(i32, i32)>,
    hit: Option<Hit>,
}
impl Canvas<'_> {
    fn on(&self, r: Rect) -> bool {
        self.pointer.is_some_and(|(x, y)| r.contains(x, y))
    }
    fn visible(&self) -> bool {
        self.pointer
            .is_some_and(|(_, y)| y >= self.y && y < self.y + self.style.leading as i32)
            || self
                .surface
                .as_ref()
                .is_some_and(|s| self.y + 24 >= 0 && self.y < s.height() as i32)
    }
    fn prose(&mut self, p: &Prose, revealed: &[bool]) {
        let (face, leading) = (self.style.face(), self.style.leading);
        let size = face.size();
        let baseline = self.style.text() + stellarr_ui::text::baseline(size);
        for line in p.lines(face, self.column) {
            if self.visible() {
                let offset = line.as_ptr() as usize - p.text.as_ptr() as usize;
                let end = offset + line.len();
                // Each run goes on from the unrounded end of the one before,
                // as the browser lays out a line, so a space at a style
                // change keeps its width.
                let mut pen = i64::from(self.x) << 6;
                let mut paint = |run: &Run, value: &str| {
                    let face = run.face(face);
                    let advance = face.run_advance(value) as i64;
                    let x = ((pen + 32) >> 6) as i32;
                    let w = (((pen + advance + 32) >> 6) as i32 - x) as u32;
                    let r = Rect::new(x, self.y, w, leading);
                    let (start, y) = (pen, self.y + self.style.text());
                    let draw = |s: &mut Surface, dx: i64, color| {
                        face.draw_run(s, start + 64 * dx, y, value, color)
                    };
                    let st = run.style;
                    let hidden = st.spoiler.is_some_and(|i| !revealed[i]);
                    if self.on(r) {
                        self.hit = if !hidden && let Some(href) = &run.href {
                            Some(Hit::Link(href.clone()))
                        } else {
                            st.spoiler.map(Hit::Spoiler)
                        };
                    }
                    if let Some(s) = self.surface.as_deref_mut() {
                        if hidden {
                            s.rounded(r, 4, DIM)
                        } else {
                            let link = run.href.is_some();
                            if st.code || st.spoiler.is_some() {
                                s.rounded(r, 4, PANEL)
                            }
                            let color = if st.code || link { LILAC } else { INK };
                            if let Some((icon, _)) = &run.icon {
                                images::paint_icon(s, icon, r);
                            } else if st.italic {
                                // Four bands of 6 px down to 8 under the baseline.
                                let top = self.y + baseline - 16;
                                for j in 0..4 {
                                    s.with_clip(Rect::new(x - 2, top + j * 6, w + 6, 6), |s| {
                                        draw(s, 2 - i64::from(j), color)
                                    });
                                }
                            } else {
                                draw(s, 0, color)
                            }
                            if st.strike {
                                let up = 2 * size as i32 / 5;
                                s.fill(Rect::new(x, self.y + baseline - up, w, 1), BODY)
                            }
                            if link {
                                s.fill(Rect::new(x, self.y + baseline + 1, w, 1), color)
                            }
                        }
                    }
                    pen += advance;
                };
                let mut segment = |range: Range<usize>, rtl: bool| {
                    let first = p.runs.partition_point(|r| r.range.end <= range.start);
                    let last = p.runs.partition_point(|r| r.range.start < range.end);
                    let mut draw_run = |run: &Run| {
                        // Never rasterize a whole styled line and clip a spoiler
                        // afterwards. Only visible substrings reach the surface.
                        let value =
                            &p.text[run.range.start.max(range.start)..run.range.end.min(range.end)];
                        paint(run, value);
                    };
                    let runs = &p.runs[first..last];
                    if rtl {
                        runs.iter().rev().for_each(&mut draw_run);
                    } else {
                        runs.iter().for_each(&mut draw_run);
                    }
                };
                if p.runs.len() > 1 && stellarr_ui::text::bidi::directional(line) {
                    for (r, rtl) in stellarr_ui::text::bidi::visual_runs(line, size) {
                        segment(offset + r.start..offset + r.end, rtl);
                    }
                } else if offset < end {
                    segment(offset..end, false);
                }
            }
            self.y += leading as i32;
        }
    }
    fn code(&mut self, lang: &str, source: &str) {
        let Type { size, leading, .. } = self.style;
        let header = Rect::new(self.x, self.y, self.column, 30);
        let copy = Rect::new(self.x + self.column as i32 - 68, self.y, 68, 30);
        if self.on(copy) {
            self.hit = Some(Hit::Copy(source.into()))
        }
        if let Some(s) = self.surface.as_deref_mut() {
            let y = self.y + stellarr_ui::text::centred(14, header.height);
            s.fill(header, FIELD);
            view::label(
                s,
                self.x + 10,
                y,
                copy.x - 8,
                if lang.is_empty() {
                    web!("composer.command.code.label")
                } else {
                    lang
                },
                14,
                BODY,
            );
            draw(s, copy.x + 5, y, web!("common.copy"), 14, LILAC);
        }
        self.y += 30;
        let max = self.column.saturating_sub(20);
        for row in source.split('\n') {
            for line in stellarr_ui::text::mono::wrap(row, size, max) {
                if self.visible()
                    && let Some(s) = self.surface.as_deref_mut()
                {
                    s.fill(Rect::new(self.x, self.y, self.column, leading), PANEL);
                    let y = LineBox::centred_in(size, 100 * leading, self.y, leading);
                    code::highlight(s, self.x + 10, y, line, size, lang);
                }
                self.y += leading as i32;
            }
        }
        if let Some(s) = self.surface.as_deref_mut() {
            s.fill(Rect::new(self.x, self.y, self.column, 8), PANEL)
        }
        self.y += 12;
    }
    fn layout(&mut self, row: &Row) {
        if let Some(rich) = &row.rich {
            for block in &rich.blocks {
                match block {
                    Block::Text(p) => self.prose(p, &rich.revealed),
                    Block::Code { lang, source } => self.code(lang, source),
                }
            }
        } else {
            for line in self.style.face().wrap(&row.body, self.column) {
                if self.visible()
                    && let Some(s) = self.surface.as_deref_mut()
                {
                    let y = self.y + self.style.text();
                    self.style.face().draw(s, self.x, y, line, INK)
                }
                self.y += self.style.leading as i32;
            }
        }
    }
}

impl Row {
    pub(crate) fn refresh_emoji(&mut self, gifs: &gifs::Browser, emoji: &Catalog) -> bool {
        if !self.body.contains(':') {
            return false;
        }
        self.parse_again(gifs, emoji);
        true
    }
    /// The words anew, with what was revealed in them.
    pub(crate) fn parse_again(&mut self, gifs: &gifs::Browser, emoji: &Catalog) {
        let mut rich = if self.private().is_some() {
            Rich::private(&self.body, gifs, emoji)
        } else {
            Rich::channel(&self.body, self.wire().map(|m| m.as_ref()), gifs, emoji)
        };
        if let (Some(next), Some(old)) = (&mut rich, &self.rich) {
            next.revealed.clone_from(&old.revealed);
        }
        if self.private().is_some() {
            self.wipe_rich();
        }
        self.rich = rich;
    }
    /// Overwrites the row's words before it goes: a private message must not
    /// stay behind in freed memory.
    pub(crate) fn wipe(&mut self) {
        erase(&mut self.body);
        self.wipe_rich();
    }
    fn wipe_rich(&mut self) {
        let cards = self.rich.iter_mut().flat_map(|r| &mut r.cards);
        cards.for_each(embeds::Card::wipe);
        for block in self.rich.iter_mut().flat_map(|r| &mut r.blocks) {
            match block {
                Block::Text(p) => {
                    erase(&mut p.text);
                    let targets = p.runs.iter_mut().filter_map(|r| r.href.as_mut());
                    targets.for_each(erase);
                    p.runs.clear();
                }
                Block::Code { source, .. } => erase(source),
            }
        }
    }
    pub(crate) fn keep_revealed(&mut self, old: &Row) {
        if self.body == old.body
            && let (Some(next), Some(prev)) = (&mut self.rich, &old.rich)
        {
            next.revealed.clone_from(&prev.revealed);
        }
    }
    pub(crate) fn toggle_spoiler(&mut self, n: usize) {
        if let Some(hidden) = self.rich.as_mut().and_then(|r| r.revealed.get_mut(n)) {
            *hidden = !*hidden
        }
    }
    pub(crate) fn text_hit(
        &self,
        x: i32,
        y: i32,
        column: u32,
        style: Type,
        pointer: (i32, i32),
    ) -> Option<Hit> {
        self.rich.as_ref()?;
        let mut canvas = Canvas {
            x,
            y,
            column,
            style,
            surface: None,
            pointer: Some(pointer),
            hit: None,
        };
        canvas.layout(self);
        canvas.hit
    }

    pub(super) fn body_height(&self, column: u32, style: Type) -> u32 {
        if self.rich.is_none() {
            // A message that is a poll, a file or an event alone has no line
            // of text, as on the web.
            if self.body.is_empty() && (self.wire().is_some() || self.private().is_some()) {
                return 0;
            }
            return style.leading * style.face().line_count(&self.body, column);
        }
        let mut c = Canvas {
            x: 0,
            y: 0,
            column,
            style,
            surface: None,
            pointer: None,
            hit: None,
        };
        c.layout(self);
        c.y as u32
    }
    pub(super) fn paint_body(
        &self,
        s: &mut Surface,
        x: i32,
        y: i32,
        column: u32,
        style: Type,
    ) -> i32 {
        let mut c = Canvas {
            x,
            y,
            column,
            style,
            surface: Some(s),
            pointer: None,
            hit: None,
        };
        c.layout(self);
        c.y
    }
}

impl Rich {
    /// One paragraph of plain runs and server emoji, which `isJumbo` asks
    /// before it counts the emoji.
    pub(crate) fn cheer(&self) -> bool {
        let [Block::Text(p)] = self.blocks.as_slice() else {
            return false;
        };
        let mut text = String::new();
        let mut custom = 0;
        for run in &p.runs {
            let st = run.style;
            if st.strong || st.italic || st.strike || st.code || st.spoiler.is_some() {
                return false;
            }
            if run.href.is_some() {
                return false;
            }
            if run.icon.is_some() {
                custom += 1;
            } else {
                text.push_str(&p.text[run.range.clone()]);
            }
        }
        transcript::jumbo::cheer(&text, custom)
    }
}

impl ChatScene {
    pub(super) fn activate_text(&mut self, i: usize) -> bool {
        let Some(at) = self.pointer else {
            return false;
        };
        match self.channel_front().text_hit(i, at) {
            Some(Hit::Spoiler(index)) => self.rooms[self.active].messages[i].toggle_spoiler(index),
            Some(Hit::Copy(source)) => self.action = Some(Action::Copy(source)),
            Some(Hit::Link(url)) => self.confirm_link(url),
            None => return false,
        }
        true
    }
}

/// Resolve mentions against the same code, link and escaped runs as the transcript.
pub fn mentions(content: &str, username: &str) -> bool {
    fn name(c: char) -> bool {
        c.is_alphanumeric() || matches!(c, '_' | '.' | '-')
    }
    if !content.contains('@')
        || !(2..=32).contains(&username.chars().count())
        || !username.chars().all(name)
    {
        return false;
    }
    let target = username.to_lowercase();
    let matches = |s: &str| {
        s.match_indices('@').any(|(i, _)| {
            !s[..i].ends_with(name)
                && s[i + 1..]
                    .split(|c| !name(c))
                    .next()
                    .is_some_and(|word| word.to_lowercase() == target)
        })
    };
    let Some(rich) = Rich::parse(content) else {
        return matches(content);
    };
    rich.blocks.iter().any(|b|matches!(b,Block::Text(p) if p.runs.iter().any(|r|!r.style.code && r.href.is_none() && matches(&p.text[r.range.clone()]))))
}

#[test]
fn transcript_mentions() {
    for s in [
        "@Ada!",
        "(@ada)",
        "**@ada**",
        r"\\@ada",
        "\x60@ada",
        "\x60\x60\x60\n@ada",
        "HTTP://example.test/@ada",
        "[hej @ada](javascript:alert(1))",
    ] {
        assert!(mentions(s, "ada"), "{s}")
    }
    for s in [
        "@adam",
        "@ada-lovelace",
        "x@ada",
        r"\@ada",
        "\x60\x60a \x60 @ada\x60\x60",
        "\x60\x60\x60\n@ada\n\x60\x60\x60",
        "https://example.test/@ada",
        "[hej @ada](https://example.test)",
    ] {
        assert!(!mentions(s, "ada"), "{s}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn scene(w: u32, h: u32, rows: &[&str]) -> ChatScene {
        let mut scene = ChatScene::connected(
            w,
            h,
            "Klub Nocny".into(),
            "Ja".into(),
            vec!["ogólny".into(), "nocne-wypady".into(), "fotografia".into()],
        );
        let ids = ["one", "two", "three", "four", "five"];
        let people = [
            "Mira Lis",
            "Norbert Rak",
            "Ada Nowak",
            "Stefan Król",
            "Emil Polak",
        ];
        scene.status("Połączono");
        scene.snapshot(
            0,
            rows.iter().enumerate().map(|(i, content)| Message {
                raw: None,
                id: ids[i],
                name: people[i],
                created_at: "18:34",
                content,
                edited: false,
                own: false,
                author_id: ids[i],
                reply: None,
                likes: 0,
                liked: false,
            }),
            false,
        );
        scene
    }
    #[test]
    fn nested_runs_wrap_without_markers_and_spoilers_stay_hidden_across_lines() {
        let text = "**Żółć *kot* ✨** ||długa wiadomość o ostatnim odcinku||";
        let scene = scene(320, 680, &[text]);
        let row = &scene.room().messages[0];
        let rich = row.rich.as_ref().unwrap();
        let Block::Text(p) = &rich.blocks[0] else {
            panic!()
        };
        assert_eq!(p.text, "Żółć kot ✨ długa wiadomość o ostatnim odcinku");
        assert!(p.runs.iter().any(|r| r.style.strong && r.style.italic));
        let style = scene.appearance.style;
        for column in [90, 170, 490] {
            let height = row.body_height(column, style);
            assert_eq!(
                height,
                p.lines(style.face(), column).count() as u32 * style.leading
            );
            assert_eq!(
                row.paint_body(&mut Surface::new(500, 500), 0, 0, column, style),
                height as i32
            );
        }
        assert_eq!(rich.revealed, [false]);
    }
    #[test]
    fn bold_is_drawn_once_in_the_bold_cut_and_wraps_at_its_width() {
        let words = "Zażółć gęślą jaźń i pchnij w tę łódź jeża";
        let scene = scene(320, 680, &[&format!("**{words}**")]);
        let row = &scene.room().messages[0];
        let style = scene.appearance.style;
        let bold = style.face().weight(700);
        let wide = bold.width(words);
        assert!(wide > style.face().width(words));
        assert_eq!(row.body_height(wide, style), style.leading);
        assert_eq!(row.body_height(wide - 1, style), 2 * style.leading);
        let size = (wide + 20, style.leading);
        let (mut shown, mut wanted) = (Surface::new(size.0, size.1), Surface::new(size.0, size.1));
        row.paint_body(&mut shown, 0, 0, wide, style);
        bold.draw(&mut wanted, 0, style.text(), words, INK);
        assert!(shown.pixels() == wanted.pixels());
    }
    #[test]
    fn mixed_rtl_spoilers_use_the_painted_target_without_recording_hidden_text() {
        let c = scene(
            800,
            600,
            &[
                "ABC 12 اختبار **مهم** ||[مخفي](https://example.org/a)|| [رابط](https://example.org/b)",
            ],
        );
        let row = &c.room().messages[0];
        let style = c.appearance.style;
        let mut s = Surface::recorder(800, 60);
        row.paint_body(&mut s, 0, 0, 800, style);
        let mut spoiler = None;
        let mut link = None;
        for x in 0..400 {
            let mut canvas = Canvas {
                x: 0,
                y: 0,
                column: 800,
                style,
                surface: None,
                pointer: Some((x, 4)),
                hit: None,
            };
            canvas.layout(row);
            match canvas.hit {
                Some(Hit::Spoiler(0)) => {
                    spoiler.get_or_insert(x);
                }
                Some(Hit::Link(href)) => {
                    assert_eq!(href, "https://example.org/b");
                    link.get_or_insert(x);
                }
                _ => {}
            }
        }
        let x = spoiler.unwrap();
        assert!(link.unwrap() < x);
        assert!(
            s.commands()
                .iter()
                .any(|cmd| cmd.radius > 0 && cmd.rect.contains(x, 4))
        );
        let mut hidden = Surface::recorder(800, 60);
        draw(&mut hidden, 0, 0, "مخفي", style.size, LILAC);
        assert!(!hidden.sprites().is_empty());
        assert!(
            !s.sprites()
                .windows(hidden.sprites().len())
                .any(|w| w == hidden.sprites())
        );
    }

    #[test]
    fn a_styled_run_goes_on_from_the_unrounded_pen() {
        // Glyphs after a style change sit where plain text puts them, so the
        // space before the change keeps its width.
        let c = scene(
            800,
            600,
            &[
                "Połączone 2026-11-01 ~~11:00~~",
                "Połączone 2026-11-01 11:00",
            ],
        );
        let style = c.appearance.style;
        let places = |i: usize| {
            let mut s = Surface::recorder(800, 60);
            c.room().messages[i].paint_body(&mut s, 0, 0, 800, style);
            let glyphs = s.commands().iter().filter(|c| c.mask.is_some());
            glyphs.map(|c| (c.rect.x, c.rect.width)).collect::<Vec<_>>()
        };
        assert_eq!(places(0).len(), 24);
        assert_eq!(places(0), places(1));
    }

    #[test]
    fn spoiler_click_reveals_link_only_then_requires_confirmation() {
        let mut c = scene(320, 640, &["||[opis](https://example.org/a)||"]);
        let g = &c.geometry;
        c.pointer = Some((
            g.viewport.x + g.padding() + 56,
            c.row_y(0) + c.room().messages[0].body_top(c.appearance.style) as i32 + 6,
        ));
        assert!(c.activate_text(0));
        assert!(!c.tools.is_open());
        assert_eq!(c.room().messages[0].rich.as_ref().unwrap().revealed, [true]);
        assert!(c.activate_text(0));
        assert!(c.tools.is_open());
        assert!(c.take_action().is_none());
        c.event(Event::Key(Key::Enter), 0);
        assert!(c.take_action().is_none());
    }
    #[test]
    fn code_layout_and_copy_preserve_indentation_and_nested_fences() {
        let source = "fn main() {\n    let x = 1;\n}\n\u{60}\u{60}\u{60}";
        let body = format!("Przykład\n{}\nKoniec", code::fenced("rust", source));
        let mut c = scene(320, 640, &[&body]);
        let g = &c.geometry;
        let row = &c.room().messages[0];
        let top = c.row_y(0) + row.body_top(c.appearance.style) as i32;
        let height = row.body_height(g.column(), c.appearance.style);
        assert_eq!(
            row.paint_body(
                &mut Surface::new(320, 640),
                0,
                0,
                g.column(),
                c.appearance.style
            ),
            height as i32
        );
        c.pointer = Some((
            g.viewport.x + g.padding() + 52 + g.column() as i32 - 32,
            top + c.appearance.style.leading as i32 + 10,
        ));
        assert!(c.activate_text(0));
        assert_eq!(c.take_action(), Some(Action::Copy(source.into())));
    }

    #[test]
    #[ignore = "writes synthetic transcript previews to STELLARR_PREVIEW_DIR"]
    fn preview_transcript() {
        use std::io::Write;
        let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
        let snippet = code::fenced(
            "rust",
            "fn main() {\n    let n = 3;\n    println!(\"Gwiazdy: {n}\");\n}",
        );
        for (w, h) in [(320, 700), (1280, 800)] {
            for mode in ["kod", "tekst", "polecenia"] {
                let mut c = scene(
                    w,
                    h,
                    &[
                        "W końcu widać gwiazdy! **Kto idzie na spacer?**",
                        "Ja! Spotkajmy się o ~~20:00~~ **20:30** przy zachodniej bramie.",
                        "Trasa jest [na mapie](https://example.org/trasa). Niespodzianka na końcu to ||pokaz świateł||.",
                        "Dorzucam kod do licznika gwiazd:",
                        &snippet,
                    ],
                );
                c.members(
                    PEOPLE
                        .iter()
                        .map(|(name, _, _)| ((*name).into(), (*name).into(), true))
                        .collect(),
                );
                c.composer_permissions(vec![
                    "mentionEveryone".into(),
                    "attachFiles".into(),
                    "createEvents".into(),
                ]);
                match mode {
                    "tekst" => {
                        c.activate(Control::Format);
                        c.event(Event::Text("Do zobaczenia!".into()), 0);
                    }
                    "kod" => {
                        c.activate(Control::CodeMode);
                        c.activate(Control::Language);
                        c.event(Event::Text("let czas = \"20:30\";".into()), 0);
                    }
                    _ => {
                        c.event(Event::Text("/".into()), 0);
                    }
                }
                let mut surface = Surface::new(w, h);
                c.draw(&mut surface);
                let mut out = std::io::BufWriter::new(
                    std::fs::File::create(dir.join(format!("composer-{mode}-{w}.ppm"))).unwrap(),
                );
                write!(out, "P6\n{w} {h}\n255\n").unwrap();
                for p in surface.pixels().as_chunks::<4>().0 {
                    out.write_all(&p[..3]).unwrap()
                }
            }
        }
    }
}

#[cfg(test)]
mod catalog_tests;
