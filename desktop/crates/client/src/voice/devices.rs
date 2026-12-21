//! Discovery runs only on request, off the real-time media loop. Device
//! names are resolved again at open. A device that is missing or lost gives
//! way to the system's, as on the web, and the microphone's switch is told.
use super::*;
use cpal::traits::{DeviceTrait, HostTrait};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    Microphone,
    Speaker,
    Camera,
}
/// What a call did about a device the person did not change themselves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fallback {
    /// The chosen device would not open or went away: the system's took its
    /// place, and the choice is forgotten, as the web forgets it.
    Switched,
    /// Nothing opens; the call goes on without it and keeps trying.
    Unavailable,
    /// It works again.
    Back,
}
#[derive(Debug, Default)]
pub struct Choices([Vec<String>; 3]);
impl Choices {
    pub(super) fn scan() -> Self {
        let host = cpal::default_host();
        let mut lists = [
            host.input_devices()
                .ok()
                .into_iter()
                .flatten()
                .filter_map(|d| d.name().ok())
                .take(128)
                .collect(),
            host.output_devices()
                .ok()
                .into_iter()
                .flatten()
                .filter_map(|d| d.name().ok())
                .take(128)
                .collect(),
            video::cameras(),
        ];
        for names in &mut lists {
            names.retain(|n| !n.is_empty() && n.len() < 512);
            names.sort();
            names.dedup();
        }
        Self(lists)
    }
}
#[derive(Debug, Clone, Default)]
pub(super) struct Routes {
    pub selected: [Option<String>; 3],
    pub scan: u64,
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
        self.tx.is_closed() || cfg!(any(windows, target_os = "linux"))
    }
    pub fn discover(&mut self) {
        if self.connected {
            self.choices = None;
            self.routes.scan += 1;
            self.send();
        }
    }
    pub fn device(&self, kind: DeviceKind) -> &str {
        if let Some(name) = &self.routes.selected[kind as usize] {
            return name;
        }
        match &self.choices {
            None if self.tx.is_closed() => crate::tr!("Domyślne", "Default", "Standard"),
            None if self.scan.is_none() && !self.connected => {
                crate::tr!("Brak urządzeń", "No devices", "Keine Geräte")
            }
            None => crate::tr!("Wyszukiwanie…", "Searching…", "Suche…"),
            Some(choices) if choices.0[kind as usize].is_empty() => {
                crate::tr!("Brak urządzeń", "No devices", "Keine Geräte")
            }
            _ => crate::tr!("Domyślne", "Default", "Standard"),
        }
    }
    pub fn cycle_device(&mut self, kind: DeviceKind) {
        let Some(list) = self.choices.as_ref().map(|c| &c.0[kind as usize]) else {
            return;
        };
        if list.is_empty() {
            return;
        }
        let current = &mut self.routes.selected[kind as usize];
        let index = current
            .as_ref()
            .and_then(|v| list.iter().position(|name| name == v))
            .map_or(0, |i| i + 1);
        // Another microphone carries the mute as it was, as on the web
        // (webrtcMicrophone.ts replace keeps the store's muted state).
        *current = list.get(index).cloned();
        if kind == DeviceKind::Camera && self.camera() {
            self.stop(Source::Camera);
        }
        self.send();
    }
    /// The call's own switch of a device. The microphone's is told on the
    /// call's notice; the speaker's is only remembered, as on the web.
    pub(super) fn fell_back(&mut self, kind: DeviceKind, change: Fallback) {
        let mic = kind == DeviceKind::Microphone;
        match change {
            Fallback::Switched => {
                self.routes.selected[kind as usize] = None;
                self.save_choices();
                if mic {
                    self.problem = Some(problem::Problem::device(problem::SWITCHED));
                }
                self.send();
            }
            Fallback::Unavailable if mic => {
                self.problem = Some(problem::Problem::device(DEVICE));
            }
            Fallback::Back
                if mic
                    && self
                        .problem
                        .as_ref()
                        .is_some_and(|p| p.kind == problem::Kind::Mic && p.seat.is_none()) =>
            {
                self.problem = None;
            }
            _ => {}
        }
    }
    pub fn quality(&self) -> &'static str {
        if self.routes.quality != self.routes.screen_quality || self.routes.quality >= 3 {
            crate::tr!("Własna jakość", "Custom quality", "Eigene Qualität")
        } else {
            ["540p · 12 fps", "720p · 15 fps", "360p · 8 fps"][self.routes.quality as usize]
        }
    }
    pub fn cycle_quality(&mut self) {
        self.routes.quality = (self.routes.quality + 1) % 3;
        self.routes.screen_quality = self.routes.quality;
        self.capture(None);
    }
}
#[test]
fn changing_the_microphone_keeps_the_mute_as_on_the_web() {
    let (mut v, _) = fresh_controller(
        vec![Channel {
            id: "1".into(),
            name: "r".into(),
        }],
        HashMap::new(),
    );
    v.choices = Some(Choices([vec!["USB".into()], vec![], vec!["Camera".into()]]));
    v.select(Some(0));
    v.update(Update::Connected(1));
    v.mute();
    v.capture(Some(Source::Camera));
    v.cycle_device(DeviceKind::Microphone);
    assert!(!v.muted && v.can_toggle_by_key());
    assert_eq!(v.device(DeviceKind::Microphone), "USB");
    v.cycle_device(DeviceKind::Camera);
    assert!(v.source().is_none());
    v.cycle_device(DeviceKind::Microphone);
    assert_eq!(v.device(DeviceKind::Microphone), "Domyślne");
}

