//! The import's dialog: a card with a head, one step under it that scrolls
//! and the answers at its foot. A stylesheet of its own on the web too, over
//! the fields of the create-server steps.
use super::*;
use crate::accessibility::Snapshot;
use crate::chat_ops::agenda::picker::{self, Part};
use crate::chat_ops::card::{
    BIG, Card, Deed, Entry as Typing, Now, Pen, Piece, Row, Said, Stop, end, foot, type_in,
};
use crate::controls::{Choice, Look, Pick, Place, Screen, Spot, Well, select_height};
use crate::dialog::{CREATE, show};
use crate::lines::Exact;
use crate::settings_frame::{Dragged, Scroller};
use crate::shell::ellipsize_face;
use crate::smooth::key_step;
use crate::{BODY, Cursor, Hand, INK, LINE, OVER, PANEL, RED, Rect, Surface};
use accesskit::Role;
use stellarr_client::chat_ops::agenda::clock;
use stellarr_ui::text::Face;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hit {
    /// A press beside the card.
    Beside,
    Close,
    Portal,
    Token,
    Source,
    AddBot,
    Reload,
    Name,
    Search,
    All,
    /// A channel by its place in the preview.
    Channel(usize),
    Kept(Kept),
    Access,
    Day,
    Calendar,
    Threads,
    Back,
    Next,
    Anew,
    Open,
    Restore,
    Discard,
    Retry,
}

const TEXT: Face = Face::regular(14);
/// A field's label, and what is typed under one, which takes its weight.
const LABEL: Face = Face::new(14, 550);
const PORTAL: &str = "https://discord.com/developers/applications";
/// The calendar's grid, and what its card adds on each side.
const GRID: u32 = 264;
const RIM: i32 = 12;

/// The card, and the channel list on it.
pub(super) struct Laid {
    pub card: Card<Hit>,
    pub list: Rect,
    /// How far the list scrolls.
    deep: i32,
}
/// What the width of the window decides.
#[derive(Clone, Copy)]
struct Form {
    /// Up to 520 px: the whole width, everything under everything.
    narrow: bool,
    /// Up to 767 px: larger letters to type.
    phone: bool,
    /// From 701 px: the channels and their history side by side.
    split: bool,
    /// How tall a button is.
    button: u32,
}

/// A paragraph: 14 px in lines of one and a half.
fn words(p: &mut Pen<Hit>, text: &str) {
    p.para(text, TEXT, 2100, BODY)
}
fn heading(p: &mut Pen<Hit>, text: &str) {
    p.para(text, Face::new(18, 650), 2880, INK)
}
fn label(p: &mut Pen<Hit>, text: &str) {
    p.para(text, LABEL, 2240, INK);
    p.skip(6);
}
/// Counts as the browser writes them; Polish groups from five digits.
fn amount(n: u64) -> String {
    let (gap, least) = match crate::language::current() {
        crate::language::Locale::Pl => (' ', 5),
        crate::language::Locale::En => (',', 4),
        crate::language::Locale::De => ('.', 4),
    };
    let digits = n.to_string();
    if digits.len() < least {
        return digits;
    }
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(gap)
        }
        out.push(digit)
    }
    out
}
/// The date as a browser's field shows it: the digits there are, and letters
/// for those to come. And where the next one goes.
fn dated(digits: &str) -> (String, usize) {
    let shape = tr!("dd.mm.rrrr", "dd/mm/yyyy", "tt.mm.jjjj");
    let mut typed = digits.chars();
    let mut at = None;
    let shown = shape.char_indices().map(|(i, c)| match c {
        '.' | '/' => c,
        _ => typed.next().unwrap_or_else(|| {
            at.get_or_insert(i);
            c
        }),
    });
    let shown: String = shown.collect();
    (shown, at.unwrap_or(shape.len()))
}
/// `.summary`: names beside what they stand at, in a column as wide as the
/// widest name.
fn summary(p: &mut Pen<Hit>, rows: &[(&str, String)]) {
    // The column is as wide as its longest name, to a part of a pixel.
    let names = rows.iter().map(|(name, _)| TEXT.run_advance(name));
    let wide = names.max().unwrap_or(0).min(u64::from(p.w) * 128 / 3);
    let past = (wide + 32) as i32 / 64 + 18;
    for (i, (name, value)) in rows.iter().enumerate() {
        if i > 0 {
            p.skip(8);
        }
        let (x, w, y) = (p.x, p.w, p.y);
        p.w = wide.div_ceil(64) as u32;
        p.para(name, TEXT, 2240, BODY);
        let low = p.y;
        (p.x, p.w, p.y) = (x + past, w.saturating_sub(past as u32), y);
        p.para(value, TEXT, 2240, INK);
        (p.x, p.w, p.y) = (x, w, p.y.max(low));
    }
}
/// `.notice`: a box round what `place` puts in it.
fn notice(p: &mut Pen<Hit>, place: impl FnOnce(&mut Pen<Hit>)) {
    let mut inner = Pen::new(p.x + 17, 0, p.w.saturating_sub(34));
    inner.y = p.y + 15.;
    place(&mut inner);
    let end = inner.y + 15.;
    let at = Rect::new(p.x, p.top(), p.w, (end.round() as i32 - p.top()) as u32);
    p.pieces.push(Piece::Plate(at, 10, OVER, Some(LINE)));
    p.add(inner);
    p.y = end;
}
/// A box from the pen down, from pixel to pixel.
fn boxed(p: &Pen<Hit>, w: u32, tall: f32) -> Rect {
    let end = (p.y + tall).round() as i32;
    Rect::new(p.x, p.top(), w, (end - p.top()) as u32)
}
/// One of a field's stops with its box and what is typed in it.
fn field(p: &mut Pen<Hit>, w: u32, tall: f32, said: Said, entry: Typing<Hit>) -> Rect {
    let at = boxed(p, w, tall);
    let text = Rect::new(at.x + 15, at.y, w.saturating_sub(30), at.height);
    p.stop(at, entry.hit, false, said);
    p.pieces.push(Piece::Well(at, entry.hit, Well::Step, false));
    p.pieces.push(Piece::Entry(text, entry));
    at
}
/// A checkbox or a radio button with its words, which work it too.
struct Offer<'a> {
    hit: Hit,
    label: &'a str,
    group: &'static str,
    on: bool,
    off: bool,
    /// An icon before the words.
    icon: Option<&'static str>,
}
fn option(p: &mut Pen<Hit>, o: Offer) {
    let past = 25 + if o.icon.is_some() { 25 } else { 0 };
    let lines: Vec<_> = TEXT
        .wrap(o.label, p.w.saturating_sub(past).max(1))
        .collect();
    let deep = lines.len() as f32 * 22.4;
    let tall = deep.max(30.);
    let bottom = (p.y + tall).round() as i32;
    let row = Rect::new(p.x, p.top(), p.w, (bottom - p.top()) as u32);
    let middle = (p.y + (tall - 16.) / 2.).round() as i32;
    let radio = !o.group.is_empty();
    let role = if radio {
        Role::RadioButton
    } else {
        Role::CheckBox
    };
    let said = Said::new(role, o.label).on(o.on);
    p.choice(row, o.hit, o.group, o.off, said);
    p.pieces.push(Piece::Tick {
        at: Rect::new(p.x, middle, 16, 16),
        row,
        hit: o.hit,
        round: radio,
        on: o.on,
        off: o.off,
    });
    if let Some(icon) = o.icon {
        let at = Rect::new(p.x + 25, middle, 16, 16);
        p.pieces.push(Piece::Icon(at, icon, BODY));
    }
    let mut y = p.y + (tall - deep) / 2.;
    for line in lines {
        p.text(p.x + past as i32, Row::at(y, 2240), line, TEXT, INK);
        y += 22.4;
    }
    p.y += tall;
}
fn place_link(p: &mut Pen<Hit>, hit: Hit, text: &str, line: u32, ink: crate::Color) {
    let at = Rect::new(p.x, p.top(), TEXT.width(text).min(p.w), line / 100);
    p.stop(at, hit, false, Said::new(Role::Link, text));
    p.para(text, TEXT, line, ink);
}

