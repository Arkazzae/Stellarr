use super::*;
use stellarr_client::chat_ops::admin::assets::Picture;

#[derive(Clone)]
pub(crate) enum Step {
    ChoosePicture(Picture, Option<String>),
    Picture(Picture, Option<String>, Option<PathBuf>),
}
fn local(label: impl Into<String>, step: Step) -> Choice {
    (label.into(), Pick::Asset(Box::new(step)))
}
impl ChatScene {
    pub(in crate::chat_ops) fn choose_asset(&mut self, step: Step) {
        let t = &mut self.tools;
        match step {
            Step::ChoosePicture(..) => self.action = Some(Action::BrowseImage),
            Step::Picture(kind, expected, path) => {
                let mut items = vec![request(web!("friends.cancel"), Request::Account)];
                let (button, summary) = match &path {
                    None => (
                        web!("common.remove"),
                        tr_fmt!(
                            "{} · Trwale usunąć obraz z konta?",
                            "{} · Permanently delete image from account?",
                            "{} · Bild dauerhaft aus dem Konto löschen?",
                            kind.label()
                        ),
                    ),
                    Some(file) => {
                        let name = file.file_name().unwrap_or_default().to_string_lossy();
                        let notice = if kind == Picture::Wallpaper {
                            tr!(
                                "Prywatna tapeta zostanie zapisana jako JPEG, do 2560 px.",
                                "Private wallpaper will be saved as JPEG, up to 2560 px.",
                                "Privater Hintergrund wird als JPEG mit bis zu 2560 px gespeichert."
                            )
                        } else {
                            tr!(
                                "Publiczny obraz profilu. Plik może zawierać metadane lokalizacji.",
                                "Public profile image. File may include location metadata.",
                                "Öffentliches Profilbild. Datei kann Standortdaten enthalten."
                            )
                        };
                        (
                            web!("profile.sendTitle"),
                            format!("{} · {name}. {notice}", kind.label()),
                        )
                    }
                };
                bots::info(&mut items, &summary, self.geometry.w);
                items.push(request(button, Request::Picture(kind, expected, path)));
                t.show(tr!("Obraz konta", "Account image", "Kontobild"), "", items);
            }
        }
    }
    /// Opens the confirmation for a picture chosen or removed in the settings sheet.
    pub(crate) fn confirm_picture(
        &mut self,
        kind: Picture,
        expected: Option<String>,
        path: Option<PathBuf>,
    ) {
        self.choose_asset(Step::Picture(kind, expected, path))
    }
    /// A picture confirmation is waiting for the server.
    pub(crate) fn picture_dialog(&self) -> bool {
        self.tools.busy
            && self
                .tools
                .choices
                .iter()
                .any(|c| matches!(c.1, Pick::Run(Op::Admin(Request::Picture(..)))))
    }
    pub(crate) fn close_tools(&mut self) {
        self.tools = Tools::default()
    }
    #[cfg(test)]
    pub(crate) fn tool_labels(&self) -> (Vec<String>, bool) {
        (
            self.tools.choices.iter().map(|c| c.0.clone()).collect(),
            self.tools.busy,
        )
    }
    #[cfg(test)]
    pub(crate) fn choose_tool(&mut self, i: usize) {
        self.choose(i)
    }
    pub fn image_selected(&mut self, path: PathBuf) {
        if let Some((kind, expected)) = self.settings_picture() {
            self.confirm_picture(kind, expected, Some(path));
            return;
        }
        if !self.tools.is_open() && self.sheet_image(path.clone()) {
            return;
        }
        let t = &self.tools;
        let Some((_, Pick::Asset(step))) = t.choices.get(t.selected) else {
            return;
        };
        if let Step::ChoosePicture(kind, expected) = &**step {
            self.choose_asset(Step::Picture(*kind, expected.clone(), Some(path)));
        }
    }
}

pub(super) fn pictures(rows: &mut Vec<Choice>, account: &Account) {
    for kind in [Picture::Avatar, Picture::Banner, Picture::Wallpaper] {
        let current = kind.url(account).map(str::to_owned);
        let label = if current.is_some() {
            tr!("Zastąp", "Replace", "Ersetzen")
        } else {
            tr!("Dodaj", "Add", "Hinzufügen")
        };
        rows.push(local(
            format!("{} · {label} · {} MiB", kind.label(), kind.mib()),
            Step::ChoosePicture(kind, current.clone()),
        ));
        if current.is_some() {
            rows.push(local(
                tr_fmt!("{} · Usuń…", "{} · Delete…", "{} · Löschen…", kind.label()),
                Step::Picture(kind, current, None),
            ))
        }
    }
}
