use super::*;
use crate::suggestions::people::scroll_mark;
use stellarr_client::Member;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{FAST, Pose};
use stellarr_ui::text::{Face, LineBox};
use view::{label, label_face};

/// `.group-caption` with the 4 px under it: a 17.6 px line of 11 px text.
const CAPTION: f32 = 21.6;
/// What the list keeps for its scrollbar once it scrolls.
const GUTTER: u32 = 8;

pub(super) fn demo_member(id: String, display_name: String, online: bool) -> Member {
    Member {
        id,
        display_name,
        presence: if online { "online" } else { "offline" }.into(),
        ..Default::default()
    }
}

fn online(m: &Member) -> bool {
    !face::away(&m.presence)
}
/// Someone else's presence, in the web's words for it beside a name.
pub(super) fn state(m: &Member) -> &'static str {
    match m.presence.as_str() {
        "idle" => web!("presence.idle"),
        "dnd" => web!("presence.dnd"),
        _ if online(m) => web!("presence.online"),
        _ => web!("presence.offline"),
    }
}
/// Your own presence, worded as the choice it is, as the web's account row
/// has it: looking absent reads as invisible, not offline.
pub(super) fn own_state(m: &Member) -> &'static str {
    match m.presence.as_str() {
        "idle" => web!("account.presence.idleLabel"),
        "dnd" => web!("account.presence.dndLabel"),
        _ if online(m) => web!("account.presence.onlineLabel"),
        _ => web!("account.presence.offlineLabel"),
    }
}