impl Wizard {
    fn title(&self) -> &'static str {
        let state = self.job.as_ref().map(|j| &j.state);
        if self.step != Step::Progress {
            web!("discordImport.title")
        } else if self.restoring {
            web!("discordImport.restoreAttachments")
        } else if self.repairs() && state == Some(&State::Failed) {
            web!("discordImport.attachmentsStopped")
        } else if self.repairs() {
            web!("discordImport.copyingAttachments")
        } else {
            match state {
                Some(State::Failed) => web!("discordImport.historyStopped"),
                Some(State::Completed) if self.repairable() => web!("discordImport.serverReady"),
                Some(State::Completed) => web!("discordImport.completed"),
                _ => web!("discordImport.title"),
            }
        }
    }
    /// The buttons at the foot, in their order.
    fn answers(&self, busy: bool) -> Vec<(Hit, Deed)> {
        use Look::{Plain, Primary, Quiet};
        let deed = |hit, look, label: &str| (hit, Deed::new(Place::Room, look, label).off(busy));
        let main = |label: &'static str| {
            let label = if busy {
                web!("discordImport.waiting")
            } else {
                label
            };
            let main = Deed::new(Place::Room, Primary, label);
            (Hit::Next, main.off(busy || !self.ready()))
        };
        let back = deed(Hit::Back, Quiet, web!("discordImport.back"));
        let open = |look| {
            let (hit, deed) = deed(Hit::Open, look, web!("discordImport.openServer"));
            let off = deed.off || self.destination.is_none();
            (hit, deed.off(off))
        };
        let next = match self.step {
            Step::Connect => web!("discordImport.connectButton"),
            Step::Review => web!("discordImport.start"),
            _ => web!("shell.createServerNext"),
        };
        let Some(job) = self.job.as_ref().filter(|_| self.step == Step::Progress) else {
            return if self.step == Step::Progress {
                self.waits()
            } else {
                vec![back, main(next)]
            };
        };
        let placed = job.server_id.is_some();
        match job.state {
            _ if self.restoring => vec![back, main(web!("discordImport.startAttachments"))],
            State::Completed => {
                let anew = deed(Hit::Anew, Quiet, web!("discordImport.newImport"));
                if self.repairable() {
                    let label = web!("discordImport.restoreAttachments");
                    vec![anew, open(Plain), deed(Hit::Restore, Primary, label)]
                } else {
                    vec![anew, open(Primary)]
                }
            }
            State::Failed if self.repairs() => {
                let mut all = vec![];
                if placed {
                    all.push(open(Plain))
                }
                all.push(main(web!("discordImport.resumeAttachments")));
                all
            }
            State::Failed => vec![
                deed(Hit::Discard, Quiet, web!("discordImport.discard")),
                main(web!("discordImport.resume")),
            ],
            State::Running => {
                let mut all = self.waits();
                if self.repairs() && placed {
                    all.insert(all.len() - 1, open(Quiet))
                }
                all
            }
        }
    }
    /// The answers while there is nothing to do but wait.
    fn waits(&self) -> Vec<(Hit, Deed)> {
        let deed = |hit, look, label: &str| (hit, Deed::new(Place::Room, look, label));
        let close = deed(Hit::Close, Look::Plain, web!("common.close"));
        if self.lost {
            vec![deed(Hit::Retry, Look::Quiet, web!("common.retry")), close]
        } else {
            vec![close]
        }
    }

    /// The step under the head, from the pen down with the space round it.
    /// `list` is given the place of the channel list and how far it scrolls.
    fn body(&self, p: &mut Pen<Hit>, form: Form, busy: bool, list: &mut (Rect, i32)) {
        p.skip(22);
        match self.step {
            Step::Connect => {
                heading(p, web!("discordImport.connect"));
                p.skip(14);
                place_link(p, Hit::Portal, web!("discordImport.portal"), 2100, BODY);
                p.skip(14);
                p.x += 20;
                p.w = p.w.saturating_sub(20);
                words(p, web!("discordImport.botHelp"));
                p.skip(6);
                words(p, web!("discordImport.botHistoryHelp"));
                p.x -= 20;
                p.w += 20;
                p.skip(14);
                self.token(p, form);
            }
            Step::Source => self.source_step(p, form, busy),
            Step::Channels => self.channels_step(p, form, busy, list),
            Step::Review => self.review_step(p),
            Step::Progress => self.progress_step(p, form),
        }
        if let Some(error) = self.error {
            p.skip(14);
            p.para(error, TEXT, 2100, RED);
        }
        p.skip(22);
    }
    fn token(&self, p: &mut Pen<Hit>, form: Form) {
        let name = web!("discordImport.token");
        label(p, name);
        let n = self.secret.len();
        let mut entry = Typing::new(Hit::Token, None, "", form.face(LABEL));
        entry.body = "•".repeat(n);
        entry.caret = entry.body.len();
        if self.picked {
            entry.picked = 0..entry.body.len();
        }
        let said = Said::new(Role::PasswordInput, name);
        field(p, p.w, form.tall(), said, entry);
        p.y += form.tall();
    }
    fn source_step(&self, p: &mut Pen<Hit>, form: Form, busy: bool) {
        heading(p, web!("discordImport.source"));
        p.skip(14);
        let Some(found) = &self.sources else { return };
        if found.servers.is_empty() {
            words(p, web!("discordImport.noServers"));
        } else {
            let name = web!("discordImport.sourceLabel");
            label(p, name);
            let high = select_height(form.phone, 64) as f32 / 64.;
            let at = boxed(p, p.w, high);
            let chosen = found.servers.iter().find(|s| s.id == self.source);
            // The first entry of the web's list asks for one, in the same ink.
            let value = chosen.map_or(web!("discordImport.chooseServer"), |s| s.name.as_str());
            p.stop(
                at,
                Hit::Source,
                false,
                Said::new(Role::ComboBox, name).note(value),
            );
            let open = self.choices.is_open();
            let shown = value.to_owned();
            p.pieces.push(Piece::Select(at, Hit::Source, shown, open));
            p.y += high;
        }
        p.skip(14);
        words(p, web!("discordImport.inviteHelp"));
        p.skip(14);
        let reload = Deed::new(
            Place::Room,
            Look::Quiet,
            web!("discordImport.refreshServers"),
        )
        .off(busy);
        let add = web!("discordImport.addBot");
        if form.narrow {
            place_link(p, Hit::AddBot, add, 2240, INK);
            p.skip(8);
            p.button(
                Rect::new(p.x, p.top(), p.w, form.button),
                Hit::Reload,
                reload,
            );
        } else {
            let y = p.y;
            p.y += (form.button as f32 - 22.4) / 2.;
            place_link(p, Hit::AddBot, add, 2240, INK);
            p.y = y;
            let x = p.x + TEXT.width(add) as i32 + 8;
            let at = Rect::new(x, p.top(), reload.width(), form.button);
            p.button(at, Hit::Reload, reload);
        }
        p.skip(form.button);
    }
    fn channels_step(&self, p: &mut Pen<Hit>, form: Form, busy: bool, list: &mut (Rect, i32)) {
        let Some(found) = &self.preview else { return };
        heading(p, web!("discordImport.scope"));
        p.skip(14);
        let name = web!("shell.serverName");
        label(p, name);
        let entry = Typing::new(Hit::Name, Some(&self.name), "", form.face(LABEL));
        let said = Said::new(Role::TextInput, name);
        field(p, p.w, form.tall(), said, entry);
        p.y += form.tall();
        p.skip(14);
        if !form.split {
            self.channels_part(p, form, found, list);
            p.skip(20);
            self.history_part(p, form, found, busy);
            return;
        }
        // `1.65fr 1fr`, the second behind a line of its own.
        let room = p.w.saturating_sub(20) as f32;
        let first = (room * 1.65 / 2.65).round() as u32;
        let top = p.y;
        let mut left = Pen::new(p.x, 0, first);
        left.y = top;
        self.channels_part(&mut left, form, found, list);
        let x = p.x + first as i32 + 20;
        let mut right = Pen::new(x + 21, 0, (p.x + p.w as i32 - x - 21).max(0) as u32);
        right.y = top;
        self.history_part(&mut right, form, found, busy);
        p.y = left.y.max(right.y);
        // A fieldset's border starts in the middle of its legend.
        let from = (top + 7. + 11.2).round() as i32;
        let line = Rect::new(x, from, 1, (p.top() - from).max(0) as u32);
        p.pieces.push(Piece::Rule(line, LINE));
        p.add(left);
        p.add(right);
    }
    fn channels_part(&self, p: &mut Pen<Hit>, form: Form, found: &Preview, list: &mut (Rect, i32)) {
        p.skip(7);
        let bold = Face::new(14, 650);
        p.para(web!("discordImport.channels"), bold, 2240, INK);
        p.skip(8);
        words(p, web!("discordImport.publicOnly"));
        if found.restricted_channels > 0 {
            p.skip(8);
            words(
                p,
                &tr_fmt!(
                    "Kanały pominięte ze względu na ograniczony dostęp: {}",
                    "Channels excluded due to access restrictions: {}",
                    "Kanäle, die aufgrund von Zugangsbeschränkungen ausgeschlossen sind: {}",
                    found.restricted_channels
                ),
            );
        }
        p.skip(8);
        if found.channels.is_empty() {
            return words(p, web!("discordImport.noChannels"));
        }
        let shown: Vec<_> = self.visible().collect();
        let every = match (self.search.body.trim().is_empty(), self.whole()) {
            (true, true) => web!("discordImport.clearAll"),
            (true, false) => web!("discordImport.selectAll"),
            (false, true) => web!("discordImport.clearVisible"),
            (false, false) => web!("discordImport.selectVisible"),
        };
        let every = Deed::new(Place::Room, Look::Plain, every).off(shown.is_empty());
        let hint = web!("discordImport.searchChannels");
        let entry = Typing::new(Hit::Search, Some(&self.search), hint, form.face(TEXT));
        let said = Said::new(Role::SearchInput, hint);
        if form.narrow {
            field(p, p.w, form.tall(), said, entry);
            p.y += form.tall() + 8.;
            p.button(Rect::new(p.x, p.top(), p.w, form.button), Hit::All, every);
            p.skip(form.button);
        } else {
            let wide = p.w.saturating_sub(every.width() + 8);
            field(p, wide, form.tall(), said, entry);
            let y = (p.y + (form.tall() - form.button as f32) / 2.).round() as i32;
            let at = Rect::new(p.x + wide as i32 + 8, y, every.width(), form.button);
            p.button(at, Hit::All, every);
            p.y += form.tall();
        }
        p.skip(8);
        if shown.is_empty() {
            words(p, web!("discordImport.noMatches"));
            p.skip(8);
        }
        *list = self.channel_list(p, form, found, &shown);
        p.skip(8);
        words(
            p,
            &tr_fmt!(
                "Wybrane kanały ({})",
                "Selected channels ({})",
                "Ausgewählte Kanäle ({})",
                self.checked().count()
            ),
        );
    }
    /// `.channelList`: the channels under their categories, those without one
    /// first. Its place and how far it scrolls.
    fn channel_list(
        &self,
        p: &mut Pen<Hit>,
        form: Form,
        found: &Preview,
        shown: &[(usize, &Entry)],
    ) -> (Rect, i32) {
        let known = |id: &str| found.sections.iter().any(|s| s.id == id);
        let of = |c: &Entry| c.section_id.clone().filter(|id| known(id));
        let first = (None, web!("discordImport.uncategorized"));
        let all = found
            .sections
            .iter()
            .map(|s| (Some(s.id.clone()), s.name.as_str()));
        let groups: Vec<_> = std::iter::once(first)
            .chain(all)
            .map(|(id, name)| {
                let here = shown.iter().filter(|(_, c)| of(c) == id);
                (name, here.collect::<Vec<_>>())
            })
            .filter(|(_, here)| !here.is_empty())
            .collect();
        let place = |q: &mut Pen<Hit>| {
            q.skip(8);
            for (i, (name, here)) in groups.iter().enumerate() {
                if i > 0 {
                    q.skip(8);
                }
                q.skip(4);
                q.para(name, Face::regular(13), 2080, BODY);
                q.skip(4);
                for (k, (at, c)) in here.iter().enumerate() {
                    if k > 0 {
                        q.skip(8);
                    }
                    let voice = c.kind == Kind::Voice;
                    option(
                        q,
                        Offer {
                            hit: Hit::Channel(*at),
                            label: &c.name,
                            group: "",
                            on: self.selected.contains(&c.id),
                            off: false,
                            icon: Some(if voice { "volumeLow" } else { "hash" }),
                        },
                    );
                }
            }
            q.skip(8);
        };
        // As high as what it holds, and no higher than this with its edge.
        let most = if form.narrow { 178. } else { 228. };
        let mut whole = Pen::new(p.x + 13, 0, p.w.saturating_sub(26));
        place(&mut whole);
        let tall = whole.y.min(most);
        let bottom = (p.y + tall + 2.).round() as i32;
        let at = Rect::new(p.x, p.top(), p.w, (bottom - p.top()) as u32);
        let view = Rect::new(at.x + 1, at.y + 1, at.width - 2, at.height - 2);
        let clear = crate::Color::default();
        p.pieces.push(Piece::Plate(at, 10, clear, Some(LINE)));
        let mut q = Pen::new(p.x + 13, 0, p.w.saturating_sub(26));
        let deep = q.scroll_as(Scroller::List, view, p.y + 1., self.list, place);
        for stop in &mut q.stops {
            stop.list = Some(view);
        }
        p.add(q);
        p.y += tall + 2.;
        (view, deep)
    }
    fn history_part(&self, p: &mut Pen<Hit>, form: Form, found: &Preview, busy: bool) {
        p.skip(7);
        let bold = Face::new(14, 650);
        p.para(web!("discordImport.history"), bold, 2240, INK);
        if self.kept.is_none() {
            p.skip(8);
            words(p, web!("discordImport.chooseHistory"));
        }
        for (kept, label) in [
            (Kept::Structure, web!("discordImport.structure")),
            (Kept::All, web!("discordImport.allHistory")),
            (Kept::Since, web!("discordImport.sinceDate")),
        ] {
            p.skip(8);
            option(
                p,
                Offer {
                    hit: Hit::Kept(kept),
                    label,
                    group: web!("discordImport.history"),
                    on: self.kept == Some(kept),
                    off: kept != Kept::Structure && !found.message_content,
                    icon: None,
                },
            );
        }
        if !found.message_content {
            p.skip(8);
            words(p, web!("discordImport.messageContent"));
            p.skip(8);
            let label = web!("discordImport.refreshHistoryAccess");
            let again = Deed::new(Place::Room, Look::Plain, label).off(busy);
            p.button(
                Rect::new(p.x, p.top(), p.w, form.button),
                Hit::Access,
                again,
            );
            p.skip(form.button);
        }
        if self.kept == Some(Kept::Since) {
            p.skip(8);
            self.day_field(p, form);
        }
        if !self.copies() {
            return;
        }
        p.skip(8);
        option(
            p,
            Offer {
                hit: Hit::Threads,
                label: web!("discordImport.threads"),
                group: "",
                on: self.threads,
                off: false,
                icon: None,
            },
        );
        if self.with_history().next().is_none() {
            p.skip(8);
            words(p, web!("discordImport.noHistory"));
        }
        let shut: Vec<_> = self.restricted().map(|c| format!("#{}", c.name)).collect();
        if !shut.is_empty() {
            p.skip(8);
            let text = tr_fmt!(
                "Dostęp do historii jest ograniczony w kanałach {}. Odznacz je albo wybierz samą strukturę.",
                "History access is restricted in {}. Clear those channels or choose channel structure only.",
                "Der Zugriff auf die Historie ist in {} eingeschränkt. Löschen Sie diese Kanäle oder wählen Sie nur die Kanalstruktur.",
                shut.join(", ")
            );
            words(p, &text);
        }
    }
    /// The first day to copy from, with the way to its calendar.
    fn day_field(&self, p: &mut Pen<Hit>, form: Form) {
        let name = web!("discordImport.startDate");
        label(p, name);
        let (shown, caret) = dated(&self.day);
        let mut entry = Typing::new(Hit::Day, None, "", form.face(LABEL));
        (entry.body, entry.caret) = (shown.clone(), caret);
        let said = Said::new(Role::TextInput, name).note(shown);
        let at = field(p, p.w, form.tall(), said, entry);
        let icon = Rect::new(end(at) - 32, at.y + (at.height as i32 - 16) / 2, 16, 16);
        let around = Rect::new(end(at) - 44, at.y, 44, at.height);
        let open = tr!("Otwórz kalendarz", "Open calendar", "Kalender öffnen");
        p.stop(around, Hit::Calendar, false, Said::button(open));
        p.pieces.push(Piece::Tile {
            at: Rect::new(icon.x - 6, icon.y - 6, 28, 28),
            hit: Some(Hit::Calendar),
            radius: 6,
            fill: (crate::Color::default(), OVER),
            ink: (INK, INK),
            mark: crate::chat_ops::card::Mark::Icon("calendar", 16),
            off: false,
        });
        p.y += form.tall();
    }
    fn review_step(&self, p: &mut Pen<Hit>) {
        let Some(found) = &self.preview else { return };
        heading(p, web!("discordImport.review"));
        p.skip(14);
        let day = || self.date().map(|d| d.to_string()).unwrap_or_default();
        let history = match self.kept {
            Some(Kept::Structure) => web!("discordImport.structure").to_owned(),
            Some(Kept::All) => web!("discordImport.allHistory").to_owned(),
            _ => tr_fmt!("Od {}", "From {}", "Ab {}", day()),
        };
        let channels: Vec<_> = self.checked().map(|c| c.name.as_str()).collect();
        let mut rows = vec![
            (web!("discordImport.sourceLabel"), found.name.clone()),
            (web!("shell.serverName"), self.name.body.trim().to_owned()),
            (web!("discordImport.channels"), channels.join(", ")),
            (web!("discordImport.history"), history),
        ];
        if self.copies() && self.threads {
            let yes = web!("discordImport.included").to_owned();
            rows.push((web!("discordImport.reviewThreads"), yes));
        }
        summary(p, &rows);
        p.skip(14);
        notice(p, |p| {
            words(p, web!("discordImport.reviewHelp"));
            if self.copies() {
                p.skip(8);
                words(p, web!("discordImport.reviewAttachments"));
            }
        });
    }
    fn progress_step(&self, p: &mut Pen<Hit>, form: Form) {
        let job = self.job.as_ref();
        heading(
            p,
            job.map_or(web!("discordImport.waiting"), |j| j.name.as_str()),
        );
        p.skip(14);
        if self.restoring {
            words(p, web!("discordImport.attachmentsHelp"));
            p.skip(14);
            return self.token(p, form);
        }
        match job {
            Some(job) if job.state == State::Completed => self.outcome(p, job),
            Some(job) if job.state == State::Failed => {
                words(p, problem(job.error.as_deref().unwrap_or("")));
                p.skip(14);
                words(p, web!("discordImport.resumeHelp"));
                p.skip(14);
                self.token(p, form);
            }
            job => {
                if let Some(job) = job.filter(|_| self.repairs()) {
                    let left = tr_fmt!(
                        "Pozostało {} wiadomości z brakującymi plikami.",
                        "{} messages still have missing files.",
                        "Bei {} Nachrichten fehlen noch Dateien.",
                        amount(job.pending_attachments)
                    );
                    words(p, &left);
                } else {
                    let of = job.and_then(|j| j.total_sources);
                    let done = job.map_or(0, |j| j.completed_sources);
                    match of {
                        None => words(p, web!("discordImport.preparing")),
                        Some(0) => words(p, web!("discordImport.finishing")),
                        Some(of) => words(
                            p,
                            &tr_fmt!(
                                "Historia przeniesiona z {} z {} kanałów i wątków.",
                                "History copied from {} of {} channels and threads.",
                                "Geschichte kopiert von {} von {} Kanälen und Threads.",
                                done,
                                of
                            ),
                        ),
                    }
                    p.skip(14);
                    let bar = Rect::new(p.x, p.top(), p.w, 14);
                    p.pieces.push(Piece::Bar(bar, done, of.unwrap_or(0)));
                    p.skip(14);
                }
                p.skip(14);
                words(p, web!("discordImport.progressHelp"));
                if self.lost {
                    p.skip(14);
                    words(p, web!("discordImport.pollFailed"));
                }
            }
        }
    }
    fn outcome(&self, p: &mut Pen<Hit>, job: &Status) {
        let mut rows = vec![
            (
                web!("discordImport.channelsImported"),
                amount(job.channels_imported),
            ),
            (
                web!("discordImport.sectionsImported"),
                amount(job.sections_imported),
            ),
        ];
        let report = job.report.as_ref().filter(|_| job.history_requested);
        if let Some(report) = report {
            let copied = amount(report.messages);
            rows.push((web!("discordImport.messagesCopied"), copied));
            if report.skipped_messages > 0 {
                let skipped = amount(report.skipped_messages);
                rows.push((web!("discordImport.messagesSkipped"), skipped));
            }
        }
        summary(p, &rows);
        p.skip(14);
        if !job.history_requested {
            words(p, web!("discordImport.structureResult"));
            p.skip(14);
        } else if report.is_some_and(|r| r.messages == 0 && r.skipped_messages == 0) {
            words(p, web!("discordImport.emptyHistoryResult"));
            p.skip(14);
        }
        if !self.repairable() {
            return words(p, web!("discordImport.removeBot"));
        }
        notice(p, |p| {
            let bold = Face::new(14, 650);
            p.para(web!("discordImport.attachmentsPending"), bold, 2240, INK);
            p.skip(8);
            let name = web!("discordImport.messagesMissingAttachments");
            summary(p, &[(name, amount(job.pending_attachments))]);
            p.skip(8);
            words(p, web!("discordImport.attachmentOnlyHelp"));
            p.skip(8);
            words(p, web!("discordImport.keepBot"));
        });
    }
    fn draft(&mut self) -> Option<&mut Draft> {
        let draft = match self.focus {
            Some(Hit::Name) => &mut self.name,
            Some(Hit::Search) => &mut self.search,
            _ => return None,
        };
        draft.remember();
        Some(draft)
    }
}
impl Form {
    fn of(screen: Screen) -> Self {
        Self {
            narrow: screen.w <= 520,
            phone: screen.phone(),
            split: screen.w >= 701,
            button: screen.button(36),
        }
    }
    /// A field's height, border and all.
    fn tall(self) -> f32 {
        if self.phone { 47.6 } else { 44.4 }
    }
    fn face(self, face: Face) -> Face {
        match (self.phone, face == LABEL) {
            (true, true) => Face::new(16, 550),
            (true, false) => BIG,
            (false, _) => face,
        }
    }
}

