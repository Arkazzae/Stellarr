mod catchup;
mod gate;
mod held;
mod navigation;
mod presence;
mod previews;
mod recheck;
#[cfg(test)]
mod tests;
mod typing;
mod unread;
use crate::{
    ACCESS, BANNED, Command, Compose, Credentials, Event, INVALID, KICKED, Message, NETWORK,
    Output, ResultWire, SESSION,
    beside::Beside,
    encryption::{Report, SECOND_STEP, TRANSFER_FIRST, Task},
    http::{Api, Bootstrap},
    social::View,
    socket::{self, Update},
};
use serde_json::Value;
use std::{
    collections::{HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::Arc,
};
use stellarr_cache::{Cache, Playing, Scope};
use tokio::{
    sync::mpsc,
    time::{Duration, Instant, interval_at, sleep_until},
};

const CAPACITY: usize = 1000;
const DISK_ERROR: &str = "Błąd lokalnej pamięci wiadomości.";
const HISTORY_LEFT: &str = "Koniec sesji. Nie usunięto lokalnej historii.";

pub async fn run(
    mut credentials: Credentials,
    access: crate::Access,
    keep: bool,
    mut rx: mpsc::Receiver<Command>,
    out: &Output,
) -> ResultWire<()> {
    out.emit(Event::Status("Connecting")).await;
    let dir = credentials.cache_dir.take();
    let restoring = matches!(access, crate::Access::Restore);
    // A restored session was kept by choice. The operator's credential signs
    // in only to set up a new second step, as on the web.
    let keep = restoring || (keep && !matches!(access, crate::Access::Redeem { .. }));
    let Some(api) = Api::login(credentials, access, keep, &mut rx, out).await? else {
        return Ok(());
    };
    gate::run(api, restoring, keep, dir, rx, out).await
}

/// The app from its first read to its end. `api` stays the session's, with
/// the cookie a security change may have replaced.
async fn session(
    api: &mut Api,
    mut data: crate::http::Bootstrap,
    own: &mut presence::Own,
    keep: bool,
    dir: Option<&Path>,
    rx: &mut mpsc::Receiver<Command>,
    out: &Output,
) -> ResultWire<()> {
    let mut kept = api.cookie.clone();
    let mut selected = None;
    let mut wall = crate::images::wallpaper::Told::default();
    // Calls run on a thread of their own, so the chat never holds up a frame.
    let voice_thread = crate::voice::VoiceThread::start();
    let mut saves = crate::chat_ops::saves::Jobs::default();
    let mut translating = crate::translation::Service::new(api);
    // Private keys that are only in memory, and whose they are.
    let mut keys = None;
    // Another server's rooms take nothing from private messages.
    let mut held = held::Held::default();
    loop {
        let layout = crate::chat_ops::admin::order::navigation(&data);
        // Keep the worker's initial subscription at index zero. The rail
        // follows the independent server order captured above.
        if let Some(id) = selected.take()
            && let Some(i) = data
                .channels
                .iter()
                .position(|r| r.kind == "text" && r.channel.id == id)
        {
            data.channels[..=i].rotate_right(1);
        }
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
        data.list_open_server();
        let servers = data.servers.clone();
        let (voice, voice_rx) = crate::voice::controller(
            data.channels
                .iter()
                .filter(|room| room.kind == "voice")
                .map(|room| room.channel.clone())
                .collect(),
            data.voice,
            &data.user.id,
        );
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
        crate::drafts::enter(&api.origin, &api.server);
        let pruned = retain(dir, &scope, &ids);
        if ids.is_empty() && pruned.is_err() {
            return Err(DISK_ERROR);
        }
        let (images, downloads) = mpsc::channel(512);
        for server in &data.servers {
            server.queue_icon(&images);
        }
        let mut faces = HashSet::new();
        for path in data.members.iter().filter_map(|m| m.avatar_url.as_ref()) {
            crate::images::queue(&images, path, true);
            faces.insert(path.clone());
        }
        out.emit(Event::Bootstrap {
            layout: layout.clone(),
            voice: Box::new(voice),
            me_id: scope.user_id.clone(),
            members: data.members,
            permissions: data.permissions,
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
        let mut marks = unread::Marks::new(&scope.user_id, data.channel_reads);
        let mut initial = std::collections::HashMap::new();
        for m in data.messages.iter().rev().take(catchup::PAGE) {
            if ids.contains(&m.channel_id)
                && let Some(n) = marks.loaded(m)
            {
                initial.insert(m.channel_id.clone(), n);
            }
        }
        for (room, n) in initial {
            out.emit(Event::Unread(room, n)).await;
        }
        let wallpaper_user = scope.user_id.clone();
        let (wallpaper, refresh) =
            tokio::sync::watch::channel(crate::images::wallpaper::Refresh::Account);
        let (back, returned) = tokio::sync::watch::channel(());
        let (photos, requests) = mpsc::channel(8);
        let locker = match keys.take() {
            Some((user, locker)) if user == scope.user_id => locker,
            _ => crate::e2ee::Locker::open(&api.origin, &scope.user_id).await,
        };
        let mut chat = Chat {
            layout,
            photos,
            wallpaper,
            back,
            marks,
            catchup: catchup::Catchup::default(),
            vault: crate::e2ee::Vault::new(locker),
            images,
            api: Arc::new(api.clone()),
            cache: load(dir, scope, Playing::default()),
            recent: VecDeque::new(),
            dir: dir.map(Path::to_path_buf),
            servers,
            faces,
            out,
            ids,
            save_at: None,
            authorized: true,
            offline: false,
            recheck: recheck::Recheck::default(),
            held: std::mem::take(&mut held),
            shown: None,
        };
        // This channel has just passed the bootstrap visibility check. Restored
        // rows can be rendered while the first journal read is in flight.
        if chat.cache.sync_cursor().is_some() {
            chat.publish().await;
        }
        let voice_api = chat.api.clone();
        let ends = chat.vault.ends.subscribe();
        let shelf = chat.vault.shelf.clone();
        let (wave_shelf, gallery_shelf) = (shelf.clone(), shelf.clone());
        let (key_requests, mut key_inbox) = mpsc::channel(1);
        let wallpaper_api = chat.api.clone();
        let gallery_api = chat.api.clone();
        let gif_api = (*chat.api).clone();
        let age_api = gif_api.clone();
        let (emoji, emoji_updates) = tokio::sync::watch::channel(());
        let emoji_api = chat.api.clone();
        let image_api = (*chat.api).clone();
        let (still_api, wave_api) = (image_api.clone(), image_api.clone());
        let face_api = image_api.clone();
        let (pictures, wanted) = crate::images::Wants::new();
        let (sounds, wanted_sounds) = crate::images::Wants::new();
        let (faces, asked_faces) = crate::images::Faces::new();
        let playing = chat.cache.playing().clone();
        chat.out
            .emit(Event::Wants(pictures, sounds, faces, playing))
            .await;
        let result = tokio::select! {
            _=async {crate::gifs::serve(gif_api,out).await; std::future::pending::<()>().await}=>unreachable!(),
            _=async {crate::age::serve(age_api,returned,out).await; std::future::pending::<()>().await}=>unreachable!(),
            _=voice_thread.serve(voice_api,voice_rx,out,ends,key_requests)=>unreachable!(),
            _=crate::images::emoji::serve(emoji_api,emoji_updates,out)=>return Err(NETWORK),
            result=chat.listen(rx,emoji,&mut key_inbox,own,&mut saves)=>result,
            _=crate::images::wallpaper::serve(wallpaper_api,wallpaper_user,refresh,&mut wall,out)=>return Err(NETWORK),
            _=crate::images::gallery::serve(gallery_api,gallery_shelf,requests,out)=>return Err(NETWORK),
            _=crate::images::serve(image_api,downloads,out)=>return Err(NETWORK),
            _=crate::images::stills::serve(still_api,shelf,wanted,out)=>return Err(NETWORK),
            _=crate::images::faces::serve(face_api,asked_faces,out)=>return Err(NETWORK),
            _=crate::media::waves::serve(wave_api,wave_shelf,wanted_sounds,out)=>return Err(NETWORK),
            never=translating.serve(out)=>match never {},
        };
        // An ended session takes this device's encryption keys, its kept
        // session and its drafts with it.
        if matches!(result, Err(SESSION)) {
            chat.vault.forget().await;
            crate::kept::forget(&chat.api.origin).await;
            crate::drafts::forget(&chat.api.origin).await;
        }
        // Losing the server takes what was kept of it. A sign-in that went
        // with it says when that failed; signing out tries again otherwise.
        if matches!(result, Err(ACCESS | KICKED | BANNED | SESSION))
            && retain(chat.dir.as_deref(), chat.cache.scope(), &[]).is_err()
            && matches!(result, Err(SESSION))
        {
            return Err(HISTORY_LEFT);
        }
        api.clone_from(&chat.api);
        match result? {
            Some(next) => {
                if next.server.id == chat.api.server {
                    selected = Some(chat.channel().to_owned());
                }
                let user = chat.cache.scope().user_id.clone();
                keys = chat.vault.carried().map(|locker| (user, locker));
                held = chat.held;
                api.server.clone_from(&next.server.id);
                data = next;
                // A security change signs in again: keep the new session.
                if keep && api.cookie != kept {
                    crate::kept::signed_in(api, keep).await;
                    kept = api.cookie.clone();
                }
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

fn load(dir: Option<&Path>, scope: Scope, playing: Playing) -> Cache {
    if scope.channel_id.is_empty() {
        return Cache::new(scope, CAPACITY).sparing(playing);
    }
    dir.and_then(|dir| Cache::load(dir, scope.clone(), CAPACITY).ok())
        .unwrap_or_else(|| Cache::new(scope, CAPACITY))
        .sparing(playing)
}

struct Chat<'a> {
    layout: Arc<crate::chat_ops::admin::order::Layout>,
    marks: unread::Marks,
    catchup: catchup::Catchup,
    vault: crate::e2ee::Vault,
    wallpaper: tokio::sync::watch::Sender<crate::images::wallpaper::Refresh>,
    /// The lost connection is back.
    back: tokio::sync::watch::Sender<()>,
    photos: mpsc::Sender<crate::images::Photo>,
    images: crate::images::Sender,
    api: Arc<Api>,
    cache: Cache,
    recent: VecDeque<Cache>,
    dir: Option<PathBuf>,
    out: &'a Output,
    ids: Vec<String>,
    servers: Vec<crate::ServerInfo>,
    /// The members' pictures asked for already.
    faces: HashSet<String>,
    save_at: Option<Instant>,
    authorized: bool,
    /// The connection is lost, or what the viewer sees could not be read
    /// again yet.
    offline: bool,
    recheck: recheck::Recheck,
    held: held::Held,
    /// The rail on screen while it holds less than `layout`.
    shown: Option<Arc<crate::chat_ops::admin::order::Layout>>,
}

/// Answers what a direct call asks the chat task, as the web's call key
/// source does (adapters/encryption.ts 24–37): the epoch an encrypted call
/// starts or goes on with, the one a plain call follows into encryption
/// with, the one a frame names, or whether a plain call may start. The view
/// a decision that locked the conversation leaves comes back; an ended
/// session ends the worker.
pub(crate) async fn answer_call(
    vault: &mut crate::e2ee::Vault,
    api: &Api,
    ask: crate::e2ee::CallKeys,
) -> ResultWire<Option<crate::social::View>> {
    use crate::e2ee::CallKeys;
    if vault.is_away() {
        // The call goes on with what it has and asks again.
        match ask {
            CallKeys::Start(_, _, reply)
            | CallKeys::Epoch(_, _, reply)
            | CallKeys::Follow(_, _, reply)
            | CallKeys::Lookup(.., reply) => _ = reply.send(Err(NETWORK)),
            CallKeys::Plain(_, _, reply) => _ = reply.send(Err(NETWORK)),
        }
        return Ok(None);
    }
    let (id, peer, reply, follow) = match ask {
        CallKeys::Start(id, peer, reply) | CallKeys::Epoch(id, peer, reply) => {
            (id, peer, reply, false)
        }
        CallKeys::Follow(id, peer, reply) => (id, peer, reply, true),
        CallKeys::Lookup(id, peer, named, reply) => {
            let result = vault.call_epoch(api, &id, &peer, named).await;
            let _ = reply.send(result.clone());
            return if matches!(result, Err(SESSION)) {
                Err(SESSION)
            } else {
                Ok(None)
            };
        }
        CallKeys::Plain(id, peer, reply) => {
            let result = if vault.plain_for(&id, &peer) {
                crate::social::plain_call(api, &vault.interlock(), &id, &peer).await
            } else {
                Err(crate::e2ee::PLAIN_REFUSED)
            };
            let _ = reply.send(result);
            return if matches!(result, Err(SESSION)) {
                Err(SESSION)
            } else {
                Ok(None)
            };
        }
    };
    let (result, locked) = if follow {
        vault.follow_call(api, &id, &peer).await
    } else {
        vault.call_keys(api, &id, &peer).await
    };
    let _ = reply.send(result.clone());
    if matches!(result, Err(SESSION)) {
        return Err(SESSION);
    }
    Ok(locked)
}
impl Chat<'_> {
    fn channel(&self) -> &str {
        &self.cache.scope().channel_id
    }

    async fn tell_call(&mut self, ask: crate::e2ee::CallKeys) -> ResultWire<()> {
        if let Some(locked) = answer_call(&mut self.vault, &self.api, ask).await? {
            self.out.emit(Event::Social(locked)).await;
        }
        Ok(())
    }

    /// Something waits for the lost connection: the next attempt is not put
    /// off any longer.
    fn hurry(&mut self, hub: &tokio::sync::Notify) {
        if self.recheck.waiting() {
            self.recheck.hurry();
        } else if self.recheck.room.is_none() {
            hub.notify_one();
        }
    }

    fn queue_media<'a>(
        &self,
        messages: impl DoubleEndedIterator<Item = &'a stellarr_cache::Message>,
    ) {
        for file in messages.rev().flat_map(|m| &m.attachments).take(64) {
            if let Some(path) = file.poster() {
                crate::images::queue_poster(&self.images, &path);
            }
        }
    }

    /// Activity covers and icons, from this server like any asset.
    fn queue_art(&self, library: &crate::chat_ops::activities::Library) {
        for path in library.art() {
            crate::images::queue(&self.images, path, false);
        }
    }

    async fn publish(&self) {
        if !self.authorized {
            return;
        }
        let messages = self.cache.snapshot();
        self.queue_media(messages.iter().map(AsRef::as_ref));
        let unread_from = self
            .marks
            .first_after(self.channel(), &messages)
            .map(str::to_owned);
        self.out
            .emit(Event::Snapshot {
                channel_id: self.channel().into(),
                messages,
                has_older: self.cache.older_cursor().is_some(),
                unread_from,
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
        if self.channel().is_empty() {
            if joined {
                self.out.emit(Event::Status("Live")).await;
            }
            return Ok(());
        }
        let before = self.cache.sync_cursor().map(str::to_owned);
        let result = self.refresh().await;
        let result = self.believed(result);
        if let Err(error @ (SESSION | ACCESS)) = result {
            return Err(error);
        }
        let first = !self.authorized && result.is_ok();
        self.authorized |= first;
        // A later page may fail after earlier changes were accepted. Preserve
        // both those changes and their cursor for the next recovery attempt.
        let changed = matches!(result, Ok(true)) || before.as_deref() != self.cache.sync_cursor();
        if changed || first {
            // Recover missed messages using the cache we already synchronized.
            let mut count = None;
            for m in self.cache.snapshot() {
                if let Some(n) = self.marks.loaded(&m) {
                    count = Some(n)
                }
            }
            if let Some(n) = count {
                self.out.emit(Event::Unread(self.channel().into(), n)).await;
            }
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

    /// A refused channel ends nothing while what the viewer sees is asked, or
    /// is to be asked once the connection is back: that answer says it, and a
    /// proxy may have given this one.
    fn believed<T>(&self, result: ResultWire<T>) -> ResultWire<T> {
        match result {
            Err(ACCESS) if self.offline || self.recheck.reading() => Err(NETWORK),
            result => result,
        }
    }

    /// Sends new keys. Where the server wants a fresh proof first, its steps
    /// come and the same request goes out again, as on the web; the proof
    /// gives a new session, which is the one to go on with from then on. A
    /// transfer would not outlive that, so none is asked for unless `idle`.
    async fn new_keys(
        &mut self,
        task: Task,
        idle: bool,
        commands: &mut mpsc::Receiver<Command>,
    ) -> ResultWire<(Report, Option<Api>)> {
        let mut done = self.vault.settings(&self.api, task.clone()).await;
        let mut session = None;
        if matches!(done, Err(SECOND_STEP)) && !idle {
            done = Err(TRANSFER_FIRST);
        } else if matches!(done, Err(SECOND_STEP)) {
            let proof = |on| Event::Social(View::Encryption(Report::Proof(on)));
            self.out.emit(proof(true)).await;
            match crate::auth::second_step(&self.api, commands, self.out).await {
                Ok(cookie) => {
                    let mut api = (*self.api).clone();
                    api.cookie = cookie;
                    done = self.vault.settings(&api, task).await;
                    session = Some(api);
                }
                Err(SESSION) => return Err(SESSION),
                // Not given: the refusal says what is missing.
                Err(_) => {}
            }
            self.out.emit(proof(false)).await;
        }
        match done {
            Ok(report) => Ok((report, session)),
            Err(SESSION) => Err(SESSION),
            Err(error) => Ok((Report::Error(error), session)),
        }
    }
    /// Reads the app again on a session that took the place of this one,
    /// which is the one to go on with also when that does not work right
    /// away.
    async fn go_on_with(&mut self, mut api: Api) -> ResultWire<Option<Bootstrap>> {
        let read = api.bootstrap().await;
        self.api = Arc::new(api);
        let data = read?;
        if data.user.id != self.cache.scope().user_id {
            return Err(ACCESS);
        }
        Ok(Some(data))
    }

    /// Goes on in the account's next server, as the open one was deleted.
    /// Nothing that was kept of it stays.
    async fn next_server(&mut self) -> ResultWire<Option<Bootstrap>> {
        crate::drafts::lose_server(&self.api.origin, &self.api.server);
        retain(self.dir.as_deref(), self.cache.scope(), &[]).map_err(|_| DISK_ERROR)?;
        let mut api = (*self.api).clone();
        api.server.clear();
        self.go_on_with(api).await
    }

    async fn older(&mut self) -> ResultWire<()> {
        if let Some(cursor) = self.cache.older_cursor().map(str::to_owned) {
            let page = self.api.history(self.channel(), Some(&cursor)).await;
            match self.believed(page) {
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
        attachments: Vec<String>,
    ) -> ResultWire<()> {
        let files = attachments.len() <= crate::chat_ops::MAX_ATTACHMENTS
            && attachments
                .iter()
                .enumerate()
                .all(|(i, file)| crate::http::valid_id(file) && !attachments[..i].contains(file))
            && (attachments.is_empty() || !matches!(mode, Compose::Edit(_)));
        if !self.ids.contains(&channel)
            || !files
            || matches!(&mode,Compose::Edit(target) if !self.own(&channel,target))
            || uuid::Uuid::parse_str(&id).is_err()
        {
            self.out.emit(Event::SendFailed(id, INVALID)).await;
            return Ok(());
        }
        let mut result = self
            .api
            .send(&channel, &content, &id, &mode, &attachments)
            .await;
        if result == Err(NETWORK) && !matches!(mode, Compose::Edit(_)) {
            result = self
                .api
                .send(&channel, &content, &id, &mode, &attachments)
                .await;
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
            // The reader's own removal is told twice; only this one says why.
            "ServerAccessRevoked" if data["kind"] == "banned" => Err(BANNED),
            "ServerAccessRevoked" => Err(KICKED),
            _ if self.channel().is_empty() || data["channelId"] != self.channel() => Ok(false),
            "MessageEmbedsUpdated" => {
                let Some(slot) = data["messageId"].as_str().and_then(|id| self.cache.get(id))
                else {
                    return Ok(false);
                };
                let Ok(embeds) =
                    serde_json::from_value::<Vec<stellarr_cache::Embed>>(data["embeds"].clone())
                else {
                    return Ok(false);
                };
                // No edit sequence in this event. Never restore cards for a
                // link removed by a newer edit, or resurrect an evicted row.
                if embeds == slot.embeds
                    || embeds.len() > 64
                    || slot.edited_at.is_some()
                        && embeds
                            .iter()
                            .any(|e| !previews::references(&slot.content, &e.url))
                {
                    return Ok(false);
                }
                let mut row = slot.clone();
                row.embeds = embeds;
                Ok(self.cache.metadata(row))
            }
            "PollUpdated" | "PollVoteChanged" => {
                let id = data["messageId"].as_str().ok_or(INVALID)?;
                let Some(mut message) = self.cache.get(id).cloned() else {
                    return Ok(false);
                };
                let poll = message.poll.as_mut().ok_or(INVALID)?;
                if name == "PollVoteChanged" {
                    poll.mine =
                        Some(serde_json::from_value(data["mine"].clone()).map_err(|_| INVALID)?);
                } else {
                    poll.voters =
                        serde_json::from_value(data["voters"].clone()).map_err(|_| INVALID)?;
                    poll.ended_at = data["endedAt"].as_str().map(str::to_owned);
                    for pair in data["answers"].as_array().ok_or(INVALID)? {
                        let answer = poll
                            .answers
                            .iter_mut()
                            .find(|a| pair["id"] == a.id)
                            .ok_or(INVALID)?;
                        answer.votes =
                            serde_json::from_value(pair["votes"].clone()).map_err(|_| INVALID)?;
                    }
                }
                Ok(self.cache.metadata(message))
            }
            "MessageCreated" | "MessageUpdated" => {
                let mut message: Message = serde_json::from_value(data).map_err(|_| INVALID)?;
                if let Some(old) = self.cache.get(&message.id) {
                    for r in &mut message.reactions {
                        r.mine = old.reactions.iter().any(|v| v.emoji == r.emoji && v.mine);
                    }
                }
                if self
                    .cache
                    .get(&message.id)
                    .is_some_and(|old| old.edited_at == message.edited_at)
                {
                    return Ok(self.cache.metadata(message));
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

    /// What runs on a voice channel changed. The rail marks the channel at
    /// once, whichever room is open and whether or not it can be read.
    async fn activity_told(&mut self, data: &Value) {
        let Some((channel, live)) = crate::chat_ops::activities::told(data) else {
            return;
        };
        if let Some(path) = live.as_ref().and_then(|l| l.icon.as_deref()) {
            crate::images::queue(&self.images, path, false);
        }
        self.catchup.told(&channel, &live);
        self.out.emit(Event::RunningChanged(channel, live)).await;
    }

    async fn event(&mut self, name: &str, data: Value, joined: bool) -> ResultWire<()> {
        // Told of every server, not only the one shown.
        if name == "ServerAccessRevoked"
            && let Some(server) = data["serverId"].as_str()
        {
            crate::drafts::lose_server(&self.api.origin, server);
            self.unlist_server(server).await;
        }
        if data
            .get("serverId")
            .is_some_and(|id| id != &self.api.server)
        {
            return Ok(());
        }
        // Detached threads can contain messages older than the channel cache.
        if self.authorized
            && matches!(
                name,
                "MessageReactionChanged"
                    | "PollUpdated"
                    | "PollVoteChanged"
                    | "MessageEmbedsUpdated"
            )
            && data["channelId"] == self.channel()
            && let Some(id) = data["messageId"].as_str()
        {
            self.out
                .emit(Event::ThreadMetadata(self.channel().into(), id.into()))
                .await;
        }
        if self.authorized
            && let Some(channel) = data["channelId"].as_str()
            && self.ids.iter().any(|id| id == channel)
            && let Some(change) = crate::chat_ops::ThreadChange::of(name, &data)
        {
            // A list on its way may not know of this yet, and what is left of
            // a thread after a deletion only a new list says.
            let gone = matches!(change, crate::chat_ops::ThreadChange::Removed(_));
            if gone || self.catchup.reading_threads(channel) {
                self.catchup.add(catchup::Ask::Threads(channel.into()));
            }
            self.out
                .emit(Event::ThreadChanged(channel.into(), change))
                .await;
        }
        match name {
            "TypingChanged" => {
                if joined
                    && self.authorized
                    && let Some(n) =
                        typing::notice(&data, self.channel(), &self.cache.scope().user_id)
                {
                    self.out.emit(Event::Typing(n)).await;
                }
                // A bot that a private conversation is with writes in it.
                if self.authorized
                    && let Some(talk) = &self.vault.opened
                    && let Some(n) = typing::notice(&data, talk, &self.cache.scope().user_id)
                {
                    self.out.emit(Event::Typing(n)).await;
                }
                return Ok(());
            }
            "EncryptionAccountChanged" => {
                // Self echoes carry no IDs. Bound the time an open session
                // can wait for confirmation before revoking its keys.
                match tokio::time::timeout(
                    Duration::from_millis(500),
                    self.vault.sync_account(&self.api),
                )
                .await
                {
                    Ok(Ok(false)) => {}
                    Ok(Err(SESSION)) => return Err(SESSION),
                    _ => self.out.emit(Event::Social(self.vault.invalidate())).await,
                }
                return Ok(());
            }
            "DirectEncryptionChanged"
            | "DirectEncryptionEpochCreated"
            | "DirectEncryptionKeysChanged" => {
                if let Some(view) = self.vault.changed(&self.api, name, &data).await {
                    self.out.emit(Event::Social(view)).await;
                }
                return Ok(());
            }
            "DirectMessageCreated" => {
                if let Ok(mut message) = serde_json::from_value::<crate::social::Message>(data) {
                    if message.encrypted.is_some() {
                        self.vault.seen_on(&message.channel_id)
                    }
                    // Only the conversation on screen shows more than its
                    // newest message.
                    if self.vault.opened.as_ref() == Some(&message.channel_id) {
                        self.vault.present(&mut message);
                    } else {
                        self.vault.present_newest(&mut message);
                    }
                    self.out.emit(Event::Direct(message)).await;
                }
                return Ok(());
            }
            "VoiceParticipantChanged" => {
                if let Ok(state) = serde_json::from_value(data) {
                    self.out
                        .emit(Event::Voice(crate::voice::Update::Roster(state)))
                        .await;
                }
                return Ok(());
            }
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
                if let Ok(member) = serde_json::from_value::<crate::Member>(data) {
                    if let Some(path) = &member.avatar_url {
                        crate::images::queue(&self.images, path, true);
                    }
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
            "ChannelReadChanged" | "MessageCreated" | "MessageDeleted" => {
                if let Some(id) = data["channelId"].as_str()
                    && self.ids.iter().any(|c| c == id)
                {
                    if name == "MessageCreated"
                        && joined
                        && self.authorized
                        && let Some(post) =
                            crate::attention::Post::live(&data, &self.cache.scope().user_id)
                    {
                        self.out.emit(Event::Post(post)).await;
                    }
                    match name {
                        "MessageCreated" => {
                            self.catchup
                                .created(data["id"].as_str().unwrap_or_default());
                        }
                        "MessageDeleted" => {
                            self.catchup
                                .deleted(data["messageId"].as_str().unwrap_or_default());
                        }
                        _ => {}
                    }
                    let count = match name {
                        "ChannelReadChanged" => data["lastReadAt"]
                            .as_str()
                            .and_then(|at| self.marks.read(id, at)),
                        "MessageDeleted" => data["messageId"]
                            .as_str()
                            .and_then(|key| self.marks.delete(id, key)),
                        _ => (|| {
                            self.marks.arrived(
                                id,
                                data["id"].as_str()?,
                                data["author"]["id"].as_str()?,
                                data["createdAt"].as_str()?,
                            )
                        })(),
                    };
                    // Another session moved the open channel's mark, so the
                    // unread line moves with it, as the web's does.
                    let moved =
                        name == "ChannelReadChanged" && count.is_some() && id == self.channel();
                    if let Some(n) = count {
                        self.out.emit(Event::Unread(id.into(), n)).await;
                    }
                    if name == "ChannelReadChanged" {
                        self.out.emit(Event::Read(id.into())).await;
                    }
                    if moved {
                        self.publish().await;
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
        let oldest = self.cache.snapshot().first().map(|m| m.id.clone());
        let mut cursor = None;
        let mut changed = false;
        for _ in 0..=CAPACITY / 50 {
            match self.api.history(self.channel(), cursor.as_deref()).await {
                Ok(page) => {
                    let done = page.messages.iter().any(|m| Some(&m.id) == oldest.as_ref());
                    let next = page.next_cursor.clone();
                    changed |= self.cache.merge_view(page);
                    if done || next.is_none() || next == cursor {
                        break;
                    }
                    cursor = next;
                }
                Err(e @ (ACCESS | SESSION)) => return Err(e),
                Err(e) => {
                    self.out.emit(Event::Error(e)).await;
                    break;
                }
            }
        }
        if changed {
            self.changed().await;
        }
        Ok(())
    }

    /// Asks for what an outage may have changed in private messages, as the
    /// hub does not repeat its events: the account and the open
    /// conversation's keys, then the lists. Nothing private is sent, sealed
    /// or not, before all of it came, and consent to send plaintext is never
    /// reused when a protected conversation was switched off meanwhile.
    async fn resume_direct(&mut self) -> ResultWire<()> {
        use crate::social::{self, View};
        if let Some(view) = self.vault.returned(&self.api).await? {
            self.out.emit(Event::Social(view)).await;
        }
        if let Some(id) = self.vault.opened.clone() {
            let view = match social::state(&self.api).await {
                Ok(mut list) => {
                    self.vault.take_list(&mut list);
                    View::Back(list)
                }
                Err(error) if error == SESSION || crate::http::lost(error) => return Err(error),
                Err(_) => {
                    self.vault.protect(&id);
                    View::Changed(id, None)
                }
            };
            view.queue_images(&self.images);
            self.out.emit(Event::Social(view)).await;
        }
        self.vault.back();
        Ok(())
    }

    async fn listen(
        &mut self,
        commands: &mut mpsc::Receiver<Command>,
        emoji: tokio::sync::watch::Sender<()>,
        call_keys: &mut mpsc::Receiver<crate::e2ee::CallKeys>,
        own: &mut presence::Own,
        saves: &mut crate::chat_ops::saves::Jobs,
    ) -> ResultWire<Option<Bootstrap>> {
        use crate::chat_ops::{self, Finished, Op, ResultView, saves::Step};
        use crate::social;
        let mut direct: Option<social::Transfer> = None;
        // A read marker also emits SocialChanged. Coalesce bursts without
        // resetting an open room or blocking the socket on a slow snapshot.
        let mut changes = crate::live::Changes::default();
        let mut notify_at = None;
        // When the bots of the channel are read again.
        let mut bots_at = None;
        let mut roster_due = true;
        let mut roster = None;
        let mut reads = VecDeque::<crate::live::Read>::new();
        let mut reading = None;
        let mut receipts = VecDeque::<String>::new();
        let mut receipt = None;
        // The status line being saved, and the one written meanwhile.
        let mut status = None;
        let mut next_status = None::<String>;
        let mut social_dirty = true;
        let mut badge_due = true;
        let mut badge = None;
        let mut snapshot = None;
        let mut newest = None;
        let (activity, mut activity_events) = mpsc::channel(4);
        let mut transfer: Option<chat_ops::Transfer> = None;
        // The composer's chips upload side by side, apart from the one
        // transfer above, and outlive a change of channel as on the web.
        let mut uploads = chat_ops::uploads::Jobs::<_, chat_ops::Attachment>::default();
        // The files of private messages, the same way.
        let mut private = social::attach::Uploads::default();
        let mut chip_clock = tokio::time::interval(Duration::from_millis(120));
        chip_clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut listing = chat_ops::activities::listing::Listing::default();
        let mut last_typing = typing::Throttle::default();
        let socket::Mailbox {
            select,
            typing,
            hurry,
            mut updates,
        } = socket::start(self.api.clone(), self.channel().into(), own.connect());
        let mut rehydrate = !self.cache.is_empty();
        let mut joined = false;
        // An update of the hub's that the worker gives itself, ahead of those
        // that wait, and what was taken from the hub already.
        let mut replay = None;
        let mut pending = VecDeque::new();
        // The hub was away: what it did not say is read again.
        let mut missed = false;
        // What every channel is read for starts once a connection.
        let mut counted = false;
        let period = Duration::from_secs(30);
        let mut repair = interval_at(Instant::now() + period, period);
        repair.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        self.recheck.settled();
        self.reconcile(false).await?;
        loop {
            if !self.offline {
                for ask in self.held.calls() {
                    self.tell_call(ask).await?;
                }
            }
            if social_dirty && snapshot.is_none() {
                social_dirty = false;
                let api = self.api.clone();
                snapshot = Some(Beside::ask(async move {
                    tokio::time::sleep(Duration::from_millis(180)).await;
                    social::state(&api).await
                }));
            }
            if roster_due && roster.is_none() && !self.offline {
                roster_due = false;
                let api = self.api.clone();
                roster = Some(Beside::ask(async move {
                    let url = format!("{}/api/bots/roster", api.origin);
                    crate::http::read::<Vec<crate::RosterBot>>(api.session(api.client.get(url)))
                        .await
                }));
            }
            if badge_due && badge.is_none() {
                badge_due = false;
                badge = Some(Beside::ask(crate::badge::read(self.api.clone())));
            }
            if newest.is_none()
                && let Some(wanted) = self.vault.next_newest()
            {
                newest = Some(Beside::ask(wanted.fetch(self.api.clone())));
            }
            if reading.is_none()
                && let Some(read) = reads.pop_front()
            {
                let api = self.api.clone();
                let scope = self.cache.scope().clone();
                reading = Some(Beside::ask(async move {
                    let result = read.fetch(&api, &scope).await;
                    (read, result)
                }));
            }
            if receipt.is_none()
                && let Some(id) = receipts.pop_front()
            {
                let api = self.api.clone();
                receipt = Some(Beside::ask(async move {
                    let result = api.mark_read(&id).await;
                    (id, result)
                }));
            }
            if status.is_none()
                && let Some(text) = next_status.take()
            {
                let api = self.api.clone();
                status = Some(Beside::ask(async move { api.save_status(&text).await }));
            }
            self.catchup.send(&self.api, &self.marks);
            let save_at = self.save_at;
            let command = tokio::select! {
                // Honor queued revocations and cancellation before promoting a
                // completed upload to a non-cancellable message submission.
                biased;
                _ = repair.tick(), if transfer.is_none() && direct.is_none()
                    && !self.recheck.waiting() && !self.recheck.reading() => {
                    self.reconcile(joined).await?;
                    if joined { self.catchup.retry(); }
                    continue;
                }
                _ = sleep_until(save_at.unwrap_or_else(Instant::now)), if save_at.is_some() => {
                    self.save().await;
                    continue;
                }
                _ = sleep_until(notify_at.unwrap_or_else(Instant::now)), if notify_at.is_some() => {
                    notify_at = None;
                    if changes.emoji { emoji.send_replace(()); }
                    self.out.emit(Event::Changed(std::mem::take(&mut changes))).await;
                    continue;
                }
                // A change of access also invalidates the bot list. Wait for
                // the new layout before asking for commands in the open room.
                // A failed check is replayed as Retrying and clears the timer.
                _ = sleep_until(bots_at.unwrap_or_else(Instant::now)), if bots_at.is_some()
                    && !self.offline && !self.recheck.reading() && !self.recheck.waiting()
                    && !matches!(replay, Some(Update::Retrying)) => {
                    bots_at = None;
                    changes.commands = true;
                    roster_due = true;
                    notify_at.get_or_insert_with(Instant::now);
                    continue;
                }
                _ = sleep_until(self.recheck.next().unwrap_or_else(Instant::now)), if self.recheck.waiting() => {
                    self.recheck.begin(&self.api);
                    continue;
                }
                answer = self.recheck.answer(), if self.recheck.reading() => {
                    let mut data = match answer {
                        Ok(data) => data,
                        Err(error) if crate::http::refusal(error) => return Err(error),
                        Err(_) => {
                            if let Some(sure) = self.recheck.sure.take() { self.withhold(&sure).await; }
                            replay = Some(self.recheck.lost());
                            continue;
                        }
                    };
                    self.recheck.sure = None;
                    if self.refresh_layout(&mut data).await? { return Ok(Some(data)); }
                    let back = self.offline;
                    if back {
                        match self.resume_direct().await {
                            Ok(()) => (self.offline, missed) = (false, true),
                            Err(SESSION) => return Err(SESSION),
                            Err(_) => {
                                replay = Some(self.recheck.lost());
                                continue;
                            }
                        }
                    }
                    self.recheck.settled();
                    if self.leave_lost_room(&select)? {
                        // The empty subscription's own answer goes on from here.
                        transfer = None;
                        joined = false;
                    } else if back {
                        replay = self.recheck.room.clone().map(Update::Joined);
                    }
                    if let Some(heard) = self.recheck.heard.take() { replay = Some(heard); }
                    continue;
                }
                // What the hub says while the server is asked waits for the
                // answer, which may be older.
                update = async {
                    match replay.take().or_else(|| pending.pop_front()) {
                        Some(update) => Some(update),
                        None => updates.recv().await,
                    }
                }, if !self.recheck.reading() => {
                    let update = update.ok_or(NETWORK)?;
                    if let Update::Event(name, data) = &update
                        && !self.recheck.waiting()
                    {
                        badge_due |= crate::badge::stirred(name);
                        if let Some(entry) = crate::attention::Entry::heard(name, data) {
                            self.out.emit(Event::Entry(entry)).await;
                        }
                    }
                    if let Update::Event(name, data) = &update
                        && crate::live::bots_changed(self.cache.scope(), name, data)
                    {
                        bots_at.get_or_insert_with(|| Instant::now() + crate::live::spread());
                    }
                    match update {
                        Update::Joined(channel) if channel == self.channel() => {
                            self.recheck.room = Some(channel.clone());
                            if self.offline {
                                self.recheck.begin(&self.api);
                                continue;
                            }
                            if std::mem::take(&mut missed) {
                                self.wallpaper.send_replace(crate::images::wallpaper::Refresh::Account);
                                self.back.send_replace(());
                                changes = crate::live::Changes::all();
                                roster_due = true;
                                notify_at = Some(Instant::now());
                            }
                            if !counted {
                                counted = true;
                                self.catchup.start(&self.ids, &channel);
                                // Nobody told of what changed since the app
                                // was read, before the hub was there.
                                if self.recheck.stale() { self.recheck.begin(&self.api); }
                            }
                            joined = true;
                            social_dirty=true;
                            badge_due = true;
                            if rehydrate && !channel.is_empty() { self.rehydrate().await?; }
                            self.reconcile(true).await?;
                        }
                        Update::Retrying => {
                            let hub = self.recheck.disconnected();
                            self.catchup.stop();
                            counted = false;
                            reads.clear();
                            reading = None;
                            notify_at = None;
                            bots_at = None;
                            roster = None;
                            roster_due = true;
                            snapshot = None;
                            social_dirty = false;
                            badge = None;
                            badge_due = false;
                            self.vault.away();
                            self.offline = true;
                            if !hub { own.disconnected(); }
                            if direct.take().is_some() {
                                self.out.emit(Event::Social(View::Error("Utracono połączenie. Transfer przerwany."))).await;
                            }
                            if transfer.take().is_some(){
                                self.out.emit(Event::Chat(self.channel().into(), ResultView::Error("Utracono połączenie. Transfer przerwany."))).await;
                            }
                            rehydrate=true;
                            joined = false;
                            self.out.emit(Event::Status("Reconnecting")).await;
                            for view in self.held.refused() {
                                self.out.emit(Event::Social(view)).await;
                            }
                            for ask in self.held.calls() {
                                self.tell_call(ask).await?;
                            }
                        }
                        Update::End(error) => return Err(error),
                        Update::Event(name,data) if navigation::handles(&name) => {
                            if let Some(sure) = self.navigation_event(&name, data).await {
                                if self.recheck.waiting() {
                                    self.withhold(&sure).await;
                                } else {
                                    self.recheck.doubt(sure);
                                    if !self.offline {
                                        // One read answers for a burst.
                                        while let Ok(update) = updates.try_recv() { pending.push_back(update); }
                                        pending.retain(|update| !navigation::covered(update));
                                        self.recheck.begin(&self.api);
                                    }
                                }
                            }
                        }
                        // Told on every connection of the account, also when
                        // the server deleted is the open one: the next opens.
                        Update::Event(name, data) if name == "ServerListChanged" => {
                            if !self.server_listed(&data).await {
                                if direct.take().is_some() {
                                    self.out.emit(Event::Social(View::Error(social::STOPPED))).await;
                                }
                                return self.next_server().await;
                            }
                        }
                        // Everything is read anew after the next answer. Only
                        // the end of the viewer's access or of this device's
                        // keys does not wait.
                        Update::Event(name, _) if self.recheck.waiting()
                            && !matches!(name.as_str(), "SessionEnded" | "ServerAccessRevoked" | "ServerMemberRemoved" | "EncryptionAccountChanged") => {}
                        // Nobody told of this channel: it is asked about
                        // before the event is taken.
                        Update::Event(name, data) if self.recheck.unknown(&self.layout, &name, &data) => {
                            self.recheck.heard = Some(Update::Event(name, data));
                            self.recheck.begin(&self.api);
                        }
                        Update::Event(name,_) if name=="SocialChanged"=>social_dirty=true,
                        Update::Event(name,data) if name=="PresenceChanged"
                            && data["userId"]==self.cache.scope().user_id
                            && !data["presence"].as_str().is_some_and(|p|own.heard(p))=>{}
                        // A scheduled message's row goes on at once and in
                        // order: the author's list takes it instead of being
                        // read again.
                        Update::Event(name,data) if crate::live::QUEUED.contains(&name.as_str())=>{
                            if let Some(change)=crate::live::Queued::heard(&name,&data){
                                self.out.emit(Event::Scheduled(change)).await;
                            }
                        }
                        // How a command the reader gave ended, in any channel.
                        Update::Event(name,data) if name=="CommandFinished"=>{
                            if let Some(heard)=crate::live::Heard::of(&name,&data){
                                self.out.emit(Event::Heard(heard)).await;
                            }
                        }
                        Update::Event(name,data) if changes.record(self.cache.scope(),&name,&data)=>{
                            if let Some(heard)=crate::live::Heard::of(&name,&data){
                                self.out.emit(Event::Heard(heard)).await;
                            }
                            // The lists open now are read again a little
                            // later. The rail's mark does not wait for that.
                            if name=="VoiceActivityChanged" {
                                self.activity_told(&data).await;
                            }
                            notify_at.get_or_insert_with(||Instant::now()+Duration::from_millis(120));
                        }
                        Update::Event(name,data)=>self.event(&name,data,joined).await?,
                        _ => {}
                    }
                    continue;
                }
                Some(event) = activity_events.recv() => {
                    self.out.emit(event).await;
                    continue;
                }
                done = async { uploads.finished().await }, if uploads.busy() => {
                    let Some((channel, chip, sent, result)) = done else { continue };
                    let view = match result {
                        Ok(file) => {
                            // The last count, so even a file that went out
                            // between two looks reports its bytes.
                            let total = file.size;
                            self.out.emit(Event::Chat(channel.clone(), ResultView::ChipProgress { chip, sent, total })).await;
                            ResultView::ChipReady { chip, file: Box::new(file) }
                        }
                        Err(refusal) => ResultView::ChipFailed { chip, refusal },
                    };
                    self.out.emit(Event::Chat(channel, view)).await;
                    continue;
                }
                done = saves.finished(), if saves.busy() => {
                    let Some((file, result)) = done else { continue };
                    let step = match result {
                        Ok(path) => Step::Saved(path),
                        Err(SESSION) => return Err(SESSION),
                        Err(ACCESS) => Step::Failed("Brak dostępu do pliku."),
                        Err(reason) => Step::Failed(reason),
                    };
                    self.out.emit(Event::Saving(file, step)).await;
                    continue;
                }
                done = async { private.finished().await }, if private.busy() => {
                    if let Some(done) = done {
                        let view = done.keep(&mut self.vault);
                        self.out.emit(Event::Social(view)).await;
                    }
                    continue;
                }
                _ = chip_clock.tick(), if uploads.busy() || private.busy() || saves.busy() => {
                    for (channel, chip, sent, total) in uploads.progress() {
                        self.out.emit(Event::Chat(channel, ResultView::ChipProgress { chip, sent, total })).await;
                    }
                    for view in private.progress() {
                        self.out.emit(Event::Social(view)).await;
                    }
                    for (file, step) in saves.progress() {
                        self.out.emit(Event::Saving(file, step)).await;
                    }
                    continue;
                }
                Some(ask) = call_keys.recv() => {
                    if self.offline && ask.starts() {
                        self.held.call(ask);
                        self.hurry(&hurry);
                    } else {
                        self.tell_call(ask).await?;
                    }
                    continue;
                }
                command = self.held.next(self.offline, commands) => command,
                Some(answer) = self.catchup.answer() => {
                    if let Some(event) = self.catchup.take(&mut self.marks, answer)? {
                        if let Event::Running(all) = &event {
                            for path in all.values().filter_map(|l| l.icon.as_deref()) {
                                crate::images::queue(&self.images, path, false);
                            }
                        }
                        self.out.emit(event).await;
                    }
                    continue;
                }
                (read,result)=async {reading.as_mut().unwrap().await}, if reading.is_some()=>{
                    reading=None;
                    if matches!(result,Err(SESSION)){return Err(SESSION)}
                    if read.matches(self.cache.scope()) && !reads.contains(&read) {
                        if let Ok(crate::live::Page::Activities(library)) = &result {
                            self.queue_art(library);
                        }
                        self.out.emit(Event::Refreshed(Box::new((read,result)))).await;
                    }
                    continue;
                }
                (id, view) = listing.answer() => {
                    let view = view?;
                    if let chat_ops::activities::View::Catalogue(_, library) = &view {
                        self.queue_art(library);
                    }
                    self.out.emit(Event::Chat(id, ResultView::Activity(Box::new(view)))).await;
                    continue;
                }
                result=async {status.as_mut().unwrap().await}, if status.is_some()=>{
                    status=None;
                    match result{
                        Ok(text)=>self.out.emit(Event::CustomStatus(text)).await,
                        Err(SESSION)=>return Err(SESSION),
                        // The panel keeps what was written, ready to be saved
                        // again, and says nothing more, as on the web.
                        Err(_)=>{}
                    }
                    continue;
                }
                (id,result)=async {receipt.as_mut().unwrap().await}, if receipt.is_some()=>{
                    receipt=None;
                    match result {
                        Ok(at)=>if let Some(n)=self.marks.read(&id,&at) {
                            self.out.emit(Event::Unread(id,n)).await;
                        },
                        Err(SESSION)=>return Err(SESSION),
                        // The local mark stays, as on the web. The next
                        // receipt or bootstrap reconciles it.
                        Err(_)=>{}
                    }
                    continue;
                }
                result=async {roster.as_mut().unwrap().await}, if roster.is_some()=>{
                    roster=None;
                    // Older servers have no roster route. Nothing here should
                    // prevent use of the room or replace a human member.
                    if !roster_due && let Ok(bots) = result {
                        self.out.emit(Event::RosterBots(bots)).await;
                    }
                    continue;
                }
                result=async {badge.as_mut().unwrap().await}, if badge.is_some()=>{
                    badge=None;
                    match result{
                        Ok(count)=>self.out.emit(Event::Badge(count)).await,
                        Err(SESSION)=>return Err(SESSION),
                        // The next change or a look at the window asks again.
                        Err(_)=>{}
                    }
                    continue;
                }
                result=async {snapshot.as_mut().unwrap().await}, if snapshot.is_some()=>{
                    snapshot=None;
                    match result{
                        Ok(mut list)=>{
                            self.vault.take_list(&mut list);
                            self.recheck.asked.extend(list.conversations.iter().map(|c| c.id.clone()));
                            let view=View::Sync(list);
                            view.queue_images(&self.images);
                            self.out.emit(Event::Social(view)).await;
                        }
                        Err(SESSION)=>return Err(SESSION),
                        Err(_)=>{}
                    }
                    continue;
                }
                found=async {newest.as_mut().unwrap().await}, if newest.is_some()=>{
                    newest=None;
                    match found{
                        Ok(found)=>{
                            let me=&self.cache.scope().user_id;
                            if let Some(message)=self.vault.open_newest(me,found).await{
                                self.out.emit(Event::Social(View::Newest(message))).await;
                            }
                        }
                        Err(SESSION)=>return Err(SESSION),
                        // It stays sealed in the rail until the next sign-in
                        // or connection, or until its conversation is opened.
                        Err(_)=>{}
                    }
                    continue;
                }
                result=async {direct.as_mut().unwrap().await}, if direct.is_some()=>{
                    direct=None;
                    // Commit the encrypted message only after pending key
                    // events and cancellation have had a chance to run.
                    let result=match result {
                        Ok(post)=>post.send(&self.api,&mut self.vault,&self.cache.scope().user_id).await,
                        Err(error)=>Err(error),
                    };
                    let view=match result {
                        Ok(view)=>view,
                        Err(SESSION)=>return Err(SESSION),
                        Err(ACCESS)=>View::Error("Brak dostępu do pliku."),
                        Err(error)=>View::Error(error),
                    };
                    view.queue_images(&self.images);
                    self.out.emit(Event::Social(view)).await;
                    continue;
                }
                result=async {transfer.as_mut().unwrap().await}, if transfer.is_some()=>{
                    transfer=None;
                    let id=self.channel().to_owned();
                    match result {
                        Ok(Finished::Uploaded(post)) => {
                            self.out.emit(Event::Chat(id.clone(), ResultView::Posting)).await;
                            Some(Command::Chat(id, Op::RetryUpload(post)))
                        }
                        Ok(Finished::Scheduled(post)) => {
                            self.out.emit(Event::Chat(id.clone(), ResultView::Posting)).await;
                            Some(Command::Chat(id, Op::Agenda(chat_ops::agenda::Request::Queue(post))))
                        }
                        Ok(Finished::Memo(clip))=>{
                            self.out.emit(Event::Chat(id,ResultView::Memo(clip))).await;
                            continue;
                        }
                        Err(SESSION) => return Err(SESSION),
                        Err(error) => {
                            let reason = if error == ACCESS {"Brak dostępu do pliku."} else {error};
                            self.out.emit(Event::Chat(id, ResultView::Error(reason))).await;
                            continue;
                        }
                    }
                }
            };
            match command {
                None => return Ok(None),
                Some(Command::Server(id)) if self.servers.iter().any(|s| s.id == id) => {
                    // A switch with the session alive is a leave like any
                    // other, so its receipt goes out before the old session.
                    if let Some(pending) = receipt.take() {
                        let _ = pending.await;
                    }
                    for channel in receipts.drain(..) {
                        let _ = self.api.mark_read(&channel).await;
                    }
                    // What is on its way goes on until the other server is
                    // open: one that does not open ends nothing here.
                    let mut api = (*self.api).clone();
                    api.server = id;
                    match api.bootstrap().await {
                        Ok(data) if data.user.id == self.cache.scope().user_id => {
                            // Discard the old server's optional local transcript before switching.
                            if retain(self.dir.as_deref(), self.cache.scope(), &[]).is_err() {
                                return Err(DISK_ERROR);
                            }
                            if direct.take().is_some() {
                                self.out
                                    .emit(Event::Social(View::Error(social::STOPPED)))
                                    .await;
                            }
                            return Ok(Some(data));
                        }
                        Err(SESSION) => return Err(SESSION),
                        _ => self.out.emit(Event::SwitchFailed).await,
                    }
                }
                // It went from the list as it was chosen.
                Some(Command::Server(_)) => self.out.emit(Event::SwitchFailed).await,
                // The window is back in front. A server that tells of no new
                // channel is asked, as one may have been made in a browser.
                Some(Command::Badge) => {
                    badge_due = true;
                    if !self.offline && self.recheck.stale() {
                        self.recheck.begin(&self.api);
                    }
                }
                Some(Command::Refresh(batch)) => {
                    if !self.offline {
                        for read in batch {
                            if reads.len() < 12
                                && read.matches(self.cache.scope())
                                && !reads.contains(&read)
                            {
                                reads.push_back(read);
                            }
                        }
                    }
                }
                Some(Command::Language(change)) => {
                    let result = crate::language::execute(&self.api, change).await;
                    if result == Err(SESSION) {
                        return Err(SESSION);
                    }
                    self.out.emit(Event::Language(change, result)).await;
                }
                Some(Command::Translation(choice)) => {
                    let result = crate::translation::save(&self.api, choice).await;
                    if result == Err(SESSION) {
                        return Err(SESSION);
                    }
                    let update = crate::translation::Update::Saved(choice, result.is_ok());
                    self.out.emit(Event::Translation(update)).await;
                }
                Some(Command::Appearance(change)) => {
                    let result = chat_ops::appearance::save(&self.api, &change).await;
                    if result == Err(SESSION) {
                        return Err(SESSION);
                    }
                    self.out.emit(Event::Appearance(result)).await;
                }
                Some(Command::Photo(photo)) => {
                    if let Err(error) = self.photos.try_send(photo) {
                        let photo = error.into_inner();
                        let failed = crate::images::PhotoResult::Failed(photo.want);
                        self.out.emit(Event::Photo(photo.source, failed)).await;
                    }
                }
                Some(Command::MarkDirect(id)) => {
                    if let Err(SESSION) = crate::social::run(
                        &self.api,
                        crate::social::Op::Mark(id),
                        &mut self.vault,
                        &self.cache.scope().user_id,
                    )
                    .await
                    {
                        return Err(SESSION);
                    }
                }
                Some(Command::Social(social::Op::CancelTransfer)) => {
                    if self.held.cancel() || direct.take().is_some() {
                        self.out
                            .emit(Event::Social(View::Error(social::STOPPED)))
                            .await;
                    }
                }
                Some(Command::Social(social::Op::Detach(file))) => {
                    self.held.detach(&file);
                    private.cancel(&file);
                    self.vault.drop_upload(&file);
                }
                Some(Command::StopSave(file)) => {
                    if self.held.unsave(&file) || saves.stop(&file) {
                        self.out.emit(Event::Saving(file, Step::Stopped)).await;
                    }
                }
                Some(Command::Social(op)) if self.offline => {
                    self.held.add(op);
                    self.hurry(&hurry);
                }
                Some(Command::Social(social::Op::Attach {
                    conversation,
                    peer,
                    file,
                    sealed,
                })) => {
                    let id = file.id.clone();
                    let place = [conversation, peer];
                    let api = self.api.clone();
                    if let Some(told) = private.start(api, &self.vault, place, file, sealed) {
                        self.out.emit(Event::Social(View::Upload(id, told))).await;
                    }
                }
                Some(Command::Social(social::Op::Play(file))) => {
                    // As many as are pressed at once, beside everything else.
                    let started = crate::media::fetch::spawn_private(
                        self.api.clone(),
                        self.vault.shelf.clone(),
                        *file,
                        activity.clone(),
                    );
                    self.out.emit(Event::Social(View::Media(started))).await;
                }
                Some(Command::Social(op)) if op.saves().is_some() => {
                    let file = op.saves().unwrap_or_default();
                    if let Err(reason) = social::save(self.api.clone(), op, &self.vault, saves) {
                        self.out
                            .emit(Event::Saving(file, Step::Failed(reason)))
                            .await;
                    }
                }
                Some(Command::Social(op)) if op.is_transfer() => {
                    if direct.is_some() {
                        self.out
                            .emit(Event::Social(View::Error("Trwa już transfer pliku.")))
                            .await;
                    } else {
                        match social::transfer(self.api.clone(), op, &self.vault) {
                            Ok(job) => direct = Some(job),
                            Err(error) => self.out.emit(Event::Social(View::Error(error))).await,
                        }
                    }
                }
                Some(Command::Social(social::Op::Encryption(
                    task @ (Task::Replace(..) | Task::Reset(..)),
                ))) => {
                    if snapshot.take().is_some() {
                        social_dirty = true;
                    }
                    let idle = direct.is_none() && transfer.is_none();
                    let (report, session) = self.new_keys(task, idle, commands).await?;
                    self.out.emit(Event::Social(View::Encryption(report))).await;
                    if let Some(api) = session {
                        return self.go_on_with(api).await;
                    }
                }
                Some(Command::Social(op)) => {
                    // A snapshot started before an explicit operation must not
                    // supersede its newer state.
                    if snapshot.take().is_some() {
                        social_dirty = true;
                    }
                    let view = match social::run(
                        &self.api,
                        op,
                        &mut self.vault,
                        &self.cache.scope().user_id,
                    )
                    .await
                    {
                        Ok(view) => view,
                        Err(SESSION) => return Err(SESSION),
                        Err(ACCESS) => View::Error("Brak dostępu do tej rozmowy."),
                        Err(error) => View::Error(error),
                    };
                    // Explicit picker open advances the catalog independently of
                    // the private composer, search query or chosen shortcode.
                    if matches!(view, View::Emoji(_)) {
                        emoji.send_replace(());
                    }
                    view.queue_images(&self.images);
                    self.out.emit(Event::Social(view)).await;
                }
                Some(Command::Chat(id, Op::Security(task)))
                    if task.restarts_session() && self.authorized && id == self.channel() =>
                {
                    if direct.is_some() || transfer.is_some() {
                        self.out
                            .emit(Event::Chat(id, ResultView::Error(TRANSFER_FIRST)))
                            .await;
                        continue;
                    }
                    let outcome =
                        crate::auth::change_security(task, &self.api, commands, self.out).await;
                    if let Some(cookie) = outcome.cookie {
                        let mut api = (*self.api).clone();
                        api.cookie = cookie;
                        // Say what the change came to before the scene is
                        // rebuilt on the new session.
                        let view = match outcome.result {
                            Ok(message) => chat_ops::security::page(&api, message).await,
                            Err(error) => {
                                self.out.emit(Event::EnrollmentCancelled).await;
                                ResultView::Error(error)
                            }
                        };
                        self.out.emit(Event::Chat(id, view)).await;
                        return self.go_on_with(api).await;
                    }
                    match outcome.result {
                        Err(SESSION) => return Err(SESSION),
                        Ok(message) => {
                            let view = chat_ops::security::page(&self.api, message).await;
                            self.out.emit(Event::Chat(id, view)).await;
                        }
                        Err(error) => {
                            self.out.emit(Event::EnrollmentCancelled).await;
                            self.out
                                .emit(Event::Chat(id, ResultView::Error(error)))
                                .await;
                        }
                    }
                }
                Some(Command::Lookup(id, token, op)) => {
                    let result = if self.authorized && id == self.channel() && !id.is_empty() {
                        match op {
                            None => {
                                let before = self.cache.older_cursor().map(str::to_owned);
                                self.older().await?;
                                if self.cache.older_cursor() == before.as_deref() {
                                    Err("Brak starszych wiadomości.")
                                } else {
                                    Ok(ResultView::Done)
                                }
                            }
                            Some(read @ (Op::Index { .. } | Op::Thread(_) | Op::Pins)) => {
                                chat_ops::run(
                                    &self.api,
                                    &mut self.cache,
                                    read,
                                    activity.clone(),
                                    self.out,
                                )
                                .await
                            }
                            _ => Err(ACCESS),
                        }
                    } else {
                        Err(ACCESS)
                    };
                    let view = match result {
                        Err(SESSION) => return Err(SESSION),
                        Err(ACCESS) => ResultView::Error("Brak dostępu do kanału."),
                        Err(error) => ResultView::Error(error),
                        Ok(view) => view,
                    };
                    // The panel's lists ask for theirs as they come near the view.
                    if let ResultView::Thread(_, rows) = &view {
                        self.queue_media(rows.iter());
                    }
                    self.out.emit(Event::Lookup(id, token, view)).await;
                }
                Some(Command::Chat(id, op)) => {
                    // A numbered request answers under the scene's number, a
                    // refusal included, as a post answers under its id.
                    let (tag, op) = match op {
                        Op::Tagged(tag, op) if op.numbered() => (Some(tag), *op),
                        Op::Tagged(tag, _) => {
                            let refused = Box::new(ResultView::Error(INVALID));
                            let view = ResultView::Tagged(tag, refused);
                            self.out.emit(Event::Chat(id, view)).await;
                            continue;
                        }
                        op => (None, op),
                    };
                    // An upload is the server's, not the channel's: it needs
                    // no read of the room and keeps going after a switch.
                    if let Op::Attach(chip, source) = op {
                        if self.ids.contains(&id) {
                            uploads.start(self.api.clone(), id, chip, source);
                        } else {
                            let refusal = chat_ops::uploads::Refusal::Forbidden;
                            self.out
                                .emit(Event::Chat(id, ResultView::ChipFailed { chip, refusal }))
                                .await;
                        }
                        continue;
                    }
                    if let Op::Detach(chip) = op {
                        uploads.cancel(&chip);
                        continue;
                    }
                    // Nor is a list of activities the channel's.
                    if let Op::Activity(chat_ops::activities::Request::List(place)) = op {
                        listing.ask(&self.api, self.cache.scope(), id, place);
                        continue;
                    }
                    if let Op::Download(message, file) = op {
                        let started = if self.authorized && id == self.channel() {
                            saves.start(&self.api, &self.cache, message, file.clone())
                        } else {
                            Err("Brak dostępu do pliku.")
                        };
                        if let Err(reason) = started {
                            self.out
                                .emit(Event::Saving(file, Step::Failed(reason)))
                                .await;
                        }
                        continue;
                    }
                    if matches!(op, Op::CancelTransfer) {
                        if id == self.channel() && transfer.take().is_some() {
                            self.out.emit(Event::Chat(id, ResultView::Cancelled)).await;
                        }
                        continue;
                    }
                    use chat_ops::admin::{Request as Admin, access::Action};
                    let suggestion = if let Op::SuggestCommands(token) = &op {
                        Some(*token)
                    } else {
                        None
                    };
                    let layout_change = matches!(
                        &op,
                        Op::Admin(
                            Admin::CreateChannel(..)
                                | Admin::EditChannel(..)
                                | Admin::Order(Some(_))
                                | Admin::Access(
                                    Action::Section(..) | Action::Shift(..) | Action::Delete(..)
                                )
                        )
                    );
                    // How a command stands is the reader's own, wherever it
                    // was given.
                    let own = matches!(&op, Op::Admin(Admin::Status(_)));
                    let here = id == self.channel() || own && self.ids.contains(&id);
                    let result = if self.authorized && here {
                        if op.transferring() {
                            if transfer.is_some() {
                                Err("Trwa już transfer pliku.")
                            } else {
                                match chat_ops::transfer(&self.api, &self.cache, op) {
                                    Ok(job) => {
                                        transfer = Some(job);
                                        continue;
                                    }
                                    Err(e) => Err(e),
                                }
                            }
                        } else if let Op::Agenda(chat_ops::agenda::Request::Manage(
                            version,
                            change,
                        )) = op
                        {
                            if self.offline {
                                Err(NETWORK)
                            } else {
                                chat_ops::agenda::account::apply(
                                    &self.api,
                                    &self.vault,
                                    &version,
                                    change,
                                )
                                .await
                                .map(ResultView::Agenda)
                            }
                        } else {
                            chat_ops::run(
                                &self.api,
                                &mut self.cache,
                                op,
                                activity.clone(),
                                self.out,
                            )
                            .await
                        }
                    } else {
                        Err(ACCESS)
                    };
                    let view = match result {
                        Ok(view) => view,
                        Err(SESSION) => return Err(SESSION),
                        // A failed autocomplete lookup must never replace a foreground dialog.
                        Err(_) if suggestion.is_some() => {
                            ResultView::Suggested(suggestion.unwrap(), None)
                        }
                        Err(ACCESS) => ResultView::Error("Brak dostępu lub usunięto wiadomość."),
                        Err(error) => ResultView::Error(error),
                    };
                    let refused = matches!(view, ResultView::Error(_));
                    if matches!(view, ResultView::Done) {
                        self.changed().await;
                    }
                    let view = match tag {
                        Some(tag) => ResultView::Tagged(tag, Box::new(view)),
                        None => view,
                    };
                    if let ResultView::Servers(response) = &view
                        && let Some(server) = response.joined()
                        && !self.servers.iter().any(|s| s.id == server.id)
                    {
                        self.servers.push(crate::ServerInfo {
                            id: server.id,
                            name: server.name,
                            icon_url: None,
                        });
                        // An answer on its way may be older than the joining.
                        if self.recheck.reading() {
                            self.recheck.begin(&self.api);
                        }
                    }
                    // A public server's picture is open to anyone, so the
                    // directory shows it before joining, as the web does.
                    if let ResultView::Servers(chat_ops::servers::View::Public(list)) = &view {
                        for path in list.iter().filter_map(|l| l.icon_url.as_deref()) {
                            crate::images::queue(&self.images, path, true);
                        }
                    }
                    if layout_change && !refused {
                        let mut api = (*self.api).clone();
                        let mut updated = match api.bootstrap().await {
                            // The change is made. What it left is asked again.
                            Err(error) if !crate::http::refusal(error) => {
                                self.out.emit(Event::Chat(id, view)).await;
                                replay = Some(self.recheck.lost());
                                continue;
                            }
                            data => data?,
                        };
                        if updated.user.id != self.cache.scope().user_id {
                            return Err(ACCESS);
                        }
                        self.out.emit(Event::Chat(id, view)).await;
                        if self.refresh_layout(&mut updated).await? {
                            return Ok(Some(updated));
                        }
                        if self.leave_lost_room(&select)? {
                            transfer = None;
                            joined = false;
                        }
                        continue;
                    }
                    if let ResultView::Admin(chat_ops::admin::Panel::Ownership(
                        chat_ops::admin::ownership::View::Changed { deleted },
                    )) = &view
                    {
                        // A former owner may immediately lose access to private channels.
                        retain(self.dir.as_deref(), self.cache.scope(), &[])
                            .map_err(|_| DISK_ERROR)?;
                        let mut api = (*self.api).clone();
                        if *deleted {
                            api.server.clear();
                        }
                        let updated = api.bootstrap().await?;
                        if updated.user.id != self.cache.scope().user_id {
                            return Err(ACCESS);
                        }
                        self.out.emit(Event::Chat(id, view)).await;
                        return Ok(Some(updated));
                    }
                    if matches!(
                        view,
                        ResultView::Moderated(chat_ops::moderation::View::ChannelDeleted)
                    ) {
                        let mut api = (*self.api).clone();
                        let mut updated = match api.bootstrap().await {
                            Err(error) if !crate::http::refusal(error) => {
                                self.out.emit(Event::Chat(id, view)).await;
                                replay = Some(self.recheck.lost());
                                continue;
                            }
                            data => data?,
                        };
                        if updated.user.id != self.cache.scope().user_id {
                            return Err(ACCESS);
                        }
                        self.out.emit(Event::Chat(id, view)).await;
                        // The rest of the server stays as it is, a call too.
                        if self.refresh_layout(&mut updated).await? {
                            return Ok(Some(updated));
                        }
                        if self.leave_lost_room(&select)? {
                            transfer = None;
                            joined = false;
                        }
                        continue;
                    }
                    use crate::images::wallpaper::Refresh;
                    let update = match &view {
                        ResultView::Theme(_)
                        | ResultView::Admin(chat_ops::admin::Panel::Notices(_)) => {
                            Some(Refresh::Account)
                        }
                        ResultView::Admin(
                            chat_ops::admin::Panel::Account(a)
                            | chat_ops::admin::Panel::Wallpaper(a, ..),
                        ) if a.id == self.cache.scope().user_id => Some(Refresh::account(a)),
                        _ => None,
                    };
                    // The settings card shows the account's own banner.
                    if let ResultView::Admin(
                        chat_ops::admin::Panel::Account(a)
                        | chat_ops::admin::Panel::UpdatedProfile(a),
                    ) = &view
                        && let Some(path) = chat_ops::admin::assets::Picture::Banner.url(a)
                    {
                        crate::images::queue_banner(&self.images, path);
                    }
                    self.out.emit(Event::Chat(id, view)).await;
                    if let Some(update) = update {
                        self.wallpaper.send_replace(update);
                    }
                }
                Some(Command::Typing(id, at)) => {
                    if joined
                        && self.authorized
                        && !id.is_empty()
                        && id == self.channel()
                        && last_typing.allow(&id, at)
                    {
                        let _ = typing.try_send((id, at));
                    }
                }
                Some(Command::Presence(value)) => own.choose(&value),
                Some(Command::CustomStatus(text)) => next_status = Some(text),
                Some(Command::Read(id)) if !id.is_empty() && id == self.channel() => {
                    // The reader is leaving. Mark through the newest loaded
                    // message at once, as the web marks optimistically, and
                    // send the receipt without delaying the next channel.
                    let rows = self.cache.snapshot();
                    let newest = rows.last().map(|m| m.created_at.as_str());
                    if let Some(n) = self.marks.clear(&id, newest) {
                        self.out.emit(Event::Unread(id.clone(), n)).await;
                    }
                    receipts.push_back(id);
                }
                // The scene lost track of a thread there: it comes with the
                // other background reads.
                Some(Command::Threads(id)) if self.ids.contains(&id) => {
                    self.catchup.add(catchup::Ask::Threads(id));
                }
                // The rail's mark read for a listed text channel that is not
                // open: the same mark and receipt, with nothing loaded to see.
                Some(Command::MarkRead(id)) if self.ids.contains(&id) => {
                    if let Some(n) = self.marks.clear(&id, None) {
                        self.out.emit(Event::Unread(id.clone(), n)).await;
                    }
                    receipts.push_back(id);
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
                    attachments,
                }) => {
                    self.send(channel_id, content, client_message_id, mode, attachments)
                        .await?
                }
                Some(Command::Logout) => {
                    self.catchup.stop();
                    drop(transfer);
                    drop(direct);
                    // This device's encryption keys, kept session and drafts
                    // go before the session does.
                    self.vault.forget().await;
                    crate::kept::forget(&self.api.origin).await;
                    crate::drafts::forget(&self.api.origin).await;
                    // The sign-out screen only consumes Ended. Report both
                    // outcomes there, even when local cleanup failed first.
                    let cleared = retain(self.dir.as_deref(), self.cache.scope(), &[]).is_ok();
                    let signed_out = matches!(self.api.logout().await, Ok(()) | Err(SESSION));
                    return Err(gate::left(signed_out, cleared));
                }
                Some(Command::Select(id)) if self.ids.contains(&id) => {
                    transfer = None;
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
                                    self.cache.playing().clone(),
                                )
                            });
                        let left = std::mem::replace(&mut self.cache, next);
                        // A room left for being lost keeps nothing to return to.
                        if !left.scope().channel_id.is_empty() {
                            // Counted from here on. What it holds is complete
                            // to its own place in the journal, if it loaded.
                            let id = &left.scope().channel_id;
                            match left.sync_cursor() {
                                Some(cursor) => self.marks.seek(id, cursor),
                                None if counted => {
                                    self.catchup.add(catchup::Ask::Count(id.clone()));
                                }
                                None => {}
                            }
                            self.recent.push_front(left);
                            self.recent.truncate(3);
                        }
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
                    self.send(
                        channel_id,
                        content,
                        client_message_id,
                        Compose::Post,
                        Vec::new(),
                    )
                    .await?
                }
                _ => {}
            }
        }
    }
}
