//! The server's own emoji, the web's `EmojiPane`: a grid of them, and the
//! editor of the one being added, which starts from its picture and offers
//! the file's name as its code.
use super::frame::{Frame, Paint, sized};
use super::panes::{Block, Tone, button};
use super::piece::{Drawn, Piece, Said};
use super::rows::Words;
use super::*;
use crate::controls::{Place, State, Well};
use std::path::Path;
use stellarr_client::images::emoji::Icon;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, centred_in, in_input, mono};

/// An emoji being added.
#[derive(Default)]
pub(super) struct Adding {
    /// The file dialog is open for it.
    choosing: bool,
    file: Option<File>,
    /// It is on its way, and what it is called stays as it was sent.
    pub sending: bool,
}
struct File {
    path: PathBuf,
    picture: Option<Arc<Icon>>,
}

/// What a code may contain, out of what is typed or pasted.
pub(super) fn sanitised(typed: &str) -> String {
    let code = |c: &char| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_';
    typed.to_lowercase().chars().filter(code).collect()
}
/// A letter without its accent.
fn plain(c: char) -> char {
    match c {
        'à'..='å' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'è'..='ë' | 'ę' | 'ě' => 'e',
        'ì'..='ï' => 'i',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò'..='ö' | 'ő' => 'o',
        'ś' | 'š' => 's',
        'ù'..='ü' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        c => c,
    }
}
/// "Party Frog.png" suggests `party_frog`; a name with nothing usable gets
/// `emoji`.
fn suggested(path: &Path) -> String {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let mut code = String::new();
    for c in name.to_lowercase().chars().map(plain) {
        if c.is_ascii_alphanumeric() {
            code.push(c);
        } else if !code.is_empty() && !code.ends_with('_') {
            code.push('_');
        }
    }
    code.truncate(32);
    let code = code.trim_end_matches('_');
    if code.len() < 2 {
        "emoji".into()
    } else {
        code.into()
    }
}
/// Codes arrive both bare and in their colons.
fn coded(emoji: &Emoji) -> String {
    format!(":{}:", emoji.shortcode.trim_matches(':'))
}

