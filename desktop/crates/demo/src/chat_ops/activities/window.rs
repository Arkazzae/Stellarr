//! The running activity: its window, the room it can take, full screen,
//! the bar with its tools, settings and the host's menu, and every line
//! about the connection, loading or a failure. What runs inside is a
//! `Body`; this module only gives it a box and the input that is its own.
use super::consent::{device_icon, device_name, device_stop};
use super::*;
use stellarr_client::chat_ops::activities::{Device, dock};
use stellarr_client::voice::Controller;
use stellarr_ui::text::{Face, centred, line_count};

const MIN: (u32, u32) = (360, 260);
const STEP: i32 = 24;
const BAR: u32 = 40;
const FOOT: u32 = 80;
const DANGER_SOFT: Color = rgb(64, 40, 46);
const DANGER_LIT: Color = rgb(84, 46, 53);
/// `--palette-danger`: the dot on the Stop of a device in use.
const IN_USE: Color = rgb(242, 85, 90);
/// The places of the full-screen dock: 40 px each, 2 px apart.
const DOCK: i32 = 42;
/// `.act-rule` over a group of the settings, and the group's `.qm-caption`.
const RULE: i32 = 9;
const CAPTION: i32 = 30;
/// A line of a device's name in the settings: 13 px at the body's 1.6.
const NAME: u32 = 21;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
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
    /// From the room into the background.
    Hide,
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
impl Target {
    pub(super) fn docked(self) -> bool {
        matches!(self, Self::Exit | Self::Leave | Self::Stop(_))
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

pub(super) struct Parts {
    pub(super) frame: Rect,
    pub(super) content: Rect,
    pub(super) bar: Option<Rect>,
    pub(super) foot: Option<Rect>,
    pub(super) dock: Option<Rect>,
    pub(super) identity: Option<Rect>,
    /// The host's menu, over the bar.
    pub(super) menu: Option<Rect>,
    /// The settings, over the bar.
    pub(super) settings: Option<Rect>,
    /// In the settings: the devices the activity may ask for, and whether
    /// each is in use.
    pub(super) devices: Vec<(Device, bool, Rect)>,
    /// The card over content that is loading or failed, with its lines.
    pub(super) card: Option<(Rect, Vec<String>)>,
    pub(super) targets: Vec<(Target, Rect)>,
}

/// A box kept inside an area, no smaller than the minimum the area allows.
pub(super) fn fit_box(r: Rect, area: Rect) -> Rect {
    let w = r.width.clamp(MIN.0.min(area.width), area.width.max(1));
    let h = r.height.clamp(MIN.1.min(area.height), area.height.max(1));
    let x = r.x.clamp(area.x, area.x + (area.width - w) as i32);
    let y = r.y.clamp(area.y, area.y + (area.height - h) as i32);
    Rect::new(x, y, w, h)
}
/// The dock rule's explanation, wrapped to the settings of a width.
fn dock_detail(w: u32) -> Vec<&'static str> {
    wrap(
        web!("activities.dockAlwaysDetail"),
        12,
        w.saturating_sub(12 + 30 + 10),
    )
    .filter(|l| !l.is_empty())
    .collect()
}
/// ConfirmDialog's `.body h2` is 20 px at 700; the card's 22 px lines keep
/// it at 16 for now. Its buttons are 14 px at 550.
pub(super) fn confirm_title() -> Face {
    Face::new(16, 700)
}
pub(super) fn confirm_button() -> Face {
    Face::new(14, 550)
}
/// The question before ending, as it is shown.
#[derive(Clone)]
struct EndQuestion {
    /// Its box, its title and what it says by line, and its two buttons.
    card: (Rect, Vec<String>, Vec<String>, Rect, Rect),
    ending: bool,
    focus: Option<Target>,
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
    fn window_area(&self) -> Rect {
        let g = &self.geometry;
        Rect::new(8, 8, g.w.saturating_sub(16), g.h.saturating_sub(16))
    }
    pub(super) fn session_parts(&self) -> Option<Parts> {
        let mode = self.activity_mode()?;
        let s = self.activity.session.as_ref()?;
        let g = &self.geometry;
        let mut targets = vec![];
        let wide = g.w >= 768;
        let mut parts = match mode {
            // In the background nothing of it is on screen; the rail's row
            // brings it back.
            Mode::Hidden => return None,
            Mode::Window => {
                let frame = fit_box(s.frame, self.window_area());
                let bar = Rect::new(frame.x, frame.y, frame.width, BAR);
                let mut x = frame.x + frame.width as i32 - 6;
                let buttons = [
                    Target::Close,
                    Target::Maximize,
                    Target::Minimize,
                    Target::Full,
                ];
                let tools = tools(s, true);
                for t in buttons.into_iter().chain(tools.into_iter().rev()) {
                    x -= 30;
                    targets.push((t, Rect::new(x, frame.y + 5, 30, 30)));
                    x -= 2;
                }
                targets.push((
                    Target::Grab,
                    Rect::new(frame.x, frame.y, (x - frame.x).max(0) as u32, BAR),
                ));
                targets.push((
                    Target::Size,
                    Rect::new(
                        frame.x + frame.width as i32 - 18,
                        frame.y + frame.height as i32 - 18,
                        18,
                        18,
                    ),
                ));
                Parts {
                    frame,
                    content: Rect::new(
                        frame.x,
                        frame.y + BAR as i32,
                        frame.width,
                        frame.height - BAR,
                    ),
                    bar: Some(bar),
                    foot: None,
                    dock: None,
                    identity: None,
                    menu: None,
                    settings: None,
                    devices: vec![],
                    card: None,
                    targets,
                }
            }
            Mode::Room => {
                let frame = self.room_column();
                let foot = Rect::new(
                    frame.x,
                    frame.y + frame.height as i32 - FOOT as i32,
                    frame.width,
                    FOOT,
                );
                let narrow = frame.width < 640;
                let pad = if narrow { 10 } else { 20 };
                let mut right = foot.x + foot.width as i32 - pad;
                let host = s.voice() && s.presence.host;
                if host {
                    right -= 28;
                    targets.push((Target::More, Rect::new(right, foot.y + 12 + 3, 28, 44)));
                }
                let lw = if narrow {
                    40
                } else {
                    14 + 16 + 7 + leave_face().width(leave_label(s)) + if host { 10 } else { 14 }
                };
                right -= lw as i32;
                targets.push((Target::Leave, Rect::new(right, foot.y + 15, lw, 44)));
                right -= 13;
                let mut buttons = vec![Target::Full];
                if !s.voice() && wide {
                    buttons.push(Target::Restore);
                }
                buttons.push(Target::Hide);
                for t in buttons {
                    right -= 40;
                    targets.push((t, Rect::new(right, foot.y + 17, 40, 40)));
                    right -= 4;
                }
                // The tools stand right after the name, as on the web; a
                // narrow bar keeps only the settings, which hold the mute.
                let tools = tools(s, !narrow);
                let tools_w = tools.len() as i32 * 44;
                let left = foot.x + pad;
                let line = Self::identity_line(s);
                let text_w =
                    id_face()
                        .width(&s.handle.title)
                        .max(if narrow { 0 } else { width(&line, 12) });
                let room = (right - 8 - tools_w - left).clamp(0, 360) as u32;
                let id_w = (7 + 34 + 10 + text_w + 12).min(room);
                let identity = Rect::new(left, foot.y + 12, id_w, 50);
                let mut x = left + if id_w >= 50 { id_w as i32 + 8 } else { 0 };
                for t in tools {
                    targets.push((t, Rect::new(x, foot.y + 17, 40, 40)));
                    x += 44;
                }
                let menu = (s.menu && host).then(|| {
                    let more = targets.iter().find(|(t, _)| *t == Target::More).unwrap().1;
                    let w = 288.min(frame.width.saturating_sub(16));
                    let note = self.handover();
                    let h = 4 + 36 + 36 + 6 + line_count(&note, 12, w - 16) * 17 + 8;
                    let r = Rect::new(
                        (more.x + more.width as i32 - w as i32).max(frame.x + 8),
                        more.y - 8 - h as i32,
                        w,
                        h,
                    );
                    targets.push((Target::Change, Rect::new(r.x + 4, r.y + 4, w - 8, 36)));
                    targets.push((Target::End, Rect::new(r.x + 4, r.y + 40, w - 8, 36)));
                    r
                });
                Parts {
                    frame,
                    content: Rect::new(
                        frame.x + 16,
                        frame.y + 12,
                        frame.width.saturating_sub(32),
                        frame.height.saturating_sub(FOOT + 12),
                    ),
                    bar: None,
                    foot: Some(foot),
                    dock: None,
                    identity: Some(identity),
                    menu,
                    settings: None,
                    devices: vec![],
                    card: None,
                    targets,
                }
            }
            Mode::Stage => self.stage_parts(s, targets),
            Mode::Full => {
                let frame = Rect::new(0, 0, g.w, g.h);
                let dock = s.dock.then(|| {
                    let (r, buttons) = self.dock_box();
                    targets.extend(buttons);
                    r
                });
                Parts {
                    frame,
                    content: frame,
                    bar: None,
                    foot: None,
                    dock,
                    identity: None,
                    menu: None,
                    settings: None,
                    devices: vec![],
                    card: None,
                    targets,
                }
            }
        };
        self.content_card(s, &mut parts);
        self.settings_box(s, &mut parts);
        Some(parts)
    }
    /// The dock at the bottom of full screen, where it shows when it shows:
    /// the Stop of each device in use, then the way back and out.
    pub(super) fn dock_box(&self) -> (Rect, Vec<(Target, Rect)>) {
        let g = &self.geometry;
        let stops = self.activity.session.as_deref().map(stops);
        let stops = stops.unwrap_or_default();
        // A line of 9 px with its space parts them.
        let line = if stops.is_empty() { 0 } else { 9 };
        let w = 8 + line + (stops.len() as i32 + 2) * DOCK;
        let r = Rect::new((g.w as i32 - w) / 2, g.h as i32 - 14 - 50, w as u32, 50);
        let mut x = r.x + 5;
        let mut buttons = vec![];
        for t in stops.into_iter().chain([Target::Exit, Target::Leave]) {
            if t == Target::Exit {
                x += line;
            }
            buttons.push((t, Rect::new(x, r.y + 5, 40, 40)));
            x += DOCK;
        }
        (r, buttons)
    }
    /// The card over content that is loading or failed. A failure offers a
    /// reload and the way out.
    fn content_card(&self, s: &Session, parts: &mut Parts) {
        let Some(state) = s.state(self.activity.clock) else {
            return;
        };
        let c = parts.content;
        let w = 360.min(c.width.saturating_sub(32));
        let (lines, buttons) = match &state {
            Ok(()) => (vec![web!("common.loading").to_owned()], vec![]),
            Err(reason) => (
                wrap(reason, 14, w.saturating_sub(40))
                    .filter(|l| !l.is_empty())
                    .map(str::to_owned)
                    .collect(),
                vec![
                    (Target::Retry, web!("activities.reload")),
                    (Target::Quit, leave_label(s)),
                ],
            ),
        };
        let h = 20
            + 24
            + 12
            + lines.len() as u32 * 20
            + if buttons.is_empty() { 20 } else { 16 + 36 + 20 };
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
    /// The activity's settings, over its bar, in the web client's order:
    /// the game's sound, the call's volume, the dock's rule, a reload and
    /// the voice settings. The call's rows are there only in a call.
    fn settings_box(&self, s: &Session, parts: &mut Parts) {
        let Some(button) = parts
            .targets
            .iter()
            .find(|(t, _)| *t == Target::Settings)
            .map(|(_, r)| *r)
            .filter(|_| s.settings)
        else {
            return;
        };
        let f = parts.frame;
        let w = 288.min(f.width.saturating_sub(16));
        let row = w.saturating_sub(12);
        // Each row from the box's top; the game's sound is under its words.
        let mut rows = vec![
            (Target::Volume, Rect::new(12, 78, w.saturating_sub(24), 20)),
            (Target::Mute, Rect::new(6, 106, row, 32)),
        ];
        let mut y = 138;
        if s.voice() && self.voice.is_some() {
            let track = Rect::new(12, y + 32, w.saturating_sub(24), 20);
            rows.push((Target::CallVolume, track));
            y += 56;
        }
        // A caption, then a row for each device it may ask for.
        let mut devices = vec![];
        let listed = s.body.devices();
        if !listed.is_empty() {
            y += RULE + CAPTION;
            for (device, used) in listed {
                let (lines, end) = device_words(device, used, row);
                let h = 36.max(lines.len() as u32 * NAME + 4);
                if used {
                    let button =
                        Rect::new(6 + end, y + (h as i32 - 28) / 2, row - 8 - end as u32, 28);
                    rows.push((Target::StopListed(device), button));
                }
                devices.push((device, used, Rect::new(6, y, row, h)));
                y += h as i32;
            }
        }
        let dock = 8 + 18 + dock_detail(w).len() as u32 * 16 + 8;
        rows.push((Target::DockAlways, Rect::new(6, y + 7, row, dock)));
        y += 7 + dock as i32;
        rows.push((Target::Reload, Rect::new(6, y + 7, row, 36)));
        y += 7 + 36;
        if s.voice() {
            rows.push((Target::VoiceSettings, Rect::new(6, y, row, 36)));
            y += 36;
        }
        let h = (y + 6) as u32;
        let x = button
            .x
            .clamp(f.x + 8, (f.x + f.width as i32 - 8 - w as i32).max(f.x + 8));
        // Under the window's title bar, over the room's bar; always on screen.
        let y = if parts.bar.is_some() {
            button.y + button.height as i32 + 6
        } else {
            button.y - 8 - h as i32
        };
        let bottom = self.geometry.h as i32 - 8 - h as i32;
        let r = Rect::new(x, y.clamp(8, bottom.max(8)), w, h);
        let placed = |at: Rect| Rect::new(r.x + at.x, r.y + at.y, at.width, at.height);
        parts
            .targets
            .extend(rows.into_iter().map(|(t, at)| (t, placed(at))));
        parts.devices = devices
            .into_iter()
            .map(|(device, used, at)| (device, used, placed(at)))
            .collect();
        parts.settings = Some(r);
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
        if s.presence.offline {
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
        if s.drag.is_some() {
            return Some(Cursor::Pointer);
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
            Some(Target::Body) => Some(s.body.cursor(parts.content, xy)),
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
        if let Some(t) = parts
            .targets
            .iter()
            .rev()
            .find(|(_, r)| r.contains(x, y))
            .map(|(t, _)| *t)
        {
            return Some(t);
        }
        if Self::activity_popup(parts, (x, y)) || !parts.content.contains(x, y) {
            return None;
        }
        if parts.dock.is_some_and(|d| d.contains(x, y)) || parts.card.is_some() {
            return None;
        }
        Some(Target::Body)
    }
    /// The stops in the order Tab visits them: the body, then the app's.
    pub(super) fn session_order(&self, parts: &Parts) -> Vec<Target> {
        let mut order = vec![];
        if parts.card.is_none() {
            order.push(Target::Body);
        }
        order.extend(
            parts
                .targets
                .iter()
                .map(|(t, _)| *t)
                .filter(|t| *t != Target::Size),
        );
        order
    }
    pub(super) fn session_event(&mut self, event: &Event, now: u64) -> bool {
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
            return self.stage_controls_event(event, now);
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
        let always = self.activity.dock_always;
        let s = self.activity.session.as_mut().unwrap();
        let content = parts.content;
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
                    let held = s.body.holds_edge() && !always;
                    if held {
                        s.dock_until = 0;
                    }
                    s.near = if held {
                        parts.dock.is_some_and(|d| d.contains(*x, *y))
                    } else {
                        *y >= g_h - 96
                    };
                    s.dock = s.near || s.dock_until > now || s.focus.is_some_and(Target::docked);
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
                return mode == Mode::Full;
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
                    if !t.slider() {
                        self.activity.frame = Some(s.frame);
                    }
                    if t == Target::CallVolume {
                        keep_call_volume(&mut self.voice);
                    }
                    s.pressed = None;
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
            Event::Scroll(_) => {
                if hit == Some(Target::Body) {
                    s.body.input(content, event, pointer, &s.handle);
                    return true;
                }
                return within(pointer);
            }
            Event::Blur => {
                s.drag = None;
                s.pressed = None;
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
                if mode == Mode::Full {
                    s.dock = s.near || s.focus.is_some_and(Target::docked) || s.dock_until > now;
                }
            }
            Event::Key(Key::Enter | Key::Submit) if s.focus.is_some_and(|f| f != Target::Body) => {
                fire = s.focus
            }
            Event::Text(t) if t == " " && s.focus.is_some_and(|f| f != Target::Body) => {
                fire = s.focus
            }
            Event::Key(k @ (Key::Left | Key::Right)) if s.focus.is_some_and(Target::slider) => {
                let step = if *k == Key::Left { -5 } else { 5 };
                let t = s.focus.unwrap();
                let level = match t {
                    Target::Volume => s.volume,
                    _ => self.voice.as_ref().map_or(0, |v| v.position(1)),
                };
                let level = (i32::from(level) + step).clamp(0, 100) as u8;
                slide(s, &mut self.voice, t, level);
                if t == Target::CallVolume {
                    keep_call_volume(&mut self.voice);
                }
            }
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
                self.activity.frame = Some(s.frame);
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
                self.activity.frame = Some(s.frame);
            }
            // Every other key the activity has is the body's.
            _ if parts.card.is_none() => {
                let used = s.body.input(content, event, pointer, &s.handle);
                if used && s.body.focused() {
                    s.focus = Some(Target::Body);
                }
            }
            _ => {}
        }
        if let Some(t) = fire {
            self.session_fire(t, now)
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
            self.session_fire(t, 0)
        }
    }
    pub(super) fn session_fire(&mut self, t: Target, now: u64) {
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
            self.more_settings(0);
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
        let wide = self.geometry.w >= 768;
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
            Target::Minimize | Target::Hide => {
                if s.mode == Mode::Window {
                    self.activity.frame = Some(s.frame);
                }
                s.mode = Mode::Hidden;
                s.focused = false;
                s.focus = None;
                s.body.blur();
            }
            Target::Maximize => {
                self.activity.frame = Some(s.frame);
                s.mode = Mode::Room;
            }
            Target::Restore => s.mode = Mode::Window,
            Target::Show => {
                s.mode = if !s.voice() && wide {
                    Mode::Window
                } else {
                    Mode::Room
                }
            }
            Target::Full => {
                s.before = s.mode;
                s.mode = Mode::Full;
                // The dock shows a moment, unless the activity keeps the edge.
                let held = s.body.holds_edge() && !always;
                s.dock = !held;
                s.dock_until = if held { 0 } else { now + 2500 };
                s.focus = None;
            }
            Target::Exit => s.mode = s.before,
            Target::Close | Target::Leave | Target::Quit => self.leave_activity(),
            Target::More => s.menu = !s.menu,
            Target::Settings => s.settings = !s.settings,
            Target::Stop(device) | Target::StopListed(device) => {
                s.body.stop_device(device);
                // Its button goes with it.
                if s.focus == Some(t) {
                    s.focus = Some(Target::Settings);
                }
            }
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
        let lit = |t: Target| hover == Some(t) || (session.focused && session.focus == Some(t));
        let focus = |s: &mut Surface, t: Target, r: Rect, radius: u32| {
            if session.focused && session.focus == Some(t) {
                s.border(r, radius, 2, LILAC)
            }
        };
        let f = parts.frame;
        let backdrop = session.body.backdrop();
        let mode = self.activity_mode();
        match mode {
            Some(Mode::Full) => {
                s.fill(f, backdrop);
            }
            _ if parts.bar.is_some() => {
                s.rounded(
                    Rect::new(f.x - 2, f.y + 2, f.width + 4, f.height + 8),
                    16,
                    Color::rgba(0, 0, 0, 70),
                );
                s.rounded(f, 12, PANEL);
            }
            _ => s.fill(f, ROOM),
        }
        if parts.bar.is_none() && mode != Some(Mode::Full) {
            s.rounded(parts.content, 10, backdrop);
        } else if let Some(bar) = parts.bar {
            s.with_clip(parts.content, |s| {
                s.rounded(
                    Rect::new(
                        f.x,
                        parts.content.y - 12,
                        f.width,
                        parts.content.height + 12,
                    ),
                    12,
                    backdrop,
                )
            });
            s.fill(Rect::new(bar.x, bar.y + BAR as i32 - 1, bar.width, 1), LINE);
            self.activity_mark(
                s,
                &session.handle.install,
                &session.handle.title,
                bar.x + 10,
                bar.y + 9,
                22,
            );
            let grab = parts
                .targets
                .iter()
                .find(|(t, _)| *t == Target::Grab)
                .unwrap()
                .1;
            // GIPHY's mark, owed while GIPHY's pictures show, ends the title.
            let giphy = session.body.giphy() && grab.width >= 40 + 60 + page::GIPHY.0 + 14;
            let end = grab.x + grab.width as i32 - 6;
            let end = if giphy {
                end - page::GIPHY.0 as i32 - 8
            } else {
                end
            };
            // `.act-window-title`: 14 px at 600, over the bar's rule.
            view::label_face(
                s,
                bar.x + 40,
                bar.y + centred(14, BAR - 1),
                end,
                &session.handle.title,
                Face::new(14, 600),
                INK,
            );
            if giphy {
                page::paint_giphy(s, end + 8, bar.y + 12);
            }
            focus(
                s,
                Target::Grab,
                Rect::new(grab.x + 4, grab.y + 4, grab.width.saturating_sub(8), 32),
                6,
            );
            s.border(f, 12, 1, LINE);
        }
        self.paint_content(s, &parts, hover);
        // The dock goes under its own buttons.
        if let Some(d) = parts.dock {
            s.rounded(
                Rect::new(d.x - 2, d.y + 2, d.width + 4, d.height + 8),
                20,
                Color::rgba(0, 0, 0, 90),
            );
            s.rounded(d, 18, OVER);
            s.border(d, 18, 1, LINE);
            let exit = parts.targets.iter().find(|(t, _)| *t == Target::Exit);
            if let Some((_, r)) = exit.filter(|(_, r)| r.x > d.x + 5) {
                s.fill(Rect::new(r.x - 6, d.y + 14, 1, 22), LINE);
            }
        }
        self.paint_tools(s, &parts, session, &lit, &focus);
        if let Some(foot) = parts.foot {
            self.paint_foot(s, foot, &parts, session, &lit);
        }
        if parts.dock.is_some() {
            let r = parts
                .targets
                .iter()
                .find(|(t, _)| *t == Target::Leave)
                .unwrap()
                .1;
            if lit(Target::Leave) {
                s.rounded(r, 12, DANGER_SOFT)
            }
            icon(s, "signout", r.x + 11, r.y + 11, 18, RED);
            focus(s, Target::Leave, r, 12);
        }
        if let Some(r) = parts.settings {
            self.paint_settings(s, r, &parts, session, &lit, &focus);
        }
    }
    /// The icons among the targets: the window's buttons and the tools.
    pub(super) fn paint_tools(
        &self,
        s: &mut Surface,
        parts: &Parts,
        session: &Session,
        lit: &dyn Fn(Target) -> bool,
        focus: &dyn Fn(&mut Surface, Target, Rect, u32),
    ) {
        let hover_bg = if parts.dock.is_some() { SOFT } else { OVER };
        let radius = if parts.bar.is_some() { 6 } else { 12 };
        for (t, r) in &parts.targets {
            let name = match t {
                Target::Minimize | Target::Hide => "minimize",
                Target::Maximize => "maximize",
                Target::Close => "x",
                Target::Restore => "restore",
                Target::Full => "expand",
                Target::Exit => "collapse",
                Target::Settings => "sliders",
                Target::Sound if session.muted => "volumeCross",
                Target::Sound => "sound",
                Target::Stop(device) => {
                    self.paint_stop(s, *device, *r, radius, lit(*t));
                    focus(s, *t, *r, radius);
                    continue;
                }
                _ => continue,
            };
            let on = *t == Target::Settings && session.settings;
            if lit(*t) || on {
                s.rounded(*r, radius, hover_bg)
            }
            let size = if r.width >= 40 { 18 } else { 16 };
            let color = if *t == Target::Sound && session.muted {
                RED
            } else if lit(*t) || on {
                INK
            } else {
                BODY
            };
            icon(
                s,
                name,
                r.x + (r.width as i32 - size as i32) / 2,
                r.y + (r.height as i32 - size as i32) / 2,
                size,
                color,
            );
            focus(s, *t, *r, radius);
        }
    }
    /// The Stop of a device in use, lit with a dot, as `.vc-btn.on.act-rec`.
    fn paint_stop(&self, s: &mut Surface, device: Device, r: Rect, radius: u32, hover: bool) {
        s.rounded(r, radius, if hover { OVER } else { BRAND });
        let size = if r.width >= 40 { 18 } else { 16 };
        let inset = (r.width as i32 - size as i32) / 2;
        let ink = if hover { INK } else { ON_BRAND };
        icon(s, device_icon(device), r.x + inset, r.y + inset, size, ink);
        let (right, top) = if r.width >= 40 { (8, 7) } else { (4, 4) };
        let dot = Rect::new(r.x + r.width as i32 - right - 7, r.y + top, 7, 7);
        s.rounded(Rect::new(dot.x - 2, dot.y - 2, 11, 11), 6, OVER);
        s.rounded(dot, 4, IN_USE);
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
            None => {
                let over = self.pointer.filter(|_| hover == Some(Target::Body));
                let keyed = session.focused && session.focus == Some(Target::Body);
                s.with_clip(parts.content, |s| {
                    session.body.paint(s, parts.content, over, keyed)
                });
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
        let failed = parts.targets.iter().any(|(t, _)| *t == Target::Retry);
        s.rounded(r, 14, ROOM);
        s.border(r, 14, 1, LINE);
        let name = if failed { "warning" } else { "game" };
        icon(
            s,
            name,
            r.x + 20,
            r.y + 20,
            24,
            if failed { RED } else { LILAC },
        );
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
    pub(super) fn paint_settings(
        &self,
        s: &mut Surface,
        r: Rect,
        parts: &Parts,
        session: &Session,
        lit: &dyn Fn(Target) -> bool,
        focus: &dyn Fn(&mut Surface, Target, Rect, u32),
    ) {
        let at = |t: Target| parts.targets.iter().find(|(k, _)| *k == t).map(|(_, r)| *r);
        s.rounded(
            Rect::new(r.x - 1, r.y + 2, r.width + 2, r.height + 4),
            13,
            Color::rgba(0, 0, 0, 80),
        );
        s.rounded(r, 12, OVER);
        s.border(r, 12, 1, LINE);
        let end = r.x + r.width as i32 - 12;
        // `.qm-head b`: 13 px at 600.
        let title = web!("activities.settings");
        view::label_face(s, r.x + 12, r.y + 12, end, title, Face::new(13, 600), INK);
        let detail = web!("activities.settingsDetail");
        view::label(s, r.x + 12, r.y + 32, end, detail, 12, DIM);
        // A slider with its name and value over it: `.act-field > span` is
        // 12 px at 600, its `output` 500 with tabular figures.
        let slider =
            |s: &mut Surface, t: Target, track: Rect, name: &str, value: &str, level: u8| {
                Face::new(12, 600).draw(s, r.x + 12, track.y - 22, name, BODY);
                let face = Face::new(12, 500).tabular();
                face.draw(s, end - face.width(value) as i32, track.y - 22, value, DIM);
                let fill = track.width * u32::from(level) / 100;
                let line = Rect::new(track.x, track.y + 8, track.width, 4);
                s.rounded(line, 2, FIELD);
                let tint = if t == Target::Volume && session.muted {
                    DIM
                } else {
                    BRAND
                };
                s.rounded(Rect::new(line.x, line.y, fill, 4), 2, tint);
                let knob = Rect::new(track.x + fill as i32 - 7, track.y + 3, 14, 14);
                s.rounded(knob, 7, if lit(t) { WHITE } else { INK });
                focus(s, t, knob, 7);
            };
        // A box to tick, its name, and what it means under it.
        let check =
            |s: &mut Surface, t: Target, row: Rect, on: bool, name: &str, lines: &[&str]| {
                if lit(t) {
                    s.rounded(row, 8, SOFT)
                }
                let tick = Rect::new(row.x + 6, row.y + 8, 16, 16);
                if on {
                    s.rounded(tick, 4, BRAND);
                    icon(s, "check", tick.x + 2, tick.y + 2, 12, ON_BRAND);
                } else {
                    s.border(tick, 4, 1, DIM);
                }
                draw(s, row.x + 30, row.y + 8, name, 13, INK);
                for (i, line) in lines.iter().enumerate() {
                    draw(s, row.x + 30, row.y + 28 + i as i32 * 16, line, 12, DIM);
                }
                focus(s, t, row, 8);
            };
        let rule = |s: &mut Surface, y: i32| s.fill(Rect::new(r.x + 1, y, r.width - 2, 1), LINE);
        let item = |s: &mut Surface, t: Target, row: Rect, name: &str, label: &str| {
            if lit(t) {
                s.rounded(row, 8, SOFT)
            }
            icon(s, name, row.x + 8, row.y + 10, 15, BODY);
            draw(s, row.x + 32, row.y + 10, label, 13, INK);
            focus(s, t, row, 8);
        };
        let value = if session.muted {
            web!("activities.gameMuted").to_owned()
        } else {
            format!("{}%", session.volume)
        };
        if let Some(track) = at(Target::Volume) {
            let name = web!("activities.gameAudio");
            slider(s, Target::Volume, track, name, &value, session.volume);
        }
        if let Some(row) = at(Target::Mute) {
            let name = web!("activities.gameMute");
            check(s, Target::Mute, row, session.muted, name, &[]);
        }
        if let (Some(track), Some(v)) = (at(Target::CallVolume), self.voice.as_ref()) {
            rule(s, track.y - 29);
            let level = v.position(1);
            let name = web!("activities.callVolume");
            slider(
                s,
                Target::CallVolume,
                track,
                name,
                &format!("{level}%"),
                level,
            );
        }
        if let Some((_, _, first)) = parts.devices.first() {
            let top = first.y - CAPTION;
            rule(s, top - 5);
            // `.qm-caption`: 11 px at 600, its line box 8 px from the top.
            let caption = web!("activities.devicesUsed");
            let y = top + 8 + centred(11, 18);
            Face::new(11, 600).draw(s, r.x + 14, y, caption, DIM);
        }
        for (device, used, row) in &parts.devices {
            let middle = row.y + row.height as i32 / 2;
            icon(s, device_icon(*device), row.x + 8, middle - 8, 16, BODY);
            let (lines, end) = device_words(*device, *used, row.width);
            let rest = NAME * (lines.len() as u32).saturating_sub(1);
            let mut y = row.y + centred(13, row.height - rest);
            for line in lines {
                draw(s, row.x + 34, y, &line, 13, BODY);
                y += NAME as i32;
            }
            let t = Target::StopListed(*device);
            let Some(b) = at(t).filter(|_| *used) else {
                let idle = web!("activities.deviceIdle");
                let y = row.y + centred(12, row.height);
                Face::new(12, 400).draw(s, row.x + end, y, idle, DIM);
                continue;
            };
            s.rounded(b, 8, if lit(t) { OVER } else { SOFT });
            let label = Face::new(12, 600);
            let y = b.y + centred(12, b.height);
            label.draw(s, b.x + 10, y, device_stop(*device), INK);
            focus(s, t, b, 8);
        }
        if let Some(row) = at(Target::DockAlways) {
            rule(s, row.y - 4);
            let name = web!("activities.dockAlways");
            let always = self.activity.dock_always;
            check(
                s,
                Target::DockAlways,
                row,
                always,
                name,
                &dock_detail(r.width),
            );
        }
        if let Some(row) = at(Target::Reload) {
            rule(s, row.y - 4);
            item(s, Target::Reload, row, "refresh", web!("activities.reload"));
        }
        if let Some(row) = at(Target::VoiceSettings) {
            let label = web!("activities.voiceSettings");
            item(s, Target::VoiceSettings, row, "gear", label);
        }
    }
    pub(super) fn paint_foot(
        &self,
        s: &mut Surface,
        foot: Rect,
        parts: &Parts,
        session: &Session,
        lit: &dyn Fn(Target) -> bool,
    ) {
        // On the stage the web drops words by the stage's width; the room's
        // bar has its own rule and a line before the way out.
        let stage = self.activity_mode() == Some(Mode::Stage);
        let (second, word) = if stage {
            self.stage_words()
        } else {
            (foot.width >= 640, foot.width >= 640)
        };
        // GIPHY's mark, owed while GIPHY's pictures show, after the tools
        // when there is room for it.
        let of = |ts: &[Target]| -> Vec<Rect> {
            let rs = parts.targets.iter().filter(|(t, _)| ts.contains(t));
            rs.map(|(_, r)| *r).collect()
        };
        // The settings end the tools.
        let tools = of(&[Target::Settings]);
        let buttons = of(&[Target::Full, Target::Restore, Target::Hide]);
        if session.body.giphy()
            && let Some(from) = tools.iter().map(|r| r.x + r.width as i32).max()
            && let Some(to) = buttons.iter().map(|r| r.x).min()
            && to - from >= page::GIPHY.0 as i32 + 16
        {
            page::paint_giphy(s, from + 8, foot.y + 17 + (40 - page::GIPHY.1 as i32) / 2);
        }
        if let Some(r) = parts.identity.filter(|r| r.width >= 50) {
            let line = Self::identity_line(session);
            s.rounded(r, 16, OVER);
            s.border(r, 16, 1, LINE);
            self.activity_mark(
                s,
                &session.handle.install,
                &session.handle.title,
                r.x + 7,
                r.y + 8,
                34,
            );
            let end = r.x + r.width as i32 - 12;
            // Narrower than a word, the mark is alone.
            let words = end - (r.x + 51) >= 12;
            let title = &session.handle.title;
            if words && second {
                view::label_face(s, r.x + 51, r.y + 8, end, title, id_face(), INK);
                view::label(s, r.x + 51, r.y + 26, end, &line, 12, DIM);
            } else if words {
                view::label_face(s, r.x + 51, r.y + 15, end, title, id_face(), INK);
            }
        }
        let leave = parts
            .targets
            .iter()
            .find(|(t, _)| *t == Target::Leave)
            .unwrap()
            .1;
        let more = parts
            .targets
            .iter()
            .find(|(t, _)| *t == Target::More)
            .map(|(_, r)| *r);
        if !stage {
            s.fill(Rect::new(leave.x - 7, foot.y + 25, 1, 24), LINE);
        }
        let pill = Rect::new(
            leave.x,
            leave.y,
            leave.width + more.map_or(0, |m| m.width),
            44,
        );
        s.rounded(pill, 14, DANGER_SOFT);
        if lit(Target::Leave) {
            s.with_clip(leave, |s| s.rounded(pill, 14, DANGER_LIT));
        }
        if let Some(m) = more {
            if lit(Target::More) || session.menu {
                s.with_clip(m, |s| s.rounded(pill, 14, DANGER_LIT));
            }
            s.fill(
                Rect::new(m.x, m.y + 8, 1, 28),
                Color::rgba(255, 131, 136, 70),
            );
            icon(s, "caretUp", m.x + 8, m.y + 16, 12, RED);
        }
        icon(s, "signout", leave.x + 14, leave.y + 14, 16, RED);
        if word {
            let y = leave.y + centred(13, leave.height);
            leave_face().draw(s, leave.x + 37, y, leave_label(session), RED);
        }
        if session.focused && session.focus == Some(Target::Leave) {
            s.border(leave, 14, 2, LILAC)
        }
        if let Some(m) = more
            && session.focused
            && session.focus == Some(Target::More)
        {
            s.border(m, 14, 2, LILAC)
        }
        if let Some(m) = parts.menu {
            s.rounded(
                Rect::new(m.x - 1, m.y + 2, m.width + 2, m.height + 4),
                13,
                Color::rgba(0, 0, 0, 80),
            );
            s.rounded(m, 12, OVER);
            s.border(m, 12, 1, LINE);
            let change = parts
                .targets
                .iter()
                .find(|(t, _)| *t == Target::Change)
                .unwrap()
                .1;
            if lit(Target::Change) {
                s.rounded(change, 8, SOFT)
            }
            icon(s, "game", change.x + 10, change.y + 10, 15, INK);
            draw(
                s,
                change.x + 34,
                change.y + 10,
                web!("activities.change"),
                13,
                INK,
            );
            if session.focused && session.focus == Some(Target::Change) {
                s.border(change, 8, 2, LILAC)
            }
            let end = parts
                .targets
                .iter()
                .find(|(t, _)| *t == Target::End)
                .unwrap()
                .1;
            if lit(Target::End) {
                s.rounded(end, 8, DANGER_SOFT)
            }
            icon(s, "stop", end.x + 10, end.y + 10, 15, RED);
            draw(
                s,
                end.x + 34,
                end.y + 10,
                web!("activities.endForAll"),
                13,
                RED,
            );
            if session.focused && session.focus == Some(Target::End) {
                s.border(end, 8, 2, LILAC)
            }
            for (i, line) in wrap(&self.handover(), 12, m.width - 16).enumerate() {
                draw(s, m.x + 8, end.y + 42 + i as i32 * 17, line, 12, DIM);
            }
        }
    }
    /// The question before ending. It leaves as it came even when the
    /// activity itself is gone already.
    pub(super) fn paint_confirm(&self, s: &mut Surface) {
        let session = self.activity.session.as_ref();
        let asked = session.filter(|s| s.confirm).map(|session| EndQuestion {
            card: self.confirm_box(),
            ending: session.ending,
            focus: session.focus,
        });
        crate::dialog::show(
            s,
            "activity question",
            &crate::dialog::QUESTION,
            Color::rgba(0, 0, 0, 150),
            asked,
            |question| question.card.0,
            |s, question| self.paint_end_question(s, question),
        );
    }
    fn paint_end_question(&self, s: &mut Surface, question: &EndQuestion) {
        let (r, title, detail, cancel, confirm) = &question.card;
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
            if hover(confirm) && !question.ending {
                rgb(230, 96, 102)
            } else {
                rgb(214, 76, 83)
            },
        );
        let end = if question.ending {
            web!("activities.ending")
        } else {
            web!("activities.end")
        };
        button.draw(s, confirm.x + 14, y, end, WHITE);
        for (t, b) in [(Target::Cancel, cancel), (Target::Confirm, confirm)] {
            if question.focus == Some(t) {
                s.border(b, 10, 2, LILAC)
            }
        }
    }
}
/// A device's row in the settings, `row` wide: its name in the lines it
/// takes, and where its Stop or the word that it is not in use begins.
fn device_words(device: Device, used: bool, row: u32) -> (Vec<String>, i32) {
    let right = if used {
        Face::new(12, 600).width(device_stop(device)) + 20
    } else {
        Face::new(12, 400).width(web!("activities.deviceIdle"))
    };
    let end = row.saturating_sub(8 + right);
    let lines = Face::regular(13).wrap(device_name(device), end.saturating_sub(34 + 10));
    let lines = lines.filter(|l| !l.is_empty()).map(str::to_owned);
    (lines.collect(), end as i32)
}
/// The Stop of each device the activity uses.
fn stops(s: &Session) -> Vec<Target> {
    let used = s.body.devices().into_iter().filter(|(_, used)| *used);
    used.map(|(device, _)| Target::Stop(device)).collect()
}
/// The tools of a bar, in the web's order; one short of space leaves out the
/// sound switch, which the settings hold too, but never a Stop.
pub(super) fn tools(s: &Session, sound: bool) -> Vec<Target> {
    let mut tools = vec![];
    if sound {
        tools.push(Target::Sound);
    }
    tools.extend(stops(s));
    tools.push(Target::Settings);
    tools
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
/// The volume a point on the slider stands for.
pub(super) fn volume_at(track: Rect, x: i32) -> u8 {
    ((x - track.x).clamp(0, track.width as i32) as u32 * 100 / track.width.max(1)) as u8
}
/// The call's volume is kept at once, as the web keeps it; the voice
/// settings' other unsaved changes stay unsaved.
pub(super) fn keep_call_volume(voice: &mut Option<Controller>) {
    if let Some(v) = voice {
        v.save_output_volume()
    }
}
/// Sets what a slider stands for: the game's volume, or the call's, which
/// is the voice settings' own.
pub(super) fn slide(s: &mut Session, voice: &mut Option<Controller>, t: Target, level: u8) {
    match t {
        Target::Volume => set_volume(s, level),
        _ => {
            if let Some(v) = voice {
                v.set_position(1, level)
            }
        }
    }
}
/// A new volume unmutes, as on the web.
fn set_volume(s: &mut Session, volume: u8) {
    s.volume = volume;
    s.muted = false;
    let level = s.level();
    s.body.volume(level);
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
