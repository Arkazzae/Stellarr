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
    notifications(reader, &channel).await;
    move_channel(reader, &channel, &section).await;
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

async fn move_channel(reader: &mut Reader, channel: &str, section: &str) {
    use stellarr_client::chat_ops::admin::order::{Change, Target};
    let latest = std::cell::RefCell::new(None);
    reader
        .operation(Op::Admin(Request::Order(None)), |r| {
            let ResultView::Admin(Panel::Order(rows)) = r else {
                return false;
            };
            latest.replace(Some(rows.clone()));
            true
        })
        .await;
    for dest in [Some(section.to_owned()), None] {
        let seen = latest.take().unwrap();
        let index = seen.rooms.iter().position(|r| r.id == channel).unwrap();
        let change = Change {
            seen,
            index,
            target: Target::Section(dest.clone()),
        };
        reader
            .operation(Op::Admin(Request::Order(Some(change))), |r| {
                let ResultView::Admin(Panel::Order(rows)) = r else {
                    return false;
                };
                latest.replace(Some(rows.clone()));
                rows.rooms
                    .iter()
                    .any(|r| r.id == channel && r.section_id == dest)
            })
            .await;
    }
    let seen = latest.take().unwrap();
    let index = seen.rooms.iter().position(|r| r.id == channel).unwrap();
    let expected = seen.neighbor(index, true).unwrap();
    reader
        .operation(
            Op::Admin(Request::Order(Some(Change {
                seen,
                index,
                target: Target::Up,
            }))),
            |r| {
                let ResultView::Admin(Panel::Order(rows)) = r else {
                    return false;
                };
                latest.replace(Some(rows.clone()));
                rows.rooms[expected].id == channel
            },
        )
        .await;
    // Into the section, then dropped on a loose channel of its kind: out of
    // the section, right after that channel.
    let seen = latest.take().unwrap();
    let index = seen.rooms.iter().position(|r| r.id == channel).unwrap();
    let change = Change {
        seen,
        index,
        target: Target::Section(Some(section.to_owned())),
    };
    reader
        .operation(Op::Admin(Request::Order(Some(change))), |r| {
            let ResultView::Admin(Panel::Order(rows)) = r else {
                return false;
            };
            latest.replace(Some(rows.clone()));
            rows.rooms
                .iter()
                .any(|r| r.id == channel && r.section_id.as_deref() == Some(section))
        })
        .await;
    let seen = latest.take().unwrap();
    let index = seen.rooms.iter().position(|r| r.id == channel).unwrap();
    let kind = seen.rooms[index].kind.clone();
    let other = seen
        .rooms
        .iter()
        .position(|r| r.section_id.is_none() && r.kind == kind)
        .unwrap();
    let beside = seen.rooms[other].id.clone();
    let change = Change {
        seen,
        index,
        target: Target::Beside { other, after: true },
    };
    reader
        .operation(Op::Admin(Request::Order(Some(change))), |r| {
            let ResultView::Admin(Panel::Order(rows)) = r else {
                return false;
            };
            let at = |id: &str| rows.rooms.iter().position(|r| r.id == id);
            rows.rooms
                .iter()
                .any(|r| r.id == channel && r.section_id.is_none())
                && at(channel) == at(&beside).map(|i| i + 1)
        })
        .await;
}

async fn notifications(reader: &mut Reader, channel: &str) {
    use stellarr_client::chat_ops::admin::notices::{Edit, Source};
    for source in [Source::Personal, Source::Defaults] {
        for on in [true, false] {
            reader.operation(Op::Admin(Request::Notices(source,Some(Edit::Mute(channel.into(),on)))),|r| matches!(r,ResultView::Admin(Panel::Notices(v)) if v.channels.iter().any(|(room,muted)|room.id==channel&&*muted==on))).await;
        }
    }
    for edit in [Some(Edit::ServerMuted(true)), None] {
        reader.operation(Op::Admin(Request::Notices(Source::Defaults,edit)),|r|matches!(r,ResultView::Admin(Panel::Notices(v)) if v.defaults.as_ref().unwrap().server_muted)).await;
    }
}
