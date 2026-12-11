//! What a custom provider says, read under the rules of protocol 1: its
//! manifest (`GET {base}/v1/provider`) and its GIFs (`/v1/search` and
//! `/v1/gifs/{id}`).
//!
//! Everything here comes from a service somebody else runs, so every field is
//! checked before it is kept, and nothing a provider says can widen where this
//! server connects: the hosts its media may come from are the host the
//! operator typed and the few the manifest lists, each held to the rules in
//! [`Origin::media_target`].

use serde::{Deserialize, Serialize};
use serde_json::Value;
use stellarr_outbound::{AddressPolicy, Scheme, Url};

/// The one version of the protocol this server speaks.
pub const PROTOCOL: u64 = 1;

/// The hosts of the providers built into the server. A custom provider's
/// `link` may not be on one of them, and an address on one of them is always
/// the built-in provider, whatever else it says.
pub const BUILT_IN_HOSTS: [&str; 3] = ["giphy.com", "www.giphy.com", "api.giphy.com"];

/// The longest name, in characters after trimming.
const MAX_NAME: usize = 40;
/// The longest attribution text.
const MAX_ATTRIBUTION: usize = 60;
/// The most hosts a manifest may list for its media.
pub const MAX_MEDIA_HOSTS: usize = 8;
/// The longest address this server keeps from a provider: a template, an
/// attribution link or the address of a picture.
const MAX_ADDRESS: usize = 2048;
/// The longest host name.
const MAX_HOST: usize = 253;
/// The longest description of a GIF; the rest is cut.
pub const MAX_ALT: usize = 300;
/// The largest side a GIF may say it has, which is only there to keep the
/// number sane.
const MAX_SIDE: u64 = 100_000;
/// The longest id of a GIF.
const MAX_ID: usize = 64;
/// What stands in for the id while a template is read: letters only, so that
/// nothing a parser does to an address changes it.
const PLACEHOLDER: &str = "stellarrgifidplaceholder";

/// Whether `id` is the id of a GIF: 1 to 64 of `A-Z a-z 0-9 _ -`.
pub fn is_gif_id(id: &str) -> bool {
    (1..=MAX_ID).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Whether a host is one of the built-in providers'.
pub fn is_built_in_host(host: &str) -> bool {
    BUILT_IN_HOSTS
        .iter()
        .any(|known| known.eq_ignore_ascii_case(host))
}

/// A manifest that passed every rule of A1, as it is stored and handed out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub name: String,
    pub link: String,
    #[serde(default)]
    pub media_hosts: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<Attribution>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attribution {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// Why a manifest is not one this server keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestError {
    /// The answer is not a JSON object.
    NotAManifest,
    /// The answer speaks another version of the protocol, or does not say.
    Unsupported(String),
    /// A field breaks a rule; what is wrong, in a few words.
    Invalid(&'static str),
}

impl std::fmt::Display for ManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ManifestError::NotAManifest => f.write_str("the answer is not a JSON object"),
            ManifestError::Unsupported(version) => write!(f, "protocol {version}"),
            ManifestError::Invalid(why) => f.write_str(why),
        }
    }
}

fn characters(text: &str) -> usize {
    stellarr_unicode::utf16::length(text)
}

/// The text of a field, trimmed, when it is a string of 1 to `most`
/// characters after trimming.
fn bounded_text(value: &Value, most: usize) -> Option<String> {
    let text = value.as_str()?.trim();
    (!text.is_empty() && characters(text) <= most).then(|| text.to_string())
}

/// An `https:` address with a host and no credentials, of a sane length.
fn https_address(text: &str) -> Option<Url> {
    if text.len() > MAX_ADDRESS || text.contains('#') || text.chars().any(char::is_whitespace) {
        return None;
    }
    let url = Url::parse(text).ok()?;
    url.is_https().then_some(url)
}

