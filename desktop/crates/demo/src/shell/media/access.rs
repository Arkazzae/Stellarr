//! The stage for the keyboard and for screen readers. Tab walks the stage's
//! controls in the order they are drawn, every tile that takes a click
//! included, and scrolls the tile it reaches into view. Enter presses, and
//! the keyboard follows what it did: a tile put on the stage hands it to the
//! stage's first control, and going back to the grid hands it to the tile
//! that had the stage. A screen reader is given the same controls, labelled
//! as the web labels them, the names of the tiles that take no click, and a
//! direct call's face.
use super::tiles::StageLayout;
use super::*;
use accesskit::{Node, Role};
use stellarr_client::voice::{Controller, Tile as Seat};

/// One thing on the stage a screen reader is told about.
pub(crate) struct StageNode {
    /// What pressing it does; none for a name alone.
    pub control: Option<Control>,
    pub rect: Rect,
    pub label: String,
    pub description: Option<String>,
    /// Which tile it is, so a reader keeps its place when tiles move.
    pub identity: Option<String>,
    /// A slider's level, 0 to 200 in steps of 5; none for anything else.
    pub value: Option<u8>,
}

fn focus_of(name: &str) -> String {
    tr_fmt!(
        "Pokaż na scenie: {}",
        "Show on stage: {}",
        "Auf der Bühne zeigen: {}",
        name
    )
}

fn identity(t: &Seat) -> String {
    format!("{}{}", if t.screen { "screen:" } else { "person:" }, t.user)
}

impl ChatScene {
    /// The stage's Tab order: its controls as drawn, with every tile that
    /// takes a click and its menu's button in layout order, scrolled out of
    /// view or not.
    fn stage_tab_order(&self, v: &Controller, layout: &StageLayout) -> Vec<Control> {
        let mut order = vec![];
        let mut done = false;
        let tiles = &layout.seats;
        for (c, _, _) in self.media_buttons() {
            match c {
                Tile(_) | TileMore(Some(_)) if done => {}
                Tile(_) | TileMore(Some(_)) => {
                    done = true;
                    for &(i, _) in &layout.tiles {
                        if self.takes_click(v, layout, tiles, i) {
                            order.push(Tile(i))
                        }
                        if self.tile_has_more(v, layout, Some(i)) {
                            order.push(TileMore(Some(i)))
                        }
                    }
                }
                c => order.push(c),
            }
        }
        order
    }

    /// Tab and Shift+Tab on the stage, scrolling a tile into view when the
    /// keyboard reaches it. Past its ends the rest of the window goes on; a
    /// stage that is all there is goes round.
    pub(super) fn stage_tab(&mut self, reverse: bool) -> bool {
        let Some(v) = self.voice.as_ref() else {
            return false;
        };
        let layout = self.stage_layout(v, self.stage_area(v));
        let order = self.stage_tab_order(v, &layout);
        let n = order.len();
        if n == 0 {
            return false;
        }
        let at = order
            .iter()
            .position(|&c| Some(c) == self.shell.media_focus);
        let last = if reverse { 0 } else { n - 1 };
        if at == Some(last) && self.tab_out(reverse) {
            self.follow_keyboard();
            return true;
        }
        let next = match (at, reverse) {
            (None, false) => 0,
            (None, true) => n - 1,
            (Some(i), false) => (i + 1) % n,
            (Some(i), true) => (i + n - 1) % n,
        };
        self.shell.media_focus = Some(order[next]);
        if let Tile(i) | TileMore(Some(i)) = order[next] {
            self.reveal_tile(&layout, i)
        }
        self.follow_keyboard();
        true
    }

    /// Keeps the keyboard on its tile when tiles come or go before it, as
    /// when a share starts or someone joins. If its tile has gone it keeps
    /// its place in the order.
    pub(super) fn follow_keyboard(&mut self) {
        let (i, more) = match self.shell.media_focus {
            Some(Tile(i)) => (i, false),
            Some(TileMore(Some(i))) => (i, true),
            _ => {
                self.shell.stage.keyed = None;
                return;
            }
        };
        let Some(v) = self.voice.as_ref() else {
            return;
        };
        let tiles = v.tiles();
        let at = match &self.shell.stage.keyed {
            Some((k, seat)) if *k == i && tiles.get(i) != Some(seat) => {
                tiles.iter().position(|t| t == seat).unwrap_or(i)
            }
            _ => i,
        };
        self.shell.stage.keyed = tiles.get(at).map(|t| (at, t.clone()));
        self.shell.media_focus = Some(if more { TileMore(Some(at)) } else { Tile(at) });
    }

