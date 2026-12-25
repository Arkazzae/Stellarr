//! A message's words: what the web's grammar makes of them, read again only
//! when they change, and laid out only when the width or the letters do.
//! Rows of nothing but words wrap without a layout of their own.
pub(crate) mod access;
mod blocks;
mod canvas;
mod grammar;
mod layout;
mod listing;
mod nodes;
mod notes;
pub(crate) mod profile;
pub(crate) mod select;
pub(crate) mod stops;
mod translated;
use super::*;
use crate::select::List;
pub(crate) use blocks::{CodeMenu, CodeThumb, Turning};
use canvas::{Canvas, Fold};
pub(crate) use canvas::{Look, Touch};
use grammar::Kind;
pub(crate) use grammar::space;
use layout::Laid;
use listing::Listing;
pub(crate) use listing::{Button, Row as CodeRow, bits, draw_inked, inked, px, reach};
pub(crate) use nodes::{Bots, People, outside_fences, prose};
use nodes::{Node, Segment, Words};
use std::cell::RefCell;
use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;
use stellarr_client::chat_ops::safe_link;
use stellarr_client::images::emoji::{Catalog, Icon};
use stellarr_ui::text::{Face, breaks};

#[derive(Default, Clone, Copy, PartialEq, Debug)]
struct Style {
    strong: bool,
    italic: bool,
    strike: bool,
    code: bool,
    spoiler: Option<usize>,
    /// A call on somebody: on you, or a group you are in, when true.
    call: Option<bool>,
    /// The edited mark, which nobody wrote.
    mark: bool,
}
struct Run {
    /// A server emoji and its name. One character stands for it in the text.
    icon: Option<(Arc<Icon>, Box<str>)>,
    /// The name of the member or the bot called on.
    shown: Option<Box<str>>,
    /// Whose messages the bot's are that is called on: its card opens.
    bot: Option<Box<str>>,
    range: Range<usize>,
    style: Style,
    href: Option<String>,
}
impl Run {
    /// Whether it says something of itself under the pointer.
    fn noted(&self) -> bool {
        self.icon.is_some() || self.shown.is_some() || self.style.mark
    }
}
/// The character a server emoji stands for in the text, as a picture does in
/// a browser's.
const PICTURE: &str = "\u{fffc}";

#[derive(Default)]
pub(crate) struct Prose {
    text: String,
    runs: Vec<Run>,
    laid: RefCell<Laid>,
    /// The reader asked for all of a long text.
    open: bool,
}

enum Block {
    Text(Prose),
    Code {
        lang: String,
        source: String,
        listing: Listing,
    },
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
    /// An address and the words that lead to it.
    Link(String, String),
    /// Shows the rest of a long block of words, or hides it.
    Fold(usize),
    /// A button of a block of code.
    Button(usize, Button),
    /// Translates the message, or turns between its two languages.
    Translation,
    /// Opens the card of the bot called on, by the block of its name and
    /// where it starts there.
    Bot(usize, usize),
}

pub(super) fn erase(words: &mut String) {
    drop(stellarr_client::social::Secret::new(std::mem::take(words)));
}
/// What messages are read with besides their own words.
#[derive(Clone, Copy)]
pub(crate) struct Reading<'a> {
    pub gifs: &'a gifs::Browser,
    pub emoji: &'a Catalog,
    pub people: &'a People,
    /// None where a message calls no bot: in a thread and in private.
    pub bots: Option<&'a Bots>,
    pub translations: &'a translation::Translations,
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
            shown: None,
            bot: None,
            range: start..self.text.len(),
            style,
            href,
        });
    }
    /// Adds `nodes` as runs in `style`, with each spoiler counted in
    /// `spoilers`.
    fn write(&mut self, nodes: Vec<Node>, style: Style, spoilers: &mut Vec<bool>) {
        for node in nodes {
            match node {
                Node::Text(text) => self.push(&text, style, None),
                Node::Code(text) => self.push(
                    &text,
                    Style {
                        code: true,
                        ..style
                    },
                    None,
                ),
                Node::Link { href, text } => self.push(&text, style, safe_link(&href)),
                Node::Mention {
                    text,
                    me,
                    shown,
                    bot,
                } => {
                    let call = Some(me);
                    self.push(&text, Style { call, ..style }, None);
                    if let Some(run) = self.runs.last_mut() {
                        run.shown = shown.map(Into::into);
                        run.bot = bot.map(Into::into);
                    }
                }
                Node::Emoji(icon, code) => {
                    self.push(PICTURE, style, None);
                    if let Some(run) = self.runs.last_mut() {
                        run.icon = Some((icon, code.into()));
                    }
                }
                Node::Styled(kind, inner) => {
                    let mut style = style;
                    match kind {
                        Kind::Strong => style.strong = true,
                        Kind::Emphasis => style.italic = true,
                        Kind::Strike => style.strike = true,
                        Kind::Spoiler if style.spoiler.is_none() => {
                            style.spoiler = Some(spoilers.len());
                            spoilers.push(false);
                        }
                        Kind::Spoiler => {}
                    }
                    self.write(inner, style, spoilers);
                }
            }
        }
    }
    /// The text without the edited mark after it.
    fn words(&self) -> &str {
        match self.runs.last() {
            Some(run) if run.style.mark => &self.text[..run.range.start],
            _ => &self.text,
        }
    }
}

