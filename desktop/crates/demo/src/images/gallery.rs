//! A picture over the whole window, after the web's `MediaViewer`: a black
//! page with the picture at its own size at most, its name and place in the
//! gallery in a bar, round arrows at the sides and the picture's menu. The
//! desktop adds zoom, drag and pause, on the wheel and the keys alone. A
//! video has the same page with its player on the stage.
use super::*;
use crate::chat_ops::{Carried, ClipPart, Screen};
use crate::gifs::Clip;
use stellarr_client::{
    images::{Photo, PhotoResult, Picture, Want},
    social::Op,
};
mod menu;
mod paint;
use paint::places;

/// Travel before a touch is taken for a swipe or a scroll, the travel along
/// that steps to the next picture, how much one axis must outweigh the
/// other, and how far the picture follows the finger.
const SWIPE_START: i32 = 8;
const SWIPE_STEP: i32 = 48;
const SWIPE_AXIS: f32 = 1.15;
const SWIPE_FOLLOW: i32 = 120;
/// A press of the zoom keys, and how far the wheel has to go for as much.
const ZOOM: f64 = 1.25;
const ZOOM_WHEEL: f64 = 110.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Tool {
    Save,
    Close,
    Prev,
    Next,
}
impl Tool {
    fn label(self) -> &'static str {
        match self {
            Tool::Save => web!("media.download"),
            Tool::Close => web!("common.close"),
            Tool::Prev => web!("media.previous"),
            Tool::Next => web!("media.next"),
        }
    }
}
/// What a press on the stage holds until it is let go.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Held {
    /// The empty page: let go there, it closes the viewer.
    Page,
    /// The picture, moved about where it is larger than its place.
    Pan(i32, i32),
    /// A finger on one picture of several.
    Swipe {
        from: (i32, i32),
        /// Whether it goes along the row, once it has gone far enough.
        along: Option<bool>,
        dx: i32,
    },
}
#[derive(Default)]
pub(crate) struct Gallery {
    /// The address and name of each picture. One from memory has no address.
    items: Vec<(String, String)>,
    index: usize,
    /// The original; until it is in, a smaller copy stands in for it.
    clip: Option<Clip>,
    hash: Option<[u8; 32]>,
    failed: bool,
    /// Which opening of the viewer this is, for what moves in it.
    opening: u64,
    /// The natural logarithm of how much larger than at rest it is shown.
    zoom: f64,
    pan: (i32, i32),
    held: Option<Held>,
    pressed: Option<Tool>,
    focus: Option<Tool>,
    menu: Option<menu::Menu>,
    paused: bool,
    /// How saving went.
    note: &'static str,
    saving: bool,
    channel: bool,
    pub(crate) thread: Option<std::sync::Arc<stellarr_client::Message>>,
    /// The page a message's GIF came from.
    gif: Option<String>,
    /// Saves a private picture through its conversation.
    sealed: Option<Op>,
    /// The video on the page, in place of a picture.
    video: Option<Screen>,
}
impl Gallery {
    fn open(items: Vec<(String, String)>, index: usize) -> Self {
        static OPENED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Self {
            items,
            index,
            opening: OPENED.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            ..Default::default()
        }
    }
    pub(crate) fn shows(&self, url: &str) -> bool {
        self.items.iter().any(|(item, _)| item == url)
    }
    pub(crate) fn source(&self) -> &str {
        &self.items[self.index].0
    }
    /// The picture's own address, on the server or at a GIF's provider, if
    /// it has one.
    fn address(&self) -> Option<&str> {
        Some(self.source()).filter(|url| url.starts_with('/') || url.starts_with("https://"))
    }
    fn name(&self) -> &str {
        match self.items[self.index].1.trim() {
            "" if self.video.is_some() => web!("media.video"),
            "" => web!("media.image"),
            name => name,
        }
    }
    fn many(&self) -> bool {
        self.items.len() > 1
    }
    /// Whether the picture can be saved.
    fn saves(&self) -> bool {
        !self.source().is_empty() || self.sealed.is_some()
    }
    /// The file that is saved as its message's is: a video's, or a picture's
    /// out of an encrypted message.
    fn saved(&self) -> Option<String> {
        match &self.video {
            Some(video) => Some(video.file().id.clone()),
            None => self.sealed.as_ref().and_then(|op| op.saves()),
        }
    }
    /// Where a picture `whole` large lies: whole and in the middle, never
    /// past its own size, then as it was zoomed and moved.
    fn place(&self, room: Rect, whole: (u32, u32)) -> Rect {
        let (w, h) = (f64::from(whole.0.max(1)), f64::from(whole.1.max(1)));
        let fit = (f64::from(room.width) / w)
            .min(f64::from(room.height) / h)
            .min(1.);
        // Rounded so that no row of the picture is ever cut.
        let width = (w * fit * self.zoom.exp() + 1e-6).floor().max(1.);
        let height = (width * h / w - 1e-6).ceil().max(1.);
        let along = |room: u32, size: f64, pan: i32| {
            let rest = (room as i32 - size as i32) / 2;
            rest + pan.clamp(-(-rest).max(0), (-rest).max(0))
        };
        Rect::new(
            room.x + along(room.width, width, self.pan.0),
            room.y + along(room.height, height, self.pan.1),
            width as u32,
            height as u32,
        )
    }
    fn zoom_by(&mut self, steps: f64) {
        self.zoom = (self.zoom + steps * ZOOM.ln()).clamp(-5. * ZOOM.ln(), 10. * ZOOM.ln());
    }
    fn load(&mut self) -> Action {
        self.clip = None;
        self.hash = None;
        self.failed = false;
        self.zoom = 0.;
        self.pan = (0, 0);
        self.held = None;
        self.paused = false;
        self.note = "";
        Action::Photo(Photo {
            source: self.source().into(),
            want: Want::Show,
        })
    }
    fn step(&mut self, back: bool) -> Action {
        let n = self.items.len();
        self.index = (self.index + if back { n - 1 } else { 1 }) % n;
        self.load()
    }
}
impl ChatScene {
    /// Whether the account asks for no animations.
    pub fn reduced_motion(&self) -> bool {
        self.images.reduce
    }
    pub fn set_reduced_motion(&mut self, reduce: bool) {
        self.set_motion(reduce, self.images.calm)
    }
    /// Whether the system asks for less motion. Moving pictures stand
    /// still then, as they do for the account's own setting.
    pub fn set_system_motion(&mut self, calm: bool) {
        self.set_motion(self.images.reduce, calm)
    }
    fn set_motion(&mut self, reduce: bool, calm: bool) {
        let was = self.images.still();
        (self.images.reduce, self.images.calm) = (reduce, calm);
        let still = self.images.still();
        if was == still {
            return;
        }
        self.gifs.reset_media();
        self.images.stills.set_still(still);
        if still && let Some(clip) = self.images.gallery.as_mut().and_then(|g| g.clip.as_mut()) {
            clip.stand();
        }
    }
    pub fn gallery_open(&self) -> bool {
        self.images.gallery.is_some()
    }
    /// On the picture, which a finger swipes to the next one or moves about.
    pub(crate) fn gallery_grip(&self, x: i32, y: i32) -> bool {
        self.images.gallery.as_ref().is_some_and(|g| {
            let room = places(self.screen(), g.many()).room;
            let shown = self.viewed().map(|(_, whole)| g.place(room, whole));
            g.menu.is_none() && shown.is_some_and(|r| r.contains(x, y))
        })
    }
    pub(crate) fn gallery_held(&self) -> bool {
        let held = self.images.gallery.as_ref().and_then(|g| g.held);
        held.is_some_and(|held| held != Held::Page)
    }
    pub fn next_frame(&self) -> Option<u64> {
        self.images
            .gallery
            .as_ref()
            .and_then(|g| g.clip.as_ref()?.next())
            .into_iter()
            .chain(self.gifs.deadline())
            .chain(self.images.stills.deadline())
            .chain(self.call_frame())
            .chain(self.typing.deadline())
            .chain(self.settings_deadline())
            .chain(self.activity_deadline())
            .chain(self.stage_deadline())
            .chain(self.poll_deadline())
            .chain(self.event_deadline())
            .chain(self.saves_deadline())
            .chain(self.invite_deadline())
            .chain(self.sound_deadline())
            .chain(self.memo_deadline())
            .chain(self.account_deadline())
            .chain(self.tape_deadline())
            .chain(self.guess_deadline())
            .chain(self.shell.events.due())
            .chain(self.shell.turning.due())
            .min()
    }
    pub(crate) fn animate_gallery(&mut self, now: u64) {
        let hidden = self.gifs.hidden();
        if let Some(g) = self.images.gallery.as_mut()
            && let Some(clip) = g.clip.as_mut()
        {
            if g.paused || hidden {
                clip.pause()
            } else {
                clip.tick(now)
            }
        }
    }
    pub(crate) fn gallery(&mut self, items: Vec<(String, String)>, source: &str) {
        let Some(index) = items.iter().position(|(url, _)| url == source) else {
            return;
        };
        let mut g = Gallery::open(items, index);
        self.focus = Focus::default();
        self.action = Some(g.load());
        self.images.gallery = Some(g);
    }
    /// A message's video on a page of its own, where it plays at once.
    pub(crate) fn video_gallery(&mut self, of: Carried) {
        let item = (format!("/assets/{}", of.file().id), of.file().name.clone());
        self.focus = Focus::default();
        self.images.gallery = Some(Gallery {
            video: Some(Screen::new(of.clone())),
            ..Gallery::open(vec![item], 0)
        });
        self.clip_onto_page(&of);
    }
    /// The video on the viewer's page.
    pub(crate) fn clip_page(&self) -> Option<&Screen> {
        self.images.gallery.as_ref()?.video.as_ref()
    }
    pub(crate) fn clip_page_mut(&mut self) -> Option<&mut Screen> {
        self.images.gallery.as_mut()?.video.as_mut()
    }
    /// The page without its bar and margins, which holds a video whole.
    pub(crate) fn gallery_room(&self) -> Rect {
        places(self.screen(), false).room
    }
    /// Whether the menu over the page has the pointer.
    pub(crate) fn gallery_menu_open(&self) -> bool {
        self.images
            .gallery
            .as_ref()
            .is_some_and(|g| g.menu.is_some())
    }
    /// A deciphered picture. Its pixels never enter the asset queue, and
    /// `save` is the conversation's own download of it.
    pub(crate) fn private_gallery(&mut self, name: String, picture: Picture, save: Option<Op>) {
        if picture.frames.is_empty() {
            return;
        }
        self.clip_gallery(name, Clip::new(Some(picture)), String::new());
        if let Some(g) = self.images.gallery.as_mut() {
            g.sealed = save
        }
    }
    /// A message's GIF, which its provider has at `file`: `page` is the
    /// address the message holds.
    pub(crate) fn gif_gallery(&mut self, name: String, clip: Clip, file: String, page: String) {
        self.clip_gallery(name, clip, file);
        if let Some(g) = self.images.gallery.as_mut() {
            g.gif = Some(page)
        }
    }
    fn clip_gallery(&mut self, name: String, mut clip: Clip, source: String) {
        if self.images.still() {
            clip.stand();
        }
        self.focus = Focus::default();
        self.images.gallery = Some(Gallery {
            clip: Some(clip),
            ..Gallery::open(vec![(source, name)], 0)
        });
    }
    pub fn photo_result(&mut self, source: &str, result: PhotoResult) {
        let still = self.images.still();
        let Some(g) = self
            .images
            .gallery
            .as_mut()
            .filter(|g| !source.is_empty() && g.source() == source)
        else {
            return;
        };
        match result {
            PhotoResult::Loaded(mut picture, hash)
                if !picture.frames.is_empty() && g.clip.is_none() =>
            {
                if still {
                    picture.stand();
                }
                g.clip = Some(Clip::new(Some(picture)));
                g.hash = Some(hash);
                g.failed = false;
            }
            PhotoResult::Failed(Want::Show) => g.failed = g.clip.is_none(),
            PhotoResult::Saved if g.saving => {
                g.saving = false;
                g.note = tr!(
                    "Zapisano w folderze Pobrane",
                    "Saved to Downloads",
                    "Im Download-Ordner gespeichert"
                )
            }
            PhotoResult::Failed(Want::Save(..)) => {
                g.saving = false;
                g.note = tr!("Błąd zapisu", "Save failed", "Speichern fehlgeschlagen")
            }
            PhotoResult::Failed(Want::Copy) => {
                g.note = tr!("Błąd kopiowania", "Copy failed", "Kopieren fehlgeschlagen")
            }
            // The clipboard's picture never comes here.
            PhotoResult::Loaded(..) | PhotoResult::Saved | PhotoResult::Copy(_) => {}
        }
    }
    /// Opens picture `n` of `m` in the viewer, with the pictures it stands
    /// in one gallery with to step through.
    pub(crate) fn message_gallery(
        &mut self,
        m: &std::sync::Arc<stellarr_client::Message>,
        n: usize,
    ) {
        use chat_ops::parts::is_picture;
        let files = &m.attachments;
        if !files.get(n).is_some_and(is_picture) {
            return;
        }
        let start = files[..n]
            .iter()
            .rposition(|f| !is_picture(f))
            .map_or(0, |k| k + 1);
        let items: Vec<_> = files[start..]
            .iter()
            .take_while(|f| is_picture(f))
            .map(|f| (format!("/assets/{}", f.id), f.name.clone()))
            .collect();
        let source = items[n - start].0.clone();
        self.gallery(items, &source);
    }
    /// Picture `n` of row `i`, from the pointer.
    pub(crate) fn channel_picture(&mut self, i: usize, n: usize) {
        let Some(m) = self
            .channel_front()
            .messages
            .get(i)
            .and_then(Row::wire)
            .cloned()
        else {
            return;
        };
        self.message_gallery(&m, n);
        if let Some(g) = self.images.gallery.as_mut() {
            g.channel = true
        }
    }
    /// Drop images which disappeared on deletion, eviction or a visibility reset.
    pub(crate) fn retain_gallery(&mut self) {
        if let Some(message) = self.images.gallery.as_ref().and_then(|g| g.thread.as_ref()) {
            if !self.panel.thread_contains(message) {
                self.images.gallery = None
            }
            return;
        }
        if let Some(page) = self.images.gallery.as_ref().and_then(|g| g.gif.as_ref()) {
            // The GIF is of a message on screen, a channel's or a private one.
            if !self
                .front()
                .messages
                .iter()
                .any(|r| r.body.contains(page) && !r.body.contains("||"))
            {
                self.images.gallery = None;
            }
            return;
        }
        if !self.images.gallery.as_ref().is_some_and(|g| g.channel) {
            return;
        }
        let allowed: std::collections::HashSet<_> = self.rooms[self.active]
            .messages
            .iter()
            .filter_map(|row| row.remote.as_ref()?.raw.as_ref())
            .flat_map(|m| m.attachments.iter())
            .filter(|f| f.content_type.starts_with("image/"))
            .map(|f| f.id.as_str())
            .collect();
        if let Some(g) = self.images.gallery.as_mut() {
            let source = g.source().to_owned();
            g.items.retain(|(url, _)| {
                url.strip_prefix("/assets/")
                    .is_some_and(|id| allowed.contains(id))
            });
            if let Some(index) = g.items.iter().position(|(url, _)| *url == source) {
                g.index = index
            } else {
                self.images.gallery = None
            }
        }
    }
    /// The viewer's page: the whole window.
    fn gallery_page(&self) -> Rect {
        Rect::new(0, 0, self.geometry.w, self.geometry.h)
    }
    /// The picture on the stage and its own size: the original, or the
    /// smaller copy its message shows until the original is in.
    fn viewed(&self) -> Option<(stellarr_ui::paint::Picture<'_>, (u32, u32))> {
        let g = self.images.gallery.as_ref()?;
        match &g.clip {
            _ if g.video.is_some() => None,
            Some(clip) => clip.still(),
            None => {
                let smaller = format!("{}/preview", g.source());
                let stills = &self.images.stills;
                stills
                    .file(&smaller)
                    .or_else(|| stills.file(g.source()))
                    .or_else(|| {
                        let picture = self.kept_picture(&smaller)?;
                        Some((picture, (picture.width, picture.height)))
                    })
            }
        }
    }
    /// What the pointer is on: a button of the viewer or an entry of its
    /// menu, both under its hand.
    pub(crate) fn gallery_cursor(&self) -> Cursor {
        let hot = self.images.gallery.as_ref().is_some_and(|g| {
            let Some((x, y)) = self.pointer else {
                return false;
            };
            self.on_gallery_menu(g, x, y).unwrap_or_else(|| {
                let places = places(self.screen(), g.many());
                let mut tools = places.tools(g.saves()).into_iter();
                let mut parts = self.clip_screen_parts().into_iter();
                tools.any(|(_, r)| r.contains(x, y)) || parts.any(|(_, r)| r.contains(x, y))
            })
        });
        if hot {
            Cursor::Pointer
        } else {
            Cursor::Default
        }
    }
    pub(crate) fn gallery_event(&mut self, event: &Event) -> bool {
        // A video that fills the window from its page is over it.
        if self.images.gallery.is_none() || self.clip_viewer_open() {
            return false;
        }
        if self.gallery_menu_event(event) {
            return true;
        }
        let parts = self.clip_screen_parts();
        if self.clip_page().is_some() {
            // `.att-video.expanded` takes the whole room, so only a press on
            // the margins round it closes the page.
            let room = self.gallery_room();
            let on_room = self.pointer.is_some_and(|(x, y)| room.contains(x, y));
            if self.clip_screen_event(event) || on_room && matches!(event, Event::Down) {
                return true;
            }
        }
        let screen = self.screen();
        let whole = self.viewed().map(|(_, whole)| whole);
        let (pointer, finger) = (self.pointer, self.shell.finger);
        let Some(g) = self.images.gallery.as_mut() else {
            return false;
        };
        let at = places(screen, g.many());
        let picture = whole.map(|whole| g.place(at.room, whole));
        let tools = at.tools(g.saves());
        let over = pointer.and_then(|(x, y)| {
            let (tool, _) = tools.iter().find(|(_, r)| r.contains(x, y))?;
            Some(*tool)
        });
        let mut chosen = None;
        match event {
            Event::Move(x, y) => {
                match &mut g.held {
                    Some(Held::Pan(px, py)) => {
                        g.pan.0 += x - *px;
                        g.pan.1 += y - *py;
                        (*px, *py) = (*x, *y);
                        // No further than its edges.
                        if let Some(whole) = whole {
                            let r = g.place(at.room, whole);
                            g.pan = (
                                r.x - at.room.x - (at.room.width as i32 - r.width as i32) / 2,
                                r.y - at.room.y - (at.room.height as i32 - r.height as i32) / 2,
                            );
                        }
                    }
                    Some(Held::Swipe { from, along, dx }) => {
                        *dx = x - from.0;
                        let (across, down) = (dx.abs(), (y - from.1).abs());
                        if along.is_none() && across.max(down) >= SWIPE_START {
                            if across as f32 > down as f32 * SWIPE_AXIS {
                                *along = Some(true)
                            } else if down as f32 > across as f32 * SWIPE_AXIS {
                                *along = Some(false)
                            }
                        }
                    }
                    Some(Held::Page) | None => {}
                }
                self.pointer = Some((*x, *y));
                g.focus = None;
            }
            Event::Down => {
                g.focus = None;
                g.pressed = over;
                g.held = pointer
                    .filter(|&(x, y)| g.pressed.is_none() && at.stage.contains(x, y))
                    .map(|(x, y)| {
                        if picture.is_none_or(|r| !r.contains(x, y)) {
                            Held::Page
                        } else if finger && g.many() && g.zoom <= 0. {
                            Held::Swipe {
                                from: (x, y),
                                along: None,
                                dx: 0,
                            }
                        } else {
                            Held::Pan(x, y)
                        }
                    });
            }
            Event::Up => {
                chosen = g.pressed.take().filter(|t| over == Some(*t));
                match g.held.take() {
                    Some(Held::Page)
                        if pointer.is_some_and(|(x, y)| {
                            at.stage.contains(x, y)
                                && over.is_none()
                                && picture.is_none_or(|r| !r.contains(x, y))
                        }) =>
                    {
                        chosen = Some(Tool::Close)
                    }
                    Some(Held::Swipe {
                        along: Some(true),
                        dx,
                        ..
                    }) if dx.abs() >= SWIPE_STEP => {
                        chosen = Some(if dx > 0 { Tool::Prev } else { Tool::Next })
                    }
                    _ => {}
                }
            }
            Event::Leave | Event::Blur => {
                g.pressed = None;
                g.held = None;
                self.pointer = None;
            }
            Event::Tab { reverse } => {
                // A video's controls come after the bar's buttons.
                let n = tools.len() + parts.len();
                let on = g.video.as_ref().and_then(|v| v.focus);
                let now = match g.focus {
                    Some(tool) => tools.iter().position(|(t, _)| *t == tool),
                    None => parts
                        .iter()
                        .position(|(part, _)| Some(*part) == on)
                        .map(|k| k + tools.len()),
                };
                let to = match (now, reverse) {
                    (Some(i), false) => (i + 1) % n,
                    (Some(i), true) => (i + n - 1) % n,
                    (None, false) => 0,
                    (None, true) => n - 1,
                };
                g.focus = tools.get(to).map(|(tool, _)| *tool);
                if let Some(video) = &mut g.video {
                    let part = to.checked_sub(tools.len()).and_then(|k| parts.get(k));
                    video.focus = part.map(|(part, _)| *part);
                }
            }
            Event::Key(Key::Enter) if g.focus.is_some() => chosen = g.focus,
            Event::Key(Key::Enter) => g.paused = !g.paused,
            Event::Text(text) if text == " " => match g.focus {
                Some(_) => chosen = g.focus,
                None => g.paused = !g.paused,
            },
            Event::Key(Key::Escape) => chosen = Some(Tool::Close),
            Event::Key(Key::Left) => chosen = Some(Tool::Prev),
            Event::Key(Key::Right) => chosen = Some(Tool::Next),
            Event::Key(Key::Up) => g.zoom_by(1.),
            Event::Key(Key::Down) => g.zoom_by(-1.),
            Event::Key(Key::Home) => {
                g.zoom = 0.;
                g.pan = (0, 0)
            }
            Event::Scroll(by) => g.zoom_by(-*by as f64 / ZOOM_WHEEL),
            _ => {}
        }
        match chosen {
            Some(Tool::Close) => self.images.gallery = None,
            Some(tool @ (Tool::Prev | Tool::Next)) if g.many() => {
                self.action = Some(g.step(tool == Tool::Prev))
            }
            Some(Tool::Save) => self.save_viewed(),
            _ => {}
        }
        true
    }
    /// Saves the picture on show with the downloads.
    fn save_viewed(&mut self) {
        if let Some(of) = self.clip_page().map(Screen::carried).cloned() {
            return self.clip_use(&of, ClipPart::Download, None);
        }
        let Some(g) = self.images.gallery.as_mut().filter(|g| !g.saving) else {
            return;
        };
        if let Some(op) = g.sealed.clone() {
            self.save_private(op)
        } else if g.saves() {
            g.saving = true;
            g.note = web!("common.saving");
            self.action = Some(Action::Photo(Photo {
                source: g.source().into(),
                want: Want::Save(g.items[g.index].1.clone(), g.hash),
            }))
        }
    }
}

#[cfg(test)]
mod tests;
