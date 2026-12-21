//! A call's activity on the call's stage, as the web's `CallStage` shows it.
//! The stage keeps a part for the activity of the call you are in, with the
//! people in one row under it, and says where that part is
//! (`shell/media/activity_slot.rs`). This view tells the stage which
//! activity that is, puts the session's body in that part, and hands the
//! body the input the stage passes on, at the same place in the window.
//! Off the call's view the activity runs on out of sight. Leaving the call
//! leaves its activity, as the web's `ActivitiesProvider` does.
use super::consent::device_stop;
use super::window::{
    Parts, Target, id_face, keep_call_volume, leave_face, leave_label, slide, tools, volume_at,
};
use super::*;
use crate::shell::{ActivityBar, SlotInput, SlotKey, StageActivity};
use stellarr_ui::text::line_count;

/// One of the stage's stops: the control, where it is and its name.
type Stop = (Control, Rect, &'static str);

/// One of the activity's own controls on the stage, as a stop in the
/// stage's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ActivityPart(pub(super) Target);

/// The web's words for a control of the activity on the stage, which the
/// stage's hint line shows under the pointer.
fn title(s: &Session, t: Target) -> &'static str {
    match t {
        Target::Sound | Target::Volume => web!("activities.gameAudio"),
        Target::Settings => web!("activities.settings"),
        Target::Mute => web!("activities.gameMute"),
        Target::CallVolume => web!("activities.callVolume"),
        Target::DockAlways => web!("activities.dockAlways"),
        Target::Reload | Target::Retry => web!("activities.reload"),
        Target::VoiceSettings => web!("activities.voiceSettings"),
        Target::Leave => web!("activities.leave"),
        Target::Quit => leave_label(s),
        Target::More => web!("activities.more"),
        Target::Change => web!("activities.change"),
        Target::End => web!("activities.endForAll"),
        Target::Stop(device) | Target::StopListed(device) => device_stop(device),
        _ => "",
    }
}
/// The way out and the host's menu stand after the call's controls.
fn last(t: Target) -> bool {
    matches!(
        t,
        Target::Leave | Target::More | Target::Change | Target::End
    )
}

/// The window's key for a key the stage passes on.
fn key(k: SlotKey) -> Key {
    match k {
        SlotKey::Enter => Key::Enter,
        SlotKey::Backspace => Key::Backspace,
        SlotKey::Delete => Key::Delete,
        SlotKey::Left => Key::Left,
        SlotKey::Right => Key::Right,
        SlotKey::Up => Key::Up,
        SlotKey::Down => Key::Down,
        SlotKey::Home => Key::Home,
        SlotKey::End => Key::End,
        SlotKey::PageUp => Key::PageUp,
        SlotKey::PageDown => Key::PageDown,
    }
}

impl ChatScene {
    /// The voice room you are in, connecting or connected; none in a direct
    /// call, which has no activities.
    fn call_room(&self) -> Option<&str> {
        let v = self.voice.as_ref()?;
        if v.direct().is_some() {
            return None;
        }
        v.current
            .and_then(|i| v.rooms.get(i))
            .map(|r| r.id.as_str())
    }

    /// Keeps the stage's activity the session of the call you are in. A
    /// call's activity is left once you are no longer in its call.
    pub(super) fn sync_stage_activity(&mut self) {
        let room = self.call_room().map(str::to_owned);
        if self
            .activity
            .session
            .as_ref()
            .is_some_and(|s| s.voice() && room.as_deref() != Some(s.place.as_str()))
        {
            self.leave_activity();
        }
        let want = self
            .activity
            .session
            .as_ref()
            .filter(|s| s.voice())
            .map(|s| (s.handle.id.clone(), s.handle.title.clone()));
        let Some((key, name)) = want else {
            if std::mem::take(&mut self.activity.staged) {
                self.shell.stage.activity = None;
                self.sync_stage_tiles();
            }
            return;
        };
        let staged = self.activity.staged;
        let now = self.shell.stage.activity.as_ref().filter(|_| staged);
        if now.is_some_and(|a| a.key == key && a.name == name) {
            return;
        }
        // Cinema is the call's, so the next activity in the call keeps it.
        let cinema = now.is_some_and(|a| a.cinema);
        self.shell.stage.activity = Some(StageActivity { key, name, cinema });
        self.activity.staged = true;
        self.sync_stage_tiles();
    }

