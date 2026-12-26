//! What the app says outside its window, in the web's words. The system draws
//! these beside other apps, so a line is plain, short text: the web's own
//! limits, one paragraph, and nothing that could pass for something else.
use super::*;
use stellarr_client::attention::Happening;
use stellarr_ui::text::{Face, LineBox};

/// The two lines of a system notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    pub title: String,
    pub body: String,
}

/// The web's `notificationPreview` limit, in UTF-16 units.
const BODY: usize = 140;
/// What the web's worker keeps of a title.
const TITLE: usize = 200;

/// What a person could hide in a text to change how the rest of the line, or
/// the system's own text beside it, reads.
fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{fffe}' | '\u{ffff}')
}

/// The first words of a text on one line.
pub(crate) fn line(text: &str, limit: usize) -> String {
    let mut out = String::new();
    for word in text.split(|c: char| c.is_whitespace() || c == '\u{feff}') {
        // Four bytes a unit at most: past that the rest is cut anyway.
        if out.len() > limit * 4 {
            break;
        }
        let gap = out.len();
        out.extend(word.chars().filter(|c| !hidden(*c)));
        if gap > 0 && out.len() > gap {
            out.insert(gap, ' ');
        }
    }
    if out.encode_utf16().count() <= limit {
        return out;
    }
    let mut units = 0;
    let end = out.char_indices().find(|(_, c)| {
        units += c.len_utf16();
        units >= limit
    });
    out.truncate(end.map_or(out.len(), |(at, _)| at));
    out.truncate(out.trim_end().len());
    out.push('…');
    out
}

/// Somebody called on the reader in a channel, named when it is known.
pub fn mention(author: &str, channel: Option<&str>, message: &str) -> Words {
    let title = match channel {
        Some(channel) => tr_fmt!(
            "{} oznacza Cię na #{}",
            "{} mentioned you in #{}",
            "{} erwähnte Sie in #{}",
            author,
            channel
        ),
        None => tr_fmt!(
            "{} oznacza Cię w wiadomości",
            "{} mentioned you in a message",
            "{} hat Sie in einer Nachricht erwähnt",
            author
        ),
    };
    Words {
        title: line(&title, TITLE),
        body: line(message, BODY),
    }
}

/// A private call rings.
pub fn calling(caller: &str) -> Words {
    Words {
        title: line(caller, TITLE),
        body: web!("dm.systemIncomingCall").into(),
    }
}

