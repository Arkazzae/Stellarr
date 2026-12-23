//! The files under a message's text, laid out as the web's `toParts`: in
//! the order they were sent, with pictures that follow one another in one
//! gallery. Drawing, the pointer, the keyboard and the row's height all
//! read the places from here.
use super::*;
use crate::transcript::Front;
use stellarr_client::chat_ops::Attachment;

/// `.att`: the space over every part of a message.
const GAP: u32 = 6;
/// `--att-w`: how wide a part gets.
pub(crate) const WIDE: u32 = 420;
/// `.att-image`: a picture on its own, its hairline included.
const PICTURE: (u32, u32) = (400, 300);
/// `.att-gallery`'s gap, and its columns on a wide window and a phone.
const TILES: (u32, u32, u32) = (6, 3, 2);
/// `.att-file`: the padding round the badge or the words.
const FILE_ROOM: u32 = 20;
const BADGE_TALL: f64 = 44.;

pub(crate) fn is_picture(f: &Attachment) -> bool {
    f.content_type.starts_with("image/")
}

/// A file of an encrypted message, whose bytes are opened on this device.
pub(crate) fn sealed(f: &Attachment) -> bool {
    f.id.starts_with(stellarr_client::social::SEALED)
}

/// How a file stands under its message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stands {
    Picture,
    Player,
    /// A card with its name: neither a picture nor played.
    Card,
}

/// What is known of a picture's shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shape {
    /// As it was measured on upload, or once its file was in.
    Known(u32, u32),
    /// Nobody measured it and its file is not in: it takes no room yet.
    Unknown,
    /// Its file cannot be shown; its name stands in for it.
    Broken,
}

/// Files `first..first + count` in one place: a gallery's pictures, else
/// one file. `rect` counts from the corner of what lies under the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Part {
    pub first: usize,
    pub count: usize,
    pub rect: Rect,
    /// Its top as it is laid out, in 1/64 px from the same corner.
    pub top: i32,
    /// What it is taller than its whole pixels, or lower, in 1/64 px.
    pub rest: i32,
}
impl Part {
    /// The same in the window, `x` from its left. `at` finds the pixel
    /// nearest to so many 1/64 px under the corner. The browser begins a
    /// picture there and rounds its height for itself, wherever that ends.
    fn placed(mut self, x: i32, at: impl Fn(i32) -> i32) -> Self {
        self.rect.x += x;
        self.rect.y = at(self.top);
        self
    }
    /// Each file's own place in it.
    pub fn tiles(self, style: Type) -> impl Iterator<Item = (usize, Rect)> {
        let r = self.rect;
        let (gap, columns) = tiling(style);
        let single = self.count == 1;
        // Shares of the width that need not be whole, each edge rounded
        // for itself so that the last tile ends where the gallery does.
        let step = f64::from(r.width + gap) / f64::from(columns);
        let edge = move |n: usize| (n as f64 * step).round() as i32;
        let side = (step - f64::from(gap)).round() as u32;
        (0..self.count).map(move |k| {
            let n = self.first + k;
            if single {
                return (n, r);
            }
            let (row, at) = (k / columns as usize, k % columns as usize);
            let tile = Rect::new(r.x + edge(at), r.y + edge(row), side, side);
            (n, tile)
        })
    }
}
fn tiling(style: Type) -> (u32, u32) {
    let (gap, wide, phone) = TILES;
    (gap, if style.narrow { phone } else { wide })
}
fn gallery(count: usize, column: u32, style: Type) -> (u32, f64) {
    let (gap, columns) = tiling(style);
    let width = column.min(WIDE);
    let step = f64::from(width + gap) / f64::from(columns);
    let rows = count.div_ceil(columns as usize) as f64;
    (width, (rows * step - f64::from(gap)).max(0.))
}
/// A picture on its own keeps its shape inside the most it may take. It is
/// 2 px wider than itself whatever its border takes, and the shape is that
/// of what is inside.
fn lone(shape: Shape, name: &str, column: u32, style: Type) -> (u32, f64) {
    let most = column.min(PICTURE.0);
    let border = 2. * style.edge();
    match shape {
        Shape::Unknown => (0, 0.),
        Shape::Broken => {
            let words = 16 + 6 + stellarr_ui::text::width(name, 15) + 2;
            (words.min(most), 24. + border)
        }
        Shape::Known(w, h) => {
            let (w, h) = inside((w, h), (most, PICTURE.1), 2.);
            let tall = h.max(1.) + (2. - border) * h / w + border;
            (side(w, 2.), tall.min(PICTURE.1.into()))
        }
    }
}
/// A picture's box, hairline included: as large as the picture, or less
/// where it passes `most`, always in its shape. Then its height once more,
/// as it is laid out, in 1/64 px.
pub(crate) fn boxed(shape: (u32, u32), most: (u32, u32), style: Type) -> ((u32, u32), i32) {
    let border = 2. * style.edge();
    let (w, h) = inside(shape, most, border);
    let tall = 64. * (h.max(1.) + border) + 1e-6;
    ((side(w, border), side(h, border)), tall as i32)
}
/// The picture itself in that box, whose hairlines take `border`.
fn inside((w, h): (u32, u32), most: (u32, u32), border: f64) -> (f64, f64) {
    let ratio = f64::from(w.max(1)) / f64::from(h.max(1));
    let tall = (f64::from(most.1.max(3)) - border) * ratio;
    let inner = f64::from(w)
        .min(tall)
        .min(f64::from(most.0.max(3)) - border);
    (inner, inner / ratio)
}
/// A side of its box, on whole pixels.
fn side(v: f64, border: f64) -> u32 {
    (v.max(1.) + border).round() as u32
}
/// `.att-file`: as tall as its badge, or as its two lines of words, which
/// stand in the message's own leading.
fn card(column: u32, style: Type) -> (u32, f64) {
    let (size, leading) = style.measure();
    let words = (13. + size) * leading;
    (
        column.min(WIDE),
        f64::from(FILE_ROOM) + 2. * style.edge() + words.max(BADGE_TALL),
    )
}

