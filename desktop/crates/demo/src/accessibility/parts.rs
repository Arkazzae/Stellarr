//! The parts of the window a reader can go to one by one, as the web's page
//! has them: its landmarks, in the page's order, and what lies over them.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Part {
    Servers,
    Rail,
    Room,
    /// The channel's messages, inside `Room`, or a conversation's.
    Log,
    Thread,
    /// The thread's messages, inside `Thread`.
    Replies,
    Panel,
    People,
    /// A channel's menu.
    Menu,
    /// The rail of the messages side, and what stands beside it: the lists of
    /// friends with their tabs, the way to invite one, who is around, a
    /// conversation's profile and its messages beside a call.
    Talks,
    Tabs,
    Friends,
    Invite,
    Nearby,
    Profile,
    Chat,
}
/// The ones beside each other in the window, first to last.
const ORDER: [Part; 7] = [
    Part::Servers,
    Part::Rail,
    Part::Room,
    Part::Thread,
    Part::Panel,
    Part::People,
    Part::Menu,
];

impl Part {
    /// The part a control of the window stands in. `members` says that the
    /// list of people is there, with the button that hides it.
    pub(crate) fn of(c: Control, members: bool) -> Self {
        use Control::*;
        match c {
            Server(_) | Social | Directory | Launch(_) => Self::Servers,
            RailMenu(_) => Self::Menu,
            Events | Group(_) | VoiceGroup | Channel(_) | ThreadList(_) | ThreadRow(..)
            | ChannelCog(_) | Voice(_) | VoiceCog(_) | VoiceMark(_) | Occupant(..)
            | RailSettings(_) | Manage | Invite | RailUpdate | RailUpdateClose | RailActivity
            | RailActivityClose | Call(_) | AccountMenu | Admin => Self::Rail,
            Person(_) | PersonMore(_) => Self::People,
            Roster if members => Self::People,
            _ => Self::Room,
        }
    }
    fn role(self) -> Role {
        match self {
            Self::Servers | Self::Rail | Self::Talks => Role::Navigation,
            Self::Room => Role::Main,
            Self::Log | Self::Replies => Role::Log,
            Self::Thread | Self::Panel | Self::People => Role::Complementary,
            Self::Nearby | Self::Profile | Self::Chat => Role::Complementary,
            Self::Menu => Role::Menu,
            Self::Tabs => Role::TabList,
            Self::Friends => Role::TabPanel,
            Self::Invite => Role::Region,
        }
    }
}

/// Where each part that is on screen stands in the tree.
#[derive(Default)]
pub(super) struct Parts(Vec<(Part, usize)>);
impl Parts {
    pub(super) fn at(&self, part: Part) -> Option<usize> {
        self.0.iter().find(|(p, _)| *p == part).map(|(_, k)| *k)
    }
}

impl ChatScene {
    /// The parts that `list` or the room beside it fills, empty yet.
    pub(super) fn accessible_parts(&self, tree: &mut Snapshot, list: &[(Control, Rect)]) -> Parts {
        let g = &self.geometry;
        let mut parts = Parts::default();
        let room = !self.overlay() && !self.shell.drawer;
        let aside = room && !self.room_in_call() && self.panel.open;
        let room = room && !self.room_hidden();
        let members = self.roster_shown();
        for part in ORDER {
            let held = list.iter().filter(|(c, _)| Part::of(*c, members) == part);
            let r = match part {
                Part::Room => room.then(|| Rect::new(g.viewport.x, 0, g.viewport.width, g.h)),
                Part::Thread | Part::Panel => {
                    let there = aside && self.panel.reading() == (part == Part::Thread);
                    there.then(|| self.panel_rect())
                }
                _ => held.map(|(_, r)| *r).reduce(Rect::union),
            };
            if let Some(r) = r {
                parts.0.push((part, self.accessible_part(tree, part, r)));
            }
        }
        parts
    }
    /// One part by its name on the web; the room has none there.
    pub(crate) fn accessible_part(&self, tree: &mut Snapshot, part: Part, r: Rect) -> usize {
        let mut node = Node::new(part.role());
        match part {
            Part::Servers => node.set_label(web!("shell.serversAndMessages")),
            Part::Rail => node.set_label(web!("shell.serverAndChannels")),
            Part::Room => {}
            Part::Log if self.social.open => {
                let name = self.talk_name().unwrap_or_default();
                node.set_label(tr_fmt!(
                    "Wiadomości z {name}",
                    "Messages with {name}",
                    "Nachrichten mit {name}"
                ));
            }
            Part::Log => {
                let channel = self.channel(self.active);
                node.set_label(tr_fmt!(
                    "Wiadomości na #{channel}",
                    "Messages in #{channel}",
                    "Nachrichten in #{channel}"
                ));
            }
            Part::Thread | Part::Replies => node.set_label(web!("room.thread")),
            Part::Panel => node.set_label(web!("room.channelMaterials")),
            Part::People => node.set_label(web!("roster.people")),
            Part::Menu => node.set_label(self.channel_menu_name().unwrap_or_default()),
            Part::Talks => node.set_label(web!("shell.friendsAndMessages")),
            Part::Tabs => node.set_label(web!("friends.tabListLabel")),
            Part::Friends => node.set_label(self.friends_tab()),
            Part::Invite => node.set_label(web!("friends.addFriend")),
            Part::Nearby => node.set_label(web!("friends.activeNow")),
            Part::Profile => node.set_label(web!("common.profile")),
            Part::Chat => node.set_label(web!("dm.chat")),
        }
        tree.plain(Target::Part(part), r, node);
        tree.items.len() - 1
    }
}

