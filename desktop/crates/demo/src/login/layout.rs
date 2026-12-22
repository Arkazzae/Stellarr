//! Where an account page stands, after AuthFrame.module.css: one 392 px
//! column in the middle of the window and, from 960 px, the page's scene
//! beside it, which stays while a long form scrolls past. Under the column,
//! at the window's foot where there is room, is what the web leaves to the
//! browser: the language and the address.
use super::*;
use crate::lines::px;
use pen::Paper;

/// The narrowest window with the scene beside the column.
const WIDE: u32 = 960;
const COLUMN: u32 = 392;
const SCENE: (u32, u32) = (400, 600);
/// `::-webkit-scrollbar`, which takes its room from the page.
const SCROLLBAR: u32 = 8;
const BAR: i32 = 32;
const MARGIN: i32 = 24;

/// A page laid out, before it is scrolled.
pub(super) struct Frame {
    pub x: i32,
    pub w: u32,
    pub scene: Option<Rect>,
    /// Where the column starts, in hundredths of a pixel.
    pub top: i32,
    pub bar: Option<i32>,
    /// The most the page scrolls by.
    pub limit: i32,
    /// The column alone is taller than the window.
    over: bool,
    hits: Vec<Hit>,
}

impl Login {
    pub(super) fn frame(&self) -> Frame {
        let whole = self.framed(self.w);
        if whole.over {
            self.framed(self.w.saturating_sub(SCROLLBAR))
        } else {
            whole
        }
    }
    /// The page in a window `room` px wide without its scrollbar.
    fn framed(&self, room: u32) -> Frame {
        let (h, wide) = (self.h as i32, self.w >= WIDE);
        let beside = wide && self.outcome().is_none();
        let gap = (self.w * 8 / 100).clamp(56, 96);
        let (x, w) = if beside {
            let pair = COLUMN + gap + SCENE.0;
            ((room as i32 - pair as i32) / 2, COLUMN)
        } else {
            let sides = if wide { 80 } else { 40 };
            let w = room.saturating_sub(sides).clamp(1, COLUMN);
            ((room as i32 - w as i32) / 2, w)
        };
        let mut pen = self.pen(None, x, w);
        self.compose(&mut pen);
        let (mut hits, tall) = (std::mem::take(&mut pen.hits), pen.y);
        let (above, below) = if wide { (4800, 4800) } else { (5600, 4000) };
        let art = self.h.saturating_sub(96).min(SCENE.1);
        let row = if beside {
            tall.max(100 * art as i32)
        } else {
            tall
        };
        let over = above + row + below > 100 * h;
        // The two stand in the middle, unless they are taller than that.
        let start = if wide {
            ((100 * h - row) / 2).max(above)
        } else {
            above
        };
        let top = start + (row - tall) / 2;
        let scene = (beside && art > 0).then(|| {
            let width = art * SCENE.0 / SCENE.1;
            let left = x + (COLUMN + gap) as i32 + (SCENE.0 - width) as i32 / 2;
            Rect::new(left, px(start), width, art)
        });
        let mut end = if over { start + row + below } else { 100 * h };
        for hit in &mut hits {
            hit.rect.y += px(top);
        }
        let bar = self.has_bar().then(|| {
            let y = (px(top + tall) + MARGIN).max(h - MARGIN - BAR);
            end = end.max(100 * (y + BAR + MARGIN));
            pen.y = 100 * y;
            self.bar(&mut pen);
            hits.append(&mut pen.hits);
            y
        });
        Frame {
            x,
            w,
            scene,
            top,
            bar,
            limit: (px(end) - h).max(0),
            over,
            hits,
        }
    }
    fn has_bar(&self) -> bool {
        !matches!(
            self.page,
            Page::Challenge | Page::Enroll | Page::Key | Page::Codes | Page::Founded
        )
    }
    /// The language, and the instance with a link to change it, or the demo
    /// where there is none yet.
    fn bar(&self, p: &mut Pen) {
        let host = pages::host(&self.origin);
        let end = match self.page {
            Page::Instance => (
                "",
                Id::Demo,
                tr!("Otwórz demo", "Open the demo", "Demo öffnen"),
            ),
            // That page has a way of its own to another address.
            Page::Certificate => ("", Id::Change, ""),
            _ => (host, Id::Change, tr!("Zmień", "Change", "Ändern")),
        };
        p.bar(language::current().name(), end);
    }

