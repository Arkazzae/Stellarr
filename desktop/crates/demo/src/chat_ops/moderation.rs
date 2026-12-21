use super::*;
use stellarr_client::chat_ops::moderation::{Task, View};
pub(super) fn confirm(name: impl Into<String>, value: Task) -> Choice {
    let title = name.into();
    (title.clone(), Pick::Confirm(title, value))
}
impl Tools {
    pub(super) fn moderation(&mut self, view: View) {
        match view {
            // Only the server settings sheet reads these lists, and it takes
            // its own answers first.
            View::Members(..) | View::Invites(_) | View::Created(_) | View::Bans(_) => {}
            // A confirmed kick, ban or invite closes its card, as on the web.
            View::Done => *self = Self::default(),
            View::ChannelDeleted => self.show(
                tr!("Usunięto kanał", "Channel deleted", "Kanal gelöscht"),
                "",
                vec![],
            ),
        }
    }
    pub(super) fn confirmation(&mut self, title: String, task: Task, width: u32) {
        if matches!(task, Task::SendInvite(..)) {
            let mut rows = vec![(web!("friends.cancel").into(), Pick::Close)];
            admin::bots::info(&mut rows, &title, width);
            rows.push((web!("profile.inviteTitle").into(), Pick::Apply(task)));
            self.show(
                tr!("Wysłać zaproszenie?", "Send invite?", "Einladung senden?"),
                "",
                rows,
            );
            return;
        }
        let hint = if matches!(task, Task::Ban(..)) {
            tr!(
                "Powód blokady (opcjonalnie)",
                "Ban reason (optional)",
                "Sperrgrund (optional)"
            )
        } else {
            ""
        };
        self.show(
            title,
            hint,
            vec![
                (web!("friends.cancel").into(), Pick::Close),
                (web!("e2ee.card.confirm").into(), Pick::Apply(task)),
            ],
        );
        self.choices.pop();
    }
}

#[test]
fn cancel_never_emits_mutation() {
    let mut scene = ChatScene::connected(420, 580, "S".into(), "Me".into(), vec!["general".into()]);
    for task in [
        Task::DeleteChannel("a".into()),
        Task::DeleteRole("role".into()),
        Task::Kick("x".into()),
        Task::Ban("y".into(), String::new()),
        Task::Revoke("key".into()),
    ] {
        scene
            .tools
            .confirmation("Potwierdzenie".into(), task.clone(), 420);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(scene.take_action().is_none());
        scene
            .tools
            .confirmation("Potwierdzenie".into(), task.clone(), 420);
        scene.event(Event::Key(Key::Down), 0);
        scene.event(Event::Key(Key::Escape), 0);
        assert!(scene.take_action().is_none());
        scene
            .tools
            .confirmation("Potwierdzenie".into(), task.clone(), 420);
        scene.event(Event::Key(Key::Down), 0);
        scene.event(Event::Key(Key::Enter), 0);
        assert_eq!(
            scene.take_action(),
            Some(Action::Chat(0, Op::Moderate(task)))
        );
        scene.chat_result(0, ResultView::Moderated(View::Done));
    }
}
