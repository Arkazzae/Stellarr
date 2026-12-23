//! An AVIF picture, read by the FFmpeg that plays videos, in a process of its
//! own. It joins the tiles of a large one and its transparency by itself.
use super::*;
use image::RgbaImage;
use std::io::Write;

/// Pixels of the largest picture that is read. Its tiles and what says how
/// clear it is may hold as many again.
const PIXELS: usize = 50_000_000;
/// The longest side, which the memory for a square of it is no trouble for.
const LONGEST: u32 = 16_384;
/// The most pictures one file may be made of.
const PARTS: usize = 512;
/// How long one may take.
const PATIENCE: Duration = Duration::from_secs(30);

/// Whether the file is an AVIF, and if so whether it moves.
pub(crate) fn moves(data: &[u8]) -> Option<bool> {
    let (size, rest) = data.split_first_chunk::<4>()?;
    let kinds = rest.strip_prefix(b"ftyp")?;
    let end = (u32::from_be_bytes(*size) as usize).saturating_sub(8);
    let kinds = &kinds[..kinds.len().min(end).min(256)];
    let main = kinds.first_chunk::<4>()?;
    // The four bytes after the first kind are its version.
    let known = |kind: &[u8]| kind == b"avif" || kind == b"avis";
    let mut others = kinds.as_chunks::<4>().0.iter().skip(2);
    (known(main) || others.any(|kind| known(kind))).then_some(main == b"avis")
}

