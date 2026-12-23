//! What the app does when it cannot go on. The window may already be gone,
//! so it writes why to the log and the standard error and, for someone at
//! the screen, says so in a dialog that names the log.
use crate::journal;
use std::{error::Error, panic::PanicHookInfo, path::Path};
use stellarr_client::tr;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::dialog;

/// Puts every panic in the log: its thread and place. The message goes in
/// only when it is a fixed sentence, since a formatted one can carry what
/// someone wrote or an address with a token. Then the standard hook prints
/// it as before, except from the thread that translates: what that one
/// panics with may quote a message, and a desktop keeps what is printed.
pub fn install_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        journal::note(describe(info));
        journal::flush();
        if std::thread::current().name() != Some(stellarr_client::translation::THREAD) {
            previous(info);
        }
    }));
}

fn describe(info: &PanicHookInfo) -> String {
    let thread = std::thread::current();
    let name = thread.name().unwrap_or("unnamed");
    let place = info
        .location()
        .map_or_else(String::new, |l| format!(" at {}:{}", l.file(), l.line()));
    match info.payload().downcast_ref::<&'static str>() {
        Some(text) => format!("panic in thread {name}{place}: {text}"),
        None => format!("panic in thread {name}{place} (message withheld)"),
    }
}

/// A sentence for the person when the cause is one they can act on.
pub fn plain(error: &(dyn Error + 'static)) -> Option<&'static str> {
    if error.is::<wgpu::RequestAdapterError>() || error.is::<wgpu::RequestDeviceError>() {
        Some(tr!(
            "Nie znaleziono karty graficznej, której Stellarr może użyć. Zaktualizuj sterowniki karty graficznej i uruchom Stellarr ponownie.",
            "No graphics card Stellarr can use was found. Update the graphics drivers and start Stellarr again.",
            "Es wurde keine Grafikkarte gefunden, die Stellarr nutzen kann. Aktualisieren Sie die Grafiktreiber und starten Sie Stellarr erneut."
        ))
    } else if error.is::<wgpu::CreateSurfaceError>() || error.is::<wgpu::SurfaceError>() {
        Some(tr!(
            "Stellarr nie może rysować w swoim oknie. Zaktualizuj sterowniki karty graficznej i uruchom Stellarr ponownie.",
            "Stellarr cannot draw in its window. Update the graphics drivers and start Stellarr again.",
            "Stellarr kann nicht in sein Fenster zeichnen. Aktualisieren Sie die Grafiktreiber und starten Sie Stellarr erneut."
        ))
    } else {
        None
    }
}

/// The sentence shown when the window's own thread panicked.
pub fn internal() -> &'static str {
    tr!(
        "Wystąpił błąd wewnętrzny aplikacji.",
        "The app ran into an internal error.",
        "In der App ist ein interner Fehler aufgetreten."
    )
}

/// Writes why the app stopped to the log, then hands the person's title
/// and text to `dialog`.
pub fn report(
    error: &str,
    plain: Option<&str>,
    log: Option<&Path>,
    dialog: impl FnOnce(&str, &str),
) {
    journal::write(&format!("fatal: {error}"));
    journal::flush();
    let mut text = format!(
        "{}\n\n{}",
        tr!(
            "Stellarr musiał się zamknąć.",
            "Stellarr had to close.",
            "Stellarr musste beendet werden."
        ),
        plain.unwrap_or(error)
    );
    match log {
        Some(path) => {
            let kept = tr!(
                "Szczegóły zapisano w dzienniku:",
                "The details are in the log:",
                "Die Details stehen im Protokoll:"
            );
            text += &format!("\n\n{kept}\n{}", path.display());
        }
        None => {
            text += "\n\n";
            text += tr!(
                "Nie udało się zapisać dziennika.",
                "The log could not be written.",
                "Das Protokoll konnte nicht geschrieben werden."
            );
        }
    }
    dialog("Stellarr", &text)
}

/// The system's own message box.
#[cfg(not(target_os = "linux"))]
pub fn dialog(title: &str, text: &str) {
    let _ = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title(title)
        .set_description(text)
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, fs};

    #[test]
    fn a_fatal_error_goes_to_the_log_and_names_it_in_the_dialog() {
        let dir = std::env::temp_dir().join(format!("stellarr-fatal-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let log = journal::open_at(&dir, "0.0.0").unwrap();
        stellarr_client::language::activate(stellarr_client::language::Locale::En);
        let shown = RefCell::new(None);
        let error: Box<dyn Error> = "Window closed before all frames were presented".into();
        // Only causes the person can act on get a sentence of their own.
        assert_eq!(plain(&*error), None);
        report(
            &error.to_string(),
            Some(internal()),
            Some(&log),
            |title, text| *shown.borrow_mut() = Some((title.to_owned(), text.to_owned())),
        );
        let written = fs::read_to_string(&log).unwrap();
        assert!(written.contains("fatal: Window closed before all frames were presented"));
        let (title, text) = shown.take().expect("the dialog was asked for");
        assert_eq!(title, "Stellarr");
        assert!(text.starts_with("Stellarr had to close."));
        assert!(text.contains("internal error"));
        assert!(text.contains(&log.display().to_string()));

        // Without a log the dialog says so and still shows the cause.
        let shown = RefCell::new(String::new());
        report("Lost", None, None, |_, text| {
            *shown.borrow_mut() = text.into()
        });
        assert!(shown.borrow().contains("Lost"));
        assert!(shown.borrow().contains("could not be written"));
        journal::close();
        fs::remove_dir_all(dir).unwrap();
    }
}
