//! A moving picture too long to keep unpacked. Its file stays packed, and
//! while somebody draws it a thread unpacks it a little ahead of what is on
//! show, one round after another.
use super::gallery::{self, Frame};
use image::ImageFormat;
use std::sync::{
    Arc,
    mpsc::{Receiver, SyncSender, TryRecvError, sync_channel},
};

/// Frames unpacked ahead of the one on show.
const AHEAD: usize = 2;

#[derive(Clone)]
pub struct Film {
    data: Arc<[u8]>,
    format: ImageFormat,
    side: u32,
}
impl Film {
    /// `data`, whose frames are shown at most `side` px along either edge.
    pub(super) fn new(data: &[u8], format: ImageFormat, side: u32) -> Self {
        Self {
            data: data.into(),
            format,
            side,
        }
    }
    pub(super) fn size(&self) -> usize {
        self.data.len()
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
        let Some((frames, whole)) = gallery::composed(&self.data, self.format) else {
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
/// A film as it plays.
pub struct Reel(Receiver<Frame>);
impl Reel {
    /// The next frame: `Empty` while it is not ready, `Disconnected` when
    /// there will be none.
    pub fn take(&self) -> Result<Frame, TryRecvError> {
        self.0.try_recv()
    }
}
