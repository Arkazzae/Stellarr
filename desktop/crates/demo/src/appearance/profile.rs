//! The web's profile pane: the card other people see, then the name, pronouns
//! and bio, which save together from a bar at the foot of the pane.
use super::pane::{Decor, Item, Layout, Pane, Target};
use super::rows::{LABEL, NOTE, Rows, SENTENCE, Seat, Words, px, snap};
use super::*;
use crate::controls::{State, Well};
use crate::editor::{Stretch, paint_grip};
use crate::images::soon::Soon;
use crate::settings_frame::{SaveBar, SavePlace, flashed};
use crate::settings_security::in_line;
use std::cell::{OnceCell, RefCell};
use std::path::PathBuf;
use stellarr_client::chat_ops::admin::{
    Account, Panel, Request,
    assets::{self, Picture},
};
use stellarr_client::chat_ops::{Op, ResultView};
use stellarr_client::images::{Scene, default_scene};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{Calm, FAST, Pose};
use stellarr_ui::text::{Face, LineBox, breaks};

/// The API's limits in UTF-16 units, the unit the web's fields count in.
const LIMITS: [usize; 3] = [64, 32, 2000];
/// `.pf-bio-tools`, with its line.
const TOOLS: i32 = 40;
/// The side of a button in it.
const TOOL: u32 = 30;
/// How high the bio's field can be dragged.
const AREA: (i32, i32) = (120, 280);
/// The emoji grid that hangs from the bio's box, and what stays free beside it.
const GRID: (u32, u32) = (392, 438);
const GRID_SIDE: u32 = 12;
/// `.pf-face-txt` and the word on a picture that cannot be the avatar.
const NAME: Words = Words::new(18, 650, 120, INK);
const HANDLE: Words = Words::new(13, 400, 160, DIM);
const REFUSED: Words = Words::new(13, 400, 160, RED);
/// `.pf-preview-bio` on the card, and `.pf-bio-preview-text` in the form.
const CARD_BIO: Words = Words::new(14, 400, 150, BODY);
const BIO_ROW: Words = Words::new(14, 400, 155, BODY);
/// `.pf-bio-meta`.
const META: Words = Words::new(11, 400, 160, DIM);

