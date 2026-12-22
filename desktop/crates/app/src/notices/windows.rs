use super::*;
use ::windows::{
    Data::Xml::Dom::XmlDocument,
    Foundation::TypedEventHandler,
    UI::Notifications::{
        NotificationSetting, ToastDismissalReason, ToastDismissedEventArgs, ToastFailedEventArgs,
        ToastNotification, ToastNotificationManager, ToastNotifier,
    },
    core::{HSTRING, IInspectable, Result},
};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use stellarr_client::attention::APP_ID;

pub(super) struct Handle {
    notifier: ToastNotifier,
    toast: ToastNotification,
    tag: HSTRING,
}
/// The notification centre keeps ours under one group.
const GROUP: &str = "notices";
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = self.notifier.Hide(&self.toast);
        // Off the screen it may still wait in the notification centre, where
        // hiding does not reach it.
        let _ = ToastNotificationManager::History().and_then(|h| {
            h.RemoveGroupedTagWithId(&self.tag, &HSTRING::from(GROUP), &HSTRING::from(APP_ID))
        });
    }
}
/// Set once the app's identity is registered; before that the system has no
/// setting of Stellarr's to read.
static REGISTERED: AtomicBool = AtomicBool::new(false);
pub(super) fn show(notice: Notice, reply: Reply) -> Option<Handle> {
    create(&notice, reply).ok().flatten()
}
/// Reads whether Windows lets Stellarr's notifications through.
pub(super) fn probe(answer: Answer) {
    if !REGISTERED.load(Ordering::Relaxed) {
        return;
    }
    let setting = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))
        .and_then(|n| n.Setting());
    answer.send(match setting {
        Ok(s) if s == NotificationSetting::Enabled => Popups::Ready,
        Ok(_) => Popups::Blocked,
        Err(_) => Popups::Missing,
    })
}
/// Taking a toast back is a call of its own here, nothing is left to wait for.
pub(super) fn settle(_: std::time::Duration) {}

/// The number over the taskbar button, at the size of a small icon there.
pub(super) fn count(window: &winit::window::Window, unread: u32) {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(RawWindowHandle::Win32(handle)) = window.window_handle().map(|h| h.as_raw()) else {
        return;
    };
    let size = (16. * window.scale_factor()).round() as u32;
    let picture = (unread > 0).then(|| alerts::count(unread, size));
    stellarr_client::badge::overlay(
        handle.hwnd.get(),
        picture.as_deref().map(|rgba| (size, rgba)),
        &alerts::counted(unread),
    );
}

const TOAST: &str = r#"<toast><visual><binding template="ToastGeneric"><text/><text/></binding></visual><audio silent="true"/></toast>"#;
/// The system keeps a toast up only as a reminder, and a reminder only with
/// a button; this one is the system's own "dismiss", in its own words.
const STAYS: &str = r#"<toast scenario="reminder"><visual><binding template="ToastGeneric"><text/><text/></binding></visual><actions><action activationType="system" arguments="dismiss" content=""/></actions><audio silent="true"/></toast>"#;
/// The toast with its words put in as text, never as markup.
fn document(notice: &Notice) -> Result<XmlDocument> {
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(if notice.stays { STAYS } else { TOAST }))?;
    let lines = xml.GetElementsByTagName(&HSTRING::from("text"))?;
    for (i, line) in [&notice.words.title, &notice.words.body]
        .into_iter()
        .enumerate()
    {
        lines
            .Item(i as u32)?
            .AppendChild(&xml.CreateTextNode(&HSTRING::from(line))?)?;
    }
    Ok(xml)
}
fn create(notice: &Notice, reply: Reply) -> Result<Option<Handle>> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    if !stellarr_client::attention::register() {
        return Ok(None);
    }
    REGISTERED.store(true, Ordering::Relaxed);
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?;
    if notifier.Setting()? != NotificationSetting::Enabled {
        return Ok(None);
    }
    let toast = ToastNotification::CreateToastNotification(&document(notice)?)?;
    let tag = HSTRING::from(NEXT.fetch_add(1, Ordering::Relaxed).to_string());
    toast.SetTag(&tag)?;
    toast.SetGroup(&HSTRING::from(GROUP))?;
    // After a restart nobody is left to answer a click.
    toast.SetExpiresOnReboot(true)?;
    let opened = reply.clone();
    toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
        move |_, _| {
            opened.send(Fate::Opened);
            Ok(())
        },
    ))?;
    let closed = reply.clone();
    toast.Dismissed(&TypedEventHandler::<_, ToastDismissedEventArgs>::new(
        move |_, args| {
            // One that ran out of time waits in the notification centre and
            // can still be clicked.
            if let Some(args) = args.as_ref()
                && args.Reason()? == ToastDismissalReason::UserCanceled
            {
                closed.send(Fate::Gone);
            }
            Ok(())
        },
    ))?;
    toast.Failed(&TypedEventHandler::<_, ToastFailedEventArgs>::new(
        move |_, _| {
            reply.send(Fate::Failed);
            Ok(())
        },
    ))?;
    notifier.Show(&toast)?;
    Ok(Some(Handle {
        notifier,
        toast,
        tag,
    }))
}
#[test]
fn a_toast_holds_the_words_as_they_were_typed() {
    let words = Words {
        title: r#"<b>Nils</b> &amp; "Maja" on #<projekt>"#.into(),
        body: "]]></text><action content='x'/> zażółć 🎉".into(),
    };
    for stays in [false, true] {
        let xml = document(&Notice {
            words: words.clone(),
            stays,
        })
        .unwrap();
        // Read back from the text Windows is given.
        let text = xml.GetXml().unwrap();
        let xml = XmlDocument::new().unwrap();
        xml.LoadXml(&text).unwrap();
        let count = |name: &str| {
            let found = xml.GetElementsByTagName(&HSTRING::from(name)).unwrap();
            found.Length().unwrap()
        };
        assert_eq!((count("text"), count("action")), (2, stays as u32));
        let lines = xml.GetElementsByTagName(&HSTRING::from("text")).unwrap();
        let line = |i| lines.Item(i).unwrap().InnerText().unwrap().to_string();
        assert_eq!(
            [line(0), line(1)],
            [words.title.clone(), words.body.clone()]
        );
    }
}
