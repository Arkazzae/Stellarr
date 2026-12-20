use super::*;
use stellarr_client::chat_ops::{
    Op, ResultView,
    admin::{Panel, Request},
    servers,
};
fn cookie(response: &reqwest::Response) -> header::HeaderValue {
    let mut value: header::HeaderValue = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|line| line.to_str().ok()?.split(';').next())
        .find(|pair| pair.starts_with("stellarr-dev-session="))
        .unwrap()
        .parse()
        .unwrap();
    value.set_sensitive(true);
    value
}
#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API"]
async fn voice_only_login_switch_and_access() {
    let (server, code) = server();
    let url = &server.origin;
    let password = format!("Qa7!{}", new_message_id());
    let register = |data: Value| {
        http(url, None)
            .post(format!("{url}/api/auth/register"))
            .json(&data)
    };
    let response=register(json!({"username":"host","displayName":"Host","email":"host@example.test","setupCode":code,"password":password})).send().await.unwrap().error_for_status().unwrap();
    let host = http(url, Some(cookie(&response)));
    let invite: Value = host
        .post(format!("{url}/api/admin/invites"))
        .json(&json!({}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let invite = invite["url"].as_str().unwrap().rsplit('/').next().unwrap();
    let guest=register(json!({"username":"owner","displayName":"Owner","email":"owner@example.test","inviteCode":invite,"password":password})).send().await.unwrap().error_for_status().unwrap();
    let guest = http(url, Some(cookie(&guest)));
    let bootstrap = || guest.get(format!("{url}/api/bootstrap"));
    let data: Value = bootstrap()
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = data["user"]["id"].as_str().unwrap();
    let hidden = data["server"]["id"].as_str().unwrap();
    for room in data["channels"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["kind"] == "text")
    {
        let channel = room["id"].as_str().unwrap();
        host.put(format!(
            "{url}/api/admin/channels/{channel}/permissions/members/{id}"
        ))
        .json(&json!({"allow":[],"deny":["viewChannel"]}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    }
    let mut reader = Reader::connect(&server, &password).await;
    assert!(reader.channel.is_empty());
    reader
        .operation(
            Op::Admin(Request::Account),
            |v| matches!(v,ResultView::Admin(Panel::Account(a)) if a.id==id),
        )
        .await;
    reader
        .operation(Op::Appearance(None), |v| {
            matches!(v, ResultView::Theme(Some(_)))
        })
        .await;
    assert!(
        reader
            .client
            .command(Command::Chat(String::new(), Op::Pins))
    );
    reader
        .wait(|e, _| matches!(e, Event::Chat(_, ResultView::Error(_))))
        .await;
    let other = std::cell::RefCell::new(None);
    reader
        .operation(Op::Servers(servers::Request::Create("Other".into())), |v| {
            let ResultView::Servers(servers::View::Joined(other_server)) = v else {
                return false;
            };
            other.replace(Some(other_server.id.clone()));
            true
        })
        .await;
    let other = other.into_inner().unwrap();
    for target in [other.as_str(), hidden, other.as_str()] {
        assert!(reader.client.command(Command::Server(target.into())));
        reader
            .wait(|e, _| matches!(e,Event::Bootstrap{server,..} if server.id==target))
            .await;
        reader
            .wait(|e, _| {
                assert!(!matches!(e, Event::Snapshot { .. }) || target != hidden);
                matches!(e, Event::Status("Live"))
            })
            .await;
        assert_eq!(reader.channel.is_empty(), target == hidden);
    }
    reader
        .operation(
            Op::Admin(Request::CreateChannel("reports".into(), "text")),
            |v| matches!(v, ResultView::Admin(Panel::UpdatedChannel(_))),
        )
        .await;
    reader.wait(|e,_|matches!(e,Event::ChannelLayout{layout,..} if layout.rooms.iter().any(|room|room.name=="reports"))).await;
}
