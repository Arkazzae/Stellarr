//! What a page brings to the app's log, for the person who reports that a
//! film stopped: when the page opened and closed, what did not load, which
//! script failed where, which video failed or waits, each by fixed words, a
//! number and what [`place`] tells of an address. What a page prints, and an
//! error's own text, never goes in: either may say what somebody wrote or
//! watches. Everything a page can bring about is counted past a few
//! ([`journal::tell`]), each kind by itself, so that one does not hide
//! another.
use std::collections::BTreeMap;
use std::process::ExitStatus;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use stellarr_client::journal::{self, Fact, SERVER, place};
use stellarr_engine::{FromHelper, Media, Open, ToHelper, said};

/// How long a video waits for data before the log says so.
const STALL: Duration = Duration::from_secs(5);
/// The most videos of one page kept in mind.
const MOST: usize = 32;

// What the log counts together.
const PAGES: &str = "pages opened and closed";
const LOADS: &str = "frames of pages loaded";
const REQUESTS: &str = "failed requests of pages";
const VIDEO_REQUESTS: &str = "failed requests of pages for video";
const SCRIPTS: &str = "failed scripts of pages";
const REFUSALS: &str = "refusals to pages";
const VIDEOS: &str = "failures and waits of videos";
const TURNS: &str = "turns of videos";
const SOUNDS: &str = "turns of pages' sound";
const HELPER: &str = "troubles of the engine's helper";

/// One line for the log, and what it is counted with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Line(pub &'static str, pub String);

impl Line {
    pub(super) fn tell(self) {
        journal::tell(self.0, self.1)
    }
}

/// A video or a sound the page plays, as far as a wait needs it.
#[derive(Default)]
struct Video {
    plays: bool,
    fed: bool,
    /// Since when it should play and has nothing to, and whether the log
    /// has that.
    waits: Option<(Instant, bool)>,
}

/// One page's part of the log. The log knows it by a number, never by its
/// title.
pub(super) struct PageLog {
    name: String,
    /// The instance's origin, which the log calls the server.
    origin: String,
    /// The page's address, when the activity has an origin of its own.
    own: Option<String>,
    videos: BTreeMap<u32, Video>,
}

impl PageLog {
    pub(super) fn new(open: &Open) -> Self {
        static LAST: AtomicU32 = AtomicU32::new(0);
        let number = 1 + LAST.fetch_add(1, Ordering::Relaxed);
        let kind = if open.player { "player" } else { "activity" };
        PageLog {
            name: format!("{kind} {number}"),
            origin: open.origin.clone(),
            own: open.pass.is_some().then(|| open.src.clone()),
            videos: BTreeMap::new(),
        }
    }

    fn line(&self, kind: &'static str, text: impl std::fmt::Display) -> Line {
        Line(kind, format!("{}: {text}", self.name))
    }

    pub(super) fn opens(&self) -> Line {
        self.line(PAGES, "opens")
    }

    /// The helper did not start. The error is the system's or this app's
    /// own, from before the page was named to the helper.
    pub(super) fn unstarted(&self, error: &std::io::Error) -> Line {
        self.line(PAGES, format_args!("the engine did not start: {error}"))
    }

    /// The helper went away by itself.
    pub(super) fn died(&self, status: Option<ExitStatus>) -> Line {
        let told = status.map_or("without a code".into(), said);
        self.line(PAGES, format_args!("the helper ended by itself, {told}"))
    }

    pub(super) fn closed(&self) -> Line {
        self.line(PAGES, "closed")
    }

    /// What the app told the page.
    pub(super) fn say(&self, message: &ToHelper) -> Option<Line> {
        match message {
            ToHelper::Seen(true) => Some(self.line(PAGES, "shows")),
            ToHelper::Seen(false) => Some(self.line(PAGES, "is hidden")),
            ToHelper::Reply {
                ok: false, body, ..
            } => {
                let body: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
                let status = body["status"].as_i64().unwrap_or_default();
                let text = format_args!("the server refused what it asked, {status}");
                Some(self.line(REFUSALS, text))
            }
            _ => None,
        }
    }

