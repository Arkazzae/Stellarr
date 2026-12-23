//! Messages in the reader's language, after the web's `useTranslatedContent`
//! and `TranslatedTextAttachment.tsx`. The worker translates on this computer
//! what is asked of it here: the rows on the view and a few around it. What
//! comes back stays in memory and goes with the session; that of a private
//! conversation goes when it is left or locked.
use super::*;
use std::borrow::Borrow;
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use stellarr_client::social::Secret;
use stellarr_client::translation::{Ask, Asks, Choice, Model, Update, Wish, guess};
#[cfg(test)]
pub(crate) mod tests;

/// How many translations are kept, of channels and of the open conversation.
const KEPT: usize = 1_000;
/// Rows over and under the view that are translated ahead.
const AHEAD: usize = 8;

/// What stands under the words of a message.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Line {
    /// Nothing: translation is off, or there is nothing to translate.
    #[default]
    Nothing,
    /// It can be translated.
    Offered,
    Waiting,
    Failed,
    /// The words over it are the translation.
    Shown,
    /// They are the author's again, as the reader asked.
    Original,
}

/// What the reader pressed under a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turn {
    Translate,
    Original,
}

/// What became of a text.
enum Made {
    Into(Arc<Secret>),
    /// It was in the language already, or has nothing to translate.
    Same,
    Failed,
}

/// A text by its words, whoever holds them.
#[derive(Clone)]
struct Text(Arc<Secret>);
impl Text {
    fn new(words: &str) -> Self {
        Self(Arc::new(Secret::new(words.into())))
    }
}
impl Borrow<str> for Text {
    fn borrow(&self) -> &str {
        self.0.reveal()
    }
}
impl PartialEq for Text {
    fn eq(&self, other: &Self) -> bool {
        self.0.reveal() == other.0.reveal()
    }
}
impl Eq for Text {}
impl Hash for Text {
    fn hash<H: Hasher>(&self, to: &mut H) {
        self.0.reveal().hash(to)
    }
}

/// What is known of the texts of one place.
#[derive(Default)]
struct Memory {
    made: HashMap<Text, Made>,
    /// The texts in `made`, the longest known first.
    order: VecDeque<Text>,
    /// By the message.
    turned: HashMap<String, Turn>,
}
impl Memory {
    fn keep(&mut self, text: Text, made: Made) {
        if self.made.insert(text.clone(), made).is_none() {
            self.order.push_back(text);
        }
        while self.order.len() > KEPT
            && let Some(oldest) = self.order.pop_front()
        {
            self.made.remove(&oldest);
        }
    }
    /// Forgets what became of these, so that they are asked anew.
    fn forget(&mut self, which: impl Fn(&str, &Made) -> bool) -> bool {
        let before = self.made.len();
        self.made.retain(|text, made| !which(text.0.reveal(), made));
        let made = &self.made;
        self.order.retain(|text| made.contains_key(text));
        self.made.len() < before
    }
}

/// A text the worker was asked for.
struct Asked {
    ask: Ask,
    text: Text,
    private: bool,
}

#[derive(Default)]
pub(crate) struct Translations {
    asks: Option<Asks>,
    /// What holds now, and what the account has.
    choice: Choice,
    saved: Choice,
    /// The last one on its way to the account.
    saving: Option<Choice>,
    /// Whether messages are translated without being asked for.
    automatic: bool,
    model: Model,
    /// The worker was asked for the model and has not said how that goes.
    fetching: bool,
    wish: Wish,
    asked: Vec<Asked>,
    /// Of the channels, and of the open conversation.
    memory: [Memory; 2],
}

/// Whether a text has two letters in a row once its links are out: numbers
/// and emoji alone are left as they are.
fn worded(text: &str) -> bool {
    text.split_whitespace().any(|piece| {
        let link = ["https://", "http://"].into_iter();
        let link = link.filter_map(|start| piece.find(start)).min();
        let letters = piece[..link.unwrap_or(piece.len())].chars();
        let mut before = false;
        letters
            .map(char::is_alphabetic)
            .any(|now| std::mem::replace(&mut before, now) && now)
    })
}

