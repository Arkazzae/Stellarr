//! The notifications pane, as the web's: a table of what reaches you that is
//! also where it is set, the account's e-mail and push, this system's own
//! notifications with a test, and the muted channels.
use super::pane::{Decor, Item, Pane, Target};
use super::rows::{EMPTY, LABEL, NAME, Rows, SENTENCE, Seat, Words, px, snap};
use super::switches::Ask;
use super::*;
use stellarr_client::chat_ops::Op;
use stellarr_client::chat_ops::admin::{self, Request};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{Calm, FAST, Pose, STANDARD, Timing};

pub(super) mod access;

/// Whether this system shows Stellarr's notifications, as the app last found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Popups {
    /// Not known yet: the system answers only once one has been shown.
    #[default]
    Unknown,
    Ready,
    /// The system turned Stellarr's notifications off.
    Blocked,
    /// No notification service answers.
    Missing,
}
/// What the pane asks the app to do with the system's notifications.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopupAsk {
    /// Find out whether the system shows notifications.
    Check,
    /// Show one now, with this text.
    Test(&'static str),
}
#[derive(Default)]
pub(super) struct System {
    pub state: Popups,
    pub ask: Option<PopupAsk>,
    /// The message sound played from the table, kept until it has played.
    pub tick: Option<stellarr_client::voice::memo::Playback>,
    delivery: Delivery,
}

