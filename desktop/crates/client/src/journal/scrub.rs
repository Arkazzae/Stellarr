//! What a line of the log may not hold, taken out as it is written and again
//! as it is copied for somebody. The callers pass fixed sentences with
//! numbers, so this is the second look: at an error's text, which can carry a
//! whole address, a path or a name the app was given.
use std::{borrow::Cow, net::IpAddr, net::SocketAddr, sync::Mutex};

/// Stands for what was taken out.
const CUT: &str = "…";
pub const SERVER: &str = "the server";
const ADDRESS: &str = "an address";

/// Sites whose names say nothing of the person or of their server, which is
/// left at that: YouTube's own, and where GIFs come from.
const SITES: [&str; 12] = [
    "youtube.com",
    "youtube-nocookie.com",
    "googlevideo.com",
    "ytimg.com",
    "ggpht.com",
    "google.com",
    "gstatic.com",
    "googleapis.com",
    "googleusercontent.com",
    "doubleclick.net",
    "googlesyndication.com",
    "giphy.com",
];
/// The parts of a path that are a program's own words: YouTube's, and those
/// of a server. Any other part may be somebody's name, an id or a code.
const PARTS: [&str; 41] = [
    ".well-known",
    "_activity",
    "_stellarr",
    "activities",
    "ads",
    "api",
    "app",
    "atr",
    "attachments",
    "auth",
    "channels",
    "client",
    "config",
    "embed",
    "embed.html",
    "files",
    "generate_204",
    "gifs",
    "host",
    "hubs",
    "iframe_api",
    "initplayback",
    "invites",
    "log_event",
    "messages",
    "next",
    "pagead",
    "playback",
    "player",
    "ptracking",
    "qoe",
    "s",
    "servers",
    "stats",
    "stellarr",
    "users",
    "v1",
    "vi",
    "videoplayback",
    "watchtime",
    "youtubei",
];
/// Kinds of files, told of one whose name is not.
const KINDS: [&str; 14] = [
    "css", "html", "jpg", "js", "json", "mjs", "mp3", "mp4", "ogg", "png", "svg", "wasm", "webm",
    "webp",
];
/// What a secret follows, as in `token=…`.
const SECRETS: [&str; 16] = [
    "authorization",
    "bearer",
    "code",
    "cookie",
    "id",
    "invite",
    "key",
    "name",
    "password",
    "pin",
    "secret",
    "session",
    "sig",
    "signature",
    "ticket",
    "token",
];

/// The names of the servers this run spoke to, which no line may hold in any
/// form.
static HIDDEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Has the host of `address`, a server's, left out of every line from here on.
pub fn hide(address: &str) {
    let host = parts(address).map_or(address, |(host, _)| host);
    let mut hidden = HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
    if host.len() > 3 && !hidden.iter().any(|known| known.eq_ignore_ascii_case(host)) {
        hidden.push(host.to_ascii_lowercase());
    }
}

/// The text without addresses of the web but for their kind, without the
/// names of servers, network addresses, home folders, tokens and accounts.
pub fn scrub(text: &str) -> String {
    let text = addresses(text);
    let hidden = HIDDEN.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let text = hidden.iter().fold(text, |text, host| {
        // A name without a dot may be a word of ours too.
        replace(text, host, SERVER, !host.contains('.'))
    });
    let homes = ["HOME", "USERPROFILE"].map(|name| std::env::var(name).unwrap_or_default());
    let text = homes
        .iter()
        .map(|home| home.trim_end_matches(['/', '\\']))
        .filter(|home| home.len() > 3)
        .fold(text, |text, home| replace(text, home, "~", true));
    words(&folders(&text))
}

/// `text` with every `what` in it, in whichever case, replaced; one that is
/// only a part of a longer word stays when it has to stand `alone`.
fn replace<'a>(text: Cow<'a, str>, what: &str, with: &str, alone: bool) -> Cow<'a, str> {
    let (lower, what) = (text.to_ascii_lowercase(), what.to_ascii_lowercase());
    let joined = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || "_-".contains(c));
    let mut out = String::new();
    let mut done = 0;
    for (at, _) in lower.match_indices(&what) {
        let (before, after) = (&lower[..at], &lower[at + what.len()..]);
        let inside = joined(before.chars().next_back())
            || joined(after.chars().next())
            || after.starts_with('.') && joined(after.chars().nth(1));
        if alone && inside {
            continue;
        }
        out.push_str(&text[done..at]);
        out.push_str(with);
        done = at + what.len();
    }
    if done == 0 {
        return text;
    }
    out.push_str(&text[done..]);
    out.into()
}

