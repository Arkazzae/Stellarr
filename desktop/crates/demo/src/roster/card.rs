use super::*;
use stellarr_client::chat_ops::agenda::clock::profile_date;
use stellarr_client::social::{Membership, Op, Secret};

pub(crate) struct Card {
    banner: Option<Vec<u8>>,
    facts: Option<Membership>,
    pub(super) id: String,
    anchor: Rect,
    draft: Draft,
    active: Button,
    pressed: Option<Button>,
    scroll: i32,
    /// Someone from the friends lists who is not a member of this server.
    person: Option<Member>,
}
impl Drop for Card {
    fn drop(&mut self) {
        drop(Secret::new(std::mem::take(&mut self.draft.body)));
        stellarr_ui::text::clear_cache();
    }
}

#[derive(Clone, PartialEq, Eq)]
enum Button {
    Input,
    Send,
    More,
    Edit,
    Relation(Op),
    Link(String),
}
struct Layout {
    rect: Rect,
    buttons: Vec<(Rect, Button, &'static str)>,
    lines: inline::profile::Profile,
    since: Option<String>,
    note: Vec<&'static str>,
    max_scroll: i32,
}
impl Layout {
    fn input(&self) -> Option<Rect> {
        let r = self.buttons.iter().find(|(_, b, _)| *b == Button::Input)?.0;
        Some(Rect::new(
            r.x + 10,
            r.y + (r.height as i32 - 22) / 2,
            r.width.saturating_sub(14),
            22,
        ))
    }
}
impl ChatScene {
    pub(crate) fn profile_facts(&mut self, id: &str, facts: Option<Membership>) {
        if let Some(c) = self.shell.card.as_mut().filter(|c| c.id == id) {
            c.facts = facts;
        }
    }
    pub(crate) fn show_profile(&mut self, i: usize, anchor: Rect) {
        let Some(m) = self.shell.members.get(i) else {
            return;
        };
        self.open_card(m.id.clone(), m.banner_url.clone(), anchor);
    }
    /// The card for someone the friends lists know; a member gets the
    /// member card.
    pub(crate) fn show_person(&mut self, person: Member, anchor: Rect) {
        match self.shell.members.iter().position(|m| m.id == person.id) {
            Some(i) => self.show_profile(i, anchor),
            None => {
                self.open_card(person.id.clone(), person.banner_url.clone(), anchor);
                if let Some(c) = self.shell.card.as_mut() {
                    c.person = Some(person);
                }
            }
        }
    }
    fn open_card(&mut self, id: String, banner_url: Option<String>, anchor: Rect) {
        if self.live.is_some() && self.action.is_none() {
            self.action = Some(Action::Social(Op::Profile(id.clone(), banner_url)));
        }
        let active = if id == self.shell.me_id {
            Button::Edit
        } else if self.social.list.blocked.iter().any(|u| u.id == id) {
            Button::More
        } else {
            Button::Input
        };
        self.preedit.clear();
        self.shell.card = Some(Card {
            banner: stellarr_client::images::default_banner(&id),
            id,
            facts: None,
            anchor,
            draft: Draft::default(),
            active,
            pressed: None,
            scroll: 0,
            person: None,
        });
    }
    /// The person on the card: a member, else the friends lists' copy.
    fn card_person<'a>(&'a self, c: &'a Card) -> Option<&'a Member> {
        let member = self.shell.members.iter().find(|m| m.id == c.id);
        member.or(c.person.as_ref())
    }
    fn profile_layout(&self, c: &Card, m: &Member) -> Layout {
        let g = &self.geometry;
        let w = g.w.saturating_sub(24).min(320);
        let me = c.id == self.shell.me_id;
        let blocked = self.social.list.blocked.iter().any(|u| u.id == c.id);
        let can_write = self.live.is_some() && !me && !blocked;
        let note = if blocked {
            tr!(
                "Zablokowany. Nie widzi Twoich wiadomości.",
                "Blocked. They cannot see your messages.",
                "Blockiert. Diese Person kann Ihre Nachrichten nicht sehen."
            )
        } else if self
            .social
            .list
            .requests
            .iter()
            .any(|r| r.user.id == c.id && r.direction == "outgoing")
        {
            tr!(
                "Zaproszenie czeka na odpowiedź.",
                "The invite is waiting for a response.",
                "Die Einladung wartet auf eine Antwort."
            )
        } else {
            ""
        };
        let note: Vec<_> = wrap(note, 13, w.saturating_sub(32).max(16))
            .filter(|l| !l.is_empty())
            .collect();
        let since = self
            .social
            .list
            .friends
            .iter()
            .find(|f| f.user.id == c.id)
            .and_then(|f| profile_date(f.since.as_deref()?));
        let lines = inline::profile::Profile::new(
            w.saturating_sub(32).max(16),
            &self.images.emoji,
            m.custom_status.as_deref(),
            m.bio.as_deref(),
            self.call_name(&c.id),
        );
        let touch = g.w < 768 || self.shell.coarse;
        let field = if touch { 52 } else { 42 };
        let full = 194
            + lines.height()
            + if c.facts.is_some() { 80 } else { 0 }
            + if since.is_some() { 32 } else { 0 }
            + note.len() as u32 * 22
            + if note.is_empty() { 0 } else { 4 }
            + if can_write { field + 14 } else { 7 };
        let h = g.h.saturating_sub(24).min(full);
        let a = c.anchor;
        let right = a.x + a.width as i32 + 8;
        let left = a.x - w as i32 - 8;
        let bottom = g.h as i32 - h as i32 - 12;
        let (x, y) = if right + w as i32 + 12 <= g.w as i32 {
            (right, a.y)
        } else if left >= 12 {
            (left, a.y)
        } else {
            (
                a.x,
                if a.y > g.h as i32 / 2 {
                    a.y - h as i32 - 8
                } else {
                    a.y + a.height as i32 + 8
                },
            )
        };
        let rect = Rect::new(
            x.clamp(12, (g.w as i32 - w as i32 - 12).max(12)),
            y.clamp(12, bottom.max(12)),
            w,
            h,
        );
        let end = rect.x + w as i32 - 12;
        let mut buttons = vec![];
        if can_write {
            let y = rect.y + h as i32 - field as i32 - 16;
            buttons.push((
                Rect::new(rect.x + 16, y, w.saturating_sub(76), field),
                Button::Input,
                "",
            ));
            buttons.push((Rect::new(end - 48, y, 44, field), Button::Send, "send"));
        }
        if self.live.is_some() {
            let size = if touch { 44 } else { 36 };
            let tool = |i| {
                Rect::new(
                    end - size - i * (size + 8),
                    rect.y + 12,
                    size as u32,
                    size as u32,
                )
            };
            if me {
                buttons.push((tool(0), Button::Edit, "edit"))
            } else {
                let relations = self.relations(&c.id);
                let last = relations.len() as i32 - 1;
                for (i, (_, op)) in relations.into_iter().enumerate() {
                    let icon = match op {
                        Op::Invite(_) => "userAdd",
                        Op::Unblock(_) => "ban",
                        Op::Accept(_) => "tick",
                        Op::Dismiss(_) => "x",
                        _ => continue,
                    };
                    buttons.push((tool(last - i as i32), Button::Relation(op), icon));
                }
                let more = Rect::new(rect.x + 12, rect.y + 12, size as u32, size as u32);
                // The member menu acts on members of this server only.
                if c.person.is_none() && more.x + size + 8 <= tool(last.max(0)).x {
                    buttons.push((more, Button::More, "dots"));
                }
            }
        }
        Layout {
            rect,
            buttons,
            lines,
            since,
            note,
            max_scroll: (full - h) as i32,
        }
    }
    /// Where the open card is drawn; none while it has nobody to show.
    pub(crate) fn card_rect(&self) -> Option<Rect> {
        let c = self.shell.card.as_ref()?;
        let m = self.card_person(c)?;
        Some(self.profile_layout(c, m).rect)
    }
    pub(crate) fn profile_ime(&self) -> Option<(i32, i32)> {
        let c = self.shell.card.as_ref()?;
        let m = self.card_person(c)?;
        let r = self.profile_layout(c, m).input()?;
        (c.active == Button::Input).then_some((
            r.x + caret_x(&c.draft.body, 15, c.draft.caret).min(r.width) as i32,
            r.y + 22,
        ))
    }
    /// What of the open card is under the pointer.
    fn card_hit(&self, c: &Card, l: &Layout) -> Option<Button> {
        let (x, y) = self.pointer?;
        let button = l.buttons.iter().find(|(r, ..)| r.contains(x, y));
        if let Some((_, b, _)) = button {
            return Some(b.clone());
        }
        let r = l.rect;
        if !r.contains(x, y) || l.input().is_some_and(|input| y >= input.y - 14) {
            return None;
        }
        let top = r.y - c.scroll.min(l.max_scroll) + 184;
        let link = l.lines.layout(r.x + 16, top, None, Some((x, y)));
        link.map(Button::Link)
    }
    /// While a card is open, which keeps the pointer.
    pub(crate) fn card_cursor(&self) -> Option<Cursor> {
        let c = self.shell.card.as_ref()?;
        let l = self.profile_layout(c, self.card_person(c)?);
        Some(match self.card_hit(c, &l) {
            Some(Button::Input) => Cursor::Text,
            Some(_) => Cursor::Pointer,
            None => Cursor::Default,
        })
    }
    pub(crate) fn card_event(&mut self, event: &Event) -> bool {
        let Some(c) = self.shell.card.as_ref() else {
            return false;
        };
        let Some(m) = self.card_person(c) else {
            self.shell.card = None;
            return true;
        };
        let l = self.profile_layout(c, m);
        let hit = self.card_hit(c, &l);
        let c = self.shell.card.as_mut().unwrap();
        let editing = c.active == Button::Input && l.input().is_some();
        let click = match event {
            Event::Move(x, y) => {
                self.pointer = Some((*x, *y));
                return true;
            }
            Event::Leave => {
                self.pointer = None;
                return true;
            }
            Event::Blur | Event::Key(Key::Escape) => None,
            Event::Down if self.pointer.is_some_and(|(x, y)| !l.rect.contains(x, y)) => None,
            Event::Down => {
                c.pressed = hit;
                return true;
            }
            Event::Up => {
                if c.pressed.take() != hit || hit.is_none() {
                    return true;
                }
                hit
            }
            Event::Scroll(d) => {
                c.scroll = (c.scroll + (*d).clamp(-640, 640) as i32).clamp(0, l.max_scroll);
                return true;
            }
            Event::Tab { reverse } if !l.buttons.is_empty() => {
                let n = l.buttons.len();
                let i = l
                    .buttons
                    .iter()
                    .position(|(_, b, _)| *b == c.active)
                    .unwrap_or(0);
                c.active = l.buttons[(i + if *reverse { n - 1 } else { 1 }) % n]
                    .1
                    .clone();
                self.preedit.clear();
                return true;
            }
            Event::Key(Key::Enter | Key::Submit) if editing => Some(Button::Send),
            Event::Key(Key::Enter | Key::Submit)
                if l.buttons.iter().any(|(_, b, _)| *b == c.active) =>
            {
                Some(c.active.clone())
            }
            Event::Text(t) if editing => {
                self.preedit.clear();
                c.draft.insert(&t.replace(['\n', '\r'], " "));
                return true;
            }
            Event::Preedit(t) if editing => {
                self.preedit.clone_from(t);
                return true;
            }

            Event::Extend(key) | Event::Key(key) if editing => {
                if let Some(text) = c.draft.key_at(
                    l.input().unwrap(),
                    Hand::ONE,
                    *key,
                    matches!(event, Event::Extend(_)),
                ) {
                    self.action = Some(Action::Copy(text));
                }
                return true;
            }
            _ => return true,
        };
        if click == Some(Button::Input) {
            if let Some((x, _)) = self.pointer
                && let Some(input) = l.input()
            {
                c.draft.point_single(input, x);
            }
            c.active = Button::Input;
            return true;
        }
        if click == Some(Button::Send)
            && c.draft.body.trim().is_empty()
            && (matches!(event, Event::Up) || editing)
        {
            return true;
        }
        if let Some(Button::Relation(op)) = &click {
            // The card stays up and redraws from the list the worker returns.
            let (id, op) = (c.id.clone(), op.clone());
            self.focus.pressed = None;
            self.relationship(id, op);
            return true;
        }
        self.preedit.clear();
        self.focus.pressed = None;
        let c = self.shell.card.take().unwrap();
        if click.is_some() && self.overlay() {
            self.shell.roster_drawer = false;
            self.relayout()
        }
        match click {
            Some(Button::Send) => {
                self.message_from_card(c.id.clone(), c.draft.body.trim().to_owned())
            }
            Some(Button::Link(url)) => self.confirm_link(url),
            Some(Button::More) => self.person_actions(c.id.clone()),
            Some(Button::Edit) => self.open_account_card(),
            _ => {}
        }
        true
    }
    pub(crate) fn paint_card(&self, s: &mut Surface) {
        let Some(c) = &self.shell.card else { return };
        let Some(m) = self.card_person(c) else {
            return;
        };
        let l = self.profile_layout(c, m);
        let r = l.rect;
        let x = r.x + 16;
        let end = r.x + r.width as i32 - 16;
        let top = r.y - c.scroll.min(l.max_scroll);
        let bottom = r.y + r.height as i32;
        let banner = Rect::new(r.x, top, r.width, 88);
        s.rounded(r, 15, PANEL);
        s.with_clip(r, |s| {
            let inset = l.input().map_or(0, |i| (bottom - i.y) as u32 + 14);
            s.with_clip(
                Rect::new(r.x, r.y, r.width, r.height.saturating_sub(inset)),
                |s| {
                    if let Some(bytes) = &c.banner {
                        s.bitmap(banner, 320, 88, bytes, false);
                    }
                    if let Some(path) = &m.banner_url {
                        self.draw_preview_image(s, path, banner, false)
                    }
                    self.member_avatar(s, x, top + 56, 64, m);
                    let name = Face::new(20, 700);
                    label_face(s, x, top + 132, end, &m.display_name, name, INK);
                    let mut handle = if m.username.is_empty() {
                        if m.id == self.shell.me_id {
                            own_state(m)
                        } else {
                            state(m)
                        }
                        .to_owned()
                    } else {
                        format!("@{}", m.username)
                    };
                    if let Some(t) = &m.pronouns {
                        handle.push_str("  ·  ");
                        handle.push_str(t);
                    }
                    label(s, x, top + 156, end, &handle, 14, BODY);
                    l.lines.layout(x, top + 184, Some(s), None);
                    let mut y = top + 184 + l.lines.height() as i32;
                    if let Some(facts) = &c.facts {
                        let date = &facts.joined_at;
                        let mid = x + (end - x) / 2;
                        // `.mp-cap` and `.mp-role`, uppercase and spaced.
                        let cap = Face::new(11, 600).tracking(80);
                        let tag = Face::new(10, 650).tracking(40);
                        s.rounded(
                            Rect::new(x, y + 5, r.width.saturating_sub(32), 69),
                            10,
                            CANVAS,
                        );
                        label_face(
                            s,
                            x + 12,
                            y + 18,
                            mid - 3,
                            tr!("ROLE", "ROLES", "ROLLEN"),
                            cap,
                            DIM,
                        );
                        let role = facts.role.to_uppercase();
                        let badge = Rect::new(
                            x + 12,
                            y + 36,
                            (tag.width(&role) + 12).min((mid - x - 15).max(0) as u32),
                            18,
                        );
                        s.rounded(badge, 9, PANEL);
                        let ink = facts
                            .color
                            .strip_prefix('#')
                            .filter(|v| v.len() == 6)
                            .and_then(|v| u32::from_str_radix(v, 16).ok())
                            .map_or(LILAC, |v| rgb((v >> 16) as u8, (v >> 8) as u8, v as u8));
                        label_face(s, x + 18, y + 38, mid - 8, &role, tag, ink);
                        label_face(
                            s,
                            mid,
                            y + 18,
                            end - 5,
                            tr!("NA SERWERZE OD", "MEMBER SINCE", "MITGLIED SEIT"),
                            cap,
                            DIM,
                        );
                        label(
                            s,
                            mid,
                            y + 37,
                            end - 5,
                            &profile_date(date).unwrap_or_else(|| date.clone()),
                            13,
                            INK,
                        );
                        y += 80;
                    }
                    if let Some(since) = &l.since {
                        let txt = tr_fmt!(
                            "Znajomi od {since}",
                            "Friends since {since}",
                            "Befreundet seit {since}"
                        );
                        label(s, x, y + 1, end, &txt, 13, BODY);
                        y += 32;
                    }
                    for line in &l.note {
                        label(s, x, y + 1, end, line, 13, DIM);
                        y += 22;
                    }
                },
            );
            if let Some(input) = l.input() {
                let b = l.buttons[0].0;
                let field = Rect::new(x, b.y, r.width.saturating_sub(32), b.height);
                s.rounded(field, 10, FIELD);
                let focus = c.active == Button::Input;
                s.border(field, 10, 1, if focus { LILAC } else { LINE });
                let hint = tr_fmt!("Napisz do @{}", "Write to @{}", "@{} schreiben", m.username);
                self.paint_draft(s, input, &c.draft, Hand::ONE, &hint, focus);
            }
            for (b, key, name) in &l.buttons {
                if *key == Button::Input {
                    continue;
                }
                let hover = self.pointer.is_some_and(|(x, y)| b.contains(x, y));
                let send = *key == Button::Send;
                if !send {
                    s.rounded(*b, b.width / 2, Color::rgba(0, 0, 0, 170));
                }
                let color = if send && c.draft.body.trim().is_empty() {
                    DIM
                } else if matches!(key, Button::Relation(Op::Accept(_))) {
                    MINT
                } else if matches!(key, Button::Relation(Op::Dismiss(_))) {
                    RED
                } else if hover || send {
                    LILAC
                } else {
                    INK
                };
                icon(
                    s,
                    name,
                    b.x + b.width as i32 / 2 - 8,
                    b.y + b.height as i32 / 2 - 8,
                    16,
                    color,
                );
                if *key == c.active {
                    s.border(*b, 16, 1, LILAC);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests;
