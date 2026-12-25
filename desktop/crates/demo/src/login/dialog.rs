//! The steps a change of the account's security asks for, over the settings:
//! the web's `SecurityStepDialog`, which stands the sign-in's own steps in
//! the frame of a card. First comes the proof, by password, at a provider or
//! with a second step, then the new step and the recovery codes it may end
//! with. The step in the system browser is the app's own: on the web the
//! page itself leaves for the provider.
use super::*;
use crate::accessibility::{Snapshot, Target};
use crate::chat_ops::card::{Card, Fit, Now, Piece, foot};
use crate::controls::{Look, Place, Screen};
use crate::settings_frame::Scroller;
use accesskit::{Node, Role};
use pen::Paper;
use std::cell::Cell;

/// `.act-modal .dlg-body` in `.sec-step`: the gap between its parts in a
/// window `w` wide.
pub(super) fn gap(w: u32) -> i32 {
    if w < 768 { 18 } else { 22 }
}
/// `::-webkit-scrollbar`, which takes its room from the page.
const SCROLLBAR: u32 = 8;

/// What the dialog has beside the page in it.
#[derive(Default)]
pub(super) struct Dialog {
    /// The way to set up that was pressed in the settings.
    pub first: usize,
    /// The providers one of which confirms the change, by name.
    providers: Vec<String>,
    /// The provider being linked while the browser has the word.
    linking: Option<String>,
    /// A press began beside the card.
    beside: bool,
    /// The screen is shared. Set each time the step is drawn or read, as a
    /// share starts and ends without a word to it.
    shared: Cell<bool>,
}

/// The card laid out, and where the page is in it.
pub(crate) struct Sheet {
    pub(super) card: Card<Id>,
    pub(super) x: i32,
    pub(super) w: u32,
    /// The page's top as it is scrolled, in hundredths of a pixel.
    pub(super) top: i32,
}
impl Sheet {
    pub fn at(&self) -> Rect {
        self.card.at
    }
}

impl Login {
    /// The steps in a dialog, before the first of them, for the account
    /// `name`. `pointer` is where the settings had it last.
    pub(crate) fn dialog(screen: Screen, name: &str, pointer: Option<(i32, i32)>) -> Self {
        let mut login = Self::new(screen.w, screen.h, String::new());
        login.touch = screen.touch;
        login.dialog = Some(Dialog::default());
        login.account = name.to_owned();
        login.pointer = pointer.unwrap_or((-1, -1));
        login
    }
    /// The first step is on screen. Where it has no field to write in the
    /// keyboard is on the cross, which shows it to someone who came by the
    /// keys. Not over the recovery codes: one more Enter would lose them.
    pub(crate) fn opened(&mut self, keyed: bool) {
        self.keyed = keyed;
        if self.focus.focused.is_none() && !self.shows_codes() {
            self.focus.focused = Some(Id::Close);
        }
    }
    /// The way to set up that was pressed: the app, a passkey or mail.
    pub(crate) fn begin_with(&mut self, way: usize) {
        if let Some(dialog) = &mut self.dialog {
            dialog.first = way;
        }
    }

    /// The change needs the account's password; `problem` says why it is
    /// asked again, with what was typed still there.
    pub(crate) fn ask_password(&mut self, problem: Option<&str>) {
        if self.page != Page::Password {
            self.go(Page::Password);
        }
        self.busy = false;
        self.problem = problem.map(|why| (None, why.to_owned()));
        let id = Id::Field(Field::Password);
        self.focus.focused = Some(id);
        self.reveal(id);
    }
    /// The change needs a fresh sign-in at one of these providers.
    pub(crate) fn ask_provider(&mut self, names: Vec<String>) {
        self.go(Page::Provider);
        if let Some(dialog) = &mut self.dialog {
            dialog.providers = names;
        }
    }
    /// The browser has the word: to link the provider `linking`, or to
    /// confirm the change.
    pub(crate) fn wait_for_browser(&mut self, linking: Option<String>) {
        if self.page == Page::Browser {
            return;
        }
        self.go(Page::Browser);
        if let Some(dialog) = &mut self.dialog {
            dialog.linking = linking;
        }
    }
    /// The new step's name: what was typed, or the web's for its kind.
    pub(crate) fn method_name(&self) -> Option<String> {
        let making = self.making.as_ref()?;
        let typed = self.value(Field::Method).trim();
        Some(if typed.is_empty() {
            match making.way() {
                PASSKEY => web!("auth.enroll.passkeyName"),
                MAIL => web!("auth.enroll.emailName"),
                _ => web!("auth.enroll.totpName"),
            }
            .to_owned()
        } else {
            typed.to_owned()
        })
    }
    /// Whether others see the screen the step is on: it then keeps to itself
    /// what would let them into the account.
    pub(crate) fn share(&self, shared: bool) {
        if let Some(dialog) = &self.dialog {
            dialog.shared.set(shared)
        }
    }
    pub(super) fn shared(&self) -> bool {
        self.dialog.as_ref().is_some_and(|d| d.shared.get())
    }
    /// The recovery codes are on screen, which are shown only once.
    pub(crate) fn shows_codes(&self) -> bool {
        self.page == Page::Codes
    }

