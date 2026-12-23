//! Keys that wait for a touch now. The app lets them go before it ends: one
//! cut off would blink on for a touch that is no use any more.
use super::*;
use std::sync::{Condvar, Mutex, PoisonError};

static AT_WORK: Mutex<Vec<Arc<AtomicBool>>> = Mutex::new(Vec::new());
static DONE: Condvar = Condvar::new();

/// Held for as long as a key is spoken to.
pub(super) struct AtWork(Arc<AtomicBool>);
impl AtWork {
    pub(super) fn new(watch: &Watch) -> Self {
        let stop = Arc::clone(&watch.stop);
        let mut all = AT_WORK.lock().unwrap_or_else(PoisonError::into_inner);
        all.push(Arc::clone(&stop));
        Self(stop)
    }
}
impl Drop for AtWork {
    fn drop(&mut self) {
        let mut all = AT_WORK.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|stop| !Arc::ptr_eq(stop, &self.0));
        DONE.notify_all();
    }
}

/// Lets every security key go, and waits until they are, `limit` at most.
pub fn let_security_keys_go(limit: Duration) {
    let all = AT_WORK.lock().unwrap_or_else(PoisonError::into_inner);
    for stop in &*all {
        stop.store(true, Ordering::Relaxed);
    }
    let _ = DONE.wait_timeout_while(all, limit, |all| !all.is_empty());
}
