//! "Wygląd", after the web's `AppearancePane.tsx`, `WallpaperSection.tsx`,
//! `PaletteBoard.tsx`, `ThemeCssRow.tsx` and `ThemeFileRow.tsx`: the app in
//! miniature, then a row for each choice. A choice shows in every window the
//! moment it is made, a slider's or the colour card's while it is dragged,
//! and `saving.rs` keeps it.
use super::pane::{Decor, Item, Layout, Pane, Target};
use super::question::Asked;
use super::wallpaper::Task;
use super::*;
use crate::controls::{Anchor, Colour, Range, Tint};
use std::sync::LazyLock;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use stellarr_client::chat_ops::appearance::Imported;
mod access;
mod bring;
mod css;
mod layout;
mod paint;
mod stage;
#[cfg(test)]
mod tests;
pub(super) use access::role;
pub(super) use paint::Part;
use stage::Dress;

/// The person's own palette among the tiles.
const OWN: usize = PRESETS.len();
/// `CUSTOM_NAME_MAX`, and a colour code with its opacity.
const NAME: usize = 64;
const CODE: usize = 9;

/// A control of the pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Knob {
    /// A ready palette by its place, or [`OWN`].
    Tile(usize),
    /// Dark, light, or the system's.
    Scheme(u8),
    /// The palette's own accent first, then the curated ones.
    Accent(usize),
    /// Any other accent, from the colour card.
    Any,
    Contrast,
    Css,
    Save,
    Load,
    /// The dialog that brings a BetterDiscord theme over.
    Bring,
    /// Whether the wallpaper goes into the saved file.
    Picture,
    /// Opens the full palette, or closes it.
    Board,
    Name,
    /// The colour card of a role, and its code.
    Chip(usize),
    Code(usize),
    Discard,
    /// Brings back the account's picture where the theme hides it.
    Show,
    Choose,
    Remove,
    Shade,
    Blur,
    Size(i8),
    /// Compact, or not.
    Density(bool),
    Reset,
}
impl Knob {
    pub fn range(self) -> Option<Range> {
        let (max, step) = match self {
            Self::Shade => (100, 5),
            Self::Blur => (24, 1),
            _ => return None,
        };
        Some(Range { min: 0, max, step })
    }
    /// Something is typed in it.
    pub fn typed(self) -> bool {
        matches!(self, Self::Name | Self::Code(_))
    }
    /// One of a few choices beside each other: the arrows choose, and Tab
    /// stops at one of them.
    fn rung(self) -> bool {
        matches!(
            self,
            Self::Scheme(_) | Self::Accent(_) | Self::Size(_) | Self::Density(_)
        )
    }
    fn beside(self, other: Self) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }
}

