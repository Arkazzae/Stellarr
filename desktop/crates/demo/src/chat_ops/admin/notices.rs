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
pub(super) fn defaults() -> Choice {
    request(
        tr!(
            "Domyślne powiadomienia serwera",
            "Server notification defaults",
            "Standardmitteilungen des Servers"
        ),
        Request::Notices(Source::Defaults, None),
    )
}
pub(super) fn show(t: &mut Tools, view: View) {
    let mut items = vec![request(
        tr!(
            "Wróć do ustawień",
            "Back to settings",
            "Zurück zu Einstellungen"
        ),
        Request::Menu,
    )];
    let (title, source) = if let Some(d) = view.defaults {
        for (name, on, edit) in [
            (
                tr!("Wszystkie wiadomości", "All messages", "Alle Nachrichten"),
                d.all_messages,
                Edit::AllMessages(!d.all_messages),
            ),
            (
                tr!("Tylko wzmianki", "Mentions only", "Nur Erwähnungen"),
                d.mentions_only,
                Edit::MentionsOnly(!d.mentions_only),
            ),
            (
                web!("shell.voiceJoinSound"),
                d.voice_join_sound,
                Edit::VoiceJoinSound(!d.voice_join_sound),
            ),
            (
                tr!("Wycisz serwer", "Mute server", "Server stummschalten"),
                d.server_muted,
                Edit::ServerMuted(!d.server_muted),
            ),
        ] {
            items.push(request(
                format!(
                    "{} · {name}",
                    if on {
                        tr!("Tak", "Yes", "Ja")
                    } else {
                        tr!("Nie", "No", "Nein")
                    }
                ),
                Request::Notices(Source::Defaults, Some(edit)),
            ));
        }
        (
            tr!(
                "Domyślne powiadomienia serwera",
                "Server notification defaults",
                "Standardmitteilungen des Servers"
            ),
            Source::Defaults,
        )
    } else {
        items[0] = request(
            tr!(
                "Wróć do preferencji",
                "Back to preferences",
                "Zurück zu Einstellungen"
            ),
            Request::Account,
        );
        (
            tr!("Moje wyciszenia", "My mutes", "Stummschaltungen"),
            Source::Personal,
        )
    };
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
            Request::Notices(source, Some(Edit::Mute(r.id, !muted))),
        ));
    }
    t.show(title, "", items)
}
