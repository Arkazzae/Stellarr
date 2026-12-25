//! The stage in a window of its own, as the web's `voiceBar.popOut` opens
//! one, and a watched screen in a small window over the others, as the
//! web's `share.pictureInPicture` does. The scene says which windows it
//! wants in `windows`; the app opens and closes them to match.
//!
//! The stage's window is a second view of the same scene. While it is drawn
//! or takes input, its size, pointer, keyboard ring and open stage stand in
//! for the main window's, which wait in `Popout`; see `with_popout`. The
//! main window then holds the room, as with the stage closed.
use super::*;
use crate::accessibility::{Item, Snapshot};
use stellarr_ui::icons::draw as icon;

/// The web's call window: `popup,width=1100,height=760`.
pub const POPOUT_SIZE: (u32, u32) = (1100, 760);
/// A picture in picture starts at 16:9, as a browser's does.
pub const PIP_SIZE: (u32, u32) = (400, 225);
/// The smallest one.
pub const PIP_LEAST: (u32, u32) = (160, 90);
/// How far in from its edge an undecorated window resizes, for a mouse and
/// for a finger.
const EDGE: i32 = 6;
const EDGE_TOUCH: i32 = 24;
const VEIL: Color = Color::rgba(9, 9, 11, 191);
const VEIL_HOT: Color = Color::rgba(9, 9, 11, 232);
const ON_VEIL: Color = rgb(244, 244, 245);

pub(crate) struct Popout {
    geometry: Geometry,
    media_open: bool,
    /// The call's panels over the stage: each window has its own.
    share_warning: bool,
    media_focus: Option<Control>,
    pointer: Option<(i32, i32)>,
    press: Option<Control>,
    focus: Focus<Control>,
    field_menu: crate::field_menu::FieldMenu,
    /// What scrolls on in it by itself.
    smooth: crate::smooth::Smooth,
    /// Its view is the scene's, and the main window's waits here.
    pub(crate) active: bool,
    /// Asked to come to the front.
    pub(crate) raise: bool,
    /// Asked to close, once its view is put back.
    pub(crate) closing: bool,
    /// The main window's layout is due once its view is back.
    pub(crate) relayout: bool,
    /// The settings were asked for here. They open in the main window.
    pub(crate) settings: bool,
    /// So was the server's invite.
    pub(crate) invite: bool,
    /// And the server's sounds.
    pub(crate) sounds: bool,
}

impl Popout {
    fn new(w: u32, h: u32) -> Self {
        Self {
            geometry: Geometry::alone(w, h),
            media_open: true,
            share_warning: false,
            media_focus: None,
            pointer: None,
            press: None,
            focus: Focus::default(),
            field_menu: Default::default(),
            smooth: Default::default(),
            active: false,
            raise: true,
            closing: false,
            relayout: false,
            settings: false,
            invite: false,
            sounds: false,
        }
    }
    /// The stage and its panels close, as an error closes them in the
    /// main window.
    pub(crate) fn shut(&mut self) {
        self.media_open = false;
        self.share_warning = false;
        self.media_focus = None;
        self.press = None;
    }
}

#[derive(Default)]
pub(crate) struct PipView {
    pointer: Option<(i32, i32)>,
    /// Where a press began.
    pressed: Option<(i32, i32)>,
    /// A finger's tap brought the close button, which a mouse has while it is
    /// over the picture.
    tapped: bool,
    w: u32,
    h: u32,
}

/// The windows the scene wants besides the main one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Windows {
    /// The stage's own window.
    pub popout: bool,
    /// Bring the stage's window to the front.
    pub raise: bool,
    /// Bring the main window to the front.
    pub front: bool,
    /// A screen over the other windows, by its title.
    pub pip: Option<String>,
}

/// An edge or a corner of the picture-in-picture window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    North,
    South,
    East,
    West,
    NorthEast,
    NorthWest,
    SouthEast,
    SouthWest,
}

/// What the picture-in-picture window does with an input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PipInput {
    Nothing,
    Redraw,
    /// The window follows the pointer.
    Move,
    Resize(Edge),
}

/// The close button over the picture.
fn pip_close(w: u32) -> Rect {
    Rect::new(w as i32 - 40, 8, 32, 32)
}

fn edge(x: i32, y: i32, w: u32, h: u32, reach: i32) -> Option<Edge> {
    let (n, s) = (y < reach, y >= h as i32 - reach);
    let (west, east) = (x < reach, x >= w as i32 - reach);
    Some(match (n, s, west, east) {
        (true, _, true, _) => Edge::NorthWest,
        (true, _, _, true) => Edge::NorthEast,
        (_, true, true, _) => Edge::SouthWest,
        (_, true, _, true) => Edge::SouthEast,
        (true, ..) => Edge::North,
        (_, true, ..) => Edge::South,
        (_, _, true, _) => Edge::West,
        (_, _, _, true) => Edge::East,
        _ => return None,
    })
}

