//! Naming a new channel or category where it will sit: a slice of the rail
//! with the new row or caption among the ones already there. After the web's
//! `ChannelCreate` and `SectionCreate` on `CreateDialog`.
use super::*;
use crate::chat_ops::card::{Deed, Entry, Mark, Stir, end, rest_of, shares};
use crate::settings_frame::Scroller;
use crate::shell::ellipsize_face;
use stellarr_client::chat_ops::admin::{Room as Channel, access::Section};
use stellarr_ui::motion::Calm;

/// A row of the slice.
enum Line {
    Channel(bool, String),
    /// The new channel's, where its name is typed.
    New,
}
struct Group {
    caption: String,
    /// Where its plus moves the new channel; none where it already is.
    to: Option<Act>,
    rows: Vec<Line>,
}
const HINT: Face = Face::new(13, 400);
/// `.group-caption`.
const CAPTION: Face = Face::new(11, 600).tracking(80);

impl ChatScene {
    /// The server's channels and categories: the sheet's own read, or the
    /// rail's until it lands.
    fn placed(&self) -> (&[Channel], &[Section]) {
        match (&self.sheet.context, self.rail_layout()) {
            (Some(c), _) => (&c.menu.channels, &c.menu.sections),
            (None, Some(l)) => (&l.rooms, &l.sections),
            _ => (&[], &[]),
        }
    }
    fn placed_server(&self) -> &str {
        match (&self.sheet.context, &self.live) {
            (Some(c), _) => &c.menu.server.name,
            (None, Some(live)) => &live.server,
            _ => "",
        }
    }
    /// The slice: the loose channels by kind, then every category, with the
    /// new channel in the group it will join.
    fn slice(&self) -> Vec<Group> {
        let s = &self.sheet;
        let (channels, sections) = self.placed();
        let voice = s.kind == "voice";
        // The rail lists text channels first, then by its own order.
        let of = |section: Option<&str>, kind: Option<&str>| {
            let mine = |c: &&Channel| {
                c.section_id.as_deref() == section
                    && kind.is_none_or(|k| (c.kind == "voice") == (k == "voice"))
            };
            let mut all: Vec<_> = channels.iter().filter(mine).collect();
            all.sort_by_key(|c| c.kind == "voice");
            all
        };
        let line = |c: &&Channel| Line::Channel(c.kind == "voice", c.name.clone());
        let loose = [
            (web!("shell.textChannels"), "text"),
            (web!("shell.voiceChannels"), "voice"),
        ];
        if s.scope == Scope::NewSection {
            // One channel of each group, for context.
            let group = |caption: &str, all: Vec<&Channel>| Group {
                caption: caption.into(),
                to: None,
                rows: all.first().map(line).into_iter().collect(),
            };
            if sections.is_empty() {
                let loose = loose.map(|(caption, kind)| group(caption, of(None, Some(kind))));
                return loose.into();
            }
            let sections = sections.iter();
            return sections
                .map(|x| group(&x.name, of(Some(&x.id), None)))
                .collect();
        }
        let loose = loose.map(|(caption, kind)| (caption, None, Some(kind)));
        let sections = sections.iter().map(|x| (&*x.name, Some(&x.id), None));
        loose
            .into_iter()
            .chain(sections)
            .map(|(caption, id, kind)| {
                let here = s.place.as_ref() == id && kind.is_none_or(|k| k == s.kind);
                let all = of(id.map(String::as_str), kind);
                // A new text channel joins a category after its text ones, as
                // the rail will sort it; anything else joins the end.
                let at = if id.is_some() && !voice {
                    all.iter().filter(|c| c.kind != "voice").count()
                } else {
                    all.len()
                };
                let mut rows: Vec<_> = all.iter().map(line).collect();
                if here {
                    rows.insert(at, Line::New);
                }
                let to = (!here).then(|| Act::Move(id.cloned(), kind.unwrap_or(s.kind)));
                Group {
                    caption: caption.into(),
                    to,
                    rows,
                }
            })
            .collect()
    }
    /// Whether what is typed names a channel or category to make.
    pub(super) fn can_place(&self) -> bool {
        let typed = self.sheet.form.value(0);
        let named = match self.sheet.scope {
            Scope::NewChannel => !scope::slug(typed).is_empty(),
            _ => !typed.is_empty(),
        };
        named && !self.sheet.busy()
    }
    /// The dialog's card, as tall as what it holds. The slice scrolls once
    /// it is taller than its share, and on a phone the whole form does.
    pub(super) fn place_dialog(&self) -> Card<Hit> {
        let fit = Fit::of(self, 480);
        // Its height, from a first go as tall as it may be.
        let (_, tall) = self.place_on(&fit, fit.between(f32::MAX));
        self.place_on(&fit, fit.between(tall)).0
    }
    /// Lays the dialog out on the card `at`, whose own top is `off` from the
    /// pixel it takes, and says how tall it wants to be.
    fn place_on(&self, fit: &Fit, (at, off): (Rect, f32)) -> (Card<Hit>, f32) {
        let s = &self.sheet;
        let full = fit.full;
        let channel = s.scope == Scope::NewChannel;
        let (title, detail, deed, busy) = if channel {
            (
                web!("channel.new"),
                web!("channel.placeHint"),
                web!("channel.create"),
                web!("channel.creating"),
            )
        } else {
            (
                web!("section.newTitle"),
                web!("section.newDetail"),
                web!("section.new"),
                web!("section.creating"),
            )
        };
        let edge = fit.edge();
        let (side, top) = if full { (16, 18) } else { (24, 24) };
        let (x, w) = (at.x + edge + side, at.width - 2 * (edge + side) as u32);
        let mut p = Pen::new(x, at.y + edge + top, w);
        p.y += off;

        // The head, with its cross in the corner.
        let locked = self.dialog_locked();
        let (size, up, out, clear) = if full {
            (44, 10, 10, 44)
        } else {
            (32, 6, 8, 40)
        };
        let cross = Rect::new(x + w as i32 + out - size as i32, p.top() - up, size, size);
        p.stop(
            cross,
            Hit::Close,
            locked,
            Said::button(web!("common.close")),
        );
        p.pieces.push(Piece::Cross(cross, Hit::Close, locked));
        p.w = w - clear;
        p.para(title, Face::new(20, 700), 2500, INK);
        p.skip(6);
        let small = if full { 13 } else { 14 };
        p.para(detail, Face::regular(small), small * 145, BODY);
        p.w = w;
        p.skip(16);

        // The slice between them, and under it what stands at the foot.
        let from = p.top();
        let rest = p.y - from as f32;
        let slice = self.slice_pen((x, rest), w, 0, full);
        let tall = slice.tall;
        let hint = if channel {
            self.channel_hint()
        } else {
            web!("section.moveHint").into()
        };
        let notes = |rest: f32| {
            let mut under = Pen::new(x, 0, w);
            under.y = rest + 14.;
            under.para(&hint, HINT, 13 * 145, DIM);
            if !s.error.is_empty() {
                under.skip(2);
                under.para(&s.error, HINT, 13 * 145, RED);
            }
            under.skip(24);
            under
        };
        let high = if full { 44 } else { fit.screen.button(40) };
        let foot_at = notes(0.).y;
        let below = foot_at + (high as i32 + side + edge) as f32;

        let most = if full {
            slice.exact
        } else {
            slice.exact.min((self.geometry.h as f32 * 0.52).min(380.))
        };
        let wants = p.y - off - at.y as f32 + most + below;
        // Where the notes begin: under the slice, or as far over the foot as
        // they need where the card has no room for all of it.
        let start = if full || wants > fit.most() as f32 {
            foot(at) as f32 - below
        } else {
            p.y + most
        };
        let shown = (start.round() as i32 - from).max(0) as u32;
        // On a phone the form scrolls between the head and the notes, else
        // the slice does, which is no taller than it needs to be.
        let view = Rect::new(x, from, w, shown);
        let max = tall.saturating_sub(view.height) as i32;
        let slice = if max > 0 {
            // The scrollbar takes its 8 px from the rows.
            self.slice_pen((x, rest), w, 8, full)
        } else {
            slice
        };
        let scroll = s.scroll.clamp(0, max);
        let under_name = self.stand(&mut p, slice, view, (scroll, max), full);

        // The notes and the answers stand at the card's foot.
        let mut under = notes(start - start.round());
        under.shift(start.round() as i32);
        p.pieces.append(&mut under.pieces);
        let y = (start + foot_at).round() as i32;
        let buttons = [
            (Hit::Reset, Look::Plain, web!("common.cancel")),
            (Hit::Save, Look::Primary, deed),
        ];
        let halves = shares(w, 10, &buttons.each_ref().map(|b| b.1));
        for ((hit, look, label), (from, w)) in buttons.into_iter().zip(halves) {
            let deeds = hit == Hit::Save;
            let label = if deeds && locked { busy } else { label };
            let off = if deeds { !self.can_place() } else { locked };
            let deed = Deed::new(Place::Dialog, look, label)
                .busy(deeds && locked)
                .off(off);
            p.button(Rect::new(x + from, y, w, high), hit, deed);
        }
        let mut card = fit.finish(at, p, title, detail);
        (card.view, card.wheel, card.max) = (under_name, view, max);
        (card, wants)
    }
    /// Puts the slice, laid out from the window's top, on the card. Returns
    /// where its rows can be seen.
    fn stand(
        &self,
        p: &mut Pen<Hit>,
        mut slice: Slice,
        view: Rect,
        (scroll, max): (i32, i32),
        full: bool,
    ) -> Rect {
        let subtle = Some(self.appearance.tones.line_subtle);
        let frame = |y, tall| Piece::Plate(Rect::new(view.x, y, slice.w, tall), 14, PANEL, subtle);
        slice.rows.shift(view.y - scroll);
        let seen = if full {
            let mut inner = vec![frame(view.y - scroll, slice.tall)];
            slice.head.shift(view.y - scroll);
            inner.append(&mut slice.head.pieces);
            inner.append(&mut slice.rows.pieces);
            p.pieces.push(Piece::Scroll(view, inner));
            view
        } else {
            // The rows pass under the server's name.
            p.pieces.push(frame(view.y, view.height));
            slice.head.shift(view.y);
            p.pieces.append(&mut slice.head.pieces);
            let top = view.y + slice.name;
            let under = (foot(view) - 1 - top).max(0) as u32;
            let under = Rect::new(view.x + 1, top, view.width - 2, under);
            p.pieces
                .push(Piece::Scroll(under, std::mem::take(&mut slice.rows.pieces)));
            under
        };
        p.pieces
            .push(Piece::Thumb(view, Scroller::Pane, scroll, max));
        let within = if self.sheet.scope == Scope::NewChannel {
            web!("channel.placement")
        } else {
            web!("section.placement")
        };
        for mut stop in slice.rows.stops {
            stop.scrolls = true;
            stop.said.within = within;
            p.stops.push(stop);
        }
        seen
    }
    /// The slice `w` wide at `x`, laid out from the window's top and what its
    /// own is under a whole pixel, with `bar` px kept for its scrollbar.
    fn slice_pen(&self, (x, rest): (i32, f32), w: u32, bar: u32, full: bool) -> Slice {
        let s = &self.sheet;
        let tones = &self.appearance.tones;
        // On a phone the scrollbar is the form's, beside the slice.
        let (w, bar) = if full { (w - bar, 0) } else { (w, bar) };
        // Its edge of a pixel and 8 px of padding.
        let (left, wide) = (x + 9, w - 18 - bar);
        let mut head = Pen::new(x, 0, w);
        let face = Face::new(16, 600);
        let name = ellipsize_face(self.placed_server(), face, w - 34 - bar);
        // Under its edge 12 px, a line of 25.6, 11 px and the rule.
        head.text(x + 17, Row::at(rest + 13., 2560), name, face, INK);
        let under = rest + 1. + 49.6;
        let name = under.round() as i32;
        let rule = Rect::new(x + 1, name - 1, w - 2 - bar, 1);
        head.pieces
            .push(Piece::Plate(rule, 0, tones.line_subtle, None));
        let mut p = Pen::new(left, 0, wide);
        p.y = under + 8.;
        let groups = self.slice();
        let last = groups.len().saturating_sub(1);
        let mut gap = 0;
        for (i, group) in groups.into_iter().enumerate() {
            p.skip(gap);
            gap = 12;
            let tool = if full { 44 } else { 24 };
            let high = if group.to.is_some() { tool.max(26) } else { 26 };
            let cap = Rect::new(left, p.top(), wide, high);
            let mut until = end(cap) - 4;
            if let Some(act) = group.to {
                let at = Rect::new(
                    until - tool as i32,
                    cap.y + (high - tool) as i32 / 2,
                    tool,
                    tool,
                );
                until = at.x - 7;
                let caption = &group.caption;
                let said = tr_fmt!(
                    "Przenieś nowy kanał do grupy {caption}",
                    "Move the new channel to {caption}",
                    "Den neuen Kanal nach {caption} verschieben"
                );
                let locked = self.dialog_locked();
                p.stop(at, Hit::Act(act.clone()), locked, Said::button(said));
                p.pieces.push(Piece::Tile {
                    at,
                    hit: Some(Hit::Act(act)),
                    radius: 6,
                    fill: (Color::default(), OVER),
                    ink: (DIM, INK),
                    mark: Mark::Icon("plus", 14),
                    off: locked,
                });
            }
            let caption = group.caption.to_uppercase();
            p.label_here(left + 8, high, until, &caption, CAPTION, DIM);
            p.skip(high);
            let rows = group.rows.len();
            for (n, row) in group.rows.into_iter().enumerate() {
                match row {
                    Line::Channel(voice, name) => {
                        let at = Rect::new(left, p.top(), wide, 32);
                        let mut inner = Pen::new(left, at.y, wide);
                        inner.y = p.y;
                        let ink = BODY;
                        if voice {
                            let icon = Rect::new(left + 9, at.y + 9, 14, 14);
                            inner.pieces.push(Piece::Icon(icon, "speaker", DIM));
                        } else {
                            let face = Face::regular(13);
                            let x = left + 8 + (16 - face.width("#") as i32) / 2;
                            inner.label_here(x, 32, end(at), "#", face, DIM);
                        }
                        let until = end(at) - 8;
                        inner.label_here(left + 32, 32, until, &name, Face::regular(13), ink);
                        if s.scope == Scope::NewSection {
                            // `.dim`: there for context.
                            let faded = Stir::Faded(55);
                            p.pieces.push(Piece::Group(at, faded, inner.pieces));
                        } else {
                            p.pieces.append(&mut inner.pieces);
                        }
                        p.skip(32);
                    }
                    Line::New => {
                        p.skip(3);
                        self.new_row(&mut p, full);
                        // Its margin and the next group's are one.
                        if n + 1 < rows || i == last {
                            p.skip(3);
                        }
                    }
                }
            }
        }
        if s.scope == Scope::NewSection {
            p.skip(12);
            self.new_caption(&mut p, full);
            p.skip(2);
            let text = web!("section.emptyYet");
            let until = left + wide as i32 - 8;
            p.label_here(left + 8, 32, until, text, Face::regular(13), DIM);
            p.skip(32);
        }
        p.skip(11);
        Slice {
            tall: p.top() as u32,
            exact: p.y - rest,
            name,
            head,
            rows: p,
            w,
        }
    }
    /// `.ch-place-row.new`: the rail's open row with the name typed in it.
    fn new_row(&self, p: &mut Pen<Hit>, full: bool) {
        let s = &self.sheet;
        // A phone's text fields are all 16 px.
        let (high, tile, size) = if full { (48, 36, 16) } else { (40, 30, 15) };
        let at = Rect::new(p.x, p.top(), p.w, high);
        let (field, kind) = (Hit::Field(0), Hit::Act(Act::Kind));
        let on = |hit: &Hit| s.focus.as_ref() == Some(hit);
        let mut pieces = self.named_slot(at, on(&field) || on(&kind));
        let voice = s.kind == "voice";
        let glyph = Rect::new(at.x + 5, at.y + (high - tile) as i32 / 2, tile, tile);
        let says = if voice {
            web!("channel.makeText")
        } else {
            web!("channel.makeVoice")
        };
        let locked = self.dialog_locked();
        p.stop(glyph, kind.clone(), locked, Said::button(says));
        let accent = self.appearance.colors[7];
        pieces.push(Piece::Tile {
            at: glyph,
            hit: Some(kind),
            radius: 6,
            fill: (SOFT, Color::rgba(accent.r, accent.g, accent.b, 71)),
            ink: (LILAC, LILAC),
            mark: if voice {
                Mark::Icon("speaker", 14)
            } else {
                Mark::Letters("#".into(), Face::new(16, 600), rest_of(p.y))
            },
            off: locked,
        });
        let left = end(glyph) + 9;
        let text = Rect::new(left, at.y, (end(at) - 8 - left).max(0) as u32, high);
        let said = Said::new(Role::TextInput, web!("channel.name"))
            .note(self.channel_hint())
            .refused(s.error.as_str());
        p.stop(text, field.clone(), locked, said);
        let hint = web!("channel.newPlaceholder");
        let face = Face::new(size, 550);
        let mut entry = Entry::new(field, s.form.fields.first(), hint, face).from(p.y);
        entry.hint_face = Face::new(size, 400);
        pieces.push(Piece::Entry(text, entry));
        // Another place or kind is another row, which comes in anew.
        let name = match &s.place {
            Some(id) => format!("row {id}"),
            None => format!("row {}", s.kind),
        };
        self.enter(p, at, name, pieces);
        p.skip(high);
    }
    /// `.ch-place-cap.new`: the caption the category becomes.
    fn new_caption(&self, p: &mut Pen<Hit>, full: bool) {
        let field = Hit::Field(0);
        // 7 px over and under the line its letters make.
        let (face, tall) = if full {
            (Face::new(16, 600).tracking(80), 39.6_f32)
        } else {
            (CAPTION, 31.6)
        };
        let under = (p.y + tall).round() as i32;
        let at = Rect::new(p.x, p.top(), p.w, (under - p.top()) as u32);
        let on = self.sheet.focus.as_ref() == Some(&field);
        let mut pieces = self.named_slot(at, on);
        let text = Rect::new(at.x + 10, at.y + 7, at.width - 20, at.height - 14);
        let said = Said::new(Role::TextInput, web!("section.name"))
            .note(web!("section.moveHint"))
            .refused(self.sheet.error.as_str());
        p.stop(at, field.clone(), self.dialog_locked(), said);
        let draft = self.sheet.form.fields.first();
        let mut entry = Entry::new(field, draft, web!("section.name"), face);
        entry.upper = true;
        pieces.push(Piece::Entry(text, entry));
        self.enter(p, at, "caption".into(), pieces);
        p.y += tall;
    }
    /// The base of what is being named: the open row's ground ringed with
    /// the accent, and a halo round it while it has the keyboard.
    fn named_slot(&self, at: Rect, on: bool) -> Vec<Piece<Hit>> {
        let mut pieces = vec![Piece::Plate(at, 6, ROOM, Some(BRAND))];
        if on {
            let soft = self.appearance.tones.accent_soft;
            pieces.push(Piece::Halo(at, 6, soft));
        }
        pieces
    }
    fn enter(&self, p: &mut Pen<Hit>, at: Rect, name: String, pieces: Vec<Piece<Hit>>) {
        let round = Rect::new(at.x - 4, at.y - 4, at.width + 8, at.height + 8);
        let pieces = if self.dialog_locked() {
            vec![Piece::Group(round, Stir::Faded(60), pieces)]
        } else {
            pieces
        };
        p.pieces
            .push(Piece::Group(round, Stir::Rise(name, Calm::Same), pieces));
    }
    /// Scrolls to the new row: when its name gets the keyboard on opening,
    /// and after it moved.
    pub(in crate::chat_ops::sheet) fn show_new_row(&mut self) {
        self.show_stop(&Hit::Field(0));
    }
}

/// The slice of the rail: the server's name with the rule under it, and the
/// rows.
struct Slice {
    head: Pen<Hit>,
    rows: Pen<Hit>,
    /// How tall it is on whole pixels, and of itself.
    tall: u32,
    exact: f32,
    /// How far the name and its rule reach down it, with its edge.
    name: i32,
    w: u32,
}
