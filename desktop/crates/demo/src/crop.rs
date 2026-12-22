//! The card that frames a picture before it becomes an avatar or a server's
//! icon, after the web's `AvatarUpload`: the picture under a round or a
//! squared window, carried by the pointer or the arrow keys, a slider for how
//! close it is, and the way back to the middle. A picture that moves can also
//! go as it is. Nothing closes the card while it is being sent, and one that
//! was refused stays to be sent again.
//!
//! [`ChatScene::crop_picture`] opens it over the settings it was asked from.
use super::*;
use crate::accessibility::{Snapshot, Target as Access};
use crate::controls::{Button, Look, Place as Kind, Range, State};
use accesskit::{Live, Node, Role};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use stellarr_client::chat_ops::admin::{Panel, Request, assets::Place};
use stellarr_client::chat_ops::{Op, ResultView};
use stellarr_client::images::crop::{self, Framing, Opened, Part, Refused};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, centred, centred_in};

const ZOOM: Range = Range {
    min: Framing::ZOOM.0,
    max: Framing::ZOOM.1,
    step: 1,
};
/// The browser's own slider, which the web leaves as it is.
const THUMB: u32 = 16;
const TRACK: u32 = 8;

/// What takes the keyboard, in the order Tab walks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    Picture,
    Zoom,
    Centre,
    Original,
    Cancel,
    Save,
}
use Stop::{Cancel, Centre, Original, Picture, Save, Zoom};

/// What the pointer is on.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Spot {
    On(Stop),
    Card,
    Beside,
}

/// The pixels under the window, made again only when the frame moves.
struct View {
    part: Part,
    edge: u32,
    version: u64,
    rgba: Vec<u8>,
}

struct Card {
    place: Place,
    /// Tells this card's pixels from those of another.
    serial: u64,
    /// The file on its way from the disk, then what was in it.
    file: Option<Receiver<Opened>>,
    opened: Option<Opened>,
    /// None until there is a picture to frame.
    framing: Option<Framing>,
    view: RefCell<Option<View>>,
    /// The number it was sent under, until the answer.
    sent: Option<u64>,
    refused: bool,
    focus: Stop,
    /// The pointer, kept from the pane under the card while it is open.
    pointer: Option<(i32, i32)>,
    down: Option<Spot>,
    /// Where the pointer last carried the picture to.
    held: Option<(i32, i32)>,
    scroll: i32,
}

/// The card, when one is open.
#[derive(Default)]
pub(crate) struct Crop(Option<Box<Card>>);

impl Card {
    fn moves(&self) -> bool {
        self.opened.as_ref().is_some_and(|o| o.moves)
    }
    fn stops(&self) -> impl Iterator<Item = Stop> {
        let moves = self.moves();
        [Picture, Zoom, Centre, Original, Cancel, Save]
            .into_iter()
            .filter(move |stop| *stop != Original || moves)
    }
    fn can(&self, stop: Stop) -> bool {
        match stop {
            Picture => true,
            Cancel => self.sent.is_none(),
            _ => self.sent.is_none() && self.framing.is_some(),
        }
    }
    /// The way to the next stop that can be used.
    fn tab(&mut self, reverse: bool) {
        let mut stops: Vec<Stop> = self.stops().collect();
        if reverse {
            stops.reverse()
        }
        let at = stops.iter().position(|s| *s == self.focus);
        stops.rotate_left(at.map_or(0, |i| i + 1));
        if let Some(next) = stops.into_iter().find(|s| self.can(*s)) {
            self.focus = next
        }
    }
    /// The picture is carried by `x` and `y`, in widths of the window.
    fn carry(&mut self, x: f64, y: f64) {
        if self.sent.is_none()
            && let Some(framing) = &mut self.framing
        {
            framing.carry(x, y)
        }
    }
    fn zoom(&mut self, zoom: i32) {
        if self.can(Zoom)
            && let Some(framing) = &mut self.framing
        {
            framing.zoom = zoom
        }
    }
    /// What went wrong, under the controls.
    fn error(&self) -> Option<&'static str> {
        if self.file.is_none() && self.framing.is_none() {
            Some(web!("avatar.decodeFailed"))
        } else {
            self.refused.then_some(web!("avatar.saveFailed"))
        }
    }
    /// The window's corners: half its side for a face, 31 % for a server.
    fn radius(&self, side: u32) -> u32 {
        match self.place {
            Place::Avatar => side / 2,
            Place::Icon => (side * 31 + 50) / 100,
        }
    }
}

