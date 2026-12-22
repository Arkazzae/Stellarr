//! The notice that the server is older than this app expects, a calm card
//! over the channel's messages in the shape of the web's `ErrorNotice` and
//! the place of its `.voice-problem-slot`. The web has none: it comes from
//! its server and is never newer than it.
//!
//! Closed, it stays closed for this server until the app or the server
//! changes ([stellarr_client::age] keeps that). It leaves a call its room and
//! waits on the server's side while the private messages are open.
use super::*;
use crate::{
    controls::Screen,
    error_notice::{ErrorNotice, Hands, Laid},
    shell::{
        Control::{self, Input, OldServerClose},
        Geometry,
    },
};
use std::path::PathBuf;
use stellarr_client::age::{self, Age, EXPECTED, Version};

/// How tall the messages under the card are at least: a window too low for
/// both shows them alone.
const LEAST: u32 = 160;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct OldServer {
    /// None when the server names no version.
    version: Option<Version>,
    /// Where it is kept that the notice was closed.
    file: Option<PathBuf>,
}

fn title() -> &'static str {
    tr!(
        "Ten serwer ma starszą wersję Stellarr",
        "This server runs an older version of Stellarr",
        "Dieser Server hat eine ältere Version von Stellarr"
    )
}
fn message(version: Option<Version>) -> String {
    let versions = match version {
        Some(version) => tr_fmt!(
            "Działa na wersji {version}, a aplikacja potrzebuje co najmniej {EXPECTED}.",
            "It is on {version} and the app needs {EXPECTED} or later.",
            "Er läuft mit {version}, die App braucht mindestens {EXPECTED}."
        ),
        None => tr_fmt!(
            "Aplikacja potrzebuje serwera w wersji co najmniej {EXPECTED}.",
            "The app needs a server on {EXPECTED} or later.",
            "Die App braucht einen Server ab Version {EXPECTED}."
        ),
    };
    let rest = tr!(
        "Możesz nie znaleźć tu niektórych funkcji, a inne mogą nie działać. Zaktualizować go może administrator serwera.",
        "Some features may be missing here and others may not work. Whoever runs the server can update it.",
        "Manche Funktionen können hier fehlen oder nicht funktionieren. Wer den Server betreibt, kann ihn aktualisieren."
    );
    format!("{versions} {rest}")
}
/// The same on the sign-in page, in a line under its heading.
pub(crate) fn before_signing_in(version: Version) -> String {
    tr_fmt!(
        "Ten serwer działa na Stellarr {version}, a aplikacja potrzebuje co najmniej {EXPECTED}. Niektórych funkcji może tu brakować.",
        "This server runs Stellarr {version} and the app needs {EXPECTED} or later. Some features may be missing.",
        "Dieser Server läuft mit Stellarr {version}, die App braucht mindestens {EXPECTED}. Manche Funktionen können fehlen."
    )
}

impl ChatScene {
    /// The server turned out to be older than the app expects, or no longer
    /// is. `file` keeps whether the notice about it was closed.
    pub fn old_server_update(&mut self, age: Age, file: Option<PathBuf>) {
        let next = match age {
            Age::Older(version) => {
                let closed = file.as_deref().is_some_and(|f| age::closed(f, version));
                (!closed).then_some(OldServer { version, file })
            }
            Age::Right => None,
        };
        if next != self.old_server {
            self.old_server = next;
            self.old_server_moved();
        }
    }
    /// The person has read it. When that cannot be kept, it is said again
    /// the next time a session opens.
    pub(super) fn close_old_server(&mut self) {
        if let Some(OldServer { version, file }) = self.old_server.take() {
            let _ = file.map(|file| age::close(&file, version));
        }
        self.old_server_moved();
    }
    /// The messages take the card's room, or give it. The keyboard goes from
    /// a button that is gone on to the field.
    fn old_server_moved(&mut self) {
        self.relayout();
        if self.focus.focused == Some(OldServerClose) && self.old_server.is_none() {
            let field = !self.no_text() && !self.panel.reading();
            self.focus.focused = field.then_some(Input);
        }
    }
    /// The card laid out with its top left where `at` has it and as wide.
    /// Its button stands beside the words only in a card wide enough for
    /// both, whatever the window is.
    fn old_server_card<T>(
        &self,
        at: Rect,
        then: impl FnOnce(&ErrorNotice, &Laid) -> T,
    ) -> Option<T> {
        let message = message(self.old_server.as_ref()?.version);
        let notice = ErrorNotice {
            title: title(),
            message: &message,
            icon: "server",
            actions: &[web!("common.close")],
        };
        let screen = Screen {
            w: at.width,
            ..self.screen()
        };
        let laid = notice.laid(at.x, 100 * at.y, at.width, screen);
        Some(then(&notice, &laid))
    }
    /// Gives the card its place over the messages, which start under it.
    pub(super) fn place_old_server(&self, g: &mut Geometry) {
        let (side, gap) = if g.w < 768 { (12, 10) } else { (20, 12) };
        let v = g.viewport;
        let width = v.width.saturating_sub(2 * side);
        let at = Rect::new(v.x + side as i32, v.y + gap as i32, width, 0);
        let Some(card) = self.old_server_card(at, |_, laid| laid.card) else {
            return;
        };
        let taken = gap + card.height + gap;
        if v.height >= taken + LEAST {
            g.old_server = Some(card);
            g.viewport.y += taken as i32;
            g.viewport.height -= taken;
        }
    }
    /// The card where the room was laid out with it.
    fn old_server_shown<T>(&self, then: impl FnOnce(&ErrorNotice, &Laid) -> T) -> Option<T> {
        let here = !self.social.open && !self.room_in_call();
        let at = self.geometry.old_server.filter(|_| here)?;
        self.old_server_card(at, then)
    }
    pub(super) fn old_server_button(&self) -> Option<(Control, Rect)> {
        self.old_server_shown(|_, laid| (OldServerClose, laid.actions[0]))
    }
    /// What the card says, and where.
    pub(crate) fn old_server_words(&self) -> Option<(Rect, String)> {
        self.old_server_shown(|notice, laid| {
            (laid.copy, format!("{}. {}", notice.title, notice.message))
        })
    }
    pub(super) fn paint_old_server(&self, s: &mut Surface) {
        let button = Some(OldServerClose);
        let on = |held: bool| held.then_some(0);
        let hands = Hands {
            hover: on(self.focus.hovered == button),
            press: on(self.focus.pressed == button),
            focus: on(self.keyed(self.focus.focused == button)),
        };
        self.old_server_shown(|notice, laid| {
            notice.paint_calm(s, laid, &self.appearance.tones, hands)
        });
    }
}

#[cfg(test)]
mod tests;
