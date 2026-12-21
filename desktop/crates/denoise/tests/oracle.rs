//! The engines against the web's suppressor records
//! (`web/bench/voice/records/suppressor/`), which hold what the web's own
//! binaries make of each voice fixture. A fixture is rebuilt here, fed
//! through the engine as the web's wrapper feeds it, and digested as the
//! record digests it: the same digest is the same output, sample for sample.

mod fixtures;
mod record;

use stellarr_denoise::{Gtcrn, Rnnoise, Speex};

const SPEEX_RECORD: &str = include_str!("../../../../web/bench/voice/records/suppressor/speex.txt");
const RNNOISE_RECORD: &str =
    include_str!("../../../../web/bench/voice/records/suppressor/rnnoise.txt");
const GTCRN_RECORD: &str = include_str!("../../../../web/bench/voice/records/suppressor/gtcrn.txt");

/// What the web's worklet puts in front of RNNoise's output: the samples it
/// waits for before the first whole frame (`BUFFERING` in denoiser.ts).
const RNNOISE_BUFFERING: usize = 448;

/// What the web's GTCRN worklet puts in front of the library's output. It
/// hands a frame over in the render quantum that completes it and plays the
/// result out from that same quantum on, so a frame starts coming out five
/// quanta after it started coming in.
const GTCRN_BUFFERING: usize = 640;

/// One run of a record: the fixture's name and its lines, key and value.
struct Run {
    name: String,
    lines: Vec<(String, String)>,
}

impl Run {
    fn line(&self, key: &str) -> &str {
        self.lines
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, value)| value.as_str())
            .unwrap_or_else(|| panic!("{}: no {key} line", self.name))
    }
}

/// Each run of a record.
fn runs(record: &str) -> Vec<Run> {
    let mut runs = Vec::new();
    let mut lines = record.lines().peekable();
    while let Some(line) = lines.next() {
        let Some(name) = line.strip_prefix("run ") else {
            continue;
        };
        let mut run = Run {
            name: name.to_owned(),
            lines: Vec::new(),
        };
        while let Some(line) = lines.next_if(|line| line.starts_with("  ")) {
            let (key, value) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
            run.lines.push((key.to_owned(), value.to_owned()));
        }
        runs.push(run);
    }
    assert!(!runs.is_empty(), "the record has runs");
    runs
}

/// A line of the record's header, before its first run.
fn header<'a>(record: &'a str, key: &str) -> &'a str {
    record
        .lines()
        .take_while(|line| !line.starts_with("run "))
        .find_map(|line| line.strip_prefix(key)?.strip_prefix(' '))
        .unwrap_or_else(|| panic!("the record has no {key}"))
}

