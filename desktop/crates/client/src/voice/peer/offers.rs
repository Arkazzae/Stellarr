//! What this side sends besides its voice, and the offers that say so.
//!
//! The camera, the screen and its sound have a section each from the first
//! offer on, inactive until something goes in it. The web forgets a picture
//! once its sender says it is off, and takes it up again only when the media
//! server lists its section anew (webrtcRemoteMedia.ts `announce`,
//! webrtcSfuDirectory.ts `file`). The web's own camera gets a new section each
//! time it is turned on, and a new stream; here each run is offered anew on the
//! same section, and one that follows another at once waits until that is
//! withdrawn. Its stream is a new one too: a viewer whose own offer crossed the
//! withdrawal never hears of it, and tells the runs apart by nothing else.
use super::*;

/// What goes out as the camera, the screen and the screen's sound: the number
/// of its run, from one start to the stop.
pub(super) type Runs = [Option<u64>; 3];

#[derive(Default)]
pub(super) struct Offers {
    /// The offer that waits for its answer; there is never a second one.
    pending: Option<SdpPendingOffer>,
    /// What that offer says, and what the media server has taken.
    offered: Runs,
    carried: Runs,
}
impl Offers {
    pub(super) fn new(pending: SdpPendingOffer, offered: Runs) -> Self {
        Self {
            pending: Some(pending),
            offered,
            carried: Runs::default(),
        }
    }
    /// What the next offer says, once `wanted` is not what was taken.
    fn next(&self, wanted: Runs) -> Option<Runs> {
        if self.pending.is_some() {
            return None;
        }
        let mut next = wanted;
        for (next, carried) in next.iter_mut().zip(self.carried) {
            next.take_if(|run| carried.is_some_and(|carried| carried != *run));
        }
        (next != self.carried).then_some(next)
    }
    fn stands(&self, i: usize) -> bool {
        self.carried[i].is_some() && self.carried[i] == self.offered[i]
    }
}
/// Which way a section goes for what it carries.
pub(super) fn direction(run: Option<u64>) -> Direction {
    if run.is_some() {
        Direction::SendOnly
    } else {
        Direction::Inactive
    }
}
/// An offer as the media server is sent it, with the stream of each run. The
/// screen's sound goes with its picture.
pub(super) fn described(offer: &SdpOffer, runs: Runs) -> Value {
    let mut sdp = offer.to_sdp_string();
    for (source, run) in [Source::Camera, Source::Screen].into_iter().zip(runs) {
        if let Some(run) = run {
            let named = |stream: &str| format!("a=msid:{stream} ");
            sdp = sdp.replace(&named(source.name()), &named(&source.stream(run)))
        }
    }
    json!({"type":"offer","sdp":sdp})
}
impl Peer {
    /// The next offer, when what goes out changed and no other one waits. A
    /// change meanwhile is offered after the answer.
    pub(super) fn offer(&mut self, wanted: Runs) -> Option<Value> {
        let next = self.offers.next(wanted)?;
        let mut changes = self.rtc.sdp_api();
        for (mid, run) in [self.camera, self.screen, self.sound].into_iter().zip(next) {
            changes.set_direction(mid, direction(run))
        }
        let (offer, pending) = changes.apply()?;
        self.offers.offered = next;
        self.offers.pending = Some(pending);
        Some(described(&offer, next))
    }
    /// Whether an offer of this side waits for its answer. One of the media
    /// server's that crosses it is ignored whole, for the media server takes
    /// it back, answers this side's and makes its own again (webrtcSfu.ts
    /// `apply`).
    pub(super) fn offering(&self) -> bool {
        self.offers.pending.is_some()
    }
    /// Takes the answer; one nothing waits for comes too late and is ignored.
    pub(super) fn answered(&mut self, sdp: &str) -> ResultWire<()> {
        let answer = SdpAnswer::from_sdp_string(&unnamed(&self.rtc, sdp)).map_err(|_| INVALID)?;
        let Some(pending) = self.offers.pending.take() else {
            return Ok(());
        };
        let api = self.rtc.sdp_api();
        api.accept_answer(pending, answer).map_err(|_| CONNECT)?;
        self.offers.carried = self.offers.offered;
        Ok(())
    }
    /// Whether the media server takes the pictures of a source now.
    pub(super) fn carries(&self, source: Source) -> bool {
        self.offers.stands(usize::from(source == Source::Screen))
    }
    /// The same of the screen's sound.
    pub(super) fn carries_sound(&self) -> bool {
        self.offers.stands(2)
    }
}

#[cfg(test)]
mod tests;
