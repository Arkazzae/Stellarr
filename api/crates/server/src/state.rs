//! What every handler can reach: the settings, the database, the catalogue of
//! messages and the other shared services of the process.
//!
//! To add a shared service: put it in a field of `Inner`, build it in `new`
//! and give it an accessor. Everything else reaches it through
//! `State(state): State<AppState>`.

use std::sync::{Arc, OnceLock};

use stellarr_messages::Messages;
use stellarr_storage::ObjectStorage;

use crate::admission::AdmissionGate;
use crate::auth::setup_code::SetupCode;
use crate::database::{Database, MutationGate};
use crate::events::{EventPublisher, Presence};
use crate::http::{AttemptLimiter, Metrics, WindowLimiter};
use crate::identity_providers::SingleSignOn;
use crate::link_previews::PreviewQueue;
use crate::mail::MailDelivery;
use crate::realtime::Realtime;
use crate::seal::Sealer;
use crate::settings::Settings;
use crate::values::Id;
use crate::voice::Voice;

#[derive(Clone)]
pub struct AppState {
    inner: Arc<Inner>,
}

struct Inner {
    settings: Settings,
    messages: Messages,
    database: Database,
    events: Arc<dyn EventPublisher>,
    metrics: Metrics,
    mutation_gate: MutationGate,
    post_queue: crate::messages::post::batch::PostQueue,
    scheduled_alarm: crate::background::Alarm,
    poll_alarm: crate::background::Alarm,
    event_alarm: crate::background::Alarm,
    bot_revisions_alarm: crate::background::Alarm,
    bot_interactions_alarm: crate::background::Alarm,
    bot_typing_alarm: crate::background::Alarm,
    pin_attempts: AttemptLimiter,
    webhook_posts: WindowLimiter<Id>,
    webhook_lookups: WindowLimiter<String>,
    bot_gateway: crate::bots::gateway::Gateway,
    bot_invocations: WindowLimiter<Id>,
    bot_messages: WindowLimiter<Id>,
    bot_reads: crate::bots::reading::Reads,
    sealer: Sealer,
    key_backup_sealer: Sealer,
    single_sign_on: SingleSignOn,
    mail: MailDelivery,
    presence: Arc<dyn Presence>,
    setup_code: SetupCode,
    registration_gate: tokio::sync::Mutex<()>,
    realtime: OnceLock<Arc<Realtime>>,
    storage: Arc<dyn ObjectStorage>,
    admission: AdmissionGate,
    previews: PreviewQueue,
    voice: Voice,
    backups: crate::backups::Jobs,
    discord_imports: crate::discord_import::Jobs,
    cockpit: crate::cockpit::Kept,
    activities: crate::activities::Sessions,
    gifs: crate::gifs::Kept,
}

