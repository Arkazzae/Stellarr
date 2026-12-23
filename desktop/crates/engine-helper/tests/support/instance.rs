//! A disposable instance for the real engine: the API binary from
//! `STELLARR_API_BIN` on loopback, behind a TLS front for `chat.test` that
//! adds the forwarding headers a reverse proxy adds and passes every
//! response through unchanged. Two accounts sit in one voice channel; the
//! owner's client performs the frame's calls, the guest reads the room.
#![allow(dead_code)]

use futures_util::{SinkExt, StreamExt};
use reqwest::header::{HeaderMap, HeaderValue};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Runtime;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

pub const HOST: &str = "chat.test";
pub const ORIGIN: &str = "https://chat.test";
/// Activity domains the front answers for besides: one that has nothing in
/// common with the instance's name, and one below it.
pub const GAMES: &str = "games.test";
pub const BELOW: &str = "act.chat.test";
/// Where the API has what is asked for at such a domain.
const FILES: &str = "/_activity-files/";
/// A path of every host that the front itself sends on to `other.test`.
pub const AWAY: &str = "/test-away";

pub fn random() -> String {
    use std::hash::{BuildHasher, RandomState};
    format!(
        "{:016x}{:016x}",
        RandomState::new().hash_one(1),
        RandomState::new().hash_one(2)
    )
}

/// A random id in the form the API takes for frames.
pub fn uuid() -> String {
    let r = random();
    format!(
        "{}-{}-4{}-a{}-{}",
        &r[0..8],
        &r[8..12],
        &r[13..16],
        &r[17..20],
        &r[20..32]
    )
}

struct Api {
    child: Child,
    dir: PathBuf,
}

impl Drop for Api {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn start_api(more: &[(&str, &str)]) -> (Api, String, String) {
    let dir = std::env::temp_dir().join(format!("stellarr-engine-api-{}", random()));
    std::fs::create_dir_all(&dir).unwrap();
    let bin = std::env::var_os("STELLARR_API_BIN").expect("set STELLARR_API_BIN to the API");
    let mut command = Command::new(bin);
    command.env_clear();
    // Windows opens no socket for a process that does not know its own folder.
    if let Some(root) = std::env::var_os("SystemRoot") {
        command.env("SystemRoot", root);
    }
    let mut child = command
        .env("STELLARR_ENVIRONMENT", "Testing")
        .env("STELLARR_API_LISTEN", "127.0.0.1:0")
        .env("STELLARR_DATA_ROOT", &dir)
        .envs(more.iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if line.contains("Setup code: ") || line.contains("Now listening on: http://") {
                let _ = tx.send(line);
            }
        }
    });
    let (mut origin, mut code) = (String::new(), String::new());
    while origin.is_empty() || code.is_empty() {
        let line = rx
            .recv_timeout(Duration::from_secs(30))
            .expect("the API did not start");
        if let Some((_, addr)) = line.split_once("Now listening on: http://") {
            origin = format!("http://{}", addr.trim());
        }
        if let Some((_, value)) = line.split_once("Setup code: ") {
            code = value.split('.').next().unwrap().into();
        }
    }
    (Api { child, dir }, origin, code)
}

/// The TLS front: its address, its self-signed certificate and the base64
/// SHA-256 of its key's SPKI, which the engine is told to accept
/// (`ignore-certificate-errors-spki-list`).
/// It listens on loopback, or on `STELLARR_ENGINE_FRONT_IP` to stand for an
/// instance at another address (a private network, say).
pub struct Front {
    pub ip: String,
    pub port: u16,
    /// DER.
    pub certificate: Vec<u8>,
    pub spki: String,
}

/// TLS for these hosts under a certificate of its own: the acceptor, the
/// certificate (DER) and the SPKI's digest, as `Front` has them.
pub fn tls(hosts: Vec<String>) -> (TlsAcceptor, Vec<u8>, String) {
    use rcgen::PublicKeyData;
    let key = rcgen::KeyPair::generate().unwrap();
    let cert = rcgen::CertificateParams::new(hosts)
        .unwrap()
        .self_signed(&key)
        .unwrap();
    let digest = ring::digest::digest(&ring::digest::SHA256, &key.subject_public_key_info());
    let spki = data_encoding::BASE64.encode(digest.as_ref());
    // A test certificate on loopback: ring's provider is enough, and is what
    // the workspace's rustls already builds.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let mut config = rustls::ServerConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![cert.der().clone()],
            rustls::pki_types::PrivateKeyDer::Pkcs8(key.serialize_der().into()),
        )
        .unwrap();
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    let certificate = cert.der().to_vec();
    (TlsAcceptor::from(Arc::new(config)), certificate, spki)
}

