use crate::{
    ACCESS, Command, Compose, Credentials, Event, INVALID, Message, NETWORK, Output, ResultWire,
    SESSION,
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
    browser: bool,
    mut rx: mpsc::Receiver<Command>,
    out: &Output,
) -> ResultWire<()> {
    out.emit(Event::Status("Connecting")).await;
    let dir = credentials.cache_dir.take();
    let mut api = Api::login(credentials, browser, &mut rx, out).await?;
    let mut data = api.bootstrap().await?;
    loop {
        let details = data
            .channels
            .iter()
            .filter(|r| r.kind == "text")
            .map(|r| {
                let section = data
                    .sections
                    .iter()
                    .find(|s| Some(&s.id) == r.section.as_ref());
                (
                    r.topic.clone(),
                    section.map(|s| s.name.clone()).unwrap_or_default(),
                )
            })
            .collect();
        if !data.servers.iter().any(|s| s.id == api.server) {
            data.servers.push(data.server.clone())
        }
        let servers = data.servers.iter().map(|s| s.id.clone()).collect();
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
            me_id: scope.user_id.clone(),
            members: data.members,
            details,
            servers: data.servers,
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
            dir: dir.clone(),
            servers,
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
        let result = chat.listen(&mut rx).await;
        if matches!(result, Err(ACCESS | SESSION))
            && retain(chat.dir.as_deref(), chat.cache.scope(), &[]).is_err()
        {
            return Err("Koniec sesji. Nie usunięto lokalnej historii.");
        }
        match result? {
            Some(next) => {
                api = (*chat.api).clone();
                api.server.clone_from(&next.server.id);
                data = next;
            }
            None => return Ok(()),
        }
    }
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
    servers: Vec<String>,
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

    async fn send(
        &mut self,
        channel: String,
        content: String,
        id: String,
        mode: Compose,
    ) -> ResultWire<()> {
        if !self.ids.contains(&channel)
            || matches!(&mode,Compose::Edit(target) if !self.own(&channel,target))
            || uuid::Uuid::parse_str(&id).is_err()
        {
            self.out.emit(Event::SendFailed(id, INVALID)).await;
            return Ok(());
        }
        let mut result = self.api.send(&channel, &content, &id, &mode).await;
        if result == Err(NETWORK) && !matches!(mode, Compose::Edit(_)) {
            result = self.api.send(&channel, &content, &id, &mode).await;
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

    fn own(&self, channel: &str, id: &str) -> bool {
        self.authorized
            && channel == self.channel()
            && self
                .cache
                .get(id)
                .is_some_and(|m| m.author.id == self.cache.scope().user_id)
    }

    async fn aux(&mut self, result: ResultWire<bool>) -> ResultWire<()> {
        match result {
            Ok(true) => self.changed().await,
            Ok(false) => {}
            Err(SESSION) => return Err(SESSION),
            Err(ACCESS) => {
                self.out
                    .emit(Event::Error(
                        "Brak uprawnień lub wiadomość już nie istnieje.",
                    ))
                    .await;
                self.reconcile(false).await?
            }
            Err(e) => self.out.emit(Event::Error(e)).await,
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
                let mut message: Message = serde_json::from_value(data).map_err(|_| INVALID)?;
                if let Some(old) = self.cache.get(&message.id) {
                    for r in &mut message.reactions {
                        r.mine = old.reactions.iter().any(|v| v.emoji == r.emoji && v.mine);
                    }
                }
                Ok(self.cache.upsert(message))
            }
            "MessageReactionChanged" => {
                let mine = (data["userId"] == self.cache.scope().user_id)
                    .then(|| data["added"].as_bool())
                    .flatten();
                let count = data["count"]
                    .as_u64()
                    .and_then(|n| n.try_into().ok())
                    .ok_or(INVALID)?;
                Ok(self.cache.react(
                    data["messageId"].as_str().ok_or(INVALID)?,
                    data["emoji"].as_str().ok_or(INVALID)?,
                    count,
                    mine,
                ))
            }
            "MessageDeleted" => Ok(self
                .cache
                .delete(data["messageId"].as_str().ok_or(INVALID)?)),
            _ => Ok(false),
        }
    }

    async fn event(&mut self, name: &str, data: Value, joined: bool) -> ResultWire<()> {
        if data
            .get("serverId")
            .is_some_and(|id| id != &self.api.server)
        {
            return Ok(());
        }
        match name {
            "PresenceChanged" => {
                if let (Some(id), Some(status)) =
                    (data["userId"].as_str(), data["presence"].as_str())
                {
                    self.out
                        .emit(Event::Presence(id.into(), status.into()))
                        .await;
                }
                return Ok(());
            }
            "UserUpdated" => {
                if let Ok(member) = serde_json::from_value(data) {
                    self.out.emit(Event::Profile(member)).await;
                }
                return Ok(());
            }
            "ServerMemberRemoved" if data["userId"] != self.cache.scope().user_id => {
                if let Some(id) = data["userId"].as_str() {
                    self.out.emit(Event::Removed(id.into())).await;
                }
                return Ok(());
            }
            "ChannelReadChanged" | "MessageCreated" => {
                if let Some(id) = data["channelId"].as_str()
                    && self.ids.iter().any(|c| c == id)
                {
                    if name == "ChannelReadChanged" {
                        self.out.emit(Event::Read(id.into())).await;
                    } else if data["author"]["id"] != self.cache.scope().user_id {
                        self.out.emit(Event::Activity(id.into())).await;
                    }
                }
            }
            _ => {}
        }
        match self.apply(name, data) {
            Ok(true) => self.changed().await,
            Err(INVALID) => self.reconcile(joined).await?,
            Err(e) => return Err(e),
            _ => {}
        }
        Ok(())
    }

    async fn rehydrate(&mut self) -> ResultWire<()> {
        match self.api.history(self.channel(), None).await {
            Ok(page) => {
                if self.cache.merge_view(page) {
                    self.changed().await;
                }
            }
            Err(e @ (ACCESS | SESSION)) => return Err(e),
            Err(e) => self.out.emit(Event::Error(e)).await,
        }
        Ok(())
    }

    async fn listen(
        &mut self,
        commands: &mut mpsc::Receiver<Command>,
    ) -> ResultWire<Option<crate::http::Bootstrap>> {
        let (select, mut updates) = socket::start(self.api.clone(), self.channel().into());
        let mut rehydrate = !self.cache.is_empty();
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
                            if rehydrate { self.rehydrate().await?; }
                            self.reconcile(true).await?;
                        }
                        Update::Retrying => {
                            rehydrate=true;
                            joined = false;
                            self.out.emit(Event::Status("Reconnecting")).await;
                        }
                        Update::End(error) => return Err(error),
                        Update::Event(name,data)=>self.event(&name,data,joined).await?,
                        _ => {}
                    }
                    continue;
                }
                command = commands.recv() => command,
            };
            match command {
                None => return Ok(None),
                Some(Command::Server(id)) if self.servers.contains(&id) => {
                    let mut api = (*self.api).clone();
                    api.server = id;
                    match api.bootstrap().await {
                        Ok(data)
                            if data.user.id == self.cache.scope().user_id
                                && data.channels.iter().any(|c| c.kind == "text") =>
                        {
                            // Discard the old server's optional local transcript before switching.
                            if retain(self.dir.as_deref(), self.cache.scope(), &[]).is_err() {
                                return Err(DISK_ERROR);
                            }
                            return Ok(Some(data));
                        }
                        Err(SESSION) => return Err(SESSION),
                        _ => self.out.emit(Event::SwitchFailed).await,
                    }
                }
                Some(Command::Read(id)) if self.authorized && id == self.channel() => {
                    let result = self.api.mark_read(&id).await.map(|_| false);
                    self.aux(result).await?;
                }
                Some(Command::Delete(channel, id)) if self.own(&channel, &id) => {
                    let result = self.api.delete(&id).await.map(|_| self.cache.delete(&id));
                    self.aux(result).await?;
                }
                Some(Command::Like(channel, id, add))
                    if channel == self.channel()
                        && self.authorized
                        && self.cache.get(&id).is_some() =>
                {
                    let result = self
                        .api
                        .like(&id, add)
                        .await
                        .and_then(|data| self.apply("MessageReactionChanged", data));
                    self.aux(result).await?;
                }
                Some(Command::Compose {
                    channel_id,
                    content,
                    client_message_id,
                    mode,
                }) => {
                    self.send(channel_id, content, client_message_id, mode)
                        .await?
                }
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
                    rehydrate = !self.cache.is_empty();
                    self.reconcile(false).await?;
                }
                Some(Command::Older(id)) if id == self.channel() && self.authorized => {
                    self.older().await?
                }
                Some(Command::Send {
                    channel_id,
                    content,
                    client_message_id,
                }) => {
                    self.send(channel_id, content, client_message_id, Compose::Post)
                        .await?
                }
                _ => {}
            }
        }
    }
}
