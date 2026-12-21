//! People by name in the order of the interface's language, as the web's
//! `localeCompare` puts them: letters without regard to accents and case,
//! which only tell equal names apart, Polish ą, ć, ę, ł, ń, ó, ś, ź and ż
//! after the letters they come from, and signs and figures before letters.
use super::*;

/// The letters weighed first, then their accents, then their case.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Key(Vec<u32>, Vec<u8>, Vec<bool>);

/// The plain letters `c` is written from and its accent. ł, ø and đ are
/// letters of their own to Unicode, which the browser sorts by their looks.
fn plain(c: char) -> Option<(&'static str, u8)> {
    const FORMS: [(&str, &str); 24] = [
        ("a", "áàâäãåāăą"),
        ("c", "ćĉċčç"),
        ("d", "ďđ"),
        ("e", "éèêëēĕėęě"),
        ("g", "ĝğġģ"),
        ("h", "ĥħ"),
        ("i", "íìîïĩīĭįı"),
        ("j", "ĵ"),
        ("k", "ķ"),
        ("l", "ĺļľŀł"),
        ("n", "ńņňñ"),
        ("o", "óòôöõōŏőø"),
        ("r", "ŕŗř"),
        ("s", "śŝşšș"),
        ("t", "ţťŧț"),
        ("u", "úùûüũūŭůűų"),
        ("w", "ŵ"),
        ("y", "ýÿŷ"),
        ("z", "źżž"),
        ("ae", "æ"),
        ("oe", "œ"),
        ("ss", "ß"),
        ("th", "þ"),
        ("d", "ð"),
    ];
    FORMS.iter().find_map(|(base, forms)| {
        let i = forms.chars().position(|f| f == c)?;
        Some((*base, i as u8 + 1))
    })
}

fn key(name: &str, polish: bool) -> Key {
    let mut out = Key(vec![], vec![], vec![]);
    let mut put = |weight: u32, accent: u8, upper: bool| {
        out.0.push(weight);
        out.1.push(accent);
        out.2.push(upper);
    };
    for c in name.trim().chars() {
        let upper = c.is_uppercase();
        for c in c.to_lowercase() {
            let own = polish
                .then(|| "ąćęłńóśźż".chars().position(|p| p == c))
                .flatten();
            match (plain(c), own) {
                // Its own letter, right after the one it comes from.
                (Some((base, _)), Some(i)) => {
                    let after = 1 + u32::from(c == 'ż');
                    put(letter(base.as_bytes()[0] as char) + after, i as u8, upper)
                }
                (Some((base, accent)), None) => {
                    for b in base.chars() {
                        put(letter(b), accent, upper)
                    }
                }
                _ if c.is_alphabetic() => put(letter(c), 0, upper),
                // Spaces, then marks, then signs, then figures.
                _ => put(
                    match c {
                        _ if c.is_whitespace() => 1,
                        _ if c.is_ascii_punctuation() => 2 + u32::from(c),
                        _ if c.is_numeric() => (1 << 22) + u32::from(c),
                        _ => (1 << 21) + u32::from(c),
                    },
                    0,
                    false,
                ),
            }
        }
    }
    out
}
/// Room between two letters for the ones Polish puts there.
fn letter(c: char) -> u32 {
    (1 << 23) + u32::from(c) * 4
}

pub(super) fn by_name(name: &str) -> Key {
    key(name, matches!(language::current(), language::Locale::Pl))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `localeCompare` gives in Chrome for each language.
    #[test]
    fn names_stand_as_the_browser_orders_them() {
        let polish = [
            "_x", "🙂a", "2x", "adam", "Adam", "Ądam", "Czesław", "Ćma", "Émile", "Lena", "łucja",
            "Łukasz", "ola", "Ola", "OLA", "Ola Duda", "Ola-B", "Öztürk", "Świt", "zenon",
            "Żaneta",
        ];
        let other = [
            "_x", "🙂a", "2x", "adam", "Adam", "Ądam", "Ćma", "Czesław", "Émile", "Lena", "łucja",
            "Łukasz", "ola", "Ola", "OLA", "Ola Duda", "Ola-B", "Öztürk", "Świt", "Żaneta",
            "zenon",
        ];
        for (names, pl) in [(polish, true), (other, false)] {
            let mut sorted = names;
            sorted.reverse();
            sorted.sort_by_cached_key(|n| key(n, pl));
            assert_eq!(sorted, names, "polish: {pl}");
        }
    }
}
