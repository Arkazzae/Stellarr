//! A pull as Compose reports it with `--progress json`: one event per line,
//! for the image and for each of its layers. The events' fields changed
//! between Compose releases, so each one is optional here, and a line that
//! does not read is passed over.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

/// Phases of a layer whose download has not begun.
const PENDING: &[&str] = &["Pulling fs layer", "Waiting"];
/// Phases of a layer that is in place.
const IN_PLACE: &[&str] = &["Pull complete", "Already exists"];
/// Phases only a layer goes through. The image's configuration and its
/// attestations are downloaded too, some with progress, but are no layers.
const LAYER_ONLY: &[&str] = &[
    "Pulling fs layer",
    "Waiting",
    "Already exists",
    "Extracting",
    "Pull complete",
];

#[derive(Default)]
struct Layer {
    phase: String,
    current: u64,
    total: u64,
    /// Whether it showed in a phase only a layer goes through.
    layer: bool,
}

/// How far a pull got, from its events as they come.
#[derive(Default)]
pub struct Progress {
    layers: BTreeMap<String, Layer>,
    /// The start of a line whose end is not written yet.
    rest: Vec<u8>,
    /// Whether any line was an event. A Compose that does not know the
    /// format writes none.
    pub events: bool,
}

impl Progress {
    /// Reads what the log gained since the last call.
    pub fn feed(&mut self, bytes: &[u8]) {
        self.rest.extend_from_slice(bytes);
        while let Some(end) = self.rest.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.rest.drain(..=end).collect();
            self.line(&line);
        }
    }

    fn line(&mut self, line: &[u8]) {
        let Ok(Value::Object(event)) = serde_json::from_slice::<Value>(line) else {
            return;
        };
        self.events = true;
        let id = field(&event, "id");
        if id.len() != 12 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return;
        }
        let phase = field(&event, "text");
        let sizes = sizes(&event);
        let layer = self.layers.entry(id.to_string()).or_default();
        layer.layer |= LAYER_ONLY.contains(&phase);
        if phase == "Downloading"
            && let Some((current, total)) = sizes
        {
            layer.current = current.min(total);
            layer.total = total;
        }
        layer.phase = phase.to_string();
    }

    /// How far the pull got: megabytes once the size of every layer still
    /// to download is known, else the layers in place, else nothing. Until
    /// each download has begun the megabytes in all would still grow.
    pub fn detail(&self) -> String {
        let layers: Vec<&Layer> = self.layers.values().filter(|l| l.layer).collect();
        let pending = layers.iter().any(|l| PENDING.contains(&l.phase.as_str()));
        let downloading = layers.iter().any(|l| l.phase == "Downloading");
        if !pending && downloading {
            let total: u64 = layers.iter().map(|l| l.total).sum();
            let done: u64 = layers
                .iter()
                .map(|l| {
                    if l.phase == "Downloading" {
                        l.current
                    } else {
                        l.total
                    }
                })
                .sum();
            let megabytes = (total + 500_000) / 1_000_000;
            if megabytes > 0 {
                return format!("{} of {megabytes} MB", done / 1_000_000);
            }
        }
        if layers.is_empty() {
            return String::new();
        }
        let in_place = layers
            .iter()
            .filter(|l| IN_PLACE.contains(&l.phase.as_str()))
            .count();
        format!("{in_place} of {} layers", layers.len())
    }
}

fn field<'a>(event: &'a Map<String, Value>, name: &str) -> &'a str {
    event.get(name).and_then(Value::as_str).unwrap_or_default()
}

/// A layer's bytes downloaded and in all. Newer Compose gives them as
/// numbers; 2.29 only in its progress text, as in "12.3MB/45.6MB".
fn sizes(event: &Map<String, Value>) -> Option<(u64, u64)> {
    let number = |name: &str| event.get(name).and_then(Value::as_u64);
    if let Some(total) = number("total").filter(|&total| total > 0) {
        return Some((number("current").unwrap_or(0), total));
    }
    ["status", "details"].into_iter().find_map(|name| {
        let (before, after) = field(event, name).split_once('/')?;
        let current = before
            .rsplit(|c: char| c.is_whitespace() || c == ']')
            .next()?;
        let total = after.split_whitespace().next()?;
        Some((size(current)?, size(total)?))
    })
}

