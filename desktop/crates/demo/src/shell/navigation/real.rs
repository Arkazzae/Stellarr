//! The rail as it is drawn while others change the server, against the real
//! API: a client that only watches, and the scene fed the way the app feeds
//! it. Needs `STELLARR_API_BIN`. Linux and macOS only, where the crate has
//! an HTTP client for its tests.
use super::tests::looks;
use super::*;
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader},
    net::SocketAddr,
    path::PathBuf,
    process::{Child, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};
use stellarr_client::{Client, Credentials, Event as Update, new_message_id};

include!("../../../../client/tests/support/server.rs");

/// How long a change may take to be on screen.
const SOON: Duration = Duration::from_secs(2);

/// A request as the desktop client makes it.
fn request(origin: &str, method: &str, path: &str) -> reqwest::RequestBuilder {
    reqwest::Client::new()
        .request(method.parse().unwrap(), format!("{origin}/api/{path}"))
        .header("origin", origin)
        .header("x-stellarr-client", "desktop-linux")
        .header("x-stellarr-client-version", env!("CARGO_PKG_VERSION"))
}
/// Signs somebody up and returns their session's cookie.
async fn register(origin: &str, name: &str, password: &str, key: (&str, &str)) -> String {
    let body = json!({"username":name,"displayName":name,"email":format!("{name}@example.test"),
        "password":password,key.0:key.1});
    let answer = request(origin, "POST", "auth/register")
        .json(&body)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let cookies = answer.headers().get_all("set-cookie").iter();
    cookies
        .filter_map(|line| line.to_str().ok()?.split(';').next())
        .find(|pair| pair.starts_with("stellarr-dev-session="))
        .unwrap()
        .into()
}

struct Host {
    origin: String,
    cookie: String,
}
impl Host {
    async fn ask(&self, method: &str, path: &str, body: Value) -> Value {
        let path = format!("admin/{path}");
        let mut request = request(&self.origin, method, &path).header("cookie", &self.cookie);
        if !body.is_null() {
            request = request.json(&body);
        }
        let answer = request.send().await.unwrap().error_for_status().unwrap();
        serde_json::from_str(&answer.text().await.unwrap()).unwrap_or_default()
    }
}

/// The scene and what the app keeps beside it to feed it.
struct Watched {
    client: Client,
    scene: Option<ChatScene>,
    ids: Vec<String>,
    live: bool,
}
impl Watched {
    fn take(&mut self) {
        while let Some(update) = self.client.try_recv() {
            match update {
                Update::Bootstrap {
                    layout,
                    voice,
                    server,
                    me,
                    channels,
                    details,
                    servers,
                    ..
                } => {
                    let (ids, names) = channels.into_iter().map(|c| (c.id, c.name)).unzip();
                    self.ids = ids;
                    let mut scene = ChatScene::connected(1280, 800, server.name, me, names);
                    scene.voice = Some(*voice);
                    scene.servers(servers.into_iter().map(|s| s.name).collect(), 0);
                    scene.channels(details);
                    scene.navigation(layout, &self.ids);
                    self.scene = Some(scene);
                }
                Update::ChannelLayout { layout, context } => {
                    let scene = self.scene.as_mut().unwrap();
                    if let (Some(context), Some(voice)) = (context, &mut scene.voice) {
                        voice.seat_lists(context.voice);
                    }
                    for room in layout.rooms.iter().filter(|r| r.kind == "text") {
                        if !self.ids.contains(&room.id) {
                            self.ids.push(room.id.clone());
                        }
                    }
                    scene.navigation(layout, &self.ids);
                }
                Update::Voice(update) => {
                    let voice = &mut self.scene.as_mut().unwrap().voice;
                    voice.as_mut().unwrap().update(update);
                }
                Update::Status("Live") => self.live = true,
                Update::Ended(why) => panic!("the client ended: {why}"),
                _ => {}
            }
        }
    }
    async fn until(&mut self, limit: Duration, what: &str, done: impl Fn(&Self) -> bool) {
        let end = Instant::now() + limit;
        loop {
            self.take();
            if done(self) {
                return;
            }
            assert!(Instant::now() < end, "{what}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    /// The picture of the rail changes, and a reader finds these names there
    /// and not those.
    async fn redrawn(&mut self, there: &[&str], gone: &[&str]) {
        let (before, _) = looks(self.scene.as_ref().unwrap());
        let what = format!("{there:?} without {gone:?}");
        self.until(SOON, &what, |w| {
            let (picture, names) = looks(w.scene.as_ref().unwrap());
            let named = |name: &&str| names.iter().any(|n| n == name);
            picture != before && there.iter().all(named) && !gone.iter().any(named)
        })
        .await;
    }
}

#[test]
#[ignore = "uses a disposable loopback API"]
fn the_rail_is_drawn_anew_as_others_change_it() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let (server, code) = server();
        let password = format!("Qa7!{}", new_message_id());
        let origin = server.origin.clone();
        let cookie = register(&origin, "host", &password, ("setupCode", &code)).await;
        let host = Host {
            origin: origin.clone(),
            cookie,
        };
        let invite = host.ask("POST", "invites", json!({})).await;
        let invite = invite["url"].as_str().unwrap();
        let key = ("inviteCode", invite.rsplit('/').next().unwrap());
        register(&origin, "watcher", &password, key).await;
        let credentials = Credentials {
            origin,
            username: "watcher".into(),
            password,
            server_id: None,
            cache_dir: None,
        };
        let mut watched = Watched {
            client: Client::start(credentials, || {}).unwrap(),
            scene: None,
            ids: vec![],
            live: false,
        };
        let limit = Duration::from_secs(20);
        watched.until(limit, "connected", |w| w.live).await;

        let made = async |place: &str, body: Value| {
            let made = host.ask("POST", place, body).await;
            format!("{place}/{}", made["id"].as_str().unwrap())
        };
        let tea = made("channels", json!({"name":"herbata","kind":"text"})).await;
        watched.redrawn(&["herbata"], &[]).await;
        let porch = made("channels", json!({"name":"ganek","kind":"voice"})).await;
        watched.redrawn(&["ganek"], &[]).await;
        let club = made("sections", json!({"name":"Szachy"})).await;
        watched.redrawn(&["Szachy"], &[]).await;
        for (place, before, name) in [
            (&tea, "herbata", "kawa"),
            (&porch, "ganek", "taras"),
            (&club, "Szachy", "Planszówki"),
        ] {
            host.ask("PATCH", place, json!({ "name": name })).await;
            watched.redrawn(&[name], &[before]).await;
        }
        for (place, name) in [(&tea, "kawa"), (&porch, "taras"), (&club, "Planszówki")] {
            host.ask("DELETE", place, json!(null)).await;
            watched.redrawn(&[], &[name]).await;
        }
    });
}
