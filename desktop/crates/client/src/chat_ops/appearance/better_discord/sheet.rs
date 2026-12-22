//! A theme's stylesheets as one tree of tokens: every import in its place,
//! every picture's address made absolute, every other address taken out.
use super::{LIMIT, net::Shelf};
use cssparser::{ParseError, Parser, Token};
use std::{collections::HashMap, pin::Pin, sync::Arc};
use tokio::task::spawn_blocking;
use url::Url;

/// How deep imports may nest: the theme, its build, what that imports.
const LEVELS: usize = 4;
const SHEETS: usize = 16;
/// How deep brackets may nest. Deeper ones count as broken.
const DEPTH: usize = 48;
const RASTER: [&str; 6] = [".jpg", ".jpeg", ".png", ".webp", ".gif", ".avif"];
/// Shorter embedded pictures are textures and icons, not wallpapers.
const EMBEDDED: usize = 1024;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Part {
    Word(Arc<str>),
    /// `@name`, in lower case.
    At(Arc<str>),
    /// `#name`, and whether it can be an id.
    Hash(Arc<str>, bool),
    Text(Arc<str>),
    /// A picture's address.
    Url(Arc<str>),
    Number(f64),
    Percent(f64),
    Unit(f64, Arc<str>),
    Sign(char),
    Space,
    /// A function by its name in lower case.
    Call(Arc<str>, Vec<Part>),
    Round(Vec<Part>),
    Square(Vec<Part>),
    Curly(Vec<Part>),
    /// What no value may contain, such as a bracket without its pair.
    Broken,
}
impl Part {
    pub fn is_word(&self, word: &str) -> bool {
        matches!(self, Self::Word(text) if text.eq_ignore_ascii_case(word))
    }
    pub fn is_import(&self) -> bool {
        matches!(self, Self::At(name) if &**name == "import")
    }
    pub fn inner(&self) -> Option<&[Self]> {
        match self {
            Self::Call(_, inner)
            | Self::Round(inner)
            | Self::Square(inner)
            | Self::Curly(inner) => Some(inner),
            _ => None,
        }
    }
}

pub(super) fn trim(mut parts: &[Part]) -> &[Part] {
    while let [Part::Space, rest @ ..] = parts {
        parts = rest;
    }
    while let [rest @ .., Part::Space] = parts {
        parts = rest;
    }
    parts
}
/// The parts without the spaces between them.
pub(super) fn solid(parts: &[Part]) -> Vec<&Part> {
    parts.iter().filter(|part| **part != Part::Space).collect()
}
pub(super) fn commas(parts: &[Part]) -> impl Iterator<Item = &[Part]> {
    parts.split(|part| *part == Part::Sign(',')).map(trim)
}

