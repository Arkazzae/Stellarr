//! Every person and every shared screen has a tile. The layout reports which
//! tiles are on screen, and only those, capped at `STREAMS`, receive pictures.
//! Screens are opt in: only the watched one is received, with its sound.
use super::*;
use serde::{Deserialize, Serialize};
use std::io::Read;

/// Remote pictures received at once, one decoder each.
pub const STREAMS: usize = 6;
/// How long a remote share that ended keeps its tile to say so.
pub const ENDED_MS: u64 = 3000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tile {
    pub user: String,
    pub screen: bool,
}

#[derive(Default, Debug)]
pub(super) struct Stage {
    me: String,
    pub hidden: bool,
    pub focus: Option<Tile>,
    /// First index and count, in `tiles()` without the focused one, of what
    /// the layout shows. None until the first layout.
    shown: Option<(usize, usize)>,
    /// Owners of remote shares that ended, with the time their tile goes.
    /// Zero until the next tick stamps it.
    ended: Vec<(String, u64)>,
    pictures: Vec<(Track, video::Reel)>,
    pub speakers: Vec<String>,
    /// The screen kept in a window of its own, over the others.
    pip: Option<Tile>,
    /// The watched screen that went away. Your choice names the stream, so
    /// it plays again should that one come back, as on the web
    /// (VoiceProvider.tsx `watchedShareKey`).
    missed: Option<Track>,
}
impl Stage {
    /// A call's, as it begins, for the person who is in it.
    pub fn of(me: String) -> Self {
        Self {
            me,
            ..Default::default()
        }
    }
    pub fn take_me(&mut self) -> String {
        std::mem::take(&mut self.me)
    }
}