    /// The call's view, as the web's `returnToChannel`: the stage opens on
    /// the call, whatever of the call's panels was open over it.
    pub(super) fn open_call_view(&mut self) {
        self.shell.sound_page = None;
        self.shell.devices_open = false;
        if !self.shell.media_open {
            self.media_action(Control::Media);
        }
    }

    /// The activity is on the stage now, in its part of it.
    pub(super) fn on_stage(&self) -> bool {
        self.activity.staged && self.activity_mode() == Some(Mode::Stage)
    }

    /// The parts of a call's activity on the stage: its content is the part
    /// the stage keeps for it; what it is and its tools stand at the left
    /// of the call's bar, the way out and the host's menu at its right end,
    /// as the web's.
    pub(super) fn stage_parts(&self, s: &Session, mut targets: Vec<(Target, Rect)>) -> Parts {
        let slot = self.activity_slot().unwrap_or_default();
        let content = Rect::new(slot.x, slot.y, slot.width, slot.height);
        let mut parts = Parts {
            frame: content,
            content,
            bar: None,
            foot: None,
            dock: None,
            identity: None,
            menu: None,
            settings: None,
            devices: vec![],
            card: None,
            targets: vec![],
        };
        let Some(bar) = self.activity_bar() else {
            parts.targets = targets;
            return parts;
        };
        let (second, word) = words(&bar);
        let row = bar.row;
        let mid = row.y + row.height as i32 / 2;
        let host = s.presence.host;
        let lw = if word {
            14 + 16 + 7 + leave_face().width(leave_label(s)) + if host { 10 } else { 14 }
        } else {
            40
        };
        let end = row.x + row.width as i32;
        let more = Rect::new(end - 28, mid - 22, 28, 44);
        let leave_x = end - if host { 28 } else { 0 } - lw as i32;
        targets.push((Target::Leave, Rect::new(leave_x, mid - 22, lw, 44)));
        if host {
            targets.push((Target::More, more));
        }
        // What it is and its tools, up to the call's controls.
        let left = row.x;
        let limit = bar.call.map_or(leave_x, |(l, _)| l) - 12;
        let room = (limit - left).max(0) as u32;
        let all = tools(s, true);
        let tools = if room >= 50 + 8 + all.len() as u32 * 44 - 4 {
            all
        } else {
            tools(s, false)
        };
        let tools_w = tools.len() as u32 * 44 - 4;
        let text = if bar.width <= 400 {
            0
        } else if second {
            id_face()
                .width(&s.handle.title)
                .max(width(&Self::identity_line(s), 12))
        } else {
            id_face().width(&s.handle.title)
        };
        let full = if text == 0 {
            50
        } else {
            7 + 34 + 10 + text + 12
        };
        let id_w = full.min(360).min(room.saturating_sub(tools_w + 8));
        let mut x = left;
        if id_w >= 50 {
            parts.identity = Some(Rect::new(left, mid - 25, id_w, 50));
            x += id_w as i32 + 8;
        }
        for t in tools {
            targets.push((t, Rect::new(x, mid - 20, 40, 40)));
            x += 44;
        }
        parts.menu = (s.menu && host).then(|| {
            let w = 288.min(row.width);
            let note = self.handover();
            let h = 4 + 36 + 36 + 6 + line_count(&note, 12, w - 16) * 17 + 8;
            let r = Rect::new(
                (more.x + more.width as i32 - w as i32).max(row.x),
                more.y - 8 - h as i32,
                w,
                h,
            );
            targets.push((Target::Change, Rect::new(r.x + 4, r.y + 4, w - 8, 36)));
            targets.push((Target::End, Rect::new(r.x + 4, r.y + 40, w - 8, 36)));
            r
        });
        parts.foot = Some(row);
        parts.targets = targets;
        parts
    }

