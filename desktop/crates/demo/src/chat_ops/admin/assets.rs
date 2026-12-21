use super::*;
use stellarr_client::chat_ops::admin::assets::{self, Action as Change, Image, Picture, View};

#[derive(Clone)]
pub(crate) enum Step {
    Name,
    ChoosePicture(Picture, Option<String>),
    Picture(Picture, Option<String>, Option<PathBuf>),
    Browse(Image),
    Confirm(Change),
}
fn local(label: impl Into<String>, step: Step) -> Choice {
    (label.into(), Pick::Asset(Box::new(step)))
}
pub(super) fn menu() -> Choice {
    request(
        tr!(
            "Ikona i emoji serwera",
            "Server icon and emoji",
            "Serversymbol und Emoji"
        ),
        Request::Assets(Change::List),
    )
}
pub(super) fn list(t: &mut Tools, view: View) {
    let icon = view.server.icon_url;
    let mut items = vec![request(
        tr!(
            "Wróć do ustawień",
            "Back to settings",
            "Zurück zu Einstellungen"
        ),
        Request::Menu,
    )];
    items.push(local(
        if icon.is_some() {
            tr!(
                "Zastąp ikonę · do 4 MiB",
                "Replace icon · up to 4 MiB",
                "Symbol ersetzen · bis 4 MiB"
            )
        } else {
            tr!(
                "Dodaj ikonę · do 4 MiB",
                "Add icon · up to 4 MiB",
                "Symbol hinzufügen · bis 4 MiB"
            )
        },
        Step::Browse(Image::Icon(icon.clone())),
    ));
    if let Some(url) = icon {
        items.push(local(
            tr!("Usuń ikonę…", "Delete icon…", "Symbol löschen…"),
            Step::Confirm(Change::RemoveIcon(url)),
        ));
    }
    items.push(local(
        tr!(
            "+ Nowe emoji · do 512 KiB",
            "+ New emoji · up to 512 KiB",
            "+ Neues Emoji · bis 512 KiB"
        ),
        Step::Name,
    ));
    for e in view.emoji {
        items.push(local(
            tr_fmt!("Usuń {}…", "Delete {}…", "{} löschen…", e.shortcode),
            Step::Confirm(Change::DeleteEmoji(e)),
        ));
    }
    t.show(
        tr_fmt!(
            "Grafiki · {}",
            "Images · {}",
            "Bilder · {}",
            view.server.name
        ),
        "",
        items,
    )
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
            Step::Name => t.show(
                tr!("Nowe emoji", "New emoji", "Neues Emoji"),
                tr!("Kod emoji", "Emoji code", "Emoji-Code"),
                vec![
                    local(
                        tr!("Wybierz obraz…", "Choose image…", "Bild auswählen…"),
                        Step::Browse(Image::Emoji(String::new())),
                    ),
                    menu(),
                ],
            ),
            Step::Browse(target) => {
                if matches!(target, Image::Emoji(_))
                    && let Err(e) = assets::shortcode(&t.edit.body)
                {
                    t.error = language::worker_message(e).into();
                    return;
                }
                self.action = Some(Action::BrowseImage)
            }
            Step::Confirm(action) => {
                let mut items = vec![menu()];
                items[0].0 = web!("friends.cancel").into();
                let (button, detail) = match &action {
                    Change::DeleteEmoji(e) => (
                        tr!("Usuń emoji", "Delete emoji", "Emoji löschen"),
                        tr_fmt!(
                            "Usunąć {} z serwera?",
                            "Delete {} from server?",
                            "{} vom Server löschen?",
                            e.shortcode
                        ),
                    ),
                    Change::RemoveIcon(_) => (
                        tr!("Usuń ikonę", "Delete icon", "Symbol löschen"),
                        tr!(
                            "Usunąć ikonę serwera?",
                            "Delete server icon?",
                            "Serversymbol löschen?"
                        )
                        .to_owned(),
                    ),
                    Change::Upload(target, path) => {
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        let what = match target {
                            Image::Icon(_) => {
                                tr!("Ikona serwera", "Server icon", "Serversymbol").into()
                            }
                            Image::Emoji(code) => format!("Emoji :{code}:"),
                        };
                        (
                            tr!("Wyślij obraz", "Upload image", "Bild hochladen"),
                            tr_fmt!(
                                "{what} · {name}. Obraz będzie widoczny dla członków serwera.",
                                "{what} · {name}. Server members can see this image.",
                                "{what} · {name}. Servermitglieder können dieses Bild sehen."
                            ),
                        )
                    }
                    Change::List => return,
                };
                bots::info(&mut items, &detail, self.geometry.w);
                items.push(request(button, Request::Assets(action)));
                t.show(
                    tr!("Potwierdź zmianę", "Confirm change", "Änderung bestätigen"),
                    "",
                    items,
                )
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
            return;
        }
        let Step::Browse(mut target) = *step.clone() else {
            return;
        };
        if let Image::Emoji(name) = &mut target {
            let Ok(code) = assets::shortcode(&t.edit.body) else {
                return;
            };
            *name = code
        }
        self.choose_asset(Step::Confirm(Change::Upload(target, path)));
    }
}

#[test]
fn image_picker_requires_explicit_confirmation() {
    let mut scene = ChatScene::connected(320, 580, "S".into(), "Me".into(), vec!["general".into()]);
    scene.choose_asset(Step::Name);
    scene.choose(0);
    assert!(scene.take_action().is_none());
    scene.tools.edit.insert("new_code");
    scene.choose(0);
    assert_eq!(scene.take_action(), Some(Action::BrowseImage));
    scene.image_selected("test.png".into());
    assert!(scene.take_action().is_none());
    assert!(matches!(
        scene.tools.choices[0].1,
        Pick::Run(Op::Admin(Request::Assets(Change::List)))
    ));
    scene.choose(scene.tools.choices.len() - 2);
    assert!(
        matches!(scene.take_action(),Some(Action::Chat(_,Op::Admin(Request::Assets(Change::Upload(Image::Emoji(name),_))))) if name=="new_code")
    );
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
