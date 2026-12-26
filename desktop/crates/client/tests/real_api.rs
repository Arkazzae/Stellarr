//! From desktop/ after building the repository API:
//! STELLARR_API_BIN="$PWD/../api/target/debug/stellarr-api" cargo test --release --locked -p stellarr-client --test real_api -- --ignored --nocapture
//! Uses only disposable loopback sessions. Never print server logs or cookies.
use reqwest::{Client as Http, header};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader},
    net::SocketAddr,
    path::PathBuf,
    process::{Child, Stdio},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
use stellarr_client::chat_ops::ThreadChange;
use stellarr_client::{Client, Command, Credentials, Event, Message, new_message_id};
use tokio::sync::Notify;

include!("support/server.rs");

fn http(origin: &str, cookie: Option<header::HeaderValue>) -> Http {
    let mut headers = header::HeaderMap::new();
    headers.insert(header::ORIGIN, origin.parse().unwrap());
    headers.insert("x-stellarr-client", "desktop-linux".parse().unwrap());
    headers.insert(
        "x-stellarr-client-version",
        env!("CARGO_PKG_VERSION").parse().unwrap(),
    );
    if let Some(cookie) = cookie {
        headers.insert(header::COOKIE, cookie);
    }
    Http::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .default_headers(headers)
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap()
}

struct Reader {
    client: Client,
    wake: Arc<Notify>,
    rows: Vec<Arc<Message>>,
    channel: String,
    older: bool,
}

impl Reader {
    async fn start(server: &Server, password: &str) -> Self {
        let reader = Self::connect(server, password).await;
        assert!(!reader.channel.is_empty());
        reader
    }

    async fn connect(server: &Server, password: &str) -> Self {
        let wake = Arc::new(Notify::new());
        let signal = wake.clone();
        let client = Client::start(
            Credentials {
                origin: server.origin.clone(),
                username: "owner".into(),
                password: password.into(),
                server_id: None,
                cache_dir: Some(server.dir.join("cache")),
            },
            move || signal.notify_one(),
        )
        .unwrap();
        let mut reader = Self {
            client,
            wake,
            rows: vec![],
            channel: String::new(),
            older: false,
        };
        reader
            .wait(|event, _| matches!(event, Event::Status("Live")))
            .await;
        reader
    }

