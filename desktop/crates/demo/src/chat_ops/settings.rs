use super::*;
use stellarr_client::chat_ops::{admin::Request, appearance::Change};
impl ChatScene {
    pub(crate) fn setting_request(&mut self, index: usize) {
        let pick = match index {
            0 => admin::request(web!("settings.group.account"), Request::Account),
            1 => return self.open_security(crate::settings_security::Page::Login),
            2 => admin::notices::personal(),
            5 => run(
                web!("settings.sessions.title"),
                Op::Security(stellarr_client::chat_ops::security::Op::Activity),
            ),
            4 => {
                if self.in_stage_window(|chat| chat.setting_request(4)) {
                    return;
                }
                if let Some(v) = &mut self.voice {
                    if v.source().is_some() {
                        self.notice(tr!(
                            "Najpierw zatrzymaj obraz.",
                            "Stop video first.",
                            "Zuerst Video stoppen."
                        ));
                        return;
                    }
                    self.shell.media_open = true;
                    self.shell.media_focus = None;
                    self.shell.sound_page = Some(6);
                    if v.connected {
                        v.discover()
                    } else {
                        v.scan_local()
                    }
                }
                return;
            }
            _ => return self.open_admin(),
        };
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
