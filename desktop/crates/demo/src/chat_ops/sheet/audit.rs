//! The server's audit log, the web's `AuditPane`: who changed what, newest
//! first, a card per day. A line says it in the reader's language and opens
//! to what changed. An older one, written before the server kept its parts,
//! stays the sentence it was written as.
use super::frame::{Frame, Paint};
use super::panes::{Block, Tone, button, hex};
use super::picks::Picked;
use super::piece::{Drawn, Piece, Said};
use super::roles::permission_name;
use super::*;
use crate::controls::{Place, State, select_height};
use crate::language::{Part, filled, parts};
use stellarr_client::chat_ops::admin::access::Change;
use stellarr_client::chat_ops::agenda::clock::{self, TimeZone, Timestamp};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{FAST, Pose};
use stellarr_ui::text::{Face, centred_in};

/// How many entries the server sends at a time.
pub(super) const PAGE: usize = 50;
/// The filters' slots among the picked values.
pub(super) const WHO: usize = 11;
pub(super) const WHAT: usize = 12;

/// What an action falls under, in the filter's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Server,
    Channels,
    Roles,
    Members,
    Moderation,
    Invites,
    Emoji,
    Soundboard,
    Integrations,
    Operator,
}
impl Kind {
    const ALL: [Self; 10] = [
        Self::Server,
        Self::Channels,
        Self::Roles,
        Self::Members,
        Self::Moderation,
        Self::Invites,
        Self::Emoji,
        Self::Soundboard,
        Self::Integrations,
        Self::Operator,
    ];
    /// An older line, without an action, falls under none.
    fn of(e: &Entry) -> Option<Self> {
        let action = e.action.as_deref()?;
        Some(match action.split('.').next()? {
            "operator" => Self::Operator,
            "member" if action == "member.role" => Self::Members,
            "member" | "voice" => Self::Moderation,
            "channel" | "section" => Self::Channels,
            "role" => Self::Roles,
            "invite" => Self::Invites,
            "emoji" => Self::Emoji,
            "sound" | "soundboard" => Self::Soundboard,
            "webhook" | "bot" => Self::Integrations,
            "server" => Self::Server,
            _ => return None,
        })
    }
    fn label(self) -> &'static str {
        match self {
            Self::Server => web!("srv.audit.kind.server"),
            Self::Channels => web!("srv.audit.kind.channels"),
            Self::Roles => web!("srv.audit.kind.roles"),
            Self::Members => web!("srv.audit.kind.members"),
            Self::Moderation => web!("srv.audit.kind.moderation"),
            Self::Invites => web!("srv.audit.kind.invites"),
            Self::Emoji => web!("srv.audit.kind.emoji"),
            Self::Soundboard => web!("srv.audit.kind.soundboard"),
            Self::Integrations => web!("srv.audit.kind.integrations"),
            Self::Operator => web!("srv.audit.kind.operator"),
        }
    }
}

/// What the reader narrowed the log to and opened. It goes with the pane.
#[derive(Default)]
pub(super) struct Log {
    who: Option<String>,
    what: Option<Kind>,
    open: Vec<String>,
    /// The last page asked for did not come.
    failed: bool,
}

impl Log {
    /// Why the last page asked for is not here.
    pub(super) fn refusal(&self) -> Option<&'static str> {
        self.failed.then(|| web!("srv.audit.olderFailed"))
    }
}
impl Sheet {
    /// Takes the newest page, read again. What was already read below it
    /// stays, unless more was done since than one page holds.
    pub(super) fn newest_entries(&mut self, mut page: Vec<Entry>) {
        let full = page.len() >= PAGE;
        let old = self.audit.take().unwrap_or_default();
        let known = page
            .last()
            .filter(|_| full)
            .and_then(|last| old.iter().position(|e| e.id == last.id));
        match known {
            Some(i) => page.extend(old.into_iter().skip(i + 1)),
            None => self.audit_more = full,
        }
        self.audit = Some(page);
    }
    /// Takes the page after the last entry shown.
    pub(super) fn older_entries(&mut self, page: Vec<Entry>) {
        self.audit_more = page.len() >= PAGE;
        self.audit.get_or_insert_default().extend(page);
    }
    pub(super) fn older_failed(&mut self) {
        self.log.failed = true;
    }
}