    /// Whether the activity's name keeps its second line, and the way out
    /// its word, on a stage this wide, as the web's narrow rules.
    pub(super) fn stage_words(&self) -> (bool, bool) {
        self.activity_bar().map_or((true, true), |b| words(&b))
    }

    /// The activity's controls as the stage's stops: those before the
    /// call's controls, and those after them.
    pub(crate) fn activity_stops(&self) -> (Vec<Stop>, Vec<Stop>) {
        let (mut first, mut after) = (vec![], vec![]);
        if self.activity_mode() != Some(Mode::Stage) || !self.activity.staged {
            return (first, after);
        }
        let (Some(parts), Some(s)) = (self.session_parts(), self.activity.session.as_ref()) else {
            return (first, after);
        };
        for (t, r) in parts.targets {
            let stop = (Control::Act(ActivityPart(t)), r, title(s, t));
            if last(t) {
                after.push(stop)
            } else {
                first.push(stop)
            }
        }
        (first, after)
    }

    /// The stage's put the activity there: its session's own.
    pub(crate) fn activity_staged(&self) -> bool {
        self.activity.staged
    }

    /// A control of the activity pressed through the stage.
    pub(crate) fn press_activity_part(&mut self, ActivityPart(t): ActivityPart) {
        if self.on_stage() {
            self.session_fire(t, self.activity.clock);
        }
    }

    /// The call's activity runs on out of view: its name, for the dock's
    /// way back to it.
    pub(crate) fn activity_away(&self) -> Option<&str> {
        let s = self.activity.session.as_ref()?;
        (self.activity.staged && !self.stage_panel()).then_some(s.handle.title.as_str())
    }

    /// What of the activity is under the pointer among its own controls,
    /// unless an open call panel covers it there.
    fn stage_hover(&self, parts: &Parts) -> Option<Target> {
        let covered = self.shell.pop.menu.is_some() && self.pop_covers_pointer();
        self.pointer
            .filter(|_| !covered)
            .and_then(|xy| self.session_hit(parts, xy))
    }

    /// Paints the activity's controls in the call's bar, and its settings
    /// and menu over it.
    pub(crate) fn paint_stage_controls(&self, s: &mut Surface) {
        if !self.on_stage() {
            return;
        }
        let (Some(parts), Some(session)) = (self.session_parts(), self.activity.session.as_ref())
        else {
            return;
        };
        let Some(row) = parts.foot else {
            return;
        };
        let hover = self.stage_hover(&parts).filter(|t| *t != Target::Body);
        let lit = |t: Target| hover == Some(t) || (session.focused && session.focus == Some(t));
        let focus = |s: &mut Surface, t: Target, r: Rect, radius: u32| {
            if session.focused && session.focus == Some(t) {
                s.border(r, radius, 2, LILAC)
            }
        };
        self.paint_tools(s, &parts, session, &lit, &focus);
        self.paint_foot(s, row, &parts, session, &lit);
        if let Some(r) = parts.settings {
            self.paint_settings(s, r, &parts, session, &lit, &focus);
        }
    }

    /// The corners of the activity's part: square in cinema, where it
    /// reaches the stage's edges, as the web's slot loses its margin there.
    pub(crate) fn slot_radius(&self) -> u32 {
        if self.activity_slot().is_some_and(|k| k.cinema) {
            0
        } else {
            14
        }
    }

    /// Paints the session into its part of the stage. False while no
    /// session is there.
    pub(crate) fn paint_slot_body(&self, s: &mut Surface, r: Rect) -> bool {
        if !self.on_stage() {
            return false;
        }
        let Some(parts) = self.session_parts() else {
            return false;
        };
        let session = self.activity.session.as_ref().unwrap();
        let radius = self.slot_radius();
        s.rounded(r, radius, session.body.backdrop());
        let hover = self.stage_hover(&parts);
        s.with_clip(r, |s| self.paint_content(s, &parts, hover));
        true
    }

