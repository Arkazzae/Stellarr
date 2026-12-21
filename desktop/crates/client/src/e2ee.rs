//! Native v2 account backups and conversation epochs. Private account keys
//! are discarded after opening the conversation. The validated backup payload
//! can stay sealed on this device between sign-ins (see `locker`).
mod files;
mod locker;
mod settings;
mod setup;
use crate::{
    INVALID, NETWORK, ResultWire,
    http::{self, Api},
    social::Message,
};
use aws_lc_rs::agreement::{self, PrivateKey, UnparsedPublicKey, X25519};
use data_encoding::BASE64;
pub(crate) use locker::Locker;
pub use locker::keep_on_device;
use ring::{
    aead, hkdf, pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
use serde::Deserialize;
use serde_json::{Value, json};
pub(crate) use setup::{prepare, setup};
use std::collections::{HashMap, HashSet};
use zeroize::Zeroizing;

const LOCKED: &str = "Zmiana kluczy. Sprawdź zabezpieczenia rozmowy.";
const BACKUP: &str = "Potrzebna kopia klucza E2EE w wersji 2.";
const FAILED: &str = "Nie można otworzyć kopii. Sprawdź kod odzyskiwania.";
const CHANGED: &str = crate::encryption::CODE_CHANGED;
const CODE: &str = crate::encryption::NO_KEPT_KEY;
const NO_HISTORY: &str = "Brak dostępnych kluczy historii.";
type Bytes = Zeroizing<Vec<u8>>;

fn decode(s: &str) -> ResultWire<Bytes> {
    BASE64
        .decode(s.as_bytes())
        .map(Zeroizing::new)
        .map_err(|_| INVALID)
}
fn field<'a>(v: &'a Value, key: &str) -> ResultWire<&'a str> {
    v[key].as_str().ok_or(LOCKED)
}
fn expand(input: &[u8], salt: &[u8], info: &[u8]) -> ResultWire<Bytes> {
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, salt).extract(input);
    let mut result = Zeroizing::new(vec![0; 32]);
    prk.expand(&[info], hkdf::HKDF_SHA256)
        .map_err(|_| INVALID)?
        .fill(&mut result)
        .map_err(|_| INVALID)?;
    Ok(result)
}
fn aes(key: &[u8]) -> ResultWire<aead::LessSafeKey> {
    Ok(aead::LessSafeKey::new(
        aead::UnboundKey::new(&aead::AES_256_GCM, key).map_err(|_| INVALID)?,
    ))
}
fn open(key: &[u8], payload: &Value, aad: &[u8]) -> ResultWire<Bytes> {
    let iv = decode(field(payload, "iv")?)?;
    let nonce = aead::Nonce::try_assume_unique_for_key(&iv).map_err(|_| INVALID)?;
    let mut body = decode(field(payload, "ciphertext")?)?;
    let len = aes(key)?
        .open_in_place(nonce, aead::Aad::from(aad), &mut body)
        .map_err(|_| LOCKED)?
        .len();
    body.truncate(len);
    Ok(body)
}
fn derive(key: &PrivateKey, public: &[u8], salt: &[u8], info: &[u8]) -> ResultWire<Bytes> {
    if public.len() != 32 {
        return Err(INVALID);
    }
    agreement::agree(
        key,
        UnparsedPublicKey::new(&X25519, public),
        LOCKED,
        |shared| {
            if shared.iter().all(|b| *b == 0) {
                return Err(LOCKED);
            }
            expand(shared, salt, info)
        },
    )
}

/// The domain-separated recovery credential is local. The API receives
/// only the independent HKDF authentication output required by its contract.
async fn derive_backup(code: &str, params: &Value) -> ResultWire<(Bytes, Bytes)> {
    let code = Zeroizing::new(code.to_owned());
    let params = params.clone();
    tokio::task::spawn_blocking(move || backup_keys(&code, &params))
        .await
        .map_err(|_| INVALID)?
}

fn backup_keys(code: &str, params: &Value) -> ResultWire<(Bytes, Bytes)> {
    let mut input = Zeroizing::new(String::with_capacity(100));
    if params["version"] == 1 {
        if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
            return Err(FAILED);
        }
        input.push_str(code);
    } else if params["version"] == 2 {
        input.push_str("stellarr/e2ee/recovery-code/v2/");
        let prefix = input.len();
        for c in code.chars().filter(|c| !c.is_whitespace() && *c != '-') {
            if !c.is_ascii_hexdigit() || input.len() >= prefix + 64 {
                return Err(FAILED);
            }
            input.push(c.to_ascii_uppercase())
        }
        if input.len() != prefix + 64 {
            return Err(FAILED);
        }
    } else {
        return Err(BACKUP);
    }
    let iterations = params["iterations"]
        .as_u64()
        .filter(|n| (600_000..=10_000_000).contains(n))
        .ok_or(INVALID)?;
    let salt = decode(field(params, "salt")?)?;
    if salt.len() != 16 {
        return Err(BACKUP);
    }
    let mut master = Zeroizing::new([0u8; 32]);
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        (iterations as u32).try_into().map_err(|_| INVALID)?,
        &salt,
        input.as_bytes(),
        master.as_mut(),
    );
    Ok((
        expand(&*master, b"", b"stellarr/e2ee/pin/auth/v1")?,
        expand(&*master, b"", b"stellarr/e2ee/pin/enc/v1")?,
    ))
}

