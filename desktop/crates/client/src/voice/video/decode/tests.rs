use super::*;

/// Packs header fields most significant bit first, as VP9 reads them.
#[derive(Default)]
struct Writer(Vec<bool>);
impl Writer {
    fn put(mut self, n: u32, value: u32) -> Self {
        for i in (0..n).rev() {
            self.0.push(value >> i & 1 == 1);
        }
        self
    }
    fn bytes(self) -> Vec<u8> {
        let mut bits = self.0;
        // Room after the header, as the frame's data would follow it.
        bits.resize(bits.len().next_multiple_of(8) + 16, false);
        bits.chunks(8)
            .map(|c| c.iter().fold(0, |b, &bit| b << 1 | u8::from(bit)))
            .collect()
    }
}

/// A VP9 frame header up to its size: a profile, then what follows
/// `error_resilient_mode`.
fn vp9(profile: u32, key: bool, shown: bool, rest: impl FnOnce(Writer) -> Writer) -> Vec<u8> {
    let w = Writer::default()
        .put(2, 2)
        .put(1, profile & 1)
        .put(1, profile >> 1);
    let w = if profile == 3 { w.put(1, 0) } else { w };
    rest(
        w.put(1, 0)
            .put(1, u32::from(!key))
            .put(1, u32::from(shown))
            .put(1, 0),
    )
    .bytes()
}
fn vp9_key(profile: u32, (width, height): (u32, u32)) -> Vec<u8> {
    vp9(profile, true, true, |w| {
        let w = w.put(24, 0x49_83_42);
        let w = if profile >= 2 { w.put(1, 0) } else { w };
        let w = w.put(3, 1);
        let w = if profile == 1 || profile == 3 {
            w.put(4, 0)
        } else {
            w.put(1, 0)
        };
        w.put(16, width - 1).put(16, height - 1)
    })
}
/// An inter frame that refreshes `refresh`, refers to slots 0, 1 and 2,
/// and takes its size from the `from`th of them, or gives `size`.
fn vp9_inter(refresh: u32, from: Option<u32>, size: (u32, u32)) -> Vec<u8> {
    vp9(0, false, true, |w| {
        let mut w = w.put(2, 0).put(8, refresh);
        for slot in 0..3 {
            w = w.put(3, slot).put(1, 0);
        }
        match from {
            Some(i) => (0..i).fold(w, |w, _| w.put(1, 0)).put(1, 1),
            None => w.put(3, 0).put(16, size.0 - 1).put(16, size.1 - 1),
        }
    })
}
fn vp8_key((width, height): (u32, u32)) -> Vec<u8> {
    let mut frame = vec![0x10, 0x02, 0x00, 0x9d, 0x01, 0x2a];
    // The top two bits of each side hold a scale, not the size.
    frame.extend((width as u16 | 0x4000).to_le_bytes());
    frame.extend((height as u16 | 0x8000).to_le_bytes());
    frame.extend([0; 8]);
    frame
}
const VP8_INTER: [u8; 6] = [0x31, 0x02, 0x00, 0x00, 0x00, 0x00];

fn header(key: bool, size: Option<(u32, u32)>) -> Option<Header> {
    Some(Header { key, size })
}

#[test]
fn vp8_sizes_come_from_key_frames() {
    let mut s = Sizer::default();
    assert_eq!(
        s.read(Codec::Vp8, &vp8_key((1280, 720))),
        header(true, Some((1280, 720)))
    );
    assert_eq!(s.read(Codec::Vp8, &VP8_INTER), header(false, None));
    // A key frame without its start code, or cut short, cannot be read.
    let mut broken = vp8_key((640, 360));
    broken[4] = 0;
    assert_eq!(s.read(Codec::Vp8, &broken), None);
    assert_eq!(s.read(Codec::Vp8, &vp8_key((640, 360))[..7]), None);
    assert_eq!(s.read(Codec::Vp8, &[]), None);
}

