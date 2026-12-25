//! What a screen reader is told of an activity: the picker and the swap
//! question, the window or the room's bar with its settings and the host's
//! menu, the stops inside the body and the question before ending it. Your
//! own activity's row in the rail is read with the rail (`rail.rs`).
//! Labels are the web client's.
use super::consent::{device_name, device_stop};
use super::window::{Parts, Target as Bar};
use super::*;
use crate::accessibility::groups::Groups;
use crate::accessibility::{Snapshot, Target as Access};
use accesskit::{Action as Press, Live, Node, Role, Toggled};
use stellarr_client::voice::Controller;

/// A place in an activity that a screen reader names, or moves to, and in
/// which of the two that can run. The picker and the questions have no side.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Stop {
    side: Option<Side>,
    at: At,
}
impl From<At> for Stop {
    fn from(at: At) -> Self {
        Self { side: None, at }
    }
}
impl From<(Side, At)> for Stop {
    fn from((side, at): (Side, At)) -> Self {
        let side = Some(side);
        Self { side, at }
    }
}
#[derive(Clone, Copy, PartialEq)]
pub(super) enum At {
    /// What holds the rest: the picker's sheet, a question, the activity's
    /// frame, the host's menu and the settings.
    Sheet,
    Question,
    Frame,
    Menu,
    Settings,
    /// The line over the content, or the picker's failed list.
    Status,
    /// The line on how to leave full screen.
    Keyboard,
    /// Loading or a failure, over the content or in the picker's body.
    Notice,
    /// Words that are read, by their place among them.
    Text(usize),
    Picker(picker::Target),
    /// An answer of the question that is open.
    Answer(crate::controls::Stop),
    Bar(Bar),
    /// A stop inside the body, by its place in its Tab order.
    Inside(usize),
}

/// How the activity stands to the rest of the tree.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Layer {
    /// Nothing of it shows, or something is drawn over it.
    Off,
    /// The picker, a question or full screen: nothing else is read.
    Alone,
    /// Your own in the room column, where the room's rows and controls were;
    /// the rails stay.
    Room,
    /// Your own in its window over the chat, read with it.
    Beside,
}

/// A node that names what lies in it and is not a stop itself.
pub(super) fn holder<'a>(
    tree: &'a mut Snapshot,
    at: impl Into<Stop>,
    r: Rect,
    role: Role,
    label: &str,
) -> &'a mut Node {
    let mut node = Node::new(role);
    node.set_label(label);
    tree.push(Access::Activity(at.into()), r, node, false)
}
/// A line read out when it changes.
pub(super) fn status(tree: &mut Snapshot, at: impl Into<Stop>, r: Rect, label: &str, live: Live) {
    let mut node = Node::new(Role::Status);
    node.set_live(live);
    node.set_live_atomic();
    node.set_label(label);
    tree.push(Access::Activity(at.into()), r, node, false);
}
/// Words that are read and not pressed, each under its own number.
#[derive(Default)]
pub(super) struct Lines {
    side: Option<Side>,
    said: usize,
}
impl Lines {
    fn on(side: Side) -> Self {
        let side = Some(side);
        Self { side, said: 0 }
    }
    pub(super) fn say(&mut self, tree: &mut Snapshot, r: Rect, words: &str) {
        let mut node = Node::new(Role::Label);
        node.set_value(words);
        let at = At::Text(self.said);
        let stop = Stop {
            side: self.side,
            at,
        };
        tree.push(Access::Activity(stop), r, node, false);
        self.said += 1;
    }
}
/// A stop the keyboard reaches, which Enter or Space then presses.
pub(super) fn stop<'a>(
    tree: &'a mut Snapshot,
    at: impl Into<Stop>,
    r: Rect,
    role: Role,
    label: &str,
    focused: bool,
) -> &'a mut Node {
    let node = tree.control(Access::Activity(at.into()), r, role, label, focused);
    if matches!(role, Role::MenuItem | Role::CheckBox) {
        node.add_action(Press::Click);
    }
    node
}

