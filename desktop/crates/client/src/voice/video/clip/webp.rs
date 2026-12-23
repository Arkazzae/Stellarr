//! A picture kept less than exactly, as the web sends its smaller copies: a
//! lossy WebP. That is one picture of VP8, which the FFmpeg that plays
//! videos encodes, and beside it how clear every pixel is, which is exact.
use super::*;
use crate::voice::video::capture::read_ivf;
use image::{ExtendedColorType, Rgb, RgbaImage, codecs::webp::WebPEncoder, imageops};
use std::io::Write;

/// How long one may take.
const PATIENCE: Duration = Duration::from_secs(5);
/// The longest side a WebP can have.
const LONGEST: u32 = 16_383;
/// Along the edge of the squares in which hidden colours are replaced.
const SQUARE: u32 = 8;

/// The picture as a WebP. `coarse` is how much of it goes, from 0 to 63 as
/// libvpx counts. None without an FFmpeg that encodes it in time.
pub(crate) fn write(picture: &RgbaImage, coarse: u8) -> Option<Vec<u8>> {
    let size = picture.dimensions();
    if size.0.max(size.1) > LONGEST || size.0.min(size.1) == 0 {
        return None;
    }
    let clear = clearness(picture)?;
    let colours: Arc<[u8]> = colours(picture).into();
    let end = Instant::now() + PATIENCE;
    let encode = |program: &PathBuf| encode_with(program, colours.clone(), size, coarse, end);
    let frame = programs().iter().find_map(encode)?;
    Some(file(&frame, clear.as_deref(), size))
}

/// The colours alone. One that is not seen becomes the mean of those around
/// it, or what was put in the square before: that costs next to nothing.
fn colours(picture: &RgbaImage) -> Vec<u8> {
    let mut out = image::RgbImage::from_fn(picture.width(), picture.height(), |x, y| {
        let [r, g, b, _] = picture.get_pixel(x, y).0;
        Rgb([r, g, b])
    });
    let mut mean = [0; 3];
    for top in (0..picture.height()).step_by(SQUARE as usize) {
        for left in (0..picture.width()).step_by(SQUARE as usize) {
            let square = imageops::crop_imm(picture, left, top, SQUARE, SQUARE).to_image();
            let seen: Vec<_> = square.pixels().filter(|p| p[3] > 0).collect();
            if seen.len() == square.pixels().len() {
                continue;
            }
            if !seen.is_empty() {
                let all = |i: usize| seen.iter().map(|p| usize::from(p[i])).sum::<usize>();
                mean = [0, 1, 2].map(|i| (all(i) / seen.len()) as u8);
            }
            for (x, y, _) in square.enumerate_pixels().filter(|(.., p)| p[3] == 0) {
                out.put_pixel(left + x, top + y, Rgb(mean));
            }
        }
    }
    out.into_raw()
}

/// How clear each pixel is, as a WebP keeps it, or none where every one is
/// solid. No answer at all where it cannot be encoded.
fn clearness(picture: &RgbaImage) -> Option<Option<Vec<u8>>> {
    let clear: Vec<u8> = picture.pixels().map(|p| p[3]).collect();
    if clear.iter().all(|a| *a == 255) {
        return Some(None);
    }
    let mut file = Vec::new();
    let grey = ExtendedColorType::L8;
    WebPEncoder::new_lossless(&mut file)
        .encode(&clear, picture.width(), picture.height(), grey)
        .ok()?;
    // The same stream without the five bytes that say what it is and how
    // large, which the picture beside it says.
    let (head, rest) = file.split_at_checked(20)?;
    let long = u32::from_le_bytes(*head.last_chunk()?) as usize;
    let named = &head[12..16] == b"VP8L";
    named.then_some(Some(rest.get(5..long)?.to_vec()))
}

