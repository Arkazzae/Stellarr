//! The running activity: its window, the room it can take, full screen,
//! the bar with the host's menu, and the quiz drawn the way the Orbita
//! example draws itself in the web client.
use super::*;
use stellarr_ui::text::line_count;

const MIN: (u32, u32) = (360, 260);
const STEP: i32 = 24;
const BAR: u32 = 40;
const FOOT: u32 = 80;
// The Orbita example's own colours: the activity draws itself, not the app.
const QUIZ: Color = rgb(21, 19, 39);
const QUIZ_TEXT: Color = rgb(248, 246, 255);
const QUIZ_SOFT: Color = rgb(189, 178, 250);
const QUIZ_BUTTON: Color = rgb(57, 49, 91);
const QUIZ_LIT: Color = rgb(103, 85, 188);
const QUIZ_OFF: Color = rgb(42, 37, 69);
const QUIZ_OFF_TEXT: Color = rgb(143, 136, 181);
const DANGER_SOFT: Color = rgb(64, 40, 46);
const DANGER_LIT: Color = rgb(84, 46, 53);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Target {
    Choice(usize),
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
    End,
    Cancel,
    Confirm,
    /// The pill of an activity in the background.
    Show,
}
impl Target {
    pub(super) fn docked(self) -> bool {
        matches!(self, Self::Exit | Self::Leave)
    }
}

pub(super) struct Parts {
    pub(super) frame: Rect,
    pub(super) content: Rect,
    bar: Option<Rect>,
    foot: Option<Rect>,
    dock: Option<Rect>,
    identity: Option<Rect>,
    menu: Option<Rect>,
    pub(super) targets: Vec<(Target, Rect)>,
}
pub(super) struct Quiz {
    status: i32,
    x: i32,
    width: u32,
    prompt: Vec<String>,
    prompt_y: i32,
    pub(super) choices: Vec<(Rect, Vec<String>)>,
    roster: i32,
    alert: i32,
    height: u32,
}

/// A box kept inside an area, no smaller than the minimum the area allows.
pub(super) fn fit_box(r: Rect, area: Rect) -> Rect {
    let w = r.width.clamp(MIN.0.min(area.width), area.width.max(1));
    let h = r.height.clamp(MIN.1.min(area.height), area.height.max(1));
    let x = r.x.clamp(area.x, area.x + (area.width - w) as i32);
    let y = r.y.clamp(area.y, area.y + (area.height - h) as i32);
    Rect::new(x, y, w, h)
}
/// The quiz the way Orbita lays itself out: one column of at most 32rem,
/// the status, the question, a full-width button per answer, who plays.
pub(super) fn quiz_layout(content: Rect, s: &Session) -> Quiz {
    let Content::Quiz(b) = &s.content;
    let width = 512.min(content.width.saturating_sub(32));
    let x = content.x + (content.width.saturating_sub(width) / 2) as i32;
    let top = content.y + (content.width * 5 / 100).clamp(8, 48) as i32 + 16 - s.scroll as i32;
    let status = top + 18;
    let prompt_y = status + 22 + 22;
    let prompt_text = if b.finished() {
        tr!("Koniec rundy", "Round over", "Runde vorbei")
    } else {
        b.prompt.as_str()
    };
    let prompt: Vec<String> = wrap(prompt_text, 28, width)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect();
    let mut y = prompt_y + prompt.len().max(1) as i32 * 34 + 22;
    let labels: Vec<&str> = if b.finished() {
        vec![tr!("Zagraj ponownie", "Play again", "Noch einmal")]
    } else {
        b.choices.iter().map(String::as_str).collect()
    };
    let mut choices = vec![];
    for label in labels {
        let lines: Vec<String> = wrap(label, 18, width.saturating_sub(32))
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect();
        let h = lines.len().max(1) as u32 * 22 + 32;
        choices.push((Rect::new(x, y, width, h), lines));
        y += h as i32 + 8;
    }
    let roster = y - 8 + 18;
    let alert = roster + 22 + 18;
    Quiz {
        status,
        x,
        width,
        prompt,
        prompt_y,
        choices,
        roster,
        alert,
        height: (alert + 22 + 16 + s.scroll as i32 - content.y).max(0) as u32,
    }
}

