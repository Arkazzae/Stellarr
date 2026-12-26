//! A message of the reader's that called a bot, by its name or as a reply to
//! it, and gets no answer: why, in a notice under that very message which
//! nobody else sees. The row holds it, so it scrolls with the message and
//! takes its room from the rows under it.
use super::paint::{Laid, bots_reason, plain};
use super::*;
use crate::accessibility::{Snapshot, Target};
use crate::chat_ops::event::moved;
use crate::social::PrivateId;
use crate::transcript::{Front, access};
use accesskit::{Node, Role};
use stellarr_client::chat_ops::admin::commands::{Unanswered, Why};

/// The most of them that are kept. Nobody reads older ones.
const KEPT: usize = 32;

/// One such end, for as long as the reader leaves it there.
pub(super) struct Ended {
    end: Unanswered,
    seq: usize,
    /// The bot, once it is known which it was.
    name: Option<String>,
}
/// What its row shows of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Note {
    /// Its number among all that a bot was given.
    seq: usize,
    name: Option<String>,
    why: Why,
}

/// Said of a bot that cannot be called now, by a name on one line.
pub(crate) fn unavailable(name: &str) -> String {
    tr_fmt!(
        "{name} jest teraz niedostępny.",
        "{name} is not available now.",
        "{name} ist gerade nicht verfügbar."
    )
}

impl Ended {
    fn note(&self) -> Note {
        Note {
            seq: self.seq,
            name: self.name.clone(),
            why: self.end.why.clone(),
        }
    }
    /// It is about `message` of the private conversation `talk`.
    fn in_private(&self, talk: &str, message: &str) -> bool {
        self.end.conversation.as_deref() == Some(talk) && self.end.message == message
    }
}
impl Note {
    /// What became of the call, and the bot's own reason for a no.
    fn says(&self) -> (String, Option<String>) {
        let unnamed = || tr!("Bot", "The bot", "Der Bot").to_owned();
        let name = self.name.as_deref().map_or_else(unnamed, plain);
        let text = match &self.why {
            Why::Declined(_) => tr_fmt!(
                "{name} odmówił odpowiedzi.",
                "{name} declined to answer.",
                "{name} hat die Antwort abgelehnt."
            ),
            Why::Timeout => tr_fmt!(
                "{name} nie odpowiedział na czas.",
                "{name} did not answer in time.",
                "{name} hat nicht rechtzeitig geantwortet."
            ),
            Why::Invalid => tr_fmt!(
                "{name} nie odpowiedział, bo ustawienia serwera zmieniły się w międzyczasie.",
                "{name} did not answer: the server's settings changed in the meantime.",
                "{name} hat nicht geantwortet: Die Einstellungen des Servers haben sich inzwischen geändert."
            ),
            Why::Unavailable => unavailable(&name),
        };
        let reason = match &self.why {
            Why::Declined(Some(reason)) => Some(bots_reason(reason)),
            _ => None,
        };
        (text, reason)
    }
}

impl Row {
    /// Its notices in a column `w` wide, one under the other, each with its
    /// number.
    fn lay_notes(&self, w: u32) -> impl Iterator<Item = (&Note, Laid)> {
        let mut top = 0;
        self.unanswered.iter().map(move |note| {
            let laid = Laid::of(note.says(), true, w, 0, top);
            top = laid.end;
            (note, laid)
        })
    }
    /// How much they add under the message.
    pub(crate) fn notes_height(&self, w: u32) -> u32 {
        let last = self.lay_notes(w).last();
        last.map_or(0, |(_, laid)| laid.end.div_ceil(100))
    }
}

