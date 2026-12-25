//! Media and link entries of the channel panel. Indexed pages and the loaded
//! transcript are merged by message and listed newest first, as on the web.
use super::*;
use crate::chat_ops::{Carried, plays};
use std::collections::HashMap;
use stellarr_client::{
    chat_ops::Attachment,
    gifs::Provider,
    images::valid,
    media::{Kind, clock},
};

pub(super) enum Item {
    Tile {
        message: String,
        file: usize,
        asset: String,
        name: String,
        preview: Option<String>,
        /// What stands in for a picture until it is in.
        blur: Option<String>,
        video: bool,
        /// Whether a press plays the video; one that does not play here is
        /// saved.
        plays: bool,
        /// How long a video lasts, when that is known.
        length: Option<String>,
        when: String,
    },
    File {
        message: String,
        file: usize,
        asset: String,
        name: String,
        ext: String,
        size: String,
        when: String,
    },
    /// A sound that plays in the list.
    Sound { of: Box<Carried>, when: String },
    Link {
        href: String,
        title: String,
        domain: String,
        thumb: Option<String>,
        when: String,
    },
}
impl Item {
    pub(super) fn tile(&self) -> bool {
        matches!(self, Item::Tile { .. })
    }
    /// What tells it from the others.
    pub(super) fn key(&self) -> String {
        match self {
            Item::Tile { message, file, .. } | Item::File { message, file, .. } => {
                format!("{message} {file}")
            }
            Item::Sound { of, .. } => of.file().id.clone(),
            Item::Link { href, .. } => href.clone(),
        }
    }
    pub(super) fn sound(&self) -> Option<&Attachment> {
        match self {
            Item::Sound { of, .. } => Some(of.file()),
            _ => None,
        }
    }
}

/// The web badge: up to four letters of the extension, or a word for none.
pub(crate) fn extension(name: &str) -> String {
    match name.rfind('.') {
        Some(dot) if dot > 0 && dot + 1 < name.len() => {
            name[dot + 1..].to_uppercase().chars().take(4).collect()
        }
        _ => web!("attachment.extFallback").into(),
    }
}

pub(crate) fn bytes(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{} KB", (n as f64 / 1024.).round())
    } else {
        format!("{:.1} MB", n as f64 / (1024. * 1024.))
    }
}

fn when(m: &Wire) -> String {
    let stamp = live::full_stamp(&m.created_at);
    format!("{} · {stamp}", m.author.display_name)
}

/// One copy per message, the loaded one winning, newest first.
fn merged<'a>(
    indexed: impl Iterator<Item = &'a Arc<Wire>>,
    loaded: impl Iterator<Item = &'a Arc<Wire>>,
) -> Vec<&'a Arc<Wire>> {
    let mut list: Vec<&Arc<Wire>> = vec![];
    let mut at = HashMap::new();
    for m in indexed.chain(loaded) {
        if m.author.id == "system" {
            continue;
        }
        match at.get(m.id.as_str()) {
            Some(&i) => list[i] = m,
            None => {
                at.insert(m.id.as_str(), list.len());
                list.push(m)
            }
        }
    }
    // Second precision: fractional stamps must not reorder one second.
    let key = |m: &Wire| m.created_at.get(..19).unwrap_or(&m.created_at).to_owned();
    list.sort_by_cached_key(|m| std::cmp::Reverse(key(m)));
    list
}

