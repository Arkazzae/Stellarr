//! One cancellable request per foreground scene. The session cookie stays
//! on Stellarr. External requests use a separate, redirect-free client.
use crate::{
    Event, Output,
    http::Api,
    images::{Picture, gallery},
    language::Locale,
};
use reqwest::{Client, RequestBuilder};
use serde_json::Value;
use std::time::Duration;
use tokio::sync::watch;
use url::Url;

#[derive(Clone, Debug)]
pub struct Provider {
    pub name: String,
    pub credit: String,
    pub attribution: Option<String>,
    pub template: Option<String>,
}
#[derive(Clone, Debug)]
pub struct Item {
    pub id: String,
    pub page: String,
    /// What it shows, empty when nobody said.
    pub alt: String,
    pub creator: String,
    /// Where the GIF itself is: an address of the provider's media host, or
    /// a path on the instance.
    pub full: String,
    preview: String,
    still: Option<String>,
}
#[derive(Debug)]
pub struct Page {
    pub items: Vec<Item>,
    pub next: Option<u32>,
}
/// A GIF as it came, and what the provider says of it.
#[derive(Debug)]
pub struct Media {
    pub picture: Picture,
    pub item: Item,
}
#[derive(Debug)]
pub enum Update {
    Ready(Provider, Handle, bool),
    /// The instance has no GIF provider, or would not say.
    Off,
    Results(u64, Option<Page>),
    Media(u64, Option<Media>),
    Privacy(Option<bool>),
}
#[derive(Clone, Debug)]
pub struct Handle(watch::Sender<Option<(u64, Request)>>);
#[derive(Clone, Debug)]
pub enum Request {
    Privacy(bool),
    Search(String, Locale, u32),
    Preview(Item, bool),
    Full(String, bool),
    /// The member explicitly chose to load this one GIF.
    ShowOnce(String, bool),
}
impl Handle {
    pub fn send(&self, id: u64, req: Request) {
        self.0.send_replace(Some((id, req)));
    }
    pub fn cancel(&self) {
        self.0.send_replace(None);
    }
}
fn https(raw: &str) -> Option<Url> {
    if raw.len() > 2048
        || raw.contains(['\\', '<', '>', '|'])
        || raw.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let u = Url::parse(raw).ok()?;
    (u.scheme() == "https"
        && u.username().is_empty()
        && u.password().is_none()
        && u.port().is_none())
    .then_some(u)
}
pub(crate) fn valid(id: &str, custom: bool) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || custom && matches!(b, b'_' | b'-'))
}
impl Provider {
    pub fn id<'a>(&self, page: &'a str) -> Option<&'a str> {
        let Some(t) = &self.template else {
            return giphy(page);
        };
        let (a, b) = t.split_once("{id}")?;
        let id = page.strip_prefix(a)?.strip_suffix(b)?;
        valid(id, true).then_some(id)
    }
}
/// The GIF whose page on GIPHY `page` is.
pub fn giphy(page: &str) -> Option<&str> {
    let url = https(page)?;
    if !matches!(url.host_str()?, "giphy.com" | "www.giphy.com") {
        return None;
    }
    let slug = page
        .strip_prefix("https://")?
        .split_once('/')?
        .1
        .strip_prefix("gifs/")?
        .split(['?', '#'])
        .next()?
        .trim_end_matches('/');
    if slug.contains('/') {
        return None;
    }
    let id = slug.rsplit('-').next()?;
    valid(id, false).then_some(id)
}
/// Whether `path` is a custom provider's GIF on the instance.
pub(crate) fn hosted(path: &str) -> bool {
    path.strip_prefix("/api/gifs/")
        .and_then(|rest| rest.strip_suffix("/full"))
        .is_some_and(|id| valid(id, true))
}
/// The client that reaches GIPHY: no cookies, no referrer, no redirect.
fn outside() -> Option<Client> {
    Client::builder()
        .referer(false)
        .redirect(reqwest::redirect::Policy::none())
        .https_only(true)
        .build()
        .ok()
}
/// A GIF's file from GIPHY's media hosts, for saving and copying it.
pub(crate) async fn file(address: &str) -> Option<Vec<u8>> {
    let url = https(address).filter(media_host)?;
    bytes(outside()?.get(url), gallery::MAX_FILE).await
}
struct Catalog {
    provider: Provider,
    external: Option<(Client, String)>,
}
fn text<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v[k].as_str().map(str::trim).filter(|s| !s.is_empty())
}
fn media(images: &Value, keys: &[&str]) -> Option<String> {
    rendition(images, keys).map(|(url, ..)| url)
}
/// The first of `keys` GIPHY serves from its media hosts: its address, and
/// its size, at least 1×1 when GIPHY does not say.
pub(crate) fn rendition(images: &Value, keys: &[&str]) -> Option<(String, u32, u32)> {
    keys.iter().find_map(|k| {
        let (entry, field) = match *k {
            "fixed_width_webp" => (&images["fixed_width"], "webp"),
            k => (&images[k], "url"),
        };
        let raw = text(entry, field)?;
        let url = https(raw)?;
        // GIPHY sends sizes as strings of digits.
        let size = |v: &Value| {
            let n: Option<u64> = match v {
                Value::Number(n) => n.as_u64(),
                Value::String(s) if s.bytes().all(|b| b.is_ascii_digit()) => s.parse().ok(),
                _ => None,
            };
            n.map_or(1, |n| n.clamp(1, 100_000) as u32)
        };
        media_host(&url).then(|| {
            (
                raw.to_owned(),
                size(&entry["width"]),
                size(&entry["height"]),
            )
        })
    })
}
/// GIPHY's media hosts, the only places a GIF's bytes come from.
pub(crate) fn media_host(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(
            url.host_str(),
            Some(
                "media.giphy.com"
                    | "media0.giphy.com"
                    | "media1.giphy.com"
                    | "media2.giphy.com"
                    | "media3.giphy.com"
                    | "media4.giphy.com"
                    | "i.giphy.com"
            )
        )
}
async fn bytes(req: RequestBuilder, max: usize) -> Option<Vec<u8>> {
    let mut r = req.timeout(Duration::from_secs(12)).send().await.ok()?;
    if !r.status().is_success() || r.content_length().is_some_and(|n| n > max as u64) {
        return None;
    }
    let mut data = vec![];
    while let Some(c) = r.chunk().await.ok()? {
        if data.len() + c.len() > max {
            return None;
        }
        data.extend_from_slice(&c)
    }
    Some(data)
}
async fn json(req: RequestBuilder) -> Option<Value> {
    serde_json::from_slice(&bytes(req, 1024 * 1024).await?).ok()
}
fn local(api: &Api, path: &str) -> RequestBuilder {
    api.session(api.client.get(format!("{}{path}", api.origin)))
}
async fn allowed(api: &Api) -> bool {
    giphy_on(api).await == Some(true)
}
/// The person's own GIPHY switch; None when it cannot be read.
pub(crate) async fn giphy_on(api: &Api) -> Option<bool> {
    let v = json(local(api, "/api/me/settings")).await?;
    match v.get("privacy") {
        Some(Value::Null) => Some(true),
        Some(Value::Object(p)) => Some(p.get("giphy").is_none_or(|v| v == true)),
        _ => None,
    }
}
/// The instance's GIF provider as chat reaches it: its own `/api/gifs` with
/// the session, or GIPHY with the operator's key through a client that sends
/// no cookies, no referrer and follows no redirect.
#[derive(Clone)]
pub(crate) enum Source {
    Custom,
    Giphy(Client, String),
}
/// The provider in effect: None when GIFs are off, Err when the instance
/// could not say.
pub(crate) async fn source(api: &Api) -> Result<Option<Source>, ()> {
    let config = json(local(api, "/api/config/gifs")).await.ok_or(())?;
    Ok(Catalog::parse(&config).map(|c| match c.external {
        Some((client, key)) => Source::Giphy(client, key),
        None => Source::Custom,
    }))
}
async fn save_privacy(api: &Api, on: bool) -> Option<bool> {
    let mut data = json(local(api, "/api/me/settings")).await?;
    let section = data.get_mut("privacy")?;
    if section.is_null() {
        *section = serde_json::json!({})
    }
    section
        .as_object_mut()?
        .insert("giphy".into(), Value::Bool(on));
    let req = api.session(
        api.client
            .put(format!("{}/api/me/settings/privacy", api.origin))
            .json(section),
    );
    crate::http::checked(req).await.ok()?;
    Some(on)
}
impl Catalog {
    fn parse(v: &Value) -> Option<Self> {
        match text(v, "provider")? {
            "custom" => {
                let c = &v["custom"];
                let name = text(c, "name")?.to_owned();
                let t = text(c, "link")?;
                let (prefix, tail) = t.split_once("{id}")?;
                if !prefix.strip_prefix("https://")?.contains(['/', '?']) || tail.contains("{id}") {
                    return None;
                }
                let url = https(&t.replace("{id}", "x"))?;
                if matches!(
                    url.host_str()?,
                    "giphy.com" | "www.giphy.com" | "api.giphy.com"
                ) || url.fragment().is_some()
                    || prefix.starts_with("https:///")
                {
                    return None;
                }
                let a = &c["attribution"];
                let credit = text(a, "text").unwrap_or(&name).to_owned();
                let attribution = text(a, "url")
                    .filter(|s| https(s).is_some())
                    .map(str::to_owned);
                Some(Self {
                    provider: Provider {
                        name,
                        credit,
                        attribution,
                        template: Some(t.into()),
                    },
                    external: None,
                })
            }
            "giphy" => {
                let key = text(&v["giphy"], "apiKey")?;
                let client = outside()?;
                Some(Self {
                    provider: Provider {
                        name: "GIPHY".into(),
                        credit: "Powered by GIPHY".into(),
                        attribution: Some("https://giphy.com/".into()),
                        template: None,
                    },
                    external: Some((client, key.to_owned())),
                })
            }
            _ => None,
        }
    }
    fn item(&self, v: &Value) -> Option<Item> {
        let id = text(v, "id")?;
        if !valid(id, self.external.is_none()) {
            return None;
        }
        let (page, preview, full, still) = if let Some(t) = &self.provider.template {
            if !(1..=100000).contains(&v["width"].as_u64()?)
                || !(1..=100000).contains(&v["height"].as_u64()?)
            {
                return None;
            }
            (
                t.replace("{id}", id),
                format!("/api/gifs/{id}/preview"),
                format!("/api/gifs/{id}/full"),
                (v["hasStill"] == true).then(|| format!("/api/gifs/{id}/still")),
            )
        } else {
            let i = &v["images"];
            let page = text(v, "url")
                .filter(|p| self.provider.id(p) == Some(id))
                .map(str::to_owned)
                .unwrap_or_else(|| format!("https://giphy.com/gifs/{id}"));
            (
                page,
                media(i, &["fixed_width_webp", "fixed_width", "downsized"])?,
                media(i, &["downsized", "downsized_medium", "original"])?,
                media(i, &["fixed_width_still", "downsized_still"]),
            )
        };
        Some(Item {
            id: id.into(),
            page,
            preview,
            full,
            still,
            alt: ["alt", "alt_text", "title"]
                .into_iter()
                .find_map(|k| text(v, k))
                .unwrap_or("")
                .chars()
                .take(300)
                .collect(),
            creator: text(v, "username")
                .or_else(|| text(&v["user"], "username"))
                .unwrap_or("")
                .chars()
                .take(40)
                .collect(),
        })
    }
    fn endpoint(&self, api: &Api, path: &str) -> RequestBuilder {
        if let Some((client, key)) = &self.external {
            client
                .get(format!("https://api.giphy.com/v1/gifs/{path}"))
                .query(&[("api_key", key.as_str()), ("rating", "pg-13")])
        } else {
            local(api, &format!("/api/gifs/{path}"))
        }
    }
    async fn search(&self, api: &Api, q: &str, locale: Locale, offset: u32) -> Option<Page> {
        if offset > 4999 {
            return None;
        }
        let q: String = q.trim().chars().take(50).collect();
        let ext = self.external.is_some();
        let mut req = self
            .endpoint(
                api,
                if ext && q.is_empty() {
                    "trending"
                } else {
                    "search"
                },
            )
            .query(&[("offset", offset), ("limit", 24)]);
        if !ext || !q.is_empty() {
            req = req.query(&[(if ext { "lang" } else { "locale" }, locale.code())])
        }
        if !q.is_empty() {
            req = req.query(&[("q", q)])
        }
        let v = json(req).await?;
        let (data, total) = if ext {
            (&v["data"], &v["pagination"]["total_count"])
        } else {
            (&v["items"], &v["total"])
        };
        let data = data.as_array()?;
        let end = offset + data.len().min(24) as u32;
        let next = (end > offset && end <= 4999 && u64::from(end) < total.as_u64()?).then_some(end);
        Some(Page {
            items: data.iter().take(24).filter_map(|v| self.item(v)).collect(),
            next,
        })
    }
    async fn full(&self, api: &Api, id: &str) -> Option<Item> {
        if !valid(id, self.external.is_none()) {
            return None;
        }
        let v = json(self.endpoint(api, id)).await?;
        self.item(if self.external.is_some() {
            &v["data"]
        } else {
            &v
        })
        .filter(|i| i.id == id)
    }
    async fn picture(
        &self,
        api: &Api,
        item: &Item,
        preview: bool,
        reduce: bool,
    ) -> Option<Picture> {
        let src = if preview { &item.preview } else { &item.full };
        for path in [item.still.as_ref().filter(|_| reduce), Some(src)]
            .into_iter()
            .flatten()
        {
            let req = if let Some((c, _)) = &self.external {
                c.get(path)
            } else {
                local(api, path)
            };
            let limit = if preview {
                2 * 1024 * 1024
            } else {
                gallery::MAX_FILE
            };
            // Cancellation drops the network future. A blocking decoder
            // already running still owns its permit until it finishes.
            static DECODER: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
            let permit = DECODER.acquire().await.ok()?;
            if let Some(data) = bytes(req, limit).await
                && let Ok(Some(p)) = tokio::task::spawn_blocking(move || {
                    let _permit = permit;
                    gallery::gif_picture(&data, preview, reduce)
                })
                .await
            {
                return Some(p);
            }
        }
        None
    }
    async fn execute(&self, api: &Api, n: u64, r: Request) -> Update {
        match r {
            Request::Privacy(on) => Update::Privacy(save_privacy(api, on).await),
            Request::Search(q, l, o) => Update::Results(n, self.search(api, &q, l, o).await),
            Request::Preview(item, reduce) => {
                Update::Media(n, self.media(api, item, true, reduce).await)
            }
            Request::Full(id, reduce) | Request::ShowOnce(id, reduce) => Update::Media(
                n,
                match self.full(api, &id).await {
                    Some(item) => self.media(api, item, false, reduce).await,
                    None => None,
                },
            ),
        }
    }
    async fn media(&self, api: &Api, item: Item, preview: bool, reduce: bool) -> Option<Media> {
        let picture = self.picture(api, &item, preview, reduce).await?;
        Some(Media { picture, item })
    }
}
pub(crate) async fn serve(api: Api, out: &Output) {
    let Some(cat) = json(local(&api, "/api/config/gifs"))
        .await
        .as_ref()
        .and_then(Catalog::parse)
    else {
        out.emit(Event::Gif(Update::Off)).await;
        return;
    };
    let enabled = cat.external.is_none() || allowed(&api).await;
    let (tx, mut rx) = watch::channel(None);
    out.emit(Event::Gif(Update::Ready(
        cat.provider.clone(),
        Handle(tx),
        enabled,
    )))
    .await;
    loop {
        if rx.changed().await.is_err() {
            return;
        }
        let Some((id, r)) = rx.borrow_and_update().clone() else {
            continue;
        };
        tokio::select! {
            changed=rx.changed()=>{
                if changed.is_err(){return}
                rx.mark_changed();
            },
            update=async{
                if cat.external.is_some() && !matches!(r, Request::Privacy(_)|Request::ShowOnce(..)) && !allowed(&api).await {
                    return Update::Privacy(Some(false))
                }
                cat.execute(&api,id,r).await
            }=>out.emit(Event::Gif(update)).await,
        }
    }
}

