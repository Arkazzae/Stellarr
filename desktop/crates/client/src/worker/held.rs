//! What was asked of private messages while the connection is lost, and the
//! private calls that were to start. The web puts such a question to the
//! server at once, whether its hub is there or not (adapters/friends.ts,
//! `decideEncryption` in webrtc.ts). Here it has to wait until the keys and
//! the lists were read again (`Chat::resume_direct`), so the connection is
//! tried right away instead of after its pause. When it is back what was
//! asked goes on, in its order; when there is still no server it is refused.
use super::*;
use crate::{e2ee::CallKeys, social::Op};

#[derive(Default)]
pub(super) struct Held {
    ops: VecDeque<Op>,
    calls: Vec<CallKeys>,
}

impl Held {
    pub fn add(&mut self, op: Op) {
        self.ops.push_back(op);
    }
    pub fn call(&mut self, ask: CallKeys) {
        self.calls.push(ask);
    }
    /// The calls that still want to start. One left meanwhile is not
    /// answered: that alone could make a new key.
    pub fn calls(&mut self) -> Vec<CallKeys> {
        let mut all = std::mem::take(&mut self.calls);
        all.retain(|ask| !ask.given_up());
        all
    }
    /// The next command. What waited goes before what was asked after it.
    pub async fn next(
        &mut self,
        offline: bool,
        commands: &mut mpsc::Receiver<Command>,
    ) -> Option<Command> {
        if !offline && let Some(op) = self.ops.pop_front() {
            return Some(Command::Social(op));
        }
        commands.recv().await
    }
    /// There is no server yet: what answers for everything that waited.
    pub fn refused(&mut self) -> Vec<View> {
        let all = self.ops.drain(..);
        all.map(|op| op.refused("Poczekaj na ponowne połączenie."))
            .collect()
    }
    /// The file was taken out of its message.
    pub fn detach(&mut self, file: &str) {
        self.ops
            .retain(|op| !matches!(op, Op::Attach { file: f, .. } if f.id == file));
    }
    /// The save of the file was given up; whether it waited.
    pub fn unsave(&mut self, file: &str) -> bool {
        let before = self.ops.len();
        self.ops.retain(|op| op.saves().as_deref() != Some(file));
        self.ops.len() < before
    }
    /// The transfer was cancelled; whether one waited.
    pub fn cancel(&mut self) -> bool {
        let before = self.ops.len();
        self.ops.retain(|op| !op.is_transfer());
        self.ops.len() < before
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

    #[test]
    fn a_save_given_up_while_it_waits_does_not_go() {
        let save = |id: &str| {
            Op::SaveFile(Box::new(crate::chat_ops::Attachment {
                id: id.into(),
                ..Default::default()
            }))
        };
        let mut held = Held::default();
        held.add(save("plan"));
        held.add(save("mapa"));
        assert!(held.unsave("plan") && !held.unsave("plan"));
        let refused = held.refused();
        assert!(matches!(&refused[..], [View::Unsaved(id, _)] if id == "mapa"));
    }

    #[test]
    fn a_call_left_while_it_waits_asks_for_no_key() {
        let mut held = Held::default();
        let (left, wanted) = (
            tokio::sync::oneshot::channel(),
            tokio::sync::oneshot::channel(),
        );
        held.call(CallKeys::Start("dm".into(), "maja".into(), left.0));
        held.call(CallKeys::Start("dm".into(), "maja".into(), wanted.0));
        drop(left.1);
        assert_eq!(held.calls().len(), 1);
        assert!(held.calls().is_empty());
        drop(wanted.1);
    }
}