impl ChatScene {
    pub(super) fn emoji_pane(&self, b: &mut Vec<Block>) {
        let title = web!("srv.nav.emoji");
        let Some(list) = &self.sheet.emoji else {
            return self.sheet.unread(title, b);
        };
        let busy = self.sheet.busy();
        b.push(Block::Counted(title.into(), list.len().to_string()));
        if list.is_empty() {
            b.push(Words::empty(web!("srv.emoji.empty")));
        } else {
            b.push(Block::Own(Box::new(Grid {
                list: list.clone(),
                off: busy,
            })));
        }
        let upload = button(web!("srv.emoji.upload"), Act::UploadEmoji, Tone::Plain);
        b.push(Block::Foot(
            web!("srv.emoji.note").into(),
            vec![upload.icon("upload", 15).off(busy)],
        ));
        let Some(file) = &self.sheet.adding.file else {
            return;
        };
        b.push(Block::Section(
            tr!("Dodaj emoji", "Add emoji", "Emoji hinzufügen").into(),
        ));
        let sending = self.sheet.adding.sending;
        let save = if sending {
            tr!("Dodawanie…", "Adding…", "Wird hinzugefügt…")
        } else {
            tr!("Zapisz emoji", "Save emoji", "Emoji speichern")
        };
        let name = file.path.file_name().unwrap_or_default();
        b.push(Block::Own(Box::new(Editor {
            picture: file.picture.clone(),
            file: name.to_string_lossy().into_owned(),
            buttons: [
                button(web!("common.cancel"), Act::CancelEmoji, Tone::Plain).off(sending),
                button(save, Act::SaveEmoji, Tone::Primary)
                    .off(busy || self.emoji_code().is_none()),
            ],
        })));
    }
    fn emoji_code(&self) -> Option<String> {
        assets::shortcode(&self.sheet.loose.first()?.body).ok()
    }
    pub(super) fn emoji_acts(&mut self, act: Act) {
        match act {
            Act::UploadEmoji => {
                self.sheet.adding.choosing = true;
                self.action = Some(Action::BrowseImage);
            }
            Act::SaveEmoji => {
                let (Some(code), Some(file)) = (self.emoji_code(), &self.sheet.adding.file) else {
                    return;
                };
                let upload = Assets::Upload(Image::Emoji(code), file.path.clone());
                self.sheet_send(Wait::Write, Op::Admin(Request::Assets(upload)));
                self.sheet.adding.sending = true;
            }
            _ if self.sheet.adding.sending => {}
            _ => self.emoji_added(),
        }
    }
    /// Closes the editor.
    pub(super) fn emoji_added(&mut self) {
        self.sheet.adding = Adding::default();
        self.sheet.loose.clear();
        self.sheet.error.clear();
        self.sheet.focus = None;
    }
    /// Takes the picked file if the pane asked for it.
    pub(super) fn emoji_picked(&mut self, path: &Path) -> bool {
        if !std::mem::take(&mut self.sheet.adding.choosing) {
            return false;
        }
        let picture = match assets::emoji_file(path) {
            Ok(picture) => picture.map(Arc::new),
            Err(e) => {
                self.sheet.error = language::worker_message(e).into();
                return true;
            }
        };
        let s = &mut self.sheet;
        s.error.clear();
        s.loose = vec![Draft::default()];
        s.loose[0].insert(&suggested(path));
        s.adding.file = Some(File {
            path: path.to_owned(),
            picture,
        });
        // All of the editor is brought into view, then its name is typed in.
        let f = self.sheet_frame();
        let save = Hit::Act(Act::SaveEmoji);
        if let Some((r, scrolls)) = f.rect(&save) {
            self.reach_sheet_stop(&f, r, save, scrolls);
        }
        self.sheet.focus = Some(Hit::Field(LOOSE));
        true
    }
}

