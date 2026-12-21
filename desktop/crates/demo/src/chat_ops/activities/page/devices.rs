//! The devices a page may use once the person lets it: the microphone's
//! level and a picture of the camera, never the devices themselves. The host
//! page asks, opens and closes under the SDK's own rules (media-host.js);
//! what is open is decided here. A device opens only for a question the
//! person said yes to, and everything ends with the page's run.
use stellarr_client::chat_ops::activities::{
    Device, DeviceAsk, DeviceWord, device_push, stop_push,
};

/// How far one device is, with the number of the question it stands for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Stage {
    #[default]
    Idle,
    Asked(u32),
    /// The person said yes; the page has not opened it yet.
    Allowed(u32),
    Opening(u32),
    Open(u32),
}
impl Stage {
    fn id(self) -> Option<u32> {
        match self {
            Self::Idle => None,
            Self::Asked(id) | Self::Allowed(id) | Self::Opening(id) | Self::Open(id) => Some(id),
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Devices {
    stages: [Stage; 2],
    /// The call's own camera was on when last heard of.
    camera: bool,
}
impl Devices {
    fn stage(&mut self, device: Device) -> &mut Stage {
        &mut self.stages[device as usize]
    }
    /// The page's run ended, and with it every question and device.
    pub(super) fn reset(&mut self) {
        self.stages = Default::default();
    }
    /// What the host page asks, and what to tell it at once. `may` is
    /// whether the package declares the device and the app has it.
    pub(super) fn heard(
        &mut self,
        ask: DeviceAsk,
        device: Device,
        id: u32,
        may: bool,
    ) -> Option<String> {
        let open = self.question().is_some();
        let stage = self.stage(device);
        match ask {
            // The media host asks one question at a time, and none for a
            // device in use: anything else is refused.
            DeviceAsk::Ask if !may || open || *stage != Stage::Idle => {
                Some(device_push(id, DeviceWord::Allowed(false)))
            }
            DeviceAsk::Ask => {
                *stage = Stage::Asked(id);
                None
            }
            DeviceAsk::Open if *stage == Stage::Allowed(id) => {
                *stage = Stage::Opening(id);
                None
            }
            DeviceAsk::Open => Some(device_push(id, DeviceWord::Ended)),
            DeviceAsk::Close => {
                if stage.id() == Some(id) {
                    *stage = Stage::Idle;
                }
                None
            }
        }
    }
    /// The question open now, by its device and number.
    pub(super) fn question(&self) -> Option<(Device, u32)> {
        Device::ALL
            .into_iter()
            .find_map(|d| match self.stages[d as usize] {
                Stage::Asked(id) => Some((d, id)),
                _ => None,
            })
    }
    /// The person's answer, and what to tell the page.
    pub(super) fn answer(&mut self, device: Device, yes: bool) -> Option<String> {
        let stage = self.stage(device);
        let Stage::Asked(id) = *stage else {
            return None;
        };
        *stage = if yes { Stage::Allowed(id) } else { Stage::Idle };
        Some(device_push(id, DeviceWord::Allowed(yes)))
    }
    /// In use from the person's yes on, as the web counts it, so that its
    /// Stop is there from the first moment.
    pub(super) fn used(&self, device: Device) -> bool {
        !matches!(self.stages[device as usize], Stage::Idle | Stage::Asked(_))
    }
    /// The page has it open, or waits for it to open.
    pub(super) fn wants(&self, device: Device) -> bool {
        matches!(
            self.stages[device as usize],
            Stage::Opening(_) | Stage::Open(_)
        )
    }
    /// The device opened, or did not or went; what to tell the page.
    pub(super) fn came(&mut self, device: Device, opened: bool) -> Option<String> {
        let stage = self.stage(device);
        let (next, id, word) = match *stage {
            Stage::Opening(id) if opened => (Stage::Open(id), id, DeviceWord::Opened),
            Stage::Opening(id) | Stage::Open(id) if !opened => (Stage::Idle, id, DeviceWord::Ended),
            _ => return None,
        };
        *stage = next;
        Some(device_push(id, word))
    }
    /// The person stopped it; what to tell the page.
    pub(super) fn stop(&mut self, device: Device) -> Option<String> {
        if !self.used(device) {
            return None;
        }
        *self.stage(device) = Stage::Idle;
        Some(stop_push(device, false))
    }
    /// The call's own camera went on or off. Going off it takes the
    /// activity's with it, a question about it included, as on the web.
    pub(super) fn call_camera(&mut self, on: bool) -> Option<String> {
        if !std::mem::replace(&mut self.camera, on) || on {
            return None;
        }
        let stage = self.stage(Device::CameraTile);
        if *stage == Stage::Idle {
            return None;
        }
        *stage = Stage::Idle;
        Some(stop_push(Device::CameraTile, true))
    }
}

#[cfg(test)]
mod tests {
    use super::Device::{CameraTile, MicrophoneLevel};
    use super::*;

    fn word(push: Option<String>) -> String {
        push.unwrap_or_default()
    }

    #[test]
    fn a_device_opens_only_for_a_question_the_person_allowed() {
        let mut d = Devices::default();
        // Never asked, refused, and not declared.
        assert!(word(d.heard(DeviceAsk::Open, MicrophoneLevel, 1, true)).contains("ended"));
        assert!(word(d.heard(DeviceAsk::Ask, CameraTile, 2, false)).contains("false"));
        assert_eq!(d.heard(DeviceAsk::Ask, MicrophoneLevel, 3, true), None);
        assert_eq!(d.question(), Some((MicrophoneLevel, 3)));
        assert!(word(d.heard(DeviceAsk::Open, MicrophoneLevel, 3, true)).contains("ended"));
        assert!(word(d.answer(MicrophoneLevel, false)).contains("false"));
        assert!(!d.used(MicrophoneLevel) && !d.wants(MicrophoneLevel));
        assert!(word(d.heard(DeviceAsk::Open, MicrophoneLevel, 3, true)).contains("ended"));
        // One question at a time, whichever device it is about.
        assert_eq!(d.heard(DeviceAsk::Ask, MicrophoneLevel, 4, true), None);
        assert!(word(d.heard(DeviceAsk::Ask, CameraTile, 5, true)).contains("false"));
        assert!(word(d.answer(MicrophoneLevel, true)).contains("true"));
        // Stop shows from the yes on; the device opens when the page says.
        assert!(d.used(MicrophoneLevel) && !d.wants(MicrophoneLevel));
        assert!(word(d.heard(DeviceAsk::Open, MicrophoneLevel, 9, true)).contains("ended"));
        assert_eq!(d.heard(DeviceAsk::Open, MicrophoneLevel, 4, true), None);
        assert!(d.wants(MicrophoneLevel));
        assert!(word(d.came(MicrophoneLevel, true)).contains("opened"));
        assert_eq!(d.came(MicrophoneLevel, true), None);
        // Stopped by the person it is closed, and asks again.
        assert!(word(d.stop(MicrophoneLevel)).contains("stopped"));
        assert!(!d.wants(MicrophoneLevel) && d.stop(MicrophoneLevel).is_none());
        assert_eq!(d.heard(DeviceAsk::Close, MicrophoneLevel, 4, true), None);
        assert_eq!(d.heard(DeviceAsk::Ask, MicrophoneLevel, 10, true), None);
        // A late word on an older question changes nothing.
        d.heard(DeviceAsk::Close, MicrophoneLevel, 4, true);
        assert_eq!(d.question(), Some((MicrophoneLevel, 10)));
        d.heard(DeviceAsk::Close, MicrophoneLevel, 10, true);
        assert_eq!(d.question(), None);
        assert_eq!(d.answer(MicrophoneLevel, true), None);
    }
    #[test]
    fn a_device_that_does_not_open_or_goes_ends() {
        let mut d = Devices::default();
        for open in [false, true] {
            d.heard(DeviceAsk::Ask, MicrophoneLevel, 1, true);
            d.answer(MicrophoneLevel, true);
            d.heard(DeviceAsk::Open, MicrophoneLevel, 1, true);
            if open {
                d.came(MicrophoneLevel, true);
            }
            assert!(word(d.came(MicrophoneLevel, false)).contains("ended"));
            assert!(!d.used(MicrophoneLevel));
        }
        d.heard(DeviceAsk::Ask, CameraTile, 2, true);
        d.reset();
        assert_eq!(d.question(), None);
    }
    #[test]
    fn the_calls_camera_going_off_takes_the_activitys() {
        let mut d = Devices::default();
        assert_eq!(d.call_camera(false), None);
        // Off all along, it says nothing of the activity's own.
        d.heard(DeviceAsk::Ask, CameraTile, 1, true);
        assert_eq!(d.call_camera(false), None);
        assert!(d.question().is_some());
        assert_eq!(d.call_camera(true), None);
        assert!(word(d.call_camera(false)).contains("camera-off"));
        assert_eq!(d.question(), None);
        d.call_camera(true);
        assert_eq!(d.call_camera(false), None);
    }
}