    async fn wait(&mut self, mut done: impl FnMut(&Event, &Self) -> bool) {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                while let Some(event) = self.client.try_recv() {
                    match &event {
                        Event::Bootstrap {
                            channels,
                            me,
                            me_id,
                            members,
                            details,
                            servers,
                            server,
                            ..
                        } => {
                            assert!(
                                members
                                    .iter()
                                    .any(|m| m.id == *me_id && m.display_name == *me)
                            );
                            assert!(servers.iter().any(|s| s.id == server.id));
                            assert_eq!(channels.len(), details.len());
                            assert_eq!(me, "Owner");
                            self.channel =
                                channels.first().map(|c| c.id.clone()).unwrap_or_default();
                            self.rows.clear();
                            self.older = false;
                        }
                        Event::Snapshot {
                            channel_id,
                            messages,
                            has_older,
                            ..
                        } => {
                            assert_eq!(*channel_id, self.channel);
                            self.rows.clone_from(messages);
                            self.older = *has_older;
                        }
                        Event::Error(e) | Event::SendFailed(_, e) => panic!("client error: {e}"),
                        // This server is never older than the app it is
                        // tested with, whatever stands before it.
                        Event::ServerAge(age) => panic!("not an old server: {age:?}"),
                        _ => {}
                    }
                    if done(&event, self) {
                        return;
                    }
                    if let Event::Ended(e) = event {
                        panic!("client ended: {e}");
                    }
                }
                self.wake.notified().await;
            }
        })
        .await
        .expect("timed out waiting for desktop event");
    }

    async fn operation(
        &mut self,
        op: stellarr_client::chat_ops::Op,
        check: impl Fn(&stellarr_client::chat_ops::ResultView) -> bool,
    ) {
        use stellarr_client::chat_ops::ResultView;
        assert!(self.client.command(Command::Chat(self.channel.clone(), op)));
        self.wait(|event, r| match event {
            Event::Chat(_, ResultView::Posting) => false,
            Event::Chat(_, ResultView::Error(e)) => panic!("operation failed {e}"),
            Event::Chat(id, view) => {
                assert_eq!(id, &r.channel);
                assert!(check(view), "{view:?}");
                true
            }
            _ => false,
        })
        .await;
    }

    async fn appearance(&mut self, change: stellarr_client::chat_ops::appearance::Change) {
        let command = Command::Appearance(Box::new(change));
        assert!(self.client.command(command));
        self.wait(|event, _| match event {
            Event::Appearance(result) => {
                assert_eq!(*result, Ok(()));
                true
            }
            _ => false,
        })
        .await;
    }

    /// The channel's threads hold the one under `root`, answered so often.
    async fn threads(&mut self, root: &str, replies: u32) {
        let channel = self.channel.clone();
        assert!(self.client.command(Command::Threads(channel.clone())));
        self.wait(|event, _| match event {
            Event::Threads(id, rows) if *id == channel => rows
                .iter()
                .any(|t| t.root.id == root && t.reply_count == replies),
            _ => false,
        })
        .await;
    }

    fn count(&self, text: &str) -> usize {
        self.rows.iter().filter(|m| m.content == text).count()
    }
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires a local STELLARR_API_BIN and loopback sockets"]
async fn real_api() {
    // Exercise the real Downloads path without ever writing into a developer's
    // profile. Set HOME only in a dedicated child test, never process-wide.
    #[cfg(unix)]
    if std::env::var_os("STELLARR_TEST_HOME").is_none() {
        let home = std::env::temp_dir().join(format!("stellarr-home-{}", new_message_id()));
        fs::create_dir(&home).unwrap();
        let outcome = std::process::Command::new(std::env::current_exe().unwrap())
            .env("HOME", &home)
            // Downloads then fall back to the fresh home's own folder.
            .env_remove("XDG_DOWNLOAD_DIR")
            .env_remove("XDG_CONFIG_HOME")
            .env("STELLARR_TEST_HOME", &home)
            .args(["--exact", "real_api", "--ignored", "--nocapture"])
            .status();
        fs::remove_dir_all(home).unwrap();
        assert!(outcome.unwrap().success());
        return;
    }
    let (server, code) = server();
    let origin = &server.origin;
    let password = format!("Qa7!{}", new_message_id());
    let response=http(origin,None).post(format!("{origin}/api/auth/register"))
        .json(&json!({"username":"owner","displayName":"Owner","email":"owner@example.test","password":password,"setupCode":code}))
        .send().await.unwrap().error_for_status().unwrap();
    let mut cookie: header::HeaderValue = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|line| line.to_str().ok()?.split(';').next())
        .find(|pair| pair.starts_with("stellarr-dev-session="))
        .expect("registration session")
        .parse()
        .unwrap();
    cookie.set_sensitive(true);
    let writer = http(origin, Some(cookie));
    let bootstrap: Value = writer
        .get(format!("{origin}/api/bootstrap"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let channel = bootstrap["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "text")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    let url = format!("{origin}/api/channels/{channel}/messages");
    let post = |text: &str| {
        writer
            .post(&url)
            .json(&json!({"content":text,"clientMessageId":new_message_id()}))
    };
    // Older than the initial page, including the reply. A detached lookup
    // must not contaminate the channel snapshot or advance its cursor.
    let old: Value = post("old root")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let old_id = old["id"].as_str().unwrap();
    let old_reply:Value=writer.post(&url).json(&json!({"content":"old reply","replyToMessageId":old_id,"clientMessageId":new_message_id()})).send().await.unwrap().error_for_status().unwrap().json().await.unwrap();
    for i in 0..53 {
        post(&format!("seed {i}"))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .bytes()
            .await
            .unwrap();
    }
    let second: Value = writer
        .post(format!("{origin}/api/servers"))
        .json(&json!({"name":"Other"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let second = second["id"].as_str().unwrap();
    let mut reader = Reader::start(&server, &password).await;
    assert!(reader.older);
    assert_eq!(reader.count("seed 52"), 1);
    assert_eq!(reader.count("seed 0"), 0);
    use stellarr_client::chat_ops::{Op, ResultView};
    reader.threads(old_id, 1).await;
    let op = Op::Thread(old_id.into());
    assert!(
        reader
            .client
            .command(Command::Lookup(channel.into(), 32, Some(op)))
    );
    reader
        .wait(|event, _| match event {
            Event::Lookup(id, n, ResultView::Thread(root, rows)) => {
                assert_eq!((id.as_str(), *n), (channel, 32));
                assert_eq!(root, old_id);
                assert_eq!(rows.len(), 2);
                assert_eq!(rows[1].content, "old reply");
                true
            }
            Event::Lookup(_, _, view) => panic!("{view:?}"),
            _ => false,
        })
        .await;
    assert!(reader.older && reader.count("old reply") == 0);
    let reply_id = old_reply["id"].as_str().unwrap();
    reader
        .operation(Op::React(reply_id.into(), "👍".into(), true), |r| {
            matches!(r, ResultView::Done)
        })
        .await;
    reader.operation(Op::Thread(old_id.into()), |r| matches!(r,ResultView::Thread(_, rows) if rows[1].reactions.iter().any(|v| v.mine && v.emoji=="👍"))).await;
    assert_eq!(reader.count("old reply"), 0);
    writer
        .delete(format!("{origin}/api/messages/{reply_id}"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    reader.wait(|e,_|matches!(e,Event::ThreadChanged(id,ThreadChange::Removed(removed)) if id==channel&&removed==reply_id)).await;
    assert!(reader.client.command(Command::Older(channel.into())));
    reader.wait(|_, r| r.count("seed 0") == 1).await;

    let id = new_message_id();
    for _ in 0..2 {
        assert!(reader.client.command(Command::Send {
            channel_id: channel.into(),
            content: "retry".into(),
            client_message_id: id.clone()
        }));
        reader
            .wait(|event, _| matches!(event,Event::Sent(key) if key==&id))
            .await;
    }
    assert_eq!(reader.count("retry"), 1);
    use stellarr_client::{Compose, HEART};
    let parent = reader
        .rows
        .iter()
        .find(|r| r.content == "retry")
        .unwrap()
        .id
        .clone();
    assert!(reader.client.command(Command::Read(channel.into())));
    reader
        .wait(|event, _| matches!(event,Event::Read(id) if id==channel))
        .await;
    assert!(
        reader
            .client
            .command(Command::Like(channel.into(), parent.clone(), true))
    );
    reader
        .wait(|_, r| {
            r.rows.iter().any(|m| {
                m.id == parent
                    && m.reactions
                        .iter()
                        .any(|v| v.emoji == HEART && v.count == 1 && v.mine)
            })
        })
        .await;
    let compose = |mode, content: &str| Command::Compose {
        channel_id: channel.into(),
        mode,
        content: content.into(),
        client_message_id: new_message_id(),
        attachments: vec![],
    };
    assert!(
        reader
            .client
            .command(compose(Compose::Reply(parent.clone()), "response"))
    );
    reader
        .wait(|_, r| {
            r.rows.iter().any(|m| {
                m.content == "response"
                    && m.reply_to
                        .as_ref()
                        .is_some_and(|q| q.id == parent && q.preview == "retry")
            })
        })
        .await;
    reader
        .operation(
            Op::Thread(parent.clone()),
            |r| matches!(r,ResultView::Thread(id,rows) if id==&parent && rows.len()==2),
        )
        .await;
    reader.threads(&parent, 1).await;
    reader
        .operation(
            Op::Index {
                query: "retry".into(),
                kind: "all",
                cursor: None,
                limit: 50,
            },
            |r| matches!(r,ResultView::Rows(rows,_) if rows.iter().any(|m|m.id==parent)),
        )
        .await;
    reader
        .operation(Op::Pin(parent.clone(), true), |r| {
            matches!(r, ResultView::Done)
        })
        .await;
    reader
        .operation(
            Op::Pins,
            |r| matches!(r,ResultView::Rows(rows,_) if rows.iter().any(|m|m.id==parent)),
        )
        .await;
    // A read-only panel request must neither mutate the chat nor leak the
    // current channel's rows to an outdated target.
    for (token, target, op) in [
        (41, "previous-channel".into(), Op::Pins),
        (42, reader.channel.clone(), Op::Pin(parent.clone(), false)),
        (43, reader.channel.clone(), Op::Pins),
    ] {
        assert!(
            reader
                .client
                .command(Command::Lookup(target.clone(), token, Some(op)))
        );
        reader.wait(|event,_|match event {
            Event::Lookup(id,returned,view)=>{
                assert_eq!((*returned,id),(token,&target));
                if token==43 {assert!(matches!(view,ResultView::Rows(rows,_) if rows.iter().any(|m|m.id==parent)))}
                else {assert!(matches!(view,ResultView::Error(_)))}
                true
            }
            _=>false
        }).await;
    }
    reader
        .operation(Op::Pin(parent.clone(), false), |r| {
            matches!(r, ResultView::Done)
        })
        .await;
    let oldest = reader.rows[0].id.clone();
    reader
        .operation(Op::React(oldest.clone(), "👍".into(), true), |r| {
            matches!(r, ResultView::Done)
        })
        .await;
    assert!(
        reader.rows[0]
            .reactions
            .iter()
            .any(|r| r.mine && r.emoji == "👍")
    );
    reader
        .operation(Op::React(oldest, "👍".into(), false), |r| {
            matches!(r, ResultView::Done)
        })
        .await;
    reader
        .operation(Op::Emoji(parent.clone()), |r| {
            matches!(r, ResultView::Emoji(..))
        })
        .await;
    reader
        .operation(
            Op::ThreadPost(
                parent.clone(),
                Box::new(Op::Poll {
                    question: "Which?".into(),
                    answers: ["One", "Two"]
                        .map(|text| stellarr_client::chat_ops::polls::Written {
                            text: text.into(),
                            emoji: None,
                        })
                        .to_vec(),
                    duration: "1d",
                    multiple: false,
                    nonce: new_message_id(),
                }),
            ),
            |r| matches!(r, ResultView::Done),
        )
        .await;
    let poll = reader.rows.iter().find(|r| r.poll.is_some()).unwrap();
    assert_eq!(poll.reply_to.as_ref().unwrap().id, parent);
    let answer = poll.poll.as_ref().unwrap().answers[0].id;
    let poll_id = poll.id.clone();
    reader
        .operation(Op::Vote(poll_id.clone(), vec![answer]), |r| {
            matches!(r, ResultView::Done)
        })
        .await;
    assert!(reader.rows.iter().any(|r| {
        r.poll
            .as_ref()
            .is_some_and(|p| p.mine == Some(vec![answer]) && p.voters == 1)
    }));
    reader.operation(Op::Agenda(stellarr_client::chat_ops::agenda::Request::Voters(poll_id.clone(),answer,None)),|r| matches!(r,ResultView::Agenda(stellarr_client::chat_ops::agenda::View::Voters(_,_,page)) if page.voters.len()==1 && page.voters[0].display_name=="Owner")).await;
    reader
        .operation(Op::End(poll_id), |r| matches!(r, ResultView::Done))
        .await;
    #[cfg(feature = "fixtures")]
    {
        // A recording uploads as a composer's file does and answers a post.
        let clip = stellarr_client::voice::memo::synthetic_voice_message();
        let source = stellarr_client::chat_ops::uploads::Source::Voice(clip);
        assert!(reader.client.command(Command::Chat(
            reader.channel.clone(),
            Op::Attach(90, source)
        )));
        let (file, _) = uploads::uploaded(&mut reader, 90).await;
        let id = new_message_id();
        assert!(reader.client.command(Command::Compose {
            channel_id: reader.channel.clone(),
            mode: Compose::Reply(parent.clone()),
            content: String::new(),
            client_message_id: id.clone(),
            attachments: vec![file.id],
        }));
        reader.wait(|_, r| r.rows.iter().any(|m| m.id == id)).await;
        let message = reader.rows.iter().find(|m| m.id == id).unwrap();
        assert_eq!(message.reply_to.as_ref().unwrap().id, parent);
        assert_eq!(message.attachments.len(), 1);
        let file = &message.attachments[0];
        assert!(file.is_voice_message && file.content_type == "audio/ogg");
        let (attachment, size) = (file.id.clone(), file.size);
        reader
            .operation(Op::Listen(id.clone(), attachment.clone()), |r| {
                matches!(r, ResultView::Memo(_))
            })
            .await;
        // The inline player: the answer says the file is on its way, and
        // the file itself follows.
        reader
            .operation(Op::Play(id, attachment.clone()), |r| {
                matches!(r, ResultView::Media(f) if f.attachment == attachment && f.result.is_none())
            })
            .await;
        reader
            .wait(|event, _| match event {
                Event::Chat(_, ResultView::Media(f)) if f.result.is_some() => {
                    assert_eq!(f.attachment, attachment);
                    let Some(Ok(source)) = &f.result else {
                        panic!("{:?}", f.result)
                    };
                    let bytes = source.bytes().unwrap();
                    assert_eq!(bytes.len() as u64, size);
                    assert!(bytes.starts_with(b"OggS"));
                    true
                }
                _ => false,
            })
            .await;
    }
    let path = server.dir.join("sample.png");
    image::RgbImage::new(8, 8).save(&path).unwrap();
    let second_file = server.dir.join("second_file.png");
    image::RgbImage::new(16, 16).save(&second_file).unwrap();
    // The form already has a root and a file when the author removes the
    // root. Even a delayed upload command must never become a channel post.
    let deleted: Value = post("temporary thread")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let deleted_id = deleted["id"].as_str().unwrap();
    let delayed = Op::ThreadPost(
        deleted_id.into(),
        Box::new(Op::Upload(
            vec![path.clone()],
            "do not detach".into(),
            new_message_id(),
        )),
    );
    writer
        .delete(format!("{origin}/api/messages/{deleted_id}"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    reader.wait(|event,_|matches!(event,Event::ThreadChanged(id,ThreadChange::Removed(removed)) if id==channel && removed==deleted_id)).await;
    assert!(
        reader
            .client
            .command(Command::Chat(channel.into(), delayed))
    );
    reader
        .wait(|event, _| match event {
            Event::Chat(_, ResultView::Posting) => false,
            Event::Chat(id, result) => {
                assert_eq!(id, channel);
                assert!(matches!(
                    result,
                    ResultView::Error(_) | ResultView::UploadPending(..)
                ));
                true
            }
            _ => false,
        })
        .await;
    let history: Value = writer
        .get(&url)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        history["messages"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["content"] != "do not detach")
    );
    {
        use stellarr_client::chat_ops::agenda::{Request, View, account::Change, utc_after};
        for request in [
            Request::Save("queued text".into(), utc_after(30)),
            Request::Upload(vec![path.clone()], "queued file".into(), utc_after(60)),
        ] {
            reader
                .operation(
                    Op::ThreadPost(parent.clone(), Box::new(Op::Agenda(request))),
                    |r| matches!(r, ResultView::Agenda(View::Changed(..))),
                )
                .await;
        }
        let mut rows = vec![];
        assert!(reader.client.command(Command::Chat(
            channel.into(),
            Op::Agenda(Request::AccountQueue)
        )));
        reader
            .wait(|e, _| {
                if let Event::Chat(_, ResultView::Agenda(View::AccountQueue(items))) = e {
                    rows.extend(
                        items
                            .iter()
                            .filter(|m| m.target.channel_id.as_deref() == Some(channel))
                            .cloned(),
                    );
                    true
                } else {
                    false
                }
            })
            .await;
        // The thread's field counts what waits for it, as the web's bar
        // does: both replies, read from the author's one list.
        let waiting = |rows: &[stellarr_client::chat_ops::agenda::Scheduled]| {
            rows.iter()
                .filter(|m| m.state == "pending" && m.in_thread(&parent))
                .count()
        };
        assert_eq!(rows.len(), 2);
        assert_eq!(waiting(&rows), 2);
        assert_eq!(waiting(&rows[..1]), 1);
        for row in rows {
            reader
                .operation(
                    Op::Agenda(Request::Manage(row.version(), Change::Cancel)),
                    |r| matches!(r, ResultView::Agenda(View::Changed(..))),
                )
                .await;
        }
    }
    reader
        .operation(
            Op::ThreadPost(
                parent.clone(),
                Box::new(Op::Upload(
                    vec![path, second_file],
                    "sample".into(),
                    new_message_id(),
                )),
            ),
            |r| matches!(r, ResultView::Done),
        )
        .await;
    assert!(reader.rows.iter().any(|r| r.content == "sample"
        && r.attachments.len() == 2
        && r.reply_to.as_ref().unwrap().id == parent));
    #[cfg(unix)]
    {
        use stellarr_client::chat_ops::saves::Step;
        let dir = PathBuf::from(std::env::var_os("STELLARR_TEST_HOME").unwrap());
        assert_eq!(std::env::home_dir().as_ref(), Some(&dir));
        let m = reader.rows.iter().find(|m| m.content == "sample").unwrap();
        let id = m
            .attachments
            .iter()
            .find(|f| f.name == "sample.png")
            .unwrap()
            .id
            .clone();
        let op = Op::Download(m.id.clone(), id.clone());
        assert!(
            reader
                .client
                .command(Command::Chat(reader.channel.clone(), op))
        );
        reader
            .wait(|event, _| match event {
                Event::Saving(file, Step::Saved(path)) => {
                    assert_eq!(file, &id);
                    assert_eq!(path.parent(), Some(dir.join("Downloads").as_path()));
                    assert_eq!(
                        fs::read(path).unwrap(),
                        fs::read(server.dir.join("sample.png")).unwrap()
                    );
                    true
                }
                Event::Saving(_, Step::Failed(reason)) => panic!("not saved: {reason}"),
                _ => false,
            })
            .await;
    }
    let reply = reader
        .rows
        .iter()
        .find(|m| m.content == "response")
        .unwrap()
        .id
        .clone();
    assert!(
        reader
            .client
            .command(compose(Compose::Edit(reply.clone()), "corrected"))
    );
    reader.wait(|_, r| r.count("corrected") == 1).await;
    assert!(
        reader
            .client
            .command(Command::Delete(channel.into(), reply.clone()))
    );
    reader
        .wait(|_, r| r.rows.iter().all(|m| m.id != reply))
        .await;
    // Simulate closing the app without an explicit logout. An offline
    // change must appear alongside the paginated rows after a warm resume.
    drop(reader);
    writer
        .delete(format!("{origin}/api/messages/{parent}/reactions/{HEART}"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    post("offline")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let mut reader = Reader::start(&server, &password).await;
    assert_eq!(reader.count("offline"), 1);
    assert!(
        reader
            .rows
            .iter()
            .any(|m| m.id == parent && m.reactions.is_empty())
    );
    assert_eq!(reader.count("seed 0"), 1);
    assert_eq!(reader.count("retry"), 1);

    // Time a sequential loopback POST through both HTTP completion and
    // observation of its matching live transcript in a second session.
    let mut samples = vec![];
    let mut last = String::new();
    for i in 0..43 {
        let text = format!("live {i}");
        let request = post(&text);
        let start = Instant::now();
        let response = request.send().await.unwrap().error_for_status().unwrap();
        reader.wait(|_, r| r.count(&text) == 1).await;
        let elapsed = start.elapsed().as_secs_f64() * 1000.;
        if i >= 3 {
            samples.push(elapsed);
        }
        last = response.json::<Message>().await.unwrap().id;
    }
    let target = format!("{origin}/api/messages/{last}");
    writer
        .patch(&target)
        .json(&json!({"content":"edited"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    reader.wait(|_, r| r.count("edited") == 1).await;
    writer
        .delete(&target)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    reader
        .wait(|_, r| r.rows.iter().all(|m| m.id != last))
        .await;
    assert_eq!(reader.count("retry"), 1);
    let cached_files = || {
        fs::read_dir(server.dir.join("cache"))
            .unwrap()
            .map(|dir| fs::read_dir(dir.unwrap().path()).unwrap().count())
            .sum::<usize>()
    };
    assert!(cached_files() > 0);
    let first = bootstrap["server"]["id"].as_str().unwrap();
    for target in [second, first] {
        assert!(reader.client.command(Command::Server(target.into())));
        reader
            .wait(|event, _| matches!(event,Event::Bootstrap{server,..} if server.id==target))
            .await;
        reader
            .wait(|event, _| matches!(event, Event::Status("Live")))
            .await;
        if target == second {
            assert_ne!(reader.channel, channel);
            assert_eq!(reader.count("retry"), 0);
            let url = format!("{origin}/api/channels/{}/messages", reader.channel);
            writer
                .post(url)
                .header("x-stellarr-server", second)
                .json(&json!({"content":"other server","clientMessageId":new_message_id()}))
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
            reader.wait(|_, r| r.count("other server") == 1).await;
        } else {
            assert_eq!(reader.channel, channel);
            assert_eq!(reader.count("other server"), 0);
            assert_eq!(reader.count("retry"), 1);
        }
    }
    assert!(reader.client.command(Command::Logout));
    reader
        .wait(|event, _| matches!(event, Event::Ended("Wylogowano.")))
        .await;
    assert_eq!(cached_files(), 0);
    samples.sort_by(f64::total_cmp);
    println!(
        "Loopback POST to observed desktop snapshot (ms), 3 warmups, 40 samples: p50={:.3} p95={:.3} max={:.3}",
        samples[19], samples[37], samples[39]
    );
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires a local STELLARR_API_BIN and loopback sockets"]
async fn browser_approval() {
    // Use a signed-in browser for the real approval form. No provider traffic.
    let (server, code) = server_with(&[
        ("Oidc__Enabled", "true"),
        ("Oidc__Authority", "https://identity.test"),
        ("Oidc__ClientId", "desktop-tests"),
        ("Oidc__ClientSecret", "test-only"),
    ]);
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
    let browser = http(origin, Some(cookie));
    let wake = Arc::new(Notify::new());
    let signal = wake.clone();
    let client = Client::connect(
        Credentials {
            origin: origin.clone(),
            username: String::new(),
            password: String::new(),
            server_id: None,
            cache_dir: None,
        },
        stellarr_client::Access::Provider {
            login: "/api/auth/oidc/login".into(),
            join: None,
        },
        move || signal.notify_one(),
    )
    .unwrap();
    let mut approved = false;
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            wake.notified().await;
            while let Some(event) = client.try_recv() {
                match event {
                    Event::Browser(url) => {
                        let url = reqwest::Url::parse(&url).unwrap();
                        assert_eq!(url.origin().ascii_serialization(), *origin);
                        assert_eq!(url.path(), "/api/auth/oidc/login");
                        let mut query = url.query_pairs();
                        let (key, path) = query.next().unwrap();
                        assert_eq!(key, "returnUrl");
                        assert!(query.next().is_none());
                        assert!(path.starts_with("/api/auth/desktop/browser/verify/"));
                        let page = format!("{origin}{path}");
                        let html = browser
                            .get(&page)
                            .send()
                            .await
                            .unwrap()
                            .error_for_status()
                            .unwrap()
                            .text()
                            .await
                            .unwrap();
                        let token = html
                            .split_once("name=\"token\" value=\"")
                            .expect("approval form")
                            .1
                            .split('"')
                            .next()
                            .unwrap();
                        tokio::time::sleep(Duration::from_millis(2200)).await;
                        browser
                            .post(page)
                            .form(&[("token", token)])
                            .send()
                            .await
                            .unwrap()
                            .error_for_status()
                            .unwrap();
                        approved = true;
                    }
                    Event::Bootstrap { me, .. } => {
                        assert!(approved);
                        assert_eq!(me, "Owner");
                        return;
                    }
                    Event::Ended(e) => panic!("{e}"),
                    _ => {}
                }
            }
        }
    })
    .await
    .expect("desktop exchange timed out");
}

// RFC 6238, only for this test's disposable enrollment.
fn authenticator(secret: &str, offset: u64) -> String {
    use ring::hmac;
    use std::time::SystemTime;
    let key = data_encoding::BASE32_NOPAD
        .decode(secret.as_bytes())
        .unwrap();
    let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, &key);
    let step = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        / 30
        + offset;
    let mac = hmac::sign(&key, &step.to_be_bytes());
    let bytes = mac.as_ref();
    let index = usize::from(bytes[19] & 15);
    let value = u32::from_be_bytes(bytes[index..index + 4].try_into().unwrap()) & 0x7fff_ffff;
    format!("{:06}", value % 1_000_000)
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires a local STELLARR_API_BIN and loopback sockets"]
async fn password_challenges() {
    fn extract(response: &reqwest::Response, name: &str) -> String {
        response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|line| line.to_str().ok()?.split(';').next())
            .find(|pair| pair.starts_with(name))
            .expect("challenge cookie")
            .to_string()
    }
    let (server, code) = server();
    let origin = &server.origin;
    let password = format!("Qa7!{}", new_message_id());
    let registration=http(origin,None).post(format!("{origin}/api/auth/register"))
        .json(&json!({"username":"owner","displayName":"Owner","email":"owner@example.test","password":password,"setupCode":code}))
        .send().await.unwrap().error_for_status().unwrap();
    let session = extract(&registration, "stellarr-dev-session=");
    let enrollment = http(origin, Some(session.parse().unwrap()))
        .post(format!("{origin}/api/me/security/mfa/enroll/start"))
        .json(&json!({"password":password}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let preauth = extract(&enrollment, "stellarr-dev-preauth=");
    let id = enrollment.json::<Value>().await.unwrap()["challengeId"].clone();
    let browser = http(
        origin,
        Some(format!("{session}; {preauth}").parse().unwrap()),
    );
    let enroll = |path: &str| browser.post(format!("{origin}/api/auth/mfa/enroll/totp/{path}"));
    let setup = enroll("start")
        .json(&json!({"challengeId":id,"name":"Desktop test"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let secret = setup["secret"].as_str().unwrap();
    let ok = enroll("confirm")
        .json(
            &json!({"challengeId":id,"methodId":setup["methodId"],"code":authenticator(secret,0)}),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let recovery = ok["recoveryCodes"][0].as_str().unwrap().to_string();

    for (index, proof) in [authenticator(secret, 1), recovery].into_iter().enumerate() {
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
        let mut retried = false;
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                wake.notified().await;
                while let Some(event) = client.try_recv() {
                    match event {
                        Event::Challenge(methods) => {
                            assert_eq!(methods.len(), 2);
                            assert!(client.command(Command::Verify(index, "invalid".into())));
                        }
                        Event::ChallengeMessage(_) => {
                            assert!(!retried);
                            retried = true;
                            assert!(client.command(Command::Verify(index, proof.clone())));
                        }
                        Event::Bootstrap { me, .. } => {
                            assert!(retried);
                            assert_eq!(me, "Owner");
                            return;
                        }
                        Event::Ended(e) => panic!("{e}"),
                        _ => {}
                    }
                }
            }
        })
        .await
        .expect("challenge timed out");
    }
}

#[path = "support/social.rs"]
mod social;

#[path = "support/access.rs"]
mod access;
#[path = "support/agenda.rs"]
mod agenda;

#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API"]
async fn native_settings() {
    use stellarr_client::chat_ops::{
        Op, ResultView,
        admin::{Panel, Request},
    };
    let (server, code) = server();
    let password = format!("Qa7!{}", new_message_id());
    http(&server.origin,None).post(format!("{}/api/auth/register",server.origin))
      .json(&json!({"username":"owner","displayName":"Owner","email":"owner@example.test","password":password,"setupCode":code}))
      .send().await.unwrap().error_for_status().unwrap();
    let mut reader = Reader::start(&server, &password).await;
    use stellarr_client::chat_ops::appearance::{Change, Theme};
    let after = Theme {
        preset: 4,
        accent: Some(0x15817f),
        system: true,
        compact: true,
        size: 1,
        high: true,
        ..Default::default()
    };
    reader
        .appearance(Change {
            before: Theme::default(),
            after: after.clone(),
            reset: false,
        })
        .await;
    reader
        .operation(
            Op::Appearance,
            |r| matches!(r,ResultView::Theme(Some(theme)) if *theme==after),
        )
        .await;
    let custom = Theme {
        own: true,
        preset: 0,
        custom: Some(stellarr_client::chat_ops::appearance::Custom::fork(3).into()),
        ..after.clone()
    };
    reader
        .appearance(Change {
            before: after,
            after: custom.clone(),
            reset: false,
        })
        .await;
    reader
        .operation(
            Op::Appearance,
            |r| matches!(r,ResultView::Theme(Some(theme)) if *theme==custom),
        )
        .await;
    reader.operation(Op::Admin(Request::Sheet),|r|matches!(r,ResultView::Admin(Panel::Sheet(c)) if c.menu.permissions.iter().any(|k|k=="manageChannels"))).await;
    reader
        .operation(
            Op::Admin(Request::Account),
            |r| matches!(r,ResultView::Admin(Panel::Account(a)) if a.display_name=="Owner"),
        )
        .await;
    reader
        .operation(
            Op::Admin(Request::Preference("reducedMotion", true)),
            |r| matches!(r,ResultView::Admin(Panel::Account(a)) if a.preferences["reducedMotion"]),
        )
        .await;
    reader
        .operation(
            Op::Admin(Request::Preferences(vec![
                ("messageSound", true),
                ("mentionsOnly", false),
            ])),
            |r| matches!(r,ResultView::Admin(Panel::Account(a)) if a.preferences["messageSound"] && !a.preferences["mentionsOnly"]),
        )
        .await;
    reader
        .operation(
            Op::Admin(Request::Profile {
                display_name: "Owner".into(),
                status: Some("Available".into()),
                bio: "Testing".into(),
                pronouns: String::new(),
            }),
            |r| matches!(r,ResultView::Admin(Panel::UpdatedProfile(a)) if a.bio=="Testing"),
        )
        .await;
    reader
        .operation(
            Op::Admin(Request::Server("Test Space".into(), "Example".into())),
            |r| matches!(r,ResultView::Admin(Panel::UpdatedServer(s)) if s.name=="Test Space"),
        )
        .await;
    reader
        .operation(
            Op::Admin(Request::Commands),
            |r| matches!(r,ResultView::Admin(Panel::Commands(offer)) if offer.commands.is_empty()),
        )
        .await;
    let channel = std::cell::RefCell::new(None);
    reader
        .operation(
            Op::Admin(Request::CreateChannel("native".into(), "text")),
            |r| match r {
                ResultView::Admin(Panel::UpdatedChannel(room)) => {
                    channel.replace(Some(room.id.clone()));
                    true
                }
                _ => false,
            },
        )
        .await;
    let channel = channel.into_inner().unwrap();
    reader.operation(Op::Admin(Request::EditChannel(channel.clone(),"updated".into(),"topic".into())),|r|matches!(r,ResultView::Admin(Panel::UpdatedChannel(room)) if room.name=="updated"&&room.topic=="topic")).await;
    let role = std::cell::RefCell::new(None);
    reader
        .operation(
            Op::Admin(Request::Role(
                None,
                "Reviewers".into(),
                "#ff00aa".into(),
                vec!["viewChannel".into()],
            )),
            |r| match r {
                ResultView::Admin(Panel::UpdatedRole(item)) => {
                    role.replace(Some(item.id.clone()));
                    true
                }
                _ => false,
            },
        )
        .await;
    let role = role.into_inner().unwrap();
    assets::exercise(&mut reader, &server).await;
    access::exercise(&mut reader, channel.clone(), role.clone()).await;
    agenda::exercise(&mut reader, &server.dir).await;
    reader
        .operation(
            Op::Admin(Request::Role(
                Some(role.clone()),
                "Editors".into(),
                "#ff00aa".into(),
                vec!["viewChannel".into()],
            )),
            |r| matches!(r,ResultView::Admin(Panel::UpdatedRole(item)) if item.name=="Editors"),
        )
        .await;
    reader.operation(Op::Admin(Request::Roles),|r|matches!(r,ResultView::Admin(Panel::Roles(roles)) if roles.iter().any(|role|role.name=="Editors"))).await;
    use stellarr_client::chat_ops::moderation::{Task, View};
    let invite = std::cell::RefCell::new(None);
    reader
        .operation(Op::Moderate(Task::CreateInvite), |v| match v {
            ResultView::Moderated(View::Created(entry)) => {
                invite.replace(Some(entry.clone()));
                true
            }
            _ => false,
        })
        .await;
    let invite = invite.into_inner().unwrap();
    reader.operation(Op::Moderate(Task::Invites),|v|matches!(v,ResultView::Moderated(View::Invites(entries)) if entries.iter().any(|e|e.id==invite.id))).await;
    for name in ["reviewer", "guest"] {
        http(&server.origin,None).post(format!("{}/api/auth/register",server.origin))
            .json(&json!({"username":name,"displayName":name,"password":format!("Qa7!{}",new_message_id()),"email":format!("{name}@example.test"),"inviteCode":invite.url.rsplit('/').next().unwrap()}))
            .send().await.unwrap().error_for_status().unwrap();
    }
    let members = std::cell::RefCell::new(Vec::new());
    reader
        .operation(Op::Moderate(Task::Members), |v| match v {
            ResultView::Moderated(View::Members(entries, _, _)) => {
                members.replace(entries.clone());
                true
            }
            _ => false,
        })
        .await;
    let members = members.into_inner();
    // The settings sheet reads every list the owner may see in one request.
    reader
        .operation(Op::Admin(Request::Sheet), |r| match r {
            ResultView::Admin(Panel::Sheet(c)) => {
                c.owner().is_some_and(|m| m.user.display_name == "Owner")
                    && c.members.len() >= 3
                    && c.roles.iter().any(|r| r.name == "Editors")
                    && c.invites
                        .as_ref()
                        .is_some_and(|l| l.iter().any(|e| e.id == invite.id))
                    && c.bans.as_ref().is_some_and(Vec::is_empty)
                    && c.audit.as_ref().is_some_and(|rows| {
                        rows.iter()
                            .any(|e| e.actor.as_ref().is_some_and(|a| a.display_name == "Owner"))
                    })
                    && c.emoji.is_some()
                    && c.board.is_some()
            }
            _ => false,
        })
        .await;
    for public in [true, false] {
        reader
            .operation(Op::Admin(Request::Visibility(public)), |r| {
                matches!(r, ResultView::Admin(Panel::UpdatedServer(s)) if s.is_public == public && s.name == "Test Space")
            })
            .await;
    }
    // Channels are created where they sit and saved with their own kind's
    // settings; the API refuses the other kind's.
    use stellarr_client::chat_ops::admin::{
        ChannelChange,
        access::{Action as Access, View as Layout},
    };
    let section = std::cell::RefCell::new(String::new());
    reader
        .operation(
            Op::Admin(Request::Access(Access::Section(None, "Gry".into()))),
            |r| match r {
                ResultView::Admin(Panel::Access(Layout::Section(s))) if s.name == "Gry" => {
                    *section.borrow_mut() = s.id.clone();
                    true
                }
                _ => false,
            },
        )
        .await;
    let section = section.into_inner();
    for (kind, name) in [("text", "plany"), ("voice", "rozmowy")] {
        let made = std::cell::RefCell::new(String::new());
        let create = ChannelChange {
            name: name.into(),
            kind,
            section: Some(section.clone()),
            ..ChannelChange::default()
        };
        reader
            .operation(Op::Admin(Request::Channel(Box::new(create))), |r| match r {
                ResultView::Admin(Panel::UpdatedChannel(room))
                    if room.kind == kind && room.section_id.as_deref() == Some(&section) =>
                {
                    *made.borrow_mut() = room.id.clone();
                    true
                }
                _ => false,
            })
            .await;
        let change = ChannelChange {
            id: Some(made.into_inner()),
            name: format!("{name}-2"),
            kind,
            topic: "Na wieczór".into(),
            slow_mode_seconds: 30,
            hide_after_inactivity_hours: 24,
            user_limit: 8,
            ..ChannelChange::default()
        };
        reader
            .operation(Op::Admin(Request::Channel(Box::new(change))), |r| {
                matches!(r, ResultView::Admin(Panel::UpdatedChannel(room))
                    if room.name == format!("{name}-2")
                        && (kind == "voice") == (room.user_limit == 8)
                        && (kind == "text") == (room.topic == "Na wieczór"))
            })
            .await;
    }
    // The bundled read carries each channel's pace.
    reader
        .operation(Op::Admin(Request::Sheet), |r| {
            matches!(r, ResultView::Admin(Panel::Sheet(c))
                if c.paces.iter().any(|p| p.slow_mode_seconds == 30 && p.hide_after_inactivity_hours == 24)
                    && c.paces.iter().filter(|p| p.hide_after_inactivity_hours == 24).count() == 2)
        })
        .await;
    let user = |name: &str| {
        members
            .iter()
            .find(|m| m.user.display_name == name)
            .unwrap()
            .user
            .id
            .clone()
    };
    let done = |v: &ResultView| matches!(v, ResultView::Moderated(View::Done));
    reader
        .operation(
            Op::Moderate(Task::Assign(user("reviewer"), role.clone())),
            done,
        )
        .await;
    reader.operation(Op::Moderate(Task::Members),|v|matches!(v,ResultView::Moderated(View::Members(entries,_,_)) if entries.iter().any(|m|m.role_id==role))).await;
    reader
        .operation(Op::Moderate(Task::Kick(user("reviewer"))), done)
        .await;
    reader
        .operation(Op::Moderate(Task::Ban(user("guest"), "Test".into())), done)
        .await;
    reader.operation(Op::Moderate(Task::Bans),|v|matches!(v,ResultView::Moderated(View::Bans(bans)) if bans.iter().any(|b|b.user_id==user("guest")))).await;
    reader
        .operation(Op::Moderate(Task::Unban(user("guest"))), done)
        .await;
    reader
        .operation(Op::Moderate(Task::Revoke(invite.id)), done)
        .await;
    reader
        .operation(Op::Moderate(Task::DeleteRole(role)), done)
        .await;
    assert!(reader.client.command(Command::Select(channel.clone())));
    reader.channel = channel.clone();
    reader.wait(|e, _| matches!(e, Event::Status("Live"))).await;
    reader
        .operation(Op::Moderate(Task::DeleteChannel(channel.clone())), |v| {
            matches!(v, ResultView::Moderated(View::ChannelDeleted))
        })
        .await;
    // The session goes on without starting over: the room leaves the
    // layout, and the app moves to one still listed.
    let next = std::cell::RefCell::new(String::new());
    reader
        .wait(|e, _| match e {
            Event::Bootstrap { .. } => panic!("the session started over"),
            Event::ChannelLayout {
                layout,
                context: Some(_),
            } => {
                assert!(layout.rooms.iter().all(|r| r.id != channel));
                let room = layout.rooms.iter().find(|r| r.kind == "text");
                next.replace(room.map(|r| r.id.clone()).unwrap_or_default());
                true
            }
            _ => false,
        })
        .await;
    let next = next.into_inner();
    assert!(!next.is_empty());
    assert!(reader.client.command(Command::Select(next.clone())));
    reader.channel = next;
    reader
        .wait(|e, r| matches!(e, Event::Snapshot { channel_id, .. } if *channel_id == r.channel))
        .await;
    assert_ne!(reader.channel, channel);
}

#[path = "support/kept.rs"]
mod kept;
#[path = "support/providers.rs"]
mod providers;
#[path = "support/security.rs"]
mod security;

#[path = "support/entry.rs"]
mod account_entry;

#[path = "support/servers.rs"]
mod servers;

#[path = "support/assets.rs"]
mod assets;
#[path = "support/bots.rs"]
mod bots;
#[path = "support/voice_members.rs"]
mod voice_members;
#[path = "support/webhooks.rs"]
mod webhooks;

#[path = "support/calls.rs"]
mod calls;

#[path = "support/empty.rs"]
mod empty;

#[path = "support/board.rs"]
mod board;

#[path = "support/panel_index.rs"]
mod panel_index;

#[path = "support/administrator.rs"]
mod administrator;

#[path = "support/uploads.rs"]
mod uploads;

#[path = "support/unread.rs"]
mod unread;

#[path = "support/live_rooms.rs"]
mod live_rooms;

#[path = "support/availability.rs"]
mod availability;

#[path = "support/front.rs"]
mod front;
#[path = "support/lost_answers.rs"]
mod lost_answers;

#[path = "support/running.rs"]
mod running;
