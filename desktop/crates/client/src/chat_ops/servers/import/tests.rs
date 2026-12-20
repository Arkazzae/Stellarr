use super::*;
use std::io::{BufRead, BufReader, Read, Write};

#[test]
fn secret_does_not_outlive_dialog_or_appear_in_debug() {
    let mut token = Token::default();
    assert!(!token.append(&"x".repeat(257)));
    assert!(token.append("dummy.secret"));
    let request = token.request("nonce".into(), Task::Servers);
    assert!(!format!("{request:?}").contains("dummy"));
    drop(token);
    assert!(request.token.upgrade().is_none());
    assert!(cutoff("2024-02-29").is_some());
    assert!(cutoff("2023-02-29").is_none());
    assert!(cutoff("2999-12-31").is_none());
}

#[tokio::test]
async fn scripted_loopback() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let api = Api {
        origin: origin.clone(),
        cookie: "session=fixture".parse().unwrap(),
        server: "scope".into(),
        client: reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(3))
            .build()
            .unwrap(),
    };
    let id = crate::new_message_id();
    let job = json!({"id":id,"name":"Test","state":"running","totalSources":null,"completedSources":0,"channelsImported":0,"sectionsImported":0,"historyRequested":true,"report":null});
    let path = format!("imports/{id}");
    let script = [
        ("GET", "imports/latest".into(), 200, Value::Null),
        (
            "POST",
            "servers".into(),
            200,
            json!({"servers":[{"id":"11","name":"Server"}],"installUrl":"https://discord.com/oauth2/authorize?client_id=1"}),
        ),
        (
            "POST",
            "preview".into(),
            200,
            json!({"name":"Source","messageContent":true,"channels":[{"id":"21","name":"Chat","kind":"text","canCopyHistory":true,"hasOwnMessages":true}],"sections":[],"restrictedChannels":1}),
        ),
        ("POST", "imports".into(), 202, job.clone()),
        ("GET", path.clone(), 200, job.clone()),
        ("POST", format!("{path}/resume"), 200, job),
        ("DELETE", path.clone(), 204, Value::Null),
        (
            "POST",
            "servers".into(),
            409,
            json!({"code":"discord-invalid-token","message":"dummy.secret"}),
        ),
        ("GET", path, 403, Value::Null),
        ("POST", "servers".into(), 307, Value::Null),
    ];
    let thread = std::thread::spawn(move || {
        for (method, path, status, result) in script {
            let (mut socket, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&mut socket);
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut head).unwrap() > 0)
            }
            assert!(head.starts_with(&format!("{method} /api/servers/discord/{path} HTTP/")));
            let header = head.to_ascii_lowercase();
            assert!(
                header.contains("cookie: session=fixture")
                    && header.contains("x-stellarr-server: scope")
            );
            let len = header
                .lines()
                .find_map(|s| s.strip_prefix("content-length: "))
                .map_or(0, |s| s.parse().unwrap());
            let mut body = vec![0; len];
            reader.read_exact(&mut body).unwrap();
            if method == "POST" {
                let v: Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(v["botToken"], "dummy.secret");
                if path == "imports" {
                    assert_eq!(
                        v["options"],
                        json!({"sourceId":"11","name":"Test","channelIds":["21"],"history":{"type":"all"},"includeThreads":true})
                    );
                    assert_eq!(v["id"], result["id"])
                }
                if path == "preview" {
                    assert_eq!(v["sourceId"], "11")
                }
            } else {
                assert_eq!(len, 0)
            }
            let data = if status == 204 {
                String::new()
            } else {
                result.to_string()
            };
            write!(socket,"HTTP/1.1 {status} Test\r\nLocation: {origin}/forbidden\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",data.len()).unwrap();
        }
    });
    let mut secret = Token::default();
    secret.append("dummy.secret");
    let options = Options {
        source_id: "11".into(),
        channel_ids: vec!["21".into()],
        name: "Test".into(),
        history: History::All,
        include_threads: true,
    };
    use Task::*;
    for (i, task) in [
        Latest,
        Servers,
        Preview("11".into()),
        Start(id.clone(), options),
        Status(id.clone()),
        Resume(id.clone()),
        Discard(id.clone()),
        Servers,
        Status(id),
        Servers,
    ]
    .into_iter()
    .enumerate()
    {
        let r = execute(&api, secret.request(i.to_string(), task))
            .await
            .unwrap();
        assert_eq!(r.nonce, i.to_string());
        match i {
            7 => assert_eq!(r.result.unwrap_err(), "discord-invalid-token"),
            8 => assert_eq!(r.result.unwrap_err(), "access"),
            9 => assert!(r.result.is_err()),
            _ => assert!(r.result.is_ok(), "{i}"),
        }
    }
    thread.join().unwrap();
}
