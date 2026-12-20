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
    for join in [true, false] {
        reader.operation(op(Attend(event.id.clone(),event.occurrence_id.clone(),join)),|r|matches!(r,ResultView::Agenda(View::Meeting(e)) if e.signed_up==u64::from(join))).await;
    }
}
