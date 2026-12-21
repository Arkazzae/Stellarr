//! Foreground-only GIFs. Picker and transcript share one download slot.
//! Keep decoded frames only while their tiles are visible.
use super::*;
use std::collections::HashMap;
use stellarr_client::{
    gifs::{Handle, Item, Provider, Request, Update},
    images::Picture,
};
mod picker;

#[derive(Default)]
pub(super) struct Browser {
    provider: Option<Provider>,
    handle: Option<Handle>,
    hidden: bool,
    enabled: bool,
    saving: bool,
    serial: u64,
    picker: Option<picker::Picker>,
    /// What was looked for last, kept while the panel is closed.
    words: String,
    /// The press now held closed the panel.
    shut: bool,
    sending: Option<usize>,
    once: Option<String>,
    pending: Option<String>,
    visible: HashMap<String, Clip>,
}
/// A picture on show, an animated one at its present frame.
#[derive(Default)]
pub(crate) struct Clip {
    picture: Option<Picture>,
    index: usize,
    next: Option<u64>,
    /// Unique to this clip's pictures, so the GPU keeps each frame once.
    serial: u64,
}
static CLIPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
impl Clip {
    pub(crate) fn new(picture: Option<Picture>) -> Self {
        Self {
            picture,
            serial: CLIPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            ..Default::default()
        }
    }
    fn frame(&self) -> Option<&stellarr_client::images::Frame> {
        self.picture.as_ref()?.frames.get(self.index)
    }
    pub(crate) fn shape(&self) -> Option<(u32, u32)> {
        self.frame().map(|f| (f.width, f.height))
    }
    pub(crate) fn next(&self) -> Option<u64> {
        self.next
    }
    /// The present frame and the picture's own size.
    pub(crate) fn still(&self) -> Option<(stellarr_ui::paint::Picture<'_>, (u32, u32))> {
        let f = self.frame()?;
        let whole = match self.picture.as_ref()?.whole {
            (0, _) | (_, 0) => (f.width, f.height),
            whole => whole,
        };
        Some((self.picture(f), whole))
    }
    /// The first frame, which is what copying takes.
    pub(crate) fn first(&self) -> Option<&stellarr_client::images::Frame> {
        self.picture.as_ref()?.frames.first()
    }
    /// Stops where it is until the next tick.
    pub(crate) fn pause(&mut self) {
        self.next = None
    }
    /// Leaves the first frame alone, for reduced motion.
    pub(crate) fn stand(&mut self) {
        if let Some(p) = &mut self.picture {
            p.frames.truncate(1)
        }
        self.index = 0;
        self.next = None
    }
    fn picture<'a>(
        &self,
        f: &'a stellarr_client::images::Frame,
    ) -> stellarr_ui::paint::Picture<'a> {
        stellarr_ui::paint::Picture {
            id: self.serial.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ self.index as u64,
            version: self.serial,
            width: f.width,
            height: f.height,
            rgba: &f.rgba,
        }
    }
    /// Fills `r`, cropped to its shape, with corners rounded by `radius`.
    pub(crate) fn cover(&self, s: &mut Surface, r: Rect, radius: u32) {
        if let Some(f) = self.frame() {
            s.kept_cover(r, self.picture(f), radius);
        }
    }
    fn draw(&self, s: &mut Surface, r: Rect, crop: bool) {
        let Some(f) = self.frame() else {
            return;
        };
        let a = r.width as f64 / f.width as f64;
        let b = r.height as f64 / f.height as f64;
        let scale = if crop { a.max(b) } else { a.min(b) };
        let w = (f.width as f64 * scale).round() as u32;
        let h = (f.height as f64 * scale).round() as u32;
        let dst = Rect::new(
            r.x + (r.width as i32 - w as i32) / 2,
            r.y + (r.height as i32 - h as i32) / 2,
            w,
            h,
        );
        let picture = self.picture(f);
        s.with_clip(r, |s| {
            s.kept_bitmap(dst, picture, false);
        });
    }
    pub(crate) fn size(&self) -> usize {
        self.picture
            .iter()
            .flat_map(|p| &p.frames)
            .map(|f| f.rgba.len())
            .sum()
    }
    pub(crate) fn tick(&mut self, now: u64) {
        if let Some(p) = &self.picture
            && p.frames.len() > 1
            && self.next.is_none_or(|t| t <= now)
        {
            if self.next.is_some() {
                self.index = (self.index + 1) % p.frames.len()
            }
            self.next = Some(now + u64::from(p.frames[self.index].delay_ms.max(67)));
        }
    }
}
impl Browser {
    pub(super) fn active_provider(&self) -> Option<&Provider> {
        self.provider.as_ref().filter(|_| self.enabled)
    }
    /// Whether nobody sees the window.
    pub(super) fn hidden(&self) -> bool {
        self.hidden
    }
    pub(super) fn open(&self) -> bool {
        self.picker.is_some()
    }
    pub(super) fn privacy(&self) -> Option<bool> {
        (self.provider.as_ref()?.template.is_none() && !self.saving).then_some(self.enabled)
    }
    pub(super) fn deadline(&self) -> Option<u64> {
        if self.hidden {
            return None;
        }
        self.visible
            .values()
            .filter_map(|v| v.next)
            .chain(self.picker.as_ref().and_then(|p| p.due))
            .min()
    }
    fn request(&mut self, r: Request) {
        self.serial += 1;
        if let Some(h) = &self.handle {
            h.send(self.serial, r)
        }
    }
    fn cancel(&mut self) {
        if !self.saving {
            self.serial += 1;
            if let Some(h) = &self.handle {
                h.cancel()
            }
        }
        self.pending = None;
        self.once = None;
    }
    pub(super) fn reset_media(&mut self) {
        if self.pending.is_some() || self.once.is_some() {
            self.cancel()
        }
        self.visible.clear();
    }
    pub(super) fn close(&mut self) {
        if let Some(p) = self.picker.take() {
            self.words = p.query.body;
        }
        self.cancel();
        self.visible.clear();
    }
    /// The window is out of sight or without the keys. An open panel stays
    /// with its pictures at rest, and what was on its way is asked for again
    /// on return.
    fn rest(&mut self) {
        self.cancel();
        let Some(p) = &mut self.picker else {
            return self.visible.clear();
        };
        if std::mem::take(&mut p.loading) && p.items.is_empty() {
            p.due = Some(0)
        }
    }
    pub(super) fn finish(&mut self, index: usize, failed: bool) -> bool {
        if self.sending != Some(index) {
            return false;
        }
        self.sending = None;
        if failed {
            if let Some(p) = self.picker.as_mut() {
                p.send_error = true
            }
        } else {
            self.close()
        }
        true
    }
}
impl ChatScene {
    pub(super) fn gif_offered(&self) -> bool {
        self.gifs.enabled && self.live.is_some() && !self.no_text()
    }
    pub(super) fn held_giphy(&self, url: &str) -> bool {
        self.gifs.privacy() == Some(false)
            && !self.social.open
            && !self.gifs.hidden
            && self
                .gifs
                .provider
                .as_ref()
                .and_then(|p| p.id(url))
                .is_some()
            && self
                .room()
                .messages
                .iter()
                .chain(self.panel.visible_thread_rows())
                .any(|r| r.body.contains(url) && !r.body.contains("||"))
    }
    pub(super) fn show_giphy_once(&mut self, url: String) {
        if !self.held_giphy(&url) {
            return;
        }
        let Some(id) = self.gifs.provider.as_ref().and_then(|p| p.id(&url)) else {
            return;
        };
        self.gifs
            .request(Request::ShowOnce(id.into(), self.images.still()));
        self.gifs.once = Some(url);
        self.notice(tr!(
            "Wczytywanie GIF-a…",
            "Loading GIF…",
            "GIF wird geladen…"
        ))
    }
    pub(super) fn set_giphy(&mut self, on: bool) {
        if self.gifs.privacy() != Some(!on) {
            return;
        }
        self.gifs.close();
        self.gifs.enabled = false;
        self.gifs.saving = true;
        self.gifs.request(Request::Privacy(on));
        self.apply_gif_cards(self.active);
        self.relayout();
    }
    pub fn gif_update(&mut self, update: Update) {
        let b = &mut self.gifs;
        match update {
            Update::Ready(provider, h, on) => {
                b.provider = Some(provider);
                b.handle = Some(h);
                b.enabled = on;
                self.apply_gif_cards(self.active);
                self.relayout();
            }
            Update::Privacy(result) => {
                b.close();
                b.enabled = result.unwrap_or(false);
                let saving = std::mem::take(&mut b.saving);
                if saving {
                    self.notice(match result {
                        None => tr!(
                            "Nie zapisano ustawienia GIPHY",
                            "Could not save GIPHY setting",
                            "GIPHY-Einstellung nicht gespeichert"
                        ),
                        Some(true) => tr!("Włączono GIPHY", "GIPHY enabled", "GIPHY aktiviert"),
                        Some(false) => {
                            tr!("Wyłączono GIPHY", "GIPHY disabled", "GIPHY deaktiviert")
                        }
                    })
                }
                self.apply_gif_cards(self.active);
                self.relayout()
            }
            Update::Results(id, page) if id == b.serial => {
                let Some(p) = b.picker.as_mut() else { return };
                p.loading = false;
                p.failed = page.is_none();
                if let Some(page) = page {
                    for i in page.items {
                        if !p.items.iter().any(|a| a.id == i.id) {
                            p.items.push(i)
                        }
                    }
                    p.more = page.next;
                }
            }
            Update::Media(id, mut picture) if b.serial == id => {
                if let Some(page) = b.once.take() {
                    self.notice("");
                    if self.held_giphy(&page) && !self.tools.is_open() {
                        if let Some(pic) = picture {
                            self.memory_gallery("GIPHY".into(), pic, Some(page));
                        } else {
                            self.notice(tr!(
                                "GIF niedostępny",
                                "GIF unavailable",
                                "GIF nicht verfügbar"
                            ))
                        }
                    }
                    return;
                }
                if let Some(key) = b.pending.take() {
                    let used: usize = b.visible.values().map(Clip::size).sum();
                    if let Some(p) = &mut picture
                        && !p.frames.is_empty()
                    {
                        let bytes: usize = p.frames.iter().map(|f| f.rgba.len()).sum();
                        if used + bytes > 32 * 1024 * 1024 {
                            p.frames.truncate(1)
                        }
                        if used + p.frames[0].rgba.len() > 36 * 1024 * 1024 {
                            picture = None
                        }
                    }
                    let picture = picture.filter(|p| !p.frames.is_empty());
                    b.visible.insert(key, Clip::new(picture));
                }
            }
            _ => {}
        }
    }
    // Rebuild only on a provider or privacy transition. Live edits are
    // parsed with the provider as part of the ordinary row merge.
    pub(super) fn apply_gif_cards(&mut self, index: usize) {
        self.refresh_thread_gifs(index);
        let provider = self.gifs.active_provider();
        let room = &mut self.rooms[index];
        for (i, row) in room.messages.iter_mut().enumerate() {
            if !row.body.contains("https://") || row.body.contains("||") {
                continue;
            }
            row.rich = inline::Rich::channel(
                &row.body,
                row.wire().map(|m| m.as_ref()),
                provider,
                &self.images.emoji,
            );
            room.timeline
                .set_height(i, row.height(self.geometry.column(), self.appearance.style))
        }
    }
    pub(super) fn open_gif_card(&mut self, page: &str) -> bool {
        let Some(provider) = self.gifs.provider.as_ref() else {
            return false;
        };
        let Some(id) = provider.id(page) else {
            return false;
        };
        let Some(picture) = self.gifs.visible.remove(id).and_then(|c| c.picture) else {
            return false;
        };
        self.memory_gallery(provider.name.clone(), picture, Some(page.into()));
        true
    }
    pub(super) fn draw_gif_card(&self, s: &mut Surface, id: &str, r: Rect) {
        if let Some(clip) = self.gifs.visible.get(id).filter(|c| c.picture.is_some()) {
            clip.draw(s, r, false)
        } else {
            draw(
                s,
                r.x + 10,
                r.y + 11,
                if self.gifs.visible.contains_key(id) {
                    tr!("Otwórz link", "Open link", "Link öffnen")
                } else {
                    "GIF…"
                },
                13,
                DIM,
            )
        }
    }
    pub fn gif_visibility(&mut self, visible: bool) {
        if self.gifs.hidden == visible {
            self.gifs.hidden = !visible;
            if !visible {
                self.gifs.rest()
            }
        }
    }
    pub(super) fn tick_gifs(&mut self, now: u64) {
        if self.gifs.once.is_some()
            && (self.social.open
                || self.tools.is_open()
                || self.appearance.open
                || self.room_in_call())
        {
            self.gifs.close();
            self.notice("");
        }
        if self.gifs.hidden || !self.gifs.enabled {
            return;
        }
        if self.social.open
            || self.tools.is_open()
            || self.shell.drawer
            || self.overlay()
            || self.appearance.open
            || self.gallery_open()
            || self.room_in_call()
            || self.no_text()
        {
            if self.gifs.open() || self.gifs.pending.is_some() || !self.gifs.visible.is_empty() {
                self.gifs.close();
            }
            return;
        }
        let grid = self.gifs.open().then(|| self.gif_grid());
        let show_room = !self.room_covered();
        let b = &mut self.gifs;
        let ids: Vec<_> = if let (Some(grid), Some(p)) = (grid.as_ref(), &mut b.picker) {
            if p.due.is_some_and(|t| t <= now) {
                p.begin();
                let req = Request::Search(p.query.body.clone(), language::current(), 0);
                b.request(req);
                return;
            }
            p.scroll = p.scroll.min(grid.max_scroll(p));
            grid.visible(p)
                .map(|i| p.items[i].id.as_str())
                .collect::<Vec<_>>()
        } else {
            let room = &self.rooms[self.active];
            room.timeline
                .visible()
                .filter(|_| show_room)
                .map(|i| &room.messages[i])
                .chain(self.panel.visible_thread_rows())
                .flat_map(|row| row.cards())
                .filter_map(|card| card.gif.as_deref())
                .collect()
        };
        b.visible.retain(|id, _| ids.contains(&id.as_str()));
        for clip in b.visible.values_mut() {
            clip.tick(now)
        }
        let cancel = b
            .pending
            .as_ref()
            .is_some_and(|key| !ids.contains(&key.as_str()));
        // A visible in-flight request already owns the single download slot.
        // Avoid cloning another ID on every frame until that slot is free.
        if !cancel && b.pending.is_some() {
            return;
        }
        let next = ids
            .into_iter()
            .find(|id| !b.visible.contains_key(*id))
            .map(str::to_owned);
        if cancel {
            b.cancel()
        }
        if b.picker
            .as_ref()
            .is_some_and(|p| p.loading || p.due.is_some())
        {
            return;
        }
        if let Some(id) = next {
            let req = if let Some(p) = &b.picker {
                let item = p.items.iter().find(|i| i.id == id).unwrap();
                Request::Preview(item.clone(), self.images.still())
            } else {
                Request::Full(id.clone(), self.images.still())
            };
            b.pending = Some(id);
            b.request(req);
        } else if let (Some(grid), Some(p)) = (grid, b.picker.as_mut())
            && let Some(offset) = p.more
            && !p.failed
            && !p.items.is_empty()
            && grid.max_scroll(p).saturating_sub(p.scroll) <= 320
        {
            p.loading = true;
            let req = Request::Search(p.query.body.clone(), language::current(), offset);
            b.request(req);
        }
    }
}

