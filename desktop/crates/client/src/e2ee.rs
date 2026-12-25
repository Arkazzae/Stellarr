//! Native v2 account backups and conversation epochs. The private account
//! key is not held between uses: the validated backup payload stays sealed
//! on this device (see `locker`), and opening a conversation, a send that
//! needs a new epoch and a new epoch from someone else open it briefly.
mod calls;
mod files;
pub(crate) mod locker;
mod newest;
mod settings;
mod setup;
pub(crate) mod shelf;
use crate::encryption::{
    BACKUP_DELETED, BACKUP_MISSING, BACKUP_UNUSABLE, NOT_A_CODE, TOO_MANY, UNREADABLE, WRONG_CODE,
};
use crate::{
    INVALID, NETWORK, ResultWire,
    chat_ops::uploads::Waiting,
    http::{self, Api},
    social::Message,
};
use aws_lc_rs::agreement::{self, PrivateKey, UnparsedPublicKey, X25519};
use data_encoding::BASE64;
pub(crate) use locker::Locker;
pub use locker::keep_on_device;
use ring::{
    aead, digest, hkdf, pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
use serde::Deserialize;
use serde_json::{Value, json};
pub(crate) use setup::{prepare, setup};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use zeroize::Zeroizing;

const LOCKED: &str = "Zmiana kluczy. Sprawdź zabezpieczenia rozmowy.";
const BACKUP: &str = "Potrzebna kopia klucza E2EE w wersji 2.";
const CHANGED: &str = crate::encryption::CODE_CHANGED;
const CODE: &str = crate::encryption::NO_KEPT_KEY;
const GAVE_UP: &str = crate::encryption::GAVE_UP;
const SEND_FAILED: &str = crate::encryption::SEND_FAILED;
const NO_HISTORY: &str = "Brak dostępnych kluczy historii.";
// Someone else's key or epoch arrived between two reads of the keys. The
// next round reads them again; the rounds end in GAVE_UP, so it is never
// shown.
const MOVED: &str = "moved";
// A new epoch refused because encryption is off. A message shows
// SEND_FAILED for it and a call LOCKED, so it is never shown either.
const OFF: &str = "off";
// The web's rounds and refusal codes (client.ts MAX_ATTEMPTS): a new epoch
// refused with ROTATE_CODES and a message refused with SEND_CODES start
// another round with the keys read again. A message whose answer was lost is
// posted again up to NETWORK_RETRIES times without counting a round.
const MAX_ATTEMPTS: usize = 4;
const NETWORK_RETRIES: usize = 2;
const ROTATE_CODES: [&str; 3] = ["epoch-stale", "epoch-coverage", "epoch-exists"];
const SEND_CODES: [&str; 2] = ["epoch-not-current", "epoch-outdated"];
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
pub(crate) fn aes(key: &[u8]) -> ResultWire<aead::LessSafeKey> {
    Ok(aead::LessSafeKey::new(
        aead::UnboundKey::new(&aead::AES_256_GCM, key).map_err(|_| INVALID)?,
    ))
}
pub(crate) fn open(key: &[u8], payload: &Value, aad: &[u8]) -> ResultWire<Bytes> {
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
            return Err(NOT_A_CODE);
        }
        input.push_str(code);
    } else if params["version"] == 2 {
        input.push_str("stellarr/e2ee/recovery-code/v2/");
        let prefix = input.len();
        for c in code.chars().filter(|c| !c.is_whitespace() && *c != '-') {
            if !c.is_ascii_hexdigit() || input.len() >= prefix + 64 {
                return Err(NOT_A_CODE);
            }
            input.push(c.to_ascii_uppercase())
        }
        if input.len() != prefix + 64 {
            return Err(NOT_A_CODE);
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
    // No salt here, as in the web's pin.ts: the backup's own went into the
    // master key above, and the labels keep the two keys apart. With any
    // other salt no backup made so far would open.
    Ok((
        expand(&*master, &[], b"stellarr/e2ee/pin/auth/v1")?,
        expand(&*master, &[], b"stellarr/e2ee/pin/enc/v1")?,
    ))
}

// RFC 8410 PKCS#8 emitted by WebCrypto for X25519 (OID 1.3.101.110).
const DER: &[u8] = &[
    0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x6e, 0x04, 0x22, 0x04, 0x20,
];

pub(crate) fn seal(key: &[u8], plain: &[u8], aad: &[u8]) -> ResultWire<Value> {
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
    // None listed is none sent, as the web reads it (message.ts parsePayload).
    #[serde(default)]
    attachments: Vec<files::File>,
}
pub(crate) struct Epoch {
    conversation: String,
    me: String,
    peer: String,
    id: String,
    // What call frames name it by; none for an epoch listed without one.
    sequence: Option<u64>,
    // The safety codes of the account keys it was made for: one, or two
    // when it was made for an earlier key of this account.
    codes: Vec<String>,
    key: Bytes,
    // Snapshot of the public directory and sealed envelopes at unlock.
    directory: Value,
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
        let sequence = self.sequence.ok_or(LOCKED)?;
        crate::voice::sframe::Session::new(&self.key, &self.id, sequence, id, &self.me, peer)
    }
    /// Gives this epoch to an encrypted call under way in `id` with `peer`,
    /// as the web's CallCrypto.refresh does (callCrypto.ts 225–244). Its
    /// full sequence comes back, for the senders to move to it.
    pub(crate) fn give_to(
        &self,
        session: &mut crate::voice::sframe::Session,
        id: &str,
        peer: &str,
    ) -> ResultWire<u64> {
        if self.conversation != id || self.peer != peer {
            return Err(LOCKED);
        }
        let sequence = self.sequence.ok_or(LOCKED)?;
        session.give(&self.key, &self.id, sequence)?;
        Ok(sequence)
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
            sequence: epoch["sequence"].as_u64(),
            codes: vec![setup::safety(&keys)?],
            key,
            directory: keys,
        })
    }
    // The same key for reading only, kept once a newer epoch sends.
    fn reading(&self) -> Self {
        Self {
            conversation: self.conversation.clone(),
            me: self.me.clone(),
            peer: self.peer.clone(),
            id: self.id.clone(),
            sequence: self.sequence,
            codes: self.codes.clone(),
            key: self.key.clone(),
            directory: Value::Null,
        }
    }
    /// The associated data of a message: `conversation|epoch|author|message`.
    /// Each is an id in the lowercase hyphenated form, which holds no `|`.
    fn message_data(&self, author: &str, message: &str) -> String {
        format!("{}|{}|{author}|{message}", self.conversation, self.id)
    }
    fn decrypt(&self, author: &str, message: &str, payload: &Value) -> ResultWire<Body> {
        if (author != self.peer && author != self.me) || payload["epochId"] != self.id {
            return Err(LOCKED);
        }
        let aad = self.message_data(author, message);
        let plain = open(&self.key, payload, aad.as_bytes())?;
        let mut body: Body = serde_json::from_slice(&plain).map_err(|_| INVALID)?;
        if body.v != 1 || body.attachments.len() > 64 {
            return Err(LOCKED);
        }
        body.attachments = body
            .attachments
            .into_iter()
            .map(files::File::named)
            .collect();
        Ok(body)
    }
    fn encrypt(
        &self,
        message: &str,
        text: &str,
        attachments: &[&files::File],
    ) -> ResultWire<Value> {
        let aad = self.message_data(&self.me, message);
        #[derive(serde::Serialize)]
        struct Payload<'a> {
            v: u8,
            text: &'a str,
            attachments: &'a [&'a files::File],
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

// A conversation's encryption as views carry it: none once it is off.
fn state_of(encryption: &Value) -> Option<crate::social::Encryption> {
    switch_of(encryption).filter(|e| e.state != "off")
}
fn switch_of(encryption: &Value) -> Option<crate::social::Encryption> {
    serde_json::from_value(encryption.clone()).ok()
}
// The view for a conversation that closes. An encrypted call in it goes on
// when only the switch moved, as the web's does (callCrypto.ts 13–14).
fn closed(
    id: &str,
    state: Option<crate::social::Encryption>,
    switch_alone: bool,
) -> crate::social::View {
    use crate::social::View;
    if switch_alone {
        View::Toggled(id.to_owned(), state)
    } else {
        View::Changed(id.to_owned(), state)
    }
}
// The switch where the server takes plaintext: off, or only asked for.
fn plain_switch(encryption: &Value) -> Option<crate::social::Encryption> {
    switch_of(encryption).filter(crate::social::Encryption::takes_plain)
}

// How a request the server may refuse with a code came back.
enum Answer<T> {
    Taken(T),
    // A 409 naming one of the codes asked about.
    Refused,
    // A 409 saying encryption is off (client.ts decideEpoch and send).
    Off,
    // The request itself failed, the only failure the web's transport calls
    // a network error (transport.ts 92–107): nothing came back at all.
    Unsent,
}
// Any other refusal is worded as for every request; a server error or an
// answer cut short is not a request that failed to go out.
async fn coded<T: serde::de::DeserializeOwned>(
    request: reqwest::RequestBuilder,
    codes: &[&str],
) -> ResultWire<Answer<T>> {
    let Ok(response) = request.send().await else {
        return Ok(Answer::Unsent);
    };
    let status = response.status().as_u16();
    if status == 409 {
        let refusal: Value = http::decode(response).await.unwrap_or(Value::Null);
        return match refusal["code"].as_str() {
            Some(code) if codes.contains(&code) => Ok(Answer::Refused),
            Some("encryption-off") => Ok(Answer::Off),
            _ => http::status(status).map(|_| Answer::Refused),
        };
    }
    http::status(status)?;
    http::decode(response).await.map(Answer::Taken)
}

