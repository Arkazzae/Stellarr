//! How dialogs come and go, after the web's `Modal`: the scrim fades with
//! everything on it while the card fades and rises in its place, and a
//! closed one goes the same way back before it is gone.
use stellarr_ui::motion::{BASE, Pose, SLOW, Timing};
use stellarr_ui::paint::{Color, Rect, Surface};

/// The transitions of one of the web's dialog wrappers.
pub(crate) struct Entrance {
    /// `opacity` of the wrapper, scrim and card together.
    pub scrim: Timing,
    /// `opacity` of the card.
    pub fade: Timing,
    /// `transform` of the card.
    pub rise: Timing,
    /// `translateY` and `scale` of the closed card.
    pub closed: (f32, f32),
    /// `exitMs`: how long a closed dialog stays to leave.
    pub exit: u32,
}

/// `ConfirmDialog`, the question card.
pub(crate) const QUESTION: Entrance = Entrance {
    scrim: BASE,
    fade: BASE,
    rise: SLOW,
    closed: (8., 0.99),
    exit: 200,
};

/// Draws the dialog `name` over the window while `shown` says what it
/// shows, and while it leaves once that is None, with what it showed last.
/// Ask every frame, open or not. `card` is its box, and `paint` draws the
/// card alone. Events, focus and a screen reader go by the scene's own
/// state, in which a closed dialog is gone at once.
pub(crate) fn show<T: Clone + Send + Sync + 'static>(
    s: &mut Surface,
    name: &str,
    how: &Entrance,
    scrim: Color,
    shown: Option<T>,
    card: impl FnOnce(&T) -> Rect,
    paint: impl FnOnce(&mut Surface, &T),
) {
    let Some((shown, open)) = s.linger("dialog", name, shown, how.exit) else {
        return;
    };
    let (there, away) = if open { (1., 0.) } else { (0., 1.) };
    let whole = s.ease_in("dialog scrim", name, 0., there, how.scrim);
    let fade = s.ease_in("dialog fade", name, 0., there, how.fade);
    let away = s.ease_in("dialog rise", name, 1., away, how.rise);
    let (y, scale) = how.closed;
    let pose = Pose::faded(fade)
        .moved(0., y * away)
        .scaled(1. - (1. - scale) * away);
    let window = Rect::new(0, 0, s.width(), s.height());
    s.group(Pose::faded(whole), window, |s| {
        s.fill(window, scrim);
        s.group(pose, card(&shown), |s| paint(s, &shown));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_ui::motion::{Reduce, STANDARD};

    const CARD: Rect = Rect::new(20, 20, 60, 40);

    /// The opacity of the scrim's group and of the card's in a frame at
    /// `now`, and when the window needs its next one. None is at rest.
    fn frame(
        s: &mut Surface,
        now: u64,
        reduce: Reduce,
        open: bool,
    ) -> (Vec<f32>, bool, Option<u64>) {
        s.frame(now, reduce);
        s.reset();
        let red = Color::rgb(255, 0, 0);
        let shown = open.then_some(CARD);
        let scrim = Color::rgba(0, 0, 0, 150);
        show(
            s,
            "test",
            &QUESTION,
            scrim,
            shown,
            |r| *r,
            |s, r| s.fill(*r, red),
        );
        let groups = s.layers().iter().map(|l| l.opacity).collect();
        (groups, !s.commands().is_empty(), s.next_frame())
    }

    #[test]
    fn a_question_comes_and_goes_as_on_the_web() {
        let mut s = Surface::recorder(100, 80);
        let mut at = |now, open| frame(&mut s, now, Reduce::Off, open);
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
        assert_eq!(at(2070, false).0, vec![1. - half; 2]);
        assert_eq!(at(2140, false), (vec![], false, Some(2140)));
        assert_eq!(at(2200, false), (vec![], false, None));
    }

    #[test]
    fn closed_half_way_in_it_turns_round_where_it_is() {
        let mut s = Surface::recorder(100, 80);
        let mut at = |now, open| frame(&mut s, now, Reduce::Off, open).0;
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
    fn reduced_motion_opens_and_closes_at_once() {
        let mut s = Surface::recorder(100, 80);
        let mut at = |now, open| frame(&mut s, now, Reduce::Setting, open);
        assert_eq!(at(0, true), (vec![], true, None));
        let (groups, drawn, _) = at(10, false);
        assert!(groups.is_empty() && !drawn);
    }
}
