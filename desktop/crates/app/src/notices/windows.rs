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
pub(super) fn show(label: &'static str, reply: Reply) -> Option<Handle> {
    create(label, reply).ok().flatten()
}
fn create(label: &'static str, reply: Reply) -> Result<Option<Handle>> {
    if !stellarr_client::attention::register() {
        return Ok(None);
    }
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
