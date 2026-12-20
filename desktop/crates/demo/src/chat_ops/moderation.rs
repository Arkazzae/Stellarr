use super::*;
use stellarr_client::chat_ops::{
    admin::{Request, Role},
    moderation::{Member, Task, View},
};
#[derive(Clone)]
pub(super) struct Target {
    member: Member,
    roles: Arc<Vec<Role>>,
    assign: bool,
    kick: bool,
    ban: bool,
}
pub(super) fn task(name: impl Into<String>, value: Task) -> Choice {
    run(name, Op::Moderate(value))
}
pub(super) fn confirm(name: impl Into<String>, value: Task) -> Choice {
    let title = name.into();
    (title.clone(), Pick::Confirm(title, value))
}
impl Tools {
    pub(super) fn moderation(&mut self, view: View, me: &str) {
        match view {
            View::Members(members, roles, permissions) => {
                let can = |key: &str| permissions.iter().any(|k| k == key || k == "administrator");
                let roles = Arc::new(roles);
                let choices: Vec<_> = members
                    .into_iter()
                    .filter(|m| m.user.id != me)
                    .filter_map(|member| {
                        let role = roles.iter().find(|r| r.id == member.role_id)?;
                        if role.is_owner {
                            return None;
                        }
                        Some((
                            format!("{}   ·   {}", member.user.display_name, role.name),
                            Pick::Member(Box::new(Target {
                                member,
                                roles: roles.clone(),
                                assign: can("manageMembers"),
                                kick: can("moderateMembers"),
                                ban: can("manageBans"),
                            })),
                        ))
                    })
                    .collect();
                self.show(
                    if choices.is_empty() {
                        "Brak innych członków"
                    } else {
                        "Członkowie"
                    },
                    "",
                    choices,
                )
            }
            View::Friends(invite, server, people) => {
                let mut choices = vec![task("Wróć do zaproszeń", Task::Invites)];
                if people.is_empty() {
                    choices.push(("Brak znajomych".into(), Pick::Info))
                }
                for (user, joined) in people {
                    let person = format!("@{} · {}", user.username, user.display_name);
                    if joined {
                        choices.push((format!("Już na serwerze · {person}"), Pick::Info));
                    } else {
                        choices.push(confirm(
                            format!("Zaproś @{} na serwer {server}", user.username),
                            Task::SendInvite(invite.clone(), user.id),
                        ));
                        choices.push((user.display_name, Pick::Info));
                    }
                }
                self.show("Zaproś znajomych", "", choices)
            }
            View::Invites(invites) => {
                let mut choices = vec![];
                for item in invites {
                    let tag: String = item.id.chars().take(8).collect();
                    choices.push((
                        format!(
                            "Kopiuj · {tag} · {} · użycia {}",
                            item.created_by_name, item.uses
                        ),
                        Pick::Copy(item.url.clone()),
                    ));
                    choices.push(task(
                        format!("Zaproś znajomych… · {tag}"),
                        Task::InviteFriends(item.id.clone()),
                    ));
                    choices.push(confirm(
                        format!(
                            "Unieważnij · {tag} · {} · użycia {}",
                            item.created_by_name, item.uses
                        ),
                        Task::Revoke(item.id),
                    ));
                }
                self.show(
                    if choices.is_empty() {
                        "Brak aktywnych zaproszeń"
                    } else {
                        "Zaproszenia"
                    },
                    "",
                    choices,
                )
            }
            View::Created(invite) => self.show(
                "Utworzono zaproszenie",
                "",
                vec![("Kopiuj link do zaproszenia".into(), Pick::Copy(invite.url))],
            ),
            View::Bans(bans) => {
                let choices: Vec<_> = bans
                    .into_iter()
                    .map(|b| {
                        confirm(
                            format!("Odblokuj {}   ·   {}", b.display_name, b.reason),
                            Task::Unban(b.user_id),
                        )
                    })
                    .collect();
                self.show(
                    if choices.is_empty() {
                        "Brak blokad"
                    } else {
                        "Zablokowani członkowie"
                    },
                    "",
                    choices,
                )
            }
            View::Done => self.show(
                "Zapisano zmiany",
                "",
                vec![run("Wróć do ustawień", Op::Admin(Request::Menu))],
            ),
            View::ChannelDeleted => self.show("Usunięto kanał", "", vec![]),
        }
    }
    pub(super) fn member(&mut self, t: Target) {
        let user = t.member.user;
        let mut choices = vec![];
        if t.assign {
            for role in t
                .roles
                .iter()
                .filter(|r| !r.is_owner && r.id != t.member.role_id)
            {
                choices.push(confirm(
                    format!("Zastąp role: {} → {}", user.display_name, role.name),
                    Task::Assign(user.id.clone(), role.id.clone()),
                ));
            }
        }
        if t.kick {
            choices.push(confirm(
                format!("Usuń z serwera · {}", user.display_name),
                Task::Kick(user.id.clone()),
            ))
        }
        if t.ban {
            choices.push(confirm(
                format!("Zablokuj · {}", user.display_name),
                Task::Ban(user.id, String::new()),
            ))
        }
        self.show(user.display_name, "", choices)
    }
    pub(super) fn confirmation(&mut self, title: String, task: Task, width: u32) {
        if matches!(task, Task::SendInvite(..)) {
            let mut rows = vec![("Anuluj".into(), Pick::Close)];
            admin::bots::info(&mut rows, &title, width);
            rows.push(("Wyślij zaproszenie".into(), Pick::Apply(task)));
            self.show("Wysłać zaproszenie?", "", rows);
            return;
        }
        let hint = if matches!(task, Task::Ban(..)) {
            "Powód blokady (opcjonalnie)"
        } else {
            ""
        };
        self.show(
            title,
            hint,
            vec![
                ("Anuluj".into(), Pick::Close),
                ("Potwierdź".into(), Pick::Apply(task)),
            ],
        );
        self.choices.pop();
    }
}

#[test]
fn cancel_never_emits_mutation() {
    let mut scene = ChatScene::connected(420, 580, "S".into(), "Me".into(), vec!["general".into()]);
    for task in [
        Task::DeleteChannel("a".into()),
        Task::DeleteRole("role".into()),
        Task::Kick("x".into()),
        Task::Ban("y".into(), String::new()),
        Task::Revoke("key".into()),
    ] {
        scene
            .tools
            .confirmation("Potwierdzenie".into(), task.clone(), 420);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(scene.take_action().is_none());
        scene
            .tools
            .confirmation("Potwierdzenie".into(), task.clone(), 420);
        scene.event(Event::Key(Key::Down), 0);
        scene.event(Event::Key(Key::Escape), 0);
        assert!(scene.take_action().is_none());
        scene
            .tools
            .confirmation("Potwierdzenie".into(), task.clone(), 420);
        scene.event(Event::Key(Key::Down), 0);
        scene.event(Event::Key(Key::Enter), 0);
        assert_eq!(
            scene.take_action(),
            Some(Action::Chat(0, Op::Moderate(task)))
        );
        scene.chat_result(0, ResultView::Moderated(View::Done));
    }
}
