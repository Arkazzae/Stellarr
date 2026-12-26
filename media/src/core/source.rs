//! Sound played into a room without a WebRTC connection: what a bot plays.
//!
//! A source is not a session. It has no `Rtc`, no subscriptions and no
//! sections of its own, and the forwarding looks for receivers among a room's
//! sessions only, so nothing of the room can ever be sent to one. To the
//! receivers it is one more published sound: a track of the directory, on an
//! ordinary section, forwarded through the same path as a voice.
//!
//! Its packets come over the control API as fast as whoever plays them likes.
//! The source holds up to ten seconds of them and lets one go every 20 ms on
//! the core's clock, so how evenly they leave depends on nothing that happens
//! before them.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;
use str0m::format::{Codec, CodecSpec, FormatParams, PayloadParams};
use str0m::media::{Frequency, MediaKind};
use str0m::rtp::{ExtensionValues, Ssrc};
use tracing::info;

use super::limits::TrackLimit;
use super::red::Red;
use super::session::{Counter, Published, RoomKey, SessionKey, TrackKey};
use super::{ApiError, Core, Packet, SessionScope, is_uuid, random_id};

/// How much sound one packet of a source holds.
pub const SOURCE_FRAME: Duration = Duration::from_millis(20);
/// The same on Opus's RTP clock.
const FRAME_TICKS: u32 = 960;
/// The most a source holds before its packets are due: ten seconds.
pub const MAX_SOURCE_ITEMS: usize = 500;
/// The largest Opus packet of one frame (RFC 6716, section 3.4).
pub const MAX_OPUS_PACKET: usize = 1275;
/// How long a source whose packets were never asked for stays.
pub const ATTACH_TIMEOUT: Duration = Duration::from_secs(10);

/// Sound that starts from nothing waits for this many packets, or for as long
/// as they last, so one that arrives only as fast as it is played has
/// something to live on when the next packet is late.
const PREROLL: usize = 10;
/// Below this many packets, two seconds, whoever plays is told at once.
const LOW: usize = 100;
/// And otherwise once a second.
const REPORT_SLOTS: u32 = 50;
/// How many packets of silence follow the last of a sound. A receiver fills
/// what does not arrive from what it heard before, so a sound that simply
/// stopped would leave a smear behind it.
const TAIL: u32 = 5;
/// From then on a packet of silence goes out this often, as from a voice in
/// discontinuous transmission. The clients take a sound of which nothing
/// arrives, and which is not muted, for one that was lost on the way.
const KEEP_ALIVE_SLOTS: u32 = 20;
/// When the core was held up for longer than this, the sound goes on later
/// instead of in a burst.
const STALL: Duration = Duration::from_millis(200);

/// The payload type a source numbers its Opus with. It never leaves the media
/// server as it is: each receiver is written to under its own number.
const OPUS_PT: u8 = 111;
/// The largest payload that repeats the packet before it. Larger ones go
/// alone, as a datagram that has to be split is lost twice as easily.
const MAX_RED_PAYLOAD: usize = 1200;

/// What whoever plays sends a source, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceInput {
    /// One Opus packet of 20 ms.
    Packet(Vec<u8>),
    /// The sound given so far is whole. Counted in [`Level::ended`] once all
    /// of it has been played.
    End,
    /// Drop everything that has not been played.
    Flush,
    Pause,
    Resume,
}

/// How far a source has come with what it was given.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Level {
    /// How many packets and ends are gone, played or dropped.
    pub gone: u64,
    /// How many of them were ends.
    pub ended: u64,
}

