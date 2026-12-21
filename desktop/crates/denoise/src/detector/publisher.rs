//! When a frame's reading is worth posting (messages.ts, `VadPublisher`): a
//! speaking flip at once, level changes in eighths at most every 100 ms.

/// Level steps the meter draws.
const LEVEL_STEPS: f64 = 8.0;
/// Ten 10 ms frames between level posts.
const MIN_FRAMES_BETWEEN_LEVEL_POSTS: u32 = 10;

/// What the detector posts: speaking or not, and the level in eighths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Post {
    pub speaking: bool,
    pub eighths: u8,
}

pub(super) struct Publisher {
    publish_silent_levels: bool,
    last_speaking: bool,
    last_level_step: i32,
    frames_since_post: u32,
}

impl Publisher {
    pub fn new(publish_silent_levels: bool) -> Self {
        Self {
            publish_silent_levels,
            last_speaking: false,
            last_level_step: -1,
            frames_since_post: 0,
        }
    }

    pub fn reset(&mut self) {
        self.last_speaking = false;
        self.last_level_step = -1;
        self.frames_since_post = 0;
    }

    pub fn consider(&mut self, speaking: bool, level: f64) -> Option<Post> {
        self.frames_since_post += 1;
        let step = super::js_round(super::clamp(level, 0.0, 1.0) * LEVEL_STEPS) as i32;
        let speaking_changed = speaking != self.last_speaking;
        let level_changed = (self.publish_silent_levels || speaking)
            && step != self.last_level_step
            && self.frames_since_post >= MIN_FRAMES_BETWEEN_LEVEL_POSTS;
        if !speaking_changed && !level_changed {
            return None;
        }
        self.last_speaking = speaking;
        // A silent strip still gets one explicit zero on release.
        self.last_level_step = if speaking || self.publish_silent_levels {
            step
        } else {
            0
        };
        self.frames_since_post = 0;
        Some(Post {
            speaking,
            eighths: self.last_level_step as u8,
        })
    }
}
