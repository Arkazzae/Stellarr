use super::*;
use crate::e2ee::locker::{Fault, Memory};
use std::cell::RefCell;

const ORIGIN: &str = "https://chat.example.test";
const OTHER: &str = "https://other.example.test";

/// This device: a folder and a keystore that outlive the app's runs.
struct Device {
    dir: PathBuf,
    store: Arc<Memory>,
}
impl Device {
    fn new() -> Self {
        Self {
            dir: std::env::temp_dir().join(format!("stellarr-drafts-{}", crate::new_message_id())),
            store: Arc::default(),
        }
    }
    /// A run of the app.
    fn start(&self) -> Keeper {
        Keeper::new(Some(self.store.clone()), self.dir.clone())
    }
    fn files(&self, origin: &str) -> Vec<PathBuf> {
        let folder = self.dir.join(hash(&["origin", origin]));
        let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
        entries.map(|e| e.path()).collect()
    }
    /// What a new run finds for `user`.
    async fn kept(&self, origin: &str, user: &str) -> Vec<(Place, String)> {
        words(
            self.start()
                .begin(1, origin.into(), user.into(), true)
                .await,
        )
    }
}
impl Drop for Device {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn words(drafts: Vec<(Place, Draft)>) -> Vec<(Place, String)> {
    let mut all: Vec<_> = drafts
        .into_iter()
        .map(|(place, draft)| (place, draft.text.to_string()))
        .collect();
    all.sort_by(|a, b| a.1.cmp(&b.1));
    all
}
fn channel(server: &str, channel: &str) -> Place {
    Place::Channel {
        server: server.into(),
        channel: channel.into(),
        thread: None,
    }
}
fn thread(server: &str, channel: &str, root: &str) -> Place {
    Place::Channel {
        server: server.into(),
        channel: channel.into(),
        thread: Some(root.into()),
    }
}
fn direct(id: &str) -> Place {
    Place::Direct(id.into())
}
fn draft(text: &str) -> Draft {
    Draft {
        text: text.to_owned().into(),
        ..Draft::default()
    }
}
/// Writes what waits and returns the places that could not be written.
async fn write(keeper: &mut Keeper) -> Vec<Place> {
    let failed = RefCell::new(vec![]);
    keeper
        .write(&|news| match news {
            News::Unsaved(place) => failed.borrow_mut().push(place),
            other => panic!("{other:?}"),
        })
        .await;
    failed.into_inner()
}

#[tokio::test]
async fn words_of_every_place_come_back_sealed_in_private_files() {
    let device = Device::new();
    let mut run = device.start();
    assert!(
        run.begin(1, ORIGIN.into(), "ja".into(), true)
            .await
            .is_empty()
    );
    // The keystore is not asked before there is something to keep.
    assert!(!device.store.holds(&item(ORIGIN)));
    let timed = Draft {
        text: "fn main() {}".to_owned().into(),
        code: Some("rust".into()),
        at: clock::parse("2026-12-24T18:00:00Z"),
    };
    assert!(timed.at.is_some());
    run.take(1, channel("s", "ogólny"), Some(timed.clone()));
    run.take(1, thread("s", "ogólny", "root"), Some(draft("w wątku")));
    run.take(1, channel("s2", "ogólny"), Some(draft("gdzie indziej")));
    run.take(1, direct("dm"), Some(draft("tajne słowa")));
    assert!(write(&mut run).await.is_empty());
    let files = device.files(ORIGIN);
    assert_eq!(files.len(), 4);
    for file in &files {
        let bytes = std::fs::read(file).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let name = file.file_name().unwrap().to_string_lossy();
        for secret in ["tajne", "main", "rust", "ogólny", "wątku", "2026"] {
            assert!(!text.contains(secret) && !name.contains(secret));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode();
            assert_eq!(mode(file) & 0o777, 0o600);
            assert_eq!(mode(file.parent().unwrap()) & 0o777, 0o700);
        }
    }
    let kept = device
        .start()
        .begin(1, ORIGIN.into(), "ja".into(), true)
        .await;
    assert_eq!(kept.len(), 4);
    let back = kept.iter().find(|(p, _)| *p == channel("s", "ogólny"));
    assert_eq!(back.unwrap().1, timed);
    // Nor do the words show in a log.
    assert!(!format!("{kept:?}").contains("tajne"));
}

#[tokio::test]
async fn no_draft_reaches_another_account_or_instance() {
    let device = Device::new();
    let mut run = device.start();
    run.begin(1, ORIGIN.into(), "ja".into(), true).await;
    run.take(1, direct("dm"), Some(draft("moje")));
    write(&mut run).await;
    // The same ids on another instance find nothing and disturb nothing.
    assert!(device.kept(OTHER, "ja").await.is_empty());
    assert_eq!(device.kept(ORIGIN, "ja").await.len(), 1);
    // A record moved to another place's name opens nothing and goes.
    let mine = device.files(ORIGIN).remove(0);
    let moved = mine.with_file_name(file_name("ja", &direct("inny")));
    std::fs::rename(&mine, &moved).unwrap();
    assert!(device.kept(ORIGIN, "ja").await.is_empty());
    assert!(device.files(ORIGIN).is_empty());
    // Another account signing in on the instance ends the first one's.
    run.take(1, direct("dm"), Some(draft("moje")));
    write(&mut run).await;
    run.take(1, direct("dm"), Some(draft("nowsze")));
    assert!(
        run.begin(2, ORIGIN.into(), "ona".into(), true)
            .await
            .is_empty()
    );
    assert!(device.files(ORIGIN).is_empty());
    // What the first one's scene still sends is not kept for the second.
    run.take(1, direct("dm"), Some(draft("spóźnione")));
    write(&mut run).await;
    assert!(device.files(ORIGIN).is_empty());
    assert!(device.kept(ORIGIN, "ona").await.is_empty());
}

#[tokio::test]
async fn the_newest_words_win_and_a_delete_is_final() {
    let device = Device::new();
    let mut run = device.start();
    run.begin(1, ORIGIN.into(), "ja".into(), true).await;
    // Two saves in a row before the first is written, and one after.
    assert!(!run.take(1, direct("dm"), Some(draft("raz"))));
    assert!(!run.take(1, direct("dm"), Some(draft("raz dwa"))));
    write(&mut run).await;
    assert_eq!(
        device.kept(ORIGIN, "ja").await,
        [(direct("dm"), "raz dwa".into())]
    );
    run.take(1, direct("dm"), Some(draft("raz dwa trzy")));
    write(&mut run).await;
    assert_eq!(device.kept(ORIGIN, "ja").await[0].1, "raz dwa trzy");
    assert_eq!(device.files(ORIGIN).len(), 1);
    // Sent while an edit still waits: the edit does not land after it.
    run.take(1, direct("dm"), Some(draft("raz dwa trzy cztery")));
    assert!(run.take(1, direct("dm"), None), "a delete goes at once");
    write(&mut run).await;
    write(&mut run).await;
    assert!(device.files(ORIGIN).is_empty());
    assert!(device.kept(ORIGIN, "ja").await.is_empty());
}

#[tokio::test]
async fn damaged_and_half_written_files_go_and_the_rest_stays() {
    let device = Device::new();
    let mut run = device.start();
    run.begin(1, ORIGIN.into(), "ja".into(), true).await;
    for id in ["a", "b", "c", "d"] {
        run.take(1, direct(id), Some(draft(id)));
    }
    write(&mut run).await;
    let folder = device.files(ORIGIN)[0].parent().unwrap().to_owned();
    let file = |id: &str| folder.join(file_name("ja", &direct(id)));
    std::fs::write(file("a"), b"not json").unwrap();
    let whole = std::fs::read(file("b")).unwrap();
    std::fs::write(file("b"), &whole[..whole.len() / 2]).unwrap();
    std::fs::File::options()
        .write(true)
        .open(file("c"))
        .unwrap()
        .set_len(RECORD + 1)
        .unwrap();
    // A run stopped while saving "d" leaves the old record and a part of
    // the new one under another name.
    let part = file("d").with_extension(uuid::Uuid::new_v4().to_string());
    std::fs::write(&part, &whole[..9]).unwrap();
    assert_eq!(device.kept(ORIGIN, "ja").await, [(direct("d"), "d".into())]);
    assert_eq!(device.files(ORIGIN), [file("d")]);
    // Without its key a record is of no use.
    device.store.delete(&item(ORIGIN)).await.unwrap();
    assert!(device.kept(ORIGIN, "ja").await.is_empty());
    assert!(device.files(ORIGIN).is_empty());
}

#[tokio::test]
async fn a_disk_that_refuses_keeps_the_old_words_and_says_so() {
    let device = Device::new();
    let mut run = device.start();
    run.begin(1, ORIGIN.into(), "ja".into(), true).await;
    run.take(1, direct("a"), Some(draft("stare")));
    write(&mut run).await;
    // A folder stands where the second record would go, so writing it fails
    // on every system and for every user.
    let blocked = device.files(ORIGIN)[0].with_file_name(file_name("ja", &direct("b")));
    std::fs::create_dir_all(blocked.join("x")).unwrap();
    run.take(1, direct("b"), Some(draft("nowe")));
    run.take(1, direct("a"), Some(draft("nowsze")));
    assert_eq!(write(&mut run).await, [direct("b")]);
    // Nothing half-written stays, and the next save tries again.
    assert_eq!(device.files(ORIGIN).len(), 2);
    std::fs::remove_dir_all(&blocked).unwrap();
    run.take(1, direct("a"), Some(draft("najnowsze")));
    assert!(write(&mut run).await.is_empty());
    assert_eq!(
        device.kept(ORIGIN, "ja").await,
        [
            (direct("a"), "najnowsze".into()),
            (direct("b"), "nowe".into())
        ]
    );
    // A delete the disk refused is tried again too.
    let file = blocked;
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir_all(file.join("x")).unwrap();
    assert!(run.take(1, direct("b"), None));
    write(&mut run).await;
    std::fs::remove_dir_all(&file).unwrap();
    std::fs::write(&file, b"left").unwrap();
    write(&mut run).await;
    assert!(!file.exists());
}

#[tokio::test]
async fn signing_out_deletes_the_drafts_and_their_key() {
    let device = Device::new();
    let mut run = device.start();
    run.begin(1, OTHER.into(), "ja".into(), true).await;
    run.take(1, direct("dm"), Some(draft("tam")));
    write(&mut run).await;
    run.begin(2, ORIGIN.into(), "ja".into(), true).await;
    run.take(2, direct("dm"), Some(draft("tu")));
    write(&mut run).await;
    run.take(2, direct("dm"), Some(draft("tu i teraz")));
    run.forget(ORIGIN).await;
    assert!(device.files(ORIGIN).is_empty() && !device.store.holds(&item(ORIGIN)));
    // The scene's last save comes after the sign-out: it is not kept.
    run.take(2, direct("dm"), Some(draft("po wylogowaniu")));
    write(&mut run).await;
    assert!(device.files(ORIGIN).is_empty());
    assert!(
        run.begin(3, ORIGIN.into(), "ja".into(), true)
            .await
            .is_empty()
    );
    // Another instance's session goes on, with its drafts.
    assert_eq!(device.kept(OTHER, "ja").await.len(), 1);
}

#[tokio::test]
async fn a_lost_server_takes_its_own_drafts_only() {
    let device = Device::new();
    let mut run = device.start();
    run.begin(1, ORIGIN.into(), "ja".into(), true).await;
    run.take(1, channel("s", "a"), Some(draft("1")));
    run.take(1, thread("s", "a", "r"), Some(draft("2")));
    run.take(1, channel("t", "a"), Some(draft("3")));
    run.take(1, direct("dm"), Some(draft("4")));
    write(&mut run).await;
    run.take(1, channel("s", "b"), Some(draft("5")));
    run.lose_server(ORIGIN, "s");
    // The scene goes on for a moment; its words there are not kept.
    run.take(1, channel("s", "a"), Some(draft("6")));
    write(&mut run).await;
    let left = [(channel("t", "a"), "3".into()), (direct("dm"), "4".into())];
    assert_eq!(device.kept(ORIGIN, "ja").await, left);
    // Back on the server, new words are.
    run.open.as_mut().unwrap().lost.remove("s");
    run.take(1, channel("s", "a"), Some(draft("7")));
    write(&mut run).await;
    assert_eq!(device.kept(ORIGIN, "ja").await.len(), 3);
}

#[tokio::test]
async fn a_sign_in_that_is_not_kept_leaves_nothing_on_the_device() {
    let device = Device::new();
    let mut run = device.start();
    run.begin(1, ORIGIN.into(), "ja".into(), true).await;
    run.take(1, direct("dm"), Some(draft("dawne")));
    write(&mut run).await;
    // The next sign-in is for this run only: the kept ones go too.
    let mut run = device.start();
    assert!(
        run.begin(1, ORIGIN.into(), "ja".into(), false)
            .await
            .is_empty()
    );
    assert!(device.files(ORIGIN).is_empty() && !device.store.holds(&item(ORIGIN)));
    run.take(1, direct("dm"), Some(draft("w pamięci")));
    assert!(
        write(&mut run).await.is_empty(),
        "nothing to complain about"
    );
    assert!(device.files(ORIGIN).is_empty());
    // The same account signing in again in this run still finds them.
    let back = run.begin(2, ORIGIN.into(), "ja".into(), false).await;
    assert_eq!(words(back), [(direct("dm"), "w pamięci".into())]);
    // Kept from now on, they go to the device.
    run.begin(3, ORIGIN.into(), "ja".into(), true).await;
    write(&mut run).await;
    assert_eq!(device.kept(ORIGIN, "ja").await.len(), 1);
    run.begin(4, ORIGIN.into(), "ona".into(), true).await;
    assert!(
        run.begin(5, ORIGIN.into(), "ja".into(), true)
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn without_a_keystore_drafts_stay_in_memory() {
    let device = Device::new();
    let mut none = Keeper::new(None, device.dir.clone());
    none.begin(1, ORIGIN.into(), "ja".into(), true).await;
    none.take(1, direct("dm"), Some(draft("słowa")));
    assert!(write(&mut none).await.is_empty());
    assert!(!device.dir.exists());
    let back = none.begin(2, ORIGIN.into(), "ja".into(), true).await;
    assert_eq!(words(back), [(direct("dm"), "słowa".into())]);

    // One that refuses the key is told of once.
    device.store.fail(Some(Fault::Missing));
    let mut run = device.start();
    run.begin(1, ORIGIN.into(), "ja".into(), true).await;
    run.take(1, direct("dm"), Some(draft("a")));
    assert_eq!(write(&mut run).await, [direct("dm")]);
    run.take(1, direct("dm"), Some(draft("ab")));
    assert!(write(&mut run).await.is_empty());
    assert!(!device.dir.exists());

    // One locked now leaves what lies there for the next run, and a message
    // sent meanwhile still takes its draft with it.
    device.store.fail(None);
    let mut run = device.start();
    run.begin(1, ORIGIN.into(), "ja".into(), true).await;
    run.take(1, direct("a"), Some(draft("zostaje")));
    run.take(1, direct("b"), Some(draft("wysłane")));
    write(&mut run).await;
    device.store.fail(Some(Fault::Locked));
    let mut run = device.start();
    assert!(
        run.begin(1, ORIGIN.into(), "ja".into(), true)
            .await
            .is_empty()
    );
    run.take(1, direct("b"), None);
    write(&mut run).await;
    device.store.fail(None);
    assert_eq!(
        device.kept(ORIGIN, "ja").await,
        [(direct("a"), "zostaje".into())]
    );
}

#[tokio::test]
async fn the_keeper_writes_after_a_pause_and_before_the_app_closes() {
    let device = Device::new();
    let (jobs, inbox) = mpsc::unbounded_channel();
    let (tx, news) = std_mpsc::channel();
    let run = device.start();
    let serving = tokio::spawn(run.serve(inbox, move |news| drop(tx.send(news))));
    let open = |ticket| Job::Open {
        ticket,
        origin: ORIGIN.into(),
        user: "ja".into(),
        keep: true,
    };
    let _ = jobs.send(open(1));
    let _ = jobs.send(Job::Save(1, direct("dm"), Some(draft("raz"))));
    tokio::time::timeout(Duration::from_secs(10), async {
        while device.files(ORIGIN).is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await
        }
    })
    .await
    .unwrap();
    assert!(matches!(
        news.try_recv(),
        Ok(News::Kept { ticket: 1, user, drafts }) if user == "ja" && drafts.is_empty()
    ));
    // Closing right after an edit writes it, and nothing is lost between.
    let _ = jobs.send(Job::Save(1, direct("dm"), Some(draft("raz dwa"))));
    let (done, wait) = std_mpsc::sync_channel(1);
    let _ = jobs.send(Job::Finish(done));
    tokio::time::timeout(Duration::from_secs(10), async {
        while wait.try_recv().is_err() {
            tokio::time::sleep(Duration::from_millis(5)).await
        }
    })
    .await
    .unwrap();
    assert_eq!(device.kept(ORIGIN, "ja").await[0].1, "raz dwa");
    drop(jobs);
    serving.await.unwrap();
}
