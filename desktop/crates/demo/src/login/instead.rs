//! What stands where the app will be: its outline while it opens and, when
//! it cannot, a card that says why, as the web's gate shows them
//! (pages/HomePage.tsx). The address can be changed from under the card, as
//! a browser's bar lets one on the web.
use super::*;
use crate::{
    appearance::Appearance,
    error_notice::{ErrorNotice, Hands, Laid},
    outline,
};
use stellarr_client::{Shut, Stop};

/// The widest the card grows, and the room around it.
const WIDE: u32 = 420;
const MARGIN: i32 = 24;
/// The link under the card.
const LINK: Face = Face::new(13, 400);
const GAP: i32 = 16;
const LINK_TALL: i32 = 17;

struct Card {
    title: &'static str,
    message: &'static str,
    /// What the card offers, and what it is called.
    does: Id,
    action: [&'static str; 1],
}
impl Card {
    fn of(stop: Stop) -> Self {
        let message = match stop {
            Stop::Offline => web!("pwa.offlineBody"),
            Stop::Unreachable => web!("session.network"),
            Stop::Broken => web!("session.server"),
            Stop::Missing => web!("session.notFound"),
            Stop::Rejected => web!("session.invalid"),
            Stop::Limited => web!("session.rateLimited"),
            Stop::Unreadable => web!("session.malformed"),
            Stop::Failed(text) => language::worker_message(text),
            Stop::Shut(Shut::Access) => web!("session.accessRevoked"),
            Stop::Shut(Shut::Kicked) => web!("session.kicked"),
            Stop::Shut(Shut::Banned) => web!("session.banned"),
        };
        let (title, does, action) = match stop {
            Stop::Offline => (web!("pwa.offlineTitle"), Id::Again, web!("common.tryAgain")),
            Stop::Shut(_) => (web!("app.accessRevoked"), Id::Leave, web!("common.logout")),
            _ => (web!("app.loadFailed"), Id::Again, web!("common.tryAgain")),
        };
        Self {
            title,
            message,
            does,
            action: [action],
        }
    }
    fn notice(&self) -> ErrorNotice<'_> {
        ErrorNotice {
            title: self.title,
            message: self.message,
            icon: "wifi",
            actions: &self.action,
        }
    }
    fn change() -> &'static str {
        tr!(
            "Zmień adres serwera",
            "Change the server address",
            "Serveradresse ändern"
        )
    }
    /// The card in the middle of the window, moved up only where the link
    /// under it would not fit, and that link. An account shut out of the
    /// server is offered nothing but signing out.
    fn placed(&self, w: u32, h: u32) -> (Laid, Option<Rect>) {
        let wide = w.saturating_sub(2 * MARGIN as u32).min(WIDE);
        let x = (w as i32 - wide as i32) / 2;
        let laid = |y| self.notice().laid(x, y, wide, w <= 620);
        let tall = laid(0).card.height as i32;
        let under = if self.does == Id::Leave {
            0
        } else {
            GAP + LINK_TALL
        };
        let last = h as i32 - MARGIN - under - tall;
        let y = ((h as i32 - tall) / 2).min(last).max(0);
        let link = (under > 0).then(|| {
            let tw = LINK.width(Self::change());
            Rect::new(
                (w as i32 - tw as i32) / 2,
                y + tall + GAP,
                tw,
                LINK_TALL as u32,
            )
        });
        (laid(y), link)
    }
}

impl Login {
    /// An outline of the app, for one that is read anew with its session.
    pub fn waiting(w: u32, h: u32, origin: String) -> Self {
        let mut login = Self::new(w, h, origin);
        login.wait_on(Page::Loading);
        login
    }
    /// Shows `page` until the app opens or the instance says what it offers.
    pub(super) fn wait_on(&mut self, page: Page) {
        self.go(page);
        self.busy = true;
        self.probing = true;
        self.focus.focused = None;
    }
    /// Whether the page stands for the app, rather than leading to it.
    pub(super) fn instead(&self) -> bool {
        matches!(self.page, Page::Loading | Page::Stopped(_))
    }

