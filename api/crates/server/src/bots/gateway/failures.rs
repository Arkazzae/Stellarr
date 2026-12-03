//! The gateway's own limit on failed authentications: 30 a minute from one
//! client address, answered with 429 before any upgrade. The pipeline's limits
//! do not reach this mount (`Endpoints::service` carries no rules).
//!
//! What counts is one failed *attempt*, which is an address and a credential,
//! not one request. Node 24's own `WebSocket` sends a refused upgrade twice
//! with the same URL and header, so an honest client that got a 401 once would
//! use two of its thirty. A failure whose address and credential were counted
//! less than [`SAME_ATTEMPT`] before is the same attempt and counts for
//! nothing. Somebody who really tries the same wrong token over and over is
//! counted once every two seconds, which is the thirty a minute again.
//!
//! The credential is kept only as the SHA-256 that the database keeps of a
//! good one, for those two seconds.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::auth::tokens;
use crate::http::WindowLimiter;

/// How many failed authentications one address has a minute.
pub(super) const PER_WINDOW: u32 = 30;

/// Requests of one address with one credential closer together than this are
/// one attempt.
const SAME_ATTEMPT: Duration = Duration::from_secs(2);

pub(super) struct AuthFailures {
    limiter: WindowLimiter<String>,
    recent: Mutex<HashMap<(String, String), Instant>>,
    same_attempt: Duration,
}

impl AuthFailures {
    pub(super) fn new(window: Duration) -> AuthFailures {
        AuthFailures {
            limiter: WindowLimiter::new(PER_WINDOW, window),
            recent: Mutex::new(HashMap::new()),
            same_attempt: SAME_ATTEMPT.min(window),
        }
    }

    /// How long `address` has to wait when it used its thirty; none otherwise.
    pub(super) fn waiting(&self, address: &str) -> Option<Duration> {
        self.limiter.waiting(&address.to_string())
    }

    /// Counts a failed authentication of `address`, which presented `header`
    /// (the whole `Authorization` value, or nothing).
    pub(super) fn record(&self, address: &str, header: Option<&str>) {
        let attempt = (address.to_string(), tokens::hash(header.unwrap_or("")));
        let now = Instant::now();
        {
            let mut recent = self
                .recent
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let same_attempt = self.same_attempt;
            recent.retain(|_, at| now.saturating_duration_since(*at) < same_attempt);
            if recent.contains_key(&attempt) {
                return;
            }
            recent.insert(attempt, now);
        }
        self.limiter.record(address.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_doubled_request_is_one_failed_attempt() {
        let failures = AuthFailures::new(Duration::from_secs(60));

        for n in 0..29 {
            let header = format!("Bearer wrong-{n}");
            failures.record("10.0.0.1", Some(&header));
            failures.record("10.0.0.1", Some(&header));
        }
        assert_eq!(failures.waiting("10.0.0.1"), None, "29 attempts, 58 requests");

        failures.record("10.0.0.1", None);
        assert!(failures.waiting("10.0.0.1").is_some(), "the thirtieth fills the window");
        assert_eq!(failures.waiting("10.0.0.2"), None, "each address has its own");
    }
}
