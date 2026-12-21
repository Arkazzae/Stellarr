//! The engines against the web's suppressor records
//! (`web/bench/voice/records/suppressor/`), which hold what the web's own
//! binaries make of each voice fixture. A fixture is rebuilt here, fed
//! through the engine as the web's wrapper feeds it, and digested as the
//! record digests it: the same digest is the same output, sample for sample.

mod fixtures;

use stellarr_denoise::{Rnnoise, Speex};

const SPEEX_RECORD: &str = include_str!("../../../../web/bench/voice/records/suppressor/speex.txt");
const RNNOISE_RECORD: &str =
    include_str!("../../../../web/bench/voice/records/suppressor/rnnoise.txt");

/// What the web's worklet puts in front of RNNoise's output: the samples it
/// waits for before the first whole frame (`BUFFERING` in denoiser.ts).
const RNNOISE_BUFFERING: usize = 448;

/// Each run of a record: the fixture's name and its input and output digests.
fn runs(record: &str) -> Vec<(String, String, String)> {
    let mut runs = Vec::new();
    let mut lines = record.lines().peekable();
    while let Some(line) = lines.next() {
        let Some(name) = line.strip_prefix("run ") else {
            continue;
        };
        let mut input = None;
        let mut output = None;
        while let Some(line) = lines.next_if(|line| line.starts_with("  ")) {
            let line = line.trim();
            if let Some(digest) = line.strip_prefix("input ") {
                input = Some(digest.to_owned());
            } else if let Some(digest) = line.strip_prefix("output ") {
                output = Some(digest.to_owned());
            }
        }
        runs.push((
            name.to_owned(),
            input.expect("an input digest"),
            output.expect("an output digest"),
        ));
    }
    assert!(!runs.is_empty(), "the record has runs");
    runs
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
    for (name, input, output) in runs(record) {
        let fixture = fixtures::build(&name);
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
