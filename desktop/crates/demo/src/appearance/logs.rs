//! What the Advanced pane says of the app and its log: the version, where the
//! log is, and the one file of it a person sends when something goes wrong.
//! A press saves that file where the downloads go, and then the same button
//! shows it in its folder.
use super::pane::{Pane, Target};
use super::rows::{LABEL, Rows, SENTENCE, px};
use super::*;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

/// The app's version and its log's file, which only the app knows.
static ABOUT: std::sync::OnceLock<(&'static str, Option<String>)> = std::sync::OnceLock::new();

/// Gives the Advanced pane the app's version and where its log is. The
/// first call holds for the rest of the run.
pub fn describe_app(version: &'static str, log: Option<String>) {
    let _ = ABOUT.set((version, log));
}

/// Whether the pane has these rows.
pub(super) fn described() -> bool {
    ABOUT.get().is_some()
}

/// How the saving of the file stands.
#[derive(Default)]
pub(super) enum Logs {
    #[default]
    Idle,
    /// A thread writes it and gives where it is, or None.
    Saving(Receiver<Option<PathBuf>>),
    Saved(PathBuf),
    Failed,
}

impl Logs {
    /// The pane opens: another file can be saved.
    pub(super) fn again(&mut self) {
        if matches!(self, Logs::Saved(_) | Logs::Failed) {
            *self = Logs::Idle
        }
    }
    pub(super) fn label(&self) -> &'static str {
        match self {
            Logs::Saved(_) => tr!("Pokaż w folderze", "Show in folder", "Im Ordner zeigen"),
            _ => tr!("Zapisz logi…", "Save logs…", "Protokoll speichern…"),
        }
    }
    /// What came of the press, for the row and for a screen reader.
    pub(super) fn said(&self) -> Option<String> {
        match self {
            Logs::Idle | Logs::Saving(_) => None,
            Logs::Saved(path) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                Some(format!("{}: {name}", crate::chat_ops::saves::saved_words()))
            }
            Logs::Failed => Some(
                tr!(
                    "Nie udało się zapisać logów.",
                    "The logs could not be saved.",
                    "Das Protokoll konnte nicht gespeichert werden."
                )
                .into(),
            ),
        }
    }
}

