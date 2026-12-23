//! Files on their way into the downloads folder. Each is saved on its own,
//! as a browser does it, and neither a change of channel nor of server stops
//! any. Ending the session does.
use super::*;
use bytes::Bytes;
use std::{
    collections::HashMap,
    io::{self, Write},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use stellarr_downloads::Saving;
use tokio::{
    sync::{Semaphore, mpsc},
    task::{AbortHandle, JoinSet},
    time::timeout,
};

/// How many files are read at a time; the rest wait for one of these to be
/// done. One out of an encrypted message is in memory until it is all there,
/// as only then can it be told whether it is what was sent.
const READ: usize = 3;
/// How many pieces of a file wait for the disk before no more are read.
const PIECES: usize = 8;
/// How long the server may send nothing before the place goes to the next
/// file. A large one may take hours.
const SILENCE: Duration = Duration::from_secs(60);
const LONGEST: Duration = Duration::from_secs(24 * 60 * 60);
pub(crate) const NOT_SAVED: &str = "Nie udało się zapisać pliku w folderze Pobrane.";

/// Removes what was half saved when the app was closed. For its start.
pub fn tidy() {
    let work = || {
        if let Some(dir) = crate::system::downloads() {
            stellarr_downloads::tidy(&dir)
        }
    };
    let thread = std::thread::Builder::new().name("stellarr-tidy".into());
    let _ = thread.spawn(work);
}

/// Saves `file` in `dir`, writing it as it comes and counting into `got` the
/// bytes that are in. One that breaks off, or is not of the size its message
/// says, leaves nothing there; one the disk has no room for is not read.
pub(crate) async fn download(
    api: &Api,
    file: &Attachment,
    dir: &Path,
    got: &AtomicU64,
) -> ResultWire<PathBuf> {
    let (dir, name, mime) = (dir.to_owned(), file.name.clone(), file.content_type.clone());
    let size = file.size;
    let saved = poured(api, file, got, move |pieces| {
        let mut saving = Saving::start(&dir, &name, &mime, size)?;
        written(pieces, &mut saving)?;
        saving.finish()
    });
    saved.await?.map_err(|_| NOT_SAVED)
}
/// Writes the pieces of a file until all are in.
fn written(mut pieces: mpsc::Receiver<Option<Bytes>>, to: &mut impl Write) -> io::Result<()> {
    while let Some(piece) = pieces.blocking_recv() {
        match piece {
            Some(bytes) => to.write_all(&bytes)?,
            None => return Ok(()),
        }
    }
    Err(io::ErrorKind::UnexpectedEof.into())
}
/// Gives the pieces of `file` to `disk`, on a thread where it may take its
/// time, and none once all are in. They end without it when the file breaks
/// off or nobody waits for it any more.
async fn poured<T: Send + 'static>(
    api: &Api,
    file: &Attachment,
    got: &AtomicU64,
    disk: impl FnOnce(mpsc::Receiver<Option<Bytes>>) -> T + Send + 'static,
) -> ResultWire<T> {
    let asked = timeout(SILENCE, asset(api, file, LONGEST));
    let mut res = asked.await.map_err(|_| NETWORK)??;
    let (pieces, taken) = mpsc::channel(PIECES);
    let disk = tokio::task::spawn_blocking(move || disk(taken));
    let read = async move {
        let mut sum = 0;
        loop {
            let piece = tokio::select! {
                // A disk that takes no more says why when it ends.
                () = pieces.closed() => return Ok(()),
                piece = timeout(SILENCE, res.chunk()) => piece,
            };
            let piece = piece.map_err(|_| NETWORK)?.map_err(|_| NETWORK)?;
            sum += piece.as_ref().map_or(0, |p| p.len() as u64);
            let last = piece.is_none();
            if sum > file.size || last && sum != file.size {
                return Err(INVALID);
            }
            if pieces.send(piece).await.is_err() || last {
                return Ok(());
            }
            got.store(sum, Ordering::Relaxed);
        }
    };
    let result: ResultWire<()> = read.await;
    // Told only once the disk is done, also with what broke off.
    let done = disk.await.map_err(|_| NOT_SAVED)?;
    result.map(|()| done)
}

/// How the saving of one file goes on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Bytes that are in, of the file's size.
    Got {
        got: u64,
        size: u64,
    },
    Saved(PathBuf),
    /// Given up when it was asked for.
    Stopped,
    Failed(&'static str),
}