/// What an encrypted message carries besides its text: the files, uploaded
/// under keys of their own, and the payload last posted with the message id
/// it is bound to. The epoch that carries the file keys is decided when the
/// message is posted. A retry after a lost answer posts the same payload
/// while that epoch is still the one to send with, and encrypts again for a
/// newer one, as the web does.
#[derive(Clone, Default)]
pub(crate) struct Outgoing {
    files: Arc<Vec<Arc<files::File>>>,
    sealed: Option<(String, Value)>,
}
/// The files of an encrypted message: those the server has sealed already,
/// and those that have yet to go.
pub(crate) struct Load(Vec<Result<Arc<files::File>, Waiting>>);
impl Outgoing {
    pub(crate) async fn upload(api: &Api, load: Load) -> ResultWire<Self> {
        if load.0.len() > crate::social::MAX_ATTACHMENTS {
            return Err(INVALID);
        }
        let mut files = Vec::with_capacity(load.0.len());
        for file in load.0 {
            files.push(match file {
                Ok(there) => there,
                Err(file) => {
                    let source = file.source;
                    Arc::new(files::upload(api, source, Arc::default(), Arc::default()).await?)
                }
            });
        }
        Ok(Self {
            files: Arc::new(files),
            sealed: None,
        })
    }
    /// Every upload the message has to list, a file's poster and smaller copy
    /// after it: one that names a file it does not list stays sealed.
    pub(crate) fn ids(&self) -> Vec<String> {
        let all = self.files.iter().flat_map(|f| f.ids());
        all.map(str::to_owned).collect()
    }
    fn seal(&mut self, epoch: &Epoch, key: &str, text: &str) -> ResultWire<Value> {
        if let Some((_, sealed)) = self
            .sealed
            .as_ref()
            .filter(|(sealed_key, s)| sealed_key == key && s["epochId"] == epoch.id)
        {
            return Ok(sealed.clone());
        }
        let files: Vec<_> = self.files.iter().map(|f| &**f).collect();
        let sealed = epoch.encrypt(key, text, &files)?;
        self.sealed = Some((key.into(), sealed.clone()));
        Ok(sealed)
    }
}

/// A file on the server for a message that has not gone out yet: as it is,
/// or sealed under a key that only this device has.
pub(crate) enum Uploaded {
    Plain {
        conversation: String,
        id: String,
        size: u64,
    },
    Sealed {
        conversation: String,
        file: Arc<files::File>,
    },
}
impl Uploaded {
    pub(crate) async fn seal(
        api: &Api,
        conversation: String,
        source: crate::chat_ops::uploads::Source,
        sent: Arc<std::sync::atomic::AtomicU64>,
        total: Arc<std::sync::atomic::AtomicU64>,
    ) -> ResultWire<Self> {
        let file = Arc::new(files::upload(api, source, sent, total).await?);
        Ok(Self::Sealed { conversation, file })
    }
    fn id(&self) -> &str {
        match self {
            Self::Plain { id, .. } => id,
            Self::Sealed { file, .. } => file.id(),
        }
    }
    fn size(&self) -> u64 {
        match self {
            Self::Plain { size, .. } => *size,
            Self::Sealed { file, .. } => file.size(),
        }
    }
    fn plain_in(&self, place: &str) -> bool {
        matches!(self, Self::Plain { conversation, .. } if conversation == place)
    }
    fn sealed_in(&self, place: &str) -> Option<&Arc<files::File>> {
        match self {
            Self::Sealed { conversation, file } if conversation == place => Some(file),
            _ => None,
        }
    }
}

async fn restore(api: &Api, code: &str, own: &Value) -> ResultWire<Account> {
    let (enc, answer) = unlock_backup(api, code, 2).await?;
    account_key(&enc, &answer, own).map_err(|_| BACKUP_UNUSABLE)
}
/// Why the server did not open the backup, as the web's unlock tells it.
async fn locked_out(response: reqwest::Response) -> &'static str {
    match response.status().as_u16() {
        401 => return crate::SESSION,
        429 => return TOO_MANY,
        _ => {}
    }
    let refusal: Value = http::decode(response).await.unwrap_or(Value::Null);
    match refusal["code"].as_str() {
        Some("pin-incorrect") => WRONG_CODE,
        Some("backup-deleted") => BACKUP_DELETED,
        Some("backup-missing") => BACKUP_MISSING,
        _ => UNREADABLE,
    }
}
async fn unlock_backup(api: &Api, code: &str, version: u8) -> ResultWire<(Bytes, Value)> {
    let base = format!("{}/api/me/encryption", api.origin);
    let response = api
        .session(api.client.get(format!("{base}/backup")))
        .send()
        .await
        .map_err(|_| NETWORK)?;
    if !response.status().is_success() {
        return Err(locked_out(response).await);
    }
    let params: Value = http::decode(response).await?;
    // As the web's unlock (client.ts), the last attempt left goes
    // to the server too; the card says how many remain after a wrong code.
    if params["version"] != version {
        return Err(BACKUP_UNUSABLE);
    }
    let (proof, enc) = derive_backup(code, &params).await?;
    let response = api
        .session(api.client.post(format!("{base}/backup/unlock")))
        .json(&json!({"version":version,"authKey":BASE64.encode(&proof)}))
        .send()
        .await
        .map_err(|_| NETWORK)?;
    if !response.status().is_success() {
        return Err(locked_out(response).await);
    }
    let answer: Value = http::decode(response).await?;
    Ok((enc, answer))
}
#[derive(PartialEq)]
pub(crate) enum Purpose {
    Read,
    Active,
}
/// A plain call refused: the conversation is encrypted on the server, or
/// this device has no consent to plaintext with the person.
pub(crate) const PLAIN_REFUSED: &str = "Połączenie wymaga rozmowy bez E2EE.";
/// The conversation a plain call would follow is encrypted, and this device
/// has no key of it before it is opened here.
pub(crate) const NOT_OPEN: &str = "Rozmowa nie jest tu jeszcze otwarta.";
/// What a direct call asks the chat task, with the conversation, the person
/// and where the answer goes: the epoch an encrypted call starts with, the
/// one it goes on with, or whether a plain one may start, as the web's
/// callKeys decides
/// (client.ts); the epoch a plain call follows into encryption with; or
/// the epoch a frame names by its 16 bits (see `calls`).
pub(crate) enum CallKeys {
    Start(String, String, CallEpoch),
    Epoch(String, String, CallEpoch),
    Plain(String, String, tokio::sync::oneshot::Sender<ResultWire<()>>),
    Follow(String, String, CallEpoch),
    Lookup(String, String, u16, CallEpoch),
}
impl CallKeys {
    /// A call asks that nobody is in yet, rather than one that goes on.
    pub(crate) fn starts(&self) -> bool {
        matches!(self, Self::Start(..) | Self::Plain(..))
    }
    /// The call was left before it was answered.
    pub(crate) fn given_up(&self) -> bool {
        match self {
            Self::Plain(_, _, reply) => reply.is_closed(),
            Self::Start(_, _, reply)
            | Self::Epoch(_, _, reply)
            | Self::Follow(_, _, reply)
            | Self::Lookup(.., reply) => reply.is_closed(),
        }
    }
}
/// Where the epoch a call asked for goes.
pub(crate) type CallEpoch = tokio::sync::oneshot::Sender<ResultWire<std::sync::Arc<Epoch>>>;
// The conversation open for sending, with the directory it was last
// checked against: at the unlock, the last send or call, or a confirmed code.
struct Unlocked {
    conversation: String,
    me: String,
    peer: String,
    directory: Value,
}
#[derive(Default)]
pub(crate) struct Vault {
    pub(crate) retry: Option<crate::social::Retry>,
    // What the server has for the messages being written, by the id each
    // file waits under. A message takes from here only what is in its own
    // form: a file that went up before the switch goes up again.
    uploaded: HashMap<String, Uploaded>,
    account: Option<Value>,
    pub(crate) opened: Option<String>,
    replacement: Option<setup::Pending>,
    device: Option<PrivateKey>,
    // This session's device was registered or refreshed once.
    device_refreshed: bool,
    unlocked: Option<Unlocked>,
    // The epoch the last send or call went out with, or the current one at
    // the unlock when it was made for exactly today's keys. Only a guess:
    // each send and call checks it against the keys read again.
    active: Option<std::sync::Arc<Epoch>>,
    // Stops the transfers under way: announced when this device's keys go
    // or a conversation's keys or switch changed, never on navigation.
    pub(crate) stops: tokio::sync::watch::Sender<()>,
    // Ends an encrypted call under way: announced only when this device's
    // keys go. A key change leaves the call on the epoch it has, as the
    // web's (callCrypto.ts 219–232), and the voice task follows new keys
    // itself; so does switching encryption off (callCrypto.ts 13–14).
    pub(crate) ends: tokio::sync::watch::Sender<()>,
    older: HashMap<String, Epoch>,
    newest: newest::Newest,
    // The copy of each encrypted message first read in this session, by
    // message id, as a digest: one id stands for one message.
    delivered: HashMap<String, Vec<u8>>,
    pins: HashMap<String, String>,
    // The conversation the last send or call start locked, and the view
    // that says so, in the state its keys were read in.
    locked_in: Option<(String, crate::social::View)>,
    locker: Locker,
    reading: Option<String>,
    // The keys `reading` was opened under.
    read_under: Value,
    // The connection was lost and the account is yet to be read again:
    // nothing is sealed meanwhile.
    away: tokio::sync::watch::Sender<bool>,
    // The conversations that take no plaintext. A plain file on its way to
    // one of them stops as soon as it is here.
    protected: Interlock,
    // The conversations last known to be encrypted, for which a switch that
    // says otherwise is news. Its other moves, from off to asked for and
    // back, change nothing that protects a conversation.
    on: HashSet<String>,
    /// What opens the files of the messages read here, while they are open.
    pub(crate) shelf: shelf::Shelf,
}
/// The conversations that take no plaintext in this session, shared with
/// the jobs that run beside the chat task: whoever sees one encrypted
/// first, it stops everything plain that is on its way there.
#[derive(Clone, Default)]
pub(crate) struct Interlock(tokio::sync::watch::Sender<HashSet<String>>);
impl Interlock {
    pub(crate) fn protect(&self, id: &str) {
        self.0.send_if_modified(|all| all.insert(id.into()));
    }
    pub(crate) fn protects(&self, id: &str) -> bool {
        self.0.borrow().contains(id)
    }
    fn release(&self, id: &str) {
        self.0.send_if_modified(|all| all.remove(id));
    }
}
impl Vault {
    pub(crate) fn new(locker: Locker) -> Self {
        Self {
            locker,
            ..Default::default()
        }
    }

