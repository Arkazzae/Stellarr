use super::*;
use stellarr_client::{
    chat_ops::admin::webhooks::{Action, Hook, View},
    social::Secret,
};
#[derive(Clone)]
pub(crate) enum Step {
    PickChannel(Vec<Channel>),
    Name(Channel, Option<Hook>),
    Edit(Channel, Hook),
    Review(Channel, Option<Hook>),
    Confirm(Channel, Action),
    Copy(Secret),
}
fn local(label: impl Into<String>, step: Step) -> Choice {
    (label.into(), Pick::Webhook(Box::new(step)))
}
pub(super) fn menu() -> Choice {
    request("Webhooki przychodzące", Request::Webhooks(Action::List))
}
pub(super) fn show(t: &mut Tools, view: View, w: u32) {
    let mut items = vec![];
    match view {
        View::List(list, rooms) => {
            if list.enabled && list.webhooks.len() < list.limit {
                items.push(local("+ Nowy webhook", Step::PickChannel(rooms.clone())))
            }
            if !list.enabled {
                bots::info(&mut items, "Instancja wyłączyła webhooki.", w)
            }
            let title = format!("Webhooki · {} / {}", list.webhooks.len(), list.limit);
            for h in list.webhooks {
                if let Some(room) = rooms.iter().find(|r| r.id == h.channel_id) {
                    items.push(local(
                        format!("#{} · {}", room.name, h.name),
                        Step::Edit(room.clone(), h),
                    ));
                }
            }
            items.push(menu());
            t.show(title, "", items)
        }
        View::Saved => t.show("Zapisano zmianę", "", vec![menu()]),
        View::Issued(h, url) => {
            items.push(("Zamknij bez kopiowania".into(), Pick::Close));
            bots::info(
                &mut items,
                &format!(
                    "{} · Adres będzie dostępny tylko teraz. Każdy, kto go zna, może wysyłać wiadomości. Schowek i jego historia mogą zachować adres. Po użyciu wyczyść schowek.",
                    h.name
                ),
                w,
            );
            items.push(local("Kopiuj adres i zamknij", Step::Copy(url)));
            t.show("Prywatny adres webhooka", "", items)
        }
    }
}
pub(crate) fn choose(t: &mut Tools, step: Step, w: u32, sharing: bool) -> Option<String> {
    let mut items = vec![menu()];
    match step {
        Step::PickChannel(rooms) => {
            for room in rooms {
                items.push(local(format!("#{}", room.name), Step::Name(room, None)))
            }
            t.show("Wybierz kanał", "", items)
        }
        Step::Name(room, h) => {
            let title = format!("#{}", room.name);
            let name = h.as_ref().map(|h| h.name.clone()).unwrap_or_default();
            t.show(
                title,
                "Nazwa webhooka",
                vec![local("Dalej", Step::Review(room, h)), menu()],
            );
            t.edit.insert(&name)
        }
        Step::Edit(room, h) => {
            bots::info(
                &mut items,
                &format!("#{} · {} · utworzono {}", room.name, h.name, h.created_at),
                w,
            );
            if let Some(at) = &h.rotated_at {
                bots::info(&mut items, &format!("Ostatnia zmiana adresu · {at}"), w)
            }
            items.push(local(
                "Zmień nazwę",
                Step::Name(room.clone(), Some(h.clone())),
            ));
            items.push(local(
                "Wymień adres…",
                Step::Confirm(room.clone(), Action::Rotate(h.clone())),
            ));
            items.push(local("Usuń…", Step::Confirm(room, Action::Delete(h))));
            t.show("Webhook", "", items)
        }
        Step::Review(room, h) => {
            let name = t.edit.body.trim().to_owned();
            if name.is_empty() {
                t.error = "Wpisz nazwę webhooka.".into();
                return None;
            }
            let action = match h {
                Some(h) => Action::Rename(h, name),
                None => Action::Create(room.id.clone(), name),
            };
            return choose(t, Step::Confirm(room, action), w, sharing);
        }
        Step::Confirm(room, action) => {
            let (button, summary) = match &action {
                Action::Create(_, name) => ("Utwórz", format!("Nowy webhook · {name}")),
                Action::Rename(h, name) => ("Zmień nazwę", format!("{} → {name}", h.name)),
                Action::Rotate(h) => (
                    "Wymień adres",
                    format!(
                        "{} · Dotychczasowy adres natychmiast przestanie działać.",
                        h.name
                    ),
                ),
                Action::Delete(h) => (
                    "Usuń webhook",
                    format!("{} · Usunięcie trwale wyłączy ten adres.", h.name),
                ),
                _ => return None,
            };
            items[0].0 = "Anuluj".into();
            bots::info(&mut items, &format!("#{} · {summary}", room.name), w);
            items.push(request(button, Request::Webhooks(action)));
            t.show("Potwierdź zmianę", "", items)
        }
        Step::Copy(secret) => {
            if sharing {
                t.error = "Zakończ udostępnianie ekranu.".into();
                return None;
            }
            *t = Tools::default();
            return Some(secret.reveal().to_owned());
        }
    }
    None
}
#[test]
fn secret_hidden_until_explicit_copy_without_capture() {
    let mut t = Tools::default();
    let h = Hook {
        id: "w".into(),
        name: "Deploy".into(),
        channel_id: "r".into(),
        created_at: String::new(),
        rotated_at: None,
    };
    show(
        &mut t,
        View::Issued(h, Secret::new("hidden-value".into())),
        320,
    );
    assert!(t.choices.iter().all(|(s, _)| !s.contains("hidden-value")));
    assert!(matches!(t.choices[t.selected].1, Pick::Close));
    let Pick::Webhook(step) = t.choices[t.choices.len() - 2].1.clone() else {
        panic!()
    };
    assert!(choose(&mut t, *step.clone(), 320, true).is_none());
    assert!(t.is_open());
    assert_eq!(
        choose(&mut t, *step, 320, false).as_deref(),
        Some("hidden-value")
    );
    assert!(!t.is_open())
}
