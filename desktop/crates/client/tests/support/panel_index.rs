use super::*;
use stellarr_client::{
    Compose,
    chat_ops::{Op, ResultView},
};

/// The channel panel's lists: pictures and files, links, and search pages of
/// the size the panel asks for, each continued by the server's cursor.
#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API"]
async fn panel_index_lists() {
    let (server, code) = server();
    let password = format!("Qa7!{}", new_message_id());
    http(&server.origin, None)
        .post(format!("{}/api/auth/register", server.origin))
        .json(&json!({"username":"owner","displayName":"Owner","email":"owner@example.test","password":password,"setupCode":code}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let mut reader = Reader::start(&server, &password).await;
    let path = server.dir.join("sky.png");
    image::RgbImage::new(8, 8).save(&path).unwrap();
    reader
        .operation(
            Op::Upload(vec![path], "picture".into(), new_message_id()),
            |r| matches!(r, ResultView::Done),
        )
        .await;
    for text in [
        "route https://example.org/a",
        "plain route words",
        "route http://example.net/b",
    ] {
        let compose = Command::Compose {
            channel_id: reader.channel.clone(),
            mode: Compose::Post,
            content: text.into(),
            client_message_id: new_message_id(),
            attachments: vec![],
        };
        assert!(reader.client.command(compose));
        reader.wait(|_, r| r.count(text) == 1).await;
    }
    let index = |kind, query: &str, limit| Op::Index {
        query: query.into(),
        kind,
        cursor: None,
        limit,
    };
    reader
        .operation(index("media", "", 60), |r| {
            matches!(r, ResultView::Rows(rows, None)
                if rows.len() == 1 && rows[0].content == "picture" && rows[0].attachments.len() == 1)
        })
        .await;
    reader
        .operation(index("links", "", 60), |r| {
            matches!(r, ResultView::Rows(rows, None)
                if rows.iter().map(|m| m.content.as_str()).collect::<Vec<_>>()
                    == ["route http://example.net/b", "route https://example.org/a"])
        })
        .await;
    // Pages of one carry a cursor that keeps the size and query, until every
    // match has been seen once. The server ranks matches, so order is free.
    let mut seen = vec![];
    let mut op = Some(index("all", "route", 1));
    while let Some(page) = op.take() {
        let next = std::cell::RefCell::new(None);
        let rows = std::cell::RefCell::new(vec![]);
        reader
            .operation(page, |r| match r {
                ResultView::Rows(found, more) if found.len() <= 1 => {
                    *rows.borrow_mut() = found.iter().map(|m| m.content.clone()).collect();
                    *next.borrow_mut() = more.clone();
                    true
                }
                _ => false,
            })
            .await;
        seen.extend(rows.into_inner());
        if let Some(more) = next.into_inner() {
            assert!(
                matches!(&more, Op::Index { query, kind: "all", limit: 1, cursor: Some(_) } if query == "route")
            );
            op = Some(more);
        }
        assert!(seen.len() <= 3, "{seen:?}");
    }
    seen.sort();
    assert_eq!(
        seen,
        [
            "plain route words",
            "route http://example.net/b",
            "route https://example.org/a"
        ]
    );
    // The panel's lists are reads of the current channel only.
    assert!(reader.client.command(Command::Lookup(
        "another-channel".into(),
        7,
        Some(index("media", "", 60))
    )));
    reader
        .wait(|event, _| {
            matches!(event, Event::Lookup(id, 7, ResultView::Error(_)) if id == "another-channel")
        })
        .await;
}