/// Today, yesterday or the date; nothing for a time that does not parse.
fn day_of(iso: &str, now: Timestamp, zone: &TimeZone) -> String {
    let Some(day) = clock::parse(iso).map(|at| clock::wall(at, zone).date) else {
        return String::new();
    };
    let today = clock::wall(now, zone).date;
    if day == today {
        web!("srv.audit.today").into()
    } else if day == clock::add_days(today, -1) {
        web!("srv.audit.yesterday").into()
    } else {
        clock::short_date(iso)
    }
}
/// "09:05", in the reader's zone.
fn time_of(iso: &str, zone: &TimeZone) -> String {
    clock::parse(iso).map_or_else(String::new, |at| {
        let wall = clock::wall(at, zone);
        format!("{:02}:{:02}", wall.hour, wall.minute)
    })
}
/// Where a name goes among others: letters with marks beside their plain
/// ones, so "Łukasz" does not end up after "Zofia".
fn order(name: &str) -> Vec<(char, char)> {
    name.to_lowercase()
        .chars()
        .map(|c| {
            let plain = match c {
                'ą' | 'ä' | 'á' | 'à' | 'â' => 'a',
                'ć' | 'ç' | 'č' => 'c',
                'ę' | 'é' | 'è' | 'ê' | 'ë' => 'e',
                'ł' => 'l',
                'ń' | 'ñ' => 'n',
                'ó' | 'ö' | 'ô' => 'o',
                'ś' | 'š' => 's',
                'ü' | 'ú' => 'u',
                'ź' | 'ż' | 'ž' => 'z',
                _ => c,
            };
            (plain, c)
        })
        .collect()
}

/// The sentence an action is said with; none for one this client does not
/// know, or an older line.
fn form(e: &Entry) -> Option<&'static str> {
    Some(match e.action.as_deref()? {
        "server.update" => web_form!("srv.audit.a.server.update"),
        "server.visibility" => {
            let to = e
                .changes
                .iter()
                .flatten()
                .next()
                .and_then(|c| c.to.as_deref());
            if to == Some("public") {
                web_form!("srv.audit.a.server.public")
            } else {
                web_form!("srv.audit.a.server.inviteOnly")
            }
        }
        "server.icon" => web_form!("srv.audit.a.server.icon"),
        "server.icon.remove" => web_form!("srv.audit.a.server.iconRemove"),
        "server.transfer" => web_form!("srv.audit.a.server.transfer"),
        "channel.create" => web_form!("srv.audit.a.channel.create"),
        "channel.update" => web_form!("srv.audit.a.channel.update"),
        "channel.delete" => web_form!("srv.audit.a.channel.delete"),
        "channel.move" => web_form!("srv.audit.a.channel.move"),
        "channel.reorder" => web_form!("srv.audit.a.channel.reorder"),
        "channel.permissions" => web_form!("srv.audit.a.channel.permissions"),
        "section.create" => web_form!("srv.audit.a.section.create"),
        "section.update" => web_form!("srv.audit.a.section.update"),
        "section.delete" => web_form!("srv.audit.a.section.delete"),
        "section.reorder" => web_form!("srv.audit.a.section.reorder"),
        "section.permissions" => web_form!("srv.audit.a.section.permissions"),
        "role.create" => web_form!("srv.audit.a.role.create"),
        "role.update" => web_form!("srv.audit.a.role.update"),
        "role.delete" => web_form!("srv.audit.a.role.delete"),
        "role.reorder" => web_form!("srv.audit.a.role.reorder"),
        "member.role" => web_form!("srv.audit.a.member.role"),
        "member.kick" => web_form!("srv.audit.a.member.kick"),
        "member.ban" => web_form!("srv.audit.a.member.ban"),
        "member.unban" => web_form!("srv.audit.a.member.unban"),
        "voice.disconnect" => web_form!("srv.audit.a.voice.disconnect"),
        "voice.move" => web_form!("srv.audit.a.voice.move"),
        "invite.create" => web_form!("srv.audit.a.invite.create"),
        "invite.revoke" => web_form!("srv.audit.a.invite.revoke"),
        "emoji.create" => web_form!("srv.audit.a.emoji.create"),
        "emoji.delete" => web_form!("srv.audit.a.emoji.delete"),
        "sound.create" => web_form!("srv.audit.a.sound.create"),
        "sound.update" => web_form!("srv.audit.a.sound.update"),
        "sound.delete" => web_form!("srv.audit.a.sound.delete"),
        "soundboard.settings" => web_form!("srv.audit.a.soundboard.settings"),
        "webhook.create" => web_form!("srv.audit.a.webhook.create"),
        "webhook.update" => web_form!("srv.audit.a.webhook.update"),
        "webhook.rotate" => web_form!("srv.audit.a.webhook.rotate"),
        "webhook.delete" => web_form!("srv.audit.a.webhook.delete"),
        "bot.install" => web_form!("srv.audit.a.bot.install"),
        "bot.channels" => web_form!("srv.audit.a.bot.channels"),
        "bot.accept" => web_form!("srv.audit.a.bot.accept"),
        "bot.operator" => web_form!("srv.audit.a.bot.operator"),
        "bot.uninstall" => web_form!("srv.audit.a.bot.uninstall"),
        _ => return None,
    })
}
fn field_label(field: &str) -> &str {
    match field {
        "name" => web!("srv.audit.f.name"),
        "description" => web!("srv.audit.f.description"),
        "visibility" => web!("srv.audit.f.visibility"),
        "color" => web!("srv.audit.f.color"),
        "permissions" => web!("srv.audit.f.permissions"),
        "allow" => web!("srv.audit.f.allow"),
        "deny" => web!("srv.audit.f.deny"),
        "role" => web!("srv.audit.f.role"),
        "section" => web!("srv.audit.f.section"),
        "reason" => web!("srv.audit.f.reason"),
        "topic" => web!("srv.audit.f.topic"),
        "slowMode" => web!("srv.audit.f.slowMode"),
        "hideAfter" => web!("srv.audit.f.hideAfter"),
        "userLimit" => web!("srv.audit.f.userLimit"),
        "kind" => web!("srv.audit.f.kind"),
        "channel" => web!("srv.audit.f.channel"),
        "holders" => web!("srv.audit.f.holders"),
        "everyoneCanPlay" => web!("srv.audit.f.everyoneCanPlay"),
        "rateLimited" => web!("srv.audit.f.rateLimited"),
        "glyph" => web!("srv.audit.f.glyph"),
        "trim" => web!("srv.audit.f.trim"),
        "channels" => web!("srv.audit.f.channels"),
        "version" => web!("srv.audit.f.version"),
        "operator" => web!("srv.audit.f.operator"),
        _ => field,
    }
}