/// Whether nothing in `text` needs more than wrapping at its spaces, by its
/// bytes alone. A non-short-circuit reduction lets LLVM look at a vector of
/// them at once.
fn bare(text: &str) -> bool {
    let marked = text.bytes().fold(false, |marked, b| {
        marked
            | (b == b'*')
            | (b == b':')
            | (b == b'|')
            | (b == b'~')
            | (b == b'\\')
            | (b == b'`')
            | (b == b'_')
            | (b == b'@')
            | (b == b'-')
            | (b == b'?')
            | (b == b'(')
            | (b == b'[')
            | (b == b'{')
            | (b == b'<')
            | ((b < b' ') & (b != b'\n'))
            | (b == 0xc2)
            | (b >= 0xe2)
    });
    !marked && !indented(text)
}
/// Whether a line of `text` starts with spaces, which the web keeps and
/// [Face::wrap] leaves out.
fn indented(text: &str) -> bool {
    text.starts_with(' ') || text.contains("\n ")
}
/// Whether [Face::wrap] breaks `text` where the web does: at spaces alone.
fn wraps_at_spaces(text: &str) -> bool {
    !text.contains(['\t', '\r'])
        && !indented(text)
        && breaks(text).all(|at| text[..at].ends_with(' '))
}

impl Rich {
    /// `body` with nothing in it to style.
    fn plain(body: &str) -> Box<Self> {
        let mut p = Prose::default();
        p.push(body, Style::default(), None);
        Box::new(Self {
            blocks: vec![Block::Text(p)],
            ..Self::default()
        })
    }
    /// What the reader has done to these words, done to `next`, the same
    /// `body` read anew: spoilers uncovered, long ones unfolded and code
    /// opened, scrolled or coloured another way.
    fn pass_on(&self, next: &mut Option<Box<Self>>, body: &str) {
        let open = |block: &Block| matches!(block, Block::Text(p) if p.open);
        if next.is_none() && self.blocks.iter().any(open) {
            *next = Some(Self::plain(body));
        }
        let Some(next) = next else { return };
        if next.revealed.len() == self.revealed.len() {
            next.revealed.clone_from(&self.revealed);
        }
        for pair in self.blocks.iter().zip(&mut next.blocks) {
            match pair {
                (Block::Text(old), Block::Text(p)) => p.open = old.open,
                (Block::Code { listing: old, .. }, Block::Code { listing, .. }) => {
                    listing.follow(old)
                }
                _ => {}
            }
        }
    }
    /// Overwrites the words before they go.
    fn wipe(&mut self) {
        self.cards.iter_mut().for_each(embeds::Card::wipe);
        for block in &mut self.blocks {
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
    /// The words and cards of a message, or None for words that need
    /// nothing but wrapping.
    pub(super) fn channel(
        content: &str,
        raw: Option<&stellarr_client::Message>,
        edited: bool,
        by: Reading,
    ) -> Option<Box<Self>> {
        let mut words = Words {
            emoji: Some(by.emoji).filter(|icons| !icons.is_empty()),
            people: Some(by.people),
            bots: by.bots,
            ..Words::default()
        };
        let Some(raw) = raw else {
            return Self::read(content, words, vec![], &HashSet::new(), edited);
        };
        words.everyone = raw.mentions_everyone;
        words.here = raw.mentions_here;
        words.marked = raw.integration.is_some();
        // A GIF is a member's message that is its page and nothing else: a
        // bot's words never make a reader's client fetch one.
        if !words.marked
            && let Some(gif) = by.gifs.card(content)
        {
            return Some(Self::gif(gif));
        }
        let covered = covered_links(content);
        let shown = |url: &str| !covered.iter().any(|link| url.starts_with(link.as_str()));
        let previews = raw.embeds.iter().filter(|e| shown(&e.url));
        let previews = previews.filter_map(|e| Some((e.url.as_str(), embeds::Card::new(e)?)));
        let (urls, cards): (HashSet<_>, Vec<_>) = previews.unzip();
        Self::read(content, words, cards, &urls, edited)
    }
    /// A private message. None of its links gets a card, as on the web, and
    /// one that is a GIF's page is that GIF. It calls on nobody. A bot's is
    /// `marked`, as in a channel.
    pub(super) fn private(content: &str, by: Reading, marked: bool) -> Option<Box<Self>> {
        if !marked && let Some(gif) = by.gifs.card(content) {
            return Some(Self::gif(gif));
        }
        let words = Words {
            emoji: Some(by.emoji).filter(|icons| !icons.is_empty()),
            marked,
            ..Words::default()
        };
        Self::read(content, words, vec![], &HashSet::new(), false)
    }
    fn gif(card: embeds::Card) -> Box<Self> {
        Box::new(Self {
            cards: vec![card],
            ..Self::default()
        })
    }
    /// Words that stand on their own: a draft just sent, or a sample.
    pub(super) fn parse(text: &str, edited: bool) -> Option<Box<Self>> {
        Self::read(text, Words::default(), vec![], &HashSet::new(), edited)
    }
    fn read(
        content: &str,
        words: Words,
        cards: Vec<embeds::Card>,
        urls: &HashSet<&str>,
        edited: bool,
    ) -> Option<Box<Self>> {
        let alone = !edited && cards.is_empty();
        if alone && bare(content) {
            return None;
        }
        let mut rich = Self {
            cards,
            ..Self::default()
        };
        for segment in nodes::segments(content) {
            match segment {
                Segment::Prose(text) => {
                    let mut nodes = nodes::parse(text, words);
                    if !urls.is_empty() {
                        nodes = nodes::without_links(nodes, urls);
                    }
                    let mut p = Prose::default();
                    p.text.reserve(text.len());
                    p.write(nodes, Style::default(), &mut rich.revealed);
                    if !p.text.is_empty() {
                        rich.blocks.push(Block::Text(p));
                    }
                }
                Segment::Code { info, source } => rich.blocks.push(Block::Code {
                    lang: info.chars().take(32).collect(),
                    source: source.into(),
                    listing: Listing::default(),
                }),
            }
        }
        if edited {
            // The mark goes on the last words. Code alone carries none.
            let last = rich.blocks.iter_mut().rev().find_map(|block| match block {
                Block::Text(p) => Some(p),
                Block::Code { .. } => None,
            });
            if let Some(p) = last {
                let mark = Style {
                    mark: true,
                    ..Style::default()
                };
                p.push(web!("message.edited"), mark, None);
            }
        } else if alone
            && let [Block::Text(p)] = rich.blocks.as_slice()
            && let [run] = p.runs.as_slice()
            && (run.style, &run.href, p.text.as_str()) == (Style::default(), &None, content)
            && run.icon.is_none()
            && wraps_at_spaces(content)
        {
            return None;
        }
        Some(Box::new(rich))
    }
}

/// Destinations of the links under spoilers, whose cards would give them
/// away. The server reads the bars after an address as a part of it.
fn covered_links(text: &str) -> Vec<String> {
    let rich = text.contains("||").then(|| Rich::parse(text, false));
    let blocks = rich.flatten().map_or_else(Vec::new, |rich| rich.blocks);
    let runs = blocks.into_iter().flat_map(|block| match block {
        Block::Text(p) => p.runs,
        Block::Code { .. } => vec![],
    });
    runs.filter(|run| run.style.spoiler.is_some())
        .filter_map(|run| run.href)
        .collect()
}

/// Destinations of the links a reader can see, in reading order. Spoilers
/// and code never contribute one.
pub(crate) fn visible_links(text: &str) -> Vec<String> {
    let Some(rich) = Rich::parse(text, false) else {
        return vec![];
    };
    let prose = rich.blocks.iter().filter_map(|b| match b {
        Block::Text(p) => Some(p),
        Block::Code { .. } => None,
    });
    prose
        .flat_map(|p| &p.runs)
        .filter(|r| r.style.spoiler.is_none() && !r.style.code)
        .filter_map(|r| r.href.clone())
        .collect()
}

impl Row {
    /// What `words`, the message's own or their translation, look like here.
    fn reading_of(&self, words: &str, by: Reading) -> Option<Box<Rich>> {
        if let Some(private) = self.private() {
            Rich::private(words, by, private.bot)
        } else {
            let raw = self.wire().map(|m| m.as_ref());
            Rich::channel(words, raw, self.edited, by)
        }
    }
    /// Reads the words anew, by what the reader knows now. An uncovered
    /// spoiler stays so.
    pub(crate) fn read_again(&mut self, by: Reading) {
        let old = self.rich.take();
        self.rich = self.reading_of(&self.body, by);
        self.translate(by);
        if let Some(mut old) = old {
            old.pass_on(&mut self.rich, &self.body);
            if self.private().is_some() {
                old.wipe();
            }
        }
    }
    /// Overwrites the row's words before it goes: a private message must not
    /// stay behind in freed memory.
    pub(crate) fn wipe(&mut self) {
        erase(&mut self.body);
        if let Some(rich) = &mut self.rich {
            rich.wipe();
        }
    }
    /// Goes on as `old`, the row of the same message, was left.
    pub(crate) fn keep_opened(&mut self, old: &Row) {
        if self.body == old.body
            && let Some(old) = &old.rich
        {
            old.pass_on(&mut self.rich, &self.body);
        }
    }
    /// Whether the long block `n` of words shows them all.
    fn unfolded(&self, n: usize) -> bool {
        let block = self.rich.as_ref().and_then(|rich| rich.blocks.get(n));
        matches!(block, Some(Block::Text(p)) if p.open)
    }
    /// Shows all of the long block `n` of words, or folds it.
    fn turn_fold(&mut self, n: usize) {
        let body = &self.body;
        let rich = self.rich.get_or_insert_with(|| Rich::plain(body));
        if let Some(Block::Text(p)) = rich.blocks.get_mut(n) {
            p.open = !p.open;
        }
    }
    pub(crate) fn toggle_spoiler(&mut self, n: usize) {
        if let Some(hidden) = self.rich.as_mut().and_then(|r| r.revealed.get_mut(n)) {
            *hidden = !*hidden
        }
    }
    /// What lies under the pointer in the words laid out from `x`, `y`: what
    /// a press opens there, and what answers the pointer alone.
    fn under(
        &self,
        (x, y): (i32, i32),
        column: u32,
        style: Type,
        pointer: (i32, i32),
    ) -> (Option<Hit>, Option<(Touch, Rect)>) {
        let mut canvas = Canvas::new(x, y, column, style);
        canvas.pointer = Some(pointer);
        canvas.layout(self);
        (canvas.hit, canvas.touch)
    }
    pub(crate) fn text_hit(
        &self,
        x: i32,
        y: i32,
        column: u32,
        style: Type,
        pointer: (i32, i32),
    ) -> Option<Hit> {
        self.under((x, y), column, style, pointer).0
    }
    pub(crate) fn text_touch(
        &self,
        x: i32,
        y: i32,
        column: u32,
        style: Type,
        pointer: (i32, i32),
    ) -> Option<(Touch, Rect)> {
        self.under((x, y), column, style, pointer).1
    }

    /// How tall the words are drawn.
    pub(super) fn body_height(&self, column: u32, style: Type) -> u32 {
        self.body_tall(column, style).rounded()
    }
    /// How tall they are laid out.
    pub(super) fn body_tall(&self, column: u32, style: Type) -> Tall {
        if self.rich.is_none() {
            // A message that is a poll, a file or an event alone has no line
            // of text, as on the web.
            if self.body.is_empty() && (self.wire().is_some() || self.private().is_some()) {
                return Tall::px(0);
            }
            let lines = style.face().line_count(&self.body, column);
            let all = Tall::parts(lines * style.leading);
            let fold = Fold::of(layout::Set::of(style, column), style, all);
            let words = fold.map_or(all, |fold| Tall::px(fold.end(false) as u32));
            return words.grown(self.line.tall(column, style) as i32);
        }
        let mut canvas = Canvas::new(0, 0, column, style);
        canvas.layout(self);
        Tall::parts(((canvas.y << 6) + canvas.rest) as u32)
    }
    /// Draws the words from `x`, `y` and says where they end.
    pub(super) fn paint_body(
        &self,
        s: &mut Surface,
        x: i32,
        y: i32,
        column: u32,
        style: Type,
        look: Look,
    ) -> i32 {
        let mut canvas = Canvas::new(x, y, column, style);
        canvas.surface = Some(s);
        canvas.look = Some(look);
        canvas.layout(self);
        canvas.y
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
            // Words with a style, a link or the edited mark make no cheer.
            if run.style != Style::default() || run.href.is_some() {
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
    /// Reads the words of the messages `which` picks anew, in one channel or
    /// in every one and in the open conversation, and in the open thread, and
    /// keeps the reader's place.
    pub(crate) fn read_words_again(
        &mut self,
        room: Option<usize>,
        which: impl Fn(&Row) -> bool + Copy,
    ) {
        let by = Reading {
            gifs: &self.gifs,
            emoji: &self.images.emoji,
            people: &self.people,
            bots: Some(&self.callable),
            translations: &self.translations,
        };
        let (column, style) = (self.geometry.column(), self.appearance.style);
        for (index, shown) in self.rooms.iter_mut().enumerate() {
            if room.is_some_and(|room| room != index) {
                continue;
            }
            for (i, row) in shown.messages.iter_mut().enumerate() {
                if which(row) {
                    row.read_again(by);
                    shown.timeline.set_height(i, row.height(column, style));
                }
            }
        }
        let by = Reading { bots: None, ..by };
        if room.is_none() {
            self.social.read_again(by, which);
        }
        if let Some((channel, rows)) = self.panel.open_thread_rows()
            && room.is_none_or(|room| room == channel)
        {
            let rows = rows.iter_mut().filter(|row| which(row));
            rows.for_each(|row| row.read_again(by));
            self.reflow_thread();
        }
    }
    pub(super) fn activate_text(&mut self, i: usize) -> bool {
        let Some(at) = self.pointer else {
            return false;
        };
        let hit = self.channel_front().text_hit(i, at);
        let found = hit.is_some();
        if let Some(hit) = hit {
            self.follow_text(List::Front, i, hit);
        }
        found
    }
    /// Does what a press on a part of the words of row `i` asks for.
    pub(crate) fn follow_text(&mut self, list: List, i: usize, hit: Hit) {
        match hit {
            Hit::Translation => return self.turn_translation(list, i),
            Hit::Bot(block, at) => return self.open_called_bot(i, block, at),
            _ => {}
        }
        let Some(row) = self.listed_row(list, i) else {
            return;
        };
        match hit {
            Hit::Translation | Hit::Bot(..) => {}
            Hit::Spoiler(n) => return row.toggle_spoiler(n),
            Hit::Link(url, shown) => return self.follow_link(url, &shown),
            Hit::Fold(n) => row.turn_fold(n),
            Hit::Button(n, button) => {
                let id = row.word_key(i);
                let rich = row.rich.as_mut();
                let Some(Block::Code {
                    lang,
                    source,
                    listing,
                }) = rich.and_then(|rich| rich.blocks.get_mut(n))
                else {
                    return;
                };
                match button {
                    Button::Copy => {
                        listing.say_copied();
                        self.action = Some(Action::Copy(source.clone()));
                        return;
                    }
                    Button::Language => {
                        let shown = listing.language(lang, source);
                        return self.ask_code_language(list, id, n, shown);
                    }
                    Button::More => listing.turn(),
                }
            }
        }
        self.refit_words(list, i);
    }
    /// The row `i` of the open channel, of the open conversation or of the
    /// thread beside the channel.
    pub(crate) fn listed_row(&mut self, list: List, i: usize) -> Option<&mut Row> {
        match list {
            List::Front => self.rooms.get_mut(self.active)?.messages.get_mut(i),
            List::Private => self.social.talk_row(i),
            List::Thread => self.panel.open_thread_rows()?.1.get_mut(i),
            // A card has words but no messages.
            List::Card => None,
        }
    }
    /// Fits row `i` to words that got taller or shorter.
    fn refit_words(&mut self, list: List, i: usize) {
        match list {
            List::Front => {}
            List::Private => return self.social.refit_row(i),
            List::Thread => return self.reflow_thread(),
            List::Card => return,
        }
        let (column, style) = (self.geometry.column(), self.appearance.style);
        let room = &mut self.rooms[self.active];
        let height = room.messages[i].height(column, style);
        room.timeline.set_height(i, height);
        self.refresh();
    }
}

/// Whether a message calls on `username`, read as the transcript shows it.
pub fn mentions(content: &str, username: &str) -> bool {
    nodes::calls(content, username)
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
    use layout::Set;
    use select::Worded;
    pub(super) fn paint(row: &Row, s: &mut Surface, column: u32, style: Type) -> i32 {
        let tones = crate::appearance::Tones::default();
        let look = Look {
            tones: &tones,
            key: (transcript::Source::Channel, 0, "", 0),
            part: None,
            lit: None,
            asks: None,
        };
        row.paint_body(s, 0, 0, column, style, look)
    }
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
            assert_eq!(height, p.laid(Set::of(style, column)).tall.rounded());
            assert_eq!(
                paint(row, &mut Surface::new(500, 500), column, style),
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
        assert_eq!(row.body_height(wide, style), style.lines(1));
        assert_eq!(row.body_height(wide - 1, style), style.lines(2));
        let size = (wide + 20, style.lines(1));
        let (mut shown, mut wanted) = (Surface::new(size.0, size.1), Surface::new(size.0, size.1));
        paint(row, &mut shown, wide, style);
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
        paint(row, &mut s, 800, style);
        let mut spoiler = None;
        let mut link = None;
        for x in 0..400 {
            match row.text_hit(0, 0, 800, style, (x, 4)) {
                Some(Hit::Spoiler(0)) => {
                    spoiler.get_or_insert(x);
                }
                Some(Hit::Link(href, shown)) => {
                    assert_eq!((&*href, &*shown), ("https://example.org/b", "رابط"));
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
            paint(&c.room().messages[i], &mut s, 800, style);
            let glyphs = s.commands().iter().filter(|c| c.mask.is_some());
            glyphs.map(|c| (c.rect.x, c.rect.width)).collect::<Vec<_>>()
        };
        assert_eq!(places(0).len(), 24);
        assert_eq!(places(0), places(1));
    }

    #[test]
    fn a_click_on_a_spoiler_shows_its_link_and_the_next_opens_it() {
        let mut c = scene(320, 640, &["||[opis](https://example.org/a)||"]);
        let g = &c.geometry;
        c.pointer = Some((
            g.viewport.x + g.padding() + 56,
            c.row_y(0) + c.room().messages[0].body_top(c.appearance.style) as i32 + 6,
        ));
        assert!(c.activate_text(0));
        assert!(!c.tools.is_open());
        assert_eq!(c.room().messages[0].rich.as_ref().unwrap().revealed, [true]);
        assert!(c.take_action().is_none());
        assert!(c.activate_text(0));
        let opened = Action::OpenWeb("https://example.org/a".into());
        assert_eq!(c.take_action(), Some(opened));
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
        let mut s = Surface::new(320, 640);
        let end = paint(row, &mut s, g.column(), c.appearance.style);
        assert_eq!(end, height as i32);
        // The copy button, in the head's right corner.
        c.pointer = Some((
            g.viewport.x + g.padding() + 52 + g.column() as i32 - 20,
            top + c.appearance.style.lines(1) as i32 + 6 + 20,
        ));
        assert!(c.activate_text(0));
        assert_eq!(c.take_action(), Some(Action::Copy(source.into())));
    }

    #[test]
    fn only_words_with_nothing_to_them_go_without_a_layout() {
        let kept = |text| Rich::parse(text, false).is_some();
        for plain in [
            "Cześć wszystkim!",
            "Co tam? Widzimy się o 8 — jak zawsze…",
            "Raz,\ndwa i 100 %.",
            "snake_case i 2 * 3 * 4",
        ] {
            assert!(!kept(plain), "{plain}");
        }
        for laid in [
            "**raz**",
            "wysoko-wydajny",
            "raz\n  dwa",
            "raz\tdwa",
            " raz",
            "漢字かな",
            "https://a.example",
        ] {
            assert!(kept(laid), "{laid}");
        }
        assert!(Rich::parse("Cześć", true).is_some());
    }
    #[test]
    fn the_edited_mark_follows_the_last_words_and_is_none_of_them() {
        let mut c = scene(800, 600, &["Zmienione słowa"]);
        let row = &mut c.rooms[0].messages[0];
        row.edited = true;
        row.rich = Rich::parse(&row.body, true);
        let style = Type::default();
        let set = Set::of(style, 400);
        assert_eq!(row.body_height(400, style), style.lines(1));
        assert_eq!(row.blocks().collect::<Vec<_>>(), ["Zmienione słowa"]);
        assert_eq!(row.words_end().byte, "Zmienione słowa".len());
        assert_eq!(row.spoken_body(), "Zmienione słowa (edytowano)");
        let Block::Text(p) = &row.rich.as_ref().unwrap().blocks[0] else {
            panic!()
        };
        let laid = p.laid(set);
        let [words, mark] = laid.pieces(&laid.lines[0]) else {
            panic!()
        };
        assert_eq!(mark.x, words.x + words.width + 6 * 64);
        drop(laid);
        // Code has no words to carry it.
        assert_eq!(Rich::parse("```\nx\n```", true).unwrap().blocks.len(), 1);
        // Words after code carry it, those before it don't.
        let rich = Rich::parse("raz\n```\nx\n```\ndwa", true).unwrap();
        let marked = rich.blocks.iter().map(|block| match block {
            Block::Text(p) => p.words().len() < p.text.len(),
            Block::Code { .. } => false,
        });
        assert_eq!(marked.collect::<Vec<_>>(), [false, false, true]);
    }
    #[test]
    fn a_name_lights_up_for_a_member_and_a_groups_word_with_the_servers_stamp() {
        let wire = |everyone| {
            Arc::new(stellarr_client::Message {
                id: "m".into(),
                content: "@Ada i @everyone".into(),
                created_at: "2026-12-22T10:00:00Z".into(),
                mentions_everyone: everyone,
                ..Default::default()
            })
        };
        let show = |c: &mut ChatScene, m: &Arc<stellarr_client::Message>| {
            let row = Message {
                raw: Some(m),
                id: &m.id,
                name: "Mira",
                created_at: &m.created_at,
                content: &m.content,
                edited: false,
                own: false,
                author_id: "mira",
                reply: None,
                likes: 0,
                liked: false,
            };
            c.snapshot(0, [row], false);
        };
        // Each call: its words, and whether it is on the reader.
        let calls = |c: &ChatScene| -> Vec<(String, bool)> {
            let rich = c.room().messages[0].rich.as_ref();
            let blocks = rich.into_iter().flat_map(|rich| &rich.blocks);
            blocks
                .filter_map(|block| match block {
                    Block::Text(p) => Some(p),
                    Block::Code { .. } => None,
                })
                .flat_map(|p| p.runs.iter().map(|run| (&p.text[run.range.clone()], run)))
                .filter_map(|(text, run)| Some((text.to_owned(), run.style.call?)))
                .collect()
        };
        let call = |text: &str, me| (text.to_owned(), me);
        let mut c = scene(800, 600, &[]);
        show(&mut c, &wire(false));
        assert_eq!(calls(&c), []);
        c.mention_members(&[stellarr_client::Member {
            id: "a".into(),
            username: "ada".into(),
            display_name: "Ada Nowak".into(),
            ..Default::default()
        }]);
        assert_eq!(calls(&c), [call("@Ada", false)]);
        show(&mut c, &wire(true));
        assert_eq!(calls(&c), [call("@Ada", false), call("@everyone", true)]);
        c.me_id("a".into());
        assert_eq!(calls(&c), [call("@Ada", true), call("@everyone", true)]);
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
                        let rust = crate::code::languages::Language::Rust;
                        c.rooms[0].draft.code.language = Some(rust);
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
mod block_tests;
#[cfg(test)]
mod catalog_tests;