    pub(super) fn pen<'a>(&self, on: Option<Paper<'a>>, x: i32, w: u32) -> Pen<'a> {
        let mut pen = Pen::new(on, x, w);
        pen.window = self.w;
        if self.dialog.is_some() {
            pen.gap = dialog::gap(self.w);
        }
        pen.focus = self.focus.focused;
        pen.press = self.focus.pressed;
        pen.keyed = self.keyed;
        pen.busy = self.busy;
        pen
    }
    /// What answers a click, on screen and in tab order. While a request
    /// runs that is only what leaves the page.
    pub(super) fn hits(&self) -> Vec<Hit> {
        let mut hits = self.all_hits();
        hits.retain(|h| !self.busy || self.answers(h.id));
        hits
    }
    /// The same with what waits for the request to end.
    pub(super) fn all_hits(&self) -> Vec<Hit> {
        if self.instead() {
            return self.instead_hits();
        }
        if self.dialog.is_some() {
            return self.dialog_hits();
        }
        let mut hits = self.frame().hits;
        let scroll = self.scrolled();
        for hit in &mut hits {
            hit.rect.y -= scroll;
        }
        hits
    }
    /// The hits of the page, and the words between them for a reader.
    /// `shared` says that the screen is.
    pub(super) fn reading(&self, shared: bool) -> (Vec<Hit>, Vec<pen::Said>) {
        let hits = self.hits();
        if self.instead() {
            return (hits, Vec::new());
        }
        let mut pen = if self.dialog.is_some() {
            let sheet = self.sheet();
            let mut pen = self.pen(None, sheet.x, sheet.w);
            pen.shared = shared;
            pen.said = Some(Vec::new());
            pen.y = sheet.top;
            self.compose(&mut pen);
            pen
        } else {
            let (frame, scroll) = (self.frame(), self.scrolled());
            let mut pen = self.pen(None, frame.x, frame.w);
            pen.said = Some(Vec::new());
            pen.y = frame.top - 100 * scroll;
            self.compose(&mut pen);
            if let Some(y) = frame.bar {
                pen.y = 100 * (y - scroll);
                self.bar(&mut pen);
            }
            pen
        };
        let mut said = pen.said.take().unwrap_or_default();
        for words in &mut said {
            // Only the hits that are left count, and a dialog's cross, which
            // comes before them all.
            let before = pen.hits[..words.after].iter();
            let left = before.filter(|h| !self.busy || self.answers(h.id));
            words.after = left.count() + usize::from(self.dialog.is_some());
        }
        (hits, said)
    }
    pub(super) fn max_scroll(&self) -> i32 {
        if self.instead() {
            0
        } else if self.dialog.is_some() {
            self.sheet().card.max
        } else {
            self.frame().limit
        }
    }
    /// How wide the page's column is.
    pub(super) fn column(&self) -> u32 {
        if self.dialog.is_some() {
            self.sheet().w
        } else {
            self.frame().w
        }
    }
    /// The top and the bottom of what the page scrolls in.
    pub(super) fn sight(&self) -> (i32, i32) {
        if self.dialog.is_some() {
            let view = self.sheet().card.view;
            (view.y, view.y + view.height as i32)
        } else {
            (0, self.h as i32)
        }
    }

    /// Paints the page in the theme this device keeps.
    pub fn draw(&self, s: &mut Surface, theme: &DeviceTheme) {
        theme.paint(s, |s| {
            if self.instead() {
                self.draw_instead(s, theme)
            } else {
                self.draw_page(s, theme)
            }
        })
    }
    fn draw_page(&self, s: &mut Surface, theme: &DeviceTheme) {
        s.clear(CANVAS);
        let (frame, scroll) = (self.frame(), self.scrolled());
        if let Some(r) = frame.scene {
            let name = self.scene();
            pen::rise(s, name, r, |s| pen::art(s, name, r));
        }
        let kit = || {
            let kit = theme.kit(controls::Place::Auth, CANVAS);
            kit.on(self.screen())
        };
        let paper = Paper {
            s: &mut *s,
            kit: kit(),
            tones: &theme.tones,
        };
        let mut pen = self.pen(Some(paper), frame.x, frame.w);
        pen.hover = self.hovered();
        pen.y = frame.top - 100 * scroll;
        self.compose(&mut pen);
        if let Some(y) = frame.bar {
            pen.y = 100 * (y - scroll);
            self.bar(&mut pen);
        }
        drop(pen);
        if let Some(thumb) = self.thumb(frame.limit) {
            // A short mark in the middle of the part that can be dragged.
            let tall = thumb.height.min(48);
            let y = thumb.y + (thumb.height - tall) as i32 / 2;
            let held = self.drag.is_some() || thumb.contains(self.pointer.0, self.pointer.1);
            let ink = if held { theme.tones.line_strong } else { LINE };
            s.fill(Rect::new(thumb.x + 3, y, 3, tall), ink);
        }
        self.draw_apps(s, &kit());
        self.paint_field_menu(s, theme);
        self.keep_moving(s);
    }
    /// Asks for the frames that a countdown and the wheel's scroll need.
    pub(super) fn keep_moving(&self, s: &mut Surface) {
        self.count_down(s);
        if let (Some(run), Some(now)) = (&self.glide, s.now())
            && !run.done(self.clock())
        {
            s.wake(now);
        }
    }

    pub(super) fn clock(&self) -> u64 {
        self.began.elapsed().as_millis() as u64
    }
    /// How far down the page is, on the wheel's way there too.
    pub(super) fn scrolled(&self) -> i32 {
        let run = self.glide.as_ref();
        run.map_or(self.scroll, |run| run.value(self.clock()).round() as i32)
    }
    /// Ends the wheel's scroll where it is, before anything else scrolls.
    pub(super) fn rest(&mut self) {
        self.scroll = self.scrolled();
        self.glide = None;
    }
    /// A notch of the wheel, eased as the browser eases it: the next one
    /// moves the target and keeps the speed.
    pub(super) fn wheel(&mut self, delta: i32) {
        let (now, limit) = (self.clock(), self.max_scroll());
        let to = |from: i32| (from + delta).clamp(0, limit);
        if self.calm || !smooth::eased() {
            self.scroll = to(self.scrolled());
            self.glide = None;
        } else if let Some(run) = self.glide.as_mut().filter(|run| !run.done(now)) {
            let end = to(run.target() as i32);
            run.retarget(now, end.into());
        } else {
            self.rest();
            let end = to(self.scroll);
            let (from, to) = (self.scroll.into(), end.into());
            self.glide = Some(ScrollCurve::new(ScrollDuration::Wheel, from, to, now));
        }
    }
    /// Whether the system asks for less motion.
    pub fn set_calm(&mut self, calm: bool) {
        self.calm = calm;
    }

    /// The part of the scrollbar that shows how much of the page is seen.
    fn thumb(&self, limit: i32) -> Option<Rect> {
        if limit == 0 {
            return None;
        }
        let h = self.h as i32;
        let tall = (h * h / (h + limit)).clamp(16.min(h), h);
        let y = self.scrolled() * (h - tall) / limit;
        let x = self.w as i32 - SCROLLBAR as i32;
        Some(Rect::new(x, y, SCROLLBAR, tall as u32))
    }
    /// Takes hold of the scrollbar under the pointer; beside its thumb it
    /// goes a windowful that way.
    pub(super) fn grab(&mut self) -> bool {
        self.rest();
        if self.dialog.is_some() {
            return false;
        }
        let limit = self.max_scroll();
        let Some(thumb) = self.thumb(limit).filter(|t| self.pointer.0 >= t.x) else {
            return false;
        };
        let y = self.pointer.1;
        if thumb.contains(self.pointer.0, y) {
            self.drag = Some(y - thumb.y);
        } else {
            let page = self.h as i32 * 7 / 8;
            let by = if y < thumb.y { -page } else { page };
            self.scroll = (self.scroll + by).clamp(0, limit);
        }
        true
    }
    pub(super) fn dragged(&mut self, held: i32) {
        let limit = self.max_scroll();
        let Some(thumb) = self.thumb(limit) else {
            return;
        };
        let room = (self.h as i32 - thumb.height as i32).max(1);
        self.scroll = ((self.pointer.1 - held) * limit / room).clamp(0, limit);
    }

    /// Outcome pages, after web AuthFrame `outcome`: their sticker at every
    /// width and no scene, the column alone in the middle.
    pub(super) fn outcome(&self) -> Option<&'static str> {
        match self.page {
            Page::Offline => Some("28-offline"),
            Page::Certificate => Some("25-self-hosting"),
            Page::Failed => Some("27-connecting"),
            Page::Invite if self.preview.is_none() => Some("27-connecting"),
            _ => None,
        }
    }
    fn scene(&self) -> &'static str {
        match self.page {
            Page::Register => "70-launch-party",
            Page::Setup => "65-home-server-workshop",
            Page::Server => "61-launch-mission",
            Page::Founded => "64-shared-cinema",
            Page::Invite | Page::Checking => "68-zero-g-game-night",
            Page::Forgot | Page::Sent | Page::Reset | Page::Changed => "67-signal-rescue",
            Page::Challenge | Page::Enroll | Page::Key | Page::Codes | Page::Redeem => {
                "66-cockpit-observation"
            }
            _ => "69-late-night-chat",
        }
    }
    /// The picture above the heading, where there is no scene.
    pub(super) fn sticker(&self) -> Option<&'static str> {
        self.outcome().or_else(|| {
            (self.w < WIDE).then_some(match self.page {
                Page::Register => "38-high-five",
                Page::Setup => "25-self-hosting",
                Page::Server => "04-creating-channel",
                Page::Founded => "30-release",
                Page::Invite | Page::Checking => "05-invite-friends",
                Page::Forgot | Page::Sent | Page::Reset | Page::Changed => "33-finding-message",
                Page::Challenge | Page::Enroll | Page::Key | Page::Codes | Page::Redeem => {
                    "41-avatar-online"
                }
                _ => "01-welcome",
            })
        })
    }
}