impl Controller {
    pub fn parameter(&self, index: u8) -> String {
        let t = self.routes.tuning;
        let toggle = |v: bool| {
            if v {
                crate::tr!("Wł.", "On", "Ein")
            } else {
                crate::tr!("Wył.", "Off", "Aus")
            }
            .to_owned()
        };
        match index {
            0 => format!("{:+} dB", t.input_gain_db),
            1 => format!("{}%", t.output_volume),
            2 => {
                if self.routes.ptt {
                    self.keys.label(4)
                } else {
                    crate::tr!("Głos", "Voice", "Stimme").into()
                }
            }
            3 => {
                if t.opus == 0 {
                    "Opus Auto".into()
                } else {
                    format!("{} kb/s", audio::RATES[t.opus as usize])
                }
            }
            // The web's names for the modes are the shell's to draw.
            4 => {
                ["browser", "rnnoise", "gtcrn", "speex", "off"][usize::from(t.noise.index())].into()
            }
            5 => toggle(t.echo_cancellation),
            6 => toggle(t.auto_gain_control),
            7 => toggle(t.input_gate),
            8 => format!("{}%", t.vad_sensitivity),
            9 => [
                crate::tr!("Wył.", "Off", "Aus"),
                "Natural",
                "Studio",
                "Broadcast",
                crate::tr!("Własny", "Custom", "Eigen"),
            ][t.profile as usize]
                .into(),
            10 => format!("{}%", t.compression),
            11 => [
                "540p/12", "720p/15", "360p/8", "480p/24", "720p/30", "1080p/30",
            ][self.routes.quality as usize]
                .into(),
            16 => [
                "540p/12",
                "720p/15",
                "360p/8",
                "720p/15 Eco",
                "1080p/30",
                "1440p/30",
            ][self.routes.screen_quality as usize]
                .into(),
            12..=15 => format!("{:+.1} dB", t.eq[(index - 12) as usize] as f32 / 2.),
            _ => String::new(),
        }
    }
    pub fn tune(&mut self, index: u8, up: bool) {
        let t = &mut self.routes.tuning;
        let delta = if up { 1i8 } else { -1 };
        let cycle = |n: u8, total: u8| {
            if up {
                (n + 1) % total
            } else {
                (n + total - 1) % total
            }
        };
        let level = |n: u8| n.saturating_add_signed(delta * 5).min(100);
        match index {
            0 => t.input_gain_db = (t.input_gain_db + delta).clamp(-12, 24),
            1 => t.output_volume = level(t.output_volume),
            2 => return self.toggle_talk_mode(),
            3 => t.opus = cycle(t.opus, 6),
            4 => t.noise = audio::Noise::at(cycle(t.noise.index(), 5)).unwrap_or_default(),
            5 => t.echo_cancellation = !t.echo_cancellation,
            6 => t.auto_gain_control = !t.auto_gain_control,
            7 => t.input_gate = !t.input_gate,
            8 => t.vad_sensitivity = level(t.vad_sensitivity),
            9 => t.preset(cycle(t.profile.min(3), 4)),
            10 => {
                t.profile = 4;
                t.compression = level(t.compression);
            }
            11 => self.routes.quality = cycle(self.routes.quality, 6),
            16 => self.routes.screen_quality = cycle(self.routes.screen_quality, 6),
            12..=15 => {
                t.profile = 4;
                let b = &mut t.eq[(index - 12) as usize];
                *b = (*b + delta).clamp(-24, 24);
            }
            _ => return,
        }
        debug_assert!(t.valid());
        self.send();
    }
}

