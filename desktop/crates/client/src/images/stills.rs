//! The pictures of messages. The scene names the ones on and near its
//! view that it does not have, the ones in view first, and names them anew
//! as it scrolls; a picture it no longer names is not fetched.
use super::*;
use futures_util::{StreamExt, stream::FuturesUnordered};
use std::collections::HashSet;
use tokio::sync::watch;

/// As many at a time as a browser asks one server for.
const AT_ONCE: usize = 6;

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

async fn fetch(api: &Api, path: String) -> (String, Option<Picture>) {
    let picture = async {
        if !valid(&path) {
            return None;
        }
        let bytes = download(api, &path, gallery::MAX_FILE).await?;
        tokio::task::spawn_blocking(move || gallery::message_picture(&bytes))
            .await
            .ok()?
    }
    .await;
    (path, picture)
}

pub(crate) async fn serve(api: Api, mut wanted: watch::Receiver<Vec<String>>, out: &Output) {
    let mut running = FuturesUnordered::new();
    // Asked for and still wanted, so a picture just handed over is not
    // fetched again before the scene says it has it.
    let mut asked: HashSet<String> = HashSet::new();
    loop {
        let list = wanted.borrow_and_update().clone();
        asked.retain(|path| list.contains(path));
        for path in list {
            if running.len() >= AT_ONCE {
                break;
            }
            if asked.insert(path.clone()) {
                running.push(fetch(&api, path));
            }
        }
        tokio::select! {
            Some((path, picture)) = running.next(), if !running.is_empty() => {
                out.emit(Event::Still(path, picture)).await
            }
            changed = wanted.changed() => if changed.is_err() {
                // The scene is gone and asks for nothing more.
                return std::future::pending().await;
            },
        }
    }
}
