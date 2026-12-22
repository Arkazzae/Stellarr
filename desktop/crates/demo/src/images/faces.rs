//! Faces and server icons, scaled smoothly to the display's pixels. Every
//! list has the files at 64 px and the mascots at 48. One drawn larger than
//! that on this display comes at 128 or 256 px, asked for when it is first
//! drawn so; the small one stands in for it on the way.
use super::*;
use std::cell::RefCell;
use stellarr_client::{images::Faces as Asks, mascot};

/// The side of the lists' files.
const SMALL: u32 = 64;

/// The side of the larger file for a face `side` pixels across.
fn larger(side: u32) -> u32 {
    if side <= 128 { 128 } else { 256 }
}

#[derive(Default)]
pub(super) struct Faces(RefCell<Held>);

#[derive(Default)]
struct Held {
    asks: Option<Asks>,
    /// The side each path was asked for at on this connection.
    asked: HashMap<String, u32>,
    /// By path, and the mascots by their names.
    large: HashMap<String, Large>,
    /// Counts the frames that drew one, to tell what was seen last.
    turn: u64,
    drawn: bool,
}
struct Large {
    side: u32,
    rgba: Vec<u8>,
    version: u64,
    seen: u64,
}

impl Held {
    fn ask(&mut self, path: &str, side: u32) {
        let held = self.large.get(path).map_or(0, |l| l.side);
        let asked = self.asked.get(path).copied().unwrap_or(0);
        if side > held.max(asked)
            && let Some(asks) = &self.asks
        {
            asks.ask(path, side);
            self.asked.insert(path.into(), side);
        }
    }
    fn keep(&mut self, name: String, side: u32, rgba: Vec<u8>, version: u64) {
        let seen = self.turn;
        self.large.insert(
            name,
            Large {
                side,
                rgba,
                version,
                seen,
            },
        );
    }
    fn draw(&mut self, s: &mut Surface, name: &str, r: Rect, radius: u32) -> bool {
        let Some(large) = self.large.get_mut(name) else {
            return false;
        };
        large.seen = self.turn;
        self.drawn = true;
        let picture = Picture {
            id: picture_id("face", name),
            version: large.version,
            width: large.side,
            height: large.side,
            rgba: &large.rgba,
        };
        s.fitted(r, picture, Rect::new(0, 0, large.side, large.side), radius)
    }
}

impl Faces {
    /// Between two frames: lets go of the larger files unseen the longest
    /// until the rest take no more than `room` bytes. Those the last frame
    /// with faces drew stay, however little room there is, so none is
    /// fetched over and over while it is in view.
    pub(super) fn turn(&mut self, room: usize) {
        let held = self.0.get_mut();
        let last = held.turn.saturating_sub(u64::from(!held.drawn));
        let mut total: usize = held.large.values().map(|l| l.rgba.len()).sum();
        while total > room {
            let oldest = held
                .large
                .iter()
                .filter(|(_, l)| l.seen < last)
                .min_by_key(|(_, l)| l.seen);
            let Some(name) = oldest.map(|(name, _)| name.clone()) else {
                break;
            };
            total -= held.large.remove(&name).map_or(0, |l| l.rgba.len());
            held.asked.remove(&name);
        }
        held.turn += u64::from(std::mem::take(&mut held.drawn));
    }
}

impl ChatScene {
    /// Where faces drawn larger than the lists' are asked for.
    pub fn face_asks(&mut self, asks: Asks) {
        let held = self.images.faces.0.get_mut();
        // A new connection may read what the last one could not.
        held.asked.clear();
        held.asks = Some(asks);
    }
    /// A face that was asked for, as RGBA.
    pub fn face_came(&mut self, path: String, side: u32, rgba: Vec<u8>) {
        if side == 0 || side > 256 || rgba.len() != 4 * (side * side) as usize {
            return;
        }
        self.images.serial += 1;
        let held = self.images.faces.0.get_mut();
        if held.large.get(&path).is_none_or(|l| l.side <= side) {
            held.keep(path, side, rgba, self.images.serial);
        }
    }

    /// The picture of `id`, or the mascot their id picks, cut round over the
    /// square `r`. Their colour lies under it already.
    pub(crate) fn paint_face(&self, s: &mut Surface, id: &str, r: Rect) {
        let path = self.images.avatars.get(id);
        if !path.is_some_and(|path| self.paint_square(s, path, r, r.width / 2)) {
            self.paint_mascot(s, stellarr_ui::icons::avatar_index(id), r)
        }
    }
    pub(crate) fn paint_mascot(&self, s: &mut Surface, index: usize, r: Rect) {
        use stellarr_ui::icons;
        if s.device(r).width > icons::AVATAR {
            let name = mascot::face_name(index);
            let mut held = self.images.faces.0.borrow_mut();
            if !held.large.contains_key(name)
                && let Some(rgba) = mascot::face(index)
            {
                held.keep(name.into(), mascot::FACE, rgba, 0);
            }
            if held.draw(s, name, r, r.width / 2) {
                return;
            }
        }
        icons::avatar(s, index, r.x, r.y, r.width)
    }
    /// A server's icon, with the corners of the rail's tile: 16 px at 46.
    pub(crate) fn draw_server_icon(&self, s: &mut Surface, path: &str, r: Rect) -> bool {
        self.paint_square(s, path, r, (r.width * 16 + 23) / 46)
    }
    /// The file at `path` over the square `r`, with its corners rounded by
    /// `radius`. False until it is here.
    pub(crate) fn paint_square(&self, s: &mut Surface, path: &str, r: Rect, radius: u32) -> bool {
        let small = self.kept_picture(path);
        let side = s.device(r).width;
        if side > small.map_or(SMALL, |p| p.width.min(p.height).max(SMALL)) {
            let mut held = self.images.faces.0.borrow_mut();
            held.ask(path, larger(side));
            if held.draw(s, path, r, radius) {
                return true;
            }
        }
        let Some(p) = small else {
            return false;
        };
        let side = p.width.min(p.height);
        let (x, y) = ((p.width - side) / 2, (p.height - side) / 2);
        s.fitted(r, p, Rect::new(x as i32, y as i32, side, side), radius)
    }
}

#[cfg(test)]
mod tests;
