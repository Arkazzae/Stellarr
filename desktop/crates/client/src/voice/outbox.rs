//! What the call tells the window, handed over without waiting for it. The
//! call queues its updates here and goes straight on; a forwarder on the
//! chat's thread passes them to the window as fast as the window takes them.
//! While they wait, a picture, a preview, the speakers and the link reading
//! keep only their latest, so a busy window holds back neither the call's
//! sound nor more than one picture a stream.

use super::{Event, Output, Update};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};
use tokio::sync::Notify;

#[derive(Clone, Default)]
pub(super) struct Outbox(Arc<Shared>);

#[derive(Default)]
struct Shared {
    queue: Mutex<VecDeque<Event>>,
    posted: Notify,
}

impl Outbox {
    /// Queues an update for the window and returns at once.
    pub async fn emit(&self, event: Event) {
        let mut queue = self.0.queue.lock().unwrap();
        match queue.iter_mut().find(|queued| replaces(&event, queued)) {
            Some(queued) => *queued = event,
            None => queue.push_back(event),
        }
        drop(queue);
        self.0.posted.notify_one();
    }
    /// Hands what is queued to the window, in order, for as long as it runs.
    pub async fn forward(&self, out: &Output) {
        loop {
            let next = self.0.queue.lock().unwrap().pop_front();
            match next {
                Some(event) => out.emit(event).await,
                None => self.0.posted.notified().await,
            }
        }
    }
    #[cfg(test)]
    pub fn queued(&self) -> Vec<Event> {
        self.0.queue.lock().unwrap().drain(..).collect()
    }
}

/// Whether `new` makes the queued `old` pointless: a newer picture of the
/// same stream, preview, speakers or link reading of the same call.
fn replaces(new: &Event, old: &Event) -> bool {
    use Update::*;
    let (Event::Voice(new), Event::Voice(old)) = (new, old) else {
        return false;
    };
    match (new, old) {
        (Picture(g, track, _), Picture(h, other, _)) => g == h && track == other,
        (Preview(g, ..), Preview(h, ..))
        | (SharePreview(g, ..), SharePreview(h, ..))
        | (Speakers(g, _), Speakers(h, _))
        | (Link(g, ..), Link(h, ..)) => g == h,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::{Picture, Source, Track};

    fn track(user: &str) -> Track {
        Track {
            user: user.into(),
            stream: "camera".into(),
            source: Source::Camera,
            mid: user.into(),
        }
    }

    // A picture as the call sends it; what it holds does not matter here.
    fn picture() -> Arc<Picture> {
        Arc::new(Picture::new(2, 2, vec![0; Picture::size(2, 2)], 0).unwrap())
    }

    // The window took nothing for a while: each stream keeps its latest
    // picture, in the place its first one queued, and nothing else is lost.
    #[tokio::test]
    async fn a_busy_window_gets_the_latest_picture_and_every_change() {
        let mail = Outbox::default();
        for n in 0..200u64 {
            for user in ["mira", "emil"] {
                mail.emit(Event::Voice(Update::Picture(1, track(user), picture())))
                    .await;
            }
            mail.emit(Event::Voice(Update::Preview(1, n, picture())))
                .await;
            mail.emit(Event::Voice(Update::Speakers(1, vec![n.to_string()])))
                .await;
            if n % 50 == 0 {
                mail.emit(Event::Voice(Update::Connected(1))).await;
            }
        }
        mail.emit(Event::Voice(Update::Picture(2, track("mira"), picture())))
            .await;
        let shape: Vec<String> = mail
            .queued()
            .iter()
            .map(|e| match e {
                Event::Voice(Update::Picture(g, t, _)) => format!("{g} {}", t.user),
                Event::Voice(Update::Preview(g, epoch, _)) => format!("{g} preview {epoch}"),
                Event::Voice(Update::Speakers(g, s)) => format!("{g} speakers {}", s[0]),
                Event::Voice(Update::Connected(g)) => format!("{g} connected"),
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(
            shape,
            [
                "1 mira",
                "1 emil",
                "1 preview 199",
                "1 speakers 199",
                "1 connected",
                "1 connected",
                "1 connected",
                "1 connected",
                "2 mira",
            ]
        );
    }

    #[tokio::test]
    async fn the_forwarder_passes_updates_on_in_order() {
        let mail = Outbox::default();
        let (events, mut window) = tokio::sync::mpsc::channel(1);
        let out = Output {
            events,
            wake: Box::new(|| {}),
        };
        let forward = mail.forward(&out);
        let check = async {
            for g in 0..5 {
                mail.emit(Event::Voice(Update::Connected(g))).await;
            }
            for g in 0..5 {
                let Some(Event::Voice(Update::Connected(n))) = window.recv().await else {
                    panic!("not forwarded")
                };
                assert_eq!(n, g);
            }
        };
        tokio::select! {
            _ = forward => unreachable!(),
            _ = check => {}
        }
    }
}
