//! One native session per UI thread. Only literal labels opt in to translation.
//! Sign-in choice stays separate from account state and is restored on logout.
use super::*;
mod errors;
pub use errors::worker_message;
use std::cell::Cell;
use stellarr_client::language::activate;
pub use stellarr_client::language::{Locale, current};

thread_local! {
    static SIGN_IN: Cell<Locale> = const {Cell::new(Locale::Pl)};
}
pub fn sign_in(locale: Locale) {
    SIGN_IN.set(locale);
    reset();
}
pub fn reset() {
    // Session::end and Session::form both restore sign-in state here.
    stellarr_ui::text::clear_cache();
    activate(SIGN_IN.get());
}

include!("language/web.rs");

// Select before formatting. Rust checks every translation's arguments.
macro_rules! tr_fmt {
    ($pl:literal, $en:literal, $de:literal $(, $arg:expr)* $(,)?) => {
        match $crate::language::current() {
            $crate::language::Locale::Pl => format!($pl $(, $arg)*),
            $crate::language::Locale::En => format!($en $(, $arg)*),
            $crate::language::Locale::De => format!($de $(, $arg)*),
        }
    };
}

/// A `web_form!` label cut at its parameters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part<'a> {
    Words(&'a str),
    /// The name of a parameter, without its braces.
    Value(&'a str),
}
pub(super) fn parts(form: &str) -> impl Iterator<Item = Part<'_>> {
    let mut rest = form;
    std::iter::from_fn(move || {
        let end = match (rest.find('{'), rest.find('}')) {
            (Some(0), Some(end)) => {
                let name = &rest[1..end];
                rest = &rest[end + 1..];
                return Some(Part::Value(name));
            }
            (Some(start), _) if start > 0 => start,
            _ => rest.len(),
        };
        let words = &rest[..end];
        rest = &rest[end..];
        (!words.is_empty()).then_some(Part::Words(words))
    })
}
/// A `web_form!` label with its parameters filled in. A value goes in as it
/// is, braces and all.
pub(super) fn filled(form: &str, values: &[(&str, &str)]) -> String {
    parts(form)
        .map(|part| match part {
            Part::Words(words) => words,
            Part::Value(name) => values.iter().find(|v| v.0 == name).map_or("", |v| v.1),
        })
        .collect()
}

pub(super) fn connection(value: &str) -> &str {
    match value {
        "Połączono" => tr!("Połączono", "Connected", "Verbunden"),
        "Łączenie…" => tr!("Łączenie…", "Connecting…", "Verbinde…"),
        "Ponowne łączenie…" => tr!("Ponowne łączenie…", "Reconnecting…", "Verbinde erneut…"),
        "Synchronizacja…" => tr!("Synchronizacja…", "Syncing…", "Synchronisiere…"),
        _ => value,
    }
}

impl ChatScene {
    fn apply_locale(&mut self, locale: Locale) {
        if activate(locale) == locale {
            return;
        }
        for room in &mut self.rooms {
            for row in &mut room.messages {
                if let Some(meta) = &mut row.remote {
                    meta.stamp.take();
                }
            }
        }
        self.relayout();
    }
    pub(super) fn pick_locale(&mut self, locale: Locale) {
        self.apply_locale(locale);
        if self.live.is_some() {
            self.locale_choice = Some(locale);
            self.action = Some(Action::Language(locale));
        }
    }
    pub fn language_result(
        &mut self,
        change: Option<Locale>,
        result: Result<Option<Locale>, &'static str>,
    ) {
        // An initial read or a previous choice may arrive after a newer click.
        if self.locale_choice != change {
            return;
        }
        match result {
            Ok(Some(locale)) => self.apply_locale(locale),
            Err(_) if change.is_some() => self.notice(tr!(
                "Nie zapisano języka.",
                "Language was not saved.",
                "Sprache nicht gespeichert."
            )),
            _ => {}
        }
    }
}
#[test]
fn late_account_read_never_undoes_a_pick_or_leaks_into_login() {
    sign_in(Locale::De);
    let mut scene = ChatScene::connected(800, 600, "s".into(), "m".into(), vec!["x".into()]);
    scene.language_result(None, Ok(Some(Locale::En)));
    assert_eq!(current(), Locale::En);
    assert!(scene.take_action().is_none());
    scene.pick_locale(Locale::Pl);
    scene.language_result(None, Ok(Some(Locale::En)));
    assert_eq!(current(), Locale::Pl);
    assert_eq!(scene.take_action(), Some(Action::Language(Locale::Pl)));
    reset();
    assert_eq!(current(), Locale::De);
    sign_in(Locale::Pl);
}

