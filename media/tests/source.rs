//! Sound played into a room without a connection, heard by real RTP
//! receivers: who gets it and in what shape, when each packet leaves, and
//! what a source does with too much, too little and nothing.

mod common;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use serde_json::{Value, to_value};
use stellarr_media::core::{ApiError, Level, MAX_SOURCE_ITEMS, SourceInput};
use str0m::RtcConfig;
use str0m::format::Codec;
use str0m::media::MediaKind;

const BOT: u64 = 90;
const STREAM: u64 = 91;
const OTHER_ROOM: &str = "00000000-0000-4000-8000-00000000bbbb";
const FRAME: Duration = Duration::from_millis(20);
const SILENCE: [u8; 3] = [0xf8, 0xff, 0xfe];
const STEREO_SILENCE: [u8; 3] = [0xfc, 0xff, 0xfe];

fn with_red(c: RtcConfig) -> RtcConfig {
    c.clear_codecs().enable_opus(true, true)
}

fn without_red(c: RtcConfig) -> RtcConfig {
    c.clear_codecs().enable_opus(true, false)
}

/// A source somebody plays, and every level it told them.
struct Player {
    id: String,
    levels: Arc<Mutex<Vec<Level>>>,
}

impl Player {
    fn new(net: &mut Net) -> Player {
        let id = net
            .core
            .create_source(net.now, ROOM, &uuid(BOT), &uuid(STREAM))
            .expect("a source")
            .source_id;
        let levels = Arc::new(Mutex::new(Vec::new()));
        let told = levels.clone();
        net.core
            .attach_source(&id, Box::new(move |level| told.lock().unwrap().push(level)))
            .expect("nobody plays it yet");
        net.flush();
        net.pump();
        Player { id, levels }
    }

    fn feed(&self, net: &mut Net, input: impl IntoIterator<Item = SourceInput>) {
        net.core.feed_source(net.now, &self.id, input).unwrap();
    }

    fn level(&self) -> Level {
        self.levels
            .lock()
            .unwrap()
            .last()
            .copied()
            .unwrap_or_default()
    }
}

/// Packet `n` of a sound: stereo Opus of one 20 ms frame, by its first byte.
fn packet(n: u8) -> Vec<u8> {
    vec![0xfc, n, 1, 2, 3, 4, 5, 6, 7, 8]
}

fn sound(numbers: std::ops::Range<u8>) -> Vec<SourceInput> {
    numbers.map(|n| SourceInput::Packet(packet(n))).collect()
}

/// A room of `n` people who receive, connected.
fn room(configure: &[fn(RtcConfig) -> RtcConfig]) -> Net {
    let mut net = Net::new();
    for (i, configure) in configure.iter().enumerate() {
        let user = i as u64 + 1;
        let client = net.join_with(ROOM, user, configure);
        net.publish(client, MediaKind::Audio, &format!("mic-{user}"));
    }
    net.connect_all();
    net
}

fn bot_track(net: &Net, i: usize) -> Option<Value> {
    let directory = &net.client(i).directory;
    directory.iter().find(|t| t["userId"] == uuid(BOT)).cloned()
}

struct Heard {
    at: Instant,
    pt: u8,
    seq: u16,
    timestamp: u32,
    payload: Vec<u8>,
}

/// What client `i` has received of the bot.
fn heard(net: &Net, i: usize) -> Vec<Heard> {
    let mid = bot_track(net, i).expect("the bot's track")["mid"]
        .as_str()
        .unwrap()
        .to_string();
    let received = net.client(i).received.iter();
    received
        .filter(|r| *r.mid == *mid)
        .map(|r| Heard {
            at: r.at,
            pt: *r.packet.header.payload_type,
            seq: r.packet.header.sequence_number,
            timestamp: r.packet.header.timestamp,
            payload: r.packet.payload.to_vec(),
        })
        .collect()
}

/// The packets of a sound among them, by number, without the silence.
fn numbers(heard: &[Heard]) -> Vec<u8> {
    let sound = heard.iter().filter(|h| h.payload.len() == packet(0).len());
    sound.map(|h| h.payload[1]).collect()
}

fn source_stats(net: &Net) -> Value {
    to_value(net.core.stats(net.now)).unwrap()["rooms"][0]["sources"][0].clone()
}

