//! The files of the encrypted messages open on this device, for what a
//! conversation shows by itself: its pictures, sounds and videos. The scene
//! names a file by its id alone; what opens it stays here and goes with the
//! conversation's keys. What was opened is handed on in memory and is
//! written nowhere.
pub(crate) use super::files::LIMIT;
use super::{files::Sealed, *};
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
pub(crate) struct Shelf(Arc<Mutex<HashMap<String, Arc<Sealed>>>>);

impl Shelf {
    /// Puts the files of a message that was read here.
    pub(super) fn put(&self, files: impl Iterator<Item = Sealed>) {
        let mut shelf = self.0.lock().unwrap();
        for file in files {
            shelf
                .entry(file.id.clone())
                .or_insert_with(|| Arc::new(file));
        }
    }
    pub(super) fn clear(&self) {
        self.0.lock().unwrap().clear();
    }
    fn find(&self, id: &str) -> Option<Arc<Sealed>> {
        self.0.lock().unwrap().get(id).cloned()
    }
    /// Fetches file `id` and opens it, when it takes `most` bytes or fewer.
    /// One whose keys went meanwhile comes to nobody.
    pub(crate) async fn open(&self, api: &Api, id: &str, most: u64) -> ResultWire<Bytes> {
        let file = self.find(id).ok_or(LOCKED)?;
        if file.size > most {
            return Err(INVALID);
        }
        let data = file.fetch(api).await?;
        let still = self.find(id).is_some_and(|now| Arc::ptr_eq(&now, &file));
        still.then_some(data).ok_or(LOCKED)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Event,
        media::{Input, Source, fetch, tests::stand_in},
        social::View,
    };

    const FILM: &str = "0f0e-30";
    const FRAME: &str = "0f0e-31";

    fn file() -> (files::File, Vec<u8>) {
        let (key, iv) = ([7; 32], [9; 12]);
        let mut body = b"picture".to_vec();
        aes(&key)
            .unwrap()
            .seal_in_place_append_tag(
                aead::Nonce::assume_unique_for_key(iv),
                aead::Aad::empty(),
                &mut body,
            )
            .unwrap();
        let (key, iv) = (BASE64.encode(&key), BASE64.encode(&iv));
        let file = json!({
            "id": FILM, "name": "wyprawa.webm", "type": "Video/WebM; codecs=vp8", "size": 7,
            "key": key, "iv": iv, "width": 640, "height": "tall", "duration": 2.5,
            "poster": {"id": FRAME, "key": key, "iv": iv, "type": "image/jpeg", "size": 7},
        });
        (serde_json::from_value(file).unwrap(), body)
    }
    fn message(attachment: Value) -> Message {
        let author = json!({"id":"me","username":"me","displayName":"Me"});
        let mut message: Message = serde_json::from_value(json!({
            "id": "m", "channelId": "dm", "author": author, "content": "", "createdAt": "now",
            "encrypted": {}, "system": null, "attachments": [attachment],
        }))
        .unwrap();
        message.decrypted = true;
        message
    }

    #[tokio::test]
    async fn a_file_opens_in_memory_for_as_long_as_its_message_does() {
        let (file, body) = file();
        let (api, seen) = stand_in(body.clone(), body.len());
        let shelf = Shelf::default();
        let asked = || seen.lock().unwrap().len();
        // What no message read here carries is not even asked for.
        assert_eq!(shelf.open(&api, FILM, 100).await.err(), Some(LOCKED));
        assert_eq!(asked(), 0);
        shelf.put(file.sealed());
        for (n, id) in [FILM, FRAME].into_iter().enumerate() {
            let opened = shelf.open(&api, id, 100).await.unwrap();
            assert_eq!(opened.as_slice(), b"picture");
            let request = format!("GET /assets/{id} ");
            assert!(seen.lock().unwrap()[n].starts_with(&request));
        }
        assert_eq!(shelf.open(&api, FILM, 6).await.err(), Some(INVALID));
        assert_eq!(asked(), 2);
        // A video is played out of memory, by the id alone.
        let known = message(file.metadata()).private_files().next().unwrap();
        let (events, mut heard) = tokio::sync::mpsc::channel(1);
        let api = Arc::new(api);
        let started = fetch::spawn_private(api.clone(), shelf.clone(), known, events);
        assert!(started.attachment == format!("sealed:{FILM}") && started.result.is_none());
        let Some(Event::Social(View::Media(came))) = heard.recv().await else {
            panic!("no answer")
        };
        let Some(Ok(Source::Video(Input::Memory(film)))) = came.result else {
            panic!("{came:?}")
        };
        assert_eq!(&film[..], b"picture");
        // The keys go while a file is on its way: it comes to nobody.
        let mut late = Box::pin(shelf.open(&api, FILM, 100));
        tokio::select! {
            biased;
            _ = &mut late => panic!("before it was asked for"),
            _ = async {} => {}
        }
        shelf.clear();
        assert_eq!(late.await.err(), Some(LOCKED));
    }

    #[test]
    fn an_opened_file_never_has_an_address() {
        let (file, _) = file();
        let film = message(file.metadata()).private_files().next().unwrap();
        assert_eq!(film.content_type, "video/webm");
        assert_eq!((film.width, film.height), (Some(640), None));
        assert_eq!(film.duration(), Some(2.5));
        // Nor an id that any request to the server would take.
        assert_eq!(film.id, format!("sealed:{FILM}"));
        assert!(!crate::http::valid_id(&film.id));
        assert_eq!(film.preview_url, Some(format!("sealed:{FILM}")));
        // What does not open here whole is saved or left, not played.
        let sized = |id: &str, size| {
            fetch::playable(&stellarr_cache::Attachment {
                id: id.into(),
                size,
                ..film.clone()
            })
        };
        assert!(sized(&film.id, LIMIT) && !sized(&film.id, LIMIT + 1));
        assert!(sized(FILM, LIMIT + 1));
        assert_eq!(film.poster_url, Some(format!("sealed:{FRAME}")));
        assert_eq!(film.poster(), None);
        // Whatever the message says of itself.
        let lies = message(json!({
            "id": "0f0e-32", "name": "a.png", "size": 1, "contentType": "image/png",
            "previewUrl": "https://example.org/a.png", "posterUrl": "/assets/0f0e-32/poster",
        }));
        let file = lies.private_files().next().unwrap();
        assert_eq!(file.preview_url.as_deref(), Some("sealed:0f0e-32"));
        assert_eq!(file.poster_url, None);
        assert!(lies.plain_files().next().is_none());
    }
}
