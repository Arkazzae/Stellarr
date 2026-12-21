use super::*;
use stellarr_client::{
    Compose,
    chat_ops::{
        Attachment, Op, ResultView,
        agenda::{Request, View, utc_after},
        uploads::{Source, png},
    },
    voice::clip,
};

/// Waits for the chip's upload to end and gives the server's file, with
/// the last byte count the worker reported for it.
pub(super) async fn uploaded(reader: &mut Reader, chip: u64) -> (Attachment, u64) {
    let counted = std::cell::Cell::new(0);
    let file = std::cell::RefCell::new(None);
    reader
        .wait(|event, r| match event {
            Event::Chat(
                id,
                ResultView::ChipProgress {
                    chip: c,
                    sent,
                    total,
                },
            ) if *c == chip => {
                assert_eq!(id, &r.channel);
                assert!(sent <= total, "{sent} of {total}");
                assert!(*sent >= counted.get(), "the count went back");
                counted.set(*sent);
                false
            }
            Event::Chat(_, ResultView::ChipFailed { chip: c, refusal }) if *c == chip => {
                panic!("upload refused: {refusal:?}")
            }
            Event::Chat(id, ResultView::ChipReady { chip: c, file: f }) if *c == chip => {
                assert_eq!(id, &r.channel);
                file.replace(Some((**f).clone()));
                true
            }
            _ => false,
        })
        .await;
    (file.into_inner().unwrap(), counted.get())
}

