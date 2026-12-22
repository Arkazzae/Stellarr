//! The running activity: its window, the room it can take, full screen,
//! the bar with its tools, settings and the host's menu, and every line
//! about the connection, loading or a failure. What runs inside is a
//! `Body`; this module only gives it a box and the input that is its own.
use super::consent::device_icon;
use super::full::{STAYS, WAKE};
use super::settings::{keep_call_volume, slide, slide_key, volume_at};
use super::*;
use stellarr_client::chat_ops::activities::{Device, dock};
use stellarr_ui::motion::FAST;
use stellarr_ui::text::{Face, centred};

const MIN: (u32, u32) = (360, 260);
const STEP: i32 = 24;
const BAR: u32 = 40;
/// `--radius-lg`: the window's own corners.
const CORNER: u32 = 14;
/// A second press on the title bar this soon and this near makes a double
/// click.
const DOUBLE: (u64, i32) = (500, 4);
/// The time of a press that was the second.
const TWICE: u64 = u64::MAX;
/// `.activity-viewport`: the corners of the space round the activity.
pub(super) const SPACE_RADIUS: u32 = 10;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Target {
    /// What runs inside, one stop in the app's order.
    Body,
    /// The window's title bar, to carry it.
    Grab,
    /// The window's corner, to size it.
    Size,
    Minimize,
    Maximize,
    Close,
    /// From the room back to a window.
    Restore,
    /// Where the rail is a drawer, the way to it from the room.
    Rail,
    Full,
    Exit,
    Leave,
    More,
    /// The host's menu: swap the activity for another, or end it.
    Change,
    End,
    Cancel,
    Confirm,
    /// Back from the background, from the rail's row.
    Show,
    /// The bar's game sound switch and the activity's settings.
    Sound,
    Settings,
    /// On the full-screen dock: the call's microphone and headphones.
    Mic,
    Headphones,
    /// The handle at a held edge, which brings the dock up.
    Raise,
    /// In the settings: the game's volume and its mute, the call's volume,
    /// the dock's rule, a reload and the way to the voice settings.
    Volume,
    Mute,
    CallVolume,
    DockAlways,
    Reload,
    VoiceSettings,
    /// Over content that failed: load it again, or leave.
    Retry,
    Quit,
    /// Stops a device the activity uses: beside the tools, and in the
    /// settings.
    Stop(Device),
    StopListed(Device),
}
impl Session {
    /// The wheel over the settings.
    pub(super) fn scroll_settings(&mut self, parts: &Parts, by: i64) {
        let at = i64::from(self.scroll.min(parts.scrolls)) + by;
        self.scroll = at.clamp(0, parts.scrolls.into()) as u32;
    }
    /// The keyboard is on this control, which shows its ring.
    pub(super) fn rings(&self, t: Target) -> bool {
        (self.focused || self.full) && self.focus == Some(t)
    }
}
impl Target {
    pub(super) fn docked(self) -> bool {
        matches!(
            self,
            Self::Mic
                | Self::Headphones
                | Self::Stop(_)
                | Self::Settings
                | Self::Exit
                | Self::Leave
        )
    }
    pub(super) fn slider(self) -> bool {
        matches!(self, Self::Volume | Self::CallVolume)
    }
    /// What the settings keep open when pressed.
    fn setting(self) -> bool {
        matches!(
            self,
            Self::Settings
                | Self::Volume
                | Self::Mute
                | Self::CallVolume
                | Self::DockAlways
                | Self::StopListed(_)
        )
    }
}

#[derive(Default)]
pub(super) struct Parts {
    pub(super) frame: Rect,
    pub(super) content: Rect,
    pub(super) bar: Option<Rect>,
    pub(super) foot: Option<Rect>,
    pub(super) dock: Option<Rect>,
    pub(super) identity: Option<Rect>,
    /// The pill round the tools, the line before the way out and the corner
    /// of GIPHY's mark.
    pub(super) tools: Option<Rect>,
    pub(super) line: Option<Rect>,
    pub(super) mark: Option<(i32, i32)>,
    /// The host's menu, over the bar.
    pub(super) menu: Option<Rect>,
    /// The settings, over the bar; their rows, those scrolled out of sight
    /// too, and how far they scroll.
    pub(super) settings: Option<Rect>,
    pub(super) rows: Vec<(Target, Rect)>,
    pub(super) scrolls: u32,
    /// In the settings: the devices the activity may ask for, and whether
    /// each is in use.
    pub(super) devices: Vec<(Device, bool, Rect)>,
    /// The card over content that failed, with its lines.
    pub(super) card: Option<(Rect, Vec<String>)>,
    /// What runs inside is not there yet: its space stands empty, as a frame
    /// of the web's does while its page loads.
    pub(super) loading: bool,
    /// What can be pressed, in the order Tab visits it.
    pub(super) targets: Vec<(Target, Rect)>,
}
impl Parts {
    pub(super) fn new(frame: Rect, content: Rect) -> Self {
        Self {
            frame,
            content,
            ..Self::default()
        }
    }
    /// What runs inside is there, to show and to use.
    pub(super) fn open(&self) -> bool {
        self.card.is_none() && !self.loading
    }
    /// Where what runs inside stands on the ground of `content`.
    pub(super) fn page(&self) -> Rect {
        page_rect(self.content)
    }
    /// What can be pressed, with the settings' rows that are scrolled out of
    /// sight in their places.
    pub(super) fn all(&self) -> Vec<(Target, Rect)> {
        let row = |t: Target| self.rows.iter().any(|(k, _)| *k == t);
        let mut all = vec![];
        for (t, r) in &self.targets {
            if !row(*t) {
                all.push((*t, *r));
            }
            if *t == Target::Settings {
                all.extend(self.rows.iter().copied());
            }
        }
        all
    }
}