    /// The session is there and the app is about to open. A sign-in says so
    /// in its own page, as the web's does until it moves on; the form an
    /// account is made in stays as it is.
    pub fn opening(&mut self) {
        match self.page {
            Page::Loading | Page::Register => {}
            Page::SignIn | Page::Redeem | Page::Challenge | Page::Enroll => {
                self.enrollment = None;
                self.ways.clear();
                self.key_available = false;
                self.wait_on(Page::SignIn)
            }
            _ => self.wait_on(Page::Loading),
        }
    }
    /// The app did not open, or stopped, with its session still there.
    pub fn stopped(&mut self, stop: Stop) {
        if self.page == Page::Stopped(stop) {
            // Tried again to no avail: the page and what is focused stay.
            self.busy = false;
            return;
        }
        self.enrollment = None;
        self.ways.clear();
        self.key_available = false;
        self.go(Page::Stopped(stop));
        self.focus.focused = None;
    }
    pub(super) fn again(&mut self) -> Option<LoginAction> {
        // A computer without a network stays on the page that says so.
        if self.page == Page::Stopped(Stop::Offline) {
            self.busy = true
        } else {
            self.wait_on(Page::Loading)
        }
        Some(LoginAction::Reload)
    }

    pub(super) fn instead_hits(&self) -> Vec<Hit> {
        let Page::Stopped(stop) = self.page else {
            return Vec::new();
        };
        let card = Card::of(stop);
        let (laid, link) = card.placed(self.w, self.h);
        let action = Hit {
            id: card.does,
            rect: laid.actions[0],
            label: card.action[0].into(),
            about: String::new(),
        };
        let link = link.map(|rect| Hit {
            id: Id::Change,
            rect,
            label: Card::change().into(),
            about: String::new(),
        });
        [action].into_iter().chain(link).collect()
    }
    pub(super) fn draw_instead(&self, s: &mut Surface) {
        let tones = Appearance::initial().tones;
        let Page::Stopped(stop) = self.page else {
            return outline::draw(s, self.w, self.h, &tones);
        };
        s.clear(CANVAS);
        let card = Card::of(stop);
        let (laid, link) = card.placed(self.w, self.h);
        let on = |id: Option<Id>| (id == Some(card.does)).then_some(0);
        let hands = Hands {
            hover: on(self.focus.hovered),
            press: on(self.focus.pressed),
            focus: on(self.focus.focused),
        };
        card.notice().paint(s, &laid, &tones, hands);
        let Some(r) = link else { return };
        let hover = self.focus.hovered == Some(Id::Change);
        LINK.draw(
            s,
            r.x,
            r.y + centred(13, r.height),
            Card::change(),
            if hover { INK } else { BODY },
        );
        s.fill(
            Rect::new(r.x, r.y + LINK_TALL - 1, r.width, 1),
            if hover { INK } else { tones.line_strong },
        );
        if self.focus.focused == Some(Id::Change) {
            let ring = Rect::new(r.x - 3, r.y - 3, r.width + 6, r.height + 6);
            s.border(ring, 7, 2, tones.accent_quiet);
        }
    }
    /// What a reader hears of it: that the app opens, or why it did not.
    pub(super) fn accessible_instead(&self, tree: &mut accessibility::Snapshot) {
        use accesskit::Live;
        match self.page {
            Page::Loading => tree.notice(
                Rect::new(0, 0, self.w, self.h),
                web!("app.loading"),
                Live::Polite,
            ),
            Page::Stopped(stop) => {
                let card = Card::of(stop);
                let words = format!("{}. {}", card.title, card.message);
                tree.notice(card.placed(self.w, self.h).0.card, &words, Live::Assertive);
            }
            _ => {}
        }
    }
}