    /// What the stage passes to the activity on it, already in its part,
    /// given to the body as the window's input at the same place. True when
    /// the body took it; None while no session is on the stage.
    pub(crate) fn slot_body_input(&mut self, input: &SlotInput) -> Option<bool> {
        if !self.on_stage() {
            return None;
        }
        let parts = self.session_parts()?;
        // Over loading or a failure the card has the place.
        if parts.card.is_some() {
            return Some(false);
        }
        let area = parts.content;
        let pointer = self.pointer;
        let s = self.activity.session.as_mut()?;
        let at = |x: i32, y: i32| Some((area.x + x, area.y + y));
        let (event, pointer) = match input {
            SlotInput::Move { x, y } => (Event::Move(area.x + x, area.y + y), at(*x, *y)),
            SlotInput::Leave => (Event::Leave, None),
            SlotInput::Press { x, y } => (Event::Down, at(*x, *y)),
            SlotInput::Release { x, y } => (Event::Up, at(*x, *y)),
            SlotInput::Secondary { x, y } => (Event::Secondary, at(*x, *y)),
            SlotInput::Scroll { x, y, lines } => (Event::Scroll(*lines), at(*x, *y)),
            SlotInput::Text(t) => (Event::Text(t.clone()), pointer),
            SlotInput::Preedit(t) => (Event::Preedit(t.clone()), pointer),
            SlotInput::Key(k) => (Event::Key(key(*k)), pointer),
            SlotInput::Raw(k) => (Event::Raw(k.clone()), pointer),
            SlotInput::Tab { reverse } => {
                return Some(s.body.tab(area, *reverse) == Tab::Took);
            }
        };
        Some(s.body.input(area, &event, pointer, &s.handle))
    }

    /// What the activity's own controls on the stage are given: the
    /// pointer over them and their settings and menu, and the keys of the
    /// one the stage's keyboard is on. True when used; the rest goes on to
    /// the stage, which hands the body its share.
    pub(super) fn stage_controls_event(&mut self, event: &Event, now: u64) -> bool {
        let Some(parts) = self.session_parts() else {
            return false;
        };
        let at = match event {
            Event::Move(x, y) => Some((*x, *y)),
            _ => self.pointer,
        };
        // An open call panel keeps the pointer over it.
        let covered = |(x, y): (i32, i32)| self.shell.pop.menu.is_some() && self.pop_covers(x, y);
        let at = at.filter(|xy| !covered(*xy));
        let hit = at
            .and_then(|xy| self.session_hit(&parts, xy))
            .filter(|t| *t != Target::Body);
        let over = hit.is_some() || at.is_some_and(|xy| Self::activity_popup(&parts, xy));
        let keyed = match self.shell.media_focus {
            Some(Control::Act(ActivityPart(t))) => Some(t),
            _ => None,
        };
        let held = self.slot_held();
        let track = |t: Target| parts.targets.iter().find(|(k, _)| *k == t).map(|(_, r)| *r);
        let Some(s) = self.activity.session.as_mut() else {
            return false;
        };
        let fire = match event {
            Event::Move(x, y) => {
                if let Some((t, ..)) = s.drag {
                    if let Some(r) = track(t) {
                        slide(s, &mut self.voice, t, volume_at(r, *x));
                    }
                    self.pointer = Some((*x, *y));
                    return true;
                }
                if held || !over {
                    return false;
                }
                self.pointer = Some((*x, *y));
                self.shell.media_focus = None;
                self.slot_pointer_left();
                return true;
            }
            Event::Down => {
                if held {
                    return false;
                }
                if !over {
                    // A press elsewhere closes them and goes on.
                    s.menu = false;
                    s.settings = false;
                    return false;
                }
                if s.menu && !matches!(hit, Some(Target::More | Target::Change | Target::End)) {
                    s.menu = false;
                }
                let in_settings = parts
                    .settings
                    .is_some_and(|r| at.is_some_and(|(x, y)| r.contains(x, y)));
                if s.settings && hit != Some(Target::Settings) && !in_settings {
                    s.settings = false;
                }
                s.pressed = hit;
                if let (Some(t), Some(xy)) = (hit, at)
                    && t.slider()
                {
                    if let Some(r) = track(t) {
                        slide(s, &mut self.voice, t, volume_at(r, xy.0));
                    }
                    s.drag = Some((t, xy, s.frame));
                    // The arrows go on from where the pointer set it.
                    self.shell.media_focus = Some(Control::Act(ActivityPart(t)));
                }
                // The keyboard leaves the activity for its controls.
                self.shell.stage.slot.keys = false;
                self.focus.focused = None;
                return true;
            }
            Event::Up => {
                if let Some((t, ..)) = s.drag.take() {
                    if t == Target::CallVolume {
                        keep_call_volume(&mut self.voice);
                    }
                    s.pressed = None;
                    return true;
                }
                if held {
                    return false;
                }
                let Some(pressed) = s.pressed.take() else {
                    return false;
                };
                (hit == Some(pressed)).then_some(pressed)
            }
            Event::Scroll(_) => return over && !held,
            Event::Blur => {
                s.drag = None;
                s.pressed = None;
                return false;
            }
            // Escape closes the settings or the menu before anything else.
            Event::Key(Key::Escape) if s.settings || s.menu => {
                let back = if s.settings {
                    Target::Settings
                } else {
                    Target::More
                };
                s.settings = false;
                s.menu = false;
                if keyed.is_some() {
                    self.shell.media_focus = Some(Control::Act(ActivityPart(back)));
                }
                return true;
            }
            Event::Key(Key::Enter | Key::Submit) if keyed.is_some() => keyed,
            Event::Text(t) if t == " " && keyed.is_some() => keyed,
            Event::Key(k @ (Key::Left | Key::Right)) if keyed.is_some_and(Target::slider) => {
                let t = keyed.unwrap();
                let step = if *k == Key::Left { -5 } else { 5 };
                let level = match t {
                    Target::Volume => s.volume,
                    _ => self.voice.as_ref().map_or(0, |v| v.position(1)),
                };
                let level = (i32::from(level) + step).clamp(0, 100) as u8;
                slide(s, &mut self.voice, t, level);
                if t == Target::CallVolume {
                    keep_call_volume(&mut self.voice);
                }
                return true;
            }
            _ => return false,
        };
        if let Some(t) = fire {
            self.session_fire(t, now)
        }
        true
    }

