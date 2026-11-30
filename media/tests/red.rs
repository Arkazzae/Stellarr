//! Voices sent with redundancy (RED, RFC 2198), as Chromium sends them once
//! the media server lists RED before Opus: forwarded as they came to a
//! receiver that has RED, relabelled for one that numbers Opus otherwise, and
//! cut down to their newest frames for one that has no RED.

mod common;

use std::time::Duration;

use common::*;
use serde_json::to_value;
use str0m::RtcConfig;
use str0m::format::Codec;
use str0m::media::{MediaKind, Pt};

fn with_red(c: RtcConfig) -> RtcConfig {
    c.clear_codecs().enable_opus(true, true)
}

fn without_red(c: RtcConfig) -> RtcConfig {
    c.clear_codecs().enable_opus(true, false)
}

/// The RED payload type client `i` negotiated, if it did.
fn red_pt(net: &Net, i: usize) -> Option<Pt> {
    net.client(i)
        .rtc
        .codec_config()
        .iter()
        .find(|p| p.spec().codec == Codec::Opus)
        .and_then(|p| p.red())
}

/// A RED payload of the previous frame and the newest, both labelled `pt`,
/// as Chromium sends every packet of its voice.
fn red_payload(pt: Pt, previous: &[u8], newest: &[u8]) -> Vec<u8> {
    let pt = *pt;
    let len = previous.len();
    let mut out = vec![
        0x80 | pt,
        (960u32 >> 6) as u8,
        (((960u32 & 0x3f) << 2) as u8) | (len >> 8) as u8,
        len as u8,
        pt,
    ];
    out.extend_from_slice(previous);
    out.extend_from_slice(newest);
    out
}

/// The mid of the section that carries `user`'s voice for client `i`.
fn voice_of(net: &Net, i: usize, user: u64) -> String {
    net.client(i)
        .directory
        .iter()
        .find(|t| t["userId"] == uuid(user) && t["kind"] == "audio")
        .and_then(|t| t["mid"].as_str())
        .unwrap_or_else(|| panic!("client {i} hears no voice of user {user}"))
        .to_string()
}

/// What client `i` received on `mid`: payload type and payload.
fn received(net: &Net, i: usize, mid: &str) -> Vec<(Pt, Vec<u8>)> {
    net.client(i)
        .received_on(mid)
        .iter()
        .map(|p| (p.header.payload_type, p.payload.to_vec()))
        .collect()
}

/// Rewrites the audio payload types of an offer, as a browser that numbers
/// Opus 109 and RED 120 would send it.
fn renumbered(sdp: String) -> String {
    let relabel = |number: &str| match number {
        "111" => "109".to_string(),
        "63" => "120".to_string(),
        other => other.to_string(),
    };
    sdp.split("\r\n")
        .map(|line| {
            let audio = ["m=audio", "a=rtpmap:", "a=fmtp:", "a=rtcp-fb:"]
                .iter()
                .any(|p| line.starts_with(p));
            if !audio {
                return line.to_string();
            }
            let mut out = String::new();
            let mut number = String::new();
            for ch in line.chars() {
                if ch.is_ascii_digit() {
                    number.push(ch);
                    continue;
                }
                out.push_str(&relabel(&number));
                number.clear();
                out.push(ch);
            }
            out.push_str(&relabel(&number));
            out
        })
        .collect::<Vec<_>>()
        .join("\r\n")
}

#[test]
fn a_receiver_with_red_gets_the_voice_as_it_came_and_one_without_its_newest_frames() {
    let mut net = Net::new();
    let speaker = net.join_with(ROOM, 1, with_red);
    let red = net.join_with(ROOM, 2, with_red);
    let plain = net.join_with(ROOM, 3, without_red);
    let mic = net.publish(speaker, MediaKind::Audio, "mic");
    net.publish(red, MediaKind::Audio, "mic-2");
    net.publish(plain, MediaKind::Audio, "mic-3");
    net.connect_all();

    let speaker_red = red_pt(&net, speaker).expect("the speaker negotiated RED");
    assert!(red_pt(&net, red).is_some());
    assert_eq!(red_pt(&net, plain), None);
    let opus = net.client(speaker).pt_of(Codec::Opus);

    let mut sent = Vec::new();
    for n in 0..10u8 {
        let payload = red_payload(opus, &[n, 0xaa], &[n, 0xbb, 0xcc]);
        net.send(speaker, mic, speaker_red, &payload);
        sent.push(payload);
        net.step(Duration::from_millis(20));
    }

    let on_red = voice_of(&net, red, 1);
    let red_rx = red_pt(&net, red).unwrap();
    let expected: Vec<(Pt, Vec<u8>)> = sent.iter().map(|p| (red_rx, p.clone())).collect();
    assert_eq!(received(&net, red, &on_red), expected);

    let on_plain = voice_of(&net, plain, 1);
    let opus_rx = net.client(plain).pt_of(Codec::Opus);
    let expected: Vec<(Pt, Vec<u8>)> = (0..10u8).map(|n| (opus_rx, vec![n, 0xbb, 0xcc])).collect();
    assert_eq!(received(&net, plain, &on_plain), expected);

    // The stats tell the newest frames from what repeats them.
    let stats = to_value(net.core.stats(net.now)).unwrap();
    let sessions = stats["rooms"][0]["sessions"].as_array().unwrap();
    let speaker_stats = sessions.iter().find(|s| s["userId"] == uuid(1)).unwrap();
    let track = &speaker_stats["tracks"][0];
    let bitrate = track["bitrateBps"].as_u64().unwrap();
    let redundancy = track["redundancyBps"].as_u64().unwrap();
    // Three bytes of newest frame for every five header bytes and two of
    // the previous one.
    assert!(bitrate > 0 && redundancy > 0, "{track}");
    assert_eq!(redundancy * 3, bitrate * 7, "{track}");
    let red_stats = sessions.iter().find(|s| s["userId"] == uuid(2)).unwrap();
    assert_eq!(red_stats["downlink"]["redundancy"], true);
}