async fn front(backend: SocketAddr, hosts: Vec<String>) -> Front {
    let (acceptor, certificate, spki) = tls(hosts);
    let ip = std::env::var("STELLARR_ENGINE_FRONT_IP").unwrap_or_else(|_| "127.0.0.1".into());
    let listener = TcpListener::bind((ip.as_str(), 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                match acceptor.accept(tcp).await {
                    Ok(tls) => {
                        if let Err(e) = forward(tls, backend).await {
                            eprintln!("front: {e}");
                        }
                    }
                    Err(e) => eprintln!("front: handshake {e}"),
                }
            });
        }
    });
    Front {
        ip,
        port,
        certificate,
        spki,
    }
}

/// One request per connection: the head gains the forwarding headers and an
/// activity's own name the path of its files, as from the image's proxy; the
/// body and the whole response pass through as they are.
async fn forward(
    mut client: tokio_rustls::server::TlsStream<TcpStream>,
    backend: SocketAddr,
) -> std::io::Result<()> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 8192];
    let end = loop {
        let n = client.read(&mut chunk).await?;
        if n == 0 {
            return Ok(());
        }
        buffer.extend_from_slice(&chunk[..n]);
        if let Some(at) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
    };
    let head = String::from_utf8_lossy(&buffer[..end]).into_owned();
    let mut lines = head.split("\r\n").filter(|l| !l.is_empty());
    let request = lines.next().unwrap_or_default();
    if std::env::var_os("STELLARR_ENGINE_FRONT_LOG").is_some() {
        eprintln!("front: {request}");
    }
    if request.split(' ').nth(1) == Some(AWAY) {
        let answer = "HTTP/1.1 302 Found\r\nLocation: https://other.test/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        client.write_all(answer.as_bytes()).await?;
        return client.shutdown().await;
    }
    let mut out = String::new();
    let mut length = 0usize;
    let mut host = String::new();
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let lower = name.trim().to_ascii_lowercase();
        match lower.as_str() {
            "content-length" => length = value.trim().parse().unwrap_or(0),
            "host" => host = value.trim().to_owned(),
            "connection" | "keep-alive" | "x-forwarded-for" | "x-forwarded-host"
            | "x-forwarded-proto" => continue,
            _ => {}
        }
        out.push_str(line);
        out.push_str("\r\n");
    }
    let own = [GAMES, BELOW].iter().any(|domain| host.ends_with(domain));
    let request = match request.split_once(" /") {
        Some((method, path)) if own => format!("{method} {FILES}{path}"),
        _ => request.to_owned(),
    };
    out.insert_str(0, &format!("{request}\r\n"));
    out.push_str(&format!(
        "X-Forwarded-For: 127.0.0.1\r\nX-Forwarded-Host: {host}\r\nX-Forwarded-Proto: https\r\nConnection: close\r\n\r\n"
    ));
    let mut body = buffer[end..].to_vec();
    while body.len() < length {
        let n = client.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    let mut server = TcpStream::connect(backend).await?;
    server.write_all(out.as_bytes()).await?;
    server.write_all(&body).await?;
    tokio::io::copy(&mut server, &mut client).await?;
    client.shutdown().await
}

pub struct Account {
    pub cookie: HeaderValue,
    /// Calls as the browser's page would make them on `https://chat.test`.
    pub https: reqwest::Client,
    pub id: String,
}

pub struct Instance {
    _api: Api,
    pub rt: Runtime,
    pub direct: String,
    pub db: PathBuf,
    pub front: Front,
    pub owner: Account,
    pub guest: Account,
    pub channel: String,
}

#[derive(Clone, Debug)]
pub struct Launch {
    pub install: String,
    pub access: String,
    pub src: String,
    pub permissions: Vec<String>,
}

fn session(response: &reqwest::Response) -> HeaderValue {
    response
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|line| line.to_str().ok()?.split(';').next())
        .find(|pair| {
            pair.starts_with("stellarr-session=") || pair.starts_with("stellarr-dev-session=")
        })
        .expect("session cookie")
        .parse()
        .unwrap()
}

