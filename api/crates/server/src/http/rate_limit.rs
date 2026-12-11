//! The named limits a route opts into.
//!
//! Each policy counts requests in a fixed window of its own, per client
//! address, except uploads, which count per account and share a concurrency
//! limit across the instance. Files of activities' shared storage have a
//! count and a concurrency limit of their own, apart from chat uploads. A
//! request over its limit is
//! answered with 429 and no body, with no `Retry-After`.
//!
//! A fixed window starts at the first request of its partition and runs for
//! its whole length; the count starts again from zero when it is over.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::settings::RateLimitSettings;
use crate::values::Id;

/// The limits a route can ask for, by what they protect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RateLimitPolicy {
    /// Signing in with a password.
    Login,
    /// The desktop client asking whether the browser approved its sign-in.
    LoginPoll,
    /// Account changes that send mail.
    AuthWrite,
    /// Changes to a signed-in account's own second factor. They send no mail
    /// and already run inside attempt budgets, so they count apart from
    /// `AuthWrite`.
    SecurityWrite,
    /// The anonymous look at an invite before joining. A page asks once per
    /// visit; the budget leaves room for a few people behind one address and
    /// none for walking through codes.
    InvitePreview,
    /// Requests that use a bot credential against Discord.
    DiscordImport,
    /// Tries of the encryption PIN, counted per address here and per account
    /// by [`AttemptLimiter`]: the limiter runs before authentication, so it
    /// cannot tell whose PIN is being tried.
    PinUnlock,
    /// Uploads per account per minute and concurrent uploads across the instance.
    Uploads,
    /// The same for files of activities' shared storage, counted apart, so
    /// that a game that sends many files never holds up chat and the reverse.
    ActivityUploads,
    /// Searches of a custom GIF provider, which this server makes for the
    /// member: [`GIF_SEARCHES_PER_MINUTE`] per address.
    GifSearch,
    /// A custom provider's GIFs and their pictures, passed on by this server:
    /// [`GIF_MEDIA_PER_MINUTE`] per address.
    GifMedia,
}

/// Searches a minute from one address. A member types a few searches into
/// the picker in a minute and an activity searches now and then; this leaves
/// room for several people behind one address, and every search is a request
/// to the provider, so not for a script.
pub const GIF_SEARCHES_PER_MINUTE: u32 = 240;

/// GIFs and pictures a minute from one address. A page of the picker is 24
/// pictures, and an activity may load 120 GIFs a minute in each frame, each a
/// look-up and a picture: this is that for about seven busy people behind
/// one address. Browsers keep the pictures for a day.
pub const GIF_MEDIA_PER_MINUTE: u32 = 1800;

const MINUTE: Duration = Duration::from_secs(60);
const QUARTER_HOUR: Duration = Duration::from_secs(15 * 60);

/// The window of the one counted per address and the one counted for the instance.
const PIN_UNLOCK_WINDOW: Duration = QUARTER_HOUR;

/// A request that has been let through. Dropping it ends what it holds, which
/// for an upload is its place among those running.
pub struct Lease {
    _permit: Option<OwnedSemaphorePermit>,
}

pub struct RateLimiter {
    limits: RateLimitSettings,
    windows: Mutex<Windows<(RateLimitPolicy, String)>>,
    uploads: Uploads,
    activity_uploads: Uploads,
}

struct Window {
    started: Instant,
    used: u32,
}

/// Where the counts of a limit are kept, one window to each address or
/// account. A window that is over owes nothing, so expired ones are swept
/// every so many requests, and the table never holds more than
/// [`MOST_WINDOWS`]: when it is full of live ones the oldest go first.
struct Windows<K> {
    table: HashMap<K, Window>,
    since_sweep: u32,
}

impl<K> Default for Windows<K> {
    fn default() -> Windows<K> {
        Windows {
            table: HashMap::new(),
            since_sweep: 0,
        }
    }
}

