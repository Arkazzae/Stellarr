//! The picker: a sheet with the categories on the left and the cards on the
//! right, as the web client lays it out; on a phone-sized window the
//! categories are a row over one card to a row.
use super::*;
use stellarr_ui::text::line_count;

mod access;

/// The picker's own order of categories, the rest go under "other".
const CATEGORIES: [&str; 6] = ["games", "party", "drawing", "media", "quiz", "tools"];
/// A search field from this many activities.
const SEARCH_FROM: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Target {
    Close,
    Search,
    Group(usize),
    Retry,
    Join,
    /// Close your own activity running in the background.
    Stop,
    /// Back to your own activity.
    Show,
    Card(usize),
    Solo(usize),
    Clear,
}

pub(super) struct Failure {
    pub(super) reason: &'static str,
    pub(super) count: u32,
    /// None until the next tick schedules the retry.
    pub(super) retry_at: Option<u64>,
}
/// 3, 6, 12, 24 and then 30 seconds.
pub(super) fn retry_delay(count: u32) -> u64 {
    (3000u64 << count.saturating_sub(1).min(4)).min(30_000)
}

pub(super) struct Picker {
    pub(super) place: String,
    pub(super) channel: String,
    pub(super) library: Option<Library>,
    pub(super) failure: Option<Failure>,
    pub(super) loading: bool,
    /// When to ask for the list without being asked.
    pub(super) due: Option<u64>,
    /// Why the server refused a card a moment ago, by install.
    pub(super) refused: Vec<(String, &'static str)>,
    pub(super) query: Draft,
    preedit: String,
    pub(super) group: usize,
    pub(super) scroll: u32,
    /// How far the row of categories is moved sideways on a narrow screen.
    pub(super) shift: u32,
    pub(super) focus: Option<Target>,
    pressed: Option<Target>,
    /// Opened by the host to swap the channel's activity for another.
    pub(super) change: bool,
    /// The question before a swap, over the picker.
    pub(super) swap: Option<swap::Swap>,
}
impl Picker {
    pub(super) fn new(place: String, channel: String) -> Self {
        Self {
            place,
            channel,
            library: None,
            failure: None,
            loading: true,
            due: None,
            refused: vec![],
            query: Draft::default(),
            preedit: String::new(),
            group: 0,
            scroll: 0,
            shift: 0,
            focus: None,
            pressed: None,
            change: false,
            swap: None,
        }
    }
    pub(super) fn voice(&self) -> bool {
        self.place != PERSONAL
    }
    pub(super) fn listed(&mut self, library: Library) {
        self.library = Some(library);
        self.failure = None;
        self.loading = false;
        self.group = self.group.min(self.tabs().len().saturating_sub(1));
    }
    pub(super) fn failed(&mut self, reason: &'static str) {
        self.loading = false;
        let count = self.failure.as_ref().map_or(0, |f| f.count) + 1;
        self.failure = Some(Failure {
            reason,
            count,
            retry_at: None,
        });
    }
    pub(super) fn refuse(&mut self, install: String, reason: &'static str) {
        self.refused.retain(|(i, _)| *i != install);
        self.refused.push((install, reason));
    }
    pub(super) fn entries(&self) -> &[Entry] {
        self.library.as_ref().map_or(&[], |l| &l.activities)
    }
    /// "all", the categories present in order, and "other" for the unsorted.
    pub(super) fn tabs(&self) -> Vec<&'static str> {
        let e = self.entries();
        let has = |c: &str| {
            e.iter().any(|e| {
                e.categories
                    .as_ref()
                    .is_some_and(|k| k.iter().any(|k| k == c))
            })
        };
        let groups: Vec<_> = CATEGORIES.into_iter().filter(|c| has(c)).collect();
        if groups.is_empty() {
            return vec![];
        }
        let unsorted = e
            .iter()
            .any(|e| e.categories.as_ref().is_none_or(Vec::is_empty));
        let mut tabs = vec!["all"];
        tabs.extend(groups);
        if unsorted {
            tabs.push("other")
        }
        tabs
    }
    fn current(&self) -> &'static str {
        self.tabs().get(self.group).copied().unwrap_or("all")
    }
    fn in_group(e: &Entry, group: &str) -> bool {
        let c = e.categories.as_deref().unwrap_or_default();
        match group {
            "all" => true,
            "other" => c.is_empty(),
            g => c.iter().any(|k| k == g),
        }
    }
    /// The cards shown, as indices into the library.
    pub(super) fn shown(&self) -> Vec<usize> {
        let needle = self.query.body.trim().to_lowercase();
        let group = self.current();
        self.entries()
            .iter()
            .enumerate()
            .filter(|(_, e)| Self::in_group(e, group))
            .filter(|(_, e)| {
                needle.is_empty()
                    || format!(
                        "{} {} {}",
                        e.name,
                        e.summary(),
                        e.author.as_ref().map_or("", |a| a.name.as_str())
                    )
                    .to_lowercase()
                    .contains(&needle)
            })
            .map(|(i, _)| i)
            .collect()
    }
    fn refusal(&self, install: &str) -> Option<&'static str> {
        self.refused
            .iter()
            .find(|(i, _)| i == install)
            .map(|(_, r)| *r)
    }
}

