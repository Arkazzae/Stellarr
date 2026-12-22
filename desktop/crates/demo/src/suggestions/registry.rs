//! Every command the composer offers, in the order the list shows them, as
//! the web's `commandRegistry`. A command is a way into something the app
//! already does: it names it, says when it is there, and opens it.
use super::*;
use std::borrow::Cow;
use std::sync::Arc;

type Words = Cow<'static, str>;

#[derive(Clone)]
pub(super) enum What {
    File,
    Poll,
    Event,
    Gif,
    Voice,
    Schedule,
    Code,
    Spoiler,
    Pinned,
    Status,
    Kick,
    Ban,
    Bot(Arc<BotCommand>),
}
impl What {
    /// The client's own, in the list's order; the bots' come after them.
    pub const OWN: [Self; 12] = [
        Self::File,
        Self::Poll,
        Self::Event,
        Self::Gif,
        Self::Voice,
        Self::Schedule,
        Self::Code,
        Self::Spoiler,
        Self::Pinned,
        Self::Status,
        Self::Kick,
        Self::Ban,
    ];
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Group {
    Add,
    Message,
    Server,
    Bots,
}
impl Group {
    pub fn caption(self) -> &'static str {
        match self {
            Self::Add => web!("composer.commands.group.add"),
            Self::Message => web!("composer.commands.group.message"),
            Self::Server => web!("composer.commands.group.server"),
            Self::Bots => web!("composer.commands.group.bots"),
        }
    }
}

/// One thing a command is told. A person is picked from the list that "@"
/// opens; everything else is typed.
#[derive(Clone)]
pub(super) struct Argument {
    pub person: bool,
    pub optional: bool,
    pub label: Words,
    /// What goes in and where it ends up.
    pub hint: Words,
    /// As long as what receives it accepts, in UTF-16 units.
    pub most: usize,
}
impl Argument {
    /// What goes in, after a word that it may be left out.
    pub fn about(&self) -> String {
        let hint = &self.hint;
        if !self.optional {
            return hint.to_string();
        }
        tr_fmt!(
            "Opcjonalnie. {hint}",
            "Optional. {hint}",
            "Optional. {hint}"
        )
    }
}

#[derive(Clone)]
pub(super) struct Entry {
    pub what: What,
    pub group: Group,
    /// The name in the reader's language, without the slash.
    pub name: Words,
    /// The English name, which every language accepts.
    pub alias: Words,
    /// What the phone's sheet calls it.
    pub label: Words,
    /// The short line beside the name.
    pub summary: Words,
    /// What it does, for the hint.
    pub detail: Words,
    pub example: Option<&'static str>,
    pub place: Words,
    pub icon: &'static str,
    pub args: Vec<Argument>,
    /// Why it cannot run now. It stays listed, so the hint can say so.
    pub blocked: Option<&'static str>,
}

/// The longest a bot takes a text, in UTF-8 bytes.
const BOT_BYTES: usize = 512;
/// The largest whole number both ends keep exactly.
const SAFE: i64 = (1 << 53) - 1;

