use super::*;
use stellarr_client::chat_ops::safe_link;

// ProfileBio consumes a single level of markup. Status accepts emoji only.
pub(crate) struct Profile {
    parts: Vec<Prose>,
    column: u32,
}
fn token(t: &str) -> Option<(&str, Style, Option<String>, usize)> {
    let mut st = Style::default();
    if t.starts_with('*') {
        for mark in ["**", "*"] {
            if let Some(body) = t.strip_prefix(mark)
                && let Some(n) = body.find(['*', '\n'])
                && n > 0
                && body[n..].starts_with(mark)
            {
                st.strong = mark == "**";
                st.italic = !st.strong;
                return Some((&body[..n], st, None, n + 2 * mark.len()));
            }
        }
    }
    if let Some(rest) = t.strip_prefix('[')
        && let Some(n) = rest.find([']', '\n'])
        && n > 0
        && let Some(href) = rest[n..].strip_prefix("](")
        && url(href)
        && let Some(m) = href.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | ')'))
        && href[m..].starts_with(')')
    {
        return Some((&rest[..n], st, Some(safe_link(&href[..m])?), n + m + 4));
    }
    if url(t) {
        let raw = t
            .split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '\u{60}'))
            .next()?;
        let mut parens = raw
            .matches(')')
            .count()
            .saturating_sub(raw.matches('(').count());
        let mut squares = raw
            .matches(']')
            .count()
            .saturating_sub(raw.matches('[').count());
        let link = raw.trim_end_matches(|c| match c {
            ')' if parens > 0 => {
                parens -= 1;
                true
            }
            ']' if squares > 0 => {
                squares -= 1;
                true
            }
            '.' | ',' | ';' | ':' | '!' | '?' | '…' => true,
            _ => false,
        });
        return Some((link, st, Some(safe_link(link)?), link.len()));
    }
    None
}
impl Profile {
    pub(crate) fn new(
        column: u32,
        icons: &Catalog,
        status: Option<&str>,
        bio: Option<&str>,
        call: Option<&str>,
    ) -> Self {
        let mut parts = vec![];
        for (i, text) in [status, bio, call].into_iter().enumerate() {
            let Some(text) = text.filter(|s| !s.trim().is_empty()) else {
                continue;
            };
            let text = &text[..text.floor_char_boundary(4096)];
            let mut p = Prose::default();
            let mut start = 0;
            if i == 1 {
                for (j, _) in text.match_indices(['*', '[', 'h']) {
                    if j >= start
                        && let Some((label, style, href, n)) = token(&text[j..])
                    {
                        p.push(&text[start..j], Style::default(), None);
                        p.push(label, style, href);
                        start = j + n;
                    }
                }
            }
            p.push(&text[start..], Style::default(), None);
            if i != 2 {
                p.replace_emoji(icons, i == 1)
            }
            parts.push(p);
        }
        Self { parts, column }
    }
    pub(crate) fn height(&self) -> u32 {
        self.parts
            .iter()
            .map(|p| p.lines(Face::regular(14), self.column).count() as u32 * 26)
            .sum()
    }
    pub(crate) fn layout(
        &self,
        x: i32,
        y: i32,
        surface: Option<&mut Surface>,
        pointer: Option<(i32, i32)>,
    ) -> Option<String> {
        let mut canvas = Canvas {
            x,
            y,
            column: self.column,
            style: Type {
                size: 14,
                leading: 26,
                pad: 0,
                block: 0,
                gap: 0,
                narrow: false,
                coarse: false,
            },
            surface,
            pointer,
            hit: None,
        };
        for p in &self.parts {
            canvas.prose(p, &[])
        }
        match canvas.hit {
            Some(Hit::Link(url)) => Some(url),
            _ => None,
        }
    }
}
