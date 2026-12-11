//! What the operator typed into the Provider field, recognised once, when it
//! is saved.
//!
//! The host decides first: an address on a host of a built-in provider is
//! that provider whatever its scheme, port or path, and is never asked
//! anything. Any other `https://` address (or `http://`, which only the
//! operator's own typing may use) is a custom provider, written in one form
//! so that the same provider always reads the same.

use stellarr_outbound::{Scheme, Url};

use super::protocol::is_built_in_host;

/// The longest address the field takes.
const MAX_LENGTH: usize = 2048;

/// What an address is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Typed {
    /// The field is empty: no choice.
    Nothing,
    /// GIPHY.
    Giphy,
    /// A custom provider, at this base: lower-case scheme and host, the port
    /// only when it is not the scheme's own, the path without a trailing
    /// slash.
    Custom(String),
}

/// Recognises an address; none when it is none of the forms the field takes.
pub fn recognise(typed: &str) -> Option<Typed> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Some(Typed::Nothing);
    }
    if typed.len() > MAX_LENGTH || typed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let lower = typed.to_ascii_lowercase();
    let (scheme, rest) = if let Some(rest) = lower.strip_prefix("https://") {
        (Some(Scheme::Https), rest)
    } else if let Some(rest) = lower.strip_prefix("http://") {
        (Some(Scheme::Http), rest)
    } else {
        (None, lower.as_str())
    };
    // The host is what comes before the first slash, question mark or hash,
    // less a port.
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = match host.rsplit_once(':') {
        Some((name, port)) if !name.contains(']') || name.ends_with(']') => {
            if port.bytes().all(|b| b.is_ascii_digit()) {
                name
            } else {
                host
            }
        }
        _ => host,
    };
    if host == "giphy" || is_built_in_host(host) {
        return Some(Typed::Giphy);
    }
    scheme?;
    // A custom address is a base the protocol's paths are added to: a query
    // or a fragment would end up in the middle of them.
    if typed.contains(['?', '#']) {
        return None;
    }
    let url = Url::parse(typed).ok()?;
    let path = url.path_and_query().trim_end_matches('/');
    let default_port = match url.scheme() {
        Scheme::Http => 80,
        Scheme::Https => 443,
    };
    let scheme = if url.is_https() { "https" } else { "http" };
    let port = if url.port() == default_port {
        String::new()
    } else {
        format!(":{}", url.port())
    };
    Some(Typed::Custom(format!("{scheme}://{}{port}{path}", url.host())))
}

/// Whether two custom bases are on one origin: one scheme, host and port.
/// The key belongs to its origin and goes nowhere else.
pub fn same_origin(a: &str, b: &str) -> bool {
    match (Url::parse(a), Url::parse(b)) {
        (Ok(a), Ok(b)) => a.same_origin(&b),
        _ => false,
    }
}

/// The host of a base, for the operator's list of where media comes from.
pub fn host_of(base: &str) -> Option<String> {
    Url::parse(base).ok().map(|url| url.host().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn custom(text: &str) -> Option<String> {
        match recognise(text)? {
            Typed::Custom(base) => Some(base),
            _ => None,
        }
    }

    #[test]
    fn giphy_is_known_by_its_host_in_any_form() {
        for typed in [
            "giphy",
            "GIPHY",
            "giphy.com",
            "www.giphy.com",
            "https://api.giphy.com/v1",
            "HTTPS://Giphy.com/gifs/x",
            "http://giphy.com",
            "giphy.com:443/x",
            "https://www.giphy.com?x=1",
        ] {
            assert_eq!(recognise(typed), Some(Typed::Giphy), "{typed}");
        }
    }

    #[test]
    fn a_host_that_only_contains_giphy_is_not_giphy() {
        assert_eq!(custom("https://giphy.com.evil.example").as_deref(), Some("https://giphy.com.evil.example"));
        assert_eq!(custom("https://notgiphy.com/").as_deref(), Some("https://notgiphy.com"));
        assert_eq!(recognise("giphy.com.evil.example"), None);
    }

    #[test]
    fn a_custom_address_is_written_in_one_form() {
        assert_eq!(custom(" https://GIFS.example.com/ ").as_deref(), Some("https://gifs.example.com"));
        assert_eq!(custom("https://gifs.example.com:443/api/").as_deref(), Some("https://gifs.example.com/api"));
        assert_eq!(custom("http://192.168.1.9:8080//").as_deref(), Some("http://192.168.1.9:8080"));
        assert_eq!(custom("http://[::1]:9000/x").as_deref(), Some("http://[::1]:9000/x"));
    }

    #[test]
    fn anything_else_is_refused_and_empty_is_no_choice() {
        assert_eq!(recognise("   "), Some(Typed::Nothing));
        for typed in [
            "gifs.example.com",
            "ftp://gifs.example.com",
            "https://",
            "https://user:pw@gifs.example.com",
            "https://gifs.example.com/?q=1",
            "https://gifs.example.com/#x",
            "https://gifs example.com",
            "javascript:alert(1)",
        ] {
            assert_eq!(recognise(typed), None, "{typed}");
        }
    }

    #[test]
    fn an_origin_is_its_scheme_host_and_port() {
        assert!(same_origin("https://a.example/x", "https://a.example:443/y"));
        assert!(!same_origin("https://a.example", "http://a.example"));
        assert!(!same_origin("https://a.example", "https://a.example:8443"));
        assert!(!same_origin("https://a.example", "https://b.example"));
    }
}
