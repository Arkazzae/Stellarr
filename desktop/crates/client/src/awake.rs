//! Keeps the computer and its display on while Chrome would for the web
//! client. The computer stays on while a call's connection is up
//! (webrtc_internals.cc) and while something is heard
//! (media_web_contents_observer.cc). The display stays on for a video that
//! somebody may be watching (video_wake_lock.cc).
#[cfg_attr(windows, path = "awake/windows.rs")]
#[cfg_attr(target_os = "linux", path = "awake/linux.rs")]
#[cfg_attr(not(any(windows, target_os = "linux")), path = "awake/other.rs")]
mod system;

use crate::tr;

/// How much of a video is to be in sight, and how much of its window it is
/// to fill, for a silent one to count as watched.
const IN_SIGHT: f32 = 0.75;
const LARGE: f32 = 0.2;

/// A video that plays, and how it can be seen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Video {
    /// Its window shows: neither covered nor minimized.
    pub visible: bool,
    /// A camera or a shared screen, which may be small and still matter.
    pub live: bool,
    /// It has a sound, and the sound is not turned down to nothing.
    pub heard: bool,
    /// It has a small window of its own, over the others.
    pub pinned: bool,
    /// The part of it that is not scrolled away, from 0 to 1.
    pub in_sight: f32,
    /// The part of its window that it fills, from 0 to 1.
    pub fills: f32,
}
impl Video {
    fn watched(self) -> bool {
        let looked_at = self.in_sight > IN_SIGHT && self.fills > LARGE;
        self.pinned || self.visible && (self.live || self.heard || looked_at)
    }
}

/// What has to stay on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Need {
    pub computer: bool,
    pub display: bool,
}
impl Need {
    /// `connected` is a call whose connection is up, `heard` any sound of a
    /// message. Neither needs a window that shows.
    pub fn of(connected: bool, heard: bool, videos: impl IntoIterator<Item = Video>) -> Self {
        Self {
            computer: connected || heard,
            display: videos.into_iter().any(Video::watched),
        }
    }
}

/// What is asked of the system for now. Dropping it lets go of everything.
#[derive(Default)]
pub struct Awake {
    computer: Option<system::Guard>,
    display: Option<system::Guard>,
    need: Need,
}
impl Awake {
    /// Asks the system for what is newly needed and lets go of what no longer
    /// is. A system that refuses is asked again only for the next need.
    pub fn keep(&mut self, need: Need) {
        let was = std::mem::replace(&mut self.need, need);
        for (held, was, needed, what) in [
            (
                &mut self.computer,
                was.computer,
                need.computer,
                What::Computer,
            ),
            (&mut self.display, was.display, need.display, What::Display),
        ] {
            if was != needed {
                *held = needed.then(|| system::Guard::hold(what)).flatten();
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    Computer,
    Display,
}
impl What {
    /// What a system says when a person asks it what keeps it awake.
    #[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
    fn reason(self) -> &'static str {
        match self {
            Self::Computer => tr!("Rozmowa lub dźwięk", "Call or sound", "Gespräch oder Ton"),
            Self::Display => tr!("Obraz wideo", "Video", "Video"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEEN: Video = Video {
        visible: true,
        live: false,
        heard: false,
        pinned: false,
        in_sight: 1.,
        fills: 0.5,
    };

    #[test]
    fn a_video_counts_as_watched_when_it_would_in_chrome() {
        let small = Video { fills: 0.2, ..SEEN };
        let scrolled = Video {
            in_sight: 0.75,
            ..SEEN
        };
        let away = Video {
            visible: false,
            live: true,
            heard: true,
            ..SEEN
        };
        for (video, watched) in [
            (SEEN, true),
            // A silent video is to be large and in sight.
            (small, false),
            (scrolled, false),
            // Its sound, or its being live, makes up for both.
            (
                Video {
                    heard: true,
                    ..small
                },
                true,
            ),
            (
                Video {
                    heard: true,
                    ..scrolled
                },
                true,
            ),
            (
                Video {
                    live: true,
                    ..small
                },
                true,
            ),
            (
                Video {
                    live: true,
                    ..scrolled
                },
                true,
            ),
            // None of it does in a window nobody sees, but a window over the
            // others is seen.
            (away, false),
            (
                Video {
                    pinned: true,
                    ..away
                },
                true,
            ),
        ] {
            assert_eq!(video.watched(), watched, "{video:?}");
        }
    }

    #[test]
    fn the_computer_stays_on_for_what_is_heard_and_the_display_for_what_is_seen() {
        let hidden = Video {
            visible: false,
            live: true,
            ..SEEN
        };
        let need = |computer, display| Need { computer, display };
        assert_eq!(Need::of(false, false, []), Need::default());
        assert_eq!(Need::of(true, false, []), need(true, false));
        assert_eq!(Need::of(false, true, []), need(true, false));
        assert_eq!(Need::of(true, false, [hidden]), need(true, false));
        assert_eq!(Need::of(true, false, [hidden, SEEN]), need(true, true));
        assert_eq!(Need::of(false, false, [SEEN]), need(false, true));
    }
}