/// A part of what a change says.
#[derive(Clone, Debug, PartialEq)]
enum Token {
    /// Words; the value from before is quieter.
    Text(String, bool),
    Arrow,
    /// A role as its pill, in the colour it had.
    Role(String, Option<Color>),
    /// A colour as a dot before its code.
    Swatch(Color, String, bool),
    /// A permission given or taken away.
    Chip(String, bool),
}
fn value(c: &Change, before: bool) -> Token {
    let (raw, color) = if before {
        (&c.from, &c.from_color)
    } else {
        (&c.to, &c.to_color)
    };
    let color = color.as_deref().and_then(hex);
    let text = |t: &str| Token::Text(t.into(), before);
    let Some(raw) = raw.as_deref() else {
        return text(if c.field == "section" {
            web!("srv.audit.v.noSection")
        } else {
            web!("srv.audit.v.empty")
        });
    };
    match (c.field.as_str(), raw) {
        ("role", _) => Token::Role(raw.into(), color),
        ("color", _) => match color.or_else(|| hex(raw)) {
            Some(color) => Token::Swatch(color, raw.into(), before),
            None => text(raw),
        },
        ("visibility", "public") => text(web!("srv.audit.v.public")),
        ("visibility", _) => text(web!("srv.audit.v.inviteOnly")),
        ("kind", "voice") => text(web!("channel.voice")),
        ("kind", _) => text(web!("channel.text")),
        ("everyoneCanPlay" | "rateLimited", "on") => text(web!("srv.audit.v.on")),
        ("everyoneCanPlay" | "rateLimited", _) => text(web!("srv.audit.v.off")),
        (_, "") => text(web!("srv.audit.v.empty")),
        _ => text(raw),
    }
}
fn told(c: &Change) -> Vec<Token> {
    if c.added.is_some() || c.removed.is_some() {
        let chips = |names: &Option<Vec<String>>, added: bool| -> Vec<Token> {
            let sign = if added { '+' } else { '−' };
            names
                .iter()
                .flatten()
                .map(|n| Token::Chip(format!("{sign} {}", permission_name(n)), added))
                .collect()
        };
        return [chips(&c.added, true), chips(&c.removed, false)].concat();
    }
    if c.field == "holders"
        && let Some(n) = c.to.as_deref().and_then(|n| n.parse::<u64>().ok())
    {
        let people = language::counted(
            n,
            ["osoba", "osoby", "osób"],
            ["person", "people"],
            ["Person", "Personen"],
        );
        let form = web_form!("srv.audit.v.holders");
        return vec![Token::Text(filled(form, &[("people", &people)]), false)];
    }
    if c.from.is_none() {
        return vec![value(c, false)];
    }
    vec![value(c, true), Token::Arrow, value(c, false)]
}
impl Token {
    fn words(&self) -> &str {
        match self {
            Self::Text(t, _) | Self::Role(t, _) | Self::Swatch(_, t, _) | Self::Chip(t, _) => t,
            Self::Arrow => web!("srv.audit.changedTo"),
        }
    }
    /// The size it takes where `room` is as wide as it may get.
    fn size(&self, room: u32) -> (u32, u32) {
        let lines = |indent: u32, t: &str| {
            let room = room.saturating_sub(indent).max(1);
            let n = VALUE.line_count(t, room);
            let w = if n > 1 { room } else { VALUE.width(t) };
            (indent + w, (208 * n + 5) / 10)
        };
        match self {
            Self::Text(t, _) => lines(0, t),
            Self::Swatch(_, t, _) => lines(18, t),
            Self::Arrow => (VALUE.width("→"), 21),
            Self::Role(t, _) => ((39 + LABEL.width(t)).min(200).min(room), 28),
            Self::Chip(t, _) => ((18 + LABEL.width(t)).min(room), 25),
        }
    }
}
/// `.ss-log-detail`: 13 px, its labels, pills and chips at 550.
const VALUE: Face = Face::regular(13);
const LABEL: Face = Face::new(13, 550);

