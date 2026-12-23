//! Asks for releases and brings their files.
//!
//! A question names nobody: a plain client's name, no version, no system and
//! no server of the person's, and only what an address carries anyway.

use crate::{
    Digest, Reason, Source, Version,
    manifest::{self, Manifest, Package},
};
use reqwest::{Client, ClientBuilder, Response, StatusCode, header};
use serde::Deserialize;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Seek, SeekFrom, Write},
    path::Path,
    time::Duration,
};
use tokio::sync::watch;

/// How many releases without a package for this copy are passed over.
const TRIED: usize = 5;
/// More than the list of tags has: some 400 bytes a release.
const LONGEST_LIST: u64 = 1024 * 1024;

/// A release this copy can have.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: Version,
    pub date: String,
    /// What this copy takes, unless only the version was asked for.
    pub package: Option<Package>,
    /// The manifest as it came, signature and all: whoever installs the
    /// package checks it again.
    pub manifest: Vec<u8>,
}

/// The connection to the releases.
#[derive(Clone)]
pub struct Fetcher {
    client: Client,
    source: Source,
}

#[derive(Deserialize)]
struct Tag {
    #[serde(rename = "ref")]
    name: String,
}

impl Fetcher {
    /// `client` brings the authorities to trust.
    pub fn new(client: ClientBuilder, source: Source) -> Option<Fetcher> {
        let client = client
            .https_only(source.https)
            .user_agent("Stellarr-Desktop")
            .referer(false)
            .connect_timeout(Duration::from_secs(20))
            .read_timeout(Duration::from_secs(60))
            .build()
            .ok()?;
        Some(Fetcher { client, source })
    }

    /// The newest release after `own` with a package of that kind, or without
    /// a kind the newest of all.
    ///
    /// The tags only say where to look. A draft's files are not there yet, and
    /// a release may come without a package for this system: then the one
    /// before it is taken.
    pub async fn newest(
        &self,
        own: Version,
        kind: Option<&str>,
    ) -> Result<Option<Release>, Reason> {
        let list = self.client.get(&self.source.tags).send().await;
        let list = whole(found(list)?.ok_or(Reason::Network)?, LONGEST_LIST).await?;
        let tags: Vec<Tag> = serde_json::from_slice(&list).map_err(|_| Reason::Network)?;
        let versions = tags.iter().filter_map(|tag| {
            let version = tag.name.strip_prefix("refs/tags/desktop-v")?;
            version.parse::<Version>().ok()
        });
        let mut versions: Vec<_> = versions.filter(|version| *version > own).collect();
        versions.sort_unstable_by(|a, b| b.cmp(a));
        for version in versions.into_iter().take(TRIED) {
            let url = self.source.file(version, manifest::NAME);
            let Some(file) = found(self.client.get(url).send().await)? else {
                continue;
            };
            let file = whole(file, manifest::LARGEST).await?;
            let manifest = Manifest::read(&file, &self.source.keys);
            let manifest = manifest.map_err(|_| Reason::Refused)?;
            // An older release's manifest, put in the place of a newer one's.
            if manifest.version != version {
                return Err(Reason::Refused);
            }
            let package = kind.map(|kind| manifest.package(kind).cloned());
            if package == Some(None) {
                continue;
            }
            return Ok(Some(Release {
                version,
                date: manifest.date,
                package: package.flatten(),
                manifest: file,
            }));
        }
        Ok(None)
    }

    /// Brings a package to `part`, which may hold the beginning of it from an
    /// earlier try, and returns once it is whole and is what the release says.
    /// While `hold` is set nothing is fetched. `progress` hears how much there
    /// is.
    ///
    /// What came stays for the next try, unless it is wrong or fills the disk.
    pub async fn package(
        &self,
        version: Version,
        package: &Package,
        part: &Path,
        hold: &mut watch::Receiver<bool>,
        progress: &mut dyn FnMut(u64),
    ) -> Result<(), Reason> {
        let brought = self.bring(version, package, part, hold, progress).await;
        let brought = brought.and_then(|()| check(part, package));
        if let Err(Reason::Refused | Reason::Space) = brought {
            let _ = fs::remove_file(part);
        }
        brought
    }

