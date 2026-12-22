//! How dialogs come and go, after the web's `Modal`: the scrim fades with
//! everything on it while the card fades and rises in its place, and a
//! closed one goes the same way back before it is gone.
use stellarr_ui::motion::{BASE, Calm, Pose, SLOW, Timing};
use stellarr_ui::paint::{Color, Rect, Surface};

/// The transitions of one of the web's dialog wrappers.
#[derive(Clone, Copy)]
pub(crate) struct Entrance {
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
    scrim: SLOW,
    fade: Some(BASE),
    rise: SLOW,
    closed: (10., 0.98),
    exit: 200,
};
/// The sheets of a poll, an event and what is scheduled. They name an exit
/// on the web, but their screens draw them only while they are open.
pub(crate) const SHEET: Entrance = Entrance {
    scrim: BASE,
    fade: None,
    rise: SLOW,
    closed: (8., 1.),
    exit: 0,
}
.still();
/// `ServerCreateModal`, which closes at once.
pub(crate) const CREATE: Entrance = Entrance {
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
        s.fill(window, scrim);
        s.group(pose, card, |s| {
            s.again("dialog", name, open, |s| {
                if let Some(what) = what {
                    paint(s, what)
                }
            })
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_ui::motion::{Reduce, STANDARD};

    const CARD: Rect = Rect::new(20, 20, 60, 40);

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
        let scrim = Color::rgba(0, 0, 0, 150);
        let card = open.then_some((CARD, red));
        show(s, "test", how, scrim, card, |s, red| s.fill(CARD, red));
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

    #[test]
    fn a_sheet_fades_with_its_scrim_alone() {
        let mut s = Surface::recorder(100, 80);
        let mut at = |now, open| frame(&mut s, &SHEET, now, Reduce::Off, open);
        at(0, true);
        let half = STANDARD.at(0.5);
        assert_eq!(at(70, true).0, vec![1., half]);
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
