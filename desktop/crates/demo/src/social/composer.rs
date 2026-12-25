mod grid;
use super::emoji::EMOJI;
use super::*;
use crate::composer::chips;
use crate::editor::Clicks;
pub(crate) use grid::{EmojiStop, Place as EmojiPlace};
use grid::{Grid, Ink};
const GROUPS: [&str; 10] = ["🧩", "😀", "👋", "🐾", "🍔", "⚽", "✈️", "💡", "💠", "🏳️"];
/// The one section of a search.
const RESULTS: usize = 10;
/// The section of what this device picked last, before the server's own.
const RECENT: usize = 11;
/// Its mark on the rail.
const RECENT_MARK: &str = "🕘";
fn fold(s: &str) -> String {
    s.trim()
        .trim_matches(':')
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'ą' => 'a',
            'ć' => 'c',
            'ę' => 'e',
            'ł' => 'l',
            'ń' => 'n',
            'ó' => 'o',
            'ś' => 's',
            'ź' | 'ż' => 'z',
            other => other,
        })
        .collect()
}
#[derive(Default)]
pub(super) struct Composer {
    nonce: String,
    shown: bool,
    emoji: Vec<String>,
    /// What this device picked last, newest first (`readRecentEmoji`).
    recent: Vec<String>,
    scroll: usize,
    /// The way the list glides to get there: a category's, none otherwise.
    glide: i32,
    /// How far the categories are scrolled.
    rail: i32,
    text: Draft,
    /// What an input method composes in the search.
    ime: String,
    /// The marked tile, by its place in the list. It is where the arrows go
    /// on from, and what the foot names.
    cursor: usize,
    /// The pointer, for what comes under it as the list scrolls.
    at: Option<(i32, i32)>,
    /// The keys moved the focus last, so its outline shows.
    keys: bool,
    /// The keys are in the field the grid stands over, not in the grid.
    away: bool,
}
impl Composer {
    pub fn open(&self) -> bool {
        self.shown
    }
    pub fn emoji(&mut self, values: Vec<String>) {
        self.emoji = values;
        self.nonce = stellarr_client::new_message_id();
        self.shown = true;
        self.scroll = 0;
        self.glide = 0;
        self.cursor = 0;
    }
    /// The grid shows `list` as its recents from now on.
    pub(super) fn recent(&mut self, list: &[String]) {
        self.recent = list.to_vec();
    }
    /// The recents there are tiles for.
    fn recents(&self) -> impl Iterator<Item = &String> {
        self.recent.iter().filter(|v| self.cell_of(v).is_some())
    }
    /// The emoji on tile `id`, and whether the tile is one of the recents.
    fn on_tile(&self, id: usize) -> Option<(bool, String)> {
        if let Some(row) = EMOJI.get(id) {
            return Some((false, row.0.to_owned()));
        }
        let k = id - EMOJI.len();
        Some(match self.emoji.get(k) {
            Some(name) => (false, name.clone()),
            None => (true, self.recents().nth(k - self.emoji.len())?.clone()),
        })
    }
    /// The tile that shows it now.
    fn tile_of(&self, (recent, value): &(bool, String)) -> Option<usize> {
        if !recent {
            return self.cell_of(value);
        }
        let k = self.recents().position(|v| v == value)?;
        Some(EMOJI.len() + self.emoji.len() + k)
    }
    /// The cell of emoji `value`: the server's own by its code, or the
    /// table's by its glyph, with or without the emoji presentation mark.
    fn cell_of(&self, value: &str) -> Option<usize> {
        let plain = |s: &str| s.replace('\u{fe0f}', "");
        self.emoji
            .iter()
            .position(|n| n == value)
            .map(|k| EMOJI.len() + k)
            .or_else(|| {
                let v = plain(value);
                EMOJI.iter().position(|r| r.0 == value || plain(r.0) == v)
            })
    }
    /// The search with what is composed in it, which is looked for at once.
    fn written(&self) -> std::borrow::Cow<'_, Draft> {
        self.text.composing(&self.ime).0
    }
    fn items(&self) -> Vec<(usize, String)> {
        match fold(&self.written().body) {
            q if self.shown && !q.is_empty() => {
                let mut hits = Vec::new();
                // The words of `terms` count before those of the name.
                let mut add = |i, value: &str, code: &str, all: String| {
                    if let Some(at) = all.find(&q) {
                        let rank = if code == q {
                            0
                        } else if at == 0 {
                            1
                        } else if all[..at].ends_with(' ') {
                            2
                        } else {
                            3
                        };
                        hits.push((rank, i, value.to_owned()));
                    }
                };
                for (i, name) in self.emoji.iter().enumerate() {
                    let code = fold(name);
                    let all = format!("{} serwer", code.replace('_', " "));
                    add(EMOJI.len() + i, name, &code, all)
                }
                for (i, (value, code, terms, _)) in EMOJI.iter().enumerate() {
                    add(
                        i,
                        value,
                        code,
                        format!("{terms} {}", code.replace('_', " ")),
                    )
                }
                hits.sort_by_key(|r| r.0);
                hits.into_iter().take(120).map(|(_, i, v)| (i, v)).collect()
            }
            _ => vec![],
        }
    }
}
impl ChatScene {
    pub(crate) fn emoji_gallery(&mut self, source: String) {
        let items = self
            .emoji
            .server
            .iter()
            .map(|name| (name.clone(), name.clone()))
            .collect();
        self.gallery(items, &source);
    }
    /// The grid in `rect`. One that `floats` stands over a field or a
    /// message rather than inside a dialog.
    pub(crate) fn emoji_place(&self, rect: Rect, floats: bool) -> EmojiPlace {
        EmojiPlace {
            rect,
            window: (self.geometry.w, self.geometry.h),
            touch: self.shell.coarse,
            floats,
        }
    }
    /// `.emo-pop` over a field: from 768 px of window its corner stands at
    /// `(right, bottom)`; under that it is a sheet in the middle, over the
    /// field until the search takes the keys (`keys`).
    pub(crate) fn emoji_over(&self, (right, bottom): (i32, i32), keys: bool) -> EmojiPlace {
        let (w, h) = (self.geometry.w, self.geometry.h);
        let rect = if w < 768 {
            let under = if keys { 12 } else { 88 };
            let room = w.saturating_sub(24);
            let wide = room.min(if w < 560 { 392 } else { 472 });
            let high = h.saturating_sub(60 + under).min(438);
            Rect::new(
                12 + (room - wide) as i32 / 2,
                h as i32 - under as i32 - high as i32,
                wide,
                high,
            )
        } else {
            let wide = if self.shell.coarse { 472 } else { 392 };
            // A field grown tall, or the chips over it, never push the
            // search out of the window.
            let high = 438.min(h as i32 - 124).min(bottom - 8).max(0);
            Rect::new(right - wide, bottom - high, wide as u32, high as u32)
        };
        self.emoji_place(rect, true)
    }
    pub(crate) fn emoji_ink(&self, s: &mut Surface) -> Ink {
        Ink {
            lit: self.caret_lit(s),
            tones: self.appearance.tones,
            veil: self.role_tint(1, 255),
        }
    }
    /// Where the grid stands over a conversation's field; `keys` says its
    /// search has them.
    pub(crate) fn dm_emoji_place(&self, keys: bool) -> EmojiPlace {
        let a = self.social_area();
        let row = self.dm_row(a.x, a.width);
        let over = self.dm_waiting_reserve() + self.dm_strip(&row).height as i32;
        let foot = row.base().y - over;
        let Some(panel) = self.chat_rect() else {
            let corner = (row.frame.x + row.frame.width as i32, foot);
            return self.emoji_over(corner, keys);
        };
        // The web's is wider than the panel beside a call and loses its left
        // side there. This is a phone's of the panel's width.
        let foot = match (self.geometry.w, keys) {
            (768.., _) => foot,
            (_, true) => panel.height as i32 - 12,
            _ => panel.height as i32 - 88,
        };
        let high = (foot - 60).clamp(0, 438);
        let rect = Rect::new(row.frame.x, foot - high, row.frame.width, high as u32);
        EmojiPlace {
            window: (panel.width, self.geometry.h),
            ..self.emoji_place(rect, true)
        }
    }
    /// What covers the conversation's field or takes it away, and a grid
    /// over it with it.
    pub(crate) fn dm_emoji_shut(&self) -> bool {
        let p = &self.social;
        !self.dm_composing()
            || p.as_code()
            || p.friends.ask.is_some()
            || p.friends.menu.is_some()
            || self.floating()
            || self.rail_only()
    }
    /// The smiley in the conversation's field.
    pub(crate) fn dm_smiley(&self) -> Option<Rect> {
        let a = self.social_area();
        let mut slots = self.dm_row(a.x, a.width).slots.into_iter();
        slots.find(|s| s.0 == Some(Button::Emoji)).map(|s| s.1)
    }
    pub(crate) fn focus_dm_smiley(&mut self) {
        self.focus_on(Button::Emoji)
    }
    /// Where the pointer is on this side.
    pub(crate) fn dm_pointer(&self) -> Option<(i32, i32)> {
        self.social.home.mouse
    }
    /// The pointer went onto the grid.
    pub(crate) fn dm_pointer_covered(&mut self, x: i32, y: i32) {
        self.social.home.mouse = Some((x, y));
        self.social.hover = None;
    }
    /// The grid's search takes the keys.
    pub(crate) fn dm_keys_to_emoji(&mut self) {
        self.social.home.focus = None;
        self.social.home.find = false;
    }
    /// `insertEmoji` into the conversation's draft, which has the keys again
    /// if it is written `on`.
    pub(crate) fn insert_dm_emoji(&mut self, value: &str, on: bool) {
        let p = &mut self.social;
        p.field.insert_apart(value);
        self.talk_rewritten();
        if on {
            self.social.home.focus = None;
            self.give_field_keys(true);
        }
    }
}
#[cfg(test)]
#[track_caller]
pub(super) fn dm_press(scene: &mut ChatScene, b: Button) {
    let rect = scene
        .social_buttons()
        .into_iter()
        .find(|i| i.0 == b)
        .unwrap()
        .1;
    super::tests::click(scene, rect);
}
/// A plain conversation, open, with the caret in its field.
#[cfg(test)]
pub(super) fn dm_plain(w: u32, h: u32) -> ChatScene {
    use super::tests::{chat, page, state};
    use stellarr_client::social::Encryption;
    let mut scene = chat();
    scene.resize(w, h);
    scene.open_social();
    scene.take_action();
    let mut list = state();
    list.conversations[0].encryption = Some(Encryption {
        state: "off".into(),
        requested_by_id: None,
        enabled_at: None,
        current_epoch_id: None,
    });
    scene.social_result(View::Conversation(list, "dm".into(), page(false)));
    scene.give_field_keys(true);
    scene
}
/// The author's messages: two waiting for "dm", one failed there, one
/// for another conversation and one for a channel.
#[cfg(test)]
pub(super) fn dm_rows() -> Vec<stellarr_client::chat_ops::agenda::Scheduled> {
    use stellarr_client::chat_ops::agenda::{Destination, Scheduled, clock};
    let row = |id: &str, to: Option<&str>, state: &str, days: i64| {
        let now = clock::Timestamp::now().as_millisecond();
        Scheduled {
            reply_to_message_id: None,
            attachments: vec![],
            failure: None,
            id: id.into(),
            content: Some(format!("Słowa {id}")),
            send_at: clock::Timestamp::from_millisecond(now + days * 86_400_000)
                .unwrap()
                .to_string(),
            state: state.into(),
            target: Destination {
                kind: if to.is_some() {
                    "conversation"
                } else {
                    "channel"
                }
                .into(),
                channel_name: to.is_none().then(|| "ogólny".into()),
                server_name: None,
                conversation_id: to.map(Into::into),
                channel_id: to.is_none().then(|| "c0".into()),
                server_id: to.is_none().then(|| "s".into()),
                elsewhere: false,
                channel_index: to.is_none().then_some(0),
            },
        }
    };
    vec![
        row("a", Some("dm"), "pending", 2),
        row("b", Some("dm"), "pending", 1),
        row("f", Some("dm"), "failed", -1),
        row("o", Some("other"), "pending", 1),
        row("c", None, "pending", 1),
    ]
}
/// The grid stands on the message row, which keeps its look and its draft;
/// the keyboard is the search field's meanwhile.
#[test]
fn the_message_row_stays_under_the_emoji_grid() {
    let mut scene = dm_plain(1280, 800);
    scene.event(Event::Text("Cześć".into()), 0);
    let row = |scene: &ChatScene| {
        let a = scene.social_area();
        scene.dm_row(a.x, a.width).frame
    };
    let (before, pastes) = (row(&scene), scene.dm_pastes());
    assert!(scene.dm_composing() && pastes);
    dm_press(&mut scene, Button::Emoji);
    assert!(scene.emoji.is_open() && scene.dm_composing());
    assert_eq!(row(&scene), before);
    assert!(!scene.dm_pastes(), "a paste is for the search");
    scene.event(Event::Text("serce".into()), 0);
    assert_eq!(scene.social.field.body, "Cześć");
    // A tall draft lifts the grid with it; on a phone the grid is a sheet
    // over the row, and nothing of the row shows under it.
    for w in [1280, 900, 800, 700, 360] {
        let mut scene = dm_plain(w, 800);
        scene.event(Event::Text("Raz\nDwa\nTrzy".into()), 0);
        let row = row(&scene);
        assert!(row.height > 90, "{w}: {row:?}");
        dm_press(&mut scene, Button::Emoji);
        let grid = scene.field_emoji_place().rect;
        let foot = grid.y + grid.height as i32;
        if w < 768 {
            assert!(foot >= row.y + row.height as i32, "{w}");
        } else {
            assert_eq!(foot, row.y, "{w}");
        }
        assert!(grid.y >= room::HEAD, "{w}");
    }
    // The files stand between the grid and the field.
    let mut scene = dm_plain(1280, 800);
    scene.event(Event::Drop("a.png".into()), 0);
    files::all_up(&mut scene);
    dm_press(&mut scene, Button::Emoji);
    let a = scene.social_area();
    let strip = scene.dm_strip(&scene.dm_row(a.x, a.width));
    let grid = scene.field_emoji_place().rect;
    let foot = grid.y + grid.height as i32;
    assert!(strip.height > 0 && foot == row(&scene).y - strip.height as i32);
}