fn encode_with(
    program: &Path,
    colours: Arc<[u8]>,
    (width, height): (u32, u32),
    coarse: u8,
    end: Instant,
) -> Option<Vec<u8>> {
    let coarse = coarse.to_string();
    let mut cmd = command_at(program);
    cmd.stdin(Stdio::piped())
        .args(["-threads", "2", "-f", "rawvideo", "-pix_fmt", "rgb24"])
        .args(["-video_size", &format!("{width}x{height}")])
        .args(["-i", "pipe:0", "-frames:v", "1", "-vf"])
        // The colours a WebP is in.
        .arg("scale=out_color_matrix=bt601:out_range=tv:flags=bicubic+accurate_rnd+full_chroma_inp")
        .args(["-pix_fmt", "yuv420p", "-c:v", "libvpx"])
        .args(["-deadline", "good", "-cpu-used", "0"])
        .args(["-lag-in-frames", "0", "-auto-alt-ref", "0"])
        // The bit rate is out of the way, so that this alone decides.
        .args(["-qmin", &coarse, "-qmax", &coarse, "-b:v", "400M"])
        .args(["-f", "ivf", "pipe:1"]);
    let mut child = cmd.spawn().ok()?;
    let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
    // Ended when this returns, and with it the threads beside it.
    let _process = Process::of(child);
    let (mut stdin, stdout) = (stdin?, stdout?);
    thread::spawn(move || stdin.write_all(&colours));
    let (tx, done) = mpsc::channel();
    thread::spawn(move || {
        read_ivf(stdout, |frame, _| {
            let _ = tx.send(frame);
            false
        })
    });
    let left = end.saturating_duration_since(Instant::now());
    let frame = done.recv_timeout(left).ok()?;
    (size_of(&frame) == Some((width, height))).then_some(frame)
}

/// The size of a picture of VP8 that stands alone and is to be shown.
fn size_of(frame: &[u8]) -> Option<(u32, u32)> {
    let (tag, rest) = frame.split_first_chunk::<3>()?;
    let [w0, w1, h0, h1] = *rest.strip_prefix(&[0x9d, 0x01, 0x2a])?.first_chunk()?;
    let side = |low, high| u32::from(u16::from_le_bytes([low, high]) & 0x3fff);
    (tag[0] & 0x11 == 0x10).then(|| (side(w0, w1), side(h0, h1)))
}

