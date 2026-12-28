//! The call's view in the room, as the web's `roomView`: the stage stands
//! under the room's header, in the server's room or in its conversation's,
//! and has the whole window only in full screen and in a window of its own.
//! Its tiles, its bar and its panels go by `stage_rect` alone, so all of
//! those lay it out alike.
//!
//! The rails, the members and the chat beside the call stay in use. The
//! stage takes the pointer over itself and the keys while it has the
//! keyboard, and gives both up to whatever the app draws over the room.
use super::*;

impl ChatScene {
    /// The room on screen is the call's, unless your own activity has it: on
    /// the web it comes before either side's room.
    fn at_call(&self) -> bool {
        !self.activity_fills_room() && self.in_call_room()
    }
    /// The call's view would have the room, were it not for your activity.
    pub(crate) fn call_behind(&self) -> bool {
        self.shell.media_open && self.in_call_room()
    }
    /// The room of the side in front is the call's: its conversation, or on
    /// the server side any channel's call, and one that just failed, to say
    /// why.
    fn in_call_room(&self) -> bool {
        if self.social.open {
            return self.in_this_call();
        }
        self.voice.as_ref().is_some_and(|v| {
            // Without a session there is no conversation to go to.
            (v.current.is_some() || v.problem.is_some())
                && (self.live.is_none() || v.direct().is_none())
        })
    }
    /// The stage is on screen, the question before a share over it or not.
    pub(crate) fn stage_shown(&self) -> bool {
        self.shell.media_open && (self.in_popout() || self.at_call())
    }
    /// The server's room shows the call in place of a channel. The channel's
    /// messages, its field and the panel beside it are put aside until it
    /// comes back.
    pub(crate) fn room_in_call(&self) -> bool {
        self.stage_shown() && !self.social.open && !self.in_popout()
    }
    /// The window goes full screen for the stage, or for a screen on it.
    pub fn stage_fullscreen(&self) -> bool {
        self.stage_shown() && (self.shell.stage_full || self.screen_full())
    }
    /// The window leaves full screen, whatever it was for: the stage, a
    /// screen on it or a message's video.
    pub fn leave_fullscreen(&mut self) {
        self.shell.stage_full = false;
        self.shell.stage.screen_full = false;
        // The stage's own window shows no messages.
        if !self.in_popout() && !self.leave_full_player() {
            self.clip_viewer_event(&Event::Key(Key::Escape));
        }
    }
    /// The stage and its own panels are all there is in this window.
    fn stage_alone(&self) -> bool {
        self.in_popout() || self.stage_fullscreen()
    }
    /// The call's room, which the web lays the stage out by: `room-view`
    /// under its header, less the rails, the members and the chat beside it.
    pub(crate) fn stage_rect(&self) -> Rect {
        let g = &self.geometry;
        if self.in_popout() || self.shell.stage_full {
            Rect::new(0, 0, g.w, g.h)
        } else if self.social.open {
            self.dm_call_room()
        } else {
            g.view
        }
    }
    /// Something of the app's lies over the stage and takes the input first.
    pub(crate) fn call_covered(&self) -> bool {
        self.shell.share_warning
            || self.menu_here()
            || !self.stage_alone()
                && (self.appearance.open
                    || self.tools.is_open()
                    || self.sheet.open
                    || self.gallery_open()
                    || self.clip_fullscreen()
                    || self.drawn_over(self.stage_rect())
                    || if self.social.open {
                        self.dm_call_covered()
                    } else {
                        self.shell.drawer || self.overlay()
                    })
    }
    fn over_stage(&self, (x, y): (i32, i32)) -> bool {
        self.stage_alone() || self.stage_rect().contains(x, y) || self.pop_covers(x, y)
    }
    /// The pointer, while the stage may answer it: not where your own
    /// activity's window lies over it.
    pub(super) fn stage_pointer(&self) -> Option<(i32, i32)> {
        self.pointer
            .filter(|&at| self.over_stage(at) && !self.call_covered() && !self.own_over(at))
    }
    /// The stage's control under the pointer.
    pub(crate) fn stage_hit(&self) -> Option<Control> {
        if self.parked() || !self.stage_panel() {
            return None;
        }
        let (x, y) = self.stage_pointer()?;
        self.media_buttons()
            .into_iter()
            .find(|(_, r, _)| r.contains(x, y))
            .map(|(c, ..)| c)
    }

