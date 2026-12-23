//! What an outage does to this device's keys: a lost connection alone keeps
//! them, nothing is sealed until they were checked again, and everything
//! else that ends their use still ends it at once.
use super::*;
use tokio::sync::{oneshot, watch};

/// A conversation open for sending, with the epoch a call in it took.
async fn calling(devices: bool, verified: bool) -> (Chat, Arc<Epoch>, watch::Receiver<()>) {
    let mut chat = Chat::new(false).await;
    chat.stand.lock().unwrap().devices = devices;
    if verified {
        chat.verify();
    }
    assert_eq!(chat.unlock("").await, Ok(true));
    let epoch = keys(&mut chat).await.unwrap();
    let ends = chat.vault.ends.subscribe();
    (chat, epoch, ends)
}
async fn keys(chat: &mut Chat) -> ResultWire<Arc<Epoch>> {
    let (api, id, peer) = (chat.api.clone(), chat.id.clone(), chat.peer.clone());
    chat.vault.call_keys(&api, &id, &peer).await.0
}
async fn returned(chat: &mut Chat) -> ResultWire<Option<View>> {
    let api = chat.api.clone();
    let view = chat.vault.returned(&api).await?;
    chat.vault.back();
    Ok(view)
}
fn no_keys(chat: &Chat) -> bool {
    let vault = &chat.vault;
    vault.revoked(&chat.id)
        && vault.active.is_none()
        && vault.older.is_empty()
        && vault.reader(&chat.id, &fixture()["message"]).is_err()
}

#[tokio::test]
async fn a_lost_connection_keeps_the_keys_and_seals_nothing_before_they_are_checked() {
    let (mut chat, first, ends) = calling(false, false).await;
    let stops = chat.vault.stops.subscribe();
    chat.vault.away();
    assert!(chat.vault.reader(&chat.id, &fixture()["message"]).is_ok());
    let reads = chat.stand.lock().unwrap().reads;
    assert!(matches!(keys(&mut chat).await, Err(NETWORK)));
    assert_eq!(chat.send("away").await.unwrap_err(), NETWORK);
    // Nor may a plain call start on what was known before.
    let (reply, answer) = oneshot::channel();
    let ask = CallKeys::Plain(chat.id.clone(), chat.peer.clone(), reply);
    let api = chat.api.clone();
    let asked = crate::worker::answer_call(&mut chat.vault, &api, ask).await;
    assert!(matches!(asked, Ok(None)));
    assert_eq!(answer.await.unwrap(), Err(NETWORK));
    assert_eq!(chat.stand.lock().unwrap().reads, reads);

    // The server is not there yet: everything waits on.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .unwrap()
        .port();
    let gone = Api {
        origin: format!("http://127.0.0.1:{port}"),
        ..(*api).clone()
    };
    assert!(matches!(chat.vault.returned(&gone).await, Err(NETWORK)));
    assert!(matches!(keys(&mut chat).await, Err(NETWORK)));

    assert!(matches!(returned(&mut chat).await, Ok(None)));
    assert_eq!(keys(&mut chat).await.unwrap().id(), first.id());
    sent(chat.send("back").await, "back");
    assert!(chat.epochs().is_empty() && !ends.has_changed().unwrap());
    // Nor did it stop a transfer.
    assert!(!stops.has_changed().unwrap());
}

#[tokio::test]
async fn signing_out_and_a_refused_session_drop_the_keys_at_once() {
    // `forget` is what both do (worker.rs).
    for away in [false, true] {
        let (mut chat, _, ends) = calling(false, false).await;
        if away {
            chat.vault.away();
        }
        chat.vault.forget().await;
        assert!(ends.has_changed().unwrap() && no_keys(&chat), "{away}");
        let own = fixture()["keys"]["self"]["accountKey"].clone();
        assert!(!matches!(
            chat.vault.locker.account(&own).await,
            Ok(Some(_))
        ));
    }
}

#[tokio::test]
async fn closing_the_app_ends_the_call_with_the_keys() {
    for away in [false, true] {
        let (mut chat, _, mut ends) = calling(false, false).await;
        if away {
            chat.vault.away();
        }
        let Chat { vault, .. } = chat;
        drop(vault);
        assert!(ends.changed().await.is_err());
    }
}

#[tokio::test]
async fn a_changed_account_or_device_drops_the_keys_whenever_it_is_heard_of() {
    for change in ["device removed", "device replaced", "account key", "backup"] {
        for away in [false, true] {
            let (mut chat, _, ends) = calling(true, false).await;
            let transfer = (chat.vault).guarded(std::future::pending::<ResultWire<()>>());
            if away {
                chat.vault.away();
            }
            {
                let mut stand = chat.stand.lock().unwrap();
                assert!(stand.account["device"].is_object());
                match change {
                    "device removed" => stand.account["device"] = Value::Null,
                    "device replaced" => {
                        stand.account["device"]["publicKey"] = json!(BASE64.encode(&[7; 32]));
                    }
                    "account key" => {
                        let (public, _) = setup::fresh_identity(None).unwrap();
                        stand.account["accountKey"] = json!({"keyId":crate::new_message_id(),"algorithm":"x25519","publicKey":public});
                    }
                    _ => stand.account["backup"] = json!({"version":2,"updatedAt":"2027"}),
                }
            }
            let api = chat.api.clone();
            // What the worker does with `EncryptionAccountChanged`, and what
            // it does after an outage.
            let view = if away {
                returned(&mut chat).await.unwrap().unwrap()
            } else {
                assert_eq!(chat.vault.sync_account(&api).await, Ok(true), "{change}");
                chat.vault.invalidate()
            };
            assert!(matches!(view, View::Changed(id, _) if id == chat.id));
            assert!(ends.has_changed().unwrap() && no_keys(&chat), "{change}");
            assert_eq!(transfer.await, Err(LOCKED), "{change}");
            assert!(matches!(keys(&mut chat).await, Err(LOCKED)));
        }
    }
}

