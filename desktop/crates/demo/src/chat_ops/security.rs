use super::*;
/// The way into the account security settings from the admin menu.
pub(super) fn overview() -> Choice {
    (
        web!("settings.security.title").into(),
        Pick::AccountSecurity,
    )
}