impl Entry {
    fn own(
        what: What,
        group: Group,
        alias: &'static str,
        icon: &'static str,
        [name, label, summary, detail, place]: [&'static str; 5],
    ) -> Self {
        Self {
            what,
            group,
            name: name.into(),
            alias: alias.into(),
            label: label.into(),
            summary: summary.into(),
            detail: detail.into(),
            example: None,
            place: place.into(),
            icon,
            args: Vec::new(),
            blocked: None,
        }
    }
    fn like(self, example: &'static str) -> Self {
        Self {
            example: Some(example),
            ..self
        }
    }
    fn takes(mut self, label: &'static str, hint: &'static str, most: usize) -> Self {
        self.args.push(Argument {
            person: false,
            optional: true,
            label: label.into(),
            hint: hint.into(),
            most,
        });
        self
    }
    fn whom(mut self, label: &'static str, hint: &'static str) -> Self {
        self.args.push(Argument {
            person: true,
            optional: false,
            label: label.into(),
            hint: hint.into(),
            most: usize::MAX,
        });
        self
    }
    /// The bot's words are its manifest's, which nothing translates.
    fn bot(command: &Arc<BotCommand>) -> Self {
        let args = command.options.iter().map(|option| Argument {
            person: false,
            optional: !option.required,
            label: option.name.clone().into(),
            hint: option.description.clone().into(),
            most: usize::MAX,
        });
        let description = Words::from(command.description.clone());
        Self {
            what: What::Bot(command.clone()),
            group: Group::Bots,
            name: command.name.clone().into(),
            alias: command.name.clone().into(),
            label: format!("/{}", command.name).into(),
            summary: description.clone(),
            detail: description,
            example: None,
            place: tr_fmt!(
                "Trafia do bota {}. To, co wpiszesz, dostaje jego operator.",
                "Sent to the bot {}. What you type goes to whoever runs it.",
                "Geht an den Bot {}. Was Sie eingeben, erhält sein Betreiber.",
                command.bot.name
            )
            .into(),
            icon: "bot",
            args: args.collect(),
            blocked: None,
        }
    }
    pub fn of(what: &What) -> Self {
        use Group::*;
        match what {
            What::File => Self::own(
                What::File,
                Add,
                "file",
                "paperclip",
                [
                    web!("composer.command.file.name"),
                    web!("composer.command.file.label"),
                    web!("composer.command.file.summary"),
                    web!("composer.command.file.detail"),
                    web!("composer.command.file.where"),
                ],
            ),
            What::Poll => Self::own(
                What::Poll,
                Add,
                "poll",
                "chart",
                [
                    web!("composer.command.poll.name"),
                    web!("composer.command.poll.label"),
                    web!("composer.command.poll.summary"),
                    web!("composer.command.poll.detail"),
                    web!("composer.command.poll.where"),
                ],
            )
            .like(web!("composer.command.poll.example"))
            .takes(
                web!("composer.command.poll.arg.question"),
                web!("composer.command.poll.arg.question.hint"),
                300,
            ),
            What::Event => Self::own(
                What::Event,
                Add,
                "event",
                "calendar",
                [
                    web!("composer.command.event.name"),
                    web!("composer.command.event.label"),
                    web!("composer.command.event.summary"),
                    web!("composer.command.event.detail"),
                    web!("composer.command.event.where"),
                ],
            ),
            What::Gif => Self::own(
                What::Gif,
                Add,
                "gif",
                "GIF",
                [
                    web!("composer.command.gif.name"),
                    web!("composer.command.gif.label"),
                    web!("composer.command.gif.summary"),
                    web!("composer.command.gif.detail"),
                    web!("composer.command.gif.where"),
                ],
            )
            .like(web!("composer.command.gif.example"))
            .takes(
                web!("composer.command.gif.arg.query"),
                web!("composer.command.gif.arg.query.hint"),
                50,
            ),
            What::Voice => Self::own(
                What::Voice,
                Add,
                "voice",
                "mic",
                [
                    web!("composer.command.voice.name"),
                    web!("composer.command.voice.label"),
                    web!("composer.command.voice.summary"),
                    web!("composer.command.voice.detail"),
                    web!("composer.command.voice.where"),
                ],
            ),
            What::Schedule => Self::own(
                What::Schedule,
                Message,
                "schedule",
                "clock",
                [
                    web!("composer.command.schedule.name"),
                    web!("composer.command.schedule.label"),
                    web!("composer.command.schedule.summary"),
                    web!("composer.command.schedule.detail"),
                    web!("composer.command.schedule.where"),
                ],
            )
            .like(web!("composer.command.schedule.example"))
            .takes(
                web!("composer.command.schedule.arg.when"),
                web!("composer.command.schedule.arg.when.hint"),
                usize::MAX,
            ),
            What::Code => Self::own(
                What::Code,
                Message,
                "code",
                "code",
                [
                    web!("composer.command.code.name"),
                    web!("composer.command.code.label"),
                    web!("composer.command.code.summary"),
                    web!("composer.command.code.detail"),
                    web!("composer.command.code.where"),
                ],
            )
            .like(web!("composer.command.code.example"))
            .takes(
                web!("composer.command.code.arg.language"),
                web!("composer.command.code.arg.language.hint"),
                usize::MAX,
            ),
            What::Spoiler => Self::own(
                What::Spoiler,
                Message,
                "spoiler",
                "spoiler",
                [
                    web!("composer.command.spoiler.name"),
                    web!("composer.command.spoiler.label"),
                    web!("composer.command.spoiler.summary"),
                    web!("composer.command.spoiler.detail"),
                    web!("composer.command.spoiler.where"),
                ],
            )
            .like(web!("composer.command.spoiler.example"))
            .takes(
                web!("composer.command.spoiler.arg.text"),
                web!("composer.command.spoiler.arg.text.hint"),
                usize::MAX,
            ),
            What::Pinned => Self::own(
                What::Pinned,
                Server,
                "pinned",
                "pin",
                [
                    web!("composer.command.pinned.name"),
                    web!("composer.command.pinned.label"),
                    web!("composer.command.pinned.summary"),
                    web!("composer.command.pinned.detail"),
                    web!("composer.command.pinned.where"),
                ],
            ),
            What::Status => Self::own(
                What::Status,
                Server,
                "status",
                "moon",
                [
                    web!("composer.command.status.name"),
                    web!("composer.command.status.label"),
                    web!("composer.command.status.summary"),
                    web!("composer.command.status.detail"),
                    web!("composer.command.status.where"),
                ],
            ),
            What::Kick => Self::own(
                What::Kick,
                Server,
                "kick",
                "signout",
                [
                    web!("composer.command.kick.name"),
                    web!("composer.command.kick.label"),
                    web!("composer.command.kick.summary"),
                    web!("composer.command.kick.detail"),
                    web!("composer.command.kick.where"),
                ],
            )
            .like(web!("composer.command.kick.example"))
            .whom(
                web!("composer.command.kick.arg.person"),
                web!("composer.command.kick.arg.person.hint"),
            ),
            What::Ban => Self::own(
                What::Ban,
                Server,
                "ban",
                "ban",
                [
                    web!("composer.command.ban.name"),
                    web!("composer.command.ban.label"),
                    web!("composer.command.ban.summary"),
                    web!("composer.command.ban.detail"),
                    web!("composer.command.ban.where"),
                ],
            )
            .like(web!("composer.command.ban.example"))
            .whom(
                web!("composer.command.ban.arg.person"),
                web!("composer.command.ban.arg.person.hint"),
            )
            .takes(
                web!("composer.command.ban.arg.reason"),
                web!("composer.command.ban.arg.reason.hint"),
                200,
            ),
            What::Bot(command) => Self::bot(command),
        }
    }
    /// The bot a command belongs to, as its row and its sheet name it.
    pub fn owner(&self) -> Option<String> {
        let What::Bot(command) = &self.what else {
            return None;
        };
        let bot = &command.bot;
        Some(if bot.slug.is_empty() {
            bot.name.clone()
        } else {
            format!("{} · {}", bot.name, bot.slug)
        })
    }
    /// Why what was typed for the `i`th argument cannot be used. The command
    /// does not run while there is a reason.
    pub fn problem(&self, i: usize, typed: &str) -> Option<&'static str> {
        let typed = typed.trim();
        if typed.is_empty() {
            return None;
        }
        match &self.what {
            What::Schedule => read_time(typed).err(),
            What::Bot(command) => match command.options.get(i)?.kind.as_str() {
                "integer" => {
                    let digits = typed.strip_prefix('-').unwrap_or(typed);
                    let whole = digits.bytes().all(|b| b.is_ascii_digit());
                    let number = typed.parse::<i64>().ok().filter(|_| whole);
                    let safe = number.is_some_and(|n| (-SAFE..=SAFE).contains(&n));
                    (!safe).then(|| web!("composer.command.bot.problem.integer"))
                }
                "boolean" => (!matches!(typed, "true" | "false"))
                    .then(|| web!("composer.command.bot.problem.boolean")),
                _ => (typed.len() > BOT_BYTES).then(|| web!("composer.command.bot.problem.long")),
            },
            _ => None,
        }
    }
}

