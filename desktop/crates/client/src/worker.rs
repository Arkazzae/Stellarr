use crate::{
    ACCESS, Command, Credentials, Event, INVALID, Message, NETWORK, Output, ResultWire, SESSION,
    http::Api,
    socket::{self, Update},
};
use serde_json::Value;
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::Arc,
};
use stellarr_cache::{Cache, Scope};
use tokio::{
    sync::mpsc,
    time::{Duration, Instant, interval_at, sleep_until},
};

const CAPACITY: usize = 1000;
const DISK_ERROR: &str = "Błąd lokalnej pamięci wiadomości.";

pub async fn run(
    mut credentials: Credentials,
    rx: mpsc::Receiver<Command>,
    out: &Output,
) -> ResultWire<()> {
    out.emit(Event::Status("Connecting")).await;
    let dir = credentials.cache_dir.take();
    let mut api = Api::login(credentials).await?;
    let data = api.bootstrap().await?;
    let channels: Vec<_> = data
        .channels
        .into_iter()
        .filter(|room| room.kind == "text")
        .map(|room| room.channel)
        .collect();
    let ids: Vec<_> = channels.iter().map(|c| c.id.clone()).collect();
    let scope = Scope {
        origin: api.origin.clone(),
        server_id: api.server.clone(),
        user_id: data.user.id,
        channel_id: ids.first().cloned().unwrap_or_default(),
    };
    let pruned = retain(dir.as_deref(), &scope, &ids);
    if ids.is_empty() {
        let _ = api.logout().await;
        return Err(if pruned.is_ok() {
            "Brak dostępnych kanałów tekstowych."
        } else {
            "Brak kanałów. Nie usunięto lokalnej historii."
        });
    }
    out.emit(Event::Bootstrap {
        server: data.server,
        me: data.user.display_name,
        channels,
    })
    .await;
    if pruned.is_err() {
        out.emit(Event::Error(DISK_ERROR)).await;
    }
    let mut chat = Chat {
        api: Arc::new(api),
        cache: load(dir.as_deref(), scope),
        recent: VecDeque::new(),
        dir,
        out,
        ids,
        save_at: None,
        authorized: true,
    };
    // This channel has just passed the bootstrap visibility check. Restored
    // rows can be rendered while the first journal read is in flight.
    if chat.cache.sync_cursor().is_some() {
        chat.publish().await;
    }
    let result = chat.listen(rx).await;
    if matches!(result, Err(ACCESS | SESSION))
        && retain(chat.dir.as_deref(), chat.cache.scope(), &[]).is_err()
    {
        return Err("Koniec sesji. Nie usunięto lokalnej historii.");
    }
    result
}

fn retain(dir: Option<&Path>, scope: &Scope, ids: &[String]) -> std::io::Result<()> {
    if let Some(dir) = dir {
        Cache::retain_channels(dir, scope, ids)?;
    }
    Ok(())
}

fn load(dir: Option<&Path>, scope: Scope) -> Cache {
    dir.and_then(|dir| Cache::load(dir, scope.clone(), CAPACITY).ok())
        .unwrap_or_else(|| Cache::new(scope, CAPACITY))
}

struct Chat<'a> {
    api: Arc<Api>,
    cache: Cache,
    recent: VecDeque<Cache>,
    dir: Option<PathBuf>,
    out: &'a Output,
    ids: Vec<String>,
    save_at: Option<Instant>,
    authorized: bool,
}

