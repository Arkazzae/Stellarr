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
const REPEAT: [(&str, &str); 4] = [
    ("none", "Jednorazowo"),
    ("weekly", "Co tydzień"),
    ("biweekly", "Co dwa tygodnie"),
    ("monthly", "Co miesiąc"),
];
fn item(label: impl Into<String>, step: Step) -> Choice {
    local(label, super::Step::Calendar(Box::new(step)))
}
fn call(label: impl Into<String>, op: Calendar) -> Choice {
    request(label, Request::Calendar(op))
}
pub(super) fn details(items: &mut Vec<Choice>, e: &Meeting, w: u32) {
    let repeat = REPEAT.iter().find(|r| r.0 == e.repeat).map_or("—", |r| r.1);
    let seats = e
        .seats
        .map_or("bez limitu".into(), |s| format!("limit {s}"));
    let state = match e.state.as_str() {
        "live" => "W toku",
        "ended" => "Zakończono",
        "cancelled" => "Odwołano",
        _ => "Nadchodzące",
    };
    items.extend(copy(
        &format!("{state} · {repeat} · {} · {seats}", e.time_zone),
        w,
    ));
    if let Some(pos) = e.my_position {
        items.push((format!("Pozycja na liście · {pos}"), Pick::Info));
    }
    if e.announce_message_id.is_some() {
        items.push(("Ogłoszono na kanale".into(), Pick::Info));
    }
    items.push(call(
        "Uczestnicy i lista oczekujących",
        Calendar::People(e.version(), None),
    ));
    if matches!(e.state.as_str(), "upcoming" | "live") {
        items.push(call("Edytuj wydarzenie", Calendar::Edit(Some(e.version()))));
        items.push(item("Odwołaj…", Step::Cancel(e.name.clone(), e.version())));
    }
    items.push(call("Odśwież", Calendar::Get(e.id.clone())));
}
pub(super) fn people(t: &mut Tools, page: Page) {
    let Some(v) = page.event else { return };
    let mut rows = vec![call("Wróć do wydarzenia", Calendar::Get(v.id.clone()))];
    if page.people.is_empty() {
        rows.push(("Brak zapisów".into(), Pick::Info))
    }
    for p in page.people {
        let prefix = match p.position {
            Some(pos) => format!("Czeka · {pos}"),
            None => "Zapisano".into(),
        };
        rows.push((format!("{prefix} · {}", p.user.display_name), Pick::Info));
    }
    if let Some(cursor) = page.next_cursor {
        rows.push(call("Następne osoby", Calendar::People(v, Some(cursor))))
    }
    t.show("Uczestnicy", "", rows)
}
pub(super) fn editor(t: &mut Tools, editor: Editor) {
    let event = editor.event.as_ref();
    let options = Options {
        repeat: event
            .and_then(|e| REPEAT.iter().position(|r| r.0 == e.repeat))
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
        "Nazwa",
        "Miejsce poza głosem",
        "Od · w strefie IANA",
        "Do · w strefie IANA",
        "Opis",
        "Strefa IANA",
        "Limit miejsc",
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
        format!("Powtarzanie · {}", REPEAT[opts.repeat].1),
        ChoiceKind::Repeat,
    ));
    items.push(action(
        format!("Głos · {}", name(&opts.voice, "poza kanałem")),
        ChoiceKind::Voice,
    ));
    if opts
        .editor
        .event
        .as_ref()
        .is_none_or(|e| e.announce_message_id.is_none())
    {
        items.push(action(
            format!("Ogłoszenie · {}", name(&opts.announce, "bez ogłoszenia")),
            ChoiceKind::Announce,
        ))
    }
    items.push(action("Zapisz wydarzenie".into(), ChoiceKind::Submit));
    items.push(request("Wróć", Request::Events));
    t.show("Wydarzenie · RRRR-MM-DD GG:MM", "", items);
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
        let mut rows = vec![call("Wróć", Calendar::Get(v.id.clone()))];
        admin::bots::info(
            &mut rows,
            &format!("Odwołać wydarzenie „{name}” wraz z kolejnymi terminami?"),
            w,
        );
        rows.push(call("Odwołaj wydarzenie", Calendar::Cancel(v)));
        t.show("Potwierdzenie", "", rows);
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
        ChoiceKind::Repeat => opts.repeat = (opts.repeat + 1) % REPEAT.len(),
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
                .map_err(|e| t.error = e.into())
                .ok()?;
            let end = if end.is_empty() {
                end
            } else {
                clock::to_utc_in(&end, &zone)
                    .map_err(|e| t.error = e.into())
                    .ok()?
            };
            let seats = if limit.is_empty() {
                None
            } else if let Ok(n) = limit.parse::<u32>()
                && n > 0
            {
                Some(n)
            } else {
                t.error = "Wpisz dodatnią liczbę miejsc lub pozostaw puste pole.".into();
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
                    repeat: REPEAT[opts.repeat].0.into(),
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
