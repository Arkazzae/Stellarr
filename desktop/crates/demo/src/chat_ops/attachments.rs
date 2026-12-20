use super::*;
use std::path::Path;
use stellarr_client::chat_ops::MAX_ATTACHMENTS;

impl ChatScene {
    pub(super) fn add_file(&mut self, path: &Path) -> bool {
        if self.panel.reading()
            && (!self.tools.is_open()
                || self.tools.thread.is_some()
                    && self
                        .tools
                        .choices
                        .iter()
                        .any(|(_, p)| matches!(p, Pick::Poll)))
        {
            let Some(target) = self.panel.reply_target() else {
                return true;
            };
            let caption = self.thread_caption().to_owned();
            self.tools.thread = Some(target);
            self.tools.edit.insert(&caption);
        }
        let t = &mut self.tools;
        if t.is_open()
            && t.upload_target.is_none()
            && !t.choices.iter().any(|(_, p)| matches!(p, Pick::Poll))
        {
            return false;
        }
        if t.upload_target.is_some_and(|target| target != self.active) {
            t.error = tr!(
                "Zmieniono kanał. Wybierz pliki ponownie.",
                "Channel changed. Choose files again.",
                "Kanal gewechselt. Dateien neu wählen."
            )
            .into();
        } else if t.files.iter().any(|p| p == path) {
            t.error = tr!(
                "Ten plik jest już na liście.",
                "File already added.",
                "Datei bereits hinzugefügt."
            )
            .into();
        } else if t.files.len() == MAX_ATTACHMENTS {
            t.error = tr!(
                "Maksymalnie 10 plików. Pominięto kolejny plik.",
                "Limit of 10 files. Extra file skipped.",
                "Höchstens 10 Dateien. Weitere Datei übersprungen."
            )
            .into();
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
                if self.tools.thread.is_some() {
                    tr!("Wyślij w wątku", "Send in thread", "Im Thread senden").into()
                } else {
                    tr_fmt!(
                        "Wyślij do #{}",
                        "Send to #{}",
                        "An #{} senden",
                        self.channel(self.active)
                    )
                },
                Pick::Upload,
            ));
        }
        if files.len() < MAX_ATTACHMENTS {
            choices.push((
                tr!("+ Dodaj pliki", "+ Add files", "+ Dateien hinzufügen").into(),
                Pick::Browse,
            ));
        }
        for (i, path) in files.iter().enumerate() {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            choices.push((
                tr_fmt!(
                    "Usuń    ·    {name}",
                    "Remove    ·    {name}",
                    "Entfernen    ·    {name}"
                ),
                Pick::RemoveFile(i),
            ));
        }
        if !files.is_empty() {
            choices.push((
                if self.tools.thread.is_some() {
                    tr!(
                        "Zaplanuj w wątku…",
                        "Schedule in thread…",
                        "Im Thread planen…"
                    )
                    .into()
                } else {
                    tr_fmt!(
                        "Zaplanuj do #{}…",
                        "Schedule for #{}…",
                        "Für #{} planen…",
                        self.channel(self.active)
                    )
                },
                Pick::Agenda(Box::new(agenda::Step::Files(self.active))),
            ));
        }
        self.tools.show(
            tr_fmt!(
                "Załączniki {}/{} · do 64 MiB każdy",
                "Attachments {}/{} · up to 64 MiB each",
                "Anhänge {}/{} · je bis 64 MiB",
                files.len(),
                MAX_ATTACHMENTS
            ),
            tr!(
                "Opcjonalny opis",
                "Optional caption",
                "Optionale Beschreibung"
            ),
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
