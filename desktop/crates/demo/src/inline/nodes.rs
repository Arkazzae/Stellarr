//! What a message's words stand for, after the web's `inline.ts` and
//! `messageBody.ts`: the grammar's spans with the addresses, the members and
//! groups called on and the server's emoji found in their text, and the body
//! cut into prose and fenced code.
use super::grammar::{Kind, Said, Span, name, read, space};
use super::*;
use std::collections::{HashMap, HashSet};
use stellarr_client::chat_ops::admin::Callable;

/// The members a name in a message can mean, by lower-cased username, and
/// who the reader is.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct People {
    known: HashMap<String, Person>,
    me: String,
}
#[derive(Debug, PartialEq, Eq)]
struct Person {
    id: String,
    shown: String,
}
impl People {
    pub(crate) fn new(members: &[stellarr_client::Member], me: &str) -> Self {
        let person = |m: &stellarr_client::Member| {
            let person = Person {
                id: m.id.clone(),
                shown: m.display_name.clone(),
            };
            (m.username.to_lowercase(), person)
        };
        Self {
            known: members.iter().map(person).collect(),
            me: me.into(),
        }
    }
    /// The reader is `me`. False when they already were.
    pub(crate) fn meet(&mut self, me: &str) -> bool {
        let new = self.me != me;
        self.me = me.into();
        new
    }
}

/// The bots that answer the reader in the open channel.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Bots(pub Vec<Callable>);
impl Bots {
    /// The one a message calls by `word`, in any case.
    fn named(&self, word: &str) -> Option<&Callable> {
        let named = |bot: &&Callable| bot.mentions && bot.slug.eq_ignore_ascii_case(word);
        // A name has two characters at least.
        self.0.iter().find(named).filter(|bot| bot.slug.len() > 1)
    }
    /// The one that writes as `author`.
    pub(crate) fn of(&self, author: &str) -> Option<&Callable> {
        self.0.iter().find(|bot| bot.author_id == author)
    }
}

/// Who a message calls on with an `@`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Group {
    Everyone,
    Here,
}
/// The group a typed word calls on, in either language and any case.
pub(crate) fn group(word: &str) -> Option<Group> {
    match word.to_lowercase().as_str() {
        "everyone" | "wszyscy" => Some(Group::Everyone),
        "here" | "obecni" => Some(Group::Here),
        _ => None,
    }
}

/// What the words of one message are read with.
#[derive(Clone, Copy, Default)]
pub(super) struct Words<'a> {
    pub emoji: Option<&'a Catalog>,
    pub people: Option<&'a People>,
    pub bots: Option<&'a Bots>,
    /// The groups the server stamped the message as calling on. The word
    /// alone calls nobody: anybody can type it.
    pub everyone: bool,
    pub here: bool,
    /// A webhook or a bot wrote it, not a member. It calls nobody, and a
    /// labelled link shows its address, so no label hides where it leads.
    pub marked: bool,
}
impl Words<'_> {
    fn calls(&self, group: Group) -> bool {
        match group {
            Group::Everyone => self.everyone,
            Group::Here => self.here,
        }
    }
}

pub(super) enum Node {
    Text(Said),
    Code(Said),
    Styled(Kind, Vec<Node>),
    Link {
        href: Said,
        text: Said,
    },
    Mention {
        text: Said,
        /// You, or a group you are in.
        me: bool,
        /// The member's or the bot's name; a group has none.
        shown: Option<String>,
        /// Whose messages the bot's are.
        bot: Option<String>,
    },
    Emoji(Arc<Icon>, String),
}

/* ------------------------------------------------------------- addresses */

