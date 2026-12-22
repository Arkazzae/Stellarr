//! How dialogs come and go, after the web's `Modal`: the scrim fades with
//! everything on it while the card fades and rises in its place, and a
//! closed one goes the same way back before it is gone.
use std::hash::Hash;
use stellarr_ui::motion::{BASE, Calm, Keyframes, Pose, SLOW, STANDARD, Timing};
use stellarr_ui::paint::{Backdrop, Color, Rect, Surface};

/// `backdrop-filter` of the settings, `.act-modal` and the new server.
pub(crate) const FAR: Backdrop = Backdrop {
    blur: 12.,
    saturate: 0.9,
};
/// The same of `ConfirmDialog.module.css`.
pub(crate) const NEAR: Backdrop = Backdrop {
    blur: 8.,
    saturate: 0.9,
};

/// The transitions of one of the web's dialog wrappers.
#[derive(Clone, Copy)]
pub(crate) struct Entrance {
    /// `backdrop-filter` of the wrapper: it fades with the scrim, which
    /// lies on it.
    behind: Option<Backdrop>,
    /// `opacity` of the wrapper, scrim and card together.
    scrim: Timing,
    /// `opacity` of the card, where it has one of its own.
    fade: Option<Timing>,
    /// `transform` of the card.
    rise: Timing,
    /// `translateY` and `scale` of the closed card.
    closed: (f32, f32),
    /// `exitMs`: how long a closed dialog stays to leave.
    exit: u32,
}

impl Entrance {
    /// `transition: none` where the system asks for less motion.
    const fn still(self) -> Self {
        let fade = match self.fade {
            Some(fade) => Some(fade.calm(Calm::None)),
            None => None,
        };
        Self {
            scrim: self.scrim.calm(Calm::None),
            fade,
            rise: self.rise.calm(Calm::None),
            ..self
        }
    }
    /// For a dialog that is gone once it is closed: a `Modal` without
    /// `exitMs`, or one its screen draws only while it is open.
    pub(crate) const fn gone_at_once(self) -> Self {
        Self { exit: 0, ..self }
    }
}

/// `ConfirmDialog.module.css`: questions, and the panes' small forms.
pub(crate) const QUESTION: Entrance = Entrance {
    behind: Some(NEAR),
    scrim: BASE,
    fade: Some(BASE),
    rise: SLOW,
    closed: (8., 0.99),
    exit: 200,
}
.still();
/// `.act-modal`: invite, find servers, client download, new channel and
/// category, encryption, the security steps and the activity picker.
pub(crate) const SHORT: Entrance = Entrance {
    behind: Some(FAR),
    scrim: SLOW,
    fade: Some(BASE),
    rise: SLOW,
    closed: (10., 0.98),
    exit: 200,
};
/// The sheets of a poll, an event and what is scheduled, which only darken.
/// They name an exit on the web, but their screens draw them only while they
/// are open.
pub(crate) const SHEET: Entrance = Entrance {
    behind: None,
    scrim: BASE,
    fade: None,
    rise: SLOW,
    closed: (8., 1.),
    exit: 0,
}
.still();
/// `ServerCreateModal`, which closes at once.
pub(crate) const CREATE: Entrance = Entrance {
    behind: Some(FAR),
    scrim: SLOW,
    fade: None,
    rise: SLOW,
    closed: (10., 0.98),
    exit: 0,
}
.still();

/// Draws the dialog `name` over the window: `card` is its box and what
/// `paint` draws in it while it is open, None once it is closed. Ask every
/// frame, open or not: a closed one leaves as it was painted last, so the
/// scene lets go of its state at once. Events, focus and a screen reader
/// go by that state and never see a dialog that is leaving.
pub(crate) fn show<T>(
    s: &mut Surface,
    name: &str,
    how: &Entrance,
    scrim: Color,
    card: Option<(Rect, T)>,
    paint: impl FnOnce(&mut Surface, T),
) {
    let (card, what) = card.unzip();
    let Some((card, open)) = s.linger("dialog", name, card, how.exit) else {
        return;
    };
    let there = if open { 1. } else { 0. };
    let whole = s.ease_in("dialog scrim", name, 0., there, how.scrim);
    let fade = how
        .fade
        .map_or(1., |fade| s.ease_in("dialog fade", name, 0., there, fade));
    let away = s.ease_in("dialog rise", name, 1., 1. - there, how.rise);
    let (y, scale) = how.closed;
    let pose = Pose::faded(fade)
        .moved(0., y * away)
        .scaled(1. - (1. - scale) * away);
    let window = Rect::new(0, 0, s.width(), s.height());
    s.group(Pose::faded(whole), window, |s| {
        if let Some(behind) = how.behind {
            s.backdrop(window, 0, behind);
        }
        s.fill(window, scrim);
        s.group(pose, card, |s| {
            s.again("dialog", name, open, |s| {
                if let Some(what) = what {
                    s.place(name, (card.x, card.y), |s| paint(s, what))
                }
            })
        });
    });
}

