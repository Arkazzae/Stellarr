mod gallery;
pub(crate) mod stills;
use super::*;
use std::collections::{HashMap, VecDeque};
use stellarr_ui::paint::Picture;

#[derive(Default)]
pub(super) struct Images {
    pub(crate) emoji: stellarr_client::images::emoji::Catalog,
    pub(super) wallpaper: crate::appearance::wall::Layer,
    /// The account asks for no animations.
    pub(super) reduce: bool,
    /// The system asks for less motion.
    pub(super) calm: bool,
    pub(super) gallery: Option<gallery::Gallery>,
    pub(crate) stills: stills::Stills,
    avatars: HashMap<String, String>,
    /// By path or URL: the size, the pixels and the serial they came with.
    entries: VecDeque<(String, u32, u32, Vec<u8>, u64)>,
    serial: u64,
}

impl Images {
    /// Moving pictures show their first frame, and scrolling jumps.
    pub(super) fn still(&self) -> bool {
        self.reduce || self.calm
    }
}

/// A picture's id on the GPU: what it is, and which one of its kind.
pub(super) fn picture_id(kind: &str, key: impl std::hash::Hash) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    (kind, key).hash(&mut hash);
    hash.finish()
}

impl ChatScene {
    pub fn avatar_url(&mut self, user_id: String, url: String) {
        if url.is_empty() {
            self.images.avatars.remove(&user_id);
        } else {
            self.images.avatars.insert(user_id, url);
        }
    }

    pub fn image(&mut self, url: String, w: u32, h: u32, rgba: Vec<u8>) {
        if w == 0 || h == 0 || w > 2048 || h > 2048 || rgba.len() != (w * h * 4) as usize {
            return;
        }
        self.images.serial += 1;
        let entries = &mut self.images.entries;
        entries.retain(|(key, ..)| *key != url);
        entries.push_back((url, w, h, rgba, self.images.serial));
        let mut total: usize = entries.iter().map(|e| e.3.len()).sum();
        while entries.len() > 512 || total > 32 * 1024 * 1024 {
            total -= entries.pop_front().unwrap().3.len();
        }
    }

    /// A server's picture as the tile of the rail, 16 px round at 46 px.
    pub(super) fn draw_server_icon(&self, s: &mut Surface, path: &str, r: Rect) -> bool {
        self.draw_server_tile(s, path, r, r.width * 16 / 46)
    }
    pub(super) fn draw_server_tile(
        &self,
        s: &mut Surface,
        path: &str,
        r: Rect,
        radius: u32,
    ) -> bool {
        let Some((_, 64, 64, data, serial)) =
            self.images.entries.iter().rev().find(|e| e.0 == path)
        else {
            return false;
        };
        // The shared pixels stay whole, and the tile has round corners.
        let mut tile = [0u8; 64 * 64 * 4];
        tile.copy_from_slice(data);
        let round = ((radius * 64 + r.width / 2) / r.width.max(1)).min(32) as usize;
        let far = |at: usize| {
            let far = 2 * (round - at) - 1;
            far * far
        };
        for y in 0..round {
            for x in 0..round {
                if far(x) + far(y) > 4 * round * round {
                    for index in [
                        y * 64 + x,
                        y * 64 + 63 - x,
                        (63 - y) * 64 + x,
                        (63 - y) * 64 + 63 - x,
                    ] {
                        tile[index * 4 + 3] = 0;
                    }
                }
            }
        }
        let picture = Picture {
            id: picture_id("server icon", (path, round)),
            version: *serial,
            width: 64,
            height: 64,
            rgba: &tile,
        };
        s.kept_bitmap(r, picture, false)
    }

    pub(super) fn draw_avatar(&self, s: &mut Surface, id: &str, r: Rect) -> bool {
        self.images
            .avatars
            .get(id)
            .is_some_and(|url| self.draw_image(s, url, r, true))
    }
    /// A cached picture, as the GPU keeps it between frames.
    pub(super) fn kept_picture(&self, url: &str) -> Option<Picture<'_>> {
        let (_, w, h, data, serial) = self.images.entries.iter().rev().find(|e| e.0 == url)?;
        Some(Picture {
            id: picture_id("image", url),
            version: *serial,
            width: *w,
            height: *h,
            rgba: data,
        })
    }
    pub(super) fn draw_image(&self, s: &mut Surface, url: &str, r: Rect, round: bool) -> bool {
        self.kept_picture(url)
            .is_some_and(|picture| s.kept_bitmap(r, picture, round))
    }
}

impl ChatScene {
    pub(super) fn draw_preview_image(&self, s: &mut Surface, path: &str, r: Rect, contain: bool) {
        let Some(picture) = self.kept_picture(path) else {
            return;
        };
        let (w, h) = (picture.width, picture.height);
        let (sx, sy) = (r.width as f64 / w as f64, r.height as f64 / h as f64);
        let scale = if contain { sx.min(sy) } else { sx.max(sy) };
        let (width, height) = (
            (w as f64 * scale).round().max(1.) as u32,
            (h as f64 * scale).round().max(1.) as u32,
        );
        let dest = Rect::new(
            r.x + (r.width as i32 - width as i32) / 2,
            r.y + (r.height as i32 - height as i32) / 2,
            width,
            height,
        );
        s.with_clip(r, |s| {
            s.kept_bitmap(dest, picture, false);
        });
    }
}

pub(crate) fn paint_icon(s: &mut Surface, icon: &stellarr_client::images::emoji::Icon, r: Rect) {
    let scale = (r.width as f32 / icon.width as f32).min(r.height as f32 / icon.height as f32);
    let w = (icon.width as f32 * scale).round().max(1.) as u32;
    let h = (icon.height as f32 * scale).round().max(1.) as u32;
    let dest = Rect::new(
        r.x + (r.width as i32 - w as i32) / 2,
        r.y + (r.height as i32 - h as i32) / 2,
        w,
        h,
    );
    let picture = Picture {
        id: picture_id("emoji", icon.serial()),
        version: icon.serial(),
        width: icon.width,
        height: icon.height,
        rgba: &icon.pixels,
    };
    s.kept_bitmap(dest, picture, false);
}
pub(crate) fn draw_emoji(
    s: &mut Surface,
    icons: &stellarr_client::images::emoji::Catalog,
    code: &str,
    r: Rect,
) -> bool {
    let Some(icon) = icons.get(code.trim_matches(':')) else {
        return false;
    };
    paint_icon(s, icon, r);
    true
}
impl ChatScene {
    pub fn emoji_images(&mut self, icons: stellarr_client::images::emoji::Catalog) {
        if icons.len() == self.images.emoji.len()
            && icons.iter().all(|(key, value)| {
                self.images
                    .emoji
                    .get(key)
                    .is_some_and(|old| std::sync::Arc::ptr_eq(old, value))
            })
        {
            return;
        }
        self.images.emoji = icons;
        for room in &mut self.rooms {
            for (i, row) in room.messages.iter_mut().enumerate() {
                if row.refresh_emoji(&self.gifs, &self.images.emoji) {
                    room.timeline
                        .set_height(i, row.height(self.geometry.column(), self.appearance.style));
                }
            }
        }
        self.refresh_thread_emoji();
        self.refresh_private_emoji();
    }
}
