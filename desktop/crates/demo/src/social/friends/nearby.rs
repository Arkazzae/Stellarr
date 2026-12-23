//! Who is around right now, beside the lists on a wide window: the web's
//! `FriendsActivity`, built like the roster. The column scrolls on its own.
use super::*;

/// `.person-list` has no gap between its rows.
const STEP: i32 = page::ROW;
const HEAD: i32 = 52;

impl ChatScene {
    /// The column, when Friends has the room for it.
    fn nearby_column(&self) -> Option<Rect> {
        let p = &self.social;
        let width = self.profile_width();
        (width > 0 && p.conversation.is_none() && p.home.profile.is_none()).then(|| {
            Rect::new(
                self.geometry.w as i32 - width,
                0,
                width as u32,
                self.geometry.h,
            )
        })
    }
    /// The part under its header that scrolls, inside its edge line.
    pub(in crate::social) fn nearby_view(&self) -> Option<Rect> {
        let r = self.nearby_column()?;
        Some(Rect::new(
            r.x + 1,
            HEAD,
            r.width - 1,
            r.height.saturating_sub(HEAD as u32),
        ))
    }
    /// Friends in the network, those in a call first, each half by name.
    pub(in crate::social) fn nearby(&self) -> Vec<&User> {
        let p = &self.social;
        let mut list: Vec<&User> = (p.list.friends.iter())
            .map(|f| &f.user)
            .filter(|u| {
                home::online(u)
                    && u.id != self.shell.me_id
                    && !p.list.blocked.iter().any(|b| b.id == u.id)
            })
            .collect();
        list.sort_by_cached_key(|u| {
            let calling = self.call_name(&u.id).is_some() || p.calling(&u.id);
            (!calling, order::by_name(&u.display_name))
        });
        list
    }
    pub(in crate::social) fn nearby_max(&self) -> i32 {
        let Some(view) = self.nearby_view() else {
            return 0;
        };
        // 12 px over the rows and 16 under them.
        (12 + STEP * self.nearby().len() as i32 + 16 - view.height as i32).max(0)
    }
    pub(in crate::social) fn nearby_scroll(&self) -> i32 {
        self.social.home.nearby.clamp(0, self.nearby_max())
    }
    /// The rows at their full places, those that show or all.
    fn nearby_rows(&self, whole: bool) -> Vec<(&User, Rect)> {
        let Some(view) = self.nearby_view() else {
            return vec![];
        };
        let most = self.nearby_max();
        let top = view.y + 12 - self.nearby_scroll();
        let width = view.width - 16 - if most > 0 { home::BAR as u32 } else { 0 };
        self.nearby()
            .into_iter()
            .enumerate()
            .map(|(i, u)| {
                let y = top + STEP * i as i32;
                (u, Rect::new(view.x + 8, y, width, page::ROW as u32))
            })
            .filter(|(_, r)| whole || r.intersection(view).is_some())
            .collect()
    }
    pub(in crate::social) fn nearby_controls(&self, out: &mut Controls, whole: bool) {
        let Some(view) = self.nearby_view() else {
            return;
        };
        for (u, r) in self.nearby_rows(whole) {
            // The button lies over the end of the row that opens the card.
            let write = self.write_place(r);
            let main = Rect::new(r.x + 8, r.y, (write.x - r.x - 8) as u32, r.height);
            for (b, r, t) in [
                (Button::Near(u.id.clone()), main, ""),
                (Button::WriteNear(u.id.clone()), write, "thread"),
            ] {
                let r = if whole { Some(r) } else { r.intersection(view) };
                if let Some(r) = r {
                    out.push((b, r, t))
                }
            }
        }
    }
    /// A row's full place, by either of its controls.
    pub(in crate::social) fn nearby_place(&self, b: &Button) -> Option<Rect> {
        let (Button::Near(id) | Button::WriteNear(id)) = b else {
            return None;
        };
        self.nearby_rows(true)
            .into_iter()
            .find(|(u, _)| u.id == *id)
            .map(|(_, r)| r)
    }
    /// The line under a name: the call the person is in, else what they say
    /// about themselves, else their presence.
    pub(in crate::social) fn nearby_line(&self, u: &User) -> String {
        if let Some(channel) = self.call_name(&u.id) {
            let server = self.live.as_ref().map_or("", |l| l.server.as_str());
            return tr_fmt!(
                "Na kanale {channel} w {server}",
                "In {channel} on {server}",
                "In {channel} auf {server}"
            );
        }
        if self.social.calling(&u.id) {
            return web!("profile.inCall").into();
        }
        custom(u).unwrap_or(presence(u)).into()
    }
    /// That line in full, and its box, which cuts a long one.
    pub(in crate::social) fn nearby_words(&self, u: &User) -> Option<(Rect, String)> {
        let r = self.nearby_place(&Button::Near(u.id.clone()))?;
        let at = Rect::new(r.x + 52, r.y + 24, r.width - 60, 16);
        Some((at, self.nearby_line(u)))
    }
    pub(in crate::social) fn draw_nearby(&self, s: &mut Surface) {
        let (Some(r), Some(view)) = (self.nearby_column(), self.nearby_view()) else {
            return;
        };
        let p = &self.social;
        let right = r.x + r.width as i32;
        self.surface(s, r, PANEL);
        s.border_start(Rect::new(r.x, r.y, 1, r.height), LINE);
        let rule = self.appearance.tones.line_subtle;
        s.border_end(Rect::new(view.x, HEAD - 1, view.width, 1), rule);
        let y = LineBox::in_head(18, 2250, 0, 52);
        let title = web!("friends.activeNow");
        label(s, view.x + 16, y, right - 8, title, 18, INK);
        let rows = self.nearby_rows(false);
        s.with_clip(view, |s| {
            if rows.is_empty() && !p.home.waiting {
                let text = web!("friends.activityEmpty");
                for (i, line) in wrap(text, 13, view.width - 32).enumerate() {
                    let y = LineBox::below(13, 1950, HEAD, 1600 + 1950 * i as i32);
                    draw(s, view.x + 16, y, line, 13, DIM);
                }
            }
            for (u, r) in &rows {
                self.nearby_row(s, u, *r, view)
            }
        });
        self.paint_side_bar(s, home::List::Nearby);
    }
    fn nearby_row(&self, s: &mut Surface, u: &User, r: Rect, view: Rect) {
        let p = &self.social;
        let lit = self.rests_on(r, view);
        let wash = glow(s, "nearby.row", &u.id, lit);
        self.rail_wash(s, r, 10, OVER, wash);
        // The keyline stays the column's own ground, lit or not, as on web.
        let line = self.rail_tone(PANEL);
        let face = Rect::new(r.x + 8, r.y + 6, 32, 32);
        self.person_face(s, face, &u.id, Some(&u.presence), line);
        // A finger's button is always there, and the words end before it.
        let finger = self.shell.coarse;
        let end = r.x + r.width as i32 - if finger { 48 } else { 8 };
        let x = r.x + 52;
        let name = Face::new(14, 500);
        let (y, under) = two_lines(r);
        view::label_face(s, x, y, end, &u.display_name, name, INK);
        label(s, x, under, end, &self.nearby_line(u), 12, DIM);
        let on = |b: Button| p.home.focus.as_ref() == Some(&b);
        let (main, write) = (
            on(Button::Near(u.id.clone())),
            on(Button::WriteNear(u.id.clone())),
        );
        // The way to write shows while the row has the pointer or the
        // keyboard.
        let near = finger || lit || main || write;
        let shown = glow(s, "nearby.write", &u.id, near);
        if shown > 0 {
            let b = self.write_place(r);
            let hot = self.rests_on(b, view);
            let pose = Pose::faded(f32::from(shown) / 255.);
            s.group(pose, b, |s| {
                if hot || !finger {
                    s.rounded(b, 6, if hot { OVER } else { PANEL });
                }
                let ink = if hot { INK } else { DIM };
                let inset = (b.width as i32 - 16) / 2;
                icon(s, "thread", b.x + inset, b.y + inset, 16, ink);
                if write {
                    self.rail_ring(s, b, 6, 2, false)
                }
            });
        }
        if main {
            let r = Rect::new(r.x + 8, r.y, r.width - 16, r.height);
            self.rail_ring(s, r, 10, 2, false)
        }
    }
    /// `.person-more`: 4 px from the row's end, for a finger at it.
    fn write_place(&self, row: Rect) -> Rect {
        let side = self.screen().button(32) as i32;
        let far = if self.shell.coarse { 0 } else { 4 };
        Rect::new(
            row.x + row.width as i32 - far - side,
            row.y + (row.height as i32 - side) / 2,
            side as u32,
            side as u32,
        )
    }
}
