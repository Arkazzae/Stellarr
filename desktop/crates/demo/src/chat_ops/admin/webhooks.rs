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
    request(
        tr!(
            "Webhooki przychodzące",
            "Incoming webhooks",
            "Eingehende Webhooks"
        ),
        Request::Webhooks(Action::List),
    )
}
pub(super) fn show(t: &mut Tools, view: View, w: u32) {
    let mut items = vec![];
    match view {
        View::List(list, rooms) => {
            if list.enabled && list.webhooks.len() < list.limit {
                items.push(local(
                    tr!("+ Nowy webhook", "+ New webhook", "+ Neuer Webhook"),
                    Step::PickChannel(rooms.clone()),
                ))
            }
            if !list.enabled {
                bots::info(
                    &mut items,
                    tr!(
                        "Instancja wyłączyła webhooki.",
                        "Webhooks disabled on this instance.",
                        "Webhooks auf dieser Instanz deaktiviert."
                    ),
                    w,
                )
            }
            let title = tr_fmt!(
                "Webhooki · {} / {}",
                "Webhooks · {} / {}",
                "Webhooks · {} / {}",
                list.webhooks.len(),
                list.limit
            );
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
        View::Saved => t.show(
            tr!("Zapisano zmianę", "Change saved", "Änderung gespeichert"),
            "",
            vec![menu()],
        ),
        View::Issued(h, url) => {
            items.push((
                tr!(
                    "Zamknij bez kopiowania",
                    "Close without copying",
                    "Ohne Kopieren schließen"
                )
                .into(),
                Pick::Close,
            ));
            bots::info(
                &mut items,
                &tr_fmt!(
                    "{} · Adres będzie dostępny tylko teraz. Każdy, kto go zna, może wysyłać wiadomości. Schowek i jego historia mogą zachować adres. Po użyciu wyczyść schowek.",
                    "{} · This URL is shown only once. Anyone with it can post messages. Clipboard history may retain it. Clear the clipboard after use.",
                    "{} · Diese URL wird nur einmal angezeigt. Wer sie kennt, kann Nachrichten senden. Die Zwischenablage kann sie im Verlauf speichern. Nach Gebrauch leeren.",
                    h.name
                ),
                w,
            );
            items.push(local(
                tr!(
                    "Kopiuj adres i zamknij",
                    "Copy URL and close",
                    "URL kopieren und schließen"
                ),
                Step::Copy(url),
            ));
            t.show(
                tr!(
                    "Prywatny adres webhooka",
                    "Private webhook URL",
                    "Private Webhook-URL"
                ),
                "",
                items,
            )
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
            t.show(
                tr!("Wybierz kanał", "Choose channel", "Kanal wählen"),
                "",
                items,
            )
        }
        Step::Name(room, h) => {
            let title = format!("#{}", room.name);
            let name = h.as_ref().map(|h| h.name.clone()).unwrap_or_default();
            t.show(
                title,
                tr!("Nazwa webhooka", "Webhook name", "Webhook-Name"),
                vec![
                    local(web!("shell.createServerNext"), Step::Review(room, h)),
                    menu(),
                ],
            );
            t.edit.insert(&name)
        }
        Step::Edit(room, h) => {
            bots::info(
                &mut items,
                &tr_fmt!(
                    "#{} · {} · utworzono {}",
                    "#{} · {} · created {}",
                    "#{} · {} · erstellt {}",
                    room.name,
                    h.name,
                    h.created_at
                ),
                w,
            );
            if let Some(at) = &h.rotated_at {
                bots::info(
                    &mut items,
                    &tr_fmt!(
                        "Ostatnia zmiana adresu · {at}",
                        "URL last changed · {at}",
                        "Letzte URL-Änderung · {at}"
                    ),
                    w,
                )
            }
            items.push(local(
                web!("srv.webhooks.rename"),
                Step::Name(room.clone(), Some(h.clone())),
            ));
            items.push(local(
                tr!("Wymień adres…", "Rotate URL…", "URL erneuern…"),
                Step::Confirm(room.clone(), Action::Rotate(h.clone())),
            ));
            items.push(local(
                tr!("Usuń…", "Delete…", "Löschen…"),
                Step::Confirm(room, Action::Delete(h)),
            ));
            t.show("Webhook", "", items)
        }
        Step::Review(room, h) => {
            let name = t.edit.body.trim().to_owned();
            if name.is_empty() {
                t.error = tr!(
                    "Wpisz nazwę webhooka.",
                    "Enter webhook name.",
                    "Webhook-Namen eingeben."
                )
                .into();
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
                Action::Create(_, name) => (
                    tr!("Utwórz", "Create", "Erstellen"),
                    tr_fmt!(
                        "Nowy webhook · {name}",
                        "New webhook · {name}",
                        "Neuer Webhook · {name}"
                    ),
                ),
                Action::Rename(h, name) => {
                    (web!("srv.webhooks.rename"), format!("{} → {name}", h.name))
                }
                Action::Rotate(h) => (
                    web!("srv.webhooks.rotate.confirm"),
                    tr_fmt!(
                        "{} · Dotychczasowy adres natychmiast przestanie działać.",
                        "{} · The current URL will stop working immediately.",
                        "{} · Die bisherige URL wird sofort ungültig.",
                        h.name
                    ),
                ),
                Action::Delete(h) => (
                    tr!("Usuń webhook", "Delete webhook", "Webhook löschen"),
                    tr_fmt!(
                        "{} · Usunięcie trwale wyłączy ten adres.",
                        "{} · Deletion permanently disables this URL.",
                        "{} · Das Löschen deaktiviert diese URL dauerhaft.",
                        h.name
                    ),
                ),
                _ => return None,
            };
            items[0].0 = web!("friends.cancel").into();
            bots::info(&mut items, &format!("#{} · {summary}", room.name), w);
            items.push(request(button, Request::Webhooks(action)));
            t.show(
                tr!("Potwierdź zmianę", "Confirm change", "Änderung bestätigen"),
                "",
                items,
            )
        }
        Step::Copy(secret) => {
            if sharing {
                t.error = tr!(
                    "Zakończ udostępnianie ekranu.",
                    "Stop screen sharing.",
                    "Bildschirmfreigabe beenden."
                )
                .into();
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