/// The card's boxes, and its words with where they stand.
struct Layout {
    frame: Rect,
    radius: u32,
    /// What shows of the part above the answers, and how far that scrolls.
    body: Rect,
    most: i32,
    /// The scrolled top of that part, from which the words count.
    top: i32,
    title: Vec<(i32, &'static str)>,
    detail: Vec<(i32, &'static str)>,
    picture: Rect,
    corners: u32,
    zoom: Rect,
    centre: Rect,
    hint: Vec<(i32, &'static str)>,
    original: Rect,
    error: Vec<(i32, &'static str)>,
    cancel: Rect,
    save: Rect,
}
impl Layout {
    fn rect(&self, stop: Stop) -> Rect {
        match stop {
            Picture => self.picture,
            Zoom => self.zoom,
            Centre => self.centre,
            Original => self.original,
            Cancel => self.cancel,
            Save => self.save,
        }
    }
    /// The part above the answers, with room for a focused control's ring.
    fn clip(&self) -> Rect {
        grown(self.body, 4)
    }
    fn spot(&self, card: &Card, (x, y): (i32, i32)) -> Spot {
        let on = card.stops().find(|stop| {
            let r = self.rect(*stop);
            match stop {
                Cancel | Save => r.contains(x, y),
                Picture => self.clip().contains(x, y) && within(r, self.corners, x, y),
                _ => self.clip().contains(x, y) && r.contains(x, y),
            }
        });
        match on {
            Some(stop) => Spot::On(stop),
            None if self.frame.contains(x, y) => Spot::Card,
            None => Spot::Beside,
        }
    }
    /// The zoom with the thumb's middle under the pointer.
    fn zoom_at(&self, x: i32) -> i32 {
        let way = (self.zoom.width.saturating_sub(THUMB) as i32).max(1);
        let along = (x - self.zoom.x - THUMB as i32 / 2).clamp(0, way);
        ZOOM.min + (along * (ZOOM.max - ZOOM.min) + way / 2) / way
    }
}
fn grown(r: Rect, by: u32) -> Rect {
    let to = by as i32;
    Rect::new(r.x - to, r.y - to, r.width + 2 * by, r.height + 2 * by)
}
/// Whether a point is inside `r` with its corners rounded.
fn within(r: Rect, radius: u32, x: i32, y: i32) -> bool {
    let off = |at: i32, from: i32, length: u32| {
        let (first, last) = (from + radius as i32, from + (length - radius) as i32 - 1);
        i64::from((first - at).max(at - last).max(0))
    };
    let (dx, dy) = (off(x, r.x, r.width), off(y, r.y, r.height));
    r.contains(x, y) && dx * dx + dy * dy <= i64::from(radius).pow(2)
}
fn title_face() -> Face {
    Face::new(20, 700)
}
fn small() -> Face {
    Face::new(13, 400)
}
/// `line-height: 1.45` at 13 px, in hundredths.
const LEADING: u32 = 1885;
/// Where the lines above the `i`-th end.
fn down(i: usize) -> i32 {
    ((i as u32 * LEADING + 50) / 100) as i32
}

fn centre_button() -> Button<'static> {
    Button::new(Look::Quiet, web!("avatar.centre")).small()
}
fn original_button() -> Button<'static> {
    Button::new(Look::Plain, web!("avatar.original")).small()
}

impl ChatScene {
    /// Opens the card for the picture at `path`, bound for `place`, over the
    /// settings that asked for it: the account's for an avatar, the server's
    /// for its icon. The file is read beside the window and `wake` called
    /// when it is there. A file that is no picture or is too large opens
    /// nothing; the error is what to say under what was pressed.
    pub(crate) fn crop_picture(
        &mut self,
        place: Place,
        path: PathBuf,
        wake: impl FnOnce() + Send + 'static,
    ) -> Result<(), &'static str> {
        crop::admit(&path).map_err(|why| match why {
            Refused::Format => web!("avatar.format"),
            Refused::Size => web!("avatar.size"),
        })?;
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            if tx.send(crop::open(&path)).is_ok() {
                wake()
            }
        });
        self.crop.0 = Some(Box::new(Card {
            place,
            serial: accessibility::fresh_scope(),
            file: Some(rx),
            opened: None,
            framing: None,
            view: RefCell::default(),
            sent: None,
            refused: false,
            focus: Picture,
            pointer: self.pointer.take(),
            down: None,
            held: None,
            scroll: 0,
        }));
        Ok(())
    }
    /// The open card. One whose settings went away goes with them.
    fn crop_card(&self) -> Option<&Card> {
        let card = self.crop.0.as_deref()?;
        let open = match card.place {
            Place::Avatar => self.appearance.open,
            Place::Icon => self.sheet.open,
        };
        open.then_some(card)
    }
    fn close_crop(&mut self) {
        if let Some(card) = self.crop.0.take() {
            self.pointer = card.pointer
        }
    }
    /// Takes the picture once it is read; true when the card changed.
    pub fn receive_crop(&mut self) -> bool {
        let Some(card) = self.crop.0.as_deref_mut() else {
            return false;
        };
        let Some(file) = &card.file else {
            return false;
        };
        let opened = match file.try_recv() {
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => None,
            Ok(opened) => Some(opened),
        };
        card.file = None;
        let picture = opened.as_ref().and_then(|o| o.picture.as_ref());
        card.framing = picture.map(|p| Framing::new(p.size));
        card.opened = opened;
        true
    }
    /// Sends the square, or the whole file. The answer comes back under a
    /// number of its own, past the settings' other requests.
    fn send_crop(&mut self, whole: bool) {
        let tag = self.next_tag();
        let Some(card) = self.crop.0.as_deref_mut().filter(|c| c.can(Save)) else {
            return;
        };
        let (Some(opened), Some(framing)) = (&card.opened, &card.framing) else {
            return;
        };
        let picture = opened.framed((!whole).then(|| framing.part()));
        card.sent = Some(tag);
        card.refused = false;
        let send = Op::Admin(Request::Framed(card.place, picture));
        self.action = Some(Action::Chat(self.active, Op::Tagged(tag, Box::new(send))));
    }
    /// The answer to a picture sent from the card; anything else is handed
    /// back.
    pub(crate) fn crop_answer(&mut self, tag: u64, view: ResultView) -> Option<ResultView> {
        let card = self.crop.0.as_deref_mut();
        let Some(card) = card.filter(|c| c.sent == Some(tag)) else {
            return Some(view);
        };
        card.sent = None;
        match view {
            ResultView::Admin(Panel::Account(account)) => {
                self.close_crop();
                self.take_account(account)
            }
            ResultView::Admin(Panel::Icon(url)) => {
                self.close_crop();
                self.sheet_icon(url)
            }
            _ => card.refused = true,
        }
        None
    }
    fn crop_layout(&self, card: &Card) -> Layout {
        let (width, height) = (self.geometry.w, self.geometry.h);
        // On a phone the card lies at the window's foot, and under 561 px
        // the answers are stacked, the harmless one nearest the thumb.
        let narrow = width < 768;
        let stacked = width <= 560;
        let (side, above, below) = if narrow { (12, 16, 12) } else { (24, 24, 24) };
        // The scrolling part of a phone's card has 4 px more under it.
        let (pad, over, under, gap) = if narrow {
            (18, 20, 16, 28)
        } else {
            (24, 24, 24, 24)
        };
        let w = width
            .saturating_sub(2 * side)
            .min(if narrow { 520 } else { 440 });
        let inner = w.saturating_sub(2 * (pad + 1)).max(1);
        let mut y = 0;
        let mut lines = |face: Face, text: &'static str, line: i32| -> Vec<_> {
            let row = |row| {
                y += line;
                (y - line, row)
            };
            face.wrap(text, inner).map(row).collect()
        };
        let title = lines(title_face(), web!("avatar.crop"), 25);
        let mut detail = lines(Face::new(14, 400), web!("avatar.cropDetail"), 21);
        for (y, _) in &mut detail {
            *y += 6;
        }
        // `min(100%, 240px, 40dvh)`.
        let window = inner.min(240).min(height * 40 / 100).max(1);
        let picture = y + 6 + 16;
        let adjust = picture + window as i32 + 16;
        let mut y = adjust + 32;
        let few = |text: &'static str, room: u32, y: i32| -> (Vec<_>, i32) {
            let row = |(i, row)| (y + down(i), row);
            let rows: Vec<_> = small().wrap(text, room).enumerate().map(row).collect();
            let high = down(rows.len());
            (rows, high)
        };
        let whole = Kind::Sheet.width(&original_button()).min(inner);
        let (mut hint, mut original) = (vec![], y);
        if card.moves() {
            let room = inner.saturating_sub(whole + 12).max(1);
            let (rows, high) = few(web!("avatar.animated"), room, 0);
            let line = high.max(32);
            y += 12;
            original = y + (line - 32) / 2;
            hint = rows;
            for (at, _) in &mut hint {
                *at += y + (line - high) / 2;
            }
            y += line;
        }
        let mut error = vec![];
        if let Some(text) = card.error() {
            let (rows, high) = few(text, inner.saturating_sub(24).max(1), y + 16);
            error = rows;
            y += 16 + high;
        }
        let foot = if stacked { 2 * 46 + 8 } else { 40 };
        let rest = 1 + over + gap + foot + under + 1;
        // The answers stay in reach: a short window scrolls the rest.
        let shown = (y as u32).min(height.saturating_sub(above + below + rest));
        let h = shown + rest;
        let x = ((width - w) / 2) as i32;
        let frame = if narrow {
            height.saturating_sub(below + h) as i32
        } else {
            (height.saturating_sub(h) / 2) as i32
        };
        let left = x + (pad + 1) as i32;
        let body = Rect::new(left, frame + (1 + over) as i32, inner, shown);
        let most = y - shown as i32;
        let top = body.y - card.scroll.clamp(0, most);
        let foot = body.y + (shown + gap) as i32;
        let (cancel, save) = if stacked {
            (
                Rect::new(left, foot + 54, inner, 46),
                Rect::new(left, foot, inner, 46),
            )
        } else {
            // They share the row equally but for the border only one has.
            let half = inner.saturating_sub(12) / 2;
            (
                Rect::new(left, foot, half + 2, 40),
                Rect::new(left + (inner - half) as i32, foot, half, 40),
            )
        };
        let end = left + inner as i32;
        let centre = Kind::Sheet.width(&centre_button());
        let label = small().width(web!("avatar.zoom")) + 8;
        let slider = inner.saturating_sub(label + 12 + centre).max(48);
        Layout {
            frame: Rect::new(x, frame, w, h),
            radius: if narrow { 18 } else { 16 },
            body,
            most,
            top,
            title,
            detail,
            picture: Rect::new(
                left + (inner - window) as i32 / 2,
                top + picture,
                window,
                window,
            ),
            corners: card.radius(window),
            zoom: Rect::new(left + label as i32, top + adjust + 8, slider, THUMB),
            centre: Rect::new(end - centre as i32, top + adjust, centre, 32),
            hint,
            original: Rect::new(end - whole as i32, top + original, whole, 32),
            error,
            cancel,
            save,
        }
    }
    /// While the card is open it takes every input of what lies under it.
    pub(crate) fn crop_event(&mut self, e: &Event) -> bool {
        let Some(card) = self.crop_card() else {
            self.crop.0 = None;
            return false;
        };
        let l = self.crop_layout(card);
        let spot = card.pointer.map(|at| l.spot(card, at));
        let Some(card) = self.crop.0.as_deref_mut() else {
            return false;
        };
        let mut pressed = None;
        match e {
            Event::Move(x, y) => {
                card.pointer = Some((*x, *y));
                if let Some((from, down)) = card.held {
                    let share = |by: i32| f64::from(by) / f64::from(l.picture.width);
                    card.carry(share(x - from), share(y - down));
                    card.held = Some((*x, *y));
                } else if card.down == Some(Spot::On(Zoom)) {
                    card.zoom(l.zoom_at(*x))
                }
            }
            // A drag goes on past the window's edge until it is let go.
            Event::Leave => card.pointer = None,
            Event::Blur => {
                card.pointer = None;
                card.down = None;
                card.held = None;
            }
            Event::Down => {
                card.down = spot;
                if let Some(Spot::On(stop)) = spot
                    && card.can(stop)
                {
                    card.focus = stop;
                    let at = card.pointer.unwrap_or_default();
                    match stop {
                        Picture => card.held = card.can(Save).then_some(at),
                        Zoom => card.zoom(l.zoom_at(at.0)),
                        _ => {}
                    }
                }
            }
            // A press has to end where it began, beside the card too.
            Event::Up => {
                card.held = None;
                match card.down.take().filter(|s| Some(*s) == spot) {
                    Some(Spot::On(stop)) => pressed = Some(stop),
                    Some(Spot::Beside) => pressed = Some(Cancel),
                    _ => {}
                }
            }
            Event::Scroll(by) => {
                let to = i64::from(card.scroll.clamp(0, l.most)).saturating_add(*by);
                card.scroll = to.clamp(0, l.most.into()) as i32
            }
            Event::Tab { reverse } => card.tab(*reverse),
            Event::Key(Key::Escape) => pressed = Some(Cancel),
            Event::Key(Key::Enter) => pressed = Some(card.focus),
            Event::Text(text) if text == " " => pressed = Some(card.focus),
            Event::Key(key) | Event::Extend(key) => match (card.focus, *key) {
                (Picture, Key::Left) => card.carry(-0.05, 0.),
                (Picture, Key::Right) => card.carry(0.05, 0.),
                (Picture, Key::Up) => card.carry(0., -0.05),
                (Picture, Key::Down) => card.carry(0., 0.05),
                (Zoom, key) => {
                    let now = card.framing.map_or(ZOOM.min, |f| f.zoom);
                    if let Some(zoom) = ZOOM.key(now, key) {
                        card.zoom(zoom)
                    }
                }
                _ => {}
            },
            _ => {}
        }
        if matches!(e, Event::Tab { .. }) {
            let stop = card.focus;
            self.show_crop_stop(stop)
        }
        if let Some(stop) = pressed {
            self.press_crop(stop)
        }
        true
    }
    fn press_crop(&mut self, stop: Stop) {
        let Some(card) = self.crop.0.as_deref_mut().filter(|c| c.can(stop)) else {
            return;
        };
        match stop {
            Picture | Zoom => {}
            Centre => {
                if let Some(framing) = &mut card.framing {
                    framing.recentre()
                }
            }
            Original => self.send_crop(true),
            Save => self.send_crop(false),
            Cancel => self.close_crop(),
        }
    }
    /// Scrolls a short card to the control the keyboard went to.
    fn show_crop_stop(&mut self, stop: Stop) {
        let Some(card) = self.crop_card() else { return };
        let l = self.crop_layout(card);
        if matches!(stop, Cancel | Save) || l.most <= 0 {
            return;
        }
        let r = l.rect(stop);
        let top = r.y - l.top;
        let foot = top + r.height as i32;
        let now = l.body.y - l.top;
        let to = now.max(foot - l.body.height as i32).min(top);
        let to = to.clamp(0, l.most);
        if let Some(card) = self.crop.0.as_deref_mut() {
            card.scroll = to
        }
    }
    pub(crate) fn crop_cursor(&self) -> Option<Cursor> {
        let card = self.crop_card()?;
        if card.down == Some(Spot::On(Picture)) {
            return Some(Cursor::Grabbing);
        }
        let l = self.crop_layout(card);
        let spot = card.pointer.map(|at| l.spot(card, at));
        Some(match spot {
            Some(Spot::On(Picture)) => Cursor::Grab,
            Some(Spot::On(stop)) if stop != Zoom && card.can(stop) => Cursor::Pointer,
            _ => Cursor::Default,
        })
    }
    /// The card with its scrim. Call it every frame, open or not.
    pub(crate) fn paint_crop_card(&self, s: &mut Surface) {
        let card = self.crop_card().map(|card| {
            let l = self.crop_layout(card);
            (l.frame, (card, l))
        });
        dialog::show(
            s,
            "crop",
            &dialog::QUESTION.gone_at_once(),
            self.appearance.tones.scrim_strong,
            card,
            |s, (card, l)| self.paint_open_crop(s, card, &l),
        );
    }
    fn paint_open_crop(&self, s: &mut Surface, card: &Card, l: &Layout) {
        let tones = &self.appearance.tones;
        s.shadow(l.frame, l.radius, 34, 90, tones.elev_modal);
        s.rounded(l.frame, l.radius, ROOM);
        s.border(l.frame, l.radius, 1, tones.line_subtle);
        let spot = card.pointer.map(|at| l.spot(card, at));
        let state = |stop: Stop| State {
            hot: spot == Some(Spot::On(stop)),
            down: card.down == Some(Spot::On(stop)),
            focus: self.keyed(card.focus == stop),
            off: !card.can(stop),
        };
        s.with_clip(l.clip(), |s| {
            let (x, top) = (l.body.x, l.top);
            for (y, line) in &l.title {
                title_face().draw(s, x, top + y + centred_in(20, 2500, 25), line, INK);
            }
            for (y, line) in &l.detail {
                draw(s, x, top + y + centred_in(14, 2100, 21), line, 14, BODY);
            }
            self.paint_crop_window(s, card, l);
            let words = l.centre.y + centred(13, l.centre.height);
            small().draw(s, x, words, web!("avatar.zoom"), INK);
            self.paint_crop_zoom(s, card, l, state(Zoom));
            let kit = self.kit(Kind::Sheet, ROOM);
            kit.button(s, l.centre, &centre_button(), state(Centre));
            for (y, line) in &l.hint {
                let y = top + y + centred_in(13, LEADING, 19);
                small().draw(s, x, y, line, DIM);
            }
            if card.moves() {
                kit.button(s, l.original, &original_button(), state(Original));
            }
            if let Some((y, _)) = l.error.first() {
                icon(s, "warning", x, top + y + 1, 16, RED);
            }
            for (y, line) in &l.error {
                let y = top + y + centred_in(13, LEADING, 19);
                small().draw(s, x + 24, y, line, RED);
            }
        });
        let kit = self.kit(Kind::Dialog, ROOM);
        let save = if card.sent.is_some() {
            web!("common.saving")
        } else {
            web!("common.save")
        };
        let cancel = Button::new(Look::Plain, web!("common.cancel"));
        kit.button(s, l.cancel, &cancel, state(Cancel));
        kit.button(s, l.save, &Button::new(Look::Primary, save), state(Save));
    }
    fn paint_crop_window(&self, s: &mut Surface, card: &Card, l: &Layout) {
        let (r, radius) = (l.picture, l.corners);
        s.rounded(r, radius, FIELD);
        let picture = card.opened.as_ref().and_then(|o| o.picture.as_ref());
        if let (Some(framing), Some(picture)) = (card.framing, picture) {
            let (part, edge) = (framing.part(), s.device(r).width.clamp(1, 2048));
            let mut view = card.view.borrow_mut();
            let kept = view.as_ref().map(|v| (v.part, v.edge));
            if kept != Some((part, edge)) {
                *view = Some(View {
                    part,
                    edge,
                    version: view.as_ref().map_or(0, |v| v.version + 1),
                    rgba: picture.view(part, edge),
                });
            }
            if let Some(view) = &*view {
                let pixels = stellarr_ui::paint::Picture {
                    id: images::picture_id("crop", card.serial),
                    version: view.version,
                    width: edge,
                    height: edge,
                    rgba: &view.rgba,
                };
                s.kept_cover(r, pixels, radius);
            }
        }
        let line = self.appearance.tones.line_subtle;
        s.border(grown(r, 1), radius + 1, 1, line);
        if self.keyed(card.focus == Picture) {
            self.kit(Kind::Sheet, ROOM).ring(s, r, radius);
        }
    }
    /// Chrome's slider in the accent: the same track in either scheme, its
    /// line half see-through, and paler where it cannot be used.
    fn paint_crop_zoom(&self, s: &mut Surface, card: &Card, l: &Layout, at: State) {
        let r = l.zoom;
        let zoom = card.framing.map_or(ZOOM.min, |f| f.zoom);
        let way = r.width.saturating_sub(THUMB) as i32;
        let along = way * (zoom - ZOOM.min) / (ZOOM.max - ZOOM.min);
        let track = Rect::new(r.x, r.y + (THUMB - TRACK) as i32 / 2, r.width, TRACK);
        let pale = if at.off { 77 } else { 255 };
        s.rounded(track, TRACK / 2, Color::rgba(239, 239, 239, pale));
        if !at.off {
            let filled = Rect::new(track.x, track.y, (along + THUMB as i32 / 2) as u32, TRACK);
            s.with_clip(filled, |s| s.rounded(track, TRACK / 2, BRAND));
        }
        let line = if at.off { 77 } else { 128 };
        s.border(track, TRACK / 2, 1, Color::rgba(118, 118, 118, line));
        let thumb = Rect::new(r.x + along, r.y, THUMB, THUMB);
        let ink = if at.off { rgb(203, 203, 203) } else { BRAND };
        s.rounded(thumb, THUMB / 2, ink);
        if at.focus && !at.off {
            self.kit(Kind::Sheet, ROOM).ring(s, r, 0);
        }
    }
    /// The card alone, for a reader: nothing under it can be reached.
    pub(crate) fn accessible_crop_card(&self, tree: &mut Snapshot) -> bool {
        let Some(card) = self.crop_card() else {
            return false;
        };
        let l = self.crop_layout(card);
        let mut node = Node::new(Role::Dialog);
        node.set_modal();
        node.set_label(web!("avatar.crop"));
        if card.sent.is_some() {
            node.set_busy()
        }
        tree.plain(Access::CropCard, l.frame, node);
        for stop in card.stops() {
            let (role, name) = match stop {
                Picture => (Role::Group, web!("avatar.position")),
                Zoom => (Role::Slider, web!("avatar.zoom")),
                Centre => (Role::Button, web!("avatar.centre")),
                Original => (Role::Button, web!("avatar.original")),
                Cancel => (Role::Button, web!("common.cancel")),
                Save if card.sent.is_some() => (Role::Button, web!("common.saving")),
                Save => (Role::Button, web!("common.save")),
            };
            let focused = card.focus == stop;
            let node = tree.control(Access::CropStop(stop), l.rect(stop), role, name, focused);
            match stop {
                Picture => node.set_description(web!("avatar.cropDetail")),
                Zoom => {
                    let zoom = card.framing.map_or(ZOOM.min, |f| f.zoom);
                    node.set_value(format!("{zoom}%"));
                    node.set_numeric_value(zoom.into());
                    node.set_min_numeric_value(ZOOM.min.into());
                    node.set_max_numeric_value(ZOOM.max.into());
                    node.set_numeric_value_step(ZOOM.step.into());
                }
                Original => node.set_description(web!("avatar.animated")),
                _ => {}
            }
            if !card.can(stop) {
                node.set_disabled()
            }
        }
        if let Some(text) = card.error() {
            tree.notice(l.body, text, Live::Assertive)
        }
        true
    }
    /// Moves the card's focus where a reader asks.
    pub(crate) fn crop_focus(&mut self, stop: Stop) -> bool {
        let card = self.crop.0.as_deref_mut();
        let Some(card) = card.filter(|c| c.can(stop)) else {
            return false;
        };
        card.focus = stop;
        self.show_crop_stop(stop);
        true
    }
}

#[cfg(test)]
pub(crate) mod tests;