impl Controller {
    pub fn open_stage(&mut self, me: &str) {
        self.stage.me = me.to_owned();
        self.monitor(true);
    }
    /// Whether the call's view was opened for this call.
    pub fn stage_open(&self) -> bool {
        self.routes.monitor
    }
    pub fn stage_hidden(&mut self, hidden: bool) {
        if self.routes.monitor && hidden != self.stage.hidden {
            self.stage.hidden = hidden;
            if hidden {
                self.preview = None;
                if !self.pinned_own() {
                    self.share_picture = None;
                }
            }
            self.routes.listen = self.hearing();
            self.send_stage()
        }
    }
    pub fn focused(&self) -> Option<&Tile> {
        self.stage.focus.as_ref()
    }
    pub fn speaking(&self, user: &str) -> bool {
        self.stage.speakers.iter().any(|id| {
            if user == self.stage.me {
                id.is_empty() && !self.muted
            } else {
                id == user && !self.deaf
            }
        })
    }
    /// The call goes on in another room, where a moderator moved it, as the
    /// web's `followMove` (webrtc.ts). The microphone, your mute and
    /// deafening, the camera, your screen and how each person sounds go
    /// along. What was the last room's goes, and so does whatever was wrong
    /// there, and the call connects as one that begins.
    pub(super) fn moved(&mut self, room: String) {
        let at = self.rooms.iter().position(|r| r.id == room);
        self.current = Some(at.unwrap_or_else(|| {
            // The list of rooms does not have it yet, and will name it.
            let name = String::new();
            self.rooms.push(Channel { id: room, name });
            self.rooms.len() - 1
        }));
        self.connected = false;
        self.settled();
        self.link = Default::default();
        (self.unsteady, self.media_lost, self.reconnecting) = (false, false, false);
        self.unheard = false;
        self.activity = None;
        self.leave_activity();
        self.sources.clear();
        self.streams = Default::default();
        self.routes.listen = false;
        self.stage = Stage {
            hidden: self.stage.hidden,
            missed: self.watching.take().or(self.stage.missed.take()),
            ..Stage::of(self.stage.take_me())
        };
        self.send_stage()
    }
    /// The seat a failure on this side ended. It stays yours, without a
    /// call, until you leave it or join again.
    pub fn lost(&self) -> Option<&problem::Seat> {
        let ended = self.problem.as_ref().filter(|p| !p.server_ended());
        let seat = ended.filter(|_| self.current.is_none())?.seat.as_ref();
        seat.filter(|seat| match seat {
            problem::Seat::Room(id) => self.rooms.iter().any(|r| &r.id == id),
            problem::Seat::Direct { .. } => true,
        })
    }
    /// The call's room, or the lost seat's, which keeps its people.
    pub fn place(&self) -> Option<usize> {
        self.current.or_else(|| match self.lost()? {
            problem::Seat::Room(id) => self.rooms.iter().position(|r| &r.id == id),
            problem::Seat::Direct { .. } => None,
        })
    }
    pub fn participants(&self) -> &[Member] {
        self.place()
            .and_then(|i| self.members.get(&self.rooms[i].id))
            .map_or(&[], Vec::as_slice)
    }
    /// Your own share, the other screens, shares that just ended, then the
    /// people in the room's order. You come last until the room lists you.
    pub fn tiles(&self) -> Vec<Tile> {
        let me = &self.stage.me;
        let screen = |user: &String| Tile {
            user: user.clone(),
            screen: true,
        };
        let mut tiles = vec![];
        if self.sharing() {
            tiles.push(screen(me));
        }
        for t in self.sources.iter().filter(|t| t.source == Source::Screen) {
            tiles.push(screen(&t.user));
        }
        for (user, _) in &self.stage.ended {
            tiles.push(screen(user));
        }
        let people = self.participants();
        tiles.extend(people.iter().map(|m| Tile {
            user: m.user_id.clone(),
            screen: false,
        }));
        if self.current.is_some() && !people.iter().any(|m| &m.user_id == me) {
            tiles.push(Tile {
                user: me.clone(),
                screen: false,
            });
        }
        tiles
    }
    /// The media server holds the tile's picture back for this side's link.
    pub fn held(&self, tile: &Tile) -> bool {
        self.track(tile)
            .is_some_and(|t| self.streams.held.contains(t))
    }
    /// A remote screen that carries sound, which plays while it is watched.
    pub fn sounding(&self, tile: &Tile) -> bool {
        tile.screen && tile.user != self.stage.me && self.streams.sounding.contains(&tile.user)
    }
    /// What of this person's reaches this side and does not decrypt.
    pub fn sealed(&self, user: &str) -> Sealed {
        self.streams.sealed.get(user).copied().unwrap_or_default()
    }
    /// Who watches this screen: you first when you do, then the others in the
    /// room's order. Your own screen never counts you.
    pub fn watchers(&self, tile: &Tile) -> Vec<&Member> {
        if !tile.screen || self.ended(tile) {
            return vec![];
        }
        let me = &self.stage.me;
        let watched = self.watching.as_ref().is_some_and(|w| w.user == tile.user);
        let others = self.streams.watchers.get(&tile.user);
        let people = self.participants().iter();
        let mine = people.clone().filter(|m| watched && &m.user_id == me);
        let theirs = people
            .filter(|m| &m.user_id != me && others.is_some_and(|who| who.contains(&m.user_id)));
        mine.chain(theirs).collect()
    }
    /// A picture that does not decrypt is no picture: none of theirs is
    /// kept, nor a screen of theirs in a window of its own.
    pub(super) fn drop_sealed(&mut self) {
        let sealed = &self.streams.sealed;
        self.stage
            .pictures
            .retain(|(t, _)| !sealed.get(&t.user).is_some_and(|s| s.video));
        if self.stage.pip.as_ref().is_some_and(|t| !self.pinnable(t)) {
            self.send_stage()
        }
    }
    pub fn ended(&self, tile: &Tile) -> bool {
        tile.screen && self.stage.ended.iter().any(|(user, _)| *user == tile.user)
    }
    /// The layout shows `count` tiles from `first`, counted in `tiles()`
    /// without the focused one. Their cameras are requested.
    pub fn show_tiles(&mut self, first: usize, count: usize) {
        if self.stage.shown != Some((first, count)) {
            self.stage.shown = Some((first, count));
            self.send_stage()
        }
    }
    pub fn track(&self, tile: &Tile) -> Option<&Track> {
        self.sources
            .iter()
            .find(|t| t.user == tile.user && (t.source == Source::Screen) == tile.screen)
    }
    /// Give the tile at `index` the stage. A remote screen is watched at the
    /// same time, in place of any other. The tile that has the stage and a
    /// share that ended take no click.
    pub fn focus_tile(&mut self, index: usize) {
        let Some(tile) = self.tiles().into_iter().nth(index) else {
            return;
        };
        if Some(&tile) == self.focused() || self.ended(&tile) {
            return;
        }
        if tile.screen && tile.user != self.stage.me {
            let track = self.track(&tile).cloned();
            self.stage.missed = None;
            if track != self.watching {
                self.watching = track;
                self.routes.listen = self.hearing();
            }
        }
        self.stage.focus = Some(tile);
        self.send_stage();
    }
    /// Back to the grid. A watched screen goes on playing in its tile.
    pub fn show_grid(&mut self) {
        self.stage.focus = None;
        self.send_stage();
    }
    pub fn stop_watching(&mut self) {
        self.watching = None;
        self.stage.missed = None;
        self.routes.listen = false;
        self.stage.focus = None;
        self.send_stage();
    }
    /// Keeps a screen in a window of its own: the watched one, or your
    /// own share while its preview shows. It is received, with its sound,
    /// while the stage is hidden, and goes when it can no longer show.
    pub fn pin(&mut self, tile: Option<Tile>) {
        let tile = tile.filter(|t| self.pinnable(t));
        if tile != self.stage.pip {
            self.stage.pip = tile;
            self.routes.listen = self.hearing();
            self.send_stage()
        }
    }
    pub fn pinned(&self) -> Option<&Tile> {
        self.stage.pip.as_ref()
    }
    fn pinnable(&self, t: &Tile) -> bool {
        t.screen
            && self.routes.monitor
            && !self.ended(t)
            && if t.user == self.stage.me {
                self.sharing() && !self.share_hidden
            } else {
                self.watching.is_some()
                    && self.watching.as_ref() == self.track(t)
                    && !self.sealed(&t.user).video
            }
    }
    /// The watched screen, while it is pinned.
    pub(super) fn pinned_remote(&self) -> Option<&Track> {
        let t = self.stage.pip.as_ref()?;
        if t.user == self.stage.me {
            None
        } else {
            self.watching.as_ref()
        }
    }
    pub(super) fn pinned_own(&self) -> bool {
        self.stage
            .pip
            .as_ref()
            .is_some_and(|t| t.user == self.stage.me)
    }
    /// The watched screen's sound plays wherever you are in the app, as on
    /// the web, until you stop watching.
    fn hearing(&self) -> bool {
        self.watching.is_some()
    }
    pub(super) fn wanted(&self) -> Vec<Track> {
        if !self.routes.monitor {
            return vec![];
        }
        if self.stage.hidden {
            return self.pinned_remote().cloned().into_iter().collect();
        }
        let mut tiles = self.tiles();
        tiles.retain(|t| Some(t) != self.focused());
        let (first, count) = self.stage.shown.unwrap_or((0, STREAMS));
        let mut wanted: Vec<Track> = self.watching.iter().cloned().collect();
        for tile in self
            .focused()
            .into_iter()
            .chain(tiles.iter().skip(first).take(count))
            .filter(|t| !t.screen)
        {
            if let Some(t) = self.track(tile)
                && !wanted.contains(t)
            {
                wanted.push(t.clone())
            }
        }
        wanted.truncate(STREAMS);
        wanted
    }
    /// The focused tile's picture, which gets the full layer.
    pub(super) fn focus_track(&self) -> Option<Track> {
        self.focused().and_then(|t| self.track(t)).cloned()
    }
    /// Remote screens that went away keep a tile that says so for a moment.
    pub(super) fn sources_changed(&mut self, before: &[Track]) {
        // A new media session gives the same pictures new sections: the
        // watched screen and the last pictures follow them.
        let sources = std::mem::take(&mut self.sources);
        for t in (self.watching.iter_mut()).chain(self.stage.pictures.iter_mut().map(|(t, _)| t)) {
            if let Some(s) = sources.iter().find(|s| s.same(t)) {
                t.clone_from(s)
            }
        }
        if let Some(missed) = &self.stage.missed
            && let Some(back) = sources.iter().find(|s| s.same(missed))
        {
            self.watching = Some(back.clone());
            self.stage.missed = None;
            self.routes.listen = true;
        }
        self.sources = sources;
        let live = |sources: &[Track], user: &str| {
            sources
                .iter()
                .any(|t| t.source == Source::Screen && t.user == user)
        };
        if self.routes.monitor {
            for t in before.iter().filter(|t| t.source == Source::Screen) {
                if !live(&self.sources, &t.user)
                    && !self.stage.ended.iter().any(|(user, _)| *user == t.user)
                {
                    self.stage.ended.push((t.user.clone(), 0))
                }
            }
        }
        let sources = std::mem::take(&mut self.sources);
        self.stage.ended.retain(|(user, _)| !live(&sources, user));
        self.sources = sources;
        self.send_stage();
    }
    /// Stamps new ended tiles and drops those past their time. True when one went.
    pub fn expire_ended(&mut self, now: u64) -> bool {
        for (_, at) in &mut self.stage.ended {
            if *at == 0 {
                *at = now + ENDED_MS
            }
        }
        let before = self.stage.ended.len();
        self.stage.ended.retain(|(_, at)| *at > now);
        let gone = self.stage.ended.len() != before;
        if gone {
            self.send_stage()
        }
        gone
    }
    pub fn ended_deadline(&self) -> Option<u64> {
        self.stage.ended.iter().map(|(_, at)| *at).min()
    }
    pub(super) fn send_stage(&mut self) {
        if self
            .watching
            .as_ref()
            .is_some_and(|t| !self.sources.contains(t))
        {
            self.stage.missed = self.watching.take();
            self.routes.listen = false;
        }
        if self.focused().is_some_and(|t| !self.tiles().contains(t)) {
            self.stage.focus = None;
        }
        if self.stage.pip.as_ref().is_some_and(|t| !self.pinnable(t)) {
            self.stage.pip = None;
            self.routes.listen = self.hearing();
        }
        let wanted = self.wanted();
        self.stage.pictures.retain(|(t, _)| wanted.contains(t));
        self.send()
    }
    /// Whether the stage shows somebody's camera or screen, yours included.
    pub fn pictured(&self) -> bool {
        let own = [&self.preview, &self.share_picture];
        !self.stage.hidden
            && (!self.stage.pictures.is_empty() || own.into_iter().any(Option::is_some))
    }
    /// Whether the screen in a window of its own has a picture.
    pub fn pinned_pictured(&self) -> bool {
        self.pinned().is_some_and(|t| self.frame(t).is_some())
    }
    /// The tile's newest picture, at its stream's own size.
    pub fn frame(&self, tile: &Tile) -> Option<&Arc<Picture>> {
        if tile.user == self.stage.me {
            let own = if tile.screen {
                &self.share_picture
            } else {
                &self.preview
            };
            return own.as_ref();
        }
        let track = self.track(tile)?;
        self.stage
            .pictures
            .iter()
            .find(|(t, _)| t == track)
            .map(|(_, reel)| reel.shown())
    }
    /// The last picture stays while its decoder restarts or stalls, until
    /// the next one, or until the track is no longer received.
    pub(super) fn picture(&mut self, t: Track, p: Arc<Picture>) {
        if self.sealed(&t.user).video || !self.wanted().contains(&t) {
            return;
        }
        match self.stage.pictures.iter_mut().find(|(old, _)| old == &t) {
            Some((_, reel)) => reel.put(p),
            None => self.stage.pictures.push((t, video::Reel::new(p))),
        }
    }
    /// Whether `picture` is one that shows, not one whose time is to come.
    pub fn shows_picture(&self, picture: &Arc<Picture>) -> bool {
        let mut reels = self.stage.pictures.iter();
        reels.any(|(_, reel)| reel.shown() == picture)
    }
    /// A window draws at `now`. True when the stage has other pictures from
    /// then on.
    pub fn turn_pictures(&mut self, now: Instant) -> bool {
        let reels = self.stage.pictures.iter_mut();
        reels.fold(false, |turned, (_, reel)| reel.turn(now) | turned)
    }
    /// When the next picture shows.
    pub fn next_picture(&self) -> Option<Instant> {
        let reels = self.stage.pictures.iter();
        reels.filter_map(|(_, reel)| reel.next()).min()
    }
}

