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
    let writer = http(origin, Some(cookie));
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
    for (op, name) in [
        (Request::Join(ids[0].clone()), "Public"),
        (Request::Invite(code.into()), "Private"),
        (Request::Create("Crew".into()), "Crew"),
    ] {
        reader
            .operation(
                Op::Servers(op),
                |v| matches!(v,ResultView::Servers(View::Joined(s)) if s.name==name),
            )
            .await;
    }
    assert!(reader.client.command(Command::Server(ids[0].clone())));
    reader
        .wait(|e, _| matches!(e,Event::Bootstrap{server,..} if server.id==ids[0]))
        .await;
    reader.wait(|e, _| matches!(e, Event::Status("Live"))).await;
}
