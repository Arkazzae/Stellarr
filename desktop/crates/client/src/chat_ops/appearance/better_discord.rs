//! What Stellarr can take from a BetterDiscord theme: its colours, its accent
//! and its wallpaper, as lib/betterDiscord on the web. The theme comes from a
//! file, an address, the BetterDiscord store or a GitHub repository. Its
//! stylesheets are read as Discord's own page would show them (`cascade.rs`)
//! and never run, and nothing in them is fetched but the stylesheets they
//! import. The wallpaper waits until the person asks for it.
mod ask;
mod cascade;
mod condition;
mod net;
mod paint;
mod roles;
mod rules;
mod select;
mod sheet;
mod sources;
#[cfg(test)]
mod tests;

pub use ask::{Answer, Ask, Asked};

use super::{Custom, ROLES, file};
use cascade::Evaluation;
use net::{Kind, Net, Shelf, Trouble};
use select::Variant;
use serde_json::{Value, json};
use sheet::{Part, Reading};
use sources::Source;
use std::{path::Path, sync::Arc, time::Duration};
use tokio::{task::spawn_blocking, time::Instant};
use url::Url;

/// What a theme's stylesheets may hold together.
const LIMIT: usize = 4 * 1024 * 1024;
/// How long all the stylesheets of one theme may take.
const PATIENCE: Duration = Duration::from_secs(25);

