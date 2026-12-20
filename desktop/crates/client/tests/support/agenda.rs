use super::*;
use stellarr_client::chat_ops::{
    Op, ResultView,
    agenda::{Request::*, View, utc_after},
};
pub(super) async fn exercise(reader: &mut Reader) {
    let op = Op::Agenda;
    reader
        .operation(op(Inbox(None)), |r| {
            matches!(r, ResultView::Agenda(View::Inbox(_)))
        })
        .await;
    reader
        .operation(op(ReadAll), |r| {
            matches!(r, ResultView::Agenda(View::Changed(..)))
        })
        .await;
    let at = utc_after(90);
    reader
        .operation(op(Save(None, "Later".into(), at.clone())), |r| {
            matches!(r, ResultView::Agenda(View::Changed(_, Schedule)))
        })
        .await;
    let id = std::cell::RefCell::new(None);
    reader
        .operation(op(Schedule), |r| {
            let ResultView::Agenda(View::Schedule(msgs)) = r else {
                return false;
            };
            let m = &msgs[0];
            id.replace(Some(m.id.clone()));
            m.content.as_deref() == Some("Later")
        })
        .await;
    let id = id.into_inner().unwrap();
    reader
        .operation(op(Save(Some(id.clone()), "Edited".into(), at)), |r| {
            matches!(r, ResultView::Agenda(View::Changed(_, Schedule)))
        })
        .await;
    reader
        .operation(op(Cancel(id)), |r| {
            matches!(r, ResultView::Agenda(View::Changed(_, Schedule)))
        })
        .await;
    reader
        .operation(
            op(Schedule),
            |r| matches!(r,ResultView::Agenda(View::Schedule(messages)) if messages.is_empty()),
        )
        .await;
    reader
        .operation(
            op(Create {
                name: "Games".into(),
                place: "Club".into(),
                description: String::new(),
                start: utc_after(120),
                end: utc_after(180),
            }),
            |r| matches!(r,ResultView::Agenda(View::Meeting(e)) if e.name=="Games"),
        )
        .await;
    let event = std::cell::RefCell::new(None);
    reader
        .operation(op(Events), |r| {
            let ResultView::Agenda(View::Events(events)) = r else {
                return false;
            };
            event.replace(Some(events[0].clone()));
            true
        })
        .await;
    let event = event.into_inner().unwrap();
    recurring(reader).await;
    for join in [true, false] {
        reader.operation(op(Attend(event.id.clone(),event.occurrence_id.clone(),join)),|r|matches!(r,ResultView::Agenda(View::Meeting(e)) if e.signed_up==u64::from(join))).await;
    }
}
async fn recurring(reader: &mut Reader) {
    use stellarr_client::chat_ops::{
        admin,
        agenda::events::{Action, Draft},
    };
    let op = |action| Op::Agenda(Calendar(action));
    let voice = std::cell::RefCell::new(None);
    reader
        .operation(
            Op::Admin(admin::Request::CreateChannel("venue".into(), "voice")),
            |v| {
                let ResultView::Admin(admin::Panel::UpdatedChannel(room)) = v else {
                    return false;
                };
                voice.replace(Some(room.id.clone()));
                true
            },
        )
        .await;
    let mut draft = Draft {
        original: None,
        name: "Weekly".into(),
        description: "Guest".into(),
        start: utc_after(150),
        end: utc_after(180),
        zone: "Europe/Warsaw".into(),
        repeat: "weekly".into(),
        voice: voice.take(),
        place: String::new(),
        announce: Some(reader.channel.clone()),
        seats: Some(1),
    };
    let latest = std::cell::RefCell::new(None);
    reader
        .operation(op(Action::Save(Box::new(draft.clone()))), |v| {
            let ResultView::Agenda(View::Meeting(e)) = v else {
                return false;
            };
            latest.replace(Some(e.version()));
            e.announce_message_id.is_some()
                && e.place.channel_id == draft.voice
                && e.repeat == "weekly"
                && e.time_zone == "Europe/Warsaw"
        })
        .await;
    let v = latest.take().unwrap();
    reader
        .operation(
            Op::Agenda(Attend(v.id.clone(), v.occurrence.clone(), true)),
            |r| {
                let ResultView::Agenda(View::Meeting(e)) = r else {
                    return false;
                };
                latest.replace(Some(e.version()));
                e.signed_up == 1
            },
        )
        .await;
    reader.operation(op(Action::People(v,None)),|r| matches!(r,ResultView::Agenda(View::People(p)) if p.people.len()==1 && p.people[0].state=="signed")).await;
    draft.original = latest.take();
    draft.name = "Weekly revised".into();
    draft.announce = None;
    reader
        .operation(op(Action::Save(Box::new(draft))), |r| {
            let ResultView::Agenda(View::Meeting(e)) = r else {
                return false;
            };
            latest.replace(Some(e.version()));
            e.name == "Weekly revised"
        })
        .await;
    reader
        .operation(op(Action::Cancel(latest.take().unwrap())), |r| {
            matches!(r, ResultView::Agenda(View::Changed(_, Events)))
        })
        .await;
}
