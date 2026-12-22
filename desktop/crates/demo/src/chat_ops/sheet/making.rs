//! Creating a server, as the web's dialog: its name, its first channels and
//! who may join, in three short steps that can each create the server at
//! once. A preview beside the form shows the server where it will live: the
//! rail while it is named and given channels, the card a link opens once it
//! is about who can join. After the server is made the app switches to it
//! and the dialog comes back on it with a link to invite people.
use super::panes::{Block, Control, Mark, Tone, button};
use super::*;
use crate::chat_ops::activities::initials;
use crate::controls::{self, Look};
use stellarr_client::chat_ops::servers::{NewServer, Request as Servers, View as Directory};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, centred};

/// The form's fields, the pane's own drafts from `LOOSE` up.
pub(super) const NAME: usize = LOOSE;
pub(super) const ABOUT: usize = LOOSE + 1;
pub(super) const TEXT: usize = LOOSE + 2;
pub(super) const VOICE: usize = LOOSE + 3;
/// The rail's own tiles the preview shows above the new one.
const TILES: usize = 4;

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
/// The dialog's footer: the way back, "create now", the main button, and
/// whether the two that go forward can be used.
pub(super) struct Footer {
    pub back: Option<String>,
    pub now: Option<&'static str>,
    pub next: &'static str,
    pub ready: bool,
}
impl Footer {
    /// Its buttons, left to right.
    pub fn buttons(&self) -> Vec<(Hit, controls::Button<'_>)> {
        let back = self.back.as_deref().map(|b| (Hit::Reset, Look::Quiet, b));
        let now = self.now.map(|n| (Hit::Now, Look::Plain, n));
        let next = Some((Hit::Save, Look::Primary, self.next));
        [back, now, next]
            .into_iter()
            .flatten()
            .map(|(hit, look, label)| (hit, controls::Button::new(look, label)))
            .collect()
    }
}

