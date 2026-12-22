//! The voice's own thread. A call's sound, its sockets and its devices run
//! there on a runtime of their own, so a busy chat (a long history read, a
//! slow disk, a backlog to decrypt) never holds back a frame. One thread
//! serves the client's whole life: each sign-in's voice runs on it in turn,
//! and the last one has ended, its devices closed, before the next begins.

use super::{
    Api, Ends, Event, KeyRequests, LOST, Output, Receiver, Update, board, outbox::Outbox,
    preferences::Keeper, run_calls,
};
use std::{
    future::Future,
    panic::AssertUnwindSafe,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::sync::oneshot;

type Job = Box<dyn FnOnce() -> Pin<Box<dyn Future<Output = ()>>> + Send>;

pub struct VoiceThread {
    jobs: std::sync::mpsc::Sender<Job>,
}

impl VoiceThread {
    /// Without a thread of its own, the voice runs on the chat's, as it
    /// would anyway.
    pub fn start() -> Self {
        let (jobs, inbox) = std::sync::mpsc::channel::<Job>();
        let _ = std::thread::Builder::new()
            .name("stellarr-voice".into())
            .spawn(move || {
                for job in inbox {
                    // A fault ends the voice it was in, not the thread: the
                    // next one starts afresh on a runtime of its own.
                    let _ = std::panic::catch_unwind(AssertUnwindSafe(move || {
                        if let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                            .enable_all()
                            .build()
                        {
                            runtime.block_on(job());
                            runtime.shutdown_background();
                        }
                    }));
                }
            });
        Self { jobs }
    }
    /// Starts `job` on the thread. It ends of itself, or once the returned
    /// sender is dropped; the sender's `closed` tells when it has ended.
    /// Gives the job back to run here when the thread is gone.
    fn begin<F>(
        &self,
        job: impl FnOnce() -> F + Send + 'static,
    ) -> Result<oneshot::Sender<()>, (Job, oneshot::Sender<()>)>
    where
        F: Future<Output = ()> + 'static,
    {
        let (stop, stopped) = oneshot::channel::<()>();
        let job: Job = Box::new(move || {
            Box::pin(async move {
                tokio::select! {
                    biased;
                    _ = stopped => {}
                    _ = job() => {}
                }
            })
        });
        match self.jobs.send(job) {
            Ok(()) => Ok(stop),
            Err(back) => Err((back.0, stop)),
        }
    }
    /// The voice for one sign-in, until this future is dropped. Updates reach
    /// the window through `out` without the call ever waiting for it.
    pub(crate) async fn serve(
        &self,
        api: Arc<Api>,
        (rx, keeper): (Receiver, Arc<Keeper>),
        out: &Output,
        keys: Ends,
        requests: KeyRequests,
    ) {
        // A call that keeps its thread busy must not hold the chat's requests
        // back, nor the chat the call's.
        let api = Arc::new(api.apart());
        let mail = Outbox::default();
        // The call a fault ended, which the next voice must not join again.
        let mut ended = None;
        // Whether the account's settings have reached the window yet: a
        // voice that ends before they do leaves them to the next.
        let read = Arc::new(AtomicBool::new(false));
        loop {
            let job = {
                let (api, mut rx, keeper, keys, requests, mail, read) = (
                    api.clone(),
                    rx.clone(),
                    keeper.clone(),
                    keys.clone(),
                    requests.clone(),
                    mail.clone(),
                    read.clone(),
                );
                move || async move {
                    let settings = {
                        let (api, mail) = (api.clone(), mail.clone());
                        async move {
                            if !read.load(Ordering::Relaxed) {
                                account(&api, &mail).await;
                                read.store(true, Ordering::Relaxed);
                            }
                            keeper.follow(&api, &mail).await
                        }
                    };
                    let calls = async move {
                        if let Some(generation) = ended {
                            let _ = rx
                                .wait_for(|next| {
                                    next.as_ref().is_none_or(|t| t.generation != generation)
                                })
                                .await;
                        }
                        run_calls(api, rx, &mail, keys, requests).await
                    };
                    voice(settings, calls).await
                }
            };
            match self.begin(job) {
                Ok(mut stop) => {
                    tokio::select! {
                        _ = mail.forward(out) => {}
                        _ = stop.closed() => {}
                    }
                }
                Err((job, _stop)) => {
                    tokio::select! {
                        _ = mail.forward(out) => {}
                        _ = job() => {}
                    }
                }
            }
            // Only a fault ends a voice: the call it had fails as a lost one,
            // and the next voice starts after a pause, so a fault that comes
            // back at once does not spin.
            ended = rx.borrow().as_ref().map(|t| t.generation);
            if let Some(generation) = ended {
                out.emit(Event::Voice(Update::Failed(generation, LOST)))
                    .await;
            }
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
    }
}

/// One sign-in's voice: its calls, with the account's settings read
/// beside them, however long those take. The calls decide when it ends:
/// settings still being read then are dropped with them.
async fn voice(settings: impl Future<Output = ()>, calls: impl Future<Output = ()>) {
    tokio::pin!(settings, calls);
    tokio::select! {
        () = &mut calls => {}
        () = &mut settings => calls.await,
    }
}

/// How often the account's settings are read before the voice goes on
/// with what it has.
const ACCOUNT_TRIES: u32 = 5;

/// The account's settings for the voice. Ones that cannot be read are not
/// taken at their defaults, as the web keeps what the device has when its
/// read fails (ClientSettingsSync.tsx): a server that has not answered yet
/// says nothing of the account's voice or keys. They are read again a
/// while later, and only the last try goes on with what it could read, the
/// rest at the defaults the voice starts with anyway.
async fn account(api: &Api, mail: &Outbox) {
    let mut pause = std::time::Duration::from_secs(1);
    let mut tries = 1;
    let account = loop {
        let (account, whole) = board::Account::load(api).await;
        if whole || tries == ACCOUNT_TRIES {
            break account;
        }
        tokio::time::sleep(pause).await;
        (pause, tries) = (pause * 2, tries + 1);
    };
    mail.emit(Event::Voice(Update::Account(Box::new(account))))
        .await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::Mutex,
        time::{Duration, Instant},
    };

    // A voice that takes a while to let its devices go.
    struct Devices(Arc<Mutex<Vec<&'static str>>>);
    impl Drop for Devices {
        fn drop(&mut self) {
            std::thread::sleep(Duration::from_millis(50));
            self.0.lock().unwrap().push("closed");
        }
    }

    #[tokio::test]
    async fn each_voice_closes_before_the_next_opens() {
        let thread = VoiceThread::start();
        let log = Arc::new(Mutex::new(vec![]));
        let first = {
            let log = log.clone();
            thread
                .begin(move || async move {
                    let _devices = Devices(log.clone());
                    log.lock().unwrap().push("opened");
                    std::future::pending::<()>().await
                })
                .ok()
                .unwrap()
        };
        let started = Instant::now();
        while log.lock().unwrap().is_empty() && started.elapsed() < Duration::from_secs(5) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        drop(first);
        let mut second = {
            let log = log.clone();
            thread
                .begin(move || async move { log.lock().unwrap().push("opened") })
                .ok()
                .unwrap()
        };
        second.closed().await;
        assert_eq!(*log.lock().unwrap(), ["opened", "closed", "opened"]);
    }

    // A server whose first `failing` reads of the settings are refused.
    async fn settings_server(failing: u32) -> (Api, impl Future<Output = ()>) {
        use serde_json::json;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api = Api {
            origin: format!("http://{}", socket.local_addr().unwrap()),
            cookie: "mock=only".parse().unwrap(),
            server: "srv".into(),
            client: Default::default(),
        };
        let server = async move {
            let mut settings = 0;
            loop {
                let (mut tcp, _) = socket.accept().await.unwrap();
                let (mut request, mut chunk) = (Vec::new(), [0; 1024]);
                while !request.ends_with(b"\r\n\r\n") {
                    let n = tcp.read(&mut chunk).await.unwrap();
                    assert!(n > 0);
                    request.extend_from_slice(&chunk[..n]);
                }
                let request = String::from_utf8(request).unwrap();
                let (status, body) = if request.starts_with("GET /api/me/settings ") {
                    settings += 1;
                    if settings <= failing {
                        ("503 Service Unavailable", json!({}))
                    } else {
                        (
                            "200 OK",
                            json!({"voice":{"version":1,"soundboardVolume":72}}),
                        )
                    }
                } else {
                    assert!(request.starts_with("GET /api/me "), "{request}");
                    (
                        "200 OK",
                        json!({"id":"me","preferences":{"joinLeaveSound":true}}),
                    )
                };
                let body = body.to_string();
                let reply = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                tcp.write_all(reply.as_bytes()).await.unwrap();
            }
        };
        (api, server)
    }

    // What the outbox holds for the window.
    async fn delivered(mail: &Outbox) -> Vec<Event> {
        let (events, mut updates) = tokio::sync::mpsc::channel(4);
        let out = Output {
            events,
            wake: Box::new(|| {}),
        };
        tokio::select! {
            _ = mail.forward(&out) => unreachable!(),
            _ = tokio::time::sleep(Duration::from_millis(100)) => {}
        }
        let mut all = vec![];
        while let Ok(event) = updates.try_recv() {
            all.push(event)
        }
        all
    }

    // Settings the server could not give at first are read again, and the
    // voice hears of them once, as they are, never of their defaults.
    #[tokio::test]
    async fn account_settings_that_fail_are_read_again_rather_than_defaulted() {
        let (api, server) = settings_server(1).await;
        let mail = Outbox::default();
        let started = Instant::now();
        tokio::select! {
            _ = server => unreachable!(),
            _ = account(&api, &mail) => {}
        }
        assert!(started.elapsed() >= Duration::from_millis(900));
        let delivered = delivered(&mail).await;
        let [Event::Voice(Update::Account(account))] = &delivered[..] else {
            panic!("not one account")
        };
        let voice = account.voice.as_ref().unwrap();
        assert!(voice["soundboardVolume"] == 72 && account.arrivals);
    }

    // The calls decide when a voice ends: settings the server keeps
    // refusing do not hold it after its calls have ended, and settings read
    // at once do not end it while its calls go on.
    #[tokio::test]
    async fn a_voice_ends_with_its_calls_whatever_its_settings_do() {
        let (api, server) = settings_server(u32::MAX).await;
        let mail = Outbox::default();
        tokio::select! {
            _ = server => unreachable!(),
            _ = voice(
                account(&api, &mail),
                tokio::time::sleep(Duration::from_millis(50)),
            ) => {}
        }
        // A voice that waited for the settings would end only after their
        // last try, which delivers them.
        assert!(delivered(&mail).await.is_empty());
        let started = Instant::now();
        voice(async {}, tokio::time::sleep(Duration::from_millis(200))).await;
        assert!(started.elapsed() >= Duration::from_millis(200));
    }

    // A connection is read and written by the thread that opened it, so one
    // the chat shared with a busy call would keep its requests waiting: the
    // activities' list once never came while a call was on.
    #[tokio::test]
    async fn the_chat_asks_over_no_connection_of_the_voices() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api = Arc::new(Api {
            origin: format!("http://{}", socket.local_addr().unwrap()),
            cookie: "mock=only".parse().unwrap(),
            server: "srv".into(),
            client: Default::default(),
        });
        // Keeps every connection open and tells which one a request took.
        let (tell, mut asked) = tokio::sync::mpsc::unbounded_channel();
        let server = async {
            let mut open = tokio::task::JoinSet::new();
            loop {
                let (mut tcp, _) = socket.accept().await.unwrap();
                let number = open.len();
                let tell = tell.clone();
                open.spawn(async move {
                    let (mut request, mut chunk) = (Vec::new(), [0; 1024]);
                    while let Ok(n @ 1..) = tcp.read(&mut chunk).await {
                        request.extend_from_slice(&chunk[..n]);
                        if !request.ends_with(b"\r\n\r\n") {
                            continue;
                        }
                        let path = String::from_utf8(std::mem::take(&mut request)).unwrap();
                        let path = path.split(' ').nth(1).unwrap().to_owned();
                        tell.send((number, path)).unwrap();
                        let reply = "HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\n{\"id\":\"me\"}";
                        tcp.write_all(reply.as_bytes()).await.unwrap();
                    }
                });
            }
        };
        let (events, mut updates) = tokio::sync::mpsc::channel(4);
        let out = Output {
            events,
            wake: Box::new(|| {}),
        };
        let (_calls, rx) = tokio::sync::watch::channel(None);
        let keeper = Arc::new(Keeper::open(None));
        let (_ends, ends) = tokio::sync::watch::channel(());
        let (requests, _keys) = tokio::sync::mpsc::channel(1);
        let thread = VoiceThread::start();
        let chat = async {
            // The voice has read the account's settings: its connections
            // stay open, free for its next request.
            while !matches!(
                updates.recv().await.unwrap(),
                Event::Voice(Update::Account(_))
            ) {}
            let request = api.client.get(format!("{}/chat", api.origin));
            assert!(request.send().await.unwrap().status().is_success());
        };
        tokio::select! {
            _ = server => unreachable!(),
            _ = thread.serve(api.clone(), (rx, keeper), &out, ends, requests) => unreachable!(),
            done = tokio::time::timeout(Duration::from_secs(20), chat) => done.unwrap(),
        }
        let mut voices = vec![];
        while let Ok((number, path)) = asked.try_recv() {
            if path == "/chat" {
                assert!(!voices.contains(&number), "{number} is the voice's");
                assert!(!voices.is_empty());
                return;
            }
            voices.push(number);
        }
        panic!("the chat's request never came");
    }

    // A fault in one voice leaves the thread for the next.
    #[tokio::test]
    async fn a_fault_ends_only_its_own_voice() {
        let thread = VoiceThread::start();
        let mut faulty = thread
            .begin(|| async { panic!("a fault in the call") })
            .ok()
            .unwrap();
        faulty.closed().await;
        let (tell, told) = oneshot::channel();
        let _next = thread
            .begin(move || async move {
                let _ = tell.send(std::thread::current().name().map(str::to_owned));
            })
            .ok()
            .unwrap();
        assert_eq!(told.await.unwrap().as_deref(), Some("stellarr-voice"));
    }
}