/// `.emoji-grid`: as many columns of 112 px as fit, 10 px apart, three on a
/// phone and two on a narrow one.
struct Grid {
    list: Vec<Emoji>,
    off: bool,
}
const GAP: i32 = 10;
const TILE: u32 = 108;
/// Under the web's 480 px.
fn narrow(f: &Frame) -> bool {
    f.full && f.dialog.width < 480
}
impl Piece for Grid {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        let across = if narrow(f) {
            2
        } else if f.full {
            3
        } else {
            ((at.width as i32 + GAP) / (112 + GAP)).max(1)
        };
        // The remainder is shared out, so the last column ends with the card.
        let left = |n: i32| at.x + n * (at.width as i32 + GAP) / across;
        let (mut n, top) = (0, at.y + 14);
        let large = f.full || f.touch;
        for emoji in self.list {
            let (row, column) = (n / across, n % across);
            let (x, end) = (left(column), left(column + 1) - GAP);
            let y = top + row * (TILE as i32 + GAP);
            let tile = Rect::new(x, y, (end - x).max(1) as u32, TILE);
            let (side, inset) = if large { (44, 2) } else { (28, 5) };
            let bin = Rect::new(end - side as i32 - inset, y + inset, side, side);
            let name = coded(&emoji);
            f.paint.push(Paint::Own(
                tile,
                Box::new(Tile {
                    name: name.clone(),
                    end: if large { 48 } else { 28 },
                }),
            ));
            let act = Act::DeleteEmoji(emoji);
            f.targets.push((bin, Hit::Act(act), true));
            f.paint.push(Paint::Own(
                bin,
                Box::new(Bin {
                    name,
                    tile,
                    shown: large,
                    off: self.off,
                }),
            ));
            n += 1;
        }
        let rows = (n + across - 1) / across;
        (14 + rows * (TILE as i32 + GAP) - GAP) as u32
    }
    fn ruled(&self) -> bool {
        false
    }
    #[cfg(test)]
    fn words(&self) -> String {
        let names: Vec<_> = self.list.iter().map(coded).collect();
        names.join(" ")
    }
}
struct Tile {
    name: String,
    /// Its padding on the right, where the way to delete it is.
    end: i32,
}
impl Drawn for Tile {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, _: State) {
        s.rounded(r, 10, SHEET);
        let (x, w) = (r.x + 10, (r.width as i32 - 10 - self.end).max(1));
        // The picture's 42 px, 7 more and a line of 19, in the middle of
        // what 16 px over and 14 under leave.
        let top = r.y + 21;
        let picture = Rect::new(x + (w - 40) / 2, top + 1, 40, 40);
        if !crate::images::draw_emoji(s, &c.images.emoji, &self.name, picture) {
            icon(s, "smiley", picture.x + 8, picture.y + 8, 24, DIM);
        }
        let name = fitted(&self.name, 12, w as u32);
        let x = x + (w - mono::width(&name, 12) as i32) / 2;
        let y = top + 49 + centred_in(12, 12 * 160, 19);
        mono::draw(s, x, y, &name, 12, DIM);
    }
}
/// A code cut to `room` with an ellipsis.
fn fitted(code: &str, size: u32, room: u32) -> String {
    let mut shown = code.to_owned();
    let mut left = code;
    while !left.is_empty() && mono::width(&shown, size) > room {
        left = &left[..left.char_indices().next_back().map_or(0, |(i, _)| i)];
        shown = format!("{left}…");
    }
    shown
}
/// `.emoji-delete`: there while its tile is pointed at or it has the
/// keyboard, and always on a phone or under a finger.
struct Bin {
    name: String,
    tile: Rect,
    shown: bool,
    off: bool,
}
impl Drawn for Bin {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, at: State) {
        if !(self.shown || at.focus || c.sheet_points_at(self.tile)) {
            return;
        }
        let hot = at.hot && !self.off;
        if hot {
            s.rounded(r, 9, c.appearance.tones.danger_soft);
        }
        let inset = (r.width as i32 - 14) / 2;
        let ink = if hot { RED } else { DIM };
        icon(s, "trash", r.x + inset, r.y + inset, 14, ink);
        if at.focus {
            c.kit(Place::Sheet, SHEET).ring(s, r, 9);
        }
    }
    fn said(&self) -> Said {
        Said {
            name: language::filled(web_form!("settings.deleteEmoji"), &[("name", &self.name)]),
            off: self.off,
            ..Said::default()
        }
    }
}

