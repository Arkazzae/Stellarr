//! The bot catalog in Cockpit, `/api/cockpit/bots`: the instance owner admits
//! a bot, approves its updates, records its operator, rotates its credential,
//! disables and removes it, and nobody else does. Installations cannot be made
//! through a route yet, so where a test needs one it writes the row through
//! its own connection to the database.

use std::time::Duration;

use http::Method;
use rusqlite::params;
use serde_json::{Value, json};
use stellarr_api::auth::tokens;
use stellarr_api::bots::manifest;
use stellarr_api::integrations::{self, Kind};
use stellarr_api::messages::post::{Marker, post_integration};
use stellarr_api::values::{Id, Timestamp};
use stellarr_messages::{Language, Messages};

use crate::support::{HubClient, Person, Request, Response, Server};

const COOKIE: &str = "stellarr-dev-session";
const OPERATOR_URL: &str = "https://dice.example";
const UNKNOWN: &str = "00000000-0000-4000-8000-000000000000";

/// The manifest of the contract's section 2, byte for byte.
const EXAMPLE: &str = r#"{
  "protocol": 1,
  "id": "dice",
  "version": "1.0.0",
  "name": "Dice",
  "description": "Roll dice in a selected channel.",
  "author": { "name": "Dice Club", "url": "https://dice.example" },
  "permissions": ["commands.respond"],
  "commands": [
    {
      "name": "rzut",
      "description": "Roll dice, for example 2d6.",
      "options": [
        { "name": "dice", "description": "Dice expression", "type": "string", "required": true }
      ]
    }
  ]
}"#;

/// Dice with a second command, so that one can be removed. `patch` changes the
/// manifest before it is written out.
fn dice(version: &str, patch: impl FnOnce(&mut Value)) -> String {
    let mut value = json!({
        "protocol": 1, "id": "dice", "version": version, "name": "Dice",
        "description": "Roll dice in a selected channel.",
        "author": { "name": "Dice Club", "url": OPERATOR_URL },
        "permissions": ["commands.respond"],
        "commands": [
            { "name": "rzut", "description": "Roll dice, for example 2d6.", "options": [
                { "name": "dice", "description": "Dice expression", "type": "string", "required": true } ] },
            { "name": "status", "description": "Say how the dice are.", "options": [] }
        ]
    });
    patch(&mut value);
    value.to_string()
}

fn operator() -> Value {
    json!({ "name": "Dice Club", "url": OPERATOR_URL })
}

fn cookie(person: &Person) -> String {
    format!("{COOKIE}={}", person.client.cookie(COOKIE).expect("signed in"))
}

/// An instance with its owner, a plain member, and somebody who owns two
/// servers of their own (and so is no operator).
struct Scene {
    server: Server,
    owner: Person,
    member: Person,
    maya: Person,
    orbit: String,
    crew: String,
}

impl Scene {
    async fn new() -> Scene {
        let server = Server::start().await;
        let owner = server.found("owner").await;
        let member = server.register("joe").await;
        let maya = server.register("maya").await;
        let mut ids = Vec::new();
        for name in ["Orbit", "Crew"] {
            let made = maya.client.post_json("/api/servers", &json!({ "name": name })).await;
            assert_eq!(made.status, 201, "{}", made.text());
            ids.push(made.json::<Value>()["id"].as_str().unwrap().to_string());
        }
        let crew = ids.pop().unwrap();
        let orbit = ids.pop().unwrap();
        Scene { server, owner, member, maya, orbit, crew }
    }

    async fn call(&self, who: &Person, method: Method, path: &str, body: Option<Value>) -> Response {
        let mut request = Request::new(method, path);
        if let Some(body) = body {
            request = request.json(&body);
        }
        who.client.send(request).await
    }

    /// As the instance owner.
    async fn owner_call(&self, method: Method, path: &str, body: Option<Value>) -> Response {
        self.call(&self.owner, method, path, body).await
    }

    async fn admit_as_owner(&self, text: &str) -> Response {
        self.owner_call(Method::POST, "/api/cockpit/bots", Some(json!({ "manifest": text, "operator": operator() }))).await
    }

    /// Admits `text` and returns the bot's id and its credential.
    async fn admitted(&self, text: &str) -> (String, String) {
        let response = self.admit_as_owner(text).await;
        assert_eq!(response.status, 201, "{}", response.text());
        let answer = response.json::<Value>();
        (answer["bot"]["id"].as_str().unwrap().to_string(), answer["token"].as_str().unwrap().to_string())
    }

    async fn update(&self, id: &str, text: &str) -> Response {
        self.owner_call(Method::POST, &format!("/api/cockpit/bots/{id}/revisions"), Some(json!({ "manifest": text }))).await
    }

    async fn patch(&self, id: &str, body: Value) -> Response {
        self.owner_call(Method::PATCH, &format!("/api/cockpit/bots/{id}"), Some(body)).await
    }

    async fn listed(&self) -> Vec<Value> {
        let response = self.owner_call(Method::GET, "/api/cockpit/bots", None).await;
        assert_eq!(response.status, 200, "{}", response.text());
        response.json::<Value>()["bots"].as_array().unwrap().clone()
    }

    fn count(&self, sql: &str) -> i64 {
        self.server.database().query_row(sql, [], |row| row.get(0)).unwrap()
    }

    fn rows(&self, sql: &str) -> Vec<Vec<String>> {
        let db = self.server.database();
        let mut statement = db.prepare(sql).expect("a statement");
        let columns = statement.column_count();
        statement
            .query_map([], |row| {
                (0..columns)
                    .map(|c| {
                        Ok(match row.get::<_, rusqlite::types::Value>(c)? {
                            rusqlite::types::Value::Null => String::new(),
                            rusqlite::types::Value::Integer(number) => number.to_string(),
                            rusqlite::types::Value::Real(number) => number.to_string(),
                            rusqlite::types::Value::Text(text) => text,
                            rusqlite::types::Value::Blob(_) => "(bytes)".to_string(),
                        })
                    })
                    .collect()
            })
            .expect("rows")
            .collect::<Result<_, _>>()
            .expect("rows")
    }

