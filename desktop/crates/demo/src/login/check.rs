//! Account rules ported from web/src/stellarr/lib/auth and AccountFields.tsx:
//! password strength, suggested usernames, local form checks and invite codes.
//! Lengths count UTF-16 units like the web client and the API.

pub(crate) const MIN_PASSWORD: usize = 8;
pub(crate) const MAX_PASSWORD: usize = 256;
const GUESSABLE: [&str; 8] = [
    "password", "haslo", "qwerty", "12345", "zaq1", "admin", "letmein", "stellarr",
];
const RESERVED: [&str; 4] = ["everyone", "wszyscy", "here", "obecni"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Hint {
    Short,
    Guessable,
    Length,
}

fn units(value: &str) -> usize {
    value.encode_utf16().count()
}

/// Lower case without diacritics: Latin-1 and Latin Extended-A letters fold to
/// their base letter and combining marks drop, which covers what NFD strips in
/// the languages the catalogs ship.
pub(crate) fn fold(value: &str) -> String {
    const BASES: [(&str, char); 19] = [
        ("àáâãäåāăą", 'a'),
        ("çćĉċč", 'c'),
        ("ď", 'd'),
        ("èéêëēĕėęě", 'e'),
        ("ĝğġģ", 'g'),
        ("ĥ", 'h'),
        ("ìíîïĩīĭį", 'i'),
        ("ĵ", 'j'),
        ("ķ", 'k'),
        ("ĺļľł", 'l'),
        ("ñńņň", 'n'),
        ("òóôõöōŏő", 'o'),
        ("ŕŗř", 'r'),
        ("śŝşš", 's'),
        ("ţť", 't'),
        ("ùúûüũūŭůűų", 'u'),
        ("ŵ", 'w'),
        ("ýÿŷ", 'y'),
        ("źżž", 'z'),
    ];
    value
        .to_lowercase()
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| {
            BASES
                .iter()
                .find(|(from, _)| from.contains(c))
                .map_or(c, |&(_, base)| base)
        })
        .collect()
}

/// Score 0–3 and the reason a password is weak, as web passwordStrength.ts.
pub(crate) fn strength(password: &str, username: &str) -> (u8, Option<Hint>) {
    let length = units(password);
    if length == 0 {
        return (0, None);
    }
    if length < MIN_PASSWORD {
        return (0, Some(Hint::Short));
    }
    let folded = fold(password);
    let login = fold(username.trim());
    let mut seen: Vec<char> = folded.chars().collect();
    seen.sort_unstable();
    seen.dedup();
    if GUESSABLE.iter().any(|word| folded.contains(word))
        || (units(&login) >= 3 && folded.contains(&login))
        || seen.len() <= 3
    {
        return (1, Some(Hint::Guessable));
    }
    let kinds = [
        password.chars().any(|c| c.is_ascii_lowercase()),
        password.chars().any(|c| c.is_ascii_uppercase()),
        password.chars().any(|c| c.is_ascii_digit()),
        password
            .chars()
            .any(|c| !c.is_ascii_alphanumeric() && !c.is_whitespace()),
        password.chars().any(char::is_whitespace),
    ];
    let mixed = kinds.iter().filter(|&&k| k).count() >= 3;
    if length >= 16 || (length >= 13 && mixed) {
        (3, None)
    } else if length >= 12 || (length >= 10 && mixed) {
        (2, None)
    } else {
        (1, Some(Hint::Length))
    }
}

fn separator(c: char) -> bool {
    matches!(c, '.' | '_' | '-')
}

/// The login web suggests while the person has not typed one themselves.
pub(crate) fn suggest_username(display_name: &str) -> String {
    let folded = fold(display_name);
    let mut out = String::new();
    let mut space = false;
    for c in folded.trim().chars() {
        if c.is_whitespace() {
            space = true;
            continue;
        }
        if std::mem::take(&mut space) && !out.is_empty() && !out.ends_with(separator) {
            out.push('.');
        }
        if (c.is_ascii_lowercase() || c.is_ascii_digit() || separator(c))
            && !(separator(c) && out.ends_with(separator))
            && !(separator(c) && out.is_empty())
        {
            out.push(c);
        }
    }
    out.truncate(32);
    out.trim_end_matches(separator).to_owned()
}

pub(crate) fn valid_username(username: &str) -> bool {
    (3..=32).contains(&units(username))
        && username
            .chars()
            .all(|c| c.is_alphabetic() || c.is_numeric() || matches!(c, '_' | '.' | '-'))
}

