//! The thread that translates. It starts with the first text, works behind
//! everything else the computer does, and lets the model go when nothing has
//! come for a while.
use super::{Kept, files};
use crate::social::Secret;
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, mpsc},
    time::Duration,
};
use stellarr_translate::Translator;
use tokio::sync::oneshot;

/// Its name. What it panics with may quote a message, so the app's panic hook
/// leaves that out.
pub const THREAD: &str = "stellarr-translate";
/// A model takes some 40 MB of memory and a moment to read again.
const IDLE: Duration = Duration::from_secs(5 * 60);
/// No message is this long. Longer ones are not worth minutes of work.
const MOST: usize = 64 * 1024;

/// Why there is no translation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fault {
    /// A file of the model is gone or was not what it should be. It is
    /// removed.
    File,
    /// It could not be made of this text.
    Text,
}

struct Job {
    files: [Kept; 3],
    text: Arc<Secret>,
    made: oneshot::Sender<Result<Secret, Fault>>,
}

/// A model that is read, as what makes a text into its translation.
pub(super) type Loaded = Box<dyn Fn(&str) -> String>;
/// Reads a model's three files.
type Load = fn([Vec<u8>; 3]) -> Option<Loaded>;

/// The thread, once there was something for it.
pub(super) struct Desk {
    jobs: Option<mpsc::Sender<Job>>,
    load: Load,
    idle: Duration,
}

impl Default for Desk {
    fn default() -> Self {
        Self::new(load, IDLE)
    }
}

impl Desk {
    pub fn new(load: Load, idle: Duration) -> Self {
        Self {
            jobs: None,
            load,
            idle,
        }
    }
    /// Gives it a text. The answer breaks off when there is no thread.
    pub fn ask(
        &mut self,
        files: [Kept; 3],
        text: Arc<Secret>,
    ) -> oneshot::Receiver<Result<Secret, Fault>> {
        let (made, answer) = oneshot::channel();
        let (load, idle) = (self.load, self.idle);
        let jobs = self.jobs.get_or_insert_with(|| {
            let (jobs, inbox) = mpsc::channel();
            let thread = std::thread::Builder::new().name(THREAD.into());
            let _ = thread.spawn(move || run(&inbox, load, idle));
            jobs
        });
        if jobs.send(Job { files, text, made }).is_err() {
            self.jobs = None;
        }
        answer
    }
    /// Lets the thread end, and the model with it.
    pub fn close(&mut self) {
        self.jobs = None;
    }
}

fn load([model, shortlist, vocabulary]: [Vec<u8>; 3]) -> Option<Loaded> {
    match Translator::new(model, &shortlist, &vocabulary) {
        Ok(translator) => Some(Box::new(move |text: &str| translator.translate(text))),
        Err(error) => {
            crate::journal::note(format!("translation: {error}"));
            None
        }
    }
}

fn run(inbox: &mpsc::Receiver<Job>, load: Load, idle: Duration) {
    step_back();
    // The model, by the name of its first file.
    let mut loaded: Option<(&'static str, Loaded)> = None;
    loop {
        let job = match &loaded {
            Some(_) => inbox.recv_timeout(idle),
            None => inbox
                .recv()
                .map_err(|_| mpsc::RecvTimeoutError::Disconnected),
        };
        let job = match job {
            Ok(job) => job,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                loaded = None;
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
        // The language was changed before its turn came.
        if job.made.is_closed() {
            continue;
        }
        let made = catch_unwind(AssertUnwindSafe(|| translate(&mut loaded, load, &job)));
        let made = made.unwrap_or_else(|_| {
            loaded = None;
            Err(Fault::Text)
        });
        let _ = job.made.send(made);
    }
}

fn translate(
    loaded: &mut Option<(&'static str, Loaded)>,
    load: Load,
    job: &Job,
) -> Result<Secret, Fault> {
    let name = job.files[0].file.sha256;
    if loaded.as_ref().is_none_or(|(model, _)| *model != name) {
        // Not two of them in memory at once.
        *loaded = None;
        // All three are looked at, so that one download mends them.
        let files = job.files.each_ref().map(files::read);
        let [Some(model), Some(shortlist), Some(vocabulary)] = files else {
            return Err(Fault::File);
        };
        let files = [model, shortlist, vocabulary];
        *loaded = Some((name, load(files).ok_or(Fault::Text)?));
    }
    let (_, translate) = loaded.as_ref().ok_or(Fault::Text)?;
    let text = job.text.reveal();
    if text.len() > MOST {
        return Err(Fault::Text);
    }
    Ok(Secret::new(translate(text)))
}

/// Puts this thread behind the others: a call and the interface go first.
/// When the system refuses, it only competes with them as any other.
fn step_back() {
    #[cfg(target_os = "linux")]
    {
        unsafe extern "C" {
            fn nice(by: std::ffi::c_int) -> std::ffi::c_int;
        }
        // SAFETY: a function of the C library with that signature. On Linux
        // it changes the calling thread only.
        unsafe { nice(10) };
    }
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn pthread_set_qos_class_self_np(class: u32, less: i32) -> i32;
        }
        const UTILITY: u32 = 0x11;
        // SAFETY: a function of the system's C library with that signature.
        unsafe { pthread_set_qos_class_self_np(UTILITY, 0) };
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
        };
        // SAFETY: the handle stands for the calling thread and needs no
        // closing.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
    }
}
