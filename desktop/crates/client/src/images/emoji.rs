//! One catalog per authenticated worker. Fetch independently of message
//! contents, so private drafts and concealed text cannot influence requests.
use super::*;
use crate::http::valid_id;
use std::{collections::HashMap, sync::Arc};
use tokio::sync::watch;

pub type Catalog = HashMap<String, Arc<Icon>>;
#[derive(Debug)]
pub struct Icon {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    serial: u64,
}
impl Icon {
    /// An icon told apart from every other one made while the program
    /// runs, so a copy kept of its pixels stays its own.
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Self {
        static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let serial = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Self {
            width,
            height,
            pixels,
            serial,
        }
    }
    pub fn serial(&self) -> u64 {
        self.serial
    }
}
#[derive(serde::Deserialize)]
struct Entry {
    id: String,
    shortcode: String,
    glyph: String,
}
impl Entry {
    fn code(&self, server: &str) -> Option<&str> {
        let code = self.shortcode.strip_prefix(':')?.strip_suffix(':')?;
        (valid_id(server)
            && valid_id(&self.id)
            && self.glyph == format!("/api/emoji/{}/image?serverId={server}", self.id)
            && (2..=64).contains(&code.len())
            && code
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')))
        .then_some(code)
    }
}

const FILE_LIMIT: usize = 512 * 1024;
const BUDGET: usize = 4 * 1024 * 1024;
async fn load_icon(api: &Api, path: &str, remaining: &mut usize) -> Option<Arc<Icon>> {
    // Reserve the entire file limit. Failed and interrupted transfers do
    // not refund their reservation, even when no data reached the decoder.
    *remaining = remaining.checked_sub(FILE_LIMIT)?;
    let data = download(api, path, FILE_LIMIT).await?;
    *remaining += FILE_LIMIT - data.len();
    tokio::task::spawn_blocking(move || decode(data, 48).map(Arc::new))
        .await
        .ok()?
}
/// An emoji's picture, at most `side` pixels wide and high.
pub(crate) fn decode(data: Vec<u8>, side: u32) -> Option<Icon> {
    let mut reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(24 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?.thumbnail(side, side).into_rgba8();
    Some(Icon::new(image.width(), image.height(), image.into_raw()))
}

async fn refresh(api: &Api, cache: &mut Catalog, out: &Output) {
    let list: Vec<Entry> = download(api, "/api/emoji", 128 * 1024)
        .await
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_default();
    let mut entries = HashMap::new();
    let mut pending = Vec::new();
    for entry in list.iter().take(256) {
        let Some(code) = entry.code(&api.server) else {
            continue;
        };
        if let Some(icon) = cache.get(&entry.id) {
            entries.insert(code.to_owned(), icon.clone());
        } else if pending.len() < 64 {
            pending.push((entry, code));
        }
    }
    if !cache.is_empty() {
        out.emit(Event::EmojiImages(entries.clone())).await;
        cache.retain(|_, icon| entries.values().any(|other| Arc::ptr_eq(icon, other)));
    }
    // One request and decoder at a time. Publish progressively without
    // triggering a transcript reflow for every single image.
    let mut remaining = BUDGET;
    for batch in pending.chunks(16) {
        let before = entries.len();
        for &(entry, code) in batch {
            if let Some(icon) = load_icon(api, &entry.glyph, &mut remaining).await {
                cache.insert(entry.id.clone(), icon.clone());
                entries.insert(code.to_owned(), icon);
            }
        }
        if entries.len() != before {
            out.emit(Event::EmojiImages(entries.clone())).await;
        }
    }
}
pub(crate) async fn serve(api: Arc<Api>, mut updates: watch::Receiver<()>, out: &Output) {
    let mut cache = Catalog::new();
    loop {
        tokio::select! {
            _=refresh(&api,&mut cache,out)=>if updates.changed().await.is_err(){return},
            changed=updates.changed()=>if changed.is_err(){return},
        }
    }
}

#[test]
fn only_canonical_server_emoji() {
    let mut e = Entry {
        id: "e-1".into(),
        shortcode: ":cat_1:".into(),
        glyph: "/api/emoji/e-1/image?serverId=s".into(),
    };
    assert_eq!(e.code("s"), Some("cat_1"));
    assert!(e.code("other").is_none());
    for path in [
        "https://other.invalid/img",
        "/assets/x",
        "/api/emoji/e-2/image?serverId=s",
    ] {
        e.glyph = path.into();
        assert!(e.code("s").is_none());
    }
}

#[tokio::test]
async fn empty_reconnect_discards_previous_icons_and_exhausted_budget_skips_fetch() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let api = Api {
        origin: format!("http://{}", listener.local_addr().unwrap()),
        cookie: "session=test".parse().unwrap(),
        server: "srv".into(),
        client: reqwest::Client::builder().no_proxy().build().unwrap(),
    };
    let worker = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut bytes = Vec::new();
        while !bytes.ends_with(b"\r\n\r\n") {
            let mut buf = [0; 512];
            let n = socket.read(&mut buf).unwrap();
            assert!(n > 0);
            bytes.extend_from_slice(&buf[..n]);
        }
        let request = String::from_utf8(bytes).unwrap().to_lowercase();
        assert!(request.starts_with("get /api/emoji http/1.1"));
        assert!(request.contains("cookie: session=test"));
        assert!(request.contains("x-stellarr-server: srv"));
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n[]")
            .unwrap();
    });
    let mut remaining = FILE_LIMIT - 1;
    assert!(
        load_icon(&api, "/should-not-fetch", &mut remaining)
            .await
            .is_none()
    );
    let (events, mut rx) = mpsc::channel(1);
    let out = Output {
        events,
        wake: Box::new(|| {}),
    };
    let mut cache = Catalog::from([("old".into(), Arc::new(Icon::new(1, 1, vec![0; 4])))]);
    refresh(&api, &mut cache, &out).await;
    worker.join().unwrap();
    assert!(cache.is_empty());
    assert!(matches!(rx.try_recv(),Ok(Event::EmojiImages(icons)) if icons.is_empty()));
}
