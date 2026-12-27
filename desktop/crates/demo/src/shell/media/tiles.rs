//! The call's tiles as the web stage lays them out: an even grid that scrolls
//! once tiles reach their 150 px floor, or one tile with the stage and the
//! others in a strip under it. Controls over a picture fade once the pointer
//! rests, and stay while one of them has the keyboard. An activity you are
//! inside takes the stage with the people in one row under it; only a live
//! screen takes the stage from it. The keyboard and screen readers are in
//! `access`.
use super::bar::button;
use super::stage::{Button, fit, fit_face};
use super::*;
use crate::controls::{Place, Range, State};
use crate::view::label_face;
use stellarr_client::voice::{Controller, Member, Tile as Seat};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{BASE, Calm, Curve, FAST, Keyframes, Pose, STANDARD, Timing};
use stellarr_ui::paint::Fit;
use stellarr_ui::text::{Face, LineBox, centred};

/// The largest rectangle of a `w` × `h` picture's shape inside `r`,
/// centred in it.
pub(super) fn contained(r: Rect, w: u32, h: u32) -> Rect {
    let (w, h) = (u64::from(w.max(1)), u64::from(h.max(1)));
    let (rw, rh) = (u64::from(r.width), u64::from(r.height));
    let (cw, ch) = if w * rh > h * rw {
        (rw, (h * rw / w).max(1))
    } else {
        ((w * rh / h).max(1), rh)
    };
    let (cw, ch) = (cw.min(rw) as u32, ch.min(rh) as u32);
    Rect::new(
        r.x + ((r.width - cw) / 2) as i32,
        r.y + ((r.height - ch) / 2) as i32,
        cw,
        ch,
    )
}

const GAP: f32 = 12.;
const STRIP_GAP: f32 = 10.;
const STRIP_H: f32 = 90.;
/// The row of people under an activity: 8 above, 88 for the tiles, 4 below.
const ROW_H: f32 = 100.;
const ROW_TILE: f32 = 150.;
/// Narrower than this, grid tiles are square and a focus stacks its strip.
const NARROW: u32 = 600;
/// `.t-mic` and the gap after it, before a name on its veil.
const MARK: i32 = 18;
/// Wider than this, a control over a picture says its name.
const WORDS: u32 = 560;
pub(crate) const IDLE_MS: u64 = 2500;
/// `.tile`'s edge as its owner starts and stops speaking.
const EDGE: Timing = Timing::new(160, STANDARD);
/// `.watch-btn` and `.st-action` going down onto their edge and back.
const PRESS: Timing = Timing::new(100, STANDARD).calm(Calm::None);
/// `stSpin`: the ring that waits for a picture, one turn after another.
const SPIN: Keyframes<f32> = Keyframes::new(900, Curve::Linear, 0., &[(0., 0.), (1., 360.)])
    .forever()
    .calm(Calm::Slower(2400));
/// `WATCH_FRESH_MS`: for this long after watching starts, a held-back
/// picture is the first on its way rather than a link without room.
const WATCH_FRESH_MS: u64 = 10_000;
/// `--veil`, `--veil-strong`, `--on-veil` and `--on-veil-muted`.
pub(crate) const VEIL: Color = Color::rgba(10, 10, 10, 191);
pub(crate) const VEIL_HOT: Color = Color::rgba(6, 6, 6, 235);
const ON_VEIL: Color = rgb(242, 242, 242);
const ON_VEIL_DIM: Color = rgb(196, 196, 196);
/// `.st-chip` and `.tile .t-name` on their veils, and `.st-action`.
fn chip_face() -> Face {
    Face::new(12, 550)
}
fn action_face() -> Face {
    Face::new(12, 600)
}
/// `.live-badge`: 10 px at 650, spaced 0.02 em.
fn live_face() -> Face {
    Face::new(10, 650).tracking(20)
}
/// `--on-live`, the same on every theme.
const ON_LIVE: Color = rgb(0, 28, 11);
/// The volume over a watched screen: its mark, a 96 px track, the level.
const VOLUME_W: u32 = 10 + 15 + 7 + 96 + 7 + 36 + 10;

/// The activity you are inside, as the stage places it. The activities view
/// sets it, and draws itself into the part of the stage it is given.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct StageActivity {
    /// Its session: a new one takes the stage, whatever had it before.
    pub key: String,
    pub install: String,
    pub name: String,
}

#[derive(Default)]
pub(crate) struct StageView {
    pub scroll: i32,
    pub screen_full: bool,
    pub wake: u64,
    pub idle: bool,
    pub now: u64,
    /// When this side saw the call connect, for the clock.
    pub since: Option<u64>,
    pub activity: Option<StageActivity>,
    /// The call cinema was turned on in; see `ChatScene::cinema`.
    pub cinema: Option<String>,
    session: Option<String>,
    /// The whole second the call's clock last showed.
    second: Option<u64>,
    /// The tile under the keyboard and where it was, to follow it when
    /// tiles come or go before it.
    pub(super) keyed: Option<(usize, Seat)>,
    /// The activity's pointer and keyboard, and the window's scale.
    pub slot: super::activity_slot::SlotState,
    /// The pointer drags the watched screen's volume.
    pub(super) sliding: bool,
    /// The window's layout was made with the stage on screen.
    pub laid_out: bool,
    /// The watched screen and, while it is fresh, when it stops being so.
    watched: Option<(stellarr_client::voice::Track, Option<u64>)>,
}

/// `tileGrid.ts`: the column count that gives the largest tile of `ratio`.
/// A tie to half a pixel goes to fewer columns.
pub(super) fn best_grid(count: usize, w: f32, h: f32, gap: f32, ratio: f32) -> (usize, usize) {
    if count < 1 {
        return (1, 1);
    }
    if w <= 0. || h <= 0. {
        return (1, count);
    }
    let (mut best, mut widest) = ((1, count), f32::NEG_INFINITY);
    for cols in 1..=count {
        let rows = count.div_ceil(cols);
        let tile = ((w - (cols - 1) as f32 * gap) / cols as f32)
            .min((h - (rows - 1) as f32 * gap) / rows as f32 * ratio);
        if tile > widest + 0.5 {
            (best, widest) = ((cols, rows), tile);
        }
    }
    best
}

/// Equal tiles in wrapped, centred lines from `top`. Returns the bottom.
fn lines(
    out: &mut Vec<(usize, [f32; 4])>,
    items: &[usize],
    width: f32,
    top: f32,
    (w, h): (f32, f32),
    gap: f32,
) -> f32 {
    if items.is_empty() {
        return top;
    }
    let per = (((width + gap) / (w + gap)).floor() as usize).max(1);
    for (k, &i) in items.iter().enumerate() {
        let line = k / per;
        let len = per.min(items.len() - line * per) as f32;
        let x = (width - (len * w + (len - 1.) * gap)) / 2. + (k % per) as f32 * (w + gap);
        out.push((i, [x.max(0.), top + line as f32 * (h + GAP), w, h]));
    }
    let n = items.len().div_ceil(per) as f32;
    top + n * h + (n - 1.) * GAP
}

/// The stage's tiles before they are scrolled and rounded to pixels.
struct Flow {
    tiles: Vec<(usize, [f32; 4])>,
    activity: Option<[f32; 4]>,
    /// How far they go, down or, in the one row under an activity, across.
    extent: f32,
    across: bool,
}

/// How far under the top of its rectangle a tile starts, and how tall it is:
/// the browser rounds what stands on a tile from these.
#[derive(Clone, Copy)]
pub(super) struct Stands {
    from: f32,
    tall: f32,
}
impl From<Rect> for Stands {
    fn from(r: Rect) -> Self {
        Self {
            from: 0.,
            tall: r.height as f32,
        }
    }
}
/// The face in the middle of a person's tile, which scales with it, and
/// their name under it where the tile has room.
struct Faced {
    /// From the top of the tile's rectangle, as `name` is.
    top: f32,
    side: f32,
    name: Option<f32>,
}
impl Stands {
    /// `note` is told how many lines fit under the name, and says how many
    /// stand there, if there is a note at all.
    fn face(self, bare: bool, note: impl FnOnce(usize) -> Option<usize>) -> Faced {
        let inner = if bare { self.tall } else { self.tall - 2. };
        let side = (inner * 0.34).clamp(36., 104.);
        let gap = (inner * 0.05).clamp(6., 14.);
        let block = side + gap + 18.;
        if block > self.tall {
            return Faced {
                top: self.from + (self.tall - side) / 2.,
                side,
                name: None,
            };
        }
        // A long note moves the face up, as the web's rows give way.
        let spare = self.tall - block - 2.;
        let mut top = (self.tall - block) / 2.;
        if let Some(lines) = note((spare / NOTE_ROW as f32).max(0.) as usize) {
            top = top.min(spare - (lines as i32 * NOTE_ROW) as f32);
        }
        Faced {
            top: self.from + top,
            side,
            name: Some(self.from + top + side + gap),
        }
    }
}

pub(super) struct StageLayout {
    pub area: Rect,
    /// The part of the room the tiles show and scroll in, the stage's
    /// padding included.
    pub port: Rect,
    /// Index in `tiles()` and rectangle, the focused tile first. The
    /// activity, while it waits in the strip, has the index `tiles().len()`.
    pub tiles: Vec<(usize, Rect)>,
    /// Each of them before it was rounded to pixels.
    pub stands: Vec<Stands>,
    pub focused: Option<usize>,
    pub focus: Option<Rect>,
    /// The activity's own part, while it has the stage.
    pub activity: Option<Rect>,
    pub max_scroll: i32,
    /// They scroll sideways, as the strip does.
    pub across: bool,
    /// First and count of the others on screen, as the controller counts them.
    pub shown: (usize, usize),
    /// A direct call with nobody's picture in the middle: the other person's face.
    pub who: Option<Rect>,
    pub direct: bool,
    /// The tiles as `Controller::tiles` lists them, read once per layout.
    pub seats: Vec<Seat>,
}

/// How a person's tile is drawn: on the stage, small in its strip, small in
/// a direct call's corner, or as the picture in its middle.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Look {
    Stage,
    Strip,
    Corner,
    Frame,
}

/// How a screen's tile is drawn: with the stage or small in the strip,
/// whether its controls show, and what the pointer does to it.
#[derive(Clone, Copy)]
struct Shown {
    focus: bool,
    small: bool,
    awake: bool,
    hot: bool,
    down: bool,
}

/// What lies over a picture, `.st-chrome` and `.stage-chrome`: it comes and
/// goes by itself, as one.
fn chrome(
    s: &mut Surface,
    id: impl std::hash::Hash,
    shown: bool,
    fade: Timing,
    area: Rect,
    draw: impl FnOnce(&mut Surface),
) {
    let level = s.ease("call chrome", id, if shown { 1f32 } else { 0. }, fade);
    if level > 0. {
        s.group(Pose::faded(level), area, draw)
    }
}

/// The solid edge `edge` px under a button's face, and where its face is:
/// down on that edge while it is held.
pub(super) fn standing(
    s: &mut Surface,
    id: impl std::hash::Hash,
    held: bool,
    (r, edge, radius): (Rect, u32, u32),
    color: Color,
) -> Rect {
    let to = if held { edge as f32 } else { 0. };
    let down = s.ease("call press", id, to, PRESS).round() as i32;
    if down < edge as i32 {
        let under = Rect::new(r.x, r.y + edge as i32, r.width, r.height);
        s.rounded(under, radius, color);
    }
    Rect::new(r.x, r.y + down, r.width, r.height)
}

/// `.st-ring`: a ring of 24 px in a line of 2.5, its top quarter lit, that
/// turns for as long as it is drawn.
fn waiting_ring(s: &mut Surface, id: &str, (x, y): (i32, i32)) {
    let turn = s.play("call waiting ring", id, &SPIN);
    // Drawn at twice the size for the half pixel, and an eighth of a turn on,
    // where the lit quarter is a corner of the box.
    let ring = Rect::new(x - 24, y - 24, 48, 48);
    let pose = Pose::REST.turned(turn - 45.).scaled(0.5);
    s.group(pose, ring, |s| {
        s.border(ring, 24, 5, LINE);
        s.with_clip(Rect::new(x, y - 24, 24, 24), |s| {
            s.border(ring, 24, 5, LILAC)
        });
    });
}

/// How tall a chip over a picture is, and an icon alone how wide: 44 px
/// where a finger is the main pointer.
pub(super) const fn over_picture(coarse: bool) -> u32 {
    if coarse { 44 } else { 32 }
}

/// A tile inside its edge of 1 px, which the web measures what lies on it
/// from. A `bare` one fills the stage and has none.
pub(super) fn within(r: Rect, bare: bool) -> Rect {
    if bare {
        return r;
    }
    let (w, h) = (r.width.saturating_sub(2), r.height.saturating_sub(2));
    Rect::new(r.x + 1, r.y + 1, w, h)
}

/// The 32 px in the middle of a chip, where what is on it stands.
fn middle_row(b: Rect) -> Rect {
    Rect::new(b.x, b.y + (b.height as i32 - 32) / 2, b.width, 32)
}

/// Where the volume's knob runs inside its chip.
fn volume_track(b: Rect) -> Rect {
    Rect::new(b.x + 32, b.y + (b.height as i32 - 20) / 2, 96, 20)
}

/// The level a press at `x` on the volume's chip asks for, in steps of 5.
fn slide_level(b: Rect, x: i32) -> i32 {
    let levels = Range {
        min: 0,
        max: 200,
        step: 5,
    };
    levels.plain_at(volume_track(b), x)
}

/// Where a watched screen that came without sound says so, in its volume's
/// place over the picture inside `r`, and whether the words fit beside the
/// icon.
pub(super) fn silent_chip(r: Rect, high: u32) -> (Rect, bool) {
    let words = r.width > WORDS;
    let w = if words {
        chip(web!("share.noAudio"))
    } else {
        8 + 15 + 8
    };
    (
        Rect::new(r.x + 12, r.y + r.height as i32 - 12 - high as i32, w, high),
        words,
    )
}

/// Where your own share's note sits while its preview is hidden: above the
/// picture's row of chips while it has the stage.
pub(super) fn note_area(r: Rect, focus: bool, high: u32) -> Rect {
    if focus {
        Rect::new(r.x, r.y, r.width, r.height.saturating_sub(12 + high))
    } else {
        r
    }
}

/// "Pokaż podgląd" at the foot of that note, the icon, the words and the
/// button centred together in `r` as the web's column; under the icon
/// alone when small. None when it does not fit.
pub(super) fn show_preview_button(r: Rect, small: bool) -> Option<Rect> {
    let w = action_face().width(web!("share.showPreview")) + 24;
    let column: i32 = if small {
        16 + 10 + 30
    } else {
        20 + 10 + 16 + 10 + 30
    };
    let top = r.y + (r.height as i32 - column) / 2;
    let b = Rect::new(
        r.x + (r.width as i32 - w as i32) / 2,
        top + column - 30,
        w,
        30,
    );
    let fits = w + 16 <= r.width && top >= r.y + 6 && b.y + 36 <= r.y + r.height as i32;
    fits.then_some(b)
}

/// A row of a note.
pub(super) const NOTE_ROW: i32 = 18;

/// A note in lines no wider than `space`, at most `rows` of them: what is
/// left over ends the last one.
pub(super) fn note_lines(text: &str, space: u32, rows: usize) -> Vec<String> {
    let face = Face::regular(12);
    let mut lines: Vec<String> = face.wrap(text, space).map(str::to_owned).collect();
    if lines.len() > rows {
        lines.truncate(rows);
        if let Some(last) = lines.last_mut() {
            *last = fit(&format!("{}…", last.trim_end()), 12, space);
        }
    }
    lines
}