#[test]
fn everybody_hears_a_source_as_one_more_track_with_every_packet_on_its_20_ms() {
    let mut net = room(&[without_red, without_red]);
    let player = Player::new(&mut net);
    // Ten seconds, all at once.
    player.feed(&mut net, sound(0..250));
    player.feed(&mut net, sound(0..249));
    player.feed(&mut net, [SourceInput::End]);
    net.run_for(Duration::from_secs(11));

    for i in [0, 1] {
        let track = bot_track(&net, i).unwrap();
        assert_eq!(track["kind"], "audio");
        assert_eq!(track["streamId"], uuid(STREAM));

        let heard = heard(&net, i);
        let sound: Vec<&Heard> = heard.iter().filter(|h| h.payload.len() > 3).collect();
        // Those who were still being offered the track missed its start.
        assert!(sound.len() > 480, "{}", sound.len());
        assert_eq!(sound.last().unwrap().payload, packet(248));
        for pair in sound.windows(2) {
            assert_eq!(pair[1].at - pair[0].at, FRAME);
            assert_eq!(pair[1].seq, pair[0].seq.wrapping_add(1));
            assert_eq!(pair[1].timestamp, pair[0].timestamp + 960);
            assert_eq!(pair[1].payload[1], (pair[0].payload[1] + 1) % 250);
        }
    }
    assert_eq!(
        player.level(),
        Level {
            gone: 500,
            ended: 1
        }
    );
    assert_eq!(net.strays, 0);
}

#[test]
fn a_receiver_with_red_is_given_the_packet_before_again() {
    let mut net = room(&[with_red, without_red]);
    let player = Player::new(&mut net);
    net.run_for(Duration::from_secs(1));
    player.feed(&mut net, sound(0..20));
    net.run_for(Duration::from_secs(1));

    let opus = *net.client(0).pt_of(Codec::Opus);
    let config = net.client(0).rtc.codec_config();
    let red = config
        .iter()
        .find_map(|p| p.red())
        .expect("RED was negotiated");
    let on_red: Vec<Heard> = heard(&net, 0)
        .into_iter()
        .filter(|h| h.pt == *red)
        .collect();
    // Every packet but the first, and the last once more beside silence.
    assert_eq!(on_red.len(), 20);
    for (n, heard) in on_red.iter().enumerate() {
        let older = packet(n as u8);
        let offset = 960u32 << 10 | older.len() as u32;
        let mut expected = vec![0x80 | opus];
        expected.extend_from_slice(&offset.to_be_bytes()[1..]);
        expected.push(opus);
        expected.extend_from_slice(&older);
        if n < 19 {
            expected.extend_from_slice(&packet(n as u8 + 1));
        } else {
            expected.extend_from_slice(&STEREO_SILENCE);
        }
        assert_eq!(heard.payload, expected);
    }
    // One without it hears the same sound, each packet once.
    assert_eq!(numbers(&heard(&net, 1)), (0..20).collect::<Vec<_>>());
    let stats = source_stats(&net);
    assert_eq!(stats["played"], 20);
    assert!(stats["redundancyBps"].as_u64().unwrap() > 0, "{stats}");
}

#[test]
fn a_packet_too_large_to_repeat_goes_alone_and_whole() {
    let mut net = room(&[with_red]);
    let player = Player::new(&mut net);
    net.run_for(Duration::from_secs(1));
    // The largest there is, and two that would only just fit one datagram
    // each.
    let large: Vec<Vec<u8>> = [1275, 700, 700].map(|len| vec![0xfc; len]).to_vec();
    let input = large.iter().cloned().map(SourceInput::Packet);
    player.feed(
        &mut net,
        input.chain([SourceInput::End]).collect::<Vec<_>>(),
    );
    net.run_for(Duration::from_secs(1));
    let sizes: Vec<usize> = heard(&net, 0)
        .iter()
        .map(|h| h.payload.len())
        .filter(|len| *len > 3)
        .collect();
    // The last is repeated beside the silence that follows it.
    assert_eq!(sizes, [1275, 700, 700, 5 + 700 + 3]);
}

#[test]
fn a_source_with_nothing_to_play_keeps_its_track_alive_with_silence() {
    let mut net = room(&[without_red]);
    let player = Player::new(&mut net);
    net.run_for(Duration::from_secs(3));
    let idle = heard(&net, 0);
    assert!((7..=8).contains(&idle.len()), "{}", idle.len());
    assert!(idle.iter().all(|h| h.payload == SILENCE));
    assert!(
        idle.windows(2)
            .all(|w| w[1].at - w[0].at == Duration::from_millis(400))
    );

    // A sound begins on the next 20 ms, whenever that silence was due, and
    // the clock of its timestamps has run on meanwhile.
    let fed = net.now;
    player.feed(&mut net, sound(0..15));
    net.run_for(Duration::from_secs(1));
    let heard = heard(&net, 0);
    let after = &heard[idle.len()..];
    assert!(after[0].at - fed <= FRAME);
    assert_eq!(numbers(after), (0..15).collect::<Vec<_>>());
    let last = idle.last().unwrap();
    let ticks = ((after[0].at - last.at).as_millis() * 48) as u32;
    assert_eq!(after[0].timestamp, last.timestamp + ticks);
    assert_eq!(after[0].seq, last.seq + 1);
    // Five packets of silence end it, in the sound's own channels, so that
    // no receiver makes up more of it.
    let tail: Vec<Duration> = after[15..21].iter().map(|h| h.at - after[14].at).collect();
    assert!(after[15..].iter().all(|h| h.payload == STEREO_SILENCE));
    assert_eq!(tail, [20, 40, 60, 80, 100, 500].map(Duration::from_millis));
}

