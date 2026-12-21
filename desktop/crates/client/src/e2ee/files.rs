use super::*;
use crate::images::{Picture, gallery};
use reqwest::multipart::{Form, Part};
use std::io::Read;
use std::path::PathBuf;
use stellarr_cache::Attachment;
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
    // A video poster or picture preview a web client sends along. Not shown
    // here, but a file the message must list all the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    poster: Option<Named>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    preview: Option<Named>,
}
#[derive(Deserialize, serde::Serialize)]
struct Named {
    id: String,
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
            poster: poster.map(|id| Named { id: id.into() }),
            preview: None,
        }
    }
    /// Every file the plaintext names: this one, its poster and preview.
    pub(super) fn ids(&self) -> impl Iterator<Item = &str> {
        let extra = [&self.poster, &self.preview];
        std::iter::once(self.id.as_str()).chain(extra.into_iter().flatten().map(|n| n.id.as_str()))
    }
    pub(super) fn metadata(&self) -> Value {
        json!({"id":self.id,"name":self.name,"size":self.size,"contentType":self.mime})
    }
    pub(super) fn id(&self) -> &str {
        &self.id
    }
}

fn transfer(request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
    request.timeout(crate::chat_ops::TRANSFER_TIMEOUT)
}

pub(super) async fn upload(api: &Api, path: PathBuf) -> ResultWire<File> {
    let (mut file, data) = tokio::task::spawn_blocking(move || {
        let meta = path.symlink_metadata().map_err(|_| ERROR)?;
        if !meta.is_file() || meta.len() == 0 || meta.len() > LIMIT {
            return Err(ERROR);
        }
        let mut data = Zeroizing::new(Vec::with_capacity(meta.len() as usize + 16));
        std::fs::File::open(&path)
            .map_err(|_| ERROR)?
            .take(LIMIT + 1)
            .read_to_end(&mut data)
            .map_err(|_| ERROR)?;
        if data.len() as u64 != meta.len() {
            return Err(ERROR);
        }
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
            name: path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or(ERROR)?
                .to_owned(),
            mime: mime_guess::from_path(&path)
                .first_or_octet_stream()
                .essence_str()
                .into(),
            size: meta.len(),
            key: BASE64.encode(key.as_ref()),
            iv: BASE64.encode(&iv),
            poster: None,
            preview: None,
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
        let request = transfer(api.session(api.client.get(format!("{}/assets/{id}", api.origin))));
        Ok(async move {
            let mut response = http::checked(request).await?;
            let mut data = Zeroizing::new(Vec::new());
            while let Some(chunk) = response.chunk().await.map_err(|_| NETWORK)? {
                if (data.len() + chunk.len()) as u64 > file.size + 16 {
                    return Err(INVALID);
                }
                data.extend_from_slice(&chunk)
            }
            let opened = tokio::task::spawn_blocking(move || -> ResultWire<Opened> {
                let nonce = aead::Nonce::try_assume_unique_for_key(&decode(&file.iv)?)
                    .map_err(|_| INVALID)?;
                let plain = aes(&decode(&file.key)?)?
                    .open_in_place(nonce, aead::Aad::empty(), &mut data)
                    .map_err(|_| INVALID)?;
                if plain.len() as u64 != file.size {
                    return Err(INVALID);
                }
                if preview {
                    return gallery::private_picture(plain)
                        .map(Opened::Preview)
                        .ok_or("Nie można wyświetlić obrazu.");
                }
                let meta = Attachment {
                    is_voice_message: false,
                    id: file.id.clone(),
                    name: file.name.clone(),
                    size: file.size,
                    content_type: file.mime.clone(),
                    preview_url: None,
                    ..Default::default()
                };
                let dir = crate::system::downloads().ok_or(ERROR)?;
                let path = crate::chat_ops::save(&dir, &meta, plain).map_err(|_| ERROR)?;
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