impl ChatScene {
    pub(crate) fn popped(&self) -> bool {
        self.shell.popout.is_some()
    }
    /// The stage's window is the one drawn or taking input.
    pub(crate) fn in_popout(&self) -> bool {
        self.shell.popout.as_ref().is_some_and(|p| p.active)
    }
    /// The stage is in its own window, and this is the main one.
    pub(crate) fn parked(&self) -> bool {
        self.shell.popout.as_ref().is_some_and(|p| !p.active)
    }
    /// The stage shows, in this window or in its own.
    pub(crate) fn stage_anywhere(&self) -> bool {
        self.stage_shown()
            || self
                .shell
                .popout
                .as_ref()
                .is_some_and(|p| !p.active && p.media_open)
    }
    /// Runs `f` with the stage's window in use. None without one.
    pub fn with_popout<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> Option<R> {
        match &self.shell.popout {
            None => return None,
            Some(p) if p.active => return Some(f(self)),
            Some(_) => {}
        }
        self.swap_views();
        let result = f(self);
        self.swap_views();
        let p = self.shell.popout.as_mut()?;
        let (closing, relayout) = (p.closing, std::mem::take(&mut p.relayout));
        let settings = std::mem::take(&mut p.settings);
        let invite = std::mem::take(&mut p.invite);
        let sounds = std::mem::take(&mut p.sounds);
        if closing {
            self.finish_close();
        }
        if relayout {
            self.relayout();
        }
        if settings {
            self.more_settings();
            self.shell.front = true;
        }
        if invite {
            self.invite_from_call();
            self.shell.front = true;
        }
        if sounds {
            self.manage_sounds();
            self.shell.front = true;
        }
        Some(result)
    }
    fn swap_views(&mut self) {
        let Some(p) = self.shell.popout.as_mut() else {
            return;
        };
        p.active = !p.active;
        std::mem::swap(&mut self.geometry, &mut p.geometry);
        std::mem::swap(&mut self.pointer, &mut p.pointer);
        std::mem::swap(&mut self.voice_press, &mut p.press);
        std::mem::swap(&mut self.focus, &mut p.focus);
        std::mem::swap(&mut self.shell.media_open, &mut p.media_open);
        std::mem::swap(&mut self.shell.share_warning, &mut p.share_warning);
        std::mem::swap(&mut self.shell.media_focus, &mut p.media_focus);
        std::mem::swap(&mut self.field_menu, &mut p.field_menu);
        std::mem::swap(&mut self.smooth, &mut p.smooth);
    }
    /// While the stage has its own window, the call's panels open there,
    /// and it comes to the front. False when there is no such window.
    pub(crate) fn in_stage_window(&mut self, f: impl FnOnce(&mut Self)) -> bool {
        if !self.parked() {
            return false;
        }
        if let Some(p) = self.shell.popout.as_mut() {
            p.raise = true;
        }
        self.with_popout(f);
        true
    }
    /// A channel call's stage can have its own window, as on the web. A
    /// direct call's stays, and so does one an activity holds, which draws
    /// itself into the main window.
    pub(super) fn can_pop_out(&self) -> bool {
        !self.popped()
            && self.stage_panel()
            && self.shell.stage.activity.is_none()
            && self
                .voice
                .as_ref()
                .is_some_and(|v| v.connected && v.current.is_some() && v.direct().is_none())
    }
    /// Moves the stage into a window of its own.
    pub(super) fn pop_out(&mut self) {
        if !self.can_pop_out() {
            return;
        }
        self.shell.stage_full = false;
        self.shell.stage.screen_full = false;
        self.shell.media_focus = None;
        self.shell.pop.menu = None;
        self.drop_tile_menu();
        let (w, h) = POPOUT_SIZE;
        self.shell.popout = Some(Popout::new(w, h));
        self.shell.media_open = false;
        self.voice_press = None;
        self.sync_stage_tiles();
        self.settle_call_view();
    }
    fn drop_tile_menu(&mut self) {
        if self
            .shell
            .menu
            .as_ref()
            .is_some_and(|m| m.origin == crate::roster::Origin::Tile)
        {
            self.shell.menu = None;
        }
    }
    /// The stage's window closes. While the call goes on the stage comes
    /// back to the main window.
    fn finish_close(&mut self) {
        let Some(p) = self.shell.popout.take() else {
            return;
        };
        let live = self
            .voice
            .as_ref()
            .is_some_and(|v| v.connected && v.current.is_some());
        self.shell.media_open |= p.media_open && live;
        // A share waiting for its confirmation there is let go.
        if p.share_warning
            && let Some(v) = self.voice.as_mut()
        {
            v.cancel_share();
        }
        self.shell.stage_full = false;
        self.shell.stage.screen_full = false;
        self.shell.media_focus = None;
        if self.shell.pop.popout {
            self.shell.pop.menu = None;
            self.shell.pop.popout = false;
        }
        self.drop_tile_menu();
        self.sync_stage_tiles();
        self.settle_call_view();
        // An activity that took the stage back shows in its slot at once.
        self.place_activity();
    }
    /// The call it held gave way to another, which starts in the room.
    pub(crate) fn drop_popout(&mut self) {
        if let Some(p) = self.shell.popout.as_mut() {
            p.shut();
            self.finish_close();
        }
    }
    /// Its window holds the stage while the channel call goes on, into
    /// another room as well, with the stage open and no activity on it.
    fn settle_popout(&mut self) {
        let Some(p) = &self.shell.popout else { return };
        let keep = p.media_open
            && self.shell.stage.activity.is_none()
            && self
                .voice
                .as_ref()
                .is_some_and(|v| v.current.is_some() && v.direct().is_none());
        if !p.active && !keep {
            self.finish_close();
        }
    }
    /// The windows wanted besides the main one, checked once per turn.
    pub fn windows(&mut self) -> Windows {
        self.settle_popout();
        let raise = self
            .shell
            .popout
            .as_mut()
            .is_some_and(|p| std::mem::take(&mut p.raise));
        let pip = self.voice.as_ref().and_then(|v| {
            let t = v.pinned()?;
            Some(format!(
                "{} · {}",
                web!("share.pictureInPicture"),
                self.tile_name(v, t)
            ))
        });
        Windows {
            popout: self.popped(),
            raise,
            front: std::mem::take(&mut self.shell.front),
            pip,
        }
    }

