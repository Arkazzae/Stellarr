//! The waveforms of the sounds near the view, asked for before anyone
//! presses play, as the web measures a sound when its card appears. A
//! conversation asks for nothing: its files are fetched on a press.
use super::*;
use std::collections::HashMap;
use stellarr_client::{
    images::Wants,
    media::{MAX_WAVE, Wave},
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

impl ChatScene {
    pub fn sound_wants(&mut self, wants: Wants) {
        let waves = &mut self.clips.waves;
        // A new connection may read what the last one could not.
        waves.kept.retain(|_, wave| wave.is_some());
        waves.asked.clear();
        waves.wants = Some(wants);
    }
    pub fn wave(&mut self, file: String, wave: Option<Wave>) {
        self.clips.waves.kept.insert(file, wave);
    }
    /// The sounds near the view whose shape no player has yet.
    fn sounds_unmeasured(&self) -> Vec<&Attachment> {
        if self.social.open || self.rooms.is_empty() {
            return vec![];
        }
        let room = self.room();
        let view = room.timeline.visible();
        let near = view.start.saturating_sub(AHEAD)..(view.end + AHEAD).min(room.messages.len());
        let rows = room.messages[near].iter();
        rows.chain(self.panel.visible_thread_rows())
            .filter(|row| !row.outgoing())
            .filter_map(Row::wire)
            .flat_map(|m| &m.attachments)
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
                None => missing.push(f.id.clone()),
            }
        }
        let (room, any) = (self.active, !came.is_empty());
        for (f, wave) in came {
            self.clip_player(&f, room).clip.learn(wave);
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