pub(super) fn media<'a>(
    indexed: impl Iterator<Item = &'a Arc<Wire>>,
    loaded: impl Iterator<Item = &'a Arc<Wire>>,
) -> Vec<Item> {
    let mut out = vec![];
    for m in merged(indexed, loaded) {
        if m.attachments.is_empty() {
            continue;
        }
        let when = when(m);
        // Pictures in a row form one gallery and keep their order; the
        // message's other parts are listed last part first.
        let mut parts: Vec<std::ops::Range<usize>> = vec![];
        for (n, f) in m.attachments.iter().enumerate() {
            let image = f.content_type.starts_with("image/");
            match parts.last_mut() {
                Some(run)
                    if image && m.attachments[run.start].content_type.starts_with("image/") =>
                {
                    run.end = n + 1
                }
                _ => parts.push(n..n + 1),
            }
        }
        for run in parts.into_iter().rev() {
            for n in run {
                let f = &m.attachments[n];
                let message = m.id.clone();
                let image = f.content_type.starts_with("image/");
                out.push(if image || f.content_type.starts_with("video/") {
                    let path = if image {
                        f.preview_url
                            .clone()
                            .or_else(|| Some(format!("/assets/{}", f.id)))
                    } else {
                        f.poster().or_else(|| f.preview_url.clone())
                    };
                    Item::Tile {
                        message,
                        file: n,
                        asset: f.id.clone(),
                        name: f.name.clone(),
                        preview: path.filter(|p| valid(p)),
                        blur: f.placeholder.clone().filter(|_| image),
                        video: !image,
                        plays: !image && plays(f).is_some(),
                        length: f.duration().filter(|_| !image).map(clock),
                        when: when.clone(),
                    }
                } else if plays(f) == Some(Kind::Sound) {
                    Item::Sound {
                        of: Box::new(Carried::of(&message, n, f)),
                        when: when.clone(),
                    }
                } else {
                    Item::File {
                        message,
                        file: n,
                        asset: f.id.clone(),
                        name: if f.is_voice_message {
                            web!("attachment.voiceMessageLabel").into()
                        } else {
                            f.name.clone()
                        },
                        ext: extension(&f.name),
                        size: bytes(f.size),
                        when: when.clone(),
                    }
                })
            }
        }
    }
    out
}

pub(super) fn links<'a>(
    indexed: impl Iterator<Item = &'a Arc<Wire>>,
    loaded: impl Iterator<Item = &'a Arc<Wire>>,
    gifs: Option<&Provider>,
) -> Vec<Item> {
    let mut out = vec![];
    let mut seen = std::collections::HashSet::new();
    for m in merged(indexed, loaded) {
        // A member's GIF page is shown as the GIF, not listed as a link.
        if m.integration.is_none() && gifs.is_some_and(|p| p.id(m.content.trim()).is_some()) {
            continue;
        }
        let when = when(m);
        let mut parts = vec![];
        let mut previews = vec![];
        for e in &m.embeds {
            let Some(href) = stellarr_client::chat_ops::safe_link(&e.url) else {
                continue;
            };
            let video = e.kind == "video" && e.provider_id.is_some();
            if !video
                && e.title.is_none()
                && e.description.is_none()
                && e.thumbnail_url.is_none()
                && e.animation_url.is_none()
            {
                continue;
            }
            let title = if video {
                e.title.clone()
            } else {
                Some(e.title.clone().unwrap_or_else(|| e.domain.clone()))
            }
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| href.clone());
            previews.push(href.clone());
            parts.push((
                href,
                snippet(&title),
                e.domain.clone(),
                e.thumbnail_url.clone().filter(|t| valid(t)),
            ));
        }
        let text: Vec<_> = inline::visible_links(&m.content)
            .into_iter()
            .filter(|href| !previews.contains(href))
            .map(|href| {
                let domain = reqwest_host(&href);
                (href.clone(), href, domain, None)
            })
            .collect();
        for (href, title, domain, thumb) in text.into_iter().chain(parts).rev() {
            if seen.insert(href.clone()) {
                out.push(Item::Link {
                    href,
                    title,
                    domain,
                    thumb,
                    when: when.clone(),
                })
            }
        }
    }
    out
}