#[test]
fn a_flush_drops_what_is_held_a_pause_keeps_it_and_each_end_is_told_once() {
    let mut net = room(&[without_red]);
    let player = Player::new(&mut net);
    net.run_for(Duration::from_secs(1));

    player.feed(&mut net, sound(0..100));
    player.feed(&mut net, [SourceInput::End]);
    net.run_for(Duration::from_millis(200));
    player.feed(&mut net, [SourceInput::Pause]);
    net.run_for(Duration::from_millis(500));
    let paused_at = numbers(&heard(&net, 0)).len();
    assert!((9..=10).contains(&paused_at), "{paused_at}");
    assert_eq!(source_stats(&net)["paused"], true);
    player.feed(&mut net, [SourceInput::Resume]);
    net.run_for(Duration::from_millis(100));
    let resumed = numbers(&heard(&net, 0));
    assert_eq!(resumed, (0..resumed.len() as u8).collect::<Vec<_>>());
    assert!(resumed.len() >= paused_at + 4);

    // The end goes with the sound it belonged to.
    player.feed(&mut net, [SourceInput::Flush]);
    assert_eq!(
        player.level(),
        Level {
            gone: 101,
            ended: 1
        }
    );
    player.feed(&mut net, sound(200..203));
    player.feed(&mut net, [SourceInput::End]);
    net.run_for(Duration::from_secs(1));
    assert_eq!(
        player.level(),
        Level {
            gone: 105,
            ended: 2
        }
    );
    let all = numbers(&heard(&net, 0));
    assert_eq!(all[resumed.len()..], [200, 201, 202]);
}

#[test]
fn the_level_is_told_once_a_second_and_when_two_seconds_are_left() {
    let mut net = room(&[without_red]);
    let player = Player::new(&mut net);
    player.feed(&mut net, sound(0..225));
    net.run_for(Duration::from_secs(5));
    let gone: Vec<u64> = player
        .levels
        .lock()
        .unwrap()
        .iter()
        .map(|l| l.gone)
        .collect();
    // 126 gone leaves 99, less than two seconds; at 225 it has run dry.
    assert_eq!(gone, [50, 100, 126, 176, 225]);
}

#[test]
fn a_sound_that_comes_as_fast_as_it_is_played_has_no_gaps_when_packets_are_late() {
    let mut net = room(&[without_red]);
    let player = Player::new(&mut net);
    net.run_for(Duration::from_secs(1));
    // One packet every 20 ms, but each tenth 160 ms late with all behind it.
    let mut held = Vec::new();
    for n in 0..200u8 {
        held.push(SourceInput::Packet(packet(n)));
        if !(10..18).contains(&(n % 30)) {
            player.feed(&mut net, std::mem::take(&mut held));
        }
        net.run_for(FRAME);
    }
    net.run_for(Duration::from_secs(1));
    let heard = heard(&net, 0);
    let sound: Vec<&Heard> = heard.iter().filter(|h| h.payload.len() > 3).collect();
    assert_eq!(sound.len(), 200);
    assert!(sound.windows(2).all(|w| w[1].at - w[0].at == FRAME));
}

#[test]
fn a_media_server_that_was_held_up_goes_on_later_and_not_in_a_burst() {
    let mut net = room(&[without_red]);
    let player = Player::new(&mut net);
    net.run_for(Duration::from_secs(1));
    player.feed(&mut net, sound(0..100));
    net.run_for(Duration::from_millis(500));
    let before = heard(&net, 0).len();
    // The process does not run for a second.
    net.now += Duration::from_secs(1);
    net.run_for(Duration::from_millis(100));
    let heard = heard(&net, 0);
    assert!((5..=6).contains(&(heard.len() - before)), "{}", heard.len());
    let (last, next) = (&heard[before - 1], &heard[before]);
    assert_eq!(next.payload[1], last.payload[1] + 1);
    assert_eq!(next.seq, last.seq + 1);
    assert!(next.timestamp - last.timestamp >= 48_000);
}

