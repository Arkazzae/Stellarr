//! How the files of an installed release are served to its frame: the type of
//! each file, the headers that confine the frame, and the part of a file a
//! request asks for. `stellarr dev` serves the same from `sdk/host/frame.js`
//! and `sdk/dev/files.js`; the fixtures in `sdk/test/fixtures/` hold both to
//! the same cases.
//!
//! The default frame takes the files from the instance's own address under
//! `/_activity/<key>/` and has an opaque origin. With `STELLARR_ACTIVITY_DOMAIN`
//! each release has a dedicated origin instead.

use axum::{
    body::Body,
    http::{HeaderMap, HeaderName, StatusCode, header},
    response::Response,
};
use bytes::Bytes;

use super::Manifest;
use crate::http::{
    ApiError, ApiResult,
    file::{Range, range_for},
};

/// The type of a file by its extension, in any case. Any other file is binary
/// data, which `nosniff` keeps from running as a script or a style sheet.
const MEDIA_TYPES: &[(&str, &str)] = &[
    ("html", "text/html; charset=utf-8"),
    ("css", "text/css"),
    ("js", "text/javascript"),
    ("mjs", "text/javascript"),
    ("json", "application/json"),
    ("txt", "text/plain"),
    ("wasm", "application/wasm"),
    ("svg", "image/svg+xml"),
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("webp", "image/webp"),
    ("gif", "image/gif"),
    ("ico", "image/x-icon"),
    ("avif", "image/avif"),
    ("woff", "font/woff"),
    ("woff2", "font/woff2"),
    ("ttf", "font/ttf"),
    ("otf", "font/otf"),
    ("mp3", "audio/mpeg"),
    ("opus", "audio/ogg"),
    ("ogg", "audio/ogg"),
    ("wav", "audio/wav"),
    ("mp4", "video/mp4"),
    ("webm", "video/webm"),
    ("gltf", "model/gltf+json"),
    ("glb", "model/gltf-binary"),
    ("bin", "application/octet-stream"),
    ("data", "application/octet-stream"),
];
const BINARY: &str = "application/octet-stream";

pub(super) fn media_type(path: &str) -> &'static str {
    if path == "LICENSE" {
        return "text/plain";
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    let extension = match name.rfind('.') {
        Some(dot) if dot > 0 => &name[dot + 1..],
        _ => return BINARY,
    };
    MEDIA_TYPES
        .iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(extension))
        .map_or(BINARY, |(_, media)| media)
}

const SANDBOX: [&str; 4] = [
    "allow-scripts",
    "allow-forms",
    "allow-presentation",
    "allow-downloads",
];
/// Never delegated, whatever the manifest says.
const DENIED: [&str; 3] = ["microphone", "camera", "display-capture"];
/// The sandbox flag a declared `input.pointerLock` adds.
const POINTER_LOCK: (&str, &str) = ("input.pointerLock", "allow-pointer-lock");
/// The features a declared permission lets the frame use.
const FEATURES: [(&str, &str); 2] = [
    ("clipboard.write", "clipboard-write"),
    ("display.wakeLock", "screen-wake-lock"),
];

/// A permission the installed release declares, which its owner approved by
/// installing it.
fn declared(manifest: &Manifest, permission: &str) -> bool {
    manifest.permissions.iter().any(|p| p == permission)
}

/// The sandbox of the opaque frame. The web client's `sandbox` attribute says
/// the same, and the browser applies both.
fn sandbox(manifest: &Manifest) -> String {
    let mut tokens = SANDBOX.to_vec();
    if declared(manifest, POINTER_LOCK.0) {
        tokens.push(POINTER_LOCK.1);
    }
    tokens.join(" ")
}

/// Never the devices, and a granted feature for the frame alone.
fn permissions_policy(manifest: &Manifest) -> String {
    let denied = DENIED.iter().map(|feature| format!("{feature}=()"));
    let features = FEATURES.iter().map(|(permission, feature)| {
        if declared(manifest, permission) {
            format!("{feature}=(self)")
        } else {
            format!("{feature}=()")
        }
    });
    denied.chain(features).collect::<Vec<_>>().join(", ")
}

