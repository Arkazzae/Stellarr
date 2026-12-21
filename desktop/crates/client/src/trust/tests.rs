use super::{fixture::*, *};
use std::time::Duration;
use tokio_rustls::rustls::pki_types::PrivateKeyDer;

fn private(file: Option<PathBuf>) -> Arc<Book> {
    Arc::new(Book::new(file))
}

fn client(book: &Arc<Book>, origin: &str, roots: Arc<RootCertStore>) -> reqwest::Client {
    let (host, name) = host(origin).unwrap();
    let config = configure(book.clone(), origin, host, name, true, roots).unwrap();
    reqwest::Client::builder()
        .use_preconfigured_tls(config)
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap()
}

async fn fetch(client: &reqwest::Client, origin: &str) -> Option<String> {
    let response = client.get(format!("{origin}/")).send().await.ok()?;
    response.text().await.ok()
}

fn refusal(book: &Book, origin: &str) -> Option<Refusal> {
    lock(&book.refused).remove(origin)
}

#[tokio::test]
async fn a_self_signed_server_is_refused_until_trusted_for_that_address() {
    let (certificate, key) = quick_start();
    let seen = fingerprint(&certificate);
    let acceptor = acceptor(certificate, key);
    let origin = https(acceptor.clone()).await;
    let book = private(None);
    assert_eq!(fetch(&client(&book, &origin, roots()), &origin).await, None);
    let refused = refusal(&book, &origin).unwrap();
    assert_eq!(
        refused,
        Refusal {
            origin: origin.clone(),
            host: "127.0.0.1".into(),
            seen,
            pinned: None,
        }
    );

    book.keep(&refused.origin, refused.seen).unwrap();
    let answer = fetch(&client(&book, &origin, roots()), &origin).await;
    assert_eq!(answer.as_deref(), Some("ok"));
    assert_eq!(refusal(&book, &origin), None);

    // The same certificate at another address is asked about anew.
    let other = https(acceptor).await;
    assert_eq!(fetch(&client(&book, &other, roots()), &other).await, None);
    assert_eq!(refusal(&book, &other).unwrap().pinned, None);
}

#[tokio::test]
async fn a_changed_certificate_is_refused_and_named_beside_the_trusted_one() {
    let (before, _) = quick_start();
    let (certificate, key) = quick_start();
    let origin = https(acceptor(certificate.clone(), key)).await;
    let book = private(None);
    book.keep(&origin, fingerprint(&before)).unwrap();
    assert_eq!(fetch(&client(&book, &origin, roots()), &origin).await, None);
    let refused = refusal(&book, &origin).unwrap();
    assert_eq!(refused.seen, fingerprint(&certificate));
    assert_eq!(refused.pinned, Some(fingerprint(&before)));

    // Trusting the new one replaces the pin of this address alone.
    book.keep("https://elsewhere.test", fingerprint(&before))
        .unwrap();
    book.keep(&refused.origin, refused.seen).unwrap();
    let answer = fetch(&client(&book, &origin, roots()), &origin).await;
    assert_eq!(answer.as_deref(), Some("ok"));
    assert_eq!(book.pin(&origin), Some(fingerprint(&certificate)));
    assert_eq!(
        book.pin("https://elsewhere.test"),
        Some(fingerprint(&before))
    );
}

#[test]
fn a_pin_holds_only_for_the_host_of_its_address() {
    let (certificate, _) = quick_start();
    let book = private(None);
    let origin = "https://chat.example.test";
    book.keep(origin, fingerprint(&certificate)).unwrap();
    let (host, name) = host(origin).unwrap();
    let verifier = Pinned {
        book: book.clone(),
        origin: origin.into(),
        host,
        name,
        record: true,
        inner: WebPkiServerVerifier::builder_with_provider(roots(), provider())
            .build()
            .unwrap(),
    };
    let check = |server: &str| {
        let server = ServerName::try_from(server.to_owned()).unwrap();
        verifier.verify_server_cert(&certificate, &[], &server, &[], UnixTime::now())
    };
    assert!(check("chat.example.test").is_ok());
    assert!(check("other.example.test").is_err());
    assert_eq!(refusal(&book, origin), None);
}

#[tokio::test]
async fn an_authority_from_the_system_store_is_trusted_without_asking() {
    let (authority, certificate, key) = issued();
    let origin = https(acceptor(certificate, key)).await;
    let book = private(None);
    let system = Arc::new(store(vec![authority]));
    let answer = fetch(&client(&book, &origin, system), &origin).await;
    assert_eq!(answer.as_deref(), Some("ok"));
    assert_eq!(refusal(&book, &origin), None);
    // Without that authority the same server is refused.
    assert_eq!(fetch(&client(&book, &origin, roots()), &origin).await, None);
    assert!(refusal(&book, &origin).is_some());
}

