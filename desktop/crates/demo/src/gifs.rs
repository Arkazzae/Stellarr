//! Foreground-only GIFs. Picker and transcript share one download slot.
//! Keep decoded frames only while their tiles are visible.
use super::*;
use crate::chat_ops::parts::Shape;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, mpsc::TryRecvError},
};
use stellarr_client::{
    gifs::{Handle, Item, Provider, Request, Update},
    images::{Frame, Picture, Reel},
};
mod picker;

#[derive(Default)]
pub(super) struct Browser {
    provider: Option<Provider>,
    /// The instance has said which provider it has, if any.
    settled: bool,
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
    /// The GIFs loaded by a press while GIPHY is off.
    by_hand: HashSet<String>,
    pending: Option<String>,
    /// The GIFs of the messages on view, by id.
    visible: HashMap<String, Shown>,
    /// The picker's own, smaller ones.
    tiles: HashMap<String, Clip>,
}
/// A message's GIF: its picture, which may not have come, and what its
/// provider says of it.
#[derive(Default)]
struct Shown {
    clip: Clip,
    item: Option<Item>,
}
#[cfg(test)]
impl Browser {
    /// One that shows GIFs, for tests outside of it.
    pub(super) fn offering() -> Self {
        Self {
            provider: Some(stellarr_client::gifs::fixture().0),
            enabled: true,
            ..Default::default()
        }
    }
    /// One of an instance with GIPHY, which the account has off.
    pub(super) fn held() -> Self {
        Self {
            provider: Some(Provider {
                name: "GIPHY".into(),
                template: None,
                credit: "GIPHY".into(),
                attribution: None,
            }),
            settled: true,
            ..Default::default()
        }
    }
    /// The GIF on its way.
    pub(super) fn wanted(&self) -> Option<&str> {
        self.pending.as_deref()
    }
}
/// A picture on show, an animated one at its present frame.
#[derive(Default)]
pub(crate) struct Clip {
    picture: Option<Arc<Picture>>,
    index: usize,
    /// A film as it runs, the frame of it on show and how many there were.
    reel: Option<Reel>,
    taken: Option<Arc<Frame>>,
    count: u64,
    next: Option<u64>,
    /// Stays on its first frame.
    stands: bool,
    /// Unique to this clip's pictures, so the GPU keeps each frame once.
    serial: u64,
}
fn serial() -> u64 {
    static CLIPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    CLIPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}
