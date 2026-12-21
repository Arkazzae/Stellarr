//! GIFs for a page (`media.gifs`), answered as the web's `activities/gifs.ts`
//! answers them: from the instance's provider, which the page never reaches.
//! The page gets ids, descriptions, sizes and one rendition's bytes; never
//! an address or the key. GIPHY is asked under chat's rules: the operator's
//! switch and key, the person's own switch, no cookies and no referrer. A
//! custom provider is asked through the instance with the session, and its
//! ids reach the page as `c.` and the provider's id.
use super::*;
use crate::gifs::{Source, giphy_on, rendition, source, valid};
use crate::language::Locale;
use reqwest::header::ACCEPT;
use std::collections::HashMap;
use std::sync::Mutex;
use tokio::sync::OnceCell;

/// What marks a custom provider's id for the page.
const CUSTOM: &str = "c.";
/// How long one request to a provider may take.
const FETCH: std::time::Duration = std::time::Duration::from_secs(30);
/// The largest preview and full rendition, as the SDK's host asks for them.
const PREVIEW_BYTES: u64 = 4 * 1024 * 1024;
const FULL_BYTES: u64 = 8 * 1024 * 1024;
/// GIFs remembered from searches, at most.
const KNOWN: usize = 512;

/// Why a GIF request failed, as the page reads it: its code and words.
pub(super) type Failure = (&'static str, &'static str);
const OFF: Failure = ("unavailable", "GIFs are off on this instance.");
const NO_SUCH: Failure = ("notFound", "No such GIF.");
const DECLINED: Failure = (
    "declined",
    "This player turned GIPHY off in their privacy settings.",
);
const GIPHY_GONE: Failure = ("notFound", "GIPHY has no such GIF.");
const GIPHY_LIMITS: Failure = ("rateLimited", "GIPHY is limiting this instance's requests.");
const GIPHY_UNREACHED: Failure = ("failed", "GIPHY could not be reached.");
const UNREACHED: Failure = ("failed", "The GIF provider could not be reached.");
const TOO_LARGE: Failure = ("failed", "The GIF is too large.");

/// The status a refusal goes with, for the bridge's reply.
pub(super) fn status(code: &str) -> u16 {
    match code {
        "notFound" => 404,
        "rateLimited" => 429,
        "unavailable" | "declined" => 403,
        _ => 502,
    }
}

/// What a search taught about a GIF: loading it then asks the provider once.
/// The addresses are the instance's paths for a custom provider, GIPHY's
/// media addresses otherwise.
#[derive(Clone)]
struct Gif {
    alt: Option<String>,
    width: u32,
    height: u32,
    preview: String,
    full: String,
}
/// What a page's room learned about GIFs while it runs: the provider in
/// effect, asked once as the web's page asks it, and the GIFs its searches
/// found, by the id the page knows.
#[derive(Clone, Default)]
pub(super) struct Known {
    source: Arc<OnceCell<Option<Source>>>,
    gifs: Arc<Mutex<HashMap<String, Gif>>>,
}
impl Known {
    fn get(&self, id: &str) -> Option<Gif> {
        self.gifs.lock().unwrap().get(id).cloned()
    }
    fn keep(&self, id: String, gif: Gif) {
        let mut known = self.gifs.lock().unwrap();
        if known.len() >= KNOWN && !known.contains_key(&id) {
            known.clear();
        }
        known.insert(id, gif);
    }
}

/// One GIF of a custom provider's answer, or None when it breaks the contract.
fn custom(v: &Value) -> Option<(String, Gif)> {
    let id = v["id"].as_str().filter(|id| valid(id, true))?;
    let size = |k: &str| {
        v[k].as_u64()
            .filter(|n| (1..=100_000).contains(n))
            .map(|n| n as u32)
    };
    let gif = Gif {
        alt: alt(v, &["alt"]),
        width: size("width")?,
        height: size("height")?,
        preview: format!("/api/gifs/{id}/preview"),
        full: format!("/api/gifs/{id}/full"),
    };
    Some((id.to_owned(), gif))
}
/// One GIF of GIPHY's answer whose renditions are on its media hosts.
fn giphy(v: &Value) -> Option<(String, Gif)> {
    let id = v["id"].as_str().filter(|id| valid(id, false))?;
    let images = &v["images"];
    let (preview, ..) = rendition(images, &["fixed_width_webp", "fixed_width", "downsized"])?;
    let (full, width, height) = rendition(images, &["downsized", "downsized_medium", "original"])?;
    let gif = Gif {
        alt: alt(v, &["alt_text", "title"]),
        width,
        height,
        preview,
        full,
    };
    Some((id.to_owned(), gif))
}
fn alt(v: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|k| v[k].as_str().filter(|s| !s.trim().is_empty()))
        .map(|s| s.chars().take(300).collect())
}
/// What the page learns about a GIF it may load.
fn listed(id: &str, gif: &Gif) -> Value {
    let mut item = json!({"id": id, "width": gif.width, "height": gif.height});
    if let Some(alt) = &gif.alt {
        item["alt"] = json!(alt);
    }
    item
}