    /// This device's keys for the next session or server of this sign-in,
    /// while they are only in memory. Those the system keeps are read again.
    pub(crate) fn carried(&mut self) -> Option<Locker> {
        (self.locker.in_memory()).then(|| std::mem::take(&mut self.locker))
    }

    /// Sign-out or an ended session: this device's keys go, confirmations stay.
    pub(crate) async fn forget(&mut self) {
        self.lock();
        self.device = None;
        self.account = None;
        self.delivered.clear();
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
        // This session's own registration is no change: the account is
        // read again as it now stands.
        match self.ensure_device(api).await {
            Ok(true) => self.account = Some(Self::account(api).await?),
            Err(crate::SESSION) => return Err(crate::SESSION),
            _ => {}
        }
        Ok(!same)
    }

    // As the web's ensureDevice (client.ts): an account with keys
    // has this session as one of its devices, under the key kept here or a
    // new one. The same key again only refreshes its label and last-seen
    // time, once a session. A full device list or an account without keys
    // leaves it unregistered. Whether a new device was registered.
    async fn ensure_device(&mut self, api: &Api) -> ResultWire<bool> {
        let Some(account) = &self.account else {
            return Ok(false);
        };
        if !account["accountKey"].is_object() {
            return Ok(false);
        }
        if let Some((key, public)) = self.locker.device()
            && account["device"]["publicKey"] == public.as_str()
        {
            self.device = Some(key);
            if !self.device_refreshed {
                self.device_refreshed = true;
                setup::register_device(api, &public).await?;
            }
            return Ok(false);
        }
        let (key, public, raw) = setup::device_key()?;
        if setup::register_device(api, &public).await?.is_none() {
            return Ok(false);
        }
        self.locker.keep_device(&public, raw.as_ref()).await;
        self.device = Some(key);
        self.device_refreshed = true;
        Ok(true)
    }

    pub(crate) fn tracked(&self) -> bool {
        self.account.is_some()
    }

    pub(crate) fn invalidate(&mut self) -> crate::social::View {
        use crate::social::View;
        let open = self.unlocked.as_ref().map(|open| {
            (
                open.conversation.clone(),
                self.encryption(&open.conversation),
            )
        });
        let changed = open.or_else(|| self.reading.clone().map(|id| (id, None)));
        self.device = None;
        self.lock();
        // Pins and the plaintext interlock stay. A new identity must still
        // pass explicit safety-code review.
        if let Some((id, state)) = changed {
            self.protect(&id);
            View::Changed(id, state)
        } else {
            View::AccountChanged
        }
    }