/// FNV-1a over bytes, as the record's digests are taken.
fn fnv(bytes: impl IntoIterator<Item = u8>) -> String {
    let mut hash: u32 = 0x811c_9dc5;
    for byte in bytes {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    format!("{hash:08x}")
}

fn digest_i16(values: impl IntoIterator<Item = i16>) -> String {
    fnv(values.into_iter().flat_map(i16::to_le_bytes))
}

fn digest_f32(values: &[f32]) -> String {
    fnv(values
        .iter()
        .flat_map(|value| value.to_bits().to_le_bytes()))
}

/// Checks every run of a record and fails with one line for each that differs.
fn check(record: &str, engine: &str, run: impl Fn(&[f32]) -> (String, String)) {
    let mut problems = Vec::new();
    for recorded in runs(record) {
        let (name, input, output) = (
            &recorded.name,
            recorded.line("input"),
            recorded.line("output"),
        );
        let fixture = fixtures::build(name);
        let (fresh_input, fresh_output) = run(&fixture);
        if fresh_input != input {
            problems.push(format!("{name}: the fixture is not the audio recorded (input {fresh_input}, recorded {input})"));
        } else if fresh_output != output {
            problems.push(format!(
                "{name}: the output differs (output {fresh_output}, recorded {output})"
            ));
        } else {
            println!("{engine} {name}: input {input}, output {output}, identical");
        }
    }
    assert!(
        problems.is_empty(),
        "{engine} against its record:\n  {}",
        problems.join("\n  ")
    );
}

#[test]
fn speex_puts_out_what_the_web_does() {
    check(SPEEX_RECORD, "speex", |fixture| {
        // The int16 samples the web's wrapper hands the binary, and those it gives back.
        let input = digest_i16(fixture.iter().map(|&x| (f64::from(x) * 32767.0) as i16));
        let mut speex = Speex::new(48_000);
        let mut output = Vec::with_capacity(fixture.len());
        for chunk in fixture.as_chunks::<{ Speex::FRAME }>().0 {
            let mut frame = *chunk;
            speex.process(&mut frame);
            output.extend_from_slice(&frame);
        }
        assert_eq!(output.len(), fixture.len(), "a fixture is whole frames");
        let output = digest_i16(
            output
                .iter()
                .map(|&y| fixtures::js_round(f64::from(y) * 32767.0) as i16),
        );
        (input, output)
    });
}

#[test]
fn rnnoise_puts_out_what_the_web_does() {
    check(RNNOISE_RECORD, "rnnoise", |fixture| {
        let input =
            digest_i16(fixture.iter().map(|&x| {
                fixtures::js_round(f64::from(x) * 32768.0).clamp(-32768.0, 32767.0) as i16
            }));
        // The web's worklet hands back silence until the first frame is
        // whole, then the frames as the library returns them.
        let mut rnnoise = Rnnoise::new();
        let mut output = vec![0.0f32; fixture.len()];
        let mut at = RNNOISE_BUFFERING;
        for chunk in fixture.as_chunks::<{ Rnnoise::FRAME }>().0 {
            let mut frame = *chunk;
            rnnoise.process(&mut frame);
            let end = output.len().min(at + Rnnoise::FRAME);
            if at < end {
                output[at..end].copy_from_slice(&frame[..end - at]);
            }
            at += Rnnoise::FRAME;
        }
        (input, digest_f32(&output))
    });
}

/// How far GTCRN's gains may lie from the record's, block for block.
///
/// The network's C is the web's, built without fused or reordered
/// arithmetic, but its cos, sin, exp, tanh and pow come from the platform's
/// maths library where the web's come from Emscripten's. On Linux, glibc's
/// cosf rounds two of the 512 values of the STFT window one bit away from
/// the web's, and the output moves by float rounding: at most 1.3e-6, over
/// 114 dB below each fixture's peak. Its gains are those of the record, or
/// one 0.1 dB step away where a block sits on a rounding edge.
///
/// A gain line holds each block to within 0.11 dB, 0.05 of rounding and
/// 0.06 of its straight-line fit, so two write-ups of the same sound may be
/// 0.22 dB apart. Anything audible, a frame out of place included, moves a
/// block by far more.
const GTCRN_GAIN_TOLERANCE_DB: f64 = 0.25;

/// Whole frames through one instance, as they come back.
fn gtcrn_frames(gtcrn: &mut Gtcrn, input: &[f32]) -> Vec<f32> {
    let mut output = Vec::with_capacity(input.len());
    for chunk in input.as_chunks::<{ Gtcrn::FRAME }>().0 {
        let mut frame = *chunk;
        gtcrn.process(&mut frame);
        output.extend_from_slice(&frame);
    }
    output
}

/// A fixture through a fresh GTCRN as the web's worklet runs it: silence
/// until the first frame is whole, then the frames as the library returns
/// them, up to the fixture's end.
fn gtcrn_as_the_worklet_runs_it(fixture: &[f32]) -> Vec<f32> {
    let mut output = vec![0.0f32; fixture.len()];
    let cleaned = gtcrn_frames(&mut Gtcrn::new(), fixture);
    let end = output.len().min(GTCRN_BUFFERING + cleaned.len());
    output[GTCRN_BUFFERING..end].copy_from_slice(&cleaned[..end - GTCRN_BUFFERING]);
    output
}

#[test]
fn gtcrn_puts_out_what_the_web_does_within_the_records_tolerance() {
    let latency: usize = header(GTCRN_RECORD, "latency")
        .split(' ')
        .next()
        .and_then(|samples| samples.parse().ok())
        .expect("the record's latency in samples");
    let mut problems = Vec::new();
    let (mut gain_db, mut peak_db) = (0.0f64, 0.0f64);
    for recorded in runs(GTCRN_RECORD) {
        let name = &recorded.name;
        let fixture = fixtures::build(name);
        assert_eq!(fixture.len() % 128, 0, "{name} is whole render quanta");
        // The worklet copies the floats into the binary as they are.
        let input = digest_f32(&fixture);
        if input != recorded.line("input") {
            problems.push(format!(
                "{name}: the fixture is not the audio recorded (input {input}, recorded {})",
                recorded.line("input")
            ));
            continue;
        }
        let output = gtcrn_as_the_worklet_runs_it(&fixture);
        let digest = digest_f32(&output);
        if digest == recorded.line("output") {
            println!("gtcrn {name}: input {input}, output {digest}, identical");
            continue;
        }
        let (mut gain, mut peak) = (0.0, 0.0);
        let gains = record::encode_gains(&record::block_gains(&fixture, &output, latency));
        let checks = [
            record::compare_gains(
                recorded.line("gain"),
                &gains,
                GTCRN_GAIN_TOLERANCE_DB,
                &mut gain,
            ),
            record::compare_peak(
                recorded.line("peak"),
                &record::format_peak(&output),
                &mut peak,
            ),
        ];
        problems.extend(
            checks
                .into_iter()
                .flatten()
                .map(|problem| format!("{name}: {problem}")),
        );
        println!(
            "gtcrn {name}: output {digest}, recorded {}; largest gain difference {gain:.3} dB, peak {peak:.3} dB",
            recorded.line("output")
        );
        gain_db = gain_db.max(gain);
        peak_db = peak_db.max(peak);
    }
    println!("gtcrn, every fixture: largest gain difference {gain_db:.3} dB, peak {peak_db:.3} dB");
    assert!(
        problems.is_empty(),
        "gtcrn against its record:\n  {}",
        problems.join("\n  ")
    );
}

/// Every instance shares the network's scratch; none may share another's
/// state, whichever instances run between its frames and on whatever thread.
#[test]
fn gtcrn_instances_keep_their_own_state() {
    let speech = fixtures::build("speech");
    let fan = fixtures::build("fan");
    let alone = |input: &[f32]| gtcrn_frames(&mut Gtcrn::new(), input);
    let (speech_alone, fan_alone) = (alone(&speech), alone(&fan));
    let same = |a: &[f32], b: &[f32]| {
        a.len().min(b.len()) > 0 && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
    };

    let (mut a, mut b) = (Gtcrn::new(), Gtcrn::new());
    let (mut speech_turns, mut fan_turns) = (Vec::new(), Vec::new());
    let frames = speech.as_chunks::<{ Gtcrn::FRAME }>().0;
    for (x, y) in frames.iter().zip(fan.as_chunks::<{ Gtcrn::FRAME }>().0) {
        let (mut x, mut y) = (*x, *y);
        a.process(&mut x);
        b.process(&mut y);
        speech_turns.extend_from_slice(&x);
        fan_turns.extend_from_slice(&y);
    }
    assert!(same(&speech_turns, &speech_alone) && same(&fan_turns, &fan_alone));

    let (speech_thread, fan_thread) = std::thread::scope(|scope| {
        let speech = scope.spawn(|| alone(&speech));
        let fan = scope.spawn(|| alone(&fan));
        (speech.join().unwrap(), fan.join().unwrap())
    });
    assert!(same(&speech_thread, &speech_alone) && same(&fan_thread, &fan_alone));
}
