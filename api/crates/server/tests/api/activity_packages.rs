//! Installing an activity from a file the owner sends in parts, with no
//! repository behind it.
use std::io::Cursor;

use http::Method;
use serde_json::{Value, json};
use stellarr_archive::{EntryOptions, ZipWriter};

use crate::support::{Person, Request, Response, Server};
use crate::uploads::PNG;

const ORIGIN: &str = "https://chat.test";
const ACTIVITIES: &[(&str, &str)] = &[("STELLARR_ACTIVITY_ORIGIN", ORIGIN)];
const UPLOADS: &str = "/api/cockpit/activities/uploads";

/// A package as `stellarr pack` writes it, with `extra` in its manifest.
fn package(version: &str, extra: Value) -> Vec<u8> {
    let mut manifest = json!({"id":"board","name":"Board","version":version,"description":"A board",
        "protocol":1,"icon":"icon.png","launchModes":["voice","personal"]});
    for (key, value) in extra.as_object().unwrap() {
        manifest[key] = value.clone();
    }
    zip(&[
        ("icon.png", PNG),
        ("index.html", format!("<title>Board {version}</title>").as_bytes()),
        ("stellarr.json", manifest.to_string().as_bytes()),
    ])
}
fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in files {
        zip.add_bytes(name, EntryOptions::stored(), data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

async fn post(who: &Person, path: &str, body: Value) -> Response {
    let request = Request::new(Method::POST, path).header("Origin", ORIGIN);
    who.client.send(request.json(&body)).await
}
async fn begin(who: &Person, bytes: usize) -> Response {
    post(who, UPLOADS, json!({"bytes":bytes})).await
}
async fn part(who: &Person, upload: &str, offset: usize, bytes: &[u8]) -> Response {
    let request = Request::new(Method::PUT, &format!("{UPLOADS}/{upload}/{offset}"));
    who.client
        .send(request.bytes("application/octet-stream", bytes.to_vec()))
        .await
}
/// Sends a whole package in parts of 500 bytes; answers with the upload's path.
async fn sent(who: &Person, package: &[u8]) -> String {
    let begun = begin(who, package.len()).await;
    assert_eq!(begun.status, 200, "{}", begun.text());
    let begun = begun.json::<Value>();
    assert_eq!(begun["partBytes"], 8 * 1024 * 1024);
    let upload = begun["upload"].as_str().unwrap();
    for (index, bytes) in package.chunks(500).enumerate() {
        let taken = part(who, upload, index * 500, bytes).await;
        assert_eq!(taken.status, 200, "{}", taken.text());
        assert_eq!(taken.json::<Value>()["received"], index * 500 + bytes.len());
    }
    format!("{UPLOADS}/{upload}")
}
async fn library(who: &Person) -> Value {
    who.client.get("/api/cockpit/activities").await.json::<Value>()["activities"].clone()
}
/// Why the installer refused, in its own words.
#[track_caller]
fn refusal(response: &Response) -> String {
    assert_eq!(response.status, 400, "{}", response.text());
    response.json::<Value>()["errors"]["activity"][0]
        .as_str()
        .unwrap()
        .to_owned()
}
/// How many files wait in the staging folder.
fn waiting(server: &Server) -> usize {
    std::fs::read_dir(server.folder().join("incoming")).map_or(0, Iterator::count)
}

#[tokio::test]
async fn a_package_from_a_file_is_reviewed_installed_launched_and_updated_by_a_newer_one() {
    let server = Server::start_with(ACTIVITIES).await;
    let owner = server.found("owner").await;
    let first = package("1.0.0", json!({}));
    let upload = sent(&owner, &first).await;
    assert_eq!(waiting(&server), 1);

    let review = post(&owner, &format!("{upload}/review"), json!({})).await;
    assert_eq!(review.status, 200, "{}", review.text());
    let review = review.json::<Value>();
    assert_eq!(review["source"], "file");
    assert_eq!((&review["release"], &review["revision"]), (&Value::Null, &Value::Null));
    assert_eq!(review["update"], Value::Null);
    assert_eq!(review["bytes"], first.len());
    assert_eq!(review["manifest"]["version"], "1.0.0");
    assert!(review["artwork"]["icon"].as_str().unwrap().starts_with("data:image/png;base64,"));
    assert_eq!(library(&owner).await, json!([]), "a review installs nothing");

    // Only what was reviewed is installed.
    let install = format!("{upload}/install");
    let other = post(&owner, &install, json!({"digest":"0".repeat(64)})).await;
    assert!(refusal(&other).contains("Review it again"));
    let installed = post(&owner, &install, json!({"digest":review["digest"]})).await;
    assert_eq!(installed.status, 200, "{}", installed.text());
    assert_eq!(waiting(&server), 0, "an installed package leaves no file behind");
    assert_eq!(post(&owner, &install, json!({"digest":review["digest"]})).await.status, 404);

    let listed = library(&owner).await;
    let entry = &listed[0];
    assert_eq!(entry["source"], "file");
    assert_eq!((&entry["release"], &entry["revision"], &entry["check"]), (&Value::Null, &Value::Null, &Value::Null));
    assert_eq!(entry["enabled"], true);
    assert!(entry["installedAt"].is_string());
    let id = entry["install"].as_str().unwrap().to_owned();

    // It runs as any other, from its own files.
    let body = json!({"install":id,"device":"desktop"});
    let request = Request::new(Method::POST, "/api/activities/personal/launch")
        .header("Origin", ORIGIN)
        .header("X-Forwarded-Host", "chat.test")
        .header("X-Forwarded-Proto", "https");
    let launched = owner.client.send(request.json(&body)).await;
    assert_eq!(launched.status, 200, "{}", launched.text());
    let src = launched.json::<Value>()["src"].as_str().unwrap().to_owned();
    let page = server.anonymous().get(src.strip_prefix(ORIGIN).unwrap()).await;
    assert_eq!(page.text(), "<title>Board 1.0.0</title>");

    // There is no repository to look at.
    let check = post(&owner, &format!("/api/cockpit/activities/{id}/check"), json!({})).await;
    assert!(refusal(&check).contains("came from a file"));

    // The same version again changes nothing; a higher one is an update, whether or not it was asked for as one.
    let again = sent(&owner, &first).await;
    let refused = post(&owner, &format!("{again}/review"), json!({})).await;
    assert!(refusal(&refused).contains("needs a higher version"));
    let newer = sent(&owner, &package("1.1.0", json!({"permissions":["media.gifs"]}))).await;
    assert_eq!(waiting(&server), 1, "the next package takes the place of the last");
    for asked in [json!({}), json!({"update":id})] {
        let review = post(&owner, &format!("{newer}/review"), asked).await.json::<Value>();
        assert_eq!(review["update"], id, "{review}");
    }
    let review = post(&owner, &format!("{newer}/review"), json!({})).await.json::<Value>();
    let blind = post(&owner, &format!("{newer}/install"), json!({"digest":review["digest"]})).await;
    assert!(refusal(&blind).contains("Review it again"));
    let update = json!({"digest":review["digest"],"update":id});
    assert_eq!(post(&owner, &format!("{newer}/install"), update).await.status, 200);
    let listed = library(&owner).await;
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!((&listed[0]["install"], &listed[0]["manifest"]["version"]), (&json!(id), &json!("1.1.0")));

    // Another activity is no update of this one, but may be installed beside it.
    let chess = sent(&owner, &package("9.0.0", json!({"id":"chess","name":"Chess"}))).await;
    let refused = post(&owner, &format!("{chess}/review"), json!({"update":id})).await;
    assert_eq!(refusal(&refused), "This package is Chess (chess), not a version of Board (board).");
    let review = post(&owner, &format!("{chess}/review"), json!({})).await.json::<Value>();
    assert_eq!(review["update"], Value::Null);
}

/// Launches `install` solo and lists the activities, as the web client does.
async fn launched_and_listed(who: &Person, install: &str) -> (Value, Value) {
    let personal = |route: &str, body: Value| {
        let path = format!("/api/activities/personal/{route}");
        let request = Request::new(Method::POST, &path)
            .header("Origin", ORIGIN)
            .header("X-Forwarded-Host", "chat.test")
            .header("X-Forwarded-Proto", "https");
        who.client.send(request.json(&body))
    };
    let launched = personal("launch", json!({"install":install,"device":"desktop"})).await;
    assert_eq!(launched.status, 200, "{}", launched.text());
    let listed = personal("list", json!({"device":"desktop"})).await;
    assert_eq!(listed.status, 200, "{}", listed.text());
    (launched.json(), listed.json())
}

#[tokio::test]
async fn devices_keep_the_files_of_a_package_from_a_file_only_when_the_owner_says_so() {
    let server = Server::start_with(ACTIVITIES).await;
    let owner = server.found("owner").await;
    let upload = sent(&owner, &package("1.0.0", json!({}))).await;
    let review = post(&owner, &format!("{upload}/review"), json!({})).await.json::<Value>();
    let digest = &review["digest"];
    let installed = post(&owner, &format!("{upload}/install"), json!({"digest":digest})).await;
    assert_eq!(installed.status, 200, "{}", installed.text());
    let entry = library(&owner).await[0].clone();
    let id = entry["install"].as_str().unwrap().to_owned();
    assert_eq!(entry["keepFiles"], false);

    let (launch, list) = launched_and_listed(&owner, &id).await;
    assert_eq!(launch["keepFiles"], false);
    assert_eq!(list["installed"], json!([]), "a device deletes what it kept");
    assert_eq!(list["activities"][0]["install"], id);

    // Switched on, a launch of the room that runs already hears of it.
    let manage = format!("/api/cockpit/activities/{id}/manage");
    assert_eq!(post(&owner, &manage, json!({"action":"keepFiles"})).await.status, 200);
    let (launch, list) = launched_and_listed(&owner, &id).await;
    assert_eq!(launch["keepFiles"], true);
    assert_eq!(list["installed"], json!([{"install":id,"digest":digest}]));

    // Switched off, it ends no session.
    assert_eq!(post(&owner, &manage, json!({"action":"dropFiles"})).await.status, 200);
    let open = json!({"install":id,"access":launch["access"],
        "action":{"op":"open","initialState":{},"frame":"05245c20-5a7a-4464-a422-595ff87e9e84"}});
    let request = Request::new(Method::POST, "/api/activities/personal/room")
        .header("Origin", ORIGIN)
        .header("X-Forwarded-Host", "chat.test")
        .header("X-Forwarded-Proto", "https");
    assert_eq!(owner.client.send(request.json(&open)).await.status, 200);

    // An update leaves the choice alone.
    let newer = sent(&owner, &package("1.1.0", json!({}))).await;
    let review = post(&owner, &format!("{newer}/review"), json!({})).await.json::<Value>();
    assert_eq!(post(&owner, &manage, json!({"action":"keepFiles"})).await.status, 200);
    let update = json!({"digest":review["digest"],"update":id});
    assert_eq!(post(&owner, &format!("{newer}/install"), update).await.status, 200);
    let entry = library(&owner).await[0].clone();
    assert_eq!((&entry["keepFiles"], &entry["enabled"]), (&json!(true), &json!(true)));
}

#[tokio::test]
async fn parts_may_come_again_but_leave_no_gap_and_no_more_than_was_announced() {
    let server = Server::start_with(ACTIVITIES).await;
    let owner = server.found("owner").await;
    let bytes = package("1.0.0", json!({}));
    let begun = begin(&owner, bytes.len()).await.json::<Value>();
    let upload = begun["upload"].as_str().unwrap();
    let path = format!("{UPLOADS}/{upload}");

    assert_eq!(part(&owner, upload, 100, &bytes[100..200]).await.status, 409, "a gap");
    assert_eq!(part(&owner, upload, 0, &bytes[..200]).await.status, 200);
    assert_eq!(part(&owner, upload, 0, &[]).await.status, 400, "an empty part");
    // The answer to a part was lost, so it comes again.
    let again = part(&owner, upload, 100, &bytes[100..200]).await;
    assert_eq!(again.json::<Value>()["received"], 200);
    let early = post(&owner, &format!("{path}/review"), json!({})).await;
    assert!(refusal(&early).contains("not arrived whole"));
    let mut long = bytes[200..].to_vec();
    long.push(0);
    assert_eq!(part(&owner, upload, 200, &long).await.status, 413);
    assert_eq!(part(&owner, upload, 200, &bytes[200..]).await.status, 200);
    assert_eq!(part(&owner, upload, bytes.len(), b"x").await.status, 409);
    assert_eq!(post(&owner, &format!("{path}/review"), json!({})).await.status, 200);

    // Given up, it is gone with its file.
    let gone = Request::new(Method::DELETE, &path);
    assert_eq!(owner.client.send(gone).await.status, 204);
    assert_eq!(waiting(&server), 0);
    assert_eq!(post(&owner, &format!("{path}/review"), json!({})).await.status, 404);
    assert_eq!(owner.client.send(Request::new(Method::DELETE, &path)).await.status, 404);

    assert_eq!(refusal(&begin(&owner, 0).await), "The file is empty.");
    assert_eq!(begin(&owner, 256 * 1024 * 1024 + 1).await.status, 413);
}

#[tokio::test]
async fn each_instance_advertises_and_enforces_its_limit_before_and_after_unpacking() {
    // All files fit separately, but their sum exceeds one MiB even though
    // the compressed archive fits easily.
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let compressed = EntryOptions::deflated(stellarr_archive::Level::Default);
    zip.add_bytes("index.html", compressed, &vec![b'a'; 600_000])
        .unwrap();
    zip.add_bytes("map.bin", compressed, &vec![0; 600_000])
        .unwrap();
    zip.add_bytes("icon.png", EntryOptions::stored(), PNG)
        .unwrap();
    zip.add_bytes("stellarr.json", EntryOptions::stored(),
        br#"{"id":"board","name":"Board","version":"1.0.0","description":"A board","protocol":1,"icon":"icon.png"}"#).unwrap();
    let data = zip.finish().unwrap().into_inner();
    assert!(data.len() < 1 << 20);
    for (mib, expected) in [(1_usize, 400), (512, 200)] {
        let server = Server::start_with(&[
            ("STELLARR_ACTIVITY_ORIGIN", ORIGIN),
            ("STELLARR_ACTIVITY_PACKAGE_LIMIT_MIB", &mib.to_string()),
        ])
        .await;
        let owner = server.found("owner").await;
        let library = owner
            .client
            .get("/api/cockpit/activities")
            .await
            .json::<Value>();
        let limit = mib << 20;
        assert_eq!(library["packageLimitBytes"], limit);
        assert_eq!(begin(&owner, limit).await.status, 200);
        assert_eq!(begin(&owner, limit + 1).await.status, 413);
        let upload = sent(&owner, &data).await;
        let review = post(&owner, &format!("{upload}/review"), json!({})).await;
        assert_eq!(review.status, expected, "{}", review.text());
        if expected == 400 {
            assert!(refusal(&review).contains("1 MiB unpacked"));
        }
    }
}

#[tokio::test]
async fn a_file_that_is_no_package_is_refused_with_the_reason() {
    let server = Server::start_with(ACTIVITIES).await;
    let owner = server.found("owner").await;
    let manifest = br#"{"id":"board","name":"Board","version":"1.0.0","description":"A board","protocol":1,"icon":"icon.png"}"#;
    let page = b"<title>Board</title>".as_slice();
    for (bytes, reason) in [
        (b"not a zip at all".to_vec(), "Invalid or oversized activity ZIP."),
        (zip(&[("index.html", page)]), "Missing stellarr.json at ZIP root."),
        (zip(&[("stellarr.json", manifest), ("icon.png", PNG)]), "must include index.html"),
        (zip(&[("dist/stellarr.json", manifest), ("dist/index.html", page)]), "Missing stellarr.json at ZIP root."),
        (zip(&[("stellarr.json", manifest), ("index.html", page), ("../out", page)]), "unsafe path"),
        (package("1.0", json!({})), "Invalid version"),
        (package("1.0.0", json!({"permissions":["media.everything"]})), "Unsupported permission"),
        (package("1.0.0", json!({"icon":"missing.png"})), "missing from the ZIP"),
    ] {
        let upload = sent(&owner, &bytes).await;
        let review = post(&owner, &format!("{upload}/review"), json!({})).await;
        let said = refusal(&review);
        assert!(said.contains(reason), "{said} / {reason}");
    }
    assert_eq!(library(&owner).await, json!([]));
}

#[tokio::test]
async fn only_an_owner_sends_a_package_and_only_its_sender_goes_on_with_it() {
    let server = Server::start_with(ACTIVITIES).await;
    let owner = server.found("owner").await;
    let member = server.register("member").await;
    let bytes = package("1.0.0", json!({}));
    let path = sent(&owner, &bytes).await;
    let upload = path.rsplit('/').next().unwrap();

    assert_eq!(begin(&member, bytes.len()).await.status, 403);
    assert_eq!(part(&member, upload, 0, &bytes).await.status, 403);
    for route in ["review", "install"] {
        let body = json!({"digest":"0".repeat(64)});
        assert_eq!(post(&member, &format!("{path}/{route}"), body).await.status, 403, "{route}");
    }
    let delete = || Request::new(Method::DELETE, &path);
    assert_eq!(member.client.send(delete()).await.status, 403);
    assert_eq!(server.client().send(delete()).await.status, 401);
    let unsigned = Request::new(Method::PUT, &format!("{path}/0")).bytes("application/octet-stream", bytes);
    assert_eq!(server.client().send(unsigned).await.status, 401);
    assert_eq!(post(&owner, &format!("{path}/review"), json!({})).await.status, 200);
}
