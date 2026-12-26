//! A draft per conversation, as the web keeps one: leaving a conversation
//! puts its words and files aside, and opening it brings them back. A change
//! of protection, new account keys or a conversation gone from the list
//! leaves them, as on the web. The app keeps them between runs, sealed
//! (`stellarr_client::drafts`).
use super::*;
use crate::drafts::{Held, Spot};
use stellarr_client::chat_ops::agenda::clock::Timestamp;
use stellarr_client::drafts::Draft as Kept;

/// A conversation's draft while another one, or none, is open: its words,
/// its files, the key its send goes out with again and the time it was given
/// to go out at.
#[derive(Default)]
pub(super) struct Parked {
    field: Draft,
    files: Vec<Waiting>,
    retry: Option<String>,
    at: Option<Timestamp>,
}

/// A message on its way: what the draft it came from held when it left.
pub(super) struct Outgoing {
    conversation: String,
    text: Secret,
    files: Vec<String>,
    /// The key of one written on a person's card, which came from no draft.
    card: Option<String>,
    /// It was to go out at a time.
    timed: bool,
    /// It was refused, or stopped: a later refusal is not about it.
    settled: bool,
}

/// Puts the files of `kept` that are not among `files` before them.
fn put_before(files: &mut Vec<Waiting>, kept: Vec<Waiting>) {
    let new = |f: &Waiting| !files.iter().any(|there| there.id == f.id);
    let back: Vec<_> = kept.into_iter().filter(new).collect();
    files.splice(0..0, back);
}

impl Panel {
    /// Puts the open conversation's draft aside under its id before another
    /// view replaces it. What a security card's field holds is a code or a
    /// password, never a draft, and is not kept; the files under the card are.
    pub(super) fn park_dm_draft(&mut self) {
        let Some(id) = self.conversation.as_ref().map(|(id, _)| id.clone()) else {
            return;
        };
        self.unsent = "";
        let files = std::mem::take(&mut self.files);
        if self.backup_input() {
            if !files.is_empty() {
                put_before(&mut self.parked.entry(id).or_default().files, files);
            }
            return;
        }
        let field = std::mem::take(&mut self.field);
        let retry = self.retry.take();
        let at = self.later.at.take();
        let code = field.code.on || field.code.language.is_some();
        if !field.body.is_empty() || !files.is_empty() || at.is_some() || code {
            self.parked.insert(
                id,
                Parked {
                    field,
                    files,
                    retry,
                    at,
                },
            );
        }
    }
    /// Brings back the open conversation's draft once its field takes text:
    /// an encrypted conversation's waits until it is unlocked.
    pub(super) fn resume_dm_draft(&mut self) {
        let Some(id) = self.conversation.as_ref().map(|(id, _)| id.clone()) else {
            return;
        };
        if self.security.is_some()
            || !self.editable()
            || !self.field.body.is_empty()
            || !self.files.is_empty()
        {
            return;
        }
        if let Some(parked) = self.parked.remove(&id) {
            self.field = parked.field;
            self.files = parked.files;
            self.retry = parked.retry;
            self.later.at = parked.at;
            self.files_return();
        }
    }
    /// The open conversation's draft goes out as it stands, or is to at a
    /// time. It stays in the field until the answer, and may be written on
    /// meanwhile.
    pub(super) fn draft_leaves(&mut self, timed: bool) {
        self.unsent = "";
        self.out = self.conversation.as_ref().map(|(id, _)| Outgoing {
            conversation: id.clone(),
            text: Secret::new(self.field.body.clone()),
            files: self.files.iter().map(|f| f.id.clone()).collect(),
            card: None,
            timed,
            settled: false,
        });
    }
    /// The message on its way is stopped here: no refusal is about it.
    pub(super) fn draft_stopped(&mut self) {
        if let Some(out) = &mut self.out {
            out.settled = true
        }
    }
    /// The message on its way did not go, and the open field says so. False
    /// when it says nothing: `why` was not about its message, or has a card
    /// of its own.
    pub(super) fn draft_refused(&mut self, why: &str) -> bool {
        let Some(out) = self.out.as_mut().filter(|out| !out.settled) else {
            return false;
        };
        out.settled = true;
        let here = |c: &(String, Page)| c.0 == out.conversation;
        if why == stellarr_client::encryption::CODE_CHANGED
            || self.security.is_some()
            || !self.conversation.as_ref().is_some_and(here)
        {
            return false;
        }
        self.unsent = if out.timed {
            crate::chat_ops::agenda::schedule_refusal(why)
        } else {
            crate::live::unsent(false)
        };
        true
    }
    /// The same words, or files, are another message now.
    pub(super) fn draft_changed(&mut self) {
        self.retry = None;
        self.notice = "";
        self.unsent = "";
    }
    /// A message from a person's card goes out past the draft, under `key`.
    pub(super) fn card_leaves(&mut self, conversation: &str, text: &str, key: &str) {
        self.out = Some(Outgoing {
            conversation: conversation.into(),
            text: Secret::new(text.into()),
            files: vec![],
            card: Some(key.into()),
            timed: false,
            settled: false,
        });
    }
    /// The message from a card did not go.
    pub(super) fn card_refused(&mut self) {
        if let Some(out) = self.out.take_if(|out| out.card.is_some()) {
            self.card_waits(&out.conversation, out.text.reveal(), out.card);
        }
    }
    /// Words written on a card end the draft of `conversation`. Alone there
    /// they keep the `key` they went out under, so Enter sends the same
    /// message again.
    pub(super) fn card_waits(&mut self, conversation: &str, text: &str, key: Option<String>) {
        let here = self.current().is_some_and(|c| c.id == conversation);
        let (field, files, retry) = if here && self.editable() && !self.backup_input() {
            (&mut self.field, &self.files, &mut self.retry)
        } else {
            let draft = self.parked.entry(conversation.to_owned()).or_default();
            (&mut draft.field, &draft.files, &mut draft.retry)
        };
        let alone = field.body.is_empty() && files.is_empty();
        let words = [field.body.as_str(), text].join("\n");
        *field = Draft::kept(words.trim_start_matches('\n'));
        *retry = key.filter(|_| alone);
    }
    /// The server has the message of `conversation`: what it was made of
    /// leaves the draft, in the field or put aside since, and what was
    /// written after it stays, as words.
    pub(super) fn draft_arrived(&mut self, conversation: &str) {
        let own = |out: &mut Outgoing| out.conversation == conversation;
        let Some(out) = self.out.take_if(own) else {
            return;
        };
        if out.card.is_some() {
            return;
        }
        self.files_sent(&out.files);
        let more = |file: &Waiting| !out.files.contains(&file.id);
        if self
            .conversation
            .as_ref()
            .is_some_and(|c| c.0 == conversation)
        {
            self.files.retain(more);
            // A security card's code is in the field, not the draft.
            if !self.backup_input() {
                self.field.consume(out.text.reveal());
                self.unsent = "";
                self.retry = None;
                self.later.at = None;
            }
        }
        if let Some(d) = self.parked.get_mut(conversation) {
            d.files.retain(more);
            d.field.consume(out.text.reveal());
            d.retry = None;
            d.at = None;
            if d.files.is_empty() && d.field.body.is_empty() {
                self.parked.remove(conversation);
            }
        }
    }
    /// Whether the field takes what is typed: a message being written also
    /// while an answer is awaited, but no code while one is checked.
    pub(super) fn takes_words(&self) -> bool {
        let message = self.conversation.is_some() && !self.backup_input();
        self.editable() && (message || !self.pending)
    }

