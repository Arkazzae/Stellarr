//! A press while the server changes what lies under it. As in a browser it
//! counts when the button comes up over the same thing it went down on,
//! whatever arrived in between. A control that a list names by its place is
//! told here by the id of what stands there: the press goes along when that
//! moves, and is over once it is gone.
use super::*;
use crate::transcript::{entry_moved, row_control};

/// What of a message a press on its row is about: the message it answers,
/// its author, or a part of its words.
type Part = (bool, bool, Option<inline::Hit>);

#[derive(Default)]
pub(crate) struct Held {
    /// The id of what the pressed control stands for.
    id: Option<String>,
    part: Option<Part>,
}
impl Held {
    /// A message on its way is known by the server's id from here on.
    pub(crate) fn renamed(&mut self, old: &str, new: &str) {
        if let Some(id) = &mut self.id {
            *id = id.replace(old, new)
        }
    }
}

/// The same control at place `i` of its list.
fn at_place(c: Control, i: usize) -> Option<Control> {
    Some(match c {
        Voice(_) => Voice(i),
        VoiceCog(_) => VoiceCog(i),
        VoiceMark(_) => VoiceMark(i),
        ThreadRow(room, _) => ThreadRow(room, i),
        Group(_) => Group(i),
        RailSettings(Some(_)) => RailSettings(Some(i)),
        Person(_) => Person(i),
        PersonMore(_) => PersonMore(i),
        Tile(_) => Tile(i),
        TileMore(Some(_)) => TileMore(Some(i)),
        RowAt(_) => RowAt(i),
        Picture(_, n) => Picture(i, n),
        c => {
            row_control(c)?;
            entry_moved(c, i)
        }
    })
}

impl ChatScene {
    /// The button went down on `c`.
    pub(crate) fn note_press(&mut self, c: Option<Control>) {
        self.shell.held = Held {
            id: c.and_then(|c| self.stands_for(c)),
            part: self.pointed_part(c),
        }
    }
    /// The button comes up over the page: what it went down on, while that is
    /// still under the pointer.
    pub(crate) fn release_press(&mut self) -> Option<Control> {
        self.point_page();
        let same = self.shell.held.part == self.pointed_part(self.focus.hovered);
        self.focus.release().filter(|_| same)
    }
    /// The lists may have changed under a press.
    pub(crate) fn follow_press(&mut self) {
        self.focus.pressed = self.still_pressed(self.focus.pressed);
        self.voice_press = self.still_pressed(self.voice_press);
    }
    fn still_pressed(&self, c: Option<Control>) -> Option<Control> {
        let (c, held) = (c?, &self.shell.held.id);
        if self.stands_for(c) == *held {
            return Some(c);
        }
        held.as_ref()?;
        let places = (0..).map_while(|i| at_place(c, i).map(|c| (c, self.stands_for(c))));
        let mut there = places.take_while(|(_, id)| id.is_some());
        there.find(|(_, id)| id == held).map(|(c, _)| c)
    }
    /// The id of what `c` stands for. None past the end of its list, and for
    /// a channel or a server: a channel keeps its number while the server is
    /// open, and `list_servers` moves a press on a server itself.
    fn stands_for(&self, c: Control) -> Option<String> {
        let row = match c {
            RowAt(i) | Picture(i, _) => Some(i),
            c => row_control(c),
        };
        if let Some(i) = row {
            return self.row_stands_for(c, i);
        }
        let call = self.voice.as_ref();
        match c {
            Channel(_) | ThreadList(_) | ChannelCog(_) | Server(_) => None,
            ThreadRow(room, n) => self.thread_root(room, n).map(str::to_owned),
            Voice(i) | VoiceCog(i) | VoiceMark(i) => Some(call?.rooms.get(i)?.id.clone()),
            Group(i) | RailSettings(Some(i)) => {
                self.shell.navigation.as_ref()?.key(i).map(str::to_owned)
            }
            Person(i) | PersonMore(i) => Some(self.shell.members.get(i)?.id.clone()),
            Tile(i) | TileMore(Some(i)) => {
                let tiles = call?.tiles();
                match tiles.get(i) {
                    Some(tile) => Some(format!("{} {}", tile.user, tile.screen)),
                    // The activity waits after the last of them.
                    None => (i == tiles.len()).then(String::new),
                }
            }
            // The rest is about the open channel.
            _ => Some(self.active.to_string()),
        }
    }
    /// The message of row `i`, with what tells apart those of its parts that
    /// go by their place in it.
    fn row_stands_for(&self, c: Control, i: usize) -> Option<String> {
        use crate::inline::select::Worded;
        let row = self.room().messages.get(i)?;
        let part = match c {
            Picture(_, n) | Fetch(_, n) | Clip(_, n, _) => row.files().get(n).map(|f| f.id.clone()),
            Preview(..) => Some(row.words_stamp().to_string()),
            ReactionChip(_, k) => {
                let mut chips = row.reactions();
                chips.nth(k.into()).map(|(emoji, ..)| emoji.to_owned())
            }
            Quick(_, k) => self.quick_reactions().into_iter().nth(k.into()),
            _ => None,
        };
        Some(format!("{} {}", row.id(i), part.unwrap_or_default()))
    }
    /// The part of a row under the pointer, which is on `c`.
    fn pointed_part(&self, c: Option<Control>) -> Option<Part> {
        let (Some(RowAt(i)), Some((x, y))) = (c, self.pointer) else {
            return None;
        };
        Some((
            self.answers_at(i, x, y),
            self.author_target(i).is_some(),
            self.channel_front().text_hit(i, (x, y)),
        ))
    }
}
