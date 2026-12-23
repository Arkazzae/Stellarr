//! Files of private messages that go up ahead of their message.
use super::*;
use crate::chat_ops::uploads::{Source, Waiting};
use crate::social::{self, Op, Upload, View, attach::Uploads};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::Duration;

const WORDS: &[u8] = b"bardzo tajna trasa";

struct Place {
    keys: Value,
    me: String,
    peer: String,
    id: String,
    /// Whether the server says that the conversation is encrypted.
    on: Arc<AtomicBool>,
}
impl Place {
    fn new() -> (Self, Value) {
        let f: Value =
            serde_json::from_str(include_str!("../../tests/support/web-epoch.json")).unwrap();
        let keys = f["keys"].clone();
        let word = |v: &Value, name| field(v, name).unwrap().to_owned();
        let place = Self {
            me: word(&keys["self"], "userId"),
            peer: word(&keys["peer"], "userId"),
            id: word(&keys, "conversationId"),
            on: Arc::default(),
            keys,
        };
        (place, f)
    }
    fn both(&self) -> [String; 2] {
        [self.id.clone(), self.peer.clone()]
    }
    /// The conversation open for sending under its keys.
    fn open(&self, f: &Value, vault: &mut Vault) {
        let (_, enc) = backup_keys(f["code"].as_str().unwrap(), &f["params"]).unwrap();
        let own = &self.keys["self"]["accountKey"];
        let private = account_key(&enc, &f["answer"], own).unwrap();
        let epoch = Epoch::load(
            &private.active,
            self.keys.clone(),
            &self.me,
            &self.peer,
            &self.id,
        );
        vault.open_with(epoch.unwrap());
        vault.protect(&self.id);
    }
    /// The server: gives each request's path and body, and answers it, or
    /// leaves an upload hanging while `hangs`.
    fn serve(&self, hangs: bool) -> (Arc<Api>, mpsc::Receiver<(String, Vec<u8>)>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api = Arc::new(Api {
            origin: format!("http://{}", listener.local_addr().unwrap()),
            cookie: "mock=only".parse().unwrap(),
            server: "srv".into(),
            client: reqwest::Client::builder()
                .timeout(Duration::from_secs(5))
                .build()
                .unwrap(),
        });
        let (told, asked) = mpsc::channel();
        let (keys, me, [id, peer]) = (self.keys.clone(), self.me.clone(), self.both());
        let on = self.on.clone();
        let sealed: Mutex<Vec<Vec<u8>>> = Mutex::default();
        // Each on a thread of its own: one may wait for the rest of a file.
        let answer = Arc::new(move |stream: std::net::TcpStream| {
            let mut stream = BufReader::new(stream);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                if stream.read_line(&mut headers).unwrap_or(0) == 0 {
                    break;
                }
            }
            let lower = headers.to_lowercase();
            let mut lines = lower.lines();
            let len = lines.find_map(|l| l.strip_prefix("content-length: "));
            let mut body = vec![0; len.map_or(0, |n| n.parse().unwrap())];
            let whole = stream.read_exact(&mut body).is_ok();
            let path = headers.split_whitespace().nth(1).map(str::to_owned);
            let Some(path) = path.filter(|_| whole) else {
                return;
            };
            let upload = path.starts_with("/api/uploads/");
            let reply = match &*path {
                "/api/social" => json!({
                    "requests": [], "friends": [], "blocked": [],
                    "conversations": [{
                        "id": id, "unread": 0,
                        "encryption": match on.load(Ordering::Relaxed) {
                            true => json!({ "state": "on", "enabledAt": "now" }),
                            false => json!({ "state": "off" }),
                        },
                        "peer": { "id": peer, "username": "other", "displayName": "Peer" },
                    }],
                }),
                "/api/uploads/images" => json!({
                    "id": "plain-1", "size": WORDS.len(),
                    "name": "trasa.txt", "contentType": "text/plain",
                }),
                "/api/uploads/encrypted" => {
                    let mut sealed = sealed.lock().unwrap();
                    sealed.push(file_in(&body).to_vec());
                    let size = sealed.last().unwrap().len();
                    json!({ "id": format!("sealed-{}", sealed.len()), "size": size })
                }
                p if p.starts_with("/assets/sealed-") => {
                    let n: usize = p["/assets/sealed-".len()..].parse().unwrap();
                    let data = sealed.lock().unwrap()[n - 1].clone();
                    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}", data.len());
                    let mut stream = stream.into_inner();
                    write!(stream, "{head}\r\nConnection: close\r\n\r\n").unwrap();
                    stream.write_all(&data).unwrap();
                    return;
                }
                p if p.ends_with("/encryption/keys") => keys.clone(),
                p if p.ends_with("/messages") => {
                    let posted: Value = serde_json::from_slice(&body).unwrap();
                    let files = posted["attachmentIds"].as_array().unwrap().iter();
                    json!({
                        "channelId": id, "id": posted["clientMessageId"],
                        "author": { "id": me, "displayName": "Me", "username": "me" },
                        "content": posted["content"].as_str().unwrap_or(""),
                        "encrypted": posted["encrypted"],
                        "attachments": files.map(|id| json!({ "id": id })).collect::<Vec<_>>(),
                        "createdAt": "2026-01-01T00:00:00Z",
                    })
                }
                _ => panic!("unexpected path {path}"),
            }
            .to_string();
            if told.send((path, body)).is_err() {
                return;
            }
            if upload && hangs {
                // Until the client has had enough.
                let _ = stream.read(&mut [0]);
                return;
            }
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}", reply.len());
            write!(
                stream.into_inner(),
                "{head}\r\nConnection: close\r\n\r\n{reply}"
            )
            .unwrap();
        });
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let answer = answer.clone();
                std::thread::spawn(move || answer(stream));
            }
        });
        (api, asked)
    }
}
fn file() -> Waiting {
    Source::Bytes {
        name: "trasa.txt".into(),
        data: WORDS.to_vec().into(),
    }
    .into()
}
/// The bytes of the one file in a form.
fn file_in(form: &[u8]) -> &[u8] {
    let at = |words: &[u8]| form.windows(words.len()).position(|w| w == words);
    let line = at(b"\r\n").unwrap();
    // The last line has the boundary once more, with two dashes after it.
    &form[at(b"\r\n\r\n").unwrap() + 4..form.len() - line - 6]
}
fn has(body: &[u8], words: &[u8]) -> bool {
    body.windows(words.len()).any(|w| w == words)
}
/// What the next finished upload leaves with `vault`.
async fn done(uploads: &mut Uploads, vault: &mut Vault) -> Upload {
    match uploads.finished().await.unwrap().keep(vault) {
        View::Upload(_, how) => how,
        other => panic!("{other:?}"),
    }
}

