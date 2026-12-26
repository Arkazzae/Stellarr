//! What a bot asks for, or has, so that members can talk to it: to answer its
//! name and replies to it, and to read what was said before.
use super::*;
use stellarr_client::chat_ops::admin::bots::{DIRECT, HISTORY, MENTIONS, VOICE};

/// Such a permission in the words every client uses; none for any other.
/// `slug` is what a member writes after the `@`.
fn permission(name: &str, slug: &str) -> Option<String> {
    Some(match name {
        MENTIONS => tr_fmt!(
            "Odpowiadać, gdy ktoś napisze @{slug} albo odpowie na jego wiadomość",
            "Answer when somebody writes @{slug} or replies to it",
            "Antworten, wenn jemand @{slug} schreibt oder auf seine Nachricht antwortet"
        ),
        HISTORY => tr!(
            "Czytać ostatnie wiadomości z kanału, gdy ktoś go tam zawoła, razem z imionami, godzinami i załącznikami",
            "Read the recent messages of the channel when somebody calls it there, with names, times and attachments",
            "Die letzten Nachrichten des Kanals lesen, wenn ihn dort jemand ruft, mit Namen, Zeiten und Anhängen"
        )
        .into(),
        VOICE => web!("srv.bots.permission.voice").into(),
        DIRECT => tr!(
            "Odpowiadać członkom, którzy napiszą do niego prywatnie",
            "Answer members who write to it in private",
            "Mitgliedern antworten, die ihm privat schreiben"
        )
        .into(),
        _ => return None,
    })
}

/// Such a permission that came or went between two revisions.
pub(super) fn difference(c: &Difference, slug: &str) -> Option<String> {
    let permission = permission(c.permission.as_deref()?, slug)?;
    match c.what.as_str() {
        "permission.added" => Some(tr_fmt!(
            "Nowe uprawnienie: {permission}",
            "New permission: {permission}",
            "Neue Berechtigung: {permission}"
        )),
        "permission.removed" => Some(tr_fmt!(
            "Rezygnuje z uprawnienia: {permission}",
            "Gives up the permission: {permission}",
            "Verzichtet auf die Berechtigung: {permission}"
        )),
        _ => None,
    }
}

/// `CallPermissions`: those of `held` under a `label`, if there are any.
fn list(held: &[String], slug: &str, label: &str) -> Option<Prose> {
    let named = [MENTIONS, HISTORY, DIRECT, VOICE].into_iter();
    let named = named.filter(|name| held.iter().any(|held| held == name));
    let mut said = named.filter_map(|name| permission(name, slug)).peekable();
    said.peek()?;
    let mut notes = Prose::default().note(label);
    for (n, words) in said.enumerate() {
        let over = if n == 0 { 10 } else { 0 };
        notes.push(vec![(format!("• {words}"), false)], 0, over);
    }
    Some(notes)
}

fn title() -> Block {
    let title = tr!(
        "Gdy ktoś go zawoła",
        "When somebody calls it",
        "Wenn jemand ihn ruft"
    );
    Block::Section(title.into())
}