/// What inside the content takes the pointer and Tab, and how tall the
/// content is. The window, the bar and the dock ask only this.
fn content_targets(content: Rect, s: &Session) -> (Vec<(Target, Rect)>, u32) {
    match &s.content {
        Content::Quiz(_) => {
            let q = quiz_layout(content, s);
            let targets = q.choices.iter().enumerate();
            let targets = targets.map(|(i, (r, _))| (Target::Choice(i), *r)).collect();
            (targets, q.height)
        }
    }
}
/// Whether the content takes digits and the arrows as its own keys.
fn content_keys(s: &Session) -> bool {
    match &s.content {
        Content::Quiz(_) => true,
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
        let parts = match mode {
            Mode::Hidden => {
                let label = tr_fmt!(
                    "{} w tle",
                    "{} in the background",
                    "{} im Hintergrund",
                    s.handle.title
                );
                let w = (12
                    + 22
                    + 8
                    + width(&label, 13)
                    + 12
                    + width(web!("activities.back"), 13)
                    + 14)
                    .min(g.end().saturating_sub(g.viewport.x + 32).max(0) as u32);
                let r = Rect::new(g.end() - 16 - w as i32, g.field.y - 54, w, 40);
                targets.push((Target::Show, r));
                Parts {
                    frame: r,
                    content: Rect::new(r.x, r.y, 0, 0),
                    bar: None,
                    foot: None,
                    dock: None,
                    identity: None,
                    menu: None,
                    targets,
                }
            }
            Mode::Window => {
                let frame = fit_box(s.frame, self.window_area());
                let bar = Rect::new(frame.x, frame.y, frame.width, BAR);
                let mut x = frame.x + frame.width as i32 - 6;
                for t in [
                    Target::Close,
                    Target::Maximize,
                    Target::Minimize,
                    Target::Full,
                ] {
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
                let leave_label = if s.voice() {
                    web!("activities.leaveShort")
                } else {
                    web!("activities.close")
                };
                let host = s.voice() && s.presence.host;
                if host {
                    right -= 28;
                    targets.push((Target::More, Rect::new(right, foot.y + 12 + 3, 28, 44)));
                }
                let lw = if narrow {
                    40
                } else {
                    14 + 16 + 7 + width(leave_label, 13) + if host { 10 } else { 14 }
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
                let left = foot.x + pad;
                let identity = Rect::new(
                    left,
                    foot.y + 12,
                    (right - 8 - left).clamp(0, 360) as u32,
                    50,
                );
                let menu = (s.menu && host).then(|| {
                    let more = targets.iter().find(|(t, _)| *t == Target::More).unwrap().1;
                    let w = 288.min(frame.width.saturating_sub(16));
                    let note = self.handover();
                    let h = 4 + 36 + 6 + line_count(&note, 12, w - 16) * 17 + 8;
                    let r = Rect::new(
                        (more.x + more.width as i32 - w as i32).max(frame.x + 8),
                        more.y - 8 - h as i32,
                        w,
                        h,
                    );
                    targets.push((Target::End, Rect::new(r.x + 4, r.y + 4, w - 8, 36)));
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
                    targets,
                }
            }
            Mode::Full => {
                let frame = Rect::new(0, 0, g.w, g.h);
                let dock = s.dock.then(|| {
                    let r = Rect::new(g.w as i32 / 2 - 46, g.h as i32 - 14 - 50, 92, 50);
                    targets.push((Target::Exit, Rect::new(r.x + 5, r.y + 5, 40, 40)));
                    targets.push((Target::Leave, Rect::new(r.x + 47, r.y + 5, 40, 40)));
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
                    targets,
                }
            }
        };
        Some(parts)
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
        let lines = |text: &str, size| -> Vec<String> {
            wrap(text, size, w.saturating_sub(40))
                .filter(|l| !l.is_empty())
                .map(str::to_owned)
                .collect()
        };
        let (title, detail) = (lines(&title, 16), lines(&detail, 13));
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
        let ew = width(end, 13) + 28;
        let cw = width(web!("common.cancel"), 13) + 28;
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
        let inside =
            parts.frame.contains(xy.0, xy.1) || parts.menu.is_some_and(|m| m.contains(xy.0, xy.1));
        match hit {
            Some(Target::Choice(_)) if s.presence.offline => Some(Cursor::Default),
            Some(_) => Some(Cursor::Pointer),
            None if inside || s.mode == Mode::Full => Some(Cursor::Default),
            None => None,
        }
    }
    fn session_hit(&self, parts: &Parts, (x, y): (i32, i32)) -> Option<Target> {
        if let Some(t) = parts
            .targets
            .iter()
            .rev()
            .find(|(_, r)| r.contains(x, y))
            .map(|(t, _)| *t)
        {
            return Some(t);
        }
        if parts.menu.is_some_and(|m| m.contains(x, y)) || !parts.content.contains(x, y) {
            return None;
        }
        if parts.dock.is_some_and(|d| d.contains(x, y)) {
            return None;
        }
        let s = self.activity.session.as_ref()?;
        content_targets(parts.content, s)
            .0
            .into_iter()
            .find(|(_, r)| r.contains(x, y))
            .map(|(t, _)| t)
    }
    /// Targets in the order Tab visits them.
    fn session_order(&self, parts: &Parts) -> Vec<Target> {
        let s = self.activity.session.as_ref().unwrap();
        let mut order: Vec<_> = if s.mode == Mode::Hidden {
            vec![]
        } else {
            content_targets(parts.content, s)
                .0
                .into_iter()
                .map(|(t, _)| t)
                .collect()
        };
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
        let parts = self.session_parts().unwrap();
        let pointer = match event {
            Event::Move(x, y) => Some((*x, *y)),
            _ => self.pointer,
        };
        let hit = pointer.and_then(|xy| self.session_hit(&parts, xy));
        let order = self.session_order(&parts);
        let area = self.window_area();
        let g_h = self.geometry.h as i32;
        let s = self.activity.session.as_mut().unwrap();
        let within = |xy: Option<(i32, i32)>| {
            xy.is_some_and(|(x, y)| {
                parts.frame.contains(x, y) || parts.menu.is_some_and(|m| m.contains(x, y))
            }) || mode == Mode::Full
        };
        let mut fire = None;
        match event {
            Event::Move(x, y) => {
                if let Some((t, (sx, sy), start)) = s.drag {
                    let (dx, dy) = (x - sx, y - sy);
                    s.frame = fit_box(
                        if t == Target::Size {
                            Rect::new(
                                start.x,
                                start.y,
                                (start.width as i32 + dx).max(0) as u32,
                                (start.height as i32 + dy).max(0) as u32,
                            )
                        } else {
                            Rect::new(start.x + dx, start.y + dy, start.width, start.height)
                        },
                        area,
                    );
                    self.pointer = Some((*x, *y));
                    return true;
                }
                if mode == Mode::Full {
                    s.near = *y >= g_h - 96;
                    s.dock = s.near || s.dock_until > now || s.focus.is_some_and(Target::docked);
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
                return mode == Mode::Full;
            }
            Event::Down => {
                if !within(pointer) {
                    s.focused = false;
                    s.menu = false;
                    return false;
                }
                if s.menu && !matches!(hit, Some(Target::More | Target::End)) {
                    s.menu = false;
                }
                s.focused = true;
                s.pressed = hit;
                if let (Some(t @ (Target::Grab | Target::Size)), Some(xy)) = (hit, pointer)
                    && mode == Mode::Window
                {
                    s.drag = Some((t, xy, s.frame));
                }
                self.focus.focused = None;
                return true;
            }
            Event::Up => {
                if s.drag.take().is_some() {
                    self.activity.frame = Some(s.frame);
                    s.pressed = None;
                    return true;
                }
                let Some(pressed) = s.pressed.take() else {
                    return within(pointer);
                };
                fire = (hit == Some(pressed)).then_some(pressed);
            }
            Event::Scroll(d) => {
                if !pointer.is_some_and(|(x, y)| parts.content.contains(x, y)) {
                    return within(pointer);
                }
                let height = content_targets(parts.content, s).1;
                let max = height.saturating_sub(parts.content.height);
                s.scroll = (i64::from(s.scroll) + d).clamp(0, i64::from(max)) as u32;
                return true;
            }
            Event::Blur => {
                s.drag = None;
                s.pressed = None;
                return false;
            }
            _ if !s.focused && mode != Mode::Full => return false,
            Event::Key(Key::Escape) => {
                if mode == Mode::Full {
                    s.mode = s.before;
                } else if s.menu {
                    s.menu = false;
                } else {
                    s.focused = false;
                    s.focus = None;
                }
            }
            Event::Tab { reverse } if !order.is_empty() => {
                let n = order.len();
                let at = s.focus.and_then(|f| order.iter().position(|t| *t == f));
                s.focus = Some(match (at, reverse) {
                    (None, false) => order[0],
                    (None, true) => order[n - 1],
                    (Some(i), false) => order[(i + 1) % n],
                    (Some(i), true) => order[(i + n - 1) % n],
                });
                if mode == Mode::Full {
                    s.dock = s.near || s.focus.is_some_and(Target::docked) || s.dock_until > now;
                }
            }
            Event::Key(Key::Enter | Key::Submit) => fire = s.focus,
            Event::Text(t) if t == " " => fire = s.focus,
            Event::Text(t) if content_keys(s) => {
                if let Some(d) = t.chars().next().and_then(|c| c.to_digit(10))
                    && t.chars().count() == 1
                    && d >= 1
                {
                    fire = Some(Target::Choice(d as usize - 1));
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
            Event::Key(k @ (Key::Up | Key::Down)) if content_keys(s) => {
                let choices = order
                    .iter()
                    .filter(|t| matches!(t, Target::Choice(_)))
                    .count();
                if choices > 0 {
                    let at = match s.focus {
                        Some(Target::Choice(i)) => i,
                        _ if *k == Key::Up => choices,
                        _ => usize::MAX,
                    };
                    s.focus = Some(Target::Choice(if *k == Key::Up {
                        at.saturating_sub(1).min(choices - 1)
                    } else {
                        at.wrapping_add(1).min(choices - 1)
                    }));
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
    fn session_fire(&mut self, t: Target, now: u64) {
        let wide = self.geometry.w >= 768;
        let Some(s) = self.activity.session.as_mut() else {
            return;
        };
        if !matches!(t, Target::More | Target::End) {
            s.menu = false;
        }
        match t {
            Target::Choice(i) => {
                let Content::Quiz(b) = &s.content;
                if s.presence.offline || s.sent.is_some() {
                    return;
                }
                let input = if b.finished() {
                    if i > 0 {
                        return;
                    }
                    Input::Quiz(Move::Restart(b.revision))
                } else if i < b.choices.len() {
                    Input::Quiz(Move::Answer(b.revision, i))
                } else {
                    return;
                };
                if s.handle.submit(input) {
                    s.sent = Some(i);
                    s.focus = Some(t);
                }
            }
            Target::Grab | Target::Size => {}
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
                };
                s.focused = true;
            }
            Target::Full => {
                s.before = s.mode;
                s.mode = Mode::Full;
                s.dock = true;
                s.dock_until = now + 2500;
                s.focus = None;
            }
            Target::Exit => s.mode = s.before,
            Target::Close | Target::Leave => self.leave_activity(),
            Target::More => s.menu = !s.menu,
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
        match session.mode {
            Mode::Full => {
                s.fill(f, QUIZ);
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
        if parts.bar.is_none() && session.mode != Mode::Full {
            s.rounded(parts.content, 10, QUIZ);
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
                    QUIZ,
                )
            });
            s.fill(Rect::new(bar.x, bar.y + BAR as i32 - 1, bar.width, 1), LINE);
            mark(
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
            view::label(
                s,
                bar.x + 40,
                bar.y + 11,
                grab.x + grab.width as i32 - 6,
                &session.handle.title,
                14,
                INK,
            );
            focus(
                s,
                Target::Grab,
                Rect::new(grab.x + 4, grab.y + 4, grab.width.saturating_sub(8), 32),
                6,
            );
            s.border(f, 12, 1, LINE);
        }
        // The window, the bar and the dock know nothing of what is inside;
        // only this draws the content.
        s.with_clip(parts.content, |s| match &session.content {
            Content::Quiz(_) => self.paint_quiz(s, parts.content, session, &lit),
        });
        // The dock goes under its own buttons.
        if let Some(d) = parts.dock {
            s.rounded(
                Rect::new(d.x - 2, d.y + 2, d.width + 4, d.height + 8),
                20,
                Color::rgba(0, 0, 0, 90),
            );
            s.rounded(d, 18, OVER);
            s.border(d, 18, 1, LINE);
        }
        let hover = if parts.dock.is_some() { SOFT } else { OVER };
        for (t, r) in &parts.targets {
            let name = match t {
                Target::Minimize | Target::Hide => "minimize",
                Target::Maximize => "maximize",
                Target::Close => "x",
                Target::Restore => "restore",
                Target::Full => "expand",
                Target::Exit => "collapse",
                _ => continue,
            };
            let radius = if parts.bar.is_some() { 6 } else { 12 };
            if lit(*t) {
                s.rounded(*r, radius, hover)
            }
            let size = if r.width >= 40 { 18 } else { 16 };
            icon(
                s,
                name,
                r.x + (r.width as i32 - size as i32) / 2,
                r.y + (r.height as i32 - size as i32) / 2,
                size,
                if lit(*t) { INK } else { BODY },
            );
            focus(s, *t, *r, radius);
        }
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
    }
    fn paint_foot(
        &self,
        s: &mut Surface,
        foot: Rect,
        parts: &Parts,
        session: &Session,
        lit: &dyn Fn(Target) -> bool,
    ) {
        let narrow = foot.width < 640;
        if let Some(id) = parts.identity.filter(|r| r.width >= 50) {
            let line = Self::identity_line(session);
            let text_w =
                width(&session.handle.title, 14).max(if narrow { 0 } else { width(&line, 12) });
            let w = (7 + 34 + 10 + text_w + 12).min(id.width);
            let r = Rect::new(id.x, id.y, w, 50);
            s.rounded(r, 16, OVER);
            s.border(r, 16, 1, LINE);
            mark(
                s,
                &session.handle.install,
                &session.handle.title,
                r.x + 7,
                r.y + 8,
                34,
            );
            let end = r.x + w as i32 - 12;
            if narrow {
                view::label(s, r.x + 51, r.y + 16, end, &session.handle.title, 14, INK);
            } else {
                view::label(s, r.x + 51, r.y + 8, end, &session.handle.title, 14, INK);
                view::label(s, r.x + 51, r.y + 27, end, &line, 12, DIM);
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
        s.fill(Rect::new(leave.x - 7, foot.y + 25, 1, 24), LINE);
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
        if !narrow {
            let label = if session.voice() {
                web!("activities.leaveShort")
            } else {
                web!("activities.close")
            };
            draw(s, leave.x + 37, leave.y + 13, label, 13, RED);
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
    fn paint_quiz(
        &self,
        s: &mut Surface,
        content: Rect,
        session: &Session,
        lit: &dyn Fn(Target) -> bool,
    ) {
        let Content::Quiz(b) = &session.content;
        let p = &session.presence;
        let q = quiz_layout(content, session);
        let status = format!("{}   ·   {} / {}", session.handle.title, b.score, b.total);
        view::label(
            s,
            q.x,
            q.status,
            q.x + q.width as i32,
            &status,
            18,
            QUIZ_SOFT,
        );
        for (i, line) in q.prompt.iter().enumerate() {
            draw(s, q.x, q.prompt_y + i as i32 * 34, line, 28, QUIZ_TEXT);
        }
        for (i, (r, lines)) in q.choices.iter().enumerate() {
            let t = Target::Choice(i);
            let on = !p.offline && (lit(t) || session.sent == Some(i));
            let (bg, color) = if p.offline {
                (QUIZ_OFF, QUIZ_OFF_TEXT)
            } else if on {
                (QUIZ_LIT, QUIZ_TEXT)
            } else {
                (QUIZ_BUTTON, QUIZ_TEXT)
            };
            s.rounded(*r, 10, bg);
            for (j, line) in lines.iter().enumerate() {
                draw(s, r.x + 16, r.y + 18 + j as i32 * 22, line, 18, color);
            }
        }
        let roster = p.players.join(" · ");
        view::label(
            s,
            q.x,
            q.roster,
            q.x + q.width as i32,
            &roster,
            18,
            QUIZ_SOFT,
        );
        let alert = if p.offline {
            Some(web!("activities.reconnecting"))
        } else {
            p.warning.map(language::worker_message)
        };
        if let Some(a) = alert {
            for (i, line) in wrap(a, 18, q.width).enumerate() {
                draw(s, q.x, q.alert + i as i32 * 22, line, 18, QUIZ_TEXT);
            }
        }
    }
    pub(super) fn paint_pill(&self, s: &mut Surface) {
        let Some(parts) = self.session_parts() else {
            return;
        };
        let session = self.activity.session.as_ref().unwrap();
        let r = parts.frame;
        let lit = self.pointer.is_some_and(|(x, y)| r.contains(x, y))
            || (session.focused && session.focus == Some(Target::Show));
        s.rounded(
            Rect::new(r.x - 1, r.y + 2, r.width + 2, r.height + 3),
            13,
            Color::rgba(0, 0, 0, 70),
        );
        s.rounded(r, 12, if lit { SOFT } else { OVER });
        s.border(r, 12, 1, LINE);
        mark(
            s,
            &session.handle.install,
            &session.handle.title,
            r.x + 12,
            r.y + 9,
            22,
        );
        let back = web!("activities.back");
        let bx = r.x + r.width as i32 - 14 - width(back, 13) as i32;
        let label = tr_fmt!(
            "{} w tle",
            "{} in the background",
            "{} im Hintergrund",
            session.handle.title
        );
        view::label(s, r.x + 42, r.y + 11, bx - 12, &label, 13, BODY);
        draw(s, bx, r.y + 11, back, 13, LILAC);
    }
    pub(super) fn paint_confirm(&self, s: &mut Surface) {
        let g = &self.geometry;
        let (r, title, detail, cancel, confirm) = self.confirm_box();
        let session = self.activity.session.as_ref().unwrap();
        let hover = |b: Rect| self.pointer.is_some_and(|(x, y)| b.contains(x, y));
        s.fill(Rect::new(0, 0, g.w, g.h), Color::rgba(0, 0, 0, 150));
        s.rounded(r, 14, ROOM);
        s.border(r, 14, 1, LINE);
        let mut y = r.y + 20;
        for line in &title {
            draw(s, r.x + 20, y, line, 16, INK);
            y += 22;
        }
        y += 8;
        for line in &detail {
            draw(s, r.x + 20, y, line, 13, BODY);
            y += 19;
        }
        s.rounded(cancel, 10, if hover(cancel) { SOFT } else { OVER });
        draw(
            s,
            cancel.x + 14,
            cancel.y + 10,
            web!("common.cancel"),
            13,
            INK,
        );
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
        draw(s, confirm.x + 14, confirm.y + 10, end, 13, WHITE);
        for (t, b) in [(Target::Cancel, cancel), (Target::Confirm, confirm)] {
            if session.focus == Some(t) {
                s.border(b, 10, 2, LILAC)
            }
        }
    }
}
fn arrow(k: Key) -> (i32, i32) {
    match k {
        Key::Left => (-STEP, 0),
        Key::Right => (STEP, 0),
        Key::Up => (0, -STEP),
        _ => (0, STEP),
    }
}
