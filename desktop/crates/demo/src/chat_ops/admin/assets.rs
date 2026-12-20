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
    request("Ikona i emoji serwera", Request::Assets(Change::List))
}
pub(super) fn list(t: &mut Tools, view: View) {
    let icon = view.server.icon_url;
    let mut items = vec![request("Wróć do ustawień", Request::Menu)];
    items.push(local(
        if icon.is_some() {
            "Zastąp ikonę · do 4 MiB"
        } else {
            "Dodaj ikonę · do 4 MiB"
        },
        Step::Browse(Image::Icon(icon.clone())),
    ));
    if let Some(url) = icon {
        items.push(local("Usuń ikonę…", Step::Confirm(Change::RemoveIcon(url))));
    }
    items.push(local("+ Nowe emoji · do 512 KiB", Step::Name));
    for e in view.emoji {
        items.push(local(
            format!("Usuń {}…", e.shortcode),
            Step::Confirm(Change::DeleteEmoji(e)),
        ));
    }
    t.show(format!("Grafiki · {}", view.server.name), "", items)
}
impl ChatScene {
    pub(in crate::chat_ops) fn choose_asset(&mut self, step: Step) {
        let t = &mut self.tools;
        match step {
            Step::ChoosePicture(..) => self.action = Some(Action::BrowseImage),
            Step::Picture(kind, expected, path) => {
                let mut items = vec![request("Anuluj", Request::Account)];
                let (button, summary) = match &path {
                    None => (
                        "Usuń",
                        format!("{} · Trwale usunąć obraz z konta?", kind.label()),
                    ),
                    Some(file) => {
                        let name = file.file_name().unwrap_or_default().to_string_lossy();
                        let notice = if kind == Picture::Wallpaper {
                            "Prywatna tapeta zostanie zapisana jako JPEG, do 2560 px."
                        } else {
                            "Publiczny obraz profilu. Plik może zawierać metadane lokalizacji."
                        };
                        ("Wyślij", format!("{} · {name}. {notice}", kind.label()))
                    }
                };
                bots::info(&mut items, &summary, self.geometry.w);
                items.push(request(button, Request::Picture(kind, expected, path)));
                t.show("Obraz konta", "", items);
            }
            Step::Name => t.show(
                "Nowe emoji",
                "Kod emoji",
                vec![
                    local("Wybierz obraz…", Step::Browse(Image::Emoji(String::new()))),
                    menu(),
                ],
            ),
            Step::Browse(target) => {
                if matches!(target, Image::Emoji(_))
                    && let Err(e) = assets::shortcode(&t.edit.body)
                {
                    t.error = e.into();
                    return;
                }
                self.action = Some(Action::BrowseImage)
            }
            Step::Confirm(action) => {
                let mut items = vec![menu()];
                items[0].0 = "Anuluj".into();
                let (button, detail) = match &action {
                    Change::DeleteEmoji(e) => {
                        ("Usuń emoji", format!("Usunąć {} z serwera?", e.shortcode))
                    }
                    Change::RemoveIcon(_) => ("Usuń ikonę", "Usunąć ikonę serwera?".to_owned()),
                    Change::Upload(target, path) => {
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        let what = match target {
                            Image::Icon(_) => "Ikona serwera".into(),
                            Image::Emoji(code) => format!("Emoji :{code}:"),
                        };
                        (
                            "Wyślij obraz",
                            format!("{what} · {name}. Obraz będzie widoczny dla członków serwera."),
                        )
                    }
                    Change::List => return,
                };
                bots::info(&mut items, &detail, self.geometry.w);
                items.push(request(button, Request::Assets(action)));
                t.show("Potwierdź zmianę", "", items)
            }
        }
    }
    pub fn image_selected(&mut self, path: PathBuf) {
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
            "Zastąp"
        } else {
            "Dodaj"
        };
        rows.push(local(
            format!("{} · {label} · {} MiB", kind.label(), kind.mib()),
            Step::ChoosePicture(kind, current.clone()),
        ));
        if current.is_some() {
            rows.push(local(
                format!("{} · Usuń…", kind.label()),
                Step::Picture(kind, current, None),
            ))
        }
    }
}