fn plain(origin: &str, cookie: Option<&HeaderValue>) -> reqwest::Client {
    let mut headers = HeaderMap::new();
    headers.insert("origin", origin.parse().unwrap());
    headers.insert("x-stellarr-client", "desktop-linux".parse().unwrap());
    headers.insert("x-stellarr-client-version", "0.3.0".parse().unwrap());
    if let Some(cookie) = cookie {
        headers.insert("cookie", cookie.clone());
    }
    reqwest::Client::builder()
        .no_proxy()
        .default_headers(headers)
        .timeout(Duration::from_secs(15))
        .build()
        .unwrap()
}

fn https(cookie: &HeaderValue) -> reqwest::Client {
    let mut headers = HeaderMap::new();
    for (key, value) in [
        ("x-stellarr-client", "desktop-linux"),
        ("x-stellarr-client-version", "0.3.0"),
        ("host", HOST),
        ("origin", ORIGIN),
        ("x-forwarded-host", HOST),
        ("x-forwarded-proto", "https"),
    ] {
        headers.insert(key, value.parse().unwrap());
    }
    headers.insert("cookie", cookie.clone());
    reqwest::Client::builder()
        .no_proxy()
        .default_headers(headers)
        .timeout(Duration::from_secs(15))
        .build()
        .unwrap()
}

async fn ok(request: reqwest::RequestBuilder) -> Value {
    let response = request.send().await.unwrap();
    let status = response.status();
    let body: Value = response.json().await.unwrap_or_default();
    assert!(status.is_success(), "{status}: {body}");
    body
}

/// Joins the voice channel through the hub and keeps the seat while the
/// runtime lives.
async fn join_voice(direct: &str, cookie: &HeaderValue, server: &str, channel: &str) {
    let url = format!(
        "{}/hubs/app?serverId={server}",
        direct.replace("http://", "ws://")
    );
    let mut request = url.into_client_request().unwrap();
    let headers = request.headers_mut();
    headers.insert("cookie", cookie.clone());
    headers.insert("origin", direct.parse().unwrap());
    headers.insert("sec-websocket-protocol", "stellarr.v1".parse().unwrap());
    headers.insert("x-stellarr-client", "desktop-linux".parse().unwrap());
    headers.insert("x-stellarr-client-version", "0.3.0".parse().unwrap());
    let (mut socket, _) = tokio_tungstenite::connect_async(request).await.unwrap();
    while let Some(Ok(message)) = socket.next().await {
        let Message::Text(data) = message else {
            continue;
        };
        let frame: Value = serde_json::from_str(&data).unwrap();
        match frame["type"].as_str() {
            Some("ready") => socket
                .send(Message::text(
                    json!({"type":"call","id":1,"method":"JoinVoice","args":[channel]}).to_string(),
                ))
                .await
                .unwrap(),
            Some("error") => panic!("could not join voice: {frame}"),
            Some("result") => break,
            _ => {}
        }
    }
    tokio::spawn(async move { while let Some(Ok(_)) = socket.next().await {} });
}

/// The SDK as a package bundles it, from this repository.
pub fn sdk() -> [PathBuf; 2] {
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../sdk");
    [sdk.join("client.js"), sdk.join("media.js")]
}

impl Instance {
    pub fn start() -> Instance {
        Instance::start_with(&[])
    }

    /// An instance that gives each release an origin of its own below
    /// `domain`, which is `GAMES` or `BELOW`.
    pub fn with_domain(domain: &str) -> Instance {
        Instance::start_with(&[
            ("STELLARR_ACTIVITY_DOMAIN", domain),
            ("STELLARR_ACTIVITY_ORIGIN", ORIGIN),
        ])
    }

