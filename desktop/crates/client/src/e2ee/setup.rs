use super::*;
use crate::social::Secret;
use data_encoding::HEXUPPER;

fn random<const N: usize>() -> ResultWire<Zeroizing<[u8; N]>> {
    let mut out = Zeroizing::new([0; N]);
    SystemRandom::new()
        .fill(out.as_mut())
        .map_err(|_| INVALID)?;
    Ok(out)
}

pub(crate) async fn prepare(api: &Api) -> ResultWire<Option<Secret>> {
    let account: Value =
        http::read(api.session(api.client.get(format!("{}/api/me/encryption", api.origin))))
            .await?;
    if account.get("accountKey") != Some(&Value::Null) {
        return Ok(None);
    }
    let raw = random::<32>()?;
    let mut code = String::with_capacity(71);
    for chunk in raw.chunks(4) {
        if !code.is_empty() {
            code.push('-')
        }
        HEXUPPER.encode_append(chunk, &mut code);
    }
    Ok(Some(Secret::new(code)))
}

fn new_key() -> ResultWire<(PrivateKey, String)> {
    let private = PrivateKey::generate(&X25519).map_err(|_| INVALID)?;
    let public = BASE64.encode(private.compute_public_key().map_err(|_| INVALID)?.as_ref());
    Ok((private, public))
}

pub(crate) async fn setup(api: &Api, code: &str) -> ResultWire<()> {
    let raw = random::<32>()?;
    let key = PrivateKey::from_private_key(&X25519, raw.as_ref()).map_err(|_| INVALID)?;
    let public = BASE64.encode(key.compute_public_key().map_err(|_| INVALID)?.as_ref());
    let mut der = Zeroizing::new(Vec::with_capacity(DER.len() + 32));
    der.extend_from_slice(DER);
    der.extend_from_slice(raw.as_ref());
    let mut body = Zeroizing::new(String::with_capacity(128));
    body.push_str(r#"{"version":2,"privateKey":""#);
    BASE64.encode_append(&der, &mut body);
    body.push_str(r#""}"#);
    let mut backup =
        json!({"version":2,"iterations":600000,"salt":BASE64.encode(random::<16>()?.as_ref())});
    let (proof, enc) = derive_backup(code, &backup).await?;
    let sealed = seal(&enc, body.as_bytes(), b"")?;
    backup["iv"] = sealed["iv"].clone();
    backup["ciphertext"] = sealed["ciphertext"].clone();
    backup["verifier"] =
        json!(BASE64.encode(ring::digest::digest(&ring::digest::SHA256, &proof).as_ref()));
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

pub(super) async fn rotate(api: &Api, keys: &Value) -> ResultWire<Value> {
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
    let answer:Value=http::read(api.session(api.client.post(format!("{}/api/social/conversations/{id}/encryption/epochs",api.origin)))
        .json(&json!({"version":2,"epochId":epoch,"previousEpochId":keys["encryption"]["currentEpochId"],"envelopes":envelopes,"deviceKeyIds":devices}))).await?;
    if answer["id"] != epoch || answer["version"] != 2 {
        return Err(LOCKED);
    }
    let mut updated = keys.clone();
    updated["currentEpoch"] = answer;
    updated["encryption"]["currentEpochId"] = json!(epoch);
    if directory(api, id).await? != updated {
        return Err(LOCKED);
    }
    Ok(updated)
}

pub(super) async fn history(
    api: &Api,
    private: &PrivateKey,
    active: &Epoch,
) -> ResultWire<HashMap<String, Epoch>> {
    let id = &active.conversation;
    let mut after = 0;
    let mut older = HashMap::new();
    for _ in 0..128 {
        let page: Value = http::read(api.session(api.client.get(format!(
            "{}/api/social/conversations/{id}/encryption/epochs?after={after}",
            api.origin
        ))))
        .await?;
        let previous = after;
        for item in page["epochs"].as_array().ok_or(INVALID)? {
            after = after.max(item["sequence"].as_u64().ok_or(INVALID)?);
            if item["id"] == active.id || item["version"] != 2 {
                continue;
            }
            // Only historical devices may differ. Account identities and the
            // peer public key in each sealed envelope must still match.
            let mut keys = active.directory.clone();
            keys["currentEpoch"] = item.clone();
            keys["recipients"] = item["recipients"].clone();
            keys["encryption"]["currentEpochId"] = item["id"].clone();
            if let Ok(mut old) = Epoch::load(private, keys, &active.me, &active.peer, id) {
                old.directory = Value::Null;
                older.insert(old.id.clone(), old);
            }
        }
        if page["hasMore"] != true {
            return Ok(older);
        }
        if after <= previous || older.len() > 4096 {
            return Err(INVALID);
        }
    }
    Err(INVALID)
}
