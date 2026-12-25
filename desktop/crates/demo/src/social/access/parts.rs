//! The parts of the messages side a reader can go to one by one, as the
//! web's `DmRail`, `FriendsView` and `DmRoom` have them, and the words in
//! them that nothing is pressed in: titles, how many there are, what an
//! empty list says and whose profile it is.
use super::*;
use crate::accessibility::groups::{Group, toolbar};
use friends::{custom, tab_name};
use home::bottom;

/// The parts that are in the tree. Each comes with the first thing read in
/// it, so they stand in the page's order.
pub(super) struct Sides {
    /// Where they stand themselves. A dialog or a menu that is all there is
    /// has no parts.
    page: Option<usize>,
    there: Vec<(Area, usize)>,
    /// The caption over the conversations was read, and the one over the
    /// friends.
    captions: (bool, bool),
}
impl Sides {
    pub(super) fn new(page: Option<usize>) -> Self {
        Self {
            page,
            there: vec![],
            captions: (false, false),
        }
    }
    fn has(&self, area: Area) -> bool {
        self.there.iter().any(|(a, _)| *a == area)
    }
    /// A caption is read once, and none in a dialog.
    fn first(&mut self, rail: bool) -> bool {
        let read = if rail {
            &mut self.captions.0
        } else {
            &mut self.captions.1
        };
        self.page.is_none() && !std::mem::replace(read, true)
    }
}

fn heading(tree: &mut Snapshot, r: Rect, level: usize, words: &str) {
    let mut node = Node::new(Role::Heading);
    node.set_level(level);
    node.set_label(words);
    tree.plain(Target::Read, r, node);
}
fn text(tree: &mut Snapshot, r: Rect, words: &str) {
    let mut node = Node::new(Role::Label);
    node.set_value(words);
    tree.plain(Target::Read, r, node);
}
/// What `r` leaves of `view` under it.
fn under(r: Rect, view: Rect) -> Rect {
    let y = bottom(r).max(view.y);
    Rect::new(view.x, y, view.width, (bottom(view) - y).max(0) as u32)
}

