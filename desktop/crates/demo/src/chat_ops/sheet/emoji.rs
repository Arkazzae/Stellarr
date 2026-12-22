//! The server's own emoji, the web's `EmojiPane`: a grid of them, and the
//! editor of the one being added, which starts from its picture and offers
//! the file's name as its code.
use super::form::{boxed, field_face, field_height, say};
use super::frame::{Frame, Paint};
use super::panes::{Block, Tone, button};
use super::piece::{Drawn, Piece, Said};
use super::typing::words_in;
use super::*;
use crate::appearance::rows::{NOTE, Words, px, snap};
use crate::chat_ops::card::Entry;
use crate::controls::{Place, State, Well};
use std::path::Path;
use stellarr_client::images::emoji::Icon;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{FAST, Pose};
use stellarr_ui::text::{LineBox, centred_in, mono};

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
            b.push(super::rows::Words::empty(web!("srv.emoji.empty")));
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
const TILE: i32 = 108;
impl Piece for Grid {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        let across = if f.narrow() {
            2
        } else if f.full {
            3
        } else {
            ((at.width as i32 + GAP) / (112 + GAP)).max(1)
        };
        // The remainder is shared out, so the last column ends with the card.
        let left = |n: i32| px(at.x) + n * px(at.width as i32 + GAP) / across;
        let (mut n, top) = (0, px(at.y + 14) + f.rest);
        let large = f.full || f.touch;
        for emoji in self.list {
            let (row, column) = (n / across, n % across);
            let (x, end) = (left(column), left(column + 1) - px(GAP));
            let y = top + row * px(TILE + GAP);
            let corner = (snap(x), snap(y));
            let wide = (snap(end) - corner.0).max(1) as u32;
            let tile = Rect::new(corner.0, corner.1, wide, TILE as u32);
            let (side, inset) = if large { (44, 2) } else { (28, 5) };
            let bin = Rect::new(
                snap(end - px(side + inset)),
                snap(y + px(inset)),
                side as u32,
                side as u32,
            );
            let name = coded(&emoji);
            f.paint.push(Paint::Own(
                tile,
                Box::new(Tile {
                    name: name.clone(),
                    rest: (x - px(corner.0), y - px(corner.1)),
                    room: end - x - px(10 + if large { 48 } else { 28 }),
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
        (14 + rows * (TILE + GAP) - GAP) as u32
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
    /// How far its corner is from the pixel it is drawn on, and what its
    /// padding leaves of its width, in 64ths of a pixel.
    rest: (i32, i32),
    room: i32,
}
impl Tile {
    /// The top of its picture's 42 px. With 7 more and a line of 19.2 they
    /// stand in the middle of what 16 px over and 14 under leave.
    const TOP: i32 = px(16) + (px(TILE - 16 - 14 - 42 - 7) - NAME.line()) / 2;
    /// Where the picture is in the tile at `r`, and the top of the name's
    /// line in 64ths of a pixel.
    fn places(&self, r: Rect) -> (Rect, i32) {
        let x = px(r.x + 10) + self.rest.0 + (self.room - px(40)) / 2;
        let y = px(r.y) + self.rest.1 + Self::TOP;
        let picture = Rect::new(snap(x), snap(y + px(1)), 40, 40);
        (picture, y + px(42 + 7))
    }
}
/// `.emoji-name`.
const NAME: Words = Words::new(12, 400, 160, DIM);
impl Drawn for Tile {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, _: State) {
        s.rounded(r, 10, SHEET);
        let (picture, line) = self.places(r);
        if !crate::images::draw_emoji(s, &c.images.emoji, &self.name, picture) {
            icon(s, "smiley", picture.x + 8, picture.y + 8, 24, DIM);
        }
        let name = fitted(&self.name, 12, (self.room / 64).max(1) as u32);
        let over = (self.room - mono::run_advance(&name, 12) as i32) / 2;
        let x = px(r.x + 10) + self.rest.0 + over;
        let line = LineBox::below(12, 12 * 160, 0, line * 25 / 16);
        mono::draw_run(s, x.into(), line, &name, 12, DIM);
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
        let shown = self.shown || at.focus || c.sheet_points_at(self.tile);
        let (back, ink) = if at.hot && !self.off {
            (c.appearance.tones.danger_soft, RED)
        } else {
            (Color::default(), DIM)
        };
        let id = &self.name;
        let shown = s.ease("sheet.emoji.bin", id, if shown { 1f32 } else { 0. }, FAST);
        let back = s.ease("sheet.emoji.bin.back", id, back, FAST);
        let ink = s.ease("sheet.emoji.bin.ink", id, ink, FAST);
        if shown == 0. {
            return;
        }
        s.group(Pose::faded(shown), r, |s| {
            s.rounded(r, 9, back);
            let inset = (r.width as i32 - 14) / 2;
            icon(s, "trash", r.x + inset, r.y + inset, 14, ink);
        });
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
/// `.fld-lab` and `.emoji-file-name`.
const LABEL: Words = Words::new(11, 700, 160, DIM).tight(90);
const FILE: Words = Words::new(11, 400, 160, DIM);
impl Piece for Editor {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        let pad = if f.full { 16 } else { 20 };
        let right = at.x + at.width as i32;
        let from = px(at.y) + f.rest;
        let start = from + px(pad);
        let tall = field_height(f.large());
        // The caption, 9 px, the field, 6 px and the file's name.
        let beside = LABEL.line() + px(9 + 6) + tall + FILE.line();
        // The picture is beside them, or over them where there is no room.
        let (look, x, y) = if f.narrow() {
            let look = Rect::new(at.x, snap(start), at.width, 104);
            (look, at.x, start + px(104 + 16))
        } else {
            let y = snap(start + (beside - px(80)) / 2);
            (Rect::new(at.x, y, 80, 80), at.x + 96, start)
        };
        f.paint
            .push(Paint::Own(look, Box::new(Preview(self.picture))));
        let w = (right - x).max(60) as u32;
        let caption = web!("settings.emojiName").to_uppercase();
        let under = y + say(f, (x, y, w), LABEL, caption) + px(9);
        let row = boxed(x, under, w, tall);
        f.paint.push(Paint::Own(row, Box::new(Colons)));
        let field = Rect::new(row.x + 13, row.y, w.saturating_sub(26), row.height);
        f.targets.push((field, Hit::Field(LOOSE), true));
        f.paint.push(Paint::Own(field, Box::new(Code)));
        let file = crate::shell::ellipsize_face(&self.file, FILE.face(), w);
        say(f, (x, under + tall + px(6), w), FILE, file);
        let y = y + beside + px(12);
        let x = if f.full { at.x } else { x };
        let w = (right - x).max(60) as u32;
        let help = web!("settings.emojiNameHelp").to_owned();
        let y = y + say(f, (x, y, w), NOTE, help) + px(16);
        // They share the row on a narrow phone.
        let sizes = if f.narrow() {
            [(at.width.saturating_sub(8) / 2, 44); 2]
        } else {
            self.buttons.each_ref().map(|b| f.button(b))
        };
        let mut x = right - (sizes[0].0 + 8 + sizes[1].0) as i32;
        for (mut b, size) in self.buttons.into_iter().zip(sizes) {
            let r = b.at(x, y, size);
            f.targets.push((r, Hit::Act(b.act.clone()), true));
            f.paint.push(Paint::Button(r, b));
            x += size.0 as i32 + 8;
        }
        let end = y + px(sizes[0].1 as i32 + pad);
        f.ends(at.y, end)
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
        if let Some((words, entry)) = self.entry(c, r) {
            c.paint_entry(s, words, &entry, focus);
        }
    }
    fn entry(&self, c: &ChatScene, r: Rect) -> Option<(Rect, Entry<Hit>)> {
        let draft = c.sheet.field(LOOSE);
        let mut entry = Entry::new(Hit::Field(LOOSE), draft, "", field_face(c.sheet_large()));
        entry.code = true;
        Some((words_in(r, 15), entry))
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