// RFC 8410 PKCS#8 emitted by WebCrypto for X25519 (OID 1.3.101.110).
const DER: &[u8] = &[
    0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x6e, 0x04, 0x22, 0x04, 0x20,
];

fn seal(key: &[u8], plain: &[u8], aad: &[u8]) -> ResultWire<Value> {
    let mut iv = [0; 12];
    SystemRandom::new().fill(&mut iv).map_err(|_| INVALID)?;
    let mut body = Zeroizing::new(Vec::with_capacity(plain.len() + 16));
    body.extend_from_slice(plain);
    aes(key)?
        .seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key(iv),
            aead::Aad::from(aad),
            &mut *body,
        )
        .map_err(|_| INVALID)?;
    Ok(json!({"iv":BASE64.encode(&iv),"ciphertext":BASE64.encode(&body)}))
}
struct Account {
    active: PrivateKey,
    archived: Option<(PrivateKey, Value)>,
    // The exact validated backup is preserved during recovery-code rotation.
    payload: Bytes,
}
fn checked_private(encoded: &str, public: &str) -> ResultWire<PrivateKey> {
    let der = decode(encoded)?;
    let private = PrivateKey::from_private_key(&X25519, der.strip_prefix(DER).ok_or(BACKUP)?)
        .map_err(|_| BACKUP)?;
    if BASE64.encode(private.compute_public_key().map_err(|_| BACKUP)?.as_ref()) != public {
        return Err(LOCKED);
    }
    Ok(private)
}

fn account_key(enc: &[u8], answer: &Value, own: &Value) -> ResultWire<Account> {
    if field(answer, "accountKeyId")? != field(own, "keyId")? {
        return Err(LOCKED);
    }
    account_payload(open(enc, answer, b"")?, own)
}

// Binds a decrypted v2 backup to the server's current account key.
fn account_payload(payload: Bytes, own: &Value) -> ResultWire<Account> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Archive<'a> {
        key_id: &'a str,
        public_key: &'a str,
        private_key: &'a str,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Backup<'a> {
        version: u8,
        private_key: &'a str,
        #[serde(borrow)]
        archived: Option<Archive<'a>>,
    }
    if own["algorithm"] != "x25519" {
        return Err(LOCKED);
    }
    let backup: Backup = serde_json::from_slice(&payload).map_err(|_| BACKUP)?;
    if backup.version != 2 {
        return Err(BACKUP);
    }
    let active = checked_private(backup.private_key, field(own, "publicKey")?)?;
    let archived = if let Some(old) = backup.archived {
        if !http::valid_id(old.key_id)
            || old.key_id == own["keyId"]
            || old.public_key == own["publicKey"]
        {
            return Err(BACKUP);
        }
        Some((
            checked_private(old.private_key, old.public_key)?,
            json!({"keyId":old.key_id,"publicKey":old.public_key,"algorithm":"x25519"}),
        ))
    } else {
        None
    };
    Ok(Account {
        active,
        archived,
        payload,
    })
}

#[derive(Deserialize)]
struct Body {
    v: u8,
    text: String,
    attachments: Vec<files::File>,
}
pub(crate) struct Epoch {
    conversation: String,
    me: String,
    peer: String,
    id: String,
    key: Bytes,
    // Snapshot of the public directory and sealed envelopes at unlock.
    directory: Value,
}
pub(crate) fn echoes_epoch(name: &str, data: &Value, id: &str) -> bool {
    name == "DirectEncryptionEpochCreated" && data["epoch"]["id"] == id
}

