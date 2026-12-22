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
pub(in crate::chat_ops) enum Held {
    Disk(PathBuf),
    Memory(Bytes),
}

/// A picture beside the file: its field, name, type and bytes.
type Beside = (&'static str, &'static str, &'static str, Vec<u8>);

#[derive(Default)]
pub(in crate::chat_ops) struct Extras {
    fields: Vec<(&'static str, String)>,
    pictures: Vec<Beside>,
}

impl Extras {
    fn size(&mut self, (width, height): (u32, u32)) {
        self.fields.push(("width", width.to_string()));
        self.fields.push(("height", height.to_string()));
    }
    fn length(&mut self, seconds: Option<f64>) {
        if let Some(seconds) = seconds.filter(|s| *s > 0.) {
            self.fields.push(("durationSeconds", seconds.to_string()));
        }
    }
    /// Adds them to the form that holds the file.
    pub(in crate::chat_ops) fn beside(self, mut form: Form) -> Form {
        for (name, value) in self.fields {
            form = form.text(name, value);
        }
        for (field, name, kind, bytes) in self.pictures {
            if let Ok(part) = Part::bytes(bytes).file_name(name).mime_str(kind) {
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
    let mut extras = Extras::default();
    extras.size((measured.width, measured.height));
    if let Some(text) = measured.placeholder {
        extras.fields.push(("placeholder", text));
    }
    if let Some((bytes, kind)) = measured.preview {
        let name = if kind == "image/jpeg" {
            "preview.jpg"
        } else {
            "preview.webp"
        };
        extras.pictures.push(("preview", name, kind, bytes));
    }
    Some(extras)
}

fn playable(held: Held, video: bool) -> Option<Extras> {
    // Only files on this computer play; what is pasted is a picture.
    let Held::Disk(path) = held else { return None };
    let described = clip::describe(&path, video, PATIENCE)?;
    let mut extras = Extras::default();
    extras.length(described.seconds);
    if let Some(size) = described.size.filter(|_| video) {
        extras.size(size);
    }
    if let Some((width, height, rgba)) = described.first {
        let still = image::RgbaImage::from_raw(width, height, rgba)?;
        let jpeg = measured::jpeg(still.into())?;
        extras
            .pictures
            .push(("poster", "poster.jpg", "image/jpeg", jpeg));
    }
    Some(extras)
}

/// What is known of a file of the type `mime`.
pub(in crate::chat_ops) async fn of(mime: &str, held: Held) -> Extras {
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
            assert!(alone.fields.is_empty() && alone.pictures.is_empty());
            drop(free);
            let measured = of("image/png", Held::Memory(png)).await;
            assert_eq!(
                measured.fields[..2],
                [("width", "40".to_owned()), ("height", "20".to_owned())]
            );
        });
    }
}
