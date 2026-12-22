//! The notification centre of macOS. It knows an app by its bundle, so a
//! build started outside one has none, and it asks the person before an app's
//! first notification.
use block2::{DynBlock, RcBlock};
use objc2::{
    AnyThread, define_class, msg_send,
    rc::Retained,
    runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{NSArray, NSBundle, NSError, NSSet, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNAuthorizationStatus, UNMutableNotificationContent, UNNotification,
    UNNotificationCategory, UNNotificationCategoryOptions, UNNotificationDefaultActionIdentifier,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
    UNNotificationSetting, UNNotificationSettings, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};
use std::{
    collections::HashMap,
    ptr::NonNull,
    sync::{
        Arc, LazyLock, Mutex, MutexGuard, Once, PoisonError,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};

/// What became of a notification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    Opened,
    Gone,
    Failed,
}
/// Whether the system shows notifications of this app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// The person has not been asked.
    Unknown,
    Ready,
    Blocked,
    /// There is no notification centre for this build.
    Missing,
}
type Told = Arc<dyn Fn(Fate) + Send + Sync>;
type Answer = Arc<dyn Fn(State) + Send + Sync>;

#[derive(Default)]
struct Desk {
    /// The notifications nobody let go of, by the name each went out under.
    up: HashMap<String, Told>,
    /// How many wait for the person to allow them, and who asked meanwhile
    /// whether they are allowed.
    asking: usize,
    waiting: Vec<Answer>,
}
static DESK: LazyLock<Mutex<Desk>> = LazyLock::new(Default::default);
static READY: Once = Once::new();

fn desk() -> MutexGuard<'static, Desk> {
    DESK.lock().unwrap_or_else(PoisonError::into_inner)
}
fn tell(name: &str, fate: Fate) {
    let told = desk().up.remove(name);
    if let Some(told) = told {
        told(fate)
    }
}

fn center() -> Option<Retained<UNUserNotificationCenter>> {
    // Asked for outside a bundle, it ends the app.
    NSBundle::mainBundle().bundleIdentifier()?;
    Some(UNUserNotificationCenter::currentNotificationCenter())
}

/// A notification; letting go of it takes it back.
pub struct Shown(String);
impl Drop for Shown {
    fn drop(&mut self) {
        desk().up.remove(&self.0);
        withdraw(&self.0);
    }
}
fn withdraw(name: &str) {
    if let Some(center) = center() {
        let names = NSArray::from_retained_slice(&[NSString::from_str(name)]);
        center.removePendingNotificationRequestsWithIdentifiers(&names);
        center.removeDeliveredNotificationsWithIdentifiers(&names);
    }
}

/// The kind all of ours are of: the system then says when one is closed.
const KIND: &str = "notice";

/// Shows a notification, once the person allows them. It makes no sound: the
/// app plays its own.
pub fn show(title: &str, body: &str, told: impl Fn(Fate) + Send + Sync + 'static) -> Option<Shown> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let center = center()?;
    READY.call_once(|| prepare(&center));
    let name = NEXT.fetch_add(1, Ordering::Relaxed).to_string();
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(title));
    content.setBody(&NSString::from_str(body));
    content.setCategoryIdentifier(&NSString::from_str(KIND));
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(&name),
        &content,
        None,
    );
    let mut desk = desk();
    desk.up.insert(name.clone(), Arc::new(told));
    desk.asking += 1;
    drop(desk);
    let shown = Shown(name.clone());
    let allowed = RcBlock::new(move |allowed: Bool, _: *mut NSError| {
        if allowed.as_bool() {
            add(&request, name.clone())
        } else {
            tell(&name, Fate::Gone)
        }
        let mut desk = self::desk();
        desk.asking -= 1;
        if desk.asking == 0 {
            let waiting = std::mem::take(&mut desk.waiting);
            drop(desk);
            waiting.into_iter().for_each(read);
        }
    });
    // The Dock's count goes by the same permission.
    let options = UNAuthorizationOptions::Alert | UNAuthorizationOptions::Badge;
    center.requestAuthorizationWithOptions_completionHandler(options, &allowed);
    Some(shown)
}
fn prepare(center: &UNUserNotificationCenter) {
    let watcher = Watcher::alloc().set_ivars(());
    // SAFETY: NSObject's `init`.
    let watcher: Retained<Watcher> = unsafe { msg_send![super(watcher), init] };
    center.setDelegate(Some(ProtocolObject::from_ref(&*watcher)));
    // The centre does not keep it.
    std::mem::forget(watcher);
    let kind = UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
        &NSString::from_str(KIND),
        &NSArray::new(),
        &NSArray::new(),
        UNNotificationCategoryOptions::CustomDismissAction,
    );
    center.setNotificationCategories(&NSSet::from_retained_slice(&[kind]));
    // Nobody is left to answer for those of an earlier run.
    center.removeAllDeliveredNotifications();
}
fn add(request: &UNNotificationRequest, name: String) {
    let Some(center) = center().filter(|_| desk().up.contains_key(&name)) else {
        return;
    };
    let added = RcBlock::new(move |error: *mut NSError| {
        if !error.is_null() {
            tell(&name, Fate::Failed)
        } else if !desk().up.contains_key(&name) {
            // Let go of on its way there.
            withdraw(&name)
        }
    });
    center.addNotificationRequest_withCompletionHandler(request, Some(&added));
}

