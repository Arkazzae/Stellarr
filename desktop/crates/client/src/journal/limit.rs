//! What repeats is counted, not repeated. Each kind of line has a few places
//! in a while; what comes past them is told as a number once the while is
//! over, and one that goes on is told less and less often.
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

/// How many lines of a kind are written in one while.
const EACH: u32 = 5;
const WHILE: Duration = Duration::from_secs(60);
const LONGEST: Duration = Duration::from_secs(60 * 60);

struct Kind {
    since: Instant,
    lasts: Duration,
    written: u32,
    held: u32,
}

impl Kind {
    fn new(since: Instant) -> Self {
        Self {
            since,
            lasts: WHILE,
            written: 0,
            held: 0,
        }
    }
    /// How many were held since the while began, as a line of its own.
    fn count(&self, name: &str, now: Instant) -> Option<String> {
        let seconds = now.saturating_duration_since(self.since).as_secs();
        (self.held > 0).then(|| format!("{name}: {} more in {seconds} s", self.held))
    }
    /// Begins the next while if this one is over. A kind that kept to its
    /// places starts afresh, any other has twice as long to wait.
    fn turn(&mut self, name: &str, now: Instant) -> Option<String> {
        if now.saturating_duration_since(self.since) < self.lasts {
            return None;
        }
        let told = self.count(name, now);
        let lasts = match told {
            Some(_) => (self.lasts * 2).min(LONGEST),
            None => WHILE,
        };
        *self = Self {
            lasts,
            ..Self::new(now)
        };
        told
    }
}

/// What becomes of a line.
#[derive(Debug, PartialEq, Eq)]
pub enum Admit {
    /// It is written, after the count of those before it, if any were held.
    Write(Option<String>),
    /// It is counted; true for the first one, whose count somebody has to
    /// write later.
    Count(bool),
}

#[derive(Default)]
pub struct Limits(BTreeMap<&'static str, Kind>);

impl Limits {
    pub const fn new() -> Self {
        Self(BTreeMap::new())
    }
    pub fn admit(&mut self, name: &'static str, now: Instant) -> Admit {
        let kind = self.0.entry(name).or_insert_with(|| Kind::new(now));
        let told = kind.turn(name, now);
        if kind.written < EACH {
            kind.written += 1;
            return Admit::Write(told);
        }
        kind.held += 1;
        Admit::Count(kind.held == 1)
    }
    /// The counts whose while is over, and whether any other is kept.
    pub fn due(&mut self, now: Instant) -> (Vec<String>, bool) {
        let kinds = self.0.iter_mut();
        let told = kinds.filter_map(|(name, kind)| kind.turn(name, now));
        let told = told.collect();
        (told, self.0.values().any(|kind| kind.held > 0))
    }
    /// Every count so far, for a log about to be read or left.
    pub fn settle(&mut self, now: Instant) -> Vec<String> {
        let counted = |(name, kind): (&&'static str, &mut Kind)| {
            let told = kind.count(name, now)?;
            (kind.since, kind.held) = (now, 0);
            Some(told)
        };
        self.0.iter_mut().filter_map(counted).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_in_a_loop_writes_a_few_lines_and_a_count() {
        let start = Instant::now();
        let mut limits = Limits::new();
        let mut lines = Vec::new();
        // Ten a second for a day.
        for tick in 0..10 * 86_400_u32 {
            let now = start + Duration::from_millis(100) * tick;
            match limits.admit("failed requests", now) {
                Admit::Write(count) => {
                    lines.extend(count);
                    lines.push("line".into());
                }
                Admit::Count(first) => assert_eq!(first, limits.0["failed requests"].held == 1),
            }
        }
        assert_eq!(lines[..5], ["line"; 5]);
        assert_eq!(lines[5], "failed requests: 595 more in 60 s");
        assert!(lines.len() < 200, "{}", lines.len());
        // Another kind has places of its own.
        assert_eq!(limits.admit("stalls", start), Admit::Write(None));
        // After a quiet while it is as it was in the beginning.
        let later = start + Duration::from_secs(3 * 86_400);
        assert!(!limits.due(later).0.is_empty());
        let later = later + LONGEST;
        for _ in 0..EACH {
            assert_eq!(limits.admit("failed requests", later), Admit::Write(None));
        }
        assert_eq!(limits.0["failed requests"].lasts, WHILE);
    }

    #[test]
    fn a_count_is_written_when_its_while_ends_or_the_log_is_read() {
        let start = Instant::now();
        let mut limits = Limits::new();
        for _ in 0..EACH {
            limits.admit("stalls", start);
        }
        assert_eq!(limits.due(start), (vec![], false));
        assert_eq!(limits.admit("stalls", start), Admit::Count(true));
        assert_eq!(limits.admit("stalls", start), Admit::Count(false));
        assert_eq!(limits.due(start), (vec![], true));
        let read = start + Duration::from_secs(9);
        assert_eq!(limits.settle(read), ["stalls: 2 more in 9 s"]);
        assert!(limits.settle(read).is_empty());
        assert_eq!(limits.admit("stalls", read), Admit::Count(true));
        let (told, kept) = limits.due(read + WHILE);
        assert_eq!(told, ["stalls: 1 more in 60 s"]);
        assert!(!kept);
    }
}
