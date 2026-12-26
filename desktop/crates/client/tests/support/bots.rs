use super::*;
use futures_util::{SinkExt, StreamExt};
use stellarr_client::chat_ops::{
    Op, ResultView,
    admin::{
        Panel, Request,
        bots::{Action, Catalogue, ChangeSet, Use},
    },
};
use tokio_tungstenite::tungstenite::{Message as Frame, client::IntoClientRequest};
async fn catalogue(reader: &mut Reader, action: Action) -> Arc<Catalogue> {
    let value = std::cell::RefCell::new(None);
    reader
        .operation(Op::Admin(Request::Bots(action)), |r| {
            let ResultView::Admin(Panel::Bots(list)) = r else {
                return false;
            };
            value.replace(Some(list.clone()));
            true
        })
        .await;
    value.into_inner().unwrap()
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API and local bot worker"]
async fn owner_lifecycle() {
    let (server, code) = server();
    let origin = &server.origin;
    let password = format!("Qa7!{}", new_message_id());
    let signup=http(origin,None).post(format!("{origin}/api/auth/register"))
  .json(&json!({"username":"owner","displayName":"Owner","email":"owner@example.test","password":password,"setupCode":code}))
  .send().await.unwrap().error_for_status().unwrap();
    let mut cookie: header::HeaderValue = signup
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|line| line.to_str().ok()?.split(';').next())
        .find(|pair| pair.starts_with("stellarr-dev-session="))
        .unwrap()
        .parse()
        .unwrap();
    cookie.set_sensitive(true);
    let writer = http(origin, Some(cookie));
    let mut reader = Reader::start(&server, &password).await;
    let manifest = |version: &str, options: Value| {
        json!({
        "protocol":1,"id":"dice","version":version,"name":"Dice","description":"Roll dice.",
        "author":{"name":"Author","url":"https://dice.example"},"permissions":["commands.respond"],
        "commands":[{"name":"roll","description":"Roll dice.","options":options}]
        })
        .to_string()
    };
    let api = format!("{origin}/api/cockpit/bots");
    let answer:Value=writer.post(&api).json(&json!({"manifest":manifest("1.0.0",json!([])),"operator":{"name":"Host","url":"https://dice.example"}})).send().await.unwrap().error_for_status().unwrap().json().await.unwrap();
    let app = answer["bot"]["id"].as_str().unwrap().to_string();
    let mut socket = format!("{}/hubs/bots", origin.replacen("http:", "ws:", 1))
        .into_client_request()
        .unwrap();
    let mut token: header::HeaderValue = format!("Bearer {}", answer["token"].as_str().unwrap())
        .parse()
        .unwrap();
    token.set_sensitive(true);
    socket.headers_mut().insert(header::AUTHORIZATION, token);
    socket.headers_mut().insert(
        header::SEC_WEBSOCKET_PROTOCOL,
        "stellarr.bot.v1".parse().unwrap(),
    );
    let (mut worker, _) = tokio_tungstenite::connect_async(socket).await.unwrap();
    let frame = tokio::time::timeout(Duration::from_secs(5), worker.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(frame.to_text().unwrap()).unwrap()["appId"],
        app
    );
    let apply = |reviewed, change| Action::Apply {
        reviewed,
        app: app.clone(),
        change,
    };
    let channels = vec![reader.channel.clone()];
    let list = catalogue(&mut reader, Action::List).await;
    assert_eq!(list.bots[0].app.id, app);
    assert!(list.bots[0].installation.is_none());
    let list = catalogue(
        &mut reader,
        apply(
            list,
            ChangeSet::Install(vec![(Use::Answer, channels.clone())]),
        ),
    )
    .await;
    assert_eq!(
        list.bots[0].installation.as_ref().unwrap().channel_ids,
        channels
    );
    let list = catalogue(
        &mut reader,
        apply(list, ChangeSet::Channels(Use::Answer, vec![])),
    )
    .await;
    assert_eq!(
        list.bots[0].installation.as_ref().unwrap().state,
        "needs-channel"
    );
    catalogue(
        &mut reader,
        apply(list, ChangeSet::Channels(Use::Answer, channels)),
    )
    .await;
    let options = json!([{"name":"sides","description":"Sides","type":"integer","required":false}]);
    writer
        .post(format!("{api}/{app}/revisions"))
        .json(&json!({"manifest":manifest("1.1.0",options)}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let list = catalogue(&mut reader, Action::List).await;
    assert!(
        list.bots[0]
            .installation
            .as_ref()
            .unwrap()
            .pending
            .is_some()
    );
    let list = catalogue(&mut reader, apply(list, ChangeSet::AcceptVersion)).await;
    assert_eq!(list.bots[0].installation.as_ref().unwrap().version, "1.1.0");
    writer
        .patch(format!("{api}/{app}"))
        .json(&json!({"operator":{"name":"New Host","url":"https://new.example"}}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let list = catalogue(&mut reader, Action::List).await;
    assert_eq!(
        list.bots[0].installation.as_ref().unwrap().state,
        "awaiting-operator"
    );
    let list = catalogue(&mut reader, apply(list, ChangeSet::AcceptOperator)).await;
    assert_eq!(
        list.bots[0].installation.as_ref().unwrap().operator.name,
        "New Host"
    );
    reader.operation(Op::Admin(Request::Commands),|v| matches!(v,ResultView::Admin(Panel::Commands(offer)) if offer.commands.iter().any(|c|c.name=="roll" && c.options.len()==1))).await;
    let list = catalogue(&mut reader, apply(list, ChangeSet::Remove)).await;
    assert!(list.bots[0].installation.is_none());
}

/// A bot's reply names the member who gave the command and the command,
/// as the web heads it, and the member removes it through the client.
#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API and local bot worker"]
async fn reply_names_its_invoker_and_is_removed() {
    use stellarr_client::chat_ops::integration::Integration;
    let (server, code) = server();
    let origin = &server.origin;
    let password = format!("Qa7!{}", new_message_id());
    let signup = http(origin, None)
        .post(format!("{origin}/api/auth/register"))
        .json(&json!({"username":"owner","displayName":"Owner","email":"owner@example.test","password":password,"setupCode":code}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let mut cookie: header::HeaderValue = signup
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|line| line.to_str().ok()?.split(';').next())
        .find(|pair| pair.starts_with("stellarr-dev-session="))
        .unwrap()
        .parse()
        .unwrap();
    cookie.set_sensitive(true);
    let writer = http(origin, Some(cookie));
    let mut reader = Reader::start(&server, &password).await;
    let manifest = json!({
        "protocol":1,"id":"dice","version":"1.0.0","name":"Dice","description":"Roll dice.",
        "author":{"name":"Author","url":"https://dice.example"},"permissions":["commands.respond"],
        "commands":[{"name":"roll","description":"Roll dice.","options":[]}]
    })
    .to_string();
    let answer: Value = writer
        .post(format!("{origin}/api/cockpit/bots"))
        .json(&json!({"manifest":manifest,"operator":{"name":"Host","url":"https://dice.example"}}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let app = answer["bot"]["id"].as_str().unwrap().to_string();
    let mut socket = format!("{}/hubs/bots", origin.replacen("http:", "ws:", 1))
        .into_client_request()
        .unwrap();
    let mut token: header::HeaderValue = format!("Bearer {}", answer["token"].as_str().unwrap())
        .parse()
        .unwrap();
    token.set_sensitive(true);
    socket.headers_mut().insert(header::AUTHORIZATION, token);
    socket.headers_mut().insert(
        header::SEC_WEBSOCKET_PROTOCOL,
        "stellarr.bot.v1".parse().unwrap(),
    );
    let (mut worker, _) = tokio_tungstenite::connect_async(socket).await.unwrap();
    // The server greets the worker once it counts it connected; a list read
    // before that changes under the install.
    let hello = tokio::time::timeout(Duration::from_secs(5), worker.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(hello.to_text().unwrap()).unwrap()["appId"],
        app
    );
    let list = catalogue(&mut reader, Action::List).await;
    let channels = vec![reader.channel.clone()];
    catalogue(
        &mut reader,
        Action::Apply {
            reviewed: list,
            app: app.clone(),
            change: ChangeSet::Install(vec![(Use::Answer, channels)]),
        },
    )
    .await;
    let installation = std::cell::RefCell::new(None);
    reader
        .operation(Op::Admin(Request::Commands), |v| {
            let ResultView::Admin(Panel::Commands(offer)) = v else {
                return false;
            };
            installation.replace(
                (offer.commands.iter())
                    .find(|c| c.name == "roll")
                    .map(|c| c.installation_id.clone()),
            );
            true
        })
        .await;
    let invoke = Request::Invoke {
        installation: installation.into_inner().unwrap(),
        name: "roll".into(),
        args: Default::default(),
        nonce: new_message_id(),
    };
    reader
        .operation(Op::Admin(invoke), |v| {
            matches!(v, ResultView::Admin(Panel::Interaction(..)))
        })
        .await;
    let invoked = loop {
        let frame = tokio::time::timeout(Duration::from_secs(5), worker.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let Ok(text) = frame.to_text() else { continue };
        let value: Value = serde_json::from_str(text).unwrap_or_default();
        if value["type"] == "command.invoke" {
            break value;
        }
    };
    let reply =
        json!({"type":"interaction.reply","interactionId":invoked["interactionId"],"text":"4"});
    worker.send(Frame::text(reply.to_string())).await.unwrap();
    reader
        .wait(|_, r| r.rows.iter().any(|m| m.integration.is_some()))
        .await;
    let posted = reader
        .rows
        .iter()
        .find(|m| m.integration.is_some())
        .unwrap()
        .clone();
    let marker = posted.integration.as_ref().unwrap();
    assert_eq!(marker.kind, Integration::Bot);
    assert_eq!(marker.command.as_deref(), Some("roll"));
    let invoker = marker.invoker.as_ref().unwrap();
    assert_eq!(invoker.display_name, "Owner");
    assert!(!invoker.id.is_empty());
    assert_eq!(posted.content, "4");
    reader
        .operation(Op::Remove(posted.id.clone()), |v| {
            matches!(v, ResultView::Done)
        })
        .await;
    reader
        .wait(|_, r| !r.rows.iter().any(|m| m.id == posted.id))
        .await;
}
