use super::*;
use std::collections::HashSet;
use stellarr_client::chat_ops::uploads::{Source, Waiting};
use stellarr_client::images::{Photo, PhotoResult, Want, Wants};
use stellarr_client::media::{Clip, Input, Kind, Source as Opened};
use stellarr_client::social::{Message as Private, Op, Page, View};
use stellarr_client::voice::clip;

fn waiting(path: &std::path::Path) -> Waiting {
    Source::Path(path.to_owned()).into()
}

async fn call(client: &Client, notify: &Notify, op: Op) -> View {
    assert!(client.command(Command::Social(op)));
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            notify.notified().await;
            while let Some(event) = client.try_recv() {
                match event {
                    // News, which come by themselves and answer nothing.
                    Event::Social(
                        View::Changed(..)
                        | View::Toggled(..)
                        | View::Switched(..)
                        | View::Sync(_)
                        | View::Newest(_)
                        | View::AccountChanged,
                    ) => continue,
                    Event::Social(view) => return view,
                    Event::Ended(e) => panic!("{e}"),
                    _ => {}
                }
            }
        }
    })
    .await
    .expect("social operation timed out")
}
/// The page of a conversation opened for writing.
#[track_caller]
fn unlocked(answer: View) -> Page {
    match answer {
        View::Unlocked(_, page) => page,
        other => panic!("not unlocked: {other:?}"),
    }
}

/// What `found` takes out of the first event it knows.
async fn next<T>(client: &Client, notify: &Notify, found: impl Fn(Event) -> Option<T>) -> T {
    let heard = async {
        loop {
            while let Some(event) = client.try_recv() {
                if let Some(found) = found(event) {
                    return found;
                }
            }
            notify.notified().await;
        }
    };
    let limit = Duration::from_secs(60);
    let heard = tokio::time::timeout(limit, heard).await;
    heard.expect("the event did not come")
}
/// A tenth of a second of sound that nothing else holds.
fn noise() -> Vec<u8> {
    let data: Vec<u8> = std::iter::repeat_with(new_message_id)
        .flat_map(String::into_bytes)
        .take(9600)
        .collect();
    let mut wav = b"RIFF\x00\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00".to_vec();
    wav.extend(48_000u32.to_le_bytes());
    wav.extend(96_000u32.to_le_bytes());
    wav.extend(b"\x02\x00\x10\x00data");
    wav.extend((data.len() as u32).to_le_bytes());
    wav.extend(data);
    let size = wav.len() as u32 - 8;
    wav[4..8].copy_from_slice(&size.to_le_bytes());
    wav
}
/// The files in the temporary folder.
fn temporary() -> HashSet<PathBuf> {
    let dir = std::fs::read_dir(std::env::temp_dir()).unwrap();
    dir.flatten().map(|entry| entry.path()).collect()
}
/// What a press of play on `file` gets.
async fn pressed(client: &Client, notify: &Notify, file: &stellarr_cache::Attachment) -> Opened {
    assert!(client.command(Command::Social(Op::Play(Box::new(file.clone())))));
    let came = next(client, notify, |e| match e {
        Event::Social(View::Media(came)) if came.attachment == file.id => came.result,
        _ => None,
    });
    came.await.expect("the file did not open")
}

