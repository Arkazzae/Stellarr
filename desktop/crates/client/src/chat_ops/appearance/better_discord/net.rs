//! Fetching what a theme names, straight from where it lies. A theme is
//! somebody else's text and picks the addresses, so a request goes over HTTPS
//! to a public address only, on every redirect too, and carries no cookie, no
//! session and nothing about the person or their server. What may be asked
//! for, and how much of it, is what the server allows the web client
//! (api/crates/server/src/theme_sources).
use super::sheet::Sheet;
use reqwest::{
    Client, Response,
    dns::{Addrs, Name, Resolve, Resolving},
    header, redirect,
};
use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::Arc,
    time::Duration,
};
use tokio::time::{Instant, timeout_at};
use url::{Host, Url};

const REDIRECTS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Css,
    /// The BetterDiscord store and GitHub's search and file lists.
    Catalog,
    Picture,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Trouble {
    Missing,
    RateLimited,
    TooLarge,
    Other,
}
#[derive(Debug)]
pub(super) struct Answer {
    pub body: Vec<u8>,
    /// Where it came from in the end.
    pub url: Url,
}

impl Kind {
    fn limit(self) -> usize {
        match self {
            Self::Css => super::LIMIT,
            Self::Catalog => 7 * 1024 * 1024,
            Self::Picture => 25 * 1024 * 1024,
        }
    }
    /// A picture comes over the person's own line, so it gets longer.
    fn patience(self) -> Duration {
        Duration::from_secs(if self == Self::Picture { 60 } else { 12 })
    }
    pub fn allows(self, url: &Url) -> bool {
        let public = match url.host() {
            Some(Host::Domain(_)) => true, // Judged once it is resolved.
            Some(Host::Ipv4(address)) => is_public(address.into()),
            Some(Host::Ipv6(address)) => is_public(address.into()),
            None => false,
        };
        public
            && url.scheme() == "https"
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && url.as_str().len() <= 4096
            && (self != Self::Catalog || listed(url))
    }
    fn takes(self, content: &str) -> bool {
        match self {
            Self::Css => matches!(
                content,
                "" | "text/css" | "text/plain" | "application/octet-stream"
            ),
            Self::Catalog => content == "application/json",
            Self::Picture => matches!(
                content,
                "" | "application/octet-stream"
                    | "image/jpeg"
                    | "image/png"
                    | "image/webp"
                    | "image/gif"
                    | "image/avif"
            ),
        }
    }
}
fn listed(url: &Url) -> bool {
    let path: Vec<_> = url.path().split('/').collect();
    match url.host_str() {
        Some("api.betterdiscord.app") => {
            matches!(path[..], ["", "v3", "store", entry] if !entry.is_empty())
        }
        Some("api.github.com") => matches!(
            path[..],
            ["", "search", "repositories"] | ["", "repos", _, _, "git", "trees", _]
        ),
        _ => false,
    }
}

