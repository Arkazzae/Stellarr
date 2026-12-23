//! What a camera or screen sends: the web's presets, the device mode a
//! camera is opened in, and the encoder settings libwebrtc gives libvpx in
//! Chrome for the same content, so a receiver cannot tell this client's
//! pictures from a browser's.
use super::Source;
use str0m::format::Codec;

/// One preset: the largest picture and frame rate, and the bitrate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Profile {
    /// The widest picture, or 0 when only the height is capped, as for
    /// screens, whose shape is kept.
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Bits per second.
    pub bitrate: u32,
}

const fn profile(width: u32, height: u32, fps: u32, bitrate: u32) -> Profile {
    Profile {
        width,
        height,
        fps,
        bitrate,
    }
}

/// The web's camera presets (video/camera.ts, CAMERA_PROFILES). Index 0 is
/// the web's default, balanced; then economy and sharp.
pub const CAMERA: [Profile; 3] = [
    profile(1280, 720, 30, 1_500_000),
    profile(854, 480, 24, 700_000),
    profile(1920, 1080, 30, 3_000_000),
];
/// The web's screen presets (video/screenShare.ts, SCREEN_SHARE_PROFILES),
/// capped by height only. Index 0 is the default, balanced; then economy,
/// sharp and ultra.
pub const SCREEN: [Profile; 4] = [
    profile(0, 1080, 30, 2_500_000),
    profile(0, 720, 15, 1_000_000),
    profile(0, 1440, 30, 5_000_000),
    profile(0, 2160, 60, 12_000_000),
];
/// A camera opened for an activity alone: the size the web asks the browser
/// for (sdk/host/devices.js), and libwebrtc's bitrate for it.
pub const TILE: Profile = profile(320, 240, 30, 600_000);
/// Index order from lightest to heaviest, as the web lists them: economy,
/// balanced, sharp, ultra. Cameras have no ultra.
pub const ORDER: [u8; 4] = [1, 0, 2, 3];

/// The preset stored at `index` for a source, the default when the index is
/// out of range.
pub fn preset(source: Source, index: u8) -> Profile {
    let list = presets(source);
    list.get(usize::from(index)).copied().unwrap_or(list[0])
}

/// A source's presets, by stored index.
pub fn presets(source: Source) -> &'static [Profile] {
    match source {
        Source::Camera => &CAMERA,
        Source::Screen => &SCREEN,
    }
}

/// The small encoding sent beside the main one in simulcast: a camera's
/// 180-line thumbnail at 15 pictures and 200 kb/s (camera.ts,
/// thumbnailEncoding), a screen's 720-line low layer at 10 pictures and
/// 500 kb/s (screenShare.ts, SCREEN_LOW_LAYER).
pub fn thumb(source: Source) -> Profile {
    match source {
        Source::Camera => profile(0, 180, 15, 200_000),
        Source::Screen => profile(0, 720, 10, 500_000),
    }
}

impl Profile {
    /// FFmpeg's scale filter for the preset: a camera fits inside its box,
    /// a screen keeps its shape under its height cap. Neither is enlarged,
    /// and both sides come out even, as I420 needs.
    pub fn scale(self) -> String {
        if self.width == 0 {
            format!(
                "scale=w=-2:h='min({},ih)':flags=bicubic,setsar=1",
                self.height
            )
        } else {
            format!(
                "scale=w='min({w},iw)':h='min({h},ih)':force_original_aspect_ratio=decrease:force_divisible_by=2:flags=bicubic,setsar=1",
                w = self.width,
                h = self.height
            )
        }
    }

    /// libwebrtc's MaxIntraTarget: half the 600 ms optimal buffer at the frame
    /// rate, in percent of an average frame, and no less than 300.
    fn max_intra(self) -> u32 {
        (600 * self.fps / 2 / 10).max(300)
    }
}

/// A capture mode a camera offers, as FFmpeg lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct Mode {
    /// FFmpeg's name for the format: `mjpeg`, or a raw pixel format.
    pub format: String,
    pub width: u32,
    pub height: u32,
    /// The highest frame rate, when the driver says.
    pub fps: Option<f32>,
}