    /// Lays the page out in its card. A window too short for the card
    /// scrolls the page under the head, `.dlg-body`.
    pub(crate) fn sheet(&self) -> Sheet {
        let fit = Fit::on(self.screen(), 480, 64);
        let (side, below) = if fit.full { (16, 16.) } else { (24, 20.) };
        let edge = fit.edge();
        let room = fit.wide.saturating_sub(2 * (edge + side) as u32);
        let measured = |w: u32| {
            let mut pen = self.pen(None, 0, w);
            self.compose(&mut pen);
            (pen.y as f32 / 100., pen.head.unwrap_or_default())
        };
        let (tall, (title, detail)) = measured(room);
        let head = |at| fit.head(at, &title, &detail, false, (Id::Close, false));
        // A hair more than it wants, as every short dialog.
        let whole = head(Rect::new(0, 0, fit.wide, 0)).y + below + tall + side as f32;
        let at = fit.card(((whole + 0.05).round() as i32 + edge) as u32);
        let mut p = head(at);
        let top = p.y + below;
        let view = Rect::new(
            at.x + edge,
            p.top(),
            at.width - 2 * edge as u32,
            (foot(at) - edge - p.top()).max(0) as u32,
        );
        let past = |tall: f32| ((top + tall + side as f32).round() as i32 - foot(view)).max(0);
        let (mut w, mut max) = (room, past(tall));
        if max > 0 {
            w = room.saturating_sub(SCROLLBAR);
            max = past(measured(w).0);
        }
        let scroll = self.scrolled().clamp(0, max);
        p.pieces
            .push(Piece::Thumb(view, Scroller::Pane, scroll, max));
        let mut card = fit.finish(at, p, &title, &detail);
        (card.view, card.wheel, card.max) = (view, view, max);
        Sheet {
            card,
            x: at.x + edge + side,
            w,
            top: (100. * top).round() as i32 - 100 * scroll,
        }
    }
    /// The card, unless an open list has the pointer before its scrollbar.
    pub(crate) fn bar_card(&self) -> Option<Card<Id>> {
        (!self.apps.is_open()).then(|| self.sheet().card)
    }
    pub(crate) fn scroll_to(&mut self, at: i32) {
        self.rest();
        self.scroll = at;
    }
    /// The cross, then what the page has, as it is read.
    pub(super) fn dialog_hits(&self) -> Vec<Hit> {
        let sheet = self.sheet();
        let mut pen = self.pen(None, sheet.x, sheet.w);
        pen.y = sheet.top;
        self.compose(&mut pen);
        let cross = sheet.card.find(&Id::Close).map(|stop| Hit {
            id: Id::Close,
            rect: stop.at,
            label: stop.said.name.clone(),
            about: String::new(),
        });
        cross.into_iter().chain(pen.hits).collect()
    }
    /// Whether the dialog, if there is one, shows its page at `x`, `y`.
    pub(super) fn in_sight(&self, x: i32, y: i32) -> bool {
        self.dialog.is_none() || self.sheet().card.view.contains(x, y)
    }

    /// Input while the dialog is open. [`LoginAction::Cancel`] gives the
    /// change up, and the dialog with it.
    pub(crate) fn dialog_event(&mut self, e: &Event) -> Option<LoginAction> {
        let own = match e {
            Event::Move(x, y) => Event::Move(*x, *y),
            Event::Leave => Event::Leave,
            Event::Blur => Event::Blur,
            Event::Down => Event::Down,
            Event::Up => Event::Up,
            Event::Scroll(by) => Event::Scroll(*by),
            Event::Wheel(by) => Event::Wheel(*by),
            Event::Tab { reverse } => Event::Tab { reverse: *reverse },
            Event::Text(text) => Event::Text(text.clone()),
            Event::Preedit(words) => Event::Preedit(words.clone()),
            Event::Key(Key::Submit) => Event::Key(Key::Enter),
            Event::Key(key) => Event::Key(*key),
            Event::Extend(key) => Event::Extend(*key),
            _ => return None,
        };
        // An open list has every press first.
        if !self.apps.is_open() {
            let (x, y) = self.pointer;
            // A pointer out of the window, as after a return with the keys,
            // is not beside the card.
            let beside = |login: &Self| x >= 0 && !login.sheet().card.at.contains(x, y);
            match own {
                Event::Down => {
                    let out = beside(self);
                    if let Some(dialog) = &mut self.dialog {
                        dialog.beside = out;
                    }
                    if out {
                        return None;
                    }
                }
                Event::Up => {
                    let began = self.dialog.as_mut().map(|d| std::mem::take(&mut d.beside));
                    if began == Some(true) {
                        return beside(self).then_some(LoginAction::Cancel);
                    }
                }
                _ => {}
            }
        }
        self.event(own)
    }
    /// Escape, and the link that gives up: from a passkey back to the step
    /// that asked for it, else out of the dialog.
    pub(super) fn give_up(&mut self) -> Option<LoginAction> {
        if self.page == Page::Key
            && let Some(back) = self.put_away()
        {
            return Some(back);
        }
        Some(LoginAction::Cancel)
    }
    pub(super) fn send_password(&mut self) -> Option<LoginAction> {
        let typed = self.value(Field::Password);
        if typed.is_empty() {
            self.focus.focused = Some(Id::Field(Field::Password));
            return None;
        }
        let given = Secret::new(typed.to_owned());
        Some(self.step(Enroll::Password(given)))
    }