/// What the server's push notices say. They name nobody and quote nothing:
/// not a person, not a channel, not an event and never a word of a private
/// conversation, encrypted or not.
fn push(title: &str, body: &str) -> Words {
    Words {
        title: title.into(),
        body: body.into(),
    }
}
/// A private message came.
pub fn private_message() -> Words {
    push(
        tr!(
            "Nowa wiadomość prywatna",
            "New direct message",
            "Neue Direktnachricht"
        ),
        tr!(
            "Masz nową wiadomość prywatną. Otwórz Stellarr, aby ją przeczytać.",
            "You have a new direct message. Open Stellarr to read it.",
            "Sie haben eine neue Direktnachricht erhalten. Öffnen Sie Stellarr, um sie zu lesen."
        ),
    )
}
/// Somebody called on the reader on a server that is not open.
pub fn mention_elsewhere() -> Words {
    push(
        tr!("Nowa wzmianka", "New mention", "Neue Erwähnung"),
        tr!(
            "Ktoś wspomniał o Tobie na kanale. Otwórz Stellarr, aby to przeczytać.",
            "Someone mentioned you in a channel. Open Stellarr to read it.",
            "Sie wurden in einem Kanal erwähnt. Öffnen Sie Stellarr, um die Nachricht zu lesen."
        ),
    )
}
/// A bot answered the reader's message, on any server.
pub fn answered() -> Words {
    push(
        tr!(
            "Bot Ci odpowiedział",
            "A bot answered you",
            "Ein Bot hat Ihnen geantwortet"
        ),
        tr!(
            "Bot odpowiedział na Twoją wiadomość na kanale. Otwórz Stellarr, aby to przeczytać.",
            "A bot answered your message in a channel. Open Stellarr to read it.",
            "Ein Bot hat auf Ihre Nachricht in einem Kanal geantwortet. Öffnen Sie Stellarr, um die Antwort zu lesen."
        ),
    )
}
/// Something about an event the reader signed up for.
pub fn event(what: Happening) -> Words {
    push(
        match what {
            Happening::Reminder => tr!(
                "Wydarzenie zaraz się zacznie",
                "An event starts soon",
                "Ein Event beginnt bald"
            ),
            Happening::Seat => tr!(
                "Masz miejsce na wydarzeniu",
                "You have a seat at an event",
                "Sie haben einen Platz bei einem Event"
            ),
            Happening::Changed => tr!(
                "Wydarzenie, na które się zapisałeś, zmieniło się",
                "An event you signed up for changed",
                "Ein Event, für das Sie sich angemeldet haben, hat sich geändert"
            ),
            Happening::Cancelled => tr!(
                "Wydarzenie zostało odwołane",
                "An event was cancelled",
                "Ein Event wurde abgesagt"
            ),
        },
        tr!(
            "Otwórz Stellarr, żeby zobaczyć szczegóły.",
            "Open Stellarr to see it.",
            "Öffnen Sie Stellarr, um es zu sehen."
        ),
    )
}

/// The number on the app's icon, as straight RGBA in a square of `px`: a
/// disc in the colour of the rail's own counts.
pub fn count(unread: u32, px: u32) -> Vec<u8> {
    let text = if unread > 99 {
        String::from("99+")
    } else {
        unread.to_string()
    };
    let face = Face::new(11, 700).tabular();
    // More digits are laid out in a larger square and drawn smaller.
    let wide = face.width(&text);
    let side = (wide + 5).max(16);
    let mut s = Surface::scaled(side, side, px as f32 / side as f32);
    s.rounded(Rect::new(0, 0, side, side), side / 2, BRAND);
    let y = LineBox::centred(11, 0, side);
    face.draw(&mut s, (side - wide) as i32 / 2, y, &text, ON_BRAND);
    s.pixels().to_vec()
}
/// That number for those who hear the taskbar read out.
pub fn counted(unread: u32) -> String {
    if unread == 0 {
        return String::new();
    }
    tr_fmt!("Nieprzeczytane: {}", "Unread: {}", "Ungelesen: {}", unread)
}

