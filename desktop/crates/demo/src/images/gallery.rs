use super::*;
use stellarr_client::images::{Frame, Photo, PhotoResult, Picture};
use stellarr_ui::text::centred;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Close,
    Prev,
    Next,
    Out,
    Fit,
    In,
    Save,
    Play,
}
#[derive(Default)]
pub(crate) struct Gallery {
    items: Vec<(String, String)>,
    index: usize,
    picture: Option<(Picture, Option<[u8; 32]>)>,
    /// Which picture shown since the program started this one is.
    serial: u64,
    frame: usize,
    next: Option<u64>,
    zoom: i32,
    pan: (i32, i32),
    drag: Option<(i32, i32)>,
    pressed: Option<Tool>,
    focus: Option<Tool>,
    note: &'static str,
    saving: bool,
    channel: bool,
    pub(crate) thread: Option<std::sync::Arc<stellarr_client::Message>>,
    gif: Option<String>,
}
impl Gallery {
    pub(crate) fn shows(&self, url: &str) -> bool {
        self.items.iter().any(|(item, _)| item == url)
    }
    fn source(&self) -> &str {
        &self.items[self.index].0
    }
    /// Shows `picture`, told apart from every one shown before.
    fn show(&mut self, picture: Picture, hash: Option<[u8; 32]>) {
        static SHOWN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        self.serial = SHOWN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.picture = Some((picture, hash));
    }
    fn current(&self) -> Option<&Frame> {
        self.picture.as_ref()?.0.frames.get(self.frame)
    }
    fn animated(&self) -> bool {
        self.picture.as_ref().is_some_and(|p| p.0.frames.len() > 1)
    }
    fn controls(&self, area: Rect) -> Vec<(Tool, Rect, String)> {
        use Tool::*;
        let w = area.width as i32;
        let y = area.y + area.height as i32 + 8;
        let z = (100. * 1.25f32.powi(self.zoom)).round() as u32;
        let mut list = vec![(Close, Rect::new(w - 43, area.y - 41, 34, 32), "×".into())];
        let mut line = vec![];
        if self.items.len() > 1 {
            line.extend([(Prev, "‹".into(), 32), (Next, "›".into(), 32)])
        }
        line.extend([
            (Out, "−".into(), 32),
            (Fit, format!("{z}%"), 55),
            (In, "+".into(), 32),
        ]);
        if self.animated() {
            line.push((Play, if self.next.is_some() { "Ⅱ" } else { "▶" }.into(), 32))
        }
        if matches!(self.picture, Some((_, Some(_)))) {
            line.push((Save, web!("settings.save").into(), 60))
        }
        let width = line.iter().map(|(_, _, d)| d + 4).sum::<u32>();
        let mut x = (w - width as i32 + 4) / 2;
        for (t, label, size) in line {
            list.push((t, Rect::new(x, y, size, 34), label));
            x += size as i32 + 4;
        }
        list
    }
    fn scaled(&self, area: Rect) -> Option<Rect> {
        let f = self.current()?;
        let scale = (area.width as f64 / f.width as f64).min(area.height as f64 / f.height as f64)
            * 1.25f64.powi(self.zoom);
        let w = (f.width as f64 * scale).round().max(1.) as u32;
        let h = (f.height as f64 * scale).round().max(1.) as u32;
        let pos = |n: u32, d: u32, p: i32| {
            let x = (n as i32 - d as i32) / 2;
            let max = (-x).max(0);
            x + p.clamp(-max, max)
        };
        Some(Rect::new(
            area.x + pos(area.width, w, self.pan.0),
            area.y + pos(area.height, h, self.pan.1),
            w,
            h,
        ))
    }
    fn load(&mut self) -> Action {
        self.next = None;
        self.frame = 0;
        self.picture = None;
        self.zoom = 0;
        self.pan = (0, 0);
        self.note = web!("common.loading");
        Action::Photo(Photo {
            source: self.source().into(),
            save: None,
        })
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
        if still && let Some(g) = self.images.gallery.as_mut() {
            g.next = None;
            g.frame = 0;
            if let Some((picture, _)) = g.picture.as_mut()
                && picture.frames.len() > 1
            {
                picture.frames.truncate(1);
                g.note = tr!("Ograniczony ruch", "Reduced motion", "Weniger Bewegung");
            }
        }
    }
    pub fn gallery_open(&self) -> bool {
        self.images.gallery.is_some()
    }
    pub fn next_frame(&self) -> Option<u64> {
        self.images
            .gallery
            .as_ref()
            .and_then(|g| g.next)
            .into_iter()
            .chain(self.gifs.deadline())
            .chain(self.board_frame())
            .chain(self.typing.deadline())
            .chain(self.settings_deadline())
            .chain(self.activity_deadline())
            .chain(self.stage_deadline())
            .chain(self.clip_deadline())
            .chain(self.invite_deadline())
            .chain(self.sound_deadline())
            .chain(self.memo_deadline())
            .chain(self.account_deadline())
            .chain(self.shell.probe_due)
            .chain(self.shell.events.due())
            .min()
    }
    pub(crate) fn animate_gallery(&mut self, now: u64) {
        if let Some(g) = self.images.gallery.as_mut()
            && g.next.is_some_and(|t| t <= now)
            && let Some((picture, _)) = g.picture.as_ref()
        {
            g.frame = (g.frame + 1) % picture.frames.len();
            g.next = Some(now + u64::from(picture.frames[g.frame].delay_ms.max(67)));
        }
    }
    pub(crate) fn gallery(&mut self, items: Vec<(String, String)>, source: &str) {
        let Some(index) = items.iter().position(|(url, _)| url == source) else {
            return;
        };
        let mut g = Gallery {
            items,
            index,
            ..Default::default()
        };
        self.focus = Focus::default();
        self.action = Some(g.load());
        self.images.gallery = Some(g);
    }
    // Decrypted frames never enter the asset queue. Saving requires the
    // separate authenticated download action in the conversation.
    pub(crate) fn private_gallery(&mut self, name: String, picture: Picture) {
        self.memory_gallery(name, picture, None);
    }
    pub(crate) fn memory_gallery(
        &mut self,
        name: String,
        mut picture: Picture,
        gif: Option<String>,
    ) {
        if picture.frames.is_empty() {
            return;
        }
        if self.images.still() {
            picture.frames.truncate(1);
        }
        self.focus = Focus::default();
        let mut g = Gallery {
            items: vec![(String::new(), name)],
            note: if picture.poster_only {
                tr!(
                    "Tylko pierwsza klatka",
                    "First frame only",
                    "Nur erstes Bild"
                )
            } else if gif.is_some() {
                "GIF"
            } else {
                "E2EE"
            },
            next: (gif.is_some() && picture.frames.len() > 1).then_some(0),
            gif,
            ..Default::default()
        };
        g.show(picture, None);
        self.images.gallery = Some(g);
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
                if !picture.frames.is_empty() && g.picture.is_none() =>
            {
                g.note = if still && picture.frames.len() > 1 {
                    picture.frames.truncate(1);
                    tr!("Ograniczony ruch", "Reduced motion", "Weniger Bewegung")
                } else if picture.poster_only {
                    tr!(
                        "Tylko pierwsza klatka",
                        "First frame only",
                        "Nur erstes Bild"
                    )
                } else {
                    ""
                };
                g.show(picture, Some(hash))
            }
            PhotoResult::Loaded(..) => return,
            PhotoResult::Saved if g.saving => {
                g.note = tr!(
                    "Zapisano w folderze Pobrane",
                    "Saved to Downloads",
                    "Im Download-Ordner gespeichert"
                )
            }
            PhotoResult::Saved => return,
            PhotoResult::Failed => {
                g.note = if g.saving {
                    tr!("Błąd zapisu", "Save failed", "Speichern fehlgeschlagen")
                } else {
                    tr!(
                        "Obraz niedostępny",
                        "Image unavailable",
                        "Bild nicht verfügbar"
                    )
                }
            }
        }
        g.saving = false
    }
    pub(crate) fn channel_gallery(&mut self, i: usize) -> bool {
        let Some((x, y)) = self.pointer else {
            return false;
        };
        let Some(row) = self.room().messages.get(i) else {
            return false;
        };
        let Some(meta) = row.remote.as_ref() else {
            return false;
        };
        let left = self.geometry.viewport.x + self.geometry.padding();
        let top = self.row_y(i);
        if !row.grouped
            && Rect::new(
                left,
                top + row.face_top(self.appearance.style) as i32,
                40,
                40,
            )
            .contains(x, y)
            && let Some(url) = self.images.avatars.get(&meta.author_id).cloned()
        {
            self.gallery(vec![(url.clone(), meta.name.clone())], &url);
            return true;
        }
        let Some(m) = meta.raw.as_ref() else {
            return false;
        };
        let mut at = top + self.room().timeline.height(i) as i32
            - self.appearance.style.pad as i32
            - row.extra_height(self.geometry.column()) as i32
            + row.preview_height(self.geometry.column()) as i32
            + m.poll
                .as_ref()
                .map_or(0, |p| chat_ops::cards::poll_height(p) as i32);
        for f in &m.attachments {
            if f.content_type.starts_with("image/") {
                if Rect::new(left + 52, at, self.geometry.column().min(480), 76).contains(x, y) {
                    let source = format!("/assets/{}", f.id);
                    let items = self
                        .room()
                        .messages
                        .iter()
                        .filter_map(|row| row.remote.as_ref()?.raw.as_ref())
                        .flat_map(|m| m.attachments.iter())
                        .filter(|f| f.content_type.starts_with("image/"))
                        .map(|f| (format!("/assets/{}", f.id), f.name.clone()))
                        .collect();
                    self.gallery(items, &source);
                    if let Some(g) = self.images.gallery.as_mut() {
                        g.channel = true
                    }
                    return true;
                }
                at += 84;
            } else {
                at += chat_ops::cards::file_height(f, self.geometry.column()) as i32
            }
        }
        false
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
            if !self
                .room()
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
    fn gallery_area(&self) -> Rect {
        let inset = self.voice_inset();
        Rect::new(
            0,
            50 + inset as i32,
            self.geometry.w,
            self.geometry.h.saturating_sub(102 + inset),
        )
    }
    pub(crate) fn gallery_event(&mut self, event: &Event, now: u64) -> bool {
        use Tool::*;
        let area = self.gallery_area();
        let Some(g) = self.images.gallery.as_mut() else {
            return false;
        };
        let list = g.controls(area);
        let hit = |pos: Option<(i32, i32)>| {
            pos.and_then(|(x, y)| {
                list.iter()
                    .find(|(_, r, _)| r.contains(x, y))
                    .map(|(t, ..)| *t)
            })
        };
        let button = match event {
            Event::Move(x, y) => {
                if let Some((px, py)) = g.drag {
                    g.pan.0 = g.pan.0.saturating_add(x.saturating_sub(px));
                    g.pan.1 = g.pan.1.saturating_add(y.saturating_sub(py));
                    if let Some(r) = g.scaled(area) {
                        g.pan = (
                            r.x - (area.width as i32 - r.width as i32) / 2,
                            r.y - area.y - (area.height as i32 - r.height as i32) / 2,
                        )
                    }
                    g.drag = Some((*x, *y))
                }
                self.pointer = Some((*x, *y));
                g.focus = None;
                None
            }
            Event::Down => {
                g.focus = None;
                g.pressed = hit(self.pointer);
                g.drag = self.pointer.filter(|(x, y)| area.contains(*x, *y));
                None
            }
            Event::Up => {
                g.drag = None;
                g.pressed.take().filter(|t| hit(self.pointer) == Some(*t))
            }
            Event::Leave | Event::Blur => {
                if matches!(event, Event::Blur) {
                    g.next = None
                }
                g.pressed = None;
                g.drag = None;
                self.pointer = None;
                None
            }
            Event::Tab { reverse } => {
                let n = list.len();
                let at = list.iter().position(|(t, ..)| Some(*t) == g.focus);
                g.focus = Some(
                    list[if *reverse {
                        (at.unwrap_or(0) + n - 1) % n
                    } else {
                        at.map_or(0, |i| (i + 1) % n)
                    }]
                    .0,
                );
                None
            }
            Event::Key(Key::Escape) => Some(Close),
            Event::Key(Key::Enter) => g.focus.or(Some(Play)),
            Event::Key(Key::Left) => Some(Prev),
            Event::Key(Key::Right) => Some(Next),
            Event::Key(Key::Home) => Some(Fit),
            Event::Key(Key::Up) => Some(In),
            Event::Key(Key::Down) => Some(Out),
            Event::Scroll(v) => Some(if *v < 0 { In } else { Out }),
            _ => None,
        };
        match button {
            Some(Close) => self.images.gallery = None,
            Some(Prev | Next) if !g.saving && g.items.len() > 1 => {
                let n = g.items.len();
                g.index = if button == Some(Prev) {
                    (g.index + n - 1) % n
                } else {
                    (g.index + 1) % n
                };
                self.action = Some(g.load())
            }
            Some(Play) if g.animated() => {
                if g.next.take().is_none() {
                    g.next = g.current().map(|f| now + u64::from(f.delay_ms.max(67)))
                }
            }
            Some(Out) => g.zoom = (g.zoom - 1).max(-5),
            Some(In) => g.zoom = (g.zoom + 1).min(10),
            Some(Fit) => {
                g.pan = (0, 0);
                g.zoom = 0
            }
            Some(Save) if !g.saving => {
                if let Some((_, Some(hash))) = &g.picture {
                    self.action = Some(Action::Photo(Photo {
                        source: g.source().into(),
                        save: Some((g.items[g.index].1.clone(), *hash)),
                    }));
                    g.saving = true;
                    g.note = web!("common.saving");
                }
            }
            _ => {}
        }
        true
    }
    pub(crate) fn paint_gallery(&self, s: &mut Surface) -> bool {
        let Some(g) = &self.images.gallery else {
            return false;
        };
        let a = self.gallery_area();
        s.clear(CANVAS);
        s.fill(Rect::new(0, 0, a.width, a.y as u32), PANEL);
        let y = a.y - 33;
        let count = format!("{} / {}", g.index + 1, g.items.len());
        draw(s, 14, y, &count, 14, LILAC);
        let x = 26 + width(&count, 14) as i32;
        view::label(
            s,
            x,
            y,
            a.width as i32 - 50,
            if g.note.is_empty() {
                &g.items[g.index].1
            } else {
                g.note
            },
            14,
            INK,
        );
        if let (Some(f), Some(rect)) = (g.current(), g.scaled(a)) {
            let picture = stellarr_ui::paint::Picture {
                id: crate::images::picture_id("gallery", (g.serial, g.frame)),
                version: g.serial,
                width: f.width,
                height: f.height,
                rgba: &f.rgba,
            };
            s.with_clip(a, |s| {
                s.kept_bitmap(rect, picture, false);
            });
        }
        for (tool, r, label) in g.controls(a) {
            let hovered = self.pointer.is_some_and(|(x, y)| r.contains(x, y));
            let selected = g.focus == Some(tool) || hovered;
            s.rounded(r, 9, if selected { BRAND } else { SOFT });
            let size = if matches!(tool, Tool::Save | Tool::Fit) {
                13
            } else {
                19
            };
            draw(
                s,
                r.x + (r.width.saturating_sub(width(&label, size)) / 2) as i32,
                r.y + centred(size, r.height),
                &label,
                size,
                if selected { ON_BRAND } else { INK },
            );
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame(phase: u32) -> Frame {
        let width = 640;
        let height = 360;
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let dx = x as i32 - 447 - (phase * 3) as i32;
                let dy = y as i32 - 144;
                let ridge = |offset: f32| {
                    (20. * (x as f32 / 64. + offset).sin() + 15. * (x as f32 / 38. - offset).cos())
                        as i32
                };
                let color = if y as i32 > 250 + ridge(0.7) {
                    [28, 32, 63]
                } else if y as i32 > 213 + ridge(2.4) {
                    [72, 61, 104]
                } else if y as i32 > 169 + ridge(3.2) {
                    [146, 92, 139]
                } else if dx * dx + dy * dy < 2401 {
                    [255, 234, 184]
                } else {
                    [
                        (79 + y * 3 / 4).min(255) as u8,
                        (58 + y / 3) as u8,
                        (168 - y / 9) as u8,
                    ]
                };
                rgba.extend(color);
                rgba.push(255);
            }
        }
        Frame {
            width,
            height,
            rgba,
            delay_ms: 100,
        }
    }
    fn viewer(w: u32, h: u32) -> ChatScene {
        let mut scene = ChatScene::new(w, h, 12);
        scene.gallery(
            vec![
                ("/assets/a".into(), "Wieczór w górach.gif".into()),
                ("/assets/b".into(), "Dolina.png".into()),
            ],
            "/assets/a",
        );
        assert!(matches!(scene.take_action(),Some(Action::Photo(photo)) if photo.save.is_none()));
        scene.photo_result(
            "/assets/a",
            PhotoResult::Loaded(
                Picture {
                    frames: vec![frame(0), frame(1)],
                    poster_only: false,
                },
                [1; 32],
            ),
        );
        scene
    }
    #[test]
    fn wallpaper_stays_fixed_while_scrolling_and_can_be_removed() {
        let mut scene = ChatScene::new(440, 360, 100);
        let mut out = Surface::new(440, 360);
        scene.set_wallpaper(Some(stellarr_client::images::Wallpaper::new(vec![frame(
            0,
        )])));
        scene.draw(&mut out);
        scene.scroll_and_draw(&mut out, -50);
        let mut reference = Surface::new(440, 360);
        scene.draw(&mut reference);
        assert!(reference.pixels() == out.pixels());
        scene.set_wallpaper(None);
        scene.draw(&mut reference);
        assert!(reference.pixels() != out.pixels());
    }
    #[test]
    fn removed_attachment_revokes_the_preview() {
        let mut scene = viewer(390, 640);
        scene.images.gallery.as_mut().unwrap().channel = true;
        scene.retain_gallery();
        assert!(!scene.gallery_open());
    }
    #[test]
    fn viewer_is_modal_paused_and_revocable() {
        let mut scene = viewer(320, 300);
        assert!(scene.next_frame().is_none());
        let area = scene.gallery_area();
        for (_, rect, _) in scene.images.gallery.as_ref().unwrap().controls(area) {
            assert_eq!(rect.intersection(Rect::new(0, 0, 320, 300)), Some(rect))
        }
        scene.event(Event::Key(Key::Enter), 50);
        assert_eq!(scene.next_frame(), Some(150));
        scene.tick(149);
        assert_eq!(scene.images.gallery.as_ref().unwrap().frame, 0);
        scene.tick(150);
        assert_eq!(scene.images.gallery.as_ref().unwrap().frame, 1);
        scene.event(Event::Blur, 151);
        assert!(scene.next_frame().is_none());
        scene.set_reduced_motion(true);
        scene.event(Event::Key(Key::Enter), 200);
        assert!(scene.next_frame().is_none());
        for event in [
            Event::Key(Key::Up),
            Event::Move(150, 160),
            Event::Down,
            Event::Move(176, 157),
            Event::Up,
        ] {
            scene.event(event, 200);
        }
        assert_ne!(scene.images.gallery.as_ref().unwrap().pan, (0, 0));
        scene.event(Event::Key(Key::Home), 201);
        assert_eq!(scene.images.gallery.as_ref().unwrap().pan, (0, 0));
        scene.event(Event::Key(Key::Right), 202);
        assert!(
            matches!(scene.take_action(),Some(Action::Photo(photo)) if photo.source=="/assets/b")
        );
        scene.photo_result(
            "/assets/a",
            PhotoResult::Loaded(
                Picture {
                    frames: vec![frame(0)],
                    poster_only: false,
                },
                [1; 32],
            ),
        );
        assert!(scene.images.gallery.as_ref().unwrap().picture.is_none());
        scene.event(Event::Key(Key::Escape), 203);
        assert!(!scene.gallery_open());
    }
    #[test]
    #[ignore = "synthetic previews and recording cost, requires STELLARR_PREVIEW_DIR"]
    fn preview_gallery() {
        use std::{io::Write, time::Instant};
        let root = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
        for (w, h) in [(1280, 720), (390, 844), (320, 300)] {
            let mut scene = viewer(w, h);
            for name in ["gallery", "wallpaper", "shade"] {
                if name == "wallpaper" {
                    scene.event(Event::Key(Key::Escape), 0);
                    scene.set_wallpaper(Some(stellarr_client::images::Wallpaper::new(vec![
                        frame(0),
                    ])));
                }
                if name == "shade" {
                    scene.open_appearance();
                    scene.wallpaper_controls_preview();
                }
                let mut s = Surface::new(w, h);
                scene.draw(&mut s);
                let mut out = std::io::BufWriter::new(
                    std::fs::File::create(root.join(format!("dev-{name}-{w}.ppm"))).unwrap(),
                );
                write!(out, "P6\n{w} {h}\n255\n").unwrap();
                for px in s.pixels().as_chunks::<4>().0 {
                    out.write_all(&px[..3]).unwrap()
                }
                if w == 1280 {
                    let mut rec = Surface::recorder(w, h);
                    let mut times = vec![];
                    if name == "gallery" {
                        scene.event(Event::Key(Key::Enter), 0);
                    }
                    for i in 1..=201 {
                        let start = Instant::now();
                        rec.reset();
                        scene.tick(i * 100);
                        scene.draw(&mut rec);
                        std::hint::black_box(rec.sprites().len());
                        times.push(start.elapsed().as_micros())
                    }
                    times.sort_unstable();
                    println!(
                        "{name}: CPU scene and texture recording median {} us, p95 {} us; {} bytes per frame",
                        times[100],
                        times[190],
                        rec.sprites().len()
                    );
                }
            }
        }
    }
}