impl Controller {
    /// The current choice of a listed parameter: Opus target (3), noise
    /// suppression mode in the web's order (4), camera (11) or screen (16)
    /// preset.
    pub fn choice(&self, index: u8) -> u8 {
        match index {
            3 => self.routes.tuning.opus,
            4 => self.routes.tuning.noise.index(),
            11 => self.routes.quality,
            16 => self.routes.screen_quality,
            _ => 0,
        }
    }
    /// Picks a listed parameter directly, as the call's quality menus do.
    /// Video presets apply when capture starts again.
    pub fn choose(&mut self, index: u8, value: u8) {
        let t = &mut self.routes.tuning;
        match (index, value) {
            (3, 0..=5) => t.opus = value,
            (4, 0..=4) => t.noise = audio::Noise::at(value).unwrap_or_default(),
            (11, 0..=5) => self.routes.quality = value,
            (16, 0..=5) => self.routes.screen_quality = value,
            _ => return,
        }
        self.send();
    }
    pub fn position(&self, id: u8) -> u8 {
        let t = self.routes.tuning;
        match id {
            0 => ((i16::from(t.input_gain_db) + 12) * 100 / 36) as u8,
            1 => t.output_volume,
            8 => t.vad_sensitivity,
            10 => t.compression,
            12..=15 => ((i16::from(t.eq[(id - 12) as usize]) + 24) * 100 / 48) as u8,
            _ => 0,
        }
    }
    pub fn set_position(&mut self, id: u8, p: u8) {
        let t = &mut self.routes.tuning;
        let p = p.min(100);
        match id {
            0 => t.input_gain_db = ((u16::from(p) * 36 + 50) / 100) as i8 - 12,
            1 => t.output_volume = p,
            8 => t.vad_sensitivity = p,
            10 => {
                t.profile = 4;
                t.compression = p;
            }
            12..=15 => {
                t.profile = 4;
                t.eq[(id - 12) as usize] = ((u16::from(p) * 48 + 50) / 100) as i8 - 24;
            }
            _ => return,
        }
        self.send();
    }
}
#[test]
fn menus_choose_listed_parameters_within_range() {
    let (mut v, _) = fresh_controller(vec![], HashMap::new());
    for (index, value) in [(3, 5), (4, 2), (11, 3), (16, 4)] {
        v.choose(index, value);
        assert_eq!(v.choice(index), value);
        v.choose(index, 6);
        assert_eq!(v.choice(index), value);
    }
    assert_eq!(v.parameter(3), "256 kb/s");
    assert_eq!(
        (v.parameter(4), v.parameter(11)),
        ("gtcrn".into(), "480p/24".into())
    );
    v.choose(0, 1);
    assert_eq!(v.choice(0), 0);
}