const SWEEP_EVERY: u32 = 1024;
const MOST_WINDOWS: usize = 16 * 1024;

impl<K: Hash + Eq> Windows<K> {
    fn get(&mut self, key: K, now: Instant, length_of: impl Fn(&K) -> Duration) -> &mut Window {
        self.since_sweep += 1;
        if self.since_sweep >= SWEEP_EVERY {
            self.since_sweep = 0;
            self.table.retain(|key, window| {
                now.saturating_duration_since(window.started) < length_of(key)
            });
        }
        if self.table.len() >= MOST_WINDOWS && !self.table.contains_key(&key) {
            // Full of windows that are still running: make room by dropping
            // the oldest eighth, whose counts would soon have started again.
            let mut started: Vec<Instant> =
                self.table.values().map(|window| window.started).collect();
            started.sort_unstable();
            let cut = started[MOST_WINDOWS / 8];
            self.table.retain(|_, window| window.started > cut);
        }
        self.table.entry(key).or_insert(Window {
            started: now,
            used: 0,
        })
    }
}

/// One pool of uploads: a count per account per minute, and how many run at
/// once with a queue four times as long.
struct Uploads {
    per_minute_limit: u32,
    running: Arc<Semaphore>,
    queue: Semaphore,
    per_minute: Mutex<Windows<Id>>,
}

impl Uploads {
    fn new(per_minute_limit: u32, concurrent: u32) -> Uploads {
        let concurrent = concurrent as usize;
        Uploads {
            per_minute_limit,
            running: Arc::new(Semaphore::new(concurrent)),
            queue: Semaphore::new(concurrent * 4),
            per_minute: Mutex::new(Windows::default()),
        }
    }

    async fn acquire(&self, account: Id, now: Instant) -> Option<Lease> {
        {
            let mut windows = self
                .per_minute
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let window = windows.get(account, now, |_| MINUTE);
            if !take(window, self.per_minute_limit, MINUTE, now) {
                return None;
            }
        }
        // The queue is as long as four times what runs at once; beyond it a
        // request is refused. The slot is released even if the wait is cancelled.
        let permit = match Arc::clone(&self.running).try_acquire_owned() {
            Ok(permit) => permit,
            Err(_) => {
                let _slot = self.queue.try_acquire().ok()?;
                Arc::clone(&self.running).acquire_owned().await.ok()?
            }
        };
        Some(Lease {
            _permit: Some(permit),
        })
    }
}

impl RateLimiter {
    pub fn new(limits: &RateLimitSettings) -> RateLimiter {
        RateLimiter {
            limits: limits.clone(),
            windows: Mutex::new(Windows::default()),
            uploads: Uploads::new(limits.uploads_per_minute, limits.concurrent_uploads),
            activity_uploads: Uploads::new(
                limits.activity_uploads_per_minute,
                limits.concurrent_activity_uploads,
            ),
        }
    }

    /// Counts one request of `address` against `policy`. None means it is over
    /// the limit.
    pub async fn acquire(&self, policy: RateLimitPolicy, address: &str) -> Option<Lease> {
        self.acquire_at(policy, address, Instant::now()).await
    }

    async fn acquire_at(
        &self,
        policy: RateLimitPolicy,
        address: &str,
        now: Instant,
    ) -> Option<Lease> {
        let (limit, length) = match policy {
            RateLimitPolicy::Login => (self.limits.login, MINUTE),
            RateLimitPolicy::LoginPoll => (self.limits.login_poll, MINUTE),
            RateLimitPolicy::AuthWrite => (self.limits.auth_write, QUARTER_HOUR),
            RateLimitPolicy::SecurityWrite => (self.limits.security_write, QUARTER_HOUR),
            RateLimitPolicy::InvitePreview => (self.limits.invite_preview, MINUTE),
            RateLimitPolicy::DiscordImport => (20, MINUTE),
            RateLimitPolicy::GifSearch => (GIF_SEARCHES_PER_MINUTE, MINUTE),
            RateLimitPolicy::GifMedia => (GIF_MEDIA_PER_MINUTE, MINUTE),
            RateLimitPolicy::PinUnlock => (self.limits.pin_unlock, PIN_UNLOCK_WINDOW),
            RateLimitPolicy::Uploads | RateLimitPolicy::ActivityUploads => return None,
        };
        let mut windows = self
            .windows
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let window = windows.get((policy, address.to_string()), now, |(policy, _)| {
            window_length(*policy)
        });
        take(window, limit, length, now).then_some(Lease { _permit: None })
    }

