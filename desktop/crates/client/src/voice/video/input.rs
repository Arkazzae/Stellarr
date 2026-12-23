//! What FFmpeg plays: a file on this disk, or one that is in memory alone.
//! What comes out of an encrypted conversation is the second: it is handed
//! to FFmpeg over its standard input and never becomes a file. It is laid
//! out so that FFmpeg only has to read on: what says how the file is made
//! first, and then what plays.
use super::clip::Spool;
use crate::media::layout::{Laid, Piece, mp4, webm};
use std::{
    io::{Cursor, Read, Seek, Write},
    path::PathBuf,
    process::{ChildStdin, Command, Stdio},
    sync::Arc,
    thread,
};

type ResultWire<T> = Result<T, &'static str>;

#[derive(Clone)]
pub enum Input {
    File(Arc<Spool>),
    Memory(Arc<[u8]>),
}

/// From a pipe FFmpeg reads on from where it is and has decoded what lies
/// before the wanted second to find it. Past this many seconds an MP4 is
/// asked to skip there by its index instead, which it cannot do for a
/// second it has already read by then.
const SKIP: f64 = 30.;

impl Input {
    /// Finds out how to play it from `from` seconds on.
    pub(super) fn open(&self, from: Option<f64>) -> Opened {
        match self {
            Self::File(spool) => Opened {
                given: Given::File(spool.path().into()),
                from,
                skips: true,
                probed: None,
            },
            Self::Memory(bytes) => {
                let all = Cursor::new(bytes.clone());
                Opened::pipe(all, bytes.len() as u64, from)
            }
        }
    }
}

/// A file as one FFmpeg is given it.
pub(super) struct Opened {
    given: Given,
    /// The second of what it is given to play from.
    from: Option<f64>,
    /// Whether it goes there by the file's index.
    skips: bool,
    /// How much it may look at before that.
    probed: Option<u64>,
}
enum Given {
    File(PathBuf),
    Pipe(Box<dyn Read + Send>),
}
impl Opened {
    fn pipe(mut file: impl Read + Seek + Send + 'static, size: u64, from: Option<f64>) -> Self {
        let from = from.filter(|from| *from > 0.);
        let at = from.unwrap_or(0.);
        let film = mp4::is(&mut file).unwrap_or(false);
        let far = film && at >= SKIP;
        let (pieces, from, skips, probed) =
            if film && let Ok(Some(plan)) = mp4::plan(&mut file, size, at, |_| u64::MAX) {
                (plan.pieces, from, far || plan.cut.is_some(), plan.cut)
            } else if !film
                && at > 0.
                && let Ok(Some(jump)) = webm::jump(&mut file, size, at)
            {
                (jump.pieces, Some(at - jump.at), false, None)
            } else {
                // What cannot be read here goes to FFmpeg as it is.
                (vec![Piece::Part(0..size)], from, far, None)
            };
        Self {
            given: Given::Pipe(Box::new(Laid::new(file, pieces))),
            from,
            skips,
            probed,
        }
    }
    /// Names the file to `cmd`.
    pub fn name(&self, cmd: &mut Command) {
        let from = self.from.map(|from| format!("{from:.3}"));
        let seek = |cmd: &mut Command, on: bool| {
            if let Some(from) = from.as_ref().filter(|_| on) {
                cmd.args(["-ss", from]);
            }
        };
        if let Some(probed) = self.probed {
            // Nor is there a need to measure how many pictures a second.
            cmd.args(["-probesize", &probed.to_string()]).args([
                "-analyzeduration",
                "1000000",
                "-fpsprobesize",
                "0",
            ]);
        }
        seek(cmd, self.skips);
        match &self.given {
            Given::File(path) => {
                cmd.arg("-i").arg(path);
            }
            // What names other files or addresses opens none of them.
            Given::Pipe(_) => {
                cmd.args(["-protocol_whitelist", "pipe", "-i", "pipe:0"])
                    .stdin(Stdio::piped());
            }
        }
        seek(cmd, !self.skips);
    }
    /// Gives the FFmpeg started with it the file. One that ends before it
    /// read everything, as a stopped one does, ends this as well.
    pub fn pour(self, to: Option<ChildStdin>) -> ResultWire<()> {
        let (Given::Pipe(mut file), Some(mut to)) = (self.given, to) else {
            return Ok(());
        };
        let pour = move || {
            let mut block = vec![0; 64 * 1024];
            while let Ok(n @ 1..) = file.read(&mut block) {
                if to.write_all(&block[..n]).is_err() {
                    break;
                }
            }
        };
        let thread = thread::Builder::new().name("media-in".into()).spawn(pour);
        thread.map(drop).map_err(|_| super::ERROR)
    }
}

#[cfg(test)]
mod tests;