#[test]
fn vp9_sizes_follow_key_frames_references_and_explicit_sizes() {
    let mut s = Sizer::default();
    // Joined between key frames: the reference is unknown.
    assert_eq!(s.read(Codec::Vp9, &vp9_inter(1, Some(0), (0, 0))), None);
    for profile in 0..4 {
        assert_eq!(
            s.read(Codec::Vp9, &vp9_key(profile, (1920, 1080))),
            header(true, Some((1920, 1080))),
            "profile {profile}"
        );
    }
    let at = |s: &mut Sizer, frame: &[u8]| s.read(Codec::Vp9, frame).and_then(|h| h.size);
    assert_eq!(
        at(&mut s, &vp9_inter(0, Some(2), (0, 0))),
        Some((1920, 1080))
    );
    // An inter frame at a new size, kept in slot 1, then referred to.
    assert_eq!(
        s.read(Codec::Vp9, &vp9_inter(0b10, None, (960, 540))),
        header(false, Some((960, 540)))
    );
    assert_eq!(at(&mut s, &vp9_inter(0, Some(1), (0, 0))), Some((960, 540)));
    assert_eq!(
        at(&mut s, &vp9_inter(0, Some(0), (0, 0))),
        Some((1920, 1080))
    );
    // An intra-only frame gives its size but starts no decoder.
    let intra = vp9(0, false, false, |w| {
        w.put(1, 1)
            .put(2, 0)
            .put(24, 0x49_83_42)
            .put(8, 1)
            .put(16, 639)
            .put(16, 359)
    });
    assert_eq!(s.read(Codec::Vp9, &intra), header(false, Some((640, 360))));
    assert_eq!(at(&mut s, &vp9_inter(0, Some(0), (0, 0))), Some((640, 360)));
    // Showing an earlier frame shows it at its size.
    let shown = Writer::default()
        .put(2, 2)
        .put(2, 0)
        .put(1, 1)
        .put(3, 1)
        .bytes();
    assert_eq!(s.read(Codec::Vp9, &shown), header(false, Some((960, 540))));
    // Not a VP9 frame at all.
    assert_eq!(s.read(Codec::Vp9, &[0x00, 0x00]), None);
    assert_eq!(s.read(Codec::Opus, &vp9_key(0, (2, 2))), None);
}

#[test]
fn vp9_superframes_are_read_frame_by_frame() {
    let mut s = Sizer::default();
    let key = vp9_key(0, (1280, 720));
    let inter = vp9_inter(0b100, None, (640, 360));
    let marker = 0b1100_0001;
    let mut packet = [key.clone(), inter.clone()].concat();
    packet.extend([marker, key.len() as u8, inter.len() as u8, marker]);
    // The first frame says whether a decoder can start, the last its size.
    assert_eq!(s.read(Codec::Vp9, &packet), header(true, Some((640, 360))));
    assert_eq!(superframe(&packet), vec![&key[..], &inter[..]]);
    // An index whose sizes overrun the packet reads as nothing.
    let mut broken = packet.clone();
    let n = broken.len();
    broken[n - 2] = 200;
    assert!(superframe(&broken).is_empty());
    assert_eq!(s.read(Codec::Vp9, &broken), None);
    // A last byte that only looks like a marker leaves the packet whole.
    let mut plain = key.clone();
    plain.push(marker);
    assert_eq!(superframe(&plain), vec![&plain[..]]);
}

/// Runs where FFmpeg is missing, as on the test machine, so no decoder
/// starts: a track that starts between key frames asks for one, at most
/// every half second, and a decoder that will not start waits its time
/// without asking.
#[test]
fn a_track_asks_for_a_key_frame_to_start_on() {
    let mut v = Viewer::new(Default::default());
    assert!(v.push(Codec::Vp8, &VP8_INTER, 0));
    assert!(!v.push(Codec::Vp8, &VP8_INTER, 0));
    v.asked = Some(Instant::now() - ASK);
    assert!(v.push(Codec::Vp8, &VP8_INTER, 0));
    assert!(!v.push(Codec::Vp8, &[], 0) && v.picture().is_none());
    if command().is_ok() {
        return;
    }
    v.asked = None;
    assert!(!v.push(Codec::Vp8, &vp8_key((640, 360)), 0));
    assert!(v.decoder.is_none() && v.retry.is_some());
    assert!(!v.push(Codec::Vp8, &VP8_INTER, 0));
}

