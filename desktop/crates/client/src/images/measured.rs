//! What is told of a picture about to be uploaded, as the web's `probeMedia`
//! tells it: its size as it is meant to be seen, a blurred stand-in, and a
//! smaller copy for the places that show it small. A file nothing here
//! reads goes out without them.
use super::{gallery, placeholder};
use image::{DynamicImage, ImageFormat, Limits, codecs, imageops::FilterType};
use std::io::Cursor;

/// The smaller copy's longer side, its most bytes, and the most of the
/// original it may take to be worth sending.
const EDGE: u32 = 1280;
const MOST: usize = 1024 * 1024;
const SHARE: f64 = 0.6;
const QUALITY: u8 = 82;
/// The longest side the server records.
const SIDE: u32 = 32_768;
/// A phone's 50 megapixels in three bytes each fit; the limit for pictures
/// that arrive is lower, as anyone may have sent those.
const ROOM: u64 = 256 * 1024 * 1024;

pub(crate) struct Measured {
    pub width: u32,
    pub height: u32,
    pub placeholder: Option<String>,
    /// The smaller copy and its type.
    pub preview: Option<(Vec<u8>, &'static str)>,
}

fn within(image: &DynamicImage, edge: u32, filter: FilterType) -> DynamicImage {
    let (w, h) = (f64::from(image.width()), f64::from(image.height()));
    let scale = (f64::from(edge) / w.max(h)).min(1.);
    let side = |v: f64| ((v * scale).round() as u32).max(1);
    image.resize_exact(side(w), side(h), filter)
}

/// A PNG with an animation chunk before its pixels.
fn moving_png(data: &[u8]) -> bool {
    let mut at = 8;
    while let Some(&[a, b, c, d, ref kind @ ..]) = data.get(at..at + 8) {
        match kind {
            b"acTL" => return true,
            b"IDAT" => return false,
            _ => at += 12 + u32::from_be_bytes([a, b, c, d]) as usize,
        }
    }
    true
}
/// Whether the picture is animated. Any GIF counts as that, as on the web.
pub(super) fn moves(data: &[u8], format: ImageFormat) -> bool {
    match format {
        ImageFormat::Gif => true,
        ImageFormat::Png => moving_png(data),
        ImageFormat::WebP => codecs::webp::WebPDecoder::new(Cursor::new(data))
            .is_ok_and(|decoder| decoder.has_animation()),
        _ => false,
    }
}

pub(crate) fn jpeg(image: DynamicImage) -> Option<Vec<u8>> {
    let mut out = vec![];
    codecs::jpeg::JpegEncoder::new_with_quality(&mut out, QUALITY)
        .encode_image(&image.into_rgb8())
        .ok()?;
    Some(out)
}

/// The smaller copy as a file, if it saves enough of the original's `size`.
fn worth_sending(
    small: DynamicImage,
    format: ImageFormat,
    size: usize,
) -> Option<(Vec<u8>, &'static str)> {
    let (copy, kind) = if format == ImageFormat::Jpeg {
        (jpeg(small)?, "image/jpeg")
    } else {
        // The encoder here keeps every pixel, so this pays only where the
        // shrinking saves enough by itself. A picture that may be
        // see-through never becomes a JPEG.
        let small = small.into_rgba8();
        let mut out = vec![];
        codecs::webp::WebPEncoder::new_lossless(&mut out)
            .encode(
                small.as_raw(),
                small.width(),
                small.height(),
                image::ExtendedColorType::Rgba8,
            )
            .ok()?;
        (out, "image/webp")
    };
    (copy.len() <= MOST && copy.len() as f64 <= size as f64 * SHARE).then_some((copy, kind))
}

/// The stand-in others draw until they have the picture.
pub(crate) fn stand_in(image: &DynamicImage) -> Option<String> {
    let shape = within(image, 32, FilterType::Triangle).into_rgba8();
    placeholder::encode(shape.width(), shape.height(), shape.as_raw())
}

/// What decoding a picture of the person's own may take.
pub(super) fn own() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(SIDE);
    limits.max_image_height = Some(SIDE);
    limits.max_alloc = Some(ROOM);
    limits
}

