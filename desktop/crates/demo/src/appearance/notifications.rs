//! The notifications pane, as the web's: a table of what reaches you that is
//! also where it is set, the account's e-mail and push, this system's own
//! notifications with a test, and the muted channels.
use super::pane::{Decor, Item, Pane, Target};
use super::switches::{Ask, STACK};
use super::*;
use stellarr_client::chat_ops::Op;
use stellarr_client::chat_ops::admin::Request;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face as Font, centred};

/// The pane's `Button`s, 13 px at the settings' 550.
fn button_face() -> Font {
    Font::new(13, 550)
}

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
/// Below this column width the outcome columns narrow and the faces go, as
/// on the web's phone layout.
const ROOMY: u32 = 560;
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
/// The width of one outcome column.
fn column(width: u32) -> u32 {
    if width >= ROOMY { 112 } else { 58 }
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
        self.stage(p);
        // The web enrols each browser for Web Push; this app has nothing to enrol.
        p.y -= 20;
        p.note(tr!(
            "Ta aplikacja nie zapisuje urządzenia do Web Push. Dźwięki i okienka pokazuje sama, gdy jest uruchomiona.",
            "This app does not enrol the device in Web Push. It plays sounds and shows pop-ups itself while it is running.",
            "Diese App meldet das Gerät nicht für Web Push an. Töne und Pop-ups zeigt sie selbst, solange sie läuft."
        ));
        p.y += 30;
        p.heading(web!("preference.delivery"));
        p.open();
        self.note(p, web!("preference.deliveryIntro"));
        p.rule();
        for (i, (key, title, detail)) in [
            (
                "emailNotifications",
                web!("preference.emailNotifications"),
                web!("preference.emailDetail"),
            ),
            (
                "pushNotifications",
                web!("preference.pushNotifications"),
                web!("preference.pushDetail"),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            if i > 0 {
                p.rule();
            }
            let target = Target::Switch(key);
            p.switch(target, title, detail, self.failed(target));
        }
        p.close();
        p.heading(web!("preference.popups"));
        p.open();
        self.system_row(p);
        p.close();
        p.heading(web!("preference.muted"));
        p.links(&[Link::Notices], self.voice.is_some());
        p.y -= 20;
        p.note(web!("preference.mutedNote"));
    }
    /// Faint text inside a group, like the web's `nt-note`.
    fn note(&self, p: &mut Pane, text: &'static str) {
        let width = p.width.saturating_sub(40);
        let lines = wrap(text, 13, width).count().max(1) as u32;
        let r = Rect::new(p.x + 20, p.y + 14, width, lines * 19);
        p.decor
            .push(Decor::Wrap(r, text.into(), Font::regular(13), 19, DIM));
        p.y += 30 + r.height as i32;
    }
    /// What reaches you: four everyday events and, for each, whether it makes
    /// a sound, pops up over other apps and lands in the inbox. A circle is a
    /// switch; a bare tick or rule is how the app works and says why.
    fn stage(&self, p: &mut Pane) {
        let col = column(p.width);
        let roomy = col > 58;
        let pad = if roomy { 20 } else { 14 };
        let first = p.width.saturating_sub(3 * col + pad as u32 + 8);
        let x = p.x + pad;
        let top = p.y;
        p.open();
        // The first head names the table, so it reads as the group's title.
        // The heads are `th`s: 14/600 first, then 12/500.
        let title = web!("notifications.stage.title");
        let head_face = Font::new(14, 600);
        let lines = head_face.wrap(title, first).count().max(1) as u32;
        p.decor.push(Decor::Wrap(
            Rect::new(x, top + 14, first, lines * 20),
            title.into(),
            head_face,
            20,
            INK,
        ));
        let column_face = Font::new(12, 500);
        let heads = if roomy { 18 } else { 35 };
        let head = 26 + (lines * 20).max(heads);
        for k in 0..COLUMNS {
            let (glyph, name) = outcome(k);
            let left = p.end() - ((COLUMNS - k) as u32 * col) as i32;
            if roomy {
                let w = 15 + 6 + column_face.width(name);
                let at = left + (col as i32 - w as i32) / 2;
                p.decor.push(Decor::Icon(at, top + 15, 15, glyph, DIM));
                p.decor.push(Decor::Text(
                    at + 21,
                    top + 16,
                    left + col as i32,
                    name.into(),
                    column_face,
                    DIM,
                ));
            } else {
                p.decor.push(Decor::Icon(
                    left + (col as i32 - 15) / 2,
                    top + 12,
                    15,
                    glyph,
                    DIM,
                ));
                let w = column_face.width(name).min(col - 4);
                p.decor.push(Decor::Text(
                    left + (col as i32 - w as i32) / 2,
                    top + 32,
                    left + col as i32 - 2,
                    name.into(),
                    column_face,
                    DIM,
                ));
            }
        }
        p.y = top + head as i32;
        let cells = self.cells();
        for row in 0..ROWS {
            p.decor.push(Decor::Rule(Rect::new(p.x, p.y, p.width, 1)));
            let (face, name, place) = example(row);
            // The faces are decoration; narrow, the event's name needs their room.
            let text_x = if roomy { x + 44 } else { x };
            let text = first.saturating_sub(if roomy { 44 } else { 0 });
            // `.nt-who b` is 14/550, its `small` 12 px.
            let who = Font::new(14, 550);
            let names = who.wrap(name, text).count().max(1) as u32;
            let places = wrap(place, 12, text).count().max(1) as u32;
            let block = names * 20 + 2 + places * 17;
            let height = 24 + block.max(32);
            let y = p.y;
            if roomy {
                let r = Rect::new(x, y + (height as i32 - 32) / 2, 32, 32);
                p.decor.push(match face {
                    Face::Glyph(glyph) => Decor::Glyph(r, glyph),
                    Face::Person(id) => Decor::Face(r, id),
                });
            }
            let start = y + (height - block) as i32 / 2;
            p.decor.push(Decor::Wrap(
                Rect::new(text_x, start, text, names * 20),
                name.into(),
                who,
                20,
                INK,
            ));
            p.decor.push(Decor::Wrap(
                Rect::new(text_x, start + (names * 20 + 2) as i32, text, places * 17),
                place.into(),
                Font::regular(12),
                17,
                DIM,
            ));
            for k in 0..COLUMNS {
                let index = (row * COLUMNS + k) as u8;
                let left = p.end() - ((COLUMNS - k) as u32 * col) as i32;
                let r = Rect::new(
                    left + (col as i32 - 44) / 2,
                    y + (height as i32 - 44) / 2,
                    44,
                    44,
                );
                let label = outcome(k).1;
                match cells[index as usize] {
                    Cell::Switch(_) => p.item(r, Target::Cell(index), label),
                    Cell::Fact(..) => p.item(r, Target::Fact(index), label),
                }
            }
            p.y += height as i32;
        }
        // Under the table: how to read it, the sound to hear and what failed.
        p.decor.push(Decor::Rule(Rect::new(p.x, p.y, p.width, 1)));
        let play = web!("preference.messageSoundPlayLabel");
        let button = 15 + 6 + button_face().width(play) + 24;
        let sound = self.voice.is_some();
        let beside = sound && roomy && p.width >= button + 260;
        let hint_w = p
            .width
            .saturating_sub(pad as u32 + 12 + if beside { button + 20 } else { 0 });
        let hint = web!("notifications.stage.hint");
        let mut lines = wrap(hint, 12, hint_w).count().max(1) as u32;
        let failed = (0..(ROWS * COLUMNS) as u8).find_map(|i| self.failed(Target::Cell(i)));
        let hint_h = lines * 17;
        p.decor.push(Decor::Wrap(
            Rect::new(x, p.y + 12, hint_w, hint_h),
            hint.into(),
            Font::regular(12),
            17,
            DIM,
        ));
        if let Some(e) = failed {
            let more = wrap(e, 12, hint_w).count().max(1) as u32;
            p.decor.push(Decor::Wrap(
                Rect::new(x, p.y + 12 + hint_h as i32, hint_w, more * 17),
                e.into(),
                Font::regular(12),
                17,
                RED,
            ));
            lines += more;
        }
        let text_h = lines * 17 + 24;
        let foot = if !sound {
            text_h
        } else if beside {
            text_h.max(52)
        } else {
            text_h + 40
        };
        if sound {
            let r = if beside {
                Rect::new(
                    p.end() - 12 - button as i32,
                    p.y + (foot as i32 - 32) / 2,
                    button,
                    32,
                )
            } else {
                Rect::new(x - 8, p.y + text_h as i32 - 6, button, 32)
            };
            p.item(r, Target::Sound, play);
        }
        p.y += foot as i32;
        p.close();
    }
    /// The system's side of the pop-ups. The table decides what pops up; this
    /// row says whether anything can, and offers a test once it can.
    fn system_row(&self, p: &mut Pane) {
        let state = self.appearance.popups.state;
        let test = web!("preference.desktopNotificationsTest");
        let blocked = web!("preference.desktopNotificationsBlocked");
        let detail = match state {
            Popups::Missing => web!("preference.desktopNotificationsUnsupported"),
            Popups::Blocked => web!("preference.desktopNotificationsDenied"),
            Popups::Ready => web!("preference.desktopNotificationsAllowed"),
            Popups::Unknown => web!("preference.desktopNotificationsDetail"),
        };
        // `.nt-state` is 13/500; the test is a settings `Button`.
        let state_face = Font::new(13, 500);
        let control = match state {
            Popups::Missing => 0,
            Popups::Blocked => 15 + 6 + state_face.width(blocked),
            Popups::Ready | Popups::Unknown => button_face().width(test) + 28,
        };
        // Narrow, the control goes under the sentence instead of squeezing it.
        let stacked = control > 0 && p.width < STACK;
        let mut row = p.described(
            web!("preference.desktopNotifications"),
            detail.into(),
            None,
            if stacked || control == 0 {
                0
            } else {
                control + 16
            },
        );
        if stacked {
            row.height += 44;
            p.y += 44;
        }
        let (cx, cy) = if stacked {
            (row.x + 20, row.y + row.height as i32 - 50)
        } else {
            (
                row.x + row.width as i32 - 20 - control as i32,
                row.y + (row.height as i32 - 32) / 2,
            )
        };
        match state {
            Popups::Missing => {}
            Popups::Blocked => {
                p.decor.push(Decor::Icon(cx, cy + 8, 15, "lock", RED));
                p.decor.push(Decor::Text(
                    cx + 21,
                    cy + centred(state_face.size(), 32),
                    cx + control as i32 + 2,
                    blocked.into(),
                    state_face,
                    RED,
                ));
            }
            Popups::Ready | Popups::Unknown => {
                p.item(Rect::new(cx, cy, control, 32), Target::TestPopup, test)
            }
        }
    }
    /// What a table switch shows: the value asked for while it is saved.
    pub(super) fn preference(&self, key: &str) -> Option<bool> {
        let asked = match self.appearance.switches.asked {
            Some(Ask::Preference(k, on)) if k == key => Some(on),
            Some(Ask::Cell(_, first, second)) => [Some(first), second]
                .into_iter()
                .flatten()
                .find(|p| p.0 == key)
                .map(|p| p.1),
            _ => None,
        };
        asked.or_else(|| {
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
                match self.cells()[i as usize] {
                    Cell::Switch(on) => {
                        let waiting = a.profile.waiting.is_some();
                        if on {
                            s.rounded(mark, 13, BRAND);
                            icon(s, "check", mark.x + 6, mark.y + 6, 14, ON_BRAND);
                        } else {
                            if hot && !waiting {
                                s.rounded(mark, 13, SOFT);
                            }
                            s.border(mark, 13, 2, if hot && !waiting { BRAND } else { DIM });
                        }
                    }
                    Cell::Fact(on, reason) => {
                        if on {
                            icon(s, "check", mark.x + 6, mark.y + 6, 14, LILAC);
                        } else {
                            s.rounded(Rect::new(mark.x + 8, mark.y + 12, 10, 2), 1, LINE);
                        }
                        if hot || focus {
                            self.tip(s, r, reason);
                        }
                    }
                }
                if focus {
                    s.border(Rect::new(mark.x - 3, mark.y - 3, 32, 32), 16, 2, LILAC);
                }
            }
            Target::Sound => {
                if hot {
                    s.rounded(r, 8, OVER);
                }
                icon(s, "play", r.x + 12, r.y + 8, 15, BODY);
                button_face().draw(
                    s,
                    r.x + 33,
                    r.y + centred(13, r.height),
                    item.label,
                    if hot { INK } else { BODY },
                );
                if focus {
                    s.border(r, 8, 2, LILAC);
                }
            }
            Target::TestPopup => {
                s.rounded(r, 8, if hot { OVER } else { FIELD });
                s.border(r, 8, 1, if focus { LILAC } else { LINE });
                let w = button_face().width(item.label);
                button_face().draw(
                    s,
                    r.x + (r.width as i32 - w as i32) / 2,
                    r.y + centred(13, r.height),
                    item.label,
                    INK,
                );
            }
            _ => return false,
        }
        true
    }
    /// Why a fact is what it is, in a small card above its mark.
    fn tip(&self, s: &mut Surface, r: Rect, reason: &str) {
        let w = width(reason, 12).min(240);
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
        // Web Push is the browser's: a note right under the table says so.
        let l = c.settings_layout();
        let at = |t: Target| l.items.iter().find(|i| i.target == t).unwrap().rect.y;
        let note = l
            .decor
            .iter()
            .find_map(|d| match d {
                Decor::Wrap(r, text, ..) if text.contains("Web Push") => Some(r.y - l.offset),
                _ => None,
            })
            .unwrap();
        assert!(at(Target::Fact(11)) < note);
        assert!(note < at(Target::Switch("emailNotifications")));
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
        // One change at a time, as the sheet waits for one answer.
        c.activate_setting(Target::Cell(0));
        assert_eq!(c.take_action(), None);
        let me = Account::fixture("me", "Ada", "ada", "", "").with_preferences(&["messageSound"]);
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
        // Until the system answers, the test is there to find out.
        assert_eq!(targets(&c, |t| t == Target::TestPopup).len(), 1);
        c.activate_setting(Target::TestPopup);
        assert!(matches!(c.take_popup_ask(), Some(PopupAsk::Test(_))));
        assert!(c.set_popups(Popups::Ready));
        assert!(!c.set_popups(Popups::Ready));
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