    /// Counts one upload of `account` against the pool of `policy`, which is
    /// [`RateLimitPolicy::Uploads`] or [`RateLimitPolicy::ActivityUploads`],
    /// and waits for its turn. None means it is over the limit.
    pub async fn acquire_upload(&self, policy: RateLimitPolicy, account: Id) -> Option<Lease> {
        self.acquire_upload_at(policy, account, Instant::now())
            .await
    }

    async fn acquire_upload_at(
        &self,
        policy: RateLimitPolicy,
        account: Id,
        now: Instant,
    ) -> Option<Lease> {
        let pool = if policy == RateLimitPolicy::ActivityUploads {
            &self.activity_uploads
        } else {
            &self.uploads
        };
        pool.acquire(account, now).await
    }
}

fn window_length(policy: RateLimitPolicy) -> Duration {
    match policy {
        RateLimitPolicy::AuthWrite
        | RateLimitPolicy::SecurityWrite
        | RateLimitPolicy::PinUnlock => QUARTER_HOUR,
        _ => MINUTE,
    }
}

/// Counts one use in a window that renews itself every `length`.
fn take(window: &mut Window, limit: u32, length: Duration, now: Instant) -> bool {
    let elapsed = now.saturating_duration_since(window.started);
    if elapsed >= length {
        let whole = elapsed.as_nanos() / length.as_nanos();
        window.started += Duration::from_nanos((length.as_nanos() * whole) as u64);
        window.used = 0;
    }
    if window.used >= limit {
        return false;
    }
    window.used += 1;
    true
}

/// A window of attempts for each account, for routes that [`RateLimitPolicy`]
/// can only count per address.
pub struct AttemptLimiter {
    limit: u32,
    length: Duration,
    windows: Mutex<Windows<Id>>,
}

impl AttemptLimiter {
    pub fn new(limit: u32, length: Duration) -> AttemptLimiter {
        AttemptLimiter {
            limit,
            length,
            windows: Mutex::new(Windows::default()),
        }
    }

    /// The limiter for the encryption PIN: the same count and window as its
    /// address policy.
    pub fn for_pin_unlock(limits: &RateLimitSettings) -> AttemptLimiter {
        AttemptLimiter::new(limits.pin_unlock, PIN_UNLOCK_WINDOW)
    }

    /// Counts one attempt of `account`; false when it has used them all.
    pub fn try_acquire(&self, account: Id) -> bool {
        self.try_acquire_at(account, Instant::now())
    }

    fn try_acquire_at(&self, account: Id, now: Instant) -> bool {
        let mut windows = self
            .windows
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let length = self.length;
        let window = windows.get(account, now, |_| length);
        take(window, self.limit, self.length, now)
    }
}

/// A fixed window of uses for each key, for a route that answers a refusal
/// itself and has to say how long to wait: the pipeline's 429 has no
/// `Retry-After`, and [`AttemptLimiter`] only says yes or no. A key is an
/// address, an id, or whatever the route counts by.
///
/// [`WindowLimiter::try_acquire`] counts a use and refuses when the window is
/// full. [`WindowLimiter::waiting`] only asks, and [`WindowLimiter::record`]
/// only counts, for a route that decides what to count after it has looked at
/// the request.
pub struct WindowLimiter<K> {
    limit: u32,
    length: Duration,
    windows: Mutex<Windows<K>>,
}

