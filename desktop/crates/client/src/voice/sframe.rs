//! Wire-compatible with web/src/stellarr/lib/voice/e2ee/sframe.ts. A call
//! holds the epochs it was given and sends under one of them. A frame names
//! its epoch by the top 16 bits of its key id (sframe.ts 49–60), so frames
//! under an epoch given before still open once the senders moved on. No
//! authenticated frame ever falls back to the unencrypted codec path after
//! an error.
use super::*;
use ring::{
    aead, hkdf,
    rand::{SecureRandom, SystemRandom},
};
use str0m::format::Codec;
use zeroize::Zeroizing;

const MAX_COUNTER: u64 = (1 << 53) - 1;
const TAG: usize = 16;
const KEY_LIMIT: usize = 128;
// Epochs one call holds. None is ever let go, so a receive key and its replay
// window outlive every switch; a call given more keeps sending under what it
// has.
const EPOCHS: usize = 16;
const RATE: u8 = 32;
// Nothing opened for this long when a frame is dropped: the section is
// failing (frameWorker.ts 111).
const FAILING: Duration = Duration::from_secs(1);

struct Material;
impl hkdf::KeyType for Material {
    fn len(&self) -> usize {
        44
    }
}

struct FrameKey {
    aes: aead::LessSafeKey,
    salt: Zeroizing<[u8; 12]>,
}
impl FrameKey {
    fn nonce(&self, counter: u64) -> aead::Nonce {
        let mut bytes = *self.salt;
        for (byte, x) in bytes[4..].iter_mut().zip(counter.to_be_bytes()) {
            *byte ^= x;
        }
        aead::Nonce::assume_unique_for_key(bytes)
    }
}
struct Context {
    prk: hkdf::Prk,
    epoch: String,
    sequence: u64,
}
impl Context {
    fn new(base: &[u8], epoch: &str, sequence: u64) -> Self {
        Self {
            prk: hkdf::Salt::new(hkdf::HKDF_SHA256, epoch.as_bytes()).extract(base),
            epoch: epoch.into(),
            sequence,
        }
    }
    // The 16 bits of the sequence a key id carries.
    fn named(&self) -> u16 {
        self.sequence as u16
    }
    fn derive(&self, room: &str, user: &str, id: u64) -> ResultWire<FrameKey> {
        let info = format!("stellarr/e2ee/call/v1|{room}|{user}|{id:016x}");
        let mut key = Zeroizing::new([0u8; 44]);
        self.prk
            .expand(&[info.as_bytes()], Material)
            .map_err(|_| INVALID)?
            .fill(&mut key[..])
            .map_err(|_| INVALID)?;
        let aes = aead::UnboundKey::new(&aead::AES_256_GCM, &key[..32]).map_err(|_| INVALID)?;
        Ok(FrameKey {
            aes: aead::LessSafeKey::new(aes),
            salt: Zeroizing::new(key[32..].try_into().unwrap()),
        })
    }
}
struct Sender {
    id: u64,
    key: FrameKey,
    counter: u64,
}

