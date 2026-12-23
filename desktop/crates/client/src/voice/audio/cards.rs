//! Sound without a sound server: ALSA's own list, which holds every card
//! several times over under names for programs, tidied into one entry for
//! each real device under the name ALSA has for people.
use super::plugged::{Listing, by_label, tell_apart};
use std::collections::HashMap;

/// What a card's device may be opened by, best first. The card's own default
/// can be shared with other programs; `iec958` counts only where a digital
/// output has no other way in. Names of anything else, such as `surround51`
/// or `dmix`, are ways into the same devices, and those without a card, such
/// as `pulse`, are none.
const WAYS: [&str; 6] = ["sysdefault", "hdmi", "front", "iec958", "plughw", "hw"];

pub(super) fn tidied(mut listing: Listing) -> Listing {
    let hints = alsa::device_name::HintIter::new_str(None, "pcm");
    let said: HashMap<String, String> = hints
        .into_iter()
        .flatten()
        .filter_map(|hint| Some((hint.name?, hint.desc?)))
        .collect();
    for kind in 0..2 {
        let names = std::mem::take(&mut listing.names[kind]);
        let devices = devices(names, |name| said.get(name).map(String::as_str));
        listing.names[kind] = devices.iter().map(|(name, _)| name.clone()).collect();
        listing.known.labels[kind] = devices.into_iter().collect();
    }
    listing
}

/// The card a name is for, and how good a way into it the name is.
fn way(name: &str) -> Option<(usize, &str)> {
    let (way, rest) = name.split_once(':')?;
    let rank = WAYS.iter().position(|w| *w == way)?;
    let card = rest
        .split(',')
        .find_map(|part| part.strip_prefix("CARD="))?;
    Some((rank, card))
}

/// Whether two names, none being the system's own, may be ways into one card.
pub(super) fn may_be_one(a: Option<&str>, b: Option<&str>) -> bool {
    fn card(name: Option<&str>) -> Option<&str> {
        Some(way(name?)?.1)
    }
    card(a).zip(card(b)).is_none_or(|(a, b)| a == b)
}