/// A box kept inside an area, no smaller than the minimum the area allows.
pub(super) fn fit_box(r: Rect, area: Rect) -> Rect {
    let w = r.width.clamp(MIN.0.min(area.width), area.width.max(1));
    let h = r.height.clamp(MIN.1.min(area.height), area.height.max(1));
    let x = r.x.clamp(area.x, area.x + (area.width - w) as i32);
    let y = r.y.clamp(area.y, area.y + (area.height - h) as i32);
    Rect::new(x, y, w, h)
}
/// ConfirmDialog's `.body h2` is 20 px at 700; the card's 22 px lines keep
/// it at 16 for now. Its buttons are 14 px at 550.
pub(super) fn confirm_title() -> Face {
    Face::new(16, 700)
}
pub(super) fn confirm_button() -> Face {
    Face::new(14, 550)
}
/// `.act-id-text b` at 14/600 and `.act-leave-btn` at 13/600.
pub(super) fn id_face() -> Face {
    Face::new(14, 600)
}
pub(super) fn leave_face() -> Face {
    Face::new(13, 600)
}
pub(super) fn leave_label(s: &Session) -> &'static str {
    if s.voice() {
        web!("activities.leaveShort")
    } else {
        web!("activities.close")
    }
}

impl ChatScene {
    /// The room's column less 8 px: the rails and the people beside it stay
    /// clear of the window.
    pub(super) fn window_area(&self) -> Rect {
        let r = self.room_column();
        let (w, h) = (r.width.saturating_sub(16), r.height.saturating_sub(16));
        Rect::new(r.x + 8, r.y + 8, w, h)
    }
    pub(super) fn session_parts(&self) -> Option<Parts> {
        let mode = self.activity_mode()?;
        let s = self.activity.session.as_ref()?;
        let g = &self.geometry;
        let mut parts = match mode {
            // In the background nothing of it is on screen; the rail's row
            // brings it back.
            Mode::Hidden => return None,
            Mode::Window => {
                let frame = fit_box(s.frame, self.window_area());
                let bar = Rect::new(frame.x, frame.y, frame.width, BAR);
                // `.act-window-bar`: the carried part, the activity's tools
                // without their pill, and 4 px on the window's own buttons.
                let end = frame.x + frame.width as i32 - 6;
                let plain = self.plain_size();
                let mid = frame.y + BAR as i32 / 2;
                let full = end - 3 * 30 - 2 * 2 - 6 - plain;
                // Its mark stays to carry it by, whatever the tools take.
                let list = self.tools_in(s, full - 2 - frame.x - 36, -1);
                let from = full - 2 - self.tools_width(&list, -1);
                let (_, tools) = self.tools_pill(&list, (from, mid), -1);
                let grab = tools[0].1.x - 2 - frame.x;
                let mut targets = vec![(
                    Target::Grab,
                    Rect::new(frame.x, frame.y, grab.max(0) as u32, BAR),
                )];
                targets.extend(tools);
                let tall = plain as u32;
                targets.push((Target::Full, Rect::new(full, mid - plain / 2, tall, tall)));
                for (i, t) in [Target::Minimize, Target::Maximize, Target::Close]
                    .into_iter()
                    .enumerate()
                {
                    let x = end - 30 - (2 - i as i32) * 32;
                    targets.push((t, Rect::new(x, frame.y + 5, 30, 30)));
                }
                targets.push((
                    Target::Size,
                    Rect::new(
                        frame.x + frame.width as i32 - 18,
                        frame.y + frame.height as i32 - 18,
                        18,
                        18,
                    ),
                ));
                let mut parts = Parts::new(
                    frame,
                    Rect::new(
                        frame.x + 16,
                        frame.y + BAR as i32 + 12,
                        frame.width.saturating_sub(32),
                        frame.height.saturating_sub(BAR + 12),
                    ),
                );
                parts.bar = Some(bar);
                parts.targets = targets;
                parts
            }
            Mode::Room => self.room_parts(s),
            Mode::Stage => self.stage_parts(s),
            Mode::Full => {
                let frame = Rect::new(0, 0, g.w, g.h);
                let mut parts = Parts::new(frame, frame);
                if s.dock {
                    let (r, buttons) = self.dock_box();
                    parts.dock = Some(r);
                    parts.targets = buttons;
                } else if s.held {
                    parts.targets.push((Target::Raise, self.grip()));
                }
                parts
            }
        };
        self.content_card(s, &mut parts);
        self.settings_box(s, &mut parts);
        Some(parts)
    }
    /// Whether the content is there. One that failed has a card with a
    /// reload and the way out.
    fn content_card(&self, s: &Session, parts: &mut Parts) {
        let reason = match s.state(self.activity.clock) {
            None => return,
            Some(Ok(())) => {
                parts.loading = true;
                return;
            }
            Some(Err(reason)) => reason,
        };
        let c = parts.content;
        let w = 360.min(c.width.saturating_sub(32));
        let lines = wrap(&reason, 14, w.saturating_sub(40)).filter(|l| !l.is_empty());
        let lines: Vec<_> = lines.map(str::to_owned).collect();
        let buttons = [
            (Target::Retry, web!("activities.reload")),
            (Target::Quit, leave_label(s)),
        ];
        let h = 20 + 24 + 12 + lines.len() as u32 * 20 + 16 + 36 + 20;
        let r = Rect::new(
            c.x + (c.width.saturating_sub(w) / 2) as i32,
            c.y + (c.height.saturating_sub(h) / 2) as i32,
            w,
            h,
        );
        let mut x = r.x + r.width as i32 - 20;
        for (t, label) in buttons.into_iter().rev() {
            let bw = width(label, 13) + 28;
            x -= bw as i32;
            parts
                .targets
                .push((t, Rect::new(x, r.y + h as i32 - 20 - 36, bw, 36)));
            x -= 8;
        }
        parts.card = Some((r, lines));
    }
    /// What happens to the hosting when you leave.
    pub(super) fn handover(&self) -> String {
        let s = self.activity.session.as_ref().unwrap();
        let b = &s.presence;
        let title = &s.handle.title;
        if !b.successor.is_empty() {
            tr_fmt!(
                "Gdy wyjdziesz, prowadzenie przejmie {}, a {} trwa dalej.",
                "If you leave, {} takes over hosting and {} goes on.",
                "Wenn Sie gehen, übernimmt {} die Leitung und {} läuft weiter.",
                b.successor,
                title
            )
        } else if b.others {
            tr_fmt!(
                "Gdy wyjdziesz, prowadzenie przejmie kolejna osoba, a {} trwa dalej.",
                "If you leave, the next person takes over hosting and {} goes on.",
                "Wenn Sie gehen, übernimmt die nächste Person das Hosting und {} geht weiter.",
                title
            )
        } else {
            tr_fmt!(
                "Poza Tobą nikogo tu nie ma, więc wyjście zakończy {}.",
                "Nobody else is inside, so leaving ends {}.",
                "Niemand sonst ist drinnen, also geht {} zu Ende.",
                title
            )
        }
    }
    /// The line under the activity's name in its bar.
    pub(super) fn identity_line(s: &Session) -> String {
        let b = &s.presence;
        if !s.voice() {
            web!("activities.soloPill").into()
        } else if b.host {
            tr_fmt!(
                "{} os. w środku · prowadzisz",
                "{} inside · you host",
                "{} inside · Sie hosten",
                b.inside
            )
        } else if !b.host_name.is_empty() {
            tr_fmt!(
                "{} os. w środku · prowadzi {}",
                "{} inside · {} hosts",
                "{} inside · {} Gastgeber",
                b.inside,
                b.host_name
            )
        } else {
            inside(b.inside)
        }
    }
    /// The line the app draws over any content while the room is out of
    /// reach or has said something: its icon and words.
    pub(super) fn status_line(s: &Session) -> Option<(&'static str, &'static str)> {
        if s.presence.offline && !s.body.speaks() {
            Some(("wifi", web!("activities.reconnecting")))
        } else {
            s.presence
                .warning
                .map(|w| ("warning", language::worker_message(w)))
        }
    }
    pub(super) fn confirm_box(&self) -> (Rect, Vec<String>, Vec<String>, Rect, Rect) {
        let g = &self.geometry;
        let s = self.activity.session.as_ref().unwrap();
        let w = 440.min(g.w.saturating_sub(32));
        let title = tr_fmt!(
            "Zakończyć {} dla wszystkich?",
            "End {} for everyone?",
            "{} für alle beenden?",
            s.handle.title
        );
        let people = s.presence.inside.max(1);
        let detail = if s.channel.is_empty() {
            tr_fmt!(
                "Aktywność zamknie się u {} os.",
                "The activity closes for {} people.",
                "Die Aktivität endet für {} Personen.",
                people
            )
        } else {
            tr_fmt!(
                "Aktywność zamknie się u {} os. na kanale {}.",
                "The activity closes for {} people in {}.",
                "Die Aktivität endet für {} Personen in {}.",
                people,
                s.channel
            )
        };
        let lines = |text: &str, face: Face| -> Vec<String> {
            face.wrap(text, w.saturating_sub(40))
                .filter(|l| !l.is_empty())
                .map(str::to_owned)
                .collect()
        };
        let (title, detail) = (
            lines(&title, confirm_title()),
            lines(&detail, Face::regular(13)),
        );
        let h = 20 + title.len() as u32 * 22 + 8 + detail.len() as u32 * 19 + 20 + 36 + 20;
        let r = Rect::new(
            (g.w.saturating_sub(w) / 2) as i32,
            (g.h.saturating_sub(h) / 2) as i32,
            w,
            h,
        );
        let end = if s.ending {
            web!("activities.ending")
        } else {
            web!("activities.end")
        };
        let ew = confirm_button().width(end) + 28;
        let cw = confirm_button().width(web!("common.cancel")) + 28;
        let by = r.y + h as i32 - 20 - 36;
        let confirm = Rect::new(r.x + w as i32 - 20 - ew as i32, by, ew, 36);
        let cancel = Rect::new(confirm.x - 8 - cw as i32, by, cw, 36);
        (r, title, detail, cancel, confirm)
    }
    pub(super) fn session_cursor(&self) -> Option<Cursor> {
        let s = self.activity.session.as_ref()?;
        if !s.confirm && self.activity_covered(self.activity_mode()?) {
            return None;
        }
        if let Some((t, ..)) = s.drag {
            return Some(match t {
                Target::Grab => Cursor::Grabbing,
                Target::Size => Cursor::ResizeCorner,
                _ => Cursor::Pointer,
            });
        }
        let xy = self.pointer?;
        if s.confirm {
            let (_, _, _, cancel, confirm) = self.confirm_box();
            return Some(
                if cancel.contains(xy.0, xy.1) || confirm.contains(xy.0, xy.1) {
                    Cursor::Pointer
                } else {
                    Cursor::Default
                },
            );
        }
        let parts = self.session_parts()?;
        let hit = self.session_hit(&parts, xy);
        let inside = parts.frame.contains(xy.0, xy.1) || Self::activity_popup(&parts, xy);
        match hit {
            Some(Target::Body) => Some(s.body.cursor(parts.page(), xy)),
            Some(Target::Grab) => Some(Cursor::Grab),
            Some(Target::Size) => Some(Cursor::ResizeCorner),
            Some(_) => Some(Cursor::Pointer),
            None if inside || self.activity_mode() == Some(Mode::Full) => Some(Cursor::Default),
            None => None,
        }
    }
    /// Over the host's menu or the settings, which stand out of the frame.
    pub(super) fn activity_popup(parts: &Parts, (x, y): (i32, i32)) -> bool {
        parts.menu.is_some_and(|m| m.contains(x, y))
            || parts.settings.is_some_and(|m| m.contains(x, y))
    }
    pub(super) fn session_hit(&self, parts: &Parts, (x, y): (i32, i32)) -> Option<Target> {
        // The settings and the menu lie over the rest of the bar.
        let popup = Self::activity_popup(parts, (x, y));
        let raised = |t: Target| {
            matches!(t, Target::Change | Target::End) || parts.rows.iter().any(|(k, _)| *k == t)
        };
        let hit = parts.targets.iter().rev();
        let mut hit = hit.filter(|(t, r)| r.contains(x, y) && raised(*t) == popup);
        if let Some((t, _)) = hit.next() {
            return Some(*t);
        }
        if popup || !parts.page().contains(x, y) {
            return None;
        }
        if parts.dock.is_some_and(|d| d.contains(x, y)) || !parts.open() {
            return None;
        }
        Some(Target::Body)
    }
    /// The stops in the order Tab visits them: the body, then the app's.
    pub(super) fn session_order(&self, parts: &Parts) -> Vec<Target> {
        let mut order = vec![];
        if parts.open() {
            order.push(Target::Body);
        }
        let all = parts.all().into_iter().map(|(t, _)| t);
        order.extend(all.filter(|t| *t != Target::Size));
        // The dock is there for the keyboard while it is down, and comes up.
        if self.activity_mode() == Some(Mode::Full) && parts.dock.is_none() {
            order.extend(self.dock_box().1.into_iter().map(|(t, _)| t));
        }
        order
    }
    pub(super) fn session_event(&mut self, event: &Event) -> bool {
        let Some(mode) = self.activity_mode() else {
            return false;
        };
        if self.activity.session.as_ref().is_some_and(|s| s.confirm) {
            self.confirm_event(event);
            return true;
        }
        if self.activity_covered(mode) {
            return false;
        }
        // On the stage the stage hands the body its input; this view takes
        // only what its own controls there are given.
        if mode == Mode::Stage {
            return self.stage_controls_event(event);
        }
        let Some(parts) = self.session_parts() else {
            return false;
        };
        let pointer = match event {
            Event::Move(x, y) => Some((*x, *y)),
            _ => self.pointer,
        };
        let hit = pointer.and_then(|xy| self.session_hit(&parts, xy));
        let order = self.session_order(&parts);
        let area = self.window_area();
        let g_h = self.geometry.h as i32;
        let track = |t: Target| parts.targets.iter().find(|(k, _)| *k == t).map(|(_, r)| *r);
        let s = self.activity.session.as_mut().unwrap();
        let content = parts.page();
        let within = |xy: Option<(i32, i32)>| {
            xy.is_some_and(|xy| {
                parts.frame.contains(xy.0, xy.1) || Self::activity_popup(&parts, xy)
            }) || mode == Mode::Full
        };
        let mut fire = None;
        match event {
            Event::Move(x, y) => {
                if let Some((t, (sx, sy), start)) = s.drag {
                    let (dx, dy) = (x - sx, y - sy);
                    match t {
                        t if t.slider() => {
                            if let Some(r) = track(t) {
                                slide(s, &mut self.voice, t, volume_at(r, *x));
                            }
                        }
                        Target::Size => {
                            s.frame = fit_box(
                                Rect::new(
                                    start.x,
                                    start.y,
                                    (start.width as i32 + dx).max(0) as u32,
                                    (start.height as i32 + dy).max(0) as u32,
                                ),
                                area,
                            )
                        }
                        _ => {
                            s.frame = fit_box(
                                Rect::new(start.x + dx, start.y + dy, start.width, start.height),
                                area,
                            )
                        }
                    }
                    self.pointer = Some((*x, *y));
                    return true;
                }
                if mode == Mode::Full {
                    // An activity may keep the edge for itself: then only
                    // the dock already under the pointer stays.
                    s.near = parts.dock.is_some_and(|d| d.contains(*x, *y))
                        || (!s.held && *y >= g_h - WAKE);
                }
                // A press the body holds follows the pointer off it; a
                // pointer off the body leaves it.
                if hit == Some(Target::Body) || s.pressed == Some(Target::Body) {
                    s.body.input(content, event, pointer, &s.handle);
                } else {
                    s.body.input(content, &Event::Leave, None, &s.handle);
                }
                if !within(pointer) {
                    return false;
                }
                self.pointer = Some((*x, *y));
                self.focus.hovered = None;
                return true;
            }
            Event::Leave => {
                s.near = false;
                s.body.input(content, event, None, &s.handle);
                if mode == Mode::Full {
                    self.pointer = None;
                    return true;
                }
                return false;
            }
            Event::Down => {
                if !within(pointer) {
                    s.focused = false;
                    s.menu = false;
                    s.settings = false;
                    s.body.blur();
                    return false;
                }
                if s.menu && !matches!(hit, Some(Target::More | Target::Change | Target::End)) {
                    s.menu = false;
                }
                let in_settings = parts
                    .settings
                    .is_some_and(|r| pointer.is_some_and(|(x, y)| r.contains(x, y)));
                if s.settings && hit != Some(Target::Settings) && !in_settings {
                    s.settings = false;
                }
                s.focused = true;
                s.pressed = hit;
                if hit == Some(Target::Body) {
                    s.body.input(content, event, pointer, &s.handle);
                    if s.body.focused() {
                        s.focus = Some(Target::Body);
                    }
                } else {
                    s.body.blur();
                }
                match (hit, pointer) {
                    (Some(t @ (Target::Grab | Target::Size)), Some(xy)) if mode == Mode::Window => {
                        s.drag = Some((t, xy, s.frame));
                        // A second press soon after enlarges it as it comes up.
                        let now = self.activity.clock;
                        let near =
                            |a: (i32, i32)| (a.0 - xy.0).abs().max((a.1 - xy.1).abs()) <= DOUBLE.1;
                        let again = s.grabbed.take();
                        let twice = again.is_some_and(|(at, xy)| at + DOUBLE.0 >= now && near(xy));
                        if t == Target::Grab {
                            s.grabbed = Some((if twice { TWICE } else { now }, xy));
                        }
                    }
                    (Some(t), Some(xy)) if t.slider() => {
                        if let Some(r) = track(t) {
                            slide(s, &mut self.voice, t, volume_at(r, xy.0));
                        }
                        s.drag = Some((t, xy, s.frame));
                        s.focus = Some(t);
                    }
                    _ => {}
                }
                self.focus.focused = None;
                return true;
            }
            Event::Up => {
                if let Some((t, ..)) = s.drag.take() {
                    s.pressed = None;
                    if t == Target::CallVolume {
                        keep_call_volume(&mut self.voice);
                    }
                    let twice = s.grabbed.is_some_and(|(at, _)| at == TWICE);
                    if !t.slider() {
                        self.keep_window();
                    }
                    if t == Target::Grab && twice {
                        self.session_fire(Target::Maximize);
                    }
                    return true;
                }
                let Some(pressed) = s.pressed.take() else {
                    return within(pointer);
                };
                if pressed == Target::Body {
                    s.body.input(content, event, pointer, &s.handle);
                    return true;
                }
                fire = (hit == Some(pressed)).then_some(pressed);
            }
            Event::Scroll(d) => {
                let over = |r: Rect| pointer.is_some_and(|(x, y)| r.contains(x, y));
                if parts.settings.is_some_and(over) {
                    s.scroll_settings(&parts, *d);
                    return true;
                }
                if hit == Some(Target::Body) {
                    s.body.input(content, event, pointer, &s.handle);
                    return true;
                }
                return within(pointer);
            }
            // The app lost the focus: the menus close, and the dock may drop.
            Event::Blur => {
                s.drag = None;
                s.pressed = None;
                s.menu = false;
                s.settings = false;
                if s.dock_until == STAYS {
                    s.dock_until = 0;
                }
                return false;
            }
            _ if !s.focused && mode != Mode::Full => return false,
            // Esc is the app's, whatever runs inside.
            Event::Key(Key::Escape) => {
                if mode == Mode::Full {
                    fire = Some(Target::Exit);
                } else if s.settings {
                    s.settings = false;
                    s.focus = Some(Target::Settings);
                } else if s.menu {
                    s.menu = false;
                } else {
                    s.focused = false;
                    s.focus = None;
                    s.body.blur();
                }
            }
            Event::Tab { reverse } if !order.is_empty() => {
                tab(s, &order, content, *reverse);
                self.reveal_setting();
            }
            Event::Key(Key::Enter | Key::Submit) if s.focus.is_some_and(|f| f != Target::Body) => {
                fire = s.focus
            }
            Event::Text(t) if t == " " && s.focus.is_some_and(|f| f != Target::Body) => {
                fire = s.focus
            }
            Event::Key(k)
                if s.focus
                    .filter(|t| t.slider())
                    .is_some_and(|t| slide_key(s, &mut self.voice, t, *k)) => {}
            Event::Key(k @ (Key::Left | Key::Right | Key::Up | Key::Down))
                if s.focus == Some(Target::Grab) =>
            {
                let (dx, dy) = arrow(*k);
                s.frame = fit_box(
                    Rect::new(
                        s.frame.x + dx,
                        s.frame.y + dy,
                        s.frame.width,
                        s.frame.height,
                    ),
                    area,
                );
                self.keep_window();
            }
            Event::Extend(k @ (Key::Left | Key::Right | Key::Up | Key::Down))
                if s.focus == Some(Target::Grab) =>
            {
                let (dx, dy) = arrow(*k);
                s.frame = fit_box(
                    Rect::new(
                        s.frame.x,
                        s.frame.y,
                        (s.frame.width as i32 + dx).max(0) as u32,
                        (s.frame.height as i32 + dy).max(0) as u32,
                    ),
                    area,
                );
                self.keep_window();
            }
            // Every other key the activity has is the body's.
            _ if parts.open() => {
                let used = s.body.input(content, event, pointer, &s.handle);
                if used && s.body.focused() {
                    s.focus = Some(Target::Body);
                }
            }
            _ => {}
        }
        if let Some(t) = fire {
            self.session_fire(t)
        }
        true
    }
    fn confirm_event(&mut self, event: &Event) {
        let (_, _, _, cancel, confirm) = self.confirm_box();
        let pointer = match event {
            Event::Move(x, y) => Some((*x, *y)),
            _ => self.pointer,
        };
        let hit = pointer.and_then(|(x, y)| {
            if cancel.contains(x, y) {
                Some(Target::Cancel)
            } else if confirm.contains(x, y) {
                Some(Target::Confirm)
            } else {
                None
            }
        });
        let s = self.activity.session.as_mut().unwrap();
        let mut fire = None;
        match event {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Down => s.pressed = hit,
            Event::Up => fire = s.pressed.take().filter(|t| hit == Some(*t)),
            Event::Key(Key::Escape) if !s.ending => s.confirm = false,
            Event::Tab { .. } | Event::Key(Key::Left | Key::Right) => {
                s.focus = Some(if s.focus == Some(Target::Cancel) {
                    Target::Confirm
                } else {
                    Target::Cancel
                })
            }
            Event::Key(Key::Enter | Key::Submit) => fire = s.focus,
            Event::Text(t) if t == " " => fire = s.focus,
            _ => {}
        }
        if let Some(t) = fire {
            self.session_fire(t)
        }
    }
    pub(super) fn session_fire(&mut self, t: Target) {
        if t == Target::Change {
            self.change_activity();
            return;
        }
        // The call's sound settings take the stage, as from the call's own
        // panels; the activity runs on out of sight. Full screen ends first.
        if t == Target::VoiceSettings {
            if let Some(s) = self.activity.session.as_mut() {
                s.settings = false;
                if s.mode == Mode::Full {
                    s.mode = s.before;
                }
            }
            self.activity_full_screen(false);
            self.more_settings();
            return;
        }
        // A call's activity is full screen with the stage, which the window
        // follows; the web's call bar asks it of the activity's panel.
        if matches!(t, Target::Full | Target::Exit)
            && self.activity.session.as_ref().is_some_and(|s| s.voice())
        {
            self.activity_full_screen(t == Target::Full);
            return;
        }
        let always = self.activity.dock_always;
        let Some(s) = self.activity.session.as_mut() else {
            return;
        };
        if !matches!(t, Target::More | Target::End) {
            s.menu = false;
        }
        if !t.setting() {
            s.settings = false;
        }
        match t {
            Target::Mic => {
                if let Some(v) = &mut self.voice {
                    v.mute()
                }
            }
            Target::Headphones => {
                if let Some(v) = &mut self.voice {
                    v.deafen()
                }
            }
            Target::Raise => {
                s.dock = true;
                s.dock_until = STAYS;
                s.focus = None;
            }
            Target::Body
            | Target::Grab
            | Target::Size
            | Target::Volume
            | Target::CallVolume
            | Target::Change
            | Target::VoiceSettings => {}
            Target::Cancel => {
                if !s.ending {
                    s.confirm = false
                }
            }
            Target::Minimize => {
                s.mode = Mode::Hidden;
                s.windowed = false;
                s.focused = false;
                s.focus = None;
                s.body.blur();
            }
            Target::Maximize => {
                s.mode = Mode::Room;
                s.grabbed = None;
                self.fill_room();
            }
            Target::Restore | Target::Show => self.show_window(),
            Target::Full => {
                s.before = s.mode;
                s.mode = Mode::Full;
            }
            Target::Exit => s.mode = s.before,
            Target::Close | Target::Leave | Target::Quit => self.leave_activity(),
            Target::More => s.menu = !s.menu,
            Target::Settings => {
                s.settings = !s.settings;
                s.scroll = 0;
            }
            Target::Stop(device) | Target::StopListed(device) => {
                s.body.stop_device(device);
                // Its button goes with it.
                if s.focus == Some(t) {
                    s.focus = Some(Target::Settings);
                }
            }
            Target::Rail if self.social.open => self.dm_drawer(true),
            Target::Rail => self.shell.drawer = !self.shell.drawer,
            Target::DockAlways => {
                // A refused write keeps the answer until the app closes.
                let always = !always;
                self.activity.dock_always = always;
                if let Some(path) = &self.activity.dock_file {
                    let _ = dock::keep(path, always);
                }
            }
            Target::Sound | Target::Mute => {
                s.muted = !s.muted;
                let level = s.level();
                s.body.volume(level);
            }
            Target::Reload | Target::Retry => {
                // The room task loads its part again; the body its own.
                if s.handle.submit(Input::Reload) {
                    s.phase = Phase::Loading;
                    s.loading = None;
                    s.body.reload();
                }
            }
            Target::End => {
                s.menu = false;
                s.confirm = true;
                s.focus = Some(Target::Cancel);
            }
            Target::Confirm => {
                if !s.ending && s.handle.submit(Input::End) {
                    s.ending = true;
                }
            }
        }
    }

