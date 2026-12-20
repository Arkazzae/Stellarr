//! One native session per UI thread. Only literal labels opt in to translation.
//! Sign-in choice stays separate from account state and is restored on logout.
use super::*;
use std::cell::Cell;
pub use stellarr_client::language::Locale;

thread_local! {
    static SIGN_IN: Cell<Locale> = const {Cell::new(Locale::Pl)};
    static ACTIVE: Cell<Locale> = const {Cell::new(Locale::Pl)};
}
pub fn current() -> Locale {
    ACTIVE.get()
}
pub fn sign_in(locale: Locale) {
    SIGN_IN.set(locale);
    reset();
}
pub fn reset() {
    ACTIVE.set(SIGN_IN.get());
}

macro_rules! tr {
    ($pl:literal,$en:literal,$de:literal $(,)?) => {
        match $crate::language::current() {
            $crate::language::Locale::Pl => $pl,
            $crate::language::Locale::En => $en,
            $crate::language::Locale::De => $de,
        }
    };
}

impl ChatScene {
    fn apply_locale(&mut self, locale: Locale) {
        if ACTIVE.replace(locale) == locale {
            return;
        }
        for room in &mut self.rooms {
            for row in &mut room.messages {
                if let Some(meta) = &mut row.remote {
                    meta.stamp =
                        live::localized_stamp(&row.time).unwrap_or_else(|| row.time.clone());
                }
            }
        }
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