#[tokio::test]
async fn what_the_other_side_changed_during_an_outage_is_not_passed_over() {
    // A new device: the next message goes under an epoch that covers it.
    let (mut chat, first, ends) = calling(false, true).await;
    chat.vault.away();
    chat.stand.lock().unwrap().add_device();
    assert!(matches!(returned(&mut chat).await, Ok(None)));
    let message = sent(chat.send("device").await, "device");
    assert_ne!(message.encrypted.unwrap()["epochId"], first.id());
    assert_eq!(chat.epochs().len(), 1);
    assert!(!ends.has_changed().unwrap());

    // A new identity of someone whose code was compared here: the
    // conversation locks and nothing goes out until the code is compared.
    let (mut chat, _, _) = calling(false, true).await;
    chat.vault.away();
    chat.renew_peer();
    let view = returned(&mut chat).await.unwrap();
    assert!(matches!(view, Some(View::Changed(id, Some(e))) if id == chat.id && e.state == "on"));
    assert!(chat.vault.revoked(&chat.id));
    assert!(matches!(keys(&mut chat).await, Err(LOCKED)));
    assert!(chat.send("refused").await.is_err());
    // It opens for reading only, as the code is not confirmed yet.
    assert_eq!(chat.unlock("").await.unwrap_err(), CHANGED);
    assert!(chat.epochs().is_empty() && chat.messages().is_empty());

    // Never compared: followed, as on the web, under a new epoch.
    let (mut chat, first, _) = calling(false, false).await;
    chat.vault.away();
    let renewed = chat.renew_peer();
    assert!(matches!(returned(&mut chat).await, Ok(None)));
    let message = sent(chat.send("followed").await, "followed");
    assert_ne!(message.encrypted.unwrap()["epochId"], first.id());
    let made = chat.epochs();
    let envelopes = made[0]["envelopes"].as_array().unwrap();
    assert!(
        envelopes
            .iter()
            .any(|e| e["recipientKeyId"] == renewed["keyId"])
    );
}

#[tokio::test]
async fn protection_switched_during_an_outage_locks_the_conversation() {
    for (field, value, off) in [
        ("state", json!("off"), true),
        // Off and on again.
        ("enabledAt", json!("2027-01-01T00:00:00Z"), false),
    ] {
        let (mut chat, _, _) = calling(false, false).await;
        chat.vault.away();
        chat.stand.lock().unwrap().keys["encryption"][field] = value;
        let view = returned(&mut chat).await.unwrap();
        assert!(
            matches!(&view, Some(View::Toggled(id, e)) if *id == chat.id && e.is_none() == off),
            "{view:?}"
        );
        // Plaintext still waits for the person's consent.
        assert!(chat.vault.revoked(&chat.id) && !chat.vault.plain(&chat.id));
        assert!(chat.send("no").await.is_err() && chat.messages().is_empty());
    }
}

#[tokio::test]
async fn a_switch_covers_up_no_changed_code_or_account_key() {
    // An encrypted call goes on through a switch alone. With a compared code
    // or the own key changed too, it ends, however the switch is learned of.
    for change in ["code", "own key"] {
        for outage in [true, false] {
            let (mut chat, _, _) = calling(false, true).await;
            if change == "code" {
                chat.renew_peer();
            }
            {
                let keys = &mut chat.stand.lock().unwrap().keys;
                keys["encryption"]["state"] = json!("off");
                if change == "own key" {
                    let (public, _) = setup::fresh_identity(None).unwrap();
                    keys["self"]["accountKey"] = json!({"keyId":crate::new_message_id(),"algorithm":"x25519","publicKey":public});
                }
            }
            let view = if outage {
                chat.vault.away();
                returned(&mut chat).await.unwrap()
            } else {
                let (api, id, peer) = (chat.api.clone(), chat.id.clone(), chat.peer.clone());
                chat.vault.call_keys(&api, &id, &peer).await.1
            };
            assert!(
                matches!(&view, Some(View::Changed(id, None)) if *id == chat.id),
                "{change}: {view:?}"
            );
        }
    }
}

#[tokio::test]
async fn history_open_for_reading_only_goes_on_after_an_outage_that_changed_nothing() {
    let mut chat = Chat::new(false).await;
    chat.verify();
    chat.renew_peer();
    assert_eq!(chat.unlock("").await, Ok(false));
    chat.vault.away();
    assert!(matches!(returned(&mut chat).await, Ok(None)));
    assert!(chat.vault.reader(&chat.id, &fixture()["message"]).is_ok());
    assert!(matches!(keys(&mut chat).await, Err(LOCKED)));
    chat.vault.away();
    chat.stand.lock().unwrap().keys["encryption"]["state"] = json!("off");
    let view = returned(&mut chat).await;
    assert!(matches!(view, Ok(Some(View::Changed(..)))) && no_keys(&chat));
}
