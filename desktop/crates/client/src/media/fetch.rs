//! A message's sound or video, fetched when its play button is pressed and
//! not before, as the web fetches its deferred originals. The download runs
//! beside the worker's loop, so it neither waits for a file transfer nor
//! holds one up, and its answer comes back as a chat result.
use crate::{
    Event, NETWORK,
    chat_ops::{Attachment, ResultView, TRANSFER_TIMEOUT},
    e2ee::shelf::{self, Shelf},
    http::{Api, checked, valid_id},
    social::{SEALED, View},
    voice::{clip::Spool, input::Input},
};
use std::{io::Write, sync::Arc};

type ResultWire<T> = Result<T, &'static str>;

/// The server's default upload limits: 25 MiB of sound, 100 MiB of video.
/// A larger file stays a download.
pub const MAX_SOUND: u64 = 25 * 1024 * 1024;
pub const MAX_VIDEO: u64 = 100 * 1024 * 1024;
/// A file this client will not play, as opposed to one that failed to
/// arrive.
pub const UNPLAYABLE: &str = "Nie można odtworzyć tego pliku.";
const SPOOL: &str = "Nie udało się przygotować pliku do odtworzenia.";
const INCOMPLETE: &str = "Plik dotarł niepełny.";

/// A fetched file, ready to play: sound in memory, a video in a file of
/// its own for FFmpeg. One out of an encrypted message is in memory too.
#[derive(Clone)]
pub enum Source {
    Sound(Arc<[u8]>),
    Video(Input),
}
impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Sound(bytes) => write!(f, "Sound({} bytes)", bytes.len()),
            Self::Video(_) => f.write_str("Video"),
        }
    }
}

/// What came of a press of play. `result` is none while the file is on its
/// way.
#[derive(Debug)]
pub struct Fetched {
    pub attachment: String,
    pub result: Option<ResultWire<Source>>,
}

/// Whether this client plays the file in place: sound or video within the
/// limits. Anything else is a file card.
pub fn playable(file: &Attachment) -> bool {
    let limit = if file.content_type.starts_with("video/") {
        MAX_VIDEO
    } else if file.content_type.starts_with("audio/") {
        MAX_SOUND
    } else {
        return false;
    };
    let limit = if file.id.starts_with(SEALED) {
        limit.min(shelf::LIMIT)
    } else {
        limit
    };
    file.size > 0 && file.size <= limit
}

/// Starts the download and answers at once that it is under way. The file
/// comes later through `events`, for the channel it was asked in.
pub(crate) fn spawn(
    api: Api,
    channel: String,
    file: Attachment,
    events: tokio::sync::mpsc::Sender<Event>,
) -> ResultView {
    let attachment = file.id.clone();
    tokio::spawn(async move {
        let result = fetch(&api, &file).await;
        let fetched = Fetched {
            attachment: file.id,
            result: Some(result),
        };
        let _ = events
            .send(Event::Chat(channel, ResultView::Media(fetched)))
            .await;
    });
    ResultView::Media(Fetched {
        attachment,
        result: None,
    })
}

/// The same for a file of a private message. One of an encrypted message is
/// opened in memory and stays there.
pub(crate) fn spawn_private(
    api: Arc<Api>,
    shelf: Shelf,
    file: Attachment,
    events: tokio::sync::mpsc::Sender<Event>,
) -> Fetched {
    let attachment = file.id.clone();
    tokio::spawn(async move {
        let result = match file.id.strip_prefix(SEALED) {
            Some(id) => open(&api, &shelf, id, &file).await,
            None => fetch(&api, &file).await,
        };
        let fetched = Fetched {
            attachment: file.id,
            result: Some(result),
        };
        let _ = events.send(Event::Social(View::Media(fetched))).await;
    });
    Fetched {
        attachment,
        result: None,
    }
}
async fn open(api: &Api, shelf: &Shelf, id: &str, file: &Attachment) -> ResultWire<Source> {
    if !playable(file) {
        return Err(UNPLAYABLE);
    }
    let bytes = shelf.open(api, id, MAX_VIDEO).await?;
    let bytes: Arc<[u8]> = bytes.as_slice().into();
    Ok(if file.content_type.starts_with("video/") {
        Source::Video(Input::memory(bytes))
    } else {
        Source::Sound(bytes)
    })
}

pub(crate) async fn fetch(api: &Api, file: &Attachment) -> ResultWire<Source> {
    if !valid_id(&file.id) || !playable(file) {
        return Err(UNPLAYABLE);
    }
    // Never a URL from the message: the file's own path on this server.
    let request = api
        .client
        .get(format!("{}/assets/{}", api.origin, file.id))
        .timeout(TRANSFER_TIMEOUT);
    let mut response = checked(api.session(request)).await?;
    if response.content_length().is_some_and(|n| n != file.size) {
        return Err(INCOMPLETE);
    }
    let mut received = 0u64;
    if file.content_type.starts_with("video/") {
        let (spool, mut out) = Spool::create().map_err(|_| SPOOL)?;
        while let Some(chunk) = response.chunk().await.map_err(|_| NETWORK)? {
            received += chunk.len() as u64;
            if received > file.size {
                return Err(INCOMPLETE);
            }
            out.write_all(&chunk).map_err(|_| SPOOL)?;
        }
        out.flush().map_err(|_| SPOOL)?;
        if received != file.size {
            return Err(INCOMPLETE);
        }
        return Ok(Source::Video(Input::File(Arc::new(spool))));
    }
    let mut bytes = Vec::with_capacity(file.size as usize);
    while let Some(chunk) = response.chunk().await.map_err(|_| NETWORK)? {
        received += chunk.len() as u64;
        if received > file.size {
            return Err(INCOMPLETE);
        }
        bytes.extend_from_slice(&chunk);
    }
    if received != file.size {
        return Err(INCOMPLETE);
    }
    Ok(Source::Sound(bytes.into()))
}