    async fn bring(
        &self,
        version: Version,
        package: &Package,
        part: &Path,
        hold: &mut watch::Receiver<bool>,
        progress: &mut dyn FnMut(u64),
    ) -> Result<(), Reason> {
        let url = self.source.file(version, &package.file);
        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(part)?;
        let mut have = file.seek(SeekFrom::End(0))?;
        if have > package.size {
            have = empty(&mut file)?;
        }
        progress(have);
        while have < package.size {
            if hold.wait_for(|hold| !hold).await.is_err() {
                return Err(Reason::Network);
            }
            let mut ask = self.client.get(&url);
            if have > 0 {
                ask = ask.header(header::RANGE, format!("bytes={have}-"));
            }
            let mut answer = found(ask.send().await)?.ok_or(Reason::Network)?;
            // A server that does not go on where it was asked to starts over.
            if have > 0 && !goes_on(&answer, have) {
                if answer.status() == StatusCode::PARTIAL_CONTENT {
                    return Err(Reason::Network);
                }
                have = empty(&mut file)?;
            }
            loop {
                let chunk = tokio::select! {
                    chunk = answer.chunk() => chunk,
                    // The connection closes, and the rest is asked for anew.
                    _ = hold.wait_for(|hold| *hold) => break,
                };
                let Some(chunk) = chunk.map_err(|_| Reason::Network)? else {
                    if have < package.size {
                        return Err(Reason::Network);
                    }
                    break;
                };
                if chunk.len() as u64 > package.size - have {
                    return Err(Reason::Refused);
                }
                file.write_all(&chunk)?;
                have += chunk.len() as u64;
                progress(have);
            }
        }
        // On the disk before anything is said to be ready.
        Ok(file.sync_all()?)
    }
}

/// Starts the file over. It has no bytes then.
fn empty(file: &mut File) -> io::Result<u64> {
    file.set_len(0)?;
    file.rewind()?;
    Ok(0)
}

/// Whether the file is the release's, to the byte.
pub(crate) fn check(file: &Path, package: &Package) -> Result<(), Reason> {
    let mut file = File::open(file)?;
    let copied = Digest::copy(&mut file, &mut io::sink(), package.size);
    match copied {
        Ok(copied) if copied == (package.sha256, package.size) => Ok(()),
        Err(error) if error.kind() != io::ErrorKind::FileTooLarge => Err(error.into()),
        _ => Err(Reason::Refused),
    }
}

/// The answer, or `None` when there is no such file.
fn found(answer: reqwest::Result<Response>) -> Result<Option<Response>, Reason> {
    let answer = answer.map_err(|_| Reason::Network)?;
    match answer.status() {
        StatusCode::OK | StatusCode::PARTIAL_CONTENT => Ok(Some(answer)),
        StatusCode::NOT_FOUND => Ok(None),
        StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS => Err(Reason::Limited),
        // The file ends before what is here of it, so that is of another one.
        StatusCode::RANGE_NOT_SATISFIABLE => Err(Reason::Refused),
        _ => Err(Reason::Network),
    }
}

/// Whether the answer is the file from byte `have` on.
fn goes_on(answer: &Response, have: u64) -> bool {
    let range = answer.headers().get(header::CONTENT_RANGE);
    let range = range.and_then(|range| range.to_str().ok());
    answer.status() == StatusCode::PARTIAL_CONTENT
        && range.is_some_and(|range| range.starts_with(&format!("bytes {have}-")))
}