/// The composer's chips against the real upload route: a file from disk and
/// a pasted picture upload on their own, report their bytes, and go out with
/// a post, a reply and a scheduled message by their ids.
#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API"]
async fn composer_chips_upload_and_send() {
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
    let channel = reader.channel.clone();
    // Large enough to take more than one frame of the counted body.
    let path = server.dir.join("chart.png");
    let mut picture = image::RgbImage::new(640, 480);
    for (x, y, px) in picture.enumerate_pixels_mut() {
        *px = image::Rgb([(x * 7 + y) as u8, (y * 13) as u8, (x ^ y) as u8]);
    }
    picture.save(&path).unwrap();
    let size = fs::metadata(&path).unwrap().len();
    assert!(size > 64 * 1024, "{size}");
    assert!(reader.client.command(Command::Chat(
        channel.clone(),
        Op::Attach(1, Source::Path(path.clone()))
    )));
    let (disk, counted) = uploaded(&mut reader, 1).await;
    assert_eq!((disk.size, counted), (size, size));
    assert_eq!(disk.name, "chart.png");
    assert_eq!((disk.width, disk.height), (Some(640), Some(480)));
    assert!(
        stellarr_client::images::placeholder::decode(disk.placeholder.as_deref().unwrap())
            .is_some()
    );
    // A picture from the clipboard has no file behind it.
    let pasted = png(2, 2, &[200; 16]).unwrap();
    let length = pasted.len() as u64;
    assert!(reader.client.command(Command::Chat(
        channel.clone(),
        Op::Attach(
            2,
            Source::Bytes {
                name: "image.png".into(),
                data: pasted.into(),
            }
        )
    )));
    let (clip, counted) = uploaded(&mut reader, 2).await;
    assert_eq!((clip.size, counted), (length, length));
    assert!(clip.content_type.starts_with("image/"));
    let compose = |content: &str, mode, attachments| Command::Compose {
        channel_id: channel.clone(),
        mode,
        content: content.into(),
        client_message_id: new_message_id(),
        attachments,
    };
    assert!(reader.client.command(compose(
        "two files",
        Compose::Post,
        vec![disk.id.clone(), clip.id.clone()]
    )));
    reader
        .wait(|_, r| {
            r.rows.iter().any(|m| {
                m.content == "two files"
                    && m.attachments.len() == 2
                    && [&disk.id, &clip.id]
                        .iter()
                        .all(|id| m.attachments.iter().any(|a| &a.id == *id))
            })
        })
        .await;
    let root = reader
        .rows
        .iter()
        .find(|m| m.content == "two files")
        .unwrap()
        .id
        .clone();
    // Files alone, with no words, answer the post.
    assert!(reader.client.command(Command::Chat(
        channel.clone(),
        Op::Attach(3, Source::Path(path.clone()))
    )));
    let (third, _) = uploaded(&mut reader, 3).await;
    assert!(reader.client.command(compose(
        "",
        Compose::Reply(root.clone()),
        vec![third.id.clone()]
    )));
    reader
        .wait(|_, r| {
            r.rows.iter().any(|m| {
                m.reply_to.as_ref().is_some_and(|q| q.id == root)
                    && m.attachments.len() == 1
                    && m.attachments[0].id == third.id
            })
        })
        .await;
    // A file the composer already holds goes out later with its caption.
    assert!(reader.client.command(Command::Chat(
        channel.clone(),
        Op::Attach(4, Source::Path(path.clone()))
    )));
    let (later, _) = uploaded(&mut reader, 4).await;
    reader
        .operation(
            Op::Agenda(Request::Attached(
                vec![later.id.clone()],
                "with a file".into(),
                utc_after(90),
            )),
            |r| matches!(r, ResultView::Agenda(View::Changed(..))),
        )
        .await;
    // Or as a reply: the saved message answers the same root, or the
    // worker refuses it.
    assert!(reader.client.command(Command::Chat(
        channel.clone(),
        Op::Attach(8, Source::Path(path.clone()))
    )));
    let (answer, _) = uploaded(&mut reader, 8).await;
    let files = Request::Attached(
        vec![answer.id.clone()],
        "a reply with a file".into(),
        utc_after(95),
    );
    // Under a number, as the composer sends it, the answer comes back
    // under the same number; anything but a message for later is refused
    // there.
    let reply = Op::ThreadPost(root.clone(), Box::new(Op::Agenda(files)));
    reader
        .operation(Op::Tagged(3, Box::new(reply)), |r| {
            matches!(r, ResultView::Tagged(3, view)
                if matches!(**view, ResultView::Agenda(View::Changed(..))))
        })
        .await;
    reader
        .operation(
            Op::Tagged(4, Box::new(Op::Pins)),
            |r| matches!(r, ResultView::Tagged(4, view) if matches!(**view, ResultView::Error(_))),
        )
        .await;
    // A removed chip's upload ends with nothing reported for it, and the
    // next chip still uploads.
    assert!(reader.client.command(Command::Chat(
        channel.clone(),
        Op::Attach(5, Source::Path(path.clone()))
    )));
    assert!(
        reader
            .client
            .command(Command::Chat(channel.clone(), Op::Detach(5)))
    );
    assert!(reader.client.command(Command::Chat(
        channel.clone(),
        Op::Attach(6, Source::Path(path))
    )));
    reader
        .wait(|event, _| match event {
            Event::Chat(_, ResultView::ChipReady { chip: 5, .. })
            | Event::Chat(_, ResultView::ChipFailed { chip: 5, .. }) => {
                panic!("a removed chip reported")
            }
            Event::Chat(_, ResultView::ChipReady { chip: 6, .. }) => true,
            _ => false,
        })
        .await;
    // A photo brings a smaller copy, and a video its length, size and first
    // picture, all of which the server checks before it keeps the file.
    let photo = server.dir.join("photo.jpg");
    // Smooth, as photos are: a smaller copy of hard edges saves nothing.
    image::RgbImage::from_fn(2400, 1600, |x, y| {
        image::Rgb([(x / 10) as u8, (y / 7) as u8, ((x + y) / 16) as u8])
    })
    .save(&photo)
    .unwrap();
    assert!(reader.client.command(Command::Chat(
        channel.clone(),
        Op::Attach(9, Source::Path(photo))
    )));
    let (photo, _) = uploaded(&mut reader, 9).await;
    assert_eq!((photo.width, photo.height), (Some(2400), Some(1600)));
    assert!(photo.preview_url.is_some());
    if clip::ffmpeg_available() {
        let film = server.dir.join("film.webm");
        fs::rename(clip::synthetic(&server.dir, 2).unwrap(), &film).unwrap();
        assert!(reader.client.command(Command::Chat(
            channel.clone(),
            Op::Attach(10, Source::Path(film))
        )));
        let (film, _) = uploaded(&mut reader, 10).await;
        assert_eq!((film.width, film.height), (Some(320), Some(180)));
        assert!((film.duration().unwrap() - 2.).abs() < 0.2);
        assert!(film.poster_url.is_some());
    }
    // A file that is not there is refused here, before any request.
    let missing = server.dir.join("missing.png");
    assert!(reader.client.command(Command::Chat(
        channel.clone(),
        Op::Attach(7, Source::Path(missing))
    )));
    reader
        .wait(|event, _| {
            matches!(event, Event::Chat(_, ResultView::ChipFailed { chip: 7, refusal })
                if *refusal == stellarr_client::chat_ops::uploads::Refusal::Unreadable)
        })
        .await;
}