/// A decoder whose FFmpeg ended, after showing pictures or before.
fn ended(shown: bool) -> Decoder {
    let (input, _) = mpsc::sync_channel(QUEUE);
    let shared = Arc::new(Shared::new(Stream::new(Default::default())));
    shared.ended.store(true, Ordering::Release);
    Decoder {
        process: None,
        codec: Codec::Vp8,
        size: (640, 360),
        input,
        shared,
        waiting: None,
        shown,
    }
}

/// A decoder that never gave a picture is not started again on every key
/// frame, nor are key frames asked for it; one that did starts again on
/// the next key frame, asked for at once.
#[test]
fn a_decoder_that_never_showed_a_picture_waits_before_the_next() {
    let mut v = Viewer::new(Default::default());
    v.decoder = Some(ended(false));
    assert!(v.picture().is_none());
    assert!(v.decoder.is_none() && v.retry.is_some());
    assert!(!v.push(Codec::Vp8, &VP8_INTER, 0));
    assert!(!v.push(Codec::Vp8, &vp8_key((640, 360)), 0) && v.decoder.is_none());

    let mut v = Viewer::new(Default::default());
    v.decoder = Some(ended(false));
    assert!(!v.push(Codec::Vp8, &VP8_INTER, 0));
    assert!(v.decoder.is_none() && v.retry.is_some());

    let mut v = Viewer::new(Default::default());
    v.decoder = Some(ended(true));
    assert!(v.picture().is_none());
    assert!(v.decoder.is_none() && v.retry.is_none());
    assert!(v.push(Codec::Vp8, &VP8_INTER, 0));

    let mut v = Viewer::new(Default::default());
    v.decoder = Some(ended(true));
    assert!(v.push(Codec::Vp8, &VP8_INTER, 0));
    assert!(v.decoder.is_none() && v.retry.is_none());
}

/// `count` frames of a moving test picture, or of one colour, encoded by
/// FFmpeg into IVF and split into frames.
fn encoded(codec: &str, source: &str, count: u32) -> Vec<Vec<u8>> {
    let mut cmd = command().unwrap();
    cmd.args(["-f", "lavfi", "-i", source, "-frames:v", &count.to_string()])
        .args([
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            codec,
            "-deadline",
            "realtime",
        ])
        .args(["-cpu-used", "8", "-b:v", "2M", "-g", "3000"])
        .args(["-f", "ivf", "pipe:1"]);
    let out = cmd.output().unwrap();
    let mut data = &out.stdout[32..];
    let mut frames = vec![];
    while data.len() >= 12 {
        let size = u32::from_le_bytes(data[..4].try_into().unwrap()) as usize;
        frames.push(data[12..12 + size].to_vec());
        data = &data[12 + size..];
    }
    assert_eq!(frames.len(), count as usize);
    frames
}

fn wait(v: &mut Viewer) -> Arc<Picture> {
    let start = Instant::now();
    loop {
        if let Some(p) = v.picture() {
            return p;
        }
        assert!(start.elapsed() < Duration::from_secs(5), "no picture");
        thread::sleep(Duration::from_millis(1));
    }
}

fn middle(p: &Picture) -> [u8; 3] {
    let [y, u, v] = p.planes();
    let (w, h) = (p.width() as usize, p.height() as usize);
    let c = (h / 4) * w.div_ceil(2) + w / 4;
    [y[(h / 2) * w + w / 2], u[c], v[c]]
}

