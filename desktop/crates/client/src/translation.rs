//! Messages in the reader's language, translated on this computer. The scene
//! names the texts it wants, the ones in view first, and names them anew as
//! it scrolls: one text is translated at a time, and what it no longer names
//! is not translated. The models come from the person's own server, once.
//!
//! What is translated stays in memory. Neither a text nor its length goes to
//! the log.
mod choice;
mod desk;
mod files;
#[cfg(test)]
mod tests;

use crate::{Event, Output, beside::Beside, http::Api, social::Secret};
use desk::{Desk, Fault};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use stellarr_translate::Pair;
pub use stellarr_translate::{Language, detect, guess};
use tokio::sync::{oneshot, watch};

pub use choice::{Choice, keep_automatic};
pub(crate) use choice::{automatic, save, section};
pub use desk::THREAD;

/// Numbers that no other text or request of this run has.
fn number() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

/// A text to translate, under a number its translation comes back with.
#[derive(Clone, Debug)]
pub struct Ask {
    pub id: u64,
    text: Arc<Secret>,
}
impl Ask {
    pub fn new(text: Arc<Secret>) -> Self {
        Self { id: number(), text }
    }
}

/// All that the scene wants of it.
#[derive(Clone, Debug, Default)]
pub struct Wish {
    /// The language to translate into, out of the other one; none while the
    /// person has translation off.
    pub into: Option<Language>,
    /// The first is translated first.
    pub texts: Vec<Ask>,
    fetch: u64,
}
impl Wish {
    /// Asks for the model, also after it could not be had. Without this it is
    /// fetched for the first text, once.
    pub fn fetch(&mut self) {
        self.fetch = number();
    }
}

/// Where the scene says what it wants.
#[derive(Clone, Debug)]
pub struct Asks(watch::Sender<Wish>);
impl Asks {
    /// The handle and where the worker reads it.
    pub fn new() -> (Self, watch::Receiver<Wish>) {
        let (sender, receiver) = watch::channel(Wish::default());
        (Self(sender), receiver)
    }
    /// Replaces the whole wish.
    pub fn set(&self, wish: Wish) {
        self.0.send_replace(wish);
    }
}

/// How the model of the wanted pair of languages is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Model {
    #[default]
    Checking,
    /// It is not on this computer. How many megabytes it has.
    Missing(u32),
    /// How much of it is in, up to 99 percent.
    Fetching(u8),
    Ready,
    /// The server does not have it, or has something else in its place.
    Unavailable,
    /// The way to the server or the disk failed it.
    Failed,
}

#[derive(Debug)]
pub enum Update {
    /// Where to say what is wanted, at the start and after each change of
    /// server.
    Asks(Asks),
    /// What the account has chosen, read at the start, and whether messages
    /// are translated by themselves on this device.
    Account(Choice, bool),
    /// Whether the account has taken a choice.
    Saved(Choice, bool),
    Model(Model),
    /// A text's translation, or that it could not be made.
    Done(u64, Option<Secret>),
}

/// Fetches the models and gives out the texts. Neither ends with a change of
/// server, only with the session.
pub(crate) struct Service {
    asks: Asks,
    wishes: watch::Receiver<Wish>,
    source: files::Source,
    desk: Desk,
    pair: Option<Pair>,
    model: Model,
    work: Work,
    /// The last request for the model that was followed.
    fetched: u64,
    /// The texts still named that need nothing more.
    answered: HashSet<u64>,
    /// The model turned out damaged on the disk and was fetched once more.
    mended: bool,
}

/// What goes on, one at a time.
enum Work {
    Nothing,
    Check(Beside<bool>),
    Fetch(Beside<Result<(), files::Fault>>, watch::Receiver<u64>),
    Translate(u64, oneshot::Receiver<Result<Secret, Fault>>),
}

enum Step {
    Checked(bool),
    Got(u64),
    Fetched(Result<(), files::Fault>),
    Translated(u64, Result<Secret, Fault>),
}

impl Work {
    /// What it comes to next. Asked again, it goes on where it was.
    async fn next(&mut self) -> Step {
        match self {
            Self::Nothing => std::future::pending().await,
            Self::Check(present) => Step::Checked(present.await),
            Self::Fetch(done, got) => tokio::select! {
                biased;
                result = &mut *done => Step::Fetched(result),
                Ok(()) = got.changed() => Step::Got(*got.borrow_and_update()),
            },
            Self::Translate(id, made) => {
                // A thread that could not start answers nothing.
                Step::Translated(*id, made.await.unwrap_or(Err(Fault::Text)))
            }
        }
    }
}

