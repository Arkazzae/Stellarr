//! A stand-in for a video provider, so that no test of the player needs the
//! internet: one TLS server on loopback, which the engine is told to count as
//! a public address, and beside it one the engine is told nothing about, as
//! something in the person's own network would be.
#![allow(dead_code)]

use super::instance::tls;
use std::net::UdpSocket;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// The instance's origin the player's page stands at; it is never asked for
/// anything.
pub const ORIGIN: &str = "https://chat.test";
pub const PLAYER: &str = "https://player.test/embed/film?autoplay=1";

/// A request that arrived, with its headers in lower case.
#[derive(Clone, Debug)]
pub struct Seen {
    pub host: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
}

impl Seen {
    pub fn header(&self, name: &str) -> Option<&str> {
        let found = self.headers.iter().find(|(key, _)| key == name);
        found.map(|(_, value)| value.as_str())
    }
}

type Log = Arc<Mutex<Vec<Seen>>>;

pub struct Provider {
    _rt: Runtime,
    seen: Log,
    near: Log,
    port: u16,
    near_port: u16,
    spki: String,
    /// Hears what WebRTC sends to the person's own network.
    datagrams: UdpSocket,
}

/// Serves `pages` by path; a page is its head's lines and its body.
async fn serve(
    listener: TcpListener,
    acceptor: tokio_rustls::TlsAcceptor,
    log: Log,
    pages: Arc<Vec<(String, String)>>,
) {
    while let Ok((tcp, _)) = listener.accept().await {
        let (acceptor, log, pages) = (acceptor.clone(), log.clone(), pages.clone());
        tokio::spawn(async move {
            let Ok(mut stream) = acceptor.accept(tcp).await else {
                return;
            };
            let (mut head, mut chunk) = (Vec::new(), [0; 4096]);
            while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                match stream.read(&mut chunk).await {
                    Ok(n) if n > 0 => head.extend_from_slice(&chunk[..n]),
                    _ => return,
                }
            }
            let head = String::from_utf8_lossy(&head).into_owned();
            let mut lines = head.split("\r\n");
            let path = lines.next().and_then(|l| l.split(' ').nth(1));
            let path = path.unwrap_or_default().to_owned();
            let headers: Vec<(String, String)> = lines
                .filter_map(|l| l.split_once(':'))
                .map(|(k, v)| (k.to_ascii_lowercase(), v.trim().to_owned()))
                .collect();
            let host = headers.iter().find(|(k, _)| k == "host");
            let host = host.map(|(_, v)| v.clone()).unwrap_or_default();
            let bare = path.split('?').next().unwrap_or_default();
            let page = pages.iter().find(|(at, _)| at == bare);
            let answer = page.map_or(
                "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                |(_, answer)| answer,
            );
            log.lock().unwrap().push(Seen {
                host,
                path,
                headers,
            });
            let _ = stream.write_all(answer.as_bytes()).await;
            let _ = stream.shutdown().await;
        });
    }
}

/// An answer with these header lines (each ended) and this body.
fn answer(status: &str, headers: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\n{headers}Access-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

impl Provider {
    /// Serves `page` as the player. In it `NEAR` stands for the port of the
    /// server in the person's own network, `UDP` for one that listens for
    /// datagrams there.
    pub fn start(page: &str) -> Provider {
        let rt = Runtime::new().unwrap();
        let hosts = [
            "chat.test",
            "player.test",
            "cdn.test",
            "near.test",
            "127.0.0.1",
        ];
        let (acceptor, _, spki) = tls(hosts.map(String::from).into());
        let (seen, near) = (Log::default(), Log::default());
        let bind = || rt.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
        let (public, private) = (bind(), bind());
        let port = public.local_addr().unwrap().port();
        let near_port = private.local_addr().unwrap().port();
        let datagrams = UdpSocket::bind("127.0.0.1:0").unwrap();
        datagrams.set_nonblocking(true).unwrap();
        let page = page
            .replace("NEAR", &near_port.to_string())
            .replace("UDP", &datagrams.local_addr().unwrap().port().to_string());
        let html = "Content-Type: text/html; charset=utf-8\r\n";
        let to = |url: String| answer("302 Found", &format!("Location: {url}\r\n"), "");
        let pages = Arc::new(vec![
            ("/embed/film".to_owned(), answer("200 OK", html, &page)),
            ("/video".into(), answer("200 OK", "", "video")),
            (
                "/to-a-number".into(),
                to(format!("https://127.0.0.1:{near_port}/redirected")),
            ),
            (
                "/to-a-name".into(),
                to("https://near.test/redirected".into()),
            ),
        ]);
        rt.spawn(serve(public, acceptor.clone(), seen.clone(), pages.clone()));
        rt.spawn(serve(private, acceptor, near.clone(), pages));
        Provider {
            _rt: rt,
            seen,
            near,
            port,
            near_port,
            spki,
            datagrams,
        }
    }

    /// The switches that send the names to the two servers and trust them.
    pub fn names(&self) -> Vec<String> {
        vec![
            format!(
                "host-resolver-rules=MAP near.test 127.0.0.1:{},MAP *.test 127.0.0.1:{},EXCLUDE 127.0.0.1,MAP * ~NOTFOUND",
                self.near_port, self.port
            ),
            format!("ignore-certificate-errors-spki-list={}", self.spki),
        ]
    }

    /// The engine's switches: the app's own for a player, the names sent to
    /// the two servers and, unless the provider is to be `near` too, its
    /// address counted as public.
    pub fn switches(&self, near: bool) -> Vec<String> {
        let mut switches = self.names();
        switches.extend([
            "autoplay-policy=no-user-gesture-required".into(),
            "disable-gpu-compositing".into(),
            "enable-features=LocalNetworkAccessChecksWebRTC".into(),
        ]);
        if !near {
            switches.push(format!(
                "ip-address-space-overrides=127.0.0.1:{}=public",
                self.port
            ));
        }
        switches
    }

    /// The engine's rule that sends a name to the provider, and the digest of
    /// its key, for a page that is not a player's own.
    pub fn at(&self, host: &str) -> (String, &str) {
        (format!("MAP {host} 127.0.0.1:{}", self.port), &self.spki)
    }

    /// The requests the provider got.
    pub fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }

    /// The requests that reached the person's own network.
    pub fn near(&self) -> Vec<Seen> {
        self.near.lock().unwrap().clone()
    }

    /// Datagrams that reached the person's own network by now.
    pub fn datagrams(&self) -> usize {
        std::thread::sleep(Duration::from_millis(200));
        let mut buffer = [0; 2048];
        std::iter::from_fn(|| self.datagrams.recv(&mut buffer).ok()).count()
    }
}
