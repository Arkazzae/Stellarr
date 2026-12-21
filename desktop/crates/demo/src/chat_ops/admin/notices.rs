use super::*;
use stellarr_client::chat_ops::admin::notices::{Edit, Source, View};
pub(in crate::chat_ops) fn personal() -> Choice {
    request(
        tr!(
            "Moje wyciszenia kanałów",
            "My muted channels",
            "Meine stummen Kanäle"
        ),
        Request::Notices(Source::Personal, None),
    )
}
pub(super) fn show(t: &mut Tools, view: View) {
    let mut items = vec![request(
        tr!(
            "Wróć do preferencji",
            "Back to preferences",
            "Zurück zu Einstellungen"
        ),
        Request::Account,
    )];
    for (r, muted) in view.channels {
        items.push(request(
            format!(
                "{} · {}",
                if muted {
                    tr!("Przywróć", "Unmute", "Ton an")
                } else {
                    tr!("Wycisz", "Mute", "Stumm")
                },
                r.name
            ),
            Request::Notices(Source::Personal, Some(Edit::Mute(r.id, !muted))),
        ));
    }
    t.show(
        tr!("Moje wyciszenia", "My mutes", "Stummschaltungen"),
        "",
        items,
    )
}