/// One line of the log, before it is laid out.
struct Line {
    id: String,
    actor: Option<String>,
    /// The sentence, with who and to whom in bold.
    spans: Vec<(String, bool)>,
    plain: bool,
    meta: String,
    changes: Vec<(String, Vec<Token>)>,
    open: bool,
}
impl Line {
    fn of(e: &Entry, open: bool, zone: &TimeZone) -> Self {
        let actor = e.actor.as_ref().map(|a| a.display_name.as_str());
        let form = form(e);
        let spans = match form {
            None => vec![(e.summary.clone(), false)],
            Some(form) => {
                let target = e.target.as_ref().map_or_else(String::new, |t| {
                    let name = t.name.as_deref().unwrap_or("");
                    match t.kind.as_str() {
                        "channel" => format!("#{name}"),
                        "emoji" => format!(":{name}:"),
                        _ => name.into(),
                    }
                });
                parts(form)
                    .map(|part| match part {
                        Part::Words(words) => (words.to_owned(), false),
                        Part::Value("actor") => (
                            actor.unwrap_or(web!("srv.audit.unknownActor")).to_owned(),
                            true,
                        ),
                        Part::Value(_) => (target.clone(), true),
                    })
                    .collect()
            }
        };
        let changes: Vec<_> = e
            .changes
            .iter()
            .flatten()
            .map(|c| (field_label(&c.field).to_owned(), told(c)))
            .collect();
        let mut meta = vec![time_of(&e.at, zone)];
        if let Some(name) = actor.filter(|n| form.is_none() && !e.summary.starts_with(n)) {
            meta.push(name.into());
        }
        if !changes.is_empty() {
            let fields: Vec<_> = changes.iter().map(|c| c.0.as_str()).collect();
            meta.push(fields.join(", "));
        }
        Self {
            id: e.id.clone(),
            actor: e.actor.as_ref().map(|a| a.id.clone()),
            spans,
            plain: form.is_none(),
            meta: meta.join(" · "),
            changes,
            open,
        }
    }
}

