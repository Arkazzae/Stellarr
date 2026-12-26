//! The connection that feeds one source: an HTTP request on the control API
//! that turns into a stream of its own.
//!
//! It is the cheapest way over loopback there is for packets that come 50 a
//! second: no request, no JSON and no reply for each. The client writes a
//! two-byte big-endian number, then as many bytes of one Opus packet, or one
//! of the four numbers that say something else. The media server writes 16
//! bytes whenever the level is told: how many packets and ends are gone, and
//! how many of them were ends, each as a 64-bit big-endian number.
//!
//! The client may have at most [`MAX_SOURCE_ITEMS`] packets and ends under
//! way that it has not been told are gone. The media server never stops
//! reading, so a flush is not kept waiting behind the sound it is to drop.
//!
//! [`MAX_SOURCE_ITEMS`]: crate::core::MAX_SOURCE_ITEMS

use hyper::upgrade::OnUpgrade;
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::watch;
use tracing::{debug, warn};

use crate::core::{Level, MAX_OPUS_PACKET, SourceInput};
use crate::http::{AppState, call};

/// What the request asks to be upgraded to.
pub const PROTOCOL: &str = "stellarr-source";

const END: u16 = 0xff01;
const FLUSH: u16 = 0xff02;
const PAUSE: u16 = 0xff03;
const RESUME: u16 = 0xff04;

/// Serves the connection of an attached source, and ends the source with it.
pub(crate) async fn serve(
    state: AppState,
    source_id: String,
    upgrade: OnUpgrade,
    levels: watch::Receiver<Level>,
) {
    match upgrade.await {
        Ok(stream) => {
            if let Err(error) = exchange(&state, &source_id, TokioIo::new(stream), levels).await {
                warn!(source = %source_id, %error, "a source's connection failed");
            }
        }
        Err(error) => debug!(source = %source_id, %error, "a source's connection never began"),
    }
    let _ = call(&state, move |core, now| core.delete_source(now, &source_id)).await;
}

async fn exchange(
    state: &AppState,
    source_id: &str,
    stream: impl tokio::io::AsyncRead + tokio::io::AsyncWrite,
    mut levels: watch::Receiver<Level>,
) -> Result<(), String> {
    let (mut reader, mut writer) = tokio::io::split(stream);
    let mut held = Vec::with_capacity(8 * 1024);
    loop {
        tokio::select! {
            read = reader.read_buf(&mut held) => {
                if read.map_err(|e| e.to_string())? == 0 {
                    return Ok(());
                }
                let input = parse(&mut held)?;
                if input.is_empty() {
                    continue;
                }
                let id = source_id.to_string();
                match call(state, move |core, now| core.feed_source(now, &id, input)).await {
                    Ok(Ok(())) => {}
                    Ok(Err(refused)) => return Err(refused.detail()),
                    Err(_) => return Ok(()),
                }
            }
            changed = levels.changed() => {
                // The source is gone, and the level with it.
                if changed.is_err() {
                    return Ok(());
                }
                let Level { gone, ended } = *levels.borrow_and_update();
                let mut told = [0; 16];
                told[..8].copy_from_slice(&gone.to_be_bytes());
                told[8..].copy_from_slice(&ended.to_be_bytes());
                writer.write_all(&told).await.map_err(|e| e.to_string())?;
            }
        }
    }
}

/// Takes every whole piece out of `held`.
fn parse(held: &mut Vec<u8>) -> Result<Vec<SourceInput>, String> {
    let mut input = Vec::new();
    let mut at = 0;
    while let Some(&[high, low]) = held.get(at..at + 2) {
        let number = u16::from_be_bytes([high, low]);
        let length = match number {
            END | FLUSH | PAUSE | RESUME => 0,
            n if (1..=MAX_OPUS_PACKET).contains(&usize::from(n)) => usize::from(n),
            n => return Err(format!("{n:#06x} is neither a length nor a command")),
        };
        let Some(packet) = held.get(at + 2..at + 2 + length) else {
            break;
        };
        input.push(match number {
            END => SourceInput::End,
            FLUSH => SourceInput::Flush,
            PAUSE => SourceInput::Pause,
            RESUME => SourceInput::Resume,
            _ => SourceInput::Packet(packet.to_vec()),
        });
        at += 2 + length;
    }
    held.drain(..at);
    Ok(input)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_pieces_are_taken_and_the_rest_waits() {
        let mut held = vec![0, 2, 7, 8, 0xff, 1, 0, 3, 1];
        assert_eq!(
            parse(&mut held),
            Ok(vec![SourceInput::Packet(vec![7, 8]), SourceInput::End])
        );
        assert_eq!(held, [0, 3, 1]);
        assert_eq!(parse(&mut held), Ok(vec![]));
        held.extend([2, 3, 0xff, 2, 0xff, 3, 0xff, 4, 0]);
        assert_eq!(
            parse(&mut held),
            Ok(vec![
                SourceInput::Packet(vec![1, 2, 3]),
                SourceInput::Flush,
                SourceInput::Pause,
                SourceInput::Resume,
            ])
        );
        assert_eq!(held, [0]);
    }

    #[test]
    fn a_number_that_means_nothing_is_refused() {
        for wrong in [0u16, 1276, 0xff00, 0xff05] {
            assert!(parse(&mut wrong.to_be_bytes().to_vec()).is_err(), "{wrong}");
        }
    }
}
