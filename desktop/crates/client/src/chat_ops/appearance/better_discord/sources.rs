//! What an address or a name stands for, and where themes are looked for:
//! the BetterDiscord store and GitHub, as lib/betterDiscord/sources.ts.
use super::{
    Choice, Group, Provider, Refusal, SearchProblem,
    net::{Kind, Net, Trouble},
};
use futures_util::future::join_all;
use serde::Deserialize;
use serde_json::Value;
use std::{collections::BTreeSet, pin::Pin, sync::Arc, time::Duration};
use tokio::{sync::Mutex, time::Instant};
use url::Url;

const STORE: &str = "https://api.betterdiscord.app/v3/store";
const GITHUB: &str = "https://api.github.com";
const RAW: &str = "https://raw.githubusercontent.com";
const RESULTS: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Source {
    Sheet(Url),
    /// A theme of the store, by its name or number.
    Store(String),
    Repository(Repository),
    Search(String),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Repository {
    /// `owner/name`.
    pub name: String,
    pub branch: String,
    /// Without a slash at either end.
    pub directory: String,
}

fn ends_with(text: &str, end: &str) -> bool {
    text.len()
        .checked_sub(end.len())
        .and_then(|at| text.get(at..))
        .is_some_and(|tail| tail.eq_ignore_ascii_case(end))
}
fn repository(name: &str) -> Option<String> {
    let name = name.strip_suffix(".git").unwrap_or(name);
    let (owner, repo) = name.split_once('/')?;
    let plain = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
    };
    (plain(owner) && plain(repo)).then(|| name.to_owned())
}

pub(super) fn read(input: &str) -> Result<Source, Refusal> {
    let value = input.trim();
    if value.is_empty() || value.len() > 4096 {
        return Err(Refusal::Invalid);
    }
    let host = value.split('/').next().unwrap_or_default();
    let known = value.contains('/')
        && [
            "github.com",
            "betterdiscord.app",
            "www.betterdiscord.app",
            "raw.githubusercontent.com",
        ]
        .iter()
        .any(|name| host.eq_ignore_ascii_case(name));
    let address = if known {
        format!("https://{value}")
    } else if let Some(name) = repository(value) {
        return Ok(Source::Repository(Repository {
            name,
            branch: "HEAD".into(),
            directory: String::new(),
        }));
    } else {
        value.to_owned()
    };
    if !schemed(&address) {
        return if value.chars().count() <= 100 {
            Ok(Source::Search(value.to_owned()))
        } else {
            Err(Refusal::Invalid)
        };
    }
    let mut url = Url::parse(&address).map_err(|_| Refusal::Invalid)?;
    if url.scheme() != "https" {
        return Err(Refusal::NotHttps);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(Refusal::Invalid);
    }
    match url.host_str() {
        Some("betterdiscord.app" | "www.betterdiscord.app") => store_page(&url),
        Some("github.com") => github_page(&url),
        _ => {
            url.set_fragment(None);
            Ok(Source::Sheet(url))
        }
    }
    .map_err(|()| Refusal::Invalid)
}
fn schemed(address: &str) -> bool {
    let Some((scheme, rest)) = address.split_once(':') else {
        return false;
    };
    let named = scheme
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'.' | b'-'));
    !scheme.is_empty() && named && rest.starts_with("//")
        || ["file", "data", "javascript", "http", "https"]
            .iter()
            .any(|known| scheme.eq_ignore_ascii_case(known))
}
fn store_page(url: &Url) -> Result<Source, ()> {
    let query = |key: &str| {
        let found = url.query_pairs().find(|(name, _)| name == key);
        found.map(|(_, value)| value.into_owned())
    };
    let path = url.path().strip_suffix('/').unwrap_or(url.path());
    let lower = path.to_ascii_lowercase();
    if matches!(&*lower, "/download" | "/gh-redirect" | "/theme")
        && let Some(id) = query("id")
        && !id.is_empty()
        && id.bytes().all(|b| b.is_ascii_digit())
    {
        return Ok(Source::Store(id));
    }
    if path == "/themes" {
        let query = query("q").unwrap_or_default();
        return Ok(Source::Search(query.chars().take(100).collect()));
    }
    let skip = ["/themes/", "/theme/"]
        .iter()
        .find(|start| lower.starts_with(**start))
        .ok_or(())?;
    let name = path[skip.len()..].to_owned();
    let name = decoded(&name).filter(|_| !name.contains('/')).ok_or(())?;
    if name.is_empty() || name.contains('/') {
        return Err(());
    }
    Ok(Source::Store(name))
}
fn github_page(url: &Url) -> Result<Source, ()> {
    let mut parts = url.path_segments().ok_or(())?;
    let owner = parts.next().unwrap_or_default();
    let name = parts.next().unwrap_or_default();
    let name = repository(&format!("{owner}/{name}")).ok_or(())?;
    let section = parts.next().unwrap_or_default();
    let rest: Vec<_> = parts.collect();
    match section {
        "blob" | "raw" if rest.len() >= 2 && ends_with(rest[rest.len() - 1], ".css") => {
            let address = format!("{RAW}/{name}/{}", rest.join("/"));
            Ok(Source::Sheet(address.parse().map_err(|_| ())?))
        }
        "" | "tree" => {
            let mut rest = rest
                .into_iter()
                .map(decoded)
                .collect::<Option<Vec<_>>>()
                .ok_or(())?
                .into_iter();
            Ok(Source::Repository(Repository {
                name,
                branch: rest
                    .next()
                    .filter(|branch| !branch.is_empty())
                    .unwrap_or_else(|| "HEAD".into()),
                directory: rest
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join("/"),
            }))
        }
        _ => Err(()),
    }
}
/// Percent-decoded, or None when that is not text.
pub(super) fn decoded(text: &str) -> Option<String> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        out.push(if byte == b'%' {
            let digit = |byte: Option<u8>| char::from(byte?).to_digit(16);
            (digit(bytes.next())? * 16 + digit(bytes.next())?) as u8
        } else {
            byte
        });
    }
    String::from_utf8(out).ok()
}
fn encoded(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                char::from(byte).to_string()
            }
            _ if byte.is_ascii_alphanumeric() => char::from(byte).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

