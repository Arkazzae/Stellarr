//! The call's keys while another window has the keyboard: which of them the
//! person wants to work there, kept with this computer, and how far the
//! system lets them. How each system is asked about a key is the app's; here
//! is only what it may look for, and when: the chosen keys, during a call.
use super::{
    keys::{Chord, TALK},
    *,
};
use serde::Serialize;

/// The keys one switch is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Talk,
    /// Muting the microphone and the sound, the first two shortcuts.
    Mutes,
}
impl Which {
    /// The switch for the shortcut at that place; most have none.
    pub fn of(action: usize) -> Option<Self> {
        match action {
            TALK => Some(Self::Talk),
            0 | 1 => Some(Self::Mutes),
            _ => None,
        }
    }
}

/// The switches as they are kept.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Choice {
    /// None until the person chooses, which goes by the system.
    pub talk: Option<bool>,
    /// Off until turned on: other programs have the same shortcuts, and one
    /// pressed there for them would unmute a person who does not know.
    pub mutes: bool,
}

/// How the system lets the app hear a key outside its windows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Way {
    /// Not known yet.
    #[default]
    Unknown,
    /// Not at all.
    None,
    /// Without asking.
    Free,
    /// With the person's leave, which they gave or did not.
    Leave(bool),
    /// The desktop gives the keys and says when they are pressed. What it
    /// calls the key of each shortcut, once it has given any: empty for a
    /// shortcut without one.
    Desktop(Vec<(usize, String)>),
}

/// What the app is to ask the system for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// The leave, or the keys.
    Leave,
    /// Its settings, where the leave is given.
    Settings,
}

#[derive(Debug, Default)]
pub(super) struct Outside {
    pub choice: Choice,
    way: Way,
    asks: Option<Ask>,
    /// The switch the system was asked for last.
    asked: Option<Which>,
    /// The desktop gave no keys.
    refused: bool,
    /// The talk key's release is heard outside the windows too.
    hears: bool,
}