/// Drives `work` until the server is asked for `path`, however long a busy
/// machine takes over it, and then sees that the work waits there. Gives all
/// that was asked for.
async fn waits_at(
    path: &str,
    asked: &mpsc::Receiver<(String, Vec<u8>)>,
    work: impl Future,
) -> Vec<String> {
    let mut paths = Vec::<String>::new();
    let there = async {
        while !paths.iter().any(|asked| asked == path) {
            tokio::time::sleep(Duration::from_millis(5)).await;
            paths.extend(asked.try_iter().map(|(path, _)| path));
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        paths.extend(asked.try_iter().map(|(path, _)| path));
    };
    tokio::select! {
        biased;
        _ = work => panic!("ended without waiting at {path}"),
        came = tokio::time::timeout(Duration::from_secs(20), there) => {
            came.unwrap_or_else(|_| panic!("never asked for {path}"))
        }
    }
    paths
}

#[tokio::test]
async fn a_file_leaves_an_encrypted_conversation_only_sealed_and_only_once() {
    let (place, f) = Place::new();
    let (api, asked) = place.serve(false);
    let (mut vault, mut uploads) = (Vault::default(), Uploads::default());
    place.open(&f, &mut vault);
    let file = file();
    // As it is, it never leaves.
    let start = |vault: &Vault, uploads: &mut Uploads, sealed| {
        uploads.start(api.clone(), vault, place.both(), file.clone(), sealed)
    };
    assert_eq!(start(&vault, &mut uploads, false), Some(Upload::Failed));
    assert!(!uploads.busy() && asked.try_recv().is_err());
    assert_eq!(start(&vault, &mut uploads, true), None);
    // Asked again on its way, it goes up once.
    assert_eq!(start(&vault, &mut uploads, true), None);
    let ready = Upload::Ready(WORDS.len() as u64);
    assert_eq!(done(&mut uploads, &mut vault).await, ready);
    assert_eq!(start(&vault, &mut uploads, true), Some(ready));
    let (path, body) = asked.try_recv().unwrap();
    assert_eq!(path, "/api/uploads/encrypted");
    assert!(!has(&body, WORDS) && !has(&body, b"trasa"));
    assert!(asked.try_recv().is_err());
    let op = Op::Sealed {
        conversation: place.id.clone(),
        peer: place.peer.clone(),
        text: "hej".into(),
        key: crate::new_message_id(),
        files: vec![file.clone()],
    };
    let post = social::transfer(api.clone(), op, &vault).unwrap();
    let post = post.await.unwrap();
    let sent = post.send(&api, &mut vault, &place.me).await;
    assert!(matches!(sent, Ok(View::Sent(_))), "{sent:?}");
    // The message took the file that was up, and nothing keeps its key.
    let rest: Vec<_> = asked.try_iter().collect();
    assert!(rest.iter().all(|(path, _)| !path.contains("/uploads/")));
    let (_, message) = rest.last().unwrap();
    let message: Value = serde_json::from_slice(message).unwrap();
    assert_eq!(message["attachmentIds"], json!(["sealed-1"]));
    assert!(!message.to_string().contains("trasa"));
    assert!(vault.uploaded.is_empty());
}

/// What the web calls a file's `preview`: its own upload, its own key.
#[tokio::test]
async fn a_photo_takes_a_smaller_copy_along_sealed_like_itself() {
    let mut photo = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut photo, 95)
        .encode_image(&image::RgbImage::from_fn(1800, 1200, |x, y| {
            image::Rgb([(x / 8) as u8, (y / 5) as u8, (x ^ y) as u8])
        }))
        .unwrap();
    let (place, f) = Place::new();
    let (api, asked) = place.serve(false);
    let (mut vault, mut uploads) = (Vault::default(), Uploads::default());
    place.open(&f, &mut vault);
    let file: Waiting = Source::Bytes {
        name: "trasa.jpg".into(),
        data: photo.clone().into(),
    }
    .into();
    uploads.start(api.clone(), &vault, place.both(), file.clone(), true);
    let ready = Upload::Ready(photo.len() as u64);
    assert_eq!(done(&mut uploads, &mut vault).await, ready);
    let op = Op::Sealed {
        conversation: place.id.clone(),
        peer: place.peer.clone(),
        text: String::new(),
        key: crate::new_message_id(),
        files: vec![file],
    };
    let post = social::transfer(api.clone(), op, &vault).unwrap();
    let post = post.await.unwrap();
    let Ok(View::Sent(message)) = post.send(&api, &mut vault, &place.me).await else {
        panic!("not sent")
    };
    // The server gets two sealed files and the ids of both. What a photo
    // starts with and what it is called are in nothing it is sent.
    let told: Vec<_> = asked.try_iter().collect();
    let up = |(path, _): &&(String, Vec<u8>)| path == "/api/uploads/encrypted";
    assert_eq!(told.iter().filter(up).count(), 2);
    for words in [&photo[..11], b"trasa"] {
        assert!(!told.iter().any(|(_, body)| has(body, words)));
    }
    let posted: Value = serde_json::from_slice(&told.last().unwrap().1).unwrap();
    assert_eq!(posted["attachmentIds"], json!(["sealed-1", "sealed-2"]));
    // Whoever has the message's key opens both, each under a key of its own.
    let shown = message.private_files().next().unwrap();
    assert_eq!((shown.width, shown.height), (Some(1800), Some(1200)));
    assert_eq!(shown.preview_url.as_deref(), Some("sealed:sealed-2"));
    assert!(crate::images::placeholder::decode(&shown.placeholder.unwrap()).is_some());
    let own = vault.shelf.open(&api, "sealed-1", u64::MAX).await.unwrap();
    assert!(*own == photo);
    let copy = vault.shelf.open(&api, "sealed-2", u64::MAX).await.unwrap();
    let copy = image::load_from_memory(&copy).unwrap();
    assert_eq!((copy.width(), copy.height()), (1280, 853));
}

