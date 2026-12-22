//! Nothing is asked of a system without its own file here.
pub(super) enum Guard {}
impl Guard {
    pub fn hold(_: super::What) -> Option<Self> {
        None
    }
}