/// The provider in effect. An answer is kept for the room; a failure is
/// asked again next time.
async fn provider(api: &Api, known: &Known) -> Result<Source, Failure> {
    let asked = known.source.get_or_try_init(|| source(api)).await;
    match asked {
        Err(()) => Err(("failed", "The GIF configuration could not be read.")),
        Ok(None) => Err(OFF),
        Ok(Some(source)) => Ok(source.clone()),
    }
}
/// GIPHY is asked only while the person allows it, asked anew each time.
async fn allow(api: &Api) -> Result<(), Failure> {
    match giphy_on(api).await {
        Some(true) => Ok(()),
        Some(false) => Err(DECLINED),
        None => Err(("failed", "This player's GIPHY setting has not arrived yet.")),
    }
}
/// A JSON answer, or the status it was refused with: None when none came.
async fn fetch_json(request: reqwest::RequestBuilder) -> Result<Value, Option<u16>> {
    let response = request
        .header(ACCEPT, "application/json")
        .timeout(FETCH)
        .send()
        .await
        .map_err(|_| None)?;
    if !response.status().is_success() {
        return Err(Some(response.status().as_u16()));
    }
    let bytes = capped(response, 1024 * 1024).await.map_err(|_| None)?;
    let parsed = heavy(bytes.len(), move || serde_json::from_slice(&bytes).ok()).await;
    Ok(parsed.flatten().unwrap_or_default())
}
/// What a refusal of the instance's `/api/gifs` means, by status alone.
fn instance(status: Option<u16>) -> Failure {
    match status {
        Some(404) => ("notFound", "The GIF provider has no such GIF."),
        Some(409) => OFF,
        Some(429) => (
            "rateLimited",
            "GIFs were asked for too often. Try again in a minute.",
        ),
        _ => UNREACHED,
    }
}
/// A whole number as GIPHY or the instance gives one, digits in a string too.
fn whole(v: &Value, fallback: u64) -> u64 {
    match v {
        Value::Number(n) => n.as_u64().unwrap_or(fallback),
        Value::String(s) if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) => {
            s.parse().unwrap_or(fallback)
        }
        _ => fallback,
    }
}

/// One page of a search, or of the popular list for an empty query, as JSON
/// text; true when GIPHY answered it.
pub(super) async fn search(
    api: &Api,
    known: &Known,
    asked: &Value,
) -> Result<(String, bool), Failure> {
    let query: String = asked["query"]
        .as_str()
        .unwrap_or_default()
        .trim()
        .chars()
        .take(50)
        .collect();
    let from = asked["offset"].as_u64().unwrap_or(0).min(4999);
    let limit = asked["limit"].as_u64().unwrap_or(24).clamp(1, 50);
    // The app's language, which the host page sends along.
    let locale = asked["locale"]
        .as_str()
        .and_then(Locale::parse)
        .unwrap_or_default()
        .code();
    let (offset, limit) = (from.to_string(), limit.to_string());
    let (offset, limit) = (offset.as_str(), limit.as_str());
    let (page, items, total, giphy_page) = match provider(api, known).await? {
        Source::Custom => {
            let request = api
                .session(api.client.get(format!("{}/api/gifs/search", api.origin)))
                .query(&[
                    ("q", query.as_str()),
                    ("offset", offset),
                    ("limit", limit),
                    ("locale", locale),
                ]);
            let page = fetch_json(request).await.map_err(instance)?;
            (page, "items", "total", false)
        }
        Source::Giphy(client, key) => {
            allow(api).await?;
            let path = if query.is_empty() {
                "trending"
            } else {
                "search"
            };
            let mut request = client
                .get(format!("https://api.giphy.com/v1/gifs/{path}"))
                .query(&[
                    ("api_key", key.as_str()),
                    ("limit", limit),
                    ("offset", offset),
                    ("rating", "pg-13"),
                ]);
            if !query.is_empty() {
                request = request.query(&[("q", query.as_str()), ("lang", locale)]);
            }
            let page = fetch_json(request).await.map_err(|status| match status {
                Some(429) => GIPHY_LIMITS,
                _ => GIPHY_UNREACHED,
            })?;
            (page, "data", "total_count", true)
        }
    };
    let found = page[items].as_array().ok_or(if giphy_page {
        GIPHY_UNREACHED
    } else {
        UNREACHED
    })?;
    let mut shown = Vec::new();
    for item in found {
        let parsed = if giphy_page {
            giphy(item)
        } else {
            custom(item).map(|(id, gif)| (format!("{CUSTOM}{id}"), gif))
        };
        // A GIF that could not be loaded is not offered.
        let Some((id, gif)) = parsed else { continue };
        shown.push(listed(&id, &gif));
        known.keep(id, gif);
    }
    let counts = if giphy_page {
        &page["pagination"]
    } else {
        &page
    };
    let offset = whole(&counts["offset"], from);
    let total = whole(&counts[total], found.len() as u64);
    let answer = json!({"items": shown, "offset": offset, "total": total});
    Ok((answer.to_string(), giphy_page))
}