impl Service {
    pub fn new(api: &Api) -> Self {
        let dir = crate::system::data_dir().map(|dir| dir.join("translation"));
        let source = files::Source::new(api, dir, |pair| pair.files());
        Self::over(source, Desk::default())
    }
    fn over(source: files::Source, desk: Desk) -> Self {
        let (asks, wishes) = Asks::new();
        Self {
            asks,
            wishes,
            source,
            desk,
            pair: None,
            model: Model::default(),
            work: Work::Nothing,
            fetched: 0,
            answered: HashSet::new(),
            mended: false,
        }
    }

    pub async fn serve(&mut self, out: &Output) -> std::convert::Infallible {
        let tell = |update| out.emit(Event::Translation(update));
        tell(Update::Asks(self.asks.clone())).await;
        let mut told = None;
        loop {
            let wish = self.wishes.borrow_and_update().clone();
            let failed = self.follow(&wish);
            // Why they cannot be done comes first.
            if self.pair.is_some() && told != Some(self.model) {
                told = Some(self.model);
                tell(Update::Model(self.model)).await;
            }
            for id in failed {
                tell(Update::Done(id, None)).await;
            }
            let step = tokio::select! {
                // It ends only with this service, which keeps one of its ends.
                _ = self.wishes.changed() => continue,
                step = self.work.next() => step,
            };
            if let Some((id, made)) = self.took(step) {
                tell(Update::Done(id, made)).await;
            }
        }
    }

    /// Starts what `wish` needs next, and gives back the texts that cannot be
    /// translated.
    fn follow(&mut self, wish: &Wish) -> Vec<u64> {
        let pair = wish.into.map(|into| Pair::from(into.other()));
        if pair != self.pair {
            self.pair = pair;
            self.mended = false;
            self.model = Model::Checking;
            self.work = match pair {
                Some(pair) => Work::Check(self.source.check(pair)),
                None => Work::Nothing,
            };
            if pair.is_none() {
                self.desk.close();
            }
        }
        let Some(pair) = pair else {
            return vec![];
        };
        let named = |id: &u64| wish.texts.iter().any(|ask| ask.id == *id);
        self.answered.retain(named);
        let mut left = (wish.texts.iter()).filter(|ask| !self.answered.contains(&ask.id));
        match self.model {
            // The request is followed once it is known what there is.
            Model::Checking => {}
            Model::Fetching(_) => self.fetched = self.fetched.max(wish.fetch),
            Model::Ready => {
                self.fetched = self.fetched.max(wish.fetch);
                if let (Work::Nothing, Some(ask)) = (&self.work, left.next()) {
                    let files = self.source.paths(pair);
                    self.work = Work::Translate(ask.id, self.desk.ask(files, ask.text.clone()));
                }
            }
            Model::Missing(_) | Model::Unavailable | Model::Failed => {
                let first = matches!(self.model, Model::Missing(_)) && left.next().is_some();
                if first || wish.fetch > self.fetched {
                    self.fetched = self.fetched.max(wish.fetch);
                    self.model = Model::Fetching(0);
                    let (count, got) = watch::channel(0);
                    self.work = Work::Fetch(self.source.fetch(pair, count), got);
                } else {
                    let failed: Vec<_> = left.map(|ask| ask.id).collect();
                    self.answered.extend(&failed);
                    return failed;
                }
            }
        }
        vec![]
    }

    /// Goes by what the work came to: a text that is done.
    fn took(&mut self, step: Step) -> Option<(u64, Option<Secret>)> {
        let pair = self.pair?;
        if let Step::Got(got) = step {
            let percent = (got * 100 / self.source.size(pair)).min(99) as u8;
            self.model = Model::Fetching(percent);
            return None;
        }
        self.work = Work::Nothing;
        match step {
            Step::Checked(true) | Step::Fetched(Ok(())) => self.model = Model::Ready,
            Step::Checked(false) => self.model = self.missing(pair),
            Step::Fetched(Err(files::Fault::Other)) => self.model = Model::Unavailable,
            Step::Fetched(Err(files::Fault::Lost)) => self.model = Model::Failed,
            // The damaged file is gone. The text is still to be done, and
            // brings the file back once.
            Step::Translated(_, Err(Fault::File)) => {
                self.model = if self.mended {
                    Model::Failed
                } else {
                    self.missing(pair)
                };
                self.mended = true;
            }
            Step::Translated(id, made) => {
                self.answered.insert(id);
                return Some((id, made.ok()));
            }
            Step::Got(_) => {}
        }
        None
    }

    fn missing(&self, pair: Pair) -> Model {
        Model::Missing(self.source.size(pair).div_ceil(1 << 20) as u32)
    }
}

/// Where one file of a model is kept, and what it has to be.
#[derive(Clone, Debug)]
struct Kept {
    path: PathBuf,
    file: stellarr_translate::File,
}