async fn catalogue<T: for<'a> Deserialize<'a>>(net: &Net, address: &str) -> Result<T, Trouble> {
    let url = Url::parse(address).map_err(|_| Trouble::Other)?;
    let answer = net.fetch(url, Kind::Catalog, None).await?;
    serde_json::from_slice(&answer.body).map_err(|_| Trouble::Other)
}

/// A theme of the store that is installed from one stylesheet.
#[derive(Clone, Debug)]
struct Entry {
    choice: Choice,
    /// Its name and tags, as searches compare them.
    name: String,
    tags: Vec<String>,
    downloads: u64,
}
fn bare(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}
impl Entry {
    fn read(value: &Value) -> Option<Self> {
        if value["type"] != "theme" {
            return None;
        }
        let label = value["name"].as_str()?;
        let Ok(Source::Sheet(url)) = read(value["latest_source_url"].as_str()?) else {
            return None;
        };
        if !ends_with(url.path(), ".theme.css") {
            return None;
        }
        let tags = value["tags"].as_array().into_iter().flatten();
        Some(Self {
            choice: Choice {
                label: label.to_owned(),
                detail: value["author"]["display_name"].as_str().map(Into::into),
                url: url.into(),
            },
            name: bare(label),
            tags: tags.filter_map(Value::as_str).map(bare).collect(),
            downloads: value["downloads"].as_u64().unwrap_or_default(),
        })
    }
}
pub(super) async fn store_theme(net: &Net, name: &str) -> Result<Option<Choice>, Trouble> {
    let value: Value = catalogue(net, &format!("{STORE}/{}", encoded(name))).await?;
    Ok(Entry::read(&value).map(|entry| entry.choice))
}
/// The whole store, asked for again after five minutes.
async fn store(net: &Net) -> Result<Arc<Vec<Entry>>, Trouble> {
    static KEPT: Mutex<Option<(Instant, Arc<Vec<Entry>>)>> = Mutex::const_new(None);
    let mut kept = KEPT.lock().await;
    if let Some((at, entries)) = &*kept
        && at.elapsed() < Duration::from_secs(5 * 60)
    {
        return Ok(entries.clone());
    }
    let values: Vec<Value> = catalogue(net, &format!("{STORE}/themes")).await?;
    let entries = Arc::new(values.iter().filter_map(Entry::read).collect::<Vec<_>>());
    *kept = Some((Instant::now(), entries.clone()));
    Ok(entries)
}
/// The store's themes a query names, the best first; all of them without one.
fn matching(entries: &[Entry], query: &str) -> Vec<Choice> {
    let term = bare(query);
    let mut found: Vec<_> = entries
        .iter()
        .filter(|entry| {
            entry.name.contains(&term) || entry.tags.iter().any(|tag| tag.contains(&term))
        })
        .collect();
    found.sort_by_key(|entry| {
        let close = (entry.name != term, !entry.name.starts_with(&term));
        (close, std::cmp::Reverse(entry.downloads))
    });
    let most = if query.is_empty() {
        usize::MAX
    } else {
        RESULTS
    };
    found
        .into_iter()
        .take(most)
        .map(|entry| entry.choice.clone())
        .collect()
}
async fn github_search(net: &Net, query: &str) -> Result<Vec<Choice>, Trouble> {
    #[derive(Deserialize)]
    struct Item {
        full_name: String,
        description: Option<String>,
    }
    #[derive(Deserialize)]
    struct Page {
        items: Vec<Item>,
    }
    let query = encoded(&format!("{query} discord in:name,description,readme"));
    let address = format!("{GITHUB}/search/repositories?q={query}&per_page={RESULTS}");
    let page: Page = catalogue(net, &address).await?;
    Ok(page
        .items
        .into_iter()
        .filter(|item| repository(&item.full_name).is_some())
        .map(|item| Choice {
            url: format!("https://github.com/{}", item.full_name),
            label: item.full_name,
            detail: item.description,
        })
        .collect())
}
fn group(provider: Provider, found: Result<Vec<Choice>, Trouble>) -> Group {
    let problem = found.as_ref().err().map(|trouble| match trouble {
        Trouble::RateLimited => SearchProblem::RateLimited,
        _ => SearchProblem::Unavailable,
    });
    Group {
        provider,
        choices: found.unwrap_or_default(),
        problem,
    }
}
pub(super) async fn search(net: &Net, query: &str) -> Vec<Group> {
    let stored = async {
        let found = store(net).await.map(|entries| matching(&entries, query));
        group(Provider::BetterDiscord, found)
    };
    if query.is_empty() {
        return vec![stored.await];
    }
    let (stored, github) = tokio::join!(stored, github_search(net, query));
    vec![stored, group(Provider::Github, github)]
}