/// The grid is no dialog: several emoji go in a row, the field has the keys
/// after the first, and a press beside it lands. On a phone it only closes.
#[test]
fn a_press_beside_the_emoji_over_a_conversation_lands() {
    for (w, beside) in [(1280, Button::Browse), (400, Button::Drawer)] {
        let mut scene = dm_plain(w, 800);
        dm_press(&mut scene, Button::Emoji);
        for written in ["😀 ", "😀 😀 "] {
            let tiles = scene.emoji.tiles(scene.field_emoji_place());
            let (_, r) = tiles.into_iter().find(|t| t.0 == "😀").unwrap();
            super::tests::click(&mut scene, r);
            assert_eq!(scene.social.field.body, written, "{w}");
        }
        scene.event(Event::Text("ok".into()), 0);
        assert_eq!(scene.social.field.body, "😀 😀 ok", "{w}");
        assert!(scene.emoji.is_open() && scene.dm_pastes(), "{w}");
        dm_press(&mut scene, beside);
        assert!(!scene.emoji.is_open(), "{w}");
        assert_eq!(scene.plus_open(), w == 1280, "{w}");
        assert!(!scene.social.home.drawer, "{w}");
    }
}

#[test]
fn a_conversation_bar_opens_its_scheduled_messages_in_the_shared_list() {
    use stellarr_client::live::{Page as Read, Read as Ask, Target};
    crate::language::sign_in(crate::language::Locale::Pl);
    let mut scene = dm_plain(960, 640);
    let shown = |scene: &ChatScene| {
        scene
            .social_buttons()
            .into_iter()
            .find(|b| b.0 == Button::ShowScheduled)
            .map(|b| b.1)
    };
    let bottom = scene.social_area().bottom;
    assert!(shown(&scene).is_none());
    let account = |scene: &mut ChatScene, rows| {
        let read = Ask {
            target: Target::AccountQueue,
            nonce: String::new(),
            user: "Leon".into(),
            server: "Klub".into(),
            channel: "ogólny".into(),
        };
        let channels = ["ogólny".to_string(), "podróże".to_string()];
        let view = stellarr_client::chat_ops::agenda::View::AccountQueue(rows);
        scene.refreshed(&channels, read, Ok(Read::Agenda(view)));
    };
    account(&mut scene, dm_rows());
    // Pending ones for this conversation; the bar lifts the conversation.
    assert_eq!(scene.dm_waiting().map(|w| w.count), Some(2));
    assert_eq!(scene.social_area().bottom, bottom - 35);
    let show = shown(&scene).expect("the bar's button");
    let field = scene.dm_probe().0;
    assert!(show.y < field.y && show.y + show.height as i32 > field.y - 35);
    // It comes before the field's plus, as in the web's order.
    let order: Vec<_> = scene.social_buttons().into_iter().map(|b| b.0).collect();
    let at = |b: Button| order.iter().position(|o| *o == b).unwrap();
    assert!(at(Button::ShowScheduled) < at(Button::Browse));
    super::tests::click(&mut scene, show);
    // The channels' dialog, narrowed to this conversation, failed included;
    // nothing is read, the author's list is at hand.
    assert!(scene.take_action().is_none());
    let rows = |scene: &ChatScene| {
        let (only, ids) = scene.scheduled_list().unwrap();
        assert_eq!(only, Some("dm"));
        ids.into_iter().map(String::from).collect::<Vec<_>>()
    };
    assert_eq!(rows(&scene), ["b", "a", "f"]);
    let mut surface = Surface::new(960, 640);
    scene.draw(&mut surface);
    // A change elsewhere reaches the open list and the bar from the hub.
    scene.hear_scheduled(stellarr_client::live::Queued::Removed("a".into()));
    assert_eq!(rows(&scene), ["b", "f"]);
    assert_eq!(scene.dm_waiting().map(|w| w.count), Some(1));
    // Escape closes it over the conversation, which stays.
    scene.event(Event::Key(Key::Escape), 0);
    assert!(!scene.tools.is_open());
    assert!(scene.social.open);
    // An encrypted conversation holds nothing for later: no bar.
    use super::tests::{page, state};
    scene.social_result(View::Conversation(state(), "dm".into(), page(true)));
    assert_eq!(scene.dm_waiting(), None);
    assert!(shown(&scene).is_none());
}
#[test]
#[ignore = "writes direct message bar previews to STELLARR_PREVIEW_DIR"]
fn preview_direct_message_bar() {
    use stellarr_client::live::{Page as Read, Read as Ask, Target};
    for (w, h) in [(960, 640), (420, 760)] {
        let mut scene = dm_plain(w, h);
        let read = Ask {
            target: Target::AccountQueue,
            nonce: String::new(),
            user: "Leon".into(),
            server: "Klub".into(),
            channel: "ogólny".into(),
        };
        let view = stellarr_client::chat_ops::agenda::View::AccountQueue(dm_rows());
        scene.refreshed(&["ogólny".into()], read, Ok(Read::Agenda(view)));
        let mut surface = Surface::new(w, h);
        scene.draw(&mut surface);
        crate::room_header::preview(&surface, &format!("dm-bar-{w}"));
        scene.show_dm_scheduled();
        let mut surface = Surface::new(w, h);
        scene.draw(&mut surface);
        crate::room_header::preview(&surface, &format!("dm-bar-list-{w}"));
    }
}
/// Where a grid stands in a dialog too narrow to have it beside its button.
pub(crate) fn foot_of(dialog: Rect) -> Rect {
    let w = dialog.width.saturating_sub(24).min(392);
    let h = dialog.height.saturating_sub(24).min(438);
    let end = |at: i32, room: u32, size: u32| at + room as i32 - size as i32 - 12;
    Rect::new(
        end(dialog.x, dialog.width, w),
        end(dialog.y, dialog.height, h),
        w,
        h,
    )
}
/// A message field with a grid over it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum EmojiField {
    /// The channel's or a thread's.
    Room(chips::Place),
    /// The conversation's with this id.
    Direct(String),
}
/// An emoji grid over a message's field, or over any other field or button.
#[derive(Default)]
pub(crate) struct EmojiPicker {
    panel: Box<Panel>,
    server: Vec<String>,
    recent: Vec<String>,
    preview: Option<String>,
    /// The message field it writes in. Such a grid stays open after a pick,
    /// for several in a row; the others take one.
    field: Option<EmojiField>,
    /// Opened by a finger: picking does not call the keyboard up.
    touch: bool,
}
impl EmojiPicker {
    pub fn take_preview(&mut self) -> Option<String> {
        self.preview.take()
    }
    /// Opens for one pick, with the keys in its search.
    pub fn open(&mut self) {
        self.close();
        *self.panel = Default::default();
        self.panel.extra.emoji(self.server.clone());
        self.panel.extra.recent(&self.recent);
    }
    /// Opens over `field`, for as many picks as it is given.
    pub(crate) fn open_over(&mut self, field: EmojiField, touch: bool) {
        self.open();
        self.field = Some(field);
        self.touch = touch;
        self.panel.extra.away = touch;
    }
    /// The field an open grid writes in.
    pub(crate) fn field(&self) -> Option<&EmojiField> {
        self.field.as_ref().filter(|_| self.is_open())
    }
    /// Whether the keys are in the field and not in the grid over it.
    pub(crate) fn away(&self) -> bool {
        self.panel.extra.away
    }
    /// Whether the search has the keys.
    pub(crate) fn searching(&self) -> bool {
        self.is_open() && !self.away() && self.panel.home.focus.is_none()
    }
    /// Whether an input method composes in the search and has the keys.
    pub(crate) fn composing(&self) -> bool {
        !self.panel.extra.ime.is_empty()
    }
    /// What the pointer on it would press.
    pub(crate) fn cursor(&self) -> Option<Cursor> {
        self.panel.cursor()
    }
    /// Whether a press on the grid is not over yet.
    pub(crate) fn pressed(&self) -> bool {
        self.panel.pressed.is_some()
    }
    /// What this device picked last. An open grid shows it at once.
    pub(crate) fn recent(&mut self, list: &[String]) {
        self.recent = list.to_vec();
        self.panel.extra.recent(list);
    }
    pub fn is_open(&self) -> bool {
        self.panel.extra.open()
    }
    /// Closes the grid as its back button does.
    pub fn close(&mut self) {
        self.preview = None;
        self.field = None;
        self.panel.extra = Composer::default();
    }
    /// The server's emoji, read again. The same list leaves an open grid as
    /// it is; with another a press goes along with the emoji it is on.
    pub fn server(&mut self, names: Vec<String>) {
        if self.server == names {
            return;
        }
        self.server = names;
        if self.is_open() {
            let tiles = &mut self.panel.extra;
            let held = match self.panel.pressed {
                Some(Button::Item(id)) => tiles.on_tile(id),
                _ => None,
            };
            tiles.emoji.clone_from(&self.server);
            if let Some(Button::Item(_)) = self.panel.pressed {
                let tile = held.and_then(|held| tiles.tile_of(&held));
                self.panel.pressed = tile.map(Button::Item);
            }
            self.panel.hover = None;
            self.panel.home.focus = None;
        }
    }
    pub fn draw(
        &self,
        s: &mut Surface,
        place: EmojiPlace,
        ink: &Ink,
        icons: &stellarr_client::images::emoji::Catalog,
    ) {
        if self.is_open() {
            Grid::new(&self.panel, place).draw(s, &self.panel, ink, icons)
        }
    }
    /// The tiles the grid in `place` shows, and how far it is scrolled.
    #[cfg(test)]
    pub(crate) fn tiles(&self, place: EmojiPlace) -> Vec<(&'static str, Rect)> {
        let grid = Grid::new(&self.panel, place);
        let of = |(b, r, _): &(Button, Rect, _)| match b {
            Button::Item(i) => Some((EMOJI.get(grid.cell(*i))?.0, *r)),
            _ => None,
        };
        grid.buttons.iter().filter_map(of).collect()
    }
    #[cfg(test)]
    pub(crate) fn scrolled(&self) -> usize {
        self.panel.extra.scroll
    }
    /// The caret in the search, for the input method's window.
    pub(crate) fn caret(&self, place: EmojiPlace) -> (i32, i32) {
        Grid::new(&self.panel, place).caret(&self.panel)
    }
    /// One where no press counts on from another.
    #[cfg(test)]
    pub(crate) fn event(&mut self, e: &Event, place: EmojiPlace) -> Option<String> {
        self.input(e, place, &mut Clicks::default())
    }
    pub(crate) fn input(
        &mut self,
        e: &Event,
        place: EmojiPlace,
        clicks: &mut Clicks,
    ) -> Option<String> {
        if !self.is_open() {
            return None;
        }
        let p = &mut self.panel;
        let grid = Grid::new(p, place);
        match grid.event(p, e, clicks)? {
            Button::Preview(code) => self.preview = Some(code),
            Button::Back => self.close(),
            Button::Item(i) => {
                let i = grid.cell(i);
                let value = EMOJI
                    .get(i)
                    .map(|p| p.0.to_owned())
                    .or_else(|| p.extra.emoji.get(i.saturating_sub(EMOJI.len())).cloned())?;
                if self.field.is_none() {
                    self.close();
                    return Some(value);
                }
                // It leads the recents at once, and what is in sight stays.
                p.extra.recent.retain(|v| *v != value);
                p.extra.recent.insert(0, value.clone());
                grid.hold(p);
                // The field has the keys again, for what is written next.
                if !self.touch {
                    p.extra.away = true;
                    p.home.focus = None;
                }
                return Some(value);
            }
            _ => {}
        }
        None
    }
}
