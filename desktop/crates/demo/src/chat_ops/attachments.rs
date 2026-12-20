use super::*;
use std::path::Path;
use stellarr_client::chat_ops::MAX_ATTACHMENTS;

impl ChatScene {
    pub(super) fn add_file(&mut self, path: &Path) -> bool {
        let t = &mut self.tools;
        if t.is_open()
            && t.upload_target.is_none()
            && !t.choices.iter().any(|(_, p)| matches!(p, Pick::Poll))
        {
            return false;
        }
        if t.upload_target.is_some_and(|target| target != self.active) {
            t.error = "Zmieniono kanał. Wybierz pliki ponownie.".into();
        } else if t.files.iter().any(|p| p == path) {
            t.error = "Ten plik jest już na liście.".into();
        } else if t.files.len() == MAX_ATTACHMENTS {
            t.error = "Maksymalnie 10 plików. Pominięto kolejny plik.".into();
        } else {
            t.files.push(path.to_path_buf());
            self.file_list();
        }
        true
    }

    pub(super) fn file_list(&mut self) {
        let files = std::mem::take(&mut self.tools.files);
        let caption = std::mem::take(&mut self.tools.edit);
        let mut choices = vec![];
        if !files.is_empty() {
            choices.push((
                format!("Wyślij do #{}", self.channel(self.active)),
                Pick::Upload,
            ));
        }
        if files.len() < MAX_ATTACHMENTS {
            choices.push(("+ Dodaj pliki".into(), Pick::Browse));
        }
        for (i, path) in files.iter().enumerate() {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            choices.push((format!("Usuń    ·    {name}"), Pick::RemoveFile(i)));
        }
        if !files.is_empty() {
            choices.push((
                format!("Zaplanuj do #{}…", self.channel(self.active)),
                Pick::Agenda(Box::new(agenda::Step::Files(self.active))),
            ));
        }
        self.tools.show(
            format!(
                "Załączniki {}/{} · do 64 MiB każdy",
                files.len(),
                MAX_ATTACHMENTS
            ),
            "Opcjonalny opis",
            choices,
        );
        self.tools.edit = caption;
        self.tools.files = files;
        self.tools.upload_target = Some(self.active);
    }
}

#[test]
fn multi_drop_keeps_caption_deduplicates_and_guards_target() {
    let mut scene = ChatScene::connected(
        420,
        640,
        "Home".into(),
        "Me".into(),
        vec!["one".into(), "two".into()],
    );
    scene.event(Event::Drop("first.png".into()), 0);
    scene.event(Event::Text("opis".into()), 0);
    scene.event(Event::Drop("first.png".into()), 0);
    assert_eq!(scene.tools.files.len(), 1);
    for n in 1..=10 {
        scene.event(Event::Drop(format!("{n}.png").into()), 0);
    }
    assert_eq!(scene.tools.files.len(), 10);
    assert!(!scene.tools.error.is_empty());
    assert!(scene.take_action().is_none());
    scene.choose(1);
    assert_eq!(scene.tools.files.len(), 9);
    assert_eq!(scene.tools.edit.body, "opis");
    scene.choose(1);
    assert_eq!(scene.take_action(), Some(Action::Browse));
    scene.active = 1;
    scene.choose(0);
    assert!(scene.take_action().is_none());
    scene.active = 0;
    scene.choose(0);
    assert!(
        matches!(scene.take_action(),Some(Action::Chat(0,Op::Upload(paths,body,_))) if paths.len()==9 && paths[0]==Path::new("1.png") && body=="opis")
    );
}