impl Epoch {
    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    pub(crate) async fn call(
        &self,
        api: &Api,
        id: &str,
        peer: &str,
    ) -> ResultWire<crate::voice::sframe::Session> {
        if self.conversation != id
            || self.peer != peer
            || directory(api, id).await? != self.directory
        {
            return Err(LOCKED);
        }
        let sequence = self.directory["currentEpoch"]["sequence"]
            .as_u64()
            .ok_or(LOCKED)?;
        crate::voice::sframe::Session::new(&self.key, &self.id, sequence, id, &self.me, peer)
    }
    fn unwrap_material(
        private: &PrivateKey,
        epoch: &Value,
        id: &str,
        own_id: &str,
    ) -> ResultWire<Bytes> {
        let epoch_id = field(epoch, "id")?;
        let envelope = epoch["envelopes"]
            .as_array()
            .ok_or(LOCKED)?
            .iter()
            .find(|e| e["recipientKeyId"] == own_id)
            .ok_or(LOCKED)?;
        let ephemeral = decode(field(envelope, "ephemeralPublicKey")?)?;
        let wrap = derive(
            private,
            &ephemeral,
            epoch_id.as_bytes(),
            format!("stellarr/e2ee/wrap/v1|{id}|{own_id}").as_bytes(),
        )?;
        open(
            &wrap,
            envelope,
            format!("{id}|{epoch_id}|{own_id}").as_bytes(),
        )
    }
    fn load(private: &PrivateKey, keys: Value, me: &str, peer: &str, id: &str) -> ResultWire<Self> {
        if keys["encryption"]["state"] != "on" {
            return Err(LOCKED);
        }
        Self::open_epoch(private, keys, me, peer, id)
    }
    fn open_epoch(
        private: &PrivateKey,
        keys: Value,
        me: &str,
        peer: &str,
        id: &str,
    ) -> ResultWire<Self> {
        let epoch = &keys["currentEpoch"];
        let own = &keys["self"]["accountKey"];
        let other = &keys["peer"]["accountKey"];
        let epoch_id = field(epoch, "id")?;
        let own_id = field(own, "keyId")?;
        let other_id = field(other, "keyId")?;
        let current = keys["recipients"].as_array().ok_or(LOCKED)?;
        let recipients = epoch["recipients"].as_array().ok_or(LOCKED)?;
        let accounts: Vec<_> = recipients
            .iter()
            .filter(|r| r["kind"] == "account")
            .collect();
        if keys["conversationId"] != id
            || keys["self"]["userId"] != me
            || keys["peer"]["userId"] != peer
            || me == peer
            || keys["encryption"]["currentEpochId"] != epoch_id
            || epoch["version"] != 2
            || own_id == other_id
            || own["algorithm"] != "x25519"
            || other["algorithm"] != "x25519"
            || current.len() != recipients.len()
            || !current.iter().all(|r| recipients.contains(r))
            || accounts.len() != 2
            || !accounts
                .iter()
                .any(|r| r["userId"] == me && r["keyId"] == own_id)
            || !accounts
                .iter()
                .any(|r| r["userId"] == peer && r["keyId"] == other_id)
        {
            return Err(LOCKED);
        }
        let material = Self::unwrap_material(private, epoch, id, own_id)?;
        if material.len() != 64
            || BASE64.encode(&material[32..]) != field(other, "publicKey")?
            || other["publicKey"] == own["publicKey"]
        {
            return Err(LOCKED);
        }
        let mut parties = [
            [me, field(own, "publicKey")?],
            [peer, field(other, "publicKey")?],
        ];
        parties.sort();
        let info = json!(["stellarr/e2ee/account-epoch/v2", id, epoch_id, parties]).to_string();
        let key = derive(private, &material[32..], &material[..32], info.as_bytes())?;
        Ok(Self {
            conversation: id.into(),
            me: me.into(),
            peer: peer.into(),
            id: epoch_id.into(),
            key,
            directory: keys,
        })
    }
    fn decrypt(&self, author: &str, payload: &Value) -> ResultWire<Body> {
        if (author != self.peer && author != self.me) || payload["epochId"] != self.id {
            return Err(LOCKED);
        }
        let aad = format!("{}|{}|{author}", self.conversation, self.id);
        let plain = open(&self.key, payload, aad.as_bytes())?;
        let body: Body = serde_json::from_slice(&plain).map_err(|_| INVALID)?;
        if body.v != 1 || body.attachments.len() > 64 {
            return Err(LOCKED);
        }
        Ok(body)
    }
    fn encrypt(&self, text: &str, attachments: &[files::File]) -> ResultWire<Value> {
        let aad = format!("{}|{}|{}", self.conversation, self.id, self.me);
        #[derive(serde::Serialize)]
        struct Payload<'a> {
            v: u8,
            text: &'a str,
            attachments: &'a [files::File],
        }
        let plain = Zeroizing::new(
            serde_json::to_vec(&Payload {
                v: 1,
                text,
                attachments,
            })
            .map_err(|_| INVALID)?,
        );
        let mut result = seal(&self.key, &plain, aad.as_bytes())?;
        result["epochId"] = json!(self.id);
        Ok(result)
    }
}
async fn directory(api: &Api, id: &str) -> ResultWire<Value> {
    if !http::valid_id(id) {
        return Err(INVALID);
    }
    http::read(api.session(api.client.get(format!(
        "{}/api/social/conversations/{id}/encryption/keys",
        api.origin
    ))))
    .await
}

