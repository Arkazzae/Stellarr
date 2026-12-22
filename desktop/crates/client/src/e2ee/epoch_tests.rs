//! Epochs decided when a message is sent or a call starts, as on the web,
//! against a stand-in server that keeps the conversation's keys and epochs
//! and can refuse a new epoch or a message as the real one does.
mod outage;
mod switch;
use super::*;
use crate::social::{self, Op, View};
use std::collections::{HashSet, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../../tests/support/web-epoch.json")).unwrap()
}

/// Something that happens on the server just before it takes a request.
#[derive(Clone, Copy, Debug)]
enum Before {
    /// The other person makes an epoch for today's keys.
    Theirs,
    /// The other person signs in on a new device.
    Device,
    /// The other person already made an epoch under the id about to be
    /// posted.
    Taken,
    /// Encryption is switched off.
    Off,
    /// The other person accepts the request: encryption is on.
    On,
    /// The connection closes before the message is stored.
    HangUp,
    /// The server fails with a 500 before the message is stored.
    Fail,
    /// The message is stored and its answer cut short.
    Cut,
    /// The message is stored, the other person signs in on a new device,
    /// and the connection closes before the answer.
    Lost,
}

/// The conversation as the server keeps it, answering as the real one does
/// and checking in its order: a new epoch in `create_epoch`
/// (api/crates/server/src/encryption/direct.rs), a message in `store`
/// (api/crates/server/src/direct/post.rs) and `refusal`
/// (api/crates/server/src/direct/encryption.rs).
struct Stand {
    // The keys as this device reads them.
    keys: Value,
    account: Value,
    params: Value,
    answer: Value,
    // Every epoch with every envelope, and who made it.
    epochs: Vec<(Value, String)>,
    messages: Vec<Value>,
    before_epochs: VecDeque<Before>,
    before_messages: VecDeque<Before>,
    // After this many reads of the keys, someone signs in on a new device.
    device_after: Option<usize>,
    reads: usize,
    log: Vec<(String, String, Value)>,
    // The codes of the refusals given, in order.
    refused: Vec<String>,
    // Whether this session can register a device, as the server lets it.
    devices: bool,
}
impl Stand {
    fn new(keys: Value, f: &Value) -> Arc<Mutex<Self>> {
        let mut params = f["params"].clone();
        params["remainingAttempts"] = json!(10);
        let mut stand = Self {
            account: json!({"accountKey":keys["self"]["accountKey"],"device":null,"recoveryVersion":2,"backup":{"version":2}}),
            keys,
            params,
            answer: f["answer"].clone(),
            epochs: vec![],
            messages: vec![],
            before_epochs: VecDeque::new(),
            before_messages: VecDeque::new(),
            device_after: None,
            reads: 0,
            log: vec![],
            refused: vec![],
            devices: false,
        };
        // The web's epoch, as the server lists it.
        if stand.keys["currentEpoch"].is_object() {
            stand.keys["currentEpoch"]["sequence"] = json!(1);
            let peer = stand.peer();
            stand.keys["currentEpoch"]["createdById"] = json!(peer);
            stand
                .epochs
                .push((stand.keys["currentEpoch"].clone(), peer));
        }
        Arc::new(Mutex::new(stand))
    }
    fn me(&self) -> String {
        self.keys["self"]["userId"].as_str().unwrap().into()
    }
    fn peer(&self) -> String {
        self.keys["peer"]["userId"].as_str().unwrap().into()
    }
    fn add_device(&mut self) {
        let peer = self.keys["peer"]["userId"].clone();
        self.keys["recipients"].as_array_mut().unwrap().push(
            json!({"kind":"device","userId":peer,"keyId":crate::new_message_id(),"algorithm":"x25519"}),
        );
    }
    // An epoch as this device is given it: with its own envelope only.
    fn shown(&self, epoch: &Value) -> Value {
        let own = &self.keys["self"]["accountKey"]["keyId"];
        let mut shown = epoch.clone();
        shown["envelopes"] = json!(
            (epoch["envelopes"].as_array().into_iter().flatten())
                .filter(|e| &e["recipientKeyId"] == own)
                .collect::<Vec<_>>()
        );
        shown
    }
    /// The other person makes an epoch for today's keys, from their side.
    fn theirs(&mut self) -> Value {
        let mut view = self.keys.clone();
        view["self"] = self.keys["peer"].clone();
        view["peer"] = self.keys["self"].clone();
        let body = setup::made(&view).unwrap();
        let peer = self.peer();
        let (status, epoch) = self.create(&body, &peer);
        assert_eq!(status, 201, "{epoch}");
        epoch
    }
    fn refuse(&mut self, code: &str, mut body: Value) -> (u16, Value) {
        self.refused.push(code.into());
        body["code"] = json!(code);
        (409, body)
    }
    fn create(&mut self, body: &Value, author: &str) -> (u16, Value) {
        let id = &body["epochId"];
        if let Some((epoch, by)) = self.epochs.iter().find(|(e, _)| &e["id"] == id) {
            return if by == author {
                (200, self.shown(epoch))
            } else {
                self.refuse("epoch-exists", json!({}))
            };
        }
        let encryption = self.keys["encryption"].clone();
        if encryption["state"] != "on" {
            return self.refuse("encryption-off", json!({"encryption":encryption}));
        }
        if body["previousEpochId"] != encryption["currentEpochId"] {
            let current = encryption["currentEpochId"].clone();
            return self.refuse("epoch-stale", json!({"currentEpochId":current}));
        }
        let envelopes = body["envelopes"].as_array().unwrap();
        let devices = body["deviceKeyIds"].as_array().unwrap();
        let posted: HashSet<&Value> = (envelopes.iter().map(|e| &e["recipientKeyId"]))
            .chain(devices)
            .collect();
        let recipients = self.keys["recipients"].as_array().unwrap().clone();
        let required: HashSet<&Value> = recipients.iter().map(|r| &r["keyId"]).collect();
        if posted != required {
            let missing: Vec<_> = required.difference(&posted).collect();
            let extra: Vec<_> = posted.difference(&required).collect();
            return self.refuse("epoch-coverage", json!({"missing":missing,"extra":extra}));
        }
        let accounts = recipients.iter().filter(|r| r["kind"] == "account");
        if body["version"] != 2
            || envelopes.len() != 2
            || posted.len() != envelopes.len() + devices.len()
            || !accounts
                .clone()
                .all(|r| envelopes.iter().any(|e| e["recipientKeyId"] == r["keyId"]))
        {
            return (400, json!({}));
        }
        let epoch = json!({
            "id": id,
            "version": 2,
            "sequence": self.epochs.len() + 1,
            "previousEpochId": body["previousEpochId"],
            "createdById": author,
            "recipients": recipients,
            "envelopes": envelopes,
        });
        let shown = self.shown(&epoch);
        self.keys["currentEpoch"] = shown.clone();
        self.keys["encryption"]["currentEpochId"] = id.clone();
        self.epochs.push((epoch, author.into()));
        (201, shown)
    }
    fn post(&mut self, body: &Value) -> (u16, Value) {
        let me = self.me();
        let key = &body["clientMessageId"];
        // A send that went through before is answered first, whatever
        // epoch the retry was encrypted under.
        if let Some(stored) = self.messages.iter().find(|m| &m["id"] == key) {
            let same = stored["attachmentIds"] == body["attachmentIds"]
                && stored["encrypted"].is_object() == body["encrypted"].is_object();
            return if same {
                (200, stored.clone())
            } else {
                (409, json!({}))
            };
        }
        let encryption = self.keys["encryption"].clone();
        if !body["encrypted"].is_object() {
            if encryption["state"] == "on" {
                return self.refuse("encryption-required", json!({"encryption":encryption}));
            }
            let id = self.keys["conversationId"].clone();
            let message = json!({"channelId":id,"id":key,"author":{"id":me,"username":"me","displayName":"Me"},"content":body["content"],"createdAt":"2026-01-01T00:00:00Z","encrypted":null,"attachmentIds":body["attachmentIds"],"system":null,"attachments":[]});
            self.messages.push(message.clone());
            return (200, message);
        }
        if encryption["state"] != "on" {
            return self.refuse("encryption-off", json!({"encryption":encryption}));
        }
        if body["encrypted"]["epochId"] != encryption["currentEpochId"] {
            let current = encryption["currentEpochId"].clone();
            return self.refuse("epoch-not-current", json!({"currentEpochId":current}));
        }
        let (current, _) = (self.epochs.iter())
            .find(|(e, _)| e["id"] == encryption["currentEpochId"])
            .unwrap();
        let wrapped: HashSet<&Value> = (current["recipients"].as_array().unwrap().iter())
            .map(|r| &r["keyId"])
            .collect();
        let needed: HashSet<&Value> = (self.keys["recipients"].as_array().unwrap().iter())
            .map(|r| &r["keyId"])
            .collect();
        if wrapped != needed {
            return self.refuse("epoch-outdated", json!({}));
        }
        let id = self.keys["conversationId"].clone();
        let message = json!({"channelId":id,"id":key,"author":{"id":me,"username":"me","displayName":"Me"},"content":"","createdAt":"2026-01-01T00:00:00Z","encrypted":body["encrypted"],"attachmentIds":body["attachmentIds"],"system":null,"attachments":[]});
        self.messages.push(message.clone());
        (200, message)
    }
    /// The conversation's switch, as `switch` in direct.rs leaves it.
    fn switch(&mut self, state: &str, by: Option<&str>) {
        let since = (state == "on").then_some("2026-02-01T00:00:00Z");
        self.keys["encryption"] =
            json!({"state":state,"requestedById":by,"enabledAt":since,"currentEpochId":null});
        self.keys["currentEpoch"] = Value::Null;
    }
    fn reply(&mut self, method: &str, path: &str, body: Value) -> (u16, Value) {
        self.log.push((method.into(), path.into(), body.clone()));
        let me = self.me();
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
            // The friends list with this one conversation, and its page.
            ("GET", "/api/social") => {
                let (id, peer) = (&self.keys["conversationId"], self.peer());
                let encryption = &self.keys["encryption"];
                let user = json!({"id":peer,"username":"peer","displayName":"Peer"});
                let conversation = json!({"id":id,"peer":user,"unread":0,"encryption":encryption});
                let list =
                    json!({"friends":[],"requests":[],"blocked":[],"conversations":[conversation]});
                (200, list)
            }
            ("GET", p)
                if p.starts_with("/api/social/conversations/") && p.contains("/messages") =>
            {
                (200, json!({"messages":[],"nextCursor":null}))
            }
            ("DELETE", p) if p.starts_with("/api/social/friends/") => (200, json!({})),
            ("GET", "/api/me/encryption/backup") => (200, self.params.clone()),
            // As `register_device` (api/crates/server/src/encryption/account.rs):
            // the same key again is the same device; a new one is listed
            // among the keys every epoch must cover.
            ("POST", "/api/me/encryption/devices") if self.devices => {
                let again = self.account["device"]["publicKey"] == body["publicKey"];
                if !again {
                    let id = crate::new_message_id();
                    self.account["device"] = json!({"id":id,"algorithm":"x25519","publicKey":body["publicKey"],"label":body["label"]});
                    self.keys["currentDeviceKeyId"] = json!(id);
                    self.keys["recipients"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!({"kind":"device","userId":me,"keyId":id,"algorithm":"x25519"}));
                }
                let mut device = self.account["device"].clone();
                device["current"] = json!(true);
                (if again { 200 } else { 201 }, device)
            }
            ("POST", "/api/me/encryption/backup/unlock") => (200, self.answer.clone()),
            ("GET", p) if p.contains("/encryption/epochs?after=") => {
                let after: u64 = p.rsplit('=').next().unwrap().parse().unwrap();
                let epochs: Vec<_> = (self.epochs.iter())
                    .filter(|(e, _)| e["sequence"].as_u64().unwrap() > after)
                    .map(|(e, _)| self.shown(e))
                    .collect();
                let current = self.keys["encryption"]["currentEpochId"].clone();
                (
                    200,
                    json!({"currentEpochId":current,"epochs":epochs,"hasMore":false}),
                )
            }
            ("POST", p) if p.ends_with("/encryption/epochs") => {
                match self.before_epochs.pop_front() {
                    Some(Before::Theirs) => {
                        self.theirs();
                    }
                    Some(Before::Device) => self.add_device(),
                    Some(Before::Off) => self.keys["encryption"]["state"] = json!("off"),
                    Some(Before::Taken) => {
                        let mut taken = self.keys["currentEpoch"].clone();
                        taken["id"] = body["epochId"].clone();
                        taken["sequence"] = json!(self.epochs.len() + 1);
                        let peer = self.peer();
                        self.epochs.push((taken, peer));
                    }
                    Some(other) => panic!("{other:?} before an epoch"),
                    None => {}
                }
                self.create(&body, &me)
            }
            // A message for later, as the author's list names it.
            ("POST", p) if p.ends_with("/scheduled") => {
                let encryption = self.keys["encryption"].clone();
                if encryption["state"] == "on" {
                    return self.refuse("encryption-required", json!({"encryption":encryption}));
                }
                let target =
                    json!({"kind":"conversation","conversationId":self.keys["conversationId"]});
                let saved = json!({"id":crate::new_message_id(),"content":body["content"],"sendAt":body["sendAt"],"state":"pending","target":target,"attachments":[]});
                (200, saved)
            }
            ("POST", p) if p.ends_with("/encryption/request") => {
                self.switch("requested", Some(&me));
                (200, self.keys["encryption"].clone())
            }
            ("POST", p) if p.ends_with("/encryption/confirm") => {
                self.switch("on", None);
                (200, self.keys["encryption"].clone())
            }
            ("POST", p)
                if p.ends_with("/encryption/cancel") || p.ends_with("/encryption/disable") =>
            {
                self.switch("off", None);
                (200, self.keys["encryption"].clone())
            }
            ("POST", p) if p.ends_with("/messages") => {
                match self.before_messages.pop_front() {
                    Some(Before::HangUp) => return (0, Value::Null),
                    Some(Before::Fail) => return (500, json!({})),
                    Some(Before::Cut) => {
                        self.post(&body);
                        return (1, Value::Null);
                    }
                    Some(Before::Lost) => {
                        self.post(&body);
                        self.add_device();
                        return (0, Value::Null);
                    }
                    Some(Before::Theirs) => {
                        self.theirs();
                    }
                    Some(Before::Device) => self.add_device(),
                    Some(Before::Off) => self.keys["encryption"]["state"] = json!("off"),
                    Some(Before::On) => self.switch("on", None),
                    Some(other @ Before::Taken) => panic!("{other:?} before a message"),
                    None => {}
                }
                self.post(&body)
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
            if status == 1 {
                // Fewer bytes than announced, then the connection closes.
                let cut =
                    "HTTP/1.1 200 X\r\nContent-Length: 64\r\nConnection: close\r\n\r\n{\"id\"";
                let _ = stream.into_inner().write_all(cut.as_bytes());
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
            files: vec![],
            conversation: self.id.clone(),
            peer: self.peer.clone(),
            text: text.into(),
            key: crate::new_message_id(),
        };
        let post = social::transfer(self.api.clone(), op, &self.vault)?.await?;
        post.send(&self.api, &mut self.vault, &self.me).await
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
    fn refused(&self) -> Vec<String> {
        self.stand.lock().unwrap().refused.clone()
    }
    fn before_epochs(&self, events: &[Before]) {
        self.stand.lock().unwrap().before_epochs.extend(events);
    }
    fn before_messages(&self, events: &[Before]) {
        self.stand.lock().unwrap().before_messages.extend(events);
    }
    // The person makes new account keys; the server lists the new one.
    fn renew_peer(&self) -> Value {
        let (public, _) = setup::fresh_identity(None).unwrap();
        let renewed =
            json!({"keyId":crate::new_message_id(),"algorithm":"x25519","publicKey":public});
        let mut stand = self.stand.lock().unwrap();
        stand.keys["peer"]["accountKey"] = renewed.clone();
        for r in stand.keys["recipients"].as_array_mut().unwrap() {
            if r["kind"] == "account" && r["userId"] == self.peer.as_str() {
                r["keyId"] = renewed["keyId"].clone();
            }
        }
        renewed
    }
    // The safety code is confirmed here, as it stands on the server now.
    fn verify(&mut self) -> String {
        let pin = setup::safety(&self.stand.lock().unwrap().keys).unwrap();
        self.vault.locker.trust.verify(&self.peer, &pin).unwrap();
        pin
    }
    // Who made the epoch the server now sends under.
    fn current_by(&self) -> String {
        let stand = self.stand.lock().unwrap();
        let current = &stand.keys["encryption"]["currentEpochId"];
        let (_, by) = stand
            .epochs
            .iter()
            .find(|(e, _)| &e["id"] == current)
            .unwrap();
        by.clone()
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
    for (before, code) in [
        (Before::Theirs, "epoch-stale"),
        (Before::Device, "epoch-coverage"),
        (Before::Taken, "epoch-exists"),
    ] {
        let mut chat = Chat::new(true).await;
        assert_eq!(chat.unlock("").await, Ok(true));
        chat.before_epochs(&[before]);
        let message = sent(chat.send(code).await, code);
        assert_eq!(chat.refused(), [code]);
        let made = chat.epochs();
        // Someone else's epoch is sent under; otherwise a second one is made.
        let theirs = matches!(before, Before::Theirs);
        assert_eq!(made.len(), if theirs { 1 } else { 2 }, "{code}");
        assert_eq!(message.encrypted.unwrap()["epochId"], chat.current());
        let by = if theirs { &chat.peer } else { &chat.me };
        assert_eq!(&chat.current_by(), by);
    }
}

#[tokio::test]
async fn each_refusal_of_a_message_sends_again_under_the_keys_read_again() {
    for (before, code) in [
        (Before::Theirs, "epoch-not-current"),
        (Before::Device, "epoch-outdated"),
    ] {
        let mut chat = Chat::new(false).await;
        let before_epoch = chat.current();
        assert_eq!(chat.unlock("").await, Ok(true));
        // Something changed while this device heard nothing of it.
        chat.before_messages(&[before]);
        sent(chat.send(code).await, code);
        assert_eq!(chat.refused(), [code]);
        let posted = chat.messages();
        assert_eq!(posted.len(), 2, "{code}");
        assert_eq!(posted[0]["clientMessageId"], posted[1]["clientMessageId"]);
        assert_eq!(posted[0]["encrypted"]["epochId"], before_epoch);
        assert_eq!(posted[1]["encrypted"]["epochId"], chat.current());
        assert_ne!(chat.current(), before_epoch);
        // A newer epoch for the very same keys is sent under, not replaced.
        let theirs = matches!(before, Before::Theirs);
        assert_eq!(chat.epochs().len(), usize::from(!theirs));
    }
}

#[tokio::test]
async fn a_lost_answer_is_posted_again_twice_without_counting_a_round() {
    let mut chat = Chat::new(false).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    let device = Before::Device;
    chat.before_messages(&[Before::HangUp, Before::HangUp, device, device, device]);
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
    chat.before_messages(&[Before::HangUp; 3]);
    assert_eq!(chat.send("lost").await.unwrap_err(), NETWORK);
    assert_eq!(chat.messages().len(), 3);
}

#[tokio::test]
async fn a_message_stored_before_its_answer_was_lost_comes_back_as_stored() {
    // The retry goes under a newer epoch; the server answers it with the
    // message it stored under the one before (`produced` in
    // api/crates/server/src/direct/post.rs), which reads from the epoch
    // kept for reading.
    let mut chat = Chat::new(false).await;
    let before = chat.current();
    assert_eq!(chat.unlock("").await, Ok(true));
    chat.before_messages(&[Before::Lost]);
    let message = sent(chat.send("stored once").await, "stored once");
    let posted = chat.messages();
    assert_eq!(posted.len(), 2);
    assert_eq!(posted[0]["clientMessageId"], posted[1]["clientMessageId"]);
    assert_eq!(posted[0]["encrypted"]["epochId"], before);
    assert_ne!(chat.current(), before);
    assert_eq!(posted[1]["encrypted"]["epochId"], chat.current());
    assert_eq!(chat.epochs().len(), 1);
    assert_eq!(chat.stand.lock().unwrap().messages.len(), 1);
    assert_eq!(message.encrypted.unwrap()["epochId"], before);
    assert!(chat.vault.older.contains_key(before.as_str().unwrap()));
}

#[tokio::test]
async fn only_a_request_that_did_not_go_out_is_posted_again() {
    // As the web's transport (transport.ts 92–107): a server error or an
    // answer cut short is no network error, so the send ends there and the
    // composer keeps it to try again.
    for before in [Before::Fail, Before::Cut] {
        let mut chat = Chat::new(false).await;
        assert_eq!(chat.unlock("").await, Ok(true));
        chat.before_messages(&[before]);
        assert_eq!(chat.send("once").await.unwrap_err(), NETWORK, "{before:?}");
        assert_eq!(chat.messages().len(), 1, "{before:?}");
        assert!(chat.vault.retry.is_some(), "{before:?}");
    }
}

#[tokio::test]
async fn four_rounds_and_no_more() {
    let mut chat = Chat::new(true).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    chat.before_epochs(&[Before::Taken; 6]);
    assert_eq!(chat.send("x").await.unwrap_err(), GAVE_UP);
    assert_eq!(chat.epochs().len(), MAX_ATTEMPTS);
    assert!(chat.messages().is_empty());

    let mut chat = Chat::new(false).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    chat.before_messages(&[Before::Device; 6]);
    assert_eq!(chat.send("x").await.unwrap_err(), GAVE_UP);
    assert_eq!(chat.messages().len(), MAX_ATTEMPTS);

    // Other refusals are not tried again.
    let mut chat = Chat::new(true).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    chat.before_epochs(&[Before::Off]);
    assert_eq!(chat.send("x").await.unwrap_err(), SEND_FAILED);
    assert_eq!(chat.epochs().len(), 1);
    assert_eq!(chat.refused(), ["encryption-off"]);
}

#[tokio::test]
async fn encryption_switched_off_meanwhile_is_said_as_on_the_web() {
    // The message is refused: the web's words for a failed send, and the
    // conversation stays as it was (client.ts send).
    let mut chat = Chat::new(false).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    chat.before_messages(&[Before::Off]);
    assert_eq!(chat.send("refused").await.unwrap_err(), SEND_FAILED);
    assert_eq!(chat.refused(), ["encryption-off"]);
    assert!(!chat.vault.revoked(&chat.id));
    // The next send reads the keys again and finds encryption off: the
    // conversation changed, and the view says off, not the state before.
    let id = chat.id.clone();
    let next = chat.send("next").await;
    assert!(
        matches!(&next, Ok(View::Toggled(changed, None)) if *changed == id),
        "{next:?}"
    );
    assert_eq!(chat.messages().len(), 1);

    // A call start that finds it off says so the same way.
    let mut chat = Chat::new(false).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    chat.stand.lock().unwrap().keys["encryption"]["state"] = json!("off");
    let (api, id, peer) = (chat.api.clone(), chat.id.clone(), chat.peer.clone());
    let (result, locked) = chat.vault.call_keys(&api, &id, &peer).await;
    assert!(matches!(result, Err(LOCKED)));
    assert!(matches!(&locked, Some(View::Toggled(changed, None)) if *changed == id));
    // Nothing more to say once it was said, nor for a refusal that does
    // not lock.
    assert!(chat.vault.locked(&id).is_none());
    let mut chat = Chat::new(true).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    chat.before_epochs(&[Before::Off]);
    let (api, id, peer) = (chat.api.clone(), chat.id.clone(), chat.peer.clone());
    let (result, locked) = chat.vault.call_keys(&api, &id, &peer).await;
    assert!(matches!(result, Err(LOCKED)));
    assert!(locked.is_none() && !chat.vault.revoked(&chat.id));
}

#[tokio::test]
async fn a_new_account_key_confirmed_again_sends_under_a_new_epoch() {
    let mut chat = Chat::new(false).await;
    let before = chat.current();
    chat.verify();
    assert_eq!(chat.unlock("").await, Ok(true));
    let (stops, ends) = (chat.vault.stops.subscribe(), chat.vault.ends.subscribe());
    // The person made new account keys while this conversation was open.
    let renewed = chat.renew_peer();
    // The code was compared here: sending waits for the new one to be.
    assert_eq!(chat.send("refused").await.unwrap_err(), CHANGED);
    let pin = setup::safety(&chat.stand.lock().unwrap().keys).unwrap();
    let (api, me, id, peer) = (&chat.api, &chat.me, &chat.id, &chat.peer);
    let reviewed = chat.vault.review(api, me, id, peer, Some(&pin)).await;
    assert_eq!(reviewed, Ok(pin.clone()));
    // As the web: the code is kept and the epoch for the old key stops
    // sending, unannounced, so a call under way would go on.
    assert!(!stops.has_changed().unwrap() && !ends.has_changed().unwrap());
    assert!(chat.vault.active.is_none());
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
    // The old epoch's messages still read: their code was confirmed before.
    assert!(chat.vault.reader(&chat.id, &fixture()["message"]).is_ok());
}

#[tokio::test]
async fn a_new_account_key_of_someone_never_compared_is_followed() {
    // As the web (client.ts checkVerification): no lock, no reopen, no
    // review.
    let mut chat = Chat::new(false).await;
    let before = chat.current();
    assert_eq!(chat.unlock("").await, Ok(true));
    let renewed = chat.renew_peer();
    let event = json!({"conversationId":chat.id,"userId":chat.peer});
    let changed = chat
        .vault
        .changed(&chat.api, "DirectEncryptionKeysChanged", &event);
    assert!(changed.await.is_none());
    let pin = setup::safety(&chat.stand.lock().unwrap().keys).unwrap();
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
    assert!(chat.vault.reader(&chat.id, &fixture()["message"]).is_ok());

    // Without the notice, the send follows the key all the same.
    let mut chat = Chat::new(false).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    chat.renew_peer();
    sent(chat.send("unannounced").await, "unannounced");
    assert_eq!(chat.epochs().len(), 1);

    // Their epoch for the new key opens as it arrives.
    let mut chat = Chat::new(false).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    let epoch = {
        chat.renew_peer();
        chat.stand.lock().unwrap().theirs()
    };
    let event = json!({"conversationId":chat.id,"epoch":epoch});
    let changed = chat
        .vault
        .changed(&chat.api, "DirectEncryptionEpochCreated", &event);
    assert!(changed.await.is_none());
    assert!(chat.vault.older.contains_key(epoch["id"].as_str().unwrap()));
    let message = sent(chat.send("under theirs").await, "under theirs");
    assert_eq!(message.encrypted.unwrap()["epochId"], epoch["id"]);
    assert!(chat.epochs().is_empty());
}

#[tokio::test]
async fn a_retired_epoch_reads_only_under_a_code_that_may_be_read() {
    // Followed without a comparison, the epoch before reads on.
    let mut chat = Chat::new(false).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    let before = chat.current();
    chat.renew_peer();
    let message = sent(chat.send("new key").await, "new key");
    assert_ne!(chat.current(), before);
    let old = fixture()["message"].clone();
    assert!(chat.vault.older.contains_key(before.as_str().unwrap()));
    assert!(chat.vault.reader(&chat.id, &old).is_ok());
    // The new code confirmed here seals what came under the code never
    // compared, in this session as after a reopen and on the web.
    let pin = setup::safety(&chat.stand.lock().unwrap().keys).unwrap();
    let (api, me, id, peer) = (&chat.api, &chat.me, &chat.id, &chat.peer);
    let reviewed = chat.vault.review(api, me, id, peer, Some(&pin)).await;
    assert_eq!(reviewed, Ok(pin));
    assert!(chat.vault.reader(&chat.id, &old).is_err());
    let new = message.encrypted.unwrap();
    assert!(chat.vault.reader(&chat.id, &new).is_ok());
    assert_eq!(chat.unlock("").await, Ok(true));
    assert!(chat.vault.reader(&chat.id, &old).is_err());

    // Codes said to differ seal both, as no code was confirmed before.
    let mut chat = Chat::new(false).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    chat.renew_peer();
    let new = sent(chat.send("new key").await, "new key")
        .encrypted
        .unwrap();
    chat.vault.differ(&chat.peer).unwrap();
    assert!(chat.vault.reader(&chat.id, &old).is_err());
    assert!(chat.vault.reader(&chat.id, &new).is_err());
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
        opened
            .decrypt(&first.me, &message.id, &payload)
            .unwrap()
            .text,
        "elsewhere"
    );
    // The first device sends under it without making another.
    sent(first.send("here").await, "here");
    assert_eq!(first.epochs().len(), 1);
}

#[tokio::test]
async fn the_other_persons_epoch_arrives_through_the_hub() {
    let mut chat = Chat::new(false).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    // They sign in on a new device and make the epoch for it.
    let epoch = {
        let mut stand = chat.stand.lock().unwrap();
        stand.add_device();
        stand.theirs()
    };
    let event = json!({"conversationId":chat.id,"epoch":epoch});
    let changed = chat
        .vault
        .changed(&chat.api, "DirectEncryptionKeysChanged", &event);
    assert!(changed.await.is_none());
    let changed = chat
        .vault
        .changed(&chat.api, "DirectEncryptionEpochCreated", &event);
    assert!(changed.await.is_none());
    assert!(chat.vault.older.contains_key(epoch["id"].as_str().unwrap()));
    // This device sends under it and makes none of its own.
    let message = sent(chat.send("under theirs").await, "under theirs");
    assert_eq!(message.encrypted.unwrap()["epochId"], epoch["id"]);
    assert!(chat.epochs().is_empty());
    assert_eq!(chat.current_by(), chat.peer);
}

#[tokio::test]
async fn an_epoch_that_does_not_open_here_locks() {
    let mut chat = Chat::new(false).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    let epoch = chat.stand.lock().unwrap().theirs();
    // Their epoch with this device's envelope altered on the way.
    let mut broken = epoch.clone();
    let sealed = broken["envelopes"][0]["ciphertext"].as_str().unwrap();
    let mut bytes = BASE64.decode(sealed.as_bytes()).unwrap();
    bytes[0] ^= 1;
    broken["envelopes"][0]["ciphertext"] = json!(BASE64.encode(&bytes));
    let event = json!({"conversationId":chat.id,"epoch":broken});
    let changed = chat
        .vault
        .changed(&chat.api, "DirectEncryptionEpochCreated", &event);
    assert!(matches!(changed.await, Some(View::Changed(..))));
    assert!(chat.vault.safety(&chat.id).is_err());
    // The kept key stays, and the same epoch as sent opens.
    assert_eq!(chat.unlock("").await, Ok(true));
    let event = json!({"conversationId":chat.id,"epoch":epoch});
    let changed = chat
        .vault
        .changed(&chat.api, "DirectEncryptionEpochCreated", &event);
    assert!(changed.await.is_none());
}

#[tokio::test]
async fn a_changed_safety_code_still_locks_on_the_key_event() {
    // Only for someone whose code was compared here.
    let mut chat = Chat::new(false).await;
    chat.verify();
    assert_eq!(chat.unlock("").await, Ok(true));
    chat.renew_peer();
    let event = json!({"conversationId":chat.id,"userId":chat.peer});
    let changed = chat
        .vault
        .changed(&chat.api, "DirectEncryptionKeysChanged", &event);
    assert!(matches!(changed.await, Some(View::Changed(..))));
    assert!(chat.vault.safety(&chat.id).is_err() && !chat.vault.plain(&chat.id));
}

#[tokio::test]
async fn a_conversation_bound_to_someone_else_refuses_without_locking() {
    let mut chat = Chat::new(false).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    chat.vault.locker.trust.rebind(&chat.id, "someone-else");
    let reads = chat.stand.lock().unwrap().reads;
    // As the web's send: a changed code, before the keys are read.
    assert_eq!(chat.send("refused").await.unwrap_err(), CHANGED);
    assert_eq!(chat.stand.lock().unwrap().reads, reads);
    assert!(chat.messages().is_empty() && chat.epochs().is_empty());
    assert!(!chat.vault.revoked(&chat.id) && chat.vault.safety(&chat.id).is_ok());
}

#[tokio::test]
async fn a_new_epoch_never_lets_an_older_key_remove_the_kept_one() {
    let mut chat = Chat::new(false).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    // This account has a new key, kept here, while the conversation is still
    // open under the one before.
    let (public, payload) = setup::fresh_identity(None).unwrap();
    let renewed = json!({"keyId":crate::new_message_id(),"algorithm":"x25519","publicKey":public});
    chat.vault.locker.keep(&renewed, payload.as_bytes()).await;
    chat.vault.account.as_mut().unwrap()["accountKey"] = renewed.clone();
    let epoch = chat.stand.lock().unwrap().theirs();
    let event = json!({"conversationId":chat.id,"epoch":epoch});
    let changed = chat
        .vault
        .changed(&chat.api, "DirectEncryptionEpochCreated", &event);
    assert!(matches!(changed.await, Some(View::Changed(..))));
    let kept = chat.vault.locker.account(&renewed).await;
    assert!(matches!(kept, Ok(Some(_))));
}

#[tokio::test]
async fn a_call_takes_the_epoch_for_new_keys_and_goes_on() {
    // As the web's CallCrypto (callCrypto.ts 219–244): a key notice leaves
    // the call on the epoch it has, and the one decided for today's keys is
    // given to it.
    let mut chat = Chat::new(false).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    let (api, id, peer) = (chat.api.clone(), chat.id.clone(), chat.peer.clone());
    let (stops, ends) = (chat.vault.stops.subscribe(), chat.vault.ends.subscribe());
    let first = chat.vault.call_keys(&api, &id, &peer).await.0.unwrap();
    let mut session = first.call(&api, &id, &peer).await.unwrap();
    chat.stand.lock().unwrap().add_device();
    let event = json!({"conversationId":id,"userId":peer});
    let changed = chat
        .vault
        .changed(&api, "DirectEncryptionKeysChanged", &event);
    assert!(changed.await.is_none());
    let next = chat.vault.call_keys(&api, &id, &peer).await.0.unwrap();
    assert_ne!(next.id(), first.id());
    let sequence = next.give_to(&mut session, &id, &peer).unwrap();
    assert!(sequence > session.sending());
    assert_eq!(session.switch(sequence), Ok(true));
    assert!(!stops.has_changed().unwrap() && !ends.has_changed().unwrap());
    // Never to a call in another conversation.
    assert_eq!(next.give_to(&mut session, "elsewhere", &peer), Err(LOCKED));

    // Someone whose code was compared here: their new key locks the
    // conversation and stops the transfers while the call goes on, and once
    // the new code is confirmed and the conversation opened again, the call
    // takes the epoch for the new key.
    let mut chat = Chat::new(false).await;
    chat.verify();
    assert_eq!(chat.unlock("").await, Ok(true));
    let (api, me) = (chat.api.clone(), chat.me.clone());
    let (id, peer) = (chat.id.clone(), chat.peer.clone());
    let (stops, ends) = (chat.vault.stops.subscribe(), chat.vault.ends.subscribe());
    let first = chat.vault.call_keys(&api, &id, &peer).await.0.unwrap();
    let mut session = first.call(&api, &id, &peer).await.unwrap();
    let renewed = chat.renew_peer();
    let event = json!({"conversationId":id,"userId":peer});
    let changed = chat
        .vault
        .changed(&api, "DirectEncryptionKeysChanged", &event);
    assert!(matches!(changed.await, Some(View::Changed(..))));
    assert!(stops.has_changed().unwrap() && !ends.has_changed().unwrap());
    let refused = chat.vault.call_keys(&api, &id, &peer).await;
    assert!(matches!(refused, (Err(LOCKED), None)));
    let pin = setup::safety(&chat.stand.lock().unwrap().keys).unwrap();
    let reviewed = chat.vault.review(&api, &me, &id, &peer, Some(&pin)).await;
    assert_eq!(reviewed, Ok(pin));
    assert_eq!(chat.unlock("").await, Ok(true));
    let next = chat.vault.call_keys(&api, &id, &peer).await.0.unwrap();
    assert_eq!(next.directory["peer"]["accountKey"], renewed);
    let sequence = next.give_to(&mut session, &id, &peer).unwrap();
    assert_eq!(session.switch(sequence), Ok(true));
    assert!(!ends.has_changed().unwrap());
}

#[tokio::test]
async fn a_friend_removed_from_the_open_conversation_leaves_it_open() {
    let mut chat = Chat::new(false).await;
    let (api, me, id) = (chat.api.clone(), chat.me.clone(), chat.id.clone());
    for (op, open) in [
        (Op::Read(id.clone(), None), true),
        (Op::Remove(chat.peer.clone()), true),
        (Op::Refresh, false),
        // Nothing is open on the Friends page, and nothing opens.
        (Op::Remove(chat.peer.clone()), false),
    ] {
        assert!(social::run(&api, op, &mut chat.vault, &me).await.is_ok());
        assert_eq!(chat.vault.opened, open.then(|| id.clone()));
    }
}

#[tokio::test]
async fn navigation_stops_neither_a_call_nor_a_transfer() {
    // As the web, which keeps every conversation's keys (client.ts
    // callKeys): the list and the conversation shown again leave it open,
    // and another one opened in its place leaves a call on the epoch it has
    // and a transfer running.
    let mut chat = Chat::new(false).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    let (api, me) = (chat.api.clone(), chat.me.clone());
    let (id, peer) = (chat.id.clone(), chat.peer.clone());
    let started = chat.vault.call_keys(&api, &id, &peer).await.0.unwrap();
    let (stops, ends) = (chat.vault.stops.subscribe(), chat.vault.ends.subscribe());
    let transfer = chat.vault.guarded(std::future::pending::<ResultWire<()>>());
    let mut transfer = std::pin::pin!(transfer);
    for op in [Op::Refresh, Op::Read(id.clone(), None)] {
        assert!(social::run(&api, op, &mut chat.vault, &me).await.is_ok());
        let again = chat.vault.call_keys(&api, &id, &peer).await.0.unwrap();
        assert_eq!(again.id(), started.id());
    }
    let other = crate::new_message_id();
    let code = social::Secret::new(String::new());
    let unlock = Op::Unlock(other, peer.clone(), code);
    assert!(
        social::run(&api, unlock, &mut chat.vault, &me)
            .await
            .is_err()
    );
    assert!(!stops.has_changed().unwrap() && !ends.has_changed().unwrap());
    let waited = tokio::time::timeout(Duration::from_millis(50), transfer.as_mut());
    assert!(waited.await.is_err());
    // A changed account ends both.
    chat.vault.invalidate();
    assert!(stops.has_changed().unwrap() && ends.has_changed().unwrap());
    assert_eq!(transfer.await, Err(LOCKED));
}

#[tokio::test]
async fn the_last_attempt_left_goes_to_the_server_as_on_the_web() {
    // The web's unlock (client.ts) has no guard for it.
    let mut chat = Chat::new(false).await;
    chat.stand.lock().unwrap().params["remainingAttempts"] = json!(1);
    let code = fixture()["code"].as_str().unwrap().to_owned();
    assert_eq!(chat.unlock(&code).await, Ok(true));
    assert_eq!(chat.stand.lock().unwrap().posts("/backup/unlock").len(), 1);
}

#[tokio::test]
async fn an_epoch_for_a_key_never_seen_here_opens_under_a_code_that_may_be_read() {
    // As the web's openAccountEpoch (client.ts): the envelope carries the
    // person's key of its time, and the code computed with it is checked as
    // any other. Here they renewed their key before this device saw the old
    // one.
    let old = fixture()["message"].clone();
    let mut chat = Chat::new(false).await;
    chat.renew_peer();
    assert_eq!(chat.unlock("").await, Ok(true));
    assert!(chat.vault.reader(&chat.id, &old).is_ok());

    // The code of the old key confirmed here: it reads, read only.
    let mut chat = Chat::new(false).await;
    chat.verify();
    chat.renew_peer();
    assert_eq!(chat.unlock("").await, Ok(false));
    assert!(chat.vault.reader(&chat.id, &old).is_ok());

    // Only the new key's code confirmed: the old key's stays sealed.
    let mut chat = Chat::new(false).await;
    chat.renew_peer();
    chat.verify();
    assert_eq!(chat.unlock("").await, Ok(true));
    assert!(chat.vault.reader(&chat.id, &old).is_err());
}

#[tokio::test]
async fn this_session_is_registered_as_a_device_as_on_the_web() {
    // As the web's ensureDevice (client.ts): a new key when none is
    // registered, and the key kept here refreshed once a session.
    let mut chat = Chat::new(false).await;
    chat.stand.lock().unwrap().devices = true;
    let registered = |chat: &Chat| {
        chat.stand
            .lock()
            .unwrap()
            .posts("/api/me/encryption/devices")
    };
    assert_eq!(chat.unlock("").await, Ok(true));
    let first = registered(&chat);
    assert_eq!(first.len(), 1);
    // The next message goes under an epoch that covers it.
    sent(chat.send("with this device").await, "with this device");
    let device = chat.stand.lock().unwrap().account["device"]["id"].clone();
    let made = chat.epochs();
    assert_eq!(made.len(), 1);
    assert!(
        made[0]["deviceKeyIds"]
            .as_array()
            .unwrap()
            .contains(&device)
    );
    // Opened again in this session: nothing more.
    assert_eq!(chat.unlock("").await, Ok(true));
    assert_eq!(registered(&chat).len(), 1);
    // After a restart the kept key is registered again, as the same device.
    let locker = std::mem::take(&mut chat.vault.locker);
    chat.vault = Vault::new(locker);
    assert_eq!(chat.unlock("").await, Ok(true));
    let again = registered(&chat);
    assert_eq!(again.len(), 2);
    assert_eq!(again[1]["publicKey"], first[0]["publicKey"]);
    assert_eq!(chat.stand.lock().unwrap().account["device"]["id"], device);
}

#[tokio::test]
async fn opening_a_conversation_gives_up_on_a_server_that_does_not_answer() {
    // The worker's loop waits on it, so it is bounded as a whole.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let held: Vec<_> = listener.incoming().take(1).collect();
        std::thread::sleep(Duration::from_secs(30));
        drop(held);
    });
    let api = Api {
        origin,
        cookie: "mock=only".parse().unwrap(),
        server: "srv".into(),
        client: reqwest::Client::new(),
    };
    let mut vault = Vault::default();
    let (id, peer) = (crate::new_message_id(), crate::new_message_id());
    let code = social::Secret::new(String::new());
    let started = std::time::Instant::now();
    let unlock = social::run(&api, Op::Unlock(id, peer, code), &mut vault, "me");
    assert_eq!(unlock.await.unwrap_err(), crate::NETWORK);
    assert!(started.elapsed() < Duration::from_secs(15));
}

