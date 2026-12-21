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
    "63-translation-orbit" "400",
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

#[cfg(test)]
mod tests {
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
