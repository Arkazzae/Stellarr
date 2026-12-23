//! Which servers this computer trusts. A certificate from a public authority
//! or from one in the system's own store is trusted as a browser trusts it.
//! Any other certificate, such as the one a quick-start server makes for
//! itself, is trusted only once the person has compared its SHA-256
//! fingerprint and accepted it for that one address. The fingerprint is then
//! pinned: a different certificate from that address is refused and named
//! beside the trusted one, so a renewal can be accepted again knowingly and
//! an impostor is never let through unseen.
use crate::{Event, NETWORK, ResultWire};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError},
};
use tokio_rustls::rustls::{
    ClientConfig, DigitallySignedStruct, Error, RootCertStore, SignatureScheme,
    client::{
        WebPkiServerVerifier,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    },
    crypto::{CryptoProvider, ring},
    pki_types::{CertificateDer, ServerName, UnixTime},
};

/// A connection ended on a certificate this computer does not trust.
pub const REFUSED: &str = "Serwer przedstawił certyfikat, któremu ten komputer nie ufa.";
/// The accepted certificate could not be written down.
pub const NOT_KEPT: &str = "Nie udało się zapamiętać certyfikatu.";
/// Far above any real list of addresses; a larger file is not read.
const LIMIT: u64 = 256 * 1024;

/// A certificate refused for an instance's address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub origin: String,
    pub host: String,
    /// SHA-256 of the certificate the server presented.
    pub seen: [u8; 32],
    /// The certificate trusted for this address before, when there was one.
    pub pinned: Option<[u8; 32]>,
}

/// Trusts the refused certificate for its address alone, in place of any
/// certificate trusted there before.
pub fn trust(refusal: &Refusal) -> Result<(), &'static str> {
    book().keep(&refusal.origin, refusal.seen)
}

/// The key of the certificate an instance's address presented in this
/// session, when no authority vouched for it and the person's pin let it
/// through: base64 of the SHA-256 of its SubjectPublicKeyInfo, which is how
/// the activity engine takes a key to accept (`ignore-certificate-errors-
/// spki-list`). `None` for a certificate an authority vouches for.
pub fn pinned_key(origin: &str) -> Option<String> {
    lock(&book().keys).get(origin).cloned()
}

/// Connections to addresses that are nobody's instance, such as the one the
/// app's own releases are at: public authorities and the system's own are
/// trusted there, and no certificate the person accepted for a server.
pub fn web() -> reqwest::ClientBuilder {
    public(roots())
}

fn public(roots: Arc<RootCertStore>) -> reqwest::ClientBuilder {
    let client = reqwest::Client::builder();
    let tls = ClientConfig::builder_with_provider(provider());
    match tls.with_safe_default_protocol_versions() {
        Ok(tls) => {
            client.use_preconfigured_tls(tls.with_root_certificates(roots).with_no_client_auth())
        }
        Err(_) => client,
    }
}

/// The TLS settings for an instance's pages and hub.
pub(crate) fn instance(origin: &str) -> ResultWire<ClientConfig> {
    crate::journal::hide(origin);
    let (host, name) = host(origin).ok_or(NETWORK)?;
    configure(book().clone(), origin, host, name, true, roots()).ok_or(NETWORK)
}

/// The TLS settings for a relay the instance named. The relay may live on
/// another host; the certificate trusted for the instance is accepted there
/// too, since the instance itself handed out the address.
pub(crate) fn relay(origin: &str, host: &str, roots: Arc<RootCertStore>) -> Option<ClientConfig> {
    let name = ServerName::try_from(host.to_owned()).ok()?;
    configure(book().clone(), origin, name, host.to_owned(), false, roots)
}

/// Public authorities and the system's own, read once.
pub(crate) fn roots() -> Arc<RootCertStore> {
    static ROOTS: OnceLock<Arc<RootCertStore>> = OnceLock::new();
    ROOTS
        .get_or_init(|| Arc::new(store(rustls_native_certs::load_native_certs().certs)))
        .clone()
}

/// Whether a certificate was refused for this address since its session began.
pub(crate) fn refused(origin: &str) -> bool {
    lock(&book().refused).contains_key(origin)
}

/// Clears what an earlier session recorded for this address.
pub(crate) fn forget(origin: &str) {
    lock(&book().refused).remove(origin);
}

/// The event that ends a session. A refused certificate is named, rather
/// than reported as a server that cannot be reached.
pub(crate) fn ending(origin: &str, error: &'static str) -> Event {
    match lock(&book().refused).remove(origin) {
        Some(refusal) if error == NETWORK || error == REFUSED => Event::Certificate(refusal),
        _ => Event::Ended(error),
    }
}

