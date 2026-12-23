//! The models' files: fetched from the person's server, which may be
//! anybody's, and kept under their hash. Nothing is written that is not the
//! very file the app was built with the hash of.
use super::Kept;
use crate::{beside::Beside, http::Api, voice::preferences::replace};
use reqwest::Client;
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};
use stellarr_translate::{File, Pair};
use tokio::{sync::watch, time::timeout};

/// How long the server may send nothing.
const SILENCE: Duration = Duration::from_secs(30);
/// Long enough for the largest file over the slowest line worth waiting for.
const LONGEST: Duration = Duration::from_secs(60 * 60);

/// Why a model did not come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fault {
    /// The server has no such file or another one: asking again brings the
    /// same.
    Other,
    /// The line broke, the server is busy, or the disk took no more.
    Lost,
}

/// Where the files come from and where they are kept.
#[derive(Clone)]
pub(super) struct Source {
    client: Client,
    /// The address they are under, with a slash at its end.
    address: String,
    /// None when the system names no folder for the app's data.
    dir: Option<PathBuf>,
    files: fn(Pair) -> &'static [File; 3],
}

impl Source {
    pub fn new(api: &Api, dir: Option<PathBuf>, files: fn(Pair) -> &'static [File; 3]) -> Self {
        Self {
            client: api.client.clone(),
            address: format!("{}/bergamot-models/", api.origin),
            dir,
            files,
        }
    }
    pub fn size(&self, pair: Pair) -> u64 {
        (self.files)(pair).iter().map(|file| file.size).sum()
    }
    pub fn paths(&self, pair: Pair) -> [Kept; 3] {
        let dir = self.dir.clone().unwrap_or_default();
        (self.files)(pair).map(|file| Kept {
            path: dir.join(file.sha256),
            file,
        })
    }
    /// Whether all of a model is here. What is in the files is read again
    /// before they are used.
    pub fn check(&self, pair: Pair) -> Beside<bool> {
        let (paths, dir) = (self.paths(pair), self.dir.is_some());
        Beside::ask(async move {
            let look = move || dir && paths.iter().all(is_here);
            tokio::task::spawn_blocking(look).await.unwrap_or(false)
        })
    }
    /// Fetches what is missing of a model and counts the bytes that are in.
    pub fn fetch(&self, pair: Pair, count: watch::Sender<u64>) -> Beside<Result<(), Fault>> {
        let source = self.clone();
        Beside::ask(async move { source.bring(pair, &count).await })
    }

    async fn bring(&self, pair: Pair, count: &watch::Sender<u64>) -> Result<(), Fault> {
        let dir = self.dir.clone().ok_or(Fault::Lost)?;
        let known = Pair::ALL.map(|pair| (self.files)(pair).as_slice()).concat();
        on_disk(move || tidy(&dir, &known)).await?;
        let mut before = 0;
        for kept in self.paths(pair) {
            let look = kept.clone();
            if !on_disk(move || Ok(is_here(&look))).await? {
                let got = |n| _ = count.send_replace(before + n);
                let bytes = self.download(&kept.file, got).await?;
                let to = kept.path;
                on_disk(move || replace(&to, &bytes)).await?;
            }
            before += kept.file.size;
            count.send_replace(before);
        }
        Ok(())
    }

    /// One file, all of it and nothing else. The size is known beforehand, so
    /// a server that goes on sending is cut off there.
    async fn download(&self, file: &File, got: impl Fn(u64)) -> Result<Vec<u8>, Fault> {
        // Anyone may read these, so the session stays out of it.
        let request = self.client.get(format!("{}{}", self.address, file.path));
        let sent = timeout(SILENCE, request.timeout(LONGEST).send()).await;
        let mut response = sent.map_err(|_| Fault::Lost)?.map_err(|_| Fault::Lost)?;
        match response.status().as_u16() {
            200 => {}
            408 | 429 | 500..=599 => return Err(Fault::Lost),
            _ => return Err(Fault::Other),
        }
        // An old server answers an unknown address with its own page.
        if (response.content_length()).is_some_and(|length| length != file.size) {
            return Err(Fault::Other);
        }
        let mut bytes = Vec::with_capacity(file.size as usize);
        loop {
            let piece = timeout(SILENCE, response.chunk()).await;
            let piece = piece.map_err(|_| Fault::Lost)?.map_err(|_| Fault::Lost)?;
            let Some(piece) = piece else { break };
            if (bytes.len() + piece.len()) as u64 > file.size {
                return Err(Fault::Other);
            }
            bytes.extend_from_slice(&piece);
            got(bytes.len() as u64);
        }
        if is_file(&bytes, file) {
            Ok(bytes)
        } else {
            Err(Fault::Other)
        }
    }
}

async fn on_disk<T: Send + 'static>(
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> Result<T, Fault> {
    let done = tokio::task::spawn_blocking(work).await;
    done.map_err(|_| Fault::Lost)?.map_err(|_| Fault::Lost)
}

fn is_file(bytes: &[u8], file: &File) -> bool {
    let hash = |bytes| ring::digest::digest(&ring::digest::SHA256, bytes);
    bytes.len() as u64 == file.size
        && data_encoding::HEXLOWER.encode(hash(bytes).as_ref()) == file.sha256
}

fn is_here(kept: &Kept) -> bool {
    fs::symlink_metadata(&kept.path)
        .is_ok_and(|found| found.is_file() && found.len() == kept.file.size)
}

/// What is kept, if it is still the file it was. Another one is removed.
pub(super) fn read(kept: &Kept) -> Option<Vec<u8>> {
    let bytes = is_here(kept).then(|| fs::read(&kept.path).ok()).flatten();
    let bytes = bytes.filter(|bytes| is_file(bytes, &kept.file));
    if bytes.is_none() {
        let _ = fs::remove_file(&kept.path);
    }
    bytes
}

/// Makes the folder and takes out of it what this version has no use for:
/// the models of an older one, and what was half written.
fn tidy(dir: &Path, known: &[File]) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        if !known.iter().any(|file| name == file.sha256) {
            let _ = fs::remove_file(entry.path());
        }
    }
    Ok(())
}
