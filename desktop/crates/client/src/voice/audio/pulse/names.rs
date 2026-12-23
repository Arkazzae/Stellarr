//! Which of a sound server's devices a person is offered, and what each is
//! called: the server's own description, as a browser on the same computer
//! shows it.
use super::super::plugged::{Known, Listing, MOST, NAME, by_label, tell_apart};

/// A sink or a source, as the server tells of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Node {
    /// The name the server knows it by, over restarts too.
    pub name: String,
    pub description: String,
    pub index: u32,
    /// The sink a source is only the monitor of.
    pub monitor: Option<u32>,
    /// It has sockets, and the system knows every one of them to be empty.
    pub unplugged: bool,
}
/// Everything the server has: sources and sinks, and its own choice of each.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Survey {
    pub nodes: [Vec<Node>; 2],
    pub defaults: [Option<String>; 2],
}

/// Which server it is and its version, for the log. No more is read of what
/// it says of itself.
pub fn called(name: &str, version: &str) -> String {
    let (server, version) = match name.split_once("on PipeWire ") {
        Some((_, version)) => ("PipeWire", version),
        None => ("PulseAudio", version),
    };
    let digits = version
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .take(12);
    format!("{server} {}", digits.collect::<String>())
}

/// What both servers put in place of a speaker where there is none.
const NOWHERE: &str = "auto_null";

