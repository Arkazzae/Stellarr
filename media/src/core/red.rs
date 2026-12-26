//! Redundant audio (RED, RFC 2198) as browsers send their voice in it: every
//! packet carries the frame before it again, ahead of its own, so a receiver
//! fills a lost packet from the next one without asking for it again.
//!
//! The media server never decodes a frame. It reads where the frames of a
//! payload lie, rewrites the payload type each frame is labelled with when
//! the receiver numbers Opus differently from the publisher, and cuts out the
//! newest frame for a receiver that gets no redundancy.

/// Browsers carry one older frame, a few at most. libwebrtc's own receiver
/// gives up past 32, and so does this: a payload refused here is a voice
/// fallen silent, so the bound is no tighter than the browsers' own.
const MAX_REDUNDANT: usize = 32;

/// A redundant block's header: F bit, payload type, 14-bit timestamp offset
/// and 10-bit length. The primary's header is its first byte alone.
const HEADER: usize = 4;
const FOLLOWS: u8 = 0x80;

/// Where the frames of one RED payload lie.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Red {
    /// How many older frames come before the newest.
    redundant: usize,
    /// Where the newest frame starts: everything before it is headers and
    /// older frames.
    primary: usize,
}

impl Red {
    /// Reads the headers of `payload`. `None` when they do not add up, or
    /// when a block is of another codec than the Opus `pt` they wrap, which
    /// no browser sends and no receiver could be given as Opus. An empty
    /// payload is padding, which never comes this far.
    pub fn parse(payload: &[u8], pt: u8) -> Option<Red> {
        let mut at = 0;
        let mut redundant = 0;
        let mut older = 0;
        loop {
            let first = *payload.get(at)?;
            if first & !FOLLOWS != pt {
                return None;
            }
            if first & FOLLOWS == 0 {
                at += 1;
                break;
            }
            redundant += 1;
            if redundant > MAX_REDUNDANT {
                return None;
            }
            let header = payload.get(at..at + HEADER)?;
            older += (usize::from(header[2] & 0x03) << 8) | usize::from(header[3]);
            at += HEADER;
        }
        let primary = at + older;
        (primary <= payload.len()).then_some(Red { redundant, primary })
    }

    /// Puts `older`, the frame `offset` ticks before it, in front of
    /// `newest`. `None` when the two make a payload longer than `max`, or the
    /// header has no room for the older one's length.
    pub fn join(
        older: &[u8],
        newest: &[u8],
        pt: u8,
        offset: u32,
        max: usize,
    ) -> Option<(Vec<u8>, Red)> {
        let primary = HEADER + 1 + older.len();
        if older.len() >= 1 << 10 || primary + newest.len() > max {
            return None;
        }
        let mut out = Vec::with_capacity(primary + newest.len());
        let word = (offset << 10) | older.len() as u32;
        out.push(FOLLOWS | pt);
        out.extend_from_slice(&word.to_be_bytes()[1..]);
        out.push(pt);
        out.extend_from_slice(older);
        out.extend_from_slice(newest);
        let red = Red {
            redundant: 1,
            primary,
        };
        Some((out, red))
    }