/// What a theme's `/** @name … */` header says about it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Meta {
    pub name: Option<String>,
    pub author: Option<String>,
    pub version: Option<String>,
    pub source: Option<String>,
}
/// A picture the theme puts behind Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wallpaper {
    /// What [picture] takes.
    pub url: String,
    /// None when the picture is embedded in the file.
    pub host: Option<String>,
    /// How strongly the theme darkens it, in percent.
    pub shade: Option<u8>,
}
/// Where the palette's backgrounds come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backgrounds {
    /// Colours the theme sets.
    Colours,
    /// The theme's shading over its picture.
    Shaded,
    /// Black, for a picture whose shading could not be read.
    Unshaded,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conversion {
    pub meta: Meta,
    /// Only when the theme's backgrounds came across.
    pub palette: Option<Custom>,
    /// 0xrrggbb, when the theme sets one itself.
    pub accent: Option<u32>,
    pub backgrounds: Backgrounds,
    /// Some role was filled in from the others.
    pub filled: bool,
    pub wallpaper: Option<Wallpaper>,
    /// The typeface the theme asks for, which Stellarr does not take.
    pub skipped_font: Option<String>,
    /// Imported stylesheets left out.
    pub skipped: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    BetterDiscord,
    Github,
    /// The theme files of one repository.
    Files,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchProblem {
    RateLimited,
    Unavailable,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub provider: Provider,
    pub choices: Vec<Choice>,
    pub problem: Option<SearchProblem>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub label: String,
    pub detail: Option<String>,
    /// What [from_address] takes.
    pub url: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    NotHttps,
    /// The BetterDiscord store has no such theme.
    NotFound,
    /// Not an address.
    Invalid,
    Failed,
    TooLarge,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// With the address it was read from.
    Theme(Box<Conversion>, Option<String>),
    Choices(Vec<Group>),
}

impl From<Trouble> for Refusal {
    fn from(trouble: Trouble) -> Self {
        match trouble {
            Trouble::TooLarge => Self::TooLarge,
            _ => Self::Failed,
        }
    }
}

/// A theme file from the disk. Its imports are fetched.
pub async fn from_file(path: &Path) -> Result<Found, Refusal> {
    let name = path.file_name().map(|name| name.to_string_lossy());
    let name = name.as_deref().and_then(theme_name);
    let path = path.to_owned();
    let text = spawn_blocking(move || text_of(&path))
        .await
        .map_err(|_| Refusal::Failed)??;
    let net = Net::new().ok_or(Refusal::Failed)?;
    let shelf = Shelf::web(&net, Instant::now() + PATIENCE);
    let extra = Extra { name, author: None };
    let theme = convert(&shelf, text, None, extra).await?;
    Ok(Found::Theme(Box::new(theme), None))
}
/// A theme's address, a repository's, a store page's, or words to search for.
pub async fn from_address(address: &str) -> Result<Found, Refusal> {
    let source = sources::read(address)?;
    let net = Net::new().ok_or(Refusal::Failed)?;
    match source {
        Source::Sheet(url) => theme_at(&net, url, None).await,
        Source::Search(query) => Ok(Found::Choices(sources::search(&net, &query).await)),
        Source::Store(name) => {
            let choice = match sources::store_theme(&net, &name).await {
                Ok(Some(choice)) => choice,
                Ok(None) | Err(Trouble::Missing) => return Err(Refusal::NotFound),
                Err(trouble) => return Err(trouble.into()),
            };
            chosen(&net, choice).await
        }
        Source::Repository(repository) => {
            let mut files = sources::theme_files(&net, &repository).await;
            match files.choices.pop() {
                Some(only) if files.choices.is_empty() => chosen(&net, only).await,
                last => {
                    files.choices.extend(last);
                    Ok(Found::Choices(vec![files]))
                }
            }
        }
    }
}
/// The bytes of a theme's wallpaper, not decoded. Takes `data:` addresses
/// too.
pub async fn picture(address: &str) -> Result<Arc<[u8]>, Refusal> {
    if address.starts_with("data:") {
        return file::picture(address).ok_or(Refusal::Failed);
    }
    let url = Url::parse(address).map_err(|_| Refusal::Invalid)?;
    if url.scheme() != "https" {
        return Err(Refusal::NotHttps);
    }
    let net = Net::new().ok_or(Refusal::Failed)?;
    Ok(net.fetch(url, Kind::Picture, None).await?.body.into())
}

fn text_of(path: &Path) -> Result<String, Refusal> {
    use std::io::Read;
    // Asked by name first: opening a pipe would wait for its writer.
    let meta = path.metadata().map_err(|_| Refusal::Failed)?;
    if !meta.is_file() {
        return Err(Refusal::Failed);
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(LIMIT as u64 + 1).read_to_end(&mut bytes))
        .map_err(|_| Refusal::Failed)?;
    if bytes.len() > LIMIT {
        return Err(Refusal::TooLarge);
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
async fn chosen(net: &Net, choice: Choice) -> Result<Found, Refusal> {
    let url = Url::parse(&choice.url).map_err(|_| Refusal::Failed)?;
    theme_at(net, url, Some(choice)).await
}
async fn theme_at(net: &Net, url: Url, choice: Option<Choice>) -> Result<Found, Refusal> {
    let mut shelf = Shelf::web(net, Instant::now() + PATIENCE);
    let sheet = shelf.main(url).await?;
    let source = sheet.url.to_string();
    let extra = match choice {
        Some(choice) => Extra {
            name: theme_name(&choice.label),
            author: choice.detail,
        },
        None => Extra {
            name: sources::decoded(sheet.url.path())
                .as_deref()
                .and_then(theme_name),
            author: None,
        },
    };
    let theme = convert(&shelf, sheet.text, Some(sheet.url), extra).await?;
    Ok(Found::Theme(Box::new(theme), Some(source)))
}
/// The name in a theme file's own name or path.
fn theme_name(path: &str) -> Option<String> {
    let name = path.rsplit('/').next()?;
    let cut = |name: &str, end: &str| {
        let at = name.len().checked_sub(end.len())?;
        let (start, tail) = name.split_at_checked(at)?;
        tail.eq_ignore_ascii_case(end).then(|| start.to_owned())
    };
    let name = cut(name, ".theme.css")
        .or_else(|| cut(name, ".css"))
        .unwrap_or_else(|| name.to_owned());
    (!name.is_empty()).then_some(name)
}
/// What is known of a theme besides its header.
#[derive(Default)]
struct Extra {
    name: Option<String>,
    author: Option<String>,
}

impl Meta {
    /// The `@field value` lines of the first comment, when it is a header.
    fn read(css: &str) -> Self {
        let mut meta = Self::default();
        let header = css
            .trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
            .strip_prefix("/**")
            .and_then(|rest| rest.split_once("*/"));
        for line in header.map_or("", |(header, _)| header).lines() {
            let line = line.trim();
            let line = line.strip_prefix('*').unwrap_or(line).trim_start();
            let Some((field, value)) = line
                .strip_prefix('@')
                .and_then(|line| line.split_once(char::is_whitespace))
            else {
                continue;
            };
            let slot = match field {
                "name" => &mut meta.name,
                "author" => &mut meta.author,
                "version" => &mut meta.version,
                "source" => &mut meta.source,
                _ => continue,
            };
            let value = value.trim();
            if !value.is_empty() {
                *slot = Some(value.to_owned());
            }
        }
        meta
    }
}

/// Reads a theme's text with its imports, from `base` when it has an address.
async fn convert(
    shelf: &Shelf<'_>,
    text: String,
    base: Option<Url>,
    extra: Extra,
) -> Result<Conversion, Refusal> {
    let mut meta = Meta::read(&text);
    let source = base.as_ref().map(Url::to_string);
    let mut reading = Reading::new(shelf, text.len());
    let parts = reading.whole(text, base).await;
    let (evaluation, mapped) = spawn_blocking(move || shown(&parts))
        .await
        .map_err(|_| Refusal::Failed)?;
    meta.name = meta.name.or(extra.name);
    meta.author = meta.author.or(extra.author);
    let palette = mapped.palette.as_ref();
    let shade = roles::SHADING
        .iter()
        .find_map(|name| evaluation.colours.get(name));
    let wallpaper = evaluation.picture.map(|url| Wallpaper {
        host: Url::parse(&url)
            .ok()
            .and_then(|url| Some(url.host_str()?.to_owned())),
        url: url.to_string(),
        shade: shade.map(|c| (f64::from(c & 255) / 2.55).round() as u8),
    });
    let font = evaluation.font.or_else(|| reading.fonts.first().cloned());
    Ok(Conversion {
        palette: palette.and_then(|palette| custom(&meta, source.as_deref(), palette)),
        accent: mapped.accent,
        backgrounds: palette.map_or(Backgrounds::Colours, |p| p.backgrounds),
        filled: palette.is_some_and(|p| p.filled),
        wallpaper,
        skipped_font: font.filter(|font| !font.eq_ignore_ascii_case("outfit")),
        skipped: reading.skipped,
        meta,
    })
}
/// What the theme looks like in Discord's dark theme, or in the first of its
/// other ones the theme paints when it leaves the dark one alone.
fn shown(parts: &[Part]) -> (Evaluation, roles::Mapped) {
    let names = sheet::custom_names(parts);
    let look = |variant| {
        let evaluation = cascade::evaluate(parts, &names, variant);
        let mapped = roles::map(&evaluation.colours, evaluation.picture.is_some());
        (evaluation, mapped)
    };
    let painted = |mapped: &roles::Mapped| mapped.palette.as_ref().is_some_and(|p| p.declared);
    let mut best = look(Variant::Dark);
    for variant in [Variant::Darker, Variant::Midnight, Variant::Light] {
        if best.0.picture.is_some() || painted(&best.1) {
            break;
        }
        if !sheet::mentions(parts, variant.class()) {
            continue;
        }
        let other = look(variant);
        if other.1.palette.is_some() && (best.1.palette.is_none() || painted(&other.1)) {
            best = other;
        }
    }
    best
}
fn custom(meta: &Meta, address: Option<&str>, palette: &roles::Palette) -> Option<Custom> {
    let mut colors = json!({ "accent": format!("#{:06x}", palette.accent) });
    for ((group, role), colour) in ROLES.into_iter().zip(palette.roles) {
        colors[group][role] = Value::String(format!("#{colour:08x}"));
    }
    Custom::read(&json!({
        "name": meta.name,
        "author": meta.author,
        "source": meta.source.as_deref().or(address),
        "colors": colors,
    }))
}