impl ChatScene {
    /// The name of a text channel of this server.
    pub fn alert_channel_name(&self, index: usize) -> Option<&str> {
        Some(self.live.as_ref()?.names.get(index)?)
    }
    /// Who is calling in the conversation that rings.
    pub fn alert_caller(&self) -> Option<&str> {
        let id = self.ringing_channel()?;
        let list = &self.social.list.conversations;
        Some(&list.iter().find(|c| c.id == id)?.peer.display_name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use language::Locale;

    /// The words come from the web's own catalogs, so a change there shows
    /// here.
    fn catalog(locale: Locale) -> serde_json::Value {
        let path = format!(
            "{}/../../../locales/{}.json",
            env!("CARGO_MANIFEST_DIR"),
            locale.code()
        );
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    }
    fn in_every_language(check: impl Fn(&serde_json::Value)) {
        for locale in Locale::ALL {
            let before = stellarr_client::language::activate(locale);
            check(&catalog(locale));
            stellarr_client::language::activate(before);
        }
    }

    #[test]
    fn a_mention_and_a_call_are_told_in_the_webs_words() {
        in_every_language(|words| {
            let say = |key: &str| {
                words["web"][key]
                    .as_str()
                    .unwrap()
                    .replace("{author}", "Nils")
                    .replace("{channel}", "projekt")
            };
            let told = mention("Nils", Some("projekt"), "@ada spójrz\n na  to");
            assert_eq!(told.title, say("notifications.systemMention"));
            assert_eq!(told.body, "@ada spójrz na to");
            let told = mention("Nils", None, "@ada");
            assert_eq!(told.title, say("notifications.mentionTitle"));
            let told = calling("Maja Nowak");
            assert_eq!(told.title, "Maja Nowak");
            assert_eq!(told.body, say("dm.systemIncomingCall"));
        });
    }

    #[test]
    fn what_came_while_away_is_told_in_the_words_of_the_servers_push() {
        in_every_language(|words| {
            let say = |title: &str, body: &str| {
                let word = |key: &str| words["api"][key].as_str().unwrap().to_owned();
                Words {
                    title: word(title),
                    body: word(body),
                }
            };
            assert_eq!(
                private_message(),
                say(
                    "NotificationDirectMessagePushTitle",
                    "NotificationDirectMessageBody"
                )
            );
            assert_eq!(
                mention_elsewhere(),
                say("NotificationMentionPushTitle", "NotificationMentionBody")
            );
            for (what, title) in [
                (Happening::Reminder, "EventReminderPushTitle"),
                (Happening::Seat, "EventSeatPushTitle"),
                (Happening::Changed, "EventChangedPushTitle"),
                (Happening::Cancelled, "EventCancelledPushTitle"),
            ] {
                assert_eq!(event(what), say(title, "EventPushBody"));
            }
        });
    }

    #[test]
    fn a_count_fills_its_square_and_leaves_the_corners_clear() {
        for (unread, px) in [(1, 16), (12, 16), (100, 16), (4000, 40), (7, 24)] {
            let rgba = count(unread, px);
            assert_eq!(rgba.len() as u32, px * px * 4, "{unread} at {px}");
            let alpha = |x: u32, y: u32| rgba[((y * px + x) * 4 + 3) as usize];
            let last = px - 1;
            for (x, y) in [(0, 0), (last, 0), (0, last), (last, last)] {
                assert!(alpha(x, y) < 64, "{unread} at {px}");
            }
            assert_eq!(alpha(px / 2, px / 2), 255);
            // There is a number on the disc, however thin.
            let (pixels, _) = rgba.as_chunks::<4>();
            assert!(
                pixels
                    .iter()
                    .any(|p| p[0] > 170 && p[1] > 170 && p[3] == 255)
            );
        }
        assert_eq!(count(100, 32), count(5000, 32));
        assert_ne!(count(99, 32), count(100, 32));
    }

    #[test]
    fn a_line_from_somebody_else_is_short_and_plain() {
        // As the web cuts it: 139 units and the dots, never half an emoji.
        let long = line(&"a".repeat(500), 140);
        assert_eq!(long, format!("{}…", "a".repeat(139)));
        assert_eq!(line(&"a".repeat(140), 140), "a".repeat(140));
        let emoji = line(&format!("{}🎉🎉", "a".repeat(138)), 140);
        assert_eq!(emoji, format!("{}…", "a".repeat(138)));
        assert_eq!(
            line(&format!("{} {}", "a".repeat(138), "b".repeat(9)), 140)
                .chars()
                .last(),
            Some('…')
        );
        // Control characters would break the notification, and a direction
        // override would turn the words around it.
        assert_eq!(
            line("a\u{0}b\u{1b}[31m \u{7}\t\r\n c\u{202e}d\u{2066}", 140),
            "ab[31m cd"
        );
        assert_eq!(line(" \n\u{200b}\u{feff} ", 140), "\u{200b}");
        // Markup stays as typed: each system escapes it for itself.
        assert_eq!(line("<b>&amp;</b>", 140), "<b>&amp;</b>");
        assert!(
            mention(&"n".repeat(9000), Some("c"), "x")
                .title
                .encode_utf16()
                .count()
                <= TITLE
        );
    }
}
