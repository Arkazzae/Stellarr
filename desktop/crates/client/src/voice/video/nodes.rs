//! The cameras of a Linux computer: which of its video devices give
//! pictures, what each is called, and a name for it that lasts. All of it is
//! read from what the kernel and udev have written down. No device is opened
//! for it, as that wakes a camera that sleeps.
use std::{collections::HashMap, fs, path::Path};

/// The most cameras taken from the system.
const MOST: usize = 64;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(in crate::voice) struct Node {
    /// What it is opened by, `/dev/videoN`. The number can be another's after
    /// a restart.
    pub path: String,
    /// udev's names for it that no other device shares, best first: by its
    /// make and serial number, wherever it is plugged in, then by its socket.
    pub links: Vec<String>,
    /// What the system calls it.
    pub label: String,
}
impl Node {
    /// The name a choice of it is kept by.
    pub fn name(&self) -> &str {
        self.links.first().unwrap_or(&self.path)
    }
    /// Everything it goes by, that name first.
    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.links.iter().chain([&self.path])
    }
}

/// The cameras plugged in, by number.
pub(in crate::voice) fn all() -> Vec<Node> {
    read(
        Path::new("/sys/class/video4linux"),
        Path::new("/run/udev/data"),
    )
}
/// What the camera of this name is opened by now, if it is plugged in.
pub(super) fn path(name: &str) -> Option<String> {
    let mut nodes = all().into_iter();
    let node = nodes.find(|node| node.names().any(|n| n == name))?;
    Some(node.path)
}

fn read(class: &Path, told: &Path) -> Vec<Node> {
    let mut numbers: Vec<u32> = (fs::read_dir(class).into_iter().flatten().flatten())
        .filter_map(|e| e.file_name().to_str()?.strip_prefix("video")?.parse().ok())
        .collect();
    numbers.sort_unstable();
    let mut nodes = Vec::new();
    // Two of the same camera without serial numbers claim one name.
    let mut claims: HashMap<String, usize> = HashMap::new();
    for number in numbers {
        let device = class.join(format!("video{number}"));
        // udev keeps what it learnt of a device under the device's number.
        let udev = text(&device.join("dev"))
            .and_then(|dev| text(&told.join(format!("c{dev}"))))
            .unwrap_or_default();
        let mut links: Vec<String> = udev
            .lines()
            .filter_map(|line| line.strip_prefix("S:"))
            .filter(|link| link.starts_with("v4l/by-"))
            .map(|link| format!("/dev/{link}"))
            .collect();
        // "by-id" stands before "by-path".
        links.sort();
        for link in &links {
            *claims.entry(link.clone()).or_default() += 1;
        }
        if gives_pictures(&device, &udev) {
            let path = format!("/dev/video{number}");
            let label = text(&device.join("name")).map(|name| called(&name).to_owned());
            nodes.push(Node {
                label: label.filter(|l| !l.is_empty()).unwrap_or(path.clone()),
                path,
                links,
            });
        }
    }
    nodes.truncate(MOST);
    for node in &mut nodes {
        node.links.retain(|link| claims[link] == 1);
    }
    nodes
}
fn text(file: &Path) -> Option<String> {
    let bytes = fs::read(file).ok()?;
    Some(String::from_utf8_lossy(&bytes).trim().to_owned())
}

/// Whether a camera's pictures come out of the device. A webcam has a second
/// one for what is said about its pictures, and outputs and codecs have
/// theirs, some of which take pictures in and give them back; browsers leave
/// out the same ones.
fn gives_pictures(device: &Path, udev: &str) -> bool {
    // A virtual camera has no hardware behind it. Whether it says that it
    // gives pictures depends on whether something feeds it just then.
    if !device.join("device").exists() {
        return true;
    }
    // udev asked the device itself as it was plugged in.
    let can = (udev.lines()).find_map(|line| line.strip_prefix("E:ID_V4L_CAPABILITIES="));
    match can {
        Some(can) => can.contains(":capture:") && !can.contains(":video_output:"),
        // Without udev: a webcam's first device is the one for pictures.
        None => text(&device.join("index")).is_none_or(|index| index == "0"),
    }
}