impl Controller {
    pub fn outside_way(&self) -> &Way {
        &self.outside.way
    }
    /// What the system allows, as the app finds it.
    pub fn outside_allows(&mut self, way: Way) {
        self.outside.way = way;
    }
    /// Whether the switch is on. The talk key's starts on where nobody has
    /// to be asked.
    pub fn works_outside(&self, which: Which) -> bool {
        let Outside { choice, way, .. } = &self.outside;
        *way != Way::None
            && match which {
                Which::Talk => choice.talk.unwrap_or(*way == Way::Free),
                Which::Mutes => choice.mutes,
            }
    }
    /// Whether the talk key is heard outside now: turned on, and the system
    /// lets it.
    pub fn talks_outside(&self) -> bool {
        let heard = matches!(
            self.outside.way,
            Way::Free | Way::Leave(true) | Way::Desktop(_)
        );
        heard && self.works_outside(Which::Talk)
    }
    pub fn set_outside(&mut self, which: Which, on: bool) {
        match which {
            Which::Talk => self.outside.choice.talk = Some(on),
            Which::Mutes => self.outside.choice.mutes = on,
        }
        self.outside.refused = false;
        if on {
            self.ask_outside(which);
        }
        self.note_settings();
    }
    fn ask_outside(&mut self, which: Which) {
        self.outside.asked = Some(which);
        self.outside.asks = Some(Ask::Leave);
    }
    /// A shortcut was given a key: a desktop that gives keys is asked for
    /// this one while the person is at it, not in the middle of a call.
    pub fn outside_rebound(&mut self, action: usize) {
        let given = matches!(self.outside.way, Way::Desktop(_));
        if let Some(which) = Which::of(action).filter(|w| given && self.works_outside(*w)) {
            self.ask_outside(which)
        }
    }
    pub fn open_outside_settings(&mut self) {
        self.outside.asks = Some(Ask::Settings);
    }
    pub fn take_outside_ask(&mut self) -> Option<Ask> {
        self.outside.asks.take()
    }
    /// The desktop gave no keys. The switch goes off again, as it would ask
    /// anew at every call; when nobody has just turned one on, both do.
    pub fn outside_refused(&mut self) {
        let asked = self.outside.asked.take();
        let Choice { talk, mutes } = &mut self.outside.choice;
        if asked != Some(Which::Mutes) {
            *talk = Some(false)
        }
        if asked != Some(Which::Talk) {
            *mutes = false
        }
        self.outside.refused = true;
        self.note_settings();
    }
    pub fn was_outside_refused(&self) -> bool {
        self.outside.refused
    }
    /// The shortcuts that are to work outside, by their places, whether or
    /// not they have anything to do now.
    pub fn outside_keys(&self) -> Vec<(usize, Chord)> {
        let bound = self.keys.0.iter().enumerate();
        bound
            .filter(|(i, _)| Which::of(*i).is_some_and(|which| self.works_outside(which)))
            .filter_map(|(i, key)| Some((i, key.clone()?)))
            .collect()
    }
    /// The keys to look for now: none outside a call, and the talk key only
    /// while it is what opens the microphone. A desktop is asked for all of
    /// them together, since one of them forgets those it is not asked for.
    pub fn outside_watch(&self) -> Vec<(usize, Chord)> {
        let whole = match self.outside.way {
            Way::Free | Way::Leave(true) => false,
            Way::Desktop(_) => true,
            Way::Unknown | Way::None | Way::Leave(false) => return vec![],
        };
        if self.current.is_none() {
            return vec![];
        }
        let mut keys = self.outside_keys();
        let used = |i: usize| i != TALK || self.push_to_talk();
        if !whole {
            keys.retain(|(i, _)| used(*i));
        } else if !keys.iter().any(|(i, _)| used(*i)) {
            keys.clear();
        }
        keys
    }
    /// Whether the talk key's release is heard after the window loses the
    /// keyboard.
    pub fn hear_outside(&mut self, hears: bool) {
        self.outside.hears = hears;
    }
    /// The window lost the keyboard: the talk key is let go of at once,
    /// unless its release is heard outside the window too.
    pub fn leave_window(&mut self) {
        if !self.outside.hears {
            self.stop_talking()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(code: &str, ctrl: bool) -> Chord {
        Chord {
            code: code.into(),
            ctrl,
            alt: false,
            shift: false,
            meta: false,
        }
    }
    fn places(keys: Vec<(usize, Chord)>) -> Vec<usize> {
        keys.into_iter().map(|(i, _)| i).collect()
    }
    /// In a call, with push to talk and a key for it.
    fn called(way: Way) -> Controller {
        let room = Channel {
            id: "1".into(),
            name: "r".into(),
        };
        let (mut v, _) = fresh_controller(vec![room], HashMap::new());
        v.keys.assign(TALK, Some(chord("F8", false))).unwrap();
        v.set_push_to_talk(true);
        v.outside_allows(way);
        v.select(Some(0));
        v
    }

    #[test]
    fn only_a_calls_own_keys_are_looked_for_and_only_when_wanted() {
        let mut v = called(Way::Free);
        assert_eq!(places(v.outside_watch()), [TALK]);
        v.set_outside(Which::Mutes, true);
        assert_eq!(places(v.outside_watch()), [0, 1, TALK]);
        // Voice activity has no use for the talk key.
        v.set_push_to_talk(false);
        assert_eq!(places(v.outside_watch()), [0, 1]);
        v.set_push_to_talk(true);
        v.set_outside(Which::Talk, false);
        v.keys.assign(1, None).unwrap();
        assert_eq!(places(v.outside_watch()), [0]);
        v.select(None);
        assert!(v.outside_watch().is_empty());
    }
    #[test]
    fn nothing_is_looked_for_where_the_system_does_not_let_it() {
        for way in [Way::Unknown, Way::None, Way::Leave(false)] {
            let mut v = called(way.clone());
            assert!(!v.works_outside(Which::Talk), "{way:?}");
            v.set_outside(Which::Talk, true);
            v.set_outside(Which::Mutes, true);
            assert!(
                v.outside_watch().is_empty() && !v.talks_outside(),
                "{way:?}"
            );
        }
        // With the leave it still takes the person to turn it on.
        let mut v = called(Way::Leave(true));
        assert!(v.outside_watch().is_empty());
        v.set_outside(Which::Talk, true);
        assert_eq!(v.take_outside_ask(), Some(Ask::Leave));
        assert_eq!(v.take_outside_ask(), None);
        assert_eq!(places(v.outside_watch()), [TALK]);
    }
    #[test]
    fn a_desktop_is_asked_for_all_the_keys_or_for_none() {
        let mut v = called(Way::Desktop(vec![]));
        assert!(v.outside_watch().is_empty());
        v.set_outside(Which::Talk, true);
        v.set_push_to_talk(false);
        assert!(v.outside_watch().is_empty());
        v.set_outside(Which::Mutes, true);
        assert_eq!(places(v.outside_watch()), [0, 1, TALK]);
        // A new key for one of them is asked for at once, another is not.
        assert_eq!(v.take_outside_ask(), Some(Ask::Leave));
        v.outside_rebound(2);
        assert_eq!(v.take_outside_ask(), None);
        v.outside_rebound(TALK);
        assert_eq!(v.take_outside_ask(), Some(Ask::Leave));
    }
    #[test]
    fn a_refusal_turns_off_the_switch_that_asked() {
        let mut v = called(Way::Desktop(vec![]));
        v.set_outside(Which::Talk, true);
        v.set_outside(Which::Mutes, true);
        v.outside_refused();
        assert!(v.works_outside(Which::Talk) && !v.works_outside(Which::Mutes));
        assert!(v.was_outside_refused());
        // One at a call's start, which nobody asked for just now.
        v.outside_refused();
        assert!(!v.works_outside(Which::Talk));
        v.set_outside(Which::Talk, true);
        assert!(!v.was_outside_refused());
    }
    #[test]
    fn leaving_the_window_lets_the_talk_key_go_unless_it_is_heard_outside() {
        let mut v = called(Way::Free);
        v.talk(true);
        v.hear_outside(true);
        v.leave_window();
        assert!(v.talking());
        v.hear_outside(false);
        v.leave_window();
        assert!(!v.talking());
    }
}