#[derive(Default)]
pub(super) struct Profile {
    pub account: Option<Account>,
    /// Display name, pronouns and bio as typed.
    pub fields: [Draft; 3],
    /// The room a sheet request went out for. One runs at a time, and its
    /// answer is taken even after the sheet closed, so it never lands in a
    /// dialog opened since.
    pub waiting: Option<usize>,
    pub saving: bool,
    /// The save goes out once the sheet's other request is answered.
    pub queued: bool,
    pub saved: bool,
    saved_until: Option<u64>,
    /// A try to leave met unsaved changes.
    pub blocked: bool,
    /// How many did, to shake the save bar at each.
    pub nudges: u32,
    pub error: Option<&'static str>,
    /// Why the file chosen for the avatar is none.
    pub refused: Option<&'static str>,
    /// The backgrounds on their way, each by the number of its request, and
    /// what to say when it fails; nothing once the sheet closed over it.
    sent: Vec<(u64, Option<&'static str>)>,
    /// The picture the file dialog was opened for.
    pub browsing: Option<Picture>,
    /// The bio shows as the card will, instead of its editor.
    pub preview: bool,
    /// The emoji grid is open for the bio.
    pub emoji: bool,
    /// How high the bio's field was dragged.
    stretch: Stretch,
    /// What the banner shows without a background of the account's own, and
    /// what lies under one and under the scene until that is there.
    scene: OnceCell<Soon<Scenery>>,
    hue: RefCell<Option<Pixels>>,
}
/// RGBA pixels and their size.
type Pixels = ((u32, u32), Vec<u8>);
/// The account's default scene, and its pixels at the size last shown.
struct Scenery(Scene, Pixels);
impl Scenery {
    fn new(id: &str, size: (u32, u32)) -> Option<Self> {
        let scene = default_scene(id)?;
        let pixels = scene.fill(size.0, size.1)?;
        Some(Self(scene, (size, pixels)))
    }
    /// Cropped again only when the card changes size, so the banner is never
    /// stretched from a small copy.
    fn at(&mut self, size: (u32, u32)) -> Option<&[u8]> {
        if self.1.0 != size {
            self.1 = (size, self.0.fill(size.0, size.1)?);
        }
        Some(&self.1.1)
    }
}
fn units(s: &str) -> usize {
    s.encode_utf16().count()
}
fn saved_values(a: &Account) -> [&str; 3] {
    [&a.display_name, &a.pronouns, &a.bio]
}
impl Profile {
    /// Compared trimmed, like the web, because the server stores it trimmed.
    pub fn dirty(&self) -> bool {
        self.account.as_ref().is_some_and(|a| {
            saved_values(a)
                .iter()
                .zip(&self.fields)
                .any(|(saved, d)| saved.trim() != d.body.trim())
        })
    }
    fn reset(&mut self) {
        let Some(a) = &self.account else { return };
        for (d, value) in self.fields.iter_mut().zip(saved_values(a)) {
            *d = Draft::default();
            d.insert(value);
        }
        self.blocked = false;
        self.nudges = 0;
        self.error = None;
    }
    /// Starts the clean slate a newly opened sheet shows.
    pub fn open(&mut self) {
        self.reset();
        self.saved = false;
        self.saved_until = None;
        self.browsing = None;
        self.preview = false;
        self.emoji = false;
        self.refused = None;
        self.sent.iter_mut().for_each(|s| s.1 = None);
        self.stretch = Stretch::default();
    }
    pub fn close(&mut self) {
        self.blocked = false;
        self.saved = false;
        self.browsing = None;
    }
    /// Field `i`, whose changes can be taken back.
    fn field(&mut self, i: usize) -> &mut Draft {
        let d = &mut self.fields[i];
        d.remember();
        d
    }
    /// Whether field `i` can be typed in: the bio cannot while it shows as the
    /// card will.
    pub fn takes(&self, i: u8) -> bool {
        self.account.is_some() && (i != 2 || !self.preview)
    }
    fn edited(&mut self) {
        self.saved = false;
        self.saved_until = None;
        self.error = None;
    }
}
impl ChatScene {
    /// The address on the account, once the account is known.
    pub(crate) fn known_email(&self) -> Option<&str> {
        self.appearance.profile.account.as_ref()?.email.as_deref()
    }
}
/// Replaces the selection with as much of `text` as the limit leaves room
/// for, as a web field with `maxLength` does with a paste.
fn fit(d: &mut Draft, text: &str, limit: usize) {
    let sel = d.selection();
    let room = limit.saturating_sub(units(&d.body) - units(&d.body[sel.clone()]));
    let mut used = 0;
    let end = text
        .char_indices()
        .find(|(_, c)| {
            used += c.len_utf16();
            used > room
        })
        .map_or(text.len(), |(i, _)| i);
    if end > 0 || !sel.is_empty() {
        d.insert(&text[..end])
    }
}
/// Where a field's text sits inside its box: 12 px in from the bio's, and
/// 14 from the line of the others.
pub(super) fn text_rect(hand: Hand, r: Rect) -> Rect {
    if !hand.one {
        Rect::new(
            r.x + 12,
            r.y + 12,
            r.width.saturating_sub(24),
            r.height.saturating_sub(24),
        )
    } else {
        let tall = hand.tall(1);
        Rect::new(
            // Its line begins under the field's edge and 11 px of padding,
            // however the field's own fraction of a pixel is rounded.
            r.x + 15,
            r.y + 12,
            r.width.saturating_sub(30),
            tall,
        )
    }
}
/// A box from `y` down, both in 64ths, on whole pixels.
fn placed(x: i32, w: u32, y: i32, tall: i32) -> Rect {
    Rect::new(x, snap(y), w, (snap(y + tall) - snap(y)) as u32)
}
/// `@ada · ona/jej` in lines `room` wide, each piece with its line and how
/// far in it stands. The pronouns are a part of their own, 8 px from the dot
/// before them, which is 8 from the handle.
fn handle(name: &str, pronouns: &str, room: u32) -> Vec<(usize, i32, String)> {
    let face = HANDLE.face();
    let name = format!("@{name}");
    if pronouns.is_empty() {
        return vec![(0, 0, name)];
    }
    let dot = face.width(&name) + 8;
    let from = dot + face.width("·") + 8;
    // As many words as fit after the dot; the first one never leaves it.
    let mut cut = pronouns.len();
    while from + face.width(pronouns[..cut].trim_end()) > room
        && let Some(i) = breaks(&pronouns[..cut]).last()
    {
        cut = i;
    }
    let mut lines = vec![
        (0, 0, name),
        (0, dot as i32, "·".to_owned()),
        (0, from as i32, pronouns[..cut].trim_end().to_owned()),
    ];
    let rest = pronouns[cut..].trim_start();
    if !rest.is_empty() {
        let rest = face.wrap_words(rest, room).enumerate();
        lines.extend(rest.map(|(i, line)| (i + 1, 0, line.to_owned())));
    }
    lines
}
impl ChatScene {
    pub(super) fn load_profile(&mut self) {
        let p = &mut self.appearance.profile;
        if self.live.is_none() || p.waiting.is_some() {
            return;
        }
        p.error = None;
        p.waiting = Some(self.active);
        self.action = Some(Action::Chat(self.active, Op::Admin(Request::Account)));
    }
    /// The account as read at connect, so that the panes open with what they
    /// show. A request already out brings a newer one.
    pub fn know_account(&mut self, a: Account) {
        if self.appearance.profile.waiting.is_none() {
            self.take_account(a)
        }
    }
    /// A scene made for another server starts from the same account.
    pub(crate) fn adopt_account(&mut self, old: &mut ChatScene) {
        if let Some(a) = old.appearance.profile.account.take() {
            self.know_account(a)
        }
    }
    pub(crate) fn take_account(&mut self, a: Account) {
        let p = &mut self.appearance.profile;
        // A change saved elsewhere, or this save coming back, resets the
        // fields; a picture or a preference does not touch what is typed.
        let changed = p
            .account
            .as_ref()
            .is_none_or(|old| saved_values(old) != saved_values(&a));
        p.account = Some(a);
        if changed {
            p.reset()
        }
    }
    /// Takes the answers meant for the sheet; everything else goes on to
    /// the dialogs.
    pub(crate) fn settings_result(&mut self, i: usize, result: ResultView) -> Option<ResultView> {
        let rest = self.sheet_answer(i, result);
        // What was saved, turned or chosen meanwhile waited for the sheet's
        // one request.
        self.ask_next();
        self.send_wallpaper();
        rest
    }
    fn sheet_answer(&mut self, i: usize, result: ResultView) -> Option<ResultView> {
        let result = self.security_result(i, result)?;
        let p = &mut self.appearance.profile;
        let asked = self.appearance.switches.asked;
        if p.waiting == Some(i) && super::switches::sheet_answer(&result, asked) {
            p.waiting = None;
            if self.wallpaper_answers() {
                self.wallpaper_answer(result);
                return None;
            }
            if let Some(ask) = self.appearance.switches.asked.take() {
                self.switch_answer(ask, result);
                return None;
            }
            let p = &mut self.appearance.profile;
            // A save that still waits for its turn is not what was answered.
            let saving = !p.queued && std::mem::take(&mut p.saving);
            match result {
                ResultView::Admin(Panel::UpdatedProfile(a)) => {
                    if let Some(l) = &mut self.live {
                        l.me = a.display_name.clone();
                    }
                    self.take_account(a);
                    let p = &mut self.appearance.profile;
                    p.reset();
                    p.saved = self.appearance.open;
                }
                ResultView::Admin(Panel::Account(a)) => self.take_account(a),
                ResultView::Error(_) if saving => p.error = Some(web!("account.profileSaveFailed")),
                // The account known so far still stands in the pane.
                ResultView::Error(e) if p.account.is_none() => {
                    p.error = Some(language::worker_message(e))
                }
                ResultView::Error(_) => {}
                _ => unreachable!(),
            }
            return None;
        }
        if self.active == i
            && self.tools.is_open()
            && self.appearance.profile.account.is_some()
            && let ResultView::Admin(Panel::Account(a) | Panel::UpdatedProfile(a)) = &result
        {
            self.take_account(a.clone());
        }
        Some(result)
    }
    /// What a file was chosen for in the sheet.
    pub(crate) fn settings_picture(&mut self) -> Option<Picture> {
        if !self.appearance.open || self.tools.is_open() {
            return None;
        }
        self.appearance.profile.browsing.take()
    }
    /// Opens the crop card for a new avatar, or says why the file is none.
    pub(crate) fn frame_avatar(&mut self, path: PathBuf, wake: impl FnOnce() + Send + 'static) {
        let refused = self.crop_picture(assets::Place::Avatar, path, wake).err();
        self.appearance.profile.refused = refused;
    }
    /// Sends a new background for the profile at once, or takes the one
    /// there away. The answer comes under a number of its own, past the
    /// sheet's other requests.
    pub(crate) fn send_banner(&mut self, path: Option<PathBuf>) {
        let failed = if path.is_some() {
            web!("account.imageUploadFailed")
        } else {
            web!("account.imageRemoveFailed")
        };
        let tag = self.next_tag();
        let p = &mut self.appearance.profile;
        p.error = None;
        p.sent.push((tag, Some(failed)));
        let send = Box::new(Op::Admin(Request::Banner(path)));
        self.action = Some(Action::Chat(self.active, Op::Tagged(tag, send)));
    }
    /// The answer to a background; anything else is handed back.
    pub(crate) fn banner_answer(&mut self, tag: u64, view: ResultView) -> Option<ResultView> {
        let sent = &mut self.appearance.profile.sent;
        let Some(i) = sent.iter().position(|s| s.0 == tag) else {
            return Some(view);
        };
        let (_, failed) = sent.remove(i);
        if let ResultView::Admin(Panel::Account(a)) = view {
            self.take_account(a)
        } else if failed.is_some() {
            self.appearance.profile.error = failed
        }
        None
    }
    pub(crate) fn settings_tick(&mut self, now: u64) -> bool {
        let p = &mut self.appearance.profile;
        flashed(&mut p.saved, &mut p.saved_until, now) | self.sheet.saved_tick(now)
    }
    pub(crate) fn settings_deadline(&self) -> Option<u64> {
        let p = &self.appearance.profile;
        let own = p.saved.then(|| p.saved_until.unwrap_or(0));
        own.into_iter().chain(self.sheet.saved_deadline()).min()
    }
    pub(super) fn profile_action(&mut self, target: Target) {
        let p = &mut self.appearance.profile;
        match target {
            Target::Reload => self.load_profile(),
            Target::Revert if !p.saving => p.reset(),
            Target::Commit => self.save_profile(),
            Target::Format(kind) => self.format_bio(kind),
            Target::Picture(kind) if p.account.is_some() => {
                p.browsing = Some(kind);
                self.action = Some(Action::BrowseImage);
            }
            Target::Unpicture(Picture::Banner) => self.send_banner(None),
            _ => {}
        }
    }
    fn save_profile(&mut self) {
        let p = &mut self.appearance.profile;
        if p.saving || !p.dirty() {
            return;
        }
        p.error = None;
        p.blocked = false;
        p.saving = true;
        p.queued = true;
        self.ask_next();
    }
    /// Sends the fields once nothing else of the sheet's is out. An empty
    /// name goes as well: the server says that it cannot be.
    pub(super) fn send_profile(&mut self) {
        let p = &mut self.appearance.profile;
        if !std::mem::take(&mut p.queued) {
            return;
        }
        // A newer account may have taken the place of what was typed.
        p.saving = p.dirty();
        if !p.saving {
            return;
        }
        let [display_name, pronouns, bio] = p.fields.each_ref().map(|d| d.body.trim().to_owned());
        p.waiting = Some(self.active);
        self.action = Some(Action::Chat(
            self.active,
            Op::Admin(Request::Profile {
                display_name,
                status: None,
                bio,
                pronouns,
            }),
        ));
    }
    /// Bold, italic and link wrap the selection, or a placeholder that
    /// stays selected for typing over, as the web's toolbar does. The last
    /// two open the emoji grid and switch the preview.
    fn format_bio(&mut self, kind: u8) {
        match kind {
            3 => return self.open_bio_emoji(),
            4 => return self.switch_bio_preview(),
            _ => {}
        }
        let p = &mut self.appearance.profile;
        if p.account.is_none() || p.preview {
            return;
        }
        let d = p.field(2);
        let sel = d.selection();
        let selected = d.body[sel.clone()].to_owned();
        let (text, mark) = if kind < 2 {
            let m = if kind == 0 { "**" } else { "*" };
            let content = if selected.is_empty() {
                if kind == 0 {
                    web!("account.bold")
                } else {
                    web!("account.italic")
                }
                .to_owned()
            } else {
                selected
            };
            let mark = m.len()..m.len() + content.len();
            (format!("{m}{content}{m}"), mark)
        } else {
            let lower = selected.to_ascii_lowercase();
            let url = ["http://", "https://"]
                .iter()
                .any(|s| lower.starts_with(s) && lower.len() > s.len())
                && !selected.chars().any(char::is_whitespace);
            let label = if url {
                "link".to_owned()
            } else if selected.is_empty() {
                web!("account.linkDescription").to_owned()
            } else {
                selected.clone()
            };
            let href = if url { selected } else { "https://".to_owned() };
            let start = label.len() + 3;
            (format!("[{label}]({href})"), start..start + href.len())
        };
        if units(&d.body) - units(&d.body[sel.clone()]) + units(&text) > LIMITS[2] {
            return;
        }
        d.insert(&text);
        d.leave(sel.start + mark.start..sel.start + mark.end);
        p.edited();
        self.appearance.focus = Some(Target::Field(2));
    }
    /// The searchable grid the composers use, opened under the bio toolbar.
    fn open_bio_emoji(&mut self) {
        let p = &mut self.appearance.profile;
        if p.account.is_none() || p.preview {
            return;
        }
        self.emoji.open();
        p.emoji = true;
        self.appearance.focus = Some(Target::Format(3));
        // The pane makes room for the grid; all of it comes into view.
        if let Some(mut grid) = self.bio_grid() {
            grid.height += GRID_SIDE;
            self.appearance.scroll = self.settings_layout().bring(grid);
        }
    }
    fn switch_bio_preview(&mut self) {
        let p = &mut self.appearance.profile;
        if p.account.is_none() {
            return;
        }
        p.preview = !p.preview;
        // The field comes back at its own height.
        p.stretch = Stretch::default();
        if p.emoji {
            p.emoji = false;
            self.emoji.close();
        }
        self.appearance.focus = Some(Target::Format(4));
    }
    /// Closes the bio's emoji grid, as leaving the pane or the sheet does.
    pub(super) fn close_bio_emoji(&mut self) {
        if std::mem::take(&mut self.appearance.profile.emoji) {
            self.emoji.close()
        }
    }
    /// Where the grid hangs, `.pf-emoji-pop`: 44 px under the top of the
    /// bio's box and 4 px in from its right end. None on a phone.
    fn bio_grid(&self) -> Option<Rect> {
        let l = self.settings_layout();
        let eye = l.items.iter().find(|i| i.target == Target::Format(4))?;
        if l.dialog.width < GRID.0 + 2 * GRID_SIDE {
            return None;
        }
        // The eye stands 5 px in from the box's line.
        let x = eye.rect.x + (eye.rect.width + 6 - 4) as i32 - GRID.0 as i32;
        let top = eye.rect.y - tool_top(eye.rect.height) / px(1);
        let h = GRID.1.min(l.body.height.saturating_sub(2 * GRID_SIDE));
        Some(Rect::new(x, top + 44, GRID.0, h))
    }
    /// The grid on screen. A phone's stands at the foot of the sheet, and no
    /// other leaves the sheet, however far its toolbar is scrolled.
    pub(super) fn bio_picker_area(&self) -> Option<Rect> {
        let d = self.settings_layout().dialog;
        let Some(g) = self.bio_grid() else {
            return Some(social::foot_of(d));
        };
        let side = GRID_SIDE as i32;
        let lowest = d.y + d.height as i32 - side - g.height as i32;
        let y = g.y.min(lowest).max(d.y + side);
        Some(Rect::new(g.x, y, g.width, g.height))
    }
    /// Where an input method puts its window in the search of the bio's grid.
    pub(super) fn bio_emoji_ime(&self) -> Option<(i32, i32)> {
        let area = self.bio_picker_area().filter(|_| self.emoji.searching())?;
        Some(self.emoji.caret(self.emoji_place(area, false)))
    }
    /// While the bio's grid is open it takes every event: Escape or a press
    /// outside closes only the grid, and a pick goes into the bio.
    pub(super) fn bio_emoji_event(&mut self, e: &Event) -> bool {
        if !self.appearance.profile.emoji {
            return false;
        }
        let Some(area) = self.bio_picker_area().filter(|_| self.emoji.is_open()) else {
            self.close_bio_emoji();
            return false;
        };
        let place = self.emoji_place(area, false);
        if let Some(value) = self.emoji.input(e, place, &mut self.clicks) {
            self.remember_emoji(&value);
            self.insert_bio(&value)
        }
        if let Some(source) = self.emoji.take_preview() {
            self.emoji_gallery(source)
        }
        if !self.emoji.is_open() {
            self.appearance.profile.emoji = false;
        }
        true
    }
    /// Puts an emoji at the bio's caret, whole or not at all: half a
    /// sequence would be another emoji.
    fn insert_bio(&mut self, value: &str) {
        let p = &mut self.appearance.profile;
        let d = p.field(2);
        let sel = d.selection();
        if units(&d.body) - units(&d.body[sel]) + units(value) > LIMITS[2] {
            return;
        }
        d.insert(value);
        p.edited();
        self.appearance.focus = Some(Target::Field(2));
    }
    pub(super) fn draw_bio_emoji(&self, s: &mut Surface) {
        if self.appearance.profile.emoji
            && let Some(area) = self.bio_picker_area()
        {
            let place = self.emoji_place(area, false);
            let ink = self.emoji_ink(s);
            self.emoji.draw(s, place, &ink, &self.images.emoji)
        }
    }
    /// The bio being written, laid out as profile cards lay it out. Both
    /// places it stands in have their own space over it.
    fn typed_bio(&self, width: u32, how: Words) -> inline::profile::Profile {
        let bio = self.appearance.profile.fields[2].body.trim();
        inline::profile::Profile::new(width, &self.images.emoji, None, Some(bio)).boxed(how)
    }
    pub(super) fn paint_card_bio(&self, s: &mut Surface, r: Rect) {
        self.typed_bio(r.width, CARD_BIO).paint(s, r.x, r.y);
    }
    /// `.pf-bio-editor`: the box of the tools, the field and the hint. The
    /// keyboard anywhere in it lights its line.
    pub(super) fn paint_bio_box(&self, s: &mut Surface, r: Rect) {
        let a = &self.appearance;
        let within = matches!(a.focus, Some(Target::Field(2) | Target::Format(_)));
        let within = within && !a.profile.emoji;
        let line = if within { a.tones.line_strong } else { LINE };
        let line = s.ease("bio line", 0, line, FAST);
        s.rounded(r, 10, FIELD);
        s.border(r, 10, 1, line);
        if within {
            self.kit(Place::Sheet, ROOM).ring(s, r, 10);
        }
    }
    /// The bio as the card will show it, in place of its field.
    pub(super) fn paint_bio_preview(&self, s: &mut Surface, r: Rect) {
        let bio = self.appearance.profile.fields[2].body.trim();
        if bio.is_empty() {
            let y = BIO_ROW.at(px(r.y));
            let none = web!("account.emptyBio");
            BIO_ROW.face().draw(s, r.x, y, none, DIM);
        } else {
            self.typed_bio(r.width, BIO_ROW).paint(s, r.x, r.y);
        }
    }
    /// Drags the corner of the bio's field, which sets how high it is.
    pub(super) fn bio_corner(&mut self, e: &Event, l: &Layout) -> bool {
        let field = self.over_corner(l);
        let stretch = &mut self.appearance.profile.stretch;
        let heard = stretch.hear(e, self.pointer, field, AREA);
        if heard && let Event::Move(x, y) = *e {
            self.pointer = Some((x, y));
        }
        heard
    }
    /// The bio's field, while the pointer is on the corner that sizes it.
    fn over_corner(&self, l: &Layout) -> Option<Rect> {
        let at = self.pointer?;
        let field = l.under(at).filter(|i| i.target == Target::Field(2))?.rect;
        Stretch::corner(field, at).then_some(field)
    }
    /// The pointer over the profile pane's sheet.
    pub(crate) fn profile_cursor(&self) -> Option<Cursor> {
        let a = &self.appearance;
        if a.page != Page::Account || a.profile.emoji {
            return None;
        }
        if a.profile.stretch.held() {
            return Some(Cursor::ResizeHeight);
        }
        let l = self.settings_layout();
        if self.over_corner(&l).is_some() {
            return Some(Cursor::ResizeHeight);
        }
        let on = self.pointer.and_then(|at| l.under(at)).map(|i| i.target);
        Some(match on {
            None => Cursor::Default,
            Some(Target::Field(_)) => Cursor::Text,
            Some(Target::Format(k)) if k < 4 && a.profile.preview => Cursor::Default,
            Some(_) => Cursor::Pointer,
        })
    }
    /// How field `i` is written in.
    pub(super) fn profile_hand(&self, i: u8) -> Hand {
        let large = self.screen().large();
        if i == 2 {
            Hand::bio(large)
        } else {
            Hand::setting(large)
        }
    }
    /// Typing in a field. Handled before focus moves, so arrows move the caret.
    pub(super) fn profile_key(&mut self, e: &Event) -> bool {
        let Some(Target::Field(i)) = self.appearance.focus else {
            return false;
        };
        if !self.appearance.profile.takes(i) {
            return false;
        }
        let i = i as usize;
        let bio = i == 2;
        match e {
            Event::Key(Key::Submit) => {
                self.save_profile();
                return true;
            }
            Event::Key(Key::Bold | Key::Italic) if bio => {
                self.format_bio(u8::from(matches!(e, Event::Key(Key::Italic))));
                return true;
            }
            _ => {}
        }
        let target = Target::Field(i as u8);
        let l = self.settings_layout();
        let item = l.items.iter().find(|it| it.target == target);
        let hand = self.profile_hand(i as u8);
        let r = item.map_or(Rect::default(), |it| text_rect(hand, it.rect));
        let p = &mut self.appearance.profile;
        let d = p.field(i);
        let before = d.body.clone();
        match e {
            Event::Text(text) => {
                let mut text = text
                    .replace("\r\n", "\n")
                    .replace('\r', "\n")
                    .replace('\t', " ");
                if !bio {
                    text = text.replace('\n', " ");
                }
                text.retain(|c| !c.is_control() || c == '\n');
                fit(d, &text, LIMITS[i]);
            }
            Event::Key(Key::Enter) if bio => fit(d, "\n", LIMITS[i]),
            Event::Key(Key::Enter) => {}
            Event::Key(
                k @ (Key::Copy
                | Key::Cut
                | Key::SelectAll
                | Key::Undo
                | Key::Redo
                | Key::Delete
                | Key::Backspace
                | Key::Home
                | Key::End
                | Key::Left
                | Key::Right
                | Key::Up
                | Key::Down
                | Key::Far(_)),
            )
            | Event::Extend(k) => {
                let k = if bio { *k } else { in_line(*k) };
                let extend = matches!(e, Event::Extend(_));
                if let Some(copied) = d.key_at(r, hand, k, extend) {
                    self.action = Some(Action::Copy(copied))
                }
            }
            _ => return false,
        }
        if d.body != before {
            p.edited();
        }
        // The bar can appear under the field; keep the caret's field in view.
        let l = self.settings_layout();
        if let Some(item) = l.items.iter().find(|it| it.target == target) {
            self.appearance.scroll = l.bring(item.rect);
        }
        true
    }
    /// Puts the caret of a field under the pointer, or selects as far.
    pub(super) fn point_field(&mut self, item: &Item, at: (i32, i32), extend: bool) {
        let Target::Field(i) = item.target else {
            return;
        };
        let hand = self.profile_hand(i);
        let r = text_rect(hand, item.rect);
        let words = &mut self.appearance.profile.fields[i as usize];
        let under = words.under(r, hand, at);
        let to = self.clicks.point(&under, extend);
        words.pick(to)
    }
    /// What the save bar says, while there is one.
    fn unsaved(&self) -> Option<SaveBar> {
        let p = &self.appearance.profile;
        let shown = self.appearance.page == Page::Account && (p.saved || p.dirty());
        shown.then_some(SaveBar {
            saved: p.saved,
            blocked: p.blocked,
            saving: p.saving,
            unready: false,
        })
    }
    pub(super) fn save_place(&self, shell: &SettingsShell) -> Option<SavePlace> {
        self.unsaved().map(|bar| shell.save_bar(bar))
    }
    pub(super) fn bar_items(&self, at: &SavePlace) -> Vec<Item> {
        let named = [
            (Target::Revert, web!("common.reset")),
            (Target::Commit, web!("common.saveChanges")),
        ];
        at.buttons
            .into_iter()
            .flatten()
            .zip(named)
            .map(|(rect, (target, label))| Item {
                rect,
                rest: 0,
                target,
                scrolling: false,
                label,
                icon: "",
            })
            .collect()
    }
    /// The loading or failed state of a pane drawn from the account. False
    /// once the account is here.
    pub(super) fn account_missing(&self, p: &mut Pane) -> bool {
        let pr = &self.appearance.profile;
        if pr.account.is_none() {
            let failed = pr.waiting.is_none();
            p.open();
            let text = match pr.error {
                Some(e) if failed => e,
                _ if failed => tr!(
                    "Nie wczytano profilu.",
                    "Profile not loaded.",
                    "Profil nicht geladen."
                ),
                _ => tr!(
                    "Wczytywanie profilu…",
                    "Loading profile…",
                    "Profil wird geladen…"
                ),
            };
            let end = p.end() - 20;
            p.decor.push(Decor::Text(
                p.x + 20,
                LineBox::centred(14, p.y, 60),
                end,
                text.into(),
                Face::regular(14),
                if failed { RED } else { DIM },
            ));
            p.y += 60;
            if failed {
                let label = tr!("Spróbuj ponownie", "Try again", "Erneut versuchen");
                let high = p.tall(32);
                let r = Rect::new(p.x + 20, p.y, sheet_button(label), high);
                p.item(r, Target::Reload, label);
                p.y += high as i32 + 20;
            }
            p.close();
        }
        pr.account.is_none()
    }
    pub(super) fn profile_pane(&self, p: &mut Pane) {
        if self.account_missing(p) {
            return;
        }
        let pr = &self.appearance.profile;
        let Some(a) = &pr.account else { return };
        let mut rows = Rows::new(p, self.geometry.w);
        rows.boxed(|r| self.profile_card(r, a));
        rows.near(10);
        if Picture::Banner.url(a).is_some() {
            // Rarer than changing it: a quiet button under the card's end.
            let label = web!("account.removeBackground");
            let w = Place::Sheet.width(&Button::new(Look::Plain, label).small());
            let (x, room) = rows.inside();
            let x = x + 1 + room as i32 - w as i32;
            let high = rows.tall(32);
            let r = Seat::new(x, rows.fine(), (w, high));
            rows.control(r, Target::Unpicture(Picture::Banner), label);
            rows.skip(high as i32 + 14);
        }
        let mut bio = 0;
        rows.boxed(|r| bio = self.profile_form(r));
        rows.near(0);
        if let Some(error) = pr.error {
            // `.acc-answer.bad`.
            rows.skip(8);
            rows.loose(error, NOTE.tint(RED));
        }
        if pr.emoji {
            // What hangs from the bio makes the pane longer, as on the web.
            let grid = 44 + (GRID.1 + GRID_SIDE) as i32;
            rows.resume(rows.fine().max(bio + px(grid - 24)));
        }
        rows.done();
    }
    /// `.pf-preview`: the card other people see. Its two pictures are the
    /// buttons that change them.
    fn profile_card(&self, r: &mut Rows, a: &Account) {
        const FACE: i32 = 64;
        const GAP: i32 = 14;
        const BANNER: i32 = 120;
        /// How far under the face's foot the words end, so that they do not
        /// begin right at the banner's edge.
        const DROP: i32 = 6;
        let pr = &self.appearance.profile;
        let label = |kind: Picture, change, add| match kind.url(a) {
            Some(_) => change,
            None => add,
        };
        let (x, w) = r.inside();
        let top = r.fine();
        r.control(
            Rect::new(x, r.y(), w, BANNER as u32),
            Target::Picture(Picture::Banner),
            label(
                Picture::Banner,
                web!("account.changeBackground"),
                web!("account.addBackground"),
            ),
        );
        // `.pf-face`: the face, what is wrong with a picture chosen for it,
        // and the name. The words stand on one foot, a little under the face's.
        let pronouns = pr.fields[1].body.trim();
        let from = x + 16 + FACE + GAP;
        let free = (x + w as i32 - 16 - from).max(0) as u32;
        let (mut left, mut room, mut said) = (from, free, 0);
        if let Some(text) = pr.refused {
            let face = REFUSED.face();
            let few = (face.run_advance("0") * 25 / 64) as u32;
            let wide = face.width(text).min(few) + 1;
            let lines = handle(&a.username, pronouns, u32::MAX);
            let end = |(_, x, text): &(usize, i32, String)| *x as u32 + face.width(text);
            let name = lines.iter().map(end).max().unwrap_or(0);
            let name = name.max(NAME.face().width(&a.display_name)) + 1;
            // Both give way when there is too little room, by what each has,
            // and the sentence no further than its longest word.
            let both = wide + name;
            let over = (both + GAP as u32).saturating_sub(free);
            let word = crate::lines::words(text);
            let word = word.map(|w| REFUSED.fit(w.trim_end())).max();
            let wide = wide.saturating_sub(over * wide / both);
            let wide = wide.max(word.unwrap_or(0));
            said = REFUSED.tall(text, wide);
            left += wide as i32 + GAP;
            room = free.saturating_sub(wide + GAP as u32);
        }
        let lines = handle(&a.username, pronouns, room);
        let rows = lines.last().map_or(1, |l| l.0 as i32 + 1);
        let name = NAME.tall(&a.display_name, room);
        let copy = name + px(2) + rows * HANDLE.line() + px(2);
        // The face hangs 32 px over the banner.
        let foot = top + px(BANNER) + copy.max(said).max(px(32));
        r.control(
            Rect::new(x + 16, snap(foot - px(FACE)), FACE as u32, FACE as u32),
            Target::Picture(Picture::Avatar),
            label(
                Picture::Avatar,
                web!("account.changeAvatar"),
                web!("account.addAvatar"),
            ),
        );
        let under = foot + px(DROP);
        if let Some(text) = pr.refused {
            let wide = (left - GAP - from) as u32;
            r.set(from, under - said, wide, text, REFUSED);
        }
        let y = r.set(left, under - copy, room, &a.display_name, NAME) + px(2);
        for (row, dx, text) in lines {
            r.decor(Decor::Text(
                left + dx,
                HANDLE.at(y + row as i32 * HANDLE.line()),
                x + w as i32,
                text.into(),
                HANDLE.face(),
                DIM,
            ));
        }
        r.resume(foot);
        if !pr.fields[2].body.trim().is_empty() {
            // `.pf-preview-bio`: bold, italic, links and emoji.
            r.skip(DROP + 10);
            let wide = w.saturating_sub(32);
            let tall = self.typed_bio(wide, CARD_BIO).height();
            r.decor(Decor::Card(Rect::new(x + 16, r.y(), wide, tall)));
            r.skip(tall as i32);
        }
        r.skip(16);
    }
    /// The name, the pronouns and the bio, each a row of the form. Gives the
    /// top of the bio's box, in 64ths.
    fn profile_form(&self, r: &mut Rows) -> i32 {
        // `.set-input` is a line at 1.6 with 11 px and a border on each side.
        let size = if r.large() { 16 } else { 14 };
        let input = Words::new(size, 400, 160, INK).line() + px(22) + 2 * r.hair();
        let rows = [
            (
                web!("account.displayName"),
                web!("account.displayNameDetail"),
            ),
            (web!("account.pronouns"), web!("account.pronounsDetail")),
        ];
        let (x, w) = r.aside();
        for (i, (title, detail)) in rows.into_iter().enumerate() {
            let y = r.beside(&[(title, LABEL), (detail, SENTENCE)], input);
            r.control(placed(x, w, y, input), Target::Field(i as u8), "");
            r.rule();
        }
        self.bio_row(r)
    }
    fn bio_row(&self, r: &mut Rows) -> i32 {
        let pr = &self.appearance.profile;
        let (x, w) = r.aside();
        let (inner, wide) = (x + 1, w.saturating_sub(2));
        let text = wide.saturating_sub(24);
        let area = if pr.preview {
            let lines = if pr.fields[2].body.trim().is_empty() {
                0
            } else {
                self.typed_bio(text, BIO_ROW).tall()
            };
            px(AREA.0).max(lines + px(24))
        } else if let Some(tall) = pr.stretch.tall() {
            px(tall)
        } else {
            // `rows={6}`, in the larger text where that is.
            let size = if r.large() { 16 } else { 14 };
            6 * Words::new(size, 400, 155, INK).line() + px(24)
        };
        // Its count is tabular, at the other end from the hint.
        let count = format!("{}/{}", units(&pr.fields[2].body), LIMITS[2]);
        let digits = META.face().tabular();
        let counted = digits.width(&count);
        let hint = web!("account.bioFormattingHint");
        let room = wide.saturating_sub(28 + counted);
        let said = META.tall(hint, room);
        let foot = (said + px(10) + r.hair()).max(px(28));
        // 3 px over and under the buttons, and the line.
        let side = r.tall(TOOL);
        let tools = TOOLS.max(side as i32 + 7);
        let tall = px(tools) + 2 * r.hair() + area + foot;
        let copy = [
            (web!("account.aboutMe"), LABEL),
            (web!("account.bioDetail"), SENTENCE),
        ];
        let y = r.beside(&copy, tall);
        r.decor(Decor::Input(placed(x, w, y, tall)));
        let rule = |y| Decor::Rule(Rect::new(inner, snap(y), wide, 1));
        r.decor(rule(y + px(tools)));
        let from = snap(y + tool_top(side));
        let tool = |x, k, label| (Rect::new(x, from, side, side), k, label);
        let eye = if pr.preview {
            web!("account.backToEditing")
        } else {
            web!("account.showPreview")
        };
        let nth = |k: i32| inner + 5 + k * (side as i32 + 2);
        for (at, k, label) in [
            tool(nth(0), 0, web!("account.bold")),
            tool(nth(1), 1, web!("account.italic")),
            tool(nth(2), 2, web!("account.addLink")),
            tool(nth(3), 3, web!("account.addEmoji")),
            tool(inner + wide as i32 - 5 - side as i32, 4, eye),
        ] {
            r.control(at, Target::Format(k), label);
        }
        let top = y + r.hair() + px(tools);
        if pr.preview {
            let lines = placed(inner + 12, text, top + px(12), area - px(24));
            r.decor(Decor::Bio(lines));
        } else {
            r.control(placed(inner, wide, top, area), Target::Field(2), "");
        }
        let meta = top + area;
        r.decor(rule(meta));
        r.set(inner + 10, meta + px(6), room, hint, META);
        let end = inner + wide as i32 - 10;
        r.decor(Decor::Text(
            end - counted as i32,
            META.at(meta + (foot + r.hair() - META.line()) / 2),
            end + 1,
            count.into(),
            digits,
            DIM,
        ));
        y
    }
    /// The save bar with its buttons, over the pane.
    pub(super) fn paint_unsaved(&self, s: &mut Surface, l: &Layout) {
        let Some((bar, at)) = self.unsaved().zip(self.save_place(&l.shell)) else {
            return;
        };
        let state = |target| {
            let item = l.items.iter().find(|i| i.target == target);
            item.map_or(State::default(), |i| self.item_state(l, i))
        };
        let states = [state(Target::Revert), state(Target::Commit)];
        let tries = self.appearance.profile.nudges;
        self.paint_save_bar(s, ("account", tries), &at, bar, states);
    }
    /// Paints the pane's own controls; false leaves the item to the shared look.
    pub(super) fn paint_profile_item(&self, s: &mut Surface, item: &Item, hot: bool) -> bool {
        use Target::{Field, Format};
        let a = &self.appearance;
        let p = &a.profile;
        let r = item.rect;
        let focus = a.focus == Some(item.target);
        match item.target {
            Field(i) => {
                let hint = match i {
                    1 => web!("account.pronounsPlaceholder"),
                    2 => web!("account.bioQuestion"),
                    _ => "",
                };
                if i == 2 {
                    paint_grip(s, r, false);
                } else {
                    let at = State {
                        focus,
                        ..State::default()
                    };
                    let kit = self.kit(Place::Sheet, ROOM);
                    kit.field(s, r, Well::Set, at, false);
                }
                let hand = self.profile_hand(i);
                self.paint_draft(
                    s,
                    text_rect(hand, r),
                    &p.fields[i as usize],
                    hand,
                    hint,
                    focus,
                );
            }
            Format(k) => {
                // Formatting waits while the bio shows as the card will.
                let off = p.preview && k < 4;
                let on = k == 3 && p.emoji || k == 4 && p.preview;
                let lit = on || hot && !off;
                let fill = if lit { OVER } else { Color::default() };
                let ink = if lit { INK } else { DIM };
                let tint = FAST.calm(Calm::None);
                let fill = s.ease("bio tool fill", k, fill, tint);
                let ink = s.ease("bio tool ink", k, ink, tint);
                let (name, side) = [
                    ("bold", 17),
                    ("italic", 17),
                    ("link", 16),
                    ("smiley", 17),
                    ("eye", 17),
                ][k as usize];
                let pose = Pose::faded(if off { 0.45 } else { 1. });
                s.group(pose, r, |s| {
                    s.rounded(r, 6, fill);
                    let inset = (r.width - side) as i32 / 2;
                    icon(s, name, r.x + inset, r.y + inset, side, ink);
                });
                if self.keyed(focus) {
                    self.kit(Place::Sheet, FIELD).ring(s, r, 6);
                }
            }
            Target::Picture(kind) => {
                let own = p.account.as_ref().and_then(|a| kind.url(a));
                let keyed = self.keyed(focus);
                // Without a pointer to rest on it, it is always up.
                let still = self.shell.coarse;
                let veil = if hot || keyed || still { 1f32 } else { 0. };
                // The avatar's has a rule for less motion, the background's none.
                let face = kind == Picture::Avatar;
                let fade = FAST.calm(if face { Calm::None } else { Calm::Same });
                let veil = s.ease("pf veil", face, veil, fade);
                if kind == Picture::Banner {
                    self.paint_profile_banner(s, r, own);
                } else {
                    let ring = Rect::new(r.x - 6, r.y - 6, r.width + 12, r.height + 12);
                    s.rounded(ring, ring.width / 2, PANEL);
                    view::avatar(self, s, r.x, r.y, r.width, &self.shell.me_id, None);
                }
                if veil > 0. {
                    s.group(Pose::faded(veil), r, |s| {
                        if still && kind == Picture::Banner {
                            paint_banner_words(s, r, item.label)
                        } else {
                            paint_veil(s, r, kind, item.label)
                        }
                    });
                }
                let kit = self.kit(Place::Sheet, ROOM);
                if kind == Picture::Banner {
                    self.paint_card_corners(s, r);
                    if keyed {
                        // The card's edge cuts the ring off but at its foot.
                        let card = Rect::new(r.x, r.y, r.width, r.height + 8);
                        s.with_clip(card, |s| kit.ring(s, r, 0));
                    }
                } else if keyed {
                    kit.ring(s, r, r.width / 2);
                }
            }
            _ => return false,
        }
        true
    }
    /// The background that was chosen, or the scene that stands in for one,
    /// over the person's hue.
    fn paint_profile_banner(&self, s: &mut Surface, r: Rect, own: Option<&str>) {
        let (p, id) = (&self.appearance.profile, &self.shell.me_id);
        let size = (r.width, r.height);
        if own.is_none() {
            let id = id.clone();
            let scene = (p.scene).get_or_init(|| Soon::new(move || Scenery::new(&id, size)));
            if let Some(mut scene) = scene.get(s)
                && let Some(rgba) = scene.at(size)
            {
                s.bitmap(r, r.width, r.height, rgba, false);
                return;
            }
        }
        let mut hue = p.hue.borrow_mut();
        if hue.as_ref().is_none_or(|hue| hue.0 != size) {
            *hue = Some((size, Self::banner_ground(id, r.width, r.height)));
        }
        if let Some((_, rgba)) = &*hue {
            s.bitmap(r, r.width, r.height, rgba, false);
        }
        if let Some(path) = own {
            self.draw_preview_image(s, path, r, false);
        }
    }
    /// The card's rounded corners over the background at `r`, which ends one
    /// pixel inside its line.
    fn paint_card_corners(&self, s: &mut Surface, r: Rect) {
        const ROUND: u32 = 14;
        let card = Rect::new(r.x - 1, r.y - 1, r.width + 2, r.height + 2 * ROUND);
        s.outside_top_corners(card, ROUND, PANEL);
        let line = self.appearance.tones.line_subtle;
        for x in [card.x, card.x + (card.width - ROUND) as i32] {
            let corner = Rect::new(x, card.y, ROUND, ROUND);
            s.with_clip(corner, |s| s.border(card, ROUND, 1, line));
        }
    }
}
/// `.pf-veil` on the background, with what a press does, and the camera
/// alone on the face.
fn paint_veil(s: &mut Surface, r: Rect, kind: Picture, label: &str) {
    const CAMERA: u32 = 18;
    let y = r.y + (r.height - CAMERA) as i32 / 2;
    if kind == Picture::Avatar {
        s.rounded(r, r.width / 2, Color::rgba(10, 10, 10, 191));
        let x = r.x + (r.width - CAMERA) as i32 / 2;
        return icon(s, "camera", x, y, CAMERA, WHITE);
    }
    s.fill(r, Color::rgba(0, 0, 0, 140));
    let face = Face::new(13, 550);
    let wide = (CAMERA + 8 + face.width(label)) as i32;
    let x = r.x + (r.width as i32 - wide) / 2;
    icon(s, "camera", x, y, CAMERA, WHITE);
    let text = x + (CAMERA + 8) as i32;
    face.draw(s, text, LineBox::centred(13, r.y, r.height), label, WHITE);
}
/// What the background's button says where nothing can rest on it: at its
/// lower right corner, over a fade from 38% of its height down.
fn paint_banner_words(s: &mut Surface, r: Rect, label: &str) {
    const CAMERA: u32 = 18;
    let words = Words::new(13, 550, 160, WHITE);
    for row in 0..r.height {
        let share = (row as f32 + 0.5) / r.height as f32;
        let share = ((share - 0.38) / 0.62).max(0.);
        let line = Rect::new(r.x, r.y + row as i32, r.width, 1);
        s.fill(line, Color::rgba(0, 0, 0, (share * 184.).round() as u8));
    }
    let (right, foot) = (r.x + r.width as i32 - 12, r.y + r.height as i32 - 10);
    let x = right - words.face().width(label) as i32;
    let (lead, side) = ((CAMERA + 8) as i32, CAMERA as i32);
    icon(s, "camera", x - lead, foot - side, CAMERA, WHITE);
    let line = words.at(px(foot) - words.line());
    words.face().draw(s, x, line, label, WHITE);
}
/// How far under the top of the bio's box a button of its toolbar stands, in
/// 64ths: under the box's line, in the middle of what is over the toolbar's.
fn tool_top(side: u32) -> i32 {
    let tools = TOOLS.max(side as i32 + 7);
    px(1) + px(tools - 1 - side as i32) / 2
}

#[cfg(test)]
mod tests {
    use super::*;
    const BIO: &str = "Lubię fotografię i nocne spacery.";
    fn ada() -> Account {
        Account::fixture("me", "Ada Nowak", "ada", "on/jego", BIO)
    }
    fn sheet(w: u32, h: u32) -> ChatScene {
        let mut c = ChatScene::connected(
            w,
            h,
            "Klub".into(),
            "Ada Nowak".into(),
            vec!["ogólny".into()],
        );
        c.open_user_settings();
        assert_eq!(c.appearance.page, Page::Account);
        assert_eq!(
            c.take_action(),
            Some(Action::Chat(0, Op::Admin(Request::Account)))
        );
        c.draw(&mut Surface::recorder(w, h));
        c.chat_result(0, ResultView::Admin(Panel::Account(ada())));
        c
    }
    /// A phone's field is 49.6 px tall, which is 49 or 50 whole ones by
    /// where it begins. Its line is 12 px down it either way.
    #[test]
    fn a_fields_words_do_not_move_with_its_rounding() {
        for (large, heights) in [(false, [46, 47]), (true, [49, 50])] {
            for high in heights {
                let field = Rect::new(0, 100, 300, high);
                assert_eq!(text_rect(Hand::setting(large), field).y, 112, "{high}");
            }
        }
    }
    #[test]
    fn a_pane_opens_with_the_account_known_from_the_connection() {
        let new = || {
            let rooms = vec!["ogólny".into()];
            ChatScene::connected(1280, 800, "Klub".into(), "Ada Nowak".into(), rooms)
        };
        let name = |c: &ChatScene| {
            let a = c.appearance.profile.account.as_ref();
            a.map(|a| a.display_name.clone())
        };
        let mut c = new();
        c.know_account(ada());
        c.open_user_settings();
        let l = c.settings_layout();
        assert!(l.items.iter().any(|i| i.target == Target::Field(0)));
        // The sheet asks again all the same, and its answer is the newer one.
        assert!(c.take_action().is_some());
        c.know_account(Account::fixture("me", "Dawna", "ada", "", ""));
        assert_eq!(name(&c).as_deref(), Some("Ada Nowak"));
        // Another server's scene goes on with it.
        let mut next = new();
        next.adopt_security(&mut c);
        assert_eq!(name(&next).as_deref(), Some("Ada Nowak"));
    }
    #[test]
    fn the_profile_draws_again_without_packing_the_atlas_again() {
        let c = sheet(1280, 800);
        let mut s = Surface::recorder(1280, 800);
        c.draw(&mut s);
        let revision = s.atlas_revision();
        // The banner's rounded corners stay where the first frame packed
        // them, with every letter and icon.
        for _ in 0..2 {
            s.reset();
            c.draw(&mut s);
            assert!(s.atlas_rows().1.is_empty());
        }
        assert_eq!(s.atlas_revision(), revision);
    }
    #[test]
    #[ignore = "benchmark the profile pane"]
    fn profile_cost() {
        use std::time::Instant;
        let c = sheet(1280, 800);
        let mut s = Surface::recorder(1280, 800);
        let (mut samples, mut written) = (Vec::new(), 0);
        for i in 0..110 {
            let t = Instant::now();
            s.reset();
            c.draw(&mut s);
            if i >= 10 {
                samples.push(t.elapsed().as_nanos());
                let rows: usize = s.atlas_rows().1.iter().map(|r| r.len()).sum();
                written += rows * 2048;
            }
        }
        samples.sort_unstable();
        eprintln!(
            "p50 {} ns p95 {} ns, {} atlas bytes a frame",
            samples[49],
            samples[94],
            written / 100
        );
    }
    #[test]
    fn the_default_banner_is_drawn_at_the_size_of_its_card() {
        let mut c = sheet(1280, 800);
        for (w, h) in [(1280, 800), (900, 700), (320, 660)] {
            c.resize(w, h);
            let r = rect(&c, Target::Picture(Picture::Banner));
            let mut s = Surface::recorder(w, h);
            c.draw(&mut s);
            // One pixel of the picture to one pixel of the card: cropped, not stretched.
            assert!(
                s.commands().iter().any(|k| k.rect == r
                    && k.picture
                        .is_some_and(|p| (p.width, p.height) == (r.width, r.height))),
                "{w}"
            );
        }
    }
    fn rect(c: &ChatScene, target: Target) -> Rect {
        c.settings_layout()
            .items
            .iter()
            .find(|i| i.target == target)
            .unwrap_or_else(|| panic!("{target:?}"))
            .rect
    }
    fn click(c: &mut ChatScene, target: Target) {
        let r = rect(c, target);
        for e in [
            Event::Move(r.x + 6, r.y + r.height as i32 / 2),
            Event::Down,
            Event::Up,
        ] {
            c.event(e, 0);
        }
    }
    fn body(c: &ChatScene, i: usize) -> &str {
        &c.appearance.profile.fields[i].body
    }
    #[test]
    fn profile_saves_trimmed_fields_and_leaves_the_status_alone() {
        for (w, h) in [(320, 700), (680, 680), (1280, 800)] {
            let mut c = sheet(w, h);
            assert_eq!(body(&c, 0), "Ada Nowak");
            assert!(c.settings_layout().bar.is_none());
            click(&mut c, Target::Field(0));
            c.event(Event::Key(Key::SelectAll), 0);
            c.event(Event::Text("  Ada N  ".into()), 0);
            let l = c.settings_layout();
            let bar = l.bar.unwrap();
            assert!(bar.intersection(l.body).is_none(), "{w}");
            let field = rect(&c, Target::Field(0));
            assert_eq!(field.intersection(l.body), Some(field), "{w}");
            c.draw(&mut Surface::recorder(w, h));
            click(&mut c, Target::Commit);
            assert_eq!(
                c.take_action(),
                Some(Action::Chat(
                    0,
                    Op::Admin(Request::Profile {
                        display_name: "Ada N".into(),
                        status: None,
                        bio: BIO.into(),
                        pronouns: "on/jego".into(),
                    })
                ))
            );
            // One request at a time, and leaving waits for the answer.
            c.activate_setting(Target::Commit);
            c.activate_setting(Target::Close);
            assert!(c.take_action().is_none() && c.appearance.open);
            let saved = Account::fixture("me", "Ada N", "ada", "on/jego", BIO);
            c.chat_result(0, ResultView::Admin(Panel::UpdatedProfile(saved)));
            assert_eq!(c.live.as_ref().unwrap().me, "Ada N");
            assert_eq!(body(&c, 0), "Ada N");
            let p = &c.appearance.profile;
            assert!(!p.dirty() && p.saved && !p.blocked);
            assert!(
                c.settings_layout()
                    .items
                    .iter()
                    .all(|i| i.target != Target::Commit)
            );
            c.draw(&mut Surface::recorder(w, h));
            assert!(!c.settings_tick(10));
            assert_eq!(c.settings_deadline(), Some(1510));
            assert!(c.settings_tick(1510));
            assert!(c.settings_layout().bar.is_none() && c.settings_deadline().is_none());
        }
    }
    #[test]
    fn fields_count_utf16_units_like_the_web() {
        let mut c = sheet(1280, 800);
        c.appearance.focus = Some(Target::Field(1));
        c.event(Event::Key(Key::SelectAll), 0);
        c.event(Event::Text("a".repeat(40)), 0);
        assert_eq!(body(&c, 1).len(), 32);
        c.event(Event::Key(Key::Backspace), 0);
        // An emoji takes two units, and only one is left.
        c.event(Event::Text("😀".into()), 0);
        assert_eq!(units(body(&c, 1)), 31);
        c.event(Event::Text("ę\nx".into()), 0);
        assert!(body(&c, 1).ends_with('ę') && units(body(&c, 1)) == 32);
        c.event(Event::Key(Key::SelectAll), 0);
        c.event(Event::Text("ona\njej".into()), 0);
        assert_eq!(body(&c, 1), "ona jej");
        c.appearance.focus = Some(Target::Field(2));
        c.event(Event::Key(Key::SelectAll), 0);
        c.event(Event::Text("😀".repeat(1001)), 0);
        assert_eq!(units(body(&c, 2)), 2000);
        c.event(Event::Key(Key::Enter), 0);
        assert_eq!(units(body(&c, 2)), 2000);
        assert!(
            c.settings_layout()
                .decor
                .iter()
                .any(|d| matches!(d, Decor::Text(_, _, _, text, _, _) if text == "2000/2000"))
        );
        c.event(Event::Key(Key::SelectAll), 0);
        c.event(Event::Text("ab\ncdef".into()), 0);
        c.event(Event::Key(Key::Up), 0);
        assert_eq!(c.appearance.profile.fields[2].caret, 2);
        c.event(Event::Key(Key::Down), 0);
        assert_eq!(c.appearance.profile.fields[2].caret, 5);
        assert_eq!(c.appearance.focus, Some(Target::Field(2)));
    }
    #[test]
    fn what_is_typed_in_the_bio_is_taken_back() {
        let mut c = sheet(1280, 800);
        let key = |c: &mut ChatScene, k| c.event(Event::Key(k), 0);
        click(&mut c, Target::Field(2));
        key(&mut c, Key::SelectAll);
        c.event(Event::Text("ab".into()), 0);
        assert!(c.appearance.profile.dirty());
        key(&mut c, Key::Undo);
        assert_eq!(body(&c, 2), BIO);
        assert!(!c.appearance.profile.dirty());
        key(&mut c, Key::Redo);
        assert_eq!(body(&c, 2), "ab");
        // A button over the field makes one change.
        key(&mut c, Key::SelectAll);
        click(&mut c, Target::Format(0));
        assert_eq!(body(&c, 2), "**ab**");
        key(&mut c, Key::Undo);
        assert_eq!(body(&c, 2), "ab");
        // Up goes to the line drawn above, where the words only wrap too.
        let long = "raz ".repeat(60);
        c.event(Event::Text(long.clone()), 0);
        let end = c.appearance.profile.fields[2].caret;
        key(&mut c, Key::Up);
        let up = c.appearance.profile.fields[2].caret;
        assert!(end / 2 < up && up < end, "{up} of {end}");
    }
    /// `pointer: coarse` in Chrome: 44 px squares with 3 px round them, and
    /// 16 px in the fields.
    #[test]
    fn a_finger_gets_larger_tools_and_fields() {
        let mut c = sheet(1280, 800);
        let field = rect(&c, Target::Field(0)).height;
        let small = rect(&c, Target::Format(0));
        let lead = small.x - rect(&c, Target::Field(2)).x;
        // `rows={6}`: six lines fill the bio, in either size.
        let six = |c: &ChatScene| {
            let hand = c.profile_hand(2);
            let room = text_rect(hand, rect(c, Target::Field(2))).height;
            assert!(room.abs_diff(hand.tall(6)) <= 1, "{room} for {hand:?}");
        };
        six(&c);
        c.pointer_coarse(true);
        six(&c);
        assert!(rect(&c, Target::Field(0)).height >= field + 3);
        let tools = [0, 1, 2, 3, 4].map(|k| rect(&c, Target::Format(k)));
        assert!(tools.iter().all(|r| (r.width, r.height) == (44, 44)));
        assert_eq!(tools[1].x - tools[0].x, 46);
        let bio = rect(&c, Target::Field(2));
        assert_eq!(tools[0].x - bio.x, lead);
        // 3 px under them and the line.
        assert!((4..=5).contains(&(bio.y - tools[0].y - 44)));
        assert_eq!(bio.x + bio.width as i32 - tools[4].x - 44, lead);
        // The emoji still hang from the box's right end.
        click(&mut c, Target::Format(3));
        let eye = rect(&c, Target::Format(4));
        assert_eq!(c.bio_picker_area().unwrap().x + 392, eye.x + 46);
        c.draw(&mut Surface::recorder(1280, 800));
    }
    #[test]
    fn a_press_on_the_save_bar_is_none_on_the_field_under_it() {
        let mut c = sheet(1280, 480);
        click(&mut c, Target::Field(0));
        c.event(Event::Text("a".into()), 0);
        let bar = c.settings_layout().bar.unwrap();
        let bio = rect(&c, Target::Field(2));
        c.appearance.scroll += bio.y + 10 - bar.y;
        let bio = rect(&c, Target::Field(2));
        let (x, y) = (bio.x + 10, bar.y + 4);
        assert!(bio.contains(x, y));
        c.event(Event::Move(x, y), 0);
        c.event(Event::Down, 0);
        assert_eq!(c.appearance.focus, None);
        // Between the bar and the sheet's end the pane shows and works.
        c.event(Event::Move(x, bar.y + bar.height as i32 + 4), 0);
        c.event(Event::Down, 0);
        assert_eq!(c.appearance.focus, Some(Target::Field(2)));
    }
    #[test]
    fn the_bio_takes_emoji_from_the_composers_grid() {
        let mut c = sheet(1280, 800);
        click(&mut c, Target::Field(2));
        c.event(Event::Key(Key::End), 0);
        click(&mut c, Target::Format(3));
        assert!(c.emoji.is_open() && c.appearance.profile.emoji);
        // It hangs from the toolbar's right end, whole and inside the sheet.
        let l = c.settings_layout();
        let grid = c.bio_picker_area().unwrap();
        assert_eq!(grid.width, 392);
        assert_eq!(grid.intersection(l.dialog), Some(grid));
        let eye = rect(&c, Target::Format(4));
        assert_eq!((grid.x + 392, grid.height), (eye.x + 32, 438));
        assert_eq!(grid.y, eye.y + 39);
        c.draw(&mut Surface::recorder(1280, 800));
        c.event(Event::Text("uśmiech".into()), 0);
        c.event(Event::Key(Key::Enter), 0);
        assert_eq!(body(&c, 2), format!("{BIO}😀"));
        assert!(!c.emoji.is_open() && !c.appearance.profile.emoji);
        assert_eq!(c.appearance.focus, Some(Target::Field(2)));
        assert!(c.appearance.profile.dirty());
        // Escape, or a press outside, closes only the grid.
        click(&mut c, Target::Format(3));
        c.event(Event::Key(Key::Escape), 0);
        assert!(!c.emoji.is_open() && c.appearance.open);
        click(&mut c, Target::Format(3));
        click(&mut c, Target::Picture(Picture::Banner));
        assert!(!c.emoji.is_open() && c.appearance.profile.browsing.is_none());
        assert!(c.take_action().is_none());
        // Near the limit an emoji goes in whole or not at all.
        for (room, expected) in [(1, LIMITS[2] - 1), (2, LIMITS[2])] {
            let d = &mut c.appearance.profile.fields[2];
            *d = Draft::default();
            d.insert(&"a".repeat(LIMITS[2] - room));
            c.activate_setting(Target::Format(3));
            c.event(Event::Text("uśmiech".into()), 0);
            c.event(Event::Key(Key::Enter), 0);
            assert_eq!(units(body(&c, 2)), expected);
        }
        // Closing the sheet closes the grid with it.
        c.activate_setting(Target::Format(3));
        c.close_settings();
        assert!(!c.emoji.is_open());
        // A phone's grid fills the foot of the sheet.
        let mut c = sheet(320, 700);
        click(&mut c, Target::Format(3));
        let d = c.settings_layout().dialog;
        let grid = c.bio_picker_area().unwrap();
        assert_eq!(grid.intersection(d), Some(grid));
        assert_eq!(grid.y + grid.height as i32, d.y + d.height as i32 - 12);
    }
    #[test]
    fn the_bios_emoji_are_looked_for_while_they_are_composed() {
        let mut c = sheet(1280, 800);
        click(&mut c, Target::Format(3));
        let place = |c: &ChatScene| c.emoji_place(c.bio_picker_area().unwrap(), false);
        let tiles = |c: &ChatScene| c.emoji.tiles(place(c));
        let (caret, any) = (c.bio_emoji_ime().unwrap(), tiles(&c));
        c.event(Event::Preedit("uśmiech".into()), 0);
        let found = tiles(&c);
        assert_eq!(found[0].0, "😀");
        assert!(found.len() < any.len());
        assert!(c.bio_emoji_ime().unwrap().0 > caret.0 + 20);
        c.draw(&mut Surface::recorder(1280, 800));
        // Enter and Escape are the method's until it is done.
        for key in [Key::Enter, Key::Escape] {
            c.event(Event::Key(key), 0);
            assert!(c.emoji.is_open());
        }
        // Given up, nothing of it is left.
        c.event(Event::Preedit(String::new()), 0);
        assert_eq!((c.bio_emoji_ime(), tiles(&c)), (Some(caret), any));
        c.event(Event::Preedit("uśmiech".into()), 0);
        c.event(Event::Text("uśmiech".into()), 0);
        c.event(Event::Key(Key::Enter), 0);
        assert!(!c.emoji.is_open() && body(&c, 2).contains("😀"));
    }
    #[test]
    fn the_bio_preview_shows_the_card_text_and_holds_the_editor() {
        let mut c = sheet(1280, 800);
        click(&mut c, Target::Format(4));
        assert!(c.appearance.profile.preview);
        assert_eq!(c.appearance.focus, Some(Target::Format(4)));
        let l = c.settings_layout();
        assert!(l.items.iter().all(|i| i.target != Target::Field(2)));
        assert!(l.decor.iter().any(|d| matches!(d, Decor::Bio(_))));
        // The card above lays the bio out as other people's cards do.
        assert!(l.decor.iter().any(|d| matches!(d, Decor::Card(_))));
        // Tab passes over the field that waits.
        c.event(Event::Tab { reverse: true }, 0);
        assert_eq!(c.appearance.focus, Some(Target::Field(1)));
        c.event(Event::Tab { reverse: false }, 0);
        assert_eq!(c.appearance.focus, Some(Target::Field(0)));
        // Typing, formatting and the grid wait until editing again.
        c.event(Event::Text("x".into()), 0);
        click(&mut c, Target::Format(0));
        click(&mut c, Target::Format(3));
        assert_eq!(body(&c, 2), BIO);
        assert!(!c.emoji.is_open());
        c.draw(&mut Surface::recorder(1280, 800));
        let label = |c: &ChatScene| {
            c.settings_layout()
                .items
                .iter()
                .find(|i| i.target == Target::Format(4))
                .unwrap()
                .label
        };
        assert_eq!(label(&c), web!("account.backToEditing"));
        click(&mut c, Target::Format(4));
        assert!(!c.appearance.profile.preview);
        assert_eq!(label(&c), web!("account.showPreview"));
        assert!(
            c.settings_layout()
                .items
                .iter()
                .any(|i| i.target == Target::Field(2))
        );
    }
    #[test]
    fn unsaved_profile_holds_the_sheet_until_saved_or_put_back() {
        let mut c = sheet(1280, 800);
        click(&mut c, Target::Field(2));
        c.event(Event::Key(Key::End), 0);
        c.event(Event::Text(" Też góry.".into()), 0);
        for target in [Target::Nav(Page::Language), Target::Logout, Target::Close] {
            c.activate_setting(target);
            assert!(c.appearance.open && c.appearance.page == Page::Account);
            assert!(c.appearance.profile.blocked && c.take_action().is_none());
        }
        c.event(Event::Key(Key::Escape), 0);
        assert!(c.appearance.open && !c.social.open);
        assert_eq!(c.appearance.profile.nudges, 4);
        c.draw(&mut Surface::recorder(1280, 800));
        click(&mut c, Target::Revert);
        let p = &c.appearance.profile;
        assert!(!p.dirty() && !p.blocked && p.nudges == 0 && p.fields[2].body == BIO);
        c.event(Event::Key(Key::Escape), 0);
        assert!(!c.appearance.open);
    }
    #[test]
    fn answers_after_closing_stay_out_of_other_dialogs() {
        let mut c = ChatScene::connected(1280, 800, "K".into(), "Ada".into(), vec!["a".into()]);
        c.open_user_settings();
        assert!(c.take_action().is_some());
        c.activate_setting(Target::Close);
        c.waiting_dialog();
        assert!(matches!(c.take_action(), Some(Action::Chat(..))));
        let before = c.tool_labels();
        assert!(before.1);
        c.chat_result(0, ResultView::Admin(Panel::Account(ada())));
        assert_eq!(c.tool_labels(), before);
        assert!(c.appearance.profile.account.is_some());
        // The dialog's own answer still reaches it.
        c.chat_result(0, ResultView::Error("x"));
        assert!(!c.tool_labels().1);
        // Reopening asks again and a failure offers a retry.
        c.close_tools();
        c.open_user_settings();
        assert!(c.take_action().is_some());
        c.appearance.profile.account = None;
        c.chat_result(0, ResultView::Error("x"));
        assert_eq!(c.appearance.profile.error, Some("x"));
        click(&mut c, Target::Reload);
        assert_eq!(
            c.take_action(),
            Some(Action::Chat(0, Op::Admin(Request::Account)))
        );
    }
    /// The number and the path of the background that was just sent.
    fn sent(c: &mut ChatScene) -> (u64, Option<PathBuf>) {
        match c.take_action() {
            Some(Action::Chat(0, Op::Tagged(tag, op))) => match *op {
                Op::Admin(Request::Banner(path)) => (tag, path),
                op => panic!("{op:?}"),
            },
            other => panic!("{other:?}"),
        }
    }
    #[test]
    fn a_background_is_sent_and_taken_away_at_once() {
        let mut c = sheet(680, 680);
        let answer = |c: &mut ChatScene, tag, view| {
            c.chat_result(0, ResultView::Tagged(tag, Box::new(view)));
        };
        let banner = |url| ada().with_picture(Picture::Banner, url);
        let offered = |c: &ChatScene| {
            let l = c.settings_layout();
            let remove = |i: &Item| matches!(i.target, Target::Unpicture(_));
            l.items.iter().any(remove)
        };
        click(&mut c, Target::Picture(Picture::Banner));
        assert_eq!(c.take_action(), Some(Action::BrowseImage));
        c.image_selected("banner.png".into(), || {});
        assert!(!c.tools.is_open() && !offered(&c));
        let (tag, path) = sent(&mut c);
        assert_eq!(path, Some("banner.png".into()));
        // What is typed meanwhile stays, and may be saved.
        click(&mut c, Target::Field(0));
        c.event(Event::Text("x".into()), 0);
        let account = Panel::Account(banner(Some("/assets/b")));
        answer(&mut c, tag, ResultView::Admin(account));
        assert!(body(&c, 0).contains('x') && offered(&c));
        c.draw(&mut Surface::recorder(680, 680));
        click(&mut c, Target::Revert);
        click(&mut c, Target::Unpicture(Picture::Banner));
        assert!(!c.tools.is_open());
        let (tag, path) = sent(&mut c);
        assert_eq!(path, None);
        answer(&mut c, tag, ResultView::Error("x"));
        let error = |c: &ChatScene| c.appearance.profile.error;
        assert_eq!(error(&c), Some(web!("account.imageRemoveFailed")));
        assert!(offered(&c));
        // The next try takes the sentence away; its answer the button.
        click(&mut c, Target::Unpicture(Picture::Banner));
        assert_eq!(error(&c), None);
        let (tag, _) = sent(&mut c);
        answer(&mut c, tag, ResultView::Admin(Panel::Account(banner(None))));
        assert!(!offered(&c));
        // One that fails after the sheet closed is not told in the next.
        c.send_banner(Some("banner.png".into()));
        let (tag, _) = sent(&mut c);
        c.close_settings();
        c.open_user_settings();
        c.take_action();
        answer(&mut c, tag, ResultView::Error("x"));
        assert_eq!(error(&c), None);
    }
    #[test]
    fn the_name_keeps_clear_of_the_banner() {
        for (w, h) in [(390, 844), (680, 680), (1280, 800)] {
            let c = sheet(w, h);
            let l = c.settings_layout();
            let banner = rect(&c, Target::Picture(Picture::Banner));
            let foot = banner.y + banner.height as i32;
            // The line box of the name, which is the first of the card's.
            let top = l.decor.iter().find_map(|d| match d {
                Decor::Text(_, y, _, text, _, _) if text == "Ada Nowak" => Some(y.top(18, 1.)),
                _ => None,
            });
            let gap = top.unwrap() - foot;
            assert!((5..=8).contains(&gap), "{w}: {gap}");
        }
    }
    /// The face hangs over the banner, and that part of it is the face's.
    #[test]
    fn what_lies_on_top_takes_the_pointer() {
        for (w, h) in [(390, 844), (680, 680), (1280, 800)] {
            let mut c = sheet(w, h);
            let face = Target::Picture(Picture::Avatar);
            let r = rect(&c, face);
            let banner = Target::Picture(Picture::Banner);
            let over = rect(&c, banner).intersection(r).unwrap();
            assert!(over.height > 10, "{over:?}");
            let at = (over.x + over.width as i32 / 2, over.y + 4);
            c.event(Event::Move(at.0, at.1), 0);
            let l = c.settings_layout();
            let lit = l.items.iter().filter(|i| c.item_state(&l, i).hot);
            assert_eq!(lit.map(|i| i.target).collect::<Vec<_>>(), [face]);
            c.event(Event::Down, 0);
            c.event(Event::Up, 0);
            assert_eq!(c.appearance.focus, Some(face));
            // In every pane a control over another is the smaller one.
            for page in Page::GROUPS.iter().flat_map(|g| g.1.iter().copied()) {
                c.activate_setting(Target::Nav(page));
                let l = c.settings_layout();
                let seen = |i: &Item| i.rect.intersection(l.clip(i));
                for (k, upper) in l.items.iter().enumerate() {
                    for lower in &l.items[..k] {
                        let shared = seen(upper).zip(seen(lower));
                        let apart = shared.and_then(|(a, b)| a.intersection(b)).is_none();
                        let size = |i: &Item| i.rect.width * i.rect.height;
                        assert!(
                            apart || size(upper) < size(lower),
                            "{page:?} {w} {:?} {:?}",
                            upper.target,
                            lower.target
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn an_avatar_has_no_way_back_as_on_the_web() {
        let mut c = sheet(1280, 800);
        let with = ada().with_picture(Picture::Avatar, Some("/assets/a"));
        c.know_account(with.clone());
        c.take_account(with);
        let l = c.settings_layout();
        let remove = |i: &Item| matches!(i.target, Target::Unpicture(_));
        assert!(!l.items.iter().any(remove));
        let face = |i: &&Item| i.target == Target::Picture(Picture::Avatar);
        let face = l.items.iter().find(face).unwrap();
        assert_eq!(face.label, web!("account.changeAvatar"));
    }
    #[test]
    fn a_wallpaper_is_chosen_beside_its_shade_and_sent_at_once() {
        let mut c = sheet(680, 680);
        c.activate_setting(Target::Nav(Page::Appearance));
        let choose = Target::Looks(crate::appearance::looks::Knob::Choose);
        rect(&c, choose);
        c.activate_setting(choose);
        assert_eq!(c.take_action(), Some(Action::BrowseImage));
        c.image_selected("wall.jpg".into(), || {});
        assert!(!c.tools.is_open() && c.take_action().is_some());
    }
    #[test]
    fn an_avatar_is_framed_before_it_is_sent() {
        use crate::crop::tests::{File, read};
        let mut c = sheet(1280, 800);
        click(&mut c, Target::Picture(Picture::Avatar));
        assert_eq!(c.take_action(), Some(Action::BrowseImage));
        c.image_selected("notes.txt".into(), || {});
        let p = &c.appearance.profile;
        assert_eq!((p.refused, p.error), (Some(web!("avatar.format")), None));
        click(&mut c, Target::Picture(Picture::Avatar));
        c.take_action();
        let file = File::picture(90, 60);
        let path = file.0.clone();
        read(&mut c, |c, wake| c.image_selected(path, wake));
        assert!(c.appearance.profile.refused.is_none() && !c.tools.is_open());
        crate::accessibility::read_to_end(&mut c);
        c.event(Event::Key(Key::Enter), 0);
        let Some(Action::Chat(0, Op::Tagged(tag, _))) = c.take_action() else {
            panic!("nothing was sent")
        };
        let with = ada().with_picture(Picture::Avatar, Some("/assets/a"));
        let view = ResultView::Admin(Panel::Account(with));
        c.chat_result(0, ResultView::Tagged(tag, Box::new(view)));
        let account = c.appearance.profile.account.as_ref().unwrap();
        assert_eq!(Picture::Avatar.url(account), Some("/assets/a"));
    }
    #[test]
    fn bio_toolbar_wraps_the_selection_or_a_placeholder() {
        let mut c = sheet(1280, 800);
        let d = &mut c.appearance.profile.fields[2];
        let start = d.body.find("fotografię").unwrap();
        d.anchor = Some(start);
        d.caret = start + "fotografię".len();
        click(&mut c, Target::Format(0));
        assert_eq!(body(&c, 2), "Lubię **fotografię** i nocne spacery.");
        let d = &c.appearance.profile.fields[2];
        assert_eq!(&d.body[d.selection()], "fotografię");
        assert_eq!(c.appearance.focus, Some(Target::Field(2)));
        c.event(Event::Key(Key::End), 0);
        click(&mut c, Target::Format(2));
        let d = &c.appearance.profile.fields[2];
        assert!(d.body.ends_with(".[opis linku](https://)"));
        assert_eq!(&d.body[d.selection()], "https://");
        c.event(Event::Key(Key::SelectAll), 0);
        c.event(Event::Text("https://stellarr.online".into()), 0);
        c.event(Event::Key(Key::SelectAll), 0);
        click(&mut c, Target::Format(2));
        assert_eq!(body(&c, 2), "[link](https://stellarr.online)");
        c.event(Event::Key(Key::End), 0);
        c.event(Event::Key(Key::Italic), 0);
        assert!(body(&c, 2).ends_with("*Kursywa*"));
    }
    #[test]
    fn a_failed_save_keeps_the_draft_and_an_empty_name_is_the_servers_to_refuse() {
        let mut c = sheet(1280, 800);
        c.appearance.focus = Some(Target::Field(0));
        c.event(Event::Key(Key::SelectAll), 0);
        c.event(Event::Key(Key::Backspace), 0);
        c.event(Event::Key(Key::Submit), 0);
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(0, Op::Admin(Request::Profile { display_name, .. })))
                if display_name.is_empty()
        ));
        assert!(c.appearance.profile.error.is_none());
        c.chat_result(0, ResultView::Error("Brak dostępu."));
        let p = &c.appearance.profile;
        assert_eq!(p.error, Some(web!("account.profileSaveFailed")));
        assert!(p.dirty() && body(&c, 0).is_empty() && !p.saving);
        c.draw(&mut Surface::recorder(1280, 800));
        c.event(Event::Text("Ada".into()), 0);
        assert!(c.appearance.profile.error.is_none());
    }
    #[test]
    fn a_save_waits_for_the_request_before_it() {
        let mut c = sheet(1280, 800);
        c.load_profile();
        assert!(c.take_action().is_some());
        c.appearance.focus = Some(Target::Field(0));
        c.event(Event::Text("!".into()), 0);
        c.activate_setting(Target::Commit);
        assert!(c.take_action().is_none() && c.appearance.profile.saving);
        // The first one's failure is not the save's.
        c.chat_result(0, ResultView::Error("x"));
        assert!(c.appearance.profile.error.is_none());
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(0, Op::Admin(Request::Profile { display_name, .. })))
                if display_name.ends_with('!')
        ));
        c.chat_result(0, ResultView::Error("x"));
        let p = &c.appearance.profile;
        assert_eq!(p.error, Some(web!("account.profileSaveFailed")));
        assert!(!p.saving);
        // Nor does it wait for ever behind a picture.
        c.wallpaper_picked("wall.jpg".into());
        assert!(c.take_action().is_some());
        c.activate_setting(Target::Commit);
        assert!(c.take_action().is_none() && c.appearance.profile.saving);
        c.chat_result(0, ResultView::Error("x"));
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(0, Op::Admin(Request::Profile { .. })))
        ));
        c.chat_result(0, ResultView::Error("x"));
        // Nothing is sent once the account that came back has the same words.
        c.load_profile();
        c.take_action();
        c.activate_setting(Target::Commit);
        let saved = Account::fixture("me", "Ada Nowak!", "ada", "on/jego", BIO);
        c.chat_result(0, ResultView::Admin(Panel::Account(saved)));
        assert!(c.take_action().is_none() && !c.appearance.profile.saving);
    }
    /// Chrome's places at three widths, from the pane's top left.
    #[test]
    fn the_pane_stands_as_on_the_web() {
        type Place = [f64; 4];
        let far = |r: Rect, place: Place, from: (i32, i32)| {
            let is = [r.x - from.0, r.y - from.1, r.width as i32, r.height as i32];
            let off = is.iter().zip(place).map(|(a, b)| (f64::from(*a) - b).abs());
            off.fold(0., f64::max)
        };
        let box_of = |c: &ChatScene| {
            let l = c.settings_layout();
            let bio = l.decor.iter().find_map(|d| match d {
                Decor::Input(r) => Some(Rect::new(r.x, r.y - l.offset, r.width, r.height)),
                _ => None,
            });
            bio.unwrap()
        };
        const FACE: Place = [17., 103.39, 64., 64.];
        let wide: [(Target, Place); 7] = [
            (Target::Picture(Picture::Banner), [1., 1., 776., 120.]),
            (Target::Picture(Picture::Avatar), FACE),
            (Target::Field(0), [363.66, 211.39, 393.33, 46.39]),
            (Target::Field(1), [363.66, 298.63, 393.33, 46.39]),
            (Target::Format(0), [369.66, 410.2, 30., 30.]),
            (Target::Format(4), [720.98, 410.2, 30., 30.]),
            (Target::Field(2), [364.66, 445.7, 391.33, 154.13]),
        ];
        let middle: [(Target, Place); 7] = [
            (Target::Picture(Picture::Banner), [1., 1., 658., 120.]),
            (Target::Picture(Picture::Avatar), FACE),
            (Target::Field(0), [17., 266.63, 626., 49.59]),
            (Target::Field(1), [17., 404.45, 626., 49.59]),
            (Target::Format(3), [119., 547.78, 30., 30.]),
            (Target::Format(4), [607., 547.78, 30., 30.]),
            (Target::Field(2), [18., 583.28, 624., 172.78]),
        ];
        let phone: [(Target, Place); 7] = [
            (Target::Picture(Picture::Banner), [1., 1., 348., 120.]),
            (Target::Picture(Picture::Avatar), FACE),
            (Target::Field(0), [17., 266.63, 316., 49.59]),
            (Target::Field(1), [17., 423.3, 316., 49.59]),
            (Target::Format(3), [119., 585.47, 30., 30.]),
            (Target::Format(4), [297., 585.47, 30., 30.]),
            (Target::Field(2), [18., 620.97, 314., 172.78]),
        ];
        let bios: [Place; 3] = [
            [363.66, 404.7, 393.33, 224.72],
            [17., 542.28, 626., 243.38],
            [17., 579.97, 316., 243.38],
        ];
        for ((window, places), bio) in [
            ((1440, 900), wide),
            ((700, 900), middle),
            ((390, 844), phone),
        ]
        .into_iter()
        .zip(bios)
        {
            let mut c = sheet(window.0, window.1);
            c.take_account(Account::fixture("me", "Stefan Król", "stefan", "", ""));
            let banner = rect(&c, Target::Picture(Picture::Banner));
            let from = (banner.x - 1, banner.y - 1);
            for (target, place) in places {
                let r = rect(&c, target);
                assert!(
                    far(r, place, from) <= 1.,
                    "{window:?} {target:?} {r:?} {from:?}"
                );
            }
            let r = box_of(&c);
            assert!(far(r, bio, from) <= 1., "{window:?} {r:?}");
            // The preview is no lower than the field can be.
            click(&mut c, Target::Format(4));
            let shorter = r.height as i32 - box_of(&c).height as i32;
            let field = places[6].1[3].round() as i32;
            assert!((shorter - (field - 120)).abs() <= 1, "{shorter}");
        }
    }
    #[test]
    fn the_bios_field_is_dragged_by_its_corner() {
        let mut c = sheet(1280, 800);
        let tall = |c: &ChatScene| rect(c, Target::Field(2)).height;
        let first = tall(&c);
        let field = rect(&c, Target::Field(2));
        let foot = field.y + field.height as i32;
        let corner = (field.x + field.width as i32 - 5, foot - 5);
        let at = |c: &mut ChatScene, y: i32| {
            c.event(Event::Move(corner.0, corner.1 + y), 0);
        };
        at(&mut c, 0);
        assert_eq!(c.cursor(), Cursor::ResizeHeight);
        c.event(Event::Down, 0);
        // Neither the caret nor the page goes there.
        assert_eq!(c.appearance.focus, Some(Target::Close));
        at(&mut c, 40);
        assert_eq!(tall(&c), first + 40);
        at(&mut c, 400);
        assert_eq!(tall(&c), 280);
        at(&mut c, -400);
        assert_eq!(tall(&c), 120);
        c.event(Event::Up, 0);
        at(&mut c, 0);
        assert_eq!(tall(&c), 120);
        c.draw(&mut Surface::recorder(1280, 800));
        // A press beside the corner is one on the text.
        let field = rect(&c, Target::Field(2));
        c.event(Event::Move(field.x + 40, field.y + 20), 0);
        assert_eq!(c.cursor(), Cursor::Text);
        c.event(Event::Down, 0);
        c.event(Event::Up, 0);
        assert_eq!(c.appearance.focus, Some(Target::Field(2)));
        // The field that comes back from the preview has its own height.
        click(&mut c, Target::Format(4));
        click(&mut c, Target::Format(4));
        assert_eq!(tall(&c), first);
    }
    #[test]
    fn pronouns_are_a_part_of_their_own() {
        let face = HANDLE.face();
        let wide = |t: &str| face.width(t) as i32;
        assert_eq!(handle("ada", "", 10), [(0, 0, "@ada".to_owned())]);
        let dot = wide("@ada") + 8;
        let from = dot + wide("·") + 8;
        let parts = |room| handle("ada", "ona/jej lub on/jego", room);
        let [_, (0, at, mark), (0, x, words)] = &parts(500)[..] else {
            panic!("one line")
        };
        assert_eq!((*at, mark.as_str()), (dot, "·"));
        assert_eq!((*x, words.as_str()), (from, "ona/jej lub on/jego"));
        // What does not fit goes on under the handle, but for the first word.
        let room = from as u32 + face.width("ona/jej lub") + 2;
        let lines = parts(room);
        assert_eq!(lines[2].2, "ona/jej lub");
        assert_eq!(lines[3], (1, 0, "on/jego".to_owned()));
        assert_eq!(parts(10)[2].2, "ona/jej");
        let room = from as u32 + face.width("oni-") + 2;
        let lines = handle("ada", "oni-ich", room);
        assert_eq!((&*lines[2].2, &*lines[3].2), ("oni-", "ich"));
    }
    #[test]
    fn a_previewed_bio_takes_its_lines_and_the_space_of_its_own_box() {
        type Paint = fn(&ChatScene, &mut Surface, Rect);
        const SAID: &str = "Lubię nocne spacery";
        for (w, h) in [(320, 700), (1280, 800)] {
            let mut c = sheet(w, h);
            c.appearance.profile.preview = true;
            // The face, the card's bio, the first field and the form's bio.
            let mut lay = |lines: usize| {
                c.appearance.profile.fields[2].body = vec![SAID; lines].join("\n");
                let l = c.settings_layout();
                let place = |card: bool| {
                    let place = l.decor.iter().find_map(|d| match d {
                        Decor::Card(r) if card => Some(*r),
                        Decor::Bio(r) if !card => Some(*r),
                        _ => None,
                    });
                    place.unwrap()
                };
                let face = rect(&c, Target::Picture(Picture::Avatar));
                let field = rect(&c, Target::Field(0));
                (face, place(true), field, place(false))
            };
            let (one, eight) = (lay(1), lay(8));
            // The words end 6 px under the face, the card has 10 px more
            // over the bio, and it grows by lines of 21.
            let (face, card, field, row) = one;
            assert_eq!(card.y, face.y + face.height as i32 + 16, "{w}");
            assert_eq!((card.height, eight.1.height), (21, 8 * 21), "{w}");
            assert_eq!(eight.2.y - field.y, 7 * 21, "{w}");
            // The form's box is 120 high until its lines of 21.7 need more
            // than that leaves between 12 px on each side.
            assert_eq!(row.height, 120 - 24, "{w}");
            assert!((173..=174).contains(&eight.3.height), "{w}: {:?}", eight.3);
            // Both draw from the top of their place, as the pane sets lines.
            let both: [(Paint, Words); 2] = [
                (ChatScene::paint_card_bio, CARD_BIO),
                (ChatScene::paint_bio_preview, BIO_ROW),
            ];
            for (paint, how) in both {
                let (mut drawn, mut set) = (Surface::new(200, 200), Surface::new(200, 200));
                paint(&c, &mut drawn, Rect::new(4, 3, 190, 190));
                for (y, line) in how.lines(&[SAID; 8].join("\n"), px(3), 190) {
                    how.face().draw(&mut set, 4, y, line, BODY);
                }
                assert!(drawn.pixels() == set.pixels(), "{w}");
            }
        }
    }
    #[test]
    fn a_refused_avatar_is_told_between_the_face_and_the_name() {
        for (w, h) in [(1280, 800), (390, 844), (320, 700)] {
            let mut c = sheet(w, h);
            let face = rect(&c, Target::Picture(Picture::Avatar));
            c.frame_avatar("notes.txt".into(), || {});
            let l = c.settings_layout();
            let text = |red: bool| {
                let ink = if red { RED } else { INK };
                l.decor.iter().find_map(|d| match d {
                    Decor::Text(x, y, _, text, _, c)
                        if *c == ink && y.top(14, 1.) < face.y + 90 =>
                    {
                        Some((*x, text.len() as u32))
                    }
                    _ => None,
                })
            };
            let (said, name) = (text(true).unwrap(), text(false).unwrap());
            assert_eq!(said.0, face.x + 64 + 14, "{w}");
            assert!(name.0 > said.0 + 14 && name.0 < l.view.x + l.view.width as i32);
            let tree = crate::accessibility::Snapshot::new(1., None, Some(&c));
            let told = |i: &crate::accessibility::Item| {
                i.node.value() == Some(web!("avatar.format"))
                    || i.node.label() == Some(web!("avatar.format"))
            };
            assert!(tree.items.iter().any(told), "{w}");
            c.draw(&mut Surface::recorder(w, h));
        }
    }
}