/// One cell of the table, by row (call, mention, message, muted) and column
/// (sound, pop-up, inbox).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Cell {
    /// A setting of its own, and whether it is on.
    Switch(bool),
    /// How the app works: whether it happens, and why.
    Fact(bool, &'static str),
}
const ROWS: usize = 4;
const COLUMNS: usize = 3;
/// The outcome columns' heads: icon and name.
fn outcome(column: usize) -> (&'static str, &'static str) {
    [
        ("sound", web!("notifications.stage.sound")),
        ("monitor", web!("notifications.stage.popup")),
        // The bell, because that is the button the inbox opens from.
        ("bell", web!("notifications.stage.inbox")),
    ][column]
}
/// The four everyday events: who or what, its name and where it happens.
fn example(row: usize) -> (Face, &'static str, &'static str) {
    match row {
        0 => (
            Face::Glyph("phone"),
            tr!("Ada dzwoni", "Ada is calling", "Ada ruft an"),
            web!("notifications.stage.callWhere"),
        ),
        1 => (
            Face::Person("podglad-nils"),
            tr!("Nils oznacza Cię", "Nils mentions you", "Nils erwähnt Sie"),
            tr!("na #projekt", "in #design", "in #Design"),
        ),
        2 => (
            Face::Person("podglad-ada"),
            web!("notifications.stage.message"),
            tr!(
                "na #luźne, którego nie czytasz",
                "in #random, not open",
                "in #zufällig, nicht geöffnet"
            ),
        ),
        _ => (
            Face::Glyph("bellSlash"),
            web!("notifications.stage.muted"),
            tr!("na #memy", "in #memes", "in #Memes"),
        ),
    }
}
#[derive(Clone, Copy)]
enum Face {
    Glyph(&'static str),
    Person(&'static str),
}
const EMAIL: &str = "emailNotifications";
const PUSH: &str = "pushNotifications";
/// One account preference and the value to store.
type Setting = (&'static str, bool);
/// What a switch in the table saves. The two sound switches share one stored
/// pair, so they follow the web's rule: every message includes the mentions.
fn change(cell: u8, on: bool) -> Option<(Setting, Option<Setting>)> {
    Some(match cell {
        0 => (("callRingtone", !on), None),
        1 => (("desktopNotifications", !on), None),
        3 if on => (("messageSound", false), None),
        3 => (("messageSound", true), Some(("mentionsOnly", true))),
        4 => (("mentionPopups", !on), None),
        6 if on => (("mentionsOnly", true), None),
        6 => (("messageSound", true), Some(("mentionsOnly", false))),
        _ => return None,
    })
}
/// How wide an outcome's column is, and how far in its head begins.
fn column(phone: bool) -> (u32, i32) {
    if phone { (58, 14) } else { (112, 20) }
}
/// `nt-turn`: a mark a change has turned over answers once.
const TURN: Timing = Timing::new(700, STANDARD).calm(Calm::None);
/// The sentences between the rows, as the web's `nt-note` has them.
const NOTE: Words = rows::NOTE;
/// The button that asks again what the instance can send.
const RECHECK: u16 = u16::MAX;

/// What the instance can send the account, as the sheet last heard.
#[derive(Default)]
pub(super) struct Delivery {
    /// A read waits to be sent, and one waits for its answer.
    wanted: bool,
    loading: bool,
    answer: Option<Result<admin::Delivery, ()>>,
}
impl System {
    /// The sheet was opened: what can be delivered may have changed since.
    pub fn open(&mut self) {
        self.ask = Some(PopupAsk::Check);
        self.delivery.wanted = true;
        self.delivery.loading = true;
    }
}
impl ChatScene {
    /// Every cell, from the settings as they stand and what this system can
    /// show. It restates the rules the app follows for sounds and pop-ups.
    pub(super) fn cells(&self) -> [Cell; ROWS * COLUMNS] {
        let on = |key| self.preference(key).unwrap_or(false);
        let popup = |key| match self.appearance.popups.state {
            Popups::Missing => Cell::Fact(false, web!("notifications.stage.popupUnsupported")),
            Popups::Blocked => Cell::Fact(false, web!("notifications.stage.popupBlocked")),
            Popups::Unknown | Popups::Ready => Cell::Switch(on(key)),
        };
        let mention = on("messageSound");
        let message = mention && !on("mentionsOnly");
        let inbox = |yes| {
            Cell::Fact(
                yes,
                if yes {
                    web!("notifications.stage.inboxAlways")
                } else {
                    web!("notifications.stage.inboxNever")
                },
            )
        };
        // Muting silences a channel in this app; the server still files the mention.
        let quiet = Cell::Fact(false, web!("notifications.stage.mutedQuiet"));
        [
            Cell::Switch(on("callRingtone")),
            popup("desktopNotifications"),
            inbox(false),
            Cell::Switch(mention),
            popup("mentionPopups"),
            inbox(true),
            Cell::Switch(message),
            Cell::Fact(false, web!("notifications.stage.popupMentionsOnly")),
            inbox(false),
            quiet,
            quiet,
            inbox(true),
        ]
    }
    /// The name a screen reader gives a cell: its column and its event.
    pub(super) fn cell_name(cell: u8) -> String {
        let (row, col) = (cell as usize / COLUMNS, cell as usize % COLUMNS);
        format!("{}: {}", outcome(col).1, example(row).1)
    }
    pub(super) fn notifications_pane(&self, p: &mut Pane) {
        if self.account_missing(p) {
            return;
        }
        let mut rows = Rows::new(p, self.geometry.w);
        rows.boxed(|rows| self.stage(rows));
        // `.nt-stage` keeps the same room under it on a phone.
        rows.near(30);
        rows.group(web!("preference.delivery"), |rows| self.delivery_rows(rows));
        rows.group(web!("preference.popups"), |rows| self.system_row(rows));
        rows.group(web!("preference.muted"), |rows| self.muted_rows(rows));
        rows.done();
    }
    /// What reaches you: four everyday events and, for each, whether it makes
    /// a sound, pops up over other apps and lands in the inbox. A circle is a
    /// switch; a bare tick or rule is how the app works and says why.
    fn stage(&self, rows: &mut Rows) {
        let phone = rows.phone();
        let (col, pad) = column(phone);
        let (left, table) = rows.inside();
        let first = table.saturating_sub(3 * col);
        let start = left + pad;
        let place = |k: usize| left + (first + k as u32 * col) as i32;
        // What is `w` 64ths wide in the middle of a column.
        let middle = |k: usize, w: i32| px(place(k)) + (px(col as i32) - w) / 2;

        // The first head names the table, so it reads as the group's title.
        // On a phone the others put their icon over the word.
        let leading = if phone { 125 } else { 160 };
        let title = Words::new(14, 600, leading, INK);
        let name = Words::new(12, 500, leading, DIM);
        let text = web!("notifications.stage.title");
        let room = first.saturating_sub(pad as u32 + if phone { 2 } else { 8 });
        let top = rows.fine() + px(14);
        let others = if phone { px(34) } else { name.line() };
        let tall = title.tall(text, room).max(others);
        rows.set(
            start,
            top + (tall - title.tall(text, room)) / 2,
            room,
            text,
            title,
        );
        for k in 0..COLUMNS {
            let (glyph, word) = outcome(k);
            let w = name.face().run_advance(word) as i32;
            let (icon_at, word_at) = if phone {
                let y = top + (tall - others) / 2;
                ((middle(k, px(15)), y), (middle(k, w), y + px(19)))
            } else {
                let x = middle(k, px(21) + w);
                ((x, top + px(2)), (x + px(21), top))
            };
            let (x, y) = (snap(icon_at.0), snap(icon_at.1));
            rows.decor(Decor::Icon(x, y, 15, glyph, DIM));
            rows.set(snap(word_at.0), word_at.1, (w / 64) as u32 + 2, word, name);
        }
        rows.resume(top + tall + px(12));
        rows.line_across();

        let who = Words::new(14, 550, 160, INK);
        let whence = Words::new(12, 400, 160, DIM).whole();
        // The faces are decoration; a phone's names need their room.
        let face = if phone { 0 } else { 32 };
        let aside = if phone { 0 } else { face + 12 };
        let cells = self.cells();
        for row in 0..ROWS {
            let (mark, name, place_of) = example(row);
            let room = first.saturating_sub(pad as u32 + 8 + aside);
            let words = who.tall(name, room) + px(2) + whence.tall(place_of, room);
            let tall = words.max(px(face as i32));
            let top = rows.fine() + px(12);
            if !phone {
                let r = Rect::new(start, snap(top + (tall - px(32)) / 2), 32, 32);
                rows.decor(match mark {
                    Face::Glyph(glyph) => Decor::Glyph(r, glyph),
                    Face::Person(id) => Decor::Face(r, id),
                });
            }
            let x = start + aside as i32;
            let y = rows.set(x, top + (tall - words) / 2, room, name, who);
            rows.set(x, y + px(2), room, place_of, whence);
            for (k, cell) in cells[row * COLUMNS..][..COLUMNS].iter().enumerate() {
                let index = (row * COLUMNS + k) as u8;
                // 26 px across, with a finger's reach of 9 px around it. On
                // its line it stands a little under the row's middle.
                let y = snap(top + tall / 2 - px(22) + 13);
                let r = Rect::new(snap(middle(k, px(44))), y, 44, 44);
                let target = match cell {
                    Cell::Switch(_) => Target::Cell(index),
                    Cell::Fact(..) => Target::Fact(index),
                };
                rows.control(r, target, outcome(k).1);
            }
            rows.resume(top + tall + px(12));
            rows.line_across();
        }
        self.stage_foot(rows, start, table.saturating_sub(pad as u32 + 12));
    }
    /// Under the table: how to read it, the sound to hear and what failed.
    fn stage_foot(&self, rows: &mut Rows, start: i32, width: u32) {
        let phone = rows.phone();
        let play = web!("preference.messageSoundPlayLabel");
        let look = Button::new(Look::Quiet, play).small().icon("play", 15);
        let button = Place::Sheet.width(&look);
        let high = rows.tall(32);
        let how = Words::new(12, 400, 145, DIM);
        let hint = web!("notifications.stage.hint");
        let room = if phone {
            width
        } else {
            width.saturating_sub(button + 20)
        };
        let failed = (0..(ROWS * COLUMNS) as u8).find_map(|i| self.failed(Target::Cell(i)));
        let words = how.tall(hint, room) + failed.map_or(0, |e| how.tall(e, room));
        let top = rows.fine() + px(10);
        let tall = if phone {
            words
        } else {
            words.max(px(high as i32))
        };
        let y = rows.set(start, top + (tall - words) / 2, room, hint, how);
        if let Some(e) = failed {
            rows.set(start, y, room, e, how.tint(RED));
        }
        let (x, y, end) = if phone {
            let y = top + tall + px(12);
            (start, y, y + px(high as i32))
        } else {
            let x = start + (width - button) as i32;
            (x, top + (tall - px(high as i32)) / 2, top + tall)
        };
        rows.control(Seat::new(x, y, (button, high)), Target::Sound, play);
        rows.resume(end + px(10));
    }
    /// E-mail and push: two switches of the account, on offer only where the
    /// instance can send them, and what this device has to do with push.
    fn delivery_rows(&self, rows: &mut Rows) {
        let d = &self.appearance.popups.delivery;
        let edge = if rows.phone() { 16 } else { 20 };
        let note = |rows: &mut Rows, text: &str| {
            rows.rule();
            rows.skip(14);
            rows.say(text, NOTE);
            rows.skip(16);
        };
        rows.skip(edge);
        note(rows, web!("preference.deliveryIntro"));
        let failed = !d.loading && matches!(d.answer, Some(Err(())));
        if d.loading {
            note(rows, web!("preference.deliveryLoading"));
        } else if failed {
            let text = web!("preference.deliveryLoadFailed");
            let button = web!("preference.deliveryReload");
            let how = SENTENCE.tint(RED);
            rows.skip(if rows.stacks() { 16 } else { 25 });
            rows.say(text, how);
            rows.skip(if rows.stacks() { 10 } else { 14 });
            let high = rows.tall(32);
            let r = Seat::new(rows.x(), rows.fine(), (sheet_button(button), high));
            rows.control(r, Target::Slot(Page::Notifications, RECHECK), button);
            rows.skip(high as i32 + 16);
            rows.rule();
        }
        // Until the answer is here the sentences say what the switches do.
        let can = match d.answer {
            Some(Ok(can)) => can,
            _ => admin::Delivery {
                email: true,
                verified: true,
                push: true,
                key: true,
            },
        };
        let mail = if failed {
            web!("preference.deliveryLoadFailed")
        } else if !can.email {
            web!("preference.emailUnavailable")
        } else if !can.verified {
            web!("preference.emailUnverified")
        } else {
            web!("preference.emailDetail")
        };
        let push = if failed {
            web!("preference.deliveryLoadFailed")
        } else if !can.push {
            web!("preference.pushUnavailable")
        } else if !can.key {
            web!("preference.pushDeviceUnavailable")
        } else {
            web!("preference.pushDetail")
        };
        let target = Target::Switch(EMAIL);
        let title = web!("preference.emailNotifications");
        rows.switch(target, title, mail, self.failed(target));
        rows.rule();
        let target = Target::Switch(PUSH);
        let title = web!("preference.pushNotifications");
        rows.switch(target, title, push, self.failed(target));
        rows.rule();
        // The web enrols each browser for Web Push; this app has nothing to
        // enrol, so its row says what it does instead.
        let own = tr!(
            "Ta aplikacja nie zapisuje urządzenia do Web Push. Dźwięki i okienka pokazuje sama, gdy jest uruchomiona. Przy włączonych powiadomieniach push pokazuje też wiadomości prywatne, wydarzenia i wzmianki z innych serwerów, gdy jej okno jest w tle.",
            "This app does not enrol the device in Web Push. It plays sounds and shows pop-ups itself while it is running. With push notifications on, it also shows private messages, events and mentions from your other servers while its window is in the background.",
            "Diese App meldet das Gerät nicht für Web Push an. Töne und Pop-ups zeigt sie selbst, solange sie läuft. Bei aktiven Push-Benachrichtigungen zeigt sie auch Direktnachrichten, Veranstaltungen und Erwähnungen auf anderen Servern, solange ihr Fenster im Hintergrund ist."
        );
        let device = [(web!("preference.pushDevice"), LABEL), (own, SENTENCE)];
        rows.form(&device, None, false);
        rows.skip(edge);
    }
    /// A switch the instance could not follow, or whose use is not known.
    pub(super) fn switch_off(&self, target: Target) -> bool {
        let d = &self.appearance.popups.delivery;
        let can = |able: fn(&admin::Delivery) -> bool| {
            !d.loading
                && d.answer
                    .as_ref()
                    .is_some_and(|a| a.as_ref().is_ok_and(able))
        };
        match target {
            Target::Switch(EMAIL) => !can(|d| d.email && d.verified),
            Target::Switch(PUSH) => !can(|d| d.push && d.key),
            _ => false,
        }
    }
    /// The system's side of the pop-ups. The table decides what pops up; this
    /// row says whether anything can: before the system was asked there is
    /// something to allow, and once it agreed there is a test.
    fn system_row(&self, rows: &mut Rows) {
        let state = self.appearance.popups.state;
        let blocked = web!("preference.desktopNotificationsBlocked");
        let ask;
        let detail = match state {
            Popups::Missing => web!("preference.desktopNotificationsUnsupported"),
            Popups::Blocked => web!("preference.desktopNotificationsDenied"),
            Popups::Ready => web!("preference.desktopNotificationsAllowed"),
            Popups::Unknown => {
                ask = format!(
                    "{} {}",
                    web!("preference.desktopNotificationsDetail"),
                    web!("preference.desktopNotificationsAsk")
                );
                ask.as_str()
            }
        };
        let label = match state {
            Popups::Unknown => web!("preference.desktopNotificationsAllow"),
            _ => web!("preference.desktopNotificationsTest"),
        };
        // `.nt-state` is 13/500 on a line of its own height.
        let word = Words::new(13, 500, 160, self.appearance.tones.warn_text);
        let end = match state {
            Popups::Missing => None,
            Popups::Blocked => Some((21 + word.face().width(blocked), word.line())),
            Popups::Ready | Popups::Unknown => {
                let wide = Place::Sheet.width(&self.popup_button(label));
                Some((wide, px(rows.tall(32) as i32)))
            }
        };
        let title = web!("preference.desktopNotifications");
        let Some(r) = rows.form(&[(title, LABEL), (detail, SENTENCE)], end, true) else {
            return;
        };
        if state == Popups::Blocked {
            let ink = self.appearance.tones.warn_text;
            let (r, y) = (r.at, px(r.at.y) + r.rest);
            rows.decor(Decor::Icon(r.x, r.y + 2, 15, "lock", ink));
            rows.set(r.x + 21, y, r.width, blocked, word);
        } else {
            rows.control(r, Target::TestPopup, label);
        }
    }
    /// The button beside the system's notifications, as the state has it.
    pub(super) fn popup_button(&self, label: &'static str) -> Button<'static> {
        match self.appearance.popups.state {
            Popups::Unknown => Button::new(Look::Primary, label).small().icon("bell", 15),
            _ => Button::new(Look::Plain, label).small(),
        }
    }
    /// The muted channels of the server in view, and the one way back: they
    /// are muted in their menu, and found again here once they are quiet.
    fn muted_rows(&self, rows: &mut Rows) {
        let (here, elsewhere) = self.muted_here();
        let hash = NAME.face().width("#") + 3;
        for (i, (room, section)) in here.iter().enumerate() {
            if i > 0 {
                rows.rule();
            }
            let label = web!("preference.unmute");
            // The mark before the name is quieter than the name.
            let (x, y) = (rows.x(), rows.fine() + px(16));
            rows.set(x, y, hash, "#", Words::new(14, 500, 160, DIM));
            let name = NAME.after(hash);
            let mut copy = vec![(room.name.as_str(), name)];
            copy.extend(section.map(|s| (s, rows::DETAIL)));
            if let Some(r) = rows.item(&copy, Some(sheet_button(label))) {
                rows.control(r, Target::Slot(Page::Notifications, i as u16), label);
            }
        }
        if here.is_empty() {
            let server = self.shell.servers.get(self.shell.server);
            let text = tr_fmt!(
                "Na serwerze {} nic nie jest wyciszone. Kanał wyciszysz z jego menu na liście kanałów.",
                "Nothing is muted on {}. Mute a channel from its menu in the channel list.",
                "Nichts ist auf {} gedämpft. Schalten Sie einen Kanal aus seinem Menü in der Kanalliste.",
                server.map_or("", String::as_str)
            );
            rows.item(&[(&text, EMPTY)], None);
        }
        rows.rule();
        rows.skip(14);
        let note = web!("preference.mutedNote");
        if elsewhere == 0 {
            rows.say(note, NOTE);
        } else {
            let others = tr_fmt!(
                "Wyciszone poza tym serwerem: {}.",
                "Muted outside this server: {}.",
                "Außerhalb dieses Servers stummgeschaltet: {}.",
                elsewhere
            );
            rows.say(&format!("{note} {others}"), NOTE);
        }
        rows.skip(16);
    }
    /// A button of the lists in this pane.
    pub(super) fn notification_slot(&mut self, id: u16) {
        if id == RECHECK {
            let d = &mut self.appearance.popups.delivery;
            d.wanted = true;
            d.loading = true;
            return;
        }
        let id = self.muted_here().0.get(id as usize).map(|m| m.0.id.clone());
        if let Some(id) = id {
            self.submit_channel_mute(id, false);
        }
    }
    /// What a screen reader hears for such a button beyond its words.
    pub(super) fn slot_name(&self, id: u16) -> Option<String> {
        let here = self.muted_here().0;
        let (room, _) = here.get(id as usize)?;
        Some(tr_fmt!(
            "Wyłącz wyciszenie #{}",
            "Unmute #{}",
            "Stummschaltung für {} aufheben",
            room.name
        ))
    }
    /// Whether the sheet waits to ask what the instance can send.
    pub(crate) fn delivery_wanted(&self) -> bool {
        self.live.is_some() && self.appearance.popups.delivery.wanted
    }
    pub(crate) fn delivery_asked(&mut self) {
        self.appearance.popups.delivery.wanted = false;
    }
    /// After a reconnect: a read sent into the break has no answer.
    pub(crate) fn delivery_again(&mut self) {
        let d = &mut self.appearance.popups.delivery;
        d.wanted |= d.loading;
    }
    pub(crate) fn delivery_read(&mut self, answer: Result<admin::Delivery, ()>) {
        let d = &mut self.appearance.popups.delivery;
        d.loading = d.wanted;
        d.answer = Some(answer);
    }
    /// A stored preference, or the value it was turned to while that is saved.
    pub(super) fn preference(&self, key: &str) -> Option<bool> {
        self.appearance.switches.turned(key).or_else(|| {
            self.appearance
                .profile
                .account
                .as_ref()
                .map(|a| a.preferences.get(key).copied().unwrap_or(false))
        })
    }
    pub(super) fn notification_action(&mut self, target: Target) {
        match target {
            Target::Cell(i) => {
                let Cell::Switch(on) = self.cells()[i as usize] else {
                    return;
                };
                if let Some((first, second)) = change(i, on) {
                    let mut pairs = vec![first];
                    pairs.extend(second);
                    self.ask_preferences(Ask::Cell(i, first, second), pairs)
                }
            }
            Target::Sound => {
                let played = self.voice.as_mut().and_then(|v| v.alert(false).ok());
                if played.is_none() {
                    self.appearance.error = Some(tr!(
                        "Nie udało się odtworzyć dźwięku.",
                        "Could not play the sound.",
                        "Ton konnte nicht abgespielt werden."
                    ));
                }
                self.appearance.popups.tick = played;
            }
            Target::TestPopup => {
                if matches!(
                    self.appearance.popups.state,
                    Popups::Unknown | Popups::Ready
                ) {
                    self.appearance.popups.ask = Some(PopupAsk::Test(web!(
                        "preference.desktopNotificationsTestBody"
                    )))
                }
            }
            _ => {}
        }
    }
    fn ask_preferences(&mut self, ask: Ask, pairs: Vec<(&'static str, bool)>) {
        self.ask(ask, Op::Admin(Request::Preferences(pairs)))
    }
    /// What the pane asks of the system's notifications, taken once.
    pub fn take_popup_ask(&mut self) -> Option<PopupAsk> {
        self.appearance.popups.ask.take()
    }
    /// Tells the pane what the system can show. Returns whether the open
    /// sheet changed.
    pub fn set_popups(&mut self, state: Popups) -> bool {
        let p = &mut self.appearance.popups;
        let changed = p.state != state;
        p.state = state;
        changed && self.appearance.open
    }
    pub(super) fn paint_notification_item(&self, s: &mut Surface, item: &Item, hot: bool) -> bool {
        let a = &self.appearance;
        let r = item.rect;
        let focus = a.focus == Some(item.target);
        match item.target {
            Target::Cell(i) | Target::Fact(i) => {
                let mark = Rect::new(r.x + 9, r.y + 9, 26, 26);
                let cell = self.cells()[i as usize];
                let on = matches!(cell, Cell::Switch(true) | Cell::Fact(true, _));
                // A mark a change has just turned over answers once, so the
                // link between a switch and what follows from it is seen.
                let now = f32::from(u8::from(on));
                let left = (now - s.ease("cell turn", i, now, TURN)).abs();
                if left > 0. {
                    let out = (6. * left).round() as i32;
                    let side = 26 + 2 * out as u32;
                    let ring = Rect::new(mark.x - out, mark.y - out, side, side);
                    s.group(Pose::faded(left), ring, |s| s.rounded(ring, side / 2, SOFT));
                }
                match cell {
                    Cell::Switch(on) => {
                        let tones = &a.tones;
                        let (fill, line) = match (on, hot) {
                            (true, false) => (BRAND, BRAND),
                            (true, true) => (tones.accent_hover, tones.accent_hover),
                            (false, false) => (Color::default(), tones.line_strong),
                            (false, true) => (SOFT, BRAND),
                        };
                        let fill = s.ease("cell fill", i, fill, FAST);
                        let line = s.ease("cell line", i, line, FAST);
                        s.rounded(mark, 13, fill);
                        s.border(mark, 13, 1, line);
                        if on {
                            icon(s, "check", mark.x + 6, mark.y + 6, 14, ON_BRAND);
                        }
                    }
                    Cell::Fact(on, reason) => {
                        if on {
                            icon(s, "check", mark.x + 6, mark.y + 6, 14, LILAC);
                        } else {
                            let bar = Rect::new(mark.x + 8, mark.y + 12, 10, 2);
                            s.group(Pose::faded(0.6), bar, |s| s.rounded(bar, 1, DIM));
                        }
                        if hot || focus {
                            self.tip(s, r, reason);
                        }
                    }
                }
                if self.keyed(focus) {
                    self.kit(Place::Sheet, ROOM).ring(s, mark, 13);
                }
            }
            _ => return false,
        }
        true
    }
    /// Why a fact is what it is, in a small card above its mark.
    fn tip(&self, s: &mut Surface, r: Rect, reason: &str) {
        let w = stellarr_ui::text::Face::regular(12).fit(reason).min(240);
        let lines: Vec<_> = wrap(reason, 12, w).collect();
        let (bw, bh) = (w + 20, lines.len() as u32 * 17 + 14);
        let x = (r.x + r.width as i32 - bw as i32).max(0);
        let y = r.y - bh as i32 + 4;
        let card = Rect::new(x, y, bw, bh);
        s.rounded(card, 8, PANEL);
        s.border(card, 8, 1, LINE);
        for (i, row) in lines.iter().enumerate() {
            draw(s, x + 10, y + 8 + 17 * i as i32, row, 12, BODY);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::chat_ops::ResultView;
    use stellarr_client::chat_ops::admin::{Account, Panel};

    fn pane(on: &[&str]) -> ChatScene {
        let mut c = ChatScene::connected(
            1280,
            800,
            "Klub".into(),
            "Ada".into(),
            vec!["ogólny".into()],
        );
        c.open_settings(Some(Page::Notifications));
        assert_eq!(
            c.take_action(),
            Some(Action::Chat(0, Op::Admin(Request::Account)))
        );
        let me = Account::fixture("me", "Ada", "ada", "", "").with_preferences(on);
        c.chat_result(0, ResultView::Admin(Panel::Account(me)));
        c
    }
    fn targets(c: &ChatScene, f: impl Fn(Target) -> bool) -> Vec<Target> {
        c.settings_layout()
            .items
            .iter()
            .map(|i| i.target)
            .filter(|&t| f(t))
            .collect()
    }

    #[test]
    fn the_table_restates_the_rules_and_follows_the_settings() {
        let c = pane(&[
            "callRingtone",
            "messageSound",
            "mentionsOnly",
            "mentionPopups",
        ]);
        let cells = c.cells();
        assert_eq!(cells[0], Cell::Switch(true));
        assert_eq!(cells[1], Cell::Switch(false));
        // A mention sounds; with mentions only, a plain message does not.
        assert_eq!(cells[3], Cell::Switch(true));
        assert_eq!(cells[4], Cell::Switch(true));
        assert_eq!(cells[6], Cell::Switch(false));
        assert!(matches!(cells[7], Cell::Fact(false, _)));
        assert!(matches!(cells[5], Cell::Fact(true, _)));
        assert!(
            cells[9..]
                .iter()
                .take(2)
                .all(|c| matches!(c, Cell::Fact(false, _)))
        );
        // Five switches and seven facts, each a place of its own.
        assert_eq!(targets(&c, |t| matches!(t, Target::Cell(_))).len(), 5);
        assert_eq!(targets(&c, |t| matches!(t, Target::Fact(_))).len(), 7);
        // The account's own switches left are e-mail and push.
        assert_eq!(
            targets(&c, |t| matches!(t, Target::Switch(_))),
            [
                Target::Switch("emailNotifications"),
                Target::Switch("pushNotifications")
            ]
        );
        assert_eq!(ChatScene::cell_name(3), "Dźwięk: Nils oznacza Cię");
        // Web Push is the browser's, so this device's row under the two
        // switches says what the app does instead.
        let own = lines(&c)
            .into_iter()
            .find(|t| t.1.contains("Web Push. Dźwięki"));
        let push = Target::Switch("pushNotifications");
        assert!(own.is_some_and(|t| t.0 > rect(&c, push).y));
    }

    /// The pane's lines of text, from its top down: where and what.
    fn lines(c: &ChatScene) -> Vec<(i32, String)> {
        let l = c.settings_layout();
        l.decor
            .iter()
            .filter_map(|d| match d {
                Decor::Text(_, y, _, text, face, _) => {
                    Some((y.top(face.size(), 1.), text.to_string()))
                }
                _ => None,
            })
            .collect()
    }
    fn rect(c: &ChatScene, target: Target) -> Rect {
        let l = c.settings_layout();
        let r = l.items.iter().find(|i| i.target == target).unwrap().rect;
        Rect::new(r.x, r.y + l.offset, r.width, r.height)
    }
    fn say(c: &ChatScene) -> String {
        let all: Vec<_> = lines(c).into_iter().map(|t| t.1).collect();
        all.join(" ")
    }

    #[test]
    fn the_table_is_as_tall_as_in_the_browser() {
        // Chrome's widths and heights: 377.7 and 477.67 px.
        for (window, width, tall) in [(1440, 778, 378), (390, 350, 478)] {
            let c = pane(&[]);
            let mut p = Pane::new(0, 0, width);
            let mut rows = Rows::new(&mut p, window);
            rows.boxed(|rows| c.stage(rows));
            // The next group stands 30 px under this one.
            assert_eq!(rows.y() - 30, tall, "{window}");
            // The marks stand under each other, 112 or 58 px from the next.
            let mark = |i| {
                let mut items = p.items.iter();
                items
                    .find(|item| item.target == Target::Fact(i))
                    .unwrap()
                    .rect
            };
            let apart = if window == 390 { 58 } else { 112 };
            assert_eq!(mark(11).x - mark(10).x, apart);
            assert_eq!((mark(11).x, mark(11).width), (mark(5).x, 44));
        }
    }

    /// Where Chrome paints the heads, the marks of two rows and the next
    /// section, in windows of both kinds.
    #[test]
    fn the_table_and_what_is_under_it_stand_where_the_browser_has_them() {
        language::sign_in(language::Locale::Pl);
        for (size, words, marks, next) in [
            ((1280, 800), [861, 971, 1080], [184, 253], 560),
            ((420, 720), [231, 286, 342], [219, 288], 664),
        ] {
            let mut c = pane(&["callRingtone", "messageSound"]);
            c.resize(size.0, size.1);
            let l = c.settings_layout();
            let word = |k: usize| {
                let is = |d: &Decor| match d {
                    Decor::Text(x, .., t, _, _) if t == outcome(k).1 => Some(*x),
                    _ => None,
                };
                l.decor.iter().find_map(is).unwrap()
            };
            assert_eq!([0, 1, 2].map(word), words, "{size:?}");
            let mark = |i| l.items.iter().find(|t| t.target == Target::Cell(i));
            assert_eq!([0, 3].map(|i| mark(i).unwrap().rect.y), marks, "{size:?}");
            let boxes = l.decor.iter().filter_map(|d| match d {
                Decor::Group(r) => Some(r.y),
                _ => None,
            });
            assert_eq!(boxes.collect::<Vec<_>>()[1], next, "{size:?}");
        }
    }

    /// Chrome cuts the names inside a word but not what stands under them,
    /// which runs over its narrow column. The marks are where it has them,
    /// 22.39 px lower: there the table's own name runs into the next column.
    #[test]
    fn a_long_word_under_a_name_is_left_whole() {
        language::sign_in(language::Locale::Pl);
        let mut c = pane(&["callRingtone", "messageSound"]);
        c.resize(768, 1024);
        let l = c.settings_layout();
        let marks = l.decor.iter().filter_map(|d| match d {
            Decor::Glyph(r, _) | Decor::Face(r, _) => Some(r.y),
            _ => None,
        });
        assert_eq!(marks.collect::<Vec<_>>(), [239, 360, 522, 705]);
        let word = l.decor.iter().find_map(|d| match d {
            Decor::Text(x, _, end, text, face, _) if text == "bezpośrednie" => {
                Some(end - x - face.width(text) as i32)
            }
            _ => None,
        });
        assert!(word.is_some_and(|left| left >= 0), "it is cut: {word:?}");
    }

    #[test]
    fn delivery_is_on_offer_only_where_it_works() {
        let mut c = pane(&["emailNotifications"]);
        let (mail, push) = (
            Target::Switch("emailNotifications"),
            Target::Switch("pushNotifications"),
        );
        let checking = web!("preference.deliveryLoading");
        assert!(c.delivery_wanted() && say(&c).contains(checking));
        assert!(c.switch_off(mail) && c.switch_off(push));
        // Asked once; a read lost with the connection is asked for again.
        c.delivery_asked();
        assert!(!c.delivery_wanted());
        c.delivery_again();
        assert!(c.delivery_wanted());
        c.delivery_asked();
        let can = admin::Delivery {
            email: true,
            verified: false,
            push: true,
            key: true,
        };
        c.delivery_read(Ok(can));
        assert!(!say(&c).contains(checking));
        assert!(say(&c).contains("wymagają potwierdzonego adresu"));
        c.activate_setting(mail);
        assert_eq!(c.take_action(), None);
        c.activate_setting(push);
        assert_eq!(
            c.take_action(),
            Some(Action::Chat(
                0,
                Op::Admin(Request::Preference("pushNotifications", true))
            ))
        );
        let me = Account::fixture("me", "Ada", "ada", "", "").with_preferences(&[]);
        c.chat_result(0, ResultView::Admin(Panel::Account(me)));
        // An instance without either says so.
        c.delivery_read(Ok(admin::Delivery::default()));
        assert!(say(&c).contains("nie ma skonfigurowanej wysyłki e-mail"));
        assert!(c.switch_off(push));
        // A failed check offers another, and nothing can be switched.
        c.delivery_read(Err(()));
        assert!(c.switch_off(mail) && c.switch_off(push));
        let again = Target::Slot(Page::Notifications, RECHECK);
        assert_eq!(targets(&c, |t| t == again).len(), 1);
        c.activate_setting(again);
        assert!(c.delivery_wanted() && targets(&c, |t| t == again).is_empty());
        c.delivery_asked();
        c.delivery_read(Ok(can));
        // Opened again, the sheet asks again.
        c.close_settings();
        c.open_settings(Some(Page::Notifications));
        assert!(c.delivery_wanted());
    }

    #[test]
    fn muted_channels_are_listed_with_a_way_back() {
        use stellarr_client::chat_ops::admin::access::Section;
        use stellarr_client::chat_ops::admin::{Room, order::Layout};
        let mut c = pane(&[]);
        assert!(say(&c).contains("Na serwerze"));
        let room = |id: &str, kind: &str, section: Option<&str>| Room {
            id: id.into(),
            name: format!("kanał-{id}"),
            topic: String::new(),
            user_limit: 0,
            kind: kind.into(),
            section_id: section.map(Into::into),
        };
        let layout = Layout {
            rooms: vec![
                room("a", "text", None),
                room("b", "text", Some("s")),
                room("v", "voice", None),
            ],
            sections: vec![Section {
                id: "s".into(),
                name: "Zespół".into(),
            }],
        };
        c.navigation(std::sync::Arc::new(layout), &["a".into(), "b".into()]);
        let ids: Vec<String> = ["b", "v", "x"].map(Into::into).into();
        c.muted_channels(&ids);
        // The voice channel is not named, and only "x" is somewhere else.
        let text = say(&c);
        assert!(text.contains("# kanał-b Zespół"), "{text}");
        assert!(text.contains("Wyciszone poza tym serwerem: 1."), "{text}");
        assert!(!text.contains("kanał-a") && !text.contains("kanał-v"));
        let first = Target::Slot(Page::Notifications, 0);
        assert_eq!(c.slot_name(0).unwrap(), "Wyłącz wyciszenie #kanał-b");
        c.activate_setting(first);
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(0, Op::Admin(Request::Notices(..))))
        ));
        assert!(targets(&c, |t| t == first).is_empty());
        assert!(!say(&c).contains("kanał-b"));
        c.set_popups(Popups::Ready);
        c.draw(&mut Surface::recorder(1280, 800));
    }

    #[test]
    fn sound_switches_save_their_pair_in_one_request() {
        let mut c = pane(&[]);
        // The message sound turns the mention sound on with it.
        c.activate_setting(Target::Cell(6));
        assert_eq!(
            c.take_action(),
            Some(Action::Chat(
                0,
                Op::Admin(Request::Preferences(vec![
                    ("messageSound", true),
                    ("mentionsOnly", false)
                ]))
            ))
        );
        assert_eq!(c.cells()[3], Cell::Switch(true));
        assert_eq!(c.cells()[6], Cell::Switch(true));
        // One request at a time: the ringtone waits its turn, already on.
        c.activate_setting(Target::Cell(0));
        assert_eq!(c.take_action(), None);
        assert_eq!(c.cells()[0], Cell::Switch(true));
        let me = Account::fixture("me", "Ada", "ada", "", "").with_preferences(&["messageSound"]);
        c.chat_result(0, ResultView::Admin(Panel::Account(me)));
        assert_eq!(
            c.take_action(),
            Some(Action::Chat(
                0,
                Op::Admin(Request::Preferences(vec![("callRingtone", true)]))
            ))
        );
        let on = ["messageSound", "callRingtone"];
        let me = Account::fixture("me", "Ada", "ada", "", "").with_preferences(&on);
        c.chat_result(0, ResultView::Admin(Panel::Account(me)));
        // Turning the mention sound off silences both.
        c.activate_setting(Target::Cell(3));
        assert_eq!(
            c.take_action(),
            Some(Action::Chat(
                0,
                Op::Admin(Request::Preferences(vec![("messageSound", false)]))
            ))
        );
        // A refused change goes back and says why under the table.
        c.chat_result(0, ResultView::Error("Brak połączenia"));
        assert_eq!(c.cells()[3], Cell::Switch(true));
        assert!(c.failed(Target::Cell(3)).is_some());
        // A fact changes nothing.
        c.activate_setting(Target::Fact(2));
        assert_eq!(c.take_action(), None);
    }

    #[test]
    fn the_system_row_follows_what_the_system_can_show() {
        let mut c = pane(&["desktopNotifications"]);
        assert_eq!(c.take_popup_ask(), Some(PopupAsk::Check));
        assert_eq!(c.take_popup_ask(), None);
        // Until the system answers there is something to allow, which finds out.
        let button = |c: &ChatScene| {
            let l = c.settings_layout();
            l.items
                .iter()
                .find(|i| i.target == Target::TestPopup)
                .unwrap()
                .label
        };
        assert_eq!(button(&c), web!("preference.desktopNotificationsAllow"));
        c.activate_setting(Target::TestPopup);
        assert!(matches!(c.take_popup_ask(), Some(PopupAsk::Test(_))));
        assert!(c.set_popups(Popups::Ready));
        assert!(!c.set_popups(Popups::Ready));
        assert_eq!(button(&c), web!("preference.desktopNotificationsTest"));
        assert_eq!(c.cells()[1], Cell::Switch(true));
        // Without a notification service the pop-ups are a fact, with no test.
        assert!(c.set_popups(Popups::Missing));
        assert!(matches!(c.cells()[1], Cell::Fact(false, _)));
        assert!(matches!(c.cells()[4], Cell::Fact(false, _)));
        assert!(targets(&c, |t| t == Target::TestPopup).is_empty());
        c.activate_setting(Target::TestPopup);
        assert_eq!(c.take_popup_ask(), None);
        c.set_popups(Popups::Blocked);
        assert_eq!(
            c.cells()[1],
            Cell::Fact(false, web!("notifications.stage.popupBlocked"))
        );
        // Each visit asks again, as the system's setting may have changed.
        c.activate_setting(Target::Nav(Page::Sounds));
        c.activate_setting(Target::Nav(Page::Notifications));
        assert_eq!(c.take_popup_ask(), Some(PopupAsk::Check));
    }

    #[test]
    fn the_table_fits_down_to_the_narrowest_window() {
        use stellarr_client::language::{Locale, activate};
        let before = activate(Locale::Pl);
        for locale in Locale::ALL {
            activate(locale);
            for (w, h) in [(320, 660), (700, 600), (1280, 800)] {
                let mut c = pane(&[]);
                c.voice = Some(stellarr_client::voice::fixture());
                c.resize(w, h);
                let l = c.settings_layout();
                let body = l.body;
                for i in &l.items {
                    if matches!(
                        i.target,
                        Target::Cell(_) | Target::Fact(_) | Target::Sound | Target::TestPopup
                    ) {
                        let end = |r: Rect| r.x + r.width as i32;
                        assert!(
                            i.rect.x >= body.x && end(i.rect) <= end(body),
                            "{:?} at {w} in {locale:?}",
                            i.target
                        );
                    }
                }
                let mut s = Surface::recorder(w, h);
                c.draw(&mut s);
            }
        }
        activate(before);
    }
}