fn reqwest_host(href: &str) -> String {
    let rest = href.split_once("://").map_or(href, |(_, r)| r);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    host.strip_prefix("www.").unwrap_or(host).to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::chat_ops::{Attachment, Embed, Seconds};

    fn message(id: &str, at: &str, content: &str) -> Arc<Wire> {
        let mut m = Wire {
            id: id.into(),
            content: content.into(),
            created_at: at.into(),
            ..Wire::default()
        };
        m.author.id = "mira".into();
        m.author.display_name = "Mira".into();
        Arc::new(m)
    }
    fn file(id: &str, name: &str, kind: &str) -> Attachment {
        Attachment {
            id: id.into(),
            name: name.into(),
            size: 2048,
            content_type: kind.into(),
            is_voice_message: false,
            preview_url: None,
            ..Default::default()
        }
    }

    #[test]
    fn media_keeps_picture_runs_and_lists_newest_first() {
        let mut old = (*message("a", "2026-01-01T10:00:00Z", "")).clone();
        old.attachments = vec![
            file("i1", "one.png", "image/png"),
            file("i2", "two.png", "image/png"),
            file("f1", "notes.tar.gz", "application/gzip"),
            file("v1", "clip.mp4", "video/mp4"),
        ];
        old.attachments[0].placeholder = Some("x".into());
        old.attachments[3].duration_seconds = Some(Seconds(75.9));
        let mut new = (*message("b", "2026-01-02T10:00:00.500Z", "")).clone();
        new.attachments = vec![
            file("f2", "README", "text/plain"),
            file("s1", "dzwonek.ogg", "audio/ogg"),
        ];
        let mut system = (*message("c", "2026-01-03T10:00:00Z", "")).clone();
        system.author.id = "system".into();
        system.attachments = vec![file("s", "x.png", "image/png")];
        let indexed = [Arc::new(old), Arc::new(system)];
        let loaded = [Arc::new(new)];
        let items = media(indexed.iter(), loaded.iter());
        let names: Vec<_> = items
            .iter()
            .map(|i| match i {
                Item::Tile { name, .. } => name.clone(),
                Item::File { ext, .. } => ext.clone(),
                Item::Sound { of, .. } => of.file().id.clone(),
                Item::Link { .. } => unreachable!(),
            })
            .collect();
        assert_eq!(
            names,
            ["s1", "PLIK", "clip.mp4", "GZ", "one.png", "two.png"]
        );
        let tile = |i: usize| match &items[i] {
            Item::Tile {
                preview,
                blur,
                video,
                length,
                ..
            } => (
                preview.as_deref(),
                blur.as_deref(),
                *video,
                length.as_deref(),
            ),
            _ => panic!("no tile"),
        };
        assert_eq!(tile(4), (Some("/assets/i1"), Some("x"), false, None));
        assert_eq!(tile(2), (None, None, true, Some("1:15")));
        assert_eq!(bytes(2048), "2 KB");
        assert_eq!(bytes(1536 * 1024), "1.5 MB");
        assert_eq!(bytes(12), "12 B");
    }

    #[test]
    fn links_skip_spoilers_code_and_repeats_and_prefer_previews() {
        let mut first = (*message(
            "a",
            "2026-01-01T10:00:00Z",
            "https://example.org/x and ||https://hidden.example|| `https://code.example`",
        ))
        .clone();
        first.embeds = vec![Embed {
            url: "https://example.org/x".into(),
            domain: "example.org".into(),
            title: Some("Example".into()),
            thumbnail_url: Some("https://tracker.example/t.png".into()),
            ..Embed::default()
        }];
        let second = message(
            "b",
            "2026-01-02T10:00:00Z",
            "again https://example.org/x then https://www.Other.example/p?q=1",
        );
        let bare = (*message("c", "2026-01-03T10:00:00Z", "javascript:alert(1)")).clone();
        let indexed = [Arc::new(first), second];
        let loaded = [Arc::new(bare)];
        let items = links(indexed.iter(), loaded.iter(), None);
        let rows: Vec<_> = items
            .iter()
            .map(|i| match i {
                Item::Link {
                    href,
                    title,
                    domain,
                    thumb,
                    ..
                } => (
                    href.as_str(),
                    title.as_str(),
                    domain.as_str(),
                    thumb.is_some(),
                ),
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(
            rows,
            [
                (
                    "https://www.other.example/p?q=1",
                    "https://www.other.example/p?q=1",
                    "other.example",
                    false
                ),
                (
                    "https://example.org/x",
                    "https://example.org/x",
                    "example.org",
                    false
                ),
            ]
        );
        assert!(
            matches!(&items[0], Item::Link { when, .. } if when.starts_with("Mira · 2 sty 2026, "))
        );
    }
}
