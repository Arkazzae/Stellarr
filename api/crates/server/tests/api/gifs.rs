//! GIFs from a custom provider through the real binary: choosing it in the
//! operator's panel, the routes members use, what reaches the provider and
//! what never leaves the server. The provider is a small HTTP server of the
//! test's own on the loopback address, which an operator may type, with its
//! pictures on the same host.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use http::Method;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::support::{Person, Request, Response, Server};

/// The start of a GIF; the server reads only the signature.
const GIF: &[u8] = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\xff\xff\xff\x00\x00\x00!\xf9\x04\x01\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;";

#[derive(Clone)]
struct Reply {
    status: u16,
    content_type: &'static str,
    body: Vec<u8>,
    headers: Vec<(String, String)>,
    /// Sent in chunks, with no length said first.
    chunked: bool,
}

impl Reply {
    fn json(value: Value) -> Reply {
        Reply { status: 200, content_type: "application/json", body: value.to_string().into_bytes(), headers: vec![], chunked: false }
    }

    fn bytes(content_type: &'static str, body: Vec<u8>) -> Reply {
        Reply { status: 200, content_type, body, headers: vec![], chunked: false }
    }

    fn status(status: u16) -> Reply {
        Reply { status, content_type: "text/plain", body: b"no".to_vec(), headers: vec![], chunked: false }
    }
}

/// What the provider was asked: the target and the `Authorization` it came with.
#[derive(Clone, Debug)]
struct Asked {
    target: String,
    authorization: Option<String>,
    cookie: bool,
}

/// A provider that answers what it is told to, by path, and writes down what it was asked.
struct Provider {
    address: SocketAddr,
    replies: Arc<Mutex<HashMap<String, Reply>>>,
    asked: Arc<Mutex<Vec<Asked>>>,
    connections: Arc<AtomicUsize>,
}

impl Provider {
    async fn start() -> Provider {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let replies: Arc<Mutex<HashMap<String, Reply>>> = Arc::default();
        let asked: Arc<Mutex<Vec<Asked>>> = Arc::default();
        let connections = Arc::new(AtomicUsize::new(0));
        let (table, log, count) = (Arc::clone(&replies), Arc::clone(&asked), Arc::clone(&connections));
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else { return };
                count.fetch_add(1, Ordering::SeqCst);
                let (table, log) = (Arc::clone(&table), Arc::clone(&log));
                tokio::spawn(async move {
                    let mut head = Vec::new();
                    let mut buffer = [0u8; 4096];
                    while !head.windows(4).any(|w| w == b"\r\n\r\n") && head.len() < 64 * 1024 {
                        match stream.read(&mut buffer).await {
                            Ok(0) | Err(_) => return,
                            Ok(read) => head.extend_from_slice(&buffer[..read]),
                        }
                    }
                    let text = String::from_utf8_lossy(&head).to_string();
                    let mut lines = text.lines();
                    let Some(target) = lines.next().and_then(|line| line.split_whitespace().nth(1)).map(str::to_string) else { return };
                    let mut authorization = None;
                    let mut cookie = false;
                    for line in lines {
                        if let Some((name, value)) = line.split_once(':') {
                            if name.eq_ignore_ascii_case("authorization") {
                                authorization = Some(value.trim().to_string());
                            }
                            cookie |= name.eq_ignore_ascii_case("cookie");
                        }
                    }
                    log.lock().unwrap().push(Asked { target: target.clone(), authorization, cookie });
                    let path = target.split('?').next().unwrap_or("/").to_string();
                    let reply = table.lock().unwrap().get(&path).cloned().unwrap_or_else(|| Reply::status(404));
                    let mut answer = format!("HTTP/1.1 {} X\r\nContent-Type: {}\r\nConnection: close\r\n", reply.status, reply.content_type);
                    for (name, value) in &reply.headers {
                        answer.push_str(&format!("{name}: {value}\r\n"));
                    }
                    if reply.chunked {
                        answer.push_str("Transfer-Encoding: chunked\r\n\r\n");
                        let _ = stream.write_all(answer.as_bytes()).await;
                        for piece in reply.body.chunks(64 * 1024) {
                            let _ = stream.write_all(format!("{:x}\r\n", piece.len()).as_bytes()).await;
                            let _ = stream.write_all(piece).await;
                            let _ = stream.write_all(b"\r\n").await;
                        }
                        let _ = stream.write_all(b"0\r\n\r\n").await;
                    } else {
                        answer.push_str(&format!("Content-Length: {}\r\n\r\n", reply.body.len()));
                        let _ = stream.write_all(answer.as_bytes()).await;
                        let _ = stream.write_all(&reply.body).await;
                    }
                    let _ = stream.shutdown().await;
                });
            }
        });
        Provider { address, replies, asked, connections }
    }

    /// The address the operator types: on a path, as a provider may be.
    fn base(&self) -> String {
        format!("http://{}/gifs", self.address)
    }

    fn media(&self, path: &str) -> String {
        format!("http://{}{path}", self.address)
    }

    fn on(&self, path: &str, reply: Reply) {
        self.replies.lock().unwrap().insert(path.to_string(), reply);
    }

    fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap().clone()
    }

    fn forget(&self) {
        self.asked.lock().unwrap().clear();
    }

    /// The manifest of protocol 1, with the fields given in place of the usual ones.
    fn manifest(&self, changes: Value) {
        let mut manifest = json!({
            "protocol": 1,
            "name": "Test GIFs",
            "link": "https://gifs.example.com/g/{id}",
            "mediaHosts": ["cdn.example.com"],
            "attribution": { "text": "Test GIFs", "url": "https://gifs.example.com" }
        });
        for (key, value) in changes.as_object().unwrap() {
            manifest[key] = value.clone();
        }
        self.on("/gifs/v1/provider", Reply::json(manifest));
    }

    fn gif(&self, id: &str, preview: &str) -> Value {
        json!({ "id": id, "alt": format!("the GIF {id}"), "width": 480, "height": 270,
                "preview": { "url": preview }, "full": { "url": self.media(&format!("/m/{id}.full.gif")) } })
    }
}

