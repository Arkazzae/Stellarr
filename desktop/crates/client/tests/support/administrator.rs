use super::*;
use stellarr_client::chat_ops::{
    Op, ResultView,
    admin::{Panel, Request},
    moderation::{Task, View},
};

/// A member whose only role holds the administrator bit and no other key
/// still receives every key the rail checks: the pencil and the plus, the
/// row cogs and the channel menu's managing items, and the invite button.
#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API"]
async fn administrator_reaches_the_client_as_every_key() {
    let (server, code) = server();
    let password = format!("Qa7!{}", new_message_id());
    http(&server.origin, None)
        .post(format!("{}/api/auth/register", server.origin))
        .json(&json!({"username":"owner","displayName":"Owner","email":"owner@example.test","password":password,"setupCode":code}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let mut reader = Reader::start(&server, &password).await;
    let role = std::cell::RefCell::new(None);
    reader
        .operation(
            Op::Admin(Request::Role(
                None,
                "Admins".into(),
                "#ff00aa".into(),
                vec!["administrator".into()],
            )),
            |r| match r {
                ResultView::Admin(Panel::UpdatedRole(item)) => {
                    role.replace(Some(item.id.clone()));
                    true
                }
                _ => false,
            },
        )
        .await;
    let role = role.into_inner().unwrap();
    let invite = std::cell::RefCell::new(None);
    reader
        .operation(Op::Moderate(Task::CreateInvite), |v| match v {
            ResultView::Moderated(View::Created(entry)) => {
                invite.replace(Some(entry.url.clone()));
                true
            }
            _ => false,
        })
        .await;
    let invite = invite.into_inner().unwrap();
    let admin_password = format!("Qa7!{}", new_message_id());
    http(&server.origin, None)
        .post(format!("{}/api/auth/register", server.origin))
        .json(&json!({"username":"admin","displayName":"Admin","email":"admin@example.test","password":admin_password,"inviteCode":invite.rsplit('/').next().unwrap()}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let admin = std::cell::RefCell::new(None);
    reader
        .operation(Op::Moderate(Task::Members), |v| match v {
            ResultView::Moderated(View::Members(entries, _, _)) => {
                let found = entries.iter().find(|m| m.user.display_name == "Admin");
                admin.replace(found.map(|m| m.user.id.clone()));
                found.is_some()
            }
            _ => false,
        })
        .await;
    let admin = admin.into_inner().unwrap();
    reader
        .operation(Op::Moderate(Task::Assign(admin, role)), |v| {
            matches!(v, ResultView::Moderated(View::Done))
        })
        .await;

    let wake = Arc::new(Notify::new());
    let signal = wake.clone();
    let client = Client::start(
        Credentials {
            origin: server.origin.clone(),
            username: "admin".into(),
            password: admin_password,
            server_id: None,
            cache_dir: None,
        },
        move || signal.notify_one(),
    )
    .unwrap();
    let permissions = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            while let Some(event) = client.try_recv() {
                match event {
                    Event::Bootstrap { permissions, .. } => return permissions,
                    Event::Ended(e) => panic!("admin session ended: {e}"),
                    _ => {}
                }
            }
            wake.notified().await;
        }
    })
    .await
    .expect("timed out waiting for the admin's bootstrap");
    for key in ["manageChannels", "manageServer", "createInvite"] {
        assert!(
            permissions.iter().any(|p| p == key),
            "{key} missing from {permissions:?}"
        );
    }
}