impl ChatScene {
    pub(crate) fn activity_layer(&self) -> Layer {
        // The question about a device lies over all of it.
        if self.consent_open() {
            return Layer::Alone;
        }
        // Drawn over the activity, and over the rest too.
        if self.appearance.open || self.tools.is_open() || self.shell.menu.is_some() {
            return Layer::Off;
        }
        let full = |side| self.mode_on(side) == Some(Mode::Full);
        let asked = self.picker_shown() || self.end_asked().is_some();
        if asked || Side::BOTH.into_iter().any(full) {
            return Layer::Alone;
        }
        match self.mode_on(Side::Own) {
            Some(mode) if self.activity_covered(mode) => Layer::Off,
            Some(Mode::Room) => Layer::Room,
            Some(Mode::Window) => Layer::Beside,
            // In the background nothing of it is on screen.
            _ => Layer::Off,
        }
    }
    /// An activity fills the window or the room's column, so nothing of the
    /// messages shows.
    pub(crate) fn activity_hides_room(&self) -> bool {
        let full = |side| self.mode_on(side) == Some(Mode::Full);
        self.activity_enlarged() || Side::BOTH.into_iter().any(full)
    }
    /// The side in front of the rest: the one in full screen, or your own
    /// where it shows.
    pub(super) fn front_side(&self) -> Option<Side> {
        if self.activity_layer() == Layer::Off {
            None
        } else if self.mode_on(Side::Call) == Some(Mode::Full) {
            Some(Side::Call)
        } else {
            Some(Side::Own)
        }
    }
    /// The call's activity can be reached on the stage, whose stop names it.
    fn stage_reached(&self) -> bool {
        self.on_stage()
            && !self.call_covered()
            && !self.appearance.open
            && !self.tools.is_open()
            && self.shell.menu.is_none()
            && self.banner().is_none()
            && self.activity_layer() != Layer::Alone
    }
    /// The room column while an activity fills it: the room's rows and
    /// controls there lie under it, covered or not.
    pub(crate) fn activity_room(&self) -> Option<Rect> {
        self.activity_enlarged().then(|| self.room_frame())
    }
    pub(crate) fn accessible_activity(&self, tree: &mut Snapshot) {
        if self.consent_open() {
            return self.accessible_activity_question(tree);
        }
        if self.picker_shown() {
            return self.accessible_picker(tree);
        }
        if self.end_asked().is_some() {
            return self.accessible_activity_question(tree);
        }
        if let Some(side) = self.front_side() {
            self.accessible_side(tree, side)
        }
    }
    /// The call's activity on the stage, read after the stage's own stops.
    pub(crate) fn accessible_stage_activity(&self, tree: &mut Snapshot) {
        if self.stage_reached() {
            self.accessible_side(tree, Side::Call)
        }
    }
    fn accessible_side(&self, tree: &mut Snapshot, side: Side) {
        let running = self.activity.sessions.on(side);
        let shown = (running, self.mode_on(side), self.parts_on(side));
        if let (Some(s), Some(mode), Some(parts)) = shown {
            self.accessible_session(tree, s, mode, &parts)
        }
    }
    /// Moves the keyboard to a place in the activity, as Tab would, so that
    /// Enter presses it. False for a place that is not there now.
    pub(crate) fn focus_activity(&mut self, Stop { side, at }: Stop) -> bool {
        // On the stage, or in front.
        let reached = match side {
            Some(Side::Call) if self.stage_reached() => true,
            Some(side) => self.front_side() == Some(side),
            None => self.activity_layer() != Layer::Off,
        };
        if !reached {
            return false;
        }
        let consent = self.consent_open();
        let moved = match at {
            At::Answer(stop) => {
                let asking = self.asking();
                asking.map(|asking| asking.at = stop).is_some()
            }
            _ if consent => false,
            At::Picker(t) => self.focus_picker(t),
            At::Bar(t) => side.is_some_and(|side| self.focus_bar(side, t)),
            At::Inside(k) => side.is_some_and(|side| self.focus_inside(side, k)),
            _ => false,
        };
        // The question about a device leaves the keyboard's place as it was.
        if moved && !consent {
            self.focus.focused = None;
            self.focus.pressed = None;
            self.blur_panel();
        }
        moved
    }
    /// The keyboard went to the chat: the activity lets it go.
    pub(crate) fn blur_activity(&mut self) {
        for s in self.activity.sessions.both_mut() {
            s.let_keys_go()
        }
    }
    /// The keyboard goes to the activity on this side, away from the other.
    fn keys_to(&mut self, side: Side) {
        if side == Side::Own {
            self.stage_lets_go()
        } else if let Some(s) = self.activity.sessions.on_mut(Side::Own) {
            s.let_keys_go()
        }
    }
    fn focus_bar(&mut self, side: Side, t: Bar) -> bool {
        if self.picker_shown() {
            return false;
        }
        let (Some(mode), Some(parts)) = (self.mode_on(side), self.parts_on(side)) else {
            return false;
        };
        let docked = mode == Mode::Full && self.dock_on(side).1.iter().any(|(k, _)| *k == t);
        let Some(s) = self.activity.sessions.on_mut(side) else {
            return false;
        };
        // Full screen's dock comes up for the keyboard, as it does for Tab.
        let there = s.end.is_none()
            && !matches!(t, Bar::Body | Bar::Size)
            && (docked || parts.targets.iter().any(|(k, _)| *k == t));
        if !there {
            return false;
        }
        s.focused = true;
        s.focus = Some(t);
        s.body.blur();
        s.dock |= docked;
        self.keys_to(side);
        // On the stage the stage's keyboard is on the control's stop.
        if mode == Mode::Stage {
            self.shell.media_focus = Some(Control::Act(super::ActivityPart(t)));
            self.shell.stage.slot.keys = false;
        }
        true
    }
    fn focus_inside(&mut self, side: Side, k: usize) -> bool {
        if self.picker_shown() {
            return false;
        }
        let Some(parts) = self.parts_on(side) else {
            return false;
        };
        let Some(s) = self.activity.sessions.on_mut(side) else {
            return false;
        };
        if s.end.is_some() || !parts.open() || !s.body.focus_stop(k) {
            return false;
        }
        s.focused = true;
        s.focus = Some(Bar::Body);
        self.keys_to(side);
        // On the stage the stage gives the activity the keyboard.
        if self.mode_on(side) == Some(Mode::Stage) {
            self.shell.stage.slot.keys = true;
            self.shell.media_focus = None;
        }
        true
    }

