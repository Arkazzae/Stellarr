//! What a bot sends on its sound connection: messages of Opus packets, and
//! four commands (`sdk/BOT-CONTRACT.md`, section 5, *Playing in a voice
//! channel*).
//!
//! A message is checked whole, as it comes, so nothing of a wrong one is
//! played. What is wrong closes the connection and says why.

use bytes::Bytes;
use serde_json::Value;

/// The largest message, so that what one connection holds in memory is small.
pub const MAX_MESSAGE_BYTES: usize = 64 * 1024;
/// The largest Opus packet of one frame (RFC 6716, section 3.4).
const MAX_PACKET: usize = 1275;

/// What 256 kbit/s are in the 20 ms of one packet.
const BYTES_PER_PACKET: usize = 640;
/// What may be saved up from quieter packets: two seconds of the highest rate.
const MOST_SAVED: usize = 100 * BYTES_PER_PACKET;

/// The highest bit rate, kept over the sound itself and not over the time it
/// takes to send, which a bot is free to do ahead.
#[derive(Debug)]
pub struct Allowance(usize);

impl Default for Allowance {
    fn default() -> Allowance {
        Allowance(MOST_SAVED)
    }
}

impl Allowance {
    fn spend(&mut self, bytes: usize) -> bool {
        self.0 = (self.0 + BYTES_PER_PACKET).min(MOST_SAVED);
        match self.0.checked_sub(bytes) {
            Some(left) => {
                self.0 = left;
                true
            }
            None => false,
        }
    }
}

/// Why a message is refused, which the bot is told as the reason of the close.
pub type Refused = &'static str;

/// Packets that were found good and wait to be handed to the media server,
/// each with its length before it, which is how they are handed over.
#[derive(Debug)]
pub struct Packets {
    bytes: Bytes,
    count: usize,
}

impl Packets {
    pub fn check(message: Bytes, allowance: &mut Allowance) -> Result<Packets, Refused> {
        if message.is_empty() {
            return Err("a message holds at least one packet");
        }
        let mut rest = &message[..];
        let mut count = 0;
        while !rest.is_empty() {
            let packet = rest
                .split_at_checked(2)
                .and_then(|(length, after)| {
                    after.get(..usize::from(u16::from_be_bytes([length[0], length[1]])))
                })
                .ok_or("the lengths of the packets do not fit the message")?;
            if packet.is_empty() || packet.len() > MAX_PACKET {
                return Err("a packet has 1 to 1275 bytes");
            }
            if !is_one_frame_of_20_ms(packet[0]) {
                return Err("a packet is one Opus frame of 20 ms");
            }
            if !allowance.spend(packet.len()) {
                return Err("the sound has more than 256 kbit/s");
            }
            rest = &rest[2 + packet.len()..];
            count += 1;
        }
        Ok(Packets { bytes: message, count })
    }

    pub fn count(&self) -> usize {
        self.count
    }

    /// Takes up to `most` packets from the front: how many, and their bytes.
    pub fn take(&mut self, most: usize) -> (usize, Bytes) {
        let taken = most.min(self.count);
        let mut end = 0;
        for _ in 0..taken {
            end += 2 + usize::from(u16::from_be_bytes([self.bytes[end], self.bytes[end + 1]]));
        }
        self.count -= taken;
        (taken, self.bytes.split_to(end))
    }
}

/// Reads the first byte of an Opus packet (RFC 6716, section 3.1): the frame
/// length its configuration has, and that it says one frame.
fn is_one_frame_of_20_ms(toc: u8) -> bool {
    let config = toc >> 3;
    let of_20_ms = match config {
        // 10, 20, 40 and 60 ms.
        0..=11 => config % 4 == 1,
        // 10 and 20 ms.
        12..=15 => config % 2 == 1,
        // 2.5, 5, 10 and 20 ms.
        _ => config % 4 == 3,
    };
    of_20_ms && toc & 0b11 == 0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Flush,
    Pause,
    Resume,
    End,
}

impl Command {
    pub fn read(text: &[u8]) -> Result<Command, Refused> {
        let said: Option<Value> = serde_json::from_slice(text).ok();
        match said.as_ref().and_then(|said| said.get("type")).and_then(Value::as_str) {
            Some("flush") => Ok(Command::Flush),
            Some("pause") => Ok(Command::Pause),
            Some("resume") => Ok(Command::Resume),
            Some("end") => Ok(Command::End),
            _ => Err("unknown command"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(packets: &[&[u8]]) -> Bytes {
        let mut bytes = Vec::new();
        for packet in packets {
            bytes.extend((packet.len() as u16).to_be_bytes());
            bytes.extend(*packet);
        }
        bytes.into()
    }

    fn check(message: Bytes) -> Result<Packets, Refused> {
        Packets::check(message, &mut Allowance::default())
    }

    #[test]
    fn only_one_frame_of_20_ms_is_a_packet() {
        // The configurations of RFC 6716, table 2, that have frames of 20 ms.
        let of_20_ms = [1, 5, 9, 13, 15, 19, 23, 27, 31];
        for config in 0..32u8 {
            for stereo in [0, 0b100] {
                let toc = config << 3 | stereo;
                assert_eq!(check(message(&[&[toc, 1]])).is_ok(), of_20_ms.contains(&config), "{toc:#010b}");
                for frames in 1..4 {
                    assert!(check(message(&[&[toc | frames, 1]])).is_err());
                }
            }
        }
    }

    #[test]
    fn a_message_is_whole_packets_of_1_to_1275_bytes() {
        let largest = [&[0xfc][..], &[0; 1274]].concat();
        assert!(check(message(&[&[0xfc], &largest])).is_ok());
        let too_large = [&largest[..], &[0]].concat();
        for wrong in [
            message(&[]),
            message(&[&[]]),
            message(&[&too_large]),
            Bytes::from_static(&[0]),
            Bytes::from_static(&[0, 2, 0xfc]),
            Bytes::from_static(&[0, 1, 0xfc, 0]),
        ] {
            assert!(check(wrong.clone()).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn packets_are_taken_from_the_front_with_their_lengths() {
        let mut packets = check(message(&[&[0xfc, 1], &[0xfc], &[0xfc, 3]])).unwrap();
        assert_eq!(packets.take(2), (2, Bytes::from_static(&[0, 2, 0xfc, 1, 0, 1, 0xfc])));
        assert_eq!(packets.take(0), (0, Bytes::new()));
        assert_eq!(packets.take(9), (1, Bytes::from_static(&[0, 2, 0xfc, 3])));
        assert_eq!(packets.count(), 0);
    }

    #[test]
    fn the_rate_is_kept_over_the_sound_and_a_loud_moment_is_let_through() {
        let of = |bytes: usize| message(&[&[&[0xfc][..], &vec![0; bytes - 1]].concat()]);
        let mut allowance = Allowance::default();
        for _ in 0..10_000 {
            assert!(Packets::check(of(640), &mut allowance).is_ok());
        }
        // The largest packets there are, 510 kbit/s, last for almost two
        // seconds.
        let loud = (0..).take_while(|_| Packets::check(of(1275), &mut allowance).is_ok()).count();
        assert_eq!(loud, 99);
    }

    #[test]
    fn a_command_is_one_of_four() {
        assert_eq!(Command::read(br#"{"type":"end","more":1}"#), Ok(Command::End));
        for wrong in ["", "end", "[]", "{}", r#"{"type":"stop"}"#, r#"{"type":1}"#] {
            assert!(Command::read(wrong.as_bytes()).is_err(), "{wrong}");
        }
    }
}
