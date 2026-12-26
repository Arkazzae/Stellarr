//! A person's profile beside or over the conversation, `DmProfilePanel` on
//! web: the face, the name and the status, how long you have been friends,
//! then what can be done here, the encryption switch first. One layout at
//! every size; what does not fit scrolls under the header.
use super::*;
use crate::controls::{Place, SWITCH, turning};
use crate::shell::{mark_in, thumb_in};
use friends::custom;
use stellarr_client::social::User;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, LineBox, centred};

type Controls = Vec<(Button, Rect, &'static str)>;

const FACE: i32 = 64;
/// A line of 13 px text at the page's 1.6, in tenths of a pixel like all
/// that stands under one: the fractions add up on the way down.
const LINE_13: i32 = 208;
/// `.pp-facts` with its one fact: the rule, the padding and the two lines.
const FACTS: i32 = 750;
/// One more line of it, with the 2 px over that.
const FACT_LINE: i32 = 20 + LINE_13;
/// `.bot-tag` in the column of names, with the 2 px under it and the gap.
const TAG: i32 = 236;
/// `.pp-status`: 13 px at 1.5.
const STATUS: i32 = 195;
/// The second line of a row: 12 px at 1.4.
const DETAIL: i32 = 168;

fn name_face() -> Face {
    Face::new(20, 600)
}

/// Where everything stands, in tenths of a pixel from the top of the
/// scrolled body. Its height is whole.
struct Sheet {
    name: Vec<String>,
    handle: i32,
    status: Vec<String>,
    fact: Option<Fact>,
    /// The rule over the actions.
    rule: i32,
    rows: Vec<(room::Row, i32, i32)>,
    height: i32,
}
/// `.pp-facts`: how long you have been friends, or who runs the bot, with
/// their page where they gave one.
struct Fact {
    y: i32,
    caption: &'static str,
    value: String,
    page: Option<String>,
}
impl Fact {
    fn height(&self) -> i32 {
        FACTS + self.page.as_ref().map_or(0, |_| FACT_LINE)
    }
    /// Where its value starts, and the page under that.
    fn lines(&self) -> [i32; 2] {
        let value = self.y + 170 + 192 + 20;
        [value, value + FACT_LINE]
    }
}
/// Rounds tenths of a pixel, a half down: a browser cuts every line to 64ths
/// and so stands a little over what the tenths add up to.
fn px(tenths: i32) -> i32 {
    (tenths + 4).div_euclid(10)
}
/// Where a box `h` tall from `y` starts, and its height: a browser rounds
/// both its edges.
fn snapped(y: i32, h: i32) -> (i32, u32) {
    (px(y), (px(y + h) - px(y)) as u32)
}
/// A `line` of `size` px text that starts at `y`, all in tenths but the size.
fn line_at(size: u32, line: i32, y: i32) -> LineBox {
    // Less a hundredth, for the same reason as in [px].
    let below = 10 * y.rem_euclid(10) - 1;
    LineBox::below(size, 10 * line as u32, y.div_euclid(10), below)
}

impl Panel {
    /// How far the body named `key` is scrolled, at most `limit`.
    pub(super) fn slide(&self, key: &str, limit: i32) -> i32 {
        if self.slid.0 == key {
            self.slid.1.clamp(0, limit.max(0))
        } else {
            0
        }
    }
}

impl ChatScene {
    /// `.roster-head` is 56 px over a phone.
    fn person_head(&self) -> i32 {
        if self.phone() { 56 } else { 52 }
    }
    /// The panel inside its left edge, which only the column has.
    fn person_span(&self) -> (i32, i32) {
        let r = self.side_rect();
        let edge = i32::from(!self.floating());
        (r.x + edge, r.width as i32)
    }
    /// The part under the header, which scrolls.
    fn person_body(&self) -> Rect {
        let r = self.side_rect();
        let head = self.person_head();
        let height = (r.height as i32 - head).max(0) as u32;
        Rect::new(r.x, r.y + head, r.width, height)
    }
    fn person_row_height(&self, row: &room::Row, w: i32) -> i32 {
        let least = if self.shell.coarse { 440 } else { 320 };
        if row.detail.is_empty() {
            return least;
        }
        let name = LINE_13 * name_lines(row, w).len() as i32;
        let detail = DETAIL * detail_lines(row, w).len() as i32;
        (80 + name + 20 + detail + 80).max(least)
    }
    fn person_sheet(&self, u: &User) -> Sheet {
        let w = self.person_span().1;
        // `.pp-body` keeps 8 px at the sides and the groups 8 more.
        let room = (w - 32).max(40) as u32;
        let name: Vec<String> = name_face()
            .wrap(&u.display_name, room)
            .map(str::to_owned)
            .collect();
        let bot = self.social.bot_of(u).and_then(Conversation::bot);
        let tag = bot.map_or(0, |_| TAG);
        let handle = 10 * (20 + FACE + 12 + 2 + 28 * name.len() as i32 + 2) + tag;
        let mut y = handle + LINE_13;
        let status: Vec<String> = custom(u)
            .filter(|_| bot.is_none())
            .map(|t| wrap(t, 13, room).map(str::to_owned).collect())
            .unwrap_or_default();
        if !status.is_empty() {
            y += 100 + STATUS * status.len() as i32;
        }
        y += 160;
        let fact = match bot {
            Some(bot) => Some(Fact {
                y,
                caption: web!("integration.card.operator"),
                value: bot.operator.name.clone(),
                page: self.social.operator_page().map(|(url, _)| url),
            }),
            None => self.friends_since(u).map(|date| Fact {
                y,
                caption: web!("dm.friendsSince"),
                value: date,
                page: None,
            }),
        };
        y += fact.as_ref().map_or(0, Fact::height);
        let rule = y;
        y += 90;
        let mut rows = vec![];
        for row in self.profile_rows(u) {
            let h = self.person_row_height(&row, w - 16);
            rows.push((row, y, h));
            y += h + 20;
        }
        Sheet {
            name,
            handle,
            status,
            fact,
            rule,
            rows,
            height: px(y - 20 + 160),
        }
    }
    fn person_key(u: &User) -> String {
        format!("profile {}", u.id)
    }
    /// The body, the sheet in it and how far it is scrolled.
    fn person_view(&self, u: &User) -> (Rect, Sheet, i32) {
        let body = self.person_body();
        let sheet = self.person_sheet(u);
        let limit = sheet.height - body.height as i32;
        let at = self.social.slide(&Self::person_key(u), limit);
        (body, sheet, at)
    }
    /// The way out of the profile, at the end of its header.
    fn person_close(&self) -> Rect {
        let (x, w) = self.person_span();
        let side = self.screen().button(32) as i32;
        let end = x + w - if self.phone() { 12 } else { 8 };
        let top = (self.person_head() - side) / 2;
        Rect::new(end - side, top, side as u32, side as u32)
    }
    /// The controls of a person's profile, its close button first. A row
    /// scrolled out of sight keeps its place in the order, so the keyboard
    /// still reaches it, and no room to be pressed in.
    pub(super) fn person_controls(&self, u: &User, out: &mut Controls) {
        let (x, w) = self.person_span();
        out.push((Button::HideProfile, self.person_close(), "x"));
        let (body, sheet, at) = self.person_view(u);
        let bottom = body.y + body.height as i32;
        if let Some((fact, page)) = sheet
            .fact
            .as_ref()
            .and_then(|f| Some((f, f.page.as_ref()?)))
        {
            let (y, h) = snapped(fact.lines()[1], LINE_13);
            let wide = Face::regular(13).width(page).min((w - 32).max(0) as u32);
            let r = Rect::new(x + 16, body.y + y - at, wide, h);
            let hidden = Rect::new(r.x, r.y.clamp(body.y, bottom), r.width, 0);
            let shown = r.intersection(body).unwrap_or(hidden);
            out.push((Button::Operator, shown, ""));
        }
        for (row, y, h) in sheet.rows {
            let (y, h) = snapped(y, h);
            let r = Rect::new(x + 8, body.y + y - at, (w - 16) as u32, h);
            let r = if row.switch.is_some() {
                // Only the switch answers; a finger gets 44 px of it.
                let track = switch_track(r);
                if self.shell.coarse {
                    Rect::new(track.x, track.y - 9, track.width, 44)
                } else {
                    track
                }
            } else {
                r
            };
            let shown = r.intersection(body).unwrap_or(Rect::new(
                r.x,
                r.y.clamp(body.y, bottom),
                r.width,
                0,
            ));
            out.push((row.button, shown, row.label));
        }
    }
    /// The wheel over the profile turns its body.
    pub(super) fn person_wheel(&mut self, delta: i64) -> bool {
        let Some((body, key, limit)) = self.shown_person().map(|u| {
            let (body, sheet, _) = self.person_view(u);
            (body, Self::person_key(u), sheet.height - body.height as i32)
        }) else {
            return false;
        };
        if !self.pointer.is_some_and(|(x, y)| body.contains(x, y)) {
            return false;
        }
        let at = self.social.slide(&key, limit) + delta.clamp(-640, 640) as i32;
        self.social.slid = (key, at.clamp(0, limit.max(0)));
        self.social.hover = None;
        true
    }
    /// Brings the row the keyboard went to into view.
    pub(super) fn follow_row(&mut self) {
        if self.social.security.is_some() {
            self.follow_step();
            return;
        }
        let Some(focus) = &self.social.home.focus else {
            return;
        };
        let Some((key, at)) = self.shown_person().and_then(|u| {
            let (body, sheet, at) = self.person_view(u);
            let page = sheet.fact.as_ref().filter(|_| *focus == Button::Operator);
            let row = || sheet.rows.iter().find(|(row, ..)| row.button == *focus);
            let (y, h) = match page {
                Some(fact) => (fact.lines()[1], LINE_13),
                None => row().map(|&(_, y, h)| (y, h))?,
            };
            // The ring stands 4 px out of the row.
            let (from, to) = (px(y) - 4, px(y + h) + 4);
            let limit = sheet.height - body.height as i32;
            let at = at.min(from).max(to - body.height as i32);
            Some((Self::person_key(u), at.clamp(0, limit.max(0))))
        }) else {
            return;
        };
        self.social.slid = (key, at);
    }
    pub(super) fn draw_person(&self, s: &mut Surface, u: &User) {
        let tones = &self.appearance.tones;
        let r = self.side_rect();
        let (x, w) = self.person_span();
        let drawer = self.floating();
        if drawer {
            self.drawer_shadow(s, r);
            s.fill(r, PANEL);
        } else {
            self.surface(s, r, PANEL);
            s.border_start(Rect::new(r.x, r.y, 1, r.height), LINE);
        }
        let head = self.person_head();
        s.border_end(Rect::new(x, head - 1, w as u32, 1), tones.line_subtle);
        let bot = self.social.bot_of(u);
        let (glyph, title) = match bot {
            Some(_) => ("bot", bot::about()),
            None => ("user", web!("common.profile")),
        };
        icon(s, glyph, x + 16, (head - 18) / 2, 18, BODY);
        let close = self.person_close();
        label(
            s,
            x + 44,
            centred(18, head as u32 - 1),
            close.x - 10,
            title,
            18,
            INK,
        );
        self.side_cross(s, &Button::HideProfile, close);

        let (body, sheet, at) = self.person_view(u);
        s.with_clip(body, |s| {
            let top = body.y - at;
            let left = x + 16;
            let end = x + w - 16;
            let face = Rect::new(left, top + 20, FACE as u32, FACE as u32);
            let presence = bot.map_or(Some(u.presence.as_str()), |_| None);
            self.person_face(s, face, &u.id, presence, PANEL);
            let mut y = top + 20 + FACE + 14;
            for line in &sheet.name {
                name_face().draw(s, left, name_face().line_in(2800, y, 28), line, INK);
                y += 28;
            }
            if bot.is_some() {
                view::draw_tag(s, left, y + 3, bot::tag());
            }
            let top = 10 * top;
            let handle = format!("@{}", bot.map_or(&*u.username, Conversation::handle));
            let room = (end - left).max(0) as u32;
            let handle = crate::shell::ellipsize(&handle, 13, room);
            let y = top + sheet.handle;
            label(s, left, line_at(13, LINE_13, y), end, &handle, 13, DIM);
            let status = y + LINE_13 + 100;
            for (i, line) in sheet.status.iter().enumerate() {
                let y = line_at(13, STATUS, status + STATUS * i as i32);
                draw(s, left, y, line, 13, BODY);
            }
            let rule = |s: &mut Surface, y: i32| {
                let across = Rect::new(x + 8, px(y), (w - 16) as u32, 1);
                s.border_start(across, tones.line_subtle);
            };
            if let Some(fact) = &sheet.fact {
                rule(s, top + fact.y);
                let caption = line_at(12, 192, top + fact.y + 170);
                draw(s, left, caption, fact.caption, 12, DIM);
                let said = [Some(&fact.value), fact.page.as_ref()]
                    .into_iter()
                    .flatten();
                for (words, y) in said.zip(fact.lines()) {
                    let y = line_at(13, LINE_13, top + y);
                    label(s, left, y, end, words, 13, INK);
                }
                if fact.page.is_some() && self.held(&Button::Operator).focus {
                    let (y, h) = snapped(top + fact.lines()[1], LINE_13);
                    let words = fact.page.as_deref().unwrap_or("");
                    let wide = Face::regular(13).width(words).min(room);
                    self.focus_ring(s, Rect::new(left, y, wide, h), 2);
                }
            }
            rule(s, top + sheet.rule);
            for (row, y, h) in &sheet.rows {
                let (from, h) = snapped(top + y, *h);
                let r = Rect::new(x + 8, from, (w - 16) as u32, h);
                self.draw_person_row(s, row, r, top + y);
            }
        });
        let limit = sheet.height - body.height as i32;
        if limit > 0 {
            draw_thumb(s, body, at, limit);
        }
    }
    /// `row` in `r`, whose top is at `top` in tenths.
    fn draw_person_row(&self, s: &mut Surface, row: &room::Row, r: Rect, top: i32) {
        let b = &row.button;
        let at = self.held(b);
        let glyph = match b {
            Button::Ask(Op::Remove(_)) => "userMinus",
            Button::FullProfile => "user",
            Button::Run(Op::Open(_)) => "thread",
            Button::Run(Op::Safety(_) | Op::Review(..)) => "key",
            _ if row.switch.is_some() => "lock",
            Button::Disable => "unlock",
            _ => "ban",
        };
        let two = !row.detail.is_empty();
        // The switch's row is no button: nothing in it answers but the switch.
        let lit = at.hot && row.switch.is_none();
        let danger = matches!(b, Button::Ask(Op::Block(_)));
        // The icon has a colour of its own, which turns at once.
        let (ground, ink, mark) = match (lit, danger) {
            (true, true) => (Some(self.appearance.tones.danger_soft), RED, RED),
            (true, false) => (Some(OVER), INK, BODY),
            _ => (None, if two { INK } else { BODY }, DIM),
        };
        let (ground, ink) = turning(s, "profile.row", row.label, ground, ink);
        s.rounded(r, 10, ground);
        let left = r.x + 32;
        let end = r.x + r.width as i32 - 8;
        if !two {
            let mid = r.y + r.height as i32 / 2;
            icon(s, glyph, r.x + 8, mid - 8, 16, mark);
            let tall = self.person_row_height(row, r.width as i32);
            let y = line_at(13, LINE_13, top + (tall - LINE_13) / 2);
            label(s, left, y, end, row.label, 13, ink);
        } else {
            icon(s, glyph, r.x + 8, px(top + 90), 16, mark);
            let mut top = top + 80;
            for line in name_lines(row, r.width as i32) {
                NAME.draw(s, left, line_at(13, LINE_13, top), line, ink);
                top += LINE_13;
            }
            let tone = self.said(row.tone);
            top += 20;
            for line in detail_lines(row, r.width as i32) {
                draw(s, left, line_at(12, DETAIL, top), &line, 12, tone);
                top += DETAIL;
            }
        }
        if let Some(on) = row.switch {
            let kit = self.kit(Place::Room, PANEL);
            kit.switch(s, switch_track(r), on, at);
        } else if at.focus {
            self.focus_ring(s, r, 10);
        }
    }
    /// A notice's tone as this theme has it: the warning's is only a tag.
    pub(super) fn said(&self, tone: Color) -> Color {
        if tone == notices::WARN {
            self.appearance.tones.presence_idle
        } else {
            tone
        }
    }
}

/// The switch at the end of its row, 2 px under the row's padding.
fn switch_track(row: Rect) -> Rect {
    let right = row.x + row.width as i32 - 8;
    Rect::new(right - SWITCH.0 as i32, row.y + 10, SWITCH.0, SWITCH.1)
}
/// The name of a row with a second line, which wraps too.
const NAME: Face = Face::new(13, 500);
fn name_lines(row: &room::Row, w: i32) -> Vec<&'static str> {
    NAME.wrap(row.label, row_text(row, w)).collect()
}
/// The room for text in a row `w` wide.
fn row_text(row: &room::Row, w: i32) -> u32 {
    let taken = 40 + row.switch.map_or(0, |_| SWITCH.0 as i32 + 8);
    (w - taken).max(40) as u32
}
/// The second line of a row `w` wide.
fn detail_lines(row: &room::Row, w: i32) -> Vec<String> {
    wrap(&row.detail, 12, row_text(row, w))
        .map(str::to_owned)
        .collect()
}
/// `n` lines of 13 px at 1.5.
pub(super) fn half_lines(n: usize) -> i32 {
    (39 * n as i32 + 1) / 2
}
/// The web's scrollbar: a short mark 3 px wide in the middle of its 8.
pub(crate) fn draw_thumb(s: &mut Surface, body: Rect, at: i32, limit: i32) {
    let h = body.height as i32;
    let thumb = thumb_in(h, h + limit).max(16);
    let y = body.y + (h - thumb) * at / limit.max(1);
    let (down, mark) = mark_in(thumb);
    let x = body.x + body.width as i32 - 6;
    s.fill(Rect::new(x, y + down, 3, mark as u32), LINE);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::social::tests::{chat, friends, page};
    use stellarr_client::social::Encryption;

    fn dm(w: u32, h: u32, state: &str) -> ChatScene {
        let mut scene = chat();
        scene.resize(w, h);
        scene.open_social();
        scene.take_action();
        let mut list = friends();
        list.conversations[0].encryption = Some(Encryption {
            state: state.into(),
            requested_by_id: None,
            enabled_at: None,
            current_epoch_id: None,
        });
        let status = "Bardzo długi status, który zajmie kilka wierszy w wąskiej kolumnie.";
        for u in list
            .conversations
            .iter_mut()
            .map(|c| &mut c.peer)
            .chain(list.friends.iter_mut().map(|f| &mut f.user))
        {
            u.profile.custom_status = Some(status.into());
        }
        scene.social_result(View::Conversation(list, "dm".into(), page(false)));
        scene.take_action();
        if scene.shown_person().is_none() {
            scene.friends_nav(&Button::Who);
        }
        scene
    }
    fn rect(scene: &ChatScene, b: &Button) -> Option<Rect> {
        let found = |(c, r, _): (Button, Rect, _)| (c == *b).then_some(r);
        scene.social_buttons().into_iter().find_map(found)
    }

    #[test]
    fn the_columns_choice_outlives_the_conversation_and_the_app() {
        let name = format!("stellarr-dm-layout-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let file = dir.join("layout-v1.json");
        let start = |w| {
            let mut scene = chat();
            scene.resize(w, 720);
            scene.kept_layout(Some(file.clone()));
            scene.open_social();
            let page = page(false);
            scene.social_result(View::Conversation(friends(), "dm".into(), page));
            scene
        };
        let open = |w| start(w).profile_width() > 0;
        assert!(open(1440) && !open(1280), "untouched, it follows the width");
        let mut scene = start(1440);
        scene.friends_nav(&Button::HideProfile);
        assert_eq!(scene.profile_width(), 0);
        // Leaving for the server side and back changes nothing.
        assert!(scene.leave_direct());
        scene.open_social();
        let page = page(false);
        scene.social_result(View::Conversation(friends(), "dm".into(), page));
        assert!(scene.profile_width() == 0 && !open(1440));
        // The drawer of a narrower window is no choice of the column's.
        let mut narrow = start(800);
        narrow.friends_nav(&Button::Who);
        assert!(narrow.floating() && !open(1440));
        // The members keep a choice of their own in the same file.
        let mut scene = start(1280);
        scene.show_roster(false);
        scene.friends_nav(&Button::Who);
        assert!(open(1440) && open(1280));
        assert_eq!(start(1280).shell.layout.roster, Some(false));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn every_row_is_reached_however_low_the_window_is() {
        for (w, h) in [
            (1440, 300),
            (1440, 520),
            (1024, 720),
            (800, 300),
            (360, 300),
        ] {
            for state in ["off", "on"] {
                let mut scene = dm(w, h, state);
                let u = scene.shown_person().expect("the profile is open");
                let rows = scene.profile_rows(u);
                assert!(rows.iter().any(|r| r.label == web!("common.block")));
                for row in rows {
                    // By keyboard the row comes into view by itself.
                    scene.social.home.focus = Some(row.button.clone());
                    scene.follow_row();
                    let r = rect(&scene, &row.button).unwrap();
                    let body = scene.person_body();
                    assert!(r.height >= 26 && r.intersection(body) == Some(r), "{w}×{h}");
                }
                let mut s = Surface::new(w, h);
                scene.draw(&mut s);
                // The wheel over the profile goes to its end and back.
                let body = scene.person_body();
                scene.event(Event::Move(body.x + 20, body.y + 20), 0);
                scene.event(Event::Scroll(-9999), 0);
                scene.event(Event::Scroll(-9999), 0);
                assert_eq!(scene.social.slid.1, 0);
                let block = Button::Ask(Op::Block("maja".into()));
                if h == 300 {
                    assert_eq!(rect(&scene, &block).unwrap().height, 0, "{w}×{h}");
                }
                scene.event(Event::Scroll(640), 0);
                scene.event(Event::Scroll(640), 0);
                assert!(rect(&scene, &block).unwrap().height >= 32);
            }
        }
    }

    /// Chrome's places on the page at 1280×800: 246.3 for the first rule,
    /// 321.3 for the second, 330.3 for the first row, and 438.3 for the one
    /// under it.
    #[test]
    fn the_fractions_of_the_lines_add_up_as_in_chrome() {
        let mut scene = dm(1280, 800, "off");
        let list = &mut scene.social.list;
        list.friends[0].since = Some("2026-11-29T10:00:00Z".into());
        let peers = list.conversations.iter_mut().map(|c| &mut c.peer);
        for u in peers.chain(list.friends.iter_mut().map(|f| &mut f.user)) {
            u.profile.custom_status = Some("Designing the rail polish".into());
        }
        let u = scene.shown_person().unwrap();
        let sheet = scene.person_sheet(u);
        let head = 10 * scene.person_head();
        let on_page = |y: i32| px(head + y);
        assert_eq!(on_page(sheet.fact.unwrap().y), 246);
        assert_eq!(on_page(sheet.rule), 321);
        let lines = detail_lines(&sheet.rows[0].0, 248).len();
        assert_eq!((on_page(sheet.rows[0].1), lines), (330, 4));
        assert_eq!(snapped(head + sheet.rows[1].1, sheet.rows[1].2), (438, 32));
        // Letters stand on the nearest whole pixel, and from a half on the
        // one over it: the date is at 284.48 there.
        let top = |y| line_at(13, LINE_13, y).top(13, 1.);
        assert_eq!(
            [4430, 4434, 4435, 4436].map(top).map(|y| y - top(4430)),
            [0, 0, 0, 1]
        );
    }

    #[test]
    fn only_the_switch_answers_in_its_row() {
        let mut scene = dm(1440, 900, "off");
        let switch = rect(&scene, &Button::Run(Op::Prepare)).unwrap();
        assert_eq!((switch.width, switch.height), SWITCH);
        scene.event(Event::Move(switch.x - 60, switch.y + 9), 0);
        assert!(scene.social.hover.is_none());
        scene.pointer_coarse(true);
        assert!(rect(&scene, &Button::Run(Op::Prepare)).unwrap().height >= 44);
        assert!(rect(&scene, &Button::FullProfile).unwrap().height >= 44);
    }
}