    pub(super) fn paint_session(&self, s: &mut Surface) {
        let Some(parts) = self.session_parts() else {
            return;
        };
        let session = self.activity.session.as_ref().unwrap();
        let hover = self.pointer.and_then(|xy| self.session_hit(&parts, xy));
        let f = parts.frame;
        let mode = self.activity_mode();
        if mode == Some(Mode::Full) {
            s.fill(f, CANVAS);
            self.paint_content(s, &parts, hover);
            self.paint_full_dock(s, session, hover);
            self.paint_settings(s, &parts, session, hover);
            return;
        }
        if let Some(bar) = parts.bar {
            self.paint_window(s, &parts, session, bar);
            self.paint_space(s, &parts, hover);
            self.paint_tools(s, &parts, session, hover);
        } else {
            s.fill(f, ROOM);
            self.paint_space(s, &parts, hover);
            let second = self.geometry.w > 640;
            self.paint_foot(s, &parts, session, hover, second);
        }
        self.paint_settings(s, &parts, session, hover);
    }
    /// `.act-window`: its shadow, its edge and its title bar.
    fn paint_window(&self, s: &mut Surface, parts: &Parts, session: &Session, bar: Rect) {
        let f = parts.frame;
        let tones = &self.appearance.tones;
        s.shadow(f, CORNER, 34, 90, tones.elev_modal);
        let edge = Rect::new(f.x - 1, f.y - 1, f.width + 2, f.height + 2);
        s.border(edge, CORNER + 1, 1, LINE);
        s.rounded(f, CORNER, ROOM);
        s.with_clip(bar, |s| {
            s.rounded(
                Rect::new(bar.x, bar.y, bar.width, bar.height + CORNER),
                CORNER,
                PANEL,
            );
            let line = Rect::new(bar.x, bar.y + BAR as i32 - 1, bar.width, 1);
            s.fill(line, tones.line_subtle);
        });
        let (install, title) = (&session.handle.install, &session.handle.title);
        self.activity_mark(s, install, title, bar.x + 10, bar.y + 9, 22);
        let at = |t: Target| parts.targets.iter().find(|(k, _)| *k == t).map(|(_, r)| *r);
        let Some(grab) = at(Target::Grab) else {
            return;
        };
        // `.act-window-title`: 14 px at 600, over the bar's rule.
        let end = grab.x + grab.width as i32;
        let y = bar.y + centred(14, BAR - 1);
        view::label_face(s, bar.x + 40, y, end, title, Face::new(14, 600), INK);
        if session.rings(Target::Grab) {
            let within = Rect::new(bar.x + 10, bar.y + 9, (end - bar.x - 10).max(0) as u32, 22);
            self.rail_ring(s, within, 6, 2, true);
        }
    }
    /// The icons among the targets: the window's buttons and the tools.
    pub(super) fn paint_tools(
        &self,
        s: &mut Surface,
        parts: &Parts,
        session: &Session,
        hover: Option<Target>,
    ) {
        for (t, r) in &parts.targets {
            if *t != Target::Leave {
                self.paint_activity_button(
                    s,
                    session,
                    *t,
                    *r,
                    hover == Some(*t),
                    parts.bar.is_some(),
                );
            }
        }
    }
    /// One of the activity's buttons, in the window's title bar or outside
    /// it, as the web's `.vc-btn`, `.vc-plain` and `.act-window-btn` stand.
    pub(super) fn paint_activity_button(
        &self,
        s: &mut Surface,
        session: &Session,
        t: Target,
        r: Rect,
        hot: bool,
        bar: bool,
    ) {
        let call = self.voice.as_ref();
        let muted = call.is_some_and(|v| v.muted);
        let deaf = call.is_some_and(|v| v.deaf);
        let (name, size) = match t {
            Target::Minimize => ("minimize", 16),
            Target::Rail => ("list", 18),
            Target::Maximize => ("maximize", 15),
            Target::Close => ("x", 16),
            Target::Restore => ("restore", 18),
            Target::Full => ("expand", if bar { 16 } else { 18 }),
            Target::Exit => ("collapse", 18),
            Target::Leave => ("signout", 18),
            Target::Stop(device) => (device_icon(device), 19),
            Target::Settings => ("sliders", 19),
            Target::Sound if session.muted => ("volumeCross", 19),
            Target::Sound => ("sound", 19),
            Target::Mic if muted => ("micSlash", 18),
            Target::Mic => ("mic", 18),
            Target::Headphones if deaf => ("headphonesSlash", 18),
            Target::Headphones => ("headphones", 18),
            _ => return,
        };
        let off = match t {
            Target::Sound => session.muted,
            Target::Mic => muted,
            Target::Headphones => deaf,
            _ => false,
        };
        let danger = self.appearance.tones.danger_soft;
        let clear = Color::default();
        let (ground, ink) = match t {
            Target::Settings if session.settings => (BRAND, ON_BRAND),
            _ if off => (danger, RED),
            Target::Leave => (if hot { danger } else { clear }, RED),
            _ if hot => (OVER, INK),
            Target::Stop(_) => (BRAND, ON_BRAND),
            Target::Full | Target::Restore => (clear, DIM),
            _ => (clear, BODY),
        };
        let window = matches!(t, Target::Minimize | Target::Maximize | Target::Close);
        let radius = if window || t == Target::Rail { 6 } else { 12 };
        let ground = s.ease("activity button", t, ground, FAST);
        let ink = s.ease("activity button ink", t, ink, FAST);
        s.rounded(r, radius, ground);
        let x = r.x + (r.width as i32 - size) / 2;
        let y = r.y + (r.height as i32 - size) / 2;
        icon(s, name, x, y, size as u32, ink);
        if matches!(t, Target::Stop(_)) {
            // `.act-rec::after`: a device in use has a dot.
            let right = if r.width == 40 { 7 } else { 8 };
            let dot = Rect::new(r.x + r.width as i32 - right - 7, r.y + 7, 7, 7);
            let tones = &self.appearance.tones;
            s.rounded(
                Rect::new(dot.x - 2, dot.y - 2, 11, 11),
                6,
                tones.surface_pop,
            );
            s.rounded(dot, 4, tones.danger_line);
        }
        if session.rings(t) {
            // The window's own buttons keep the ring inside, in the accent.
            self.rail_ring(s, r, radius, if window { -2 } else { 2 }, window);
        }
    }
    /// `.activity-viewport`: the activity in the middle of its space, whose
    /// round corners cut it too.
    pub(super) fn paint_space(&self, s: &mut Surface, parts: &Parts, hover: Option<Target>) {
        let r = parts.content;
        s.rounded(r, SPACE_RADIUS, self.appearance.tones.surface_stage);
        s.with_clip(r, |s| self.paint_content(s, parts, hover));
        s.outside_corners(r, SPACE_RADIUS, ROOM);
    }
    /// What fills the content: the body, or the card over loading or a
    /// failure, and the line about the room over either. The window, the
    /// bar, the dock and the stage know nothing of what is inside; only the
    /// body draws it, and only once it can be used.
    pub(super) fn paint_content(&self, s: &mut Surface, parts: &Parts, hover: Option<Target>) {
        let session = self.activity.session.as_ref().unwrap();
        let lit = |t: Target| hover == Some(t) || (session.focused && session.focus == Some(t));
        let focus = |s: &mut Surface, t: Target, r: Rect, radius: u32| {
            if session.focused && session.focus == Some(t) {
                s.border(r, radius, 2, LILAC)
            }
        };
        match &parts.card {
            None if parts.loading => {}
            None => {
                let over = self.pointer.filter(|_| hover == Some(Target::Body));
                let keyed = session.focused && session.focus == Some(Target::Body);
                let page = parts.page();
                s.with_clip(page, |s| session.body.paint(s, page, over, keyed));
            }
            Some((r, lines)) => self.paint_content_card(s, *r, lines, parts, &lit, &focus),
        }
        if let Some((name, text)) = Self::status_line(session) {
            paint_status(s, parts.content, name, text);
        }
    }
    fn paint_content_card(
        &self,
        s: &mut Surface,
        r: Rect,
        lines: &[String],
        parts: &Parts,
        lit: &dyn Fn(Target) -> bool,
        focus: &dyn Fn(&mut Surface, Target, Rect, u32),
    ) {
        let session = self.activity.session.as_ref().unwrap();
        s.rounded(r, 14, ROOM);
        s.border(r, 14, 1, LINE);
        icon(s, "warning", r.x + 20, r.y + 20, 24, RED);
        for (i, line) in lines.iter().enumerate() {
            draw(s, r.x + 20, r.y + 57 + i as i32 * 20, line, 14, INK);
        }
        for (t, b) in &parts.targets {
            let (label, primary) = match t {
                Target::Retry => (web!("activities.reload"), true),
                Target::Quit => (leave_label(session), false),
                _ => continue,
            };
            let bg = match (primary, lit(*t)) {
                (true, false) => BRAND,
                (true, true) => rgb(127, 118, 222),
                (false, false) => OVER,
                (false, true) => SOFT,
            };
            s.rounded(*b, 10, bg);
            let ink = if primary { ON_BRAND } else { INK };
            draw(s, b.x + 14, b.y + centred(13, b.height), label, 13, ink);
            focus(s, *t, *b, 10);
        }
    }
    pub(super) fn paint_confirm(&self, s: &mut Surface) {
        let session = self.activity.session.as_ref();
        let asked = session.filter(|s| s.confirm);
        let card = asked.map(|session| (self.confirm_box(), session));
        crate::dialog::show(
            s,
            "activity question",
            &crate::dialog::QUESTION,
            self.appearance.tones.scrim_strong,
            card.map(|(card, session)| (card.0, (card, session))),
            |s, (card, session)| self.paint_end_question(s, session, &card),
        );
    }
    fn paint_end_question(
        &self,
        s: &mut Surface,
        session: &Session,
        (r, title, detail, cancel, confirm): &(Rect, Vec<String>, Vec<String>, Rect, Rect),
    ) {
        let (r, cancel, confirm) = (*r, *cancel, *confirm);
        let hover = |b: Rect| self.pointer.is_some_and(|(x, y)| b.contains(x, y));
        s.rounded(r, 14, ROOM);
        s.border(r, 14, 1, LINE);
        let mut y = r.y + 20;
        for line in title {
            confirm_title().draw(s, r.x + 20, y + 1, line, INK);
            y += 22;
        }
        y += 8;
        for line in detail {
            draw(s, r.x + 20, y + 1, line, 13, BODY);
            y += 19;
        }
        s.rounded(cancel, 10, if hover(cancel) { SOFT } else { OVER });
        let button = confirm_button();
        let y = cancel.y + centred(button.size(), cancel.height);
        button.draw(s, cancel.x + 14, y, web!("common.cancel"), INK);
        s.rounded(
            confirm,
            10,
            if hover(confirm) && !session.ending {
                rgb(230, 96, 102)
            } else {
                rgb(214, 76, 83)
            },
        );
        let end = if session.ending {
            web!("activities.ending")
        } else {
            web!("activities.end")
        };
        button.draw(s, confirm.x + 14, y, end, WHITE);
        for (t, b) in [(Target::Cancel, cancel), (Target::Confirm, confirm)] {
            if session.focus == Some(t) {
                s.border(b, 10, 2, LILAC)
            }
        }
    }
}
/// Tab through the app's stops, into the body and out of it again.
fn tab(s: &mut Session, order: &[Target], content: Rect, reverse: bool) {
    let n = order.len();
    if s.focus == Some(Target::Body) && s.body.tab(content, reverse) == Tab::Took {
        return;
    }
    let mut at = s.focus.and_then(|f| order.iter().position(|t| *t == f));
    for _ in 0..n {
        let next = match (at, reverse) {
            (None, false) => 0,
            (None, true) => n - 1,
            (Some(i), false) => (i + 1) % n,
            (Some(i), true) => (i + n - 1) % n,
        };
        at = Some(next);
        if order[next] != Target::Body {
            s.focus = Some(order[next]);
            return;
        }
        s.body.blur();
        if s.body.tab(content, reverse) == Tab::Took {
            s.focus = Some(Target::Body);
            return;
        }
    }
}
/// The line over the content while the room is out of reach or has said
/// something, the same over every kind of activity.
fn paint_status(s: &mut Surface, content: Rect, name: &str, text: &str) {
    let w = (16 + 18 + 8 + width(text, 13) + 16).min(content.width.saturating_sub(24));
    let r = Rect::new(
        content.x + (content.width.saturating_sub(w) / 2) as i32,
        content.y + 12,
        w,
        34,
    );
    s.rounded(
        Rect::new(r.x - 1, r.y + 1, r.width + 2, r.height + 3),
        11,
        Color::rgba(0, 0, 0, 80),
    );
    s.rounded(r, 10, OVER);
    s.border(r, 10, 1, LINE);
    icon(s, name, r.x + 16, r.y + 9, 16, LILAC);
    view::label(
        s,
        r.x + 42,
        r.y + centred(13, r.height),
        r.x + r.width as i32 - 12,
        text,
        13,
        INK,
    );
}
fn arrow(k: Key) -> (i32, i32) {
    match k {
        Key::Left => (-STEP, 0),
        Key::Right => (STEP, 0),
        Key::Up => (0, -STEP),
        _ => (0, STEP),
    }
}
