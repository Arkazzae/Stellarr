//! A stand-in for the activity helper that needs no browser engine. It speaks
//! the same protocol: it paints a test pattern, marks where the pointer went,
//! asks the app one bridge question after `Open`, repeats every reply and
//! push it gets as a console line, and plays one second of a 440 Hz tone.
//! With the switch `fake-silent` it opens the stream and never says hello.

use std::f32::consts::TAU;
use std::io::{BufReader, BufWriter};
use stellarr_engine::frames::{Frames, Publisher};
use stellarr_engine::wire::{self, FromHelper, Pointer, Rect, ToHelper};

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

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let link = stellarr_engine::link::connect(&args)?;
    let path = args
        .iter()
        .find_map(|a| a.strip_prefix("--stellarr-frames="))
        .expect("--stellarr-frames");
    let mut fake = Fake {
        publisher: Publisher::new(Frames::open(path.as_ref())?),
        picture: Vec::new(),
        width: 64,
        height: 48,
    };
    if args.iter().any(|a| a == "--stellarr-switch=fake-silent") {
        // Connected but mute: the app has to give up and stop this process.
        std::thread::sleep(std::time::Duration::from_secs(2));
        if let Some(profile) = args
            .iter()
            .find_map(|a| a.strip_prefix("--stellarr-profile="))
        {
            std::fs::create_dir_all(profile)?;
            std::fs::write(std::path::Path::new(profile).join("silent-alive"), "")?;
        }
        return Ok(());
    }
    let mut reader = BufReader::new(link.reader);
    let mut out = BufWriter::new(link.writer);
    let mut send = |m: FromHelper| wire::send(&mut out, &m);
    send(FromHelper::Hello {
        protocol: wire::PROTOCOL,
        engine: "fake".into(),
        sandbox: false,
    })?;
    while let Some(message) = wire::receive::<ToHelper>(&mut reader)? {
        match message {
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
                send(FromHelper::Bridge {
                    id: 1,
                    body: format!(
                        r#"{{"kind":"call","port":1,"input":{{"op":"open","src":{:?}}}}}"#,
                        open.src
                    ),
                })?;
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
            ToHelper::Release { slot } => {
                fake.publisher.release(slot);
            }
            ToHelper::Close => {
                send(FromHelper::Closed)?;
                break;
            }
            _ => {}
        }
    }
    Ok(())
}
