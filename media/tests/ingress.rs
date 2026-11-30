//! What the media server says about the tracks it receives: how much of a
//! publisher's voice its link loses on the way in.

mod common;

use std::time::Duration;

use common::*;
use str0m::format::Codec;
use str0m::media::MediaKind;

fn track_stats(net: &Net, i: usize) -> serde_json::Value {
    let stats = serde_json::to_value(net.core.stats(net.now)).unwrap();
    let id = &net.client(i).session_id;
    stats["rooms"][0]["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["sessionId"] == *id)
        .unwrap()["tracks"][0]
        .clone()
}

#[test]
fn the_stats_say_how_much_of_a_voice_its_publisher_s_link_loses() {
    let mut net = Net::new();
    let a = net.join(1);
    let b = net.join(2);
    net.publish(a, MediaKind::Audio, "mic-a");
    let mic_b = net.publish(b, MediaKind::Audio, "mic-b");
    net.connect_all();

    // Before any report, nothing is said about loss.
    let before = track_stats(&net, b);
    assert_eq!(before["kind"], "audio");
    assert!(before["lossFraction"].is_null(), "{before}");

    // B's link loses one packet in ten on the way in.
    let pt = net.client(b).pt_of(Codec::Opus);
    let mut worst = 0.0f64;
    for n in 0..400u64 {
        let seq = net.client(b).next_seq.get(&mic_b).copied().unwrap_or(1);
        if n % 10 == 5 {
            net.clients[b].lose_outgoing = Some((*pt, seq as u16));
        }
        net.send_audio(b, mic_b, &[0u8; 80]);
        net.step(Duration::from_millis(20));
        let loss = track_stats(&net, b)["lossFraction"].as_f64().unwrap_or(0.0);
        worst = worst.max(loss);
    }
    let after = track_stats(&net, b);
    eprintln!("B's microphone: {after}; worst loss reported {worst:.3}");
    assert!((0.05..0.15).contains(&worst), "{after}");
    assert!(after["jitterMs"].is_number(), "{after}");
    assert!(after["bitrateBps"].as_u64().unwrap() > 20_000, "{after}");

    // A's link loses nothing.
    assert!(track_stats(&net, a)["lossFraction"].as_f64().unwrap_or(0.0) == 0.0);
}
