//! The real SDK worker against the real instance (`sdk/BOT-CONTRACT.md`,
//! section 7, first row: admit Dice, install it on a server in `#games`, invoke
//! `/rzut 2d6`; the first of its conversations: mention a bot, which reads the
//! channel and answers; and of playing: call a bot from a voice channel).
//!
//! Every other bot test has a test client on one side. Here the worker is
//! `node` running a worker of `docs/sdk/bots.md`, Dice, Recap or Jukebox (the
//! page is the source: the manifest and the worker are cut out of it, so a page that no
//! longer works fails here), importing the repository's own `sdk/bots/index.js`
//! and connecting with `allowPlaintext` to the instance on loopback. The
//! instance is the real binary, for Dice stopped and started again on the same
//! data and port.
//!
//! The tests need `node` 22 or newer on the PATH (or in `STELLARR_NODE`). When
//! there is none they say so and pass without running, so a machine that has
//! only the Rust toolchain is not failed by them. CI that has both runs them.

use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use http::Method;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};

use crate::support::{Client, Fed, HubClient, Person, Request, Response, Server, TempDir, until};
use crate::voice::Rig;

const COOKIE: &str = "stellarr-dev-session";
const SERVER_HEADER: &str = "X-Stellarr-Server";
const DOCS: &str = include_str!("../../../../../docs/sdk/bots.md");
const DECLINE_REASON: &str = "Use a form like 2d6: up to 99 dice with 2 to 999 sides.";

/// The first fenced block of `language` after the line that contains `anchor`.
fn block_after(anchor: &str, language: &str) -> String {
    let text = DOCS.replace("\r\n", "\n");
    let from = text.find(anchor).unwrap_or_else(|| panic!("docs/sdk/bots.md has no {anchor:?}"));
    let fence = format!("```{language}\n");
    let start = text[from..].find(&fence).unwrap_or_else(|| panic!("no {language} block after {anchor:?}")) + from + fence.len();
    let end = text[start..].find("\n```").expect("the block ends") + start;
    text[start..end].to_string()
}

/// The `node` that would run, or nothing, said aloud, when there is none.
fn node_or_skip() -> Option<String> {
    node()
        .inspect_err(|why| {
            eprintln!("SKIPPED the real-SDK end-to-end test: {why}. Put node 22 or newer on the PATH, or name it in STELLARR_NODE.");
        })
        .ok()
}

