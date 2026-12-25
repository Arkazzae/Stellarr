use crate::{
    ACCESS, BROKEN, Channel, Credentials, INVALID, LIMITED, MISSING, Message, NETWORK, OUTDATED,
    REJECTED, ResultWire, SESSION,
};
use reqwest::{Client, RequestBuilder, Url, header};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::json;
use std::time::Duration;
use stellarr_cache::{Author, HistoryPage, SyncPage};

// This is the server's single built-in desktop kind on all platforms.
pub const KIND: &str = "desktop-linux";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const BAD_ORIGIN: &str = "Podaj adres HTTPS serwera bez ścieżki.";
const MAX_BODY: usize = 16 * 1024 * 1024;

#[derive(Deserialize)]
pub struct Bootstrap {
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default, rename = "channelReads")]
    pub channel_reads: std::collections::HashMap<String, String>,
    #[serde(default)]
    pub messages: Vec<Message>,
    #[serde(default)]
    pub voice: std::collections::HashMap<String, Vec<crate::voice::Member>>,
    pub user: Author,
    pub server: crate::ServerInfo,
    pub channels: Vec<Room>,
    #[serde(default)]
    pub servers: Vec<crate::ServerInfo>,
    #[serde(default)]
    pub sections: Vec<Channel>,
    #[serde(default)]
    pub members: Vec<crate::Member>,
}
#[derive(Deserialize)]
pub struct Room {
    #[serde(flatten)]
    pub channel: Channel,
    #[serde(default, rename = "userLimit")]
    pub user_limit: usize,
    pub kind: String,
    #[serde(default)]
    pub topic: String,
    #[serde(rename = "sectionId")]
    pub section: Option<String>,
}

#[derive(Clone)]
pub struct Api {
    pub origin: String,
    pub cookie: header::HeaderValue,
    pub server: String,
    pub(crate) client: Client,
}

pub(crate) fn origin(input: &str) -> ResultWire<String> {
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

/// The server's own refusal, which asking again does not change. Everything
/// else may be the way to it: a lost connection, a proxy, a server starting.
pub(crate) fn refusal(error: &str) -> bool {
    matches!(error, SESSION | ACCESS | OUTDATED)
}

/// No answer, or one that says to ask later: it tells nothing of what was
/// asked for.
pub(crate) fn lost(error: &str) -> bool {
    matches!(error, NETWORK | LIMITED)
}

pub(crate) fn status(code: u16) -> ResultWire<()> {
    match code {
        200..=299 => Ok(()),
        401 => Err(SESSION),
        403 | 404 => Err(ACCESS),
        426 => Err(OUTDATED),
        429 => Err(LIMITED),
        500..=599 => Err(NETWORK),
        _ => Err(crate::REFUSED),
    }
}

pub(crate) async fn checked(request: RequestBuilder) -> ResultWire<reqwest::Response> {
    let response = request.send().await.map_err(|_| NETWORK)?;
    status(response.status().as_u16())?;
    Ok(response)
}

pub(crate) async fn read<T: DeserializeOwned>(request: RequestBuilder) -> ResultWire<T> {
    decode(checked(request).await?).await
}

pub(crate) async fn decode<T: DeserializeOwned>(response: reqwest::Response) -> ResultWire<T> {
    serde_json::from_slice(&body(response).await?).map_err(|_| INVALID)
}

/// What an answer holds, as far as an answer may go on.
pub(crate) async fn body(mut response: reqwest::Response) -> ResultWire<Vec<u8>> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| NETWORK)? {
        if bytes.len() + chunk.len() > MAX_BODY {
            return Err(INVALID);
        }
        bytes.extend_from_slice(&chunk)
    }
    Ok(bytes)
}

