use super::*;
use crate::chat_ops::cards;

#[derive(PartialEq)]
pub(crate) enum Target {
    Profile,
    Menu,
    Text(inline::Hit),
    Card(usize),
    CardAction(cards::Hit),
    Reaction(usize),
    /// The root's own text, which shows the root in the channel.
    Root,
}

impl Row {
    fn thread_extra(&self, w: u32) -> u32 {
        // Channel hearts have a separate toolbar. Here they share the reaction strip.
        self.extra_height(w)
            + 24 * u32::from(self.wire().is_some_and(|m| {
                !m.reactions.is_empty()
                    && m.reactions
                        .iter()
                        .all(|r| r.emoji == stellarr_client::HEART)
            }))
    }
    pub(super) fn thread_height(&self, b: Rect, style: Type) -> u32 {
        let w = column(b);
        self.day_inset()
            + 50
            + self.body_height(w, style)
            + self.thread_extra(w.min(480))
            + 18 * u32::from(self.edited)
    }
}
impl Reader {
    pub(super) fn at(&self, b: Rect, n: usize) -> i32 {
        let inset = (b.height as i64 - self.timeline.row_y(self.rows.len())).max(0);
        b.y + (inset + self.timeline.row_y(n)) as i32
    }
    pub(super) fn extra(&self, b: Rect, n: usize) -> Rect {
        let width = column(b).min(480);
        let height = self.rows[n].thread_extra(width);
        Rect::new(
            b.x + 68,
            self.at(b, n) + self.timeline.height(n) as i32 - height as i32 - 10,
            width,
            height,
        )
    }
}
impl ChannelPanel {
    pub(crate) fn visible_thread_rows(&self) -> impl Iterator<Item = &Row> {
        self.reader
            .iter()
            .flat_map(|t| t.timeline.visible().map(|n| &t.rows[n]))
    }
    pub(crate) fn thread_contains(&self, message: &Wire) -> bool {
        self.reader.as_ref().is_some_and(|t| {
            t.rows
                .iter()
                .any(|r| r.wire().is_some_and(|m| m.as_ref() == message))
        })
    }
}
impl ChatScene {
    pub(super) fn transcript_hit(&self, b: Rect, x: i32, y: i32) -> Option<(usize, Target)> {
        if !b.contains(x, y) {
            return None;
        }
        let t = self.panel.reader.as_ref()?;
        let n = t
            .timeline
            .visible()
            .find(|&n| (t.at(b, n)..t.at(b, n) + t.timeline.height(n) as i32).contains(&y))?;
        let row = &t.rows[n];
        let m = row.wire()?;
        let top = t.at(b, n) + row.day_inset() as i32 + 10;
        let left = b.x + 68;
        let hit = |v| Some((n, v));
        if Rect::new(b.x + 16, top, 40, 40).contains(x, y)
            || Rect::new(
                left,
                top,
                stellarr_ui::text::author_width(row.name()).min(column(b) / 2),
                23,
            )
            .contains(x, y)
        {
            return hit(Target::Profile);
        }
        if Rect::new(b.x + b.width as i32 - 44, top - 6, 40, 32).contains(x, y) {
            return hit(Target::Menu);
        }
        let mut area = t.extra(b, n);
        if y < area.y {
            // Links and spoilers keep their clicks; the rest of the root's
            // text jumps to it in the channel, as on the web.
            return match row.text_hit(left, top + 23, column(b), self.appearance.style, (x, y)) {
                Some(v) => hit(Target::Text(v)),
                None if y >= top + 23 && m.id == t.target.1 => hit(Target::Root),
                None => None,
            };
        }
        if !area.contains(x, y) {
            return None;
        }
        area.y += 24 * i32::from(m.pinned_at.is_some());
        if let Some(p) = &m.poll {
            let h = cards::poll_height(p) as i32;
            if (area.y..area.y + h).contains(&y) {
                let end = area.x + area.width.min(420) as i32;
                if x >= end {
                    return None;
                }
                return hit(Target::CardAction(cards::poll_hit(
                    p,
                    row.own(),
                    end - x,
                    y - area.y,
                )));
            }
            area.y += h;
        }
        for (i, (_, rect)) in row.card_rects(area).enumerate() {
            if rect.contains(x, y) {
                return hit(Target::Card(i));
            }
            area.y += rect.height as i32 + 6;
        }
        for (i, file) in m.attachments.iter().enumerate() {
            let h = cards::file_height(file, area.width) as i32;
            if (area.y..area.y + h).contains(&y) {
                if let Some(part) = self.clip_hit(file, (area.x, area.y), area.width, (x, y)) {
                    return part.and_then(|(part, along)| {
                        hit(Target::CardAction(cards::Hit::Clip(i, part, along)))
                    });
                }
                return hit(Target::CardAction(cards::file_hit(
                    file,
                    i,
                    area.x + area.width as i32 - x,
                )));
            }
            area.y += h;
        }
        self.thread_reactions(m, area)
            .find(|(_, r)| r.contains(x, y))
            .and_then(|(i, _)| hit(Target::Reaction(i)))
    }
    pub(super) fn activate_thread_row(&mut self, n: usize, target: Target, b: Rect) {
        let Some(t) = &mut self.panel.reader else {
            return;
        };
        if t.target.0 != self.active {
            return;
        }
        let at = t.at(b, n);
        let (channel, root) = t.target.clone();
        let row = &mut t.rows[n];
        let m = row.wire().unwrap().clone();
        match target {
            Target::Root => self.jump_to(channel, root),
            Target::Profile => {
                if let Some(i) = self.shell.members.iter().position(|u| u.id == m.author.id) {
                    let anchor = Rect::new(b.x + 16, at + row.day_inset() as i32 + 10, 40, 40);
                    self.show_profile(i, anchor)
                }
            }
            Target::Text(inline::Hit::Spoiler(i)) => row.toggle_spoiler(i),
            Target::Text(inline::Hit::Copy(text)) => self.action = Some(Action::Copy(text)),
            Target::Text(inline::Hit::Link(url)) => self.thread_link(m, url),
            Target::Card(i) => {
                let url = row.cards()[i].url.clone();
                if !self.open_gif_card(&url) {
                    self.thread_link(m, url)
                } else if let Some(g) = &mut self.images.gallery {
                    g.thread = Some(m)
                }
            }
            Target::CardAction(cards::Hit::Clip(i, part, along)) => {
                self.clip_use(&m, i, part, Some(along))
            }
            Target::CardAction(cards::Hit::Image(i)) => {
                let file = &m.attachments[i];
                let path = format!("/assets/{}", file.id);
                self.gallery(vec![(path.clone(), file.name.clone())], &path);
                if let Some(g) = &mut self.images.gallery {
                    g.thread = Some(m)
                }
            }
            target => self.row_detail(m, target, true),
        }
    }
}