    /// The credential hash stored for the bot.
    fn stored_hash(&self, id: &str) -> Option<String> {
        self.server
            .database()
            .query_row("SELECT \"CredentialHash\" FROM \"BotApps\" WHERE \"Id\" = ?1", [Id::parse(id).unwrap()], |row| row.get(0))
            .unwrap()
    }

    /// An installation of the bot on one of maya's servers, pinned to `version`
    /// with the operator the bot has, as the installation routes will make
    /// one. Returns the installation and its author row.
    fn install(&self, app: &str, server: &str, version: &str) -> (Id, Id) {
        let db = self.server.database();
        let installation = Id::random();
        let server = Id::parse(server).unwrap();
        let author = integrations::create_author(&db, Kind::Bot, server, installation, "Dice").unwrap();
        db.execute(
            "INSERT INTO \"BotInstallations\" (\"Id\", \"ServerId\", \"AppId\", \"AuthorId\", \"Version\", \"OperatorName\", \"OperatorUrl\", \"ActorKey\", \"InstalledById\", \"CreatedAt\")
             VALUES (?1, ?2, ?3, ?4, ?5, 'Dice Club', ?6, ?7, ?8, ?9)",
            params![installation, server, Id::parse(app).unwrap(), author, version, OPERATOR_URL, vec![7u8; 32], Id::parse(&self.maya.id).unwrap(), Timestamp::now()],
        )
        .unwrap();
        (installation, author)
    }

    fn pinned(&self, installation: Id) -> String {
        self.server
            .database()
            .query_row("SELECT \"Version\" FROM \"BotInstallations\" WHERE \"Id\" = ?1", [installation], |row| row.get(0))
            .unwrap()
    }

    /// Every line of the audit of the instance's own server that is about a
    /// bot, as action and sentence.
    fn bot_audit(&self) -> Vec<(String, String)> {
        self.rows("SELECT \"Action\", \"Summary\" FROM \"ServerAuditEntries\" WHERE \"Summary\" LIKE '%the bot %' ORDER BY \"CreatedAt\", \"Id\"")
            .into_iter()
            .map(|row| (row[0].clone(), row[1].clone()))
            .collect()
    }

    /// Makes the owner's session stale for a policy that asks for a second step.
    fn stale(&self) {
        let db = self.server.database();
        db.execute(
            "INSERT INTO \"MfaMethods\" (\"Id\", \"UserId\", \"Type\", \"Name\", \"CreatedAt\", \"ConfirmedAt\") VALUES (?1, ?2, 'totp', 'Phone', ?3, ?3)",
            params![Id::random().to_db_text(), self.owner.id.to_uppercase(), Timestamp::now().to_db_text()],
        )
        .unwrap();
        db.execute("UPDATE \"UserSessions\" SET \"MfaCompletedAt\" = NULL", []).unwrap();
    }

    fn fresh(&self) {
        self.server.database().execute("UPDATE \"UserSessions\" SET \"MfaCompletedAt\" = ?1", [Timestamp::now()]).unwrap();
    }

    /// A connection of maya's that follows `server`, quiet.
    async fn hub(&self, server: &str) -> HubClient {
        let mut hub = HubClient::connect_to(self.server.address(), &format!("?serverId={server}"), &cookie(&self.maya)).await;
        hub.quiet_for(Duration::from_millis(400)).await;
        hub
    }
}

/// The servers a connection was told the commands of changed in, within `wait`.
async fn told(hub: &mut HubClient, wait: u64) -> Vec<String> {
    hub.quiet_for(Duration::from_millis(wait))
        .await
        .into_iter()
        .filter(|record| record["name"] == "ChannelCommandsChanged")
        .map(|record| record["data"]["serverId"].as_str().unwrap().to_string())
        .collect()
}

fn problem_code(response: &Response) -> String {
    response.json::<Value>()["code"].as_str().unwrap_or("").to_string()
}

#[tokio::test]
async fn the_contracts_example_is_admitted_listed_and_its_token_answered_once() {
    let scene = Scene::new().await;

    let response = scene.admit_as_owner(EXAMPLE).await;

    assert_eq!(response.status, 201, "{}", response.text());
    assert_eq!(response.header("cache-control"), Some("no-store"));
    let answer = response.json::<Value>();
    let (id, token) = (answer["bot"]["id"].as_str().unwrap().to_string(), answer["token"].as_str().unwrap().to_string());
    assert_eq!(response.header("location"), Some(format!("/api/cockpit/bots/{id}").as_str()));
    assert!(token.len() >= 43, "32 random bytes: {token}");
    let bot = &answer["bot"];
    assert_eq!(bot["slug"], "dice");
    assert_eq!((bot["name"].as_str(), bot["version"].as_str()), (Some("Dice"), Some("1.0.0")));
    assert_eq!(bot["description"], "Roll dice in a selected channel.");
    assert_eq!(bot["author"], json!({ "name": "Dice Club", "url": OPERATOR_URL }));
    assert_eq!(bot["operator"], json!({ "name": "Dice Club", "url": OPERATOR_URL }));
    assert_eq!((bot["enabled"].as_bool(), bot["paired"].as_bool()), (Some(true), Some(false)));
    assert_eq!((bot["online"].as_bool(), bot["answering"].as_bool(), bot["installations"].as_i64()), (Some(false), Some(true), Some(0)));
    assert_eq!(
        bot["commands"],
        json!([{ "name": "rzut", "description": "Roll dice, for example 2d6.", "options": [
            { "name": "dice", "description": "Dice expression", "type": "string", "required": true } ] }])
    );

    // The list has it, with its commands and no credential, and so does
    // nothing else that answers.
    let listing = scene.owner_call(Method::GET, "/api/cockpit/bots", None).await;
    let bots = listing.json::<Value>()["bots"].as_array().unwrap().clone();
    assert_eq!(bots.len(), 1);
    assert_eq!(bots[0], *bot);
    assert!(!listing.text().contains(&token));
    assert!(bots[0].get("token").is_none() && bots[0].get("credentialHash").is_none());
    let review = scene.owner_call(Method::POST, "/api/cockpit/bots/review", Some(json!({ "manifest": EXAMPLE }))).await;
    assert!(!review.text().contains(&token));

    // Only its hash is kept.
    assert_eq!(scene.stored_hash(&id), Some(tokens::hash(&token)));
    assert_eq!(scene.count("SELECT COUNT(*) FROM \"BotRevisions\""), 1);
    let stored: String = scene.server.database().query_row("SELECT \"Manifest\" FROM \"BotRevisions\"", [], |row| row.get(0)).unwrap();
    assert_eq!(stored, EXAMPLE, "the bytes that were submitted");
    let digest: String = scene.server.database().query_row("SELECT \"Digest\" FROM \"BotRevisions\"", [], |row| row.get(0)).unwrap();
    assert_eq!(digest, manifest::digest(EXAMPLE.as_bytes()));
}