impl Row {
    pub(crate) fn stands(&self, f: &Attachment) -> Stands {
        // An encrypted picture is a card until it is opened here, and stays
        // one when it cannot be.
        let shut = sealed(f) && !matches!(self.known(f), Shape::Known(..));
        if is_picture(f) && !shut {
            Stands::Picture
        } else if clips::plays(f).is_some() {
            Stands::Player
        } else {
            Stands::Card
        }
    }
    /// The shape a picture is drawn in now. One of an encrypted message has
    /// none before it was opened here, whatever its sender measured.
    pub(crate) fn known(&self, f: &Attachment) -> Shape {
        if sealed(f) && !self.measured.iter().any(|(id, _)| *id == f.id) {
            return Shape::Unknown;
        }
        self.shape(f)
    }
    /// What a picture turned out to be, by its file or a card's address.
    pub(crate) fn found(&self, id: &str) -> Option<Shape> {
        let (_, shape) = self.measured.iter().find(|(had, _)| had == id)?;
        Some(*shape)
    }
    pub(crate) fn shape(&self, f: &Attachment) -> Shape {
        if let Some(shape) = self.found(&f.id) {
            return shape;
        }
        let side = |v: Option<i64>| v.and_then(|v| u32::try_from(v).ok()).filter(|v| *v > 0);
        match (side(f.width), side(f.height)) {
            (Some(w), Some(h)) => Shape::Known(w, h),
            _ => Shape::Unknown,
        }
    }
    /// Notes what a picture turned out to be; true when its place changes.
    pub(crate) fn measure(&mut self, id: &str, shape: Shape) -> bool {
        match self.measured.iter_mut().find(|(had, _)| had == id) {
            Some((_, had)) => std::mem::replace(had, shape) != shape,
            None => {
                self.measured.push((id.into(), shape));
                true
            }
        }
    }
    /// The files under the message in a column `column` wide.
    pub(crate) fn parts(&self, column: u32, style: Type) -> impl Iterator<Item = Part> + '_ {
        let files = self.files();
        let picture = |f: &Attachment| self.stands(f) == Stands::Picture;
        let mut first = 0;
        let (mut y, mut fine) = (0, 0);
        if !files.is_empty() {
            y = self.preview_height(column, style);
            fine = self.preview_rest(column, style);
        }
        std::iter::from_fn(move || {
            let f = files.get(first)?;
            let mut count = 1;
            let (w, h) = if picture(f) {
                count = files[first..].iter().take_while(|f| picture(f)).count();
                if count > 1 {
                    gallery(count, column, style)
                } else {
                    lone(self.shape(f), &f.name, column, style)
                }
            } else {
                let player = self.stands(f) == Stands::Player;
                let player = player.then(|| clips::card_size(f, column, style));
                player.flatten().unwrap_or_else(|| card(column, style))
            };
            let (tall, h) = (h, h.round() as u32);
            let rest = (64. * tall + 1e-6) as i32 - 64 * h as i32;
            let part = Part {
                first,
                count,
                rect: Rect::new(0, (y + GAP) as i32, w, h),
                top: 64 * (y + GAP) as i32 + fine,
                rest,
            };
            first += count;
            y += GAP + h;
            fine += rest;
            Some(part)
        })
    }
    /// What the link cards and the files take beyond their whole pixels, in
    /// 1/64 px.
    pub(crate) fn files_rest(&self, column: u32, style: Type) -> i32 {
        let files = self.parts(column, style).map(|part| part.rest);
        self.preview_rest(column, style) + files.sum::<i32>()
    }
    /// The same of the poll and the event.
    pub(crate) fn cards_rest(&self, column: u32, style: Type) -> i32 {
        let cards = i32::from(self.poll_card.is_some()) + i32::from(self.event_card.is_some());
        let over = if style.fine {
            self.poll_rest(column) + self.event_rest(column)
        } else {
            0
        };
        cards * style.boxed() + over
    }
    /// And of all of them.
    pub(crate) fn material_rest(&self, column: u32, style: Type) -> i32 {
        self.files_rest(column, style) + self.cards_rest(column, style)
    }
    /// The link cards and the files, without what follows them.
    pub(crate) fn files_height(&self, column: u32, style: Type) -> u32 {
        self.parts(column, style).last().map_or_else(
            || self.preview_height(column, style),
            |p| p.rect.y as u32 + p.rect.height,
        )
    }
}

impl Front<'_> {
    /// The parts under row `i`'s words where they lie in the window.
    pub(crate) fn parts(self, i: usize) -> impl Iterator<Item = Part> {
        let row = &self.messages[i];
        let top = self.material_top(i);
        row.parts(self.column, self.style)
            .map(move |part| part.placed(self.text(), |down| self.past(i, top + down)))
    }
}

#[cfg(test)]
mod tests;
