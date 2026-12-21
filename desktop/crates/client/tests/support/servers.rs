use super::*;
use stellarr_client::chat_ops::{
    Op, ResultView,
    servers::{self, Request, View},
};
#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API"]
async fn discover_join_and_create() {
    let (server, code) = server();
    let origin = &server.origin;
    let password = format!("Qa7!{}", new_message_id());
    http(origin,None).post(format!("{origin}/api/auth/register"))
        .json(&json!({"username":"owner","displayName":"Owner","email":"owner@example.test","password":password,"setupCode":code}))
        .send().await.unwrap().error_for_status().unwrap();
    let mut reader = Reader::start(&server, &password).await;
    use stellarr_client::chat_ops::moderation::{Task, View as Moderation};
    let invite = std::cell::RefCell::new(None);
    reader
        .operation(Op::Moderate(Task::CreateInvite), |v| {
            let ResultView::Moderated(Moderation::Created(entry)) = v else {
                return false;
            };
            invite.replace(Some(entry.url.clone()));
            true
        })
        .await;
    let url = invite.into_inner().unwrap();
    let registration=http(origin,None).post(format!("{origin}/api/auth/register"))
        .json(&json!({"username":"hostuser","displayName":"Host","inviteCode":url.rsplit('/').next().unwrap(),"email":"host@example.test","password":format!("Qa7!{}",new_message_id())}))
        .send().await.unwrap().error_for_status().unwrap();
    let mut cookie: header::HeaderValue = registration
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|line| line.to_str().ok()?.split(';').next())
        .find(|pair| pair.starts_with("stellarr-dev-session="))
        .expect("registration session")
        .parse()
        .unwrap();
    cookie.set_sensitive(true);
    let writer = http(origin, Some(cookie.clone()));
    voice_members::exercise(&mut reader, origin, &writer, cookie).await;
    let mut ids = vec![];
    for (name, public) in [("Public", true), ("Private", false)] {
        let dto: Value = writer
            .post(format!("{origin}/api/servers"))
            .json(&json!({"name":name,"isPublic":public,"description":format!("{name} room")}))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        ids.push(dto["id"].as_str().unwrap().to_owned());
    }
    let invite: Value = writer
        .post(format!("{origin}/api/admin/invites"))
        .header("x-stellarr-server", &ids[1])
        .json(&json!({}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    agenda::notification(&mut reader, &writer, origin, &ids[1], &invite).await;
    let link = invite["url"].as_str().unwrap();
    reader.operation(Op::Servers(Request::Discover),|v| matches!(v,ResultView::Servers(View::Public(rows)) if rows.iter().any(|r|r.id==ids[0] && r.description.as_deref()==Some("Public room")) && !rows.iter().any(|r|r.id==ids[1]))).await;
    // A pasted link joins by its code; an unknown code says so.
    let unknown = format!("{origin}/invite/0123456789abcdef");
    assert!(reader.client.command(Command::Chat(
        reader.channel.clone(),
        Op::Servers(Request::Invite(unknown))
    )));
    reader
        .wait(|e, _| matches!(e, Event::Chat(_, ResultView::Error(e)) if *e == servers::INVITE_INVALID))
        .await;
    // Starter channels sharing a name are refused before anything is made.
    let clash = servers::NewServer {
        text_channel_name: Some("lobby".into()),
        voice_channel_name: Some("lobby".into()),
        ..servers::NewServer::named("Clash")
    };
    assert!(reader.client.command(Command::Chat(
        reader.channel.clone(),
        Op::Servers(Request::Create(Box::new(clash)))
    )));
    reader
        .wait(|e, _| matches!(e, Event::Chat(_, ResultView::Error(_))))
        .await;
    // Every field of the web's create dialog reaches the server.
    let made = servers::NewServer {
        description: "Crew room".into(),
        is_public: true,
        text_channel_name: Some("lobby".into()),
        voice_channel_name: Some(String::new()),
        mentions_only: false,
        voice_join_sound: false,
        ..servers::NewServer::named("Crew")
    };
    let crew = std::cell::RefCell::new(None);
    for (op, name) in [
        (Request::Join(ids[0].clone()), "Public"),
        (Request::Invite(format!("  {link}  ")), "Private"),
        (Request::Create(Box::new(made)), "Crew"),
    ] {
        reader
            .operation(Op::Servers(op), |v| {
                let ResultView::Servers(View::Joined(s)) = v else {
                    return false;
                };
                if name == "Crew" {
                    crew.replace(Some(s.id.clone()));
                }
                s.name == name
            })
            .await;
    }
    let crew = crew.into_inner().unwrap();
    let listed = writer
        .get(format!("{origin}/api/servers/discover"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert!(
        listed
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["id"] == crew.as_str() && s["description"] == "Crew room"),
        "a public server with its description: {listed}"
    );
    assert!(reader.client.command(Command::Server(crew.clone())));
    reader
        .wait(|e, _| matches!(e,Event::Bootstrap{server,layout,..} if server.id==crew
            && layout.rooms.len()==1 && layout.rooms[0].name=="lobby" && layout.rooms[0].kind=="text"))
        .await;
    reader.wait(|e, _| matches!(e, Event::Status("Live"))).await;
    {
        use stellarr_client::chat_ops::admin::{Panel, Request as Admin, notices::Source};
        reader
            .operation(Op::Admin(Admin::Notices(Source::Defaults, None)), |v| {
                matches!(v, ResultView::Admin(Panel::Notices(view))
                    if view.defaults.as_ref().is_some_and(|d| !d.mentions_only && d.all_messages && !d.voice_join_sound))
            })
            .await;
    }
    friend_invite(&mut reader, &writer, origin, &crew).await;
    ownership(&mut reader, &writer, origin, &crew).await;
    assert!(reader.client.command(Command::Server(ids[0].clone())));
    reader
        .wait(|e, _| matches!(e,Event::Bootstrap{server,..} if server.id==ids[0]))
        .await;
    reader.wait(|e, _| matches!(e, Event::Status("Live"))).await;
}

async fn friend_invite(reader: &mut Reader, host: &Http, origin: &str, crew: &str) {
    use stellarr_client::{
        chat_ops::moderation::{Task, View as Moderation},
        social,
    };
    host.post(format!("{origin}/api/social/requests"))
        .json(&json!({"username":"owner"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    assert!(reader.client.command(Command::Social(social::Op::Refresh)));
    let request = std::cell::RefCell::new(None);
    reader
        .wait(|e, _| {
            let Event::Social(social::View::List(list)) = e else {
                return false;
            };
            request.replace(Some(list.requests[0].id.clone()));
            true
        })
        .await;
    assert!(
        reader
            .client
            .command(Command::Social(social::Op::Accept(request.take().unwrap())))
    );
    reader
        .wait(|e, _| matches!(e,Event::Social(social::View::List(list)) if list.friends.len()==1))
        .await;
    let invite = std::cell::RefCell::new(None);
    reader
        .operation(Op::Moderate(Task::CreateInvite), |v| {
            let ResultView::Moderated(Moderation::Created(i)) = v else {
                return false;
            };
            invite.replace(Some(i.id.clone()));
            true
        })
        .await;
    let invite = invite.take().unwrap();
    let user = std::cell::RefCell::new(None);
    reader
        .operation(Op::Moderate(Task::InviteFriends(invite.clone())), |v| {
            let ResultView::Moderated(Moderation::Friends(_, name, list)) = v else {
                return false;
            };
            user.replace(Some(list[0].0.id.clone()));
            name == "Crew" && !list[0].1 && list[0].0.username == "hostuser"
        })
        .await;
    reader
        .operation(
            Op::Moderate(Task::SendInvite(invite, user.take().unwrap())),
            |v| matches!(v, ResultView::Moderated(Moderation::Done)),
        )
        .await;
    let page: Value = host
        .get(format!("{origin}/api/notifications"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["target"]["type"] == "server-invite" && i["target"]["serverId"] == crew)
    );
}

async fn ownership(reader: &mut Reader, host: &Http, origin: &str, crew: &str) {
    use stellarr_client::chat_ops::admin::{
        Panel, Request as Admin,
        ownership::{Change, View as Ownership},
    };
    let page: Value = host
        .get(format!("{origin}/api/notifications"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let code = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["target"]["serverId"] == crew)
        .unwrap()["target"]["inviteCode"]
        .as_str()
        .unwrap();
    host.post(format!("{origin}/api/invites/{code}/join"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let key = std::cell::RefCell::new(None);
    reader
        .operation(Op::Admin(Admin::Ownership(None)), |v| {
            let ResultView::Admin(Panel::Ownership(Ownership::Review(d))) = v else {
                return false;
            };
            assert_eq!(d.server.id, crew);
            let change = Change::Transfer(d.server.clone(), d.people[0].clone());
            assert!(change.clone().verify("PRZEKAŻ @owner").is_none());
            key.replace(change.verify("PRZEKAŻ @hostuser"));
            true
        })
        .await;
    let apply = || Op::Admin(Admin::Ownership(Some(Box::new(key.take().unwrap()))));
    reader
        .operation(apply(), |v| {
            matches!(
                v,
                ResultView::Admin(Panel::Ownership(Ownership::Changed { deleted: false }))
            )
        })
        .await;
    reader
        .wait(|e, _| matches!(e,Event::Bootstrap{server,..} if server.id==crew))
        .await;
    reader.wait(|e, _| matches!(e, Event::Status("Live"))).await;
    let doomed = std::cell::RefCell::new(None);
    reader
        .operation(
            Op::Servers(Request::Create(Box::new(servers::NewServer::named(
                "Disposable",
            )))),
            |v| {
                let ResultView::Servers(View::Joined(s)) = v else {
                    return false;
                };
                doomed.replace(Some(s.id.clone()));
                true
            },
        )
        .await;
    let doomed = doomed.take().unwrap();
    assert!(reader.client.command(Command::Server(doomed.clone())));
    reader
        .wait(|e, _| matches!(e,Event::Bootstrap{server,..} if server.id==doomed))
        .await;
    reader.wait(|e, _| matches!(e, Event::Status("Live"))).await;
    reader
        .operation(Op::Admin(Admin::Ownership(None)), |v| {
            let ResultView::Admin(Panel::Ownership(Ownership::Review(d))) = v else {
                return false;
            };
            assert_eq!(d.server.id, doomed);
            key.replace(Change::Delete(d.server.clone()).verify("USUŃ Disposable"));
            true
        })
        .await;
    reader
        .operation(apply(), |v| {
            matches!(
                v,
                ResultView::Admin(Panel::Ownership(Ownership::Changed { deleted: true }))
            )
        })
        .await;
    reader.wait(|e,_|matches!(e,Event::Bootstrap{server,servers,..} if server.id!=doomed && servers.iter().all(|s|s.id!=doomed))).await;
    reader.wait(|e, _| matches!(e, Event::Status("Live"))).await;
}