/// The same inline mark as web's GifBrowser. It needs no request.
pub fn mark() -> &'static [u8] {
    static PIXELS: std::sync::LazyLock<Vec<u8>> = std::sync::LazyLock::new(|| {
        image::load_from_memory(include_bytes!("images/giphy.png"))
            .expect("bundled GIPHY mark")
            .into_rgba8()
            .into_raw()
    });
    &PIXELS
}

#[cfg(feature = "fixtures")]
pub fn offline_ready() -> Update {
    Update::Ready(fixture().0, Handle(watch::channel(None).0), true)
}

#[cfg(feature = "fixtures")]
pub fn fixture() -> (Provider, Page) {
    let c=Catalog::parse(&serde_json::json!({
        "provider":"custom",
        "custom":{"name":"Orbit","link":"https://orbit.example/g/{id}","attribution":{"text":"Orbit GIFs"}}
    })).unwrap();
    let items = (0..24)
        .map(|id| {
            c.item(&serde_json::json!({
                "id":format!("star-{id}"),"width":280,"height":168,"hasStill":true
            }))
            .unwrap()
        })
        .collect();
    (c.provider, Page { items, next: None })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        io::{Cursor, Read, Write},
        net::TcpListener,
    };
    #[tokio::test]
    async fn closing_the_watch_cancels_stalled_search() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api = Api {
            client: Client::new(),
            origin: format!("http://{}", listener.local_addr().unwrap()),
            cookie: "sid=loop".parse().unwrap(),
            server: "alpha".into(),
        };
        let (seen, mut requests) = tokio::sync::mpsc::channel(2);
        let thread = std::thread::spawn(move || {
            for n in 0..3 {
                let mut s = listener.accept().unwrap().0;
                s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut req = vec![];
                while !req.ends_with(b"\r\n\r\n") {
                    let mut b = [0];
                    s.read_exact(&mut b).unwrap();
                    req.push(b[0])
                }
                if n == 0 {
                    let body = r#"{"provider":"custom","custom":{"name":"Orbit","link":"https://orbit.example/g/{id}"}}"#;
                    write!(
                        s,
                        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                        body.len()
                    )
                    .unwrap();
                } else {
                    assert!(req.starts_with(b"GET /api/gifs/search?"));
                    seen.blocking_send(n).unwrap();
                    assert_eq!(s.read(&mut [0]).unwrap(), 0);
                }
            }
        });
        let (tx, mut rx) = tokio::sync::mpsc::channel(2);
        let out = Output {
            events: tx,
            wake: Box::new(|| {}),
        };
        let ui = async {
            let Some(Event::Gif(Update::Ready(_, h, true))) = rx.recv().await else {
                panic!()
            };
            h.send(1, Request::Search("a".into(), Locale::Pl, 0));
            assert_eq!(requests.recv().await, Some(1));
            h.cancel();
            h.send(2, Request::Search("b".into(), Locale::Pl, 0));
            assert_eq!(requests.recv().await, Some(2));
            drop(h);
        };
        tokio::time::timeout(Duration::from_secs(5), async {
            tokio::join!(serve(api, &out), ui)
        })
        .await
        .unwrap();
        tokio::task::spawn_blocking(move || thread.join().unwrap())
            .await
            .unwrap();
        assert!(rx.try_recv().is_err());
    }
    #[test]
    fn animated_thumbnails_respect_reduced_motion_and_resident_budget() {
        let mut bytes = Vec::new();
        {
            let mut enc = image::codecs::gif::GifEncoder::new(&mut bytes);
            for i in 0..12 {
                let frame = image::RgbaImage::from_pixel(200, 150, image::Rgba([255, i, 10, 255]));
                enc.encode_frame(image::Frame::new(frame)).unwrap()
            }
        }
        let start = std::time::Instant::now();
        let normal = gallery::gif_picture(&bytes, true, false).unwrap();
        let elapsed = start.elapsed();
        assert_eq!(normal.frames.len(), 12);
        let size: usize = normal.frames.iter().map(|f| f.rgba.len()).sum();
        assert_eq!(size, 160 * 120 * 4 * 12);
        let still = gallery::gif_picture(&bytes, true, true).unwrap();
        assert_eq!(still.frames.len(), 1);
        eprintln!(
            "GIF source {} bytes, {} RGBA bytes, reduced {} bytes, decode {:?}",
            bytes.len(),
            size,
            still.frames[0].rgba.len(),
            elapsed
        );
    }
    #[tokio::test]
    async fn custom_wire_search_and_still() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api = Api {
            client: Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .unwrap(),
            origin: format!("http://{}", listener.local_addr().unwrap()),
            cookie: "sid=loop".parse().unwrap(),
            server: "alpha".into(),
        };
        let thread = std::thread::spawn(move || {
            let mut png = Cursor::new(Vec::new());
            image::DynamicImage::new_rgba8(20, 18)
                .write_to(&mut png, image::ImageFormat::Png)
                .unwrap();
            let item = json!({"id":"cat_1-A","width":20,"height":18,"hasStill":true});
            let config = json!({
                "provider":"custom",
                "custom":{"name":"Local","link":"https://local.example/page?gif={id}&a=b"}
            });
            let page = json!({"items":[item,{"id":"../x"}],"offset":24,"total":50});
            let privacy = br#"{"privacy":{"giphy":false,"future":1}}"#;
            let search = "/api/gifs/search?offset=24&limit=24&locale=de&q=gr%C3%BCn+%26";
            let script = [
                ("/api/config/gifs", config.to_string().into_bytes()),
                (search, page.to_string().into_bytes()),
                ("/api/gifs/cat_1-A/still", png.get_ref().clone()),
                ("/api/gifs/cat_1-A", item.to_string().into_bytes()),
                ("/api/gifs/cat_1-A/full", png.into_inner()),
                ("/api/me/settings", privacy.to_vec()),
                ("/api/me/settings", privacy.to_vec()),
                ("/api/me/settings/privacy", vec![]),
            ];
            for (path, data) in script {
                let mut s = listener.accept().unwrap().0;
                let mut req = vec![];
                while !req.ends_with(b"\r\n\r\n") {
                    let mut b = [0];
                    s.read_exact(&mut b).unwrap();
                    req.push(b[0])
                }
                let req = String::from_utf8(req).unwrap();
                assert!(req.contains("cookie: sid=loop"));
                if path.ends_with("/privacy") {
                    assert!(req.starts_with("PUT /api/me/settings/privacy HTTP/1.1"));
                    let mut body = [0; br#"{"future":1,"giphy":true}"#.len()];
                    s.read_exact(&mut body).unwrap();
                    assert_eq!(
                        serde_json::from_slice::<Value>(&body).unwrap(),
                        json!({"future":1,"giphy":true})
                    );
                } else {
                    assert!(
                        req.starts_with(&format!("GET {path} HTTP/1.1\r\n")),
                        "{req}"
                    );
                }
                write!(
                    s,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    data.len()
                )
                .unwrap();
                s.write_all(&data).unwrap();
            }
        });
        let c = Catalog::parse(&json(local(&api, "/api/config/gifs")).await.unwrap()).unwrap();
        let p = c.search(&api, " grün & ", Locale::De, 24).await.unwrap();
        assert_eq!(p.items.len(), 1);
        assert_eq!(p.next, Some(26));
        let i = &p.items[0];
        assert_eq!(i.page, "https://local.example/page?gif=cat_1-A&a=b");
        assert_eq!(c.provider.id(&i.page), Some("cat_1-A"));
        assert_eq!(
            c.picture(&api, i, true, true).await.unwrap().frames.len(),
            1
        );
        assert!(matches!(
            c.execute(&api, 3, Request::Full(i.id.clone(), false)).await,
            Update::Media(3, Some(_))
        ));
        assert!(!allowed(&api).await);
        assert_eq!(save_privacy(&api, true).await, Some(true));
        thread.join().unwrap()
    }
    #[test]
    fn giphy_only_uses_allowed_origins() {
        assert_eq!(mark().len(), 200 * 42 * 4);
        let c = Catalog::parse(&json!({"provider":"giphy","giphy":{"apiKey":"test"}})).unwrap();
        for bad in [
            "https://giphy.com.example/gifs/ok",
            "http://giphy.com/gifs/a",
            "https://user@giphy.com/gifs/a",
            "https://giphy.com/gifs/a/other",
            "https://giphy.com/gifs/a?x=1 hello",
        ] {
            assert_eq!(c.provider.id(bad), None)
        }
        let external = c
            .external
            .as_ref()
            .unwrap()
            .0
            .get("https://api.giphy.com/v1/gifs/trending")
            .build()
            .unwrap();
        for header in ["cookie", "referer", "authorization", "x-stellarr-server"] {
            assert!(!external.headers().contains_key(header))
        }
        let mut v = json!({"id":"Xy1","url":"https://giphy.com/gifs/happy-Xy1","images":{"fixed_width":{"url":"https://media3.giphy.com/i.gif"},"downsized":{"url":"https://media.giphy.com/o.gif"}}});
        assert_eq!(c.item(&v).unwrap().page, "https://giphy.com/gifs/happy-Xy1");
        for bad in [
            "https://media.giphy.com:8443/path",
            "https://media.giphy.com.invalid/path",
            "https://127.0.0.1/path",
            "https://media.giphy.com@evil.example/path",
        ] {
            v["images"]["downsized"]["url"] = json!(bad);
            assert!(c.item(&v).is_none())
        }
    }
}
