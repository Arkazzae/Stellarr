//! Where a line may end, as Chrome decides it: between two ASCII
//! characters by a table of its own, which lets a long address break after
//! a hyphen or a question mark but not after a slash, and by Unicode's
//! rules everywhere else.
use unicode_linebreak::{BreakOpportunity, linebreaks};

/// Whether a line may end between two ASCII characters, neither a space.
/// `before` is the character in front of `a`, for the digits a hyphen may
/// be the minus sign of.
fn ascii(before: Option<char>, a: char, b: char) -> bool {
    let word = |c: char| c.is_ascii_alphanumeric();
    match a {
        '-' if b.is_ascii_digit() => before.is_some_and(word),
        '-' => !matches!(
            b,
            '!' | '$' | ')' | ',' | '.' | '/' | ':' | ';' | '?' | ']' | '}'
        ),
        '?' => !matches!(
            b,
            '!' | '"' | '\'' | ')' | ',' | '.' | '/' | ':' | ';' | '?' | ']' | '}'
        ),
        '$' | '\'' | '(' | '/' | '<' | '@' | '[' | '^' | '_' | '`' | '{' => false,
        _ => !word(a) && matches!(b, '(' | '<' | '[' | '{'),
    }
}

/// Letters no rule breaks between: ASCII's letters and digits and the rest
/// of Latin.
fn plain(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '\u{c0}'..='\u{24f}') && c.is_alphabetic()
}

/// The bytes of `text` a new line may start at, line breaks aside: after a
/// run of spaces and wherever else Chrome lets a line end.
pub fn breaks(text: &str) -> impl Iterator<Item = usize> {
    let mut unicode = None;
    let mut last: (Option<char>, Option<char>) = (None, None);
    text.char_indices().filter_map(move |(i, c)| {
        let (before, a) = last;
        last = (a, Some(c));
        let a = a?;
        let may = if matches!(c, ' ' | '\t' | '\n' | '\r') || matches!(a, '\n' | '\r') {
            false
        } else if matches!(a, ' ' | '\t') {
            true
        } else if a.is_ascii() && c.is_ascii() {
            ascii(before, a, c)
        } else if plain(a) && plain(c) {
            false
        } else {
            let found = unicode.get_or_insert_with(|| linebreaks(text).peekable());
            while found.next_if(|&(at, _)| at < i).is_some() {}
            found.peek() == Some(&(i, BreakOpportunity::Allowed))
        };
        may.then_some(i)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `text` with a mark at every place a new line may start.
    fn marked(text: &str) -> String {
        let mut out = text.to_owned();
        for i in breaks(text).collect::<Vec<_>>().into_iter().rev() {
            out.insert(i, '¦');
        }
        out
    }

    /// Measured in Chrome with `white-space: pre-wrap` on a box of no width.
    #[test]
    fn lines_end_where_chrome_ends_them() {
        for shown in [
            "a–¦b",
            "a¦—¦b",
            "a…¦b",
            "a ¦— ¦b",
            "漢¦字、¦漢¦字。¦漢",
            "abc¦漢¦字¦abc",
            "a¦🙂¦🙂¦b",
            "!¦🙂",
            "🙂!",
            "wysoko-¦wydajny",
            "2026-¦11-¦01",
            "-5 ¦-¦x",
            "a-¦-¦b",
            "a-¦(b",
            "https://a.b/c-¦d?¦e=f&g=h/i_j#k",
            "„a”",
            "a/b/c",
            "(a)¦(b)",
            "a,b;c 50%x a@b.pl ok!!!".replace(' ', " ¦").as_str(),
            "ąę-¦żó",
            "ąę/¦żó",
            "ż?¦a",
            "a·b",
            "5 ¦€",
            "a\u{a0}b",
            "[x]¦(y)",
            "ab.cd...ef",
        ] {
            assert_eq!(marked(&shown.replace('¦', "")), shown);
        }
    }
}
