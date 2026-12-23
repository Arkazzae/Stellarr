//! Where a launch's files are. The server gives most activities a folder on
//! its own address, whose name is the launch's key. One with an activity
//! domain (`STELLARR_ACTIVITY_DOMAIN`) gives every release an origin under
//! it and lets a launch in by a ticket, which works once and brings a cookie.
//! The app makes that trade itself, so that a page can load again without a
//! new launch. Only the cookie goes to such an origin, never the account's
//! session, and a certificate the person accepted for the server by hand
//! does not count there.
use super::*;
use reqwest::{RequestBuilder, StatusCode, Url, header};
use tokio_rustls::rustls::{ClientConfig, Error as TlsError};

/// The activity's own address has no certificate that a browser would take.
pub const CERTIFICATE: &str = "Adres tej aktywności nie ma ważnego certyfikatu.";
/// What the server names the cookie, before the place it is for.
const COOKIE: &str = "__Host-stellarr-act-";
/// How long the activity's own origin has to answer.
const PATIENCE: Duration = Duration::from_secs(10);

/// What an activity's own origin gives its files by. Debug leaves it out.
#[derive(Clone, PartialEq, Eq)]
pub struct Cookie {
    pub name: String,
    pub value: String,
}
impl std::fmt::Debug for Cookie {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Cookie")
    }
}

/// The files of one launch.
pub(super) struct Files {
    /// The address their paths go on, its last `/` included.
    root: String,
    pub(super) cookie: Option<Cookie>,
}

impl Files {
    pub(super) async fn of(api: &Api, launch: &Value) -> ResultWire<Self> {
        let raw = launch["src"]
            .as_str()
            .filter(|s| s.len() <= 2048)
            .ok_or(INVALID)?;
        let instance = Url::parse(page::own_origin(api)).map_err(|_| INVALID)?;
        if let Some(root) = shared(&instance, raw) {
            return Ok(Self { root, cookie: None });
        }
        let start = own(&instance, raw).ok_or(INVALID)?;
        let origin = start.origin().ascii_serialization();
        // The app's log names neither the release nor the domain.
        crate::journal::hide(&origin);
        let domain = start.host_str().and_then(|host| host.split_once('.'));
        crate::journal::hide(domain.ok_or(INVALID)?.1);
        let cookie = trade(ask(api, start)?).await?;
        Ok(Self {
            root: format!("{origin}/"),
            cookie: Some(cookie),
        })
    }
    /// The release's page.
    pub(super) fn page(&self) -> String {
        format!("{}index.html", self.root)
    }
    /// A request for one of the files, which follows no redirect and has no
    /// account session.
    pub(super) fn get(&self, api: &Api, name: &str) -> ResultWire<RequestBuilder> {
        let address = Url::parse(&format!("{}{name}", self.root)).map_err(|_| INVALID)?;
        let Some(Cookie { name, value }) = &self.cookie else {
            // On the address the session itself goes to.
            return Ok(api.client.get(format!("{}{}", api.origin, address.path())));
        };
        Ok(ask(api, address)?.header(header::COOKIE, format!("{name}={value}")))
    }
}

/// The folder of a launch whose files are on the instance's own address.
fn shared(instance: &Url, raw: &str) -> Option<String> {
    let src = instance.join(raw).ok()?;
    let key = src
        .path()
        .strip_prefix("/_activity/")?
        .strip_suffix("/index.html")?;
    let plain = src.username().is_empty()
        && src.password().is_none()
        && src.query().is_none()
        && src.fragment().is_none();
    (src.origin() == instance.origin() && plain && id(key)).then(|| {
        format!(
            "{}/_activity/{key}/",
            instance.origin().ascii_serialization()
        )
    })
}