/// `viewIn var(--dur-base) var(--ease-standard)`: the settings' wrapper with
/// its scrim, and a pane of theirs that was just chosen.
pub(crate) const VIEW_IN: Keyframes<Pose> = Keyframes::new(
    140,
    STANDARD,
    Pose::REST,
    &[(0., Pose::faded(0.).moved(0., 6.)), (1., Pose::REST)],
);
/// `actIn var(--dur-slow) var(--ease-standard)`: the settings' sheet.
const ACT_IN: Keyframes<Pose> = Keyframes::new(
    200,
    STANDARD,
    Pose::REST,
    &[
        (0., Pose::faded(0.).moved(0., 8.).scaled(0.985)),
        (1., Pose::REST),
    ],
);

/// Draws open settings, the web's `.sv-wrap`: `sheet` is their box, `paint`
/// draws them without a scrim. They play an animation on the way in and are
/// gone once they are closed, so ask only while they are open. Another `id`
/// is another window, which comes in anew.
pub(crate) fn settings(
    s: &mut Surface,
    id: impl Hash + Copy,
    scrim: Color,
    sheet: impl FnOnce() -> Rect,
    paint: impl FnOnce(&mut Surface),
) {
    let window = Rect::new(0, 0, s.width(), s.height());
    let whole = s.play("settings", id, &VIEW_IN);
    let card = s.play("settings sheet", id, &ACT_IN);
    s.group(whole, window, |s| {
        s.backdrop(window, 0, FAR);
        s.fill(window, scrim);
        if card == Pose::REST {
            paint(s)
        } else {
            s.group(card, sheet(), paint)
        }
    });
}

/// `set-save-in`: the save bar, once the form holds something unsaved.
const SAVE_IN: Keyframes<Pose> = Keyframes::new(
    200,
    STANDARD,
    Pose::REST,
    &[(0., Pose::faded(0.).moved(0., 12.)), (1., Pose::REST)],
)
.calm(Calm::None);
/// `set-nudge-a` and `-b`: its shake.
const NUDGE: Keyframes<Pose> = Keyframes::new(
    320,
    STANDARD,
    Pose::REST,
    &[
        (0., Pose::REST),
        (0.25, Pose::REST.moved(-6., 0.)),
        (0.6, Pose::REST.moved(5., 0.)),
        (1., Pose::REST),
    ],
)
.calm(Calm::None);

