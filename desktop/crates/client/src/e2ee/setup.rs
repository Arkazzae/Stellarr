use super::*;
use crate::encryption::{KEY_CHANGED, NOT_REPLACED, SECOND_STEP, WRONG_PASSWORD};
use crate::social::Secret;
use data_encoding::HEXUPPER;

pub(super) fn random<const N: usize>() -> ResultWire<Zeroizing<[u8; N]>> {
    let mut out = Zeroizing::new([0; N]);
    SystemRandom::new()
        .fill(out.as_mut())
        .map_err(|_| INVALID)?;
    Ok(out)
}

pub(crate) async fn prepare(vault: &mut Vault, api: &Api) -> ResultWire<Option<Secret>> {
    let account = Vault::account(api).await?;
    let initialized = !account["accountKey"].is_null();
    vault.account = Some(account);
    if initialized {
        return Ok(None);
    }
    Ok(Some(recovery_code()?))
}
fn recovery_code() -> ResultWire<Secret> {
    let raw = random::<32>()?;
    let mut code = String::with_capacity(71);
    for chunk in raw.chunks(4) {
        if !code.is_empty() {
            code.push('-')
        }
        HEXUPPER.encode_append(chunk, &mut code);
    }
    Ok(Secret::new(code))
}

fn new_key() -> ResultWire<(PrivateKey, String)> {
    let private = PrivateKey::generate(&X25519).map_err(|_| INVALID)?;
    let public = BASE64.encode(private.compute_public_key().map_err(|_| INVALID)?.as_ref());
    Ok((private, public))
}