    pub fn popout_resize(&mut self, w: u32, h: u32) {
        let (w, h) = (w.max(320), h.max(300));
        self.with_popout(|c| {
            if (c.geometry.w, c.geometry.h) != (w, h) {
                c.geometry = Geometry::alone(w, h);
                c.field_menu.close();
            }
            c.sync_stage_tiles();
        });
    }
    /// An input in the stage's window: its member menu, the call's keys and
    /// its question, then the stage, as the main window's reach them.
    pub fn popout_event(&mut self, event: Event, now: u64) -> bool {
        self.with_popout(|c| {
            let event = c.far_in_words(event);
            c.clicks.hear(&event, now);
            match c.field_menu_event(&event, now) {
                Some(redraw) => {
                    c.clicks.forget();
                    redraw
                }
                None => c.popout_input(event, now),
            }
        })
        .unwrap_or(false)
    }
    /// The same, past the menu of a field.
    pub(crate) fn popout_input(&mut self, event: Event, now: u64) -> bool {
        match event {
            Event::Wheel(delta) => return self.wheel(delta, false, now),
            Event::WheelPage(pages) => return self.wheel_page(pages, now),
            Event::Fling { at, velocity } => return self.fling(at, velocity, now),
            _ => {}
        }
        if matches!(event, Event::Down | Event::Secondary) {
            self.hush_titles(matches!(event, Event::Down))
        }
        let redraw = self.call_key(&event)
            || self.pointer_event(&event)
            || self.menu_event(&event)
            || self.voice_event(&event)
            || self.bar_event(&event)
            || self.call_view_event(&event, now)
            || matches!(event, Event::Leave);
        self.unhush_titles(matches!(event, Event::Up | Event::Leave | Event::Blur));
        redraw
    }
    pub fn draw_popout(&mut self, s: &mut Surface) {
        self.with_popout(|c| {
            s.with_palette(c.appearance.colors, |s| {
                s.clear(ROOM);
                c.paint_call_view(s);
                c.paint_share_question(s);
                c.paint_menu(s);
                c.paint_field_menu(s);
            })
        });
    }
    pub fn popout_cursor(&mut self) -> Cursor {
        self.with_popout(|c| match c.field_menu_cursor().or_else(|| c.pop_cursor()) {
            Some(cursor) => cursor,
            None if c.call_hit().is_some() => Cursor::Pointer,
            None => Cursor::Default,
        })
        .unwrap_or(Cursor::Default)
    }
    /// Whether the stage's window is hidden, and its scale.
    pub fn popout_visibility(&mut self, hidden: bool, scale: f64) {
        self.with_popout(|c| c.stage_visibility(hidden, scale));
    }
    /// The stage's window goes full screen for the stage or a screen on it.
    pub fn popout_fullscreen(&mut self) -> bool {
        self.with_popout(|c| c.stage_fullscreen()).unwrap_or(false)
    }
    /// When the stage's window next changes on its own: at once while it
    /// scrolls on, else its clock, its controls going idle, an ended stream's
    /// note.
    pub fn popout_deadline(&self) -> Option<u64> {
        if self.popout_scrolls() {
            return Some(0);
        }
        self.parked().then(|| self.stage_deadline()).flatten()
    }
    fn popout_scrolls(&self) -> bool {
        let p = self.shell.popout.as_ref().filter(|_| self.parked());
        p.is_some_and(|p| p.smooth.runs())
    }
    /// Moves what scrolls on there to `now`; true when anything did.
    pub(crate) fn popout_tick(&mut self, now: u64) -> bool {
        self.popout_scrolls() && self.with_popout(|c| c.smooth_tick(now)).is_some()
    }
    /// The stage's window was closed; the stage comes back.
    pub fn popout_closed(&mut self) {
        if let Some(p) = self.shell.popout.as_mut() {
            p.closing = true;
        }
        self.settle_closing();
    }
    fn settle_closing(&mut self) {
        if self
            .shell
            .popout
            .as_ref()
            .is_some_and(|p| p.closing && !p.active)
        {
            self.finish_close();
        }
    }
    pub fn popout_snapshot(&mut self, scale: f64) -> Snapshot {
        self.with_popout(|c| Snapshot::new(scale, None, Some(&*c)))
            .unwrap_or_else(|| Snapshot::new(scale, None, None))
    }
    pub fn popout_focus_item(&mut self, item: &Item) -> bool {
        self.with_popout(|c| item.focus(None, Some(c)))
            .unwrap_or(false)
    }