    /// What waits in every conversation, the open one's field included
    /// unless it holds a code.
    pub(crate) fn held_drafts<'a>(&'a self, each: &mut impl FnMut(Spot<'a>, Held<'a>)) {
        let open = self.conversation.as_ref().map(|(id, _)| id);
        let ids = self.parked.keys();
        for id in ids.chain(open.filter(|id| !self.parked.contains_key(*id))) {
            let parked = self.parked.get(id);
            let mut words = parked.map_or(("", None, None), |p| {
                (p.field.body.as_str(), p.at, p.field.kept_code())
            });
            let mut files: Vec<_> = parked.iter().flat_map(|p| &p.files).collect();
            if Some(id) == open {
                if !self.backup_input() && !self.field.body.is_empty() {
                    words = (&self.field.body, self.later.at, self.field.kept_code());
                }
                files.extend(&self.files);
            }
            let (text, at, code) = words;
            if !text.is_empty() || !files.is_empty() {
                let held = Held {
                    text,
                    code,
                    at: at.filter(|_| !text.is_empty()),
                    files,
                };
                each(Spot::Direct(id), held)
            }
        }
    }
    /// Puts a kept draft in its conversation: its words unless some wait
    /// there, and its files before those added since.
    pub(crate) fn put_draft(&mut self, id: &str, kept: &Kept) {
        let open = self
            .conversation
            .as_ref()
            .is_some_and(|(open, _)| open == id);
        let used = !self.field.body.is_empty() || !self.files.is_empty();
        let takes = self.security.is_none() && self.editable();
        let own = open && !self.backup_input() && (used || takes);
        let (field, files, retry, at) = if own {
            let at = &mut self.later.at;
            (&mut self.field, &mut self.files, &mut self.retry, at)
        } else {
            let d = self.parked.entry(id.to_owned()).or_default();
            (&mut d.field, &mut d.files, &mut d.retry, &mut d.at)
        };
        let before = files.len();
        put_before(files, kept.files.clone());
        let words = field.body.is_empty() && !kept.text.is_empty();
        if words {
            *field = Draft::put_back(&kept.text, kept.code.as_deref());
            *at = kept.at.or(*at);
        }
        if words || files.len() > before {
            *retry = None;
        }
    }
    /// Takes over the drafts of `old`, the scene of the same account that
    /// this one replaces.
    pub(crate) fn adopt_drafts(&mut self, old: &mut Self) {
        old.park_dm_draft();
        self.parked.extend(old.parked.drain());
        self.uploads = std::mem::take(&mut old.uploads);
        self.out = old.out.take();
    }
    /// Notes whether this device could keep the words of the conversation
    /// `id`, in its field or put aside.
    pub(crate) fn draft_saved(&mut self, id: &str, saved: bool) {
        let open = self.conversation.as_ref().is_some_and(|c| c.0 == id);
        if open && !self.backup_input() {
            self.field.unsaved = !saved
        }
        if let Some(parked) = self.parked.get_mut(id) {
            parked.field.unsaved = !saved
        }
    }
    /// Whether this device could not keep the words of a conversation.
    pub(crate) fn words_unkept(&self) -> bool {
        let parked = self.parked.values().map(|parked| &parked.field);
        parked.chain([&self.field]).any(Draft::unkept)
    }
    /// Whether a message of the open conversation waits for its answer.
    pub(crate) fn sending(&self) -> bool {
        self.pending && self.out.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{chat, click, page, person, state};
    use super::*;
    use stellarr_client::social::Encryption;

    impl Panel {
        /// The names of the files in the open field.
        pub(crate) fn file_names(&self) -> Vec<String> {
            self.files.iter().map(|f| f.source.name()).collect()
        }
        /// The words put aside for the conversation `id`.
        pub(crate) fn parked_words(&self, id: &str) -> &str {
            &self.parked[id].field.body
        }
    }
    /// A kept draft of these words, or of a file of this name.
    fn words(text: &str) -> Kept {
        Kept {
            text: text.to_owned().into(),
            ..Kept::default()
        }
    }
    fn file(name: &str) -> Kept {
        Kept {
            files: vec![Source::Path(name.into()).into()],
            ..Kept::default()
        }
    }

    fn plain(id: &str, peer: &str) -> Conversation {
        Conversation {
            id: id.into(),
            peer: person(peer),
            unread: 0,
            encryption: Some(Encryption {
                state: "off".into(),
                requested_by_id: None,
                enabled_at: None,
                current_epoch_id: None,
            }),
            last_message: None,
            held: false,
            program: None,
        }
    }
    /// The encrypted conversation of `state()` and two plain ones.
    fn three() -> State {
        let mut list = state();
        list.conversations.push(plain("a", "leon"));
        list.conversations.push(plain("b", "ola"));
        list
    }
    fn open(scene: &mut ChatScene, id: &str) {
        let empty = Page {
            messages: vec![],
            next_cursor: None,
        };
        scene.social_result(View::Conversation(three(), id.into(), empty));
        scene.give_field_keys(true);
    }
    fn social(scene: &mut ChatScene) {
        scene.open_social();
        scene.take_action();
        scene.social_result(View::List(three()));
    }

    #[test]
    fn each_conversation_keeps_its_own_draft_and_files() {
        let mut scene = chat();
        social(&mut scene);
        open(&mut scene, "a");
        scene.event(Event::Text("do Leona".into()), 0);
        scene.event(Event::Drop("mapa.png".into()), 0);
        // Another conversation opens from the list with the draft there:
        // nothing asks to clear it first.
        assert!(scene.side_width() > 0);
        let other = scene
            .social_buttons()
            .into_iter()
            .find(|(b, ..)| *b == Button::Run(Op::Read("b".into(), None)))
            .unwrap()
            .1;
        click(&mut scene, other);
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(Op::Read("b".into(), None)))
        );
        assert_eq!(scene.social.notice, "");
        open(&mut scene, "b");
        assert!(scene.social.field.body.is_empty() && scene.social.files.is_empty());
        scene.event(Event::Text("do Oli".into()), 0);
        open(&mut scene, "a");
        assert_eq!(scene.social.field.body, "do Leona");
        assert_eq!(scene.social.file_names(), ["mapa.png"]);
        // The same conversation read again, and a trip through the list,
        // bring it back as it was.
        open(&mut scene, "a");
        assert_eq!(scene.social.field.body, "do Leona");
        scene.social_result(View::List(three()));
        assert!(scene.social.field.body.is_empty() && scene.social.files.is_empty());
        open(&mut scene, "b");
        assert_eq!(scene.social.field.body, "do Oli");
        // So do the server side and the panel opened again.
        assert!(scene.leave_direct());
        assert!(!scene.social.open);
        social(&mut scene);
        open(&mut scene, "b");
        assert_eq!(scene.social.field.body, "do Oli");
        // A sent message leaves nothing behind.
        scene.event(Event::Key(Key::Enter), 0);
        let Some(Action::Social(Op::Send { text, .. })) = scene.take_action() else {
            panic!("no send")
        };
        assert_eq!(text, "do Oli");
        let mut sent = page(true).messages.remove(0);
        sent.channel_id = "b".into();
        scene.social_result(View::Sent(sent));
        open(&mut scene, "a");
        open(&mut scene, "b");
        assert!(scene.social.field.body.is_empty());
    }

    /// The web's composer keeps what is typed while a send waits, and a
    /// refused message's own words with it.
    #[test]
    fn words_typed_during_a_send_stay_after_its_answer() {
        #[derive(Clone, Copy, PartialEq, Debug)]
        enum Way {
            Plain,
            File,
            Sealed,
            Planned,
        }
        // Where the answer finds the reader: there, in another conversation,
        // back on the server's side, or in the lists with something pressed.
        for (way, at) in [Way::Plain, Way::File, Way::Sealed, Way::Planned]
            .into_iter()
            .flat_map(|way| (0..4).map(move |at| (way, at)))
        {
            for went in [true, false] {
                let id = if way == Way::Sealed { "dm" } else { "a" };
                let back = |scene: &mut ChatScene| {
                    if way == Way::Sealed {
                        scene.social_result(View::Conversation(three(), id.into(), page(false)));
                        scene.social_result(View::Unlocked(id.into(), page(true)));
                        scene.give_field_keys(true);
                    } else {
                        open(scene, id);
                    }
                    scene.take_action();
                };
                let mut scene = chat();
                social(&mut scene);
                back(&mut scene);
                scene.event(Event::Text("pierwsza".into()), 0);
                if way == Way::File {
                    scene.event(Event::Drop("mapa.png".into()), 0);
                    files::all_up(&mut scene);
                }
                if way == Way::Planned {
                    let hour = std::time::Duration::from_secs(3600);
                    scene.social.later.at = Some(Timestamp::now() + hour);
                }
                scene.event(Event::Key(Key::Enter), 0);
                let sent = scene.take_action();
                assert!(matches!(
                    (way, sent),
                    (Way::Plain, Some(Action::Social(Op::Send { .. })))
                        | (Way::File, Some(Action::Social(Op::SendFile { .. })))
                        | (Way::Sealed, Some(Action::Social(Op::Sealed { .. })))
                        | (Way::Planned, Some(Action::Social(Op::Plan(..))))
                ));
                assert!(scene.sending());
                scene.event(Event::Text(" drugax".into()), 0);
                scene.event(Event::Key(Key::Backspace), 0);
                assert_eq!(scene.social.field.body, "pierwsza druga");
                // One message at a time: Enter waits for the answer.
                scene.event(Event::Key(Key::Enter), 0);
                assert!(scene.take_action().is_none() && scene.sending());
                match at {
                    0 => {}
                    1 => open(&mut scene, "b"),
                    _ => {
                        assert!(scene.leave_direct());
                    }
                }
                if at == 3 {
                    social(&mut scene);
                    scene.social.home.tab = Tab::Add;
                    let mut controls = scene.social_buttons().into_iter();
                    let field = controls.find(|(b, ..)| *b == Button::Input);
                    click(&mut scene, field.unwrap().1);
                    scene.event(Event::Text("nowy".into()), 0);
                    scene.event(Event::Key(Key::Enter), 0);
                    let asked = scene.take_action();
                    assert_eq!(asked, Some(Action::Social(Op::Invite("nowy".into()))));
                }
                scene.social_result(match (went, way) {
                    (false, _) => View::Error("offline"),
                    (_, Way::Planned) => View::Queued(id.into()),
                    _ => {
                        let mut sent = page(true).messages.remove(0);
                        sent.channel_id = id.into();
                        View::Sent(sent)
                    }
                });
                if at == 2 {
                    social(&mut scene);
                }
                if at > 0 {
                    back(&mut scene);
                }
                let (words, files) = match (went, way) {
                    (true, _) => ("druga", 0),
                    (_, Way::File) => ("pierwsza druga", 1),
                    _ => ("pierwsza druga", 0),
                };
                let p = &scene.social;
                assert_eq!(p.field.body, words, "{way:?} {at} {went}");
                assert_eq!(p.field.caret, words.len());
                assert_eq!(p.files.len(), files, "{way:?} {at} {went}");
                assert_eq!(p.later.at.is_some(), !went && way == Way::Planned);
                assert!(!scene.sending());
            }
        }
    }

    #[test]
    fn what_did_not_go_or_is_not_kept_stands_under_its_field() {
        let mut scene = chat();
        social(&mut scene);
        open(&mut scene, "a");
        scene.event(Event::Text("Hej".into()), 0);
        let (before, .., end) = scene.dm_probe();
        // How far a note lifts the row, and the messages with it.
        let lifted = |scene: &ChatScene| {
            let (row, .., bottom) = scene.dm_probe();
            assert_eq!(end - bottom, before.y - row.y);
            before.y - row.y
        };
        scene.event(Event::Key(Key::Enter), 0);
        assert!(scene.sending());
        scene.social_result(View::Error("offline"));
        assert_eq!(scene.dm_told(), web!("composer.sendFailed"));
        assert_eq!(scene.social.notice, "");
        assert_eq!(lifted(&scene) % 18, 6);
        // One for later says why.
        scene.social.later.at = Some(Timestamp::now() + std::time::Duration::from_secs(3600));
        scene.event(Event::Key(Key::Enter), 0);
        assert_eq!(scene.dm_told(), "");
        let full = stellarr_client::chat_ops::agenda::refused::LIMIT;
        scene.social_result(View::Error(full));
        assert_eq!(scene.dm_told(), web!("composer.schedule.refused.limit"));
        scene.social.later.at = None;
        // It goes with the next change, and what else is refused then is not
        // about the message.
        scene.event(Event::Text("!".into()), 0);
        assert_eq!((scene.dm_told(), lifted(&scene)), ("", 0));
        scene.social_result(View::Error("offline"));
        assert_eq!(scene.dm_told(), "");
        assert!(!scene.social.notice.is_empty());
        // Words this device cannot keep, also those put aside, until it can.
        scene.draft_saved(Spot::Direct("a"), false);
        assert_eq!(scene.dm_told(), web!("pwa.draftFailed"));
        assert!(lifted(&scene) > 0);
        open(&mut scene, "b");
        assert_eq!(scene.dm_told(), "");
        open(&mut scene, "a");
        assert_eq!(scene.dm_told(), web!("pwa.draftFailed"));
        scene.draft_saved(Spot::Direct("a"), true);
        assert_eq!((scene.dm_told(), lifted(&scene)), ("", 0));
    }

    #[test]
    fn an_encrypted_draft_waits_for_the_unlock_and_never_meets_the_code() {
        let mut scene = chat();
        social(&mut scene);
        scene.social_result(View::Conversation(three(), "dm".into(), page(false)));
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        scene.give_field_keys(true);
        scene.event(Event::Text("tajne".into()), 0);
        open(&mut scene, "a");
        assert!(scene.social.field.body.is_empty());
        // Back there, the conversation is locked and its field empty: the
        // card's field takes the code alone.
        scene.social_result(View::Conversation(three(), "dm".into(), page(false)));
        assert!(scene.social.field.body.is_empty());
        scene.social.security = Some(Security::Unlock);
        scene.event(Event::Text("KOD".into()), 0);
        assert_eq!(scene.social.field.body, "KOD");
        // A view arriving under the card never keeps the code as a draft.
        scene.social_result(View::List(three()));
        assert!(
            scene
                .social
                .parked
                .values()
                .all(|d| !d.field.body.contains("KOD"))
        );
        scene.social_result(View::Conversation(three(), "dm".into(), page(false)));
        assert!(scene.social.field.body.is_empty());
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        assert_eq!(scene.social.field.body, "tajne");
    }

    /// The words held for each conversation, sorted.
    fn held(scene: &ChatScene) -> Vec<(String, String)> {
        let mut all = vec![];
        scene.held_drafts(|spot, words| {
            let Spot::Direct(id) = spot else {
                panic!("{spot:?}")
            };
            all.push((id.to_owned(), words.text.to_owned()));
        });
        all.sort();
        all
    }
    fn pair(id: &str, text: &str) -> (String, String) {
        (id.into(), text.into())
    }

    #[test]
    fn protection_and_keys_changing_leave_every_draft_as_on_the_web() {
        let mut scene = chat();
        social(&mut scene);
        open(&mut scene, "a");
        scene.event(Event::Text("jawne".into()), 0);
        scene.social_result(View::Conversation(three(), "dm".into(), page(false)));
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        scene.give_field_keys(true);
        scene.event(Event::Text("tajne".into()), 0);
        let all = [pair("a", "jawne"), pair("dm", "tajne")];
        assert_eq!(held(&scene), all);
        // Locked again, the field is empty and the words wait for the unlock.
        scene.social_result(View::AccountChanged);
        assert!(scene.social.field.body.is_empty());
        assert_eq!(held(&scene), all);
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        assert_eq!(scene.social.field.body, "tajne");
        // Protection switched off: the words wait for the consent to go on
        // in the clear.
        let mut off = three().conversations[0].encryption.clone().unwrap();
        off.state = "off".into();
        off.current_epoch_id = None;
        scene.social_result(View::Changed("dm".into(), Some(off)));
        assert_eq!(held(&scene), all);
        // A conversation gone from the list keeps its draft for its return.
        let mut without = three();
        without.conversations.retain(|c| c.id != "dm");
        scene.social_result(View::Sync(without));
        assert!(scene.social.conversation.is_none() && scene.social.field.body.is_empty());
        assert_eq!(held(&scene), all);
    }

    #[test]
    fn codes_and_passwords_are_never_held_as_drafts() {
        for (security, typed) in [
            (Security::Unlock, "KOD"),
            (Security::History, "KOD"),
            (
                Security::Reset(Secret::new("N".into()), "t".into(), true),
                "haslo",
            ),
        ] {
            for end in 0..5 {
                let mut scene = chat();
                social(&mut scene);
                scene.social_result(View::Conversation(three(), "dm".into(), page(false)));
                scene.put_draft(Spot::Direct("dm"), &words("tajne"));
                scene.social.security = Some(match &security {
                    Security::Unlock => Security::Unlock,
                    Security::History => Security::History,
                    _ => Security::Reset(Secret::new("N".into()), "t".into(), true),
                });
                scene.event(Event::Text(typed.into()), 0);
                assert_eq!(scene.social.field.body, typed);
                let kept = [pair("dm", "tajne")];
                assert_eq!(held(&scene), kept);
                // A draft arriving from the disk leaves the code alone.
                scene.put_draft(Spot::Direct("dm"), &words("stare"));
                assert_eq!(scene.social.field.body, typed);
                match end {
                    0 => drop(scene.social_result(View::AccountChanged)),
                    1 => drop(scene.social_result(View::Changed("dm".into(), None))),
                    2 => drop(scene.social_result(View::Sync(State::default()))),
                    3 => drop(scene.social_result(View::List(three()))),
                    _ => scene.open_social(),
                }
                assert_eq!(held(&scene), kept, "{end}");
                assert!(!scene.social.field.body.contains(typed), "{end}");
                // Nor does another account's scene, or the next one, get it.
                let mut next = chat();
                next.adopt_direct_drafts(&mut scene);
                assert_eq!(held(&next), kept);
                assert!(next.social.field.body.is_empty());
            }
        }
    }

    #[test]
    fn a_recovery_code_typed_after_a_message_cannot_be_taken_back() {
        let mut scene = chat();
        social(&mut scene);
        open(&mut scene, "a");
        let typed = |s: &mut ChatScene, text: &str| s.event(Event::Text(text.into()), 0);
        typed(&mut scene, "raz");
        scene.event(Event::Key(Key::Undo), 0);
        assert_eq!(scene.social.field.body, "");
        scene.event(Event::Key(Key::Redo), 0);
        assert_eq!(scene.social.field.body, "raz");
        scene.social.security = Some(Security::Unlock);
        typed(&mut scene, "kod");
        scene.social.security = None;
        scene.event(Event::Key(Key::Undo), 0);
        assert_eq!(scene.social.field.body, "razkod");
    }

    #[test]
    fn a_message_confirmed_after_its_conversation_was_left_takes_its_draft() {
        use stellarr_client::chat_ops::agenda::clock;
        for (planned, away) in [(false, 0), (false, 1), (true, 0), (true, 1)] {
            let mut scene = chat();
            social(&mut scene);
            open(&mut scene, "a");
            scene.event(Event::Text("raz".into()), 0);
            if planned {
                let at = clock::Timestamp::now().as_millisecond() + 86_400_000;
                scene.social.later.at = clock::Timestamp::from_millisecond(at).ok();
            }
            scene.event(Event::Key(Key::Enter), 0);
            match (planned, scene.take_action()) {
                (false, Some(Action::Social(Op::Send { .. })))
                | (true, Some(Action::Social(Op::Plan(..)))) => {}
                (_, other) => panic!("{other:?}"),
            }
            assert_eq!(held(&scene), [pair("a", "raz")]);
            if away == 0 {
                open(&mut scene, "b");
            } else {
                scene.leave_direct();
                assert!(!scene.social.open);
            }
            scene.social_result(if planned {
                View::Queued("a".into())
            } else {
                let mut sent = page(true).messages.remove(0);
                sent.channel_id = "a".into();
                View::Sent(sent)
            });
            assert!(held(&scene).is_empty(), "{planned} {away}");
        }
    }

    /// A command being told its arguments stands in the draft's place, and
    /// the draft is the conversation's all the while.
    #[test]
    fn a_draft_under_a_command_stays_with_its_conversation() {
        use super::super::commands::tests::begin_schedule;
        crate::language::sign_in(crate::language::Locale::Pl);
        let mut scene = chat();
        social(&mut scene);
        open(&mut scene, "a");
        scene.event(Event::Text("do Leona".into()), 0);
        begin_schedule(&mut scene);
        assert_eq!(held(&scene), [pair("a", "do Leona")]);
        // The next conversation has neither, and the way back has the words.
        open(&mut scene, "b");
        scene.event(Event::Text("do Oli".into()), 0);
        assert!(!scene.commanding());
        assert_eq!(scene.social.field.body, "do Oli");
        open(&mut scene, "a");
        assert!(!scene.commanding());
        assert_eq!(scene.social.field.body, "do Leona");
        // Signed out meanwhile, the next scene of the account has them.
        begin_schedule(&mut scene);
        let mut next = chat();
        next.adopt_direct_drafts(&mut scene);
        assert_eq!(held(&next), [pair("a", "do Leona"), pair("b", "do Oli")]);
    }

    /// That a draft is code goes with it: to another conversation and back,
    /// and to the device and back. A draft without words is not kept.
    #[test]
    fn a_draft_stays_code_wherever_it_waits() {
        let mut scene = chat();
        social(&mut scene);
        open(&mut scene, "a");
        scene.enter_code("rust");
        let language = |scene: &ChatScene| {
            let field = &scene.social.field;
            let id = || field.code.language.map_or("", |language| language.id());
            scene.social.as_code().then(id)
        };
        let code = |scene: &ChatScene| {
            let mut all = vec![];
            scene.held_drafts(|_, words| all.push(words.code));
            all
        };
        assert!(code(&scene).is_empty());
        scene.event(Event::Text("fn a() {}".into()), 0);
        open(&mut scene, "b");
        assert_eq!(language(&scene), None);
        assert_eq!(code(&scene), [Some("rust")]);
        open(&mut scene, "a");
        assert_eq!(language(&scene), Some("rust"));
        assert_eq!(code(&scene), [Some("rust")]);
        let mut next = chat();
        let kept = Kept {
            code: Some("rust".into()),
            ..words("fn a() {}")
        };
        next.put_draft(Spot::Direct("a"), &kept);
        social(&mut next);
        open(&mut next, "a");
        assert_eq!(language(&next), Some("rust"));
        // A step's code is a code of another kind.
        next.social.security = Some(Security::Unlock);
        assert_eq!(language(&next), None);
    }

    #[test]
    fn a_kept_draft_never_replaces_what_is_written_now() {
        let mut scene = chat();
        social(&mut scene);
        open(&mut scene, "a");
        scene.event(Event::Text("nowe".into()), 0);
        scene.put_draft(Spot::Direct("a"), &words("stare"));
        scene.put_draft(Spot::Direct("b"), &words("do Oli"));
        assert_eq!(scene.social.field.body, "nowe");
        assert_eq!(held(&scene), [pair("a", "nowe"), pair("b", "do Oli")]);
        // An empty open field takes the words at once.
        open(&mut scene, "b");
        assert_eq!(scene.social.field.body, "do Oli");
        scene.event(Event::Text("!".into()), 0);
        assert_eq!(held(&scene)[1], pair("b", "do Oli!"));
    }

    /// The names of the files held for `id`.
    fn held_files(scene: &ChatScene, id: &str) -> Vec<String> {
        let mut names = vec![];
        scene.held_drafts(|spot, held| {
            if spot == Spot::Direct(id) {
                names = held.files.iter().map(|f| f.source.name()).collect()
            }
        });
        names
    }

    #[test]
    fn files_are_held_and_come_back_before_those_added_since() {
        let mut scene = chat();
        social(&mut scene);
        open(&mut scene, "a");
        scene.event(Event::Drop("nowy.png".into()), 0);
        let kept = file("stary.png");
        scene.put_draft(Spot::Direct("a"), &kept);
        scene.put_draft(Spot::Direct("a"), &kept);
        assert_eq!(scene.social.file_names(), ["stary.png", "nowy.png"]);
        scene.put_draft(Spot::Direct("b"), &file("dla-oli.png"));
        assert_eq!(held_files(&scene, "a"), ["stary.png", "nowy.png"]);
        open(&mut scene, "b");
        assert_eq!(scene.social.file_names(), ["dla-oli.png"]);
        assert_eq!(held_files(&scene, "a"), ["stary.png", "nowy.png"]);
        // The next scene of the account takes them over.
        let mut next = chat();
        next.adopt_direct_drafts(&mut scene);
        assert_eq!(held_files(&next, "a"), ["stary.png", "nowy.png"]);
        assert_eq!(held_files(&next, "b"), ["dla-oli.png"]);
    }

    #[test]
    fn a_code_card_takes_no_files_from_the_draft_under_it() {
        let mut scene = chat();
        social(&mut scene);
        scene.social_result(View::Conversation(three(), "dm".into(), page(false)));
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        scene.event(Event::Drop("plan.pdf".into()), 0);
        scene.social.security = Some(Security::Unlock);
        scene.event(Event::Text("KOD".into()), 0);
        assert_eq!(held_files(&scene, "dm"), ["plan.pdf"]);
        scene.social_result(View::Conversation(three(), "dm".into(), page(false)));
        assert_eq!(held_files(&scene, "dm"), ["plan.pdf"]);
        assert!(held(&scene).iter().all(|(_, text)| text.is_empty()));
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        assert_eq!(scene.social.file_names(), ["plan.pdf"]);
        assert!(scene.social.field.body.is_empty());
    }

    #[test]
    fn a_draft_waits_under_the_history_and_encryption_cards() {
        let press = |scene: &mut ChatScene, button: Button| {
            let mut all = scene.social_buttons().into_iter();
            let hit = all.find(|b| b.0 == button);
            click(scene, hit.expect("the button is on screen").1);
        };
        // The rows about encryption stand in the profile, open when wide.
        let wide = || {
            let mut scene = chat();
            scene.resize(1440, 900);
            social(&mut scene);
            scene
        };
        // The history's code takes the field: the draft and its file wait.
        for end in 0..3 {
            let mut scene = wide();
            // An older message under encryption offers it.
            scene.social_result(View::Conversation(three(), "a".into(), page(false)));
            scene.give_field_keys(true);
            scene.event(Event::Drop("mapa.png".into()), 0);
            scene.event(Event::Text("do Leona".into()), 0);
            press(&mut scene, Button::History);
            assert!(matches!(scene.social.security, Some(Security::History)));
            assert!(scene.social.field.body.is_empty());
            let code = ["ABCDEF12"; 8].join("-");
            scene.event(Event::Text(code), 0);
            assert_eq!(held(&scene), [pair("a", "do Leona")]);
            assert_eq!(held_files(&scene, "a"), ["mapa.png"]);
            match end {
                0 => press(&mut scene, Button::Back),
                1 => drop(scene.social_result(View::AccountChanged)),
                _ => {
                    press(&mut scene, Button::Submit);
                    scene.social_result(View::History("a".into(), page(false)));
                    assert!(scene.social.field.body.is_empty());
                    assert_eq!(held(&scene), [pair("a", "do Leona")]);
                    open(&mut scene, "a");
                }
            }
            assert_eq!(scene.social.field.body, "do Leona");
            assert_eq!(scene.social.file_names(), ["mapa.png"]);
        }
        // Encryption goes off with the draft in the field, which keeps it.
        let mut scene = wide();
        scene.social_result(View::Conversation(three(), "dm".into(), page(false)));
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        scene.give_field_keys(true);
        scene.event(Event::Text("szkic".into()), 0);
        press(&mut scene, Button::Disable);
        scene.answer_in_private(false);
        assert_eq!(scene.social.field.body, "szkic");
        press(&mut scene, Button::Disable);
        scene.answer_in_private(true);
        assert!(matches!(
            scene.take_action(),
            Some(Action::Social(Op::Disable(..)))
        ));
        scene.social_result(View::Changed("dm".into(), None));
        assert_eq!(held(&scene), [pair("dm", "szkic")]);
        // Neither card opens over a message on its way, so none comes back.
        for (id, button) in [("a", Button::History), ("dm", Button::Disable)] {
            let mut scene = wide();
            scene.social_result(View::Conversation(three(), id.into(), page(false)));
            scene.give_field_keys(true);
            if id == "dm" {
                scene.social_result(View::Unlocked("dm".into(), page(true)));
            }
            scene.event(Event::Text("raz".into()), 0);
            scene.event(Event::Key(Key::Enter), 0);
            assert!(scene.social.pending);
            press(&mut scene, button);
            assert!(scene.social.security.is_none() && scene.social.friends.ask.is_none());
            let mut sent = page(false).messages.remove(0);
            sent.channel_id = id.into();
            scene.social_result(View::Sent(sent));
            assert!(held(&scene).is_empty() && scene.social.field.body.is_empty());
        }
    }

    #[test]
    fn a_lost_channel_leaves_the_drafts_the_dialog_and_the_call() {
        use crate::chat_ops::sheet::{Pane, Scope};
        use std::sync::Arc;
        use stellarr_client::chat_ops::{
            Op, ResultView,
            admin::{Request, Room, order::Layout},
        };
        let layout = |rooms: &[(&str, &str)]| {
            Arc::new(Layout {
                rooms: rooms
                    .iter()
                    .map(|(id, kind)| Room {
                        id: (*id).into(),
                        kind: (*kind).into(),
                        name: (*id).into(),
                        section_id: None,
                        topic: String::new(),
                        user_limit: 0,
                    })
                    .collect(),
                sections: vec![],
            })
        };
        let ids = ["ogólny".to_owned(), "podróże".to_owned()];
        let mut scene = chat();
        scene.composer_permissions(vec!["administrator".into()]);
        scene.voice = Some(stellarr_client::voice::fixture());
        scene.navigation(
            layout(&[
                ("ogólny", "text"),
                ("podróże", "text"),
                ("Przy ognisku", "voice"),
            ]),
            &ids,
        );
        // A direct draft waits while the server side shows.
        social(&mut scene);
        open(&mut scene, "a");
        scene.event(Event::Text("do Leona".into()), 0);
        assert!(scene.leave_direct());
        // A draft in each room, a call and the server's settings.
        scene.rooms[0].draft.body = "w ogólnym".into();
        scene.rooms[1].draft.body = "w podróżach".into();
        scene.voice.as_mut().unwrap().current = Some(0);
        assert!(scene.open_server_settings(Pane::Overview));
        let read = Action::Chat(0, Op::Admin(Request::Sheet));
        let mut sent = vec![];
        while let Some(action) = scene.take_action() {
            sent.push(action);
        }
        assert!(sent.contains(&read));
        // Another admin deletes the open room.
        scene.navigation(
            layout(&[("podróże", "text"), ("Przy ognisku", "voice")]),
            &ids,
        );
        assert_eq!(scene.active, 1);
        assert_eq!(scene.take_action(), Some(Action::Select(1)));
        // The settings' read went through the lost room and is answered
        // there; the sheet reads again through the room shown now.
        scene.chat_result(0, ResultView::Error("Brak dostępu do kanału."));
        assert_eq!(
            scene.take_action(),
            Some(Action::Chat(1, Op::Admin(Request::Sheet)))
        );
        // The lost room's words wait for it to come back.
        assert_eq!(scene.rooms[0].draft.body, "w ogólnym");
        assert!(scene.rooms[0].messages.is_empty());
        assert_eq!(scene.rooms[1].draft.body, "w podróżach");
        assert_eq!(scene.voice.as_ref().unwrap().current, Some(0));
        assert!(matches!(
            scene.sheet_target(),
            Some((Scope::Server, Pane::Overview, ..))
        ));
        // The direct conversation comes back with its draft.
        scene.close_server_settings();
        social(&mut scene);
        open(&mut scene, "a");
        assert_eq!(scene.social.field.body, "do Leona");
    }
}