/// Where an address starting at the first `h` from `at` on lies in `text`,
/// up to a space or a character that is never raw in one.
fn address(text: &str, mut at: usize) -> Option<Range<usize>> {
    loop {
        let from = at + text.get(at..)?.find("http")?;
        let rest = &text[from..];
        let scheme = ["http://", "https://"]
            .into_iter()
            .find(|scheme| rest.starts_with(scheme));
        if let Some(scheme) = scheme {
            let host = &rest[scheme.len()..];
            let raw = |c: char| space(c) || matches!(c, '<' | '>' | '"' | '\'' | '`');
            let length = host.find(raw).unwrap_or(host.len());
            if length > 0 {
                return Some(from..from + scheme.len() + length);
            }
        }
        at = from + 4;
    }
}
/// How much of `raw` is the address: not the punctuation that ends the
/// sentence, nor a bracket closed but not opened in it. `formatted` leaves
/// out the marks that may close formatting written round it as well.
fn trimmed(raw: &str, formatted: bool) -> usize {
    let count = |c: char| raw.matches(c).count();
    let (mut round, mut square) = (
        count(')').saturating_sub(count('(')),
        count(']').saturating_sub(count('[')),
    );
    let ends = |c: char| match c {
        '.' | ',' | ';' | ':' | '!' | '?' | '…' | '\'' | '"' => true,
        '*' | '_' | '~' | '|' => formatted,
        ')' if round > 0 => {
            round -= 1;
            true
        }
        ']' if square > 0 => {
            square -= 1;
            true
        }
        _ => false,
    };
    raw.trim_end_matches(ends).len()
}
/// The bare addresses of `text`. The grammar reads them as plain text, so
/// the marks inside one stay part of it, while those round it still pair. A
/// `]` ends one, so that it can sit in a link's label.
fn bare(text: &str) -> Vec<Range<usize>> {
    let mut found = vec![];
    let mut at = 0;
    while let Some(r) = address(text, at) {
        at = r.end;
        let raw = &text[r.clone()];
        let raw = &raw[..raw.find(']').unwrap_or(raw.len())];
        let length = trimmed(raw, true);
        if length > 0 {
            found.push(r.start..r.start + length);
        }
    }
    found
}

/* ----------------------------------------------------- names and emoji */

/// Puts what `replace` finds in `text` in its place: it is asked with a
/// place to look from and gives a node with the characters it stands for.
fn found(
    text: &str,
    out: &mut Vec<Node>,
    mut next: impl FnMut(&str, usize) -> Option<(Range<usize>, Node)>,
    mut rest: impl FnMut(&str, &mut Vec<Node>),
) {
    let mut at = 0;
    while let Some((r, node)) = next(text, at) {
        if r.start > at {
            rest(&text[at..r.start], out);
        }
        out.push(node);
        at = r.end;
    }
    if at < text.len() {
        rest(&text[at..], out);
    }
}

/// The first link from `at` on.
fn link(text: &str, at: usize) -> Option<(Range<usize>, Node)> {
    let r = address(text, at)?;
    let href = &text[r.start..r.start + trimmed(&text[r.clone()], false)];
    let node = Node::Link {
        href: href.into(),
        text: href.into(),
    };
    Some((r.start..r.start + href.len(), node))
}

/// The first call on a member, a stamped group or a bot from `at` on. Any
/// other `@word` is ordinary text, as are `mail@example.org` and a longer
/// name. A member has a name before a bot of the same id.
fn mention(text: &str, at: usize, words: Words) -> Option<(Range<usize>, Node)> {
    for (i, _) in text[at..].match_indices('@') {
        let from = at + i;
        let after = &text[from + 1..];
        let word = &after[..after.find(|c: char| !name(c)).unwrap_or(after.len())];
        if text[..from].ends_with(name) || !(2..=32).contains(&word.chars().count()) {
            continue;
        }
        let call = |length: usize, me: bool, shown: Option<&str>, bot: Option<&str>| {
            let r = from..from + 1 + length;
            let node = Node::Mention {
                text: text[r.clone()].into(),
                me,
                shown: shown.map(Into::into),
                bot: bot.map(Into::into),
            };
            Some((r, node))
        };
        let node = |length, me, shown| call(length, me, shown, None);
        if let Some(group) = group(word) {
            if words.calls(group) {
                return node(word.len(), true, None);
            }
            continue;
        }
        if let Some(people) = words.people
            && let Some(person) = people.known.get(&word.to_lowercase())
        {
            return node(word.len(), person.id == people.me, Some(&person.shown));
        }
        // A sentence often ends on a group's word or a bot's id, and a full
        // stop is a character of names: `@wszyscy.` calls the group.
        let bare = word.trim_end_matches('.');
        if let Some(group) = group(bare) {
            if words.calls(group) {
                return node(bare.len(), true, None);
            }
            continue;
        }
        let key = bare.to_lowercase();
        let taken = words.people.is_some_and(|p| p.known.contains_key(&key));
        let bots = words.bots.filter(|_| !taken);
        if let Some(bot) = bots.and_then(|bots| bots.named(bare)) {
            return call(bare.len(), false, Some(&bot.name), Some(&bot.author_id));
        }
    }
    None
}

