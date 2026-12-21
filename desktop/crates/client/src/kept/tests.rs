use super::*;
use crate::e2ee::locker::Fault;

const ORIGIN: &str = "https://chat.example.test";
const COOKIE: &str = "stellarr-dev-session=Zq3-kept_session.value";

/// A shelf on a folder of its own, with the keystore it uses.
fn on_disk() -> (Shelf, Arc<Memory>, PathBuf) {
    let dir = std::env::temp_dir().join(format!("stellarr-kept-{}", crate::new_message_id()));
    let store = Arc::new(Memory::default());
    (Shelf::new(store.clone(), Some(dir.clone())), store, dir)
}
fn cookie() -> HeaderValue {
    HeaderValue::from_static(COOKIE)
}
fn item() -> String {
    format!("session-{}", name(ORIGIN))
}
fn file(dir: &Path) -> PathBuf {
    dir.join(format!("{}.session", name(ORIGIN)))
}

#[tokio::test]
async fn a_kept_session_comes_back_sealed_under_its_own_key() {
    let (shelf, store, dir) = on_disk();
    assert!(shelf.keep(SESSION, ORIGIN, &cookie()).await);
    assert!(store.holds(&item()));
    let sealed = std::fs::read(file(&dir)).unwrap();
    let text = String::from_utf8_lossy(&sealed);
    assert!(!text.contains("kept_session") && !text.contains(ORIGIN));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(file(&dir)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let back = shelf.take(SESSION, ORIGIN).await.unwrap();
    assert_eq!(back, cookie());
    assert!(back.is_sensitive());
    // Another instance has nothing kept, and asking leaves this one alone.
    assert!(
        shelf
            .take(SESSION, "https://other.example.test")
            .await
            .is_none()
    );
    assert_eq!(shelf.take(SESSION, ORIGIN).await, Some(cookie()));
    // Keeping again replaces the key with a new one.
    let before = store.load(&item()).await.unwrap().unwrap().to_vec();
    assert!(shelf.keep(SESSION, ORIGIN, &cookie()).await);
    assert_ne!(store.load(&item()).await.unwrap().unwrap().to_vec(), before);
    assert_eq!(shelf.take(SESSION, ORIGIN).await, Some(cookie()));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn forgetting_deletes_the_file_and_its_key() {
    let (shelf, store, dir) = on_disk();
    assert!(shelf.keep(SESSION, ORIGIN, &cookie()).await);
    shelf.forget(SESSION, ORIGIN).await;
    assert!(!file(&dir).exists() && !store.holds(&item()));
    assert!(shelf.take(SESSION, ORIGIN).await.is_none());
    // Kept in memory the same way.
    let memory = Shelf::new(Arc::new(Memory::default()), None);
    assert!(memory.keep(SESSION, ORIGIN, &cookie()).await);
    assert_eq!(memory.take(SESSION, ORIGIN).await, Some(cookie()));
    memory.forget(SESSION, ORIGIN).await;
    assert!(memory.take(SESSION, ORIGIN).await.is_none());
    // With no file a start leaves the keystore alone.
    store.save(&item(), &[7; 32]).await.unwrap();
    assert!(shelf.take(SESSION, ORIGIN).await.is_none());
    assert!(store.holds(&item()));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_damaged_or_foreign_file_is_ignored_and_deleted() {
    for damage in [
        b"not json at all".to_vec(),
        br#"{"iv":"AAAAAAAAAAAAAAAA","ciphertext":"AAAA"}"#.to_vec(),
        Vec::new(),
        vec![b'{'; 20 * 1024],
    ] {
        let (shelf, store, dir) = on_disk();
        assert!(shelf.keep(SESSION, ORIGIN, &cookie()).await);
        std::fs::write(file(&dir), &damage).unwrap();
        assert!(shelf.take(SESSION, ORIGIN).await.is_none());
        assert!(!file(&dir).exists() && !store.holds(&item()));
        let _ = std::fs::remove_dir_all(dir);
    }
    // Sealed for another instance and moved here: it names that instance.
    let (shelf, store, dir) = on_disk();
    assert!(
        shelf
            .keep(SESSION, "https://other.example.test", &cookie())
            .await
    );
    let other = dir.join(format!("{}.session", name("https://other.example.test")));
    std::fs::rename(other, file(&dir)).unwrap();
    let key = store
        .load(&format!("session-{}", name("https://other.example.test")))
        .await
        .unwrap()
        .unwrap();
    store.save(&item(), &key).await.unwrap();
    assert!(shelf.take(SESSION, ORIGIN).await.is_none());
    assert!(!file(&dir).exists());
    // A file whose key is gone opens nothing.
    assert!(shelf.keep(SESSION, ORIGIN, &cookie()).await);
    store.delete(&item()).await.unwrap();
    assert!(shelf.take(SESSION, ORIGIN).await.is_none());
    assert!(!file(&dir).exists());
    // A key of another session opens nothing either.
    assert!(shelf.keep(SESSION, ORIGIN, &cookie()).await);
    store.save(&item(), &[7; 32]).await.unwrap();
    assert!(shelf.take(SESSION, ORIGIN).await.is_none());
    assert!(!file(&dir).exists() && !store.holds(&item()));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_keystore_that_cannot_answer_now_keeps_the_session_for_later() {
    let (shelf, store, dir) = on_disk();
    assert!(shelf.keep(SESSION, ORIGIN, &cookie()).await);
    store.fail(Some(Fault::Locked));
    assert!(shelf.take(SESSION, ORIGIN).await.is_none());
    assert!(file(&dir).exists());
    store.fail(None);
    assert_eq!(shelf.take(SESSION, ORIGIN).await, Some(cookie()));
    // Nor is anything kept while it refuses.
    shelf.forget(SESSION, ORIGIN).await;
    store.fail(Some(Fault::Failed));
    assert!(!shelf.keep(SESSION, ORIGIN, &cookie()).await);
    store.fail(None);
    assert!(!file(&dir).exists() && !store.holds(&item()));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn only_one_plain_cookie_pair_is_kept() {
    let (shelf, store, dir) = on_disk();
    for bad in ["no-pair", "=value", "a=b; Path=/", "a=b,c=d", "a=b c"] {
        let value = HeaderValue::from_str(bad).unwrap();
        assert!(!shelf.keep(SESSION, ORIGIN, &value).await, "{bad}");
        assert!(!file(&dir).exists() && !store.holds(&item()));
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_last_instance_is_an_origin_or_nothing() {
    let dir = std::env::temp_dir().join(format!("stellarr-kept-{}", crate::new_message_id()));
    let path = dir.join("instance.json");
    for (written, read) in [
        (r#"{"origin":"https://chat.example.test"}"#, Some(ORIGIN)),
        (r#"{"origin":"https://chat.example.test/path"}"#, None),
        (r#"{"origin":"http://chat.example.test"}"#, None),
        ("[]", None),
    ] {
        locker::store_file(&path, written.as_bytes()).unwrap();
        assert_eq!(read_instance(&path).as_deref(), read, "{written}");
    }
    let _ = std::fs::remove_dir_all(dir);
}