impl Chat<'_> {
    fn channel(&self) -> &str {
        &self.cache.scope().channel_id
    }

    async fn publish(&self) {
        if !self.authorized {
            return;
        }
        self.out
            .emit(Event::Snapshot {
                channel_id: self.channel().into(),
                messages: self.cache.snapshot(),
                has_older: self.cache.older_cursor().is_some(),
            })
            .await;
    }
    async fn changed(&mut self) {
        if self.dir.is_some() {
            self.save_at
                .get_or_insert_with(|| Instant::now() + Duration::from_millis(500));
        }
        self.publish().await;
    }

    async fn save(&mut self) {
        self.save_at = None;
        if let Some(dir) = &self.dir
            && self.cache.sync_cursor().is_some()
            && self.cache.save(dir).is_err()
        {
            self.out.emit(Event::Error(DISK_ERROR)).await;
        }
    }

    async fn refresh(&mut self) -> ResultWire<bool> {
        // A live event has no sequence number. Only a complete history or
        // journal response can advance our durable resume position.
        for _ in 0..8 {
            let Some(after) = self.cache.sync_cursor().map(str::to_owned) else {
                break;
            };
            let page = self.api.sync(self.channel(), &after).await?;
            let more = page.has_more;
            let reset = page.reset_required;
            if !self.cache.sync(&after, page) {
                if reset {
                    // A reset invalidates the previously displayed transcript
                    // even if the following fresh history request fails.
                    self.publish().await;
                    if let Some(dir) = &self.dir
                        && Cache::purge(dir, self.cache.scope()).is_err()
                    {
                        self.out.emit(Event::Error(DISK_ERROR)).await;
                    }
                }
                break;
            }
            if !more {
                return Ok(false);
            }
        }
        let page = self.api.history(self.channel(), None).await?;
        if !self.cache.replace(page) {
            return Err(INVALID);
        }
        Ok(true)
    }

    async fn reconcile(&mut self, joined: bool) -> ResultWire<()> {
        let before = self.cache.sync_cursor().map(str::to_owned);
        let result = self.refresh().await;
        if let Err(error @ (SESSION | ACCESS)) = result {
            return Err(error);
        }
        let first = !self.authorized && result.is_ok();
        self.authorized |= first;
        // A later page may fail after earlier changes were accepted. Preserve
        // both those changes and their cursor for the next recovery attempt.
        let changed = matches!(result, Ok(true)) || before.as_deref() != self.cache.sync_cursor();
        if changed || first {
            self.publish().await;
        }
        if changed {
            self.save().await;
        }
        if let Err(error) = result {
            self.out.emit(Event::Error(error)).await;
        } else if joined {
            self.out.emit(Event::Status("Live")).await;
        }
        Ok(())
    }

    async fn older(&mut self) -> ResultWire<()> {
        if let Some(cursor) = self.cache.older_cursor().map(str::to_owned) {
            match self.api.history(self.channel(), Some(&cursor)).await {
                Ok(page) => {
                    if !self.cache.prepend(&cursor, page) {
                        self.out.emit(Event::Error(INVALID)).await
                    }
                    self.save().await;
                }
                Err(error @ (SESSION | ACCESS)) => return Err(error),
                Err(error) => self.out.emit(Event::Error(error)).await,
            }
        }
        self.publish().await;
        Ok(())
    }

    async fn send(&mut self, channel: String, content: String, id: String) -> ResultWire<()> {
        if !self.ids.contains(&channel) || uuid::Uuid::parse_str(&id).is_err() {
            self.out.emit(Event::SendFailed(id, INVALID)).await;
            return Ok(());
        }
        let mut result = self.api.send(&channel, &content, &id).await;
        if result == Err(NETWORK) {
            result = self.api.send(&channel, &content, &id).await;
        }
        match result {
            Ok(message) => {
                if channel == self.channel() && self.cache.upsert(message) {
                    self.changed().await
                }
                self.out.emit(Event::Sent(id)).await;
            }
            Err(SESSION) => return Err(SESSION),
            Err(error) => {
                // A sender can lose write permission but retain read access.
                self.out
                    .emit(Event::SendFailed(
                        id,
                        if error == ACCESS {
                            "Nie można wysłać wiadomości na ten kanał."
                        } else {
                            error
                        },
                    ))
                    .await;
                if error == ACCESS && channel == self.channel() {
                    self.reconcile(false).await?
                }
            }
        }
        Ok(())
    }

    fn apply(&mut self, name: &str, data: Value) -> ResultWire<bool> {
        if data
            .get("serverId")
            .is_some_and(|id| id != &self.api.server)
        {
            return Ok(false);
        }
        match name {
            "SessionEnded" => Err(SESSION),
            "ServerAccessRevoked" | "PermissionsChanged" | "ChannelAccessChanged" => Err(ACCESS),
            "ServerMemberRemoved" if data["userId"] == self.cache.scope().user_id => Err(ACCESS),
            "ChannelLayoutChanged"
                if data["channels"].as_array().is_some_and(|list| {
                    self.ids
                        .iter()
                        .any(|id| !list.iter().any(|item| item["id"] == *id))
                }) =>
            {
                Err(ACCESS)
            }
            _ if data["channelId"] != self.channel() => Ok(false),
            "MessageCreated" | "MessageUpdated" => {
                let message: Message = serde_json::from_value(data).map_err(|_| INVALID)?;
                Ok(self.cache.upsert(message))
            }
            "MessageDeleted" => Ok(self
                .cache
                .delete(data["messageId"].as_str().ok_or(INVALID)?)),
            _ => Ok(false),
        }
    }

    async fn listen(&mut self, mut commands: mpsc::Receiver<Command>) -> ResultWire<()> {
        let (select, mut updates) = socket::start(self.api.clone(), self.channel().into());
        let mut joined = false;
        let period = Duration::from_secs(30);
        let mut repair = interval_at(Instant::now() + period, period);
        repair.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        self.reconcile(false).await?;
        loop {
            let save_at = self.save_at;
            let command = tokio::select! {
                _ = repair.tick() => {
                    self.reconcile(joined).await?;
                    continue;
                }
                _ = sleep_until(save_at.unwrap_or_else(Instant::now)), if save_at.is_some() => {
                    self.save().await;
                    continue;
                }
                update = updates.recv() => {
                    match update.ok_or(NETWORK)? {
                        Update::Joined(channel) if channel == self.channel() => {
                            joined = true;
                            self.reconcile(true).await?;
                        }
                        Update::Retrying => {
                            joined = false;
                            self.out.emit(Event::Status("Reconnecting")).await;
                        }
                        Update::End(error) => return Err(error),
                        Update::Event(name, data) => match self.apply(&name, data) {
                            Ok(true) => self.changed().await,
                            Err(INVALID) => self.reconcile(joined).await?,
                            Err(error) => return Err(error),
                            _ => {}
                        }
                        _ => {}
                    }
                    continue;
                }
                command = commands.recv() => command,
            };
            match command {
                None => return Ok(()),
                Some(Command::Logout) => {
                    // The sign-out screen only consumes Ended. Report both
                    // outcomes there, even when local cleanup failed first.
                    let cleared = retain(self.dir.as_deref(), self.cache.scope(), &[]).is_ok();
                    let signed_out = matches!(self.api.logout().await, Ok(()) | Err(SESSION));
                    return Err(match (signed_out, cleared) {
                        (true, true) => "Wylogowano.",
                        (true, false) => "Wylogowano. Nie usunięto lokalnej historii.",
                        (false, true) => "Wylogowano lokalnie. Serwer nie potwierdził wylogowania.",
                        (false, false) => "Sesja może trwać. Lokalna historia pozostała.",
                    });
                }
                Some(Command::Select(id)) if self.ids.contains(&id) => {
                    joined = false;
                    self.out.emit(Event::Status("Syncing")).await;
                    select.send(id.clone()).map_err(|_| NETWORK)?;
                    if id != self.channel() {
                        if self.save_at.is_some() {
                            self.save().await;
                        }
                        // Membership may have changed since bootstrap. Wait for
                        // a fresh authorized read before exposing another room.
                        self.authorized = false;
                        let next = self
                            .recent
                            .iter()
                            .position(|c| c.scope().channel_id == id)
                            .and_then(|i| self.recent.remove(i))
                            .unwrap_or_else(|| {
                                load(
                                    self.dir.as_deref(),
                                    Scope {
                                        channel_id: id,
                                        ..self.cache.scope().clone()
                                    },
                                )
                            });
                        self.recent
                            .push_front(std::mem::replace(&mut self.cache, next));
                        self.recent.truncate(3);
                    }
                    self.reconcile(false).await?;
                }
                Some(Command::Older(id)) if id == self.channel() && self.authorized => {
                    self.older().await?
                }
                Some(Command::Send {
                    channel_id,
                    content,
                    client_message_id,
                }) => self.send(channel_id, content, client_message_id).await?,
                _ => {}
            }
        }
    }
}