pub(super) fn fresh_identity(
    archive: Option<(&Value, &[u8])>,
) -> ResultWire<(String, Zeroizing<String>)> {
    let raw = random::<32>()?;
    let key = PrivateKey::from_private_key(&X25519, raw.as_ref()).map_err(|_| INVALID)?;
    let public = BASE64.encode(key.compute_public_key().map_err(|_| INVALID)?.as_ref());
    let mut der = Zeroizing::new(Vec::with_capacity(DER.len() + 32));
    der.extend_from_slice(DER);
    der.extend_from_slice(raw.as_ref());
    let mut body = Zeroizing::new(String::with_capacity(512));
    body.push_str(r#"{"version":2,"privateKey":""#);
    BASE64.encode_append(&der, &mut body);
    if let Some((own, old)) = archive {
        let id = field(own, "keyId")?;
        let old_public = field(own, "publicKey")?;
        let private = PrivateKey::from_private_key(&X25519, old.strip_prefix(DER).ok_or(BACKUP)?)
            .map_err(|_| BACKUP)?;
        if !http::valid_id(id)
            || own["algorithm"] != "x25519"
            || BASE64.encode(private.compute_public_key().map_err(|_| BACKUP)?.as_ref())
                != old_public
            || old_public == public
        {
            return Err(LOCKED);
        }
        // Both interpolated fields are restricted to safe ASCII. Keep secret bytes in a single zeroizing buffer.
        body.push_str(r#"","archived":{"keyId":""#);
        body.push_str(id);
        body.push_str(r#"","publicKey":""#);
        body.push_str(old_public);
        body.push_str(r#"","privateKey":""#);
        BASE64.encode_append(old, &mut body);
        body.push_str(r#""}}"#);
    } else {
        body.push_str(r#""}"#);
    }
    Ok((public, body))
}
pub(crate) async fn setup(vault: &mut Vault, api: &Api, code: &str) -> ResultWire<()> {
    let (public, body) = fresh_identity(None)?;
    let backup = seal_backup(code, body.as_bytes()).await?;
    let answer: Value = http::read(
        api.session(
            api.client
                .post(format!("{}/api/me/encryption/account-key", api.origin)),
        )
        .json(&json!({"algorithm":"x25519","publicKey":public,"backup":backup})),
    )
    .await?;
    if answer["accountKey"]["publicKey"] != public {
        return Err(LOCKED);
    }
    let account = Vault::stamp(answer)?;
    vault
        .locker
        .keep(&account["accountKey"], body.as_bytes())
        .await;
    vault.account = Some(account);
    Ok(())
}

pub(super) fn safety(keys: &Value) -> ResultWire<String> {
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    hash.update(b"stellarr/e2ee/safety/v1");
    let mut parties = [&keys["self"], &keys["peer"]];
    parties.sort_by_key(|p| p["userId"].as_str());
    for party in parties {
        hash.update(field(party, "userId")?.as_bytes());
        let public = decode(field(&party["accountKey"], "publicKey")?)?;
        if public.len() != 32 {
            return Err(INVALID);
        }
        hash.update(&public);
    }
    // Base-256 to decimal, discarding digits above 10^60.
    let mut digits = [0u16; 60];
    for byte in hash.finish().as_ref() {
        let mut carry = *byte as u16;
        for digit in digits.iter_mut().rev() {
            carry += *digit * 256;
            *digit = carry % 10;
            carry /= 10;
        }
    }
    Ok(digits
        .chunks(5)
        .map(|d| {
            d.iter()
                .map(|n| char::from(b'0' + *n as u8))
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join(" "))
}

// A new epoch for exactly the keys in `keys`, as the request that creates
// it: a seed sealed for both account keys, and the devices it must reach.
pub(super) fn made(keys: &Value) -> ResultWire<Value> {
    let id = field(keys, "conversationId")?;
    let epoch = crate::new_message_id();
    let seed = random::<32>()?;
    let own = &keys["self"]["accountKey"];
    let peer = &keys["peer"]["accountKey"];
    if own["publicKey"] == peer["publicKey"]
        || own["algorithm"] != "x25519"
        || peer["algorithm"] != "x25519"
    {
        return Err(LOCKED);
    }
    let mut envelopes = vec![];
    for (recipient, other) in [(own, peer), (peer, own)] {
        let recipient_id = field(recipient, "keyId")?;
        let (secret, public) = new_key()?;
        let wrap = derive(
            &secret,
            &decode(field(recipient, "publicKey")?)?,
            epoch.as_bytes(),
            format!("stellarr/e2ee/wrap/v1|{id}|{recipient_id}").as_bytes(),
        )?;
        let mut material = Zeroizing::new(Vec::with_capacity(64));
        material.extend_from_slice(seed.as_ref());
        material.extend_from_slice(&decode(field(other, "publicKey")?)?);
        let mut envelope = seal(
            &wrap,
            &material,
            format!("{id}|{epoch}|{recipient_id}").as_bytes(),
        )?;
        envelope["recipientKeyId"] = json!(recipient_id);
        envelope["ephemeralPublicKey"] = json!(public);
        envelopes.push(envelope);
    }
    let devices: Vec<_> = keys["recipients"]
        .as_array()
        .ok_or(LOCKED)?
        .iter()
        .filter(|r| r["kind"] == "device")
        .map(|r| &r["keyId"])
        .collect();
    Ok(
        json!({"version":2,"epochId":epoch,"previousEpochId":keys["encryption"]["currentEpochId"],"envelopes":envelopes,"deviceKeyIds":devices}),
    )
}

pub(super) async fn rotate(api: &Api, keys: &Value) -> ResultWire<Value> {
    let id = field(keys, "conversationId")?;
    let body = made(keys)?;
    let epoch = &body["epochId"];
    let request = api
        .session(api.client.post(format!(
            "{}/api/social/conversations/{id}/encryption/epochs",
            api.origin
        )))
        .json(&body);
    // As the web's decideEpoch: someone else's epoch or key came first, so
    // the keys are read again.
    let answer = match coded::<Value>(request, &ROTATE_CODES).await? {
        Answer::Taken(answer) => answer,
        Answer::Refused => return Err(MOVED),
        Answer::Unsent => return Err(NETWORK),
        Answer::Off => return Err(OFF),
    };
    if &answer["id"] != epoch || answer["version"] != 2 {
        return Err(LOCKED);
    }
    let mut updated = keys.clone();
    updated["encryption"]["currentEpochId"] = epoch.clone();
    updated["currentEpoch"] = answer;
    if directory(api, id).await? != updated {
        return Err(MOVED);
    }
    Ok(updated)
}

/// A page of a conversation's epochs, those after the sequence `after`.
pub(super) async fn epochs(api: &Api, id: &str, after: u64) -> ResultWire<Value> {
    http::read(api.session(api.client.get(format!(
        "{}/api/social/conversations/{id}/encryption/epochs?after={after}",
        api.origin
    ))))
    .await
}
pub(super) async fn history(
    api: &Api,
    private: &Account,
    keys: &Value,
    previous_keys: &[Value],
    codes: Option<&[String]>,
) -> ResultWire<HashMap<String, Epoch>> {
    let id = field(keys, "conversationId")?;
    let current = &keys["encryption"]["currentEpochId"];
    let mut after = 0;
    let mut older = HashMap::new();
    let mut seen = HashSet::new();
    for _ in 0..128 {
        let page = epochs(api, id, after).await?;
        if &page["currentEpochId"] != current {
            return Err(MOVED);
        }
        let previous = after;
        for item in page["epochs"].as_array().ok_or(INVALID)? {
            let sequence = item["sequence"].as_u64().ok_or(INVALID)?;
            let epoch_id = field(item, "id")?;
            if sequence <= after
                || !http::valid_id(epoch_id)
                || !seen.insert(epoch_id.to_owned())
                || seen.len() > 4096
            {
                return Err(INVALID);
            }
            after = sequence;
            if current == epoch_id {
                continue;
            }
            if let Ok(old) = historical(private, keys, item, previous_keys, codes) {
                older.insert(old.id.clone(), old);
            }
        }
        if page["hasMore"] != true {
            return Ok(older);
        }
        if after <= previous {
            return Err(INVALID);
        }
    }
    Err(INVALID)
}

// A retired account identity is never eligible for a new message or call.
pub(super) fn historical(
    account: &Account,
    directory: &Value,
    item: &Value,
    previous: &[Value],
    codes: Option<&[String]>,
) -> ResultWire<Epoch> {
    let me = field(&directory["self"], "userId")?;
    let peer = field(&directory["peer"], "userId")?;
    let id = field(directory, "conversationId")?;
    let recipients = item["recipients"].as_array().ok_or(INVALID)?;
    let has_account = |key: &Value| {
        recipients
            .iter()
            .any(|r| r["kind"] == "account" && r["userId"] == me && r["keyId"] == key["keyId"])
    };
    let current = &directory["self"]["accountKey"];
    let (private, own) = if has_account(current) {
        (&account.active, current)
    } else if let Some((private, old)) = &account.archived
        && has_account(old)
    {
        (private, old)
    } else {
        return Err(LOCKED);
    };
    // The person's key of its time: one seen here before, or, as the web's
    // openAccountEpoch (client.ts), the one its envelope carries. Either way
    // the code computed with it below is checked, and the envelope must
    // authenticate that exact key.
    let mut keys = directory.clone();
    let other = recipients
        .iter()
        .find(|r| r["kind"] == "account" && r["userId"] == peer)
        .ok_or(LOCKED)?;
    if keys["peer"]["accountKey"]["keyId"] != other["keyId"] {
        keys["peer"]["accountKey"] = match previous
            .iter()
            .find(|old| old["keyId"] == other["keyId"])
        {
            Some(old) => old.clone(),
            None => {
                let material = Epoch::unwrap_material(private, item, id, field(own, "keyId")?)?;
                if material.len() != 64 {
                    return Err(LOCKED);
                }
                json!({"keyId":other["keyId"],"algorithm":"x25519","publicKey":BASE64.encode(&material[32..])})
            }
        };
    }
    keys["self"]["accountKey"] = own.clone();
    // As the web: the epoch's code must be one confirmed here, unless
    // nothing was. An epoch for the archived key may match under the
    // current key too.
    let mut under = vec![safety(&keys)?];
    if own != current {
        let mut active = keys.clone();
        active["self"]["accountKey"] = current.clone();
        under.push(safety(&active)?);
    }
    if codes.is_some_and(|codes| !under.iter().any(|code| codes.contains(code))) {
        return Err(LOCKED);
    }
    keys["currentEpoch"] = item.clone();
    keys["recipients"] = item["recipients"].clone();
    keys["encryption"]["currentEpochId"] = item["id"].clone();
    let mut old = Epoch::open_epoch(private, keys, me, peer, id)?;
    old.directory = Value::Null;
    old.codes = under;
    Ok(old)
}

async fn seal_backup(code: &str, body: &[u8]) -> ResultWire<Value> {
    let mut backup =
        json!({"version":2,"iterations":600000,"salt":BASE64.encode(random::<16>()?.as_ref())});
    let (proof, enc) = derive_backup(code, &backup).await?;
    let sealed = seal(&enc, body, b"")?;
    backup["iv"] = sealed["iv"].clone();
    backup["ciphertext"] = sealed["ciphertext"].clone();
    backup["verifier"] =
        json!(BASE64.encode(ring::digest::digest(&ring::digest::SHA256, &proof).as_ref()));

    Ok(backup)
}

pub(super) struct Pending {
    ticket: String,
    account_id: String,
    backup: Value,
    migration: Option<String>,
    // A reset to new keys without the old private key, which is lost.
    fresh: bool,
    // The backup payload, kept on this device once the server confirms.
    payload: Bytes,
    created: std::time::Instant,
}

/// Registers this session's device key, as the web's registerDevice. The
/// same key again answers with the same device. None when the account has
/// no keys or its device list is full.
pub(super) async fn register_device(api: &Api, public: &str) -> ResultWire<Option<Value>> {
    let url = format!("{}/api/me/encryption/devices", api.origin);
    let body = json!({"algorithm":"x25519","publicKey":public,"label":"Stellarr Desktop"});
    let response = (api.session(api.client.post(url)).json(&body).send())
        .await
        .map_err(|_| NETWORK)?;
    let status = response.status().as_u16();
    if status >= 400 && status != 401 {
        let refusal: Value = http::decode(response).await.unwrap_or(Value::Null);
        if matches!(
            refusal["code"].as_str(),
            Some("device-limit" | "account-key-missing")
        ) {
            return Ok(None);
        }
        return http::status(status).map(|_| None);
    }
    http::status(status)?;
    let device: Value = http::decode(response).await?;
    if device["current"] != true || device["publicKey"] != public || device["algorithm"] != "x25519"
    {
        return Err(LOCKED);
    }
    Ok(Some(device))
}
// A device key from raw bytes, so this device can keep it between sign-ins.
pub(super) fn device_key() -> ResultWire<(PrivateKey, String, Zeroizing<[u8; 32]>)> {
    let raw = random::<32>()?;
    let key = PrivateKey::from_private_key(&X25519, raw.as_ref()).map_err(|_| INVALID)?;
    let public = BASE64.encode(key.compute_public_key().map_err(|_| INVALID)?.as_ref());
    Ok((key, public, raw))
}
/// How long a prepared code can wait for the password: the person writes it
/// down first.
const KEPT: std::time::Duration = std::time::Duration::from_secs(3600);
/// Why the server did not take a new backup, as the web tells it.
fn not_replaced(problem: &Value) -> &'static str {
    match problem["code"].as_str() {
        Some("password-incorrect") => WRONG_PASSWORD,
        Some("fresh-mfa-required") => SECOND_STEP,
        Some("account-key-changed") => KEY_CHANGED,
        _ => NOT_REPLACED,
    }
}
/// The answer to a new backup, once the server took it.
async fn replaced(reply: reqwest::Response) -> ResultWire<reqwest::Response> {
    match reply.status().as_u16() {
        200..=299 => Ok(reply),
        401 => Err(crate::SESSION),
        429 => Err(TOO_MANY),
        _ => {
            let problem = http::decode(reply).await.unwrap_or(Value::Null);
            Err(not_replaced(&problem))
        }
    }
}
impl Vault {
    /// An empty `current` code uses the account key kept on this device.
    pub async fn prepare_replacement(
        &mut self,
        api: &Api,
        current: &str,
    ) -> ResultWire<(Secret, String, bool)> {
        self.shut();
        self.replacement = None;
        let account = Self::account(api).await?;
        self.account = Some(account.clone());
        let own = &account["accountKey"];
        let account_id = field(own, "keyId")?.to_owned();
        let code = recovery_code()?;
        let (backup, migration, payload) = if account["recoveryVersion"] == 1 {
            let (enc, answer) = unlock_backup(api, current, 1).await?;
            if answer["accountKeyId"] != account_id {
                return Err(BACKUP_UNUSABLE);
            }
            let unfit = |_| BACKUP_UNUSABLE;
            let old = open(&enc, &answer, b"").map_err(unfit)?;
            let (public, payload) = fresh_identity(Some((own, &old))).map_err(unfit)?;
            (
                seal_backup(code.reveal(), payload.as_bytes()).await?,
                Some(public),
                Zeroizing::new(payload.as_bytes().to_vec()),
            )
        } else if account["recoveryVersion"] == 2 {
            let restored = self.account_key(api, current, own).await?;
            (
                seal_backup(code.reveal(), &restored.payload).await?,
                None,
                restored.payload,
            )
        } else {
            return Err(BACKUP);
        };
        let legacy = migration.is_some();
        let ticket = crate::new_message_id();
        self.replacement = Some(Pending {
            ticket: ticket.clone(),
            account_id,
            backup,
            migration,
            fresh: false,
            payload,
            created: std::time::Instant::now(),
        });
        Ok((code, ticket, legacy))
    }
    /// New account keys and a recovery code when the old keys are lost.
    /// History encrypted with the old keys stays unreadable.
    pub(crate) async fn prepare_reset(&mut self, api: &Api) -> ResultWire<(Secret, String)> {
        self.shut();
        self.replacement = None;
        let account = Self::account(api).await?;
        if !matches!(account["recoveryVersion"].as_u64(), Some(1 | 2)) {
            return Err(BACKUP);
        }
        let account_id = field(&account["accountKey"], "keyId")?.to_owned();
        let code = recovery_code()?;
        let (public, payload) = fresh_identity(None)?;
        let backup = seal_backup(code.reveal(), payload.as_bytes()).await?;
        let ticket = crate::new_message_id();
        self.account = Some(account);
        self.replacement = Some(Pending {
            ticket: ticket.clone(),
            account_id,
            backup,
            migration: Some(public),
            fresh: true,
            payload: Zeroizing::new(payload.as_bytes().to_vec()),
            created: std::time::Instant::now(),
        });
        Ok((code, ticket))
    }
    pub async fn replace_backup(
        &mut self,
        api: &Api,
        ticket: &str,
        password: &str,
    ) -> ResultWire<()> {
        let pending = self
            .replacement
            .take()
            .filter(|p| p.ticket == ticket && p.created.elapsed() < KEPT)
            .ok_or("Zmiana kodu wygasła.")?;
        let sent = self.send_replacement(api, &pending, password).await;
        if sent.is_err() {
            // The code is still on screen, and another try sends the same
            // backup, as on the web.
            self.replacement = Some(pending);
        }
        sent
    }
    async fn send_replacement(
        &mut self,
        api: &Api,
        pending: &Pending,
        password: &str,
    ) -> ResultWire<()> {
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Change<'a> {
            current_password: &'a str,
            account_key_id: &'a str,
            backup: &'a Value,
        }
        let base = format!("{}/api/me/encryption", api.origin);
        if let Some(public) = &pending.migration {
            #[derive(serde::Serialize)]
            #[serde(rename_all = "camelCase")]
            struct Migrate<'a> {
                current_password: &'a str,
                expected_account_key_id: &'a str,
                #[serde(skip_serializing_if = "Option::is_none")]
                migrate_from_key_id: Option<&'a str>,
                algorithm: &'a str,
                public_key: &'a str,
                backup: &'a Value,
            }
            let request = Migrate {
                current_password: password,
                expected_account_key_id: &pending.account_id,
                migrate_from_key_id: (!pending.fresh).then_some(&pending.account_id),
                algorithm: "x25519",
                public_key: public,
                backup: &pending.backup,
            };
            let reply = api
                .session(api.client.post(format!("{base}/account-key/reset")))
                .json(&request)
                .send()
                .await
                .map_err(|_| NETWORK)?;
            let reply = replaced(reply).await?;
            let result: Value = http::decode(reply).await?;
            let key = &result["accountKey"];
            let id = field(key, "keyId")?;
            if !http::valid_id(id)
                || id == pending.account_id
                || key["algorithm"] != "x25519"
                || key["publicKey"] != public.as_str()
                || result["backup"]["failedAttempts"] != 0
                || result["backup"]["iterations"] != pending.backup["iterations"]
            {
                return Err(INVALID);
            }
            self.locker.keep(key, &pending.payload).await;
            return Ok(());
        }
        let put = || {
            api.session(api.client.put(format!("{base}/backup")))
                .json(&Change {
                    current_password: password,
                    account_key_id: &pending.account_id,
                    backup: &pending.backup,
                })
                .send()
        };
        let mut reply = put().await.map_err(|_| NETWORK)?;
        if reply.status().as_u16() == 409 {
            let problem: Value = http::decode(reply).await?;
            if problem["code"] != "device-missing" {
                return Err(not_replaced(&problem));
            }
            // Only register for this session after password verification. The
            // server invalidates stale epochs when the device list changes.
            // A key kept from an earlier sign-in is registered again.
            let (key, public) = match self.locker.device() {
                Some(kept) => kept,
                None => {
                    let (key, public, raw) = device_key()?;
                    self.locker.keep_device(&public, raw.as_ref()).await;
                    (key, public)
                }
            };
            let device:Value=http::read(api.session(api.client.post(format!("{base}/devices"))).json(&json!({"algorithm":"x25519","publicKey":public,"label":"Stellarr Desktop"}))).await?;
            if device["current"] != true
                || device["publicKey"] != public
                || device["algorithm"] != "x25519"
            {
                return Err(LOCKED);
            }
            self.device = Some(key);
            reply = put().await.map_err(|_| NETWORK)?;
        }
        let reply = replaced(reply).await?;
        let status: Value = http::decode(reply).await?;
        if status["failedAttempts"] != 0 || status["iterations"] != pending.backup["iterations"] {
            return Err(INVALID);
        }
        if let Some(own) = self.account.as_ref().map(|a| a["accountKey"].clone()) {
            self.locker.keep(&own, &pending.payload).await;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migrated_backup_keeps_old_account_for_history_only() {
        let f: Value =
            serde_json::from_str(include_str!("../../tests/support/web-epoch.json")).unwrap();
        let (_, enc) = backup_keys(f["code"].as_str().unwrap(), &f["params"]).unwrap();
        let old: Value = serde_json::from_slice(&open(&enc, &f["answer"], b"").unwrap()).unwrap();
        let keys = &f["keys"];
        let own = &keys["self"]["accountKey"];
        let old_id = field(own, "keyId").unwrap();
        let me = field(&keys["self"], "userId").unwrap();
        let peer = field(&keys["peer"], "userId").unwrap();
        let id = field(keys, "conversationId").unwrap();
        let der = decode(field(&old, "privateKey").unwrap()).unwrap();
        assert!(fresh_identity(Some((own, &[DER, &[0; 32]].concat()))).is_err());
        let (public, encoded) = fresh_identity(Some((own, &der))).unwrap();
        let next_wire = json!({"algorithm":"x25519","publicKey":public,"keyId":"updated"});
        let mut payload: Value = serde_json::from_str(&encoded).unwrap();
        let restore = |payload: &Value| {
            let mut answer = seal(&enc, payload.to_string().as_bytes(), b"").unwrap();
            answer["accountKeyId"] = json!("updated");
            account_key(&enc, &answer, &next_wire)
        };
        let account = restore(&payload).unwrap();
        let mut live = keys.clone();
        live["self"]["accountKey"] = next_wire.clone();
        assert!(Epoch::load(&account.active, live.clone(), me, peer, id).is_err());
        let active = Epoch {
            directory: live,
            me: me.into(),
            peer: peer.into(),
            conversation: id.into(),
            id: "next".into(),
            sequence: None,
            codes: vec![],
            key: Zeroizing::new(vec![3; 32]),
        };
        let historical_epoch = historical(
            &account,
            &active.directory,
            &keys["currentEpoch"],
            &[],
            None,
        )
        .unwrap();
        let message = field(&f, "messageId").unwrap();
        assert_eq!(
            historical_epoch
                .decrypt(peer, message, &f["message"])
                .unwrap()
                .text,
            "Zażółć 🌌"
        );
        // As the web: once a code is kept, an epoch opens under a confirmed
        // code, for the archived key also under the current key's code.
        let under_old = safety(keys).unwrap();
        let under_current = safety(&active.directory).unwrap();
        assert_ne!(under_old, under_current);
        for (code, opens) in [
            (under_old, true),
            (under_current, true),
            ("other".into(), false),
        ] {
            let codes = [code];
            let opened = historical(
                &account,
                &active.directory,
                &keys["currentEpoch"],
                &[],
                Some(&codes),
            );
            assert_eq!(opened.is_ok(), opens);
        }
        let (secret, public) = new_key().unwrap();
        let wrap = derive(
            &secret,
            &decode(field(own, "publicKey").unwrap()).unwrap(),
            b"legacy",
            format!("stellarr/e2ee/wrap/v1|{id}|{old_id}").as_bytes(),
        )
        .unwrap();
        let mut envelope =
            seal(&wrap, &[5; 32], format!("{id}|legacy|{old_id}").as_bytes()).unwrap();
        envelope["recipientKeyId"] = json!(old_id);
        envelope["ephemeralPublicKey"] = json!(public);
        // An epoch sealing the key itself to each recipient opens for
        // nobody, whatever it calls itself.
        for version in [json!(1), json!(2), Value::Null] {
            let legacy = json!({"id":"legacy","version":version,"recipients":keys["recipients"],"envelopes":[envelope]});
            assert!(historical(&account, &active.directory, &legacy, &[], None).is_err());
        }
        payload["archived"]["publicKey"] = next_wire["publicKey"].clone();
        assert!(restore(&payload).is_err());
    }
}
