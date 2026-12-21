//! The detector against the web's capture records
//! (`web/bench/voice/records/capture/`), which hold what the web's detector
//! worklet makes of each fixture in every configuration the app builds. A
//! fixture is rebuilt here, run through the native detector in render quanta
//! with the app's options and messages, and written up as `capture/record.ts`
//! writes it; the lines are then held to the record with the web's own
//! tolerances (`compareRun`): posts, speech and stops exactly, gains within
//! 0.1 dB, peaks within 0.05 dB.

mod fixtures;

use stellarr_denoise::detector::{self, Detector, Options, Post, QUANTUM, SAMPLE_RATE};

const INDEX: &str = include_str!("../../../../web/bench/voice/records/capture/index.txt");

macro_rules! records {
    ($($name:literal),* $(,)?) => {
        [$(($name, include_str!(concat!("../../../../web/bench/voice/records/capture/", $name, ".txt")))),*]
    };
}

const RECORDS: [(&str, &str); 15] = records![
    "breath-chewing",
    "buzz",
    "clipping",
    "cold-start",
    "fan-speech",
    "keyboard",
    "mains-hum",
    "silence",
    "speech-clicks",
    "speech-crunching",
    "speech-over-fan",
    "speech",
    "talker-loud-after-quiet",
    "talker-quiet",
    "whisper",
];

const BLOCK: usize = 480;
const GAIN_TOLERANCE_DB: f64 = 0.1;
const PEAK_TOLERANCE_DB: f64 = 0.05;
const FIT_TOLERANCE_DB: f64 = 0.06;
const CLOSED_DB: f64 = -60.0;

// ---- the configurations the app builds (capture/check.ts, CONFIGS) ----

fn meter(sensitivity: f64) -> Options {
    Options {
        thresholds: Some(detector::thresholds(sensitivity)),
        publish_silent_levels: true,
        gate: false,
        leveller: false,
    }
}

fn microphone(sensitivity: f64, gate: bool, leveller: bool) -> Options {
    Options {
        thresholds: Some(detector::thresholds(sensitivity)),
        publish_silent_levels: false,
        gate,
        leveller,
    }
}

fn configs() -> Vec<(String, Options)> {
    let mut configs = Vec::new();
    for s in [0, 60, 100] {
        let dial = f64::from(s);
        configs.push((format!("s{s} meter"), meter(dial)));
        configs.push((format!("s{s} gate"), microphone(dial, true, false)));
        configs.push((format!("s{s} level"), microphone(dial, false, true)));
        configs.push((format!("s{s} gate+level"), microphone(dial, true, true)));
    }
    configs.push(("s85 meter".into(), meter(85.0)));
    configs.push((
        "remote meter".into(),
        Options {
            thresholds: None,
            publish_silent_levels: false,
            gate: false,
            leveller: false,
        },
    ));
    configs.push(("remote gate s40".into(), microphone(40.0, true, false)));
    configs
}

/// What the app posts to a running node.
#[derive(Clone, Copy)]
enum Action {
    Configure(f64),
    Stop,
}

/// The one scenario (`SCENARIOS`): the dial moved twice on `speech`, then
/// the call hung up, each delivered before the quantum of its time.
const SCENARIO: &str = "dial 60>100@1400>0@3000, hang up@5600";
const SCENARIO_CONFIGS: [&str; 2] = ["s60 meter", "s60 gate+level"];

fn quantum_at(ms: f64) -> usize {
    fixtures::js_round((ms * 48.0) / 128.0) as usize
}

fn scenario() -> Vec<(usize, Action)> {
    vec![
        (quantum_at(1400.0), Action::Configure(100.0)),
        (quantum_at(3000.0), Action::Configure(0.0)),
        (quantum_at(5600.0), Action::Stop),
    ]
}

// ---- running a node (capture/worklet.ts, runProcessor) ----

struct Run {
    posts: Vec<(usize, Post)>,
    output: Vec<f32>,
    wrote: bool,
    stopped: Option<usize>,
}

