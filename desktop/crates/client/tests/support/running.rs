//! What runs on a voice channel is marked in everyone's rail: whoever starts
//! it, who else is in the call, who is outside of it, and who signs in, comes
//! back or returns to the server meanwhile. Every person here is a client of
//! their own, whose events are kept as the app's scene keeps them.
use super::{
    calls::{made, media_server, registered},
    front::Front,
    *,
};
use std::{collections::HashSet, path::Path};
use stellarr_client::{
    chat_ops::{
        Op, ResultView,
        activities::{Handle, Input, Request, Running, View},
    },
    voice::Controller,
};

const LIMIT: Duration = Duration::from_secs(20);

struct Person {
    client: Client,
    voice: Controller,
    me: String,
    /// The open text channel, or none where a server has none.
    room: String,
    running: Running,
    pictures: HashSet<String>,
    view: Option<View>,
}
impl Person {
    async fn start(origin: &str, username: &str, password: &str, server: &str) -> Self {
        let credentials = Credentials {
            origin: origin.into(),
            username: username.into(),
            password: password.into(),
            server_id: Some(server.into()),
            cache_dir: None,
        };
        let client = Client::start(credentials, || {}).unwrap();
        let end = Instant::now() + LIMIT;
        loop {
            if let Some(Event::Bootstrap {
                voice,
                me_id,
                channels,
                ..
            }) = client.try_recv()
            {
                return Self {
                    client,
                    voice: *voice,
                    me: me_id,
                    room: channels.first().map(|c| c.id.clone()).unwrap_or_default(),
                    running: Running::new(),
                    pictures: HashSet::new(),
                    view: None,
                };
            }
            assert!(Instant::now() < end, "{username} could not sign in");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
    fn listen(&mut self) {
        while let Some(event) = self.client.try_recv() {
            match event {
                // Another server is open, and the scene is a new one.
                Event::Bootstrap {
                    voice, channels, ..
                } => {
                    self.voice = *voice;
                    self.room = channels.first().map(|c| c.id.clone()).unwrap_or_default();
                    self.running.clear();
                }
                Event::Running(all) => self.running = all,
                Event::RunningChanged(channel, Some(live)) => {
                    self.running.insert(channel, live);
                }
                Event::RunningChanged(channel, None) => {
                    self.running.remove(&channel);
                }
                Event::Image(url, ..) => {
                    self.pictures.insert(url);
                }
                Event::Chat(_, ResultView::Activity(view)) => match *view {
                    View::Update(..) | View::Closed(..) => {}
                    view => self.view = Some(view),
                },
                Event::Voice(update) => {
                    if let Some(why) = self.voice.update(update) {
                        panic!("the call failed: {why}")
                    }
                }
                Event::ChannelLayout {
                    context: Some(context),
                    ..
                } => self.voice.seat_lists(context.voice),
                Event::Ended(why) => panic!("the session ended: {why}"),
                _ => {}
            }
        }
    }
    async fn ask(&mut self, request: Request) -> View {
        self.view = None;
        let command = Command::Chat(self.room.clone(), Op::Activity(request));
        assert!(self.client.command(command));
        let end = Instant::now() + LIMIT;
        loop {
            self.listen();
            if let Some(view) = self.view.take() {
                return view;
            }
            assert!(Instant::now() < end, "no answer about the activity");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    /// Starts this install on the channel, or joins it where it runs.
    async fn launch(&mut self, channel: &str, install: &str) -> Handle {
        let listed = self.ask(Request::List(channel.into())).await;
        let View::Catalogue(_, library) = listed else {
            panic!("{listed:?}")
        };
        let mut all = library.activities.into_iter();
        let entry = all.find(|e| e.install.eq_ignore_ascii_case(install));
        let launch = Request::Launch(channel.into(), Box::new(entry.unwrap()));
        match self.ask(launch).await {
            View::Playing(place, handle, _) => {
                assert_eq!(place, channel);
                handle
            }
            other => panic!("{other:?}"),
        }
    }
}

/// Lets everyone run until `done`, for `most` at the longest; whether it came
/// to that.
async fn until(people: &mut [Person], most: Duration, done: impl Fn(&[Person]) -> bool) -> bool {
    let end = Instant::now() + most;
    loop {
        people.iter_mut().for_each(Person::listen);
        if done(people) {
            return true;
        }
        if Instant::now() > end {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Which marks were not as they should be, for all the states of one run.
struct Marks {
    channel: String,
    install: String,
    wrong: Vec<String>,
}
impl Marks {
    /// Every one of `people` sees `inside` in the activity, in that order,
    /// and nothing on any other channel. With nobody inside nothing runs.
    async fn see(&mut self, state: &str, people: &mut [Person], inside: &[&str]) {
        let (channel, install) = (&self.channel, &self.install);
        let right = |p: &Person| match p.running.get(channel) {
            None => inside.is_empty() && p.running.is_empty(),
            Some(live) => {
                p.running.len() == 1
                    && live.install.eq_ignore_ascii_case(install)
                    && live.host == inside.first().copied().unwrap_or_default()
                    && live.participants == inside
                    && live.icon.as_ref().is_some_and(|i| p.pictures.contains(i))
            }
        };
        if until(people, Duration::from_secs(6), |all| all.iter().all(right)).await {
            return;
        }
        for (n, person) in people.iter().enumerate().filter(|(_, p)| !right(p)) {
            let live = person.running.get(channel);
            let seen = live.map(|l| (l.participants.len(), l.icon.is_some()));
            let picture = person.pictures.len();
            let said = format!("{state}: person {n} sees {seen:?}, {picture} pictures");
            self.wrong.push(said);
        }
    }
}

/// Installs the example quiz, as the native kind it declares or as the page
/// its package has too, and gives back the install.
fn install(db: &Path, activity: &str, native: bool) -> String {
    let id = new_message_id().to_uppercase();
    let digest = "b".repeat(64);
    let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/activities/orbita");
    let mut manifest = fs::read_to_string(package.join("stellarr.json"))
        .unwrap()
        .replace("\"orbita\"", &format!("\"{activity}\""));
    if !native {
        manifest = manifest.replace("[native:quiz-v1] ", "");
    }
    let mut query = format!(
        "INSERT INTO ActivityInstalls(Id,Source,Activity,Digest,Enabled) VALUES('{id}','https://github.com/test/{activity}','{activity}','{digest}',1);
 INSERT INTO ActivityVersions(Install,Digest,Revision,Release,Manifest,Bytes) VALUES('{id}','{digest}','commit','release','{manifest}',200);"
    );
    for file in ["quiz.json", "index.html", "orbita.png"] {
        let from = package.join(file);
        query += &format!(
            "INSERT INTO ActivityFiles(Install,Digest,Path,Content) VALUES('{id}','{digest}','{file}',readfile('{}'));",
            from.display()
        );
    }
    let done = std::process::Command::new("sqlite3")
        .arg(db)
        .arg(query)
        .status();
    assert!(done.unwrap().success());
    id
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires a local STELLARR_API_BIN, sqlite3 and loopback sockets"]
async fn what_runs_on_a_voice_channel_is_marked_for_everyone() {
    let (media, settings) = media_server().await;
    let settings = settings.each_ref().map(|(k, v)| (*k, v.as_str()));
    let (mut server, code) = server_with(&settings);
    let api = server.origin.strip_prefix("http://").unwrap().to_owned();
    // An activity starts over HTTPS only. The one outside has a connection
    // that is cut without the others.
    let (front, outside) = (Front::secure(&api), Front::secure(&api));
    server.origin.clone_from(&front.origin);
    let origin = front.origin.clone();
    let password = format!("Qa7!{}", new_message_id());
    let account = |name: &str| {
        json!({"username":name,"displayName":name,"password":password,
            "email":format!("{name}@example.test")})
    };
    let mut owner = account("owner");
    owner["setupCode"] = json!(code);
    let owner = registered(&server, owner).await;
    let voice = json!({"name":"rozmowa","kind":"voice"});
    let voice = made(&owner, format!("{origin}/api/admin/channels"), voice).await;
    let voice = voice["id"].as_str().unwrap().to_owned();
    let mut members = vec![];
    for name in ["guestuser", "outsider"] {
        let invite = made(&owner, format!("{origin}/api/admin/invites"), json!({})).await;
        let mut member = account(name);
        member["inviteCode"] = json!(invite["url"].as_str().unwrap().rsplit('/').next());
        members.push(registered(&server, member).await);
    }
    let boot = owner.get(format!("{origin}/api/bootstrap")).send().await;
    let boot: Value = boot.unwrap().json().await.unwrap();
    let home = boot["server"]["id"].as_str().unwrap();
    let other = json!({"name":"Druga","isPublic":false,"description":""});
    let other = made(&members[1], format!("{origin}/api/servers"), other).await;
    let other = other["id"].as_str().unwrap();
    let db = server.dir.join("db/stellarr.db");
    let installs = [("orbita", true), ("orbita-web", false)]
        .map(|(name, native)| (name, install(&db, name, native)));

    let mut people = [
        Person::start(&origin, "owner", &password, home).await,
        Person::start(&origin, "guestuser", &password, home).await,
        Person::start(&outside.origin, "outsider", &password, home).await,
    ];
    for person in &mut people[..2] {
        // A server has a voice channel of its own from the start.
        let mut rooms = person.voice.rooms.iter();
        let room = rooms.position(|r| r.id.eq_ignore_ascii_case(&voice));
        person.voice.select(Some(room.unwrap()));
        person.voice.mute();
    }
    let together = |all: &[Person]| {
        let mut calls = all[..2].iter().map(|p| &p.voice);
        calls.all(|v| v.connected && v.participants().len() == 2)
    };
    assert!(until(&mut people, LIMIT, together).await, "no call of two");
    let ids = [people[0].me.clone(), people[1].me.clone()];
    let [host, guest] = ids.each_ref().map(String::as_str);
    let mut wrong = vec![];
    for (name, install) in installs {
        let mut marks = Marks {
            channel: voice.clone(),
            install: install.clone(),
            wrong: vec![],
        };
        marks.see("before", &mut people, &[]).await;
        let hosted = people[0].launch(&voice, &install).await;
        marks.see("started", &mut people, &[host]).await;
        let mut fresh = [Person::start(&outside.origin, "outsider", &password, home).await];
        marks.see("signed in later", &mut fresh, &[host]).await;
        drop(fresh);
        let joined = people[1].launch(&voice, &install).await;
        marks.see("joined", &mut people, &[host, guest]).await;

        // The one outside loses the connection while somebody leaves.
        outside.cut();
        assert!(joined.submit(Input::Leave));
        marks.see("left", &mut people[..2], &[host]).await;
        outside.open();
        marks.see("connected again", &mut people, &[host]).await;

        // Another server, where nothing runs, and back.
        for (state, id, inside) in [("elsewhere", other, &[][..]), ("back", home, &[host][..])] {
            assert!(people[2].client.command(Command::Server(id.into())));
            marks.see(state, &mut people[2..], inside).await;
        }
        assert!(hosted.submit(Input::End));
        marks.see("ended", &mut people, &[]).await;
        wrong.extend(marks.wrong.into_iter().map(|w| format!("{name}, {w}")));
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    drop(people);
    media.shutdown().await.unwrap();
}
