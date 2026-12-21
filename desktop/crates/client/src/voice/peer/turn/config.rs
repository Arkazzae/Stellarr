//! Follow the instance's own bootstrap contract. Never parse an ICE URI as
//! a request URL, follow redirects, or pass the session cookie to the relay.
use super::*;
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

pub(in super::super) struct Route {
    pub peer: SocketAddr,
    pub server: SocketAddr,
    pub host: String,
    /// The instance that named the relay, whose trusted certificate the
    /// relay may also present.
    pub origin: String,
    #[cfg(test)]
    pub anchor: Option<tokio_rustls::rustls::pki_types::CertificateDer<'static>>,
    pub mode: Mode,
    pub credentials: TurnCredentials,
    pub expires: Instant,
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(in super::super) enum Mode {
    Udp,
    Tcp,
    Tls,
}

fn endpoint(url: &str, host: &str) -> Option<(Mode, u16)> {
    let (scheme, rest) = url.split_once(':')?;
    let (port, transport) = rest
        .strip_prefix(host)?
        .strip_prefix(':')?
        .split_once("?transport=")?;
    let mode = match (scheme, transport) {
        ("turn", "udp") => Mode::Udp,
        ("turn", "tcp") => Mode::Tcp,
        ("turns", "tcp") => Mode::Tls,
        _ => return None,
    };
    if !port.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let port = port.parse::<u16>().ok()?;
    (port >= 1024 || (mode == Mode::Tls && port == 443)).then_some((mode, port))
}

pub(in super::super) async fn refresh(
    api: Api,
    account: Option<String>,
    hosts: Vec<SocketAddr>,
) -> Option<Route> {
    if !api.origin.starts_with("https://") || hosts.is_empty() {
        return None;
    }
    let data: Value =
        crate::http::read(api.session(api.client.get(format!("{}/api/bootstrap", api.origin))))
            .await
            .ok()?;
    if !api
        .server
        .eq_ignore_ascii_case(data["server"]["id"].as_str()?)
    {
        return None;
    }
    let user = Uuid::parse_str(data["user"]["id"].as_str()?).ok()?;
    if let Some(id) = account
        && Uuid::parse_str(&id).ok()? != user
    {
        return None;
    }
    let route = select(
        &data["rtc"],
        user,
        &hosts,
        SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs(),
    )
    .await?;
    Some(Route {
        origin: api.origin,
        ..route
    })
}

async fn select(rtc: &Value, user: Uuid, hosts: &[SocketAddr], now: u64) -> Option<Route> {
    if rtc["protocolVersion"] != 1 {
        return None;
    }
    let media = rtc["mediaServer"].as_str()?;
    let (host, port) = media.strip_prefix("udp://")?.split_once(':')?;
    if host.is_empty()
        || host.len() > 253
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
    {
        return None;
    }
    let port = port.parse::<u16>().ok()?;
    let mut selected = None;
    let servers = rtc["iceServers"].as_array()?;
    if servers.len() > 8 {
        return None;
    }
    for entry in servers {
        let urls = entry["urls"].as_array()?;
        if urls.len() > 8 {
            return None;
        }
        for url in urls {
            let url = url.as_str()?;
            if url.starts_with("stun:") {
                continue;
            }
            // A malformed secure entry must not silently enable plain TURN.
            let (mode, port) = endpoint(url, host)?;
            if selected.is_none_or(|(current, _, _)| mode > current) {
                selected = Some((mode, port, entry));
            }
        }
    }
    let (mode, relay_port, entry) = selected?;
    let name = entry["username"].as_str()?;
    let secret = entry["credential"].as_str()?;
    let (until, id) = name.split_once(':')?;
    let remaining = until.parse::<u64>().ok()?.checked_sub(now)?;
    if !(300..=3900).contains(&remaining)
        || id != user.simple().to_string()
        || name.len() > 64
        || secret.is_empty()
        || secret.len() > 128
        || !secret.bytes().all(|b| b.is_ascii_graphic())
    {
        return None;
    }
    // Pin one numeric destination. Only an address also advertised as a
    // usable UDP host by the accepted SFU answer may receive TURN checks.
    let expires = Instant::now() + Duration::from_secs(remaining);
    let peer = tokio::net::lookup_host((host, port))
        .await
        .ok()?
        .take(16)
        .find(|a| hosts.contains(a))?;
    Some(Route {
        peer,
        server: SocketAddr::new(peer.ip(), relay_port),
        host: host.to_owned(),
        origin: String::new(),
        #[cfg(test)]
        anchor: None,
        mode,
        credentials: TurnCredentials::new(name, secret),
        expires,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn pin_sfu_and_prefer_tls() {
        let user = Uuid::new_v4();
        let endpoints = ["127.0.0.1:8000".parse().unwrap()];
        let urls = [
            "turn:127.0.0.1:3478?transport=udp",
            "turn:127.0.0.1:3478?transport=tcp",
            "turns:127.0.0.1:443?transport=tcp",
        ];
        let mut rtc = json!({"protocolVersion":1,"mediaServer":"udp://127.0.0.1:8000","iceServers":[{"username":format!("4600:{}",user.simple()),"credential":"test","urls":urls}]});
        let route = select(&rtc, user, &endpoints, 1000).await.unwrap();
        assert!(route.mode == Mode::Tls);
        assert_eq!(route.server.port(), 443);
        assert!(select(&rtc, user, &[], 1000).await.is_none());
        assert!(select(&rtc, user, &endpoints, 4500).await.is_none());
        assert!(
            select(&rtc, Uuid::new_v4(), &endpoints, 1000)
                .await
                .is_none()
        );
        for url in [
            "turn:127.0.0.1:22?transport=tcp",
            "turn:127.0.0.2:4000?transport=tcp",
            "turns:127.0.0.1:443?transport=udp",
            "turn:127.0.0.1:3478?transport=tcp#x",
            "turn:127.0.0.1@localhost:1234?transport=tcp",
        ] {
            rtc["iceServers"][0]["urls"] = json!([urls[0], url]);
            assert!(select(&rtc, user, &endpoints, 1000).await.is_none());
        }
    }
}
