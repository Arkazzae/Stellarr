//! Finding a server: a field for an invite code or link over the public
//! servers, of which only the list scrolls. After the web's
//! `ServerDiscoverModal`.
use super::*;
use crate::chat_ops::card::{Deed, MARK};
use stellarr_client::chat_ops::servers::Listing;

/// `.fld-lab`.
const LABEL: Face = Face::new(11, 700).tracking(90);
const SMALL: Face = Face::regular(13);
const LINK: Hit = Hit::Field(LOOSE);

impl ChatScene {
    pub(super) fn discover_dialog(&self) -> Card<Hit> {
        let s = &self.sheet;
        let fit = Fit::of(self, 560);
        let at = fit.card(660.min(fit.most()));
        let full = fit.full;
        let side = if full { 16 } else { 24 };
        let edge = fit.edge();
        let busy = self.dialog_locked();
        let (title, detail) = (web!("shell.findServers"), web!("shell.findServersDetail"));
        let mut p = self.short_head(&fit, at, title, detail, true);
        let (x, w) = (at.x + edge + side, at.width - 2 * (edge + side) as u32);
        (p.x, p.w) = (x, w);
        p.skip(if full { 16 } else { 20 });

        p.para(web!("shell.inviteCode"), LABEL, 1760, DIM);
        p.skip(9);
        self.invite_well(&mut p, full, busy);
        p.skip(9);
        p.para(web!("shell.inviteCodeDetail"), SMALL, 1950, DIM);
        p.skip(if full { 18 } else { 22 });
        p.para(web!("shell.publicServers"), LABEL, 1760, DIM);
        p.skip(9);
        let (label, hint) = (
            web!("shell.searchServers"),
            web!("shell.searchServersPlaceholder"),
        );
        self.search_well(&mut p, full, label, hint, s.listing.is_none());
        p.skip(10);

        // Under the list: why a join was refused, then the way out.
        let high = if full {
            44
        } else {
            fit.screen.button(42) as i32
        };
        let mut below = foot(at) - edge - side - high;
        let close = Deed::new(Place::Foot, Look::Plain, web!("common.close"))
            .icon("x", 15)
            .off(busy);
        let button = Rect::new(x, below, w, high as u32);
        below -= side;
        let mut refused = Pen::new(x, 0, w);
        if !s.error.is_empty() {
            refused.skip(12 + if full { 18 } else { 22 });
            refused.para(&s.error, SMALL, 1950, RED);
            below -= refused.top();
            refused.shift(below);
        }
        let reach = if full { 8 } else { 10 };
        let top = p.top();
        let view = Rect::new(
            x - reach,
            top,
            w + 2 * reach as u32,
            (below - top).max(0) as u32,
        );
        let max = self.dialog_list(&mut p, view, |p| self.directory_list(p, full, busy));
        p.add(refused);
        p.button_as(
            button,
            Hit::Act(Act::CloseDialog),
            close,
            Said::button(web!("common.close")),
        );
        let mut card = fit.finish(at, p, title, detail);
        (card.view, card.wheel, card.max) = (view, view, max);
        card
    }
    /// The code's field with the button that joins by it inside.
    fn invite_well(&self, p: &mut Pen<Hit>, full: bool, busy: bool) {
        let s = &self.sheet;
        let tall = self.screen().button(32);
        let at = Rect::new(p.x, p.top(), p.w, tall + 14);
        p.pieces.push(Piece::Well(at, LINK, Well::Joined, false));
        let here = busy && s.joining.is_none();
        let label = if here {
            web!("shell.joiningServer")
        } else {
            web!("shell.joinInvite")
        };
        let empty = s.field(LOOSE).is_none_or(|d| d.body.trim().is_empty());
        let join = Deed::new(Place::Room, Look::Primary, label)
            .small()
            .off(busy || empty);
        let wide = join.width();
        let button = Rect::new(end(at) - 7 - wide as i32, at.y + 7, wide, tall);
        let left = at.x + 14;
        let text = Rect::new(left, at.y, (button.x - 10 - left).max(0) as u32, at.height);
        let face = if full { BIG } else { SMALL };
        let hint = web!("shell.inviteCodePlaceholder");
        let said = Said::new(Role::TextInput, web!("shell.inviteCode"));
        p.stop(text, LINK, busy, said);
        let entry = Entry::new(LINK, s.field(LOOSE), hint, face);
        p.pieces.push(Piece::Entry(text, entry.from(p.y)));
        p.button(button, Hit::Act(Act::JoinInvite), join.from(p.y + 7.));
        p.skip(at.height);
    }
    /// What the directory holds, or what stands in for it.
    fn directory_list(&self, p: &mut Pen<Hit>, full: bool, busy: bool) {
        let s = &self.sheet;
        let (pad, high): (i32, i32) = if full { (8, 58) } else { (10, 52) };
        let inner = p.x + pad;
        let all = match &s.listing {
            None => {
                for _ in 0..3 {
                    let y = p.top() + (high - 36) / 2;
                    let tile = Rect::new(inner, y, 36, 36);
                    let left = inner + 47;
                    let wide = p.w.saturating_sub(47 + 2 * pad as u32);
                    p.pieces.push(Piece::Plate(tile, 12, OVER, None));
                    let bar = Rect::new(left, y + 6, wide * 42 / 100, 8);
                    p.pieces.push(Piece::Plate(bar, 4, OVER, None));
                    let bar = Rect::new(left, y + 22, wide * 68 / 100, 8);
                    let bar = Piece::Plate(bar, 4, OVER, None);
                    let round = Rect::new(left, y + 22, wide, 8);
                    p.pieces
                        .push(Piece::Group(round, Stir::Faded(65), vec![bar]));
                    p.skip(high as u32);
                }
                return;
            }
            Some(Err(_)) => return self.retry_box(p, full),
            Some(Ok(all)) => all,
        };
        let needle = s.query.body.trim().to_lowercase();
        let matches = |l: &&Listing| {
            let words = format!("{} {}", l.name, l.description.as_deref().unwrap_or(""));
            needle.is_empty() || words.to_lowercase().contains(&needle)
        };
        let shown: Vec<_> = all.iter().filter(matches).collect();
        if shown.is_empty() {
            let (title, detail) = if all.is_empty() {
                (
                    web!("shell.noPublicServers"),
                    web!("shell.noPublicServersDetail"),
                )
            } else {
                (
                    web!("shell.noServerMatch"),
                    web!("shell.noServerMatchDetail"),
                )
            };
            return self.none_box(p, title, detail);
        }
        // Taller where the button in it is a finger's.
        let tall = self.screen().button(32);
        let high = high.max(tall as i32 + 16);
        for l in shown {
            let y = p.top();
            let row = Rect::new(p.x, y, p.w, high as u32);
            p.pieces.push(Piece::Tile {
                at: row,
                hit: None,
                radius: 10,
                fill: (Color::default(), OVER),
                ink: (INK, INK),
                mark: Mark::None,
                off: false,
            });
            let here = s.joining.as_deref() == Some(&l.id);
            let label = if here {
                web!("shell.joiningServer")
            } else {
                web!("shell.joinServer")
            };
            let join = Deed::new(Place::Room, Look::Plain, label).small().off(busy);
            let wide = join.width();
            let button = Rect::new(
                end(row) - pad - wide as i32,
                y + (high - tall as i32) / 2,
                wide,
                tall,
            );
            let mark = Rect::new(inner, y + (high - 36) / 2, 36, 36);
            p.pieces.push(Piece::Server(
                mark,
                l.name.clone(),
                l.icon_url.clone(),
                MARK,
            ));
            let detail = l.description.as_deref().map(str::trim);
            let detail = detail
                .filter(|d| !d.is_empty())
                .unwrap_or(web!("shell.publicServerNoDescription"));
            let line = (y as f32, high as f32);
            who(p, end(mark) + 11, line, button.x - 11, &l.name, detail);
            let name = &l.name;
            let said = Said::button(format!("{label}: {name}"));
            p.button_as(button, Hit::Act(Act::JoinServer(l.id.clone())), join, said);
            p.skip(high as u32);
        }
        p.skip(6);
    }
    /// `.dlg-retry`.
    fn retry_box(&self, p: &mut Pen<Hit>, full: bool) {
        let label = web!("common.retry");
        let again = Deed::new(Place::Room, Look::Plain, label).small();
        let wide = again.width();
        let inner = p.w - 30;
        let words = if full {
            inner
        } else {
            inner.saturating_sub(wide + 14)
        };
        let top = p.top();
        let text = web!("shell.serverDiscoveryFailed");
        let lines = SMALL.strict_count(text, words.max(1));
        let tall = (lines * 1885).div_ceil(100);
        let (high, button) = if full {
            let y = top + 14 + tall as i32 + 12;
            (28 + tall + 12 + 44, Rect::new(p.x + 15, y, inner, 44))
        } else {
            let button = self.screen().button(32);
            let high = 28 + tall.max(button);
            let y = top + (high - button) as i32 / 2;
            (
                high,
                Rect::new(p.x + p.w as i32 - 15 - wide as i32, y, wide, button),
            )
        };
        p.pieces
            .push(Piece::Dashed(Rect::new(p.x, top, p.w, high), 10, LINE));
        let first = if full {
            top + 14
        } else {
            top + (high - tall) as i32 / 2
        };
        let mut inside = Pen::new(p.x + 15, first, words);
        inside.para(text, SMALL, 1885, DIM);
        p.add(inside);
        p.button(button, Hit::Act(Act::RetryDirectory), again);
        p.skip(high + 6);
    }
    /// `.asset-empty`: a list with nothing in it says so in a dashed box.
    fn none_box(&self, p: &mut Pen<Hit>, title: &str, detail: &str) {
        p.skip(2);
        let words = p.w - 46;
        let lines = SMALL.strict_count(detail, words).max(1);
        let tall = 24. + 3. + 7. + laid(2240) + 7. + laid(1885) * lines as f32;
        let high = ((tall + 46.).ceil() as u32).max(152);
        let at = Rect::new(p.x, p.top(), p.w, high);
        p.pieces.push(Piece::Dashed(at, 10, LINE));
        let mut inside = Pen::new(p.x + 23, at.y, words);
        inside.y = p.y + (high as f32 - tall) / 2.;
        let icon = Rect::new(at.x + (at.width as i32 - 24) / 2, inside.top(), 24, 24);
        inside.pieces.push(Piece::Icon(icon, "server", LILAC));
        inside.skip(34);
        inside.middle(title, Face::new(14, 600), 2240, BODY, words);
        inside.skip(7);
        inside.middle(detail, SMALL, 1885, DIM, words);
        p.add(inside);
        p.skip(high + 6);
    }
}
