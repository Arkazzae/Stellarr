//! Creating a server, as the web's dialog: its name, its first channels and
//! who may join, in three short steps that can each create the server at
//! once. A preview beside the form shows the server where it will live: the
//! rail while it is named and given channels, the card a link opens once it
//! is about who can join. After the server is made the app switches to it
//! and the dialog comes back on it with a link to invite people.
use super::*;
use stellarr_client::chat_ops::servers::{NewServer, Request as Servers, View as Directory};

/// The form's fields, the pane's own drafts from `LOOSE` up.
pub(super) const NAME: usize = LOOSE;
pub(super) const ABOUT: usize = LOOSE + 1;
pub(super) const TEXT: usize = LOOSE + 2;
pub(super) const VOICE: usize = LOOSE + 3;

/// Which button started the creation, so that one says it is working.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum By {
    Now,
    Create,
}
/// The new server's link on the last screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Link {
    Making,
    Ready(String),
    Failed,
}
pub(super) struct Making {
    pub step: u8,
    pub voice: bool,
    pub public: bool,
    pub mentions: bool,
    pub sound: bool,
    pub by: Option<By>,
    /// Why the server was refused, said under its name.
    pub refused: Option<&'static str>,
    /// The server made, once the app runs on it: its name and description.
    pub made: Option<(String, String)>,
    pub link: Link,
    pub copied: bool,
}
impl Default for Making {
    fn default() -> Self {
        Self {
            step: 1,
            voice: true,
            public: false,
            mentions: true,
            sound: true,
            by: None,
            refused: None,
            made: None,
            link: Link::Making,
            copied: false,
        }
    }
}
/// The dialog's ways forward: "create now", the main button, and whether the
/// two can be used.
pub(super) struct Footer {
    pub now: Option<&'static str>,
    pub next: &'static str,
    pub ready: bool,
}

fn draft(body: &str) -> Draft {
    Draft::kept(body)
}