impl Clone for Clip {
    /// The same picture on the same frame. A film starts over, with frames
    /// of its own.
    fn clone(&self) -> Self {
        Self {
            picture: self.picture.clone(),
            reel: None,
            taken: self.taken.clone(),
            serial: if self.taken.is_some() {
                serial()
            } else {
                self.serial
            },
            ..*self
        }
    }
}
impl Clip {
    pub(crate) fn new(picture: Option<Picture>) -> Self {
        Self {
            picture: picture.map(Arc::new),
            serial: serial(),
            ..Default::default()
        }
    }
    fn frame(&self) -> Option<&Frame> {
        let taken = self.taken.as_deref();
        taken.or_else(|| self.picture.as_ref()?.frames.get(self.index))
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
    pub(crate) fn first(&self) -> Option<&Frame> {
        self.picture.as_ref()?.frames.first()
    }
    /// Stops where it is until the next tick.
    pub(crate) fn pause(&mut self) {
        self.next = None
    }
    /// Leaves the first frame alone, for reduced motion.
    pub(crate) fn stand(&mut self) {
        self.stands = true;
        self.index = 0;
        self.taken = None;
        self.rest()
    }
    /// Moves again after [Self::stand].
    pub(crate) fn go(&mut self) {
        self.stands = false
    }
    /// Lets go of what it holds only to go on playing: a film's thread and
    /// the FFmpeg of a video. It starts over from its first frame.
    pub(crate) fn rest(&mut self) {
        self.reel = None;
        self.next = None
    }
    /// Whether a thread of its own unpacks it as it plays.
    pub(crate) fn films(&self) -> bool {
        !self.stands && self.picture.as_ref().is_some_and(|p| p.film.is_some())
    }
    #[cfg(test)]
    pub(crate) fn runs(&self) -> bool {
        self.reel.is_some()
    }
    fn picture<'a>(&self, f: &'a Frame) -> stellarr_ui::paint::Picture<'a> {
        stellarr_ui::paint::Picture {
            id: self.serial.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ self.index as u64,
            version: self.serial.wrapping_add(self.count),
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
    pub(crate) fn size(&self) -> usize {
        let taken = self.taken.as_ref().map_or(0, |f| f.rgba.len());
        self.picture.as_ref().map_or(0, |p| p.size()) + taken
    }
    pub(crate) fn tick(&mut self, now: u64) {
        let Some(p) = &self.picture else { return };
        if self.stands || !p.moves() || self.next.is_some_and(|t| t > now) {
            return;
        }
        // In time with the frame before, unless that was long ago.
        let due = self.next.filter(|t| now - t < 100).unwrap_or(now);
        let delay = if let Some(film) = &p.film {
            match self.reel.get_or_insert_with(|| film.play()).take() {
                Ok(frame) => {
                    let delay = frame.delay_ms;
                    self.taken = Some(Arc::new(frame));
                    self.count += 1;
                    delay
                }
                Err(TryRecvError::Empty) => {
                    self.next = Some(now + 10);
                    return;
                }
                Err(TryRecvError::Disconnected) => {
                    self.stands = true;
                    self.next = None;
                    return;
                }
            }
        } else {
            if self.next.is_some() {
                self.index = (self.index + 1) % p.frames.len()
            }
            p.frames[self.index].delay_ms
        };
        self.next = Some(due + u64::from(delay));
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
            .map(|v| &v.clip)
            .chain(self.tiles.values())
            .filter_map(Clip::next)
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
    }
    pub(super) fn reset_media(&mut self) {
        if self.pending.is_some() {
            self.cancel()
        }
        self.visible.clear();
        self.tiles.clear();
    }
    pub(super) fn close_picker(&mut self) {
        if let Some(p) = self.picker.take() {
            self.words = p.query.body;
        }
        self.cancel();
        self.tiles.clear();
    }
    /// Lets everything go, as leaving the channel does.
    pub(super) fn close(&mut self) {
        self.close_picker();
        self.visible.clear();
        self.by_hand.clear();
    }
    fn pause(&mut self) {
        self.visible.values_mut().for_each(|v| v.clip.rest());
        self.tiles.values_mut().for_each(Clip::rest);
    }
    /// Whether GIF `id` may be fetched for a message.
    fn fetches(&self, id: &str) -> bool {
        self.enabled || self.by_hand.contains(id)
    }
    /// The card of a message that is a GIF's page and nothing else. GIPHY's
    /// pages are known whichever provider the instance has.
    pub(super) fn card(&self, content: &str) -> Option<embeds::Card> {
        let page = content.trim();
        if !page.starts_with("https://") {
            return None;
        }
        let own = self.provider.as_ref().filter(|p| p.id(page).is_some());
        let id = match own {
            Some(p) => p.id(page)?,
            None => stellarr_client::gifs::giphy(page)?,
        };
        let state = match own {
            Some(p) if p.template.is_none() && !self.saving && !self.fetches(id) => {
                embeds::GifState::Held
            }
            None if self.settled => embeds::GifState::Gone,
            _ => embeds::GifState::Shown,
        };
        let custom = own
            .filter(|p| p.template.is_some())
            .map(|p| p.name.as_str());
        Some(embeds::Card::gif(page, id, custom, state))
    }
    /// The window is out of sight or without the keys. The pictures stand
    /// where they are, in the messages and in an open panel, and what was on
    /// its way is asked for again on return.
    fn rest(&mut self) {
        self.cancel();
        self.pause();
        let Some(p) = &mut self.picker else { return };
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
            self.close_picker()
        }
        true
    }
}
impl ChatScene {
    pub(super) fn gif_offered(&self) -> bool {
        self.gifs.enabled && self.live.is_some() && !self.no_text()
    }
    /// Loads the one GIF of `page` while GIPHY is off, for as long as its
    /// channel is open.
    pub(super) fn show_giphy(&mut self, page: &str) {
        let Some(id) = stellarr_client::gifs::giphy(page) else {
            return;
        };
        self.gifs.by_hand.insert(id.into());
        self.apply_gif_cards(self.active);
        self.relayout();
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
                b.settled = true;
                b.handle = Some(h);
                b.enabled = on;
                self.apply_gif_cards(self.active);
                self.relayout();
            }
            Update::Off => {
                b.close();
                b.provider = None;
                b.settled = true;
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
            Update::Media(id, media) if b.serial == id => {
                let Some(key) = b.pending.take() else { return };
                let (mut picture, item) = match media {
                    Some(m) => (Some(m.picture), Some(m.item)),
                    None => (None, None),
                };
                let clips = b.visible.values().map(|v| &v.clip);
                let used: usize = clips.chain(b.tiles.values()).map(Clip::size).sum();
                if let Some(p) = &mut picture
                    && !p.frames.is_empty()
                {
                    if used + p.size() > 32 * 1024 * 1024 {
                        p.stand()
                    }
                    if used + p.size() > 36 * 1024 * 1024 {
                        picture = None
                    }
                }
                let clip = Clip::new(picture.filter(|p| !p.frames.is_empty()));
                if b.open() {
                    b.tiles.insert(key, clip);
                } else {
                    b.visible.insert(key, Shown { clip, item });
                    self.measure_gifs();
                }
            }
            _ => {}
        }
    }
    /// Lets go of a conversation's GIFs, and of the ones loaded by hand
    /// wherever they were: the web forgets those with the page they were on.
    pub(super) fn leave_gifs(&mut self) {
        let by_hand = !self.gifs.by_hand.is_empty();
        self.gifs.close();
        if by_hand {
            self.apply_gif_cards(self.active);
        }
    }
    /// Gives the GIFs on view the room they turned out to need.
    fn measure_gifs(&mut self) {
        let seen = &self.gifs.visible;
        let shape = |row: &Row| {
            let card = row.cards().iter().find(|c| c.loads().is_some())?;
            let shape = match seen.get(card.loads()?)?.clip.still() {
                Some((_, (w, h))) => Shape::Known(w, h),
                None => Shape::Broken,
            };
            (row.found(&card.url) != Some(shape)).then(|| (card.url.clone(), shape))
        };
        if self.social.open {
            let mut found = vec![];
            if let Some((rows, timeline)) = self.social.talk_rows() {
                for i in timeline.visible() {
                    if let Some((url, shape)) = shape(&rows[i]) {
                        found.push((i, url, shape));
                    }
                }
            }
            self.social.measured(found);
            return;
        }
        let thread: Vec<_> = self.panel.visible_thread_rows().filter_map(shape).collect();
        let room = &self.rooms[self.active];
        let found: Vec<_> = room
            .timeline
            .visible()
            .filter_map(|i| Some((i, shape(&room.messages[i])?)))
            .collect();
        let (column, style) = (self.geometry.column(), self.appearance.style);
        let room = &mut self.rooms[self.active];
        for (i, (url, shape)) in found {
            if room.messages[i].measure(&url, shape) {
                room.timeline
                    .set_height(i, room.messages[i].height(column, style));
            }
        }
        if !thread.is_empty() {
            self.measure_thread_pictures(&thread);
        }
    }
    // Rebuild only on a provider or privacy transition. Live edits are
    // parsed with the provider as part of the ordinary row merge.
    pub(super) fn apply_gif_cards(&mut self, index: usize) {
        self.refresh_thread_gifs(index);
        self.refresh_private_gifs();
        let gifs = &self.gifs;
        let room = &mut self.rooms[index];
        for (i, row) in room.messages.iter_mut().enumerate() {
            if !row.body.contains("https://") || row.body.contains("||") {
                continue;
            }
            row.rich = inline::Rich::channel(
                &row.body,
                row.wire().map(|m| m.as_ref()),
                gifs,
                &self.images.emoji,
            );
            room.timeline
                .set_height(i, row.height(self.geometry.column(), self.appearance.style))
        }
    }
    /// Opens a message's GIF, once it is in, over the whole window.
    pub(super) fn open_gif(&mut self, id: &str, name: String, page: String) {
        let Some(shown) = self.gifs.visible.get(id) else {
            return;
        };
        let Some(item) = shown.item.as_ref().filter(|_| shown.clip.shape().is_some()) else {
            return;
        };
        let (clip, file) = (shown.clip.clone(), item.full.clone());
        self.gif_gallery(name, clip, file, page);
    }
    /// GIF `id` of a message as it is now; None until it is in.
    pub(super) fn gif_clip(&self, id: &str) -> Option<&Clip> {
        let clip = &self.gifs.visible.get(id)?.clip;
        clip.shape().is_some().then_some(clip)
    }
    /// Who made GIF `id`, once its provider has told of it.
    pub(super) fn gif_creator(&self, id: &str) -> Option<&str> {
        let item = self.gifs.visible.get(id)?.item.as_ref()?;
        Some(&item.creator)
    }
    /// What GIF `id` shows, in its provider's words.
    pub(super) fn gif_words(&self, id: &str) -> Option<&str> {
        let item = self.gifs.visible.get(id)?.item.as_ref()?;
        Some(&item.alt)
    }
    pub fn gif_visibility(&mut self, visible: bool) {
        if self.gifs.hidden == visible {
            self.gifs.hidden = !visible;
            if !visible {
                self.gifs.rest();
                self.images.stills.rest()
            }
        }
    }
    pub(super) fn tick_gifs(&mut self, now: u64) {
        if self.gifs.hidden {
            return;
        }
        let private = self.social.open;
        let away = if private {
            self.social.talk_rows().is_none()
        } else {
            self.room_in_call() || self.no_text()
        };
        let covered = self.appearance.open || away;
        let under = self.tools.is_open() || self.shell.drawer || self.overlay();
        if (private || covered || under || self.gallery_open()) && self.gifs.open() {
            self.gifs.close_picker();
        }
        if covered {
            if self.gifs.pending.is_some() || !self.gifs.visible.is_empty() {
                self.gifs.reset_media();
            }
            return;
        }
        if self.gallery_open() {
            self.gifs.pause();
            return;
        }
        // A row made anew, as after an edit, does not know its GIF's shape.
        if !self.gifs.visible.is_empty() {
            self.measure_gifs();
        }
        let grid = self.gifs.open().then(|| self.gif_grid());
        let picking = grid.is_some();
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
            let shown = if private {
                self.social.talk_rows()
            } else {
                show_room.then_some((room.messages.as_slice(), &room.timeline))
            };
            let thread = (!private).then(|| self.panel.visible_thread_rows());
            shown
                .into_iter()
                .flat_map(|(rows, timeline)| &rows[timeline.visible()])
                .chain(thread.into_iter().flatten())
                .flat_map(|row| row.cards())
                .filter_map(|card| card.loads())
                .filter(|id| b.enabled || b.by_hand.contains(*id))
                .collect()
        };
        // Under the picker the messages' GIFs go on, and none is fetched.
        if picking {
            b.tiles.retain(|id, _| ids.contains(&id.as_str()));
        } else {
            b.visible.retain(|id, _| ids.contains(&id.as_str()));
        }
        let clips = b.visible.values_mut().map(|v| &mut v.clip);
        for clip in clips.chain(b.tiles.values_mut()) {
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
            .find(|id| {
                if picking {
                    !b.tiles.contains_key(*id)
                } else {
                    !b.visible.contains_key(*id)
                }
            })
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
            } else if b.enabled {
                Request::Full(id.clone(), self.images.still())
            } else {
                Request::ShowOnce(id.clone(), self.images.still())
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
    /// Gives every GIF of the picker's page `rgba`, 280 by 168, in the
    /// messages.
    pub(super) fn fixture_gifs(&mut self, rgba: Vec<u8>) {
        self.fixture_open();
        for item in &self.gifs.picker.as_ref().unwrap().items {
            let picture = Picture {
                frames: vec![Frame {
                    width: 280,
                    height: 168,
                    rgba: rgba.clone(),
                    delay_ms: 0,
                }],
                ..Default::default()
            };
            let clip = Clip::new(Some(picture));
            self.gifs.tiles.insert(item.id.clone(), clip);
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
        // Only a message that is its page and nothing else is a GIF.
        assert_eq!(c.room().messages[0].cards()[0].loads(), Some("star-1"));
        for i in 1..5 {
            assert!(c.room().messages[i].cards().is_empty());
        }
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
                c.gifs
                    .visible
                    .values()
                    .map(|v| v.clip.size())
                    .sum::<usize>(),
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

/// A channel whose only message is `page`.
#[cfg(test)]
fn channel_with(page: &str) -> ChatScene {
    let mut c = ChatScene::connected(
        1280,
        800,
        "Room".into(),
        "Me".into(),
        vec!["one".into(), "two".into()],
    );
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
    c
}
#[cfg(test)]
fn press_card_part(c: &mut ChatScene, k: usize) {
    let (_, r) = c.preview_rects(0).nth(k).unwrap();
    c.event(Event::Move(r.x + 3, r.y + 3), 0);
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
}
#[test]
fn a_held_gif_comes_by_hand_and_only_in_its_channel() {
    let page = "https://giphy.com/gifs/test-Xy1";
    let mut c = channel_with(page);
    c.gifs = Browser::held();
    c.apply_gif_cards(0);
    c.tick_gifs(0);
    assert!(!c.gif_offered() && c.gifs.pending.is_none());
    assert_eq!(c.room().messages[0].cards()[0].loads(), None);
    // The card offers this one GIF and the way to its page.
    press_card_part(&mut c, 1);
    assert_eq!(c.take_action(), Some(Action::OpenWeb(page.into())));
    press_card_part(&mut c, 0);
    assert_eq!(c.room().messages[0].cards()[0].loads(), Some("Xy1"));
    c.tick_gifs(16);
    assert_eq!(c.gifs.pending.as_deref(), Some("Xy1"));
    assert!(!c.gif_offered());
    c.focus.focused = Some(Control::Channel(1));
    c.activate_live();
    assert!(!c.gifs.fetches("Xy1"));
}
#[test]
fn a_gif_takes_its_own_room_and_opens_with_its_address() {
    let page = "https://orbit.example/g/star-1";
    let mut c = channel_with(page);
    c.gifs.provider = Some(stellarr_client::gifs::fixture().0);
    c.gifs.settled = true;
    c.gifs.enabled = true;
    c.apply_gif_cards(0);
    c.tick_gifs(0);
    let held = c.room().timeline.height(0);
    let item = stellarr_client::gifs::fixture().1.items.remove(1);
    let file = item.full.clone();
    let picture = Picture {
        frames: vec![Frame {
            width: 280,
            height: 168,
            rgba: vec![255; 280 * 168 * 4],
            delay_ms: 0,
        }],
        ..Default::default()
    };
    let media = stellarr_client::gifs::Media { picture, item };
    c.gif_update(Update::Media(c.gifs.serial, Some(media)));
    assert_eq!(held - c.room().timeline.height(0), 316 - 170);
    press_card_part(&mut c, 0);
    assert!(c.gallery_open());
    assert_eq!(c.images.gallery.as_ref().unwrap().source(), file);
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
