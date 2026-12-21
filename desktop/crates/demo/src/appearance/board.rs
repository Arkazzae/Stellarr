use super::*;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use stellarr_client::chat_ops::appearance::Imported;

#[derive(Default)]
pub(super) struct Board {
    pub open: bool,
    pub name: Draft,
    pub css: Draft,
    pub pending: bool,
    pub role: Option<(usize, String)>,
    file: Option<Receiver<Result<Option<Imported>, &'static str>>>,
    pub question: Option<question::Question>,
}
impl Board {
    pub fn sync(&mut self, t: &Theme) {
        self.pending = false;
        self.role = None;
        if let Some(c) = t.selected() {
            self.name = Draft::default();
            self.name.insert(&c.name);
            self.css = Draft::default();
            self.css.insert(&c.declarations(t.accent));
            self.css.caret = 0;
        } else {
            self.open = false;
        }
    }
    pub fn loading(&self) -> bool {
        self.file.is_some()
    }
    pub fn cancel(&mut self) {
        self.question = None;
        self.file = None;
        self.open = false;
        self.pending = false;
        self.role = None;
    }
}
/// Why a file is not taken, in the web's words.
fn refused(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::NotOurs => web!("theme.file.notOurs"),
        Refusal::Colours => web!("theme.file.colours"),
        Refusal::TooLarge => web!("theme.file.tooLarge"),
        Refusal::Unreadable => web!("theme.file.unreadable"),
    }
}
impl ChatScene {
    pub fn theme_file(
        &mut self,
        path: std::path::PathBuf,
        export: bool,
        wake: impl FnOnce() + Send + 'static,
    ) {
        let a = &mut self.appearance;
        if !a.open || a.board.loading() {
            return;
        }
        let t = a.current.clone();
        let (tx, rx) = mpsc::channel();
        a.board.file = Some(rx);
        std::thread::spawn(move || {
            let result = if export {
                t.export(&path).map(|_| None).map_err(|_| {
                    tr!(
                        "Nie zapisano pliku. Ta nazwa może być zajęta.",
                        "The file was not saved. The name may be taken.",
                        "Datei nicht gespeichert. Der Name ist vielleicht vergeben."
                    )
                })
            } else {
                Imported::load(&path).map(Some).map_err(refused)
            };
            if tx.send(result).is_ok() {
                wake()
            }
        });
    }
    pub fn receive_theme_file(&mut self) -> bool {
        let a = &mut self.appearance;
        let Some(rx) = &a.board.file else {
            return false;
        };
        let result = rx.try_recv();
        if matches!(result, Err(TryRecvError::Empty)) {
            return false;
        }
        a.board.file = None;
        match result {
            Ok(Ok(Some(import))) => {
                a.error = None;
                self.ask_to_replace_theme(question::Asked::File(Box::new(import)));
            }
            Ok(Ok(None)) => {
                a.error = Some(tr!(
                    "Wyeksportowano paletę",
                    "Palette exported",
                    "Palette exportiert"
                ))
            }
            Ok(Err(error)) => a.error = Some(error),
            // The thread is gone without an answer.
            Err(_) => a.error = Some(web!("theme.file.unreadable")),
        }
        true
    }
    /// A copy of a ready palette becomes the person's own, to be edited.
    pub(super) fn copy_palette(&mut self, preset: usize) {
        let a = &mut self.appearance;
        let mut t = a.current.clone();
        let mut mine = Custom::fork(preset);
        mine.rename(&tr_fmt!("Mój {}", "My {}", "Mein {}", mine.name));
        t.custom = Some(mine.into());
        t.own = true;
        t.preset = 0;
        self.edit_palette(t);
    }
    /// A file's theme becomes the person's own palette, on the dark scheme.
    pub(super) fn take_theme(&mut self, import: Imported) {
        let a = &mut self.appearance;
        let mut t = a.current.clone();
        t.custom = Some(import.custom.into());
        t.own = true;
        t.preset = 0;
        t.light = false;
        t.system = false;
        t.accent = None;
        // A picture goes onto the account, so it is a question of its own.
        let account = a.profile.account.is_some();
        self.edit_palette(t);
        if let Some((data, shown)) = import.wallpaper.filter(|_| account) {
            self.ask_theme_question(question::Asked::FileWallpaper(data, shown), None)
        }
    }
    fn edit_palette(&mut self, t: Theme) {
        let a = &mut self.appearance;
        a.board.open = true;
        a.board.sync(&t);
        self.choose_theme(t);
        self.sync_hex();
        self.scroll_to_board();
    }
    pub(super) fn scroll_to_board(&mut self) {
        let l = self.settings_layout();
        if let Some(item) = l.items.iter().find(|i| i.target == Target::Name) {
            self.appearance.scroll = (item.rect.y + l.offset - l.body.y - 30).clamp(0, l.max);
            self.appearance.focus = Some(Target::Name);
        }
    }
    pub(super) fn board_key(&mut self, e: &Event) -> bool {
        use Target::*;
        let a = &mut self.appearance;
        let Some(focus) = a.focus else { return false };
        if !matches!(focus, Role(_) | Name | Css) {
            return false;
        }
        if let Role(i) = focus {
            if !matches!(
                e,
                Event::Text(_) | Event::Key(Key::Delete | Key::Backspace | Key::SelectAll)
            ) {
                return false;
            }
            let Some(c) = &mut a.current.custom else {
                return false;
            };
            let mut s = a
                .board
                .role
                .as_ref()
                .filter(|(j, _)| *j == i)
                .map_or_else(|| c.hex(i), |(_, s)| s.clone());
            match e {
                Event::Text(value) => {
                    let v = value.trim().trim_start_matches('#');
                    if !v.bytes().all(|b| b.is_ascii_hexdigit()) || v.len() > 8 {
                        return true;
                    }
                    if s.len() == 8
                        || v.len() >= 6
                        || a.board.role.as_ref().is_none_or(|(j, _)| *j != i)
                    {
                        s.clear()
                    }
                    if s.len() + v.len() <= 8 {
                        s.push_str(v)
                    }
                }
                Event::Key(Key::Backspace) => {
                    s.pop();
                }
                _ => s.clear(),
            }
            let valid = Arc::make_mut(c).set_hex(i, &s);
            a.board.role = Some((i, s));
            if valid {
                a.error = None;
                let t = a.current.clone();
                a.board.css = Draft::default();
                a.board
                    .css
                    .insert(&t.selected().unwrap().declarations(t.accent));
                a.board.css.caret = 0;
                self.choose_theme(t);
            }
            return true;
        }
        let d = if focus == Name {
            &mut a.board.name
        } else {
            &mut a.board.css
        };
        let prev = d.body.clone();
        match e {
            Event::Key(Key::Copy | Key::Cut) => {
                let range = d.selection();
                if !range.is_empty() {
                    self.action = Some(Action::Copy(d.body[range].to_owned()));
                    if matches!(e, Event::Key(Key::Cut)) {
                        d.insert("")
                    }
                }
            }
            Event::Key(Key::SelectAll) => {
                d.anchor = Some(0);
                d.caret = d.body.len();
            }
            Event::Key(Key::Enter) if focus == Css => d.insert_limited("\n", 4096),
            Event::Key(k) | Event::Extend(k)
                if matches!(
                    k,
                    Key::Home | Key::End | Key::Left | Key::Right | Key::Delete | Key::Backspace
                ) =>
            {
                d.move_key(*k, matches!(e, Event::Extend(_)))
            }
            Event::Text(text) if focus == Css => {
                if d.body.len() - d.selection().len() + text.len() > 4096 {
                    a.error = Some(tr!("Za długi CSS", "CSS is too long", "CSS zu lang"));
                    return true;
                }
                d.insert_limited(text, 4096)
            }
            Event::Text(text) => {
                if !text.chars().any(char::is_control) {
                    d.insert_limited(text, 256)
                }
            }
            _ => return false,
        }
        if prev != d.body {
            if focus == Css {
                a.board.pending = true;
            } else {
                let mut t = a.current.clone();
                if let Some(c) = &mut t.custom {
                    Arc::make_mut(c).rename(&a.board.name.body);
                }
                self.choose_theme(t);
            }
        }
        true
    }
}
