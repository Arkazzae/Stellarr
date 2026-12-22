//! A server event with its current date, as a list, an answer or the message
//! announcing it carries it, and how copies of one event are put together.
use serde::{Deserialize, Deserializer, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Meeting {
    pub revision: u64,
    pub time_zone: String,
    pub repeat: String,
    pub seats: Option<u32>,
    pub announce_message_id: Option<String>,
    pub my_position: Option<u32>,
    pub id: String,
    pub server_id: String,
    pub occurrence_id: String,
    pub name: String,
    pub description: Option<String>,
    pub place: Place,
    pub starts_at: String,
    pub ends_at: Option<String>,
    /// The reader's own place: "none", "signed" or "waiting". None in a copy
    /// read for everyone, which cannot say.
    pub mine: Option<String>,
    pub signed_up: u64,
    pub waiting: u64,
    pub state: String,
    /// When a running event started; the card says "since" this time.
    #[serde(default)]
    pub live_since: Option<String>,
    /// The first people signed up, for the card's faces.
    #[serde(default)]
    pub faces: Vec<Person>,
    /// Who made it; they may change and cancel it.
    #[serde(default)]
    pub created_by: Option<String>,
    /// The revision `mine` is from. It and the rest may arrive in either
    /// order. Not on the wire.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mine_revision: Option<u64>,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    pub channel_id: Option<String>,
    pub text: Option<String>,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub id: String,
    pub display_name: String,
}
/// The reader's own place in an event, as it changed.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Signup {
    pub event_id: String,
    pub occurrence_id: String,
    pub revision: u64,
    pub mine: String,
    #[serde(default)]
    pub my_position: Option<u32>,
}

