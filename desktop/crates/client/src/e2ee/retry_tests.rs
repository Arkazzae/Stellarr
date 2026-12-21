use super::*;
use crate::social::{self, Op, View};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;

// The files a stored message lists, as the server answers with them.
fn listed(posted: &Value) -> Value {
    let ids = posted["attachmentIds"].as_array().into_iter().flatten();
    json!(ids.map(|id| json!({ "id": id })).collect::<Vec<_>>())
}

#[tokio::test]
async fn explicit_retry_after_lost_direct_ack_reuses_uploads_and_envelope() {
    for (encrypted, file) in [(false, true), (true, true), (true, false)] {
        let f: Value =
            serde_json::from_str(include_str!("../../tests/support/web-epoch.json")).unwrap();
        let keys = &f["keys"];
        let me = field(&keys["self"], "userId").unwrap();
        let peer = field(&keys["peer"], "userId").unwrap();
        let id = field(keys, "conversationId").unwrap();
        let mut vault = Vault::default();
        if encrypted {
            let (_, enc) = backup_keys(f["code"].as_str().unwrap(), &f["params"]).unwrap();
            let private = account_key(&enc, &f["answer"], &keys["self"]["accountKey"]).unwrap();
            vault.open_with(Epoch::load(&private.active, keys.clone(), me, peer, id).unwrap());
            vault.protect(id);
        }
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api = Arc::new(Api {
            origin: format!("http://{}", listener.local_addr().unwrap()),
            cookie: "mock=only".parse().unwrap(),
            server: "srv".into(),
            client: reqwest::Client::builder()
                .timeout(Duration::from_secs(5))
                .build()
                .unwrap(),
        });
        let path = std::env::temp_dir().join(format!("{}.webm", crate::new_message_id()));
        std::fs::write(&path, b"fixture").unwrap();
        let waiting = crate::chat_ops::uploads::Waiting::from(
            crate::chat_ops::uploads::Source::Path(path.clone()),
        );
        let key = crate::new_message_id();
        let make = || {
            if encrypted {
                Op::Sealed {
                    conversation: id.into(),
                    peer: peer.into(),
                    text: "hello".into(),
                    key: key.clone(),
                    files: if file { vec![waiting.clone()] } else { vec![] },
                }
            } else {
                Op::SendFile {
                    conversation: id.into(),
                    peer: peer.into(),
                    text: "hello".into(),
                    key: key.clone(),
                    files: vec![waiting.clone()],
                }
            }
        };
        let wire_keys = keys.clone();
        let server = std::thread::spawn(move || {
            let id = &wire_keys["conversationId"];
            let peer = &wire_keys["peer"]["userId"];
            let me = &wire_keys["self"]["userId"];
            let mut first = None;
            let mut lost = 0;
            let mut uploads = 0;
            let mut checks = 0;
            loop {
                let mut stream = BufReader::new(listener.accept().unwrap().0);
                stream
                    .get_ref()
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut headers = String::new();
                while !headers.ends_with("\r\n\r\n") {
                    assert!(stream.read_line(&mut headers).unwrap() > 0);
                }
                let len = headers
                    .to_lowercase()
                    .lines()
                    .find_map(|s| {
                        s.strip_prefix("content-length: ")
                            .map(|s| s.parse().unwrap())
                    })
                    .unwrap_or(0);
                let mut body = vec![0; len];
                stream.read_exact(&mut body).unwrap();
                let path = headers.split_whitespace().nth(1).unwrap();
                let mut done = false;
                let reply=match path {
                    "/api/social" if !encrypted => {
                        checks+=1;
                        json!({"requests":[],"friends":[],"blocked":[],"conversations":[{"id":id,"peer":{"id":peer,"username":"other","displayName":"Peer"},"unread":0,"encryption":{"state":"off"}}]})
                    }
                    p if p.ends_with("/encryption/keys") && encrypted => { checks+=1; wire_keys.clone() }
                    "/api/uploads/images"|"/api/uploads/encrypted"=>{
                        uploads+=1;
                        assert_eq!(path.ends_with("/encrypted"),encrypted);
                        json!({"id":format!("upload-{uploads}"),"size":if encrypted{23}else{7},"name":"clip.webm","contentType":"video/webm"})
                    }
                    p if p.ends_with("/messages")=>{
                        assert!(checks>0);
                        checks=0;
                        // An encrypted message is posted again twice on its
                        // own, as on web, before the composer's retry.
                        if lost < if encrypted {3} else {1} {
                            lost += 1;
                            assert_eq!(*first.get_or_insert_with(|| body.clone()), body);
                            continue;
                        }
                        let posted:Value=serde_json::from_slice(&body).unwrap();
                        let original=first.take().unwrap();
                        assert_eq!(uploads,usize::from(file));
                        assert_eq!(original,body);
                        done=true;
                        json!({"channelId":id,"id":posted["clientMessageId"],"author":{"id":me,"displayName":"Me","username":"me"},"content":if encrypted{""}else{"hello"},"encrypted":posted["encrypted"],"attachments":listed(&posted),"createdAt":"2026-01-01T00:00:00Z"})
                    }
                    _=>panic!("unexpected path {path}"),
                }.to_string();
                write!(
                    stream.into_inner(),
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                )
                .unwrap();
                if done {
                    break;
                }
            }
        });
        for attempt in 0..2 {
            let post = social::transfer(api.clone(), make(), &vault)
                .unwrap()
                .await
                .unwrap()
                .unwrap();
            let response = post.send(&api, &mut vault, me).await;
            if attempt == 0 {
                assert!(matches!(response, Err(NETWORK)));
            } else {
                assert!(matches!(response,Ok(View::Sent(m)) if m.id==key));
            }
        }
        std::fs::remove_file(path).unwrap();
        server.join().unwrap();
    }
}