    /// The body has the keyboard exactly while the stage gives it to the
    /// activity: a press it took, Enter on its stop, or a screen reader.
    /// One of its controls has it while the stage's keyboard is on that
    /// control's stop.
    pub(super) fn follow_stage_keys(&mut self) {
        let on = self.on_stage();
        let mut keyed = match self.shell.media_focus {
            Some(Control::Act(ActivityPart(t))) => Some(t),
            _ => None,
        };
        // A stop that went, with its settings or with the activity.
        if let Some(t) = keyed
            && !(on
                && self
                    .session_parts()
                    .is_some_and(|p| p.targets.iter().any(|(k, _)| *k == t)))
        {
            self.shell.media_focus = None;
            keyed = None;
        }
        let keys = self.shell.stage.slot.keys && on;
        let full = self.activity_mode() == Some(Mode::Full);
        let Some(s) = self
            .activity
            .session
            .as_mut()
            .filter(|s| s.voice() && !s.confirm && s.consent.is_none())
        else {
            return;
        };
        if keys {
            s.focused = true;
            s.focus = Some(Target::Body);
            // Enter on the slot's stop gives the keyboard without a press.
            if !s.body.focused() {
                s.body.take_keys();
            }
        } else if let Some(t) = keyed {
            if s.focus == Some(Target::Body) {
                s.body.blur();
            }
            s.focused = true;
            s.focus = Some(t);
        } else if !full && s.focus.is_some() {
            if s.focus == Some(Target::Body) {
                s.body.blur();
            }
            s.focused = false;
            s.focus = None;
        }
    }
}

/// Whether the activity's name keeps its second line, and the way out its
/// word: beside the call's controls above 1100 px, in a row of their own
/// above 560 px.
fn words(bar: &ActivityBar) -> (bool, bool) {
    let wide = if bar.call.is_some() {
        bar.width > 1100
    } else {
        bar.width > 560
    };
    (wide, wide)
}
