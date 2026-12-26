//! The people a name being typed may mean, over the field it is typed in:
//! the web's `MentionList` with `matchMentions`, and after them the bots that
//! answer their name. The keys stay in the field, and the pointer marks a row
//! without choosing it.
use super::*;
use crate::chat_ops::reads_history;
use stellarr_client::chat_ops::admin::Callable;
use stellarr_ui::motion::{Keyframes, Pose, STANDARD};
use stellarr_ui::text::{LineBox, centred_in};

/// `.mention-suggestions`: 6 px of room inside its edge, rows of 44 px and
/// at most 300 px of them in sight.
const ROW: i32 = 44;
/// The line that says that a bot reads the messages before a call: a row
/// with it is 55.75 px tall.
const READS: i32 = 14;
const LONG: i32 = 56;
const PAD: i32 = 6;
const HIGH: u32 = 300;
const WIDE: u32 = 390;
const MOST: usize = 8;
/// The bots have places of their own, or enough members would hide them all.
const MOST_BOTS: usize = 4;
/// What the web's scrollbar takes from the rows.
const BAR: u32 = 8;

/// `gifPanelIn`: up over 6 px while it fades in.
pub(crate) const RISE: Keyframes<Pose> = Keyframes::new(
    140,
    STANDARD,
    Pose::REST,
    &[(0., Pose::faded(0.).moved(0., 6.)), (1., Pose::REST)],
);

/// One row: a person, a bot, or a group with no id.
pub(super) struct Candidate {
    pub id: String,
    /// What is written after the "@".
    pub word: String,
    /// The person's or the bot's name, or what calling on the group does.
    pub name: String,
    pub bot: Option<Bot>,
}
/// What a bot's row says besides.
#[derive(Clone, Copy)]
pub(super) struct Bot {
    /// It reads the channel's recent messages once it is called.
    pub reads: bool,
    pub online: bool,
}

/// Groups whose word, in either language, starts with the query come first,
/// then usernames that start with it, then names that hold it.
pub(super) fn matching<'a>(
    members: impl Iterator<Item = &'a Member> + Clone,
    query: &str,
    groups: bool,
) -> Vec<Candidate> {
    let mut found = Vec::new();
    for (en, pl, name) in super::groups() {
        if groups && (en.starts_with(query) || pl.starts_with(query)) {
            let word = if language::current() == language::Locale::Pl {
                pl
            } else {
                en
            };
            found.push(Candidate {
                id: String::new(),
                word: word.into(),
                name: name.into(),
                bot: None,
            });
        }
    }
    let starts = |m: &&Member| m.key.starts_with(query);
    let holds = |m: &&Member| !m.key.starts_with(query) && m.display.contains(query);
    let people = members.clone().filter(starts).chain(members.filter(holds));
    found.extend(people.take(MOST - found.len()).map(|m| Candidate {
        id: m.id.clone(),
        word: m.username.clone(),
        name: m.name.clone(),
        bot: None,
    }));
    found
}

/// The bots whose id starts with the query or whose name holds it, those that
/// are not connected last. A word that already calls somebody calls no bot.
pub(super) fn bots(bots: &inline::Bots, members: &[Member], query: &str) -> Vec<Candidate> {
    let taken = |slug: &str| {
        let group = super::groups()
            .iter()
            .any(|(en, pl, _)| slug == *en || slug == *pl);
        group || members.iter().any(|m| m.key == slug)
    };
    let fits = |bot: &&Callable| {
        let named = bot.slug.starts_with(query) || bot.name.to_lowercase().contains(query);
        // A name has two characters at least.
        bot.mentions && named && bot.slug.len() > 1 && !taken(&bot.slug.to_lowercase())
    };
    let mut found: Vec<_> = bots.0.iter().filter(fits).collect();
    found.sort_by_key(|bot| (!bot.online, !bot.slug.starts_with(query)));
    let candidate = |bot: &Callable| Candidate {
        id: bot.installation_id.clone(),
        word: bot.slug.clone(),
        name: bot.name.clone(),
        bot: Some(Bot {
            reads: bot.reads_history,
            online: bot.online,
        }),
    };
    found.into_iter().take(MOST_BOTS).map(candidate).collect()
}

