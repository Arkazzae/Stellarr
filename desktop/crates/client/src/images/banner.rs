//! Same public identity artwork and salted ID selection as design/identity.ts.
const SCENES: [&[u8]; 14] = [
    include_bytes!("banners/01-orbit-lounge.webp"),
    include_bytes!("banners/02-lava-valley.webp"),
    include_bytes!("banners/03-coral-reef.webp"),
    include_bytes!("banners/04-moonlit-forest.webp"),
    include_bytes!("banners/05-greenhouse.webp"),
    include_bytes!("banners/06-sky-island.webp"),
    include_bytes!("banners/07-sunset-dunes.webp"),
    include_bytes!("banners/08-space-arcade.webp"),
    include_bytes!("banners/09-ice-shelf.webp"),
    include_bytes!("banners/10-reading-nook.webp"),
    include_bytes!("banners/11-deep-sea.webp"),
    include_bytes!("banners/12-bamboo-grove.webp"),
    include_bytes!("banners/13-observatory.webp"),
    include_bytes!("banners/14-lily-pond.webp"),
];

/// One account's default scene, decoded once at its full size so it can be
/// cropped to whatever size it is shown at.
pub struct Scene(image::DynamicImage);
pub fn default_scene(id: &str) -> Option<Scene> {
    let mut h = "banner:"
        .encode_utf16()
        .chain(id.encode_utf16())
        .fold(0x811c9dc5u32, |h, c| {
            (h ^ u32::from(c)).wrapping_mul(0x01000193)
        });
    h = (h ^ (h >> 16)).wrapping_mul(0x85ebca6b);
    h = (h ^ (h >> 13)).wrapping_mul(0xc2b2ae35);
    let bytes = SCENES[(h ^ (h >> 16)) as usize % SCENES.len()];
    image::load_from_memory_with_format(bytes, image::ImageFormat::WebP)
        .ok()
        .map(Scene)
}
impl Scene {
    /// RGBA pixels filling `w` × `h`, centred and cropped like the web's
    /// `object-fit: cover`.
    pub fn fill(&self, w: u32, h: u32) -> Option<Vec<u8>> {
        if w == 0 || h == 0 || w > 2048 || h > 2048 {
            return None;
        }
        Some(
            self.0
                .resize_to_fill(w, h, image::imageops::FilterType::Triangle)
                .into_rgba8()
                .into_raw(),
        )
    }
}
pub fn default_banner(id: &str) -> Option<Vec<u8>> {
    let mut pixels = default_scene(id)?
        .0
        .resize_to_fill(320, 88, image::imageops::FilterType::Triangle)
        .into_rgba8();
    for y in 0..14 {
        for x in 0..14 {
            if (14 - x) * (14 - x) + (14 - y) * (14 - y) > 196 {
                for col in [x, 319 - x] {
                    pixels.get_pixel_mut(col, y)[3] = 0;
                }
            }
        }
    }
    Some(pixels.into_raw())
}

#[test]
fn banner_pixels_and_corner_mask() {
    let pixels = default_banner("example").unwrap();
    assert_eq!(pixels.len(), 320 * 88 * 4);
    assert_eq!(pixels[3], 0);
    assert_eq!(pixels[4 * 160 + 3], 255);
}
#[test]
fn a_scene_fills_the_size_it_is_shown_at() {
    let scene = default_scene("example").unwrap();
    let wide = scene.fill(788, 120).unwrap();
    assert_eq!(wide.len(), 788 * 120 * 4);
    // Cropped, never masked: the card rounds its own corners.
    assert_eq!(wide[3], 255);
    assert!(scene.fill(0, 120).is_none() && scene.fill(4096, 120).is_none());
    assert_eq!(
        default_banner("example").unwrap(),
        default_banner("example").unwrap()
    );
}
