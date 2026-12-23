//! The picture behind the whole app. It is the account's, like the avatar,
//! but nobody else sees it. Every way it arrives goes through `prepare`, as
//! the web's `prepareWallpaper.ts` has it: a file picked from disk and one
//! embedded in a theme file. Encoding it again leaves behind all the file
//! carried besides its pixels, a phone photo's location included.
use super::super::appearance::Theme;
use super::*;
use crate::{
    images::measured,
    voice::clip::{still, webp},
};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, metadata::Orientation};
use std::{io::Cursor, sync::Arc};

/// Sharp on a 1440p screen.
const EDGE: u32 = 2560;
/// As the web's quality of 0.86, as libvpx counts it, and that of a JPEG
/// where no WebP can be made.
const COARSE: u8 = 11;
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
/// The picture upright, and whether it is the first of an animation.
fn decoded(data: &[u8]) -> ResultWire<(DynamicImage, bool)> {
    let (mut decoder, format) = opened(data)?;
    let turn = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder).map_err(|_| UNDECODABLE)?;
    picture.apply_orientation(turn);
    Ok((picture, animated(data, format)))
}
/// The picture as it goes up.
struct Prepared {
    /// Upright and inside the longest edge.
    file: Vec<u8>,
    /// Its name and type.
    kind: (&'static str, &'static str),
    /// For the theme, to be drawn wherever the picture is not here yet.
    stand_in: Option<Arc<str>>,
    /// It was an animation and only its first frame is left.
    first_frame: bool,
}
fn prepare(source: Source) -> ResultWire<Prepared> {
    let data = source.read()?;
    if data.len() as u64 > BYTES {
        return Err(TOO_LARGE);
    }
    if vector(&data) {
        return Err(VECTOR);
    }
    let (mut picture, first_frame) = match still::moves(&data) {
        Some(moves) => {
            let picture = still::read(&data).ok_or(UNDECODABLE)?;
            (DynamicImage::ImageRgba8(picture), moves)
        }
        None => decoded(&data)?,
    };
    if picture.width().max(picture.height()) > EDGE {
        picture = picture.thumbnail(EDGE, EDGE);
    }
    let (file, kind) = match webp::write(&picture.to_rgba8(), COARSE) {
        Some(file) => (file, ("wallpaper.webp", "image/webp")),
        None => {
            let mut file = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, QUALITY)
                .encode_image(&picture.to_rgb8())
                .map_err(|_| UNDECODABLE)?;
            (file, ("wallpaper.jpg", "image/jpeg"))
        }
    };
    Ok(Prepared {
        file,
        kind,
        stand_in: measured::stand_in(&picture).map(Into::into),
        first_frame,
    })
}
/// Puts the picture on the account, or takes it away without one. Answers
/// with the picture's stand-in too, and whether only the first frame of an
/// animation is left.
pub(super) async fn change(
    api: &Api,
    source: Option<Source>,
) -> ResultWire<(Account, Option<Arc<str>>, bool)> {
    let url = format!("{}/api/me/images/wallpaper", api.origin);
    let upload = source.is_some();
    let failed = if upload { FAILED } else { REMOVE_FAILED };
    let (request, stand_in, first_frame) = match source {
        None => (api.client.delete(url), None, false),
        Some(source) => {
            let new = tokio::task::spawn_blocking(move || prepare(source))
                .await
                .map_err(|_| failed)??;
            let (name, kind) = new.kind;
            let part = Part::bytes(new.file)
                .file_name(name)
                .mime_str(kind)
                .map_err(|_| failed)?;
            let form = Form::new().part("file", part);
            let request = api.client.post(url).multipart(form);
            (request, new.stand_in, new.first_frame)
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
    Ok((account, stand_in, first_frame))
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
    let new = bytes(encoded(3000, 30, ImageFormat::Png)).unwrap();
    let format = image::guess_format(&new.file).unwrap();
    assert_eq!(format.to_mime_type(), new.kind.1);
    let fitted = image::load_from_memory(&new.file).unwrap();
    assert_eq!((fitted.width(), new.first_frame), (EDGE, false));
    let small = crate::images::placeholder::decode(&new.stand_in.unwrap()).unwrap();
    assert!(small.width > small.height);

    // A phone's photo lies on its side with the turn beside it.
    let mut photo = encoded(4, 2, ImageFormat::Jpeg);
    let exif =
        b"\xff\xe1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
    photo.splice(2..2, exif.iter().copied());
    let upright = image::load_from_memory(&bytes(photo).unwrap().file).unwrap();
    assert_eq!((upright.width(), upright.height()), (2, 4));

    let mut film = Vec::new();
    let mut encoder = image::codecs::gif::GifEncoder::new(&mut film);
    for _ in 0..2 {
        let frame = image::Frame::new(image::RgbaImage::new(2, 2));
        encoder.encode_frame(frame).unwrap();
    }
    drop(encoder);
    assert!(bytes(film).unwrap().first_frame);

    let drawing = "\u{feff} <?xml version=\"1.0\"?><SVG/>".as_bytes().to_vec();
    let refused = |data| bytes(data).err();
    assert_eq!(refused(drawing), Some(VECTOR));
    assert_eq!(refused(b"words".to_vec()), Some(UNDECODABLE));
    assert_eq!(refused(vec![0; BYTES as usize + 1]), Some(TOO_LARGE));
}
#[test]
fn a_small_file_that_claims_a_huge_picture_is_refused_before_it_is_decoded() {
    // A header of 60000 x 60000 in 24 bits, 10 GB once decoded.
    let huge = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\xea\x60\0\0\xea\x60\x08\x02\0\0\0\x0f\xb0\xe2\x15\0\0\0\0IDAT5\xaf\x06\x1e\0\0\0\0IEND\xaeB`\x82";
    let claimed = ImageReader::with_format(Cursor::new(huge), ImageFormat::Png);
    assert_eq!(claimed.into_dimensions().unwrap(), (60_000, 60_000));
    assert_eq!(opened(huge).err(), Some(UNDECODABLE));
}