#[derive(Default)]
pub(super) struct People {
    pub found: Vec<Candidate>,
    pub selected: usize,
    pub pressed: Option<usize>,
    scroll: i32,
}
impl People {
    /// The list over the box `over` in a window `width` wide. A window too
    /// low for it keeps the list's top in sight, and its rows scroll.
    pub fn card(&self, over: Rect, width: u32) -> Rect {
        let bottom = over.y - 7;
        let high = (self.tall() as u32 + 2 * PAD as u32 + 2)
            .min(HIGH)
            .min((bottom - 4).max(ROW + 2 * PAD + 2) as u32);
        let wide = width.saturating_sub(40).min(WIDE);
        Rect::new(over.x + 1, bottom - high as i32, wide, high)
    }
    /// How far under the first row the `i`th one starts.
    fn top(&self, i: usize) -> i32 {
        self.found[..i].iter().map(Candidate::tall).sum()
    }
    /// How tall all the rows are.
    fn tall(&self) -> i32 {
        self.top(self.found.len())
    }
    /// How far the rows scroll in `card`.
    fn max(&self, card: Rect) -> i32 {
        (self.tall() + 2 * PAD - inside(card).height as i32).max(0)
    }
    fn row(&self, card: Rect, i: usize) -> Rect {
        let v = inside(card);
        let bar = if self.max(card) > 0 { BAR } else { 0 };
        Rect::new(
            v.x + PAD,
            v.y + PAD + self.top(i) - self.scroll,
            v.width.saturating_sub(2 * PAD as u32 + bar),
            self.found[i].tall() as u32,
        )
    }
    pub fn at(&self, card: Rect, (x, y): (i32, i32)) -> Option<usize> {
        inside(card)
            .contains(x, y)
            .then(|| (0..self.found.len()).find(|&i| self.row(card, i).contains(x, y)))
            .flatten()
    }
    /// Every row's words, and where it is while it is in sight.
    pub fn spoken(&self, card: Rect) -> Vec<(Option<Rect>, String)> {
        let row = |(i, one): (usize, &Candidate)| {
            let at = self.row(card, i).intersection(inside(card));
            let words = if one.id.is_empty() {
                format!("@{} {}", one.word, one.name)
            } else if let Some(bot) = one.bot {
                let tag = web!("integration.tag.bot");
                let word = format!("@{}", one.word);
                let away = (!bot.online).then_some(away());
                let reads = bot.reads.then_some(reads_history());
                let words = [Some(&*one.name), Some(tag), away, Some(&*word), reads];
                words.into_iter().flatten().collect::<Vec<_>>().join(", ")
            } else {
                format!("{} @{}", one.name, one.word)
            };
            (at, words)
        };
        self.found.iter().enumerate().map(row).collect()
    }
    pub fn scroll_by(&mut self, card: Rect, delta: i64) {
        let max = self.max(card);
        self.scroll = (i64::from(self.scroll).saturating_add(delta)).clamp(0, max.into()) as i32;
    }
    /// The next row or the one before, round the ends. The row chosen by the
    /// keys always comes into sight.
    pub fn step(&mut self, card: Rect, down: bool) {
        let n = self.found.len();
        self.selected = (self.selected + if down { 1 } else { n - 1 }) % n;
        let top = self.top(self.selected);
        let low = self.top(self.selected + 1) + 2 * PAD - inside(card).height as i32;
        self.scroll = self.scroll.min(top).max(low).clamp(0, self.max(card));
    }
    pub fn paint(
        &self,
        s: &mut Surface,
        tones: &crate::appearance::Tones,
        card: Rect,
        pointer: Option<(i32, i32)>,
    ) {
        let hover = pointer.and_then(|at| self.at(card, at));
        let pose = s.play("people.in", (), &RISE);
        s.group(pose, card, |s| {
            floating(s, tones, card);
            s.with_clip(inside(card), |s| {
                for (i, one) in self.found.iter().enumerate() {
                    let on = i == self.selected || hover == Some(i);
                    one.paint(s, self.row(card, i), on, tones.accent_soft);
                }
            });
            scroll_mark(
                s,
                inside(card),
                self.max(card) + inside(card).height as i32,
                self.scroll,
            );
        })
    }
}
/// `.mention-tag`: 10 px at a line of 12.5, 5 px of room at its sides.
const TAG: Face = Face::new(10, 600);

/// What a bot's row says while it is not connected.
fn away() -> &'static str {
    tr!("Niedostępny", "Unavailable", "Nicht verfügbar")
}