#[tokio::test]
async fn a_manifest_with_a_fault_is_refused_by_admit_and_review_and_the_fault_is_named() {
    let scene = Scene::new().await;
    let base = dice("1.0.0", |_| {});
    let cases = [
        ("a duplicate key", base.replace("\"id\":\"dice\"", "\"id\":\"dice\",\"id\":\"dice\""), "duplicate field `id`"),
        ("an unknown field", dice("1.0.0", |v| v["extra"] = 1.into()), "unknown field `extra`"),
        ("a name of 65 bytes", dice("1.0.0", |v| v["name"] = "n".repeat(65).into()), "name: must be at most 64 UTF-8 bytes"),
        ("a version that is not SemVer", dice("1.0", |_| {}), "version: must be a SemVer version"),
        ("text that is not JSON", "[]".to_string(), "not a bot manifest"),
    ];
    for (label, text, fault) in cases {
        let admit = scene.admit_as_owner(&text).await;
        assert_eq!(admit.status, 400, "{label}: {}", admit.text());
        let named = admit.json::<Value>()["errors"]["manifest"][0].as_str().unwrap().to_string();
        assert!(named.contains(fault), "{label}: {named}");
        let review = scene.owner_call(Method::POST, "/api/cockpit/bots/review", Some(json!({ "manifest": text }))).await;
        assert_eq!(review.status, 400, "{label}: {}", review.text());
        assert!(review.text().contains(fault), "{label}: {}", review.text());
    }
    // A manifest that is not text is not read as one.
    let wrong = scene.owner_call(Method::POST, "/api/cockpit/bots", Some(json!({ "manifest": { "id": "dice" }, "operator": operator() }))).await;
    assert_eq!(wrong.status, 400);
    assert_eq!(scene.count("SELECT COUNT(*) FROM \"BotApps\""), 0);
    assert_eq!(scene.count("SELECT COUNT(*) FROM \"BotRevisions\""), 0);
}

#[tokio::test]
async fn an_update_with_an_approved_version_under_another_digest_a_lower_version_or_another_bots_id_is_refused() {
    let scene = Scene::new().await;
    let (id, _) = scene.admitted(&dice("1.0.0", |_| {})).await;
    assert_eq!(scene.update(&id, &dice("1.1.0", |v| v["description"] = "Second.".into())).await.status, 200);

    // The approved version again, with other bytes.
    let other = scene.update(&id, &dice("1.1.0", |v| v["description"] = "Changed in place.".into())).await;
    assert_eq!((other.status.as_u16(), problem_code(&other)), (409, "bot-digest-mismatch".to_string()), "{}", other.text());
    // The first version, with other bytes: it was approved under another digest.
    let first = scene.update(&id, &dice("1.0.0", |v| v["description"] = "Changed in place.".into())).await;
    assert_eq!((first.status.as_u16(), problem_code(&first)), (409, "bot-digest-mismatch".to_string()));
    // A lower version nobody approved, and the same bytes as the first
    // version, which ranks below the approved one.
    let lower = scene.update(&id, &dice("1.0.5", |_| {})).await;
    assert_eq!((lower.status.as_u16(), problem_code(&lower)), (409, "bot-version-not-higher".to_string()), "{}", lower.text());
    let back = scene.update(&id, &dice("1.0.0", |_| {})).await;
    assert_eq!((back.status.as_u16(), problem_code(&back)), (409, "bot-version-not-higher".to_string()));
    // A version that only differs in its build metadata does not rank higher.
    let metadata = scene.update(&id, &dice("1.1.0+b2", |_| {})).await;
    assert_eq!((metadata.status.as_u16(), problem_code(&metadata)), (409, "bot-version-not-higher".to_string()));
    // Another bot's manifest.
    let foreign = scene.update(&id, &dice("2.0.0", |v| v["id"] = "other".into())).await;
    assert_eq!((foreign.status.as_u16(), problem_code(&foreign)), (409, "bot-slug-mismatch".to_string()));
    // A fault of the manifest is named, as at admission.
    let fault = scene.update(&id, &dice("2.0.0", |v| v["extra"] = 1.into())).await;
    assert_eq!(fault.status, 400);
    assert!(fault.text().contains("unknown field `extra`"), "{}", fault.text());
    // No such bot.
    let unknown = scene.update(UNKNOWN, &dice("2.0.0", |_| {})).await;
    assert_eq!(unknown.status, 404);

    assert_eq!(scene.listed().await[0]["version"], "1.1.0");
    assert_eq!(scene.count("SELECT COUNT(*) FROM \"BotRevisions\""), 2);
}

