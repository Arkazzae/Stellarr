use super::*;
impl ChatScene {
    /// Opens a dialog that waits for an answer, over whatever is open.
    #[cfg(test)]
    pub(crate) fn waiting_dialog(&mut self) {
        let pick = admin::notices::personal();
        self.tools.show(pick.0.clone(), "", vec![pick]);
        self.choose(0);
    }
}