pub(crate) fn reserved_username(username: &str) -> bool {
    RESERVED.contains(&username.to_ascii_lowercase().as_str())
}

pub(crate) fn valid_email(email: &str) -> bool {
    email.split_once('@').is_some_and(|(user, host)| {
        !user.is_empty()
            && !host.is_empty()
            && !host.contains('@')
            && !email.contains(char::is_whitespace)
    })
}

pub(crate) fn password_length(password: &str) -> bool {
    (MIN_PASSWORD..=MAX_PASSWORD).contains(&units(password))
}

/// The code of an invite link or a bare code, as web inviteCodeFrom.
pub(crate) fn invite_code(input: &str) -> Option<String> {
    let text = input.trim();
    let linked = text
        .match_indices("invite/")
        .filter(|&(i, _)| i == 0 || text[..i].ends_with('/'))
        .find_map(|(i, m)| {
            let rest = &text[i + m.len()..];
            let end = rest
                .find(|c: char| matches!(c, '/' | '?' | '#') || c.is_whitespace())
                .unwrap_or(rest.len());
            let (code, tail) = rest.split_at(end);
            let tail = tail.strip_prefix('/').unwrap_or(tail);
            (!code.is_empty()
                && (tail.is_empty()
                    || tail.starts_with(['?', '#']) && !tail.contains(char::is_whitespace)))
            .then_some(code)
        });
    let code = linked.unwrap_or(text);
    ((1..=128).contains(&code.len())
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')))
    .then(|| code.to_owned())
}

/// Six digits for a code cell row; other characters of a pasted code drop.
pub(crate) fn digits(value: &str, limit: usize) -> String {
    value
        .chars()
        .filter(char::is_ascii_digit)
        .take(limit)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strength_matches_the_web_rules() {
        assert_eq!(strength("", "alex"), (0, None));
        assert_eq!(strength("short", ""), (0, Some(Hint::Short)));
        assert_eq!(strength("Hasło123!", ""), (1, Some(Hint::Guessable)));
        assert_eq!(strength("xxalex.mxx", "Alex.M"), (1, Some(Hint::Guessable)));
        assert_eq!(strength("abababab", ""), (1, Some(Hint::Guessable)));
        assert_eq!(strength("kotek-mruczy", ""), (2, None));
        assert_eq!(strength("Kot-zielony7", ""), (2, None));
        assert_eq!(strength("kotek mruczy w oknie", ""), (3, None));
        assert_eq!(strength("Kot-zielony7a", ""), (3, None));
        assert_eq!(strength("kotmruczy", ""), (1, Some(Hint::Length)));
        // Eight UTF-16 units: one astral emoji counts twice like in the browser.
        assert_eq!(strength("🦀🦀🦀🦀", "").0, 1);
    }

    #[test]
    fn usernames_follow_the_display_name_like_web() {
        assert_eq!(suggest_username("  Łukasz  Żółć "), "lukasz.zolc");
        assert_eq!(suggest_username("Zoë -- O'Neil"), "zoe.oneil");
        assert_eq!(suggest_username("' abc"), "abc");
        assert_eq!(suggest_username("..Ana__Maria.."), "ana_maria");
        assert_eq!(suggest_username(&"a".repeat(40)).len(), 32);
        assert!(valid_username("ana.maria") && valid_username("Żaneta"));
        assert!(!valid_username("ab") && !valid_username("ana maria"));
        assert!(reserved_username("Everyone") && reserved_username("obecni"));
        assert!(valid_email("a@b") && !valid_email("a b@c") && !valid_email("@b"));
        assert!(password_length("12345678") && !password_length(&"x".repeat(257)));
    }

    #[test]
    fn invite_codes_come_from_links_or_bare_codes() {
        let code = |s: &str| invite_code(s);
        assert_eq!(
            code("https://chat.example/invite/Ab_9-x"),
            Some("Ab_9-x".into())
        );
        assert_eq!(
            code(" https://chat.example/invite/abc/?ref=1 "),
            Some("abc".into())
        );
        assert_eq!(code("invite/abc#x"), Some("abc".into()));
        assert_eq!(code("abc123"), Some("abc123".into()));
        assert_eq!(code("https://chat.example/x"), None);
        assert_eq!(code("abc def"), None);
        assert_eq!(code(&"a".repeat(129)), None);
        assert_eq!(digits("12 34-5a6789", 6), "123456");
    }
}