/// The first of the server's emoji from `at` on, written `:code:`.
fn emoji(text: &str, mut at: usize, icons: &Catalog) -> Option<(Range<usize>, Node)> {
    while let Some(i) = text[at..].find(':') {
        let from = at + i;
        let after = &text[from + 1..];
        let end = after.find(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '_' | '-'));
        at = from + 1;
        let Some(end) = end.filter(|&n| (2..=64).contains(&n) && after[n..].starts_with(':'))
        else {
            continue;
        };
        if let Some(icon) = icons.get(&after[..end]) {
            let node = Node::Emoji(icon.clone(), after[..end].into());
            return Some((from..from + end + 2, node));
        }
        // What was looked at is a code no emoji has, both colons with it.
        at = from + end + 2;
    }
    None
}

/// `text` with the server's emoji in it, and nothing else read.
pub(super) fn with_emoji(text: &str, icons: &Catalog) -> Vec<Node> {
    let mut out = vec![];
    found(text, &mut out, |text, at| emoji(text, at, icons), write);
    out
}
/// Plain text as nodes: links first, names in what is left, emoji in what
/// is left of that.
fn plain(text: &str, words: Words, out: &mut Vec<Node>) {
    let icons = |text: &str, out: &mut Vec<Node>| {
        let find = |text: &str, at| words.emoji.and_then(|icons| emoji(text, at, icons));
        found(text, out, find, write)
    };
    let names = |text: &str, out: &mut Vec<Node>| {
        let find = |text: &str, at| (!words.marked).then(|| mention(text, at, words))?;
        found(text, out, find, icons)
    };
    found(text, out, link, names)
}
/// Text, joined to the text before it.
fn write(text: &str, out: &mut Vec<Node>) {
    match out.last_mut() {
        Some(Node::Text(before)) => before.push_str(text),
        _ => out.push(Node::Text(text.into())),
    }
}

fn nodes(spans: Vec<Span>, words: Words) -> Vec<Node> {
    let mut out = vec![];
    // Neighbouring text is joined before it is looked through, so a `_`
    // that paired with nothing doesn't cut `http://a/b_c` or `@jo_x`.
    let mut text = Said::default();
    for span in spans {
        if let Span::Text(part) = &span {
            text.push_str(part);
            continue;
        }
        plain(&std::mem::take(&mut text), words, &mut out);
        match span {
            Span::Text(_) => {}
            Span::Verbatim(text) => write(&text, &mut out),
            Span::Code(text) => out.push(Node::Code(text)),
            Span::Link { href, label } if words.marked => {
                for part in ["[", label.as_str(), "]("] {
                    write(part, &mut out);
                }
                let text = href.clone();
                out.push(Node::Link { href, text });
                write(")", &mut out);
            }
            Span::Link { href, label } => out.push(Node::Link { href, text: label }),
            Span::Styled(kind, inner) => out.push(Node::Styled(kind, nodes(inner, words))),
        }
    }
    plain(&text, words, &mut out);
    out
}
/// The nodes of a stretch of prose.
pub(super) fn parse(text: &str, words: Words) -> Vec<Node> {
    nodes(read(text, &bare(text)), words)
}

/* ---------------------------------------------------- links with a card */