struct Scene {
    server: Server,
    owner: Person,
    member: Person,
    provider: Provider,
}

impl Scene {
    async fn new() -> Scene {
        Scene::with(&[]).await
    }

    async fn with(extra: &[(&str, &str)]) -> Scene {
        let server = Server::start_with(extra).await;
        let owner = server.found("owner").await;
        let member = server.register("joe").await;
        let provider = Provider::start().await;
        provider.manifest(json!({}));
        Scene { server, owner, member, provider }
    }

    async fn choose(&self, address: &str) -> Response {
        self.owner
            .client
            .send(Request::new(Method::PUT, "/api/cockpit/integrations/gifs/provider").json(&json!({ "address": address })))
            .await
    }

    async fn set_key(&self, key: &str) {
        self.set_secret("gifs.custom.api-key", key).await;
    }

    async fn set_secret(&self, name: &str, value: &str) {
        let set = self.owner.client.send(Request::new(Method::PUT, &format!("/api/cockpit/secrets/{name}")).json(&json!({ "value": value }))).await;
        assert_eq!(set.status, 200, "{}", set.text());
    }

    async fn key_configured(&self) -> bool {
        let listed = self.owner.client.get("/api/cockpit/secrets").await.json::<Value>();
        let key = listed.as_array().unwrap().iter().find(|secret| secret["name"] == "gifs.custom.api-key").unwrap().clone();
        assert_eq!((key["variable"].clone(), key["source"] == "environment"), (json!(""), false));
        key["configured"] == true
    }

    fn stored(&self) -> Vec<(String, String)> {
        let db = self.server.database();
        let mut statement = db.prepare("SELECT \"Kind\", \"Address\" FROM \"GifProviders\"").unwrap();
        statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?))).unwrap().map(Result::unwrap).collect()
    }
}

