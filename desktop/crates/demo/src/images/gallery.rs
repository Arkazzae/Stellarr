use super::*;
use stellarr_client::images::{Frame, Photo, PhotoResult, Picture};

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
pub(super) struct Gallery {
    items: Vec<(String, String)>,
    index: usize,
    picture: Option<(Picture, [u8; 32])>,
    frame: usize,
    next: Option<u64>,
    zoom: i32,
    pan: (i32, i32),
    drag: Option<(i32, i32)>,
    pressed: Option<Tool>,
    focus: Option<Tool>,
    note: &'static str,
    saving: bool,
}
impl Gallery {
    fn source(&self) -> &str {
        &self.items[self.index].0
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
        if self.picture.is_some() {
            line.push((Save, "Zapisz".into(), 60))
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
        self.note = "Wczytywanie…";
        Action::Photo(Photo {
            source: self.source().into(),
            save: None,
        })
    }
}
impl ChatScene {
    pub fn gallery_open(&self) -> bool {
        self.images.gallery.is_some()
    }
    pub fn next_frame(&self) -> Option<u64> {
        self.images.gallery.as_ref()?.next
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
    pub fn photo_result(&mut self, source: &str, result: PhotoResult) {
        let Some(g) = self
            .images
            .gallery
            .as_mut()
            .filter(|g| g.source() == source)
        else {
            return;
        };
        match result {
            PhotoResult::Loaded(picture, hash)
                if !picture.frames.is_empty() && g.picture.is_none() =>
            {
                g.note = if picture.poster_only {
                    "Tylko pierwsza klatka"
                } else {
                    ""
                };
                g.picture = Some((picture, hash))
            }
            PhotoResult::Loaded(..) => return,
            PhotoResult::Saved if g.saving => g.note = "Zapisano w Downloads",
            PhotoResult::Saved => return,
            PhotoResult::Failed => {
                g.note = if g.saving {
                    "Błąd zapisu"
                } else {
                    "Obraz niedostępny"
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
            && Rect::new(left, top + 11 + 22 * i32::from(row.reply.is_some()), 40, 40)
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
            + 24 * i32::from(m.pinned_at.is_some())
            + m.poll
                .as_ref()
                .map_or(0, |p| 34 + 28 * p.answers.len() as i32);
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
                    return true;
                }
                at += 84;
            } else {
                at += 28
            }
        }
        false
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
                if let Some((_, hash)) = &g.picture {
                    self.action = Some(Action::Photo(Photo {
                        source: g.source().into(),
                        save: Some((g.items[g.index].1.clone(), *hash)),
                    }));
                    g.saving = true;
                    g.note = "Zapisywanie…";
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
        let y = a.y - 34;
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
            s.with_clip(a, |s| {
                s.bitmap(rect, f.width, f.height, &f.rgba, false);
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
                r.y + (30 - size) as i32 / 2,
                &label,
                size,
                if selected { ON_BRAND } else { INK },
            );
        }
        true
    }
}