async fn restore(api: &Api, code: &str, own: &Value) -> ResultWire<Account> {
    let (enc, answer) = unlock_backup(api, code, 2).await?;
    account_key(&enc, &answer, own)
}
async fn unlock_backup(api: &Api, code: &str, version: u8) -> ResultWire<(Bytes, Value)> {
    let base = format!("{}/api/me/encryption", api.origin);
    let params: Value = http::read(api.session(api.client.get(format!("{base}/backup")))).await?;
    if params["version"] != version {
        return Err(BACKUP);
    }
    // Never risk deleting the backup on the final attempt.
    if params["remainingAttempts"].as_u64().unwrap_or(0) <= 1 {
        return Err("Ostatnia próba. Sprawdź kopię w aplikacji webowej.");
    }
    let (proof, enc) = derive_backup(code, &params).await?;
    let response = api
        .session(api.client.post(format!("{base}/backup/unlock")))
        .json(&json!({"version":version,"authKey":BASE64.encode(&proof)}))
        .send()
        .await
        .map_err(|_| NETWORK)?;
    if !response.status().is_success() {
        // The refusal names a wrong code and a deleted backup, as the web
        // reads it; anything else stays a plain failure.
        let refusal: Value = http::decode(response).await.unwrap_or(Value::Null);
        return Err(match refusal["code"].as_str() {
            Some("pin-incorrect") => crate::encryption::WRONG_CODE,
            Some("backup-deleted") => crate::encryption::BACKUP_DELETED,
            _ => FAILED,
        });
    }
    let answer: Value = http::decode(response).await?;
    Ok((enc, answer))
}
#[derive(PartialEq)]
pub(crate) enum Purpose {
    Read,
    Active,
    Rotate,
}
#[derive(Default)]
pub(crate) struct Vault {
    pub(crate) retry: Option<crate::social::Retry>,
    account: Option<Value>,
    pub(crate) opened: Option<String>,
    replacement: Option<setup::Pending>,
    device: Option<PrivateKey>,
    active: Option<std::sync::Arc<Epoch>>,
    // The voice task subscribes without prolonging a lock or putting the
    // account private key, epoch bytes or envelopes in UI state.
    pub(crate) calls: tokio::sync::watch::Sender<Option<std::sync::Weak<Epoch>>>,
    older: HashMap<String, Epoch>,
    pins: HashMap<String, String>,
    locker: Locker,
    reading: Option<String>,
    protected: HashSet<String>,
    confirmed_plain: HashSet<String>,
}
impl Vault {
    pub(crate) fn new(locker: Locker) -> Self {
        Self {
            locker,
            ..Default::default()
        }
    }

    /// Sign-out or an ended session: this device's keys go, confirmations stay.
    pub(crate) async fn forget(&mut self) {
        self.lock();
        self.device = None;
        self.account = None;
        self.locker.forget().await;
    }

    // An empty code asks for the key kept on this device. A code always goes
    // through the backup, whose result is then kept.
    async fn account_key(&mut self, api: &Api, code: &str, own: &Value) -> ResultWire<Account> {
        if code.is_empty() {
            return self.locker.account(own).await?.ok_or(CODE);
        }
        let account = restore(api, code, own).await?;
        self.locker.keep(own, &account.payload).await;
        Ok(account)
    }

    async fn account(api: &Api) -> ResultWire<Value> {
        let account: Value =
            http::read(api.session(api.client.get(format!("{}/api/me/encryption", api.origin))))
                .await?;
        Self::stamp(account)
    }

    fn stamp(mut account: Value) -> ResultWire<Value> {
        if !account.is_object() || account.get("accountKey").is_none() {
            return Err(INVALID);
        }
        // Last-seen timestamps and failed proof counters do not identify
        // a key or a backup. A backup replacement changes updatedAt.
        if let Some(device) = account["device"].as_object_mut() {
            device.remove("lastSeenAt");
        }
        if let Some(backup) = account["backup"].as_object_mut() {
            backup.remove("failedAttempts");
            backup.remove("remainingAttempts");
        }
        Ok(account)
    }

    pub(crate) async fn sync_account(&mut self, api: &Api) -> ResultWire<bool> {
        let account = Self::account(api).await?;
        let same = self.account.as_ref() == Some(&account);
        self.account = Some(account);
        Ok(!same)
    }

    pub(crate) fn tracked(&self) -> bool {
        self.account.is_some()
    }