/// A host name as a manifest lists it: lower case, no scheme, port or path.
fn is_host_name(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= MAX_HOST
        && host
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
        && host.split('.').all(|label| !label.is_empty())
}

/// Reads a manifest under the rules of A1.
pub fn parse_manifest(bytes: &[u8]) -> Result<Manifest, ManifestError> {
    let value: Value = serde_json::from_slice(bytes).map_err(|_| ManifestError::NotAManifest)?;
    let object = value.as_object().ok_or(ManifestError::NotAManifest)?;
    match object.get("protocol") {
        Some(protocol) if protocol.as_u64() == Some(PROTOCOL) => {}
        Some(other) => return Err(ManifestError::Unsupported(other.to_string())),
        None => return Err(ManifestError::Unsupported("none".to_string())),
    }
    let name = object
        .get("name")
        .and_then(|name| bounded_text(name, MAX_NAME))
        .ok_or(ManifestError::Invalid("the name is not 1 to 40 characters"))?;
    let link = object
        .get("link")
        .and_then(Value::as_str)
        .ok_or(ManifestError::Invalid("there is no link"))?;
    LinkTemplate::parse(link)?;
    let media_hosts = match object.get("mediaHosts") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(hosts)) => {
            if hosts.len() > MAX_MEDIA_HOSTS {
                return Err(ManifestError::Invalid("more than 8 media hosts"));
            }
            let mut listed: Vec<String> = Vec::with_capacity(hosts.len());
            for host in hosts {
                let host = host
                    .as_str()
                    .filter(|host| is_host_name(host))
                    .ok_or(ManifestError::Invalid("a media host is not a lower-case host name"))?;
                if !listed.iter().any(|seen| seen == host) {
                    listed.push(host.to_string());
                }
            }
            listed
        }
        Some(_) => return Err(ManifestError::Invalid("mediaHosts is not a list")),
    };
    let attribution = match object.get("attribution") {
        None | Some(Value::Null) => None,
        Some(Value::Object(attribution)) => {
            let text = attribution
                .get("text")
                .and_then(|text| bounded_text(text, MAX_ATTRIBUTION))
                .ok_or(ManifestError::Invalid("the attribution text is not 1 to 60 characters"))?;
            let url = match attribution.get("url") {
                None | Some(Value::Null) => None,
                Some(url) => Some(
                    url.as_str()
                        .filter(|url| https_address(url).is_some())
                        .ok_or(ManifestError::Invalid("the attribution address is not https"))?
                        .to_string(),
                ),
            };
            Some(Attribution { text, url })
        }
        Some(_) => return Err(ManifestError::Invalid("the attribution is not an object")),
    };
    Ok(Manifest {
        name,
        link: link.to_string(),
        media_hosts,
        attribution,
    })
}

/// A provider's `link`: the address of one GIF's page with `{id}` in place
/// of the id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkTemplate {
    /// The template in the normal form of a link in a message, split where
    /// the id goes.
    before: String,
    after: String,
}

impl LinkTemplate {
    /// Reads a template under the rules of A1: `https:`, `{id}` exactly once
    /// and in the path or the query, never in the host, and not on a host of
    /// a built-in provider.
    pub fn parse(template: &str) -> Result<LinkTemplate, ManifestError> {
        const INVALID: ManifestError =
            ManifestError::Invalid("the link is not an https address with {id} once in its path or query");
        if template.matches("{id}").count() != 1 {
            return Err(INVALID);
        }
        let Some(rest) = template
            .get(..8)
            .filter(|scheme| scheme.eq_ignore_ascii_case("https://"))
            .map(|_| &template[8..])
        else {
            return Err(INVALID);
        };
        // The authority ends at the first slash or question mark; the id
        // must come after it.
        let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let at = rest.find("{id}").ok_or(INVALID)?;
        if at < authority_end {
            return Err(INVALID);
        }
        let filled = template.replace("{id}", PLACEHOLDER);
        let url = https_address(&filled).ok_or(INVALID)?;
        if is_built_in_host(url.bare_host()) {
            return Err(ManifestError::Invalid("the link is on a host of a built-in provider"));
        }
        // The form a link takes once it is read out of a message, so that
        // the two compare as equals.
        let normal = stellarr_embeds::Link::parse(&filled)
            .ok_or(INVALID)?
            .to_string();
        let (before, after) = normal.split_once(PLACEHOLDER).ok_or(INVALID)?;
        if after.contains(PLACEHOLDER) {
            return Err(INVALID);
        }
        Ok(LinkTemplate {
            before: before.to_string(),
            after: after.to_string(),
        })
    }

