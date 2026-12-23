//! What a message shows for its links, after the web's `.att-embed`,
//! `.att-vembed` and `.att-giphy`: a page's card, a video's picture with a
//! play mark and a GIF that is the whole message. A card stands in for an
//! address no longer written out, so a press on it opens that address; a
//! video plays in its card where the app has a player for it (`players`).
use super::*;
use crate::appearance::rows::{px, snap};
use crate::chat_ops::Film;
use crate::chat_ops::parts::{Shape, boxed};
use crate::transcript::Front;
use crate::view::label_face;
use std::{cell::Cell, sync::Arc};
use stellarr_client::{
    Message as Wire,
    chat_ops::{Embed, players, preview_destination},
    images,
};
use stellarr_ui::{
    icons::draw as icon,
    motion::{BASE, FAST, Pose, STANDARD, Timing},
    paint::Picture,
    text::{Face, LineBox, baseline},
};

/// `--att-w`: no card is wider.
const MOST: u32 = 420;
/// `.att`: the space over every card.
const GAP: u32 = 6;
/// `.emb-text`: the space round a page's words and between them.
const PAGE_PAD: (u32, u32) = (13, 11);
const PAGE_GAP: u32 = 3;
/// `.emb-thumb` beside the words: how wide its column is and the least it
/// is tall, then both in a small window.
const THUMB: (u32, u32) = (118, 104);
const THUMB_SLIM: (u32, u32) = (88, 88);
/// `.full-image .emb-thumb`'s most.
const FULL_TALL: u32 = 280;
/// `.ve-meta`'s padding.
const META_PAD: (u32, u32) = (12, 10);
/// `.ve-play-inline`: its padding, its icon and the space after that.
const INLINE_PAD: (u32, u32) = (9, 6);
const INLINE_ICON: (u32, u32) = (14, 7);
/// `.att-giphy-fallback`: its padding with the hairline, and its gap.
const NOTICE_PAD: u32 = 13;
const NOTICE_GAP: u32 = 12;

const HOST: Face = Face::new(11, 600).tracking(40);
const TITLE: Face = Face::new(14, 600);
const WORDS: Face = Face::regular(12);
const SMALL: Face = Face::regular(11);
const VIDEO: Face = Face::new(13, 550);
const INLINE: Face = Face::new(12, 600);

/// `--veil` and `--on-veil`, the same under every theme.
const VEIL: Color = Color::rgba(10, 10, 10, 191);
pub(super) const ON_VEIL: Color = rgb(242, 242, 242);
/// The shade over a video's picture, and `--veil-soft` under the pointer.
const SHADE: Color = Color::rgba(0, 0, 0, 51);
const VEIL_SOFT: Color = Color::rgba(10, 10, 10, 31);

/// Lines under one another whose heights need not be whole pixels, counted
/// in hundredths.
#[derive(Default)]
struct Lines(u32);
impl Lines {
    /// The next line, for text of `size`, `line` hundredths tall.
    fn place(&mut self, size: u32, line: u32) -> LineBox {
        let at = LineBox::below(size, line, 0, self.0 as i32);
        self.0 += line;
        at
    }
    fn skip(&mut self, px: u32) {
        self.0 += 100 * px
    }
    fn px(&self) -> u32 {
        (self.0 + 50) / 100
    }
    /// What all of them are over that, in 1/64 px.
    fn over(&self) -> i32 {
        (self.0 as i32 - 100 * self.px() as i32) * 64 / 100
    }
}
/// The same of a height in pixels, laid out `whole` pixels tall.
fn over(tall: f64, whole: u32) -> i32 {
    (64. * (tall - f64::from(whole))) as i32
}
/// The page's own leading on a line of `size`, in hundredths of a pixel.
fn leading(size: f64, style: Type) -> u32 {
    (100. * size * style.measure().1).round() as u32
}

/// What a press on a part of a card does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Act {
    /// Nothing: the rest of a card whose edge lights under the pointer.
    #[default]
    Rest,
    /// Opens the address.
    Open,
    /// Plays a video's link.
    Play,
    /// Gives the keyboard to the player in the video's place.
    Player,
    /// Opens a GIF over the whole window.
    View,
    /// Loads the one GIF while GIPHY is off.
    Show,
}
/// A press on a card, ready to be carried out.
pub(super) enum Press {
    Open(String),
    Play(Film),
    /// The message whose player gets the keyboard, and which card of it.
    Player(String, usize),
    /// A GIF, what it shows and its page.
    View(String, String, String),
    Show(String),
}

/// Where a card's parts are, from its corner.
#[derive(Clone, Copy, Default)]
struct Layout {
    width: u32,
    height: u32,
    /// What it is taller than that, or lower, in 1/64 px.
    rest: i32,
    /// The picture, empty without one.
    art: Rect,
    /// The words' corner and how wide they may get.
    words: (i32, i32, u32),
    /// The parts that take the pointer, the ones on top first; an empty one
    /// is not there.
    acts: [(Act, Rect); 2],
}
/// What a [Layout] was made for, and whether its video plays in it.
type Fitted = (u32, Type, Option<Shape>, bool);

/// What a GIF's card shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GifState {
    /// GIPHY is off and nobody asked for this one.
    Held,
    /// The instance has nothing to fetch it with.
    Gone,
    /// The GIF, or its place until it is in.
    Shown,
}
struct Gif {
    id: String,
    /// The instance's own provider by name; GIPHY without one.
    custom: Option<String>,
    state: GifState,
}
impl Gif {
    /// The words of the link to its page while there is no picture.
    fn open(&self) -> String {
        match &self.custom {
            None => web!("attachment.openGiphy").into(),
            Some(name) => tr_fmt!("Otwórz w serwisie {}", "Open in {}", "Auf {} öffnen", name),
        }
    }
    fn alt(&self) -> String {
        match &self.custom {
            None => web!("gif.untitled").into(),
            Some(name) => tr_fmt!("GIF z serwisu {}", "GIF from {}", "GIF von {}", name),
        }
    }
    /// Why there is no picture; None while there is or may be one.
    fn notice(&self, shape: Option<Shape>) -> Option<&'static str> {
        match self.state {
            GifState::Held => Some(web!("attachment.giphyHeld")),
            GifState::Gone => Some(web!("attachment.gifUnavailable")),
            GifState::Shown => {
                (shape == Some(Shape::Broken)).then(|| web!("attachment.gifUnavailable"))
            }
        }
    }
    fn layout(&self, column: u32, style: Type, shape: Option<Shape>) -> Layout {
        let width = column.min(MOST);
        if let Some(words) = self.notice(shape) {
            return self.fallback(width, style, words);
        }
        // As much of a pixel as the browser keeps of a line's height.
        let caption = (64 * leading(11., style) / 100) as i32;
        let ((art, tall), seen) = match shape {
            Some(Shape::Known(w, h)) => (boxed((w, h), (width, style.gif_tall), style), true),
            // A guess, 4:3 inside the hairline, until the size is known.
            _ => {
                let inside = width.saturating_sub(2);
                let art = (width, (inside * 3 + 2) / 4 + 2);
                // Its shape is that of what the border leaves.
                let tall = px(2) + 48 * inside as i32 + style.boxed() / 4;
                ((art, tall), false)
            }
        };
        let whole = tall + px(4) + caption;
        let height = snap(whole);
        let mut l = Layout {
            width,
            height: height as u32,
            rest: whole - px(height),
            art: Rect::new(0, 0, art.0, art.1),
            ..Layout::default()
        };
        if seen {
            let link = Rect::new(0, art.1 as i32 + 4, width, snap(caption) as u32);
            l.acts = [(Act::View, l.art), (Act::Open, link)];
        }
        l
    }
    /// `.att-giphy-fallback`: the words with the actions at the far end, or
    /// under them where they would leave the words no room.
    fn fallback(&self, width: u32, style: Type, words: &str) -> Layout {
        let line = leading(13., style);
        let inner = width.saturating_sub(2 * NOTICE_PAD);
        let show = match self.state {
            GifState::Held => VIDEO.width(web!("attachment.giphyShow")),
            _ => 0,
        };
        let open = VIDEO.width(&self.open());
        let actions = open + show + NOTICE_GAP * u32::from(show > 0);
        let beside = inner.saturating_sub(actions + NOTICE_GAP);
        let under = beside < 100;
        let room = if under { inner } else { beside };
        let count = wrap(words, 13, room).count() as u32;
        let tall = (count * line + 50) / 100;
        let row = line.div_ceil(100);
        let (x, y) = if under {
            (NOTICE_PAD, NOTICE_PAD + tall + 4)
        } else {
            let over = tall.saturating_sub(row) / 2;
            (
                width.saturating_sub(NOTICE_PAD + actions),
                NOTICE_PAD + over,
            )
        };
        let end = x + actions;
        let link = Rect::new((end - open) as i32, y as i32, open, row);
        Layout {
            width,
            height: 2 * NOTICE_PAD + tall + if under { 4 + row } else { 0 },
            rest: style.boxed() + style.parts(over(f64::from(count * line) / 100., tall)),
            words: (NOTICE_PAD as i32, NOTICE_PAD as i32, room),
            acts: [
                (Act::Show, Rect::new(x as i32, y as i32, show, row)),
                (Act::Open, link),
            ],
            ..Layout::default()
        }
    }
}

