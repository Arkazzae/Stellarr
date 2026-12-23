//! What the activity in this call, and your own beside it, have of the
//! cameras (`voice::cameras`). The room of the one in the call on the media server has a connection and a task of its own (`room`),
//! as on the web (lib/activities/camera.ts), so nothing that befalls it
//! reaches the call. Only its few words with the server go over the call's
//! socket, for the server gives the room to the connection that has the seat
//! in the call.
mod room;
use super::*;
use crate::{chat_ops::activities::Lease, voice::cameras::Order};
use room::{Ask, Want, Word};
use std::{
    collections::VecDeque,
    net::IpAddr,
    sync::atomic::{AtomicBool, Ordering},
};
use tokio::{
    sync::{
        Notify,
        mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    },
    task::JoinSet,
};

/// Where the call's own sockets are, for the room's to follow.
#[derive(Clone)]
pub(super) struct Site {
    pub api: Api,
    pub ip: IpAddr,
    pub hub: IpAddr,
    /// The call's video clock, which its captures time their pictures by.
    pub clock: Instant,
}

/// A call to the hub that is not the voice call's own.
#[derive(Debug, PartialEq)]
pub(super) struct Call {
    pub method: &'static str,
    pub args: Value,
    pub of: Of,
}
/// What a call was for. A session has a number, so that an answer that comes
/// after its session went means nothing to the next.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Of {
    Open(u64, Lease),
    Close,
    Signal(u64),
}

struct Room {
    lease: Lease,
    showcase: Arc<Showcase>,
    want: Want,
    words: UnboundedSender<Word>,
    asks: UnboundedReceiver<Ask>,
    /// The session the room has or waits for, by its number, and what the
    /// server gave it: the grant, the session and the room's channel.
    session: Option<(u64, Option<[String; 3]>)>,
    /// Dropping it ends the task.
    _task: JoinSet<()>,
}

