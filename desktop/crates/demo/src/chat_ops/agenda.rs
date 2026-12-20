use super::*;
use stellarr_client::chat_ops::agenda::{Activity, Meeting, Request, Scheduled, View, utc_after};

#[derive(Clone)]
pub(super) enum Step {
    Activity(Activity),
    Event,
    Message(Option<Scheduled>),
    Submit(Option<String>),
    Create,
    Detail(Meeting),
    Confirm(String, Request),
}
fn local(label: impl Into<String>, step: Step) -> Choice {
    (label.into(), Pick::Agenda(Box::new(step)))
}
fn request(label: impl Into<String>, req: Request) -> Choice {
    run(label, Op::Agenda(req))
}
pub(super) fn menu() -> [Choice; 4] {
    [
        request("Powiadomienia", Request::Inbox(None)),
        request("Zaplanowane wiadomości", Request::Schedule),
        request("Wydarzenia", Request::Events),
        request("Katalog aktywności", Request::Catalogue),
    ]
}
fn copy(text: &str, width: u32) -> Vec<Choice> {
    wrap(text, 15, width.saturating_sub(80).clamp(100, 480))
        .filter(|line| !line.is_empty())
        .map(|line| (line.into(), Pick::Copy(line.into())))
        .collect()
}
fn stamp(value: &str) -> String {
    value.get(..16).unwrap_or(value).replace('T', " ")
}
pub(super) fn show(t: &mut Tools, view: View, width: u32) {
    let inbox = request("Wróć do powiadomień", Request::Inbox(None));
    let events = request("Wszystkie wydarzenia", Request::Events);
    let mut items = vec![];
    let title = match view {
        View::Catalogue(catalogue) => {
            items.extend(copy(
                "Tylko podgląd. Uruchamianie aktywności jest dostępne w przeglądarce.",
                width,
            ));
            for a in catalogue.activities {
                let state = if a.running { " · trwa" } else { "" };
                items.push(local(
                    format!("{} · {}{state}", a.name, a.version),
                    Step::Activity(a),
                ));
            }
            for name in catalogue.voice_only {
                items.extend(copy(&format!("{name} · tylko na kanale głosowym"), width));
            }
            items.push(request("Odśwież", Request::Catalogue));
            "Katalog aktywności".into()
        }
        View::Inbox(page) => {
            if page.unread_count > 0 {
                items.push(request(
                    "Oznacz wszystkie jako przeczytane",
                    Request::ReadAll,
                ));
            }
            for n in page.items {
                items.push(request(
                    format!(
                        "{}{}",
                        if n.read_at.is_none() { "●  " } else { "" },
                        n.title
                    ),
                    Request::Read(n.id),
                ));
            }
            if let Some(next) = page.next_before_sequence {
                items.push(request("Starsze powiadomienia", Request::Inbox(Some(next))))
            }
            items.push(request("Odśwież", Request::Inbox(None)));
            format!("Powiadomienia · {} nowych", page.unread_count)
        }
        View::Notification(n) => {
            items.extend(copy(&n.body, width));
            items.push(inbox);
            n.title
        }
        View::Schedule(rows) => {
            items.push(local("+ Zaplanuj wiadomość", Step::Message(None)));
            for row in rows {
                let status = if row.state == "failed" {
                    "Błąd · "
                } else {
                    ""
                };
                items.push(local(
                    format!(
                        "{status}{} · {}",
                        stamp(&row.send_at),
                        row.content.as_deref().unwrap_or("Załącznik")
                    ),
                    Step::Message(Some(row)),
                ));
            }
            items.push(request("Odśwież", Request::Schedule));
            "Na tym kanale · UTC".into()
        }
        View::Events(rows) => {
            items.push(local("+ Utwórz wydarzenie", Step::Event));
            for e in rows {
                items.push(local(
                    format!("{} · {}", stamp(&e.starts_at), e.name),
                    Step::Detail(e),
                ))
            }
            items.push(request("Odśwież", Request::Events));
            "Wydarzenia · UTC".into()
        }
        View::Meeting(e) => {
            let mine = e.mine.as_deref().unwrap_or("none");
            let state = match mine {
                "signed" => "Zapisano",
                "waiting" => "Lista oczekujących",
                _ => "Bez zapisu",
            };
            items.extend(copy(
                &format!(
                    "{} UTC\n{}\n{}\n{}\n{state} · {} osób · {} czeka",
                    stamp(&e.starts_at),
                    e.ends_at
                        .as_deref()
                        .map(|s| format!("Do {} UTC", stamp(s)))
                        .unwrap_or_default(),
                    e.place.text.as_deref().unwrap_or("Kanał głosowy"),
                    e.description.as_deref().unwrap_or(""),
                    e.signed_up,
                    e.waiting
                ),
                width,
            ));
            if !matches!(e.state.as_str(), "ended" | "cancelled") {
                items.push(request(
                    if mine == "none" {
                        "Zapisz się"
                    } else {
                        "Wypisz się"
                    },
                    Request::Attend(e.id, e.occurrence_id, mine == "none"),
                ));
            }
            items.push(events);
            e.name
        }
        View::Changed(label, req) => {
            items.push(request("Odśwież listę", req));
            label.into()
        }
    };
    t.show(title, "", items)
}
pub(super) fn choose(t: &mut Tools, step: Step, width: u32) -> Option<Op> {
    let mut fields = vec![];
    let mut actions = vec![];
    let title = match step {
        Step::Activity(a) => {
            let mut rows = copy(a.description.as_deref().unwrap_or("Brak opisu"), width);
            rows.push(request("Wróć do katalogu", Request::Catalogue));
            t.show(format!("{} · {}", a.name, a.version), "", rows);
            return None;
        }
        Step::Message(row) => {
            let content = row
                .as_ref()
                .and_then(|m| m.content.clone())
                .unwrap_or_default();
            let at = row
                .as_ref()
                .map(|m| stamp(&m.send_at))
                .unwrap_or_else(|| utc_after(60));
            fields.extend([("Wiadomość", content), ("Termin UTC", at)]);
            actions.push(local(
                "Zapisz termin",
                Step::Submit(row.as_ref().map(|m| m.id.clone())),
            ));
            if let Some(m) = row {
                for (title, action) in [
                    (
                        "Wyślij zapisaną wersję teraz",
                        Request::SendNow(m.id.clone()),
                    ),
                    ("Usuń z kolejki", Request::Cancel(m.id)),
                ] {
                    actions.push(local(title, Step::Confirm(title.into(), action)));
                }
            }
            actions.push(request("Powrót", Request::Schedule));
            "Zaplanuj · RRRR-MM-DD GG:MM"
        }
        Step::Event => {
            fields.extend([
                ("Nazwa", String::new()),
                ("Miejsce", String::new()),
                ("Od UTC", utc_after(120)),
                ("Do UTC", utc_after(180)),
                ("Opis", String::new()),
            ]);
            actions.push(local("Utwórz wydarzenie", Step::Create));
            actions.push(request("Powrót", Request::Events));
            "Wydarzenie · RRRR-MM-DD GG:MM"
        }
        Step::Detail(event) => {
            show(t, View::Meeting(event), width);
            return None;
        }
        Step::Confirm(label, req) => {
            t.show(
                format!("{label}?"),
                "",
                vec![
                    request("Potwierdź", req),
                    request("Wróć", Request::Schedule),
                ],
            );
            return None;
        }
        Step::Submit(_) | Step::Create => {
            let mut fields = t.form.fields.iter().map(|f| f.body.trim().to_owned());
            return Some(Op::Agenda(match step {
                Step::Submit(id) => Request::Save(id, fields.next()?, fields.next()?),
                _ => Request::Create {
                    name: fields.next()?,
                    place: fields.next()?,
                    start: fields.next()?,
                    end: fields.next()?,
                    description: fields.next()?,
                },
            }));
        }
    };
    let mut choices = fields
        .iter()
        .enumerate()
        .map(|(i, (key, _))| ((*key).into(), Pick::Field(i)))
        .collect::<Vec<_>>();
    choices.extend(actions);
    t.show(title, "", choices);
    t.form.fields = fields
        .into_iter()
        .map(|(_, body)| Draft {
            caret: body.len(),
            body,
            anchor: None,
        })
        .collect();
    None
}
#[test]
fn scheduled_editor_submits_and_refreshes() {
    let mut scene = ChatScene::new(420, 640, 8);
    let t = &mut scene.tools;
    assert!(choose(t, Step::Message(None), 420).is_none());
    t.form.fields[0].body = "Lunch".into();
    let at = t.form.fields[1].body.clone();
    scene.choose(2);
    assert!(
        matches!(scene.take_action(), Some(Action::Chat(_,Op::Agenda(Request::Save(None,body,time)))) if body=="Lunch" && time==at)
    );
    scene.chat_result(
        scene.active,
        ResultView::Agenda(View::Changed("OK", Request::Schedule)),
    );
    assert!(matches!(
        scene.take_action(),
        Some(Action::Chat(_, Op::Agenda(Request::Schedule)))
    ));
}