/// Words in one face, from `x` in 1/64 px.
#[derive(Debug, PartialEq)]
struct Run {
    x: u64,
    text: String,
    bold: bool,
}
fn line_face(bold: bool) -> Face {
    if bold {
        Face::new(14, 600)
    } else {
        Face::regular(14)
    }
}
/// Breaks a sentence set in two weights into lines at most `room` wide, at
/// its spaces, or inside a word that is wider than a line by itself.
fn wrapped(spans: &[(String, bool)], room: u32) -> Vec<Vec<Run>> {
    let limit = u64::from(room.max(1)) * 64;
    let mut words: Vec<Vec<(&str, bool)>> = vec![vec![]];
    for (text, bold) in spans {
        for (i, word) in text.split([' ', '\n', '\t']).enumerate() {
            if i > 0 {
                words.push(vec![]);
            }
            if !word.is_empty() {
                words.last_mut().expect("a word").push((word, *bold));
            }
        }
    }
    let mut lines: Vec<Vec<Run>> = vec![vec![]];
    let mut pen = 0;
    for word in words.into_iter().filter(|w| !w.is_empty()) {
        let wide: u64 = word
            .iter()
            .map(|(t, bold)| line_face(*bold).run_advance(t))
            .sum();
        let mut gap = if pen == 0 {
            0
        } else {
            line_face(false).run_advance(" ")
        };
        if pen > 0 && pen + gap + wide > limit {
            lines.push(vec![]);
            (pen, gap) = (0, 0);
        }
        for (text, bold) in word {
            let face = line_face(bold);
            for (i, piece) in face.wrap(text, room.max(1)).enumerate() {
                if i > 0 {
                    lines.push(vec![]);
                    pen = 0;
                }
                let line = lines.last_mut().expect("a line");
                match line.last_mut().filter(|run| run.bold == bold) {
                    // One run keeps the spacing between its words.
                    Some(run) => {
                        if gap > 0 {
                            run.text.push(' ');
                        }
                        run.text.push_str(piece);
                        pen = run.x + face.run_advance(&run.text);
                    }
                    None => {
                        let x = pen + gap;
                        pen = x + face.run_advance(piece);
                        line.push(Run {
                            x,
                            text: piece.into(),
                            bold,
                        });
                    }
                }
                gap = 0;
            }
        }
    }
    lines
}

/// Lays tokens in rows `room` wide, 8 px apart and 6 px under each other,
/// each centred in its row. Returns their places and the height.
fn flow(tokens: Vec<Token>, room: u32) -> (Vec<(Rect, Token)>, u32) {
    let mut out: Vec<(Rect, Token)> = vec![];
    let (mut x, mut y, mut high, mut first) = (0, 0, 0, 0);
    let centre = |row: &mut [(Rect, Token)], high: u32| {
        for (r, _) in row {
            r.y += (high - r.height) as i32 / 2;
        }
    };
    for token in tokens {
        let (w, h) = token.size(room);
        if x > 0 && x + w > room {
            centre(&mut out[first..], high);
            first = out.len();
            y += high + 6;
            (x, high) = (0, 0);
        }
        out.push((Rect::new(x as i32, y as i32, w, h), token));
        x += w + 8;
        high = high.max(h);
    }
    centre(&mut out[first..], high);
    (out, y + high)
}

/// A line laid out: everything at its place on the pane.
struct Laid {
    line: Line,
    row: Rect,
    said: Vec<Vec<Run>>,
    copy: i32,
    copy_w: u32,
}
/// What an open line changed, field by field.
struct Detail {
    r: Rect,
    labels: Vec<(i32, i32, String)>,
    values: Vec<(Rect, Token)>,
}
impl Detail {
    fn of(changes: &[(String, Vec<Token>)], at: Rect, stacked: bool) -> Self {
        let left = at.x + 15;
        let inner = at.width.saturating_sub(30).max(1);
        let column = changes.iter().map(|c| LABEL.width(&c.0)).max().unwrap_or(0);
        let aside = if stacked { 0 } else { column + 20 };
        let room = inner.saturating_sub(aside).max(1);
        let mut y = at.y + 13;
        let (mut labels, mut values) = (vec![], vec![]);
        for (i, (label, tokens)) in changes.iter().enumerate() {
            if i > 0 {
                y += if stacked { 12 } else { 10 };
            }
            if stacked {
                labels.push((left, y, label.clone()));
                y += 21 + 4;
            }
            let (placed, high) = flow(tokens.clone(), room);
            let row = if stacked { high } else { high.max(21) };
            if !stacked {
                labels.push((left, y + (row as i32 - 21) / 2, label.clone()));
            }
            let (x, top) = (left + aside as i32, y + (row - high) as i32 / 2);
            values.extend(
                placed
                    .into_iter()
                    .map(|(r, t)| (Rect::new(r.x + x, r.y + top, r.width, r.height), t)),
            );
            y += row as i32;
        }
        Self {
            r: Rect::new(at.x, at.y, at.width, (y + 13 - at.y) as u32),
            labels,
            values,
        }
    }
}