enum Kind {
    /// A page, `true` with its picture whole over the words.
    Page(bool),
    /// A video, by its provider's name.
    Video(String),
    Gif(Gif),
}
pub(super) struct Card {
    pub(super) url: String,
    kind: Kind,
    /// The page's host without its `www.`.
    host: String,
    title: String,
    description: String,
    /// The server's copy of the page's picture.
    thumb: Option<String>,
    /// The address of a video's player, where the app has one.
    player: Option<String>,
    layout: Cell<Option<(Fitted, Layout)>>,
}
fn clean(value: &str, max: usize) -> String {
    value
        .chars()
        .take(max)
        .map(|c| {
            if c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}') {
                ' '
            } else {
                c
            }
        })
        .collect()
}
impl Card {
    /// The GIF `id` its message's whole text, `page`, leads to.
    pub(super) fn gif(page: &str, id: &str, custom: Option<&str>, state: GifState) -> Self {
        Self {
            url: page.into(),
            kind: Kind::Gif(Gif {
                id: id.into(),
                custom: custom.map(|name| clean(name, 60)),
                state,
            }),
            host: String::new(),
            title: String::new(),
            description: String::new(),
            thumb: None,
            player: None,
            layout: Cell::default(),
        }
    }
    pub(super) fn new(e: &Embed) -> Option<Self> {
        let (url, host) = preview_destination(&e.url)?;
        let host = host.to_lowercase();
        let host = host.strip_prefix("www.").unwrap_or(&host).to_owned();
        let video = e.kind == "video" && e.provider_id.is_some();
        let copy = |url: &Option<String>| url.clone().filter(|url| images::valid(url));
        let animation = copy(&e.animation_url);
        let moves = animation.is_some();
        let thumb = animation.or_else(|| copy(&e.thumbnail_url));
        if !video && e.title.is_none() && e.description.is_none() && thumb.is_none() {
            return None;
        }
        let kind = if video {
            Kind::Video(match e.provider.as_str() {
                "youtube" => "YouTube".into(),
                "vimeo" => "Vimeo".into(),
                other => clean(other, 60),
            })
        } else {
            let pictured = e.provider == "gif" || matches!(&*host, "tenor.com" | "klipy.com");
            Kind::Page(moves || thumb.is_some() && pictured)
        };
        // A video without a title goes without; a page has its host.
        let title = e.title.as_deref().unwrap_or(if video { "" } else { &host });
        Some(Self {
            title: clean(title, 256),
            description: clean(e.description.as_deref().unwrap_or(""), 512),
            kind,
            url,
            host,
            thumb,
            player: video.then(|| players::address(e)).flatten(),
            layout: Cell::default(),
        })
    }
    /// Overwrites the address of a GIF from a private message, see
    /// [Row::wipe].
    pub(super) fn wipe(&mut self) {
        inline::erase(&mut self.url);
        if let Kind::Gif(g) = &mut self.kind {
            inline::erase(&mut g.id);
        }
    }
    /// What a reader hears of it where it has no control of its own.
    pub(super) fn told(&self) -> String {
        match &self.kind {
            Kind::Page(_) => format!("{} ({})", self.title, self.host),
            Kind::Video(label) if self.title.is_empty() => label.clone(),
            Kind::Video(label) => format!("{} ({label})", self.title),
            Kind::Gif(g) => g.notice(None).map_or_else(|| g.alt(), str::to_owned),
        }
    }
    /// The address of its video's player, where the app has one.
    pub(super) fn player(&self) -> Option<&str> {
        self.player.as_deref()
    }
    /// What its video is called: its title, else its provider.
    pub(super) fn film_title(&self) -> &str {
        match &self.kind {
            Kind::Video(label) if self.title.is_empty() => label,
            _ => &self.title,
        }
    }
    /// The server's copy of the page's picture, by its path.
    pub(super) fn thumb(&self) -> Option<&str> {
        self.thumb.as_deref()
    }
    /// The GIF to fetch from its provider.
    pub(super) fn loads(&self) -> Option<&str> {
        match &self.kind {
            Kind::Gif(g) if g.state == GifState::Shown => Some(&g.id),
            _ => None,
        }
    }
    /// What its row knows its picture's shape by.
    fn picture(&self) -> Option<&str> {
        match self.kind {
            Kind::Gif(_) => Some(&self.url),
            _ => self.thumb(),
        }
    }
    /// Whether its height hangs on the picture known as `id`.
    pub(super) fn pictures(&self, id: &str) -> bool {
        self.picture() == Some(id)
    }

