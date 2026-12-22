use super::*;
use crate::chat_ops::saves::{Count, NOT_SAVED};
use crate::chat_ops::uploads::{
    self, Source,
    extras::{self, Held},
};
use crate::images::{Picture, gallery};
use crate::social::SEALED;
use reqwest::multipart::{Form, Part};
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
use zeroize::Zeroize;

const ERROR: &str = "Nie udało się przesłać pliku E2EE (limit 64 MiB).";
/// The most a file may have to be sealed or opened here, whole in memory.
pub(crate) const LIMIT: u64 = 64 * 1024 * 1024;
const TOO_LARGE: &str = "Nie można zapisać pliku. Limit dla plików E2EE wynosi 64 MiB.";

#[derive(Deserialize, serde::Serialize)]
pub(crate) struct File {
    id: String,
    name: String,
    size: u64,
    #[serde(rename = "type")]
    mime: String,
    key: String,
    iv: String,
    // A frame of a video, or a smaller copy of a picture, sealed as a file
    // of its own, which the message lists as one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    poster: Option<Beside>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    preview: Option<Beside>,
    // What the sender measured. As on the web a value that makes no sense
    // is left out and spoils nothing else.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    width: Value,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    height: Value,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    duration: Value,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    voice: Value,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    placeholder: Value,
}
#[derive(Deserialize, serde::Serialize)]
struct Beside {
    id: String,
    #[serde(default)]
    key: String,
    #[serde(default)]
    iv: String,
    #[serde(default, rename = "type")]
    mime: String,
    #[serde(default)]
    size: u64,
}
impl Drop for Beside {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}

/// What fetches and opens one sealed upload.
pub(super) struct Sealed {
    pub(super) id: String,
    pub(super) size: u64,
    key: Zeroizing<String>,
    iv: String,
}
impl Sealed {
    fn new(id: &str, size: u64, key: &str, iv: &str) -> Self {
        Self {
            id: id.into(),
            size,
            key: Zeroizing::new(key.into()),
            iv: iv.into(),
        }
    }
    /// The file's own bytes, opened. They are wiped when they go.
    pub(super) async fn fetch(&self, api: &Api) -> ResultWire<Bytes> {
        self.counted(api, &AtomicU64::new(0)).await
    }
    /// The same, with the bytes that are in counted in `got`.
    async fn counted(&self, api: &Api, got: &AtomicU64) -> ResultWire<Bytes> {
        if !http::valid_id(&self.id) || self.size > LIMIT {
            return Err(ERROR);
        }
        let url = format!("{}/assets/{}", api.origin, self.id);
        let request = transfer(api.session(api.client.get(url)));
        let mut response = http::checked(request).await?;
        let size = self.size as usize;
        let mut data = Zeroizing::new(Vec::with_capacity(size + 16));
        while let Some(chunk) = response.chunk().await.map_err(|_| NETWORK)? {
            if data.len() + chunk.len() > size + 16 {
                return Err(INVALID);
            }
            data.extend_from_slice(&chunk);
            got.store(data.len() as u64, Ordering::Relaxed);
        }
        let (key, iv) = (decode(&self.key)?, decode(&self.iv)?);
        tokio::task::spawn_blocking(move || -> ResultWire<Bytes> {
            let nonce = aead::Nonce::try_assume_unique_for_key(&iv).map_err(|_| INVALID)?;
            let plain = aes(&key)?
                .open_in_place(nonce, aead::Aad::empty(), &mut data)
                .map_err(|_| INVALID)?;
            if plain.len() != size {
                return Err(INVALID);
            }
            data.truncate(size);
            Ok(data)
        })
        .await
        .map_err(|_| ERROR)?
    }
}