#[tokio::test]
async fn a_custom_provider_is_recognised_once_and_members_get_its_gifs_through_this_server() {
    let scene = Scene::new().await;
    let p = &scene.provider;
    p.on("/gifs/v1/search", Reply::json(json!({ "items": [p.gif("a1B2c3", &p.media("/m/a1B2c3.gif"))], "offset": 0, "total": 1 })));
    p.on("/m/a1B2c3.gif", Reply::bytes("text/plain", GIF.to_vec()));

    let chosen = scene.choose(&format!("{}/", p.base())).await;

    assert_eq!(chosen.status, 200, "{}", chosen.text());
    let fields = chosen.json::<Value>();
    assert_eq!(fields, json!({
        "gifsEnabled": true, "gifProvider": "custom", "gifProviderAddress": p.base(), "gifProviderName": "Test GIFs",
        "gifProviderMediaHosts": ["127.0.0.1", "cdn.example.com"], "gifProviderKeyConfigured": false
    }));
    let settings = scene.owner.client.get("/api/cockpit/settings").await.json::<Value>();
    for (name, value) in fields.as_object().unwrap() {
        assert_eq!(&settings[name], value, "{name}");
    }
    assert_eq!(scene.stored(), [("custom".to_string(), p.base())]);
    assert!(scene.server.database().query_row("SELECT COUNT(*) FROM \"ServerAuditEntries\" WHERE \"Summary\" LIKE '%GIF provider%'", [], |row| row.get::<_, i64>(0)).unwrap() == 1);

    // Browsers learn the name, the link and the attribution, and GIPHY is off
    // even with its own key stored.
    scene.set_key("custom-secret-key").await;
    scene.set_secret("giphy.api-key", "giphy-secret-key").await;
    let config = scene.member.client.get("/api/config/gifs").await.json::<Value>();
    assert_eq!(config, json!({ "provider": "custom", "custom": { "name": "Test GIFs", "link": "https://gifs.example.com/g/{id}", "attribution": { "text": "Test GIFs", "url": "https://gifs.example.com" } } }));
    assert_eq!(scene.member.client.get("/api/config/giphy").await.text(), "{\"enabled\":false,\"apiKey\":\"\"}");

    p.forget();
    let search = scene.member.client.get("/api/gifs/search?q=a%20cat&limit=99&offset=-0&locale=PL").await;
    assert_eq!(search.status, 400, "a sign is not a number");
    let search = scene.member.client.get("/api/gifs/search?q=a%20cat&limit=99&locale=PL").await;
    assert_eq!(search.status, 200, "{}", search.text());
    assert_eq!(search.json::<Value>(), json!({ "items": [{ "id": "a1B2c3", "alt": "the GIF a1B2c3", "width": 480, "height": 270, "hasStill": false }], "offset": 0, "total": 1 }));
    let asked = p.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].target, "/gifs/v1/search?locale=pl&offset=0&limit=50&q=a%20cat");
    assert_eq!(asked[0].authorization.as_deref(), Some("Bearer custom-secret-key"));
    assert!(!asked[0].cookie);
    // The same page again is answered from memory.
    assert_eq!(scene.member.client.get("/api/gifs/search?q=a%20cat&limit=99&locale=pl").await.status, 200);
    assert_eq!(p.asked().len(), 1);

    let item = scene.member.client.get("/api/gifs/a1B2c3").await;
    assert_eq!(item.json::<Value>(), json!({ "id": "a1B2c3", "alt": "the GIF a1B2c3", "width": 480, "height": 270, "hasStill": false }));

    let picture = scene.member.client.get("/api/gifs/a1B2c3/preview").await;
    assert_eq!(picture.status, 200);
    assert_eq!(&picture.body[..], GIF);
    assert_eq!(picture.header("content-type"), Some("image/gif"));
    assert_eq!(picture.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(picture.header("cache-control"), Some("private, max-age=86400"));
    let media = p.asked().into_iter().find(|asked| asked.target == "/m/a1B2c3.gif").expect("the picture was fetched");
    assert_eq!((media.authorization, media.cookie), (None, false), "a picture is fetched with no key and no cookie");
    // No still was given, and an id that is none is not asked for.
    assert_eq!(scene.member.client.get("/api/gifs/a1B2c3/still").await.status, 404);
    p.forget();
    for id in ["a.b", "a%2Fb", &"x".repeat(65)] {
        assert_eq!(scene.member.client.get(&format!("/api/gifs/{id}")).await.status, 404, "{id}");
    }
    assert!(p.asked().is_empty());
    // An id the server has not seen is asked of the provider.
    p.on("/gifs/v1/gifs/zZ_9-", Reply::json(p.gif("zZ_9-", &p.media("/m/zZ.gif"))));
    assert_eq!(scene.member.client.get("/api/gifs/zZ_9-").await.json::<Value>()["width"], 480);
    assert_eq!(p.asked()[0].authorization.as_deref(), Some("Bearer custom-secret-key"));
    assert_eq!(scene.member.client.get("/api/gifs/unknown").await.status, 404);
    // A still, when the provider has one, is said and served.
    let mut stilled = p.gif("stilled", &p.media("/m/stilled.gif"));
    stilled["still"] = json!({ "url": p.media("/m/stilled.jpg") });
    p.on("/gifs/v1/gifs/stilled", Reply::json(stilled));
    p.on("/m/stilled.jpg", Reply::bytes("image/gif", b"\xff\xd8\xff\xe0\x00\x10JFIF\x00\x01".to_vec()));
    assert_eq!(scene.member.client.get("/api/gifs/stilled").await.json::<Value>()["hasStill"], true);
    let still = scene.member.client.get("/api/gifs/stilled/still").await;
    assert_eq!((still.status.as_u16(), still.header("content-type")), (200, Some("image/jpeg")));
    // A still outside the provider's hosts is no still, and the GIF stays.
    let mut stray = p.gif("stray", &p.media("/m/stilled.gif"));
    stray["still"] = json!({ "url": "https://elsewhere.example/s.jpg" });
    p.on("/m/stilled.gif", Reply::bytes("image/gif", GIF.to_vec()));
    p.on("/gifs/v1/gifs/stray", Reply::json(stray.clone()));
    p.on("/gifs/v1/search", Reply::json(json!({ "items": [stray.clone()], "offset": 0, "total": 1 })));
    let page = scene.member.client.get("/api/gifs/search?q=stray").await.json::<Value>();
    assert_eq!((page["items"][0]["id"].clone(), page["items"][0]["hasStill"].clone()), (json!("stray"), json!(false)));
    // So does an id the server is asked for the first time.
    stray["id"] = json!("stray2");
    p.on("/gifs/v1/gifs/stray2", Reply::json(stray));
    for id in ["stray", "stray2"] {
        let item = scene.member.client.get(&format!("/api/gifs/{id}")).await;
        assert_eq!((item.status.as_u16(), item.json::<Value>()["hasStill"].clone()), (200, json!(false)), "{id}");
        assert_eq!(scene.member.client.get(&format!("/api/gifs/{id}/preview")).await.status, 200, "{id}");
        assert_eq!(scene.member.client.get(&format!("/api/gifs/{id}/still")).await.status, 404, "{id}");
    }

    // Nothing a member reads holds the key, the provider's address or a picture's address.
    for path in ["/api/config/gifs", "/api/gifs/search?q=a%20cat", "/api/gifs/a1B2c3", "/api/bootstrap"] {
        let text = scene.member.client.get(path).await.text();
        for leak in ["custom-secret-key", "giphy-secret-key", "127.0.0.1", "/m/", "cdn.example.com", "elsewhere.example"] {
            assert!(!text.contains(leak), "{path} holds {leak}: {text}");
        }
    }
    assert!(scene.server.log().iter().all(|line| !line.contains("custom-secret-key")));
    // Signed out: nothing.
    for path in ["/api/gifs/search", "/api/gifs/a1B2c3", "/api/gifs/a1B2c3/full"] {
        assert_eq!(scene.server.client().get(path).await.status, 401, "{path}");
    }
}

