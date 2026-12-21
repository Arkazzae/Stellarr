//! The sound files here are 0.4 s of tones or less, made with FFmpeg from
//! `aevalsrc` and, for Vorbis, with libvorbis: in the stereo ones 440 Hz at
//! 0.5 on the left and 1000 Hz at 0.25 on the right, at 44.1 kHz, or 48 for
//! Opus; in the 5.1 ones a tone at 0.2 on each channel, `SURROUND`. The
//! HE-AAC one, version 2 from macOS's encoder, is 0.6 s of the stereo tones.
use super::*;

/// The 5.1 files' tones: front left and right, centre, low, left and right.
pub(in crate::voice) const SURROUND: [f32; 6] = [300., 500., 700., 60., 1100., 1300.];

fn all(bytes: &[u8]) -> Vec<Pair> {
    let mut out = Vec::new();
    read(bytes, 0., |pairs| {
        out.extend_from_slice(pairs);
        Ok(())
    })
    .unwrap();
    out
}

/// How strong `hz` is on one side, away from the ends.
pub(in crate::voice) fn tone(pairs: &[Pair], side: usize, hz: f32) -> f32 {
    let middle = &pairs[pairs.len() / 8..pairs.len() * 7 / 8];
    // Whole tenths of a second hold whole periods of every tone here.
    let n = middle.len() / 4_800 * 4_800;
    let (mut s, mut c) = (0f64, 0f64);
    for (i, pair) in middle[..n].iter().enumerate() {
        let (sin, cos) = (std::f64::consts::TAU * f64::from(hz) * i as f64 / 48_000.).sin_cos();
        s += f64::from(pair[side]) * sin;
        c += f64::from(pair[side]) * cos;
    }
    ((s * s + c * c).sqrt() * 2. / n as f64) as f32
}

