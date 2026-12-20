use std::env;
use stellarr_client::{Client, Command, Credentials, Event as Update, new_message_id};
use stellarr_demo::{Action, ChatScene, Cursor, Event, Login, LoginAction};
use stellarr_ui::paint::Surface;
use winit::event_loop::EventLoopProxy;

const BUSY: &str = "Kolejka jest pełna. Spróbuj ponownie.";
struct Attempt {
    id: String,
    content: String,
}

pub struct Session {
    login: Option<Login>,
    chat: Option<ChatScene>,
    client: Option<Client>,
    ids: Vec<String>,
    attempts: Vec<Option<Attempt>>,
    wake: EventLoopProxy<()>,
    w: u32,
    h: u32,
    signing_out: bool,
}

impl Session {
    pub fn new(wake: EventLoopProxy<()>, demo: bool, smoke: bool) -> Self {
        let (w, h) = (1280, 800);
        Self {
            w,
            h,
            wake,
            login: (!demo).then(|| {
                if smoke {
                    Login::new(w, h, String::new())
                } else {
                    Self::form(w, h)
                }
            }),
            chat: demo.then(|| ChatScene::new(w, h, 10_000)),
            client: None,
            ids: Vec::new(),
            attempts: Vec::new(),
            signing_out: false,
        }
    }
    fn form(w: u32, h: u32) -> Login {
        Login::new(w, h, env::var("STELLARR_URL").unwrap_or_default())
    }
    pub fn resize(&mut self, w: u32, h: u32) {
        (self.w, self.h) = (w, h);
        if let Some(login) = &mut self.login {
            login.resize(w, h)
        }
        if let Some(chat) = &mut self.chat {
            chat.resize(w, h)
        }
    }
    pub fn tick(&mut self, now: u64) -> bool {
        self.chat.as_mut().is_some_and(|c| c.tick(now))
    }
    pub fn cursor(&self) -> Cursor {
        self.login
            .as_ref()
            .map(Login::cursor)
            .or_else(|| self.chat.as_ref().map(ChatScene::cursor))
            .unwrap_or(Cursor::Default)
    }
    pub fn ime_position(&self) -> Option<(i32, i32)> {
        if let Some(login) = &self.login {
            login.ime_position()
        } else {
            self.chat.as_ref()?.ime_position()
        }
    }
    pub fn draw(&self, s: &mut Surface) {
        if let Some(login) = &self.login {
            login.draw(s)
        } else if let Some(chat) = &self.chat {
            chat.draw(s)
        }
    }

    pub fn event(&mut self, event: Event, now: u64) -> bool {
        if self.signing_out {
            return false;
        }
        if let Some(login) = &mut self.login {
            match login.event(event) {
                Some(LoginAction::Connect {
                    origin,
                    username,
                    password,
                }) => {
                    let credentials = Credentials {
                        origin,
                        username,
                        password,
                        server_id: env::var("STELLARR_SERVER_ID")
                            .ok()
                            .filter(|s| !s.is_empty()),
                        cache_dir: env::var_os("STELLARR_CACHE_DIR")
                            .filter(|s| !s.is_empty())
                            .map(Into::into),
                    };
                    let wake = self.wake.clone();
                    match Client::start(credentials, move || {
                        let _ = wake.send_event(());
                    }) {
                        Ok(client) => self.client = Some(client),
                        Err(error) => login.error(error),
                    }
                }
                Some(LoginAction::Demo) => {
                    self.login = None;
                    self.chat = Some(ChatScene::new(self.w, self.h, 10_000));
                }
                None => {}
            }
            return true;
        }
        if self.client.is_none() && matches!(event, Event::Key(stellarr_demo::Key::Escape)) {
            self.chat = None;
            self.login = Some(Self::form(self.w, self.h));
            return true;
        }
        let Some(chat) = &mut self.chat else {
            return false;
        };
        let redraw = chat.event(event, now);
        let Some(action) = chat.take_action() else {
            return redraw;
        };
        let Some(client) = &self.client else {
            return redraw;
        };
        match action {
            Action::Send(i, content) => {
                let id = match &self.attempts[i] {
                    Some(a) if a.content == content => a.id.clone(),
                    _ => new_message_id(),
                };
                self.attempts[i] = Some(Attempt {
                    id: id.clone(),
                    content: content.clone(),
                });
                if !client.command(Command::Send {
                    channel_id: self.ids[i].clone(),
                    content,
                    client_message_id: id,
                }) {
                    chat.finish_send(i, Some(BUSY));
                }
            }
            Action::Select(i) => {
                if !client.command(Command::Select(self.ids[i].clone())) {
                    // Never let the displayed room and the worker's subscription diverge.
                    self.end("Nie można zmienić kanału. Zaloguj się ponownie.");
                }
            }
            Action::Older(i) => {
                if !client.command(Command::Older(self.ids[i].clone())) {
                    chat.notice(BUSY);
                }
            }
            Action::Logout => {
                if client.command(Command::Logout) {
                    self.signing_out = true;
                    self.chat = None;
                    self.attempts.clear();
                    self.ids.clear();
                    let mut login = Self::form(self.w, self.h);
                    login.error("Wylogowywanie…");
                    self.login = Some(login);
                } else {
                    chat.notice(BUSY)
                }
            }
        }
        true
    }