    /// Scrolls the tiles until the one at `i` is whole in view.
    fn reveal_tile(&mut self, layout: &StageLayout, i: usize) {
        let Some(&(_, r)) = layout.tiles.iter().find(|t| t.0 == i) else {
            return;
        };
        // Down to the bar, where the last of them ends.
        let (a, port) = (layout.area, layout.port);
        let high = (port.y + port.height as i32 - a.y).max(0) as u32;
        let past = |from: i32, len: u32, start: i32, span: u32| {
            let (end, stop) = (from + len as i32, start + span as i32);
            if from < start {
                from - start
            } else if end > stop {
                (end - stop).min(from - start)
            } else {
                0
            }
        };
        let by = past(r.x, r.width, a.x, a.width) + past(r.y, r.height, a.y, high);
        if by != 0 && layout.max_scroll > 0 {
            let st = &mut self.shell.stage;
            st.scroll = (st.scroll.clamp(0, layout.max_scroll) + by).clamp(0, layout.max_scroll);
            self.sync_stage_tiles();
        }
    }

    /// Where the keyboard goes once it pressed a stage control. `had` is
    /// the tile with the stage before the press, else the screen watched.
    /// A switch over the picture keeps the keyboard while it is there.
    pub(super) fn stage_keyboard(&mut self, pressed: Control, had: Option<Seat>) {
        if !self.stage_panel() {
            return;
        }
        let Some(v) = self.voice.as_ref() else {
            return;
        };
        let next = match pressed {
            Strip | Pip | ScreenFull | ShareVolume | SharePreview => self
                .media_buttons()
                .iter()
                .any(|b| b.0 == pressed)
                .then_some(pressed),
            Tile(_) if v.focused().is_some() && v.focused() != had.as_ref() => {
                let present = self.media_buttons();
                [
                    Grid,
                    Unwatch,
                    ShareVolume,
                    SharePreview,
                    ShareStop,
                    Pip,
                    ScreenFull,
                    Strip,
                ]
                .into_iter()
                .find(|c| present.iter().any(|b| b.0 == *c))
            }
            Tile(i) => {
                let layout = self.stage_layout(v, self.stage_area(v));
                self.takes_click(v, &layout, &v.tiles(), i)
                    .then_some(pressed)
            }
            Grid | Unwatch | ShareStop => had
                .and_then(|t| v.tiles().iter().position(|s| *s == t))
                .map(Tile),
            _ => return,
        };
        self.shell.media_focus = next;
        self.follow_keyboard();
    }

    /// What `stage_keyboard` calls the tile with the stage before a press.
    pub(super) fn stage_had(&self) -> Option<Seat> {
        let v = self.voice.as_ref()?;
        v.focused().cloned().or_else(|| {
            let w = v.watching()?;
            Some(Seat {
                user: w.user.clone(),
                screen: true,
            })
        })
    }

    /// The person behind a stage tile, for the member menu: the tile under
    /// `at`, or without a point the tile the keyboard is on, with the part
    /// of the tile in view to anchor the menu. In a direct call the face in
    /// the middle is the other person. Screens have no member menu.
    pub(crate) fn stage_member(&self, at: Option<(i32, i32)>) -> Option<(String, Rect)> {
        if !self.stage_panel() {
            return None;
        }
        let v = self.voice.as_ref()?;
        let layout = self.stage_layout(v, self.stage_area(v));
        let area = layout.port;
        let tile = match at {
            Some((x, y)) if !area.contains(x, y) => return None,
            Some((x, y)) => layout.tiles.iter().find(|t| t.1.contains(x, y)),
            None => match self.shell.media_focus {
                Some(Tile(i) | TileMore(Some(i))) => layout.tiles.iter().find(|t| t.0 == i),
                Some(TileMore(None)) => None,
                _ => return None,
            },
        };
        let Some(&(i, r)) = tile else {
            let face = self.who_face(v, layout.who?, layout.area.width).tile;
            let on = at.is_none_or(|(x, y)| face.contains(x, y));
            return Some((v.peer().filter(|_| on)?.to_owned(), face));
        };
        let t = v.tiles().into_iter().nth(i)?;
        (!t.screen).then(|| (t.user, r.intersection(area).unwrap_or(r)))
    }

    /// Closes a person's menu raised from a stage tile once the stage
    /// closes or their tile goes.
    pub(super) fn keep_tile_menu(&mut self) {
        let Some(menu) = &self.shell.menu else {
            return;
        };
        if menu.origin != crate::roster::Origin::Tile {
            return;
        }
        // The face of someone you call stands there before they join.
        let seated = self.voice.as_ref().is_some_and(|v| {
            v.peer() == Some(menu.id.as_str())
                || v.tiles().iter().any(|t| !t.screen && t.user == menu.id)
        });
        if !seated || !self.stage_shown() {
            self.shell.menu = None;
        }
    }

