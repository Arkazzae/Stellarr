//! The cameras an activity shows: the others' who let it have theirs, and
//! yours once you do. On the web each activity has a room of its own on the
//! media server for them, apart from the call's (lib/activities/camera.ts),
//! and only people inside the activity are in it. Here the call carries that
//! room's signalling (`peer::cameras`), since the server gives the room to
//! the connection seated in the call. Your own activity shows only you, so
//! nothing of its camera is sent anywhere.
//!
//! The camera opens once. While the call sends it the activities get the
//! call's pictures; otherwise one of them opens it itself, the call's before
//! your own, and the other and the settings' preview are drawn from that.
use super::*;
use crate::chat_ops::activities::Lease;
use std::sync::{Mutex, MutexGuard};

/// What an activity wants of the cameras now.
#[derive(Clone, Debug)]
pub struct Cameras {
    /// Where the pictures go.
    pub showcase: Arc<Showcase>,
    /// The seat in an activity of the call; none in your own, which nobody
    /// else sees.
    pub lease: Option<Lease>,
    /// The other people it has a place for.
    pub watching: Vec<String>,
    /// You let it have yours.
    pub sending: bool,
}
impl Cameras {
    fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.showcase, &other.showcase)
            && self.lease == other.lease
            && self.watching == other.watching
            && self.sending == other.sending
    }
}

/// How far your camera is for the activity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shot {
    #[default]
    Waiting,
    /// It gives pictures, and the others were offered them.
    Open,
    /// It did not open, or went away.
    Lost,
}
/// The newest picture of each camera, written where the pictures come in
/// and drawn by the window.
pub struct Showcase {
    wake: Box<dyn Fn() + Send + Sync>,
    state: Mutex<Shown>,
}
#[derive(Default)]
struct Shown {
    others: HashMap<String, Arc<Picture>>,
    own: Option<Arc<Picture>>,
    shot: Shot,
    offered: bool,
    /// The number of the time you let it have your camera: what an earlier
    /// one still says changes nothing.
    run: u64,
    changed: bool,
}
impl std::fmt::Debug for Showcase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Showcase").finish_non_exhaustive()
    }
}
impl Showcase {
    /// `wake` is called when something changed that the window has not
    /// taken in; one call covers many changes.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            wake: Box::new(wake),
            state: Mutex::default(),
        })
    }
    fn state(&self) -> MutexGuard<'_, Shown> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn change(&self, change: impl FnOnce(&mut Shown) -> bool) {
        let wake = {
            let mut s = self.state();
            change(&mut s) && !std::mem::replace(&mut s.changed, true)
        };
        if wake {
            (self.wake)()
        }
    }
    /// Whether anything changed since this was last asked.
    pub fn take_change(&self) -> bool {
        std::mem::take(&mut self.state().changed)
    }
    /// The newest picture of someone else's camera.
    pub fn picture(&self, user: &str) -> Option<Arc<Picture>> {
        self.state().others.get(user).cloned()
    }
    /// The newest picture of yours, while the activity has it.
    pub fn own(&self) -> Option<Arc<Picture>> {
        self.state().own.clone()
    }
    pub fn shot(&self) -> Shot {
        self.state().shot
    }
    pub fn show(&self, user: &str, picture: Arc<Picture>) {
        self.change(|s| {
            s.others.insert(user.to_owned(), picture);
            true
        })
    }
    /// Pictures of only these people stay.
    pub(super) fn keep(&self, stays: impl Fn(&str) -> bool) {
        self.change(|s| {
            let before = s.others.len();
            s.others.retain(|user, _| stays(user));
            s.others.len() != before
        })
    }
    /// You let it have your camera; `alone` when nobody else is to see it.
    pub(super) fn start(&self, alone: bool) -> u64 {
        let mut s = self.state();
        s.run += 1;
        (s.shot, s.own, s.offered) = (Shot::Waiting, None, alone);
        s.run
    }
    /// It has your camera no more.
    fn stop(&self) {
        self.change(|s| {
            s.run += 1;
            s.shot = Shot::Waiting;
            s.own.take().is_some()
        })
    }
    fn progress(&self, run: u64, step: impl FnOnce(&mut Shown)) {
        self.change(|s| {
            if s.run != run || s.shot == Shot::Lost {
                return false;
            }
            step(s);
            if s.offered && s.own.is_some() {
                s.shot = Shot::Open
            }
            true
        })
    }
    /// A picture of your camera.
    pub(super) fn mine(&self, run: u64, picture: Arc<Picture>) {
        self.progress(run, |s| s.own = Some(picture))
    }
    /// The others in the activity were offered your camera.
    pub(super) fn offered(&self, run: u64) {
        if !self.state().offered {
            self.progress(run, |s| s.offered = true)
        }
    }
    pub(super) fn lose(&self, run: u64) {
        self.change(|s| {
            let news = s.run == run && s.shot != Shot::Lost;
            if news {
                (s.shot, s.own) = (Shot::Lost, None)
            }
            news
        })
    }
}

/// What a call tells of your camera, said by a test of the window.
#[cfg(feature = "fixtures")]
impl Showcase {
    pub fn filmed(&self, picture: Arc<Picture>) {
        let run = self.state().run;
        self.offered(run);
        self.mine(run, picture)
    }
    pub fn failed(&self) {
        let run = self.state().run;
        self.lose(run)
    }
}

