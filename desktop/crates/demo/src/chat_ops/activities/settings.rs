//! The activity's settings, over its bar, as the web's `ActivitySettings`:
//! the game's sound, the call's volume, the dock's rule, a reload and the
//! voice settings. The call's rows are there only in a call. A window too
//! low for all of them scrolls them.
use super::consent::{device_icon, device_name, device_stop};
use super::window::{Parts, Target};
use super::*;
use crate::controls::{Place, State};
use stellarr_client::chat_ops::activities::Device;
use stellarr_client::voice::{Controller, Dial};
use stellarr_ui::motion::{Calm, Keyframes, Pose, STANDARD};
use stellarr_ui::text::{Face, LineBox, centred};

/// `.act-set > .act-settings`, and its padding.
const WIDTH: u32 = 320;
const PAD: i32 = 4;
/// `.qm-head`, `.act-field` and a line's share with its margin and padding.
const HEAD: i32 = 49;
const FIELD_ROW: i32 = 57;
const RULE: i32 = 9;
/// `.qm-caption` over the devices, and a line of a device's name.
const CAPTION: i32 = 28;
const NAME: u32 = 21;
/// From a field's top to its slider, and the slider's height; its knob.
const TRACK_TOP: i32 = 33;
const TRACK: u32 = 16;
/// `popRise`, as the settings come in.
const RISE: Keyframes<Pose> = Keyframes::new(
    120,
    STANDARD,
    Pose::REST,
    &[(0., Pose::faded(0.).moved(0., 4.)), (1., Pose::REST)],
)
.calm(Calm::None);

/// The dock rule's explanation, wrapped to the settings of a width.
fn dock_detail(w: u32) -> Vec<&'static str> {
    let text = web!("activities.dockAlwaysDetail");
    wrap(text, 12, w.saturating_sub(34 + 12))
        .filter(|l| !l.is_empty())
        .collect()
}

/// A device's row in the settings, `row` wide: its name in the lines it
/// takes, and where its Stop or the word that it is not in use begins.
fn device_words(device: Device, used: bool, row: u32) -> (Vec<String>, i32) {
    let right = if used {
        Face::new(12, 600).width(device_stop(device)) + 20
    } else {
        Face::regular(12).width(web!("activities.deviceIdle"))
    };
    let end = row.saturating_sub(8 + right);
    let lines = Face::regular(13).wrap(device_name(device), end.saturating_sub(34 + 10));
    let lines = lines.filter(|l| !l.is_empty()).map(str::to_owned);
    (lines.collect(), end as i32)
}