/// A WAV of 16-bit frames; with a `mask` it says where its channels are.
pub(in crate::voice) fn wave(hz: u32, mask: Option<u32>, frames: &[Vec<f32>]) -> Vec<u8> {
    let channels = frames[0].len() as u16;
    let mut format = Vec::new();
    format.extend(if mask.is_some() { 0xfffeu16 } else { 1 }.to_le_bytes());
    format.extend(channels.to_le_bytes());
    format.extend(hz.to_le_bytes());
    format.extend((hz * u32::from(channels) * 2).to_le_bytes());
    format.extend((channels * 2).to_le_bytes());
    format.extend(16u16.to_le_bytes());
    if let Some(mask) = mask {
        format.extend([22, 0, 16, 0]);
        format.extend(mask.to_le_bytes());
        format.extend(b"\x01\0\0\0\0\0\x10\0\x80\0\0\xaa\0\x38\x9b\x71");
    }
    let data: Vec<u8> = frames
        .iter()
        .flatten()
        .flat_map(|x| ((x * 32_767.).round() as i16).to_le_bytes())
        .collect();
    let mut out = b"RIFF".to_vec();
    out.extend((4 + 8 + format.len() as u32 + 8 + data.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend((format.len() as u32).to_le_bytes());
    out.extend(format);
    out.extend(b"data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    out
}

/// `tones` on as many channels, each at 0.2.
pub(in crate::voice) fn tones(hz: u32, seconds: f32, tones: &[f32]) -> Vec<Vec<f32>> {
    (0..(seconds * hz as f32) as usize)
        .map(|i| {
            let t = i as f32 / hz as f32;
            let at = |f: &f32| (std::f32::consts::TAU * f * t).sin() * 0.2;
            tones.iter().map(at).collect()
        })
        .collect()
}

/// Within half a decibel, and silence under -40 dB, as a lossy encoder
/// leaves them.
#[track_caller]
pub(in crate::voice) fn near(name: &str, heard: f32, expected: f32) {
    assert!(
        (heard - expected).abs() <= 0.05 * expected + 0.008,
        "{name}: {heard} against {expected}"
    );
}

#[test]
fn every_format_keeps_left_and_right_apart_at_their_levels() {
    let files: [(&str, &[u8]); 7] = [
        ("Vorbis in WebM", include_bytes!("stereo-vorbis.webm")),
        ("Vorbis in Ogg", include_bytes!("stereo-vorbis.ogg")),
        ("Opus", include_bytes!("stereo-opus.ogg")),
        ("ALAC", include_bytes!("stereo-alac.m4a")),
        ("AAC", include_bytes!("stereo-aac.m4a")),
        ("MP3", include_bytes!("stereo.mp3")),
        ("WAV", &{
            let mut frames = tones(44_100, 0.4, &[440., 1000.]);
            for frame in &mut frames {
                *frame = vec![frame[0] * 2.5, frame[1] * 1.25];
            }
            wave(44_100, None, &frames)
        }),
    ];
    for (name, bytes) in files {
        let pairs = all(bytes);
        let seconds = pairs.len() as f32 / 48_000.;
        assert!((0.39..0.47).contains(&seconds), "{name}: {seconds} s");
        near(name, tone(&pairs, 0, 440.), 0.5);
        near(name, tone(&pairs, 1, 1000.), 0.25);
        // The other side's tone stays off this one.
        near(name, tone(&pairs, 0, 1000.), 0.);
        near(name, tone(&pairs, 1, 440.), 0.);
    }
}

#[test]
fn mono_plays_on_both_sides_at_its_own_level() {
    for hz in [48_000, 44_100, 16_000] {
        let pairs = all(&wave(hz, None, &tones(hz, 0.5, &[440.])));
        assert_eq!(pairs.len(), 24_000, "{hz} Hz: as long as the file");
        assert!(pairs.iter().all(|[l, r]| l == r));
        near("mono", tone(&pairs, 0, 440.), 0.2);
    }
}

#[track_caller]
pub(in crate::voice) fn mixed_down(name: &str, pairs: &[Pair]) {
    let [left, right, centre, low, by_left, by_right] = SURROUND;
    for (side, own, by, other) in [
        (0, left, by_left, [right, by_right]),
        (1, right, by_right, [left, by_left]),
    ] {
        near(name, tone(pairs, side, own), 0.2);
        for hz in [centre, low, by] {
            near(name, tone(pairs, side, hz), 0.2 * HALF);
        }
        for hz in other {
            near(name, tone(pairs, side, hz), 0.);
        }
    }
}

#[test]
fn more_channels_are_mixed_down_as_in_chrome() {
    mixed_down("Opus", &all(include_bytes!("surround-opus.ogg")));
    mixed_down("ALAC", &all(include_bytes!("surround-alac.m4a")));
    let frames = tones(48_000, 0.4, &SURROUND);
    mixed_down("WAV", &all(&wave(48_000, None, &frames)));
    // The same with its channels at the back and at the sides.
    for mask in [0x3f, 0x60f] {
        mixed_down("WAV by position", &all(&wave(48_000, Some(mask), &frames)));
    }
    // Four channels with no layout are two in front and two behind.
    let pairs = all(&wave(48_000, None, &tones(48_000, 0.4, &SURROUND[..4])));
    near("quad", tone(&pairs, 0, SURROUND[0]), 0.2);
    near("quad", tone(&pairs, 0, SURROUND[2]), 0.2 * HALF);
    near("quad", tone(&pairs, 0, SURROUND[3]), 0.);
    near("quad", tone(&pairs, 1, SURROUND[3]), 0.2 * HALF);
}

#[test]
fn a_part_of_he_aac_is_played_only_for_want_of_the_whole() {
    let file = include_bytes!("stereo-he-aac.m4a");
    let mut heard = 0;
    let refused = symphonia(file, false, &mut |pairs, _| {
        heard += pairs.len();
        Ok(())
    });
    assert_eq!((refused, heard), (Err(BAD), 0));
    // The plain part: both tones on both sides.
    let mut part = Vec::new();
    symphonia(file, true, &mut |pairs, _| {
        part.extend_from_slice(pairs);
        Ok(())
    })
    .unwrap();
    assert!(part.iter().all(|[l, r]| l == r) && !part.is_empty());
    // Plain AAC may say that nothing more follows.
    assert!(!hides_he_aac(&[0x12, 0x10, 0x56, 0xe5, 0]));
    assert!(!hides_he_aac(&[0x12, 0x10]));
}

#[test]
fn a_long_file_keeps_its_length_and_both_sides_in_step() {
    const SECONDS: usize = 60;
    let click = |frames: &mut [Vec<f32>], at: usize, side: usize| frames[at][side] = 0.9;
    let mut frames = vec![vec![0.; 2]; SECONDS * 44_100];
    // Clicks at half a second and at 59.5 s, on both sides there.
    click(&mut frames, 22_050, 0);
    click(&mut frames, 59 * 44_100 + 22_050, 0);
    click(&mut frames, 59 * 44_100 + 22_050, 1);
    let pairs = all(&wave(44_100, None, &frames));
    assert_eq!(pairs.len(), SECONDS * 48_000);
    let peak = |range: std::ops::Range<usize>, side: usize| {
        let loudest = |a: &usize, b: &usize| pairs[*a][side].total_cmp(&pairs[*b][side]);
        range.max_by(loudest).unwrap()
    };
    let last = 59 * 48_000;
    assert_eq!(peak(0..48_000, 0), 24_000);
    assert_eq!(peak(last..last + 48_000, 0), last + 24_000);
    assert_eq!(peak(last..last + 48_000, 1), last + 24_000);
    assert!(pairs[..last].iter().all(|[_, r]| *r == 0.));
}

#[test]
fn reading_from_a_point_gives_what_plays_there() {
    for hz in [48_000, 44_100] {
        let file = wave(hz, None, &tones(hz, 0.5, &[440., 1000.]));
        let whole = all(&file);
        let mut rest = Vec::new();
        read(&file, 0.2, |pairs| {
            rest.extend_from_slice(pairs);
            Ok(())
        })
        .unwrap();
        assert_eq!(rest.len(), 14_400, "{hz} Hz");
        // Past the filter's start, sample for sample.
        for (a, b) in rest.iter().zip(&whole[9_600..]).skip(100) {
            assert!((a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3);
        }
    }
}

#[test]
fn a_stop_ends_the_reading_and_what_is_no_sound_is_refused() {
    let file = wave(48_000, None, &tones(48_000, 0.5, &[440.]));
    let mut blocks = 0;
    let stopped = read(&file, 0., |_| {
        blocks += 1;
        Err("stop")
    });
    assert_eq!((stopped, blocks), (Err("stop"), 1));
    assert!(read(b"not a sound", 0., |_| Ok(())).is_err());
    assert!(read(&file[..40], 0., |_| Ok(())).is_err());
}
