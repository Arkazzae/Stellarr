//! A stand-in for the activity helper that needs no browser engine, for tests
//! of the app's side. It speaks the same protocol: it paints a test pattern,
//! marks where the pointer went, asks the app one bridge question after
//! `Open` (a player's frame loads instead), repeats every reply, push, key,
//! wheel, text, focus, pointer lock, motion and full-screen exit it gets as
//! a console line, and plays one second of a 440 Hz tone. Text committed as
//! `fake:<what>` makes it ask what a page asks: `fake:lock` and
//! `fake:unlock` the pointer, `fake:full` and `fake:windowed` full screen,
//! `fake:copy <text>` the clipboard, `fake:open <address>` a new window, and
//! `fake:bridge <body>` the app; `fake:trouble <word>` brings what the app's
//! log hears of, with the word wherever a page could put one; `fake:fail` says
//! the frame did not load, and `fake:crash` ends it as a crash does. The `stellarr-engine-fake`
//! executable runs it as a process; [`crate::Engine::spawn_fake`] runs it on
//! a thread.

use crate::Sandbox;
use crate::frames::{Frames, Publisher};
use crate::link::Link;
use crate::wire::{self, FromHelper, Media, Pointer, Rect, ToHelper};
use std::f32::consts::TAU;
use std::io::{self, BufReader, BufWriter};

/// How the stand-in behaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// As described above.
    Normal,
    /// Connects and never says hello; it reads until the app lets go of the
    /// stream.
    Silent,
    /// Says hello, paints one frame after `Open` and drops the stream, as a
    /// helper that crashed would.
    Crash,
    /// As the helper on a system that refuses the engine's sandbox: ends
    /// before its hello when it must have one, and runs without one when it
    /// only tries.
    Refused,
    /// Says hello without a sandbox, whatever the app asked for.
    Bare,
}

struct Fake {
    publisher: Publisher,
    picture: Vec<u8>,
    width: u32,
    height: u32,
}