    /// The id of the GIF a link of a message points to, when the link is
    /// this template with an id in place of `{id}`.
    pub fn id_of(&self, link: &stellarr_embeds::Link) -> Option<String> {
        let text = link.to_string();
        let id = text
            .strip_prefix(&self.before)?
            .strip_suffix(&self.after)?;
        is_gif_id(id).then(|| id.to_string())
    }
}

/// One rendition of a GIF.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rendition {
    Preview,
    Full,
    Still,
}

impl Rendition {
    /// The most bytes of it that are read.
    pub fn cap(self) -> usize {
        match self {
            Rendition::Preview => 4 * 1024 * 1024,
            Rendition::Full => 8 * 1024 * 1024,
            Rendition::Still => 2 * 1024 * 1024,
        }
    }

    fn field(self) -> &'static str {
        match self {
            Rendition::Preview => "preview",
            Rendition::Full => "full",
            Rendition::Still => "still",
        }
    }
}

/// A GIF as a provider described it, every address checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gif {
    pub id: String,
    pub alt: Option<String>,
    pub width: u32,
    pub height: u32,
    preview: String,
    full: String,
    still: Option<String>,
}

impl Gif {
    /// Where a rendition is fetched from; none for a still the provider has
    /// not got.
    pub fn address(&self, rendition: Rendition) -> Option<&str> {
        match rendition {
            Rendition::Preview => Some(&self.preview),
            Rendition::Full => Some(&self.full),
            Rendition::Still => self.still.as_deref(),
        }
    }

    /// Roughly what it holds in memory, for the bound on the cache.
    pub fn size(&self) -> usize {
        self.id.len()
            + self.alt.as_ref().map_or(0, String::len)
            + self.preview.len()
            + self.full.len()
            + self.still.as_ref().map_or(0, String::len)
    }
}

/// Where a provider is and which hosts its media may come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    base: Url,
    media_hosts: Vec<String>,
}

impl Origin {
    pub fn new(base: &str, manifest: &Manifest) -> Option<Origin> {
        Some(Origin {
            base: Url::parse(base).ok()?,
            media_hosts: manifest.media_hosts.clone(),
        })
    }

    /// Whether media may be fetched from `address`, and under which policy.
    /// The host the operator typed may be anywhere, as the operator chose it;
    /// a host only the manifest names must be out on the internet. A picture
    /// is `https:`, or on the operator's host in the scheme and port of the
    /// typed address.
    pub fn media_target(&self, address: &str) -> Option<(Url, AddressPolicy)> {
        if address.len() > MAX_ADDRESS || address.chars().any(char::is_whitespace) {
            return None;
        }
        let url = Url::parse(address).ok()?;
        let on_base = url.host() == self.base.host();
        if on_base {
            let same_scheme_and_port =
                url.scheme() == self.base.scheme() && url.port() == self.base.port();
            if url.scheme() == Scheme::Https || same_scheme_and_port {
                return Some((url, AddressPolicy::Anywhere));
            }
            return None;
        }
        (url.is_https() && self.media_hosts.iter().any(|host| host == url.host()))
            .then_some((url, AddressPolicy::PublicOnly))
    }