    /// What the page or the helper around it said.
    pub(super) fn hear(&mut self, message: &FromHelper, now: Instant) -> Option<Line> {
        let at = |url: &str| {
            let own = self.own.as_deref().map(|own| (own, "its own address"));
            let mut known = vec![(self.origin.as_str(), SERVER)];
            known.extend(own);
            place(url, &known)
        };
        let (kind, text) = match message {
            FromHelper::Hello {
                engine, sandbox, ..
            } => {
                let sandbox = if *sandbox { "in its" } else { "without a" };
                journal::fact(Fact::Engine, format!("{engine}, {sandbox} sandbox"));
                return None;
            }
            // A frame a page writes itself loads nothing.
            FromHelper::Loaded { url, main, .. } if !main && !url.starts_with("http") => {
                return None;
            }
            FromHelper::Loaded { url, status, main } => {
                let what = if *main { "the page".into() } else { at(url) };
                (LOADS, format!("{what} loaded, {status}"))
            }
            FromHelper::Failed { url, code, .. } => {
                (LOADS, format!("{} did not load, net error {code}", at(url)))
            }
            FromHelper::Missed { url, status, code } => {
                let at = at(url);
                // What feeds a video fails among a page's many others.
                let video = at.starts_with("googlevideo.com") || at.contains("/youtubei/");
                let kind = if video { VIDEO_REQUESTS } else { REQUESTS };
                let how = match code {
                    0 => format!("answered {status}"),
                    code => format!("failed, net error {code}"),
                };
                (kind, format!("{at} {how}"))
            }
            FromHelper::Refused { what, url } => {
                (REFUSALS, format!("no {}: {}", word(what), at(url)))
            }
            FromHelper::Denied { what, .. } => (REFUSALS, format!("no {}", word(what))),
            FromHelper::Crashed { status } => {
                let how = match status {
                    0 => "ended abnormally",
                    1 => "was killed",
                    2 => "crashed",
                    3 => "ran out of memory",
                    4 => "did not start",
                    5 => "failed its integrity check",
                    _ => "ended",
                };
                (PAGES, format!("the page's process {how}, {status}"))
            }
            FromHelper::Lost { url } => {
                (PAGES, format!("the process of a frame ended: {}", at(url)))
            }
            FromHelper::Unplayable { code } => {
                let why = match code {
                    0 => "waits for a press",
                    2 => "was asked wrongly",
                    5 => "could not play it",
                    100 => "has no such video",
                    101 | 150 => "may not play it here",
                    153 => "was not told who asks",
                    _ => "plays nothing",
                };
                (VIDEOS, format!("the provider's player {why}, {code}"))
            }
            FromHelper::Media { url, player, event } => {
                let place = at(url);
                return self.play(*player, event, &place, now);
            }
            FromHelper::AudioStart { rate, .. } => (SOUNDS, format!("sound begins, {rate} Hz")),
            FromHelper::AudioStop => (SOUNDS, "sound ends".into()),
            FromHelper::Console {
                source, line, text, ..
            } => match (uncaught(text), trouble(source, text)) {
                (Some(what), _) => (SCRIPTS, format!("uncaught {what} in {}:{line}", at(source))),
                (None, Some(what)) => (HELPER, what.into()),
                (None, None) => return None,
            },
            _ => return None,
        };
        Some(self.line(kind, text))
    }

    fn play(&mut self, player: u32, event: &Media, at: &str, now: Instant) -> Option<Line> {
        if !self.videos.contains_key(&player) && self.videos.len() == MOST {
            self.videos.pop_first();
        }
        let video = self.videos.entry(player).or_default();
        match event {
            Media::Plays => video.plays = true,
            Media::Fed => video.fed = true,
            Media::Starved => video.fed = false,
            Media::Paused | Media::Ended | Media::Failed(_) | Media::Gone => video.plays = false,
        }
        let waited = match (video.plays && !video.fed, video.waits) {
            (true, None) => {
                video.waits = Some((now, false));
                None
            }
            (true, _) => None,
            (false, waits) => {
                video.waits = None;
                // Only a wait the log has comes to an end in it.
                waits.filter(|(_, told)| *told).map(|(since, _)| since)
            }
        };
        let waited = waited.map(|since| now.saturating_duration_since(since).as_secs());
        if *event == Media::Gone {
            self.videos.remove(&player);
        }
        let (kind, text) = match (event, waited) {
            (Media::Failed(why), _) => (VIDEOS, format!("failed: {}", causes(why))),
            (Media::Fed, Some(seconds)) => (VIDEOS, format!("goes on after {seconds} s")),
            (Media::Fed | Media::Starved, _) => return None,
            (Media::Plays, _) => (TURNS, "plays".into()),
            (event, waited) => {
                let what = match event {
                    Media::Paused => "paused",
                    Media::Ended => "played to its end",
                    _ => "is gone",
                };
                match waited {
                    Some(seconds) => (VIDEOS, format!("{what}, after waiting {seconds} s")),
                    None => (TURNS, what.into()),
                }
            }
        };
        Some(self.line(kind, format_args!("video {player} in {at} {text}")))
    }