#[tokio::test]
async fn the_routes_say_conflict_while_the_provider_is_not_custom_and_giphy_is_recognised_without_a_request() {
    let scene = Scene::new().await;
    for path in ["/api/gifs/search", "/api/gifs/a1", "/api/gifs/a1/preview"] {
        assert_eq!(scene.member.client.get(path).await.status, 409, "{path}");
    }
    for typed in ["giphy", "HTTPS://WWW.GIPHY.COM/gifs/x"] {
        let chosen = scene.choose(typed).await;
        assert_eq!(chosen.status, 200, "{typed}: {}", chosen.text());
        assert_eq!((chosen.json::<Value>()["gifProvider"].clone(), chosen.json::<Value>()["gifProviderAddress"].clone()), (json!("giphy"), json!("giphy")));
    }
    assert_eq!(scene.stored(), [("giphy".to_string(), "giphy".to_string())]);
    assert_eq!(scene.provider.connections.load(Ordering::SeqCst), 0);
    assert_eq!(scene.member.client.get("/api/gifs/search").await.status, 409);
    // Back to nothing chosen.
    let cleared = scene.choose("  ").await;
    assert_eq!(cleared.status, 200);
    assert_eq!(cleared.json::<Value>()["gifProvider"], Value::Null);
    assert!(scene.stored().is_empty());
    // And switched off, a custom provider is not in effect either.
    assert_eq!(scene.choose(&scene.provider.base()).await.status, 200);
    scene.server.database().execute("UPDATE \"OperationsSettings\" SET \"GiphyEnabled\" = 0", []).unwrap();
    scene.server.database().execute("INSERT OR IGNORE INTO \"OperationsSettings\" (\"ServerId\", \"PublicUrl\", \"TimeZone\", \"MailingEnabled\", \"MailFromAddress\", \"GiphyEnabled\", \"InviteMailEnabled\", \"RecoveryMailEnabled\", \"AlertMailEnabled\", \"BackupRetentionDays\", \"LogRetentionDays\", \"OrphanObjectRetentionDays\", \"AutomaticCleanupEnabled\", \"UpdatedAt\") SELECT \"Id\", '', 'UTC', 0, '', 0, 0, 0, 0, 7, 7, 7, 0, '2026-01-01 00:00:00' FROM \"Servers\"", []).unwrap();
    assert_eq!(scene.member.client.get("/api/gifs/search").await.status, 409);
    assert_eq!(scene.member.client.get("/api/config/gifs").await.text(), "{\"provider\":null}");
}

