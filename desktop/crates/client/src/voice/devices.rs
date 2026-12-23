//! Discovery runs only on request, off the real-time media loop. Device
//! names are resolved again at open, and stand for the devices in the saved
//! settings; what a person reads is the label, which on Linux is another. A
//! device that is missing or lost gives way to the system's, as on the web,
//! and the microphone's switch is told.
use super::*;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    Microphone,
    Speaker,
    Camera,
}
/// What a call did about a device the person did not change themselves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fallback {
    /// The chosen device would not open or went away: the system's took its
    /// place, and the choice is forgotten, as the web forgets it.
    Switched,
    /// The device `tried` during the call would not open: the one before it,
    /// `device`, goes on and is the choice again.
    Kept {
        tried: Option<String>,
        device: Option<String>,
    },
    /// Nothing opens; the call goes on without it and keeps trying.
    Unavailable,
    /// The same, as the system keeps it from the app.
    Denied,
    /// It works again.
    Back,
    /// The chosen device went away while the call was not using it, as
    /// while muted: the choice is forgotten without a word, as the web
    /// forgets it.
    Forgotten,
}
/// The microphones, speakers and cameras plugged in, by name, the system's
/// own microphone and speaker, and what else is known of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Choices {
    pub(super) names: [Vec<String>; 3],
    pub(super) defaults: [Option<String>; 2],
    pub(super) known: audio::Known,
    /// What Linux's cameras are shown as, by name.
    pub(super) cameras: BTreeMap<String, String>,
    /// The other names they go by, each with the one listed.
    pub(super) aliases: BTreeMap<String, String>,
}
impl Choices {
    #[cfg(not(target_os = "linux"))]
    pub(super) fn scan() -> Option<Self> {
        Self::with_cameras(video::cameras())
    }
    #[cfg(target_os = "linux")]
    pub(super) fn scan() -> Option<Self> {
        Some(Self::with_cameras(vec![])?.with_nodes(&video::nodes::all()))
    }
    /// Linux's cameras, each listed by a name that lasts and shown as the
    /// system calls it.
    #[cfg(target_os = "linux")]
    fn with_nodes(mut self, nodes: &[video::nodes::Node]) -> Self {
        let own = |n: &video::nodes::Node| (n.name().to_owned(), n.label.clone());
        let mut labels: Vec<_> = nodes.iter().map(own).collect();
        labels.sort_by_cached_key(audio::by_label);
        audio::tell_apart(&mut labels);
        self.names[2] = labels.iter().map(|(name, _)| name.clone()).collect();
        self.cameras = labels.into_iter().collect();
        self.aliases = nodes
            .iter()
            .flat_map(|n| {
                n.names()
                    .skip(1)
                    .map(|also| (also.clone(), n.name().into()))
            })
            .collect();
        self
    }
    /// The audio devices as they are now, beside cameras listed before:
    /// listing those can take seconds. None while Linux's sound server is on
    /// its way back.
    pub(super) fn with_cameras(mut cameras: Vec<String>) -> Option<Self> {
        let sound = audio::plugged();
        let audio::Listing {
            names: [microphones, speakers],
            defaults,
            known,
        } = if cfg!(target_os = "linux") {
            sound?
        } else {
            sound.unwrap_or_default()
        };
        audio::tidy(&mut cameras);
        Some(Self {
            names: [microphones, speakers, cameras],
            defaults,
            known,
            ..Self::default()
        })
    }
    /// What a device is shown as.
    fn label<'a>(&'a self, kind: DeviceKind, name: &'a str) -> &'a str {
        let labels = match kind {
            DeviceKind::Camera => &self.cameras,
            kind => &self.known.labels[kind as usize],
        };
        labels.get(name).map_or(name, String::as_str)
    }
}
#[derive(Debug, Clone, Default)]
pub(super) struct Routes {
    pub selected: [Option<String>; 3],
    pub tuning: audio::Tuning,
    pub ptt: bool,
    pub input_epoch: u64,
    pub quality: u8,
    pub screen_quality: u8,
    pub screen: video::Screen,
    pub monitor: bool,
    pub listen: bool,
}
impl Controller {
    pub fn can_share_screen(&self) -> bool {
        // Detached fixtures exercise the UI without opening hardware.
        self.tx.is_closed() || cfg!(any(windows, target_os = "linux", target_os = "macos"))
    }
    /// The devices listed last: the name each is chosen by, and its label.
    /// One the system knows to have nothing plugged in is left out, unless it
    /// is the chosen one.
    pub fn devices(&self, kind: DeviceKind) -> Vec<(&str, &str)> {
        let Some(choices) = &self.choices else {
            return vec![];
        };
        let unplugged = choices.known.unplugged.get(kind as usize);
        let offered = |name: &&String| {
            unplugged.is_none_or(|u| !u.contains(name)) || self.chosen_device(kind) == Some(name)
        };
        let names = choices.names[kind as usize].iter().filter(offered);
        names
            .map(|n| (n.as_str(), choices.label(kind, n)))
            .collect()
    }
    /// Whether the devices have been listed yet.
    pub fn devices_listed(&self) -> bool {
        self.choices.is_some()
    }
    /// The device chosen by name; none for the system's.
    pub fn chosen_device(&self, kind: DeviceKind) -> Option<&str> {
        self.routes.selected[kind as usize].as_deref()
    }
    /// What the chosen device is shown as, also before the devices have been
    /// listed.
    pub fn chosen_label(&self, kind: DeviceKind) -> Option<&str> {
        let name = self.chosen_device(kind)?;
        Some(self.labels[kind as usize].as_deref().unwrap_or(name))
    }
    /// What the system's microphone or speaker is now, where it has a name
    /// of its own.
    pub fn system_device(&self, kind: DeviceKind) -> Option<&str> {
        let choices = self.choices.as_ref()?;
        let name = choices.defaults.get(kind as usize)?.as_deref()?;
        (name != "default").then(|| choices.label(kind, name))
    }
    /// Takes over the name the chosen camera is listed by, where it was
    /// chosen by another: the first release kept its number. Whether it was.
    fn rename_camera(&mut self) -> bool {
        let chosen = &mut self.routes.selected[DeviceKind::Camera as usize];
        let aliases = self.choices.as_ref().map(|c| &c.aliases);
        let listed = chosen.as_ref().and_then(|name| aliases?.get(name));
        let moved = listed.is_some();
        if let Some(name) = listed {
            *chosen = Some(name.clone());
        }
        moved
    }
    /// Takes over the label the chosen device is listed under, which is kept
    /// beside its name. Whether that is news.
    fn relabel(&mut self, kind: DeviceKind) -> bool {
        let label = match (&self.choices, self.chosen_device(kind)) {
            (_, None) => None,
            (Some(c), Some(name)) if c.names[kind as usize].iter().any(|n| n == name) => {
                Some(c.label(kind, name).to_owned()).filter(|label| label != name)
            }
            _ => return false,
        };
        let kept = &mut self.labels[kind as usize];
        let before = std::mem::replace(kept, label);
        *kept != before
    }
    /// Why no microphone opens for the call, so that nobody hears you.
    pub fn without_mic(&self) -> Option<&'static str> {
        self.silent
    }
    /// Takes a device by name, or the system's for none, in a call as well
    /// as outside one. Another microphone carries the mute as it was, as on
    /// the web (webrtcMicrophone.ts replace keeps the store's muted state).
    /// A camera that is on goes on until the new one shows something
    /// (`Update::CameraChanged`); one still opening is let go of.
    pub fn choose_device(&mut self, kind: DeviceKind, name: Option<&str>) {
        if self.chosen_device(kind) == name {
            return;
        }
        self.routes.selected[kind as usize] = name.map(str::to_owned);
        self.labels[kind as usize] = None;
        self.relabel(kind);
        // Another try at the microphone ends the notice of the last.
        if kind == DeviceKind::Microphone && self.problem.as_ref().is_some_and(|p| p.recovered()) {
            self.settled();
        }
        if kind == DeviceKind::Camera && self.camera_pending() {
            self.revoke(Source::Camera);
            self.capture = Some(Arc::new(video::Permit::publish(false)));
        }
        self.send_stage();
    }
    /// The devices plugged in now. A chosen one that went away is forgotten
    /// for the system's, as on the web; in a call its own switch says so.
    pub(super) fn listed(&mut self, next: Choices) {
        let whole = next.known.server;
        let before = self.choices.replace(next);
        let kinds = [
            DeviceKind::Microphone,
            DeviceKind::Speaker,
            DeviceKind::Camera,
        ];
        let moved = self.rename_camera();
        let renamed = kinds.map(|kind| self.relabel(kind)).contains(&true);
        if moved || renamed {
            self.note_settings();
        }
        if self.current.is_some() {
            return;
        }
        for kind in kinds {
            let Some(name) = self.chosen_device(kind).map(str::to_owned) else {
                continue;
            };
            let has = |c: &Choices| c.names[kind as usize].contains(&name);
            // ALSA leaves out a device that something else holds, so there
            // only one that was listed can be said to have gone. A sound
            // server lists all, as the kernel does the cameras: a name it
            // does not know, as ALSA's own that the first release kept, is
            // no device.
            let known = !cfg!(target_os = "linux")
                || whole
                || kind == DeviceKind::Camera
                || before.as_ref().is_some_and(has);
            if known && !self.choices.as_ref().is_some_and(has) {
                self.choose_device(kind, None);
            }
        }
    }
    /// The call's own switch of a device. The microphone's is told on the
    /// call's notice; the speaker's is only remembered, as on the web.
    pub(super) fn fell_back(&mut self, kind: DeviceKind, change: Fallback) {
        let mic = kind == DeviceKind::Microphone;
        match change {
            Fallback::Switched | Fallback::Forgotten => {
                self.routes.selected[kind as usize] = None;
                self.labels[kind as usize] = None;
                // Where no microphone opens, the system's has yet to.
                if mic && change == Fallback::Switched && self.silent.is_none() {
                    self.problem = Some(problem::Problem::device(problem::SWITCHED));
                }
                self.send();
            }
            // Unless yet another was chosen since, which is on its way.
            Fallback::Kept { tried, device } if self.chosen_device(kind) == tried.as_deref() => {
                self.routes.selected[kind as usize] = device;
                self.labels[kind as usize] = None;
                self.relabel(kind);
                if mic {
                    self.problem = Some(problem::Problem::device(problem::KEPT));
                }
                self.send();
            }
            Fallback::Unavailable | Fallback::Denied if mic => {
                if let Some(meter) = &self.meter {
                    meter.lose()
                }
                let denied = change == Fallback::Denied;
                let why = if denied { DENIED } else { DEVICE };
                self.silent = Some(why);
                self.problem = Some(problem::Problem::device(why));
            }
            Fallback::Back if mic => {
                self.silent = None;
                if (self.problem.as_ref())
                    .is_some_and(|p| p.kind == problem::Kind::Mic && p.seat.is_none())
                {
                    self.problem = None;
                }
            }
            _ => {}
        }
    }
    /// Another trouble's notice is over, whatever it was. While no microphone
    /// opens nobody hears you, so that is said again: the call tells it only
    /// as it begins.
    pub(super) fn settled(&mut self) {
        self.problem = self.silent.map(problem::Problem::device);
    }
    /// The notice of something that is over was there to be read. One that
    /// lasts takes its place.
    pub fn passed(&mut self) {
        if self.silent.is_some() {
            self.settled()
        }
    }
}
#[test]
fn changing_the_microphone_keeps_the_mute_as_on_the_web() {
    // With nobody at the other end no camera would have to open first.
    let (mut v, _calls) = fresh_controller(
        vec![Channel {
            id: "1".into(),
            name: "r".into(),
        }],
        HashMap::new(),
    );
    let choices = |cameras: &[&str]| Choices {
        names: [
            vec!["USB".into()],
            vec![],
            cameras.iter().map(|c| c.to_string()).collect(),
        ],
        ..Default::default()
    };
    v.listed(choices(&["Camera"]));
    v.select(Some(0));
    v.update(Update::Connected(1));
    v.capture(Some(Source::Camera));
    v.choose_device(DeviceKind::Microphone, Some("USB"));
    assert!(!v.muted);
    v.mute();
    v.choose_device(DeviceKind::Microphone, None);
    v.choose_device(DeviceKind::Microphone, Some("USB"));
    assert!(v.muted);
    assert_eq!(v.chosen_device(DeviceKind::Microphone), Some("USB"));
    // A camera still opening is let go of for the one chosen now, and one
    // that is on goes on until the other is.
    let first = v.capture.clone().unwrap();
    v.choose_device(DeviceKind::Camera, Some("Camera"));
    assert_eq!(v.chosen_device(DeviceKind::Camera), Some("Camera"));
    let next = v.capture.clone().unwrap();
    assert!(first.revoked() && !next.revoked() && v.camera_pending());
    v.update(Update::CameraOpen(1, v.video_epoch));
    v.choose_device(DeviceKind::Camera, None);
    assert!(v.camera() && Arc::ptr_eq(&next, v.capture.as_ref().unwrap()));
    assert!(!next.revoked());
    v.choose_device(DeviceKind::Camera, Some("Camera"));
    v.choose_device(DeviceKind::Microphone, None);
    assert_eq!(v.chosen_device(DeviceKind::Microphone), None);
    // Outside a call, one that goes away gives way to the system's.
    v.select(None);
    v.listed(choices(&[]));
    assert_eq!(v.chosen_device(DeviceKind::Camera), None);
}

