//! A browser whose signals from the media server arrive late: a link that
//! holds them back behind a download, or a page too busy to read them. The
//! hub delivers every signal in order, so late is never lost, and the media
//! server must not act as if it were.

mod common;

use std::time::Duration;

use common::*;
use str0m::media::MediaKind;

/// B joins a call where A speaks, and everything the media server tells B
/// arrives `late`. Returns how long after joining B was connected.
fn join_with_signals_held_for(late: Duration) -> Duration {
    let mut net = Net::new();
    let a = net.join(1);
    let mic_a = net.publish(a, MediaKind::Audio, "a");
    net.run_until(Duration::from_secs(5), |n| n.client(a).is_connected());

    let b = net.join(2);
    net.clients[b].held = Some(Vec::new());
    net.publish(b, MediaKind::Audio, "b");
    let joined = net.now;
    net.run_for(late);
    assert!(!net.client(b).is_connected());
    // The offer of A's microphone waits for B: it is not taken back and
    // made again with other sections, which B could no longer apply.
    assert_eq!(net.signals_of(b, "offer").len(), 1);

    net.release(b);
    net.run_until(Duration::from_secs(5), |n| {
        n.client(b).is_connected() || n.client(b).closed.is_some()
    });
    assert_eq!(net.client(b).closed, None);
    assert!(net.client(b).answer_results.iter().all(Result::is_ok));
    let connected = net.now - joined;

    // A's voice reaches B on the section the offer named: a packet every
    // 20 ms.
    let mid = net.client(b).directory[0]["mid"]
        .as_str()
        .unwrap()
        .to_string();
    let before = net.client(b).received_on(&mid).len();
    let mut feeds = vec![Feed::voice(a, mic_a, 1, 80)];
    play(&mut net, &mut feeds, Duration::from_secs(1));
    assert!(net.client(b).received_on(&mid).len() > before + 40);
    connected
}

#[test]
fn a_join_whose_signals_arrive_late_connects_as_soon_as_they_do() {
    for late in [Duration::from_secs(14), Duration::from_secs(25)] {
        let connected = join_with_signals_held_for(late);
        eprintln!("signals {late:?} late: connected after {connected:?}");
        assert!(connected < late + Duration::from_secs(1), "{connected:?}");
    }
}

/// As the web client does it: the moment it applies the answer to its first
/// offer, it offers again, and ignores the media server's offers that reach it
/// while that offer is out.
#[test]
fn a_late_join_that_offers_again_at_once_connects() {
    let mut net = Net::new();
    let a = net.join(1);
    net.publish(a, MediaKind::Audio, "a");
    net.run_until(Duration::from_secs(5), |n| n.client(a).is_connected());

    let b = net.join(2);
    net.clients[b].held = Some(Vec::new());
    let mic_b = net.publish(b, MediaKind::Audio, "b");
    let joined = net.now;
    net.run_for(Duration::from_secs(14));
    let kinds: Vec<String> = net.clients[b]
        .held
        .as_ref()
        .unwrap()
        .iter()
        .map(|e| e["kind"].as_str().unwrap().to_string())
        .collect();
    eprintln!("held for B after 14 s: {kinds:?}");

    assert_eq!(net.release_one(b).as_deref(), Some("answer"));
    net.offer(b, |api| {
        api.set_direction(mic_b, str0m::media::Direction::Inactive)
    })
    .1
    .unwrap();
    net.release(b);
    net.run_until(Duration::from_secs(5), |n| {
        n.client(b).is_connected() || n.client(b).closed.is_some()
    });
    eprintln!(
        "offers B saw: {:?}, answers: {:?}, connected after {:?}, closed {:?}",
        net.client(b).offers_seen,
        net.client(b).answer_results,
        net.now - joined,
        net.client(b).closed
    );
    assert!(net.client(b).is_connected());
    assert_eq!(net.client(b).closed, None);
}

/// His join as the logs tell it: the web client re-offers the moment it has
/// the first answer, and then the offer the media server makes after that
/// collision goes unanswered past 10 seconds as well.
#[test]
fn a_late_join_whose_offer_after_the_collision_is_answered_late_connects() {
    let mut net = Net::new();
    let a = net.join(1);
    let mic_a = net.publish(a, MediaKind::Audio, "a");
    net.run_until(Duration::from_secs(5), |n| n.client(a).is_connected());

    let b = net.join(2);
    net.clients[b].held = Some(Vec::new());
    let mic_b = net.publish(b, MediaKind::Audio, "b");
    net.run_for(Duration::from_secs(14));
    assert_eq!(net.release_one(b).as_deref(), Some("answer"));
    net.offer(b, |api| {
        api.set_direction(mic_b, str0m::media::Direction::Inactive)
    })
    .1
    .unwrap();
    // B gets what was held up to the answer to its second offer; the media
    // server's offer that follows it reaches B more than ten seconds late.
    while let Some(kind) = net.release_one(b) {
        if kind == "answer" {
            break;
        }
    }
    net.run_for(Duration::from_secs(11));
    net.release(b);
    net.run_for(Duration::from_secs(2));
    eprintln!(
        "offers B saw: {:?}, answers: {:?}, closed {:?}",
        net.client(b).offers_seen,
        net.client(b).answer_results,
        net.client(b).closed
    );
    assert!(net.client(b).answer_results.iter().all(Result::is_ok));
    assert_eq!(net.client(b).closed, None);
    let mid = net.client(b).directory[0]["mid"]
        .as_str()
        .unwrap()
        .to_string();
    let before = net.client(b).received_on(&mid).len();
    let mut feeds = vec![Feed::voice(a, mic_a, 1, 80)];
    play(&mut net, &mut feeds, Duration::from_secs(1));
    assert!(net.client(b).received_on(&mid).len() > before + 40);
}
