//! The microphones and speakers plugged in, and what a person reads for
//! each. Windows and macOS name a device as they show it themselves. On
//! Linux ALSA's list is tidied into real devices.
use std::collections::BTreeMap;

/// The most devices of a kind taken from the system.
const MOST: usize = 128;
/// A device's name is shorter than this.
const NAME: usize = 512;

/// The devices plugged in, microphones then speakers, by the name each is
/// opened by, and the system's own of each.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(in crate::voice) struct Listing {
    pub names: [Vec<String>; 2],
    pub defaults: [Option<String>; 2],
    pub known: Known,
}
/// What Linux knows of its devices beyond that.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(in crate::voice) struct Known {
    /// What a device is shown as, where that is not its name.
    pub labels: [BTreeMap<String, String>; 2],
}

/// Lists the devices, or none when the system cannot say just now, which is
/// not the same as having none.
pub(in crate::voice) fn plugged() -> Option<Listing> {
    use cpal::traits::{DeviceTrait, HostTrait};
    let host = cpal::default_host();
    let name = |device: Option<cpal::Device>| device.and_then(|d| d.name().ok());
    let listing = Listing {
        names: [
            names(host.input_devices().ok()?),
            names(host.output_devices().ok()?),
        ],
        defaults: [
            name(host.default_input_device()),
            name(host.default_output_device()),
        ],
        known: Known::default(),
    };
    #[cfg(target_os = "linux")]
    let listing = super::cards::tidied(listing);
    Some(listing)
}

/// The names of `devices` as CPAL gives them.
fn names(devices: impl Iterator<Item = cpal::Device>) -> Vec<String> {
    use cpal::traits::DeviceTrait;
    let mut names: Vec<String> = devices.filter_map(|d| d.name().ok()).take(MOST).collect();
    tidy(&mut names);
    names
}
pub(in crate::voice) fn tidy(names: &mut Vec<String>) {
    names.retain(|n| !n.is_empty() && n.len() < NAME);
    names.sort();
    names.dedup();
}

/// Where a name and its label stand in a list: as they read, and in the same
/// order every time.
#[cfg(target_os = "linux")]
pub(super) fn by_label((name, label): &(String, String)) -> (String, String) {
    (label.to_lowercase(), name.clone())
}
/// Numbers the namesakes in a list, as Windows does with two of the same
/// headset: the first keeps its name, the next is its "(2)".
#[cfg(target_os = "linux")]
pub(super) fn tell_apart(labels: &mut [(String, String)]) {
    let mut taken = std::collections::BTreeSet::new();
    for (_, label) in labels {
        let mut next = label.clone();
        let mut number = 2;
        while !taken.insert(next.to_lowercase()) {
            next = format!("{label} ({number})");
            number += 1;
        }
        *label = next;
    }
}