#[tokio::test]
async fn identical_bytes_are_idempotent_for_admit_and_for_an_update_and_other_bytes_for_a_known_slug_go_to_the_update_route() {
    let scene = Scene::new().await;
    let text = dice("1.0.0", |_| {});
    let (id, token) = scene.admitted(&text).await;
    let hash = scene.stored_hash(&id);
    let lines = scene.bot_audit().len();

    let again = scene.admit_as_owner(&text).await;

    assert_eq!(again.status, 200, "{}", again.text());
    let answer = again.json::<Value>();
    assert_eq!(answer["bot"]["id"], json!(id));
    assert!(answer["token"].is_null());
    assert!(!again.text().contains(&token));
    assert_eq!(scene.count("SELECT COUNT(*) FROM \"BotApps\""), 1);
    assert_eq!(scene.stored_hash(&id), hash, "no new credential");
    assert_eq!(scene.bot_audit().len(), lines, "nothing was done, nothing is recorded");

    let changed = scene.admit_as_owner(&dice("1.0.1", |_| {})).await;
    assert_eq!((changed.status.as_u16(), problem_code(&changed)), (409, "bot-exists".to_string()), "{}", changed.text());
    let reworded = scene.admit_as_owner(&dice("1.0.0", |v| v["description"] = "Other.".into())).await;
    assert_eq!((reworded.status.as_u16(), problem_code(&reworded)), (409, "bot-exists".to_string()));

    // The update route: the same bytes twice is one approval.
    let next = dice("1.1.0", |v| v["description"] = "Second.".into());
    let first = scene.update(&id, &next).await;
    assert_eq!(first.status, 200, "{}", first.text());
    let lines = scene.bot_audit().len();
    let second = scene.update(&id, &next).await;
    assert_eq!(second.status, 200, "{}", second.text());
    let answer = second.json::<Value>();
    assert_eq!((answer["moved"].as_i64(), answer["pinned"].as_i64()), (Some(0), Some(0)));
    assert_eq!(answer["bot"]["version"], "1.1.0");
    assert_eq!(scene.count("SELECT COUNT(*) FROM \"BotRevisions\""), 2);
    assert_eq!(scene.bot_audit().len(), lines);
}

#[tokio::test]
async fn a_review_stores_nothing_and_reports_each_kind_of_difference_against_the_approved_revision() {
    let scene = Scene::new().await;
    let (id, _) = scene.admitted(&dice("1.0.0", |_| {})).await;
    let tables = |scene: &Scene| {
        (
            scene.count("SELECT COUNT(*) FROM \"BotApps\""),
            scene.count("SELECT COUNT(*) FROM \"BotRevisions\""),
            scene.count("SELECT COUNT(*) FROM \"ServerAuditEntries\""),
        )
    };
    let before = tables(&scene);
    let review = |text: String| scene.owner_call(Method::POST, "/api/cockpit/bots/review", Some(json!({ "manifest": text })));

    // A slug the catalog does not have.
    let fresh_text = dice("1.0.0", |v| v["id"] = "coin".into());
    let fresh = review(fresh_text.clone()).await;
    assert_eq!(fresh.status, 200, "{}", fresh.text());
    let answer = fresh.json::<Value>();
    assert!(answer["existing"].is_null());
    assert_eq!(answer["manifest"]["id"], "coin");
    assert_eq!(answer["manifest"]["commands"][0]["options"][0]["type"], "string");
    assert_eq!(answer["digest"], json!(manifest::digest(fresh_text.as_bytes())));

    type Patch = Box<dyn Fn(&mut Value)>;
    let cases: [(&str, Patch, &str, Value); 5] = [
        ("a new version alone", Box::new(|_| {}), "display", json!([])),
        (
            "a description",
            Box::new(|v| v["commands"][0]["description"] = "Roll.".into()),
            "display",
            json!([{ "what": "description", "command": "rzut", "option": null }]),
        ),
        (
            "a removed command",
            Box::new(|v| {
                v["commands"].as_array_mut().unwrap().pop();
            }),
            "removal",
            json!([{ "what": "command.removed", "command": "status", "option": null }]),
        ),
        (
            "an added option",
            Box::new(|v| {
                v["commands"][1]["options"] = json!([{ "name": "x", "description": "X", "type": "integer", "required": false }])
            }),
            "consent",
            json!([{ "what": "option.added", "command": "status", "option": "x" }]),
        ),
        (
            "a changed requiredness",
            Box::new(|v| v["commands"][0]["options"][0]["required"] = false.into()),
            "consent",
            json!([{ "what": "option.required", "command": "rzut", "option": "dice" }]),
        ),
    ];
    for (label, patch, kind, changes) in cases {
        let text = dice("1.1.0", |v| patch(v));
        let response = review(text).await;
        assert_eq!(response.status, 200, "{label}: {}", response.text());
        let existing = &response.json::<Value>()["existing"];
        assert_eq!((existing["id"].as_str(), existing["version"].as_str()), (Some(id.as_str()), Some("1.0.0")), "{label}");
        assert_eq!(existing["difference"]["kind"], kind, "{label}");
        assert_eq!(existing["difference"]["changes"], changes, "{label}");
    }
    assert_eq!(tables(&scene), before, "a review stores nothing");

    // The owner alone may look, and nobody else.
    for who in [&scene.member, &scene.maya] {
        let refused = scene.call(who, Method::POST, "/api/cockpit/bots/review", Some(json!({ "manifest": dice("1.0.0", |_| {}) }))).await;
        assert_eq!(refused.status, 403);
    }
}