impl ChatScene {
    /// A call of a bot's that nothing came of, as the hub says it.
    pub(in crate::chat_ops) fn call_ended(&mut self, end: Unanswered) {
        let given = &mut self.given;
        if given.ended.iter().any(|other| other.end.id == end.id) {
            return;
        }
        let seq = given.next;
        given.next += 1;
        // In private there is nobody else it could have been.
        let there = end.conversation.as_deref();
        let bot = (end.bot.clone()).or_else(|| self.social.called_in(there?));
        let name = bot.as_ref().map(|bot| bot.name.clone());
        given.ended.push(Ended { end, seq, name });
        if given.ended.len() > KEPT {
            let old = given.ended.remove(0);
            self.unnote(old.seq);
        }
        self.note_unanswered();
        // It writes no more.
        if let Some(bot) = bot {
            self.remove_typist(&bot.author_id);
        }
        self.notes_changed();
    }
    fn notes_changed(&mut self) {
        self.social.talk_changed();
        self.follow_talk();
        self.fit_room();
        self.refresh();
    }
    /// The notices of a message in a private conversation, whose rows are
    /// made with them.
    pub(crate) fn private_notes(&self, talk: &str, message: &PrivateId) -> Vec<Note> {
        let ended = self.given.ended.iter();
        let here = ended.filter(|ended| ended.in_private(talk, message.text()));
        here.map(Ended::note).collect()
    }
    /// Puts the notices under their messages, as far as those are here.
    pub(crate) fn note_unanswered(&mut self) {
        let (column, style) = (self.geometry.column(), self.appearance.style);
        let ended = self.given.ended.iter_mut();
        for ended in ended.filter(|ended| ended.end.conversation.is_none()) {
            let room = &mut self.rooms[self.active];
            let of = |row: &Row| {
                row.remote
                    .as_ref()
                    .is_some_and(|m| m.id == ended.end.message)
            };
            let Some(i) = room.messages.iter().rposition(of) else {
                continue;
            };
            let row = &mut room.messages[i];
            if row.unanswered.iter().any(|note| note.seq == ended.seq) {
                continue;
            }
            if ended.name.is_none() {
                ended.name = called(row, ended.end.reply);
            }
            row.unanswered.push(ended.note());
            let height = row.height(column, style);
            room.timeline.set_height(i, height);
        }
    }
    /// Takes notice `seq` off its message.
    fn unnote(&mut self, seq: usize) {
        let (column, style) = (self.geometry.column(), self.appearance.style);
        let room = &mut self.rooms[self.active];
        let on = |row: &Row| row.unanswered.iter().any(|note| note.seq == seq);
        if let Some(i) = room.messages.iter().position(on) {
            let row = &mut room.messages[i];
            row.unanswered.retain(|note| note.seq != seq);
            let height = row.height(column, style);
            room.timeline.set_height(i, height);
        }
    }
    /// "Zamknij" on notice `seq`.
    pub(crate) fn unanswered_activate(&mut self, seq: usize) {
        self.given.ended.retain(|ended| ended.seq != seq);
        self.focus.focused = None;
        self.unnote(seq);
        self.notes_changed();
    }
    /// "Zamknij" of every notice under row `i` of `front`.
    pub(crate) fn note_stops(&self, front: &Front, i: usize) -> Vec<(Control, Rect)> {
        let (x, y) = (front.text(), front.row_end(i));
        let notes = front.messages[i].lay_notes(front.column);
        let stop = |(note, laid): (&Note, Laid)| {
            let r = moved(laid.dismiss?, x, y);
            Some((Control::Unanswered(i, note.seq), r))
        };
        notes.filter_map(stop).collect()
    }
    pub(crate) fn paint_notes(&self, s: &mut Surface, front: &Front, i: usize) {
        let row = &front.messages[i];
        if row.unanswered.is_empty() {
            return;
        }
        let at = (front.text(), front.row_end(i));
        s.nudged(front.end_nudge(s.scale(), i), |s| {
            for (note, laid) in row.lay_notes(front.column) {
                let lit = self.lit_part(front, Control::Unanswered(i, note.seq));
                self.paint_notice_box(s, &laid, at, lit);
            }
        });
    }
    /// What a reader is told of the notices under row `i`.
    pub(crate) fn accessible_notes(&self, tree: &mut Snapshot, front: &Front, i: usize) {
        let (x, y) = (front.text(), front.row_end(i));
        for (note, laid) in front.messages[i].lay_notes(front.column) {
            let Some(r) = laid.card(x, y).intersection(front.view) else {
                continue;
            };
            let (text, reason) = note.says();
            let own = web!("integration.command.private").to_owned();
            let said = [Some(text), reason, Some(own)].into_iter().flatten();
            let mut node = Node::new(Role::Note);
            node.set_label(said.collect::<Vec<_>>().join("\n"));
            let at = format!("unanswered-{}", note.seq);
            tree.plain(Target::MessageLine(at, access::Line::Command), r, node);
        }
    }
}