    fn accessible_session(&self, tree: &mut Snapshot, s: &Session, mode: Mode, parts: &Parts) {
        let title = s.handle.title.as_str();
        let side = s.side();
        let mut lines = Lines::on(side);
        // On the stage the stage's own stop names the activity's part.
        let mut outer = None;
        if mode != Mode::Stage {
            let frame = holder(tree, (side, At::Frame), parts.frame, Role::Region, title);
            if mode == Mode::Room {
                frame.set_description(Self::identity_line(s));
            }
            outer = tree.enter();
        }
        if let Some((_, words)) = Self::status_line(s) {
            status(tree, (side, At::Status), parts.content, words, Live::Polite);
        }
        if mode == Mode::Full
            && let Some((r, words)) = self.keyboard_line()
        {
            status(tree, (side, At::Keyboard), r, words, Live::Polite);
        }
        match &parts.card {
            Some((r, words)) => {
                let words = words.join(" ");
                status(tree, (side, At::Notice), *r, &words, Live::Assertive);
            }
            // Its space stands empty meanwhile; a reader is told why.
            None if parts.loading => {
                let words = web!("common.loading");
                let at = (side, At::Notice);
                status(tree, at, parts.content, words, Live::Polite);
            }
            None => {
                let area = parts.page();
                for (r, words) in s.body.reading(area) {
                    if let Some(r) = r.intersection(area) {
                        lines.say(tree, r, &words);
                    }
                }
                let current = s
                    .body
                    .current()
                    .filter(|_| (s.focused || mode == Mode::Full) && s.focus == Some(Bar::Body));
                for (k, (r, name)) in s.body.stops(area).into_iter().enumerate() {
                    if let Some(r) = r.intersection(area) {
                        let at = (side, At::Inside(k));
                        stop(tree, at, r, Role::Button, &name, current == Some(k));
                    }
                }
            }
        }
        for (device, _, row) in parts.devices.iter().filter(|(_, used, _)| !used) {
            let idle = web!("activities.deviceIdle");
            let words = format!("{}: {idle}", device_name(*device));
            lines.say(tree, *row, &words);
        }
        let focus = s.focus.filter(|_| s.focused || mode == Mode::Full);
        let mut targets = parts.all();
        if mode == Mode::Full && parts.dock.is_none() {
            targets.extend(self.dock_on(side).1);
        }
        // The menu or the settings, while their rows are read.
        let row =
            |t: Bar| matches!(t, Bar::Change | Bar::End) || parts.rows.iter().any(|(k, _)| *k == t);
        let mut card = None;
        // Full screen has them all on its dock, but the grip that raises it.
        let mut groups = Groups::default();
        for (t, r) in targets {
            if !row(t)
                && let Some(frame) = card.take()
            {
                tree.leave(frame);
            }
            let docked = mode == Mode::Full && t != Bar::Raise;
            groups.turn(tree, docked.then(|| (Role::Group, web!("activities.dock"))));
            if t == Bar::Change
                && let Some(m) = parts.menu
            {
                holder(
                    tree,
                    (side, At::Menu),
                    m,
                    Role::Menu,
                    web!("activities.more"),
                );
                card = Some(tree.enter());
            }
            if t == Bar::Volume
                && let Some(box_) = parts.settings
            {
                holder(
                    tree,
                    (side, At::Settings),
                    box_,
                    Role::Group,
                    web!("activities.settings"),
                )
                .set_description(web!("activities.settingsDetail"));
                card = Some(tree.enter());
            }
            let Some((role, label)) = bar_label(s, t, title, self.social.open) else {
                continue;
            };
            if card.is_none() {
                groups.hold(tree, r);
            }
            let node = stop(tree, (side, At::Bar(t)), r, role, &label, focus == Some(t));
            match t {
                Bar::More => node.set_expanded(s.menu),
                Bar::Settings => node.set_expanded(s.settings),
                Bar::Rail => {
                    node.set_expanded(self.shell.drawer || self.social.open && self.dm_rail_shown())
                }
                Bar::Sound | Bar::Mute => node.set_toggled(Toggled::from(s.muted)),
                Bar::Mic | Bar::Headphones => {
                    let off = |v: &Controller| if t == Bar::Mic { v.silent() } else { v.deaf };
                    node.set_toggled(Toggled::from(self.voice.as_ref().is_some_and(off)));
                }
                Bar::Volume | Bar::CallVolume => {
                    let level = match t {
                        Bar::Volume => s.volume,
                        _ => self.voice.as_ref().map_or(0, |v| v.volume()),
                    };
                    node.set_numeric_value(f64::from(level));
                    node.set_min_numeric_value(0.);
                    node.set_max_numeric_value(100.);
                    node.set_numeric_value_step(1.);
                }
                Bar::DockAlways => {
                    node.set_toggled(Toggled::from(self.activity.dock_always));
                    node.set_description(web!("activities.dockAlwaysDetail"));
                }
                _ => {}
            }
            // What happens to the hosting, under the host's two items.
            if t == Bar::End
                && let Some(m) = parts.menu
            {
                let note = Rect::new(m.x + 8, r.y + r.height as i32 + 6, r.width, 17);
                lines.say(tree, note, &Self::handover(s));
            }
        }
        if let Some(frame) = card {
            tree.leave(frame);
        }
        groups.turn(tree, None);
        if mode != Mode::Stage {
            tree.leave(outer);
        }
    }

