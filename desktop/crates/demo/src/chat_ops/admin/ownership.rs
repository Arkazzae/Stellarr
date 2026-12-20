use super::*;
use stellarr_client::chat_ops::admin::ownership::{Change, View};

#[derive(Clone)]
pub(crate) enum Step {
    Review(Change),
    Verify(Change),
}
fn local(label: impl Into<String>, step: Step) -> Choice {
    (label.into(), Pick::Ownership(Box::new(step)))
}
pub(super) fn menu() -> Choice {
    request(
        tr!(
            "Właściciel · boty i webhooki",
            "Owner · bots and webhooks",
            "Inhaber · Bots und Webhooks"
        ),
        Request::Ownership(None),
    )
}
pub(super) fn show(t: &mut Tools, view: View, w: u32) {
    let View::Review(data) = view else {
        t.show(
            tr!("Zapisano zmianę", "Change saved", "Änderung gespeichert"),
            "",
            vec![],
        );
        return;
    };
    let mut rows = vec![
        request(
            tr!(
                "Wróć do ustawień",
                "Back to settings",
                "Zurück zu Einstellungen"
            ),
            Request::Menu,
        ),
        bots::menu(),
        webhooks::menu(),
    ];
    bots::info(
        &mut rows,
        &tr_fmt!(
            "Własność serwera · {}",
            "Server ownership · {}",
            "Serverinhaberschaft · {}",
            data.server.name
        ),
        w,
    );
    for member in data.people {
        rows.push(local(
            tr_fmt!(
                "Przekaż @{}…",
                "Transfer to @{}…",
                "An @{} übertragen…",
                member.user.username
            ),
            Step::Review(Change::Transfer(data.server.clone(), member)),
        ));
    }
    rows.push(local(
        tr!("Usuń serwer…", "Delete server…", "Server löschen…"),
        Step::Review(Change::Delete(data.server)),
    ));
    t.show(
        tr!("Właściciel serwera", "Server owner", "Serverinhaber"),
        "",
        rows,
    )
}
pub(crate) fn choose(t: &mut Tools, step: Step, w: u32) {
    let mut rows = vec![menu()];
    rows[0].0 = web!("friends.cancel").into();
    let (change, verified) = match step {
        Step::Review(change) => (change, None),
        Step::Verify(change) => {
            let Some(v) = change.clone().verify(&t.edit.body) else {
                t.error = tr!(
                    "Wpisz dokładnie podany tekst.",
                    "Enter the exact text shown.",
                    "Text genau wie angezeigt eingeben."
                )
                .into();
                return;
            };
            (change, Some(v))
        }
    };
    let (server,button,warning)=match &change{
        Change::Delete(s)=>(s,web!("srv.delete.button"),tr!("Serwer i jego zawartość zostaną trwale usunięte. Serwer główny instancji jest chroniony.", "The server and its content will be permanently deleted. The primary server is protected.", "Der Server und seine Inhalte werden dauerhaft gelöscht. Der Hauptserver ist geschützt.").to_owned()),
        Change::Transfer(s,m)=>(s,tr!("Przekaż własność", "Transfer ownership", "Eigentum übertragen"),tr_fmt!("Nowy właściciel · @{} · {} · {}. Utracisz kontrolę nad serwerem i możesz stracić dostęp do kanałów. Na serwerze głównym przekazujesz też kontrolę nad instancją.", "New owner · @{} · {} · {}. You will lose control of the server and may lose channel access. Transferring the primary server also transfers control of the instance.", "Neuer Inhaber · @{} · {} · {}. Du verlierst die Kontrolle über den Server und eventuell den Kanalzugriff. Beim Hauptserver überträgst du auch die Kontrolle über die Instanz.",m.user.username,m.user.display_name,m.user.id)),
    };
    bots::info(
        &mut rows,
        &format!("{} · {} · {warning}", server.name, server.id),
        w,
    );
    if let Some(v) = verified {
        rows.push(request(button, Request::Ownership(Some(Box::new(v)))));
        t.show(
            tr!(
                "Ostateczna decyzja",
                "Final decision",
                "Endgültige Entscheidung"
            ),
            "",
            rows,
        )
    } else {
        bots::info(
            &mut rows,
            &tr_fmt!(
                "Wpisz dokładnie „{}”",
                "Type “{}” exactly",
                "Genau „{}“ eingeben",
                change.phrase()
            ),
            w,
        );
        rows.push(local(
            tr!(
                "Sprawdź wpisany tekst",
                "Verify entered text",
                "Eingabe prüfen"
            ),
            Step::Verify(change),
        ));
        t.show(
            tr!("Potwierdzenie", "Confirmation", "Bestätigung"),
            tr!(
                "Tekst potwierdzenia",
                "Confirmation text",
                "Bestätigungstext"
            ),
            rows,
        )
    }
}
#[test]
fn deletion_requires_exact_phrase_and_second_confirmation() {
    use stellarr_client::chat_ops::admin::ownership::ServerKey;
    let change = Change::Delete(ServerKey {
        id: "s".into(),
        name: "Crew".into(),
    });
    let mut t = Tools::default();
    choose(&mut t, Step::Review(change.clone()), 320);
    choose(&mut t, Step::Verify(change.clone()), 320);
    let destructive = |t: &Tools| {
        t.choices
            .iter()
            .any(|(_, p)| matches!(p, Pick::Run(Op::Admin(Request::Ownership(Some(_))))))
    };
    assert!(!destructive(&t));
    t.edit.insert("USUŃ Crew");
    choose(&mut t, Step::Verify(change), 320);
    assert!(destructive(&t));
    assert_eq!(t.choices[t.selected].0, "Anuluj");
}
