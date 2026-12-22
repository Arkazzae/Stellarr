//! Keys a direct call asks for beyond the epoch it starts with, as the web's
//! call key source gives them (adapters/encryption.ts 24–37): the epoch a
//! plain call follows its conversation into encryption with (client.ts
//! followCall), and the epoch a frame names that the call was not given
//! (client.ts callEpoch).
use super::*;
use std::sync::Arc;

// The chat task waits on these, so they are bounded like a key event's read.
const LIMIT: std::time::Duration = std::time::Duration::from_secs(5);

impl Epoch {
    /// The frame keys of a call that follows its conversation into
    /// encryption under this epoch, decided for it just now.
    pub(crate) fn session(
        &self,
        id: &str,
        peer: &str,
    ) -> ResultWire<crate::voice::sframe::Session> {
        if self.conversation != id || self.peer != peer {
            return Err(LOCKED);
        }
        let sequence = self.sequence.ok_or(LOCKED)?;
        crate::voice::sframe::Session::new(&self.key, &self.id, sequence, id, &self.me, peer)
    }
}

// Every epoch of the conversation as the server lists it, oldest first.
async fn listed(api: &Api, id: &str) -> ResultWire<Vec<Value>> {
    let mut after = 0;
    let mut all = Vec::new();
    for _ in 0..128 {
        let page: Value = http::read(api.session(api.client.get(format!(
            "{}/api/social/conversations/{id}/encryption/epochs?after={after}",
            api.origin
        ))))
        .await?;
        let previous = after;
        for item in page["epochs"].as_array().ok_or(INVALID)? {
            let sequence = item["sequence"].as_u64().ok_or(INVALID)?;
            if sequence <= after || all.len() >= 4096 {
                return Err(INVALID);
            }
            after = sequence;
            all.push(item.clone());
        }
        if page["hasMore"] != true {
            return Ok(all);
        }
        if after <= previous {
            return Err(INVALID);
        }
    }
    Err(INVALID)
}

impl Vault {
    // The keys of `id` as read now, when a call may take an epoch of the
    // conversation, as the web's accountPair and checkVerification decide
    // (client.ts followCall and callEpoch): it is bound to `peer`, and a code
    // compared here still holds.
    async fn for_call(&mut self, api: &Api, id: &str, peer: &str) -> ResultWire<Value> {
        let keys = directory(api, id).await?;
        if keys["conversationId"] != id
            || keys["peer"]["userId"] != peer
            || keys["self"]["userId"] == peer
        {
            return Err(LOCKED);
        }
        if !self.locker.trust.bind(id, peer)? {
            return Err(CHANGED);
        }
        if self.code_changed(peer, Some(&setup::safety(&keys)?)) {
            return Err(CHANGED);
        }
        Ok(keys)
    }
    // The account key kept here, when it is the one `keys` name.
    async fn own_key(&mut self, api: &Api, keys: &Value) -> ResultWire<Account> {
        let own = &keys["self"]["accountKey"];
        let account = match &self.account {
            Some(account) => account.clone(),
            None => Self::account(api).await?,
        };
        if &account["accountKey"] != own {
            return Err(LOCKED);
        }
        self.locker.account(own).await?.ok_or(CODE)
    }

    // Opens `item`, an epoch of the conversation `keys` are of, when it was
    // made under a code that may be read here.
    fn for_reading(
        &self,
        private: &Account,
        keys: &Value,
        peer: &str,
        item: &Value,
    ) -> ResultWire<Epoch> {
        let previous = self.locker.trust.known(peer);
        let codes = self.locker.trust.readable(peer);
        setup::historical(private, keys, item, previous, codes.as_deref())
    }

    /// The epoch a plain call follows its conversation into encryption
    /// with, as the web's followCall (client.ts): while it is
    /// encrypted and open here for sending, the one the next message would
    /// go out with, and otherwise the newest this device can open. Without
    /// one the answer is `NOT_OPEN` while the conversation is encrypted: as
    /// it opens here, it gets one. When deciding it locked the conversation,
    /// the view that says so comes with it.
    pub(crate) async fn follow_call(
        &mut self,
        api: &Api,
        id: &str,
        peer: &str,
    ) -> (ResultWire<Arc<Epoch>>, Option<crate::social::View>) {
        let read = tokio::time::timeout(LIMIT, async {
            let keys = self.for_call(api, id, peer).await?;
            self.keys_read(id, peer, &keys)?;
            let private = self.own_key(api, &keys).await;
            Ok((keys, private))
        });
        let (keys, private) = match read.await.unwrap_or(Err(NETWORK)) {
            Ok(read) => read,
            Err(error) => return (Err(error), None),
        };
        let on = keys["encryption"]["state"] == "on";
        let waits = |error: &'static str| match error {
            LOCKED | CODE if on => NOT_OPEN,
            error => error,
        };
        let private = match private {
            Ok(private) => private,
            Err(error) => return (Err(waits(error)), None),
        };
        if on && self.open_for(id).is_some() {
            return self.call_keys(api, id, peer).await;
        }
        let newest = tokio::time::timeout(LIMIT, async {
            let listed = listed(api, id).await?;
            (listed.iter().rev())
                .find_map(|item| self.for_reading(&private, &keys, peer, item).ok())
                .map(Arc::new)
                .ok_or(LOCKED)
        });
        (newest.await.unwrap_or(Err(NETWORK)).map_err(waits), None)
    }

    /// The epoch a frame of the call in `id` names by the low 16 bits of its
    /// sequence, as the web's callEpoch (client.ts): while the
    /// person and a code compared here still hold, one kept here for
    /// reading, or else the newest the server lists under them, opened only
    /// when it was made under a code that may be read here.
    pub(crate) async fn call_epoch(
        &mut self,
        api: &Api,
        id: &str,
        peer: &str,
        named: u16,
    ) -> ResultWire<Arc<Epoch>> {
        let under = |sequence: Option<u64>| sequence.is_some_and(|s| s as u16 == named);
        let found = tokio::time::timeout(LIMIT, async {
            let keys = self.for_call(api, id, peer).await?;
            let private = self.own_key(api, &keys).await?;
            let held = (self.older.values())
                .filter(|e| e.conversation == id && e.peer == peer && under(e.sequence))
                .filter(|e| self.retired_readable(e))
                .max_by_key(|e| e.sequence);
            if let Some(epoch) = held {
                return Ok(Arc::new(epoch.reading()));
            }
            let listed = listed(api, id).await?;
            let item = (listed.iter())
                .filter(|item| under(item["sequence"].as_u64()))
                .max_by_key(|item| item["sequence"].as_u64())
                .ok_or(LOCKED)?;
            self.for_reading(&private, &keys, peer, item).map(Arc::new)
        });
        found.await.unwrap_or(Err(NETWORK))
    }
}
