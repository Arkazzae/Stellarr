//! The picker's list, read beside the worker's other requests: one the server
//! leaves waiting holds neither a message nor the next list back. As on the
//! web, every opening of the picker asks again and only the newest question
//! is answered.
use super::*;
use std::{future::Future, pin::Pin, sync::Arc};

type Read = Pin<Box<dyn Future<Output = ResultWire<View>>>>;

#[derive(Default)]
pub(crate) struct Listing(Option<(String, Read)>);

impl Listing {
    /// Asks for the list of `place` for the scene in `room`, and lets go of
    /// a question that has no answer yet.
    pub fn ask(
        &mut self,
        api: &Arc<Api>,
        scope: &stellarr_cache::Scope,
        room: String,
        place: String,
    ) {
        let (api, scope) = (api.clone(), scope.clone());
        let read = async move {
            // Only a started activity has updates to send.
            let (updates, _) = mpsc::channel(1);
            execute(&api, &scope, Request::List(place), updates).await
        };
        self.0 = Some((room, Box::pin(read)));
    }
    /// The room that asked, and the list or why there is none. Waits while
    /// nothing is asked.
    pub async fn answer(&mut self) -> (String, ResultWire<View>) {
        let Some((_, read)) = &mut self.0 else {
            return std::future::pending().await;
        };
        let view = read.await;
        let room = self.0.take().map(|(room, _)| room).unwrap_or_default();
        (room, view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::{TcpListener, TcpStream},
    };

    /// The next question that reaches the server.
    async fn question(server: &TcpListener) -> TcpStream {
        let (mut tcp, _) = server.accept().await.unwrap();
        let (mut request, mut chunk) = (Vec::new(), [0; 1024]);
        while !request.ends_with(b"}") {
            let n = tcp.read(&mut chunk).await.unwrap();
            assert!(n > 0);
            request.extend_from_slice(&chunk[..n]);
        }
        assert!(request.starts_with(b"POST /api/activities/personal/list "));
        tcp
    }

    #[tokio::test]
    async fn a_picker_opened_again_does_not_wait_for_its_first_question() {
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api = Arc::new(Api {
            origin: format!("http://{}", server.local_addr().unwrap()),
            cookie: "mock=only".parse().unwrap(),
            server: String::new(),
            client: Default::default(),
        });
        let scope = stellarr_cache::Scope {
            origin: api.origin.clone(),
            user_id: "me".into(),
            server_id: String::new(),
            channel_id: String::new(),
        };
        let mut listing = Listing::default();
        let steps = async {
            listing.ask(&api, &scope, "first".into(), "personal".into());
            // The server takes the question and never answers it.
            let mut unanswered = tokio::select! {
                _ = listing.answer() => panic!("nobody answered"),
                tcp = question(&server) => tcp,
            };
            listing.ask(&api, &scope, "second".into(), "personal".into());
            let serve = async {
                let mut tcp = question(&server).await;
                let body = json!({"activities":[],"live":null,"voiceOnly":[],"owner":null});
                let body = body.to_string();
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
                tcp.write_all((head + &body).as_bytes()).await.unwrap();
                tcp
            };
            let ((room, view), _open) = tokio::join!(listing.answer(), serve);
            assert_eq!(room, "second");
            assert!(matches!(view, Ok(View::Catalogue(place, _)) if place == "personal"));
            // Nobody waits for the first one any more.
            assert_eq!(unanswered.read(&mut [0; 16]).await.unwrap_or(0), 0);
        };
        tokio::time::timeout(Duration::from_secs(20), steps)
            .await
            .expect("the second question waits for the first");
    }
}