    /// The call's view comes on screen, whichever side is in front, as the
    /// web's `returnToChannel`.
    pub(crate) fn open_call_view(&mut self) {
        if self.stage_shown() {
            return self.view_new_call();
        }
        if self.popped() {
            return self.media_action(Media);
        }
        // Your own activity gives the room up, to its window if it had one.
        self.activity_gives_way();
        if !self.go_to_call() {
            return;
        }
        if !self.shell.media_open {
            self.show_call()
        }
        self.shell.stage_full = false;
        self.settle_call_view();
    }
    fn show_call(&mut self) {
        if let Some(v) = self.voice.as_mut() {
            v.open_stage(&self.shell.me_id);
            v.stage_hidden(false);
        }
        self.shell.media_open = true;
    }
    /// The view stayed on screen while another call took the place of the one
    /// it was opened for, and is opened for that one now.
    fn view_new_call(&mut self) {
        let anew = |v: &stellarr_client::voice::Controller| v.current.is_some() && !v.stage_open();
        if self.stage_shown() && self.voice.as_ref().is_some_and(anew) {
            self.show_call();
            self.sync_stage_tiles();
        }
    }
    /// Leads to the call's room. False while that has to wait.
    fn go_to_call(&mut self) -> bool {
        if self.at_call() {
            return true;
        }
        let Some(v) = self.voice.as_ref() else {
            return false;
        };
        match v.direct().map(str::to_owned) {
            None => self.leave_direct(),
            Some(room) => self.go_to_conversation(room),
        }
    }
    fn private_call(&self) -> bool {
        self.voice.as_ref().is_some_and(|v| v.direct().is_some())
    }
    /// The room goes back to its channel. The call goes on, with the screen
    /// you watch and its sound, and comes back as it was. A private call has
    /// its conversation's room for as long as it lasts.
    pub(crate) fn leave_call_view(&mut self) {
        if !self.shell.media_open || self.private_call() {
            return;
        }
        self.shell.media_open = false;
        self.shell.stage_full = false;
        self.shell.media_focus = None;
        if self.shell.pop.menu.is_some() && !self.shell.pop.popout {
            self.shell.pop.menu = None;
        }
        if let Some(v) = &mut self.voice {
            v.stage_hidden(true)
        }
        self.settle_call_view();
    }
    /// Full screen ends, the stage's and a screen's on it, for what opens
    /// over the room.
    pub(crate) fn leave_full_screen(&mut self) {
        self.shell.stage_full = false;
        self.shell.stage.screen_full = false;
    }
    /// Cinema, in whichever window the stage is. It belongs to the call it
    /// was turned on in, so it ends with that call however the call ends, and
    /// goes on while you look at a channel meanwhile.
    pub(crate) fn cinema(&self) -> bool {
        let room = self
            .voice
            .as_ref()
            .and_then(|v| Some(&v.rooms[v.current?].id));
        self.shell.stage.cinema.is_some() && self.shell.stage.cinema.as_ref() == room
    }
    /// Cinema in this window: the members, or what stands beside a
    /// conversation, step aside in every room, and nothing else moves.
    pub(crate) fn cinema_here(&self) -> bool {
        self.cinema() && !self.popped()
    }
    /// The call's room gives its header up too. A channel keeps its own.
    pub(crate) fn header_gone(&self) -> bool {
        self.cinema_here() && self.stage_shown()
    }
    /// What has the stage reaches its edges in cinema: the focused tile, a
    /// call's activity, or a shared screen in a private call.
    pub(super) fn edge_to_edge(&self, v: &stellarr_client::voice::Controller) -> bool {
        self.cinema()
            && if v.direct().is_some() {
                let tiles = v.tiles();
                self.focus_index(v, &tiles).is_some_and(|i| tiles[i].screen)
            } else {
                self.shell.stage.activity.is_some() || self.stage_focus(v).is_some()
            }
    }
    /// What has the stage fills it or the whole screen, so it has no edge.
    pub(super) fn edgeless(&self, v: &stellarr_client::voice::Controller) -> bool {
        self.screen_full() || self.edge_to_edge(v)
    }
    pub(crate) fn toggle_cinema(&mut self) {
        let on = !self.cinema();
        let room = self.voice.as_ref().filter(|_| on);
        self.shell.stage.cinema = room.and_then(|v| Some(v.rooms[v.current?].id.clone()));
        self.cinema_changed()
    }
    fn cinema_changed(&mut self) {
        if !self.in_popout() {
            self.relayout();
        }
        self.sync_stage_tiles();
    }
    /// After an input, or once the call comes or goes: the room takes in what
    /// the call's view put aside, or puts it aside.
    pub(crate) fn settle_call_view(&mut self) {
        if self.in_popout() {
            return;
        }
        if self.shell.stage.cinema.is_some() && !self.cinema() {
            self.shell.stage.cinema = None;
            self.cinema_changed();
        }
        if !self.shell.media_open && self.private_call() && !self.popped() {
            self.show_call()
        }
        self.view_new_call();
        if self.room_in_call() {
            self.blur_panel();
            if matches!(self.focus.focused, Some(Input | Query)) {
                self.focus.focused = None;
                self.preedit.clear();
            }
        }
        if self.shell.stage.laid_out != self.stage_shown() {
            self.relayout();
            self.sync_stage_tiles();
        }
    }

