use super::*;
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
}

impl Drop for File {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}

impl File {
    pub(super) fn metadata(&self) -> Value {
        json!({"id":self.id,"name":self.name,"size":self.size})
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
// in Downloads only once the worker has accepted the completed save.
struct PendingSave(Option<PathBuf>);
impl Drop for PendingSave {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

impl Vault {
    pub fn download(
        &self,
        api: std::sync::Arc<Api>,
        conversation: &str,
        author: &str,
        payload: &Value,
        id: &str,
    ) -> ResultWire<impl Future<Output = ResultWire<()>> + Send + use<>> {
        let active = self
            .active
            .as_ref()
            .filter(|e| e.conversation == conversation)
            .ok_or(LOCKED)?;
        let epoch = self.older.get(field(payload, "epochId")?).unwrap_or(active);
        let body = epoch.decrypt(author, payload)?;
        let file = body
            .attachments
            .into_iter()
            .find(|f| f.id == id)
            .ok_or(INVALID)?;
        if !http::valid_id(id) || file.size > LIMIT {
            return Err(ERROR);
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
            let mut save = tokio::task::spawn_blocking(move || -> ResultWire<PendingSave> {
                let nonce = aead::Nonce::try_assume_unique_for_key(&decode(&file.iv)?)
                    .map_err(|_| INVALID)?;
                let plain = aes(&decode(&file.key)?)?
                    .open_in_place(nonce, aead::Aad::empty(), &mut data)
                    .map_err(|_| INVALID)?;
                if plain.len() as u64 != file.size {
                    return Err(INVALID);
                }
                let meta = Attachment {
                    id: file.id.clone(),
                    name: file.name.clone(),
                    size: file.size,
                    content_type: file.mime.clone(),
                    preview_url: None,
                };
                let dir = std::env::home_dir().ok_or(ERROR)?.join("Downloads");
                let path = crate::chat_ops::save(&dir, &meta, plain).map_err(|_| ERROR)?;
                Ok(PendingSave(Some(path)))
            })
            .await
            .map_err(|_| ERROR)??;
            save.0 = None;
            Ok(())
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