mod card;
mod menu;
pub(super) use card::{Anchor, Answer, Card, Posted};
pub(super) use menu::{Item as MenuItem, Menu, Origin, Slot};
impl ChatScene {
    pub fn roster_members(&mut self, members: &[Member]) {
        members.clone_into(&mut self.shell.members);
        self.append_bots();
        self.roster_changed();
    }
    pub fn roster_bots(&mut self, bots: Vec<stellarr_client::RosterBot>) {
        self.shell
            .members
            .retain(|m| !self.shell.bots.iter().any(|b| b.author_id == m.id));
        self.shell.bots = bots;
        self.append_bots();
        self.roster_changed();
    }
    fn append_bots(&mut self) {
        for b in &self.shell.bots {
            self.shell.members.push(Member {
                username: b.slug.clone(),
                ..demo_member(b.author_id.clone(), b.name.clone(), b.online)
            });
        }
    }
    pub(crate) fn roster_bot(&self, id: &str) -> bool {
        self.shell.bots.iter().any(|b| b.author_id == id)
    }
    fn roster_changed(&mut self) {
        if self
            .shell
            .card
            .as_ref()
            .is_some_and(|card| !self.shell.members.iter().any(|m| m.id == card.id))
        {
            self.clear_profile_input();
        }
        self.drop_stale_menu();
        self.account_heard();
        self.shell.roster_y = self.shell.roster_y.min(self.roster_limit());
    }
    /// The list is a drawer over the room, open or not.
    fn over_room(&self) -> bool {
        self.geometry.w < 1024
    }
    /// Where the list's own box starts: past the line beside the room,
    /// which a drawer has no need of.
    fn roster_left(&self) -> i32 {
        self.geometry.roster.x + i32::from(!self.over_room())
    }
    pub(super) fn roster_toggle(&self) -> Rect {
        let r = self.geometry.roster;
        let side = self.screen().button(32);
        if r.width == 60 {
            // Half a pixel off the middle, which goes to the right.
            return Rect::new(r.x + (62 - side as i32) / 2, 12, side, side);
        }
        // 8 px from the edge, 12 in the header of a narrow window.
        let (end, head) = if self.geometry.w < 768 {
            (12, 56)
        } else {
            (8, 52)
        };
        let x = self.roster_left() + r.width as i32 - end - side as i32;
        Rect::new(x, (head - side as i32) / 2, side, side)
    }
    pub(super) fn roster_top(&self) -> i32 {
        if self.geometry.roster.width == 60 {
            // The faces start 10 px under the button.
            16 + self.screen().button(32) as i32
        } else if self.geometry.w < 768 {
            56
        } else {
            52
        }
    }
    /// Someone seated in a voice room is reachable whatever their presence says.
    pub(super) fn reachable(&self, m: &Member) -> bool {
        online(m) || self.call_name(&m.id).is_some()
    }
    /// The trailing button that opens the member menu, as on web: there on
    /// hover or focus, always for a finger, never in the avatar column.
    pub(super) fn person_more(&self, row: Rect) -> Option<Rect> {
        if self.live.is_none() || self.geometry.roster.width == 60 {
            return None;
        }
        let end = row.x + row.width as i32;
        Some(if self.shell.coarse {
            Rect::new(end - 44, row.y, 44, 44)
        } else {
            Rect::new(end - 36, row.y + 6, 32, 32)
        })
    }
    pub(super) fn roster_limit(&self) -> i32 {
        let n = self.shell.members.len() as i32;
        let h = self.geometry.h as i32;
        if self.geometry.roster.width == 60 {
            return (self.roster_top() + 6 + 44 * n - h).max(0);
        }
        let on = self.shell.members.iter().filter(|m| self.reachable(m));
        let on = on.count() as i32;
        let groups = i32::from(on > 0) + i32::from(on < n);
        // 12 px over the list, 16 between its groups and under them.
        let tall = 12. + groups as f32 * (CAPTION + 16.) + (44 * n) as f32;
        (tall.ceil() as i32 + self.roster_top() - h).max(0)
    }
    /// The part of the list that scrolls, under its header.
    pub(crate) fn roster_view(&self) -> Rect {
        let (r, top) = (self.geometry.roster, self.roster_top());
        Rect::new(r.x, top, r.width, r.height.saturating_sub(top as u32))
    }
    /// The pointer is over the open list.
    pub(super) fn over_people(&self) -> bool {
        self.roster_shown()
            && self.page_pointer().is_some_and(|(x, y)| {
                let view = self.roster_view();
                view.width > 60 && view.contains(x, y)
            })
    }
    /// `.roster-list:hover` or `:focus-within`: nowhere else does the bar
    /// show, and the column of faces has none.
    pub(crate) fn people_bar(&self) -> bool {
        let row = matches!(
            self.focus.focused,
            Some(Control::Person(_) | Control::PersonMore(_))
        );
        let within = row && !self.keys_in_pop();
        self.geometry.roster.width != 60 && (within || self.over_people())
    }
    /// The captions on the screen, each with the person that follows it.
    pub(crate) fn roster_heads(&self) -> Vec<(usize, Rect, String)> {
        let list = self.roster_view();
        let (mut heads, mut head) = (vec![], None);
        self.roster_layout(|i, r, title, count| match i {
            None => {
                head = r
                    .intersection(list)
                    .map(|r| (r, format!("{title} {count}")))
            }
            Some(i) => heads.extend(head.take().map(|(r, words)| (i, r, words))),
        });
        heads
    }
    /// The captions and the people on the screen.
    fn roster_layout(&self, mut visit: impl FnMut(Option<usize>, Rect, &str, usize)) {
        let r = self.geometry.roster;
        if r.width == 0 {
            return;
        }
        let mini = r.width == 60;
        let h = self.geometry.h as i32;
        let top = self.roster_top();
        let start = top + if mini { 6 } else { 12 } - self.shell.roster_y;
        let mut y = start as f32;
        let (x, width) = if mini {
            (r.x + 15, 32)
        } else {
            let gutter = if self.roster_limit() > 0 { GUTTER } else { 0 };
            (self.roster_left() + 12, r.width - 24 - gutter)
        };
        let tall = if mini { 32 } else { 44 };
        for (on, title) in [
            (true, web!("presence.online")),
            (false, web!("presence.offline")),
        ] {
            let rows = self
                .shell
                .members
                .iter()
                .enumerate()
                .filter(|(_, m)| self.reachable(m) == on);
            if !mini {
                let count = rows.clone().count();
                if count == 0 {
                    continue;
                }
                let line = Rect::new(x + 8, y.round() as i32, width - 16, 18);
                visit(None, line, title, count);
                y += CAPTION;
            }
            for (i, _) in rows {
                let at = y.round() as i32;
                if at >= h {
                    return;
                }
                if at + tall as i32 > top {
                    visit(Some(i), Rect::new(x, at, width, tall), "", 0);
                }
                y += 44.;
            }
            if !mini {
                y += 16.;
            }
        }
    }
    pub(super) fn roster_rows(&self, mut visit: impl FnMut(usize, Rect)) {
        self.roster_layout(|i, r, _, _| {
            if let Some(i) = i {
                visit(i, r)
            }
        });
    }
    /// How far under the pixel it is drawn from the web has the row of
    /// person `i`, in tenths: each caption over it ends on a fraction.
    fn row_rest(&self, i: usize) -> i32 {
        let members = &self.shell.members;
        if self.geometry.roster.width == 60 || i >= members.len() {
            return 0;
        }
        let second = !self.reachable(&members[i]) && members.iter().any(|m| self.reachable(m));
        let over = CAPTION * if second { 2. } else { 1. };
        (10. * (over - over.round())).round() as i32
    }
    /// How many device pixels from its place the web has the row of person
    /// `i`, which is laid out from the left. The line it starts past is
    /// whole device pixels, at 150 % thinner than a logical one, and the
    /// captions over it end on a fraction.
    fn row_nudge(&self, scale: f32, i: usize) -> (f64, f64) {
        let scale = f64::from(scale);
        if scale == 1. {
            return (0., 0.);
        }
        let line = if self.over_room() {
            0.
        } else {
            (scale + 1e-3).floor().max(1.) - scale
        };
        // The column's faces stand in the middle of what the line leaves.
        let across = if self.geometry.roster.width == 60 {
            (line - scale) / 2.
        } else {
            line
        };
        (across, f64::from(self.row_rest(i)) * scale / 10.)
    }
    pub(super) fn paint_roster(&self, s: &mut Surface) {
        let g = &self.geometry;
        let r = g.roster;
        if self.over_room() {
            self.drawer_shadow(s, r);
            s.fill(r, PANEL);
        } else {
            self.surface(s, r, PANEL);
            s.border_start(Rect::new(r.x, 0, 1, g.h), LINE);
        }
        if r.width == 60 {
            let pose = s.play("people.column", (), &crate::dialog::VIEW_IN);
            s.group(pose, r, |s| {
                self.paint_roster_toggle(s, "caretL", 16);
                self.paint_people(s);
            });
            return;
        }
        let top = self.roster_top();
        let dy = (top - 52) / 2;
        let left = self.roster_left();
        let rule = self.appearance.tones.line_subtle;
        s.border_end(Rect::new(left, top - 1, r.width, 1), rule);
        icon(s, "users", left + 16, 16 + dy, 19, BODY);
        let y = LineBox::in_head(18, 2250, 0, top as u32);
        draw(s, left + 45, y, web!("roster.people"), 18, INK);
        self.paint_roster_toggle(s, "x", 17);
        self.paint_people(s);
    }
    /// The button that opens the list out of its column or puts it away.
    fn paint_roster_toggle(&self, s: &mut Surface, name: &str, size: u32) {
        let b = self.roster_toggle();
        let c = Control::Roster;
        let on = if self.focus.hovered == Some(c) {
            1f32
        } else {
            0.
        };
        let lit = (s.ease("people.toggle", (), on, FAST) * 255.).round() as u8;
        self.rail_wash(s, b, 6, OVER, lit);
        // The narrow header is the window's own bar: its mark is stronger,
        // and stays so under the pointer.
        let ink = if self.geometry.w < 768 {
            self.rail_tone(BODY)
        } else {
            self.rail_lit(DIM, INK, lit)
        };
        let inset = (b.width as i32 - size as i32) / 2;
        // An odd mark is half a pixel off, which goes to the right.
        let x = b.x + (b.width as i32 + 1 - size as i32) / 2;
        icon(s, name, x, b.y + inset, size, ink);
        self.rail_focus(s, c, b);
    }
    fn paint_people(&self, s: &mut Surface) {
        let r = self.geometry.roster;
        let list = self.roster_view();
        s.with_clip(list, |s| {
            if r.width != 60 && self.shell.members.is_empty() {
                let x = self.roster_left() + 20;
                draw(s, x, list.y + 18, web!("roster.empty"), 13, DIM);
            }
            let mut away = vec![];
            self.roster_layout(|i, row, title, count| {
                let Some(i) = i else {
                    // `.group-caption`: 11 px at 600, 0.08 em apart, its
                    // count after a dot with 5 px on either side.
                    let face = Face::new(11, 600).tracking(80);
                    let mut x = i64::from(row.x) << 6;
                    let title = title.to_uppercase();
                    for part in [title.as_str(), "·", &count.to_string()] {
                        let face = face.tabular();
                        face.draw_run(s, x, row.y + 1, part, DIM);
                        x += face.run_advance(part) as i64 + (5 << 6);
                    }
                    return;
                };
                if self.reachable(&self.shell.members[i]) {
                    self.paint_member(s, i, row);
                } else {
                    away.push((i, row));
                }
            });
            // `.person.offline` and `.av.dim`: the whole row at 60%. No
            // two rows overlap, so one group stands for them all.
            if !away.is_empty() {
                s.group(Pose::faded(0.6), r, |s| {
                    for (i, row) in away {
                        self.paint_member(s, i, row);
                    }
                });
            }
            if self.people_bar() {
                let high = list.height as i32 + self.roster_limit();
                scroll_mark(s, list, high, self.shell.roster_y);
            }
        });
    }
    fn paint_member(&self, s: &mut Surface, i: usize, row: Rect) {
        s.nudged(self.row_nudge(s.scale(), i), |s| {
            self.paint_roster_person(s, i, row)
        })
    }
    fn paint_roster_person(&self, s: &mut Surface, i: usize, row: Rect) {
        let mini = self.geometry.roster.width == 60;
        let m = &self.shell.members[i];
        let seated = self.call_name(&m.id).is_some();
        let (main, more) = (Control::Person(i), Control::PersonMore(i));
        let (hover, focus) = (self.focus.hovered, self.focus.focused);
        let over = hover == Some(main) || hover == Some(more);
        let level = |s: &mut Surface, name: &str, on: bool| {
            let to = if on { 1f32 } else { 0. };
            (s.ease(name, m.id.as_str(), to, FAST) * 255.).round() as u8
        };
        let face = if mini {
            row
        } else {
            let lit = level(s, "people.row", over);
            self.rail_wash(s, row, 10, OVER, lit);
            Rect::new(row.x + 8, row.y + 6, 32, 32)
        };
        // In a call the ring speaks in place of the dot.
        let speaking = seated && self.speaking(&m.id);
        self.speaking_ring(s, "people", face, &m.id, speaking);
        let bot = self.roster_bot(&m.id);
        if bot {
            s.rounded(face, 16, self.appearance.tones.accent_quiet);
            icon(s, "bot", face.x + 6, face.y + 6, 20, INK);
        } else {
            self.bare_face(s, face, &m.id, seated || online(m));
        }
        if !seated {
            let (x, y, size) = (face.x, face.y, face.width);
            let tones = &self.appearance.tones;
            view::presence_dot(s, x, y, size, &m.presence, PANEL, tones);
        }
        if mini {
            // `brightness(1.08)`, as near as a wash of white comes to it.
            if over {
                s.rounded(row, 16, Color::rgba(255, 255, 255, 15));
            }
            self.rail_focus_in(s, main, row, 16);
            return;
        }
        // The button lies over the name's end: the name does not move.
        let end = row.x + row.width as i32 - 8;
        let right = end - if self.shell.coarse { 40 } else { 0 };
        let name = Face::new(14, 500);
        let y = LineBox::centred_in(14, 14 * 130, row.y, row.height);
        let right = if bot {
            let tag = web!("integration.tag.bot");
            let tag_font = Face::new(11, 600);
            let wide = tag_font.width(tag) + 10;
            let x = (row.x + 60 + name.width(&m.display_name) as i32).min(right - wide as i32 - 24);
            s.rounded(
                Rect::new(x, row.y + 13, wide, 18),
                5,
                self.appearance.tones.accent_quiet,
            );
            label_face(
                s,
                x + 5,
                LineBox::centred_in(11, 1400, row.y, row.height),
                right,
                tag,
                tag_font,
                INK,
            );
            x - 5
        } else {
            right
        };
        label_face(s, row.x + 52, y, right, &m.display_name, name, INK);
        let inner = Rect::new(row.x + 8, row.y, row.width - 16, row.height);
        self.rail_focus_in(s, main, inner, 10);
        let Some(b) = self.person_more(row) else {
            return;
        };
        let near = over || focus == Some(main) || focus == Some(more);
        let shown = level(s, "people.more", near || self.shell.coarse);
        let hot = level(
            s,
            "people.dots",
            hover == Some(more) || self.menu_for(&m.id),
        );
        if shown == 0 {
            return;
        }
        s.group(Pose::faded(f32::from(shown) / 255.), b, |s| {
            if !self.shell.coarse {
                s.rounded(b, 6, self.rail_lit(PANEL, OVER, hot));
            }
            let inset = (b.width as i32 - 15) / 2;
            let ink = self.rail_lit(DIM, INK, hot);
            // Half a pixel more goes to the right.
            let x = b.x + (b.width as i32 + 1 - 15) / 2;
            icon(s, "dots", x, b.y + inset, 15, ink);
        });
        self.rail_focus_in(s, more, b, 6);
    }
    /// What a face says without its name beside it: the name, and the
    /// presence or, in a call, whether they speak.
    pub(super) fn face_words(&self, i: usize) -> Option<String> {
        let m = self.shell.members.get(i)?;
        let state = match self.call_name(&m.id) {
            Some(_) if self.speaking(&m.id) => web!("roster.speaking"),
            Some(_) => web!("roster.silent"),
            None => state(m),
        };
        if self.roster_bot(&m.id) {
            return Some(format!(
                "{}, {}, {state}",
                m.display_name,
                web!("integration.tag.bot")
            ));
        }
        Some(format!("{}, {state}", m.display_name))
    }
    pub(super) fn speaking(&self, id: &str) -> bool {
        self.voice.as_ref().is_some_and(|v| {
            v.participants().iter().any(|p| p.user_id == id && !p.muted) && v.speaking(id)
        })
    }
    pub(super) fn call_name(&self, id: &str) -> Option<&str> {
        let v = self.voice.as_ref()?;
        v.rooms
            .iter()
            .find(|room| {
                v.members
                    .get(&room.id)
                    .is_some_and(|ms| ms.iter().any(|m| m.user_id == id))
            })
            .map(|room| room.name.as_str())
    }
    pub(super) fn show_card(&mut self, i: usize) {
        let mut listed = false;
        self.roster_rows(|j, _| listed |= j == i);
        let anchor = if listed {
            Anchor::Row
        } else {
            Anchor::Fixed(self.geometry.roster)
        };
        self.show_profile(i, anchor)
    }
}
#[cfg(test)]
pub(crate) mod tests;