#[tokio::test]
async fn an_address_or_a_manifest_that_breaks_the_rules_is_refused_and_nothing_is_stored() {
    let scene = Scene::new().await;
    for typed in ["gifs.example.com", "ftp://gifs.example.com", "https://gifs.example.com/?q=1", "https://u:p@gifs.example.com"] {
        let refused = scene.choose(typed).await;
        assert_eq!(refused.status, 422, "{typed}");
        assert!(refused.json::<Value>()["title"].as_str().unwrap().ends_with('.'), "{typed}");
    }
    let base = scene.provider.base();
    for (broken, changes) in [
        ("wrong protocol", json!({ "protocol": 2 })),
        ("{id} in the host", json!({ "link": "https://{id}.example.com/g" })),
        ("a GIPHY host in link", json!({ "link": "https://giphy.com/gifs/{id}" })),
        ("too many media hosts", json!({ "mediaHosts": ["a.example", "b.example", "c.example", "d.example", "e.example", "f.example", "g.example", "h.example", "i.example"] })),
    ] {
        scene.provider.manifest(changes);
        let refused = scene.choose(&base).await;
        assert_eq!(refused.status, 502, "{broken}");
        let problem = refused.json::<Value>();
        assert!(problem["title"].as_str().unwrap().len() > 20, "{broken}: {problem}");
        assert!(scene.stored().is_empty(), "{broken}");
    }
    scene.provider.on("/gifs/v1/provider", Reply::bytes("text/html", b"<html>hello</html>".to_vec()));
    assert_eq!(scene.choose(&base).await.status, 502);
    scene.provider.on("/gifs/v1/provider", Reply::status(401));
    assert_eq!(scene.choose(&base).await.status, 502);
    let unreachable = scene.choose("http://127.0.0.1:9/gifs").await;
    assert_eq!(unreachable.status, 502);
    assert!(scene.stored().is_empty());
    assert!(!scene.server.database().query_row("SELECT EXISTS (SELECT 1 FROM \"ServerAuditEntries\" WHERE \"Summary\" LIKE '%GIF provider%')", [], |row| row.get::<_, bool>(0)).unwrap());
}

#[tokio::test]
async fn the_key_goes_to_its_own_origin_only_and_leaves_with_it() {
    let scene = Scene::new().await;
    let other = Provider::start().await;
    other.manifest(json!({ "name": "Other GIFs" }));
    let p = &scene.provider;

    // A key stored before any custom provider is not sent to an address the
    // operator only typed: the manifest is always read without it.
    scene.set_key("key-one").await;
    assert_eq!(scene.choose(&p.base()).await.status, 200);
    let read = p.asked();
    assert_eq!((read.len(), read[0].target.as_str(), read[0].authorization.as_deref()), (1, "/gifs/v1/provider", None));
    assert!(scene.key_configured().await);
    // The saved provider's searches and look-ups carry it; its pictures do not.
    p.forget();
    p.on("/gifs/v1/search", Reply::json(json!({ "items": [p.gif("k1", &p.media("/m/k1.gif"))], "offset": 0, "total": 1 })));
    p.on("/gifs/v1/gifs/k2", Reply::json(p.gif("k2", &p.media("/m/k2.gif"))));
    p.on("/m/k2.gif", Reply::bytes("image/gif", GIF.to_vec()));
    assert_eq!(scene.member.client.get("/api/gifs/search?q=key").await.status, 200);
    assert_eq!(scene.member.client.get("/api/gifs/k2/preview").await.status, 200);
    let sent: Vec<(String, Option<String>)> = p.asked().into_iter().map(|asked| (asked.target, asked.authorization)).collect();
    assert_eq!(sent, [
        ("/gifs/v1/search?locale=en&offset=0&limit=24&q=key".to_string(), Some("Bearer key-one".to_string())),
        ("/gifs/v1/gifs/k2".to_string(), Some("Bearer key-one".to_string())),
        ("/m/k2.gif".to_string(), None),
    ]);

    // Saving the same origin again keeps the key, and still reads the manifest without it.
    p.forget();
    let manifest = p.replies.lock().unwrap()["/gifs/v1/provider"].clone();
    p.on("/v1/provider", manifest);
    let moved = scene.choose(&format!("http://{}", p.address)).await;
    assert_eq!(moved.status, 200, "{}", moved.text());
    assert_eq!((p.asked().len(), p.asked()[0].authorization.clone()), (1, None));
    assert_eq!(moved.json::<Value>()["gifProviderKeyConfigured"], true);

    // Another origin is not sent the key, and the key is cleared with the change.
    let changed = scene.choose(&other.base()).await;
    assert_eq!(changed.status, 200, "{}", changed.text());
    assert_eq!(other.asked().last().unwrap().authorization, None);
    assert_eq!(changed.json::<Value>()["gifProviderKeyConfigured"], false);
    assert!(!scene.key_configured().await);

    // Leaving custom clears it too, for GIPHY or for nothing.
    for leave in ["giphy", ""] {
        assert_eq!(scene.choose(&other.base()).await.status, 200);
        scene.set_key("key-two").await;
        assert_eq!(scene.choose(leave).await.status, 200);
        assert!(!scene.key_configured().await, "{leave:?}");
    }
    // A provider that wants a key for its manifest cannot be saved, and is
    // not sent one even with a key stored; the operator is told why.
    scene.set_key("key-three").await;
    other.forget();
    other.on("/gifs/v1/provider", Reply::status(403));
    let refused = scene.choose(&other.base()).await;
    assert_eq!(refused.status, 502);
    let title = refused.json::<Value>()["title"].as_str().unwrap().to_string();
    assert!(title.contains("403") && title.contains("/v1/provider") && title.contains("without"), "{title}");
    assert_eq!(other.asked()[0].authorization, None);
}