impl Meeting {
    /// The first copy of an event, to be held and added to.
    pub fn held(mut self) -> Self {
        if self.mine.is_some() && self.mine_revision.is_none() {
            self.mine_revision = Some(self.revision)
        }
        self
    }
    /// Takes in another copy; true when it told anything new. An older one
    /// is dropped. One read for everyone leaves the reader's own place as it
    /// was, unless the event moved on to a new date, which nobody has signed
    /// up for yet.
    pub fn merge(&mut self, new: &Self) -> bool {
        let newer = new.revision > self.revision;
        if new.revision < self.revision || !newer && new.occurrence_id != self.occurrence_id {
            return false;
        }
        if new.occurrence_id != self.occurrence_id {
            *self = new.clone().held();
            self.mine.get_or_insert_with(|| "none".into());
            return true;
        }
        let at = new.mine_revision.unwrap_or(new.revision);
        let own = if new.mine.is_some() && self.mine_revision.is_none_or(|held| at > held) {
            (new.mine.clone(), Some(at), new.my_position)
        } else if newer {
            (self.mine.take(), self.mine_revision, self.my_position)
        } else {
            return false;
        };
        if newer {
            *self = new.clone()
        }
        (self.mine, self.mine_revision, self.my_position) = own;
        true
    }
    /// Takes in the reader's own place; true when it is for this date and
    /// not older than the one held.
    pub fn place(&mut self, change: &Signup) -> bool {
        if change.occurrence_id != self.occurrence_id
            || self
                .mine_revision
                .is_some_and(|held| change.revision < held)
        {
            return false;
        }
        self.mine = Some(change.mine.clone());
        self.my_position = change.my_position.filter(|_| change.mine == "waiting");
        self.mine_revision = Some(change.revision);
        true
    }
    pub(crate) fn weight(&self) -> usize {
        let people = self.faces.iter().map(|p| p.id.len() + p.display_name.len());
        self.name.len()
            + self.description.as_ref().map_or(0, String::len)
            + self.place.text.as_ref().map_or(0, String::len)
            + people.sum::<usize>()
    }
}
/// `new` put into `old`, when that tells anything new.
pub(crate) fn merged(old: Option<&Meeting>, new: Option<&Meeting>) -> Option<Box<Meeting>> {
    let new = new?;
    let Some(old) = old else {
        return Some(Box::new(new.clone().held()));
    };
    let mut both = old.clone();
    both.merge(new).then(|| Box::new(both))
}
/// The event an announcement carries. One that does not hold together is
/// left off its message, which still shows.
pub(crate) fn lenient<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Box<Meeting>>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    let event = Option::<Box<Meeting>>::deserialize(value).unwrap_or_default();
    Ok(event.filter(|e| {
        matches!(
            e.state.as_str(),
            "upcoming" | "live" | "ended" | "cancelled"
        ) && (e.place.channel_id.is_some() || e.place.text.is_some())
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn event(revision: u64, mine: Option<&str>) -> Meeting {
        Meeting {
            revision,
            id: "e".into(),
            occurrence_id: "o".into(),
            mine: mine.map(Into::into),
            ..Default::default()
        }
    }
    #[test]
    fn what_everyone_sees_and_the_readers_own_place_come_in_either_order() {
        let mut held = event(1, Some("none")).held();
        assert!(!held.merge(&event(1, Some("none"))) && !held.merge(&event(1, None)));
        // The counts everyone sees, without the place, then the place.
        let mut all = event(3, None);
        all.signed_up = 10;
        assert!(held.merge(&all));
        assert_eq!((held.signed_up, held.mine.as_deref()), (10, Some("none")));
        let mut change = Signup {
            event_id: "e".into(),
            occurrence_id: "o".into(),
            revision: 4,
            mine: "waiting".into(),
            my_position: Some(1),
        };
        assert!(held.place(&change));
        assert_eq!(held.my_position, Some(1));
        // A list read before that knows the counts of now and an old place.
        let mut late = event(4, None);
        late.waiting = 1;
        assert!(held.merge(&late));
        assert!(!held.merge(&event(3, Some("signed"))), "an older copy");
        assert_eq!((held.waiting, held.mine.as_deref()), (1, Some("waiting")));
        change.revision = 2;
        change.mine = "signed".into();
        assert!(!held.place(&change));
        change.revision = 6;
        change.my_position = Some(9);
        assert!(held.place(&change));
        assert_eq!(held.my_position, None, "a seat has no place in line");
        // Nobody has signed up for the next date yet.
        let next = Meeting {
            occurrence_id: "p".into(),
            ..event(7, None)
        };
        assert!(held.merge(&next));
        assert_eq!(held.mine.as_deref(), Some("none"));
        assert!(!held.place(&change), "a place on the date before");
    }
    #[test]
    fn a_message_shows_without_an_event_it_cannot_read() {
        let read = |event: serde_json::Value| {
            let message = serde_json::json!({
                "id": "m", "channelId": "c", "author": {"id": "a", "displayName": "Ada"},
                "content": "", "createdAt": "2026-04-04T00:00:00Z", "event": event,
            });
            serde_json::from_value::<crate::Message>(message).unwrap()
        };
        let mut event = serde_json::json!({
            "id": "e", "serverId": "s", "name": "Gramy", "description": null,
            "place": {"kind": "elsewhere", "text": "Park"}, "timeZone": "UTC",
            "repeat": "none", "seats": null, "createdBy": "a", "announceMessageId": "m",
            "occurrenceId": "o", "startsAt": "2026-04-05T18:00:00Z", "endsAt": null,
            "state": "upcoming", "liveSince": null, "endedAt": null, "signedUp": 1,
            "waiting": 0, "faces": [{"id": "a", "displayName": "Ada", "avatarUrl": null}],
            "mine": null, "myPosition": null, "revision": 2,
        });
        let message = read(event.clone());
        assert_eq!(message.event.as_ref().unwrap().faces[0].display_name, "Ada");
        // It comes back from the disk as it was.
        let kept = serde_json::to_vec(&message).unwrap();
        assert_eq!(
            serde_json::from_slice::<crate::Message>(&kept).unwrap(),
            message
        );
        assert!(read(serde_json::Value::Null).event.is_none());
        event["state"] = "paused".into();
        assert!(read(event).event.is_none());
    }
}
