//! A connection that the other end hands over.

mod support;

use std::sync::atomic::Ordering;
use std::time::Duration;

use stellarr_outbound::{AddressPolicy, Client, Error, HeaderValue, Request};
use support::{Server, handler};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn get(url: &str) -> Request {
    Request::get(url)
        .unwrap()
        .policy(AddressPolicy::Anywhere)
        .timeout(Duration::from_secs(5))
}

#[tokio::test]
async fn an_upgraded_connection_is_the_callers_to_read_and_write() {
    let server = Server::plain(handler(|mut conn| async move {
        assert_eq!(conn.request.header("upgrade"), Some("echo"));
        assert_eq!(conn.request.header("connection"), Some("upgrade"));
        // The first bytes of the new protocol come with the answer.
        conn.write(
            b"HTTP/1.1 101 Switching Protocols\r\nConnection: upgrade\r\nUpgrade: echo\r\n\r\nhi",
        )
        .await;
        let mut said = [0; 4];
        conn.stream.read_exact(&mut said).await.unwrap();
        conn.write(&said).await;
        conn.stall().await;
    }))
    .await;

    let asking = get(&server.url("/")).timeout(Duration::from_millis(500));
    let (status, connection) = Client::new()
        .upgrade(asking, HeaderValue::from_static("echo"))
        .await
        .unwrap();
    assert_eq!(status.as_u16(), 101);
    let mut connection = connection.unwrap();
    let mut heard = [0; 2];
    connection.read_exact(&mut heard).await.unwrap();
    assert_eq!(&heard, b"hi");
    // The connection outlives the time the request had.
    tokio::time::sleep(Duration::from_millis(600)).await;
    connection.write_all(b"over").await.unwrap();
    let mut heard = [0; 4];
    connection.read_exact(&mut heard).await.unwrap();
    assert_eq!(&heard, b"over");
    drop(connection);
    while server.closed.load(Ordering::SeqCst) == 0 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn an_answer_that_hands_nothing_over_is_a_status_and_silence_a_timeout() {
    let server = Server::plain(handler(|mut conn| async move {
        if conn.request.target == "/silent" {
            conn.stall().await;
        } else {
            conn.respond("404 Not Found", &[], b"").await;
        }
    }))
    .await;
    let ask = |request| async {
        Client::new()
            .upgrade(request, HeaderValue::from_static("echo"))
            .await
    };

    let (status, connection) = ask(get(&server.url("/gone"))).await.unwrap();
    assert_eq!(status.as_u16(), 404);
    assert!(connection.is_none());

    let silent = get(&server.url("/silent")).timeout(Duration::from_millis(200));
    assert!(matches!(ask(silent).await, Err(Error::Timeout)));
}
