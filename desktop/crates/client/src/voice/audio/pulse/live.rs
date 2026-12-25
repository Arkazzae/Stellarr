//! A call's own devices on a real sound server, among made-up speakers and
//! microphones nobody hears. `tools/sound-server-test.sh` starts PipeWire
//! and then PulseAudio for these.
use super::super::{Devices, Flag, N, plugged::plugged};
use super::{FURTHER, Sound};
use crate::{
    journal,
    language::{self, Locale},
    voice::devices::{DeviceKind, Fallback, Routes},
};
use std::{
    f32::consts::TAU,
    fs,
    io::Read,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// Runs a tool of the server's own.
fn tool(words: &[&str]) -> Result<String, String> {
    let done = Command::new(words[0]).args(&words[1..]).output().unwrap();
    let said = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_owned();
    if done.status.success() {
        Ok(said(&done.stdout))
    } else {
        Err(format!("{words:?}: {}", said(&done.stderr)))
    }
}
fn pactl(words: &[&str]) -> String {
    tool(&[&["pactl"][..], words].concat()).unwrap()
}
fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < end, "{what} never came");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// What a device of this kind is called, as an argument of the server's. An
/// apostrophe in it ("Ola's headset") would end the argument.
fn about(kind: &str, description: &str) -> String {
    let description = description.replace('\'', r"\'");
    format!("{kind}_properties='device.description=\"{description}\"'")
}

/// A made-up device, which goes when dropped.
struct Made(String);
impl Made {
    fn speaker(name: &str, description: &str) -> Self {
        let about = about("sink", description);
        let named = format!("sink_name={name}");
        Self::load("sinks", name, &["module-null-sink", &named, &about])
    }
    /// One that hears what a made-up speaker plays, and is no monitor.
    fn microphone(name: &str, description: &str, of: &str) -> Self {
        let about = |kind| about(kind, description);
        if !pactl(&["info"]).contains("on PipeWire") {
            let (named, master) = (
                format!("source_name={name}"),
                format!("master={of}.monitor"),
            );
            let module = ["module-remap-source", &named, &master, &about("source")];
            return Self::load("sources", name, &module);
        }
        // PipeWire 0.3.48, Ubuntu 22.04's, has no such module that gives
        // sound. Any PipeWire links a speaker's ports to a source's.
        let named = format!("sink_name={name}");
        let class = "media.class=Audio/Source/Virtual";
        let map = "channel_map=front-left,front-right";
        let module = ["module-null-sink", class, &named, map, &about("sink")];
        let made = Self::load("sources", name, &module);
        for side in ["FL", "FR"] {
            let (from, to) = (
                format!("{of}:monitor_{side}"),
                format!("{name}:input_{side}"),
            );
            wait("a link", || tool(&["pw-link", &from, &to]).is_ok());
        }
        made
    }
    fn load(kind: &str, name: &str, module: &[&str]) -> Self {
        let made = Self(pactl(&[&["load-module"][..], module].concat()));
        wait(name, || {
            let all = pactl(&["list", "short", kind]);
            all.lines()
                .any(|line| line.split('\t').nth(1) == Some(name))
        });
        made
    }
}
impl Drop for Made {
    fn drop(&mut self) {
        // Gone already where the server started again.
        let _ = tool(&["pactl", "unload-module", &self.0]);
    }
}
fn make_default(speaker: &str) {
    // PipeWire answers before its session manager is up, and until then it
    // refuses to change the default.
    wait("a server that sets the default", || {
        tool(&["pactl", "set-default-sink", speaker]).is_ok()
    });
    wait("the default", || pactl(&["get-default-sink"]) == speaker);
}

/// The app's log while a test runs.
struct Log(PathBuf);
impl Log {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("stellarr-sound-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        journal::open_at(&dir, "0.0.0").unwrap();
        Self(dir)
    }
    fn read(&self) -> String {
        journal::flush();
        let told = fs::read_to_string(self.0.join("stellarr.log")).unwrap();
        println!("{told}");
        told
    }
}
impl Drop for Log {
    fn drop(&mut self) {
        journal::close();
        let _ = fs::remove_dir_all(&self.0);
    }
}
/// Which of the two servers the tests run on, as the log has it.
fn server() -> &'static str {
    match pactl(&["info"]).contains("on PipeWire") {
        true => "PipeWire",
        false => "PulseAudio",
    }
}

