//! The waveforms of the sounds near the view, asked for before anyone
//! presses play, as the web measures a sound when its card appears.
use super::*;
use std::collections::HashMap;
use stellarr_client::{
    images::Wants,
    media::{MAX_WAVE, Wave},
    social::SEALED,
};

/// Rows over and under the view whose sounds are measured ahead.
const AHEAD: usize = 8;

#[derive(Default)]
pub(super) struct Waves {
    wants: Option<Wants>,
    asked: Vec<String>,
    /// By the file's id; none of a sound that cannot be measured.
    kept: HashMap<String, Option<Wave>>,
}

impl Waves {
    /// Lets go of the sounds that `stays` says no to.
    pub(super) fn keep(&mut self, stays: impl Fn(&str) -> bool) {
        self.kept.retain(|id, _| stays(id));
        let asked = self.asked.len();
        self.asked.retain(|id| stays(id));
        if self.asked.len() < asked
            && let Some(wants) = &self.wants
        {
            wants.set(self.asked.clone());
        }
    }
}

impl ChatScene {
    pub fn sound_wants(&mut self, wants: Wants) {
        let waves = &mut self.clips.waves;
        // A new connection may read what the last one could not.
        waves.kept.retain(|_, wave| wave.is_some());
        waves.asked.clear();
        waves.wants = Some(wants);
    }
    pub fn wave(&mut self, file: String, wave: Option<Wave>) {
        let waves = &mut self.clips.waves;
        // It was on its way when its conversation closed.
        if file.starts_with(SEALED) && !waves.asked.contains(&file) {
            return;
        }
        waves.kept.insert(file, wave);
    }
    /// The sounds near the view whose shape no player has yet.
    fn sounds_unmeasured(&self) -> Vec<&Attachment> {
        let private = self.social.open;
        let shown = if private {
            self.social.talk_rows()
        } else {
            let room = self.rooms.get(self.active);
            room.map(|room| (room.messages.as_slice(), &room.timeline))
        };
        let Some((messages, timeline)) = shown else {
            return vec![];
        };
        let view = timeline.visible();
        let near = view.start.saturating_sub(AHEAD)..(view.end + AHEAD).min(messages.len());
        let thread = (!private).then(|| self.panel.visible_thread_rows());
        messages[near]
            .iter()
            .chain(thread.into_iter().flatten())
            .filter(|row| !row.outgoing())
            .flat_map(Row::files)
            .chain(self.sounds_beside(100 * AHEAD as i32))
            .filter(|f| f.size <= MAX_WAVE && plays(f) == Some(Kind::Sound))
            .filter(|f| self.clip(&f.id).is_none_or(|c| c.peaks.is_none()))
            .collect()
    }
    /// Gives the players near the view the waveforms that came and asks for
    /// the rest. True when one was given.
    pub(super) fn tick_waves(&mut self) -> bool {
        let (mut came, mut missing) = (vec![], vec![]);
        for f in self.sounds_unmeasured() {
            match self.clips.waves.kept.get(&f.id) {
                Some(Some(wave)) => came.push((f.clone(), wave.clone())),
                Some(None) => {}
                // The panel lists what the channel shows as well.
                None if missing.contains(&f.id) => {}
                None => missing.push(f.id.clone()),
            }
        }
        let any = !came.is_empty();
        for (f, wave) in came {
            self.clip_player(&f).clip.learn(wave);
        }
        let waves = &mut self.clips.waves;
        if waves.asked != missing
            && let Some(wants) = &waves.wants
        {
            wants.set(missing.clone());
            waves.asked = missing;
        }
        any
    }
}