#[tokio::test]
async fn a_frame_under_an_epoch_the_call_was_not_given_has_it_looked_up() {
    // As the web's CallCrypto.lookUp and callEpoch (callCrypto.ts 253–265,
    // client.ts): the epoch a frame names by its 16 bits is read
    // from the server, opened under a code that may be read, and given to
    // the call, whose frames under it then open.
    use str0m::format::Codec;
    let mut chat = Chat::new(false).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    let (api, me) = (chat.api.clone(), chat.me.clone());
    let (id, peer) = (chat.id.clone(), chat.peer.clone());
    let first = chat.vault.call_keys(&api, &id, &peer).await.0.unwrap();
    let mut call = first.call(&api, &id, &peer).await.unwrap();
    // The other side moved to an epoch this call never heard of.
    let theirs = chat.stand.lock().unwrap().theirs();
    let sequence = theirs["sequence"].as_u64().unwrap();
    let named = sequence as u16;
    let found = chat
        .vault
        .call_epoch(&api, &id, &peer, named)
        .await
        .unwrap();
    assert_eq!(found.id(), theirs["id"]);
    let key = (&found.key[..], found.id.as_str());
    let mut sender =
        crate::voice::sframe::Session::new(key.0, key.1, sequence, &id, &peer, &me).unwrap();
    let frame = sender.seal(0, Codec::Opus, vec![1; 20]).unwrap();
    let voice = json!({"mid":"m","userId":peer,"kind":"audio","streamId":"voice"});
    call.bind(&[voice]).unwrap();
    assert!(call.open("m", &peer, Codec::Opus, &frame).is_none());
    assert_eq!(call.take_missing(), [named]);
    found.give_to(&mut call, &id, &peer).unwrap();
    assert_eq!(
        call.open("m", &peer, Codec::Opus, &frame),
        Some(vec![1; 20])
    );
    // One the server does not list, or one asked for someone else, cannot
    // be had.
    assert!(
        chat.vault
            .call_epoch(&api, &id, &peer, named + 1)
            .await
            .is_err()
    );
    let other = chat
        .vault
        .call_epoch(&api, &id, "someone-else", named)
        .await;
    assert_eq!(other.err(), Some(LOCKED));
    // Nor one under codes said to differ since.
    chat.vault.differ(&peer).unwrap();
    let refused = chat.vault.call_epoch(&api, &id, &peer, named).await;
    assert_eq!(refused.err(), Some(CHANGED));
}

