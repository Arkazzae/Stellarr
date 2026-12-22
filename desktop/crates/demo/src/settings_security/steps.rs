//! What a change asks on its way: the question before it, on the shared
//! card, and the steps the worker asks for. Those are the sign-in's own
//! pages in a dialog, as on the web; here they are opened by what the
//! worker says and their answers go back to it.
use super::*;
use crate::accessibility::{Snapshot, Target as Access};
use crate::controls::{Answer, Asked, Asking, Question, Reply, Stop, Subject};
use crate::dialog::{QUESTION, SHORT, show};
use crate::login;
use crate::settings_frame::Dragged;
use stellarr_client::{Enroll, Enrollment, Way as Proof};
use stellarr_ui::icons::draw as icon;

/// What the worker says of the change that runs.
#[derive(Debug)]
pub enum Told {
    /// It goes on in the system browser, which was opened.
    Browser,
    /// The account's password is needed, and why it is asked for again.
    Password(Option<&'static str>),
    /// A fresh sign-in at one of these providers is needed. None are left
    /// to sign in at when the list is empty.
    Provider(Vec<String>),
    /// One of these ways has to confirm it, or a passkey too.
    Ways(Vec<Proof>, bool),
    /// Setting a second step up is this far.
    Step(Enrollment),
    /// The new step may remember this device for so many days.
    Trust(u32),
    /// A code was mailed, or was asked for too soon; another may be in
    /// `wait` seconds.
    Mailed { sent: bool, wait: u32 },
    /// Why the last answer was not taken.
    Refused(&'static str),
}

/// What a step dialog answers the change that runs on the worker.
#[derive(Debug, PartialEq, Eq)]
pub enum Ceremony {
    /// Make a key for an authenticator app, or mail a code.
    Start {
        email: bool,
    },
    /// Confirm with a passkey, or create one with this name.
    Passkey(Option<String>),
    Key(Secret),
    /// A code for the way at this index, and the new method's name.
    Verify(usize, Secret, Option<String>),
    SendEmail(usize),
    Password(Secret),
    /// Sign in again at the provider at this index of the step's list.
    Provider(usize),
    /// Remember this device with the new method, as the web's box.
    Remember(bool),
    Acknowledge,
    Cancel,
}

pub(crate) struct Confirm {
    pub title: String,
    pub detail: String,
    /// What it is about: its name, a line about it and its icon.
    pub subject: Option<(String, String, &'static str)>,
    pub action: String,
    /// Whether it takes something away, which a red answer says.
    pub removes: bool,
    pub deed: Deed,
}
/// What a yes sets going.
pub(crate) enum Deed {
    Security(Task),
    /// The device with this id loses its encryption keys.
    Device(String),
}

impl Pane {
    /// Whose recovery codes a saved copy says they are.
    fn username(&self) -> String {
        let view = self.view.as_ref();
        view.map(|v| v.me.username.clone()).unwrap_or_default()
    }
}

impl ChatScene {
    /// The change that runs says how far it is. What comes back answers it
    /// at once.
    pub fn security_told(&mut self, told: Told) -> Option<Ceremony> {
        let (screen, pointer) = (self.screen(), self.pointer);
        let keyed = self.keyboard_led();
        let a = &mut self.account;
        if a.leaving {
            match told {
                // They are shown only once, so not even a dialog that was
                // closed keeps them back.
                Told::Step(Enrollment::Save(_)) => a.leaving = false,
                // It comes with another step.
                Told::Trust(_) => return None,
                // What it asks now is given up like the step before it.
                _ => return Some(Ceremony::Cancel),
            }
        }
        if a.steps.is_none() && matches!(told, Told::Trust(_) | Told::Mailed { .. }) {
            return None;
        }
        if a.steps.is_none()
            && let Told::Refused(message) = told
        {
            a.note = Some((a.running.unwrap_or(Spot::Steps), true, message));
            return None;
        }
        let name = a.username();
        let first = a.steps.is_none();
        let steps =
            (a.steps).get_or_insert_with(|| Box::new(Login::dialog(screen, &name, pointer)));
        let next = match told {
            Told::Browser => {
                steps.wait_for_browser(None);
                None
            }
            Told::Password(problem) => {
                steps.ask_password(problem.map(language::worker_message));
                None
            }
            Told::Provider(names) => {
                steps.ask_provider(names);
                None
            }
            Told::Ways(ways, key) => {
                if key {
                    steps.challenge_with_key(ways)
                } else {
                    steps.challenge(ways)
                }
                None
            }
            Told::Step(step) => {
                if let Some(way) = a.way.take() {
                    steps.begin_with(match way {
                        Way::Totp => login::APP,
                        Way::Email => login::MAIL,
                        Way::Passkey => login::PASSKEY,
                    })
                }
                steps.enrollment(step)
            }
            Told::Trust(days) => {
                steps.trusted_device(days, false);
                None
            }
            Told::Mailed { sent, wait } => {
                steps.mailed(sent, wait);
                None
            }
            Told::Refused(message) => {
                steps.challenge_message(trouble(message));
                None
            }
        };
        if first {
            steps.opened(keyed)
        }
        next.and_then(|action| answer(steps, action))
    }
    /// A request made elsewhere in the settings needs a fresh proof, until
    /// `on` is false. Nobody may wait for it any more: then what it asks is
    /// given up.
    pub(crate) fn security_proof(&mut self, on: bool, waits: bool) {
        let a = &mut self.account;
        a.proving = on;
        a.steps = None;
        a.leaving = on && !waits;
    }
    /// The change on the worker asks no more, whatever becomes of it.
    pub fn security_cancelled(&mut self) {
        self.account.steps = None;
    }
    /// The recovery codes were written to a file, or could not be.
    pub fn security_saved(&mut self, done: bool) {
        if let Some(steps) = &mut self.account.steps {
            steps.downloaded(done)
        }
    }
    /// The key or the codes did not get to the clipboard. The open step says
    /// so; false without one.
    pub fn security_not_copied(&mut self) -> bool {
        let steps = self.account.steps.as_mut();
        steps.map(|steps| steps.copied(false)).is_some()
    }
    /// Waits for the browser to link the provider `name`.
    pub(super) fn wait_to_link(&mut self, name: String) {
        let me = self.account.username();
        let mut steps = Login::dialog(self.screen(), &me, self.pointer);
        steps.wait_for_browser(Some(name));
        steps.opened(self.keyboard_led());
        self.account.steps = Some(Box::new(steps));
    }
    /// The window has another size.
    pub(crate) fn resize_security(&mut self) {
        if let Some(steps) = &mut self.account.steps {
            steps.pointer_coarse(self.shell.coarse);
            steps.resize(self.geometry.w, self.geometry.h)
        }
    }

    fn security_step_event(&mut self, e: &Event) -> bool {
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave | Event::Blur => self.pointer = None,
            _ => {}
        }
        let card = self.account.steps.as_ref().and_then(|s| s.bar_card());
        let dragged = card.map_or(Dragged::No, |card| self.card_bar_event(e, &card));
        let Some(steps) = &mut self.account.steps else {
            return false;
        };
        match dragged {
            Dragged::No => {}
            Dragged::Used => return true,
            Dragged::To(_, at) => {
                steps.scroll_to(at);
                return true;
            }
        }
        let Some(action) = steps.dialog_event(e) else {
            return true;
        };
        let next = match action {
            LoginAction::Copy(text) => {
                steps.copied(true);
                Some(Action::CopySecret(text))
            }
            LoginAction::Clip(text) => Some(Action::CopySecret(text)),
            LoginAction::Download { name, text } => Some(Action::SaveCodes { name, text }),
            LoginAction::Cancel | LoginAction::Enroll(Enroll::Acknowledge) => {
                // The dialog closes at once, whatever the worker is at.
                let codes = steps.shows_codes();
                self.account.steps = None;
                self.account.leaving = !codes;
                Some(Action::Ceremony(if codes {
                    Ceremony::Acknowledge
                } else {
                    Ceremony::Cancel
                }))
            }
            action => answer(steps, action).map(Action::Ceremony),
        };
        // What waits to be sent is not lost to a press that sends nothing.
        self.action = next.or_else(|| self.action.take());
        true
    }

    /// The open question as it stands, and where its card is.
    fn security_question(&self) -> Option<(&Confirm, Question<'_>, Asked, Asking)> {
        let (confirm, asking) = self.account.question.as_deref()?;
        let about = confirm.subject.as_ref().map(|(name, detail, _)| {
            let (name, detail) = (name.as_str(), detail.as_str());
            Subject::Row { name, detail }
        });
        let q = Question {
            title: &confirm.title,
            detail: &confirm.detail,
            about,
            field: None,
            failed: None,
            yes: &confirm.action,
            no: web!("common.cancel"),
            danger: confirm.removes,
            busy: false,
        };
        let laid = asking.laid(&q, self.screen());
        Some((confirm, q, laid, *asking))
    }
    pub(super) fn confirm(&mut self, confirm: Confirm) {
        self.account.question = Some(Box::new((confirm, Asking::new(false))));
    }
    fn security_question_event(&mut self, e: &Event) -> bool {
        let pointer = match e {
            Event::Move(x, y) => Some((*x, *y)),
            Event::Leave | Event::Blur => None,
            _ => self.pointer,
        };
        let Some((_, q, l, mut asking)) = self.security_question() else {
            return false;
        };
        let reply = asking.hear(&q, &l, pointer, e);
        self.pointer = pointer;
        let Reply::Answered(answer) = reply else {
            if let Some(open) = &mut self.account.question {
                open.1 = asking;
            }
            return true;
        };
        let asked = self.account.question.take();
        if answer == Answer::Yes
            && let Some((confirm, _)) = asked.map(|asked| *asked)
        {
            match confirm.deed {
                Deed::Security(task) => self.security_send(task),
                Deed::Device(id) => self.remove_encryption_device(id),
            }
        }
        true
    }

    /// A question or a step is open over the settings.
    pub(crate) fn security_step_open(&self) -> bool {
        self.account.question.is_some() || self.account.steps.is_some()
    }
    /// The open step, unless a question stands over it.
    pub(crate) fn security_step(&self) -> Option<&Login> {
        let asked = self.account.question.is_some();
        self.account.steps.as_deref().filter(|_| !asked)
    }
    /// A question or a step has all input while it is open, whichever pane
    /// is behind it.
    pub(super) fn step_input(&mut self, e: &Event) -> bool {
        self.security_question_event(e) || self.security_step_event(e)
    }
    /// The pointer over an open question or step.
    pub(crate) fn security_cursor(&self) -> Option<Cursor> {
        if let Some((_, _, l, asking)) = self.security_question() {
            let hot = |stop| asking.state(&l, stop, self.pointer, false).hot;
            return Some(if hot(Stop::No) || hot(Stop::Yes) {
                Cursor::Pointer
            } else {
                Cursor::Default
            });
        }
        self.account.steps.as_ref().map(|steps| steps.cursor())
    }
    /// The step and the question over whatever frame holds the pane. Asked
    /// for every frame, so that a closed one leaves as it came.
    pub(crate) fn paint_security_step(&self, s: &mut Surface) {
        let scrim = self.appearance.tones.scrim_strong;
        let steps = self.account.steps.as_deref();
        let card = steps.map(|steps| {
            steps.share(self.sharing());
            let sheet = steps.sheet();
            (sheet.at(), (steps, sheet))
        });
        show(s, "security step", &SHORT, scrim, card, |s, open| {
            let (steps, sheet) = open;
            steps.paint_dialog(s, self, sheet)
        });
        let asked = (self.security_question()).map(|asked| (asked.2.card, asked));
        show(
            s,
            "security question",
            &QUESTION,
            scrim,
            asked,
            |s, open| {
                let (confirm, q, l, asking) = open;
                let (pointer, keyed) = (self.pointer, self.keyboard_led());
                let state = |stop| asking.state(&l, stop, pointer, keyed);
                let kit = self.kit(Place::Dialog, ROOM);
                kit.question(s, &q, &l, state, |s, r| {
                    if let Some((_, _, glyph)) = &confirm.subject {
                        kit.tile(s, r, |s, r| icon(s, glyph, r.x + 4, r.y + 4, 18, BODY))
                    }
                })
            },
        );
    }
    /// The open question or step for a screen reader; the sheet behind it is
    /// not read. False without one.
    pub(crate) fn accessible_security_step(&self, tree: &mut Snapshot) -> bool {
        if let Some((_, q, l, asking)) = self.security_question() {
            q.read(tree, &l, asking.at, Access::SecurityQuestion, |_| {});
            return true;
        }
        let steps = self.account.steps.as_deref();
        let read = |steps: &Login| {
            steps.share(self.sharing());
            steps.read_dialog(tree)
        };
        steps.map(read).is_some()
    }
    /// Moves the keyboard to the step's `k`-th control, as assistive
    /// technology asks.
    pub(crate) fn security_step_focus(&mut self, k: usize) -> bool {
        let steps = self.account.steps.as_mut();
        steps.map(|steps| steps.focus_login(k)).is_some()
    }
    pub(crate) fn security_question_focus(&mut self, stop: Stop) -> bool {
        let open = self.account.question.as_mut();
        open.map(|open| open.1.at = stop).is_some()
    }
    /// Presses an answer of the open question.
    #[cfg(test)]
    pub(crate) fn answer_security(&mut self, yes: bool) {
        let (_, _, l, _) = self.security_question().expect("no question is open");
        let r = if yes { l.yes.unwrap() } else { l.no };
        let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
        for e in [Event::Move(x, y), Event::Down, Event::Up] {
            self.event(e, 0);
        }
    }
}

/// Why a change or a step of it failed, in the web's words: whatever has no
/// sentence of its own simply did not work.
pub(super) fn trouble(message: &'static str) -> &'static str {
    use stellarr_client::{ACCESS, BROKEN, INVALID, LIMITED, NETWORK, REFUSED};
    match message {
        NETWORK | BROKEN | INVALID | ACCESS | REFUSED | say::FAILED => {
            web!("security.actionFailed")
        }
        LIMITED => web!("auth.mfa.tooMany"),
        own => language::worker_message(own),
    }
}

/// What a step does, for the worker.
fn answer(steps: &Login, action: LoginAction) -> Option<Ceremony> {
    Some(match action {
        LoginAction::Verify(way, code) => {
            Ceremony::Verify(way, Secret::new(code), steps.method_name())
        }
        LoginAction::SendEmail(way) => Ceremony::SendEmail(way),
        LoginAction::Enroll(step) => match step {
            Enroll::Start { email } => Ceremony::Start { email },
            Enroll::Passkey => Ceremony::Passkey(steps.method_name()),
            Enroll::UseKey(pin) => Ceremony::Key(pin),
            Enroll::Password(given) => Ceremony::Password(given),
            Enroll::Provider(i) => Ceremony::Provider(i),
            Enroll::Remember(on) => Ceremony::Remember(on),
            Enroll::Acknowledge => Ceremony::Acknowledge,
            Enroll::Cancel => Ceremony::Cancel,
            // The names go with what they name, and only a sign-in offers
            // to use the remembered device.
            Enroll::Name(_) | Enroll::Trusted => return None,
        },
        // The other actions are those of the sign-in's own pages.
        _ => return None,
    })
}
