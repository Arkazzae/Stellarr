//! What a screen reader is told of an activity: the picker and the swap
//! question, the window or the room's bar with its settings and the host's
//! menu, the stops inside the body and the question before ending it. Your
//! own activity's row in the rail is read with the rail (`rail.rs`).
//! Labels are the web client's.
use super::consent::{device_name, device_stop};
use super::window::{Parts, Target as Bar};
use super::*;
use crate::accessibility::{Snapshot, Target as Access};
use accesskit::{Action as Press, Live, Node, Role, Toggled};
use stellarr_client::voice::Controller;

/// A place in an activity that a screen reader names, or moves to.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Stop(pub(super) At);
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
    /// Loading or a failure, over the content or in the picker's body.
    Notice,
    /// Words that are read, by their place among them.
    Text(usize),
    Picker(picker::Target),
    Swap(question::Choice),
    Consent(question::Choice),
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
    /// In the room column, where the room's rows and controls were; the
    /// rails stay.
    Room,
    /// A window over the chat, read with it.
    Beside,
    /// On the call's stage, read after the stage, whose stop names it.
    Stage,
}

/// A node that names what lies in it and is not a stop itself.
pub(super) fn holder<'a>(
    tree: &'a mut Snapshot,
    at: At,
    r: Rect,
    role: Role,
    label: &str,
) -> &'a mut Node {
    let mut node = Node::new(role);
    node.set_label(label);
    tree.push(Access::Activity(Stop(at)), r, node, false)
}
/// A line read out when it changes.
pub(super) fn status(tree: &mut Snapshot, at: At, r: Rect, label: &str, live: Live) {
    let mut node = Node::new(Role::Status);
    node.set_live(live);
    node.set_live_atomic();
    node.set_label(label);
    tree.push(Access::Activity(Stop(at)), r, node, false);
}
/// Words that are read and not pressed, each under its own number.
#[derive(Default)]
pub(super) struct Lines(usize);
impl Lines {
    pub(super) fn say(&mut self, tree: &mut Snapshot, r: Rect, words: &str) {
        let mut node = Node::new(Role::Label);
        node.set_value(words);
        tree.push(Access::Activity(Stop(At::Text(self.0))), r, node, false);
        self.0 += 1;
    }
}
/// A stop the keyboard reaches, which Enter or Space then presses.
pub(super) fn stop<'a>(
    tree: &'a mut Snapshot,
    at: At,
    r: Rect,
    role: Role,
    label: &str,
    focused: bool,
) -> &'a mut Node {
    let node = tree.control(Access::Activity(Stop(at)), r, role, label, focused);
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
        if self.appearance.open
            || self.tools.is_open()
            || self.shell.menu.is_some()
            || self.banner().is_some()
        {
            return Layer::Off;
        }
        if self.picker_shown() {
            return Layer::Alone;
        }
        let (Some(mode), Some(s)) = (self.activity_mode(), self.activity.session.as_ref()) else {
            return Layer::Off;
        };
        if s.confirm || mode == Mode::Full {
            Layer::Alone
        } else if mode == Mode::Hidden || self.activity_covered(mode) {
            // In the background nothing of it is on screen.
            Layer::Off
        } else if mode == Mode::Stage {
            Layer::Stage
        } else if mode == Mode::Room {
            Layer::Room
        } else {
            Layer::Beside
        }
    }
    /// The room column while an activity fills it: the room's rows and
    /// controls there lie under it, covered or not.
    pub(crate) fn activity_room(&self) -> Option<Rect> {
        self.activity_enlarged().then(|| self.room_frame())
    }
    pub(crate) fn accessible_activity(&self, tree: &mut Snapshot) {
        if self.consent_open() {
            return self.accessible_consent(tree);
        }
        if self.picker_shown() {
            return self.accessible_picker(tree);
        }
        let Some(s) = self.activity.session.as_deref() else {
            return;
        };
        if s.confirm {
            return self.accessible_confirm(tree, s);
        }
        if let (Some(mode), Some(parts)) = (self.activity_mode(), self.session_parts()) {
            self.accessible_session(tree, s, mode, &parts)
        }
    }
    /// Moves the keyboard to a place in the activity, as Tab would, so that
    /// Enter presses it. False for a place that is not there now.
    pub(crate) fn focus_activity(&mut self, Stop(at): Stop) -> bool {
        if self.activity_layer() == Layer::Off {
            return false;
        }
        let shown = self.picker_shown();
        let consent = self.activity.session.as_mut();
        let consent = consent.and_then(|s| s.consent.as_mut());
        if let Some(open) = consent {
            let At::Consent(c) = at else {
                return false;
            };
            open.answer.focus = c;
            return true;
        }
        let moved = match at {
            At::Picker(t) => self.focus_picker(t),
            At::Swap(c) => match self
                .activity
                .picker
                .as_deref_mut()
                .and_then(|p| p.swap.as_mut())
            {
                Some(swap) if shown => {
                    swap.answer.focus = c;
                    true
                }
                _ => false,
            },
            At::Bar(t) => self.focus_bar(t),
            At::Inside(k) => self.focus_inside(k),
            _ => false,
        };
        if moved {
            self.focus.focused = None;
            self.focus.pressed = None;
            self.blur_panel();
        }
        moved
    }
    /// The keyboard went to the chat: the activity lets it go.
    pub(crate) fn blur_activity(&mut self) {
        if let Some(s) = self.activity.session.as_mut() {
            s.focused = false;
            s.focus = None;
            s.body.blur();
        }
    }
    fn focus_bar(&mut self, t: Bar) -> bool {
        if self.picker_shown() {
            return false;
        }
        let (Some(mode), Some(parts)) = (self.activity_mode(), self.session_parts()) else {
            return false;
        };
        let docked = mode == Mode::Full && self.dock_box().1.iter().any(|(k, _)| *k == t);
        let s = self.activity.session.as_mut().unwrap();
        let there = if s.confirm {
            matches!(t, Bar::Cancel | Bar::Confirm)
        } else {
            // Full screen's dock comes up for the keyboard, as it does for Tab.
            !matches!(t, Bar::Body | Bar::Size)
                && (docked || parts.targets.iter().any(|(k, _)| *k == t))
        };
        if !there {
            return false;
        }
        s.focused = true;
        s.focus = Some(t);
        if !s.confirm {
            s.body.blur();
        }
        s.dock |= docked;
        // On the stage the stage's keyboard is on the control's stop; the
        // question before ending keeps its own.
        if mode == Mode::Stage && !s.confirm {
            self.shell.media_focus = Some(Control::Act(super::ActivityPart(t)));
            self.shell.stage.slot.keys = false;
        }
        true
    }
    fn focus_inside(&mut self, k: usize) -> bool {
        if self.picker_shown() {
            return false;
        }
        let Some(parts) = self.session_parts() else {
            return false;
        };
        let s = self.activity.session.as_mut().unwrap();
        if s.confirm || !parts.open() || !s.body.focus_stop(k) {
            return false;
        }
        s.focused = true;
        s.focus = Some(Bar::Body);
        // On the stage the stage gives the activity the keyboard.
        if self.activity_mode() == Some(Mode::Stage) {
            self.shell.stage.slot.keys = true;
            self.shell.media_focus = None;
        }
        true
    }

    fn accessible_session(&self, tree: &mut Snapshot, s: &Session, mode: Mode, parts: &Parts) {
        let title = s.handle.title.as_str();
        let mut lines = Lines::default();
        // On the stage the stage's own stop names the activity's part.
        if mode != Mode::Stage {
            let frame = holder(tree, At::Frame, parts.frame, Role::Region, title);
            if mode == Mode::Room {
                frame.set_description(Self::identity_line(s));
            }
        }
        if let Some((_, words)) = Self::status_line(s) {
            status(tree, At::Status, parts.content, words, Live::Polite);
        }
        match &parts.card {
            Some((r, words)) => {
                status(tree, At::Notice, *r, &words.join(" "), Live::Assertive);
            }
            // Its space stands empty meanwhile; a reader is told why.
            None if parts.loading => {
                let words = web!("common.loading");
                status(tree, At::Notice, parts.content, words, Live::Polite);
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
                        let at = At::Inside(k);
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
            targets.extend(self.dock_box().1);
        }
        for (t, r) in targets {
            if t == Bar::Change
                && let Some(m) = parts.menu
            {
                holder(tree, At::Menu, m, Role::Menu, web!("activities.more"));
            }
            if t == Bar::Volume
                && let Some(box_) = parts.settings
            {
                holder(
                    tree,
                    At::Settings,
                    box_,
                    Role::Group,
                    web!("activities.settings"),
                )
                .set_description(web!("activities.settingsDetail"));
            }
            let Some((role, label)) = bar_label(s, t, title, self.social.open) else {
                continue;
            };
            let node = stop(tree, At::Bar(t), r, role, &label, focus == Some(t));
            match t {
                Bar::More => node.set_expanded(s.menu),
                Bar::Settings => node.set_expanded(s.settings),
                Bar::Rail => {
                    node.set_expanded(self.shell.drawer || self.social.open && self.dm_rail_shown())
                }
                Bar::Sound | Bar::Mute => node.set_toggled(Toggled::from(s.muted)),
                Bar::Mic | Bar::Headphones => {
                    let off = |v: &Controller| if t == Bar::Mic { v.muted } else { v.deaf };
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
                lines.say(tree, note, &self.handover());
            }
        }
    }

    fn accessible_consent(&self, tree: &mut Snapshot) {
        let session = self.activity.session.as_ref();
        let consent = session.and_then(|s| s.consent.as_ref());
        let (Some(card), Some(consent)) = (self.consent_card(), consent) else {
            return;
        };
        let title = card.title.join(" ");
        let about = format!("{} {}", card.detail.join(" "), card.words.line);
        let question = holder(tree, At::Question, card.rect, Role::AlertDialog, &title);
        question.set_description(about);
        question.set_modal();
        for (c, r, label) in card.answers() {
            let focused = consent.answer.focus == c;
            stop(tree, At::Consent(c), r, Role::Button, label, focused);
        }
    }

    fn accessible_confirm(&self, tree: &mut Snapshot, s: &Session) {
        let (r, title, detail, cancel, confirm) = self.confirm_box();
        let question = holder(tree, At::Question, r, Role::AlertDialog, &title.join(" "));
        question.set_description(detail.join(" "));
        question.set_modal();
        let end = if s.ending {
            web!("activities.ending")
        } else {
            web!("activities.end")
        };
        for (t, r, label) in [
            (Bar::Cancel, cancel, web!("common.cancel")),
            (Bar::Confirm, confirm, end),
        ] {
            stop(tree, At::Bar(t), r, Role::Button, label, s.focus == Some(t));
        }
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
        Bar::Body | Bar::Size | Bar::Cancel | Bar::Confirm => None,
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