impl Mode {
    pub fn compressed(&self) -> bool {
        self.format == "mjpeg"
    }
    /// Pictures a second for a preset: its own, or the most it has.
    pub fn rate(&self, p: Profile) -> f32 {
        let most = p.fps as f32;
        self.fps.map_or(most, |fps| fps.min(most))
    }
}

/// The mode a camera opens in for a preset, as a browser picks one for the
/// web's constraints: one that keeps the frame rate, the smallest that
/// covers the preset's box (the rest is scaled down), else the largest.
/// Among equal sizes, raw beats MJPEG, which costs a decode. A raw mode of
/// 720p and up rarely keeps its rate over USB 2, so where a driver does not
/// say, MJPEG is taken at those sizes.
pub fn choose(modes: &[Mode], want: Profile) -> Option<&Mode> {
    let covers = |m: &Mode| m.width >= want.width && m.height >= want.height;
    let keeps_rate = |m: &Mode| m.fps.is_none_or(|fps| fps + 0.5 >= want.fps as f32);
    let raw_first = |m: &Mode| {
        let large = u64::from(m.width) * u64::from(m.height) >= 1280 * 720;
        if m.fps.is_none() && large {
            m.compressed()
        } else {
            !m.compressed()
        }
    };
    modes
        .iter()
        .filter(|m| m.width > 0 && m.height > 0)
        .min_by_key(|m| {
            let area = u64::from(m.width) * u64::from(m.height);
            (
                !keeps_rate(m),
                !covers(m),
                if covers(m) { area } else { u64::MAX - area },
                !raw_first(m),
            )
        })
}

/// The modes in FFmpeg's DirectShow option list (`-list_options true`):
/// lines such as `vcodec=mjpeg  min s=640x480 fps=5 max s=1280x720 fps=30`
/// or `pixel_format=yuyv422 min s=… max s=1280x720 fps=10`.
pub fn dshow_modes(text: &str) -> Vec<Mode> {
    let mut modes = Vec::new();
    for line in text.lines() {
        let Some(format) = line.split_whitespace().find_map(|w| {
            w.strip_prefix("vcodec=")
                .or(w.strip_prefix("pixel_format="))
        }) else {
            continue;
        };
        let Some((_, max)) = line.split_once("max s=") else {
            continue;
        };
        let mut words = max.split_whitespace();
        let Some((width, height)) = words.next().and_then(size) else {
            continue;
        };
        let fps = words
            .next()
            .and_then(|w| w.strip_prefix("fps="))
            .and_then(|f| f.parse::<f32>().ok());
        let mode = Mode {
            format: format.to_owned(),
            width,
            height,
            fps,
        };
        if !modes.contains(&mode) {
            modes.push(mode);
        }
    }
    modes
}

/// The modes in FFmpeg's V4L2 format list (`-list_formats all`): lines such
/// as `Compressed:       mjpeg :          Motion-JPEG : 640x480 1280x720`,
/// with ` Emulated :` before the sizes for a format the library converts
/// to. V4L2 lists no frame rates there, and ranges of sizes are skipped.
pub fn v4l2_modes(text: &str) -> Vec<Mode> {
    let mut modes = Vec::new();
    for line in text.lines() {
        let Some(rest) = line
            .split_once("Raw ")
            .or_else(|| line.split_once("Compressed:"))
            .map(|(_, rest)| rest.trim_start().trim_start_matches(':'))
        else {
            continue;
        };
        let fields: Vec<&str> = rest.split(" : ").map(str::trim).collect();
        let [format, _, .., sizes] = fields.as_slice() else {
            continue;
        };
        if format.is_empty() || *format == "Unsupported" {
            continue;
        }
        for (width, height) in sizes.split_whitespace().filter_map(size) {
            modes.push(Mode {
                format: (*format).to_owned(),
                width,
                height,
                fps: None,
            });
        }
    }
    modes
}

fn size(text: &str) -> Option<(u32, u32)> {
    let (w, h) = text.split_once('x')?;
    Some((w.parse().ok()?, h.parse().ok()?))
}

/// The codec a source sends: VP8 for cameras, as Chrome and Firefox send
/// them, and VP9 for screens, which the web asks for, except in encrypted
/// calls. There the media library marks a sealed VP9 frame as predicted,
/// so receivers would wait for a keyframe that never shows as one.
pub fn codec(source: Source, encrypted: bool) -> Codec {
    if source == Source::Screen && !encrypted {
        Codec::Vp9
    } else {
        Codec::Vp8
    }
}

