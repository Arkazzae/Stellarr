//! The pictures of messages, in the room, in an open thread and in the
//! panel's media and links. Those on the view and a few rows around it
//! are asked for as they come near, as the web's `loading="lazy"`, and are
//! let go the longest unseen first once they take too much.
use super::*;
use crate::{chat_ops::parts, gifs::Clip};
use std::borrow::Cow;
use stellarr_client::{
    chat_ops::Attachment,
    images::{Wants, placeholder},
    social::SEALED,
};
use stellarr_ui::motion::FAST;
use stellarr_ui::text::LineBox;

/// Rows over and under the view whose pictures are fetched ahead.
const AHEAD: usize = 8;
/// How many films run at once, each on a thread of its own and a silent video
/// with an FFmpeg: the first ones on the view. The rest show one frame.
const FILMS: usize = 12;
/// What the pictures out of view may keep.
const BUDGET: usize = 64 * 1024 * 1024;

#[derive(Default)]
pub(crate) struct Stills {
    wants: Option<Wants>,
    asked: Vec<String>,
    /// By path.
    kept: HashMap<String, Kept>,
    /// The blurred stand-ins of the pictures under way, by the same path.
    blurs: HashMap<String, Option<(u64, placeholder::Blur)>>,
    /// Counts the looks at the view, to tell what was seen last.
    turn: u64,
    /// How many films the look at the view under way has found to run.
    films: usize,
    /// When an animated picture in view changes.
    next: Option<u64>,
}
struct Kept {
    /// None when the file cannot be shown.
    clip: Option<Clip>,
    seen: u64,
    /// The look that last had it run.
    ran: u64,
}

/// The file a message shows for a picture: the uploader's smaller copy, or
/// the picture itself.
fn path(f: &Attachment) -> Cow<'_, str> {
    f.preview_url
        .as_deref()
        .map_or_else(|| format!("/assets/{}", f.id).into(), Cow::from)
}
/// A picture of a message: a file, or what a card of its links shows.
struct Shown<'a> {
    path: Cow<'a, str>,
    /// What its shape is kept by.
    id: &'a str,
    known: parts::Shape,
    /// The shape its sender measured, of a file out of an encrypted message.
    sent: Option<parts::Shape>,
    blur: Option<&'a str>,
}
fn pictures(row: &Row) -> impl Iterator<Item = Shown<'_>> {
    let files = row.files().iter().filter(|f| parts::is_picture(f));
    let files = files.map(move |f| Shown {
        path: path(f),
        id: &f.id,
        known: row.known(f),
        sent: parts::sealed(f).then(|| row.shape(f)),
        blur: f.placeholder.as_deref(),
    });
    let posters = row.private().into_iter().flat_map(|p| &p.files);
    let posters = posters.filter_map(poster);
    let thumbs = row.cards().iter().filter_map(|card| card.thumb());
    files.chain(thumbs.chain(posters).map(move |path| Shown {
        path: path.into(),
        id: path,
        known: row.found(path).unwrap_or(parts::Shape::Unknown),
        sent: None,
        blur: None,
    }))
}
/// Where the still of a conversation's video is, which shows before it
/// plays. A channel's come with their messages.
fn poster(f: &Attachment) -> Option<&str> {
    let at = f.poster_url.as_deref()?;
    let own = parts::sealed(f) && at.starts_with(SEALED);
    (own || f.poster().is_some()).then_some(at)
}