    fn layout(&self, column: u32, style: Type, shape: Option<Shape>, plays: bool) -> Layout {
        let fitted = (column, style, shape, plays);
        if let Some((had, l)) = self.layout.get()
            && had == fitted
        {
            return l;
        }
        let l = match &self.kind {
            Kind::Page(full) => self.page(column, style, shape, *full),
            Kind::Video(label) => self.video(column, style, label, plays),
            Kind::Gif(g) => g.layout(column, style, shape),
        };
        self.layout.set(Some((fitted, l)));
        l
    }
    /// `.att-embed`: the words alone, beside a picture that fills its column
    /// (`.rich`), or under one shown whole, when the card is only as wide as
    /// it needs (`.full-image`). The title is never cut, the description
    /// stops at two lines.
    fn page(&self, column: u32, style: Type, shape: Option<Shape>, full: bool) -> Layout {
        let (pad_x, pad_y) = PAGE_PAD;
        let mut width = column.min(MOST);
        let known = match shape {
            Some(Shape::Known(w, h)) if w > 0 && h > 0 => Some((f64::from(w), f64::from(h))),
            _ => None,
        };
        let (tile, least) = match (full || self.thumb.is_none(), style.slim) {
            (true, _) => (0, 0),
            (_, true) => THUMB_SLIM,
            _ => THUMB,
        };
        let (mut stage, mut rest) = ((0, 0), 0);
        if full {
            // As wide as the picture at its tallest or the words on one
            // line, where the column lets it.
            let shown = known.map(|(w, h)| w.min(f64::from(FULL_TALL) * w / h));
            let words = HOST
                .fit(&self.host.to_uppercase())
                .max(TITLE.fit(&self.title))
                .max(WORDS.fit(&self.description))
                + 2 * pad_x;
            let natural = words.max(shown.map_or(0, |w| w.ceil() as u32)) + 2;
            width = width.min(natural);
            if let (Some((w, h)), Some(shown)) = (known, shown) {
                let shown = shown.min(f64::from(width.saturating_sub(2)));
                stage = (shown.round() as u32, (shown * h / w).round() as u32);
                rest = over(shown * h / w, stage.1);
            }
        }
        let max = width.saturating_sub(2 + tile + 2 * pad_x);
        let mut text = Lines::default();
        text.skip(2 * pad_y);
        self.page_words(&mut text, style, max, |_, _, _, _| {});
        // A picture in the column keeps its shape or more.
        let tall = known.map_or(0, |(w, h)| (f64::from(tile) * h / w).round() as u32);
        if text.px() >= least.max(tall) {
            rest += text.over()
        }
        let text = text.px();
        let body = text.max(least).max(tall);
        let height = 2 + stage.1 + body;
        let art = if full {
            let side = width.saturating_sub(2 + stage.0) / 2;
            Rect::new(1 + side as i32, 1, stage.0, stage.1)
        } else {
            Rect::new(1, 1, tile, body)
        };
        let over = 1 + stage.1 + (body - text) / 2 + pad_y;
        Layout {
            width,
            height,
            rest: style.boxed() + style.parts(rest),
            art,
            words: ((1 + tile + pad_x) as i32, over as i32, max),
            acts: [
                (Act::Open, Rect::new(0, 0, width, height)),
                Default::default(),
            ],
        }
    }
    /// A page's words line by line, each with its place, its face and what
    /// it is; `text` goes on by their height.
    fn page_words(
        &self,
        text: &mut Lines,
        style: Type,
        max: u32,
        mut line: impl FnMut(LineBox, Face, Word, &str),
    ) {
        let y = text.place(11, leading(11., style));
        line(y, HOST, Word::Host, &self.host.to_uppercase());
        text.skip(PAGE_GAP);
        for title in TITLE.wrap(&self.title, max) {
            line(text.place(14, 1890), TITLE, Word::Title, title);
        }
        if self.description.is_empty() {
            return;
        }
        text.skip(PAGE_GAP);
        let mut lines = WORDS.wrap(&self.description, max);
        if let Some(first) = lines.next() {
            line(text.place(12, 1800), WORDS, Word::Description, first);
        }
        if let Some(second) = lines.next() {
            let y = text.place(12, 1800);
            if lines.next().is_none() {
                line(y, WORDS, Word::Description, second);
            } else {
                let cut = format!("{}…", second.trim_end());
                let cut = shell::ellipsize_face(&cut, WORDS, max);
                line(y, WORDS, Word::Description, &cut);
            }
        }
    }
    /// `.att-vembed`: a 16:9 picture or player over the words, or the words
    /// and a button when the provider gave no picture (`.compact`).
    fn video(&self, column: u32, style: Type, label: &str, plays: bool) -> Layout {
        let (pad_x, pad_y) = META_PAD;
        let width = column.min(MOST);
        let inside = width.saturating_sub(2);
        let stage = match self.thumb {
            None if !plays => 0,
            _ => (inside * 9 + 8) / 16,
        };
        let max = inside.saturating_sub(2 * pad_x);
        let top = 1 + stage + pad_y;
        let mut text = Lines::default();
        self.video_words(&mut text, style, max, stage > 0, |_, _, _, _| {});
        let act = if plays { Act::Player } else { Act::Play };
        // What a thinner border leaves makes the picture wider and taller.
        let share = if stage > 0 { 16 - 9 } else { 16 };
        let mut l = Layout {
            width,
            height: 0,
            rest: style.boxed() * share / 16,
            art: Rect::new(1, 1, inside, stage),
            words: ((1 + pad_x) as i32, top as i32, max),
            acts: [(act, Rect::default()), Default::default()],
        };
        if stage > 0 {
            l.acts[0].1 = l.art;
        } else {
            // Its margin takes in the one under the title.
            text.skip(if self.title.is_empty() { 9 } else { 7 });
            let (side, over) = INLINE_PAD;
            let wide = 2 * side + INLINE_ICON.0 + INLINE_ICON.1 + INLINE.width(&play_in(label));
            let tall = 2 * over + (leading(12., style) + 50) / 100;
            let tall = if style.touch { tall.max(44) } else { tall };
            let y = (top + text.px()) as i32;
            l.acts[0].1 = Rect::new(l.words.0, y, wide.min(max), tall);
            text.skip(tall);
        }
        l.height = top + text.px() + pad_y + 1;
        let picture = match stage {
            0 => 0,
            _ => over(f64::from(9 * inside) / 16., stage),
        };
        l.rest += style.parts(picture + text.over());
        l.acts[1].1 = Rect::new(0, 0, width, l.height);
        l
    }
    /// [Self::page_words] for a video, all of them under its `stage`. Its
    /// domain stands on a line of the message's own size.
    fn video_words(
        &self,
        text: &mut Lines,
        style: Type,
        max: u32,
        stage: bool,
        mut line: impl FnMut(LineBox, Face, Word, &str),
    ) {
        let size = style.measure().0;
        let body = size.round() as u32;
        let y = text.place(body, leading(size, style));
        line(y, SMALL, Word::Host, &self.host);
        if !self.title.is_empty() {
            text.skip(2);
            for title in VIDEO.wrap(&self.title, max) {
                line(
                    text.place(13, leading(13., style)),
                    VIDEO,
                    Word::Title,
                    title,
                );
            }
            text.skip(2);
        }
        if stage && !self.description.is_empty() {
            for words in WORDS.wrap(&self.description, max) {
                line(text.place(12, 1800), WORDS, Word::Description, words);
            }
        }
    }
}
/// Which of a card's words a line belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Word {
    Host,
    Title,
    Description,
}
fn play_in(label: &str) -> String {
    tr_fmt!("Odtwórz w {}", "Play in {}", "In {} abspielen", label)
}
fn moved(r: Rect, by: Rect) -> Rect {
    Rect::new(r.x + by.x, r.y + by.y, r.width, r.height)
}

impl Row {
    pub(super) fn cards(&self) -> &[Card] {
        self.rich.as_ref().map_or(&[], |r| r.cards.as_slice())
    }
    /// The layout of its `n`th card.
    fn card_layout(&self, n: usize, card: &Card, column: u32, style: Type) -> Layout {
        let shape = card.picture().and_then(|id| self.found(id));
        card.layout(column, style, shape, self.plays(n))
    }
    pub(super) fn preview_height(&self, column: u32, style: Type) -> u32 {
        let cards = self.cards().iter().enumerate();
        cards
            .map(|(n, card)| GAP + self.card_layout(n, card, column, style).height)
            .sum()
    }
    /// What they are over that, in 1/64 px.
    pub(super) fn preview_rest(&self, column: u32, style: Type) -> i32 {
        let cards = self.cards().iter().enumerate();
        cards
            .map(|(n, card)| self.card_layout(n, card, column, style).rest)
            .sum()
    }
    /// The cards under a message's text and where each is.
    fn card_rects(&self, area: Rect, style: Type) -> impl Iterator<Item = (&Card, Layout, Rect)> {
        let mut y = area.y;
        self.cards().iter().enumerate().map(move |(n, card)| {
            let l = self.card_layout(n, card, area.width, style);
            let r = Rect::new(area.x, y + GAP as i32, l.width, l.height);
            y += (GAP + l.height) as i32;
            (card, l, r)
        })
    }
}

/// A card as it is drawn.
#[derive(Clone, Copy)]
struct Shown<'a> {
    card: &'a Card,
    l: Layout,
    r: Rect,
    /// Its message, whether that is a channel's or an open thread's, and its
    /// place among the message's cards.
    id: (&'a str, bool, usize),
    /// What the pointer is on.
    hot: Option<Act>,
    /// Whether the press that began there still holds.
    held: bool,
}
impl Shown<'_> {
    fn at(&self, act: Act) -> Rect {
        let found = self.l.acts.iter().find(|(a, _)| *a == act);
        moved(found.map_or_else(Rect::default, |(_, r)| *r), self.r)
    }
}

