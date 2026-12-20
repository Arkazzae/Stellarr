use super::*;
use stellarr_client::chat_ops::admin::voice_members::{Change, Channel, Roster};

#[derive(Clone)]
pub(crate) enum Step {
    Member(Arc<Vec<Channel>>, Change),
    Confirm(Change),
}
fn local(label: impl Into<String>, step: Step) -> Choice {
    (label.into(), Pick::VoiceMember(Box::new(step)))
}
pub(super) fn menu() -> Choice {
    request("Uczestnicy rozmów", Request::VoiceMembers(None))
}
pub(super) fn list(t: &mut Tools, mut roster: Roster) {
    let channels = Arc::new(roster.channels);
    let mut items = vec![request("Odśwież", Request::VoiceMembers(None))];
    for from in channels.iter() {
        for member in roster.people.remove(&from.id).unwrap_or_default() {
            items.push(local(
                format!("{} · {}", member.display_name, from.name),
                Step::Member(
                    channels.clone(),
                    Change {
                        from: from.clone(),
                        member,
                        to: None,
                    },
                ),
            ));
        }
    }
    t.show(
        if items.len() == 1 {
            "Brak innych rozmówców"
        } else {
            "Uczestnicy rozmów"
        },
        "",
        items,
    )
}
pub(crate) fn choose(t: &mut Tools, step: Step, w: u32) {
    let mut items = vec![menu()];
    match step {
        Step::Member(channels, change) => {
            bots::info(
                &mut items,
                &format!(
                    "{} · {} · {}",
                    change.member.display_name, change.from.name, change.member.user_id
                ),
                w,
            );
            for dest in channels.iter().filter(|c| c.id != change.from.id) {
                items.push(local(
                    format!("Przenieś do… · {}", dest.name),
                    Step::Confirm(Change {
                        to: Some(dest.clone()),
                        ..change.clone()
                    }),
                ));
            }
            items.push(local("Rozłącz z rozmową…", Step::Confirm(change)));
            t.show("Moderacja głosu", "", items);
        }
        Step::Confirm(change) => {
            items[0].0 = "Anuluj".into();
            let (action, label) = match &change.to {
                None => ("Rozłącz", format!("Rozłącz z kanałem {}", change.from.name)),
                Some(to) => ("Przenieś", format!("{} → {}", change.from.name, to.name)),
            };
            bots::info(
                &mut items,
                &format!(
                    "{} · {} · {}",
                    change.member.display_name, change.member.user_id, label
                ),
                w,
            );
            items.push(request(
                action,
                Request::VoiceMembers(Some(Box::new(change))),
            ));
            t.show("Potwierdź zmianę", "", items)
        }
    }
}

#[test]
fn cancel_is_default_for_both_moderation_actions() {
    use stellarr_client::chat_ops::admin::voice_members::Participant;
    let mut t = Tools::default();
    let from = Channel {
        id: "1".into(),
        name: "Source".into(),
    };
    let dest = Channel {
        id: "2".into(),
        name: "Destination".into(),
    };
    let member = Participant {
        user_id: "abc".into(),
        display_name: "Speaker".into(),
    };
    for to in [None, Some(dest)] {
        let change = Change {
            member: member.clone(),
            from: from.clone(),
            to,
        };
        choose(&mut t, Step::Confirm(change.clone()), 320);
        assert!(matches!(
            t.choices[t.selected].1,
            Pick::Run(Op::Admin(Request::VoiceMembers(None)))
        ));
        assert!(t.choices.iter().any(|(_,p)|matches!(p, Pick::Run(Op::Admin(Request::VoiceMembers(Some(c)))) if **c==change)));
    }
}
