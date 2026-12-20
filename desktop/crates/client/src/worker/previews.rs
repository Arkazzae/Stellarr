use crate::chat_ops::safe_link;

/// Match a post-edit card against authored URLs, including Markdown links.
/// The backend normalizes scheme, hostname and the slash after a bare host.
pub(super) fn references(body: &str, url: &str) -> bool {
    let Some(target) = safe_link(url) else {
        return false;
    };
    body.split(|c: char| c.is_whitespace() || matches!(c, '(' | '<' | '[' | '"' | '|'))
        .any(|part| {
            let raw =
                part.trim_end_matches(['.', ',', ';', ':', '!', ')', '?', ']', '>', '*', '~']);
            [part, raw].iter().any(|&s| {
                s.len() <= 2048
                    && s.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("http"))
                    && reqwest::Url::parse(s).is_ok_and(|src| src.as_str() == target)
            })
        })
}

#[test]
fn normalized_links_match_only_the_current_edit() {
    let url = "https://example.test/";
    assert!(references("Strona [opis](https://EXAMPLE.test)", url));
    assert!(!references("inna: https://example.test/other", url));
    assert!(!references("https://example.test.evil/", url));
    assert!(!references("file:///a", "file:///a"));
}
