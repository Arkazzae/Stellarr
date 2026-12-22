//! Inviting people: the friends to send an invitation to, and the server's
//! link pinned under them. Without friends the card is only as tall as the
//! link. After the web's `InviteModal`.
use super::*;
use crate::chat_ops::card::Deed;
use crate::chat_ops::sheet::invite::presence;
use stellarr_client::social::User;

const SMALL: Face = Face::regular(13);
/// The link as text to pick, which can be read and copied but not changed.
pub(super) const LINK: Hit = Hit::Field(LOOSE);

impl ChatScene {
    /// The link, or the code that stands in for one with a local address.
    pub(super) fn invite_shown(&self) -> Option<(String, bool)> {
        let link = self.sheet.invites.as_ref()?.first()?;
        let code = crate::login::local_invite(&link.url);
        let local = code.is_some();
        Some((code.unwrap_or_else(|| link.url.clone()), local))
    }
    pub(super) fn invite_dialog(&self) -> Card<Hit> {
        let s = &self.sheet;
        let fit = Fit::of(self, 480);
        let people = self.invitable();
        let alone = people.is_empty();
        let (edge, full) = (fit.edge(), fit.full);
        let title = self.invite_title();
        let detail = self.invite_detail();
        let link_height = {
            let mut p = Pen::new(0, 0, fit.wide - 2 * edge as u32);
            self.link_part(&mut p, full, alone);
            p.y
        };
        let tall = if alone {
            let head = self.short_head(&fit, fit.card(fit.most()), &title, detail, false);
            let top = head.top() - fit.card(fit.most()).y;
            (top + link_height.round() as i32 + edge) as u32
        } else {
            600.min(fit.most())
        };
        let at = fit.card(tall);
        let mut p = self.short_head(&fit, at, &title, detail, false);
        let side = if full { 16 } else { 24 };
        let link_top = if alone {
            p.y
        } else {
            (foot(at) - edge) as f32 - link_height
        };
        let mut view = Rect::default();
        let mut max = 0;
        if !alone {
            let (x, w) = (at.x + edge + side, at.width - 2 * (edge + side) as u32);
            (p.x, p.w) = (x, w);
            p.skip(if full { 16 } else { 20 });
            let (label, hint) = (web!("invite.search"), web!("invite.searchPlaceholder"));
            self.search_well(&mut p, full, label, hint, false);
            if !s.error.is_empty() {
                p.skip(10);
                p.para(&s.error, SMALL, 1885, RED);
            }
            p.skip(10);
            let top = p.top();
            let tall = (link_top.round() as i32 - top).max(0);
            view = Rect::new(x - 10, top, w + 20, tall as u32);
            max = self.dialog_list(&mut p, view, |p| self.friends(p, full, &people));
        }
        let mut link = Pen::new(at.x + edge, 0, at.width - 2 * edge as u32);
        link.y = link_top;
        self.link_part(&mut link, full, alone);
        p.add(link);
        let mut card = fit.finish(at, p, &title, detail);
        (card.view, card.wheel, card.max) = (view, view, max);
        card
    }
    pub(super) fn friends(&self, p: &mut Pen<Hit>, full: bool, people: &[(&User, bool)]) {
        let s = &self.sheet;
        let needle = s.query.body.trim().to_lowercase();
        let matches = |(u, _): &&(&User, bool)| {
            needle.is_empty() || u.display_name.to_lowercase().contains(&needle)
        };
        let shown: Vec<_> = people.iter().filter(matches).collect();
        if shown.is_empty() {
            p.skip(28);
            let title = web!("invite.noMatches");
            p.middle(title, Face::new(14, 600), 2240, INK, p.w - 24);
            p.skip(4);
            let most = (SMALL.width("0") * 36).min(p.w - 24);
            p.middle(web!("invite.noMatchesDetail"), SMALL, 1885, DIM, most);
            p.skip(28);
            return;
        }
        let linked = self.invite_shown().is_some();
        let send = self.send_height(full);
        let named = laid(1820) + laid(1560);
        let least = if full { 58. } else { named + 16. };
        let pad = if full { 8 } else { 10 };
        for (u, member) in shown {
            // Taller where the button in it is a finger's.
            let high = if *member { least } else { (send + 16) as f32 }.max(least);
            let row = Rect::new(p.x, p.top(), p.w, high.round() as u32);
            p.pieces.push(Piece::Tile {
                at: row,
                hit: None,
                radius: 10,
                fill: (Color::default(), OVER),
                ink: (INK, INK),
                mark: Mark::None,
                off: false,
            });
            let face = (p.y + (high - 32.) / 2.).round() as i32;
            let face = Rect::new(row.x + pad, face, 32, 32);
            p.pieces
                .push(Piece::Person(face, u.id.clone(), u.presence.clone()));
            let right = end(row) - pad;
            let until = if *member {
                let text = web!("invite.alreadyMember");
                let face = Face::regular(12);
                let x = right - 8 - face.width(text) as i32;
                let line = Row::at(p.y + (high - laid(1920)) / 2., 1920);
                p.text(x, line, text, face, DIM);
                x - 8 - 12
            } else {
                self.send_button(p, row, right, full, linked, u) - 12
            };
            let (left, name) = (end(face) + 12, &u.display_name);
            who(p, left, (p.y, high), until, name, presence(u));
            p.y += high;
        }
        p.skip(12);
    }
    /// How tall the button in a friend's row is.
    fn send_height(&self, full: bool) -> u32 {
        if full { 44 } else { self.screen().button(32) }
    }
    /// `.inv-send`, ending at `right`. Returns where it starts.
    fn send_button(
        &self,
        p: &mut Pen<Hit>,
        row: Rect,
        right: i32,
        full: bool,
        linked: bool,
        u: &User,
    ) -> i32 {
        let v = &self.sheet.inviting;
        let sent = v.sent.contains(&u.id);
        let sending = v.sending.as_deref() == Some(u.id.as_str());
        let label = if sent {
            web!("invite.sent")
        } else if sending {
            web!("invite.sending")
        } else {
            web!("invite.button")
        };
        let face = Face::new(13, 600);
        let high = self.send_height(full) as i32;
        let pad = match (full, sent) {
            (true, _) => 16,
            (false, true) => 8,
            (false, false) => 14,
        };
        let tick = if sent { 20 } else { 0 };
        let wide = face.width(label) + 2 * pad + tick;
        let at = Rect::new(
            right - wide as i32,
            row.y + (row.height as i32 - high) / 2,
            wide,
            high as u32,
        );
        let hit = Hit::Act(Act::SendInvite(u.id.clone()));
        let off = !linked || sent || sending;
        let said = Said::button(format!("{} {}", web!("invite.button"), u.display_name));
        p.stop(at, hit.clone(), off, said.note(label));
        if sent {
            let icon = Rect::new(at.x + pad as i32, at.y + (high - 14) / 2, 14, 14);
            p.pieces.push(Piece::Icon(icon, "tick", DIM));
            p.label(end(icon) + 6, at, end(at), label, face, DIM);
        } else {
            let accent = self.appearance.colors[7];
            let tile = Piece::Tile {
                at,
                hit: Some(hit),
                radius: high as u32 / 2,
                fill: (SOFT, Color::rgba(accent.r, accent.g, accent.b, 71)),
                ink: (LILAC, LILAC),
                mark: Mark::Letters(label.into(), face, 0),
                off,
            };
            p.pieces.push(if off {
                Piece::Group(at, Stir::Faded(45), vec![tile])
            } else {
                tile
            });
        }
        at.x
    }
    /// `.inv-link`: the link with its copy button, or the way to make one,
    /// from the pen down to the card's inner foot.
    fn link_part(&self, p: &mut Pen<Hit>, full: bool, alone: bool) {
        let s = &self.sheet;
        let shown = self.invite_shown();
        if !alone {
            let rule = Rect::new(p.x, p.top(), p.w, 1);
            let line = self.appearance.tones.line_subtle;
            p.pieces.push(Piece::Plate(rule, 0, line, None));
            p.skip(1);
        }
        let (side, top) = match (full, alone) {
            (true, _) => (16, 14),
            (false, true) => (24, 20),
            (false, false) => (24, 16),
        };
        p.skip(top);
        p.x += side as i32;
        p.w -= 2 * side;
        let local = shown.as_ref().is_some_and(|l| l.1);
        let label = if local {
            web!("auth.invite.codeLabel")
        } else if alone {
            web!("invite.linkField")
        } else {
            web!("invite.linkLabel")
        };
        p.para(label, Face::new(13, 600), 2080, BODY);
        p.skip(8);
        match (&s.invites, shown) {
            (Some(_), None) => self.no_link(p, full),
            (_, shown) => {
                let loading = shown.is_none();
                let said = if local {
                    label
                } else {
                    web!("invite.linkField")
                };
                let text = shown.map(|l| l.0).unwrap_or_default();
                self.copy_well(p, full, &text, loading, said);
                if !loading {
                    p.skip(8);
                    self.link_note(p, local);
                }
            }
        }
        if s.inviting.failed {
            p.skip(10);
            p.para(web!("invite.createFailed"), SMALL, 1885, RED);
        }
        p.skip(side);
    }
    /// The field an address or a code is read from, with Copy inside.
    fn copy_well(&self, p: &mut Pen<Hit>, full: bool, text: &str, loading: bool, said: &str) {
        let (hit, high) = (LINK, if full { 54 } else { 44 });
        let at = Rect::new(p.x, p.top(), p.w, high);
        p.pieces
            .push(Piece::Well(at, hit.clone(), Well::Joined, false));
        let copied = self.sheet.inviting.copied.is_some();
        let (look, icon, label) = if copied {
            (Look::Done, "tick", web!("invite.copied"))
        } else {
            (Look::Primary, "copy", web!("invite.copy"))
        };
        let copy = Deed::new(Place::Room, look, label)
            .small()
            .icon(icon, 14)
            .gap(6)
            .off(loading);
        let wide = copy.width().max(120);
        let tall = self.screen().button(32);
        let y = p.y + (high - tall) as f32 / 2.;
        let copy = copy.from(y);
        let button = Rect::new(end(at) - 6 - wide as i32, y.round() as i32, wide, tall);
        let left = at.x + 15;
        let inner = Rect::new(left, at.y, (button.x - 8 - left).max(0) as u32, high);
        let face = if full { BIG } else { Face::regular(14) };
        let on = self.sheet.focus.as_ref() == Some(&hit);
        let body = if on {
            text.to_owned()
        } else {
            ellipsize_face(text, face, inner.width)
        };
        let hint = web!("common.loading");
        let mut entry = Entry::new(hit.clone(), None, hint, face).from(p.y);
        // The keyboard on it picks all of it.
        entry.picked = 0..body.len();
        entry.body = body;
        p.stop(inner, hit, loading, Said::new(Role::TextInput, said));
        p.pieces.push(Piece::Entry(inner, entry));
        p.button(button, Hit::Act(Act::Copy(text.into())), copy);
        p.skip(high);
    }
    /// How long the link works, and how to share it.
    fn link_note(&self, p: &mut Pen<Hit>, local: bool) {
        let face = Face::regular(12);
        let left = self.invite_lifetime();
        if !local {
            let note = format!("{left} {}", web!("invite.linkNote"));
            return p.para(&note, face, 1740, DIM);
        }
        let lead = format!("{left} {}", web!("auth.setup.localInvite"));
        self.sharing_note(p, &lead, face, 1740, false);
    }
    /// `.inv-nolink`.
    fn no_link(&self, p: &mut Pen<Hit>, full: bool) {
        let text = web!("invite.noLink");
        let make = Deed::new(Place::Room, Look::Primary, web!("settings.newInvite"))
            .small()
            .icon("plus", 14)
            .off(self.sheet.waiting(Wait::Mint));
        let wide = make.width();
        let inner = p.w - 22;
        let words = if full {
            inner
        } else {
            inner.saturating_sub(wide + 12)
        };
        let tall = (SMALL.strict_count(text, words.max(1)) * 1885).div_ceil(100);
        let (top, button) = (p.top(), self.screen().button(32));
        let (high, button, first) = if full {
            let y = top + 9 + tall as i32 + 12;
            let at = Rect::new(p.x + 15, y, inner, button);
            (18 + tall + 12 + button, at, top + 9)
        } else {
            let high = 18 + tall.max(button);
            let y = top + (high - button) as i32 / 2;
            let at = Rect::new(p.x + p.w as i32 - 7 - wide as i32, y, wide, button);
            (high, at, top + (high - tall) as i32 / 2)
        };
        p.pieces
            .push(Piece::Dashed(Rect::new(p.x, top, p.w, high), 10, LINE));
        let mut inside = Pen::new(p.x + 15, first, words);
        inside.para(text, SMALL, 1885, DIM);
        p.add(inside);
        p.button(button, Hit::Act(Act::CreateInvite), make);
        p.skip(high);
    }
}
