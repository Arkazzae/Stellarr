//! A message's sound or video, fetched when its play button is pressed and
//! not before, as the web fetches its deferred originals. The download runs
//! beside the worker's loop, so it neither waits for a file transfer nor
//! holds one up, and its answer comes back as a chat result: as soon as the
//! file begins to come, which is when it can play.
//!
//! One out of an encrypted message is the exception. It is sealed as one
//! piece, so nothing of it is known to be genuine before all of it is here,
//! and it plays only then.
use super::{
    Kind,
    incoming::{self, Reading},
};
use crate::{
    Event,
    chat_ops::{Attachment, ResultView},
    e2ee::shelf::{self, Shelf},
    http::{Api, valid_id},
    social::{SEALED, View},
    voice::input::Input,
};
use std::sync::Arc;

type ResultWire<T> = Result<T, &'static str>;

/// The most a file that plays takes of the disk. A larger one stays a
/// download. A server takes 25 MiB of sound and 100 MiB of video unless its
/// owner says otherwise.
pub const MAX: u64 = 512 * 1024 * 1024;
/// Sound of more than this is kept on the disk while it plays.
const MEMORY: u64 = 25 * 1024 * 1024;
/// A file this client will not play, as opposed to one that failed to
/// arrive.
pub const UNPLAYABLE: &str = "Nie można odtworzyć tego pliku.";
pub(super) const SPOOL: &str = "Nie udało się przygotować pliku do odtworzenia.";
pub(super) const INCOMPLETE: &str = "Plik dotarł niepełny.";

/// A file ready to play. Sound is kept in memory unless it is long, and a
/// video in a file of its own for FFmpeg; one out of an encrypted message is
/// in memory too.
#[derive(Clone)]
pub enum Source {
    Sound(Arc<[u8]>),
    /// Sound that may still be on its way.
    Coming(Reading),
    Video(Input),
}
impl Source {
    /// Whether it can go on after a lost connection. One that cannot is
    /// fetched anew.
    pub(super) fn lasts(&self) -> bool {
        match self {
            Self::Coming(file) | Self::Video(Input::Coming(file)) => file.lasts(),
            _ => true,
        }
    }
    /// All of the file, once it is here, for a test.
    #[cfg(any(test, feature = "fixtures"))]
    pub fn bytes(&self) -> ResultWire<Vec<u8>> {
        match self {
            Self::Sound(bytes) | Self::Video(Input::Memory(bytes)) => Ok(bytes.to_vec()),
            Self::Coming(file) | Self::Video(Input::Coming(file)) => file.bytes(),
            Self::Video(Input::File(file)) => std::fs::read(file.path()).map_err(|_| SPOOL),
        }
    }
}
impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Sound(bytes) => write!(f, "Sound({} bytes)", bytes.len()),
            Self::Coming(file) => write!(f, "Coming({} bytes)", file.size()),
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
    let sealed = file.id.starts_with(SEALED);
    let limit = if sealed { shelf::LIMIT } else { MAX };
    Kind::of(&file.content_type).is_some() && (1..=limit).contains(&file.size)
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
    let bytes = shelf.open(api, id, shelf::LIMIT).await?;
    let bytes: Arc<[u8]> = bytes.as_slice().into();
    Ok(if file.content_type.starts_with("video/") {
        Source::Video(Input::Memory(bytes))
    } else {
        Source::Sound(bytes)
    })
}

/// Asks for the file and answers as soon as it begins to come.
pub(crate) async fn fetch(api: &Api, file: &Attachment) -> ResultWire<Source> {
    if !valid_id(&file.id) || !playable(file) {
        return Err(UNPLAYABLE);
    }
    let video = file.content_type.starts_with("video/");
    let disk = video || file.size > MEMORY;
    // Never a URL from the message: the file's own path on this server.
    let coming = incoming::begin(api, &file.id, file.size, disk).await?;
    Ok(if video {
        Source::Video(Input::Coming(coming))
    } else {
        Source::Coming(coming)
    })
}
