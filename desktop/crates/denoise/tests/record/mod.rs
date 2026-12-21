//! How the web's voice records write a run's output up and hold a fresh run
//! to it (`web/bench/voice/capture/record.ts`): gains per 10 ms block,
//! encoded as record.ts encodes them, and the peak, compared with the
//! records' tolerances. The capture record and the suppressor records share
//! it.
//!
//! Two test files share this module, and each uses only part of it.
#![allow(dead_code)]

pub const BLOCK: usize = 480;
pub const GAIN_TOLERANCE_DB: f64 = 0.1;
pub const PEAK_TOLERANCE_DB: f64 = 0.05;
const FIT_TOLERANCE_DB: f64 = 0.06;
const CLOSED_DB: f64 = -60.0;

/// `fixed` in dsp.ts: `toFixed`, without a minus on zero.
pub fn fixed(value: f64, digits: usize) -> String {
    let text = format!("{value:.digits$}");
    match text.strip_prefix('-') {
        Some(rest) if rest.chars().all(|c| c == '0' || c == '.') => rest.to_owned(),
        _ => text,
    }
}

pub fn dbfs(value: f64) -> f64 {
    if value > 1e-10 {
        20.0 * value.log10()
    } else {
        -200.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gain {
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
    pub fn db(self) -> Option<f64> {
        match self {
            Gain::Closed => Some(CLOSED_DB),
            Gain::Db(db) => Some(db.max(CLOSED_DB)),
            _ => None,
        }
    }
}

pub fn block_gains(input: &[f32], output: &[f32], latency: usize) -> Vec<Gain> {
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
    crate::fixtures::js_round(value * 10.0) / 10.0
}

pub fn encode_gains(values: &[Gain]) -> String {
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

pub fn decode_gains(text: &str) -> Vec<Gain> {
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

pub fn format_peak(output: &[f32]) -> String {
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

pub fn parse_peak(text: &str) -> Option<(f64, i64, i64)> {
    let (db, rest) = text.split_once(" >0.95:")?;
    let (hot, over) = rest.split_once(" >1:")?;
    Some((db.parse().ok()?, hot.parse().ok()?, over.parse().ok()?))
}

/// A run's gain line against the record's, block for block: a problem when
/// a block lies further than `tolerance` from the record or is of another
/// kind. `largest` keeps the largest difference in dB.
pub fn compare_gains(
    before: &str,
    after: &str,
    tolerance: f64,
    largest: &mut f64,
) -> Option<String> {
    let a = decode_gains(before);
    let b = decode_gains(after);
    if a.len() != b.len() {
        return Some(format!(
            "gain: {} blocks recorded, {} now",
            a.len(),
            b.len()
        ));
    }
    let mut differ = 0;
    let mut first = None;
    for (i, (&x, &y)) in a.iter().zip(&b).enumerate() {
        let bad = match (x.db(), y.db()) {
            (Some(p), Some(q)) => {
                let delta = (p - q).abs();
                *largest = largest.max(delta);
                delta > tolerance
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
    (differ > 0).then(|| {
        format!(
            "gain: {differ} of {} blocks differ; first at {}",
            a.len(),
            first.unwrap()
        )
    })
}

/// A run's peak line against the record's: the level within 0.05 dB, the
/// counts near and past full scale within 1% or two samples. `largest`
/// keeps the largest level difference in dB.
pub fn compare_peak(before: &str, after: &str, largest: &mut f64) -> Option<String> {
    if before == after {
        return None;
    }
    let problem = Some(format!("peak: \"{before}\" recorded, \"{after}\" now"));
    let (Some(a), Some(b)) = (parse_peak(before), parse_peak(after)) else {
        return problem;
    };
    let slack = |count: i64| 2.max((count as f64 * 0.01).ceil() as i64);
    let delta = (a.0 - b.0).abs();
    *largest = largest.max(delta);
    if delta > PEAK_TOLERANCE_DB || (a.1 - b.1).abs() > slack(a.1) || (a.2 - b.2).abs() > slack(a.2)
    {
        problem
    } else {
        None
    }
}
