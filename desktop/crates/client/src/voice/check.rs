//! The settings' checks of the microphone, the speaker and the camera, and
//! the devices followed while the settings show them. They work outside a
//! call as well as in one. Each opens its device only while it runs: leaving
//! the settings ends them all, hiding the window ends the microphone's and
//! the camera's, as on the web, and so does joining a call.
use super::{
    audio::check::{Microphone, Speaker},
    devices::Choices,
    video::{Capture, Permit, Plan},
    *,
};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

/// Why a check could not go on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// The system keeps the device from the app.
    Denied,
    /// There is no such device.
    Missing,
    /// It would not open, or stopped.
    Failed,
}
/// How far a check has come.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Check<T> {
    #[default]
    Off,
    Opening,
    On(T),
    Failed(Trouble),
}
impl<T> Check<T> {
    /// Whether it runs, or is about to.
    pub fn running(&self) -> bool {
        matches!(self, Self::Opening | Self::On(_))
    }
}
/// What the microphone hears: the level the call's detector measures and the
/// marker of its peak, from 0 to 1, and whether the call would send it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Reading {
    pub level: f32,
    pub peak: f32,
    pub speaking: bool,
}

/// How often the devices are listed while the settings show them.
const EVERY: Duration = Duration::from_secs(2);
/// Cameras are listed once in this many turns: on Windows FFmpeg lists them,
/// which can take seconds.
const CAMERAS: u32 = 5;

/// The hardware's own marks, where listing the devices is dear: ALSA lists
/// one only by opening it. What a sound server and the kernel say of theirs
/// is among them. None where the list itself is asked for.
#[cfg(not(target_os = "linux"))]
fn hardware() -> Option<Vec<String>> {
    None
}
#[cfg(target_os = "linux")]
fn hardware() -> Option<Vec<String>> {
    Some({
        let sound = std::fs::read_dir("/dev/snd").into_iter().flatten();
        let mut marks: Vec<String> = sound
            .flatten()
            .filter_map(|entry| entry.path().to_str().map(str::to_owned))
            .collect();
        marks.sort();
        marks.push(format!("{:?}", video::cameras()));
        marks.extend(audio::watched().map(|listing| format!("{listing:?}")));
        marks
    })
}
/// Follows the devices on a thread of its own, until dropped.
#[derive(Debug)]
struct Watcher {
    _stop: mpsc::Sender<()>,
    fresh: Arc<Mutex<Option<Choices>>>,
}
impl Watcher {
    fn start() -> Option<Self> {
        let (stop, stopped) = mpsc::channel();
        let fresh = Arc::new(Mutex::new(None));
        let found = fresh.clone();
        std::thread::Builder::new()
            .name("device-list".into())
            .spawn(move || {
                follow_devices(&found, &stopped, EVERY, hardware, |cameras| match cameras {
                    Some(cameras) => Choices::beside(cameras),
                    None => Choices::scan(),
                })
            })
            .ok()?;
        Some(Self { _stop: stop, fresh })
    }
}
/// Lists the devices until `stopped`, telling only what changed. `list`
/// takes the cameras of the time before, or lists them too; where it cannot
/// say, the list before stands.
fn follow_devices(
    fresh: &Mutex<Option<Choices>>,
    stopped: &mpsc::Receiver<()>,
    every: Duration,
    mut hardware: impl FnMut() -> Option<Vec<String>>,
    mut list: impl FnMut(Option<Vec<video::Plugged>>) -> Option<Choices>,
) {
    let mut last: Option<(Option<Vec<String>>, Choices)> = None;
    for turn in 0u32.. {
        let marks = hardware();
        let same = marks.is_some() && last.as_ref().is_some_and(|(m, _)| *m == marks);
        if !same {
            let cameras = (marks.is_none() && !turn.is_multiple_of(CAMERAS))
                .then(|| last.as_ref().map(|(_, c)| c.plugged.clone()))
                .flatten();
            if let Some(now) = list(cameras) {
                if last.as_ref().is_none_or(|(_, before)| *before != now) {
                    *fresh.lock().unwrap() = Some(now.clone());
                }
                last = Some((marks, now));
            }
        }
        if !matches!(
            stopped.recv_timeout(every),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            return;
        }
    }
}