/// The send time typed after /zaplanuj, or why it is not one.
pub(super) fn read_time(typed: &str) -> Result<Timestamp, &'static str> {
    use clock::Problem;
    use when::Refused;
    let now = Timestamp::now();
    when::parse(typed, now, &clock::zone(), language::current()).map_err(|why| match why {
        Refused::Unknown => web!("composer.schedule.parse.unknown"),
        Refused::Time(Problem::Past | Problem::TooSoon) => web!("composer.schedule.passed"),
        Refused::Time(Problem::TooFar) => web!("composer.schedule.tooFar"),
    })
}

/// The language a person named among those the field knows, by its name or
/// by what it is commonly called.
pub(super) fn language_named(name: &str) -> Option<usize> {
    let name = name.trim().to_lowercase();
    let id = match name.as_str() {
        "" => return None,
        "typescript" | "tsx" => "ts",
        "javascript" | "jsx" | "node" | "mjs" | "cjs" => "js",
        "py" => "python",
        "jsonc" => "json",
        "xml" | "svg" | "vue" | "svelte" => "html",
        "scss" | "sass" => "css",
        "sh" | "shell" | "zsh" | "fish" | "console" => "bash",
        "golang" => "go",
        "c++" | "cc" | "cplusplus" => "cpp",
        "cs" | "c#" | "dotnet" => "csharp",
        "rs" => "rust",
        "kt" => "kotlin",
        "rb" => "ruby",
        "yml" => "yaml",
        other => other,
    };
    code::LANGUAGES.iter().position(|l| *l == id)
}