    /// Reads one GIF under the rules of A4; none when it breaks one.
    pub fn read_gif(&self, value: &Value) -> Option<Gif> {
        let object = value.as_object()?;
        let id = object.get("id")?.as_str().filter(|id| is_gif_id(id))?;
        let alt = match object.get("alt") {
            None | Some(Value::Null) => None,
            Some(Value::String(alt)) => {
                let cut: String = alt.trim().chars().take(MAX_ALT).collect();
                (!cut.is_empty()).then_some(cut)
            }
            Some(_) => return None,
        };
        let side = |name: &str| {
            object
                .get(name)?
                .as_u64()
                .filter(|side| (1..=MAX_SIDE).contains(side))
                .and_then(|side| u32::try_from(side).ok())
        };
        let (width, height) = (side("width")?, side("height")?);
        let address = |rendition: Rendition| -> Option<Option<String>> {
            match object.get(rendition.field()) {
                None | Some(Value::Null) => Some(None),
                Some(media) => {
                    let url = media.as_object()?.get("url")?.as_str()?;
                    self.media_target(url)?;
                    Some(Some(url.to_string()))
                }
            }
        };
        Some(Gif {
            id: id.to_string(),
            alt,
            width,
            height,
            preview: address(Rendition::Preview)??,
            full: address(Rendition::Full)??,
            // A still is for people who asked for reduced motion, and one
            // that cannot be fetched is no still rather than no GIF.
            still: address(Rendition::Still).flatten(),
        })
    }
}

/// A page of a search, as the provider answered it, with the GIFs that broke
/// a rule left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub gifs: Vec<Gif>,
    pub offset: u64,
    pub total: u64,
}

/// Reads a page of a search; none when the answer is not one at all.
pub fn read_page(origin: &Origin, bytes: &[u8], asked_offset: u64) -> Option<Page> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let object = value.as_object()?;
    let items = object.get("items")?.as_array()?;
    let gifs: Vec<Gif> = items.iter().filter_map(|item| origin.read_gif(item)).collect();
    let offset = object
        .get("offset")
        .and_then(Value::as_u64)
        .unwrap_or(asked_offset);
    let total = object
        .get("total")
        .and_then(Value::as_u64)
        .unwrap_or(offset + items.len() as u64);
    Some(Page { gifs, offset, total })
}

/// The kind of picture the first bytes of a rendition are, when it is one the
/// rendition may be: GIF or WebP, animated or not, for the preview and the
/// full size, and any of the four for the still. The provider's
/// `Content-Type` is never read.
pub fn media_kind(rendition: Rendition, head: &[u8]) -> Option<stellarr_embeds::ImageKind> {
    use stellarr_embeds::ImageKind;
    let kind = ImageKind::sniff(head)?;
    match (rendition, kind) {
        (Rendition::Still, _) | (_, ImageKind::Gif | ImageKind::Webp) => Some(kind),
        _ => None,
    }
}