type Block4 = (Ipv4Addr, u32);
type Block6 = (Ipv6Addr, u32);
/// Private, loopback, link-local, shared, documentation, benchmarking,
/// multicast and future use.
const RESERVED4: [Block4; 14] = [
    (Ipv4Addr::new(0, 0, 0, 0), 8),
    (Ipv4Addr::new(10, 0, 0, 0), 8),
    (Ipv4Addr::new(100, 64, 0, 0), 10),
    (Ipv4Addr::new(127, 0, 0, 0), 8),
    (Ipv4Addr::new(169, 254, 0, 0), 16),
    (Ipv4Addr::new(172, 16, 0, 0), 12),
    (Ipv4Addr::new(192, 0, 0, 0), 24),
    (Ipv4Addr::new(192, 0, 2, 0), 24),
    (Ipv4Addr::new(192, 88, 99, 0), 24),
    (Ipv4Addr::new(192, 168, 0, 0), 16),
    (Ipv4Addr::new(198, 18, 0, 0), 15),
    (Ipv4Addr::new(198, 51, 100, 0), 24),
    (Ipv4Addr::new(203, 0, 113, 0), 24),
    (Ipv4Addr::new(224, 0, 0, 0), 3),
];
/// The same, and the forms that hide an IPv4 address which nobody judges:
/// IPv4-compatible, Teredo (in 2001::/23) and 6to4.
const RESERVED6: [Block6; 12] = [
    (Ipv6Addr::UNSPECIFIED, 96),
    (Ipv6Addr::new(0x0100, 0, 0, 0, 0, 0, 0, 0), 16),
    (Ipv6Addr::new(0x2001, 0, 0, 0, 0, 0, 0, 0), 23),
    (Ipv6Addr::new(0x2001, 0x0db8, 0, 0, 0, 0, 0, 0), 32),
    (Ipv6Addr::new(0x2002, 0, 0, 0, 0, 0, 0, 0), 16),
    (Ipv6Addr::new(0x5f00, 0, 0, 0, 0, 0, 0, 0), 16),
    (Ipv6Addr::new(0x3fff, 0, 0, 0, 0, 0, 0, 0), 20),
    (Ipv6Addr::new(0x0064, 0xff9b, 1, 0, 0, 0, 0, 0), 48),
    (Ipv6Addr::new(0xfc00, 0, 0, 0, 0, 0, 0, 0), 7),
    (Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 0), 10),
    (Ipv6Addr::new(0xfec0, 0, 0, 0, 0, 0, 0, 0), 10),
    (Ipv6Addr::new(0xff00, 0, 0, 0, 0, 0, 0, 0), 8),
];
/// Whether an address is out on the internet. An IPv6 address made to stand
/// for an IPv4 one (mapped, translated, NAT64) is judged by the one inside.
pub(super) fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => !RESERVED4
            .iter()
            .any(|(first, bits)| (address.to_bits() ^ first.to_bits()) >> (32 - bits) == 0),
        IpAddr::V6(address) => {
            let all = address.to_bits();
            match all >> 32 {
                0xffff | 0xffff_0000 | 0x0064_ff9b_0000_0000_0000_0000 => {
                    is_public(Ipv4Addr::from_bits(all as u32).into())
                }
                _ => !RESERVED6
                    .iter()
                    .any(|(first, bits)| (all ^ first.to_bits()) >> (128 - bits) == 0),
            }
        }
    }
}
/// Resolves a name to its public addresses, and to nothing when it has none.
/// The connection is made to these very addresses, so a name that answers
/// differently the next time gains nothing.
struct PublicOnly;
impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found = public(tokio::net::lookup_host((name.as_str(), 0)).await?);
            if found.is_empty() {
                return Err("no public address".into());
            }
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}
pub(super) fn public(found: impl Iterator<Item = SocketAddr>) -> Vec<SocketAddr> {
    found.filter(|address| is_public(address.ip())).collect()
}