impl ChatScene {
    /// Places the settings over their button while they are open.
    pub(super) fn settings_box(&self, s: &Session, parts: &mut Parts) {
        let at = |t: Target| parts.targets.iter().position(|(k, _)| *k == t);
        let Some(opener) = at(Target::Settings).filter(|_| s.settings) else {
            return;
        };
        let button = parts.targets[opener].1;
        let g = &self.geometry;
        // On a narrow bar they hang from the bar, inside the screen.
        let hung = match self.mode_on(s.side()) {
            Some(Mode::Room) if g.w <= 640 => parts
                .foot
                .map(|f| (f.x + 10, f.width.saturating_sub(20), f.y - 2)),
            Some(Mode::Stage) => self.activity_bar().filter(|b| b.width <= 920).map(|b| {
                let left = b.row.x + (b.row.width as i32 - b.width as i32) / 2;
                (left + 12, b.width.saturating_sub(24), b.row.y - 14)
            }),
            _ => None,
        };
        let w = hung.map_or(WIDTH.min(g.w.saturating_sub(16)), |(_, w, _)| w);
        // Each row from the top of what scrolls.
        let row = self.menu_row_height();
        let (x, inner) = (PAD, w.saturating_sub(2 * PAD as u32));
        let track = |y: i32| Rect::new(x + 8, y + TRACK_TOP, inner.saturating_sub(16), TRACK);
        let mut y = PAD + HEAD;
        let mut rows = vec![(Target::Volume, track(y))];
        y += FIELD_ROW;
        rows.push((Target::Mute, Rect::new(x, y, inner, 37)));
        y += 37;
        if s.voice() && self.voice.is_some() {
            y += RULE;
            rows.push((Target::CallVolume, track(y)));
            y += FIELD_ROW;
        }
        // A caption, then a row for each device it may ask for.
        let mut devices = vec![];
        let listed = s.body.devices();
        if !listed.is_empty() {
            y += RULE + CAPTION;
            for (device, used) in listed {
                let (lines, end) = device_words(device, used, inner);
                let h = 36.max(lines.len() as u32 * NAME + 4);
                if used {
                    let wide = inner.saturating_sub(8 + end as u32);
                    let at = Rect::new(x + end, y + (h as i32 - 28) / 2, wide, 28);
                    rows.push((Target::StopListed(device), at));
                }
                devices.push((device, used, Rect::new(x, y, inner, h)));
                y += h as i32;
            }
        }
        y += RULE;
        let always = 8 + 21 + 2 + dock_detail(w).len() as u32 * 17 + 8;
        rows.push((Target::DockAlways, Rect::new(x, y, inner, always)));
        y += always as i32 + RULE;
        rows.push((Target::Reload, Rect::new(x, y, inner, row)));
        y += row as i32;
        if s.voice() {
            rows.push((Target::VoiceSettings, Rect::new(x, y, inner, row)));
            y += row as i32;
        }
        let full = (y + PAD) as u32;
        let h = full.min(g.h.saturating_sub(160).max(120));
        parts.scrolls = full - h;
        let r = if let Some((x, w, bottom)) = hung {
            Rect::new(x, bottom - h as i32, w, h)
        } else {
            // Over the dock they are centred on their button.
            let docked = parts.dock.is_some();
            let from = if docked {
                button.x + (button.width as i32 - w as i32) / 2
            } else {
                button.x
            };
            let f = parts.frame;
            let last = (g.w as i32).min(f.x + f.width as i32) - 8 - w as i32;
            let x = from.min(last).max(8);
            let y = button.y - if docked { 15 } else { 13 } - h as i32;
            // A window high on the screen has no room over its title bar,
            // where the web's would run off it: there they open under it.
            let y = if parts.bar.is_some() && y < 8 {
                button.y + button.height as i32 + 6
            } else {
                y
            };
            Rect::new(x, y, w, h)
        };
        let bottom = g.h as i32 - 8 - r.height as i32;
        let r = Rect::new(r.x, r.y.min(bottom).max(8), r.width, r.height);
        let top = r.y - s.scroll.min(parts.scrolls) as i32;
        let placed = |at: Rect| Rect::new(r.x + at.x, top + at.y, at.width, at.height);
        parts.rows = rows.into_iter().map(|(t, at)| (t, placed(at))).collect();
        let devices = devices.into_iter();
        parts.devices = devices.map(|(d, used, at)| (d, used, placed(at))).collect();
        // They follow the button that opened them, those in sight pressable.
        let seen = parts.rows.iter();
        let seen = seen.filter_map(|(t, at)| Some((*t, at.intersection(r)?)));
        let seen: Vec<_> = seen.collect();
        parts.targets.splice(opener + 1..opener + 1, seen);
        parts.settings = Some(r);
    }
    /// Brings the row the keyboard is on into sight.
    pub(super) fn reveal_setting(&mut self, side: Side) {
        let Some(parts) = self.parts_on(side) else {
            return;
        };
        let (Some(r), Some(s)) = (parts.settings, self.activity.sessions.on_mut(side)) else {
            return;
        };
        let Some((_, row)) = parts.rows.iter().find(|(t, _)| s.focus == Some(*t)) else {
            return;
        };
        let over = r.y + PAD - row.y;
        let under = row.y + row.height as i32 + PAD - r.y - r.height as i32;
        let by = if over > 0 { -over } else { under.max(0) };
        let scroll = s.scroll.min(parts.scrolls) as i32 + by;
        s.scroll = scroll.clamp(0, parts.scrolls as i32) as u32;
    }
    pub(super) fn paint_settings(
        &self,
        s: &mut Surface,
        parts: &Parts,
        session: &Session,
        hover: Option<Target>,
    ) {
        let Some(r) = parts.settings else {
            return;
        };
        let pose = s.play("activity settings", session.side(), &RISE);
        s.group(pose, r, |s| {
            s.shadow(r, 14, 8, 24, self.appearance.tones.elev_drawer);
            s.rounded(r, 14, PANEL);
            s.with_clip(r, |s| self.paint_setting_rows(s, r, parts, session, hover));
            if parts.scrolls > 0 {
                let track = r.height - 8;
                let h = (track * r.height / (r.height + parts.scrolls)).max(24);
                let at = session.scroll.min(parts.scrolls) * (track - h) / parts.scrolls;
                let x = r.x + r.width as i32 - 6;
                s.rounded(Rect::new(x, r.y + 4 + at as i32, 3, h), 2, LINE);
            }
        });
    }
    fn paint_setting_rows(
        &self,
        s: &mut Surface,
        r: Rect,
        parts: &Parts,
        session: &Session,
        hover: Option<Target>,
    ) {
        let tones = &self.appearance.tones;
        let top = r.y - session.scroll.min(parts.scrolls) as i32;
        let (x, end) = (r.x + PAD + 8, r.x + r.width as i32 - PAD - 8);
        // `.qm-head b`: 13 px at 600.
        let title = web!("activities.settings");
        let y = top + PAD + 8;
        let face = Face::new(13, 600);
        view::label_face(
            s,
            x,
            LineBox::centred_in(13, 13 * 130, y, 17),
            end,
            title,
            face,
            INK,
        );
        let detail = web!("activities.settingsDetail");
        view::label(s, x, LineBox::centred(12, y + 18, 19), end, detail, 12, DIM);
        // Between the groups, over the row at `y`.
        let rule = |s: &mut Surface, y: i32| {
            let across = Rect::new(r.x + PAD, y - 5, r.width - 2 * PAD as u32, 1);
            s.border_start(across, tones.line_subtle)
        };
        // A slider with its name and value over it: `.act-field > span` is
        // 12 px at 600, its `output` 500 with tabular figures.
        let slider = |s: &mut Surface, t: Target, at: Rect, name: &str, value: &str, level: u8| {
            let y = LineBox::centred(12, at.y - 25, 19);
            Face::new(12, 600).draw(s, at.x, y, name, BODY);
            let face = Face::new(12, 500).tabular();
            face.draw(s, end - face.width(value) as i32, y, value, DIM);
            let state = State {
                hot: hover == Some(t),
                down: session.drag.is_some_and(|(held, ..)| held == t),
                focus: self.keyed(session.rings(t)),
                off: false,
            };
            let kit = self.kit(Place::Room, PANEL);
            kit.range(s, at, f32::from(level) / 100., self.pointer, state);
        };
        // A box to tick, its name, and what it means under it.
        let check = |s: &mut Surface, t: Target, at: Rect, on: bool, name: &str, lines: &[&str]| {
            let tick = tick(at);
            if on {
                s.rounded(tick, 2, BRAND);
                icon(s, "check", tick.x + 1, tick.y + 1, 11, ON_BRAND);
            } else {
                s.border(tick, 2, 1, DIM);
            }
            draw(
                s,
                at.x + 30,
                LineBox::centred(13, at.y + 8, 21),
                name,
                13,
                BODY,
            );
            for (i, line) in lines.iter().enumerate() {
                let y = LineBox::centred_in(12, 12 * 140, at.y + 31 + i as i32 * 17, 17);
                draw(s, at.x + 30, y, line, 12, DIM);
            }
            if session.rings(t) {
                self.rail_ring(s, tick, 2, 2, false);
            }
        };
        if let Some((_, _, first)) = parts.devices.first() {
            let top = first.y - CAPTION;
            rule(s, top);
            let face = Face::new(11, 600);
            let y = LineBox::centred(11, top + 8, 16);
            face.draw(s, x, y, web!("activities.devicesUsed"), DIM);
        }
        for (device, used, row) in &parts.devices {
            let middle = row.y + row.height as i32 / 2;
            icon(s, device_icon(*device), row.x + 8, middle - 8, 16, BODY);
            let (lines, from) = device_words(*device, *used, row.width);
            let rest = NAME * (lines.len() as u32).saturating_sub(1);
            let mut y = row.y + centred(13, row.height - rest);
            for line in lines {
                draw(s, row.x + 34, y, &line, 13, BODY);
                y += NAME as i32;
            }
            if !used {
                let y = LineBox::centred(12, row.y, row.height);
                draw(s, row.x + from, y, web!("activities.deviceIdle"), 12, DIM);
            }
        }
        for (t, at) in &parts.rows {
            let row = (*t, *at);
            match t {
                Target::Volume => {
                    let value = if session.muted {
                        web!("activities.gameMuted").to_owned()
                    } else {
                        format!("{}%", session.volume)
                    };
                    let name = web!("activities.gameAudio");
                    slider(s, *t, *at, name, &value, session.volume);
                }
                Target::Mute => {
                    let name = web!("activities.gameMute");
                    check(s, *t, *at, session.muted, name, &[]);
                }
                Target::CallVolume => {
                    rule(s, at.y - TRACK_TOP);
                    let level = self.voice.as_ref().map_or(0, |v| v.volume());
                    let name = web!("activities.callVolume");
                    slider(s, *t, *at, name, &format!("{level}%"), level);
                }
                Target::StopListed(device) => {
                    let hot = hover == Some(*t);
                    s.rounded(*at, 8, if hot { OVER } else { tones.surface_active });
                    let y = LineBox::centred(12, at.y, at.height);
                    Face::new(12, 600).draw(s, at.x + 10, y, device_stop(*device), INK);
                    if session.rings(*t) {
                        self.rail_ring(s, *at, 8, 2, false);
                    }
                }
                Target::DockAlways => {
                    rule(s, at.y);
                    let name = web!("activities.dockAlways");
                    let lines = dock_detail(r.width);
                    check(s, *t, *at, self.activity.dock_always, name, &lines);
                }
                Target::Reload => {
                    rule(s, at.y);
                    let words = ("refresh", web!("activities.reload"));
                    self.paint_menu_row(s, session, row, words, hover == Some(*t));
                }
                Target::VoiceSettings => {
                    let words = ("gear", web!("activities.voiceSettings"));
                    self.paint_menu_row(s, session, row, words, hover == Some(*t));
                }
                _ => {}
            }
        }
    }
}

