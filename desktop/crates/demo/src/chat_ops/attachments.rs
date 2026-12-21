use super::*;
use std::path::Path;
use stellarr_client::chat_ops::{MAX_ATTACHMENTS, uploads::Source};

impl ChatScene {
    pub(super) fn add_file(&mut self, path: &Path) -> bool {
        // The channel's own field takes files as chips over it, as the
        // web's composer does; the plus menu closes behind them.
        if !self.panel.reading() && self.tools.thread.is_none() {
            if !self.chips_take_drop() {
                return false;
            }
            if self.tools.is_open() {
                self.tools = Tools::default();
            }
            self.add_chip(Source::Path(path.to_path_buf()));
            return true;
        }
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
fn channel_drops_become_chips_and_the_eleventh_is_refused() {
    let mut scene = ChatScene::connected(
        420,
        640,
        "Home".into(),
        "Me".into(),
        vec!["one".into(), "two".into()],
    );
    scene.open_attach();
    scene.event(Event::Drop("first.png".into()), 0);
    // The menu closes behind the file, and the caption stays in the field.
    assert!(!scene.tools.is_open());
    scene.focus.focused = Some(Control::Input);
    scene.event(Event::Text("opis".into()), 0);
    for n in 2..=11 {
        scene.event(Event::Drop(format!("{n}.png").into()), 0);
    }
    assert_eq!(scene.chips.list(0).len(), MAX_ATTACHMENTS);
    assert_eq!(
        scene.live.as_ref().unwrap().notice,
        web!("composer.attachmentLimit")
    );
    let ops = scene.take_uploads();
    assert_eq!(ops.len(), MAX_ATTACHMENTS);
    assert!(matches!(&ops[0], (0, Op::Attach(_, Source::Path(p))) if p == Path::new("first.png")));
    assert!(scene.take_action().is_none());
    assert_eq!(scene.room().draft.body, "opis");
    // Another channel's field has none of them.
    scene.active = 1;
    assert!(!scene.chips.any(1));
}