/// The type an opened file is shown with, as the web's `shownType`: it
/// comes from the other person, so only what is drawn or played here keeps
/// its own. Anything else is saved and not opened.
fn shown(mime: &str) -> &str {
    const SHOWN: [&str; 17] = [
        "image/png",
        "image/jpeg",
        "image/gif",
        "image/webp",
        "image/avif",
        "video/mp4",
        "video/webm",
        "video/ogg",
        "video/quicktime",
        "audio/mpeg",
        "audio/mp4",
        "audio/aac",
        "audio/ogg",
        "audio/opus",
        "audio/wav",
        "audio/webm",
        "audio/flac",
    ];
    let bare = mime.split(';').next().unwrap_or_default().trim();
    if bare.eq_ignore_ascii_case("video/x-m4v") {
        return "video/mp4";
    }
    (SHOWN.into_iter())
        .find(|known| known.eq_ignore_ascii_case(bare))
        .unwrap_or("application/octet-stream")
}

impl Drop for File {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}

impl File {
    /// As the web's parseAttachment reads a name (message.ts): it is shown
    /// and offered as a file name, so nothing in it may be a path, and it
    /// is cut at 255.
    pub(super) fn named(mut self) -> Self {
        self.name = (self.name.chars())
            .map(|c| if matches!(c, '/' | '\\') { '_' } else { c })
            .take(255)
            .collect();
        self
    }
    /// A file as one sent with a message, its key made up.
    #[cfg(test)]
    pub(super) fn sample(id: &str, name: &str, poster: Option<&str>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            size: 1,
            mime: "text/plain".into(),
            key: BASE64.encode(&[1; 32]),
            iv: BASE64.encode(&[2; 12]),
            poster: poster.map(|id| Beside {
                id: id.into(),
                key: String::new(),
                iv: String::new(),
                mime: "image/jpeg".into(),
                size: 1,
            }),
            preview: None,
            width: Value::Null,
            height: Value::Null,
            duration: Value::Null,
            voice: Value::Null,
            placeholder: Value::Null,
        }
    }
    /// Every file the plaintext names: this one, its poster and preview.
    pub(super) fn ids(&self) -> impl Iterator<Item = &str> {
        let extra = [&self.poster, &self.preview];
        std::iter::once(self.id.as_str()).chain(extra.into_iter().flatten().map(|n| n.id.as_str()))
    }
    /// The file as the conversation's rows have it. Where a file of a
    /// channel has an address, it has the ids its bytes are opened by here.
    pub(super) fn metadata(&self) -> Value {
        let mime = shown(&self.mime);
        let beside = |file: &Option<Beside>, kind| {
            let picture =
                |f: &&Beside| mime.starts_with(kind) && shown(&f.mime).starts_with("image/");
            let file = file.as_ref().filter(picture);
            file.map(|f| format!("{SEALED}{}", f.id))
        };
        json!({
            "id": self.id,
            "name": self.name,
            "size": self.size,
            "contentType": mime,
            "previewUrl": beside(&self.preview, "image/"),
            "posterUrl": beside(&self.poster, "video/"),
            "width": self.width,
            "height": self.height,
            "durationSeconds": self.duration,
            "isVoiceMessage": self.voice == true,
            "placeholder": self.placeholder,
        })
    }
    /// This file and what came beside it, each with what opens it.
    pub(super) fn sealed(&self) -> impl Iterator<Item = Sealed> {
        let own = Sealed::new(&self.id, self.size, &self.key, &self.iv);
        let beside = [&self.poster, &self.preview].into_iter().flatten();
        std::iter::once(own).chain(beside.map(|f| Sealed::new(&f.id, f.size, &f.key, &f.iv)))
    }
    pub(super) fn id(&self) -> &str {
        &self.id
    }
    pub(super) fn size(&self) -> u64 {
        self.size
    }
}

fn transfer(request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
    request.timeout(crate::chat_ops::TRANSFER_TIMEOUT)
}

/// A sealed file is in memory whole until it has gone out, so only a few go
/// at a time.
static ROOM: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);