impl<K: Hash + Eq> WindowLimiter<K> {
    pub fn new(limit: u32, length: Duration) -> WindowLimiter<K> {
        WindowLimiter {
            limit,
            length,
            windows: Mutex::new(Windows::default()),
        }
    }

    /// Counts one use of `key`. When the window is full nothing is counted and
    /// the answer is how long until it starts again.
    pub fn try_acquire(&self, key: K) -> Result<(), Duration> {
        self.try_acquire_at(key, Instant::now())
    }

    fn try_acquire_at(&self, key: K, now: Instant) -> Result<(), Duration> {
        let mut windows = self.lock();
        let length = self.length;
        let window = windows.get(key, now, |_| length);
        if take(window, self.limit, self.length, now) {
            Ok(())
        } else {
            Err(self.until_over(window, now))
        }
    }

    /// How long until `key` may be counted again when its window is full;
    /// none when it is not. Counts nothing.
    pub fn waiting(&self, key: &K) -> Option<Duration> {
        self.waiting_at(key, Instant::now())
    }

    fn waiting_at(&self, key: &K, now: Instant) -> Option<Duration> {
        let windows = self.lock();
        let window = windows.table.get(key)?;
        let over = now.saturating_duration_since(window.started) >= self.length;
        (!over && window.used >= self.limit).then(|| self.until_over(window, now))
    }

    /// Counts one use of `key` and refuses nothing; a full window stays full.
    pub fn record(&self, key: K) {
        self.record_at(key, Instant::now());
    }

    fn record_at(&self, key: K, now: Instant) {
        let _ = self.try_acquire_at(key, now);
    }

