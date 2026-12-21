//! Epochs decided when a message is sent or a call starts, as on the web,
//! against a stand-in server that keeps the conversation's keys and epochs
//! and can refuse a new epoch or a message as the real one does.
use super::*;
use crate::social::{self, Op, View};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../../tests/support/web-epoch.json")).unwrap()
}

enum Refusal {
    Code(&'static str),
    // Another device's epoch lands first: the posted one is kept as theirs
    // and ours is refused as stale.
    Theirs,
}

struct Stand {
    keys: Value,
    account: Value,
    params: Value,
    answer: Value,
    epochs: Vec<Value>,
    refuse_epochs: VecDeque<Refusal>,
    // A message refusal, after a device was added unheard of.
    refuse_messages: VecDeque<&'static str>,
    // Message posts whose connection closes before any answer.
    hang_up: usize,
    // An epoch another device made for the same keys, current from the next
    // message on, which is refused as sent under an epoch no longer current.
    theirs: Option<Value>,
    // After this many reads of the keys, someone signs in on a new device.
    device_after: Option<usize>,
    reads: usize,
    log: Vec<(String, String, Value)>,
}
impl Stand {
    fn new(keys: Value, f: &Value) -> Arc<Mutex<Self>> {
        let mut params = f["params"].clone();
        params["remainingAttempts"] = json!(10);
        Arc::new(Mutex::new(Self {
            account: json!({"accountKey":keys["self"]["accountKey"],"device":null,"recoveryVersion":2,"backup":{"version":2}}),
            keys,
            params,
            answer: f["answer"].clone(),
            epochs: vec![],
            refuse_epochs: VecDeque::new(),
            refuse_messages: VecDeque::new(),
            hang_up: 0,
            theirs: None,
            device_after: None,
            reads: 0,
            log: vec![],
        }))
    }
    fn add_device(&mut self) {
        let peer = self.keys["peer"]["userId"].clone();
        self.keys["recipients"].as_array_mut().unwrap().push(
            json!({"kind":"device","userId":peer,"keyId":crate::new_message_id(),"algorithm":"x25519"}),
        );
    }
    fn store(&mut self, body: &Value) -> Value {
        let epoch = json!({
            "id": body["epochId"],
            "version": 2,
            "sequence": self.epochs.len() + 1,
            "previousEpochId": body["previousEpochId"],
            "recipients": self.keys["recipients"],
            "envelopes": body["envelopes"],
        });
        self.keys["currentEpoch"] = epoch.clone();
        self.keys["encryption"]["currentEpochId"] = epoch["id"].clone();
        self.epochs.push(epoch.clone());
        epoch
    }
    fn reply(&mut self, method: &str, path: &str, body: Value) -> (u16, Value) {
        self.log.push((method.into(), path.into(), body.clone()));
        let me = self.keys["self"]["userId"].clone();
        let id = self.keys["conversationId"].clone();
        match (method, path) {
            ("GET", p) if p.ends_with("/encryption/keys") => {
                self.reads += 1;
                let keys = self.keys.clone();
                if self.device_after == Some(self.reads) {
                    self.add_device();
                }
                (200, keys)
            }
            ("GET", "/api/me/encryption") => (200, self.account.clone()),
            ("GET", "/api/me/encryption/backup") => (200, self.params.clone()),
            ("POST", "/api/me/encryption/backup/unlock") => (200, self.answer.clone()),
            ("GET", p) if p.contains("/encryption/epochs?after=") => {
                let after: u64 = p.rsplit('=').next().unwrap().parse().unwrap();
                let epochs: Vec<_> = (self.epochs.iter())
                    .filter(|e| e["sequence"].as_u64().unwrap() > after)
                    .cloned()
                    .collect();
                let current = self.keys["encryption"]["currentEpochId"].clone();
                (
                    200,
                    json!({"currentEpochId":current,"epochs":epochs,"hasMore":false}),
                )
            }
            ("POST", p) if p.ends_with("/encryption/epochs") => {
                match self.refuse_epochs.pop_front() {
                    Some(Refusal::Code(code)) => (409, json!({"code":code})),
                    Some(Refusal::Theirs) => {
                        self.store(&body);
                        (409, json!({"code":"epoch-stale"}))
                    }
                    None => (201, self.store(&body)),
                }
            }
            ("POST", p) if p.ends_with("/messages") => {
                if self.hang_up > 0 {
                    self.hang_up -= 1;
                    return (0, Value::Null);
                }
                if let Some(body) = self.theirs.take() {
                    self.store(&body);
                    return (409, json!({"code":"epoch-not-current"}));
                }
                if let Some(code) = self.refuse_messages.pop_front() {
                    self.add_device();
                    return (409, json!({"code":code}));
                }
                (
                    200,
                    json!({"channelId":id,"id":body["clientMessageId"],"author":{"id":me,"username":"me","displayName":"Me"},"content":"","createdAt":"2026-01-01T00:00:00Z","encrypted":body["encrypted"],"system":null,"attachments":[]}),
                )
            }
            _ => (404, json!({})),
        }
    }
    fn posts(&self, suffix: &str) -> Vec<Value> {
        (self.log.iter())
            .filter(|(method, path, _)| method == "POST" && path.ends_with(suffix))
            .map(|(_, _, body)| body.clone())
            .collect()
    }
}

fn serve(stand: Arc<Mutex<Stand>>) -> Arc<Api> {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { return };
            let mut stream = BufReader::new(stream);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                if stream.read_line(&mut headers).unwrap_or(0) == 0 {
                    break;
                }
            }
            let mut words = headers.split_whitespace();
            let (method, path) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
            let len = (headers.to_lowercase().lines())
                .find_map(|s| s.strip_prefix("content-length: ")?.parse().ok())
                .unwrap_or(0);
            let mut body = vec![0; len];
            if stream.read_exact(&mut body).is_err() {
                continue;
            }
            let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
            let (status, reply) = stand.lock().unwrap().reply(method, path, body);
            if status == 0 {
                continue;
            }
            let reply = reply.to_string();
            let _ = write!(
                stream.into_inner(),
                "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            );
        }
    });
    Arc::new(Api {
        origin,
        cookie: "mock=only".parse().unwrap(),
        server: "srv".into(),
        client: reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap(),
    })
}

