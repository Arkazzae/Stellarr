//! A stand-in kind for tests: a counter in the shared room state, with no
//! files and no progress, to show the room task needs nothing of the quiz.
use super::*;

pub(super) fn fits(_: &Entry) -> bool {
    true
}
#[derive(Default)]
pub(super) struct Probe {
    pub(super) count: u64,
    revision: u64,
    pending: Option<Value>,
}
impl Probe {
    pub(super) fn initial() -> Value {
        json!({"count":0})
    }
    pub(super) fn play(&mut self, count: u64) -> Option<&'static str> {
        self.pending = Some(json!({
            "op": "write", "sequence": count,
            "expected": self.revision, "patch": {"count": count}
        }));
        None
    }
    pub(super) async fn flush(&mut self, room: &Room) -> ResultWire<Option<&'static str>> {
        let Some(action) = self.pending.take() else {
            return Ok(None);
        };
        room.act(action).await.map(|_| None)
    }
    /// True when the count or its revision changed.
    pub(super) fn read(&mut self, v: &Value) -> ResultWire<bool> {
        let change = v["changes"]
            .as_array()
            .and_then(|a| a.last())
            .ok_or(INVALID)?;
        let count = change["state"]["count"].as_u64().ok_or(INVALID)?;
        let revision = change["revision"].as_u64().ok_or(INVALID)?;
        let changed = (count, revision) != (self.count, self.revision);
        (self.count, self.revision) = (count, revision);
        Ok(changed)
    }
}
