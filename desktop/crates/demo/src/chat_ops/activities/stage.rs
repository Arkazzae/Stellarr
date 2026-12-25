//! A call's activity on the call's stage, as the web's `CallStage` shows it.
//! The stage keeps a part for the activity of the call you are in, with the
//! people in one row under it, and says where that part is
//! (`shell/media/activity_slot.rs`). This view tells the stage which
//! activity that is, puts the session's body in that part, and hands the
//! body the input the stage passes on, at the same place in the window.
//! Off the call's view the activity runs on out of sight. Leaving the call
//! leaves its activity, as the web's `ActivitiesProvider` does.
use super::consent::device_stop;
use super::foot::{LINE_SPACE, MARK, WayOut};
use super::settings::{keep_call_volume, slide, slide_key, volume_at};
use super::window::{Parts, SPACE_RADIUS, Target, leave_label};
use super::*;
use crate::shell::{ActivityBar, SlotInput, SlotKey, StageActivity};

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
        Target::Mic => web!("voice.microphone"),
        Target::Headphones => web!("shell.muteSound"),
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
        let inside = self.activity.sessions.on(Side::Call);
        if inside.is_some_and(|s| room.as_deref() != Some(s.place.as_str())) {
            self.leave_on(Side::Call);
        }
        let inside = self.activity.sessions.on(Side::Call);
        let want = inside.map(|s| StageActivity {
            key: s.handle.id.clone(),
            install: s.handle.install.clone(),
            name: s.handle.title.clone(),
        });
        let Some(want) = want else {
            if std::mem::take(&mut self.activity.staged) {
                self.shell.stage.activity = None;
                self.sync_stage_tiles();
            }
            return;
        };
        let staged = self.activity.staged;
        if staged && self.shell.stage.activity.as_ref() == Some(&want) {
            return;
        }
        self.shell.stage.activity = Some(want);
        self.activity.staged = true;
        self.sync_stage_tiles();
    }

    /// The activity is on the stage now, in its part of it.
    pub(super) fn on_stage(&self) -> bool {
        self.activity.staged && self.mode_on(Side::Call) == Some(Mode::Stage)
    }

    /// The parts of a call's activity on the stage: its content is the part
    /// the stage keeps for it; what it is and its tools stand at the left
    /// of the call's bar, the way out and the host's menu at its right end,
    /// as the web's.
    pub(super) fn stage_parts(&self, s: &Session) -> Parts {
        let slot = self.activity_slot().unwrap_or_default();
        let content = Rect::new(slot.x, slot.y, slot.width, slot.height);
        let mut parts = Parts::new(content, content);
        let Some(bar) = self.activity_bar() else {
            return parts;
        };
        let words = Words::of(&bar);
        let row = bar.row;
        let mid = row.y + row.height as i32 / 2;
        let host = s.presence.host;
        let mut way = WayOut::new(words.out, host);
        // In a row of its own the way out ends the same for everyone.
        if bar.width <= 920 && words.out {
            way.right = 10;
        }
        let out = self.way_out(s, (row.x + row.width as i32, mid), way);
        let leave = out[0].1;
        let beside = bar.call.is_some();
        let mut end = leave.x;
        if beside {
            parts.line = Some(Rect::new(leave.x - 11, mid - 12, 1, 24));
            end -= LINE_SPACE;
        }
        // What it is and its tools, up to the call's controls.
        let pad = if bar.width <= 400 { 3 } else { 4 };
        let limit = bar.call.map_or(end - 8, |(left, _)| left - 12);
        let list = self.tools_in(s, limit - row.x, pad);
        let tools = self.tools_width(&list, pad);
        // GIPHY's mark ends the call's side of the bar.
        let from = bar.call.map_or(row.x + tools + 16, |(_, right)| right + 4);
        let mark = s.body.giphy() && end - from >= MARK;
        if mark {
            let y = mid - page::GIPHY.1 as i32 / 2;
            parts.mark = Some((end - MARK + 6, y));
        }
        let limit = limit - if mark && !beside { MARK + 4 } else { 0 };
        let space = limit - tools - 8 - row.x;
        let shown = (words.name, words.second);
        parts.identity = Self::identity_box(s, (row.x, mid), space, shown);
        let x = row.x + parts.identity.map_or(0, |r| r.width as i32 + 8);
        let (pill, buttons) = self.tools_pill(&list, (x, mid), pad);
        parts.tools = Some(pill);
        parts.targets.extend(buttons);
        parts.targets.extend(out);
        parts.foot = Some(row);
        self.host_menu(s, row.x, &mut parts);
        parts
    }

    /// The activity's controls as the stage's stops: those before the
    /// call's controls, and those after them.
    pub(crate) fn activity_stops(&self) -> (Vec<Stop>, Vec<Stop>) {
        let (mut first, mut after) = (vec![], vec![]);
        if !self.on_stage() {
            return (first, after);
        }
        let running = self.activity.sessions.on(Side::Call);
        let (Some(parts), Some(s)) = (self.parts_on(Side::Call), running) else {
            return (first, after);
        };
        for (t, r) in parts.all() {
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
            self.fire_on(Side::Call, t);
        }
    }

    /// The call's activity runs on out of view: its name, for the dock's
    /// way back to it.
    pub(crate) fn activity_away(&self) -> Option<&str> {
        let s = self.activity.sessions.on(Side::Call)?;
        (self.activity.staged && !self.stage_shown()).then_some(s.handle.title.as_str())
    }

    /// What of the activity is under the pointer among its own controls,
    /// unless an open call panel or your own activity covers it there.
    fn stage_hover(&self, parts: &Parts) -> Option<Target> {
        let covered = self.pop_here().is_some() && self.pop_covers_pointer();
        self.pointer
            .filter(|_| !covered && !self.call_covered())
            .filter(|xy| !self.own_over(*xy))
            .and_then(|xy| self.session_hit(parts, xy))
    }

    /// Paints the activity's controls in the call's bar, and its settings
    /// and menu over it.
    pub(crate) fn paint_stage_controls(&self, s: &mut Surface) {
        if !self.on_stage() {
            return;
        }
        let running = self.activity.sessions.on(Side::Call);
        let (Some(parts), Some(session)) = (self.parts_on(Side::Call), running) else {
            return;
        };
        let Some(bar) = self.activity_bar() else {
            return;
        };
        let hover = self.stage_hover(&parts).filter(|t| *t != Target::Body);
        self.paint_foot(s, &parts, session, hover, Words::of(&bar).second);
        self.paint_settings(s, &parts, session, hover);
    }

    /// The corners of the activity's part, in cinema too.
    pub(crate) fn slot_radius(&self) -> u32 {
        SPACE_RADIUS
    }

    /// Paints the session into its part of the stage. False while no
    /// session is there.
    pub(crate) fn paint_slot_body(&self, s: &mut Surface, _: Rect) -> bool {
        if !self.on_stage() {
            return false;
        }
        let running = self.activity.sessions.on(Side::Call);
        let (Some(parts), Some(session)) = (self.parts_on(Side::Call), running) else {
            return false;
        };
        if !self.call_page_covered() {
            let hover = self.stage_hover(&parts);
            self.paint_space(s, &parts, session, hover);
        }
        true
    }

    /// What the stage passes to the activity on it, already in its part,
    /// given to the body as the window's input at the same place. True when
    /// the body took it; None while no session is on the stage.
    pub(crate) fn slot_body_input(&mut self, input: &SlotInput) -> Option<bool> {
        if !self.on_stage() {
            return None;
        }
        let parts = self.parts_on(Side::Call)?;
        // It is loading, or a failure's card has the place.
        if !parts.open() {
            return Some(false);
        }
        // The stage counts from its part's corner; the page stands in it.
        let (area, slot) = (parts.page(), parts.content);
        let pointer = self.pointer;
        let s = self.activity.sessions.on_mut(Side::Call)?;
        let at = |x: i32, y: i32| Some((slot.x + x, slot.y + y));
        let (event, pointer) = match input {
            SlotInput::Move { x, y } => (Event::Move(slot.x + x, slot.y + y), at(*x, *y)),
            SlotInput::Leave => (Event::Leave, None),
            SlotInput::Press { x, y } => (Event::Down, at(*x, *y)),
            SlotInput::Release { x, y } => (Event::Up, at(*x, *y)),
            SlotInput::Secondary { x, y } => (Event::Secondary, at(*x, *y)),
            SlotInput::Scroll { x, y, lines } => (Event::Scroll(*lines), at(*x, *y)),
            SlotInput::Text(t) => (Event::Text(t.clone()), pointer),
            SlotInput::Paste(t) => (Event::Paste(t.clone()), pointer),
            SlotInput::Preedit(t) => (Event::Preedit(t.clone()), pointer),
            SlotInput::Key(k) => (Event::Key(key(*k)), pointer),
            SlotInput::Raw(k) => (Event::Raw(k.clone()), pointer),
            SlotInput::Tab { reverse } => {
                s.body.tab(area, *reverse);
                return Some(true);
            }
        };
        Some(s.body.input(area, &event, pointer, &s.handle))
    }

    /// What the activity's own controls on the stage are given: the
    /// pointer over them and their settings and menu, and the keys of the
    /// one the stage's keyboard is on. True when used; the rest goes on to
    /// the stage, which hands the body its share.
    pub(super) fn stage_controls_event(&mut self, event: &Event) -> bool {
        let Some(parts) = self.parts_on(Side::Call) else {
            return false;
        };
        let at = match event {
            Event::Move(x, y) => Some((*x, *y)),
            _ => self.pointer,
        };
        // An open call panel keeps the pointer over it.
        let covered = |(x, y): (i32, i32)| self.pop_here().is_some() && self.pop_covers(x, y);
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
        let Some(s) = self.activity.sessions.on_mut(Side::Call) else {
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
            Event::Scroll(d) if over && !held => {
                let inside = |r: Rect| at.is_some_and(|(x, y)| r.contains(x, y));
                if parts.settings.is_some_and(inside) {
                    s.scroll_settings(&parts, *d);
                }
                return true;
            }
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
            Event::Key(k)
                if keyed
                    .filter(|t| t.slider())
                    .is_some_and(|t| slide_key(s, &mut self.voice, t, *k)) =>
            {
                return true;
            }
            _ => return false,
        };
        if let Some(t) = fire {
            self.fire_on(Side::Call, t)
        }
        true
    }

    /// The keyboard goes from the stage to your own activity over it.
    pub(super) fn stage_lets_go(&mut self) {
        self.shell.stage.slot.keys = false;
        self.shell.media_focus = None;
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
                    .parts_on(Side::Call)
                    .is_some_and(|p| p.targets.iter().any(|(k, _)| *k == t)))
        {
            self.shell.media_focus = None;
            keyed = None;
        }
        let keys = self.shell.stage.slot.keys && on;
        let full = self.mode_on(Side::Call) == Some(Mode::Full);
        let running = self.activity.sessions.on_mut(Side::Call);
        let Some(s) = running.filter(|s| s.end.is_none() && s.consent.is_none()) else {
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
            if s.focus.replace(t) != Some(t) {
                self.reveal_setting(Side::Call);
            }
        } else if !full && s.focus.is_some() {
            if s.focus == Some(Target::Body) {
                s.body.blur();
            }
            s.focused = false;
            s.focus = None;
        }
    }
}

/// What the web's bar still says at its width: the activity's name, the line
/// under it, and the word on the way out. Beside the call's controls the
/// last two go below 1100 px; in a row of their own they are back, down to
/// 560 px.
struct Words {
    name: bool,
    second: bool,
    out: bool,
}
impl Words {
    fn of(bar: &ActivityBar) -> Self {
        let wide = if bar.call.is_some() {
            bar.width > 1100
        } else {
            bar.width > 560
        };
        Self {
            name: bar.width > 400,
            second: wide,
            out: wide,
        }
    }
}