    /// When a wait is due for the log, if one is on.
    pub(super) fn due(&self) -> Option<Instant> {
        let untold = |video: &Video| video.waits.filter(|(_, told)| !told);
        let waits = self.videos.values().filter_map(untold);
        waits.map(|(since, _)| since + STALL).min()
    }

    /// The videos that wait too long by now.
    pub(super) fn waiting(&mut self, now: Instant) -> Vec<Line> {
        let mut late = vec![];
        for (player, video) in &mut self.videos {
            if let Some((since, told)) = &mut video.waits
                && !*told
                && now >= *since + STALL
            {
                *told = true;
                late.push(*player);
            }
        }
        let text = |player| format!("video {player} waits for data for {} s", STALL.as_secs());
        let lines = late
            .into_iter()
            .map(|player| self.line(VIDEOS, text(player)));
        lines.collect()
    }
}

/// The helper's own word for what it refused: letters, figures and spaces.
fn word(what: &str) -> &str {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b" -".contains(&b);
    if what.len() <= 40 && what.bytes().all(plain) {
        what
    } else {
        "permission"
    }
}

/// Chromium's statuses, the first with its meaning.
fn causes(why: &[(String, i32)]) -> String {
    let status = |(list, code): &(String, i32)| {
        let list = if list.is_empty() {
            "status"
        } else {
            word(list)
        };
        let told = match (list, *code) {
            ("PipelineStatus", 2) => " (network)",
            ("PipelineStatus", 3) => " (decoding)",
            ("PipelineStatus", 5) => " (stopped)",
            ("PipelineStatus", 6 | 8) => " (showing it)",
            ("PipelineStatus", 9) => " (reading)",
            ("PipelineStatus", 12..=14) => " (not a film it knows)",
            ("PipelineStatus", 15) => " (no decoder)",
            ("PipelineStatus", 16) => " (a part that does not fit)",
            ("PipelineStatus", 19) => " (sound output)",
            ("PipelineStatus", 26) => " (out of memory)",
            _ => "",
        };
        format!("{list} {code}{told}")
    };
    if why.is_empty() {
        return "no status".into();
    }
    why.iter().map(status).collect::<Vec<_>>().join(", ")
}

/// The kind of an uncaught error the engine reports on the console, by the
/// name the language or the platform gives it; any other name is a page's.
fn uncaught(text: &str) -> Option<&'static str> {
    const KINDS: [&str; 22] = [
        "AbortError",
        "AggregateError",
        "DataCloneError",
        "DOMException",
        "EncodingError",
        "Error",
        "EvalError",
        "InvalidAccessError",
        "InvalidStateError",
        "NetworkError",
        "NotAllowedError",
        "NotFoundError",
        "NotReadableError",
        "NotSupportedError",
        "OperationError",
        "QuotaExceededError",
        "RangeError",
        "ReferenceError",
        "SecurityError",
        "SyntaxError",
        "TimeoutError",
        "TypeError",
    ];
    let rest = text.strip_prefix("Uncaught ")?;
    let rest = rest.strip_prefix("(in promise) ").unwrap_or(rest);
    let name = rest.split([':', ' ', '\n']).next().unwrap_or_default();
    let known = KINDS.into_iter().find(|kind| *kind == name);
    Some(known.unwrap_or("something"))
}