/// All of a small answer.
async fn whole(mut answer: Response, most: u64) -> Result<Vec<u8>, Reason> {
    let mut bytes = vec![];
    while let Some(chunk) = answer.chunk().await.map_err(|_| Reason::Network)? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() as u64 > most {
            return Err(Reason::Refused);
        }
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Keys,
        manifest::tests::{Signer, body},
        testing::{Folder, Reply, Server},
    };

    const KIND: &str = "linux-x64-appimage";
    const NOW: Version = Version(0, 1, 1);

    fn source(server: &Server) -> Source {
        Source {
            tags: format!("{}/tags", server.address),
            files: format!("{}/files", server.address),
            keys: Keys::read(&Signer::new(1).public()),
            https: false,
            version: None,
        }
    }

    fn fetcher(source: Source) -> Fetcher {
        Fetcher::new(Client::builder().no_proxy(), source).unwrap()
    }

    fn wait<T>(work: impl Future<Output = T>) -> T {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        runtime.unwrap().block_on(work)
    }

    fn tags(versions: &[&str]) -> Reply {
        let tags = versions.iter().map(|version| {
            format!(r#"{{"ref":"refs/tags/desktop-v{version}","url":"x","object":{{"sha":"x"}}}}"#)
        });
        let tags = tags.collect::<Vec<_>>().join(",");
        Reply::Whole(format!("[{tags}]").into())
    }

    fn signed(version: &str, kind: &str) -> Reply {
        let body = body(version, kind, "Stellarr.AppImage", b"a package");
        Reply::Whole(Signer::new(1).sign(&body).into())
    }

    /// What `newest` says of releases answered for by `reply`.
    fn newest(reply: fn(&str) -> Reply) -> Result<Option<Version>, Reason> {
        let server = Server::new(move |path, _| reply(path));
        let newest = wait(fetcher(source(&server)).newest(NOW, Some(KIND)));
        newest.map(|release| release.map(|release| release.version))
    }

    #[test]
    fn the_newest_release_with_a_package_for_this_copy_is_found() {
        const FILE: &str = "stellarr-desktop-update.json";
        let found = newest(|path| match path {
            // By number, not in the order of the list or of the letters.
            "/tags" => tags(&[
                "0.10.0",
                "0.1.0",
                "0.1.1",
                "0.12.0",
                "0.11.0",
                "0.9.0",
                "1.0.0-rc.1",
            ]),
            // A draft: its files are not there yet.
            p if p == format!("/files/desktop-v0.12.0/{FILE}") => Reply::Status(404),
            // Nothing for this system.
            p if p == format!("/files/desktop-v0.11.0/{FILE}") => signed("0.11.0", "macos-arm64"),
            p if p == format!("/files/desktop-v0.10.0/{FILE}") => signed("0.10.0", KIND),
            p => panic!("asked for {p}"),
        });
        assert_eq!(found, Ok(Some(Version(0, 10, 0))));
    }

    #[test]
    fn nothing_older_or_the_same_is_even_asked_for() {
        let found = newest(|path| match path {
            "/tags" => tags(&["0.1.0", "0.1.1", "0.0.9"]),
            p => panic!("asked for {p}"),
        });
        assert_eq!(found, Ok(None));
        assert_eq!(newest(|_| tags(&[])), Ok(None));
    }

    #[test]
    fn a_release_nobody_here_vouches_for_is_refused() {
        // Signed with another key.
        let refused = newest(|path| match path {
            "/tags" => tags(&["0.2.0"]),
            _ => {
                let body = body("0.2.0", KIND, "Stellarr.AppImage", b"a package");
                Reply::Whole(Signer::new(2).sign(&body).into())
            }
        });
        assert_eq!(refused, Err(Reason::Refused));
        // An older one's manifest under a newer tag.
        let older = newest(|path| match path {
            "/tags" => tags(&["0.3.0"]),
            _ => signed("0.2.0", KIND),
        });
        assert_eq!(older, Err(Reason::Refused));
        let endless = newest(|path| match path {
            "/tags" => tags(&["0.3.0"]),
            _ => Reply::Whole(vec![b'a'; 1 << 20]),
        });
        assert_eq!(endless, Err(Reason::Refused));
    }

    #[test]
    fn what_keeps_an_answer_away_is_told_apart() {
        assert_eq!(newest(|_| Reply::Status(403)), Err(Reason::Limited));
        assert_eq!(newest(|_| Reply::Status(429)), Err(Reason::Limited));
        assert_eq!(newest(|_| Reply::Status(500)), Err(Reason::Network));
        assert_eq!(newest(|_| Reply::Status(404)), Err(Reason::Network));
        assert_eq!(
            newest(|_| Reply::Whole(b"<html>".into())),
            Err(Reason::Network)
        );
        // Nobody listens there any more.
        let gone = source(&Server::new(|_, _| Reply::Status(200)));
        let gone = Source {
            tags: "http://127.0.0.1:1/tags".into(),
            ..gone
        };
        let none = wait(fetcher(gone).newest(NOW, None));
        assert_eq!(none, Err(Reason::Network));
    }

    #[test]
    fn a_question_names_nobody() {
        let server = Server::new(|path, _| match path {
            "/tags" => tags(&["0.2.0"]),
            _ => signed("0.2.0", KIND),
        });
        wait(fetcher(source(&server)).newest(NOW, Some(KIND))).unwrap();
        for asked in server.asked() {
            let lines = asked.lines().skip(1).filter(|line| !line.is_empty());
            let lines = lines.filter(|line| !line.to_lowercase().starts_with("host: "));
            let mut lines: Vec<_> = lines.map(|line| line.to_lowercase()).collect();
            lines.sort();
            assert_eq!(lines, ["accept: */*", "user-agent: stellarr-desktop"]);
        }
    }

    #[test]
    fn a_published_build_uses_no_open_connection() {
        let server = Server::new(|_, _| tags(&["0.2.0"]));
        let source = Source {
            https: true,
            ..source(&server)
        };
        let refused = wait(fetcher(source).newest(NOW, None));
        assert_eq!(refused, Err(Reason::Network));
        assert!(server.asked().is_empty());
    }

    /// Bytes that no two places have the same of.
    fn bytes() -> Vec<u8> {
        (0..100_000u32).flat_map(u32::to_le_bytes).collect()
    }

    fn package() -> Package {
        Package {
            file: "Stellarr.AppImage".into(),
            size: 400_000,
            sha256: Digest::of(&bytes()),
        }
    }

    /// One try to bring that package to `part`.
    fn bring(server: &Server, part: &Path) -> Result<(), Reason> {
        let (_keep, mut hold) = watch::channel(false);
        let mut last = 0;
        let mut progress = |have| {
            assert!(have >= last || have == 0);
            last = have;
        };
        let fetcher = fetcher(source(server));
        let version = Version(0, 2, 0);
        wait(fetcher.package(version, &package(), part, &mut hold, &mut progress))
    }

    #[test]
    fn a_package_comes_whole_also_after_a_break() {
        let folder = Folder::new();
        let part = folder.path("part");
        let server = Server::new(|path, from| {
            assert_eq!(path, "/files/desktop-v0.2.0/Stellarr.AppImage");
            match from {
                0 => Reply::Cut(bytes(), 150_000),
                from => Reply::Rest(bytes(), from),
            }
        });
        assert_eq!(bring(&server, &part), Err(Reason::Network));
        let have = fs::metadata(&part).unwrap().len();
        assert!(have > 0 && have < 400_000, "{have}");
        assert_eq!(bring(&server, &part), Ok(()));
        assert!(fs::read(&part).unwrap() == bytes());
        let asked = server.asked();
        assert_eq!(asked.len(), 2);
        assert!(asked[1].contains(&format!("bytes={have}-")));
        // It is all there: nothing more is asked for.
        assert_eq!(bring(&server, &part), Ok(()));
        assert_eq!(server.asked().len(), 2);
    }

    #[test]
    fn a_server_that_starts_over_is_followed() {
        let folder = Folder::new();
        let part = folder.path("part");
        fs::write(&part, &bytes()[..1000]).unwrap();
        let server = Server::new(|_, _| Reply::Whole(bytes()));
        assert_eq!(bring(&server, &part), Ok(()));
        assert!(fs::read(&part).unwrap() == bytes());
    }

    #[test]
    fn a_changed_package_is_refused_and_does_not_stay() {
        let folder = Folder::new();
        let part = folder.path("part");
        let changed = Server::new(|_, _| {
            let mut bytes = bytes();
            bytes[200_000] ^= 1;
            Reply::Whole(bytes)
        });
        assert_eq!(bring(&changed, &part), Err(Reason::Refused));
        assert!(!part.exists());
        let longer = Server::new(|_, _| Reply::Whole([bytes(), vec![0]].concat()));
        assert_eq!(bring(&longer, &part), Err(Reason::Refused));
        assert!(!part.exists());
        // The beginning of something else, and the right rest.
        fs::write(&part, vec![0; 1000]).unwrap();
        let rest = Server::new(|_, from| Reply::Rest(bytes(), from));
        assert_eq!(bring(&rest, &part), Err(Reason::Refused));
        assert!(!part.exists());
        // More than the package has: it begins anew.
        fs::write(&part, vec![0; 500_000]).unwrap();
        let whole = Server::new(|_, _| Reply::Whole(bytes()));
        assert_eq!(bring(&whole, &part), Ok(()));
    }

    #[test]
    fn a_place_that_takes_no_file_is_named() {
        let folder = Folder::new();
        let server = Server::new(|_, _| Reply::Whole(bytes()));
        let missing = folder.path("missing").join("part");
        assert_eq!(bring(&server, &missing), Err(Reason::Folder));
        assert!(server.asked().is_empty());
        #[cfg(target_os = "linux")]
        {
            // A disk that is always full, by a link that may be deleted.
            let part = folder.path("part");
            std::os::unix::fs::symlink("/dev/full", &part).unwrap();
            assert_eq!(bring(&server, &part), Err(Reason::Space));
            assert!(fs::symlink_metadata(&part).is_err());
        }
    }

    #[test]
    fn nothing_is_fetched_while_it_is_held() {
        let folder = Folder::new();
        let part = folder.path("part");
        // Gives half, and keeps the connection open.
        let server = Server::new(|_, from| match from {
            0 => Reply::Stall(bytes(), 200_000),
            from => Reply::Rest(bytes(), from),
        });
        let fetcher = fetcher(source(&server));
        let (set, mut hold) = watch::channel(true);
        wait(async {
            let package = package();
            let (seen, mut look) = watch::channel(0);
            let mut progress = |have| {
                seen.send_replace(have);
            };
            let version = Version(0, 2, 0);
            let bring = fetcher.package(version, &package, &part, &mut hold, &mut progress);
            let control = async {
                tokio::time::sleep(Duration::from_millis(200)).await;
                assert!(server.asked().is_empty());
                set.send_replace(false);
                look.wait_for(|have| *have == 200_000).await.unwrap();
                set.send_replace(true);
                tokio::time::sleep(Duration::from_millis(200)).await;
                assert_eq!(server.asked().len(), 1);
                set.send_replace(false);
            };
            let (brought, ()) = tokio::join!(bring, control);
            assert_eq!(brought, Ok(()));
        });
        assert!(fs::read(&part).unwrap() == bytes());
        assert!(server.asked()[1].contains("bytes=200000-"));
    }
}
