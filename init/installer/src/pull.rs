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
/// Phases of a layer whose download is over.
const DOWNLOADED: &[&str] = &[
    "Verifying Checksum",
    "Download complete",
    "Extracting",
    "Pull complete",
];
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

/// What the pull is busy with. Docker unpacks a layer while others still
/// download, so the phases overlap; the stage only moves on, as a detail
/// that went back to an earlier kind would read as the pull starting over.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    /// Some layer's download has not begun, so the bytes in all are not
    /// known yet.
    #[default]
    Starting,
    Downloading,
    /// Every download is over.
    Unpacking,
}

/// How far a pull got, from its events as they come.
#[derive(Default)]
pub struct Progress {
    layers: BTreeMap<String, Layer>,
    stage: Stage,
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
        self.stage = self.stage.max(self.reached());
    }

    /// The stage the layers' phases show now. A phase not named here, such
    /// as a retry's, shows none, and the stage stays where it was.
    fn reached(&self) -> Stage {
        let phases = || {
            self.layers
                .values()
                .filter(|l| l.layer)
                .map(|l| l.phase.as_str())
        };
        if phases().any(|phase| PENDING.contains(&phase)) {
            return Stage::Starting;
        }
        if phases().any(|phase| phase == "Downloading") {
            return Stage::Downloading;
        }
        let mut fetched = phases()
            .filter(|&phase| phase != "Already exists")
            .peekable();
        if fetched.peek().is_some() && fetched.all(|phase| DOWNLOADED.contains(&phase)) {
            Stage::Unpacking
        } else {
            Stage::Starting
        }
    }

    /// How far the pull got: the layers in place until the size of every
    /// download is known, which until each one has begun would still grow;
    /// then the megabytes; then the downloaded layers unpacked. A layer
    /// that already existed is not unpacked.
    pub fn detail(&self) -> String {
        let layers: Vec<&Layer> = self.layers.values().filter(|l| l.layer).collect();
        if self.stage == Stage::Unpacking {
            let fetched = layers.iter().filter(|l| l.phase != "Already exists");
            let unpacked = fetched.clone().filter(|l| l.phase == "Pull complete");
            return format!("unpacking {} of {}", unpacked.count(), fetched.count());
        }
        if self.stage == Stage::Downloading {
            let total: u64 = layers.iter().map(|l| l.total).sum();
            let done: u64 = layers
                .iter()
                .map(|l| {
                    if DOWNLOADED.contains(&l.phase.as_str()) {
                        l.total
                    } else {
                        l.current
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

    /// A detail's kind, in the order the stages come, and its two numbers.
    fn read(detail: &str) -> (u8, u64, u64) {
        let (kind, counts) = if let Some(counts) = detail.strip_suffix(" layers") {
            (0, counts)
        } else if let Some(counts) = detail.strip_suffix(" MB") {
            (1, counts)
        } else if let Some(counts) = detail.strip_prefix("unpacking ") {
            (2, counts)
        } else {
            panic!("unknown detail: {detail:?}");
        };
        let (done, all) = counts.split_once(" of ").expect(detail);
        (
            kind,
            done.parse().expect(detail),
            all.parse().expect(detail),
        )
    }

    #[test]
    fn follows_a_recorded_pull() {
        assert_eq!(details([RECORDED.as_bytes()]), ["unpacking 17 of 17"]);
        let shown = details(RECORDED.split_inclusive('\n').map(str::as_bytes));
        assert_eq!(shown[..3], ["", "0 of 1 layers", "0 of 2 layers"]);
        assert_eq!(shown.last().map(String::as_str), Some("unpacking 17 of 17"));
        // A line split across reads counts once it is whole.
        assert_eq!(details(RECORDED.as_bytes().chunks(7)), shown);

        let read: Vec<(u8, u64, u64)> = shown[1..].iter().map(|d| read(d)).collect();
        let kinds: Vec<u8> = read.iter().map(|&(kind, ..)| kind).collect();
        // Layers, then megabytes, then unpacking, and never back: the
        // layers unpacked while a download went on are counted as layers.
        assert!(kinds.windows(2).all(|pair| pair[0] <= pair[1]), "{shown:?}");
        assert_eq!(read.iter().rfind(|r| r.0 == 0), Some(&(0, 4, 18)));
        assert_eq!(read.iter().find(|r| r.0 == 2), Some(&(2, 13, 17)));
        // Within a kind the total stays, the megabytes in all among them,
        // and what is done only grows.
        for kind in 0..=2 {
            let same: Vec<_> = read.iter().filter(|r| r.0 == kind).collect();
            assert!(
                same.windows(2).all(|pair| pair[0].1 <= pair[1].1),
                "{shown:?}"
            );
            assert!(same.iter().all(|r| r.1 <= r.2), "{shown:?}");
            if kind > 0 {
                assert!(same.iter().all(|r| r.2 == same[0].2), "{shown:?}");
            }
        }
        assert_eq!(read.iter().find(|r| r.0 == 1).map(|r| r.2), Some(137));
    }

    /// An update: most layers exist, and those that do are not unpacked.
    /// Docker's own store reports more phases than Compose 5.5 does, and a
    /// download that is retried is still a download.
    #[test]
    fn unpacks_once_the_bytes_are_in() {
        let log = concat!(
            "{\"id\":\"000000000001\",\"text\":\"Pulling fs layer\"}\n",
            "{\"id\":\"000000000002\",\"text\":\"Pulling fs layer\"}\n",
            "{\"id\":\"000000000003\",\"text\":\"Pulling fs layer\"}\n",
            "{\"id\":\"000000000004\",\"text\":\"Pulling fs layer\"}\n",
            "{\"id\":\"000000000001\",\"text\":\"Already exists\"}\n",
            "{\"id\":\"000000000002\",\"text\":\"Already exists\"}\n",
            "{\"id\":\"000000000003\",\"text\":\"Downloading\",\"current\":1000000,\"total\":3000000}\n",
            "{\"id\":\"000000000004\",\"text\":\"Waiting\"}\n",
            "{\"id\":\"000000000004\",\"text\":\"Downloading\",\"current\":0,\"total\":2000000}\n",
            "{\"id\":\"000000000003\",\"text\":\"Verifying Checksum\"}\n",
            "{\"id\":\"000000000003\",\"text\":\"Download complete\"}\n",
            "{\"id\":\"000000000003\",\"text\":\"Extracting\",\"current\":1}\n",
            "{\"id\":\"000000000004\",\"text\":\"Downloading\",\"current\":1000000,\"total\":2000000}\n",
            "{\"id\":\"000000000003\",\"text\":\"Pull complete\"}\n",
            "{\"id\":\"000000000004\",\"text\":\"Retrying in 5 seconds\"}\n",
            "{\"id\":\"000000000004\",\"text\":\"Downloading\",\"current\":1500000,\"total\":2000000}\n",
            "{\"id\":\"000000000004\",\"text\":\"Verifying Checksum\"}\n",
            "{\"id\":\"000000000004\",\"text\":\"Extracting\",\"current\":1}\n",
            "{\"id\":\"000000000004\",\"text\":\"Pull complete\"}\n",
        );
        let shown = details(log.split_inclusive('\n').map(str::as_bytes));
        assert_eq!(
            shown,
            [
                "0 of 1 layers",
                "0 of 2 layers",
                "0 of 3 layers",
                "0 of 4 layers",
                "1 of 4 layers",
                "2 of 4 layers",
                "1 of 5 MB",
                "3 of 5 MB",
                "4 of 5 MB",
                "unpacking 1 of 2",
                "unpacking 2 of 2",
            ]
        );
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
        assert_eq!(shown, ["0 of 1 layers", "1 of 2 MB", "unpacking 1 of 1"]);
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