#[test]
fn pins_outlive_the_app_and_a_damaged_file_asks_again() {
    let dir = std::env::temp_dir().join(format!("stellarr-trust-{}", uuid::Uuid::new_v4()));
    let file = dir.join("stellarr").join("certificates-v1.json");
    let book = private(Some(file.clone()));
    book.keep("https://a.test", [7; 32]).unwrap();
    book.keep("https://b.test:8443", [9; 32]).unwrap();
    let again = private(Some(file.clone()));
    assert_eq!(again.pin("https://a.test"), Some([7; 32]));
    assert_eq!(again.pin("https://b.test:8443"), Some([9; 32]));
    assert_eq!(again.pin("https://c.test"), None);
    fs::write(&file, br#"{"https://a.test":"zz"}"#).unwrap();
    assert_eq!(private(Some(file.clone())).pin("https://a.test"), None);
    fs::write(&file, b"{").unwrap();
    assert_eq!(private(Some(file)).pin("https://b.test:8443"), None);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn fingerprints_read_as_openssl_prints_them() {
    let mut fingerprint = [0; 32];
    fingerprint[0] = 0xab;
    fingerprint[31] = 0x01;
    let text = colon(&fingerprint);
    assert_eq!(text.len(), 95);
    assert!(text.starts_with("AB:00:") && text.ends_with(":00:01"));
}

#[tokio::test]
async fn the_hub_is_held_to_the_same_trust() {
    let (certificate, key) = quick_start();
    let origin = hub(acceptor(certificate.clone(), key)).await;
    let api = crate::http::Api {
        origin: origin.clone(),
        cookie: "session=fixture".parse().unwrap(),
        server: "server".into(),
        client: reqwest::Client::new(),
    };
    forget(&origin);
    assert_eq!(crate::socket::open(&api).await.err(), Some(REFUSED));
    assert!(matches!(
        ending(&origin, REFUSED),
        Event::Certificate(Refusal { pinned: None, .. })
    ));
    pin(&origin, &certificate);
    assert!(crate::socket::open(&api).await.is_ok());
    assert!(!refused(&origin));
}

/// A recording server on a thread of its own, for clients that run their
/// own runtime.
fn serving(
    certificate: CertificateDer<'static>,
    key: PrivateKeyDer<'static>,
) -> (String, Arc<Mutex<Vec<String>>>) {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            tx.send(recording(acceptor(certificate, key)).await)
                .unwrap();
            std::future::pending::<()>().await
        })
    });
    rx.recv().unwrap()
}

fn connect(origin: &str, access: crate::Access) -> crate::Client {
    let credentials = crate::Credentials {
        origin: origin.to_owned(),
        username: String::new(),
        password: String::new(),
        server_id: None,
        cache_dir: None,
    };
    crate::Client::connect(credentials, access, || {}).unwrap()
}

/// The certificate a session ended on.
fn refused_by(client: &crate::Client) -> Refusal {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        assert!(std::time::Instant::now() < deadline, "no answer");
        match client.try_recv() {
            Some(Event::Certificate(refused)) => return refused,
            Some(Event::Ended(error)) => panic!("ended: {error}"),
            Some(_) => {}
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(future)
}

#[test]
fn signing_in_to_a_self_signed_server_names_its_certificate() {
    let (certificate, key) = quick_start();
    let seen = fingerprint(&certificate);
    let (origin, _) = serving(certificate, key);
    let refused = refused_by(&connect(&origin, crate::Access::Probe));
    assert_eq!((refused.origin, refused.seen), (origin, seen));
}

#[test]
fn a_session_kept_on_this_device_outlasts_a_changed_certificate() {
    let (before, _) = quick_start();
    let (renewed, key) = quick_start();
    let (origin, requests) = serving(renewed.clone(), key);
    pin(&origin, &before);
    // An earlier run signed in with "keep me signed in".
    let cookie: reqwest::header::HeaderValue = "session=kept-on-this-device".parse().unwrap();
    let earlier = crate::http::Api {
        origin: origin.clone(),
        cookie: cookie.clone(),
        server: String::new(),
        client: reqwest::Client::new(),
    };
    block_on(crate::kept::signed_in(&earlier, true));
    // This run opens with it and meets the renewed certificate: the card
    // names both, and the session is neither sent nor deleted.
    let refused = refused_by(&connect(&origin, crate::Access::Restore));
    assert_eq!(
        (&*refused.origin, refused.seen, refused.pinned),
        (&*origin, fingerprint(&renewed), Some(fingerprint(&before)))
    );
    assert!(requests.lock().unwrap().is_empty());
    assert_eq!(block_on(crate::kept::take(&origin)), Some(cookie));
    // Trusting the renewed certificate opens the same session.
    trust(&refused).unwrap();
    let _again = connect(&origin, crate::Access::Restore);
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !requests.lock().unwrap().iter().any(|request| {
        request.starts_with("GET /api/bootstrap ") && request.contains("kept-on-this-device")
    }) {
        assert!(
            std::time::Instant::now() < deadline,
            "the kept session was not sent"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}
