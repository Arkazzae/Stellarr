mod grid;
use super::emoji::EMOJI;
use super::*;
use grid::Grid;
const GROUPS: [&str; 10] = ["🧩", "😀", "👋", "🐾", "🍔", "⚽", "✈️", "💡", "💠", "🏳️"];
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
    mode: Mode,

    emoji: Vec<String>,
    /// What this device picked last, newest first (`readRecentEmoji`).
    recent: Vec<String>,
    scroll: usize,
    text: Draft,
}
/// The emoji grid. A time for the draft is chosen in the popover over the
/// field (`later`), and what waits is listed in the scheduled dialog the bar
/// over the field opens, as on the web.
#[derive(Default)]
enum Mode {
    #[default]
    Closed,
    Emoji,
}
impl Composer {
    pub fn open(&self) -> bool {
        !matches!(self.mode, Mode::Closed)
    }
    pub fn emoji(&mut self, values: Vec<String>) {
        self.emoji = values;
        self.nonce = stellarr_client::new_message_id();
        self.mode = Mode::Emoji;
        self.scroll = 0;
    }
    /// The grid shows `list` as its recents from now on.
    pub(super) fn recent(&mut self, list: &[String]) {
        self.recent = list.to_vec();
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
    fn items(&self) -> Vec<(usize, String)> {
        match self.mode {
            Mode::Emoji => {
                let q = fold(&self.text.body);
                if q.is_empty() {
                    return vec![];
                }
                let mut hits = Vec::new();
                let mut add = |i, value: &str, code: &str, terms: &str| {
                    let name = fold(code);
                    let all = format!("{name} {terms} {value}");
                    if let Some(at) = all.find(&q) {
                        let rank = if name == q {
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
                    add(EMOJI.len() + i, name, name, "")
                }
                for (i, (value, code, terms, _)) in EMOJI.iter().enumerate() {
                    add(i, value, code, terms)
                }
                hits.sort_by_key(|r| r.0);
                hits.into_iter().take(120).map(|(_, i, v)| (i, v)).collect()
            }
            Mode::Closed => vec![],
        }
    }
    pub(super) fn picking(&self) -> bool {
        matches!(self.mode, Mode::Emoji)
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
    fn dm_grid(&self) -> Grid {
        let a = self.social_area();
        let pad = if self.chat_open() { 12 } else { 14 };
        let width = a.width + 2 * pad;
        // The space a grid leaves under itself in an area this wide.
        let under = if width < 560 { 12 } else { 66 };
        // It stands on the row, however tall the draft is; on a phone the
        // sheet takes the row's place.
        let foot = if self.phone() && under == 12 {
            self.geometry.h.saturating_sub(self.voice_inset())
        } else {
            (self.dm_row(a.x, a.width).base().y + under).max(0) as u32
        };
        Grid::new(&self.social, Rect::new(a.x - pad as i32, 0, width, foot))
    }
    pub(super) fn dm_grid_buttons(&self) -> Vec<(Button, Rect, &'static str)> {
        self.dm_grid().buttons
    }
    pub(super) fn dm_picker_event(&mut self, e: &Event) {
        let grid = self.dm_grid();
        match grid.event(&mut self.social, e) {
            Some(Button::Category(g)) => grid.category(&mut self.social, g),
            Some(Button::Cancel) => {
                self.social.extra.text = Draft::default();
                self.social.extra.scroll = 0;
                self.social.hover = None;
                self.social.home.focus = None;
            }
            Some(Button::Item(i)) => self.composer_action(Button::Item(grid.cell(i))),
            Some(b) => self.composer_action(b),
            _ => {}
        }
    }
    pub(super) fn composer_action(&mut self, b: Button) {
        // The clock opens the time popover over the field, as the web's
        // "Wybierz termin…" does.
        if b == Button::Queue {
            self.open_dm_when();
            return;
        }
        let p = &mut self.social;
        let Some(c) = p.current() else { return };
        let allowed = p.can_call(c);
        let tool = &mut p.extra;
        p.notice = "";
        p.hover = None;
        p.home.focus = None;
        let op = match b {
            Button::Preview(code) => {
                let items = tool
                    .emoji
                    .iter()
                    .map(|name| (name.clone(), name.clone()))
                    .collect();
                self.gallery(items, &code);
                return;
            }
            Button::Emoji if allowed => Op::Emoji,
            Button::Back => {
                *tool = Composer::default();
                return;
            }
            Button::Item(i) if matches!(tool.mode, Mode::Emoji) && allowed => {
                let Some(v) = EMOJI
                    .get(i)
                    .map(|p| p.0.to_owned())
                    .or_else(|| tool.emoji.get(i.saturating_sub(EMOJI.len())).cloned())
                else {
                    return;
                };
                p.field.insert(&v);
                p.retry = None;
                p.extra = Composer::default();
                self.give_field_keys(true);
                self.remember_emoji(&v);
                return;
            }
            _ => return,
        };
        p.pending = true;
        p.transferring = op.is_transfer();
        self.action = Some(Action::Social(op));
    }
    pub(super) fn draw_composer_tool(&self, s: &mut Surface) {
        if self.social.extra.picking() {
            self.dm_grid().draw(s, &self.social, &self.images.emoji)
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
/// A plain conversation, open.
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
    scene.social_result(View::Emoji(vec![]));
    assert!(scene.social.extra.open() && scene.dm_composing());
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
        scene.social_result(View::Emoji(vec![]));
        let grid = scene.dm_grid().rect;
        let foot = grid.y + grid.height as i32;
        if w == 360 {
            assert!(foot >= row.y + row.height as i32, "{w}");
        } else {
            assert_eq!(foot, row.y, "{w}");
        }
        assert!(grid.y >= room::HEAD, "{w}");
    }
}

#[test]
fn a_conversation_bar_opens_its_scheduled_messages_in_the_shared_list() {
    use stellarr_client::live::{Page as Read, Read as Ask};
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
    // Tab reaches it before the field's plus, as the web's order has it.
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
    use stellarr_client::live::{Page as Read, Read as Ask};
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
/// Channel popover. All rows and artwork come from the same model as DMs.
#[derive(Default)]
pub(crate) struct EmojiPicker {
    panel: Box<Panel>,
    server: Vec<String>,
    /// The recents the next opening shows; an open grid keeps its own so
    /// nothing moves under the pointer.
    recent: Vec<String>,
    preview: Option<String>,
}
impl EmojiPicker {
    pub fn take_preview(&mut self) -> Option<String> {
        self.preview.take()
    }
    pub fn open(&mut self) {
        self.preview = None;
        *self.panel = Default::default();
        self.panel.extra.emoji(self.server.clone());
        self.panel.extra.recent(&self.recent);
    }
    /// What this device picked last, for the next opening.
    pub(crate) fn recent(&mut self, list: &[String]) {
        self.recent = list.to_vec();
    }
    pub fn is_open(&self) -> bool {
        self.panel.extra.open()
    }
    /// Closes the grid as its back button does.
    pub fn close(&mut self) {
        self.preview = None;
        self.panel.extra = Composer::default();
    }
    pub fn server(&mut self, names: Vec<String>) {
        self.server = names;
        if self.is_open() {
            self.panel.hover = None;
            self.panel.pressed = None;
            self.panel.home.focus = None;
            self.panel.extra.emoji(self.server.clone())
        }
    }
    pub fn draw(
        &self,
        s: &mut Surface,
        area: Rect,
        icons: &stellarr_client::images::emoji::Catalog,
    ) {
        if self.is_open() {
            s.with_clip(area, |s| {
                Grid::new(&self.panel, area).draw(s, &self.panel, icons)
            })
        }
    }
    pub fn event(&mut self, e: &Event, area: Rect) -> Option<String> {
        if !self.is_open() {
            return None;
        }
        let p = &mut self.panel;
        let grid = Grid::new(p, area);
        let b = grid.event(p, e)?;
        p.hover = None;
        p.home.focus = None;
        let tool = &mut p.extra;
        match b {
            Button::Preview(code) => self.preview = Some(code),
            Button::Back => *tool = Composer::default(),
            Button::Cancel => {
                tool.scroll = 0;
                tool.text = Draft::default()
            }
            Button::Category(g) => grid.category(p, g),
            Button::Item(i) => {
                let i = grid.cell(i);
                let value = EMOJI
                    .get(i)
                    .map(|p| p.0.to_owned())
                    .or_else(|| tool.emoji.get(i.saturating_sub(EMOJI.len())).cloned())?;
                *tool = Composer::default();
                return Some(value);
            }
            _ => {}
        }
        None
    }
}
#[test]
fn channel_picker_reuses_dm_search_terms_and_server_shortcodes() {
    let mut picker = EmojiPicker::default();
    let r = Rect::new(72, 52, 320, 300);
    picker.server(vec![":wave:".into()]);
    picker.open();
    assert_eq!(
        picker.event(&Event::Key(Key::Enter), r).as_deref(),
        Some(":wave:")
    );
    assert!(!picker.is_open());
    picker.open();
    picker.event(&Event::Text("uśmiech".into()), r);
    assert_eq!(
        picker.event(&Event::Key(Key::Enter), r).as_deref(),
        Some("😀")
    );
}

use stellarr_client::live::Target;
impl Panel {
    pub(crate) fn refresh_pending(&self) -> bool {
        self.open && self.pending
    }
    pub(crate) fn watch(&self) -> Option<(Target, &str)> {
        if !self.open || self.pending || self.security.is_some() {
            return None;
        }
        let c = self.current()?;
        let target = match self.extra.mode {
            Mode::Emoji if self.can_call(c) => Target::Emoji,
            _ => return None,
        };
        Some((target, &self.extra.nonce))
    }
    pub(crate) fn refresh_emoji(&mut self, nonce: &str, names: Vec<String>) {
        if self.watch() == Some((Target::Emoji, nonce)) {
            self.pressed = None;
            self.hover = None;
            self.home.focus = None;
            self.extra.emoji = names;
            self.extra.scroll = 0;
        }
    }
}
impl EmojiPicker {
    pub(crate) fn refresh(&mut self, names: Vec<String>) {
        self.server = names;
        if self.is_open() {
            self.panel.pressed = None;
            self.panel.hover = None;
            self.panel.home.focus = None;
            self.panel.extra.emoji.clone_from(&self.server);
            self.panel.extra.scroll = 0;
        }
    }
}
