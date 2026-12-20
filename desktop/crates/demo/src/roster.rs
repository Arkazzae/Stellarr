use super::*;
use stellarr_client::Member;
use stellarr_ui::icons::draw as icon;
use view::{avatar, label};

pub(super) fn demo_member(id: String, display_name: String, online: bool) -> Member {
    Member {
        id,
        display_name,
        presence: if online { "online" } else { "offline" }.into(),
        ..Default::default()
    }
}

fn online(m: &Member) -> bool {
    !matches!(m.presence.as_str(), "offline" | "invisible" | "")
}
pub(super) fn state(m: &Member) -> &'static str {
    match m.presence.as_str() {
        "idle" => web!("account.presence.idleLabel"),
        "dnd" => web!("account.presence.dndLabel"),
        _ if online(m) => "Online",
        _ => "Offline",
    }
}

pub(super) struct Card {
    banner: Option<Vec<u8>>,
    id: String,
    anchor: i32,
    active: usize,
    pressed: Option<usize>,
}
impl ChatScene {
    pub fn roster_members(&mut self, members: &[Member]) {
        members.clone_into(&mut self.shell.members);
        if self
            .shell
            .card
            .as_ref()
            .is_some_and(|card| !members.iter().any(|m| m.id == card.id))
        {
            self.shell.card = None;
        }
        self.shell.roster_y = self.shell.roster_y.min(self.roster_limit());
    }
    pub(super) fn roster_toggle(&self) -> Rect {
        let mini = self.geometry.roster.width == 60;
        Rect::new(
            self.geometry.w as i32 - if mini { 46 } else { 38 },
            10,
            32,
            32,
        )
    }
    pub(super) fn roster_top(&self) -> i32 {
        if self.geometry.roster.width == 60 {
            48
        } else {
            52
        }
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
        let mut y = if mini { 48 } else { 64 } - self.shell.roster_y;
        for (on, title) in [
            (true, tr!("W SIECI", "ONLINE", "ONLINE")),
            (false, tr!("POZA SIECIĄ", "OFFLINE", "OFFLINE")),
        ] {
            let rows = self
                .shell
                .members
                .iter()
                .enumerate()
                .filter(|(_, m)| online(m) == on);
            if !mini {
                let count = rows.clone().count();
                if count == 0 {
                    continue;
                }
                visit(
                    None,
                    Rect::new(r.x + 20, y, r.width - 32, 22),
                    &format!("{title}  ·  {count}"),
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
        if online(m) {
            avatar(self, s, x, y, size, &m.id, None);
        } else {
            s.rounded(Rect::new(x, y, size, size), size / 2, rgb(75, 76, 85));
            if !self.draw_avatar(s, &m.id, Rect::new(x, y, size, size)) {
                stellarr_ui::icons::avatar(s, stellarr_ui::icons::avatar_index(&m.id), x, y, size);
            }
        }
        if !online(m) {
            s.rounded(
                Rect::new(x, y, size, size),
                size / 2,
                Color::rgba(23, 23, 26, 135),
            );
        }
        let (x, y) = (x + size as i32 - 5, y + size as i32 - 5);
        let color = match m.presence.as_str() {
            "idle" => rgb(255, 186, 29),
            "dnd" => rgb(250, 60, 67),
            _ if online(m) => MINT,
            _ => DIM,
        };
        s.rounded(Rect::new(x - 2, y - 2, 10, 10), 5, PANEL);
        s.rounded(Rect::new(x, y, 6, 6), 3, color);
        match m.presence.as_str() {
            "idle" => s.rounded(Rect::new(x + 3, y - 1, 4, 4), 2, PANEL),
            "dnd" => s.fill(Rect::new(x + 1, y + 2, 4, 2), PANEL),
            _ if !online(m) => s.rounded(Rect::new(x + 1, y + 1, 4, 4), 2, PANEL),
            _ => {}
        }
    }
    pub(super) fn paint_roster(&self, s: &mut Surface) {
        let g = &self.geometry;
        let r = g.roster;
        let mini = r.width == 60;
        s.fill(r, PANEL);
        s.fill(Rect::new(r.x, 0, 1, g.h), LINE);
        if !mini {
            s.fill(Rect::new(r.x, 51, r.width, 1), LINE);
            icon(s, "users", r.x + 16, 16, 20, BODY);
            draw(s, r.x + 46, 14, web!("roster.people"), 18, INK);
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
        let top = self.roster_top();
        s.with_clip(
            Rect::new(r.x, top, r.width, g.h.saturating_sub(top as u32)),
            |s| {
                if !mini && self.shell.members.is_empty() {
                    draw(s, r.x + 20, 64, web!("roster.empty"), 13, DIM);
                }
                self.roster_layout(|i, row, title| {
                    let Some(i) = i else {
                        draw(s, row.x, row.y, title, 12, DIM);
                        return;
                    };
                    let m = &self.shell.members[i];
                    let key = Some(Control::Person(i));
                    if self.focus.hovered == key || self.focus.focused == key {
                        s.rounded(row, 8, OVER);
                    }
                    self.member_avatar(s, row.x + if mini { 6 } else { 12 }, row.y + 6, 32, m);
                    if !mini {
                        let detail = m
                            .custom_status
                            .as_deref()
                            .filter(|t| !t.is_empty())
                            .or_else(|| self.call_name(&m.id));
                        let right = g.w as i32 - 16;
                        label(
                            s,
                            row.x + 56,
                            row.y + if detail.is_some() { 4 } else { 12 },
                            right,
                            &m.display_name,
                            14,
                            if online(m) { INK } else { DIM },
                        );
                        if let Some(detail) = detail {
                            label(s, row.x + 56, row.y + 23, right, detail, 12, DIM);
                        }
                    }
                });
            },
        );
    }
    fn call_name(&self, id: &str) -> Option<&str> {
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
        let Some(m) = self.shell.members.get(i) else {
            return;
        };
        let mut anchor = 60;
        self.roster_rows(|j, r| {
            if j == i {
                anchor = r.y
            }
        });
        self.shell.card = Some(Card {
            id: m.id.clone(),
            banner: stellarr_client::images::default_banner(&m.id),
            anchor,
            active: 0,
            pressed: None,
        });
    }
}
impl ChatScene {
    fn card_rect(&self, card: &Card) -> Rect {
        let g = &self.geometry;
        let w = g.w.saturating_sub(16).min(320);
        let detail = self
            .shell
            .members
            .iter()
            .find(|m| m.id == card.id)
            .is_some_and(|m| {
                m.pronouns.is_some()
                    || m.custom_status.is_some()
                    || m.bio.is_some()
                    || self.call_name(&m.id).is_some()
            });
        let h = g.h.saturating_sub(16).min(if detail { 344 } else { 254 });
        Rect::new(
            (g.roster.x - w as i32 + if g.roster.width == 264 { 12 } else { 0 })
                .clamp(8, (g.w as i32 - w as i32 - 8).max(8)),
            card.anchor.min(g.h as i32 - h as i32 - 8).max(8),
            w,
            h,
        )
    }
    fn card_buttons(&self, card: &Card) -> Vec<(Rect, &'static str)> {
        let r = self.card_rect(card);
        let mut out = vec![(Rect::new(r.x + r.width as i32 - 38, r.y + 6, 32, 32), "x")];
        if self.live.is_some() {
            out.push((
                Rect::new(
                    r.x + 16,
                    r.y + r.height as i32 - 60,
                    r.width.saturating_sub(32),
                    44,
                ),
                if card.id == self.shell.me_id {
                    tr!(
                        "Mój profil i preferencje",
                        "My profile and preferences",
                        "Profil und Einstellungen"
                    )
                } else {
                    web!("common.message")
                },
            ));
        }
        if self.live.is_some() && card.id != self.shell.me_id {
            out.push((
                Rect::new(r.x + r.width as i32 - 78, r.y + 6, 36, 36),
                self.person_icon(&card.id),
            ));
        }
        out
    }
    pub(super) fn card_event(&mut self, event: &Event) -> bool {
        let Some(card) = self.shell.card.as_ref() else {
            return false;
        };
        let buttons = self.card_buttons(card);
        let rect = self.card_rect(card);
        let hit = self
            .pointer
            .and_then(|(x, y)| buttons.iter().position(|(r, _)| r.contains(x, y)));
        let card = self.shell.card.as_mut().unwrap();
        let clicked = match *event {
            Event::Move(x, y) => {
                self.pointer = Some((x, y));
                if let Some(i) = buttons.iter().position(|(r, _)| r.contains(x, y)) {
                    card.active = i;
                }
                None
            }
            Event::Leave => {
                self.pointer = None;
                None
            }
            Event::Tab { reverse } => {
                card.active =
                    (card.active + if reverse { buttons.len() - 1 } else { 1 }) % buttons.len();
                None
            }
            Event::Down if self.pointer.is_some_and(|(x, y)| !rect.contains(x, y)) => Some(0),
            Event::Down => {
                card.pressed = hit;
                None
            }
            Event::Up => card.pressed.take().filter(|i| Some(*i) == hit),
            Event::Key(Key::Enter | Key::Submit) => Some(card.active),
            Event::Blur | Event::Key(Key::Escape) => Some(0),
            _ => None,
        };
        if let Some(i) = clicked {
            let id = card.id.clone();
            self.shell.card = None;
            self.focus.pressed = None;
            if i > 0 {
                if self.overlay() {
                    self.shell.roster = Some(false);
                    self.relayout();
                }
                if i == 2 {
                    self.person_actions(id);
                } else if id == self.shell.me_id {
                    self.open_account_card();
                } else {
                    self.relationship(id.clone(), stellarr_client::social::Op::Open(id));
                }
            }
        }
        true
    }
    pub(super) fn paint_card(&self, s: &mut Surface) {
        let Some(card) = &self.shell.card else {
            return;
        };
        let Some(m) = self.shell.members.iter().find(|m| m.id == card.id) else {
            return;
        };
        let r = self.card_rect(card);
        let x = r.x + 16;
        let end = r.x + r.width as i32 - 16;
        s.rounded(r, 15, PANEL);
        s.border(r, 15, 1, LINE);
        s.with_clip(r, |s| {
            s.rounded(
                Rect::new(r.x + 1, r.y + 1, r.width.saturating_sub(2), 65),
                14,
                SOFT,
            );
            if let Some(bytes) = &card.banner {
                s.bitmap(Rect::new(r.x, r.y, r.width, 88), 320, 88, bytes, false);
            }
            self.member_avatar(s, x, r.y + 56, 64, m);
            label(s, x, r.y + 136, end, &m.display_name, 20, INK);
            let mut handle = state(m).to_owned();
            if !m.username.is_empty() {
                handle = format!("@{}", m.username);
            }
            label(s, x, r.y + 164, end, &handle, 13, BODY);
            let mut y = r.y + 190;
            for detail in [
                m.pronouns.as_deref(),
                m.custom_status.as_deref(),
                self.call_name(&m.id),
                m.bio.as_deref(),
            ]
            .into_iter()
            .flatten()
            {
                for line in wrap(detail, 13, r.width.saturating_sub(32)) {
                    if y + 18 > r.y + r.height as i32 - 64 {
                        break;
                    }
                    label(s, x, y, end, line, 13, BODY);
                    y += 18;
                }
            }
            for (i, (b, name)) in self.card_buttons(card).into_iter().enumerate() {
                if i != 1 {
                    s.rounded(b, 16, Color::rgba(0, 0, 0, 160));
                    icon(s, name, b.x + 8, b.y + 8, 16, WHITE);
                } else {
                    s.rounded(b, 10, FIELD);
                    s.border(b, 10, 1, LINE);
                    label(s, b.x + 12, b.y + 12, end - 38, name, 13, BODY);
                    icon(
                        s,
                        if m.id == self.shell.me_id {
                            "edit"
                        } else {
                            "send"
                        },
                        end - 30,
                        b.y + 14,
                        16,
                        BODY,
                    );
                }
                if i == card.active {
                    s.border(b, 8, 1, LILAC);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn card_tracks_identity_on_reorder_and_closes_on_removal() {
        for w in [680, 1280, 1440] {
            let mut scene =
                ChatScene::connected(w, 700, "Klub".into(), "Ja".into(), vec!["ogólny".into()]);
            let a = demo_member("a".into(), "Ada".into(), true);
            let b = demo_member("b".into(), "Mira".into(), false);
            scene.roster_members(&[a.clone(), b.clone()]);
            if w < 1024 {
                scene.activate(Control::Roster);
            }
            let (_, r) = scene
                .controls()
                .into_iter()
                .find(|(c, _)| *c == Control::Person(0))
                .unwrap();
            for e in [Event::Move(r.x + 10, r.y + 15), Event::Down, Event::Up] {
                scene.event(e, 0);
            }
            assert!(scene.shell.card.is_some());
            scene.roster_members(&[b.clone(), a.clone()]);
            scene.draw(&mut Surface::new(w, 700));
            scene.event(Event::Tab { reverse: false }, 0);
            scene.event(Event::Key(Key::Enter), 0);
            assert!(
                matches!(scene.take_action(),Some(Action::Social(stellarr_client::social::Op::Open(id))) if id=="a")
            );
            scene.social.open = false;
            scene.show_card(1);
            scene.roster_members(&[b]);
            assert!(scene.shell.card.is_none());
        }
    }
}