impl ChatScene {
    /// The create dialog on its first step.
    pub(crate) fn open_new_server(&mut self) {
        if self.open_dialog(Scope::NewServer) {
            self.sheet.loose = vec![
                Draft::default(),
                Draft::default(),
                draft(web!("shell.starterTextChannelName")),
                draft(web!("shell.starterVoiceChannelName")),
            ];
            self.sheet.focus = Some(Hit::Field(NAME));
        }
    }
    /// The dialog again on the server just made, with its invite screen:
    /// the app calls this once it runs on that server. The link is asked
    /// for there, so it is the new server's.
    pub fn open_created_server(&mut self, name: String, description: String) {
        if self.open_dialog(Scope::NewServer) {
            self.sheet.making.made = Some((name, description));
            // The button that led here is gone, and the focus with it.
            self.sheet.focus = None;
            self.sheet_send(Wait::Mint, Op::Moderate(Task::CreateInvite));
            self.flush_sheet();
        }
    }
    /// The server the dialog made and the switch to it, for the app to
    /// reopen the dialog once it lands there.
    pub fn take_created_after_switch(&mut self) -> Option<(usize, String, String)> {
        self.sheet.created.take()
    }
    pub(super) fn field_text(&self, i: usize) -> &str {
        self.sheet.field(i).map_or("", |d| d.body.as_str())
    }
    pub(super) fn creating(&self) -> bool {
        self.sheet.waiting(Wait::Create)
    }
    pub(super) fn slugs(&self) -> (String, String) {
        (
            scope::slug(self.field_text(TEXT)),
            scope::slug(self.field_text(VOICE)),
        )
    }
    /// The two starter channels may not share a name: the server refuses it.
    pub(super) fn clash(&self) -> bool {
        let (text, voice) = self.slugs();
        self.sheet.making.voice && !text.is_empty() && text == voice
    }
    fn channels_ready(&self) -> bool {
        let (text, voice) = self.slugs();
        !text.is_empty() && (!self.sheet.making.voice || !voice.is_empty()) && !self.clash()
    }
    fn can_move_on(&self) -> bool {
        !self.field_text(NAME).trim().is_empty()
            && (self.sheet.making.step == 1 || self.channels_ready())
    }
    /// The step line: how many bars are lit, where the flow stands and the
    /// step's name.
    pub(super) fn making_steps(&self) -> (usize, String, &'static str) {
        let m = &self.sheet.making;
        if m.made.is_some() {
            return (3, web!("common.done").into(), web!("auth.setup.stepInvite"));
        }
        let step = m.step;
        let label = tr_fmt!(
            "Krok {step} z 3",
            "Step {step} of 3",
            "Schritt {step} von 3"
        );
        let name = [
            web!("shell.createServerStepServer"),
            web!("shell.createServerStepChannels"),
            web!("shell.createServerStepAccess"),
        ][usize::from(step.clamp(1, 3)) - 1];
        (usize::from(step), label, name)
    }
    pub(super) fn making_footer(&self) -> Footer {
        let m = &self.sheet.making;
        if m.made.is_some() {
            return Footer {
                now: None,
                next: web!("common.done"),
                ready: true,
            };
        }
        let busy = self.creating();
        let working = |by| busy && m.by == Some(by);
        let ready = !busy && self.can_move_on();
        if m.step == 3 {
            return Footer {
                now: None,
                next: if working(By::Create) {
                    web!("shell.creatingServer")
                } else {
                    web!("shell.createServer")
                },
                ready,
            };
        }
        Footer {
            now: Some(if working(By::Now) {
                web!("shell.creatingServer")
            } else {
                web!("shell.createServerNow")
            }),
            next: web!("shell.createServerNext"),
            ready,
        }
    }
    /// A channel name's note: what it will be called, or the rule.
    pub(super) fn will_create(slug: &str, mark: &str) -> String {
        if slug.is_empty() {
            return web!("channel.lowercaseAndHyphens").into();
        }
        let name = format!("{mark}{slug}");
        tr_fmt!(
            "Powstanie {name}",
            "Will create {name}",
            "{name} wird erstellt"
        )
    }
    pub(super) fn making_acts(&mut self, act: Act) {
        if self.creating() {
            return;
        }
        let m = &mut self.sheet.making;
        match act {
            Act::StarterVoice => m.voice = !m.voice,
            Act::Access(public) => m.public = public,
            Act::Mentions(on) => m.mentions = on,
            Act::JoinSound => m.sound = !m.sound,
            Act::Copy(text) if matches!(m.link, Link::Ready(_)) => {
                m.copied = true;
                self.action = Some(Action::Copy(text));
            }
            Act::ImportDiscord => {
                self.close_server_settings();
                self.open_discord_import();
            }
            _ => {}
        }
    }
    /// The main button, or Enter in a one-line field: on to the next step,
    /// the server on the last one, and closing once it is made.
    pub(super) fn making_submit(&mut self) {
        let m = &self.sheet.making;
        if m.made.is_some() {
            return self.close_server_settings();
        }
        if self.creating() || !self.can_move_on() {
            return;
        }
        if m.step == 3 {
            return self.create_server(By::Create);
        }
        self.sheet.making.step += 1;
        self.sheet.scroll = 0;
        self.making_focus();
    }
    /// Each step opens on its first field or its chosen answer, as the
    /// web's does.
    fn making_focus(&mut self) {
        self.sheet.down = 0;
        let m = &self.sheet.making;
        self.sheet.focus = Some(match m.step {
            1 => Hit::Field(NAME),
            2 => Hit::Field(TEXT),
            _ => Hit::Act(Act::Access(m.public)),
        });
    }
    /// Cancel on the first step, back on the others.
    pub(super) fn making_back(&mut self) {
        if self.creating() {
            return;
        }
        let m = &mut self.sheet.making;
        if m.made.is_some() || m.step == 1 {
            return self.close_server_settings();
        }
        m.step -= 1;
        self.sheet.scroll = 0;
        self.making_focus();
    }
    pub(super) fn create_server(&mut self, by: By) {
        if self.creating() || self.sheet.making.made.is_some() {
            return;
        }
        let name = self.field_text(NAME).trim().to_owned();
        if name.is_empty() {
            return;
        }
        // With the channels left clashing, the channels step says what is
        // wrong instead of a refusal from the server.
        if !self.channels_ready() {
            self.sheet.making.step = 2;
            self.sheet.scroll = 0;
            self.making_focus();
            return;
        }
        let (text, voice) = self.slugs();
        let m = &self.sheet.making;
        let server = NewServer {
            name,
            description: self.field_text(ABOUT).trim().to_owned(),
            is_public: m.public,
            text_channel_name: Some(text),
            voice_channel_name: Some(if m.voice { voice } else { String::new() }),
            mentions_only: m.mentions,
            voice_join_sound: m.sound,
        };
        self.sheet.making.by = Some(by);
        self.sheet.making.refused = None;
        self.sheet_send(Wait::Create, Op::Servers(Servers::Create(Box::new(server))));
    }
    pub(super) fn making_read(&mut self, result: ResultView) {
        if self.sheet.scope != Scope::NewServer {
            // Another dialog took the sheet meanwhile; the server is listed.
            return;
        }
        match result {
            ResultView::Servers(Directory::Joined(server)) => {
                let at = self.sheet.joined_at.take();
                let about = self.field_text(ABOUT).trim().to_owned();
                self.close_server_settings();
                if let Some(i) = at
                    && self.show_server_side()
                {
                    self.sheet.created = Some((i, server.name, about));
                    self.action = Some(Action::Server(i));
                }
            }
            _ => {
                // Whatever step it started from, the refusal is about the
                // server, so it is said under its name.
                let m = &mut self.sheet.making;
                m.step = 1;
                m.by = None;
                m.refused = Some(web!("shell.serverCreateFailed"));
                self.sheet.scroll = 0;
                self.making_focus();
            }
        }
    }
    /// The new server's link, or why there is none.
    pub(super) fn made_link(&mut self, result: ResultView) {
        self.sheet.making.link = match result {
            ResultView::Moderated(Moderated::Created(invite)) => Link::Ready(invite.url),
            _ => Link::Failed,
        };
    }
}