/// A webcam's name is its product's and its function's, which are often one,
/// the second cut short: "Integrated Camera: Integrated C".
fn called(name: &str) -> &str {
    let name = name.trim_end_matches([':', ' ', char::REPLACEMENT_CHARACTER]);
    match name.split_once(": ") {
        Some((product, function)) if product.starts_with(function) => product,
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A made-up computer's `/sys/class/video4linux` and udev's notes.
    struct Computer(PathBuf);
    impl Drop for Computer {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    impl Computer {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("cameras-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(root.join("class")).unwrap();
            fs::create_dir_all(root.join("udev")).unwrap();
            Self(root)
        }
        fn device(&self, number: u32) -> PathBuf {
            self.0.join(format!("class/video{number}"))
        }
        /// Plugs in a device, the `index`th of its hardware.
        fn plug(&self, number: u32, index: u32, name: &str) {
            let device = self.device(number);
            fs::create_dir_all(device.join("device")).unwrap();
            fs::write(device.join("name"), format!("{name}\n")).unwrap();
            fs::write(device.join("index"), format!("{index}\n")).unwrap();
            fs::write(device.join("dev"), format!("81:{number}\n")).unwrap();
        }
        /// What udev notes of it.
        fn note(&self, number: u32, can: &str, links: &[&str]) {
            let mut note = String::from("I:123456\nE:ID_V4L_VERSION=2\n");
            for link in links {
                note += &format!("S:v4l/{link}\n");
            }
            note += &format!("E:ID_V4L_CAPABILITIES={can}\nG:uaccess\n");
            fs::write(self.0.join(format!("udev/c81:{number}")), note).unwrap();
        }
        fn cameras(&self) -> Vec<Node> {
            read(&self.0.join("class"), &self.0.join("udev"))
        }
        fn shown(&self) -> Vec<(String, String)> {
            let cameras = self.cameras().into_iter();
            cameras.map(|n| (n.path, n.label)).collect()
        }
    }
    fn shown(all: &[(&str, &str)]) -> Vec<(String, String)> {
        let own = |(path, label): &(&str, &str)| (path.to_string(), label.to_string());
        all.iter().map(own).collect()
    }

    #[test]
    fn only_devices_that_give_pictures_are_cameras() {
        let pc = Computer::new();
        pc.plug(0, 0, "Integrated Camera: Integrated C");
        pc.note(0, ":capture:", &[]);
        // The same webcam's second device, and its infrared lens.
        pc.plug(1, 1, "Integrated Camera: Integrated C");
        pc.note(1, ":", &[]);
        pc.plug(2, 0, "Integrated Camera: Infrared");
        pc.note(2, ":capture:", &[]);
        // A decoder, an older one that says it does both, and an output.
        pc.plug(10, 0, "codec-decode");
        pc.note(10, ":", &[]);
        pc.plug(11, 0, "codec-encode");
        pc.note(11, ":capture:video_output:", &[]);
        pc.plug(12, 0, "tv-out");
        pc.note(12, ":video_output:", &[]);
        // What a program feeds gave no pictures while udev looked.
        pc.plug(20, 0, "Studio Virtual Camera");
        fs::remove_dir(pc.device(20).join("device")).unwrap();
        pc.note(20, ":video_output:", &[]);
        // Not a video device at all.
        fs::create_dir_all(pc.0.join("class/vbi0")).unwrap();
        fs::create_dir_all(pc.0.join("class/v4l-subdev0")).unwrap();
        assert_eq!(
            pc.shown(),
            shown(&[
                ("/dev/video0", "Integrated Camera"),
                ("/dev/video2", "Integrated Camera: Infrared"),
                ("/dev/video20", "Studio Virtual Camera"),
            ])
        );
    }

    #[test]
    fn without_udev_the_first_device_of_each_is_its_camera() {
        let pc = Computer::new();
        for (number, index) in [(9, 1), (8, 0), (10, 0)] {
            pc.plug(number, index, "Desk Cam");
        }
        // One the kernel says nothing about reads as its number.
        fs::remove_file(pc.device(10).join("name")).unwrap();
        assert_eq!(
            pc.shown(),
            shown(&[
                ("/dev/video8", "Desk Cam"),
                ("/dev/video10", "/dev/video10")
            ])
        );
        assert!(pc.cameras().iter().all(|n| n.name() == n.path));
        assert!(read(Path::new("/nowhere"), Path::new("/nowhere")).is_empty());
    }

    #[test]
    fn a_camera_keeps_its_name_where_its_number_changes() {
        const ID: &str = "by-id/usb-Acme_Desk_Cam_1234-video-index0";
        const SOCKET: &str = "by-path/pci-0000:00:14.0-usb-0:5:1.0-video-index0";
        let pc = Computer::new();
        pc.plug(0, 0, "Desk Cam");
        pc.note(0, ":capture:", &[SOCKET, ID]);
        let name = pc.cameras()[0].name().to_owned();
        assert_eq!(name, format!("/dev/v4l/{ID}"));
        // After a restart another took its number, and it sits elsewhere.
        pc.plug(0, 0, "Lid Cam");
        pc.note(0, ":capture:", &["by-path/pci-0000:00:15.0-video-index0"]);
        pc.plug(4, 0, "Desk Cam");
        pc.note(4, ":capture:", &[ID, "by-path/elsewhere-video-index0"]);
        let cameras = pc.cameras();
        let named = cameras.iter().find(|n| n.names().any(|n| *n == name));
        assert_eq!(named.unwrap().path, "/dev/video4");
        assert!(cameras[0].name().contains("by-path"));
    }

    #[test]
    fn two_of_the_same_camera_are_told_apart_by_their_sockets() {
        const ID: &str = "by-id/usb-Acme_Desk_Cam-video-index0";
        let pc = Computer::new();
        for (number, socket) in [(0, "by-path/one-video"), (2, "by-path/two-video")] {
            pc.plug(number, 0, "Desk Cam");
            pc.note(number, ":capture:", &[ID, socket]);
        }
        let cameras = pc.cameras();
        let names: Vec<&str> = cameras.iter().map(Node::name).collect();
        assert_eq!(
            names,
            ["/dev/v4l/by-path/one-video", "/dev/v4l/by-path/two-video"]
        );
        // Alone again it goes by the better name, and by the other still.
        fs::remove_dir_all(pc.device(2)).unwrap();
        let cameras = pc.cameras();
        assert_eq!(cameras[0].name(), format!("/dev/v4l/{ID}"));
        assert!(cameras[0].names().any(|n| n == names[0]));
    }

    #[test]
    fn a_name_said_twice_is_read_once() {
        for (said, read) in [
            ("Desk Cam: Desk Cam", "Desk Cam"),
            ("USB2.0 HD UVC WebCam: USB2.0 HD", "USB2.0 HD UVC WebCam"),
            ("Lid Camera: Infrared Camera", "Lid Camera: Infrared Camera"),
            (
                "A Name As Long As It May Be 12:",
                "A Name As Long As It May Be 12",
            ),
            ("Desk Cam", "Desk Cam"),
        ] {
            assert_eq!(called(said), read);
        }
    }
}