#[tokio::test]
async fn a_plain_file_is_let_go_when_its_conversation_becomes_encrypted() {
    let (place, _) = Place::new();
    let (api, asked) = place.serve(false);
    let (mut vault, mut uploads) = (Vault::default(), Uploads::default());
    let file = file();
    let both = || place.both();
    let started = uploads.start(api.clone(), &vault, both(), file.clone(), true);
    assert_eq!(started, Some(Upload::Failed), "no keys are open");
    let started = uploads.start(api.clone(), &vault, both(), file.clone(), false);
    assert_eq!(started, None);
    let ready = Upload::Ready(WORDS.len() as u64);
    assert_eq!(done(&mut uploads, &mut vault).await, ready);
    // The conversation is read first, and only then the file goes.
    let paths: Vec<_> = asked.try_iter().map(|(path, _)| path).collect();
    assert_eq!(paths, ["/api/social", "/api/uploads/images"]);
    let load = vault.plain_load(&place.id, vec![file.clone()]);
    assert!(matches!(&load[..], [Ok(id)] if id == "plain-1"));
    vault.protect(&place.id);
    let load = vault.plain_load(&place.id, vec![file.clone()]);
    assert!(matches!(&load[..], [Err(_)]) && vault.uploaded.is_empty());
    let started = uploads.start(api.clone(), &vault, both(), file, false);
    assert_eq!(started, Some(Upload::Failed));
    assert!(asked.try_recv().is_err());
}

