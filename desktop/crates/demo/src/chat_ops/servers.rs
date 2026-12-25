pub(super) mod import;
use super::*;
pub(super) use stellarr_client::chat_ops::servers::View;
impl ChatScene {
    pub fn add_server(&mut self, name: String) {
        self.shell.servers.push(name)
    }
    /// Takes the account's servers as they are now, each with its picture.
    /// `place` says where one of the list before stands among them, if it
    /// does; the open one always does.
    pub fn list_servers(
        &mut self,
        servers: Vec<(String, Option<String>)>,
        place: impl Fn(usize) -> Option<usize>,
    ) {
        let (names, icons): (Vec<_>, Vec<_>) = servers.into_iter().unzip();
        let open = place(self.shell.server).unwrap_or_default();
        let scrolled = self.shell.server_y;
        self.servers(names, open);
        for (i, icon) in icons.into_iter().enumerate() {
            self.server_icon(i, icon);
        }
        if let (Some(live), Some(name)) = (&mut self.live, self.shell.servers.get(open)) {
            live.server.clone_from(name);
        }
        let tiles = self.shell.servers.len() as i32 * 56;
        let end = (tiles - self.server_clip().height as i32).max(0);
        self.shell.server_y = scrolled.min(end);
        let moved = |c| match c {
            Control::Server(i) => place(i).map(Control::Server),
            other => Some(other),
        };
        self.focus.focused = self.focus.focused.and_then(moved);
        self.focus.pressed = self.focus.pressed.and_then(moved);
        self.social_servers_moved(&place);
        self.marked_event_moved(&place);
        self.import_moved(&place);
        self.refresh();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_that_goes_leaves_the_others_as_they_were() {
        let mut s = ChatScene::writing(1280, 800, "Praca".into(), "Ja".into(), vec!["a".into()]);
        let names = |s: &ChatScene| s.shell.servers.join(" ");
        s.servers(vec!["Dom".into(), "Klub".into(), "Praca".into()], 2);
        s.server_icon(2, Some("/assets/praca".into()));
        s.focus.focused = Some(Control::Server(2));
        s.focus.pressed = Some(Control::Server(1));
        let icon = || Some("/assets/praca".to_owned());
        s.list_servers(vec![("Dom".into(), None), ("Praca".into(), icon())], |i| {
            [Some(0), None, Some(1)][i]
        });
        assert_eq!((names(&s).as_str(), s.active_server()), ("Dom Praca", 1));
        assert_eq!(s.focus.focused, Some(Control::Server(1)));
        assert_eq!(s.focus.pressed, None);
        assert_eq!(s.shell.server_icons.get(&1), icon().as_ref());
        assert!(!s.shell.server_icons.contains_key(&2));
        // One more, and the open one under another name.
        s.list_servers(
            vec![
                ("Dom".into(), None),
                ("Biuro".into(), None),
                ("Szachy".into(), None),
            ],
            Some,
        );
        assert_eq!(
            (names(&s).as_str(), s.active_server()),
            ("Dom Biuro Szachy", 1)
        );
        assert_eq!(s.live.as_ref().unwrap().server, "Biuro");
        assert_eq!(s.focus.focused, Some(Control::Server(1)));
        // Nothing is left of a list scrolled further than it goes now.
        let many = (0..40).map(|i| (format!("S{i}"), None)).collect();
        s.list_servers(many, Some);
        s.shell.server_y = 1000;
        s.list_servers(vec![("Dom".into(), None), ("Biuro".into(), None)], |i| {
            (i < 2).then_some(i)
        });
        assert_eq!(s.shell.server_y, 0);
    }
}
