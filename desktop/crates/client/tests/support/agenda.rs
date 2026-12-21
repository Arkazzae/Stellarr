use super::*;
use stellarr_client::chat_ops::{
    Op, ResultView,
    agenda::{Request::*, View, clock, utc_after},
};
pub(super) async fn exercise(reader: &mut Reader, dir: &std::path::Path) {
    scheduled_files(reader, dir).await;
    let op = Op::Agenda;
    reader
        .operation(op(Inbox(None)), |r| {
            matches!(r, ResultView::Agenda(View::Inbox(_)))
        })
        .await;
    reader
        .operation(op(ReadAll), |r| {
            matches!(r, ResultView::Agenda(View::Changed(..)))
        })
        .await;
    let local = clock::after(90);
    let at = clock::to_utc(&local).unwrap();
    reader
        .operation(op(Save(None, "Later".into(), at.clone())), |r| {
            matches!(r, ResultView::Agenda(View::Changed(_, Schedule)))
        })
        .await;
    let id = std::cell::RefCell::new(None);
    reader
        .operation(op(Schedule), |r| {
            let ResultView::Agenda(View::Schedule(msgs)) = r else {
                return false;
            };
            let m = &msgs[0];
            id.replace(Some(m.id.clone()));
            m.content.as_deref() == Some("Later") && clock::stamp(&m.send_at) == local
        })
        .await;
    let id = id.into_inner().unwrap();
    reader
        .operation(op(Save(Some(id.clone()), "Edited".into(), at)), |r| {
            matches!(r, ResultView::Agenda(View::Changed(_, Schedule)))
        })
        .await;
    reader
        .operation(op(Cancel(id)), |r| {
            matches!(r, ResultView::Agenda(View::Changed(_, Schedule)))
        })
        .await;
    reader
        .operation(
            op(Schedule),
            |r| matches!(r,ResultView::Agenda(View::Schedule(messages)) if messages.is_empty()),
        )
        .await;
    reader
        .operation(
            op(Create {
                name: "Games".into(),
                place: "Club".into(),
                description: String::new(),
                start: utc_after(120),
                end: utc_after(180),
            }),
            |r| matches!(r,ResultView::Agenda(View::Meeting(e)) if e.name=="Games"),
        )
        .await;
    let event = std::cell::RefCell::new(None);
    reader
        .operation(op(Events), |r| {
            let ResultView::Agenda(View::Events(events)) = r else {
                return false;
            };
            event.replace(Some(events[0].clone()));
            true
        })
        .await;
    let event = event.into_inner().unwrap();
    recurring(reader).await;
    for join in [true, false] {
        reader.operation(op(Attend(event.id.clone(),event.occurrence_id.clone(),join)),|r|matches!(r,ResultView::Agenda(View::Meeting(e)) if e.signed_up==u64::from(join))).await;
    }
}
async fn recurring(reader: &mut Reader) {
    use stellarr_client::chat_ops::{
        admin,
        agenda::events::{Action, Draft},
    };
    let op = |action| Op::Agenda(Calendar(action));
    let voice = std::cell::RefCell::new(None);
    reader
        .operation(
            Op::Admin(admin::Request::CreateChannel("venue".into(), "voice")),
            |v| {
                let ResultView::Admin(admin::Panel::UpdatedChannel(room)) = v else {
                    return false;
                };
                voice.replace(Some(room.id.clone()));
                true
            },
        )
        .await;
    let mut draft = Draft {
        original: None,
        name: "Weekly".into(),
        description: "Guest".into(),
        start: utc_after(150),
        end: utc_after(180),
        zone: "Europe/Warsaw".into(),
        repeat: "weekly".into(),
        voice: voice.take(),
        place: String::new(),
        announce: Some(reader.channel.clone()),
        seats: Some(1),
    };
    let latest = std::cell::RefCell::new(None);
    reader
        .operation(op(Action::Save(Box::new(draft.clone()))), |v| {
            let ResultView::Agenda(View::Meeting(e)) = v else {
                return false;
            };
            latest.replace(Some(e.version()));
            e.announce_message_id.is_some()
                && e.place.channel_id == draft.voice
                && e.repeat == "weekly"
                && e.time_zone == "Europe/Warsaw"
        })
        .await;
    let v = latest.take().unwrap();
    reader
        .operation(
            Op::Agenda(Attend(v.id.clone(), v.occurrence.clone(), true)),
            |r| {
                let ResultView::Agenda(View::Meeting(e)) = r else {
                    return false;
                };
                latest.replace(Some(e.version()));
                e.signed_up == 1
            },
        )
        .await;
    reader.operation(op(Action::People(v,None)),|r| matches!(r,ResultView::Agenda(View::People(p)) if p.people.len()==1 && p.people[0].state=="signed")).await;
    draft.original = latest.take();
    draft.name = "Weekly revised".into();
    draft.announce = None;
    // A zone picked with an unchanged time stays unsaved, as on the web.
    draft.zone = "America/New_York".into();
    reader
        .operation(op(Action::Save(Box::new(draft.clone()))), |r| {
            let ResultView::Agenda(View::Meeting(e)) = r else {
                return false;
            };
            latest.replace(Some(e.version()));
            e.name == "Weekly revised" && e.time_zone == "Europe/Warsaw"
        })
        .await;
    draft.original = latest.take();
    draft.start = utc_after(160);
    reader
        .operation(op(Action::Save(Box::new(draft))), |r| {
            let ResultView::Agenda(View::Meeting(e)) = r else {
                return false;
            };
            latest.replace(Some(e.version()));
            e.time_zone == "America/New_York"
        })
        .await;
    reader
        .operation(op(Action::Cancel(latest.take().unwrap())), |r| {
            matches!(r, ResultView::Agenda(View::Changed(_, Events)))
        })
        .await;
}