/// 1 kHz, a whole number of times a frame, so every frame is the same.
fn tone() -> [[f32; 2]; N] {
    std::array::from_fn(|i| [(TAU * i as f32 / 48.).sin() * 0.25; 2])
}
/// How loud that tone is in what was recorded.
fn loudness(samples: &[f32]) -> f32 {
    let samples = &samples[..samples.len() / 48 * 48];
    let part = |shift: f32| {
        let wave = |i: usize| (TAU * (i as f32 / 48. + shift)).sin();
        let each = samples.iter().enumerate().map(|(i, x)| x * wave(i % 48));
        each.sum::<f32>() * 2. / samples.len().max(1) as f32
    };
    part(0.).hypot(part(0.25))
}
/// What the server's own recorder takes from a source, if it takes any.
fn recorded(source: &str, samples: usize) -> Option<Vec<f32>> {
    let mut recorder = Command::new("timeout")
        .args(["5", "parec", "--raw", "--format=float32le", "--rate=48000"])
        .args(["--channels=1", "--latency-msec=20"])
        .arg(format!("--device={source}"))
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut bytes = vec![0; samples * 4];
    let all = recorder.stdout.take().unwrap().read_exact(&mut bytes);
    // Its output is shut, which ends it.
    let _ = recorder.wait();
    all.ok()?;
    let samples = bytes.as_chunks::<4>().0.iter();
    Some(samples.map(|b| f32::from_le_bytes(*b)).collect())
}
/// How loud the tone is at each of these speakers now.
fn heard_at<const K: usize>(speakers: [&str; K]) -> [f32; K] {
    std::thread::scope(|scope| {
        let jobs = speakers.map(|speaker| {
            scope.spawn(move || {
                let sound = recorded(&format!("{speaker}.monitor"), 24_000);
                // The first of it may be from before the recorder was let in.
                loudness(&sound.expect("what a speaker plays")[9_600..])
            })
        });
        jobs.map(|job| job.join().unwrap())
    })
}
const LOUD: f32 = 0.2;
const SILENT: f32 = 0.001;