    /// Sign-out or an account change: every key goes, transfers stop and an
    /// encrypted call ends.
    pub fn lock(&mut self) {
        self.shut();
        self.newest = Default::default();
        self.ends.send_replace(());
    }
    /// The connection is lost. The keys stay and a call goes on with the
    /// one it has, as on the web, while no message is sealed until
    /// `returned` and `back`. Transfers go on: the key of a sealed file
    /// stays here until its message goes. A file that goes up as it is waits
    /// for that (`outage`).
    pub(crate) fn away(&mut self) {
        self.away.send_replace(true);
    }
    pub(crate) fn is_away(&self) -> bool {
        *self.away.borrow()
    }
    /// Follows whether the connection is lost.
    pub(crate) fn outage(&self) -> tokio::sync::watch::Receiver<bool> {
        self.away.subscribe()
    }
    /// Everything that may have changed during an outage was read again.
    pub(crate) fn back(&mut self) {
        self.away.send_replace(false);
        self.newest.again();
    }
    /// After an outage. The hub does not repeat what it said meanwhile, so
    /// the account and this device are read again, as on the web
    /// (adapters/encryption.ts), and so are the keys of the conversation
    /// open here. What changed closes as its own event would have closed it,
    /// with the view that says so. This decides whether an encrypted call
    /// goes on: `ends` is signalled for a changed account or device, and for
    /// nothing else, and the view tells a switch that moved from the rest. A
    /// lost answer changes nothing and is asked for again.
    pub(crate) async fn returned(&mut self, api: &Api) -> ResultWire<Option<crate::social::View>> {
        if self.tracked() {
            match self.sync_account(api).await {
                Ok(false) => {}
                Err(error) if error == crate::SESSION || http::lost(error) => return Err(error),
                _ => return Ok(Some(self.invalidate())),
            }
        }
        let Some((id, me, peer, known)) = self.open_here() else {
            return Ok(None);
        };
        let (state, switch_alone) = match directory(api, &id).await {
            Ok(keys) => {
                let (now, before) = (&keys["encryption"], &known["encryption"]);
                let same = ["state", "enabledAt", "requestedById"]
                    .iter()
                    .all(|k| now[k] == before[k])
                    || plain_switch(now).and(plain_switch(before)).is_some();
                if same && self.follows(&id, &me, &peer, &known, &keys) {
                    return Ok(None);
                }
                let own = &known["self"]["accountKey"];
                let switch_alone = !same && self.same_people([&id, &me, &peer], own, &keys);
                (state_of(&keys["encryption"]), switch_alone)
            }
            Err(error) if error == crate::SESSION || http::lost(error) => return Err(error),
            Err(_) => (None, false),
        };
        self.shut();
        self.protect(&id);
        Ok(Some(closed(&id, state, switch_alone)))
    }
    // The conversation open here, for sending or only for reading, with the
    // person here, the other one and the keys it was opened under.
    fn open_here(&self) -> Option<(String, String, String, Value)> {
        if let Some(open) = &self.unlocked {
            let (me, peer) = (open.me.clone(), open.peer.clone());
            return Some((open.conversation.clone(), me, peer, open.directory.clone()));
        }
        let epoch = self.older.values().next()?;
        let (me, peer) = (epoch.me.clone(), epoch.peer.clone());
        Some((self.reading.clone()?, me, peer, self.read_under.clone()))
    }
    // A conversation's keys or switch changed: what is open goes and the
    // transfers stop, while a call goes on with the epoch it has.
    fn shut(&mut self) {
        self.clear();
        self.uploaded
            .retain(|_, file| matches!(file, Uploaded::Plain { .. }));
        self.stops.send_replace(());
    }
    /// Navigation: history read with the recovery code closes, while a
    /// conversation open for sending stays open, so a transfer or a call in
    /// it can still take new keys. Nothing is signalled: leaving stops no
    /// transfer and no call, as the web keeps every conversation's keys
    /// (client.ts callKeys).
    pub(crate) fn leave(&mut self) {
        if self.reading.is_some() {
            self.clear();
        }
    }
    // What was open goes, unannounced: at an unlock, which opens one
    // conversation in its place, and under `shut`.
    fn clear(&mut self) {
        self.retry = None;
        self.locked_in = None;
        self.unlocked = None;
        self.active = None;
        self.older.clear();
        self.reading = None;
        self.replacement = None;
        self.shelf.clear();
    }
    // Whether `id` is open for sending here.
    fn open_for(&self, id: &str) -> Option<&Unlocked> {
        self.unlocked.as_ref().filter(|o| o.conversation == id)
    }
    /// The encryption state of the conversation open for sending, as last read.
    pub(crate) fn encryption(&self, id: &str) -> Option<crate::social::Encryption> {
        serde_json::from_value(self.open_for(id)?.directory["encryption"].clone()).ok()
    }
    /// Whether `id` is no longer open for sending, after a send or call
    /// found its keys gone and locked it.
    pub(crate) fn revoked(&self, id: &str) -> bool {
        self.open_for(id).is_none()
    }
    // Keys that no longer belong to this conversation lock it, as a key
    // event would, in the state they were read in.
    fn revoke(&mut self, id: &str, keys: &Value, switch_alone: bool) {
        self.shut();
        self.protect(id);
        let view = closed(id, state_of(&keys["encryption"]), switch_alone);
        self.locked_in = Some((id.into(), view));
    }
    // Whether `keys` name the people a conversation was opened with, under
    // the same own key and with a compared code that still holds, so that
    // nothing but its switch can have moved.
    fn same_people(&self, [id, me, peer]: [&str; 3], own: &Value, keys: &Value) -> bool {
        let holds = |pin| {
            !self.verified(peer)
                || self.pins.get(peer) == Some(&pin) && !self.code_changed(peer, Some(&pin))
        };
        keys["conversationId"] == id
            && keys["self"]["userId"] == me
            && keys["peer"]["userId"] == peer
            && keys["self"]["accountKey"] == *own
            && setup::safety(keys).is_ok_and(holds)
    }
    /// The view a send or call start that locked `id` leaves: the
    /// conversation changed, in the state its keys were just read in, so
    /// encryption switched off says off.
    pub(crate) fn locked(&mut self, id: &str) -> Option<crate::social::View> {
        let (locked, view) = self.locked_in.take().filter(|(locked, _)| locked == id)?;
        self.revoked(&locked).then_some(view)
    }
    /// The epoch an encrypted call starts with, as the web's
    /// sendingCallKeys (client.ts): the one the next message would
    /// go out with. When deciding it locked the conversation, the view that
    /// says so comes with it.
    pub(crate) async fn call_keys(
        &mut self,
        api: &Api,
        id: &str,
        peer: &str,
    ) -> (
        ResultWire<std::sync::Arc<Epoch>>,
        Option<crate::social::View>,
    ) {
        let result = match self.sending(api, id, peer).await {
            Err(OFF) => Err(LOCKED),
            other => other,
        };
        let locked = if result.is_err() {
            self.locked(id)
        } else {
            None
        };
        (result, locked)
    }
    pub async fn changed(
        &mut self,
        api: &Api,
        name: &str,
        data: &Value,
    ) -> Option<crate::social::View> {
        use crate::social::View;
        let id = data["conversationId"].as_str()?;
        if name == "DirectEncryptionChanged"
            && let Some(state) = plain_switch(&data["encryption"])
        {
            // As on the web, a request, its refusal and its end close
            // nothing where encryption was not on: only the switch moves.
            let was_on = self.on.remove(id);
            if !was_on && self.open_for(id).is_none() {
                return Some(View::Switched(id.to_owned(), state));
            }
        }
        let switch_alone = name == "DirectEncryptionChanged";
        if self.reading.as_deref() == Some(id) {
            self.shut();
            self.protect(id);
            return Some(closed(id, None, switch_alone));
        }
        let open = self.open_for(id).is_some();
        let encryption = if switch_alone {
            data["encryption"].clone()
        } else {
            // Account key notifications can also arrive in plaintext chats.
            if !open {
                return None;
            }
            // As the web's epochCreated and keysChanged (client.ts): a new
            // epoch is kept for reading and changed keys wait for the next
            // send or call, which reads them again. Neither locks the
            // conversation, so opening it or another device elsewhere does
            // not lock this one.
            if self.follow(api, id, name, data).await {
                return None;
            }
            let mut state = self.open_for(id)?.directory["encryption"].clone();
            if name == "DirectEncryptionEpochCreated" {
                state["currentEpochId"] = data["epoch"]["id"].clone();
            }
            state
        };
        if open {
            self.shut();
        }
        if encryption["state"] == "on" {
            self.seen_on(id);
        } else {
            self.protect(id);
        }
        Some(closed(id, state_of(&encryption), switch_alone))
    }
    // Whether the conversation open for sending goes on after a key event:
    // a new epoch, ours or one that opens here under a code that may be
    // read, or changed keys under the safety code it was opened with.
    // Anything else locks it, as every key event did before.
    async fn follow(&mut self, api: &Api, id: &str, name: &str, data: &Value) -> bool {
        let Some(open) = self.open_for(id) else {
            return false;
        };
        let (me, peer, known) = (open.me.clone(), open.peer.clone(), open.directory.clone());
        if name == "DirectEncryptionEpochCreated" {
            let epoch = &data["epoch"];
            let Some(epoch_id) = epoch["id"].as_str() else {
                return false;
            };
            if self.active.as_ref().is_some_and(|e| e.id == epoch_id)
                || self.older.contains_key(epoch_id)
            {
                return true;
            }
            // The locker deletes a kept key that is not the one asked for,
            // so it is asked only for this account's key as last read: a
            // conversation opened under an older one cannot follow.
            let own = &known["self"]["accountKey"];
            if self
                .account
                .as_ref()
                .is_none_or(|a| &a["accountKey"] != own)
            {
                return false;
            }
            let Ok(Some(account)) = self.locker.account(own).await else {
                return false;
            };
            let codes = self.locker.trust.readable(&peer);
            let mut keys = known;
            for again in [false, true] {
                if again {
                    // Made for a new key of someone whose code was never
                    // compared here: their keys are read again and
                    // followed, as on the web.
                    if self.verified(&peer) {
                        return false;
                    }
                    let Some(read) = self.reread(api, id, &me, &peer, &keys).await else {
                        return false;
                    };
                    keys = read;
                }
                let previous = self.locker.trust.known(&peer).to_vec();
                if let Ok(epoch) =
                    setup::historical(&account, &keys, epoch, &previous, codes.as_deref())
                {
                    self.older.insert(epoch.id.clone(), epoch);
                    return true;
                }
            }
            return false;
        }
        self.reread(api, id, &me, &peer, &known).await.is_some()
    }
    // The keys read again after a key event, while they still belong to the
    // conversation open under `known`: the same people and own key, and the
    // person's safety code unchanged, or followed when it was never compared
    // here, as on the web (client.ts checkVerification).
    async fn reread(
        &mut self,
        api: &Api,
        id: &str,
        me: &str,
        peer: &str,
        known: &Value,
    ) -> Option<Value> {
        // Bounded like the account check: the socket waits meanwhile.
        let read = tokio::time::timeout(std::time::Duration::from_secs(3), directory(api, id));
        let Ok(Ok(keys)) = read.await else {
            return None;
        };
        self.follows(id, me, peer, known, &keys).then_some(keys)
    }
    fn follows(&mut self, id: &str, me: &str, peer: &str, known: &Value, keys: &Value) -> bool {
        if keys["conversationId"] != id
            || keys["self"]["userId"] != me
            || keys["peer"]["userId"] != peer
            || keys["self"]["accountKey"] != known["self"]["accountKey"]
            || self.keys_read(id, peer, keys).is_err()
        {
            return false;
        }
        let Ok(pin) = setup::safety(keys) else {
            return false;
        };
        if self.pins.get(peer) != Some(&pin) {
            if self.verified(peer) {
                return false;
            }
            self.remember(peer, pin, keys);
            if let Some(open) = self.unlocked.as_mut().filter(|o| o.conversation == id) {
                open.directory = keys.clone();
            }
        }
        true
    }
    // Whether this person's safety code was compared here: confirmed, or
    // said to differ. Only then does a changed key wait for a review.
    fn verified(&self, peer: &str) -> bool {
        self.locker.trust.verification(peer).is_some()
    }
    pub fn plain(&self, id: &str) -> bool {
        self.reading.as_deref() != Some(id) && !self.protected.protects(id)
    }
    /// Whether plaintext may go to `peer` in `id`: allowed in this session,
    /// not encrypted here before without the switch-off being accepted, and,
    /// with someone whose code was compared here, by the consent this
    /// device keeps, as the web asks before a plain send, upload or call
    /// (adapters/friends.ts sendDm and uploadAttachment; client.ts callKeys).
    pub(crate) fn plain_for(&self, id: &str, peer: &str) -> bool {
        self.plain(id) && self.locker.trust.plain_allowed(id, peer)
    }
    /// This device switched `id` off with `peer`, or accepted the switch:
    /// plaintext is allowed here from now on, as the web's switchConversation
    /// keeps it (client.ts). Nothing is allowed that could not be kept.
    pub(crate) fn accept_plain(&mut self, id: &str, peer: &str) -> ResultWire<()> {
        if !self.locker.trust.bind(id, peer)? {
            return Err(INVALID);
        }
        self.locker.trust.accept_plain(id, peer)?;
        self.shut();
        self.protected.release(id);
        self.on.remove(id);
        Ok(())
    }
    /// Encryption asked for in `id`, or our own request taken back: the
    /// consent kept for the person it is bound to goes, as on the web
    /// (switchConversation in client.ts). That a request waits holds back
    /// nothing by itself, and taking it back lets nothing out.
    pub(crate) fn withdraw_plain(&mut self, id: &str) -> ResultWire<()> {
        self.locker.trust.withdraw_plain(id)
    }
    /// The conversation `id` was seen encrypted, before any key of it was
    /// used. It takes no plaintext, also after a restart, until its
    /// switch-off is accepted here. What cannot be written holds for this
    /// session, and no key is used then: `keys_read` writes it first.
    pub(crate) fn seen_on(&mut self, id: &str) {
        self.protect(id);
        self.on.insert(id.into());
        let _ = self.locker.trust.seal(id, None);
    }
    // As the web's keysOf (client.ts): keys read with encryption on take
    // back this device's consent to plaintext with the person. That the
    // conversation is encrypted is kept before a key of it opens or seals
    // anything, a message or a call.
    fn keys_read(&mut self, id: &str, peer: &str, keys: &Value) -> ResultWire<()> {
        if keys["encryption"]["state"] == "on" {
            self.protect(id);
            self.on.insert(id.into());
            self.locker.trust.seal(id, Some(peer))?;
        }
        Ok(())
    }
    /// Every list of conversations passes here before anything else has it:
    /// what is encrypted is kept as such, each conversation says whether
    /// this device lets plaintext into it, and the newest messages open.
    pub(crate) fn take_list(&mut self, list: &mut crate::social::State) {
        for c in &mut list.conversations {
            if c.encryption.as_ref().is_some_and(|e| e.state == "on") {
                self.seen_on(&c.id)
            } else if !c.plain() {
                self.protect(&c.id)
            }
            c.held = !self.plain_for(&c.id, &c.peer.id);
        }
        self.present_last(list)
    }
    pub fn protect(&mut self, id: &str) {
        if self.retry.as_ref().is_some_and(|r| r.plain_for(id)) {
            self.retry = None;
        }
        self.uploaded.retain(|_, file| !file.plain_in(id));
        self.protected.protect(id);
    }
    /// For a job beside the chat task that sends plaintext.
    pub(crate) fn interlock(&self) -> Interlock {
        self.protected.clone()
    }
    /// Ends once `id` takes no plaintext any more.
    pub(crate) fn protection(&self, id: String) -> impl Future<Output = ()> + Send + use<> {
        let mut all = self.protected.0.subscribe();
        async move {
            let _ = all.wait_for(|all| all.contains(&id)).await;
        }
    }
    /// The size of the waiting file `id`, if the server has it in the form
    /// that `conversation` takes.
    pub(crate) fn uploaded(&self, conversation: &str, id: &str, sealed: bool) -> Option<u64> {
        let file = self.uploaded.get(id)?;
        let fits = if sealed {
            file.sealed_in(conversation).is_some()
        } else {
            file.plain_in(conversation)
        };
        fits.then(|| file.size())
    }
    /// Keeps `file` for the message that will carry it and gives its size.
    /// None when keys or a switch changed since `keys` was taken: such a
    /// file goes up again, as a transfer does not outlive a lock.
    pub(crate) fn keep_upload(
        &mut self,
        id: String,
        file: Uploaded,
        keys: &tokio::sync::watch::Receiver<()>,
    ) -> Option<u64> {
        let late = matches!(&file, Uploaded::Plain { conversation, .. }
            if self.protected.protects(conversation));
        if late || keys.has_changed().unwrap_or(true) {
            return None;
        }
        let size = file.size();
        self.uploaded.insert(id, file);
        Some(size)
    }
    /// The waiting file `id` was taken out of its message.
    pub(crate) fn drop_upload(&mut self, id: &str) {
        self.uploaded.remove(id);
    }
    /// The files the server knows as `ids` went out with their message.
    pub(crate) fn uploads_sent(&mut self, ids: &[String]) {
        self.uploaded
            .retain(|_, file| !ids.iter().any(|id| id == file.id()));
    }
    /// The files of a plain message: the server's ids of those it has
    /// unsealed, and the others.
    pub(crate) fn plain_load(
        &self,
        conversation: &str,
        files: Vec<Waiting>,
    ) -> Vec<Result<String, Waiting>> {
        let there = |file: &Waiting| {
            let there = self.uploaded.get(&file.id)?;
            let fits = there.plain_in(conversation);
            fits.then(|| there.id().to_owned())
        };
        let each = files.into_iter();
        each.map(|file| there(&file).ok_or(file)).collect()
    }
    /// The files of an encrypted message.
    pub(crate) fn sealed_load(&self, conversation: &str, files: Vec<Waiting>) -> Load {
        let there = |file: &Waiting| {
            let there = self.uploaded.get(&file.id)?;
            there.sealed_in(conversation).cloned()
        };
        let each = files.into_iter();
        Load(each.map(|file| there(&file).ok_or(file)).collect())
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
    pub fn differ(&mut self, peer: &str) -> ResultWire<()> {
        self.locker.trust.differ(peer)
    }
    pub fn safety(&self, id: &str) -> ResultWire<String> {
        setup::safety(&self.open_for(id).ok_or(LOCKED)?.directory)
    }
    fn remember(&mut self, peer: &str, pin: String, keys: &Value) {
        self.pins.insert(peer.into(), pin);
        self.locker.trust.know(peer, &keys["peer"]["accountKey"]);
    }
    // The sending epoch goes to reading only, unannounced, so a call or
    // transfer under way keeps its keys. The next send or call decides anew.
    fn retire(&mut self) {
        if let Some(old) = self.active.take() {
            self.older.insert(old.id.clone(), old.reading());
        }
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
            || !self.locker.trust.bind(id, peer)?
        {
            return Err(LOCKED);
        }
        self.keys_read(id, peer, &keys)?;
        let pin = setup::safety(&keys)?;
        if let Some(expected) = confirmed {
            if pin != expected {
                return Err(LOCKED);
            }
            // Kept on this device before anything counts it as confirmed.
            self.locker.trust.verify(peer, &pin)?;
            // As the web's setVerified, the code is kept whatever the open
            // conversation was opened with. An epoch made under another
            // code stops sending; the next send or call makes one for
            // today's keys, and a call under way goes on.
            if self.active.as_ref().is_some_and(|e| {
                e.peer == peer && setup::safety(&e.directory).ok().as_ref() != Some(&pin)
            }) {
                self.retire();
            }
            if let Some(open) = self.unlocked.as_mut().filter(|o| o.conversation == id) {
                open.directory = keys.clone();
            }
            self.remember(peer, pin.clone(), &keys);
        }
        Ok(pin)
    }
    /// Opens a conversation: for reading, and for sending when its code is
    /// confirmed. No epoch is made here: the next send or call decides, as
    /// on the web. Someone else's key arriving meanwhile makes it read the
    /// keys again rather than refuse.
    pub async fn unlock(
        &mut self,
        api: &Api,
        me: &str,
        id: &str,
        peer: &str,
        code: &str,
        purpose: Purpose,
    ) -> ResultWire<bool> {
        // Opening it again stops neither a transfer nor a call.
        self.clear();
        if purpose != Purpose::Read {
            self.protect(id);
        }
        // The account key opens once, so a typed code is proved only once.
        let mut opened = None;
        for _ in 0..MAX_ATTEMPTS {
            match self
                .open(api, [me, id, peer], code, &purpose, &mut opened)
                .await
            {
                Err(MOVED) => {}
                result => return result,
            }
        }
        Err(GAVE_UP)
    }
    async fn open(
        &mut self,
        api: &Api,
        [me, id, peer]: [&str; 3],
        code: &str,
        purpose: &Purpose,
        opened: &mut Option<(Value, Account)>,
    ) -> ResultWire<bool> {
        let keys = directory(api, id).await?;
        if keys["conversationId"] != id
            || keys["self"]["userId"] != me
            || keys["peer"]["userId"] != peer
            || (*purpose != Purpose::Read && keys["encryption"]["state"] != "on")
            || (*purpose == Purpose::Read
                && !matches!(
                    keys["encryption"]["state"].as_str(),
                    Some("off" | "requested")
                ))
            || me == peer
            || !self.locker.trust.bind(id, peer)?
        {
            return Err(LOCKED);
        }
        self.keys_read(id, peer, &keys)?;
        let pin = setup::safety(&keys)?;
        // A code compared here that changed during this session is compared
        // again first. One never compared is followed, as on the web.
        if self.verified(peer) && self.pins.get(peer).is_some_and(|known| known != &pin) {
            return Err(CHANGED);
        }
        // As the web: sending, a new epoch and calls need the confirmed
        // code. Reading checks each epoch against the codes confirmed here.
        let confirmed = !self.locker.trust.changed(peer, &pin);
        let account = Self::account(api).await?;
        let read = self.account.replace(account);
        // A device registered now changes the keys: they are read again.
        match self.ensure_device(api).await {
            Ok(true) => return Err(MOVED),
            Err(crate::SESSION) => return Err(crate::SESSION),
            _ => {}
        }
        let account = self.account.as_ref().ok_or(LOCKED)?;
        if account["accountKey"] != keys["self"]["accountKey"]
            || account["device"]["id"] != keys["currentDeviceKeyId"]
        {
            self.account = read;
            return Err(LOCKED);
        }
        let own = &keys["self"]["accountKey"];
        let private = match opened {
            Some((key, private)) if key == own => &*private,
            Some(_) => return Err(LOCKED),
            None => {
                let private = self.account_key(api, code, own).await?;
                &opened.insert((own.clone(), private)).1
            }
        };
        let previous = self.locker.trust.known(peer).to_vec();
        let codes = self.locker.trust.readable(peer);
        if *purpose == Purpose::Read || !confirmed {
            let reading = *purpose == Purpose::Read;
            let mut history =
                setup::history(api, private, &keys, &previous, codes.as_deref()).await?;
            // An encrypted conversation opens read only, with its current
            // epoch when that code may still be read. One made for the
            // person's earlier key opens as any older epoch does, with the
            // key its envelope carries under a code that may be read.
            if !reading {
                if self.locker.trust.may_read(peer, &pin)
                    && let Ok(mut current) =
                        Epoch::load(&private.active, keys.clone(), me, peer, id)
                {
                    current.directory = Value::Null;
                    history.insert(current.id.clone(), current);
                } else if keys["currentEpoch"].is_object()
                    && let Ok(current) = setup::historical(
                        private,
                        &keys,
                        &keys["currentEpoch"],
                        &previous,
                        codes.as_deref(),
                    )
                {
                    history.insert(current.id.clone(), current);
                }
            }
            if history.is_empty() {
                return Err(if reading { NO_HISTORY } else { CHANGED });
            }
            if directory(api, id).await? != keys {
                return Err(MOVED);
            }
            self.older = history;
            self.reading = Some(id.into());
            self.read_under = keys.clone();
            self.remember(peer, pin, &keys);
            return Ok(false);
        }
        // The current epoch sends when it was made for exactly today's keys
        // and opens here. The code was confirmed above.
        let active = if keys["encryption"]["currentEpochId"].is_null() {
            None
        } else {
            Epoch::load(&private.active, keys.clone(), me, peer, id).ok()
        };
        let known = active.as_ref().map_or(&keys, |a| &a.directory);
        let mut older = setup::history(api, private, known, &previous, codes.as_deref()).await?;
        // One made for other keys still reads; the next send replaces it.
        if active.is_none()
            && keys["currentEpoch"].is_object()
            && let Ok(current) = setup::historical(
                private,
                &keys,
                &keys["currentEpoch"],
                &previous,
                codes.as_deref(),
            )
        {
            older.insert(current.id.clone(), current);
        }
        if directory(api, id).await? != *known {
            return Err(MOVED);
        }
        let known = known.clone();
        self.older = older;
        self.remember(peer, pin, &known);
        self.unlocked = Some(Unlocked {
            conversation: id.into(),
            me: me.into(),
            peer: peer.into(),
            directory: known,
        });
        self.active = active.map(std::sync::Arc::new);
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
    // An epoch kept for reading opens while a code it was made under may
    // still be read here, as after a reopen (`setup::historical`) and on the
    // web (client.ts checkVerification), so a code confirmed or said to
    // differ since seals what never was.
    fn retired_readable(&self, epoch: &Epoch) -> bool {
        (epoch.codes.iter()).any(|code| self.locker.trust.may_read(&epoch.peer, code))
    }
    fn reader(&self, conversation: &str, data: &Value) -> ResultWire<&Epoch> {
        let id = field(data, "epochId")?;
        self.older
            .get(id)
            .filter(|e| self.retired_readable(e))
            .or(self.active.as_deref().filter(|e| self.current_readable(e)))
            .filter(|e| e.conversation == conversation && e.id == id)
            .ok_or(LOCKED)
    }
    /// Decrypts `message` under the id it carries. As the web's decode
    /// (client.ts), one whose plaintext names a file the message does not
    /// list stays sealed. Another copy under an id already read here, at
    /// another time, from another author or with other bytes, is that
    /// message delivered again and stays unread, as one that does not open.
    pub fn present(&mut self, message: &mut Message) {
        self.read(message, false)
    }
    // Also with the epoch read for the conversation's newest message, for
    // that message alone.
    fn read(&mut self, message: &mut Message, newest: bool) {
        let Some(data) = &message.encrypted else {
            return;
        };
        let copy = json!([
            message.channel_id,
            message.author.id,
            message.created_at,
            data
        ]);
        let copy = digest::digest(&digest::SHA256, copy.to_string().as_bytes());
        if self
            .delivered
            .get(&message.id)
            .is_some_and(|first| first.as_slice() != copy.as_ref())
        {
            return;
        }
        let listed: HashSet<&str> = (message.attachments.iter())
            .filter_map(|a| a["id"].as_str())
            .collect();
        let mut epoch = self.reader(&message.channel_id, data);
        if newest && epoch.is_err() {
            epoch = self.newest_reader(&message.channel_id, data);
        }
        if let Ok(epoch) = epoch
            && let Ok(body) = epoch.decrypt(&message.author.id, &message.id, data)
            && (body.attachments.iter())
                .flat_map(files::File::ids)
                .all(|id| listed.contains(id))
        {
            message.content = body.text;
            message.attachments = body.attachments.iter().map(files::File::metadata).collect();
            // The rail shows the words alone.
            if !newest {
                (self.shelf).put(body.attachments.iter().flat_map(files::File::sealed));
            }
            message.decrypted = true;
            self.delivered
                .insert(message.id.clone(), copy.as_ref().to_vec());
        }
    }
    // As the web's send path: a kept verification must still match `pin`.
    // Codes said to differ never do.
    fn code_changed(&self, peer: &str, pin: Option<&String>) -> bool {
        match pin {
            Some(pin) => self.locker.trust.changed(peer, pin),
            None => self.locker.trust.verification(peer).is_some(),
        }
    }
    /// Whether `id` is open for sending with `peer` under a code that still
    /// holds, checked before any file goes up.
    pub(crate) fn ready(&self, id: &str, peer: &str) -> ResultWire<()> {
        self.open_for(id).filter(|o| o.peer == peer).ok_or(LOCKED)?;
        if self.code_changed(peer, self.pins.get(peer)) {
            return Err(CHANGED);
        }
        Ok(())
    }
    /// The epoch the next message or call goes out with, decided as the
    /// web's decideEpoch (client.ts): the keys are read again, the
    /// current epoch sends when it was made for exactly today's keys and
    /// opens with the account key kept here, and otherwise a new one is made
    /// for them. A new epoch refused because someone else's key or epoch
    /// came first starts another round, at most four, so theirs is picked
    /// up. Keys that no longer belong to this conversation lock it.
    pub(crate) async fn sending(
        &mut self,
        api: &Api,
        id: &str,
        peer: &str,
    ) -> ResultWire<std::sync::Arc<Epoch>> {
        if self.is_away() {
            return Err(NETWORK);
        }
        self.ready(id, peer)?;
        // As the web's send (client.ts): a conversation this device
        // bound to someone else refuses as a changed code and locks nothing.
        if !self.locker.trust.bind(id, peer)? {
            return Err(CHANGED);
        }
        let Some(open) = self.open_for(id) else {
            return Err(LOCKED);
        };
        let (me, own) = (
            open.me.clone(),
            open.directory["self"]["accountKey"].clone(),
        );
        for _ in 0..MAX_ATTEMPTS {
            let keys = directory(api, id).await?;
            if keys["conversationId"] != id
                || keys["self"]["userId"] != me.as_str()
                || keys["peer"]["userId"] != peer
                || keys["self"]["accountKey"] != own
                || keys["encryption"]["state"] != "on"
            {
                let switch_alone = self.same_people([id, &me, peer], &own, &keys);
                self.revoke(id, &keys, switch_alone);
                return Err(LOCKED);
            }
            self.keys_read(id, peer, &keys)?;
            let pin = setup::safety(&keys)?;
            if !self.verified(peer) {
                // As the web's checkVerification (client.ts): with no code
                // compared here, the person's new key is sent to as it is.
                if self.pins.get(peer) != Some(&pin) {
                    self.remember(peer, pin, &keys);
                }
            } else if self.pins.get(peer) != Some(&pin) || self.code_changed(peer, Some(&pin)) {
                return Err(CHANGED);
            }
            if let Some(active) = self.active.as_ref().filter(|a| a.directory == keys) {
                return Ok(active.clone());
            }
            let Some(private) = self.locker.account(&own).await? else {
                self.revoke(id, &keys, false);
                return Err(LOCKED);
            };
            let current = (!keys["encryption"]["currentEpochId"].is_null())
                .then(|| Epoch::load(&private.active, keys.clone(), &me, peer, id).ok())
                .flatten();
            let epoch = match current {
                Some(epoch) => epoch,
                None => match setup::rotate(api, &keys).await {
                    Ok(made) => Epoch::load(&private.active, made, &me, peer, id)?,
                    Err(MOVED) => continue,
                    Err(error) => return Err(error),
                },
            };
            return Ok(self.adopt(epoch));
        }
        Err(GAVE_UP)
    }
    // The epoch sends from now on; the one before stays readable.
    fn adopt(&mut self, epoch: Epoch) -> std::sync::Arc<Epoch> {
        if let Some(old) = self.active.take()
            && old.id != epoch.id
        {
            self.older.insert(old.id.clone(), old.reading());
        }
        if let Some(open) = self.unlocked.as_mut() {
            open.directory = epoch.directory.clone();
        }
        let epoch = std::sync::Arc::new(epoch);
        self.active = Some(epoch.clone());
        epoch
    }
    /// Encrypts and posts one message as the web's send (client.ts): each
    /// round decides the epoch and posts with the same client message id;
    /// a refusal because the epoch is no longer current or no longer
    /// covers every key, after a key event this device missed, starts
    /// another round, at most four. A request that did not go out is
    /// posted again, twice at most and without counting the round, so the
    /// server takes it as the same message. A server error or an answer
    /// cut short is not posted again.
    pub(crate) async fn post(
        &mut self,
        api: &Api,
        [id, peer, text, key]: [&str; 4],
        outgoing: &mut Outgoing,
    ) -> ResultWire<Message> {
        let url = format!("{}/api/social/conversations/{id}/messages", api.origin);
        let (mut rounds, mut lost) = (0, 0);
        while rounds < MAX_ATTEMPTS {
            let epoch = match self.sending(api, id, peer).await {
                Err(OFF) => return Err(SEND_FAILED),
                other => other?,
            };
            let payload = outgoing.seal(&epoch, key, text)?;
            let request = api.session(api.client.post(&url)).json(&json!({
                "encrypted": payload,
                "clientMessageId": key,
                "attachmentIds": outgoing.ids(),
            }));
            match coded(request, &SEND_CODES).await? {
                Answer::Taken(message) => return Ok(message),
                Answer::Refused => rounds += 1,
                Answer::Unsent if lost < NETWORK_RETRIES => lost += 1,
                Answer::Unsent => return Err(NETWORK),
                // As the web's send (client.ts); the next send
                // reads the keys again and finds encryption off.
                Answer::Off => return Err(SEND_FAILED),
            }
        }
        Err(GAVE_UP)
    }
    // A transfer must not outlive a lock or use a replacement key, even
    // when the user unlocks the same conversation again.
    pub fn guarded<T, F>(&self, job: F) -> impl Future<Output = ResultWire<T>> + Send + use<T, F>
    where
        F: Future<Output = ResultWire<T>> + Send + 'static,
    {
        let mut keys = self.stops.subscribe();
        async move {
            tokio::select! {
                biased;
                _=keys.changed()=>Err(LOCKED),
                result=job=>result,
            }
        }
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
            sequence: Some(1),
            codes: vec![],
            key: Zeroizing::new(vec![0; 32]),
            directory: json!({"encryption":{"state":"on","currentEpochId":"now"}}),
        };
        for history in [true, false] {
            let mut vault = Vault::default();
            if history {
                vault.reading = Some("dm".into());
            } else {
                vault.open_with(epoch());
            }
            vault.older.insert("previous".into(), epoch());
            let (stops, ends) = (vault.stops.subscribe(), vault.ends.subscribe());
            let ready = vault.guarded(async { Ok(()) });
            let running = vault.guarded(std::future::pending::<ResultWire<()>>());
            let crate::social::View::Changed(id, state) = vault.invalidate() else {
                panic!()
            };
            assert_eq!(id, "dm");
            assert_eq!(state.is_none(), history);
            assert!(stops.has_changed().unwrap() && ends.has_changed().unwrap());
            assert_eq!(ready.await, Err(LOCKED));
            assert_eq!(running.await, Err(LOCKED));
            assert!(vault.reading.is_none() && vault.older.is_empty());
            assert!(vault.ready("dm", "peer").is_err() && !vault.plain("dm"));
        }
    }

    // A server that is not there: each read of the keys fails at once.
    fn offline() -> Api {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        Api {
            origin: format!("http://127.0.0.1:{port}"),
            cookie: "mock=only".parse().unwrap(),
            server: "srv".into(),
            client: reqwest::Client::new(),
        }
    }

    // An epoch that does not open here locks too: epoch_tests has it, with
    // a kept key and an envelope altered on the way.
    #[tokio::test]
    async fn key_events_lock_only_what_cannot_be_followed() {
        let api = offline();
        for name in ["DirectEncryptionKeysChanged", "DirectEncryptionChanged"] {
            let epoch = || Epoch {
                conversation: "dm".into(),
                me: "me".into(),
                peer: "peer".into(),
                id: "now".into(),
                sequence: Some(1),
                codes: vec![],
                key: Zeroizing::new(vec![0; 32]),
                directory: json!({"encryption":{"state":"on","currentEpochId":"now"}}),
            };
            let mut vault = Vault::default();
            vault.open_with(epoch());
            vault.older.insert("previous".into(), epoch());
            vault.pins.insert("peer".into(), "pin".into());
            let (stops, ends) = (vault.stops.subscribe(), vault.ends.subscribe());
            let other = json!({"conversationId":"other"});
            let event = vault.changed(&api, "DirectEncryptionKeysChanged", &other);
            assert!(event.await.is_none());
            assert!(vault.plain("other"));
            // The echo of an epoch this device made, or one it holds.
            for known in ["now", "previous"] {
                let echo = json!({"conversationId":"dm","epoch":{"id":known}});
                let event = vault.changed(&api, "DirectEncryptionEpochCreated", &echo);
                assert!(event.await.is_none());
            }
            assert!(!stops.has_changed().unwrap());
            // Here the keys cannot be read again and the switch moved: each
            // locks and stops the transfers, and takes no call's keys.
            let event = json!({"conversationId":"dm"});
            use crate::social::View;
            match vault.changed(&api, name, &event).await {
                Some(View::Changed(id, state)) if name == "DirectEncryptionKeysChanged" => {
                    assert_eq!(id, "dm");
                    assert_eq!(state.unwrap().current_epoch_id.as_deref(), Some("now"));
                }
                // Said as the switch alone: a call in it goes on.
                Some(View::Toggled(id, _)) if name == "DirectEncryptionChanged" => {
                    assert_eq!(id, "dm")
                }
                _ => panic!("{name}"),
            }
            assert!(stops.has_changed().unwrap() && !ends.has_changed().unwrap());
            assert!(vault.active.is_none() && vault.older.is_empty());
            assert!(vault.safety("dm").is_err() && !vault.plain("dm"));
            assert_eq!(vault.pins["peer"], "pin");
        }
    }
    #[test]
    fn a_file_the_message_does_not_list_leaves_it_sealed() {
        // As the web's decode (client.ts): every file the plaintext names,
        // with a poster, must be one the message lists. Names are read as
        // the web's parseAttachment reads them (message.ts).
        let directory = json!({"encryption":{"state":"on","currentEpochId":"now"},"currentEpoch":{"id":"now","sequence":1}});
        let epoch = Epoch::sample("dm", "me", "peer", directory);
        let files = [
            files::File::sample("file-1", "../up\\name.txt", Some("poster-1")),
            files::File::sample("file-2", &"a".repeat(300), None),
        ];
        let payload = epoch.encrypt("m", "hi", &files.each_ref()).unwrap();
        let mut vault = Vault::default();
        vault.open_with(epoch);
        let message = |listed: &[&str]| -> Message {
            let listed: Vec<_> = listed.iter().map(|id| json!({ "id": id })).collect();
            let author = json!({"id":"me","username":"me","displayName":"Me"});
            serde_json::from_value(json!({"id":"m","channelId":"dm","author":author,"content":"","createdAt":"now","encrypted":payload,"system":null,"attachments":listed})).unwrap()
        };
        for listed in [&["file-1", "file-2", "other"][..], &["file-1", "poster-1"]] {
            let mut foreign = message(listed);
            vault.present(&mut foreign);
            assert!(!foreign.decrypted && foreign.content.is_empty());
        }
        let mut shown = message(&["file-1", "poster-1", "file-2"]);
        vault.present(&mut shown);
        assert!(shown.decrypted && shown.content == "hi");
        assert_eq!(shown.attachments[0]["name"], ".._up_name.txt");
        assert_eq!(shown.attachments[1]["name"], "a".repeat(255));
        // A payload without a list carries no files, as on the web.
        let plain = br#"{"v":1,"text":"bare"}"#;
        let key = Zeroizing::new(vec![7; 32]);
        let mut bare = seal(&key, plain, b"dm|now|me|bare").unwrap();
        bare["epochId"] = json!("now");
        let mut bare_message = message(&[]);
        bare_message.id = "bare".into();
        bare_message.encrypted = Some(bare);
        vault.present(&mut bare_message);
        assert!(bare_message.decrypted && bare_message.content == "bare");
    }
    #[test]
    fn the_newest_messages_of_the_list_read_with_the_keys_at_hand() {
        let directory = json!({"encryption":{"state":"on","currentEpochId":"now"},"currentEpoch":{"id":"now","sequence":1}});
        let epoch = Epoch::sample("dm", "me", "peer", directory);
        let payload = epoch.encrypt("m", "hi", &[]).unwrap();
        let user = json!({"id":"me","username":"me","displayName":"Me"});
        let row = |id: &str| {
            json!({"id":id,"peer":user,"unread":0,"encryption":null,"lastMessage":
                {"id":"m","channelId":id,"author":user,"content":"","createdAt":"now",
                 "encrypted":payload,"system":null,"attachments":[]}})
        };
        let mut list: crate::social::State = serde_json::from_value(
            json!({"friends":[],"requests":[],"blocked":[],"conversations":[row("dm"),row("other")]}),
        )
        .unwrap();
        let mut vault = Vault::default();
        vault.present_last(&mut list);
        let read = |list: &crate::social::State, i: usize| {
            let last = list.conversations[i].last_message.as_ref().unwrap();
            (last.decrypted, last.content.clone())
        };
        assert_eq!(read(&list, 0), (false, String::new()));
        vault.open_with(epoch);
        vault.present_last(&mut list);
        assert_eq!(read(&list, 0), (true, "hi".into()));
        // The keys of one conversation open no other.
        assert_eq!(read(&list, 1), (false, String::new()));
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
        let message = field(&f, "messageId").unwrap();
        assert_eq!(
            epoch.decrypt(peer, message, &f["message"]).unwrap().text,
            "Zażółć 🌌"
        );
        assert!(epoch.decrypt(me, message, &f["message"]).is_err());
        // Under any other id the same bytes are no message.
        let other = crate::new_message_id();
        assert!(epoch.decrypt(peer, &other, &f["message"]).is_err());
        assert!(
            epoch
                .decrypt(peer, &message.to_uppercase(), &f["message"])
                .is_err()
        );
        let mut tampered = f["message"].clone();
        tampered["epochId"] = json!(crate::new_message_id());
        assert!(epoch.decrypt(peer, message, &tampered).is_err());
        let mut ciphertext = decode(field(&f["message"], "ciphertext").unwrap()).unwrap();
        *ciphertext.last_mut().unwrap() ^= 1;
        tampered = f["message"].clone();
        tampered["ciphertext"] = json!(BASE64.encode(&ciphertext));
        assert!(epoch.decrypt(peer, message, &tampered).is_err());
        let mut changed = keys.clone();
        changed["peer"]["accountKey"]["publicKey"] = json!(BASE64.encode(&[9; 32]));
        assert!(load(changed).is_err());
        let mut changed = keys.clone();
        changed["recipients"][0]["keyId"] = json!(crate::new_message_id());
        assert!(load(changed).is_err());
        let outbound = epoch.encrypt(&other, "próba", &[]).unwrap();
        assert_eq!(epoch.decrypt(me, &other, &outbound).unwrap().text, "próba");
        assert!(epoch.decrypt(peer, &other, &outbound).is_err());
        assert!(epoch.decrypt(me, message, &outbound).is_err());
    }

    fn sample() -> Epoch {
        Epoch {
            conversation: "0b5c1c1e-7a6f-4b0e-9f3a-1d2c3b4a5f60".into(),
            me: "1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d".into(),
            peer: "6f5e4d3c-2b1a-4f9e-8d7c-6b5a4f3e2d1c".into(),
            id: "4f2a8c7e-1b3d-4e5f-8a9b-0c1d2e3f4a5b".into(),
            sequence: Some(1),
            codes: vec![],
            key: Zeroizing::new(vec![7; 32]),
            directory: Value::Null,
        }
    }

    #[test]
    fn a_message_is_bound_to_conversation_epoch_author_and_its_id() {
        let epoch = sample();
        let message = "3c4d5e6f-7a8b-4c9d-8e0f-1a2b3c4d5e6f";
        let sealed = epoch.encrypt(message, "przelew", &[]).unwrap();
        // The associated data, spelled out: the four ids joined by `|`.
        let aad = format!("{}|{}|{}|{message}", epoch.conversation, epoch.id, epoch.me);
        let plain = open(&epoch.key, &sealed, aad.as_bytes()).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&plain).unwrap(),
            json!({"v":1,"text":"przelew","attachments":[]})
        );
        let before = format!("{}|{}|{}", epoch.conversation, epoch.id, epoch.me);
        assert!(open(&epoch.key, &sealed, before.as_bytes()).is_err());
    }

    fn arrived(epoch: &Epoch, id: &str, at: &str, encrypted: &Value) -> Message {
        serde_json::from_value(json!({
            "id": id,
            "channelId": epoch.conversation,
            "author": {"id": epoch.peer, "username": "ola", "displayName": "Ola"},
            "content": "",
            "createdAt": at,
            "encrypted": encrypted,
            "attachments": [],
        }))
        .unwrap()
    }

    #[test]
    fn one_id_stands_for_one_message_and_a_copy_elsewhere_stays_unread() {
        let mut theirs = sample();
        std::mem::swap(&mut theirs.me, &mut theirs.peer);
        let mut vault = Vault::default();
        vault.open_with(sample());
        let epoch = vault.active.clone().unwrap();
        let id = crate::new_message_id();
        let sealed = theirs.encrypt(&id, "jeden", &[]).unwrap();
        let at = "2026-12-21T10:00:00.000Z";
        let read = |vault: &mut Vault, mut message: Message| {
            vault.present(&mut message);
            message.decrypted.then_some(message.content)
        };
        let first = || arrived(&epoch, &id, at, &sealed);

        // The same bytes as a new message do not open.
        let replayed = arrived(&epoch, &crate::new_message_id(), at, &sealed);
        assert_eq!(read(&mut vault, replayed), None);
        assert_eq!(read(&mut vault, first()), Some("jeden".into()));
        // Read again as it was, it still reads.
        assert_eq!(read(&mut vault, first()), Some("jeden".into()));
        // Under the same id: moved in time, from another author, or another
        // ciphertext of the same text, which opens on its own.
        let moved = arrived(&epoch, &id, "2026-12-21T11:00:00.000Z", &sealed);
        assert_eq!(read(&mut vault, moved), None);
        let mut mine = first();
        mine.author.id = epoch.me.clone();
        assert_eq!(read(&mut vault, mine), None);
        let other = theirs.encrypt(&id, "jeden", &[]).unwrap();
        let mut fresh = Vault::default();
        fresh.open_with(sample());
        let again = || arrived(&epoch, &id, at, &other);
        assert_eq!(read(&mut fresh, again()), Some("jeden".into()));
        assert_eq!(read(&mut vault, again()), None);
        assert_eq!(read(&mut vault, first()), Some("jeden".into()));
        // A lock keeps what was read.
        vault.lock();
        assert!(vault.delivered.contains_key(&id));
    }

    #[test]
    #[ignore = "requires Node 24+ and the browser TypeScript sources"]
    fn web_message_interop() {
        use std::{
            io::Write,
            process::{Command, Stdio},
        };
        let epoch = sample();
        let message = crate::new_message_id();
        let sealed = epoch.encrypt(&message, "Rust → web", &[]).unwrap();
        let mut web = Command::new("node")
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../tools/e2ee-fixture.mjs"
            ))
            .arg("--messages")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("Node 24+");
        let case = json!({
            "key": BASE64.encode(&epoch.key),
            "conversationId": epoch.conversation,
            "epochId": epoch.id,
            "authorId": epoch.me,
            "peerId": epoch.peer,
            "messageId": message,
            "sealed": sealed,
        });
        web.stdin
            .take()
            .unwrap()
            .write_all(case.to_string().as_bytes())
            .unwrap();
        let output = web.wait_with_output().unwrap();
        assert!(output.status.success());
        let answer: Value = serde_json::from_slice(&output.stdout).unwrap();
        // The web reads it under its id and under no other.
        assert_eq!(answer["opened"], "Rust → web");
        assert_eq!(answer["elsewhere"], json!([null, null, null]));
        // And what the web sealed as the other person reads here the same way.
        let reply = &answer["reply"];
        let id = field(reply, "messageId").unwrap();
        assert_eq!(
            epoch
                .decrypt(&epoch.peer, id, &reply["encrypted"])
                .unwrap()
                .text,
            "web → Rust"
        );
        assert!(
            epoch
                .decrypt(&epoch.peer, &message, &reply["encrypted"])
                .is_err()
        );
    }
}