impl ChatScene {
    /// The command as the open field offers it over a draft of `base`, or
    /// nothing where what it opens is missing or not allowed.
    pub(super) fn command_offered(&self, what: &What, base: &str) -> Option<Entry> {
        let p = &self.suggestions;
        let place = match p.desk.as_ref()? {
            Desk::Room(place) => place,
            Desk::Talk(_) => return self.command_in_talk(what),
        };
        let thread = self.panel.reading();
        let ready = !thread || self.panel.reply_target().is_some();
        let mut blocked = None;
        let shown = match what {
            What::File => {
                if self.chips.list(place.clone()).len() >= MAX_ATTACHMENTS {
                    blocked = Some(web!("composer.attachmentLimit"));
                }
                p.allowed("attachFiles")
            }
            What::Event => p.allowed("createEvents"),
            What::Gif => self.gif_offered(),
            // Judged on the draft the command leaves: the "/voice" being
            // typed is not a message that would have to go first.
            What::Voice => {
                let live = self.live.as_ref();
                let alone = base.trim().is_empty()
                    && !self.chips.any(place.clone())
                    && (thread || self.room().mode.is_none());
                if live.is_some_and(|l| l.pending[self.active].is_some()) {
                    blocked = Some(web!("composer.sending"));
                } else if !alone {
                    blocked = Some(web!("composer.voiceMustBeSeparate"));
                }
                self.voice.as_ref().is_some_and(|v| v.current.is_none())
            }
            What::Schedule => self.later_place().is_some(),
            What::Kick => p.allowed("moderateMembers"),
            What::Ban => p.allowed("manageBans"),
            What::Bot(_) => !thread,
            What::Poll | What::Code | What::Spoiler | What::Pinned | What::Status => true,
        };
        (shown && ready).then(|| Entry {
            blocked,
            ..Entry::of(what)
        })
    }
    /// What a private conversation has of them: the ways to add to its
    /// message, and to write in it.
    fn command_in_talk(&self, what: &What) -> Option<Entry> {
        let blocked = match what {
            What::File => self.talk_files()?.err(),
            What::Schedule => {
                self.dm_schedule_place()?;
                None
            }
            What::Code | What::Spoiler => None,
            _ => return None,
        };
        Some(Entry {
            blocked,
            ..Entry::of(what)
        })
    }
    /// Every command of the open field, over a draft of `base`.
    pub(super) fn all_offered(&self, base: &str) -> Vec<Entry> {
        let bots = self.suggestions.bots.iter().cloned().map(What::Bot);
        let own = What::OWN.into_iter();
        own.chain(bots)
            .filter_map(|what| self.command_offered(&what, base))
            .collect()
    }
}
