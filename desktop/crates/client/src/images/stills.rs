//! The pictures of messages. The scene names the ones on and near its
//! view that it does not have, the ones in view first, and names them anew
//! as it scrolls; a picture it no longer names is not fetched.
use super::*;
use crate::{e2ee::shelf::Shelf, social::SEALED};
use futures_util::{StreamExt, stream::FuturesUnordered};
use std::collections::HashSet;
use tokio::sync::watch;

/// Where the scene says what it wants to show.
#[derive(Clone, Debug)]
pub struct Wants(watch::Sender<Vec<String>>);
impl Wants {
    /// The list and where the worker reads it.
    pub fn new() -> (Self, watch::Receiver<Vec<String>>) {
        let (sender, receiver) = watch::channel(vec![]);
        (Self(sender), receiver)
    }
    /// Replaces the whole list.
    pub fn set(&self, paths: Vec<String>) {
        self.0.send_replace(paths);
    }
    /// The list as last set.
    pub fn list(&self) -> Vec<String> {
        self.0.borrow().clone()
    }
}

async fn fetch(api: &Api, shelf: &Shelf, path: String) -> Option<Picture> {
    if let Some(id) = path.strip_prefix(SEALED) {
        return sealed(api, shelf, id).await;
    }
    if !valid(&path) {
        return None;
    }
    let bytes = download(api, &path, gallery::MAX_FILE).await?;
    let read = move || gallery::message_picture(&bytes).or_else(|| film::video(&bytes, 480));
    tokio::task::spawn_blocking(read).await.ok()?
}
pub(crate) async fn serve(
    api: Api,
    shelf: Shelf,
    wanted: watch::Receiver<Vec<String>>,
    out: &Output,
) {
    // As many at a time as a browser asks one server for.
    let read = |path| fetch(&api, &shelf, path);
    follow(wanted, 6, read, Event::Still, out).await
}

/// A picture out of an encrypted message, opened and drawn in memory. Nothing
/// is asked of FFmpeg here, which reads a file.
async fn sealed(api: &Api, shelf: &Shelf, id: &str) -> Option<Picture> {
    let bytes = shelf.open(api, id, gallery::MAX_FILE as u64).await.ok()?;
    let read = move || gallery::message_picture(&bytes);
    tokio::task::spawn_blocking(read).await.ok()?
}

/// Fetches what the scene names, `most` at a time, and hands each over once.
pub(crate) async fn follow<T, F: Future<Output = Option<T>>>(
    mut wanted: watch::Receiver<Vec<String>>,
    most: usize,
    fetch: impl Fn(String) -> F,
    event: impl Fn(String, Option<T>) -> Event,
    out: &Output,
) {
    let mut running = FuturesUnordered::new();
    // Asked for and still wanted, so what was just handed over is not
    // fetched again before the scene says it has it.
    let mut asked: HashSet<String> = HashSet::new();
    loop {
        let list = wanted.borrow_and_update().clone();
        asked.retain(|name| list.contains(name));
        for name in list {
            if running.len() >= most {
                break;
            }
            if asked.insert(name.clone()) {
                let file = fetch(name.clone());
                running.push(async move { (name, file.await) });
            }
        }
        tokio::select! {
            Some((name, file)) = running.next(), if !running.is_empty() => {
                out.emit(event(name, file)).await
            }
            changed = wanted.changed() => if changed.is_err() {
                // The scene is gone and asks for nothing more.
                return std::future::pending().await;
            },
        }
    }
}