/// The start of a launch with an origin of its own, written as the server
/// writes it: a release's 48 digits under a domain that has nothing to do
/// with the instance's name but may lie below it, the instance's port, and
/// the ticket.
fn own(instance: &Url, raw: &str) -> Option<Url> {
    let start = Url::parse(raw).ok().filter(|url| url.as_str() == raw)?;
    let (Some(url::Host::Domain(host)), Some(home)) = (start.host(), instance.host_str()) else {
        return None;
    };
    let (label, domain) = host.split_once('.')?;
    let ticket = start.path().strip_prefix("/_stellarr/start/")?;
    let under = |name: &str, above: &str| {
        name.strip_suffix(above)
            .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
    };
    let fits = start.scheme() == "https"
        && start.port_or_known_default() == instance.port_or_known_default()
        && start.username().is_empty()
        && start.password().is_none()
        && start.query().is_none()
        && start.fragment().is_none()
        && label.len() == 48
        && label
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        && !domain.is_empty()
        && !domain.ends_with('.')
        && !under(home, domain)
        && id(ticket);
    fits.then_some(start)
}

/// An id as the server writes it.
fn id(text: &str) -> bool {
    uuid::Uuid::parse_str(text).is_ok_and(|id| id.hyphenated().to_string() == text)
}

/// A request to an activity's own origin, over connections that know neither
/// the account nor the certificates accepted by hand.
fn ask(api: &Api, address: Url) -> ResultWire<RequestBuilder> {
    #[cfg(any(test, feature = "fixtures"))]
    if api.origin.starts_with("http://127.0.0.1:") {
        // A test's server answers for every name on its loopback port, under
        // the path that the image's proxy gives an activity's own name.
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| NETWORK)?;
        let host = address.host_str().unwrap_or_default();
        return Ok(client
            .get(format!("{}/_activity-files{}", api.origin, address.path()))
            .header(header::HOST, host));
    }
    let _ = api;
    Ok(strict().ok_or(NETWORK)?.get(address))
}
fn strict() -> Option<reqwest::Client> {
    let tls = ClientConfig::builder_with_provider(crate::trust::provider())
        .with_safe_default_protocol_versions()
        .ok()?
        .with_root_certificates(crate::trust::roots())
        .with_no_client_auth();
    reqwest::Client::builder()
        .use_preconfigured_tls(tls)
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .referer(false)
        .user_agent(crate::http::agent())
        .timeout(PATIENCE)
        .build()
        .ok()
}

/// The cookie for a ticket. The answer is the server's one redirect to the
/// page, which is not followed, and what comes after its head is not read.
async fn trade(request: RequestBuilder) -> ResultWire<Cookie> {
    let answer = request.send().await.map_err(|error| unanswered(&error))?;
    let headers = answer.headers();
    let onward = headers.get(header::LOCATION).map(|v| v.as_bytes());
    if answer.status() != StatusCode::FOUND || onward != Some(b"/index.html".as_slice()) {
        return Err(INVALID);
    }
    let mut cookies = headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|line| line.to_str().ok()?.split(';').next()?.split_once('='))
        .filter(|(name, _)| name.starts_with(COOKIE));
    let (Some((name, value)), None) = (cookies.next(), cookies.next()) else {
        return Err(INVALID);
    };
    let place = &name[COOKIE.len()..];
    let place = place
        .strip_prefix("personal-")
        .or_else(|| place.strip_prefix("voice-"));
    if !place.is_some_and(id) || !id(value) {
        return Err(INVALID);
    }
    Ok(Cookie {
        name: name.to_owned(),
        value: value.to_owned(),
    })
}

