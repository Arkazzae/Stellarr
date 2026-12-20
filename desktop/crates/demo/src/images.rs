mod gallery;
use super::*;
use std::collections::{HashMap, VecDeque};

#[derive(Default)]
pub(super) struct Images {
    pub(super) wallpaper: Option<stellarr_client::images::Wallpaper>,
    pub(super) reduce: bool,
    pub(super) gallery: Option<gallery::Gallery>,
    avatars: HashMap<String, String>,
    entries: VecDeque<(String, u32, u32, Vec<u8>)>,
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
        let entries = &mut self.images.entries;
        entries.retain(|(key, ..)| *key != url);
        entries.push_back((url, w, h, rgba));
        let mut total: usize = entries.iter().map(|e| e.3.len()).sum();
        while entries.len() > 512 || total > 32 * 1024 * 1024 {
            total -= entries.pop_front().unwrap().3.len();
        }
    }

    pub(super) fn draw_avatar(&self, s: &mut Surface, id: &str, r: Rect) -> bool {
        self.images
            .avatars
            .get(id)
            .is_some_and(|url| self.draw_image(s, url, r, true))
    }
    pub(super) fn draw_image(&self, s: &mut Surface, url: &str, r: Rect, round: bool) -> bool {
        let Some((_, w, h, data)) = self.images.entries.iter().rev().find(|e| e.0 == url) else {
            return false;
        };
        s.bitmap(r, *w, *h, data, round)
    }
}

impl ChatScene {
    pub(super) fn draw_preview_image(&self, s: &mut Surface, path: &str, r: Rect, contain: bool) {
        let Some((_, w, h, data)) = self.images.entries.iter().rev().find(|e| e.0 == path) else {
            return;
        };
        let (sx, sy) = (r.width as f64 / *w as f64, r.height as f64 / *h as f64);
        let scale = if contain { sx.min(sy) } else { sx.max(sy) };
        let (width, height) = (
            (*w as f64 * scale).round().max(1.) as u32,
            (*h as f64 * scale).round().max(1.) as u32,
        );
        let dest = Rect::new(
            r.x + (r.width as i32 - width as i32) / 2,
            r.y + (r.height as i32 - height as i32) / 2,
            width,
            height,
        );
        s.with_clip(r, |s| {
            s.bitmap(dest, *w, *h, data, false);
        });
    }
}
