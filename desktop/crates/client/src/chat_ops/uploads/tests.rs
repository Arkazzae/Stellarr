//! The chips' uploads against a stand-in server on a loopback socket. The
//! stand-in stops reading to hold a file half sent: the socket buffers take
//! a few megabytes, so the files here are larger than that.
use super::*;
use std::{
    io::{BufRead, BufReader, Write as _},
    net::{TcpListener, TcpStream},
    time::{Duration, Instant},
};

const FILE: &str = "00000000-0000-4000-8000-0000000000f1";

fn api(origin: String) -> Api {
    Api {
        origin,
        cookie: reqwest::header::HeaderValue::from_static("session=test"),
        server: String::new(),
        client: reqwest::Client::new(),
    }
}

fn stand() -> (TcpListener, String) {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", socket.local_addr().unwrap());
    (socket, origin)
}

/// Reads a request's head; gives the reader and the body's length.
fn head(stream: TcpStream) -> (BufReader<TcpStream>, usize) {
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    let mut reader = BufReader::new(stream);
    let mut length = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        if line == "\r\n" || line.is_empty() {
            return (reader, length);
        }
        let lower = line.to_ascii_lowercase();
        if let Some(value) = lower.strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        }
    }
}

fn drain(reader: &mut BufReader<TcpStream>, mut n: usize) {
    let mut buf = vec![0; 1 << 16];
    while n > 0 {
        let got = reader.read(&mut buf[..n.min(1 << 16)]).unwrap();
        assert!(got > 0, "the client closed the body early");
        n -= got;
    }
}

