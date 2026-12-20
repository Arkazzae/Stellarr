use super::*;
use stellarr_client::chat_ops::servers::{Request, View};
#[derive(Clone)]
pub(super) enum Step {
    Menu,
    Invite,
    Create,
    Check(bool),
    Join(String, String),
}
fn local(label: impl Into<String>, step: Step) -> Choice {
    (label.into(), Pick::Servers(step))
}
pub(super) fn menu() -> Choice {
    local("Serwery · znajdź lub utwórz", Step::Menu)
}
pub(super) fn show(t: &mut Tools, view: View) {
    match view {
        View::Public(servers) => {
            let title = if servers.is_empty() {
                "Brak nowych serwerów"
            } else {
                "Publiczne serwery"
            };
            let mut rows: Vec<_> = servers
                .into_iter()
                .map(|s| local(s.name.clone(), Step::Join(s.id, s.name)))
                .collect();
            rows.push(menu());
            t.show(title, "", rows)
        }
        View::Joined(s) => t.show(
            "Serwer na liście",
            "",
            vec![
                (
                    format!("{} · wybierz na pasku serwerów", s.name),
                    Pick::Close,
                ),
                menu(),
            ],
        ),
    }
}
pub(super) fn choose(t: &mut Tools, step: Step) {
    let (label, req) = match step {
        Step::Menu => {
            t.show(
                "Serwery",
                "",
                vec![
                    run("Odkryj publiczne serwery", Op::Servers(Request::Discover)),
                    local("Dołącz z zaproszeniem", Step::Invite),
                    local("Utwórz prywatny serwer", Step::Create),
                ],
            );
            return;
        }
        Step::Invite | Step::Create => {
            let create = matches!(step, Step::Create);
            let (title, hint) = if create {
                ("Prywatny serwer", "Nazwa serwera")
            } else {
                ("Dołącz z zaproszeniem", "Kod zaproszenia")
            };
            t.show(
                title,
                hint,
                vec![local("Dalej", Step::Check(create)), menu()],
            );
            return;
        }
        Step::Check(create) => {
            let text = t.edit.body.trim();
            if text.is_empty() {
                t.error = "Uzupełnij pole.".into();
                return;
            }
            if create {
                (
                    format!("Utworzyć prywatny serwer „{text}”?"),
                    Request::Create(text.into()),
                )
            } else {
                (
                    format!("Dołączyć z kodem {text}?"),
                    Request::Invite(text.into()),
                )
            }
        }
        Step::Join(id, name) => (format!("Dołączyć do „{name}”?"), Request::Join(id)),
    };
    t.show(
        label,
        "",
        vec![
            local("Anuluj", Step::Menu),
            run("Potwierdź", Op::Servers(req)),
        ],
    )
}
impl ChatScene {
    pub fn add_server(&mut self, name: String) {
        self.shell.servers.push(name)
    }
}
#[test]
fn membership_requires_explicit_confirmation() {
    let mut t = Tools::default();
    choose(&mut t, Step::Invite);
    t.edit.body = "  code  ".into();
    choose(&mut t, Step::Check(false));
    assert!(matches!(t.choices[t.selected].1, Pick::Servers(Step::Menu)));
    assert!(
        matches!(&t.choices[1].1,Pick::Run(Op::Servers(Request::Invite(code))) if code=="code")
    );
}