    /// The newest frame, as plain Opus.
    pub fn primary<'a>(&self, payload: &'a [u8]) -> &'a [u8] {
        &payload[self.primary..]
    }

    /// The bytes the redundancy adds to the newest frame.
    pub fn overhead(&self) -> usize {
        self.primary
    }

    /// A copy of `payload` with every block labelled `pt`.
    pub fn relabelled(&self, payload: &[u8], pt: u8) -> Vec<u8> {
        let mut out = payload.to_vec();
        for block in 0..=self.redundant {
            let first = &mut out[block * HEADER];
            *first = (*first & FOLLOWS) | (pt & !FOLLOWS);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPUS: u8 = 111;

    /// A RED payload of `older` frames, oldest first, and `newest`, all
    /// labelled `pt`.
    fn red(pt: u8, older: &[&[u8]], newest: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for (i, frame) in older.iter().enumerate() {
            let offset = 960 * (older.len() - i) as u32;
            let len = frame.len() as u32;
            out.push(FOLLOWS | pt);
            out.push((offset >> 6) as u8);
            out.push((((offset & 0x3f) << 2) | (len >> 8)) as u8);
            out.push(len as u8);
        }
        out.push(pt);
        for frame in older {
            out.extend_from_slice(frame);
        }
        out.extend_from_slice(newest);
        out
    }

    #[test]
    fn the_newest_frame_is_found_behind_the_older_ones() {
        let payload = red(OPUS, &[&[1, 2, 3], &[4, 5]], &[6, 7, 8, 9]);
        let parsed = Red::parse(&payload, OPUS).unwrap();
        assert_eq!(parsed.primary(&payload), &[6, 7, 8, 9]);
        assert_eq!(parsed.overhead(), payload.len() - 4);

        // A frame of 300 bytes needs the length's two high bits.
        let long = vec![7u8; 300];
        let payload = red(OPUS, &[&long], &[1]);
        assert_eq!(Red::parse(&payload, OPUS).unwrap().primary(&payload), &[1]);
    }

    #[test]
    fn a_payload_with_no_older_frame_is_its_header_and_the_frame() {
        let payload = red(OPUS, &[], &[9, 9]);
        let parsed = Red::parse(&payload, OPUS).unwrap();
        assert_eq!(parsed.primary(&payload), &[9, 9]);
        assert_eq!(parsed.overhead(), 1);
    }

    #[test]
    fn relabelling_changes_every_header_and_nothing_else() {
        let payload = red(OPUS, &[&[1, 2, 3], &[4, 5]], &[6, 7]);
        let parsed = Red::parse(&payload, OPUS).unwrap();
        let relabelled = parsed.relabelled(&payload, 109);
        assert_eq!(relabelled, red(109, &[&[1, 2, 3], &[4, 5]], &[6, 7]));
        assert_eq!(
            Red::parse(&relabelled, 109).unwrap().primary(&relabelled),
            &[6, 7]
        );
    }

    #[test]
    fn a_joined_payload_reads_back_as_its_two_frames() {
        let older = vec![7u8; 300];
        let (payload, joined) = Red::join(&older, &[1, 2], OPUS, 960, 1200).unwrap();
        assert_eq!(payload, red(OPUS, &[&older], &[1, 2]));
        assert_eq!(Red::parse(&payload, OPUS), Some(joined));
        assert_eq!(joined.primary(&payload), &[1, 2]);
        // Too long together, and too long for the header's ten bits.
        assert_eq!(Red::join(&older, &[0; 896], OPUS, 960, 1200), None);
        assert_eq!(Red::join(&[0; 1024], &[0; 2], OPUS, 960, 9000), None);
    }

    #[test]
    fn payloads_that_do_not_add_up_are_refused() {
        // Nothing at all, or headers that never end.
        assert_eq!(Red::parse(&[], OPUS), None);
        assert_eq!(Red::parse(&[FOLLOWS | OPUS, 0, 0], OPUS), None);
        // An older frame longer than what follows.
        let mut payload = red(OPUS, &[&[1, 2, 3]], &[]);
        payload.truncate(payload.len() - 1);
        assert_eq!(Red::parse(&payload, OPUS), None);
        // A block of another codec.
        assert_eq!(Red::parse(&red(OPUS, &[&[1]], &[2]), 109), None);
        let mut mixed = red(OPUS, &[&[1]], &[2]);
        mixed[0] = FOLLOWS | 13;
        assert_eq!(Red::parse(&mixed, OPUS), None);
        // More older frames than a browser sends.
        let frames: Vec<&[u8]> = vec![&[1]; MAX_REDUNDANT + 1];
        assert_eq!(Red::parse(&red(OPUS, &frames, &[2]), OPUS), None);
        let frames: Vec<&[u8]> = vec![&[1]; MAX_REDUNDANT];
        assert!(Red::parse(&red(OPUS, &frames, &[2]), OPUS).is_some());
    }
}
