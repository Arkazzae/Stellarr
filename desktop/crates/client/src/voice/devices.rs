//! Discovery runs only on request, off the real-time media loop. Device
//! names are resolved again at open; never fall back to another microphone.
use super::*;
use cpal::traits::{DeviceTrait, HostTrait};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    Microphone,
    Speaker,
    Camera,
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
    pub quality: u8,
}
impl Controller {
    pub fn can_share_screen(&self) -> bool {
        // Detached fixtures exercise the UI without opening hardware.
        self.tx.is_closed()
            || cfg!(windows)
            || (cfg!(target_os = "linux")
                && std::env::var_os("WAYLAND_DISPLAY").is_none()
                && std::env::var_os("DISPLAY").is_some())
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
            None => "Wyszukiwanie…",
            Some(choices) if choices.0[kind as usize].is_empty() => "Brak urządzeń",
            _ => "Domyślne",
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
        *current = list.get(index).cloned();
        if kind == DeviceKind::Microphone {
            self.muted = true;
        }
        if kind == DeviceKind::Camera && self.source() == Some(Source::Camera) {
            self.capture(None);
        }
        self.send();
    }
    pub fn quality(&self) -> &'static str {
        ["540p · 12 fps", "720p · 15 fps", "360p · 8 fps"][self.routes.quality as usize]
    }
    pub fn cycle_quality(&mut self) {
        self.routes.quality = (self.routes.quality + 1) % 3;
        self.capture(None);
    }
}
#[test]
fn changing_input_requires_new_consent() {
    let (mut v, _) = controller(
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
    assert!(v.muted);
    assert_eq!(v.device(DeviceKind::Microphone), "USB");
    v.cycle_device(DeviceKind::Camera);
    assert!(v.source().is_none());
    v.cycle_device(DeviceKind::Microphone);
    assert_eq!(v.device(DeviceKind::Microphone), "Domyślne");
}