    /// An input for the stage: what is over it, and the keys while it has the
    /// keyboard or nothing else of the window's takes them. Whatever the app
    /// draws over the room has had it already. False leaves it to the rest of
    /// the window.
    pub(crate) fn call_view_event(&mut self, event: &Event, now: u64) -> bool {
        // Escape goes through what lies over the window, cinema, then the
        // drawers, as on the web, whichever room is on screen.
        if matches!(event, Event::Key(Key::Escape))
            && self.cinema()
            && !self.parked()
            && !self.stage_fullscreen()
            && !(self.social.open && self.dm_dialog_open())
        {
            self.toggle_cinema();
            return true;
        }
        if self.parked() || !self.stage_panel() {
            return false;
        }
        if self.call_covered() {
            self.slot_pointer_left();
            return false;
        }
        let alone = self.stage_alone();
        let dm = self.social.open && !self.in_popout();
        let at = match event {
            Event::Move(x, y) => Some((*x, *y)),
            _ => self.pointer,
        };
        let held = self.slot_held() || self.shell.stage.sliding;
        let over = alone || held || at.is_some_and(|at| self.over_stage(at));
        let keyed = self.shell.media_focus.is_some() || self.shell.stage.slot.keys;
        let pop = self.pop_here().is_some();
        // Another part of the window has the keyboard.
        let elsewhere = !alone
            && !keyed
            && !pop
            && if dm {
                self.dm_has_keys()
            } else {
                self.focus.focused.is_some()
            };
        match event {
            Event::Move(..)
            | Event::Down
            | Event::Up
            | Event::Secondary
            | Event::Scroll(_)
            | Event::Drop(_)
                if !over =>
            {
                if matches!(event, Event::Down) {
                    self.shell.media_focus = None;
                    self.shell.stage.slot.keys = false;
                }
                self.slot_pointer_left();
                return false;
            }
            // Code in a field beside the call takes it.
            Event::Tab { .. } if !alone && !keyed && !pop => return false,
            // Escape in the chat beside the call is the chat's.
            Event::Key(Key::Escape) if dm && !alone && self.social_typing() => return false,
            Event::Key(Key::Enter | Key::Submit | Key::Menu) if elsewhere => return false,
            Event::Key(Key::Escape) => {}
            // The channel under the call takes no keys.
            Event::Key(_) | Event::Text(_) | Event::Extend(_) | Event::Preedit(_) if elsewhere => {
                return !dm;
            }
            _ => {}
        }
        if self.stage_event(event, now) {
            if matches!(event, Event::Move(..) | Event::Down) {
                self.leave_rest(event);
            }
            return true;
        }
        // Space presses a button as Enter does.
        let pressed = match event {
            Event::Key(Key::Enter | Key::Submit) => true,
            Event::Text(t) => t == " " && self.shell.media_focus.is_some(),
            _ => false,
        };
        let action = match event {
            Event::Move(x, y) => {
                self.pointer = Some((*x, *y));
                self.shell.media_focus = None;
                self.leave_rest(event);
                // Remembered, so the tiles' scrollbar goes once it leaves.
                self.bars_changed();
                return true;
            }
            Event::Down => {
                self.voice_press = self.stage_hit();
                self.note_press(self.voice_press);
                self.leave_rest(event);
                return true;
            }
            // What was pressed elsewhere is let go there.
            Event::Up => return alone,
            Event::Leave | Event::Blur => return false,
            Event::Key(Key::Escape) if self.shell.stage_full => FullStage,
            // Nothing of the call closes on it, as on the web: what is left
            // is the rest of the window's.
            Event::Key(Key::Escape) => return alone,
            _ if pressed => {
                let Some(c) = self.shell.media_focus else {
                    return true;
                };
                c
            }
            Event::Key(_) | Event::Text(_) | Event::Extend(_) | Event::Preedit(_) => {
                return alone || keyed || pop || !dm;
            }
            _ => return true,
        };
        self.call_press(action);
        true
    }
    /// The rest of the window lets go of the pointer, and on a press of the
    /// keyboard too.
    fn leave_rest(&mut self, event: &Event) {
        if self.in_popout() {
            return;
        }
        if matches!(event, Event::Down) {
            self.drop_rest_keys();
        }
        self.focus.hovered = None;
        if self.social.open {
            self.dm_pointer_left();
        }
    }
    pub(crate) fn drop_rest_keys(&mut self) {
        self.focus.focused = None;
        if self.social.open {
            self.dm_drop_keys();
        }
    }
    /// Whether the stage has this control now.
    pub(crate) fn stage_has(&self, c: Control) -> bool {
        self.media_buttons().iter().any(|b| b.0 == c)
    }
    /// The keyboard goes to a control of the stage.
    pub(crate) fn focus_stage(&mut self, c: Control) {
        if !self.in_popout() {
            self.drop_rest_keys();
        }
        self.shell.media_focus = Some(c);
        self.follow_keyboard();
    }
    /// A tile a reader went to comes into view with something of the ones
    /// beside it.
    pub(crate) fn bring_read_tile(&mut self, c: Control) {
        let (Tile(i) | TileMore(Some(i)), Some(v)) = (c, self.voice.as_ref()) else {
            return;
        };
        let l = self.stage_layout(v, self.stage_area(v));
        let tile = l.tiles.iter().find(|t| t.0 == i && l.focused != Some(i));
        let Some(&(_, r)) = tile else { return };
        let by = if l.across {
            into_view_beside(l.area.x, l.area.width as i32, r.x, r.width as i32)
        } else {
            let tall = l.port.y + l.port.height as i32 - l.area.y;
            into_view_beside(l.area.y, tall, r.y, r.height as i32)
        };
        let from = self.shell.stage.scroll.clamp(0, l.max_scroll);
        let to = (from + by).clamp(0, l.max_scroll);
        if to != from {
            self.scroll_stage(to)
        }
    }
    /// The keyboard leaves the stage for a control of the rest of the window.
    pub(crate) fn drop_stage_keys(&mut self) {
        self.shell.media_focus = None;
        self.shell.stage.slot.keys = false;
    }