#[tokio::test]
async fn a_plain_call_follows_with_the_epoch_the_web_would_take() {
    // As the web's followCall (client.ts). Not open here: the
    // newest epoch this device opens, whatever the switch says.
    let mut chat = Chat::new(false).await;
    let (api, id, peer) = (chat.api.clone(), chat.id.clone(), chat.peer.clone());
    let theirs = chat.stand.lock().unwrap().theirs();
    let (followed, locked) = chat.vault.follow_call(&api, &id, &peer).await;
    let followed = followed.unwrap();
    assert!(locked.is_none());
    assert_eq!(followed.id(), theirs["id"]);
    assert!(followed.session(&id, &peer).is_ok());
    assert!(followed.session("elsewhere", &peer).is_err());
    chat.stand.lock().unwrap().keys["encryption"]["state"] = json!("off");
    let off = chat.vault.follow_call(&api, &id, &peer).await.0.unwrap();
    assert_eq!(off.id(), theirs["id"]);

    // Just switched on, there is none, and the call waits for the
    // conversation to open here. Switched off, it waits for nothing.
    let mut chat = Chat::new(true).await;
    let (api, id, peer) = (chat.api.clone(), chat.id.clone(), chat.peer.clone());
    let none = chat.vault.follow_call(&api, &id, &peer).await.0;
    assert_eq!(none.err(), Some(crate::e2ee::NOT_OPEN));
    let mut off = Chat::new(true).await;
    off.stand.lock().unwrap().keys["encryption"]["state"] = json!("off");
    let none = off.vault.follow_call(&off.api, &off.id, &off.peer).await.0;
    assert_eq!(none.err(), Some(LOCKED));
    // Open here for sending while encrypted: the epoch the next message
    // would take, made for today's keys when there is none.
    assert_eq!(chat.unlock("").await, Ok(true));
    let (followed, locked) = chat.vault.follow_call(&api, &id, &peer).await;
    assert!(locked.is_none());
    let made = chat.epochs();
    assert_eq!(made.len(), 1);
    assert_eq!(followed.unwrap().id(), made[0]["epochId"]);

    // A code compared here that changed since: nothing to follow with.
    let mut chat = Chat::new(false).await;
    let (api, id, peer) = (chat.api.clone(), chat.id.clone(), chat.peer.clone());
    chat.verify();
    chat.renew_peer();
    let refused = chat.vault.follow_call(&api, &id, &peer).await.0;
    assert_eq!(refused.err(), Some(CHANGED));
}

