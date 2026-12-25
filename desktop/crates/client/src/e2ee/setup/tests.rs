use super::*;
#[test]
fn migrated_backup_keeps_old_account_for_history_only() {
    let f: Value =
        serde_json::from_str(include_str!("../../../tests/support/web-epoch.json")).unwrap();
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
    let mut envelope = seal(&wrap, &[5; 32], format!("{id}|legacy|{old_id}").as_bytes()).unwrap();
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
