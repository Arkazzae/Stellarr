//! The person's leave to use a microphone or a camera, which macOS keeps for
//! each app. It asks once, the first time an app wants the device; until then,
//! and after a refusal, a microphone gives silence and a camera nothing, and
//! neither says why. So the leave is asked for here before a device opens, and
//! a refusal is told apart from a device that fails.
use std::{
    sync::mpsc::{RecvTimeoutError, Sender, channel},
    time::Duration,
};

/// How often the one who waits for the person's answer is asked whether to
/// go on waiting.
const LOOK: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Leave {
    Given,
    Refused,
    /// The person has not been asked yet.
    Unasked,
}

/// Who keeps the leave: the system, or a stand-in in tests.
pub(super) trait Keeper {
    fn leave(&self) -> Leave;
    /// Asks the person, whose answer goes to `answer`, whenever it comes.
    fn ask(&self, answer: Sender<bool>);
}

/// Whether the device may be used. Where the person was never asked, they
/// are now, and their answer is waited for while `wanted`; a wait given up
/// on counts as no.
pub(super) fn allowed(keeper: &impl Keeper, mut wanted: impl FnMut() -> bool) -> bool {
    match keeper.leave() {
        Leave::Given => return true,
        Leave::Refused => return false,
        Leave::Unasked => {}
    }
    let (answer, answers) = channel();
    keeper.ask(answer);
    loop {
        match answers.recv_timeout(LOOK) {
            Ok(given) => return given,
            Err(RecvTimeoutError::Timeout) if wanted() => {}
            Err(_) => return false,
        }
    }
}

#[cfg(target_os = "macos")]
pub(super) use system::{CAMERA, MICROPHONE};

#[cfg(target_os = "macos")]
mod system {
    use super::*;
    use block2::RcBlock;
    use objc2::{rc::autoreleasepool, runtime::Bool};
    use objc2_av_foundation::{
        AVAuthorizationStatus, AVCaptureDevice, AVMediaType, AVMediaTypeAudio, AVMediaTypeVideo,
    };

    /// The system's own keeping, of one kind of device.
    pub struct System {
        video: bool,
    }
    pub const MICROPHONE: System = System { video: false };
    pub const CAMERA: System = System { video: true };

    impl System {
        fn kind(&self) -> Option<&'static AVMediaType> {
            // SAFETY: constants of AVFoundation, set for the life of the
            // process.
            unsafe {
                if self.video {
                    AVMediaTypeVideo
                } else {
                    AVMediaTypeAudio
                }
            }
        }
    }
    impl Keeper for System {
        fn leave(&self) -> Leave {
            let Some(kind) = self.kind() else {
                return Leave::Refused;
            };
            // SAFETY: the call takes one of the two media types it is for,
            // from any thread.
            match unsafe { AVCaptureDevice::authorizationStatusForMediaType(kind) } {
                AVAuthorizationStatus::Authorized => Leave::Given,
                AVAuthorizationStatus::NotDetermined => Leave::Unasked,
                _ => Leave::Refused,
            }
        }
        fn ask(&self, answer: Sender<bool>) {
            let Some(kind) = self.kind() else { return };
            autoreleasepool(|_| {
                let told = RcBlock::new(move |given: Bool| {
                    let _ = answer.send(given.as_bool());
                });
                // SAFETY: as above; the system keeps its own copy of the
                // block, which holds only a sender and may run anywhere.
                unsafe {
                    AVCaptureDevice::requestAccessForMediaType_completionHandler(kind, &told);
                }
            });
        }
    }
}

#[cfg(test)]
pub(super) mod stand_in {
    use super::*;
    use std::sync::Mutex;

    /// Keeps a leave a test sets, and the question it was asked last.
    pub struct Person {
        pub leave: Leave,
        pub asked: Mutex<Option<Sender<bool>>>,
    }
    impl Person {
        pub fn with(leave: Leave) -> Self {
            Self {
                leave,
                asked: Mutex::new(None),
            }
        }
    }
    impl Keeper for &'static Person {
        fn leave(&self) -> Leave {
            self.leave
        }
        fn ask(&self, answer: Sender<bool>) {
            *self.asked.lock().unwrap() = Some(answer);
        }
    }
    /// A person for the rest of the test's process.
    pub fn person(leave: Leave) -> &'static Person {
        Box::leak(Box::new(Person::with(leave)))
    }
}

#[cfg(test)]
mod tests {
    use super::{stand_in::person, *};

    #[test]
    fn an_answer_given_before_is_not_asked_for_again() {
        for (leave, may) in [(Leave::Given, true), (Leave::Refused, false)] {
            let person = person(leave);
            assert_eq!(allowed(&person, || unreachable!()), may);
            assert!(person.asked.lock().unwrap().is_none());
        }
    }

    #[test]
    fn the_first_use_waits_for_the_persons_answer() {
        for answer in [true, false] {
            let person = person(Leave::Unasked);
            let mut looks = 0;
            let may = allowed(&person, || {
                looks += 1;
                // The question stays up for a while before it is answered.
                if looks == 3 {
                    let asked = person.asked.lock().unwrap().take().unwrap();
                    asked.send(answer).unwrap();
                }
                true
            });
            assert_eq!((may, looks), (answer, 3));
        }
    }

    #[test]
    fn a_wait_ends_with_whoever_waits_or_with_the_question() {
        let left = person(Leave::Unasked);
        assert!(!allowed(&left, || false));
        // An answer that comes later finds nobody, which harms nothing.
        assert!(
            left.asked
                .lock()
                .unwrap()
                .take()
                .unwrap()
                .send(true)
                .is_err()
        );
        // A question the system drops unanswered is a no.
        let dropped = person(Leave::Unasked);
        let looked = || {
            dropped.asked.lock().unwrap().take();
            true
        };
        assert!(!allowed(&dropped, looked));
    }
}