fn run(options: Options, input: &[f32], actions: &[(usize, Action)]) -> Run {
    assert_eq!(input.len() % QUANTUM, 0, "a fixture is whole quanta");
    let mut node = Detector::new(options);
    let mut output = vec![0.0f32; input.len()];
    let mut posts = Vec::new();
    let mut wrote = false;
    let mut stopped = None;
    let quanta = input
        .as_chunks::<QUANTUM>()
        .0
        .iter()
        .zip(output.as_chunks_mut::<QUANTUM>().0);
    for (quantum, (channel, out)) in quanta.enumerate() {
        for (_, action) in actions.iter().filter(|(at, _)| *at == quantum) {
            match *action {
                Action::Configure(dial) => node.configure(detector::thresholds(dial)),
                Action::Stop => node.stop(),
            }
        }
        if !node.alive() {
            stopped.get_or_insert(quantum);
            continue;
        }
        if let Some(post) = node.process(channel, out) {
            posts.push((quantum, post));
        }
        wrote |= node.shapes();
    }
    Run {
        posts,
        output,
        wrote,
        stopped,
    }
}

// ---- writing a run up (capture/record.ts) ----

/// `fixed` in dsp.ts: `toFixed`, without a minus on zero.
fn fixed(value: f64, digits: usize) -> String {
    let text = format!("{value:.digits$}");
    match text.strip_prefix('-') {
        Some(rest) if rest.chars().all(|c| c == '0' || c == '.') => rest.to_owned(),
        _ => text,
    }
}

fn dbfs(value: f64) -> f64 {
    if value > 1e-10 {
        20.0 * value.log10()
    } else {
        -200.0
    }
}

fn quantum_end_ms(quantum: usize) -> String {
    fixed(
        ((quantum as f64 + 1.0) * QUANTUM as f64 * 1000.0) / SAMPLE_RATE,
        1,
    )
}

fn format_posts(posts: &[(usize, Post)]) -> String {
    if posts.is_empty() {
        return "none".into();
    }
    let tokens: Vec<String> = posts
        .iter()
        .map(|(quantum, post)| {
            let sign = if post.speaking { '+' } else { '-' };
            format!("{}{sign}{}", quantum_end_ms(*quantum), post.eighths)
        })
        .collect();
    tokens.join(" ")
}