/// The host, without its port, and the path of an address with a scheme.
fn parts(address: &str) -> Option<(&str, &str)> {
    let (_, rest) = address.split_once("://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = rest[..end].rsplit('@').next()?;
    let host = match host.rsplit_once(':') {
        Some((host, port)) if port.bytes().all(|b| b.is_ascii_digit()) => host,
        _ => host,
    };
    let path = &rest[end..];
    let path = &path[..path.find(['?', '#']).unwrap_or(path.len())];
    Some((host, path))
}

/// A site of [SITES], with the part of its name in front only where that is
/// a plain word: a video comes from a machine whose name says where the
/// person lives.
fn site(host: &str) -> Option<String> {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let site = SITES.iter().find(|site| {
        let front = host.strip_suffix(*site);
        front.is_some_and(|front| front.is_empty() || front.ends_with('.'))
    })?;
    let front = &host[..host.len() - site.len()];
    let plain = front.len() <= 12 && front.bytes().all(|b| b.is_ascii_lowercase() || b == b'.');
    Some(if plain { host } else { (*site).into() })
}

/// A path with only the parts of it that are a program's words.
fn path(path: &str) -> String {
    let mut out = String::new();
    for part in path.split('/').filter(|part| !part.is_empty()).take(6) {
        if PARTS.contains(&part) {
            out.push('/');
            out.push_str(part);
        } else if let Some((_, kind)) = part.rsplit_once('.').filter(|p| KINDS.contains(&p.1)) {
            out.push_str("/….");
            out.push_str(kind);
        } else if !out.ends_with(CUT) {
            out.push_str("/…");
        }
    }
    out
}

/// Where a request went, for a line about it: a known site by its name, an
/// address of `own` by what it is called here, any other as another host,
/// each with what may be told of its path.
pub fn place(address: &str, own: &[(&str, &str)]) -> String {
    let Some((host, rest)) = parts(address) else {
        // `data:`, `blob:` and what is no address at all.
        return "the page".into();
    };
    let called = || {
        let is = |own: &str| parts(own).is_some_and(|(own, _)| own.eq_ignore_ascii_case(host));
        let own = own.iter().find(|(own, _)| is(own));
        own.map_or("another host", |(_, name)| name).to_owned()
    };
    site(host).unwrap_or_else(called) + &path(rest)
}

/// Every address of the web cut to a known site or "the server", and what may
/// be told of its path. An address of ours that fails is the server's.
fn addresses(text: &str) -> Cow<'_, str> {
    const SCHEMES: [&str; 4] = ["https://", "http://", "wss://", "ws://"];
    let lower = text.to_ascii_lowercase();
    let mut out = String::new();
    let mut done = 0;
    while let Some(start) = SCHEMES
        .iter()
        .filter_map(|s| lower[done..].find(s).map(|at| done + at))
        .min()
    {
        // An address runs to a space or a quote; the marks that close the
        // sentence around it stay.
        let end = text[start..]
            .find(|c: char| c.is_whitespace() || "\"'<>`".contains(c))
            .map_or(text.len(), |at| start + at);
        let address = text[start..end].trim_end_matches([')', ']', ',', '.', ';', ':']);
        let (host, rest) = parts(address).unwrap_or_default();
        out.push_str(&text[done..start]);
        out.push_str(&site(host).unwrap_or_else(|| SERVER.into()));
        out.push_str(&path(rest));
        done = start + address.len();
    }
    if done == 0 {
        return text.into();
    }
    out.push_str(&text[done..]);
    out.into()
}