/// Asks whether the system shows them, without asking the person. While the
/// person is being asked, that is waited for.
pub fn probe(answer: impl Fn(State) + Send + Sync + 'static) {
    let mut desk = desk();
    if desk.asking > 0 {
        desk.waiting.push(Arc::new(answer));
    } else {
        drop(desk);
        read(Arc::new(answer))
    }
}
fn read(answer: Answer) {
    let Some(center) = center() else {
        return answer(State::Missing);
    };
    let told = RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
        // SAFETY: the centre's own settings, alive during the call.
        let settings = unsafe { settings.as_ref() };
        answer(state(
            settings.authorizationStatus(),
            settings.alertSetting(),
        ))
    });
    center.getNotificationSettingsWithCompletionHandler(&told);
}
fn state(allowed: UNAuthorizationStatus, alerts: UNNotificationSetting) -> State {
    match allowed {
        UNAuthorizationStatus::NotDetermined => State::Unknown,
        UNAuthorizationStatus::Denied => State::Blocked,
        _ if alerts == UNNotificationSetting::Disabled => State::Blocked,
        _ => State::Ready,
    }
}

/// Waits until those taken back are gone, `patience` at most: the centre is
/// another process and keeps what the app leaves there.
pub fn settle(patience: Duration) {
    let Some(center) = center().filter(|_| READY.is_completed()) else {
        return;
    };
    let (done, wait) = mpsc::channel();
    // It answers in the order it was asked.
    let listed = RcBlock::new(move |_: NonNull<NSArray<UNNotification>>| {
        let _ = done.send(());
    });
    center.getDeliveredNotificationsWithCompletionHandler(&listed);
    let _ = wait.recv_timeout(patience);
}

define_class!(
    // SAFETY: NSObject asks nothing of a subclass, and this one has no Drop.
    #[unsafe(super(NSObject))]
    #[name = "StellarrNotices"]
    struct Watcher;

    // SAFETY: NSObjectProtocol asks for nothing.
    unsafe impl NSObjectProtocol for Watcher {}

    // SAFETY: both methods have the protocol's signatures.
    unsafe impl UNUserNotificationCenterDelegate for Watcher {
        // The app has decided to tell; its window in front changes nothing.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn present(
            &self,
            _: &UNUserNotificationCenter,
            _: &UNNotification,
            show: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            use UNNotificationPresentationOptions as As;
            show.call((As::Banner | As::List,))
        }
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn answered(
            &self,
            _: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &DynBlock<dyn Fn()>,
        ) {
            // SAFETY: a constant of the framework.
            let opens = unsafe { UNNotificationDefaultActionIdentifier };
            let fate = match *response.actionIdentifier() == *opens {
                true => Fate::Opened,
                false => Fate::Gone,
            };
            let name = response.notification().request().identifier();
            tell(&name.to_string(), fate);
            done.call(())
        }
    }
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_person_not_asked_yet_is_told_from_one_who_refused() {
        use {UNAuthorizationStatus as Allowed, UNNotificationSetting as Set};
        assert_eq!(state(Allowed::NotDetermined, Set::Disabled), State::Unknown);
        assert_eq!(state(Allowed::Denied, Set::Disabled), State::Blocked);
        assert_eq!(state(Allowed::Authorized, Set::Disabled), State::Blocked);
        assert_eq!(state(Allowed::Authorized, Set::Enabled), State::Ready);
    }

    #[test]
    fn outside_a_bundle_there_is_no_notification_centre() {
        assert!(show("title", "body", |_| ()).is_none());
        let (said, heard) = mpsc::channel();
        probe(move |state| said.send(state).unwrap());
        assert_eq!(heard.recv(), Ok(State::Missing));
        settle(Duration::from_secs(60));
    }
}
