//! The web's profile pane: the card other people see, then the name, pronouns
//! and bio, which save together from a bar at the foot of the pane.
use super::pane::{Decor, Item, Layout, Pane, Target};
use super::*;
use std::path::PathBuf;
use stellarr_client::chat_ops::admin::{
    Account, Panel, Request,
    assets::{self, Picture},
};
use stellarr_client::chat_ops::{Op, ResultView};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, centred};

/// The API's limits in UTF-16 units, the unit the web's fields count in.
const LIMITS: [usize; 3] = [64, 32, 2000];
/// The bio editor: toolbar, text and the hint and counter under it.
const TOOLS: u32 = 40;
const AREA: u32 = 150;
const FOOT: u32 = 26;
/// How long the bar keeps saying "Saved", as on the web.
const FLASH_MS: u64 = 1500;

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
    pub saved: bool,
    saved_until: Option<u64>,
    /// A try to leave met unsaved changes.
    pub blocked: bool,
    /// How many did, to shake the save bar at each.
    pub nudges: u32,
    pub error: Option<&'static str>,
    /// The picture the file dialog was opened for.
    pub browsing: Option<Picture>,
    /// The bio shows as the card will, instead of its editor.
    pub preview: bool,
    /// The emoji grid is open for the bio.
    pub emoji: bool,
    /// The account's default scene, and its pixels at the size last shown.
    scene: Option<stellarr_client::images::Scene>,
    banner: std::cell::RefCell<Option<(u32, u32, Vec<u8>)>>,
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
    pub fn open(&mut self, me: &str) {
        self.reset();
        self.saved = false;
        self.saved_until = None;
        self.browsing = None;
        self.preview = false;
        self.emoji = false;
        if self.scene.is_none() {
            self.scene = stellarr_client::images::default_scene(me);
        }
    }
    /// The default scene cropped to the card, made again only when the card
    /// changes size, so the banner is never stretched from a small copy.
    fn banner(&self, w: u32, h: u32) -> Option<std::cell::Ref<'_, [u8]>> {
        let fresh = matches!(&*self.banner.borrow(), Some((bw, bh, _)) if (*bw, *bh) == (w, h));
        if !fresh {
            let pixels = self.scene.as_ref().and_then(|s| s.fill(w, h));
            *self.banner.borrow_mut() = pixels.map(|p| (w, h, p));
        }
        std::cell::Ref::filter_map(self.banner.borrow(), |b| b.as_ref().map(|b| &b.2[..])).ok()
    }
    pub fn close(&mut self) {
        self.blocked = false;
        self.saved = false;
        self.browsing = None;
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
fn nth_char(body: &str, from: usize, to: usize, n: usize) -> usize {
    body[from..to]
        .char_indices()
        .nth(n)
        .map_or(to, |(i, _)| from + i)
}
/// Up and Down move between the bio's written lines, keeping the column.
fn line_move(d: &mut Draft, up: bool, extend: bool) {
    let b = &d.body;
    let start = b[..d.caret].rfind('\n').map_or(0, |i| i + 1);
    let column = b[start..d.caret].chars().count();
    let target = if up {
        if start == 0 {
            0
        } else {
            let prev = b[..start - 1].rfind('\n').map_or(0, |i| i + 1);
            nth_char(b, prev, start - 1, column)
        }
    } else {
        match b[d.caret..].find('\n') {
            None => b.len(),
            Some(offset) => {
                let next = d.caret + offset + 1;
                let end = b[next..].find('\n').map_or(b.len(), |o| next + o);
                nth_char(b, next, end, column)
            }
        }
    };
    d.anchor = extend.then_some(d.anchor.unwrap_or(d.caret));
    d.caret = target;
}
/// Where a field's text sits inside its box.
pub(super) fn text_rect(target: Target, r: Rect) -> Rect {
    if target == Target::Field(2) {
        Rect::new(
            r.x + 12,
            r.y + 12,
            r.width.saturating_sub(24),
            r.height.saturating_sub(20),
        )
    } else {
        Rect::new(
            r.x + 14,
            r.y + (r.height as i32 - 22) / 2,
            r.width.saturating_sub(28),
            22,
        )
    }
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
        // A wallpaper chosen meanwhile waited for the sheet's one request.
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
                self.ask_next();
                return None;
            }
            let p = &mut self.appearance.profile;
            let saving = std::mem::take(&mut p.saving);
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
                ResultView::Error(e) => {
                    p.error = Some(if saving {
                        web!("account.profileSaveFailed")
                    } else {
                        language::worker_message(e)
                    })
                }
                _ => unreachable!(),
            }
            self.ask_next();
            return None;
        }
        // A picture confirmed in the dialog above the sheet returns to it.
        if self.appearance.open
            && self.active == i
            && self.picture_dialog()
            && let ResultView::Admin(Panel::Account(a)) = result
        {
            self.close_tools();
            self.take_account(a);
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
    /// The picture a file was chosen for in the sheet, with its current
    /// address, which the server checks before replacing it.
    pub(crate) fn settings_picture(&mut self) -> Option<(Picture, Option<String>)> {
        if !self.appearance.open || self.tools.is_open() {
            return None;
        }
        let p = &mut self.appearance.profile;
        let kind = p.browsing.take()?;
        let a = p.account.as_ref()?;
        Some((kind, kind.url(a).map(str::to_owned)))
    }
    /// Opens the crop card for a new avatar, or says why the file is none.
    pub(crate) fn frame_avatar(&mut self, path: PathBuf, wake: impl FnOnce() + Send + 'static) {
        let refused = self.crop_picture(assets::Place::Avatar, path, wake).err();
        self.appearance.profile.error = refused;
    }
    pub(crate) fn settings_tick(&mut self, now: u64) -> bool {
        let p = &mut self.appearance.profile;
        if !p.saved {
            return false;
        }
        match p.saved_until {
            None => {
                p.saved_until = Some(now + FLASH_MS);
                false
            }
            Some(until) if now >= until => {
                p.saved = false;
                p.saved_until = None;
                true
            }
            _ => false,
        }
    }
    pub(crate) fn settings_deadline(&self) -> Option<u64> {
        let p = &self.appearance.profile;
        p.saved.then(|| p.saved_until.unwrap_or(0))
    }
    pub(super) fn profile_action(&mut self, target: Target) {
        let p = &mut self.appearance.profile;
        match target {
            Target::Reload => self.load_profile(),
            Target::Revert => p.reset(),
            Target::Commit => self.save_profile(),
            Target::Format(kind) => self.format_bio(kind),
            Target::Picture(kind) if p.account.is_some() => {
                p.browsing = Some(kind);
                self.action = Some(Action::BrowseImage);
            }
            Target::Unpicture(kind) => {
                if let Some(url) = p.account.as_ref().and_then(|a| kind.url(a)) {
                    let url = url.to_owned();
                    self.confirm_picture(kind, Some(url), None)
                }
            }
            _ => {}
        }
    }
    fn save_profile(&mut self) {
        let p = &mut self.appearance.profile;
        if p.waiting.is_some() || !p.dirty() {
            return;
        }
        let [name, pronouns, bio] = p.fields.each_ref().map(|d| d.body.trim().to_owned());
        if name.is_empty() {
            p.error = Some(tr!(
                "Wpisz nazwę wyświetlaną.",
                "Enter a display name.",
                "Anzeigenamen eingeben."
            ));
            self.appearance.focus = Some(Target::Field(0));
            return;
        }
        p.error = None;
        p.blocked = false;
        p.saving = true;
        p.waiting = Some(self.active);
        self.action = Some(Action::Chat(
            self.active,
            Op::Admin(Request::Profile {
                display_name: name,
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
        let d = &mut p.fields[2];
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
        d.anchor = Some(sel.start + mark.start);
        d.caret = sel.start + mark.end;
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
    }
    fn switch_bio_preview(&mut self) {
        let p = &mut self.appearance.profile;
        if p.account.is_none() {
            return;
        }
        p.preview = !p.preview;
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
    /// Where the grid sits: under the toolbar, or above it when the sheet has
    /// more room there. The area is the one the grid places itself in, with
    /// its desktop margins (20 to the right, 66 below) around it.
    fn bio_picker_area(&self) -> Option<Rect> {
        let l = self.settings_layout();
        let at = |k| l.items.iter().find(|i| i.target == Target::Format(k));
        let (first, tool) = (at(0)?.rect, at(3)?.rect);
        let d = l.dialog;
        let (w, side) = (392, 12);
        if d.width < w + 2 * side {
            // A phone's grid fills the foot of the sheet.
            return Some(d);
        }
        let x = first.x.min(d.x + d.width as i32 - w as i32 - side as i32);
        let below = d.y + d.height as i32 - side as i32 - (tool.y + tool.height as i32 + 6);
        let above = tool.y - 6 - (d.y + side as i32);
        let (y, h) = if below >= 300.min(above) {
            let h = below.clamp(0, 438);
            (tool.y + tool.height as i32 + 6, h)
        } else {
            let h = above.clamp(0, 438);
            (tool.y - 6 - h, h)
        };
        // A toolbar scrolled away still leaves the grid inside the sheet.
        let h = h.min(d.height as i32 - 2 * side as i32).max(0);
        let y = y.clamp(d.y + side as i32, d.y + d.height as i32 - side as i32 - h);
        Some(Rect::new(x - 188, y - 14, 600, h as u32 + 80))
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
        if let Some(value) = self.emoji.event(e, area) {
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
        let d = &mut p.fields[2];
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
            self.emoji.draw(s, area, &self.images.emoji)
        }
    }
    /// The bio being written, laid out as profile cards lay it out.
    fn card_bio(&self, width: u32) -> inline::profile::Profile {
        let bio = self.appearance.profile.fields[2].body.trim();
        inline::profile::Profile::new(width, &self.images.emoji, None, Some(bio), None)
    }
    pub(super) fn paint_card_bio(&self, s: &mut Surface, r: Rect) {
        self.card_bio(r.width).layout(r.x, r.y, Some(s), None);
    }
    /// The bio as the card will show it, in place of its editor.
    pub(super) fn paint_bio_preview(&self, s: &mut Surface, boxed: Rect) {
        s.border(boxed, 8, 1, LINE);
        let area = Rect::new(boxed.x, boxed.y + TOOLS as i32 + 1, boxed.width, AREA - 1);
        let text = text_rect(Target::Field(2), area);
        let bio = self.appearance.profile.fields[2].body.trim();
        if bio.is_empty() {
            draw(s, text.x, text.y + 1, web!("account.emptyBio"), 14, DIM);
            return;
        }
        let lines = self.card_bio(text.width);
        s.with_clip(area, |s| {
            lines.layout(text.x, text.y - 4, Some(s), None);
        });
    }
    /// Typing in a field. Handled before focus moves, so arrows move the caret.
    pub(super) fn profile_key(&mut self, e: &Event) -> bool {
        let Some(Target::Field(i)) = self.appearance.focus else {
            return false;
        };
        if self.appearance.profile.account.is_none() || i == 2 && self.appearance.profile.preview {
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
            Event::Preedit(value) => {
                self.preedit = value.clone();
                return true;
            }
            _ => {}
        }
        let p = &mut self.appearance.profile;
        let d = &mut p.fields[i];
        let before = d.body.clone();
        match e {
            Event::Text(text) => {
                self.preedit.clear();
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
            Event::Key(k @ (Key::Up | Key::Down)) | Event::Extend(k @ (Key::Up | Key::Down)) => {
                let extend = matches!(e, Event::Extend(_));
                if bio {
                    line_move(d, *k == Key::Up, extend)
                } else {
                    d.move_key(if *k == Key::Up { Key::Home } else { Key::End }, extend)
                }
            }
            Event::Key(k) | Event::Extend(k)
                if matches!(
                    k,
                    Key::Home | Key::End | Key::Left | Key::Right | Key::Delete | Key::Backspace
                ) =>
            {
                d.move_key(*k, matches!(e, Event::Extend(_)))
            }
            _ => return false,
        }
        if d.body != before {
            p.edited();
        }
        // The bar can appear under the field; keep the caret's field in view.
        let l = self.settings_layout();
        if let Some(item) = l
            .items
            .iter()
            .find(|it| it.target == Target::Field(i as u8))
        {
            self.appearance.scroll = l.bring(item.rect);
        }
        true
    }
    /// Puts the caret where a field was pressed.
    pub(super) fn point_field(&mut self, item: &Item, x: i32, y: i32) {
        let Target::Field(i) = item.target else {
            return;
        };
        let r = text_rect(item.target, item.rect);
        let d = &mut self.appearance.profile.fields[i as usize];
        if i == 2 {
            d.point_draft(r, x, y)
        } else {
            d.point_single(r, x)
        }
    }
    /// The bar floating over the foot of the pane, while it has something
    /// to say.
    pub(super) fn save_bar(&self, shell: &SettingsShell) -> Option<Rect> {
        let p = &self.appearance.profile;
        if self.appearance.page != Page::Account || !(p.saved || p.dirty()) {
            return None;
        }
        let h = if p.saved {
            48
        } else if shell.phone() {
            112
        } else {
            60
        };
        Some(shell.save_bar(h))
    }
    pub(super) fn bar_items(&self, bar: Rect, narrow: bool) -> Vec<Item> {
        if self.appearance.profile.saved {
            return vec![];
        }
        let save = web!("common.saveChanges");
        let reset = web!("common.reset");
        let (revert, commit) = if narrow {
            let half = bar.width.saturating_sub(32) / 2;
            (
                Rect::new(bar.x + 12, bar.y + 60, half, 40),
                Rect::new(bar.x + 20 + half as i32, bar.y + 60, half, 40),
            )
        } else {
            // As wide as either thing it says, so that it does not move.
            let width = |look, label| Place::Sheet.width(&Button::new(look, label));
            let cw = width(Look::Primary, save).max(width(Look::Primary, web!("common.saving")));
            let rw = width(Look::Quiet, reset);
            let y = bar.y + (bar.height as i32 - 36) / 2;
            let commit = Rect::new(bar.x + bar.width as i32 - 10 - cw as i32, y, cw, 36);
            (Rect::new(commit.x - 8 - rw as i32, y, rw, 36), commit)
        };
        [
            (revert, Target::Revert, reset),
            (commit, Target::Commit, save),
        ]
        .into_iter()
        .map(|(rect, target, label)| Item {
            rect,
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
                p.y + centred(14, 60),
                end,
                text.into(),
                Face::regular(14),
                if failed { RED } else { DIM },
            ));
            p.y += 60;
            if failed {
                let label = tr!("Spróbuj ponownie", "Try again", "Erneut versuchen");
                p.item(
                    Rect::new(p.x + 20, p.y, sheet_button(label), 32),
                    Target::Reload,
                    label,
                );
                p.y += 52;
            }
            p.close();
        }
        pr.account.is_none()
    }
    pub(super) fn profile_pane(&self, p: &mut Pane, narrow: bool) {
        let pr = &self.appearance.profile;
        if self.account_missing(p) {
            return;
        }
        let Some(a) = &pr.account else { return };
        let (x, w, end) = (p.x, p.width, p.end());
        let top = p.y;
        p.open();
        p.item(
            Rect::new(x, top, w, 120),
            Target::Picture(Picture::Banner),
            if Picture::Banner.url(a).is_some() {
                web!("account.changeBackground")
            } else {
                web!("account.addBackground")
            },
        );
        p.item(
            Rect::new(x + 16, top + 98, 72, 72),
            Target::Picture(Picture::Avatar),
            if Picture::Avatar.url(a).is_some() {
                web!("account.changeAvatar")
            } else {
                web!("account.addAvatar")
            },
        );
        let tx = x + 102;
        p.decor.push(Decor::Text(
            tx,
            top + 125,
            end - 16,
            a.display_name.clone().into(),
            Face::new(18, 650),
            INK,
        ));
        let pronouns = pr.fields[1].body.trim();
        let handle = match (a.username.is_empty(), pronouns.is_empty()) {
            (false, false) => format!("@{}  ·  {pronouns}", a.username),
            (false, true) => format!("@{}", a.username),
            _ => pronouns.to_owned(),
        };
        p.decor.push(Decor::Text(
            tx,
            top + 151,
            end - 16,
            handle.into(),
            Face::regular(13),
            DIM,
        ));
        let bio = pr.fields[2].body.trim();
        p.y = top + 186;
        if !bio.is_empty() {
            // As the member card shows it: bold, italic, links and emoji.
            let bw = w.saturating_sub(32);
            let h = self.card_bio(bw).height();
            p.decor
                .push(Decor::Card(Rect::new(x + 16, top + 174, bw, h)));
            p.y = top + 186 + h as i32;
        }
        p.close();
        p.near(10);
        // Removing a picture is rarer than changing one: a quiet row under
        // the card, right-aligned like the web's.
        let mut right = end;
        let mut removable = false;
        for (kind, label) in [
            (Picture::Banner, web!("account.removeBackground")),
            (
                Picture::Avatar,
                tr!("Usuń awatar", "Remove avatar", "Avatar entfernen"),
            ),
        ] {
            if kind.url(a).is_some() {
                let bw = Face::new(13, 550).width(label) + 28;
                right -= bw as i32;
                p.item(
                    Rect::new(right, p.y, bw, 32),
                    Target::Unpicture(kind),
                    label,
                );
                right -= 8;
                removable = true;
            }
        }
        if removable {
            p.y += 46;
        }
        let pad = if narrow { 16 } else { 20 };
        let (ix, iw) = (x + pad, w.saturating_sub(2 * pad as u32));
        let two = self.geometry.w > 760;
        let input = if narrow { 48 } else { 44 };
        p.open();
        let rows = [
            (
                web!("account.displayName"),
                web!("account.displayNameDetail"),
            ),
            (web!("account.pronouns"), web!("account.pronounsDetail")),
            (web!("account.aboutMe"), web!("account.bioDetail")),
        ];
        for (i, (title, detail)) in rows.into_iter().enumerate() {
            if i > 0 {
                p.rule();
            }
            let row = p.y;
            let height = if i == 2 { TOOLS + AREA + FOOT } else { input };
            let lw = if two {
                (iw.saturating_sub(28)) * 4 / 9
            } else {
                iw
            };
            let lines = wrap(detail, 13, lw).count().max(1) as u32;
            let (ty, dy, control) = if two {
                let cx = ix + lw as i32 + 28;
                (
                    row + 27,
                    row + 51,
                    Rect::new(cx, row + 16, iw.saturating_sub(lw + 28), height),
                )
            } else {
                let cy = row + 52 + (19 * lines) as i32;
                (row + 18, row + 40, Rect::new(ix, cy, iw, height))
            };
            p.decor.push(Decor::Text(
                ix,
                ty,
                ix + lw as i32,
                title.into(),
                Face::new(14, 500),
                INK,
            ));
            p.decor.push(Decor::Wrap(
                Rect::new(ix, dy, lw, lines * 19),
                detail.into(),
                Face::regular(13),
                19,
                DIM,
            ));
            if i == 2 {
                self.bio_box(p, control);
            } else {
                p.item(control, Target::Field(i as u8), "");
            }
            p.y = if two {
                (row + 52 + (19 * lines) as i32 + 15).max(control.y + height as i32 + 16)
            } else {
                control.y + height as i32 + 16
            };
        }
        p.close();
        if let Some(error) = pr.error {
            p.near(14);
            let width = p.width.saturating_sub(8);
            let lines = wrap(error, 13, width).count().max(1) as u32;
            p.decor.push(Decor::Wrap(
                Rect::new(p.x + 4, p.y, width, lines * 19),
                error.into(),
                Face::regular(13),
                19,
                RED,
            ));
            p.y += (lines * 19) as i32;
        }
    }
    fn bio_box(&self, p: &mut Pane, r: Rect) {
        let pr = &self.appearance.profile;
        p.decor.push(Decor::Input(r));
        p.decor
            .push(Decor::Rule(Rect::new(r.x, r.y + TOOLS as i32, r.width, 1)));
        for (k, label) in [
            web!("account.bold"),
            web!("account.italic"),
            web!("account.addLink"),
            web!("account.addEmoji"),
        ]
        .into_iter()
        .enumerate()
        {
            p.item(
                Rect::new(r.x + 5 + 32 * k as i32, r.y + 5, 30, 30),
                Target::Format(k as u8),
                label,
            );
        }
        // The preview sits at the toolbar's other end, as on the web.
        p.item(
            Rect::new(r.x + r.width as i32 - 35, r.y + 5, 30, 30),
            Target::Format(4),
            if pr.preview {
                web!("account.backToEditing")
            } else {
                web!("account.showPreview")
            },
        );
        if pr.preview {
            p.decor.push(Decor::Bio(Rect::new(
                r.x,
                r.y,
                r.width,
                TOOLS + AREA + FOOT,
            )));
        } else {
            p.item(
                Rect::new(r.x, r.y + TOOLS as i32 + 1, r.width, AREA - 1),
                Target::Field(2),
                "",
            );
        }
        let foot = r.y + (TOOLS + AREA) as i32 + centred(11, FOOT);
        // `.pf-bio-meta` is 11 px; its count is tabular.
        let count = format!("{}/{}", units(&pr.fields[2].body), LIMITS[2]);
        let digits = Face::regular(11).tabular();
        let cx = r.x + r.width as i32 - 10 - digits.width(&count) as i32;
        p.decor.push(Decor::Text(
            r.x + 10,
            foot,
            cx - 8,
            web!("account.bioFormattingHint").into(),
            Face::regular(11),
            DIM,
        ));
        p.decor
            .push(Decor::Text(cx, foot, cx + 80, count.into(), digits, DIM));
    }
    pub(super) fn paint_save_bar(&self, s: &mut Surface, l: &Layout) {
        let Some(bar) = l.bar else { return };
        let p = &self.appearance.profile;
        self.kit(Place::Sheet, PANEL).bar(s, bar, p.blocked);
        if p.saved {
            icon(s, "tick", bar.x + 18, bar.y + 15, 16, MINT);
            let saved = web!("common.saved");
            Face::new(14, 600).draw(s, bar.x + 41, bar.y + 15, saved, MINT);
            return;
        }
        let end = l
            .items
            .iter()
            .find(|i| i.target == Target::Revert)
            .filter(|_| !l.shell.phone())
            .map_or(bar.x + bar.width as i32 - 12, |i| i.rect.x - 8);
        let (title, detail) = if p.blocked {
            (
                web!("settings.unsaved.blocked"),
                web!("settings.unsaved.blockedDetail"),
            )
        } else {
            (
                web!("settings.unsaved.title"),
                web!("settings.unsaved.detail"),
            )
        };
        view::label_face(
            s,
            bar.x + 18,
            bar.y + 12,
            end,
            title,
            Face::new(14, 600),
            if p.blocked { RED } else { INK },
        );
        view::label(s, bar.x + 18, bar.y + 32, end, detail, 13, DIM);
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
                let boxed = if i == 2 {
                    Rect::new(r.x, r.y - TOOLS as i32 - 1, r.width, TOOLS + AREA + FOOT)
                } else {
                    s.rounded(r, 8, FIELD);
                    r
                };
                let hint = match i {
                    1 => web!("account.pronounsPlaceholder"),
                    2 => web!("account.bioQuestion"),
                    _ => "",
                };
                self.paint_draft(
                    s,
                    text_rect(item.target, r),
                    &p.fields[i as usize],
                    hint,
                    focus,
                    (i != 2).then_some(Control::Query),
                );
                s.border(boxed, 8, 1, if focus { LILAC } else { LINE });
                return true;
            }
            Format(k) => {
                // Formatting waits while the bio shows as the card will.
                let off = p.preview && k < 4;
                let on = k == 3 && p.emoji || k == 4 && p.preview;
                if on {
                    s.rounded(r, 6, SOFT);
                } else if (hot || focus) && !off {
                    s.rounded(r, 6, OVER);
                }
                icon(
                    s,
                    ["bold", "italic", "link", "smiley", "eye"][k as usize],
                    r.x + 6,
                    r.y + 6,
                    18,
                    if off {
                        LINE
                    } else if on {
                        LILAC
                    } else if hot || focus {
                        INK
                    } else {
                        DIM
                    },
                );
            }
            Target::Picture(kind) if kind != Picture::Wallpaper => {
                let account = p.account.as_ref();
                let custom = account.and_then(|a| kind.url(a));
                let veil = hot || focus;
                if kind == Picture::Banner {
                    if let Some(bytes) = p.banner(r.width, r.height) {
                        s.bitmap(r, r.width, r.height, &bytes, false);
                    } else {
                        s.fill(r, SOFT);
                    }
                    if let Some(path) = custom {
                        self.draw_preview_image(s, path, r, false);
                    }
                    if veil {
                        s.fill(r, Color::rgba(0, 0, 0, 140));
                        // `.pf-veil`: 13 px at 550.
                        let face = Face::new(13, 550);
                        let text_w = face.width(item.label) as i32;
                        let cx = r.x + (r.width as i32 - text_w - 26) / 2;
                        icon(s, "camera", cx, r.y + 51, 18, WHITE);
                        face.draw(s, cx + 26, r.y + centred(13, r.height), item.label, WHITE);
                    }
                    s.outside_top_corners(r, 12, PANEL);
                    s.with_clip(r, |s| {
                        s.border(Rect::new(r.x, r.y, r.width, r.height + 24), 12, 1, LINE)
                    });
                } else {
                    s.rounded(
                        Rect::new(r.x - 6, r.y - 6, r.width + 12, r.height + 12),
                        (r.width + 12) / 2,
                        PANEL,
                    );
                    view::avatar(self, s, r.x, r.y, r.width, &self.shell.me_id, None);
                    if veil {
                        s.rounded(r, r.width / 2, Color::rgba(0, 0, 0, 140));
                        icon(
                            s,
                            "camera",
                            r.x + (r.width as i32 - 20) / 2,
                            r.y + (r.height as i32 - 20) / 2,
                            20,
                            WHITE,
                        );
                    }
                }
                if focus {
                    let radius = if kind == Picture::Avatar {
                        r.width / 2
                    } else {
                        12
                    };
                    s.border(r, radius, 2, INK);
                }
                return true;
            }
            _ => return false,
        }
        if focus {
            s.border(r, 8, 2, INK);
        }
        true
    }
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
        // It opens next to the toolbar and inside the sheet.
        let l = c.settings_layout();
        let area = c.bio_picker_area().unwrap();
        let grid = Rect::new(area.x + 188, area.y + 14, 392, area.height - 80);
        assert_eq!(grid.intersection(l.dialog), Some(grid));
        let tool = rect(&c, Target::Format(0));
        assert!(grid.x == tool.x && (grid.y > tool.y || grid.y + 438 < tool.y));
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
        assert_eq!(c.bio_picker_area(), Some(c.settings_layout().dialog));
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
    #[test]
    fn pictures_confirm_above_the_sheet_and_return_to_it() {
        let mut c = sheet(680, 680);
        click(&mut c, Target::Picture(Picture::Banner));
        assert_eq!(c.take_action(), Some(Action::BrowseImage));
        c.image_selected("banner.png".into(), || {});
        assert!(c.tools.is_open() && c.appearance.open);
        // The dialog ends with its send button, then Close.
        let last = c.tool_labels().0.len() - 2;
        c.choose_tool(last);
        assert_eq!(
            c.take_action(),
            Some(Action::Chat(
                0,
                Op::Admin(Request::Picture(
                    Picture::Banner,
                    None,
                    Some("banner.png".into())
                ))
            ))
        );
        let with = ada().with_picture(Picture::Banner, Some("/assets/b"));
        c.chat_result(0, ResultView::Admin(Panel::Account(with)));
        assert!(!c.tools.is_open() && c.appearance.open);
        c.draw(&mut Surface::recorder(680, 680));
        click(&mut c, Target::Unpicture(Picture::Banner));
        assert!(c.tools.is_open());
        // The dialog ends with its send button, then Close.
        let last = c.tool_labels().0.len() - 2;
        c.choose_tool(last);
        assert_eq!(
            c.take_action(),
            Some(Action::Chat(
                0,
                Op::Admin(Request::Picture(
                    Picture::Banner,
                    Some("/assets/b".into()),
                    None
                ))
            ))
        );
        // Cancelling also returns to the sheet.
        c.chat_result(0, ResultView::Admin(Panel::Account(ada())));
        assert!(!c.tools.is_open());
        assert!(
            c.settings_layout()
                .items
                .iter()
                .all(|i| i.target != Target::Unpicture(Picture::Banner))
        );
        // The wallpaper is chosen where the web keeps it, beside its shade.
        c.activate_setting(Target::Nav(Page::Appearance));
        rect(&c, Target::Picture(Picture::Wallpaper));
        c.activate_setting(Target::Picture(Picture::Wallpaper));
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
        assert_eq!(p.error, Some(web!("avatar.format")));
        click(&mut c, Target::Picture(Picture::Avatar));
        c.take_action();
        let file = File::picture(90, 60);
        let path = file.0.clone();
        read(&mut c, |c, wake| c.image_selected(path, wake));
        assert!(c.appearance.profile.error.is_none() && !c.tools.is_open());
        c.event(Event::Tab { reverse: true }, 0);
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
    fn empty_or_failed_saves_keep_the_draft() {
        let mut c = sheet(1280, 800);
        c.appearance.focus = Some(Target::Field(0));
        c.event(Event::Key(Key::SelectAll), 0);
        c.event(Event::Key(Key::Backspace), 0);
        c.event(Event::Key(Key::Submit), 0);
        assert!(c.take_action().is_none() && c.appearance.profile.error.is_some());
        c.event(Event::Text("Ada".into()), 0);
        assert!(c.appearance.profile.error.is_none());
        c.event(Event::Key(Key::Submit), 0);
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(0, Op::Admin(Request::Profile { .. })))
        ));
        c.chat_result(0, ResultView::Error("Brak dostępu."));
        let p = &c.appearance.profile;
        assert_eq!(p.error, Some(web!("account.profileSaveFailed")));
        assert!(p.dirty() && body(&c, 0) == "Ada" && !p.saving);
        c.draw(&mut Surface::recorder(1280, 800));
    }
}
