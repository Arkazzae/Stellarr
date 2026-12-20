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
    request("Właściciel · boty i webhooki", Request::Ownership(None))
}
pub(super) fn show(t: &mut Tools, view: View, w: u32) {
    let View::Review(data) = view else {
        t.show("Zapisano zmianę", "", vec![]);
        return;
    };
    let mut rows = vec![
        request("Wróć do ustawień", Request::Menu),
        bots::menu(),
        webhooks::menu(),
    ];
    bots::info(
        &mut rows,
        &format!("Własność serwera · {}", data.server.name),
        w,
    );
    for member in data.people {
        rows.push(local(
            format!("Przekaż @{}…", member.user.username),
            Step::Review(Change::Transfer(data.server.clone(), member)),
        ));
    }
    rows.push(local(
        "Usuń serwer…",
        Step::Review(Change::Delete(data.server)),
    ));
    t.show("Właściciel serwera", "", rows)
}
pub(crate) fn choose(t: &mut Tools, step: Step, w: u32) {
    let mut rows = vec![menu()];
    rows[0].0 = "Anuluj".into();
    let (change, verified) = match step {
        Step::Review(change) => (change, None),
        Step::Verify(change) => {
            let Some(v) = change.clone().verify(&t.edit.body) else {
                t.error = "Wpisz dokładnie podany tekst.".into();
                return;
            };
            (change, Some(v))
        }
    };
    let (server,button,warning)=match &change{
        Change::Delete(s)=>(s,"Usuń serwer","Serwer i jego zawartość zostaną trwale usunięte. Serwer główny instancji jest chroniony.".to_owned()),
        Change::Transfer(s,m)=>(s,"Przekaż własność",format!("Nowy właściciel · @{} · {} · {}. Utracisz kontrolę nad serwerem i możesz stracić dostęp do kanałów. Na serwerze głównym przekazujesz też kontrolę nad instancją.",m.user.username,m.user.display_name,m.user.id)),
    };
    bots::info(
        &mut rows,
        &format!("{} · {} · {warning}", server.name, server.id),
        w,
    );
    if let Some(v) = verified {
        rows.push(request(button, Request::Ownership(Some(Box::new(v)))));
        t.show("Ostateczna decyzja", "", rows)
    } else {
        bots::info(
            &mut rows,
            &format!("Wpisz dokładnie „{}”", change.phrase()),
            w,
        );
        rows.push(local("Sprawdź wpisany tekst", Step::Verify(change)));
        t.show("Potwierdzenie", "Tekst potwierdzenia", rows)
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
