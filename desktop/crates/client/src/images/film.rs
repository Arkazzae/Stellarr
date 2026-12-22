//! A moving picture too long to keep unpacked, or one that is a silent
//! video. Its file stays packed, and while somebody draws it a thread
//! unpacks it a little ahead of what is on show, one round after another.
use super::gallery::{self, Frame, Picture};
use crate::voice::clip::{self, Spool};
use image::ImageFormat;
use std::{
    io::Write,
    sync::{
        Arc,
        mpsc::{Receiver, SyncSender, TryRecvError, sync_channel},
    },
};

/// Frames unpacked ahead of the one on show.
const AHEAD: usize = 2;

#[derive(Clone)]
pub struct Film {
    file: File,
    side: u32,
}
#[derive(Clone)]
enum File {
    Picture(Arc<[u8]>, ImageFormat),
    /// Written out, as FFmpeg reads it.
    Video(Arc<Spool>),
}
impl Film {
    /// `data`, whose frames are shown at most `side` px along either edge.
    pub(super) fn new(data: &[u8], format: ImageFormat, side: u32) -> Self {
        Self {
            file: File::Picture(data.into(), format),
            side,
        }
    }
    /// What it takes in memory.
    pub(super) fn size(&self) -> usize {
        match &self.file {
            File::Picture(data, _) => data.len(),
            File::Video(_) => 0,
        }
    }
    /// Starts from the first frame. The thread behind it ends with the reel.
    pub fn play(&self) -> Reel {
        let (send, frames) = sync_channel(AHEAD);
        let film = self.clone();
        // Without a thread the reel is over at once.
        let _ = std::thread::Builder::new()
            .name("film".into())
            .spawn(move || while film.round(&send) {});
        Reel(frames)
    }
    /// One time through. False once nobody takes the frames, or when there
    /// are none.
    fn round(&self, send: &SyncSender<Frame>) -> bool {
        let (data, format) = match &self.file {
            File::Picture(data, format) => (data, *format),
            File::Video(file) => {
                clip::turns(file.path(), self.side, |w, h, rgba| {
                    send.send(turned(w, h, rgba)).is_ok()
                });
                return false;
            }
        };
        let Some((frames, whole)) = gallery::composed(data, format) else {
            return false;
        };
        let mut any = false;
        // A file that breaks off plays as far as it goes.
        for frame in frames.map_while(|frame| gallery::shown(frame, whole, self.side)) {
            if send.send(frame).is_err() {
                return false;
            }
            any = true;
        }
        any
    }
}
fn turned(width: u32, height: u32, rgba: Vec<u8>) -> Frame {
    Frame {
        width,
        height,
        rgba,
        delay_ms: (1000. / clip::RATE) as u32,
    }
}
/// The silent video a link's card shows for a picture: its first frame and
/// the film. FFmpeg reads it from a file, so nothing private comes this way.
pub(super) fn video(data: &[u8], side: u32) -> Option<Picture> {
    // `ftyp`, which every MP4 file starts with.
    if data.get(4..8) != Some(b"ftyp") {
        return None;
    }
    let (spool, mut out) = Spool::create().ok()?;
    out.write_all(data).ok()?;
    drop(out);
    let mut first = None;
    clip::turns(spool.path(), side, |w, h, rgba| {
        first = Some(turned(w, h, rgba));
        false
    });
    let first = first?;
    Some(Picture {
        whole: (first.width, first.height),
        frames: vec![first],
        film: Some(Film {
            file: File::Video(Arc::new(spool)),
            side,
        }),
    })
}
/// A film of one frame, over and over.
#[cfg(any(test, feature = "fixtures"))]
pub fn fixture() -> Film {
    const FRAME: &[u8] = b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff\
        \x2c\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0\x3b";
    Film::new(FRAME, ImageFormat::Gif, 480)
}

/// A film as it plays.
pub struct Reel(Receiver<Frame>);
impl Reel {
    /// The next frame: `Empty` while it is not ready, `Disconnected` when
    /// there will be none.
    pub fn take(&self) -> Result<Frame, TryRecvError> {
        self.0.try_recv()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn a_films_thread_ends_with_its_reel() {
        let film = fixture();
        let File::Picture(data, _) = &film.file else {
            unreachable!()
        };
        let patience = Instant::now() + Duration::from_secs(20);
        let until = |done: &dyn Fn() -> bool| {
            while !done() {
                assert!(Instant::now() < patience);
                std::thread::yield_now();
            }
        };
        let reel = film.play();
        // Well into its rounds, each of one frame.
        for _ in 0..5 {
            until(&|| reel.take().is_ok());
        }
        assert_eq!(Arc::strong_count(data), 2);
        drop(reel);
        until(&|| Arc::strong_count(data) == 1);
    }
}