#[test]
fn a_muted_source_plays_on_in_silence() {
    let mut net = room(&[without_red]);
    let player = Player::new(&mut net);
    net.run_for(Duration::from_secs(1));
    player.feed(&mut net, sound(0..100));
    net.core
        .change_source(net.now, &player.id, None, Some(true))
        .unwrap();
    net.run_for(Duration::from_secs(1));
    assert!(numbers(&heard(&net, 0)).is_empty());
    assert_eq!(source_stats(&net)["muted"], true);

    net.core
        .change_source(net.now, &player.id, None, Some(false))
        .unwrap();
    net.run_for(Duration::from_secs(2));
    let heard = numbers(&heard(&net, 0));
    assert!((49..=51).contains(&heard[0]), "{}", heard[0]);
    assert_eq!(heard, (heard[0]..100).collect::<Vec<_>>());
}

#[test]
fn a_source_moves_to_another_room_where_it_was_in_its_sound() {
    let mut net = room(&[without_red]);
    let there = net.join_with(OTHER_ROOM, 2, without_red);
    net.publish(there, MediaKind::Audio, "mic-2");
    net.connect_all();
    let player = Player::new(&mut net);
    net.run_for(Duration::from_secs(1));
    player.feed(&mut net, sound(0..100));
    net.run_for(Duration::from_millis(500));
    assert!(bot_track(&net, there).is_none());
    let here = numbers(&heard(&net, 0));

    net.core
        .change_source(net.now, &player.id, Some(OTHER_ROOM), None)
        .unwrap();
    net.run_for(Duration::from_secs(3));
    assert!(bot_track(&net, 0).is_none());
    let moved = numbers(&heard(&net, there));
    assert!(moved[0] >= here.len() as u8 && moved[0] < here.len() as u8 + 10);
    assert_eq!(*moved.last().unwrap(), 99);
}

#[test]
fn somebody_who_joins_later_hears_it_and_nothing_of_the_room_goes_to_the_source() {
    let mut net = room(&[without_red]);
    let player = Player::new(&mut net);
    player.feed(&mut net, sound(0..200));
    net.run_for(Duration::from_secs(1));
    let late = net.join_with(ROOM, 2, without_red);
    let mic = net.publish(late, MediaKind::Audio, "mic-2");
    net.connect_all();
    for _ in 0..50 {
        net.send_audio(late, mic, &[0; 40]);
        net.run_for(FRAME);
    }
    assert!(numbers(&heard(&net, late)).len() > 40);
    // The first of the two hears both, and there was nobody else to send to.
    assert_eq!(net.client(0).directory.len(), 2);
    assert_eq!(net.strays, 0);

    // The room is theirs until the last has left it, the source included.
    for client in [0, late] {
        let session = net.client(client).session_id.clone();
        net.core.delete_session(net.now, &session);
    }
    assert_eq!(net.core.health().rooms, 1);
    net.core.delete_source(net.now, &player.id);
    assert_eq!(net.core.health().rooms, 0);
}

#[test]
fn a_source_refuses_more_than_it_holds_and_what_is_no_packet() {
    let mut net = room(&[without_red]);
    let player = Player::new(&mut net);
    player.feed(&mut net, [SourceInput::Pause]);
    for _ in 0..MAX_SOURCE_ITEMS {
        player.feed(&mut net, [SourceInput::Packet(packet(0))]);
    }
    for one_more in [SourceInput::Packet(packet(0)), SourceInput::End] {
        assert!(matches!(
            net.core.feed_source(net.now, &player.id, [one_more]),
            Err(ApiError::LimitExceeded(_))
        ));
    }
    player.feed(&mut net, [SourceInput::Flush]);
    for wrong in [vec![], vec![0xfc; 1276]] {
        assert!(matches!(
            net.core
                .feed_source(net.now, &player.id, [SourceInput::Packet(wrong)]),
            Err(ApiError::InvalidRequest(_))
        ));
    }
}

#[test]
fn a_source_ends_when_nobody_comes_to_play_it_and_with_a_reset() {
    let mut net = room(&[without_red]);
    let created = net
        .core
        .create_source(net.now, ROOM, &uuid(BOT), &uuid(STREAM));
    let id = created.unwrap().source_id;
    net.run_for(Duration::from_secs(9));
    assert!(bot_track(&net, 0).is_some());
    net.run_for(Duration::from_secs(2));
    assert!(bot_track(&net, 0).is_none());
    let gone = net.core.feed_source(net.now, &id, []);
    assert_eq!(gone, Err(ApiError::UnknownSource));

    // Playing again, the same user takes over from themselves.
    let first = Player::new(&mut net);
    let second = Player::new(&mut net);
    assert!(net.core.feed_source(net.now, &first.id, []).is_err());
    assert!(net.core.feed_source(net.now, &second.id, []).is_ok());
    assert!(
        net.core
            .attach_source(&second.id, Box::new(|_| {}))
            .is_err()
    );
    net.core.reset(net.now);
    assert!(net.core.feed_source(net.now, &second.id, []).is_err());
    assert_eq!(net.core.health().rooms, 0);
}