/// A call's devices, playing the tone, and listening on a chosen microphone.
struct Call {
    devices: Devices,
    routes: Routes,
    changes: Vec<(DeviceKind, Fallback)>,
    microphone: Vec<f32>,
    /// How many turns there was none, once there had been one.
    without: Option<u32>,
}
impl Call {
    fn on(microphone: Option<&str>, speaker: Option<&str>) -> Self {
        let selected = [microphone, speaker, None].map(|name| name.map(str::to_owned));
        let mut call = Self {
            devices: Devices::default(),
            routes: Routes {
                selected,
                ..Routes::default()
            },
            changes: vec![],
            microphone: vec![],
            without: None,
        };
        call.devices.route(&call.routes);
        call.goes_on("a speaker", |call| call.devices.speaker().is_some());
        call
    }
    fn turn(&mut self) {
        let muted = self.routes.selected[0].is_none();
        self.devices.update(muted, false, true);
        self.changes.extend(self.devices.changes());
        let now = Instant::now();
        if let Some(speaker) = self.devices.speaker() {
            while speaker.wants(now) {
                speaker.push(&tone());
            }
        }
        if let Some(microphone) = self.devices.microphone() {
            microphone.read(usize::MAX, |x| self.microphone.push(x));
            self.without.get_or_insert(0);
        } else if let Some(without) = &mut self.without {
            *without += 1;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    fn goes_on(&mut self, what: &str, mut until: impl FnMut(&mut Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !until(self) {
            assert!(
                Instant::now() < end,
                "{what} never came: {:?}",
                self.changes
            );
            self.turn();
        }
    }
    /// Goes on while something else is done.
    fn during<T: Send>(&mut self, what: impl FnOnce() -> T + Send) -> T {
        std::thread::scope(|scope| {
            let job = scope.spawn(what);
            while !job.is_finished() {
                self.turn();
            }
            job.join().unwrap()
        })
    }
    fn heard_at<const K: usize>(&mut self, speakers: [&str; K]) -> [f32; K] {
        self.during(|| heard_at(speakers))
    }
    fn choose(&mut self, kind: DeviceKind, name: &str) {
        self.routes.selected[kind as usize] = Some(name.into());
        self.devices.route(&self.routes);
    }
    /// How loud the tone is in the next half a second of the microphone.
    fn hears(&mut self) -> f32 {
        self.during(|| std::thread::sleep(Duration::from_millis(500)));
        self.microphone.clear();
        self.goes_on("the microphone", |call| call.microphone.len() >= 24_000);
        loudness(&self.microphone)
    }
}

const LONG: &str = "Family 17h/19h/1ah HD Audio Controller Analog Stereo";

#[test]
#[ignore = "needs a sound server: tools/sound-server-test.sh"]
fn devices_are_listed_by_what_the_server_calls_them() {
    // What the speakers play does not pass for a microphone.
    if plugged().unwrap().names[0].is_empty() {
        let nothing = Sound::Records(Box::new(|_| ()));
        assert!(super::open(None, nothing, Flag::default()).is_err());
    }
    let _made = [
        Made::speaker("listed_b", "USB Headphones"),
        Made::speaker("listed_a", "USB Headphones"),
        Made::speaker("listed_c", LONG),
        Made::microphone("listed_mic", "Słuchawki USB", "listed_c"),
    ];
    make_default("listed_c");
    let listing = plugged().unwrap();
    println!("{listing:#?}");
    assert!(listing.known.server);
    let label = |kind: usize, name: &str| listing.known.labels[kind].get(name).cloned();
    let read = |kind: usize| -> Vec<(String, String)> {
        let ours = listing.names[kind]
            .iter()
            .filter(|n| n.starts_with("listed_"));
        ours.map(|n| (label(kind, n).unwrap(), n.clone())).collect()
    };
    let said = |rows: &[(&str, &str)]| -> Vec<(String, String)> {
        rows.iter()
            .map(|(l, n)| (l.to_string(), n.to_string()))
            .collect()
    };
    let speakers = [
        (LONG, "listed_c"),
        ("USB Headphones", "listed_a"),
        ("USB Headphones (2)", "listed_b"),
    ];
    assert_eq!(read(1), said(&speakers));
    assert_eq!(read(0), said(&[("Słuchawki USB", "listed_mic")]));
    assert!(!listing.names[0].iter().any(|n| n.ends_with(".monitor")));
    assert_eq!(listing.defaults[1].as_deref(), Some("listed_c"));
}

#[test]
#[ignore = "needs a sound server: tools/sound-server-test.sh"]
fn the_chosen_speaker_plays_and_the_others_do_not() {
    let _made = [
        Made::speaker("one", "One"),
        Made::speaker("two", "Two"),
        Made::speaker("three", "Three"),
    ];
    make_default("three");
    let mut call = Call::on(None, Some("one"));
    let heard = call.heard_at(["one", "two", "three"]);
    println!("playing on one: {heard:?}");
    assert!(heard[0] > LOUD && heard[1] < SILENT && heard[2] < SILENT);
    // The system's mixer has it under the app's name.
    let streams = pactl(&["list", "sink-inputs"]);
    println!("{streams}");
    assert!(streams.contains("application.name = \"Stellarr\""));
    let speaker = call.devices.speaker().unwrap();
    println!(
        "a sample is heard {} ms after it is given",
        speaker.delay_ms()
    );
    // Another choice moves it.
    call.choose(DeviceKind::Speaker, "two");
    let heard = call.heard_at(["one", "two", "three"]);
    println!("playing on two: {heard:?}");
    assert!(heard[0] < SILENT && heard[1] > LOUD && heard[2] < SILENT);
    assert!(call.changes.iter().all(|c| c.0 != DeviceKind::Speaker));
}

#[test]
#[ignore = "needs a sound server: tools/sound-server-test.sh"]
fn the_chosen_microphone_is_the_one_recorded() {
    let _made = [
        Made::speaker("loud", "Loud"),
        Made::speaker("quiet", "Quiet"),
        Made::microphone("near", "Near", "loud"),
        Made::microphone("far", "Far", "quiet"),
    ];
    make_default("quiet");
    let mut call = Call::on(Some("near"), Some("loud"));
    assert!(call.hears() > LOUD);
    // The other takes over at its first sound, which an idle one of
    // PulseAudio's may give only after a second or two.
    call.choose(DeviceKind::Microphone, "far");
    let chosen = Instant::now();
    call.goes_on("the other", |call| call.hears() < SILENT);
    println!("on the other within {:?}", chosen.elapsed());
    // The system's mixer calls both streams by the app's language, and by
    // another once the person picks it.
    let named = |kind: &str, name: &str| {
        let name = format!("media.name = \"{name}\"");
        pactl(&["list", kind]).contains(&name)
    };
    let before = language::current();
    for (locale, microphone, speaker) in [
        (Locale::En, "Microphone", "Playback"),
        (Locale::De, "Mikrofon", "Wiedergabe"),
        (Locale::Pl, "Mikrofon", "Odtwarzanie"),
    ] {
        language::activate(locale);
        call.goes_on(speaker, |_| {
            named("source-outputs", microphone) && named("sink-inputs", speaker)
        });
    }
    language::activate(before);
    // The monitor of what plays is offered to nobody, and is no microphone.
    let listing = plugged().unwrap();
    assert!(!listing.names[0].iter().any(|n| n == "loud.monitor"));
    assert_eq!(call.changes, []);
    // One that will not open leaves the call where it was.
    call.choose(DeviceKind::Microphone, "near");
    call.goes_on("the first again", |call| call.hears() > LOUD);
    call.choose(DeviceKind::Microphone, "gone");
    call.goes_on("the way back", |call| !call.changes.is_empty());
    assert_eq!(call.changes, [kept("gone", "near")]);
    assert!(call.hears() > LOUD);
    // Through all of it there was one to listen on.
    assert_eq!(call.without, Some(0));
}
fn kept(tried: &str, device: &str) -> (DeviceKind, Fallback) {
    let [tried, device] = [tried, device].map(|name| Some(name.to_owned()));
    (DeviceKind::Microphone, Fallback::Kept { tried, device })
}

/// A process held up until this is dropped.
struct Stopped<'a>(&'a str);
impl<'a> Stopped<'a> {
    fn now(process: &'a str) -> Self {
        tool(&["kill", "-STOP", process]).unwrap();
        Self(process)
    }
}
impl Drop for Stopped<'_> {
    fn drop(&mut self) {
        let _ = tool(&["kill", "-CONT", self.0]);
    }
}
/// PipeWire's streams begin once its session manager has linked them. While
/// that one is stopped every new stream hangs, and those there go on.
#[test]
#[ignore = "needs a sound server: tools/sound-server-test.sh"]
fn a_microphone_that_hangs_holds_up_neither_the_call_nor_the_settings() {
    let Ok(manager) = std::env::var("SOUND_MANAGER_PID") else {
        return println!("not on {}", server());
    };
    let _made = [
        Made::speaker("loud", "Loud"),
        Made::microphone("near", "Near", "loud"),
        Made::microphone("hangs", "Hangs", "loud"),
    ];
    make_default("loud");
    let mut call = Call::on(Some("near"), Some("loud"));
    assert!(call.hears() > LOUD);
    let stopped = Stopped::now(&manager);
    let asked = Instant::now();
    call.choose(DeviceKind::Microphone, "hangs");
    call.during(|| std::thread::sleep(Duration::from_secs(1)));
    let listed = call.during(|| {
        let asked = Instant::now();
        (plugged(), asked.elapsed())
    });
    println!("listed after {:?}", listed.1);
    assert!(listed.0.is_some() && listed.1 < Duration::from_secs(1));
    assert!(call.hears() > LOUD && call.changes.is_empty());
    call.goes_on("the way back", |call| !call.changes.is_empty());
    println!("given up on after {:?}", asked.elapsed());
    drop(stopped);
    assert_eq!(call.changes, [kept("hangs", "near")]);
    assert!(call.hears() > LOUD);
    // The server makes the other too, late, and nobody goes on recording
    // with it. No tool can look before the manager goes on.
    let recording = || pactl(&["list", "short", "source-outputs"]).lines().count();
    println!("streams that record: {}", recording());
    call.goes_on("the end of the other", |_| recording() == 1);
    // It takes over once the server is itself again.
    call.choose(DeviceKind::Microphone, "hangs");
    assert!(call.hears() > LOUD);
    assert_eq!((call.changes.len(), call.without), (1, Some(0)));
}

#[test]
#[ignore = "needs a sound server: tools/sound-server-test.sh"]
fn the_systems_route_follows_the_systems_default() {
    let _made = [
        Made::speaker("first", "First"),
        Made::speaker("second", "Second"),
    ];
    make_default("first");
    let mut call = Call::on(None, None);
    assert!(call.heard_at(["first"])[0] > LOUD);
    call.during(|| make_default("second"));
    call.during(|| std::thread::sleep(Duration::from_secs(1)));
    let heard = call.heard_at(["first", "second"]);
    println!("the default is the second: {heard:?}");
    assert!(heard[0] < SILENT && heard[1] > LOUD);
    assert_eq!(call.changes, []);
}

#[test]
#[ignore = "needs a sound server: tools/sound-server-test.sh"]
fn a_device_that_goes_in_a_call_gives_way_to_the_systems() {
    let log = Log::new();
    let stays = Made::speaker("stays", "Stays");
    let goes = Made::speaker("planted", "Planted's headset");
    let known = plugged().unwrap().known;
    let label = known.labels[1].get("planted").unwrap();
    assert!(
        label.starts_with("Planted") && label.ends_with("'s headset"),
        "{label}"
    );
    make_default("stays");
    let mut call = Call::on(None, Some("planted"));
    assert!(call.heard_at(["planted"])[0] > LOUD);
    call.during(|| drop(goes));
    let gone = Instant::now();
    call.goes_on("the switch", |call| !call.changes.is_empty());
    println!("switched after {:?}", gone.elapsed());
    assert_eq!(call.changes, [(DeviceKind::Speaker, Fallback::Switched)]);
    let [heard] = call.heard_at(["stays"]);
    println!("on the system's then: {heard}");
    assert!(heard > LOUD);
    assert!(!plugged().unwrap().names[1].iter().any(|n| n == "planted"));
    drop(stays);
    // The log has all of it, and the device by no name.
    let told = log.read();
    for line in [
        format!("sound goes through: {} ", server()),
        format!("the chosen speaker opens through {} ", server()),
        "the chosen speaker broke off: ".into(),
        format!("the system's speaker opens through {} ", server()),
    ] {
        assert!(told.contains(&line), "{line}");
    }
    assert!(!told.to_lowercase().contains("planted"));
}

#[test]
#[ignore = "needs a sound server: tools/sound-server-test.sh"]
fn a_call_with_no_microphone_plays_and_takes_the_one_plugged_in() {
    if !plugged().unwrap().names[0].is_empty() {
        return println!("this machine has a microphone of its own");
    }
    let _speaker = Made::speaker("plays", "Plays");
    make_default("plays");
    let told = |change| (DeviceKind::Microphone, change);
    // The chosen one is not there, and then no other is either.
    let mut call = Call::on(Some("elsewhere"), None);
    call.goes_on("the word of it", |call| call.devices.speechless());
    let without = [Fallback::Switched, Fallback::Unavailable].map(told);
    assert_eq!(call.changes, without);
    assert!(call.heard_at(["plays"])[0] > LOUD);
    // However long there is none, that is said once.
    call.during(|| std::thread::sleep(Duration::from_secs(4)));
    assert_eq!(call.changes, without);
    let _microphone = call.during(|| {
        let made = Made::microphone("plugged_in", "Plugged in", "plays");
        pactl(&["set-default-source", "plugged_in"]);
        made
    });
    call.goes_on("the microphone", |call| !call.devices.speechless());
    assert!(call.hears() > LOUD);
    println!("without, then with one: {:?}", call.changes);
    assert_eq!(call.changes[2..], [told(Fallback::Back)]);
}

#[test]
#[ignore = "needs a sound server: tools/sound-server-test.sh"]
fn a_device_back_at_once_goes_on_without_a_word() {
    let _made = [Made::speaker("other", "Other")];
    let headset = Made::speaker("headset", "Headset");
    make_default("other");
    let mut call = Call::on(None, Some("headset"));
    assert!(call.heard_at(["headset"])[0] > LOUD);
    // As a Bluetooth one does when its microphone is opened.
    let _headset = call.during(move || {
        drop(headset);
        std::thread::sleep(Duration::from_millis(300));
        Made::speaker("headset", "Headset")
    });
    call.during(|| std::thread::sleep(Duration::from_millis(2500)));
    let heard = call.heard_at(["headset", "other"]);
    println!("back on the headset: {heard:?}, {:?}", call.changes);
    assert!(heard[0] > LOUD && heard[1] < SILENT);
    assert_eq!(call.changes, []);
}

#[test]
#[ignore = "needs a sound server: tools/sound-server-test.sh"]
fn a_server_that_starts_again_gets_the_call_back() {
    let number = std::env::var("SOUND_SERVER_PID").expect("where the server's number is kept");
    let log = Log::new();
    let made = Made::speaker("before", "Before");
    make_default("before");
    let mut call = Call::on(None, None);
    assert!(call.heard_at(["before"])[0] > LOUD);
    let _made = call.during(move || {
        let before = fs::read_to_string(&number).unwrap();
        tool(&["kill", before.trim()]).unwrap();
        wait("the end of the server", || {
            fs::read_to_string(&number).is_ok_and(|next| next != before)
        });
        wait("the server", || tool(&["pactl", "info"]).is_ok());
        drop(made);
        let made = Made::speaker("after", "After");
        make_default("after");
        made
    });
    let back = Instant::now();
    let mut heard = 0.;
    while heard < LOUD && back.elapsed() < Duration::from_secs(10) {
        [heard] = call.heard_at(["after"]);
    }
    println!(
        "heard again after {:?}: {heard}, {:?}",
        back.elapsed(),
        call.changes
    );
    assert!(heard > LOUD);
    assert_eq!(call.changes.last().map(|c| c.0), Some(DeviceKind::Speaker));
    let told = log.read();
    assert!(told.contains("went away, streams open: 1"));
    assert!(told.contains("sound server: one answers again after "));
}

/// How far ahead a speaker's stream is while the computer is slow to come back
/// to it, and before that.
#[test]
#[ignore = "needs a sound server: tools/sound-server-test.sh"]
fn a_speaker_that_runs_out_goes_further_ahead() {
    let log = Log::new();
    let _made = Made::speaker("slow", "Slow");
    // When each piece was asked for, from the first on, and how far ahead the
    // stream was then.
    let asked = Arc::new(Mutex::new(Vec::<(Duration, Duration)>::new()));
    let (tell, mut first, mut slept) = (asked.clone(), None, 0);
    let fill = Sound::Plays(Box::new(move |data, latency| {
        data.fill(0.);
        let at = first.get_or_insert_with(Instant::now).elapsed();
        tell.lock().unwrap().push((at, latency.unwrap_or_default()));
        if slept < 6 && at > Duration::from_millis(600 + 200 * slept) {
            slept += 1;
            std::thread::sleep(Duration::from_millis(150));
        }
    }));
    let stream = super::open(Some("slow"), fill, Flag::default()).unwrap();
    let last = || asked.lock().unwrap().last().map(|(at, _)| *at);
    wait("the end of the stream", || {
        last() > Some(Duration::from_secs(3))
    });
    drop(stream);
    let most = |from: u64, to: u64| {
        let within = Duration::from_millis(from)..Duration::from_millis(to);
        let asked = asked.lock().unwrap();
        let some = asked.iter().filter(|(at, _)| within.contains(at));
        some.map(|(_, latency)| *latency).max().unwrap()
    };
    let (before, after) = (most(200, 600), most(2_200, 3_000));
    println!("the most ahead: {before:?} at first, {after:?} then");
    assert!(before < Duration::from_millis(60));
    assert!(after > before + FURTHER && after < Duration::from_millis(150));
    assert!(log.read().contains("ran out of sound"));
}

/// Run by itself before any server is up.
#[test]
#[ignore = "needs no sound server: tools/sound-server-test.sh"]
fn without_a_server_only_real_cards_are_listed() {
    assert!(!super::reached());
    let listing = plugged().unwrap();
    println!("{listing:#?}");
    assert!(!listing.known.server);
    assert!(listing.names.iter().flatten().all(|n| n.contains("CARD=")));
}
