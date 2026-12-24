//! CTAPHID: a request and its answer, cut into reports of 64 bytes. Other
//! programs may talk to the same key, and the system shows every program all
//! that the key says.
use super::*;

const INIT: u8 = 0x06;
const CBOR: u8 = 0x10;
const CANCEL: u8 = 0x11;
const KEEPALIVE: u8 = 0x3b;
const ERROR: u8 = 0x3f;
/// Everybody's channel, on which a key hands out others.
const SHARED: [u8; 4] = [0xff; 4];
/// As much as 129 reports hold.
pub(super) const LONGEST: usize = 7609;

/// How long one look for a report takes, so how soon a stop is noticed.
pub(super) const TICK: Duration = Duration::from_millis(50);
/// Between two tries while another program has the key.
const PAUSE: Duration = Duration::from_millis(if cfg!(test) { 2 } else { 100 });
const TRIES: u32 = 20;
/// A key at work says so ten times a second.
pub(super) const SILENCE: Duration = Duration::from_millis(if cfg!(test) { 250 } else { 10_000 });
/// For a key to name a channel, and to let a request go.
pub(super) const SOON: Duration = Duration::from_millis(500);

/// A plugged-in key, as the system gives it. One that cannot be used says so
/// at the first word.
pub(crate) trait Wire {
    /// Another number each time a key is plugged in.
    fn id(&self) -> u64;
    fn send(&mut self, report: &[u8; 64]) -> Result<(), Lost>;
    /// The next report, if one comes in time.
    fn take(&mut self, wait: Duration) -> Result<Option<[u8; 64]>, Lost>;
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Lost {
    /// No longer plugged in.
    Gone,
    /// The person stopped it, or the time ran out.
    Stopped,
    /// Another program has the key.
    Busy,
    /// Nothing comes, or nothing that makes sense.
    Broken,
    /// It speaks no CTAP2.
    Old,
}

pub(super) struct Channel {
    wire: Box<dyn Wire>,
    number: [u8; 4],
    /// Kept for a key that is busy.
    request: Vec<u8>,
    /// The key has the request and has not answered.
    asked: bool,
    again: Option<Instant>,
    busy: u32,
    garbled: bool,
    heard: Instant,
    /// The answer so far, how long it will be, and the next report's number.
    answer: Vec<u8>,
    length: usize,
    next: u8,
}
impl Channel {
    pub(super) fn open(wire: Box<dyn Wire>, watch: &Watch) -> Result<Self, Lost> {
        let mut channel = Self {
            wire,
            number: SHARED,
            request: Vec::new(),
            asked: false,
            again: None,
            busy: 0,
            garbled: false,
            heard: Instant::now(),
            answer: Vec::new(),
            length: 0,
            next: 0,
        };
        'again: for _ in 0..TRIES {
            if watch.over() {
                return Err(Lost::Stopped);
            }
            // A new one each time: an answer to an earlier try is no answer.
            let mut nonce = [0; 8];
            aws_lc_rs::rand::fill(&mut nonce).map_err(|_| Lost::Broken)?;
            channel.write(INIT, &nonce)?;
            let sent = Instant::now();
            loop {
                if watch.over() {
                    return Err(Lost::Stopped);
                }
                let Some(report) = channel.wire.take(TICK)? else {
                    if sent.elapsed() < 2 * SOON {
                        continue;
                    }
                    return Err(Lost::Broken);
                };
                let [a, b, c, d, command, 0, length, body @ ..] = &report else {
                    continue;
                };
                if [*a, *b, *c, *d] != SHARED {
                    continue;
                }
                if *command == 0x80 | ERROR && body[0] == 6 {
                    std::thread::sleep(PAUSE);
                    continue 'again;
                }
                if *command != 0x80 | INIT || *length < 17 || body[..8] != nonce {
                    continue;
                }
                channel.number.copy_from_slice(&body[8..12]);
                return match body[16] {
                    _ if channel.number == SHARED || channel.number == [0; 4] => Err(Lost::Broken),
                    abilities if abilities & 4 == 0 => Err(Lost::Old),
                    _ => Ok(channel),
                };
            }
        }
        Err(Lost::Busy)
    }
    pub(super) fn id(&self) -> u64 {
        self.wire.id()
    }

    fn write(&mut self, command: u8, message: &[u8]) -> Result<(), Lost> {
        let (first, rest) = message.split_at(message.len().min(57));
        let mut report = [0; 64];
        report[..4].copy_from_slice(&self.number);
        report[4] = 0x80 | command;
        report[5..7].copy_from_slice(&(message.len() as u16).to_be_bytes());
        report[7..7 + first.len()].copy_from_slice(first);
        self.wire.send(&report)?;
        for (number, part) in rest.chunks(59).enumerate() {
            report = [0; 64];
            report[..4].copy_from_slice(&self.number);
            report[4] = number as u8;
            report[5..5 + part.len()].copy_from_slice(part);
            self.wire.send(&report)?;
        }
        Ok(())
    }