/// How many bytes of a rendition are needed to tell what it is.
pub const SNIFF_BYTES: usize = 32;

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn manifest(value: Value) -> Result<Manifest, ManifestError> {
        parse_manifest(value.to_string().as_bytes())
    }

    fn good() -> Value {
        json!({
            "protocol": 1,
            "name": " My GIFs ",
            "link": "https://gifs.example.com/g/{id}",
            "mediaHosts": ["cdn.example.com"],
            "attribution": { "text": "My GIFs", "url": "https://gifs.example.com" }
        })
    }

    #[test]
    fn a_manifest_that_keeps_every_rule_is_read_and_trimmed() {
        let read = manifest(good()).unwrap();
        assert_eq!(read.name, "My GIFs");
        assert_eq!(read.media_hosts, ["cdn.example.com"]);
        assert_eq!(read.attribution.unwrap().url.as_deref(), Some("https://gifs.example.com"));
        let bare = manifest(json!({"protocol": 1, "name": "x", "link": "https://a.example/?gif={id}"})).unwrap();
        assert!(bare.media_hosts.is_empty() && bare.attribution.is_none());
    }

    #[test]
    fn a_manifest_that_breaks_a_rule_is_refused() {
        let with = |name: &str, value: Value| {
            let mut changed = good();
            changed[name] = value;
            manifest(changed)
        };
        assert!(matches!(with("protocol", json!(2)), Err(ManifestError::Unsupported(_))));
        assert!(matches!(with("protocol", json!("1")), Err(ManifestError::Unsupported(_))));
        assert!(matches!(with("protocol", json!(1.5)), Err(ManifestError::Unsupported(_))));
        for (field, value) in [
            ("name", json!("")),
            ("name", json!("   ")),
            ("name", json!("n".repeat(41))),
            ("link", json!("http://gifs.example.com/g/{id}")),
            ("link", json!("https://{id}.example.com/g")),
            ("link", json!("https://gifs.example.com/g/")),
            ("link", json!("https://gifs.example.com/{id}/{id}")),
            ("link", json!("https://giphy.com/gifs/{id}")),
            ("link", json!("https://WWW.GIPHY.COM/gifs/{id}")),
            ("link", json!("https://user:pw@gifs.example.com/{id}")),
            ("link", json!("https://gifs.example.com/g#{id}")),
            ("mediaHosts", json!(["a.example", "b.example", "c.example", "d.example", "e.example", "f.example", "g.example", "h.example", "i.example"])),
            ("mediaHosts", json!(["CDN.example.com"])),
            ("mediaHosts", json!(["cdn.example.com:443"])),
            ("mediaHosts", json!(["https://cdn.example.com"])),
            ("mediaHosts", json!("cdn.example.com")),
            ("attribution", json!({"text": ""})),
            ("attribution", json!({"text": "x", "url": "http://insecure.example"})),
        ] {
            assert!(matches!(with(field, value.clone()), Err(ManifestError::Invalid(_))), "{field}: {value}");
        }
        assert_eq!(parse_manifest(b"[1]"), Err(ManifestError::NotAManifest));
        assert_eq!(parse_manifest(b"<html>"), Err(ManifestError::NotAManifest));
    }

    #[test]
    fn a_link_of_a_message_matches_the_template_with_an_id_in_its_place() {
        let template = LinkTemplate::parse("https://GIFS.example.com:443/g/{id}?s=1").unwrap();
        let id = |text: &str| template.id_of(&stellarr_embeds::Link::parse(text).unwrap());
        assert_eq!(id("https://gifs.example.com/g/a1B2_c-3?s=1").as_deref(), Some("a1B2_c-3"));
        assert_eq!(id("HTTPS://gifs.EXAMPLE.com/g/abc?s=1").as_deref(), Some("abc"));
        for other in [
            "https://gifs.example.com/g/abc",
            "https://gifs.example.com/g/a/b?s=1",
            "https://gifs.example.com/g/?s=1",
            "http://gifs.example.com/g/abc?s=1",
            "https://gifs.example.com.evil.example/g/abc?s=1",
            "https://gifs.example.com/g/a.b?s=1",
        ] {
            assert_eq!(id(other), None, "{other}");
        }
    }

    fn origin() -> Origin {
        Origin::new("http://10.0.0.5:8080/gifs", &manifest(good()).unwrap()).unwrap()
    }

    #[test]
    fn media_comes_from_the_typed_host_or_a_listed_one_and_nowhere_else() {
        let origin = origin();
        let policy = |address: &str| origin.media_target(address).map(|(_, policy)| policy);
        assert_eq!(policy("http://10.0.0.5:8080/m/a.gif"), Some(AddressPolicy::Anywhere));
        assert_eq!(policy("https://10.0.0.5/m/a.gif"), Some(AddressPolicy::Anywhere));
        assert_eq!(policy("https://cdn.example.com/a.gif?sig=1"), Some(AddressPolicy::PublicOnly));
        for refused in [
            "http://10.0.0.5:9090/m/a.gif",
            "http://cdn.example.com/a.gif",
            "https://other.example.com/a.gif",
            "https://cdn.example.com.evil.example/a.gif",
            "https://user:pw@cdn.example.com/a.gif",
            "ftp://cdn.example.com/a.gif",
            "/relative.gif",
        ] {
            assert_eq!(policy(refused), None, "{refused}");
        }
    }

    #[test]
    fn a_gif_that_breaks_a_rule_is_left_out_of_its_page() {
        let origin = origin();
        let gif = |id: &str, preview: &str| {
            json!({"id": id, "alt": "a cat", "width": 480, "height": 270,
                   "preview": {"url": preview}, "full": {"url": "https://cdn.example.com/f.webp"}})
        };
        let page = json!({"items": [
            gif("ok1", "https://cdn.example.com/p.webp"),
            gif("bad id", "https://cdn.example.com/p.webp"),
            gif("elsewhere", "https://elsewhere.example/p.webp"),
            {"id": "nosize", "preview": {"url": "https://cdn.example.com/p"}, "full": {"url": "https://cdn.example.com/p"}},
            {"id": "nofull", "width": 1, "height": 1, "preview": {"url": "https://cdn.example.com/p"}},
            {"id": "badstill", "width": 1, "height": 1, "preview": {"url": "https://cdn.example.com/p"}, "full": {"url": "https://cdn.example.com/p"}, "still": {"url": "https://x.example/s"}},
            {"id": "alt", "alt": "x".repeat(400), "width": 1, "height": 1, "preview": {"url": "https://cdn.example.com/p"}, "full": {"url": "https://cdn.example.com/p"}},
        ], "offset": 0, "total": 7});
        let read = read_page(&origin, page.to_string().as_bytes(), 0).unwrap();
        let ids: Vec<&str> = read.gifs.iter().map(|gif| gif.id.as_str()).collect();
        assert_eq!(ids, ["ok1", "badstill", "alt"]);
        assert_eq!(read.gifs[1].address(Rendition::Still), None);
        assert_eq!(read.gifs[2].alt.as_ref().unwrap().chars().count(), MAX_ALT);
        assert_eq!((read.offset, read.total), (0, 7));
        assert!(read_page(&origin, b"{}", 0).is_none());
    }

    #[test]
    fn an_id_is_one_to_sixty_four_safe_characters() {
        assert!(is_gif_id("a1B2c3"));
        assert!(is_gif_id("a_-Z"));
        assert!(is_gif_id(&"a".repeat(64)));
        for bad in ["", "a b", "a/b", "a.b", "é", &"a".repeat(65)] {
            assert!(!is_gif_id(bad), "{bad}");
        }
    }

    #[test]
    fn the_kind_of_a_rendition_is_read_from_its_bytes() {
        use stellarr_embeds::ImageKind;
        let mut animated = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\x12\0\0\0".to_vec();
        animated.resize(32, 0);
        let mut still_webp = b"RIFF\0\0\0\0WEBPVP8 ".to_vec();
        still_webp.resize(32, 0);
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
        assert_eq!(media_kind(Rendition::Preview, b"GIF89a...."), Some(ImageKind::Gif));
        assert_eq!(media_kind(Rendition::Full, &animated), Some(ImageKind::Webp));
        assert_eq!(media_kind(Rendition::Preview, &still_webp), Some(ImageKind::Webp));
        assert_eq!(media_kind(Rendition::Preview, png), None);
        assert_eq!(media_kind(Rendition::Still, png), Some(ImageKind::Png));
        assert_eq!(media_kind(Rendition::Still, &still_webp), Some(ImageKind::Webp));
        assert_eq!(media_kind(Rendition::Still, b"<svg xmlns=..."), None);
        assert_eq!(media_kind(Rendition::Preview, b"<html>"), None);
    }
}