impl Stills {
    #[cfg(test)]
    pub(crate) fn keeps(&self, path: &str) -> bool {
        self.kept.contains_key(path)
    }
    pub(super) fn deadline(&self) -> Option<u64> {
        self.next
    }
    /// The file at `path` as a message shows it, and its own size.
    pub(crate) fn file(&self, path: &str) -> Option<(stellarr_ui::paint::Picture<'_>, (u32, u32))> {
        self.kept.get(path)?.clip.as_ref()?.still()
    }
    /// Whether the server did not give the file at `path`, or no picture could
    /// be read from it.
    pub(crate) fn absent(&self, path: &str) -> bool {
        self.kept.get(path).is_some_and(|kept| kept.clip.is_none())
    }
    /// The shape the file at `path` turned out to have.
    fn shape(&self, path: &str) -> Option<parts::Shape> {
        let kept = self.kept.get(path)?;
        Some(match kept.clip.as_ref().and_then(Clip::shape) {
            Some((w, h)) => parts::Shape::Known(w, h),
            None => parts::Shape::Broken,
        })
    }
    /// The file kept at `path`, which is near the view now. An animated one
    /// that `runs` goes on to that moment, unless enough films run already.
    fn look(&mut self, path: &str, runs: Option<u64>) -> Option<&Kept> {
        let kept = self.kept.get_mut(path)?;
        kept.seen = self.turn;
        if let (Some(now), Some(clip)) = (runs, &mut kept.clip) {
            // One in a thread and in the room as well is one film.
            if clip.films() && kept.ran != self.turn {
                if self.films == FILMS {
                    return Some(kept);
                }
                self.films += 1;
            }
            kept.ran = self.turn;
            clip.tick(now);
            self.next = [self.next, clip.next()].into_iter().flatten().min();
        }
        Some(kept)
    }
    fn clips(&mut self) -> impl Iterator<Item = &mut Clip> {
        self.kept.values_mut().filter_map(|kept| kept.clip.as_mut())
    }
    /// Stops them all while nobody looks at the window.
    pub(crate) fn rest(&mut self) {
        self.next = None;
        self.clips().for_each(Clip::rest)
    }
    /// Leaves each on one frame, for reduced motion, or lets them move.
    pub(super) fn set_still(&mut self, still: bool) {
        let set = if still { Clip::stand } else { Clip::go };
        self.clips().for_each(set)
    }
    #[cfg(test)]
    pub(crate) fn films_running(&self) -> usize {
        let clips = self.kept.values().filter_map(|kept| kept.clip.as_ref());
        clips.filter(|clip| clip.runs()).count()
    }
    /// Keeps what stands in for the picture at `path`, on the view and not
    /// in yet.
    fn stand_in(&mut self, path: &str, blur: Option<&str>) {
        use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
        static SHOWN: AtomicU64 = AtomicU64::new(1);
        if !self.blurs.contains_key(path) {
            let blur = blur.and_then(placeholder::decode);
            let blur = blur.map(|b| (SHOWN.fetch_add(1, Relaxed), b));
            self.blurs.insert(path.into(), blur);
        }
    }
    fn paint_stand_in(&self, s: &mut Surface, path: &str, r: Rect, radius: u32) {
        if let Some(Some((id, blur))) = self.blurs.get(path) {
            let picture = Picture {
                id: picture_id("blur", id),
                version: 0,
                width: blur.width,
                height: blur.height,
                rgba: &blur.rgba,
            };
            s.kept_cover(r, picture, radius);
        }
    }
    fn trim(&mut self) {
        let mut total: usize = self
            .kept
            .values()
            .filter_map(|k| k.clip.as_ref())
            .map(Clip::size)
            .sum();
        while total > BUDGET {
            let turn = self.turn;
            let Some(oldest) = self
                .kept
                .iter()
                .filter(|(_, k)| k.seen < turn && k.clip.is_some())
                .min_by_key(|(_, k)| k.seen)
                .map(|(path, _)| path.clone())
            else {
                return;
            };
            let gone = self.kept.remove(&oldest).and_then(|k| k.clip);
            total -= gone.map_or(0, |c| c.size());
        }
    }
}

