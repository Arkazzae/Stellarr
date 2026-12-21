//! What runs on the channel of the call you are in while you are not inside
//! it, as the web's `CallStage` has it from `ActivitiesProvider`: the call's
//! bar offers one press to join it. A join that failed and an activity that
//! ended there are said for a moment. The stage draws all three; this keeps
//! them.
use super::*;
use stellarr_client::chat_ops::activities::Live;

/// The activity the call's bar offers to join.
#[allow(dead_code)] // The call's bar draws it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LiveActivity<'a> {
    pub install: &'a str,
    pub name: &'a str,
    pub inside: usize,
    pub seats: Option<usize>,
    /// No seat is left for you.
    pub full: bool,
    /// You are on your way in.
    pub joining: bool,
}

/// A channel's activity you asked for from outside its call: the call comes
/// first, and the activity once the call connects.
pub(super) struct Toward {
    channel: String,
    pub(super) until: u64,
}
/// `JOIN_WAIT_MS`: how long the call may take.
const JOIN_WAIT: u64 = 20_000;

#[derive(Default)]
pub(super) struct Call {
    /// The call's channel, once connected.
    room: Option<String>,
    /// You are inside what runs there.
    inside: bool,
    /// Its list was read since either changed.
    known: bool,
    /// The text channel that was open when the list was last asked for: an
    /// answer that arrives after another one opened is dropped.
    asked: Option<usize>,
    /// What runs there, and its entry in the list.
    live: Option<(Live, Option<Box<Entry>>)>,
    error: Option<Notice>,
    ended: Option<Notice>,
}
impl Call {
    /// The channel whose list is read again when the hub says it changed.
    pub(super) fn watched(&self) -> Option<&str> {
        self.room.as_deref().filter(|_| !self.inside)
    }
    pub(super) fn listed(&mut self, place: &str, library: &Library) {
        if self.watched() != Some(place) {
            return;
        }
        self.known = true;
        self.live = library.live.as_ref().map(|l| {
            let same = |e: &&Entry| e.install.eq_ignore_ascii_case(&l.install);
            let entry = library.activities.iter().find(same);
            (l.clone(), entry.map(|e| Box::new(e.clone())))
        });
    }
    /// This install is what runs on the call's channel.
    pub(super) fn runs(&self, place: &str, install: &str) -> bool {
        self.watched() == Some(place)
            && (self.live.as_ref()).is_some_and(|(l, _)| l.install.eq_ignore_ascii_case(install))
    }
    pub(super) fn refused(&mut self, words: &str) {
        self.error = Some(Notice::new(words.into()))
    }
    pub(super) fn ended(&mut self, place: &str, words: String) {
        if self.room.as_deref() == Some(place) {
            self.ended = Some(Notice::new(words))
        }
    }
    /// An activity started: what was said before it no longer matters.
    pub(super) fn started(&mut self) {
        self.error = None;
        self.ended = None;
    }
    pub(super) fn notices(&self) -> impl Iterator<Item = &Notice> {
        self.error.iter().chain(&self.ended)
    }
    pub(super) fn tick(&mut self, now: u64) -> bool {
        Notice::tick(&mut self.error, now) | Notice::tick(&mut self.ended, now)
    }
}