/// A client of its own, so nothing the signed-in one carries comes along.
pub(super) struct Net(Client);
impl Net {
    pub fn new() -> Option<Self> {
        Client::builder()
            // GitHub answers no request without one. It names no app.
            .user_agent("theme-reader")
            .dns_resolver(Arc::new(PublicOnly))
            // A proxy would resolve names itself, unjudged.
            .no_proxy()
            .redirect(redirect::Policy::none())
            .referer(false)
            .https_only(true)
            .build()
            .ok()
            .map(Self)
    }
    pub async fn fetch(
        &self,
        url: Url,
        kind: Kind,
        until: Option<Instant>,
    ) -> Result<Answer, Trouble> {
        let end = Instant::now() + kind.patience();
        let end = until.map_or(end, |until| until.min(end));
        timeout_at(end, self.follow(url, kind))
            .await
            .unwrap_or(Err(Trouble::Other))
    }
    async fn follow(&self, mut url: Url, kind: Kind) -> Result<Answer, Trouble> {
        for _ in 0..=REDIRECTS {
            if !kind.allows(&url) {
                return Err(Trouble::Other);
            }
            let request = self.0.get(url.clone()).send();
            let response = request.await.map_err(|_| Trouble::Other)?;
            if !response.status().is_redirection() {
                let body = body(response, kind).await?;
                return Ok(Answer { body, url });
            }
            url = response
                .headers()
                .get(header::LOCATION)
                .and_then(|next| url.join(std::str::from_utf8(next.as_bytes()).ok()?).ok())
                .ok_or(Trouble::Other)?;
        }
        Err(Trouble::Other)
    }
}
async fn body(mut response: Response, kind: Kind) -> Result<Vec<u8>, Trouble> {
    let text = |name: &str| {
        let value = response.headers().get(name)?;
        Some(value.to_str().ok()?.trim().to_ascii_lowercase())
    };
    match response.status().as_u16() {
        200..=299 => {}
        404 | 410 => return Err(Trouble::Missing),
        429 => return Err(Trouble::RateLimited),
        403 if text("x-ratelimit-remaining").as_deref() == Some("0") => {
            return Err(Trouble::RateLimited);
        }
        _ => return Err(Trouble::Other),
    }
    let content = text("content-type").unwrap_or_default();
    let content = content.split(';').next().unwrap_or_default().trim();
    let packed = text("content-encoding").is_some_and(|how| how != "identity");
    if packed || !kind.takes(content) {
        return Err(Trouble::Other);
    }
    let limit = kind.limit();
    if response.content_length().is_some_and(|n| n > limit as u64) {
        return Err(Trouble::TooLarge);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Trouble::Other)? {
        if body.len() + chunk.len() > limit {
            return Err(Trouble::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// Where a theme's stylesheets come from.
pub(super) enum Shelf<'a> {
    Web {
        net: &'a Net,
        until: Instant,
        /// The theme's own file, once it is known.
        release: Option<Url>,
    },
    /// Address, text and where it came from in the end.
    #[cfg(test)]
    Kept(Vec<(&'static str, String, &'static str)>),
}
impl<'a> Shelf<'a> {
    pub fn web(net: &'a Net, until: Instant) -> Self {
        Self::Web {
            net,
            until,
            release: None,
        }
    }
    /// The theme's own file. What it imports is then looked for beside it.
    pub async fn main(&mut self, url: Url) -> Result<Sheet, Trouble> {
        let sheet = self.fetch(&url).await?;
        match self {
            Self::Web { release, .. } => *release = Some(sheet.url.clone()),
            #[cfg(test)]
            Self::Kept(_) => {}
        }
        Ok(sheet)
    }
    pub async fn sheet(&self, url: &Url) -> Option<Sheet> {
        self.fetch(url).await.ok()
    }
    async fn fetch(&self, url: &Url) -> Result<Sheet, Trouble> {
        match self {
            Self::Web {
                net,
                until,
                release,
            } => {
                let url = canonical(url);
                let mut found = net.fetch(url.clone(), Kind::Css, Some(*until)).await;
                if let (Err(Trouble::Missing), Some(release)) = (&found, release)
                    && let Some(archived) = released(&url, release)
                {
                    found = net.fetch(archived, Kind::Css, Some(*until)).await;
                }
                let found = found?;
                let text = String::from_utf8_lossy(&found.body).into_owned();
                let text = text.trim_start_matches('\u{feff}');
                // A page that says the file is not there, sent as text.
                if text.trim_start().starts_with('<') {
                    return Err(Trouble::Other);
                }
                Ok(Sheet {
                    text: text.to_owned(),
                    url: found.url,
                })
            }
            #[cfg(test)]
            Self::Kept(sheets) => sheets
                .iter()
                .find(|(address, ..)| *address == url.as_str())
                .map(|(_, text, found)| Sheet {
                    text: text.clone(),
                    url: found.parse().unwrap(),
                })
                .ok_or(Trouble::Missing),
        }
    }
}

const RAW: &str = "raw.githubusercontent.com";
/// RawGit is gone; it served the owner, repository, ref and path that GitHub
/// Raw does.
pub(super) fn canonical(url: &Url) -> Url {
    let mut url = url.clone();
    if matches!(url.host_str(), Some("rawgit.com" | "cdn.rawgit.com")) {
        _ = url.set_host(Some(RAW));
    }
    url
}
/// A file missing from GitHub Pages, in the commit the theme was released
/// from.
pub(super) fn released(url: &Url, release: &Url) -> Option<Url> {
    if release.host_str() != Some(RAW) || url.scheme() != "https" {
        return None;
    }
    let mut parts = release.path_segments()?;
    let (owner, repo, commit) = (parts.next()?, parts.next()?, parts.next()?);
    let (project, path) = url.path().strip_prefix('/')?.split_once('/')?;
    let exact = commit.len() == 40 && commit.bytes().all(|b| b.is_ascii_hexdigit());
    if !exact
        || url.host_str()? != format!("{}.github.io", owner.to_ascii_lowercase())
        || !repo.eq_ignore_ascii_case(project)
    {
        return None;
    }
    Url::parse(&format!("https://{RAW}/{owner}/{repo}/{commit}/{path}")).ok()
}