/// Seals `data` under a key of its own and sends it. `sent` counts the bytes
/// the connection took, of `total` once they are sealed.
async fn send(
    api: &Api,
    mut data: Bytes,
    sent: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
) -> ResultWire<Sealed> {
    let size = data.len() as u64;
    let (data, key, iv) = tokio::task::spawn_blocking(move || -> ResultWire<_> {
        let mut key = Zeroizing::new([0; 32]);
        let mut iv = [0; 12];
        SystemRandom::new()
            .fill(key.as_mut())
            .map_err(|_| INVALID)?;
        SystemRandom::new().fill(&mut iv).map_err(|_| INVALID)?;
        aes(key.as_ref())?
            .seal_in_place_append_tag(
                aead::Nonce::assume_unique_for_key(iv),
                aead::Aad::empty(),
                &mut *data,
            )
            .map_err(|_| INVALID)?;
        let key = Zeroizing::new(BASE64.encode(key.as_ref()));
        Ok((std::mem::take(&mut *data), key, BASE64.encode(&iv)))
    })
    .await
    .map_err(|_| ERROR)??;
    let sealed = data.len() as u64;
    total.store(sealed, Ordering::Relaxed);
    let part = Part::stream_with_length(uploads::counted(data.into(), sent), sealed)
        .file_name("encrypted.bin")
        .mime_str("application/octet-stream")
        .map_err(|_| INVALID)?;
    let uploaded: Value = http::read(transfer(
        api.session(
            api.client
                .post(format!("{}/api/uploads/encrypted", api.origin)),
        )
        .multipart(Form::new().part("file", part)),
    ))
    .await?;
    let id = field(&uploaded, "id")?;
    if !http::valid_id(id) || uploaded["size"] != sealed {
        return Err(INVALID);
    }
    let id = id.into();
    Ok(Sealed { id, size, key, iv })
}

/// A picture that goes along with a file, sealed and sent as a file of its
/// own.
async fn beside(api: &Api, picture: Option<extras::Picture>) -> ResultWire<Option<Beside>> {
    let Some((data, mime)) = picture else {
        return Ok(None);
    };
    let mut there = send(api, Zeroizing::new(data), Arc::default(), Arc::default()).await?;
    Ok(Some(Beside {
        id: there.id,
        key: std::mem::take(&mut *there.key),
        iv: there.iv,
        mime: mime.into(),
        size: there.size,
    }))
}

/// Seals `source` and sends it with what goes along with it, as the web's
/// `uploadFile`. Nothing that was measured of it leaves unsealed: the server
/// has opaque bytes, and the rest is for the message. `sent` and `total`
/// count the file itself.
pub(super) async fn upload(
    api: &Api,
    source: Source,
    sent: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
) -> ResultWire<File> {
    let _room = ROOM.acquire().await.map_err(|_| ERROR)?;
    let name = source.name();
    let mime = uploads::mime_of(Path::new(&name));
    let (data, held) = tokio::task::spawn_blocking(move || {
        let data = source.read(LIMIT).filter(|data| !data.is_empty())?;
        let held = match source {
            Source::Path(path) => Held::Disk(path),
            _ => Held::Memory(bytes::Bytes::from_owner(data.clone())),
        };
        Some((data, held))
    })
    .await
    .map_err(|_| ERROR)?
    .ok_or(ERROR)?;
    let extras = extras::of(&mime, held).await;
    let mut there = send(api, data, sent, total).await?;
    let poster = beside(api, extras.poster).await?;
    let preview = beside(api, extras.preview).await?;
    let (width, height) = extras.size.unzip();
    Ok(File {
        id: there.id,
        name,
        size: there.size,
        mime,
        key: std::mem::take(&mut *there.key),
        iv: there.iv,
        poster,
        preview,
        width: json!(width),
        height: json!(height),
        duration: json!(extras.seconds),
        voice: Value::Null,
        placeholder: json!(extras.placeholder),
    })
}