async fn scheduled_files(reader: &mut Reader, dir: &std::path::Path) {
    let file = dir.join("later.png");
    image::RgbImage::new(16, 16).save(&file).unwrap();
    reader
        .operation(
            Op::Agenda(Upload(vec![file], "Caption".into(), utc_after(60))),
            |r| matches!(r, ResultView::Agenda(View::Changed(_, Schedule))),
        )
        .await;
    let message = std::cell::RefCell::new(None);
    for edited in [false, true] {
        if edited {
            reader
                .operation(
                    Op::Agenda(Save(message.take(), "Edited caption".into(), utc_after(90))),
                    |r| matches!(r, ResultView::Agenda(View::Changed(_, Schedule))),
                )
                .await;
        }
        reader
            .operation(Op::Agenda(Schedule), |r| {
                let ResultView::Agenda(View::Schedule(messages)) = r else {
                    return false;
                };
                let m = &messages[0];
                message.replace(Some(m.id.clone()));
                m.attachments.len() == 1
                    && m.attachments[0].name == "later.png"
                    && m.content.as_deref()
                        == Some(if edited { "Edited caption" } else { "Caption" })
            })
            .await;
    }
    reader
        .operation(Op::Agenda(SendNow(message.take().unwrap())), |r| {
            matches!(r, ResultView::Agenda(View::Changed(_, Schedule)))
        })
        .await;
}