/// Draws a note's lines, each centred on `x`.
pub(super) fn paint_note(s: &mut Surface, x: i32, y: i32, lines: &[String], color: Color) {
    for (i, line) in lines.iter().enumerate() {
        let w = width(line, 12) as i32;
        let left = x - w / 2;
        let y = y + 2 + i as i32 * NOTE_ROW;
        label(s, left, y, left + w + 1, line, 12, color);
    }
}

/// The rows of a note that fit in the tile `r` from `y` down.
fn note_rows(r: Rect, y: i32) -> usize {
    ((r.y + r.height as i32 - y) / NOTE_ROW).max(0) as usize
}

/// The controls the tiles draw over themselves, rather than the bar or
/// the header.
pub(super) fn on_tiles(c: Control) -> bool {
    matches!(
        c,
        Tile(_)
            | TileMore(_)
            | Slot
            | Grid
            | Unwatch
            | ShareVolume
            | SharePreview
            | ShareStop
            | Pip
            | ScreenFull
            | Strip
    )
}

/// Where a person's tile has its "more" button: in the top corner, a target
/// of 36 px, 44 for a finger.
fn tile_more(r: Rect, direct: bool, coarse: bool) -> Rect {
    let side = if coarse { 44 } else { 36 };
    let inset = if direct { 8 } else { 6 };
    let x = r.x + r.width as i32 - inset - side as i32;
    Rect::new(x, r.y + inset, side, side)
}

/// The emoji of a sound somebody plays, after their name.
const SOUND: Face = Face::new(14, 500);

fn chip(text: &str) -> u32 {
    10 + 15 + 7 + chip_face().width(text) + 10
}

/// `.st-viewers`: an eye, at most three faces of 20 px lapping by 6, and how
/// many watch.
fn viewers_width(people: usize) -> u32 {
    let faces = 6 + 14 * people.min(3) as u32;
    10 + 14 + 7 + faces + 7 + chip_face().width(&people.to_string()) + 10
}

/// Who watches a screen on the stage, and where the stage says it.
pub(super) struct Viewers<'a> {
    pub chip: Rect,
    pub people: Vec<&'a Member>,
    /// With the stage, or as a tile among others.
    focus: bool,
    tile: Rect,
}

/// Who the hidden strip's handle shows: who speaks, else who is there.
fn faces(v: &Controller) -> Vec<&Member> {
    let people = v.participants();
    let speakers: Vec<_> = people.iter().filter(|m| v.speaking(&m.user_id)).collect();
    if speakers.is_empty() {
        people.iter().take(4).collect()
    } else {
        speakers.into_iter().take(4).collect()
    }
}