#[tokio::test]
async fn the_chat_task_answers_each_thing_a_call_asks() {
    // What the voice task sends over its channel, as the worker's loop
    // hands it to `answer_call`: each answer goes back on its own reply,
    // and only a decision that locked the conversation leaves a view.
    use crate::e2ee::CallKeys;
    use tokio::sync::oneshot;
    let mut chat = Chat::new(false).await;
    assert_eq!(chat.unlock("").await, Ok(true));
    let (api, id, peer) = (chat.api.clone(), chat.id.clone(), chat.peer.clone());
    let pair = || (id.clone(), peer.clone());

    let (reply, started) = oneshot::channel();
    let (i, p) = pair();
    let answered = crate::worker::answer_call(&mut chat.vault, &api, CallKeys::Epoch(i, p, reply));
    assert!(matches!(answered.await, Ok(None)));
    let started = started.await.unwrap().unwrap();

    // Encrypted and open here: a plain call follows with the same epoch.
    let (reply, followed) = oneshot::channel();
    let (i, p) = pair();
    let answered = crate::worker::answer_call(&mut chat.vault, &api, CallKeys::Follow(i, p, reply));
    assert!(matches!(answered.await, Ok(None)));
    assert_eq!(followed.await.unwrap().unwrap().id(), started.id());

    // A frame under the other side's new epoch: looked up and opened.
    let theirs = chat.stand.lock().unwrap().theirs();
    let named = theirs["sequence"].as_u64().unwrap() as u16;
    let (reply, found) = oneshot::channel();
    let (i, p) = pair();
    let asked = CallKeys::Lookup(i, p, named, reply);
    let answered = crate::worker::answer_call(&mut chat.vault, &api, asked);
    assert!(matches!(answered.await, Ok(None)));
    assert_eq!(found.await.unwrap().unwrap().id(), theirs["id"]);
    // One nobody made: refused on the reply, and the task goes on.
    let (reply, missing) = oneshot::channel();
    let (i, p) = pair();
    let asked = CallKeys::Lookup(i, p, named.wrapping_add(7), reply);
    let answered = crate::worker::answer_call(&mut chat.vault, &api, asked);
    assert!(matches!(answered.await, Ok(None)));
    assert!(missing.await.unwrap().is_err());

    // A plain call in an encrypted conversation is refused.
    let (reply, plain) = oneshot::channel();
    let (i, p) = pair();
    let answered = crate::worker::answer_call(&mut chat.vault, &api, CallKeys::Plain(i, p, reply));
    assert!(matches!(answered.await, Ok(None)));
    assert_eq!(plain.await.unwrap(), Err(crate::e2ee::PLAIN_REFUSED));

    // Switched off meanwhile: the call start that finds it locks the
    // conversation, and the view that says so comes back.
    chat.stand.lock().unwrap().keys["encryption"]["state"] = json!("off");
    let (reply, refused) = oneshot::channel();
    let (i, p) = pair();
    let answered = crate::worker::answer_call(&mut chat.vault, &api, CallKeys::Epoch(i, p, reply));
    let view = answered.await;
    assert!(
        matches!(&view, Ok(Some(View::Toggled(changed, None))) if *changed == id),
        "{view:?}"
    );
    assert_eq!(refused.await.unwrap().err(), Some(LOCKED));
}