/// A picture, a sound and a film to send in an encrypted message.
struct Files {
    paths: [PathBuf; 3],
    sound: Vec<u8>,
    film: Vec<u8>,
}
impl Files {
    fn new(dir: &std::path::Path) -> Self {
        let paths = ["sealed.png", "tone.wav", "film.webm"].map(|name| dir.join(name));
        image::RgbImage::new(8, 8).save(&paths[0]).unwrap();
        std::fs::write(&paths[1], noise()).unwrap();
        if clip::ffmpeg_available() {
            std::fs::rename(clip::synthetic(dir, 2).unwrap(), &paths[2]).unwrap();
        } else {
            std::fs::write(&paths[2], noise()).unwrap();
        }
        let [sound, film] = [1, 2].map(|n| std::fs::read(&paths[n]).unwrap());
        Self { paths, sound, film }
    }
    fn waiting(&self) -> Vec<Waiting> {
        self.paths.iter().map(|path| waiting(path)).collect()
    }
    /// `message` carries them: its row shows the picture and copies it,
    /// measures the sound and plays both others, all out of memory, as no
    /// new file holds the start of either. Without FFmpeg the film is opened
    /// and not played.
    async fn open(
        &self,
        client: &Client,
        notify: &Notify,
        wants: &(Wants, Wants),
        message: &Private,
    ) {
        let files: Vec<_> = message.private_files().collect();
        let [photo, sound, film] = &files[..] else {
            panic!("{files:?}")
        };
        let before = temporary();
        let photo = photo.preview_url.clone().unwrap();
        wants.0.set(vec![photo.clone()]);
        let still = next(client, notify, |e| match e {
            Event::Still(path, picture) if path == photo => Some(picture),
            _ => None,
        });
        assert_eq!(still.await.unwrap().frames[0].rgba.len(), 8 * 8 * 4);
        let copy = Photo {
            source: photo.clone(),
            want: Want::Copy,
        };
        assert!(client.command(Command::Photo(copy)));
        let copied = next(client, notify, |e| match e {
            Event::Photo(path, PhotoResult::Copy(frame)) if path == photo => Some(frame),
            _ => None,
        });
        assert_eq!(copied.await.rgba.len(), 8 * 8 * 4);
        wants.1.set(vec![sound.id.clone()]);
        let wave = next(client, notify, |e| match e {
            Event::Wave(file, wave) if file == sound.id => Some(wave),
            _ => None,
        });
        assert!((wave.await.unwrap().seconds - 0.1).abs() < 0.001);
        // As the scene does once it has them, so that they can be asked for
        // again.
        wants.0.set(vec![]);
        wants.1.set(vec![]);
        let Opened::Sound(bytes) = pressed(client, notify, sound).await else {
            panic!("the sound came as a film")
        };
        assert!(bytes[..] == self.sound[..]);
        let opened = pressed(client, notify, film).await;
        let Opened::Video(Input::Memory(bytes)) = &opened else {
            panic!("the film is not in memory")
        };
        assert!(bytes[..] == self.film[..]);
        if clip::ffmpeg_available() {
            let mut player = Clip::new(Kind::Video, None);
            assert!(player.toggle(None));
            player.arrived(Ok(opened), None);
            let shown = async {
                while player.picture.is_none() {
                    player.tick(None);
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            };
            let shown = tokio::time::timeout(Duration::from_secs(30), shown).await;
            shown.expect("the film showed no picture");
        }
        for path in temporary().difference(&before) {
            let held = std::fs::read(path).unwrap_or_default();
            for start in [&self.sound[..512], &self.film[..512]] {
                assert!(!held.windows(512).any(|w| w == start), "{path:?}");
            }
        }
    }
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires a local STELLARR_API_BIN and loopback sockets"]
async fn friends_and_messages() {
    exercise(false).await
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires Node 24+, STELLARR_API_BIN and loopback sockets"]
async fn encrypted_messages() {
    exercise(true).await
}

async fn exercise(encrypted: bool) {
    let (server, code) = server();
    let origin = &server.origin;
    let password = format!("Qa7!{}", new_message_id());
    let registration=http(origin,None).post(format!("{origin}/api/auth/register"))
        .json(&json!({"username":"owner","displayName":"Owner","email":"owner@example.test","password":password,"setupCode":code}))
        .send().await.unwrap().error_for_status().unwrap();
    let mut cookie: header::HeaderValue = registration
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|line| line.to_str().ok()?.split(';').next())
        .find(|pair| pair.starts_with("stellarr-dev-session="))
        .unwrap()
        .parse()
        .unwrap();
    cookie.set_sensitive(true);
    let owner = http(origin, Some(cookie));
    let invite = owner
        .post(format!("{origin}/api/admin/invites"))
        .json(&json!({}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let code = invite["url"].as_str().unwrap().rsplit('/').next().unwrap();
    let registered=http(origin,None).post(format!("{origin}/api/auth/register"))
        .json(&json!({"username":"guestuser","displayName":"Guest","email":"guest@example.test","password":password,"inviteCode":code}))
        .send().await.unwrap().error_for_status().unwrap();
    let mut cookie: header::HeaderValue = registered
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|line| line.to_str().ok()?.split(';').next())
        .find(|pair| pair.starts_with("stellarr-dev-session="))
        .unwrap()
        .parse()
        .unwrap();
    cookie.set_sensitive(true);
    let account = http(origin, Some(cookie));
    let guest = registered.json::<Value>().await.unwrap();
    let wake = Arc::new(Notify::new());
    let signal = wake.clone();
    let client = Client::start(
        Credentials {
            origin: origin.clone(),
            username: "guestuser".into(),
            password: password.clone(),
            server_id: None,
            cache_dir: None,
        },
        move || signal.notify_one(),
    )
    .unwrap();
    let asked = |e: Event| match e {
        Event::Wants(pictures, sounds, _) => Some((pictures, sounds)),
        _ => None,
    };
    let wants = next(&client, &wake, asked).await;
    let submit = |op| call(&client, &wake, op);
    use stellarr_client::social::Invite;
    for (name, expected) in [("guestuser", Invite::Own), ("nobody-here", Invite::Unknown)] {
        let View::Invited(_, answer, list) = submit(Op::Invite(name.into())).await else {
            panic!("invite answer")
        };
        assert_eq!(answer, expected);
        assert!(list.requests.is_empty());
    }
    let View::Invited(name, Invite::Sent, list) = submit(Op::Invite("@owner".into())).await else {
        panic!("invite")
    };
    assert_eq!(name, "@owner");
    let View::Invited(_, Invite::AlreadySent, _) = submit(Op::Invite("owner".into())).await else {
        panic!("repeated invite")
    };
    let request = &list.requests[0];
    assert_eq!(request.direction, "outgoing");
    assert!(
        request
            .sent_at
            .as_deref()
            .is_some_and(|at| at.parse::<jiff::Timestamp>().is_ok())
    );
    owner
        .post(format!(
            "{origin}/api/social/requests/{}/accept",
            request.id
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    // A remote acceptance must refresh the existing home without an explicit
    // refresh command or a switch to the new room.
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            wake.notified().await;
            while let Some(event) = client.try_recv() {
                if let Event::Social(View::Sync(list)) = event
                    && list.friends.iter().any(|f| f.user.id == request.user.id)
                {
                    return;
                }
            }
        }
    })
    .await
    .expect("friend acceptance notification");
    let View::Conversation(list, id, _) = submit(Op::Open(request.user.id.clone())).await else {
        panic!("open")
    };
    assert_eq!(list.friends.len(), 1);
    assert!(list.friends[0].since.is_some());
    assert!(
        matches!(submit(Op::Profile(request.user.id.clone(),None)).await, View::Profile(user,None,Some(facts)) if user==request.user.id && !facts.role.is_empty() && !facts.joined_at.is_empty())
    );
    let send = |peer: String| Op::Send {
        conversation: id.clone(),
        peer,
        text: "private text".into(),
        key: new_message_id(),
    };
    assert!(matches!(
        submit(send("wrong-peer".into())).await,
        View::Error(_)
    ));
    assert!(matches!(
        submit(send(request.user.id.clone())).await,
        View::Sent(_)
    ));
    let View::Conversation(_, _, history) = submit(Op::Read(id.clone(), None)).await else {
        panic!("read")
    };
    assert_eq!(history.messages.len(), 1);
    assert_eq!(history.messages[0].content, "private text");
    assert_eq!(history.messages[0].author.id, guest["id"]);
    if encrypted {
        use std::io::Write;
        use stellarr_client::social::Secret;
        let mut web = std::process::Command::new("node")
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../tools/e2ee-fixture.mjs"
            ))
            .arg("--interop")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("Node 24+");
        let mut input = web.stdin.take().unwrap();
        let mut output = BufReader::new(web.stdout.take().unwrap()).lines();
        let mut read =
            || serde_json::from_str::<Value>(&output.next().expect("web client").unwrap()).unwrap();
        let setup = read();
        let url = format!("{origin}/api/me/encryption/account-key");
        let setup_key = |client: &Http, body: &Value| client.post(&url).json(body).send();
        let guest_key = setup_key(&account, &setup["guest"])
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        let owner_key = setup_key(&owner, &setup["owner"])
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        let peer = &request.user.id;
        let base = format!("{origin}/api/social/conversations/{id}");
        // This session registers as one of the guest's encryption devices
        // once the account has keys, as the web's ensureDevice does, and an
        // epoch the web makes covers the devices the key directory lists.
        let mut devices = Vec::new();
        for _ in 0..150 {
            let keys = owner.get(format!("{base}/encryption/keys")).send().await;
            let keys: Value = keys
                .unwrap()
                .error_for_status()
                .unwrap()
                .json()
                .await
                .unwrap();
            let listed = keys["recipients"].as_array().unwrap().iter();
            devices = listed
                .filter(|r| r["kind"] == "device")
                .map(|r| r["keyId"].clone())
                .collect();
            if !devices.is_empty() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        assert_eq!(devices.len(), 1, "this session as the guest's device");
        writeln!(input,"{}",json!({"id":id,"guest":guest["id"],"owner":peer,"guestKey":guest_key["accountKey"]["keyId"],"ownerKey":owner_key["accountKey"]["keyId"],"devices":devices})).unwrap();
        let wire = read();
        {
            let client = &owner;
            let action = "request";
            client
                .post(format!("{base}/encryption/{action}"))
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
        }
        assert!(matches!(
            submit(Op::Enable(id.clone(), true)).await,
            View::Conversation(..)
        ));
        owner
            .post(format!("{base}/encryption/epochs"))
            .json(&wire["epoch"])
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let url = format!("{base}/messages");
        // The web sealed it under the id it is posted with.
        let post = |body: Value| owner.post(&url).json(&body).send();
        let posted = post(json!({"encrypted":wire["message"],"attachmentIds":[],"clientMessageId":wire["messageId"]})).await.unwrap();
        assert_eq!(posted.status(), 201);
        // The same bytes again under a new id: the server takes them, and
        // nobody reads them.
        let replay = new_message_id();
        post(json!({"encrypted":wire["message"],"attachmentIds":[],"clientMessageId":replay}))
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        // The first id again with other bytes: the server answers with what
        // it kept.
        let mut other = wire["message"].clone();
        other["iv"] = json!(data_encoding::BASE64.encode(&[1; 12]));
        let retried =
            post(json!({"encrypted":other,"attachmentIds":[],"clientMessageId":wire["messageId"]}))
                .await
                .unwrap();
        assert_eq!(retried.status(), 200);
        let retried: Value = retried.json().await.unwrap();
        assert_eq!(retried["encrypted"], wire["message"]);
        assert!(matches!(submit(send(peer.clone())).await, View::Error(_)));
        let fixture: Value = serde_json::from_str(include_str!("web-epoch.json")).unwrap();
        let code = Secret::new(fixture["code"].as_str().unwrap().to_string());
        let page = unlocked(submit(Op::Unlock(id.clone(), peer.clone(), code.clone())).await);
        assert!(
            page.messages
                .iter()
                .any(|m| m.decrypted && m.content == "Zażółć 🌌" && m.id == wire["messageId"])
        );
        let copy = page.messages.iter().find(|m| m.id == replay).unwrap();
        assert!(!copy.decrypted && copy.content.is_empty());
        let key = new_message_id();
        let sealed = || Op::Sealed {
            files: vec![],
            conversation: id.clone(),
            peer: peer.clone(),
            text: "Rust → web".into(),
            key: key.clone(),
        };
        assert!(matches!(submit(sealed()).await, View::Sent(_)));
        let history = owner
            .get(&url)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        let message = history["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == key)
            .unwrap();
        assert_eq!(message["content"], "");
        writeln!(
            input,
            "{}",
            json!({"id":message["id"],"encrypted":message["encrypted"]})
        )
        .unwrap();
        let View::Safety(safety) = submit(Op::Safety(id.clone())).await else {
            panic!("safety")
        };
        // Another device of the other person: the epoch the web made no
        // longer covers the keys, still reads, and the next send makes a
        // new one, as on the web.
        owner
            .post(format!("{origin}/api/me/encryption/devices"))
            .json(&json!({"algorithm":"x25519","publicKey":data_encoding::BASE64.encode(&[8; 32]),"label":"Another browser"}))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let older = unlocked(submit(Op::Unlock(id.clone(), peer.clone(), code.clone())).await);
        assert!(
            older
                .messages
                .iter()
                .any(|m| m.decrypted && m.content == "Zażółć 🌌")
        );
        let path = std::env::temp_dir().join(format!("stellarr-{}.txt", new_message_id()));
        std::fs::write(&path, b"opaque transfer").unwrap();
        let photo = server.dir.join("encrypted.png");
        image::RgbImage::new(8, 8).save(&photo).unwrap();
        // A queued cancellation takes precedence over posting the message.
        assert!(client.command(Command::Social(Op::Sealed {
            files: vec![waiting(&path), waiting(&photo)],
            conversation: id.clone(),
            peer: peer.clone(),
            text: "cancelled".into(),
            key: new_message_id(),
        })));
        assert!(matches!(
            submit(Op::CancelTransfer).await,
            View::Error("Transfer przerwany.")
        ));
        let reply = submit(Op::Sealed {
            files: vec![waiting(&path), waiting(&photo)],
            conversation: id.clone(),
            peer: peer.clone(),
            text: "rotated".into(),
            key: new_message_id(),
        })
        .await;
        std::fs::remove_file(&path).unwrap();
        let View::Sent(reply) = reply else {
            panic!("rotated send: {reply:?}")
        };
        assert_eq!(reply.attachments.len(), 2);
        assert!(reply.attachments[0].get("key").is_none());
        let (name, preview) = reply.private_previews().next().unwrap();
        assert_eq!(name, "encrypted.png");
        let View::Preview(room, file, decoded) = submit(preview.clone()).await else {
            panic!("preview failed")
        };
        assert_eq!(room, id);
        assert_eq!(file, reply.attachments[1]["id"]);
        assert_eq!(decoded.frames[0].rgba.len(), 8 * 8 * 4);
        let made = Files::new(&server.dir);
        let files = submit(Op::Sealed {
            files: made.waiting(),
            conversation: id.clone(),
            peer: peer.clone(),
            text: String::new(),
            key: new_message_id(),
        });
        let View::Sent(files) = files.await else {
            panic!("the files were not sent")
        };
        made.open(&client, &wake, &wants, &files).await;
        let file_id = reply.attachments[0]["id"].as_str().unwrap();
        let bytes = owner
            .get(format!("{origin}/assets/{file_id}"))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .bytes()
            .await
            .unwrap();
        assert_eq!(bytes.len(), 15 + 16);
        let keys = owner
            .get(format!("{base}/encryption/keys"))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        writeln!(
            input,
            "{}",
            json!({"epoch":keys["currentEpoch"],"safety":safety,"reply":{"id":reply.id,"encrypted":reply.encrypted},"file":data_encoding::BASE64.encode(&bytes)})
        )
        .unwrap();
        drop(input);
        assert!(web.wait().unwrap().success());
        owner
            .post(format!("{base}/encryption/disable"))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        // The client hears the switch before it is asked to send. A send
        // that comes first finds encryption off itself and answers with the
        // changed conversation, as the app takes it (epoch_tests,
        // encryption_switched_off_meanwhile_is_said_as_on_the_web), and
        // `call` passes that over as a key event.
        tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                wake.notified().await;
                while let Some(event) = client.try_recv() {
                    if let Event::Social(View::Toggled(changed, None)) = event
                        && changed == id
                    {
                        return;
                    }
                }
            }
        })
        .await
        .expect("encryption switched off");
        assert!(matches!(submit(sealed()).await, View::Error(_)));
        assert!(matches!(submit(preview.clone()).await, View::Error(_)));
        // A newly authorized history reader may open an old image, but
        // refreshing the transcript must revoke that capability again.
        assert!(matches!(
            submit(Op::History(id.clone(), peer.clone(), code)).await,
            View::History(..)
        ));
        assert!(matches!(submit(preview.clone()).await, View::Preview(..)));
        assert!(matches!(
            submit(Op::Read(id.clone(), None)).await,
            View::Conversation(..)
        ));
        assert!(matches!(submit(preview).await, View::Error(_)));
        assert!(matches!(submit(send(peer.clone())).await, View::Error(_)));
    }
    if !encrypted {
        let photo = server.dir.join("dm.png");
        image::RgbImage::new(8, 8).save(&photo).unwrap();
        let send_photo = |peer: String| Op::SendFile {
            conversation: id.clone(),
            peer,
            text: "zdjęcie".into(),
            key: new_message_id(),
            files: vec![waiting(&photo), waiting(&photo)],
        };
        assert!(matches!(
            submit(send_photo("unexpected".into())).await,
            View::Error(_)
        ));
        let picture = submit(send_photo(request.user.id.clone())).await;
        let View::Sent(picture) = picture else {
            panic!("direct attachment failed: {picture:?}")
        };
        assert_eq!(picture.plain_files().count(), 2);
        let file = picture.plain_files().next().unwrap();
        assert_eq!(file.name, "dm.png");
        for source in [
            format!("/assets/{}", file.id),
            "https://invalid.invalid/unknown".into(),
            "/assets/../../api/me".into(),
        ] {
            assert!(client.command(Command::Photo(Photo {
                source: source.clone(),
                want: Want::Show
            })));
            let photo = tokio::time::timeout(Duration::from_secs(8), async {
                loop {
                    wake.notified().await;
                    while let Some(event) = client.try_recv() {
                        if let Event::Photo(path, result) = event {
                            assert_eq!(path, source);
                            return result;
                        }
                    }
                }
            })
            .await
            .unwrap();
            if source == format!("/assets/{}", file.id) {
                let PhotoResult::Loaded(image, _) = photo else {
                    panic!("DM gallery failed")
                };
                assert_eq!(image.frames[0].rgba.len(), 8 * 8 * 4);
            } else {
                assert!(matches!(photo, PhotoResult::Failed(Want::Show)));
            }
        }
        let preview = file.preview_url.as_deref().unwrap();
        assert!(
            owner
                .get(format!("{origin}{preview}"))
                .send()
                .await
                .unwrap()
                .error_for_status()
                .is_ok()
        );
        use stellarr_client::{
            chat_ops::{
                Op as Chat, ResultView,
                agenda::{Request, Scheduled, View as Agenda, account::Change, utc_after},
            },
            social::Plan,
        };
        let create = || {
            Op::Plan(
                id.clone(),
                request.user.id.clone(),
                Plan {
                    content: "później".into(),
                    at: utc_after(120),
                    files: vec![waiting(&photo), waiting(&photo)],
                },
            )
        };
        // What waits for the conversation is read and changed through the
        // author's one list, from the channel the session has open.
        let boot: Value = account
            .get(format!("{origin}/api/bootstrap"))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        let room = boot["channels"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["kind"] == "text")
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let (room, conversation, session, woken) = (&room, &id, &client, &wake);
        let agenda = move |request: Request| {
            assert!(session.command(Command::Chat(room.clone(), Chat::Agenda(request))));
            tokio::time::timeout(Duration::from_secs(10), async move {
                loop {
                    while let Some(event) = session.try_recv() {
                        match event {
                            Event::Chat(_, ResultView::Posting) => {}
                            Event::Chat(_, ResultView::Error(e)) => panic!("agenda {e}"),
                            Event::Chat(_, ResultView::Agenda(view)) => return view,
                            _ => {}
                        }
                    }
                    woken.notified().await;
                }
            })
        };
        let waiting = move || async move {
            let Agenda::AccountQueue(rows) = agenda(Request::AccountQueue).await.unwrap() else {
                panic!("the author's list")
            };
            rows.into_iter()
                .filter(|r| r.target.conversation_id.as_ref() == Some(conversation))
                .collect::<Vec<Scheduled>>()
        };
        let change = move |row: &Scheduled, change: Change| {
            let ask = agenda(Request::Manage(row.version(), change));
            async move {
                assert!(matches!(
                    ask.await.unwrap(),
                    Agenda::Changed(_, Request::AccountQueue)
                ));
            }
        };
        assert!(matches!(submit(Op::Emoji).await, View::Emoji(_)));
        assert!(matches!(submit(create()).await, View::Queued(_)));
        let rows = waiting().await;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].attachments.len(), 2);
        assert_eq!(rows[0].attachments[0].name, "dm.png");
        change(&rows[0], Change::Edit("zmiana".into())).await;
        let rows = waiting().await;
        assert_eq!(rows[0].content.as_deref(), Some("zmiana"));
        change(&rows[0], Change::Cancel).await;
        assert!(waiting().await.is_empty());
        assert!(matches!(submit(create()).await, View::Queued(_)));
        let rows = waiting().await;
        change(&rows[0], Change::Deliver).await;
        assert!(waiting().await.is_empty());
        let View::Prepared(Some(code)) = submit(Op::Prepare).await else {
            panic!("prepare")
        };
        assert_eq!(code.reveal().len(), 71);
        assert!(matches!(
            submit(Op::Setup(code.clone())).await,
            View::Prepared(None)
        ));
        let View::Replacement(new_code, ticket, false) = submit(Op::RenewBackup(code)).await else {
            panic!("prepare replacement")
        };
        let replacement = submit(Op::ReplaceBackup(
            ticket,
            stellarr_client::social::Secret::new(password.clone()),
        ))
        .await;
        assert!(
            matches!(replacement, View::BackupSaved),
            "replacement failed: {replacement:?}"
        );
        // Register another device before enabling encryption. Its next
        // recovery-code change emits only EncryptionAccountChanged.
        let signal = Arc::new(Notify::new());
        let notify = signal.clone();
        let second = Client::start(
            Credentials {
                origin: origin.clone(),
                username: "guestuser".into(),
                password: password.clone(),
                server_id: None,
                cache_dir: None,
            },
            move || notify.notify_one(),
        )
        .unwrap();
        let second_call = |op| call(&second, &signal, op);
        let renew = |code| {
            let password = password.clone();
            async move {
                let View::Replacement(code, ticket, false) =
                    second_call(Op::RenewBackup(code)).await
                else {
                    panic!("prepare second device")
                };
                assert!(matches!(
                    second_call(Op::ReplaceBackup(
                        ticket,
                        stellarr_client::social::Secret::new(password)
                    ))
                    .await,
                    View::BackupSaved
                ));
                code
            }
        };
        let code = renew(new_code).await;
        assert!(matches!(submit(Op::Prepare).await, View::Prepared(None)));
        assert!(matches!(
            submit(Op::Enable(id.clone(), false)).await,
            View::Conversation(..)
        ));
        // The request waits for the owner. Files, words and what is written
        // for later still go out as they are, as on the web.
        assert!(matches!(
            submit(send_photo(request.user.id.clone())).await,
            View::Sent(_)
        ));
        assert!(matches!(submit(create()).await, View::Queued(_)));
        let signal = Arc::new(Notify::new());
        let notify = signal.clone();
        let other = Client::start(
            Credentials {
                origin: origin.clone(),
                username: "owner".into(),
                password: password.clone(),
                server_id: None,
                cache_dir: None,
            },
            move || notify.notify_one(),
        )
        .unwrap();
        let owner_wants = next(&other, &signal, asked).await;
        let owner_call = |op| call(&other, &signal, op);
        let View::Prepared(Some(owner_code)) = owner_call(Op::Prepare).await else {
            panic!("prepare owner")
        };
        assert!(matches!(
            owner_call(Op::Setup(owner_code.clone())).await,
            View::Prepared(None)
        ));
        assert!(matches!(
            owner_call(Op::Enable(id.clone(), true)).await,
            View::Conversation(..)
        ));
        let peer = request.user.id.clone();
        let View::Reviewed(pin, false) = submit(Op::Review(id.clone(), peer.clone(), None)).await
        else {
            panic!("review")
        };
        assert!(matches!(
            submit(Op::Review(id.clone(), peer.clone(), Some("wrong".into()))).await,
            View::Error(_)
        ));
        assert!(matches!(
            submit(Op::Review(id.clone(), peer.clone(), Some(pin.clone()))).await,
            View::Reviewed(_, true)
        ));
        unlocked(submit(Op::Unlock(id.clone(), peer.clone(), code.clone())).await);
        assert!(matches!(
            submit(Op::Sealed {
                conversation: id.clone(),
                peer: peer.clone(),
                text: "first epoch".into(),
                key: new_message_id(),
                files: vec![]
            })
            .await,
            View::Sent(_)
        ));
        // Codes said to differ: sends wait for a new confirmation, while
        // messages under the code confirmed before still open, read only.
        use stellarr_client::encryption::{CODE_CHANGED, Verification};
        let differ = submit(Op::Differ(peer.clone())).await;
        assert!(
            matches!(differ, View::Verification(ref p, Verification::Differs) if p == &peer),
            "{differ:?}"
        );
        let refused = submit(Op::Sealed {
            conversation: id.clone(),
            peer: peer.clone(),
            text: "refused".into(),
            key: new_message_id(),
            files: vec![],
        })
        .await;
        assert!(matches!(refused, View::Error(CODE_CHANGED)), "{refused:?}");
        let reopened = submit(Op::Unlock(id.clone(), peer.clone(), code.clone())).await;
        assert!(
            matches!(&reopened, View::History(_, page) if page.messages.iter().any(|m| m.decrypted && m.content == "first epoch")),
            "{reopened:?}"
        );
        assert!(matches!(
            submit(Op::Review(id.clone(), peer.clone(), Some(pin.clone()))).await,
            View::Reviewed(_, true)
        ));
        assert!(matches!(
            submit(Op::Verification(peer.clone())).await,
            View::Verification(_, Verification::Confirmed { code: ref kept, .. }) if kept == &pin
        ));
        unlocked(submit(Op::Unlock(id.clone(), peer.clone(), code.clone())).await);
        // The owner's rail reads the message with the key kept there, before
        // the conversation is opened.
        let newest = |e: &Event| matches!(e, Event::Social(View::Newest(m)) if m.channel_id == id && m.decrypted && m.content == "first epoch");
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                while let Some(event) = other.try_recv() {
                    if newest(&event) {
                        return;
                    }
                }
                signal.notified().await;
            }
        })
        .await
        .expect("the owner's rail did not read the newest message");
        let open = Op::Unlock(
            id.clone(),
            guest["id"].as_str().unwrap().into(),
            owner_code.clone(),
        );
        let page = unlocked(owner_call(open).await);
        assert!(
            page.messages
                .iter()
                .any(|m| m.decrypted && m.content == "first epoch")
        );
        let View::Safety(_) = submit(Op::Safety(id.clone())).await else {
            panic!("guest key lost early")
        };
        let code = renew(code).await;
        tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                while let Some(event) = client.try_recv() {
                    if matches!(event, Event::Social(View::Changed(ref conversation, _)) if conversation == &id) {
                        return;
                    }
                }
                wake.notified().await;
            }
        }).await.expect("guest missed remote backup replacement");
        assert!(matches!(
            submit(Op::Safety(id.clone())).await,
            View::Error(_)
        ));
        assert!(matches!(
            submit(send(request.user.id.clone())).await,
            View::Error(_)
        ));
        let open = Op::Unlock(id.clone(), request.user.id.clone(), code.clone());
        unlocked(submit(open).await);
        // Files both sides open again after the other's keys have changed.
        let made = Files::new(&server.dir);
        let files = submit(Op::Sealed {
            conversation: id.clone(),
            peer: request.user.id.clone(),
            text: String::new(),
            key: new_message_id(),
            files: made.waiting(),
        });
        let View::Sent(early) = files.await else {
            panic!("the files were not sent")
        };
        made.open(&client, &wake, &wants, &early).await;
        // The owner signs in on another device, so the current epoch no
        // longer covers every key. Nothing locks: the guest's next message
        // makes a new epoch for today's keys, as the web does, and the
        // owner's open conversation reads it without a new unlock.
        let keys_url = format!("{origin}/api/social/conversations/{id}/encryption/keys");
        let epoch_now = || async {
            owner
                .get(&keys_url)
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json::<Value>()
                .await
                .unwrap()["encryption"]["currentEpochId"]
                .clone()
        };
        let guest_id = guest["id"].as_str().unwrap().to_string();
        let covered = epoch_now().await;
        // Opening alone makes no epoch.
        let open = Op::Unlock(id.clone(), guest_id.clone(), owner_code.clone());
        unlocked(owner_call(open).await);
        assert_eq!(epoch_now().await, covered);
        owner
            .post(format!("{origin}/api/me/encryption/devices"))
            .json(&json!({"algorithm":"x25519","publicKey":data_encoding::BASE64.encode(&[9; 32]),"label":"Second browser"}))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        // Events until `found`, none of which may lock the conversation.
        async fn heard(client: &Client, notify: &Notify, id: &str, found: impl Fn(&Event) -> bool) {
            tokio::time::timeout(Duration::from_secs(10), async {
                loop {
                    while let Some(event) = client.try_recv() {
                        if let Event::Social(
                            View::Changed(conversation, _) | View::Toggled(conversation, _),
                        ) = &event
                        {
                            assert_ne!(conversation, id, "the conversation locked");
                        }
                        if found(&event) {
                            return;
                        }
                    }
                    notify.notified().await;
                }
            })
            .await
            .expect("the event did not come");
        }
        let line = |e: &Event| matches!(e, Event::Direct(m) if m.channel_id == id);
        heard(&client, &wake, &id, line).await;
        assert_eq!(epoch_now().await, covered);
        assert!(client.command(Command::Social(Op::Sealed {
            conversation: id.clone(),
            peer: request.user.id.clone(),
            text: "after a new device".into(),
            key: new_message_id(),
            files: vec![],
        })));
        let sent = |e: &Event| matches!(e, Event::Social(View::Sent(_)));
        heard(&client, &wake, &id, sent).await;
        assert_ne!(epoch_now().await, covered);
        let read = |text: &'static str| move |e: &Event| matches!(e, Event::Direct(m) if m.decrypted && m.content == text);
        heard(&other, &signal, &id, read("after a new device")).await;
        // The owner's own new epoch, made by the next send after another
        // device, reads on the guest's side as well.
        owner
            .post(format!("{origin}/api/me/encryption/devices"))
            .json(&json!({"algorithm":"x25519","publicKey":data_encoding::BASE64.encode(&[10; 32]),"label":"Third browser"}))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        assert!(matches!(
            owner_call(Op::Sealed {
                conversation: id.clone(),
                peer: guest_id.clone(),
                text: "from the owner".into(),
                key: new_message_id(),
                files: vec![],
            })
            .await,
            View::Sent(_)
        ));
        heard(&client, &wake, &id, read("from the owner")).await;
        // The files sent before open where they stood, and out of the
        // history on both sides.
        made.open(&client, &wake, &wants, &early).await;
        let again = |page: Page| page.messages.into_iter().find(|m| m.id == early.id);
        let open = Op::Unlock(id.clone(), request.user.id.clone(), code.clone());
        let kept = again(unlocked(submit(open).await)).unwrap();
        made.open(&client, &wake, &wants, &kept).await;
        let open = Op::Unlock(id.clone(), guest_id.clone(), owner_code.clone());
        let kept = again(unlocked(owner_call(open).await)).unwrap();
        made.open(&other, &signal, &owner_wants, &kept).await;
        // And so do those sealed for the new keys.
        let made = Files::new(&server.dir);
        let files = owner_call(Op::Sealed {
            conversation: id.clone(),
            peer: guest_id.clone(),
            text: String::new(),
            key: new_message_id(),
            files: made.waiting(),
        });
        let View::Sent(late) = files.await else {
            panic!("the files were not sent")
        };
        let late = next(&client, &wake, |e| match e {
            Event::Direct(m) if m.id == late.id && m.decrypted => Some(m),
            _ => None,
        });
        made.open(&client, &wake, &wants, &late.await).await;
        assert!(matches!(
            submit(Op::Safety(id.clone())).await,
            View::Safety(_)
        ));
        assert!(matches!(
            owner_call(Op::Safety(id.clone())).await,
            View::Safety(_)
        ));
        let peer = request.user.id.clone();
        let View::Conversation(mut before, _, _) = submit(Op::Read(id.clone(), None)).await else {
            panic!()
        };
        let encryption = before.conversations.remove(0).encryption;
        assert!(matches!(
            submit(Op::Disable(id.clone(), "wrong".into(), encryption.clone())).await,
            View::Error(_)
        ));
        assert!(matches!(
            submit(Op::Disable(id.clone(), peer.clone(), encryption)).await,
            View::Conversation(..)
        ));
        let history = submit(Op::History(id.clone(), peer.clone(), code)).await;
        assert!(
            matches!(&history,View::History(_,page) if page.messages.iter().any(|m|m.decrypted && m.content=="first epoch"))
        );
        assert!(matches!(submit(send(peer.clone())).await, View::Error(_)));
        assert!(matches!(
            submit(Op::Read(id.clone(), None)).await,
            View::Conversation(..)
        ));
        assert!(matches!(submit(send(peer.clone())).await, View::Sent(_)));
        assert!(matches!(
            owner_call(send(guest_id.clone())).await,
            View::Error(_)
        ));
        assert!(matches!(
            owner_call(Op::Disable(id.clone(), guest_id.clone(), None)).await,
            View::Conversation(..)
        ));
        assert!(matches!(owner_call(send(guest_id)).await, View::Sent(_)));
        let View::Conversation(mut pending, _, _) = submit(Op::Enable(id.clone(), false)).await
        else {
            panic!()
        };
        assert!(matches!(
            submit(Op::Disable(
                id.clone(),
                peer,
                pending.conversations.remove(0).encryption
            ))
            .await,
            View::Conversation(..)
        ));
    }
    assert!(matches!(submit(Op::Mark(id)).await, View::Marked(_)));
    let View::List(list) = submit(Op::Block(request.user.id.clone())).await else {
        panic!("block")
    };
    assert_eq!(list.blocked.len(), 1);
    assert!(matches!(
        submit(Op::Open(request.user.id.clone())).await,
        View::Error(_)
    ));
    let View::List(list) = submit(Op::Unblock(request.user.id.clone())).await else {
        panic!("unblock")
    };
    assert!(list.blocked.is_empty());
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable Testing API, sqlite3 and Node 24+ for web PIN migration"]
async fn migrate_web_pin() {
    use stellarr_client::social::Secret;
    let (mut server, code) = server();
    let origin = &server.origin;
    let password = format!("Qa7!{}", new_message_id());
    let registration=http(origin,None).post(format!("{origin}/api/auth/register"))
        .json(&json!({"username":"owner","displayName":"Owner","email":"owner@example.test","password":password,"setupCode":code}))
        .send().await.unwrap().error_for_status().unwrap();
    let mut cookie: header::HeaderValue = registration
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|line| line.to_str().ok()?.split(';').next())
        .find(|pair| pair.starts_with("stellarr-dev-session="))
        .unwrap()
        .parse()
        .unwrap();
    cookie.set_sensitive(true);
    let output = std::process::Command::new("node")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tools/e2ee-fixture.mjs"
        ))
        .arg("--legacy")
        .output()
        .unwrap();
    assert!(output.status.success());
    let fixture: Value = serde_json::from_slice(&output.stdout).unwrap();
    http(origin, Some(cookie))
        .post(format!("{origin}/api/me/encryption/account-key"))
        .json(&fixture["setup"])
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();

    // Recreate only this disposable server's pre-upgrade backup table.
    let mut child = server.child.take().unwrap();
    child.kill().unwrap();
    child.wait().unwrap();
    let hex = |field: &str| {
        data_encoding::HEXLOWER.encode(
            &data_encoding::BASE64
                .decode(fixture["legacy"][field].as_str().unwrap().as_bytes())
                .unwrap(),
        )
    };
    let sql=format!("DROP TABLE ProtectedAccountKeyBackups;
        CREATE TABLE AccountKeyBackups (UserId TEXT PRIMARY KEY, Salt BLOB, Iterations INTEGER, Verifier BLOB, Iv BLOB, Ciphertext BLOB, FailedAttempts INTEGER, UpdatedAt TEXT);
        DELETE FROM CodeRecoveryAccounts; PRAGMA user_version=1;
        INSERT INTO AccountKeyBackups SELECT UserId,x'{}',600000,x'{}',x'{}',x'{}',0,CreatedAt FROM AccountKeys;",hex("salt"),hex("verifier"),hex("iv"),hex("ciphertext"));
    assert!(
        std::process::Command::new("sqlite3")
            .arg(server.dir.join("db/stellarr.db"))
            .arg(sql)
            .status()
            .unwrap()
            .success()
    );
    launch(&mut server, &[], "127.0.0.1:0", false);
    let wake = Arc::new(Notify::new());
    let signal = wake.clone();
    let client = Client::start(
        Credentials {
            origin: server.origin.clone(),
            username: "owner".into(),
            password: password.clone(),
            server_id: None,
            cache_dir: None,
        },
        move || signal.notify_one(),
    )
    .unwrap();
    let submit = |op| call(&client, &wake, op);
    assert!(matches!(
        submit(Op::RenewBackup(Secret::new("04-6809".into()))).await,
        View::Error(_)
    ));
    let View::Replacement(new, ticket, true) =
        submit(Op::RenewBackup(Secret::new("046809".into()))).await
    else {
        panic!("legacy unlock")
    };
    let result = submit(Op::ReplaceBackup(ticket, Secret::new(password))).await;
    assert!(
        matches!(result, View::BackupSaved),
        "migration failed: {result:?}"
    );
    assert!(matches!(
        submit(Op::RenewBackup(new)).await,
        View::Replacement(_, _, false)
    ));
}