impl ChatScene {
    pub(super) fn import_laid(&self) -> Option<Laid> {
        let w = self.tools.import.as_deref()?;
        let busy = self.import_busy();
        let screen = self.screen();
        let (window, free, form) = (screen.w, screen.h, Form::of(screen));
        let pad: u32 = if form.narrow { 16 } else { 24 };
        let most = free.saturating_sub(if form.narrow { 24 } else { 48 });
        let wide = if form.narrow {
            window
        } else {
            window.saturating_sub(48).min(720)
        };
        let x = ((window - wide) / 2) as i32;
        let inner = wide.saturating_sub(2 + 2 * pad);
        let left = x + 1 + pad as i32;

        // The answers stand at the right and go on in another row when they
        // must.
        let mut rows: Vec<(u32, Vec<(Hit, Deed)>)> = vec![];
        for (hit, deed) in w.answers(busy) {
            let more = deed.width();
            match rows.last_mut() {
                Some((used, row)) if *used + 12 + more <= inner => {
                    *used += 12 + more;
                    row.push((hit, deed));
                }
                _ => rows.push((more, vec![(hit, deed)])),
            }
        }
        // The way out is a finger's size on a phone, and the head with it.
        let out: u32 = if form.phone { 44 } else { 36 };
        let head = 37 + out;
        let pitch = form.button + 12;
        let tail = 37 + pitch * rows.len() as u32 - 12;
        let room = most.saturating_sub(2 + head + tail) as f32;
        let whole = {
            let mut p = Pen::new(left, 0, inner);
            w.body(&mut p, form, busy, &mut Default::default());
            p.y
        };
        let shown = whole.min(room);
        let natural = (2 + head + tail) as f32 + shown;
        // Stretched to its most on a phone, from the top.
        let (top, tall) = if form.narrow {
            (0., most as f32)
        } else {
            ((free as f32 - natural) / 2., natural)
        };
        let px = |y: f32| y.round() as i32;
        let at = Rect::new(x, px(top), wide, (px(top + tall) - px(top)) as u32);

        let mut p = Pen::new(left, 0, inner);
        let title = w.title();
        let cross = Rect::new(left + (inner - out) as i32, px(top + 19.), out, out);
        p.stop(cross, Hit::Close, busy, Said::button(web!("common.close")));
        p.pieces.push(Piece::Cross(cross, Hit::Close, busy));
        let big = Face::new(20, 650);
        let words = ellipsize_face(title, big, (cross.x - 12 - left).max(0) as u32);
        p.text(
            left,
            Row::at(top + 19. + (out - 32) as f32 / 2., 3200),
            words,
            big,
            INK,
        );
        let line = |y: i32| Piece::Rule(Rect::new(x + 1, y, wide - 2, 1), LINE);
        let from = top + 1. + head as f32;
        p.pieces.push(line(px(from) - 1));

        let view = Rect::new(
            x + 1,
            px(from),
            wide - 2,
            (px(from + shown) - px(from)) as u32,
        );
        let list = std::cell::Cell::default();
        let before = p.stops.len();
        let max = p.scroll(view, from, w.scroll, |p| {
            let mut found = Default::default();
            w.body(p, form, busy, &mut found);
            list.set(found);
        });
        for stop in &mut p.stops[before..] {
            stop.scrolls = true;
        }
        let (mut list, deep): (Rect, i32) = list.get();
        list.y -= w.scroll.clamp(0, max);

        let under = from + shown;
        p.pieces.push(line(px(under)));
        for (i, (used, row)) in rows.into_iter().enumerate() {
            let y = px(under + 19.) + (pitch * i as u32) as i32;
            let mut x = left + inner as i32 - used as i32;
            for (hit, deed) in row {
                let at = Rect::new(x, y, deed.width(), form.button);
                x = end(at) + 12;
                p.button(at, hit, deed);
            }
        }
        let card = Card {
            at,
            full: false,
            radius: 18,
            ground: PANEL,
            line: LINE,
            pieces: p.pieces,
            stops: p.stops,
            view,
            wheel: view,
            max,
            title: title.into(),
            detail: String::new(),
            picture: Rect::default(),
        };
        Some(Laid { card, list, deep })
    }
    /// The servers to choose from while their list may open.
    fn import_offers(&self) -> Vec<Choice<'_>> {
        let found = self.tools.import.as_ref().and_then(|w| w.sources.as_ref());
        let all = found.iter().flat_map(|f| &f.servers);
        all.map(|s| Choice::new(&s.name)).collect()
    }
    fn import_spot<'a>(&self, card: &Card<Hit>, choices: &'a [Choice<'a>]) -> Option<Spot<'a>> {
        let w = self.tools.import.as_ref()?;
        let all = &w.sources.as_ref()?.servers;
        Some(Spot {
            field: card.find(&Hit::Source)?.at,
            choices,
            chosen: all.iter().position(|s| s.id == w.source),
            screen: self.screen(),
            pointer: self.pointer,
        })
    }
    /// The open calendar's card, under its field or over it.
    fn import_month(&self, card: &Card<Hit>) -> Option<Rect> {
        let picker = self.tools.import.as_ref()?.calendar.as_ref()?;
        let field = card.find(&Hit::Day)?.at;
        let wide = GRID + 2 * RIM as u32;
        let tall = picker.height(GRID) + 2 * RIM as u32;
        let (w, h) = (self.geometry.w as i32, self.geometry.h as i32);
        let x = field.x.min(w - 12 - wide as i32).max(12);
        let below = foot(field) + 6;
        let y = if below + tall as i32 + 12 <= h {
            below
        } else {
            (field.y - 6 - tall as i32).max(12)
        };
        Some(Rect::new(x, y, wide, tall))
    }
    fn month_grid(at: Rect) -> Exact {
        Rect::new(at.x + RIM, at.y + RIM, GRID, at.height - 2 * RIM as u32).into()
    }

    pub(in crate::chat_ops) fn draw_import(&self, s: &mut Surface) -> bool {
        let laid = self.import_laid();
        let open = laid.is_some();
        let scrim = self.appearance.tones.scrim_strong;
        let laid = laid.map(|laid| (laid.card.at, laid.card));
        show(s, "import", &CREATE, scrim, laid, |s, card| {
            self.paint_import(s, &card)
        });
        open
    }
    fn paint_import(&self, s: &mut Surface, card: &Card<Hit>) {
        let Some(w) = &self.tools.import else { return };
        let month = self.import_month(card);
        let over = w.choices.is_open()
            || month.is_some_and(|r| self.pointer.is_some_and(|(x, y)| r.contains(x, y)));
        let now = Now {
            pointer: self.pointer.filter(|_| !over),
            pressed: w.pressed.as_ref(),
            focus: w.focus.as_ref().filter(|_| month.is_none()),
        };
        self.paint_on_card(s, card, &now);
        let offers = self.import_offers();
        if let Some(spot) = self.import_spot(card, &offers) {
            let kit = self.kit(Place::Dialog, PANEL);
            kit.list(s, &w.choices, &spot);
        }
        if let (Some(at), Some(picker)) = (month, &w.calendar) {
            s.shadow(at, 12, 4, 14, self.appearance.tones.elev_pop);
            s.rounded(at, 12, PANEL);
            s.border(at, 12, 1, LINE);
            self.paint_day_picker(s, picker, Self::month_grid(at), Some(w.part));
        }
    }
    pub(crate) fn import_cursor(&self) -> Cursor {
        let (Some(w), Some(laid)) = (&self.tools.import, self.import_laid()) else {
            return Cursor::Default;
        };
        let Some((x, y)) = self.pointer else {
            return Cursor::Default;
        };
        if let (Some(at), Some(picker)) = (self.import_month(&laid.card), &w.calendar)
            && at.contains(x, y)
        {
            return match picker.hit(Self::month_grid(at), x, y) {
                Some(picker::Hit::Day(day)) if !picker.allowed(day) => Cursor::Default,
                Some(_) => Cursor::Pointer,
                None => Cursor::Default,
            };
        }
        if w.choices.is_open() {
            return Cursor::Pointer;
        }
        match laid.card.stop(x, y) {
            Some(stop) if stop.off || stop.ticks() => Cursor::Default,
            Some(stop) if laid.card.entry(&stop.hit).is_some() => Cursor::Text,
            Some(_) => Cursor::Pointer,
            None => Cursor::Default,
        }
    }

    /// Whether what is typed goes to the token, which has no input method.
    pub(crate) fn import_token_keys(&self) -> bool {
        let import = self.tools.import.as_ref();
        import.is_some_and(|w| w.focus == Some(Hit::Token))
    }
    /// Whether one of the web's fields or boxes has the keyboard.
    pub(crate) fn import_typing(&self) -> bool {
        let focus = self.tools.import.as_ref().and_then(|w| w.focus);
        matches!(
            focus,
            Some(
                Hit::Token
                    | Hit::Source
                    | Hit::Name
                    | Hit::Search
                    | Hit::Channel(_)
                    | Hit::Kept(_)
                    | Hit::Day
                    | Hit::Threads
            )
        )
    }
    /// Where an input method puts its window, while a name or a search of the
    /// import has the keyboard. A browser keeps them out of a password.
    pub(crate) fn import_ime(&self) -> Option<(i32, i32)> {
        let focus = self.tools.import.as_ref()?.focus?;
        if !matches!(focus, Hit::Name | Hit::Search) {
            return None;
        }
        let laid = self.import_laid()?;
        let (r, entry) = laid.card.entry(&focus)?;
        Some(entry.clone().composing(&self.preedit).caret_foot(r))
    }

    /// Input for the open import, which takes all of it.
    pub(crate) fn import_event(&mut self, e: &Event, now_ms: u64) -> bool {
        let Some(laid) = self.import_laid() else {
            return false;
        };
        let card = &laid.card;
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave | Event::Blur => self.pointer = None,
            _ => {}
        }
        if self.hear_composing(e) {
            return true;
        }
        if self.import_month_event(e, card) || self.import_choice_event(e, card, now_ms) {
            return true;
        }
        let dragged = self.card_bar_event(e, card);
        let Some(w) = &mut self.tools.import else {
            return true;
        };
        match dragged {
            Dragged::No => {}
            Dragged::Used => return true,
            Dragged::To(what, at) => {
                match what {
                    Scroller::List => w.list = at,
                    Scroller::Pane => w.scroll = at,
                    Scroller::Field => {}
                }
                return true;
            }
        }
        let focus = w.focus;
        match e {
            Event::Move(x, y) => {
                if let Some(hit) = w.pressed
                    && let Some((r, entry)) = card.entry(&hit)
                {
                    let to = self.clicks.drag(&entry.under(r, true, (*x, *y)));
                    if let Some(d) = w.draft() {
                        d.pick(to);
                    }
                }
            }
            Event::Leave | Event::Blur => w.pressed = None,
            Event::Down => {
                let hit = self.import_under(card);
                self.import_down(card, hit)
            }
            Event::Up => {
                let pressed = w.pressed.take();
                let hit = self.import_under(card);
                if let Some(hit) = hit.filter(|_| pressed == hit) {
                    if hit != Hit::Beside
                        && let Some(w) = &mut self.tools.import
                    {
                        w.focus = Some(hit);
                    }
                    self.import_do(hit)
                }
            }
            Event::Scroll(by) => self.import_scroll(&laid, *by),
            Event::Tab { reverse } => {
                if let Some(stop) = card.next(focus.as_ref(), *reverse) {
                    self.import_reach(&laid, &stop.clone())
                }
            }
            Event::Key(Key::Escape) => self.import_close(),
            Event::Key(Key::Enter | Key::Submit) => match focus {
                Some(hit) if works(hit) => self.import_press(card, hit),
                Some(_) => self.import_submit(),
                None => {}
            },
            Event::Text(t) => match focus {
                Some(Hit::Day) if t == " " => self.import_do(Hit::Calendar),
                Some(hit) if card.entry(&hit).is_some() => self.import_text(t),
                Some(hit) if t == " " => self.import_press(card, hit),
                _ => {}
            },
            Event::Key(Key::SelectAll) => {
                w.picked = focus == Some(Hit::Token);
                if let Some(d) = w.draft() {
                    d.anchor = Some(0);
                    d.caret = d.body.len();
                }
            }
            Event::Key(k @ (Key::Copy | Key::Cut)) => {
                // The token is never given back.
                let Some(d) = w.draft() else { return true };
                let picked = d.body[d.selection()].to_owned();
                if !picked.is_empty() {
                    if *k == Key::Cut {
                        d.insert("");
                    }
                    self.action = Some(Action::Copy(picked));
                }
            }
            Event::Key(Key::Down) if focus == Some(Hit::Day) => self.import_do(Hit::Calendar),
            Event::Key(k) => match focus.and_then(|hit| card.turn(&hit, *k)).cloned() {
                Some(stop) => {
                    self.import_reach(&laid, &stop);
                    self.import_do(stop.hit)
                }
                None if focus.is_some_and(|hit| card.entry(&hit).is_some()) => {
                    self.import_edit(*k, false)
                }
                None => {
                    // The channel list, while the keyboard is in it.
                    let list = focus.and_then(|hit| card.find(&hit)?.list);
                    let (view, at, max) = match list.filter(|_| laid.deep > 0) {
                        Some(list) => (list, w.list, laid.deep),
                        None => (card.view, w.scroll, card.max),
                    };
                    let over = (view.x + 1, view.y + view.height as i32 / 2);
                    if let Some(by) = key_step(*k, view.height) {
                        self.key_scroll_over(over, (at.min(max), max), by, now_ms);
                    }
                }
            },
            Event::Extend(k) => self.import_edit(*k, true),
            _ => {}
        }
        true
    }
    /// The list of servers over the dialog, and the keys that open it.
    fn import_choice_event(&mut self, e: &Event, card: &Card<Hit>, now_ms: u64) -> bool {
        let Some(w) = &mut self.tools.import else {
            return false;
        };
        if !w.choices.is_open() && w.focus != Some(Hit::Source) {
            return false;
        }
        let mut choices = std::mem::take(&mut w.choices);
        let offers = self.import_offers();
        let pick = self
            .import_spot(card, &offers)
            .map_or(Pick::Ignored, |spot| choices.event(e, &spot, now_ms));
        drop(offers);
        let Some(w) = &mut self.tools.import else {
            return false;
        };
        w.choices = choices;
        if let (Pick::Chosen(i), Some(found)) = (pick, &w.sources)
            && let Some(server) = found.servers.get(i)
        {
            w.source = server.id.clone();
        }
        pick != Pick::Ignored
    }
    /// The calendar over the dialog, which holds the keyboard while it is
    /// open. A press beside it closes it and still lands.
    fn import_month_event(&mut self, e: &Event, card: &Card<Hit>) -> bool {
        let Some(at) = self.import_month(card) else {
            return false;
        };
        let (grid, pointer) = (Self::month_grid(at), self.pointer);
        let Some(w) = &mut self.tools.import else {
            return false;
        };
        let Some(picker) = &mut w.calendar else {
            return false;
        };
        let inside = pointer.is_some_and(|(x, y)| at.contains(x, y));
        let mut chosen = None;
        match e {
            Event::Move(..) => return inside,
            Event::Down if inside => {
                w.month_down = pointer.and_then(|(x, y)| picker.hit(grid, x, y));
            }
            Event::Down => {
                // The icon closes what it opened.
                let icon = card.find(&Hit::Calendar).map(|stop| stop.at);
                w.calendar = None;
                let (x, y) = pointer.unwrap_or_default();
                return icon.is_some_and(|r| r.contains(x, y));
            }
            Event::Up => {
                let hit = pointer.and_then(|(x, y)| picker.hit(grid, x, y));
                match w.month_down.take().filter(|down| hit == Some(*down)) {
                    Some(picker::Hit::Day(day)) => chosen = Some(day),
                    Some(picker::Hit::Part(part)) => {
                        w.part = part;
                        picker.shift(if part == Part::Prev { -1 } else { 1 })
                    }
                    None => {}
                }
            }
            Event::Tab { reverse } => {
                let all = [Part::Prev, Part::Next, Part::Grid];
                let i = all.iter().position(|p| *p == w.part).unwrap_or(0);
                w.part = all[(i + if *reverse { 2 } else { 1 }) % 3];
            }
            Event::Key(Key::Escape) => w.calendar = None,
            Event::Key(Key::Enter | Key::Submit) => match w.part {
                Part::Grid => chosen = Some(picker.day),
                part => picker.shift(if part == Part::Prev { -1 } else { 1 }),
            },
            Event::Text(t) if t == " " => match w.part {
                Part::Grid => chosen = Some(picker.day),
                part => picker.shift(if part == Part::Prev { -1 } else { 1 }),
            },
            Event::Key(k) => {
                picker.key(w.part, *k);
            }
            Event::Leave | Event::Blur => return false,
            _ => {}
        }
        if let Some(day) = chosen.filter(|day| picker_allows(w.calendar.as_ref(), *day)) {
            w.day = format!("{:02}{:02}{:04}", day.day(), day.month(), day.year());
            w.calendar = None;
            w.focus = Some(Hit::Day);
        }
        true
    }

    fn import_under(&self, card: &Card<Hit>) -> Option<Hit> {
        let (x, y) = self.pointer?;
        if !card.at.contains(x, y) {
            return Some(Hit::Beside);
        }
        card.stop(x, y).filter(|t| !t.off).map(|t| t.hit)
    }
    fn import_down(&mut self, card: &Card<Hit>, hit: Option<Hit>) {
        let pointer = self.pointer;
        let Some(w) = &mut self.tools.import else {
            return;
        };
        // The token's dots are one word.
        w.picked = hit == Some(Hit::Token) && self.clicks.again();
        if let Some(hit) = hit
            && let Some((r, entry)) = card.entry(&hit)
            && let Some(at) = pointer
        {
            let to = self.clicks.press(&entry.under(r, w.focus == Some(hit), at));
            w.focus = Some(hit);
            if let Some(d) = w.draft() {
                d.pick(to);
            }
        }
        w.pressed = hit;
    }
    fn import_scroll(&mut self, laid: &Laid, by: i64) {
        let Some((x, y)) = self.pointer else { return };
        let Some(w) = &mut self.tools.import else {
            return;
        };
        let to = |at: i32, max: i32| (i64::from(at.min(max)) + by).clamp(0, i64::from(max)) as i32;
        let view = laid.card.view;
        if laid.deep > 0 && laid.list.contains(x, y) && view.contains(x, y) {
            w.list = to(w.list, laid.deep);
        } else if view.contains(x, y) {
            w.scroll = to(w.scroll, laid.card.max);
        }
    }
    /// Focuses a control, from Tab or assistive technology, and scrolls to
    /// show it: the channel list first, then the step.
    fn import_reach(&mut self, laid: &Laid, stop: &Stop<Hit>) {
        let Some(w) = &mut self.tools.import else {
            return;
        };
        let mut stop = stop.clone();
        if let Some(list) = stop.list {
            let up = list.y + 6 - stop.at.y;
            let low = foot(stop.at) - (foot(list) - 6);
            let by = if up > 0 { -up } else { low.max(0) };
            let from = w.list.clamp(0, laid.deep);
            w.list = (from + by).clamp(0, laid.deep);
            stop.at.y -= w.list - from;
        }
        w.scroll = laid.card.reveal(&stop, w.scroll.min(laid.card.max));
        w.focus = Some(stop.hit);
        w.picked = stop.hit == Hit::Token;
        if let Some(d) = w.draft() {
            d.anchor = Some(0);
            d.caret = d.body.len();
        }
    }
    pub(crate) fn import_focus(&mut self, k: usize) -> bool {
        let Some(laid) = self.import_laid() else {
            return false;
        };
        let Some(stop) = laid.card.stops.get(k).cloned() else {
            return false;
        };
        self.import_reach(&laid, &stop);
        true
    }
    pub(crate) fn accessible_import(&self, tree: &mut Snapshot) {
        let (Some(w), Some(laid)) = (&self.tools.import, self.import_laid()) else {
            return;
        };
        let refused = w.error.unwrap_or_default();
        self.read_card(tree, &laid.card, w.focus.as_ref(), refused);
    }

    fn import_text(&mut self, text: &str) {
        let Some(w) = &mut self.tools.import else {
            return;
        };
        match w.focus {
            Some(Hit::Token) if text.trim().is_empty() => {}
            Some(Hit::Token) => {
                if std::mem::take(&mut w.picked) {
                    w.secret = Token::default();
                }
                w.error = None;
                if !w.secret.append(text) {
                    w.error = Some(problem("discord-invalid-token"));
                }
            }
            Some(Hit::Day) => {
                let digits = text.chars().filter(char::is_ascii_digit);
                let room = 8 - w.day.len().min(8);
                w.day.extend(digits.take(room));
            }
            focus => {
                let limit = if focus == Some(Hit::Name) { 80 } else { 100 };
                let mut text = text.replace(['\n', '\r', '\t'], " ");
                text.retain(|c| !c.is_control());
                if let Some(d) = w.draft() {
                    type_in(d, &text, limit);
                }
                if focus == Some(Hit::Search) {
                    w.list = 0;
                }
            }
        }
    }
    fn import_edit(&mut self, key: Key, extend: bool) {
        use Key::{Backspace, End, Far, Home, Left, Redo, Right, Undo};
        let Some(w) = &mut self.tools.import else {
            return;
        };
        let cuts = key.erases();
        match w.focus {
            Some(Hit::Token) if cuts => {
                // Its dots are one word.
                if std::mem::take(&mut w.picked) || key != Backspace {
                    w.secret = Token::default();
                } else {
                    w.secret.pop();
                }
                w.error = None;
            }
            Some(Hit::Token) => w.picked = false,
            Some(Hit::Day) if key == Backspace => {
                w.day.pop();
            }
            Some(Hit::Day) if cuts => w.day.clear(),
            Some(Hit::Name | Hit::Search)
                if cuts || matches!(key, End | Far(_) | Home | Left | Redo | Right | Undo) =>
            {
                if let Some(d) = w.draft() {
                    d.key_at(Rect::default(), Hand::ONE, key, extend);
                }
            }
            _ => {}
        }
    }
    fn import_press(&mut self, card: &Card<Hit>, hit: Hit) {
        if card.find(&hit).is_some_and(|stop| !stop.off) {
            self.import_do(hit)
        }
    }
    /// What a control does.
    fn import_do(&mut self, hit: Hit) {
        let Some(w) = &mut self.tools.import else {
            return;
        };
        match hit {
            Hit::Beside | Hit::Close => self.import_close(),
            Hit::Portal => self.action = Some(Action::OpenWeb(PORTAL.into())),
            Hit::AddBot => {
                if let Some(found) = &w.sources {
                    self.action = Some(Action::OpenWeb(found.install_url.clone()));
                }
            }
            Hit::Source => {
                let all = w.sources.iter().flat_map(|f| &f.servers);
                let chosen = all.into_iter().position(|s| s.id == w.source);
                w.choices.show(chosen);
            }
            Hit::Reload => self.import_ask(Ask::Sources(true)),
            Hit::Access => self.import_ask(Ask::Access),
            Hit::All => {
                let ids: Vec<_> = w.visible().map(|(_, c)| c.id.clone()).collect();
                if w.whole() {
                    w.selected.retain(|id| !ids.contains(id));
                } else {
                    w.selected.extend(ids)
                }
            }
            Hit::Channel(i) => {
                let id = w.preview.as_ref().and_then(|p| p.channels.get(i));
                if let Some(id) = id.map(|c| c.id.clone())
                    && !w.selected.remove(&id)
                {
                    w.selected.insert(id);
                }
            }
            Hit::Kept(kept) => w.kept = Some(kept),
            Hit::Threads => w.threads = !w.threads,
            Hit::Calendar => {
                let day = w.date();
                w.calendar = Some(Picker::past(clock::zone(), None, day));
                w.part = Part::Grid;
                w.month_down = None;
                w.focus = Some(Hit::Day);
            }
            Hit::Back => self.import_back(),
            Hit::Next => self.import_submit(),
            Hit::Anew => self.import_anew(),
            Hit::Open => {
                let at = w.destination;
                if let Some(i) = at
                    && self.show_server_side()
                {
                    self.discord_job = None;
                    self.tools = Tools::default();
                    self.action = Some(Action::Server(i));
                }
            }
            Hit::Restore => {
                w.restoring = true;
                w.scroll = 0;
                w.focus = Some(Hit::Token);
            }
            Hit::Discard => self.import_ask(Ask::Discard),
            Hit::Retry => {
                let known = w.tracking.is_some();
                if !self.tools.busy {
                    self.import_ask(if known { Ask::Status } else { Ask::Latest })
                }
            }
            Hit::Token | Hit::Name | Hit::Search | Hit::Day => {}
        }
    }
}
/// Whether Enter works this control itself; anywhere else it sends the form.
fn works(hit: Hit) -> bool {
    !matches!(
        hit,
        Hit::Token
            | Hit::Name
            | Hit::Search
            | Hit::Day
            | Hit::Channel(_)
            | Hit::Kept(_)
            | Hit::Threads
    )
}
fn picker_allows(picker: Option<&Picker>, day: clock::Date) -> bool {
    picker.is_some_and(|p| p.allowed(day))
}