pub(super) async fn notification(
    reader: &mut Reader,
    host: &Http,
    origin: &str,
    server: &str,
    invite: &Value,
) {
    let boot: Value = host
        .get(format!("{origin}/api/bootstrap"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    waitlist(reader, host, origin).await;
    let owner = boot["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["username"] == "owner")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    let invite_id = invite["id"].as_str().unwrap();
    host.post(format!(
        "{origin}/api/admin/invites/{invite_id}/members/{owner}"
    ))
    .header("x-stellarr-server", server)
    .send()
    .await
    .unwrap()
    .error_for_status()
    .unwrap();
    reader
        .wait(|e, _| matches!(e,Event::Changed(c) if c.inbox))
        .await;
    let id = std::cell::RefCell::new(None);
    reader
        .operation(Op::Agenda(Inbox(None)), |r| {
            let ResultView::Agenda(View::Inbox(p)) = r else {
                return false;
            };
            id.replace(
                p.items
                    .iter()
                    .find(|n| n.target.as_ref().is_some_and(|t| t.kind == "server-invite"))
                    .map(|n| n.id.clone()),
            );
            id.borrow().is_some()
        })
        .await;
    let id = id.take().unwrap();
    reader.operation(Op::Agenda(Read(id.clone())),|r|matches!(r,ResultView::Agenda(View::Notification(n)) if n.read_at.is_some() && n.target.as_ref().is_some_and(|t|t.server_name.as_deref()==Some("Private") && t.invite_code.is_some()))).await;
    reader
        .operation(Op::Agenda(DeleteNotice(id.clone())), |r| {
            matches!(r, ResultView::Agenda(View::Changed(_, Inbox(None))))
        })
        .await;
    reader.operation(Op::Agenda(Inbox(None)),|r|matches!(r,ResultView::Agenda(View::Inbox(page)) if page.items.iter().all(|n|n.id!=id))).await;
}

async fn waitlist(reader: &mut Reader, host: &Http, origin: &str) {
    use stellarr_client::chat_ops::agenda::events::{Action, Draft};
    let op = |action| Op::Agenda(Calendar(action));
    let draft = Draft {
        original: None,
        name: "Waitlist".into(),
        description: String::new(),
        start: utc_after(150),
        end: utc_after(180),
        zone: "UTC".into(),
        repeat: "none".into(),
        voice: None,
        place: "Club".into(),
        announce: None,
        seats: Some(1),
    };
    let saved = std::cell::RefCell::new(None);
    reader
        .operation(op(Action::Save(Box::new(draft))), |r| {
            let ResultView::Agenda(View::Meeting(e)) = r else {
                return false;
            };
            saved.replace(Some(e.version()));
            true
        })
        .await;
    let v = saved.take().unwrap();
    let url = format!(
        "{origin}/api/events/{}/occurrences/{}/signup",
        v.id, v.occurrence
    );
    host.put(&url)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    reader.operation(Op::Agenda(Attend(v.id.clone(),v.occurrence.clone(),true)),|r| matches!(r,ResultView::Agenda(View::Meeting(e)) if e.mine.as_deref()==Some("waiting")&&e.my_position==Some(1))).await;
    reader.operation(op(Action::People(v.clone(),None)),|r| matches!(r,ResultView::Agenda(View::People(p)) if p.people.len()==2&&p.people[1].position==Some(1))).await;
    assert!(reader.client.command(Command::Chat(
        reader.channel.clone(),
        op(Action::Cancel(v.clone()))
    )));
    reader.wait(|event,_|matches!(event,Event::Chat(_,ResultView::Error(message)) if message.contains("zmieniło"))).await;
    host.delete(url)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    reader.operation(op(Action::Get(v.id)),|r|matches!(r,ResultView::Agenda(View::Meeting(e)) if e.mine.as_deref()==Some("signed")&&e.waiting==0)).await;
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API and two desktop sessions"]
async fn live_agenda() {
    use stellarr_client::live::{Page, Queued, Read as LiveRead, Target};
    let (server, code) = server();
    let password = format!("Qa7!{}", new_message_id());
    http(&server.origin,None).post(format!("{}/api/auth/register",server.origin))
      .json(&json!({"username":"owner","displayName":"Owner","email":"owner@example.test","password":password,"setupCode":code}))
      .send().await.unwrap().error_for_status().unwrap();
    let mut writer = Reader::start(&server, &password).await;
    let wake = Arc::new(Notify::new());
    let signal = wake.clone();
    let client = Client::start(
        Credentials {
            origin: server.origin.clone(),
            username: "owner".into(),
            password,
            server_id: None,
            cache_dir: None,
        },
        move || signal.notify_one(),
    )
    .unwrap();
    let mut viewer = Reader {
        client,
        wake,
        rows: vec![],
        channel: String::new(),
        older: false,
    };
    let scope = std::cell::RefCell::new(None);
    viewer
        .wait(|event, _| {
            if let Event::Bootstrap { me_id, server, .. } = event {
                scope.replace(Some((me_id.clone(), server.id.clone())));
            }
            matches!(event, Event::Status("Live"))
        })
        .await;
    let (user, server) = scope.into_inner().unwrap();
    let channel = viewer.channel.clone();
    let read = |target| LiveRead {
        user: user.clone(),
        server: server.clone(),
        channel: channel.clone(),
        nonce: new_message_id(),
        target,
    };
    let op = Op::Agenda;
    writer
        .operation(op(Save(None, "Other device".into(), utc_after(90))), |v| {
            matches!(v, ResultView::Agenda(View::Changed(_, Schedule)))
        })
        .await;
    // The hub brings the row itself, as the API's list has it.
    viewer
        .wait(|e, _| {
            matches!(e, Event::Scheduled(Queued::Changed(row))
                if row.content.as_deref() == Some("Other device") && row.state == "pending")
        })
        .await;
    let request = read(Target::Queue);
    assert!(
        viewer
            .client
            .command(Command::Refresh(vec![request.clone(), request.clone()]))
    );
    let item = std::cell::RefCell::new(None);
    viewer
        .wait(|e, _| {
            let Event::Refreshed(pair) = e else {
                return false;
            };
            assert_eq!(pair.0, request);
            let Ok(Page::Agenda(View::Schedule(rows))) = &pair.1 else {
                panic!("queue unavailable")
            };
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].content.as_deref(), Some("Other device"));
            item.replace(Some(rows[0].id.clone()));
            true
        })
        .await;
    let removed = item.into_inner().unwrap();
    writer
        .operation(op(Cancel(removed.clone())), |v| {
            matches!(v, ResultView::Agenda(View::Changed(_, Schedule)))
        })
        .await;
    viewer
        .wait(|e, _| matches!(e, Event::Scheduled(Queued::Removed(id)) if *id == removed))
        .await;
    assert!(viewer.client.command(Command::Refresh(vec![request])));
    viewer.wait(|e,_|matches!(e,Event::Refreshed(pair) if matches!(&pair.1,Ok(Page::Agenda(View::Schedule(rows))) if rows.is_empty()))).await;
    writer
        .operation(
            op(Create {
                name: "Event from other device".into(),
                place: "Club".into(),
                description: String::new(),
                start: utc_after(120),
                end: utc_after(180),
            }),
            |v| matches!(v, ResultView::Agenda(View::Meeting(_))),
        )
        .await;
    viewer
        .wait(|e, _| matches!(e,Event::Changed(c) if c.events))
        .await;
    assert!(
        viewer
            .client
            .command(Command::Refresh(vec![read(Target::Events)]))
    );
    viewer.wait(|e,_|matches!(e,Event::Refreshed(pair) if matches!(&pair.1,Ok(Page::Agenda(View::Events(rows))) if rows.len()==1 && rows[0].name=="Event from other device"))).await;
    assert!(
        viewer
            .client
            .command(Command::Refresh(vec![read(Target::Inbox(None))]))
    );
    viewer.wait(|e,_|matches!(e,Event::Refreshed(pair) if matches!(&pair.1,Ok(Page::Agenda(View::Inbox(page))) if page.unread_count==0))).await;

    use stellarr_client::chat_ops::{agenda::account::Change, servers};
    let second = std::cell::RefCell::new(None);
    writer
        .operation(
            Op::Servers(servers::Request::Create(Box::new(
                servers::NewServer::named("Second"),
            ))),
            |v| {
                let ResultView::Servers(servers::View::Joined(entry)) = v else {
                    return false;
                };
                second.replace(Some(entry.id.clone()));
                true
            },
        )
        .await;
    assert!(
        writer
            .client
            .command(Command::Server(second.into_inner().unwrap()))
    );
    writer
        .wait(|e, r| r.channel != channel && matches!(e, Event::Status("Live")))
        .await;
    writer
        .operation(op(Save(None, "Private plan".into(), utc_after(150))), |v| {
            matches!(v, ResultView::Agenda(View::Changed(_, Schedule)))
        })
        .await;
    // A row for another server reaches this session too, naming that server.
    viewer
        .wait(|e, _| {
            matches!(e, Event::Scheduled(Queued::Changed(row))
                if row.content.as_deref() == Some("Private plan")
                    && row.target.server_name.as_deref() == Some("Second"))
        })
        .await;
    viewer
        .operation(
            op(Schedule),
            |v| matches!(v,ResultView::Agenda(View::Schedule(rows)) if rows.is_empty()),
        )
        .await;
    assert!(
        viewer
            .client
            .command(Command::Refresh(vec![read(Target::AccountQueue)]))
    );
    let version = std::cell::RefCell::new(None);
    viewer
        .wait(|e, _| {
            let Event::Refreshed(pair) = e else {
                return false;
            };
            let Ok(Page::Agenda(View::AccountQueue(rows))) = &pair.1 else {
                panic!("account queue unavailable")
            };
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].target.server_name.as_deref(), Some("Second"));
            assert_eq!(rows[0].target.channel_id.as_ref(), Some(&writer.channel));
            version.replace(Some(rows[0].version()));
            true
        })
        .await;
    let old = version.take().unwrap();
    viewer
        .operation(
            op(Manage(old.clone(), Change::Edit("Changed".into()))),
            |v| matches!(v, ResultView::Agenda(View::Changed(_, AccountQueue))),
        )
        .await;
    assert!(viewer.client.command(Command::Chat(
        channel.clone(),
        op(Manage(old, Change::Deliver))
    )));
    viewer.wait(|e,_|matches!(e,Event::Chat(_,ResultView::Error(message)) if message.contains("zmieniono"))).await;
    writer
        .operation(op(Schedule), |v| {
            let ResultView::Agenda(View::Schedule(rows)) = v else {
                return false;
            };
            version.replace(Some(rows[0].version()));
            rows[0].content.as_deref() == Some("Changed")
        })
        .await;
    // A new time keeps the words.
    let later = utc_after(170);
    viewer
        .operation(
            op(Manage(version.take().unwrap(), Change::Move(later.clone()))),
            |v| matches!(v, ResultView::Agenda(View::Changed(_, AccountQueue))),
        )
        .await;
    writer
        .operation(op(Schedule), |v| {
            let ResultView::Agenda(View::Schedule(rows)) = v else {
                return false;
            };
            version.replace(Some(rows[0].version()));
            rows[0].content.as_deref() == Some("Changed")
                && rows[0].send_at.starts_with(&later.replace(' ', "T"))
        })
        .await;
    viewer
        .operation(op(Manage(version.take().unwrap(), Change::Cancel)), |v| {
            matches!(v, ResultView::Agenda(View::Changed(_, AccountQueue)))
        })
        .await;
    writer
        .operation(
            op(Schedule),
            |v| matches!(v,ResultView::Agenda(View::Schedule(rows)) if rows.is_empty()),
        )
        .await;
}
