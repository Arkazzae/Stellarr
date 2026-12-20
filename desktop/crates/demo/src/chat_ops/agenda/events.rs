use super::*;
use stellarr_client::chat_ops::agenda::{
    Meeting,
    events::{Draft as Data, Editor, Page, Version},
};
#[derive(Clone)]
pub(in crate::chat_ops) enum Step {
    Cancel(String, Version),
    Edit(Arc<Options>, ChoiceKind),
}
#[derive(Clone)]
pub(in crate::chat_ops) struct Options {
    editor: Arc<Editor>,
    repeat: usize,
    voice: Option<String>,
    announce: Option<String>,
}
#[derive(Clone)]
pub(in crate::chat_ops) enum ChoiceKind {
    Repeat,
    Voice,
    Announce,
    Submit,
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
    let event = editor.event.as_ref();
    let options = Options {
        repeat: event
            .and_then(|e| repeat_choices().iter().position(|r| r.0 == e.repeat))
            .unwrap_or(0),
        voice: event.and_then(|e| e.place.channel_id.clone()),
        announce: None,
        editor: Arc::new(editor),
    };
    let fields = if let Some(e) = &options.editor.event {
        vec![
            e.name.clone(),
            e.place.text.clone().unwrap_or_default(),
            clock::stamp_in(&e.starts_at, &e.time_zone),
            e.ends_at
                .as_deref()
                .map(|end| clock::stamp_in(end, &e.time_zone))
                .unwrap_or_default(),
            e.description.clone().unwrap_or_default(),
            e.time_zone.clone(),
            e.seats.map(|s| s.to_string()).unwrap_or_default(),
        ]
    } else {
        vec![
            String::new(),
            String::new(),
            clock::after(120),
            clock::after(180),
            String::new(),
            clock::name().into(),
            String::new(),
        ]
    };
    render(t, options, fields, 0);
}
fn render(t: &mut Tools, options: Options, fields: Vec<String>, selected: usize) {
    let opts = Arc::new(options);
    let mut items: Vec<_> = [
        web!("srv.audit.f.name"),
        tr!(
            "Miejsce poza głosem",
            "Location outside voice",
            "Ort außerhalb des Sprachkanals"
        ),
        tr!(
            "Od · w strefie IANA",
            "Start · in IANA zone",
            "Von · in IANA-Zeitzone"
        ),
        tr!(
            "Do · w strefie IANA",
            "End · in IANA zone",
            "Bis · in IANA-Zeitzone"
        ),
        web!("srv.audit.f.description"),
        tr!("Strefa IANA", "IANA time zone", "IANA-Zeitzone"),
        tr!("Limit miejsc", "Seat limit", "Platzlimit"),
    ]
    .iter()
    .enumerate()
    .map(|(i, name)| ((*name).into(), Pick::Field(i)))
    .collect();
    let action = |label: String, kind| item(label, Step::Edit(opts.clone(), kind));
    let name = |id: &Option<String>, default: &str| {
        opts.editor
            .rooms
            .iter()
            .find(|r| Some(&r.id) == id.as_ref())
            .map(|r| r.name.clone())
            .unwrap_or_else(|| default.into())
    };
    items.push(action(
        tr_fmt!(
            "Powtarzanie · {}",
            "Repeat · {}",
            "Wiederholung · {}",
            repeat_choices()[opts.repeat].1
        ),
        ChoiceKind::Repeat,
    ));
    items.push(action(
        tr_fmt!(
            "Głos · {}",
            "Voice · {}",
            "Sprachkanal · {}",
            name(
                &opts.voice,
                tr!("poza kanałem", "outside channel", "außerhalb des Kanals")
            )
        ),
        ChoiceKind::Voice,
    ));
    if opts
        .editor
        .event
        .as_ref()
        .is_none_or(|e| e.announce_message_id.is_none())
    {
        items.push(action(
            tr_fmt!(
                "Ogłoszenie · {}",
                "Announcement · {}",
                "Ankündigung · {}",
                name(
                    &opts.announce,
                    tr!("bez ogłoszenia", "no announcement", "keine Ankündigung")
                )
            ),
            ChoiceKind::Announce,
        ))
    }
    items.push(action(
        tr!("Zapisz wydarzenie", "Save event", "Veranstaltung speichern").into(),
        ChoiceKind::Submit,
    ));
    items.push(request(web!("activities.back"), Request::Events));
    t.show(
        tr!(
            "Wydarzenie · RRRR-MM-DD GG:MM",
            "Event · YYYY-MM-DD HH:MM",
            "Termin · JJJJ-MM-TT HH:MM"
        ),
        "",
        items,
    );
    t.selected = selected;
    t.form.fields = fields
        .into_iter()
        .map(|body| Draft {
            caret: body.len(),
            body,
            anchor: None,
        })
        .collect();
}
pub(super) fn choose(t: &mut Tools, step: Step, w: u32) -> Option<Op> {
    let Step::Edit(options, choice) = step else {
        let Step::Cancel(name, v) = step else {
            return None;
        };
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
        return None;
    };
    let mut opts = (*options).clone();
    let fields: Vec<_> = t.form.fields.iter().map(|f| f.body.clone()).collect();
    let cycle = |id: &Option<String>, kind: &str| {
        let mut rooms = opts.editor.rooms.iter().filter(|r| r.kind == kind);
        if let Some(current) = id {
            rooms.find(|r| r.id == *current)?;
        }
        rooms.next().map(|r| r.id.clone())
    };
    match choice {
        ChoiceKind::Voice => opts.voice = cycle(&opts.voice, "voice"),
        ChoiceKind::Announce => opts.announce = cycle(&opts.announce, "text"),
        ChoiceKind::Repeat => opts.repeat = (opts.repeat + 1) % repeat_choices().len(),
        ChoiceKind::Submit => {
            let mut it = fields.into_iter().map(|s| s.trim().to_owned());
            let (name, place, start, end, description, zone, limit) = (
                it.next()?,
                it.next()?,
                it.next()?,
                it.next()?,
                it.next()?,
                it.next()?,
                it.next()?,
            );
            let start = clock::to_utc_in(&start, &zone)
                .map_err(|e| t.error = language::worker_message(e).into())
                .ok()?;
            let end = if end.is_empty() {
                end
            } else {
                clock::to_utc_in(&end, &zone)
                    .map_err(|e| t.error = language::worker_message(e).into())
                    .ok()?
            };
            let seats = if limit.is_empty() {
                None
            } else if let Ok(n) = limit.parse::<u32>()
                && n > 0
            {
                Some(n)
            } else {
                t.error = tr!(
                    "Wpisz dodatnią liczbę miejsc lub pozostaw puste pole.",
                    "Enter a positive seat count or leave blank.",
                    "Positive Platzzahl eingeben oder leer lassen."
                )
                .into();
                return None;
            };
            return Some(Op::Agenda(Request::Calendar(Calendar::Save(Box::new(
                Data {
                    original: opts.editor.event.as_ref().map(Meeting::version),
                    name,
                    place,
                    voice: opts.voice,
                    start,
                    end,
                    description,
                    zone,
                    seats,
                    repeat: repeat_choices()[opts.repeat].0.into(),
                    announce: opts.announce,
                },
            )))));
        }
    }
    render(t, opts, fields, t.selected);
    None
}
#[test]
fn narrow_calendar_preserves_fields_and_defaults_to_safe_cancel() {
    let mut t = Tools::default();
    editor(
        &mut t,
        Editor {
            event: None,
            rooms: vec![],
        },
    );
    t.form.fields[0].body = "Lunch".into();
    let Pick::Agenda(step) = t.choices[7].1.clone() else {
        panic!()
    };
    super::choose(&mut t, *step, 320);
    assert_eq!(t.form.fields[0].body, "Lunch");
    assert!(t.choices[7].0.contains("Co tydzień"));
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