/// What is known of the picture `data`.
pub(crate) fn measure(data: &[u8]) -> Option<Measured> {
    let format = image::guess_format(data).ok()?;
    let (image, held) = gallery::open(data, format, own())?;
    let (width, height) = if gallery::on_its_side(held) {
        (image.height(), image.width())
    } else {
        (image.width(), image.height())
    };
    let mut small = within(&image, EDGE, FilterType::Triangle);
    drop(image);
    small.apply_orientation(held);
    Some(Measured {
        width,
        height,
        placeholder: stand_in(&small),
        preview: if moves(data, format) {
            None
        } else {
            worth_sending(small, format, data.len())
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageEncoder;

    /// A photo of `w` by `h` px with the way the camera was held.
    fn photo(w: u32, h: u32, held: u8) -> Vec<u8> {
        let mut bytes = vec![];
        let mut encoder = codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 95);
        let mut exif = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
        exif.extend([held, 0, 0, 0, 0, 0, 0, 0]);
        encoder.set_exif_metadata(exif).unwrap();
        let image = image::RgbImage::from_fn(w, h, |x, y| {
            image::Rgb([(x * 255 / w) as u8, (y * 255 / h) as u8, (x ^ y) as u8])
        });
        encoder.encode_image(&image).unwrap();
        bytes
    }

    #[test]
    fn a_photo_is_measured_upright_with_a_smaller_copy() {
        let m = measure(&photo(2000, 1000, 6)).unwrap();
        assert_eq!((m.width, m.height), (1000, 2000));
        let (copy, kind) = m.preview.unwrap();
        assert_eq!(kind, "image/jpeg");
        let copy = image::load_from_memory(&copy).unwrap();
        assert_eq!((copy.width(), copy.height()), (640, 1280));
        let blur = placeholder::decode(&m.placeholder.unwrap()).unwrap();
        assert!(blur.height > blur.width);
    }

    #[test]
    fn a_copy_goes_along_only_where_it_saves_enough() {
        // A see-through picture keeps its see-through parts.
        let clear = image::RgbaImage::from_fn(2560, 1440, |x, y| {
            image::Rgba([
                (x / 8) as u8,
                (y / 8) as u8,
                90,
                if x < 900 { 0 } else { 255 },
            ])
        });
        let mut png = Cursor::new(vec![]);
        clear.write_to(&mut png, ImageFormat::Png).unwrap();
        let mut png = png.into_inner();
        // Bytes after the picture count as part of its file.
        png.resize(4 * MOST, 0);
        let (copy, kind) = measure(&png).unwrap().preview.unwrap();
        assert_eq!(kind, "image/webp");
        let copy = image::load_from_memory(&copy).unwrap().into_rgba8();
        assert_eq!(copy.dimensions(), (1280, 720));
        assert_eq!(
            (copy.get_pixel(3, 3)[3], copy.get_pixel(1200, 3)[3]),
            (0, 255)
        );
        // A small photo is its own small copy.
        let small = image::load_from_memory(&photo(300, 200, 1)).unwrap();
        let small = measure(&jpeg(small).unwrap()).unwrap();
        assert_eq!((small.width, small.height), (300, 200));
        assert!(small.placeholder.is_some() && small.preview.is_none());
        // A picture that moves never goes as a still.
        let mut gif = vec![];
        let mut encoder = codecs::gif::GifEncoder::new(&mut gif);
        for shade in [0, 200] {
            let still = image::RgbaImage::from_pixel(40, 20, image::Rgba([shade, 0, 0, 255]));
            encoder.encode_frame(image::Frame::new(still)).unwrap();
        }
        drop(encoder);
        gif.resize(MOST, 0);
        let gif = measure(&gif).unwrap();
        assert_eq!((gif.width, gif.height), (40, 20));
        assert!(gif.preview.is_none());
        assert!(measure(b"\x89PNG\r\n\x1a\nnothing").is_none());
    }

    #[test]
    fn a_png_moves_when_its_animation_comes_before_its_pixels() {
        let chunk = |kind: &[u8; 4]| [&[0, 0, 0, 2][..], &kind[..], &[0; 6][..]].concat();
        let file = |kinds: &[&[u8; 4]]| {
            let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
            file.extend(kinds.iter().flat_map(|kind| chunk(kind)));
            file
        };
        assert!(moving_png(&file(&[b"IHDR", b"acTL", b"IDAT"])));
        assert!(!moving_png(&file(&[b"IHDR", b"IDAT", b"acTL"])));
    }
}
