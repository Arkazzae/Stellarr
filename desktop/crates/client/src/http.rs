use crate::{ACCESS, Channel, Credentials, INVALID, Message, NETWORK, ResultWire, SESSION};
use reqwest::{Client, RequestBuilder, Url, header};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::json;
use std::time::Duration;
use stellarr_cache::{Author, HistoryPage, SyncPage};

// This is the server's single built-in desktop kind on all platforms.
pub const KIND: &str = "desktop-linux";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const BAD_ORIGIN: &str = "Podaj adres HTTPS serwera bez ścieżki.";
const MAX_BODY: usize = 16 * 1024 * 1024;

#[derive(Deserialize)]
pub struct Bootstrap {
    pub user: Author,
    pub server: Channel,
    pub channels: Vec<Room>,
}
#[derive(Deserialize)]
pub struct Room {
    #[serde(flatten)]
    pub channel: Channel,
    pub kind: String,
}

pub struct Api {
    pub origin: String,
    pub cookie: header::HeaderValue,
    pub server: String,
    client: Client,
}

fn origin(input: &str) -> ResultWire<String> {
    let url = Url::parse(input).map_err(|_| BAD_ORIGIN)?;
    let local = match url.host() {
        Some(url::Host::Ipv4(addr)) => addr.is_loopback(),
        Some(url::Host::Ipv6(addr)) => addr.is_loopback(),
        Some(url::Host::Domain("localhost")) => true,
        _ => false,
    };
    if !(url.scheme() == "https" || url.scheme() == "http" && local)
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(BAD_ORIGIN);
    }
    Ok(url.origin().ascii_serialization())
}

fn status(code: u16) -> ResultWire<()> {
    match code {
        200..=299 => Ok(()),
        401 => Err(SESSION),
        403 | 404 => Err(ACCESS),
        426 => Err("Wymagana aktualizacja aplikacji."),
        429 => Err("Zbyt wiele żądań. Spróbuj ponownie później."),
        500..=599 => Err(NETWORK),
        _ => Err("Serwer odrzucił żądanie."),
    }
}

async fn checked(request: RequestBuilder) -> ResultWire<reqwest::Response> {
    let response = request.send().await.map_err(|_| NETWORK)?;
    status(response.status().as_u16())?;
    Ok(response)
}

async fn read<T: DeserializeOwned>(request: RequestBuilder) -> ResultWire<T> {
    let mut response = checked(request).await?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| NETWORK)? {
        if bytes.len() + chunk.len() > MAX_BODY {
            return Err(INVALID);
        }
        bytes.extend_from_slice(&chunk)
    }
    serde_json::from_slice(&bytes).map_err(|_| INVALID)
}

impl Api {
    pub async fn login(creds: Credentials) -> ResultWire<Self> {
        let origin = origin(&creds.origin)?;
        let mut headers = header::HeaderMap::new();
        headers.insert(header::ORIGIN, origin.parse().map_err(|_| BAD_ORIGIN)?);
        headers.insert("x-stellarr-client", KIND.parse().unwrap());
        headers.insert("x-stellarr-client-version", VERSION.parse().unwrap());
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .default_headers(headers)
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|_| NETWORK)?;
        let request = client.post(format!("{origin}/api/auth/login")).json(
            &json!({"username":creds.username,"password":creds.password,"keepSignedIn":false}),
        );
        drop(creds.password);
        let response = checked(request).await.map_err(|err| match err {
            SESSION | ACCESS => "Nie udało się zalogować. Sprawdź konto i hasło.",
            _ => err,
        })?;
        let mut cookie: header::HeaderValue = response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|line| line.to_str().ok()?.split(';').next())
            .find(|pair| {
                pair.split_once('=').is_some_and(|(key, value)| {
                    !value.is_empty()
                        && (key == "stellarr-dev-session"
                            || key == "__Host-stellarr-session" && origin.starts_with("https://"))
                })
            })
            .ok_or("Brak sesji. Logowanie dwuetapowe nie jest obsługiwane.")?
            .parse()
            .map_err(|_| INVALID)?;
        cookie.set_sensitive(true);
        Ok(Self {
            origin,
            client,
            cookie,
            server: creds.server_id.unwrap_or_default(),
        })
    }

    fn session(&self, request: RequestBuilder) -> RequestBuilder {
        let request = request.header(header::COOKIE, self.cookie.clone());
        if self.server.is_empty() {
            request
        } else {
            request.header("x-stellarr-server", &self.server)
        }
    }
    pub async fn bootstrap(&mut self) -> ResultWire<Bootstrap> {
        let data: Bootstrap =
            read(self.session(self.client.get(format!("{}/api/bootstrap", self.origin)))).await?;
        if !self.server.is_empty() && !self.server.eq_ignore_ascii_case(&data.server.id) {
            return Err(ACCESS);
        }
        if !valid_id(&data.server.id)
            || data.channels.iter().any(|room| !valid_id(&room.channel.id))
        {
            return Err(INVALID);
        }
        self.server.clone_from(&data.server.id);
        Ok(data)
    }
    pub async fn logout(&self) -> ResultWire<()> {
        checked(self.session(self.client.post(format!("{}/api/auth/logout", self.origin)))).await?;
        Ok(())
    }
    fn path(&self, channel: &str) -> String {
        format!("{}/api/channels/{channel}/messages", self.origin)
    }
    pub async fn history(&self, channel: &str, cursor: Option<&str>) -> ResultWire<HistoryPage> {
        let request = self
            .client
            .get(self.path(channel))
            .query(&[("cursor", cursor)]);
        read(self.session(request)).await
    }
    pub async fn sync(&self, channel: &str, after: &str) -> ResultWire<SyncPage> {
        read(
            self.session(
                self.client
                    .get(format!("{}/sync", self.path(channel)))
                    .query(&[("after", after)]),
            ),
        )
        .await
    }
    pub async fn send(&self, channel: &str, content: &str, id: &str) -> ResultWire<Message> {
        let body = json!({"content":content,"clientMessageId":id});
        let message: Message =
            read(self.session(self.client.post(self.path(channel)).json(&body))).await?;
        if message.channel_id != channel {
            return Err(INVALID);
        }
        Ok(message)
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restrict_origins() {
        for value in [
            "http://[::1]:8000",
            "http://127.0.0.1",
            "http://localhost",
            "https://example.test/",
        ] {
            assert!(origin(value).is_ok());
        }
        for value in [
            "http://localhost.example",
            "http://192.168.1.1",
            "https://user@host",
            "https://host/path",
            "https://host?q",
            "https://host#tag",
            "file:///",
        ] {
            assert!(origin(value).is_err());
        }
    }
}