impl Fake {
    /// Diagonal bands of blue, green and red, BGRA, opaque.
    fn pattern(&mut self) {
        let (w, h) = (self.width as usize, self.height as usize);
        self.picture = vec![0; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let band = ((x + y) / 16) % 3;
                let mut px = [0u8, 0, 0, 255];
                px[band] = 200;
                self.picture[(y * w + x) * 4..][..4].copy_from_slice(&px);
            }
        }
    }

    fn publish(&mut self, dirty: Rect) -> Option<FromHelper> {
        // SAFETY: the picture holds width × height BGRA pixels.
        let sent = unsafe {
            self.publisher.paint(
                self.picture.as_ptr(),
                self.width as usize * 4,
                self.width,
                self.height,
                dirty,
            )
        };
        let (slot, dirty) = sent.ok()??;
        Some(FromHelper::Frame {
            slot,
            width: self.width,
            height: self.height,
            dirty,
        })
    }

    /// A white 8 × 8 square centred on the point.
    fn mark(&mut self, x: i32, y: i32) -> Rect {
        let rect = Rect::new((x - 4).max(0) as u32, (y - 4).max(0) as u32, 8, 8)
            .clamp(self.width, self.height);
        for row in rect.y..rect.y + rect.height {
            for col in rect.x..rect.x + rect.width {
                let at = (row as usize * self.width as usize + col as usize) * 4;
                self.picture[at..at + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        rect
    }
}

fn echo(text: String) -> FromHelper {
    FromHelper::Console {
        level: 0,
        source: "fake".into(),
        line: 0,
        text,
    }
}

/// What goes wrong in a page, with `word` as whatever may be somebody's.
fn troubles(word: &str) -> [FromHelper; 6] {
    let video = format!("https://rr1---sn-{word}.googlevideo.com/videoplayback");
    let console = |text: String| FromHelper::Console {
        level: 4,
        source: format!("https://{word}.example/{word}.js"),
        line: 7,
        text,
    };
    [
        console(word.into()),
        console(format!("Uncaught TypeError: {word}")),
        FromHelper::Missed {
            url: video,
            status: 403,
            code: 0,
        },
        FromHelper::Lost {
            url: format!("https://{word}.example/{word}"),
        },
        FromHelper::Media {
            url: format!("https://{word}.example/{word}"),
            player: 1,
            event: Media::Failed(vec![("PipelineStatus".into(), 3)]),
        },
        FromHelper::Unplayable { code: 5 },
    ]
}

/// Runs the stand-in over its end of the stream, painting into `frames` (the
/// app's picture file, opened), until the app sends `Close` or lets go of
/// the stream. A crash ends it with an error.
pub fn run(link: Link, frames: Frames, mode: Mode, sandbox: Sandbox) -> io::Result<()> {
    if mode == Mode::Refused && sandbox == Sandbox::On {
        return Ok(());
    }
    let mut reader = BufReader::new(link.reader);
    if mode == Mode::Silent {
        while wire::receive::<ToHelper>(&mut reader)?.is_some() {}
        return Ok(());
    }
    let mut fake = Fake {
        publisher: Publisher::new(frames),
        picture: Vec::new(),
        width: 64,
        height: 48,
    };
    let mut out = BufWriter::new(link.writer);
    let mut send = |m: FromHelper| wire::send(&mut out, &m);
    send(FromHelper::Hello {
        protocol: wire::PROTOCOL,
        engine: "fake".into(),
        sandbox: sandbox != Sandbox::Off && !matches!(mode, Mode::Refused | Mode::Bare),
    })?;
    let mut shown = String::new();
    while let Some(message) = wire::receive::<ToHelper>(&mut reader)? {
        match message {
            ToHelper::Start { .. } => {}
            ToHelper::Open(open) => {
                send(FromHelper::Loaded {
                    url: format!("{}/_stellarr/host/index.html", open.origin),
                    status: 200,
                    main: true,
                })?;
                fake.pattern();
                if let Some(frame) = fake.publish(Rect::new(0, 0, fake.width, fake.height)) {
                    send(frame)?;
                }
                if mode == Mode::Crash {
                    return Err(io::Error::other("the fake helper crashed on purpose"));
                }
                send(if open.player {
                    FromHelper::Loaded {
                        url: open.src.clone(),
                        status: 200,
                        main: false,
                    }
                } else {
                    FromHelper::Bridge {
                        id: 1,
                        body: format!(
                            r#"{{"kind":"call","port":1,"input":{{"op":"open","src":{:?}}}}}"#,
                            open.src
                        ),
                    }
                })?;
                shown = open.src;
                send(FromHelper::AudioStart {
                    rate: 48000,
                    channels: 2,
                })?;
                for packet in 0..100i64 {
                    let samples = (0..480)
                        .flat_map(|i| {
                            let t = (packet * 480 + i) as f32 / 48000.0;
                            let s = (TAU * 440.0 * t).sin() * 0.5;
                            [s, s]
                        })
                        .collect();
                    send(FromHelper::Audio {
                        pts: packet * 10,
                        channels: 2,
                        samples,
                    })?;
                }
                send(FromHelper::AudioStop)?;
            }
            ToHelper::Resize { width, height, .. } => {
                fake.width = width.max(1);
                fake.height = height.max(1);
                fake.pattern();
                if let Some(frame) = fake.publish(Rect::new(0, 0, width, height)) {
                    send(frame)?;
                }
            }
            ToHelper::Pointer { x, y, event, .. } => {
                if event == Pointer::Move {
                    send(FromHelper::Cursor(if x as u32 > fake.width / 2 {
                        2
                    } else {
                        0
                    }))?;
                }
                let dirty = fake.mark(x, y);
                if let Some(frame) = fake.publish(dirty) {
                    send(frame)?;
                }
            }
            ToHelper::Reply { id, ok, body } => send(FromHelper::Console {
                level: 0,
                source: "fake".into(),
                line: id as i32,
                text: format!("reply {ok} {body}"),
            })?,
            ToHelper::Push { body } => send(FromHelper::Console {
                level: 0,
                source: "fake".into(),
                line: 0,
                text: format!("push {body}"),
            })?,
            // As the helper does: what found every slot held goes out now.
            ToHelper::Release { slot } => {
                if fake.publisher.release(slot)
                    && let Some(frame) = fake.publish(Rect::default())
                {
                    send(frame)?;
                }
            }
            ToHelper::Key(key) => send(echo(format!(
                "key {:?} {} {} {}",
                key.kind, key.code, key.character, key.modifiers
            )))?,
            ToHelper::Wheel { x, y, dx, dy, .. } => send(echo(format!("wheel {x} {y} {dx} {dy}")))?,
            ToHelper::Compose { text, cursor } => send(echo(format!("compose {text} {cursor}")))?,
            ToHelper::Commit { text } => {
                let asked = match text.strip_prefix("fake:") {
                    Some("lock") => Some(FromHelper::PointerLock(true)),
                    Some("unlock") => Some(FromHelper::PointerLock(false)),
                    Some("full") => Some(FromHelper::Fullscreen(true)),
                    Some("windowed") => Some(FromHelper::Fullscreen(false)),
                    Some("fail") => Some(FromHelper::Failed {
                        url: shown.clone(),
                        code: -106,
                        text: "ERR_INTERNET_DISCONNECTED".into(),
                    }),
                    Some("crash") => {
                        return Err(io::Error::other("the fake helper crashed on purpose"));
                    }
                    Some(rest) => match rest.split_once(' ') {
                        Some(("copy", copied)) => Some(FromHelper::Clipboard {
                            text: copied.into(),
                        }),
                        // Its picture stays as it was, list or not.
                        Some(("list", at)) => {
                            let mut at = at.split(' ').map(|n| n.parse().unwrap_or(0));
                            let mut next = || at.next().unwrap_or(0);
                            Some(FromHelper::List(Rect::new(next(), next(), next(), next())))
                        }
                        Some(("open", url)) => Some(FromHelper::Popup { url: url.into() }),
                        Some(("trouble", word)) => {
                            for message in troubles(word) {
                                send(message)?
                            }
                            None
                        }
                        // The page asks the app something.
                        Some(("bridge", body)) => Some(FromHelper::Bridge {
                            id: 2,
                            body: body.into(),
                        }),
                        _ => None,
                    },
                    None => None,
                };
                send(echo(format!("commit {text}")))?;
                if let Some(asked) = asked {
                    send(asked)?;
                }
            }
            ToHelper::Paste { text } => send(echo(format!("paste {text}")))?,
            ToHelper::CancelComposition => send(echo("cancel".into()))?,
            ToHelper::Focus(on) => send(echo(format!("focus {on}")))?,
            ToHelper::PointerLock(on) => send(echo(format!("lock {on}")))?,
            ToHelper::Motion { dx, dy } => send(echo(format!("motion {dx} {dy}")))?,
            ToHelper::LeaveFullscreen => send(echo("leave-fullscreen".into()))?,
            ToHelper::Seen(seen) => send(echo(format!("seen {seen}")))?,
            ToHelper::Finger {
                number,
                x,
                y,
                event,
            } => send(echo(format!("finger {number} {event:?} {x} {y}")))?,
            ToHelper::Close => {
                send(FromHelper::Closed)?;
                break;
            }
        }
    }
    Ok(())
}
