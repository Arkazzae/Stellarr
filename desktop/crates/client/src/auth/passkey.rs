//! Native WebAuthn client. Only server options cross HTTP. The PIN goes to
//! libfido2 or to the key itself, and the private credential never enters
//! the client.
use super::*;
use data_encoding::BASE64URL_NOPAD as B64;
use ring::digest::{SHA256, digest};
use serde_json::Value;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

#[cfg(any(test, target_os = "macos"))]
mod at_work;
#[cfg(any(test, target_os = "macos"))]
mod ctap;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "macos")]
pub use at_work::let_security_keys_go;

/// The server did not take the answer.
const REJECTED: &str = "Ten klucz dostępu nie został przyjęty.";
/// No answer: the system's window was closed, or ran out of time.
const CLOSED: &str = "Nie użyto klucza dostępu. Spróbuj ponownie albo wybierz inny sposób.";
const ORIGIN: &str = "Klucz dostępu wymaga zgodnej domeny HTTPS instancji.";
const UNAVAILABLE: &str = "Klucze dostępu nie działają na tym serwerze.";
/// What a second step says when a key did not confirm it, as the web's
/// `passkeyMessage`: the key's own reasons stay, the rest is a try that failed.
pub(super) fn said(error: &'static str) -> &'static str {
    match error {
        crate::LIMITED => step::TOO_MANY,
        NETWORK | INVALID | crate::ACCESS | crate::REFUSED => step::FAILED,
        own => own,
    }
}
/// Why a key was not used, and what that leaves the page with.
#[derive(Clone, Copy, PartialEq, Debug)]
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
enum Fail {
    /// The step is over.
    End(&'static str),
    /// The person can mend it, and try again on the same page.
    Mend(&'static str),
    /// One try of the PIN is left, and none was sent now. The number is the
    /// key's: only a PIN typed again after this is let through to it.
    LastTry(&'static str, u64),
}
/// When to let a key go: nobody waits for it any more, or the time ran out.
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
struct Watch {
    stop: Arc<AtomicBool>,
    until: Instant,
}
#[cfg(any(test, target_os = "macos"))]
impl Watch {
    fn over(&self) -> bool {
        self.stop.load(Ordering::Relaxed) || Instant::now() >= self.until
    }
}
/// Stops what is watched once the page that waits for it is gone, whatever
/// took it away.
struct Leave(Arc<AtomicBool>);
impl Drop for Leave {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    /// `keep` asks the instance for the long session the web's "keep me
    /// signed in" box asks for.
    Login {
        keep: bool,
    },
    /// `remember` asks the instance to remember this device, as the second
    /// step's box does; the box may change until the key is used.
    Second {
        remember: bool,
    },
    Create {
        remember: bool,
    },
}

#[derive(Clone)]
struct User {
    id: Vec<u8>,
    name: String,
    display: String,
}
#[derive(Clone)]
struct Options {
    rp: String,
    client: Vec<u8>,
    ids: Vec<Vec<u8>>,
    user: Option<User>,
    timeout: u32,
}

fn field<'a>(v: &'a Value, k: &str) -> ResultWire<&'a str> {
    v[k].as_str()
        .filter(|s| !s.is_empty() && s.len() <= 2048 && !s.chars().any(char::is_control))
        .ok_or(INVALID)
}
fn bytes(v: &Value, key: &str, max: usize) -> ResultWire<Vec<u8>> {
    let b = B64.decode(field(v, key)?.as_bytes()).map_err(|_| INVALID)?;
    if b.is_empty() || b.len() > max {
        return Err(INVALID);
    }
    Ok(b)
}
fn domain(origin: &str) -> ResultWire<String> {
    let url = url::Url::parse(origin).map_err(|_| ORIGIN)?;
    let host = url.domain().ok_or(ORIGIN)?;
    if url.origin().ascii_serialization() != origin
        || (url.scheme() != "https"
            && !(cfg!(test) && host == "localhost" && url.scheme() == "http"))
        || host.len() > 253
        || host.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
    {
        return Err(ORIGIN);
    }
    Ok(host.into())
}
impl Options {
    fn parse(origin: &str, kind: Kind, v: Value) -> ResultWire<Self> {
        let rp = domain(origin)?;
        let create = matches!(kind, Kind::Create { .. });
        let (site, selection, list) = if create {
            (
                &v["rp"]["id"],
                &v["authenticatorSelection"],
                "excludeCredentials",
            )
        } else {
            (&v["rpId"], &v, "allowCredentials")
        };
        if site != &rp {
            return Err(ORIGIN);
        }
        if selection["userVerification"] != "required" || !v["extensions"].is_null() {
            return Err(INVALID);
        }
        let timeout = v["timeout"]
            .as_u64()
            .filter(|n| *n > 0)
            .ok_or(INVALID)?
            .min(120_000) as u32;
        let challenge = bytes(&v, "challenge", 32)?;
        if challenge.len() != 32 {
            return Err(INVALID);
        }
        let descriptors = v[list]
            .as_array()
            .filter(|d| d.len() <= 128)
            .ok_or(INVALID)?;
        if !create && (matches!(kind, Kind::Login { .. }) != descriptors.is_empty()) {
            return Err(INVALID);
        }
        let mut ids = Vec::new();
        for d in descriptors {
            if d["type"] != "public-key" {
                return Err(INVALID);
            }
            ids.push(bytes(d, "id", 1023)?);
        }
        let user = if create {
            if v["attestation"] != "none"
                || !v["pubKeyCredParams"].as_array().is_some_and(|p| {
                    p.iter()
                        .any(|e| e["type"] == "public-key" && e["alg"] == -7)
                })
            {
                return Err(INVALID);
            }
            let u = &v["user"];
            Some(User {
                id: bytes(u, "id", 64)?,
                name: field(u, "name")?.into(),
                display: field(u, "displayName")?.into(),
            })
        } else {
            None
        };
        let action = if create {
            "webauthn.create"
        } else {
            "webauthn.get"
        };
        let client=serde_json::to_vec(&json!({"type":action,"origin":origin,"challenge":B64.encode(&challenge),"crossOrigin":false})).map_err(|_|INVALID)?;
        Ok(Self {
            rp,
            client,
            ids,
            user,
            timeout,
        })
    }
    fn response(
        &self,
        id: &[u8],
        auth: &[u8],
        signature: &[u8],
        handle: &[u8],
    ) -> ResultWire<Value> {
        if id.is_empty()
            || id.len() > 1023
            || auth.len() < 37
            || auth.len() > 65535
            || auth[..32] != *digest(&SHA256, self.rp.as_bytes()).as_ref()
            || auth[32] & 5 != 5
        {
            return Err(REJECTED);
        }
        let mut response = json!({"clientDataJSON":B64.encode(&self.client)});
        let listed = self.ids.iter().any(|v| v == id);
        if self.user.is_some() {
            if listed
                || auth[32] & 64 == 0
                || auth.len() <= 55 + id.len()
                || u16::from_be_bytes([auth[53], auth[54]]) as usize != id.len()
                || &auth[55..55 + id.len()] != id
            {
                return Err(REJECTED);
            }
            // WebAuthn "none": strip identifying attestation and AAGUID.
            let mut object = b"\xa3\x63fmt\x64none\x67attStmt\xa0\x68authData".to_vec();
            if auth.len() <= 255 {
                object.extend_from_slice(&[0x58, auth.len() as u8]);
            } else {
                object.push(0x59);
                object.extend_from_slice(&(auth.len() as u16).to_be_bytes());
            }
            object.extend_from_slice(&auth[..37]);
            object.extend_from_slice(&[0; 16]);
            object.extend_from_slice(&auth[53..]);
            response["attestationObject"] = json!(B64.encode(&object));
            response["transports"] = json!([]);
        } else {
            if (!self.ids.is_empty() && !listed)
                || (self.ids.is_empty() && handle.is_empty())
                || handle.len() > 64
                || signature.is_empty()
                || signature.len() > 4096
                || auth[32] & 64 != 0
            {
                return Err(REJECTED);
            }
            response["authenticatorData"] = json!(B64.encode(auth));
            response["signature"] = json!(B64.encode(signature));
            response["userHandle"] = json!((!handle.is_empty()).then(|| B64.encode(handle)));
        }
        let id = B64.encode(id);
        Ok(
            json!({"id":id,"rawId":id,"type":"public-key","response":response,"clientExtensionResults":{}}),
        )
    }
}
#[cfg(any(windows, target_os = "linux"))]
unsafe fn buffer<'a>(ptr: *const u8, len: usize) -> ResultWire<&'a [u8]> {
    if len == 0 {
        return Ok(&[]);
    }
    if ptr.is_null() || len > 65535 {
        return Err(REJECTED);
    }
    // SAFETY: caller keeps the owning native response alive until encoding.
    Ok(unsafe { std::slice::from_raw_parts(ptr, len) })
}

/// One try with a key. `consent` is the key whose last try the person has been
/// told of and typed the PIN again for.
fn native(
    options: Options,
    pin: Secret,
    consent: Option<u64>,
    watch: &Watch,
) -> Result<Value, Fail> {
    #[cfg(test)]
    if options.rp == "localhost" {
        return tests::answer(&options, &pin, consent, watch);
    }
    #[cfg(target_os = "macos")]
    {
        macos::perform(&options, &pin, consent, watch)
    }
    // These systems wait for the key themselves, and count its tries.
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (consent, watch);
        #[cfg(windows)]
        let answer = {
            drop(pin);
            windows::perform(options)
        };
        #[cfg(target_os = "linux")]
        let answer = linux::perform(options, pin);
        answer.map_err(Fail::End)
    }
}

pub(crate) async fn perform(
    client: &Client,
    origin: &str,
    kind: Kind,
    challenge: Option<(&str, &HeaderValue)>,
    name: Option<&str>,
    rx: &mut mpsc::Receiver<Command>,
    out: &Output,
) -> ResultWire<Response> {
    domain(origin)?;
    let (path, begin, end) = match kind {
        Kind::Login { .. } => ("passkey", "options", "login"),
        Kind::Second { .. } => ("mfa/passkey", "options", "verify"),
        Kind::Create { .. } => ("mfa/enroll/passkey", "start", "confirm"),
    };
    let post = |step: &str| client.post(format!("{origin}/api/auth/{path}/{step}"));
    let mut body = json!({});
    let mut request = post(begin);
    if let Some((id, cookie)) = challenge {
        body["challengeId"] = json!(id);
        request = request.header(COOKIE, cookie.clone());
    }
    let options = request.json(&body).send().await.map_err(|_| NETWORK)?;
    match options.status().as_u16() {
        // The step ran out, which the web says of the key as well.
        401 => return Err(REJECTED),
        404 | 409 | 503 => return Err(UNAVAILABLE),
        code => http::status(code)?,
    }
    let token = match challenge {
        Some((_, token)) => token.clone(),
        None => cookie(&options, origin, "passkey").ok_or(INVALID)?,
    };
    let options = Options::parse(origin, kind, http::decode(options).await?)?;
    let deadline = Duration::from_millis(options.timeout as u64);
    let mut remember = match kind {
        Kind::Login { .. } => false,
        Kind::Second { remember } | Kind::Create { remember } => remember,
    };
    let until = Instant::now() + deadline;
    let response = timeout(deadline, async {
        out.emit(Event::Enrollment(Enrollment::Key(origin.into())))
            .await;
        let mut told = None;
        loop {
            let pin = loop {
                match rx.recv().await {
                    Some(Command::Enroll(Enroll::UseKey(pin))) => break pin,
                    Some(Command::Enroll(Enroll::Remember(on))) => {
                        remember = on && !matches!(kind, Kind::Login { .. });
                    }
                    None | Some(Command::Enroll(Enroll::Cancel)) => return Err(CLOSED),
                    _ => continue,
                }
            };
            // An empty field says yes to nothing.
            let consent = if pin.reveal().is_empty() {
                None
            } else {
                told.take()
            };
            let stop = Arc::default();
            let _leave = Leave(Arc::clone(&stop));
            let (options, watch) = (options.clone(), Watch { stop, until });
            let mut job =
                tokio::task::spawn_blocking(move || native(options, pin, consent, &watch));
            // Closing the native dialog is platform-specific. On local cancel,
            // discard even an already queued result before committing to HTTP.
            let made = loop {
                tokio::select! {
                    biased;
                    command=rx.recv()=>if matches!(command,None|Some(Command::Enroll(Enroll::Cancel))){
                        job.abort();
                        return Err(CLOSED);
                    },
                    result=&mut job=>break result.map_err(|_|REJECTED)?,
                }
            };
            let why = match made {
                Ok(answer) => return Ok(answer),
                Err(Fail::End(why)) => return Err(why),
                Err(Fail::Mend(why)) => why,
                Err(Fail::LastTry(why, key)) => {
                    told = Some(key);
                    why
                }
            };
            // A press from before this is said is no answer to it.
            while let Ok(command) = rx.try_recv() {
                match command {
                    Command::Enroll(Enroll::Cancel) => return Err(CLOSED),
                    Command::Enroll(Enroll::Remember(on)) => {
                        remember = on && !matches!(kind, Kind::Login { .. });
                    }
                    _ => {}
                }
            }
            out.emit(Event::Enrollment(Enrollment::Again(why))).await;
        }
    })
    .await
    .map_err(|_| CLOSED)??;
    body["response"] = response;
    match kind {
        Kind::Login { keep } => body["keepSignedIn"] = json!(keep),
        Kind::Second { .. } => body["rememberDevice"] = json!(remember),
        Kind::Create { .. } => {
            body["name"] = json!(name.unwrap_or("Stellarr Desktop"));
            body["rememberDevice"] = json!(remember);
        }
    }
    let result = post(end)
        .header(COOKIE, token)
        .json(&body)
        .send()
        .await
        .map_err(|_| NETWORK)?;
    if matches!(result.status().as_u16(), 400 | 401 | 403) {
        return Err(REJECTED);
    }
    http::status(result.status().as_u16())?;
    Ok(result)
}