struct Chat {
    api: Arc<Api>,
    stand: Arc<Mutex<Stand>>,
    vault: Vault,
    me: String,
    peer: String,
    id: String,
}
impl Chat {
    // The fixture's conversation, its account key kept on this device. A
    // conversation without an epoch yet when `fresh`.
    async fn new(fresh: bool) -> Self {
        let f = fixture();
        let mut keys = f["keys"].clone();
        if fresh {
            keys["currentEpoch"] = Value::Null;
            keys["encryption"]["currentEpochId"] = Value::Null;
        }
        let own = &keys["self"]["accountKey"];
        let (_, enc) = backup_keys(f["code"].as_str().unwrap(), &f["params"]).unwrap();
        let payload = account_key(&enc, &f["answer"], own).unwrap().payload;
        let mut locker = Locker::default();
        locker.keep(own, &payload).await;
        let field = |v: &Value| v.as_str().unwrap().to_owned();
        let stand = Stand::new(keys.clone(), &f);
        Self {
            api: serve(stand.clone()),
            stand,
            vault: Vault::new(locker),
            me: field(&keys["self"]["userId"]),
            peer: field(&keys["peer"]["userId"]),
            id: field(&keys["conversationId"]),
        }
    }
    async fn unlock(&mut self, code: &str) -> ResultWire<bool> {
        let (me, id, peer) = (&self.me, &self.id, &self.peer);
        let purpose = Purpose::Active;
        self.vault
            .unlock(&self.api, me, id, peer, code, purpose)
            .await
    }
    async fn send(&mut self, text: &str) -> ResultWire<View> {
        let op = Op::Sealed {
            paths: vec![],
            conversation: self.id.clone(),
            peer: self.peer.clone(),
            text: text.into(),
            key: crate::new_message_id(),
        };
        let post = social::transfer(self.api.clone(), op, &self.vault)?.await?;
        post.unwrap()
            .send(&self.api, &mut self.vault, &self.me)
            .await
    }
    fn epochs(&self) -> Vec<Value> {
        self.stand.lock().unwrap().posts("/encryption/epochs")
    }
    fn messages(&self) -> Vec<Value> {
        self.stand.lock().unwrap().posts("/messages")
    }
    fn current(&self) -> Value {
        self.stand.lock().unwrap().keys["encryption"]["currentEpochId"].clone()
    }
}

