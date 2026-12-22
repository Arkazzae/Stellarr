//! What goes along with a file, as the web's `probeMedia` measures it: how
//! long a sound or video is, how large a picture is, and what stands in for
//! it until it loads. Others see these before they fetch the file. A file
//! nothing here reads, or not in time, goes alone.
use crate::{images::measured, voice::clip};
use bytes::Bytes;
use reqwest::multipart::{Form, Part};
use std::{path::PathBuf, time::Duration};
use tokio::sync::Semaphore;

/// How long a file is measured before it goes alone. In tests longer than
/// any machine takes: there a slow one would only lose what they look for.
const PATIENCE: Duration = Duration::from_secs(if cfg!(test) { 600 } else { 10 });
/// Pictures larger than this are not read into memory to be measured.
const LARGEST: u64 = 64 * 1024 * 1024;
/// A message can hold ten photos, each a few hundred megabytes when open.
static OPEN: Semaphore = Semaphore::const_new(2);

/// The file as it is about to be sent.
pub(crate) enum Held {
    Disk(PathBuf),
    Memory(Bytes),
}

/// A picture that goes beside the file: its bytes and type.
pub(crate) type Picture = (Vec<u8>, &'static str);

#[derive(Default)]
pub(crate) struct Extras {
    pub seconds: Option<f64>,
    pub size: Option<(u32, u32)>,
    pub placeholder: Option<String>,
    /// A frame of a video.
    pub poster: Option<Picture>,
    /// A smaller copy of a picture.
    pub preview: Option<Picture>,
}

impl Extras {
    /// Adds them to the form that holds the file.
    pub(in crate::chat_ops) fn beside(self, mut form: Form) -> Form {
        if let Some(seconds) = self.seconds {
            form = form.text("durationSeconds", seconds.to_string());
        }
        if let Some((width, height)) = self.size {
            form = form.text("width", width.to_string());
            form = form.text("height", height.to_string());
        }
        if let Some(text) = self.placeholder {
            form = form.text("placeholder", text);
        }
        for (field, picture) in [("poster", self.poster), ("preview", self.preview)] {
            let Some((bytes, kind)) = picture else {
                continue;
            };
            let end = if kind == "image/jpeg" { "jpg" } else { "webp" };
            let part = Part::bytes(bytes).file_name(format!("{field}.{end}"));
            if let Ok(part) = part.mime_str(kind) {
                form = form.part(field, part);
            }
        }
        form
    }
}

fn picture(held: Held) -> Option<Extras> {
    let data = match held {
        Held::Memory(data) => data,
        Held::Disk(path) => {
            if path.metadata().ok()?.len() > LARGEST {
                return None;
            }
            std::fs::read(path).ok()?.into()
        }
    };
    let measured = measured::measure(&data)?;
    Some(Extras {
        size: Some((measured.width, measured.height)),
        placeholder: measured.placeholder,
        preview: measured.preview,
        ..Extras::default()
    })
}

fn playable(held: Held, video: bool) -> Option<Extras> {
    // Only files on this computer play; what is pasted is a picture.
    let Held::Disk(path) = held else { return None };
    let described = clip::describe(&path, video, PATIENCE)?;
    let poster = match described.first {
        Some((width, height, rgba)) => {
            let still = image::RgbaImage::from_raw(width, height, rgba)?;
            Some((measured::jpeg(still.into())?, "image/jpeg"))
        }
        None => None,
    };
    Some(Extras {
        seconds: described.seconds.filter(|s| *s > 0.),
        size: described.size.filter(|_| video),
        poster,
        ..Extras::default()
    })
}

/// What is known of a file of the type `mime`.
pub(crate) async fn of(mime: &str, held: Held) -> Extras {
    within(mime, held, PATIENCE).await
}
async fn within(mime: &str, held: Held, patience: Duration) -> Extras {
    let work: fn(Held) -> Option<Extras> = match mime.split('/').next() {
        Some("image") => picture,
        Some("video") => |held| playable(held, true),
        Some("audio") => |held| playable(held, false),
        _ => return Extras::default(),
    };
    let Ok(turn) = OPEN.acquire().await else {
        return Extras::default();
    };
    let work = tokio::task::spawn_blocking(move || {
        let _turn = turn;
        work(held)
    });
    tokio::time::timeout(patience, work)
        .await
        .ok()
        .and_then(Result::ok)
        .flatten()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_not_measured_in_time_goes_alone() {
        let mut png = std::io::Cursor::new(vec![]);
        image::RgbImage::new(40, 20)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let png = Bytes::from(png.into_inner());
        // The one thread that measures is busy, so the time always runs out
        // first, however fast the machine is.
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(1)
            .build()
            .unwrap();
        runtime.block_on(async {
            let (free, busy) = std::sync::mpsc::channel::<()>();
            tokio::task::spawn_blocking(move || busy.recv());
            let alone = within("image/png", Held::Memory(png.clone()), Duration::ZERO).await;
            assert!(alone.size.is_none() && alone.placeholder.is_none());
            drop(free);
            let measured = of("image/png", Held::Memory(png)).await;
            assert_eq!(measured.size, Some((40, 20)));
        });
    }
}