/// One rendition of a GIF the page names, with its type, size and
/// description, as JSON text; true when GIPHY answered it.
pub(super) async fn load(
    api: &Api,
    known: &Known,
    asked: &Value,
) -> Result<(String, bool), Failure> {
    let id = asked["gif"].as_str().ok_or(NO_SUCH)?;
    let full = asked["size"] == "full";
    let most = if full { FULL_BYTES } else { PREVIEW_BYTES };
    let max = asked["maxBytes"].as_u64().map_or(most, |m| m.min(most)) as usize;
    match provider(api, known).await? {
        Source::Custom => {
            let name = id
                .strip_prefix(CUSTOM)
                .filter(|n| valid(n, true))
                .ok_or(NO_SUCH)?;
            let gif = match known.get(id) {
                Some(gif) => gif,
                None => {
                    let url = format!("{}/api/gifs/{name}", api.origin);
                    let found = fetch_json(api.session(api.client.get(url)))
                        .await
                        .map_err(instance)?;
                    let (found, gif) = custom(&found)
                        .filter(|(found, _)| found == name)
                        .ok_or(UNREACHED)?;
                    known.keep(format!("{CUSTOM}{found}"), gif.clone());
                    gif
                }
            };
            let path = if full { &gif.full } else { &gif.preview };
            let response = api
                .session(api.client.get(format!("{}{path}", api.origin)))
                .timeout(FETCH)
                .send()
                .await
                .map_err(|_| UNREACHED)?;
            if !response.status().is_success() {
                return Err(instance(Some(response.status().as_u16())));
            }
            Ok((image(response, max, gif, false).await?, false))
        }
        Source::Giphy(client, key) => {
            if !valid(id, false) {
                return Err(NO_SUCH);
            }
            allow(api).await?;
            let gif = match known.get(id) {
                Some(gif) => gif,
                None => {
                    let request = client
                        .get(format!("https://api.giphy.com/v1/gifs/{id}"))
                        .query(&[("api_key", key.as_str()), ("rating", "pg-13")]);
                    let found = fetch_json(request).await.map_err(|status| match status {
                        Some(429) => GIPHY_LIMITS,
                        Some(_) => GIPHY_GONE,
                        None => GIPHY_UNREACHED,
                    })?;
                    let (found, gif) = giphy(&found["data"])
                        .filter(|(found, _)| found == id)
                        .ok_or(GIPHY_GONE)?;
                    known.keep(found, gif.clone());
                    gif
                }
            };
            // Only an address GIPHY gave for this GIF, on its media hosts.
            let url = if full { &gif.full } else { &gif.preview };
            let response = client
                .get(url.as_str())
                .timeout(FETCH)
                .send()
                .await
                .map_err(|_| GIPHY_UNREACHED)?;
            match response.status().as_u16() {
                200..=299 => {}
                404 | 410 => return Err(GIPHY_GONE),
                429 => return Err(GIPHY_LIMITS),
                _ => return Err(("failed", "GIPHY could not send the GIF.")),
            }
            Ok((image(response, max, gif, true).await?, true))
        }
    }
}

