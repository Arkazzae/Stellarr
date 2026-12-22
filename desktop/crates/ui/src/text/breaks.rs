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

/// Where the last line that ends before byte `i` of `line` ends: in the word
/// the character at `i` belongs to, or at `space`, the last one before it.
/// Read only when a line is full, and no further than `i`.
pub(super) fn last(line: &str, space: Option<usize>, i: usize) -> Option<usize> {
    let from = space.map_or(0, |at| at + 1);
    let to = i + line[i..].chars().next().map_or(0, char::len_utf8);
    let word = &line[from..to];
    if whole(word) {
        return space;
    }
    let within = breaks(word).last();
    within.map(|at| from + at).or(space)
}

/// Whether the bytes of a word alone tell that no line may end in it, as they
/// do for nearly every one: letters and digits, or ASCII without the marks
/// [ascii] asks about.
fn whole(word: &str) -> bool {
    const LETTER: u8 = 1;
    const MARK: u8 = 2;
    const ASK: u8 = 4;
    const KINDS: [u8; 256] = {
        let mut kinds = [ASK; 256];
        let mut byte = 0;
        while byte < 256 {
            kinds[byte] = match byte as u8 {
                b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z' => 0,
                b'-' | b'?' | b'(' | b'<' | b'[' | b'{' => ASK,
                b'!'..=b'~' => MARK,
                // The rest of Latin, Greek and Cyrillic, and what follows
                // the first byte of any letter.
                0x80..=0xbf | 0xc3..=0xc8 | 0xce..=0xd3 => LETTER,
                _ => ASK,
            };
            byte += 1;
        }
        kinds
    };
    let kinds = word.bytes().fold(0, |all, byte| all | KINDS[byte as usize]);
    kinds & ASK == 0 && kinds != LETTER | MARK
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

    #[test]
    fn a_word_told_by_its_bytes_has_no_place() {
        for word in [
            "wzgórze",
            "ŹDŹBŁO",
            "20:30",
            "https://a.b/c",
            "Привіт",
            "Ωμέγα",
        ] {
            assert!(whole(word) && breaks(word).next().is_none(), "{word}");
        }
        // Each pair of what the web's font draws and some it does not.
        let known = include_str!("characters.txt").chars().filter(|&c| c != ' ');
        let known: Vec<char> = known.chain("Жя字🙂\u{ad}\u{5be}ب".chars()).collect();
        for a in &known {
            for b in &known {
                let word = format!("a{a}{b}");
                assert!(!whole(&word) || breaks(&word).next().is_none(), "{word}");
                let i = word.len() - b.len_utf8();
                assert_eq!(last(&word, None, i), breaks(&word).last(), "{word}");
            }
        }
    }
}