impl Piece for Line {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        let opens = !self.changes.is_empty();
        // A 32 px face and 12 px, and the chevron's 16 px with as much.
        let copy_w = at.width.saturating_sub(44 + if opens { 28 } else { 0 });
        let said = wrapped(&self.spans, copy_w);
        let meta = META.line_count(&self.meta, copy_w.max(1));
        // Lines of 14 and 12 px at 1.45, 2 px apart.
        let copy = (203 * said.len() as u32 + 20 + 174 * meta + 5) / 10;
        let high = 24 + copy.max(33);
        let row = Rect::new(at.x - 10, at.y, at.width + 20, high);
        let detail = (self.open && opens).then(|| {
            let aside = if f.full { 0 } else { 44 };
            let at = Rect::new(
                at.x + aside,
                at.y + high as i32,
                at.width.saturating_sub(aside as u32),
                0,
            );
            Detail::of(&self.changes, at, f.full)
        });
        if opens {
            let act = Act::OpenEntry(self.id.clone());
            f.targets.push((row, Hit::Act(act), true));
        }
        f.paint.push(Paint::Own(
            row,
            Box::new(Laid {
                row,
                said,
                copy: at.x + 44,
                copy_w,
                line: *self,
            }),
        ));
        let Some(detail) = detail else { return high };
        let total = high + detail.r.height + 14;
        f.paint.push(Paint::Own(detail.r, Box::new(detail)));
        total
    }
}
/// `.sec-copy small`.
const META: Face = Face::regular(12);

impl Drawn for Laid {
    fn draw(&self, c: &ChatScene, s: &mut Surface, _: Rect, at: State) {
        let (line, row) = (&self.line, self.row);
        let opens = !line.changes.is_empty();
        // `--set-hover`: 5% of the text.
        let ink = c.appearance.colors[4];
        let wash = Color::rgba(ink.r, ink.g, ink.b, if at.hot && opens { 13 } else { 0 });
        let wash = s.ease("audit.row", &line.id, wash, FAST);
        s.rounded(row, 10, wash);
        if at.focus {
            // Inside the row, which fills its card.
            s.border(row, 10, 2, BRAND);
        }
        let top = row.y + 12;
        let face = Rect::new(row.x + 10, top + 1, 32, 32);
        match &line.actor {
            Some(id) => crate::view::avatar(c, s, face.x, face.y, 32, id, None),
            None => s.rounded(face, 16, OVER),
        }
        for (i, runs) in self.said.iter().enumerate() {
            let y = top + (203 * i as i32 + 5) / 10 + centred_in(14, 14 * 145, 20);
            for run in runs {
                let ink = if run.bold || line.plain { INK } else { BODY };
                let x = (i64::from(self.copy) << 6) + run.x as i64;
                line_face(run.bold).draw_run(s, x, y, &run.text, ink);
            }
        }
        let under = top + (203 * self.said.len() as i32 + 25) / 10;
        for (i, text) in META.wrap(&line.meta, self.copy_w.max(1)).enumerate() {
            let y = under + (174 * i as i32 + 5) / 10 + centred_in(12, 12 * 145, 17);
            META.draw(s, self.copy, y, text, DIM);
        }
        if opens {
            let turn = if line.open { 180. } else { 0. };
            let turn = s.ease("audit.chevron", &line.id, turn, FAST);
            let r = Rect::new(row.x + row.width as i32 - 26, top + 7, 16, 16);
            s.group(Pose::REST.turned(turn), r, |s| {
                icon(s, "caret", r.x, r.y, 16, DIM)
            });
        }
    }
    fn said(&self) -> Said {
        let line = &self.line;
        let sentence: String = line.spans.iter().map(|s| s.0.as_str()).collect();
        let shown = line.changes.iter().filter(|_| line.open);
        let detail: Vec<_> = shown
            .map(|(label, tokens)| {
                let words: Vec<_> = tokens.iter().map(Token::words).collect();
                format!("{label}: {}", words.join(" "))
            })
            .collect();
        Said {
            name: format!("{sentence}, {}", line.meta.replace(" · ", ", ")),
            open: Some(line.open),
            detail: detail.join(". "),
        }
    }
}
impl Drawn for Detail {
    fn draw(&self, c: &ChatScene, s: &mut Surface, _: Rect, _: State) {
        let tones = &c.appearance.tones;
        s.rounded(self.r, 10, CANVAS);
        s.border(self.r, 10, 1, tones.line_subtle);
        let lead = centred_in(13, 13 * 160, 21);
        for (x, y, label) in &self.labels {
            LABEL.draw(s, *x, y + lead, label, DIM);
        }
        for (r, token) in &self.values {
            let words = |s: &mut Surface, indent: u32, text: &str, quiet: bool| {
                let room = r.width.saturating_sub(indent).max(1);
                for (i, text) in VALUE.wrap(text, room).enumerate() {
                    let y = r.y + (208 * i as i32 + 5) / 10 + lead;
                    let ink = if quiet { BODY } else { INK };
                    VALUE.draw(s, r.x + indent as i32, y, text, ink);
                }
            };
            match token {
                Token::Text(text, before) => words(s, 0, text, *before),
                Token::Arrow => VALUE.draw(s, r.x, r.y + lead, "→", DIM),
                Token::Swatch(color, text, before) => {
                    let y = r.y + (r.height as i32 - 12) / 2;
                    s.rounded(Rect::new(r.x, y, 12, 12), 6, *color);
                    words(s, 18, text, *before);
                }
                Token::Chip(text, added) => {
                    s.rounded(*r, r.height / 2, OVER);
                    let ink = if *added { LILAC } else { RED };
                    let text = crate::shell::ellipsize_face(text, LABEL, r.width - 18);
                    LABEL.draw(s, r.x + 9, r.y + 2 + lead, &text, ink);
                }
                Token::Role(name, color) => {
                    s.rounded(*r, r.height / 2, OVER);
                    s.border(*r, r.height / 2, 1, tones.line_subtle);
                    icon(s, "shield", r.x + 9, r.y + 7, 14, color.unwrap_or(DIM));
                    let room = r.width.saturating_sub(39);
                    let name = crate::shell::ellipsize_face(name, LABEL, room);
                    let y = r.y + centred_in(13, 13 * 160, r.height);
                    LABEL.draw(s, r.x + 29, y, &name, INK);
                }
            }
        }
    }
}

