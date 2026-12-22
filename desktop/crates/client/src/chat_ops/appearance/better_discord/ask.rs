//! Reading for a window: on a thread of its own, apart from the session, and
//! given up once nobody waits for it.
use super::*;
use tokio::sync::oneshot::{self, error::TryRecvError};

/// What to read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// A theme file on the disk.
    File(std::path::PathBuf),
    /// What [from_address] takes.
    Address(String),
    /// The address of a theme's [Wallpaper].
    Picture(String),
}
#[derive(Debug)]
pub enum Answer {
    Found(Found),
    Picture(Arc<[u8]>),
}
/// An answer on its way. Dropping it ends the reading.
pub struct Asked(oneshot::Receiver<Result<Answer, Refusal>>);

impl Ask {
    async fn read(self) -> Result<Answer, Refusal> {
        match self {
            Self::File(path) => from_file(&path).await.map(Answer::Found),
            Self::Address(address) => from_address(&address).await.map(Answer::Found),
            Self::Picture(address) => picture(&address).await.map(Answer::Picture),
        }
    }
    /// Starts reading, and calls `wake` once the answer is there.
    pub fn send(self, wake: impl FnOnce() + Send + 'static) -> Asked {
        let (mut give, take) = oneshot::channel();
        std::thread::spawn(move || {
            let mut runtime = tokio::runtime::Builder::new_current_thread();
            let Ok(runtime) = runtime.enable_all().build() else {
                return wake();
            };
            let answer = runtime.block_on(async {
                tokio::select! {
                    answer = self.read() => Some(answer),
                    () = give.closed() => None,
                }
            });
            if answer.is_some_and(|answer| give.send(answer).is_ok()) {
                wake()
            }
        });
        Asked(take)
    }
}
impl Asked {
    /// The answer once it is there.
    pub fn take(&mut self) -> Option<Result<Answer, Refusal>> {
        match self.0.try_recv() {
            Ok(answer) => Some(answer),
            Err(TryRecvError::Empty) => None,
            // The thread is gone without one.
            Err(TryRecvError::Closed) => Some(Err(Refusal::Failed)),
        }
    }
}

#[test]
fn an_answer_wakes_whoever_waits_for_it() {
    let (tx, rx) = std::sync::mpsc::channel();
    let ask = Ask::Address("http://example.test/a.theme.css".into());
    let mut asked = ask.send(move || tx.send(()).unwrap());
    rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(matches!(asked.take(), Some(Err(Refusal::NotHttps))));
}