/// What the stage remembers on this device: whether the strip of people
/// under a focus is hidden. The voice settings are an explicit save; this
/// is saved as it changes, as the web keeps it, in a file of its own.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Memory {
    version: u8,
    strip_hidden: bool,
}
fn read_memory(bytes: &[u8]) -> Option<bool> {
    let memory: Memory = serde_json::from_slice(bytes).ok()?;
    (memory.version == 1).then_some(memory.strip_hidden)
}
fn memory(strip_hidden: bool) -> Vec<u8> {
    serde_json::to_vec(&Memory {
        version: 1,
        strip_hidden,
    })
    .unwrap_or_default()
}
impl Controller {
    /// The stage's file beside the voice settings; none for a detached
    /// controller.
    fn memory_path(&self) -> Option<std::path::PathBuf> {
        let file = self.file.as_deref()?;
        Some(file.with_file_name("stage-v1.json"))
    }
    pub(super) fn load_stage_memory(&mut self) {
        let Some(path) = self
            .memory_path()
            .filter(|p| p.is_file() && !p.is_symlink())
        else {
            return;
        };
        let mut bytes = Vec::new();
        let read = std::fs::File::open(&path).and_then(|f| f.take(257).read_to_end(&mut bytes));
        if read.is_ok()
            && bytes.len() <= 256
            && let Some(hidden) = read_memory(&bytes)
        {
            self.strip_hidden = hidden;
        }
    }
    pub fn strip_hidden(&self) -> bool {
        self.strip_hidden
    }
    /// Hides or shows the strip, and remembers it. A controller with no
    /// settings file, or no call running on it, as in tests, remembers it
    /// only while it lives.
    pub fn hide_strip(&mut self, hidden: bool) {
        if hidden == self.strip_hidden {
            return;
        }
        self.strip_hidden = hidden;
        if !self.tx.is_closed()
            && let Some(path) = self.memory_path()
        {
            let _ = preferences::replace(&path, &memory(hidden));
        }
    }
}