/// Connections to one instance, opened as they are needed and used again.
fn connections(origin: &str) -> ResultWire<Client> {
    let mut headers = header::HeaderMap::new();
    headers.insert(header::ORIGIN, origin.parse().map_err(|_| BAD_ORIGIN)?);
    headers.insert("x-stellarr-client", KIND.parse().unwrap());
    headers.insert("x-stellarr-client-version", VERSION.parse().unwrap());
    let mut client = Client::builder()
        .use_preconfigured_tls(crate::trust::instance(origin)?)
        .redirect(reqwest::redirect::Policy::none())
        .default_headers(headers)
        .user_agent(agent())
        .timeout(Duration::from_secs(15));
    // Without TLS only this machine is asked, see [origin]. A proxy from the
    // environment would get the password and the session in the clear, so as
    // in a browser it is not used for this machine.
    if origin.starts_with("http://") {
        client = client.no_proxy();
    }
    client.build().map_err(|_| NETWORK)
}

impl Api {
    /// The same session over connections of its own, for a thread that runs
    /// beside this one. The thread that opened a connection is the one that
    /// reads and writes it, so with shared ones a request waits until the
    /// other thread has a moment, and is lost if it has none.
    pub(crate) fn apart(&self) -> Self {
        let mut api = self.clone();
        if let Ok(client) = connections(&self.origin) {
            api.client = client;
        }
        api
    }
    pub(super) async fn login(
        creds: Credentials,
        access: crate::Access,
        keep: bool,
        rx: &mut tokio::sync::mpsc::Receiver<crate::Command>,
        out: &crate::Output,
    ) -> ResultWire<Option<Self>> {
        use crate::{Access, Event, Recovery};
        let origin = origin(&creds.origin)?;
        let client = connections(&origin)?;
        let session = |response: &reqwest::Response| {
            crate::auth::cookie(response, &origin, "session").ok_or(INVALID)
        };
        match &access {
            Access::Restore => {
                if let Some(cookie) = crate::kept::take(&origin).await {
                    return Ok(Some(Self {
                        origin,
                        client,
                        cookie,
                        server: creds.server_id.unwrap_or_default(),
                    }));
                }
                let facts = crate::entry::facts(&client, &origin).await?;
                out.emit(Event::Recovery(Recovery::Instance(facts))).await;
                return Ok(None);
            }
            Access::Probe => {
                let facts = crate::entry::facts(&client, &origin).await?;
                out.emit(Event::Recovery(Recovery::Instance(facts))).await;
                return Ok(None);
            }
            Access::Invite { code } => {
                let preview = crate::entry::invite(&client, &origin, code).await?;
                out.emit(Event::Recovery(Recovery::Invite(preview))).await;
                return Ok(None);
            }
            _ => {}
        }
        let registering = matches!(access, Access::Register { .. } | Access::Found { .. });
        let founding = matches!(access, Access::Found { .. });
        let joining = match &access {
            Access::Join { code }
            | Access::Provider {
                join: Some(code), ..
            } => Some(code.clone()),
            _ => None,
        };
        let cookie = if matches!(access, Access::Passkey) {
            use crate::auth::passkey;
            drop(creds.password);
            session(
                &passkey::perform(
                    &client,
                    &origin,
                    passkey::Kind::Login { keep },
                    None,
                    None,
                    rx,
                    out,
                )
                .await?,
            )?
        } else if let Access::Provider { login, .. } = &access {
            session(&crate::auth::browser(&client, &origin, login, keep, rx, out).await?)?
        } else {
            let post = |path: &str| client.post(format!("{origin}/api/auth/{path}"));
            // A password sign-in carries the mark of a device the account
            // remembered, as a browser carries the cookie, so the instance
            // can offer to skip the second step.
            let mark = if matches!(access, Access::Password | Access::Join { .. }) {
                crate::kept::trusted(&origin).await
            } else {
                None
            };
            let (request, reason) = match access {
                Access::Provider { .. }
                | Access::Passkey
                | Access::Restore
                | Access::Probe
                | Access::Invite { .. } => {
                    unreachable!()
                }
                Access::Found {
                    email,
                    display_name,
                    code,
                    server,
                } => {
                    let body = json!({
                        "email":email, "username":creds.username,
                        "displayName":display_name, "password":creds.password,
                        "setupCode":code.reveal().trim(),
                        "initialServer":{
                            "name":server.name, "description":server.description,
                            "textChannelName":server.text,
                            "voiceChannelName":server.voice.unwrap_or_default(),
                        }
                    });
                    (
                        post("register").json(&body),
                        "Sprawdź dane, hasło i kod rejestracji.",
                    )
                }
                Access::Redeem { credential } => {
                    let body =
                        json!({"credential":credential.reveal().trim(),"keepSignedIn":false});
                    (
                        post("recovery/redeem").json(&body),
                        crate::entry::REDEEM_REFUSED,
                    )
                }
                Access::Forgot { email } => {
                    checked(post("password/forgot").json(&json!({"email":email}))).await?;
                    out.emit(Event::Recovery(Recovery::Requested)).await;
                    return Ok(None);
                }
                Access::Reset { token } => {
                    let token = crate::auth::token(&origin, token.reveal())?;
                    let body = json!({"token":token.reveal(),"newPassword":creds.password});
                    let response = post("password/reset")
                        .json(&body)
                        .send()
                        .await
                        .map_err(|_| NETWORK)?;
                    if response.status().as_u16() == 400 {
                        return Err("Sprawdź link i wymagania dotyczące hasła.");
                    }
                    status(response.status().as_u16())?;
                    out.emit(Event::Recovery(Recovery::Reset)).await;
                    return Ok(None);
                }
                Access::Register {
                    email,
                    display_name,
                    code,
                    founder,
                } => {
                    let mut body = json!({
                        "email":email, "username":creds.username,
                        "displayName":display_name, "password":creds.password
                    });
                    let code = code.reveal().trim();
                    let code = if !founder && code.contains('/') {
                        let url = Url::parse(code).map_err(|_| INVALID)?;
                        let path = url.path().strip_prefix("/invite/").ok_or(INVALID)?;
                        if url.origin().ascii_serialization() != origin
                            || path.contains('/')
                            || !url.username().is_empty()
                            || url.password().is_some()
                        {
                            return Err("Zaproszenie musi pochodzić z tej instancji.");
                        }
                        path.to_string()
                    } else {
                        code.to_string()
                    };
                    body[if founder { "setupCode" } else { "inviteCode" }] = json!(code);
                    (
                        post("register").json(&body),
                        "Sprawdź dane, hasło i kod rejestracji.",
                    )
                }
                Access::Password | Access::Join { .. } => {
                    let body = json!({
                        "username":creds.username, "password":creds.password,"keepSignedIn":keep
                    });
                    let request = post("login").json(&body);
                    (
                        match &mark {
                            Some(mark) => request.header(header::COOKIE, mark.clone()),
                            None => request,
                        },
                        crate::entry::LOGIN_FAILED,
                    )
                }
            };
            drop(creds.password);
            let response = request.send().await.map_err(|_| NETWORK)?;
            let code = response.status().as_u16();
            if reason == crate::entry::LOGIN_FAILED {
                match code {
                    401 => return Err(crate::entry::LOGIN_REFUSED),
                    500..=599 => return Err(BROKEN),
                    _ => (),
                }
            }
            if registering && code == 400 {
                let problem: serde_json::Value = decode(response).await.unwrap_or_default();
                return Err(crate::entry::refusal(&problem));
            }
            if registering && code == 429 {
                return Err(crate::entry::TOO_MANY);
            }
            if matches!(code, 400 | 401 | 403 | 409) {
                return Err(reason);
            }
            status(code)?;
            if let Some(preauth) = crate::auth::cookie(&response, &origin, "preauth") {
                // A sign-in left waiting starts over like an expired session.
                crate::auth::challenge(&client, &origin, preauth, mark, response, rx, out)
                    .await
                    .map_err(at_sign_in)?
            } else if let Ok(cookie) = session(&response) {
                cookie
            } else {
                #[derive(Deserialize, Default)]
                struct Answer {
                    #[serde(default)]
                    status: String,
                }
                let answer: Answer = decode(response).await.unwrap_or_default();
                if answer.status != "security_recovery_required" {
                    return Err(INVALID);
                }
                out.emit(Event::Recovery(Recovery::Redeem)).await;
                return Ok(None);
            }
        };
        if founding {
            crate::entry::founded(&client, &origin, &cookie, rx, out).await?;
        }
        let mut server = creds.server_id.unwrap_or_default();
        if let Some(code) = joining {
            // An invite that stopped working still leaves the person signed in.
            if let Ok(joined) = crate::entry::join(&client, &origin, &cookie, &code).await {
                server = joined;
            }
        }
        Ok(Some(Self {
            origin,
            client,
            cookie,
            server,
        }))
    }

