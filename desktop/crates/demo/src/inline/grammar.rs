//! The inline grammar of a message, step for step the web's
//! `inlineGrammar.ts`: `**strong**`, `*emphasis*` and `_emphasis_` paired by
//! CommonMark's rules for delimiter runs, `~~strike~~`, `||spoiler||`, code
//! spans, backslash escapes and `[label](http…)` links. Everything else
//! stays the characters that were typed.
//!
//! The body is read once from left to right into a list of spans with a
//! stack of the delimiter runs that may still pair. A link is settled at its
//! `]`; emphasis is paired afterwards by CommonMark's "process emphasis",
//! which only relinks spans, so every step is linear in the body.
use std::{collections::HashMap, ops::Range};
use unicode_properties::{GeneralCategoryGroup as Group, UnicodeGeneralCategory};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Strong,
    Emphasis,
    Strike,
    Spoiler,
}

/// Words on their way from a message to its row. They may be private, so
/// they don't stay behind in freed memory either.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Said(String);
impl Drop for Said {
    fn drop(&mut self) {
        super::erase(&mut self.0)
    }
}
impl std::ops::Deref for Said {
    type Target = String;
    fn deref(&self) -> &String {
        &self.0
    }
}
impl std::ops::DerefMut for Said {
    fn deref_mut(&mut self) -> &mut String {
        &mut self.0
    }
}
impl From<&str> for Said {
    fn from(text: &str) -> Self {
        Self(text.into())
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum Span {
    /// Literal text; what looks for addresses, names and emoji reads it.
    Text(Said),
    /// Literal text nothing reads any further: a character typed after a
    /// backslash, or formatting nested too deep, as it was typed.
    Verbatim(Said),
    Code(Said),
    Link {
        href: Said,
        label: Said,
    },
    Styled(Kind, Vec<Span>),
}

/// Nesting deeper than this is shown as the text it was typed as.
const DEEPEST: usize = 32;

/// What JavaScript's `\s` matches.
pub(crate) fn space(c: char) -> bool {
    matches!(c, '\t'..='\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}'
        | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}
fn punctuation(c: char) -> bool {
    let group = c.general_category_group();
    matches!(group, Group::Punctuation | Group::Symbol)
}
/// What a username may hold.
pub(super) fn name(c: char) -> bool {
    let letter = || matches!(c.general_category_group(), Group::Letter | Group::Number);
    matches!(c, '_' | '.' | '-') || letter()
}

/// How often the byte `mark` stands in a row from `at`.
fn run(source: &str, at: usize, mark: u8) -> usize {
    let bytes = &source.as_bytes()[at..];
    bytes.iter().take_while(|&&b| b == mark).count()
}

/// Whether the run of `length` × `mark` at `at` may open and may close.
fn sides(source: &str, at: usize, mark: u8, length: usize) -> (bool, bool) {
    if mark == b'|' {
        return (length >= 2, length >= 2);
    }
    let before = source[..at].chars().next_back();
    let after = source[at + length..].chars().next();
    let blank = |c: Option<char>| c.is_none_or(space);
    let sign = |c: Option<char>| c.is_some_and(punctuation);
    let left = !blank(after) && (!sign(after) || blank(before) || sign(before));
    let right = !blank(before) && (!sign(before) || blank(after) || sign(after));
    match mark {
        b'~' => (left && length == 2, right && length == 2),
        b'_' => (
            left && (!right || sign(before)),
            right && (!left || sign(after)),
        ),
        _ => (left, right),
    }
}

enum What {
    Text,
    Verbatim,
    Code,
    Link(Range<usize>),
    Styled(Kind),
}
/// A span while the body is read, in a doubly linked list, so that pairing
/// a delimiter moves what lies between without copying it.
struct Item {
    what: What,
    /// Its characters in the source; for a delimiter run those it still
    /// holds, for a styled span everything with its delimiters.
    range: Range<usize>,
    label: Said,
    /// A styled span's content.
    first: Option<usize>,
    last: Option<usize>,
    prev: Option<usize>,
    next: Option<usize>,
}

/// A run of `*`, `_`, `~` or `|` that may still open or close a span.
struct Delimiter {
    mark: u8,
    item: usize,
    /// Where the run was typed; it never moves, so it orders the stack.
    position: i64,
    /// The run as typed, for the rule of three.
    length: usize,
    open: bool,
    close: bool,
    prev: Option<usize>,
    next: Option<usize>,
}

/// A `[` a later `]` may still close.
struct Bracket {
    item: usize,
    position: usize,
    /// `![`: pictures are no markup, but the bracket must still pair.
    image: bool,
    /// The top of the delimiter stack when the bracket was read.
    floor: Option<usize>,
}

struct Reader<'a> {
    source: &'a str,
    items: Vec<Item>,
    first: Option<usize>,
    last: Option<usize>,
    delimiters: Vec<Delimiter>,
    bottom: Option<usize>,
    top: Option<usize>,
    brackets: Vec<Bracket>,
    /// A bracket read before this can no longer start a link: no links in
    /// links.
    inactive: usize,
    escaped: usize,
    /// Where the runs of each length of backticks start, with a cursor.
    ticks: Option<HashMap<usize, (Vec<usize>, usize)>>,
    /// The `)` that balances each `(`.
    parens: Option<HashMap<usize, usize>>,
}

/// The spans of `source`. What lies in `plain`, ordered stretches of it, is
/// text whatever it holds: the bare addresses.
pub(super) fn read(source: &str, plain: &[Range<usize>]) -> Vec<Span> {
    let mut reader = Reader {
        source,
        items: vec![],
        first: None,
        last: None,
        delimiters: vec![],
        bottom: None,
        top: None,
        brackets: vec![],
        inactive: 0,
        escaped: usize::MAX,
        ticks: None,
        parens: None,
    };
    reader.read(plain);
    reader.spans(reader.first, 0)
}

impl Reader<'_> {
    fn push(&mut self, what: What, range: Range<usize>) -> usize {
        let n = self.items.len();
        self.items.push(Item {
            what,
            range,
            label: Said::default(),
            first: None,
            last: None,
            prev: self.last,
            next: None,
        });
        match self.last {
            Some(last) => self.items[last].next = Some(n),
            None => self.first = Some(n),
        }
        self.last = Some(n);
        n
    }
    fn remove(&mut self, n: usize) {
        let (prev, next) = (self.items[n].prev, self.items[n].next);
        match prev {
            Some(prev) => self.items[prev].next = next,
            None => self.first = next,
        }
        match next {
            Some(next) => self.items[next].prev = prev,
            None => self.last = prev,
        }
    }

    fn read(&mut self, plain: &[Range<usize>]) {
        let source = self.source;
        let special = |b: &u8| b"\\`*_~|[]".contains(b);
        let mut plain = plain.iter().peekable();
        let mut at = 0;
        // Kept while addresses are skipped, or a list of them without a
        // marker would be searched from each one again.
        let mut mark = None;
        while at < source.len() {
            // A stretch that began inside something read is plain no more.
            while plain.next_if(|p| p.start < at).is_some() {}
            let found = match mark {
                Some(found) if found >= at => found,
                _ => {
                    let rest = &source.as_bytes()[at..];
                    rest.iter()
                        .position(special)
                        .map_or(source.len(), |i| at + i)
                }
            };
            mark = Some(found);
            if let Some(p) = plain.peek()
                && p.start < found
            {
                self.push(What::Text, at..p.end);
                at = p.end;
                continue;
            }
            if found > at {
                self.push(What::Text, at..found);
            }
            if found == source.len() {
                break;
            }
            at = self.special(found);
        }
        self.emphasis(None);
    }

    /// Reads what starts at `at` and returns where to read on.
    fn special(&mut self, at: usize) -> usize {
        let bytes = self.source.as_bytes();
        match bytes[at] {
            b'\\' => {
                if !bytes.get(at + 1).is_some_and(u8::is_ascii_punctuation) {
                    self.push(What::Text, at..at + 1);
                    return at + 1;
                }
                self.push(What::Verbatim, at + 1..at + 2);
                self.escaped = at + 2;
                at + 2
            }
            b'`' => self.code(at),
            b'[' => {
                let item = self.push(What::Text, at..at + 1);
                self.brackets.push(Bracket {
                    item,
                    position: at,
                    image: at > 0 && bytes[at - 1] == b'!' && self.escaped != at,
                    floor: self.top,
                });
                at + 1
            }
            b']' => self.close(at),
            mark => {
                let length = run(self.source, at, mark);
                let item = self.push(What::Text, at..at + length);
                let (open, close) = sides(self.source, at, mark, length);
                if open || close {
                    let n = self.delimiters.len();
                    self.delimiters.push(Delimiter {
                        mark,
                        item,
                        position: at as i64,
                        length,
                        open,
                        close,
                        prev: self.top,
                        next: None,
                    });
                    match self.top {
                        Some(top) => self.delimiters[top].next = Some(n),
                        None => self.bottom = Some(n),
                    }
                    self.top = Some(n);
                }
                at + length
            }
        }
    }

    /// Backticks up to the next run as long as theirs; without one they are
    /// literal. A space at both ends lets code start with a backtick.
    fn code(&mut self, at: usize) -> usize {
        let length = run(self.source, at, b'`');
        let from = at + length;
        let Some(end) = self.closing_ticks(length, from) else {
            self.push(What::Text, at..from);
            return from;
        };
        let code = &self.source[from..end];
        let spaced = code.len() >= 2 && code.starts_with(' ') && code.ends_with(' ');
        let inset = usize::from(spaced && code.contains(|c: char| c != ' '));
        self.push(What::Code, from + inset..end - inset);
        end + length
    }
    fn closing_ticks(&mut self, length: usize, from: usize) -> Option<usize> {
        let source = self.source;
        let ticks = self.ticks.get_or_insert_with(|| {
            let mut found: HashMap<usize, (Vec<usize>, usize)> = HashMap::new();
            let mut at = 0;
            while let Some(i) = source[at..].find('`') {
                let n = run(source, at + i, b'`');
                found.entry(n).or_default().0.push(at + i);
                at += i + n;
            }
            found
        });
        let (starts, next) = ticks.get_mut(&length)?;
        while starts.get(*next).is_some_and(|&start| start < from) {
            *next += 1;
        }
        starts.get(*next).copied()
    }

    /// A `]` pairs with the nearest `[` still open. With an address in
    /// brackets right after it the two are a link, otherwise both literal.
    fn close(&mut self, at: usize) -> usize {
        let target = |r: &mut Self, open: &Bracket| {
            if open.image || open.position < r.inactive {
                return None;
            }
            r.target(at + 1)
        };
        let found = self.brackets.pop().and_then(|open| {
            let href = target(self, &open)?;
            Some((open, href))
        });
        let Some((open, href)) = found else {
            self.push(What::Text, at..at + 1);
            return at + 1;
        };
        self.emphasis(open.floor);
        // The label is plain: formatting in it is read as its text.
        let label = self.flat(self.items[open.item].next);
        self.items[open.item].next = None;
        self.last = Some(open.item);
        self.inactive = open.position;
        let end = href.end + 1;
        let item = &mut self.items[open.item];
        item.label = if label.chars().all(space) {
            self.source[href.clone()].into()
        } else {
            label
        };
        item.what = What::Link(href);
        end
    }
    fn flat(&self, first: Option<usize>) -> Said {
        let mut text = Said::default();
        let mut resume = vec![];
        let mut at = first;
        loop {
            let Some(n) = at else {
                match resume.pop() {
                    Some(next) => at = next,
                    None => return text,
                }
                continue;
            };
            let item = &self.items[n];
            match item.what {
                What::Styled(_) => {
                    resume.push(item.next);
                    at = item.first;
                    continue;
                }
                What::Link(_) => text.push_str(&item.label),
                _ => text.push_str(&self.source[item.range.clone()]),
            }
            at = item.next;
        }
    }
    /// The address in `(http://…)` at `at`, up to the bracket that balances
    /// its first, without a space or a control character in it.
    fn target(&mut self, at: usize) -> Option<Range<usize>> {
        let source = self.source;
        let rest = source[at..].strip_prefix('(')?;
        let scheme = ["http://", "https://"].into_iter().find(|scheme| {
            rest.get(..scheme.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(scheme))
        })?;
        let parens = self.parens.get_or_insert_with(|| {
            let (mut found, mut open) = (HashMap::new(), vec![]);
            for (i, c) in source.char_indices() {
                match c {
                    '(' => open.push(i),
                    ')' => {
                        if let Some(from) = open.pop() {
                            found.insert(from, i);
                        }
                    }
                    c if c <= ' ' || c == '\u{7f}' || space(c) => open.clear(),
                    _ => {}
                }
            }
            found
        });
        let end = *parens.get(&at)?;
        (end > at + 1 + scheme.len()).then_some(at + 1..end)
    }

    /// Whether `opener` may pair with `closer`, both of one character.
    fn pairs(&self, opener: usize, closer: usize) -> bool {
        let (a, b) = (&self.delimiters[opener], &self.delimiters[closer]);
        match b.mark {
            b'|' => {
                let from = self.items[a.item].range.end;
                let to = self.items[b.item].range.start;
                self.source[from..to].contains(|c: char| !space(c))
            }
            b'~' => true,
            // The rule of three: `*foo**bar*` is one emphasis, not two
            // broken ones.
            _ => {
                !((a.close || b.open)
                    && (a.length + b.length).is_multiple_of(3)
                    && !(a.length.is_multiple_of(3) && b.length.is_multiple_of(3)))
            }
        }
    }
    fn forget(&mut self, n: usize) {
        let (prev, next) = (self.delimiters[n].prev, self.delimiters[n].next);
        match prev {
            Some(prev) => self.delimiters[prev].next = next,
            None => self.bottom = next,
        }
        match next {
            Some(next) => self.delimiters[next].prev = prev,
            None => self.top = prev,
        }
    }
    /// How many characters of its run `n` still holds.
    fn left(&self, n: usize) -> usize {
        self.items[self.delimiters[n].item].range.len()
    }

    /// CommonMark's "process emphasis" above `floor`: each closer, from the
    /// left, pairs with the nearest opener of its character below it, and
    /// what lies between them becomes the span's content. A spoiler takes
    /// only the nearest `||`. Where a closer found nothing, no later one of
    /// its kind looks again.
    fn emphasis(&mut self, floor: Option<usize>) {
        let mut searched: HashMap<(u8, bool, usize), i64> = HashMap::new();
        let ground = floor.map_or(-1, |n| self.delimiters[n].position);
        let mut at = floor.map_or(self.bottom, |n| self.delimiters[n].next);
        while let Some(closer) = at {
            let d = &self.delimiters[closer];
            if !d.close {
                at = d.next;
                continue;
            }
            let mark = d.mark;
            let emphatic = matches!(mark, b'*' | b'_');
            let kind = if emphatic {
                (mark, d.open, d.length % 3)
            } else {
                (mark, false, 0)
            };
            let lowest = searched.get(&kind).map_or(ground, |&at| at.max(ground));
            let mut opener = d.prev;
            while let Some(n) = opener {
                let o = &self.delimiters[n];
                if o.position <= lowest {
                    opener = None;
                    break;
                }
                if o.mark == mark && o.open {
                    if self.pairs(n, closer) {
                        break;
                    }
                    if mark == b'|' {
                        opener = None;
                        break;
                    }
                }
                opener = o.prev;
            }
            let Some(opener) = opener else {
                let d = &self.delimiters[closer];
                let below = d.prev.map_or(-1, |n| self.delimiters[n].position);
                searched.insert(kind, below);
                at = d.next;
                if !d.open {
                    self.forget(closer);
                }
                continue;
            };

            let single = emphatic && (self.left(opener) < 2 || self.left(closer) < 2);
            let used = if single { 1 } else { 2 };
            let style = match mark {
                b'~' => Kind::Strike,
                b'|' => Kind::Spoiler,
                _ if single => Kind::Emphasis,
                _ => Kind::Strong,
            };
            let (from, to) = (self.delimiters[opener].item, self.delimiters[closer].item);
            self.items[from].range.end -= used;
            self.items[to].range.start += used;

            // What lies between the two runs moves into the new span, and
            // the delimiters in it can pair with nothing outside.
            let inside = self.items[from].next.filter(|&n| n != to);
            let n = self.items.len();
            self.items.push(Item {
                what: What::Styled(style),
                range: self.items[from].range.end..self.items[to].range.start,
                label: Said::default(),
                first: inside,
                last: inside.and(self.items[to].prev),
                prev: Some(from),
                next: Some(to),
            });
            if let Some(first) = self.items[n].first {
                self.items[first].prev = None;
            }
            if let Some(last) = self.items[n].last {
                self.items[last].next = None;
            }
            self.items[from].next = Some(n);
            self.items[to].prev = Some(n);
            self.delimiters[opener].next = Some(closer);
            self.delimiters[closer].prev = Some(opener);

            // A run is used up, or a spoiler's down to one `|`.
            let spent = |left: usize| left == 0 || mark == b'|' && left < 2;
            let (opens, closes) = (self.left(opener), self.left(closer));
            if opens == 0 {
                self.remove(from);
            }
            if spent(opens) {
                self.forget(opener);
            }
            if spent(closes) {
                at = self.delimiters[closer].next;
                if closes == 0 {
                    self.remove(to);
                }
                self.forget(closer);
            }
        }
        match floor {
            Some(n) => self.delimiters[n].next = None,
            None => self.bottom = None,
        }
        self.top = floor;
    }

    fn spans(&self, first: Option<usize>, depth: usize) -> Vec<Span> {
        let mut out = vec![];
        let mut at = first;
        while let Some(n) = at {
            let item = &self.items[n];
            let text = || Said::from(&self.source[item.range.clone()]);
            out.push(match &item.what {
                What::Text => Span::Text(text()),
                What::Verbatim => Span::Verbatim(text()),
                What::Code => Span::Code(text()),
                What::Link(href) => Span::Link {
                    href: self.source[href.clone()].into(),
                    label: item.label.clone(),
                },
                What::Styled(_) if depth >= DEEPEST => Span::Verbatim(text()),
                What::Styled(kind) => Span::Styled(*kind, self.spans(item.first, depth + 1)),
            });
            at = item.next;
        }
        out
    }
}
