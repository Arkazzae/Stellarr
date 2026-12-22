//! The named groups of a page's neighbouring controls, such as the choices of
//! one question or the tools over a field.
use super::*;

/// What binds them, and its name.
pub(crate) type Group = (Role, &'static str);

/// The bar of tools a button stands in, over the messages or at the field.
/// `coded` says that the field holds code, whose plus is among them.
pub(crate) fn toolbar(c: Control, coded: bool) -> Option<Group> {
    use Control::*;
    let name = match c {
        Notifications | History | Roster => web!("room.channelTools"),
        Attach if !coded => return None,
        Format | CodeMode | Attach | Gif | Emoji | Record => web!("composer.moreActions"),
        Style(_) | Spoiler => web!("composer.format"),
        _ => return None,
    };
    Some((Role::Toolbar, name))
}

/// The groups of a page as its controls are read in their order.
#[derive(Default)]
pub(crate) struct Groups {
    now: Option<Group>,
    /// The place of its node and what it covers, and what it stands in.
    open: Option<(usize, Rect, Option<usize>)>,
}
impl Groups {
    /// The next control stands in this group, or in none. Asked before the
    /// words over the control are read, so that a new group begins after them.
    pub fn turn(&mut self, tree: &mut Snapshot, to: Option<Group>) {
        if self.now != to {
            if let Some((.., outer)) = self.open.take() {
                tree.leave(outer);
            }
            self.now = to;
        }
    }
    /// The control at `r` comes next.
    pub fn hold(&mut self, tree: &mut Snapshot, r: Rect) {
        let Some((role, name)) = self.now else { return };
        let Some((place, all, _)) = &mut self.open else {
            let mut node = Node::new(role);
            node.set_label(name);
            tree.plain(Target::Read, r, node);
            let place = tree.items.len() - 1;
            self.open = Some((place, r, tree.enter()));
            return;
        };
        *all = all.union(r);
        let (place, all) = (*place, *all);
        tree.stretch(place, all);
        tree.leave(Some(place));
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbours_share_a_group_and_the_next_ones_stand_beside_it() {
        let mut tree = Snapshot::new(1., None, None);
        let mut groups = Groups::default();
        let theme = Some((Role::RadioGroup, "Motyw"));
        let size = Some((Role::RadioGroup, "Rozmiar"));
        for (k, group) in [theme, theme, None, size].into_iter().enumerate() {
            let r = Rect::new(10 + 30 * k as i32, 5, 20, 20);
            groups.turn(&mut tree, group);
            groups.hold(&mut tree, r);
            tree.control(Target::Setting(k), r, Role::Button, "", false);
        }
        groups.turn(&mut tree, None);
        assert_eq!(tree.inside, None);
        let inside: Vec<_> = tree.items.iter().map(|i| i.inside).collect();
        assert_eq!(inside, [None, Some(0), Some(0), None, None, Some(4)]);
        let whole = tree.items[0].node.bounds().unwrap();
        assert_eq!((whole.x0, whole.x1), (10., 60.));
        assert_eq!(tree.items[4].node.label(), Some("Rozmiar"));
    }
}