fn prefix(codec: Codec, data: &[u8]) -> Option<usize> {
    match codec {
        Codec::Opus | Codec::Vp9 => Some(0),
        Codec::Vp8 => Some(if data.first()? & 1 == 0 { 10 } else { 3 }),
        _ => None,
    }
}
// In each half of the config byte values 0..7 are inline. Otherwise
// encode an 8..15 length nibble followed by a minimal big-endian integer.
fn number(bytes: &mut Vec<u8>, n: u64) -> u8 {
    if n < 8 {
        return n as u8;
    }
    let start = n.leading_zeros() as usize / 8;
    bytes.extend_from_slice(&n.to_be_bytes()[start..]);
    15 - start as u8
}
fn parse(bytes: &[u8], at: &mut usize, n: u8) -> Option<u64> {
    if n < 8 {
        return Some(n.into());
    }
    let end = *at + usize::from(n - 7);
    let slice = bytes.get(*at..end)?;
    let value = slice.iter().fold(0u64, |acc, b| (acc << 8) | u64::from(*b));
    *at = end;
    (slice[0] != 0 && value >= 8).then_some(value)
}
impl Sender {
    fn seal(&mut self, codec: Codec, mut data: Vec<u8>) -> ResultWire<Vec<u8>> {
        let clear = prefix(codec, &data).ok_or(INVALID)?;
        let count = self.counter;
        if count > MAX_COUNTER || clear > data.len() {
            return Err(INVALID);
        }
        self.counter += 1;
        let mut head = Vec::with_capacity(data.len() + 44);
        head.extend_from_slice(&data[..clear]);
        head.push(0);
        let hi = number(&mut head, self.id);
        let lo = number(&mut head, count);
        head[clear] = hi << 4 | lo;
        head.push(clear as u8);
        let tag = self
            .key
            .aes
            .seal_in_place_separate_tag(
                self.key.nonce(count),
                aead::Aad::from(&head),
                &mut data[clear..],
            )
            .map_err(|_| INVALID)?;
        head.pop();
        head.extend_from_slice(&data[clear..]);
        head.extend_from_slice(tag.as_ref());
        head.push(clear as u8);
        Ok(head)
    }
}
#[derive(Default)]
struct Replay {
    newest: u64,
    seen: u128,
}
impl Replay {
    fn accepts(&self, count: u64) -> bool {
        count > self.newest
            || (self.newest - count < 128 && self.seen & (1u128 << (self.newest - count)) == 0)
    }
    fn commit(&mut self, count: u64) {
        if count > self.newest {
            let shift = count - self.newest;
            self.seen = if shift >= 128 { 0 } else { self.seen << shift };
            self.newest = count;
        }
        self.seen |= 1u128 << (self.newest - count);
    }
}
/// Why a frame did not open.
enum Refused {
    /// It came before, which is no sign that anything is broken.
    Repeated,
    Broken,
}
use Refused::{Broken, Repeated};
/// How the frames of one section have been opening.
#[derive(Default)]
struct Section {
    opened: Option<Instant>,
    failing: bool,
}
impl Section {
    fn note(&mut self, refused: Option<&Refused>, now: Instant) {
        match refused {
            None => (self.opened, self.failing) = (Some(now), false),
            Some(Repeated) => {}
            Some(Broken) => {
                self.failing |= self.opened.is_none_or(|t| now - t >= FAILING);
            }
        }
    }
}
/// What a section carries by the media server's list: sound or pictures, and
/// of which of the other person's streams.
type Carried = (String, String);
struct ReceiveKey {
    key: FrameKey,
    /// The only stream it opens; none yet after a new session.
    stream: Option<Carried>,
    codec: Codec,
    replay: Replay,
}
// One sender per track, each under a key id of its own: the epoch's 16 bits
// and random bytes, fresh for every epoch, so a counter never starts again
// under a key (frameWorker.ts 189–206).
fn senders(ctx: &Context, room: &str, me: &str) -> ResultWire<[Sender; 4]> {
    let mut used = std::collections::HashSet::new();
    let mut fresh = || -> ResultWire<Sender> {
        let mut bytes = [0u8; 8];
        bytes[..2].copy_from_slice(&ctx.named().to_be_bytes());
        SystemRandom::new()
            .fill(&mut bytes[2..])
            .map_err(|_| INVALID)?;
        let id = u64::from_be_bytes(bytes);
        if !used.insert(id) {
            return Err(INVALID);
        }
        Ok(Sender {
            id,
            key: ctx.derive(room, me, id)?,
            counter: 0,
        })
    };
    Ok([fresh()?, fresh()?, fresh()?, fresh()?])
}
pub(crate) struct Session {
    room: String,
    epochs: Vec<Context>,
    // The full sequence of the epoch senders seal under.
    sending: u64,
    peer: String,
    pub(super) local_id: String,
    bindings: HashMap<String, Carried>,
    send: [Sender; 4],
    recv: HashMap<u64, ReceiveKey>,
    sections: HashMap<String, Section>,
    remaining: u8,
    refill: Instant,
    // The 16 bits of epochs frames named that this call does not hold, for
    // the call to look them up.
    missing: Vec<u16>,
}
impl Session {
    pub(crate) fn new(
        base: &[u8],
        epoch: &str,
        sequence: u64,
        room: &str,
        me: &str,
        peer: &str,
    ) -> ResultWire<Self> {
        let ctx = Context::new(base, epoch, sequence);
        let send = senders(&ctx, room, me)?;
        Ok(Self {
            room: room.into(),
            epochs: vec![ctx],
            sending: sequence,
            peer: peer.into(),
            local_id: me.into(),
            bindings: HashMap::new(),
            send,
            recv: HashMap::new(),
            sections: HashMap::new(),
            remaining: RATE,
            refill: Instant::now(),
            missing: Vec::new(),
        })
    }
    /// Holds another epoch of the conversation, as the web's worker is given
    /// one (callCrypto.ts 212–217): frames that name it open from now on,
    /// and the senders can move to it. One held already changes nothing; one
    /// whose 16 bits another epoch held here took, or one past the limit, is
    /// refused.
    pub(crate) fn give(&mut self, base: &[u8], epoch: &str, sequence: u64) -> ResultWire<()> {
        let named = sequence as u16;
        if let Some(held) = self.epochs.iter().find(|c| c.named() == named) {
            return if held.sequence == sequence && held.epoch == epoch {
                Ok(())
            } else {
                Err(INVALID)
            };
        }
        if self.epochs.len() >= EPOCHS {
            return Err(INVALID);
        }
        self.epochs.push(Context::new(base, epoch, sequence));
        Ok(())
    }
    /// Moves every sender to a held epoch under new key ids, only ever
    /// forward (callCrypto.ts 237–243). Whether the senders moved.
    pub(crate) fn switch(&mut self, sequence: u64) -> ResultWire<bool> {
        if sequence <= self.sending {
            return Ok(false);
        }
        let ctx = (self.epochs.iter())
            .find(|c| c.sequence == sequence)
            .ok_or(INVALID)?;
        self.send = senders(ctx, &self.room, &self.local_id)?;
        self.sending = sequence;
        Ok(true)
    }
    /// The full sequence of the epoch the senders seal under.
    pub(crate) fn sending(&self) -> u64 {
        self.sending
    }
    /// The 16 bits of the epochs frames named since the last call that this
    /// call does not hold, as the web's frame worker asks for each
    /// (callCrypto.ts 253–255).
    pub(crate) fn take_missing(&mut self) -> Vec<u16> {
        std::mem::take(&mut self.missing)
    }
    /// Takes the media server's list of what each section carries.
    ///
    /// A section that came free carries something else the next time, and a
    /// camera turned off and on may come back on another. So a key is pinned
    /// to the stream its frames came in and not to the section: its replay
    /// window goes where the stream goes, and it opens no other stream. A key
    /// whose stream is gone from the list is pinned again by its next frame,
    /// for the web may send another stream under it.
    pub fn bind(&mut self, tracks: &[Value]) -> ResultWire<()> {
        let mut bindings = HashMap::new();
        for track in tracks {
            if track["userId"] != self.peer {
                return Err(LOST);
            }
            let mid = track["mid"].as_str().ok_or(INVALID)?;
            let kind = track["kind"].as_str().ok_or(INVALID)?;
            let stream = track["streamId"].as_str().ok_or(INVALID)?;
            if mid.is_empty() || stream.is_empty() || !matches!(kind, "audio" | "video") {
                return Err(INVALID);
            }
            let carried = (kind.to_owned(), stream.to_owned());
            if bindings.insert(mid.to_owned(), carried).is_some() {
                return Err(INVALID);
            }
        }
        if bindings.len() > 64 {
            return Err(LOST);
        }
        // What a section carries now starts with nothing against it.
        self.sections.retain(|mid, _| {
            bindings.contains_key(mid) && bindings.get(mid) == self.bindings.get(mid)
        });
        for key in self.recv.values_mut() {
            key.stream
                .take_if(|stream| !bindings.values().any(|b| b == stream));
        }
        self.bindings = bindings;
        Ok(())
    }
    /// A new media session names its sections afresh: what each carried
    /// on the last one binds nothing on this one, and a key frames opened
    /// under there is pinned again by its next frame, as the web's keys never
    /// were (frameWorker.ts 291). The senders' counters, the replay windows
    /// and the epochs go on.
    pub fn unbind(&mut self) {
        self.bindings.clear();
        self.sections.clear();
        for key in self.recv.values_mut() {
            key.stream = None
        }
    }
    /// What the next frame of a track is sealed under: its key id and the
    /// counter, which together must never come again.
    #[cfg(test)]
    pub fn next(&self, track: usize) -> (u64, u64) {
        (self.send[track].id, self.send[track].counter)
    }
    pub fn seal(&mut self, track: usize, codec: Codec, data: Vec<u8>) -> ResultWire<Vec<u8>> {
        self.send.get_mut(track).ok_or(INVALID)?.seal(codec, data)
    }
    /// Whether nothing of what comes on this section opens now
    /// (callCrypto.ts 172).
    pub fn failing(&self, mid: &str) -> bool {
        self.sections.get(mid).is_some_and(|s| s.failing)
    }
    /// Opens a frame that came on a section. One from a section the media
    /// server no longer lists is what was still on its way, and says nothing.
    pub fn open(&mut self, mid: &str, user: &str, codec: Codec, data: &[u8]) -> Option<Vec<u8>> {
        let carried = self.bindings.get(mid)?.clone();
        let opened = self.unseal(carried, user, codec, data);
        let now = Instant::now();
        if let Some(section) = self.sections.get_mut(mid) {
            section.note(opened.as_ref().err(), now)
        } else {
            let mut section = Section::default();
            section.note(opened.as_ref().err(), now);
            self.sections.insert(mid.to_owned(), section);
        }
        opened.ok()
    }
    fn unseal(
        &mut self,
        carried: Carried,
        user: &str,
        codec: Codec,
        data: &[u8],
    ) -> Result<Vec<u8>, Refused> {
        let (&len, body) = data.split_last().ok_or(Broken)?;
        if user != self.peer || len > 10 || data.len() > 2 * 1024 * 1024 + 44 {
            return Err(Broken);
        }
        let clear = usize::from(len);
        let header = (body.len().checked_sub(TAG))
            .and_then(|end| body.get(..end))
            .ok_or(Broken)?;
        let config = *header.get(clear).ok_or(Broken)?;
        let mut end = clear + 1;
        let id = parse(header, &mut end, config >> 4).ok_or(Broken)?;
        let counter = parse(header, &mut end, config & 15).ok_or(Broken)?;
        if counter > MAX_COUNTER {
            return Err(Broken);
        }
        let pending = if let Some(existing) = self.recv.get(&id) {
            let stream = existing.stream.as_ref().is_none_or(|s| *s == carried);
            if !stream || existing.codec != codec {
                return Err(Broken);
            }
            if !existing.replay.accepts(counter) {
                return Err(Repeated);
            }
            None
        } else {
            if self.refill.elapsed() >= Duration::from_secs(1) {
                self.refill = Instant::now();
                self.remaining = RATE;
            }
            if self.remaining == 0 || self.recv.len() >= KEY_LIMIT {
                return Err(Broken);
            }
            // A frame under an epoch this call does not hold is dropped, and
            // the epoch it names is kept for a lookup.
            let named = (id >> 48) as u16;
            let Some(ctx) = self.epochs.iter().find(|c| c.named() == named) else {
                if !self.missing.contains(&named) && self.missing.len() < EPOCHS {
                    self.missing.push(named);
                }
                return Err(Broken);
            };
            self.remaining -= 1;
            Some(ReceiveKey {
                key: ctx.derive(&self.room, user, id).map_err(|_| Broken)?,
                stream: None,
                codec,
                replay: Replay::default(),
            })
        };
        let k = (pending.as_ref())
            .or_else(|| self.recv.get(&id))
            .ok_or(Broken)?;
        let k = &k.key;
        let mut aad = body[..end].to_vec();
        aad.push(len);
        let mut out = body[end..].to_vec();
        let opened = k
            .aes
            .open_in_place(k.nonce(counter), aead::Aad::from(&aad), &mut out)
            .map_err(|_| Broken)?;
        let mut plain = body[..clear].to_vec();
        plain.extend_from_slice(opened);
        if prefix(codec, &plain) != Some(clear) {
            return Err(Broken);
        }
        if let Some(new) = pending {
            self.recv.insert(id, new);
        }
        let key = self.recv.get_mut(&id).ok_or(Broken)?;
        key.replay.commit(counter);
        key.stream = Some(carried);
        Ok(plain)
    }
}
#[cfg(test)]
pub(super) fn fixture(me: &str, peer: &str) -> Session {
    Session::new(&[42; 32], "epoch", 65539, "room", me, peer).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    // The media server's list, all of it the other person's.
    fn list(rx: &mut Session, sections: &[(&str, &str, &str)]) {
        let user = rx.peer.clone();
        let tracks: Vec<_> = (sections.iter())
            .map(|(mid, kind, stream)| json!({"mid":mid,"userId":user,"kind":kind,"streamId":stream}))
            .collect();
        rx.bind(&tracks).unwrap()
    }
    #[test]
    fn framing_rejects_tampering_replays_and_cross_track_delivery() {
        let mut tx = fixture("alice", "bob");
        let mut rx = fixture("bob", "alice");
        list(
            &mut rx,
            &[("m", "video", "camera"), ("x", "video", "screen")],
        );
        let codec = Codec::Vp8;
        let frames: Vec<_> = (0..135)
            .map(|_| tx.seal(1, codec, vec![0; 25]).unwrap())
            .collect();
        for n in 0..frames[0].len() {
            assert!(rx.open("m", "alice", codec, &frames[0][..n]).is_none());
        }
        assert!(rx.open("m", "alice", codec, &frames[0]).is_some());
        assert!(rx.open("m", "alice", codec, &frames[0]).is_none());
        for i in [0, 10, 12, 22, 32, frames[1].len() - 1] {
            let mut bad = frames[1].clone();
            bad[i] ^= 1;
            assert!(rx.open("m", "alice", codec, &bad).is_none());
        }
        assert!(rx.open("x", "alice", codec, &frames[1]).is_none());
        assert!(rx.open("m", "bob", codec, &frames[1]).is_none());
        assert!(rx.open("m", "alice", codec, &frames[134]).is_some());
        assert!(rx.open("m", "alice", codec, &frames[6]).is_none());
        assert!(rx.open("m", "alice", codec, &frames[7]).is_some());
        assert!(rx.open("m", "alice", codec, &frames[7]).is_none());
        assert!(rx.open("m", "alice", codec, &[0; 32]).is_none());
        tx.send[1].counter = MAX_COUNTER;
        assert!(tx.seal(1, codec, vec![0; 16]).is_ok());
        assert!(tx.seal(1, codec, vec![0; 16]).is_err());
    }
    // As the web's frame worker (frameWorker.test.ts 203–240): a section is
    // failing once nothing of it opened for a second, a repeated frame says
    // nothing, and the next frame that opens clears it.
    #[test]
    fn a_section_is_failing_while_nothing_of_it_opens() {
        let codec = Codec::Opus;
        let mut tx = fixture("alice", "bob");
        let mut rx = fixture("bob", "alice");
        list(
            &mut rx,
            &[("m", "audio", "voice"), ("n", "audio", "screen")],
        );
        assert!(!rx.failing("m"));
        // Nothing has opened yet: the first frame that does not says so.
        assert!(rx.open("m", "alice", codec, b"plain").is_none());
        assert!(rx.failing("m") && !rx.failing("n"));
        let first = tx.seal(0, codec, vec![7; 20]).unwrap();
        assert!(rx.open("m", "alice", codec, &first).is_some());
        assert!(!rx.failing("m"));
        // Fresh from a frame that opened, one that does not is waited out.
        let ago = |rx: &mut Session, ms| {
            let section = rx.sections.get_mut("m").unwrap();
            section.opened = Instant::now().checked_sub(Duration::from_millis(ms));
        };
        let mut other = Session::new(&[7; 32], "other", 9, "room", "alice", "bob").unwrap();
        let strange = other.seal(0, codec, vec![7; 20]).unwrap();
        assert!(rx.open("m", "alice", codec, &strange).is_none());
        assert!(!rx.failing("m"));
        ago(&mut rx, 1_500);
        assert!(rx.open("m", "alice", codec, &first).is_none());
        assert!(!rx.failing("m"));
        assert!(rx.open("m", "alice", codec, &strange).is_none());
        assert!(rx.failing("m"));
        let next = tx.seal(0, codec, vec![7; 20]).unwrap();
        assert!(rx.open("m", "alice", codec, &next).is_some());
        assert!(!rx.failing("m"));
        // The next media session's sections start with nothing against them.
        assert!(rx.open("n", "alice", codec, b"plain").is_none());
        assert!(rx.failing("n"));
        rx.unbind();
        assert!(!rx.failing("n"));
    }
    // After a new media session a key opens the stream its next frame comes
    // in, and no other, while what it opened before stays opened.
    #[test]
    fn a_new_session_pins_each_key_again_and_keeps_its_replays() {
        let mut tx = fixture("alice", "bob");
        let mut rx = fixture("bob", "alice");
        let codec = Codec::Opus;
        let frames: Vec<_> = (0..3)
            .map(|n| tx.seal(0, codec, vec![n; 20]).unwrap())
            .collect();
        list(
            &mut rx,
            &[("m", "audio", "voice"), ("n", "audio", "screen")],
        );
        assert!(rx.open("m", "alice", codec, &frames[0]).is_some());
        assert!(rx.open("n", "alice", codec, &frames[1]).is_none());
        rx.unbind();
        assert!(rx.open("n", "alice", codec, &frames[1]).is_none());
        list(
            &mut rx,
            &[("n", "audio", "voice"), ("m", "audio", "screen")],
        );
        assert!(rx.open("n", "alice", codec, &frames[0]).is_none());
        assert_eq!(rx.open("n", "alice", codec, &frames[1]), Some(vec![1; 20]));
        assert!(rx.open("m", "alice", codec, &frames[2]).is_none());
        assert_eq!(rx.open("n", "alice", codec, &frames[2]), Some(vec![2; 20]));
    }
    // The media server hands a section that came free to the next picture
    // of the same person: a camera turned off, a screen shared in its place,
    // and the camera on again beside it.
    #[test]
    fn a_stream_takes_its_key_to_whatever_section_it_comes_on() {
        let mut tx = fixture("alice", "bob");
        let mut rx = fixture("bob", "alice");
        let codec = Codec::Vp8;
        let mut seal = |track| tx.seal(track, codec, vec![0; 25]).unwrap();
        let (first, second) = (seal(1), seal(1));
        list(&mut rx, &[("m", "video", "camera")]);
        assert!(rx.open("m", "alice", codec, &first).is_some());
        // Off: what was still on its way opens nowhere and pins nothing.
        list(&mut rx, &[]);
        assert!(rx.open("m", "alice", codec, &second).is_none());
        assert!(!rx.failing("m"));
        list(&mut rx, &[("m", "video", "screen")]);
        assert!(rx.open("m", "alice", codec, &seal(2)).is_some());
        list(
            &mut rx,
            &[("m", "video", "screen"), ("n", "video", "camera")],
        );
        assert!(rx.open("n", "alice", codec, &seal(1)).is_some());
        // The camera's window came along, and its key opens no screen.
        assert!(rx.open("n", "alice", codec, &first).is_none());
        assert!(rx.open("m", "alice", codec, &seal(1)).is_none());
        // One section cannot carry two things, nor another person's.
        let track = json!({"mid":"m","userId":"alice","kind":"video","streamId":"screen"});
        assert!(rx.bind(&[track.clone(), track.clone()]).is_err());
        let mut other = track;
        other["userId"] = json!("carol");
        assert!(rx.bind(&[other]).is_err());
    }
    #[test]
    fn a_switch_moves_the_senders_while_frames_under_both_epochs_open() {
        let mut tx = fixture("alice", "bob");
        let mut rx = fixture("bob", "alice");
        list(&mut rx, &[("m", "audio", "voice")]);
        let codec = Codec::Opus;
        let before = tx.seal(0, codec, vec![1; 20]).unwrap();
        // An epoch the call was not given: no switch, and its frames drop.
        assert!(tx.switch(65540).is_err());
        tx.give(&[43; 32], "later", 65540).unwrap();
        assert_eq!(tx.switch(65540), Ok(true));
        assert_eq!((tx.send[0].counter, (tx.send[0].id >> 48) as u16), (0, 4));
        // Only ever forward.
        assert_eq!(tx.switch(65539), Ok(false));
        assert_eq!(tx.sending(), 65540);
        let after = tx.seal(0, codec, vec![2; 20]).unwrap();
        assert!(rx.open("m", "alice", codec, &after).is_none());
        assert!(rx.open("m", "alice", codec, &after).is_none());
        // It is named once for a lookup, by its 16 bits.
        assert_eq!(rx.take_missing(), [4]);
        assert!(rx.take_missing().is_empty());
        rx.give(&[43; 32], "later", 65540).unwrap();
        // During the grace period frames under both open, once each.
        assert_eq!(rx.open("m", "alice", codec, &before), Some(vec![1; 20]));
        assert_eq!(rx.open("m", "alice", codec, &after), Some(vec![2; 20]));
        assert!(rx.open("m", "alice", codec, &after).is_none());
        // The same epoch again changes nothing; another under its 16 bits,
        // or one past the limit, is refused.
        assert!(rx.give(&[43; 32], "later", 65540).is_ok());
        assert!(rx.give(&[44; 32], "other", 65540 + 65536).is_err());
        for n in 2..EPOCHS as u64 {
            rx.give(&[45; 32], &format!("e{n}"), 65539 + n).unwrap();
        }
        assert!(rx.give(&[45; 32], "past", 65539 + 99).is_err());
    }
    #[test]
    #[ignore = "requires Node 24+ and the browser TypeScript sources"]
    fn web_sframe_interop() {
        use std::{
            io::Write,
            process::{Command, Stdio},
        };
        let mut tx = fixture("native", "web");
        let mut cases = vec![];
        let mut expected = vec![];
        for (track, codec) in [Codec::Opus, Codec::Vp8, Codec::Vp9]
            .into_iter()
            .enumerate()
        {
            for counter in [0, 7, 8, 255, 256, 1 << 32, MAX_COUNTER] {
                tx.send[track].counter = counter;
                let plain = vec![(counter % 2) as u8; 37];
                let clear = prefix(codec, &plain).unwrap();
                let packet = tx.seal(track, codec, plain.clone()).unwrap();
                cases.push(json!({"track":track,"counter":counter,"plain":plain,"packet":packet,"clear":clear}));
                expected.push((track, codec, plain));
            }
        }
        // After a rekey: the senders move to a second epoch, whose 16 bits
        // the key id carries, and the web opens each frame under its own.
        tx.give(&[43; 32], "later", 65540).unwrap();
        tx.switch(65540).unwrap();
        for (track, codec) in [(0, Codec::Opus), (1, Codec::Vp8)] {
            for counter in [0, 9] {
                tx.send[track].counter = counter;
                let plain = vec![3; 41];
                let clear = prefix(codec, &plain).unwrap();
                let packet = tx.seal(track, codec, plain.clone()).unwrap();
                cases.push(json!({"track":track,"counter":counter,"plain":plain,"packet":packet,"clear":clear,"epoch":1}));
                expected.push((track, codec, plain));
            }
        }
        let mut js = Command::new("node")
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../tools/sframe.mjs"
            ))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        js.stdin
            .take()
            .unwrap()
            .write_all(&serde_json::to_vec(&cases).unwrap())
            .unwrap();
        let output = js.wait_with_output().unwrap();
        assert!(output.status.success());
        let packets: Vec<Vec<u8>> = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(packets.len(), expected.len());
        let mut rx = fixture("native", "web");
        rx.give(&[43; 32], "later", 65540).unwrap();
        list(
            &mut rx,
            &[
                ("0", "audio", "voice"),
                ("1", "video", "camera"),
                ("2", "video", "screen"),
            ],
        );
        for (packet, (track, codec, plain)) in packets.into_iter().zip(expected) {
            assert_eq!(
                rx.open(&track.to_string(), "web", codec, &packet).unwrap(),
                plain
            );
        }
    }
}