/// libwebrtc's encoder threads for a picture (LibvpxVp8Encoder's and
/// LibvpxVp9Encoder's NumberOfThreads) on a machine with `cores`.
pub fn threads(codec: Codec, width: u32, height: u32, cores: usize) -> u32 {
    let pixels = u64::from(width) * u64::from(height);
    if codec == Codec::Vp9 {
        return if pixels >= 1280 * 720 && cores > 4 {
            4
        } else if pixels >= 640 * 360 && cores > 2 {
            2
        } else {
            1
        };
    }
    if pixels >= 1920 * 1080 && cores > 8 {
        8
    } else if pixels > 1280 * 960 && cores >= 6 {
        3
    } else if pixels > 640 * 480 && cores >= 3 {
        if cores >= 6 { 3 } else { 2 }
    } else {
        1
    }
}

/// FFmpeg's encoder arguments for a stream of `width` by `height`, mirroring
/// what libwebrtc sets on libvpx in Chrome (libvpx_vp8_encoder.cc and
/// libvpx_vp9_encoder.cc) for one stream without layers: constant bitrate,
/// no look-ahead, its quantiser ranges, speeds, denoiser and screen tuning,
/// and keyframes on request with only a 3000-frame safety interval.
pub fn encoder(
    codec: Codec,
    source: Source,
    p: Profile,
    width: u32,
    height: u32,
    cores: usize,
) -> Vec<String> {
    let screen = source == Source::Screen;
    let pixels = u64::from(width) * u64::from(height);
    let threads = threads(codec, width, height, cores);
    let bitrate = p.bitrate.to_string();
    let mut args: Vec<String> = Vec::new();
    let mut set = |pairs: &[(&str, String)]| {
        for (key, value) in pairs {
            args.push(format!("-{key}"));
            args.push(value.clone());
        }
    };
    set(&[
        ("deadline", "realtime".into()),
        ("lag-in-frames", "0".into()),
        ("auto-alt-ref", "0".into()),
        ("error-resilient", "0".into()),
        // Constant bitrate: FFmpeg asks libvpx for CBR when the minimum and
        // maximum match the target.
        ("b:v", bitrate.clone()),
        ("minrate", bitrate.clone()),
        ("maxrate", bitrate.clone()),
        // A 1000 ms buffer starting half full (rc_buf_sz, rc_buf_initial_sz).
        ("bufsize", bitrate.clone()),
        ("rc_init_occupancy", (p.bitrate / 2).to_string()),
        // Rather drop a picture than overshoot when the buffer runs low.
        ("drop-threshold", "30".into()),
        ("max-intra-rate", p.max_intra().to_string()),
        ("threads", threads.to_string()),
        ("g", "3000".into()),
    ]);
    if codec == Codec::Vp9 {
        let speed = if pixels >= 1920 * 1080 {
            9
        } else if pixels >= 352 * 288 {
            7
        } else {
            5
        };
        set(&[
            ("c:v", "libvpx-vp9".into()),
            ("cpu-used", speed.to_string()),
            ("qmin", if screen { "8" } else { "2" }.into()),
            ("qmax", "52".into()),
            ("undershoot-pct", "50".into()),
            ("overshoot-pct", "50".into()),
            ("keyint_min", "3000".into()),
            // Cyclic refresh, libwebrtc's adaptive QP mode.
            ("aq-mode", "3".into()),
            ("frame-parallel", "0".into()),
            ("row-mt", "1".into()),
            // As many tile columns as threads, given as a power of two.
            ("tile-columns", (threads >> 1).to_string()),
            // libwebrtc's VP9 denoiser for cameras has no FFmpeg option;
            // its noise-sensitivity reaches VP8 only.
            ("static-thresh", "1".into()),
        ]);
        if screen {
            set(&[("tune-content", "screen".into())]);
        }
    } else {
        set(&[
            ("c:v", "libvpx".into()),
            // Speed -6 on desktop, -4 below CIF where there is time to spare.
            (
                "cpu-used",
                if pixels < 352 * 288 { "-4" } else { "-6" }.into(),
            ),
            ("qmin", if screen { "12" } else { "2" }.into()),
            ("qmax", "56".into()),
            ("undershoot-pct", "100".into()),
            ("overshoot-pct", "15".into()),
            // The adaptive denoiser for cameras on desktop, none on screens.
            ("noise-sensitivity", if screen { "0" } else { "4" }.into()),
            ("static-thresh", if screen { "100" } else { "1" }.into()),
            ("screen-content-mode", if screen { "2" } else { "0" }.into()),
        ]);
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_the_webs() {
        // camera.ts and screenShare.ts, balanced first.
        assert_eq!(preset(Source::Camera, 0), profile(1280, 720, 30, 1_500_000));
        assert_eq!(preset(Source::Camera, 1), profile(854, 480, 24, 700_000));
        assert_eq!(
            preset(Source::Camera, 2),
            profile(1920, 1080, 30, 3_000_000)
        );
        assert_eq!(preset(Source::Camera, 9), CAMERA[0]);
        assert_eq!(preset(Source::Screen, 1), profile(0, 720, 15, 1_000_000));
        assert_eq!(preset(Source::Screen, 3), profile(0, 2160, 60, 12_000_000));
        assert_eq!(
            (presets(Source::Camera).len(), presets(Source::Screen).len()),
            (3, 4)
        );
    }

    #[test]
    fn dshow_lists_are_read() {
        let text = r#"[dshow @ 000001] DirectShow video device options (from video devices)
[dshow @ 000001]  Pin "Capture" (alternative pin name "0")
[dshow @ 000001]   vcodec=mjpeg  min s=1280x720 fps=5 max s=1280x720 fps=30
[dshow @ 000001]   vcodec=mjpeg  min s=1920x1080 fps=5 max s=1920x1080 fps=30 (tv, bt470bg/bt709/unknown, center)
[dshow @ 000001]   pixel_format=yuyv422  min s=1280x720 fps=10 max s=1280x720 fps=10
[dshow @ 000001]   pixel_format=yuyv422  min s=640x480 fps=30 max s=640x480 fps=30
[dshow @ 000001]   unknown compression type 0x34363248  min s=640x480 fps=30 max s=640x480 fps=30"#;
        let modes = dshow_modes(text);
        assert_eq!(modes.len(), 4);
        assert_eq!(
            modes[1],
            Mode {
                format: "mjpeg".into(),
                width: 1920,
                height: 1080,
                fps: Some(30.0)
            }
        );
        // 720p30 keeps the rate in MJPEG only; 480p24 fits raw 640x480.
        let balanced = choose(&modes, CAMERA[0]).unwrap();
        assert_eq!((balanced.format.as_str(), balanced.width), ("mjpeg", 1280));
        let economy = choose(&modes, CAMERA[1]).unwrap();
        assert_eq!((economy.format.as_str(), economy.width), ("mjpeg", 1280));
        let sharp = choose(&modes, CAMERA[2]).unwrap();
        assert_eq!((sharp.width, sharp.height), (1920, 1080));
    }

    #[test]
    fn the_smallest_covering_mode_wins_and_raw_beats_mjpeg() {
        let mode = |format: &str, width, height, fps| Mode {
            format: format.into(),
            width,
            height,
            fps: Some(fps),
        };
        let modes = [
            mode("mjpeg", 1920, 1080, 30.0),
            mode("nv12", 1280, 720, 30.0),
            mode("mjpeg", 1280, 720, 30.0),
            mode("nv12", 640, 360, 30.0),
        ];
        assert_eq!(choose(&modes, CAMERA[0]), Some(&modes[1]));
        assert_eq!(choose(&modes, CAMERA[2]), Some(&modes[0]));
        // Nothing covers 4K: the largest keeps the rate.
        let big = profile(3840, 2160, 30, 1);
        assert_eq!(choose(&modes, big), Some(&modes[0]));
        // A rate kept beats a size covered.
        let slow = [
            mode("yuyv422", 1920, 1080, 5.0),
            mode("mjpeg", 1280, 720, 30.0),
        ];
        assert_eq!(choose(&slow, CAMERA[2]), Some(&slow[1]));
        assert_eq!(choose(&[], CAMERA[0]), None);
    }

    #[test]
    fn v4l2_lists_are_read_and_mjpeg_taken_for_large_pictures() {
        let text = "[video4linux2,v4l2 @ 0x5] Raw       :     yuyv422 :           YUYV 4:2:2 : 640x480 160x120 1280x720\n\
                    [video4linux2,v4l2 @ 0x5] Compressed:       mjpeg :          Motion-JPEG : 640x480 1280x720 1920x1080\n";
        let modes = v4l2_modes(text);
        assert_eq!(modes.len(), 6);
        let balanced = choose(&modes, CAMERA[0]).unwrap();
        assert_eq!((balanced.format.as_str(), balanced.width), ("mjpeg", 1280));
        let economy = choose(&modes, CAMERA[1]).unwrap();
        assert_eq!((economy.format.as_str(), economy.width), ("mjpeg", 1280));
        // A small picture keeps raw, which needs no decode.
        let small = choose(&modes, profile(640, 360, 30, 1)).unwrap();
        assert_eq!((small.format.as_str(), small.width), ("yuyv422", 640));
        // An emulated format names its sizes after one more field; a range
        // of sizes is no mode.
        let text = "[video4linux2,v4l2 @ 0x5] Raw       :       bgr24 :     BGR3 : Emulated : 320x240\n\
                    [video4linux2,v4l2 @ 0x5] Raw       :     yuyv422 :     YUYV : {32-1920, 2}x{32-1080, 2}\n";
        assert_eq!(
            v4l2_modes(text),
            [Mode {
                format: "bgr24".into(),
                width: 320,
                height: 240,
                fps: None
            }]
        );
    }

    #[test]
    fn threads_follow_libwebrtc() {
        assert_eq!(threads(Codec::Vp8, 1280, 720, 24), 3);
        assert_eq!(threads(Codec::Vp8, 1280, 720, 4), 2);
        assert_eq!(threads(Codec::Vp8, 1920, 1080, 24), 8);
        assert_eq!(threads(Codec::Vp8, 640, 360, 24), 1);
        assert_eq!(threads(Codec::Vp9, 1920, 1080, 8), 4);
        assert_eq!(threads(Codec::Vp9, 1280, 720, 4), 2);
        assert_eq!(threads(Codec::Vp9, 320, 180, 24), 1);
    }

    #[test]
    fn encoder_arguments_follow_libwebrtc() {
        let args = encoder(Codec::Vp8, Source::Camera, CAMERA[0], 1280, 720, 24).join(" ");
        for part in [
            "-c:v libvpx ",
            "-cpu-used -6",
            "-b:v 1500000 -minrate 1500000 -maxrate 1500000",
            "-qmin 2 -qmax 56",
            "-noise-sensitivity 4",
            "-max-intra-rate 900",
            "-threads 3",
            "-g 3000",
        ] {
            assert!(args.contains(part), "{part} in {args}");
        }
        let args = encoder(Codec::Vp9, Source::Screen, SCREEN[3], 3840, 2160, 24).join(" ");
        for part in [
            "-c:v libvpx-vp9",
            "-cpu-used 9",
            "-qmin 8 -qmax 52",
            "-tune-content screen",
            "-tile-columns 2",
            "-max-intra-rate 1800",
        ] {
            assert!(args.contains(part), "{part} in {args}");
        }
        let args = encoder(Codec::Vp8, Source::Screen, SCREEN[1], 1280, 720, 2).join(" ");
        assert!(args.contains("-qmin 12") && args.contains("-screen-content-mode 2"));
    }

    #[test]
    fn scaling_keeps_the_shape_and_never_enlarges() {
        assert_eq!(
            SCREEN[0].scale(),
            "scale=w=-2:h='min(1080,ih)':flags=bicubic,setsar=1"
        );
        assert!(CAMERA[0].scale().contains("min(1280,iw)"));
        assert!(
            CAMERA[0]
                .scale()
                .contains("force_original_aspect_ratio=decrease")
        );
    }

    #[test]
    fn encrypted_calls_keep_screens_on_vp8() {
        assert_eq!(codec(Source::Screen, false), Codec::Vp9);
        assert_eq!(codec(Source::Screen, true), Codec::Vp8);
        assert_eq!(codec(Source::Camera, false), Codec::Vp8);
    }
}
