//! The newest message of every conversation, as the messages rail says it.
//! It is read with the account key kept on this device, as the web decodes
//! its list (`load` in friends.ts), and opens no conversation: the epoch
//! read for it opens that one message and is never sent under.
use super::*;

#[derive(Default)]
pub(crate) struct Newest {
    // The message still sealed in each conversation.
    sealed: HashMap<String, Message>,
    // The epoch the newest message of each conversation was read under.
    epochs: HashMap<String, Epoch>,
    // The epochs asked for with the key now kept here, each once a
    // connection.
    asked: HashSet<String>,
    // The kept key that was, by its count, and whether it was of no use.
    kept: u32,
    useless: bool,
}
/// The epoch of a sealed message, to be asked for.
pub(crate) struct Wanted {
    conversation: String,
    epoch: String,
}
/// What the server says of it: the people's public keys, and the epoch with
/// its sealed envelopes.
pub(crate) struct Found {
    conversation: String,
    keys: Value,
    epoch: Value,
}

impl Newest {
    /// The connection is back: what it took with it is asked for once more,
    /// and so is every other message still sealed. What was read stays read.
    pub(super) fn again(&mut self) {
        self.asked.clear()
    }
}
impl Wanted {
    pub(crate) async fn fetch(self, api: std::sync::Arc<Api>) -> ResultWire<Found> {
        let id = &self.conversation;
        let keys = directory(&api, id).await?;
        let current = &keys["currentEpoch"];
        let epoch = if current["id"] == self.epoch.as_str() {
            current.clone()
        } else {
            self.listed(&api).await?
        };
        Ok(Found {
            conversation: self.conversation,
            keys,
            epoch,
        })
    }
    async fn listed(&self, api: &Api) -> ResultWire<Value> {
        let mut after = 0;
        for _ in 0..128 {
            let page = setup::epochs(api, &self.conversation, after).await?;
            let epochs = page["epochs"].as_array().ok_or(INVALID)?;
            if let Some(found) = epochs.iter().find(|e| e["id"] == self.epoch.as_str()) {
                return Ok(found.clone());
            }
            let last = epochs.last().and_then(|e| e["sequence"].as_u64());
            after = last
                .filter(|last| page["hasMore"] == true && *last > after)
                .ok_or(LOCKED)?;
        }
        Err(INVALID)
    }
}

impl Vault {
    /// [Vault::present] for the newest message of a conversation that need
    /// not be open. One that stays sealed is kept until its epoch is read.
    pub(crate) fn present_newest(&mut self, message: &mut Message) {
        self.read(message, true);
        let id = &message.channel_id;
        if message.encrypted.is_some() && !message.decrypted {
            self.newest.sealed.insert(id.clone(), message.clone());
        } else {
            self.newest.sealed.remove(id);
        }
    }
    /// The same for every conversation in `list`.
    pub(super) fn present_last(&mut self, list: &mut crate::social::State) {
        for c in &mut list.conversations {
            if let Some(last) = &mut c.last_message {
                self.present_newest(last)
            }
        }
    }
    pub(super) fn newest_reader(&self, conversation: &str, data: &Value) -> ResultWire<&Epoch> {
        let id = field(data, "epochId")?;
        (self.newest.epochs.get(conversation))
            .filter(|e| e.conversation == conversation && e.id == id)
            .filter(|e| self.retired_readable(e))
            .ok_or(LOCKED)
    }
    /// The next epoch to ask for. None while the connection is away, or
    /// while the kept key is of no use or there is none: another one starts
    /// over.
    pub(crate) fn next_newest(&mut self) -> Option<Wanted> {
        if self.is_away() {
            return None;
        }
        let kept = self.locker.kept();
        let n = &mut self.newest;
        if n.kept != kept {
            n.kept = kept;
            n.useless = false;
            n.asked.clear();
        }
        if n.useless {
            return None;
        }
        let wanted = n.sealed.iter().find_map(|(conversation, message)| {
            let epoch = message.encrypted.as_ref()?["epochId"].as_str()?;
            (!n.asked.contains(epoch)).then(|| Wanted {
                conversation: conversation.clone(),
                epoch: epoch.to_owned(),
            })
        })?;
        n.asked.insert(wanted.epoch.clone());
        Some(wanted)
    }
    /// Opens the epoch found and the message that waits for it, under the
    /// rules an older epoch opens by: the kept key, the person the
    /// conversation is bound to, and a code that may be read here.
    pub(crate) async fn open_newest(&mut self, me: &str, found: Found) -> Option<Message> {
        let Found {
            conversation: id,
            keys,
            epoch,
        } = found;
        let mut message = self.newest.sealed.get(&id)?.clone();
        let own = &keys["self"]["accountKey"];
        let peer = field(&keys["peer"], "userId").ok()?;
        if keys["conversationId"] != id.as_str()
            || keys["self"]["userId"] != me
            || me == peer
            || !self.locker.trust.bind(&id, peer).ok()?
        {
            return None;
        }
        self.keys_read(&id, peer, &keys).ok()?;
        // Asked for another key, the locker would delete the one it has.
        if !self.locker.holds(own) {
            self.newest.useless = true;
            return None;
        }
        let account = self.locker.account(own).await.ok()??;
        let previous = self.locker.trust.known(peer).to_vec();
        let codes = self.locker.trust.readable(peer);
        let opened =
            setup::historical(&account, &keys, &epoch, &previous, codes.as_deref()).ok()?;
        self.newest.epochs.insert(id, opened);
        self.present_newest(&mut message);
        message.decrypted.then_some(message)
    }
}

#[test]
fn an_outage_leaves_what_was_read_and_asks_once_more_for_the_rest() {
    let directory = json!({"currentEpoch":{"id":"now","sequence":1}});
    let mut epoch = Epoch::sample("dm", "me", "peer", directory);
    epoch.codes = vec!["code".into()];
    let sealed = epoch.encrypt("m", "hi", &[]).unwrap();
    let last = |conversation: &str, id: &str, epoch: &str| -> Message {
        let mut sealed = sealed.clone();
        sealed["epochId"] = json!(epoch);
        serde_json::from_value(json!({
            "id":id,"channelId":conversation,"content":"","createdAt":"now",
            "author":{"id":"me","username":"me","displayName":"Me"},
            "encrypted":sealed,"system":null,"attachments":[],
        }))
        .unwrap()
    };
    let reads = |vault: &mut Vault| {
        let mut message = last("dm", "m", "now");
        vault.present_newest(&mut message);
        message.decrypted && message.content == "hi"
    };
    let asks = |vault: &mut Vault| vault.next_newest().map(|w| (w.conversation, w.epoch));
    let mut vault = Vault::default();
    vault.newest.epochs.insert("dm".into(), epoch);
    assert!(reads(&mut vault));
    vault.present_newest(&mut last("other", "n", "unknown"));
    let other = Some(("other".to_owned(), "unknown".to_owned()));
    // The answer to the only question is lost with the connection.
    assert_eq!(asks(&mut vault), other);
    assert_eq!(asks(&mut vault), None);
    vault.away();
    assert_eq!(asks(&mut vault), None);
    assert!(reads(&mut vault));
    vault.back();
    assert_eq!(asks(&mut vault), other);
    assert_eq!(asks(&mut vault), None);
    // Signing out leaves nothing to read.
    vault.lock();
    assert!(!reads(&mut vault));
}
