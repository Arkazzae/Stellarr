//! An Opus stream as its head describes it, out as left and right at 48 kHz.
use super::{
    super::sound::{Pair, VORBIS, mixdown},
    *,
};
use audiopus_sys as ffi;
use std::ptr::NonNull;

/// The most a packet holds, 120 ms.
const MOST: usize = 5760;

enum Codec {
    /// One channel plays on both sides.
    Plain(opus::Decoder),
    Surround(Surround),
}
pub(super) struct Stream {
    codec: Codec,
    /// How much of the start the encoder asks to leave out.
    pub skip: usize,
    channels: usize,
    samples: Vec<f32>,
    pairs: Vec<Pair>,
}
impl Stream {
    /// By an `OpusHead`: one or two channels, or up to eight in Vorbis
    /// order (RFC 7845, mapping families 0 and 1).
    pub fn open(head: &[u8]) -> ResultWire<Self> {
        if head.len() < 19 || !head.starts_with(b"OpusHead\x01") {
            return Err(INVALID);
        }
        let channels = usize::from(head[9]);
        let codec = match (head[18], channels, head.len()) {
            (0, 1 | 2, 19) => {
                Codec::Plain(opus::Decoder::new(48000, opus::Channels::Stereo).map_err(|_| DEVICE)?)
            }
            (1, 1..=8, len) if len == 21 + channels => {
                Codec::Surround(Surround::new(head[19], head[20], &head[21..])?)
            }
            _ => return Err(INVALID),
        };
        let channels = match codec {
            Codec::Plain(_) => 2,
            Codec::Surround(_) => channels,
        };
        Ok(Self {
            codec,
            skip: usize::from(u16::from_le_bytes([head[10], head[11]])),
            channels,
            samples: vec![0.; MOST * channels],
            pairs: Vec::with_capacity(MOST),
        })
    }
    /// A packet's sound, good until the next one.
    pub fn decode(&mut self, packet: &[u8]) -> ResultWire<&[Pair]> {
        let n = match &mut self.codec {
            Codec::Plain(codec) => codec
                .decode_float(packet, &mut self.samples, false)
                .map_err(|_| INVALID)?,
            Codec::Surround(codec) => codec.decode(packet, &mut self.samples)?,
        };
        self.pairs.clear();
        let samples = &self.samples[..n * self.channels];
        mixdown(VORBIS[self.channels - 1], samples, &mut self.pairs);
        Ok(&self.pairs)
    }
}

/// libopus's decoder for several streams in one packet, which the `opus`
/// crate leaves out.
struct Surround {
    codec: NonNull<ffi::OpusMSDecoder>,
    channels: usize,
}
impl Surround {
    /// `mapping` says which decoded channel each one plays.
    fn new(streams: u8, coupled: u8, mapping: &[u8]) -> ResultWire<Self> {
        let channels = mapping.len();
        let mut error = 0;
        // SAFETY: `mapping` holds the `channels` bytes the call reads, and
        // it checks the counts and the mapping itself.
        let codec = unsafe {
            ffi::opus_multistream_decoder_create(
                48000,
                channels as i32,
                streams.into(),
                coupled.into(),
                mapping.as_ptr(),
                &mut error,
            )
        };
        let codec = NonNull::new(codec).ok_or(INVALID)?;
        Ok(Self { codec, channels })
    }
    /// Samples in each channel of the packet, interleaved in `out`.
    fn decode(&mut self, packet: &[u8], out: &mut [f32]) -> ResultWire<usize> {
        let most = (out.len() / self.channels) as i32;
        let len = i32::try_from(packet.len()).map_err(|_| INVALID)?;
        // SAFETY: the decoder is open until dropped, `packet` holds `len`
        // bytes and `out` has room for `most` samples in every channel.
        let n = unsafe {
            ffi::opus_multistream_decode_float(
                self.codec.as_ptr(),
                packet.as_ptr(),
                len,
                out.as_mut_ptr(),
                most,
                0,
            )
        };
        usize::try_from(n).map_err(|_| INVALID)
    }
}
impl Drop for Surround {
    fn drop(&mut self) {
        // SAFETY: made by `opus_multistream_decoder_create`, once.
        unsafe { ffi::opus_multistream_decoder_destroy(self.codec.as_ptr()) }
    }
}