/// `.emoji-editor-card`: how it will look, what it is called and the ways
/// on.
struct Editor {
    picture: Option<Arc<Icon>>,
    file: String,
    buttons: [panes::Button; 2],
}
/// `.fld-lab`.
const LABEL: Face = Face::new(11, 700).tracking(90);
const SMALL: Face = Face::regular(11);
const HELP: Face = Face::regular(13);
impl Piece for Editor {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        let pad = if f.full { 16 } else { 20 };
        let right = at.x + at.width as i32;
        let start = at.y + pad;
        // The picture is beside the name, or over it where there is no room.
        let (look, x, y) = if narrow(f) {
            let look = Rect::new(at.x, start, at.width, 104);
            (look, at.x, start + 104 + 16)
        } else {
            (Rect::new(at.x, start + 6, 80, 80), at.x + 96, start)
        };
        f.paint
            .push(Paint::Own(look, Box::new(Preview(self.picture))));
        let w = (right - x).max(60) as u32;
        let line = |f: &mut Frame, r: Rect, text: String, face: Face, pitch: u32| {
            f.paint.push(Paint::Faced(r, text, face, pitch, DIM));
        };
        let caption = web!("settings.emojiName").to_uppercase();
        line(f, Rect::new(x, y, w, 18), caption, LABEL, 18);
        let row = Rect::new(x, y + 27, w, 42);
        f.paint.push(Paint::Own(row, Box::new(Colons)));
        let field = Rect::new(row.x + 13, row.y, w.saturating_sub(26), 42);
        f.targets.push((field, Hit::Field(LOOSE), true));
        f.paint.push(Paint::Own(field, Box::new(Code)));
        let file = crate::shell::ellipsize_face(&self.file, SMALL, w);
        line(f, Rect::new(x, y + 75, w, 18), file, SMALL, 18);
        let y = y + 93 + 12;
        let help = web!("settings.emojiNameHelp");
        let x = if f.full { at.x } else { x };
        let w = (right - x).max(60) as u32;
        let high = 20 * HELP.line_count(help, w);
        line(f, Rect::new(x, y, w, high), help.into(), HELP, 20);
        let y = y + high as i32 + 16;
        let sizes = self.buttons.each_ref().map(|b| sized(b, Place::Sheet));
        let tall = Place::Sheet.height(&self.buttons[0].control());
        let mut x = right - (sizes[0] + 8 + sizes[1]) as i32;
        for (b, w) in self.buttons.into_iter().zip(sizes) {
            let r = Rect::new(x, y, w, tall);
            f.targets.push((r, Hit::Act(b.act.clone()), true));
            f.paint.push(Paint::Button(r, b));
            x += w as i32 + 8;
        }
        (y - at.y + pad) as u32 + tall
    }
    #[cfg(test)]
    fn words(&self) -> String {
        let [cancel, save] = &self.buttons;
        format!("{} | {} | {}", self.file, cancel.label, save.label)
    }
}
/// `.emoji-upload-preview`.
struct Preview(Option<Arc<Icon>>);
impl Drawn for Preview {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, _: State) {
        s.rounded(r, 10, FIELD);
        s.border(r, 10, 1, c.appearance.tones.line_subtle);
        if let Some(picture) = &self.0 {
            let (x, y) = (r.width as i32 - 56, r.height as i32 - 56);
            let at = Rect::new(r.x + x / 2, r.y + y / 2, 56, 56);
            crate::images::paint_icon(s, picture, at);
        }
    }
}
/// The colons round the field of the code.
struct Colons;
impl Drawn for Colons {
    fn draw(&self, _: &ChatScene, s: &mut Surface, r: Rect, _: State) {
        let y = r.y + centred_in(14, 14 * 160, r.height);
        for x in [r.x, r.x + r.width as i32 - 8] {
            mono::draw(s, x, y, ":", 14, DIM);
        }
    }
}
/// The code as it is typed.
struct Code;
impl Drawn for Code {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, at: State) {
        let focus = c.sheet.focus == Some(Hit::Field(LOOSE));
        let state = State {
            focus,
            off: c.sheet.adding.sending,
            ..at
        };
        c.kit(Place::Sheet, CARD)
            .field(s, r, Well::Set, state, false);
        let Some(draft) = c.sheet.field(LOOSE) else {
            return;
        };
        let inner = Rect::new(
            r.x + 14,
            r.y + 4,
            r.width.saturating_sub(28),
            r.height.saturating_sub(8),
        );
        let caret = draft.caret.min(draft.body.len());
        let before = mono::width(&draft.body[..caret], 14);
        let left = inner.x - before.saturating_sub(inner.width.saturating_sub(4)) as i32;
        let y = r.y + in_input(14, r.height);
        s.with_clip(inner, |s| {
            mono::draw(s, left, y, &draft.body, 14, INK);
            if focus {
                s.fill(Rect::new(left + before as i32, y - 1, 1, 20), INK);
            }
        });
    }
    fn said(&self) -> Said {
        Said {
            name: web!("settings.emojiName").into(),
            detail: web!("settings.emojiNameHelp").into(),
            ..Said::default()
        }
    }
}

#[cfg(test)]
mod tests;
