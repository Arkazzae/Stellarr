use super::*;
use crate::images::{Picture, gallery};
use crate::social::SEALED;
use reqwest::multipart::{Form, Part};
use std::path::PathBuf;
use zeroize::Zeroize;

const ERROR: &str = "Nie udało się przesłać pliku E2EE (limit 64 MiB).";
const LIMIT: u64 = 64 * 1024 * 1024;

#[derive(Deserialize, serde::Serialize)]
pub(super) struct File {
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
            data.extend_from_slice(&chunk)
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
}

fn transfer(request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
    request.timeout(crate::chat_ops::TRANSFER_TIMEOUT)
}

pub(super) async fn upload(
    api: &Api,
    source: crate::chat_ops::uploads::Source,
) -> ResultWire<File> {
    let (mut file, data) = tokio::task::spawn_blocking(move || -> ResultWire<_> {
        let mut data = source
            .read(LIMIT)
            .filter(|data| !data.is_empty())
            .ok_or(ERROR)?;
        let (name, size) = (source.name(), data.len() as u64);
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
        let file = File {
            id: String::new(),
            mime: mime_guess::from_path(&name)
                .first_or_octet_stream()
                .essence_str()
                .into(),
            name,
            size,
            key: BASE64.encode(key.as_ref()),
            iv: BASE64.encode(&iv),
            poster: None,
            preview: None,
            width: Value::Null,
            height: Value::Null,
            duration: Value::Null,
            voice: Value::Null,
            placeholder: Value::Null,
        };
        Ok((file, std::mem::take(&mut *data)))
    })
    .await
    .map_err(|_| ERROR)??;
    let part = Part::bytes(data)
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
    file.id = field(&uploaded, "id")?.into();
    if !http::valid_id(&file.id) || uploaded["size"] != file.size + 16 {
        return Err(INVALID);
    }
    Ok(file)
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

enum Opened {
    Saved(PendingSave),
    Preview(Picture),
}

impl Vault {
    /// File `id` of the message `[conversation, author, message]` carries,
    /// whose key is in the encrypted `payload`.
    pub fn download(
        &self,
        api: std::sync::Arc<Api>,
        [conversation, author, message]: [&str; 3],
        payload: &Value,
        id: &str,
        preview: bool,
    ) -> ResultWire<impl Future<Output = ResultWire<Option<Picture>>> + Send + use<>> {
        let epoch = self.reader(conversation, payload)?;
        let body = epoch.decrypt(author, message, payload)?;
        let file = body
            .attachments
            .into_iter()
            .find(|f| f.id == id)
            .ok_or(INVALID)?;
        if !http::valid_id(id) || file.size > LIMIT {
            return Err(ERROR);
        }
        if preview && (!file.mime.starts_with("image/") || file.size > gallery::MAX_FILE as u64) {
            return Err("Podgląd obrazu wymaga pliku do 16 MiB.");
        }
        let sealed = Sealed::new(&file.id, file.size, &file.key, &file.iv);
        Ok(async move {
            let plain = sealed.fetch(&api).await?;
            let opened = tokio::task::spawn_blocking(move || -> ResultWire<Opened> {
                if preview {
                    return gallery::private_picture(&plain)
                        .map(Opened::Preview)
                        .ok_or("Nie można wyświetlić obrazu.");
                }
                let dir = crate::system::downloads().ok_or(ERROR)?;
                let path = stellarr_downloads::save(&dir, &file.name, &file.mime, &plain)
                    .map_err(|_| ERROR)?;
                Ok(Opened::Saved(PendingSave(Some(path))))
            })
            .await
            .map_err(|_| ERROR)??;
            match opened {
                Opened::Preview(picture) => Ok(Some(picture)),
                Opened::Saved(mut save) => {
                    save.0 = None;
                    Ok(None)
                }
            }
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