/// Why the activity's own origin gave no answer: its certificate, or anything
/// else on the way.
fn unanswered(error: &reqwest::Error) -> &'static str {
    let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(error) = cause {
        if let Some(TlsError::InvalidCertificate(_)) = error.downcast_ref() {
            return CERTIFICATE;
        }
        // An I/O error names the cause of what it carries, not what it carries.
        let carried = error
            .downcast_ref::<std::io::Error>()
            .and_then(|e| e.get_ref());
        cause = match carried {
            Some(carried) => Some(carried),
            None => error.source(),
        };
    }
    NETWORK
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "0b1c2d3e-4f50-4617-8293-a4b5c6d7e8f9";

    #[test]
    fn a_folder_is_taken_on_the_servers_own_address_only() {
        let instance = Url::parse("https://chat.test").unwrap();
        let folder = format!("https://chat.test/_activity/{KEY}/");
        for raw in [
            format!("{folder}index.html"),
            format!("/_activity/{KEY}/index.html"),
        ] {
            assert_eq!(shared(&instance, &raw).as_ref(), Some(&folder), "{raw}");
        }
        let src = format!("{folder}index.html");
        for bad in [
            src.replace("chat.test", "chat.test.example.org"),
            src.replace("https:", "http:"),
            src.replace("chat.test", "a@chat.test"),
            src.replace("chat.test", "chat.test:8443"),
            src.replace(KEY, ".."),
            src.replace(KEY, "%2F"),
            src.replace(KEY, &KEY.to_uppercase()),
            src.replace("index.html", "a/index.html"),
            format!("{src}?q"),
            format!("{src}#q"),
            "https://chat.test/files/index.html".into(),
        ] {
            assert_eq!(shared(&instance, &bad), None, "{bad}");
        }
    }

    #[test]
    fn a_start_is_taken_as_the_server_writes_it_only() {
        let label = "0123456789abcdef".repeat(3);
        let start = |host: &str| format!("https://{label}.{host}/_stellarr/start/{KEY}");
        let at = |instance: &str, raw: &str| {
            own(&Url::parse(instance).unwrap(), raw).map(|url| url.origin().ascii_serialization())
        };
        for (instance, raw) in [
            ("https://chat.test", start("games.test")),
            // Under the instance's own name, which the server allows.
            ("https://chat.test", start("games.chat.test")),
            // Beside it under the same domain.
            ("https://chat.example.org", start("games.example.org")),
            ("https://chat.test:8443", start("games.test:8443")),
        ] {
            let origin = raw.split("/_stellarr").next().unwrap();
            assert_eq!(at(instance, &raw).as_deref(), Some(origin), "{raw}");
        }
        let good = start("games.test");
        for raw in [
            good.replace("https:", "http:"),
            start("games.test:8443"),
            start("games.test:443"),
            good.replace("https://", "https://a@"),
            good.replace("https://", "https://a:b@"),
            format!("{good}?q"),
            format!("{good}#q"),
            format!("{good}/"),
            good.replace(&label, &label.to_uppercase()),
            good.replace(&label, &label[1..]),
            good.replace(&label, &format!("{label}0")),
            good.replace(&label, &label.replace('a', "g")),
            good.replace(&format!("{label}."), &format!("x.{label}.")),
            good.replace(KEY, &KEY.to_uppercase()),
            good.replace(KEY, "ticket"),
            good.replace("start", "begin"),
            good.replace("/_stellarr", "/x/../_stellarr"),
            good.replace("games.test", "games.test."),
            // The instance itself, and what it lies under.
            start("chat.test"),
            start("test"),
            format!("https://chat.test/_stellarr/start/{KEY}"),
            format!("https://127.0.0.1/_stellarr/start/{KEY}"),
            format!("https://[::1]/_stellarr/start/{KEY}"),
            format!("https://{label}/_stellarr/start/{KEY}"),
            format!("/_stellarr/start/{KEY}"),
        ] {
            assert_eq!(at("https://chat.test", &raw), None, "{raw}");
        }
    }

    #[tokio::test]
    async fn only_a_certificate_a_browser_takes_will_do() {
        use crate::trust::fixture::{acceptor, https, quick_start};
        let ask = |origin: &str| strict().unwrap().get(format!("{origin}/")).send();
        let (certificate, key) = quick_start();
        let origin = https(acceptor(certificate, key)).await;
        assert_eq!(unanswered(&ask(&origin).await.unwrap_err()), CERTIFICATE);
        let gone = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("https://{}", gone.local_addr().unwrap());
        drop(gone);
        assert_eq!(unanswered(&ask(&origin).await.unwrap_err()), NETWORK);
    }
}