    /// Sends a request, whose answer `poll` then waits for.
    pub(super) fn begin(&mut self, request: Vec<u8>, watch: &Watch) -> Result<(), Lost> {
        if request.len() > LONGEST {
            return Err(Lost::Broken);
        }
        self.request = request;
        (self.busy, self.garbled) = (0, false);
        self.repeat(watch)
    }
    /// Every request goes out here, and none does once the ceremony is over:
    /// the next one may be the PIN, and cost a try after it was given up.
    fn repeat(&mut self, watch: &Watch) -> Result<(), Lost> {
        if watch.over() {
            return Err(Lost::Stopped);
        }
        (self.again, self.length) = (None, 0);
        self.heard = Instant::now();
        let request = std::mem::take(&mut self.request);
        self.asked = true;
        let sent = self.write(CBOR, &request);
        self.request = request;
        sent
    }
    /// One look for the answer, or another try with a key that was busy.
    pub(super) fn poll(&mut self, wait: Duration, watch: &Watch) -> Result<Option<Vec<u8>>, Lost> {
        if let Some(at) = self.again {
            let left = at.saturating_duration_since(Instant::now());
            if !left.is_zero() {
                std::thread::sleep(left.min(wait));
                return Ok(None);
            }
            self.repeat(watch)?;
        }
        self.hear(wait)
    }
    /// One look for what the key says: the answer, once it is whole. Nothing
    /// is sent here, so a key that is let go can still be listened to.
    fn hear(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, Lost> {
        let Some(report) = self.wire.take(wait)? else {
            // Only now that nothing is left to hear: it may be the app that
            // was held up.
            return if self.heard.elapsed() > SILENCE {
                Err(Lost::Broken)
            } else {
                Ok(None)
            };
        };
        if report[..4] != self.number {
            return Ok(None);
        }
        self.heard = Instant::now();
        let body = if report[4] & 0x80 == 0 {
            if self.length == 0 || report[4] != self.next {
                return Err(Lost::Broken);
            }
            self.next += 1;
            &report[5..]
        } else {
            let length = usize::from(u16::from_be_bytes([report[5], report[6]]));
            match report[4] & 0x7f {
                KEEPALIVE => return Ok(None),
                ERROR => return self.refused(report[7]).map(|()| None),
                CBOR if self.length == 0 && (1..=LONGEST).contains(&length) => {}
                _ => return Err(Lost::Broken),
            }
            (self.length, self.next) = (length, 0);
            self.answer.clear();
            &report[7..]
        };
        let left = self.length - self.answer.len();
        self.answer.extend_from_slice(&body[..left.min(body.len())]);
        if self.answer.len() < self.length {
            return Ok(None);
        }
        (self.asked, self.length) = (false, 0);
        Ok(Some(std::mem::take(&mut self.answer)))
    }
    /// The key did not take the request, so sending it again repeats nothing
    /// and costs no try of a PIN.
    fn refused(&mut self, reason: u8) -> Result<(), Lost> {
        self.asked = false;
        match reason {
            6 if self.busy < TRIES => {
                self.busy += 1;
                self.again = Some(Instant::now() + PAUSE);
                Ok(())
            }
            6 => Err(Lost::Busy),
            // Reports lost or out of order on the way.
            3..=5 if !self.garbled => {
                self.garbled = true;
                self.again = Some(Instant::now());
                Ok(())
            }
            _ => Err(Lost::Broken),
        }
    }
    /// A request and its answer, however long the key waits for a touch.
    pub(super) fn ask(&mut self, request: Vec<u8>, watch: &Watch) -> Result<Vec<u8>, Lost> {
        self.begin(request, watch)?;
        loop {
            if watch.over() {
                self.cancel();
                return Err(Lost::Stopped);
            }
            if let Some(answer) = self.poll(TICK, watch)? {
                return Ok(answer);
            }
        }
    }
    /// Lets the key go: it stops blinking, and a touch no longer counts.
    pub(super) fn cancel(&mut self) {
        if !std::mem::take(&mut self.asked) || self.write(CANCEL, &[]).is_err() {
            return;
        }
        // The key answers the request it dropped, and is free once it has. It
        // is not sent again, whatever the key says of it.
        (self.busy, self.garbled) = (TRIES, true);
        let sent = Instant::now();
        while sent.elapsed() < SOON && matches!(self.hear(TICK), Ok(None)) {}
    }
}
impl Drop for Channel {
    fn drop(&mut self) {
        self.cancel();
    }
}