    pub fn pip_resize(&mut self, w: u32, h: u32) {
        (self.shell.pip.w, self.shell.pip.h) = (w, h);
    }
    /// The pinned screen, contained and never cropped, with its close
    /// button while the pointer is over it.
    pub fn draw_pip(&self, s: &mut Surface) {
        s.with_palette(self.appearance.colors, |s| {
            s.clear(CANVAS);
            let (w, h) = (s.width(), s.height());
            let Some(v) = self.voice.as_ref() else { return };
            let Some(t) = v.pinned() else { return };
            if let Some(p) = v.frame(t) {
                let all = Rect::new(0, 0, w, h);
                super::video(s, all, p, stellarr_ui::paint::Fit::Contain, 0);
            } else {
                icon(
                    s,
                    "screencast",
                    w as i32 / 2 - 10,
                    h as i32 / 2 - 10,
                    20,
                    DIM,
                );
            }
            let pip = &self.shell.pip;
            if pip.pointer.is_some() || pip.tapped {
                let b = pip_close(w);
                let hot = pip.pointer.is_some_and(|(x, y)| b.contains(x, y));
                s.rounded(b, 8, if hot { VEIL_HOT } else { VEIL });
                icon(s, "x", b.x + 8, b.y + 8, 16, ON_VEIL);
            }
        })
    }
    pub fn pip_event(&mut self, event: Event) -> PipInput {
        let finger = self.shell.finger;
        let pip = &mut self.shell.pip;
        let (w, h) = (pip.w, pip.h);
        let closes = |p: Option<(i32, i32)>| p.is_some_and(|(x, y)| pip_close(w).contains(x, y));
        match event {
            Event::Move(x, y) => {
                let was = pip.pointer.replace((x, y));
                if finger {
                    // It goes on, so it is no tap.
                    pip.pressed = None;
                } else {
                    pip.tapped = false;
                }
                let hot = |p: Option<(i32, i32)>| p.map(|(x, y)| pip_close(w).contains(x, y));
                if hot(was) != hot(Some((x, y))) {
                    PipInput::Redraw
                } else {
                    PipInput::Nothing
                }
            }
            Event::Leave | Event::Blur => {
                pip.pressed = None;
                if pip.pointer.take().is_some() {
                    PipInput::Redraw
                } else {
                    PipInput::Nothing
                }
            }
            Event::Down => {
                let Some((x, y)) = pip.pointer else {
                    return PipInput::Nothing;
                };
                pip.pressed = pip.pointer;
                if closes(pip.pointer) && (pip.tapped || !finger) {
                    return PipInput::Nothing;
                }
                let reach = if finger { EDGE_TOUCH } else { EDGE };
                edge(x, y, w, h, reach).map_or(PipInput::Move, PipInput::Resize)
            }
            // The button closes it where a press of it ends. A finger's tap
            // brings the button, and another beside it takes it away.
            Event::Up => {
                let from = pip.pressed.take();
                if closes(from) && closes(pip.pointer) && (pip.tapped || !finger) {
                    self.unpin();
                    PipInput::Redraw
                } else if finger && from.is_some() {
                    pip.tapped = !pip.tapped;
                    PipInput::Redraw
                } else {
                    PipInput::Nothing
                }
            }
            Event::Key(Key::Escape) => {
                self.unpin();
                PipInput::Redraw
            }
            _ => PipInput::Nothing,
        }
    }
    /// The edge under the pointer, for its resize cursor.
    pub fn pip_edge(&self) -> Option<Edge> {
        let pip = &self.shell.pip;
        let (x, y) = pip.pointer?;
        edge(x, y, pip.w, pip.h, EDGE)
    }
    pub fn pip_hot(&self) -> bool {
        let pip = &self.shell.pip;
        pip.pointer
            .is_some_and(|(x, y)| pip_close(pip.w).contains(x, y))
    }
    /// The picture-in-picture window was closed.
    pub fn pip_closed(&mut self) {
        self.unpin();
    }
    fn unpin(&mut self) {
        let pip = &mut self.shell.pip;
        (pip.pointer, pip.pressed, pip.tapped) = (None, None, false);
        if let Some(v) = self.voice.as_mut() {
            v.pin(None)
        }
    }
    /// The pinned screen, for tests.
    #[cfg(test)]
    fn pinned_seat(&self) -> Option<stellarr_client::voice::Tile> {
        self.voice.as_ref()?.pinned().cloned()
    }
}