fn sent(view: ResultWire<View>, text: &str) -> Message {
    match view {
        Ok(View::Sent(m)) if m.decrypted && m.content == text => m,
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn opening_makes_no_epoch_and_the_first_send_or_call_does() {
    let mut chat = Chat::new(true).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    assert!(chat.epochs().is_empty() && chat.current().is_null());
    let message = sent(chat.send("first").await, "first");
    let made = chat.epochs();
    assert_eq!(made.len(), 1);
    assert_eq!(message.encrypted.unwrap()["epochId"], made[0]["epochId"]);
    assert_eq!(chat.current(), made[0]["epochId"]);
    // The next message and a call go out under the same epoch.
    sent(chat.send("second").await, "second");
    let (api, id, peer) = (chat.api.clone(), chat.id.clone(), chat.peer.clone());
    let epoch = chat.vault.sending(&api, &id, &peer).await.unwrap();
    assert_eq!(epoch.id(), made[0]["epochId"]);
    assert!(epoch.call(&api, &id, &peer).await.is_ok());
    assert_eq!(chat.epochs().len(), 1);

    // A call is the first to need a key in another conversation.
    let mut chat = Chat::new(true).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    let (api, id, peer) = (chat.api.clone(), chat.id.clone(), chat.peer.clone());
    let epoch = chat.vault.sending(&api, &id, &peer).await.unwrap();
    assert!(epoch.call(&api, &id, &peer).await.is_ok());
    assert_eq!(chat.epochs().len(), 1);
    assert_eq!(chat.current(), epoch.id());
}

#[tokio::test]
async fn a_device_added_after_opening_gets_a_new_epoch_at_the_next_send() {
    let mut chat = Chat::new(false).await;
    let before = chat.current();
    assert_eq!(chat.unlock("").await, Ok(true));
    chat.stand.lock().unwrap().add_device();
    // The event does not lock: the safety code is the same.
    let event = json!({"conversationId":chat.id,"userId":chat.peer});
    let changed = chat
        .vault
        .changed(&chat.api, "DirectEncryptionKeysChanged", &event);
    assert!(changed.await.is_none());
    assert_eq!(chat.current(), before);
    let message = sent(chat.send("after a new device").await, "after a new device");
    assert_eq!(chat.epochs().len(), 1);
    assert_ne!(chat.current(), before);
    assert_eq!(message.encrypted.unwrap()["epochId"], chat.current());
    // What came under the epoch before still reads.
    let f = fixture();
    assert!(chat.vault.reader(&chat.id, &f["message"]).is_ok());
}

#[tokio::test]
async fn each_refusal_of_a_new_epoch_reads_the_keys_again() {
    for code in ROTATE_CODES {
        let mut chat = Chat::new(true).await;
        assert_eq!(chat.unlock("").await, Ok(true));
        let refused = Refusal::Code(code);
        chat.stand.lock().unwrap().refuse_epochs.push_back(refused);
        let message = sent(chat.send(code).await, code);
        let made = chat.epochs();
        assert_eq!(made.len(), 2, "{code}");
        assert_eq!(message.encrypted.unwrap()["epochId"], made[1]["epochId"]);
    }
}

#[tokio::test]
async fn an_epoch_someone_else_made_meanwhile_is_picked_up() {
    let mut chat = Chat::new(true).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    chat.stand
        .lock()
        .unwrap()
        .refuse_epochs
        .push_back(Refusal::Theirs);
    let message = sent(chat.send("theirs").await, "theirs");
    // Ours was refused, theirs is current, and no third one was made.
    assert_eq!(chat.epochs().len(), 1);
    assert_eq!(message.encrypted.unwrap()["epochId"], chat.current());
}

#[tokio::test]
async fn each_refusal_of_a_message_sends_again_under_the_keys_read_again() {
    for code in SEND_CODES {
        let mut chat = Chat::new(false).await;
        let before = chat.current();
        assert_eq!(chat.unlock("").await, Ok(true));
        // A device came while this device heard nothing of it.
        chat.stand.lock().unwrap().refuse_messages.push_back(code);
        sent(chat.send(code).await, code);
        let posted = chat.messages();
        assert_eq!(posted.len(), 2, "{code}");
        assert_eq!(posted[0]["clientMessageId"], posted[1]["clientMessageId"]);
        assert_eq!(posted[0]["encrypted"]["epochId"], before);
        assert_eq!(posted[1]["encrypted"]["epochId"], chat.current());
        assert_ne!(chat.current(), before);
    }
}

#[tokio::test]
async fn a_message_refused_for_a_newer_epoch_of_the_same_keys_goes_under_it() {
    let mut chat = Chat::new(false).await;
    let before = chat.current();
    assert_eq!(chat.unlock("").await, Ok(true));
    sent(chat.send("first").await, "first");
    // Another device of this person makes an epoch for the very same keys,
    // and this device hears nothing of it until its next message is refused.
    let keys = chat.stand.lock().unwrap().keys.clone();
    setup::rotate(&chat.api, &keys).await.unwrap();
    let theirs = {
        let mut stand = chat.stand.lock().unwrap();
        let body = stand.posts("/encryption/epochs").pop().unwrap();
        stand.keys = keys;
        stand.epochs.clear();
        stand.log.clear();
        stand.theirs = Some(body.clone());
        body["epochId"].clone()
    };
    sent(chat.send("second").await, "second");
    let posted = chat.messages();
    assert_eq!(posted.len(), 2);
    assert_eq!(posted[0]["clientMessageId"], posted[1]["clientMessageId"]);
    assert_eq!(posted[0]["encrypted"]["epochId"], before);
    assert_eq!(posted[1]["encrypted"]["epochId"], theirs);
    assert_eq!(chat.current(), theirs);
    assert!(chat.epochs().is_empty());
}

#[tokio::test]
async fn a_lost_answer_is_posted_again_twice_without_counting_a_round() {
    let mut chat = Chat::new(false).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    {
        let mut stand = chat.stand.lock().unwrap();
        stand.hang_up = 2;
        stand.refuse_messages.extend(["epoch-outdated"; 3]);
    }
    sent(chat.send("lost").await, "lost");
    let posted = chat.messages();
    assert_eq!(posted.len(), 6);
    assert!(
        posted
            .iter()
            .all(|p| p["clientMessageId"] == posted[0]["clientMessageId"])
    );
    // The same payload goes again while its epoch still sends.
    assert_eq!(posted[0]["encrypted"], posted[2]["encrypted"]);

    let mut chat = Chat::new(false).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    chat.stand.lock().unwrap().hang_up = 3;
    assert_eq!(chat.send("lost").await.unwrap_err(), NETWORK);
    assert_eq!(chat.messages().len(), 3);
}

#[tokio::test]
async fn four_rounds_and_no_more() {
    let mut chat = Chat::new(true).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    for _ in 0..6 {
        let refused = Refusal::Code("epoch-stale");
        chat.stand.lock().unwrap().refuse_epochs.push_back(refused);
    }
    assert_eq!(chat.send("x").await.unwrap_err(), GAVE_UP);
    assert_eq!(chat.epochs().len(), MAX_ATTEMPTS);
    assert!(chat.messages().is_empty());

    let mut chat = Chat::new(false).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    for _ in 0..6 {
        chat.stand
            .lock()
            .unwrap()
            .refuse_messages
            .push_back("epoch-outdated");
    }
    assert_eq!(chat.send("x").await.unwrap_err(), GAVE_UP);
    assert_eq!(chat.messages().len(), MAX_ATTEMPTS);

    // Other refusals are not tried again.
    let mut chat = Chat::new(true).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    let refused = Refusal::Code("encryption-off");
    chat.stand.lock().unwrap().refuse_epochs.push_back(refused);
    assert!(chat.send("x").await.is_err());
    assert_eq!(chat.epochs().len(), 1);
}

#[tokio::test]
async fn a_new_account_key_confirmed_again_sends_under_a_new_epoch() {
    let mut chat = Chat::new(false).await;
    let before = chat.current();
    assert_eq!(chat.unlock("").await, Ok(true));
    let calls = chat.vault.calls.subscribe();
    // The person made new account keys while this conversation was open.
    let (public, _) = setup::fresh_identity(None).unwrap();
    let renewed = json!({"keyId":crate::new_message_id(),"algorithm":"x25519","publicKey":public});
    {
        let mut stand = chat.stand.lock().unwrap();
        stand.keys["peer"]["accountKey"] = renewed.clone();
        for r in stand.keys["recipients"].as_array_mut().unwrap() {
            if r["kind"] == "account" && r["userId"] == chat.peer.as_str() {
                r["keyId"] = renewed["keyId"].clone();
            }
        }
    }
    // Sending waits for the new code to be compared.
    assert_eq!(chat.send("refused").await.unwrap_err(), CHANGED);
    let pin = setup::safety(&chat.stand.lock().unwrap().keys).unwrap();
    let (api, me, id, peer) = (&chat.api, &chat.me, &chat.id, &chat.peer);
    let reviewed = chat.vault.review(api, me, id, peer, Some(&pin)).await;
    assert_eq!(reviewed, Ok(pin.clone()));
    // As the web: the code is kept and the epoch for the old key stops
    // sending, unannounced, so a call under way would go on.
    assert!(!calls.has_changed().unwrap() && chat.vault.active.is_none());
    assert_eq!(chat.vault.safety(&chat.id), Ok(pin));
    let message = sent(chat.send("new key").await, "new key");
    let made = chat.epochs();
    assert_eq!(made.len(), 1);
    assert_ne!(chat.current(), before);
    assert_eq!(message.encrypted.unwrap()["epochId"], chat.current());
    let envelopes = made[0]["envelopes"].as_array().unwrap();
    assert!(
        envelopes
            .iter()
            .any(|e| e["recipientKeyId"] == renewed["keyId"])
    );
    // The old epoch's messages still read.
    assert!(chat.vault.reader(&chat.id, &fixture()["message"]).is_ok());
}

#[tokio::test]
async fn an_unlock_reads_the_keys_again_when_someone_signs_in_meanwhile() {
    let mut chat = Chat::new(false).await;
    // A device arrives right after the first read of the keys.
    chat.stand.lock().unwrap().device_after = Some(1);
    let code = fixture()["code"].as_str().unwrap().to_owned();
    assert_eq!(chat.unlock(&code).await, Ok(true));
    {
        // The typed code is proved once, and no epoch is made.
        let stand = chat.stand.lock().unwrap();
        assert_eq!(stand.posts("/backup/unlock").len(), 1);
        assert!(stand.posts("/encryption/epochs").is_empty());
        assert!(stand.reads >= 3);
    }
    assert!(chat.vault.active.is_none());
    assert!(chat.vault.reader(&chat.id, &fixture()["message"]).is_ok());
    sent(chat.send("after the race").await, "after the race");
}

#[tokio::test]
async fn another_persons_new_epoch_reads_without_locking() {
    // The same person on two devices: the second makes a new epoch.
    let mut first = Chat::new(false).await;
    assert_eq!(first.unlock("").await, Ok(true));
    let mut second = Chat::new(false).await;
    second.stand = first.stand.clone();
    second.api = first.api.clone();
    assert_eq!(second.unlock("").await, Ok(true));
    first.stand.lock().unwrap().add_device();
    let message = sent(second.send("elsewhere").await, "elsewhere");
    let epoch = first.stand.lock().unwrap().keys["currentEpoch"].clone();
    let event = json!({"conversationId":first.id,"epoch":epoch});
    let changed = first
        .vault
        .changed(&first.api, "DirectEncryptionEpochCreated", &event);
    assert!(changed.await.is_none());
    assert!(first.vault.safety(&first.id).is_ok());
    let payload = message.encrypted.unwrap();
    let opened = first.vault.reader(&first.id, &payload).unwrap();
    assert_eq!(
        opened.decrypt(&first.me, &payload).unwrap().text,
        "elsewhere"
    );
    // The first device sends under it without making another.
    sent(first.send("here").await, "here");
    assert_eq!(first.epochs().len(), 1);

    // One that does not open here locks the conversation, as before.
    let mut broken = epoch.clone();
    broken["id"] = json!(crate::new_message_id());
    broken["envelopes"] = json!([]);
    let event = json!({"conversationId":first.id,"epoch":broken});
    let changed = first
        .vault
        .changed(&first.api, "DirectEncryptionEpochCreated", &event);
    assert!(matches!(changed.await, Some(View::Changed(..))));
    assert!(first.vault.safety(&first.id).is_err());
}

#[tokio::test]
async fn a_changed_safety_code_still_locks_on_the_key_event() {
    let mut chat = Chat::new(false).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    let (public, _) = setup::fresh_identity(None).unwrap();
    chat.stand.lock().unwrap().keys["peer"]["accountKey"] =
        json!({"keyId":crate::new_message_id(),"algorithm":"x25519","publicKey":public});
    let event = json!({"conversationId":chat.id,"userId":chat.peer});
    let changed = chat
        .vault
        .changed(&chat.api, "DirectEncryptionKeysChanged", &event);
    assert!(matches!(changed.await, Some(View::Changed(..))));
    assert!(chat.vault.safety(&chat.id).is_err() && !chat.vault.plain(&chat.id));
}