fn store(system: Vec<CertificateDer<'static>>) -> RootCertStore {
    let mut roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    // A system store that cannot be read leaves the public authorities.
    roots.add_parsable_certificates(system);
    roots
}

fn host(origin: &str) -> Option<(ServerName<'static>, String)> {
    let url = url::Url::parse(origin).ok()?;
    let name = match url.host()? {
        url::Host::Domain(domain) => ServerName::try_from(domain.to_owned()).ok()?,
        url::Host::Ipv4(addr) => ServerName::from(std::net::IpAddr::V4(addr)),
        url::Host::Ipv6(addr) => ServerName::from(std::net::IpAddr::V6(addr)),
    };
    Some((name, url.host_str()?.to_owned()))
}

fn configure(
    book: Arc<Book>,
    origin: &str,
    host: ServerName<'static>,
    name: String,
    record: bool,
    roots: Arc<RootCertStore>,
) -> Option<ClientConfig> {
    let provider = provider();
    let inner = WebPkiServerVerifier::builder_with_provider(roots, provider.clone())
        .build()
        .ok()?;
    let verifier = Pinned {
        book,
        origin: origin.to_owned(),
        host,
        name,
        record,
        inner,
    };
    Some(
        ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .ok()?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(verifier))
            .with_no_client_auth(),
    )
}

// Chosen by name, so a second provider enabled by another crate cannot
// change what the instance's connections use.
#[allow(deprecated)] // rustls marks ring as lacking post-quantum groups.
pub(crate) fn provider() -> Arc<CryptoProvider> {
    Arc::new(ring::default_provider())
}

fn fingerprint(certificate: &CertificateDer<'_>) -> [u8; 32] {
    let digest = ::ring::digest::digest(&::ring::digest::SHA256, certificate.as_ref());
    let mut out = [0; 32];
    out.copy_from_slice(digest.as_ref());
    out
}

/// The key of a DER certificate as the activity engine takes it: base64 of
/// the SHA-256 of its SubjectPublicKeyInfo. `None` for anything that is not
/// a certificate.
pub fn engine_key(certificate: &[u8]) -> Option<String> {
    let info = public_key_info(certificate)?;
    let digest = ::ring::digest::digest(&::ring::digest::SHA256, info);
    Some(data_encoding::BASE64.encode(digest.as_ref()))
}

/// A DER certificate's SubjectPublicKeyInfo, whole: the field after the
/// subject in its tbsCertificate. Anything that is not a certificate laid
/// out so, or is cut short, gives `None`.
fn public_key_info(certificate: &[u8]) -> Option<&[u8]> {
    let (certificate, _) = element(certificate, 0x30)?;
    let (mut fields, _) = element(certificate, 0x30)?;
    // The version is optional: [0], explicitly tagged.
    if fields.first() == Some(&0xa0) {
        fields = element(fields, 0xa0)?.1;
    }
    // The serial number, signature algorithm, issuer, validity and subject.
    for tag in [0x02, 0x30, 0x30, 0x30, 0x30] {
        fields = element(fields, tag)?.1;
    }
    let (info, rest) = element(fields, 0x30)?;
    let whole = fields.len() - rest.len();
    (!info.is_empty()).then(|| &fields[..whole])
}