/// The box in the row of a check.
pub(super) fn tick(row: Rect) -> Rect {
    Rect::new(row.x + 8, row.y + 10, 13, 13)
}

/// The volume a point on the slider stands for: its knob's middle follows
/// the pointer.
pub(super) fn volume_at(track: Rect, x: i32) -> u8 {
    let span = track.width.saturating_sub(TRACK).max(1);
    let at = (x - track.x - TRACK as i32 / 2).clamp(0, span as i32) as u32;
    ((at * 100 + span / 2) / span) as u8
}
/// Where a key takes a slider, as the browser's own does.
pub(super) fn slider_key(key: Key, level: u8) -> Option<u8> {
    let level = i32::from(level);
    let to = match key {
        Key::Left | Key::Down => level - 1,
        Key::Right | Key::Up => level + 1,
        Key::PageDown => level - 10,
        Key::PageUp => level + 10,
        Key::Home => 0,
        Key::End => 100,
        _ => return None,
    };
    Some(to.clamp(0, 100) as u8)
}
/// The call's volume is kept as soon as the slider is let go of.
pub(super) fn keep_call_volume(voice: &mut Option<Controller>) {
    if let Some(v) = voice {
        v.write_settings()
    }
}
/// Sets what a slider stands for: the game's volume, or the call's, which
/// is the voice settings' own.
pub(super) fn slide(s: &mut Session, voice: &mut Option<Controller>, t: Target, level: u8) {
    match t {
        Target::Volume => set_volume(s, level),
        _ => {
            if let Some(v) = voice {
                v.set_dial(Dial::Volume, level.into())
            }
        }
    }
}
/// Moves a slider with a key. False for a key it has no use for.
pub(super) fn slide_key(
    s: &mut Session,
    voice: &mut Option<Controller>,
    t: Target,
    key: Key,
) -> bool {
    let level = match t {
        Target::Volume => s.volume,
        _ => voice.as_ref().map_or(0, |v| v.volume()),
    };
    let Some(level) = slider_key(key, level) else {
        return false;
    };
    slide(s, voice, t, level);
    if t == Target::CallVolume {
        keep_call_volume(voice);
    }
    true
}
/// A new volume unmutes, as on the web.
fn set_volume(s: &mut Session, volume: u8) {
    s.volume = volume;
    s.muted = false;
    let level = s.level();
    s.body.volume(level);
}