#[tokio::test]
async fn an_update_moves_or_pins_each_installation_by_what_changed_since_its_own_revision() {
    let scene = Scene::new().await;
    let (id, _) = scene.admitted(&dice("1.0.0", |_| {})).await;
    let (orbit, _) = scene.install(&id, &scene.orbit, "1.0.0");
    let (crew, _) = scene.install(&id, &scene.crew, "1.0.0");
    assert_eq!(scene.listed().await[0]["installations"], 2);
    let moved = |response: &Response| {
        let answer = response.json::<Value>();
        (answer["moved"].as_i64().unwrap(), answer["pinned"].as_i64().unwrap())
    };

    // Text only: every installation moves.
    let display = scene.update(&id, &dice("1.0.1", |v| v["description"] = "Roll them.".into())).await;
    assert_eq!(display.status, 200, "{}", display.text());
    assert_eq!(moved(&display), (2, 0));
    assert_eq!((scene.pinned(orbit), scene.pinned(crew)), ("1.0.1".into(), "1.0.1".into()));

    // Only a command removed: every installation moves too.
    let removal = scene
        .update(&id, &dice("1.1.0", |v| {
            v["description"] = "Roll them.".into();
            v["commands"].as_array_mut().unwrap().pop();
        }))
        .await;
    assert_eq!(moved(&removal), (2, 0), "{}", removal.text());
    assert_eq!((scene.pinned(orbit), scene.pinned(crew)), ("1.1.0".into(), "1.1.0".into()));

    // An added option: nobody moves, and the answer says so.
    let consent = |version: &str, text: &str| {
        dice(version, |v| {
            v["description"] = text.into();
            v["commands"].as_array_mut().unwrap().pop();
            v["commands"][0]["options"].as_array_mut().unwrap().push(json!({ "name": "sides", "description": "Sides", "type": "integer", "required": false }));
        })
    };
    let added = scene.update(&id, &consent("1.2.0", "Roll them.")).await;
    assert_eq!(moved(&added), (0, 2), "{}", added.text());
    assert_eq!((scene.pinned(orbit), scene.pinned(crew)), ("1.1.0".into(), "1.1.0".into()));
    assert_eq!(added.json::<Value>()["bot"]["version"], "1.2.0");
    assert_eq!(added.json::<Value>()["bot"]["commands"][0]["options"].as_array().unwrap().len(), 2);

    // Orbit's owner accepted 1.2.0 (the installation routes will do that).
    // A text-only change moves the installation that is at 1.2.0 and leaves
    // the one that is behind, for which the whole difference since 1.1.0
    // still needs its owner.
    scene.server.database().execute("UPDATE \"BotInstallations\" SET \"Version\" = '1.2.0' WHERE \"Id\" = ?1", [orbit]).unwrap();
    let text = scene.update(&id, &consent("1.2.1", "Roll them all.")).await;
    assert_eq!(moved(&text), (1, 1), "{}", text.text());
    assert_eq!((scene.pinned(orbit), scene.pinned(crew)), ("1.2.1".into(), "1.1.0".into()));

    // The revision a pinned installation is at is kept, and so is every other.
    let kept = scene.rows("SELECT \"Version\" FROM \"BotRevisions\" ORDER BY \"ApprovedAt\", \"Version\"");
    let versions: Vec<&str> = kept.iter().map(|row| row[0].as_str()).collect();
    assert_eq!(versions, ["1.0.0", "1.0.1", "1.1.0", "1.2.0", "1.2.1"]);
    let stored: String = scene.server.database().query_row("SELECT \"Manifest\" FROM \"BotRevisions\" WHERE \"Version\" = '1.1.0'", [], |row| row.get(0)).unwrap();
    assert_eq!(manifest::parse(stored.as_bytes()).unwrap().commands.len(), 1);
    assert_eq!(scene.listed().await[0]["version"], "1.2.1");
}

#[tokio::test]
async fn an_approved_update_tells_the_members_of_each_server_that_has_an_installation() {
    let scene = Scene::new().await;
    let (id, _) = scene.admitted(&dice("1.0.0", |_| {})).await;
    scene.install(&id, &scene.orbit, "1.0.0");
    let mut orbit = scene.hub(&scene.orbit).await;
    let mut crew = scene.hub(&scene.crew).await;

    let option = dice("1.1.0", |v| {
        v["commands"][1]["options"] = json!([{ "name": "x", "description": "X", "type": "integer", "required": false }])
    });
    assert_eq!(scene.update(&id, &option).await.status, 200);
    assert_eq!(told(&mut orbit, 800).await, [scene.orbit.as_str()]);
    assert!(told(&mut crew, 200).await.is_empty(), "no installation there");

    // Saying it again approves nothing and tells nobody; a refusal neither.
    assert_eq!(scene.update(&id, &option).await.status, 200);
    assert_eq!(scene.update(&id, &dice("1.0.5", |_| {})).await.status, 409);
    assert!(told(&mut orbit, 400).await.is_empty());
}

#[tokio::test]
async fn an_operator_edit_rotates_the_credential_and_answers_the_new_token_once() {
    let scene = Scene::new().await;
    let (id, first) = scene.admitted(&dice("1.0.0", |_| {})).await;
    let (installation, _) = scene.install(&id, &scene.orbit, "1.0.0");
    let other = json!({ "name": "Dice Club", "url": "https://dice.example/new" });

    let edit = scene.patch(&id, json!({ "operator": other })).await;

    assert_eq!(edit.status, 200, "{}", edit.text());
    assert_eq!(edit.header("cache-control"), Some("no-store"));
    let answer = edit.json::<Value>();
    let second = answer["token"].as_str().unwrap().to_string();
    assert_ne!(second, first);
    assert_eq!(answer["bot"]["operator"], other);
    assert_eq!(answer["bot"]["installations"], 1);
    assert_eq!(scene.stored_hash(&id), Some(tokens::hash(&second)));
    assert_eq!(scene.count(&format!("SELECT COUNT(*) FROM \"BotApps\" WHERE \"CredentialHash\" = '{}'", tokens::hash(&first))), 0, "the old token is gone");
    // The installation keeps the operator its owner accepted: that it differs
    // from the app's is what makes it wait for the new one.
    let accepted = scene.rows(&format!("SELECT \"OperatorName\", \"OperatorUrl\" FROM \"BotInstallations\" WHERE \"Id\" = '{}'", installation.to_db_text()));
    assert_eq!(accepted, [["Dice Club".to_string(), OPERATOR_URL.to_string()]]);
    assert!(!scene.owner_call(Method::GET, "/api/cockpit/bots", None).await.text().contains(&second));

    // Saying what it already is changes nothing.
    let lines = scene.bot_audit().len();
    let same = scene.patch(&id, json!({ "operator": other })).await;
    assert_eq!(same.status, 200);
    assert!(same.json::<Value>()["token"].is_null());
    assert_eq!(scene.stored_hash(&id), Some(tokens::hash(&second)));
    assert_eq!(scene.bot_audit().len(), lines);

    // Editing back to the earlier operator is a change too, with a token of
    // its own that is neither of the first two.
    let back = scene.patch(&id, json!({ "operator": operator() })).await;
    let third = back.json::<Value>()["token"].as_str().unwrap().to_string();
    assert!(third != first && third != second);
    assert_eq!(scene.stored_hash(&id), Some(tokens::hash(&third)));
    for gone in [&first, &second] {
        assert_eq!(scene.count(&format!("SELECT COUNT(*) FROM \"BotApps\" WHERE \"CredentialHash\" = '{}'", tokens::hash(gone))), 0);
    }
    // A change of the name alone counts.
    let renamed = scene.patch(&id, json!({ "operator": { "name": "Dice Club e.V.", "url": OPERATOR_URL } })).await;
    assert!(renamed.json::<Value>()["token"].is_string());
    assert_eq!(scene.listed().await[0]["operator"]["name"], "Dice Club e.V.");
}