/// What the owner reads of it before the bot is installed, with what its
/// operator is sent.
pub(super) fn review(app: &App, b: &mut Vec<Block>) {
    let label = tr!("Ten bot chce:", "This bot asks to:", "Dieser Bot möchte:");
    let Some(mut notes) = list(&app.permissions, &app.slug, label) else {
        return;
    };
    let operator = isolate(&app.operator.name);
    let mentions = app.asks(MENTIONS);
    if mentions {
        notes = notes.note(tr_fmt!(
            "Gdy członek napisze do bota albo mu odpowie, {operator} otrzymuje tę wiadomość z załącznikami i wiadomość, na którą odpowiada, razem z imionami autorów.",
            "When a member writes to the bot or replies to it, {operator} receives that message with its attachments and the message it replies to, with the names of those who wrote them.",
            "Wenn ein Mitglied dem Bot schreibt oder ihm antwortet, erhält {operator} diese Nachricht mit ihren Anhängen und die Nachricht, auf die sie antwortet, mit den Namen der Verfasser."
        ));
    }
    notes = if app.asks(HISTORY) {
        notes.note(tr_fmt!(
            "{operator} otrzymuje też ostatnie wiadomości: najwyżej 200 na jedno zawołanie i tylko to, co widzi ten, kto zawołał. Gdy nikt go nie woła, bot niczego nie czyta.",
            "{operator} receives the recent messages too: at most 200 for one call, and only what the member who called can see. While nobody calls it, the bot reads nothing.",
            "{operator} erhält auch die letzten Nachrichten: höchstens 200 pro Aufruf und nur das, was das rufende Mitglied sehen kann. Solange ihn niemand ruft, liest der Bot nichts."
        ))
    } else if !mentions {
        notes
    } else {
        notes.note(tr!(
            "Nie otrzymuje żadnej innej wiadomości z kanału.",
            "It receives no other message of the channel.",
            "Andere Nachrichten des Kanals erhält er nicht."
        ))
    };
    if mentions {
        notes = notes.note(tr!(
            "Jego odpowiedź widzą wszyscy, którzy czytają kanał.",
            "Everyone who can read the channel sees its answer.",
            "Seine Antwort sehen alle, die den Kanal lesen können."
        ));
    }
    if app.asks(VOICE) {
        notes = notes.note(web!("srv.bots.review.voice"));
    }
    if app.asks(DIRECT) {
        notes = notes.note(tr_fmt!(
            "{operator} otrzymuje wszystko, co członek napisze do bota prywatnie, razem z załącznikami i imieniem członka. Takie rozmowy nigdy nie są szyfrowane od końca do końca i członek widzi to na ich początku.",
            "{operator} receives everything a member writes to the bot in private, with attachments and the member's name. Such conversations are never end-to-end encrypted, and the member is told so at their top.",
            "{operator} erhält alles, was ein Mitglied dem Bot privat schreibt, mit Anhängen und dem Namen des Mitglieds. Solche Gespräche sind nie Ende-zu-Ende-verschlüsselt, und das Mitglied erfährt das an ihrem Anfang."
        ));
    }
    b.extend([title(), Block::Own(Box::new(notes.last()))]);
}

/// Under the lists of channels when none is ticked: that one is needed, or
/// what is left for a bot that needs none.
pub(super) fn no_channel(app: &App) -> &'static str {
    if !app.needs_no_channel() {
        web!("srv.bots.review.needsChannel")
    } else if Use::ALL.into_iter().any(|what| app.may(what)) {
        tr!(
            "Bez kanału bot będzie odpowiadać tylko prywatnie.",
            "Without a channel the bot answers only in private.",
            "Ohne Kanal antwortet der Bot nur privat."
        )
    } else {
        ""
    }
}
/// How an installed bot is doing. One that needs no channel and has none
/// answers in private.
pub(super) fn explanation(i: &Installation) -> &'static str {
    let none = Use::ALL.into_iter().all(|what| i.channels(what).is_empty());
    if i.state == "active" && none && i.permissions.iter().any(|p| p == DIRECT) {
        return tr!(
            "Bot jest zainstalowany. Członkowie mogą pisać do niego prywatnie.",
            "The bot is installed. Members can write to it in private.",
            "Der Bot ist installiert. Mitglieder können ihm privat schreiben."
        );
    }
    super::explanation(&i.state)
}

/// What an installed bot may do of it.
pub(super) fn manage(app: &App, held: &[String], b: &mut Vec<Block>) {
    let label = tr!("Ten bot może:", "This bot may:", "Dieser Bot darf:");
    if let Some(notes) = list(held, &app.slug, label) {
        b.extend([title(), Block::Own(Box::new(notes.last()))]);
    }
}