impl Controller {
    /// The current choice of a listed parameter: Opus target (3), noise
    /// suppression mode (4) and playback profile (9) in the web's order,
    /// camera (11) or screen (16) preset.
    pub fn choice(&self, index: u8) -> u8 {
        match index {
            3 => self.routes.tuning.opus,
            4 => self.routes.tuning.noise.index(),
            9 => self.routes.tuning.profile,
            11 => self.routes.quality,
            16 => self.routes.screen_quality,
            _ => 0,
        }
    }
    /// Picks a listed parameter directly, as the call's quality menus do.
    pub fn choose(&mut self, index: u8, value: u8) {
        let t = &mut self.routes.tuning;
        let within = |source| usize::from(value) < profile::presets(source).len();
        match (index, value) {
            (3, 0..=5) => t.opus = value,
            (4, 0..=4) => t.noise = audio::Noise::at(value).unwrap_or_default(),
            // One's own curve starts from the profile's, as on the web.
            (9, 4) => t.profile = 4,
            (9, 0..=3) => t.preset(value),
            (11, _) if within(Source::Camera) => self.routes.quality = value,
            (16, _) if within(Source::Screen) => self.routes.screen_quality = value,
            _ => return,
        }
        self.send();
    }
}
#[test]
fn menus_choose_listed_parameters_within_range() {
    let (mut v, _) = fresh_controller(vec![], HashMap::new());
    // Cameras have three presets, screens four.
    for (index, value, past) in [(3, 5, 6), (4, 2, 5), (11, 2, 3), (16, 3, 4)] {
        v.choose(index, value);
        assert_eq!(v.choice(index), value);
        v.choose(index, past);
        assert_eq!(v.choice(index), value);
    }
    v.choose(0, 1);
    assert_eq!(v.choice(0), 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADSET: &str = "alsa_output.usb-Headset.analog-stereo";
    const SCREEN: &str = "alsa_output.pci-0000_0a_00.1.hdmi-stereo";

    fn beside_a_call() -> Controller {
        fresh_controller(vec![], HashMap::new()).0
    }
    /// What a sound server says of two speakers, the screen's own switched
    /// off or its cable pulled where `dark`.
    fn served(headset: &str, dark: bool) -> Choices {
        let labels = [(HEADSET, headset), (SCREEN, "Screen (HDMI)")];
        let labels = labels.map(|(name, label)| (name.to_string(), label.to_string()));
        Choices {
            names: [vec![], vec![HEADSET.into(), SCREEN.into()], vec![]],
            defaults: [None, Some(HEADSET.into())],
            known: audio::Known {
                labels: [Default::default(), labels.into()],
                unplugged: [vec![], dark.then(|| SCREEN.into()).into_iter().collect()],
                server: true,
            },
            ..Default::default()
        }
    }

    #[test]
    fn a_device_is_read_by_its_label_and_chosen_by_its_name() {
        let mut v = beside_a_call();
        v.listed(served("USB Headset", true));
        let speaker = DeviceKind::Speaker;
        assert_eq!(v.devices(speaker), [(HEADSET, "USB Headset")]);
        assert_eq!(v.system_device(speaker), Some("USB Headset"));
        assert_eq!(v.chosen_label(speaker), None);
        // The screen's socket is empty, and it is offered once it is not.
        v.listed(served("USB Headset", false));
        v.choose_device(speaker, Some(SCREEN));
        assert_eq!(v.chosen_label(speaker), Some("Screen (HDMI)"));
        // Chosen, it stays on the list with its cable pulled.
        v.listed(served("USB Headset", true));
        assert_eq!(v.chosen_device(speaker), Some(SCREEN));
        assert_eq!(v.devices(speaker).len(), 2);
        v.choose_device(speaker, None);
        assert_eq!(v.devices(speaker).len(), 1);
        assert_eq!(v.chosen_label(speaker), None);
    }

    #[test]
    fn the_label_is_kept_with_the_choice_and_follows_the_systems() {
        let mut v = beside_a_call();
        v.listed(served("USB Headset", false));
        v.choose_device(DeviceKind::Speaker, Some(HEADSET));
        let kept = v.keeper.settings().0;
        assert_eq!(kept.devices[1].as_deref(), Some(HEADSET));
        assert_eq!(kept.labels[1].as_deref(), Some("USB Headset"));
        // At the next start it is read before any device has been listed.
        let mut next = beside_a_call();
        next.adopt(kept);
        assert_eq!(next.chosen_label(DeviceKind::Speaker), Some("USB Headset"));
        // Somebody renames it in the system's own settings.
        next.listed(served("Office", false));
        assert_eq!(next.chosen_label(DeviceKind::Speaker), Some("Office"));
        let kept = next.keeper.settings().0;
        assert_eq!(kept.labels[1].as_deref(), Some("Office"));
    }

    #[test]
    fn a_choice_the_sound_server_does_not_know_gives_way_to_the_systems() {
        for old in ["front:CARD=Generic,DEV=0", "pipewire", "default"] {
            let mut v = beside_a_call();
            v.choose_device(DeviceKind::Speaker, Some(old));
            v.listed(served("USB Headset", false));
            assert_eq!(v.chosen_device(DeviceKind::Speaker), None, "{old}");
            assert_eq!(v.keeper.settings().0.devices[1], None);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_camera_is_kept_by_the_name_that_lasts_and_read_by_its_label() {
        let node = |path: &str, link: &str, label: &str| video::nodes::Node {
            path: path.into(),
            links: vec![link.into()],
            label: label.into(),
        };
        let desk = |path: &str| node(path, "/dev/v4l/by-id/desk", "Desk Cam");
        let twins = |first: &str, second: &str| {
            let lid = node("/dev/video1", "/dev/v4l/by-path/lid", "Lid Cam");
            let twin = node(second, "/dev/v4l/by-path/two", "Desk Cam");
            Choices::default().with_nodes(&[lid, desk(first), twin])
        };
        // The first release kept the number.
        let camera = DeviceKind::Camera;
        let mut v = beside_a_call();
        v.choose_device(camera, Some("/dev/video4"));
        v.listed(twins("/dev/video4", "/dev/video6"));
        assert_eq!(v.chosen_device(camera), Some("/dev/v4l/by-id/desk"));
        assert_eq!(v.chosen_label(camera), Some("Desk Cam"));
        assert_eq!(
            v.devices(camera),
            [
                ("/dev/v4l/by-id/desk", "Desk Cam"),
                ("/dev/v4l/by-path/two", "Desk Cam (2)"),
                ("/dev/v4l/by-path/lid", "Lid Cam"),
            ]
        );
        let kept = v.keeper.settings().0;
        assert_eq!(kept.devices[2].as_deref(), Some("/dev/v4l/by-id/desk"));
        // The numbers change places over a restart, and the choice stays.
        let mut next = beside_a_call();
        next.adopt(kept);
        next.listed(twins("/dev/video6", "/dev/video4"));
        assert_eq!(next.chosen_device(camera), Some("/dev/v4l/by-id/desk"));
        // One that is not there gives way, a second device of a webcam too.
        for gone in ["/dev/v4l/by-id/desk", "/dev/video5"] {
            next.choose_device(camera, Some(gone));
            next.listed(Choices::default().with_nodes(&[]));
            assert_eq!(next.chosen_device(camera), None);
        }
        assert_eq!(next.keeper.settings().0.devices[2], None);
    }
}
