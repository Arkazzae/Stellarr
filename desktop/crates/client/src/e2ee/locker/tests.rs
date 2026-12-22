use super::*;
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::time::Duration;

const ORIGIN: &str = "https://chat.example.test";
const USER: &str = "0837fe7b-abe0-47c4-bdd9-9472d9e090ee";

// A private directory per test, removed afterwards.
struct Dir(PathBuf);
impl Dir {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("stellarr-locker-{}", crate::new_message_id())))
    }
    fn path(&self) -> PathBuf {
        self.0.clone()
    }
    fn files(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.0)
            .map(|d| {
                d.filter_map(|e| e.ok()?.file_name().into_string().ok())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// A synthetic account key and its v2 backup payload.
fn identity() -> (Value, Bytes) {
    let (public, payload) = setup::fresh_identity(None).unwrap();
    let own = json!({"keyId":crate::new_message_id(),"algorithm":"x25519","publicKey":public});
    (own, Zeroizing::new(payload.as_bytes().to_vec()))
}

fn private_of(payload: &[u8]) -> String {
    let parsed: Value = serde_json::from_slice(payload).unwrap();
    parsed["privateKey"].as_str().unwrap().to_owned()
}

fn code(digit: char) -> String {
    vec![digit.to_string().repeat(5); 12].join(" ")
}

async fn locker(store: &Arc<Memory>, dir: &Dir) -> Locker {
    Locker::with(store.clone(), dir.path(), ORIGIN, USER).await
}

#[tokio::test]
async fn keys_stay_in_memory_unless_the_app_asks_to_keep_them() {
    let locker = Locker::open(ORIGIN, USER).await;
    assert_eq!(locker.storage, Storage::Session(Fault::Off));
    assert!(locker.dir.is_none());
}

#[tokio::test]
async fn a_restart_reopens_the_kept_account_and_device_key() {
    let dir = Dir::new();
    let store = Arc::new(Memory::default());
    let (own, payload) = identity();
    let (_, device_public, device_raw) = setup::device_key().unwrap();
    {
        let mut first = locker(&store, &dir).await;
        assert_eq!(first.storage, Storage::System);
        assert!(first.account(&own).await.unwrap().is_none());
        first.keep(&own, &payload).await;
        first.keep_device(&device_public, device_raw.as_ref()).await;
        assert!(store.holds(&first.item));
        assert_eq!(first.storage, Storage::System);
    }
    let item = item(ORIGIN, USER);
    assert_eq!(dir.files(), vec![format!("{item}.keys")]);
    // Neither the account key nor the device key is on disk in the clear.
    let file = std::fs::read_to_string(dir.0.join(format!("{item}.keys"))).unwrap();
    assert!(!file.contains(&private_of(&payload)));
    assert!(!file.contains("privateKey"));
    assert!(!file.contains(&BASE64.encode(device_raw.as_ref())));
    assert!(!file.contains(USER) && !item.contains(USER));

    let mut second = locker(&store, &dir).await;
    let account = second.account(&own).await.unwrap().unwrap();
    assert_eq!(*account.payload, *payload);
    assert_eq!(
        BASE64.encode(account.active.compute_public_key().unwrap().as_ref()),
        own["publicKey"]
    );
    let (_, public) = second.device().unwrap();
    assert_eq!(public, device_public);

    // Another account or instance never opens this file.
    let mut other = Locker::with(store.clone(), dir.path(), ORIGIN, "someone-else").await;
    assert!(other.account(&own).await.unwrap().is_none());
    assert!(other.device().is_none());
}

#[tokio::test]
async fn a_missing_or_locked_keystore_keeps_keys_for_this_session_only() {
    for fault in [Fault::Missing, Fault::Locked, Fault::Refused, Fault::Failed] {
        let dir = Dir::new();
        let store = Arc::new(Memory::default());
        let (own, payload) = identity();
        store.fail(Some(fault));
        let mut session = locker(&store, &dir).await;
        assert_eq!(session.storage, Storage::Session(fault));
        session.keep(&own, &payload).await;
        // Usable until sign-out, but nothing reaches the disk or keystore.
        assert!(session.account(&own).await.unwrap().is_some());
        assert!(dir.files().is_empty());
        // A new session or another server of the same sign-in takes them on.
        let mut session = Vault::new(session).carried().unwrap();
        assert!(session.account(&own).await.unwrap().is_some());
        store.fail(None);
        assert!(!store.holds(&session.item));
        let mut restarted = locker(&store, &dir).await;
        assert!(restarted.account(&own).await.unwrap().is_none());
        // Keys the system keeps are read again there.
        restarted.keep(&own, &payload).await;
        assert_eq!(restarted.storage, Storage::System);
        assert!(Vault::new(restarted).carried().is_none());
    }
}

#[tokio::test]
async fn a_keystore_locked_at_start_leaves_kept_keys_for_later() {
    let dir = Dir::new();
    let store = Arc::new(Memory::default());
    let (own, payload) = identity();
    locker(&store, &dir).await.keep(&own, &payload).await;
    store.fail(Some(Fault::Locked));
    let mut locked = locker(&store, &dir).await;
    assert_eq!(locked.storage, Storage::Session(Fault::Locked));
    assert!(locked.account(&own).await.unwrap().is_none());
    assert_eq!(dir.files().len(), 1);
    store.fail(None);
    assert!(
        locker(&store, &dir)
            .await
            .account(&own)
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn a_lost_wrapping_key_removes_the_sealed_file() {
    let dir = Dir::new();
    let store = Arc::new(Memory::default());
    let (own, payload) = identity();
    let mut first = locker(&store, &dir).await;
    first.keep(&own, &payload).await;
    store.delete(&first.item).await.unwrap();
    let mut second = locker(&store, &dir).await;
    assert!(dir.files().is_empty());
    assert!(second.account(&own).await.unwrap().is_none());
}

#[tokio::test]
async fn sign_out_wipes_key_material_and_keeps_confirmations() {
    let dir = Dir::new();
    let store = Arc::new(Memory::default());
    let (own, payload) = identity();
    let (_, device_public, device_raw) = setup::device_key().unwrap();
    let mut first = locker(&store, &dir).await;
    first.keep(&own, &payload).await;
    first.keep_device(&device_public, device_raw.as_ref()).await;
    first.trust.verify("peer-1", &code('1')).unwrap();
    first.forget().await;
    assert!(!store.holds(&first.item));
    assert!(first.account(&own).await.unwrap().is_none());
    let item = item(ORIGIN, USER);
    assert_eq!(dir.files(), vec![format!("{item}.trust")]);
    let mut second = locker(&store, &dir).await;
    assert!(second.account(&own).await.unwrap().is_none());
    assert!(second.device().is_none());
    assert!(!second.trust.changed("peer-1", &code('1')));
    assert!(second.trust.changed("peer-1", &code('2')));
}

#[tokio::test]
async fn sign_out_removes_the_file_even_when_the_keystore_is_locked() {
    let dir = Dir::new();
    let store = Arc::new(Memory::default());
    let (own, payload) = identity();
    let mut first = locker(&store, &dir).await;
    first.keep(&own, &payload).await;
    store.fail(Some(Fault::Locked));
    first.forget().await;
    assert!(dir.files().is_empty());
    store.fail(None);
    assert!(
        locker(&store, &dir)
            .await
            .account(&own)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn a_reset_elsewhere_drops_the_kept_account_key_only() {
    let dir = Dir::new();
    let store = Arc::new(Memory::default());
    let (old, payload) = identity();
    let (new, _) = identity();
    let (_, device_public, device_raw) = setup::device_key().unwrap();
    let mut first = locker(&store, &dir).await;
    first.keep(&old, &payload).await;
    first.keep_device(&device_public, device_raw.as_ref()).await;
    assert!(first.account(&new).await.unwrap().is_none());
    assert!(first.account(&old).await.unwrap().is_none());
    assert_eq!(first.device().unwrap().1, device_public);
    // The same key id with another public key is not the kept key either.
    let mut swapped = old.clone();
    swapped["publicKey"] = new["publicKey"].clone();
    first.keep(&old, &payload).await;
    assert!(first.account(&swapped).await.unwrap().is_none());
}

#[tokio::test]
async fn only_a_payload_that_opens_the_account_key_is_kept() {
    let dir = Dir::new();
    let store = Arc::new(Memory::default());
    let (own, _) = identity();
    let (_, other) = identity();
    let mut first = locker(&store, &dir).await;
    first.keep(&own, &other).await;
    first.keep(&own, b"{\"version\":1}").await;
    first
        .keep(
            &json!({"keyId":"../x","publicKey":own["publicKey"],"algorithm":"x25519"}),
            &other,
        )
        .await;
    assert!(first.account(&own).await.unwrap().is_none());
    assert!(dir.files().is_empty());
    assert!(!store.holds(&first.item));
}

#[tokio::test]
async fn a_tampered_or_moved_key_file_opens_nothing() {
    let dir = Dir::new();
    let store = Arc::new(Memory::default());
    let (own, payload) = identity();
    let mut first = locker(&store, &dir).await;
    first.keep(&own, &payload).await;
    let path = first.file().unwrap();
    let mut sealed: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let mut ciphertext = BASE64
        .decode(sealed["ciphertext"].as_str().unwrap().as_bytes())
        .unwrap();
    ciphertext[0] ^= 1;
    sealed["ciphertext"] = BASE64.encode(&ciphertext).into();
    std::fs::write(&path, sealed.to_string()).unwrap();
    assert!(
        locker(&store, &dir)
            .await
            .account(&own)
            .await
            .unwrap()
            .is_none()
    );

    // A file renamed to another account's item does not open under its key.
    let mut first = locker(&store, &dir).await;
    first.keep(&own, &payload).await;
    let mut other = Locker::with(store.clone(), dir.path(), ORIGIN, "someone-else").await;
    let (_, device_public, device_raw) = setup::device_key().unwrap();
    other.keep_device(&device_public, device_raw.as_ref()).await;
    std::fs::copy(first.file().unwrap(), other.file().unwrap()).unwrap();
    assert!(other.account(&own).await.unwrap().is_none());
}

#[tokio::test]
async fn confirmations_survive_a_restart_and_flag_a_changed_code() {
    let dir = Dir::new();
    let store = Arc::new(Memory::default());
    let mut first = locker(&store, &dir).await;
    assert!(!first.trust.changed("peer-1", &code('1')));
    first.trust.verify("peer-1", &code('1')).unwrap();
    assert_eq!(first.trust.bind("conversation-1", "peer-1"), Ok(true));
    first.trust.know(
        "peer-1",
        &json!({"keyId":"key-1","algorithm":"x25519","publicKey":BASE64.encode(&[1; 32])}),
    );
    let mut second = locker(&store, &dir).await;
    assert!(!second.trust.changed("peer-1", &code('1')));
    assert!(second.trust.changed("peer-1", &code('2')));
    assert_eq!(second.trust.bind("conversation-1", "peer-1"), Ok(true));
    assert_eq!(second.trust.bind("conversation-1", "peer-2"), Ok(false));
    assert_eq!(second.trust.known("peer-1").len(), 1);
    // A new confirmation keeps the earlier code for history.
    second.trust.verify("peer-1", &code('2')).unwrap();
    let third = locker(&store, &dir).await;
    let verified = &third.trust.verified["peer-1"];
    assert_eq!(verified.code, Some(code('2')));
    assert_eq!(verified.previous, vec![code('1')]);
}

#[tokio::test]
async fn codes_said_to_differ_are_kept_until_a_code_is_confirmed() {
    let dir = Dir::new();
    let store = Arc::new(Memory::default());
    let mut first = locker(&store, &dir).await;
    assert!(first.trust.verification("peer-1").is_none());
    first.trust.verify("peer-1", &code('1')).unwrap();
    let mut second = locker(&store, &dir).await;
    assert_eq!(
        second.trust.verification("peer-1").unwrap().code,
        Some(code('1'))
    );
    // As the web stores it: no code, the old one kept for history.
    second.trust.differ("peer-1").unwrap();
    second.trust.differ("peer-1").unwrap();
    let path = dir.0.join(format!("{}.trust", item(ORIGIN, USER)));
    let file = std::fs::read_to_string(&path).unwrap();
    let (_, body) = file.split_once('\n').unwrap();
    let file: Value = serde_json::from_str(body).unwrap();
    assert_eq!(file["verified"]["peer-1"]["code"], Value::Null);
    let mut third = locker(&store, &dir).await;
    let kept = third.trust.verification("peer-1").unwrap();
    assert_eq!(kept.code, None);
    assert_eq!(kept.previous, vec![code('1')]);
    // No code matches, not even the one confirmed before.
    assert!(third.trust.changed("peer-1", &code('1')));
    assert!(third.trust.changed("peer-1", &code('2')));
    third.trust.verify("peer-1", &code('2')).unwrap();
    let fourth = locker(&store, &dir).await;
    assert!(!fourth.trust.changed("peer-1", &code('2')));
    assert_eq!(
        fourth.trust.verification("peer-1").unwrap().previous,
        vec![code('1')]
    );
}

/// `body` as the app writes it, under its digest.
fn written(body: &str) -> String {
    format!("{}\n{body}", Trust::digest_line(body.as_bytes()))
}

#[tokio::test]
async fn a_damaged_trust_file_is_kept_and_counts_everyone_as_differing() {
    let store = Arc::new(Memory::default());
    let path = |dir: &Dir| dir.0.join(format!("{}.trust", item(ORIGIN, USER)));
    let whole = json!({"version":1,"verified":{"peer-1":{"code":code('1'),"previous":[],
        "at":"now","plaintextAllowed":true}},"sealed":{"conversation-1":true}})
    .to_string();
    for file in [
        written(&json!({"version":1,"verified":{"peer-1":{"code":"12345","previous":[],"at":"now"}}}).to_string()),
        written(&json!({"version":1,"verified":{"peer-1":{"code":null,"previous":["12345"],"at":"now"}}}).to_string()),
        written(&json!({"version":1,"peers":{"../x":"peer-1"}}).to_string()),
        written(&json!({"version":1,"sealed":{"../x":false}}).to_string()),
        written(&json!({"version":1,"known":{"peer-1":[{"keyId":"k","algorithm":"x25519","publicKey":"short"}]}}).to_string()),
        written(&json!({"version":2,"verified":{"peer-1":{"code":code('1'),"previous":[],"at":"now"}}}).to_string()),
        written("{\"version\":1,\"verified\":"),
        // Whole, and changed by something else than the app: the mark that
        // the conversation was encrypted is gone, or its digest is.
        written(&whole).replace("\"conversation-1\":true", "\"conversation-1\":false"),
        whole,
        String::new(),
    ] {
        let dir = Dir::new();
        store_file(&path(&dir), file.as_bytes()).unwrap();
        let mut first = locker(&store, &dir).await;
        let trust = &mut first.trust;
        // Not taken for an empty file: everyone counts as said to differ.
        assert!(trust.damaged(), "{file}");
        assert_eq!(trust.verification("peer-1").unwrap().code, None);
        assert!(trust.changed("peer-1", &code('1')) && !trust.may_read("peer-1", &code('1')));
        // No plaintext either, with anyone: which conversations were
        // encrypted here is no longer known.
        assert!(!trust.plain_allowed("conversation-1", "peer-1"));
        assert!(!trust.plain_allowed("conversation-2", "peer-2"));
        // Nothing is written over it.
        assert_eq!(trust.bind("conversation-1", "peer-1"), Ok(true));
        assert_eq!(trust.differ("peer-1"), Err(TRUST));
        let key = json!({"keyId":"key-1","algorithm":"x25519","publicKey":BASE64.encode(&[1; 32])});
        trust.know("peer-1", &key);
        assert!(trust.known("peer-1").is_empty());
        assert_eq!(std::fs::read(path(&dir)).unwrap(), file.as_bytes());
        // A restart finds it as it was.
        assert!(locker(&store, &dir).await.trust.damaged());
        // Confirming a code sets it aside and starts a new file.
        first.trust.verify("peer-1", &code('1')).unwrap();
        assert_eq!(std::fs::read(aside(&path(&dir))).unwrap(), file.as_bytes());
        let second = locker(&store, &dir).await;
        assert!(!second.trust.damaged());
        assert!(!second.trust.changed("peer-1", &code('1')));
        assert!(second.trust.verification("peer-2").is_none());
    }
}

#[tokio::test]
async fn a_damaged_file_lets_no_plaintext_out_until_it_is_accepted_here() {
    let dir = Dir::new();
    let store = Arc::new(Memory::default());
    let path = dir.0.join(format!("{}.trust", item(ORIGIN, USER)));
    store_file(&path, b"broken").unwrap();
    let mut vault = Vault::new(locker(&store, &dir).await);
    let on = json!({"encryption":{"state":"on"}});
    let plain =
        |vault: &Vault, n: u8| vault.plain_for(&format!("conversation-{n}"), &format!("peer-{n}"));
    vault.accept_plain("conversation-1", "peer-1").unwrap();
    assert!(plain(&vault, 1) && !plain(&vault, 2));
    // Keys read with encryption on take it back.
    vault.keys_read("conversation-1", "peer-1", &on).unwrap();
    assert!(!plain(&vault, 1));
    // It holds for this session: the file stays as it is.
    vault.accept_plain("conversation-1", "peer-1").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"broken");
    let mut vault = Vault::new(locker(&store, &dir).await);
    assert!(!plain(&vault, 1));
    // The file that takes its place keeps what is accepted, and still holds
    // back what it knows nothing of.
    vault.accept_plain("conversation-1", "peer-1").unwrap();
    vault.locker.trust.verify("peer-3", &code('3')).unwrap();
    vault.accept_plain("conversation-2", "peer-2").unwrap();
    let vault = Vault::new(locker(&store, &dir).await);
    assert!(!vault.locker.trust.damaged());
    assert!(plain(&vault, 1) && plain(&vault, 2));
    assert!(!plain(&vault, 3) && !plain(&vault, 4));
}

#[tokio::test]
async fn a_damaged_file_set_aside_with_nothing_in_its_place_is_still_missed() {
    let dir = Dir::new();
    let store = Arc::new(Memory::default());
    let path = dir.0.join(format!("{}.trust", item(ORIGIN, USER)));
    // The app stopped between setting it aside and writing the new one.
    store_file(&aside(&path), b"broken").unwrap();
    let mut first = locker(&store, &dir).await;
    assert!(first.trust.damaged() && !first.trust.plain_allowed("conversation-1", "peer-1"));
    first.trust.verify("peer-1", &code('1')).unwrap();
    assert_eq!(std::fs::read(aside(&path)).unwrap(), b"broken");
    let second = locker(&store, &dir).await;
    assert!(!second.trust.damaged() && !second.trust.changed("peer-1", &code('1')));
}

#[tokio::test]
async fn a_confirmation_that_cannot_be_kept_changes_nothing() {
    let dir = Dir::new();
    let store = Arc::new(Memory::default());
    let mut first = locker(&store, &dir).await;
    first.trust.verify("peer-1", &code('1')).unwrap();
    // The directory turns into a file: nothing more can be written.
    std::fs::remove_dir_all(&dir.0).unwrap();
    std::fs::write(&dir.0, b"").unwrap();
    let trust = &mut first.trust;
    assert_eq!(trust.verify("peer-1", &code('2')), Err(TRUST));
    assert_eq!(trust.differ("peer-1"), Err(TRUST));
    assert_eq!(trust.bind("conversation-1", "peer-1"), Err(TRUST));
    assert_eq!(trust.accept_plain("conversation-1", "peer-1"), Err(TRUST));
    assert_eq!(trust.seal("conversation-2", None), Err(TRUST));
    assert_eq!(trust.verification("peer-1").unwrap().code, Some(code('1')));
    assert!(trust.peer_of("conversation-1").is_none());
    assert!(!trust.plain_allowed("conversation-1", "peer-1"));
    std::fs::remove_file(&dir.0).unwrap();
}

#[tokio::test]
async fn consent_to_plaintext_with_a_compared_person_survives_a_restart() {
    // As the web keeps plaintextAllowed on the verification record
    // (client.ts plaintextAllowed, keysOf and switchConversation).
    let dir = Dir::new();
    let store = Arc::new(Memory::default());
    let (id, peer) = ("conversation-1", "peer-1");
    let mut vault = Vault::new(locker(&store, &dir).await);
    // Someone never compared here: plaintext as on the web.
    assert!(vault.plain_for(id, peer));
    vault.locker.trust.verify(peer, &code('1')).unwrap();
    assert!(!vault.plain_for(id, peer));
    vault.accept_plain(id, peer).unwrap();
    assert!(vault.plain_for(id, peer));
    let mut vault = Vault::new(locker(&store, &dir).await);
    assert!(vault.plain_for(id, peer));
    // Never in a conversation bound to someone else.
    assert!(!vault.plain_for(id, "peer-2"));
    // Keys read with encryption on take it back, after a restart too.
    let on = json!({"encryption":{"state":"on"}});
    vault.keys_read(id, peer, &on).unwrap();
    assert!(!vault.plain_for(id, peer));
    let mut vault = Vault::new(locker(&store, &dir).await);
    assert!(!vault.plain_for(id, peer));
    // Asking for encryption again takes it back.
    vault.accept_plain(id, peer).unwrap();
    assert!(vault.plain_for(id, peer));
    vault.withdraw_plain(id).unwrap();
    assert!(!vault.plain_for(id, peer));
    assert!(!Vault::new(locker(&store, &dir).await).plain_for(id, peer));
}

// The web fixture's account and conversation, served by a local stand-in.
fn fixture() -> Value {
    serde_json::from_str(include_str!("../../../tests/support/web-epoch.json")).unwrap()
}

fn serve(keys: Value, account: Value) -> (Api, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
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
            let path = headers.split_whitespace().nth(1).unwrap_or("").to_owned();
            log.lock().unwrap().push(path.clone());
            let (status, reply) = if path.ends_with("/encryption/keys") {
                ("200 OK", keys.clone())
            } else if path == "/api/me/encryption" {
                ("200 OK", account.clone())
            } else if path.contains("/encryption/epochs") {
                let current = keys["encryption"]["currentEpochId"].clone();
                (
                    "200 OK",
                    json!({"currentEpochId":current,"epochs":[],"hasMore":false}),
                )
            } else {
                ("404 Not Found", json!({}))
            };
            let reply = reply.to_string();
            let _ = write!(
                stream.into_inner(),
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            );
        }
    });
    let api = Api {
        origin,
        cookie: "mock=only".parse().unwrap(),
        server: "srv".into(),
        client: reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap(),
    };
    (api, seen)
}

fn parties(keys: &Value) -> (String, String, String) {
    (
        keys["self"]["userId"].as_str().unwrap().to_owned(),
        keys["peer"]["userId"].as_str().unwrap().to_owned(),
        keys["conversationId"].as_str().unwrap().to_owned(),
    )
}

#[tokio::test]
async fn a_restarted_vault_unlocks_with_the_kept_key_and_no_code() {
    let f = fixture();
    let keys = f["keys"].clone();
    let (me, peer, id) = parties(&keys);
    let own = &keys["self"]["accountKey"];
    let (_, enc) = backup_keys(f["code"].as_str().unwrap(), &f["params"]).unwrap();
    let payload = account_key(&enc, &f["answer"], own).unwrap().payload;
    let account =
        json!({"accountKey":own,"device":null,"recoveryVersion":2,"backup":{"version":2}});
    let (api, seen) = serve(keys.clone(), account);
    let dir = Dir::new();
    let store = Arc::new(Memory::default());

    // Without a kept key the code is still required.
    let mut vault = Vault::new(Locker::with(store.clone(), dir.path(), ORIGIN, &me).await);
    let result = vault
        .unlock(&api, &me, &id, &peer, "", Purpose::Active)
        .await;
    assert_eq!(result, Err(crate::encryption::NO_KEPT_KEY));
    assert!(vault.active.is_none());

    Locker::with(store.clone(), dir.path(), ORIGIN, &me)
        .await
        .keep(own, &payload)
        .await;
    let mut vault = Vault::new(Locker::with(store.clone(), dir.path(), ORIGIN, &me).await);
    vault
        .unlock(&api, &me, &id, &peer, "", Purpose::Active)
        .await
        .unwrap();
    assert!(vault.active.is_some());
    assert!(!seen.lock().unwrap().iter().any(|p| p.contains("/backup")));

    // Signing out takes the kept key away again.
    vault.forget().await;
    assert!(vault.active.is_none());
    let mut vault = Vault::new(Locker::with(store.clone(), dir.path(), ORIGIN, &me).await);
    let result = vault
        .unlock(&api, &me, &id, &peer, "", Purpose::Active)
        .await;
    assert_eq!(result, Err(crate::encryption::NO_KEPT_KEY));
}

#[tokio::test]
async fn an_empty_code_without_a_kept_key_says_so_and_spends_no_attempt() {
    use crate::social::{Op, Secret, run};
    let f = fixture();
    let keys = f["keys"].clone();
    let (me, peer, id) = parties(&keys);
    let own = &keys["self"]["accountKey"];
    let account =
        json!({"accountKey":own,"device":null,"recoveryVersion":2,"backup":{"version":2}});
    let (api, seen) = serve(keys.clone(), account);
    let dir = Dir::new();
    let store = Arc::new(Memory::default());
    let mut vault = Vault::new(Locker::with(store, dir.path(), ORIGIN, &me).await);
    let op = Op::Unlock(id.clone(), peer.clone(), Secret::new(String::new()));
    let answer = run(&api, op, &mut vault, &me).await;
    assert!(
        matches!(answer, Err(crate::encryption::NO_KEPT_KEY)),
        "{answer:?}"
    );
    assert!(vault.active.is_none());
    assert!(!seen.lock().unwrap().iter().any(|p| p.contains("/backup")));
}

#[tokio::test]
async fn opening_makes_no_epoch_even_when_the_current_one_is_for_other_keys() {
    let f = fixture();
    let keys = f["keys"].clone();
    let (me, peer, id) = parties(&keys);
    let own = &keys["self"]["accountKey"];
    let (_, enc) = backup_keys(f["code"].as_str().unwrap(), &f["params"]).unwrap();
    let payload = account_key(&enc, &f["answer"], own).unwrap().payload;
    let account =
        json!({"accountKey":own,"device":null,"recoveryVersion":2,"backup":{"version":2}});
    // A new epoch goes to the server as a POST without a page query.
    let made = |seen: &Arc<Mutex<Vec<String>>>| {
        seen.lock()
            .unwrap()
            .iter()
            .any(|p| p.ends_with("/encryption/epochs"))
    };
    let dir = Dir::new();
    let store = Arc::new(Memory::default());
    Locker::with(store.clone(), dir.path(), ORIGIN, &me)
        .await
        .keep(own, &payload)
        .await;

    // The current epoch covers today's keys: it is the one to send with.
    let (api, seen) = serve(keys.clone(), account.clone());
    let mut vault = Vault::new(Locker::with(store.clone(), dir.path(), ORIGIN, &me).await);
    assert_eq!(
        vault
            .unlock(&api, &me, &id, &peer, "", Purpose::Active)
            .await,
        Ok(true)
    );
    assert!(!made(&seen) && vault.active.is_some());

    // The person signed in on another device since: the epoch no longer
    // covers every key. Opening still makes none, as on the web; what it
    // carried still reads, and the next send or call makes a new one.
    let mut stale = keys.clone();
    stale["recipients"].as_array_mut().unwrap().push(
        json!({"kind":"device","userId":peer,"keyId":crate::new_message_id(),"algorithm":"x25519"}),
    );
    let (api, seen) = serve(stale, account);
    let mut vault = Vault::new(Locker::with(store, dir.path(), ORIGIN, &me).await);
    assert_eq!(
        vault
            .unlock(&api, &me, &id, &peer, "", Purpose::Active)
            .await,
        Ok(true)
    );
    assert!(!made(&seen) && vault.active.is_none());
    assert!(vault.ready(&id, &peer).is_ok() && vault.safety(&id).is_ok());
    let epoch = vault.reader(&id, &f["message"]).unwrap();
    let message = f["messageId"].as_str().unwrap();
    assert_eq!(
        epoch.decrypt(&peer, message, &f["message"]).unwrap().text,
        "Zażółć 🌌"
    );
}

#[tokio::test]
async fn a_new_peer_key_confirmed_again_opens_without_a_new_epoch() {
    let f = fixture();
    let mut keys = f["keys"].clone();
    let (me, peer, id) = parties(&keys);
    let own = keys["self"]["accountKey"].clone();
    let (_, enc) = backup_keys(f["code"].as_str().unwrap(), &f["params"]).unwrap();
    let payload = account_key(&enc, &f["answer"], &own).unwrap().payload;
    let account =
        json!({"accountKey":own,"device":null,"recoveryVersion":2,"backup":{"version":2}});
    let dir = Dir::new();
    let store = Arc::new(Memory::default());
    let earlier_pin = setup::safety(&keys).unwrap();
    {
        let mut earlier = Locker::with(store.clone(), dir.path(), ORIGIN, &me).await;
        earlier.keep(&own, &payload).await;
        earlier.trust.verify(&peer, &earlier_pin).unwrap();
    }
    // The person made new account keys: the directory names the new key,
    // while the current epoch was made for the one confirmed before.
    let (renewed, _) = identity();
    keys["peer"]["accountKey"] = renewed.clone();
    for r in keys["recipients"].as_array_mut().unwrap() {
        if r["kind"] == "account" && r["userId"] == peer.as_str() {
            r["keyId"] = renewed["keyId"].clone();
        }
    }
    let pin = setup::safety(&keys).unwrap();
    assert_ne!(pin, earlier_pin);
    let (api, seen) = serve(keys, account);
    let mut vault = Vault::new(Locker::with(store, dir.path(), ORIGIN, &me).await);
    // It opens read only, as on the web (client.ts openAccountEpoch): the
    // epoch's envelope carries the key it was made for, whose code was confirmed.
    assert_eq!(
        vault
            .unlock(&api, &me, &id, &peer, "", Purpose::Active)
            .await,
        Ok(false)
    );
    assert!(vault.reader(&id, &f["message"]).is_ok());
    // Confirming the new code is taken as the web takes it, and the next
    // unlock opens for sending instead of refusing the old epoch. The epoch
    // for the new key waits for the next send or call.
    assert_eq!(
        vault.review(&api, &me, &id, &peer, Some(&pin)).await,
        Ok(pin)
    );
    assert_eq!(
        vault
            .unlock(&api, &me, &id, &peer, "", Purpose::Active)
            .await,
        Ok(true)
    );
    assert!(vault.active.is_none() && vault.ready(&id, &peer).is_ok());
    assert!(
        !seen
            .lock()
            .unwrap()
            .iter()
            .any(|p| p.ends_with("/encryption/epochs"))
    );
}

#[tokio::test]
async fn a_confirmed_code_that_no_longer_matches_warns_instead_of_trusting() {
    let f = fixture();
    let keys = f["keys"].clone();
    let (me, peer, id) = parties(&keys);
    let own = &keys["self"]["accountKey"];
    let (_, enc) = backup_keys(f["code"].as_str().unwrap(), &f["params"]).unwrap();
    let payload = account_key(&enc, &f["answer"], own).unwrap().payload;
    let account =
        json!({"accountKey":own,"device":null,"recoveryVersion":2,"backup":{"version":2}});
    let (api, _) = serve(keys.clone(), account);
    let dir = Dir::new();
    let store = Arc::new(Memory::default());
    {
        // The code confirmed earlier belonged to the peer's previous key.
        let mut earlier = Locker::with(store.clone(), dir.path(), ORIGIN, &me).await;
        earlier.keep(own, &payload).await;
        earlier.trust.verify(&peer, &code('9')).unwrap();
    }
    let mut vault = Vault::new(Locker::with(store.clone(), dir.path(), ORIGIN, &me).await);
    for purpose in [Purpose::Active, Purpose::Read] {
        let result = vault.unlock(&api, &me, &id, &peer, "", purpose).await;
        assert!(matches!(result, Err(CHANGED) | Err(LOCKED)), "{result:?}");
        assert!(vault.active.is_none() && vault.reading.is_none());
    }
    assert_eq!(
        vault
            .unlock(&api, &me, &id, &peer, "", Purpose::Active)
            .await,
        Err(CHANGED)
    );
    // Comparing again and confirming the current code restores access.
    let pin = setup::safety(&keys).unwrap();
    assert!(
        vault
            .review(&api, &me, &id, &peer, Some(&code('9')))
            .await
            .is_err()
    );
    assert_eq!(
        vault
            .review(&api, &me, &id, &peer, Some(&pin))
            .await
            .unwrap(),
        pin
    );
    vault
        .unlock(&api, &me, &id, &peer, "", Purpose::Active)
        .await
        .unwrap();
    assert!(vault.active.is_some());
    let restarted = Locker::with(store, dir.path(), ORIGIN, &me).await;
    assert_eq!(restarted.trust.verified[&peer].code, Some(pin));
    assert_eq!(restarted.trust.verified[&peer].previous, vec![code('9')]);
}

#[tokio::test]
async fn codes_said_to_differ_refuse_sends_and_new_calls_until_confirmed() {
    use crate::encryption::Verification;
    let f = fixture();
    let keys = f["keys"].clone();
    let (me, peer, id) = parties(&keys);
    let own = &keys["self"]["accountKey"];
    let (_, enc) = backup_keys(f["code"].as_str().unwrap(), &f["params"]).unwrap();
    let payload = account_key(&enc, &f["answer"], own).unwrap().payload;
    let account =
        json!({"accountKey":own,"device":null,"recoveryVersion":2,"backup":{"version":2}});
    let (api, _) = serve(keys.clone(), account);
    let dir = Dir::new();
    let store = Arc::new(Memory::default());
    let mut locker = Locker::with(store.clone(), dir.path(), ORIGIN, &me).await;
    locker.keep(own, &payload).await;
    let mut vault = Vault::new(locker);
    vault
        .unlock(&api, &me, &id, &peer, "", Purpose::Active)
        .await
        .unwrap();
    assert!(vault.ready(&id, &peer).is_ok());
    assert!(vault.sending(&api, &id, &peer).await.is_ok());
    assert_eq!(vault.verification(&peer), Verification::Unverified);
    let (stops, ends) = (vault.stops.subscribe(), vault.ends.subscribe());
    let transfer = vault.guarded(async { Ok(()) });

    vault.differ(&peer).unwrap();
    assert_eq!(vault.verification(&peer), Verification::Differs);
    assert!(matches!(vault.ready(&id, &peer), Err(CHANGED)));
    // The transfer and a call under way are not stopped, but a new call
    // gets no keys. With no code confirmed before, new messages no longer
    // open, as on the web.
    assert!(vault.active.is_some());
    assert_eq!(transfer.await, Ok(()));
    assert!(!stops.has_changed().unwrap() && !ends.has_changed().unwrap());
    assert!(matches!(
        vault.sending(&api, &id, &peer).await,
        Err(CHANGED)
    ));
    assert!(vault.reader(&id, &f["message"]).is_err());

    // Comparing again and confirming the code lets sends and calls through.
    let pin = setup::safety(&keys).unwrap();
    vault
        .review(&api, &me, &id, &peer, Some(&pin))
        .await
        .unwrap();
    assert!(vault.ready(&id, &peer).is_ok());
    assert!(vault.reader(&id, &f["message"]).is_ok());
    assert!(vault.sending(&api, &id, &peer).await.is_ok());
    assert!(!stops.has_changed().unwrap() && !ends.has_changed().unwrap());
    assert!(matches!(
        vault.verification(&peer),
        Verification::Confirmed { code, .. } if code == pin
    ));
}

#[tokio::test]
async fn past_messages_stay_readable_after_the_codes_differ_and_a_restart() {
    use crate::encryption::Verification;
    let f = fixture();
    let keys = f["keys"].clone();
    let (me, peer, id) = parties(&keys);
    let own = &keys["self"]["accountKey"];
    let (_, enc) = backup_keys(f["code"].as_str().unwrap(), &f["params"]).unwrap();
    let payload = account_key(&enc, &f["answer"], own).unwrap().payload;
    let account =
        json!({"accountKey":own,"device":null,"recoveryVersion":2,"backup":{"version":2}});
    let (api, _) = serve(keys.clone(), account);
    let pin = setup::safety(&keys).unwrap();
    for confirmed_before in [true, false] {
        let dir = Dir::new();
        let store = Arc::new(Memory::default());
        {
            let mut locker = Locker::with(store.clone(), dir.path(), ORIGIN, &me).await;
            locker.keep(own, &payload).await;
            let mut vault = Vault::new(locker);
            if confirmed_before {
                vault
                    .review(&api, &me, &id, &peer, Some(&pin))
                    .await
                    .unwrap();
            }
            vault.differ(&peer).unwrap();
        }
        let mut vault = Vault::new(Locker::with(store.clone(), dir.path(), ORIGIN, &me).await);
        assert_eq!(vault.verification(&peer), Verification::Differs);
        let opened = vault
            .unlock(&api, &me, &id, &peer, "", Purpose::Active)
            .await;
        if !confirmed_before {
            // As the web: with no code confirmed before, no message opens.
            assert_eq!(opened, Err(CHANGED));
            assert!(vault.reader(&id, &f["message"]).is_err());
            continue;
        }
        // Read only, like history: the past message opens under the code
        // confirmed before; sending and calls wait.
        assert_eq!(opened, Ok(false));
        let epoch = vault.reader(&id, &f["message"]).unwrap();
        let message = f["messageId"].as_str().unwrap();
        assert_eq!(
            epoch.decrypt(&peer, message, &f["message"]).unwrap().text,
            "Zażółć 🌌"
        );
        assert!(vault.ready(&id, &peer).is_err() && vault.active.is_none());
        assert!(!vault.plain(&id));
        // Confirming the code again opens the conversation for sending.
        vault
            .review(&api, &me, &id, &peer, Some(&pin))
            .await
            .unwrap();
        assert_eq!(
            vault
                .unlock(&api, &me, &id, &peer, "", Purpose::Active)
                .await,
            Ok(true)
        );
        assert!(vault.ready(&id, &peer).is_ok());
    }
}

#[tokio::test]
async fn a_conversation_stays_bound_to_its_first_peer() {
    let f = fixture();
    let keys = f["keys"].clone();
    let (me, peer, id) = parties(&keys);
    let dir = Dir::new();
    let store = Arc::new(Memory::default());
    let mut locker = Locker::with(store.clone(), dir.path(), ORIGIN, &me).await;
    assert_eq!(locker.trust.bind(&id, "another-peer"), Ok(true));
    let (api, _) = serve(keys.clone(), json!({}));
    let mut vault = Vault::new(locker);
    assert_eq!(
        vault
            .unlock(&api, &me, &id, &peer, "", Purpose::Active)
            .await,
        Err(LOCKED)
    );
    assert_eq!(vault.review(&api, &me, &id, &peer, None).await, Err(LOCKED));
}

// Run on Windows, on macOS and on a Linux desktop session with a Secret
// Service:
// cargo test --locked -p stellarr-client --lib system_keystore_round_trip -- --ignored
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
#[tokio::test]
#[ignore = "uses the system keystore of the signed-in user"]
async fn system_keystore_round_trip() {
    let dir = Dir::new();
    let store = system(&dir.path()).unwrap();
    let item = format!("round-trip-{}", crate::new_message_id());
    assert_eq!(store.load(&item).await, Ok(None));
    store.save(&item, &[9; 32]).await.unwrap();
    let loaded = store.load(&item).await.unwrap().map(|k| k.to_vec());
    assert_eq!(loaded, Some(vec![9; 32]));
    store.delete(&item).await.unwrap();
    assert_eq!(store.load(&item).await, Ok(None));
}