    pub(crate) fn session(&self, request: RequestBuilder) -> RequestBuilder {
        let request = request.header(header::COOKIE, self.cookie.clone());
        if self.server.is_empty() {
            request
        } else {
            request.header("x-stellarr-server", &self.server)
        }
    }
    pub async fn bootstrap(&mut self) -> ResultWire<Bootstrap> {
        let request = self.session(self.client.get(format!("{}/api/bootstrap", self.origin)));
        let response = request.send().await.map_err(|_| NETWORK)?;
        // Why the app does not open is said as the web says it
        // (lib/api/errors.ts), which tells more apart than `status` does.
        match response.status().as_u16() {
            400 | 422 => return Err(REJECTED),
            404 => return Err(MISSING),
            500..=599 => return Err(BROKEN),
            code => status(code)?,
        }
        let data: Bootstrap = decode(response).await?;
        if !self.server.is_empty() && !self.server.eq_ignore_ascii_case(&data.server.id) {
            return Err(ACCESS);
        }
        if !valid_id(&data.server.id)
            || data.servers.iter().any(|server| !valid_id(&server.id))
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
    pub(crate) fn path(&self, channel: &str) -> String {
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
    pub async fn mark_read(&self, channel: &str) -> ResultWire<String> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Receipt {
            channel_id: String,
            last_read_at: String,
        }
        let receipt: Receipt = read(
            self.session(
                self.client
                    .put(format!("{}/api/channels/{channel}/read", self.origin)),
            ),
        )
        .await?;
        if receipt.channel_id != channel {
            return Err(INVALID);
        }
        Ok(receipt.last_read_at)
    }
    /// Saves the account's status line and nothing else of its profile, and
    /// returns it as the server keeps it.
    pub async fn save_status(&self, text: &str) -> ResultWire<String> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Saved {
            #[serde(default)]
            custom_status: Option<String>,
        }
        let body = serde_json::json!({ "customStatus": text });
        let url = format!("{}/api/me", self.origin);
        let saved: Saved = read(self.session(self.client.patch(url)).json(&body)).await?;
        Ok(saved.custom_status.unwrap_or_default())
    }
    pub(crate) fn target(&self, id: &str) -> ResultWire<String> {
        if !valid_id(id) {
            return Err(INVALID);
        }
        Ok(format!("{}/api/messages/{id}", self.origin))
    }
    pub async fn delete(&self, id: &str) -> ResultWire<()> {
        checked(self.session(self.client.delete(self.target(id)?))).await?;
        Ok(())
    }
    pub async fn like(&self, id: &str, add: bool) -> ResultWire<serde_json::Value> {
        let url = format!("{}/reactions/{}", self.target(id)?, crate::HEART);
        read(self.session(if add {
            self.client.put(url)
        } else {
            self.client.delete(url)
        }))
        .await
    }
    pub async fn send(
        &self,
        channel: &str,
        content: &str,
        id: &str,
        mode: &crate::Compose,
        attachments: &[String],
    ) -> ResultWire<Message> {
        use crate::Compose;
        let request = match mode {
            Compose::Edit(target) => self
                .client
                .patch(self.target(target)?)
                .json(&json!({"content":content})),
            _ => {
                let mut body = json!({"content":content,"clientMessageId":id});
                if let Compose::Reply(target) = mode {
                    body["replyToMessageId"] = json!(target);
                }
                if !attachments.is_empty() {
                    body["attachmentIds"] = json!(attachments);
                }
                self.client.post(self.path(channel)).json(&body)
            }
        };
        let message: Message = read(self.session(request)).await?;
        // The server may list the files in its own order.
        if message.channel_id != channel
            || message.attachments.len() < attachments.len()
            || !attachments
                .iter()
                .all(|id| message.attachments.iter().any(|a| &a.id == id))
        {
            return Err(INVALID);
        }
        Ok(message)
    }
}