impl Candidate {
    fn tall(&self) -> i32 {
        if self.bot.is_some_and(|bot| bot.reads) {
            LONG
        } else {
            ROW
        }
    }
    /// `.mention-copy`: the name at 13/600 over the username at 11, both at
    /// a line height of 1.25. A group shows its word and what it does. A bot
    /// has its label, `.mention-tag`, one more while it is not connected and
    /// the line about what it reads.
    fn paint(&self, s: &mut Surface, r: Rect, on: bool, ground: Color) {
        if on {
            s.rounded(r, 10, OVER)
        }
        let face = Rect::new(r.x + 9, r.y + (r.height as i32 - 30) / 2, 30, 30);
        s.rounded(face, 15, ground);
        let x = face.x + 40;
        let space = (r.x + r.width as i32 - 9 - x).max(0) as u32;
        let ink = if on { INK } else { BODY };
        let (strong, small) = (Face::new(13, 600), Face::new(11, 400));
        let line = |s: &mut Surface, text: &str, (face, room): (Face, u32), y: i32, ink: Color| {
            let text = shell::ellipsize_face(text, face, room);
            face.draw(s, x, r.y + y, &text, ink);
            face.width(&text) as i32
        };
        let (over, under) = (7 + centred_in(13, 1625, 16), 23 + centred_in(11, 1375, 14));
        let mark: String = if self.id.is_empty() {
            "@".into()
        } else {
            let first: String = self.name.trim().chars().take(2).collect();
            first.to_uppercase()
        };
        let letters = Face::new(10, 700);
        let left = pen_amid(face, letters, &mark);
        letters.draw_run(s, left, LineBox::centred(10, face.y, 30), &mark, LILAC);
        let word = format!("@{}", self.word);
        if let Some(bot) = self.bot {
            // Three lines are taller than two by more than the row is.
            let up = i32::from(bot.reads);
            let mut tags = vec![web!("integration.tag.bot")];
            tags.extend((!bot.online).then_some(away()));
            let taken: u32 = tags.iter().map(|tag| TAG.width(tag) + 10 + 6).sum();
            let room = space.saturating_sub(taken);
            let mut at = x + line(s, &self.name, (strong, room), over - up, ink) + 6;
            for tag in tags {
                let r = Rect::new(at, r.y + 9 - up, TAG.width(tag) + 10, 12);
                s.rounded(r, 5, if on { PANEL } else { OVER });
                TAG.draw(s, at + 5, LineBox::centred(10, r.y, r.height), tag, DIM);
                at += r.width as i32 + 6;
            }
            line(s, &word, (small, space), under - up, DIM);
            if bot.reads {
                line(s, reads_history(), (small, space), under - up + READS, DIM);
            }
            return;
        }
        let (first, second) = if self.id.is_empty() {
            (&word, &self.name)
        } else {
            (&self.name, &word)
        };
        line(s, first, (strong, space), over, ink);
        line(s, second, (small, space), under, DIM);
    }
}

/// Where the pen of `text` stands, in 64ths of a pixel, for the text to be in
/// the middle of `r`: the browser does not round the room beside it.
pub(crate) fn pen_amid(r: Rect, face: Face, text: &str) -> i64 {
    64 * i64::from(r.x) + (64 * i64::from(r.width) - face.run_advance(text) as i64) / 2
}

/// A list's inside, in its edge of one pixel.
pub(crate) fn inside(card: Rect) -> Rect {
    Rect::new(
        card.x + 1,
        card.y + 1,
        card.width.saturating_sub(2),
        card.height.saturating_sub(2),
    )
}
/// The ground of what floats over the field: `--surface-raised` in a
/// `--line-subtle` edge, 14 px round, with the pop shadow.
pub(crate) fn floating(s: &mut Surface, tones: &crate::appearance::Tones, card: Rect) {
    s.shadow(card, 14, 4, 14, tones.elev_pop);
    s.rounded(card, 14, PANEL);
    s.border(card, 14, 1, tones.line_subtle);
}
/// The mark in the web's scrollbar for `high` pixels of rows in `view`: 3 px
/// wide and at most 48 long, in the middle of the thumb.
pub(crate) fn scroll_mark(s: &mut Surface, view: Rect, high: i32, scroll: i32) {
    let room = view.height as i32;
    if high <= room || room < 1 {
        return;
    }
    let thumb = shell::thumb_in(room, high).max(16).min(room);
    let (down, mark) = shell::mark_in(thumb);
    let top = view.y + (room - thumb) * scroll / (high - room) + down;
    s.fill(
        Rect::new(view.x + view.width as i32 - 5, top, 3, mark as u32),
        LINE,
    )
}