/// What a save counts: the bytes in, and the size once the file is found.
#[derive(Default)]
pub(crate) struct Count {
    pub(crate) got: AtomicU64,
    pub(crate) size: AtomicU64,
}

struct Job {
    task: AbortHandle,
    count: Arc<Count>,
    told: u64,
}

/// The saves under way and those waiting, by the file's id. Dropping the
/// set ends them.
pub(crate) struct Jobs {
    set: JoinSet<ResultWire<PathBuf>>,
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
        if self.saving(&id) {
            return Ok(());
        }
        validate_scope(api, cache, false)?;
        let file = carried(api, cache, message, id.clone())?;
        let api = api.clone();
        self.run(id, move |count| async move {
            let file = file.await?;
            count.size.store(file.size, Ordering::Relaxed);
            let dir = crate::system::downloads().ok_or(NOT_SAVED)?;
            download(&api, &file, &dir, &count.got).await
        });
        Ok(())
    }
    pub(crate) fn saving(&self, id: &str) -> bool {
        self.running.contains_key(id)
    }
    /// Saves the file known as `id`; `work` counts what is in.
    pub(crate) fn run<F>(&mut self, id: String, work: impl FnOnce(Arc<Count>) -> F)
    where
        F: Future<Output = ResultWire<PathBuf>> + Send + 'static,
    {
        let count = Arc::<Count>::default();
        let work = work(count.clone());
        let places = self.places.clone();
        let job = async move {
            let _place = places.acquire().await;
            work.await
        };
        let task = self.set.spawn(job);
        let told = 0;
        self.running.insert(id, Job { task, count, told });
    }
    /// Gives up the save of `id`, and what is in of it goes; whether one was
    /// under way.
    pub(crate) fn stop(&mut self, id: &str) -> bool {
        let Some(job) = self.running.remove(id) else {
            return false;
        };
        job.task.abort();
        true
    }
    pub(crate) fn busy(&self) -> bool {
        !self.running.is_empty()
    }
    /// The next file that is in, or that failed. One whose work broke down
    /// is told as failed too, and nothing is told of one given up.
    pub(crate) async fn finished(&mut self) -> Option<(String, ResultWire<PathBuf>)> {
        let (task, result) = match self.set.join_next_with_id().await? {
            Ok(done) => done,
            Err(e) => (e.id(), Err(NOT_SAVED)),
        };
        let mut jobs = self.running.iter();
        let (id, _) = jobs.find(|(_, job)| job.task.id() == task)?;
        let id = id.clone();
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
    use std::{
        fs,
        io::Read,
        net::{TcpListener, TcpStream},
        time::Instant,
    };
    use tokio::sync::oneshot;

    /// A server that answers what it is asked, given the path, with `answer`.
    fn served(answer: fn(&str, &mut TcpStream) -> io::Result<()>) -> Api {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", socket.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut stream in socket.incoming().flatten() {
                std::thread::spawn(move || {
                    let (mut asked, mut byte) = (vec![], [0]);
                    while !asked.ends_with(b"\r\n\r\n") {
                        stream.read_exact(&mut byte).unwrap();
                        asked.extend(byte);
                    }
                    let asked = String::from_utf8(asked).unwrap();
                    let path = asked.split(' ').nth(1).unwrap();
                    // The client may have had enough.
                    let _ = answer(path, &mut stream);
                });
            }
        });
        Api {
            origin,
            cookie: "sid=mock".parse().unwrap(),
            server: "srv".into(),
            client: reqwest::Client::new(),
        }
    }
    fn head(to: &mut TcpStream, size: u64) -> io::Result<()> {
        write!(
            to,
            "HTTP/1.1 200 OK\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n"
        )
    }
    fn file(id: &str, name: &str, size: u64) -> Attachment {
        Attachment {
            id: id.into(),
            name: name.into(),
            size,
            ..Attachment::default()
        }
    }
    fn folder(name: &str) -> PathBuf {
        let name = format!("stellarr-saves-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&dir);
        dir
    }
    fn inside(dir: &Path) -> Vec<String> {
        let entries = fs::read_dir(dir).into_iter().flatten().flatten();
        let names = entries.map(|e| e.file_name().into_string().unwrap());
        let mut names: Vec<_> = names.collect();
        names.sort();
        names
    }

    #[tokio::test]
    async fn a_file_over_64_mib_goes_to_the_disk_as_it_comes() {
        const SIZE: u64 = 65 * 1024 * 1024 + 7;
        let api = served(|_, to| {
            head(to, SIZE)?;
            io::copy(&mut io::repeat(7).take(SIZE), to).map(drop)
        });
        let file = file("big", "film.mp4", SIZE);
        // What comes in while a slow disk writes nothing is what is held.
        let got = Arc::new(AtomicU64::new(0));
        let seen = got.clone();
        let slow = move |mut pieces: mpsc::Receiver<Option<Bytes>>| {
            std::thread::sleep(Duration::from_millis(300));
            let (mut written, mut held) = (0, 0);
            while let Some(Some(piece)) = pieces.blocking_recv() {
                held = held.max(seen.load(Ordering::Relaxed) - written);
                written += piece.len() as u64;
            }
            (written, held)
        };
        let (written, held) = poured(&api, &file, &got, slow).await.unwrap();
        assert_eq!(written, SIZE);
        assert!(held > 0 && held < 8 * 1024 * 1024, "{held}");
        let dir = folder("big");
        let path = download(&api, &file, &dir, &got).await.unwrap();
        assert_eq!(path, dir.join("film.mp4"));
        assert_eq!(fs::metadata(path).unwrap().len(), SIZE);
        assert_eq!(inside(&dir), ["film.mp4"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn a_save_that_breaks_off_or_is_given_up_leaves_nothing() {
        // The message says ten bytes each time.
        let api = served(|path, to| match path {
            "/assets/cut" => head(to, 10).and_then(|()| to.write_all(b"half")),
            "/assets/short" => head(to, 4).and_then(|()| to.write_all(b"half")),
            "/assets/long" => head(to, 12).and_then(|()| to.write_all(b"half of this")),
            _ => {
                head(to, 10)?;
                to.write_all(b"half")?;
                // The rest never comes.
                to.read(&mut [0]).map(drop)
            }
        });
        let dir = folder("broken");
        for (id, error) in [("cut", NETWORK), ("short", INVALID), ("long", INVALID)] {
            let file = file(id, "a.txt", 10);
            let saved = download(&api, &file, &dir, &AtomicU64::new(0)).await;
            assert_eq!(saved, Err(error), "{id}");
            assert!(dir.exists() && inside(&dir).is_empty(), "{id}");
        }
        let mut jobs = Jobs::default();
        let to = dir.clone();
        jobs.run("stalled".into(), |count| async move {
            let file = file("stalled", "a.txt", 10);
            download(&api, &file, &to, &count.got).await
        });
        let patience = Instant::now() + Duration::from_secs(20);
        while inside(&dir) != [".stellarr-0.part"] {
            assert!(Instant::now() < patience);
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        // As at the end of the session.
        drop(jobs);
        while !inside(&dir).is_empty() {
            assert!(Instant::now() < patience);
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn a_save_given_up_says_nothing_more_and_may_begin_again() {
        let mut jobs = Jobs::default();
        assert!(!jobs.stop("plan"));
        let (keep, kept) = oneshot::channel::<()>();
        jobs.run("plan".into(), |_| async move {
            let _ = kept.await;
            Err(NETWORK)
        });
        assert!(jobs.stop("plan") && !jobs.busy() && !jobs.stop("plan"));
        let saved = PathBuf::from("plan.pdf");
        let path = saved.clone();
        jobs.run("plan".into(), |_| async move { Ok(path) });
        assert!(jobs.saving("plan"));
        let patience = Duration::from_secs(20);
        // The one given up ends first or last, and is not told either way.
        let mut told = vec![];
        for _ in 0..2 {
            told.extend(timeout(patience, jobs.finished()).await.unwrap());
        }
        assert_eq!(told, [("plan".to_owned(), Ok(saved))]);
        assert!(!jobs.busy() && keep.is_closed());
    }

    /// A disk that takes so many bytes more and then no other.
    struct Filling<'a>(&'a mut Saving, usize);
    impl Write for Filling<'_> {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if self.1 == 0 {
                return Err(io::ErrorKind::StorageFull.into());
            }
            let taken = self.0.write(&bytes[..bytes.len().min(self.1)])?;
            self.1 -= taken;
            Ok(taken)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.0.flush()
        }
    }

    #[tokio::test]
    async fn a_file_the_disk_has_no_room_for_ends_its_save_and_leaves_nothing() {
        const SIZE: u64 = 32 * 1024 * 1024;
        // More than any disk has, of which the server sends nothing.
        const NEVER: u64 = 1 << 60;
        let api = served(|path, to| {
            if path == "/assets/never" {
                head(to, NEVER)?;
                return to.read(&mut [0]).map(drop);
            }
            head(to, SIZE)?;
            io::copy(&mut io::repeat(7).take(SIZE), to).map(drop)
        });
        let dir = folder("full");
        let got = AtomicU64::new(0);
        let never = file("never", "a.zip", NEVER);
        let saved = timeout(SILENCE / 2, download(&api, &never, &dir, &got));
        assert_eq!(saved.await.unwrap(), Err(NOT_SAVED));
        assert!(dir.exists() && inside(&dir).is_empty());
        // One that fills up on the way, as others write to it too.
        let to = dir.clone();
        let filled = move |pieces| {
            let mut saving = Saving::start(&to, "b.zip", "", SIZE)?;
            let end = written(pieces, &mut Filling(&mut saving, 100_000));
            let part = to.join(inside(&to).pop().unwrap());
            Ok::<_, io::Error>((end.map_err(|e| e.kind()), fs::metadata(part)?.len()))
        };
        let file = file("big", "b.zip", SIZE);
        let end = poured(&api, &file, &got, filled).await.unwrap();
        assert_eq!(end.unwrap(), (Err(io::ErrorKind::StorageFull), 100_000));
        assert!(got.load(Ordering::Relaxed) < SIZE);
        assert!(inside(&dir).is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn three_files_that_stall_let_the_next_one_go_after_the_silence() {
        // Three go quiet: before the answer, before the file and in it.
        let api = served(|path, to| {
            match path {
                "/assets/mute" => {}
                "/assets/empty" => head(to, 4)?,
                "/assets/half" => head(to, 4).and_then(|()| to.write_all(b"ha"))?,
                _ => return head(to, 4).and_then(|()| to.write_all(b"here")),
            }
            to.read(&mut [0]).map(drop)
        });
        let dir = folder("stalled");
        let mut jobs = Jobs::default();
        for id in ["mute", "empty", "half", "next"] {
            let (api, to, file) = (api.clone(), dir.clone(), file(id, id, 4));
            jobs.run(id.into(), |count| async move {
                download(&api, &file, &to, &count.got).await
            });
        }
        let patience = Instant::now() + Duration::from_secs(20);
        while inside(&dir).len() < 2 || jobs.running["half"].count.got.load(Ordering::Relaxed) < 2 {
            assert!(Instant::now() < patience);
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        tokio::time::pause();
        tokio::time::advance(SILENCE / 2).await;
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
        assert!(jobs.set.try_join_next().is_none());
        assert_eq!(jobs.places.available_permits(), 0);
        tokio::time::advance(SILENCE / 2).await;
        tokio::time::resume();
        let mut ends = HashMap::new();
        while jobs.busy() {
            let end = timeout(SILENCE / 2, jobs.finished()).await;
            ends.extend(end.unwrap());
        }
        for id in ["mute", "empty", "half"] {
            assert_eq!(ends[id], Err(NETWORK), "{id}");
        }
        assert_eq!(ends["next"], Ok(dir.join("next")));
        assert_eq!(inside(&dir), ["next"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn two_files_of_one_name_are_both_kept() {
        // Each file says where it is from.
        let api = served(|path, to| {
            head(to, path.len() as u64)?;
            to.write_all(path.as_bytes())
        });
        let dir = folder("names");
        let [one, two] = ["one", "two"].map(|id| file(id, "notatka.txt", 11));
        let got = AtomicU64::new(0);
        let (first, second) = tokio::join!(
            download(&api, &one, &dir, &got),
            download(&api, &two, &dir, &got)
        );
        assert_eq!(fs::read(first.unwrap()).unwrap(), b"/assets/one");
        assert_eq!(fs::read(second.unwrap()).unwrap(), b"/assets/two");
        assert_eq!(inside(&dir), ["notatka (1).txt", "notatka.txt"]);
        fs::remove_dir_all(dir).unwrap();
    }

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
        let broken = Some(("broken".into(), Err(NOT_SAVED)));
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
