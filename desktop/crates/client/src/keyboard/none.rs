//! A system nobody has written this for.
use super::{Held, Leave};

pub fn leave(_: bool) -> Leave {
    Leave::No
}
pub struct Keyboard;
impl Keyboard {
    pub fn open() -> Option<Self> {
        None
    }
    pub fn down(&mut self, _: &[Option<u32>]) -> Option<Vec<bool>> {
        None
    }
    pub fn held(&mut self) -> Option<Held> {
        None
    }
}