// A blocking write may finish after the transfer was dropped. Leave the file
// in the downloads folder only once the worker has accepted the completed save.
struct PendingSave(Option<PathBuf>);
impl Drop for PendingSave {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// A file of an encrypted message, with the name it is saved under.
pub(crate) struct Found {
    name: String,
    mime: String,
    sealed: Sealed,
}
impl Found {
    /// The picture as the viewer shows it.
    pub(crate) async fn preview(self, api: &Api) -> ResultWire<Picture> {
        if !self.mime.starts_with("image/") || self.sealed.size > gallery::MAX_FILE as u64 {
            return Err("Podgląd obrazu wymaga pliku do 16 MiB.");
        }
        let plain = self.sealed.fetch(api).await?;
        tokio::task::spawn_blocking(move || gallery::private_picture(&plain))
            .await
            .map_err(|_| ERROR)?
            .ok_or("Nie można wyświetlić obrazu.")
    }
    /// The file, unless it is too large to be checked whole in memory, before
    /// which nothing of it may go to the disk.
    pub(crate) fn savable(self) -> ResultWire<Self> {
        if self.sealed.size > LIMIT {
            return Err(TOO_LARGE);
        }
        Ok(self)
    }
    /// Puts the file among the downloads. When this stops on the way, as it
    /// does when the keys go, nothing of it stays there.
    pub(crate) async fn save(self, api: &Api, count: &Count) -> ResultWire<PathBuf> {
        count.size.store(self.sealed.size, Ordering::Relaxed);
        let plain = self.sealed.counted(api, &count.got).await?;
        let mut saved = tokio::task::spawn_blocking(move || {
            let dir = crate::system::downloads().ok_or(NOT_SAVED)?;
            let path = stellarr_downloads::save(&dir, &self.name, &self.mime, &plain);
            path.map(|path| PendingSave(Some(path)))
                .map_err(|_| NOT_SAVED)
        })
        .await
        .map_err(|_| NOT_SAVED)??;
        saved.0.take().ok_or(NOT_SAVED)
    }
}

impl Vault {
    /// File `id` of the message `[conversation, author, message]` carries,
    /// whose key is in the encrypted `payload`.
    pub(crate) fn find(
        &self,
        [conversation, author, message]: [&str; 3],
        payload: &Value,
        id: &str,
    ) -> ResultWire<Found> {
        let epoch = self.reader(conversation, payload)?;
        let body = epoch.decrypt(author, message, payload)?;
        let mut file = body
            .attachments
            .into_iter()
            .find(|f| f.id == id)
            .ok_or(INVALID)?;
        if !http::valid_id(id) {
            return Err(INVALID);
        }
        let sealed = Sealed::new(&file.id, file.size, &file.key, &file.iv);
        Ok(Found {
            name: std::mem::take(&mut file.name),
            mime: std::mem::take(&mut file.mime),
            sealed,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_what_is_drawn_or_played_here_keeps_its_type() {
        assert_eq!(shown(" Image/PNG ; q=1"), "image/png");
        assert_eq!(shown("video/x-m4v"), "video/mp4");
        for other in ["image/svg+xml", "text/html", "image/pngx", ""] {
            assert_eq!(shown(other), "application/octet-stream", "{other}");
        }
    }
    #[test]
    fn a_file_too_large_to_be_checked_whole_says_so() {
        let found = |size| Found {
            name: "film.mp4".into(),
            mime: "video/mp4".into(),
            sealed: Sealed::new("0f0e-1", size, "", ""),
        };
        assert!(found(LIMIT).savable().is_ok());
        assert_eq!(found(LIMIT + 1).savable().err(), Some(TOO_LARGE));
    }
    #[test]
    fn encrypted_transfers_override_short_api_deadline() {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .unwrap();
        let url = "http://127.0.0.1/";
        for req in [client.get(url), client.post(url)] {
            let request = transfer(req).build().unwrap();
            assert_eq!(
                request.timeout().copied(),
                Some(std::time::Duration::from_secs(600))
            );
        }
    }
}