/// The real devices among `names` and what each is called, sorted by that.
/// Of a device's description only the first line is its name, "card, device";
/// the second says what the way in is for.
fn devices<'a>(
    names: Vec<String>,
    said: impl Fn(&str) -> Option<&'a str>,
) -> Vec<(String, String)> {
    let mut found: Vec<(usize, String, String, String)> = Vec::new();
    for name in names {
        let Some((rank, card)) = way(&name) else {
            continue;
        };
        let card = card.to_owned();
        let line = said(&name).and_then(|text| text.lines().next());
        let line = line.map(str::trim).filter(|line| !line.is_empty());
        let label = line.unwrap_or(&card).to_owned();
        match found.iter_mut().find(|f| f.1 == card && f.2 == label) {
            Some(same) if same.0 <= rank => {}
            Some(same) => (same.0, same.3) = (rank, name),
            None => found.push((rank, card, label, name)),
        }
    }
    // A card's default may be described by the card alone, beside the device
    // that it is.
    let whole = |card: &str, label: &str| {
        let part = format!("{label}, ");
        found.iter().any(|f| f.1 == card && f.2.starts_with(&part))
    };
    let mut devices: Vec<(String, String)> = found
        .iter()
        .filter(|(_, card, label, _)| !whole(card, label))
        .map(|(_, _, label, name)| (name.clone(), label.clone()))
        .collect();
    devices.sort_by_cached_key(by_label);
    tell_apart(&mut devices);
    devices
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `aplay -L` says on a PC with a sound card, a graphics card and
    /// two of the same headset.
    const PC: &[(&str, &str)] = &[
        ("default", "Default ALSA Output"),
        ("pulse", "PulseAudio Sound Server"),
        ("pipewire", "PipeWire Sound Server"),
        (
            "sysdefault:CARD=Generic",
            "HD-Audio Generic, ALC897 Analog\nDefault Audio Device",
        ),
        (
            "front:CARD=Generic,DEV=0",
            "HD-Audio Generic, ALC897 Analog\nFront output / input",
        ),
        (
            "surround40:CARD=Generic,DEV=0",
            "HD-Audio Generic, ALC897 Analog\n4.0 Surround output",
        ),
        (
            "surround51:CARD=Generic,DEV=0",
            "HD-Audio Generic, ALC897 Analog\n5.1 Surround output",
        ),
        (
            "iec958:CARD=Generic,DEV=0",
            "HD-Audio Generic, ALC897 Digital\nIEC958 Digital Audio Output",
        ),
        (
            "dmix:CARD=Generic,DEV=0",
            "HD-Audio Generic, ALC897 Analog\nDirect sample mixing device",
        ),
        (
            "plughw:CARD=Generic,DEV=0",
            "HD-Audio Generic, ALC897 Analog\nHardware device",
        ),
        (
            "sysdefault:CARD=NVidia",
            "HDA NVidia, HDMI 0\nDefault Audio Device",
        ),
        (
            "hdmi:CARD=NVidia,DEV=0",
            "HDA NVidia, HDMI 0\nHDMI Audio Output",
        ),
        (
            "hdmi:CARD=NVidia,DEV=1",
            "HDA NVidia, HDMI 1\nHDMI Audio Output",
        ),
        (
            "sysdefault:CARD=Headset",
            "USB Headset\nDefault Audio Device",
        ),
        (
            "front:CARD=Headset,DEV=0",
            "USB Headset, USB Audio\nFront output / input",
        ),
        (
            "iec958:CARD=Headset,DEV=0",
            "USB Headset, USB Audio\nIEC958 Digital Audio Output",
        ),
        (
            "front:CARD=Headset_1,DEV=0",
            "USB Headset, USB Audio\nFront output / input",
        ),
    ];

    #[test]
    fn one_entry_stands_for_each_real_device_under_its_human_name() {
        let names = PC.iter().map(|(name, _)| name.to_string()).collect();
        let said = |name: &str| PC.iter().find(|p| p.0 == name).map(|p| p.1);
        let found = devices(names, said);
        let read: Vec<_> = found
            .iter()
            .map(|(n, l)| (l.as_str(), n.as_str()))
            .collect();
        assert_eq!(
            read,
            [
                ("HD-Audio Generic, ALC897 Analog", "sysdefault:CARD=Generic"),
                (
                    "HD-Audio Generic, ALC897 Digital",
                    "iec958:CARD=Generic,DEV=0"
                ),
                ("HDA NVidia, HDMI 0", "sysdefault:CARD=NVidia"),
                ("HDA NVidia, HDMI 1", "hdmi:CARD=NVidia,DEV=1"),
                ("USB Headset, USB Audio", "front:CARD=Headset,DEV=0"),
                ("USB Headset, USB Audio (2)", "front:CARD=Headset_1,DEV=0"),
            ]
        );
    }

    #[test]
    fn a_cards_ways_in_are_taken_for_one_and_the_systems_for_any() {
        let (front, plug) = ("front:CARD=Headset,DEV=0", "plughw:CARD=Headset,DEV=0");
        assert!(may_be_one(Some(front), Some(plug)));
        assert!(may_be_one(Some(front), None) && may_be_one(None, None));
        assert!(may_be_one(Some("pulse"), Some(front)));
        assert!(!may_be_one(Some(front), Some("front:CARD=Headset_1,DEV=0")));
    }

    #[test]
    fn a_card_alsa_says_nothing_about_goes_by_its_own_name() {
        let names = ["hw:CARD=Loopback,DEV=0", "sysdefault:CARD=Loopback", "null"];
        let found = devices(names.map(str::to_owned).to_vec(), |_| None);
        let one = ("sysdefault:CARD=Loopback".into(), "Loopback".into());
        assert_eq!(found, [one]);
    }
}