fn draft(body: &str) -> Draft {
    Draft {
        caret: body.len(),
        body: body.into(),
        anchor: None,
    }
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
                back: None,
                now: None,
                next: web!("common.done"),
                ready: true,
            };
        }
        let busy = self.creating();
        let working = |by| busy && m.by == Some(by);
        let ready = !busy && self.can_move_on();
        let back = if m.step == 1 {
            web!("common.cancel").into()
        } else {
            format!("←  {}", web!("shell.createServerBack"))
        };
        if m.step == 3 {
            return Footer {
                back: Some(back),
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
            back: Some(back),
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
    pub(super) fn making_blocks(&self) -> Vec<Block> {
        let m = &self.sheet.making;
        let mut b = vec![];
        if let Some((name, _)) = &m.made {
            b.push(Block::Sticker("05-invite-friends"));
            b.push(Block::Title(web!("auth.setup.inviteTitle").into()));
            b.push(Block::Note(tr_fmt!(
                "Serwer {name} jest gotowy.",
                "The server {name} is ready.",
                "Der Server {name} ist bereit."
            )));
            let code = match &m.link {
                Link::Ready(url) => crate::login::local_invite(url),
                _ => None,
            };
            match &m.link {
                Link::Failed => b.push(Block::Alert(web!("auth.setup.inviteFailed").into())),
                link => {
                    let shown = match link {
                        Link::Ready(url) => code.clone().unwrap_or_else(|| url.clone()),
                        _ => web!("auth.setup.inviteMaking").into(),
                    };
                    b.push(Block::Item {
                        mark: Mark::Icon("link"),
                        title: shown.clone(),
                        detail: String::new(),
                        tag: None,
                        buttons: vec![
                            button(
                                if m.copied {
                                    web!("auth.setup.copied")
                                } else {
                                    web!("auth.setup.copy")
                                },
                                Act::Copy(shown),
                                Tone::Plain,
                            )
                            .full()
                            .off(!matches!(link, Link::Ready(_))),
                        ],
                    });
                    b.push(Block::Note(
                        if code.is_some() {
                            web!("auth.setup.localInvite")
                        } else {
                            web!("auth.setup.inviteHint")
                        }
                        .into(),
                    ));
                }
            }
            return b;
        }
        match m.step {
            1 => {
                b.push(Block::Title(web!("shell.createServerNameTitle").into()));
                b.push(Block::Note(web!("auth.setup.serverDescription").into()));
                b.push(Block::Head(vec![
                    button(web!("discordImport.title"), Act::ImportDiscord, Tone::Plain)
                        .full()
                        .off(self.creating()),
                ]));
                b.push(Block::Row(
                    web!("shell.serverName").into(),
                    if m.refused.is_some() {
                        String::new()
                    } else {
                        web!("shell.serverNameDetail").into()
                    },
                    Control::Input(NAME, web!("shell.serverNamePlaceholder")),
                ));
                if let Some(why) = m.refused {
                    b.push(Block::Alert(why.into()));
                }
                b.push(Block::Row(
                    format!(
                        "{} · {}",
                        web!("shell.serverDescription"),
                        web!("shell.createServerOptional")
                    ),
                    String::new(),
                    Control::Area(ABOUT, web!("shell.serverDescriptionPlaceholder")),
                ));
            }
            2 => {
                let (text, voice) = self.slugs();
                b.push(Block::Title(web!("shell.createServerChannelsTitle").into()));
                b.push(Block::Note(web!("shell.starterChannelsNote").into()));
                b.push(Block::Row(
                    web!("shell.starterTextChannel").into(),
                    Self::will_create(&text, "#"),
                    Control::Input(TEXT, web!("shell.starterTextChannelName")),
                ));
                b.push(Block::Row(
                    web!("shell.starterVoiceChannel").into(),
                    web!("shell.starterVoiceChannelDetail").into(),
                    Control::Switch(m.voice, Some(Act::StarterVoice)),
                ));
                if m.voice {
                    let clash = self.clash();
                    b.push(Block::Row(
                        web!("shell.createServerVoiceChannelName").into(),
                        if clash {
                            String::new()
                        } else {
                            Self::will_create(&voice, "")
                        },
                        Control::Input(VOICE, web!("shell.starterVoiceChannelName")),
                    ));
                    if clash {
                        b.push(Block::Alert(web!("shell.starterChannelsClash").into()));
                    }
                }
            }
            _ => {
                b.push(Block::Title(web!("shell.createServerAccessTitle").into()));
                b.push(Block::Note(web!("shell.createServerAccessLead").into()));
                for (public, title, detail) in [
                    (
                        false,
                        web!("shell.createServerInviteOnly"),
                        web!("shell.createServerInviteOnlyDetail"),
                    ),
                    (
                        true,
                        web!("shell.createServerPublic"),
                        web!("shell.createServerPublicDetail"),
                    ),
                ] {
                    b.push(Block::Row(
                        title.into(),
                        detail.into(),
                        Control::Radio(m.public == public, Act::Access(public)),
                    ));
                }
                b.push(Block::Break);
                let pick = |on: bool| if on { Tone::Primary } else { Tone::Plain };
                b.push(Block::Row(
                    web!("server.notifications").into(),
                    web!("shell.defaultNotificationsDetail").into(),
                    Control::Buttons(vec![
                        button(
                            web!("shell.notifyMentions"),
                            Act::Mentions(true),
                            pick(m.mentions),
                        ),
                        button(
                            web!("shell.notifyAll"),
                            Act::Mentions(false),
                            pick(!m.mentions),
                        ),
                    ]),
                ));
                b.push(Block::Row(
                    web!("shell.voiceJoinSound").into(),
                    web!("shell.voiceJoinSoundDetail").into(),
                    Control::Switch(m.sound, Some(Act::JoinSound)),
                ));
            }
        }
        b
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
                // The import keeps its own steps in the list dialog.
                self.close_server_settings();
                self.tools.show(
                    web!("discordImport.title"),
                    "",
                    vec![crate::chat_ops::servers::import_entry()],
                );
                self.choose(0);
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
    /// The preview beside the form, as the web draws it.
    pub(super) fn draw_making_preview(&self, s: &mut Surface, r: Rect) {
        let c = &self.appearance.colors;
        let m = &self.sheet.making;
        s.with_clip(r, |s| {
            s.fill(r, frame::mix(c[13], c[0], 55));
            s.fill(Rect::new(r.x, r.y, 1, r.height), LINE);
            let (x, w) = (r.x + 24, r.width.saturating_sub(48));
            let mut y = r.y + 28;
            Face::new(12, 600).draw(s, x, y, web!("shell.createServerPreview"), DIM);
            y += 26;
            let (name, about) = match &m.made {
                Some((name, about)) => (name.clone(), about.clone()),
                None => (
                    self.field_text(NAME).trim().to_owned(),
                    self.field_text(ABOUT).trim().to_owned(),
                ),
            };
            let shown = if name.is_empty() {
                web!("auth.setup.emptyName").to_owned()
            } else {
                name.clone()
            };
            let hint;
            if m.made.is_none() && m.step < 3 {
                let (text, voice) = self.slugs();
                let blank = web!("auth.setup.channelPlaceholder");
                let mut rows = vec![("hash2", web!("shell.textChannels"), text)];
                if m.voice {
                    rows.push(("speaker", web!("shell.voiceChannels"), voice));
                }
                let card = Rect::new(x, y, w, 58 + rows.len() as u32 * 62);
                s.rounded(card, 14, ROOM);
                s.border(card, 14, 1, LINE);
                // The server rail: the last tiles, then the new one.
                let rail = Rect::new(card.x + 1, card.y + 1, 62, card.height - 2);
                s.rounded(rail, 13, c[13]);
                let mut ty = rail.y + 12;
                let start = self.shell.servers.len().saturating_sub(TILES);
                for (i, other) in self.shell.servers.iter().enumerate().skip(start) {
                    let tile = Rect::new(rail.x + 11, ty, 40, 40);
                    // The rail's picture of the server, else its initials.
                    if !self
                        .shell
                        .server_icons
                        .get(&i)
                        .is_some_and(|path| self.draw_server_icon(s, path, tile))
                    {
                        s.rounded(tile, 13, ROOM);
                        let mark = initials(other);
                        let face = Face::new(13, 700);
                        let tw = face.width(&mark) as i32;
                        face.draw(s, tile.x + (40 - tw) / 2, tile.y + 12, &mark, DIM);
                    }
                    ty += 48;
                    if ty + 40 > rail.y + rail.height as i32 {
                        break;
                    }
                }
                let tile = Rect::new(
                    rail.x + 11,
                    ty.min(rail.y + rail.height as i32 - 52),
                    40,
                    40,
                );
                s.rounded(Rect::new(rail.x, tile.y + 8, 4, 24), 2, INK);
                s.rounded(tile, 13, BRAND);
                if name.is_empty() {
                    icon(s, "server", tile.x + 11, tile.y + 11, 18, ON_BRAND);
                } else {
                    let mark = initials(&name);
                    let face = Face::new(13, 700);
                    let tw = face.width(&mark) as i32;
                    face.draw(s, tile.x + (40 - tw) / 2, tile.y + 12, &mark, ON_BRAND);
                }
                // The new server's channels.
                let cx = rail.x + rail.width as i32 + 14;
                let cw = (card.x + card.width as i32 - 14 - cx).max(0) as u32;
                s.with_clip(Rect::new(cx, card.y, cw, card.height), |s| {
                    Face::new(14, 650).draw(
                        s,
                        cx,
                        card.y + 14,
                        &shown,
                        if name.is_empty() { DIM } else { INK },
                    );
                });
                s.fill(Rect::new(cx - 14, card.y + 42, cw + 28, 1), LINE);
                let mut ry = card.y + 52;
                for (glyph, caption, slug) in &rows {
                    Face::new(11, 600)
                        .tracking(80)
                        .draw(s, cx, ry, caption, DIM);
                    let row = Rect::new(cx - 6, ry + 18, cw + 12, 32);
                    if m.step == 2 {
                        s.rounded(row, 8, OVER);
                    }
                    icon(s, glyph, row.x + 8, row.y + 7, 18, DIM);
                    let label = if slug.is_empty() {
                        blank
                    } else {
                        slug.as_str()
                    };
                    s.with_clip(row, |s| draw(s, row.x + 32, row.y + 7, label, 14, BODY));
                    ry += 62;
                }
                y = card.y + card.height as i32 + 13;
                hint = if m.step == 1 {
                    web!("shell.createServerPreviewTile")
                } else {
                    web!("shell.createServerPreviewChannels")
                };
            } else {
                // Once it is about who joins: the card a link opens, or the
                // directory lists for a public server.
                let listed = m.public && m.made.is_none();
                let card = Rect::new(x, y, w, 196);
                s.rounded(card, 14, ROOM);
                s.border(card, 14, 1, LINE);
                let (ix, iw) = (card.x + 18, card.width.saturating_sub(36));
                Face::new(12, 600).draw(
                    s,
                    ix,
                    card.y + 16,
                    if listed {
                        web!("shell.createServerPreviewDiscover")
                    } else {
                        web!("shell.createServerPreviewInvite")
                    },
                    DIM,
                );
                let tile = Rect::new(ix, card.y + 40, 48, 48);
                s.rounded(tile, 15, BRAND);
                if name.is_empty() {
                    icon(s, "server", tile.x + 15, tile.y + 15, 18, ON_BRAND);
                } else {
                    // `ServerTile`: 16/700, 0.01 em apart.
                    let mark = initials(&name);
                    let face = Face::new(16, 700).tracking(10);
                    let tw = face.width(&mark) as i32;
                    let y = tile.y + centred(16, tile.height);
                    face.draw(s, tile.x + (48 - tw) / 2, y, &mark, ON_BRAND);
                }
                let nx = tile.x + 60;
                let nw = (card.x + card.width as i32 - 18 - nx).max(0) as u32;
                s.with_clip(Rect::new(nx, card.y, nw, card.height), |s| {
                    // `.cardName b` is 17/650, a size not baked; 15 px stands
                    // on its baseline.
                    Face::new(15, 650).draw(s, nx, tile.y + 3, &shown, INK);
                    let one = tr!("1 osoba", "1 person", "1 Person");
                    draw(s, nx, tile.y + 27, one, 13, DIM);
                });
                let text = if about.is_empty() {
                    web!("shell.publicServerNoDescription").to_owned()
                } else {
                    about
                };
                for (i, line) in wrap(&text, 13, iw.max(1)).take(2).enumerate() {
                    draw(
                        s,
                        ix,
                        card.y + 104 + i as i32 * 19,
                        line,
                        13,
                        if i == 0 { BODY } else { DIM },
                    );
                }
                let join = web!("shell.joinServer");
                let face = Face::new(14, 550);
                let jb = Rect::new(ix, card.y + 148, face.width(join) + 28, 32);
                s.rounded(jb, 8, BRAND);
                face.draw(s, jb.x + 14, jb.y + 7, join, ON_BRAND);
                y = card.y + card.height as i32 + 13;
                hint = if listed {
                    web!("shell.createServerPreviewDiscoverNote")
                } else {
                    web!("shell.createServerPreviewInviteNote")
                };
            }
            for (i, line) in wrap(hint, 13, w.max(1)).enumerate() {
                draw(s, x, y + i as i32 * 19, line, 13, DIM);
            }
        });
    }
}
