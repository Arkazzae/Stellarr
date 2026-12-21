//! What each command is for. The draft is what the command found by the
//! time it runs, so a command that asks about the draft asks about that.
use super::commands::Base;
use super::registry::{What, language_named, read_time};
use super::*;

/// A bar in the words of a spoiler is escaped instead of closing it early.
/// One already escaped stays as it is, and an odd run of backslashes at the
/// end is made even, so it does not escape the closing bars.
fn escaped(words: &str) -> String {
    let mut text = String::with_capacity(words.len());
    let mut slashes = 0;
    for c in words.chars() {
        if c == '|' && slashes % 2 == 0 {
            text.push('\\');
        }
        slashes = if c == '\\' { slashes + 1 } else { 0 };
        text.push(c);
    }
    if slashes % 2 == 1 {
        text.push('\\');
    }
    text
}

/// Puts `words` at the caret as a spoiler, spaced from the words around it,
/// with the caret after it. With no words it leaves an empty pair with the
/// caret inside, as the formatting button does.
fn spoiler(draft: &mut Draft, words: &str) {
    if words.is_empty() {
        return draft.spoiler();
    }
    let (before, after) = draft.body.split_at(draft.caret);
    let apart = before.is_empty() || before.ends_with(char::is_whitespace);
    let lead = if apart { "" } else { " " };
    let trail = if after.starts_with(char::is_whitespace) {
        ""
    } else {
        " "
    };
    let words = escaped(words);
    draft.insert(&format!("{lead}||{words}||{trail}"));
}

impl ChatScene {
    /// Leaves the draft as the command found it, then does what the command
    /// is for. `given` holds what each argument was told, a person's id for
    /// a person.
    pub(super) fn run_command(&mut self, what: &What, given: &[String], base: Base) {
        self.write_draft(&base);
        self.enter_keys();
        let runs = self
            .command_offered(what, &base.text)
            .is_some_and(|entry| entry.blocked.is_none());
        if !runs {
            return;
        }
        let given = |i: usize| given.get(i).map_or("", |words| words.trim());
        match what {
            What::File => self.action = Some(Action::Browse),
            What::Poll => self.open_poll(given(0)),
            What::Event => self.compose_event(),
            What::Gif => self.find_gifs(given(0)),
            What::Voice => self.open_recorder(),
            What::Schedule => match read_time(given(0)) {
                Ok(at) => self.choose_later_time(at),
                Err(_) => self.open_later_when(),
            },
            What::Code => self.enter_code(language_named(given(0))),
            What::Spoiler => {
                let words = given(0);
                if self.panel.reading() {
                    let Some((room, root)) = self.panel.thread_place() else {
                        return;
                    };
                    spoiler(self.threads.draft_mut(room, root), words)
                } else {
                    spoiler(&mut self.rooms[self.active].draft, words)
                }
                self.refit();
            }
            What::Pinned => self.open_channel_panel(1),
            What::Status => self.reveal_account(),
            What::Kick => self.ask_removal(false, given(0), ""),
            What::Ban => self.ask_removal(true, given(0), given(1)),
            What::Bot(command) => {
                let count = command.options.len();
                let values: Vec<_> = (0..count).map(|i| given(i).to_owned()).collect();
                self.send_to_bot(command, &values);
            }
        }
    }
    /// The channel's field turns into the code editor. A thread's puts the
    /// draft in a block, in the language named or the one picked then.
    fn enter_code(&mut self, language: Option<usize>) {
        if self.panel.reading() {
            return match language {
                Some(language) => self.thread_code(language),
                None => self.thread_code_menu(),
            };
        }
        self.rooms[self.active].code = Some(language.unwrap_or(0));
        self.relayout();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spoiler_holds_every_word_it_was_given() {
        let put = |text: &str, words: &str| {
            let mut draft = Draft::kept(text);
            spoiler(&mut draft, words);
            draft.body
        };
        assert_eq!(put("", "a|b"), "||a\\|b|| ");
        // A bar already escaped stays, and the last backslash does not take
        // the closing bars with it.
        assert_eq!(put("mord", "a\\|b\\"), "mord ||a\\|b\\\\|| ");
        assert_eq!(put("", ""), "||||");
    }
}