fn answer(reader: BufReader<TcpStream>, status: &str, body: &str) {
    let mut stream = reader.into_inner();
    write!(
        stream,
        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
}

fn attachment(size: usize) -> String {
    format!(
        r#"{{"id":"{FILE}","name":"image.png","size":{size},"contentType":"image/png","isVoiceMessage":false,"previewUrl":null}}"#
    )
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn bytes(n: usize) -> Source {
    Source::Bytes {
        name: "image.png".into(),
        data: (0..n).map(|i| (i % 251) as u8).collect::<Vec<_>>().into(),
    }
}

#[test]
fn progress_follows_what_the_connection_takes() {
    const SIZE: usize = 48 << 20;
    let (socket, origin) = stand();
    let (stall, held) = std::sync::mpsc::channel::<()>();
    let (go, release) = std::sync::mpsc::channel::<()>();
    let server = std::thread::spawn(move || {
        let (mut reader, length) = head(socket.accept().unwrap().0);
        assert!(length > SIZE);
        drain(&mut reader, 1 << 20);
        stall.send(()).unwrap();
        release.recv().unwrap();
        drain(&mut reader, length - (1 << 20));
        answer(reader, "201 Created", &attachment(SIZE));
    });
    runtime().block_on(async move {
        let sent = Arc::new(AtomicU64::new(0));
        let counter = sent.clone();
        let api = api(origin);
        let task =
            tokio::spawn(
                async move { send_file(&api, bytes(SIZE), counter, Arc::default()).await },
            );
        // The server has stopped reading: the count stops short of the file
        // and stays there.
        while held.try_recv().is_err() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let deadline = Instant::now() + Duration::from_secs(60);
        let mut count = 0;
        loop {
            tokio::time::sleep(Duration::from_millis(400)).await;
            let now = sent.load(Ordering::Relaxed);
            if now == count && now >= 1 << 20 {
                break;
            }
            assert!(Instant::now() < deadline, "still counting at {now}");
            count = now;
        }
        assert!(count < SIZE as u64, "{count}");
        go.send(()).unwrap();
        let file = task.await.unwrap().unwrap();
        assert_eq!(file.id, FILE);
        assert_eq!(sent.load(Ordering::Relaxed), SIZE as u64);
    });
    server.join().unwrap();
}

#[test]
fn a_file_on_disk_goes_out_whole_and_counted() {
    let path = std::env::temp_dir().join(format!("stellarr-chip-{}.png", crate::new_message_id()));
    let data: Vec<u8> = (0..300_000).map(|i| (i % 7) as u8).collect();
    std::fs::write(&path, &data).unwrap();
    let (socket, origin) = stand();
    let size = data.len();
    let server = std::thread::spawn(move || {
        let (mut reader, length) = head(socket.accept().unwrap().0);
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        // The file's bytes sit whole inside the form.
        assert!(body.windows(data.len()).any(|w| w == data.as_slice()));
        let text = String::from_utf8_lossy(&body[..400]);
        assert!(text.contains("filename=\""), "{text}");
        assert!(text.contains("image/png"), "{text}");
        answer(reader, "201 Created", &attachment(size));
    });
    let sent = Arc::new(AtomicU64::new(0));
    let file = runtime()
        .block_on(send_file(
            &api(origin),
            Source::Path(path.clone()),
            sent.clone(),
            Arc::default(),
        ))
        .unwrap();
    assert_eq!(file.size, size as u64);
    assert_eq!(sent.load(Ordering::Relaxed), size as u64);
    server.join().unwrap();
    std::fs::remove_file(path).unwrap();
}

/// The form's parts by name, for the ones that are text or that count.
fn parts(body: &[u8]) -> Vec<(String, Vec<u8>)> {
    let end = body.windows(2).position(|w| w == b"\r\n").unwrap();
    let mark = [&b"\r\n"[..], &body[..end]].concat();
    let mut found = vec![];
    let mut rest = &body[end..];
    while let Some(next) = rest.windows(mark.len()).position(|w| w == mark) {
        let part = &rest[..next];
        let head = part.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let text = String::from_utf8_lossy(&part[..head]).into_owned();
        let name = text.split("name=\"").nth(1).unwrap();
        found.push((
            name.split('"').next().unwrap().to_owned(),
            part[head + 4..].to_vec(),
        ));
        rest = &rest[next + mark.len()..];
    }
    found
}

#[test]
fn a_photo_goes_out_with_its_size_stand_in_and_smaller_copy() {
    let mut photo = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut photo, 95)
        .encode_image(&image::RgbImage::from_fn(1800, 1200, |x, y| {
            image::Rgb([(x / 8) as u8, (y / 5) as u8, (x ^ y) as u8])
        }))
        .unwrap();
    let path = std::env::temp_dir().join(format!("stellarr-photo-{}.jpg", crate::new_message_id()));
    std::fs::write(&path, &photo).unwrap();
    let source = Source::Bytes {
        name: "photo.jpg".into(),
        data: photo.clone().into(),
    };
    // From the composer's queue, and the way private messages and messages
    // for later send a file.
    for queued in [true, false] {
        let (socket, origin) = stand();
        let size = photo.len();
        let server = std::thread::spawn(move || {
            let (mut reader, length) = head(socket.accept().unwrap().0);
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            answer(reader, "201 Created", &attachment(size));
            parts(&body)
        });
        let api = api(origin);
        runtime().block_on(async {
            if queued {
                send_file(&api, source.clone(), Arc::default(), Arc::default())
                    .await
                    .unwrap();
            } else {
                super::super::upload(&api, source.clone()).await.unwrap();
            }
        });
        let parts = server.join().unwrap();
        let part = |name: &str| &parts.iter().find(|(n, _)| n == name).unwrap().1;
        assert_eq!(parts[0].0, "file");
        assert!(part("file") == &photo);
        assert_eq!(
            (&part("width")[..], &part("height")[..]),
            (&b"1800"[..], &b"1200"[..])
        );
        let text = std::str::from_utf8(part("placeholder")).unwrap();
        assert!(crate::images::placeholder::decode(text).is_some());
        let copy = image::load_from_memory(part("preview")).unwrap();
        assert_eq!((copy.width(), copy.height()), (1280, 853));
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn removing_a_chip_closes_its_request_and_reports_nothing() {
    const SIZE: usize = 48 << 20;
    let (socket, origin) = stand();
    let (stall, held) = std::sync::mpsc::channel::<()>();
    let server = std::thread::spawn(move || {
        let (mut reader, _) = head(socket.accept().unwrap().0);
        drain(&mut reader, 1 << 20);
        stall.send(()).unwrap();
        // Waits for the client to give up; a closed request reads as the end.
        let start = Instant::now();
        let mut buf = vec![0; 1 << 16];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => assert!(start.elapsed() < Duration::from_secs(15)),
            }
        }
    });
    runtime().block_on(async move {
        let mut jobs = Jobs::default();
        jobs.start(Arc::new(api(origin)), "room".into(), 7, bytes(SIZE));
        assert!(jobs.busy());
        while held.try_recv().is_err() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let moved = jobs.progress();
        assert!(matches!(moved.as_slice(), [(room, 7, sent, total)]
            if room == "room" && *sent > 0 && *total == SIZE as u64));
        jobs.cancel(&7);
        assert!(!jobs.busy());
        let next = tokio::time::timeout(Duration::from_secs(5), jobs.finished()).await;
        assert!(matches!(next, Ok(None)), "{next:?}");
    });
    server.join().unwrap();
}

#[test]
fn refusals_take_the_web_kinds() {
    for (status, body, expected) in [
        ("413 Payload Too Large", "{}", Refusal::TooLarge),
        ("415 Unsupported Media Type", "{}", Refusal::Unsupported),
        ("403 Forbidden", "{}", Refusal::Forbidden),
        ("429 Too Many Requests", "{}", Refusal::RateLimited),
        ("507 Insufficient Storage", "{}", Refusal::Server),
        ("201 Created", "not json", Refusal::Malformed),
    ] {
        let (socket, origin) = stand();
        let server = std::thread::spawn(move || {
            let (mut reader, length) = head(socket.accept().unwrap().0);
            drain(&mut reader, length);
            answer(reader, status, body);
        });
        let refused = runtime()
            .block_on(send_file(
                &api(origin),
                bytes(1000),
                Arc::default(),
                Arc::default(),
            ))
            .unwrap_err();
        assert_eq!(refused, expected, "{status}");
        server.join().unwrap();
    }
    let missing = std::env::temp_dir().join(format!("stellarr-none-{}", crate::new_message_id()));
    let refused = runtime()
        .block_on(send_file(
            &api("http://127.0.0.1:9".into()),
            Source::Path(missing),
            Arc::default(),
            Arc::default(),
        ))
        .unwrap_err();
    assert_eq!(refused, Refusal::Unreadable);
}

#[test]
fn a_pasted_picture_becomes_a_png() {
    let rgba = [255, 0, 0, 255, 0, 0, 255, 128];
    let encoded = png(2, 1, &rgba).unwrap();
    let image = image::load_from_memory(&encoded).unwrap().into_rgba8();
    assert_eq!(image.dimensions(), (2, 1));
    assert_eq!(image.into_raw(), rgba);
    assert!(png(2, 2, &rgba).is_none());
}

#[test]
fn a_picture_becomes_a_png_when_it_is_sent() {
    let rgba: Vec<u8> = (0..64 * 64 * 4).map(|i| (i % 253) as u8).collect();
    let expected = png(64, 64, &rgba).unwrap();
    let size = expected.len();
    let (socket, origin) = stand();
    let server = std::thread::spawn(move || {
        let (mut reader, length) = head(socket.accept().unwrap().0);
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        assert!(
            body.windows(expected.len())
                .any(|w| w == expected.as_slice())
        );
        let text = String::from_utf8_lossy(&body[..400]);
        assert!(text.contains("filename=\"image.png\""), "{text}");
        assert!(text.contains("image/png"), "{text}");
        answer(reader, "201 Created", &attachment(size));
    });
    let picture = Source::Picture {
        width: 64,
        height: 64,
        rgba: rgba.into(),
    };
    // Its size is known only once the PNG is made.
    assert_eq!((picture.name().as_str(), picture.size()), (PICTURE, 0));
    let total = Arc::new(AtomicU64::new(0));
    let file = runtime()
        .block_on(send_file(
            &api(origin),
            picture,
            Arc::default(),
            total.clone(),
        ))
        .unwrap();
    assert_eq!(file.size, size as u64);
    assert_eq!(total.load(Ordering::Relaxed), size as u64);
    server.join().unwrap();
    // Pixels that do not fill the picture cannot be read.
    let broken = Source::Picture {
        width: 3,
        height: 3,
        rgba: vec![0; 4].into(),
    };
    let refused = runtime()
        .block_on(send_file(
            &api("http://127.0.0.1:9".into()),
            broken,
            Arc::default(),
            Arc::default(),
        ))
        .unwrap_err();
    assert_eq!(refused, Refusal::Unreadable);
}
