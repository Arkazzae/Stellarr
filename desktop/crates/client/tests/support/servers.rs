use super::*;
use stellarr_client::chat_ops::{
    Op, ResultView,
    servers::{Request, View},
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
            .json(&json!({"name":name,"isPublic":public}))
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
    let code = invite["url"].as_str().unwrap().rsplit('/').next().unwrap();
    reader.operation(Op::Servers(Request::Discover),|v| matches!(v,ResultView::Servers(View::Public(rows)) if rows.iter().any(|r|r.id==ids[0]) && !rows.iter().any(|r|r.id==ids[1]))).await;
    let crew = std::cell::RefCell::new(None);
    for (op, name) in [
        (Request::Join(ids[0].clone()), "Public"),
        (Request::Invite(code.into()), "Private"),
        (Request::Create("Crew".into()), "Crew"),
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
    assert!(reader.client.command(Command::Server(crew.clone())));
    reader
        .wait(|e, _| matches!(e,Event::Bootstrap{server,..} if server.id==crew))
        .await;
    reader.wait(|e, _| matches!(e, Event::Status("Live"))).await;
    friend_invite(&mut reader, &writer, origin, &crew).await;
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