/// From the servers to the people, a reader has the window's parts as the
/// web's page has them, with the messages before the field.
#[test]
fn the_window_reads_part_by_part_in_the_pages_order() {
    use Control::*;
    let mut c = crate::roster::tests::people(1440, 900);
    c.servers(vec!["Klub Nocny".into()], 0);
    let tree = Snapshot::new(1., None, Some(&c));
    let parts: Vec<_> = tree
        .items
        .iter()
        .filter(|i| i.inside.is_none())
        .filter_map(|i| match i.target {
            Target::Part(p) => Some(p),
            _ => None,
        })
        .collect();
    assert_eq!(parts, [Part::Servers, Part::Rail, Part::Room, Part::People]);
    // The part named by each item around this one, from the inside out.
    let around = |target: &Target| -> Vec<&str> {
        let item = tree.items.iter().find(|i| i.target == *target);
        let mut at = item.unwrap_or_else(|| panic!("not there")).inside;
        let mut names = vec![];
        while let Some(k) = at {
            names.push(tree.items[k].node.label().unwrap_or_default());
            at = tree.items[k].inside;
        }
        names
    };
    let of = |c| around(&Target::Shell(c));
    assert_eq!(of(Server(0)), [web!("shell.serversAndMessages")]);
    assert_eq!(of(Channel(0)), [web!("shell.serverAndChannels")]);
    assert_eq!(of(Person(0)), [web!("roster.people")]);
    assert_eq!(of(Input), [""]);
    assert_eq!(of(History), [web!("room.channelTools"), ""]);
    assert_eq!(of(Emoji), [web!("composer.moreActions"), ""]);
    // The people stand under how many there are of them.
    let heads = tree.items.iter().filter(|i| {
        let part = i.inside.map(|k| &tree.items[k].target);
        i.node.role() == Role::Heading && part == Some(&Target::Part(Part::People))
    });
    let words: Vec<_> = heads.filter_map(|i| i.node.label()).collect();
    assert_eq!(words, ["W sieci 5", "Poza siecią 1"]);
    let place = |t: &Target| tree.items.iter().position(|i| i.target == *t);
    let log = place(&Target::Part(Part::Log));
    assert!(place(&Target::Shell(History)) < log && log < place(&Target::Shell(Input)));
}

/// The rail ends with its foot, the call's dock and the account, for a reader
/// and for Tab alike.
#[test]
fn the_rails_foot_comes_after_its_channels() {
    use Control::*;
    let mut c = crate::roster::tests::people(1440, 900);
    c.activate(Voice(0));
    c.voice_update(stellarr_client::voice::Update::Connected(1));
    c.leave_call_view();
    let read = |c: &ChatScene| -> Vec<Control> {
        let tree = Snapshot::new(1., None, Some(c));
        let shell = tree.items.iter().filter_map(|i| match i.target {
            Target::Shell(c) if Part::of(c, false) == Part::Rail => Some(c),
            _ => None,
        });
        shell.collect()
    };
    let walked = {
        let (mut all, mut at) = (vec![], c.next(None, false));
        while let Some(k) = at.filter(|k| !all.contains(k)) {
            all.push(k);
            at = c.next(Some(k), false);
        }
        all.retain(|&k| Part::of(k, false) == Part::Rail);
        all
    };
    let all = read(&c);
    for list in [&all, &walked] {
        let at = |k: Control| list.iter().position(|&c| c == k);
        let rows = list
            .iter()
            .rposition(|k| matches!(k, Channel(_) | Voice(_)));
        let (hang, account) = (at(Call(crate::shell::Call::Hang)), at(AccountMenu));
        assert!(rows.is_some() && rows < hang && hang < account, "{list:?}");
    }
}
