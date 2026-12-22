//! The picture behind the whole app. It is the account's, like the avatar,
//! but nobody else sees it. Every way it arrives goes through `prepare`, as
//! the web's `prepareWallpaper.ts` has it: a file picked from disk and one
//! embedded in a theme file. Encoding it again leaves behind all the file
//! carried besides its pixels, a phone photo's location included.
use super::super::appearance::Theme;
use super::*;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, metadata::Orientation};
use std::{io::Cursor, sync::Arc};

/// Sharp on a 1440p screen.
const EDGE: u32 = 2560;
const QUALITY: u8 = 86;
/// What is read at all; a larger file is refused before it is decoded.
const BYTES: u64 = 25 * 1024 * 1024;
/// What a picture may take once it is decoded, which a small file can claim
/// to be anything. A photo of 170 megapixels fits.
const DECODED: u64 = 512 * 1024 * 1024;

const TOO_LARGE: &str = "Ten plik jest za duży, by go wczytać. Najwięcej 25 MB.";
const VECTOR: &str = "Obraz SVG nie może być tapetą. Wybierz zdjęcie albo plik PNG, JPEG lub WebP.";
const UNDECODABLE: &str = "Tego pliku nie da się odczytać jako obrazu.";
const FAILED: &str = "Nie udało się zapisać tapety.";
const REMOVE_FAILED: &str = "Nie udało się usunąć tapety.";
pub const NOT_WRITTEN: &str = "Nie udało się zapisać pliku.";

/// Where a new wallpaper comes from.
#[derive(Clone, PartialEq, Eq)]
pub enum Source {
    File(PathBuf),
    Bytes(Arc<[u8]>),
}
impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::File(_) => "File",
            Self::Bytes(_) => "Bytes",
        })
    }
}
impl Source {
    fn read(self) -> ResultWire<Arc<[u8]>> {
        let path = match self {
            Self::Bytes(data) => return Ok(data),
            Self::File(path) => path,
        };
        // Asked by name first: opening a pipe would wait for its writer.
        if !path.metadata().is_ok_and(|m| m.is_file()) {
            return Err(UNDECODABLE);
        }
        let file = std::fs::File::open(path).map_err(|_| UNDECODABLE)?;
        let mut data = Vec::new();
        file.take(BYTES + 1)
            .read_to_end(&mut data)
            .map_err(|_| UNDECODABLE)?;
        Ok(data.into())
    }
}
/// A vector picture is a document that can name other files, not a photo.
fn vector(data: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&data[..data.len().min(512)]).to_lowercase();
    let head = head.trim_start_matches(|c: char| c == '\u{feff}' || c.is_whitespace());
    head.starts_with("<svg") || head.starts_with("<?xml") && head.contains("<svg")
}
fn limits() -> Limits {
    let mut limits = Limits::no_limits();
    limits.max_alloc = Some(DECODED);
    limits
}
fn animated(data: &[u8], format: ImageFormat) -> bool {
    use image::{AnimationDecoder, codecs};
    let data = Cursor::new(data);
    match format {
        // A frame says its own size, whatever the picture's is.
        ImageFormat::Gif => codecs::gif::GifDecoder::new(data).is_ok_and(|mut d| {
            d.set_limits(limits()).is_ok()
                && d.into_frames().take(2).filter(Result::is_ok).count() == 2
        }),
        ImageFormat::Png => {
            codecs::png::PngDecoder::new(data).is_ok_and(|d| d.is_apng().unwrap_or_default())
        }
        ImageFormat::WebP => codecs::webp::WebPDecoder::new(data).is_ok_and(|d| d.has_animation()),
        _ => false,
    }
}
/// The picture before its pixels are read. One too large to decode is told
/// apart by what it says about itself.
fn opened(data: &[u8]) -> ResultWire<(impl ImageDecoder + '_, ImageFormat)> {
    let mut reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .map_err(|_| UNDECODABLE)?;
    reader.limits(limits());
    let format = reader.format().ok_or(UNDECODABLE)?;
    let decoder = reader.into_decoder().map_err(|_| UNDECODABLE)?;
    if decoder.total_bytes() > DECODED {
        return Err(UNDECODABLE);
    }
    Ok((decoder, format))
}
/// The picture upright, inside the longest edge and as a JPEG; true when it
/// was an animation and only its first frame is left.
fn prepare(source: Source) -> ResultWire<(Vec<u8>, bool)> {
    let data = source.read()?;
    if data.len() as u64 > BYTES {
        return Err(TOO_LARGE);
    }
    if vector(&data) {
        return Err(VECTOR);
    }
    let (mut decoder, format) = opened(&data)?;
    let turn = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder).map_err(|_| UNDECODABLE)?;
    picture.apply_orientation(turn);
    if picture.width().max(picture.height()) > EDGE {
        picture = picture.thumbnail(EDGE, EDGE);
    }
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, QUALITY)
        .encode_image(&picture.to_rgb8())
        .map_err(|_| UNDECODABLE)?;
    Ok((out, animated(&data, format)))
}
/// Puts the picture on the account, or takes it away without one.
pub(super) async fn change(api: &Api, source: Option<Source>) -> ResultWire<(Account, bool)> {
    let url = format!("{}/api/me/images/wallpaper", api.origin);
    let upload = source.is_some();
    let failed = if upload { FAILED } else { REMOVE_FAILED };
    let (request, first_frame) = match source {
        None => (api.client.delete(url), false),
        Some(source) => {
            let (data, first_frame) = tokio::task::spawn_blocking(move || prepare(source))
                .await
                .map_err(|_| failed)??;
            let part = Part::bytes(data)
                .file_name("wallpaper.jpg")
                .mime_str("image/jpeg")
                .map_err(|_| failed)?;
            let form = Form::new().part("file", part);
            (api.client.post(url).multipart(form), first_frame)
        }
    };
    let account: Account = read(api.session(request)).await.map_err(|error| {
        if error == crate::SESSION {
            error
        } else {
            failed
        }
    })?;
    if assets::Picture::Wallpaper.url(&account).is_some() != upload {
        return Err(failed);
    }
    Ok((account, first_frame))
}