impl ChatScene {
    pub fn picture_wants(&mut self, wants: Wants) {
        let stills = &mut self.images.stills;
        // A new connection may read what the last one could not.
        stills.kept.retain(|_, k| k.clip.is_some());
        stills.asked.clear();
        stills.wants = Some(wants);
    }
    pub fn still(&mut self, path: String, picture: Option<stellarr_client::images::Picture>) {
        let still = self.images.still();
        let picture = picture.filter(|p| !p.frames.is_empty());
        let stills = &mut self.images.stills;
        // It was on its way when its conversation closed.
        if path.starts_with(SEALED) && !stills.asked.contains(&path) {
            return;
        }
        stills.blurs.remove(&path);
        let clip = picture.map(|p| {
            let mut clip = Clip::new(Some(p));
            if still {
                clip.stand()
            }
            clip
        });
        let seen = stills.turn;
        stills.kept.insert(path, Kept { clip, seen, ran: 0 });
        stills.trim();
    }
    /// Lets go of every picture out of an encrypted message.
    pub(crate) fn forget_sealed(&mut self) {
        let stills = &mut self.images.stills;
        let stays = |path: &String| !path.starts_with(SEALED);
        stills.kept.retain(|path, _| stays(path));
        stills.blurs.retain(|path, _| stays(path));
        let asked = stills.asked.len();
        stills.asked.retain(stays);
        if stills.asked.len() < asked
            && let Some(wants) = &stills.wants
        {
            wants.set(stills.asked.clone());
        }
        self.forget_sealed_clips();
        self.forget_private_translations();
    }
    /// The still of a message's video, once it is in.
    pub(crate) fn clip_poster(&self, f: &Attachment) -> Option<stellarr_ui::paint::Picture<'_>> {
        self.message_picture(poster(f)?)
    }
    /// The picture at `path` of a message, once it is in: one asked for near
    /// the view, or a video's poster that came with its message.
    pub(crate) fn message_picture(&self, path: &str) -> Option<stellarr_ui::paint::Picture<'_>> {
        let still = self.images.stills.file(path).map(|(picture, _)| picture);
        still.or_else(|| self.kept_picture(path))
    }
    /// Asks for the pictures near the view, runs the animated ones on it
    /// and gives a picture nobody measured its room.
    pub(crate) fn tick_stills(&mut self, now: u64) {
        let covered = self.gallery_open() || self.appearance.open || self.room_in_call();
        let running = !self.gifs.hidden() && !covered;
        // The conversation's rows while the messages side is open, with no
        // thread beside them; else the channel's.
        let private = self.social.open;
        // A thread as wide as the room lies over its messages.
        let rows_run = running && (private || !self.room_covered());
        let panel = self.panel_body().height;
        let came = &self.images.entries;
        let stills = &mut self.images.stills;
        stills.turn += 1;
        stills.films = 0;
        stills.next = None;
        // Those on the view, and those only near it.
        let mut missing: Vec<String> = vec![];
        let mut ahead: Vec<String> = vec![];
        let mut miss = |path: &str, seen: bool| {
            let list = if seen { &mut missing } else { &mut ahead };
            if !list.iter().any(|had| had == path) {
                list.push(path.to_owned());
            }
        };
        let mut found: Vec<(usize, String, parts::Shape)> = vec![];
        let mut thread = vec![];
        let shown = if private {
            self.social.talk_rows()
        } else {
            let room = self.rooms.get(self.active);
            room.map(|room| (room.messages.as_slice(), &room.timeline))
        };
        if let Some((messages, timeline)) = shown {
            let view = timeline.visible();
            let near = view.start.saturating_sub(AHEAD)..(view.end + AHEAD).min(messages.len());
            let beside = (!private).then(|| self.panel.visible_thread_rows());
            // What is on the view first, then outwards from it.
            let rows = view
                .clone()
                .map(|i| (Some(i), true))
                .chain((near.start..view.start).rev().map(|i| (Some(i), false)))
                .chain((view.end..near.end).map(|i| (Some(i), false)))
                .map(|(i, seen)| (i, &messages[i.unwrap()], seen))
                .chain(beside.into_iter().flatten().map(|r| (None, r, true)));
            for (i, row, seen) in rows {
                for Shown {
                    path,
                    id,
                    known,
                    sent,
                    blur,
                } in pictures(row)
                {
                    let runs = seen && if i.is_some() { rows_run } else { running };
                    let runs = runs.then_some(now);
                    let Some(kept) = stills.look(&path, runs) else {
                        if seen {
                            stills.stand_in(&path, blur)
                        }
                        miss(&path, seen);
                        continue;
                    };
                    if kept.clip.is_none() && known != parts::Shape::Broken
                        || known == parts::Shape::Unknown
                    {
                        let shape = stills.shape(&path).unwrap_or(parts::Shape::Broken);
                        // An opened one takes the room its sender measured.
                        let sent = sent.filter(|s| matches!(s, parts::Shape::Known(..)));
                        let shape = match shape {
                            parts::Shape::Known(..) => sent.unwrap_or(shape),
                            other => other,
                        };
                        match i {
                            Some(i) => found.push((i, id.to_owned(), shape)),
                            None => thread.push((id.to_owned(), shape)),
                        }
                    }
                }
            }
        }
        if !self.social.open {
            for (path, blur, seen) in self.panel.listed_pictures(panel) {
                // The poster of a video the room has too.
                if came.iter().any(|(url, ..)| url == path) {
                    continue;
                }
                let runs = (seen && running).then_some(now);
                if stills.look(path, runs).is_none() {
                    if seen {
                        stills.stand_in(path, blur)
                    }
                    miss(path, seen);
                }
            }
        }
        ahead.retain(|path| !missing.contains(path));
        missing.append(&mut ahead);
        stills.blurs.retain(|path, _| missing.contains(path));
        // One that does not run holds no thread, and a film starts over when
        // it does.
        let turn = stills.turn;
        let idle = stills.kept.values_mut().filter(|k| k.ran < turn);
        idle.filter_map(|k| k.clip.as_mut()).for_each(Clip::rest);
        if stills.asked != missing
            && let Some(wants) = &stills.wants
        {
            wants.set(missing.clone());
            stills.asked = missing;
        }
        if private {
            self.social.measured(found);
            return;
        }
        let (column, style) = (self.geometry.column(), self.appearance.style);
        for (i, id, shape) in found {
            let room = &mut self.rooms[self.active];
            if room.messages[i].measure(&id, shape) {
                room.timeline
                    .set_height(i, room.messages[i].height(column, style));
            }
        }
        if !thread.is_empty() {
            self.measure_thread_pictures(&thread);
        }
    }
    /// The file kept at `path` over the whole of the tile `r`, or what
    /// stands in for it; false while it is not in.
    pub(crate) fn paint_kept(&self, s: &mut Surface, path: &str, r: Rect, radius: u32) -> bool {
        let stills = &self.images.stills;
        let kept = stills.kept.get(path);
        let clip = kept.and_then(|k| k.clip.as_ref());
        match clip {
            Some(clip) => clip.cover(s, r, radius),
            None => stills.paint_stand_in(s, path, r, radius),
        }
        clip.is_some()
    }
    /// A message's picture in its place `r`: the file, its blurred stand-in
    /// while that is on its way, or its name when it cannot be shown.
    /// `panel` tells a picture in the side panel from the same one in the room.
    pub(crate) fn paint_still(
        &self,
        s: &mut Surface,
        f: &Attachment,
        r: Rect,
        hot: bool,
        panel: bool,
    ) {
        if r.width < 3 || r.height < 3 {
            return;
        }
        let inner = Rect::new(r.x + 1, r.y + 1, r.width - 2, r.height - 2);
        let stills = &self.images.stills;
        let path = path(f);
        match stills.kept.get(&*path) {
            Some(Kept {
                clip: Some(clip), ..
            }) => clip.cover(s, inner, 9),
            Some(_) => s.with_clip(inner, |s| {
                let mid = inner.y + inner.height as i32 / 2;
                stellarr_ui::icons::draw(s, "image", inner.x, mid - 8, 16, DIM);
                let y = LineBox::centred(15, inner.y, inner.height);
                draw(s, inner.x + 22, y, &f.name, 15, BODY);
            }),
            None => stills.paint_stand_in(s, &path, inner, 9),
        }
        let tones = &self.appearance.tones;
        let edge = if hot {
            tones.line_strong
        } else {
            tones.line_subtle
        };
        let edge = s.ease("picture edge", (panel, &f.id), edge, FAST);
        s.border(r, 10, 1, edge);
    }
}