#[test]
fn a_receiver_that_numbers_opus_otherwise_gets_every_frame_relabelled() {
    let mut net = Net::new();
    let speaker = net.join_with(ROOM, 1, with_red);
    let other = net.join_with(ROOM, 2, with_red);
    let mic = net.publish(speaker, MediaKind::Audio, "mic");
    let (_, result) = net.offer_with(
        other,
        |api| {
            api.add_media(
                MediaKind::Audio,
                str0m::media::Direction::SendOnly,
                Some("mic-2".into()),
                None,
                None,
            )
        },
        renumbered,
    );
    result.expect("the offer is accepted");
    net.connect_all();

    let opus = net.client(speaker).pt_of(Codec::Opus);
    let other_opus = net.client(other).pt_of(Codec::Opus);
    let other_red = red_pt(&net, other).expect("the other side negotiated RED");
    assert_eq!((*other_opus, *other_red), (109, 120));

    for n in 0..5u8 {
        let payload = red_payload(opus, &[n, 1], &[n, 2, 3]);
        net.send(speaker, mic, red_pt(&net, speaker).unwrap(), &payload);
        net.step(Duration::from_millis(20));
    }

    let mid = voice_of(&net, other, 1);
    let expected: Vec<(Pt, Vec<u8>)> = (0..5u8)
        .map(|n| (other_red, red_payload(other_opus, &[n, 1], &[n, 2, 3])))
        .collect();
    assert_eq!(received(&net, other, &mid), expected);
}

#[test]
fn a_red_payload_that_does_not_add_up_goes_nowhere_and_plain_opus_passes_beside_it() {
    let mut net = Net::new();
    let speaker = net.join_with(ROOM, 1, with_red);
    let listener = net.join_with(ROOM, 2, with_red);
    let mic = net.publish(speaker, MediaKind::Audio, "mic");
    net.publish(listener, MediaKind::Audio, "mic-2");
    net.connect_all();

    let opus = net.client(speaker).pt_of(Codec::Opus);
    let red = red_pt(&net, speaker).unwrap();
    // The previous frame claims more bytes than follow.
    let mut short = red_payload(opus, &[1, 2, 3, 4], &[]);
    short.truncate(7);
    net.send(speaker, mic, red, &short);
    net.step(Duration::from_millis(20));
    // A block of another codec.
    let mut foreign = red_payload(opus, &[1], &[2]);
    foreign[0] = 0x80 | 13;
    net.send(speaker, mic, red, &foreign);
    net.step(Duration::from_millis(20));
    net.send(speaker, mic, opus, &[9, 9, 9]);
    net.step(Duration::from_millis(20));

    let mid = voice_of(&net, listener, 1);
    let opus_rx = net.client(listener).pt_of(Codec::Opus);
    assert_eq!(received(&net, listener, &mid), [(opus_rx, vec![9, 9, 9])]);
}

#[test]
fn padding_on_a_voice_goes_to_nobody_and_never_takes_a_voice_packet_s_place() {
    let mut net = Net::new();
    let speaker = net.join_with(ROOM, 1, with_red);
    let red = net.join_with(ROOM, 2, with_red);
    let plain = net.join_with(ROOM, 3, without_red);
    let mic = net.publish(speaker, MediaKind::Audio, "mic");
    net.publish(red, MediaKind::Audio, "mic-2");
    net.publish(plain, MediaKind::Audio, "mic-3");
    net.connect_all();

    // Chromium probes its uplink with padding on the voice's own stream,
    // numbered with it and labelled like it, in bursts: here more of it than
    // a voice may send in a second, between two voice packets.
    let opus = net.client(speaker).pt_of(Codec::Opus);
    let speaker_red = red_pt(&net, speaker).unwrap();
    net.send(speaker, mic, speaker_red, &red_payload(opus, &[1], &[2]));
    for _ in 0..200 {
        net.send(speaker, mic, speaker_red, &[]);
    }
    net.send(speaker, mic, speaker_red, &red_payload(opus, &[2], &[3]));
    net.step(Duration::from_millis(20));

    let numbers = |i: usize, mid: &str| -> Vec<u16> {
        net.client(i)
            .received_on(mid)
            .iter()
            .map(|p| p.header.sequence_number)
            .collect()
    };
    let on_red = voice_of(&net, red, 1);
    let red_rx = red_pt(&net, red).unwrap();
    assert_eq!(
        received(&net, red, &on_red),
        [
            (
                red_rx,
                red_payload(net.client(red).pt_of(Codec::Opus), &[1], &[2])
            ),
            (
                red_rx,
                red_payload(net.client(red).pt_of(Codec::Opus), &[2], &[3])
            ),
        ]
    );
    let on_plain = voice_of(&net, plain, 1);
    let opus_rx = net.client(plain).pt_of(Codec::Opus);
    assert_eq!(
        received(&net, plain, &on_plain),
        [(opus_rx, vec![2]), (opus_rx, vec![3])]
    );
    // The numbers run on past the padding, so no receiver counts it lost.
    for (i, mid) in [(red, &on_red), (plain, &on_plain)] {
        let seqs = numbers(i, mid);
        assert_eq!(seqs[1], seqs[0].wrapping_add(1), "{seqs:?}");
    }
}