fn chunk(out: &mut Vec<u8>, name: &[u8; 4], parts: &[&[u8]]) {
    let long: usize = parts.iter().map(|part| part.len()).sum();
    out.extend(name);
    out.extend((long as u32).to_le_bytes());
    out.extend(parts.concat());
    out.resize(out.len() + long % 2, 0);
}
fn file(frame: &[u8], clear: Option<&[u8]>, (width, height): (u32, u32)) -> Vec<u8> {
    let mut inside = b"WEBP".to_vec();
    if let Some(clear) = clear {
        // That there is something clear, and the size, each side less one.
        let [w, h] = [width, height].map(|side| (side - 1).to_le_bytes());
        chunk(&mut inside, b"VP8X", &[&[0x10, 0, 0, 0], &w[..3], &h[..3]]);
        // The first byte says that it is packed and not changed before that.
        chunk(&mut inside, b"ALPH", &[&[1], clear]);
    }
    chunk(&mut inside, b"VP8 ", &[frame]);
    let mut out = Vec::new();
    chunk(&mut out, b"RIFF", &[&inside]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::made::{self, Still};
    use image::Rgba;

    /// A picture of a film, the first of av1-1-b10-23-film_grain-50.
    fn photo() -> RgbaImage {
        let frame = made::av1(include_bytes!("av1-10bit.ivf"));
        let still = Still {
            size: (352, 288),
            tiles: None,
            clear: false,
            turn: 0,
        };
        still::read(&made::avif(&frame, still)).unwrap()
    }
    /// Shapes in few colours with sharp edges, on nothing.
    fn drawing(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_fn(width, height, |x, y| {
            let (dx, dy) = (x as i32 - 90, y as i32 - 70);
            match dx * dx + dy * dy {
                0..1600 => Rgba([230, 60, 50, 255]),
                1600..2500 => Rgba([30, 60, 160, 128]),
                // Colours that nobody sees.
                _ => Rgba([(x * 37 % 256) as u8, (y * 91 % 256) as u8, 200, 0]),
            }
        })
    }
    /// The mean difference of the colours that are seen.
    fn differ(a: &RgbaImage, b: &RgbaImage) -> f64 {
        assert_eq!(a.dimensions(), b.dimensions());
        let seen = a.pixels().zip(b.pixels()).filter(|(a, _)| a[3] > 0);
        let of = |(a, b): (&Rgba<u8>, &Rgba<u8>)| [0, 1, 2].map(|i| a[i].abs_diff(b[i]));
        let all: Vec<_> = seen.flat_map(of).map(f64::from).collect();
        all.iter().sum::<f64>() / all.len() as f64
    }
    fn opened(file: &[u8]) -> RgbaImage {
        assert_eq!(image::guess_format(file).unwrap(), image::ImageFormat::WebP);
        image::load_from_memory(file).unwrap().into_rgba8()
    }

    #[test]
    fn hidden_colours_are_made_even_and_seen_ones_are_kept() {
        let picture = drawing(200, 150);
        let colours = image::RgbImage::from_raw(200, 150, colours(&picture)).unwrap();
        for (x, y, p) in picture.enumerate_pixels().filter(|(.., p)| p[3] > 0) {
            assert_eq!(colours.get_pixel(x, y).0, p.0[..3], "{x} {y}");
        }
        // Far from the shape a row has one colour.
        let far = imageops::crop_imm(&colours, 160, 0, 40, 150).to_image();
        assert!(
            far.enumerate_pixels()
                .all(|(_, y, p)| p == far.get_pixel(0, y))
        );
        assert_eq!(colours.get_pixel(0, 0).0, [0; 3]);
    }

    #[test]
    fn the_parts_of_the_file_stand_in_their_order() {
        let frame = [0x10, 0, 0, 0x9d, 0x01, 0x2a, 0x40, 0x01, 0xf0, 0x40, 7];
        assert_eq!(size_of(&frame), Some((320, 240)));
        assert_eq!(size_of(&frame[..9]), None);
        let mut other = frame;
        other[0] = 0x11;
        assert_eq!(size_of(&other), None, "one that needs another before it");
        let plain = file(&frame, None, (320, 240));
        let mut told = b"RIFF\x18\0\0\0WEBPVP8 \x0b\0\0\0".to_vec();
        told.extend(frame);
        told.push(0);
        assert_eq!(plain, told);
        let clear = file(&frame, Some(b"abc"), (320, 240));
        let mut told = b"RIFF\x36\0\0\0WEBPVP8X\x0a\0\0\0\x10\0\0\0\x3f\x01\0\xef\0\0".to_vec();
        told.extend(b"ALPH\x04\0\0\0\x01abcVP8 \x0b\0\0\0");
        told.extend(frame);
        told.push(0);
        assert_eq!(clear, told);
    }

    #[test]
    #[ignore = "optional system FFmpeg; synthetic file only"]
    fn a_lossy_copy_looks_the_same_and_takes_much_less() {
        let photo = photo();
        let [fine, copy] = [11, 15].map(|coarse| write(&photo, coarse).unwrap());
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 82)
            .encode_image(&image::DynamicImage::ImageRgba8(photo.clone()).into_rgb8())
            .unwrap();
        let mut exact = Vec::new();
        photo
            .write_with_encoder(WebPEncoder::new_lossless(&mut exact))
            .unwrap();
        let sizes = [&exact, &jpeg, &fine, &copy].map(Vec::len);
        let apart = [&jpeg, &fine, &copy].map(|file| {
            let picture = image::load_from_memory(file).unwrap();
            differ(&photo, &picture.into_rgba8())
        });
        println!("exact, JPEG 82, WebP 11 and 15: {sizes:?} bytes, {apart:.2?} apart");
        assert!(copy.len() < fine.len() && fine.len() < exact.len() / 3);
        assert!(copy.len() < jpeg.len());
        assert!(apart[1] < apart[2] && apart[2] < 4.);
    }

    #[test]
    #[ignore = "optional system FFmpeg; synthetic file only"]
    fn what_is_clear_stays_so_to_the_pixel() {
        let picture = drawing(201, 151);
        let copy = write(&picture, 15).unwrap();
        let back = opened(&copy);
        assert!(
            picture
                .pixels()
                .zip(back.pixels())
                .all(|(a, b)| a[3] == b[3])
        );
        assert!(differ(&picture, &back) < 6., "{}", differ(&picture, &back));
        // Noise that nobody sees would take many times that.
        assert!(copy.len() < 8000, "{} bytes", copy.len());
    }

    #[test]
    #[ignore = "optional system FFmpeg; synthetic file only"]
    fn every_size_a_picture_may_have_comes_back() {
        for size in [(1, 1), (1, 40), (17, 3), (640, 1), (333, 77)] {
            let picture = RgbaImage::from_pixel(size.0, size.1, Rgba([90, 140, 60, 255]));
            let back = opened(&write(&picture, 15).unwrap());
            assert!(differ(&picture, &back) < 3., "{size:?}");
        }
        assert!(write(&RgbaImage::new(LONGEST + 1, 1), 15).is_none());
        assert!(write(&RgbaImage::new(0, 0), 15).is_none());
    }
}