impl Survey {
    pub fn find(&self, input: bool, name: &str) -> Option<&Node> {
        let nodes = &self.nodes[usize::from(!input)];
        nodes.iter().find(|n| n.name == name)
    }
    /// Whether the system's own microphone is one. Without any, a server
    /// gives what the speakers play instead, and a call would send that. A
    /// monitor of another sink is somebody's own doing and is let through.
    pub fn has_microphone(&self) -> bool {
        let [sources, sinks] = &self.nodes;
        let named = |nodes: &[Node], name: &Option<String>| {
            let found = nodes.iter().find(|n| Some(&n.name) == name.as_ref());
            found.map(|n| (n.index, n.monitor))
        };
        let own = named(sinks, &self.defaults[1]).map(|(index, _)| index);
        sources.iter().any(|n| n.monitor.is_none())
            || named(sources, &self.defaults[0]).is_some_and(|(_, of)| of.is_some() && of != own)
    }
    /// The devices a person may choose. One whose sockets are empty stays
    /// known, and is offered only while it is in use, as the system's own is.
    pub fn listing(self) -> Listing {
        let mut listing = Listing {
            known: Known {
                server: true,
                ..Known::default()
            },
            ..Listing::default()
        };
        for (kind, (mut nodes, default)) in self.nodes.into_iter().zip(self.defaults).enumerate() {
            nodes.retain(|n| {
                n.monitor.is_none()
                    && n.name != NOWHERE
                    && !n.name.is_empty()
                    && n.name.len() < NAME
                    && !n.name.chars().any(char::is_control)
            });
            nodes.truncate(MOST);
            let is_default = |name: &str| default.as_deref() == Some(name);
            let away = |n: &Node| n.unplugged && !is_default(&n.name);
            let mut labels: Vec<(String, String)> = Vec::new();
            // Those offered are numbered first, so none of them is "(2)" for
            // a namesake nobody sees.
            for offered in [true, false] {
                let some = nodes.iter().filter(|n| away(n) != offered);
                let mut some: Vec<_> = some.map(|n| (n.name.clone(), label(n))).collect();
                some.sort_by_cached_key(by_label);
                labels.append(&mut some);
            }
            tell_apart(&mut labels);
            labels.sort_by_cached_key(by_label);
            let known = &mut listing.known;
            known.unplugged[kind] = nodes
                .iter()
                .filter(|n| away(n))
                .map(|n| n.name.clone())
                .collect();
            listing.names[kind] = labels.iter().map(|(name, _)| name.clone()).collect();
            listing.defaults[kind] = default.filter(|d| nodes.iter().any(|n| n.name == *d));
            known.labels[kind] = labels.into_iter().collect();
        }
        listing
    }
}
fn label(node: &Node) -> String {
    let said: String = node
        .description
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    match said.trim() {
        "" => node.name.clone(),
        said => said.chars().take(NAME / 4).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(index: u32, name: &str, description: &str) -> Node {
        Node {
            name: name.into(),
            description: description.into(),
            index,
            ..Node::default()
        }
    }
    fn unplugged(node: Node) -> Node {
        Node {
            unplugged: true,
            ..node
        }
    }
    fn monitor(of: &Node) -> Node {
        Node {
            monitor: Some(of.index),
            ..node(
                of.index + 100,
                &format!("{}.monitor", of.name),
                &format!("Monitor of {}", of.description),
            )
        }
    }
    fn shown(listing: &Listing, kind: usize) -> Vec<(&str, &str)> {
        let label = |name: &str| listing.known.labels[kind].get(name).unwrap().as_str();
        let names = listing.names[kind].iter();
        names.map(|n| (label(n), n.as_str())).collect()
    }

    /// The PC the raw names were reported from: its sound card, a graphics
    /// card with one screen of two, and a headset.
    fn pc() -> Survey {
        let analog = node(
            1,
            "alsa_output.pci-0000_0c_00.4.analog-stereo",
            "Family 17h/19h HD Audio Controller Analog Stereo",
        );
        let screen = node(
            2,
            "alsa_output.pci-0000_0a_00.1.hdmi-stereo",
            "Navi 21 HDMI/DP Audio Controller Digital Stereo (HDMI)",
        );
        let dark = unplugged(node(
            3,
            "alsa_output.pci-0000_0a_00.1.hdmi-stereo-extra1",
            "Navi 21 HDMI/DP Audio Controller Digital Stereo (HDMI 2)",
        ));
        let headset = node(
            4,
            "alsa_output.usb-HP_HyperX.stereo",
            "Słuchawki USB HyperX",
        );
        let sinks = vec![headset, dark, screen, analog];
        let mut sources: Vec<_> = sinks.iter().map(monitor).collect();
        sources.push(node(
            9,
            "alsa_input.usb-HP_HyperX.mono",
            "Słuchawki USB HyperX Mono",
        ));
        sources.push(unplugged(node(
            8,
            "alsa_input.pci-0000_0c_00.4.analog-stereo",
            "Family 17h/19h HD Audio Controller Analog Stereo",
        )));
        Survey {
            nodes: [sources, sinks],
            defaults: [
                Some("alsa_input.usb-HP_HyperX.mono".into()),
                Some("alsa_output.pci-0000_0c_00.4.analog-stereo".into()),
            ],
        }
    }

    #[test]
    fn devices_are_called_what_the_server_calls_them_and_monitors_are_none() {
        let listing = pc().listing();
        assert_eq!(
            shown(&listing, 1),
            [
                (
                    "Family 17h/19h HD Audio Controller Analog Stereo",
                    "alsa_output.pci-0000_0c_00.4.analog-stereo"
                ),
                (
                    "Navi 21 HDMI/DP Audio Controller Digital Stereo (HDMI 2)",
                    "alsa_output.pci-0000_0a_00.1.hdmi-stereo-extra1"
                ),
                (
                    "Navi 21 HDMI/DP Audio Controller Digital Stereo (HDMI)",
                    "alsa_output.pci-0000_0a_00.1.hdmi-stereo"
                ),
                ("Słuchawki USB HyperX", "alsa_output.usb-HP_HyperX.stereo"),
            ]
        );
        let microphones: Vec<_> = shown(&listing, 0).iter().map(|(label, _)| *label).collect();
        assert_eq!(
            microphones,
            [
                "Family 17h/19h HD Audio Controller Analog Stereo",
                "Słuchawki USB HyperX Mono"
            ]
        );
        // What nothing is plugged into is known, and marked.
        assert_eq!(
            listing.known.unplugged,
            [
                ["alsa_input.pci-0000_0c_00.4.analog-stereo"],
                ["alsa_output.pci-0000_0a_00.1.hdmi-stereo-extra1"]
            ]
        );
        assert_eq!(listing.defaults, pc().defaults);
    }

    #[test]
    fn the_systems_own_device_is_offered_with_empty_sockets_too() {
        let mut pc = pc();
        pc.defaults[1] = Some("alsa_output.pci-0000_0a_00.1.hdmi-stereo-extra1".into());
        assert!(pc.listing().known.unplugged[1].is_empty());
    }

    #[test]
    fn namesakes_are_numbered_and_the_one_offered_keeps_the_name() {
        let survey = Survey {
            nodes: [
                vec![],
                vec![
                    unplugged(node(1, "a", "HDMI")),
                    node(2, "c", "USB Audio Device"),
                    node(3, "b", "USB Audio Device"),
                    node(4, "d", "HDMI"),
                    node(5, "e", "USB Audio Device (2)"),
                    node(6, "f", " \n"),
                    node(7, NOWHERE, "Dummy Output"),
                ],
            ],
            // A server without a device names the monitor or the dummy.
            defaults: [Some("auto_null.monitor".into()), Some(NOWHERE.into())],
        };
        let listing = survey.listing();
        assert_eq!(
            shown(&listing, 1),
            [
                ("f", "f"),
                ("HDMI", "d"),
                ("HDMI (2)", "a"),
                ("USB Audio Device", "b"),
                ("USB Audio Device (2)", "c"),
                ("USB Audio Device (2) (2)", "e"),
            ]
        );
        assert_eq!(listing.defaults, [None, None]);
    }

    #[test]
    fn what_the_speakers_play_is_no_microphone() {
        let speakers = node(1, "speakers", "Speakers");
        let studio = node(2, "studio", "Studio");
        let mut survey = Survey {
            nodes: [
                vec![monitor(&speakers), monitor(&studio)],
                vec![speakers, studio],
            ],
            defaults: [Some("speakers.monitor".into()), Some("speakers".into())],
        };
        assert!(!survey.has_microphone());
        // Somebody made another sink's monitor the system's microphone.
        survey.defaults[0] = Some("studio.monitor".into());
        assert!(survey.has_microphone());
        survey.defaults[0] = None;
        assert!(!survey.has_microphone());
        survey.nodes[0].push(node(3, "mic", "Microphone"));
        assert!(survey.has_microphone());
    }

    #[test]
    fn a_server_is_called_by_its_kind_and_version_alone() {
        assert_eq!(
            called("PulseAudio (on PipeWire 1.2.7)", "15.0.0"),
            "PipeWire 1.2.7"
        );
        assert_eq!(called("pulseaudio", "17.0-43-gplanted"), "PulseAudio 17.0");
        assert_eq!(called("planted", "planted"), "PulseAudio ");
    }

    #[test]
    fn a_choice_kept_under_an_alsa_name_is_no_device_of_the_server() {
        for name in ["default", "pipewire", "front:CARD=Generic,DEV=0"] {
            assert!(pc().find(false, name).is_none(), "{name}");
        }
        assert!(
            pc().find(false, "alsa_output.usb-HP_HyperX.stereo")
                .is_some()
        );
        assert!(
            pc().find(true, "alsa_output.usb-HP_HyperX.stereo")
                .is_none()
        );
    }
}
