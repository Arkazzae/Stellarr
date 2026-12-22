//! Where a video card's player lives, as the web's `players.ts` has it.
//! Nothing is asked of the provider until the person presses play.
use stellarr_cache::Embed;

/// The furthest into a video the server lets a link point.
const DAY: i64 = 24 * 60 * 60;

/// The player's address; None where no player can show the video here. The
/// id comes from the server, which took it out of somebody's link, so it has
/// to be of the provider's own form before it becomes a part of an address.
///
/// The web has a player for Vimeo too. Vimeo keeps its films in H.264, which
/// a page of this engine does not play.
pub fn address(card: &Embed) -> Option<String> {
    let id = card.provider_id.as_deref()?;
    if card.provider != "youtube" || !youtube(id) {
        return None;
    }
    let mut url =
        format!("https://www.youtube-nocookie.com/embed/{id}?autoplay=1&rel=0&playsinline=1");
    if let Some(at) = card.start_seconds.filter(|at| (1..=DAY).contains(at)) {
        url.push_str(&format!("&start={at}"))
    }
    Some(url)
}

fn youtube(id: &str) -> bool {
    let known = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    id.len() == 11 && id.bytes().all(known)
}

/// The origin a player's page stands at: the instance's own. None for an
/// instance without https, whose pages the engine does not serve.
pub fn home(instance: &str) -> Option<String> {
    let origin = crate::http::origin(instance).ok()?;
    origin.starts_with("https://").then_some(origin)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(provider: &str, id: &str, start: Option<i64>) -> Option<String> {
        address(&Embed {
            provider: provider.into(),
            provider_id: Some(id.into()),
            start_seconds: start,
            ..Default::default()
        })
    }

    #[test]
    fn opens_the_player_the_web_opens_where_the_link_points() {
        let plain = player("youtube", "aqz-KE_bpKQ", None).unwrap();
        let web =
            "https://www.youtube-nocookie.com/embed/aqz-KE_bpKQ?autoplay=1&rel=0&playsinline=1";
        assert_eq!(plain, web);
        let later = player("youtube", "aqz-KE_bpKQ", Some(95)).unwrap();
        assert_eq!(later, format!("{web}&start=95"));
        for start in [0, -5, DAY + 1] {
            assert_eq!(player("youtube", "aqz-KE_bpKQ", Some(start)).unwrap(), web);
        }
    }

    #[test]
    fn an_id_of_another_form_never_becomes_an_address() {
        for id in [
            "",
            "aqz-KE_bpK",
            "aqz-KE_bpKQQ",
            "../../watch",
            "aqz-KE?a=b&",
            "aqz-KE_bpK#",
            "aqz%2FE_bpK",
            "ąqz-KE_bpK",
        ] {
            assert_eq!(player("youtube", id, None), None, "{id}");
        }
        assert_eq!(player("vimeo", "76979871", None), None);
        assert_eq!(player("peertube", "aqz-KE_bpKQ", None), None);
        assert_eq!(address(&Embed::default()), None);
    }

    #[test]
    fn a_page_stands_at_the_instances_origin_over_https_alone() {
        let home = |at: &str| super::home(at);
        assert_eq!(
            home("https://chat.test/").as_deref(),
            Some("https://chat.test")
        );
        assert_eq!(
            home("https://chat.test:8443").as_deref(),
            Some("https://chat.test:8443")
        );
        assert_eq!(home("http://127.0.0.1:3000"), None);
        assert_eq!(home("chat.test"), None);
    }
}