/// Bytes in a size as Docker writes it, such as 434.2kB or 1.049GB.
fn size(text: &str) -> Option<u64> {
    let unit = text.find(|c: char| !(c.is_ascii_digit() || c == '.'))?;
    let (number, unit) = text.split_at(unit);
    let scale = match unit {
        "B" => 1.0,
        "kB" | "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        _ => return None,
    };
    let number: f64 = number.parse().ok()?;
    Some((number * scale) as u64)
}

/// What a failed pull's log says went wrong, for the person to read:
/// Compose's closing error, else its events' errors, after any line that
/// is no event, such as a warning or sudo's complaint. A log with none of
/// them ends in what Compose reported last; JSON is never shown.
pub fn errors(log: &[u8]) -> Vec<u8> {
    let mut lines = Vec::new();
    let mut closing = Vec::new();
    let mut events = Vec::new();
    let mut last = String::new();
    for line in String::from_utf8_lossy(log).lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(Value::Object(event)) = serde_json::from_str::<Value>(line) else {
            lines.push(line.to_string());
            continue;
        };
        let said: Vec<&str> = [field(&event, "text"), field(&event, "details")]
            .into_iter()
            .filter(|text| !text.is_empty())
            .collect();
        last = match field(&event, "id") {
            "" => said.join(" "),
            id => format!("{id}: {}", said.join(" ")),
        };
        // Docker's own stream says {"error":"..."}, Compose's last line
        // {"error":true,"message":"..."}.
        let message = if let Some(error) = event.get("error").and_then(Value::as_str) {
            (&mut closing, error)
        } else if event.get("error").and_then(Value::as_bool) == Some(true) {
            (&mut closing, field(&event, "message"))
        } else if field(&event, "status") == "Error" || field(&event, "text") == "Error" {
            let details = [field(&event, "details"), field(&event, "status")]
                .into_iter()
                .find(|text| !text.is_empty() && *text != "Error")
                .unwrap_or_default();
            (&mut events, details)
        } else {
            continue;
        };
        let (found, text) = message;
        if !text.is_empty() && !found.iter().any(|known| known == text) {
            found.push(text.to_string());
        }
    }
    lines.extend(if closing.is_empty() { events } else { closing });
    if lines.is_empty() && !last.trim().is_empty() {
        lines.push(last);
    }
    if lines.is_empty() {
        return Vec::new();
    }
    let mut text = lines.join("\n");
    text.push('\n');
    text.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::{Progress, errors};

    /// A pull of Stellarr 0.6.0 with Compose 5.5, as it wrote it.
    const RECORDED: &str = include_str!("../testdata/compose-pull.jsonl");

    /// Each detail in turn, as the log is read in `pieces`.
    fn details<'a>(pieces: impl IntoIterator<Item = &'a [u8]>) -> Vec<String> {
        let mut progress = Progress::default();
        let mut shown: Vec<String> = Vec::new();
        for piece in pieces {
            progress.feed(piece);
            let detail = progress.detail();
            if shown.last() != Some(&detail) {
                shown.push(detail);
            }
        }
        shown
    }

    fn megabytes(detail: &str) -> Option<(u64, u64)> {
        let (done, total) = detail.strip_suffix(" MB")?.split_once(" of ")?;
        Some((done.parse().ok()?, total.parse().ok()?))
    }

    #[test]
    fn follows_a_recorded_pull() {
        assert_eq!(details([RECORDED.as_bytes()]), ["18 of 18 layers"]);
        let shown = details(RECORDED.split_inclusive('\n').map(str::as_bytes));
        assert_eq!(shown[..3], ["", "0 of 1 layers", "0 of 2 layers"]);
        assert_eq!(shown.last().map(String::as_str), Some("18 of 18 layers"));
        // A line split across reads counts once it is whole.
        assert_eq!(details(RECORDED.as_bytes().chunks(7)), shown);

        let sizes: Vec<(u64, u64)> = shown.iter().filter_map(|d| megabytes(d)).collect();
        assert!(sizes.len() > 5, "too few sizes: {shown:?}");
        // The megabytes in all never change once shown, and the downloaded
        // ones only grow.
        assert!(sizes.iter().all(|&(_, total)| total == 137), "{sizes:?}");
        assert!(
            sizes.windows(2).all(|pair| pair[0].0 <= pair[1].0),
            "{sizes:?}"
        );
        assert!(sizes.iter().all(|&(done, total)| done <= total));
    }

    #[test]
    fn reads_the_sizes_compose_2_29_writes() {
        let log = concat!(
            "{\"id\":\"0123456789ab\",\"text\":\"Pulling fs layer\",\"status\":\"\"}\n",
            "{\"id\":\"ba9876543210\",\"text\":\"Pulling fs layer\",\"status\":\"\"}\n",
            "{\"id\":\"0123456789ab\",\"text\":\"Downloading\",\"status\":\"[==>      ]   12.3MB/45.6MB 3s\"}\n",
            "{\"id\":\"ba9876543210\",\"text\":\"Downloading\",\"status\":\"[>        ]  434.2kB/1.5MB\"}\n",
        );
        assert_eq!(details([log.as_bytes()]), ["12 of 47 MB"]);
    }

    /// An attestation can download with progress, as the 4.5 MB SBOM of
    /// 0.6.0 did on a fresh pull, and is no layer to count.
    #[test]
    fn counts_layers_alone() {
        let log = concat!(
            "{\"id\":\"0123456789ab\",\"text\":\"Pulling fs layer\"}\n",
            "{\"id\":\"0123456789ab\",\"text\":\"Downloading\",\"current\":1000000,\"total\":2000000}\n",
            "{\"id\":\"ba9876543210\",\"text\":\"Downloading\",\"current\":1000000,\"total\":5000000}\n",
            "{\"id\":\"ba9876543210\",\"text\":\"Download complete\"}\n",
            "{\"id\":\"0123456789ab\",\"text\":\"Pull complete\"}\n",
        );
        let shown = details(log.split_inclusive('\n').map(str::as_bytes));
        assert_eq!(shown, ["0 of 1 layers", "1 of 2 MB", "1 of 1 layers"]);
    }

    #[test]
    fn says_nothing_without_layers() {
        let log = "{\"id\":\"Image ghcr.io/arkazzae/stellarr:latest\",\"status\":\"Working\",\"text\":\"Pulling\"}\n";
        let mut progress = Progress::default();
        progress.feed(log.as_bytes());
        assert!(progress.events);
        assert_eq!(progress.detail(), "");
        let mut progress = Progress::default();
        progress.feed(b"unsupported --progress value \"json\"\n");
        assert!(!progress.events);
    }

    #[test]
    fn keeps_dockers_error() {
        let log = concat!(
            "{\"id\":\"Image ghcr.io/arkazzae/stellarr:0.0.0\",\"status\":\"Working\",\"text\":\"Pulling\"}\n",
            "{\"id\":\"Image ghcr.io/arkazzae/stellarr:0.0.0\",\"status\":\"Error\",\"text\":\"Error\",\"details\":\"failed to resolve reference: not found\"}\n",
            "{\"error\":true,\"message\":\"Error response from daemon: failed to resolve reference: not found\"}\n",
        );
        assert_eq!(
            errors(log.as_bytes()),
            b"Error response from daemon: failed to resolve reference: not found\n"
        );
        // Compose 2.29 puts an event's error in its status.
        let log = "WARN[0000] a warning\n{\"id\":\"stellarr\",\"text\":\"Error\",\"status\":\"manifest unknown\"}\n";
        assert_eq!(
            errors(log.as_bytes()),
            b"WARN[0000] a warning\nmanifest unknown\n"
        );
        // Docker's own stream.
        assert_eq!(
            errors(b"{\"error\":\"pull access denied\"}\n"),
            b"pull access denied\n"
        );
        // Nothing that reads as an error: what Compose said last, not JSON.
        let log = "{\"id\":\"stellarr\",\"status\":\"Working\",\"text\":\"Pulling\"}\n";
        assert_eq!(errors(log.as_bytes()), b"stellarr: Pulling\n");
        assert!(errors(b"").is_empty());
    }
}