#[test]
fn language_changes_existing_rows_without_rewriting_content() {
    let mut scene = ChatScene::connected(
        800,
        600,
        "Głosowe".into(),
        "Ja".into(),
        vec!["Serwer".into()],
    );
    let row = Message {
        raw: None,
        id: "a",
        name: "Osoby",
        author_id: "u",
        created_at: "2026-03-08 10:30",
        content: "Usuń",
        edited: false,
        own: false,
        reply: None,
        likes: 0,
        liked: false,
    };
    scene.snapshot(0, [row], false);
    for (locale, label, month) in [
        (Locale::En, "Delete", "Mar"),
        (Locale::De, "Löschen", "08.03.2026"),
        (Locale::Pl, "Usuń", "mar"),
    ] {
        scene.apply_locale(locale);
        assert_eq!(web!("common.remove"), label);
        let row = &scene.room().messages[0];
        let meta = row.remote.as_ref().unwrap();
        assert_eq!(meta.name, "Osoby");
        assert_eq!(row.body, "Usuń");
        assert!(meta.stamp.get().is_none());
        assert!(row.stamp().contains(month));
    }
}

#[test]
fn first_frame_reserves_space_for_actions_and_wrapped_hints() {
    for locale in Locale::ALL {
        sign_in(locale);
        for scene in [
            ChatScene::new(320, 620, 0),
            ChatScene::connected(
                320,
                620,
                "s".into(),
                "m".into(),
                vec!["nocne-wypady".repeat(4)],
            ),
        ] {
            let r = scene.geometry.text;
            assert!(r.height >= 44);
            for (control, b) in scene.controls() {
                if matches!(
                    control,
                    Control::Format | Control::Emoji | Control::Send | Control::Attach
                ) {
                    assert!(r.intersection(b).is_none());
                }
            }
        }
    }
    sign_in(Locale::Pl);
}

/// Cardinal numbers in Polish distinguish 2–4 (except 12–14) from other plurals.
pub(super) fn counted(n: impl Into<u64>, pl: [&str; 3], en: [&str; 2], de: [&str; 2]) -> String {
    let n = n.into();
    format!("{n} {}", plural(n, pl, en, de))
}
/// The form of a word that goes with `n`: one, two to four and the rest in
/// Polish, one and more in the others.
pub(super) fn plural<'a>(n: u64, pl: [&'a str; 3], en: [&'a str; 2], de: [&'a str; 2]) -> &'a str {
    match current() {
        Locale::Pl if n == 1 => pl[0],
        Locale::Pl if (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) => pl[1],
        Locale::Pl => pl[2],
        Locale::En => en[usize::from(n != 1)],
        Locale::De => de[usize::from(n != 1)],
    }
}
#[test]
fn forms_take_values_as_they_are() {
    let form = "{actor} moved {target}.";
    assert_eq!(
        filled(form, &[("target", "{actor}"), ("actor", "Ola")]),
        "Ola moved {actor}."
    );
    assert_eq!(filled("no parameters", &[]), "no parameters");
    assert_eq!(filled("cut {short", &[]), "cut {short");
}
#[test]
fn cardinal_forms() {
    let count = |n: u32| {
        counted(
            n,
            ["głos", "głosy", "głosów"],
            ["vote", "votes"],
            ["Stimme", "Stimmen"],
        )
    };
    for (n, s) in [
        (0, "0 głosów"),
        (1, "1 głos"),
        (12, "12 głosów"),
        (22, "22 głosy"),
        (112, "112 głosów"),
    ] {
        assert_eq!(count(n), s);
    }
    sign_in(Locale::De);
    assert_eq!(count(1), "1 Stimme");
    sign_in(Locale::En);
    assert_eq!(count(2), "2 votes");
    sign_in(Locale::Pl);
}

#[test]
fn explicit_error_boundary_preserves_identical_names_and_drafts() {
    let source = "Brak połączenia z serwerem.";
    let mut scene = ChatScene::connected(320, 600, "s".into(), "m".into(), vec![source.into()]);
    scene.apply_locale(Locale::De);
    assert_eq!(worker_message(source), "Keine Verbindung zum Server.");
    assert_eq!(worker_message("unknown"), "unknown");
    assert_eq!(scene.composer_hint(), format!("Nachricht an #{source}"));
    scene.event(Event::Text(source.into()), 0);
    scene.apply_locale(Locale::En);
    assert_eq!(scene.room().draft.body, source);
    assert_eq!(worker_message(source), "Cannot connect to server.");
    scene.apply_locale(Locale::Pl);
}