impl AppState {
    pub fn new(
        settings: Settings,
        database: Database,
        events: Arc<dyn EventPublisher>,
        presence: Arc<dyn Presence>,
        sealer: Sealer,
        key_backup_sealer: Sealer,
    ) -> AppState {
        AppState {
            inner: Arc::new(Inner {
                storage: crate::object_store::open(&settings),
                admission: AdmissionGate::new(&settings.uploads, settings.data_root.clone()),
                messages: settings.messages(),
                pin_attempts: AttemptLimiter::for_pin_unlock(&settings.rate_limits),
                webhook_posts: crate::webhooks::post_limiter(),
                webhook_lookups: crate::webhooks::lookup_limiter(),
                voice: Voice::new(&settings),
                bot_gateway: crate::bots::gateway::Gateway::new(&settings.bot_gateway),
                bot_invocations: WindowLimiter::new(
                    settings.bot_dispatch.rate,
                    settings.bot_dispatch.rate_window,
                ),
                bot_messages: WindowLimiter::new(
                    settings.bot_dispatch.message_rate,
                    settings.bot_dispatch.message_window,
                ),
                bot_reads: crate::bots::reading::Reads::new(&settings.bot_dispatch),
                settings,
                database,
                events,
                single_sign_on: SingleSignOn::new(&sealer),
                sealer,
                key_backup_sealer,
                mail: MailDelivery::new(),
                presence,
                setup_code: SetupCode::default(),
                registration_gate: tokio::sync::Mutex::new(()),
                realtime: OnceLock::new(),
                previews: PreviewQueue::default(),
                backups: crate::backups::Jobs::default(),
                discord_imports: crate::discord_import::Jobs::default(),
                cockpit: crate::cockpit::Kept::default(),
                activities: crate::activities::Sessions::default(),
                gifs: crate::gifs::Kept::default(),
                metrics: Metrics::default(),
                mutation_gate: MutationGate::default(),
                post_queue: Default::default(),
                scheduled_alarm: Default::default(),
                poll_alarm: Default::default(),
                event_alarm: Default::default(),
                bot_revisions_alarm: Default::default(),
                bot_interactions_alarm: Default::default(),
                bot_typing_alarm: Default::default(),
            }),
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.inner.settings
    }

    /// The texts the server says to people, in the language of the instance.
    pub fn messages(&self) -> &Messages {
        &self.inner.messages
    }

    pub fn database(&self) -> &Database {
        &self.inner.database
    }

    /// Where handlers announce what they changed; see [`crate::events`].
    pub fn events(&self) -> &dyn EventPublisher {
        &*self.inner.events
    }

    pub(crate) fn post_queue(&self) -> &crate::messages::post::batch::PostQueue {
        &self.inner.post_queue
    }

    /// Rung when a scheduled message is added or moved, so that the worker
    /// that sends them looks again at when the next one is due.
    pub fn scheduled_alarm(&self) -> &crate::background::Alarm {
        &self.inner.scheduled_alarm
    }

    /// Rung when a poll is posted, so that the worker that ends polls looks
    /// again at when the next one ends.
    pub fn poll_alarm(&self) -> &crate::background::Alarm {
        &self.inner.poll_alarm
    }

    /// Rung when a server event is made or changed, so that the worker that
    /// starts, ends and reminds looks again at what is due next.
    pub fn event_alarm(&self) -> &crate::background::Alarm {
        &self.inner.event_alarm
    }

    /// Rung when what decides the moment a superseded bot revision runs out
    /// changes (an approval, an acceptance, an uninstall, the grace setting),
    /// so that the worker that watches those limits looks again.
    pub fn bot_revisions_alarm(&self) -> &crate::background::Alarm {
        &self.inner.bot_revisions_alarm
    }

    /// Rung when an invocation is accepted, so that the worker that ends the
    /// interactions nobody answered looks again at which expires first.
    pub fn bot_interactions_alarm(&self) -> &crate::background::Alarm {
        &self.inner.bot_interactions_alarm
    }

    pub fn metrics(&self) -> &Metrics {
        &self.inner.metrics
    }

    /// One change of a server-wide invariant at a time goes through it.
    pub fn mutation_gate(&self) -> &MutationGate {
        &self.inner.mutation_gate
    }

    /// The tries of the encryption PIN each account has.
    pub fn pin_attempts(&self) -> &AttemptLimiter {
        &self.inner.pin_attempts
    }

    /// The posts each webhook has had accepted in the last minute; see
    /// [`crate::webhooks`].
    pub fn webhook_posts(&self) -> &WindowLimiter<Id> {
        &self.inner.webhook_posts
    }

    /// The lookups of a webhook that failed, for each client address, in the
    /// last minute; see [`crate::webhooks`].
    pub fn webhook_lookups(&self) -> &WindowLimiter<String> {
        &self.inner.webhook_lookups
    }

    /// Rung when a message has called a bot, so that its channel sees at once
    /// that the bot is writing; see [`crate::bots::typing`].
    pub fn bot_typing_alarm(&self) -> &crate::background::Alarm {
        &self.inner.bot_typing_alarm
    }

    /// The connections of the bots' workers and the limit on their failed
    /// authentications; see [`crate::bots::gateway`].
    pub fn bot_gateway(&self) -> &crate::bots::gateway::Gateway {
        &self.inner.bot_gateway
    }

    /// How many commands each member has invoked lately, by member.
    pub fn bot_invocations(&self) -> &WindowLimiter<Id> {
        &self.inner.bot_invocations
    }

    /// What the bots that have something to answer were handed to read; see
    /// [`crate::bots::reading`].
    pub fn bot_reads(&self) -> &crate::bots::reading::Reads {
        &self.inner.bot_reads
    }

    /// How many messages each bot installation has sent on its own lately.
    pub fn bot_messages(&self) -> &WindowLimiter<Id> {
        &self.inner.bot_messages
    }

    /// Seals values for clients and the database; see [`crate::seal`].
    pub fn sealer(&self) -> &Sealer {
        &self.inner.sealer
    }

    /// Independent of the instance master key that full ZIP archives include.
    pub fn key_backup_sealer(&self) -> &Sealer {
        &self.inner.key_backup_sealer
    }

    /// What signing in through a provider keeps between requests; see
    /// [`crate::identity_providers`].
    pub fn single_sign_on(&self) -> &SingleSignOn {
        &self.inner.single_sign_on
    }

    /// Sends a built message by the transport the operator chose; see
    /// [`crate::mail`].
    pub fn mail(&self) -> &MailDelivery {
        &self.inner.mail
    }

    /// Whether a person is online, as the hub sees them. Without a hub,
    /// nobody is.
    pub fn presence_of(&self, user: crate::values::Id) -> String {
        self.inner.presence.presence_of(user)
    }

    /// What the hub knows of who is connected, for the rest of what a
    /// handler asks of it (what other people see, who has a connection open).
    pub fn presence(&self) -> &dyn Presence {
        &*self.inner.presence
    }

    /// The same, to be moved into work that outlives the request, such as a
    /// post that waits its turn to write.
    pub(crate) fn presence_handle(&self) -> Arc<dyn Presence> {
        Arc::clone(&self.inner.presence)
    }

    /// The realtime hub, when this process runs one. The workers that look
    /// after its connections reach it here; handlers talk to it through
    /// [`events`](Self::events) and [`presence`](Self::presence).
    pub fn realtime(&self) -> Option<&Arc<Realtime>> {
        self.inner.realtime.get()
    }

    /// Plugs the hub in, once, when the server starts.
    pub(crate) fn plug_in_realtime(&self, realtime: Arc<Realtime>) {
        let _ = self.inner.realtime.set(realtime);
    }

    /// Where uploaded files are kept: the folder of the data volume or the
    /// bucket the settings name, made ready before the server listens.
    pub fn storage(&self) -> &dyn ObjectStorage {
        &*self.inner.storage
    }

    /// A shared handle on the store, for work that outlives the borrow of the
    /// state.
    pub fn storage_handle(&self) -> Arc<dyn ObjectStorage> {
        Arc::clone(&self.inner.storage)
    }

    /// The same state with another store, for a test that needs one that fails.
    /// Only before the state is shared.
    #[cfg(test)]
    pub fn with_storage(mut self, storage: Arc<dyn ObjectStorage>) -> AppState {
        Arc::get_mut(&mut self.inner)
            .expect("the state is not shared yet")
            .storage = storage;
        self
    }

    /// Reserves room for an upload; see [`crate::admission`].
    pub fn admission(&self) -> &AdmissionGate {
        &self.inner.admission
    }

    /// The backup being written, if there is one.
    pub fn backups(&self) -> &crate::backups::Jobs {
        &self.inner.backups
    }

    pub(crate) fn discord_imports(&self) -> &crate::discord_import::Jobs {
        &self.inner.discord_imports
    }

    #[cfg(test)]
    pub(crate) fn with_discord_client(mut self, client: stellarr_discord::DiscordClient) -> Self {
        Arc::get_mut(&mut self.inner)
            .expect("the state is not shared yet")
            .discord_imports
            .discord = client;
        self
    }

    /// Active activity rooms and their release pins.
    pub(crate) fn activities(&self) -> &crate::activities::Sessions {
        &self.inner.activities
    }

    /// What the operator panel keeps for the whole process.
    pub fn cockpit(&self) -> &crate::cockpit::Kept {
        &self.inner.cockpit
    }

    /// The requests to a custom GIF provider and what is kept of its answers.
    pub fn gifs(&self) -> &crate::gifs::Kept {
        &self.inner.gifs
    }

    /// The messages whose links wait for their cards.
    pub fn previews(&self) -> &PreviewQueue {
        &self.inner.previews
    }

    /// The media plane's memory: the client of the media server and the
    /// gates of voice; see [`crate::voice`].
    pub fn voice(&self) -> &Voice {
        &self.inner.voice
    }

    /// The code the owner account is created with, while there is none.
    pub fn setup_code(&self) -> &SetupCode {
        &self.inner.setup_code
    }

    /// Lets one registration at a time decide whether the instance is still
    /// empty and commit its account. Until the first account exists the
    /// database has no row that could enforce "only one first registration",
    /// so the process does.
    pub fn registration_gate(&self) -> &tokio::sync::Mutex<()> {
        &self.inner.registration_gate
    }
}