/// `.ss-log-filters`: the menus over the log, by slot and what they stand
/// on.
struct Filters {
    fields: [(usize, String); 2],
    window: u32,
}
impl Piece for Filters {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        let high = select_height(self.window);
        let half = at.width.saturating_sub(10) / 2;
        let (mut x, mut y) = (at.x, at.y);
        for (slot, label) in self.fields {
            // As wide as its words between 190 and 260 px, or on a phone as
            // wide as they go, two in a row while each has 140 px.
            let w = if !f.full {
                (Face::new(14, 500).width(&label) + 52).clamp(190, 260)
            } else if half >= 140 {
                half
            } else {
                at.width
            };
            if x > at.x && x + w as i32 > at.x + at.width as i32 {
                x = at.x;
                y += high as i32 + 10;
            }
            let r = Rect::new(x, y, w, high);
            f.paint.push(Paint::Choice(r, label));
            f.targets.push((r, Hit::Act(Act::Pick(slot)), true));
            x += w as i32 + 10;
        }
        (y - at.y) as u32 + high + 22
    }
}

/// `.ss-log-end`: the way to older entries, or that there are none.
struct End {
    more: bool,
    waiting: bool,
}
impl Piece for End {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        let middle = |w: u32| at.x + (at.width.saturating_sub(w) / 2) as i32;
        if self.more {
            let b = button(web!("srv.audit.older"), Act::Older, Tone::Plain).off(self.waiting);
            let w = Place::Sheet.width(&b.control());
            let r = Rect::new(middle(w), at.y + 2, w, Place::Sheet.height(&b.control()));
            f.targets.push((r, Hit::Act(b.act.clone()), true));
            f.paint.push(Paint::Button(r, b));
            return 44;
        }
        let text = web!("srv.audit.end");
        let w = VALUE.width(text).min(at.width);
        let r = Rect::new(middle(w), at.y + 2, w, 21);
        f.paint.push(Paint::Faced(r, text.into(), VALUE, 21, DIM));
        31
    }
}

