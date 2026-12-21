use super::*;
use event_sheet::EventSheet;
use stellarr_client::chat_ops::agenda::{
    Meeting,
    clock::{TimeZone, Timestamp},
    events::{Editor, Page, Version},
};
#[derive(Clone)]
pub(in crate::chat_ops) enum Step {
    Cancel(String, Version),
    Save,
}
fn repeat_choices() -> [(&'static str, &'static str); 4] {
    [
        ("none", tr!("Jednorazowo", "Once", "Einmal")),
        ("weekly", web!("composer.event.repeat.weekly")),
        (
            "biweekly",
            tr!("Co dwa tygodnie", "Every two weeks", "Alle zwei Wochen"),
        ),
        ("monthly", web!("composer.event.repeat.monthly")),
    ]
}
fn item(label: impl Into<String>, step: Step) -> Choice {
    local(label, super::Step::Calendar(Box::new(step)))
}
fn call(label: impl Into<String>, op: Calendar) -> Choice {
    request(label, Request::Calendar(op))
}
pub(super) fn details(items: &mut Vec<Choice>, e: &Meeting, w: u32) {
    let repeat = repeat_choices()
        .iter()
        .find(|r| r.0 == e.repeat)
        .map_or("—", |r| r.1);
    let seats = e
        .seats
        .map_or(tr!("bez limitu", "unlimited", "unbegrenzt").into(), |s| {
            tr_fmt!("limit {s}", "limit {s}", "Limit {s}")
        });
    let state = match e.state.as_str() {
        "live" => tr!("W toku", "In progress", "Läuft"),
        "ended" => tr!("Zakończono", "Ended", "Beendet"),
        "cancelled" => tr!("Odwołano", "Cancelled", "Abgesagt"),
        _ => tr!("Nadchodzące", "Upcoming", "Demnächst"),
    };
    items.extend(copy(
        &format!("{state} · {repeat} · {} · {seats}", e.time_zone),
        w,
    ));
    if let Some(pos) = e.my_position {
        items.push((
            tr_fmt!(
                "Pozycja na liście · {pos}",
                "Waiting list position · {pos}",
                "Wartelistenplatz · {pos}"
            ),
            Pick::Info,
        ));
    }
    if e.announce_message_id.is_some() {
        items.push((
            tr!(
                "Ogłoszono na kanale",
                "Announced in channel",
                "Im Kanal angekündigt"
            )
            .into(),
            Pick::Info,
        ));
    }
    items.push(call(
        tr!(
            "Uczestnicy i lista oczekujących",
            "Participants and waiting list",
            "Teilnehmer und Warteliste"
        ),
        Calendar::People(e.version(), None),
    ));
    if matches!(e.state.as_str(), "upcoming" | "live") {
        items.push(call(
            tr!(
                "Edytuj wydarzenie",
                "Edit event",
                "Veranstaltung bearbeiten"
            ),
            Calendar::Edit(Some(e.version())),
        ));
        items.push(item(
            tr!("Odwołaj…", "Cancel event…", "Absagen…"),
            Step::Cancel(e.name.clone(), e.version()),
        ));
    }
    items.push(call(
        tr!("Odśwież", "Refresh", "Aktualisieren"),
        Calendar::Get(e.id.clone()),
    ));
}
pub(super) fn people(t: &mut Tools, page: Page) {
    let Some(v) = page.event else { return };
    let mut rows = vec![call(
        tr!(
            "Wróć do wydarzenia",
            "Back to event",
            "Zurück zur Veranstaltung"
        ),
        Calendar::Get(v.id.clone()),
    )];
    if page.people.is_empty() {
        rows.push((
            tr!("Brak zapisów", "No sign-ups", "Keine Anmeldungen").into(),
            Pick::Info,
        ))
    }
    for p in page.people {
        let prefix = match p.position {
            Some(pos) => tr_fmt!("Czeka · {pos}", "Waiting · {pos}", "Wartet · {pos}"),
            None => tr!("Zapisano", "Signed up", "Angemeldet").into(),
        };
        rows.push((format!("{prefix} · {}", p.user.display_name), Pick::Info));
    }
    if let Some(cursor) = page.next_cursor {
        rows.push(call(
            tr!("Następne osoby", "More people", "Weitere Personen"),
            Calendar::People(v, Some(cursor)),
        ))
    }
    t.show(web!("stage.activityPlayers"), "", rows)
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
pub(super) fn choose(t: &mut Tools, step: Step, w: u32) -> Option<Op> {
    match step {
        Step::Save => {
            let form = t.agenda.as_ref()?.event.as_ref()?;
            let data = form.data()?;
            Some(Op::Agenda(Request::Calendar(Calendar::Save(Box::new(
                data,
            )))))
        }
        Step::Cancel(name, v) => {
            let mut rows = vec![call(web!("activities.back"), Calendar::Get(v.id.clone()))];
            admin::bots::info(
                &mut rows,
                &tr_fmt!(
                    "Odwołać wydarzenie „{name}” wraz z kolejnymi terminami?",
                    "Cancel “{name}” and all future dates?",
                    "„{name}“ und alle Folgetermine absagen?"
                ),
                w,
            );
            rows.push(call(web!("event.cancel"), Calendar::Cancel(v)));
            t.show(
                tr!("Potwierdzenie", "Confirmation", "Bestätigung"),
                "",
                rows,
            );
            None
        }
    }
}
#[test]
fn event_sheet_opens_and_cancel_defaults_to_safe_back() {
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
    choose(
        &mut t,
        Step::Cancel(
            "Lunch".into(),
            Version {
                id: "a".into(),
                occurrence: "b".into(),
                revision: 1,
            },
        ),
        320,
    );
    assert!(t.agenda.is_none());
    assert!(matches!(
        t.choices[t.selected].1,
        Pick::Run(Op::Agenda(Request::Calendar(Calendar::Get(_))))
    ));
}

#[test]
fn language_changes_repeat_labels_and_clock_errors_only() {
    use crate::language::{Locale, sign_in, worker_message};
    let codes = ["none", "weekly", "biweekly", "monthly"];
    for (locale, title, error) in [
        (Locale::En, "Once", "Enter UTC time as YYYY-MM-DD HH:MM."),
        (
            Locale::De,
            "Einmal",
            "UTC-Zeit als JJJJ-MM-TT HH:MM eingeben.",
        ),
        (
            Locale::Pl,
            "Jednorazowo",
            "Wpisz czas UTC jako RRRR-MM-DD GG:MM.",
        ),
    ] {
        sign_in(locale);
        assert_eq!(repeat_choices().map(|(key, _)| key), codes);
        assert_eq!(repeat_choices()[0].1, title);
        assert_eq!(
            worker_message("Wpisz czas UTC jako RRRR-MM-DD GG:MM."),
            error
        );
    }
}
