//! The voice's own thread. A call's sound, its sockets and its devices run
//! there on a runtime of their own, so a busy chat (a long history read, a
//! slow disk, a backlog to decrypt) never holds back a frame. One thread
//! serves the client's whole life: each sign-in's voice runs on it in turn,
//! and the last one has ended, its devices closed, before the next begins.

use super::{
    Api, Ends, Event, KeyRequests, LOST, Output, Receiver, Update, board, outbox::Outbox, run_calls,
};
use std::{future::Future, panic::AssertUnwindSafe, pin::Pin, sync::Arc};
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
        rx: Receiver,
        out: &Output,
        keys: Ends,
        requests: KeyRequests,
    ) {
        let mail = Outbox::default();
        // The call a fault ended, which the next voice must not join again.
        let mut ended = None;
        let mut first = true;
        loop {
            let job = {
                let (api, mut rx, keys, requests, mail) = (
                    api.clone(),
                    rx.clone(),
                    keys.clone(),
                    requests.clone(),
                    mail.clone(),
                );
                move || async move {
                    if first {
                        let account = board::Account::load(&api).await;
                        mail.emit(Event::Voice(Update::Account(Box::new(account))))
                            .await;
                    }
                    if let Some(generation) = ended {
                        let _ = rx
                            .wait_for(|next| {
                                next.as_ref().is_none_or(|t| t.generation != generation)
                            })
                            .await;
                    }
                    run_calls(api, rx, &mail, keys, requests).await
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
            first = false;
            ended = rx.borrow().as_ref().map(|t| t.generation);
            if let Some(generation) = ended {
                out.emit(Event::Voice(Update::Failed(generation, LOST)))
                    .await;
            }
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
    }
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
