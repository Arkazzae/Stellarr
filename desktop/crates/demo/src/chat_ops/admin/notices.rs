use super::*;
use stellarr_client::chat_ops::admin::notices::{Edit, Source, View};
pub(in crate::chat_ops) fn personal() -> Choice {
    request(
        "Moje wyciszenia kanałów",
        Request::Notices(Source::Personal, None),
    )
}
pub(super) fn defaults() -> Choice {
    request(
        "Domyślne powiadomienia serwera",
        Request::Notices(Source::Defaults, None),
    )
}
pub(super) fn show(t: &mut Tools, view: View) {
    let mut items = vec![request("Wróć do ustawień", Request::Menu)];
    let (title, source) = if let Some(d) = view.defaults {
        for (name, on, edit) in [
            (
                "Wszystkie wiadomości",
                d.all_messages,
                Edit::AllMessages(!d.all_messages),
            ),
            (
                "Tylko wzmianki",
                d.mentions_only,
                Edit::MentionsOnly(!d.mentions_only),
            ),
            (
                "Dźwięk dołączenia",
                d.voice_join_sound,
                Edit::VoiceJoinSound(!d.voice_join_sound),
            ),
            (
                "Wycisz serwer",
                d.server_muted,
                Edit::ServerMuted(!d.server_muted),
            ),
        ] {
            items.push(request(
                format!("{} · {name}", if on { "Tak" } else { "Nie" }),
                Request::Notices(Source::Defaults, Some(edit)),
            ));
        }
        ("Domyślne powiadomienia serwera", Source::Defaults)
    } else {
        items[0] = request("Wróć do preferencji", Request::Account);
        ("Moje wyciszenia", Source::Personal)
    };
    for (r, muted) in view.channels {
        items.push(request(
            format!("{} · {}", if muted { "Przywróć" } else { "Wycisz" }, r.name),
            Request::Notices(source, Some(Edit::Mute(r.id, !muted))),
        ));
    }
    t.show(title, "", items)
}
