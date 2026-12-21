use super::*;
use ::windows::{
    Data::Xml::Dom::XmlDocument,
    Foundation::TypedEventHandler,
    UI::Notifications::{
        NotificationSetting, ToastNotification, ToastNotificationManager, ToastNotifier,
    },
    core::{HSTRING, IInspectable, Result},
};

pub(super) struct Handle(ToastNotifier, ToastNotification);
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = self.0.Hide(&self.1);
    }
}
/// Set once the app's identity is registered; before that the system has no
/// setting of Stellarr's to read.
static REGISTERED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub(super) fn show(label: &'static str, reply: Reply) -> Option<Handle> {
    create(label, reply).ok().flatten()
}
/// Reads whether Windows lets Stellarr's notifications through.
pub(super) fn probe(answer: Answer) {
    if !REGISTERED.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let setting = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(
        stellarr_client::attention::APP_ID,
    ))
    .and_then(|n| n.Setting());
    answer.send(match setting {
        Ok(s) if s == NotificationSetting::Enabled => Popups::Ready,
        Ok(_) => Popups::Blocked,
        Err(_) => Popups::Missing,
    })
}
fn create(label: &'static str, reply: Reply) -> Result<Option<Handle>> {
    if !stellarr_client::attention::register() {
        return Ok(None);
    }
    REGISTERED.store(true, std::sync::atomic::Ordering::Relaxed);
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(
        stellarr_client::attention::APP_ID,
    ))?;
    if notifier.Setting()? != NotificationSetting::Enabled {
        return Ok(None);
    }
    let xml = XmlDocument::new()?;
    // Only fixed translations, never message or account data.
    xml.LoadXml(&HSTRING::from(format!(r#"<toast><visual><binding template="ToastGeneric"><text>Stellarr</text><text>{label}</text></binding></visual><audio silent="true"/></toast>"#)))?;
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
        move |_, _| {
            reply.send(true);
            Ok(())
        },
    ))?;
    notifier.Show(&toast)?;
    Ok(Some(Handle(notifier, toast)))
}
