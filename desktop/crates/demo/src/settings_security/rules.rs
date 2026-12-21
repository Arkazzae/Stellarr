//! The web client's rules for password strength, device names and the
//! authenticator address, kept identical so both clients say the same thing.

pub(crate) const MIN_PASSWORD: usize = 8;
pub(crate) const MAX_PASSWORD: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hint {
    Short,
    Guessable,
    Length,
}

/// Lower case with diacritics removed, like the web's NFD fold.
fn fold(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| match c {
            'ą' | 'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'ć' | 'č' | 'ç' => 'c',
            'ę' | 'é' | 'è' | 'ê' | 'ë' | 'ě' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ł' => 'l',
            'ń' | 'ñ' | 'ň' => 'n',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'ő' => 'o',
            'ś' | 'š' => 's',
            'ź' | 'ż' | 'ž' => 'z',
            'ú' | 'ù' | 'û' | 'ü' | 'ů' | 'ű' => 'u',
            'ý' | 'ÿ' => 'y',
            'ř' => 'r',
            other => other,
        })
        .collect()
}

/// Score 0 to 3 and what to say about it, as the web's `passwordStrength`.
pub(crate) fn strength(password: &str, login: &str) -> (u8, Option<Hint>) {
    let length = password.encode_utf16().count();
    if length == 0 {
        return (0, None);
    }
    if length < MIN_PASSWORD {
        return (0, Some(Hint::Short));
    }
    let folded = fold(password);
    let login = fold(login.trim());
    let mut distinct: Vec<char> = folded.chars().collect();
    distinct.sort_unstable();
    distinct.dedup();
    let guessable = [
        "password", "haslo", "qwerty", "12345", "zaq1", "admin", "letmein", "stellarr",
    ]
    .iter()
    .any(|word| folded.contains(word))
        || (login.chars().count() >= 3 && folded.contains(&login))
        || distinct.len() <= 3;
    if guessable {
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
    ]
    .iter()
    .filter(|k| **k)
    .count();
    let mixed = kinds >= 3;
    if length >= 16 || (length >= 13 && mixed) {
        (3, None)
    } else if length >= 12 || (length >= 10 && mixed) {
        (2, None)
    } else {
        (1, Some(Hint::Length))
    }
}

fn word(agent: &str, needle: &str) -> bool {
    agent.match_indices(needle).any(|(at, _)| {
        let before = agent[..at].chars().next_back();
        let after = agent[at + needle.len()..].chars().next();
        !before.is_some_and(|c| c.is_alphanumeric() || c == '_')
            && !after.is_some_and(|c| c.is_alphanumeric() || c == '_')
    })
}

/// Browser and system named by a session's user agent, as the web's
/// `describeUserAgent`, plus this client's own agent.
pub(crate) fn device(agent: &str) -> (Option<&'static str>, Option<&'static str>) {
    let prefix = |p: &str| {
        agent.match_indices(p).any(|(at, _)| {
            !agent[..at]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '_')
        })
    };
    let browser = if prefix("Stellarr-Desktop/") {
        Some("Stellarr Desktop")
    } else if prefix("Edg/") || prefix("Edge/") || prefix("EdgA/") || prefix("EdgiOS/") {
        Some("Edge")
    } else if prefix("OPR/") || word(agent, "Opera") {
        Some("Opera")
    } else if prefix("Firefox/") || prefix("FxiOS/") {
        Some("Firefox")
    } else if prefix("Chrome/") || prefix("CriOS/") {
        Some("Chrome")
    } else if agent
        .find("Version/")
        .is_some_and(|at| agent[at..].contains("Safari/"))
    {
        Some("Safari")
    } else {
        None
    };
    let system = [
        (&["iPhone", "iPad", "iPod"][..], "iOS"),
        (&["Android"], "Android"),
        (&["Windows"], "Windows"),
        (&["Mac OS X", "Macintosh"], "macOS"),
        (&["CrOS"], "ChromeOS"),
        (&["Linux"], "Linux"),
    ]
    .into_iter()
    .find(|(words, _)| words.iter().any(|w| word(agent, w)))
    .map(|(_, name)| name);
    (browser, system)
}

/// The key in groups of four, easier to copy by hand.
pub(crate) fn grouped(secret: &str) -> String {
    let chars: Vec<char> = secret.chars().collect();
    chars
        .chunks(4)
        .map(|c| c.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strength_matches_the_web_rules() {
        assert_eq!(strength("", ""), (0, None));
        assert_eq!(strength("kawa12!", ""), (0, Some(Hint::Short)));
        assert_eq!(strength("kawarower", ""), (1, Some(Hint::Length)));
        assert_eq!(strength("kawa rower 2", ""), (2, None));
        assert_eq!(strength("Kawa-row3r", ""), (2, None));
        assert_eq!(strength("kawa rower 2026", ""), (3, None));
        assert_eq!(strength("zielony.most.42", ""), (3, None));
        assert_eq!(strength("zielonymostnadrzeka", ""), (3, None));
        assert_eq!(strength("MojeHasło2026!!!", ""), (1, Some(Hint::Guessable)));
        assert_eq!(strength("qwertyuiop123456", ""), (1, Some(Hint::Guessable)));
        assert_eq!(
            strength("aaaaaaaaaaaaaaaaaa", ""),
            (1, Some(Hint::Guessable))
        );
        assert_eq!(
            strength("ola.nowak.ma.kota", "Ola.Nowak"),
            (1, Some(Hint::Guessable))
        );
        assert_eq!(strength("ola.nowak.ma.kota", "ol"), (3, None));
    }
    #[test]
    fn devices_are_named_like_the_web() {
        let firefox = "Mozilla/5.0 (X11; Linux x86_64; rv:133.0) Gecko/20100101 Firefox/133.0";
        assert_eq!(device(firefox), (Some("Firefox"), Some("Linux")));
        let edge = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36 Edg/131.0";
        assert_eq!(device(edge), (Some("Edge"), Some("Windows")));
        let safari = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1";
        assert_eq!(device(safari), (Some("Safari"), Some("iOS")));
        assert_eq!(
            device("Stellarr-Desktop/0.3.0 (Windows)"),
            (Some("Stellarr Desktop"), Some("Windows"))
        );
        assert_eq!(device(""), (None, None));
    }
    #[test]
    fn the_key_is_shown_in_groups_of_four() {
        assert_eq!(grouped("JBSWY3DPEHPK3PXP"), "JBSW Y3DP EHPK 3PXP");
    }
}