#[tokio::test]
async fn an_upload_ends_with_the_keys_or_the_plainness_it_began_under() {
    for sealed in [true, false] {
        let (place, f) = Place::new();
        let (api, asked) = place.serve(true);
        let (mut vault, mut uploads) = (Vault::default(), Uploads::default());
        if sealed {
            place.open(&f, &mut vault);
        }
        let started = uploads.start(api, &vault, place.both(), file(), sealed);
        assert_eq!(started, None);
        // The server has the bytes and says nothing.
        let path = match sealed {
            true => "/api/uploads/encrypted",
            false => "/api/uploads/images",
        };
        waits_at(path, &asked, uploads.finished()).await;
        if sealed {
            vault.lock();
        } else {
            vault.protect(&place.id);
        }
        let ended = tokio::time::timeout(Duration::from_secs(2), done(&mut uploads, &mut vault));
        assert_eq!(ended.await.unwrap(), Upload::Failed);
        assert!(vault.uploaded.is_empty());
    }
}

/// A lost connection alone ends none. A sealed file goes on at once, and one
/// that goes as it is once the server says again that it may.
#[tokio::test]
async fn an_upload_goes_on_over_a_lost_connection() {
    for (sealed, on) in [(true, false), (false, false), (false, true)] {
        let (place, f) = Place::new();
        let (api, asked) = place.serve(false);
        let (mut vault, mut uploads) = (Vault::default(), Uploads::default());
        if sealed {
            place.open(&f, &mut vault);
        }
        let file = file();
        let started = uploads.start(api, &vault, place.both(), file.clone(), sealed);
        assert_eq!(started, None);
        vault.away();
        if !sealed {
            let paths = waits_at("/api/social", &asked, uploads.finished()).await;
            assert_eq!(uploads.progress().count(), 0, "a byte left");
            assert_eq!(paths, ["/api/social"]);
            // The other person accepted a request that this device missed.
            place.on.store(on, Ordering::Relaxed);
            vault.back();
        }
        let ended = done(&mut uploads, &mut vault).await;
        let up = asked
            .try_iter()
            .any(|(path, _)| path.starts_with("/api/uploads/"));
        if on {
            assert_eq!((ended, up), (Upload::Failed, false));
            assert!(!vault.plain(&place.id));
        } else {
            assert_eq!((ended, up), (Upload::Ready(WORDS.len() as u64), true));
            assert!(vault.uploaded.contains_key(&file.id));
        }
    }
}

/// The bytes were up, but the keys went before the vault had the file.
#[tokio::test]
async fn a_file_that_arrives_after_a_lock_is_not_kept() {
    let (place, f) = Place::new();
    let (api, _asked) = place.serve(false);
    let (mut vault, mut uploads) = (Vault::default(), Uploads::default());
    place.open(&f, &mut vault);
    let waiting = file();
    uploads.start(api, &vault, place.both(), waiting.clone(), true);
    let finished = uploads.finished().await.unwrap();
    vault.lock();
    assert!(
        matches!(finished.keep(&mut vault), View::Upload(id, Upload::Failed) if id == waiting.id)
    );
    assert!(vault.uploaded.is_empty());
}

/// Files that go up with their message, or for one to go later, stop the
/// moment the other person accepts a request, and the message stays here.
#[tokio::test]
async fn files_on_their_way_with_a_message_stop_when_encryption_goes_on() {
    for later in [true, false] {
        let (place, _) = Place::new();
        let (api, asked) = place.serve(true);
        let mut vault = Vault::default();
        let [conversation, peer] = place.both();
        let op = if later {
            let plan = social::Plan {
                content: "jawne".into(),
                at: crate::chat_ops::agenda::utc_after(120),
                files: vec![file()],
            };
            Op::Plan(conversation, peer, plan)
        } else {
            Op::SendFile {
                conversation,
                peer,
                text: "jawne".into(),
                key: crate::new_message_id(),
                files: vec![file()],
            }
        };
        let mut job = social::transfer(api.clone(), op, &vault).unwrap();
        // The server has the bytes and says nothing.
        waits_at("/api/uploads/images", &asked, &mut job).await;
        let on = json!({"conversationId":place.id,"encryption":{"state":"on","enabledAt":"now"}});
        let view = vault.changed(&api, "DirectEncryptionChanged", &on).await;
        assert!(matches!(view, Some(View::Toggled(..))));
        let ended = tokio::time::timeout(Duration::from_secs(2), job)
            .await
            .unwrap();
        assert!(matches!(ended, Err(crate::encryption::SEND_FAILED)));
        assert!(asked.try_recv().is_err());
    }
}