impl ChatScene {
    /// What takes the pointer on the cards of `row`: the card's place among
    /// them, what a press does and where.
    fn row_targets(&self, row: &Row, area: Rect) -> Vec<(usize, Act, Rect)> {
        let mut list = vec![];
        let cards = row.card_rects(area, self.appearance.style);
        for (n, (card, l, r)) in cards.enumerate() {
            for (act, at) in l.acts {
                if at.width == 0 {
                    continue;
                }
                let mut at = moved(at, r);
                // The link under a GIF is as wide as its words.
                if act == Act::Open
                    && l.art.width > 0
                    && let Kind::Gif(g) = &card.kind
                {
                    at.width = at.width.min(SMALL.width(&self.gif_caption(g)));
                }
                list.push((n, act, at));
            }
        }
        list
    }
    fn gif_alt(&self, g: &Gif) -> String {
        let told = self.gif_words(&g.id).filter(|alt| !alt.is_empty());
        told.map_or_else(|| g.alt(), str::to_owned)
    }
    /// `figcaption`: who made the GIF, or where it is from.
    fn gif_caption(&self, g: &Gif) -> String {
        match (&g.custom, self.gif_creator(&g.id)) {
            (Some(name), _) => name.clone(),
            (None, Some(name)) if !name.is_empty() => {
                tr_fmt!("@{} w GIPHY", "@{} on GIPHY", "@{} auf GIPHY", name)
            }
            _ => "GIPHY".into(),
        }
    }
    /// The parts of row `i`'s cards that take the pointer. The keyboard
    /// stops at those that do something, see [Self::preview_rests].
    pub(super) fn preview_rects(&self, i: usize) -> impl Iterator<Item = (Control, Rect)> {
        let row = &self.front().messages[i];
        let targets = if row.cards().is_empty() {
            vec![]
        } else {
            self.row_targets(row, self.material(i))
        };
        let numbered = targets.into_iter().enumerate();
        numbered.map(move |(k, (_, _, r))| (Control::Preview(i, k), r))
    }
    /// The keyboard's stops among the cards of row `i` of `front`.
    pub(super) fn preview_stops(&self, front: &Front, i: usize) -> Vec<(Control, Rect)> {
        let row = &front.messages[i];
        if row.cards().is_empty() {
            return vec![];
        }
        let targets = self.row_targets(row, front.material(i)).into_iter();
        targets
            .enumerate()
            .filter(|(_, (_, act, _))| *act != Act::Rest)
            .map(|(k, (_, _, r))| (Control::Preview(i, k), r))
            .collect()
    }
    fn card_act<'a>(&self, front: &Front<'a>, i: usize, k: usize) -> Option<(&'a Card, Act)> {
        let row = front.messages.get(i)?;
        if row.cards().is_empty() {
            return None;
        }
        let (n, act, _) = *self.row_targets(row, front.material(i)).get(k)?;
        Some((&row.cards()[n], act))
    }
    /// Whether `c` is a part of a card that only lights it.
    pub(super) fn preview_rests(&self, c: Control) -> bool {
        let Control::Preview(i, k) = c else {
            return false;
        };
        self.card_act(&self.front(), i, k)
            .is_none_or(|(_, act)| act == Act::Rest)
    }
    /// Whether target `k` of the cards of row `i` of `front` is a link,
    /// which takes Enter alone; the others are buttons.
    pub(super) fn preview_links(&self, front: &Front, i: usize, k: usize) -> bool {
        self.card_act(front, i, k)
            .is_none_or(|(_, act)| act == Act::Open)
    }
    /// The card of row `i` of `front` whose player is its target `k`.
    pub(super) fn player_card(&self, front: &Front, i: usize, k: usize) -> Option<usize> {
        let row = front.messages.get(i)?;
        let (n, act, _) = *self.row_targets(row, front.material(i)).get(k)?;
        (act == Act::Player).then_some(n)
    }
    /// The target of the player in card `n` of row `i` of `front`, and where
    /// the player is.
    pub(super) fn player_target(&self, front: &Front, i: usize, n: usize) -> Option<(usize, Rect)> {
        let targets = self.row_targets(front.messages.get(i)?, front.material(i));
        let mut targets = targets.into_iter().enumerate();
        targets.find_map(|(k, (of, act, r))| (of == n && act == Act::Player).then_some((k, r)))
    }
    /// What a reader hears for target `k` of the cards of row `i` of `front`.
    pub(super) fn preview_name(&self, front: &Front, i: usize, k: usize) -> Option<String> {
        let (card, act) = self.card_act(front, i, k)?;
        Some(match (&card.kind, act) {
            (_, Act::Rest) => return None,
            (Kind::Page(_), _) => format!("{} ({})", card.title, card.host),
            (_, Act::Player) => card.film_title().to_owned(),
            (Kind::Video(label), _) if card.thumb.is_none() => play_in(label),
            (Kind::Video(label), _) if card.title.is_empty() => tr_fmt!(
                "Odtwórz materiał z {}",
                "Play media from {}",
                "Medien aus {} wiedergeben",
                label
            ),
            (Kind::Video(label), _) => tr_fmt!(
                "Odtwórz: {} ({})",
                "Play: {} ({})",
                "Abspielen: {} ({})",
                card.title,
                label
            ),
            (Kind::Gif(g), Act::View) => tr_fmt!(
                "Powiększ GIF: {}",
                "Zoom GIF: {}",
                "GIF vergrößern: {}",
                self.gif_alt(g)
            ),
            (Kind::Gif(_), Act::Show) => web!("attachment.giphyShow").into(),
            (Kind::Gif(g), _) if self.gif_clip(&g.id).is_some() => self.gif_caption(g),
            (Kind::Gif(g), _) => g.open(),
        })
    }
    /// The target of a thread row's cards under a point.
    pub(super) fn card_at(&self, row: &Row, area: Rect, (x, y): (i32, i32)) -> Option<usize> {
        self.row_targets(row, area)
            .iter()
            .position(|(_, _, r)| r.contains(x, y))
    }
    /// What a press on target `k` of `row`'s cards does.
    pub(super) fn card_press(&self, row: &Row, area: Rect, k: usize) -> Option<Press> {
        let (n, act, _) = *self.row_targets(row, area).get(k)?;
        let card = &row.cards()[n];
        let url = card.url.clone();
        Some(match (act, &card.kind) {
            (Act::Rest, _) => return None,
            (Act::Play, _) => Press::Play(Film {
                message: row.wire().map_or_else(String::new, |m| m.id.clone()),
                card: n,
                player: card.player.clone().filter(|_| row.wire().is_some()),
                title: card.film_title().to_owned(),
                url,
            }),
            (Act::Player, _) => Press::Player(row.wire()?.id.clone(), n),
            (Act::Show, _) => Press::Show(url),
            (Act::View, Kind::Gif(g)) => Press::View(g.id.clone(), self.gif_alt(g), url),
            _ => Press::Open(url),
        })
    }
    pub(super) fn press_channel_card(&mut self, i: usize, k: usize) {
        let row = self.front().messages.get(i);
        let press = row
            .filter(|row| !row.cards().is_empty())
            .and_then(|row| self.card_press(row, self.material(i), k));
        if press.is_none() {
            self.focus.focused = None
        }
        self.press_card(press, None)
    }
    /// Carries out a press; `thread` is the message of an open thread.
    pub(super) fn press_card(&mut self, press: Option<Press>, thread: Option<Arc<Wire>>) {
        match press {
            None => {}
            Some(Press::Open(url)) => self.action = Some(Action::OpenWeb(url)),
            Some(Press::Play(film)) => self.play_video(film, thread.is_some()),
            Some(Press::Player(message, card)) => {
                self.enter_player(thread.is_some(), &message, card)
            }
            Some(Press::Show(page)) => self.show_giphy(&page),
            Some(Press::View(id, name, page)) => {
                self.open_gif(&id, name, page);
                if let Some(g) = &mut self.images.gallery {
                    g.thread = thread
                }
            }
        }
    }
    /// The one place a video's link starts to play: in its card, or in the
    /// browser where the app has no player for it.
    fn play_video(&mut self, film: Film, thread: bool) {
        if let Err(film) = self.play_film(film, thread) {
            self.action = Some(Action::OpenWeb(film.url))
        }
    }

    /// Draws the cards of `row`, which is row `channel_index` of the channel
    /// or conversation on screen, or one of the open thread's.
    pub(super) fn draw_previews(
        &self,
        s: &mut Surface,
        row: &Row,
        channel_index: Option<usize>,
        area: Rect,
    ) {
        if row.cards().is_empty() {
            return;
        }
        let private = row.private().map(|p| p.id());
        let message = row.wire().map_or("", |m| m.id.as_str());
        let message = private.map_or(message, |id| id.text());
        let targets = self.row_targets(row, area);
        let beside = self.thread_row_keyed(row);
        let cards = row.card_rects(area, self.appearance.style);
        for (n, (card, l, r)) in cards.enumerate() {
            if channel_index.is_some() && r.intersection(self.front().view).is_none() {
                continue;
            }
            let mut shown = Shown {
                card,
                l,
                r,
                id: (message, channel_index.is_some(), n),
                hot: None,
                held: false,
            };
            let mut ring = None;
            for (k, &(of, act, at)) in targets.iter().enumerate() {
                if of != n {
                    continue;
                }
                let key = channel_index.map(|i| Control::Preview(i, k));
                let (hot, keyed) = match key {
                    Some(c) => self.on_row(c),
                    None => (
                        self.pointed(false).is_some_and(|(x, y)| at.contains(x, y)),
                        matches!(beside, Some(Control::Preview(_, at)) if at == k),
                    ),
                };
                if hot && shown.hot.is_none() {
                    shown.hot = Some(act);
                    shown.held = key.is_some() && self.focus.pressed == key;
                }
                if keyed && self.keyboard_led() {
                    ring = Some((act, at));
                }
            }
            match &card.kind {
                Kind::Page(full) => self.paint_page_card(s, shown, *full),
                Kind::Video(label) => self.paint_video(s, shown, label),
                Kind::Gif(g) => self.paint_gif_card(s, shown, g, row.found(&card.url)),
            }
            match ring {
                Some((Act::Play, at)) if card.thumb.is_some() => {
                    self.rail_ring(s, at, 9, -2, false)
                }
                // The page shows what of it has the keyboard itself.
                Some((Act::Player, _)) if self.player_keyed() => {}
                Some((Act::Player, at)) => self.rail_ring(s, at, 9, -2, false),
                Some((Act::Play, at)) => self.rail_ring(s, at, 6, 2, false),
                Some((Act::View, _)) => self.rail_ring(s, moved(l.art, r), 10, 2, false),
                Some((Act::Open, at)) if at == r => self.rail_ring(s, r, 10, 2, false),
                Some((_, at)) => self.rail_ring(s, at, 0, 2, false),
                None => {}
            }
        }
    }
    /// The server's copy of a page's picture, once it is in.
    fn thumb_picture(&self, card: &Card) -> Option<Picture<'_>> {
        self.message_picture(card.thumb()?)
    }
    fn thumb_absent(&self, card: &Card) -> bool {
        let stills = &self.images.stills;
        card.thumb().is_some_and(|path| stills.absent(path))
    }
    fn paint_page_card(&self, s: &mut Surface, v: Shown, full: bool) {
        let tones = &self.appearance.tones;
        let hot = v.hot.is_some();
        let pick = |rest: Color, lit: Color| if hot { lit } else { rest };
        let ground = s.ease("card ground", v.id, pick(PANEL, OVER), FAST);
        let ink = s.ease("card title", v.id, pick(INK, LILAC), FAST);
        let edge = pick(tones.line_subtle, tones.line_strong);
        let edge = s.ease("card edge", v.id, edge, FAST);
        s.rounded(v.r, 10, ground);
        let art = moved(v.l.art, v.r);
        if art.width > 0 && art.height > 0 {
            let whole = full && art.width + 2 < v.r.width;
            let near = match (whole, full) {
                (true, _) => 0,
                (_, true) => art.height,
                _ => art.width,
            };
            bleed(s, art, full, near.min(9), |s, radius| {
                s.rounded(art, radius, OVER);
                if let Some(picture) = self.thumb_picture(v.card) {
                    s.kept_cover(art, picture, radius);
                } else if self.thumb_absent(v.card) {
                    crate::images::absent::paint(s, art, radius, "");
                }
            });
        }
        let (x, y, max) = v.l.words;
        let (x, y) = (x + v.r.x, y + v.r.y);
        let style = self.appearance.style;
        let mut text = Lines::default();
        v.card
            .page_words(&mut text, style, max, |at, face, word, line| {
                let color = match word {
                    Word::Host => DIM,
                    Word::Title => ink,
                    Word::Description => BODY,
                };
                s.inside((false, false), |s| {
                    label_face(s, x, at.raised(-y), x + max as i32, line, face, color)
                });
            });
        s.border(v.r, 10, 1, edge);
    }
    fn paint_video(&self, s: &mut Surface, v: Shown, label: &str) {
        let tones = &self.appearance.tones;
        s.rounded(v.r, 10, PANEL);
        let hot = v.hot == Some(Act::Play);
        let stage = moved(v.l.art, v.r);
        if stage.height > 0 {
            let shade = if hot { VEIL_SOFT } else { SHADE };
            let shade = s.ease("video shade", v.id, shade, BASE);
            let poster = |s: &mut Surface| {
                bleed(s, stage, true, 9, |s, radius| {
                    s.rounded(stage, radius, CANVAS);
                    if let Some(picture) = self.thumb_picture(v.card) {
                        s.kept_cover(stage, picture, radius);
                    } else if self.thumb_absent(v.card) {
                        crate::images::absent::paint(s, stage, radius, "");
                    }
                    s.rounded(stage, radius, shade);
                })
            };
            if v.l.acts[0].0 == Act::Player {
                let (message, channel, n) = v.id;
                self.paint_player(s, stage, (!channel, message, n), poster);
            } else {
                poster(s);
                self.paint_play_mark(s, v, stage, hot, label);
            }
        }
        let (x, y, max) = v.l.words;
        let (x, y) = (x + v.r.x, y + v.r.y);
        let style = self.appearance.style;
        let mut text = Lines::default();
        let staged = stage.height > 0;
        v.card
            .video_words(&mut text, style, max, staged, |at, face, word, line| {
                let color = match word {
                    Word::Host => DIM,
                    Word::Title => INK,
                    Word::Description => BODY,
                };
                // A picture is taller by about what the border over it leaves.
                let up = if staged { 0. } else { s.spare() };
                s.nudged((-s.spare(), -up), |s| {
                    label_face(s, x, at.raised(-y), x + max as i32, line, face, color)
                });
            });
        if stage.height == 0 {
            self.paint_play_inline(s, v, hot, &play_in(label));
        }
        let edge = if v.hot.is_some() {
            tones.line_strong
        } else {
            tones.line_subtle
        };
        let edge = s.ease("card edge", v.id, edge, FAST);
        s.border(v.r, 10, 1, edge);
    }
    /// `.overlay-play` and `.ve-badge` over a video's picture.
    fn paint_play_mark(&self, s: &mut Surface, v: Shown, stage: Rect, hot: bool, label: &str) {
        // Text over a picture stays light where the web's turns dark.
        let on_veil = if self.appearance.light() {
            ON_VEIL
        } else {
            INK
        };
        // In the middle of a stage 9/16 as tall as wide, to the nearest
        // pixel.
        let down = f64::from(stage.width) * 9. / 32. - 26.;
        let mark = Rect::new(
            stage.x + (stage.width as i32 - 52) / 2,
            stage.y + down.round() as i32,
            52,
            52,
        );
        let grown = s.ease("video mark size", v.id, if hot { 1.08 } else { 1. }, BASE);
        let ground = if hot { self.rail_tone(BRAND) } else { VEIL };
        let ground = s.ease("video mark", v.id, ground, BASE);
        s.group(Pose::REST.scaled(grown), mark, |s| {
            s.rounded(mark, 26, ground);
            let ink = if hot { ON_BRAND } else { on_veil };
            icon(s, "play", mark.x + 17, mark.y + 17, 18, ink);
        });
        let words = label.to_uppercase();
        let badge = Rect::new(stage.x + 8, stage.y + 8, HOST.width(&words) + 12, 22);
        s.rounded(badge, 6, Color::rgba(10, 10, 10, 204));
        let y = LineBox::centred(11, badge.y, badge.height);
        HOST.draw(s, badge.x + 6, y, &words, on_veil);
    }
    /// `.ve-play-inline`: the accent button on its darker edge, which a
    /// press pushes in.
    fn paint_play_inline(&self, s: &mut Surface, v: Shown, hot: bool, words: &str) {
        let mut b = v.at(Act::Play);
        let ground = if hot {
            self.appearance.tones.accent_hover
        } else {
            self.rail_tone(BRAND)
        };
        let ground = s.ease("video button", v.id, ground, FAST);
        s.rounded(
            moved(b, Rect::new(0, 2, 0, 0)),
            6,
            self.appearance.tones.accent_edge,
        );
        let press = Timing::new(100, STANDARD);
        let sunk = s.ease("video press", v.id, if v.held { 2f32 } else { 0. }, press);
        b.y += sunk.round() as i32;
        s.rounded(b, 6, ground);
        let (size, gap) = INLINE_ICON;
        let x = b.x + INLINE_PAD.0 as i32;
        let y = b.y + (b.height as i32 - size as i32) / 2;
        icon(s, "play", x, y, size, ON_BRAND);
        let x = x + (size + gap) as i32;
        let y = LineBox::centred(12, b.y, b.height);
        let end = b.x + b.width as i32;
        label_face(s, x, y, end, words, INLINE, ON_BRAND);
    }
    fn paint_gif_card(&self, s: &mut Surface, v: Shown, g: &Gif, shape: Option<Shape>) {
        let tones = &self.appearance.tones;
        let style = self.appearance.style;
        if let Some(words) = g.notice(shape) {
            s.border(v.r, 10, 1, tones.line_subtle);
            let line = leading(13., style);
            let (x, y, max) = v.l.words;
            let mut text = Lines::default();
            for words in wrap(words, 13, max) {
                let y = text.place(13, line).raised(-v.r.y - y);
                draw(s, v.r.x + x, y, words, 13, BODY);
            }
            let open = g.open();
            for act in [Act::Show, Act::Open] {
                let r = v.at(act);
                if r.width == 0 {
                    continue;
                }
                let words = match act {
                    Act::Show => web!("attachment.giphyShow"),
                    _ => open.as_str(),
                };
                link(s, r, VIDEO, line, words, LILAC, v.hot == Some(act));
            }
            return;
        }
        let r = moved(v.l.art, v.r);
        let Some(clip) = self.gif_clip(&g.id) else {
            s.rounded(r, 10, PANEL);
            return;
        };
        let inside = Rect::new(
            r.x + 1,
            r.y + 1,
            r.width.saturating_sub(2),
            r.height.saturating_sub(2),
        );
        clip.cover(s, inside, 9);
        let edge = if v.hot == Some(Act::View) {
            tones.line_strong
        } else {
            tones.line_subtle
        };
        let edge = s.ease("card edge", v.id, edge, FAST);
        s.border(r, 10, 1, edge);
        let words = self.gif_caption(g);
        let mut under = v.at(Act::Open);
        if under.width == 0 {
            return;
        }
        under.width = under.width.min(SMALL.width(&words));
        let hot = v.hot == Some(Act::Open);
        let ink = if hot { INK } else { DIM };
        // It stands at the card's end, which may be between two pixels.
        let line = leading(11., style);
        let top = 64 * v.l.height as i32 + v.l.rest - (64 * line / 100) as i32;
        let down = f64::from(style.parts(top - px(v.l.acts[1].1.y))) / 64.;
        s.nudged((0., down * f64::from(s.scale())), |s| {
            link(s, under, SMALL, line, &words, ink, hot)
        });
    }
}
/// A link's words on a line `line` hundredths tall, underlined under the
/// pointer.
fn link(s: &mut Surface, r: Rect, face: Face, line: u32, words: &str, ink: Color, hot: bool) {
    let y = LineBox::below(face.size(), line, r.y, 0);
    face.draw(s, r.x, y, words, ink);
    if hot {
        let under = y.top(face.size(), s.scale()) + baseline(face.size()) + 1;
        s.fill(Rect::new(r.x, under, r.width, 1), ink);
    }
}
/// Draws what runs to a card's edge inside its corners: `draw` once for the
/// `near` pixels that hold them, at the top or else the left of `r`, with
/// their radius, and once for the rest without.
fn bleed(s: &mut Surface, r: Rect, top: bool, near: u32, draw: impl Fn(&mut Surface, u32)) {
    let (edge, rest) = if top {
        (
            Rect::new(r.x, r.y, r.width, near),
            Rect::new(r.x, r.y + near as i32, r.width, r.height - near),
        )
    } else {
        (
            Rect::new(r.x, r.y, near, r.height),
            Rect::new(r.x + near as i32, r.y, r.width - near, r.height),
        )
    };
    if near > 0 {
        s.with_clip(edge, |s| draw(s, 9));
    }
    s.with_clip(rest, |s| draw(s, 0));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn row(i: usize) -> Arc<Wire> {
        let mut m = Wire {
            id: format!("m{i}"),
            channel_id: "a".into(),
            content: "Kto idzie dziś na nocny spacer?".into(),
            created_at: format!("2026-12-19 18:{:02}", 40 + i % 20),
            ..Default::default()
        };
        m.author.id = format!("00000000-0000-4000-8000-{:012}", i + 1);
        m.author.display_name = ["Ada Nowak", "Emil Polak", "Mira Lis"][i % 3].into();
        Arc::new(m)
    }
    fn card() -> Embed {
        Embed {
            url: "https://mapy.example/noc".into(),
            domain: "incorrect.example".into(),
            title: Some("Nocna wyprawa do obserwatorium".into()),
            description: Some(
                "Spokojna trasa przez las. Początek przy zachodniej bramie, długość 12 km.".into(),
            ),
            thumbnail_url: Some("/assets/thumbnail".into()),
            ..Embed::default()
        }
    }
    fn sync(c: &mut ChatScene, rows: &[Arc<Wire>]) {
        c.snapshot(
            0,
            rows.iter().enumerate().map(|(i, m)| Message {
                raw: Some(m),
                id: &m.id,
                name: &m.author.display_name,
                author_id: &m.author.id,
                created_at: &m.created_at,
                own: i == 0,
                edited: false,
                likes: 0,
                liked: false,
                reply: None,
                content: &m.content,
            }),
            false,
        )
    }
    fn scene(w: u32, h: u32) -> ChatScene {
        ChatScene::connected(
            w,
            h,
            "Klub Nocny".into(),
            "Ada Nowak".into(),
            ["ogólny", "nocne-wypady", "fotografia", "giełda-sprzętu"]
                .map(String::from)
                .to_vec(),
        )
    }
    fn linked(i: usize) -> Arc<Wire> {
        let mut r = row(i);
        let m = Arc::make_mut(&mut r);
        m.content = card().url;
        m.embeds.push(card());
        r
    }
    #[test]
    fn growth_and_clearing_keep_the_visible_anchor_and_content() {
        for w in [320, 680, 1280] {
            let mut c = scene(w, 640);
            let mut rows = (0..60).map(row).collect::<Vec<_>>();
            rows[1] = linked(1);
            let m = Arc::make_mut(&mut rows[1]);
            m.embeds.clear();
            sync(&mut c, &rows);
            c.scroll_by(-300);
            let i = c.room().timeline.visible().start;
            let y = c.row_y(i);
            let height = c.room().timeline.height(1);
            rows[1] = linked(1);
            sync(&mut c, &rows);
            assert_eq!(y, c.row_y(i));
            assert!(c.room().timeline.height(1) > height);
            let m = &c.room().messages[1];
            assert_eq!(m.body, card().url);
            assert_eq!(m.body_height(c.geometry.column(), c.appearance.style), 0);
            assert_eq!(m.cards()[0].host, "mapy.example");
            Arc::make_mut(&mut rows[1]).embeds.clear();
            sync(&mut c, &rows);
            assert_eq!(height, c.room().timeline.height(1));
            assert_eq!(y, c.row_y(i));
            c.scroll_by(i64::MAX);
            rows[59] = linked(59);
            sync(&mut c, &rows);
            assert!(c.room().following())
        }
    }
    fn style(w: u32) -> Type {
        Type::default().within(crate::controls::Screen::of(w, 900))
    }
    #[test]
    fn a_page_gives_its_words_what_its_picture_leaves() {
        let known = |w, h| Some(Shape::Known(w, h));
        // A picture column beside the words: 118 px, as tall as the words
        // want or 104 px, and never under the picture's own shape.
        let rich = Card::new(&card()).unwrap();
        let wide = rich.layout(700, style(1280), known(280, 100), false);
        assert_eq!((wide.width, wide.art.width), (420, 118));
        assert!(wide.height >= 2 + 104);
        let square = rich.layout(700, style(1280), known(300, 600), false);
        assert_eq!(square.art.height, 236);
        // In a small window 88 px, by the window and not by the column.
        let slim = rich.layout(700, style(520), known(280, 100), false);
        assert_eq!((slim.width, slim.art.width), (420, 88));
        assert_eq!(rich.layout(400, style(521), None, false).art.width, 118);
        // Words alone: the title is never cut, the description stops at two
        // lines.
        let mut e = card();
        e.thumbnail_url = None;
        e.title = Some("Nocna wyprawa ".repeat(18));
        e.description = Some("Spokojna trasa przez las. ".repeat(40));
        let long = Card::new(&e).unwrap().layout(700, style(1280), None, false);
        assert_eq!(long.art.width, 0);
        let lines = TITLE.wrap(&e.title.clone().unwrap(), long.words.2).count() as u32;
        assert!(lines > 3);
        e.title = Some("Nocna wyprawa".into());
        let short = Card::new(&e).unwrap().layout(700, style(1280), None, false);
        let more = f64::from(lines - 1) * 18.9;
        assert!((f64::from(long.height - short.height) - more).abs() <= 1.);
    }
    #[test]
    fn a_whole_picture_keeps_its_shape_and_draws_the_card_together() {
        let mut e = card();
        e.provider = "gif".into();
        e.title = Some("Kot".into());
        e.description = None;
        let full = Card::new(&e).unwrap();
        let known = |w, h| Some(Shape::Known(w, h));
        let l = full.layout(700, style(1280), known(200, 100), false);
        assert_eq!((l.width, l.art), (202, Rect::new(1, 1, 200, 100)));
        // At most 280 px tall and never wider than the column.
        let l = full.layout(700, style(1280), known(400, 560), false);
        assert_eq!(l.art, Rect::new(1, 1, 200, 280));
        let l = full.layout(300, style(1280), known(1000, 500), false);
        assert_eq!((l.width, l.art), (300, Rect::new(1, 1, 298, 149)));
        // Narrower than the words it stands in the middle over them.
        let l = full.layout(700, style(1280), known(20, 20), false);
        assert!(l.width < 202 && l.art.x > 10);
        // Nothing is held for a picture that is not in.
        let bare = full.layout(700, style(1280), None, false);
        assert_eq!(bare.height + 20, l.height);
    }
    #[test]
    fn a_video_shows_its_picture_or_a_button_and_one_part_plays() {
        let mut e = card();
        e.kind = "video".into();
        e.provider = "youtube".into();
        e.provider_id = Some("x".into());
        let video = Card::new(&e).unwrap();
        let l = video.layout(700, style(1280), None, false);
        assert_eq!(l.art, Rect::new(1, 1, 418, 235));
        assert_eq!(l.acts[0], (Act::Play, l.art));
        e.thumbnail_url = None;
        let bare = Card::new(&e).unwrap();
        let play = |w| bare.layout(700, style(w), None, false).acts[0].1.height;
        assert_eq!((play(1280), play(700)), (31, 44));
        // A press plays it and one beside the picture does nothing.
        let mut c = scene(1280, 800);
        let mut m = linked(0);
        e.thumbnail_url = card().thumbnail_url;
        Arc::make_mut(&mut m).embeds = vec![e];
        sync(&mut c, &[m]);
        let rects: Vec<_> = c.preview_rects(0).collect();
        let (stage, whole) = (rects[0].1, rects[1].1);
        let press = |c: &mut ChatScene, y: i32| {
            c.event(Event::Move(stage.x + 60, y), 0);
            c.event(Event::Down, 0);
            c.event(Event::Up, 0);
            (c.cursor(), c.take_action())
        };
        let below = whole.y + whole.height as i32 - 6;
        assert_eq!(press(&mut c, below), (Cursor::Default, None));
        assert_eq!(c.focus.hovered, Some(rects[1].0), "its edge lights");
        let opened = Some(Action::OpenWeb(card().url));
        assert_eq!(press(&mut c, stage.y + 60), (Cursor::Pointer, opened));
        // The keyboard stops at the picture alone.
        let mut stops = vec![];
        c.entry_stops(&mut stops);
        let cards = stops
            .iter()
            .filter(|(c, _)| matches!(c, Control::Preview(..)));
        assert_eq!(cards.count(), 1);
    }
    #[test]
    fn a_gif_keeps_its_shape_in_what_the_window_leaves_it() {
        let gif = |state| Card::gif("https://giphy.com/gifs/a", "a", None, state);
        let shown = gif(GifState::Shown);
        let l = shown.layout(700, style(1280), Some(Shape::Known(480, 480)), false);
        assert_eq!((l.art.width, l.art.height), (400, 400));
        let low = Type::default().within(crate::controls::Screen::of(1280, 500));
        let l = shown.layout(700, low, Some(Shape::Known(480, 480)), false);
        assert_eq!(l.art.height, 250);
        // Its place before it is in: 4:3 with the line under it, and nothing
        // to press.
        let l = shown.layout(700, style(1280), None, false);
        assert_eq!((l.art.width, l.art.height), (420, 316));
        assert!(l.acts.iter().all(|(_, r)| r.width == 0));
        // Chrome's heights: 315.5 px of it, or a GIF's own 242, and 21.594
        // of the line under it.
        let tall = |l: Layout| f64::from(px(l.height as i32) + l.rest) / 64.;
        assert_eq!(tall(l), 337.09375);
        let l = shown.layout(700, style(1280), Some(Shape::Known(320, 240)), false);
        assert_eq!(tall(l), 263.59375);
        assert_eq!((l.acts[1].1.y, l.acts[1].1.height), (246, 18));
        // GIPHY off: the words with both actions, one when it cannot come.
        for (state, count) in [(GifState::Held, 2), (GifState::Gone, 1)] {
            let l = gif(state).layout(700, style(1280), None, false);
            assert_eq!(l.acts.iter().filter(|(_, r)| r.width > 0).count(), count);
        }
        let gone = shown.layout(700, style(1280), Some(Shape::Broken), false);
        assert_eq!(gone.acts[1].0, Act::Open);
    }
    #[test]
    fn a_page_card_lights_under_the_pointer_and_the_window_then_rests() {
        let mut c = scene(1280, 800);
        c.steady_caret();
        sync(&mut c, &[linked(0)]);
        let mut s = Surface::recorder(1280, 800);
        let mut frame = |c: &ChatScene, now| {
            s.reset();
            s.frame(now, stellarr_ui::motion::Reduce::Off);
            c.draw(&mut s);
            s.next_frame().is_some()
        };
        frame(&c, 1000);
        let (_, r) = c.preview_rects(0).next().unwrap();
        c.event(Event::Move(r.x + 5, r.y + 5), 1000);
        assert!(frame(&c, 1000), "the ground comes in");
        assert!(!frame(&c, 1500), "and then the window rests");
    }
    #[test]
    fn a_card_opens_its_address_while_its_row_is_still_there() {
        let mut c = scene(320, 680);
        let mut rows = [linked(0)];
        sync(&mut c, &rows);
        let (key, r) = c.preview_rects(0).next().unwrap();
        assert_eq!(r.intersection(c.geometry.viewport), Some(r));
        c.event(Event::Move(r.x + 5, r.y + 5), 0);
        assert_eq!(c.focus.hovered, Some(key));
        c.event(Event::Down, 0);
        Arc::make_mut(&mut rows[0]).embeds.clear();
        sync(&mut c, &rows);
        c.event(Event::Up, 0);
        assert_eq!(c.take_action(), None);
        sync(&mut c, &[linked(0)]);
        // The preview is a stop of its message, before the composer's.
        let mut at = None;
        for _ in 0..40 {
            at = c.next(at, true);
            if at == Some(key) {
                break;
            }
        }
        assert_eq!(at, Some(key));
        c.focus.focused = Some(key);
        c.event(Event::Key(Key::Enter), 0);
        assert_eq!(c.take_action(), Some(Action::OpenWeb(card().url)));
    }
    #[test]
    fn compact_actions_and_preview_have_separate_targets_and_stable_ids() {
        for w in [320, 680, 767, 768, 1280] {
            let mut c = scene(w, 700);
            let mut rows = vec![linked(1)];
            sync(&mut c, &rows);
            let more = c.more_rect(0);
            assert_eq!(more.is_some(), w < 768);
            if let Some(r) = more {
                let link = c.preview_rects(0).next().unwrap().1;
                assert!(r.intersection(link).is_none());
                assert_eq!(r.width, 44);
                c.event(Event::Move(r.x + 22, r.y + 22), 0);
                c.event(Event::Down, 0);
                c.event(Event::Up, 0);
                rows.insert(0, row(0));
                sync(&mut c, &rows);
                c.press_sheet_action(web!("message.action.reply"));
                assert!(matches!(c.room().mode,Some(Mode::Reply(ref id,_)) if id=="m1"));
            }
            c.pointer_coarse(true);
            assert!(c.compact_composer(&c.geometry));
            assert_eq!(c.more_rect(0).is_some(), w < 768);
            c.pointer_coarse(false);
            assert_eq!(c.compact_composer(&c.geometry), w < 768);
        }
    }
    #[test]
    fn a_reader_opens_a_card_by_its_name() {
        let mut c = scene(1280, 700);
        sync(&mut c, &[linked(1)]);
        let tree = crate::accessibility::Snapshot::new(1., None, Some(&c));
        let name = Some("Nocna wyprawa do obserwatorium (mapy.example)");
        let link = tree.items.iter().find(|i| i.node.label() == name).unwrap();
        assert!(link.node.supports_action(accesskit::Action::Click));
        assert!(link.focus(None, Some(&mut c)));
        c.event(Event::Key(Key::Enter), 0);
        assert_eq!(c.take_action(), Some(Action::OpenWeb(card().url)));
    }
    #[test]
    fn a_silent_video_stands_for_a_cards_picture() {
        let mut e = card();
        e.animation_url = Some("/assets/animation".into());
        assert_eq!(Card::new(&e).unwrap().thumb(), Some("/assets/animation"));
        e.animation_url = Some("https://remote.test/film.mp4".into());
        assert_eq!(Card::new(&e).unwrap().thumb(), Some("/assets/thumbnail"));
    }
    #[test]
    fn unsafe_thumbnails_links_and_spoilers_are_not_disclosed() {
        let mut e = card();
        e.thumbnail_url = Some("https://remote.test/pixel".into());
        assert!(Card::new(&e).unwrap().thumb.is_none());
        e.url = "javascript:alert(0)".into();
        assert!(Card::new(&e).is_none());
        let mut r = linked(0);
        Arc::make_mut(&mut r).content = format!("||{}||", card().url);
        let mut c = scene(320, 680);
        sync(&mut c, &[r]);
        assert!(c.room().messages[0].cards().is_empty())
    }
    #[test]
    #[ignore = "writes paired synthetic channel previews under STELLARR_PREVIEW_DIR"]
    fn preview_embeds() {
        let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
        for (w, h) in [(320, 700), (680, 680), (1280, 800)] {
            let mut c = scene(w, h);
            c.channels(vec![(String::new(), "Tekstowe".into()); 4]);
            let users = [
                "Ada Nowak",
                "Emil Polak",
                "Mira Lis",
                "Norbert Rak",
                "Stefan Król",
                "Zofia Kot",
            ]
            .iter()
            .enumerate()
            .map(|(i, name)| stellarr_client::Member {
                id: row(i).author.id.clone(),
                username: ["ada", "emil", "mira", "norbert", "stefan", "zofia"][i].into(),
                display_name: name.to_string(),
                presence: ["online", "idle", "dnd", "online", "offline", "offline"][i].into(),
                ..Default::default()
            })
            .collect::<Vec<_>>();
            c.me_id(users[0].id.clone());
            c.roster_members(&users);
            let mut v = stellarr_client::voice::fixture();
            v.members.clear();
            c.voice = Some(v);
            c.resize(w, h);
            let mut rows = [row(0), linked(1), linked(2)];
            Arc::make_mut(&mut rows[1])
                .content
                .insert_str(0, "Tak, tu jest trasa: ");
            let b = Arc::make_mut(&mut rows[2]);
            b.content = "https://klub.example/zapisy".into();
            b.embeds = vec![Embed {
                url: b.content.clone(),
                domain: "klub.example".into(),
                title: Some("Zapisy na sobotę".into()),
                description: Some("Zabierz latarkę i ciepłą herbatę.".into()),
                ..Embed::default()
            }];
            let mut rgba = Vec::new();
            for y in 0..168_i32 {
                for x in 0..280_i32 {
                    let mut color = [18 + y / 2, 20 + y / 3, 62 + y / 2];
                    if (x * 29 + y * 17 + x * y * 3) % 397 == 1 {
                        color = [238, 228, 240]
                    }
                    if (x - 187).pow(2) + (y - 55).pow(2) < 324 {
                        color = [255, 225, 172]
                    }
                    if y > 97 + (x - 63).abs() * 3 / 10 || y > 80 + (x - 221).abs() * 4 / 10 {
                        color = [63, 50, 91]
                    }
                    if y > 112 + (x - 132).abs() * 2 / 10 {
                        color = [38, 36, 70]
                    }
                    if y > 119 + x / 7 || y > 124 + (280 - x) / 4 {
                        color = [21, 23, 48]
                    }
                    rgba.extend(color.map(|n| n as u8));
                    rgba.push(255)
                }
            }
            let frame = stellarr_client::images::Frame {
                width: 280,
                height: 168,
                rgba: rgba.clone(),
                delay_ms: 0,
            };
            let picture = stellarr_client::images::Picture {
                frames: vec![frame],
                ..Default::default()
            };
            c.still("/assets/thumbnail".into(), Some(picture));
            sync(&mut c, &rows);
            let name = if std::env::var_os("STELLARR_GIF_PREVIEW").is_some() {
                c.fixture_gifs(rgba);
                "gifs"
            } else {
                "embeds"
            };
            let mut s = Surface::new(w, h);
            c.draw(&mut s);
            let mut file = std::io::BufWriter::new(
                std::fs::File::create(dir.join(format!("{name}-native-{w}.ppm"))).unwrap(),
            );
            write!(file, "P6\n{w} {h}\n255\n").unwrap();
            for p in s.pixels().as_chunks::<4>().0 {
                file.write_all(&p[..3]).unwrap()
            }
        }
    }
}