impl Translations {
    pub(crate) fn choice(&self) -> Choice {
        self.choice
    }
    pub(crate) fn automatic(&self) -> bool {
        self.automatic
    }
    pub(crate) fn model(&self) -> Model {
        self.model
    }
    fn memory(&self, row: &Row) -> &Memory {
        &self.memory[usize::from(row.private().is_some())]
    }
    /// Whether a part of a message is to be translated: none when there is
    /// nothing to translate in it, false when the reader may ask for it. By
    /// itself only a text that surely is in the other language is: the models
    /// know no third one.
    fn wanted(&self, turn: Option<Turn>, text: &str) -> Option<bool> {
        if !worded(text) {
            return None;
        }
        let language = guess(text);
        let asked = turn.is_some() || self.automatic && language.is_some();
        (language != Some(self.choice.into)).then_some(asked)
    }
    fn turn(&self, row: &Row) -> Option<Turn> {
        self.memory(row).turned.get(row.told_by()?).copied()
    }
    /// What stands under the words of `row`, which are the author's now.
    pub(crate) fn line(&self, row: &Row) -> Line {
        let cheers = || row.rich.as_ref().is_some_and(|rich| rich.cheer());
        if !self.choice.on
            || row.told_by().is_none()
            || row.system()
            || row.notice().is_some()
            || cheers()
        {
            return Line::Nothing;
        }
        let (turn, made) = (self.turn(row), &self.memory(row).made);
        let mut line = Line::Nothing;
        let (mut failed, mut waiting) = (false, false);
        for text in row.prose() {
            let found = match self.wanted(turn, text) {
                None => continue,
                Some(false) => Line::Offered,
                Some(true) => match made.get(text) {
                    Some(Made::Into(_)) => Line::Shown,
                    Some(Made::Same) => continue,
                    Some(Made::Failed) => {
                        failed = true;
                        continue;
                    }
                    None => {
                        waiting = true;
                        continue;
                    }
                },
            };
            if line != Line::Shown {
                line = found;
            }
        }
        match turn {
            _ if !failed && !waiting && line == Line::Nothing => line,
            Some(Turn::Original) => Line::Original,
            _ if failed => self.unfit(row),
            _ if waiting => Line::Waiting,
            _ => line,
        }
    }
    /// The words of `row` with the translations in their places. The blocks
    /// of code stay.
    pub(crate) fn words(&self, row: &Row) -> String {
        let (turn, made) = (self.turn(row), &self.memory(row).made);
        let mut words = row.body.clone();
        for range in inline::prose(&row.body).into_iter().rev() {
            let text = &row.body[range.clone()];
            if self.wanted(turn, text) == Some(true)
                && let Some(Made::Into(text)) = made.get(text)
            {
                words.replace_range(range, text.reveal());
            }
        }
        words
    }
    /// What stands under `row` when there is no translation to show: that it
    /// failed is told only where it was asked for.
    pub(crate) fn unfit(&self, row: &Row) -> Line {
        match self.turn(row) {
            Some(_) => Line::Failed,
            None => Line::Offered,
        }
    }

    /// Gives the worker the wish as it is now.
    fn send(&mut self) {
        self.wish.into = self.choice.on.then_some(self.choice.into);
        self.wish.texts = self.asked.iter().map(|asked| asked.ask.clone()).collect();
        if let Some(asks) = &self.asks {
            asks.set(self.wish.clone());
        }
    }
    fn fetch(&mut self) {
        self.fetching = true;
        self.wish.fetch();
    }
    /// Asks for what of `wanted` has no answer yet, in that order, and for
    /// nothing else.
    fn want(&mut self, wanted: &[(&str, bool)]) {
        let mut before = std::mem::take(&mut self.asked);
        let was: Vec<_> = before.iter().map(|asked| asked.ask.id).collect();
        for &(words, private) in wanted {
            let is = |asked: &Asked| asked.private == private && asked.text.0.reveal() == words;
            if self.memory[usize::from(private)].made.contains_key(words)
                || self.asked.iter().any(is)
            {
                continue;
            }
            let asked = match before.iter().position(is) {
                Some(at) => before.swap_remove(at),
                None => {
                    let text = Text::new(words);
                    let ask = Ask::new(text.0.clone());
                    Asked { ask, text, private }
                }
            };
            self.asked.push(asked);
        }
        if !self.asked.iter().map(|asked| asked.ask.id).eq(was) {
            self.send();
        }
    }
    /// Takes another choice, and says whether it is one.
    fn adopt(&mut self, choice: Choice, automatic: bool) -> bool {
        let automatic = automatic && choice.on;
        if (self.choice, self.automatic) == (choice, automatic) {
            return false;
        }
        if self.choice != choice {
            self.memory = Default::default();
            self.asked.clear();
            self.model = Model::Checking;
        }
        (self.choice, self.automatic) = (choice, automatic);
        self.send();
        true
    }
}