#[tokio::test]
async fn the_newest_message_reads_without_opening_its_conversation() {
    let f = fixture();
    // Under the current epoch, then under one that a newer replaced.
    for replaced in [false, true] {
        let mut chat = Chat::new(false).await;
        if replaced {
            chat.stand.lock().unwrap().theirs();
        }
        let user = json!({"id":chat.peer,"username":"peer","displayName":"Peer"});
        let last = json!({"id":f["messageId"],"channelId":chat.id,"author":user,"content":"",
            "createdAt":"2026-01-01T00:00:00Z","encrypted":f["message"],"system":null,
            "attachments":[]});
        let list = || -> social::State {
            let row = json!({"id":chat.id,"peer":user,"unread":0,"encryption":null,
                "lastMessage":last});
            let list = json!({"friends":[],"requests":[],"blocked":[],"conversations":[row]});
            serde_json::from_value(list).unwrap()
        };
        let said = |vault: &mut Vault| {
            let mut list = list();
            vault.present_last(&mut list);
            let last = list.conversations.remove(0).last_message.unwrap();
            last.decrypted.then_some(last.content)
        };
        assert_eq!(said(&mut chat.vault), None);
        let wanted = chat.vault.next_newest().unwrap();
        assert!(chat.vault.next_newest().is_none(), "asked for once");
        let found = wanted.fetch(chat.api.clone()).await.unwrap();
        let read = chat.vault.open_newest(&chat.me, found).await.unwrap();
        assert_eq!(read.content, "Zażółć 🌌");
        assert_eq!(said(&mut chat.vault), Some(read.content));
        // It opened nothing: its history stays sealed, and nothing is sent.
        let mut shown: Message = serde_json::from_value(last.clone()).unwrap();
        chat.vault.present(&mut shown);
        assert!(!shown.decrypted && chat.vault.revoked(&chat.id));
        // Codes said to differ, or keys that went, seal it again.
        chat.vault.differ(&chat.peer).unwrap();
        assert_eq!(said(&mut chat.vault), None);
    }
}

