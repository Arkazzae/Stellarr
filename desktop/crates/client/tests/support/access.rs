use super::*;
use stellarr_client::chat_ops::{
    Op, ResultView,
    admin::{
        Panel, Request,
        access::{Action, Rule, Subject, Target, View},
    },
};

pub(super) async fn exercise(reader: &mut Reader, channel: String, role: String) {
    let op = |action| Op::Admin(Request::Access(action));
    let section = std::cell::RefCell::new(None);
    reader
        .operation(op(Action::Section(None, "News".into())), |r| {
            let ResultView::Admin(Panel::Access(View::Section(s))) = r else {
                return false;
            };
            section.replace(Some(s.id.clone()));
            s.name == "News"
        })
        .await;
    let section = section.into_inner().unwrap();
    reader
        .operation(
            op(Action::Section(Some(section.clone()), "Archive".into())),
            |r| matches!(r,ResultView::Admin(Panel::Access(View::Section(s))) if s.name=="Archive"),
        )
        .await;
    for target in [Target::Section(section.clone()), Target::Channel(channel)] {
        for enabled in [true, false] {
            let rule = Rule {
                subject: Subject::Role {
                    role_id: role.clone(),
                },
                allow: if enabled {
                    vec!["viewChannel".into()]
                } else {
                    vec![]
                },
                deny: if enabled {
                    vec!["sendMessages".into()]
                } else {
                    vec![]
                },
            };
            reader
                .operation(
                    op(Action::Save(target.clone(), rule.clone())),
                    |r| matches!(r,ResultView::Admin(Panel::Access(View::Saved(t,who))) if t==&target && who==&rule.subject),
                )
                .await;
            reader
                .operation(op(Action::List(target.clone())), |r| {
                    let ResultView::Admin(Panel::Access(View::Rules(t, _, roles, rules))) = r
                    else {
                        return false;
                    };
                    t == &target
                        && roles.iter().any(|r| r.id == role)
                        && rules.iter().find(|r| r.subject == rule.subject)
                            == enabled.then_some(&rule)
                })
                .await;
        }
    }
    let other = std::cell::RefCell::new(None);
    reader
        .operation(op(Action::Section(None, "Second".into())), |v| {
            let ResultView::Admin(Panel::Access(View::Section(s))) = v else {
                return false;
            };
            other.replace(Some(s.clone()));
            true
        })
        .await;
    let other = other.into_inner().unwrap();
    let layout = std::cell::RefCell::new(None);
    reader
        .operation(op(Action::Arrange(other.clone())), |v| {
            let ResultView::Admin(Panel::Access(View::Layout(rows, i))) = v else {
                return false;
            };
            layout.replace(Some((rows.clone(), *i)));
            *i > 0 && rows[*i - 1].id == section
        })
        .await;
    let (rows, index) = layout.into_inner().unwrap();
    reader
        .operation(op(Action::Shift(rows, index, true)), |v| {
            let ResultView::Admin(Panel::Access(View::Layout(rows, i))) = v else {
                return false;
            };
            *i == index - 1 && rows[*i] == other
        })
        .await;
    reader
        .operation(op(Action::Arrange(other.clone())), |v| {
            let ResultView::Admin(Panel::Access(View::Layout(rows, i))) = v else {
                return false;
            };
            *i == index - 1 && rows[index].id == section
        })
        .await;
    reader
        .operation(op(Action::Delete(other.clone())), |v| {
            matches!(v, ResultView::Admin(Panel::Access(View::Deleted)))
        })
        .await;
    reader
        .operation(
            Op::Admin(Request::Menu),
            |v| matches!(v,ResultView::Admin(Panel::Menu(m)) if !m.sections.contains(&other)),
        )
        .await;
    reader
        .operation(
            op(Action::Audit(None)),
            |r| matches!(r,ResultView::Admin(Panel::Access(View::Audit(rows))) if !rows.is_empty()),
        )
        .await;
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API"]
async fn member_overrides() {
    use stellarr_client::chat_ops::moderation::{Task, View as Moderated};
    let (server, code) = server();
    let password = format!("Qa7!{}", new_message_id());
    http(&server.origin,None).post(format!("{}/api/auth/register",server.origin))
        .json(&json!({"username":"owner","displayName":"Owner","email":"owner@example.test","password":password,"setupCode":code}))
        .send().await.unwrap().error_for_status().unwrap();
    let mut reader = Reader::start(&server, &password).await;
    let invite = std::cell::RefCell::new(None);
    reader
        .operation(Op::Moderate(Task::CreateInvite), |v| {
            let ResultView::Moderated(Moderated::Created(entry)) = v else {
                return false;
            };
            invite.replace(Some(entry.url.clone()));
            true
        })
        .await;
    let invite = invite.into_inner().unwrap();
    http(&server.origin,None).post(format!("{}/api/auth/register",server.origin))
        .json(&json!({"username":"guest","displayName":"Guest","password":format!("Qa7!{}",new_message_id()),"email":"guest@example.test","inviteCode":invite.rsplit('/').next().unwrap()}))
        .send().await.unwrap().error_for_status().unwrap();
    let op = |action| Op::Admin(Request::Access(action));
    let section = std::cell::RefCell::new(None);
    reader
        .operation(op(Action::Section(None, "Private".into())), |r| {
            let ResultView::Admin(Panel::Access(View::Section(s))) = r else {
                return false;
            };
            section.replace(Some(s.id.clone()));
            true
        })
        .await;
    for target in [
        Target::Channel(reader.channel.clone()),
        Target::Section(section.into_inner().unwrap()),
    ] {
        let user = std::cell::RefCell::new(None);
        reader
            .operation(op(Action::Members(target.clone())), |r| {
                let ResultView::Admin(Panel::Access(View::Members(t, title, rows))) = r else {
                    return false;
                };
                let [(guest, rule)] = rows.as_slice() else {
                    return false;
                };
                user.replace(Some(guest.id.clone()));
                t == &target
                    && !title.is_empty()
                    && guest.username == "guest"
                    && rule.allow.is_empty()
                    && rule.deny.is_empty()
            })
            .await;
        let subject = Subject::Member {
            user_id: user.into_inner().unwrap(),
        };
        for enabled in [true, false] {
            let rule = Rule {
                subject: subject.clone(),
                allow: if enabled {
                    vec!["viewChannel".into()]
                } else {
                    vec![]
                },
                deny: if enabled {
                    vec!["sendMessages".into()]
                } else {
                    vec![]
                },
            };
            reader.operation(op(Action::Save(target.clone(),rule.clone())),|v| {
                matches!(v,ResultView::Admin(Panel::Access(View::Saved(t,s))) if t==&target && s==&subject)
            }).await;
            reader
                .operation(op(Action::Members(target.clone())), |v| {
                    let ResultView::Admin(Panel::Access(View::Members(t, _, rows))) = v else {
                        return false;
                    };
                    t == &target && rows.len() == 1 && rows[0].1 == rule
                })
                .await;
        }
    }
}