/// The most pixels each of a file's `parts` pictures may have, or none for
/// a file of too many. FFmpeg may hold all of them at once.
fn share(parts: usize) -> Option<usize> {
    (parts <= PARTS).then(|| (2 * PIXELS / parts.max(1)).min(PIXELS))
}
/// The picture upright in straight RGBA, of one that moves the first.
pub(crate) fn read(data: &[u8]) -> Option<RgbaImage> {
    // Each picture in the file is named in one of these.
    let parts = data.windows(4).filter(|w| *w == b"infe").count();
    let each = share(parts)?.to_string();
    let (spool, mut file) = Spool::create().ok()?;
    file.write_all(data).ok()?;
    drop(file);
    let read = |program: &PathBuf| read_with(program, spool.path(), &each);
    programs().iter().find_map(read)
}
fn read_with(program: &Path, path: &Path, each: &str) -> Option<RgbaImage> {
    let mut cmd = command_at(program);
    cmd.args(["-max_alloc", "268435456", "-max_pixels", each])
        .args(["-threads", "2", "-protocol_whitelist", "file,pipe"])
        .args(["-f", "mov", "-i"])
        .arg(path);
    // It picks the joined picture itself, and takes no filter with one.
    cmd.args(["-an", "-sn", "-dn", "-frames:v", "1"])
        .args(["-max_pixels", &PIXELS.to_string(), "-pix_fmt", "rgba"])
        .args(["-c:v", "pam", "-f", "image2pipe", "pipe:1"]);
    let mut child = cmd.spawn().ok()?;
    let mut out = BufReader::new(child.stdout.take()?);
    // Ended when this returns, and with it the thread that reads it.
    let _process = Process::of(child);
    let (tx, done) = mpsc::channel();
    thread::spawn(move || tx.send(read_pam_of(&mut out, LONGEST).ok().flatten()));
    let (width, height, rgba) = done.recv_timeout(PATIENCE).ok()??;
    RgbaImage::from_raw(width, height, rgba)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::made::{self, Still};
    use image::imageops;

    const PLAIN: Still = Still {
        size: (226, 226),
        tiles: None,
        clear: false,
        turn: 0,
    };
    fn picture(still: Still) -> Vec<u8> {
        made::avif(&made::av1(include_bytes!("av1.ivf")), still)
    }

    #[test]
    fn an_avif_is_known_by_the_kinds_it_names() {
        assert_eq!(moves(&picture(PLAIN)), Some(false));
        let named = |kinds: &[u8]| moves(&made::atom(b"ftyp", &[kinds]));
        assert_eq!(named(b"avis\0\0\0\0avif"), Some(true));
        assert_eq!(named(b"mif1\0\0\0\0miafavif"), Some(false));
        // The version is no kind, nor is what comes after the list.
        assert_eq!(named(b"isomavifisom"), None);
        assert_eq!(moves(b"\0\0\0\x14ftypheic\0\0\0\0mif1avif"), None);
        for none in [&b""[..], b"\0\0\0\x08ftyp", b"\xff\xd8\xff\xe0"] {
            assert_eq!(moves(none), None);
        }
    }

    #[test]
    fn the_more_pictures_a_file_holds_the_smaller_they_have_to_be() {
        assert_eq!([0, 1, 2].map(share), [Some(PIXELS); 3]);
        assert_eq!(share(40), Some(PIXELS / 20));
        assert!((1..=PARTS).all(|n| share(n).unwrap() * n <= 2 * PIXELS));
        assert_eq!(share(PARTS + 1), None);
    }

    /// The mean difference of the colours of two pictures.
    fn differ(a: &RgbaImage, b: &RgbaImage) -> f64 {
        assert_eq!(a.dimensions(), b.dimensions());
        let colours = |p: &RgbaImage| p.pixels().flat_map(|p| [p[0], p[1], p[2]]).collect();
        let (a, b): (Vec<u8>, Vec<u8>) = (colours(a), colours(b));
        let all = a.iter().zip(&b).map(|(a, b)| f64::from(a.abs_diff(*b)));
        all.sum::<f64>() / a.len() as f64
    }

    #[test]
    #[ignore = "optional system FFmpeg; synthetic file only"]
    fn a_still_is_read_with_its_tiles_its_turn_and_its_transparency() {
        let one = read(&picture(PLAIN)).unwrap();
        assert_eq!(one.dimensions(), (226, 226));
        assert!(one.pixels().all(|p| p[3] == 255));
        let light = one.pixels().map(|p| p[1]);
        assert!(light.clone().max().unwrap() - light.min().unwrap() > 60);

        let turned = read(&picture(Still { turn: 1, ..PLAIN })).unwrap();
        assert!(differ(&turned, &imageops::rotate270(&one)) < 2.);

        let clear = read(&picture(Still {
            clear: true,
            ..PLAIN
        }))
        .unwrap();
        assert!(differ(&clear, &one) < 3.);
        let solid = clear.pixels().map(|p| p[3]);
        assert!(solid.clone().max().unwrap() - solid.min().unwrap() > 60);

        let joined = read(&picture(Still {
            tiles: Some(([3, 2], (660, 440))),
            ..PLAIN
        }))
        .unwrap();
        assert_eq!(joined.dimensions(), (660, 440));
        let last = imageops::crop_imm(&joined, 452, 226, 208, 214).to_image();
        let same = imageops::crop_imm(&one, 0, 0, 208, 214).to_image();
        assert!(differ(&last, &same) < 2.);

        // Ten bits a colour, the first picture of av1-1-b10-23-film_grain-50.
        let deep = made::av1(include_bytes!("av1-10bit.ivf"));
        let size = (352, 288);
        let deep = read(&made::avif(&deep, Still { size, ..PLAIN })).unwrap();
        assert_eq!(deep.dimensions(), size);
    }

    #[test]
    #[ignore = "optional system FFmpeg; synthetic file only"]
    fn broken_stills_end_and_leave_nothing_behind() {
        let files = [
            picture(PLAIN),
            picture(Still {
                tiles: Some(([2, 2], (452, 452))),
                clear: true,
                ..PLAIN
            }),
        ];
        for file in &files {
            for seed in 0..40 {
                // It is a picture or it is none, but it ends.
                let _ = read(&made::broken(file, seed));
            }
        }
        let many = [picture(PLAIN), b"infe".repeat(PARTS)].concat();
        assert!(read(&many).is_none());
    }
}
