//! The switch panes: privacy and advanced, and the voice shortcuts drawn from
//! the call's own. Each row is a setting with a sentence saying what it
//! changes, like the web's `frm-row`.
use super::pane::{Decor, Item, Pane, Target, launch_height};
use super::rows::{EMPTY, Rows};
use super::*;
use std::borrow::Cow;
use stellarr_client::chat_ops::admin::{Panel, Request};
use stellarr_client::chat_ops::{Op, ResultView};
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
const TRACK: (u32, u32) = crate::controls::SWITCH;
/// Below this column width a shortcut sits under its sentence.
pub(super) const STACK: u32 = 480;

/// A change the sheet asked for. One runs at a time, with the profile's;
/// the switches changed meanwhile follow in their turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ask {
    Preference(&'static str, bool),
    /// A switch in the notifications table: one setting, or two together.
    Cell(u8, (&'static str, bool), Option<(&'static str, bool)>),
    Startup(Option<bool>),
    Voice(super::voice::Wish),
}
#[derive(Default)]
pub(super) struct Switches {
    pub asked: Option<Ask>,
    /// Switches turned while a request was out, in the order they were.
    later: Vec<(Ask, Op)>,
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
            later: std::mem::take(&mut self.later),
            ..Self::default()
        }
    }
    /// The value a preference was last turned to, while that is not saved.
    pub fn turned(&self, key: &str) -> Option<bool> {
        let later = self.later.iter().rev().map(|l| &l.0);
        later.chain(&self.asked).find_map(|ask| match ask {
            Ask::Preference(k, on) if *k == key => Some(*on),
            Ask::Cell(_, first, second) => [Some(*first), *second]
                .into_iter()
                .flatten()
                .find(|p| p.0 == key)
                .map(|p| p.1),
            _ => None,
        })
    }
}
/// Whether the sheet waits for this answer to what it `asked`; its account
/// is asked for without one.
pub(super) fn sheet_answer(result: &ResultView, asked: Option<Ask>) -> bool {
    match (result, asked) {
        (ResultView::Error(_), _) => true,
        (ResultView::Board(view), Some(Ask::Voice(wish))) => wish.answered(view),
        (_, Some(Ask::Voice(_))) => false,
        (ResultView::Admin(Panel::Account(_) | Panel::UpdatedProfile(_)), _) => true,
        (ResultView::Admin(Panel::Startup(_)), asked) => asked.is_some(),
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
            Target::Switch(key) => sw.turned(key).or_else(|| match &self.voice {
                // The call has the latest.
                Some(v) if key == "joinLeaveSound" => Some(v.board_arrivals()),
                _ => self.preference(key),
            }),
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
        let mut rows = Rows::new(p, self.geometry.w);
        rows.group(web!("preference.contactVisibility"), |rows| {
            // The details say what turning a switch off takes away.
            for (i, (key, title, detail)) in [
                (
                    "allowDirectMessages",
                    web!("preference.directMessages"),
                    web!("preference.directMessagesDetail"),
                ),
                (
                    "allowFriendRequests",
                    web!("preference.friendRequests"),
                    web!("preference.friendRequestsDetail"),
                ),
                (
                    "showPresence",
                    web!("preference.showPresence"),
                    web!("preference.showPresenceDetail"),
                ),
            ]
            .into_iter()
            .enumerate()
            {
                if i > 0 {
                    rows.rule();
                }
                let target = Target::Switch(key);
                rows.switch(target, title, detail, self.failed(target));
            }
        });
        if self.switch_value(Target::Giphy).is_some() {
            rows.group(web!("preference.gifs"), |rows| {
                rows.switch(
                    Target::Giphy,
                    web!("preference.giphy"),
                    tr!(
                        "Gdy włączone, ta aplikacja łączy się z GIPHY, kiedy szukasz GIF-a albo go widzisz, a GIPHY dostaje Twój adres IP, wpisywane hasła i to, które GIF-y oglądasz i wysyłasz. Gdy wyłączone, GIF w wiadomości jest linkiem.",
                        "When on, this app contacts GIPHY when you search for or see a GIF, and GIPHY receives your IP address, what you search for and which GIFs you see and send. When off, a GIF in a message is a link.",
                        "Wenn eingeschaltet, kontaktiert diese App GIPHY, wenn du nach einem GIF suchst oder eines siehst, und GIPHY erhält deine IP-Adresse, deine Suchbegriffe und welche GIFs du siehst und sendest. Wenn ausgeschaltet, ist ein GIF in einer Nachricht ein Link."
                    ),
                    self.failed(Target::Giphy),
                );
            });
        }
        rows.group(web!("preference.blocked"), |rows| {
            let mut none = true;
            for (i, u) in self.blocked().enumerate() {
                if i > 0 {
                    rows.rule();
                }
                none = false;
                let label = web!("common.unblock");
                let name = if u.display_name.is_empty() {
                    &u.username
                } else {
                    &u.display_name
                };
                let handle = format!("@{}", u.username);
                let (face, button) = rows.person(name, &handle, sheet_button(label));
                rows.decor(Decor::Blocked(face, i as u16));
                rows.control(button, Target::Unblock(i as u16), label);
            }
            if none {
                rows.item(&[(web!("preference.blockedEmpty"), EMPTY)], None);
            }
        });
        rows.done();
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
            _ => {}
        }
    }
    /// Asks the system about starting with it once nothing else is waiting.
    pub(super) fn settings_follow_up(&mut self) {
        self.ask_next();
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
        if self.live.is_none() {
            return;
        }
        self.appearance.switches.failed = None;
        if self.appearance.profile.waiting.is_some() {
            // As on the web, no switch is lost to one still being saved.
            if matches!(ask, Ask::Preference(..) | Ask::Cell(..)) {
                self.appearance.switches.later.push((ask, op));
            }
            return;
        }
        self.send_ask(ask, op);
    }
    fn send_ask(&mut self, ask: Ask, op: Op) {
        self.appearance.profile.waiting = Some(self.active);
        self.appearance.switches.asked = Some(ask);
        self.action = Some(Action::Chat(self.active, op));
    }
    /// Sends the next switch turned meanwhile, once nothing else is out.
    pub(super) fn ask_next(&mut self) {
        let free = self.appearance.profile.waiting.is_none() && self.action.is_none();
        if free && !self.appearance.switches.later.is_empty() {
            let (ask, op) = self.appearance.switches.later.remove(0);
            self.send_ask(ask, op);
        }
    }
    pub(super) fn switch_action(&mut self, target: Target) {
        match target {
            Target::Switch(_) if self.switch_later(target) => {}
            Target::Switch(key) => {
                if let Some(on) = self.switch_value(target)
                    && !self.switch_off(target)
                {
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
            Target::Shortcut(_) => self.open_link(Link::Keys),
            _ => {}
        }
    }
    /// Takes the answer to a switch: the account with the new value or the
    /// startup entry, or why it did not change.
    pub(super) fn switch_answer(&mut self, ask: Ask, result: ResultView) {
        if let Ask::Voice(wish) = ask {
            return self.voice_answer(wish, result);
        }
        match result {
            ResultView::Error(e) => {
                let failed = match ask {
                    Ask::Preference(key, _) => (Target::Switch(key), language::worker_message(e)),
                    Ask::Cell(i, ..) => (Target::Cell(i), language::worker_message(e)),
                    Ask::Startup(_) => (Target::Startup, web!("preference.startupFailed")),
                    Ask::Voice(_) => return,
                };
                self.appearance.switches.failed = Some(failed);
            }
            ResultView::Admin(Panel::Account(a)) => {
                // The call reads this once when it starts, so it hears the change too.
                if let Ask::Preference("joinLeaveSound", _) = ask
                    && let Some(&on) = a.preferences.get("joinLeaveSound")
                    && let Some(v) = &mut self.voice
                {
                    v.set_board_arrivals(on)
                }
                // Menus offer "Kopiuj identyfikator" from the next one opened.
                if let Ask::Preference("developerMode", _) = ask {
                    self.set_developer_mode(a.preferences.get("developerMode") == Some(&true))
                }
                self.take_account(a)
            }
            ResultView::Admin(Panel::UpdatedProfile(a)) => self.take_account(a),
            ResultView::Admin(Panel::Startup(on)) => self.appearance.switches.startup = Some(on),
            _ => {}
        }
    }
    /// The face of the blocked person at that place of the list.
    pub(super) fn paint_blocked_face(&self, s: &mut Surface, r: Rect, i: u16) {
        if let Some(u) = self.blocked().nth(usize::from(i)) {
            view::avatar(self, s, r.x, r.y, r.width, &u.id, None);
        }
    }
    pub(super) fn paint_switch_item(&self, s: &mut Surface, item: &Item, hot: bool) -> bool {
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
                let on = self.switch_value(item.target).unwrap_or(false);
                let at = Rect::new(r.x, r.y + 9, r.width, TRACK.1);
                let focus = self.keyed(focus);
                let state = State {
                    focus,
                    ..State::default()
                };
                self.kit(Place::Sheet, ROOM).switch(s, at, on, state)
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
        // One request at a time; the next switch shows its new value at once
        // and is sent when the first is saved.
        c.activate_setting(presence);
        assert_eq!(c.take_action(), None);
        assert_eq!(c.switch_value(presence), Some(true));
        let me = Account::fixture("me", "Ada", "ada", "", "").with_preferences(&[]);
        c.chat_result(0, ResultView::Admin(Panel::Account(me)));
        assert_eq!(c.switch_value(dm), Some(false));
        assert_eq!(c.switch_value(presence), Some(true));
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
    fn notifications_draw_the_account_switches() {
        let c = sheet(Page::Notifications, &["messageSound"]);
        assert_eq!(count(&c, |t| matches!(t, Target::Switch(_))), 2);
        assert_eq!(count(&c, |t| matches!(t, Target::Launch(_))), 0);
        assert_eq!(c.preference("messageSound"), Some(true));
        assert_eq!(c.preference("mentionsOnly"), Some(false));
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
                    let (name, small) = (super::super::pane::LAUNCH, Face::regular(13));
                    // Every line fits beside the caret: no word is cut off.
                    for (text, face) in [(link.label(), name), (detail, small)] {
                        for row in face.wrap(text, column) {
                            assert!(face.width(row) <= column, "{row:?} in {locale:?}");
                        }
                    }
                    let lines = |text, face: Face| face.wrap(text, column).count() as u32;
                    let text = 13 + lines(link.label(), name) * 20 + 2 + lines(detail, small) * 19;
                    assert!(text <= i.rect.height, "{} in {locale:?}", link.label());
                }
            }
        }
        activate(before);
    }
}
