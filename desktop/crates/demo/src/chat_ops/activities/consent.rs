//! The person's say over the devices an activity asks for, as the web's
//! `ActivityHost` gives it: a question with the app's own card before one
//! opens, over everything and in full screen too, and what the voice side
//! gives or takes away meanwhile. The Stop beside the activity's tools and
//! the list in its settings are the bar's (`window.rs`).
use super::question::{About, Words};
use super::*;
use crate::controls::Asking;
use crate::dialog::QUESTION;
use stellarr_client::chat_ops::activities::Device;
use stellarr_client::voice::Cameras;

/// The question open now, by its device and the page's number for it.
pub(super) struct Consent {
    device: Device,
    id: u32,
    pub(super) asking: Asking,
    /// The activity had the keyboard, which it gets back after.
    keys: bool,
}

/// A device's name, its icon and the words of its Stop.
pub(super) fn device_name(device: Device) -> &'static str {
    match device {
        Device::CameraTile => web!("activities.device.cameraTile"),
        Device::MicrophoneLevel => web!("activities.device.microphoneLevel"),
    }
}
pub(super) fn device_icon(device: Device) -> &'static str {
    match device {
        Device::CameraTile => "camera",
        Device::MicrophoneLevel => "wave",
    }
}
pub(super) fn device_stop(device: Device) -> &'static str {
    match device {
        Device::CameraTile => web!("activities.stopCamera"),
        Device::MicrophoneLevel => web!("activities.stopMicrophoneLevel"),
    }
}

/// Which side has the camera, which opens for one: an activity that shows
/// somebody before one that only may, and the call's before your own.
fn films(wanted: &[Option<Cameras>; 2]) -> Option<Side> {
    let of = |side: &Side| wanted[*side as usize].as_ref();
    let shows = |c: &Cameras| c.sending || !c.watching.is_empty();
    let order = [Side::Call, Side::Own];
    let showing = order.into_iter().find(|side| of(side).is_some_and(shows));
    showing.or_else(|| order.into_iter().find(|side| of(side).is_some()))
}