/// What the call's loop hears of it.
#[derive(Clone, Debug)]
pub(super) struct Order {
    pub want: Cameras,
    /// The time you let it have your camera, as the showcase counts them.
    pub run: u64,
    /// The activity's own hold on the camera, while the call does not send
    /// it. Stopping it frees the device at once.
    pub permit: Option<Arc<video::Permit>>,
    /// The call the permit was given in, or none outside one.
    seat: Option<u64>,
}
impl Order {
    #[cfg(test)]
    pub fn watching(want: Cameras) -> Self {
        Self {
            want,
            run: 0,
            permit: None,
            seat: None,
        }
    }
    fn let_go(&mut self) {
        if let Some(permit) = self.permit.take() {
            permit.stop()
        }
    }
    /// The camera the activity is to have now, by its run.
    pub fn sending(&self) -> Option<u64> {
        self.want.sending.then_some(self.run)
    }
}

/// What an activity's own camera is opened with, as the web asks the
/// browser for it, and encoded as libwebrtc does a picture of that size.
pub(super) fn plan() -> video::Plan {
    video::Plan {
        main: video::profile::TILE,
        thumb: None,
        codec: str0m::format::Codec::Vp8,
    }
}

/// Your camera outside a call, for an activity only you see.
fn mirror(order: &Order, routes: &devices::Routes) {
    let Some(permit) = order.permit.clone() else {
        return;
    };
    let (routes, run) = (routes.clone(), order.run);
    let showcase = order.want.showcase.clone();
    let told = showcase.clone();
    let job = std::thread::Builder::new()
        .name("activity-camera".into())
        .spawn(move || {
            let start = Instant::now();
            let source = Source::Camera;
            let capture = video::Capture::start(source, permit.clone(), &routes, plan(), start);
            let Ok(mut capture) = capture else {
                return showcase.lose(run);
            };
            while !permit.revoked() {
                if capture.failure().is_some() {
                    return showcase.lose(run);
                }
                if let Some(picture) = capture.preview() {
                    showcase.mine(run, picture);
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        });
    if job.is_err() {
        told.lose(run)
    }
}

impl Controller {
    /// What the activities were last heard to want.
    #[cfg(feature = "fixtures")]
    pub fn wanted_cameras(&self) -> Vec<Cameras> {
        self.cameras.iter().map(|o| o.want.clone()).collect()
    }
    /// What each activity wants of the cameras, for as long as it runs: the
    /// call's before your own. One that is not among them lets all go.
    pub fn activity_cameras(&mut self, wanted: Vec<Cameras>) {
        if self.cameras.len() == wanted.len()
            && (self.cameras.iter().zip(&wanted)).all(|(o, w)| o.want.same(w))
        {
            return;
        }
        let mut before = std::mem::take(&mut self.cameras);
        let of = |o: &Order, w: &Cameras| Arc::ptr_eq(&o.want.showcase, &w.showcase);
        // An activity's hold on the camera goes with it.
        for gone in &mut before {
            if !wanted.iter().any(|w| of(gone, w)) {
                gone.let_go();
                gone.want.showcase.stop();
            }
        }
        let orders = wanted.into_iter().map(|want| {
            let known = before.iter().position(|o| of(o, &want));
            let (was, mut run, permit, seat) = match known.map(|at| before.swap_remove(at)) {
                Some(o) => (o.want.sending, o.run, o.permit, o.seat),
                None => (false, 0, None, None),
            };
            if want.sending && !was {
                run = want.showcase.start(want.lease.is_none());
            } else if was && !want.sending {
                want.showcase.stop();
            }
            Order {
                want,
                run,
                permit,
                seat,
            }
        });
        self.cameras = orders.collect();
        self.send();
    }
    /// The call is in another room, and its activity is left behind; your
    /// own goes on.
    pub(super) fn leave_activity(&mut self) {
        self.cameras.retain_mut(|order| {
            let left = order.want.lease.is_some();
            if left {
                order.let_go();
                order.want.showcase.stop();
            }
            !left
        });
    }
    /// Gives the camera to whoever may have it before the call hears of a
    /// change, so that it is never opened twice.
    pub(super) fn hold_camera(&mut self) {
        let seat = self.current.map(|_| self.generation);
        // The first that shows it holds it, and the other gets its pictures.
        let mut held = self.capture.is_some();
        let mut opens = None;
        for order in &mut self.cameras {
            // The seat in the call's activity went with the call.
            let gone = seat.is_none() && order.want.lease.is_some();
            if gone && order.want.sending {
                order.want.showcase.lose(order.run)
            }
            let holds = order.want.sending && !gone && !held;
            held |= holds;
            if !holds || order.seat != seat {
                order.let_go();
            }
            if holds && order.permit.is_none() {
                opens = Some(order)
            }
        }
        let Some(order) = opens else {
            return;
        };
        order.seat = seat;
        self.checks.lend_camera();
        order.permit = Some(Arc::new(if order.want.lease.is_some() {
            video::Permit::publish(false)
        } else {
            video::Permit::preview()
        }));
        // A test and a detached controller open no camera of the computer.
        if seat.is_none() && !cfg!(test) && !self.tx.is_closed() {
            mirror(order, &self.routes)
        }
    }
    /// The call's camera went off, and the activities' goes with it, as on
    /// the web.
    pub(super) fn camera_off(&mut self) {
        for order in &mut self.cameras {
            if std::mem::take(&mut order.want.sending) {
                order.want.showcase.stop();
            }
        }
    }
}
