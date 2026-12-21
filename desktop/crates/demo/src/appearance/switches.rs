//! The switch panes: privacy, notifications, sounds and advanced, and the
//! voice panes drawn from the call's own settings. Each row is a setting with
//! a sentence saying what it changes, like the web's `frm-row`.
use super::pane::{Decor, Item, Layout, Pane, Target, launch_height};
use super::*;
use std::borrow::Cow;
use stellarr_client::chat_ops::admin::{Panel, Request};
use stellarr_client::chat_ops::{Op, ResultView};
use stellarr_client::voice::DeviceKind;
use stellarr_client::voice::board::{Request as Board, View as BoardView};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, centred};

/// Starting with the system is offered where the client can set it.
const STARTUP: bool = cfg!(any(windows, target_os = "linux"));
/// The app's version and its log's file, which only the app knows.
static ABOUT: std::sync::OnceLock<(&'static str, Option<String>)> = std::sync::OnceLock::new();

/// Gives the Advanced pane the app's version and where its log is. The
/// first call holds for the rest of the run.
pub fn describe_app(version: &'static str, log: Option<String>) {
    let _ = ABOUT.set((version, log));
}
const TRACK: (u32, u32) = (44, 26);
/// Below this column width a shortcut sits under its sentence.
pub(super) const STACK: u32 = 480;
const DEVICES: [DeviceKind; 3] = [
    DeviceKind::Microphone,
    DeviceKind::Speaker,
    DeviceKind::Camera,
];

/// A change the sheet asked for. One runs at a time, with the profile's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ask {
    Preference(&'static str, bool),
    /// A switch in the notifications table: one setting, or two together.
    Cell(u8, (&'static str, bool), Option<(&'static str, bool)>),
    Startup(Option<bool>),
    Volume(u8),
}
#[derive(Default)]
pub(super) struct Switches {
    pub asked: Option<Ask>,
    /// The row whose last change did not take, and why.
    pub failed: Option<(Target, &'static str)>,
    /// Whether this device starts the app, once asked.
    pub startup: Option<bool>,
    /// GIPHY's new value while it is saved; the GIF settings hide it then.
    pub giphy: Option<bool>,
    /// People unblocked here, left out until the list arrives without them.
    pub unblocked: Vec<String>,
}
impl Switches {
    pub fn open(&mut self) {
        *self = Self {
            asked: self.asked,
            ..Self::default()
        }
    }
}
/// The answers the sheet waits for; a switch may also wait for the system's
/// startup entry or the soundboard volume.
pub(super) fn sheet_answer(result: &ResultView, switching: bool) -> bool {
    match result {
        ResultView::Admin(Panel::Account(_) | Panel::UpdatedProfile(_)) | ResultView::Error(_) => {
            true
        }
        ResultView::Admin(Panel::Startup(_)) => switching,
        ResultView::Board(b) => switching && matches!(**b, BoardView::Volume(_)),
        _ => false,
    }
}
fn preference(
    key: &'static str,
    title: &'static str,
    detail: &'static str,
) -> (Target, &'static str, &'static str) {
    (Target::Switch(key), title, detail)
}
impl Pane {
    /// A setting whose name and sentence sit beside a switch at the row's end.
    pub(super) fn switch(
        &mut self,
        target: Target,
        title: &'static str,
        detail: &'static str,
        failed: Option<&'static str>,
    ) {
        let row = self.described(title, detail.into(), failed, TRACK.0 + 16);
        self.item(switch_hit(row), target, title);
    }
    /// A row of the web's form: a name, a sentence under it and `room` pixels
    /// at the end for its control. Returns the row. The name is the pane's
    /// `.frm-lab`, 14 px at 500.
    pub(super) fn described(
        &mut self,
        title: &'static str,
        detail: Cow<'static, str>,
        failed: Option<&'static str>,
        room: u32,
    ) -> Rect {
        self.described_face(Face::new(14, 500), title, detail, failed, room)
    }
    /// `described` with the name in another face, where the web names the
    /// row with its own element.
    pub(super) fn described_face(
        &mut self,
        face: Face,
        title: &'static str,
        detail: Cow<'static, str>,
        failed: Option<&'static str>,
        room: u32,
    ) -> Rect {
        let text = self.width.saturating_sub(40 + room);
        let lines = if detail.is_empty() {
            0
        } else {
            wrap(&detail, 13, text).count().max(1) as u32
        };
        let errors = failed.map_or(0, |e| wrap(e, 13, text).count() as u32);
        // A long name wraps like the web's label instead of being cut.
        let extra = (face.wrap(title, text).count().max(1) as u32 - 1) * 20;
        let height = extra
            + if lines + errors == 0 {
                56
            } else {
                54 + (lines + errors) * 19
            };
        let (x, y) = (self.x + 20, self.y);
        let top = y + if lines + errors == 0 { 18 } else { 16 };
        let head = Rect::new(x, top, text, extra + 20);
        self.decor
            .push(Decor::Wrap(head, title.into(), face, 20, INK));
        let below = Rect::new(x, y + 40 + extra as i32, text, lines * 19);
        self.decor
            .push(Decor::Wrap(below, detail, Face::regular(13), 19, DIM));
        if let Some(e) = failed {
            let r = Rect::new(x, below.y + below.height as i32, text, errors * 19);
            self.decor
                .push(Decor::Wrap(r, e.into(), Face::regular(13), 19, RED));
        }
        self.y += height as i32;
        Rect::new(self.x, y, self.width, height)
    }
    /// Rows that each open a native dialog, in a group of their own. `call`
    /// says whether the voice dialogs can open now.
    pub fn links(&mut self, links: &[Link], call: bool) {
        if links.is_empty() {
            return;
        }
        self.open();
        for (i, &link) in links.iter().enumerate() {
            if i > 0 {
                self.rule();
            }
            let height = launch_height(link.label(), link.detail_in(call), self.width);
            self.row(Target::Launch(link), link.label(), height);
        }
        self.close();
    }
}
/// Where a row's switch answers: the track and 9 px above and below it, as
/// the web's switch takes presses. The name and sentence beside it do not.
pub(super) fn switch_hit(row: Rect) -> Rect {
    Rect::new(
        row.x + row.width as i32 - 20 - TRACK.0 as i32,
        row.y + (row.height as i32 - TRACK.1 as i32) / 2 - 9,
        TRACK.0,
        TRACK.1 + 18,
    )
}
/// The stepper's two buttons at a row's end: quieter, then louder.
fn steps(row: Rect) -> [Rect; 2] {
    // A narrow column puts the stepper under its sentence.
    let (y, end) = if row.width < STACK {
        (row.y + row.height as i32 - 46, row.x + 140)
    } else {
        (
            row.y + (row.height as i32 - 32) / 2,
            row.x + row.width as i32 - 20,
        )
    };
    [
        Rect::new(end - 120, y, 32, 32),
        Rect::new(end - 32, y, 32, 32),
    ]
}
impl ChatScene {
    pub(super) fn failed(&self, target: Target) -> Option<&'static str> {
        self.appearance
            .switches
            .failed
            .filter(|f| f.0 == target)
            .map(|f| f.1)
    }
    fn switch_rows(&self, p: &mut Pane, rows: &[(Target, &'static str, &'static str)]) {
        p.open();
        for (i, &(target, title, detail)) in rows.iter().enumerate() {
            if i > 0 {
                p.rule();
            }
            p.switch(target, title, detail, self.failed(target));
        }
        p.close();
    }
    /// What a switch shows: the value asked for while it is saved.
    pub(super) fn switch_value(&self, target: Target) -> Option<bool> {
        let sw = &self.appearance.switches;
        match target {
            Target::Switch(key) => match sw.asked {
                Some(Ask::Preference(k, on)) if k == key => Some(on),
                // The call has the latest.
                _ if key == "joinLeaveSound" && self.voice.is_some() => {
                    self.voice.as_ref().map(|v| v.board_arrivals())
                }
                _ => self.preference(key),
            },
            Target::Giphy => self.gifs.privacy().or(sw.giphy),
            Target::Startup => match sw.asked {
                Some(Ask::Startup(Some(on))) => Some(on),
                _ => sw.startup,
            },
            _ => None,
        }
    }
    /// People this account blocked, as the privacy pane lists them.
    pub(super) fn blocked(&self) -> impl Iterator<Item = &stellarr_client::social::User> {
        let gone = &self.appearance.switches.unblocked;
        self.social
            .list
            .blocked
            .iter()
            .filter(|u| !gone.contains(&u.id))
    }
    pub(super) fn privacy_pane(&self, p: &mut Pane) {
        if self.account_missing(p) {
            return;
        }
        p.heading(web!("preference.contactVisibility"));
        // The details say what turning a switch off takes away.
        self.switch_rows(
            p,
            &[
                preference(
                    "allowDirectMessages",
                    web!("preference.directMessages"),
                    web!("preference.directMessagesDetail"),
                ),
                preference(
                    "allowFriendRequests",
                    web!("preference.friendRequests"),
                    web!("preference.friendRequestsDetail"),
                ),
                preference(
                    "showPresence",
                    web!("preference.showPresence"),
                    web!("preference.showPresenceDetail"),
                ),
            ],
        );
        if self.switch_value(Target::Giphy).is_some() {
            p.heading(web!("preference.gifs"));
            self.switch_rows(
                p,
                &[(
                    Target::Giphy,
                    web!("preference.giphy"),
                    tr!(
                        "Gdy włączone, ta aplikacja łączy się z GIPHY, kiedy szukasz GIF-a albo go widzisz, a GIPHY dostaje Twój adres IP, wpisywane hasła i to, które GIF-y oglądasz i wysyłasz. Gdy wyłączone, GIF w wiadomości jest linkiem.",
                        "When on, this app contacts GIPHY when you search for or see a GIF, and GIPHY receives your IP address, what you search for and which GIFs you see and send. When off, a GIF in a message is a link.",
                        "Wenn eingeschaltet, kontaktiert diese App GIPHY, wenn du nach einem GIF suchst oder eines siehst, und GIPHY erhält deine IP-Adresse, deine Suchbegriffe und welche GIFs du siehst und sendest. Wenn ausgeschaltet, ist ein GIF in einer Nachricht ein Link."
                    ),
                )],
            );
        }
        p.heading(web!("preference.blocked"));
        p.open();
        let people: Vec<_> = self.blocked().collect();
        if people.is_empty() {
            let text = web!("preference.blockedEmpty");
            let width = p.width.saturating_sub(40);
            let lines = wrap(text, 13, width).count().max(1) as u32;
            let r = Rect::new(p.x + 20, p.y + 16, width, lines * 19);
            p.decor
                .push(Decor::Wrap(r, text.into(), Face::regular(13), 19, DIM));
            p.y += 32 + r.height as i32;
        }
        for (i, u) in people.iter().enumerate() {
            if i > 0 {
                p.rule();
            }
            let label = web!("common.unblock");
            // A settings `Button`: 13 px at 550.
            let w = Face::new(13, 550).width(label) + 28;
            let end = p.end() - 20;
            let name = if u.display_name.is_empty() {
                &u.username
            } else {
                &u.display_name
            };
            let text = end - w as i32 - 12;
            p.decor.push(Decor::Text(
                p.x + 64,
                p.y + 13,
                text,
                name.clone().into(),
                Face::new(14, 600),
                INK,
            ));
            p.decor.push(Decor::Text(
                p.x + 64,
                p.y + 33,
                text,
                format!("@{}", u.username).into(),
                Face::regular(13),
                DIM,
            ));
            p.item(
                Rect::new(end - w as i32, p.y + 14, w, 32),
                Target::Unblock(i as u16),
                label,
            );
            p.y += 60;
        }
        p.close();
    }
    pub(super) fn sounds_pane(&self, p: &mut Pane) {
        if self.account_missing(p) {
            return;
        }
        p.heading(web!("sounds.inCall"));
        p.open();
        let target = Target::Switch("joinLeaveSound");
        p.switch(
            target,
            web!("preference.joinLeaveSound"),
            web!("preference.joinLeaveSoundDetail"),
            self.failed(target),
        );
        p.rule();
        let detail = if self.voice.is_some() {
            web!("sounds.soundboardVolumeDetail")
        } else {
            tr!(
                "Dostępne po dołączeniu do kanału głosowego.",
                "Available after joining a voice channel.",
                "Verfügbar nach dem Beitritt zu einem Sprachkanal."
            )
        };
        let failed = self.failed(Target::Volume(true));
        let stacked = p.width < STACK;
        let mut row = p.described(
            web!("voice.soundboardVolume"),
            detail.into(),
            failed,
            if self.voice.is_some() && !stacked {
                136
            } else {
                0
            },
        );
        if self.voice.is_some() && stacked {
            row.height += 44;
            p.y += 44;
        }
        if self.voice.is_some() {
            let [down, up] = steps(row);
            let label = web!("voice.soundboardVolume");
            p.item(down, Target::Volume(false), label);
            p.item(up, Target::Volume(true), label);
        }
        p.close();
        p.links(&[Link::Sounds], self.voice.is_some());
    }
    pub(super) fn advanced_pane(&self, p: &mut Pane) {
        if STARTUP {
            p.heading(web!("preference.system"));
            self.switch_rows(
                p,
                &[(
                    Target::Startup,
                    web!("preference.startup"),
                    web!("preference.startupDetail"),
                )],
            );
        }
        // Before the account's settings, which a failed sign-in leaves out:
        // that is when the log is wanted most.
        if let Some((version, log)) = ABOUT.get() {
            p.heading(tr!("O aplikacji", "About the app", "Über die App"));
            // The web's wording for a desktop release's version.
            p.note(tr_fmt!("Wersja {}", "Version {}", "Version {}", version));
            if let Some(log) = log {
                p.note(tr_fmt!("Dziennik: {}", "Log: {}", "Protokoll: {}", log));
            }
            p.y += 30;
        }
        if self.account_missing(p) {
            return;
        }
        p.heading(web!("preference.advanced"));
        self.switch_rows(
            p,
            &[preference(
                "developerMode",
                web!("preference.developerMode"),
                web!("preference.developerModeDetail"),
            )],
        );
    }
    pub(super) fn voice_pane(&self, p: &mut Pane) {
        let Some(v) = &self.voice else {
            p.note(tr!(
                "Urządzenia i jakość obrazu ustawisz po dołączeniu do kanału głosowego.",
                "Devices and video quality can be set after joining a voice channel.",
                "Geräte und Bildqualität lassen sich nach dem Beitritt zu einem Sprachkanal einstellen."
            ));
            p.y += 20;
            p.links(&[Link::Media], self.voice.is_some());
            return;
        };
        p.heading(web!("voice.device"));
        p.open();
        let rows = [
            web!("voice.microphone"),
            web!("voice.speakers"),
            web!("voice.camera"),
            tr!("Jakość obrazu", "Video quality", "Bildqualität"),
        ];
        for (i, title) in rows.into_iter().enumerate() {
            if i > 0 {
                p.rule();
            }
            let value = if i < 3 {
                v.device(DEVICES[i])
            } else {
                v.quality()
            };
            let room = (width(value, 14) + 40).min(p.width / 2);
            let row = p.described(title, "".into(), None, room);
            p.item(row, Target::Device(i as u8), title);
        }
        p.close();
        p.y -= 20;
        p.note(web!("voice.deviceImmediateDetail"));
        p.y += 20;
        p.links(&[Link::Media], self.voice.is_some());
    }
    pub(super) fn shortcuts_pane(&self, p: &mut Pane) {
        p.heading(web!("keybinds.voiceControls"));
        p.open();
        let rows = [
            (
                web!("keybinds.toggleMute"),
                web!("keybinds.toggleMuteDetail"),
            ),
            (
                web!("keybinds.toggleDeafen"),
                web!("keybinds.toggleDeafenDetail"),
            ),
            (
                web!("keybinds.toggleCamera"),
                web!("keybinds.toggleCameraDetail"),
            ),
            (
                web!("keybinds.disconnect"),
                web!("keybinds.disconnectDetail"),
            ),
            (
                web!("keybinds.pushToTalk"),
                web!("keybinds.pushToTalkDetail"),
            ),
        ];
        for (i, (title, detail)) in rows.into_iter().enumerate() {
            if i > 0 {
                p.rule();
            }
            // A narrow column puts the shortcut under its sentence.
            let stacked = p.width < STACK;
            let room = if stacked { 0 } else { 150 };
            let mut row = p.described_face(Face::new(14, 550), title, detail.into(), None, room);
            if stacked {
                row.height += 36;
                p.y += 36;
            }
            p.item(row, Target::Shortcut(i as u8), title);
        }
        p.close();
        p.y -= 20;
        p.note(if self.voice.is_some() {
            tr!(
                "Kliknij skrót, żeby go zmienić. Zmiany zapisują się na Twoim koncie.",
                "Press a shortcut to change it. Changes are saved to your account.",
                "Klicke auf ein Tastenkürzel, um es zu ändern. Änderungen werden im Konto gespeichert."
            )
        } else {
            tr!(
                "Skróty wczytują się z konta po dołączeniu do kanału głosowego.",
                "Shortcuts load from your account after joining a voice channel.",
                "Tastenkürzel werden nach dem Beitritt zu einem Sprachkanal aus dem Konto geladen."
            )
        });
        p.y += 30;
        for (heading, rows) in [
            (
                web!("keybinds.everywhere"),
                &[("Esc", web!("keybinds.closeSurface"))][..],
            ),
            (
                web!("keybinds.typing"),
                &[
                    ("Enter", web!("keybinds.sendMessage")),
                    ("Shift + Enter", web!("keybinds.newLine")),
                ][..],
            ),
        ] {
            p.heading(heading);
            p.open();
            for (i, &(keys, what)) in rows.iter().enumerate() {
                if i > 0 {
                    p.rule();
                }
                let end = p.end() - 20;
                let w = width(keys, 12) + 20;
                p.decor.push(Decor::Text(
                    p.x + 20,
                    p.y + centred(13, 54),
                    end - w as i32 - 12,
                    what.into(),
                    Face::regular(13),
                    BODY,
                ));
                p.decor.push(Decor::Text(
                    end - w as i32 + 10,
                    p.y + centred(12, 54),
                    end,
                    keys.into(),
                    Face::regular(12),
                    INK,
                ));
                p.y += 54;
            }
            p.close();
        }
    }
    /// Starts what a pane needs when it is opened.
    pub(super) fn entered_page(&mut self) {
        if self.appearance.page != Page::Encryption {
            self.encryption_left();
        }
        match self.appearance.page {
            Page::Advanced => self.settings_follow_up(),
            // The system's notifications may have changed since the last visit.
            Page::Notifications => {
                self.appearance.popups.ask = Some(super::notifications::PopupAsk::Check)
            }
            Page::Encryption => self.encryption_entered(),
            Page::Voice => {
                if let Some(v) = &mut self.voice
                    && v.source().is_none()
                {
                    if v.connected {
                        v.discover()
                    } else {
                        v.scan_local()
                    }
                }
            }
            _ => {}
        }
    }
    /// Asks the system about starting with it once nothing else is waiting.
    pub(super) fn settings_follow_up(&mut self) {
        let sw = &self.appearance.switches;
        if STARTUP
            && self.appearance.open
            && self.appearance.page == Page::Advanced
            && sw.startup.is_none()
            && sw.failed.is_none()
            && self.action.is_none()
        {
            self.ask(Ask::Startup(None), Op::Admin(Request::Startup(None)))
        }
    }
    pub(super) fn ask(&mut self, ask: Ask, op: Op) {
        let p = &mut self.appearance.profile;
        if self.live.is_none() || p.waiting.is_some() {
            return;
        }
        p.waiting = Some(self.active);
        self.appearance.switches.asked = Some(ask);
        self.appearance.switches.failed = None;
        self.action = Some(Action::Chat(self.active, op));
    }
    pub(super) fn switch_action(&mut self, target: Target) {
        match target {
            Target::Switch(key) => {
                if let Some(on) = self.switch_value(target) {
                    self.ask(
                        Ask::Preference(key, !on),
                        Op::Admin(Request::Preference(key, !on)),
                    )
                }
            }
            Target::Startup => {
                let next = self.appearance.switches.startup.map(|on| !on);
                self.ask(Ask::Startup(next), Op::Admin(Request::Startup(next)))
            }
            Target::Giphy => {
                if let Some(on) = self.gifs.privacy() {
                    self.appearance.switches.giphy = Some(!on);
                    self.set_giphy(!on)
                }
            }
            Target::Unblock(i) => {
                let id = self.blocked().nth(i as usize).map(|u| u.id.clone());
                if let Some(id) = id {
                    self.appearance.switches.unblocked.push(id.clone());
                    self.action = Some(Action::Social(stellarr_client::social::Op::Unblock(id)))
                }
            }
            Target::Volume(up) => {
                let Some(v) = &self.voice else { return };
                let now = match self.appearance.switches.asked {
                    Some(Ask::Volume(level)) => level,
                    _ => v.board_volume(),
                };
                let level = if up {
                    (now / 5 * 5 + 5).min(100)
                } else {
                    now.div_ceil(5).saturating_sub(1) * 5
                };
                if level != now {
                    self.ask(
                        Ask::Volume(level),
                        Op::Board(Box::new(Board::Volume(level))),
                    )
                }
            }
            Target::Device(i) => {
                let Some(v) = &mut self.voice else { return };
                // Changing a device under live video would cut it, as the
                // voice panel also refuses; the preset follows at once.
                let device = DEVICES.get(i as usize);
                if device.is_some() && v.source().is_some() {
                    self.appearance.error = Some(tr!(
                        "Najpierw zatrzymaj obraz.",
                        "Stop video first.",
                        "Zuerst Video stoppen."
                    ));
                    return;
                }
                match device {
                    Some(&kind) => v.cycle_device(kind),
                    None => v.cycle_quality(),
                }
                // Only the device and preset keep at once; other unsaved tuning waits.
                v.save_choices()
            }
            Target::Shortcut(_) => self.open_link(Link::Keys),
            _ => {}
        }
    }
    /// Takes the answer to a switch: the account with the new value, the
    /// startup entry or the volume, or why it did not change.
    pub(super) fn switch_answer(&mut self, ask: Ask, result: ResultView) {
        match result {
            ResultView::Error(e) => {
                let failed = match ask {
                    Ask::Preference(key, _) => (Target::Switch(key), language::worker_message(e)),
                    Ask::Cell(i, ..) => (Target::Cell(i), language::worker_message(e)),
                    Ask::Startup(_) => (Target::Startup, web!("preference.startupFailed")),
                    Ask::Volume(_) => (Target::Volume(true), language::worker_message(e)),
                };
                self.appearance.switches.failed = Some(failed);
            }
            ResultView::Admin(Panel::Account(a)) => {
                // The call reads this once when it starts, so it hears the change too.
                if let Ask::Preference("joinLeaveSound", _) = ask
                    && let Some(&on) = a.preferences.get("joinLeaveSound")
                    && let Some(v) = &mut self.voice
                {
                    v.board_settings(v.board_volume(), on)
                }
                // Menus offer "Kopiuj identyfikator" from the next one opened.
                if let Ask::Preference("developerMode", _) = ask {
                    self.set_developer_mode(a.preferences.get("developerMode") == Some(&true))
                }
                self.take_account(a)
            }
            ResultView::Admin(Panel::UpdatedProfile(a)) => self.take_account(a),
            ResultView::Admin(Panel::Startup(on)) => self.appearance.switches.startup = Some(on),
            ResultView::Board(b) => {
                if let BoardView::Volume(level) = *b
                    && let Some(v) = &mut self.voice
                {
                    v.board_settings(level, v.board_arrivals())
                }
            }
            _ => {}
        }
    }
    fn paint_track(&self, s: &mut Surface, r: Rect, on: Option<bool>, focus: bool, hot: bool) {
        let t = Rect::new(r.x, r.y + 9, TRACK.0, TRACK.1);
        let known = on.is_some();
        let on = on.unwrap_or(false);
        let (fill, border, knob) = if on {
            (BRAND, BRAND, ON_BRAND)
        } else {
            (
                OVER,
                if hot { DIM } else { LINE },
                if known { DIM } else { LINE },
            )
        };
        s.rounded(t, TRACK.1 / 2, fill);
        s.border(t, TRACK.1 / 2, 1, border);
        let x = if on { t.x + 20 } else { t.x + 3 };
        s.rounded(Rect::new(x, t.y + 3, 20, 20), 10, knob);
        if focus {
            s.border(
                Rect::new(t.x - 3, t.y - 3, t.width + 6, t.height + 6),
                (TRACK.1 + 6) / 2,
                2,
                LILAC,
            );
        }
    }
    pub(super) fn paint_switch_item(
        &self,
        s: &mut Surface,
        l: &Layout,
        item: &Item,
        hot: bool,
    ) -> bool {
        let a = &self.appearance;
        let r = item.rect;
        let focus = a.focus == Some(item.target);
        let tint = |s: &mut Surface| {
            if hot {
                s.rounded(
                    Rect::new(r.x + 1, r.y + 1, r.width - 2, r.height - 2),
                    11,
                    self.tint(13),
                )
            }
        };
        match item.target {
            Target::Switch(_) | Target::Giphy | Target::Startup => {
                self.paint_track(s, r, self.switch_value(item.target), focus, hot)
            }
            Target::Unblock(_) => {
                s.rounded(r, 8, if hot { OVER } else { FIELD });
                s.border(
                    r,
                    8,
                    if focus { 2 } else { 1 },
                    if focus { INK } else { LINE },
                );
                let face = Face::new(13, 550);
                let w = face.width(item.label);
                face.draw(
                    s,
                    r.x + (r.width.saturating_sub(w) / 2) as i32,
                    r.y + centred(13, r.height),
                    item.label,
                    INK,
                );
                if let Some(u) = self.blocked().nth(match item.target {
                    Target::Unblock(i) => i as usize,
                    _ => 0,
                }) {
                    let x = l.body.x + 20;
                    view::avatar(self, s, x, r.y - 2, 36, &u.id, None);
                }
            }
            Target::Volume(up) => {
                let Some(v) = &self.voice else { return true };
                s.rounded(r, 8, if hot { OVER } else { FIELD });
                s.border(
                    r,
                    8,
                    if focus { 2 } else { 1 },
                    if focus { INK } else { LINE },
                );
                if up {
                    icon(s, "plus", r.x + 7, r.y + 7, 18, INK);
                    let level = match a.switches.asked {
                        Some(Ask::Volume(level)) => level,
                        _ => v.board_volume(),
                    };
                    let text = format!("{level}%");
                    let gap = Rect::new(r.x - 56, r.y, 56, r.height);
                    // `.vad-value`: 13 px, tabular.
                    let face = Face::regular(13).tabular();
                    let w = face.width(&text);
                    face.draw(
                        s,
                        gap.x + (gap.width.saturating_sub(w) / 2) as i32,
                        r.y + centred(13, r.height),
                        &text,
                        INK,
                    );
                } else {
                    s.fill(Rect::new(r.x + 10, r.y + 15, 12, 2), INK);
                }
            }
            Target::Device(i) => {
                let Some(v) = &self.voice else { return true };
                tint(s);
                let value = if i < 3 {
                    v.device(DEVICES[i as usize])
                } else {
                    v.quality()
                };
                let end = r.x + r.width as i32 - 44;
                let w = width(value, 14).min(r.width / 2);
                view::label(
                    s,
                    end - w as i32,
                    r.y + centred(14, r.height),
                    end,
                    value,
                    14,
                    BODY,
                );
                icon(
                    s,
                    "caretR",
                    end + 6,
                    r.y + (r.height as i32 - 18) / 2,
                    18,
                    DIM,
                );
                if focus {
                    s.border(r, 12, 2, INK);
                }
            }
            Target::Shortcut(i) => {
                tint(s);
                let text = match &self.voice {
                    Some(v) => v.keys.label(i as usize),
                    None => "—".into(),
                };
                let w = width(&text, 12) + 20;
                let chip = if r.width < STACK {
                    Rect::new(r.x + 20, r.y + r.height as i32 - 46, w, 28)
                } else {
                    Rect::new(
                        r.x + r.width as i32 - 20 - w as i32,
                        r.y + (r.height as i32 - 28) / 2,
                        w,
                        28,
                    )
                };
                s.rounded(chip, 6, FIELD);
                s.border(chip, 6, 1, if focus { INK } else { LINE });
                draw(s, chip.x + 10, chip.y + centred(12, 28), &text, 12, INK);
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::chat_ops::admin::Account;
    use stellarr_client::social::{Op as SocialOp, User};
    fn sheet(page: Page, on: &[&str]) -> ChatScene {
        let mut c = ChatScene::connected(
            1280,
            800,
            "Klub".into(),
            "Ada".into(),
            vec!["ogólny".into()],
        );
        c.open_settings(Some(page));
        assert_eq!(
            c.take_action(),
            Some(Action::Chat(0, Op::Admin(Request::Account)))
        );
        let me = Account::fixture("me", "Ada", "ada", "", "").with_preferences(on);
        c.chat_result(0, ResultView::Admin(Panel::Account(me)));
        c
    }
    fn count(c: &ChatScene, f: impl Fn(Target) -> bool) -> usize {
        c.settings_layout()
            .items
            .iter()
            .filter(|i| f(i.target))
            .count()
    }
    #[test]
    fn a_switch_changes_one_preference_and_shows_it_until_answered() {
        let mut c = sheet(Page::Privacy, &["allowDirectMessages"]);
        let dm = Target::Switch("allowDirectMessages");
        let presence = Target::Switch("showPresence");
        assert_eq!(count(&c, |t| matches!(t, Target::Switch(_))), 3);
        assert_eq!(c.switch_value(dm), Some(true));
        c.activate_setting(dm);
        assert_eq!(
            c.take_action(),
            Some(Action::Chat(
                0,
                Op::Admin(Request::Preference("allowDirectMessages", false))
            ))
        );
        assert_eq!(c.switch_value(dm), Some(false));
        // One change at a time, as the sheet waits for one answer.
        c.activate_setting(presence);
        assert_eq!(c.take_action(), None);
        let me = Account::fixture("me", "Ada", "ada", "", "").with_preferences(&[]);
        c.chat_result(0, ResultView::Admin(Panel::Account(me)));
        assert_eq!(c.switch_value(dm), Some(false));
        c.activate_setting(presence);
        assert_eq!(
            c.take_action(),
            Some(Action::Chat(
                0,
                Op::Admin(Request::Preference("showPresence", true))
            ))
        );
        // A refused change goes back and says why under its own row.
        c.chat_result(0, ResultView::Error("Brak połączenia"));
        assert_eq!(c.switch_value(presence), Some(false));
        assert_eq!(c.appearance.switches.failed.map(|f| f.0), Some(presence));
        assert!(!c.tools.is_open());
    }
    #[test]
    fn notifications_and_sounds_draw_the_account_switches() {
        let c = sheet(Page::Notifications, &["messageSound"]);
        assert_eq!(count(&c, |t| matches!(t, Target::Switch(_))), 2);
        assert_eq!(count(&c, |t| t == Target::Launch(Link::Notices)), 1);
        assert_eq!(c.preference("messageSound"), Some(true));
        assert_eq!(c.preference("mentionsOnly"), Some(false));
        let c = sheet(Page::Sounds, &[]);
        assert_eq!(count(&c, |t| t == Target::Switch("joinLeaveSound")), 1);
        // The volume belongs to the call, so it has no buttons outside one.
        assert_eq!(count(&c, |t| matches!(t, Target::Volume(_))), 0);
    }
    #[test]
    fn sound_settings_reach_the_running_call() {
        let mut c = sheet(Page::Sounds, &[]);
        let mut voice = stellarr_client::voice::fixture();
        voice.board_settings(50, false);
        c.voice = Some(voice);
        assert_eq!(count(&c, |t| matches!(t, Target::Volume(_))), 2);
        c.activate_setting(Target::Volume(false));
        assert_eq!(
            c.take_action(),
            Some(Action::Chat(0, Op::Board(Box::new(Board::Volume(45)))))
        );
        c.chat_result(0, ResultView::Board(Box::new(BoardView::Volume(45))));
        assert_eq!(c.voice.as_ref().unwrap().board_volume(), 45);
        c.activate_setting(Target::Switch("joinLeaveSound"));
        assert_eq!(
            c.take_action(),
            Some(Action::Chat(
                0,
                Op::Admin(Request::Preference("joinLeaveSound", true))
            ))
        );
        let me = Account::fixture("me", "Ada", "ada", "", "").with_preferences(&["joinLeaveSound"]);
        c.chat_result(0, ResultView::Admin(Panel::Account(me)));
        let v = c.voice.as_ref().unwrap();
        assert!(v.board_arrivals());
        assert_eq!(v.board_volume(), 45);
        // The soundboard dialog turns it off in the call; the row follows.
        c.voice.as_mut().unwrap().board_settings(45, false);
        assert_eq!(
            c.switch_value(Target::Switch("joinLeaveSound")),
            Some(false)
        );
    }
    #[test]
    fn voice_rows_cycle_the_call_devices() {
        let mut c = sheet(Page::Voice, &[]);
        assert_eq!(count(&c, |t| matches!(t, Target::Device(_))), 0);
        assert_eq!(count(&c, |t| t == Target::Launch(Link::Media)), 1);
        c.voice = Some(stellarr_client::voice::fixture());
        assert_eq!(count(&c, |t| matches!(t, Target::Device(_))), 4);
        let before = c.voice.as_ref().unwrap().quality();
        c.activate_setting(Target::Device(3));
        assert_ne!(c.voice.as_ref().unwrap().quality(), before);
        assert_eq!(c.appearance.error, None);
    }
    #[test]
    fn live_video_takes_a_new_preset_but_keeps_its_devices() {
        let mut c = sheet(Page::Voice, &[]);
        let mut v = stellarr_client::voice::fixture();
        v.connected = true;
        v.preview_camera();
        assert!(v.source().is_some());
        c.voice = Some(v);
        let before = c.voice.as_ref().unwrap().quality();
        c.activate_setting(Target::Device(3));
        assert_ne!(c.voice.as_ref().unwrap().quality(), before);
        assert_eq!(c.appearance.error, None);
        c.activate_setting(Target::Device(2));
        assert!(c.appearance.error.is_some());
    }
    #[test]
    fn appearance_carries_the_reduced_motion_switch() {
        let mut c = sheet(Page::Appearance, &["reducedMotion"]);
        let target = Target::Switch("reducedMotion");
        assert_eq!(count(&c, |t| t == target), 1);
        assert_eq!(c.switch_value(target), Some(true));
        c.activate_setting(target);
        assert_eq!(
            c.take_action(),
            Some(Action::Chat(
                0,
                Op::Admin(Request::Preference("reducedMotion", false))
            ))
        );
    }
    #[test]
    fn slot_controls_stay_with_their_panes() {
        let mut c = sheet(Page::Security, &[]);
        c.activate_setting(Target::Slot(Page::Security, 0));
        c.activate_setting(Target::Slot(Page::Encryption, 0));
        assert_eq!(c.take_action(), None);
        assert!(!c.tools.is_open());
        assert_eq!(c.appearance.page, Page::Security);
    }
    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn advanced_asks_the_system_once_the_account_is_here() {
        let mut c = sheet(Page::Advanced, &[]);
        assert_eq!(c.take_action(), None);
        c.event(Event::Move(5, 5), 0);
        assert_eq!(
            c.take_action(),
            Some(Action::Chat(0, Op::Admin(Request::Startup(None))))
        );
        c.chat_result(0, ResultView::Admin(Panel::Startup(true)));
        assert_eq!(c.switch_value(Target::Startup), Some(true));
        c.event(Event::Move(6, 6), 1);
        assert_eq!(c.take_action(), None);
        c.activate_setting(Target::Startup);
        assert_eq!(
            c.take_action(),
            Some(Action::Chat(0, Op::Admin(Request::Startup(Some(false)))))
        );
        c.chat_result(0, ResultView::Error("Brak połączenia"));
        assert_eq!(c.switch_value(Target::Startup), Some(true));
        assert_eq!(
            c.appearance.switches.failed,
            Some((Target::Startup, web!("preference.startupFailed")))
        );
    }
    #[test]
    fn advanced_shows_the_version_and_the_log_even_without_the_account() {
        describe_app(
            "9.8.7",
            Some("/home/ada/.local/state/stellarr/stellarr.log".into()),
        );
        language::sign_in(language::Locale::En);
        let mut c = ChatScene::connected(
            1280,
            800,
            "Klub".into(),
            "Ada".into(),
            vec!["ogólny".into()],
        );
        c.open_settings(Some(Page::Advanced));
        let texts: Vec<String> = c
            .settings_layout()
            .decor
            .iter()
            .filter_map(|d| match d {
                Decor::Wrap(_, text, ..) => Some(text.to_string()),
                _ => None,
            })
            .collect();
        assert!(texts.contains(&"Version 9.8.7".to_owned()), "{texts:?}");
        assert!(texts.contains(&"Log: /home/ada/.local/state/stellarr/stellarr.log".to_owned()));
        language::sign_in(language::Locale::Pl);
    }
    #[test]
    fn developer_mode_switches_the_copy_id_entry() {
        let mut c = sheet(Page::Advanced, &[]);
        let target = Target::Switch("developerMode");
        assert_eq!(count(&c, |t| t == target), 1);
        assert!(!c.shell.developer);
        c.activate_setting(target);
        assert_eq!(
            c.take_action(),
            Some(Action::Chat(
                0,
                Op::Admin(Request::Preference("developerMode", true))
            ))
        );
        let me = Account::fixture("me", "Ada", "ada", "", "").with_preferences(&["developerMode"]);
        c.chat_result(0, ResultView::Admin(Panel::Account(me)));
        assert!(c.shell.developer);
        assert_eq!(c.switch_value(target), Some(true));
    }
    #[test]
    fn unblocking_sends_the_id_and_takes_the_person_off_the_list() {
        let mut c = sheet(Page::Privacy, &[]);
        for (id, name) in [("u1", "Ola"), ("u2", "Jan")] {
            c.social.list.blocked.push(User {
                id: id.into(),
                username: name.to_lowercase(),
                display_name: name.into(),
                ..Default::default()
            });
        }
        assert_eq!(count(&c, |t| matches!(t, Target::Unblock(_))), 2);
        c.activate_setting(Target::Unblock(1));
        assert_eq!(
            c.take_action(),
            Some(Action::Social(SocialOp::Unblock("u2".into())))
        );
        assert_eq!(count(&c, |t| matches!(t, Target::Unblock(_))), 1);
        assert_eq!(c.blocked().next().map(|u| u.id.as_str()), Some("u1"));
        // The answer carries the fresh lists even with the friends panel shut,
        // so the person stays off the list when the settings open again.
        let rest = c.social.list.blocked[..1].to_vec();
        c.social_result(stellarr_client::social::View::List(
            stellarr_client::social::State {
                blocked: rest,
                ..Default::default()
            },
        ));
        c.appearance.switches.open();
        assert_eq!(count(&c, |t| matches!(t, Target::Unblock(_))), 1);
    }
    #[test]
    fn shortcuts_open_the_binding_dialog_and_account_panes_have_no_launch_rows() {
        let mut c = sheet(Page::Shortcuts, &[]);
        assert_eq!(count(&c, |t| matches!(t, Target::Shortcut(_))), 5);
        // The bindings live in the call, so outside one a row says so.
        c.activate_setting(Target::Shortcut(0));
        assert!(c.appearance.error.is_some());
        assert!(!c.tools.is_open());
        c.voice = Some(stellarr_client::voice::fixture());
        c.activate_setting(Target::Shortcut(0));
        assert!(c.tools.is_open());
        // Security and sessions are drawn in the sheet, without launch rows.
        for page in [Page::Security, Page::Sessions] {
            let c = sheet(page, &[]);
            assert_eq!(count(&c, |t| matches!(t, Target::Launch(_))), 0);
        }
    }
    #[test]
    fn launch_rows_wrap_their_text_down_to_the_narrowest_window() {
        use stellarr_client::language::{Locale, activate};
        let before = activate(Locale::Pl);
        for locale in Locale::ALL {
            activate(locale);
            for page in [
                Page::Security,
                Page::Sessions,
                Page::Encryption,
                Page::Notifications,
                Page::Sounds,
                Page::Voice,
            ] {
                let mut c = sheet(page, &[]);
                c.resize(320, 660);
                let l = c.settings_layout();
                for i in &l.items {
                    let Target::Launch(link) = i.target else {
                        continue;
                    };
                    let column = super::super::pane::launch_text(i.rect.width);
                    let detail = link.detail_in(false);
                    // Every line fits beside the caret: no word is cut off.
                    for (text, size) in [(link.label(), 14), (detail, 13)] {
                        for row in wrap(text, size, column) {
                            assert!(width(row, size) <= column, "{row:?} in {locale:?}");
                        }
                    }
                    let lines = |text, size| wrap(text, size, column).count() as u32;
                    let text = 13 + lines(link.label(), 14) * 20 + 2 + lines(detail, 13) * 19;
                    assert!(text <= i.rect.height, "{} in {locale:?}", link.label());
                }
            }
        }
        activate(before);
    }
}
