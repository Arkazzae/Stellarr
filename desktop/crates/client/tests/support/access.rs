use super::*;
use stellarr_client::chat_ops::{
    Op, ResultView,
    admin::{
        Panel, Request,
        access::{Action, Rule, Target, View},
    },
};

pub(super) async fn exercise(reader: &mut Reader, channel: String, role: String) {
    let op = |action| Op::Admin(Request::Access(action));
    let section = std::cell::RefCell::new(None);
    reader
        .operation(op(Action::Section(None, "News".into())), |r| {
            let ResultView::Admin(Panel::Access(View::Section(s))) = r else {
                return false;
            };
            section.replace(Some(s.id.clone()));
            s.name == "News"
        })
        .await;
    let section = section.into_inner().unwrap();
    reader
        .operation(
            op(Action::Section(Some(section.clone()), "Archive".into())),
            |r| matches!(r,ResultView::Admin(Panel::Access(View::Section(s))) if s.name=="Archive"),
        )
        .await;
    for target in [Target::Section(section), Target::Channel(channel)] {
        for enabled in [true, false] {
            let rule = Rule {
                role_id: role.clone(),
                allow: if enabled {
                    vec!["viewChannel".into()]
                } else {
                    vec![]
                },
                deny: if enabled {
                    vec!["sendMessages".into()]
                } else {
                    vec![]
                },
            };
            reader
                .operation(
                    op(Action::Save(target.clone(), rule.clone())),
                    |r| matches!(r,ResultView::Admin(Panel::Access(View::Saved(t))) if t==&target),
                )
                .await;
            reader
                .operation(op(Action::List(target.clone())), |r| {
                    let ResultView::Admin(Panel::Access(View::Rules(t, roles, rules))) = r else {
                        return false;
                    };
                    t == &target
                        && roles.iter().any(|r| r.id == role)
                        && rules.iter().find(|r| r.role_id == role) == enabled.then_some(&rule)
                })
                .await;
        }
    }
    reader
        .operation(
            op(Action::Audit(None)),
            |r| matches!(r,ResultView::Admin(Panel::Access(View::Audit(rows))) if !rows.is_empty()),
        )
        .await;
}