    /// The question that is open, alone.
    pub(super) fn accessible_activity_question(&self, tree: &mut Snapshot) {
        let Some((words, asking)) = self.open_question() else {
            return;
        };
        let question = words.question();
        let card = asking.laid(&question, self.screen());
        let place = |stop: Option<crate::controls::Stop>| {
            Access::Activity(stop.map_or(At::Question, At::Answer).into())
        };
        question.read(tree, &card, asking.at, place, |_| {});
    }
}

/// What a control of the frame, the bar, the dock, the menu or the
/// settings is, with the web client's words for it.
pub(super) fn bar_label(
    s: &Session,
    t: Bar,
    title: &str,
    messages: bool,
) -> Option<(Role, String)> {
    let button = |label: &str| Some((Role::Button, label.to_owned()));
    match t {
        Bar::Body | Bar::Size => None,
        Bar::Grab => Some((
            Role::Group,
            tr_fmt!(
                "Przesuń {}: przeciągnij albo użyj strzałek, ze Shiftem zmieniają rozmiar",
                "Move {}: drag it, or use the arrow keys; with Shift they resize it",
                "{} verschieben: ziehen oder Pfeiltasten, mit Umschalt ändern sie die Größe",
                title
            ),
        )),
        Bar::Minimize => button(web!("activities.window.minimize")),
        Bar::Maximize => button(web!("activities.window.maximize")),
        Bar::Close => button(&tr_fmt!("Zamknij {}", "Close {}", "{} schließen", title)),
        Bar::Restore => button(web!("activities.window.restore")),
        Bar::Rail if messages => button(web!("common.showConversations")),
        Bar::Rail => button(web!("room.showChannels")),
        Bar::Full => button(web!("activities.fullscreen")),
        Bar::Exit => button(web!("voiceBar.fullscreenExit")),
        Bar::Leave | Bar::Quit if s.voice() => button(web!("activities.leave")),
        Bar::Leave | Bar::Quit => button(web!("activities.close")),
        Bar::More => button(web!("activities.more")),
        Bar::Change => Some((Role::MenuItem, web!("activities.change").to_owned())),
        Bar::End => Some((Role::MenuItem, web!("activities.endForAll").to_owned())),
        Bar::Show => button(&tr_fmt!("Wróć do {}", "Back to {}", "Zurück zu {}", title)),
        Bar::Sound => button(web!("activities.gameAudio")),
        Bar::Settings => button(web!("activities.settings")),
        Bar::Mic => button(web!("voice.microphone")),
        Bar::Headphones => button(web!("shell.muteSound")),
        Bar::Raise => button(web!("activities.showDock")),
        Bar::Volume => Some((Role::Slider, web!("activities.gameAudio").to_owned())),
        Bar::Mute => Some((Role::CheckBox, web!("activities.gameMute").to_owned())),
        Bar::CallVolume => Some((Role::Slider, web!("activities.callVolume").to_owned())),
        Bar::DockAlways => Some((Role::CheckBox, web!("activities.dockAlways").to_owned())),
        Bar::Reload | Bar::Retry => button(web!("activities.reload")),
        Bar::VoiceSettings => button(web!("activities.voiceSettings")),
        Bar::Stop(device) | Bar::StopListed(device) => button(device_stop(device)),
    }
}