impl ChatScene {
    pub(super) fn advanced_about(&self, p: &mut Pane) {
        let Some((version, log)) = ABOUT.get() else {
            return;
        };
        let logs = &self.appearance.switches.logs;
        let mut rows = Rows::new(p, self.geometry.w);
        rows.group(tr!("O aplikacji", "About the app", "Über die App"), |rows| {
            // The web's wording for a desktop release's version.
            let version = tr_fmt!("Wersja {}", "Version {}", "Version {}", version);
            rows.form(&[(version.as_str(), LABEL)], None, false);
            let Some(log) = log else { return };
            rows.rule();
            let said = logs.said();
            let failed = matches!(logs, Logs::Failed);
            let detail = said.as_deref().unwrap_or(tr!(
                "Plik do wysłania, gdy coś nie działa. Bez wiadomości, nazw i adresów.",
                "A file to send when something does not work. Without messages, names or addresses.",
                "Eine Datei zum Verschicken, wenn etwas nicht funktioniert. Ohne Nachrichten, Namen und Adressen."
            ));
            let copy = [
                (tr!("Dziennik", "Log", "Protokoll"), LABEL),
                (detail, if failed { SENTENCE.tint(RED) } else { SENTENCE }),
                // One long word, which a narrow window has no room for.
                (log.as_str(), SENTENCE.cut()),
            ];
            let label = logs.label();
            let end = (sheet_button(label), px(rows.tall(32) as i32));
            if let Some(seat) = rows.form(&copy, Some(end), true) {
                rows.control(seat, Target::Logs, label)
            }
        });
        rows.done();
    }
    /// A press on the button: the app does the one or the other.
    pub(super) fn advanced_logs_pressed(&mut self) {
        match &self.appearance.switches.logs {
            Logs::Saving(_) => {}
            Logs::Saved(path) => self.action = Some(Action::ShowFile(path.clone())),
            Logs::Idle | Logs::Failed => self.action = Some(Action::SaveLogs),
        }
    }
    /// Writes the file away from the window's thread.
    pub fn save_logs(&mut self, wake: impl FnOnce() + Send + 'static) {
        let version = ABOUT.get().map_or("", |about| about.0);
        self.save_logs_by(move || stellarr_client::journal::save(version).ok(), wake)
    }
    fn save_logs_by(
        &mut self,
        save: impl FnOnce() -> Option<PathBuf> + Send + 'static,
        wake: impl FnOnce() + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        self.appearance.switches.logs = Logs::Saving(rx);
        std::thread::spawn(move || {
            if tx.send(save()).is_ok() {
                wake()
            }
        });
    }
    /// Takes what came of saving the logs; true when the pane changed.
    pub fn receive_saved_logs(&mut self) -> bool {
        let logs = &mut self.appearance.switches.logs;
        let Logs::Saving(saving) = logs else {
            return false;
        };
        *logs = match saving.try_recv() {
            Err(TryRecvError::Empty) => return false,
            Ok(Some(path)) => Logs::Saved(path),
            // The thread is gone without an answer.
            Ok(None) | Err(TryRecvError::Disconnected) => Logs::Failed,
        };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::pane::Decor;
    use super::*;

    fn advanced(window: (u32, u32)) -> ChatScene {
        describe_app(
            "9.8.7",
            Some("/home/ada/.local/state/stellarr/stellarr.log".into()),
        );
        language::sign_in(language::Locale::En);
        let rooms = vec!["ogólny".into()];
        let (w, h) = window;
        let mut c = ChatScene::connected(w, h, "Klub".into(), "Ada".into(), rooms);
        c.open_settings(Some(Page::Advanced));
        c.take_action();
        c
    }
    /// The pane's words, a wrapped sentence in one piece.
    fn words(c: &ChatScene) -> String {
        let layout = c.settings_layout();
        let texts = layout.decor.iter().filter_map(|d| match d {
            Decor::Text(_, _, _, text, ..) => Some(text.trim()),
            _ => None,
        });
        texts.collect::<Vec<_>>().join(" ")
    }
    fn button(c: &ChatScene) -> (&'static str, Rect) {
        let layout = c.settings_layout();
        let item = layout.items.iter().find(|i| i.target == Target::Logs);
        let item = item.expect("the button");
        (item.label, item.rect)
    }
    fn answered(c: &mut ChatScene) {
        let start = std::time::Instant::now();
        while !c.receive_saved_logs() {
            assert!(start.elapsed().as_secs() < 10);
            std::thread::yield_now();
        }
    }

    #[test]
    fn a_press_saves_the_logs_and_the_next_shows_them_in_their_folder() {
        let mut c = advanced((1280, 800));
        // There without the account too: that is when it is wanted most.
        let told = words(&c);
        assert!(told.contains("Version 9.8.7"), "{told}");
        assert!(told.contains("/home/ada/.local/state/stellarr/stellarr.log"));
        assert_eq!(button(&c).0, "Save logs…");
        c.activate_setting(Target::Logs);
        assert_eq!(c.take_action(), Some(Action::SaveLogs));
        let file = PathBuf::from("/home/ada/Downloads/stellarr-logi-2026-12-23-1015.txt");
        let (go, wait) = mpsc::channel();
        let saved = file.clone();
        let (woke, woken) = mpsc::channel();
        c.save_logs_by(
            move || wait.recv().ok().map(|()| saved),
            move || woke.send(()).unwrap(),
        );
        // While it is written, another press asks for nothing.
        assert!(!c.receive_saved_logs());
        c.activate_setting(Target::Logs);
        assert_eq!(c.take_action(), None);
        go.send(()).unwrap();
        answered(&mut c);
        woken.recv().unwrap();
        assert!(!c.receive_saved_logs(), "taken once");
        let told = words(&c);
        let where_to = "Saved to Downloads: stellarr-logi-2026-12-23-1015.txt";
        assert!(told.contains(where_to), "{told}");
        assert_eq!(button(&c).0, "Show in folder");
        // A reader hears it, on the button that kept the keyboard's place.
        let tree = crate::accessibility::Snapshot::new(1., None, Some(&c));
        let hears = |text: &str| tree.items.iter().any(|i| i.node.label() == Some(text));
        assert!(hears(where_to) && hears("Show in folder"));
        c.activate_setting(Target::Logs);
        assert_eq!(c.take_action(), Some(Action::ShowFile(file)));
        // Back on the pane, there is another file to save.
        c.activate_setting(Target::Nav(Page::Appearance));
        c.activate_setting(Target::Nav(Page::Advanced));
        assert_eq!(button(&c).0, "Save logs…");
        language::sign_in(language::Locale::Pl);
    }

    #[test]
    fn logs_that_were_not_saved_say_so_and_can_be_tried_again() {
        let mut c = advanced((1280, 800));
        c.save_logs_by(|| None, || {});
        answered(&mut c);
        assert!(words(&c).contains("The logs could not be saved."));
        assert_eq!(button(&c).0, "Save logs…");
        c.activate_setting(Target::Logs);
        assert_eq!(c.take_action(), Some(Action::SaveLogs));
        language::sign_in(language::Locale::Pl);
    }

    #[test]
    fn the_button_stays_inside_a_narrow_window() {
        let c = advanced((420, 720));
        let (_, r) = button(&c);
        let layout = c.settings_layout();
        let body = layout.body;
        assert!(r.x >= body.x && r.x + r.width as i32 <= body.x + body.width as i32);
        language::sign_in(language::Locale::Pl);
    }
}