    fn start_with(more: &[(&str, &str)]) -> Instance {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .unwrap();
        let (api, direct, code) = start_api(more);
        let db = api.dir.join("db/stellarr.db");
        let backend: SocketAddr = direct.trim_start_matches("http://").parse().unwrap();
        let hosts = [
            HOST,
            "other.test",
            &format!("*.{GAMES}"),
            &format!("*.{BELOW}"),
        ];
        let front = rt.block_on(front(backend, hosts.map(String::from).to_vec()));
        let (owner, guest, channel) = rt.block_on(async {
            let password = format!("Qa7!{}", random());
            let registered = plain(&direct, None)
                .post(format!("{direct}/api/auth/register"))
                .json(&json!({"username":"owner","displayName":"Owner","email":"owner@example.test","password":password,"setupCode":code}))
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
            let owner_cookie = session(&registered);
            let owner = plain(&direct, Some(&owner_cookie));
            let invite = ok(owner.post(format!("{direct}/api/admin/invites")).json(&json!({}))).await;
            let code = invite["url"].as_str().unwrap().rsplit('/').next().unwrap().to_owned();
            let registered = plain(&direct, None)
                .post(format!("{direct}/api/auth/register"))
                .json(&json!({"username":"guest","displayName":"Guest","email":"guest@example.test","password":password,"inviteCode":code}))
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
            let guest_cookie = session(&registered);
            let room = ok(owner
                .post(format!("{direct}/api/admin/channels"))
                .json(&json!({"name":"gra","kind":"voice"})))
            .await;
            let channel = room["id"].as_str().expect("channel id").to_owned();
            let boot = ok(owner.get(format!("{direct}/api/bootstrap"))).await;
            let server = boot["server"]["id"].as_str().unwrap().to_owned();
            let owner_id = boot["user"]["id"].as_str().unwrap().to_owned();
            let guest_boot = ok(plain(&direct, Some(&guest_cookie)).get(format!("{direct}/api/bootstrap"))).await;
            let guest_id = guest_boot["user"]["id"].as_str().unwrap().to_owned();
            join_voice(&direct, &owner_cookie, &server, &channel).await;
            join_voice(&direct, &guest_cookie, &server, &channel).await;
            (
                Account { https: https(&owner_cookie), cookie: owner_cookie, id: owner_id },
                Account { https: https(&guest_cookie), cookie: guest_cookie, id: guest_id },
                channel,
            )
        });
        Instance {
            _api: api,
            rt,
            direct,
            db,
            front,
            owner,
            guest,
            channel,
        }
    }

    /// Installs a package folder as the instance would, straight into the
    /// database. Returns the install id.
    pub fn install(&self, package: &Path, activity: &str) -> String {
        self.install_with(package, activity, &[])
    }

    /// The same with more files beside the package's own.
    pub fn install_with(&self, package: &Path, activity: &str, more: &[PathBuf]) -> String {
        let id = uuid().to_uppercase();
        let digest = random() + &random();
        let manifest = std::fs::read_to_string(package.join("stellarr.json")).unwrap();
        let files: Vec<(String, Vec<u8>)> = std::fs::read_dir(package)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .chain(more.iter().cloned())
            .map(|path| {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                (name, std::fs::read(&path).unwrap())
            })
            .collect();
        let bytes: usize = files.iter().map(|(_, content)| content.len()).sum();
        let mut db = rusqlite::Connection::open(&self.db).unwrap();
        db.busy_timeout(Duration::from_secs(10)).unwrap();
        let tx = db.transaction().unwrap();
        tx.execute(
            "INSERT INTO ActivityInstalls(Id,Source,Activity,Digest,Enabled) VALUES(?1,?2,?3,?4,1)",
            (
                &id,
                format!("https://github.com/test/{activity}"),
                activity,
                &digest,
            ),
        )
        .unwrap();
        tx.execute(
            "INSERT INTO ActivityVersions(Install,Digest,Revision,Release,Manifest,Bytes) VALUES(?1,?2,'commit','release',?3,?4)",
            (&id, &digest, &manifest, bytes as i64),
        )
        .unwrap();
        for (name, content) in &files {
            tx.execute(
                "INSERT INTO ActivityFiles(Install,Digest,Path,Content) VALUES(?1,?2,?3,?4)",
                (&id, &digest, name, content),
            )
            .unwrap();
        }
        tx.commit().unwrap();
        id
    }

    fn launch_as(&self, account: &Account, install: &str) -> Launch {
        let base = format!("{}/api/activities/{}", self.direct, self.channel);
        let reply = self.rt.block_on(ok(account
            .https
            .post(format!("{base}/launch"))
            .json(&json!({"install":install,"device":"desktop"}))));
        Launch {
            install: reply["install"].as_str().unwrap().into(),
            access: reply["access"].as_str().unwrap().into(),
            src: reply["src"].as_str().unwrap().into(),
            permissions: serde_json::from_value(reply["permissions"].clone()).unwrap_or_default(),
        }
    }

