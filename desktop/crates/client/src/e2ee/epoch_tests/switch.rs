//! What the conversation's switch lets out of this device in the clear, and
//! what this device remembers of it: a conversation that was encrypted here
//! takes no plaintext until its switch-off is accepted here, whatever the
//! server says of it since.
use super::*;
use crate::e2ee::CallKeys;
use crate::e2ee::locker::{Memory, TRUST};
use crate::social::attach::Uploads;
use std::path::PathBuf;

/// This device: its keystore and folder outlive the app.
struct Device {
    store: Arc<Memory>,
    dir: PathBuf,
}
impl Drop for Device {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
        let _ = std::fs::remove_file(&self.dir);
    }
}
impl Device {
    /// The app closed and started again.
    async fn restart(&self, chat: &mut Chat) {
        let origin = "https://chat.example.test";
        let locker = Locker::with(self.store.clone(), self.dir.clone(), origin, &chat.me);
        chat.vault = Vault::new(locker.await);
    }
}
/// The conversation of the fixture, encrypted, on a device that keeps its
/// keys and what it knows of people.
async fn kept() -> (Chat, Device) {
    let mut chat = Chat::new(false).await;
    let own = chat.stand.lock().unwrap().keys["self"]["accountKey"].clone();
    let account = chat.vault.locker.account(&own).await.unwrap().unwrap();
    let name = format!("stellarr-switch-{}", crate::new_message_id());
    let device = Device {
        store: Arc::default(),
        dir: std::env::temp_dir().join(name),
    };
    device.restart(&mut chat).await;
    chat.vault.locker.keep(&own, &account.payload).await;
    (chat, device)
}
/// The same on a device that never saw it encrypted: nobody asked yet.
async fn plain() -> (Chat, Device) {
    let (chat, device) = kept().await;
    chat.says("off", None);
    (chat, device)
}
impl Chat {
    async fn run(&mut self, op: Op) -> ResultWire<View> {
        let api = self.api.clone();
        social::run(&api, op, &mut self.vault, &self.me).await
    }
    fn says(&self, state: &str, by: Option<&str>) {
        self.stand.lock().unwrap().switch(state, by)
    }
    /// The conversation as opening it shows it.
    async fn opened(&mut self) -> social::Conversation {
        self.list(Op::Read(self.id.clone(), None)).await
    }
    async fn list(&mut self, op: Op) -> social::Conversation {
        match self.run(op).await {
            Ok(View::Conversation(mut list, ..)) => list.conversations.remove(0),
            other => panic!("{other:?}"),
        }
    }
    /// The hub's word that the switch stands as the server has it now.
    async fn told(&mut self) -> Option<View> {
        let encryption = self.stand.lock().unwrap().keys["encryption"].clone();
        let event = json!({"conversationId":self.id,"encryption":encryption});
        let api = self.api.clone();
        let name = "DirectEncryptionChanged";
        self.vault.changed(&api, name, &event).await
    }
    /// The person agrees to go on without encryption.
    async fn accept(&mut self) -> social::Conversation {
        let known = self.opened().await.encryption;
        let known = known.filter(|e| e.state != "off");
        let op = Op::Disable(self.id.clone(), self.peer.clone(), known);
        self.list(op).await
    }
    /// Whether plaintext goes out. What is refused never leaves the device.
    async fn writes(&mut self) -> bool {
        let before = self.messages().len();
        let op = Op::Send {
            conversation: self.id.clone(),
            peer: self.peer.clone(),
            text: "jawne".into(),
            key: crate::new_message_id(),
        };
        let sent = matches!(self.run(op).await, Ok(View::Sent(_)));
        assert_eq!(self.messages().len() - before, usize::from(sent));
        sent
    }
}

#[tokio::test]
async fn a_conversation_encrypted_here_is_asked_about_once_after_a_restart() {
    // Seen encrypted in the lists alone, or opened with its key.
    for opened in [false, true] {
        let (mut chat, device) = kept().await;
        if opened {
            assert_eq!(chat.unlock("").await, Ok(true));
        } else {
            chat.opened().await;
        }
        // The other person switched it off while the app was closed, or the
        // server says they did.
        chat.says("off", None);
        for _ in 0..2 {
            device.restart(&mut chat).await;
            let shown = chat.opened().await;
            assert!(shown.takes_plain() && !shown.plain());
            assert!(!chat.writes().await);
        }
        assert!(chat.accept().await.plain());
        assert!(chat.writes().await);
        device.restart(&mut chat).await;
        assert!(chat.opened().await.plain());
        assert!(chat.writes().await);
    }
}

