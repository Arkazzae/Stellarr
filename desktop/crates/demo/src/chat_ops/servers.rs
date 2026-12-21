pub(super) mod import;
use super::*;
use stellarr_client::chat_ops::servers::{NewServer, Request, View};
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
    local(
        tr!(
            "Serwery · znajdź lub utwórz",
            "Find or create servers",
            "Server suchen oder erstellen"
        ),
        Step::Menu,
    )
}
/// The Discord import's first row, for the create dialog's button.
pub(super) fn import_entry() -> Choice {
    import::menu()
}
pub(super) fn show(t: &mut Tools, view: View) {
    match view {
        View::Import(reply) => import::receive(t, *reply),
        View::Public(servers) => {
            let title = if servers.is_empty() {
                tr!(
                    "Brak nowych serwerów",
                    "No new servers",
                    "Keine neuen Server"
                )
            } else {
                web!("shell.publicServers")
            };
            let mut rows: Vec<_> = servers
                .into_iter()
                .map(|s| local(s.name.clone(), Step::Join(s.id, s.name)))
                .collect();
            rows.push(menu());
            t.show(title, "", rows)
        }
        View::Joined(s) => t.show(
            tr!(
                "Serwer na liście",
                "Server already listed",
                "Server bereits gelistet"
            ),
            "",
            vec![
                (
                    tr_fmt!(
                        "{} · wybierz na pasku serwerów",
                        "{} · select in server bar",
                        "{} · in Serverleiste wählen",
                        s.name
                    ),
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
                tr!("Serwery", "Servers", "Server"),
                "",
                vec![
                    run(
                        tr!(
                            "Odkryj publiczne serwery",
                            "Explore public servers",
                            "Öffentliche Server finden"
                        ),
                        Op::Servers(Request::Discover),
                    ),
                    local(
                        tr!(
                            "Dołącz z zaproszeniem",
                            "Join with an invite",
                            "Mit Einladung beitreten"
                        ),
                        Step::Invite,
                    ),
                    local(
                        tr!(
                            "Utwórz prywatny serwer",
                            "Create private server",
                            "Privaten Server erstellen"
                        ),
                        Step::Create,
                    ),
                    import::menu(),
                ],
            );
            return;
        }
        Step::Invite | Step::Create => {
            let create = matches!(step, Step::Create);
            let (title, hint) = if create {
                (
                    tr!("Prywatny serwer", "Private server", "Privater Server"),
                    web!("shell.searchServersPlaceholder"),
                )
            } else {
                (
                    tr!(
                        "Dołącz z zaproszeniem",
                        "Join with an invite",
                        "Mit Einladung beitreten"
                    ),
                    web!("stage.previewCode"),
                )
            };
            t.show(
                title,
                hint,
                vec![
                    local(web!("shell.createServerNext"), Step::Check(create)),
                    if create { import::menu() } else { menu() },
                ],
            );
            return;
        }
        Step::Check(create) => {
            let text = t.edit.body.trim();
            if text.is_empty() {
                t.error = tr!("Uzupełnij pole.", "Fill in the field.", "Feld ausfüllen.").into();
                return;
            }
            if create {
                (
                    tr_fmt!(
                        "Utworzyć prywatny serwer „{text}”?",
                        "Create private server “{text}”?",
                        "Privaten Server „{text}“ erstellen?"
                    ),
                    Request::Create(Box::new(NewServer::named(text))),
                )
            } else {
                (
                    tr_fmt!(
                        "Dołączyć z kodem {text}?",
                        "Join with code {text}?",
                        "Mit Code {text} beitreten?"
                    ),
                    Request::Invite(text.into()),
                )
            }
        }
        Step::Join(id, name) => (
            tr_fmt!(
                "Dołączyć do „{name}”?",
                "Join “{name}”?",
                "„{name}“ beitreten?"
            ),
            Request::Join(id),
        ),
    };
    t.show(
        label,
        "",
        vec![
            local(web!("friends.cancel"), Step::Menu),
            run(web!("e2ee.card.confirm"), Op::Servers(req)),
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