    /// The stage in its room.
    pub(crate) fn paint_call_view(&self, s: &mut Surface) {
        if self.stage_shown()
            && let Some(v) = self.voice.as_ref()
        {
            self.paint_stage(s, v)
        }
    }
}

/// The stop after `at` in `ring`, going on round.
pub(in crate::shell) fn ring_step(
    mut ring: Vec<Control>,
    at: Option<Control>,
    reverse: bool,
) -> Option<Control> {
    if reverse {
        ring.reverse()
    }
    let next = ring
        .iter()
        .position(|c| Some(*c) == at)
        .map_or(0, |i| i + 1);
    ring.get(next).or_else(|| ring.first()).copied()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use stellarr_client::voice::{Update, fixture};
    use stellarr_ui::motion::Reduce;

    pub(crate) fn call(w: u32, h: u32, people: usize) -> ChatScene {
        let mut scene = ChatScene::new(w, h, 12);
        scene.voice = Some(fixture());
        scene.activate(Voice(0));
        scene.voice_update(Update::Connected(1));
        let v = scene.voice.as_mut().unwrap();
        v.fixture_crowd(people, people.min(8));
        scene.media_action(Media);
        scene
    }
    fn press_at(scene: &mut ChatScene, x: i32, y: i32) {
        for event in [Event::Move(x, y), Event::Down, Event::Up] {
            scene.event(event, 0);
        }
    }
    fn press(scene: &mut ChatScene, r: Rect) {
        press_at(scene, r.x + r.width as i32 / 2, r.y + r.height as i32 / 2)
    }
    fn stage(scene: &ChatScene, c: Control) -> Rect {
        let all = scene.media_buttons();
        all.iter().find(|b| b.0 == c).expect("on the stage").1
    }
    fn row(scene: &ChatScene, c: Control) -> Rect {
        let all = scene.controls();
        all.iter().find(|b| b.0 == c).expect("in the window").1
    }

    /// Another device took the call and gave it back, or another channel was
    /// joined, while the room of the call stayed on screen.
    #[test]
    fn a_call_joined_in_an_open_room_has_you_in_it_once() {
        for replaced in [true, false] {
            let mut scene = ChatScene::new(1280, 800, 12);
            let mut v = fixture();
            // The server still lists the seat the other device had.
            let mut me = v.members.values().next().unwrap()[0].clone();
            (me.user_id, me.display_name) = ("me".into(), "Kichnik".into());
            let people = v.rooms.iter().map(|r| (r.id.clone(), vec![me.clone()]));
            v.members = people.collect();
            scene.voice = Some(v);
            scene.me_id("me".into());
            scene.activate(Voice(0));
            scene.voice_update(Update::Connected(1));
            let named = |scene: &ChatScene| {
                let v = scene.voice.as_ref().unwrap();
                let tiles = v.tiles();
                let names = tiles.iter().map(|t| scene.tile_name(v, t).to_owned());
                names.collect::<Vec<_>>()
            };
            assert_eq!(named(&scene), ["Kichnik"]);
            if replaced {
                let why = "Rozmowa została przeniesiona do innej karty lub urządzenia.";
                scene.voice_update(Update::Failed(1, why));
                assert!(scene.stage_shown());
            }
            scene.activate(Voice(usize::from(!replaced)));
            assert!(scene.voice.as_ref().unwrap().current.is_some());
            assert!(scene.stage_shown());
            assert_eq!(named(&scene), ["Kichnik"], "replaced: {replaced}");
            // Its pictures are asked for again as well.
            assert!(scene.voice.as_ref().unwrap().stage_open(), "{replaced}");
        }
    }
    #[test]
    fn a_tile_held_while_another_takes_its_place_enlarges_neither() {
        let mut scene = call(1280, 800, 3);
        let r = stage(&scene, Tile(3));
        let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
        let focused = |scene: &ChatScene| scene.voice.as_ref().unwrap().focused().cloned();
        let before = focused(&scene);
        for e in [Event::Move(x, y), Event::Down] {
            scene.event(e, 0);
        }
        let v = scene.voice.as_mut().unwrap();
        v.members.get_mut("Przy ognisku").unwrap().swap(1, 2);
        assert_eq!(v.tiles()[3].user, "Osoba 1");
        scene.event(Event::Up, 0);
        assert_eq!(focused(&scene), before);
        press(&mut scene, r);
        assert_eq!(focused(&scene).unwrap().user, "Osoba 1");
    }

    /// Its size, its breakpoints and its bar follow the room, so the stage
    /// in its own window of that size is the same one.
    #[test]
    fn the_stage_is_laid_out_by_its_room_alone() {
        let inside = |scene: &ChatScene| -> Vec<(Control, Rect)> {
            let r = scene.stage_rect();
            scene
                .media_buttons()
                .into_iter()
                // Only the app's window has the button that takes it out,
                // and cinema's stands beside it.
                .filter(|b| !matches!(b.0, FullStage | PopOut | Cinema))
                .map(|(c, b, _)| (c, Rect::new(b.x - r.x, b.y - r.y, b.width, b.height)))
                .collect()
        };
        for (w, h) in [
            (1800, 900),
            (1280, 800),
            (1023, 700),
            (767, 800),
            (420, 800),
        ] {
            for people in [1, 5, 12] {
                let mut scene = call(w, h, people);
                let room = scene.stage_rect();
                assert_eq!(room, scene.geometry.view, "{w}: under the header");
                assert!(room.x >= scene.geometry.viewport.x && room.y == TOP);
                let here = inside(&scene);
                assert!(here.iter().any(|b| b.0 == Tile(0)), "{w} {people}");
                scene.media_action(PopOut);
                scene.popout_resize(room.width, room.height);
                let there = scene.with_popout(|c| inside(c)).unwrap();
                assert_eq!(here, there, "{w} {people}");
            }
        }
    }

    /// The members open beside the stage and take their width from it.
    #[test]
    fn the_members_stand_beside_the_stage() {
        let mut scene = call(1440, 900, 5);
        let wide = |s: &ChatScene| {
            let r = s.stage_rect();
            assert_eq!(r.x + r.width as i32, s.geometry.end());
            r.width
        };
        let before = wide(&scene);
        let place = row(&scene, Roster);
        press(&mut scene, place);
        assert!(scene.stage_panel());
        assert_ne!(wide(&scene), before);
        let person = row(&scene, Person(0));
        assert!(person.x >= scene.geometry.end());
    }

    /// Under 1024 px the members and under 768 px the rail lie over the
    /// stage: a press beside them puts them away and reaches nothing of the
    /// call, and Escape puts away one thing at a time.
    #[test]
    fn a_drawer_over_the_stage_takes_the_input_first() {
        for (w, open) in [(900, Roster), (700, Roster), (700, Menu)] {
            let mut scene = call(w, 800, 5);
            let covered = |s: &ChatScene| s.overlay() || s.shell.drawer;
            let place = row(&scene, open);
            press(&mut scene, place);
            assert!(covered(&scene) && scene.stage_panel(), "{w} {open:?}");
            let r = scene.stage_rect();
            let y = r.y + r.height as i32 / 3;
            let x = if open == Menu {
                w as i32 - 12
            } else {
                r.x + 40
            };
            scene.event(Event::Move(x, y), 0);
            assert_eq!(scene.stage_hit(), None, "{w} {open:?}");
            press_at(&mut scene, x, y);
            let v = scene.voice.as_ref().unwrap();
            assert!(!covered(&scene) && v.focused().is_none(), "{w} {open:?}");
            let place = row(&scene, open);
            press(&mut scene, place);
            scene.event(Event::Key(Key::Escape), 0);
            assert!(!covered(&scene) && scene.stage_panel(), "{w} {open:?}");
            // With nothing over it the same press reaches its tile.
            let place = stage(&scene, Tile(0));
            press(&mut scene, place);
            let v = scene.voice.as_ref().unwrap();
            assert!(v.focused().is_some(), "{w} {open:?}");
        }
    }

    /// The rail goes on working beside the call: the wheel scrolls it, a
    /// channel's row leads to its messages with the call going on, and the
    /// voice row leads back.
    #[test]
    fn the_rail_leads_out_of_the_call_and_back() {
        let mut scene = call(1280, 420, 5);
        let rail = scene.geometry.rail;
        scene.event(Event::Move(rail.x + 20, rail.y + 20), 0);
        scene.event(Event::Scroll(3), 0);
        assert!(scene.shell.rail_y > 0);
        let mut scene = call(1280, 800, 5);
        let place = row(&scene, Channel(1));
        press(&mut scene, place);
        assert!(!scene.stage_shown() && scene.active == 1);
        assert!(scene.voice.as_ref().unwrap().current.is_some());
        assert!(scene.controls().iter().any(|b| b.0 == Input));
        let voice = row(&scene, Voice(0));
        press_at(&mut scene, voice.x + 40, voice.y + 16);
        assert!(scene.stage_panel());
        // From the keyboard too, though the stage takes Enter elsewhere.
        scene.focus.focused = Some(Channel(0));
        scene.event(Event::Key(Key::Enter), 0);
        assert!(!scene.stage_shown() && scene.active == 0);
    }

    /// The call's controls are buttons: Space presses the one that has the
    /// keyboard, as Enter does, and nothing else typed does.
    #[test]
    fn space_presses_the_control_that_has_the_keyboard() {
        let mut scene = call(1280, 800, 3);
        scene.focus_stage(Cinema);
        scene.event(Event::Text("a".into()), 0);
        assert!(!scene.cinema());
        scene.event(Event::Text(" ".into()), 0);
        assert!(scene.cinema());
        scene.event(Event::Text(" ".into()), 0);
        assert!(!scene.cinema() && scene.shell.media_focus == Some(Cinema));
        // With none of them focused it presses nothing.
        scene.shell.media_focus = None;
        scene.event(Event::Text(" ".into()), 0);
        assert!(!scene.cinema());
    }

    /// A channel's call has the room from the first moment. A join that fails
    /// leaves it there and says why over it; hanging up leaves the room.
    #[test]
    fn joining_opens_the_room_which_says_why_a_call_failed() {
        use super::super::problem::Fix;
        for w in [1280, 700] {
            let mut scene = ChatScene::new(w, 800, 12);
            scene.voice = Some(fixture());
            if w < 768 {
                scene.activate(Menu);
            }
            let place = row(&scene, Voice(0));
            press_at(&mut scene, place.x + 40, place.y + 16);
            let v = scene.voice.as_ref().unwrap();
            assert!(v.current == Some(0) && !v.connected, "{w}");
            assert!(scene.stage_panel() && !scene.shell.drawer, "{w}");
            assert!(scene.stage_has(Hangup));
            let hang = |scene: &mut ChatScene| {
                let hang = stage(scene, Hangup);
                press(scene, hang);
                assert!(!scene.stage_shown() && scene.dock_height() == 0, "{w}");
                assert!(scene.controls().iter().any(|b| b.0 == Input), "{w}");
            };
            let mut called_off = scene;
            hang(&mut called_off);
            let mut scene = called_off;
            scene.activate(Voice(0));
            let area = |s: &ChatScene| s.stage_area(s.voice.as_ref().unwrap());
            let before = area(&scene);
            let generation = 3;
            scene.voice_update(Update::Failed(generation, "lost"));
            let v = scene.voice.as_ref().unwrap();
            assert!(v.current.is_none() && v.problem.is_some(), "{w}");
            assert!(scene.stage_panel(), "{w}");
            // Said once: the dock keeps the call's line, and no toast repeats
            // why.
            let line = if w < 768 { 0 } else { 53 };
            assert_eq!(scene.dock_height(), line, "{w}");
            let toast = scene.live.as_ref().map(|l| l.notice.as_str());
            assert!(toast.is_none_or(str::is_empty), "{w}");
            let again = stage(&scene, Control::Call(Call::Fix(Fix::Reconnect)));
            let r = scene.stage_rect();
            assert!(r.contains(again.x, again.y) && again.y < area(&scene).y);
            assert!(area(&scene).y > before.y, "{w}: the stage makes way");
            scene.draw(&mut Surface::recorder(w, 800));
            press(&mut scene, again);
            let v = scene.voice.as_ref().unwrap();
            assert!(v.current == Some(0) && v.problem.is_none(), "{w}");
            assert!(scene.stage_panel() && area(&scene) == before, "{w}");
            // The same from a call that failed: its bar still leaves.
            scene.voice_update(Update::Failed(generation + 1, "lost"));
            hang(&mut scene);
            assert!(scene.voice.as_ref().unwrap().problem.is_none());
        }
    }

    /// What opens over the call leaves it there, and Escape puts away what
    /// is over it and nothing of the call.
    #[test]
    fn nothing_opened_over_the_call_closes_it() {
        type Open = fn(&mut ChatScene);
        let opens: [(&str, Open); 2] = [
            ("settings", ChatScene::more_settings),
            ("sounds", |s| {
                s.composer_permissions(vec!["administrator".into()]);
                s.manage_sounds();
            }),
        ];
        for (name, open) in opens {
            let names = vec!["Ognisko".into()];
            let mut scene = ChatScene::connected(1280, 800, "S".into(), "QA".into(), names);
            let mut v = fixture();
            v.select(Some(0));
            v.update(Update::Connected(1));
            v.fixture_crowd(3, 3);
            scene.voice = Some(v);
            scene.media_action(Media);
            let v = scene.voice.as_ref().unwrap();
            let screen = v.tiles().iter().position(|t| t.screen).unwrap();
            scene.media_action(Tile(screen));
            scene.media_action(ScreenFull);
            open(&mut scene);
            assert!(scene.stage_shown() && scene.call_covered(), "{name}");
            assert!(!scene.stage_fullscreen(), "{name}: not over a full screen");
            for _ in 0..3 {
                scene.event(Event::Key(Key::Escape), 0);
            }
            assert!(scene.stage_panel() && !scene.call_covered(), "{name}");
            let v = scene.voice.as_ref().unwrap();
            assert!(v.focused().is_some() && v.listening(), "{name}");
        }
    }

    /// Cinema gives the call the header's and the members' room, and what has
    /// the stage reaches its edges, nobody under it.
    #[test]
    fn cinema_leaves_the_rail_and_the_call_alone() {
        for w in [1440, 1280, 900, 700] {
            let mut scene = call(w, 900, 5);
            if w >= 1024 {
                scene.show_roster(true);
                scene.relayout();
            }
            let before = (scene.geometry.view, scene.geometry.roster);
            let left = before.0.x;
            // The grid has no other tile, only more room.
            let tiles = |s: &ChatScene| {
                let v = s.voice.as_ref().unwrap();
                s.stage_layout(v, s.stage_area(v)).tiles.len()
            };
            let all = tiles(&scene);
            scene.media_action(Cinema);
            let room = Rect::new(left, 0, w - left as u32, 900);
            assert_eq!(scene.stage_rect(), room, "{w}");
            assert!(tiles(&scene) == all && !scene.roster_shown(), "{w}");
            for c in [Roster, Menu, Notifications, Person(0)] {
                assert!(!scene.controls().iter().any(|b| b.0 == c), "{w} {c:?}");
            }
            // The focused tile has the room over the bar.
            scene.media_action(Tile(1));
            let v = scene.voice.as_ref().unwrap();
            let l = scene.stage_layout(v, scene.stage_area(v));
            let focus = l.focus.unwrap();
            assert_eq!((focus.x, focus.y, focus.width), (left, 0, room.width));
            assert!(!scene.stage_has(Strip), "{w}");
            if room.width >= 600 {
                assert_eq!(l.tiles.len(), 1, "{w}");
                let bar = scene.bar_layout(v, room).1[0];
                let end = focus.y + focus.height as i32;
                assert!(end < bar.y && bar.y - end <= 12, "{w}");
            }
            scene.draw(&mut Surface::recorder(w, 900));
            // Escape is cinema's before anything else of the window's.
            scene.event(Event::Key(Key::Escape), 0);
            assert!(!scene.cinema() && scene.stage_panel(), "{w}");
            assert!((scene.geometry.view, scene.geometry.roster) == before);
        }
    }

    /// Cinema is the call's: a channel meanwhile has its header and no
    /// members, and the next call starts without it.
    #[test]
    fn cinema_goes_on_at_a_channel_and_ends_with_its_call() {
        let mut scene = call(1440, 900, 3);
        scene.media_action(Cinema);
        let place = row(&scene, Channel(1));
        press(&mut scene, place);
        assert!(!scene.stage_shown() && scene.cinema());
        assert!(!scene.roster_shown() && scene.geometry.view.y == TOP);
        assert!(scene.controls().iter().any(|b| b.0 == Input));
        scene.event(Event::Key(Key::Escape), 0);
        assert!(!scene.cinema() && scene.roster_shown());
        scene.activate(Voice(0));
        scene.media_action(Cinema);
        // However it ends.
        scene.voice_update(Update::Failed(1, "lost"));
        assert!(!scene.cinema() && scene.roster_shown());
        assert!(scene.stage_shown() && scene.geometry.view.y == TOP);
        scene.activate(Voice(0));
        assert!(!scene.cinema());
        // In a window of its own it is that window's alone.
        let mut scene = call(1440, 900, 3);
        scene.media_action(PopOut);
        scene.with_popout(|c| c.media_action(Cinema));
        assert!(scene.cinema() && scene.roster_shown());
        assert_eq!(scene.geometry.view.y, TOP);
        scene.popout_closed();
        assert!(scene.stage_rect().y == 0 && !scene.roster_shown());
    }

    /// Back at a channel, the screen you watch plays on, and the call's room
    /// comes back as you left it.
    #[test]
    fn a_channel_leaves_the_watched_screen_playing() {
        let mut scene = call(1280, 800, 3);
        let v = scene.voice.as_ref().unwrap();
        let screen = v.tiles().iter().position(|t| t.screen).unwrap();
        scene.media_action(Tile(screen));
        let place = row(&scene, Channel(1));
        press(&mut scene, place);
        assert!(!scene.stage_shown() && scene.active == 1);
        let watched = |s: &ChatScene| {
            let v = s.voice.as_ref().unwrap();
            v.listening() && v.focused().is_some_and(|t| t.screen)
        };
        assert!(watched(&scene));
        let voice = row(&scene, Voice(0));
        press_at(&mut scene, voice.x + 40, voice.y + 16);
        assert!(scene.stage_panel() && watched(&scene));
    }

    /// The channel under the call takes no words, no files and no menu, and
    /// has them all back afterwards.
    #[test]
    fn the_channel_under_the_call_takes_nothing() {
        let mut scene = call(1280, 800, 3);
        let r = scene.stage_rect();
        for c in [Input, Query, Latest, History] {
            assert!(!scene.controls().iter().any(|b| b.0 == c), "{c:?}");
        }
        let draft = scene.room().draft.body.clone();
        scene.event(Event::Text("a".into()), 0);
        scene.event(Event::Move(r.x + 30, r.y + 30), 0);
        scene.event(Event::Drop("/tmp/zdjecie.jpg".into()), 0);
        assert_eq!(scene.room().draft.body, draft);
        assert!(!scene.typing());
        let place = row(&scene, Channel(0));
        press(&mut scene, place);
        assert!(!scene.stage_shown());
        assert!(scene.controls().iter().any(|b| b.0 == Input));
        assert_eq!(scene.room().draft.body, draft);
    }

    /// The private messages put the call's view out of sight, not away.
    #[test]
    fn the_messages_side_covers_the_call_and_gives_it_back() {
        let mut scene = call(1280, 800, 3);
        scene.open_social();
        assert!(!scene.stage_shown() && scene.shell.media_open);
        scene.settle_call_view();
        assert!(scene.leave_direct());
        assert!(scene.stage_panel());
    }

    /// The call comes into the room as the web's view does, and the channel
    /// after it.
    #[test]
    fn the_call_comes_in_and_then_the_window_rests() {
        let mut scene = call(1280, 800, 1);
        let mut s = Surface::new(1280, 800);
        let mut paint = |scene: &ChatScene, at| {
            s.frame(at, Reduce::Off);
            scene.draw(&mut s);
            s.next_frame()
        };
        paint(&scene, 1000);
        assert_eq!(paint(&scene, 1400), None);
        scene.leave_call_view();
        paint(&scene, 2000);
        assert_eq!(paint(&scene, 2100), Some(2100));
        assert_eq!(paint(&scene, 2400), None);
        scene.open_call_view();
        paint(&scene, 3000);
        assert_eq!(paint(&scene, 3100), Some(3100));
        assert_eq!(paint(&scene, 3400), None);
    }

    #[test]
    #[ignore = "writes the call in its room to STELLARR_PREVIEW_DIR"]
    fn preview_the_call_in_its_room() {
        use crate::room_header::preview;
        crate::language::sign_in(crate::language::Locale::Pl);
        let shot = |scene: &ChatScene, name: &str| {
            let mut s = Surface::new(scene.geometry.w, scene.geometry.h);
            scene.draw(&mut s);
            preview(&s, name);
        };
        for (w, members) in [(1280, false), (1280, true), (768, false), (420, false)] {
            for people in [1, 2, 5, 12] {
                let mut scene = call(w, 800, people);
                if members {
                    scene.activate(Roster);
                }
                scene.fixture_pictures(0);
                let name = format!("room-{w}{}-{people}", if members { "m" } else { "" });
                shot(&scene, &name);
                let v = scene.voice.as_ref().unwrap();
                let screen = v.tiles().iter().position(|t| t.screen).unwrap();
                scene.media_action(Tile(screen));
                scene.fixture_pictures(0);
                shot(&scene, &format!("{name}-screen"));
                if people == 5 && w <= 768 {
                    scene.activate(Roster);
                    shot(&scene, &format!("{name}-drawer"));
                }
            }
        }
        let mut scene = call(1600, 900, 5);
        scene.fixture_pictures(0);
        shot(&scene, "room-1600-5");
        // Two watch a screen and somebody plays a sound, in both looks.
        use stellarr_client::voice::{Streams, board::Play};
        for (light, look) in [(false, "dark"), (true, "light")] {
            for w in [1280, 420] {
                let mut scene = call(w, 800, 5);
                scene.receive_theme(Some(stellarr_client::chat_ops::appearance::Theme {
                    light,
                    ..Default::default()
                }));
                let who = vec!["Osoba 2".to_owned(), "Osoba 4".to_owned()];
                let streams = Streams {
                    watchers: [("Osoba 0".to_owned(), who)].into(),
                    ..Default::default()
                };
                scene.voice_update(Update::Streams(1, streams));
                let end = std::time::Instant::now() + std::time::Duration::from_secs(600);
                let play = Play::new("Osoba 1", "👏", "Oklaski", end);
                scene.voice_update(Update::RoomPlay(1, play));
                scene.fixture_pictures(0);
                shot(&scene, &format!("room-{look}-{w}"));
                let v = scene.voice.as_ref().unwrap();
                let screen = v.tiles().iter().position(|t| t.screen).unwrap();
                scene.media_action(Tile(screen));
                scene.fixture_pictures(0);
                shot(&scene, &format!("room-{look}-{w}-screen"));
            }
        }
    }
}