/// Joins the text on both sides of a link just taken out: the spaces round
/// the gap become one, line breaks are left alone.
fn close_gap(kept: &mut Vec<Node>, text: &str) {
    let blank = [' ', '\t'];
    let tail = text.trim_start_matches(blank);
    let Some(Node::Text(before)) = kept.last_mut() else {
        if !tail.is_empty() {
            kept.push(Node::Text(tail.into()));
        }
        return;
    };
    let spaced = before.ends_with(blank) || tail.len() < text.len();
    let end = before.trim_end_matches(blank).len();
    before.truncate(end);
    if spaced && !before.is_empty() && !tail.is_empty() {
        before.push(' ');
    }
    before.push_str(tail);
}
/// The nodes without the links in `urls`, whose cards stand under the
/// text, and without what that leaves empty.
pub(super) fn without_links(nodes: Vec<Node>, urls: &HashSet<&str>) -> Vec<Node> {
    let mut kept = vec![];
    let mut gap = false;
    for node in nodes {
        let node = match node {
            Node::Styled(kind, inner) => {
                let inner = without_links(inner, urls);
                if inner.is_empty() {
                    gap = true;
                    continue;
                }
                Node::Styled(kind, inner)
            }
            Node::Link { href, .. } if urls.contains(href.as_str()) => {
                gap = true;
                continue;
            }
            node => node,
        };
        match node {
            Node::Text(text) if gap => close_gap(&mut kept, &text),
            node => kept.push(node),
        }
        gap = false;
    }
    if gap && let Some(Node::Text(text)) = kept.last_mut() {
        let end = text.trim_end_matches(space).len();
        text.truncate(end);
    }
    kept.retain(|node| !matches!(node, Node::Text(text) if text.is_empty()));
    kept
}

/* ---------------------------------------------------------------- fences */

/// A part of a body, in order.
pub(super) enum Segment<'a> {
    /// Trimmed and never empty.
    Prose(&'a str),
    Code {
        info: &'a str,
        source: &'a str,
    },
}

fn line_end(text: &str, from: usize) -> usize {
    let end = |c: char| matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}');
    text[from..].find(end).map_or(text.len(), |i| from + i)
}
/// The start of the line after one ending at `end`; past the text after
/// the last.
fn line_after(text: &str, end: usize) -> usize {
    text[end..]
        .chars()
        .next()
        .map_or(text.len() + 1, |c| end + c.len_utf8())
}

/// A body cut into its prose and its fenced blocks: at least three
/// backticks and an info string at the start of a line, up to a line of as
/// many backticks alone. Older messages have more at the start than at the
/// end. A fence that never closes is prose and ends the search, as no later
/// one could close either.
pub(super) fn segments(text: &str) -> Vec<Segment<'_>> {
    let mut out = vec![];
    cut(text, |before, code| {
        let before = before.trim_matches(space);
        if !before.is_empty() {
            out.push(Segment::Prose(before));
        }
        out.extend(code);
    });
    out
}
/// Where each prose of a body is in it.
pub(crate) fn prose(text: &str) -> Vec<Range<usize>> {
    let parts = segments(text).into_iter().filter_map(|part| match part {
        Segment::Prose(part) => Some(part),
        Segment::Code { .. } => None,
    });
    let place = |part: &str| part.as_ptr() as usize - text.as_ptr() as usize;
    parts
        .map(|part| place(part)..place(part) + part.len())
        .collect()
}
/// How much of `text` stands outside its fenced blocks, in UTF-16 units.
pub(crate) fn outside_fences(text: &str) -> usize {
    let mut units = 0;
    cut(text, |before, _| units += before.encode_utf16().count());
    units
}
/// Gives `each` what stands before every fenced block, with the block, and
/// what stands after the last.
fn cut<'a>(text: &'a str, mut each: impl FnMut(&'a str, Option<Segment<'a>>)) {
    let alone = |r: Range<usize>| text[r].trim_matches([' ', '\t']).is_empty();
    // Where the last line of each longer run alone is.
    let mut closings: Option<HashMap<usize, usize>> = None;
    let mut cursor = 0;
    let mut line = 0;
    'body: while line < text.len() {
        let info_end = line_end(text, line);
        if !text[line..].starts_with("```") || !text[info_end..].starts_with('\n') {
            line = line_after(text, info_end);
            continue;
        }
        let ticks = |at: usize| {
            text.as_bytes()[at..]
                .iter()
                .take_while(|&&b| b == b'`')
                .count()
        };
        let mut length = ticks(line);
        if length > 3 {
            let closings = closings.get_or_insert_with(|| {
                let mut found = HashMap::new();
                let mut at = 0;
                while at < text.len() {
                    let (end, n) = (line_end(text, at), ticks(at));
                    if n > 3 && alone(at + n..end) {
                        found.insert(n, at);
                    }
                    at = line_after(text, end);
                }
                found
            });
            if closings.get(&length).is_none_or(|&at| at <= line) {
                length = 3;
            }
        }
        let marker = &text[line..line + length];
        let start = info_end + 1;
        let mut closing = start;
        let end = loop {
            let end = line_end(text, closing);
            if text[closing..end].starts_with(marker) && alone(closing + length..end) {
                break end;
            }
            closing = line_after(text, end);
            if closing > text.len() {
                break 'body;
            }
        };
        // The line break before the closing fence is on neither side.
        let source = &text[start..closing];
        let code = Segment::Code {
            info: text[line + length..info_end].trim_matches(space),
            source: source.strip_suffix('\n').unwrap_or(source),
        };
        each(&text[cursor..line], Some(code));
        cursor = end;
        line = line_after(text, end);
    }
    each(&text[cursor..], None)
}