/// How the save bar of settings stands, the web's `.sv-save`, for a group
/// around all of it. It rises as it appears and shakes at every try to
/// leave what is not saved, the last of them number `nudges`.
pub(crate) fn save_bar(s: &mut Surface, name: &str, nudges: u32) -> Pose {
    let rise = s.play("save bar", name, &SAVE_IN);
    if nudges == 0 {
        rise
    } else {
        s.play("save bar nudge", (name, nudges), &NUDGE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_ui::motion::{Reduce, STANDARD};

    const CARD: Rect = Rect::new(20, 20, 60, 40);
    const SCRIM: Color = Color::rgba(0, 0, 0, 150);

    /// The opacity of the card's group and of the scrim's in a frame at
    /// `now`, whether the card is drawn, and when the window needs its next
    /// one. A group at rest is none.
    fn frame(
        s: &mut Surface,
        how: &Entrance,
        now: u64,
        reduce: Reduce,
        open: bool,
    ) -> (Vec<f32>, bool, Option<u64>) {
        s.frame(now, reduce);
        s.reset();
        let red = Color::rgb(255, 0, 0);
        let card = open.then_some((CARD, red));
        show(s, "test", how, SCRIM, card, |s, red| s.fill(CARD, red));
        let groups = s.layers().iter().map(|l| l.opacity).collect();
        let card = s.commands().iter().any(|c| c.color == red);
        (groups, card, s.next_frame())
    }

    #[test]
    fn a_question_comes_and_goes_as_on_the_web() {
        let mut s = Surface::recorder(100, 80);
        let mut at = |now, open| frame(&mut s, &QUESTION, now, Reduce::Off, open);
        assert_eq!(at(0, false), (vec![], false, None));
        // Closed on its first frame, as the web's `open` class comes a
        // frame after the element.
        assert_eq!(at(1000, true), (vec![], false, Some(1000)));
        let half = STANDARD.at(0.5);
        assert_eq!(at(1070, true), (vec![half, half], true, Some(1070)));
        // The card still rises when both have faded in.
        assert_eq!(at(1140, true), (vec![1.], true, Some(1140)));
        assert_eq!(at(1200, true), (vec![], true, None));
        // Closed: the same way back, then nothing.
        assert_eq!(at(2000, false), (vec![], true, Some(2000)));
        assert_eq!(at(2070, false), (vec![1. - half; 2], true, Some(2070)));
        assert_eq!(at(2140, false), (vec![], false, Some(2140)));
        assert_eq!(at(2200, false), (vec![], false, None));
    }

    /// How strong each blur of what lies behind is, how much of it shows
    /// and what it reads, once it is sure to lie under the scrim.
    fn blurs(s: &Surface) -> Vec<(f32, f32, Rect)> {
        let scrim = s.commands().iter().position(|c| c.color == SCRIM);
        let blurs = s.backdrops().iter().map(|b| {
            assert!(Some(b.command) < scrim);
            let shows = b.within.map_or(1., |w| s.layers()[w].opacity);
            (b.sigma, shows, b.region)
        });
        blurs.collect()
    }

    #[test]
    fn what_lies_behind_blurs_with_the_scrim() {
        const WINDOW: Rect = Rect::new(0, 0, 150, 120);
        let mut s = Surface::scaled_recorder(100, 80, 1.5, 8192);
        let mut at = |how: &Entrance, now, reduce, open| {
            frame(&mut s, how, now, reduce, open);
            blurs(&s)
        };
        let half = STANDARD.at(0.5);
        let mut question = |now, open| at(&QUESTION, now, Reduce::Off, open);
        assert_eq!(question(0, true), vec![]);
        assert_eq!(question(70, true), vec![(12., half, WINDOW)]);
        assert_eq!(question(300, true), vec![(12., 1., WINDOW)]);
        question(400, false);
        assert_eq!(question(470, false), vec![(12., 1. - half, WINDOW)]);
        assert_eq!(question(700, false), vec![]);
        // With less motion it is there at once, as strong.
        for (now, how) in [(1000, SHORT), (2000, CREATE)] {
            let mut still = |now, open| at(&how, now, Reduce::Setting, open);
            assert_eq!(still(now, true), vec![(18., 1., WINDOW)]);
            assert_eq!(still(now + 10, false), vec![]);
        }
        assert_eq!(at(&SHEET, 3000, Reduce::Setting, true), vec![]);
        // The settings move in with their blur: the strip above them stays
        // sharp until they are there.
        let mut at = |now| {
            s.frame(now, Reduce::Off);
            s.reset();
            settings(&mut s, 0, SCRIM, || CARD, |_| ());
            blurs(&s)
        };
        assert_eq!(at(4000), vec![]);
        let down = (6. * (1. - half) * 1.5 + 0.5) as i32;
        let below = Rect::new(0, down, 150, 120 - down as u32);
        assert_eq!(at(4070), vec![(18., half, below)]);
        assert_eq!(at(4200), vec![(18., 1., WINDOW)]);
    }

    #[test]
    fn a_sheet_fades_with_its_scrim_alone() {
        let mut s = Surface::recorder(100, 80);
        let mut at = |now, open| frame(&mut s, &SHEET, now, Reduce::Off, open);
        at(0, true);
        let half = STANDARD.at(0.5);
        assert_eq!(at(70, true).0, vec![1., half]);
    }

    /// The knob of a switch, on a card that a row more makes taller.
    #[test]
    fn a_control_goes_on_moving_on_a_card_that_grows() {
        let mut s = Surface::recorder(100, 80);
        let mut at = |now, name, grown: i32, on| {
            s.frame(now, Reduce::Off);
            s.reset();
            let card = Rect::new(20, 20 - grown, 60, 40 + 2 * grown as u32);
            let mut knob = 0.;
            show(&mut s, name, &QUESTION, SCRIM, Some((card, ())), |s, ()| {
                let spot = s.spot(Rect::new(card.x + 5, card.y + 5, 44, 26));
                knob = s.ease("knob", spot, if on { 1f32 } else { 0. }, BASE);
            });
            knob
        };
        assert_eq!(at(0, "one", 0, false), 0.);
        assert_eq!(at(1000, "one", 0, true), 0.);
        assert_eq!(at(1070, "one", 10, true), STANDARD.at(0.5));
        // The one in its place on another dialog did not move there.
        assert_eq!(at(1080, "two", 10, false), 0.);
    }

    #[test]
    fn closed_half_way_in_it_turns_round_where_it_is() {
        let mut s = Surface::recorder(100, 80);
        let mut at = |now, open| frame(&mut s, &QUESTION, now, Reduce::Off, open).0;
        at(0, true);
        let there = at(35, true);
        assert!(there[0] > 0. && there[0] < 1.);
        assert_eq!(at(35, false), there);
        let back = at(60, false);
        assert!(back[0] > 0. && back[0] < there[0], "{back:?} {there:?}");
        // And again, opened while it leaves.
        assert_eq!(at(60, true), back);
        assert!(at(80, true)[0] > back[0]);
    }

    #[test]
    fn without_an_exit_it_is_gone_at_once() {
        let mut s = Surface::recorder(100, 80);
        for how in [CREATE, SHEET, SHORT.gone_at_once()] {
            let mut at = |now, open| frame(&mut s, &how, now, Reduce::Off, open);
            at(0, true);
            assert!(at(300, true).1);
            assert_eq!(at(310, false), (vec![], false, None));
        }
    }

    #[test]
    fn settings_come_in_with_their_scrim() {
        let mut s = Surface::recorder(100, 80);
        let mut at = |now, id: u8| {
            s.frame(now, Reduce::Off);
            s.reset();
            let red = Color::rgb(255, 0, 0);
            settings(&mut s, id, SCRIM, || CARD, |s| s.fill(CARD, red));
            let groups: Vec<f32> = s.layers().iter().map(|l| l.opacity).collect();
            (groups, s.next_frame())
        };
        assert_eq!(at(0, 0), (vec![], Some(0)));
        let (groups, next) = at(70, 0);
        // The sheet, then the wrapper it lies in.
        assert_eq!(groups, vec![STANDARD.at(0.35), STANDARD.at(0.5)]);
        assert_eq!(next, Some(70));
        assert_eq!(at(150, 0).0.len(), 1);
        assert_eq!(at(200, 0), (vec![], None));
        // Another window's settings come in anew.
        assert_eq!(at(210, 1), (vec![], Some(210)));
        assert_eq!(at(280, 1).0.len(), 2);
    }

    #[test]
    fn a_save_bar_rises_once_and_shakes_at_every_try_to_leave() {
        let mut s = Surface::recorder(100, 80);
        let mut at = |now, nudges| {
            s.frame(now, Reduce::Off);
            let pose = save_bar(&mut s, "test", nudges);
            (pose, s.next_frame())
        };
        assert_eq!(at(0, 0), (Pose::faded(0.).moved(0., 12.), Some(0)));
        assert_eq!(at(200, 0), (Pose::REST, None));
        for (now, nudges) in [(1000, 1), (2000, 2)] {
            assert_eq!(at(now, nudges), (Pose::REST, Some(now)));
            assert_eq!(at(now + 80, nudges).0, Pose::REST.moved(-6., 0.));
            assert_eq!(at(now + 192, nudges).0, Pose::REST.moved(5., 0.));
            assert_eq!(at(now + 320, nudges), (Pose::REST, None));
        }
        // Saved: the bar says so and stays where it is.
        assert_eq!(at(2400, 0), (Pose::REST, None));
        s.frame(3000, Reduce::System);
        assert_eq!(save_bar(&mut s, "calm", 1), Pose::REST);
        assert_eq!(s.next_frame(), None);
    }

    #[test]
    fn reduced_motion_opens_and_closes_at_once() {
        // The system's wish stills the wrappers whose own rule says so.
        for (how, reduce, still) in [
            (QUESTION, Reduce::Setting, true),
            (SHORT, Reduce::Setting, true),
            (QUESTION, Reduce::System, true),
            (SHEET, Reduce::System, true),
            (SHORT, Reduce::System, false),
        ] {
            let mut s = Surface::recorder(100, 80);
            let mut at = |now, open| frame(&mut s, &how, now, reduce, open);
            assert_eq!(at(0, true).1, still);
            assert!(at(300, true).1);
            assert_eq!(at(310, false).1, !still);
        }
    }
}