#[cfg(test)]
impl Vault {
    /// Opens `epoch`'s conversation for sending, as an unlock does.
    pub(crate) fn open_with(&mut self, epoch: Epoch) {
        if let Ok(pin) = setup::safety(&epoch.directory) {
            self.pins.insert(epoch.peer.clone(), pin);
        }
        self.unlocked = Some(Unlocked {
            conversation: epoch.conversation.clone(),
            me: epoch.me.clone(),
            peer: epoch.peer.clone(),
            directory: epoch.directory.clone(),
        });
        self.active = Some(std::sync::Arc::new(epoch));
    }
}

#[cfg(test)]
impl Epoch {
    /// An epoch with a fixed key, as if opened from `directory`'s current one.
    pub(crate) fn sample(conversation: &str, me: &str, peer: &str, directory: Value) -> Self {
        Self {
            conversation: conversation.into(),
            me: me.into(),
            peer: peer.into(),
            id: directory["currentEpoch"]["id"]
                .as_str()
                .unwrap_or_default()
                .into(),
            sequence: directory["currentEpoch"]["sequence"].as_u64(),
            codes: vec![],
            key: Zeroizing::new(vec![7; 32]),
            directory,
        }
    }
}

#[cfg(test)]
mod attach_tests;
#[cfg(test)]
mod epoch_tests;
#[cfg(test)]
mod retry_tests;