/// The name of the bot that `row` called, where the server does not say it:
/// the one whose message it answers, or the only one it names.
fn called(row: &Row, reply: bool) -> Option<String> {
    if reply {
        return Some(row.wire()?.reply_to.as_ref()?.author_name.clone());
    }
    let mut named = row.called_bots();
    let first = named.next()?;
    named.all(|name| name == first).then(|| first.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Message;
    use serde_json::json;
    use std::sync::Arc;
    use stellarr_client::chat_ops::admin::commands::Called;
    use stellarr_client::chat_ops::integration::{Integration, Marker};
    use stellarr_client::live::Heard;

    /// The reader's messages, which call bots, and one of a bot's.
    fn sync(c: &mut ChatScene, rows: &[(&str, &str, &str)]) {
        let rows = rows.iter().map(|&(id, author, content)| {
            let mut m = stellarr_client::Message {
                id: id.into(),
                channel_id: "c".into(),
                content: content.into(),
                created_at: "2026-12-19T17:40:00Z".into(),
                ..Default::default()
            };
            m.author.id = author.into();
            m.author.display_name = author.into();
            let bot = Marker {
                kind: Integration::Bot,
                invoker: None,
                command: None,
            };
            m.integration = author.starts_with("a-").then_some(bot);
            m.reply_to = content.starts_with('>').then(|| stellarr_client::Quote {
                id: "q".into(),
                author_name: "Kostka".into(),
                preview: "Sześć".into(),
            });
            Arc::new(m)
        });
        let rows: Vec<_> = rows.collect();
        c.snapshot(
            0,
            rows.iter().map(|m| Message {
                raw: Some(m),
                id: &m.id,
                name: &m.author.display_name,
                author_id: &m.author.id,
                created_at: &m.created_at,
                own: m.author.id == "me",
                edited: false,
                likes: 0,
                liked: false,
                reply: m.reply_to.as_ref().map(|q| q.preview.as_str()),
                content: &m.content,
            }),
            false,
        );
    }
    fn scene() -> ChatScene {
        let mut c = ChatScene::connected(980, 700, "s".into(), "me".into(), vec!["room".into()]);
        c.me_id("me".into());
        let bot = |name: &str, slug: &str| {
            json!({"installationId": slug, "name": name, "slug": slug, "authorId": format!("a-{slug}"),
                "mentions": true, "readsHistory": false, "online": true})
        };
        let offer =
            json!({"commands": [], "bots": [bot("Helium", "helium"), bot("Kostka", "kostka")]});
        let token = c.next_offer();
        c.receive_offer(token, Some(serde_json::from_value(offer).unwrap()));
        c
    }
    const ROWS: [(&str, &str, &str); 3] = [
        ("m1", "me", "@helium co dziś?"),
        ("m2", "me", "> a teraz?"),
        ("m3", "me", "@helium i @kostka"),
    ];
    /// What the hub says to whoever called with `message`.
    fn end(c: &mut ChatScene, id: &str, message: &str, why: Why, bot: Option<&str>) {
        let bot = bot.map(|name| Called {
            name: name.into(),
            author_id: format!("a-{}", name.to_lowercase()),
        });
        c.hear(Heard::Unanswered(Unanswered {
            id: id.into(),
            message: message.into(),
            reply: message == "m2",
            conversation: None,
            bot,
            why,
        }));
    }
    /// The notices as a reader hears them, and where each has its cross.
    fn notes(c: &ChatScene) -> Vec<String> {
        let tree = Snapshot::new(1., None, Some(c));
        let notes = (tree.items.iter()).filter(|i| i.node.role() == Role::Note);
        let label = |i: &crate::accessibility::Item| i.node.label().unwrap().to_owned();
        let own = format!("\n{}", web!("integration.command.private"));
        notes.map(|i| label(i).replace(&own, "")).collect()
    }

    #[test]
    fn a_call_without_an_answer_says_so_under_the_message() {
        let mut c = scene();
        sync(&mut c, &ROWS);
        let tall = |c: &ChatScene, i: usize| c.room().timeline.tall(i).rounded();
        let before = [tall(&c, 0), tall(&c, 1)];
        end(&mut c, "i1", "m1", Why::Unavailable, None);
        end(&mut c, "i2", "m2", Why::Timeout, None);
        assert_eq!(
            notes(&c),
            [
                "Helium jest teraz niedostępny.",
                "Kostka nie odpowiedział na czas."
            ]
        );
        assert!(tall(&c, 0) > before[0] && tall(&c, 1) > before[1]);
        // The same end twice is one notice, and messages that come leave it.
        end(&mut c, "i1", "m1", Why::Unavailable, None);
        sync(&mut c, &[ROWS[0], ROWS[1], ROWS[2], ("m4", "ola", "Hej")]);
        assert_eq!(notes(&c).len(), 2);
        // Its cross takes the one it is on.
        let cross = |c: &ChatScene| {
            let mut all = vec![];
            c.entry_stops(&mut all);
            all.retain(|(c, _)| matches!(c, Control::Unanswered(..)));
            all
        };
        let [(first, r), _] = cross(&c)[..] else {
            panic!("a cross for each")
        };
        c.pointer = Some((r.x + 4, r.y + 4));
        assert_eq!(c.hit(), Some(first));
        c.activate(first);
        assert_eq!(notes(&c), ["Kostka nie odpowiedział na czas."]);
        assert_eq!(tall(&c, 0), before[0]);
    }
    /// The server says which bot it was. An older answer names none, and then
    /// a message that names two leaves it open.
    #[test]
    fn a_notice_names_the_bot_that_was_called() {
        let mut c = scene();
        sync(&mut c, &ROWS);
        let refused = Why::Declined(Some("Limit na dziś".into()));
        end(&mut c, "i1", "m3", refused, Some("Kostka"));
        end(&mut c, "i2", "m3", Why::Invalid, None);
        assert_eq!(
            notes(&c),
            [
                "Kostka odmówił odpowiedzi.\nPowód podany przez bota: Limit na dziś",
                "Bot nie odpowiedział, bo ustawienia serwera zmieniły się w międzyczasie.",
            ]
        );
    }
    #[test]
    fn an_end_before_its_message_waits_for_it() {
        let mut c = scene();
        end(&mut c, "i1", "m1", Why::Timeout, None);
        sync(&mut c, &[("m0", "ola", "Hej")]);
        assert!(notes(&c).is_empty());
        sync(&mut c, &[("m0", "ola", "Hej"), ROWS[0]]);
        assert_eq!(notes(&c), ["Helium nie odpowiedział na czas."]);
    }
    /// The hub says that a bot writes for as long as a call waits. Neither an
    /// answer nor another end waits for that to pass.
    #[test]
    fn a_bot_writes_no_more_once_its_call_has_ended() {
        let mut c = scene();
        sync(&mut c, &ROWS);
        let writes = |c: &mut ChatScene| {
            c.on_typing(0, "a-kostka".into(), "Kostka".into(), 6000);
            assert!(c.typing.sentence().is_some());
        };
        writes(&mut c);
        end(&mut c, "i1", "m1", Why::Timeout, Some("Kostka"));
        assert!(c.typing.sentence().is_none());
        writes(&mut c);
        let answer = ("m4", "a-kostka", "Sześć");
        sync(&mut c, &[ROWS[0], ROWS[1], ROWS[2], answer]);
        assert!(c.typing.sentence().is_none());
    }
}