/// The person's folder in a path becomes `~`, whoever's it is, and so do the
/// names of the drives they plug in.
fn folders(text: &str) -> String {
    // What begins one, how much in front of that goes with it, and what
    // stands for it. A name on Windows may have spaces in it.
    const ROOTS: [(&str, usize, &str); 8] = [
        ("/var/home/", 0, "~"),
        ("/home/", 0, "~"),
        ("/users/", 0, "~"),
        ("/run/media/", 0, "/run/media/…"),
        ("/media/", 0, "/media/…"),
        (":\\\\users\\\\", 1, "~"),
        (":\\users\\", 1, "~"),
        (":/users/", 1, "~"),
    ];
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    loop {
        let found = ROOTS.iter().filter_map(|(root, front, with)| {
            let mut from = done;
            // Of an address, `/users/` is a part of a path like any other.
            let at = loop {
                let at = from + lower[from..].find(root)?;
                let before = lower[..at].chars().next_back();
                let inside = |c: char| c.is_alphanumeric() || "_-.~…".contains(c);
                if *front > 0 || !before.is_some_and(inside) {
                    break at;
                }
                from = at + root.len();
            };
            let start = text.floor_char_boundary(at.saturating_sub(*front));
            Some((start.max(done), at + root.len(), *front > 0, *with))
        });
        let Some((start, name, spaces, with)) = found.min_by_key(|found| found.0) else {
            break;
        };
        let ends = |c: char| "/\\\"'<>`".contains(c) || !spaces && c.is_whitespace() || c == ')';
        let end = text[name..].find(ends).map_or(text.len(), |at| name + at);
        out.push_str(&text[done..start]);
        out.push_str(with);
        done = end;
    }
    out.push_str(&text[done..]);
    out
}

/// The words that are network addresses, accounts, tokens or the mark of a
/// certificate, taken out.
fn words(text: &str) -> String {
    let parts = |c: char| c.is_whitespace() || "\"'<>`()[]{},;=|".contains(c);
    let mut out = String::with_capacity(text.len());
    let mut before = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest.find(parts).unwrap_or(rest.len());
        let (token, after) = rest.split_at(end);
        let word = token.trim_end_matches(['.', ':']);
        let numeric = word.bytes().all(|b| b.is_ascii_digit());
        let given = out.ends_with('=') && SECRETS.contains(&before.as_str());
        if given && !numeric {
            out.push_str(CUT);
        } else {
            out.push_str(&known(word));
            out.push_str(&token[word.len()..]);
        }
        if !word.is_empty() {
            let last = word.rsplit(['&', '.', ':', '/', '…']).next();
            before = last.unwrap_or_default().to_ascii_lowercase();
        }
        let split = after.chars().next().map_or(0, char::len_utf8);
        out.push_str(&after[..split]);
        rest = &after[split..];
    }
    out
}

