//! Whether the server is older than this app expects, so that the app can say
//! why something is missing on it.
//!
//! A server names its version to anyone in `/.well-known/stellarr/client`,
//! which the sign-in page reads anyway. Only a clear answer counts: a server
//! that is slow, fails or stands behind a proxy that answers for it is not an
//! old one, and nothing is said of it. A server built from source without a
//! version tells none; that one is old when it does not know what
//! [EXPECTED] has had since 0.6.2, the GIF search.
use crate::{Event, Output, http::Api, journal};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Mutex,
};
use tokio::sync::watch;

/// The oldest server this app is made for. The release notes name the same.
pub const EXPECTED: Version = Version(0, 7, 0);
/// What every server built from source without a version calls itself, new or
/// old: the version its workspace has stood at since the start.
const UNNUMBERED: Version = Version(0, 1, 0);

/// The version of a server's release.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Version(pub u32, pub u32, pub u32);

impl Version {
    /// Reads `0.7.0`. A pre-release such as `0.7.0-rc.1` counts as the
    /// release it leads to, and what a build adds after a plus sign is not
    /// part of the version.
    pub fn read(text: &str) -> Option<Self> {
        let mut parts = text.split(['-', '+']).next()?.split('.');
        let mut part = || {
            let digits = parts.next()?;
            let plain = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
            plain.then(|| digits.parse().ok()).flatten()
        };
        let version = Self(part()?, part()?, part()?);
        parts.next().is_none().then_some(version)
    }
}
impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// How a server's age compares with what this app expects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Age {
    /// Older than [EXPECTED], with the version when it names one.
    Older(Option<Version>),
    Right,
}
impl Age {
    fn of(version: Version) -> Self {
        if version < EXPECTED {
            Self::Older(Some(version))
        } else {
            Self::Right
        }
    }
}

/// What the servers asked in this run turned out to be, by origin: a server
/// that is new enough is not asked again.
static KNOWN: Mutex<BTreeMap<String, Age>> = Mutex::new(BTreeMap::new());

fn known(origin: &str) -> Option<Age> {
    KNOWN.lock().ok()?.get(origin).copied()
}
fn remember(origin: &str, age: Age) {
    if let Ok(mut known) = KNOWN.lock() {
        known.insert(origin.to_owned(), age);
    }
}

/// The version `about` names, the answer of `/.well-known/stellarr/client`,
/// which the log gets too.
fn named(about: &Value) -> Option<Version> {
    let version = Version::read(about["serverVersion"].as_str()?);
    let version = version.filter(|v| *v != UNNUMBERED);
    let told = version.map_or("none".into(), |version| version.to_string());
    journal::fact(journal::Fact::Server, told);
    version
}

/// The version of the instance at `origin` when it is too old, from what the
/// sign-in page has just read of it.
pub(crate) fn older(origin: &str, about: &Value) -> Option<Version> {
    let age = Age::of(named(about)?);
    remember(origin, age);
    match age {
        Age::Older(version) => version,
        Age::Right => None,
    }
}

/// Asks the server. None when it gives no clear answer.
async fn ask(api: &Api) -> Option<Age> {
    let about = format!("{}/.well-known/stellarr/client", api.origin);
    let about: Value = crate::http::read(api.client.get(about)).await.ok()?;
    if about["product"] != "stellarr" {
        return None;
    }
    if let Some(version) = named(&about) {
        return Some(Age::of(version));
    }
    let gifs = api.client.get(format!("{}/api/config/gifs", api.origin));
    let answer = api.session(gifs).send().await.ok()?;
    match answer.status().as_u16() {
        404 => Some(Age::Older(None)),
        200..=299 => Some(Age::Right),
        _ => None,
    }
}

/// Tells the app when the server is older than it expects, and when it no
/// longer is. Asks once a session opens and again each time the lost
/// connection is `back`, as an update restarts the server.
pub(crate) async fn serve(api: Api, mut back: watch::Receiver<()>, out: &Output) {
    let mut told = known(&api.origin);
    if let Some(age @ Age::Older(_)) = told {
        out.emit(Event::ServerAge(age)).await;
    }
    loop {
        if told != Some(Age::Right)
            && let Some(age) = ask(&api).await
            && told != Some(age)
        {
            remember(&api.origin, age);
            // Nothing was said of a server that is new enough from the start.
            if told.is_some() || age != Age::Right {
                out.emit(Event::ServerAge(age)).await;
            }
            told = Some(age);
        }
        if told == Some(Age::Right) || back.changed().await.is_err() {
            return;
        }
    }
}

/// What the app's notice was closed for. It stays closed until either
/// changes.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Closed {
    app: String,
    server: Option<Version>,
}
impl Closed {
    fn now(server: Option<Version>) -> Self {
        Self {
            app: crate::http::VERSION.into(),
            server,
        }
    }
}

/// Where it is kept that the notice about the server at `address` was
/// closed, beside the app's other settings.
pub fn location(address: &str) -> Option<PathBuf> {
    let origin = crate::http::origin(address).ok()?;
    Some(under(&crate::system::config_dir()?, &origin))
}
fn under(settings: &Path, origin: &str) -> PathBuf {
    let name = ring::digest::digest(&ring::digest::SHA256, origin.as_bytes());
    let name = data_encoding::HEXLOWER.encode(&name.as_ref()[..16]);
    settings.join("server-notices").join(format!("{name}.json"))
}
/// Whether the notice was closed for this app and this version of the server.
pub fn closed(path: &Path, server: Option<Version>) -> bool {
    crate::layout::read::<Closed>(path) == Closed::now(server)
}
/// Keeps it closed for them.
pub fn close(path: &Path, server: Option<Version>) -> std::io::Result<()> {
    crate::layout::keep(path, Closed::now(server))
}

#[cfg(test)]
mod tests;