impl ChatScene {
    /// The name of the open list of friends.
    pub(crate) fn friends_tab(&self) -> &'static str {
        tab_name(self.social.home.tab)
    }
    /// The part the messages and their field stand in.
    pub(super) fn talk_side(&self) -> Area {
        if self.chat_rect().is_some() {
            Area::Chat
        } else {
            Area::Room
        }
    }
    fn side_place(&self, area: Area) -> Rect {
        let ((rail, width), h) = (self.dm_rail_span(), self.geometry.h);
        let (x, end) = self.room_span();
        let room = Rect::new(x, 0, (end - x).max(0) as u32, h);
        match area {
            Area::Servers => Rect::new(0, 0, rail.max(0) as u32, h),
            Area::Talks => Rect::new(rail, 0, width, h),
            Area::Tabs => Rect::new(x, 0, room.width, self.head_height() as u32),
            Area::Friends | Area::Invite => self.page_view(),
            Area::Nearby | Area::Profile => self.side_rect(),
            Area::Chat => self.chat_rect().unwrap_or(room),
            Area::Log => self.private_front().map_or(room, |f| f.view),
            _ => room,
        }
    }
    /// What is read next stands in `area`.
    pub(super) fn go_to_side(&self, tree: &mut Snapshot, sides: &mut Sides, area: Area) {
        if sides.page.is_some() {
            return tree.leave(sides.page);
        }
        let at = sides.there.iter().find(|(a, _)| *a == area);
        if let Some(&(_, at)) = at {
            return tree.leave(Some(at));
        }
        match area {
            Area::Tabs | Area::Friends | Area::Invite => self.go_to_side(tree, sides, Area::Room),
            Area::Log => self.go_to_side(tree, sides, self.talk_side()),
            _ => tree.leave(None),
        }
        let at = self.accessible_part(tree, area, self.side_place(area));
        sides.there.push((area, at));
        tree.leave(Some(at));
    }
    /// The bar of tools the control `b` stands in: the one in the header of
    /// a conversation, or one at its field.
    pub(super) fn tools_of(&self, b: &Button, label: &str) -> Option<Group> {
        let p = &self.social;
        match b {
            Button::Write(c) => toolbar(*c, true),
            Button::Emoji => toolbar(Control::Emoji, true),
            Button::Browse if p.as_code() => toolbar(Control::Attach, true),
            Button::Profile(_) if label != "channelPanel" => None,
            Button::Call
            | Button::Camera
            | Button::Refused(_)
            | Button::Chat
            | Button::Footer(Control::Notifications)
            | Button::Profile(_)
                if p.conversation.is_some() =>
            {
                Some((Role::Toolbar, web!("dm.toolbar")))
            }
            _ => None,
        }
    }
    /// The part the control `b` at `r` stands in.
    pub(super) fn side_of(&self, b: &Button, r: Rect) -> Area {
        let p = &self.social;
        let (rail, width) = self.dm_rail_span();
        let beside = |side: Rect| side.width > 0 && r.x >= side.x;
        match b {
            Button::Exit | Button::Server(_) => Area::Servers,
            Button::Footer(Control::Directory | Control::Launch(_)) => Area::Servers,
            _ if self.dm_rail_shown() && r.x < rail + width as i32 => Area::Talks,
            Button::Near(_) | Button::WriteNear(_) => Area::Nearby,
            Button::Tab(tab) if *tab != Tab::Add => Area::Tabs,
            _ if self.chat_rect().is_some_and(beside) => Area::Chat,
            _ if self.shown_person().is_some() && beside(self.side_rect()) => Area::Profile,
            _ if p.conversation.is_some() || r.y < self.head_height() => Area::Room,
            _ if p.home.tab == Tab::Add => Area::Invite,
            _ => Area::Friends,
        }
    }
    /// The words that stand before the control `b` at `r`. What is read next
    /// stands where the control does.
    pub(super) fn words_before(
        &self,
        tree: &mut Snapshot,
        sides: &mut Sides,
        (b, r, area): (&Button, Rect, Area),
    ) {
        if area == Area::Tabs && !sides.has(area) && sides.page.is_none() {
            self.go_to_side(tree, sides, Area::Room);
            let left = self.title_x();
            let wide = (self.room_span().1 - left).max(0) as u32;
            let head = Rect::new(left, 10, wide, 32);
            heading(tree, head, 2, web!("friends.title"));
        }
        self.go_to_side(tree, sides, area);
        if sides.page.is_some() {
            return;
        }
        let head = Rect::new(r.x, r.y, 0, r.height);
        match b {
            Button::NewChat => {
                let start = self.dm_rail_span().0;
                let head = Rect::new(start, 0, (r.x - start).max(0) as u32, 52);
                heading(tree, head, 1, web!("dm.messages"));
            }
            // The conversation's name is its title and a button in one.
            Button::Who => {
                let name = self.social_name(b, "").unwrap_or_default();
                heading(tree, r, 2, &name);
                tree.enter();
            }
            Button::HideProfile => {
                let bot = self.social.bot().is_some();
                let words = if bot {
                    bot::about()
                } else {
                    web!("common.profile")
                };
                heading(tree, head, 3, words)
            }
            Button::HideChat => heading(tree, head, 3, web!("dm.chat")),
            Button::Run(Op::Read(..)) | Button::Footer(_)
                if area == Area::Talks && sides.first(true) =>
            {
                let list = self.rail_place(&Button::Friends).unwrap_or(r);
                let list = under(list, self.rail_view());
                heading(tree, list, 2, web!("shell.privateMessages"));
                if let Some(note) = self.rail_note() {
                    text(tree, list, &note);
                }
            }
            Button::Input if area == Area::Invite => {
                let view = self.page_view();
                let over = Rect::new(view.x, view.y, view.width, (r.y - view.y).max(0) as u32);
                heading(tree, over, 3, web!("friends.addFriend"));
                text(tree, over, web!("friends.addHelp"));
            }
            Button::Input => {}
            _ if area == Area::Friends => self.friends_caption(tree, sides, r),
            _ => {}
        }
    }
    /// The words that stand after it.
    pub(super) fn words_after(
        &self,
        tree: &mut Snapshot,
        sides: &mut Sides,
        (b, r, area): (&Button, Rect, Area),
    ) {
        if sides.page.is_some() {
            return;
        }
        match b {
            Button::Who => {
                self.go_to_side(tree, sides, area);
                if let Some(topic) = self.talk_topic() {
                    let left = r.x + r.width as i32;
                    let room = (self.room_span().1 - left).max(0) as u32;
                    text(tree, Rect::new(left, r.y, room, r.height), &topic);
                }
            }
            Button::HideProfile => self.person_words(tree, under(r, self.side_rect())),
            Button::Input if area == Area::Friends => self.friends_caption(tree, sides, r),
            _ => {}
        }
    }
    /// Which list it is, how many are in it, and why there is nobody. `r` is
    /// what stands over it or in it.
    fn friends_caption(&self, tree: &mut Snapshot, sides: &mut Sides, r: Rect) {
        if !sides.first(false) {
            return;
        }
        let place = under(r, self.page_view());
        let count = self.social.matches().len();
        heading(tree, place, 3, &format!("{} {count}", self.friends_tab()));
        if count == 0 && !self.social.home.waiting {
            let (title, detail, _) = self.empty_words();
            text(tree, place, title);
            text(tree, place, &detail);
        }
    }
    fn person_words(&self, tree: &mut Snapshot, r: Rect) {
        let Some(u) = self.shown_person() else {
            return;
        };
        heading(tree, r, 4, &u.display_name);
        if let Some(c) = self.social.bot_of(u) {
            text(tree, r, bot::tag());
            text(tree, r, &format!("@{}", c.handle()));
            let operator = c.bot().map_or("", |bot| &bot.operator.name);
            text(tree, r, web!("integration.card.operator"));
            return text(tree, r, operator);
        }
        text(tree, r, &format!("@{}", u.username));
        if let Some(status) = custom(u) {
            text(tree, r, status);
        }
        if let Some(date) = self.friends_since(u) {
            text(tree, r, web!("dm.friendsSince"));
            text(tree, r, &date);
        }
    }
    /// A friend's open menu, named as the button that opened it.
    pub(super) fn accessible_row_menu(&self, tree: &mut Snapshot) -> Option<usize> {
        let id = self.social.friends.menu.clone()?;
        let card = self.menu_card()?;
        let mut node = Node::new(Role::Dialog);
        node.set_label(self.social_name(&Button::Menu(id), "dots")?);
        tree.plain(Target::Read, card, node);
        Some(tree.items.len() - 1)
    }
    pub(super) fn in_row_menu(&self, b: &Button, r: Rect) -> bool {
        // A row has its own call button where the menu has none.
        let own = match b {
            Button::Ask(_) => true,
            Button::CallPerson(_) => self.phone(),
            _ => false,
        };
        own && (self.menu_card()).is_some_and(|card| card.contains(r.x, r.y))
    }
    /// The column of who is around says so when nobody is.
    pub(super) fn nobody_near(&self, tree: &mut Snapshot, sides: &mut Sides) {
        let Some(view) = self.nearby_view().filter(|_| sides.page.is_none()) else {
            return;
        };
        if self.nearby().is_empty() && !self.social.home.waiting {
            self.go_to_side(tree, sides, Area::Nearby);
            text(tree, view, web!("friends.activityEmpty"));
        }
    }
}
