//! Account-screen artwork from web/public/mascot, the same files AuthFrame
//! shows. Each image is embedded at build time and decoded on first use, so
//! the first sign-in frame (drawn from the static atlas) never waits for it.

macro_rules! art {
    ($($name:literal $size:literal),* $(,)?) => {
        /// RGBA pixels of a scene (400 wide) or sticker (104 wide) by web name.
        pub fn rgba(name: &str) -> Option<(u32, u32, &'static [u8])> {
            let image = match name {
                $($name => {
                    static IMAGE: std::sync::OnceLock<Option<image::RgbaImage>> =
                        std::sync::OnceLock::new();
                    IMAGE.get_or_init(|| {
                        image::load_from_memory(include_bytes!(concat!(
                            "../../../../web/public/mascot/", $name, "-", $size, ".webp"
                        )))
                        .ok()
                        .map(|image| image.into_rgba8())
                    })
                })*
                _ => return None,
            };
            image
                .as_ref()
                .map(|image| (image.width(), image.height(), image.as_raw().as_slice()))
        }
    };
}

art!(
    "61-launch-mission" "400",
    "64-shared-cinema" "400",
    "65-home-server-workshop" "400",
    "66-cockpit-observation" "400",
    "67-signal-rescue" "400",
    "68-zero-g-game-night" "400",
    "70-launch-party" "400",
    "04-creating-channel" "104",
    "05-invite-friends" "104",
    "25-self-hosting" "104",
    "27-connecting" "104",
    "28-offline" "104",
    "30-release" "104",
    "33-finding-message" "104",
    "38-high-five" "104",
    "41-avatar-online" "104",
);

macro_rules! faces {
    ($($name:literal),* $(,)?) => {
        /// The faces an id picks from, in the order of the web's list in
        /// design/identity.ts: their names and their files, 256 px each.
        const FACES: [(&str, &[u8]); 20] = [$((
            $name,
            include_bytes!(concat!(
                "../../../../web/public/identity/avatars/", $name, ".webp"
            )),
        )),*];
    };
}

faces!(
    "01-pixel-cat",
    "02-orbit-fox",
    "03-skip-rabbit",
    "04-honey-bear",
    "05-bao-panda",
    "06-radar-raccoon",
    "07-ember-red-panda",
    "08-koko-koala",
    "09-echo-frog",
    "10-nova-axolotl",
    "11-aster-owl",
    "12-nori-penguin",
    "13-noct-bat",
    "14-ocho-octopus",
    "15-lumi-jellyfish",
    "16-zeta-alien",
    "17-leaf-sprout",
    "18-comet",
    "19-nimbus-cloud",
    "20-draco-dragon",
);

/// The side of a face's file.
pub const FACE: u32 = 256;

/// The name of the face at `index`, which no path of the server's has.
pub fn face_name(index: usize) -> &'static str {
    FACES[index % FACES.len()].0
}

/// The face at `index` as RGBA, [FACE] px square, on nothing.
pub fn face(index: usize) -> Option<Vec<u8>> {
    let file = FACES[index % FACES.len()].1;
    let image = image::load_from_memory_with_format(file, image::ImageFormat::WebP).ok()?;
    (image.width() == FACE && image.height() == FACE).then(|| image.into_rgba8().into_raw())
}

/// The app's mark for title bars and window switchers, from the web's
/// install icon, at a size every desktop takes as it is.
pub fn window_icon() -> Option<(u32, u32, Vec<u8>)> {
    const SIDE: u32 = 64;
    let image = image::load_from_memory_with_format(
        include_bytes!("../../../../web/public/pwa/icon-192.png"),
        image::ImageFormat::Png,
    )
    .ok()?;
    let small = image::imageops::resize(
        &image.into_rgba8(),
        SIDE,
        SIDE,
        image::imageops::FilterType::Triangle,
    );
    Some((SIDE, SIDE, small.into_raw()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_window_icon_is_the_install_icon_at_64() {
        let (w, h, rgba) = super::window_icon().unwrap();
        assert_eq!((w, h, rgba.len()), (64, 64, 64 * 64 * 4));
        assert!(rgba.chunks(4).any(|p| p[3] == 255));
    }

    #[test]
    fn every_face_decodes_and_follows_the_webs_list() {
        let web = include_str!("../../../../web/src/stellarr/design/identity.ts");
        let list = web.split("const AVATARS = [").nth(1).unwrap();
        let names: Vec<_> = list.split(']').next().unwrap().split('"').collect();
        assert_eq!(names.iter().skip(1).step_by(2).count(), 20);
        for (i, name) in names.iter().skip(1).step_by(2).enumerate() {
            assert_eq!(super::face_name(i), *name);
            let face = super::face(i).unwrap();
            assert_eq!(face.len(), 256 * 256 * 4, "{name}");
            // Drawn on the person's colour: clear at the corners, there in
            // the middle.
            assert_eq!(face[3], 0, "{name}");
            assert!(face[4 * (128 * 256 + 128) + 3] > 250, "{name}");
        }
    }

    #[test]
    fn every_account_picture_decodes_at_its_web_size() {
        for name in ["61-launch-mission", "70-launch-party"] {
            assert!(
                matches!(super::rgba(name), Some((400, 600, rgba)) if rgba.len() == 400 * 600 * 4)
            );
        }
        for name in ["27-connecting", "41-avatar-online"] {
            assert!(matches!(super::rgba(name), Some((104, 104, _))));
        }
        assert!(super::rgba("69-late-night-chat").is_none());
    }
}