    fn until_over(&self, window: &Window, now: Instant) -> Duration {
        self.length
            .saturating_sub(now.saturating_duration_since(window.started))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Windows<K>> {
        self.windows
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits() -> RateLimitSettings {
        RateLimitSettings {
            login: 3,
            login_poll: 120,
            auth_write: 5,
            security_write: 30,
            invite_preview: 30,
            uploads_per_minute: 2,
            pin_unlock: 5,
            concurrent_uploads: 2,
            activity_uploads_per_minute: 1,
            concurrent_activity_uploads: 1,
        }
    }

    const UPLOADS: RateLimitPolicy = RateLimitPolicy::Uploads;
    const ACTIVITY: RateLimitPolicy = RateLimitPolicy::ActivityUploads;

    #[tokio::test]
    async fn a_policy_lets_its_limit_through_per_address_and_no_more() {
        let limiter = RateLimiter::new(&limits());
        let now = Instant::now();

        for _ in 0..3 {
            assert!(
                limiter
                    .acquire_at(RateLimitPolicy::Login, "198.51.100.7", now)
                    .await
                    .is_some()
            );
        }
        assert!(
            limiter
                .acquire_at(RateLimitPolicy::Login, "198.51.100.7", now)
                .await
                .is_none()
        );
        // Another address has a count of its own, and another policy too.
        assert!(
            limiter
                .acquire_at(RateLimitPolicy::Login, "198.51.100.8", now)
                .await
                .is_some()
        );
        assert!(
            limiter
                .acquire_at(RateLimitPolicy::LoginPoll, "198.51.100.7", now)
                .await
                .is_some()
        );
    }

    #[tokio::test]
    async fn the_count_starts_again_when_the_window_is_over() {
        let limiter = RateLimiter::new(&limits());
        let start = Instant::now();
        for _ in 0..3 {
            limiter
                .acquire_at(RateLimitPolicy::Login, "a", start)
                .await
                .unwrap();
        }

        assert!(
            limiter
                .acquire_at(RateLimitPolicy::Login, "a", start + Duration::from_secs(59))
                .await
                .is_none()
        );
        assert!(
            limiter
                .acquire_at(RateLimitPolicy::Login, "a", start + Duration::from_secs(61))
                .await
                .is_some()
        );
    }

    #[tokio::test]
    async fn the_table_of_windows_is_swept_and_bounded() {
        let limiter = RateLimiter::new(&limits());
        let start = Instant::now();
        for index in 0..(MOST_WINDOWS as u32 * 2) {
            limiter
                .acquire_at(
                    RateLimitPolicy::Login,
                    &format!("10.{}.{}.{}", index >> 16, index >> 8 & 255, index & 255),
                    start,
                )
                .await;
        }
        let held = limiter.windows.lock().unwrap().table.len();
        assert!(held <= MOST_WINDOWS, "{held}");

        // Once they are all over, a sweep leaves only the one that is asked for.
        let later = start + Duration::from_secs(61);
        for _ in 0..SWEEP_EVERY {
            limiter
                .acquire_at(RateLimitPolicy::Login, "same", later)
                .await;
        }
        assert_eq!(limiter.windows.lock().unwrap().table.len(), 1);
    }

    #[tokio::test]
    async fn windows_follow_one_another_without_a_gap() {
        let limiter = RateLimiter::new(&limits());
        let start = Instant::now();
        // The first request of the partition opens the window at second 0.
        limiter
            .acquire_at(RateLimitPolicy::Login, "a", start)
            .await
            .unwrap();
        // A request at second 130 is in the third window, which began at 120,
        // so the third window ends at 180 and not at 190.
        for _ in 0..3 {
            limiter
                .acquire_at(
                    RateLimitPolicy::Login,
                    "a",
                    start + Duration::from_secs(130),
                )
                .await
                .unwrap();
        }
        assert!(
            limiter
                .acquire_at(
                    RateLimitPolicy::Login,
                    "a",
                    start + Duration::from_secs(179)
                )
                .await
                .is_none()
        );
        assert!(
            limiter
                .acquire_at(
                    RateLimitPolicy::Login,
                    "a",
                    start + Duration::from_secs(181)
                )
                .await
                .is_some()
        );
    }

    #[tokio::test]
    async fn upload_accounts_have_independent_budgets() {
        let limiter = RateLimiter::new(&limits());
        let now = Instant::now();
        let (first, second) = (Id::random(), Id::random());

        assert!(
            limiter
                .acquire_upload_at(UPLOADS, first, now)
                .await
                .is_some()
        );
        assert!(
            limiter
                .acquire_upload_at(UPLOADS, first, now)
                .await
                .is_some()
        );
        assert!(
            limiter
                .acquire_upload_at(UPLOADS, first, now)
                .await
                .is_none()
        );
        assert!(
            limiter
                .acquire_upload_at(UPLOADS, second, now)
                .await
                .is_some()
        );
        assert!(
            limiter
                .acquire_upload_at(UPLOADS, first, now + Duration::from_secs(61))
                .await
                .is_some()
        );
    }

    #[tokio::test]
    async fn files_of_activities_count_apart_from_chat_uploads_and_the_reverse() {
        let limiter = Arc::new(RateLimiter::new(&limits()));
        let now = Instant::now();
        let account = Id::random();

        // The one activity upload of the minute runs; the next is over.
        let running = limiter.acquire_upload_at(ACTIVITY, account, now).await;
        assert!(running.is_some());
        assert!(
            limiter
                .acquire_upload_at(ACTIVITY, account, now)
                .await
                .is_none()
        );
        // Chat uploads have their own count and their own places to run.
        let chat = [
            limiter.acquire_upload_at(UPLOADS, account, now).await,
            limiter.acquire_upload_at(UPLOADS, account, now).await,
        ];
        assert!(chat.iter().all(Option::is_some));
        assert!(
            limiter
                .acquire_upload_at(UPLOADS, account, now)
                .await
                .is_none()
        );
        // With chat at its limit, a new minute lets the activity in again,
        // and it waits only for its own pool.
        drop(running);
        let later = now + Duration::from_secs(61);
        assert!(
            tokio::time::timeout(
                Duration::from_secs(1),
                limiter.acquire_upload_at(ACTIVITY, account, later)
            )
            .await
            .unwrap()
            .is_some()
        );
    }

    #[tokio::test]
    async fn uploads_beyond_those_running_wait_in_a_queue_of_four_times_as_many() {
        let mut wide = limits();
        wide.uploads_per_minute = 1000;
        let limiter = Arc::new(RateLimiter::new(&wide));
        let now = Instant::now();
        let account = Id::random();
        let running = [
            limiter
                .acquire_upload_at(UPLOADS, account, now)
                .await
                .unwrap(),
            limiter
                .acquire_upload_at(UPLOADS, account, now)
                .await
                .unwrap(),
        ];

        // Eight more may wait, the ninth is refused.
        let waiting: Vec<_> = (0..8)
            .map(|_| {
                let limiter = Arc::clone(&limiter);
                tokio::spawn(async move {
                    limiter
                        .acquire_upload_at(UPLOADS, account, Instant::now())
                        .await
                        .is_some()
                })
            })
            .collect();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(waiting.iter().all(|task| !task.is_finished()));
        assert!(
            limiter
                .acquire_upload_at(UPLOADS, account, now)
                .await
                .is_none()
        );

        drop(running);
        for task in waiting {
            // Each one that gets a place keeps it only until it is dropped.
            assert!(task.await.unwrap());
        }
    }

    #[test]
    fn an_account_has_attempts_of_its_own() {
        let limiter = AttemptLimiter::new(2, Duration::from_secs(900));
        let (maya, jo) = (Id::random(), Id::random());
        let now = Instant::now();

        assert!(limiter.try_acquire_at(maya, now));
        assert!(limiter.try_acquire_at(maya, now));
        assert!(!limiter.try_acquire_at(maya, now));
        assert!(limiter.try_acquire_at(jo, now));
        assert!(limiter.try_acquire_at(maya, now + Duration::from_secs(901)));
    }

    #[test]
    fn a_window_limiter_says_how_long_a_full_key_waits_and_counts_each_key_apart() {
        let limiter = WindowLimiter::new(2, Duration::from_secs(60));
        let start = Instant::now();

        assert_eq!(limiter.try_acquire_at("a", start), Ok(()));
        assert_eq!(
            limiter.try_acquire_at("a", start + Duration::from_secs(10)),
            Ok(())
        );
        assert_eq!(
            limiter.try_acquire_at("a", start + Duration::from_secs(20)),
            Err(Duration::from_secs(40))
        );
        assert_eq!(limiter.try_acquire_at("b", start), Ok(()));
        assert_eq!(
            limiter.waiting_at(&"a", start + Duration::from_secs(20)),
            Some(Duration::from_secs(40))
        );
        assert_eq!(limiter.waiting_at(&"b", start), None);
        assert_eq!(limiter.waiting_at(&"nobody", start), None);
        // Once the window is over the key is free again, and asking counted nothing.
        assert_eq!(
            limiter.waiting_at(&"a", start + Duration::from_secs(61)),
            None
        );
        assert_eq!(
            limiter.try_acquire_at("a", start + Duration::from_secs(61)),
            Ok(())
        );
    }

    #[test]
    fn recording_counts_without_refusing_and_fills_the_window() {
        let limiter = WindowLimiter::new(2, Duration::from_secs(60));
        let now = Instant::now();

        assert_eq!(limiter.waiting_at(&1, now), None);
        limiter.record_at(1, now);
        assert_eq!(limiter.waiting_at(&1, now), None);
        limiter.record_at(1, now);
        limiter.record_at(1, now);
        assert_eq!(limiter.waiting_at(&1, now), Some(Duration::from_secs(60)));
    }
}