/// The `node` that would run, or why there is none.
fn node() -> Result<String, String> {
    let program = std::env::var("STELLARR_NODE").unwrap_or_else(|_| "node".to_string());
    let asked = std::process::Command::new(&program)
        .args(["-p", "process.versions.node"])
        .output()
        .map_err(|error| format!("`{program}` does not run: {error}"))?;
    let version = String::from_utf8_lossy(&asked.stdout).trim().to_string();
    let major: u32 = version.split('.').next().and_then(|major| major.parse().ok()).ok_or(format!("`{program}` said {version:?}"))?;
    if major < 22 {
        return Err(format!("`{program}` is {version}, and the SDK needs 22 or newer"));
    }
    Ok(program)
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

/// A bot of the page: the words before its manifest and before its worker.
struct Example {
    manifest: &'static str,
    worker: &'static str,
}

const DICE: Example = Example { manifest: "## The manifest", worker: "`worker.mjs`:" };
const RECAP: Example = Example { manifest: "### A complete bot: Recap", worker: "`recap.mjs`:" };
const JUKEBOX: Example = Example { manifest: "### A complete bot: Jukebox", worker: "`jukebox.mjs`:" };
/// One second of sound in 51 packets, as FFmpeg writes it.
const TONE: &[u8] = include_bytes!("../../../../../sdk/test/fixtures/tone.ogg");

impl Example {
    fn manifest(&self) -> String {
        block_after(self.manifest, "json")
    }
}

/// A `node` process running the worker of an example, with what it wrote.
struct Worker {
    child: Child,
    lines: Arc<Mutex<Vec<String>>>,
}

impl Worker {
    async fn start(program: &str, example: &Example, folder: &Path, address: SocketAddr, token: &str) -> Worker {
        let sdk = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../sdk/bots/index.js");
        let sdk = sdk.canonicalize().expect("sdk/bots/index.js is in the checkout");
        let source = block_after(example.worker, "js").replace("\"@stellarr/sdk/bots\"", &format!("\"file://{}\"", sdk.display()));
        assert!(source.contains("file://"), "the worker of the page imports @stellarr/sdk/bots");
        std::fs::write(folder.join("worker.mjs"), source).unwrap();
        std::fs::write(folder.join("stellarr.bot.json"), example.manifest()).unwrap();
        let mut child = Command::new(program)
            .arg("worker.mjs")
            .current_dir(folder)
            .env("STELLARR_URL", format!("http://{address}"))
            .env("STELLARR_BOT_TOKEN", token)
            .env("ALLOW_PLAINTEXT", "true")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .expect("node starts");
        let lines = Arc::new(Mutex::new(Vec::new()));
        let out = child.stdout.take().unwrap();
        let err = child.stderr.take().unwrap();
        for stream in [Box::new(out) as Box<dyn tokio::io::AsyncRead + Unpin + Send>, Box::new(err)] {
            let sink = Arc::clone(&lines);
            tokio::spawn(async move {
                let mut reading = BufReader::new(stream).lines();
                while let Ok(Some(line)) = reading.next_line().await {
                    sink.lock().unwrap().push(line);
                }
            });
        }
        Worker { child, lines }
    }

    fn said(&self) -> Vec<String> {
        self.lines.lock().unwrap().clone()
    }

    fn said_containing(&self, text: &str) -> bool {
        self.said().iter().any(|line| line.contains(text))
    }

    async fn exit(&mut self, within: Duration) -> i32 {
        match tokio::time::timeout(within, self.child.wait()).await {
            Ok(Ok(status)) => status.code().unwrap_or(-1),
            other => panic!("the worker did not exit within {within:?} ({other:?}); it said {:?}", self.said()),
        }
    }

    /// SIGTERM, as a container's manager sends it.
    fn terminate(&self) {
        let pid = self.child.id().expect("a running worker");
        let sent = std::process::Command::new("kill").arg("-TERM").arg(pid.to_string()).status();
        assert!(sent.is_ok_and(|status| status.success()), "the worker was signalled");
    }
}

fn cookie(person: &Person) -> String {
    format!("{COOKIE}={}", person.client.cookie(COOKIE).expect("signed in"))
}

async fn call(client: &Client, method: Method, path: &str, server: &str, body: Option<Value>) -> Response {
    let mut request = Request::new(method, path).header(SERVER_HEADER, server);
    if let Some(body) = body {
        request = request.json(&body);
    }
    client.send(request).await
}

/// Calls `ask` until it answers `Some`, for at most `seconds`.
async fn eventually<T, F, Fut>(what: &str, seconds: u64, mut ask: F) -> T
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Option<T>>,
{
    let until = Instant::now() + Duration::from_secs(seconds);
    loop {
        if let Some(found) = ask().await {
            return found;
        }
        assert!(Instant::now() < until, "{what}: did not happen within {seconds} s");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

struct Stage {
    folder: TempDir,
    address: SocketAddr,
    server: Option<Server>,
    owner: Person,
    maya: Person,
    ada: Person,
    ben: Person,
    orbit: String,
    games: String,
}

impl Stage {
    fn extra(address: SocketAddr) -> Vec<(&'static str, String)> {
        vec![("STELLARR_API_LISTEN", address.to_string())]
    }

    async fn start(folder: &Path, address: SocketAddr) -> Server {
        let extra = Stage::extra(address);
        let extra: Vec<(&str, &str)> = extra.iter().map(|(name, value)| (*name, value.as_str())).collect();
        Server::start_in(folder, &extra).await
    }

    async fn new() -> Stage {
        let folder = TempDir::new();
        std::fs::create_dir_all(folder.path().join("db")).unwrap();
        let address: SocketAddr = format!("127.0.0.1:{}", free_port()).parse().unwrap();
        let server = Stage::start(folder.path(), address).await;
        let owner = server.found("owner").await;
        let maya = server.register("maya").await;
        let ada = server.register("ada").await;
        let ben = server.register("ben").await;
        let made = maya.client.post_json("/api/servers", &json!({ "name": "Orbit" })).await;
        assert_eq!(made.status, 201, "{}", made.text());
        let orbit = made.json::<Value>()["id"].as_str().unwrap().to_string();
        let invite = call(&maya.client, Method::POST, "/api/admin/invites", &orbit, Some(json!({}))).await;
        assert_eq!(invite.status, 201, "{}", invite.text());
        let code = invite.json::<Value>()["url"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
        for member in [&ada, &ben] {
            let joined = member.client.post_json(&format!("/api/invites/{code}/join"), &json!({})).await;
            assert_eq!(joined.status, 200, "{}", joined.text());
        }
        let channel = call(&maya.client, Method::POST, "/api/admin/channels", &orbit, Some(json!({ "name": "games", "kind": "text" }))).await;
        assert_eq!(channel.status, 201, "{}", channel.text());
        let games = channel.json::<Value>()["id"].as_str().unwrap().to_string();
        Stage { folder, address, server: Some(server), owner, maya, ada, ben, orbit, games }
    }

    /// Admits the bot of an example in Cockpit: its id and its credential.
    async fn admit(&self, example: &Example) -> (String, String) {
        let admitted = self
            .owner
            .client
            .send(Request::new(Method::POST, "/api/cockpit/bots").json(&json!({
                "manifest": example.manifest(),
                "operator": { "name": "Dice Club", "url": "https://dice.example" }
            })))
            .await;
        assert_eq!(admitted.status, 201, "{}", admitted.text());
        let admitted = admitted.json::<Value>();
        (admitted["bot"]["id"].as_str().unwrap().to_string(), admitted["token"].as_str().unwrap().to_string())
    }

    /// The owner of the server installs it in #games: the installation's id.
    async fn install(&self, app: &str) -> String {
        let installed =
            call(&self.maya.client, Method::POST, &format!("/api/admin/bots/{app}/install"), &self.orbit, Some(json!({ "channelIds": [self.games] })))
                .await;
        assert_eq!(installed.status, 200, "{}", installed.text());
        installed.json::<Value>()["installation"]["id"].as_str().unwrap().to_string()
    }

    /// The Cockpit's entry for a bot.
    async fn bot(&self, app: &str) -> Value {
        let listing = self.owner.client.get("/api/cockpit/bots").await;
        assert_eq!(listing.status, 200, "{}", listing.text());
        listing.json::<Value>()["bots"].as_array().unwrap().iter().find(|bot| bot["id"] == app).expect("the bot is listed").clone()
    }

    async fn online(&self, app: &str, online: bool, what: &str) {
        eventually(what, 20, || async { (self.bot(app).await["online"] == online).then_some(()) }).await;
    }

    async fn invoke(&self, installation: &str, who: &Person, args: Value, request: &str) -> String {
        let response = call(
            &who.client,
            Method::POST,
            &format!("/api/channels/{}/commands", self.games),
            &self.orbit,
            Some(json!({ "installationId": installation, "name": "rzut", "args": args, "requestId": request })),
        )
        .await;
        assert_eq!(response.status, 202, "{}", response.text());
        response.json::<Value>()["interactionId"].as_str().unwrap().to_string()
    }

    async fn history(&self) -> Vec<Value> {
        let response = call(&self.ada.client, Method::GET, &format!("/api/channels/{}/messages", self.games), &self.orbit, None).await;
        assert_eq!(response.status, 200, "{}", response.text());
        response.json::<Value>()["messages"].as_array().unwrap().clone()
    }

    async fn replies(&self) -> Vec<Value> {
        self.history().await.into_iter().filter(|message| message["integration"]["kind"] == "bot").collect()
    }

    async fn interaction(&self, id: &str, who: &Person) -> Value {
        let response = call(&who.client, Method::GET, &format!("/api/interactions/{id}"), &self.orbit, None).await;
        assert_eq!(response.status, 200, "{}", response.text());
        response.json()
    }

    /// Waits until the interaction has ended and says how.
    async fn ended(&self, id: &str, who: &Person) -> Value {
        eventually(&format!("interaction {id} to end"), 15, || async {
            let state = self.interaction(id, who).await;
            (state["outcome"] != "pending").then_some(state)
        })
        .await
    }

    async fn hub(&self, who: &Person) -> HubClient {
        let mut hub = HubClient::connect_to(self.address, &format!("?serverId={}", self.orbit), &cookie(who)).await;
        hub.quiet_for(Duration::from_millis(400)).await;
        hub
    }
}

/// The text of a reply to `2d6`: the total and the two dice that make it.
fn assert_a_roll(text: &str) {
    let rest = text.strip_prefix("2d6 → ").unwrap_or_else(|| panic!("not a roll of 2d6: {text:?}"));
    let (total, dice) = rest.split_once(" (").unwrap_or_else(|| panic!("no dice in {text:?}"));
    let dice = dice.strip_suffix(')').expect("a closing bracket");
    let thrown: Vec<u32> = dice.split(" + ").map(|die| die.parse().expect("a die")).collect();
    assert_eq!(thrown.len(), 2, "{text:?}");
    assert!(thrown.iter().all(|die| (1..=6).contains(die)), "{text:?}");
    assert_eq!(total.parse::<u32>().unwrap(), thrown.iter().sum::<u32>(), "{text:?}");
}

#[tokio::test]
async fn the_dice_worker_of_the_docs_on_the_real_sdk_answers_and_declines_commands_survives_a_restart_and_stops_for_good_when_its_token_is_rotated() {
    let Some(program) = node_or_skip() else { return };
    let mut stage = Stage::new().await;
    let workers = TempDir::new();

    // Admit Dice in Cockpit, from the manifest of the docs.
    let (app, token) = stage.admit(&DICE).await;
    let before = stage.bot(&app).await;
    assert_eq!((&before["paired"], &before["online"]), (&json!(false), &json!(false)));

    // The worker connects: `ready`, paired, online.
    let mut worker = Worker::start(&program, &DICE, workers.path(), stage.address, &token).await;
    stage.online(&app, true, "the bot shown online").await;
    let shown = stage.bot(&app).await;
    assert_eq!(shown["paired"], true, "{shown}");
    assert!(worker.said().is_empty(), "a healthy worker is silent: {:?}", worker.said());

    // The server's owner installs it in #games.
    let installation = stage.install(&app).await;

    // Ada is told what happens to her command; Ben, who sees the channel, is not.
    let mut ada_hub = stage.hub(&stage.ada).await;
    let mut ben_hub = stage.hub(&stage.ben).await;

    // One invocation, one stored and attributed reply.
    let first = stage.invoke(&installation, &stage.ada, json!({ "dice": "2d6" }), "r1").await;
    let outcome = stage.ended(&first, &stage.ada).await;
    assert_eq!(outcome["outcome"], "answered", "{outcome}");
    let replies = stage.replies().await;
    assert_eq!(replies.len(), 1, "{replies:?}");
    let reply = &replies[0];
    assert_eq!(reply["id"], outcome["messageId"]);
    assert_a_roll(reply["content"].as_str().unwrap());
    assert_eq!(reply["author"]["displayName"], "Dice");
    assert_eq!(reply["integration"]["command"], "rzut");
    assert_eq!(reply["integration"]["invoker"]["id"], stage.ada.id);
    assert_eq!(reply["channelId"], stage.games.as_str(), "{reply}");
    let finished: Vec<Value> = ada_hub.quiet_for(Duration::from_millis(500)).await.into_iter().filter(|record| record["name"] == "CommandFinished").collect();
    assert_eq!(finished.len(), 1, "{finished:?}");
    assert_eq!(finished[0]["data"]["outcome"], "answered");

    // One decline: the caller is told why, privately, and the channel gets nothing.
    let second = stage.invoke(&installation, &stage.ada, json!({ "dice": "banana" }), "r2").await;
    let outcome = stage.ended(&second, &stage.ada).await;
    assert_eq!((&outcome["outcome"], &outcome["reason"]), (&json!("declined"), &json!(DECLINE_REASON)), "{outcome}");
    assert_eq!(stage.replies().await.len(), 1, "a decline stores no message");
    let told: Vec<Value> = ada_hub.quiet_for(Duration::from_millis(500)).await.into_iter().filter(|record| record["name"] == "CommandFinished").collect();
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!((&told[0]["data"]["outcome"], &told[0]["data"]["reason"]), (&json!("declined"), &json!(DECLINE_REASON)));
    let heard: Vec<Value> = ben_hub.quiet_for(Duration::from_millis(300)).await.into_iter().filter(|record| record["name"] == "CommandFinished").collect();
    assert!(heard.is_empty(), "nobody else is told of either outcome: {heard:?}");
    assert_eq!(call(&stage.ben.client, Method::GET, &format!("/api/interactions/{second}"), &stage.orbit, None).await.status, 404);

    // The instance restarts: the worker's socket closes with 1012 and the SDK reconnects.
    let address = stage.address;
    let server = stage.server.take().unwrap();
    assert!(server.stop().await, "the instance left cleanly");
    eventually("the worker to see the close", 10, || async { worker.said_containing("closed with 1012").then_some(()) }).await;
    stage.server = Some(Stage::start(stage.folder.path(), address).await);
    stage.online(&app, true, "the bot back online after the restart").await;
    let third = stage.invoke(&installation, &stage.ada, json!({ "dice": "3d4" }), "r3").await;
    let outcome = stage.ended(&third, &stage.ada).await;
    assert_eq!(outcome["outcome"], "answered", "{outcome} {:?}", worker.said());
    assert_eq!(stage.replies().await.len(), 2);
    assert!(stage.replies().await[1]["content"].as_str().unwrap().starts_with("3d4 → "));

    // The token is rotated in Cockpit: the worker stops for good, with 4401, and exits 0.
    let rotated = stage.owner.client.send(Request::new(Method::POST, &format!("/api/cockpit/bots/{app}/credential"))).await;
    assert_eq!(rotated.status, 200, "{}", rotated.text());
    let fresh = rotated.json::<Value>()["token"].as_str().unwrap().to_string();
    assert_ne!(fresh, token);
    assert_eq!(worker.exit(Duration::from_secs(15)).await, 0, "{:?}", worker.said());
    assert!(worker.said_containing("Stopped (close code 4401)."), "{:?}", worker.said());
    stage.online(&app, false, "the bot shown offline").await;

    // A worker with the new token connects, answers, and stops cleanly on SIGTERM.
    let mut next = Worker::start(&program, &DICE, workers.path(), stage.address, &fresh).await;
    stage.online(&app, true, "the bot online with the new token").await;
    let fourth = stage.invoke(&installation, &stage.ada, json!({ "dice": "1d20" }), "r4").await;
    assert_eq!(stage.ended(&fourth, &stage.ada).await["outcome"], "answered");
    next.terminate();
    assert_eq!(next.exit(Duration::from_secs(10)).await, 0, "{:?}", next.said());
    assert!(next.said_containing("Stopped (close code 1000)."), "{:?}", next.said());
    stage.online(&app, false, "the bot offline after a clean stop").await;

    // What the SDK told its operator, for whoever reads the run.
    eprintln!("first worker said: {:#?}", worker.said());
    eprintln!("second worker said: {:#?}", next.said());
    assert!(stage.server.take().unwrap().stop().await, "the instance left cleanly");
}

#[tokio::test]
async fn the_recap_worker_of_the_docs_on_the_real_sdk_reads_the_channel_it_is_called_in_and_answers_there() {
    let Some(program) = node_or_skip() else { return };
    let mut stage = Stage::new().await;
    let workers = TempDir::new();
    let (app, token) = stage.admit(&RECAP).await;
    let mut worker = Worker::start(&program, &RECAP, workers.path(), stage.address, &token).await;
    stage.online(&app, true, "the bot shown online").await;
    stage.install(&app).await;

    let say = async |who: &Person, text: &str| {
        let posted = call(&who.client, Method::POST, &format!("/api/channels/{}/messages", stage.games), &stage.orbit, Some(json!({ "content": text }))).await;
        assert_eq!(posted.status, 201, "{}", posted.text());
        posted.json::<Value>()["id"].clone()
    };
    say(&stage.ada, "The build is green.").await;
    say(&stage.ben, "Shall we play?").await;
    say(&stage.ada, "In ten minutes.").await;
    let asked = say(&stage.ben, "@recap what did I miss?").await;

    let answer = eventually("the bot to answer", 15, || async { stage.replies().await.pop() }).await;
    let text = answer["content"].as_str().unwrap();
    let (heading, people) = text.split_once('\n').unwrap_or_else(|| panic!("one line only: {text:?}"));
    assert!(heading.starts_with("#games since 20") && heading.ends_with(" UTC"), "{heading:?}");
    assert_eq!(people, "**Ada**: 2 messages, 0 files\n**Ben**: 1 messages, 0 files");
    assert_eq!((&answer["replyTo"]["id"], &answer["author"]["displayName"]), (&asked, &json!("Recap")), "{answer}");
    assert!(worker.said().is_empty(), "a healthy worker is silent: {:?}", worker.said());

    worker.terminate();
    assert_eq!(worker.exit(Duration::from_secs(10)).await, 0, "{:?}", worker.said());
    assert!(stage.server.take().unwrap().stop().await, "the instance left cleanly");
}

#[tokio::test]
async fn the_jukebox_worker_of_the_docs_on_the_real_sdk_plays_a_file_in_the_voice_channel_it_is_called_from() {
    let Some(program) = node_or_skip() else { return };
    let rig = Rig::start_with(&[]).await;
    let folder = TempDir::new();
    std::fs::create_dir(folder.path().join("music")).unwrap();
    std::fs::write(folder.path().join("music/Low Tide.ogg"), TONE).unwrap();

    let body = json!({ "manifest": JUKEBOX.manifest(), "operator": { "name": "Music Club", "url": "https://music.example" } });
    let admitted = rig.call(&rig.owner, Method::POST, "/api/cockpit/bots", Some(body)).await;
    assert_eq!(admitted.status, 201, "{}", admitted.text());
    let admitted = admitted.json::<Value>();
    let (app, token) = (admitted["bot"]["id"].as_str().unwrap(), admitted["token"].as_str().unwrap());
    let mut worker = Worker::start(&program, &JUKEBOX, folder.path(), rig.server.address(), token).await;
    // Its first connection is what lets it be installed.
    let installation = eventually("the bot to be paired and installed", 20, || async {
        let body = json!({ "channelIds": [rig.general] });
        let installed = rig.call(&rig.owner, Method::POST, &format!("/api/admin/bots/{app}/install"), Some(body)).await;
        (installed.status == 200).then(|| installed.json::<Value>()["installation"]["id"].as_str().unwrap().to_string())
    })
    .await;

    let maja = rig.person("maja").await;
    let mut peer = rig.connect(&maja).await;
    let run = async |name: &str, args: Value, request: &str| {
        let body = json!({ "installationId": installation, "name": name, "args": args, "requestId": request });
        let accepted = rig.call(&maja, Method::POST, &format!("/api/channels/{}/commands", rig.general), Some(body)).await;
        assert_eq!(accepted.status, 202, "{}", accepted.text());
        let id = accepted.json::<Value>()["interactionId"].as_str().unwrap().to_string();
        eventually("the command to end", 15, || async {
            let state = rig.call(&maja, Method::GET, &format!("/api/interactions/{id}"), None).await.json::<Value>();
            (state["outcome"] != "pending").then_some(state)
        })
        .await
    };
    let refused = run("play", json!({ "song": "low tide" }), "r1").await;
    assert_eq!((&refused["outcome"], &refused["reason"]), (&json!("declined"), &json!("Join a voice channel first.")), "{refused}");

    // The whole file arrives, in order, and its end after it.
    peer.join(rig.salon).await;
    let playing = run("play", json!({ "song": "low tide" }), "r2").await;
    assert_eq!(playing["outcome"], "answered", "{playing} {:?}", worker.said());
    let source = rig.media.source().await;
    let fed = rig.media.fed(&source, 52).await;
    assert_eq!(fed.len(), 52);
    assert_eq!(fed.last(), Some(&Fed::End));
    let of_the_file = |packet: &Fed| matches!(packet, Fed::Packet(bytes) if TONE.windows(bytes.len()).any(|part| part == bytes));
    assert!(fed[..51].iter().all(of_the_file), "{fed:?}");
    rig.media.plays(&source, 52, 1);

    let stopped = run("stop", json!({}), "r3").await;
    assert_eq!(stopped["outcome"], "answered", "{stopped} {:?}", worker.said());
    until(|| rig.media.sources().is_empty()).await;
    assert!(worker.said().is_empty(), "a healthy worker is silent: {:?}", worker.said());
    worker.terminate();
    assert_eq!(worker.exit(Duration::from_secs(10)).await, 0, "{:?}", worker.said());
}