fn format_speech(posts: &[(usize, Post)]) -> String {
    let mut spans = Vec::new();
    let mut since: Option<String> = None;
    for (quantum, post) in posts {
        if post.speaking && since.is_none() {
            since = Some(quantum_end_ms(*quantum));
        } else if !post.speaking
            && let Some(start) = since.take()
        {
            spans.push(format!("{start}-{}", quantum_end_ms(*quantum)));
        }
    }
    if let Some(start) = since {
        spans.push(format!("{start}-end"));
    }
    if spans.is_empty() {
        "none".into()
    } else {
        spans.join(" ")
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Gain {
    Db(f64),
    /// `x`: closed, below -60 dB.
    Closed,
    /// `-`: no input to measure against.
    Nothing,
    /// `!`: output where there was no input.
    Unexpected,
}

impl Gain {
    fn symbol(self) -> &'static str {
        match self {
            Gain::Closed => "x",
            Gain::Nothing => "-",
            Gain::Unexpected => "!",
            Gain::Db(_) => unreachable!(),
        }
    }

    /// `asDb` in record.ts.
    fn db(self) -> Option<f64> {
        match self {
            Gain::Closed => Some(CLOSED_DB),
            Gain::Db(db) => Some(db.max(CLOSED_DB)),
            _ => None,
        }
    }
}

fn block_gains(input: &[f32], output: &[f32], latency: usize) -> Vec<Gain> {
    let blocks = output.len() / BLOCK;
    (0..blocks)
        .map(|block| {
            let (from, to) = (block * BLOCK, (block + 1) * BLOCK);
            let mut in_energy = 0.0;
            let mut out_energy = 0.0;
            for &y in &output[from..to] {
                let y = f64::from(y);
                out_energy += y * y;
            }
            let start = from.max(latency);
            if start < to {
                for &x in &input[start - latency..to - latency] {
                    let x = f64::from(x);
                    in_energy += x * x;
                }
            }
            if in_energy < 1e-20 {
                if out_energy < 1e-20 {
                    Gain::Nothing
                } else {
                    Gain::Unexpected
                }
            } else {
                let db = 10.0 * (out_energy.max(1e-30) / in_energy).log10();
                if db <= CLOSED_DB {
                    Gain::Closed
                } else {
                    Gain::Db(db)
                }
            }
        })
        .collect()
}

fn round1(value: f64) -> f64 {
    fixtures::js_round(value * 10.0) / 10.0
}

fn encode_gains(values: &[Gain]) -> String {
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < values.len() {
        let Gain::Db(first) = values[i] else {
            let mut end = i + 1;
            while end < values.len() && values[end] == values[i] {
                end += 1;
            }
            let symbol = values[i].symbol();
            tokens.push(if end - i == 1 {
                symbol.to_owned()
            } else {
                format!("{symbol}*{}", end - i)
            });
            i = end;
            continue;
        };
        let from = round1(first);
        let mut best = i;
        for (end, &value) in values.iter().enumerate().skip(i + 1) {
            let Gain::Db(last) = value else { break };
            let to = round1(last);
            let fits = (i + 1..end).all(|k| {
                let Gain::Db(value) = values[k] else {
                    unreachable!()
                };
                let line = from + ((to - from) * (k - i) as f64) / (end - i) as f64;
                (value - line).abs() <= FIT_TOLERANCE_DB
            });
            if !fits {
                break;
            }
            best = end;
        }
        let Gain::Db(last) = values[best] else {
            unreachable!()
        };
        let to = round1(last);
        let count = best - i + 1;
        tokens.push(if count == 1 {
            fixed(from, 1)
        } else if from == to {
            format!("{}*{count}", fixed(from, 1))
        } else {
            format!("{}>{}*{count}", fixed(from, 1), fixed(to, 1))
        });
        i = best + 1;
    }
    tokens.join(" ")
}

fn decode_gains(text: &str) -> Vec<Gain> {
    let mut values = Vec::new();
    for token in text.split(' ').filter(|token| !token.is_empty()) {
        let (body, count) = match token.split_once('*') {
            Some((body, count)) => (body, count.parse::<usize>().unwrap()),
            None => (token, 1),
        };
        let symbol = match body {
            "x" => Some(Gain::Closed),
            "-" => Some(Gain::Nothing),
            "!" => Some(Gain::Unexpected),
            _ => None,
        };
        if let Some(symbol) = symbol {
            values.extend(std::iter::repeat_n(symbol, count));
            continue;
        }
        let (from, to) = match body.split_once('>') {
            Some((from, to)) => (from.parse::<f64>().unwrap(), to.parse::<f64>().unwrap()),
            None => {
                let from = body.parse::<f64>().unwrap();
                (from, from)
            }
        };
        for i in 0..count {
            values.push(Gain::Db(if count == 1 {
                from
            } else {
                from + ((to - from) * i as f64) / (count - 1) as f64
            }));
        }
    }
    values
}

fn format_peak(output: &[f32]) -> String {
    let mut peak = 0.0;
    let mut hot = 0;
    let mut over = 0;
    for &value in output {
        let magnitude = f64::from(value).abs();
        if magnitude > peak {
            peak = magnitude;
        }
        if magnitude > 0.95 {
            hot += 1;
        }
        if magnitude > 1.0 {
            over += 1;
        }
    }
    if peak == 0.0 {
        "none".into()
    } else {
        format!("{} >0.95:{hot} >1:{over}", fixed(dbfs(peak), 2))
    }
}

/// The lines a run contributes to the record, in order (`describeRun`).
fn describe(input: &[f32], run: &Run, latency: Option<usize>) -> Vec<(&'static str, String)> {
    let mut lines = vec![
        ("posts", format_posts(&run.posts)),
        ("speech", format_speech(&run.posts)),
    ];
    if run.wrote {
        let gains = block_gains(input, &run.output, latency.unwrap_or(0));
        lines.push(("gain", encode_gains(&gains)));
        lines.push(("peak", format_peak(&run.output)));
    } else {
        lines.push(("out", "none".into()));
    }
    if let Some(quantum) = run.stopped {
        lines.push(("stopped", quantum_end_ms(quantum)));
    }
    lines
}

// ---- reading and comparing (record.ts, compareRun) ----

struct Record {
    digest: String,
    runs: Vec<(String, Vec<(String, String)>)>,
}

fn parse(text: &str) -> Record {
    let mut digest = String::new();
    let mut runs: Vec<(String, Vec<(String, String)>)> = Vec::new();
    for raw in text.lines() {
        if raw.starts_with('#') || raw.trim().is_empty() {
            continue;
        }
        if let Some(label) = raw.strip_prefix("run ") {
            runs.push((label.trim().to_owned(), Vec::new()));
            continue;
        }
        let line = raw.trim();
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        match runs.last_mut() {
            Some((_, lines)) if raw.starts_with("  ") => {
                lines.push((key.to_owned(), value.to_owned()));
            }
            _ if key == "digest" => digest = value.to_owned(),
            _ => {}
        }
    }
    Record { digest, runs }
}

fn latencies() -> Vec<(String, Option<usize>)> {
    INDEX
        .lines()
        .filter_map(|line| line.strip_prefix("latency "))
        .map(|rest| {
            let mut parts = rest.split(' ');
            let label = parts.next().unwrap().replace('_', " ");
            let value = parts.next().unwrap();
            (label, value.parse().ok())
        })
        .collect()
}

/// How far a fresh run is from its record, worst first.
#[derive(Default)]
struct Distance {
    gain_db: f64,
    peak_db: f64,
}

fn parse_peak(text: &str) -> Option<(f64, i64, i64)> {
    let (db, rest) = text.split_once(" >0.95:")?;
    let (hot, over) = rest.split_once(" >1:")?;
    Some((db.parse().ok()?, hot.parse().ok()?, over.parse().ok()?))
}

/// Every disagreement in one line, or none.
fn compare(
    recorded: &[(String, String)],
    fresh: &[(&str, String)],
    distance: &mut Distance,
) -> Vec<String> {
    let mut problems = Vec::new();
    let mut keys: Vec<&str> = recorded.iter().map(|(key, _)| key.as_str()).collect();
    for (key, _) in fresh {
        if !keys.contains(key) {
            keys.push(key);
        }
    }
    for key in keys {
        let before = recorded.iter().find(|(k, _)| k == key).map(|(_, v)| v);
        let after = fresh.iter().find(|(k, _)| *k == key).map(|(_, v)| v);
        let (Some(before), Some(after)) = (before, after) else {
            problems.push(format!(
                "{key}: {}",
                if before.is_none() {
                    "not recorded"
                } else {
                    "no longer produced"
                }
            ));
            continue;
        };
        match key {
            "gain" => {
                let a = decode_gains(before);
                let b = decode_gains(after);
                if a.len() != b.len() {
                    problems.push(format!(
                        "gain: {} blocks recorded, {} now",
                        a.len(),
                        b.len()
                    ));
                    continue;
                }
                let mut differ = 0;
                let mut first = None;
                for (i, (&x, &y)) in a.iter().zip(&b).enumerate() {
                    let bad = match (x.db(), y.db()) {
                        (Some(p), Some(q)) => {
                            let delta = (p - q).abs();
                            distance.gain_db = distance.gain_db.max(delta);
                            delta > GAIN_TOLERANCE_DB
                        }
                        _ => x != y,
                    };
                    if bad {
                        differ += 1;
                        first.get_or_insert(format!(
                            "{}-{} ms: {x:?} recorded, {y:?} now",
                            i * 10,
                            i * 10 + 10
                        ));
                    }
                }
                if differ > 0 {
                    problems.push(format!(
                        "gain: {differ} of {} blocks differ; first at {}",
                        a.len(),
                        first.unwrap()
                    ));
                }
            }
            "peak" if before != after => match (parse_peak(before), parse_peak(after)) {
                (Some(a), Some(b)) => {
                    let slack = |count: i64| 2.max((count as f64 * 0.01).ceil() as i64);
                    let delta = (a.0 - b.0).abs();
                    distance.peak_db = distance.peak_db.max(delta);
                    if delta > PEAK_TOLERANCE_DB
                        || (a.1 - b.1).abs() > slack(a.1)
                        || (a.2 - b.2).abs() > slack(a.2)
                    {
                        problems.push(format!("peak: \"{before}\" recorded, \"{after}\" now"));
                    }
                }
                _ => problems.push(format!("peak: \"{before}\" recorded, \"{after}\" now")),
            },
            "peak" => {}
            _ if before != after => {
                let a: Vec<&str> = before.split(' ').collect();
                let b: Vec<&str> = after.split(' ').collect();
                let at = (0..a.len().max(b.len()))
                    .find(|&i| a.get(i) != b.get(i))
                    .unwrap_or(0);
                let show = |tokens: &[&str]| {
                    tokens
                        .iter()
                        .skip(at)
                        .take(4)
                        .copied()
                        .collect::<Vec<_>>()
                        .join(" ")
                };
                problems.push(format!(
                    "{key}: from token {}: recorded \"{}\", now \"{}\"",
                    at + 1,
                    show(&a),
                    show(&b)
                ));
            }
            _ => {}
        }
    }
    problems
}

struct Outcome {
    name: &'static str,
    problems: Vec<String>,
    runs: usize,
    identical: usize,
    distance: Distance,
}

fn check(name: &'static str, text: &str) -> Outcome {
    let record = parse(text);
    let input = fixtures::build(name);
    let mut outcome = Outcome {
        name,
        problems: Vec::new(),
        runs: 0,
        identical: 0,
        distance: Distance::default(),
    };
    let digest = fixtures::digest(&input);
    if digest != record.digest {
        outcome.problems.push(format!(
            "the fixture is not the audio recorded: digest {digest} now, {} recorded",
            record.digest
        ));
        return outcome;
    }
    let latencies = latencies();
    let latency = |label: &str| {
        latencies
            .iter()
            .find(|(l, _)| l == label)
            .unwrap_or_else(|| panic!("no latency recorded for {label}"))
            .1
    };
    let mut fresh = Vec::new();
    for (label, options) in configs() {
        let result = run(options, &input, &[]);
        fresh.push((label.clone(), describe(&input, &result, latency(&label))));
    }
    if name == "speech" {
        let actions = scenario();
        for label in SCENARIO_CONFIGS {
            let options = configs().into_iter().find(|(l, _)| l == label).unwrap().1;
            let result = run(options, &input, &actions);
            fresh.push((
                format!("{label}, {SCENARIO}"),
                describe(&input, &result, latency(label)),
            ));
        }
    }
    for (label, lines) in &fresh {
        outcome.runs += 1;
        let Some((_, recorded)) = record.runs.iter().find(|(l, _)| l == label) else {
            outcome.problems.push(format!("{label}: not recorded"));
            continue;
        };
        let same = recorded.len() == lines.len()
            && recorded
                .iter()
                .zip(lines)
                .all(|((k, v), (key, value))| k == key && v == value);
        if same {
            outcome.identical += 1;
        }
        for problem in compare(recorded, lines, &mut outcome.distance) {
            outcome.problems.push(format!("{label}: {problem}"));
        }
    }
    for (label, _) in &record.runs {
        if !fresh.iter().any(|(l, _)| l == label) {
            outcome
                .problems
                .push(format!("{label}: recorded, no longer run"));
        }
    }
    outcome
}

#[test]
fn the_detector_makes_of_each_fixture_what_the_web_does() {
    let outcomes: Vec<Outcome> = std::thread::scope(|scope| {
        let jobs: Vec<_> = RECORDS
            .iter()
            .map(|&(name, text)| scope.spawn(move || check(name, text)))
            .collect();
        jobs.into_iter().map(|job| job.join().unwrap()).collect()
    });
    let mut problems = Vec::new();
    let mut worst = Distance::default();
    for outcome in &outcomes {
        println!(
            "{}: {} of {} runs written up identically; largest gain difference {:.3} dB, peak {:.3} dB",
            outcome.name,
            outcome.identical,
            outcome.runs,
            outcome.distance.gain_db,
            outcome.distance.peak_db
        );
        worst.gain_db = worst.gain_db.max(outcome.distance.gain_db);
        worst.peak_db = worst.peak_db.max(outcome.distance.peak_db);
        for problem in &outcome.problems {
            problems.push(format!("{}: {problem}", outcome.name));
        }
    }
    println!(
        "all fixtures: largest gain difference {:.3} dB, peak {:.3} dB",
        worst.gain_db, worst.peak_db
    );
    assert!(
        problems.is_empty(),
        "the detector against the capture records:\n  {}",
        problems.join("\n  ")
    );
}