impl ChatScene {
    /// The tile with the stage. Inside an activity only a live screen has it.
    pub(super) fn stage_focus<'a>(&self, v: &'a Controller) -> Option<&'a Seat> {
        v.focused()
            .filter(|t| self.shell.stage.activity.is_none() || t.screen && !v.ended(t))
    }

    /// The tile in the middle: the focus, or in a direct call its middle.
    pub(super) fn focus_index(&self, v: &Controller, tiles: &[Seat]) -> Option<usize> {
        if v.direct().is_some() {
            return self.dm_middle(v, tiles);
        }
        self.stage_focus(v)
            .and_then(|f| tiles.iter().position(|t| t == f))
    }

    pub(crate) fn screen_full(&self) -> bool {
        self.shell.stage.screen_full
            && self.stage_shown()
            && self.voice.as_ref().is_some_and(|v| {
                let tiles = v.tiles();
                self.focus_index(v, &tiles).is_some_and(|i| tiles[i].screen)
            })
    }

    pub(super) fn stage_layout(&self, v: &Controller, area: Rect) -> StageLayout {
        let tiles = v.tiles();
        let act = self.shell.stage.activity.as_ref();
        let focused = self.focus_index(v, &tiles);
        if v.direct().is_some() && !self.screen_full() {
            return self.dm_layout(v, area, tiles, focused);
        }
        let mut others: Vec<usize> = (0..tiles.len()).filter(|&i| Some(i) != focused).collect();
        if act.is_some() && focused.is_some() {
            others.insert(0, tiles.len());
        }
        let port = self.stage_port(v);
        // What shows of the tiles: their own part and the padding under it.
        let shows = (port.y + port.height as i32 - area.y) as f32;
        let mut width = area.width;
        let mut flow = self.stage_flow(v, focused, &others, (width, area.height));
        // The scrollbar takes its 8 px from the tiles. In cinema the web's
        // stage has none.
        if !flow.across && flow.extent > shows && !self.edge_to_edge(v) {
            width = width.saturating_sub(BAR);
            flow = self.stage_flow(v, focused, &others, (width, area.height));
        }
        let Flow {
            tiles: out,
            activity,
            extent,
            across,
        } = flow;
        let span = if across { area.width as f32 } else { shows };
        let max_scroll = (extent - span).round().max(0.) as i32;
        let scroll = self.shell.stage.scroll.clamp(0, max_scroll);
        let (dx, dy) = if across { (scroll, 0) } else { (0, scroll) };
        let place = |[x, y, tw, th]: [f32; 4]| {
            let (x0, y0) = (x.round(), y.round());
            Rect::new(
                area.x - dx + x0 as i32,
                area.y - dy + y0 as i32,
                ((x + tw).round() - x0).max(0.) as u32,
                ((y + th).round() - y0).max(0.) as u32,
            )
        };
        let stands = |&(_, [_, y, _, tall]): &(usize, [f32; 4])| Stands {
            from: y - y.round(),
            tall,
        };
        let stands = out.iter().map(stands).collect();
        let rects: Vec<_> = out.into_iter().map(|(i, r)| (i, place(r))).collect();
        let seen: Vec<_> = rects
            .iter()
            .filter(|(i, r)| {
                Some(*i) != focused && *i < tiles.len() && r.intersection(port).is_some()
            })
            .map(|(i, _)| i - usize::from(focused.is_some_and(|f| f < *i)))
            .collect();
        let shown = match (seen.first(), seen.last()) {
            (Some(a), Some(b)) => (*a, b - a + 1),
            _ => (0, 0),
        };
        StageLayout {
            area,
            port,
            focus: focused.and(rects.first().map(|t| t.1)),
            focused,
            tiles: rects,
            stands,
            activity: activity.map(place),
            max_scroll,
            across,
            shown,
            who: None,
            direct: v.direct().is_some(),
            seats: tiles,
        }
    }

    /// The tiles in a part of the stage `wide` by `high`, from its corner.
    fn stage_flow(
        &self,
        v: &Controller,
        focused: Option<usize>,
        others: &[usize],
        (wide, high): (u32, u32),
    ) -> Flow {
        let (w, h) = (wide as f32, high as f32);
        let act = self.shell.stage.activity.as_ref();
        let mut out = vec![];
        let mut activity = None;
        let mut across = false;
        let extent = match (focused, act) {
            (Some(f), _) if self.screen_full() => {
                out.push((f, [0., 0., w, h]));
                h
            }
            (None, Some(_)) if self.cinema() => {
                activity = Some([0., 0., w, h]);
                h
            }
            (None, Some(_)) => {
                // One row under the activity that scrolls sideways.
                activity = Some([0., 0., w, (h - ROW_H).max(0.)]);
                let step = ROW_TILE + GAP;
                let total = others.len() as f32 * step - GAP;
                let left = ((w - total) / 2.).max(0.);
                for (k, &i) in others.iter().enumerate() {
                    let x = left + k as f32 * step;
                    out.push((i, [x, h - ROW_H + 8., ROW_TILE, ROW_TILE * 9. / 16.]));
                }
                across = true;
                total.max(w)
            }
            (None, None) => {
                let ratio = if wide < NARROW { 1. } else { 16. / 9. };
                let (cols, rows) = best_grid(others.len(), w, h, GAP, ratio);
                let tile = ((w - (cols - 1) as f32 * GAP) / cols as f32)
                    .min((h - (rows - 1) as f32 * GAP) / rows as f32 * ratio)
                    .max(150.);
                let end = lines(&mut out, others, w, 0., (tile, tile / ratio), GAP);
                // `align-content: safe center`: centred only while it fits.
                if end < h {
                    for t in &mut out {
                        t.1[1] += (h - end) / 2.
                    }
                }
                end.max(h)
            }
            (Some(f), _) => {
                let hidden = v.strip_hidden() || self.cinema();
                if wide < NARROW {
                    let top = w * 9. / 16.;
                    out.push((f, [0., 0., w, top]));
                    let tile = (w - STRIP_GAP) / 2.;
                    let size = (tile, tile * 3. / 4.);
                    lines(&mut out, others, w, top + GAP, size, STRIP_GAP).max(h)
                } else if hidden || others.is_empty() {
                    out.push((f, [0., 0., w, h]));
                    h
                } else {
                    out.push((f, [0., 0., w, (h - STRIP_H - GAP).max(0.)]));
                    let k = others.len() as f32;
                    let tile = ((w - (k - 1.) * STRIP_GAP) / k).clamp(112., 160.);
                    let size = (tile, tile * 9. / 16.);
                    lines(&mut out, others, w, h - STRIP_H, size, STRIP_GAP).max(h)
                }
            }
        };
        Flow {
            tiles: out,
            activity,
            extent,
            across,
        }
    }

    /// Chrome over a tile comes before the tile, so a press finds it first.
    /// The focused tile and a share that ended take no click of their own,
    /// and inside an activity only a screen does.
    pub(super) fn stage_controls(&self, v: &Controller, layout: &StageLayout) -> Vec<Button> {
        let tiles = &layout.seats;
        let (area, port) = (layout.area, layout.port);
        let full = self.screen_full();
        let high = over_picture(self.shell.coarse);
        let act = self.shell.stage.activity.as_ref();
        let me = &self.shell.me_id;
        let watched = |t: &Seat| v.watching().is_some_and(|w| t.screen && w.user == t.user);
        let mut out: Vec<Button> = vec![];
        // The activity's slot is a stop of its own; see `activity_slot`.
        if let Some(r) = layout.activity {
            out.push((Slot, r, ""));
        }
        if let Some(r) = layout.who
            && self.tile_has_more(v, layout, None)
        {
            let face = self.who_face(v, r, area.width);
            out.push((TileMore(None), face.more, ""));
        }
        let middle = layout.focused.and_then(|i| tiles.get(i));
        if let (Some(f), Some(t)) = (layout.focus, middle) {
            let ended = v.ended(t);
            // A screen's own controls stand inside its edge, the stage's do
            // not: the way back to the grid from a person, and the handle.
            let over = within(f, !t.screen || self.edgeless(v));
            let end = |r: Rect| (r.x + r.width as i32 - 12, r.y + r.height as i32 - 12);
            let mut row = vec![];
            if !ended && act.is_none() && !layout.direct {
                row.push((Grid, web!("stage.grid")));
            }
            if !ended && &t.user != me && watched(t) {
                row.push((Unwatch, web!("share.stopWatching")));
            }
            // Your own share: its preview and the way to stop it.
            let own = !ended && t.screen && &t.user == me;
            if own && !v.share_preview_hidden() {
                row.push((SharePreview, web!("share.hidePreview")));
            }
            if own {
                row.push((ShareStop, web!("voiceBar.stopSharing")));
            }
            let strip = tiles.len() - 1 + usize::from(act.is_some());
            let room = !full && !self.cinema() && !layout.direct && area.width >= NARROW;
            let handle = (room && strip > 0).then(|| {
                if v.strip_hidden() {
                    web!("stage.showPeople")
                } else {
                    web!("stage.hidePeople")
                }
            });
            // The sharer's volume, while their screen plays with sound.
            let volume = !ended && &t.user != me && watched(t) && v.sounding(t);
            let faces = if v.strip_hidden() {
                faces(v).len() as u32
            } else {
                0
            };
            // Each word chip is measured once.
            let measured: Vec<(&str, u32)> = row
                .iter()
                .map(|r| r.1)
                .chain(handle)
                .map(|t| (t, chip(t)))
                .collect();
            let chip = |t: &str| measured.iter().find(|m| m.0 == t).map_or(0, |m| m.1);
            let handle_w = |t: &str| chip(t) + if faces > 0 { 2 + faces * 14 + 6 } else { 0 };
            // Words while they fit beside the handle, icons when they do not.
            let chrome = |compact: bool| {
                let size = |t: &str| if compact { 32 } else { chip(t) };
                let mut out: Vec<Button> = vec![];
                let (mut right, bottom) = end(over);
                for &(c, title) in row.iter().rev() {
                    right -= size(title) as i32;
                    let b = Rect::new(right, bottom - high as i32, size(title), high);
                    out.push((c, b, title));
                    right -= 6;
                }
                if volume {
                    // Short of room its chip gives up the padding at its
                    // end, and in the narrowest window the level reaches up
                    // to 4 px into the gap after it.
                    let left = over.x + 12;
                    let space = (right + 6 - 8 - left).max(0) as u32;
                    let w = space.clamp(VOLUME_W - 14, VOLUME_W);
                    let b = Rect::new(left, bottom - high as i32, w, high);
                    out.push((ShareVolume, b, web!("voice.volume")));
                }
                if let Some(title) = handle {
                    let (w, high) = (handle_w(title), if high == 44 { 44 } else { 30 });
                    let x = f.x + (f.width as i32 - w as i32) / 2;
                    let b = Rect::new(x, end(f).1 - high as i32, w, high);
                    out.push((Strip, b, title));
                }
                out
            };
            let apart = |list: &[Button]| {
                list.iter().enumerate().all(|(i, (_, a, _))| {
                    list[..i].iter().all(|(_, b, _)| {
                        let wider = Rect::new(b.x - 6, b.y, b.width + 12, b.height);
                        wider.intersection(*a).is_none()
                    })
                })
            };
            let words = chrome(false);
            // The stage's own way back to the grid keeps its word.
            let mut chosen = if (!t.screen || over.width > WORDS) && apart(&words) {
                words
            } else {
                chrome(true)
            };
            // Too narrow even for icons: the volume gives way, and the
            // person's menu still sets it.
            if !apart(&chosen) {
                chosen.retain(|b| b.0 != ShareVolume);
            }
            out.extend(chosen);
            if t.screen && !ended && v.frame(t).is_some() {
                let b = Rect::new(end(over).0 - high as i32, over.y + 12, high, high);
                let title = if full {
                    web!("voiceBar.fullscreenExit")
                } else {
                    web!("voiceBar.fullscreen")
                };
                // Picture in picture sits left of full screen, as on the web.
                let pip = Rect::new(b.x - 6 - high as i32, b.y, high, high);
                out.push((Pip, pip, web!("share.pictureInPicture")));
                out.push((ScreenFull, b, title));
            }
            if own
                && v.share_preview_hidden()
                && let Some(b) = show_preview_button(note_area(f, true, high), false)
            {
                out.push((SharePreview, b, web!("share.showPreview")));
            }
            out.retain(|(_, b, _)| b.intersection(port) == Some(*b));
            if full {
                return out;
            }
        }
        for &(i, r) in &layout.tiles {
            let over = within(r, Some(i) == layout.focused && self.edgeless(v));
            // As a tile, a watched screen keeps the way to stop in its corner.
            if let Some(t) = tiles.get(i)
                && layout.focus.is_none()
                && &t.user != me
                && watched(t)
                && !v.ended(t)
            {
                let title = web!("share.stopWatching");
                let w = if over.width <= WORDS { 32 } else { chip(title) };
                let left = over.x + over.width as i32 - 8 - w as i32;
                let b = Rect::new(left, over.y + 8, w, high);
                if w + 16 <= r.width && r.height >= 48 && b.intersection(port) == Some(b) {
                    out.push((Unwatch, b, title));
                }
            }
            // Your own share as a tile: its actions along the top, and the
            // way to show its preview again under the note.
            if let Some(t) = tiles.get(i)
                && t.screen
                && &t.user == me
                && !v.ended(t)
                && Some(i) != layout.focused
            {
                let hidden = v.share_preview_hidden();
                if layout.focus.is_none() && r.height >= 48 {
                    let mut row = vec![];
                    if !hidden {
                        row.push((SharePreview, web!("share.hidePreview")));
                    }
                    row.push((ShareStop, web!("voiceBar.stopSharing")));
                    let words = over.width > WORDS;
                    let mut right = over.x + over.width as i32 - 8;
                    let mut placed = vec![];
                    for (c, title) in row.into_iter().rev() {
                        let w = if words { chip(title) } else { 32 };
                        right -= w as i32;
                        let b = Rect::new(right, over.y + 8, w, high);
                        right -= 6;
                        if b.x >= r.x + 8 && b.intersection(port) == Some(b) {
                            placed.push((c, b, title));
                        }
                    }
                    out.extend(placed.into_iter().rev());
                }
                let small = layout.focused.is_some() || layout.activity.is_some() || layout.direct;
                if hidden
                    && let Some(b) = show_preview_button(r, small)
                    && b.intersection(port) == Some(b)
                {
                    out.push((SharePreview, b, web!("share.showPreview")));
                }
            }
            // Over the tile, so it comes before the tile's own click.
            if self.tile_has_more(v, layout, Some(i)) {
                let b = tile_more(over, layout.direct, self.shell.coarse);
                let under = |t: &(usize, Rect)| t.0 != i && t.1.intersection(b).is_some();
                if b.intersection(port) == Some(b)
                    && b.intersection(r) == Some(b)
                    && !(layout.direct && layout.tiles.iter().any(under))
                {
                    out.push((TileMore(Some(i)), b, ""));
                }
            }
            if self.takes_click(v, layout, tiles, i)
                && let Some(hit) = r.intersection(port)
            {
                out.push((Tile(i), hit, ""));
            }
        }
        out
    }

    /// Whether a click on the tile does something: it puts a person or a
    /// screen on the stage, watches a screen, or gives the stage back to the
    /// activity waiting in the strip. The tile with the stage takes none, so
    /// a stray click never throws you out of what you watch, and neither does
    /// a share that has ended. Inside an activity or a direct call only
    /// screens take the stage.
    pub(super) fn takes_click(
        &self,
        v: &Controller,
        layout: &StageLayout,
        tiles: &[Seat],
        i: usize,
    ) -> bool {
        let Some(t) = tiles.get(i) else {
            return i == tiles.len() && layout.tiles.iter().any(|&(k, _)| k == i);
        };
        let me = &self.shell.me_id;
        // In a direct call a screen not watched yet waits in the middle.
        let unwatched = t.screen && &t.user != me && v.watching().is_none_or(|w| w.user != t.user);
        if Some(i) == layout.focused && !(layout.direct && unwatched) {
            return false;
        }
        let inside = self.shell.stage.activity.is_some();
        !v.ended(t) && (!inside && !layout.direct || t.screen)
    }

    pub(super) fn tile_name<'a>(&'a self, v: &'a Controller, t: &Seat) -> &'a str {
        let me = t.user == self.shell.me_id;
        if t.screen && me {
            return web!("share.yourScreen");
        }
        if me && v.direct().is_some() {
            return web!("dm.you");
        }
        v.participants()
            .iter()
            .find(|m| m.user_id == t.user)
            .map_or_else(
                || {
                    if me {
                        web!("srv.members.you")
                    } else {
                        tr!("Uczestnik", "Participant", "Teilnehmer")
                    }
                },
                |m| m.display_name.as_str(),
            )
    }

    /// The chip that names the picture with the stage, and its name as it
    /// fits beside `after` more pixels and the controls at the other end.
    fn screen_chip(&self, v: &Controller, t: &Seat, r: Rect, after: u32) -> (Rect, String) {
        let r = within(r, self.edgeless(v));
        let live = live_face().width(web!("share.live")) + 10;
        let space = r.width.saturating_sub(140 + live + after);
        let text = fit_face(self.tile_name(v, t), chip_face(), space);
        let wide = 38 + chip_face().width(&text) + live + 10;
        let high = over_picture(self.shell.coarse);
        (Rect::new(r.x + 12, r.y + 12, wide, high), text)
    }

    /// Who watches the screens on the stage: beside the name of the one that
    /// has it, and in the top corner of a tile. A strip's tiles do not say.
    pub(super) fn stage_viewers<'a>(
        &self,
        v: &'a Controller,
        layout: &StageLayout,
        controls: &[Button],
    ) -> Vec<Viewers<'a>> {
        let strip = layout.focused.is_some() || layout.activity.is_some() || layout.direct;
        let high = over_picture(self.shell.coarse);
        let shown = layout.tiles.iter().filter_map(|&(i, tile)| {
            let t = layout.seats.get(i).filter(|t| t.screen)?;
            let focus = Some(i) == layout.focused;
            let people = v.watchers(t);
            if people.is_empty() || strip && !focus {
                return None;
            }
            let w = viewers_width(people.len());
            let chip = if focus {
                let name = self.screen_chip(v, t, tile, w + 6).0;
                Rect::new(name.x + name.width as i32 + 6, name.y, w, high)
            } else {
                Rect::new(tile.x + 9, tile.y + 9, w, high)
            };
            // The actions at the other end come first.
            let edge = tile.x + tile.width as i32 - if focus { 13 } else { 9 };
            let taken = controls.iter().filter(|(c, b, _)| {
                !matches!(c, Tile(_) | TileMore(_) | Slot)
                    && tile.contains(b.x, b.y)
                    && b.y < chip.y + high as i32
            });
            let end = taken.map(|b| b.1.x - 8).min().unwrap_or(edge);
            (chip.x + w as i32 <= end && chip.intersection(layout.port) == Some(chip)).then_some(
                Viewers {
                    chip,
                    people,
                    focus,
                    tile,
                },
            )
        });
        shown.collect()
    }

    /// "Oglądają: Ola, Iga".
    pub(super) fn viewers_words(people: &[&Member]) -> String {
        let names: Vec<_> = people.iter().map(|m| m.display_name.as_str()).collect();
        language::filled(
            web_form!("share.watchedBy"),
            &[("names", &names.join(", "))],
        )
    }

    fn paint_viewers(&self, s: &mut Surface, chip: Rect, people: &[&Member]) {
        s.rounded(chip, 8, VEIL);
        let chip = middle_row(chip);
        icon(s, "eye", chip.x + 10, chip.y + 9, 14, ON_VEIL_DIM);
        let mut x = chip.x + 31;
        for m in people.iter().take(3) {
            s.rounded(Rect::new(x - 2, chip.y + 4, 24, 24), 12, VEIL_HOT);
            crate::view::avatar(self, s, x, chip.y + 6, 20, &m.user_id, None);
            x += 14;
        }
        let end = chip.x + chip.width as i32;
        let count = people.len().to_string();
        label_face(s, x + 13, chip.y + 8, end, &count, chip_face(), ON_VEIL);
    }

    pub(super) fn paint_tiles(
        &self,
        s: &mut Surface,
        v: &Controller,
        layout: &StageLayout,
        controls: &[Button],
    ) {
        let tiles = &layout.seats;
        let st = &self.shell.stage;
        let pointer = self.stage_pointer();
        let inside = |r: Rect| pointer.is_some_and(|(x, y)| r.contains(x, y));
        let keyboard = |of: &[Control]| self.shell.media_focus.is_some_and(|c| of.contains(&c));
        let on_screen = layout
            .focused
            .and_then(|i| tiles.get(i))
            .is_some_and(|t| t.screen);
        // The stage's own controls show while the pointer moves over it; a
        // focused picture's, while it moves over the picture.
        let stage_awake = (inside(layout.port) && !st.idle) || keyboard(&[Grid, Strip]);
        let screen_awake = layout.focus.is_some_and(|f| inside(f) && !st.idle)
            || keyboard(&[
                Grid,
                Unwatch,
                ShareVolume,
                SharePreview,
                ShareStop,
                Pip,
                ScreenFull,
            ]);
        let strip = layout.focused.is_some() || layout.activity.is_some();
        let full = self.screen_full();
        s.with_clip(layout.port, |s| {
            if let Some(r) = layout.activity {
                self.paint_stage_activity(s, r);
            }
            if let Some(r) = layout.who {
                self.paint_who(s, v, r, layout.area.width);
            }
            for (&(i, r), &stands) in layout.tiles.iter().zip(&layout.stands) {
                // Tiles scrolled out of view cost nothing.
                if r.intersection(layout.port).is_none() {
                    continue;
                }
                let focus = Some(i) == layout.focused;
                let small = (strip || layout.direct) && !focus && !full;
                let look = match () {
                    _ if layout.direct && focus => Look::Frame,
                    _ if layout.direct => Look::Corner,
                    _ if small => Look::Strip,
                    _ => Look::Stage,
                };
                match tiles.get(i) {
                    None => self.paint_activity_tile(s, r),
                    Some(t) if t.screen => {
                        let hot = inside(r) && pointer.is_some_and(|(x, y)| !self.pop_covers(x, y));
                        let look = Shown {
                            focus,
                            small,
                            awake: focus && screen_awake,
                            hot,
                            down: hot && self.voice_press == Some(Tile(i)),
                        };
                        self.paint_screen(s, v, t, r, look)
                    }
                    Some(t) => self.paint_person(s, v, t, (r, stands), look),
                }
                if self.shell.media_focus == Some(Tile(i)) {
                    // `.tile-hit`: the ring lies 3 px inside the tile.
                    let at = Rect::new(
                        r.x + 1,
                        r.y + 1,
                        r.width.saturating_sub(2),
                        r.height.saturating_sub(2),
                    );
                    let radius = if small { 9 } else { 13 };
                    s.border(at, radius, 2, self.appearance.tones.accent_quiet);
                }
            }
        });
        for w in self.stage_viewers(v, layout, controls) {
            let shown = if w.focus {
                screen_awake
            } else {
                inside(w.tile)
            };
            let id = ("viewers", w.tile.x, w.tile.y);
            chrome(s, id, shown, BASE, w.chip, |s| {
                self.paint_viewers(s, w.chip, &w.people)
            });
        }
        for &(c, b, title) in controls {
            // The bar, the header and an open panel draw their own, and a
            // panel lies over the tiles.
            if !on_tiles(c) || matches!(c, Tile(_) | Slot) {
                continue;
            }
            if let TileMore(at) = c {
                let tile = match at {
                    Some(i) => layout.tiles.iter().find(|t| t.0 == i).map(|t| t.1),
                    None => layout
                        .who
                        .map(|r| self.who_face(v, r, layout.area.width).tile),
                };
                let on = tile.is_some_and(inside) || keyboard(&[c]);
                let on = self.shell.coarse || on || at.is_some_and(|i| keyboard(&[Tile(i)]));
                chrome(s, button(c), on, FAST, b, |s| {
                    self.paint_tile_more(s, c, b, inside(b))
                });
                continue;
            }
            // The note's own button shows with the note, chrome or not.
            if c == SharePreview && v.share_preview_hidden() {
                self.paint_show_preview(s, b, title, inside(b));
                continue;
            }
            let on_focus = layout.focus.is_some_and(|f| f.contains(b.x, b.y));
            let shown = self.shell.media_focus == Some(c)
                || match c {
                    Strip => stage_awake,
                    _ if on_focus && on_screen => screen_awake,
                    _ if on_focus => stage_awake,
                    _ => layout
                        .tiles
                        .iter()
                        .any(|&(_, r)| r.contains(b.x, b.y) && inside(r)),
                };
            chrome(s, button(c), shown, BASE, b, |s| {
                self.paint_tile_control(s, v, (c, b, title), inside(b))
            });
        }
    }

    /// One control over a tile, on its veil.
    fn paint_tile_control(
        &self,
        s: &mut Surface,
        v: &Controller,
        (c, b, title): Button,
        hot: bool,
    ) {
        if c == ShareVolume {
            return self.paint_share_volume(s, v, b);
        }
        let veil = if hot { VEIL_HOT } else { VEIL };
        let veil = s.ease("call tile veil", button(c), veil, FAST);
        let radius = if c == Strip { b.height / 2 } else { 8 };
        s.rounded(b, radius, veil);
        if self.shell.media_focus == Some(c) {
            self.kit(Place::Room, ROOM).ring(s, b, radius);
        }
        let glyph = match c {
            Grid => "apps",
            Unwatch => "x",
            SharePreview => "monitor",
            ShareStop => "stop",
            Pip => "popout",
            ScreenFull if self.screen_full() => "collapse",
            ScreenFull => "expand",
            Strip if v.strip_hidden() => "caretUp",
            _ => "caret",
        };
        let (size, ink) = match c {
            Pip | ScreenFull => (16, ON_VEIL),
            Strip => (14, ON_VEIL_DIM),
            _ => (15, ON_VEIL_DIM),
        };
        if b.width <= 44 {
            return super::bar::centred_icon(s, glyph, b, size, ink);
        }
        let y = b.y + (b.height as i32 - size as i32 + 1) / 2;
        icon(s, glyph, b.x + 10, y, size, ink);
        let end = b.x + chip(title) as i32 - 8;
        label_face(
            s,
            b.x + 32,
            LineBox::centred(12, b.y, b.height),
            end,
            title,
            chip_face(),
            ON_VEIL,
        );
        if c == Strip && v.strip_hidden() {
            let (mut x, y) = (end + 2, b.y + (b.height as i32 - 20) / 2);
            for m in faces(v) {
                let ring = if v.speaking(&m.user_id) {
                    BRAND
                } else {
                    VEIL_HOT
                };
                s.rounded(Rect::new(x - 2, y - 2, 24, 24), 12, ring);
                crate::view::avatar(self, s, x, y, 20, &m.user_id, None);
                x += 14;
            }
        }
    }

    /// `.tile-more`: three dots on a disc of veil, inside its target.
    fn paint_tile_more(&self, s: &mut Surface, c: Control, b: Rect, hot: bool) {
        let side = if self.shell.coarse { 34 } else { 32 };
        let inset = (b.width - side) as i32 / 2;
        let disc = Rect::new(b.x + inset, b.y + inset, side, side);
        let veil = if hot { VEIL_HOT } else { VEIL };
        let veil = s.ease("call tile veil", button(c), veil, FAST);
        let ink = if hot { INK } else { BODY };
        let ink = s.ease("call tile dots", button(c), ink, FAST);
        s.rounded(disc, side / 2, veil);
        let dots = (b.width as i32 - 16) / 2;
        icon(s, "dots", b.x + dots, b.y + dots, 16, ink);
        if self.shell.media_focus == Some(c) {
            self.kit(Place::Room, ROOM).ring(s, b, b.width / 2);
        }
    }

    /// Whether the person of a tile, or of the face in a private call's
    /// middle, has a menu here. A private call gives you none on your own
    /// tile, and a phone's small tiles have no room for the button.
    pub(super) fn tile_has_more(
        &self,
        v: &Controller,
        layout: &StageLayout,
        at: Option<usize>,
    ) -> bool {
        let id = match at {
            None => v.peer(),
            Some(i) => {
                let small = layout.direct && layout.focused != Some(i);
                layout
                    .seats
                    .get(i)
                    .filter(|t| !t.screen)
                    .filter(|_| !(small && layout.area.width < super::call::NARROW))
                    .map(|t| t.user.as_str())
            }
        };
        id.is_some_and(|id| self.has_tile_menu(id))
    }

    /// A press on a tile's "more" button.
    pub(super) fn open_tile_more(&mut self, at: Option<usize>) {
        let button = self
            .media_buttons()
            .into_iter()
            .find(|b| b.0 == TileMore(at));
        let id = self.voice.as_ref().and_then(|v| match at {
            Some(i) => v.tiles().into_iter().nth(i).map(|t| t.user),
            None => v.peer().map(str::to_owned),
        });
        if let (Some((_, r, _)), Some(id)) = (button, id) {
            self.tile_menu_under(&id, r);
        }
    }

    /// "Pokaż podgląd": the web's quiet button on its own edge.
    fn paint_show_preview(&self, s: &mut Surface, b: Rect, title: &str, hot: bool) {
        let tones = &self.appearance.tones;
        let fill = if hot { OVER } else { tones.surface_active };
        let fill = s.ease("call tile action", (), fill, FAST.calm(Calm::None));
        let held = hot && self.voice_press == Some(SharePreview);
        let b = standing(s, "preview", held, (b, 2, 8), CANVAS);
        s.rounded(b, 8, fill);
        let ty = LineBox::centred_in(12, 12 * 140, b.y, b.height);
        let end = b.x + b.width as i32 - 12;
        label_face(s, b.x + 12, ty, end, title, action_face(), INK);
        if self.shell.media_focus == Some(SharePreview) {
            self.kit(Place::Room, ROOM).ring(s, b, 8);
        }
    }

    /// The sharer's volume over their screen: a track from 0 to 200 % and
    /// the level, as the web's range input.
    fn paint_share_volume(&self, s: &mut Surface, v: &Controller, b: Rect) {
        let Some(owner) = v.watching().map(|w| w.user.as_str()) else {
            return;
        };
        s.rounded(b, 8, VEIL);
        icon(s, "speaker", b.x + 10, middle_row(b).y + 9, 15, ON_VEIL_DIM);
        let level = v.screen_level(owner);
        let (t, pointer) = (volume_track(b), self.stage_pointer());
        let at = State {
            hot: pointer.is_some_and(|(x, y)| t.contains(x, y)),
            down: self.shell.stage.sliding,
            focus: self.shell.media_focus == Some(ShareVolume),
            off: false,
        };
        let kit = self.kit(Place::Room, ROOM);
        kit.range(s, t, f32::from(level) / 200., pointer, at);
        // `.st-volume output`: 11 px with tabular figures, at the chip's 550.
        let face = Face::new(11, 550).tabular();
        let text = format!("{level}%");
        let end = b.x + VOLUME_W as i32 - 10;
        label_face(
            s,
            end - face.width(&text) as i32,
            LineBox::centred(11, b.y, b.height),
            end,
            &text,
            face,
            ON_VEIL,
        );
    }

    fn share_volume_rect(&self) -> Option<Rect> {
        self.media_buttons()
            .into_iter()
            .find(|b| b.0 == ShareVolume)
            .map(|b| b.1)
    }

    /// The watched screen's volume: its field and the share it is at.
    pub(crate) fn share_range(&self) -> Option<(Rect, f32)> {
        let v = self.voice.as_ref()?;
        let level = v.screen_level(&v.watching()?.user);
        let field = volume_track(self.share_volume_rect()?);
        Some((field, f32::from(level) / 200.))
    }
    /// The pointer holds the watched screen's volume.
    pub(crate) fn share_volume_held(&self) -> bool {
        self.shell.stage.sliding
    }

    /// The watched screen's volume: pressed or dragged along its track, or
    /// stepped by the keys while it has the keyboard. True when spent.
    fn share_volume_event(&mut self, event: &Event) -> bool {
        let Some(owner) = self
            .voice
            .as_ref()
            .and_then(|v| v.watching())
            .map(|w| w.user.clone())
        else {
            self.shell.stage.sliding = false;
            return false;
        };
        let level = self
            .voice
            .as_ref()
            .map_or(100, |v| i32::from(v.screen_level(&owner)));
        let to = match event {
            Event::Down => {
                let Some(((x, _), b)) = self
                    .pointer
                    .zip(self.share_volume_rect())
                    .filter(|((x, y), b)| b.contains(*x, *y))
                else {
                    return false;
                };
                self.shell.stage.sliding = true;
                slide_level(b, x)
            }
            Event::Move(x, y) if self.shell.stage.sliding => {
                self.pointer = Some((*x, *y));
                let Some(b) = self.share_volume_rect() else {
                    return true;
                };
                slide_level(b, *x)
            }
            Event::Up if self.shell.stage.sliding => {
                self.shell.stage.sliding = false;
                return true;
            }
            // Focus or the pointer gone mid-drag: the next move is no drag.
            Event::Blur | Event::Leave => {
                self.shell.stage.sliding = false;
                return false;
            }
            Event::Key(k) if self.shell.media_focus == Some(ShareVolume) => match k {
                Key::Left | Key::Down => level - 5,
                Key::Right | Key::Up => level + 5,
                Key::PageDown => level - 20,
                Key::PageUp => level + 20,
                Key::Home => 0,
                Key::End => 200,
                _ => return false,
            },
            _ => return false,
        };
        if let Some(v) = self.voice.as_mut() {
            v.set_screen_level(&owner, to.clamp(0, 200) as u8);
        }
        true
    }

    /// The watched screen was put on only now: what the media server holds
    /// back is its first picture on the way. A watch not yet seen by the
    /// tick counts as fresh.
    fn watch_fresh(&self, v: &Controller) -> bool {
        match (&self.shell.stage.watched, v.watching()) {
            (Some((t, until)), Some(w)) if t == w => until.is_some(),
            _ => true,
        }
    }

    /// When a fresh watch ends, while that turns "connecting" into the
    /// held-back note: the watched screen is held with no picture yet.
    fn fresh_deadline(&self, v: &Controller) -> Option<u64> {
        let (track, until) = self.shell.stage.watched.as_ref()?;
        let seat = Seat {
            user: track.user.clone(),
            screen: true,
        };
        let waits = v.watching() == Some(track) && v.held(&seat) && v.frame(&seat).is_none();
        until.filter(|_| waits)
    }

    /// The web's "picture held back" note: the media server holds the
    /// tile's picture back for this side's link and none has shown yet. A
    /// watched screen says it is connecting instead while the watch is fresh.
    pub(super) fn held_back(&self, v: &Controller, t: &Seat) -> bool {
        if t.user == self.shell.me_id || v.ended(t) || v.frame(t).is_some() || !v.held(t) {
            return false;
        }
        !t.screen || (v.watching().is_some_and(|w| w.user == t.user) && !self.watch_fresh(v))
    }

    /// What of theirs reaches this side of an encrypted call and does not
    /// decrypt. A shared screen says it while you watch it.
    pub(super) fn sealed_note(&self, v: &Controller, t: &Seat) -> Option<String> {
        if t.user == self.shell.me_id || v.ended(t) {
            return None;
        }
        let sealed = v.sealed(&t.user);
        let watched = || v.watching().is_some_and(|w| w.user == t.user);
        let name = self.tile_name(v, t);
        match (sealed.audio && !t.screen, sealed.video) {
            (_, true) if t.screen && !watched() => None,
            (true, true) => Some(tr_fmt!(
                "Nie można odszyfrować dźwięku ani obrazu od {}",
                "Cannot decrypt sound or video from {}",
                "Bild und Ton von {} lassen sich nicht entschlüsseln",
                name
            )),
            (true, false) => Some(tr_fmt!(
                "Nie można odszyfrować dźwięku od {}",
                "Cannot decrypt sound from {}",
                "Der Ton von {} lässt sich nicht entschlüsseln",
                name
            )),
            (false, true) => Some(tr_fmt!(
                "Nie można odszyfrować obrazu od {}",
                "Cannot decrypt video from {}",
                "Das Video von {} lässt sich nicht entschlüsseln",
                name
            )),
            (false, false) => None,
        }
    }

    /// The line on a tile that says why their picture or their sound is
    /// missing.
    pub(super) fn tile_note(&self, v: &Controller, t: &Seat) -> Option<String> {
        self.sealed_note(v, t).or_else(|| {
            self.held_back(v, t)
                .then(|| web!("voice.pictureHeldBack").to_owned())
        })
    }

    /// While a screen has the stage, the activity waits as a tile: its mark
    /// and its name, nothing of the activity itself.
    fn paint_activity_tile(&self, s: &mut Surface, r: Rect) {
        let Some(a) = &self.shell.stage.activity else {
            return;
        };
        s.rounded(r, 10, PANEL);
        let x = r.x + r.width as i32 / 2;
        let side: i32 = 32;
        let gap = (r.height as f32 * 0.05).clamp(6., 14.) as i32;
        let top = r.y + (r.height as i32 - side - gap - 18) / 2;
        self.activity_mark(s, &a.install, &a.name, x - side / 2, top, side as u32);
        // A strip tile's `.t-name` without a picture: 12 px at 500.
        let face = Face::new(12, 500);
        let text = fit_face(&a.name, face, r.width.saturating_sub(16));
        let tx = x - face.width(&text) as i32 / 2;
        label_face(
            s,
            tx,
            top + side + gap + 1,
            r.x + r.width as i32,
            &text,
            face,
            INK,
        );
        s.border(r, 10, 1, self.appearance.tones.line_subtle);
    }

    fn paint_person(
        &self,
        s: &mut Surface,
        v: &Controller,
        t: &Seat,
        (r, stands): (Rect, Stands),
        look: Look,
    ) {
        let me = t.user == self.shell.me_id;
        let member = v.participants().iter().find(|m| m.user_id == t.user);
        let name = self.tile_name(v, t);
        let muted = if me {
            v.silent()
        } else {
            member.is_none_or(|m| m.muted)
        };
        let speaking = !muted && v.speaking(&t.user);
        let bare = look == Look::Stage && self.edge_to_edge(v);
        let radius = match look {
            Look::Strip => 10,
            _ if bare => 0,
            _ => 14,
        };
        let picture = v.frame(t);
        let note = self.tile_note(v, t);
        let frame = look == Look::Frame;
        s.rounded(r, radius, if frame { CANVAS } else { PANEL });
        // The mark of the activity they are inside, as the web's `.t-act`.
        let act = v
            .activity
            .as_ref()
            .filter(|a| a.participants.contains(&t.user));
        // And before it the sound they play for the room, `.t-sound`.
        let sound = v.playing_by(&t.user).map(|p| p.glyph.as_str());
        let after = sound.map_or(0, |g| 6 + SOUND.width(g)) + if act.is_some() { 20 } else { 0 };
        let marks: u32 = if muted { 20 } else { 0 } + after;
        let after_name = |s: &mut Surface, mut x: i32, y: i32, ink: Color| {
            if let Some(glyph) = sound {
                SOUND.draw(s, x + 6, SOUND.line(y - 2, 18), glyph, ink);
                x += 6 + SOUND.width(glyph) as i32;
            }
            if let Some(a) = act {
                self.activity_mark(s, &a.install, &a.name, x + 6, y, 14);
                x += 20;
            }
            x
        };
        let narrow = look == Look::Corner && r.width < 150;
        if let Some(p) = picture {
            if frame {
                // The middle of a direct call holds the whole picture, in
                // corners of its own.
                let at = contained(r, p.width(), p.height());
                super::video(s, at, p, Fit::Cover, radius);
            } else {
                // A camera covers its tile, in its rounded corners.
                super::video(s, r, p, Fit::Cover, radius);
            }
        } else if matches!(look, Look::Corner | Look::Frame) {
            let side = if narrow { 32 } else { 48 };
            let x = r.x + r.width as i32 / 2;
            // The note goes under the face, and both keep clear of the name.
            let above = Rect::new(r.x, r.y, r.width, r.height.saturating_sub(30));
            let rows = note_rows(above, r.y + side);
            let lines = match &note {
                Some(text) if rows > 0 => note_lines(text, r.width.saturating_sub(48), rows),
                _ => vec![],
            };
            let block = side + lines.len() as i32 * NOTE_ROW;
            let last = r.y + above.height as i32 - block;
            let mut y = r.y + (r.height as i32 - block) / 2;
            if !lines.is_empty() {
                y = y.min(last)
            }
            self.paint_speaker(s, (x - side / 2, y, side as u32), &t.user, speaking);
            paint_note(s, x, y + side, &lines, BODY);
        } else {
            // The face scales with the tile, the name and the marks under it.
            // The browser rounds where each of them stands, not their sizes.
            let mut lines = vec![];
            let Faced {
                top,
                side,
                name: row,
            } = stands.face(bare, |rows| {
                let note = note.as_ref()?;
                lines = note_lines(note, r.width.saturating_sub(48), rows);
                Some(lines.len())
            });
            let x = r.x + ((r.width as f32 - side) / 2.).round() as i32;
            let y = r.y + top.round() as i32;
            self.paint_speaker(s, (x, y, side.round() as u32), &t.user, speaking);
            if let Some(row) = row {
                // `.t-name` without a picture: 13 px at 500, 12 in a strip.
                let face = Face::new(if look == Look::Strip { 12 } else { 13 }, 500);
                let text = fit_face(name, face, r.width.saturating_sub(16 + marks));
                let line = face.width(&text) + marks;
                // The web's row keeps a gap for the mark where there is none.
                let kept = if muted { 0 } else { 3 };
                let lx = r.x + (r.width as i32 - line as i32) / 2 - kept;
                let ly = r.y + row.round() as i32;
                let color = if muted { BODY } else { INK };
                let end = lx + face.width(&text) as i32;
                label_face(s, lx, ly + 1, end, &text, face, color);
                let end = after_name(s, end, ly + 2, color);
                if muted {
                    icon(s, "micSlash", end + 6, ly + 2, 14, RED);
                }
                paint_note(s, r.x + r.width as i32 / 2, ly + 20, &lines, DIM);
            }
        }
        if picture.is_some() || matches!(look, Look::Corner | Look::Frame) {
            // The name on a veil in the corner, the mute mark inside it, but
            // in the top corner of the picture in a private call's middle.
            let over = within(r, bare);
            let (inset, mark_x, mark_y) = match look {
                Look::Corner if narrow => (4, 5, 5),
                Look::Corner => (8, 6, 4),
                _ => (10, 8, 4),
            };
            let face = chip_face();
            let marks = if muted && !frame { MARK as u32 } else { 0 } + after;
            let space = over.width.saturating_sub(2 * inset as u32 + 16 + marks);
            let text = fit_face(name, face, space);
            let by = over.y + over.height as i32 - inset - 23;
            let veil = Rect::new(over.x + inset, by, face.width(&text) + 16 + marks, 23);
            s.rounded(veil, 6, VEIL);
            let mut x = veil.x + 8;
            // The mark comes up slowly in the room made for it.
            let mark = s.ease("call mute", &t.user, if muted { 1f32 } else { 0. }, BASE);
            if muted {
                let at = if frame {
                    Rect::new(over.x + 10, over.y + 10, 14, 14)
                } else {
                    Rect::new(veil.x + mark_x, by + mark_y, 14, 14)
                };
                s.group(Pose::faded(mark), at, |s| {
                    icon(s, "micSlash", at.x, at.y, 14, RED)
                });
                x += if frame { 0 } else { MARK };
            }
            let end = x + face.width(&text) as i32;
            label_face(
                s,
                x,
                LineBox::centred(12, by, 23),
                end,
                &text,
                face,
                ON_VEIL,
            );
            after_name(s, end, by + 4, ON_VEIL);
        }
        let line = self.appearance.tones.line_subtle;
        let edge = if speaking { BRAND } else { line };
        let edge = s.ease("call tile edge", &t.user, edge, EDGE);
        let lit = if speaking { BRAND } else { Color::default() };
        let lit = s.ease("call tile lit", &t.user, lit, EDGE);
        let out = Rect::new(r.x - 1, r.y - 1, r.width + 2, r.height + 2);
        if bare {
            s.border(r, 0, 2, lit);
        } else if lit.a == 255 {
            // The edge itself, and a line as wide outside it.
            s.border(out, radius + 1, 2, lit);
        } else {
            s.border(r, radius, 1, edge);
            s.border(out, radius + 1, 1, lit);
        }
    }

    /// The face on a tile, which swells once as its owner starts to speak.
    fn paint_speaker(
        &self,
        s: &mut Surface,
        (x, y, side): (i32, i32, u32),
        user: &str,
        speaking: bool,
    ) {
        let pose = crate::face::speaking_pop(s, user, speaking);
        s.group(pose, Rect::new(x, y, side, side), |s| {
            crate::view::avatar(self, s, x, y, side, user, None)
        });
    }

    /// Says why there is no picture: ended, your own, on its way, or not watched yet.
    fn paint_screen(&self, s: &mut Surface, v: &Controller, t: &Seat, r: Rect, look: Shown) {
        let Shown { focus, small, .. } = look;
        let me = t.user == self.shell.me_id;
        let ended = v.ended(t);
        let watched = v.watching().is_some_and(|w| w.user == t.user);
        let bare = focus && self.edgeless(v);
        let radius = if bare {
            0
        } else if small {
            10
        } else {
            14
        };
        let picture = if ended { None } else { v.frame(t) };
        let tones = &self.appearance.tones;
        // `--surface-stage` until there is a picture, which lies on black.
        let ground = if picture.is_some() {
            CANVAS
        } else {
            tones.surface_stage
        };
        s.rounded(r, radius, ground);
        let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
        let end = r.x + r.width as i32;
        let note = |s: &mut Surface, glyph: &str, text: &str| {
            if small {
                icon(s, glyph, x - 8, y - 8, 16, DIM);
                return;
            }
            icon(s, glyph, x - 10, y - 24, 20, DIM);
            let rows = note_rows(r, y + 5);
            let lines = note_lines(text, r.width.saturating_sub(40), rows);
            paint_note(s, x, y + 5, &lines, DIM);
        };
        if let Some(p) = picture {
            // A screen is contained, never cropped. Its corners round with
            // the tile's where they meet them.
            super::video(s, r, p, Fit::Contain, radius);
        } else if ended {
            note(s, "screencast", web!("share.ended"))
        } else if me && v.share_preview_hidden() {
            // Above the button that shows it again, when the button fits.
            let high = over_picture(self.shell.coarse);
            match show_preview_button(note_area(r, focus, high), small) {
                Some(b) if small => icon(s, "monitor", x - 8, b.y - 26, 16, DIM),
                Some(b) => {
                    icon(s, "monitor", x - 10, b.y - 56, 20, DIM);
                    let text = fit(web!("share.previewHidden"), 12, r.width.saturating_sub(40));
                    let tx = x - width(&text, 12) as i32 / 2;
                    label(s, tx, b.y - 26, end, &text, 12, DIM);
                }
                None => note(s, "monitor", web!("share.previewHidden")),
            }
        } else if let Some(sealed) = self.sealed_note(v, t) {
            note(s, "lock", &sealed)
        } else if self.held_back(v, t) {
            note(s, "screencast", web!("voice.pictureHeldBack"))
        } else if me {
            // Your own picture waits for its first key frame, in silence.
        } else if watched {
            waiting_ring(s, &t.user, (x, if small { y } else { y - 14 }));
            if !small {
                let text = fit(web!("share.connecting"), 12, r.width.saturating_sub(40));
                label(
                    s,
                    x - width(&text, 12) as i32 / 2,
                    y + 9,
                    end,
                    &text,
                    12,
                    DIM,
                );
            }
        } else {
            // "Watch": the whole tile takes the click, the pill only shows it.
            // `.watch-btn` is 13 px at 600, 12 in the strip.
            let text = web!("share.watch");
            let (ph, size, pad): (i32, u32, u32) = if small { (28, 12, 12) } else { (36, 13, 18) };
            let face = Face::new(size, 600);
            let pw = face.width(text) + 21 + 2 * pad;
            // Alone in the middle, or 10 px under a mark of 22.
            let middle = r.y as f32 + r.height as f32 / 2.;
            let from = middle - if small { 14. } else { 2. };
            let top = from.round() as i32;
            let mark = (from + (ph - 13) as f32 / 2.).round() as i32 - top;
            let pill = Rect::new(x - pw as i32 / 2, top, pw, ph as u32);
            if !small && r.height >= 96 {
                icon(s, "screencast", x - 11, pill.y - 32, 22, DIM);
            }
            if pill.width + 8 <= r.width && ph + 8 <= r.height as i32 {
                let fill = if look.hot { tones.accent_hover } else { BRAND };
                let fill = s.ease("call watch", &t.user, fill, FAST.calm(Calm::None));
                let edge = tones.accent_edge;
                let pill = standing(s, &t.user, look.down, (pill, 3, 10), edge);
                s.rounded(pill, 10, fill);
                let left = pill.x + pad as i32;
                icon(s, "play", left, pill.y + mark, 13, ON_BRAND);
                let ty = LineBox::centred_in(size, 140 * size, pill.y, ph as u32);
                label_face(s, left + 21, ty, pill.x + pw as i32, text, face, ON_BRAND);
            } else {
                icon(s, "play", x - 8, y - 8, 16, LILAC);
            }
        }
        let name = self.tile_name(v, t);
        let live = live_face().width(web!("share.live")) + 10;
        if !focus && r.width >= 90 && r.height >= 40 {
            // Whose screen, live, in the corner: `.st-label` is 12 px at
            // 550, 11 in the strip, and stands inside the tile's edge.
            let (inset, size, high) = if small { (7, 11, 22) } else { (11, 12, 23) };
            let face = Face::new(size, 550);
            let badge = if ended { 0 } else { live + 6 };
            let room = r.width.saturating_sub(2 * inset as u32 + 34 + badge);
            let text = fit_face(name, face, room);
            let by = r.y + r.height as i32 - inset - high as i32;
            let veil = Rect::new(r.x + inset, by, 34 + face.width(&text) + badge, high);
            s.rounded(veil, 6, VEIL);
            icon(s, "screencast", veil.x + 8, by + 5, 12, ON_VEIL_DIM);
            let tx = veil.x + 26;
            let bx = tx + face.width(&text) as i32 + 6;
            let color = if ended { ON_VEIL_DIM } else { ON_VEIL };
            let ty = by + centred(size, high);
            label_face(s, tx, ty, bx, &text, face, color);
            if !ended {
                s.rounded(Rect::new(bx, by + 3, live, 16), 4, tones.live_line);
                let end = bx + live as i32;
                label_face(
                    s,
                    bx + 5,
                    by + 4,
                    end,
                    web!("share.live"),
                    live_face(),
                    ON_LIVE,
                );
            }
        } else if focus && !ended {
            // With the stage, the chip that names the picture joins its controls.
            let after = match v.watchers(t).len() {
                0 => 0,
                people => viewers_width(people) + 6,
            };
            let (c, text) = self.screen_chip(v, t, r, after);
            chrome(s, ("name", &t.user), look.awake, BASE, r, |s| {
                let face = chip_face();
                s.rounded(c, 8, VEIL);
                let c = middle_row(c);
                icon(s, "screencast", c.x + 10, c.y + 9, 14, ON_VEIL_DIM);
                let bx = c.x + 38 + face.width(&text) as i32;
                label_face(s, c.x + 31, c.y + 8, bx, &text, face, ON_VEIL);
                s.rounded(Rect::new(bx, c.y + 8, live, 16), 4, tones.live_line);
                let end = bx + live as i32;
                label_face(
                    s,
                    bx + 5,
                    c.y + 9,
                    end,
                    web!("share.live"),
                    live_face(),
                    ON_LIVE,
                );
                if watched && !me && !v.sounding(t) {
                    // Where the volume would be: this screen comes without sound.
                    let high = over_picture(self.shell.coarse);
                    let (c, words) = silent_chip(within(r, bare), high);
                    s.rounded(c, 8, VEIL);
                    let c = middle_row(c);
                    let ix = if words { c.x + 10 } else { c.x + 8 };
                    icon(s, "volumeCross", ix, c.y + 9, 15, ON_VEIL_DIM);
                    if words {
                        let end = c.x + c.width as i32 - 8;
                        let text = web!("share.noAudio");
                        label_face(s, c.x + 32, c.y + 8, end, text, chip_face(), ON_VEIL);
                    }
                }
            });
        }
        if !bare {
            s.border(r, radius, 1, tones.line_subtle);
        }
    }

    /// Before the panel's own handling: wakes the chrome, hands the activity
    /// its input, scrolls the tiles, and on Escape steps out of a screen's
    /// full screen. A focus stays on Escape, as on the web.
    pub(crate) fn stage_event(&mut self, event: &Event, now: u64) -> bool {
        // The stage is in its own window, which takes its input.
        if self.parked() {
            return false;
        }
        if matches!(
            event,
            Event::Move(..)
                | Event::Down
                | Event::Up
                | Event::Secondary
                | Event::Key(_)
                | Event::Scroll(_)
        ) {
            self.shell.stage.wake = now;
            self.shell.stage.idle = false;
        }
        if !self.stage_panel() {
            return false;
        }
        // An open call panel keeps the keyboard, and the pointer over it.
        if self.pop_here().is_some() {
            let at = match event {
                Event::Move(x, y) => Some((*x, *y)),
                _ => self.pointer,
            };
            if matches!(event, Event::Key(Key::Escape))
                || at.is_some_and(|(x, y)| self.pop_covers(x, y))
            {
                return false;
            }
        }
        let Some(v) = self.voice.as_ref() else {
            return false;
        };
        let layout = self.stage_layout(v, self.stage_area(v));
        if self.shell.stage.activity.is_some() && self.slot_event(event, layout.activity) {
            return true;
        }
        if self.share_volume_event(event) {
            return true;
        }
        match event {
            Event::Scroll(delta) => {
                let max = layout.max_scroll;
                let from = i64::from(self.shell.stage.scroll.clamp(0, max));
                self.shell.stage.scroll = (from + delta).clamp(0, i64::from(max)) as i32;
                self.sync_stage_tiles();
                true
            }
            Event::Key(Key::Escape) if self.screen_full() => {
                self.shell.stage.screen_full = false;
                true
            }
            // The person's menu: right click on their tile, or the menu key
            // on the tile the keyboard is on.
            Event::Secondary | Event::Key(Key::Menu) => {
                let at = matches!(event, Event::Secondary).then_some(self.pointer);
                let Some((id, anchor)) = at.map_or_else(
                    || self.stage_member(None),
                    |p| p.and_then(|p| self.stage_member(Some(p))),
                ) else {
                    return false;
                };
                self.has_tile_menu(&id) && self.tile_menu(&id, anchor)
            }
            _ => false,
        }
    }

    /// Tells the controller which tiles are on screen, so their cameras come,
    /// and keeps the focus to what the stage may show.
    pub(crate) fn sync_stage_tiles(&mut self) {
        // In its own window the stage lays out at that window's size.
        if self.parked() {
            self.with_popout(Self::sync_stage_tiles);
            return;
        }
        self.keep_tile_menu();
        if !self.stage_shown() {
            return;
        }
        let key = self.shell.stage.activity.as_ref().map(|a| a.key.clone());
        let inside = key.is_some();
        let Some(v) = self.voice.as_mut() else { return };
        if key != self.shell.stage.session {
            // A new activity takes the stage from whatever had it.
            if inside {
                v.show_grid();
            }
            self.shell.stage.session = key;
        }
        if inside && v.focused().is_some_and(|t| !t.screen || v.ended(t)) {
            v.show_grid();
        }
        let Some(v) = self.voice.as_ref() else { return };
        if !self.stage_focus(v).is_some_and(|t| t.screen) {
            self.shell.stage.screen_full = false;
        }
        let (first, count) = self.stage_layout(v, self.stage_area(v)).shown;
        if let Some(v) = self.voice.as_mut() {
            v.show_tiles(first, count)
        }
        self.follow_keyboard();
    }

    /// Fades the chrome, drops ended shares and keeps the clock. True to repaint.
    pub(crate) fn stage_tick(&mut self, now: u64) -> bool {
        if self.parked() {
            return self.with_popout(|c| c.stage_tick(now)).unwrap_or(false);
        }
        self.shell.stage.now = now;
        let Some(v) = self.voice.as_mut() else {
            return false;
        };
        let mut changed = v.expire_ended(now) | v.expire_plays(now);
        // A new watch is fresh for a while; its end may turn "connecting"
        // into the held-back note.
        let watching = v.watching().cloned();
        match (&mut self.shell.stage.watched, watching) {
            (Some((t, until)), Some(w)) if *t == w => {
                if until.is_some_and(|u| now >= u) {
                    *until = None;
                    changed = true;
                }
            }
            (slot, w) => *slot = w.map(|w| (w, Some(now + WATCH_FRESH_MS))),
        }
        if v.connected && v.current.is_some() {
            self.shell.stage.since.get_or_insert(now);
        } else {
            self.shell.stage.since = None;
        }
        if !self.stage_shown() {
            return changed;
        }
        let second = self.clock_second();
        let st = &mut self.shell.stage;
        if !st.idle && now >= st.wake + IDLE_MS {
            st.idle = true;
            changed = true;
        }
        if second != st.second {
            st.second = second;
            changed = true;
        }
        self.sync_stage_tiles();
        changed
    }

    /// The next time the stage changes by itself: the chrome fading, a
    /// share that ended losing its tile, a watch no longer fresh or the
    /// call's clock turning over.
    pub(crate) fn stage_deadline(&self) -> Option<u64> {
        if !self.stage_anywhere() {
            return None;
        }
        let st = &self.shell.stage;
        let v = self.voice.as_ref()?;
        (!st.idle)
            .then_some(st.wake + IDLE_MS)
            .into_iter()
            .chain(v.ended_deadline())
            .chain(v.plays_deadline())
            .chain(self.fresh_deadline(v))
            .chain(self.clock_deadline())
            .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use stellarr_client::voice::{Roster, Streams, Track, Update, fixture};
    use stellarr_ui::motion::Reduce;

    const SIZES: [(u32, u32); 4] = [(320, 600), (680, 680), (1280, 800), (1920, 1080)];

    fn crowd(w: u32, h: u32, people: usize, cameras: usize) -> ChatScene {
        let mut scene = ChatScene::new(w, h, 12);
        scene.voice = Some(fixture());
        scene.activate(Voice(0));
        scene.voice_update(Update::Connected(1));
        scene.voice.as_mut().unwrap().fixture_crowd(people, cameras);
        scene.media_action(Media);
        scene
    }
    /// One of four synthetic pictures, made once.
    fn picture(seed: u8) -> Arc<Picture> {
        static MADE: std::sync::OnceLock<Vec<Arc<Picture>>> = std::sync::OnceLock::new();
        let made = MADE.get_or_init(|| {
            (0..4u8)
                .map(|seed| {
                    fixture_picture(960, 540, |frame| {
                        frame.clear(rgb(22, 31 + seed * 9, 53));
                        for j in 0..12 {
                            let size = 140 + 260 * ((j + seed as u32 * 3) % 8) / 8;
                            let r = Rect::new(24 + j as i32 * 77, 450 - size as i32, 64, size);
                            let color = if seed.is_multiple_of(2) { LILAC } else { MINT };
                            frame.rounded(r, 9, color);
                        }
                    })
                })
                .collect()
        });
        made[usize::from(seed % 4)].clone()
    }
    fn sources(scene: &ChatScene) -> Vec<Track> {
        scene.voice.as_ref().unwrap().sources.clone()
    }
    fn feed(scene: &mut ChatScene) {
        for (n, track) in sources(scene).into_iter().enumerate() {
            scene.voice_update(Update::Picture(1, track, picture(n as u8 % 4)));
        }
    }
    fn layout(scene: &ChatScene) -> StageLayout {
        let v = scene.voice.as_ref().unwrap();
        scene.stage_layout(v, scene.stage_area(v))
    }
    /// The wheel over the stage.
    fn wheel(scene: &mut ChatScene, by: i64) {
        let r = scene.stage_rect();
        scene.event(Event::Move(r.x + 20, r.y + 20), 0);
        scene.event(Event::Scroll(by), 0);
    }
    fn has(scene: &ChatScene, c: Control) -> bool {
        scene.media_buttons().iter().any(|b| b.0 == c)
    }
    fn index(scene: &ChatScene, user: &str, screen: bool) -> usize {
        let v = scene.voice.as_ref().unwrap();
        v.tiles()
            .iter()
            .position(|t| t.user == user && t.screen == screen)
            .unwrap()
    }

    #[test]
    fn voice_best_grid_matches_web() {
        let wide = 16. / 9.;
        assert_eq!(best_grid(0, 100., 100., 12., wide), (1, 1));
        assert_eq!(best_grid(3, 0., 100., 12., wide), (1, 3));
        assert_eq!(best_grid(1, 1280., 720., 12., wide), (1, 1));
        assert_eq!(best_grid(2, 1280., 720., 12., wide), (2, 1));
        assert_eq!(best_grid(4, 1280., 720., 12., wide), (2, 2));
        assert_eq!(best_grid(7, 1280., 720., 12., wide), (3, 3));
        assert_eq!(best_grid(12, 1880., 900., 12., wide), (4, 3));
        assert_eq!(best_grid(3, 300., 900., 12., 1.), (1, 3));
        assert_eq!(best_grid(4, 400., 400., 12., 1.), (2, 2));
    }

    /// Every tile at once, even, centred, never under 150 px: past that the
    /// stage scrolls instead of paging.
    #[test]
    fn voice_grid_sizes_every_tile_like_web() {
        for (w, h) in SIZES {
            for people in 1..=14 {
                let mut scene = crowd(w, h, people, 0);
                let l = layout(&scene);
                let n = scene.voice.as_ref().unwrap().tiles().len();
                assert_eq!((l.tiles.len(), n), (people + 2, people + 2));
                // The scrollbar takes its 8 px once there is one.
                let bar = if l.max_scroll > 0 { 8. } else { 0. };
                let (aw, ah) = (l.area.width as f32 - bar, l.area.height as f32);
                let ratio = if aw < 600. { 1. } else { 16. / 9. };
                let (cols, rows) = best_grid(n, aw, ah, 12., ratio);
                let side = ((aw - (cols - 1) as f32 * 12.) / cols as f32)
                    .min((ah - (rows - 1) as f32 * 12.) / rows as f32 * ratio)
                    .max(150.);
                for (k, &(_, r)) in l.tiles.iter().enumerate() {
                    assert!((r.width as f32 - side).abs() <= 1., "{w} {people}");
                    assert!((r.height as f32 - side / ratio).abs() <= 1., "{w} {people}");
                    assert!(r.x >= l.area.x && r.x + r.width as i32 <= l.area.x + aw as i32);
                    assert!(
                        l.tiles[..k]
                            .iter()
                            .all(|(_, o)| o.intersection(r).is_none())
                    );
                }
                let bottom = l.tiles.iter().map(|(_, r)| r.y + r.height as i32).max();
                if l.max_scroll == 0 {
                    // Centred both ways while it fits.
                    let top = l.tiles[0].1.y - l.area.y;
                    let below = l.area.y + ah as i32 - bottom.unwrap();
                    assert!((top - below).abs() <= 1, "{w} {people}");
                } else {
                    wheel(&mut scene, 100_000);
                    let l = layout(&scene);
                    let bottom = l.tiles.iter().map(|(_, r)| r.y + r.height as i32).max();
                    // Down to the bar: the padding is scrolled over too.
                    assert_eq!(
                        bottom,
                        Some(l.port.y + l.port.height as i32),
                        "{w} {people}"
                    );
                }
            }
        }
        // A room of 1280 × 800: four people, a screen and you in two rows of
        // three.
        let scene = crowd(1860, 852, 4, 0);
        let room = scene.stage_rect();
        assert_eq!((room.width, room.height), (1280, 800));
        let l = layout(&scene);
        let rows: Vec<_> = l.tiles.iter().map(|(_, r)| (r.y, r.width)).collect();
        assert_eq!(rows.iter().filter(|r| r.0 == rows[0].0).count(), 3);
        assert!(rows.iter().all(|r| (405..=406).contains(&r.1)));
        // Three people in 904 px, as in the web's own picture: 426 px wide,
        // the first row 150 px down.
        let scene = crowd(1280, 800, 1, 0);
        let l = layout(&scene);
        assert_eq!(scene.stage_rect(), Rect::new(316, 52, 904, 748));
        let (first, second) = (l.tiles[0].1, l.tiles[1].1);
        assert_eq!((first.x, first.width, second.x), (336, 426, 774));
        assert!((149..=150).contains(&first.y), "{first:?}");
        // And where the web's pictures of three and of five people have the
        // faces: from where a tile stands, not from where it is rounded to.
        for (more, tops, side) in [
            (1, &[214, 214, 465][..], 81),
            (3, &[123, 123, 345, 345, 567], 71),
        ] {
            let l = layout(&crowd(1280, 800, more, 0));
            let faces = l.tiles.iter().zip(&l.stands).map(|((_, r), stands)| {
                let face = stands.face(false, |_| None);
                (r.y + face.top.round() as i32, face.side.round() as i32)
            });
            let web: Vec<_> = tops.iter().map(|top| (*top, side)).collect();
            assert_eq!(faces.collect::<Vec<_>>(), web);
        }
        // A phone: square tiles at their floor, one to a row.
        let l = layout(&crowd(320, 600, 13, 0));
        assert!(
            l.tiles
                .iter()
                .all(|(_, r)| r.width == 150 && r.height == 150)
        );
        assert!(l.max_scroll > 0);
    }

    /// A phone's stage with one tile on it, as in the web's own picture:
    /// 372 px of the 380, the others two to a row beside the scrollbar.
    #[test]
    fn voice_tiles_that_scroll_leave_room_for_their_scrollbar() {
        let mut scene = crowd(420, 720, 4, 0);
        let person = index(&scene, "Osoba 1", false);
        scene.media_action(Tile(person));
        let l = layout(&scene);
        assert_eq!(l.area.width, 380);
        assert_eq!((l.tiles[0].1.width, l.tiles[0].1.height), (372, 209));
        assert!(l.tiles[1..].iter().all(|(_, r)| r.width == 181));
        let bar = scene.scroll_bar(Scrolled::Stage).unwrap();
        assert_eq!(bar.track().x, 412);
        // It shows under the pointer, drags and turns pages.
        assert!(!scene.bar_shown(Scrolled::Stage));
        let (x, y) = (bar.thumb().x + 4, bar.thumb().y + 4);
        scene.event(Event::Move(x, y), 0);
        assert!(scene.bar_shown(Scrolled::Stage));
        scene.event(Event::Down, 0);
        scene.event(Event::Move(x - 200, y + 900), 0);
        assert_eq!(scene.shell.stage.scroll, l.max_scroll);
        scene.event(Event::Up, 0);
        scene.event(Event::Move(x, l.port.y + 1), 0);
        scene.event(Event::Down, 0);
        assert_eq!(scene.shell.stage.scroll, 0);
        scene.event(Event::Up, 0);
        // There is none where they all fit.
        let scene = crowd(1280, 800, 4, 0);
        assert!(scene.scroll_bar(Scrolled::Stage).is_none());
    }

    /// Cameras come for the tiles on screen, capped by the decoders.
    #[test]
    fn voice_scrolling_moves_cameras_with_the_shown_tiles() {
        let mut scene = crowd(320, 600, 13, 13);
        feed(&mut scene);
        let v = scene.voice.as_ref().unwrap();
        let shown = |v: &Controller, n: usize| v.frame(&v.tiles()[n]).is_some();
        let first = index(&scene, "Osoba 0", false);
        let last = index(&scene, "Osoba 12", false);
        assert!(shown(v, first) && !shown(v, last));
        wheel(&mut scene, 100_000);
        feed(&mut scene);
        let v = scene.voice.as_ref().unwrap();
        assert!(!shown(v, first) && shown(v, last));
        let (a, count) = layout(&scene).shown;
        assert!(count > 0 && a + count == v.tiles().len());
    }

    #[test]
    fn voice_focus_puts_the_rest_in_a_strip_that_hides() {
        let mut scene = crowd(1280, 800, 4, 0);
        let person = index(&scene, "Osoba 1", false);
        scene.media_action(Tile(person));
        let l = layout(&scene);
        let (area, f) = (l.area, l.focus.unwrap());
        assert_eq!((f.width, f.height), (area.width, area.height - 102));
        assert_eq!(l.tiles.len(), 6);
        for &(_, r) in &l.tiles[1..] {
            assert_eq!(
                (r.width, r.height, r.y),
                (160, 90, area.y + area.height as i32 - 90)
            );
        }
        assert!(!has(&scene, Tile(person)) && has(&scene, Grid));
        scene.media_action(Strip);
        let l = layout(&scene);
        assert_eq!((l.tiles.len(), l.focus.unwrap().height), (1, area.height));
        let handle = scene.media_buttons().into_iter().find(|b| b.0 == Strip);
        assert_eq!(handle.map(|b| b.2), Some(web!("stage.showPeople")));
        scene.media_action(Grid);
        assert!(layout(&scene).focus.is_none());
        // The choice outlives the stage: left, opened, another focus.
        scene.leave_call_view();
        scene.media_action(Media);
        scene.media_action(Tile(person));
        assert_eq!(layout(&scene).tiles.len(), 1);
        scene.media_action(Strip);
        assert_eq!(layout(&scene).tiles.len(), 6);

        // Narrow: the focus at 16:9 on top, the rest two to a row at 4:3,
        // beside the scrollbar.
        let mut scene = crowd(320, 600, 4, 0);
        scene.media_action(Tile(person));
        let l = layout(&scene);
        let f = l.focus.unwrap();
        assert_eq!(
            (f.width, f.height),
            (l.area.width - 8, ((l.area.width - 8) * 9 + 8) / 16)
        );
        assert_eq!(l.tiles[1].1.y, l.tiles[2].1.y);
        assert_eq!(l.tiles[1].1.width, (l.area.width - 8 - 10) / 2);
        assert!(!has(&scene, Strip));
    }

    /// "Watch" watches and focuses at once; Grid keeps watching; "Stop
    /// watching" lets the screen go. The focused picture takes no click.
    #[test]
    fn voice_screen_watch_grid_and_stop_like_web() {
        for (w, h) in SIZES {
            let mut scene = crowd(w, h, 3, 0);
            let screen = index(&scene, "Osoba 0", true);
            assert!(!has(&scene, ScreenFull) && !has(&scene, Unwatch));
            scene.media_action(Tile(screen));
            feed(&mut scene);
            let v = scene.voice.as_ref().unwrap();
            assert!(v.watching().is_some() && v.focused().is_some_and(|t| t.screen));
            assert!(!has(&scene, Tile(screen)));
            for c in [Grid, Unwatch, ShareVolume, ScreenFull] {
                assert!(has(&scene, c), "{w} {c:?}");
            }
            scene.media_action(Grid);
            let v = scene.voice.as_ref().unwrap();
            assert!(v.focused().is_none() && v.watching().is_some() && v.listening());
            assert!(has(&scene, Tile(screen)));
            assert!(has(&scene, Unwatch), "{w}");
            scene.media_action(Tile(screen));
            scene.media_action(Unwatch);
            let v = scene.voice.as_ref().unwrap();
            assert!(v.focused().is_none() && v.watching().is_none() && !v.listening());
        }
    }

    /// The sound somebody plays stands after their name until it ends, the
    /// latest of theirs, and the stage wakes to take it away.
    #[test]
    fn voice_tiles_show_the_sound_somebody_plays() {
        use std::time::{Duration, Instant};
        use stellarr_client::voice::board::Play;
        let mut scene = crowd(1280, 800, 3, 1);
        let told = |scene: &mut ChatScene, user: &str, glyph: &str, name: &str, ms: u64| {
            let end = Instant::now() + Duration::from_millis(ms);
            let play = Play::new(user, glyph, name, end);
            scene.voice_update(Update::RoomPlay(1, play));
        };
        let read = |scene: &ChatScene, words: &str| {
            let nodes = scene.stage_nodes();
            let said = nodes.iter().filter_map(|n| n.description.as_deref());
            said.filter(|d| *d == words).count()
        };
        let draw = |scene: &ChatScene| {
            let mut s = Surface::new(1280, 800);
            scene.draw(&mut s);
            s.pixels().to_vec()
        };
        scene.tick(1_000);
        let before = draw(&scene);
        told(&mut scene, "Osoba 1", "👏", "Oklaski", 60_000);
        told(&mut scene, "Osoba 1", "🔔", "Dzwonek", 40_000);
        // One that is over by now says nothing.
        let play = Play::new("Osoba 0", "👋", "Cześć", Instant::now());
        scene.voice_update(Update::RoomPlay(1, play));
        scene.tick(1_000);
        assert_eq!(read(&scene, "Osoba 2 puszcza „Dzwonek”"), 1);
        assert!(draw(&scene) != before);
        let end = scene.voice.as_ref().unwrap().plays_deadline().unwrap();
        assert!((40_000..=41_000).contains(&end));
        assert!(scene.stage_deadline().is_some_and(|d| d <= end));
        assert!(scene.tick(end));
        assert_eq!(read(&scene, "Osoba 2 puszcza „Oklaski”"), 1);
        assert!(scene.tick(61_000));
        assert_eq!(read(&scene, "Osoba 2 puszcza „Oklaski”"), 0);
        assert!(scene.voice.as_ref().unwrap().plays_deadline().is_none());
    }

    /// Beside a name on a picture it has the name's light ink, whatever the
    /// look around it.
    #[test]
    fn a_sound_on_a_picture_is_as_light_as_the_name() {
        use std::time::{Duration, Instant};
        use stellarr_client::voice::board::Play;
        let mut scene = crowd(1280, 800, 2, 2);
        scene.receive_theme(Some(stellarr_client::chat_ops::appearance::Theme {
            light: true,
            ..Default::default()
        }));
        feed(&mut scene);
        let person = index(&scene, "Osoba 1", false);
        let tile = layout(&scene)
            .tiles
            .iter()
            .find(|t| t.0 == person)
            .unwrap()
            .1;
        // Light pixels on the name's veil.
        let light = |scene: &ChatScene| {
            let mut s = Surface::new(1280, 800);
            scene.draw(&mut s);
            let (x, y) = (tile.x + 10, tile.y + tile.height as i32 - 32);
            let row = |y: i32| 4 * (y as usize * 1280 + x as usize)..;
            (y..y + 22)
                .flat_map(|y| s.pixels()[row(y)][..4 * 120].as_chunks::<4>().0)
                .filter(|p| p[..3].iter().all(|v| *v > 200))
                .count()
        };
        let name = light(&scene);
        let end = Instant::now() + Duration::from_secs(60);
        let play = Play::new("Osoba 1", "W", "Gong", end);
        scene.voice_update(Update::RoomPlay(1, play));
        assert!(name > 0 && light(&scene) > name + 10);
    }

    /// Who watches a screen stands beside its name while it has the stage and
    /// in its corner as a tile; a strip's tile does not say.
    #[test]
    fn voice_screens_say_who_watches_them() {
        for (w, h) in [(1700, 900), (1280, 800), (420, 800)] {
            let mut scene = crowd(w, h, 5, 0);
            scene.me_id("Osoba 3".into());
            scene.leave_call_view();
            scene.media_action(Media);
            let screen = index(&scene, "Osoba 0", true);
            let said = |scene: &ChatScene| -> Vec<(Rect, String)> {
                let v = scene.voice.as_ref().unwrap();
                let viewers = scene.stage_viewers(v, &layout(scene), &scene.media_buttons());
                let words = viewers.iter();
                words
                    .map(|w| (w.chip, ChatScene::viewers_words(&w.people)))
                    .collect()
            };
            assert!(said(&scene).is_empty(), "{w}: nobody watches");
            let who = vec!["Osoba 2".to_owned(), "Osoba 4".to_owned()];
            let streams = Streams {
                watchers: [("Osoba 0".to_owned(), who)].into(),
                ..Default::default()
            };
            scene.voice_update(Update::Streams(1, streams));
            let tile = layout(&scene)
                .tiles
                .iter()
                .find(|t| t.0 == screen)
                .unwrap()
                .1;
            let seen = said(&scene);
            let [(chip, words)] = &seen[..] else {
                panic!("{w}: one screen")
            };
            assert_eq!((chip.x, chip.y), (tile.x + 9, tile.y + 9), "{w}");
            assert_eq!(words, "Oglądają: Osoba 3, Osoba 5", "{w}");
            // You come first, and nothing over the picture lies on the chip.
            scene.media_action(Tile(screen));
            feed(&mut scene);
            let seen = said(&scene);
            let [(chip, words)] = &seen[..] else {
                panic!("{w}: with the stage")
            };
            assert_eq!(words, "Oglądają: Osoba 4, Osoba 3, Osoba 5", "{w}");
            for (c, b, _) in scene.media_buttons() {
                assert!(b.intersection(*chip).is_none(), "{w} {c:?}");
            }
            let nodes = scene.stage_nodes();
            let read = nodes.iter().find(|n| &n.label == words).unwrap();
            assert!(read.rect == *chip && read.control.is_none());
            scene.event(Event::Move(chip.x + 4, chip.y + 4), 0);
            scene.draw(&mut Surface::recorder(w, h));
            // Somebody else has the stage: the screen waits in the strip.
            let person = index(&scene, "Osoba 1", false);
            scene.media_action(Tile(person));
            assert!(said(&scene).is_empty(), "{w}: in the strip");
        }
    }

    /// The web's own numbers at 1280 × 800: what is on a screen stands inside
    /// its edge of 1 px, the stage's handle does not, and in cinema there is
    /// no edge. A person's way back to the grid keeps its word when narrow.
    #[test]
    fn voice_controls_over_a_picture_stand_inside_its_edge() {
        let mut scene = crowd(1280, 800, 3, 0);
        let screen = index(&scene, "Osoba 0", true);
        scene.media_action(Tile(screen));
        feed(&mut scene);
        let at = |scene: &ChatScene, c: Control| {
            let found = scene.media_buttons().into_iter().find(|b| b.0 == c);
            found.unwrap_or_else(|| panic!("no {c:?}")).1
        };
        assert_eq!(layout(&scene).focus, Some(Rect::new(336, 68, 864, 552)));
        assert_eq!(at(&scene, ScreenFull), Rect::new(1155, 81, 32, 32));
        assert_eq!(at(&scene, Pip), Rect::new(1117, 81, 32, 32));
        let (stop, volume) = (at(&scene, Unwatch), at(&scene, ShareVolume));
        assert_eq!((stop.x + stop.width as i32, stop.y), (1187, 575));
        assert_eq!((volume.x, volume.y), (349, 575));
        assert_eq!(at(&scene, Strip).y + 30, 608);
        scene.toggle_cinema();
        let focus = layout(&scene).focus.unwrap();
        let full = at(&scene, ScreenFull);
        assert_eq!(full.x + 32 + 12, focus.x + focus.width as i32);

        let mut scene = crowd(420, 720, 3, 0);
        let person = index(&scene, "Osoba 1", false);
        scene.media_action(Tile(person));
        assert!(at(&scene, Grid).width > 44);
    }

    /// Where a finger is the main pointer, whatever lies over a picture is
    /// at least 44 px tall and an icon alone as wide, and nothing overlaps.
    #[test]
    fn voice_controls_over_a_picture_are_a_fingers_size() {
        for (w, h) in [(420, 720), (1280, 800)] {
            let mut scene = crowd(w, h, 3, 0);
            scene.shell.coarse = true;
            let screen = index(&scene, "Osoba 0", true);
            scene.media_action(Tile(screen));
            feed(&mut scene);
            let focus = layout(&scene).focus.unwrap();
            let over: Vec<_> = scene
                .media_buttons()
                .into_iter()
                .filter(|(c, ..)| on_tiles(*c) && !matches!(c, Tile(_) | TileMore(_)))
                .collect();
            assert!(over.iter().any(|b| b.0 == ScreenFull) && over.len() > 3);
            for (i, (c, b, _)) in over.iter().enumerate() {
                assert_eq!(b.height, 44, "{w} {c:?}");
                assert!(b.width >= 44 || !matches!(c, Pip | ScreenFull), "{w} {c:?}");
                assert_eq!(b.intersection(focus), Some(*b), "{w} {c:?}");
                let apart = |o: &Button| o.1.intersection(*b).is_none();
                assert!(over[..i].iter().all(apart), "{w} {c:?}");
            }
            scene.draw(&mut Surface::recorder(w, h));
        }
    }

    /// A watched screen plays its sound with the sharer's volume over the
    /// picture, as the web's range: pressed or dragged along its track and
    /// stepped by the keys, 0 to 200 in fives. A screen that came without
    /// sound shows no volume.
    #[test]
    fn voice_screen_volume_slides_and_steps_like_web() {
        let mut scene = crowd(1280, 800, 3, 0);
        let screen = index(&scene, "Osoba 0", true);
        scene.media_action(Tile(screen));
        feed(&mut scene);
        assert!(scene.voice.as_ref().unwrap().listening());
        scene.voice.as_mut().unwrap().set_level("Osoba 0", 65);
        let level = |scene: &ChatScene| {
            let v = scene.voice.as_ref().unwrap();
            assert_eq!(v.level("Osoba 0"), 65);
            v.screen_level("Osoba 0")
        };
        assert_eq!(level(&scene), 100);
        let b = scene
            .media_buttons()
            .into_iter()
            .find(|b| b.0 == ShareVolume);
        let t = volume_track(b.unwrap().1);
        let (left, mid) = (t.x + 7, t.y + t.height as i32 / 2);
        scene.event(Event::Move(left, mid), 0);
        scene.event(Event::Down, 0);
        assert_eq!(level(&scene), 0);
        scene.event(Event::Move(t.x + t.width as i32 + 40, mid), 0);
        assert_eq!(level(&scene), 200);
        scene.event(Event::Move(t.x + t.width as i32 / 2, mid), 0);
        assert_eq!(level(&scene), 100);
        scene.event(Event::Up, 0);
        scene.event(Event::Move(left, mid), 0);
        assert_eq!(level(&scene), 100);
        // A drag cut short by the window losing focus ends there.
        scene.event(Event::Down, 0);
        scene.event(Event::Blur, 0);
        scene.event(Event::Move(t.x + t.width as i32, mid), 0);
        assert_eq!(level(&scene), 0);
        scene.event(Event::Move(t.x + t.width as i32 / 2, mid), 0);
        scene.event(Event::Down, 0);
        scene.event(Event::Up, 0);
        assert_eq!(level(&scene), 100);
        scene.shell.media_focus = Some(ShareVolume);
        for (key, to) in [
            (Key::Left, 95),
            (Key::Up, 100),
            (Key::PageUp, 120),
            (Key::End, 200),
            (Key::Right, 200),
            (Key::PageDown, 180),
            (Key::Home, 0),
            (Key::Down, 0),
        ] {
            scene.event(Event::Key(key), 0);
            assert_eq!(level(&scene), to, "{key:?}");
        }
        assert!(scene.voice.as_ref().unwrap().watching().is_some());
        scene.voice_update(Update::Streams(1, Streams::default()));
        assert!(!has(&scene, ShareVolume) && has(&scene, Unwatch));
        let mut s = Surface::new(1280, 800);
        scene.draw(&mut s);
    }

    /// A picture the media server holds back for this side's link, with
    /// none shown yet, says so as the web's note: a camera under its name,
    /// a watched screen once the watch is no longer fresh, "connecting"
    /// until then. A picture that has shown keeps its last frame instead.
    #[test]
    fn voice_held_back_pictures_say_so_like_web() {
        let mut scene = crowd(1280, 800, 3, 2);
        scene.tick(1_000);
        let held = sources(&scene);
        let sounding = vec!["Osoba 0".to_owned()];
        let streams = Streams {
            held,
            sounding,
            ..Default::default()
        };
        scene.voice_update(Update::Streams(1, streams));
        let camera = index(&scene, "Osoba 1", false);
        let screen = index(&scene, "Osoba 0", true);
        let note = |scene: &ChatScene, i: usize| {
            let v = scene.voice.as_ref().unwrap();
            scene.held_back(v, &v.tiles()[i])
        };
        let read = |scene: &ChatScene| {
            let nodes = scene.stage_nodes();
            nodes
                .iter()
                .filter(|n| n.description.as_deref() == Some(web!("voice.pictureHeldBack")))
                .count()
        };
        assert!(note(&scene, camera) && !note(&scene, screen));
        assert_eq!(read(&scene), 2);
        scene.media_action(Tile(screen));
        scene.tick(2_000);
        assert!(!note(&scene, screen));
        let until = |scene: &ChatScene| scene.shell.stage.watched.as_ref().and_then(|w| w.1);
        assert_eq!(until(&scene), Some(12_000));
        assert!(scene.stage_deadline().is_some_and(|d| d <= 12_000));
        let mut s = Surface::new(1280, 800);
        scene.draw(&mut s);
        assert!(scene.tick(12_000));
        assert!(note(&scene, screen) && until(&scene).is_none());
        scene.draw(&mut s);
        feed(&mut scene);
        assert!(!note(&scene, camera) && !note(&scene, screen));
        assert_eq!(read(&scene), 0);
        // The next watch starts fresh.
        scene.media_action(Unwatch);
        scene.tick(13_000);
        assert!(scene.shell.stage.watched.is_none());
    }

    /// Your own share shows itself as the others see it, with the web's
    /// chips to hide the preview and to stop. Hidden, a note says the others
    /// still see it, with a button that shows it again; in full screen,
    /// Escape still leaves.
    #[test]
    fn voice_own_share_previews_hides_and_stops_like_web() {
        for (w, h) in [(1280, 800), (320, 600)] {
            let mut scene = crowd(w, h, 2, 0);
            let me = scene.shell.me_id.clone();
            scene.voice.as_mut().unwrap().capture(Some(Source::Screen));
            let mine = index(&scene, &me, true);
            let title = |scene: &ChatScene, c: Control| {
                let b = scene.media_buttons().into_iter().find(|b| b.0 == c);
                b.map(|b| b.2)
            };
            let frame = |scene: &ChatScene| {
                let v = scene.voice.as_ref().unwrap();
                v.frame(&v.tiles()[mine]).is_some()
            };
            let mut s = Surface::new(w, h);
            assert!(has(&scene, ShareStop) && !frame(&scene));
            assert_eq!(title(&scene, SharePreview), Some(web!("share.hidePreview")));
            scene
                .voice
                .as_mut()
                .unwrap()
                .fixture_share_preview(picture(1));
            assert!(frame(&scene));
            scene.draw(&mut s);
            scene.media_action(SharePreview);
            assert!(!frame(&scene) && has(&scene, ShareStop), "{w}");
            assert_eq!(title(&scene, SharePreview), Some(web!("share.showPreview")));
            scene.draw(&mut s);
            scene.media_action(SharePreview);
            scene
                .voice
                .as_mut()
                .unwrap()
                .fixture_share_preview(picture(2));
            scene.media_action(Tile(mine));
            for c in [Grid, SharePreview, ShareStop, ScreenFull] {
                assert!(has(&scene, c), "{w} {c:?}");
            }
            scene.media_action(ScreenFull);
            scene.media_action(SharePreview);
            assert!(scene.screen_full() && !has(&scene, ScreenFull));
            assert_eq!(title(&scene, SharePreview), Some(web!("share.showPreview")));
            scene.draw(&mut s);
            scene.event(Event::Key(Key::Escape), 0);
            assert!(!scene.screen_full());
            scene.media_action(ShareStop);
            assert!(!scene.voice.as_ref().unwrap().sharing());
            assert!(!has(&scene, ShareStop) && !has(&scene, SharePreview));
            scene.draw(&mut s);
        }
    }

    /// The worst case for one frame's picture budget: the six remote
    /// pictures the stage receives, your camera and your own share, in a
    /// wide window with the others' faces, are all recorded.
    #[test]
    fn voice_every_picture_fits_one_frame() {
        let mut scene = crowd(1920, 1080, 10, 10);
        let me = scene.shell.me_id.clone();
        let v = scene.voice.as_mut().unwrap();
        v.capture(Some(Source::Screen));
        v.capture(Some(Source::Camera));
        // At full size, eight pictures hold far more than the 16 MiB of
        // sprites a frame may upload; none goes through them.
        let full = fixture_picture(1920, 1080, |frame| frame.clear(rgb(22, 31, 53)));
        v.fixture_camera_preview(full.clone());
        v.fixture_share_preview(full.clone());
        let mine = index(&scene, &me, true);
        scene.media_action(Tile(mine));
        for track in sources(&scene) {
            scene.voice_update(Update::Picture(1, track, full.clone()));
        }
        let v = scene.voice.as_ref().unwrap();
        let framed = v.tiles().iter().filter(|t| v.frame(t).is_some()).count();
        assert_eq!(framed, 8);
        let mut rec = Surface::recorder(1920, 1080);
        scene.draw(&mut rec);
        let videos = rec.videos();
        assert_eq!(videos.len(), 8);
        assert!(videos.iter().all(|v| v.frame.width == 1920));
        assert_eq!(rec.refused_images(), 0);
        assert!(
            rec.commands()
                .iter()
                .all(|c| c.picture.is_none_or(|p| p.width < 400))
        );
    }

    /// A picture that stalls, or whose decoder restarts, keeps its last
    /// frame on the tile, with no note over it.
    #[test]
    fn voice_stalled_picture_keeps_its_last_frame() {
        let mut scene = crowd(1280, 800, 2, 2);
        feed(&mut scene);
        let person = index(&scene, "Osoba 0", false);
        let frame = |scene: &ChatScene| {
            let v = scene.voice.as_ref().unwrap();
            v.frame(&v.tiles()[person]).map(|p| p.serial())
        };
        let before = frame(&scene);
        assert!(before.is_some());
        scene.voice_update(Update::Speakers(1, vec![]));
        scene.tick(60_000);
        assert_eq!(frame(&scene), before);
        let mut s = Surface::new(1280, 800);
        scene.draw(&mut s);
    }

    /// A camera covers its tile and keeps the tile's rounded corners.
    #[test]
    fn voice_cameras_cover_their_tiles_in_rounded_corners() {
        let mut scene = crowd(1280, 800, 2, 2);
        // A 4:3 camera, its colour through the studio range and back.
        let picture = fixture_picture(640, 480, |frame| frame.clear(rgb(250, 120, 30)));
        for track in sources(&scene) {
            scene.voice_update(Update::Picture(1, track, picture.clone()));
        }
        let person = index(&scene, "Osoba 0", false);
        let r = layout(&scene)
            .tiles
            .iter()
            .find(|t| t.0 == person)
            .unwrap()
            .1;
        let mut s = Surface::new(1280, 800);
        scene.draw(&mut s);
        let orange = |x: i32, y: i32| {
            let p = s.pixels().as_chunks::<4>().0[y as usize * 1280 + x as usize];
            p.iter()
                .zip([250, 120, 30, 255])
                .all(|(a, b)| a.abs_diff(b) <= 3)
        };
        let (mid, bottom) = (r.x + r.width as i32 / 2, r.y + r.height as i32);
        assert!(orange(mid, r.y + 3));
        assert!(orange(r.x + 3, r.y + r.height as i32 / 2));
        assert!(!orange(r.x, r.y));
        assert!(!orange(r.x + 1, bottom - 2));
        let mut rec = Surface::recorder(1280, 800);
        scene.draw(&mut rec);
        let rounded = rec.videos().iter().filter(|v| v.rect == r);
        let covered = rounded.map(|v| {
            (
                v.radius,
                v.dest.width >= r.width && v.dest.height >= r.height,
            )
        });
        assert_eq!(covered.collect::<Vec<_>>(), [(14, true)]);
    }

    #[test]
    fn voice_participant_leaving_while_focused_returns_to_the_grid() {
        let mut scene = crowd(1280, 800, 4, 2);
        feed(&mut scene);
        let person = index(&scene, "Osoba 1", false);
        scene.media_action(Tile(person));
        let mut people = scene.voice.as_ref().unwrap().participants().to_vec();
        people.retain(|m| m.user_id != "Osoba 1");
        scene.voice_update(Update::Roster(Roster {
            channel_id: "Przy ognisku".into(),
            sequence: 9,
            participants: people,
        }));
        let v = scene.voice.as_ref().unwrap();
        assert!(v.focused().is_none() && v.tiles().iter().all(|t| t.user != "Osoba 1"));
        let l = layout(&scene);
        assert!(l.focus.is_none() && l.tiles.len() == v.tiles().len());
        assert!(!has(&scene, Grid) && !has(&scene, Strip));
        let mut s = Surface::new(1280, 800);
        scene.draw(&mut s);
    }

    /// A share that ends in full screen says so for three seconds, then the
    /// window steps back.
    #[test]
    fn voice_stream_ending_in_full_screen_leaves_it() {
        let mut scene = crowd(1280, 800, 2, 1);
        let screen = index(&scene, "Osoba 0", true);
        scene.media_action(Tile(screen));
        feed(&mut scene);
        scene.media_action(ScreenFull);
        assert!(scene.screen_full() && scene.stage_fullscreen());
        let buttons = scene.media_buttons();
        assert!(
            buttons
                .iter()
                .all(|b| matches!(b.0, Grid | Unwatch | ShareVolume | Pip | ScreenFull))
        );
        assert_eq!(layout(&scene).area, Rect::new(0, 0, 1280, 800));
        let mut gone = sources(&scene);
        gone.retain(|t| t.source != Source::Screen);
        scene.voice_update(Update::Sources(1, gone));
        assert!(scene.stage_fullscreen() && !has(&scene, ScreenFull));
        assert!(
            scene
                .voice
                .as_ref()
                .unwrap()
                .ended(&scene.voice.as_ref().unwrap().tiles()[0])
        );
        let mut s = Surface::new(1280, 800);
        scene.draw(&mut s);
        scene.tick(1_000);
        assert_eq!(scene.voice.as_ref().unwrap().ended_deadline(), Some(4_000));
        scene.tick(3_999);
        assert!(scene.stage_fullscreen());
        assert!(scene.tick(4_000));
        assert!(!scene.screen_full() && !scene.stage_fullscreen() && scene.stage_panel());
        let v = scene.voice.as_ref().unwrap();
        assert!(v.focused().is_none() && v.tiles().iter().all(|t| !t.screen));
    }

    /// Escape leaves a screen's full screen. The focus and the call's view
    /// stay on it, as on the web.
    #[test]
    fn voice_escape_leaves_full_screen_and_nothing_of_the_call() {
        let mut scene = crowd(1280, 800, 2, 0);
        scene.media_action(Tile(0));
        feed(&mut scene);
        scene.media_action(ScreenFull);
        scene.event(Event::Key(Key::Escape), 0);
        assert!(!scene.screen_full() && scene.voice.as_ref().unwrap().focused().is_some());
        for _ in 0..2 {
            scene.event(Event::Key(Key::Escape), 0);
            assert!(scene.voice.as_ref().unwrap().focused().is_some() && scene.stage_panel());
        }
    }

    /// The chrome fades 2.5 s after the pointer rests, and the tick says when.
    #[test]
    fn voice_chrome_fades_when_the_pointer_rests() {
        let mut scene = crowd(1280, 800, 2, 0);
        scene.media_action(Tile(0));
        scene.event(Event::Move(640, 300), 1_000);
        assert_eq!(scene.stage_deadline(), Some(1_000 + IDLE_MS));
        scene.tick(3_499);
        assert!(!scene.shell.stage.idle);
        assert!(scene.tick(3_500) && scene.shell.stage.idle);
        assert_eq!(scene.stage_deadline(), None);
        scene.event(Event::Move(641, 300), 3_600);
        assert!(!scene.shell.stage.idle);
    }

    /// Paints the stage in the frame at `now`: whether it moves on from
    /// there, and what it shows.
    fn framed(scene: &ChatScene, s: &mut Surface, now: u64) -> (bool, Vec<u8>) {
        s.frame(now, Reduce::Off);
        scene.paint_call_view(s);
        (s.next_frame() == Some(now), s.pixels().to_vec())
    }

    /// The edge of whoever starts to speak lights in 160 ms and their face
    /// swells once over 600; both rest while they go on speaking.
    #[test]
    fn voice_speech_moves_a_tile_once_and_rests() {
        let mut scene = crowd(1280, 800, 2, 0);
        let mut s = Surface::new(1280, 800);
        let (moving, quiet) = framed(&scene, &mut s, 1_000);
        assert!(!moving);
        scene.voice_update(Update::Speakers(1, vec!["Osoba 1".into()]));
        assert!(framed(&scene, &mut s, 1_100).0);
        let (moving, lit) = framed(&scene, &mut s, 1_280);
        assert!(moving && lit != quiet, "the edge is there, the face is not");
        let (moving, speaking) = framed(&scene, &mut s, 1_700);
        assert!(!moving && speaking != lit);
        scene.voice_update(Update::Speakers(1, vec![]));
        assert!(framed(&scene, &mut s, 1_800).0);
        let (moving, after) = framed(&scene, &mut s, 1_960);
        assert!(!moving && after == quiet);
    }

    /// The controls over a picture go in 140 ms once the pointer rests, and
    /// nothing is drawn after them.
    #[test]
    fn voice_chrome_goes_by_itself_and_rests() {
        let mut scene = crowd(1280, 800, 2, 0);
        let screen = index(&scene, "Osoba 0", true);
        scene.media_action(Tile(screen));
        feed(&mut scene);
        let mut s = Surface::new(1280, 800);
        let r = layout(&scene).focus.unwrap();
        scene.event(Event::Move(r.x + 40, r.y + r.height as i32 / 2), 1_000);
        framed(&scene, &mut s, 1_000);
        let (moving, awake) = framed(&scene, &mut s, 1_500);
        assert!(!moving);
        assert!(scene.tick(3_500));
        assert!(framed(&scene, &mut s, 3_500).0);
        let (moving, half) = framed(&scene, &mut s, 3_540);
        assert!(moving && half != awake);
        let (moving, idle) = framed(&scene, &mut s, 3_640);
        assert!(!moving && idle != half);
    }

    /// While a watched screen has no picture its ring turns; with the first
    /// picture the stage rests.
    #[test]
    fn voice_waiting_ring_turns_until_the_picture() {
        let mut scene = crowd(1280, 800, 2, 0);
        let screen = index(&scene, "Osoba 0", true);
        scene.media_action(Tile(screen));
        let mut s = Surface::new(1280, 800);
        let (moving, first) = framed(&scene, &mut s, 1_000);
        assert!(moving);
        let (moving, later) = framed(&scene, &mut s, 1_300);
        assert!(moving && later != first);
        feed(&mut scene);
        assert!(!framed(&scene, &mut s, 1_400).0);
    }

    /// "Watch" goes down on its edge under the finger, and up again.
    #[test]
    fn voice_watch_button_sinks_while_held() {
        let mut scene = crowd(1280, 800, 2, 0);
        let screen = index(&scene, "Osoba 0", true);
        let tiles = layout(&scene).tiles;
        let r = tiles.iter().find(|t| t.0 == screen).unwrap().1;
        let mut s = Surface::new(1280, 800);
        scene.event(Event::Move(r.x + 9, r.y + 9), 1_000);
        framed(&scene, &mut s, 1_000);
        let (moving, up) = framed(&scene, &mut s, 1_200);
        assert!(!moving);
        scene.event(Event::Down, 1_300);
        assert!(framed(&scene, &mut s, 1_300).0);
        let (moving, down) = framed(&scene, &mut s, 1_400);
        assert!(!moving && down != up);
        // Let go elsewhere, it comes back and nothing is watched.
        scene.event(Event::Move(2, 2), 1_500);
        assert!(framed(&scene, &mut s, 1_500).0);
        scene.event(Event::Up, 1_600);
        assert!(!framed(&scene, &mut s, 1_700).0);
        assert!(scene.voice.as_ref().unwrap().watching().is_none());
    }

    #[test]
    fn voice_enter_focuses_the_tile_with_the_keyboard() {
        let mut scene = crowd(1280, 800, 3, 0);
        let person = index(&scene, "Osoba 2", false);
        crate::accessibility::read_control(&mut scene, Tile(person));
        scene.event(Event::Key(Key::Enter), 0);
        let v = scene.voice.as_ref().unwrap();
        assert_eq!(v.focused(), Some(&v.tiles()[person]));
    }

    /// Inside an activity the activity has the stage and the people one row
    /// under it. A screen steps in front; the activity's tile takes it back.
    #[test]
    fn voice_activity_keeps_the_stage_until_a_screen_takes_it() {
        let mut scene = crowd(1280, 800, 3, 0);
        let person = index(&scene, "Osoba 1", false);
        scene.media_action(Tile(person));
        scene.shell.stage.activity = Some(StageActivity {
            key: "quiz-1".into(),
            install: "quiz".into(),
            name: "Quiz".into(),
        });
        scene.sync_stage_tiles();
        let n = scene.voice.as_ref().unwrap().tiles().len();
        let l = layout(&scene);
        let act = l.activity.unwrap();
        assert!(l.focus.is_none() && act.height == l.area.height - 100);
        assert!(
            l.tiles
                .iter()
                .all(|(_, r)| r.width == 150 && r.y > act.y + act.height as i32)
        );
        assert!(has(&scene, Tile(0)) && !has(&scene, Tile(person)));
        scene.media_action(Tile(0));
        let l = layout(&scene);
        assert!(l.activity.is_none() && l.focused == Some(0));
        assert!(l.tiles.iter().any(|(i, _)| *i == n) && has(&scene, Tile(n)));
        assert!(!has(&scene, Grid) && has(&scene, Unwatch));
        scene.media_action(Tile(n));
        assert!(layout(&scene).activity.is_some());
        // A new session takes the stage from a screen.
        scene.media_action(Tile(0));
        scene.shell.stage.activity.as_mut().unwrap().key = "quiz-2".into();
        scene.sync_stage_tiles();
        assert!(layout(&scene).activity.is_some());
        scene.media_action(Cinema);
        let l = layout(&scene);
        assert!(l.tiles.is_empty() && l.activity == Some(l.area));
    }

    #[test]
    #[ignore = "writes synthetic stage snapshots"]
    fn voice_stage_preview() {
        use std::io::Write;
        let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
        let save = |scene: &ChatScene, name: &str, w: u32, h: u32| {
            let mut s = Surface::new(w, h);
            scene.draw(&mut s);
            let path = dir.join(format!("stage-{name}-{w}.ppm"));
            let mut file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
            write!(file, "P6\n{w} {h}\n255\n").unwrap();
            for p in s.pixels().as_chunks::<4>().0 {
                file.write_all(&p[..3]).unwrap()
            }
        };
        for (w, h) in SIZES {
            let speaking = || Update::Speakers(1, vec!["Osoba 1".into()]);
            for people in [1, 4, 12] {
                let mut scene = crowd(w, h, people, people.min(4));
                scene.voice_update(speaking());
                feed(&mut scene);
                save(&scene, &format!("grid{people}"), w, h);
            }
            let mut scene = crowd(w, h, 7, 3);
            scene.voice_update(speaking());
            scene.media_action(Tile(index(&scene, "Osoba 0", true)));
            feed(&mut scene);
            scene.pointer = Some((w as i32 / 2, h as i32 / 3));
            save(&scene, "screen", w, h);
            scene.media_action(Strip);
            save(&scene, "hidden", w, h);
            scene.media_action(Strip);
            scene.media_action(ScreenFull);
            save(&scene, "full", w, h);
            scene.media_action(ScreenFull);
            scene.media_action(Tile(index(&scene, "Osoba 2", false)));
            feed(&mut scene);
            save(&scene, "person", w, h);
            scene.media_action(Grid);
            scene.shell.stage.activity = Some(StageActivity {
                key: "quiz".into(),
                install: "quiz".into(),
                name: "Quiz".into(),
            });
            scene.sync_stage_tiles();
            feed(&mut scene);
            save(&scene, "activity", w, h);
        }
    }
}
