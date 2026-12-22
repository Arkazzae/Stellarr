//! The switch panes: privacy and advanced. Each row is a setting with a
//! sentence saying what it changes, like the web's `frm-row`.
use super::pane::{Decor, Item, Pane, Target};
use super::rows::{EMPTY, Rows};
use super::*;
use stellarr_client::chat_ops::admin::{Panel, Request};
use stellarr_client::chat_ops::{Op, ResultView};

/// Starting with the system is offered where the client can set it.
const STARTUP: bool = cfg!(any(windows, target_os = "linux", target_os = "macos"));
/// The app's version and its log's file, which only the app knows.
static ABOUT: std::sync::OnceLock<(&'static str, Option<String>)> = std::sync::OnceLock::new();

/// Gives the Advanced pane the app's version and where its log is. The
/// first call holds for the rest of the run.
pub fn describe_app(version: &'static str, log: Option<String>) {
    let _ = ABOUT.set((version, log));
}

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
        (
            ResultView::Admin(
                Panel::Account(_)
                | Panel::UpdatedProfile(_)
                | Panel::Wallpaper(..)
                | Panel::ThemeFile(_),
            ),
            _,
        ) => true,
        (ResultView::Admin(Panel::Startup(_)), asked) => asked.is_some(),
        _ => false,
    }
}
impl ChatScene {
    pub(super) fn failed(&self, target: Target) -> Option<&'static str> {
        self.appearance
            .switches
            .failed
            .filter(|f| f.0 == target)
            .map(|f| f.1)
    }
    /// One switch in a box, under a heading unless it is all there is.
    fn switch_group(
        &self,
        p: &mut Pane,
        heading: Option<&'static str>,
        (target, title, detail): (Target, &'static str, &'static str),
    ) {
        let mut r = Rows::new(p, self.geometry.w);
        let row = |r: &mut Rows| r.switch(target, title, detail, self.failed(target));
        match heading {
            Some(heading) => r.group(heading, row),
            None => r.boxed(row),
        }
        r.done();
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
            self.switch_group(
                p,
                Some(web!("preference.system")),
                (
                    Target::Startup,
                    web!("preference.startup"),
                    web!("preference.startupDetail"),
                ),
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
        let alone = !STARTUP && ABOUT.get().is_none();
        self.switch_group(
            p,
            (!alone).then_some(web!("preference.advanced")),
            (
                Target::Switch("developerMode"),
                web!("preference.developerMode"),
                web!("preference.developerModeDetail"),
            ),
        );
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
    /// Sends the profile that waits for it, or the next switch turned
    /// meanwhile, once nothing else is out.
    pub(super) fn ask_next(&mut self) {
        let free = |c: &Self| c.appearance.profile.waiting.is_none() && c.action.is_none();
        if free(self) {
            self.send_profile()
        }
        if free(self) && !self.appearance.switches.later.is_empty() {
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
    pub(super) fn paint_switch_item(&self, s: &mut Surface, item: &Item, state: State) -> bool {
        if !matches!(
            item.target,
            Target::Switch(_) | Target::Giphy | Target::Startup
        ) {
            return false;
        }
        let r = item.rect;
        let on = self.switch_value(item.target).unwrap_or(false);
        let at = Rect::new(r.x, r.y + 9, r.width, crate::controls::SWITCH.1);
        let state = State {
            focus: state.focus,
            ..State::default()
        };
        self.kit(Place::Sheet, ROOM).switch(s, at, on, state);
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
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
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
}