    pub fn launch(&self, install: &str) -> Launch {
        self.launch_as(&self.owner, install)
    }

    pub fn guest_launch(&self, install: &str) -> Launch {
        self.launch_as(&self.guest, install)
    }

    fn room_as(
        &self,
        account: &Account,
        launch: &Launch,
        action: Value,
    ) -> Result<Value, (u16, Value)> {
        let base = format!("{}/api/activities/{}", self.direct, self.channel);
        self.rt.block_on(async {
            let response = account
                .https
                .post(format!("{base}/room"))
                .json(&json!({"install":launch.install,"access":launch.access,"action":action}))
                .send()
                .await
                .map_err(|e| (0, json!({"error": e.to_string()})))?;
            let status = response.status().as_u16();
            let body: Value = response.json().await.unwrap_or_default();
            if (200..300).contains(&status) {
                Ok(body)
            } else {
                Err((status, body))
            }
        })
    }

    /// The owner's client performing one call of the frame, as the bridge
    /// hands it over: `(ok, body for the host page)`.
    pub fn relay(&self, launch: &Launch, body: &str) -> (bool, String) {
        let message: Value = serde_json::from_str(body).unwrap_or_default();
        if message["kind"] != "call" || !message["input"].is_object() {
            return (
                false,
                json!({"error":"Unknown call.","status":400}).to_string(),
            );
        }
        match self.room_as(&self.owner, launch, message["input"].clone()) {
            Ok(value) => (true, value.to_string()),
            Err((status, problem)) => {
                let mut error = json!({
                    "error": problem["title"].as_str().or(problem["error"].as_str()).unwrap_or("Activity request failed."),
                    "status": status,
                });
                if let Some(code) = problem["code"].as_str() {
                    error["code"] = json!(code);
                }
                (false, error.to_string())
            }
        }
    }

    pub fn guest_room(&self, launch: &Launch, action: Value) -> Result<Value, (u16, Value)> {
        self.room_as(&self.guest, launch, action)
    }

    /// Trades a launch's ticket at the activity's own origin, as the app
    /// does: the page's address there, and the cookie's name and value.
    pub fn admit(&self, launch: &Launch) -> (String, String, String) {
        let start = reqwest::Url::parse(&launch.src).unwrap();
        let host = start.host_str().unwrap().to_owned();
        let response = self.rt.block_on(async {
            reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .unwrap()
                .get(format!("{}{FILES}{}", self.direct, &start.path()[1..]))
                .header("host", &host)
                .header("x-forwarded-host", &host)
                .header("x-forwarded-proto", "https")
                .send()
                .await
                .unwrap()
        });
        assert_eq!(response.status(), 302, "{response:?}");
        let cookie = response.headers()["set-cookie"].to_str().unwrap();
        let (name, value) = cookie.split(';').next().unwrap().split_once('=').unwrap();
        let src = format!("https://{host}/index.html");
        (src, name.into(), value.into())
    }

    /// The engine switches that send the front's hosts to it and accept its
    /// certificate.
    pub fn switches(&self) -> Vec<String> {
        vec![
            format!(
                "host-resolver-rules=MAP chat.test {ip}:{port},MAP other.test {ip}:{port},MAP *.{GAMES} {ip}:{port},MAP *.{BELOW} {ip}:{port},MAP * ~NOTFOUND",
                ip = self.front.ip,
                port = self.front.port
            ),
            format!("ignore-certificate-errors-spki-list={}", self.front.spki),
        ]
    }

    /// A file as the instance serves it to a frame, straight from the API.
    pub fn fetch_headers(&self, url: &str) -> Vec<(String, String)> {
        let path = url.strip_prefix(ORIGIN).unwrap().split('#').next().unwrap();
        self.rt.block_on(async {
            let response = reqwest::Client::builder()
                .no_proxy()
                .build()
                .unwrap()
                .get(format!("{}{path}", self.direct))
                .header("host", HOST)
                .header("x-forwarded-host", HOST)
                .header("x-forwarded-proto", "https")
                .header("sec-fetch-dest", "iframe")
                .send()
                .await
                .unwrap();
            response
                .headers()
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or_default().to_owned()))
                .collect()
        })
    }
}