pub(super) fn read(css: &str) -> Vec<Part> {
    let css = repaired(css.trim_start_matches('\u{feff}'));
    let mut input = Parser::new(&css);
    // The depth is counted here, where a block too deep is skipped whole.
    input.set_nested_block_limit(0);
    parts(&mut input, 0)
}
fn parts(input: &mut Parser<'_>, depth: usize) -> Vec<Part> {
    let mut out = Vec::new();
    while let Ok(token) = input.next_including_whitespace().cloned() {
        let part = match token {
            Token::Ident(text) => Part::Word(Arc::from(&*text)),
            Token::AtKeyword(text) => Part::At(lower(&text)),
            Token::Hash(text) => Part::Hash(Arc::from(&*text), false),
            Token::IDHash(text) => Part::Hash(Arc::from(&*text), true),
            Token::QuotedString(text) => Part::Text(Arc::from(&*text)),
            Token::UnquotedUrl(text) => Part::Url(Arc::from(&*text)),
            Token::Delim(sign) => Part::Sign(sign),
            Token::Number { value, .. } => Part::Number(exact(value)),
            Token::Percentage {
                unit_value,
                int_value,
                ..
            } => Part::Percent(int_value.map_or_else(|| exact(unit_value) * 100., f64::from)),
            Token::Dimension { value, unit, .. } => Part::Unit(exact(value), lower(&unit)),
            Token::WhiteSpace(_) | Token::Comment(_) if out.last() == Some(&Part::Space) => {
                continue;
            }
            Token::WhiteSpace(_) | Token::Comment(_) => Part::Space,
            Token::Colon => Part::Sign(':'),
            Token::Semicolon => Part::Sign(';'),
            Token::Comma => Part::Sign(','),
            Token::IncludeMatch => double(&mut out, '~'),
            Token::DashMatch => double(&mut out, '|'),
            Token::PrefixMatch => double(&mut out, '^'),
            Token::SuffixMatch => double(&mut out, '$'),
            Token::SubstringMatch => double(&mut out, '*'),
            Token::CDO | Token::CDC => continue,
            Token::Function(name) => match nested(input, depth) {
                Some(inner) => call(lower(&name), inner),
                None => Part::Broken,
            },
            Token::ParenthesisBlock => nested(input, depth).map_or(Part::Broken, Part::Round),
            Token::SquareBracketBlock => nested(input, depth).map_or(Part::Broken, Part::Square),
            Token::CurlyBracketBlock => nested(input, depth).map_or(Part::Broken, Part::Curly),
            Token::BadUrl(_)
            | Token::BadString(_)
            | Token::CloseParenthesis
            | Token::CloseSquareBracket
            | Token::CloseCurlyBracket => Part::Broken,
        };
        out.push(part);
    }
    out
}
fn nested(input: &mut Parser<'_>, depth: usize) -> Option<Vec<Part>> {
    if depth == DEPTH {
        return None;
    }
    input
        .parse_nested_block(|block| Ok::<_, ParseError<()>>(parts(block, depth + 1)))
        .ok()
}
/// The `=` of a two-character sign, after its first character.
fn double(out: &mut Vec<Part>, sign: char) -> Part {
    out.push(Part::Sign(sign));
    Part::Sign('=')
}
fn call(name: Arc<str>, inner: Vec<Part>) -> Part {
    match trim(&inner).first() {
        Some(Part::Text(address)) if &*name == "url" => Part::Url(address.clone()),
        _ => Part::Call(name, inner),
    }
}
fn lower(text: &str) -> Arc<str> {
    text.to_ascii_lowercase().into()
}
/// The number as it was written: 0.4, not the 0.4000000059604645 it widens to.
fn exact(value: f32) -> f64 {
    value.to_string().parse().unwrap_or(f64::from(value))
}

/// The text with its comments, strings and escapes blanked, byte for byte.
fn code(css: &str) -> Vec<u8> {
    let mut code = css.as_bytes().to_vec();
    let mut at = 0;
    while at < code.len() {
        let end = match code[at] {
            b'/' if code.get(at + 1) == Some(&b'*') => css.as_bytes()[at + 2..]
                .windows(2)
                .position(|pair| pair == b"*/")
                .map_or(code.len(), |found| at + 2 + found + 2),
            quote @ (b'"' | b'\'') => match closing(&code[at + 1..], quote) {
                Some(found) => at + 1 + found + 1,
                None => {
                    at += 1;
                    continue;
                }
            },
            b'\\' => (at + 2).min(code.len()),
            _ => {
                at += 1;
                continue;
            }
        };
        code[at..end].fill(b' ');
        at = end;
    }
    code
}
/// Where a string that began before `code` closes on its line.
fn closing(code: &[u8], quote: u8) -> Option<usize> {
    let mut at = 0;
    while let Some(&byte) = code.get(at) {
        match byte {
            b'\\' => at += 1,
            b'\n' | b'\r' | 0x0c => return None,
            _ if byte == quote => return Some(at),
            _ => {}
        }
        at += 1;
    }
    None
}
/// The sheet without the stray quote of `[class*=sidebar_"]`, which would
/// swallow the rules after it.
fn repaired(css: &str) -> String {
    let code = code(css);
    let mut out = String::with_capacity(css.len());
    let mut at = 0;
    for (open, _) in code.iter().enumerate().filter(|(_, byte)| **byte == b'[') {
        if let Some(quote) = stray(&code[open + 1..]) {
            let quote = open + 1 + quote;
            out.push_str(&css[at..quote]);
            at = quote + 1;
        }
    }
    out.push_str(&css[at..]);
    out
}
/// Where the quote stands in `class*=name"]`.
fn stray(code: &[u8]) -> Option<usize> {
    let skip = |at: usize, test: fn(&u8) -> bool| {
        at + code[at..].iter().take_while(|byte| test(byte)).count()
    };
    let space = |byte: &u8| byte.is_ascii_whitespace();
    let word = |byte: &u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-');
    let start = skip(0, space);
    let end = skip(start, word);
    if !matches!(
        code[start..end].to_ascii_lowercase().as_slice(),
        b"class" | b"id"
    ) {
        return None;
    }
    let mut at = skip(end, space);
    if matches!(code.get(at), Some(b'*' | b'^' | b'$' | b'|' | b'~')) {
        at += 1;
    }
    if code.get(at) != Some(&b'=') {
        return None;
    }
    let value = skip(at + 1, space);
    let quote = skip(value, word);
    if quote == value || !matches!(code.get(quote), Some(b'"' | b'\'')) {
        return None;
    }
    (code.get(skip(quote + 1, space)) == Some(&b']')).then_some(quote)
}