impl ChatScene {
    pub(super) fn audit_pane(&self, b: &mut Vec<Block>) {
        let s = &self.sheet;
        let Some(rows) = &s.audit else {
            return s.unread(web!("srv.nav.audit"), b);
        };
        if rows.is_empty() {
            b.push(Block::Section(web!("srv.nav.audit").into()));
            return b.push(Block::Note(web!("srv.audit.empty").into()));
        }
        let picked = |slot: usize| {
            self.audit_options(slot)
                .into_iter()
                .find(|o| o.on)
                .map_or_else(String::new, |o| o.label)
        };
        b.push(Block::Loose(Box::new(Filters {
            fields: [(WHO, picked(WHO)), (WHAT, picked(WHAT))],
            window: self.geometry.w,
        })));
        let log = &s.log;
        let (now, zone) = (Timestamp::now(), clock::zone());
        let mut shown = rows
            .iter()
            .filter(|e| log.who.is_none() || e.actor.as_ref().map(|a| &a.id) == log.who.as_ref())
            .filter(|e| log.what.is_none() || Kind::of(e) == log.what)
            .peekable();
        if shown.peek().is_none() {
            b.push(Block::Section(web!("srv.nav.audit").into()));
            b.push(Block::Note(web!("srv.audit.none").into()));
            let clear = button(web!("srv.audit.clear"), Act::ClearFilters, Tone::Plain);
            return b.push(Block::Foot(String::new(), vec![clear]));
        }
        let mut day = None;
        for e in shown {
            let label = day_of(&e.at, now, &zone);
            if day.as_ref() != Some(&label) {
                b.push(Block::Section(label.clone()));
                day = Some(label);
            }
            let open = log.open.contains(&e.id);
            b.push(Block::Own(Box::new(Line::of(e, open, &zone))));
        }
        b.push(Block::Loose(Box::new(End {
            more: s.audit_more,
            waiting: s.waiting(Wait::Older),
        })));
        if let Some(why) = log.refusal() {
            b.push(Block::Alert(why.into()));
        }
    }
    /// What a filter offers: everyone who did something, by name, or the
    /// kinds that occur, under the choice of all of them.
    pub(super) fn audit_options(&self, slot: usize) -> Vec<Picked> {
        let log = &self.sheet.log;
        let rows = self.sheet.audit.iter().flatten();
        let mut out = vec![];
        if slot == WHO {
            let mut people: Vec<(&str, &str)> = vec![];
            for a in rows.filter_map(|e| e.actor.as_ref()) {
                if !people.iter().any(|p| p.0 == a.id) {
                    people.push((&a.id, &a.display_name));
                }
            }
            people.sort_by_cached_key(|p| order(p.1));
            out.push(Picked {
                on: log.who.is_none(),
                label: web!("srv.audit.everyone").into(),
                value: String::new(),
            });
            out.extend(people.into_iter().map(|(id, name)| Picked {
                on: log.who.as_deref() == Some(id),
                label: name.into(),
                value: id.into(),
            }));
            return out;
        }
        let kinds: Vec<_> = rows.filter_map(Kind::of).collect();
        out.push(Picked {
            on: log.what.is_none(),
            label: web!("srv.audit.all").into(),
            value: String::new(),
        });
        for (i, kind) in Kind::ALL.into_iter().enumerate() {
            if kinds.contains(&kind) {
                out.push(Picked {
                    on: log.what == Some(kind),
                    label: kind.label().into(),
                    value: i.to_string(),
                });
            }
        }
        out
    }
    pub(super) fn audit_picked(&mut self, slot: usize, value: &str) {
        let log = &mut self.sheet.log;
        if slot == WHO {
            log.who = (!value.is_empty()).then(|| value.to_owned());
        } else {
            log.what = value
                .parse()
                .ok()
                .and_then(|i: usize| Kind::ALL.get(i).copied());
        }
    }
    pub(super) fn audit_acts(&mut self, act: Act) {
        match act {
            Act::OpenEntry(id) => {
                let open = &mut self.sheet.log.open;
                match open.iter().position(|o| *o == id) {
                    Some(i) => {
                        open.remove(i);
                    }
                    None => open.push(id),
                }
            }
            Act::ClearFilters => {
                let log = &mut self.sheet.log;
                (log.who, log.what) = (None, None);
            }
            Act::Older if !self.sheet.waiting(Wait::Older) => {
                let last = self.sheet.audit.as_ref().and_then(|r| r.last());
                let Some(before) = last.map(|e| e.at.clone()) else {
                    return;
                };
                self.sheet.log.failed = false;
                self.sheet_send(
                    Wait::Older,
                    Op::Admin(Request::Access(Access::Audit(Some(before)))),
                )
            }
            _ => {}
        }
    }
    /// Reads the newest page again as the pane opens: what was done since
    /// the sheet opened, here or elsewhere, belongs in it.
    pub(super) fn refresh_audit(&mut self) {
        let wait = Wait::List(Pane::Audit);
        let s = &self.sheet;
        if s.audit.is_some() && !s.waiting(Wait::Load) && !s.waiting(wait) {
            self.sheet_send(wait, Op::Admin(Request::Access(Access::Audit(None))));
        }
    }
}

#[cfg(test)]
mod tests;
