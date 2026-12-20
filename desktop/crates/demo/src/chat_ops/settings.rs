use super::*;
use stellarr_client::chat_ops::{admin::Request, appearance::Change};
impl ChatScene {
    pub(crate) fn setting_request(&mut self, index: usize) {
        let pick = match index {
            0 => admin::request("Konto", Request::Account),
            1 => security::overview(),
            2 => admin::notices::personal(),
            _ => return self.open_admin(),
        };
        self.tools.show(pick.0.clone(), "", vec![pick]);
        self.choose(0);
    }
    pub(crate) fn save_theme(&mut self, change: Change) {
        self.tools.show(
            "Zapis wyglądu",
            "",
            vec![run("Zapisz na koncie", Op::Appearance(Some(change)))],
        );
        self.choose(0);
    }
}