#[tokio::test]
async fn an_operator_is_checked_as_the_manifests_author_is_and_an_edit_names_something_to_change() {
    let scene = Scene::new().await;
    let (id, token) = scene.admitted(&dice("1.0.0", |_| {})).await;
    let bad = [
        ("operator.name", json!({ "name": "  ", "url": OPERATOR_URL })),
        ("operator.name", json!({ "name": "n".repeat(65), "url": OPERATOR_URL })),
        ("operator.name", json!({ "name": "Dice\u{7}Club", "url": OPERATOR_URL })),
        ("operator.url", json!({ "name": "Dice Club", "url": "http://dice.example" })),
        ("operator.url", json!({ "name": "Dice Club", "url": "https://Dice.example" })),
        ("operator.url", json!({ "name": "Dice Club", "url": "https://dice.example:8443" })),
        ("operator.url", json!({ "name": "Dice Club", "url": "https://dice.example/a b" })),
    ];
    for (field, operator) in bad {
        let edit = scene.patch(&id, json!({ "operator": operator })).await;
        assert_eq!(edit.status, 400, "{operator}: {}", edit.text());
        assert!(edit.json::<Value>()["errors"][field].is_array(), "{operator}: {}", edit.text());
        let admit = scene.owner_call(Method::POST, "/api/cockpit/bots", Some(json!({ "manifest": dice("1.0.0", |v| v["id"] = "coin".into()), "operator": operator }))).await;
        assert_eq!(admit.status, 400, "{operator}");
    }
    let empty = scene.patch(&id, json!({})).await;
    assert_eq!(empty.status, 400);
    let nothing = scene.owner_call(Method::PATCH, &format!("/api/cockpit/bots/{id}"), None).await;
    assert_eq!(nothing.status, 400);
    assert_eq!(scene.patch(UNKNOWN, json!({ "enabled": false })).await.status, 404);
    assert_eq!(scene.stored_hash(&id), Some(tokens::hash(&token)), "a refused edit rotates nothing");
    assert_eq!(scene.count("SELECT COUNT(*) FROM \"BotApps\""), 1);

    // 64 bytes of name is the most there is, and it is kept trimmed.
    let longest = scene.patch(&id, json!({ "operator": { "name": format!(" {} ", "n".repeat(64)), "url": OPERATOR_URL } })).await;
    assert_eq!(longest.status, 200, "{}", longest.text());
    assert_eq!(longest.json::<Value>()["bot"]["operator"]["name"], "n".repeat(64));
}

#[tokio::test]
async fn rotating_the_credential_answers_a_new_token_and_the_old_one_is_gone() {
    let scene = Scene::new().await;
    let (id, first) = scene.admitted(&dice("1.0.0", |_| {})).await;

    let rotated = scene.owner_call(Method::POST, &format!("/api/cockpit/bots/{id}/credential"), None).await;

    assert_eq!(rotated.status, 200, "{}", rotated.text());
    assert_eq!(rotated.header("cache-control"), Some("no-store"));
    let second = rotated.json::<Value>()["token"].as_str().unwrap().to_string();
    assert_ne!(second, first);
    assert_eq!(scene.stored_hash(&id), Some(tokens::hash(&second)));
    assert_eq!(scene.count(&format!("SELECT COUNT(*) FROM \"BotApps\" WHERE \"CredentialHash\" = '{}'", tokens::hash(&first))), 0);
    assert!(!scene.owner_call(Method::GET, "/api/cockpit/bots", None).await.text().contains(&second));
    let again = scene.owner_call(Method::POST, &format!("/api/cockpit/bots/{id}/credential"), None).await;
    assert_ne!(again.json::<Value>()["token"].as_str().unwrap(), second);
    assert_eq!(scene.owner_call(Method::POST, &format!("/api/cockpit/bots/{UNKNOWN}/credential"), None).await.status, 404);
}

#[tokio::test]
async fn a_bot_is_disabled_and_enabled_again_and_the_members_are_told_each_time() {
    let scene = Scene::new().await;
    let (id, token) = scene.admitted(&dice("1.0.0", |_| {})).await;
    scene.install(&id, &scene.orbit, "1.0.0");
    let mut hub = scene.hub(&scene.orbit).await;

    let off = scene.patch(&id, json!({ "enabled": false })).await;

    assert_eq!(off.status, 200, "{}", off.text());
    let answer = off.json::<Value>();
    assert_eq!(answer["bot"]["enabled"], false);
    assert!(answer["token"].is_null());
    assert_eq!(scene.count("SELECT \"IsEnabled\" FROM \"BotApps\""), 0);
    assert_eq!(scene.stored_hash(&id), Some(tokens::hash(&token)), "grants and credential stay");
    assert_eq!(scene.count("SELECT COUNT(*) FROM \"BotInstallations\""), 1);
    assert_eq!(told(&mut hub, 800).await, [scene.orbit.as_str()]);
    assert_eq!(scene.listed().await[0]["enabled"], false);

    // Disabling a disabled bot is nothing.
    let lines = scene.bot_audit().len();
    assert_eq!(scene.patch(&id, json!({ "enabled": false })).await.status, 200);
    assert_eq!(scene.bot_audit().len(), lines);
    assert!(told(&mut hub, 300).await.is_empty());

    let on = scene.patch(&id, json!({ "enabled": true })).await;
    assert_eq!(on.json::<Value>()["bot"]["enabled"], true);
    assert_eq!(scene.count("SELECT \"IsEnabled\" FROM \"BotApps\""), 1);
    assert_eq!(told(&mut hub, 800).await, [scene.orbit.as_str()]);
    assert_eq!(scene.stored_hash(&id), Some(tokens::hash(&token)));

    // An operator edit tells them as well, since it suspends the installations.
    let other = scene.patch(&id, json!({ "operator": { "name": "Someone Else", "url": OPERATOR_URL } })).await;
    assert_eq!(other.status, 200);
    assert_eq!(told(&mut hub, 800).await, [scene.orbit.as_str()]);
}