async fn settings(
    client: &Client,
    notify: &Notify,
    task: stellarr_client::encryption::Task,
) -> Result<stellarr_client::encryption::Report, &'static str> {
    use stellarr_client::encryption::Report;
    assert!(client.command(Command::Social(Op::Encryption(task))));
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            notify.notified().await;
            while let Some(event) = client.try_recv() {
                match event {
                    Event::Social(View::Encryption(Report::Error(error))) => return Err(error),
                    Event::Social(View::Encryption(report)) => return Ok(report),
                    Event::Ended(e) => panic!("{e}"),
                    _ => {}
                }
            }
        }
    })
    .await
    .expect("encryption settings timed out")
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires a local STELLARR_API_BIN and loopback sockets"]
async fn encryption_settings() {
    use stellarr_client::encryption::{Report, Status, Task};
    use stellarr_client::social::Secret;
    let (server, code) = server();
    let origin = &server.origin;
    let password = format!("Qa7!{}", new_message_id());
    let registration=http(origin,None).post(format!("{origin}/api/auth/register"))
        .json(&json!({"username":"owner","displayName":"Owner","email":"owner@example.test","password":password,"setupCode":code}))
        .send().await.unwrap().error_for_status().unwrap();
    let mut cookie: header::HeaderValue = registration
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|line| line.to_str().ok()?.split(';').next())
        .find(|pair| pair.starts_with("stellarr-dev-session="))
        .unwrap()
        .parse()
        .unwrap();
    cookie.set_sensitive(true);
    let other = http(origin, Some(cookie));
    let wake = Arc::new(Notify::new());
    let signal = wake.clone();
    let client = Client::start(
        Credentials {
            origin: origin.clone(),
            username: "owner".into(),
            password: password.clone(),
            server_id: None,
            cache_dir: None,
        },
        move || signal.notify_one(),
    )
    .unwrap();
    let run = |task| settings(&client, &wake, task);
    let status = |report: Report| -> Status {
        match report {
            Report::Status(status) => *status,
            other => panic!("expected a status: {other:?}"),
        }
    };

    let first = status(run(Task::Status).await.unwrap());
    assert!(!first.has_key && !first.unlocked);
    let Report::Code {
        code: first_code,
        ticket: None,
        ..
    } = run(Task::Prepare).await.unwrap()
    else {
        panic!("setup code")
    };
    let ready = status(run(Task::Setup(first_code)).await.unwrap());
    assert!(ready.has_key && ready.unlocked && ready.backup);

    // A replacement with the kept key registers this session's device.
    let Report::Code {
        code: second_code,
        ticket: Some(ticket),
        reset: false,
        // This account signs in with a password, which confirms the change.
        password: true,
        ..
    } = run(Task::Change(Secret::new(String::new()))).await.unwrap()
    else {
        panic!("replacement code")
    };
    let saved = status(
        run(Task::Replace(ticket, Secret::new(password.clone())))
            .await
            .unwrap(),
    );
    assert!(saved.unlocked);
    let devices = saved.devices.unwrap();
    assert!(
        devices
            .iter()
            .any(|d| d.current && d.label == "Stellarr Desktop")
    );

    // Removing another session's device signs that session out.
    let key = data_encoding::BASE64.encode(&[7; 32]);
    let registered: Value = other
        .post(format!("{origin}/api/me/encryption/devices"))
        .json(&json!({"algorithm":"x25519","publicKey":key,"label":"Other browser"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = registered["id"].as_str().unwrap().to_owned();
    let listed = status(run(Task::Status).await.unwrap()).devices.unwrap();
    assert!(listed.iter().any(|d| d.id == id && !d.current));
    let removed = status(run(Task::RemoveDevice(id.clone())).await.unwrap());
    assert!(!removed.devices.unwrap().iter().any(|d| d.id == id));
    let me = other.get(format!("{origin}/api/me")).send().await.unwrap();
    assert_eq!(me.status().as_u16(), 401);

    // Lost keys: a reset makes the new code the only one that opens the backup.
    let Report::Code {
        code: reset_code,
        ticket: Some(ticket),
        reset: true,
        password: true,
        ..
    } = run(Task::PrepareReset).await.unwrap()
    else {
        panic!("reset code")
    };
    assert!(
        run(Task::Reset(ticket, Secret::new("wrong".into())))
            .await
            .is_err()
    );
    let Report::Code {
        code: reset_code_again,
        ticket: Some(ticket),
        ..
    } = run(Task::PrepareReset).await.unwrap()
    else {
        panic!("reset code")
    };
    assert_ne!(reset_code, reset_code_again);
    let reset = status(
        run(Task::Reset(ticket, Secret::new(password.clone())))
            .await
            .unwrap(),
    );
    assert!(reset.has_key && reset.unlocked && reset.backup);
    let old = run(Task::Unlock(second_code)).await.unwrap();
    assert!(matches!(old, Report::WrongCode(9)), "{old:?}");
    // The dialogs read the attempts left and the backup kind before a try.
    assert!(client.command(Command::Social(Op::BackupState)));
    let backup = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            wake.notified().await;
            while let Some(event) = client.try_recv() {
                match event {
                    Event::Social(View::BackupState(backup)) => return backup,
                    Event::Social(View::Error(e)) | Event::Ended(e) => panic!("{e}"),
                    _ => {}
                }
            }
        }
    })
    .await
    .unwrap();
    assert!(!backup.legacy && backup.remaining == Some(9));
    let unlocked = status(run(Task::Unlock(reset_code_again)).await.unwrap());
    assert!(unlocked.unlocked);
}