    /// The call's line in the dock: its channel, and what the line says in
    /// place of the clock.
    pub(crate) fn call_words(&self) -> Option<String> {
        let v = self.kept_call()?;
        let away = self.away_words();
        let state = super::dock::headline(v).map(|(words, _)| words);
        let state = state
            .or(away.as_deref())
            .unwrap_or_else(|| tr!("Połączono", "Connected", "Verbunden"));
        Some(format!("{}, {state}", super::dock::call_name(v)))
    }
    /// The words before a control of the dock: the call's problem before the
    /// first button of its card, and the line while it is no button before
    /// the one beside it that hangs up, with how the link is.
    pub(crate) fn dock_words(&self, c: Control, r: Rect) -> Option<(Rect, Node)> {
        if let Control::Call(Call::Fix(fix)) = c {
            let card = self.dock_problem(self.dock_rect().y)?;
            let first = card.buttons.first()?.0 == fix;
            return first.then(|| self.trouble_on(card.card)).flatten();
        }
        let hang = Call::Hang;
        if c != Control::Call(hang) || self.line_leads() {
            return None;
        }
        let (list, _) = self.dock_layout();
        let line = list.iter().find(|(c, _)| *c == Call::Status)?.1;
        list.contains(&(hang, r)).then_some(())?;
        let mut node = Node::new(Role::Label);
        node.set_value(self.call_words()?);
        if let Some(words) = super::dock::link_words(self.kept_call()?) {
            node.set_description(words);
        }
        Some((line, node))
    }
    /// The call's problem as its card has it, without the buttons.
    pub(crate) fn call_trouble(&self) -> Option<String> {
        let p = self.voice.as_ref()?.problem.as_ref()?;
        let (title, words) = (super::problem::title(p.kind), super::problem::message(p));
        Some(format!("{title}. {words}"))
    }

    /// The same for as long as it is told somewhere.
    pub(crate) fn trouble_said(&self) -> Option<String> {
        let said = self.stage_anywhere() || !self.trouble_over();
        said.then(|| self.call_trouble()).flatten()
    }

    /// The same where the card is.
    fn trouble_on(&self, card: Rect) -> Option<(Rect, Node)> {
        let mut node = Node::new(Role::Label);
        node.set_value(self.call_trouble()?);
        Some((card, node))
    }
    /// The same over the call's stage, before all that is on it.
    pub(crate) fn stage_trouble(&self) -> Option<(Rect, Node)> {
        let card = self.room_problem(self.voice.as_ref()?)?;
        self.trouble_on(card.card)
    }

    /// Whose picture or sound is missing and why, read as it changes: the
    /// web's notes are status lines.
    pub(crate) fn stage_notes(&self) -> Option<String> {
        let v = self.voice.as_ref().filter(|_| self.stage_anywhere())?;
        let tiles = v.tiles();
        let notes: Vec<_> = tiles.iter().filter_map(|t| self.tile_note(v, t)).collect();
        (!notes.is_empty()).then(|| notes.join(". "))
    }

