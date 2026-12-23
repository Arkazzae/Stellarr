//! The version's rows on the Advanced pane: the one that runs and how far a
//! new one is, with the one button that fits, and whether the app looks for
//! new ones by itself.
use super::pane::{Item, Target};
use super::rows::{LABEL, Rows, SENTENCE, px};
use super::*;
use crate::updates::words;
use stellarr_client::chat_ops::agenda::clock::{self, Timestamp};
use stellarr_updater::Step;

impl ChatScene {
    /// The first of the app's rows, under its version's name.
    pub(super) fn version_rows(&self, rows: &mut Rows, version: &str) {
        let Some(status) = self.updates_shown() else {
            rows.form(&[(version, LABEL)], None, false);
            return;
        };
        let state = words::state(status, Timestamp::now(), &clock::zone());
        let failed = matches!(status.step, Step::Failed(..));
        let how = if failed { SENTENCE.tint(RED) } else { SENTENCE };
        let label = words::button(status);
        let end = (sheet_button(label), px(rows.tall(32) as i32));
        let copy = [(version, LABEL), (state.as_str(), how)];
        if let Some(seat) = rows.form(&copy, Some(end), true) {
            rows.control(seat, Target::Update, label)
        }
        rows.rule();
        let (title, detail) = words::automatic();
        rows.switch(Target::Automatic, title, detail, None);
    }
    /// The rows are on screen.
    pub(crate) fn version_shown(&self) -> bool {
        self.appearance.open && self.appearance.page == Page::Advanced
    }
    /// Opens the settings on these rows, with the keyboard on the button.
    pub(crate) fn open_version_settings(&mut self) {
        self.open_settings(Some(Page::Advanced));
        let layout = self.settings_layout();
        let button = |i: &&Item| i.target == Target::Update;
        if let Some(button) = layout.items.iter().find(button) {
            self.appearance.scroll = layout.bring(button.rect);
            self.appearance.focus = Some(Target::Update);
        }
    }
}

#[cfg(test)]
impl ChatScene {
    /// The button stands whole inside the pane, wide enough for its words.
    pub(crate) fn version_button_fits(&self) {
        let layout = self.settings_layout();
        let items = &layout.items;
        let button = items.iter().find(|i| i.target == Target::Update).unwrap();
        let (r, body) = (button.rect, layout.body);
        assert!(r.x >= body.x && r.x + r.width as i32 <= body.x + body.width as i32);
        assert!(width(button.label, 14) < r.width, "{}", button.label);
    }
}