/// The picture an address in a sheet names, when it can be a wallpaper.
fn wallpaper(address: &str, base: Option<&Url>) -> Option<Arc<str>> {
    if address.starts_with("data:") {
        let raster = ["png", "jpeg", "webp"]
            .iter()
            .any(|kind| address[5..].starts_with(&format!("image/{kind};base64,")));
        return (raster && address.len() >= EMBEDDED).then(|| address.into());
    }
    let url = resolve(address, base).filter(|url| url.scheme() == "https")?;
    let raster = url
        .as_str()
        .to_ascii_lowercase()
        .split(['?', '#'])
        .any(|piece| RASTER.iter().any(|end| piece.ends_with(end)));
    raster.then(|| url.as_str().into())
}
fn resolve(address: &str, base: Option<&Url>) -> Option<Url> {
    Url::options().base_url(base).parse(address).ok()
}
/// Makes picture addresses absolute and leaves nothing of any other.
fn settle(part: &mut Part, base: Option<&Url>) {
    let next = match part {
        Part::Url(address) => wallpaper(address, base).map(Part::Url),
        Part::Call(name, _) if name.ends_with("image-set") => None,
        Part::Call(_, inner) | Part::Round(inner) | Part::Square(inner) | Part::Curly(inner) => {
            for part in inner {
                settle(part, base);
            }
            return;
        }
        _ => return,
    };
    *part = next.unwrap_or_else(|| Part::Word("none".into()));
}

/// The custom properties named anywhere in a sheet, in order.
pub(super) fn custom_names(parts: &[Part]) -> Vec<&str> {
    let mut names = Vec::new();
    collect(parts, &mut names);
    names
}
fn collect<'a>(parts: &'a [Part], names: &mut Vec<&'a str>) {
    for (at, part) in parts.iter().enumerate() {
        match part {
            Part::Word(name)
                if name.starts_with("--")
                    && trim(&parts[at + 1..]).first() == Some(&Part::Sign(':')) =>
            {
                names.push(name);
            }
            _ => collect(part.inner().unwrap_or_default(), names),
        }
    }
}
/// Whether a sheet has the class selector anywhere.
pub(super) fn mentions(parts: &[Part], class: &str) -> bool {
    parts
        .windows(2)
        .any(|pair| matches!(pair, [Part::Sign('.'), Part::Word(name)] if name.starts_with(class)))
        || parts
            .iter()
            .any(|part| part.inner().is_some_and(|inner| mentions(inner, class)))
}

