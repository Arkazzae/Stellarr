use super::*;
use stellarr_client::chat_ops::{
    Op, ResultView,
    admin::{
        Panel, Request,
        webhooks::{Action, View},
    },
};
#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API and sqlite3 to enable incoming webhooks"]
async fn owner_lifecycle() {
    let (server, code) = server();
    let origin = &server.origin;
    let password = format!("Qa7!{}", new_message_id());
    http(origin,None).post(format!("{origin}/api/auth/register"))
  .json(&json!({"username":"owner","displayName":"Owner","email":"owner@example.test","password":password,"setupCode":code}))
  .send().await.unwrap().error_for_status().unwrap();
    let mut reader = Reader::start(&server, &password).await;
    assert!(std::process::Command::new("sqlite3").arg(server.dir.join("db/stellarr.db")).arg(r#"
 INSERT INTO OperationsSettings
 (ServerId,PublicUrl,TimeZone,MailingEnabled,MailFromAddress,MailSmtpHost,
 MailSmtpPort,MailSmtpUsername,MailSmtpSecurity,MailResendEnabled,InviteMailEnabled,
 RecoveryMailEnabled,AlertMailEnabled,BackupRetentionDays,LogRetentionDays,
 OrphanObjectRetentionDays,AutomaticCleanupEnabled,UpdatedAt,IncomingWebhooksEnabled)
 SELECT Id,'','UTC',0,'','',0,'','none',0,0,0,0,14,30,1,1,CreatedAt,1 FROM Servers ORDER BY CreatedAt,Id LIMIT 1
 ON CONFLICT(ServerId) DO UPDATE SET IncomingWebhooksEnabled=1;
 "#).status().unwrap().success());
    let op = |action| Op::Admin(Request::Webhooks(action));
    let channel = reader.channel.clone();
    let hook = std::cell::RefCell::new(None);
    reader
        .operation(op(Action::Create(channel.clone(), "Build".into())), |v| {
            let ResultView::Admin(Panel::Webhooks(View::Issued(h, url))) = v else {
                return false;
            };
            assert!(!format!("{v:?}").contains(url.reveal()));
            hook.replace(Some((h.clone(), url.clone())));
            h.channel_id == channel
        })
        .await;
    let (hook, old) = hook.into_inner().unwrap();
    let rotated = std::cell::RefCell::new(None);
    reader
        .operation(op(Action::Rotate(hook.clone())), |v| {
            let ResultView::Admin(Panel::Webhooks(View::Issued(h, url))) = v else {
                return false;
            };
            rotated.replace(Some(h.clone()));
            h.id == hook.id && *url != old && h.rotated_at.is_some()
        })
        .await;
    reader
        .operation(
            op(Action::Rename(
                rotated.into_inner().unwrap(),
                "Deploy".into(),
            )),
            |v| matches!(v, ResultView::Admin(Panel::Webhooks(View::Saved))),
        )
        .await;
    let renamed = std::cell::RefCell::new(None);
    reader
        .operation(op(Action::List), |v| {
            let ResultView::Admin(Panel::Webhooks(View::List(list, _))) = v else {
                return false;
            };
            let [h] = list.webhooks.as_slice() else {
                return false;
            };
            renamed.replace(Some(h.clone()));
            h.name == "Deploy"
        })
        .await;
    reader
        .operation(op(Action::Delete(renamed.into_inner().unwrap())), |v| {
            matches!(v, ResultView::Admin(Panel::Webhooks(View::Saved)))
        })
        .await;
    reader.operation(op(Action::List),|v|matches!(v,ResultView::Admin(Panel::Webhooks(View::List(list,_))) if list.webhooks.is_empty())).await;
}