/// A grey picture of that size.
#[cfg(test)]
pub(super) fn solid(width: u32, height: u32) -> Arc<Picture> {
    let data = vec![128; Picture::size(width, height)];
    Arc::new(Picture::new(width, height, data, Picture::stream_id()).unwrap())
}

#[test]
fn strip_memory_reads_back_and_refuses_other_files() {
    assert_eq!(read_memory(&memory(true)), Some(true));
    assert_eq!(read_memory(&memory(false)), Some(false));
    assert_eq!(read_memory(br#"{"version":2,"stripHidden":true}"#), None);
    assert_eq!(read_memory(b"[]"), None);
    // Nobody listens on the channel, so nothing is written.
    let (mut c, _) = fresh_controller(vec![], HashMap::new());
    c.hide_strip(true);
    // Leaving the stage, or the call, does not forget it.
    c.monitor(false);
    c.select(None);
    assert!(c.strip_hidden());
}
#[test]
fn strip_memory_is_kept_beside_the_voice_settings() {
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let (mut c, _rx) = fresh_controller(vec![], HashMap::new());
    c.file = Some(dir.join("voice-v1.json"));
    c.hide_strip(true);
    let (mut again, _rx) = fresh_controller(vec![], HashMap::new());
    again.file = c.file.clone();
    again.load_stage_memory();
    assert!(again.strip_hidden());
    c.hide_strip(false);
    let (mut shown, _rx) = fresh_controller(vec![], HashMap::new());
    shown.file = c.file.clone();
    shown.load_stage_memory();
    assert!(!shown.strip_hidden());
    std::fs::remove_dir_all(&dir).unwrap();
    // A controller with no settings file keeps it only while it lives.
    let (mut detached, _rx) = fresh_controller(vec![], HashMap::new());
    detached.hide_strip(true);
    assert!(!dir.exists());
}

#[test]
fn shown_tiles_watch_focus_and_leave_revoke_video_and_share_audio() {
    let (mut c, rx) = fresh_controller(
        vec![Channel {
            id: "room".into(),
            name: "R".into(),
        }],
        HashMap::new(),
    );
    c.select(Some(0));
    c.update(Update::Connected(1));
    let roster = |sequence, skip: &str| {
        Update::Roster(Roster {
            channel_id: "room".into(),
            sequence,
            participants: (0..10)
                .map(|i| Member {
                    user_id: i.to_string(),
                    display_name: "Test".into(),
                    muted: true,
                    ..Default::default()
                })
                .filter(|m| m.user_id != skip)
                .collect(),
        })
    };
    c.update(roster(1, ""));
    let mut tracks: Vec<_> = (1..10)
        .map(|i| Track {
            user: i.to_string(),
            mid: i.to_string(),
            stream: "camera".into(),
            source: Source::Camera,
        })
        .collect();
    tracks.push(Track {
        user: "1".into(),
        mid: "s".into(),
        stream: "screen".into(),
        source: Source::Screen,
    });
    c.update(Update::Sources(1, tracks.clone()));
    assert!(c.wanted().is_empty());
    c.open_stage("0");
    // The screen, you and four cameras before the first layout: no paging.
    assert_eq!(c.tiles().len(), 11);
    assert_eq!(c.wanted(), tracks[..4]);
    c.show_tiles(5, 6);
    assert_eq!(c.wanted(), tracks[3..9]);
    c.focus_tile(0);
    assert_eq!(c.watching(), Some(&tracks[9]));
    // Its sound comes with it, as on the web.
    assert!(c.listening());
    c.stage_hidden(true);
    assert!(c.listening() && c.wanted().is_empty());
    c.stage_hidden(false);
    assert_eq!(c.wanted()[0], tracks[9]);
    let screen_of_1 = Tile {
        user: "1".into(),
        screen: true,
    };
    assert!(!c.held(&screen_of_1) && !c.sounding(&screen_of_1));
    c.update(Update::Streams(
        1,
        Streams {
            held: vec![tracks[9].clone()],
            sounding: vec!["1".into()],
            ..Default::default()
        },
    ));
    assert!(c.held(&screen_of_1) && c.sounding(&screen_of_1));
    assert_eq!(c.wanted()[0], tracks[9]);
    assert_eq!(c.wanted().len(), STREAMS);
    c.focus_tile(0);
    assert!(c.focused().is_some_and(|t| t.screen));
    c.show_grid();
    assert!(c.focused().is_none() && c.listening());
    c.show_tiles(0, 3);
    assert_eq!(c.wanted(), [tracks[9].clone(), tracks[0].clone()]);
    let picture = solid(1280, 720);
    c.picture(tracks[5].clone(), picture.clone());
    c.picture(tracks[0].clone(), solid(320, 180));
    // A layer switch brings another size: the newest picture shows.
    c.picture(tracks[0].clone(), picture.clone());
    let one = Tile {
        user: "1".into(),
        screen: false,
    };
    assert_eq!(c.frame(&one).map(|p| p.serial()), Some(picture.serial()));
    // One whose time is to come waits for it, whichever window draws.
    let now = Instant::now();
    let later = |ms| now + Duration::from_millis(ms);
    let timed = |ms| {
        let data = vec![128; Picture::size(8, 8)];
        Arc::new(Picture::new(8, 8, data, 1).unwrap().at(later(ms)))
    };
    let (first, second) = (timed(20), timed(40));
    c.picture(tracks[0].clone(), first.clone());
    c.picture(tracks[0].clone(), second.clone());
    assert!(c.shows_picture(&picture) && !c.shows_picture(&first));
    assert!(!c.turn_pictures(now) && c.next_picture() == Some(later(20)));
    assert!(c.turn_pictures(later(20)) && c.shows_picture(&first));
    assert_eq!(c.next_picture(), Some(later(40)));
    assert!(c.turn_pictures(later(41)) && c.frame(&one) == Some(&second));
    assert!(c.next_picture().is_none() && !c.turn_pictures(later(80)));
    // Pictures that do not decrypt are none, and none waits for the first
    // one that does.
    let sealed = |audio, video| Streams {
        sealed: [("1".to_owned(), Sealed { audio, video })].into(),
        ..Default::default()
    };
    c.update(Update::Streams(1, sealed(true, false)));
    assert!(c.sealed("1").audio && !c.sealed("2").audio && c.frame(&one).is_some());
    c.update(Update::Streams(1, sealed(false, true)));
    assert!(c.frame(&one).is_none());
    c.picture(tracks[0].clone(), solid(320, 180));
    assert!(c.frame(&one).is_none());
    c.update(Update::Streams(1, Streams::default()));
    assert!(c.frame(&one).is_none());
    c.picture(tracks[0].clone(), picture.clone());
    assert_eq!(c.frame(&one).map(|p| p.serial()), Some(picture.serial()));
    assert_eq!(c.stage.pictures.len(), 1);
    // A person who leaves while focused gives the stage back to the grid.
    c.focus_tile(3);
    assert_eq!(c.focused().map(|t| t.user.as_str()), Some("2"));
    assert_eq!(c.focus_track(), Some(tracks[1].clone()));
    c.update(roster(2, "2"));
    assert!(c.focused().is_none());
    // A screen that ends says so for a moment, then its tile goes.
    c.focus_tile(0);
    tracks.pop();
    c.update(Update::Sources(1, tracks.clone()));
    let screen = Tile {
        user: "1".into(),
        screen: true,
    };
    assert!(!c.listening() && c.watching().is_none());
    assert!(c.ended(&screen) && c.focused() == Some(&screen));
    c.focus_tile(0);
    assert!(c.watching().is_none());
    assert!(!c.expire_ended(100));
    assert_eq!(c.ended_deadline(), Some(3100));
    assert!(c.expire_ended(3100));
    assert!(!c.tiles().contains(&screen) && c.focused().is_none());
    c.capture(Some(Source::Screen));
    c.capture(Some(Source::Camera));
    let share = rx.borrow().as_ref().unwrap().sharing.clone().unwrap();
    let cam = rx.borrow().as_ref().unwrap().capture.clone().unwrap();
    c.monitor(false);
    assert!(!share.revoked() && rx.borrow().as_ref().unwrap().wanted.is_empty());
    c.stop(Source::Screen);
    assert!(share.revoked() && !cam.revoked());
    c.select(None);
    assert!(cam.revoked());
}

#[test]
fn own_screen_preview_shows_until_hidden_and_stops_with_the_share() {
    let (mut c, rx) = fresh_controller(
        vec![Channel {
            id: "room".into(),
            name: "R".into(),
        }],
        HashMap::new(),
    );
    c.select(Some(0));
    c.update(Update::Connected(1));
    c.open_stage("0");
    let monitor = |rx: &Receiver| rx.borrow().as_ref().is_some_and(|t| t.share_monitor);
    assert!(!monitor(&rx));
    c.capture(Some(Source::Screen));
    assert!(c.sharing() && monitor(&rx));
    let mine = Tile {
        user: "0".into(),
        screen: true,
    };
    let picture = solid(2560, 1440);
    let epoch = c.share_epoch;
    // Another share's picture never shows.
    c.update(Update::SharePreview(1, epoch - 1, picture.clone()));
    assert!(c.frame(&mine).is_none());
    c.update(Update::SharePreview(1, epoch, picture.clone()));
    assert_eq!(c.frame(&mine).map(|p| p.serial()), Some(picture.serial()));
    // Hidden: the picture goes, and the decoder with it.
    c.hide_share_preview(true);
    assert!(c.share_preview_hidden() && c.frame(&mine).is_none() && !monitor(&rx));
    c.update(Update::SharePreview(1, epoch, picture.clone()));
    assert!(c.frame(&mine).is_none());
    c.hide_share_preview(false);
    assert!(monitor(&rx));
    c.update(Update::SharePreview(1, epoch, picture.clone()));
    c.stage_hidden(true);
    assert!(c.frame(&mine).is_none() && !monitor(&rx));
    c.stage_hidden(false);
    c.update(Update::SharePreview(1, epoch, picture.clone()));
    assert!(c.frame(&mine).is_some());
    c.stop(Source::Screen);
    assert!(c.frame(&mine).is_none() && !monitor(&rx));
    c.hide_share_preview(true);
    c.select(None);
    assert!(!c.share_preview_hidden());
}

#[test]
fn a_pinned_screen_stays_while_the_stage_is_hidden_and_goes_with_its_watch() {
    let (mut c, rx) = fresh_controller(
        vec![Channel {
            id: "room".into(),
            name: "R".into(),
        }],
        HashMap::new(),
    );
    c.select(Some(0));
    c.update(Update::Connected(1));
    let track = |user: &str, mid: &str, source| Track {
        user: user.into(),
        mid: mid.into(),
        stream: mid.into(),
        source,
    };
    let screen = track("1", "s", Source::Screen);
    let sources = vec![
        track("1", "c", Source::Camera),
        screen.clone(),
        track("2", "t", Source::Screen),
    ];
    c.update(Update::Sources(1, sources));
    c.open_stage("0");
    let theirs = Tile {
        user: "1".into(),
        screen: true,
    };
    let at = |c: &Controller, user: &str| c.tiles().iter().position(|t| t.screen && t.user == user);
    // Only the watched screen can be pinned.
    c.pin(Some(theirs.clone()));
    assert!(c.pinned().is_none());
    c.focus_tile(at(&c, "1").unwrap());
    c.pin(Some(theirs.clone()));
    assert_eq!(c.pinned(), Some(&theirs));
    // Hidden, the stage asks only for the pinned screen's picture, at full
    // size.
    c.stage_hidden(true);
    assert_eq!(c.wanted(), std::slice::from_ref(&screen));
    assert!(c.listening());
    let sent = |rx: &Receiver| {
        rx.borrow()
            .as_ref()
            .map(|t| (t.watching.clone(), t.focus.clone()))
    };
    assert_eq!(
        sent(&rx),
        Some((Some(screen.clone()), Some(screen.clone())))
    );
    c.picture(screen.clone(), solid(1920, 1080));
    assert!(c.frame(&theirs).is_some());
    // Without the pin it is still watched, by its sound alone.
    c.pin(None);
    assert!(c.wanted().is_empty() && c.listening());
    assert_eq!(sent(&rx), Some((Some(screen.clone()), None)));
    c.stage_hidden(false);
    c.pin(Some(theirs.clone()));
    // A screen that stops decrypting has nothing to show in its window.
    let sealed = Sealed {
        audio: false,
        video: true,
    };
    c.update(Update::Streams(
        1,
        Streams {
            sealed: [("1".to_owned(), sealed)].into(),
            ..Default::default()
        },
    ));
    assert!(c.pinned().is_none() && c.watching() == Some(&screen));
    c.pin(Some(theirs.clone()));
    assert!(c.pinned().is_none());
    c.update(Update::Streams(1, Streams::default()));
    c.pin(Some(theirs.clone()));
    // Watching another screen takes the pin away.
    c.focus_tile(at(&c, "2").unwrap());
    assert!(c.pinned().is_none());
    // Your own share, while its preview shows.
    c.capture(Some(Source::Screen));
    let mine = Tile {
        user: "0".into(),
        screen: true,
    };
    c.pin(Some(mine.clone()));
    assert_eq!(c.pinned(), Some(&mine));
    c.stage_hidden(true);
    let monitor = |rx: &Receiver| rx.borrow().as_ref().is_some_and(|t| t.share_monitor);
    assert!(monitor(&rx) && c.wanted().is_empty());
    c.update(Update::SharePreview(1, c.share_epoch, solid(1920, 1080)));
    assert!(c.frame(&mine).is_some());
    c.hide_share_preview(true);
    assert!(c.pinned().is_none() && !monitor(&rx));
    // Stopping the share, or closing the stage, takes it away too.
    c.hide_share_preview(false);
    c.stage_hidden(false);
    c.pin(Some(mine.clone()));
    c.stop(Source::Screen);
    assert!(c.pinned().is_none());
    c.capture(Some(Source::Screen));
    c.pin(Some(mine.clone()));
    c.monitor(false);
    assert!(c.pinned().is_none());
}

#[test]
fn a_watched_screen_follows_a_new_session_onto_its_new_section() {
    let (mut c, rx) = fresh_controller(
        vec![Channel {
            id: "room".into(),
            name: "R".into(),
        }],
        HashMap::new(),
    );
    c.select(Some(0));
    c.update(Update::Connected(1));
    let track = |source, mid: &str| Track {
        user: "1".into(),
        stream: if source == Source::Screen {
            "screen"
        } else {
            "camera"
        }
        .into(),
        mid: mid.into(),
        source,
    };
    c.update(Update::Sources(
        1,
        vec![track(Source::Camera, "3"), track(Source::Screen, "4")],
    ));
    c.open_stage("0");
    let theirs = Tile {
        user: "1".into(),
        screen: true,
    };
    let at = c.tiles().iter().position(|t| *t == theirs).unwrap();
    c.focus_tile(at);
    c.pin(Some(theirs.clone()));
    c.picture(track(Source::Screen, "4"), solid(960, 540));
    // The same two pictures, on the sections the next session gives them.
    c.update(Update::Sources(
        1,
        vec![track(Source::Camera, "7"), track(Source::Screen, "6")],
    ));
    let moved = track(Source::Screen, "6");
    assert_eq!(c.watching, Some(moved.clone()));
    assert_eq!(c.pinned(), Some(&theirs));
    assert!(c.listening() && c.frame(&theirs).is_some());
    let sent = rx.borrow().as_ref().map(|t| t.watching.clone());
    assert_eq!(sent, Some(Some(moved)));
}

#[cfg(feature = "fixtures")]
impl Controller {
    pub fn fixture_tracks(&mut self) {
        let tracks = self
            .participants()
            .iter()
            .take(2)
            .enumerate()
            .map(|(i, m)| Track {
                user: m.user_id.clone(),
                stream: i.to_string(),
                mid: i.to_string(),
                source: if i == 0 {
                    Source::Screen
                } else {
                    Source::Camera
                },
            })
            .collect();
        self.fixture_sources(tracks);
    }
    /// A picture of your own camera, as its preview decoder would give it.
    pub fn fixture_camera_preview(&mut self, picture: Arc<Picture>) {
        self.update(Update::Preview(self.generation, self.video_epoch, picture));
    }
    /// The camera as it is while the system opens it.
    pub fn fixture_camera_opens(&mut self) {
        self.capture(Some(Source::Camera));
        self.camera_opens = true;
    }
    /// A picture of your own share, as its decoder would give it.
    pub fn fixture_share_preview(&mut self, picture: Arc<Picture>) {
        self.update(Update::SharePreview(
            self.generation,
            self.share_epoch,
            picture,
        ));
    }
    /// The tracks, every shared screen with its sound.
    fn fixture_sources(&mut self, tracks: Vec<Track>) {
        let sounding = tracks
            .iter()
            .filter(|t| t.source == Source::Screen)
            .map(|t| t.user.clone())
            .collect();
        self.update(Update::Sources(self.generation, tracks));
        let streams = Streams {
            sounding,
            ..Default::default()
        };
        self.update(Update::Streams(self.generation, streams));
    }
    /// Seat `people` synthetic members in the joined room. The first
    /// `cameras` publish a camera and the first person also shares a screen.
    pub fn fixture_crowd(&mut self, people: usize, cameras: usize) {
        let Some(i) = self.current else { return };
        let members: Vec<_> = (0..people)
            .map(|n| Member {
                user_id: format!("Osoba {n}"),
                display_name: format!("Osoba {}", n + 1),
                muted: n % 3 == 2,
                ..Default::default()
            })
            .collect();
        let mut tracks: Vec<_> = members
            .iter()
            .take(cameras)
            .enumerate()
            .map(|(n, m)| Track {
                user: m.user_id.clone(),
                stream: "camera".into(),
                mid: format!("c{n}"),
                source: Source::Camera,
            })
            .collect();
        if let Some(m) = members.first() {
            tracks.push(Track {
                user: m.user_id.clone(),
                stream: "screen".into(),
                mid: "s".into(),
                source: Source::Screen,
            })
        }
        self.members.insert(self.rooms[i].id.clone(), members);
        self.fixture_sources(tracks);
    }
}

#[test]
fn a_room_keeps_its_people_after_a_call_that_failed_here() {
    let room = |id: &str| Channel {
        id: id.into(),
        name: id.into(),
    };
    let (mut c, _rx) = fresh_controller(vec![room("a"), room("room")], HashMap::new());
    c.select(Some(1));
    // From the first moment, connected or not.
    assert_eq!(c.place(), Some(1));
    c.update(Update::Connected(1));
    c.open_stage("0");
    c.update(Update::Roster(Roster {
        channel_id: "room".into(),
        sequence: 1,
        participants: vec![Member {
            user_id: "1".into(),
            display_name: "Mira".into(),
            ..Default::default()
        }],
    }));
    assert_eq!(c.tiles().len(), 2);
    c.update(Update::Failed(1, "lost"));
    assert!(c.current.is_none() && c.place() == Some(1));
    // They are still there; you are not.
    assert_eq!(c.participants().len(), 1);
    c.open_stage("0");
    assert_eq!(c.tiles().len(), 1);
    // Left for good, there is no room to show.
    c.select(None);
    assert!(c.place().is_none() && c.participants().is_empty());
}
