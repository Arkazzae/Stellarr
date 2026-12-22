//! A video provider's player: the page that frames it, and what the page may
//! load. The page is the helper's own, as an activity's host page is, but it
//! has no scripts and no bridge: one frame under the web client's rules
//! (`ProviderPlayerFrame.tsx`), at the instance's origin, which is what the
//! provider learns of the page that embeds it.
//!
//! What the player itself fetches is not held to a list of hosts, as on the
//! web; only https addresses outside the person's own network are fetched.
//! An address written as a number is judged here. A name is judged by what
//! it resolves to, by the engine itself (Local Network Access): it asks for a
//! permission before a public page reaches a private address, and the helper
//! refuses every permission a player asks for.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// The frame's rules, attribute for attribute as the web client sets them.
const FRAME: &str = r#"sandbox="allow-scripts allow-same-origin allow-presentation allow-popups allow-popups-to-escape-sandbox" referrerpolicy="strict-origin-when-cross-origin" allow="accelerometer; autoplay; encrypted-media; picture-in-picture; fullscreen" allowfullscreen"#;

/// Gives the page's one frame the keyboard, unless something in it has it.
pub(crate) const FOCUS: &str =
    "(f=>f&&document.activeElement!==f&&f.focus())(document.querySelector('iframe'))";

fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

/// The page around the player at `src`.
pub(crate) fn page(title: &str, src: &str) -> String {
    let (title, src) = (escaped(title), escaped(src));
    format!(
        r#"<!doctype html>
<meta charset="utf-8">
<title>{title}</title>
<style>html,body{{height:100%;margin:0;overflow:hidden}}iframe{{display:block;width:100%;height:100%;border:0}}</style>
<iframe title="{title}" src="{src}" {FRAME}></iframe>
"#
    )
}

/// The page's own policy: it may do nothing but frame the player's origin.
pub(crate) fn policy(src: &str) -> String {
    format!(
        "default-src 'none'; frame-src {}; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; object-src 'none'; frame-ancestors 'none'",
        origin(src).unwrap_or("'none'")
    )
}

/// The host of an https address as the engine writes it, without its port.
fn host(url: &str) -> Option<&str> {
    let rest = &origin(url)?["https://".len()..];
    if let Some(v6) = rest.strip_prefix('[') {
        return v6.split_once(']').map(|(host, _)| host);
    }
    Some(rest.split_once(':').map_or(rest, |(host, _)| host))
}

/// An https address's origin; None for any other address, and for one that
/// names a user, which no player does.
pub(crate) fn origin(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://")?;
    let end = rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len());
    let named = &rest[..end];
    (!named.is_empty() && !named.contains('@')).then(|| &url[.."https://".len() + end])
}

/// Whether the player's own document may be at `url`: only where the app
/// opened it.
pub(crate) fn stays(src: &str, url: &str) -> bool {
    origin(src).is_some_and(|src| origin(url) == Some(src)) && fetches(url)
}

/// Whether the player may fetch `url`, or a frame inside it may show it.
pub(crate) fn fetches(url: &str) -> bool {
    let inline = ["data:", "blob:", "about:"];
    if inline.iter().any(|scheme| url.starts_with(scheme)) {
        return true;
    }
    host(url).is_some_and(|host| !near(host))
}

/// Whether a host written out in an address is this computer or something in
/// its own network.
fn near(host: &str) -> bool {
    let host = host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase();
    if host == "localhost" || host.ends_with(".localhost") {
        return true;
    }
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => near_v4(ip),
        Ok(IpAddr::V6(ip)) => near_v6(ip),
        Err(_) => false,
    }
}

fn near_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    // 0.0.0.0/8 is this computer, 100.64.0.0/10 a carrier's or an overlay's
    // own network, 198.18.0.0/15 test networks, 224.0.0.0 on no one host.
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || a == 0
        || (a == 100 && b & 0xc0 == 64)
        || (a == 198 && b & 0xfe == 18)
        || a >= 224
}

fn near_v6(ip: Ipv6Addr) -> bool {
    let parts = ip.segments();
    // An IPv4 address inside: mapped, the old compatible form (which holds
    // ::1 and ::), and the one NAT64 gives.
    let v4 = Ipv4Addr::from(((parts[6] as u32) << 16) | parts[7] as u32);
    let mapped = parts[..5] == [0; 5] && (parts[5] == 0xffff || parts[5] == 0);
    let nat64 = parts[..6] == [0x64, 0xff9b, 0, 0, 0, 0];
    if mapped || nat64 {
        return near_v4(v4);
    }
    // Unique local, link local and multicast.
    parts[0] & 0xfe00 == 0xfc00 || parts[0] & 0xffc0 == 0xfe80 || parts[0] & 0xff00 == 0xff00
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?autoplay=1&rel=0";

    #[test]
    fn a_player_fetches_https_from_outside_the_persons_network_only() {
        for url in [
            SRC,
            "https://rr3---sn-x.googlevideo.com/videoplayback?ip=127.0.0.1",
            "https://i.ytimg.com:443/vi/a/0.jpg",
            "https://93.184.215.14/x",
            "https://[2606:4700::1111]/x",
            "https://100.63.0.1/",
            "https://localhost.example/",
            "data:text/css,a",
            "blob:https://www.youtube-nocookie.com/1",
            "about:blank",
        ] {
            assert!(fetches(url), "{url}");
        }
        for url in [
            "http://i.ytimg.com/vi/a/0.jpg",
            "wss://player.test/",
            "file:///etc/passwd",
            "chrome://settings",
            "https://user@player.test/",
            "https:///x",
            "https://localhost/",
            "https://localhost./",
            "https://api.localhost:8443/",
            "https://127.0.0.1:8443/",
            "https://0.0.0.0/",
            "https://10.1.2.3/",
            "https://172.31.0.1/",
            "https://192.168.1.1/admin",
            "https://169.254.169.254/latest/meta-data/",
            "https://100.100.100.200/",
            "https://198.19.0.1/",
            "https://239.255.255.250/",
            "https://[::1]:8443/",
            "https://[::]/",
            "https://[::ffff:c0a8:101]/",
            "https://[64:ff9b::a00:1]/",
            "https://[fd00::1]/",
            "https://[fe80::1]/",
            "https://[ff02::1]/",
        ] {
            assert!(!fetches(url), "{url}");
        }
    }

    #[test]
    fn the_players_document_stays_where_the_app_opened_it() {
        assert!(stays(SRC, "https://www.youtube-nocookie.com/embed/other"));
        for url in [
            "https://www.youtube.com/embed/dQw4w9WgXcQ",
            "https://www.youtube-nocookie.com.evil.test/embed/a",
            "https://www.youtube-nocookie.com:8443/embed/a",
            "http://www.youtube-nocookie.com/embed/a",
            "about:blank",
        ] {
            assert!(!stays(SRC, url), "{url}");
        }
    }

    #[test]
    fn a_title_and_an_address_stay_inside_their_attributes() {
        let page = page(r#""><script>x</script>"#, SRC);
        assert_eq!(page.matches("<script").count(), 0, "{page}");
        assert!(page.contains("?autoplay=1&amp;rel=0\""), "{page}");
        assert!(policy(SRC).contains("frame-src https://www.youtube-nocookie.com;"));
        assert!(policy("javascript:x").contains("frame-src 'none';"));
    }
}