/// Reads a theme with the sheets it imports.
pub(super) struct Reading<'a> {
    shelf: &'a Shelf<'a>,
    kept: HashMap<String, Option<Arc<Sheet>>>,
    total: usize,
    /// Imports left out.
    pub skipped: usize,
    /// Families asked of Google Fonts, which is never fetched.
    pub fonts: Vec<String>,
}
#[derive(Clone, Debug)]
pub(super) struct Sheet {
    pub text: String,
    /// Where it came from in the end.
    pub url: Url,
}
type Expanded<'a> = Pin<Box<dyn Future<Output = Vec<Part>> + Send + 'a>>;
impl<'a> Reading<'a> {
    pub fn new(shelf: &'a Shelf<'a>, total: usize) -> Self {
        Self {
            shelf,
            kept: HashMap::new(),
            total,
            skipped: 0,
            fonts: Vec::new(),
        }
    }
    pub async fn whole(&mut self, text: String, base: Option<Url>) -> Vec<Part> {
        let above = base.iter().map(Url::to_string).collect();
        self.expand(text, base, above, 0).await
    }
    fn expand(
        &mut self,
        text: String,
        base: Option<Url>,
        above: Vec<String>,
        level: usize,
    ) -> Expanded<'_> {
        Box::pin(async move {
            let parts = spawn_blocking(move || read(&text)).await;
            let mut parts = parts.unwrap_or_default().into_iter();
            let mut out = Vec::with_capacity(parts.len());
            while let Some(mut part) = parts.next() {
                if !part.is_import() {
                    settle(&mut part, base.as_ref());
                    out.push(part);
                    continue;
                }
                let mut rule = Vec::new();
                for part in parts.by_ref() {
                    if part == Part::Sign(';') {
                        break;
                    }
                    let block = matches!(part, Part::Curly(_));
                    rule.push(part);
                    // An import that lacks its semicolon takes the next rule
                    // with it, as in a browser.
                    if block {
                        rule.clear();
                        break;
                    }
                }
                let mut rule = rule.into_iter().skip_while(|part| *part == Part::Space);
                let Some(Part::Url(address) | Part::Text(address)) = rule.next() else {
                    continue;
                };
                let Some(sheet) = self.import(&address, base.as_ref(), &above, level).await else {
                    continue;
                };
                let mut above = above.clone();
                above.extend(sheet.0);
                let inner = self
                    .expand(
                        sheet.1.text.clone(),
                        Some(sheet.1.url.clone()),
                        above,
                        level + 1,
                    )
                    .await;
                out.extend(placed(trim(&rule.collect::<Vec<_>>()), inner));
            }
            out
        })
    }
    /// The sheet an import names, with the addresses it goes by.
    async fn import(
        &mut self,
        address: &str,
        base: Option<&Url>,
        above: &[String],
        level: usize,
    ) -> Option<([String; 2], Arc<Sheet>)> {
        let url = resolve(address.trim(), base);
        if let Some(url) = url.as_ref()
            && url.host_str() == Some("fonts.googleapis.com")
        {
            self.fonts.extend(families(url));
            return None;
        }
        // Counted as left out until it is taken.
        self.skipped += 1;
        let url = url.filter(|url| url.scheme() == "https")?;
        let asked = url.to_string();
        if level >= LEVELS || above.contains(&asked) {
            return None;
        }
        let sheet = match self.kept.get(&asked) {
            Some(sheet) => sheet.clone(),
            None if self.kept.len() >= SHEETS => None,
            None => {
                let sheet = self.shelf.sheet(&url).await.map(Arc::new);
                self.kept.insert(asked.clone(), sheet.clone());
                sheet
            }
        }?;
        let found = sheet.url.to_string();
        if above.contains(&found) || self.total + sheet.text.len() > LIMIT {
            return None;
        }
        self.total += sheet.text.len();
        self.skipped -= 1;
        Some(([asked, found], sheet))
    }
}
/// The families a Google Fonts address asks for.
fn families(url: &Url) -> Vec<String> {
    url.query_pairs()
        .filter(|(key, _)| key == "family")
        .flat_map(|(_, value)| {
            let families = value
                .split('|')
                .filter_map(|family| family.split(':').next());
            families
                .map(|family| family.trim().to_owned())
                .collect::<Vec<_>>()
        })
        .filter(|family| !family.is_empty())
        .collect()
}
/// An imported sheet under the conditions its import sets: `layer`,
/// `supports(…)`, then a media query.
fn placed(mut condition: &[Part], inner: Vec<Part>) -> Vec<Part> {
    let mut around = Vec::new();
    match condition {
        [part, rest @ ..] if part.is_word("layer") => {
            around.push((Part::At("layer".into()), Vec::new()));
            condition = trim(rest);
        }
        [Part::Call(name, layer), rest @ ..] if &**name == "layer" => {
            around.push((Part::At("layer".into()), layer.clone()));
            condition = trim(rest);
        }
        _ => {}
    }
    if let [Part::Call(name, test), rest @ ..] = condition
        && &**name == "supports"
    {
        around.push((Part::At("supports".into()), vec![Part::Round(test.clone())]));
        condition = trim(rest);
    }
    if !condition.is_empty() {
        around.push((Part::At("media".into()), condition.to_vec()));
    }
    let group = vec![Part::At("import".into()), Part::Curly(inner)];
    around
        .into_iter()
        .rev()
        .fold(group, |group, (name, prelude)| {
            let mut out = vec![name, Part::Space];
            out.extend(prelude);
            out.push(Part::Curly(group));
            out
        })
}