/// Whether the body calls on `username` as the transcript would show it: a
/// name in code, in a link's label or in an address calls nobody, and a
/// group's word is nobody's name.
pub(super) fn calls(content: &str, username: &str) -> bool {
    if !content.contains('@') || group(username).is_some() {
        return false;
    }
    let person = Person {
        id: String::new(),
        shown: String::new(),
    };
    let people = People {
        known: HashMap::from([(username.to_lowercase(), person)]),
        me: String::new(),
    };
    let words = Words {
        people: Some(&people),
        ..Words::default()
    };
    fn any(nodes: &[Node]) -> bool {
        nodes.iter().any(|node| match node {
            Node::Mention { .. } => true,
            Node::Styled(_, inner) => any(inner),
            _ => false,
        })
    }
    segments(content)
        .iter()
        .any(|segment| matches!(segment, Segment::Prose(text) if any(&parse(text, words))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// The cases the web's parser and the server's reader of mentions are
    /// held to as well.
    const CONTRACT: &str =
        include_str!("../../../../../web/src/stellarr/lib/messages/message-syntax.json");

    fn shape(nodes: &[Node]) -> Value {
        let one = |node: &Node| match node {
            Node::Text(text) => json!({ "text": text.as_str() }),
            Node::Code(text) => json!({ "code": text.as_str() }),
            Node::Link { href, text } => {
                json!({ "link": { "href": href.as_str(), "text": text.as_str() } })
            }
            Node::Mention { text, .. } => json!({ "mention": text.as_str() }),
            Node::Emoji(_, code) => json!({ "emoji": code }),
            Node::Styled(kind, inner) => {
                let kind = match kind {
                    Kind::Strong => "strong",
                    Kind::Emphasis => "emphasis",
                    Kind::Strike => "strike",
                    Kind::Spoiler => "spoiler",
                };
                json!({ kind: shape(inner) })
            }
        };
        nodes.iter().map(one).collect()
    }
    fn people(names: &[&str]) -> People {
        let person = |name: &&str| {
            let person = Person {
                id: (*name).into(),
                shown: format!("{name} shown"),
            };
            ((*name).to_owned(), person)
        };
        People {
            known: names.iter().map(person).collect(),
            me: String::new(),
        }
    }

    #[test]
    fn messages_read_as_the_shared_contract_says() {
        let contract: Value = serde_json::from_str(CONTRACT).unwrap();
        let members = contract["members"].as_array().unwrap();
        let members: Vec<_> = members.iter().map(|m| m.as_str().unwrap()).collect();
        let known = people(&members);
        let words = Words {
            people: Some(&known),
            ..Words::default()
        };
        let cases = contract["messages"].as_array().unwrap();
        assert!(cases.len() > 30);
        for case in cases {
            let (name, content) = (&case["name"], case["content"].as_str().unwrap());
            assert_eq!(shape(&parse(content, words)), case["inline"], "{name}");
            let called = case["mentions"].as_array().unwrap();
            for member in &members {
                assert_eq!(
                    calls(content, member),
                    called.contains(&json!(member.to_uppercase())),
                    "{name}: {member}"
                );
            }
        }
    }

    #[test]
    fn a_groups_word_calls_only_where_the_server_stamped_it() {
        let known = people(&["ada", "wszyscy."]);
        let read = |text: &str, everyone, here| {
            let words = Words {
                people: Some(&known),
                everyone,
                here,
                ..Words::default()
            };
            shape(&parse(text, words))
        };
        assert_eq!(
            read("@Everyone i @obecni", true, false),
            json!([{ "mention": "@Everyone" }, { "text": " i @obecni" }])
        );
        assert_eq!(
            read("Hej @here...", false, true),
            json!([{ "text": "Hej " }, { "mention": "@here" }, { "text": "..." }])
        );
        // A member may be called so, and a longer name is another one.
        assert_eq!(
            read("@wszyscy. @wszyscy.x", true, true),
            json!([{ "mention": "@wszyscy." }, { "text": " @wszyscy.x" }])
        );
        assert!(!calls("@everyone", "everyone"));
    }

    #[test]
    fn a_bots_words_call_nobody_and_show_where_a_label_leads() {
        let known = people(&["ada"]);
        let words = Words {
            people: Some(&known),
            everyone: true,
            marked: true,
            ..Words::default()
        };
        assert_eq!(
            shape(&parse(
                "**@ada** @everyone [bank](https://zly.example)",
                words
            )),
            json!([
                { "strong": [{ "text": "@ada" }] },
                { "text": " @everyone [bank](" },
                { "link": { "href": "https://zly.example", "text": "https://zly.example" } },
                { "text": ")" }
            ])
        );
    }

    #[test]
    fn a_link_with_a_card_leaves_no_gap() {
        let without = |text: &str| {
            let urls = HashSet::from(["https://a.example/x"]);
            shape(&without_links(parse(text, Words::default()), &urls))
        };
        assert_eq!(without("https://a.example/x"), json!([]));
        assert_eq!(
            without("Zobacz  https://a.example/x  tutaj"),
            json!([{ "text": "Zobacz tutaj" }])
        );
        assert_eq!(
            without("Zobacz: https://a.example/x \ntutaj"),
            json!([{ "text": "Zobacz: \ntutaj" }])
        );
        assert_eq!(
            without("**https://a.example/x** https://b.example"),
            json!([{ "link": { "href": "https://b.example", "text": "https://b.example" } }])
        );
        assert_eq!(
            without("Zobacz https://a.example/x"),
            json!([{ "text": "Zobacz" }])
        );
    }

    #[test]
    fn fences_cut_the_body_as_the_web_cuts_it() {
        let cut = |text: &str| {
            let one = |segment: &Segment| match segment {
                Segment::Prose(text) => json!(text),
                Segment::Code { info, source } => json!([info, source]),
            };
            segments(text).iter().map(one).collect::<Value>()
        };
        let cases = [
            (
                "a\n```rust\nlet x;\n\n```  \n b",
                json!(["a", ["rust", "let x;\n"], "b"]),
            ),
            ("```\n```", json!([["", ""]])),
            ("```js main.js\nx\n```", json!([["js main.js", "x"]])),
            ("````\n```\nx\n````", json!([["", "```\nx"]])),
            // More backticks at the start than at the end, from before.
            ("`````\nx\n```\ny", json!([["``", "x"], "y"])),
            ("```x```", json!(["```x```"])),
            ("```\nx", json!(["```\nx"])),
            ("```\nx\n```y\n", json!(["```\nx\n```y"])),
            (" ```\nx\n ```", json!(["```\nx\n ```"])),
        ];
        for (text, shape) in cases {
            assert_eq!(cut(text), shape, "{text:?}");
        }
    }
}