/// The first DER element of `der` if its tag is `tag`: its contents and
/// what follows it. Lengths take at most four bytes.
fn element(der: &[u8], tag: u8) -> Option<(&[u8], &[u8])> {
    let (&first, rest) = der.split_first()?;
    let (&size, rest) = rest.split_first()?;
    if first != tag {
        return None;
    }
    let (length, rest) = if size < 0x80 {
        (usize::from(size), rest)
    } else {
        let count = usize::from(size & 0x7f);
        if count == 0 || count > 4 || rest.len() < count {
            return None;
        }
        let (bytes, rest) = rest.split_at(count);
        let length = bytes.iter().fold(0, |n, b| (n << 8) | usize::from(*b));
        (length, rest)
    };
    (length <= rest.len()).then(|| rest.split_at(length))
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The usual checks first; a certificate they reject passes only when it is
/// the one pinned for this address and presented under the address's host.
struct Pinned {
    book: Arc<Book>,
    origin: String,
    host: ServerName<'static>,
    name: String,
    /// Relays fail quietly; only the instance's own refusals are shown.
    record: bool,
    inner: Arc<WebPkiServerVerifier>,
}

impl std::fmt::Debug for Pinned {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pinned")
            .field("origin", &self.origin)
            .finish_non_exhaustive()
    }
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let error =
            match self
                .inner
                .verify_server_cert(end_entity, intermediates, server_name, ocsp, now)
            {
                Err(error @ Error::InvalidCertificate(_)) if *server_name == self.host => error,
                other => {
                    if other.is_ok() && self.record {
                        lock(&self.book.keys).remove(&self.origin);
                    }
                    return other;
                }
            };
        let seen = fingerprint(end_entity);
        let pinned = self.book.pin(&self.origin);
        if pinned == Some(seen) {
            if self.record {
                let mut keys = lock(&self.book.keys);
                match engine_key(end_entity) {
                    Some(key) => keys.insert(self.origin.clone(), key),
                    None => keys.remove(&self.origin),
                };
            }
            return Ok(ServerCertVerified::assertion());
        }
        if self.record {
            lock(&self.book.keys).remove(&self.origin);
            lock(&self.book.refused).insert(
                self.origin.clone(),
                Refusal {
                    origin: self.origin.clone(),
                    host: self.name.clone(),
                    seen,
                    pinned,
                },
            );
        }
        Err(error)
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.inner
            .verify_tls12_signature(message, certificate, signature)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.inner
            .verify_tls13_signature(message, certificate, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

fn book() -> &'static Arc<Book> {
    static BOOK: OnceLock<Arc<Book>> = OnceLock::new();
    // Tests keep their pins in memory and never touch the person's file.
    BOOK.get_or_init(|| Arc::new(Book::new(if cfg!(test) { None } else { location() })))
}

/// Beside the other settings kept on this computer.
fn location() -> Option<PathBuf> {
    Some(crate::system::config_dir()?.join("certificates-v1.json"))
}

/// Pinned fingerprints by address, read from their file when first needed,
/// and the refusals not yet shown.
pub(crate) struct Book {
    file: Option<PathBuf>,
    pins: Mutex<Option<BTreeMap<String, [u8; 32]>>>,
    refused: Mutex<HashMap<String, Refusal>>,
    /// For `pinned_key`, by address: kept in memory only.
    keys: Mutex<HashMap<String, String>>,
}

impl Book {
    fn new(file: Option<PathBuf>) -> Self {
        Self {
            file,
            pins: Mutex::new(None),
            refused: Mutex::new(HashMap::new()),
            keys: Mutex::new(HashMap::new()),
        }
    }

    fn pins(&self) -> MutexGuard<'_, Option<BTreeMap<String, [u8; 32]>>> {
        let mut pins = lock(&self.pins);
        if pins.is_none() {
            *pins = Some(self.file.as_deref().map(read).unwrap_or_default());
        }
        pins
    }

    fn pin(&self, origin: &str) -> Option<[u8; 32]> {
        self.pins().as_ref()?.get(origin).copied()
    }

    fn keep(&self, origin: &str, fingerprint: [u8; 32]) -> ResultWire<()> {
        let mut pins = self.pins();
        let mut next = pins.as_ref().cloned().unwrap_or_default();
        next.insert(origin.to_owned(), fingerprint);
        if let Some(file) = &self.file {
            write(file, &next).map_err(|_| NOT_KEPT)?;
        }
        *pins = Some(next);
        lock(&self.refused).remove(origin);
        // The key comes with the next connection the new pin lets through.
        lock(&self.keys).remove(origin);
        Ok(())
    }
}

/// Anything unreadable counts as no pins; trust is then asked for again.
fn read(path: &Path) -> BTreeMap<String, [u8; 32]> {
    let small = fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() <= LIMIT);
    let bytes = if small { fs::read(path).ok() } else { None };
    let kept: BTreeMap<String, String> = bytes
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    kept.into_iter()
        .filter_map(|(origin, hex)| {
            let bytes = data_encoding::HEXLOWER.decode(hex.as_bytes()).ok()?;
            Some((origin, bytes.try_into().ok()?))
        })
        .collect()
}

/// Written whole beside the file and moved over it, so a crash leaves the
/// old list or the new one.
fn write(path: &Path, pins: &BTreeMap<String, [u8; 32]>) -> std::io::Result<()> {
    let hex: BTreeMap<&str, String> = pins
        .iter()
        .map(|(origin, f)| (origin.as_str(), data_encoding::HEXLOWER.encode(f)))
        .collect();
    let text = serde_json::to_vec_pretty(&hex).map_err(std::io::Error::other)?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("json.part");
    fs::write(&temp, text)?;
    fs::rename(&temp, path)
}

#[cfg(test)]
pub(crate) mod fixture;
#[cfg(test)]
mod tests;
