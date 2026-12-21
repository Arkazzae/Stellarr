use super::*;
use stellarr_client::Member;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::Pose;
use stellarr_ui::text::{Face, LineBox, centred_in};
use view::{label, label_face};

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
pub(super) use card::Card;
pub(super) use menu::{Item as MenuItem, Menu, Origin, Slot};
impl ChatScene {
    pub fn roster_members(&mut self, members: &[Member]) {
        members.clone_into(&mut self.shell.members);
        if self
            .shell
            .card
            .as_ref()
            .is_some_and(|card| !members.iter().any(|m| m.id == card.id))
        {
            self.clear_profile_input();
        }
        self.drop_stale_menu();
        self.account_heard();
        self.shell.roster_y = self.shell.roster_y.min(self.roster_limit());
    }
    pub(super) fn roster_toggle(&self) -> Rect {
        let mini = self.geometry.roster.width == 60;
        Rect::new(
            self.geometry.w as i32 - if mini { 46 } else { 38 },
            if !mini && self.geometry.w < 768 {
                12
            } else {
                10
            },
            32,
            32,
        )
    }
    pub(super) fn roster_top(&self) -> i32 {
        if self.geometry.roster.width == 60 {
            48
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
    /// hover or focus, always with coarse pointers, never in the avatar column.
    pub(super) fn person_more(&self, row: Rect) -> Option<Rect> {
        if self.live.is_none() || self.geometry.roster.width == 60 {
            return None;
        }
        let end = row.x + row.width as i32;
        Some(if self.coarse_roster() {
            Rect::new(end - 44, row.y, 44, 44)
        } else {
            Rect::new(end - 36, row.y + 6, 32, 32)
        })
    }
    fn coarse_roster(&self) -> bool {
        self.shell.coarse || self.geometry.w < 768
    }
    pub(super) fn roster_limit(&self) -> i32 {
        let extra = if self.geometry.roster.width == 60 {
            54
        } else {
            140
        };
        (self.shell.members.len() as i32 * 44 + extra - self.geometry.h as i32).max(0)
    }
    fn roster_layout(&self, mut visit: impl FnMut(Option<usize>, Rect, &str)) {
        if self.geometry.roster.width == 0 {
            return;
        }
        let r = self.geometry.roster;
        let mini = r.width == 60;
        let mut y = if mini { 48 } else { self.roster_top() + 12 } - self.shell.roster_y;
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
                visit(
                    None,
                    Rect::new(r.x + 20, y, r.width - 32, 22),
                    &format!("{} · {count}", title.to_uppercase()),
                );
                y += 22;
            }
            for (i, _) in rows {
                if y >= self.geometry.h as i32 {
                    return;
                }
                if y + 44 > self.roster_top() {
                    visit(Some(i), Rect::new(r.x + 8, y, r.width - 16, 44), "");
                }
                y += 44;
            }
            if !mini {
                y += 16;
            }
        }
    }
    pub(super) fn roster_rows(&self, mut visit: impl FnMut(usize, Rect)) {
        self.roster_layout(|i, r, _| {
            if let Some(i) = i {
                visit(i, r)
            }
        });
    }
    pub(super) fn member_avatar(&self, s: &mut Surface, x: i32, y: i32, size: u32, m: &Member) {
        let at = Rect::new(x, y, size, size);
        self.person_face(s, at, &m.id, Some(&m.presence), PANEL)
    }
    pub(super) fn paint_roster(&self, s: &mut Surface) {
        let g = &self.geometry;
        let r = g.roster;
        let mini = r.width == 60;
        if self.overlay() {
            self.drawer_shadow(s, r);
        }
        s.fill(r, PANEL);
        if !self.overlay() {
            s.fill(Rect::new(r.x, 0, 1, g.h), LINE);
        }
        let top = self.roster_top();
        if !mini {
            let dy = (top - 52) / 2;
            s.fill(Rect::new(r.x, top - 1, r.width, 1), LINE);
            icon(s, "users", r.x + 16, 16 + dy, 20, BODY);
            let y = LineBox::in_head(18, 2250, 0, top as u32);
            draw(s, r.x + 46, y, web!("roster.people"), 18, INK);
        }
        let b = self.roster_toggle();
        if self.focus.hovered == Some(Control::Roster)
            || self.focus.focused == Some(Control::Roster)
        {
            s.rounded(b, 8, OVER);
        }
        icon(
            s,
            if mini { "caretL" } else { "x" },
            b.x + 8,
            b.y + 8,
            16,
            DIM,
        );
        s.with_clip(
            Rect::new(r.x, top, r.width, g.h.saturating_sub(top as u32)),
            |s| {
                if !mini && self.shell.members.is_empty() {
                    draw(s, r.x + 20, top + 18, web!("roster.empty"), 13, DIM);
                }
                let mut away = vec![];
                self.roster_layout(|i, row, title| {
                    let Some(i) = i else {
                        // `.group-caption`: 11 px at 600, 0.08 em apart.
                        Face::new(11, 600)
                            .tracking(80)
                            .draw(s, row.x, row.y + 1, title, DIM);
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
            },
        );
    }
    fn paint_member(&self, s: &mut Surface, i: usize, row: Rect) {
        let g = &self.geometry;
        let mini = g.roster.width == 60;
        let m = &self.shell.members[i];
        let seated = self.call_name(&m.id).is_some();
        let keys = [Some(Control::Person(i)), Some(Control::PersonMore(i))];
        let lit = keys.contains(&self.focus.hovered)
            || keys.contains(&self.focus.focused)
            || self.menu_for(&m.id);
        if lit {
            s.rounded(row, 8, OVER);
        }
        let x = row.x + if mini { 6 } else { 12 };
        let at = Rect::new(x, row.y + 6, 32, 32);
        // In a call the ring speaks in place of the dot.
        let speaking = seated && self.speaking(&m.id);
        self.speaking_ring(s, "people", at, &m.id, speaking);
        let presence = (!seated).then_some(m.presence.as_str());
        self.person_face(s, at, &m.id, presence, PANEL);
        if mini {
            return;
        }
        let more = self
            .person_more(row)
            .filter(|_| lit || self.coarse_roster());
        let right = more.map_or(g.w as i32 - 16, |b| b.x - 4);
        let name = Face::new(14, 500);
        let y = row.y + centred_in(14, 14 * 130, row.height);
        label_face(s, row.x + 56, y, right, &m.display_name, name, INK);
        if let Some(b) = more {
            let hot = self.focus.hovered == keys[1]
                || self.focus.focused == keys[1]
                || self.menu_for(&m.id);
            if !self.coarse_roster() {
                s.rounded(b, 6, if hot { FIELD } else { PANEL });
            }
            let ink = if hot { INK } else { DIM };
            let c = (b.x + b.width as i32 / 2 - 8, b.y + b.height as i32 / 2 - 8);
            icon(s, "dots", c.0, c.1, 16, ink);
        }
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
        let mut anchor = self.geometry.roster;
        self.roster_rows(|j, r| {
            if j == i {
                anchor = r
            }
        });
        self.show_profile(i, anchor)
    }
}
#[cfg(test)]
pub(crate) mod tests;
