//! Wire-compatible with web/src/stellarr/lib/voice/e2ee/sframe.ts.
//! Single-epoch calls end on key changes. No authenticated frame ever
//! falls back to the unencrypted codec path after an error.
use super::*;
use ring::{
    aead, hkdf,
    rand::{SecureRandom, SystemRandom},
};
use str0m::format::Codec;
use zeroize::Zeroizing;

const MAX_COUNTER: u64 = (1 << 53) - 1;
const TAG: usize = 16;
const KEY_LIMIT: usize = 64;
const RATE: u8 = 32;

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
    sequence: u16,
    room: String,
}
impl Context {
    fn derive(&self, user: &str, id: u64) -> ResultWire<FrameKey> {
        let info = format!("stellarr/e2ee/call/v1|{}|{user}|{id:016x}", self.room);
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
struct ReceiveKey {
    key: FrameKey,
    mid: String,
    codec: Codec,
    replay: Replay,
}
pub(crate) struct Session {
    ctx: Context,
    peer: String,
    pub(super) local_id: String,
    bindings: HashMap<String, (String, String)>,
    send: [Sender; 4],
    recv: HashMap<u64, ReceiveKey>,
    remaining: u8,
    refill: Instant,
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
        let ctx = Context {
            prk: hkdf::Salt::new(hkdf::HKDF_SHA256, epoch.as_bytes()).extract(base),
            sequence: sequence as u16,
            room: room.into(),
        };
        let mut used = std::collections::HashSet::new();
        let mut fresh = || -> ResultWire<Sender> {
            let mut bytes = [0u8; 8];
            bytes[..2].copy_from_slice(&ctx.sequence.to_be_bytes());
            SystemRandom::new()
                .fill(&mut bytes[2..])
                .map_err(|_| INVALID)?;
            let id = u64::from_be_bytes(bytes);
            if !used.insert(id) {
                return Err(INVALID);
            }
            Ok(Sender {
                id,
                key: ctx.derive(me, id)?,
                counter: 0,
            })
        };
        let send = [fresh()?, fresh()?, fresh()?, fresh()?];
        Ok(Self {
            ctx,
            peer: peer.into(),
            local_id: me.into(),
            bindings: HashMap::new(),
            send,
            recv: HashMap::new(),
            remaining: RATE,
            refill: Instant::now(),
        })
    }
    // Never let a reassigned MID inherit a decoder, identity or replay state.
    // Keep retired entries pinned until teardown to detect later reuse.
    pub fn bind(&mut self, tracks: &[Value]) -> ResultWire<()> {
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
            let binding = (kind.to_owned(), stream.to_owned());
            if let Some(old) = self.bindings.get(mid) {
                if old != &binding {
                    return Err(LOST);
                }
            } else {
                if self.bindings.len() >= 64 {
                    return Err(LOST);
                }
                self.bindings.insert(mid.to_owned(), binding);
            }
        }
        Ok(())
    }
    pub fn seal(&mut self, track: usize, codec: Codec, data: Vec<u8>) -> ResultWire<Vec<u8>> {
        self.send.get_mut(track).ok_or(INVALID)?.seal(codec, data)
    }
    pub fn open(&mut self, mid: &str, user: &str, codec: Codec, data: &[u8]) -> Option<Vec<u8>> {
        let (&len, body) = data.split_last()?;
        if user != self.peer || len > 10 || data.len() > 2 * 1024 * 1024 + 44 {
            return None;
        }
        let clear = usize::from(len);
        let header = body.get(..body.len().checked_sub(TAG)?)?;
        let config = *header.get(clear)?;
        let mut end = clear + 1;
        let id = parse(header, &mut end, config >> 4)?;
        let counter = parse(header, &mut end, config & 15)?;
        if counter > MAX_COUNTER || (id >> 48) as u16 != self.ctx.sequence {
            return None;
        }
        let pending = if let Some(existing) = self.recv.get(&id) {
            if existing.mid != mid || existing.codec != codec || !existing.replay.accepts(counter) {
                return None;
            }
            None
        } else {
            if self.refill.elapsed() >= Duration::from_secs(1) {
                self.refill = Instant::now();
                self.remaining = RATE;
            }
            if self.remaining == 0 || self.recv.len() >= KEY_LIMIT {
                return None;
            }
            self.remaining -= 1;
            Some(ReceiveKey {
                key: self.ctx.derive(user, id).ok()?,
                mid: mid.into(),
                codec,
                replay: Replay::default(),
            })
        };
        let k = &pending.as_ref().or_else(|| self.recv.get(&id))?.key;
        let mut aad = body[..end].to_vec();
        aad.push(len);
        let mut out = body[end..].to_vec();
        let opened = k
            .aes
            .open_in_place(k.nonce(counter), aead::Aad::from(&aad), &mut out)
            .ok()?;
        let mut plain = body[..clear].to_vec();
        plain.extend_from_slice(opened);
        if prefix(codec, &plain)? != clear {
            return None;
        }
        if let Some(new) = pending {
            self.recv.insert(id, new);
        }
        self.recv.get_mut(&id)?.replay.commit(counter);
        Some(plain)
    }
}
#[cfg(test)]
pub(super) fn fixture(me: &str, peer: &str) -> Session {
    Session::new(&[42; 32], "epoch", 65539, "room", me, peer).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn framing_rejects_tampering_replays_and_cross_track_delivery() {
        let mut tx = fixture("alice", "bob");
        let mut rx = fixture("bob", "alice");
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
        for (packet, (track, codec, plain)) in packets.into_iter().zip(expected) {
            assert_eq!(
                rx.open(&track.to_string(), "web", codec, &packet).unwrap(),
                plain
            );
        }
    }
}