/// A call for the app's stage benchmark and for tests.
#[cfg(any(test, feature = "fixtures"))]
impl ChatScene {
    /// A channel call of `people` with their cameras on, the stage open and
    /// the first person's screen focused, fed with synthetic pictures.
    /// `out` pops the stage out and `pin` pins the screen.
    pub fn call_fixture(w: u32, h: u32, people: usize, out: bool, pin: bool) -> Self {
        use stellarr_client::voice::{Update, fixture};
        let mut scene = ChatScene::new(w, h, 12);
        scene.voice = Some(fixture());
        scene.activate(Voice(0));
        scene.voice_update(Update::Connected(1));
        if let Some(v) = scene.voice.as_mut() {
            v.fixture_crowd(people, people.min(8));
        }
        scene.media_action(Media);
        scene.fixture_pictures(0);
        let screen = scene
            .voice
            .as_ref()
            .and_then(|v| v.tiles().iter().position(|t| t.screen));
        if let Some(i) = screen {
            scene.media_action(Tile(i));
            scene.fixture_pictures(0);
        }
        if out {
            scene.media_action(PopOut);
            scene.popout_resize(POPOUT_SIZE.0, POPOUT_SIZE.1);
        }
        if pin {
            if out {
                scene.with_popout(|c| c.media_action(Pip));
            } else {
                scene.media_action(Pip);
            }
        }
        scene
    }
    /// Gives every picture of the call a new 1080p frame, as a full-size
    /// camera or screen would: each a picture of its own, to be uploaded,
    /// one of four patterns that `n` turns through.
    pub fn fixture_pictures(&mut self, n: u64) {
        use std::sync::{Arc, OnceLock};
        use stellarr_client::voice::Picture;
        static MADE: OnceLock<Vec<Arc<Picture>>> = OnceLock::new();
        let made = MADE.get_or_init(|| {
            (0..4)
                .map(|k| {
                    super::fixture_picture(1920, 1080, |frame| {
                        frame.clear(rgb(22, 31, 53));
                        frame.rounded(Rect::new(240 + k * 160, 180, 960, 720), 48, LILAC);
                        // Lines a pixel wide, as the text of a shared screen.
                        for i in 0..48 {
                            frame.fill(Rect::new(80 + i * 3, 120, 1, 840), rgb(240, 240, 240));
                        }
                    })
                })
                .collect()
        });
        let Some(tracks) = self.voice.as_ref().map(|v| v.sources.clone()) else {
            return;
        };
        for (i, track) in tracks.into_iter().enumerate() {
            let base = &made[(n as usize + i) % made.len()];
            let data = base.data().clone();
            // One stream for each track, as each has its decoder.
            let stream = u64::MAX - i as u64;
            let Some(picture) = Picture::new(base.width(), base.height(), data, stream) else {
                continue;
            };
            self.voice_update(stellarr_client::voice::Update::Picture(
                1,
                track,
                Arc::new(picture),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::voice::{Update, fixture};

    /// In a room wide enough for the bar's right end.
    fn call(people: usize) -> ChatScene {
        let mut scene = ChatScene::new(1600, 900, 12);
        scene.voice = Some(fixture());
        scene.activate(Voice(0));
        scene.voice_update(Update::Connected(1));
        scene.voice.as_mut().unwrap().fixture_crowd(people, people);
        scene.media_action(Media);
        scene
    }
    fn has(scene: &ChatScene, c: Control) -> Option<Rect> {
        scene
            .media_buttons()
            .into_iter()
            .find(|b| b.0 == c)
            .map(|b| b.1)
    }
    fn feed(scene: &mut ChatScene) {
        scene.fixture_pictures(0);
    }

    #[test]
    fn voice_popout_holds_the_stage_and_gives_it_back() {
        let mut scene = call(4);
        // At the bar's right end after full screen, as the web's bar has it.
        let full = has(&scene, FullStage).unwrap();
        let out = has(&scene, PopOut).unwrap();
        assert!(full.x < out.x && out.y == full.y);
        scene.media_action(PopOut);
        let wanted = scene.windows();
        assert!(wanted.popout && wanted.raise && wanted.pip.is_none());
        assert!(!scene.windows().raise);
        // The main window holds the room; the stage is in its own window,
        // laid out at the web's size, with no button to pop out again.
        assert!(!scene.stage_panel() && !scene.stage_fullscreen());
        assert!(scene.stage_anywhere());
        let (w, h) = POPOUT_SIZE;
        let inside = scene
            .with_popout(|c| {
                assert!(c.stage_panel() && c.in_popout());
                assert!(has(c, PopOut).is_none() && has(c, FullStage).is_some());
                c.stage_rect()
            })
            .unwrap();
        assert_eq!(inside, Rect::new(0, 0, w, h));
        // Each window has its own pointer.
        assert!(scene.popout_event(Event::Move(400, 300), 0));
        assert_eq!(scene.pointer, None);
        scene.event(Event::Move(10, 10), 0);
        assert_eq!(scene.with_popout(|c| c.pointer).unwrap(), Some((400, 300)));
        // Full screen is the stage window's.
        scene.with_popout(|c| c.media_action(FullStage));
        assert!(scene.popout_fullscreen() && !scene.stage_fullscreen());
        scene.popout_event(Event::Key(Key::Escape), 0);
        assert!(!scene.popout_fullscreen() && scene.windows().popout);
        // The main window's way to the stage brings its window forward.
        scene.media_action(Media);
        assert!(scene.windows().raise && !scene.stage_panel());
        // Escape there closes nothing of the call. Its close or the window's
        // own gives it back.
        scene.popout_event(Event::Key(Key::Escape), 0);
        assert!(scene.windows().popout && !scene.stage_panel());
        scene.with_popout(|c| c.media_action(Media));
        assert!(!scene.windows().popout && scene.stage_panel());
        scene.media_action(PopOut);
        scene.popout_closed();
        assert!(!scene.popped() && scene.stage_panel());
        // Leaving the call there closes it, with no stage to give back.
        scene.media_action(PopOut);
        scene.with_popout(|c| c.leave_voice());
        assert!(!scene.windows().popout && !scene.stage_panel());
    }

    #[test]
    fn voice_popout_waits_out_activities_and_direct_calls() {
        let mut scene = call(2);
        scene.media_action(PopOut);
        assert!(scene.windows().popout);
        // An activity takes the stage in the main window, as it draws there.
        scene.shell.stage.activity = Some(StageActivity {
            key: "a".into(),
            install: "quiz".into(),
            name: "Quiz".into(),
        });
        assert!(!scene.windows().popout && scene.stage_panel());
        assert!(has(&scene, PopOut).is_none());
        scene.shell.stage.activity = None;
        // A call that ends takes the window with it. The main window stays at
        // its channel, and the dock says why.
        scene.media_action(PopOut);
        scene.voice_update(Update::Failed(1, "lost"));
        assert!(!scene.windows().popout && !scene.stage_shown());
        assert!(scene.dock_height() > 0);
        // A direct call has no window of its own, as on the web.
        let dm = crate::social::in_call(1600, 900);
        assert!(dm.stage_panel() && has(&dm, PopOut).is_none());
    }

    #[test]
    fn voice_popout_takes_the_call_panels_opened_from_the_main_window() {
        let mut scene = call(3);
        scene.media_action(PopOut);
        scene.windows();
        // Never the stage in both windows.
        let one_stage = |s: &mut ChatScene| {
            assert!(!s.stage_panel(), "the main window holds the room");
            assert!(!s.shell.media_open);
        };
        // The dock's screen button asks there, and brings the window up.
        scene.call_action(super::Call::Screen);
        one_stage(&mut scene);
        assert!(scene.windows().raise);
        assert!(scene.with_popout(|c| c.shell.share_warning).unwrap());
        // The stage shows on under the question.
        assert!(scene.stage_anywhere());
        // Closing that window lets the question go; the stage comes back.
        scene.popout_closed();
        assert!(!scene.shell.share_warning && scene.stage_panel());
        // The camera's key and the dock's button turn it on where they are.
        scene.media_action(PopOut);
        scene.windows();
        scene.event(Event::Key(Key::VoiceCommand(2)), 0);
        one_stage(&mut scene);
        assert!(scene.voice.as_ref().unwrap().camera());
        scene.call_action(super::Call::Camera);
        assert!(!scene.voice.as_ref().unwrap().camera());
        scene.call_action(super::Call::Camera);
        assert!(!scene.windows().raise);
        // The settings asked for there open in the main window, which comes
        // to the front, and the stage stays in its own.
        scene.with_popout(|c| c.call_action(super::Call::Footer));
        one_stage(&mut scene);
        assert!(scene.appearance.open && scene.windows().front);
        scene.event(Event::Key(Key::Escape), 0);
        one_stage(&mut scene);
        assert!(!scene.appearance.open && !scene.windows().front);
        assert!(scene.stage_anywhere() && scene.windows().popout);
        // Another call closes it, and starts in the room.
        scene.join_voice(1);
        assert!(!scene.windows().popout && scene.stage_panel());
        assert_eq!(scene.voice.as_ref().unwrap().current, Some(1));
    }

    #[test]
    fn voice_popout_menus_stay_in_their_window() {
        let mut scene = call(3);
        scene.media_action(PopOut);
        scene.popout_resize(900, 700);
        // A panel opened from the stage window's bar hangs there only.
        let trigger = scene
            .with_popout(|c| has(c, Call(super::Call::Menu(super::Menu::Mic))))
            .flatten();
        if let Some(b) = trigger {
            let (x, y) = (b.x + 4, b.y + 4);
            scene.popout_event(Event::Move(x, y), 0);
            scene.popout_event(Event::Down, 0);
            scene.popout_event(Event::Up, 0);
            assert!(scene.shell.pop.menu.is_some() && scene.shell.pop.popout);
            assert!(scene.with_popout(|c| c.pop_layout().is_some()).unwrap());
            assert!(scene.pop_layout().is_none());
        }
        // A main window whose layout was asked for from there catches up
        // once its own view is back.
        let rail = scene.geometry.rail;
        scene.with_popout(|c| c.relayout());
        assert_eq!(scene.geometry.w, 1600);
        assert_eq!(scene.geometry.rail.width, rail.width);
    }

    /// As in the main window, by the frames of its own, and what a finger
    /// swiped runs on.
    #[test]
    fn voice_popout_eases_a_notch_of_the_wheel() {
        crate::smooth_scrolling(true);
        let mut scene = call(12);
        scene.media_action(PopOut);
        scene.popout_resize(420, 400);
        let stage = |scene: &mut ChatScene| {
            let scrolled = scene.with_popout(|c| c.stage_scrolled());
            scrolled.flatten().unwrap()
        };
        let (port, tall, at) = stage(&mut scene);
        assert!(at == 0 && tall - port.height as i32 > 120);
        let over = (port.x + 40, port.y + 40);
        scene.popout_event(Event::Move(over.0, over.1), 0);
        assert!(scene.popout_event(Event::Wheel(100), 1000));
        assert_eq!(stage(&mut scene).2, 0);
        // Its window is asked for one frame after another until it is there.
        assert_eq!(scene.popout_deadline(), Some(0));
        assert!(scene.advance(1050).stage);
        let on_its_way = stage(&mut scene).2;
        assert!(on_its_way > 0 && on_its_way < 100);
        assert!(scene.advance(1300).stage);
        assert_eq!(stage(&mut scene).2, 100);
        assert_ne!(scene.popout_deadline(), Some(0));
        let velocity = -900.;
        scene.popout_event(Event::Fling { at: over, velocity }, 2000);
        assert!(scene.with_popout(|c| c.flung()).unwrap() && !scene.flung());
        scene.advance(2100);
        assert!(stage(&mut scene).2 < 100);
        crate::smooth_scrolling(false);
    }

    fn key(k: Key) -> Event {
        Event::Key(k)
    }
    /// What the main window has open holds back the keys pressed in it, and
    /// none of those pressed over the stage. The web's second page knows
    /// nothing of the first one's.
    #[test]
    fn voice_popout_has_its_keys_whatever_the_main_window_has_open() {
        let mut scene = call(3);
        scene.media_action(PopOut);
        let muted = |s: &ChatScene| s.voice.as_ref().unwrap().muted;
        assert!(!muted(&scene), "a call begins with the microphone open");
        // The calls' keys are nobody's: they work over the conversations and
        // in both windows alike.
        scene.social.open = true;
        for on in [true, false] {
            scene.event(key(Key::VoiceCommand(0)), 0);
            assert_eq!(muted(&scene), on);
        }
        for on in [true, false] {
            scene.popout_event(key(Key::VoiceCommand(0)), 0);
            assert_eq!(muted(&scene), on);
        }
        for on in [true, false] {
            scene.event(key(Key::VoiceCommand(2)), 0);
            assert_eq!(scene.voice.as_ref().unwrap().camera(), on);
        }
        scene.popout_event(key(Key::VoiceCommand(2)), 0);
        assert!(scene.voice.as_ref().unwrap().camera());
        scene.social.open = false;
        // Nor does the search of an emoji there take what is typed here.
        scene.activate(Emoji);
        assert!(scene.typing() && scene.ime_position().is_some());
        let there = scene.with_popout(|c| (c.typing(), c.ime_position()));
        assert_eq!(there, Some((false, None)));
        // A card over the messages keeps no key from the call.
        scene.voice.as_mut().unwrap().toggle_talk_mode();
        scene.show_card(1);
        assert!(scene.shell.card.is_some() && !scene.block_talk());
        let held = |s: &ChatScene| s.voice.as_ref().unwrap().held;
        scene.event(key(Key::Talk(true)), 0);
        assert!(held(&scene));
        scene.event(key(Key::Talk(false)), 0);
        assert!(!held(&scene) && scene.shell.card.is_some());
    }

    /// A panel open in one window leaves the other its keys and its own
    /// button of the same panel.
    #[test]
    fn voice_popout_keeps_its_keys_beside_a_panel_of_the_main_window() {
        use super::Call as Part;
        let mic = Part::Menu(super::Menu::Mic);
        let mut scene = call(3);
        scene.media_action(PopOut);
        scene.with_popout(|c| c.media_action(FullStage));
        scene.call_action(mic);
        assert!(scene.pop_layout().is_some());
        // Tab walks the stage, and Escape leaves its full screen.
        scene.popout_event(Event::Tab { reverse: false }, 0);
        assert!(
            scene
                .with_popout(|c| c.shell.media_focus)
                .unwrap()
                .is_some()
        );
        scene.popout_event(key(Key::Escape), 0);
        assert!(!scene.popout_fullscreen());
        assert!(scene.pop_layout().is_some(), "the dock's panel stays");
        // The first press on the bar's arrow opens it there.
        scene.with_popout(|c| c.call_action(mic));
        assert!(scene.with_popout(|c| c.pop_layout().is_some()).unwrap());
        assert!(scene.pop_layout().is_none());
        // And one on the dock's arrow brings it back.
        scene.call_action(mic);
        assert!(scene.pop_layout().is_some());
        scene.event(key(Key::Escape), 0);
        assert!(scene.pop_here().is_none() && scene.windows().popout);
    }

    /// What the pointer lit in the window goes out as it leaves.
    #[test]
    fn voice_popout_puts_out_what_the_pointer_left() {
        let mut scene = call(3);
        scene.media_action(PopOut);
        let r = scene.with_popout(|c| has(c, Hangup)).flatten().unwrap();
        let mut s = Surface::recorder(POPOUT_SIZE.0, POPOUT_SIZE.1);
        let mut shown = |scene: &mut ChatScene| {
            s.reset();
            scene.draw_popout(&mut s);
            s.commands().to_vec()
        };
        let dark = shown(&mut scene);
        assert!(scene.popout_event(Event::Move(r.x + 9, r.y + 9), 0));
        assert!(shown(&mut scene) != dark);
        assert!(scene.popout_event(Event::Leave, 0));
        assert!(shown(&mut scene) == dark);
    }

    /// A reader finds the stage in its window, and may press what stands
    /// there, under a question or a sheet the main window has open.
    #[test]
    fn voice_popout_reads_its_stage_whatever_the_main_window_has_open() {
        use crate::accessibility::Target;
        type Open = fn(&mut ChatScene);
        let opens: [(&str, Open); 2] = [
            ("question", |s| {
                s.media_action(PopOut);
                let own = s.room().messages.iter().position(|m| m.own());
                s.ask_delete(own.unwrap());
                assert!(s.entries.deleting.is_some());
            }),
            ("sheet", |s| {
                let names = vec!["Ognisko".into()];
                let voice = s.voice.take();
                *s = ChatScene::connected(1600, 900, "S".into(), "QA".into(), names);
                s.voice = voice;
                s.media_action(Media);
                s.media_action(PopOut);
                s.composer_permissions(vec!["administrator".into()]);
                s.manage_sounds();
                assert!(s.server_sheet_in_front());
            }),
        ];
        for (name, open) in opens {
            let mut scene = call(3);
            open(&mut scene);
            let main = Snapshot::new(1., None, Some(&scene));
            let there = scene.popout_snapshot(1.);
            let find = |tree: &Snapshot, c: Control| {
                let stops = tree.items.iter().map(Item::target);
                let at = Target::Shell(c);
                stops.enumerate().find(|(_, t)| **t == at).map(|s| s.0)
            };
            assert_eq!(find(&main, FullStage), None, "{name}");
            let at = find(&there, FullStage).expect(name);
            assert!(scene.popout_focus_item(&there.items[at]), "{name}");
            let on = scene.with_popout(|c| c.shell.media_focus);
            assert_eq!(on, Some(Some(FullStage)), "{name}");
        }
    }

    #[test]
    fn a_finger_brings_the_close_button_and_takes_hold_further_in() {
        let mut scene = ChatScene::call_fixture(1280, 800, 3, false, true);
        let (w, h) = PIP_SIZE;
        scene.pip_resize(w, h);
        scene.pointed_by_finger(true);
        let tap = |scene: &mut ChatScene, (x, y)| {
            for e in [Event::Move(x, y), Event::Down, Event::Up, Event::Leave] {
                scene.pip_event(e);
            }
            (scene.windows().pip.is_some(), scene.shell.pip.tapped)
        };
        let button = (pip_close(w).x + 4, pip_close(w).y + 4);
        // Nobody closes it by a button that does not show.
        assert_eq!(tap(&mut scene, button), (true, true));
        assert_eq!(tap(&mut scene, (200, 110)), (true, false));
        // One that carries the window stays over the same place in it.
        scene.pip_event(Event::Move(200, 110));
        assert_eq!(scene.pip_event(Event::Down), PipInput::Move);
        for e in [Event::Move(200, 110), Event::Up, Event::Leave] {
            scene.pip_event(e);
        }
        assert!(!scene.shell.pip.tapped);
        // Its edges are wider than a mouse's.
        for (finger, takes) in [
            (true, PipInput::Resize(Edge::East)),
            (false, PipInput::Move),
        ] {
            scene.pointed_by_finger(finger);
            scene.pip_event(Event::Move(w as i32 - 20, 110));
            assert_eq!(scene.pip_event(Event::Down), takes);
        }
        scene.pointed_by_finger(true);
        assert_eq!(tap(&mut scene, (200, 110)), (true, true));
        assert_eq!(tap(&mut scene, button), (false, false));
    }

    #[test]
    fn voice_pip_pins_the_focused_screen_and_goes_with_it() {
        let mut scene = call(3);
        feed(&mut scene);
        let v = scene.voice.as_ref().unwrap();
        let screen = v.tiles().iter().position(|t| t.screen).unwrap();
        scene.media_action(Tile(screen));
        feed(&mut scene);
        // Left of full screen on the focused screen, as on the web.
        let pip = has(&scene, Pip).unwrap();
        let full = has(&scene, ScreenFull).unwrap();
        assert!(pip.x + pip.width as i32 <= full.x && pip.y == full.y);
        scene.media_action(Pip);
        let seat = scene.pinned_seat().unwrap();
        assert!(seat.screen);
        let title = scene.windows().pip.unwrap();
        assert!(title.starts_with(web!("share.pictureInPicture")));
        // The picture alone, contained, in the small window.
        let (w, h) = PIP_SIZE;
        scene.pip_resize(w, h);
        let mut rec = Surface::recorder(w, h);
        scene.draw_pip(&mut rec);
        let all = Rect::new(0, 0, w, h);
        assert!(matches!(rec.videos(), [v] if v.rect == all && v.radius == 0));
        // With the main window hidden, the pinned screen still plays.
        scene.stage_visibility(true, 1.);
        assert!(scene.voice.as_ref().unwrap().listening());
        scene.stage_visibility(false, 1.);
        // It moves from its middle, resizes from its edges and closes from
        // its button.
        assert_eq!(scene.pip_event(Event::Move(200, 110)), PipInput::Redraw);
        assert_eq!(scene.pip_event(Event::Down), PipInput::Move);
        scene.pip_event(Event::Move(w as i32 - 2, h as i32 - 2));
        assert_eq!(
            scene.pip_event(Event::Down),
            PipInput::Resize(Edge::SouthEast)
        );
        let close = pip_close(w);
        scene.pip_event(Event::Move(close.x + 4, close.y + 4));
        assert!(scene.pip_hot());
        assert_eq!(scene.pip_event(Event::Down), PipInput::Nothing);
        assert!(scene.windows().pip.is_some());
        assert_eq!(scene.pip_event(Event::Up), PipInput::Redraw);
        assert!(scene.windows().pip.is_none());
        // The button takes it back too, and so does no longer watching.
        scene.media_action(Pip);
        assert!(scene.pinned_seat().is_some());
        scene.media_action(Pip);
        assert!(scene.pinned_seat().is_none());
        scene.media_action(Pip);
        scene.media_action(Unwatch);
        assert!(scene.windows().pip.is_none());
        // It lives in the stage's window as well, and closes with the stage.
        scene.media_action(Tile(screen));
        feed(&mut scene);
        scene.media_action(PopOut);
        assert!(scene.with_popout(|c| has(c, Pip).is_some()).unwrap());
        scene.with_popout(|c| c.media_action(Pip));
        assert!(scene.windows().pip.is_some());
        scene.with_popout(|c| c.leave_voice());
        assert!(scene.windows().pip.is_none() && !scene.windows().popout);
    }

    /// Writes what the two windows show, and the stage on narrow windows,
    /// as PPM files into the directory named by `STELLARR_SHOTS`, from
    /// synthetic pictures.
    #[test]
    #[ignore = "writes window pictures for review"]
    fn voice_popout_and_pip_pictures() {
        use std::io::Write;
        let dir = std::env::var("STELLARR_SHOTS").expect("STELLARR_SHOTS");
        let save = |name: &str, s: &Surface| {
            let mut out = Vec::new();
            write!(out, "P6\n{} {}\n255\n", s.width(), s.height()).unwrap();
            for px in s.pixels().as_chunks::<4>().0 {
                out.extend_from_slice(&px[..3]);
            }
            std::fs::write(format!("{dir}/{name}.ppm"), out).unwrap();
        };
        let mut scene = call(4);
        feed(&mut scene);
        let v = scene.voice.as_ref().unwrap();
        let screen = v.tiles().iter().position(|t| t.screen).unwrap();
        scene.media_action(Tile(screen));
        feed(&mut scene);
        let mut main = Surface::new(1600, 900);
        scene.draw(&mut main);
        save("stage-main", &main);
        scene.media_action(PopOut);
        let (w, h) = POPOUT_SIZE;
        scene.popout_resize(w, h);
        scene.popout_event(Event::Move(w as i32 / 2, h as i32 / 3), 0);
        let mut popout = Surface::new(w, h);
        scene.draw_popout(&mut popout);
        save("popout", &popout);
        let mut main = Surface::new(1600, 900);
        scene.draw(&mut main);
        save("popout-main", &main);
        scene.with_popout(|c| c.media_action(Pip));
        let (w, h) = PIP_SIZE;
        scene.pip_resize(w, h);
        scene.pip_event(Event::Move(w as i32 / 2, h as i32 / 2));
        let mut pip = Surface::new(w, h);
        scene.draw_pip(&mut pip);
        save("pip", &pip);
        // Narrow windows: the bar ends with hanging up, and More holds
        // full screen.
        for (w, h) in [(860, 760), (380, 700)] {
            let mut scene = call(4);
            scene.resize(w, h);
            feed(&mut scene);
            let mut s = Surface::new(w, h);
            scene.draw(&mut s);
            save(&format!("stage-{w}"), &s);
            scene.media_action(Call(super::Call::Menu(super::Menu::More)));
            let mut s = Surface::new(w, h);
            scene.draw(&mut s);
            save(&format!("stage-{w}-more"), &s);
        }
    }
}