#[tokio::test]
async fn a_request_after_a_restart_opens_nothing_that_was_encrypted_here() {
    for mine in [true, false] {
        let (mut chat, device) = kept().await;
        chat.opened().await;
        device.restart(&mut chat).await;
        let by = if mine { &chat.me } else { &chat.peer }.clone();
        chat.says("requested", Some(&by));
        assert!(!chat.opened().await.plain());
        assert!(!chat.writes().await);
    }
}

#[tokio::test]
async fn no_key_is_used_before_the_device_kept_that_it_is_encrypted() {
    let (mut chat, device) = kept().await;
    let (id, peer) = (chat.id.clone(), chat.peer.clone());
    assert_eq!(chat.vault.locker.trust.bind(&id, &peer), Ok(true));
    // The folder turns into a file: nothing more can be written.
    std::fs::remove_dir_all(&device.dir).unwrap();
    std::fs::write(&device.dir, b"").unwrap();
    assert_eq!(chat.unlock("").await, Err(TRUST));
    assert!(chat.vault.active.is_none() && chat.vault.older.is_empty());
    // It takes no plaintext in this session even so.
    chat.says("off", None);
    assert!(!chat.opened().await.plain() && !chat.writes().await);
}

impl Chat {
    /// What goes out in the clear: a message, one for later, a call and a
    /// file ahead of its message.
    async fn lets_out(&mut self) -> [bool; 4] {
        let (api, id, peer) = (self.api.clone(), self.id.clone(), self.peer.clone());
        let writes = self.writes().await;
        let later = social::Plan {
            content: "jawne".into(),
            at: crate::chat_ops::agenda::utc_after(120),
            files: vec![],
        };
        let op = Op::Plan(id.clone(), peer.clone(), later);
        let plans = match social::transfer(api.clone(), op, &self.vault) {
            Ok(job) => {
                let post = job.await.unwrap();
                let sent = post.send(&api, &mut self.vault, &self.me).await;
                matches!(sent, Ok(View::Queued(_)))
            }
            Err(_) => false,
        };
        let calls = self.calls().await.is_ok();
        let file = crate::chat_ops::uploads::Source::Bytes {
            name: "a.txt".into(),
            data: b"jawne".to_vec().into(),
        };
        let start = Uploads::default().start(api, &self.vault, [id, peer], file.into(), false);
        [writes, plans, calls, start.is_none()]
    }
    /// Whether a plain call may start, as the voice task asks.
    async fn calls(&mut self) -> ResultWire<()> {
        let (reply, answer) = tokio::sync::oneshot::channel();
        let ask = CallKeys::Plain(self.id.clone(), self.peer.clone(), reply);
        let api = self.api.clone();
        let view = crate::worker::answer_call(&mut self.vault, &api, ask).await;
        assert!(matches!(view, Ok(None)));
        answer.await.unwrap()
    }
}
const ALL: [bool; 4] = [true; 4];
const NONE: [bool; 4] = [false; 4];

#[tokio::test]
async fn a_request_that_waits_holds_back_nothing() {
    for mine in [true, false] {
        let (mut chat, device) = plain().await;
        assert!(chat.opened().await.plain());
        if mine {
            let asked = chat.list(Op::Enable(chat.id.clone(), false)).await;
            assert!(asked.plain() && asked.encryption.unwrap().state == "requested");
        } else {
            let peer = chat.peer.clone();
            chat.says("requested", Some(&peer));
        }
        // The hub says so, and nothing closes.
        let view = chat.told().await;
        assert!(
            matches!(&view, Some(View::Switched(id, e)) if *id == chat.id && e.state == "requested"),
            "{view:?}"
        );
        assert_eq!(chat.lets_out().await, ALL);
        device.restart(&mut chat).await;
        assert!(chat.opened().await.plain());
        assert_eq!(chat.lets_out().await, ALL);
        // Taken back or refused, it was a request all along.
        chat.says("off", None);
        assert!(matches!(chat.told().await, Some(View::Switched(..))));
        assert_eq!(chat.lets_out().await, ALL);
    }
}