    fn end(&mut self, reason: &str) {
        self.signing_out = false;
        self.chat = None;
        self.client = None;
        self.ids.clear();
        self.attempts.clear();
        let login = self.login.get_or_insert_with(|| Self::form(self.w, self.h));
        login.error(reason);
    }
    pub fn receive(&mut self) {
        // The worker posts one wake per successful enqueue. Bound UI work per turn.
        let Some(update) = self.client.as_ref().and_then(Client::try_recv) else {
            return;
        };
        match update {
            Update::Ended(msg) => self.end(msg),
            _ if self.signing_out => {}
            Update::Bootstrap {
                server,
                me,
                channels,
            } => {
                if channels.is_empty() {
                    self.end("Brak dostępnych kanałów.");
                    return;
                }
                let (ids, names) = channels.into_iter().map(|c| (c.id, c.name)).unzip();
                self.ids = ids;
                self.attempts = (0..self.ids.len()).map(|_| None).collect();
                self.login = None;
                self.chat = Some(ChatScene::connected(self.w, self.h, server.name, me, names));
            }
            Update::Snapshot {
                channel_id,
                messages,
                has_older,
            } => {
                if let Some(chat) = &mut self.chat
                    && let Some(i) = self.ids.iter().position(|id| id == &channel_id)
                {
                    chat.snapshot(
                        i,
                        messages.iter().map(|m| stellarr_demo::Message {
                            id: &m.id,
                            name: &m.author.display_name,
                            created_at: &m.created_at,
                            content: &m.content,
                            edited: m.edited_at.is_some(),
                        }),
                        has_older,
                    )
                }
            }
            Update::Error(msg) => {
                if let Some(chat) = &mut self.chat {
                    chat.notice(msg)
                }
            }
            Update::Status(status) => {
                if let Some(chat) = &mut self.chat {
                    chat.status(match status {
                        "Connecting" => "Łączenie…",
                        "Live" => "Połączono",
                        "Reconnecting" => "Ponowne łączenie…",
                        "Syncing" => "Synchronizacja…",
                        s => s,
                    })
                }
            }
            Update::Sent(id) => self.finish(id, None),
            Update::SendFailed(id, error) => self.finish(id, Some(error)),
        }
    }
    fn finish(&mut self, id: String, error: Option<&str>) {
        if let Some(chat) = &mut self.chat
            && let Some(i) = self
                .attempts
                .iter()
                .position(|a| a.as_ref().is_some_and(|a| a.id == id))
        {
            if error.is_none() {
                self.attempts[i] = None;
            }
            chat.finish_send(i, error);
        }
    }
}
