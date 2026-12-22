use super::*;
use stellarr_client::chat_ops::appearance::Change;
impl ChatScene {
    /// Opens a dialog that waits for an answer, over whatever is open.
    #[cfg(test)]
    pub(crate) fn waiting_dialog(&mut self) {
        let pick = admin::notices::personal();
        self.tools.show(pick.0.clone(), "", vec![pick]);
        self.choose(0);
    }
    pub(crate) fn save_theme(&mut self, change: Change) {
        self.tools.show(
            tr!(
                "Zapis wyglądu",
                "Saving appearance",
                "Darstellung speichern"
            ),
            "",
            vec![run(
                tr!("Zapisz na koncie", "Save to account", "Im Konto speichern"),
                Op::Appearance(Some(change)),
            )],
        );
        self.choose(0);
    }
}