#[derive(Deserialize)]
struct Leaf {
    path: String,
    r#type: String,
    mode: String,
    sha: String,
}
#[derive(Deserialize)]
struct Tree {
    tree: Vec<Leaf>,
    truncated: bool,
}
async fn tree(net: &Net, repo: &str, at: &str, whole: bool) -> Result<Tree, Trouble> {
    let whole = if whole { "?recursive=1" } else { "" };
    let at = encoded(at);
    catalogue(net, &format!("{GITHUB}/repos/{repo}/git/trees/{at}{whole}")).await
}
fn themes(tree: &Tree, prefix: &str) -> Vec<String> {
    // Mode 120000 is a link to another file.
    tree.tree
        .iter()
        .filter(|leaf| {
            leaf.r#type == "blob" && leaf.mode != "120000" && ends_with(&leaf.path, ".theme.css")
        })
        .map(|leaf| format!("{prefix}{}", leaf.path))
        .collect()
}
type Paths<'a> = Pin<Box<dyn Future<Output = Result<Vec<String>, Trouble>> + Send + 'a>>;
fn scan<'a>(net: &'a Net, repo: &'a str, at: String, prefix: String) -> Paths<'a> {
    Box::pin(async move {
        let root = match tree(net, repo, &at, true).await {
            Ok(root) if !root.truncated => return Ok(themes(&root, &prefix)),
            Ok(root) => Some(root),
            Err(Trouble::Other | Trouble::TooLarge) => None,
            Err(trouble) => return Err(trouble),
        };
        // A huge collection does not fit in one answer.
        let shallow = tree(net, repo, &at, false).await?;
        let mut files: BTreeSet<_> = root.iter().flat_map(|root| themes(root, &prefix)).collect();
        files.extend(themes(&shallow, &prefix));
        let named = |path: &str| matches!(&*path.to_ascii_lowercase(), "theme" | "themes");
        let inside = prefix
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .is_some_and(named);
        let folders: Vec<_> = shallow
            .tree
            .into_iter()
            .filter(|leaf| leaf.r#type == "tree")
            .filter(|leaf| {
                if inside {
                    leaf.path.starts_with(|c: char| c.is_ascii_alphanumeric())
                } else {
                    named(&leaf.path)
                        || matches!(
                            &*leaf.path.to_ascii_lowercase(),
                            "dist"
                                | "src"
                                | "betterdiscord"
                                | "bd"
                                | "css"
                                | "clients"
                                | "styles"
                                | "build"
                        )
                }
            })
            .take(if inside { 12 } else { 4 })
            .collect();
        for few in folders.chunks(4) {
            let found = join_all(few.iter().map(|leaf| {
                let prefix = format!("{prefix}{}/", leaf.path);
                let deeper = !inside && named(&leaf.path);
                async move {
                    if deeper {
                        return scan(net, repo, leaf.sha.clone(), prefix).await;
                    }
                    let tree = tree(net, repo, &leaf.sha, !inside).await?;
                    Ok(themes(&tree, &prefix))
                }
            }));
            files.extend(found.await.into_iter().flatten().flatten());
        }
        Ok(files.into_iter().collect())
    })
}
async fn listed(net: &Net, from: &Repository) -> Result<Vec<Choice>, Trouble> {
    let mut at = from.branch.clone();
    let mut prefix = String::new();
    for part in from.directory.split('/').filter(|part| !part.is_empty()) {
        let found = tree(net, &from.name, &at, false).await?;
        let mut folders = found.tree.into_iter().filter(|leaf| leaf.r#type == "tree");
        let Some(folder) = folders.find(|leaf| leaf.path == part) else {
            return Ok(Vec::new());
        };
        at = folder.sha;
        prefix.push_str(part);
        prefix.push('/');
    }
    let paths = scan(net, &from.name, at, prefix.clone()).await?;
    Ok(paths
        .into_iter()
        .map(|path| {
            let file: Vec<_> = path.split('/').map(encoded).collect();
            let (repo, branch) = (&from.name, encoded(&from.branch));
            Choice {
                label: path[prefix.len()..].to_owned(),
                detail: None,
                url: format!("{RAW}/{repo}/{branch}/{}", file.join("/")),
            }
        })
        .collect())
}
/// The theme files of a repository or one of its folders.
pub(super) async fn theme_files(net: &Net, from: &Repository) -> Group {
    let mut files = group(Provider::Files, listed(net, from).await);
    if files.choices.is_empty() && from.branch == "HEAD" && from.directory.is_empty() {
        // Some projects publish their install file from a release branch.
        let prefix = format!("{RAW}/{}/", from.name).to_ascii_lowercase();
        let released: Vec<_> = match store(net).await {
            Ok(entries) => entries
                .iter()
                .map(|entry| entry.choice.clone())
                .filter(|choice| choice.url.to_ascii_lowercase().starts_with(&prefix))
                .collect(),
            Err(_) => Vec::new(),
        };
        if !released.is_empty() {
            files = group(Provider::Files, Ok(released));
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_puts_the_named_theme_first_and_skips_what_cannot_be_read() {
        let entry = |name: &str, downloads: u64, file: &str, tag: &str| {
            let url = format!("https://raw.githubusercontent.com/ada/t/main/{file}");
            serde_json::json!({
                "type": "theme", "name": name, "downloads": downloads, "tags": [tag],
                "author": {"display_name": "ada"}, "latest_source_url": url,
            })
        };
        let entries: Vec<_> = [
            entry("Midnight Glass", 900, "a.theme.css", "dark"),
            entry("Mid-night", 5, "b.theme.css", "dark"),
            entry("Soft", 1000, "c.theme.css", "midnight"),
            entry("Midnight Tool", 9000, "tool.plugin.js", "dark"),
            entry("Other", 9000, "d.theme.css", "light"),
        ]
        .iter()
        .filter_map(Entry::read)
        .collect();
        let names = |query| -> Vec<_> {
            let found = matching(&entries, query);
            found.into_iter().map(|choice| choice.label).collect()
        };
        assert_eq!(names("mid night"), ["Mid-night", "Midnight Glass", "Soft"]);
        assert_eq!(names("").len(), 4);
    }
}