#[tokio::test]
async fn removing_a_bot_deletes_its_revisions_and_installations_and_retires_their_author_rows() {
    let scene = Scene::new().await;
    let (id, token) = scene.admitted(&dice("1.0.0", |_| {})).await;
    assert_eq!(scene.update(&id, &dice("1.1.0", |v| v["description"] = "Second.".into())).await.status, 200);
    let (_, spoke) = scene.install(&id, &scene.orbit, "1.1.0");
    let (_, quiet) = scene.install(&id, &scene.crew, "1.1.0");
    let db = scene.server.database();
    let general: Id = db
        .query_row("SELECT \"Id\" FROM \"Channels\" WHERE \"ServerId\" = ?1 AND \"Name\" = 'general'", [Id::parse(&scene.orbit).unwrap()], |row| row.get(0))
        .unwrap();
    post_integration(&db, &Messages::new(Language::English), Id::parse(&scene.orbit).unwrap(), spoke, general, "2d6 = 8", &Marker::bot(Id::parse(&scene.maya.id).unwrap(), "rzut"))
        .unwrap_or_else(|stop| panic!("not posted: {stop:?}"));
    let users = |author: Id| -> i64 { db.query_row("SELECT COUNT(*) FROM \"Users\" WHERE \"Id\" = ?1", [author], |row| row.get(0)).unwrap() };
    let mut orbit = scene.hub(&scene.orbit).await;
    let mut crew = scene.hub(&scene.crew).await;

    let removed = scene.owner_call(Method::DELETE, &format!("/api/cockpit/bots/{id}"), None).await;

    assert_eq!(removed.status, 204, "{}", removed.text());
    assert!(removed.body.is_empty());
    for table in ["BotApps", "BotRevisions", "BotInstallations", "BotInstallationChannels"] {
        assert_eq!(scene.count(&format!("SELECT COUNT(*) FROM \"{table}\"")), 0, "{table}");
    }
    assert_eq!(scene.count(&format!("SELECT COUNT(*) FROM \"BotApps\" WHERE \"CredentialHash\" = '{}'", tokens::hash(&token))), 0);
    assert_eq!(users(spoke), 1, "the row stays for the reply it authored");
    assert_eq!(users(quiet), 0, "the row that authored nothing goes");
    assert!(scene.listed().await.is_empty());
    assert_eq!(told(&mut orbit, 800).await, [scene.orbit.as_str()]);
    assert_eq!(told(&mut crew, 300).await, [scene.crew.as_str()]);

    let again = scene.owner_call(Method::DELETE, &format!("/api/cockpit/bots/{id}"), None).await;
    assert_eq!(again.status, 404);
    // The slug is free again.
    assert_eq!(scene.admit_as_owner(&dice("1.0.0", |_| {})).await.status, 201);
}

/// Every route that changes the catalog, as a method, a path and a body, for a
/// bot `id` that exists and a slug that does not.
fn changing(id: &str) -> Vec<(Method, String, Option<Value>)> {
    vec![
        (Method::POST, "/api/cockpit/bots".to_string(), Some(json!({ "manifest": dice("1.0.0", |v| v["id"] = "coin".into()), "operator": operator() }))),
        (Method::POST, format!("/api/cockpit/bots/{id}/revisions"), Some(json!({ "manifest": dice("1.1.0", |_| {}) }))),
        (Method::PATCH, format!("/api/cockpit/bots/{id}"), Some(json!({ "enabled": false }))),
        (Method::PATCH, format!("/api/cockpit/bots/{id}"), Some(json!({ "operator": { "name": "Other", "url": OPERATOR_URL } }))),
        (Method::POST, format!("/api/cockpit/bots/{id}/credential"), None),
        (Method::DELETE, format!("/api/cockpit/bots/{id}"), None),
    ]
}

#[tokio::test]
async fn every_changing_route_refuses_whoever_is_not_the_instance_owner_and_the_reads_do_too() {
    let scene = Scene::new().await;
    let (id, token) = scene.admitted(&dice("1.0.0", |_| {})).await;
    let anonymous = scene.server.client();
    let reads = [
        (Method::GET, "/api/cockpit/bots".to_string(), None),
        (Method::POST, "/api/cockpit/bots/review".to_string(), Some(json!({ "manifest": dice("1.0.0", |_| {}) }))),
    ];
    for (method, path, body) in changing(&id).into_iter().chain(reads) {
        for (who, person) in [("a member", &scene.member), ("the owner of other servers", &scene.maya)] {
            let refused = scene.call(person, method.clone(), &path, body.clone()).await;
            assert_eq!(refused.status, 403, "{who} {method} {path}");
        }
        let mut request = Request::new(method.clone(), &path);
        if let Some(body) = &body {
            request = request.json(body);
        }
        assert_eq!(anonymous.send(request).await.status, 401, "{method} {path}");
    }
    assert_eq!(scene.listed().await.len(), 1);
    assert_eq!(scene.listed().await[0]["version"], "1.0.0");
    assert_eq!(scene.listed().await[0]["enabled"], true);
    assert_eq!(scene.stored_hash(&id), Some(tokens::hash(&token)));
    assert_eq!(scene.bot_audit().len(), 1, "only the admission");
}

#[tokio::test]
async fn every_changing_route_asks_a_stale_session_for_the_second_step_and_the_two_reads_do_not() {
    let scene = Scene::new().await;
    let (id, token) = scene.admitted(&dice("1.0.0", |_| {})).await;
    scene.stale();

    for (method, path, body) in changing(&id) {
        let asked = scene.owner_call(method.clone(), &path, body).await;
        assert_eq!(asked.status, 403, "{method} {path}: {}", asked.text());
        assert_eq!(problem_code(&asked), "fresh-mfa-required", "{method} {path}");
    }
    assert_eq!(scene.listed().await.len(), 1, "the list needs no second step");
    let review = scene.owner_call(Method::POST, "/api/cockpit/bots/review", Some(json!({ "manifest": dice("1.1.0", |_| {}) }))).await;
    assert_eq!(review.status, 200, "{}", review.text());
    assert_eq!(scene.listed().await[0]["version"], "1.0.0");
    assert_eq!(scene.listed().await[0]["enabled"], true);
    assert_eq!(scene.stored_hash(&id), Some(tokens::hash(&token)));
    assert_eq!(scene.bot_audit().len(), 1);

    // A session that has just passed its second step may.
    scene.fresh();
    let done = scene.patch(&id, json!({ "enabled": false })).await;
    assert_eq!(done.status, 200, "{}", done.text());
}