/// The theme as a file with the account's picture as it is stored there.
/// Without the picture when it cannot be read; says which.
pub(super) async fn export(
    api: &Api,
    theme: Theme,
    address: &str,
    path: PathBuf,
) -> ResultWire<bool> {
    let picture = match crate::images::valid(address) {
        true => crate::images::download(api, address, BYTES as usize).await,
        false => None,
    };
    tokio::task::spawn_blocking(move || theme.export(&path, picture.as_deref()))
        .await
        .ok()
        .and_then(Result::ok)
        .ok_or(NOT_WRITTEN)
}

#[test]
fn a_wallpaper_is_fitted_and_encoded_again_and_others_are_told_apart() {
    let encoded = |w, h, format| {
        let mut out = Cursor::new(Vec::new());
        image::RgbImage::new(w, h)
            .write_to(&mut out, format)
            .unwrap();
        out.into_inner()
    };
    let bytes = |data: Vec<u8>| prepare(Source::Bytes(data.into()));
    let (data, first) = bytes(encoded(3000, 30, ImageFormat::Png)).unwrap();
    assert_eq!(image::guess_format(&data).unwrap(), ImageFormat::Jpeg);
    let fitted = image::load_from_memory(&data).unwrap();
    assert_eq!((fitted.width(), first), (EDGE, false));

    // A phone's photo lies on its side with the turn beside it.
    let mut photo = encoded(4, 2, ImageFormat::Jpeg);
    let exif =
        b"\xff\xe1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
    photo.splice(2..2, exif.iter().copied());
    let (data, _) = bytes(photo).unwrap();
    let upright = image::load_from_memory(&data).unwrap();
    assert_eq!((upright.width(), upright.height()), (2, 4));

    let mut film = Vec::new();
    let mut encoder = image::codecs::gif::GifEncoder::new(&mut film);
    for _ in 0..2 {
        let frame = image::Frame::new(image::RgbaImage::new(2, 2));
        encoder.encode_frame(frame).unwrap();
    }
    drop(encoder);
    assert!(bytes(film).unwrap().1);

    let drawing = "\u{feff} <?xml version=\"1.0\"?><SVG/>".as_bytes().to_vec();
    assert_eq!(bytes(drawing), Err(VECTOR));
    assert_eq!(bytes(b"words".to_vec()), Err(UNDECODABLE));
    assert_eq!(bytes(vec![0; BYTES as usize + 1]), Err(TOO_LARGE));
}
#[test]
fn a_small_file_that_claims_a_huge_picture_is_refused_before_it_is_decoded() {
    // A header of 60000 x 60000 in 24 bits, 10 GB once decoded.
    let huge = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\xea\x60\0\0\xea\x60\x08\x02\0\0\0\x0f\xb0\xe2\x15\0\0\0\0IDAT5\xaf\x06\x1e\0\0\0\0IEND\xaeB`\x82";
    let claimed = ImageReader::with_format(Cursor::new(huge), ImageFormat::Png);
    assert_eq!(claimed.into_dimensions().unwrap(), (60_000, 60_000));
    assert_eq!(opened(huge).err(), Some(UNDECODABLE));
}