/// The picture in a response, refused unless it is a GIF or WebP no larger
/// than `max` whose own header agrees.
async fn image(
    response: reqwest::Response,
    max: usize,
    gif: Gif,
    giphy: bool,
) -> Result<String, Failure> {
    let other: Failure = if giphy {
        ("failed", "GIPHY sent something other than a GIF.")
    } else {
        (
            "failed",
            "The GIF provider sent something other than a GIF.",
        )
    };
    let kind = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .map(|v| v.trim().to_ascii_lowercase())
        .unwrap_or_default();
    if kind != "image/gif" && kind != "image/webp" {
        return Err(other);
    }
    let bytes = capped(response, max).await.map_err(|short| match short {
        Short::Over => TOO_LARGE,
        Short::Broken if giphy => GIPHY_UNREACHED,
        Short::Broken => UNREACHED,
    })?;
    let (width, height) = measure(&bytes, &kind).ok_or(other)?;
    // The provider's own figures are those of the full rendition.
    let (width, height) = if width > 0 && height > 0 {
        (width, height)
    } else {
        (gif.width, gif.height)
    };
    let encoded = heavy(bytes.len(), move || {
        let mut answer = json!({"type": kind, "width": width, "height": height,
            "data": BASE64.encode(&bytes)});
        if let Some(alt) = gif.alt {
            answer["alt"] = json!(alt);
        }
        answer.to_string()
    })
    .await;
    encoded.ok_or(UNREACHED)
}

/// The picture's size from its own header, or None when the bytes are not
/// the format they claim. A size of 0 means the header does not say it.
fn measure(bytes: &[u8], kind: &str) -> Option<(u32, u32)> {
    let le = |at: usize, len: usize| {
        bytes[at..at + len]
            .iter()
            .rev()
            .fold(0u32, |n, b| (n << 8) | u32::from(*b))
    };
    if kind == "image/gif" {
        let signature = bytes.get(..6)?;
        if (signature != b"GIF87a" && signature != b"GIF89a") || bytes.len() < 10 {
            return None;
        }
        return Some((le(6, 2), le(8, 2)));
    }
    if bytes.get(..4) != Some(b"RIFF".as_slice()) || bytes.get(8..12) != Some(b"WEBP".as_slice()) {
        return None;
    }
    if bytes.get(12..16) != Some(b"VP8X".as_slice()) || bytes.len() < 30 {
        return Some((0, 0));
    }
    Some((le(24, 3) + 1, le(27, 3) + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_says_its_own_size() {
        let mut gif = b"GIF89a".to_vec();
        gif.extend([0x2c, 0x01, 0xc8, 0x00]);
        assert_eq!(measure(&gif, "image/gif"), Some((300, 200)));
        assert_eq!(measure(b"GIF89a", "image/gif"), None);
        assert_eq!(measure(b"PNG.......", "image/gif"), None);
        let mut webp = b"RIFF\0\0\0\0WEBPVP8X".to_vec();
        webp.resize(24, 0);
        webp.extend([0x2b, 0x01, 0x00, 0xc7, 0x00, 0x00]);
        assert_eq!(measure(&webp, "image/webp"), Some((300, 200)));
        assert_eq!(measure(b"RIFF\0\0\0\0WEBPVP8 ", "image/webp"), Some((0, 0)));
        assert_eq!(measure(b"RIFF\0\0\0\0WEBQ", "image/webp"), None);
    }

    #[test]
    fn only_renditions_on_giphy_media_hosts_are_offered() {
        let item = |url: &str| {
            json!({"id":"Xy1","title":"Kot","images":{
                "fixed_width":{"url":url,"width":"200","height":"100"},
                "downsized":{"url":url,"width":"480","height":"240"}}})
        };
        let (id, gif) = giphy(&item("https://media2.giphy.com/media/Xy1/giphy.gif")).unwrap();
        assert_eq!((id.as_str(), gif.width, gif.height), ("Xy1", 480, 240));
        assert_eq!(gif.alt.as_deref(), Some("Kot"));
        for bad in [
            "https://media2.giphy.com.evil.test/x.gif",
            "http://media2.giphy.com/x.gif",
            "https://media2.giphy.com:8443/x.gif",
            "https://user@media2.giphy.com/x.gif",
        ] {
            assert!(giphy(&item(bad)).is_none(), "{bad}");
        }
        let mut bad_id = item("https://media2.giphy.com/media/Xy1/giphy.gif");
        bad_id["id"] = json!("../x");
        assert!(giphy(&bad_id).is_none());
        assert!(custom(&json!({"id":"star-1","width":0,"height":5})).is_none());
        let (id, gif) = custom(&json!({"id":"star-1","width":20,"height":10,"alt":" "})).unwrap();
        assert_eq!((id.as_str(), gif.alt), ("star-1", None));
        assert_eq!(gif.preview, "/api/gifs/star-1/preview");
    }
}