/// One directive of a policy, its sources in order and the external hosts last.
fn directive(name: &str, sources: &[&str], external: &[String]) -> String {
    std::iter::once(name)
        .chain(sources.iter().copied())
        .chain(external.iter().map(String::as_str))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn external(manifest: &Manifest) -> Vec<String> {
    manifest
        .connects
        .iter()
        .map(|c| format!("https://{}", c.host))
        .collect()
}

pub(super) type Headers = Vec<(HeaderName, String)>;
const PERMISSIONS_POLICY: HeaderName = HeaderName::from_static("permissions-policy");

/// The headers of a file of the opaque frame, whose package address is
/// `files`, framed by the page at `origin`.
pub(super) fn opaque_headers(origin: &str, files: &str, manifest: &Manifest) -> Headers {
    let external = external(manifest);
    let sdk = format!("{origin}/_stellarr/sdk/");
    let assets = format!("{origin}/assets/");
    let frames = if external.is_empty() {
        vec!["'none'".to_owned()]
    } else {
        external.clone()
    };
    let policy = [
        directive("sandbox", &[&sandbox(manifest)], &[]),
        directive("default-src", &["'none'"], &[]),
        directive(
            "script-src",
            &[files, &sdk, "'unsafe-inline'", "'wasm-unsafe-eval'"],
            &external,
        ),
        directive("style-src", &[files, "'unsafe-inline'"], &external),
        directive("img-src", &[files, &assets, "data:", "blob:"], &external),
        directive("media-src", &[files, "blob:"], &external),
        directive("font-src", &[files, "data:"], &external),
        // A loader that fetches a URL reads what `session.assets.url()` made in the frame.
        directive("connect-src", &[files, &sdk, "blob:"], &external),
        directive("worker-src", &[files, "blob:"], &[]),
        directive("frame-src", &[], &frames),
        directive("frame-ancestors", &[origin], &[]),
        directive("base-uri", &["'none'"], &[]),
        directive("form-action", &["'none'"], &[]),
        directive("object-src", &["'none'"], &[]),
    ]
    .join("; ");
    vec![
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*".into()),
        // A cross-origin frame reads these of a range it asked for.
        (
            header::ACCESS_CONTROL_EXPOSE_HEADERS,
            "Content-Range, Accept-Ranges".into(),
        ),
        (header::CONTENT_SECURITY_POLICY, policy),
        (header::REFERRER_POLICY, "strict-origin".into()),
        (header::CACHE_CONTROL, "no-store".into()),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
        (PERMISSIONS_POLICY, permissions_policy(manifest)),
    ]
}

/// The headers of a file on the release's dedicated origin, framed by the
/// page at `origin`.
pub(super) fn dedicated_headers(origin: &str, manifest: &Manifest) -> Headers {
    let external = external(manifest);
    let assets = format!("{origin}/assets/");
    let policy = [
        directive("default-src", &["'self'"], &external),
        directive(
            "script-src",
            &["'self'", "'unsafe-inline'", "'wasm-unsafe-eval'"],
            &external,
        ),
        directive("style-src", &["'self'", "'unsafe-inline'"], &external),
        directive("img-src", &["'self'", "data:", "blob:", &assets], &external),
        directive("media-src", &["'self'", "blob:"], &external),
        // What default-src gives, and blob: as in the opaque frame.
        directive("connect-src", &["'self'", "blob:"], &external),
        directive("worker-src", &["'self'", "blob:"], &[]),
        directive("frame-ancestors", &[origin], &[]),
        directive("object-src", &["'none'"], &[]),
        directive("base-uri", &["'none'"], &[]),
        directive("form-action", &["'none'"], &[]),
    ]
    .join("; ");
    vec![
        (header::CACHE_CONTROL, "no-store".into()),
        (header::CONTENT_SECURITY_POLICY, policy),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
        (
            header::REFERRER_POLICY,
            "strict-origin-when-cross-origin".into(),
        ),
        (PERMISSIONS_POLICY, permissions_policy(manifest)),
    ]
}

/// The SDK's modules on the instance's own address, which the opaque frame
/// imports across origins.
pub(super) const SDK_HEADERS: [(HeaderName, &str); 4] = [
    (header::CONTENT_TYPE, "text/javascript"),
    (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
    (header::CACHE_CONTROL, "no-cache"),
    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
];

/// `/_stellarr/sdk/embed-frame.js`: postMessage must originate from the
/// provider's immediate parent window.
pub(super) const EMBED_FRAME: &str =
    r#"import { attachEmbed } from "./media.js"; window.mountStellarrEmbed = attachEmbed;"#;

/// The page the opaque frame's embeds run in: only Stellarr's scripts, framing
/// the approved hosts other than the instance itself.
pub(super) fn embed_document(origin: &str, manifest: &Manifest) -> ApiResult<Response> {
    let hosts: Vec<String> = external(manifest)
        .into_iter()
        .filter(|host| host != origin)
        .collect();
    let frames = if hosts.is_empty() {
        vec!["'none'".to_owned()]
    } else {
        hosts
    };
    let scripts = [
        format!("{origin}/_stellarr/sdk/embed-frame.js"),
        format!("{origin}/_stellarr/sdk/media.js"),
    ];
    let policy = [
        directive("default-src", &["'none'"], &[]),
        directive("script-src", &[], &scripts),
        directive("style-src", &["'unsafe-inline'"], &[]),
        directive("frame-src", &[], &frames),
        directive("frame-ancestors", &[origin], &[]),
        directive("base-uri", &["'none'"], &[]),
        directive("form-action", &["'none'"], &[]),
    ]
    .join("; ");
    let denied = DENIED.map(|feature| format!("{feature}=()")).join(", ");
    Response::builder()
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::CONTENT_SECURITY_POLICY, policy)
        .header(header::REFERRER_POLICY, "strict-origin")
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(PERMISSIONS_POLICY, denied)
        .body(Body::from(r#"<!doctype html><html><head><script type="module" src="/_stellarr/sdk/embed-frame.js"></script><title>Embed</title></head><body style="margin:0;height:100vh"></body></html>"#))
        .map_err(ApiError::internal)
}

/// What a request asks of a file's bytes, kept until the file's length is known.
pub(super) struct Wanted(HeaderMap);

impl Wanted {
    pub(super) fn of(headers: &HeaderMap) -> Self {
        let mut kept = HeaderMap::new();
        for value in headers.get_all(header::RANGE) {
            kept.append(header::RANGE, value.clone());
        }
        if let Some(value) = headers.get(header::IF_RANGE) {
            kept.insert(header::IF_RANGE, value.clone());
        }
        Self(kept)
    }

    /// The one range asked for. These files carry no validator for an
    /// `If-Range` to match, so a request with one gets the whole file.
    pub(super) fn range(&self, length: u64) -> Range {
        if self.0.contains_key(header::IF_RANGE) {
            Range::Whole
        } else {
            range_for(&self.0, length)
        }
    }
}

/// The part of a file that is sent: the file's length, the range, and only
/// the bytes of that range.
pub(super) struct Served {
    pub length: u64,
    pub range: Range,
    pub bytes: Bytes,
}

impl Served {
    /// Where the range starts in the file, and how many bytes it has.
    pub(super) fn span(range: &Range, length: u64) -> (u64, u64) {
        match *range {
            Range::Whole => (0, length),
            Range::Part(first, last) => (first, last - first + 1),
            Range::Unsatisfiable => (0, 0),
        }
    }

    /// The part of bytes already in memory, such as the SDK's own modules.
    pub(super) fn of(bytes: Bytes, wanted: &Wanted) -> Self {
        let length = bytes.len() as u64;
        let range = wanted.range(length);
        let (start, count) = Self::span(&range, length);
        Self {
            length,
            bytes: bytes.slice(start as usize..(start + count) as usize),
            range,
        }
    }
}

/// The answer for a file of the frame.
pub(super) fn answer(frame: Headers, content_type: &str, served: Served) -> ApiResult<Response> {
    let mut builder = Response::builder().header(header::CONTENT_TYPE, content_type);
    for (name, value) in frame {
        builder = builder.header(name, value);
    }
    let length = served.length;
    builder = match served.range {
        Range::Whole => builder,
        Range::Part(first, last) => builder
            .status(StatusCode::PARTIAL_CONTENT)
            .header(header::CONTENT_RANGE, format!("bytes {first}-{last}/{length}")),
        Range::Unsatisfiable => builder
            .status(StatusCode::RANGE_NOT_SATISFIABLE)
            .header(header::CONTENT_RANGE, format!("bytes */{length}")),
    };
    builder
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, served.bytes.len().to_string())
        .body(Body::from(served.bytes))
        .map_err(ApiError::internal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::collections::BTreeMap;

    const FRAMES: &str = include_str!("../../../../../sdk/test/fixtures/frame-parity.json");
    const TYPES: &str = include_str!("../../../../../sdk/test/fixtures/media-types.json");

    fn manifest(case: &Value) -> Manifest {
        serde_json::from_value(json!({
            "protocol": 1, "id": "parity", "name": "Frame parity", "description": "Shared frame cases.",
            "version": "1.0.0", "connects": case["connects"],
            "permissions": case.get("permissions").unwrap_or(&json!([])),
        }))
        .unwrap()
    }

    fn named(headers: impl IntoIterator<Item = (HeaderName, String)>) -> BTreeMap<String, String> {
        headers
            .into_iter()
            .map(|(name, value)| (name.as_str().to_owned(), value))
            .collect()
    }

    fn expected(headers: &Value) -> BTreeMap<String, String> {
        headers
            .as_object()
            .unwrap()
            .iter()
            .map(|(name, value)| (name.clone(), value.as_str().unwrap().to_owned()))
            .collect()
    }

    /// The simulator and the web client frame each case with the same
    /// attributes and headers (`sdk/test/frame.test.js`, `ActivityFrame.test.tsx`).
    #[test]
    fn frame_headers_match_the_simulator() {
        let fixture: Value = serde_json::from_str(FRAMES).unwrap();
        let origin = fixture["origin"].as_str().unwrap();
        let files = format!("{origin}/_activity/{}/", fixture["key"].as_str().unwrap());
        for case in fixture["frames"].as_array().unwrap() {
            let label = case["label"].as_str().unwrap();
            let manifest = manifest(case);
            let headers = if case["opaque"] == true {
                opaque_headers(origin, &files, &manifest)
            } else {
                dedicated_headers(origin, &manifest)
            };
            let headers = named(headers);
            assert_eq!(headers, expected(&case["headers"]), "{label}");
            // The browser applies the iframe's sandbox and the policy's together.
            if case["opaque"] == true {
                let sandboxed = format!("sandbox {};", case["sandbox"].as_str().unwrap());
                assert!(
                    headers["content-security-policy"].starts_with(&sandboxed),
                    "{label}"
                );
            }
        }
    }

    #[tokio::test]
    async fn embed_page_and_sdk_modules_match_the_simulator() {
        let fixture: Value = serde_json::from_str(FRAMES).unwrap();
        let origin = fixture["origin"].as_str().unwrap();
        for case in fixture["embeds"].as_array().unwrap() {
            let response = embed_document(origin, &manifest(case)).unwrap();
            let headers = named(response.headers().iter().map(|(name, value)| {
                (name.clone(), value.to_str().unwrap().to_owned())
            }));
            assert_eq!(headers, expected(&case["headers"]), "{}", case["label"]);
            let body = axum::body::to_bytes(response.into_body(), 1 << 12)
                .await
                .unwrap();
            assert_eq!(body, case["body"].as_str().unwrap().as_bytes());
        }
        let sdk = named(SDK_HEADERS.map(|(name, value)| (name, value.to_owned())));
        assert_eq!(sdk, expected(&fixture["sdk"]));
        assert_eq!(EMBED_FRAME, fixture["embedFrameScript"].as_str().unwrap());
    }

    /// `sdk/dev/files.js` serves the same table, and any other file as binary data.
    #[test]
    fn media_types_match_the_simulator() {
        let fixture: Value = serde_json::from_str(TYPES).unwrap();
        let table: BTreeMap<String, String> = MEDIA_TYPES
            .iter()
            .map(|(extension, media)| ((*extension).to_owned(), (*media).to_owned()))
            .collect();
        assert_eq!(table.len(), MEDIA_TYPES.len(), "an extension is listed twice");
        assert_eq!(table, expected(&fixture["extensions"]));
        assert_eq!(BINARY, fixture["default"]);
        for (extension, media) in MEDIA_TYPES {
            assert_eq!(media_type(&format!("file.{extension}")), *media);
            assert_eq!(media_type(&format!("FILE.{}", extension.to_uppercase())), *media);
        }
        for case in fixture["paths"].as_array().unwrap() {
            let path = case["path"].as_str().unwrap();
            assert_eq!(media_type(path), case["type"], "{path}");
        }
    }
}
