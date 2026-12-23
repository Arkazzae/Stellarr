//! The cameras plugged in, and the name a choice of one is kept by. Two equal
//! cameras share what the system calls them, and few have a serial number of
//! their own, so only where each is plugged in tells them apart. But a camera
//! is also moved from one socket to another. A choice therefore says both:
//! what the camera is, and where.

/// The most cameras taken from the system.
const MOST: usize = 64;
/// Names this long are not kept with the settings.
const NAME: usize = 512;
/// Stands between the two in a choice's name, and in no name of a place.
const AT: char = '|';

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(in crate::voice) struct Plugged {
    /// What it is opened by now, and no other camera.
    pub path: String,
    /// What it is, wherever it is plugged in. Equal cameras share it.
    pub make: String,
    /// The names of its place, best first, none of them another camera's;
    /// what it is opened by is one as well.
    pub places: Vec<String>,
    /// What a person reads.
    pub label: String,
}
impl Plugged {
    /// One the system has a name for, and an id that opens it.
    #[cfg(any(windows, target_os = "macos", test))]
    pub fn known(label: &str, id: &str) -> Self {
        Self {
            path: id.into(),
            make: label.into(),
            places: vec![],
            label: label.into(),
        }
    }
    /// The name a choice of it is kept by.
    pub fn name(&self) -> String {
        let place = self.places.first().unwrap_or(&self.path);
        format!("{}{AT}{place}", self.make)
    }
}

/// The camera a choice stands for: the one of its make in its place, else the
/// first of its make, as one that was moved. Earlier releases kept one name
/// alone, which may be any of a camera's.
pub(in crate::voice) fn chosen<'a>(cameras: &'a [Plugged], name: &str) -> Option<&'a Plugged> {
    let at = |c: &Plugged, place: &str| c.path == place || c.places.iter().any(|p| p == place);
    let known = cameras.iter().find(|c| c.make == name || at(c, name));
    known.or_else(|| {
        let (make, place) = name.rsplit_once(AT)?;
        let equal = || cameras.iter().filter(|c| c.make == make);
        equal().find(|c| at(c, place)).or_else(|| equal().next())
    })
}

/// Where a choice says its camera is, on Windows also what opens it there.
#[cfg(any(windows, test))]
pub(super) fn place(name: &str) -> Option<&str> {
    name.rsplit_once(AT).map(|(_, place)| place)
}

/// The cameras a system listed, without those nothing could be kept of.
pub(super) fn tidy(mut cameras: Vec<Plugged>) -> Vec<Plugged> {
    let mut seen = std::collections::HashSet::new();
    cameras.retain(|c| {
        let name = c.name();
        !c.path.is_empty() && !c.label.is_empty() && name.len() < NAME && seen.insert(name)
    });
    cameras.truncate(MOST);
    cameras
}

/// The cameras in FFmpeg's list of DirectShow's devices: a line with a name
/// and what the device gives, then one with the device's id.
#[cfg(any(windows, test))]
pub(super) fn dshow(text: &str) -> Vec<Plugged> {
    let mut cameras: Vec<Plugged> = Vec::new();
    // Whether the device read last is a camera without its id yet.
    let mut waits = false;
    for line in text.lines().map(str::trim_end) {
        if let Some((_, id)) = line.split_once(" Alternative name \"") {
            if std::mem::take(&mut waits)
                && let Some(camera) = cameras.last_mut()
                && let Some(id) = id.strip_suffix('"')
            {
                *camera = Plugged::known(&camera.label, id);
            }
            continue;
        }
        let Some((name, gives)) = line
            .strip_suffix(')')
            .and_then(|line| line.rsplit_once("\" ("))
        else {
            continue;
        };
        waits = gives.split(", ").any(|kind| kind == "video");
        if waits && let Some((_, name)) = name.split_once('"') {
            cameras.push(Plugged::known(name, name));
        }
    }
    cameras
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_finds_its_camera_among_equal_ones_and_where_it_was_moved() {
        let [one, two, three] = ["1", "2", "3"].map(|id| Plugged::known("Desk Cam", id));
        let other = Plugged::known("Lid Cam", "0");
        let all = [other.clone(), one.clone(), two.clone()];
        for camera in &all {
            assert_eq!(chosen(&all, &camera.name()), Some(camera));
        }
        // Alone in another socket it is the same camera still, and what sits
        // in its old socket is not.
        assert_eq!(
            chosen(&[other.clone(), three.clone()], &two.name()),
            Some(&three)
        );
        let instead = Plugged::known("Other Cam", "2");
        assert_eq!(chosen(&[other, instead], &two.name()), None);
        // Kept by the first releases: one name of whichever kind.
        assert_eq!(chosen(&all, "Desk Cam"), Some(&one));
        assert_eq!(chosen(&all, "2"), Some(&two));
        assert_eq!(chosen(&all, "Cam"), None);
        let odd = [Plugged::known("Cam|1", "4")];
        assert_eq!(chosen(&odd, "Cam|1"), chosen(&odd, "Cam|1|4"));
    }

    #[test]
    fn directshows_equal_cameras_are_told_apart_by_their_ids() {
        let id =
            |n: u8| format!(r"@device_pnp_\\?\usb#vid_1234&pid_5678&mi_00#{n}&0#{{65e8}}\global");
        let text = format!(
            r#"[in#0 @ 000001] "Desk Cam (2nd)" (video)
[in#0 @ 000001]   Alternative name "{}"
[in#0 @ 000001] "Desk Cam (2nd)" (video)
[in#0 @ 000001]   Alternative name "{}"
[in#0 @ 000001] "Capture Card" (audio, video)
[in#0 @ 000001]   Alternative name "@device_sw_{{860B}}\{{A3FC}}"
[in#0 @ 000001] "Broken Cam" (none)
[in#0 @ 000001]   Alternative name "@device_sw_{{860B}}\{{0000}}"
[in#0 @ 000001] "Old Cam" (video)
[in#0 @ 000001] "Microphone (Desk Cam)" (audio)
[in#0 @ 000001]   Alternative name "@device_cm_{{33D9}}\wave_{{4711}}"
Error opening input file dummy.
"#,
            id(7),
            id(8)
        );
        let cameras = tidy(dshow(&text));
        let read: Vec<_> = (cameras.iter())
            .map(|c| (c.label.as_str(), c.path.clone()))
            .collect();
        assert_eq!(
            read,
            [
                ("Desk Cam (2nd)", id(7)),
                ("Desk Cam (2nd)", id(8)),
                ("Capture Card", r"@device_sw_{860B}\{A3FC}".into()),
                ("Old Cam", "Old Cam".into()),
            ]
        );
        assert_eq!(place(&cameras[1].name()), Some(id(8).as_str()));
        assert_eq!(cameras[3].name(), "Old Cam|Old Cam");
        // Two that no id tells apart are one to the app.
        let same = [r#"[x] "Old Cam" (video)"#; 2].join("\r\n");
        assert_eq!(tidy(dshow(&same)).len(), 1);
    }
}
