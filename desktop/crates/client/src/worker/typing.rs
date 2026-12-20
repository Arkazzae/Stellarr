use crate::Typing;
use serde_json::Value;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[derive(Default)]
pub(super) struct Throttle(HashMap<String, Instant>);
impl Throttle {
    pub(super) fn allow(&mut self, room: &str, sent: Instant) -> bool {
        if sent.elapsed() >= Duration::from_millis(500)
            || self
                .0
                .get(room)
                .is_some_and(|then| then.elapsed() < Duration::from_secs(3))
        {
            return false;
        }
        self.0.insert(room.into(), Instant::now());
        true
    }
}
pub(super) fn notice(data: &Value, room: &str, me: &str) -> Option<Typing> {
    let id = data["userId"].as_str()?;
    let name = data["displayName"].as_str()?.trim();
    if room.is_empty()
        || data["channelId"] != room
        || id == me
        || id.is_empty()
        || id.len() > 128
        || name.is_empty()
        || name.len() > 512
        || name.contains(char::is_control)
    {
        return None;
    }
    let expires = OffsetDateTime::parse(data["expiresAt"].as_str()?, &Rfc3339).ok()?;
    let ttl = Duration::try_from(expires - OffsetDateTime::now_utc())
        .ok()?
        .min(Duration::from_secs(6));
    if ttl.is_zero() {
        return None;
    }
    Some(Typing {
        channel_id: room.into(),
        user_id: id.into(),
        display_name: name.into(),
        until: Instant::now() + ttl,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_keystrokes_are_dropped_and_rooms_throttle_independently() {
        let mut t = Throttle::default();
        assert!(!t.allow("a", Instant::now() - Duration::from_secs(1)));
        assert!(t.allow("a", Instant::now()));
        assert!(t.allow("b", Instant::now()));
        assert!(!t.allow("a", Instant::now()));
    }
    #[test]
    fn transient_identity_and_deadline_are_scoped() {
        let mut data = serde_json::json!({"channelId":"a","userId":"someone","displayName":"Zosia","expiresAt":"2099-01-01T10:00:00Z"});
        assert!(
            notice(&data, "a", "me")
                .unwrap()
                .until
                .duration_since(Instant::now())
                <= Duration::from_secs(6)
        );
        assert!(notice(&data, "a", "someone").is_none());
        assert!(notice(&data, "b", "me").is_none());
        data["expiresAt"] = "2020-01-01T10:00:00Z".into();
        assert!(notice(&data, "a", "me").is_none());
    }
}