/// Red, then a key frame at the thumbnail's size in blue: each is shown at
/// its own size, from a decoder started for it.
#[test]
#[ignore = "needs FFmpeg (STELLARR_FFMPEG); synthetic frames only"]
fn synthetic_video_decodes_at_the_stream_size() {
    for codec in ["libvpx", "libvpx-vp9"] {
        let kind = if codec == "libvpx" {
            Codec::Vp8
        } else {
            Codec::Vp9
        };
        let large = encoded(codec, "color=red:s=1280x720:r=30", 6);
        let small = encoded(codec, "color=blue:s=320x180:r=30", 6);
        let mut v = Viewer::new(Default::default());
        // Between key frames: asked for one, nothing started.
        assert!(v.push(kind, &large[1], 0) && v.decoder.is_none());
        // A push that starts a decoder runs on the call's tick.
        let started = Instant::now();
        assert!(!v.push(kind, &large[0], 0), "{codec}");
        let opened = started.elapsed();
        let first = wait(&mut v);
        assert_eq!((first.width(), first.height()), (1280, 720));
        let [y, u, red] = middle(&first);
        assert!(y.abs_diff(81) < 6 && u.abs_diff(90) < 6 && red.abs_diff(240) < 6);
        for frame in &large[1..] {
            assert!(!v.push(kind, frame, 0));
        }
        let mut last = wait(&mut v);
        assert_eq!(last.stream(), first.stream());
        assert!(last.serial() > first.serial());
        // The same size again keeps its decoder.
        assert!(!v.push(kind, &large[0], 0));
        let started = Instant::now();
        assert!(!v.push(kind, &small[0], 0), "{codec}");
        let reopened = started.elapsed();
        eprintln!(
            "{codec}: a push that starts a decoder {opened:?}, one that restarts it {reopened:?}"
        );
        for frame in &small[1..] {
            assert!(!v.push(kind, frame, 0), "{codec}");
        }
        let start = Instant::now();
        while last.width() != 320 {
            assert!(start.elapsed() < Duration::from_secs(5));
            last = wait(&mut v);
        }
        assert_eq!((last.height(), last.stream()), (180, first.stream()));
        let [y, blue, _] = middle(&last);
        assert!(y.abs_diff(41) < 6 && blue.abs_diff(240) < 6, "{codec}");
    }
}

/// What a picture costs at 720p30 and 1080p30: the decoder's processor
/// time per frame, the time from a frame in to its picture out, and a
/// poll's. The frames go in at the stream's rate.
#[test]
#[ignore = "needs FFmpeg (STELLARR_FFMPEG); measures decoding"]
fn synthetic_video_cost_per_frame() {
    let ticks = |pid: u32| {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        let fields: Vec<&str> = stat.rsplit(')').next().unwrap_or("").split(' ').collect();
        fields.get(12..14).map_or(0, |f| {
            f.iter().map(|v| v.parse::<u64>().unwrap_or(0)).sum::<u64>()
        })
    };
    for (codec, size) in [
        ("libvpx", "1280x720"),
        ("libvpx", "1920x1080"),
        ("libvpx-vp9", "1280x720"),
        ("libvpx-vp9", "1920x1080"),
    ] {
        let kind = if codec == "libvpx" {
            Codec::Vp8
        } else {
            Codec::Vp9
        };
        let frames = encoded(codec, &format!("testsrc2=s={size}:r=30"), 150);
        let mut v = Viewer::new(Default::default());
        assert!(!v.push(kind, &frames[0], 0));
        wait(&mut v);
        let pid = {
            let decoder = v.decoder.as_ref().unwrap();
            let children = decoder.process.as_ref().unwrap().0.children.lock().unwrap();
            children.codec.as_ref().unwrap().id()
        };
        let before = ticks(pid);
        let (mut latency, mut polls) = (vec![], vec![]);
        let start = Instant::now();
        for (n, frame) in frames.iter().enumerate().skip(1) {
            let due = start + Duration::from_secs_f64(n as f64 / 30.);
            thread::sleep(due.saturating_duration_since(Instant::now()));
            let sent = Instant::now();
            assert!(!v.push(kind, frame, 0));
            loop {
                let t = Instant::now();
                let picture = v.picture();
                polls.push(t.elapsed());
                if picture.is_some() {
                    latency.push(sent.elapsed());
                    break;
                }
                assert!(sent.elapsed() < Duration::from_secs(2));
                thread::sleep(Duration::from_micros(200));
            }
        }
        let hz = 100.;
        let cpu_ms = (ticks(pid) - before) as f64 * 1000. / hz / (frames.len() - 1) as f64;
        latency.sort();
        polls.sort();
        let p = |v: &[Duration], q: usize| v[q * (v.len() - 1) / 100];
        eprintln!(
            "{codec} {size}: decoder {cpu_ms:.2} ms cpu/frame, frame to picture p50 {:?} p95 {:?}, poll p50 {:?} p99 {:?}, {} bytes/picture",
            p(&latency, 50),
            p(&latency, 95),
            p(&polls, 50),
            p(&polls, 99),
            {
                let (w, h) = size.split_once('x').unwrap();
                Picture::size(w.parse().unwrap(), h.parse().unwrap())
            }
        );
        // Each picture comes out before the next frame goes in, or the
        // stream shows fewer pictures than it sends.
        let frame = Duration::from_secs(1) / 30;
        assert!(p(&latency, 50) < frame, "{codec} {size}");
    }
}