fn group_name(key: &str) -> &'static str {
    match key {
        "all" => web!("activities.category.all"),
        "games" => web!("activities.category.games"),
        "party" => web!("activities.category.party"),
        "drawing" => web!("activities.category.drawing"),
        "media" => web!("activities.category.media"),
        "quiz" => web!("activities.category.quiz"),
        "tools" => web!("activities.category.tools"),
        _ => web!("activities.category.other"),
    }
}
/// How many it takes and holds, from `minPlayers` and `seats`.
pub(super) fn players(min: Option<usize>, max: Option<usize>) -> String {
    use language::Locale::*;
    let pl_one = |n: usize| n == 1;
    match (min, max) {
        (Some(a), Some(b)) if a == b => language::counted(
            b as u64,
            ["gracz", "gracze", "graczy"],
            ["player", "players"],
            ["Spieler", "Spieler"],
        ),
        (Some(a), Some(b)) => tr_fmt!("{}–{} graczy", "{}–{} players", "{}–{} Spieler", a, b),
        (None, Some(b)) => match language::current() {
            Pl => format!("Do {b} {}", if pl_one(b) { "gracza" } else { "graczy" }),
            En => format!("Up to {b} {}", if b == 1 { "player" } else { "players" }),
            De => format!("Bis zu {b} Spieler"),
        },
        (Some(a), None) => match language::current() {
            Pl => format!("Od {a} {}", if pl_one(a) { "gracza" } else { "graczy" }),
            En => format!("{a}+ players"),
            De => format!("Ab {a} Spieler"),
        },
        (None, None) => web!("activities.players.any").into(),
    }
}
fn voice_only(names: &[String]) -> String {
    let n = names.len();
    let list = listed(names);
    match language::current() {
        language::Locale::Pl if n == 1 => format!("{list} działa tylko na kanale głosowym."),
        language::Locale::Pl => format!("{list} działają tylko na kanale głosowym."),
        language::Locale::En if n == 1 => format!("{list} only works in a voice channel."),
        language::Locale::En => format!("{list} only work in a voice channel."),
        language::Locale::De if n == 1 => format!("{list} arbeitet nur in einem Sprachkanal."),
        language::Locale::De => format!("{list} arbeiten nur in einem Sprachkanal."),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pill {
    Launching,
    Live,
    Players,
    Solo,
}
/// One card's parts, in screen coordinates.
struct Card {
    index: usize,
    rect: Rect,
    art: Rect,
    description: Vec<String>,
    pills: Vec<(Pill, Rect)>,
    /// Where the category's word starts, after the pills.
    category: Option<(i32, i32, &'static str)>,
    unsupported: Option<(i32, &'static str)>,
    reason: Option<(i32, Vec<String>)>,
}
pub(super) struct Top {
    rect: Rect,
    caption: Option<&'static str>,
    install: String,
    name: String,
    detail: String,
    buttons: Vec<(Target, Rect, &'static str, bool)>,
    /// "Full" or why joining cannot work here.
    note: Option<String>,
}
pub(super) struct Layout {
    small: bool,
    sheet: Rect,
    nav: Rect,
    close: Rect,
    search: Option<Rect>,
    groups: Vec<(usize, Rect)>,
    /// The row the categories scroll in on a narrow screen, and how far
    /// it can move.
    pub(super) strip: Option<(Rect, u32)>,
    title: (i32, i32),
    hint: Vec<String>,
    hint_y: i32,
    pub(super) body: Rect,
    banner: Option<(Rect, Rect)>,
    top: Option<Top>,
    cards: Vec<Card>,
    skeleton: Vec<Rect>,
    empty: Option<Rect>,
    nomatch: Option<(Rect, Rect)>,
    note: Option<(Rect, Vec<String>)>,
    height: u32,
}
impl Layout {
    /// Each card with where its category word ends.
    #[cfg(test)]
    pub(super) fn category_ends(&self) -> Vec<(Rect, i32)> {
        let cards = self.cards.iter();
        let ends = cards.filter_map(|c| {
            c.category
                .map(|(x, _, w)| (c.rect, x + width(w, 12) as i32))
        });
        ends.collect()
    }
    pub(super) fn max_scroll(&self) -> u32 {
        self.height.saturating_sub(self.body.height)
    }
    /// Targets in reading order, with their boxes.
    pub(super) fn targets(&self) -> Vec<(Target, Rect)> {
        let mut out = vec![];
        if let Some(r) = self.search {
            out.push((Target::Search, r))
        }
        out.extend(self.groups.iter().map(|(i, r)| (Target::Group(*i), *r)));
        out.push((Target::Close, self.close));
        if let Some((_, b)) = self.banner {
            out.push((Target::Retry, b))
        }
        if let Some(t) = &self.top {
            out.extend(t.buttons.iter().map(|(t, r, ..)| (*t, *r)))
        }
        if let Some((_, b)) = self.nomatch {
            out.push((Target::Clear, b))
        }
        for c in &self.cards {
            out.push((Target::Card(c.index), c.rect));
            if let Some((_, r)) = c.pills.iter().find(|(p, _)| *p == Pill::Solo) {
                out.push((Target::Solo(c.index), *r))
            }
        }
        out
    }
    fn hit(&self, (x, y): (i32, i32)) -> Option<Target> {
        let scrolled = |t: &Target| {
            matches!(
                t,
                Target::Retry
                    | Target::Join
                    | Target::Stop
                    | Target::Show
                    | Target::Card(_)
                    | Target::Solo(_)
                    | Target::Clear
            )
        };
        if !self.sheet.contains(x, y) {
            return Some(Target::Close);
        }
        let shown = |t: &Target| match t {
            Target::Group(_) => self.strip.is_none_or(|(r, _)| r.contains(x, y)),
            t => !scrolled(t) || self.body.contains(x, y),
        };
        // The Solo pill lies over its card.
        self.targets()
            .into_iter()
            .rev()
            .find(|(t, r)| r.contains(x, y) && shown(t))
            .map(|(t, _)| t)
    }
}

impl ChatScene {
    pub(super) fn picker_layout(&self) -> Layout {
        let g = &self.geometry;
        let a = &self.activity;
        let p = a.picker.as_ref().unwrap();
        let small = g.w < 768;
        let sheet = if small {
            Rect::new(0, 0, g.w, g.h)
        } else {
            let w = 1120.min(g.w.saturating_sub(48));
            let h = 800.min(g.h.saturating_sub(48));
            Rect::new(
                (g.w.saturating_sub(w) / 2) as i32,
                (g.h.saturating_sub(h) / 2) as i32,
                w,
                h,
            )
        };
        let entries = p.entries();
        let tabs = p.tabs();
        let mut groups = vec![];
        let mut search = None;
        let mut strip = None;
        let nav;
        let close;
        let title;
        let main_x;
        let main_w;
        let mut y;
        if small {
            close = Rect::new(sheet.x + sheet.width as i32 - 44, sheet.y + 12, 32, 32);
            title = (sheet.x + 22, sheet.y + 16);
            y = sheet.y + 16 + 21 + 2 + 17 + 14;
            if entries.len() >= SEARCH_FROM {
                search = Some(Rect::new(
                    sheet.x + 14,
                    y,
                    sheet.width.saturating_sub(28),
                    36,
                ));
                y += 40;
            }
            // One row of tabs, moved sideways when it does not fit.
            let mut x = 0;
            for (i, key) in tabs.iter().enumerate() {
                let count = entries.iter().filter(|e| Picker::in_group(e, key)).count();
                let w = 24 + width(group_name(key), 14) + 8 + width(&count.to_string(), 12);
                groups.push((i, Rect::new(x, y, w, 40)));
                x += w as i32 + 2;
            }
            if !tabs.is_empty() {
                let row = Rect::new(sheet.x, y, sheet.width, 40);
                let room = sheet.width.saturating_sub(24);
                let most = (x - 2).max(0) as u32;
                let most = most.saturating_sub(room);
                let shift = p.shift.min(most) as i32;
                for (_, r) in &mut groups {
                    r.x += sheet.x + 12 - shift;
                }
                strip = Some((row, most));
                y += 40;
            }
            y += 8;
            nav = Rect::new(sheet.x, sheet.y, sheet.width, (y - sheet.y) as u32);
            main_x = sheet.x;
            main_w = sheet.width;
        } else {
            nav = Rect::new(sheet.x, sheet.y, 252, sheet.height);
            main_x = sheet.x + 252;
            main_w = sheet.width.saturating_sub(252);
            close = Rect::new(main_x + main_w as i32 - 50, sheet.y + 18, 32, 32);
            title = (nav.x + 22, sheet.y + 24);
            let mut ny = sheet.y + 24 + 21 + 2 + 17 + 14;
            if entries.len() >= SEARCH_FROM {
                search = Some(Rect::new(nav.x + 14, ny, 224, 36));
                ny += 40;
            }
            if !tabs.is_empty() {
                ny += 12 + 16 + 8;
            }
            for i in 0..tabs.len() {
                groups.push((i, Rect::new(nav.x + 12, ny, 228, 36)));
                ny += 38;
            }
            y = sheet.y;
        }
        // The main column's head.
        let pad = if small { 16 } else { 32 };
        let head = if small { y + 16 } else { y + 28 };
        let hint_text = if p.voice() {
            web!("activities.hintVoice")
        } else {
            web!("activities.hintSolo")
        };
        let hint: Vec<String> = wrap(hint_text, 13, main_w.saturating_sub(pad as u32 * 2 + 32))
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect();
        let hint_y = head + 25 + 4;
        let body_top = hint_y + hint.len() as i32 * 19 + if small { 14 } else { 20 };
        let body = Rect::new(
            main_x,
            body_top,
            main_w,
            (sheet.y + sheet.height as i32 - body_top - if small { 20 } else { 28 }).max(0) as u32,
        );
        let x = main_x + pad;
        let cw = main_w.saturating_sub(pad as u32 * 2);
        let gap = 16;
        let top_of = |offset: i32| body.y + offset - p.scroll as i32;
        let mut offset = 0;
        let add = |offset: &mut i32, h: u32| {
            let at = *offset;
            *offset += h as i32 + gap;
            at
        };
        // A list that does not come: what happened and when it tries again.
        let banner = p.failure.as_ref().map(|_| {
            let r = Rect::new(x, top_of(add(&mut offset, 62)), cw, 62);
            let label = web!("activities.retryNow");
            let bw = width(label, 13) + 24;
            (
                r,
                Rect::new(r.x + r.width as i32 - 12 - bw as i32, r.y + 15, bw, 32),
            )
        });
        let top = self.top_row(p, x, cw, small).map(|mut t| {
            let h = t.rect.height;
            let at = top_of(add(&mut offset, h));
            let dy = at - t.rect.y;
            t.rect.y += dy;
            for (_, r, ..) in &mut t.buttons {
                r.y += dy
            }
            t
        });
        let mut cards = vec![];
        let mut skeleton = vec![];
        let mut empty = None;
        let mut nomatch = None;
        if p.library.is_none() && p.failure.is_none() {
            let cols = if small {
                1
            } else {
                ((cw + gap as u32) / 236).clamp(1, 3)
            };
            let w = (cw + gap as u32) / cols - gap as u32;
            let h = w * 9 / 16 + 64;
            let at = add(&mut offset, h);
            for i in 0..cols {
                skeleton.push(Rect::new(
                    x + (i * (w + gap as u32)) as i32,
                    top_of(at),
                    w,
                    h,
                ))
            }
        } else if p.library.is_some() && entries.is_empty() {
            let h = 200;
            empty = Some(Rect::new(x, top_of(add(&mut offset, h)), cw, h));
        } else if p.library.is_some() {
            let shown = p.shown();
            if shown.is_empty() {
                let r = Rect::new(x, top_of(add(&mut offset, 120)), cw, 120);
                let label = web!("activities.clearSearch");
                let bw = width(label, 13) + 24;
                nomatch = Some((
                    r,
                    Rect::new(r.x + (cw.saturating_sub(bw) / 2) as i32, r.y + 76, bw, 32),
                ));
            } else {
                let gap = if small { 12 } else { 16 };
                let cols = if small {
                    1
                } else {
                    ((cw + gap) / (220 + gap)).max(1)
                };
                let w = (cw + gap) / cols - gap;
                for row in shown.chunks(cols as usize) {
                    let parts: Vec<_> = row
                        .iter()
                        .map(|&i| self.card_extent(p, &entries[i], w))
                        .collect();
                    let h = parts.iter().map(|(h, ..)| *h).max().unwrap_or(0);
                    let at = offset;
                    offset += h as i32 + gap as i32;
                    for (column, (&i, _)) in row.iter().zip(&parts).enumerate() {
                        let rect =
                            Rect::new(x + column as i32 * (w + gap) as i32, top_of(at), w, h);
                        cards.push(self.card(p, i, rect));
                    }
                }
                offset += 16 - gap as i32;
            }
        }
        let note = p
            .library
            .as_ref()
            .filter(|l| !p.voice() && !l.voice_only.is_empty())
            .map(|l| {
                let lines: Vec<String> = wrap(&voice_only(&l.voice_only), 12, cw)
                    .filter(|l| !l.is_empty())
                    .map(str::to_owned)
                    .collect();
                let h = lines.len() as u32 * 17;
                (Rect::new(x, top_of(add(&mut offset, h)), cw, h), lines)
            });
        Layout {
            small,
            sheet,
            nav,
            close,
            search,
            groups,
            strip,
            title,
            hint,
            hint_y,
            body,
            banner,
            top,
            cards,
            skeleton,
            empty,
            nomatch,
            note,
            height: (offset - gap).max(0) as u32,
        }
    }
    /// The row over the cards: what runs on the channel to join, or your
    /// own activity in the background.
    fn top_row(&self, p: &Picker, x: i32, cw: u32, small: bool) -> Option<Top> {
        let a = &self.activity;
        let button = |t: Target, label: &'static str, primary: bool| {
            (
                t,
                Rect::new(0, 0, width(label, 13) + 24, 32),
                label,
                primary,
            )
        };
        let here = a.session.as_ref().filter(|s| s.place == p.place);
        let (caption, install, name, detail, buttons, note) =
            if let Some(s) = here.filter(|_| p.change) {
                // The host came to swap what runs here: it stays one click away.
                let others = self.others_inside(p);
                (
                    Some(web!("activities.runningHere")),
                    s.handle.install.clone(),
                    s.handle.title.clone(),
                    if others.is_empty() {
                        web!("activities.youHost").to_owned()
                    } else {
                        tr_fmt!(
                            "Prowadzisz. W środku też {}.",
                            "You host. Also inside: {}.",
                            "Sie leiten die Aktivität. Ebenfalls dabei: {}.",
                            listed(&others)
                        )
                    },
                    vec![button(Target::Show, web!("activities.back"), false)],
                    None,
                )
            } else if p.voice() {
                let live = p.library.as_ref()?.live.as_ref()?;
                if here.is_some() {
                    return None;
                }
                let entry = p.entries().iter().find(|e| e.install == live.install);
                let name = entry.map_or(live.name.clone(), |e| e.name.clone());
                let (buttons, note) = if let Some(reason) = entry
                    .map_or(Some(web!("activities.unsupported.desktop")), |e| {
                        self.unsupported(e)
                    }) {
                    (vec![], Some(reason.to_owned()))
                } else if live.full(&self.shell.me_id) {
                    (vec![], Some(web!("activities.full").to_owned()))
                } else {
                    (
                        vec![button(Target::Join, web!("activities.join"), true)],
                        p.refusal(&live.install)
                            .map(language::worker_message)
                            .map(str::to_owned),
                    )
                };
                (
                    Some(web!("activities.runningHere")),
                    live.install.clone(),
                    name,
                    inside(live.participants.len()),
                    buttons,
                    note,
                )
            } else {
                let s = a.session.as_ref().filter(|s| !s.voice())?;
                (
                    None,
                    s.handle.install.clone(),
                    s.handle.title.clone(),
                    web!("activities.runningBackground").to_owned(),
                    vec![
                        button(Target::Stop, web!("activities.close"), false),
                        button(Target::Show, web!("activities.back"), true),
                    ],
                    None,
                )
            };
        let caption_h = if caption.is_some() { 24 } else { 0 };
        let actions: u32 = buttons.iter().map(|b| b.1.width + 8).sum();
        let wrapped = small && actions > 0;
        let row_h = 58 + if wrapped { 40 } else { 0 };
        let rect = Rect::new(x, 0, cw, caption_h + row_h);
        let row_y = caption_h as i32;
        let mut right = x + cw as i32 - 12;
        let by = if wrapped { row_y + 58 } else { row_y + 13 };
        let mut placed = vec![];
        for (t, r, label, primary) in buttons.into_iter().rev() {
            right -= r.width as i32;
            placed.push((t, Rect::new(right, by, r.width, 32), label, primary));
            right -= 8;
        }
        placed.reverse();
        Some(Top {
            rect,
            caption,
            install,
            name,
            detail,
            buttons: placed,
            note,
        })
    }
    /// A card's height at a width, and what makes it.
    fn card_extent(&self, p: &Picker, e: &Entry, w: u32) -> (u32, Vec<String>, u32) {
        let inner = w.saturating_sub(28);
        let mut description: Vec<String> = wrap(e.summary(), 13, inner)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect();
        if description.len() > 2 {
            description.truncate(2);
            description[1] = fit(&format!("{}…", description[1]), 13, inner);
        }
        // The category flows after the pills and wraps as they do.
        let widths = self
            .pills(p, e)
            .into_iter()
            .map(|(pill, label)| pill_width(pill, &label))
            .chain(category_of(e).map(category_width));
        let mut rows = 1;
        let mut x = 0;
        for pw in widths {
            if x > 0 && x + pw > inner {
                rows += 1;
                x = 0;
            }
            x += pw + 6;
        }
        let pills_h = rows * 24 + (rows - 1) * 6;
        let mut extra = 0;
        if self.unsupported(e).is_some() {
            extra += 17 + 14;
        }
        if let Some(r) = p.refusal(&e.install) {
            extra +=
                line_count(language::worker_message(r), 12, inner.saturating_sub(20)) * 17 + 14;
        }
        let h =
            w * 9 / 16 + 12 + 36 + 8 + description.len() as u32 * 18 + 12 + pills_h + 14 + extra;
        (h, description, pills_h)
    }
    fn pills(&self, p: &Picker, e: &Entry) -> Vec<(Pill, String)> {
        let mut out = vec![];
        if self
            .activity
            .launching
            .as_ref()
            .is_some_and(|(_, i)| *i == e.install)
        {
            out.push((Pill::Launching, web!("activities.launching").to_owned()))
        }
        if p.voice()
            && let Some(live) = p.library.as_ref().and_then(|l| l.live.as_ref())
            && live.install == e.install
        {
            out.push((Pill::Live, inside(live.participants.len())))
        }
        out.push((Pill::Players, players(e.min_players, e.seats)));
        if p.voice() && e.solo && !p.change {
            out.push((Pill::Solo, web!("activities.soloPill").to_owned()))
        }
        out
    }
    fn card(&self, p: &Picker, index: usize, rect: Rect) -> Card {
        let e = &p.entries()[index];
        let (_, description, pills_h) = self.card_extent(p, e, rect.width);
        let inner = rect.width.saturating_sub(28);
        let art = Rect::new(rect.x, rect.y, rect.width, rect.width * 9 / 16);
        let unsupported = self.unsupported(e);
        let reason: Option<Vec<String>> = p.refusal(&e.install).map(|r| {
            wrap(language::worker_message(r), 12, inner.saturating_sub(20))
                .filter(|l| !l.is_empty())
                .map(str::to_owned)
                .collect()
        });
        let mut bottom = rect.y + rect.height as i32;
        let reason = reason.map(|lines| {
            bottom -= lines.len() as i32 * 17 + 14;
            (bottom, lines)
        });
        let unsupported = unsupported.map(|u| {
            bottom -= 17 + 14;
            (bottom, u)
        });
        let pills_y = bottom - 14 - pills_h as i32;
        let mut pills = vec![];
        let (mut x, mut y) = (rect.x + 14, pills_y);
        for (pill, label) in self.pills(p, e) {
            let pw = pill_width(pill, &label);
            if x > rect.x + 14 && x + pw as i32 > rect.x + 14 + inner as i32 {
                x = rect.x + 14;
                y += 30;
            }
            pills.push((pill, Rect::new(x, y, pw, 24)));
            x += pw as i32 + 6;
        }
        let category = category_of(e).map(|c| {
            if x > rect.x + 14 && x + category_width(c) as i32 > rect.x + 14 + inner as i32 {
                x = rect.x + 14;
                y += 30;
            }
            (x, y, c)
        });
        Card {
            index,
            rect,
            art,
            description,
            pills,
            category,
            unsupported,
            reason,
        }
    }
    pub(super) fn picker_cursor(&self) -> Cursor {
        if let Some(card) = self.swap_card() {
            return card.cursor(self.pointer);
        }
        let layout = self.picker_layout();
        match self.pointer.and_then(|xy| layout.hit(xy)) {
            Some(Target::Search) => Cursor::Text,
            Some(Target::Close)
                if self
                    .pointer
                    .is_some_and(|(x, y)| !layout.sheet.contains(x, y)) =>
            {
                Cursor::Default
            }
            Some(Target::Card(i)) if self.card_inert(i) => Cursor::Default,
            Some(_) => Cursor::Pointer,
            None => Cursor::Default,
        }
    }
    fn card_inert(&self, i: usize) -> bool {
        let Some(p) = &self.activity.picker else {
            return true;
        };
        p.entries()
            .get(i)
            .is_none_or(|e| self.unsupported(e).is_some())
    }
    pub(super) fn picker_event(&mut self, event: &Event) {
        if self
            .activity
            .picker
            .as_ref()
            .is_some_and(|p| p.swap.is_some())
        {
            self.swap_event(event);
            return;
        }
        let layout = self.picker_layout();
        let pointer = self.pointer;
        let p = self.activity.picker.as_mut().unwrap();
        let mut fire = None;
        let old = p.query.body.clone();
        match event {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave => self.pointer = None,
            Event::Blur => p.pressed = None,
            Event::Scroll(d) => match layout.strip {
                Some((row, most)) if pointer.is_some_and(|(x, y)| row.contains(x, y)) => {
                    p.shift = (i64::from(p.shift.min(most)) + d).clamp(0, i64::from(most)) as u32
                }
                _ => {
                    p.scroll = (i64::from(p.scroll) + d).clamp(0, layout.max_scroll() as i64) as u32
                }
            },
            Event::Down => p.pressed = pointer.and_then(|xy| layout.hit(xy)),
            Event::Up => {
                fire = p
                    .pressed
                    .take()
                    .filter(|t| pointer.and_then(|xy| layout.hit(xy)) == Some(*t))
            }
            Event::Key(Key::Escape) => {
                self.activity.picker = None;
                return;
            }
            Event::Tab { reverse } => {
                let order: Vec<_> = layout.targets().into_iter().map(|(t, _)| t).collect();
                let at = p.focus.and_then(|f| order.iter().position(|t| *t == f));
                let n = order.len();
                p.focus = Some(match (at, reverse) {
                    (None, false) => order[0],
                    (None, true) => order[n - 1],
                    (Some(i), false) => order[(i + 1) % n],
                    (Some(i), true) => order[(i + n - 1) % n],
                });
                reveal(p, &layout);
            }
            Event::Key(Key::Enter | Key::Submit) if p.focus != Some(Target::Search) => {
                fire = p.focus
            }
            Event::Text(t) if t == " " && p.focus.is_some_and(|f| f != Target::Search) => {
                fire = p.focus
            }
            Event::Text(t) if layout.search.is_some() => {
                p.focus = Some(Target::Search);
                let room = 64usize.saturating_sub(p.query.body.chars().count());
                p.query.insert(
                    &t.chars()
                        .filter(|c| !c.is_control())
                        .take(room)
                        .collect::<String>(),
                );
                p.preedit.clear();
            }
            Event::Preedit(s) if layout.search.is_some() => p.preedit = s.clone(),
            Event::Key(Key::SelectAll) if p.focus == Some(Target::Search) => {
                p.query.anchor = Some(0);
                p.query.caret = p.query.body.len();
            }
            Event::Key(Key::Down) if p.focus == Some(Target::Search) => {
                p.focus = layout.cards.first().map(|c| Target::Card(c.index));
                reveal(p, &layout);
            }
            Event::Key(k) if p.focus == Some(Target::Search) => p.query.edit(*k),
            Event::Key(k @ (Key::Left | Key::Right | Key::Up | Key::Down)) => {
                let cards: Vec<_> = layout.cards.iter().map(|c| (c.index, c.rect)).collect();
                if let Some(Target::Card(i)) = p.focus
                    && let Some(at) = cards.iter().position(|(c, _)| *c == i)
                {
                    let cols = cards
                        .iter()
                        .filter(|(_, r)| r.y == cards[0].1.y)
                        .count()
                        .max(1);
                    let next = match k {
                        Key::Left => at.checked_sub(1),
                        Key::Right => Some(at + 1),
                        Key::Up => at.checked_sub(cols),
                        _ => Some(at + cols),
                    };
                    if let Some((c, _)) = next.and_then(|n| cards.get(n)) {
                        p.focus = Some(Target::Card(*c));
                    }
                } else if let Some((c, _)) = cards.first() {
                    p.focus = Some(Target::Card(*c));
                }
                reveal(p, &layout);
            }
            _ => {}
        }
        if p.query.body != old {
            p.scroll = 0;
            if !matches!(p.focus, Some(Target::Search)) {
                p.focus = Some(Target::Search);
            }
        }
        if let Some(t) = fire {
            self.picker_fire(t)
        }
    }
    fn picker_fire(&mut self, t: Target) {
        let Some(p) = self.activity.picker.as_mut() else {
            return;
        };
        p.focus = Some(t);
        match t {
            Target::Close => self.activity.picker = None,
            Target::Search => {}
            Target::Group(i) => {
                p.group = i;
                p.scroll = 0;
            }
            Target::Retry => {
                if !p.loading {
                    p.loading = true;
                    p.due = None;
                    self.action = Some(Action::Chat(
                        self.active,
                        Op::Activity(Request::List(p.place.clone())),
                    ));
                }
            }
            Target::Clear => {
                p.query = Draft::default();
                p.focus = Some(Target::Search);
            }
            Target::Join => {
                let place = p.place.clone();
                let entry = p.library.as_ref().and_then(|l| {
                    let live = l.live.as_ref()?;
                    l.activities.iter().find(|e| e.install == live.install)
                });
                if let Some(e) = entry.filter(|e| e.native()).cloned() {
                    self.launch(place, &e)
                }
            }
            Target::Stop => self.leave_activity(),
            Target::Show => self.show_activity(),
            Target::Card(i) => self.choose_card(i, false),
            Target::Solo(i) => self.choose_card(i, true),
        }
    }
    fn choose_card(&mut self, i: usize, solo: bool) {
        let Some(p) = self.activity.picker.as_ref() else {
            return;
        };
        let Some(entry) = p.entries().get(i).cloned() else {
            return;
        };
        if self.unsupported(&entry).is_some() || self.activity.launching.is_some() {
            return;
        }
        let place = if solo {
            PERSONAL.to_owned()
        } else {
            p.place.clone()
        };
        let here = self.activity.session.as_ref().filter(|s| s.place == place);
        if here.is_some_and(|s| s.handle.install == entry.install) {
            self.show_activity();
            return;
        }
        if p.change && !solo && here.is_some() {
            self.activity.picker.as_mut().unwrap().swap = Some(swap::Swap::new(entry));
            return;
        }
        self.launch(place, &entry)
    }
    /// Bring the running activity back and close the picker.
    pub(super) fn show_activity(&mut self) {
        self.activity.picker = None;
        let wide = self.geometry.w >= 768;
        if let Some(s) = self.activity.session.as_mut() {
            if s.mode == Mode::Hidden {
                s.mode = if !s.voice() && wide {
                    Mode::Window
                } else {
                    Mode::Room
                };
            }
            s.focused = true;
        }
        self.focus.focused = None;
    }

    pub(super) fn paint_picker(&self, s: &mut Surface) {
        let a = &self.activity;
        let p = a.picker.as_ref().unwrap();
        let l = self.picker_layout();
        let g = &self.geometry;
        let hover = self.pointer.and_then(|xy| l.hit(xy));
        let lit = |t: Target| hover == Some(t) || p.focus == Some(t);
        s.fill(Rect::new(0, 0, g.w, g.h), Color::rgba(0, 0, 0, 150));
        let radius = if l.small { 0 } else { 18 };
        if !l.small {
            s.rounded(
                Rect::new(
                    l.sheet.x - 2,
                    l.sheet.y + 2,
                    l.sheet.width + 4,
                    l.sheet.height + 6,
                ),
                20,
                Color::rgba(0, 0, 0, 70),
            );
        }
        s.rounded(l.sheet, radius, ROOM);
        // The categories' column, deeper than the sheet: rounded on the
        // sheet's side only.
        if l.small {
            s.fill(
                Rect::new(l.nav.x, l.nav.y + l.nav.height as i32, l.nav.width, 1),
                LINE,
            );
        } else {
            s.with_clip(l.nav, |s| {
                s.rounded(
                    Rect::new(l.nav.x, l.nav.y, l.nav.width + radius, l.nav.height),
                    radius,
                    PANEL,
                )
            });
            s.fill(
                Rect::new(l.nav.x + l.nav.width as i32, l.nav.y, 1, l.nav.height),
                LINE,
            );
        }
        let (tx, ty) = l.title;
        let title_end = if l.small {
            l.close.x - 8
        } else {
            l.nav.x + l.nav.width as i32 - 12
        };
        view::label(s, tx, ty, title_end, web!("activities.title"), 16, INK);
        let place = if p.voice() {
            tr_fmt!("Na kanale {}", "On {}", "Auf {}", p.channel)
        } else {
            web!("activities.placeSolo").to_owned()
        };
        view::label(s, tx, ty + 23, title_end, &place, 12, DIM);
        if let Some(r) = l.search {
            s.rounded(r, 8, FIELD);
            s.border(
                r,
                8,
                1,
                if p.focus == Some(Target::Search) {
                    BRAND
                } else {
                    LINE
                },
            );
            icon(s, "search", r.x + 10, r.y + 11, 14, DIM);
            let inner = Rect::new(r.x + 32, r.y, r.width.saturating_sub(40), r.height);
            s.with_clip(inner, |s| {
                let y = r.y + 9;
                if p.query.body.is_empty() && p.preedit.is_empty() {
                    draw(s, inner.x, y, web!("activities.search"), 14, DIM);
                } else {
                    let before = &p.query.body[..p.query.caret];
                    let after = &p.query.body[p.query.caret..];
                    let caret = caret_x(&p.query.body, 14, p.query.caret);
                    let x = inner.x - (caret + 2).saturating_sub(inner.width) as i32;
                    draw(s, x, y, &format!("{before}{}{after}", p.preedit), 14, INK);
                    if p.focus == Some(Target::Search) {
                        s.fill(Rect::new(x + caret as i32, y, 1, 17), INK)
                    }
                }
            });
        }
        let tabs = p.tabs();
        if !l.small && !tabs.is_empty() {
            let y = l.groups.first().map_or(0, |(_, r)| r.y) - 24;
            draw(s, l.nav.x + 22, y, web!("activities.categories"), 12, DIM);
        }
        let row = l.strip.map_or(l.sheet, |(r, _)| r);
        s.with_clip(row, |s| self.paint_groups(s, p, &l, &lit));
        // The main column's head.
        let pad = if l.small { 16 } else { 32 };
        let mx = l.body.x + pad;
        let head_y = l.hint_y - 29;
        let heading = if tabs.is_empty() {
            web!("activities.category.all")
        } else {
            group_name(tabs.get(p.group).copied().unwrap_or("all"))
        };
        view::label(s, mx, head_y, l.close.x - 8, heading, 20, INK);
        for (i, line) in l.hint.iter().enumerate() {
            draw(s, mx, l.hint_y + i as i32 * 19, line, 13, BODY);
        }
        if lit(Target::Close) && self.pointer.is_none_or(|(x, y)| l.sheet.contains(x, y)) {
            s.rounded(l.close, 8, OVER)
        }
        if p.focus == Some(Target::Close) {
            s.border(l.close, 8, 2, BRAND)
        }
        icon(s, "x", l.close.x + 7, l.close.y + 7, 18, BODY);
        s.with_clip(l.body, |s| self.paint_picker_body(s, p, &l, &lit));
        let max = l.max_scroll();
        if max > 0 {
            let h = l.body.height.min(48);
            let offset =
                u64::from(l.body.height - h) * u64::from(p.scroll.min(max)) / u64::from(max);
            s.fill(
                Rect::new(
                    l.sheet.x + l.sheet.width as i32 - 6,
                    l.body.y + offset as i32,
                    3,
                    h,
                ),
                LINE,
            )
        }
        self.paint_swap(s);
    }
    fn paint_groups(&self, s: &mut Surface, p: &Picker, l: &Layout, lit: &dyn Fn(Target) -> bool) {
        let tabs = p.tabs();
        for (i, r) in &l.groups {
            let key = tabs[*i];
            let on = *i == p.group;
            if on {
                s.rounded(*r, 8, OVER)
            } else if lit(Target::Group(*i)) {
                s.rounded(*r, 8, FIELD)
            }
            if p.focus == Some(Target::Group(*i)) {
                s.border(*r, 8, 2, BRAND)
            }
            let count = p
                .entries()
                .iter()
                .filter(|e| Picker::in_group(e, key))
                .count()
                .to_string();
            let cw = width(&count, 12);
            view::label(
                s,
                r.x + 12,
                r.y + (r.height as i32 - 18) / 2,
                r.x + r.width as i32 - 20 - cw as i32,
                group_name(key),
                14,
                if on { INK } else { BODY },
            );
            draw(
                s,
                r.x + r.width as i32 - 12 - cw as i32,
                r.y + (r.height as i32 - 16) / 2,
                &count,
                12,
                DIM,
            );
        }
    }
    fn paint_picker_body(
        &self,
        s: &mut Surface,
        p: &Picker,
        l: &Layout,
        lit: &dyn Fn(Target) -> bool,
    ) {
        let button = |s: &mut Surface, r: Rect, label: &str, primary: bool, on: bool| {
            let bg = match (primary, on) {
                (true, false) => BRAND,
                (true, true) => rgb(127, 118, 222),
                (false, false) => OVER,
                (false, true) => SOFT,
            };
            s.rounded(r, 8, bg);
            draw(
                s,
                r.x + 12,
                r.y + 8,
                label,
                13,
                if primary { ON_BRAND } else { INK },
            );
        };
        if let Some((r, b)) = l.banner {
            let f = p.failure.as_ref().unwrap();
            s.rounded(r, 10, FIELD);
            s.border(r, 10, 1, LINE);
            icon(s, "warning", r.x + 14, r.y + 23, 16, DIM);
            let end = b.x - 12;
            view::label(
                s,
                r.x + 42,
                r.y + 12,
                end,
                web!("activities.serverDown"),
                13,
                INK,
            );
            let seconds = f.retry_at.map_or(1, |t| {
                t.saturating_sub(self.activity.clock).div_ceil(1000).max(1)
            });
            let detail = if p.loading {
                web!("common.loading").to_owned()
            } else {
                format!(
                    "{}   ·   {}",
                    tr_fmt!(
                        "Kolejna próba za {} s.",
                        "Next try in {} s.",
                        "Nächster Versuch in {} s.",
                        seconds
                    ),
                    language::worker_message(f.reason)
                )
            };
            view::label(s, r.x + 42, r.y + 31, end, &detail, 13, BODY);
            button(s, b, web!("activities.retryNow"), false, lit(Target::Retry));
            if p.focus == Some(Target::Retry) {
                s.border(b, 8, 2, BRAND)
            }
        }
        if let Some(t) = &l.top {
            let mut y = t.rect.y;
            if let Some(c) = t.caption {
                draw(s, t.rect.x, y + 2, c, 12, DIM);
                y += 24;
            }
            let row = Rect::new(
                t.rect.x,
                y,
                t.rect.width,
                t.rect.height - (y - t.rect.y) as u32,
            );
            s.rounded(row, 10, FIELD);
            s.border(row, 10, 1, LINE);
            self.activity_mark(s, &t.install, &t.name, row.x + 12, row.y + 11, 36);
            let end = t
                .buttons
                .first()
                .filter(|_| !l.small)
                .map_or(row.x + row.width as i32 - 12, |(_, r, ..)| r.x - 12);
            let note_w = t.note.as_ref().map_or(0, |n| width(n, 12) + 12);
            let end = if t.buttons.is_empty() {
                end - note_w as i32
            } else {
                end
            };
            view::label(s, row.x + 59, row.y + 11, end, &t.name, 15, INK);
            view::label(s, row.x + 59, row.y + 31, end, &t.detail, 13, BODY);
            for (target, r, label, primary) in &t.buttons {
                button(s, *r, label, *primary, lit(*target));
                if p.focus == Some(*target) {
                    s.border(*r, 8, 2, BRAND)
                }
            }
            if let Some(n) = &t.note {
                let nw = width(n, 12);
                let (nx, ny) = if t.buttons.is_empty() {
                    (row.x + row.width as i32 - 12 - nw as i32, row.y + 21)
                } else {
                    (row.x + 59, row.y + row.height as i32 + 4)
                };
                draw(
                    s,
                    nx,
                    ny,
                    n,
                    12,
                    if t.buttons.is_empty() { DIM } else { RED },
                );
            }
        }
        for r in &l.skeleton {
            s.rounded(*r, 12, PANEL);
            let art = Rect::new(r.x, r.y, r.width, r.width * 9 / 16);
            s.with_clip(art, |s| {
                s.rounded(
                    Rect::new(art.x, art.y, art.width, art.height + 12),
                    12,
                    OVER,
                )
            });
            let y = art.y + art.height as i32 + 12;
            s.rounded(Rect::new(r.x + 14, y, 32, 32), 9, OVER);
            s.rounded(
                Rect::new(r.x + 56, y + 6, r.width * 46 / 100 - 42, 8),
                4,
                OVER,
            );
            s.rounded(
                Rect::new(r.x + 56, y + 22, r.width * 78 / 100 - 42, 8),
                4,
                FIELD,
            );
        }
        if let Some(r) = l.empty {
            let library = p.library.as_ref().unwrap();
            icon(
                s,
                "game",
                r.x + r.width as i32 / 2 - 12,
                r.y + 28,
                24,
                LILAC,
            );
            let title = if p.voice() {
                web!("activities.emptyTitle")
            } else {
                web!("activities.emptySolo")
            };
            let center = |s: &mut Surface, y: i32, text: &str, size: u32, color: Color| {
                let w = width(text, size);
                draw(
                    s,
                    r.x + (r.width.saturating_sub(w) / 2) as i32,
                    y,
                    text,
                    size,
                    color,
                )
            };
            center(s, r.y + 64, title, 16, INK);
            let body = match (library.viewer_is_owner, p.voice()) {
                (true, true) => web!("activities.emptyOwner"),
                (true, false) => web!("activities.emptySoloOwner"),
                _ => web!("activities.emptyOther"),
            };
            for (i, line) in wrap(body, 13, r.width.min(480)).enumerate() {
                center(s, r.y + 92 + i as i32 * 20, line, 13, BODY);
            }
            if let Some(o) = &library.owner {
                let text = format!("{}   ·   {}", web!("activities.owner"), o.name);
                center(s, r.y + 160, &text, 12, DIM);
            }
        }
        if let Some((r, b)) = l.nomatch {
            icon(
                s,
                "search",
                r.x + r.width as i32 / 2 - 11,
                r.y + 12,
                22,
                DIM,
            );
            let text = tr_fmt!(
                "Nic nie pasuje do „{}”.",
                "Nothing matches “{}”.",
                "Keine Treffer für „{}“.",
                p.query.body.trim()
            );
            let text = fit(&text, 15, r.width);
            draw(
                s,
                r.x + (r.width.saturating_sub(width(&text, 15)) / 2) as i32,
                r.y + 44,
                &text,
                15,
                INK,
            );
            button(
                s,
                b,
                web!("activities.clearSearch"),
                false,
                lit(Target::Clear),
            );
        }
        for c in &l.cards {
            self.paint_activity_card(s, p, c, lit);
        }
        if let Some((r, lines)) = &l.note {
            for (i, line) in lines.iter().enumerate() {
                draw(s, r.x, r.y + i as i32 * 17, line, 12, DIM);
            }
        }
    }
    fn paint_activity_card(
        &self,
        s: &mut Surface,
        p: &Picker,
        c: &Card,
        lit: &dyn Fn(Target) -> bool,
    ) {
        let e = &p.entries()[c.index];
        let off = c.unsupported.is_some();
        let r = c.rect;
        if !off && lit(Target::Card(c.index)) {
            s.border(
                Rect::new(r.x - 2, r.y - 2, r.width + 4, r.height + 4),
                14,
                2,
                BRAND,
            );
        }
        s.rounded(r, 12, PANEL);
        let art = c.art;
        // The cover, or the icon, cropped to the card as on the web; the
        // initials on the activity's tone until one arrives.
        let picture = e.artwork.cover.as_deref().or(e.artwork.icon.as_deref());
        if picture.is_some_and(|url| self.paint_cover(s, url, art)) {
            if off {
                s.fill(art, Color::rgba(0, 0, 0, 120));
            }
            let side = 12.min(art.height);
            for right in [false, true] {
                let x = if right {
                    art.x + art.width as i32 - side as i32
                } else {
                    art.x
                };
                s.mask(
                    Rect::new(x, art.y, side, side),
                    &outside_corner(side, right),
                    ROOM,
                );
            }
        } else {
            s.with_clip(art, |s| {
                s.rounded(
                    Rect::new(art.x, art.y, art.width, art.height + 12),
                    12,
                    oklch(if off { 0.32 } else { 0.42 }, 0.07, tone(&e.install)),
                )
            });
            let initials = initials(&e.name);
            draw(
                s,
                art.x + (art.width.saturating_sub(width(&initials, 25)) / 2) as i32,
                art.y + (art.height as i32 - 29) / 2,
                &initials,
                25,
                if off { BODY } else { LIGHT },
            );
        }
        let y = art.y + art.height as i32 + 12;
        self.activity_mark(s, &e.install, &e.name, r.x + 14, y + 2, 32);
        let end = r.x + r.width as i32 - 14;
        let text = if off { DIM } else { INK };
        match &e.author {
            Some(author) => {
                view::label(s, r.x + 56, y, end, &e.name, 15, text);
                view::label(s, r.x + 56, y + 20, end, &author.name, 12, DIM);
            }
            None => view::label(s, r.x + 56, y + 9, end, &e.name, 15, text),
        }
        for (i, line) in c.description.iter().enumerate() {
            draw(
                s,
                r.x + 14,
                y + 44 + i as i32 * 18,
                line,
                13,
                if off { DIM } else { BODY },
            );
        }
        let pills = self.pills(p, e);
        for ((pill, rect), (_, label)) in c.pills.iter().zip(&pills) {
            let (bg, color) = match pill {
                Pill::Launching | Pill::Live => (SOFT, LILAC),
                Pill::Solo if lit(Target::Solo(c.index)) => (BRAND, ON_BRAND),
                Pill::Solo => (SOFT, LILAC),
                Pill::Players => (ROOM, BODY),
            };
            s.rounded(*rect, 12, bg);
            let mut x = rect.x + 9;
            if *pill == Pill::Players {
                icon(s, "users", x, rect.y + 6, 13, color);
                x += 18;
            }
            draw(s, x, rect.y + 5, label, 12, color);
            if *pill == Pill::Solo && p.focus == Some(Target::Solo(c.index)) {
                s.border(*rect, 12, 2, BRAND)
            }
        }
        if let Some((x, y, word)) = c.category {
            view::label(s, x + 2, y + 5, end, word, 12, DIM);
        }
        if let Some((y, u)) = c.unsupported {
            view::label(s, r.x + 14, y, end, u, 12, BODY);
        }
        if let Some((y, lines)) = &c.reason {
            icon(s, "warning", r.x + 14, *y + 1, 14, RED);
            for (i, line) in lines.iter().enumerate() {
                draw(s, r.x + 34, *y + i as i32 * 17, line, 12, RED);
            }
        }
        if p.focus == Some(Target::Card(c.index)) {
            s.border(
                Rect::new(r.x - 2, r.y - 2, r.width + 4, r.height + 4),
                14,
                2,
                if off { LINE } else { LILAC },
            );
        }
    }
}
fn category_of(e: &Entry) -> Option<&'static str> {
    e.categories
        .as_ref()
        .and_then(|c| c.first())
        .map(|c| group_name(c))
}
fn category_width(name: &str) -> u32 {
    width(name, 12) + 4
}
fn pill_width(pill: Pill, label: &str) -> u32 {
    18 + width(label, 12) + if pill == Pill::Players { 18 } else { 0 }
}
/// Scroll the focused target into the body, or a category into its row.
fn reveal(p: &mut Picker, l: &Layout) {
    let Some(f) = p.focus else { return };
    let Some((_, r)) = l.targets().into_iter().find(|(t, _)| *t == f) else {
        return;
    };
    if let (Target::Group(_), Some((row, most))) = (f, l.strip) {
        let (left, right) = (row.x + 12, row.x + row.width as i32 - 12);
        let shift = p.shift.min(most) as i32;
        p.shift = if r.x < left {
            (shift - (left - r.x)).max(0) as u32
        } else if r.x + r.width as i32 > right {
            ((shift + r.x + r.width as i32 - right) as u32).min(most)
        } else {
            shift as u32
        };
        return;
    }
    if !matches!(
        f,
        Target::Card(_)
            | Target::Solo(_)
            | Target::Join
            | Target::Stop
            | Target::Show
            | Target::Retry
    ) {
        return;
    }
    let d = r.y - l.body.y;
    if d < 0 {
        p.scroll = p.scroll.saturating_sub(d.unsigned_abs())
    } else {
        p.scroll =
            (p.scroll + (d as u32 + r.height).saturating_sub(l.body.height)).min(l.max_scroll())
    }
}