/// Names this app and system in the account's session list, as a browser does.
/// No machine name, user name or build detail beyond the release.
pub(crate) fn agent() -> String {
    let system = match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "Mac OS X",
        _ => "Linux",
    };
    format!("Stellarr-Desktop/{VERSION} ({system})")
}

pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// A sign-in step left waiting starts over; in the settings the same timeout
/// only cancels the change.
fn at_sign_in(e: &'static str) -> &'static str {
    if e == crate::chat_ops::security::say::EXPIRED {
        crate::auth::TOOK_TOO_LONG
    } else {
        e
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_sign_in_left_waiting_starts_over() {
        assert_eq!(
            at_sign_in(crate::chat_ops::security::say::EXPIRED),
            crate::auth::TOOK_TOO_LONG
        );
        assert_eq!(at_sign_in(NETWORK), NETWORK);
    }
    #[test]
    fn the_session_list_names_this_app_and_system_only() {
        let agent = agent();
        assert!(agent.starts_with(&format!("Stellarr-Desktop/{VERSION} (")));
        assert!(
            ["(Linux)", "(Windows)", "(Mac OS X)"]
                .iter()
                .any(|s| agent.ends_with(s))
        );
    }
    #[test]
    fn account_links_are_scoped() {
        assert_eq!(
            crate::account_url("https://example.test/", "/login").unwrap(),
            "https://example.test/login"
        );
        assert!(crate::account_url("https://example.test", "//evil.test").is_err());
        assert!(crate::account_url("https://user:pass@example.test", "/forgot-password").is_err());
    }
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

    /// Runs the ignored test below with a proxy in its environment, where a
    /// client looks for one as it is made.
    #[test]
    fn no_proxy_hears_what_is_said_to_this_machine() {
        let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        proxy.set_nonblocking(true).unwrap();
        let address = format!("http://{}", proxy.local_addr().unwrap());
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child.args(["http::tests::this_machine_answers", "--exact", "--ignored"]);
        for name in ["NO_PROXY", "no_proxy", "REQUEST_METHOD"] {
            child.env_remove(name);
        }
        for name in ["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"] {
            child.env(name, &address);
        }
        let ran = child.output().unwrap();
        assert!(proxy.accept().is_err(), "the proxy was asked");
        let said = String::from_utf8_lossy(&ran.stdout);
        assert!(ran.status.success(), "{said}");
        assert!(said.contains("1 passed"), "{said}");
    }
    #[tokio::test]
    #[ignore = "needs a proxy in its environment, see above"]
    async fn this_machine_answers() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", server.local_addr().unwrap());
        let answer = tokio::spawn(async move {
            let (mut stream, _) = server.accept().await.unwrap();
            let mut asked = [0; 1024];
            assert!(stream.read(&mut asked).await.unwrap() > 0);
            let ok = b"HTTP/1.1 204 No Content\r\n\r\n";
            stream.write_all(ok).await.unwrap();
        });
        let request = connections(&origin).unwrap().get(&origin);
        let request = request.timeout(Duration::from_secs(5));
        checked(request).await.unwrap();
        answer.await.unwrap();
    }
}