/// What a display of 60 Hz shows of 60 pictures a second that are sent
/// every 20 ms and decoded at their rate: read at a tick of 20 ms and shown
/// as they come, and handed over at once and shown in their time.
#[test]
#[ignore = "needs FFmpeg (STELLARR_FFMPEG); measures decoding"]
fn synthetic_video_is_seen_at_its_rate() {
    let second = Duration::from_secs(1);
    let refresh = second / 60;
    let tick = Duration::from_millis(20);
    for (codec, kind) in [("libvpx", Codec::Vp8), ("libvpx-vp9", Codec::Vp9)] {
        let frames = encoded(codec, "testsrc2=s=1280x720:r=60", 480);
        let mut v = Viewer::new(Default::default());
        assert!(!v.push(kind, &frames[0], 0));
        let first = wait(&mut v);
        let mut ways = [false, true].map(|timed| (timed, Reel::new(first.clone()), vec![]));
        let start = Instant::now();
        let (mut sent, mut read, mut drawn) = (1, 0, 0);
        let mut newest = None;
        while start.elapsed() < 8 * second {
            while sent < frames.len() {
                let taken = second * sent as u32 / 60;
                let goes = tick * taken.div_duration_f64(tick).ceil() as u32;
                if start.elapsed() < goes {
                    break;
                }
                assert!(!v.push(kind, &frames[sent], taken.as_micros() as u64));
                sent += 1;
            }
            if let Some(picture) = v.picture() {
                ways[1].1.put(picture.clone());
                newest = Some(picture);
            }
            if start.elapsed() >= tick * read {
                read += 1;
                if let Some(p) = newest.take() {
                    let data = p.data().clone();
                    let untimed = Picture::new(p.width(), p.height(), data, p.stream());
                    ways[0].1.put(Arc::new(untimed.unwrap()));
                }
            }
            if start.elapsed() >= refresh * drawn {
                let now = start + refresh * drawn;
                drawn += 1;
                for (_, reel, seen) in &mut ways {
                    reel.turn(now);
                    if seen.last().is_none_or(|(p, _)| p != reel.shown()) {
                        seen.push((reel.shown().clone(), drawn));
                    }
                }
            }
            thread::sleep(Duration::from_micros(300));
        }
        let rates = ways.map(|(timed, _, seen)| {
            // Past the first second, and all of them at one refresh each.
            let seen: Vec<_> = seen.iter().filter(|(_, at)| *at > 60).collect();
            let even = seen.windows(2).filter(|w| w[1].1 == w[0].1 + 1).count();
            let rate = seen.len() as f64 / 7.;
            let way = if timed { "in their time" } else { "at the tick" };
            eprintln!(
                "{codec} 1280x720, 60 pictures a second read {way}: {rate:.1} a second seen, {:.1} % for one refresh",
                100. * even as f64 / seen.len() as f64
            );
            rate
        });
        assert!(rates[1] >= rates[0], "{codec}: {rates:?}");
    }
}