impl ChatScene {
    /// Follows the call: another channel, or going inside its activity and
    /// out again, asks for its list anew.
    pub(super) fn follow_call(&mut self) {
        let room = self.voice_channel().map(|r| r.id.as_str());
        let inside = (self.activity.session.as_ref()).is_some_and(|s| Some(&*s.place) == room);
        let c = &self.activity.call;
        if (c.room.as_deref(), c.inside) != (room, inside) {
            let moved = c.room.as_deref() != room;
            let room = room.map(str::to_owned);
            let c = &mut self.activity.call;
            let (error, ended) = (c.error.take(), c.ended.take());
            *c = Call {
                room,
                inside,
                error: error.filter(|_| !moved),
                ended: ended.filter(|_| !moved),
                ..Call::default()
            };
        }
        let c = &mut self.activity.call;
        if c.watched().is_some() && !c.known && c.asked != Some(self.active) {
            c.asked = Some(self.active);
            self.pending_changes.activity = true;
        }
    }
    /// Into the activity on this voice channel of the open server, from
    /// wherever you are, as the web's `join`: back to it when you are inside,
    /// at once when you are in its call, and otherwise into the call first.
    #[allow(dead_code)] // The rail's rows press it.
    pub(crate) fn join_channel_activity(&mut self, channel: &str) {
        let a = &self.activity;
        if a.launching.is_some() || a.toward.is_some() {
            return;
        }
        let inside = |s: &Session| s.voice() && s.place == channel;
        if a.session.as_ref().is_some_and(|s| inside(s)) {
            return self.open_call_view();
        }
        if self.voice_channel().is_some_and(|r| r.id == channel) {
            self.open_call_view();
        } else {
            let rooms = self.voice.iter().flat_map(|v| &v.rooms);
            let Some(room) = rooms.map(|r| &r.id).position(|id| id == channel) else {
                return;
            };
            self.activate(Control::Voice(room));
        }
        self.activity.call.error = None;
        self.activity.toward = Some(Toward {
            channel: channel.into(),
            until: self.activity.clock + JOIN_WAIT,
        });
        self.sync_body();
    }
    /// The way into a channel's activity: on once its call is connected and
    /// its list read, given up when the call fails, goes elsewhere or takes
    /// too long.
    pub(super) fn follow_toward(&mut self) {
        let Some(t) = &self.activity.toward else {
            return;
        };
        let call = self.voice.as_ref().filter(|v| v.direct().is_none());
        let room = call.and_then(|v| v.rooms.get(v.current?));
        let failed = call.is_none_or(|v| v.problem.is_some() && !v.connected);
        if failed || room.is_none_or(|r| r.id != t.channel) {
            // The call's own dock says why.
            self.activity.toward = None;
            return;
        }
        let late = self.activity.clock >= t.until;
        let c = &self.activity.call;
        if c.known && c.watched() == Some(&*t.channel) {
            self.activity.toward = None;
            if self.live_activity().is_some() {
                return self.join_live_activity();
            }
        } else if !late {
            return;
        }
        self.activity.toward = None;
        self.activity.call.refused(web!("activities.error.seat"))
    }
    /// What runs on the call's channel while you are not inside it. None
    /// while nothing does, and until its list was read.
    pub(crate) fn live_activity(&self) -> Option<LiveActivity<'_>> {
        let c = &self.activity.call;
        let place = c.watched()?;
        let (live, entry) = c.live.as_ref()?;
        let joining =
            |(p, i): &(String, String)| p == place && i.eq_ignore_ascii_case(&live.install);
        Some(LiveActivity {
            install: &live.install,
            // An older server leaves the name to the list.
            name: match entry {
                Some(e) if live.name.is_empty() => &e.name,
                _ => &live.name,
            },
            inside: live.participants.len(),
            seats: live.seats,
            full: live.full(&self.shell.me_id),
            joining: self.activity.launching.as_ref().is_some_and(joining),
        })
    }
    /// Into the activity that runs on the call's channel, in one press. Once
    /// inside, the call's view opens with it; a refusal is said for a moment
    /// (`live_activity_error`).
    pub(crate) fn join_live_activity(&mut self) {
        let Some(live) = self.live_activity() else {
            return;
        };
        if live.full || self.activity.launching.is_some() || self.live.is_none() {
            return;
        }
        let c = &mut self.activity.call;
        c.error = None;
        let (Some(place), Some((_, entry))) = (c.room.clone(), c.live.clone()) else {
            return;
        };
        let refusal = match &entry {
            Some(e) => self.unsupported(e),
            // It runs here, but not for this app.
            None => Some(web!("activities.unsupported.desktop")),
        };
        match (entry, refusal) {
            (Some(e), None) => self.launch(place, &e),
            (_, words) => self.activity.call.refused(words.unwrap_or_default()),
        }
    }
    /// Why the last join from the call failed, for a moment.
    #[allow(dead_code)] // The call's bar says it.
    pub(crate) fn live_activity_error(&self) -> Option<&str> {
        self.activity.call.error.as_ref().map(|n| n.text.as_str())
    }
    /// That the activity you were inside in this call ended, for a moment.
    #[allow(dead_code)] // The call's stage says it.
    pub(crate) fn call_activity_ended(&self) -> Option<&str> {
        self.activity.call.ended.as_ref().map(|n| n.text.as_str())
    }
}