    /// What a screen reader is told about the stage, in the order drawn.
    pub(crate) fn stage_nodes(&self) -> Vec<StageNode> {
        let Some(v) = self.voice.as_ref() else {
            return vec![];
        };
        let layout = self.stage_layout(v, self.stage_area(v));
        let tiles = v.tiles();
        let me = &self.shell.me_id;
        // Why a tile shows no picture, where the web's note says so, and what
        // follows a name: the sound they play and the activity they are in.
        let held = |t: &Seat| {
            let hidden = t.screen && &t.user == me && v.sharing() && v.share_preview_hidden();
            let note = if hidden {
                Some(web!("share.previewHidden").to_owned())
            } else {
                self.tile_note(v, t)
            };
            let act = v.activity.as_ref().filter(|_| !t.screen);
            let act = act.filter(|a| a.participants.contains(&t.user)).map(|a| {
                language::filled(web_form!("activities.inActivity"), &[("name", &a.name)])
            });
            let play = v.playing_by(&t.user).filter(|_| !t.screen).map(|p| {
                let name = self.tile_name(v, t);
                language::filled(
                    web_form!("voice.soundPlaying"),
                    &[("name", name), ("sound", &p.name)],
                )
            });
            let about: Vec<_> = play.into_iter().chain(act).chain(note).collect();
            (!about.is_empty()).then(|| about.join(". "))
        };
        let mut out = vec![];
        if let Some(rect) = layout.who {
            let name = v.current.map_or("", |i| v.rooms[i].name.as_str());
            let waits = || (!super::call::peer_joined(v)).then(|| web!("dm.calling"));
            let state = super::dock::not_up(v).map(|s| s.0).or_else(waits);
            let lock = v.encrypted().then(|| web!("dm.callEncrypted"));
            let note = self.peer_note(v);
            let about: Vec<&str> = [state, lock, note.as_deref()]
                .into_iter()
                .flatten()
                .collect();
            out.push(StageNode {
                control: None,
                rect,
                label: name.to_owned(),
                description: (!about.is_empty()).then(|| about.join(" · ")),
                identity: Some("who".into()),
                value: None,
            });
        }
        for &(i, r) in &layout.tiles {
            let Some(t) = tiles.get(i) else { continue };
            let Some(rect) = r.intersection(layout.port) else {
                continue;
            };
            if self.takes_click(v, &layout, &tiles, i) {
                continue;
            }
            let name = self.tile_name(v, t);
            let label = if t.screen {
                language::filled(web_form!("share.screenLabel"), &[("name", name)])
            } else {
                name.to_owned()
            };
            out.push(StageNode {
                control: None,
                rect,
                label,
                description: held(t),
                identity: Some(identity(t)),
                value: None,
            });
        }
        // A watched screen that came without sound says so where its
        // volume would be.
        let middle = layout.focused.and_then(|i| tiles.get(i));
        if let (Some(f), Some(t)) = (layout.focus, middle) {
            let watched = v.watching().is_some_and(|w| t.screen && w.user == t.user);
            if watched && &t.user != me && !v.ended(t) && !v.sounding(t) {
                let high = super::tiles::over_picture(self.shell.coarse);
                let over = super::tiles::within(f, self.edgeless(v));
                out.push(StageNode {
                    control: None,
                    rect: super::tiles::silent_chip(over, high).0,
                    label: web!("share.noAudio").to_owned(),
                    description: None,
                    identity: Some("silent".into()),
                    value: None,
                });
            }
        }
        let owner = v.watching().map(|w| w.user.clone());
        let buttons = self.media_buttons();
        for w in self.stage_viewers(v, &layout, &buttons) {
            out.push(StageNode {
                control: None,
                rect: w.chip,
                label: Self::viewers_words(&w.people),
                description: None,
                identity: Some("viewers".into()),
                value: None,
            });
        }
        for (c, rect, title) in buttons {
            let (label, identity) = match c {
                Tile(i) => match tiles.get(i) {
                    None => {
                        let act = self.shell.stage.activity.as_ref();
                        let name = act.map_or("", |a| a.name.as_str());
                        (focus_of(name), Some("activity".into()))
                    }
                    Some(t) => {
                        let name = self.tile_name(v, t);
                        let watched = v.watching().is_some_and(|w| w.user == t.user);
                        let label = if !t.screen || &t.user == me {
                            focus_of(name)
                        } else if watched {
                            tr_fmt!(
                                "Pokaż na scenie: {} (ekran)",
                                "Show on stage: {} (screen)",
                                "Auf der Bühne zeigen: {} (Bildschirm)",
                                name
                            )
                        } else {
                            tr_fmt!(
                                "Oglądaj: {} (ekran)",
                                "Watch: {} (screen)",
                                "Bildschirm von {} ansehen",
                                name
                            )
                        };
                        (label, Some(identity(t)))
                    }
                },
                TileMore(at) => {
                    let t = at.and_then(|i| tiles.get(i));
                    let room = v.current.map_or("", |i| v.rooms[i].name.as_str());
                    let name = t.map_or(room, |t| self.tile_name(v, t));
                    let user = t.map_or("", |t| t.user.as_str());
                    let words =
                        language::filled(web_form!("common.moreActions"), &[("name", name)]);
                    (words, Some(format!("more:{user}")))
                }
                Slot => {
                    let act = self.shell.stage.activity.as_ref();
                    (
                        act.map_or(String::new(), |a| a.name.clone()),
                        Some("slot".into()),
                    )
                }
                ShareVolume => {
                    let name = owner.as_deref().map_or("", |id| {
                        let t = tiles.iter().find(|t| t.user == id && t.screen);
                        t.map_or("", |t| self.tile_name(v, t))
                    });
                    let label = tr_fmt!("Głośność: {}", "Volume: {}", "Lautstärke: {}", name);
                    (label, Some("volume".into()))
                }
                // The activity names its own controls; see its view.
                Act(_) => continue,
                Tune(26, true) if self.live_activity().is_some() => {
                    let name = self
                        .stage_join_names()
                        .map_or(String::new(), |names| names.0);
                    (name, None)
                }
                _ if title.is_empty() => continue,
                _ => (title.to_owned(), None),
            };
            let value = (c == ShareVolume)
                .then(|| owner.as_deref().map(|id| v.level(id)))
                .flatten();
            let description = match c {
                Tile(i) => tiles.get(i).and_then(held),
                _ => None,
            };
            out.push(StageNode {
                control: Some(c),
                rect,
                label,
                description,
                identity,
                value,
            });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::Snapshot;
    use stellarr_client::voice::{Member, Roster, Streams, Update, fixture};

    fn crowd(w: u32, h: u32, people: usize, cameras: usize) -> ChatScene {
        let mut scene = ChatScene::new(w, h, 12);
        scene.voice = Some(fixture());
        scene.activate(Voice(0));
        scene.voice_update(Update::Connected(1));
        scene.voice.as_mut().unwrap().fixture_crowd(people, cameras);
        scene.media_action(Media);
        scene
    }
    fn index(scene: &ChatScene, user: &str, screen: bool) -> usize {
        let v = scene.voice.as_ref().unwrap();
        v.tiles()
            .iter()
            .position(|t| t.user == user && t.screen == screen)
            .unwrap()
    }
    fn layout(scene: &ChatScene) -> StageLayout {
        let v = scene.voice.as_ref().unwrap();
        scene.stage_layout(v, scene.stage_area(v))
    }
    fn tab_to(scene: &mut ChatScene, c: Control, reverse: bool) {
        for _ in 0..200 {
            if scene.shell.media_focus == Some(c) {
                return;
            }
            scene.event(Event::Tab { reverse }, 0);
        }
        panic!("Tab never reached {c:?}");
    }
    fn labels(scene: &ChatScene) -> Vec<String> {
        Snapshot::new(1., None, Some(scene))
            .items
            .iter()
            .filter_map(|i| i.node.label().or(i.node.value()).map(str::to_owned))
            .collect()
    }

    /// Thirteen people on a narrow stage scroll; Tab still reaches the last
    /// tile, scrolling it whole into view with the cameras around it, and
    /// Shift+Tab walks back up to the first.
    #[test]
    fn voice_tab_reaches_tiles_out_of_view_and_scrolls_to_them() {
        let mut scene = crowd(320, 600, 13, 13);
        let (first, last) = (0, scene.voice.as_ref().unwrap().tiles().len() - 1);
        assert!(!scene.media_buttons().iter().any(|b| b.0 == Tile(last)));
        tab_to(&mut scene, Tile(last), false);
        let l = layout(&scene);
        let r = l.tiles.iter().find(|t| t.0 == last).unwrap().1;
        assert!(scene.shell.stage.scroll > 0);
        assert_eq!(r.intersection(l.port), Some(r));
        let (start, count) = l.shown;
        assert!(start + count == scene.voice.as_ref().unwrap().tiles().len());
        tab_to(&mut scene, Tile(first), true);
        assert_eq!(scene.shell.stage.scroll, 0);
        // Someone joins ahead of the keyboard: it stays on its person.
        let person = index(&scene, "Osoba 1", false);
        tab_to(&mut scene, Tile(person), false);
        let mut people = scene.voice.as_ref().unwrap().participants().to_vec();
        people.insert(
            0,
            Member {
                user_id: "Nowy".into(),
                display_name: "Nowa osoba".into(),
                muted: false,
                ..Default::default()
            },
        );
        scene.voice_update(Update::Roster(Roster {
            channel_id: "Przy ognisku".into(),
            sequence: 8,
            participants: people,
        }));
        assert_eq!(scene.shell.media_focus, Some(Tile(person + 1)));
        // The person under the keyboard leaves: the keyboard keeps its place
        // in the order and Tab carries on.
        let person = index(&scene, "Osoba 0", false);
        tab_to(&mut scene, Tile(person), false);
        let mut people = scene.voice.as_ref().unwrap().participants().to_vec();
        people.retain(|m| m.user_id != "Osoba 0");
        scene.voice_update(Update::Roster(Roster {
            channel_id: "Przy ognisku".into(),
            sequence: 9,
            participants: people,
        }));
        assert!(
            scene
                .voice
                .as_ref()
                .unwrap()
                .tiles()
                .iter()
                .all(|t| t.user != "Osoba 0" || t.screen)
        );
        scene.event(Event::Tab { reverse: false }, 0);
        assert_eq!(scene.shell.media_focus, Some(Tile(person + 1)));
    }

    /// Enter puts a tile on the stage and the keyboard on Grid; Enter on
    /// Grid gives the grid back with the keyboard on that tile. Escape leaves
    /// both as they are, as on the web.
    #[test]
    fn voice_keyboard_follows_the_tile_on_and_off_the_stage() {
        let mut scene = crowd(1280, 800, 3, 0);
        let person = index(&scene, "Osoba 2", false);
        tab_to(&mut scene, Tile(person), false);
        scene.event(Event::Key(Key::Enter), 0);
        let v = scene.voice.as_ref().unwrap();
        assert_eq!(v.focused(), Some(&v.tiles()[person]));
        assert_eq!(scene.shell.media_focus, Some(Grid));
        scene.event(Event::Key(Key::Enter), 0);
        assert!(scene.voice.as_ref().unwrap().focused().is_none());
        assert_eq!(scene.shell.media_focus, Some(Tile(person)));
        scene.event(Event::Key(Key::Enter), 0);
        scene.event(Event::Key(Key::Escape), 0);
        assert!(scene.voice.as_ref().unwrap().focused().is_some());
        assert_eq!(scene.shell.media_focus, Some(Grid));
        assert!(scene.stage_panel());
        // A switch over the picture keeps the keyboard.
        tab_to(&mut scene, Strip, false);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(scene.voice.as_ref().unwrap().strip_hidden());
        assert_eq!(scene.shell.media_focus, Some(Strip));
        // A screen: watching it hands the keyboard to Grid, stopping to the
        // screen's tile, which now watches again.
        let mut scene = crowd(1280, 800, 3, 0);
        let screen = index(&scene, "Osoba 0", true);
        tab_to(&mut scene, Tile(screen), false);
        scene.event(Event::Key(Key::Enter), 0);
        assert_eq!(scene.shell.media_focus, Some(Grid));
        tab_to(&mut scene, Unwatch, false);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(scene.voice.as_ref().unwrap().watching().is_none());
        assert_eq!(scene.shell.media_focus, Some(Tile(screen)));
    }

    /// The reader hears the tiles as the web names their click, the tile
    /// with the stage by its name, and the controls by their titles. Its
    /// focus and click go through the stage's own keyboard.
    #[test]
    fn voice_stage_reads_tiles_and_controls_like_web() {
        let mut scene = crowd(1280, 800, 3, 0);
        let all = labels(&scene);
        for want in [
            "Pokaż na scenie: Osoba 3",
            "Oglądaj: Osoba 1 (ekran)",
            "Rozłącz",
        ] {
            assert!(all.iter().any(|l| l == want), "{want} in {all:?}");
        }
        let screen = index(&scene, "Osoba 0", true);
        let tree = Snapshot::new(1., None, Some(&scene));
        let watch = tree
            .items
            .iter()
            .find(|i| i.node.label() == Some("Oglądaj: Osoba 1 (ekran)"))
            .unwrap();
        assert!(watch.focus(None, Some(&mut scene)));
        assert_eq!(scene.shell.media_focus, Some(Tile(screen)));
        scene.event(Event::Key(Key::Enter), 0);
        let all = labels(&scene);
        let shown = "Udostępniany ekran: Osoba 1";
        assert!(all.iter().any(|l| l == shown), "{all:?}");
        assert!(all.iter().any(|l| l == web!("stage.grid")));
        assert!(!all.iter().any(|l| l.starts_with("Oglądaj:")));
        let tree = Snapshot::new(1., None, Some(&scene));
        assert!(tree.items.iter().any(|i| i.focused));
        // Sharing the screen takes ordinary input.
        let click = |labels: &[&str]| {
            let item = tree
                .items
                .iter()
                .find(|i| i.node.label().is_some_and(|l| labels.contains(&l)));
            item.unwrap().node.supports_action(accesskit::Action::Click)
        };
        assert!(!click(&[web!("voiceBar.shareScreen")]));
        assert!(click(&[web!("voice.microphone")]) && click(&[web!("voiceBar.cameraStart")]));
        assert!(click(&["Rozłącz"]) && click(&[web!("stage.grid")]));
        // A name is read as it is, whatever it looks like.
        let mut people = scene.voice.as_ref().unwrap().participants().to_vec();
        people[2].display_name = "kot/pies.example".into();
        scene.voice_update(Update::Roster(Roster {
            channel_id: "Przy ognisku".into(),
            sequence: 9,
            participants: people,
        }));
        assert!(
            labels(&scene)
                .iter()
                .any(|l| l.contains("kot/pies.example"))
        );
        // Leaving the stage hands the reader back to the room.
        scene.leave_call_view();
        assert!(!labels(&scene).iter().any(|l| l == web!("stage.grid")));
    }

    /// The watched screen's volume reads as the web's range, named after
    /// the sharer, and the keys step it once the reader puts focus there. A
    /// screen without sound reads "no sound" in its place.
    #[test]
    fn voice_stage_reads_the_screen_volume_as_a_slider() {
        let mut scene = crowd(1280, 800, 3, 0);
        let screen = index(&scene, "Osoba 0", true);
        scene.media_action(Tile(screen));
        let name = "Głośność: Osoba 1";
        let slider = |tree: &Snapshot| {
            let item = tree.items.iter().rfind(|i| i.node.label() == Some(name));
            let item = item.unwrap();
            assert_eq!(item.node.role(), accesskit::Role::Slider);
            assert_eq!(item.node.max_numeric_value(), Some(200.));
            assert_eq!(item.node.numeric_value_step(), Some(5.));
            (item.node.numeric_value(), item.focused)
        };
        let tree = Snapshot::new(1., None, Some(&scene));
        assert_eq!(slider(&tree), (Some(100.), false));
        let item = tree.items.iter().rfind(|i| i.node.label() == Some(name));
        assert!(item.unwrap().focus(None, Some(&mut scene)));
        assert_eq!(scene.shell.media_focus, Some(ShareVolume));
        scene.event(Event::Key(Key::Right), 0);
        let tree = Snapshot::new(1., None, Some(&scene));
        assert_eq!(slider(&tree), (Some(105.), true));
        scene.shell.media_focus = None;
        tab_to(&mut scene, ShareVolume, false);
        scene.voice_update(Update::Streams(1, Streams::default()));
        let all = labels(&scene);
        assert!(all.iter().any(|l| l == web!("share.noAudio")), "{all:?}");
        assert!(!all.iter().any(|l| l.starts_with("Głośność:")), "{all:?}");
    }

    /// The member menu finds the person behind a tile, under the pointer or
    /// the keyboard, and nobody behind a screen or outside the stage.
    #[test]
    fn voice_member_menu_finds_the_person_behind_a_tile() {
        let mut scene = crowd(1280, 800, 3, 0);
        let (person, screen) = (
            index(&scene, "Osoba 2", false),
            index(&scene, "Osoba 0", true),
        );
        let l = layout(&scene);
        let at = |i: usize| {
            let r = l.tiles.iter().find(|t| t.0 == i).unwrap().1;
            (r, (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2))
        };
        let (r, middle) = at(person);
        assert_eq!(
            scene.stage_member(Some(middle)),
            Some(("Osoba 2".into(), r))
        );
        assert_eq!(scene.stage_member(Some(at(screen).1)), None);
        assert_eq!(scene.stage_member(Some((2, 2))), None);
        assert_eq!(scene.stage_member(None), None);
        tab_to(&mut scene, Tile(person), false);
        assert_eq!(
            scene.stage_member(None).map(|m| m.0),
            Some("Osoba 2".into())
        );
        scene.leave_call_view();
        assert_eq!(scene.stage_member(Some(middle)), None);
    }

    /// Right click on a person's tile, or the menu key on it, opens their
    /// menu with the volume strip; Escape closes the menu and nothing else.
    /// The menu goes with the stage and with the person's tile.
    #[test]
    fn voice_tile_opens_the_person_menu() {
        let mut scene = crate::roster::tests::people(1280, 800);
        scene.activate(Voice(0));
        scene.voice_update(Update::Connected(1));
        scene.media_action(Media);
        let center = |scene: &ChatScene, user: &str| {
            let i = index(scene, user, false);
            let r = layout(scene)
                .tiles
                .into_iter()
                .find(|t| t.0 == i)
                .unwrap()
                .1;
            (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2)
        };
        let (x, y) = center(&scene, "Mira Lis");
        scene.event(Event::Move(x, y), 0);
        scene.event(Event::Secondary, 0);
        let menu = scene.shell.menu.as_ref().unwrap();
        assert_eq!(menu.id, "Mira Lis");
        assert!(menu.origin == crate::roster::Origin::Tile);
        assert!(scene.menu_volume("Mira Lis").is_some());
        let mut s = Surface::new(1280, 800);
        scene.draw(&mut s);
        let tree = Snapshot::new(1., None, Some(&scene));
        assert!(
            tree.items
                .iter()
                .any(|i| i.node.label() == Some("Mira Lis"))
        );
        scene.event(Event::Key(Key::Escape), 0);
        assert!(scene.shell.menu.is_none() && scene.stage_panel());
        // From the keyboard, on the tile it is on.
        let person = index(&scene, "Norbert Rak", false);
        tab_to(&mut scene, Tile(person), false);
        scene.event(Event::Key(Key::Menu), 0);
        let id = scene.shell.menu.as_ref().map(|m| m.id.clone());
        assert_eq!(id.as_deref(), Some("Norbert Rak"));
        // Escape gives the keyboard back to the tile.
        scene.event(Event::Key(Key::Escape), 0);
        assert!(scene.shell.menu.is_none() && scene.stage_panel());
        assert_eq!(scene.shell.media_focus, Some(Tile(person)));
        scene.event(Event::Key(Key::Menu), 0);
        assert!(scene.shell.menu.is_some());
        // They leave the call: their menu goes with their tile.
        let v = scene.voice.as_ref().unwrap();
        let mut people = v.participants().to_vec();
        let room = v.rooms[0].id.clone();
        people.retain(|m| m.user_id != "Norbert Rak");
        scene.voice_update(Update::Roster(Roster {
            channel_id: room,
            sequence: 9,
            participants: people,
        }));
        assert!(scene.shell.menu.is_none());
        // Leaving the stage closes the menu.
        let (x, y) = center(&scene, "Mira Lis");
        scene.event(Event::Move(x, y), 0);
        scene.event(Event::Secondary, 0);
        assert!(scene.shell.menu.is_some());
        scene.leave_call_view();
        assert!(scene.shell.menu.is_none());
        // Nobody's menu off the tiles, over the stage's title.
        scene.media_action(Media);
        let area = layout(&scene).area;
        scene.event(Event::Move(area.x + 4, area.y - 8), 0);
        scene.event(Event::Secondary, 0);
        assert!(scene.shell.menu.is_none());
    }

    /// The dots on a person's tile open the same menu under themselves, for
    /// the pointer and from the keyboard, which reaches them after the tile.
    #[test]
    fn a_tiles_dots_open_its_menu() {
        let mut scene = crate::roster::tests::people(1280, 800);
        scene.activate(Voice(0));
        scene.voice_update(Update::Connected(1));
        let find = |scene: &ChatScene, user: &str| {
            let i = index(scene, user, false);
            let all = scene.media_buttons();
            let dots = all.iter().position(|b| b.0 == TileMore(Some(i)));
            let tile = all.iter().position(|b| b.0 == Tile(i));
            // Over the tile's own click, 6 px inside the edge of its corner.
            assert!(dots < tile, "{user}");
            let (r, t) = (all[dots.unwrap()].1, all[tile.unwrap()].1);
            assert_eq!((r.y, r.width), (t.y + 7, 36));
            assert_eq!(r.x + 43, t.x + t.width as i32);
            (i, r)
        };
        let (_, r) = find(&scene, "Mira Lis");
        for event in [Event::Move(r.x + 4, r.y + 4), Event::Down, Event::Up] {
            scene.event(event, 0);
        }
        let menu = scene.shell.menu.as_ref().unwrap();
        assert_eq!(
            (menu.id.as_str(), menu.at),
            ("Mira Lis", (r.x + 36, r.y + 40))
        );
        assert!(scene.voice.as_ref().unwrap().focused().is_none());
        scene.event(Event::Key(Key::Escape), 0);
        assert!(scene.shell.menu.is_none() && scene.shell.media_focus.is_none());
        // Your own has them too, without a volume.
        let (mine, _) = find(&scene, "Ada Nowak");
        assert!(scene.menu_volume("Ada Nowak").is_none());
        let screens: Vec<_> = {
            let v = scene.voice.as_ref().unwrap();
            let tiles = v.tiles();
            (0..tiles.len()).filter(|&i| tiles[i].screen).collect()
        };
        for i in screens {
            assert!(
                !scene
                    .media_buttons()
                    .iter()
                    .any(|b| b.0 == TileMore(Some(i)))
            );
        }
        tab_to(&mut scene, Tile(mine), false);
        scene.event(Event::Tab { reverse: false }, 0);
        assert_eq!(scene.shell.media_focus, Some(TileMore(Some(mine))));
        let (norbert, r) = find(&scene, "Norbert Rak");
        tab_to(&mut scene, TileMore(Some(norbert)), false);
        let all = labels(&scene);
        assert!(
            all.iter().any(|l| l == "Więcej działań: Norbert Rak"),
            "{all:?}"
        );
        scene.event(Event::Key(Key::Enter), 0);
        let menu = scene.shell.menu.as_ref().unwrap();
        assert_eq!(
            (menu.id.as_str(), menu.at),
            ("Norbert Rak", (r.x + 36, r.y + 40))
        );
        scene.event(Event::Key(Key::Escape), 0);
        assert!(scene.shell.menu.is_none() && scene.stage_panel());
        assert_eq!(scene.shell.media_focus, Some(TileMore(Some(norbert))));
        // A finger has a larger target.
        scene.shell.coarse = true;
        scene.relayout();
        let all = scene.media_buttons();
        let dots = all.iter().find(|b| b.0 == TileMore(Some(norbert))).unwrap();
        assert_eq!((dots.1.width, dots.1.height), (44, 44));
    }

    /// On a phone the same menu comes up at the foot of the window.
    #[test]
    fn on_a_phone_a_tiles_menu_is_a_sheet_at_the_foot() {
        let mut scene = crate::roster::tests::people(420, 800);
        // The people's drawer gives the window back to the stage.
        scene.activate(Control::Roster);
        scene.activate(Voice(0));
        scene.voice_update(Update::Connected(1));
        scene.media_action(Media);
        let i = index(&scene, "Mira Lis", false);
        let tiles = layout(&scene).tiles;
        let r = tiles.into_iter().find(|t| t.0 == i).unwrap().1;
        let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
        scene.event(Event::Move(x, y), 0);
        scene.event(Event::Secondary, 0);
        let menu = scene.shell.menu.as_ref().unwrap();
        assert_eq!(menu.id, "Mira Lis");
        let card = scene.menu_layout(menu).unwrap().rect;
        assert_eq!((card.x, card.width), (12, 396));
        assert_eq!(card.y + card.height as i32, 788);
    }
}