fn known(word: &str) -> String {
    let bare = word.split('%').next().unwrap_or_default();
    if bare.parse::<IpAddr>().is_ok() || word.parse::<SocketAddr>().is_ok() {
        return ADDRESS.into();
    }
    let pair = |p: &str| p.len() == 2 && p.bytes().all(|b| b.is_ascii_hexdigit());
    let print = word.split(':').count() >= 8 && word.split(':').all(pair);
    if print || word.len() > 1 && word.contains('@') {
        return CUT.into();
    }
    // A long run of letters with figures among them is no word.
    let mut out = String::with_capacity(word.len());
    let joined = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    let mut rest = word;
    while !rest.is_empty() {
        let end = rest.find(|c| !joined(c)).unwrap_or(rest.len());
        let run = &rest[..end];
        let figures = run.bytes().any(|b| b.is_ascii_digit());
        let letters = run.bytes().any(|b| b.is_ascii_alphabetic());
        out.push_str(if run.len() >= 20 && figures && letters {
            CUT
        } else {
            run
        });
        let next = rest[end..].chars().next().map_or(0, char::len_utf8);
        out.push_str(&rest[end..end + next]);
        rest = &rest[end + next..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every line here holds something of somebody's, made up, and what is
    /// left of it does not.
    #[test]
    fn nothing_of_anybodys_is_left_in_a_line() {
        hide("https://planted-host.example:8443");
        hide("http://plantedbox:8080");
        let lines = [
            (
                "error sending request for url (https://chat.planted.example:8443/api/invites/pLanted1?token=planted&next=1#code=planted)",
                "error sending request for url (the server/api/invites/…)",
            ),
            (
                "WSS://planted:planted@hub.example.org/hubs/app#token=planted closed",
                "the server/hubs/app closed",
            ),
            (
                r#"url: "http://192.168.7.31:3000/files/planted.png?sig=planted", source: x"#,
                r#"url: "the server/files/….png", source: x"#,
            ),
            (
                "no name planted-host.example in the certificate",
                "no name the server in the certificate",
            ),
            ("no route to plantedbox.", "no route to the server."),
            (
                "https://rr3---sn-planted.googlevideo.com/videoplayback?ip=10.1.2.3&id=planted answered 403",
                "googlevideo.com/videoplayback answered 403",
            ),
            (
                "https://www.youtube-nocookie.com/embed/plantedVid1?x=1.",
                "www.youtube-nocookie.com/embed/….",
            ),
            (
                "connect 192.168.7.31:443, 10.7.0.31 and [fd00::31]:443, fe80::31%eth0",
                "connect an address, an address and [an address]:443, an address",
            ),
            (
                "could not read /home/planted/.config/stellarr/x: denied",
                "could not read ~/.config/stellarr/x: denied",
            ),
            (
                "/var/home/planted/a, '/Users/planted' and /run/media/planted/disk",
                "~/a, '~' and /run/media/…/disk",
            ),
            (
                r"C:\Users\Planted Name\AppData\Local\stellarr missing",
                r"~\AppData\Local\stellarr missing",
            ),
            (r#""D:\\Users\\planted\\x""#, r#""~\\x""#),
            (
                "mail from planted@example.org to @planted",
                "mail from … to …",
            ),
            (
                "ticket pLaNtEd0123456789abcdef and 0a1b2c3d-1111-2222-3333-444455556666",
                "ticket … and …",
            ),
            ("code=planted, id=77", "code=…, id=77"),
            (
                "certificate trusted for https://planted.example.org: 0A:1B:2C:3D:4E:5F:60:71:82:93 (before: none)",
                "certificate trusted for the server: … (before: none)",
            ),
        ];
        for (line, left) in lines {
            assert_eq!(scrub(line), left);
            assert!(!left.to_lowercase().contains("planted"), "{left}");
            // Copied for somebody, it is looked at again.
            assert_eq!(scrub(left), left);
        }
    }

    #[test]
    fn what_a_program_says_of_itself_stays() {
        for line in [
            "graphics: linux x86_64 • NVIDIA GeForce RTX 3060/PCIe/SSE2 Vulkan DiscreteGpu NVIDIA 565.57.01 • Wayland, Fifo of [Mailbox, Fifo]",
            "activity engine: 158.0.7+g1a2b3c4+chromium-158.0.8127.108, sandbox on",
            "video error AUDIO_RENDERER_ERROR (19) after 73 s",
            "panic in thread voice at crates/client/src/voice/peer.rs:120: index out of bounds",
            "Ubuntu 24.04.1 LTS, Linux 6.8.0-49-generic, GNOME",
            "round trip 48 ms, 2.5% lost; 12:30",
            "the chosen speaker opens through PipeWire 1.2.7: 48000 Hz, 2 channels, f32",
        ] {
            assert_eq!(scrub(line), line);
        }
    }

    #[test]
    fn a_request_is_told_by_its_place_alone() {
        let own = [("https://planted.example.org", SERVER)];
        for (address, told) in [
            (
                "https://www.youtube.com/youtubei/v1/player?key=planted",
                "www.youtube.com/youtubei/v1/player",
            ),
            (
                "https://i.ytimg.com/vi/planted/hq.jpg",
                "i.ytimg.com/vi/…/….jpg",
            ),
            ("https://www.youtube.com/planted", "www.youtube.com/…"),
            (
                "https://planted.example.org/_activity/planted/_stellarr/embed.html",
                "the server/_activity/…/_stellarr/embed.html",
            ),
            (
                "https://planted.example.org/_activity/planted/planted/film.mp4",
                "the server/_activity/…/….mp4",
            ),
            ("https://planted.net/ola", "another host/…"),
            ("https://notyoutube.com/", "another host"),
            ("data:text/plain,planted", "the page"),
        ] {
            assert_eq!(place(address, &own), told);
        }
    }
}
