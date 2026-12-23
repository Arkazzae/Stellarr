//! A message's file on its way into the downloads folder, shown where it was
//! asked for: its button fills while the bytes come in and gives the file up
//! when pressed again, wears a check mark for a while, and after a failure
//! offers another try beside the reason. The web leaves all of this to the
//! browser.
use super::*;
use crate::controls::Place;
use std::{collections::HashMap, hash::Hash};
use stellarr_client::chat_ops::{Attachment, saves::Step};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{BASE, FAST, Pose};

/// How long a saved file keeps its check mark, in milliseconds.
const SHOWN: u64 = 4000;

/// How the saving of one file stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Save {
    /// The share of the file that is in, 0 to 1.
    Running(f32),
    /// Given up, which the worker has yet to hear. It shows as at rest.
    Stopped,
    /// In the folder; the mark goes at this time.
    Saved(u64),
    /// Why it is not, until another try.
    Failed(&'static str),
}

/// The files saved from here, by their ids, so that a file reads the same
/// wherever it shows.
#[derive(Default)]
pub(crate) struct Saves(HashMap<String, Save>);

pub(crate) fn saved_words() -> &'static str {
    tr!(
        "Zapisano w folderze Pobrane",
        "Saved to Downloads",
        "Im Download-Ordner gespeichert"
    )
}

pub(crate) fn stop_words() -> &'static str {
    tr!("Anuluj pobieranie", "Cancel download", "Download abbrechen")
}

impl Saves {
    /// How the saving of `file` stands; none when it is at rest.
    fn of(&self, file: &str) -> Option<Save> {
        let save = self.0.get(file).copied();
        save.filter(|save| *save != Save::Stopped)
    }
    pub(crate) fn running(&self, file: &str) -> bool {
        matches!(self.of(file), Some(Save::Running(_)))
    }
}