impl Row {
    /// What the message goes by; a made-up row has none.
    fn told_by(&self) -> Option<&str> {
        match self.private() {
            Some(private) => Some(private.id().text()),
            None => self.remote.as_ref().map(|m| m.id.as_str()),
        }
    }
    /// The parts of the message that are words and no code.
    fn prose(&self) -> impl Iterator<Item = &str> {
        let parts = inline::prose(&self.body).into_iter();
        parts.map(|range| &self.body[range])
    }
}

impl ChatScene {
    /// Takes what the worker says of the translation of messages.
    pub fn translation_update(&mut self, update: Update) {
        let t = &mut self.translations;
        match update {
            Update::Asks(asks) => {
                t.asks = Some(asks);
                t.send();
            }
            Update::Account(choice, automatic) => {
                t.saved = choice;
                // A choice made meanwhile is the newer one.
                if t.saving.is_none() && t.adopt(choice, automatic) {
                    self.read_words_again(None, |_| true);
                }
            }
            Update::Saved(choice, true) => {
                t.saved = choice;
                t.saving = t.saving.filter(|last| *last != choice);
            }
            Update::Saved(choice, false) => {
                if t.saving != Some(choice) {
                    return;
                }
                t.saving = None;
                if t.adopt(t.saved, false) {
                    self.read_words_again(None, |_| true);
                }
                self.notice(tr!(
                    "Nie zapisano ustawień tłumaczenia.",
                    "The translation settings were not saved.",
                    "Die Übersetzungseinstellungen wurden nicht gespeichert."
                ));
            }
            Update::Model(model) => {
                t.fetching = false;
                t.model = model;
                // What failed for want of the model can be done now.
                if model == Model::Ready {
                    let failed = |_: &str, made: &Made| matches!(made, Made::Failed);
                    let again = t.memory.iter_mut().map(|m| m.forget(failed));
                    if again.fold(false, |any, one| any | one) {
                        self.read_words_again(None, |row| {
                            matches!(row.line, Line::Offered | Line::Failed)
                        });
                    }
                }
            }
            Update::Done(id, made) => self.text_translated(id, made),
        }
        self.refresh();
    }
    fn text_translated(&mut self, id: u64, made: Option<Secret>) {
        let t = &mut self.translations;
        // Nobody waits for one whose conversation was left meanwhile.
        let Some(at) = t.asked.iter().position(|asked| asked.ask.id == id) else {
            return;
        };
        let Asked { text, private, .. } = t.asked.remove(at);
        let made = match made {
            Some(made) if made == *text.0 => Made::Same,
            Some(made) => Made::Into(Arc::new(made)),
            None => Made::Failed,
        };
        t.memory[usize::from(private)].keep(text.clone(), made);
        t.send();
        let words = text.0.reveal();
        self.read_words_again(None, |row| {
            row.line == Line::Waiting && row.body.contains(words)
        });
    }

    /// Goes on with what `old`, the same person's scene, knew of the
    /// messages of channels.
    pub fn adopt_translations(&mut self, old: &mut Self) {
        self.translations = std::mem::take(&mut old.translations);
        self.forget_private_translations();
    }