/// What a row says instead of its sentence, and whether something failed.
pub(super) type Note = (&'static str, bool);

/// The open colour card and what it colours.
struct Picker {
    knob: Knob,
    colour: Colour,
    /// Its button as it stood when the card opened.
    field: Rect,
}

#[derive(Default)]
pub(super) struct Looks {
    /// The full palette is open under the tiles.
    open: bool,
    /// The field written in and what stands there, not taken yet.
    typed: Option<(Knob, Draft)>,
    /// The slider or the field under a pressed pointer.
    held: Option<Knob>,
    picker: Option<Picker>,
    /// The last colour picked for a ready palette while there is an own one
    /// to lose: it is asked about once the card closes.
    pick: Option<(usize, String)>,
    css: Option<css::Editor>,
    pub bring: Option<bring::Dialog>,
    /// The same once it is closed: opened again it shows what it did.
    brought: Option<bring::Dialog>,
    /// The wallpaper is to be left out of the file.
    bare: bool,
    pub file_note: Option<Note>,
    pub picture_note: Option<Note>,
    file: Option<Receiver<Result<Imported, Refusal>>>,
    pub question: Option<question::Question>,
}

impl Looks {
    /// A question, a dialog or the colour card is open over the pane.
    pub fn covered(&self) -> bool {
        self.question.is_some()
            || self.css.is_some()
            || self.bring.is_some()
            || self.picker.is_some()
    }
    /// What is open over the pane has the keyboard in a field.
    pub fn typing(&self) -> bool {
        if self.question.is_some() {
            false
        } else if let Some(editor) = &self.css {
            editor.writes()
        } else if let Some(dialog) = &self.bring {
            dialog.writes()
        } else {
            (self.picker.as_ref()).is_some_and(|picker| picker.colour.typing())
        }
    }
    /// Puts a note at the theme file's row or at the picture's, or takes it
    /// away.
    pub fn tell(&mut self, file: bool, note: Option<Note>) {
        if file {
            self.file_note = note
        } else {
            self.picture_note = note
        }
    }
    #[cfg(test)]
    pub fn open_board(&mut self) {
        self.open = true
    }
}

/// The ready palettes with all of their colours.
static READY: LazyLock<Vec<Custom>> =
    LazyLock::new(|| (0..PRESETS.len()).map(Custom::fork).collect());

/// The web's `resolvePalette`.
fn in_use(theme: &Theme) -> &Custom {
    theme.selected().unwrap_or(&READY[theme.preset])
}
/// `ACCENT_SWATCHES` without the one the palette has already, after its own.
fn accents(theme: &Theme) -> Vec<(u32, &'static str)> {
    let own = in_use(theme).accent;
    let curated = [
        (0x6f65d1, web!("theme.accent.indigo")),
        (0x9146ff, web!("theme.accent.violet")),
        (0xe93d82, web!("theme.accent.pink")),
        (0xe5484d, web!("theme.accent.red")),
        (0xf76b15, web!("theme.accent.orange")),
        (0x1db954, web!("theme.accent.green")),
        (0x12a594, web!("theme.accent.teal")),
        (0x1a9fff, web!("theme.accent.blue")),
        (0x58a6ff, web!("theme.accent.sky")),
    ];
    let others = curated.into_iter().filter(|(hex, _)| *hex != own);
    std::iter::once((own, web!("theme.themeColor")))
        .chain(others)
        .collect()
}
fn accent_of(theme: &Theme) -> u32 {
    theme.accent.unwrap_or(in_use(theme).accent)
}
/// `customThemeName`.
pub(super) fn own_name(custom: &Custom) -> &str {
    match custom.name.as_str() {
        "" => web!("theme.custom.untitled"),
        name => name,
    }
}
/// `readTypedColour`, without the `#`.
fn code(text: &str) -> Option<String> {
    let digits = text.trim();
    let digits = digits.strip_prefix('#').unwrap_or(digits);
    let whole = matches!(digits.len(), 6 | 8) && digits.bytes().all(|c| c.is_ascii_hexdigit());
    whole.then(|| digits.to_ascii_lowercase())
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
/// What an event does to the words in a field. None: it is not the field's.
/// What it gives is to be copied.
fn write(d: &mut Draft, e: &Event, takes: impl Fn(&str) -> bool) -> Option<Option<String>> {
    let put = |d: &mut Draft, text: &str| {
        let kept = d.selection();
        let whole = [&d.body[..kept.start], text, &d.body[kept.end..]].concat();
        if takes(&whole) {
            d.insert(text)
        }
    };
    match e {
        Event::Key(key @ (Key::Copy | Key::Cut)) => {
            let range = d.selection();
            let text = (!range.is_empty()).then(|| d.body[range].to_owned());
            if text.is_some() && *key == Key::Cut {
                d.insert("")
            }
            return Some(text);
        }
        Event::Key(Key::SelectAll) => {
            d.anchor = Some(0);
            d.caret = d.body.len();
        }
        Event::Key(
            key @ (Key::Left | Key::Right | Key::Home | Key::End | Key::Backspace | Key::Delete),
        ) => d.move_key(*key, false),
        Event::Extend(key @ (Key::Left | Key::Right | Key::Home | Key::End)) => {
            d.move_key(*key, true)
        }
        Event::Text(text) => put(d, text),
        _ => return None,
    }
    Some(None)
}

/// What the choices do.
impl ChatScene {
    /// Whether a control cannot be used now.
    fn look_off(&self, knob: Knob) -> bool {
        match knob {
            Knob::Save | Knob::Load | Knob::Show | Knob::Choose | Knob::Remove => {
                self.appearance.picture.is_some()
            }
            Knob::Reset => self.appearance_is_default(),
            _ => false,
        }
    }
    /// Whether a choice is the one in use, or a switch is on.
    fn look_on(&self, knob: Knob) -> bool {
        let a = &self.appearance;
        let t = &a.current;
        match knob {
            Knob::Tile(OWN) => t.own,
            Knob::Tile(i) => !t.own && t.preset == i,
            Knob::Scheme(i) => i == if t.system { 2 } else { u8::from(t.light) },
            Knob::Accent(i) => self.accent_place() == Some(i),
            Knob::Any => self.accent_place().is_none(),
            Knob::Contrast => t.high,
            Knob::Picture => !a.looks.bare,
            Knob::Size(i) => t.size == i,
            Knob::Density(compact) => t.compact == compact,
            _ => false,
        }
    }
    fn accent_place(&self) -> Option<usize> {
        let t = &self.appearance.current;
        let now = accent_of(t);
        accents(t).iter().position(|(hex, _)| *hex == now)
    }
    pub(super) fn looks_action(&mut self, knob: Knob) {
        if self.look_off(knob) {
            return;
        }
        let mut t = self.appearance.current.clone();
        let looks = &mut self.appearance.looks;
        match knob {
            Knob::Tile(i) => {
                t.own = i == OWN;
                t.preset = if t.own { 0 } else { i };
                t.accent = None;
                // Midnight is the default look, which has no picture.
                if i == 0 {
                    t.wallpaper = None
                }
            }
            Knob::Scheme(i) => {
                t.system = i == 2;
                t.light = i == 1
            }
            Knob::Accent(i) => {
                let picked = accents(&t).get(i).map(|(hex, _)| *hex);
                t.accent = picked.filter(|_| i > 0)
            }
            Knob::Contrast => t.high = !t.high,
            Knob::Size(i) => t.size = i,
            Knob::Density(compact) => t.compact = compact,
            Knob::Show => {
                t.wallpaper.get_or_insert_default();
            }
            Knob::Any | Knob::Chip(_) => return self.open_look_picker(knob),
            Knob::Css => {
                looks.css = Some(css::Editor::new(&t.css()));
                return;
            }
            Knob::Save => {
                looks.file_note = None;
                let name = t.file_name(web!("theme.custom.untitled"));
                self.action = Some(Action::ExportTheme(name));
                return;
            }
            Knob::Load => {
                looks.file_note = None;
                self.action = Some(Action::ImportTheme);
                return;
            }
            Knob::Bring => {
                let kept = looks.brought.take();
                looks.bring = Some(kept.unwrap_or_else(bring::Dialog::new));
                return;
            }
            Knob::Picture => {
                looks.bare = !looks.bare;
                return;
            }
            Knob::Board => {
                looks.open = !looks.open;
                return;
            }
            Knob::Discard => {
                let name = t.custom.as_deref().map(|c| own_name(c).to_owned());
                if name.is_some() {
                    self.ask_theme_question(Asked::Discard, name)
                }
                return;
            }
            Knob::Choose => return self.choose_wallpaper(),
            Knob::Remove => return self.ask_theme_question(Asked::RemoveWallpaper, None),
            // Everything this pane shows, reduced motion included.
            Knob::Reset => {
                self.restore_theme();
                let still = Target::Switch("reducedMotion");
                if self.switch_value(still) == Some(true) {
                    self.switch_action(still)
                }
                return;
            }
            Knob::Name | Knob::Code(_) | Knob::Shade | Knob::Blur => return,
        }
        self.choose_theme(t);
    }
    /// Another colour for a role of the palette in use. A ready one becomes
    /// the person's own first, and that asks where there is one to lose.
    fn change_role(&mut self, role: usize, code: String) {
        let mut t = self.appearance.current.clone();
        if !t.own {
            return self.ask_to_replace_theme(Asked::Fork(role, code));
        }
        if let Some(mine) = &mut t.custom
            && mine.hex(role) != code
            && Arc::make_mut(mine).set_hex(role, &code)
        {
            self.choose_theme(t)
        }
    }
    /// A copy of the ready palette in use, with one colour changed, becomes
    /// the person's own.
    pub(super) fn fork_palette(&mut self, role: usize, code: &str) {
        let mut t = self.appearance.current.clone();
        if t.own {
            return;
        }
        let mut mine = READY[t.preset].clone();
        mine.rename(&tr_fmt!("Mój {}", "My {}", "Mein {}", mine.name));
        mine.set_hex(role, code);
        t.custom = Some(mine.into());
        t.own = true;
        t.preset = 0;
        self.choose_theme(t);
    }
    /// Without their own palette a person is back on the one it was made
    /// from, or stays on the ready one in use.
    pub(super) fn discard_palette(&mut self) {
        let mut t = self.appearance.current.clone();
        let Some(mine) = t.custom.take() else { return };
        if std::mem::take(&mut t.own) {
            t.preset = mine.based_on.unwrap_or_default();
            t.accent = None;
            if t.preset == 0 {
                t.wallpaper = None
            }
        }
        self.choose_theme(t);
    }
    /// The palette of a written style sheet becomes the person's own.
    fn take_css(&mut self) {
        let mut t = self.appearance.current.clone();
        let Some(editor) = &mut self.appearance.looks.css else {
            return;
        };
        let untitled = web!("theme.custom.untitled");
        let name = t.custom.as_deref().map_or(untitled, own_name);
        match t.read_css(editor.source(), name) {
            Ok(mine) => {
                t.custom = Some(mine.into());
                t.own = true;
                t.preset = 0;
                t.accent = None;
                self.appearance.looks.css = None;
                self.choose_theme(t)
            }
            Err(problem) => editor.refuse(problem),
        }
    }
}

/// The theme as a file.
impl ChatScene {
    /// Reads the file somebody picked, away from the window's thread.
    pub fn load_theme(&mut self, path: std::path::PathBuf, wake: impl FnOnce() + Send + 'static) {
        let a = &mut self.appearance;
        if !a.open || a.looks.file.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        a.looks.file = Some(rx);
        std::thread::spawn(move || {
            if tx.send(Imported::load(&path)).is_ok() {
                wake()
            }
        });
    }
    /// Takes what was read, from a file or for the BetterDiscord dialog.
    pub fn receive_theme_file(&mut self) -> bool {
        let brought = self.receive_brought();
        self.receive_look_file() || brought
    }
    fn receive_look_file(&mut self) -> bool {
        let looks = &mut self.appearance.looks;
        let Some(rx) = &looks.file else {
            return false;
        };
        let read = match rx.try_recv() {
            Err(TryRecvError::Empty) => return false,
            // The thread is gone without an answer.
            Err(TryRecvError::Disconnected) => Err(Refusal::Unreadable),
            Ok(read) => read,
        };
        looks.file = None;
        match read {
            Ok(import) => self.ask_to_replace_theme(Asked::File(Box::new(import))),
            Err(why) => looks.file_note = Some((refused(why), true)),
        }
        true
    }
    /// A file's theme becomes the person's own palette, on the dark scheme.
    pub(super) fn take_theme(&mut self, import: Imported) {
        let a = &self.appearance;
        // A picture goes onto the account, so it is a question of its own.
        let account = a.profile.account.is_some();
        self.choose_theme(Theme {
            custom: Some(import.custom.into()),
            own: true,
            preset: 0,
            light: false,
            system: false,
            accent: None,
            ..a.current.clone()
        });
        if let Some((data, shown)) = import.wallpaper.filter(|_| account) {
            self.ask_theme_question(Asked::FileWallpaper(data, shown), None)
        }
    }
    /// Writes the theme where somebody chose, with the account's picture
    /// unless it was left out.
    pub fn save_theme(&mut self, path: std::path::PathBuf) {
        let picture = self.wallpaper_in_file();
        let a = &mut self.appearance;
        if !a.open || a.picture.is_some() {
            return;
        }
        if picture {
            a.picture = Some(Task::Export(path));
            return self.send_wallpaper();
        }
        if a.current.export(&path, None).is_err() {
            use stellarr_client::chat_ops::admin::wallpaper::NOT_WRITTEN;
            a.looks.file_note = Some((language::worker_message(NOT_WRITTEN), true))
        }
    }
    /// Whether there is a picture to put in the file, and it is wanted.
    fn wallpaper_in_file(&self) -> bool {
        let a = &self.appearance;
        a.current.wallpaper.is_some() && self.has_wallpaper() && !a.looks.bare
    }
}

/// What the keyboard, the pointer and a press do.
impl ChatScene {
    /// The pane is left or the sheet closes: what was typed counts, and
    /// nothing stays open.
    pub(super) fn leave_looks(&mut self) {
        self.take_typed();
        self.appearance.looks = Looks::default();
    }
    /// Whether Tab stops at a control: not at one that cannot be used, and
    /// of choices beside each other only at the one in use, or at the first
    /// when none is.
    pub(super) fn look_stop(&self, items: &[Item], knob: Knob) -> bool {
        if self.look_off(knob) {
            return false;
        }
        if !knob.rung() || self.look_on(knob) {
            return true;
        }
        let mut group = items.iter().filter_map(|i| match i.target {
            Target::Looks(k) if k.beside(knob) => Some(k),
            _ => None,
        });
        group.clone().next() == Some(knob) && !group.any(|k| self.look_on(k))
    }
    /// An event of the pane, before the sheet's own handling of it.
    pub(super) fn looks_event(&mut self, e: &Event) -> bool {
        if self.appearance.page != Page::Appearance {
            return false;
        }
        if self.appearance.looks.css.is_some() {
            return self.css_event(e);
        }
        if self.appearance.looks.bring.is_some() {
            return self.bring_event(e);
        }
        if let Event::Move(x, y) = e {
            self.pointer = Some((*x, *y));
        }
        if self.look_picker_event(e) {
            return true;
        }
        if matches!(e, Event::Blur) {
            self.take_typed();
        }
        self.look_dragged(e) || self.look_pressed(e) || self.look_keyed(e)
    }
    /// The keyboard went on from `before`: what was typed there is taken,
    /// and a field it comes to has its words selected.
    pub(super) fn look_moved(&mut self, before: Option<Target>) {
        let now = self.appearance.focus;
        if now == before {
            return;
        }
        self.take_typed();
        if let Some(Target::Looks(knob)) = now
            && knob.typed()
            && self.appearance.open
        {
            let mut words = Draft::kept(&self.look_kept(knob));
            words.anchor = Some(0);
            self.appearance.looks.typed = Some((knob, words));
        }
    }
    /// What stands in a field while nobody writes in it.
    fn look_kept(&self, knob: Knob) -> String {
        let t = &self.appearance.current;
        match knob {
            Knob::Name => t.selected().map_or("", |c| &c.name).to_owned(),
            Knob::Code(i) => format!("#{}", in_use(t).hex(i)),
            _ => String::new(),
        }
    }
    /// Takes what was typed, as the web does when a field is left. A code
    /// that is not a colour gives way to the one in use.
    fn take_typed(&mut self) {
        let Some((knob, words)) = self.appearance.looks.typed.take() else {
            return;
        };
        match knob {
            Knob::Name => {
                let mut t = self.appearance.current.clone();
                if !t.own {
                    return;
                }
                if let Some(mine) = &mut t.custom {
                    Arc::make_mut(mine).rename(&words.body);
                }
                if t != self.appearance.current {
                    self.choose_theme(t)
                }
            }
            Knob::Code(role) => {
                let now = in_use(&self.appearance.current).hex(role);
                let typed = code(&words.body).map(|c| match c.strip_suffix("ff") {
                    Some(opaque) if c.len() == 8 => opaque.to_owned(),
                    _ => c,
                });
                if let Some(typed) = typed.filter(|c| *c != now) {
                    self.change_role(role, typed)
                }
            }
            _ => {}
        }
    }
    fn look_item(&self, knob: Knob) -> Option<Item> {
        let items = self.settings_layout().items;
        items.into_iter().find(|i| i.target == Target::Looks(knob))
    }
    fn open_look_picker(&mut self, knob: Knob) {
        let Some(item) = self.look_item(knob) else {
            return;
        };
        let t = &self.appearance.current;
        let code = match knob {
            Knob::Chip(role) => format!("#{}", &in_use(t).hex(role)[..6]),
            _ => format!("#{:06x}", accent_of(t)),
        };
        self.appearance.looks.picker = Some(Picker {
            knob,
            colour: Colour::open(&code),
            field: item.rect,
        });
    }
    fn look_picker_event(&mut self, e: &Event) -> bool {
        let at = |field| Anchor {
            field,
            window: (self.geometry.w, self.geometry.h),
            pointer: self.pointer,
        };
        let Some(picker) = &mut self.appearance.looks.picker else {
            return false;
        };
        let field = picker.field;
        match picker.colour.event(e, &at(field)) {
            Tint::Used => {}
            Tint::Changed => self.take_look_picked(),
            Tint::Closed => self.close_look_picker(),
            Tint::Ignored => {
                // The card is over the pane, so a press beside it, a pane
                // that scrolls and another window all put it away.
                if matches!(
                    e,
                    Event::Down | Event::Blur | Event::Scroll(_) | Event::Wheel(_)
                ) {
                    self.close_look_picker();
                    // What it asks takes the place of what was pressed.
                    return self.appearance.looks.question.is_some();
                }
                return false;
            }
        }
        true
    }
    fn take_look_picked(&mut self) {
        let Some(picker) = &self.appearance.looks.picker else {
            return;
        };
        let (knob, hex) = (picker.knob, picker.colour.hex());
        let digits = hex.trim_start_matches('#').to_owned();
        let mut t = self.appearance.current.clone();
        match knob {
            Knob::Chip(role) => {
                // The card has no opacity: a colour keeps the one it had.
                let now = in_use(&t).hex(role);
                let picked = digits + now.get(6..).unwrap_or_default();
                if !t.own && t.custom.is_some() {
                    self.appearance.looks.pick = Some((role, picked));
                } else {
                    self.change_role(role, picked)
                }
            }
            _ => {
                let picked = u32::from_str_radix(&digits, 16).ok();
                t.accent = picked.filter(|hex| *hex != in_use(&t).accent);
                self.choose_theme(t)
            }
        }
    }
    fn close_look_picker(&mut self) {
        let looks = &mut self.appearance.looks;
        looks.picker = None;
        if let Some((role, code)) = looks.pick.take() {
            self.change_role(role, code)
        }
    }
    fn look_value(&self, knob: Knob) -> i32 {
        let shown = self.appearance.current.wallpaper.as_ref();
        shown.map_or(0, |shown| match knob {
            Knob::Shade => i32::from(shown.shade),
            _ => i32::from(shown.blur),
        })
    }
    fn turn_look(&mut self, knob: Knob, value: i32) {
        if self.look_value(knob) == value {
            return;
        }
        let mut t = self.appearance.current.clone();
        let Some(shown) = &mut t.wallpaper else {
            return;
        };
        match knob {
            Knob::Shade => shown.shade = value as u8,
            _ => shown.blur = value as u8,
        }
        self.choose_theme(t);
    }
    fn slide_look(&mut self, knob: Knob, x: i32) {
        if let (Some(range), Some(item)) = (knob.range(), self.look_item(knob)) {
            self.turn_look(knob, range.at(item.rect, x))
        }
    }
    /// A slider follows the pointer that pressed it, wherever it goes, and
    /// so does the end of what is selected in a field.
    fn look_dragged(&mut self, e: &Event) -> bool {
        let Some(knob) = self.appearance.looks.held else {
            return false;
        };
        match e {
            Event::Move(x, _) if knob.typed() => {
                if let Some(item) = self.look_item(knob) {
                    self.point_typed(knob, item.rect, *x, true)
                }
                true
            }
            Event::Move(x, _) => {
                self.slide_look(knob, *x);
                true
            }
            Event::Up | Event::Blur => {
                self.appearance.looks.held = None;
                matches!(e, Event::Up)
            }
            _ => false,
        }
    }
    /// A press that takes hold of a slider or puts the caret in a field.
    fn look_pressed(&mut self, e: &Event) -> bool {
        let (Event::Down, Some((x, y))) = (e, self.pointer) else {
            return false;
        };
        let l = self.settings_layout();
        let Some(item) = l.under((x, y)) else {
            return false;
        };
        let (target, rect) = (item.target, item.rect);
        let Target::Looks(knob) = target else {
            return false;
        };
        if knob.range().is_none() && !knob.typed() {
            return false;
        }
        let before = self.appearance.focus.replace(target);
        self.look_moved(before);
        self.appearance.looks.held = Some(knob);
        if knob.typed() {
            self.point_typed(knob, rect, x, false);
        } else {
            self.slide_look(knob, x);
        }
        true
    }
    fn look_keyed(&mut self, e: &Event) -> bool {
        let Some(Target::Looks(knob)) = self.appearance.focus else {
            return false;
        };
        if knob.typed() {
            return self.look_written(e, knob);
        }
        if let (Event::Key(key), Some(range)) = (e, knob.range()) {
            let value = range.key(self.look_value(knob), *key);
            if let Some(value) = value {
                self.turn_look(knob, value);
            }
            return value.is_some();
        }
        let Event::Key(key) = e else {
            return false;
        };
        if !knob.rung() {
            return false;
        }
        let items = self.settings_layout().items;
        let rungs: Vec<_> = (items.iter())
            .filter_map(|i| match i.target {
                Target::Looks(k) if k.beside(knob) => Some(k),
                _ => None,
            })
            .collect();
        let from = rungs.iter().position(|k| *k == knob);
        let Some(to) = from.and_then(|i| rove(*key, i, rungs.len())) else {
            return false;
        };
        self.appearance.focus = Some(Target::Looks(rungs[to]));
        self.looks_action(rungs[to]);
        true
    }
    fn look_written(&mut self, e: &Event, knob: Knob) -> bool {
        let written = self.look_kept(knob);
        let looks = &mut self.appearance.looks;
        let (_, words) = (looks.typed.take())
            .filter(|(k, _)| *k == knob)
            .unwrap_or_else(|| (knob, Draft::kept(&written)));
        let typed = looks.typed.insert((knob, words));
        match e {
            Event::Key(Key::Enter) => {
                self.take_typed();
                true
            }
            // Only undoes the typing; pressed again it closes the sheet.
            Event::Key(Key::Escape) if knob != Knob::Name && typed.1.body != written => {
                typed.1 = Draft::kept(&written);
                true
            }
            // A line has nothing above or below.
            Event::Key(Key::Up | Key::Down) => true,
            _ => {
                let fits = |text: &str| {
                    let most = if knob == Knob::Name { NAME } else { CODE };
                    text.chars().count() <= most && !text.chars().any(char::is_control)
                };
                let Some(copied) = write(&mut typed.1, e, fits) else {
                    return false;
                };
                if let Some(text) = copied {
                    self.action = Some(Action::Copy(text))
                }
                true
            }
        }
    }
}