impl ChatScene {
    /// How the saving of `file` stands; none when it is at rest.
    pub(crate) fn save_of(&self, file: &str) -> Option<Save> {
        self.entries.saves.of(file)
    }
    pub(crate) fn save_runs(&self, file: &str) -> bool {
        self.entries.saves.running(file)
    }
    /// Saves `file` of `message` to the downloads folder, or gives it up when
    /// it is on its way.
    pub(crate) fn start_save(&mut self, message: &str, file: &str) {
        // The server finds a file by its message, which it has yet to get.
        let unsent = crate::outgoing::is_outgoing(message);
        if !unsent && self.save_begins(file) {
            let op = Op::Download(message.into(), file.into());
            self.action = Some(Action::Chat(self.active, op));
        }
    }
    /// Saves the file of a private message that `op` names, or gives it up.
    pub(crate) fn save_private(&mut self, op: stellarr_client::social::Op) {
        if op.saves().is_some_and(|file| self.save_begins(&file)) {
            self.action = Some(Action::Social(op));
        }
    }
    /// Marks `file` as on its way. One that already is, is given up instead,
    /// except by the second of two quick presses.
    fn save_begins(&mut self, file: &str) -> bool {
        if self.save_runs(file) {
            if !self.clicks.again() {
                self.stop_save(file)
            }
            return false;
        }
        let saves = &mut self.entries.saves.0;
        saves.insert(file.into(), Save::Running(0.));
        true
    }
    /// Gives up the saving of `file`. Its button rests at once.
    pub(crate) fn stop_save(&mut self, file: &str) {
        if self.save_runs(file) {
            let saves = &mut self.entries.saves.0;
            saves.insert(file.into(), Save::Stopped);
            self.action = Some(Action::StopSave(file.into()));
        }
    }
    /// The worker's word on a file being saved, whatever channel is open by
    /// then.
    pub fn saving(&mut self, file: &str, step: Step, now: u64) {
        let saves = &mut self.entries.saves.0;
        let stopped = saves.get(file) == Some(&Save::Stopped);
        let save = match (step, stopped) {
            // What the worker said before it heard, or of a save that began
            // again since.
            (Step::Got { .. }, true) | (Step::Stopped, false) => return,
            (Step::Stopped | Step::Failed(_), true) => {
                saves.remove(file);
                return;
            }
            (Step::Got { got, size }, false) => {
                Save::Running((got as f32 / size.max(1) as f32).min(1.))
            }
            // It may be in the folder before the worker hears.
            (Step::Saved(_), _) => Save::Saved(now + SHOWN),
            (Step::Failed(reason), false) => Save::Failed(language::worker_message(reason)),
        };
        saves.insert(file.into(), save);
    }
    /// Takes the check marks off whose time is up; true when there were any.
    pub(crate) fn saves_tick(&mut self, now: u64) -> bool {
        let saves = &mut self.entries.saves.0;
        let had = saves.len();
        saves.retain(|_, save| !matches!(save, Save::Saved(until) if *until <= now));
        saves.len() < had
    }
    pub(crate) fn saves_deadline(&self) -> Option<u64> {
        let saves = self.entries.saves.0.values();
        let marks = saves.filter_map(|save| match save {
            Save::Saved(until) => Some(*until),
            _ => None,
        });
        marks.min()
    }
    /// What the download button of `file`, called `name`, is called now.
    pub(crate) fn save_name(&self, file: &str, name: &str) -> String {
        match self.save_of(file) {
            Some(Save::Failed(_)) => tr_fmt!(
                "Ponów pobieranie: {name}",
                "Download again: {name}",
                "Erneut herunterladen: {name}"
            ),
            Some(Save::Running(_)) => format!("{}: {name}", stop_words()),
            _ => clips::download_label(name),
        }
    }
    /// How the saving of `file` stands, on the node of its button.
    pub(crate) fn save_node(&self, node: &mut accesskit::Node, file: &str) {
        match self.save_of(file) {
            Some(Save::Running(_)) => node.set_busy(),
            Some(Save::Saved(_)) => node.set_description(saved_words()),
            Some(Save::Failed(reason)) => node.set_description(reason),
            Some(Save::Stopped) | None => {}
        }
    }
    /// What a reader is told as it comes: that a file is in the folder, and
    /// why one is not.
    pub(crate) fn saves_told(&self) -> (&'static str, &'static str) {
        let mut told = ("", "");
        for save in self.entries.saves.0.values() {
            match save {
                Save::Running(_) | Save::Stopped => {}
                Save::Saved(_) => told.0 = saved_words(),
                Save::Failed(reason) => told.1 = reason,
            }
        }
        told
    }
    /// The download button of `file`, whose card is `r`.
    fn save_button(&self, file: &Attachment, r: Rect) -> Option<Rect> {
        let picture = parts::is_picture(file) && !parts::sealed(file);
        if !picture && plays(file).is_none() {
            return Some(cards::download_button(r, self.shell.coarse));
        }
        let mut parts = self.clip_parts(file, r).into_iter();
        let (_, r) = parts.find(|(part, _)| *part == ClipPart::Download)?;
        Some(r)
    }
    /// The download button under the pointer or the keyboard, with its file.
    fn save_spot(&self) -> Option<(Rect, &str)> {
        if !self.social.open
            && let Some((file, r)) = self.thread_file_at()
        {
            let (x, y) = self.panel.pointed()?;
            let button = self.save_button(file, r)?;
            return button.contains(x, y).then_some((button, &file.id));
        }
        if !self.social.open
            && let Some(spot) = self.sound_save_spot()
        {
            return Some(spot);
        }
        let at = if self.social.open {
            self.private_control()
        } else {
            let keyed = self.focus.focused.filter(|_| self.keyboard_led());
            keyed.or(self.focus.hovered)
        };
        let (Control::Fetch(i, n) | Control::Clip(i, n, ClipPart::Download)) = at? else {
            return None;
        };
        let file = self.front().messages.get(i)?.files().get(n)?;
        let (_, r) = self.placed_files(i).find(|(k, _)| *k == n)?;
        Some((self.save_button(file, r)?, &file.id))
    }
    /// The note on a check mark, which says where the file went, and on a
    /// file on its way, which says what a press does.
    pub(crate) fn paint_save_note(&self, s: &mut Surface) {
        if !self.social.open && self.overlay() || self.tools.is_open() {
            return;
        }
        let Some((r, file)) = self.save_spot() else {
            return;
        };
        let words = match self.save_of(file) {
            Some(Save::Running(_)) => stop_words(),
            Some(Save::Saved(_)) => saved_words(),
            _ => return,
        };
        let shown = s.ease_in("save note", file, 0., 1., FAST.after(300));
        if shown > 0. {
            let window = (self.geometry.w, self.geometry.h);
            let all = Rect::new(0, 0, window.0, window.1);
            s.group(Pose::faded(shown), all, |s| {
                self.kit(Place::Room, ROOM).tip(s, r, words, window)
            });
        }
    }
    /// What a press on `file` does while it is on its way, and how far that
    /// is, for a button that is words alone.
    pub(super) fn stop_label(&self, file: &str) -> Option<String> {
        let Some(Save::Running(share)) = self.save_of(file) else {
            return None;
        };
        Some(format!("{} ({}%)", stop_words(), (share * 100.) as u32))
    }
    /// The state of `file` in words, for a place without a button of its
    /// own, and their colour.
    pub(crate) fn save_words(&self, file: &str) -> Option<(String, Color)> {
        Some(match self.save_of(file)? {
            Save::Running(share) => {
                let percent = (share * 100.) as u32;
                let words = tr_fmt!(
                    "Pobieranie: {percent}%",
                    "Downloading: {percent}%",
                    "Wird heruntergeladen: {percent} %"
                );
                (words, DIM)
            }
            Save::Stopped => return None,
            Save::Saved(_) => (saved_words().into(), MINT),
            Save::Failed(reason) => (reason.into(), RED),
        })
    }
    /// The sign on the download button `r` of `file`, `size` wide: the
    /// arrow, over a line that fills while the file comes in, the check mark
    /// or the sign of another try. A press gives up a file on its way, which
    /// a cross says as soon as the button is `lit`, and to a finger always.
    pub(super) fn save_mark(
        &self,
        s: &mut Surface,
        file: &str,
        id: impl Hash,
        r: Rect,
        size: u32,
        (lit, ink): (bool, Color),
    ) {
        let save = self.save_of(file);
        let (name, ink) = match save {
            None | Some(Save::Stopped) => ("download", ink),
            Some(Save::Running(_)) if lit || self.shell.coarse => ("x", ink),
            Some(Save::Running(_)) => ("download", DIM),
            Some(Save::Saved(_)) => ("tick", MINT),
            Some(Save::Failed(_)) => ("refresh", ink),
        };
        // Half a pixel goes down and to the right, as in the browser.
        let at = (r.width as i32 - size as i32 + 1) / 2;
        icon(s, name, r.x + at, r.y + at, size, ink);
        let Some(Save::Running(share)) = save else {
            return;
        };
        let share = s.ease("file line", id, share, BASE);
        let line = Rect::new(r.x + at, r.y + at + size as i32 + 2, size, 2);
        s.rounded(line, 1, self.appearance.tones.line_strong);
        let width = (share * size as f32).round() as u32;
        if width > 0 {
            s.rounded(Rect { width, ..line }, 1, LILAC);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::{Snapshot, Target};
    use clips::tests::{click, post, scene, upload};

    /// A document, a sound and a voice message, each in its own message.
    fn files() -> ChatScene {
        let mut c = scene(1280, 800);
        let document = upload("plan", "application/pdf", false);
        let sound = upload("dzwonek", "audio/ogg", false);
        let voice = upload("glos", "audio/ogg", true);
        post(&mut c, vec![vec![document], vec![sound], vec![voice]]);
        c
    }
    fn asked(c: &mut ChatScene, file: &str) -> bool {
        matches!(c.take_action(), Some(Action::Chat(0, Op::Download(_, f))) if f == file)
    }
    fn got(got: u64) -> Step {
        Step::Got { got, size: 48_000 }
    }

    #[test]
    fn a_files_button_shows_how_its_saving_goes_and_rests_again() {
        let mut c = files();
        let (_, button) = c.file_buttons(0)[0];
        click(&mut c, button);
        assert!(asked(&mut c, "plan"));
        c.saving("plan", got(12_000), 0);
        assert_eq!(c.save_of("plan"), Some(Save::Running(0.25)));
        // The second of two quick presses asks for nothing, and the window
        // may rest.
        click(&mut c, button);
        assert!(c.take_action().is_none() && c.next_frame().is_none());
        c.saving("plan", Step::Saved("/tmp/plan.pdf".into()), 1000);
        let tree = Snapshot::new(1., None, Some(&c));
        let name = clips::download_label("plan.bin");
        let node = tree.items.iter().find(|i| i.node.label() == Some(&*name));
        assert_eq!(node.unwrap().node.description(), Some(saved_words()));
        assert_eq!(c.saves_told(), (saved_words(), ""));
        // The pointer never left the button, so its note comes up.
        assert_eq!(c.save_spot(), Some((button, "plan")));
        // Neither a dialog nor a notice, and the mark goes on its own.
        assert!(!c.tools.is_open() && c.live.as_ref().unwrap().notice.is_empty());
        let end = c.next_frame().unwrap();
        c.tick(end - 1);
        assert!(c.save_of("plan").is_some());
        assert!(c.tick(end) && c.save_of("plan").is_none() && c.next_frame().is_none());
    }

    #[test]
    fn a_press_on_the_way_gives_the_file_up() {
        let mut c = files();
        let (_, button) = c.file_buttons(0)[0];
        let named = |c: &ChatScene, name: String| {
            let tree = Snapshot::new(1., None, Some(c));
            tree.items.iter().any(|i| i.node.label() == Some(&*name))
        };
        let again = |c: &mut ChatScene, now| {
            c.event(Event::Down, now);
            c.event(Event::Up, now);
        };
        click(&mut c, button);
        assert!(asked(&mut c, "plan"));
        c.saving("plan", got(12_000), 0);
        assert!(named(&c, format!("{}: plan.bin", stop_words())));
        again(&mut c, 2000);
        let stop = Some(Action::StopSave("plan".into()));
        assert_eq!(c.take_action(), stop);
        // It rests at once, whatever the worker said before it heard.
        c.saving("plan", got(24_000), 2000);
        assert!(c.save_of("plan").is_none());
        assert!(named(&c, clips::download_label("plan.bin")));
        // What begins again is not taken for what was given up.
        again(&mut c, 4000);
        assert!(asked(&mut c, "plan"));
        c.saving("plan", Step::Stopped, 4000);
        assert_eq!(c.save_of("plan"), Some(Save::Running(0.)));
        again(&mut c, 6000);
        assert_eq!(c.take_action(), stop);
        c.saving("plan", Step::Stopped, 6000);
        assert!(c.entries.saves.0.is_empty());
        // The last of it was in before the worker heard.
        again(&mut c, 8000);
        assert!(asked(&mut c, "plan"));
        again(&mut c, 10_000);
        assert_eq!(c.take_action(), stop);
        c.saving("plan", Step::Saved("/tmp/plan.pdf".into()), 10_000);
        assert!(matches!(c.save_of("plan"), Some(Save::Saved(_))));
    }

    #[test]
    fn a_failure_stays_on_the_card_until_another_try() {
        let mut c = files();
        let parts = c.clip_controls(1);
        let is_download = |k: &Control| matches!(k, Control::Clip(_, _, ClipPart::Download));
        let (control, button) = *parts.iter().find(|(k, _)| is_download(k)).unwrap();
        click(&mut c, button);
        assert!(asked(&mut c, "dzwonek"));
        c.saving("dzwonek", Step::Failed("Brak dostępu do pliku."), 0);
        c.tick(60_000);
        let tree = Snapshot::new(1., None, Some(&c));
        let node = tree
            .items
            .iter()
            .find(|i| *i.target() == Target::Shell(control));
        let node = &node.unwrap().node;
        assert!(node.label().unwrap().starts_with("Ponów"));
        assert_eq!(node.description(), Some("Brak dostępu do pliku."));
        click(&mut c, button);
        assert!(asked(&mut c, "dzwonek"));
        assert_eq!(c.save_of("dzwonek"), Some(Save::Running(0.)));
    }

    #[test]
    fn the_list_of_a_message_closes_as_it_starts_a_save() {
        let mut c = files();
        let m = c.room().messages[2].wire().unwrap().clone();
        c.tools.detail(m, &c.shell, &c.entries.saves);
        let download = |(_, pick): &(String, Pick)| matches!(pick, Pick::Run(Op::Download(..)));
        let k = c.tools.choices.iter().position(download).unwrap();
        c.choose(k);
        assert!(asked(&mut c, "glos") && !c.tools.is_open());
        // Its player has no button for it: the words are on the card.
        let card = |c: &ChatScene| {
            let mut s = Surface::new(1280, 800);
            c.draw(&mut s);
            s.pixels().to_vec()
        };
        c.saving("glos", got(4_800), 0);
        let some = card(&c);
        c.saving("glos", got(43_200), 0);
        assert!(some != card(&c));
    }
}