/// A camera's pictures, as the check takes them.
trait Shows {
    fn picture(&mut self) -> Option<Arc<Picture>>;
    fn failed(&mut self) -> bool;
}
impl Shows for Capture {
    fn picture(&mut self) -> Option<Arc<Picture>> {
        self.preview()
    }
    fn failed(&mut self) -> bool {
        self.failure().is_some() || self.ended()
    }
}
#[derive(Debug, Default)]
struct Looking {
    stop: AtomicBool,
    device: Mutex<Option<String>>,
    /// The capture's, so a call that wants the camera finds it let go of.
    permit: Mutex<Option<Arc<Permit>>>,
    state: Mutex<Check<Option<Arc<Picture>>>>,
}
impl Looking {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
    /// A new capture's permit; none once the check has ended.
    fn permit(&self) -> Option<Arc<Permit>> {
        let mut held = self.permit.lock().unwrap();
        if self.stopped() {
            return None;
        }
        Some(held.insert(Arc::new(Permit::preview())).clone())
    }
}
/// A camera check under way. Its device is free once it is dropped.
#[derive(Debug)]
struct Camera(Arc<Looking>);
impl Drop for Camera {
    fn drop(&mut self) {
        let mut held = self.0.permit.lock().unwrap();
        self.0.stop.store(true, Ordering::Release);
        if let Some(permit) = held.take() {
            permit.stop();
        }
    }
}
impl Camera {
    fn start(device: Option<String>) -> Option<Self> {
        let looking = Arc::new(Looking {
            device: Mutex::new(device),
            state: Mutex::new(Check::Opening),
            ..Default::default()
        });
        let shared = looking.clone();
        std::thread::Builder::new()
            .name("camera-check".into())
            .spawn(move || {
                look(&shared, |permit, device| {
                    // As the web's check asks for it: 1280 by 720, whatever
                    // the call's preset.
                    let routes = devices::Routes {
                        selected: [None, None, device],
                        ..Default::default()
                    };
                    let plan = Plan::new(Source::Camera, &routes, false, false);
                    Capture::start(Source::Camera, permit, &routes, plan, Instant::now()).ok()
                })
            })
            .ok()?;
        Some(Self(looking))
    }
}
/// Why a camera that would not open did not, as far as the system tells.
fn camera_trouble(device: Option<&str>) -> Trouble {
    #[cfg(target_os = "macos")]
    if permission::Keeper::leave(&permission::CAMERA) == permission::Leave::Refused {
        return Trouble::Denied;
    } else if video::cameras().is_empty() {
        return Trouble::Missing;
    }
    if !cfg!(target_os = "linux") {
        return Trouble::Failed;
    }
    let cameras = video::cameras();
    let camera = match device {
        Some(name) => video::chosen(&cameras, name),
        None => cameras.first(),
    };
    let Some(camera) = camera else {
        return Trouble::Missing;
    };
    match std::fs::File::open(&camera.path) {
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => Trouble::Denied,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Trouble::Missing,
        _ => Trouble::Failed,
    }
}
/// Shows the camera until stopped, going over to another when it is chosen.
/// One that fails is tried again only with another choice or a new check.
fn look<S: Shows>(
    shared: &Looking,
    mut open: impl FnMut(Arc<Permit>, Option<String>) -> Option<S>,
) {
    while let Some(permit) = shared.permit() {
        let device = shared.device.lock().unwrap().clone();
        let changed = || *shared.device.lock().unwrap() != device;
        *shared.state.lock().unwrap() = Check::Opening;
        let mut camera = open(permit.clone(), device.clone());
        while let Some(shown) = camera.as_mut()
            && !shared.stopped()
            && !changed()
        {
            if shown.failed() {
                break;
            }
            if let Some(picture) = shown.picture() {
                *shared.state.lock().unwrap() = Check::On(Some(picture));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        // The device closes before another opens, or why it failed is asked.
        drop(camera);
        permit.stop();
        if shared.stopped() || changed() {
            continue;
        }
        *shared.state.lock().unwrap() = Check::Failed(camera_trouble(device.as_deref()));
        while !shared.stopped() && !changed() {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// The checks under way, and the devices followed.
#[derive(Debug, Default)]
pub(super) struct Checks {
    watcher: Option<Watcher>,
    microphone: Option<Microphone>,
    speaker: Option<Speaker>,
    camera: Option<Camera>,
    /// The call or an activity has the camera: its own picture is what the
    /// check shows.
    pub mirror: bool,
    /// What was last shown, to tell a change.
    shown: Shown,
    /// Set by a test or a picture in place of a device.
    #[cfg(feature = "fixtures")]
    staged: Option<Shown>,
}
/// What the settings show of the checks.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shown {
    pub microphone: Check<Reading>,
    pub speaker: Check<()>,
    pub camera: Check<Option<Arc<Picture>>>,
}
impl Checks {
    pub fn watching(&self) -> bool {
        self.watcher.is_some()
    }
    /// Lays the settings as they are now on what runs.
    pub fn follow(&self, routes: &devices::Routes) {
        if let Some(microphone) = &self.microphone {
            microphone.follow(routes.tuning, &routes.selected[0]);
        }
        if let Some(speaker) = &self.speaker {
            speaker.follow(routes.tuning);
        }
        if let Some(camera) = &self.camera {
            let mut device = camera.0.device.lock().unwrap();
            if *device != routes.selected[2] {
                device.clone_from(&routes.selected[2]);
            }
        }
    }
    /// The call or an activity takes the camera: a check lets go of it at
    /// once, and goes on with what they show.
    pub fn lend_camera(&mut self) {
        self.mirror |= self.camera.take().is_some();
    }
}
impl Controller {
    /// What the call or an activity shows of the camera, while either has it.
    fn lent_camera(&self) -> Option<Option<Arc<Picture>>> {
        if self.capture.is_some() {
            return Some(self.preview.clone());
        }
        let order = self.cameras.iter().find(|o| o.permit.is_some())?;
        Some(order.want.showcase.own())
    }
    /// Whether the call's own camera is to be shown here.
    pub(super) fn sees_camera(&self) -> bool {
        self.routes.monitor && !self.stage.hidden || self.checks.mirror
    }
    /// Follows the devices that come and go, while the settings show them.
    pub fn watch_devices(&mut self, on: bool) {
        if !on {
            self.checks.watcher = None;
        } else if self.checks.watcher.is_none() && !self.tx.is_closed() {
            self.checks.watcher = Watcher::start();
        }
    }
    pub fn check_microphone(&mut self, on: bool) {
        self.checks.microphone = None;
        if on && !self.tx.is_closed() {
            let device = self.routes.selected[0].clone();
            self.checks.microphone = Microphone::start(self.routes.tuning, device);
        }
    }
    pub fn check_speaker(&mut self, on: bool) {
        self.checks.speaker = None;
        if on && !self.tx.is_closed() {
            self.checks.speaker = Speaker::start(self.routes.tuning);
        }
    }
    /// Shows the camera, or while a call or an activity has it on, their
    /// picture of it: two cannot have it open.
    pub fn check_camera(&mut self, on: bool) {
        self.checks.camera = None;
        let mirror = on && self.lent_camera().is_some();
        if mirror != std::mem::replace(&mut self.checks.mirror, mirror) {
            if !self.sees_camera() {
                self.preview = None;
            }
            self.send();
        }
        if on && !mirror && !self.tx.is_closed() {
            self.checks.camera = Camera::start(self.routes.selected[2].clone());
        }
    }
    /// Ends every check, as leaving the settings does.
    pub fn end_checks(&mut self) {
        self.check_microphone(false);
        self.check_speaker(false);
        self.check_camera(false);
    }
    /// Whether the check of the camera shows its picture.
    pub fn camera_checked(&self) -> bool {
        match &self.checks.camera {
            Some(camera) => matches!(*camera.0.state.lock().unwrap(), Check::On(Some(_))),
            None => self.checks.mirror && matches!(self.lent_camera(), Some(Some(_))),
        }
    }
    /// What the checks show now.
    pub fn checks(&self) -> Shown {
        #[cfg(feature = "fixtures")]
        if let Some(staged) = &self.checks.staged {
            return staged.clone();
        }
        let none = |kind: DeviceKind| self.devices_listed() && self.devices(kind).is_empty();
        let mut microphone = (self.checks.microphone.as_ref())
            .map(Microphone::state)
            .unwrap_or_default();
        if microphone == Check::Failed(Trouble::Failed) && none(DeviceKind::Microphone) {
            microphone = Check::Failed(Trouble::Missing);
        }
        let mut speaker = (self.checks.speaker.as_ref())
            .map(Speaker::state)
            .unwrap_or_default();
        if speaker == Check::Failed(Trouble::Failed) && none(DeviceKind::Speaker) {
            speaker = Check::Failed(Trouble::Missing);
        }
        let mut camera = match &self.checks.camera {
            Some(camera) => camera.0.state.lock().unwrap().clone(),
            None => (self.lent_camera())
                .filter(|_| self.checks.mirror)
                .map_or(Check::Off, Check::On),
        };
        if camera == Check::Failed(Trouble::Failed) && none(DeviceKind::Camera) {
            camera = Check::Failed(Trouble::Missing);
        }
        Shown {
            microphone,
            speaker,
            camera,
        }
    }
    /// Takes what the checks and the watched devices brought. Whether there
    /// is anything new to show, and how soon to ask again, in milliseconds,
    /// while any of them runs.
    pub fn poll_checks(&mut self) -> (bool, Option<u64>) {
        let fresh = (self.checks.watcher.as_ref()).and_then(|w| w.fresh.lock().unwrap().take());
        let listed = fresh.is_some();
        if let Some(choices) = fresh {
            self.listed(choices);
        }
        if let Some(speaker) = &mut self.checks.speaker {
            speaker.poll();
        }
        // Whoever had the camera the check was showing let go of it.
        if self.checks.mirror && self.lent_camera().is_none() {
            self.checks.mirror = false;
        }
        let now = self.checks();
        let changed = listed || now != self.checks.shown;
        let started = self.checks.camera.is_some()
            || self.checks.microphone.is_some()
            || self.checks.speaker.is_some()
            || self.checks.watching();
        let next = if now.camera.running() {
            Some(30)
        } else if now.microphone.running() {
            Some(50)
        } else if self.checks.watching() && self.choices.is_none() {
            Some(100)
        } else {
            // One that failed is looked at too: another device brings it back.
            started.then_some(500)
        };
        self.checks.shown = now;
        (changed, next)
    }
    /// Shows `shown` in place of what devices would bring, for tests and
    /// pictures of the settings.
    #[cfg(feature = "fixtures")]
    pub fn stage_checks(&mut self, shown: Shown) {
        self.checks.staged = Some(shown);
    }
    /// The devices a test or a picture has, none of them opened: the
    /// microphones, speakers and cameras, and the system's own microphone
    /// and speaker.
    #[cfg(feature = "fixtures")]
    pub fn stage_devices(&mut self, names: [&[&str]; 3], defaults: [&str; 2]) {
        self.listed(Choices {
            names: names.map(|list| list.iter().map(|n| n.to_string()).collect()),
            defaults: defaults.map(|n| (!n.is_empty()).then(|| n.to_owned())),
            ..Default::default()
        });
    }
    /// What the devices staged last are shown as, by name, where the system
    /// tells the two apart.
    #[cfg(feature = "fixtures")]
    pub fn stage_labels(&mut self, kind: DeviceKind, labels: &[(&str, &str)]) {
        let mut choices = self.choices.clone().unwrap_or_default();
        let own = |(name, label): &(&str, &str)| (name.to_string(), label.to_string());
        let labels = labels.iter().map(own).collect();
        match kind {
            DeviceKind::Camera => choices.cameras = labels,
            kind => choices.known.labels[kind as usize] = labels,
        }
        self.listed(choices);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn in_call() -> (Controller, Receiver) {
        let room = Channel {
            id: "1".into(),
            name: "r".into(),
        };
        let (mut v, rx) = fresh_controller(vec![room], HashMap::new());
        v.select(Some(0));
        v.update(Update::Connected(1));
        (v, rx)
    }
    fn picture(stream: u64) -> Arc<Picture> {
        let size = Picture::size(2, 2);
        Arc::new(Picture::new(2, 2, vec![0u8; size], stream).unwrap())
    }

    #[test]
    fn devices_are_told_when_they_change_and_cameras_listed_less_often() {
        let fresh = Mutex::new(None);
        let (stop, stopped) = mpsc::channel();
        let mut stop = Some(stop);
        let (mut told, mut asked) = (vec![], vec![]);
        follow_devices(
            &fresh,
            &stopped,
            Duration::from_millis(1),
            || None,
            |cameras| {
                told.extend(fresh.lock().unwrap().take());
                asked.push(cameras.is_none());
                if asked.len() == 7 {
                    stop = None;
                }
                let mic = if asked.len() < 4 { "Built-in" } else { "USB" };
                let listed = || vec![video::Plugged::known("Camera", "1")];
                let choices = Choices {
                    names: [vec![mic.into()], vec![], vec![]],
                    ..Default::default()
                };
                Some(choices.with_cameras(cameras.unwrap_or_else(listed)))
            },
        );
        assert_eq!(asked, [true, false, false, false, false, true, false]);
        let mics: Vec<_> = told.iter().map(|c| c.names[0][0].as_str()).collect();
        assert_eq!(mics, ["Built-in", "USB"]);
        assert!(told.iter().all(|c| c.names[2] == ["Camera|1"]));
        // Where listing is dear, it is asked only when the hardware's marks
        // change, and then for everything.
        let (stop, stopped) = mpsc::channel();
        let (mut stop, mut turns, mut lists) = (Some(stop), 0, 0);
        follow_devices(
            &Mutex::new(None),
            &stopped,
            Duration::from_millis(1),
            || {
                turns += 1;
                if turns == 6 {
                    stop = None;
                }
                Some(vec![if turns < 4 { "one" } else { "two" }.into()])
            },
            |cameras| {
                assert!(cameras.is_none());
                lists += 1;
                // The system could not say at first, and is asked again.
                (lists > 1).then(Choices::default)
            },
        );
        assert_eq!((turns, lists), (6, 3));
    }

    struct Lens(Arc<Permit>, bool);
    impl Shows for Lens {
        fn picture(&mut self) -> Option<Arc<Picture>> {
            Some(picture(7))
        }
        fn failed(&mut self) -> bool {
            self.1 || self.0.revoked()
        }
    }
    #[test]
    fn the_camera_check_changes_cameras_one_at_a_time_and_frees_the_last() {
        let looking = Arc::new(Looking::default());
        let check = Camera(looking.clone());
        let permits = Arc::new(Mutex::new(Vec::<Arc<Permit>>::new()));
        let (shared, seen) = (looking.clone(), permits.clone());
        let job = std::thread::spawn(move || {
            look(&shared, |permit, device| {
                let mut seen = seen.lock().unwrap();
                // The one before has let go by the time another opens.
                assert!(seen.iter().all(|p| p.revoked()));
                assert!(permit.local);
                seen.push(permit.clone());
                Some(Lens(permit, device.as_deref() == Some("Broken")))
            })
        });
        let until = |what: fn(&Check<Option<Arc<Picture>>>) -> bool| {
            let started = Instant::now();
            while !what(&looking.state.lock().unwrap()) {
                assert!(started.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        until(|s| matches!(s, Check::On(Some(_))));
        *looking.device.lock().unwrap() = Some("Broken".into());
        until(|s| matches!(s, Check::Failed(_)));
        *looking.device.lock().unwrap() = Some("Other".into());
        until(|s| matches!(s, Check::On(Some(_))));
        drop(check);
        // At once, before the thread notices: a call may open it now.
        assert!(permits.lock().unwrap().iter().all(|p| p.revoked()));
        job.join().unwrap();
        assert_eq!(permits.lock().unwrap().len(), 3);
    }
    #[test]
    fn a_call_with_the_camera_on_shows_its_own_picture_in_the_settings() {
        let (mut v, rx) = in_call();
        let monitored = |rx: &Receiver| rx.borrow().as_ref().unwrap().routes.monitor;
        v.capture(Some(Source::Camera));
        let epoch = v.video_epoch;
        v.update(Update::Preview(1, epoch, picture(1)));
        assert!(v.preview.is_none() && !monitored(&rx));
        // The stage is closed; the check alone asks the call for pictures.
        v.check_camera(true);
        assert!(monitored(&rx) && v.checks.camera.is_none());
        v.update(Update::Preview(1, epoch, picture(1)));
        assert!(matches!(v.checks().camera, Check::On(Some(_))));
        assert!(v.source() == Some(Source::Camera));
        v.check_camera(false);
        assert!(!monitored(&rx) && v.source() == Some(Source::Camera));
        // Turned off in the call, the check ends with it.
        v.check_camera(true);
        v.stop(Source::Camera);
        v.poll_checks();
        assert_eq!(v.checks().camera, Check::Off);
        // Joining anywhere ends every check.
        v.checks.mirror = true;
        v.select(Some(0));
        assert!(!v.checks.mirror);
    }
    #[test]
    fn an_activity_with_the_camera_shows_its_own_picture_in_the_settings() {
        let (mut v, _rx) = in_call();
        let showcase = cameras::Showcase::new(|| {});
        let wants = |sending| {
            vec![cameras::Cameras {
                showcase: showcase.clone(),
                lease: None,
                watching: vec![],
                sending,
            }]
        };
        // A check that was looking lets go when the activity takes over.
        v.checks.camera = Some(Camera(Arc::default()));
        v.activity_cameras(wants(true));
        assert!(v.checks.camera.is_none());
        assert_eq!(v.checks().camera, Check::On(None));
        showcase.mine(1, picture(1));
        assert!(matches!(v.checks().camera, Check::On(Some(_))));
        // One started later does not open it again.
        v.check_camera(false);
        v.check_camera(true);
        assert!(v.checks.camera.is_none() && v.checks().camera.running());
        v.activity_cameras(wants(false));
        v.poll_checks();
        assert_eq!(v.checks().camera, Check::Off);
    }
}
