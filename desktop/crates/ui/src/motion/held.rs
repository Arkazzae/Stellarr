//! An overlay that is drawn until it has left.
use crate::paint::Surface;
use std::cell::Cell;

/// What an overlay shows while it is open and, once closed, until its exit
/// has run, as the web's `Modal` keeps a dialog for its `exitMs`. To
/// everything but painting a closed one is gone at once: [Held::get] is
/// None, so the pointer, the keyboard and a screen reader pass it by.
#[derive(Clone, Debug)]
pub struct Held<T> {
    value: Option<T>,
    open: bool,
    /// When a window first drew it closed.
    left: Cell<Option<u64>>,
}

impl<T> Default for Held<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Held<T> {
    pub const fn new() -> Self {
        Self {
            value: None,
            open: false,
            left: Cell::new(None),
        }
    }
    pub fn open(&mut self, value: T) {
        self.value = Some(value);
        self.open = true;
        self.left.set(None);
    }
    /// Closes it. Its value stays for the exit to draw; see [Held::sweep].
    pub fn close(&mut self) {
        self.open = false;
    }
    /// Closes it with no exit, and hands its value over.
    pub fn take(&mut self) -> Option<T> {
        self.open = false;
        self.value.take()
    }
    pub fn is_open(&self) -> bool {
        self.open
    }
    /// The value while it is open.
    pub fn get(&self) -> Option<&T> {
        self.value.as_ref().filter(|_| self.open)
    }
    pub fn get_mut(&mut self) -> Option<&mut T> {
        self.value.as_mut().filter(|_| self.open)
    }
    /// The value to paint and whether it is open: it stays `exit`
    /// milliseconds after closing. Never hit-test or act on it.
    pub fn shown(&self, s: &mut Surface, exit: u32) -> Option<(&T, bool)> {
        let value = self.value.as_ref()?;
        if self.open {
            return Some((value, true));
        }
        let now = s.now()?;
        let end = self.left.get().unwrap_or(now) + u64::from(exit);
        if self.left.get().is_none() {
            self.left.set(Some(now));
        }
        (now < end).then(|| {
            s.wake(end);
            (value, false)
        })
    }
    /// Drops a closed value whose exit of `exit` milliseconds is over.
    /// From the scene's tick, for what should not stay in memory; one
    /// that holds a secret clears it on closing instead of waiting.
    pub fn sweep(&mut self, now: u64, exit: u32) {
        if !self.open && self.left.get().is_some_and(|t| now >= t + u64::from(exit)) {
            self.value = None;
        }
    }
}
