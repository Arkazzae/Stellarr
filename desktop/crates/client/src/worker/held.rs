//! What was asked of private messages while the connection is lost. The web
//! puts such a question to the server at once, whether its hub is there or
//! not (adapters/friends.ts). Here it has to wait until the keys and the
//! lists were read again (`Chat::resume_direct`), so the connection is tried
//! right away instead of after its pause. When it is back what was asked goes
//! on, in its order; when there is still no server it is refused.
use super::*;
use crate::social::Op;

#[derive(Default)]
pub(super) struct Held(VecDeque<Op>);

impl Held {
    pub fn add(&mut self, op: Op) {
        self.0.push_back(op);
    }
    /// The next command. What waited goes before what was asked after it.
    pub async fn next(
        &mut self,
        offline: bool,
        commands: &mut mpsc::Receiver<Command>,
    ) -> Option<Command> {
        if !offline && let Some(op) = self.0.pop_front() {
            return Some(Command::Social(op));
        }
        commands.recv().await
    }
    /// There is no server yet: what answers for everything that waited.
    pub fn refused(&mut self) -> Vec<View> {
        let all = self.0.drain(..);
        all.map(|op| op.refused("Poczekaj na ponowne połączenie."))
            .collect()
    }
    /// The file was taken out of its message.
    pub fn detach(&mut self, file: &str) {
        self.0
            .retain(|op| !matches!(op, Op::Attach { file: f, .. } if f.id == file));
    }
    /// The transfer was cancelled; whether one waited.
    pub fn cancel(&mut self) -> bool {
        let before = self.0.len();
        self.0.retain(|op| !op.is_transfer());
        self.0.len() < before
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        chat_ops::uploads::{Source, Waiting},
        social::Upload,
    };

    fn file() -> Waiting {
        Waiting::from(Source::Bytes {
            name: "trasa.txt".into(),
            data: Arc::from(*b"trasa"),
        })
    }
    fn attach(file: &Waiting) -> Op {
        Op::Attach {
            conversation: "dm".into(),
            peer: "maja".into(),
            file: file.clone(),
            sealed: false,
        }
    }

    #[tokio::test]
    async fn what_waited_goes_first_and_in_its_order() {
        let (tx, mut commands) = mpsc::channel(4);
        let mut held = Held::default();
        held.add(Op::Invite("maja".into()));
        held.add(Op::Refresh);
        assert!(tx.send(Command::Badge).await.is_ok());
        // Nothing of it leaves before the connection is back.
        let next = held.next(true, &mut commands).await;
        assert!(matches!(next, Some(Command::Badge)));
        assert!(tx.send(Command::Badge).await.is_ok());
        let next = held.next(false, &mut commands).await;
        assert!(matches!(next, Some(Command::Social(Op::Invite(_)))));
        let next = held.next(false, &mut commands).await;
        assert!(matches!(next, Some(Command::Social(Op::Refresh))));
        let next = held.next(false, &mut commands).await;
        assert!(matches!(next, Some(Command::Badge)));
    }

    #[test]
    fn a_file_taken_out_or_cancelled_meanwhile_does_not_go() {
        let (first, second) = (file(), file());
        let mut held = Held::default();
        held.add(attach(&first));
        held.add(attach(&second));
        held.add(Op::SendFile {
            conversation: "dm".into(),
            peer: "maja".into(),
            text: String::new(),
            key: "key".into(),
            files: vec![file()],
        });
        held.detach(&first.id);
        assert!(held.cancel());
        assert!(!held.cancel());
        // Its chip offers to try again.
        let refused = held.refused();
        assert!(
            matches!(&refused[..], [View::Upload(id, Upload::Failed)] if *id == second.id),
            "{refused:?}"
        );
        assert!(held.refused().is_empty());
    }
}
