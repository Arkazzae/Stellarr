//! What the conversation's switch lets out of this device in the clear, and
//! what this device remembers of it: a conversation that was encrypted here
//! takes no plaintext until its switch-off is accepted here, whatever the
//! server says of it since.
use super::*;
use crate::e2ee::locker::{Memory, TRUST};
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
    /// The person agrees to go on without encryption.
    async fn accept(&mut self) -> social::Conversation {
        let op = Op::Disable(self.id.clone(), self.peer.clone(), None);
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
