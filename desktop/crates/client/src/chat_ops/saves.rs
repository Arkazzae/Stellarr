//! Files on their way into the downloads folder. Each is saved on its own,
//! as a browser does it, and neither a change of channel nor of server stops
//! any. Ending the session does.
use super::*;
use std::{collections::HashMap, sync::Arc};
use tokio::{
    sync::Semaphore,
    task::{Id, JoinSet},
};

/// How many files are read at a time. Each is in memory whole until it is
/// written, so the rest wait for one of these to be done.
const READ: usize = 3;

/// How the saving of one file goes on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Bytes that are in, of the file's size.
    Got {
        got: u64,
        size: u64,
    },
    Saved(PathBuf),
    Failed(&'static str),
}

/// What a save counts: the bytes in, and the size once the file is found.
#[derive(Default)]
pub(crate) struct Count {
    pub(super) got: AtomicU64,
    size: AtomicU64,
}

struct Job {
    task: Id,
    count: Arc<Count>,
    told: u64,
}

/// The saves under way and those waiting, by the file's id. Dropping the
/// set ends them.
pub(crate) struct Jobs {
    set: JoinSet<(String, ResultWire<PathBuf>)>,
    running: HashMap<String, Job>,
    places: Arc<Semaphore>,
}
impl Default for Jobs {
    fn default() -> Self {
        Self {
            set: JoinSet::new(),
            running: HashMap::new(),
            places: Arc::new(Semaphore::new(READ)),
        }
    }
}

impl Jobs {
    /// Saves file `id` of `message`, one of the open channel's or of a
    /// thread's in it. A file that is being saved goes on as it is.
    pub(crate) fn start(
        &mut self,
        api: &Api,
        cache: &Cache,
        message: String,
        id: String,
    ) -> ResultWire<()> {
        if self.running.contains_key(&id) {
            return Ok(());
        }
        validate_scope(api, cache, false)?;
        let file = carried(api, cache, message, id.clone())?;
        let api = api.clone();
        self.run(id, move |count| async move {
            let file = file.await?;
            count.size.store(file.size, Ordering::Relaxed);
            let dir = crate::system::downloads().ok_or(FILE_ERROR)?;
            download(&api, &file, &dir, &count.got).await
        });
        Ok(())
    }
    fn run<F>(&mut self, id: String, work: impl FnOnce(Arc<Count>) -> F)
    where
        F: Future<Output = ResultWire<PathBuf>> + Send + 'static,
    {
        let count = Arc::<Count>::default();
        let work = work(count.clone());
        let (name, places) = (id.clone(), self.places.clone());
        let job = async move {
            let _place = places.acquire().await;
            (name, work.await)
        };
        let task = self.set.spawn(job).id();
        let told = 0;
        self.running.insert(id, Job { task, count, told });
    }
    pub(crate) fn busy(&self) -> bool {
        !self.running.is_empty()
    }
    /// The next file that is in, or that failed. One whose work broke down
    /// is told as failed too.
    pub(crate) async fn finished(&mut self) -> Option<(String, ResultWire<PathBuf>)> {
        let (id, result) = match self.set.join_next().await? {
            Ok(done) => done,
            Err(e) => {
                let mut jobs = self.running.iter();
                let (id, _) = jobs.find(|(_, job)| job.task == e.id())?;
                (id.clone(), Err(FILE_ERROR))
            }
        };
        self.running.remove(&id);
        Some((id, result))
    }
    /// The files whose count moved since the last look.
    pub(crate) fn progress(&mut self) -> Vec<(String, Step)> {
        self.running
            .iter_mut()
            .filter_map(|(id, job)| {
                let got = job.count.got.load(Ordering::Relaxed);
                let size = job.count.size.load(Ordering::Relaxed);
                (got != job.told).then(|| {
                    job.told = got;
                    (id.clone(), Step::Got { got, size })
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::oneshot;

    /// Two files at once: the quick one is in while the slow one still
    /// counts, and a count is told once.
    #[tokio::test]
    async fn a_slow_file_holds_up_no_other_and_counts_what_came() {
        let mut jobs = Jobs::default();
        let (go, wait) = oneshot::channel::<()>();
        let (told, counted) = oneshot::channel();
        jobs.run("slow".into(), |count| async move {
            count.size.store(10, Ordering::Relaxed);
            count.got.store(4, Ordering::Relaxed);
            told.send(()).unwrap();
            wait.await.unwrap();
            Err(NETWORK)
        });
        jobs.run("quick".into(), |_| async { Ok(PathBuf::from("quick.txt")) });
        let quick = jobs.finished().await.unwrap();
        assert_eq!(quick, ("quick".into(), Ok(PathBuf::from("quick.txt"))));
        counted.await.unwrap();
        let step = Step::Got { got: 4, size: 10 };
        assert_eq!(jobs.progress(), [("slow".into(), step)]);
        assert!(jobs.progress().is_empty() && jobs.busy());
        go.send(()).unwrap();
        assert_eq!(jobs.finished().await, Some(("slow".into(), Err(NETWORK))));
        jobs.run("broken".into(), |_| async { panic!("no room") });
        let broken = Some(("broken".into(), Err(FILE_ERROR)));
        assert_eq!(jobs.finished().await, broken);
        assert!(!jobs.busy());
    }

    #[tokio::test]
    async fn the_fourth_file_waits_until_one_of_three_is_in() {
        let mut jobs = Jobs::default();
        let begun = Arc::new(AtomicU64::new(0));
        let mut gates = vec![];
        for n in 0..5 {
            let (go, wait) = oneshot::channel::<()>();
            gates.push(go);
            let begun = begun.clone();
            jobs.run(format!("f{n}"), |_| async move {
                begun.fetch_add(1, Ordering::Relaxed);
                let _ = wait.await;
                Err(NETWORK)
            });
        }
        for (done, go) in gates.into_iter().enumerate() {
            // Every task gets its turn before the count.
            for _ in 0..20 {
                tokio::task::yield_now().await;
            }
            let most = (done + READ).min(5) as u64;
            assert_eq!(begun.load(Ordering::Relaxed), most);
            let _ = go.send(());
            assert_eq!(jobs.finished().await.unwrap().0, format!("f{done}"));
        }
        assert!(!jobs.busy());
    }
}
