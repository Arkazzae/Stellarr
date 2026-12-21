use super::*;
use event_sheet::EventSheet;
use stellarr_client::chat_ops::agenda::{
    clock::{TimeZone, Timestamp},
    events::Editor,
};
#[derive(Clone)]
pub(in crate::chat_ops) enum Step {
    Save,
}
fn item(label: impl Into<String>, step: Step) -> Choice {
    local(label, super::Step::Calendar(Box::new(step)))
}
pub(super) fn editor(t: &mut Tools, editor: Editor) {
    editor_at(t, editor, clock::zone(), None)
}
/// Opens the event sheet; tests hold the clock still with `fixed`.
pub(super) fn editor_at(t: &mut Tools, editor: Editor, zone: TimeZone, fixed: Option<Timestamp>) {
    let form = EventSheet::new(&editor, zone, fixed);
    let (title, save) = if editor.event.is_some() {
        (
            web!("composer.event.editTitle"),
            web!("composer.event.save"),
        )
    } else {
        (web!("composer.event.title"), web!("composer.event.create"))
    };
    t.show(title, "", vec![item(save, Step::Save)]);
    t.agenda = Some(Box::new(Sheet::event(form)));
}
pub(super) fn choose(t: &mut Tools, step: Step) -> Option<Op> {
    match step {
        Step::Save => {
            let form = t.agenda.as_ref()?.event.as_ref()?;
            let data = form.data()?;
            Some(Op::Agenda(Request::Calendar(Calendar::Save(Box::new(
                data,
            )))))
        }
    }
}
#[test]
fn event_sheet_opens_and_waits_for_a_name() {
    let mut t = Tools::default();
    editor(
        &mut t,
        Editor {
            event: None,
            rooms: vec![],
            announce: None,
        },
    );
    assert_eq!(t.title, web!("composer.event.title"));
    let form = t.agenda.as_ref().unwrap().event.as_ref().unwrap();
    assert!(!form.voice, "no voice channels: somewhere else");
    let Pick::Agenda(step) = t.choices[0].1.clone() else {
        panic!()
    };
    assert!(
        super::choose(&mut t, *step, 320).is_none(),
        "nothing to save yet"
    );
}

#[test]
fn language_changes_clock_errors_only() {
    use crate::language::{Locale, sign_in, worker_message};
    for (locale, error) in [
        (Locale::En, "Enter UTC time as YYYY-MM-DD HH:MM."),
        (Locale::De, "UTC-Zeit als JJJJ-MM-TT HH:MM eingeben."),
        (Locale::Pl, "Wpisz czas UTC jako RRRR-MM-DD GG:MM."),
    ] {
        sign_in(locale);
        assert_eq!(
            worker_message("Wpisz czas UTC jako RRRR-MM-DD GG:MM."),
            error
        );
    }
}