/// What the helper says of its own work. A page can take its name on the
/// console, so only the sentences it is known to begin count, each told in
/// words from here.
fn trouble(source: &str, text: &str) -> Option<&'static str> {
    if source != "engine" {
        return None;
    }
    let known = [
        ("picture not shared", "a picture did not reach the app"),
        (
            "no picture for",
            "its pictures stopped, so the view was moved",
        ),
        ("download not saved", "a download was not saved"),
        ("no DevTools observer", "nothing is heard of its videos"),
    ];
    let known = known.into_iter().find(|(says, _)| text.starts_with(says));
    known.map(|(_, told)| told)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: &str = "https://planted.example:8443";

    fn log() -> PageLog {
        let mut log = PageLog::new(&Open {
            origin: OWN.into(),
            ..Default::default()
        });
        log.name = "activity 1".into();
        log
    }

    fn console(source: &str, text: &str) -> FromHelper {
        FromHelper::Console {
            level: 4,
            source: source.into(),
            line: 12,
            text: text.into(),
        }
    }

    /// Everything here carries something of somebody's, made up.
    #[test]
    fn what_a_page_brings_is_told_without_anything_of_anybodys() {
        let url = |path: &str| format!("{OWN}/_activity/pLanted0key/{path}?t=planted#planted");
        let video = "https://rr2---sn-planted.googlevideo.com/videoplayback?ip=10.1.2.3&id=planted";
        let missed = |url: &str, status, code| FromHelper::Missed {
            url: url.into(),
            status,
            code,
        };
        let refused = |what: &str| FromHelper::Refused {
            what: what.into(),
            url: "https://planted.example.org/planted".into(),
        };
        let mut log = log();
        let now = Instant::now();
        let said = [
            (
                FromHelper::Loaded {
                    url: url("index.html"),
                    status: 200,
                    main: false,
                },
                Some("the server/_activity/…/….html loaded, 200"),
            ),
            (
                FromHelper::Failed {
                    url: url("index.html"),
                    code: -106,
                    text: "planted".into(),
                },
                Some("the server/_activity/…/….html did not load, net error -106"),
            ),
            (
                missed(video, 403, 0),
                Some("googlevideo.com/videoplayback answered 403"),
            ),
            (
                missed("https://planted.test/planted.png", 0, -7),
                Some("another host/….png failed, net error -7"),
            ),
            (refused("popup"), Some("no popup: another host/…")),
            (
                refused("planted@example.org"),
                Some("no permission: another host/…"),
            ),
            (
                console(
                    &url("app.js"),
                    "Uncaught TypeError: planted is not a function",
                ),
                Some("uncaught TypeError in the server/_activity/…/….js:12"),
            ),
            (
                console(
                    &url("app.js"),
                    "Uncaught (in promise) NotAllowedError: planted",
                ),
                Some("uncaught NotAllowedError in the server/_activity/…/….js:12"),
            ),
            (
                console("planted", "Uncaught Planted: x"),
                Some("uncaught something in the page:12"),
            ),
            (console(&url("app.js"), "planted wrote: hello"), None),
            // A page that calls itself the engine.
            (console("engine", "planted"), None),
            (
                console("engine", "download not saved: no free name for planted.txt"),
                Some("a download was not saved"),
            ),
            (
                FromHelper::Crashed { status: 3 },
                Some("the page's process ran out of memory, 3"),
            ),
            (
                FromHelper::Lost {
                    url: "https://www.youtube-nocookie.com/embed/planted".into(),
                },
                Some("the process of a frame ended: www.youtube-nocookie.com/embed/…"),
            ),
            (
                FromHelper::Unplayable { code: 150 },
                Some("the provider's player may not play it here, 150"),
            ),
            (
                FromHelper::Clipboard {
                    text: "planted".into(),
                },
                None,
            ),
            (
                FromHelper::Bridge {
                    id: 1,
                    body: "planted".into(),
                },
                None,
            ),
        ];
        for (message, wanted) in said {
            let told = log.hear(&message, now).map(|line| line.1);
            let wanted = wanted.map(|text| format!("activity 1: {text}"));
            assert_eq!(told, wanted, "{message:?}");
        }
        let reply = |ok| ToHelper::Reply {
            id: 1,
            ok,
            body: r#"{"error":"planted","status":410,"code":"planted"}"#.into(),
        };
        assert_eq!(log.say(&reply(true)), None);
        let refused = log.say(&reply(false)).unwrap().1;
        assert_eq!(refused, "activity 1: the server refused what it asked, 410");
    }

    /// The name an activity domain gives a release says which one it is.
    #[test]
    fn an_activitys_own_address_is_told_as_that() {
        let own = "https://0planted0.games.planted.example";
        let mut log = PageLog::new(&Open {
            origin: OWN.into(),
            src: format!("{own}/index.html"),
            pass: Some(Box::new(stellarr_engine::wire::Pass {
                name: "planted".into(),
                value: "planted".into(),
            })),
            ..Default::default()
        });
        log.name = "activity 1".into();
        let told = [
            ("/index.html", "its own address/….html"),
            ("/_stellarr/start/planted", "its own address/_stellarr/…"),
        ];
        for (path, wanted) in told {
            let refused = FromHelper::Refused {
                what: "navigation".into(),
                url: format!("{own}{path}"),
            };
            let line = log.hear(&refused, Instant::now()).unwrap().1;
            assert_eq!(line, format!("activity 1: no navigation: {wanted}"));
        }
        let nothing = FromHelper::Failed {
            url: String::new(),
            code: -1,
            text: "planted".into(),
        };
        let line = log.hear(&nothing, Instant::now()).unwrap().1;
        assert_eq!(line, "activity 1: the page did not load, net error -1");
    }

    /// What feeds a video is counted apart from the rest a page misses, and
    /// what fails apart from what merely happens.
    #[test]
    fn a_pages_many_failures_do_not_hide_those_of_its_video() {
        let mut log = log();
        let mut kind = |url: &str| {
            let missed = FromHelper::Missed {
                url: url.into(),
                status: 403,
                code: 0,
            };
            log.hear(&missed, Instant::now()).unwrap().0
        };
        let video = [
            "https://rr1---sn-x.googlevideo.com/videoplayback",
            "https://www.youtube-nocookie.com/youtubei/v1/player",
        ];
        for url in video {
            assert_eq!(kind(url), VIDEO_REQUESTS);
        }
        assert_eq!(kind("https://www.youtube.com/pagead/x"), REQUESTS);
        assert_ne!(VIDEOS, TURNS);
    }

    #[test]
    fn a_video_that_waits_is_told_once_and_again_when_it_goes_on() {
        let start = Instant::now();
        let after = |seconds: u64| start + Duration::from_secs(seconds);
        let mut log = log();
        let mut play = |event: Media, seconds: u64| {
            let url = "https://www.youtube-nocookie.com/embed/planted".into();
            let player = 2;
            let message = FromHelper::Media { url, player, event };
            let told = log.hear(&message, after(seconds)).map(|line| line.1);
            let told = told.map(|text| {
                let start = "activity 1: video 2 in www.youtube-nocookie.com/embed/… ";
                text.strip_prefix(start).unwrap().to_owned()
            });
            (told, log.due())
        };
        let told = |text: &str| Some(text.to_owned());
        // Its first data is waited for as any later.
        assert_eq!(play(Media::Plays, 0), (told("plays"), Some(after(5))));
        assert_eq!(play(Media::Fed, 1), (None, None));
        // A short wait is nobody's trouble.
        assert_eq!(play(Media::Starved, 60), (None, Some(after(65))));
        assert_eq!(play(Media::Fed, 62), (None, None));
        assert_eq!(play(Media::Starved, 70), (None, Some(after(75))));
        assert!(log.waiting(after(74)).is_empty());
        let late = log.waiting(after(75));
        assert_eq!(late[0].1, "activity 1: video 2 waits for data for 5 s");
        assert_eq!(late.len(), 1);
        assert_eq!((log.waiting(after(80)), log.due()), (vec![], None));
        let mut play = |event: Media, seconds: u64| {
            let url = String::new();
            let message = FromHelper::Media {
                url,
                player: 2,
                event,
            };
            log.hear(&message, after(seconds)).map(|line| line.1)
        };
        let told = |text: &str| Some(format!("activity 1: video 2 in the page {text}"));
        assert_eq!(play(Media::Fed, 82), told("goes on after 12 s"));
        // Paused, it waits for nobody.
        assert_eq!(play(Media::Paused, 90), told("paused"));
        assert_eq!(play(Media::Starved, 91), None);
        assert_eq!(play(Media::Plays, 100), told("plays"));
        let why = vec![("PipelineStatus".into(), 3), (String::new(), 7)];
        assert_eq!(
            play(Media::Failed(why), 101),
            told("failed: PipelineStatus 3 (decoding), status 7")
        );
        assert_eq!(play(Media::Gone, 102), told("is gone"));
        assert!(log.videos.is_empty() && log.due().is_none());
    }

    #[test]
    fn a_page_that_makes_videos_without_end_is_kept_in_bounds() {
        let mut log = log();
        for player in 0..1000 {
            let url = String::new();
            let event = Media::Plays;
            log.hear(&FromHelper::Media { url, player, event }, Instant::now());
        }
        assert_eq!(log.videos.len(), MOST);
    }
}
