//! How the call's connection does, judged as the web's
//! `AdaptiveBitrateController` judges it.

/// The link's tier, by the web's thresholds: the worse of round trip and loss wins.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Quality {
    #[default]
    Unknown,
    Good,
    Fair,
    Poor,
}
impl Quality {
    fn of((rtt, loss): (f32, f32)) -> Self {
        if loss >= 0.08 || rtt >= 300. {
            Self::Poor
        } else if loss >= 0.02 || rtt >= 150. {
            Self::Fair
        } else {
            Self::Good
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Link {
    /// The last round trip in milliseconds and loss fraction, as measured.
    last: Option<(f32, f32)>,
    smooth: Option<(f32, f32)>,
    tier: Quality,
    /// The tier the latest readings point at, and how many in a row have.
    next: (Quality, u8),
}
impl Link {
    pub fn observe(&mut self, rtt: Option<u32>, loss: f32) {
        let rtt = match (rtt, self.last) {
            (Some(ms), _) => ms as f32,
            (None, Some((ms, _))) => ms,
            // Nothing to tell before the first round trip.
            (None, None) => return,
        };
        let now = (rtt, loss.clamp(0., 1.));
        self.last = Some(now);
        let smooth = self
            .smooth
            .map_or(now, |(r, l)| (r + (now.0 - r) * 0.3, l + (now.1 - l) * 0.3));
        self.smooth = Some(smooth);
        let seen = Quality::of(smooth);
        if seen == self.tier || seen != self.next.0 {
            self.next = (seen, 0);
        }
        if seen == self.tier {
            return;
        }
        self.next.1 += 1;
        // Trouble is believed quickly; recovery has to earn it.
        if self.next.1 >= if seen > self.tier { 2 } else { 5 } {
            (self.tier, self.next.1) = (seen, 0);
        }
    }
    /// The confirmed tier; until one is, what the last reading says.
    pub fn quality(&self) -> Quality {
        match self.tier {
            Quality::Unknown => self.last.map_or(Quality::Unknown, Quality::of),
            tier => tier,
        }
    }
    /// The tier the readings have confirmed, which is all that a voice's rate
    /// follows; nothing before the first.
    pub fn confirmed(&self) -> Quality {
        self.tier
    }
    pub fn reading(&self) -> Option<(f32, f32)> {
        self.last
    }
}

#[test]
fn trouble_is_believed_at_the_second_reading_and_recovery_at_the_fifth() {
    let mut link = Link::default();
    link.observe(None, 0.5);
    assert_eq!((link.quality(), link.reading()), (Quality::Unknown, None));
    // The first readings are told at once.
    link.observe(Some(40), 0.);
    assert_eq!(link.quality(), Quality::Good);
    link.observe(Some(40), 0.);
    // One bad reading changes the number, not yet the word.
    link.observe(Some(2000), 0.);
    assert_eq!(link.quality(), Quality::Good);
    assert_eq!(link.reading(), Some((2000., 0.)));
    link.observe(None, 0.);
    assert_eq!(link.quality(), Quality::Poor);
    let mut good = 0;
    while link.quality() != Quality::Good {
        link.observe(Some(10), 0.);
        good += 1;
        assert!(good < 40);
    }
    // Smoothing first has to bring the reading down, then five confirm it.
    assert!(good > 5, "{good}");
}