    pub(super) fn password_page(&self, p: &mut Pen) {
        self.header(
            p,
            web!("security.password.title"),
            web!("security.password.description"),
        );
        self.field(p, Field::Password, web!("auth.password"), "", None);
        self.problem(p);
        self.primary(
            p,
            web!("security.password.submit"),
            web!("auth.mfa.pending"),
        );
    }
    pub(super) fn provider_page(&self, p: &mut Pen) {
        self.header(
            p,
            web!("security.provider.title"),
            web!("security.provider.description"),
        );
        let names = self.dialog.as_ref().map_or(&[][..], |d| &d.providers[..]);
        if names.is_empty() {
            p.hint(web!("security.provider.none"));
        }
        for (i, name) in names.iter().enumerate() {
            if i > 0 {
                p.space(10);
            }
            let label = tr_fmt!(
                "Zaloguj się przez dostawcę {}",
                "Continue with {}",
                "Weiter mit {}",
                name
            );
            p.button(Id::Provider(i), &label, Look::Primary, Some("login"));
        }
        if self.problem.is_some() {
            p.space(10);
            self.problem(p);
            p.space(-16);
        }
    }
    pub(super) fn browser_page(&self, p: &mut Pen) {
        match self.dialog.as_ref().and_then(|d| d.linking.as_ref()) {
            Some(name) => self.header(
                p,
                &tr_fmt!("Połącz z {}", "Link {}", "{} verknüpfen", name),
                tr!(
                    "W przeglądarce zaloguj się u dostawcy, wybierz „Mam konto na serwerze …” i zaloguj się hasłem. Potem wybierz „Wróć do Stellarr” i „Zatwierdź logowanie”.",
                    "In the browser, log in with the provider, choose “I have an account on …” and log in with your password. Then choose “Back to Stellarr” and “Approve sign-in”.",
                    "Melden Sie sich im Browser beim Anbieter an, wählen Sie „Ich habe ein Konto bei …“ und melden Sie sich mit Ihrem Passwort an. Wählen Sie dann „Zurück zu Stellarr“ und „Anmeldung genehmigen“."
                ),
            ),
            None => self.header(
                p,
                web!("security.provider.title"),
                tr!(
                    "W przeglądarce zaloguj się u dostawcy i wybierz „Zatwierdź logowanie”. Masz na to dwie minuty.",
                    "In the browser, log in with your provider and choose “Approve sign-in”. You have two minutes.",
                    "Melden Sie sich im Browser bei Ihrem Anbieter an und wählen Sie „Anmeldung genehmigen“. Sie haben dafür zwei Minuten."
                ),
            ),
        }
        p.link(Id::Cancel, web!("common.cancel"));
    }

    /// Paints the card and the page in it, in the theme of `chat`.
    pub(crate) fn paint_dialog(&self, s: &mut Surface, chat: &ChatScene, sheet: Sheet) {
        let Sheet {
            mut card,
            x,
            w,
            top,
        } = sheet;
        let tones = &chat.appearance.tones;
        if !card.full {
            card.line = tones.line_subtle;
        }
        let now = Now {
            pointer: Some(self.pointer),
            pressed: self.focus.pressed.as_ref(),
            focus: self.focus.focused.as_ref().filter(|_| self.keyed),
        };
        chat.paint_on_card(s, &card, &now);
        s.with_clip(card.view, |s| {
            let paper = Paper {
                s,
                kit: chat.kit(Place::Auth, ROOM),
                tones,
            };
            let mut pen = self.pen(Some(paper), x, w);
            pen.hover = self.hovered();
            pen.y = top;
            self.compose(&mut pen);
        });
        self.draw_apps(s, &chat.kit(Place::Auth, ROOM));
        self.keep_moving(s);
    }
    /// The dialog for a screen reader: its title and sentence, then the
    /// page's words and controls.
    pub(crate) fn read_dialog(&self, tree: &mut Snapshot) {
        let card = self.sheet().card;
        let mut whole = Node::new(Role::Dialog);
        whole.set_modal();
        whole.set_label(card.title);
        whole.set_description(card.detail);
        if self.busy {
            whole.set_busy();
        }
        tree.plain(Target::SecurityStep, card.at, whole);
        tree.enter();
        self.read(tree, Target::SecurityStepControl);
    }
}

#[cfg(test)]
mod tests;