impl ChatScene {
    /// Keeps the activities' devices and the voice side in step: the level
    /// they hear, the cameras they show, and the question one has open. An
    /// activity that went leaves none of them behind.
    pub(super) fn sync_devices(&mut self) {
        let running = &mut self.activity.sessions;
        let mut voice = self.voice.as_mut();
        let measures = running.both().any(|s| s.body.measures());
        let meter = voice.as_mut().and_then(|v| v.activity_level(measures));
        let camera = voice
            .as_ref()
            .is_some_and(|v| v.current.is_some() && v.camera() && !v.preview_only());
        // The call's camera going off takes the activity's along before the
        // voice side hears what the activity wants.
        let mut wanted = Side::BOTH.map(|side| {
            let s = running.on_mut(side)?;
            let hears = s.body.measures();
            s.body.meter(meter.clone().filter(|_| hears));
            s.body.call_camera(camera);
            s.body.cameras(&self.shell.me_id)
        });
        let films = films(&wanted);
        let heard = voice.is_some();
        if let Some(v) = voice {
            v.activity_cameras(films.and_then(|side| wanted[side as usize].take()));
        }
        for side in Side::BOTH {
            if let Some(s) = running.on_mut(side) {
                s.body.filmed(heard && films.is_none_or(|k| k == side))
            }
        }
        // The one with its question open goes first, so that the other's
        // opens as soon as that is answered.
        let mut sides = Side::BOTH;
        let asks = |side: Side| running.on(side).is_some_and(|s| s.consent.is_some());
        sides.sort_by_key(|side| !asks(*side));
        for side in sides {
            self.ask_on(side)
        }
    }
    /// Opens the question the activity on a side has for you, and closes the
    /// one it has no more. It waits while the other side's is open.
    fn ask_on(&mut self, side: Side) {
        let running = &mut self.activity.sessions;
        let asks = |s: &Session| s.side() != side && s.consent.is_some();
        let waits = running.both().any(asks);
        let Some(s) = running.on_mut(side) else {
            return;
        };
        let asked = s.body.question().filter(|_| !waits);
        if asked == s.consent.as_ref().map(|c| (c.device, c.id)) {
            return;
        }
        let kept = s.consent.take().is_some_and(|c| c.keys);
        match asked {
            Some((device, id)) => {
                let keys = kept || s.body.focused();
                // The question has the keyboard, and the pointer if the
                // activity held it.
                s.body.blur();
                s.consent = Some(Consent {
                    device,
                    id,
                    asking: Asking::new(false),
                    keys,
                })
            }
            None if kept => s.body.take_keys(),
            None => {}
        }
    }
    /// The question about a device is open, over everything of the window.
    pub(crate) fn consent_open(&self) -> bool {
        self.activity.sessions.both().any(|s| s.consent.is_some())
    }
    /// Over an incoming call, the one thing drawn over the question.
    fn over_incoming(&self, at: Option<(i32, i32)>) -> bool {
        at.is_some_and(|(x, y)| self.banner().is_some_and(|(r, ..)| r.contains(x, y)))
    }
    /// The pointer's shape while the question is open.
    pub(super) fn consent_cursor(&self) -> Option<Cursor> {
        let (words, asking) = self.consent_asked()?;
        let (window, at) = (self.window_size(), self.pointer);
        (!self.over_incoming(at)).then(|| words.cursor(&asking, window, at))
    }
    pub(super) fn consent_asked(&self) -> Option<(Words, Asking)> {
        let running = &self.activity.sessions;
        let (s, consent) = running
            .both()
            .find_map(|s| Some((s, s.consent.as_ref()?)))?;
        let name = &s.handle.title;
        let (title, detail, line, yes, no) = match consent.device {
            Device::CameraTile => (
                tr_fmt!(
                    "Pokazać kamerę w {}?",
                    "Show your camera in {}?",
                    "Zeigen Sie Ihre Kamera in {}",
                    name
                ),
                web!("activities.consent.cameraDetail"),
                web!("activities.consent.cameraSubject"),
                web!("activities.consent.cameraAllow"),
                web!("activities.consent.cameraDeny"),
            ),
            Device::MicrophoneLevel => (
                tr_fmt!(
                    "Udostępnić poziom mikrofonu w {}?",
                    "Share your microphone level with {}?",
                    "Mikrofonpegel für {} freigeben?",
                    name
                ),
                web!("activities.consent.levelDetail"),
                web!("activities.consent.levelSubject"),
                web!("activities.consent.levelAllow"),
                web!("activities.consent.levelDeny"),
            ),
        };
        let words = Words {
            title,
            detail: detail.into(),
            about: Some(About {
                install: s.handle.install.clone(),
                name: name.clone(),
                line: line.into(),
            }),
            yes,
            no,
            danger: false,
            busy: false,
            failed: None,
        };
        Some((words, consent.asking))
    }
    /// The question takes every event while it is open, but for the pointer
    /// over an incoming call, which is drawn over it.
    pub(crate) fn consent_event(&mut self, event: &Event) -> bool {
        let Some((words, _)) = self.consent_asked() else {
            return false;
        };
        let at = match event {
            Event::Move(x, y) => Some((*x, *y)),
            Event::Leave => None,
            _ => self.pointer,
        };
        let pointed = matches!(event, Event::Move(..) | Event::Down | Event::Up);
        if pointed && self.over_incoming(at) {
            return false;
        }
        self.pointer = at;
        let window = self.window_size();
        let running = &mut self.activity.sessions;
        let Some(s) = running.both_mut().find(|s| s.consent.is_some()) else {
            return false;
        };
        let Some(consent) = s.consent.as_mut() else {
            return false;
        };
        let device = consent.device;
        if let Some(yes) = words.hear(&mut consent.asking, window, at, event) {
            s.body.answer(device, yes);
            self.sync_body();
        }
        // The window losing the keyboard concerns the rest of it too.
        !matches!(event, Event::Blur)
    }
    pub(crate) fn paint_consent(&self, s: &mut Surface) {
        let how = QUESTION.gone_at_once();
        self.paint_question(s, "activity consent", &how, self.consent_asked());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::voice::Showcase;

    #[test]
    fn the_camera_is_the_calls_first_but_never_kept_from_one_that_shows_it() {
        let wants = |sending: bool, watching: &[&str]| {
            Some(Cameras {
                showcase: Showcase::new(|| {}),
                lease: None,
                watching: watching.iter().map(|u| u.to_string()).collect(),
                sending,
            })
        };
        assert_eq!(films(&[None, None]), None);
        let may = || wants(false, &[]);
        assert_eq!(films(&[may(), None]), Some(Side::Own));
        assert_eq!(films(&[may(), may()]), Some(Side::Call));
        assert_eq!(films(&[wants(true, &[]), may()]), Some(Side::Own));
        assert_eq!(
            films(&[wants(true, &[]), wants(false, &["ola"])]),
            Some(Side::Call)
        );
    }
}