#[tokio::test]
async fn whatever_the_server_says_after_on_lets_nothing_out() {
    for state in ["requested", "off"] {
        // From the hub, or in the lists alone.
        for hub in [true, false] {
            let (mut chat, _device) = kept().await;
            let shown = chat.opened().await;
            assert!(shown.held && !shown.takes_plain());
            let peer = chat.peer.clone();
            chat.says(state, (state == "requested").then_some(&*peer));
            if hub {
                let view = chat.told().await;
                assert!(matches!(view, Some(View::Changed(..))), "{view:?}");
            }
            assert_eq!(chat.lets_out().await, NONE);
            let shown = chat.opened().await;
            assert!(shown.takes_plain() && !shown.plain());
            assert_eq!(chat.lets_out().await, NONE);
            // Another request, or the end of one, changes nothing of that.
            for (next, by) in [("off", None), ("requested", Some(&*peer)), ("off", None)] {
                chat.says(next, by);
                chat.told().await;
                assert_eq!(chat.lets_out().await, NONE);
            }
            assert!(chat.accept().await.plain());
            assert_eq!(chat.lets_out().await, ALL);
        }
    }
}

#[tokio::test]
async fn a_request_lifts_no_hold_there_was_before_it() {
    let (mut chat, _device) = plain().await;
    let (id, peer) = (chat.id.clone(), chat.peer.clone());
    // The conversation is bound to another person here.
    chat.vault.locker.trust.rebind(&id, "someone-else");
    for state in ["off", "requested"] {
        chat.says(state, (state == "requested").then_some(&*peer));
        assert!(!chat.opened().await.plain());
        assert_eq!(chat.lets_out().await, NONE);
    }

    // Their code was compared here, and no plaintext agreed to since.
    let (mut chat, _device) = plain().await;
    let (id, peer) = (chat.id.clone(), chat.peer.clone());
    assert_eq!(chat.vault.locker.trust.bind(&id, &peer), Ok(true));
    chat.verify();
    for state in ["off", "requested"] {
        chat.says(state, (state == "requested").then_some(&*peer));
        chat.told().await;
        assert!(!chat.opened().await.plain());
        assert_eq!(chat.lets_out().await, NONE);
    }
    // Refusing their request is the consent. As on the web, our own request
    // takes it back, and taking that request back does not return it.
    assert!(chat.accept().await.plain());
    assert_eq!(chat.lets_out().await, ALL);
    let asked = chat.list(Op::Enable(id.clone(), false)).await;
    assert!(asked.takes_plain() && !asked.plain());
    assert_eq!(chat.lets_out().await, NONE);
    let back = chat.list(Op::Disable(id, peer, asked.encryption)).await;
    assert!(back.takes_plain() && !back.plain());
    assert_eq!(chat.lets_out().await, NONE);
    assert!(chat.accept().await.plain());
}

#[tokio::test]
async fn a_request_accepted_while_a_message_is_on_its_way_lets_no_more_out() {
    // Before the last look at the lists: the message stays here, and what
    // the lists say later changes nothing.
    let (mut chat, _device) = plain().await;
    assert!(chat.opened().await.plain());
    chat.says("on", None);
    assert_eq!(chat.lets_out().await, NONE);
    chat.says("off", None);
    assert_eq!(chat.lets_out().await, NONE);
    assert!(chat.messages().is_empty() && !chat.opened().await.plain());

    // After it: the message is out, and the server refuses it, as it does
    // the web's. Nothing follows it once the hub has said so.
    let (mut chat, _device) = plain().await;
    assert!(chat.opened().await.plain());
    chat.before_messages(&[Before::On]);
    let op = Op::Send {
        conversation: chat.id.clone(),
        peer: chat.peer.clone(),
        text: "jawne".into(),
        key: crate::new_message_id(),
    };
    assert!(chat.run(op).await.is_err());
    assert_eq!(chat.refused(), ["encryption-required"]);
    assert!(chat.stand.lock().unwrap().messages.is_empty());
    assert!(matches!(chat.told().await, Some(View::Changed(..))));
    assert_eq!(chat.lets_out().await, NONE);
    assert_eq!(chat.messages().len(), 1);
}

#[tokio::test]
async fn an_accepted_request_is_kept_before_any_key_is_used() {
    // Our consent to their request, and theirs to ours.
    for mine in [true, false] {
        let (mut chat, device) = plain().await;
        if mine {
            let on = chat.list(Op::Enable(chat.id.clone(), true)).await;
            assert!(on.encryption.unwrap().state == "on");
        } else {
            chat.says("on", None);
            assert!(matches!(chat.told().await, Some(View::Changed(..))));
        }
        chat.says("off", None);
        device.restart(&mut chat).await;
        assert!(!chat.opened().await.plain());
        assert_eq!(chat.lets_out().await, NONE);
    }
}