#[tokio::test]
async fn a_picture_outside_the_hosts_over_its_cap_or_not_a_picture_is_a_bad_gateway_and_left_out_of_a_page() {
    let scene = Scene::new().await;
    let p = &scene.provider;
    // `localhost` is listed but is not out on the internet, which a listed host must be.
    p.manifest(json!({ "mediaHosts": ["cdn.example.com", "localhost"] }));
    assert_eq!(scene.choose(&p.base()).await.status, 200);
    let port = p.address.port();
    p.on("/gifs/v1/search", Reply::json(json!({ "items": [
        p.gif("kept", &p.media("/m/kept.gif")),
        p.gif("elsewhere", "https://elsewhere.example/x.gif"),
        p.gif("otherport", "http://127.0.0.1:9/x.gif"),
    ], "offset": 0, "total": 3 })));
    let page = scene.member.client.get("/api/gifs/search").await.json::<Value>();
    let ids: Vec<&str> = page["items"].as_array().unwrap().iter().map(|item| item["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["kept"]);

    let big = vec![b'G'; 5 * 1024 * 1024];
    let mut big_gif = GIF.to_vec();
    big_gif.resize(4 * 1024 * 1024 + 10, 0);
    for (id, path, reply) in [
        ("toolarge", "/m/toolarge.gif", Reply::bytes("image/gif", big)),
        ("chunkedlarge", "/m/chunkedlarge.gif", Reply { chunked: true, ..Reply::bytes("image/gif", big_gif) }),
        ("html", "/m/html.gif", Reply::bytes("image/gif", b"<html><script>alert(1)</script></html>".to_vec())),
        ("svg", "/m/svg.gif", Reply::bytes("image/gif", b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec())),
        ("png", "/m/png.gif", Reply::bytes("image/png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01".to_vec())),
        ("redirected", "/m/redirected.gif", Reply { headers: vec![("Location".into(), "https://elsewhere.example/x.gif".into())], ..Reply::status(302) }),
        ("broken", "/m/broken.gif", Reply::status(500)),
    ] {
        p.on(&format!("/gifs/v1/gifs/{id}"), Reply::json(p.gif(id, &p.media(path))));
        p.on(path, reply);
        let answer = scene.member.client.get(&format!("/api/gifs/{id}/preview")).await;
        assert_eq!(answer.status, 502, "{id}");
        assert!(answer.body.is_empty() || answer.header("content-type") != Some("image/gif"), "{id}");
    }
    // A redirect to where the provider's pictures are is followed.
    p.on("/gifs/v1/gifs/hop", Reply::json(p.gif("hop", &p.media("/m/hop.gif"))));
    p.on("/m/hop.gif", Reply { headers: vec![("Location".into(), "/m/kept.gif".into())], ..Reply::status(302) });
    p.on("/m/kept.gif", Reply { chunked: true, ..Reply::bytes("application/octet-stream", GIF.to_vec()) });
    let hop = scene.member.client.get("/api/gifs/hop/preview").await;
    assert_eq!(hop.status, 200);
    assert_eq!((&hop.body[..], hop.header("content-type")), (GIF, Some("image/gif")));
    // A GIF whose picture is on a listed host that is not public is never connected to.
    let before = p.connections.load(Ordering::SeqCst);
    p.on("/gifs/v1/gifs/listed", Reply::json(p.gif("listed", &format!("https://localhost:{port}/m/kept.gif"))));
    assert_eq!(scene.member.client.get("/api/gifs/listed/preview").await.status, 502);
    assert_eq!(p.connections.load(Ordering::SeqCst), before + 1, "only the look-up reached the provider");
    // A provider that asks to wait, or fails, is told to the member by status.
    p.on("/gifs/v1/search", Reply::status(429));
    assert_eq!(scene.member.client.get("/api/gifs/search?q=other").await.status, 429);
    p.on("/gifs/v1/search", Reply::status(401));
    assert_eq!(scene.member.client.get("/api/gifs/search?q=third").await.status, 502);
    p.on("/gifs/v1/gifs/wrongid", Reply::json(p.gif("another", &p.media("/m/kept.gif"))));
    assert_eq!(scene.member.client.get("/api/gifs/wrongid").await.status, 502);
}

#[tokio::test]
async fn the_check_reads_the_manifest_afresh_and_searches_once() {
    let scene = Scene::new().await;
    let p = &scene.provider;
    let nothing = scene.owner.client.send(Request::new(Method::POST, "/api/cockpit/integrations/gifs/test")).await;
    assert_eq!(nothing.status, 409);
    assert_eq!(scene.choose(&p.base()).await.status, 200);
    scene.set_key("check-key").await;
    p.on("/gifs/v1/search", Reply::json(json!({ "items": [], "offset": 0, "total": 0 })));
    p.manifest(json!({ "name": "Renamed GIFs" }));
    p.forget();

    let tested = scene.owner.client.send(Request::new(Method::POST, "/api/cockpit/integrations/gifs/test")).await;

    assert_eq!(tested.status, 200, "{}", tested.text());
    assert_eq!(tested.json::<Value>(), json!({ "connected": true, "provider": "custom", "name": "Renamed GIFs" }));
    let targets: Vec<String> = p.asked().into_iter().map(|asked| asked.target).collect();
    assert_eq!(targets, ["/gifs/v1/provider", "/gifs/v1/search?offset=0&limit=1"]);
    let keys: Vec<Option<String>> = p.asked().into_iter().map(|asked| asked.authorization).collect();
    assert_eq!(keys, [None, Some("Bearer check-key".to_string())], "the manifest without the key, the search with it");
    assert_eq!(scene.owner.client.get("/api/cockpit/settings").await.json::<Value>()["gifProviderName"], "Renamed GIFs");

    // A search that refuses the key says the key was refused.
    p.on("/gifs/v1/search", Reply::status(403));
    let refused = scene.owner.client.send(Request::new(Method::POST, "/api/cockpit/integrations/gifs/test")).await;
    assert_eq!(refused.status, 502);
    let problem = refused.json::<Value>();
    let title = problem["title"].as_str().unwrap();
    assert!(title.contains("403") && title.contains("refused the key") && problem["detail"].is_string(), "{problem}");
    // A manifest that wants a key says so instead.
    p.on("/gifs/v1/provider", Reply::status(401));
    let locked = scene.owner.client.send(Request::new(Method::POST, "/api/cockpit/integrations/gifs/test")).await;
    assert_eq!(locked.status, 502);
    assert!(locked.json::<Value>()["title"].as_str().unwrap().contains("/v1/provider"));
}

#[tokio::test]
async fn pages_and_pictures_kept_in_memory_stop_at_once_when_gifs_are_switched_off_or_the_provider_changes() {
    let scene = Scene::new().await;
    let p = &scene.provider;
    let other = Provider::start().await;
    other.manifest(json!({ "name": "Other GIFs" }));
    p.on("/gifs/v1/search", Reply::json(json!({ "items": [p.gif("kept", &p.media("/m/kept.gif"))], "offset": 0, "total": 1 })));
    p.on("/m/kept.gif", Reply::bytes("image/gif", GIF.to_vec()));
    let at = &scene;
    let warm = || async move {
        for path in ["/api/gifs/search?q=cats", "/api/gifs/kept", "/api/gifs/kept/preview"] {
            assert_eq!(at.member.client.get(path).await.status, 200, "{path}");
        }
    };
    let gone = |why: &'static str| async move {
        for path in ["/api/gifs/search?q=cats", "/api/gifs/kept", "/api/gifs/kept/preview", "/api/gifs/kept/full"] {
            assert_eq!(at.member.client.get(path).await.status, 409, "{why}: {path}");
        }
    };
    let switch = |on: bool| async move {
        let body = json!({
            "instanceName": "Orbit", "timeZone": "UTC", "mailingEnabled": false, "mailFromAddress": "",
            "inviteMailEnabled": true, "recoveryMailEnabled": true, "alertMailEnabled": false,
            "backupRetentionDays": 14, "logRetentionDays": 30, "orphanObjectRetentionDays": 1, "automaticCleanupEnabled": true,
            "gifsEnabled": on
        });
        let put = at.owner.client.send(Request::new(Method::PUT, "/api/cockpit/settings").json(&body)).await;
        assert_eq!(put.status, 200, "{}", put.text());
    };

    assert_eq!(scene.choose(&p.base()).await.status, 200);
    warm().await;
    // Switched off in Cockpit: what is in memory is not served.
    switch(false).await;
    p.forget();
    gone("switched off").await;
    assert!(p.asked().is_empty(), "nothing is asked of the provider either");

    // Changed to GIPHY, or to nothing: the same.
    scene.server.database().execute("UPDATE \"OperationsSettings\" SET \"GiphyEnabled\" = 1", []).unwrap();
    warm().await;
    assert_eq!(scene.choose("giphy").await.status, 200);
    gone("giphy").await;
    assert_eq!(scene.choose(&p.base()).await.status, 200);
    warm().await;
    assert_eq!(scene.choose("").await.status, 200);
    gone("nothing").await;

    // Changed to another custom provider: the old one's pages and GIFs are forgotten.
    assert_eq!(scene.choose(&p.base()).await.status, 200);
    warm().await;
    other.on("/gifs/v1/search", Reply::json(json!({ "items": [], "offset": 0, "total": 0 })));
    assert_eq!(scene.choose(&other.base()).await.status, 200);
    let page = scene.member.client.get("/api/gifs/search?q=cats").await.json::<Value>();
    assert_eq!(page["items"], json!([]));
    assert_eq!(scene.member.client.get("/api/gifs/kept").await.status, 404);
    let asked: Vec<String> = other.asked().into_iter().map(|asked| asked.target).collect();
    assert!(asked.contains(&"/gifs/v1/gifs/kept".to_string()), "{asked:?}");
}

#[tokio::test]
async fn a_link_to_a_gif_of_the_custom_provider_gets_no_preview_card() {
    let scene = Scene::with(&[
        ("Testing__Workers", "link-previews"),
        ("Stellarr__Embeds__AllowPrivateNetworks", "true"),
        ("STELLARR_MIN_FREE_BYTES", "0"),
    ])
    .await;
    // The provider's GIF pages are on a host that counts every connection.
    let pages = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let pages_address = pages.local_addr().unwrap();
    let knocked = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&knocked);
    tokio::spawn(async move {
        while let Ok((stream, _)) = pages.accept().await {
            counter.fetch_add(1, Ordering::SeqCst);
            drop(stream);
        }
    });
    scene.provider.manifest(json!({ "link": format!("https://{pages_address}/g/{{id}}") }));
    assert_eq!(scene.choose(&scene.provider.base()).await.status, 200);
    scene.provider.on("/story", Reply::bytes("text/html", b"<html><head><meta property=\"og:title\" content=\"A story\"></head></html>".to_vec()));
    let db = scene.server.database();
    let general: String = db.query_row("SELECT \"Id\" FROM \"Channels\" WHERE \"Kind\" = 0 ORDER BY \"Position\" LIMIT 1", [], |row| row.get(0)).unwrap();
    let story = format!("http://{}/story", scene.provider.address);

    let posted = scene
        .owner
        .client
        .post_json(&format!("/api/channels/{}/messages", general.to_lowercase()), &json!({ "content": format!("https://{pages_address}/g/a1B2c3 {story}") }))
        .await;

    assert_eq!(posted.status, 201, "{}", posted.text());
    let message = posted.json::<Value>()["id"].as_str().unwrap().to_string();
    let mut embeds = None;
    for _ in 0..150 {
        if let Some(event) = scene.server.events().into_iter().find(|event| event["name"] == "MessageEmbedsUpdated" && event["payload"]["messageId"] == message.as_str()) {
            embeds = Some(event["payload"]["embeds"].clone());
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let embeds = embeds.expect("the cards were built");
    let urls: Vec<&str> = embeds.as_array().unwrap().iter().map(|card| card["url"].as_str().unwrap()).collect();
    assert_eq!(urls, [story.as_str()]);
    assert_eq!(knocked.load(Ordering::SeqCst), 0, "the GIF's page was never read");
}
