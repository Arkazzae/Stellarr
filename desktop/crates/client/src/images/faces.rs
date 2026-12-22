//! Faces and server icons larger than the lists' 64 px. The lists' files are
//! all fetched as a server opens; one of these only when the scene draws a
//! face that large on this display, so a long list of members costs no more.
use super::*;
use futures_util::{StreamExt, stream::FuturesUnordered};

/// As many at a time as a browser asks one server for.
const AT_ONCE: usize = 6;
type Ask = (String, u32);

/// Where the scene asks for a face by its path and side in pixels.
#[derive(Clone, Debug)]
pub struct Faces(mpsc::UnboundedSender<Ask>);
impl Faces {
    /// What the scene asks with, and where the worker reads it.
    pub fn new() -> (Self, mpsc::UnboundedReceiver<Ask>) {
        let (sender, receiver) = mpsc::unbounded_channel();
        (Self(sender), receiver)
    }
    pub fn ask(&self, path: &str, side: u32) {
        // Nobody listens once the connection is over; the next one asks anew.
        let _ = self.0.send((path.into(), side));
    }
}

async fn fetch(api: &Api, (path, side): Ask) -> Option<Event> {
    if !valid(&path) {
        return None;
    }
    let data = download(api, &path, LIMIT).await?;
    let rgba = tokio::task::spawn_blocking(move || Some(square(open(data)?, side)))
        .await
        .ok()??;
    Some(Event::Face(path, side, rgba))
}

pub(crate) async fn serve(api: Api, mut asked: mpsc::UnboundedReceiver<Ask>, out: &Output) {
    let mut running = FuturesUnordered::new();
    loop {
        tokio::select! {
            Some(ask) = asked.recv(), if running.len() < AT_ONCE => {
                running.push(fetch(&api, ask))
            }
            Some(face) = running.next(), if !running.is_empty() => {
                // One that could not be read stays small until the next
                // connection.
                if let Some(face) = face {
                    out.emit(face).await
                }
            }
            // The scene is gone and asks for nothing more.
            else => return std::future::pending().await,
        }
    }
}