#[cfg(test)]
impl ChatScene {
    fn fixture_open(&mut self) {
        let (provider, page) = stellarr_client::gifs::fixture();
        self.gifs.provider = Some(provider);
        self.gifs.enabled = true;
        self.relayout();
        self.activate(Control::Gif);
        self.tick_gifs(0);
        self.gif_update(Update::Results(self.gifs.serial, Some(page)));
    }
    pub(super) fn fixture_gifs(&mut self, rgba: Vec<u8>) {
        self.fixture_open();
        for item in &self.gifs.picker.as_ref().unwrap().items {
            self.gifs.visible.insert(
                item.id.clone(),
                Clip::new(Some(Picture {
                    frames: vec![stellarr_client::images::Frame {
                        width: 280,
                        height: 168,
                        rgba: rgba.clone(),
                        delay_ms: 0,
                    }],
                    ..Default::default()
                })),
            );
        }
        self.tick_gifs(1)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn scene(w: u32) -> ChatScene {
        ChatScene::connected(
            w,
            700,
            "Room".into(),
            "Me".into(),
            vec!["one".into(), "two".into()],
        )
    }
    #[test]
    fn keyboard_send_and_retry_preserve_identical_draft_and_reply() {
        let mut c = scene(320);
        let page = "https://orbit.example/g/star-1";
        c.rooms[0].draft.insert(page);
        c.rooms[0].mode = Some(Mode::Reply("id".into(), "message".into()));
        c.fixture_open();
        assert!(c.geometry.text.width >= 64);
        for k in [Key::Down, Key::Right, Key::Enter] {
            c.event(Event::Key(k), 0);
        }
        for err in [Some("failed"), None] {
            assert_eq!(
                c.take_action(),
                Some(Action::Reply(0, "id".into(), page.into()))
            );
            c.event(Event::Key(Key::Enter), 0);
            assert_eq!(c.take_action(), None);
            c.finish_send(0, err);
            assert_eq!(c.room().draft.body, page);
            assert_eq!(c.gifs.open(), err.is_some());
            assert_eq!(c.room().mode.is_some(), err.is_some());
            if err.is_some() {
                c.event(Event::Key(Key::Enter), 1);
            }
        }
    }
    #[test]
    fn search_debounce_switch_and_hidden_cancel() {
        let mut c = scene(1280);
        c.fixture_open();
        c.event(Event::Text("ł".repeat(75)), 100);
        assert_eq!(
            c.gifs.picker.as_ref().unwrap().query.body.chars().count(),
            50
        );
        let serial = c.gifs.serial;
        c.tick_gifs(379);
        assert_eq!(c.gifs.serial, serial);
        c.tick_gifs(380);
        assert_ne!(c.gifs.serial, serial);
        c.gif_update(Update::Results(
            serial,
            Some(stellarr_client::gifs::fixture().1),
        ));
        assert!(c.gifs.picker.as_ref().unwrap().items.is_empty());
        c.gif_update(Update::Results(c.gifs.serial, None));
        assert!(c.gifs.picker.as_ref().unwrap().failed);
        c.focus.focused = Some(Control::Channel(1));
        c.activate(Control::Channel(1));
        assert!(!c.gifs.open());
        c.fixture_open();
        c.tick_gifs(381);
        assert!(c.gifs.pending.is_some());
        c.gif_visibility(false);
        c.tick_gifs(382);
        assert!(c.gifs.deadline().is_none() && c.gifs.pending.is_none());
    }
    #[test]
    fn channel_links_keep_anchor_and_never_resolve_spoilers() {
        let mut c = scene(320);
        let rows: Vec<_> = (0..35).map(|i| i.to_string()).collect();
        let raw = std::sync::Arc::new(stellarr_client::Message::default());
        let sync = |c: &mut ChatScene| {
            c.snapshot(
                0,
                rows.iter().enumerate().map(|(i, id)| Message {
                    raw: Some(&raw),
                    id,
                    name: "Test",
                    created_at: "2026-12-19 18:02",
                    content: match i {
                        0 => "https://orbit.example/g/star-1",
                        1 => "||https://orbit.example/g/star-2||",
                        2 => {
                            "See https://orbit.example/g/star-3 and https://orbit.example/g/star-4"
                        }
                        3 => "[hidden](https://orbit.example/g/star-5)",
                        4 => "`https://orbit.example/g/star-6`",
                        _ => "Hello",
                    },
                    edited: false,
                    own: false,
                    author_id: id,
                    reply: None,
                    likes: 0,
                    liked: false,
                }),
                false,
            )
        };
        sync(&mut c);
        c.scroll_by(-300);
        let row = c.room().timeline.visible().start;
        let y = c.row_y(row);
        c.gifs.provider = Some(stellarr_client::gifs::fixture().0);
        c.gifs.enabled = true;
        c.apply_gif_cards(0);
        assert_eq!(
            c.room().messages[0].cards()[0].gif.as_deref(),
            Some("star-1")
        );
        assert!(c.room().messages[1].cards().is_empty());
        assert_eq!(c.room().messages[2].cards().len(), 2);
        assert!(c.room().messages[3].cards().is_empty());
        assert!(c.room().messages[4].cards().is_empty());
        assert_eq!(y, c.row_y(row));
        c.tick_gifs(0);
        assert!(c.gifs.pending.is_none());
        c.scroll_by(i64::MIN);
        c.tick_gifs(16);
        assert_eq!(c.gifs.pending.as_deref(), Some("star-1"));
        let request = c.gifs.serial;
        c.tick_gifs(32);
        assert_eq!(c.gifs.serial, request);
        c.scroll_by(i64::MAX);
        c.tick_gifs(48);
        assert!(c.gifs.pending.is_none());
        assert!(c.gifs.visible.is_empty());
        assert!(c.gifs.serial > request);
    }
    #[test]
    #[ignore = "benchmark synthetic GIF scene"]
    fn gif_cost() {
        use std::time::Instant;
        let mut c = ChatScene::new(1280, 800, 10000);
        let mut s = Surface::recorder(1280, 800);
        let measure = |c: &mut ChatScene, s: &mut Surface| {
            let (mut samples, mut copied) = (Vec::new(), 0);
            for i in 0..110 {
                let t = Instant::now();
                c.tick_gifs(i);
                s.reset();
                c.draw(s);
                if i >= 10 {
                    samples.push(t.elapsed().as_nanos());
                    // What the frame hands the GPU: its own pictures and
                    // the kept rows it wrote.
                    let kept = s.kept_rows().1.len() * 2048 * 4;
                    copied += s.sprites().len() + kept;
                }
            }
            samples.sort_unstable();
            eprintln!(
                "p50 {} ns p95 {} ns, {} clips, {} RGBA bytes, {} picture bytes a frame",
                samples[49],
                samples[94],
                c.gifs.visible.len(),
                c.gifs.visible.values().map(Clip::size).sum::<usize>(),
                copied / 100
            )
        };
        measure(&mut c, &mut s);
        c.gifs.enabled = true;
        c.gifs.provider = Some(stellarr_client::gifs::fixture().0);
        measure(&mut c, &mut s);
        let mut c = scene(1280);
        c.resize(1280, 800);
        c.fixture_gifs(vec![255; 280 * 168 * 4]);
        measure(&mut c, &mut s);
    }
}

#[test]
fn one_off_consent_stays_in_its_channel() {
    let mut c = ChatScene::connected(
        320,
        700,
        "Room".into(),
        "Me".into(),
        vec!["one".into(), "two".into()],
    );
    let page = "https://giphy.com/gifs/test-Xy1";
    let m = std::sync::Arc::new(stellarr_client::Message::default());
    c.snapshot(
        0,
        [Message {
            raw: Some(&m),
            id: "1",
            name: "Name",
            created_at: "2026-12-19 18:02",
            content: page,
            edited: false,
            own: false,
            author_id: "u",
            reply: None,
            likes: 0,
            liked: false,
        }],
        false,
    );
    c.gifs.provider = Some(Provider {
        name: "GIPHY".into(),
        template: None,
        credit: "GIPHY".into(),
        attribution: None,
    });
    c.tick_gifs(0);
    assert!(!c.gif_offered() && c.gifs.pending.is_none());
    assert!(!c.held_giphy("https://giphy.com/gifs/else"));
    assert!(c.held_giphy(page));
    c.show_giphy_once(page.into());
    assert!(!c.gif_offered() && c.gifs.once.is_some());
    c.focus.focused = Some(Control::Channel(1));
    c.activate_live();
    assert!(c.gifs.once.is_none() && !c.held_giphy(page));
}

#[test]
fn expanded_thread_resolves_only_visible_unconcealed_gifs() {
    use stellarr_client::{Message as Wire, chat_ops::ResultView};
    let mut c = ChatScene::connected(320, 700, "Room".into(), "Me".into(), vec!["one".into()]);
    c.open_thread(0, "root".into(), true);
    let Some(Action::Lookup(0, token, _)) = c.take_action() else {
        panic!()
    };
    let list = [
        ("root", "||https://orbit.example/g/star-1||"),
        ("reply", "https://orbit.example/g/star-2"),
    ]
    .map(|(id, content)| Wire {
        id: id.into(),
        content: content.into(),
        ..Default::default()
    });
    c.lookup_result(0, token, ResultView::Thread("root".into(), list.into()));
    c.gifs.provider = Some(stellarr_client::gifs::fixture().0);
    c.gifs.enabled = true;
    c.apply_gif_cards(0);
    c.tick_gifs(0);
    assert_eq!(c.gifs.pending.as_deref(), Some("star-2"));
    c.thread_changed(
        0,
        stellarr_client::chat_ops::ThreadChange::Removed("reply".into()),
    );
    c.tick_gifs(16);
    assert!(c.gifs.pending.is_none());
}