#[tokio::test]
async fn the_newest_message_waits_for_an_account_key_on_this_device() {
    let f = fixture();
    let mut chat = Chat::new(false).await;
    let kept = std::mem::take(&mut chat.vault.locker);
    let sealed = |vault: &mut Vault, epoch: &Value| {
        let user = json!({"id":chat.peer,"username":"peer","displayName":"Peer"});
        let mut encrypted = f["message"].clone();
        encrypted["epochId"] = epoch.clone();
        let mut message: Message = serde_json::from_value(
            json!({"id":crate::new_message_id(),"channelId":chat.id,"author":user,"content":"",
                "createdAt":"2026-01-01T00:00:00Z","encrypted":encrypted,"system":null,
                "attachments":[]}),
        )
        .unwrap();
        vault.present_newest(&mut message);
        assert!(!message.decrypted);
    };
    sealed(&mut chat.vault, &f["message"]["epochId"]);
    let wanted = chat.vault.next_newest().unwrap();
    let found = wanted.fetch(chat.api.clone()).await.unwrap();
    assert!(chat.vault.open_newest(&chat.me, found).await.is_none());
    // Without a key here nothing more is asked for.
    sealed(&mut chat.vault, &json!(crate::new_message_id()));
    assert!(chat.vault.next_newest().is_none());
    chat.vault.locker = kept;
    assert!(chat.vault.next_newest().is_some());
}
