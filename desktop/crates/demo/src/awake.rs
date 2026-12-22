//! What in the app keeps the computer and its display on, as the same things
//! on the web's page do in Chrome.
use super::*;
use stellarr_client::awake::{Need, Video};

impl ChatScene {
    /// Tells the pages whether the main window shows, as a browser tells a
    /// page of its tab. An engine keeps the display on for a video that
    /// plays in a page it takes to be seen.
    pub fn window_seen(&mut self, seen: bool) {
        self.activities_seen(seen);
        self.players_seen(seen);
    }
    /// Whether a page of an activity or a player is open.
    pub fn pages_open(&self) -> bool {
        self.activity_runs() || self.player_runs()
    }
    /// What has to stay on, given whether the main window and the stage's own
    /// one show. Pages of an activity or a player see to it themselves, being
    /// in a browser's engine.
    pub fn awake(&self, main: bool, popout: bool) -> Need {
        let voice = self.voice.as_ref();
        let live = |visible: bool| Video {
            visible,
            live: true,
            ..Video::default()
        };
        let stage = if self.popped() { popout } else { main };
        let pinned = Video {
            pinned: true,
            ..live(false)
        };
        let calls = voice.into_iter().flat_map(|v| {
            [
                v.pictured().then(|| live(stage)),
                v.pinned_pictured().then_some(pinned),
                v.camera_checked().then(|| live(main)),
            ]
        });
        Need::of(
            voice.is_some_and(|v| v.stands()),
            self.clip_heard(),
            calls.flatten().chain(self.clip_videos(main)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::voice::Update;

    const CALL: Need = Need {
        computer: true,
        display: false,
    };
    const WATCHED: Need = Need {
        computer: true,
        display: true,
    };

    #[test]
    fn a_call_holds_the_computer_and_its_pictures_the_display() {
        let mut c = ChatScene::call_fixture(1280, 800, 3, false, false);
        c.stage_visibility(false, 1.);
        assert_eq!(c.awake(true, false), WATCHED);
        // Covered, only the call goes on.
        c.stage_visibility(true, 1.);
        assert_eq!(c.awake(false, false), CALL);
        c.stage_visibility(false, 1.);
        // So it does in another channel.
        c.leave_call_view();
        c.stage_visibility(false, 1.);
        assert_eq!(c.awake(true, false), CALL);
        // The connection breaks, and the computer may sleep until it is back.
        let mut unsteady = |broken| {
            let v = c.voice.as_mut().unwrap();
            v.update(Update::Unsteady(1, broken));
            c.awake(true, false)
        };
        assert_eq!(unsteady(true), Need::default());
        assert_eq!(unsteady(false), CALL);
        c.voice.as_mut().unwrap().select(None);
        assert_eq!(c.awake(true, false), Need::default());
    }

    #[test]
    fn the_stage_is_watched_in_the_window_it_is_in() {
        let mut c = ChatScene::call_fixture(1280, 800, 3, true, false);
        c.popout_visibility(false, 1.);
        assert_eq!(c.awake(false, true), WATCHED);
        assert_eq!(c.awake(true, false), CALL);
        // A screen over the other windows is watched whatever shows.
        let mut c = ChatScene::call_fixture(1280, 800, 3, false, true);
        c.stage_visibility(true, 1.);
        assert_eq!(c.awake(false, false), WATCHED);
        c.pip_closed();
        assert_eq!(c.awake(false, false), CALL);
    }
}