    /// The person turns translation on or off, or takes another language.
    pub(crate) fn choose_translation(&mut self, choice: Choice) {
        let t = &mut self.translations;
        // Another language needs a model of its own, so messages are not
        // translated by themselves until that is turned on again.
        if !t.adopt(choice, t.automatic && t.choice.into == choice.into) {
            return;
        }
        t.saving = Some(choice);
        // Turning it on is what asks for the model.
        if choice.on {
            t.fetch();
            t.send();
        }
        self.action = Some(Action::Translation(choice, self.translations.automatic));
        self.read_words_again(None, |_| true);
        self.refresh();
    }
    /// The person has messages translated by themselves, or not.
    pub(crate) fn translate_by_itself(&mut self, on: bool) {
        let t = &mut self.translations;
        if t.adopt(t.choice, on) {
            self.action = Some(Action::TranslateByItself(t.automatic, t.choice.into));
            self.read_words_again(None, |_| true);
            self.refresh();
        }
    }
    /// Asks for the model once more.
    pub(crate) fn fetch_translation_model(&mut self) {
        self.translations.fetch();
        self.translations.send();
    }
    /// Presses the button under the words of row `i`.
    pub(crate) fn turn_translation(&mut self, list: crate::select::List, i: usize) {
        let Some(row) = self.listed_row(list, i) else {
            return;
        };
        let (line, private) = (row.line, row.private().is_some());
        let Some(id) = row.told_by().map(str::to_owned) else {
            return;
        };
        let words = Text::new(&row.body);
        let t = &mut self.translations;
        let memory = &mut t.memory[usize::from(private)];
        let turn = match line {
            Line::Nothing | Line::Waiting => return,
            Line::Shown => Turn::Original,
            Line::Original => Turn::Translate,
            Line::Offered | Line::Failed => {
                // One that came back without its spoilers is no use either.
                memory.forget(|text, _| words.0.reveal().contains(text));
                if matches!(t.model, Model::Failed | Model::Unavailable) {
                    t.fetch();
                    t.send();
                }
                Turn::Translate
            }
        };
        t.memory[usize::from(private)]
            .turned
            .insert(id.clone(), turn);
        self.read_words_again(None, |row| row.told_by() == Some(id.as_str()));
        self.refresh();
    }
    /// Names the texts on the view that wait for their translation, the
    /// newest first, and those a few rows around it.
    pub(crate) fn tick_translations(&mut self) {
        let t = &mut self.translations;
        if !t.choice.on || t.asks.is_none() {
            return;
        }
        // The page that shows how the model is asks for it, as on the web.
        if matches!(t.model, Model::Missing(_)) && !t.fetching && self.appearance.on_language() {
            t.fetch();
            t.send();
        }
        let private = self.social.open;
        let shown = if private {
            self.social.talk_rows()
        } else {
            let room = self.rooms.get(self.active);
            room.map(|room| (room.messages.as_slice(), &room.timeline))
        };
        let mut wanted: Vec<(&str, bool)> = vec![];
        if let Some((rows, timeline)) = shown {
            let view = timeline.visible();
            let view = view.start.min(rows.len())..view.end.min(rows.len());
            let over = view.start.saturating_sub(AHEAD)..view.start;
            let under = view.end..(view.end + AHEAD).min(rows.len());
            let near = view.rev().chain(under).chain(over.rev());
            let near = near.map(|i| &rows[i]);
            let beside = (!private).then(|| self.panel.visible_thread_rows());
            let t = &self.translations;
            // Each frame comes here, and only for a new text is its language
            // told.
            let asked = |text: &str| {
                let mut asked = t.asked.iter();
                asked.any(|asked| asked.private == private && asked.text.0.reveal() == text)
            };
            for row in near.chain(beside.into_iter().flatten()) {
                if row.line == Line::Waiting {
                    let turn = t.turn(row);
                    let parts = row.prose();
                    let parts =
                        parts.filter(|text| asked(text) || t.wanted(turn, text) == Some(true));
                    wanted.extend(parts.map(|text| (text, private)));
                }
            }
        }
        self.translations.want(&wanted);
    }
    /// Lets go of what the open conversation said, and of what is under way
    /// for it.
    pub(crate) fn forget_private_translations(&mut self) {
        let t = &mut self.translations;
        t.memory[1] = Memory::default();
        let asked = t.asked.len();
        t.asked.retain(|asked| !asked.private);
        if t.asked.len() < asked {
            t.send();
        }
    }
}