pub(super) struct Cameras {
    site: Site,
    /// The channel, by which the hub knows the activity's place.
    place: String,
    orders: Vec<Order>,
    /// The activities' own capture, with the permit it runs by.
    capture: Option<(Arc<video::Permit>, video::Capture)>,
    room: Option<Room>,
    sessions: u64,
    calls: VecDeque<Call>,
    sent: Vec<(u64, Of)>,
    /// Someone in the room starts watching: the next picture is a whole one.
    key: Arc<AtomicBool>,
    /// The layer of the call's camera the room gets, and whether it still
    /// waits for a whole picture of it.
    layer: video::Layer,
    turning: bool,
}
impl Cameras {
    pub fn new(site: Site, place: String) -> Self {
        Self {
            site,
            place,
            orders: vec![],
            capture: None,
            room: None,
            sessions: 0,
            calls: VecDeque::new(),
            sent: vec![],
            key: Arc::default(),
            layer: video::Layer::Main,
            turning: false,
        }
    }
    /// What the activities want now.
    pub fn order(&mut self, orders: &[Order]) {
        self.orders = orders.to_vec();
        let permit = self.orders.iter().find_map(|o| o.permit.as_ref());
        if let Some((held, _)) = &self.capture
            && !permit.is_some_and(|p| Arc::ptr_eq(p, held))
        {
            self.capture = None
        }
        let mut orders = self.orders.iter();
        let seated = orders.find_map(|o| Some((o.want.lease.clone()?, o)));
        let Some((lease, order)) = seated else {
            return self.end_room();
        };
        let (showcase, run) = (order.want.showcase.clone(), order.sending());
        let want = Want {
            watching: order.want.watching.clone(),
            run,
        };
        if let Some(room) = &self.room
            && (room.lease != lease || !Arc::ptr_eq(&room.showcase, &showcase))
        {
            self.end_room()
        }
        // Nothing connects before the page has a use for it.
        if self.room.is_none() && want != Want::default() {
            self.room = Some(self.begin(lease, showcase));
        }
        if let Some(room) = &mut self.room
            && room.want != want
        {
            room.want = want.clone();
            let _ = room.words.send(Word::Want(want));
        }
    }
    fn begin(&self, lease: Lease, showcase: Arc<Showcase>) -> Room {
        let ((words, inbox), (outbox, asks)) = (unbounded_channel(), unbounded_channel());
        let mut task = JoinSet::new();
        task.spawn(room::run(
            self.site.clone(),
            showcase.clone(),
            self.key.clone(),
            inbox,
            outbox,
        ));
        Room {
            lease,
            showcase,
            want: Want::default(),
            words,
            asks,
            session: None,
            _task: task,
        }
    }
    fn end_room(&mut self) {
        if let Some(mut room) = self.room.take() {
            room.showcase.keep(|_| false);
            self.close(room.session.take(), room.lease);
        }
    }
    /// The server is told once that a session is over. One it has not given
    /// yet is given back when it comes.
    fn close(&mut self, session: Option<(u64, Option<[String; 3]>)>, lease: Lease) {
        if let Some((_, Some([grant, ..]))) = session {
            self.command(lease, json!({"op":"close","grant":grant}), Of::Close)
        }
    }
    fn command(&mut self, lease: Lease, action: Value, of: Of) {
        let (install, access) = lease.parts();
        self.calls.push_back(Call {
            method: "ActivityCamera",
            args: json!([self.place, {"install":install,"access":access,"action":action}]),
            of,
        });
    }
    fn asked(&mut self, ask: Ask) {
        let Some(room) = &mut self.room else {
            return;
        };
        let lease = room.lease.clone();
        match ask {
            Ask::Open => {
                self.sessions += 1;
                room.session = Some((self.sessions, None));
                let of = Of::Open(self.sessions, lease.clone());
                self.command(lease, json!({"op":"open"}), of)
            }
            Ask::Close => {
                let session = room.session.take();
                self.close(session, lease)
            }
            Ask::Signal(kind, payload) => {
                let Some((number, Some([_, session, channel]))) = &room.session else {
                    return;
                };
                self.calls.push_back(Call {
                    method: "SendMediaSignal",
                    args: json!([{"channelId":channel,"sessionId":session,"kind":kind,"protocolVersion":1,"payload":payload.to_string()}]),
                    of: Of::Signal(*number),
                });
            }
        }
    }
    /// The call is in another room now. The activity of the last one is over
    /// with the seat there, and your own goes on.
    pub fn leave(&mut self, place: String) {
        let mut own = std::mem::take(&mut self.orders);
        own.retain(|o| o.want.lease.is_none());
        self.order(&own);
        self.calls.clear();
        self.sent.clear();
        self.place = place;
    }
    /// The call has its seat again on another connection. The session the
    /// room had went with the last one, and so did what was asked on it.
    pub fn moved(&mut self, site: Site) {
        self.site = site.clone();
        self.calls.clear();
        self.sent.clear();
        if let Some(room) = &mut self.room {
            room.session = None;
            let _ = room.words.send(Word::Moved(site));
        }
    }
    /// The next call to make over the call's socket. Nothing is lost when
    /// this is dropped before it gives one.
    pub async fn next_call(&mut self) -> Call {
        loop {
            if let Some(call) = self.calls.pop_front() {
                return call;
            }
            let Some(room) = &mut self.room else {
                return std::future::pending().await;
            };
            match room.asks.recv().await {
                Some(ask) => self.asked(ask),
                // A fault ended the task: your camera there is gone with it.
                None => {
                    if let Some(run) = room.want.run {
                        room.showcase.lose(run)
                    }
                    self.end_room()
                }
            }
        }
    }
    pub fn sent(&mut self, id: u64, of: Of) {
        self.sent.push((id, of));
    }
    /// What the hub answered to one of its calls.
    pub fn answer(&mut self, reply: &Value) {
        let Some(at) = self.sent.iter().position(|(id, _)| reply["id"] == *id) else {
            return;
        };
        let refused = reply["type"] == "error";
        let current = |room: &Room, n: u64| room.session.as_ref().is_some_and(|(m, _)| *m == n);
        match self.sent.swap_remove(at).1 {
            Of::Open(number, lease) => {
                let value = &reply["value"]["value"];
                let text = |key: &str| value[key].as_str().map(str::to_owned);
                let given = (|| Some([text("grant")?, text("sessionId")?, text("channelId")?]))();
                match (&mut self.room, given) {
                    (Some(room), given) if current(room, number) => {
                        let word = match given {
                            Some(_) => Word::Opened,
                            None => Word::Failed,
                        };
                        room.session = Some((number, given));
                        let _ = room.words.send(word);
                    }
                    (_, given) => self.close(Some((number, given)), lease),
                }
            }
            Of::Signal(number) if refused => {
                if let Some(room) = self.room.as_ref().filter(|r| current(r, number)) {
                    let _ = room.words.send(Word::Failed);
                }
            }
            Of::Signal(_) | Of::Close => {}
        }
    }
    /// An event the call's socket brought; those of other sessions pass.
    pub fn event(&self, frame: &Value) {
        let data = &frame["data"];
        let Some(room) = &self.room else { return };
        let Some((_, Some([_, session, channel]))) = &room.session else {
            return;
        };
        if data["sessionId"] != session.as_str() {
            return;
        }
        let word = match frame["name"].as_str() {
            Some("MediaSessionClosed") => Word::Failed,
            Some("MediaSignal")
                if data["channelId"] == channel.as_str() && data["protocolVersion"] == 1 =>
            {
                let payload = data["payload"].as_str().unwrap_or_default();
                let Ok(payload) = serde_json::from_str(payload) else {
                    return;
                };
                Word::Signal(data["kind"].as_str().unwrap_or_default().into(), payload)
            }
            _ => return,
        };
        let _ = room.words.send(word);
    }
    /// An activity has the camera itself, so nothing else may open it.
    pub fn holds(&self) -> bool {
        self.orders.iter().any(|o| o.permit.is_some())
    }
    /// The activities have the camera from the call.
    pub fn shares(&self) -> bool {
        !self.holds() && self.orders.iter().any(|o| o.want.sending)
    }
    /// The others in the call's activity have it from the call.
    fn relays(&self) -> bool {
        let seated = |o: &Order| o.want.lease.is_some() && o.want.sending;
        self.shares() && self.orders.iter().any(seated)
    }
    /// A picture of the camera, for your own tile in each activity.
    pub fn picture(&self, picture: &Arc<Picture>) {
        for order in &self.orders {
            if let Some(run) = order.sending() {
                order.want.showcase.mine(run, picture.clone())
            }
        }
    }
    /// The camera an activity had itself went.
    fn lose(&self) {
        for order in &self.orders {
            if let Some(run) = order.sending() {
                order.want.showcase.lose(run)
            }
        }
    }
    /// The call sends its camera's main layer, or holds it back for want of
    /// uplink and sends the thumb alone.
    pub fn follow(&mut self, main: bool) {
        let layer = if main {
            video::Layer::Main
        } else {
            video::Layer::Thumb
        };
        if layer != self.layer {
            (self.layer, self.turning) = (layer, true);
            self.key.store(true, Ordering::Relaxed);
        }
    }
    /// A picture the call's camera encoded. The web gives the activity the
    /// call's own track, so the main layer goes there too, while it is sent.
    pub fn packet(&mut self, packet: &video::Encoded) {
        if self.relays() && packet.layer == self.layer && (packet.keyframe || !self.turning) {
            self.turning = false;
            self.publish(packet)
        }
    }
    fn publish(&self, packet: &video::Encoded) {
        if let Some(room) = &self.room {
            let _ = room.words.send(Word::Picture(packet.clone()));
        }
    }
    /// The layer of the call's camera to make a whole picture of, if the
    /// room asked for one.
    pub fn key_wanted(&self) -> Option<video::Layer> {
        (self.relays() && self.key.swap(false, Ordering::Relaxed)).then_some(self.layer)
    }
    /// Runs the camera an activity has itself.
    pub fn tick(&mut self, routes: &devices::Routes) {
        let Some(permit) = self.orders.iter().find_map(|o| o.permit.clone()) else {
            return;
        };
        // Taken back or lost already: the next order says what follows.
        if permit.revoked() {
            self.capture = None;
            return;
        }
        if self.capture.is_none() {
            let (plan, clock) = (crate::voice::cameras::plan(), self.site.clock);
            let started =
                video::Capture::start(Source::Camera, permit.clone(), routes, plan, clock);
            self.capture = started.ok().map(|c| (permit.clone(), c));
        }
        let works = |(_, c): &mut (_, video::Capture)| c.failure().is_none();
        if !self.capture.as_mut().is_some_and(works) {
            // Stopped by the controller meanwhile, it did not fail.
            if !permit.revoked() {
                permit.stop();
                self.lose();
            }
            self.capture = None;
        }
        let Some((_, capture)) = self.capture.as_mut() else {
            return;
        };
        if self.key.swap(false, Ordering::Relaxed) {
            capture.request_keyframe(None);
        }
        let (packets, picture) = (capture.packets(), capture.preview());
        for packet in packets {
            self.publish(&packet)
        }
        if let Some(picture) = &picture {
            self.picture(picture)
        }
    }
}

#[cfg(test)]
mod tests;
