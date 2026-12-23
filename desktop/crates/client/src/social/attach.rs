//! The files of a private message on their way up, each from the moment it is
//! added, as the web's attachment queue sends them (adapters/friends.ts
//! uploadAttachment). In an encrypted conversation a file leaves this device
//! only sealed, under a key that stays here until its message carries it.
use super::*;
use crate::chat_ops::uploads::{Jobs, Refusal, send_held};
use crate::e2ee::{Interlock, Uploaded, Vault};
use std::sync::Arc;
use tokio::sync::watch;

/// How far a waiting file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Upload {
    /// The bytes the connection has taken, of those to send.
    Going {
        sent: u64,
        total: u64,
    },
    /// On the server; the file's size.
    Ready(u64),
    Failed,
}

/// The uploads under way, by the id each file waits under. Each comes with
/// the conversations' keys as they were when it began.
#[derive(Default)]
pub(crate) struct Uploads(Jobs<String, (Uploaded, watch::Receiver<()>)>);

impl Uploads {
    /// Sends `file` for a message to `peer` in `conversation`, sealed or as
    /// it is. Answers at once when the server has it already in that form,
    /// or when that form is not allowed there: the same checks hold as for
    /// the message. One on its way already goes on.
    pub(crate) fn start(
        &mut self,
        api: Arc<Api>,
        vault: &Vault,
        [conversation, peer]: [String; 2],
        file: Waiting,
        sealed: bool,
    ) -> Option<Upload> {
        if let Some(size) = vault.uploaded(&conversation, &file.id, sealed) {
            return Some(Upload::Ready(size));
        }
        let allowed = if sealed {
            vault.ready(&conversation, &peer).is_ok()
        } else {
            vault.plain_for(&conversation, &peer)
        };
        if !allowed {
            return Some(Upload::Failed);
        }
        let Waiting { id, source } = file;
        if self.0.running(&id) {
            return None;
        }
        let (place, size) = (conversation.clone(), source.size());
        let (lock, switched) = (vault.interlock(), vault.protection(conversation.clone()));
        let (keys, away) = (vault.stops.subscribe(), vault.outage());
        self.0.run(place, id, size, |sent, total| {
            let job = vault.guarded(async move {
                let file = if sealed {
                    Uploaded::seal(&api, conversation, source, sent, total).await?
                } else {
                    let place = [&*conversation, &*peer];
                    plain_call(&api, &lock, &conversation, &peer).await?;
                    let (hold, held) = watch::channel(false);
                    let file = tokio::select! {
                        biased;
                        _ = switched => return Err(crate::e2ee::PLAIN_REFUSED),
                        why = over_outages(&api, &lock, place, away, hold) => return Err(why),
                        file = send_held(&api, source, sent, total, Some(held)) => file,
                    };
                    let file = file.map_err(|_| INVALID)?;
                    Uploaded::Plain {
                        conversation,
                        id: file.id,
                        size: file.size,
                    }
                };
                Ok((file, keys))
            });
            // The chip says the same of every failure, as on the web.
            async move { job.await.map_err(|_| Refusal::Server) }
        });
        None
    }
    pub(crate) fn cancel(&mut self, id: &str) {
        self.0.cancel(&id.to_owned())
    }
    pub(crate) fn busy(&self) -> bool {
        self.0.busy()
    }
    /// The next one to finish, with what its job left.
    pub(crate) async fn finished(&mut self) -> Option<Finished> {
        let (_, id, _, result) = self.0.finished().await?;
        Some(Finished { id, result })
    }
    /// The files whose count moved since the last look.
    pub(crate) fn progress(&mut self) -> impl Iterator<Item = View> + use<> {
        let moved = self.0.progress().into_iter();
        moved.map(|(_, id, sent, total)| View::Upload(id, Upload::Going { sent, total }))
    }
}

/// An upload that ended.
pub(crate) struct Finished {
    id: String,
    result: Result<(Uploaded, watch::Receiver<()>), Refusal>,
}
impl Finished {
    /// Leaves the file with `vault` for its message.
    pub(crate) fn keep(self, vault: &mut Vault) -> View {
        let kept = self
            .result
            .ok()
            .and_then(|(file, keys)| vault.keep_upload(self.id.clone(), file, &keys));
        View::Upload(self.id, kept.map_or(Upload::Failed, Upload::Ready))
    }
}

/// Holds a plain file on its way back while the connection is lost, as the
/// hub cannot say then that the conversation is encrypted now. It goes on
/// once the server says that it is not. Ends with why it may not go on.
async fn over_outages(
    api: &Api,
    lock: &Interlock,
    [conversation, peer]: [&str; 2],
    mut away: watch::Receiver<bool>,
    hold: watch::Sender<bool>,
) -> &'static str {
    loop {
        if away.wait_for(|away| *away).await.is_err() {
            return INVALID;
        }
        hold.send_replace(true);
        if away.wait_for(|away| !away).await.is_err() {
            return INVALID;
        }
        if let Err(why) = plain_call(api, lock, conversation, peer).await {
            return why;
        }
        hold.send_replace(false);
    }
}

/// The server's ids of a plain message's files. What it does not have yet
/// goes now, each once the conversation is still seen to be plain.
pub(super) async fn plain_files(
    api: &Api,
    lock: &Interlock,
    [conversation, peer]: [&str; 2],
    files: Vec<Result<String, Waiting>>,
) -> ResultWire<Vec<String>> {
    let mut ids = Vec::with_capacity(files.len());
    for file in files {
        ids.push(match file {
            Ok(id) => id,
            Err(file) => {
                plain_call(api, lock, conversation, peer).await?;
                crate::chat_ops::upload(api, file.source).await?.id
            }
        });
    }
    Ok(ids)
}