/// Is told the level about once a second while a source plays, and at once
/// when it runs low, reaches an end or is flushed.
pub type Report = Box<dyn Fn(Level) + Send>;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedSource {
    pub source_id: String,
    pub epoch: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceStats {
    pub source_id: String,
    pub user_id: String,
    pub age_ms: u64,
    pub muted: bool,
    pub paused: bool,
    /// How much sound it holds.
    pub buffered_ms: u64,
    /// Packets that were played, silence not counted.
    pub played: u64,
    /// What it sends each receiver, and what the packet it repeats for
    /// redundancy adds for one that is given that.
    pub bitrate_bps: u64,
    pub redundancy_bps: u64,
}

enum Item {
    Packet(Arc<[u8]>),
    End,
}

pub(super) struct Source {
    pub id: String,
    pub user_id: String,
    pub room: RoomKey,
    created_at: Instant,
    /// The one sound it publishes, in the shape of a session's.
    pub track: Published,
    items: VecDeque<Item>,
    level: Level,
    report: Option<Report>,
    /// The slot last sent in, or passed by, and its RTP timestamp. Every
    /// packet leaves on a multiple of 20 ms after it.
    slot: Instant,
    timestamp: u32,
    next: Instant,
    seq: u64,
    paused: bool,
    muted: bool,
    /// Nothing is left to play, so the next packet starts from nothing.
    starved: bool,
    /// Since when sound that started from nothing waits for its preroll.
    waiting: Option<Instant>,
    /// Slots since the last packet of sound, since anything was sent, and
    /// since the level was told.
    quiet: u32,
    unsent: u32,
    unreported: u32,
    /// The packet of the slot before, to be repeated beside the next one.
    previous: Option<Arc<[u8]>>,
    stereo: bool,
    played: Counter,
    /// The time this source is in the timer heap for.
    pub scheduled: Option<Instant>,
}

/// What a source sends in one slot.
struct Sent {
    payload: Arc<[u8]>,
    red: Option<Red>,
    seq: u64,
    timestamp: u32,
    marker: bool,
}

impl Source {
    fn new(id: String, user_id: String, stream_id: String, room: RoomKey, now: Instant) -> Source {
        Source {
            id,
            user_id,
            room,
            created_at: now,
            track: Published {
                mid: "0".into(),
                kind: MediaKind::Audio,
                stream_id,
                keyframe: Default::default(),
                meter: Default::default(),
                layered: false,
                thumbnail_meter: Default::default(),
                redundancy_meter: Default::default(),
                limit: TrackLimit::new(MediaKind::Audio),
                ingress: None,
                loss_runs: Default::default(),
            },
            items: VecDeque::new(),
            level: Level::default(),
            report: None,
            slot: now,
            timestamp: 0,
            next: now + SOURCE_FRAME,
            seq: 0,
            paused: false,
            muted: false,
            starved: true,
            waiting: None,
            quiet: TAIL,
            unsent: KEEP_ALIVE_SLOTS,
            unreported: 0,
            previous: None,
            stereo: false,
            played: Counter::default(),
            scheduled: None,
        }
    }

    /// When the source next needs attention.
    fn deadline(&self) -> Instant {
        match self.report {
            Some(_) => self.next,
            None => self.next.min(self.created_at + ATTACH_TIMEOUT),
        }
    }

    fn tell(&mut self) {
        self.unreported = 0;
        if let Some(report) = &self.report {
            report(self.level);
        }
    }

    /// Takes the next slot no later than the first one after `now`, where a
    /// source with nothing to play sleeps for longer.
    fn wake(&mut self, now: Instant) {
        self.next = self
            .next
            .min(self.slot + SOURCE_FRAME * (slots(self.slot, now) + 1));
    }

    fn take(&mut self, now: Instant, input: SourceInput) -> Result<(), ApiError> {
        match input {
            SourceInput::Packet(packet) => {
                if packet.is_empty() || packet.len() > MAX_OPUS_PACKET {
                    return Err(ApiError::InvalidRequest(format!(
                        "A packet has 1 to {MAX_OPUS_PACKET} bytes."
                    )));
                }
                self.push(Item::Packet(packet.into()))?;
                if std::mem::take(&mut self.starved) {
                    self.waiting = Some(now);
                }
                self.wake(now);
            }
            SourceInput::End => {
                self.push(Item::End)?;
                self.wake(now);
            }
            SourceInput::Flush => {
                self.level.gone += self.items.len() as u64;
                self.level.ended +=
                    self.items.iter().filter(|i| matches!(i, Item::End)).count() as u64;
                self.items.clear();
                self.starved = true;
                self.waiting = None;
                self.tell();
            }
            SourceInput::Pause => self.paused = true,
            SourceInput::Resume => {
                self.paused = false;
                self.wake(now);
            }
        }
        Ok(())
    }

    /// Whoever plays counts what the source holds and never sends more, so
    /// one too many is a mistake of theirs and nothing to wait for.
    fn push(&mut self, item: Item) -> Result<(), ApiError> {
        if self.items.len() >= MAX_SOURCE_ITEMS {
            return Err(ApiError::LimitExceeded(format!(
                "A source holds at most {MAX_SOURCE_ITEMS} packets."
            )));
        }
        self.items.push_back(item);
        Ok(())
    }

    /// Whether what it holds may be played now.
    fn ready(&mut self, now: Instant) -> bool {
        if self.paused {
            return false;
        }
        if let Some(since) = self.waiting {
            let whole = self.items.iter().any(|i| matches!(i, Item::End));
            let enough = self.items.len() >= PREROLL;
            if !whole && !enough && now < since + SOURCE_FRAME * PREROLL as u32 {
                return false;
            }
            self.waiting = None;
        }
        true
    }

    /// The packet to play in this slot, passing the ends before it.
    fn play(&mut self) -> Option<Arc<[u8]>> {
        let held = self.items.len();
        let mut ended = false;
        let packet = loop {
            match self.items.pop_front() {
                Some(Item::End) => {
                    self.level.ended += 1;
                    ended = true;
                }
                Some(Item::Packet(packet)) => break Some(packet),
                None => break None,
            }
        };
        self.level.gone += (held - self.items.len()) as u64;
        let emptied = packet.is_none() && !std::mem::replace(&mut self.starved, packet.is_none());
        let low = held >= LOW && self.items.len() < LOW;
        if ended || low || emptied {
            self.tell();
        }
        packet
    }

    /// Takes the slot that is due and says what goes out in it.
    fn tick(&mut self, now: Instant) -> Option<Sent> {
        let mut passed = slots(self.slot, self.next);
        if now.saturating_duration_since(self.next) > STALL {
            passed = slots(self.slot, now);
        }
        self.slot += SOURCE_FRAME * passed;
        self.timestamp = self.timestamp.wrapping_add(FRAME_TICKS * passed);
        self.quiet = self.quiet.saturating_add(passed);
        self.unsent = self.unsent.saturating_add(passed);
        self.unreported += passed;

        let packet = if self.ready(now) { self.play() } else { None };
        if packet.is_some() && self.unreported >= REPORT_SLOTS {
            self.tell();
        }
        if let Some(packet) = &packet {
            self.played.count(packet.len());
            self.stereo = packet[0] & 0x04 != 0;
        }

        // A muted source plays on and is not heard.
        let heard = packet.filter(|_| !self.muted);
        let marker = heard.is_some() && self.quiet > 1;
        if heard.is_some() {
            self.quiet = 0;
        }
        let silent = self.quiet <= TAIL || self.unsent >= KEEP_ALIVE_SLOTS;
        let newest = heard
            .clone()
            .or_else(|| silent.then(|| silence(self.stereo)));
        if newest.is_some() {
            self.unsent = 0;
        }
        let playing = !self.paused && !self.items.is_empty();
        self.next = self.slot
            + if playing || self.quiet < TAIL {
                SOURCE_FRAME
            } else {
                SOURCE_FRAME * (KEEP_ALIVE_SLOTS - self.unsent.min(KEEP_ALIVE_SLOTS - 1))
            };
        // The packet before is worth repeating only beside the very next.
        let repeated = std::mem::replace(&mut self.previous, heard).filter(|_| passed == 1);
        let newest = newest?;

        self.seq += 1;
        let (payload, red) = match repeated
            .and_then(|older| Red::join(&older, &newest, OPUS_PT, FRAME_TICKS, MAX_RED_PAYLOAD))
        {
            Some((payload, red)) => (payload.into(), Some(red)),
            None => (newest, None),
        };
        let overhead = red.map_or(0, |r| r.overhead());
        self.track.meter.record(now, payload.len() - overhead);
        if overhead > 0 {
            self.track.redundancy_meter.record(now, overhead);
        }
        Some(Sent {
            payload,
            red,
            seq: self.seq,
            timestamp: self.timestamp,
            marker,
        })
    }

    pub fn stats(&self, now: Instant) -> SourceStats {
        let packets = self.items.iter().filter(|i| matches!(i, Item::Packet(_)));
        SourceStats {
            source_id: self.id.clone(),
            user_id: self.user_id.clone(),
            age_ms: now.saturating_duration_since(self.created_at).as_millis() as u64,
            muted: self.muted,
            paused: self.paused,
            buffered_ms: packets.count() as u64 * SOURCE_FRAME.as_millis() as u64,
            played: self.played.packets,
            bitrate_bps: self.track.meter.bps(now),
            redundancy_bps: self.track.redundancy_meter.bps(now),
        }
    }
}

/// How many whole slots lie between two moments.
fn slots(from: Instant, to: Instant) -> u32 {
    (to.saturating_duration_since(from).as_millis() / SOURCE_FRAME.as_millis()) as u32
}

/// An Opus packet of 20 ms that decodes to nothing.
fn silence(stereo: bool) -> Arc<[u8]> {
    Arc::new([0xf8 | u8::from(stereo) << 2, 0xff, 0xfe])
}

/// The codec of every source, as a session's `Rtc` would describe it.
fn opus() -> PayloadParams {
    PayloadParams::new(
        OPUS_PT.into(),
        None,
        CodecSpec {
            codec: Codec::Opus,
            clock_rate: Frequency::FORTY_EIGHT_KHZ,
            channels: Some(2),
            format: FormatParams::default(),
        },
    )
}

impl Core {
    fn source_key(&self, source_id: &str) -> Result<SessionKey, ApiError> {
        self.sources
            .iter()
            .find(|(_, s)| s.id == source_id)
            .map(|(key, _)| *key)
            .ok_or(ApiError::UnknownSource)
    }

    /// Lets `user_id` play into a call. Everybody in it is offered the sound
    /// at once, and it is silent until something is fed to it.
    pub fn create_source(
        &mut self,
        now: Instant,
        room_id: &str,
        user_id: &str,
        stream_id: &str,
    ) -> Result<CreatedSource, ApiError> {
        for (name, value) in [
            ("roomId", room_id),
            ("userId", user_id),
            ("streamId", stream_id),
        ] {
            if !is_uuid(value) {
                return Err(ApiError::InvalidRequest(format!("{name} must be a uuid.")));
            }
        }
        // As with sessions, the same user playing again takes over.
        let old = self.sources.iter().find(|(_, s)| s.user_id == user_id);
        if let Some(key) = old.map(|(key, _)| *key) {
            self.close_source(now, key, true);
        }

        let key = SessionKey(self.next_key);
        self.next_key += 1;
        let id = random_id();
        let room = self.room_named(SessionScope::Voice, room_id);
        let source = Source::new(
            id.clone(),
            user_id.to_string(),
            stream_id.to_string(),
            room,
            now,
        );
        self.sources.insert(key, source);
        info!(source = %id, room = %room_id, user = %user_id, "source created");
        self.enter(now, key, room);
        self.schedule_source(key);
        self.run_work(now);
        Ok(CreatedSource {
            source_id: id,
            epoch: self.epoch.clone(),
        })
    }

    /// Moves a source to another call, or mutes it for everybody. What it
    /// holds, and where it is in it, stays.
    pub fn change_source(
        &mut self,
        now: Instant,
        source_id: &str,
        room_id: Option<&str>,
        muted: Option<bool>,
    ) -> Result<(), ApiError> {
        let key = self.source_key(source_id)?;
        if let Some(room_id) = room_id {
            if !is_uuid(room_id) {
                return Err(ApiError::InvalidRequest("roomId must be a uuid.".into()));
            }
            let old = self.sources[&key].room;
            let room = self.room_named(SessionScope::Voice, room_id);
            if room != old {
                self.leave(now, key, old, true);
                self.enter(now, key, room);
            }
        }
        if let Some(muted) = muted
            && let Some(source) = self.sources.get_mut(&key)
        {
            source.muted = muted;
        }
        self.run_work(now);
        Ok(())
    }

    /// Connects whoever plays. The source lives no longer than their
    /// connection, so there is one of it, and one only.
    pub fn attach_source(&mut self, source_id: &str, report: Report) -> Result<(), ApiError> {
        let key = self.source_key(source_id)?;
        let source = self.sources.get_mut(&key).expect("found above");
        if source.report.is_some() {
            return Err(ApiError::InvalidRequest(
                "The source is being played already.".into(),
            ));
        }
        source.report = Some(report);
        Ok(())
    }

    /// Hands a source what comes next, in order. Input it cannot take ends
    /// with the first piece that is wrong.
    pub fn feed_source(
        &mut self,
        now: Instant,
        source_id: &str,
        input: impl IntoIterator<Item = SourceInput>,
    ) -> Result<(), ApiError> {
        let key = self.source_key(source_id)?;
        let source = self.sources.get_mut(&key).expect("found above");
        let taken = input
            .into_iter()
            .try_for_each(|input| source.take(now, input));
        self.schedule_source(key);
        taken
    }

    pub fn delete_source(&mut self, now: Instant, source_id: &str) {
        if let Ok(key) = self.source_key(source_id) {
            self.close_source(now, key, true);
        }
        self.run_work(now);
    }

    pub(super) fn close_source(&mut self, now: Instant, key: SessionKey, renegotiate: bool) {
        let Some(source) = self.sources.get(&key) else {
            return;
        };
        info!(source = %source.id, "source closed");
        self.leave(now, key, source.room, renegotiate);
        self.sources.remove(&key);
    }

    /// Puts the source's sound before everybody in `room`.
    fn enter(&mut self, now: Instant, key: SessionKey, room: RoomKey) {
        let source = self.sources.get_mut(&key).expect("entered by a source");
        source.room = room;
        let track = TrackKey {
            session: key,
            mid: source.track.mid,
        };
        let entered = self.rooms.get_mut(&room).expect("entered a room");
        entered.sources.push(key);
        for receiver in entered.sessions.clone() {
            let Some(s) = self.sessions.get_mut(&receiver) else {
                continue;
            };
            if !s.fits([MediaKind::Audio]) {
                s.waiting_for_space = true;
            } else if s.add_out(track, MediaKind::Audio) {
                self.maybe_offer(now, receiver);
            }
        }
    }

    /// Withdraws the source's sound from everybody in `room`.
    fn leave(&mut self, now: Instant, key: SessionKey, room: RoomKey, renegotiate: bool) {
        let track = TrackKey {
            session: key,
            mid: self.sources[&key].track.mid,
        };
        let Some(left) = self.rooms.get_mut(&room) else {
            return;
        };
        left.sources.retain(|k| *k != key);
        let receivers = left.sessions.clone();
        self.forget_empty_room(room);
        for receiver in receivers {
            let withdrawn = self
                .sessions
                .get_mut(&receiver)
                .is_some_and(|s| s.withdraw_out(track));
            if withdrawn && renegotiate {
                self.maybe_offer(now, receiver);
            }
        }
    }

    /// Puts the source in the timer heap when it now needs attention earlier
    /// than it is there for.
    fn schedule_source(&mut self, key: SessionKey) {
        let Some(source) = self.sources.get_mut(&key) else {
            return;
        };
        let deadline = source.deadline();
        if source.scheduled.is_none_or(|t| deadline < t) {
            source.scheduled = Some(deadline);
            self.timers.push(std::cmp::Reverse((deadline, key)));
        }
    }

    pub(super) fn on_source_timer(&mut self, now: Instant, key: SessionKey) {
        let Some(source) = self.sources.get_mut(&key) else {
            return;
        };
        if source.report.is_none() && now >= source.created_at + ATTACH_TIMEOUT {
            info!(source = %source.id, "nobody came to play the source");
            self.close_source(now, key, true);
            return;
        }
        if source.next <= now
            && let Some(sent) = source.tick(now)
        {
            let (room, mid) = (source.room, source.track.mid);
            self.fan_out(
                now,
                room,
                &Packet {
                    source: TrackKey { session: key, mid },
                    kind: MediaKind::Audio,
                    params: opus(),
                    generation: 0,
                    red: sent.red,
                    layer: None,
                    keyframe: false,
                    ssrc: Ssrc::from(1),
                    seq: sent.seq,
                    timestamp: sent.timestamp,
                    marker: sent.marker,
                    ext_vals: &ExtensionValues::default(),
                    arrived: now,
                    payload: &sent.payload,
                },
            );
        }
        self.schedule_source(key);
    }
}