    pub(crate) fn invalidate(&mut self) -> crate::social::View {
        use crate::social::View;
        let active = self.active.as_ref().map(|epoch| {
            let state = serde_json::from_value(epoch.directory["encryption"].clone()).ok();
            (epoch.conversation.clone(), state)
        });
        let changed = active.or_else(|| self.reading.clone().map(|id| (id, None)));
        self.device = None;
        self.lock();
        // Keep pins and the plaintext interlock across outages. A new
        // identity must still pass explicit safety-code review.
        if let Some((id, state)) = changed {
            self.protect(&id);
            View::Changed(id, state)
        } else {
            View::AccountChanged
        }
    }

    pub fn lock(&mut self) {
        self.retry = None;
        self.calls.send_replace(None);
        self.active = None;
        self.older.clear();
        self.reading = None;
        self.replacement = None;
    }
    pub fn changed(&mut self, name: &str, data: &Value) -> Option<crate::social::View> {
        use crate::social::{Encryption, View};
        let id = data["conversationId"].as_str()?;
        if self.reading.as_deref() == Some(id) {
            self.lock();
            self.protect(id);
            return Some(View::Changed(id.to_owned(), None));
        }
        let active = self.active.as_ref().filter(|e| e.conversation == id);
        let encryption = if name == "DirectEncryptionChanged" {
            data["encryption"].clone()
        } else {
            // Account key notifications can also arrive in plaintext chats.
            // A completed local rotation is announced back to both parties.
            let epoch = active?;
            if echoes_epoch(name, data, epoch.id()) {
                return None;
            }
            let mut state = epoch.directory["encryption"].clone();
            state["currentEpochId"] = data["epoch"]["id"].clone();
            state
        };
        // An explicit switch to plaintext is echoed to the requesting
        // client. Any subsequent non-off state revokes that consent.
        if self.confirmed_plain.contains(id)
            && encryption["state"] == "off"
            && encryption["enabledAt"].is_null()
            && encryption["currentEpochId"].is_null()
        {
            return None;
        }
        if active.is_some() {
            self.lock();
        }
        self.protect(id);
        let state = serde_json::from_value::<Encryption>(encryption)
            .ok()
            .filter(|e| e.state != "off");
        Some(View::Changed(id.to_owned(), state))
    }
    pub fn plain(&self, id: &str) -> bool {
        self.reading.as_deref() != Some(id) && !self.protected.contains(id)
    }
    pub fn allow_plain(&mut self, id: &str) {
        self.lock();
        self.protected.remove(id);
        self.confirmed_plain.insert(id.into());
    }
    pub fn protect(&mut self, id: &str) {
        if self.retry.as_ref().is_some_and(|r| r.plain_for(id)) {
            self.retry = None;
        }
        self.confirmed_plain.remove(id);
        self.protected.insert(id.into());
    }
    /// Whether the backup is a legacy PIN backup and how many unlock
    /// attempts are left, read before the code is typed.
    pub async fn backup_state(api: &Api) -> ResultWire<crate::encryption::Backup> {
        // Read as sent: `account` drops the attempt counters it compares without.
        let url = format!("{}/api/me/encryption", api.origin);
        let account: Value = http::read(api.session(api.client.get(url))).await?;
        Ok(crate::encryption::Backup {
            legacy: account["recoveryVersion"] == 1,
            remaining: account["backup"]["remainingAttempts"]
                .as_u64()
                .map(|n| n.min(u64::from(u32::MAX)) as u32),
        })
    }
    /// What this device keeps about this person's safety code.
    pub fn verification(&self, peer: &str) -> crate::encryption::Verification {
        use crate::encryption::Verification;
        match self.locker.trust.verification(peer) {
            None => Verification::Unverified,
            Some(v) => match &v.code {
                Some(code) => Verification::Confirmed {
                    code: code.clone(),
                    at: v.at.clone(),
                },
                None => Verification::Differs,
            },
        }
    }
    /// The person says the codes differ. As on the web, sends and new
    /// encrypted calls with them are refused, here and after a restart,
    /// until the code is compared and confirmed again. Messages stay
    /// readable under codes confirmed before; a call under way goes on.
    pub fn differ(&mut self, peer: &str) {
        self.locker.trust.differ(peer);
        if self.active.as_ref().is_some_and(|e| e.peer == peer) {
            // Unannounced, so the call and transfers under way keep going.
            self.calls.send_if_modified(|keys| {
                *keys = None;
                false
            });
        }
    }
    pub fn safety(&self, id: &str) -> ResultWire<String> {
        let epoch = self
            .active
            .as_ref()
            .filter(|e| e.conversation == id)
            .ok_or(LOCKED)?;
        setup::safety(&epoch.directory)
    }
    fn remember(&mut self, peer: &str, pin: String, keys: &Value) {
        self.pins.insert(peer.into(), pin);
        self.locker.trust.know(peer, &keys["peer"]["accountKey"]);
    }
    pub async fn review(
        &mut self,
        api: &Api,
        me: &str,
        id: &str,
        peer: &str,
        confirmed: Option<&str>,
    ) -> ResultWire<String> {
        let keys = directory(api, id).await?;
        if keys["conversationId"] != id
            || keys["self"]["userId"] != me
            || keys["peer"]["userId"] != peer
            || me == peer
            || !self.locker.trust.bind(id, peer)
        {
            return Err(LOCKED);
        }
        let pin = setup::safety(&keys)?;
        if let Some(expected) = confirmed {
            // An open conversation may confirm only the code it was opened with.
            if pin != expected
                || self.active.as_ref().is_some_and(|e| {
                    e.conversation != id || setup::safety(&e.directory).ok().as_ref() != Some(&pin)
                })
            {
                return Err(LOCKED);
            }
            self.remember(peer, pin.clone(), &keys);
            self.locker.trust.verify(peer, &pin);
            // Calls with the open conversation may start again.
            if let Some(active) = self.active.as_ref().filter(|e| e.peer == peer) {
                let active = std::sync::Arc::downgrade(active);
                self.calls.send_if_modified(|keys| {
                    *keys = Some(active);
                    false
                });
            }
        }
        Ok(pin)
    }
    pub async fn unlock(
        &mut self,
        api: &Api,
        me: &str,
        id: &str,
        peer: &str,
        code: &str,
        purpose: Purpose,
    ) -> ResultWire<bool> {
        self.lock();
        if purpose != Purpose::Read {
            self.protect(id);
        }
        let keys = directory(api, id).await?;
        if keys["conversationId"] != id
            || keys["self"]["userId"] != me
            || keys["peer"]["userId"] != peer
            || (purpose != Purpose::Read && keys["encryption"]["state"] != "on")
            || (purpose == Purpose::Read
                && !matches!(
                    keys["encryption"]["state"].as_str(),
                    Some("off" | "requested")
                ))
            || me == peer
            || !self.locker.trust.bind(id, peer)
        {
            return Err(LOCKED);
        }
        let pin = setup::safety(&keys)?;
        // A code that changed during this session is compared again first.
        if self.pins.get(peer).is_some_and(|known| known != &pin) {
            return Err(CHANGED);
        }
        // As the web: sending, a new epoch and calls need the confirmed
        // code. Reading checks each epoch against the codes confirmed here.
        let confirmed = !self.locker.trust.changed(peer, &pin);
        if purpose == Purpose::Rotate && !confirmed {
            return Err(CHANGED);
        }
        let account = Self::account(api).await?;
        if account["accountKey"] != keys["self"]["accountKey"]
            || account["device"]["id"] != keys["currentDeviceKeyId"]
        {
            return Err(LOCKED);
        }
        self.account = Some(account);
        let private = self
            .account_key(api, code, &keys["self"]["accountKey"])
            .await?;
        let previous = self.locker.trust.known(peer).to_vec();
        let codes = self.locker.trust.readable(peer);
        if purpose == Purpose::Read || !confirmed {
            let reading = purpose == Purpose::Read;
            let mut history =
                setup::history(api, &private, &keys, &previous, codes.as_deref()).await?;
            // An encrypted conversation opens read only, with its current
            // epoch when that code may still be read.
            if !reading
                && self.locker.trust.may_read(peer, &pin)
                && let Ok(mut current) = Epoch::load(&private.active, keys.clone(), me, peer, id)
            {
                current.directory = Value::Null;
                history.insert(current.id.clone(), current);
            }
            if history.is_empty() {
                return Err(if reading { NO_HISTORY } else { CHANGED });
            }
            if directory(api, id).await? != keys {
                return Err(if reading { NO_HISTORY } else { LOCKED });
            }
            self.older = history;
            self.reading = Some(id.into());
            self.remember(peer, pin, &keys);
            return Ok(false);
        }
        // As the web's decideEpoch: the current epoch when it is the
        // conversation's, made for exactly today's keys and opens here;
        // otherwise a new one for them. The code was confirmed above.
        let current = (purpose != Purpose::Rotate
            && !keys["encryption"]["currentEpochId"].is_null())
        .then(|| Epoch::load(&private.active, keys.clone(), me, peer, id).ok())
        .flatten();
        let active = match current {
            Some(epoch) => epoch,
            None => Epoch::load(
                &private.active,
                setup::rotate(api, &keys).await?,
                me,
                peer,
                id,
            )?,
        };
        self.older = setup::history(
            api,
            &private,
            &active.directory,
            &previous,
            codes.as_deref(),
        )
        .await?;
        if directory(api, id).await? != active.directory {
            return Err(LOCKED);
        }
        self.remember(peer, pin, &active.directory);
        let active = std::sync::Arc::new(active);
        self.calls
            .send_replace(Some(std::sync::Arc::downgrade(&active)));
        self.active = Some(active);
        Ok(true)
    }
    // The open conversation reads while its code may still be read here,
    // which saying the codes differ can end, as on the web.
    fn current_readable(&self, epoch: &Epoch) -> bool {
        match self.pins.get(&epoch.peer) {
            Some(pin) => self.locker.trust.may_read(&epoch.peer, pin),
            None => self.locker.trust.verification(&epoch.peer).is_none(),
        }
    }
    fn reader(&self, conversation: &str, data: &Value) -> ResultWire<&Epoch> {
        let id = field(data, "epochId")?;
        self.older
            .get(id)
            .or(self.active.as_deref().filter(|e| self.current_readable(e)))
            .filter(|e| e.conversation == conversation && e.id == id)
            .ok_or(LOCKED)
    }
    pub fn present(&self, message: &mut Message) {
        if let Some(data) = &message.encrypted
            && let Ok(epoch) = self.reader(&message.channel_id, data)
            && let Ok(body) = epoch.decrypt(&message.author.id, data)
        {
            message.content = body.text;
            message.attachments = body.attachments.iter().map(files::File::metadata).collect();
            message.decrypted = true;
        }
    }
    pub fn sender(&self) -> ResultWire<std::sync::Arc<Epoch>> {
        let epoch = self.active.clone().ok_or(LOCKED)?;
        // As the web's send path: a kept verification must still match the
        // code the conversation was opened with. Codes said to differ never do.
        let changed = match self.pins.get(&epoch.peer) {
            Some(pin) => self.locker.trust.changed(&epoch.peer, pin),
            None => self.locker.trust.verification(&epoch.peer).is_some(),
        };
        if changed {
            return Err(CHANGED);
        }
        Ok(epoch)
    }
    // A transfer must not outlive a lock or use a replacement key, even
    // when the user unlocks the same conversation again.
    pub fn guarded<T, F>(&self, job: F) -> impl Future<Output = ResultWire<T>> + Send + use<T, F>
    where
        F: Future<Output = ResultWire<T>> + Send + 'static,
    {
        let mut keys = self.calls.subscribe();
        async move {
            tokio::select! {
                biased;
                _=keys.changed()=>Err(LOCKED),
                result=job=>result,
            }
        }
    }
}
impl Epoch {
    pub(crate) async fn validate(&self, api: &Api, id: &str, peer: &str) -> ResultWire<()> {
        if self.conversation != id
            || self.peer != peer
            || directory(api, id).await? != self.directory
        {
            return Err(LOCKED);
        }
        Ok(())
    }
    pub async fn seal(
        &self,
        api: &Api,
        id: &str,
        peer: &str,
        text: &str,
        paths: Vec<std::path::PathBuf>,
    ) -> ResultWire<(Value, Vec<String>)> {
        if paths.len() > crate::social::MAX_ATTACHMENTS {
            return Err(INVALID);
        }
        self.validate(api, id, peer).await?;
        let mut files = vec![];
        for path in paths {
            files.push(files::upload(api, path).await?);
            if directory(api, id).await? != self.directory {
                return Err(LOCKED);
            }
        }
        Ok((
            self.encrypt(text, &files)?,
            files.iter().map(|f| f.id().to_owned()).collect(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Generated by desktop/tools/e2ee-fixture.mjs from the repository's web
    // implementation, including the backup proof, envelope and peer message.
    fn fixture() -> Value {
        serde_json::from_str(include_str!("../tests/support/web-epoch.json")).unwrap()
    }
    #[tokio::test]
    async fn vault_lock_preempts_even_a_ready_transfer() {
        let mut vault = Vault::default();
        let job = vault.guarded(async { Ok(()) });
        vault.lock();
        assert_eq!(job.await, Err(LOCKED));
    }
    #[tokio::test]
    async fn account_lock_revokes_call_watch_history_and_queued_transfers() {
        let epoch = || Epoch {
            conversation: "dm".into(),
            me: "me".into(),
            peer: "peer".into(),
            id: "now".into(),
            key: Zeroizing::new(vec![0; 32]),
            directory: json!({"encryption":{"state":"on","currentEpochId":"now"}}),
        };
        for history in [true, false] {
            let mut vault = Vault::default();
            if history {
                vault.reading = Some("dm".into());
            } else {
                let current = std::sync::Arc::new(epoch());
                vault
                    .calls
                    .send_replace(Some(std::sync::Arc::downgrade(&current)));
                vault.active = Some(current);
            }
            vault.older.insert("previous".into(), epoch());
            let mut calls = vault.calls.subscribe();
            let ready = vault.guarded(async { Ok(()) });
            let running = vault.guarded(std::future::pending::<ResultWire<()>>());
            let crate::social::View::Changed(id, state) = vault.invalidate() else {
                panic!()
            };
            assert_eq!(id, "dm");
            assert_eq!(state.is_none(), history);
            assert!(calls.has_changed().unwrap() && calls.borrow_and_update().is_none());
            assert_eq!(ready.await, Err(LOCKED));
            assert_eq!(running.await, Err(LOCKED));
            assert!(vault.reading.is_none() && vault.older.is_empty());
            assert!(vault.sender().is_err() && !vault.plain("dm"));
        }
    }

    #[test]
    fn only_a_remote_key_change_locks_the_active_epoch() {
        for name in [
            "DirectEncryptionEpochCreated",
            "DirectEncryptionKeysChanged",
            "DirectEncryptionChanged",
        ] {
            let epoch = || Epoch {
                conversation: "dm".into(),
                me: "me".into(),
                peer: "peer".into(),
                id: "now".into(),
                key: Zeroizing::new(vec![0; 32]),
                directory: json!({"encryption":{"state":"on","currentEpochId":"now"}}),
            };
            let mut vault = Vault::default();
            let current = std::sync::Arc::new(epoch());
            vault
                .calls
                .send_replace(Some(std::sync::Arc::downgrade(&current)));
            vault.active = Some(current);
            vault.older.insert("previous".into(), epoch());
            vault.pins.insert("peer".into(), "pin".into());
            let calls = vault.calls.subscribe();
            assert!(
                vault
                    .changed(
                        "DirectEncryptionKeysChanged",
                        &json!({"conversationId":"other"})
                    )
                    .is_none()
            );
            assert!(vault.plain("other"));
            assert!(
                vault
                    .changed(
                        "DirectEncryptionEpochCreated",
                        &json!({"conversationId":"dm","epoch":{"id":"now"}})
                    )
                    .is_none()
            );
            assert!(!calls.has_changed().unwrap());
            let mut event = json!({"conversationId":"dm"});
            if name == "DirectEncryptionEpochCreated" {
                event["epoch"] = json!({"id":"next"});
            }
            let Some(crate::social::View::Changed(id, state)) = vault.changed(name, &event) else {
                panic!()
            };
            assert_eq!(id, "dm");
            if name != "DirectEncryptionChanged" {
                assert_eq!(
                    state.unwrap().current_epoch_id.as_deref(),
                    (name == "DirectEncryptionEpochCreated").then_some("next")
                );
            }
            assert!(calls.has_changed().unwrap() && calls.borrow().is_none());
            assert!(vault.active.is_none() && vault.older.is_empty());
            assert!(vault.safety("dm").is_err() && !vault.plain("dm"));
            assert_eq!(vault.pins["peer"], "pin");
        }
    }
    #[test]
    fn web_recovery_epoch_and_message_interoperate() {
        let f = fixture();
        let keys = &f["keys"];
        let (proof, enc) = backup_keys(f["code"].as_str().unwrap(), &f["params"]).unwrap();
        assert_eq!(BASE64.encode(&proof), f["proof"]);
        let private = account_key(&enc, &f["answer"], &keys["self"]["accountKey"]).unwrap();
        let me = field(&keys["self"], "userId").unwrap();
        let peer = field(&keys["peer"], "userId").unwrap();
        let id = field(keys, "conversationId").unwrap();
        let load = |directory| Epoch::load(&private.active, directory, me, peer, id);
        let epoch = load(keys.clone()).unwrap();
        assert_eq!(
            epoch.decrypt(peer, &f["message"]).unwrap().text,
            "Zażółć 🌌"
        );
        assert!(epoch.decrypt(me, &f["message"]).is_err());
        let mut tampered = f["message"].clone();
        tampered["epochId"] = json!(crate::new_message_id());
        assert!(epoch.decrypt(peer, &tampered).is_err());
        let mut ciphertext = decode(field(&f["message"], "ciphertext").unwrap()).unwrap();
        *ciphertext.last_mut().unwrap() ^= 1;
        tampered = f["message"].clone();
        tampered["ciphertext"] = json!(BASE64.encode(&ciphertext));
        assert!(epoch.decrypt(peer, &tampered).is_err());
        let mut changed = keys.clone();
        changed["peer"]["accountKey"]["publicKey"] = json!(BASE64.encode(&[9; 32]));
        assert!(load(changed).is_err());
        let mut changed = keys.clone();
        changed["recipients"][0]["keyId"] = json!(crate::new_message_id());
        assert!(load(changed).is_err());
        let outbound = epoch.encrypt("próba", &[]).unwrap();
        assert_eq!(epoch.decrypt(me, &outbound).unwrap().text, "próba");
        assert!(epoch.decrypt(peer, &outbound).is_err());
    }
}

#[cfg(test)]
mod retry_tests;