#[tokio::test]
async fn each_change_leaves_an_operator_line_in_the_audit_of_the_instance_server_and_none_holds_a_token() {
    let scene = Scene::new().await;
    let (id, admitted) = scene.admitted(&dice("1.0.0", |_| {})).await;
    scene.install(&id, &scene.orbit, "1.0.0");
    let mut tokens_seen = vec![admitted];
    assert_eq!(scene.update(&id, &dice("1.1.0", |v| v["description"] = "Second.".into())).await.status, 200);
    let edit = scene.patch(&id, json!({ "operator": { "name": "Someone Else", "url": OPERATOR_URL } })).await;
    tokens_seen.push(edit.json::<Value>()["token"].as_str().unwrap().to_string());
    let rotated = scene.owner_call(Method::POST, &format!("/api/cockpit/bots/{id}/credential"), None).await;
    tokens_seen.push(rotated.json::<Value>()["token"].as_str().unwrap().to_string());
    assert_eq!(scene.patch(&id, json!({ "enabled": false })).await.status, 200);
    assert_eq!(scene.patch(&id, json!({ "enabled": true })).await.status, 200);
    assert_eq!(scene.owner_call(Method::DELETE, &format!("/api/cockpit/bots/{id}"), None).await.status, 204);

    let lines = scene.bot_audit();
    let sentences: Vec<&str> = lines.iter().map(|(_, sentence)| sentence.as_str()).collect();
    assert_eq!(lines.len(), 7, "{sentences:?}");
    assert!(lines.iter().all(|(action, _)| action == "operator"));
    let expected = [
        "admitted the bot Dice (dice), version 1.0.0",
        "approved version 1.1.0 of the bot Dice (dice): 1 installations moved, 0 left on an earlier version",
        "changed the operator of the bot Dice (dice) to Someone Else and generated a new credential",
        "generated a new credential for the bot Dice (dice)",
        "disabled the bot Dice (dice)",
        "enabled the bot Dice (dice)",
        "removed the bot Dice (dice) and its installations",
    ];
    for (sentence, expected) in sentences.iter().zip(expected) {
        assert!(sentence.ends_with(expected), "{sentence} should end with {expected}");
    }
    // They are in the audit of the instance's own server and in no other.
    let instance: String = scene
        .server
        .database()
        .query_row("SELECT \"Id\" FROM \"Servers\" ORDER BY \"CreatedAt\", \"Id\" LIMIT 1", [], |row| row.get(0))
        .unwrap();
    let elsewhere = scene.count(&format!("SELECT COUNT(*) FROM \"ServerAuditEntries\" WHERE \"Summary\" LIKE '%the bot %' AND \"ServerId\" <> '{instance}'"));
    assert_eq!(elsewhere, 0);
    // No line of any audit has a token, whole or in part.
    let everything = scene.rows("SELECT \"Summary\", COALESCE(\"ChangesJson\", ''), COALESCE(\"TargetName\", '') FROM \"ServerAuditEntries\"");
    let everything = everything.iter().flatten().cloned().collect::<Vec<_>>().join("\n");
    for token in &tokens_seen {
        assert!(!everything.contains(token.as_str()) && !everything.contains(&token[..12]));
    }
}

fn settings_body() -> Value {
    json!({
        "instanceName": "Orbit", "timeZone": "UTC", "mailingEnabled": false, "mailFromAddress": "",
        "inviteMailEnabled": true, "recoveryMailEnabled": true, "alertMailEnabled": false,
        "backupRetentionDays": 14, "logRetentionDays": 30, "orphanObjectRetentionDays": 1, "automaticCleanupEnabled": true
    })
}

#[tokio::test]
async fn the_revision_grace_reads_30_on_a_new_instance_and_is_saved_read_back_and_bounded() {
    let scene = Scene::new().await;
    let put = |days: Option<Value>| {
        let mut body = settings_body();
        if let Some(days) = days {
            body["botRevisionGraceDays"] = days;
        }
        scene.owner.client.send(Request::new(Method::PUT, "/api/cockpit/settings").json(&body))
    };
    let read = || async { scene.owner.client.get("/api/cockpit/settings").await.json::<Value>()["botRevisionGraceDays"].clone() };
    let stored = || scene.rows("SELECT \"BotRevisionGraceDays\" FROM \"OperationsSettings\"");

    assert_eq!(read().await, json!(30));

    let saved = put(Some(json!(90))).await;
    assert_eq!(saved.status, 200, "{}", saved.text());
    assert_eq!(saved.json::<Value>()["botRevisionGraceDays"], json!(90));
    assert_eq!(read().await, json!(90));
    assert_eq!(stored()[0][0], "90");

    // Left out or null, it stays as it is.
    assert_eq!(put(None).await.status, 200);
    assert_eq!(read().await, json!(90));
    assert_eq!(put(Some(json!(null))).await.status, 200);
    assert_eq!(read().await, json!(90));

    // A whole number of days from 1 to 365; anything else is refused and changes nothing.
    for days in [1, 365] {
        assert_eq!(put(Some(json!(days))).await.status, 200, "{days}");
        assert_eq!(read().await, json!(days));
    }
    for days in [json!(0), json!(-1), json!(366), json!(100000)] {
        let refused = put(Some(days.clone())).await;
        assert_eq!(refused.status, 400, "{days}: {}", refused.text());
        assert!(refused.json::<Value>()["errors"]["botRevisionGraceDays"].is_array(), "{days}");
    }
    for days in [json!(1.5), json!("30"), json!(true)] {
        assert_eq!(put(Some(days.clone())).await.status, 400, "{days}");
    }
    assert_eq!(read().await, json!(365));
}
