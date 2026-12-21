//! Keeps the theme on the account, as the web's `ClientSettingsSync.tsx`
//! does. A choice shows at once and goes up half a second after the last
//! one. A refusal says nothing: the choice stays on this device and goes
//! with the next one, or at the next sign-in. The account is read once per
//! sign-in; what another device changes meanwhile is not shown here.
//!
//! Only what changed here is written over the account's newest theme. The
//! web sends its whole theme, so there an old tab puts back settings that
//! were changed elsewhere.
use super::*;
use std::collections::VecDeque;
use std::path::PathBuf;
use stellarr_client::chat_ops::appearance::kept::{self, Kept};

/// Long enough that dragging a slider sends one request.
const SAVE_DELAY_MS: u64 = 500;

#[derive(Default)]
pub(super) struct Saving {
    /// What the account holds, as far as this device knows.
    held: Theme,
    /// "Restore defaults" was pressed: every setting goes up, not only the
    /// ones that differ.
    reset: bool,
    /// Something changed since the clock was last read.
    changed: bool,
    due: Option<u64>,
    /// On their way, the oldest first.
    sent: VecDeque<Change>,
    /// This device's copy, whose it is and what it last said.
    file: Option<(PathBuf, String)>,
    written: Option<Kept>,
}

impl ChatScene {
    /// The person's choice: shown at once and saved when they pause.
    pub(super) fn choose_theme(&mut self, theme: Theme) {
        self.apply_theme(theme);
        self.appearance.saving.changed = self.live.is_some();
    }
    /// Every setting at its default. The person's own palette stays.
    pub(super) fn restore_theme(&mut self) {
        let theme = Theme {
            custom: self.appearance.current.custom.clone(),
            ..Default::default()
        };
        self.appearance.saving.reset = self.live.is_some();
        self.choose_theme(theme);
    }
    /// Whether everything the pane sets is as it came. The person's own
    /// palette is kept through a reset, so it does not count.
    pub(super) fn appearance_is_default(&self) -> bool {
        let t = &self.appearance.current;
        // The web writes the palette's own accent out.
        let own = Custom::fork(0).accent;
        let usual = Theme {
            custom: t.custom.clone(),
            accent: t.accent.filter(|accent| *accent == own),
            ..Default::default()
        };
        *t == usual && self.switch_value(Target::Switch("reducedMotion")) != Some(true)
    }
    /// What this device has and the account does not.
    fn unsaved_theme(&self) -> Option<Change> {
        let a = &self.appearance;
        let s = &a.saving;
        (s.reset || a.current != s.held).then(|| Change {
            before: s.held.clone(),
            after: a.current.clone(),
            reset: s.reset,
        })
    }
    /// The change to send now that `now` has come, one at a time.
    pub fn poll_theme(&mut self, now: u64) -> Option<Change> {
        let s = &mut self.appearance.saving;
        if std::mem::take(&mut s.changed) {
            s.due = Some(now + SAVE_DELAY_MS);
        }
        if !s.sent.is_empty() || s.due.is_none_or(|due| now < due) {
            return None;
        }
        self.take_theme_change()
    }
    /// When `poll_theme` has something to do; None while nothing changes.
    pub fn theme_deadline(&self) -> Option<u64> {
        let s = &self.appearance.saving;
        if s.changed {
            Some(0)
        } else {
            s.due.filter(|_| s.sent.is_empty())
        }
    }
    /// What still waits, without the wait: the window hides, the person
    /// signs out or the app closes.
    pub fn flush_theme(&mut self) -> Option<Change> {
        let s = &self.appearance.saving;
        (s.changed || s.due.is_some())
            .then(|| self.take_theme_change())
            .flatten()
    }
    fn take_theme_change(&mut self) -> Option<Change> {
        let change = self.unsaved_theme();
        let s = &mut self.appearance.saving;
        s.changed = false;
        s.due = None;
        if let Some(change) = &change {
            s.reset = false;
            s.sent.push_back(change.clone());
        }
        self.keep_theme();
        change
    }
    /// The change did not leave: it waits as if it was made now.
    pub fn theme_not_sent(&mut self) {
        let s = &mut self.appearance.saving;
        if let Some(change) = s.sent.pop_back() {
            s.reset |= change.reset;
            s.changed = true;
        }
    }
    /// The server's answer to the oldest change on its way.
    pub fn theme_saved(&mut self, saved: bool) {
        let s = &mut self.appearance.saving;
        let Some(change) = s.sent.pop_front() else {
            return;
        };
        if saved {
            s.held = change.over(&s.held);
        } else {
            s.reset |= change.reset;
        }
        self.keep_theme();
    }
    pub fn saving_theme(&self) -> bool {
        !self.appearance.saving.sent.is_empty()
    }
    /// The account's theme, read at sign-in. What this device changed and
    /// the account does not have goes over it and up again.
    pub(crate) fn receive_theme(&mut self, theme: Option<Theme>) {
        // Without an answer the device keeps what it has.
        let Some(theme) = theme else { return };
        let mine = self.unsaved_theme();
        let s = &mut self.appearance.saving;
        s.changed |= mine.is_some() && s.sent.is_empty();
        s.held = theme.clone();
        self.show_theme(mine.map_or(theme.clone(), |c| c.over(&theme)));
        self.keep_theme();
    }
    /// A theme from elsewhere than the pane, which follows it.
    fn show_theme(&mut self, theme: Theme) {
        if theme != self.appearance.current {
            self.apply_theme(theme)
        }
    }
    /// The theme this device kept for the account that signed in, shown
    /// until the account answers.
    pub fn kept_theme(&mut self, path: Option<PathBuf>, account: &str) {
        let Some(path) = path else { return };
        let kept = kept::read(&path, account).unwrap_or_default();
        let s = &mut self.appearance.saving;
        s.held = kept.held.clone();
        s.reset = kept.reset;
        // The account used last colours the next first window, so another
        // one's is written even when it is the same as before.
        let last = kept::last(&path).is_some_and(|(id, _)| id == account);
        s.written = last.then(|| kept.clone());
        s.file = Some((path, account.to_owned()));
        self.show_theme(kept.here);
    }
    /// The theme with its wallpaper and what is on its way, over a change
    /// of server.
    pub fn adopt_theme(&mut self, old: &mut Self) {
        self.images.wallpaper = std::mem::take(&mut old.images.wallpaper);
        self.appearance.saving = std::mem::take(&mut old.appearance.saving);
        self.show_theme(old.appearance.current.clone());
    }
    fn keep_theme(&mut self) {
        let a = &mut self.appearance;
        let s = &mut a.saving;
        let now = Kept {
            held: s.held.clone(),
            here: a.current.clone(),
            reset: s.reset || s.sent.iter().any(|c| c.reset),
        };
        if let Some((path, account)) = &s.file
            && s.written.as_ref() != Some(&now)
            && kept::keep(path, account, &now).is_ok()
        {
            s.written = Some(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::looks::Knob;
    use super::super::tests::scene;
    use super::*;
    use stellarr_client::chat_ops::appearance::Backdrop;

    fn preset(c: &ChatScene) -> usize {
        c.appearance.current.preset
    }
    #[test]
    fn a_run_of_choices_goes_up_once_and_then_nothing_waits() {
        let mut c = scene(1280, 800);
        assert_eq!(c.theme_deadline(), None);
        for (at, knob) in [
            (1000, Knob::Tile(4)),
            (1300, Knob::Size(1)),
            (1700, Knob::Density(true)),
        ] {
            c.looks_action(knob);
            assert!(c.theme_deadline().is_some_and(|due| due <= at));
            assert!(c.poll_theme(at).is_none());
        }
        assert_eq!(c.theme_deadline(), Some(2200));
        assert!(c.poll_theme(2199).is_none());
        let change = c.poll_theme(2200).unwrap();
        assert_eq!(change.after, c.appearance.current);
        assert_eq!(change.before, Theme::default());
        c.theme_saved(true);
        assert_eq!(c.theme_deadline(), None);
        assert!(c.poll_theme(9000).is_none());
        // One taken back before it left needs no request.
        c.looks_action(Knob::Size(0));
        c.looks_action(Knob::Size(1));
        c.poll_theme(9000);
        assert!(c.poll_theme(9500).is_none());
        assert_eq!(c.theme_deadline(), None);
    }
    #[test]
    fn a_choice_made_while_one_is_on_its_way_waits_for_the_answer() {
        let mut c = scene(1280, 800);
        c.looks_action(Knob::Tile(4));
        c.poll_theme(0);
        assert!(c.poll_theme(500).is_some());
        c.looks_action(Knob::Tile(2));
        c.poll_theme(600);
        assert!(c.poll_theme(5000).is_none());
        assert_eq!(c.theme_deadline(), None);
        c.theme_saved(true);
        // The answer to the older one does not put it back.
        assert_eq!(preset(&c), 2);
        let next = c.poll_theme(5000).unwrap();
        assert_eq!((next.before.preset, next.after.preset), (4, 2));
    }
    #[test]
    fn a_refused_choice_stays_and_goes_with_the_next_one() {
        let mut c = scene(1280, 800);
        c.looks_action(Knob::Tile(4));
        c.poll_theme(0);
        assert!(c.poll_theme(500).is_some());
        c.theme_saved(false);
        assert_eq!(preset(&c), 4);
        assert!(c.appearance.error.is_none());
        assert!(c.poll_theme(9000).is_none() && c.theme_deadline().is_none());
        c.looks_action(Knob::Size(1));
        c.poll_theme(9000);
        let change = c.poll_theme(9500).unwrap();
        assert_eq!((change.before.preset, change.after.preset), (0, 4));
        // The network was busy: the same change again after the usual wait.
        c.theme_not_sent();
        c.poll_theme(9600);
        assert_eq!(c.poll_theme(10_100), Some(change));
    }
    #[test]
    fn the_account_answers_under_what_changed_here_meanwhile() {
        let mut c = scene(1280, 800);
        c.looks_action(Knob::Size(1));
        let other = Theme {
            preset: 3,
            compact: true,
            wallpaper: Some(Backdrop::default()),
            ..Default::default()
        };
        c.receive_theme(Some(other.clone()));
        let both = Theme {
            size: 1,
            ..other.clone()
        };
        assert_eq!(c.appearance.current, both);
        c.poll_theme(0);
        let change = c.poll_theme(500).unwrap();
        assert_eq!((change.before, change.after), (other, both));
    }
    #[test]
    fn restoring_the_defaults_sends_every_setting_until_it_is_saved() {
        let mut c = scene(1280, 800);
        // There is nothing to restore yet, and the web writes the palette's
        // own accent out.
        c.receive_theme(Some(Theme {
            accent: Some(0x6f65d1),
            ..Default::default()
        }));
        c.looks_action(Knob::Reset);
        assert_eq!(c.theme_deadline(), None);
        c.looks_action(Knob::Tile(4));
        c.looks_action(Knob::Reset);
        // Refused, it goes with the next choice; then only choices do.
        for (size, reset, saved) in [(0, true, false), (1, true, true), (-1, false, true)] {
            if size != 0 {
                c.looks_action(Knob::Size(size));
            }
            c.poll_theme(0);
            let change = c.poll_theme(500).unwrap();
            assert_eq!((change.after.size, change.reset), (size, reset));
            c.theme_saved(saved);
        }
    }
    #[test]
    fn a_choice_that_never_left_goes_up_at_the_next_start() {
        let dir = std::env::temp_dir().join(stellarr_client::new_message_id());
        let path = dir.join("appearance.json");
        let start = || {
            let mut c = scene(1280, 800);
            c.kept_theme(Some(path.clone()), "ada");
            c
        };
        let mut c = start();
        c.looks_action(Knob::Tile(4));
        // The app closes at once, and the server cannot be reached.
        assert!(c.flush_theme().is_some());
        let mut c = start();
        assert_eq!(preset(&c), 4);
        let elsewhere = Theme {
            compact: true,
            ..Default::default()
        };
        c.receive_theme(Some(elsewhere));
        assert!(preset(&c) == 4 && c.appearance.current.compact);
        c.poll_theme(0);
        assert!(c.poll_theme(500).is_some());
        c.theme_saved(true);
        // Saved: the account has the last word from here on.
        let mut c = start();
        assert_eq!(preset(&c), 4);
        c.receive_theme(Some(Theme::default()));
        assert_eq!(preset(&c), 0);
        assert_eq!(c.theme_deadline(), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn the_account_used_last_colours_the_next_window() {
        let dir = std::env::temp_dir().join(stellarr_client::new_message_id());
        let path = dir.join("appearance.json");
        // Coming back counts, though nothing about the theme changed.
        for (account, preset) in [("ada", 1), ("bo", 2), ("ada", 1)] {
            let mut c = scene(1280, 800);
            c.kept_theme(Some(path.clone()), account);
            let theme = Theme {
                preset,
                ..Default::default()
            };
            c.receive_theme(Some(theme.clone()));
            assert_eq!(kept::last(&path), Some((account.into(), theme)));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn a_change_of_server_keeps_the_theme_and_what_is_on_its_way() {
        let mut old = scene(1280, 800);
        old.looks_action(Knob::Tile(4));
        old.poll_theme(0);
        assert!(old.poll_theme(500).is_some());
        let mut c = scene(1280, 800);
        c.adopt_theme(&mut old);
        assert!(preset(&c) == 4 && c.saving_theme());
        c.theme_saved(true);
        assert!(c.flush_theme().is_none() && c.theme_deadline().is_none());
    }
}
