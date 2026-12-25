//! A direct call, as the web lays out a call in a conversation. There are
//! two people, so there is no grid: the other person has the middle, their
//! face ringed while they speak, their name and how long the call has
//! lasted, or their camera instead of the face. You are the small tile in
//! the corner. A shared screen takes the middle and the other person moves
//! to a small tile above yours.
use super::stage::fit_face;
use super::tiles::{NOTE_ROW, StageLayout, note_lines, paint_note};
use super::*;
use stellarr_client::voice::{Controller, Tile as Seat};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::BASE;
use stellarr_ui::text::{Face, LineBox, centred_in};

/// Narrower than this, the corner moves to the top and shrinks.
pub(super) const NARROW: u32 = 768;
/// The ring round a face that speaks or rings, outside it with a gap.
const RING: i32 = 3;
const RING_GAP: i32 = 6;
/// Under the face: its margin and the row's gap, then the name's row, as high
/// as the button that ends it.
const UNDER: i32 = 24;
const NAME_ROW: i32 = 36;

/// Whether the other person has joined: until then you are calling them.
pub(super) fn peer_joined(v: &Controller) -> bool {
    v.peer()
        .is_some_and(|p| v.participants().iter().any(|m| m.user_id == p))
}

/// The face in the middle: where it stands and what stands under it.
pub(super) struct WhoFace {
    side: i32,
    /// The avatar's top and the middle it is centred on.
    top: i32,
    x: i32,
    /// The name as it fits, where it starts and ends, and its row.
    name: String,
    from: i32,
    to: i32,
    row: Rect,
    note: Vec<String>,
    /// The "more" button after the name, and all of the web's tile.
    pub more: Rect,
    pub tile: Rect,
}

/// Minutes and seconds, as the web's call clock shows them.
pub(super) fn clock(ms: u64) -> String {
    let seconds = ms / 1000;
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

impl ChatScene {
    /// The middle: the screen you picked, else the one you watch, else your
    /// own, else the first; with no screen, their camera.
    pub(super) fn dm_middle(&self, v: &Controller, tiles: &[Seat]) -> Option<usize> {
        let me = &self.shell.me_id;
        let screens: Vec<usize> = (0..tiles.len())
            .filter(|&i| tiles[i].screen && !v.ended(&tiles[i]))
            .collect();
        let first =
            |test: &dyn Fn(&Seat) -> bool| screens.iter().copied().find(|&i| test(&tiles[i]));
        first(&|t| v.focused() == Some(t))
            .or_else(|| first(&|t| v.watching().is_some_and(|w| w.user == t.user)))
            .or_else(|| first(&|t| &t.user == me))
            .or_else(|| screens.first().copied())
            .or_else(|| {
                let peer = v.peer()?;
                tiles
                    .iter()
                    .position(|t| !t.screen && t.user == peer && v.frame(t).is_some())
            })
    }

    pub(super) fn dm_layout(
        &self,
        v: &Controller,
        area: Rect,
        tiles: Vec<Seat>,
        middle: Option<usize>,
    ) -> StageLayout {
        let narrow = area.width < NARROW;
        let sharing = middle.is_some_and(|i| tiles[i].screen);
        let person = |user: &str| tiles.iter().position(|t| !t.screen && t.user == user);
        let mut corner: Vec<usize> = (0..tiles.len())
            .filter(|&i| tiles[i].screen && Some(i) != middle && !v.ended(&tiles[i]))
            .collect();
        if sharing && let Some(peer) = v.peer().and_then(person) {
            corner.push(peer)
        }
        if let Some(me) = person(&self.shell.me_id) {
            corner.push(me)
        }
        // Cinema: the screen keeps the room, and the tiles step aside.
        let bare = self.edge_to_edge(v);
        if bare {
            corner.clear()
        }
        let (cw, gap, inset): (u32, i32, i32) = if narrow { (112, 8, 16) } else { (192, 12, 20) };
        let ch = cw * 10 / 16;
        // The stage's padding. Wide, room is kept for the corner beside a
        // screen; narrow, the corner lies over the middle, as on the web,
        // and the middle's controls stay over the corner.
        let (top, side, bottom): (u32, u32, u32) = if bare {
            (0, 0, 0)
        } else if narrow {
            (16, 16, 16)
        } else {
            (24, 20, 16)
        };
        let right = if sharing && !narrow && !bare {
            cw + 2 * inset as u32
        } else {
            side
        };
        let stage = Rect::new(
            area.x + side as i32,
            area.y + top as i32,
            area.width.saturating_sub(side + right),
            area.height.saturating_sub(top + bottom),
        );
        let mut out = vec![];
        let mut focus = None;
        if let Some(m) = middle {
            // The largest 16:9 frame the stage holds.
            let w = stage.width.min(stage.height * 16 / 9);
            let h = w * 9 / 16;
            let r = Rect::new(
                stage.x + (stage.width - w) as i32 / 2,
                stage.y + (stage.height - h) as i32 / 2,
                w,
                h,
            );
            out.push((m, r));
            focus = Some(r);
        }
        let n = corner.len() as i32;
        let x = area.x + area.width as i32 - inset - cw as i32;
        // Wide, the corner is the room's own, beside the bar.
        let room = self.stage_rect();
        let foot = room.y + room.height as i32;
        for (k, &i) in corner.iter().enumerate() {
            let k = k as i32;
            let y = if narrow {
                area.y + inset + k * (ch as i32 + gap)
            } else {
                foot - inset - (n - k) * ch as i32 - (n - k - 1) * gap
            };
            out.push((i, Rect::new(x, y, cw, ch)));
        }
        let port = Rect::new(area.x, area.y, area.width, (foot - area.y) as u32);
        StageLayout {
            area,
            port,
            stands: out.iter().map(|t| t.1.into()).collect(),
            tiles: out,
            focused: middle,
            focus,
            activity: None,
            max_scroll: 0,
            across: false,
            shown: (0, tiles.len()),
            who: middle.is_none().then_some(stage),
            direct: true,
            seats: tiles,
        }
    }

    /// How long the call has lasted, or what stands in for it, and how it is
    /// protected, behind a dot.
    pub(super) fn dm_meta(&self, v: &Controller) -> String {
        let st = &self.shell.stage;
        let time = if let Some((words, _)) = super::dock::not_up(v) {
            words.to_string()
        } else if !peer_joined(v) {
            web!("dm.calling").to_string()
        } else {
            st.since
                .map_or_else(String::new, |since| clock(st.now.saturating_sub(since)))
        };
        match (time.is_empty(), v.encrypted()) {
            (false, true) => format!("{time} · {}", web!("dm.callEncrypted")),
            (true, true) => web!("dm.callEncrypted").to_string(),
            _ => time,
        }
    }

    /// The whole second the call's clock shows, while it shows.
    pub(super) fn clock_second(&self) -> Option<u64> {
        let v = self.voice.as_ref()?;
        let st = &self.shell.stage;
        let since = st.since?;
        let up = super::dock::not_up(v).is_none() && peer_joined(v);
        (self.stage_shown() && v.direct().is_some() && up)
            .then(|| st.now.saturating_sub(since) / 1000)
    }

    /// When the clock next turns over: on the call's whole seconds.
    pub(super) fn clock_deadline(&self) -> Option<u64> {
        let second = self.clock_second()?;
        Some(self.shell.stage.since? + (second + 1) * 1000)
    }

    /// Why the other person's picture or sound is missing.
    pub(super) fn peer_note(&self, v: &Controller) -> Option<String> {
        let peer = v.peer()?;
        let tiles = v.tiles();
        let seat = tiles.iter().find(|t| !t.screen && t.user == peer)?;
        self.tile_note(v, seat)
    }

    /// Whether the other person is there with their microphone off.
    fn peer_muted(&self, v: &Controller) -> bool {
        let peer = v.peer().unwrap_or_default();
        let member = v.participants().iter().find(|m| m.user_id == peer);
        member.is_some_and(|m| m.muted)
    }

    /// Lays the other person's face out in the middle `r` of a room `call`
    /// wide: the face, the name's row and the note, over the meta line.
    pub(super) fn who_face(&self, v: &Controller, r: Rect, call: u32) -> WhoFace {
        let side: i32 = if call < NARROW { 112 } else { 128 };
        let name = v.current.map_or("", |i| v.rooms[i].name.as_str());
        let note = self.peer_note(v).map_or_else(Vec::new, |text| {
            note_lines(&text, r.width.saturating_sub(16), 3)
        });
        let noted = match note.len() as i32 {
            0 => 0,
            n => 4 + n * NOTE_ROW,
        };
        let button: u32 = if self.shell.coarse { 44 } else { 36 };
        let high = NAME_ROW.max(button as i32);
        let meta = if self.dm_meta(v).is_empty() {
            0
        } else {
            4 + 20
        };
        let block = side + UNDER + high + noted;
        let top = r.y + (r.height as i32 - block - meta).max(0) / 2;
        let x = r.x + r.width as i32 / 2;
        // `.t-name` in the face: 20 px at 600. The web's grid keeps a gap for
        // the mute mark also when there is none, so the name stands off the
        // middle by half of it. The button follows, and as much is empty
        // before the name.
        let face = Face::new(20, 600);
        let mark: u32 = if self.peer_muted(v) { 8 + 14 } else { 8 };
        let name = fit_face(name, face, r.width.saturating_sub(16 + mark + 8 + button));
        let wide = face.width(&name) as i32;
        let from = x - (wide + mark as i32) / 2;
        let row = Rect::new(r.x, top + side + UNDER, r.width, high as u32);
        let more = Rect::new(
            from + wide + mark as i32 + 8,
            row.y + (high - button as i32) / 2,
            button,
            button,
        );
        let line = wide as u32 + mark + 2 * (8 + button);
        let noted_w = note.iter().map(|n| width(n, 12)).max().unwrap_or(0);
        let across = line.max(side as u32).max(noted_w).min(r.width);
        WhoFace {
            side,
            top,
            x,
            name,
            from,
            to: from + wide,
            row,
            note,
            more,
            tile: Rect::new(x - across as i32 / 2, top, across, block as u32),
        }
    }

    /// The other person's face in the middle, ringed while they speak or
    /// while you call them, their name with the mute mark, the note when
    /// their picture or sound is missing, and the meta line.
    pub(super) fn paint_who(&self, s: &mut Surface, v: &Controller, r: Rect, call: u32) {
        let WhoFace {
            side,
            top,
            x,
            name,
            from,
            to,
            row,
            note,
            tile,
            ..
        } = self.who_face(v, r, call);
        let peer = v.peer().unwrap_or_default();
        let muted = self.peer_muted(v);
        let joined = peer_joined(v);
        let speaking = joined && !muted && v.speaking(peer);
        let ringing = v.connected && !joined;
        let ring = if speaking {
            BRAND
        } else if ringing {
            self.appearance.tones.line_strong
        } else {
            Color::default()
        };
        let ring = s.ease("call face ring", peer, ring, BASE);
        // The ring is the face's own, so it swells with it.
        let out = side + 2 * (RING + RING_GAP);
        let at = Rect::new(x - out / 2, top - RING - RING_GAP, out as u32, out as u32);
        let pose = crate::face::speaking_pop(s, peer, speaking);
        s.group(pose, at, |s| {
            s.border(at, out as u32 / 2, RING as u32, ring);
            crate::view::avatar(self, s, x - side / 2, top, side as u32, peer, None);
        });
        let high = row.height as i32;
        let y = LineBox::centred_in(20, 2800, row.y + (high - 28) / 2, 28);
        crate::view::label_face(s, from, y, to, &name, Face::new(20, 600), INK);
        if muted {
            icon(s, "micSlash", to + 8, row.y + (high - 14) / 2, 14, RED);
        }
        // Under the name, over the meta line, as the web's note in the face.
        paint_note(s, x, row.y + high + 4, &note, BODY);
        let meta = self.dm_meta(v);
        if !meta.is_empty() {
            // `.dm-call-meta`: 13 px with tabular figures.
            let face = Face::regular(13).tabular();
            let meta = fit_face(&meta, face, r.width.saturating_sub(16));
            let mx = x - face.width(&meta) as i32 / 2;
            let end = r.x + r.width as i32;
            crate::view::label_face(
                s,
                mx,
                tile.y + tile.height as i32 + 4 + centred_in(13, 2000, 20),
                end,
                &meta,
                face,
                BODY,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::voice::{Member, Roster, Sealed, Streams, Update, fixture};

    /// You call "Osoba 1" in an encrypted conversation and open the stage.
    fn direct(w: u32, h: u32) -> ChatScene {
        let mut scene = ChatScene::new(w, h, 12);
        scene.me_id("me".into());
        let mut voice = fixture();
        voice.call("dm", "Osoba 1", "Osoba 0", true);
        scene.voice = Some(voice);
        scene.voice_update(Update::Connected(1));
        scene.media_action(Media);
        scene
    }
    fn join(scene: &mut ChatScene, muted: bool) {
        scene.voice_update(Update::Roster(Roster {
            channel_id: "dm".into(),
            sequence: 1,
            participants: vec![Member {
                user_id: "Osoba 0".into(),
                display_name: "Osoba 1".into(),
                muted,
                ..Default::default()
            }],
        }));
    }
    fn picture() -> std::sync::Arc<stellarr_client::voice::Picture> {
        fixture_picture(1280, 720, |frame| frame.clear(rgb(16, 54, 70)))
    }
    fn feed(scene: &mut ChatScene) {
        for track in scene.voice.as_ref().unwrap().sources.clone() {
            scene.voice_update(Update::Picture(1, track, picture()));
        }
    }
    fn layout(scene: &ChatScene) -> StageLayout {
        let v = scene.voice.as_ref().unwrap();
        scene.stage_layout(v, scene.stage_area(v))
    }
    fn has(scene: &ChatScene, c: Control) -> bool {
        scene.media_buttons().iter().any(|b| b.0 == c)
    }
    fn meta(scene: &ChatScene) -> String {
        scene.dm_meta(scene.voice.as_ref().unwrap())
    }

    #[test]
    fn voice_clock_counts_minutes_and_seconds() {
        assert_eq!(clock(0), "00:00");
        assert_eq!(clock(59_999), "00:59");
        assert_eq!(clock(61_500), "01:01");
        assert_eq!(clock(75 * 60_000 + 3_000), "75:03");
    }

    /// Calling: their face in the middle ringed, "Calling…", you in the
    /// corner. Once they join the clock runs from the connection, ticking
    /// on its whole seconds.
    #[test]
    fn voice_direct_call_rings_then_counts_like_web() {
        let mut scene = direct(1280, 800);
        scene.tick(1_000);
        let l = layout(&scene);
        assert!(l.direct && l.who.is_some() && l.focused.is_none());
        assert_eq!(l.tiles.len(), 1);
        // Beside the bar, 20 px off the room's edges.
        let r = scene.stage_rect();
        let (x, y) = (r.x + r.width as i32 - 212, 800 - 140);
        assert_eq!(l.tiles[0].1, Rect::new(x, y, 192, 120));
        let encrypted = web!("dm.callEncrypted");
        assert_eq!(
            meta(&scene),
            format!("{} · {encrypted}", web!("dm.calling"))
        );
        assert_eq!(scene.clock_deadline(), None);
        assert!(
            scene
                .media_buttons()
                .iter()
                .all(|b| !matches!(b.0, Tile(_) | Grid | Strip))
        );
        join(&mut scene, true);
        assert_eq!(meta(&scene), format!("00:00 · {encrypted}"));
        assert!(scene.tick(62_500));
        assert_eq!(meta(&scene), format!("01:01 · {encrypted}"));
        assert_eq!(scene.clock_deadline(), Some(63_000));
        assert_eq!(scene.stage_deadline(), Some(63_000));
        scene.tick(62_900);
        assert_eq!(scene.clock_second(), Some(61));
        // The server is away: that stands in for the clock, which runs on.
        scene.voice_update(Update::Reconnecting(1, true));
        assert_eq!(
            meta(&scene),
            format!("{} · {encrypted}", web!("shell.voiceReconnecting"))
        );
        let who = scene
            .stage_nodes()
            .into_iter()
            .find(|n| n.control.is_none());
        let about = who.and_then(|n| n.description).unwrap();
        assert!(
            about.starts_with(web!("shell.voiceReconnecting")),
            "{about}"
        );
        assert_eq!(scene.clock_deadline(), None);
        scene.voice_update(Update::Reconnecting(1, false));
        assert_eq!(meta(&scene), format!("01:01 · {encrypted}"));
        // They leave: as on the web, the call rings for them again.
        scene.voice_update(Update::Roster(Roster {
            channel_id: "dm".into(),
            sequence: 2,
            participants: vec![],
        }));
        assert_eq!(
            meta(&scene),
            format!("{} · {encrypted}", web!("dm.calling"))
        );
        assert_eq!(scene.clock_second(), None);
        let mut s = Surface::new(1280, 800);
        scene.draw(&mut s);
    }

    /// A screen takes the middle and they move above you; watching it gives
    /// it the picture and its controls, but no grid to go back to.
    #[test]
    fn voice_direct_call_screen_takes_the_middle() {
        let mut scene = direct(1280, 800);
        scene.voice.as_mut().unwrap().fixture_crowd(1, 1);
        let v = scene.voice.as_ref().unwrap();
        let tiles = v.tiles();
        let screen = tiles.iter().position(|t| t.screen).unwrap();
        let them = tiles.iter().position(|t| !t.screen && t.user == "Osoba 0");
        let l = layout(&scene);
        assert_eq!(l.focused, Some(screen));
        let corner: Vec<_> = l.tiles[1..].iter().map(|t| t.0).collect();
        assert_eq!(corner.len(), 2);
        assert_eq!(Some(corner[0]), them);
        assert!(l.focus.unwrap().x + l.focus.unwrap().width as i32 <= l.tiles[1].1.x);
        // Not watched yet: the middle takes the click that watches it.
        assert!(has(&scene, Tile(screen)) && !has(&scene, Unwatch));
        scene.media_action(Tile(screen));
        feed(&mut scene);
        for c in [Unwatch, ShareVolume, ScreenFull] {
            assert!(has(&scene, c), "{c:?}");
        }
        assert!(!has(&scene, Grid) && !has(&scene, Strip) && !has(&scene, Tile(screen)));
        scene.media_action(ScreenFull);
        assert!(scene.screen_full() && scene.stage_fullscreen());
        scene.event(Event::Key(Key::Escape), 0);
        assert!(!scene.screen_full() && scene.stage_panel());
        scene.media_action(Unwatch);
        assert!(scene.voice.as_ref().unwrap().watching().is_none());
        assert_eq!(layout(&scene).focused, Some(screen));
        // Their share ends: their camera takes the middle, held in its frame.
        let mut camera = scene.voice.as_ref().unwrap().sources.clone();
        camera.retain(|t| t.source == Source::Camera);
        scene.voice_update(Update::Sources(1, camera));
        feed(&mut scene);
        let v = scene.voice.as_ref().unwrap();
        let l = layout(&scene);
        let middle = &v.tiles()[l.focused.unwrap()];
        assert!(!middle.screen && middle.user == "Osoba 0");
        assert_eq!(l.tiles.len(), 2);
        let f = l.focus.unwrap();
        assert_eq!(f.width * 9 / 16, f.height);
        let mut s = Surface::new(1280, 800);
        scene.draw(&mut s);
    }

    /// The corner lies at the bar's right end, where the web's covers the
    /// view's own controls. They stand beside it where the room has the
    /// width, and nothing is offered under it.
    #[test]
    fn voice_direct_call_corner_covers_no_control() {
        for (w, room, shown) in [(1340, 964, false), (1920, 1340, true)] {
            for shared in [false, true] {
                let mut scene = direct(w, 800);
                assert_eq!(scene.stage_rect().width, room);
                if shared {
                    scene.voice.as_mut().unwrap().fixture_crowd(1, 1);
                }
                let l = layout(&scene);
                let buttons = scene.media_buttons();
                for c in [Cinema, FullStage] {
                    assert_eq!(has(&scene, c), shown, "{w} {c:?}");
                }
                for (i, &(c, b, _)) in buttons.iter().enumerate() {
                    let under = |t: &&(usize, Rect)| t.1.intersection(b).is_some();
                    let tile = l.tiles[usize::from(shared)..].iter().find(under);
                    assert!(tile.is_none() || matches!(c, Tile(_)), "{w} {c:?}");
                    let clear = |o: &(Control, Rect, _)| {
                        matches!(o.0, Tile(_)) || o.1.intersection(b).is_none()
                    };
                    let tiles = matches!(c, Tile(_) | ScreenFull | Pip);
                    assert!(tiles || buttons[..i].iter().all(clear), "{w} {c:?}");
                }
            }
        }
    }

    /// Cinema takes the header with nobody sharing, and the padding and the
    /// corner once a screen has the middle.
    #[test]
    fn voice_direct_call_cinema_is_for_the_screen() {
        let mut scene = direct(1280, 800);
        scene.media_action(Cinema);
        let room = scene.stage_rect();
        assert_eq!(room.y, 0);
        assert_eq!(layout(&scene).tiles.len(), 1, "you keep your tile");
        scene.voice.as_mut().unwrap().fixture_crowd(1, 1);
        let l = layout(&scene);
        let screen = l.focused.unwrap();
        assert!(l.seats[screen].screen && l.tiles.len() == 1);
        assert_eq!((l.area.x, l.area.y, l.area.width), (room.x, 0, room.width));
        assert_eq!(l.focus.unwrap().width, room.width);
        scene.media_action(Cinema);
        assert_eq!(layout(&scene).tiles.len(), 3);
    }

    /// Their camera is on but held back, with no picture yet: their face
    /// stays in the middle and says so under the name, as the web's note.
    #[test]
    fn voice_direct_call_face_says_the_camera_is_held_back() {
        let mut scene = direct(1280, 800);
        scene.voice.as_mut().unwrap().fixture_crowd(1, 1);
        let mut camera = scene.voice.as_ref().unwrap().sources.clone();
        camera.retain(|t| t.source == Source::Camera);
        scene.voice_update(Update::Sources(1, camera.clone()));
        let who = |scene: &ChatScene| {
            let nodes = scene.stage_nodes();
            let who = nodes
                .into_iter()
                .find(|n| n.identity.as_deref() == Some("who"));
            who.map(|n| n.description.unwrap_or_default())
        };
        assert!(!who(&scene).unwrap().contains(web!("voice.pictureHeldBack")));
        let streams = Streams {
            held: camera,
            ..Default::default()
        };
        scene.voice_update(Update::Streams(1, streams));
        let v = scene.voice.as_ref().unwrap();
        assert!(scene.peer_note(v).is_some() && layout(&scene).who.is_some());
        assert!(who(&scene).unwrap().contains(web!("voice.pictureHeldBack")));
        let mut s = Surface::new(1280, 800);
        scene.draw(&mut s);
        feed(&mut scene);
        let v = scene.voice.as_ref().unwrap();
        assert!(scene.peer_note(v).is_none() && who(&scene).is_none());
    }

    /// Their media reaches this side and does not decrypt: the face, or the
    /// screen you watch, says so in the web's words, without the last
    /// picture, and a reader is told at once.
    #[test]
    fn voice_direct_call_says_what_does_not_decrypt() {
        let mut scene = direct(1280, 800);
        join(&mut scene, false);
        let says = |scene: &ChatScene, words: &str| {
            let who = (scene.stage_nodes().into_iter())
                .find(|n| n.identity.as_deref() == Some("who"))
                .is_some_and(|n| n.description.unwrap_or_default().contains(words));
            let tree = crate::accessibility::Snapshot::new(1., None, Some(scene));
            let status = (tree.items.iter())
                .any(|i| i.node.role() == accesskit::Role::Status && i.node.label() == Some(words));
            (who, status)
        };
        let set = |scene: &mut ChatScene, audio, video| {
            let mut streams = Streams::default();
            let sealed = Sealed { audio, video };
            streams.sealed.insert("Osoba 0".into(), sealed);
            scene.voice_update(Update::Streams(1, streams));
        };
        let sound = "Nie można odszyfrować dźwięku od Osoba 1";
        assert_eq!(says(&scene, sound), (false, false));
        set(&mut scene, true, false);
        assert_eq!(says(&scene, sound), (true, true));
        // Both, while their screen waits for you to watch it: it is not
        // the screen that says so yet.
        scene.voice.as_mut().unwrap().fixture_crowd(1, 1);
        feed(&mut scene);
        set(&mut scene, true, true);
        let both = "Nie można odszyfrować dźwięku ani obrazu od Osoba 1";
        let v = scene.voice.as_ref().unwrap();
        let tiles = v.tiles();
        let screen = tiles.iter().position(|t| t.screen).unwrap();
        assert_eq!(scene.peer_note(v).as_deref(), Some(both));
        assert!(scene.tile_note(v, &tiles[screen]).is_none());
        scene.media_action(Tile(screen));
        feed(&mut scene);
        let v = scene.voice.as_ref().unwrap();
        assert!(tiles.iter().all(|t| v.frame(t).is_none()));
        assert_eq!(
            scene.tile_note(v, &tiles[screen]).as_deref(),
            Some("Nie można odszyfrować obrazu od Osoba 1")
        );
        for (w, h) in [(1280, 800), (420, 800)] {
            scene.resize(w, h);
            let mut s = Surface::new(w, h);
            scene.draw(&mut s);
        }
        // It opens again.
        scene.voice_update(Update::Streams(1, Streams::default()));
        feed(&mut scene);
        let v = scene.voice.as_ref().unwrap();
        assert!(tiles.iter().all(|t| scene.tile_note(v, t).is_none()));
        assert!(v.frame(&tiles[screen]).is_some());
    }

    #[test]
    #[ignore = "writes what a call says of missing media to STELLARR_PREVIEW_DIR"]
    fn preview_what_does_not_decrypt() {
        crate::language::sign_in(crate::language::Locale::Pl);
        let shot = |scene: &ChatScene, name: &str| {
            let mut s = Surface::new(scene.geometry.w, scene.geometry.h);
            scene.draw(&mut s);
            crate::room_header::preview(&s, name);
        };
        let sealed = |audio, video| {
            let mut streams = Streams::default();
            let sealed = Sealed { audio, video };
            streams.sealed.insert("Osoba 0".into(), sealed);
            Update::Streams(1, streams)
        };
        for w in [1280, 420] {
            let mut scene = direct(w, 800);
            scene.voice.as_mut().unwrap().fixture_crowd(1, 0);
            scene.voice_update(sealed(true, true));
            shot(&scene, &format!("sealed-dm-{w}"));
            let v = scene.voice.as_ref().unwrap();
            let screen = v.tiles().iter().position(|t| t.screen).unwrap();
            scene.media_action(Tile(screen));
            shot(&scene, &format!("sealed-dm-{w}-screen"));
            let mut scene = super::super::room::tests::call(w, 800, 5);
            scene.voice_update(sealed(true, false));
            shot(&scene, &format!("sealed-room-{w}"));
        }
    }

    /// Narrow, the corner moves to the top and shrinks, and lies over the
    /// middle as on the web. The middle's controls stay over the corner,
    /// so a press on one still reaches it.
    #[test]
    fn voice_direct_call_corner_moves_up_when_narrow() {
        let mut scene = direct(700, 600);
        join(&mut scene, false);
        let l = layout(&scene);
        let me = l.tiles.last().unwrap().1;
        assert_eq!(
            me,
            Rect::new(l.area.x + l.area.width as i32 - 128, l.area.y + 16, 112, 70)
        );
        scene.voice.as_mut().unwrap().fixture_crowd(1, 1);
        let screen = scene
            .voice
            .as_ref()
            .unwrap()
            .tiles()
            .iter()
            .position(|t| t.screen);
        scene.media_action(Tile(screen.unwrap()));
        feed(&mut scene);
        let l = layout(&scene);
        let focus = l.focus.unwrap();
        assert_eq!(l.tiles.len(), 3);
        assert_eq!(
            focus.y,
            l.area.y + 16 + (l.area.height as i32 - 32 - focus.height as i32) / 2
        );
        assert!(
            l.tiles[1..]
                .iter()
                .any(|t| t.1.intersection(focus).is_some())
        );
        let buttons = scene.media_buttons();
        let full = buttons.iter().find(|b| b.0 == ScreenFull).unwrap().1;
        assert!(
            l.tiles[1..]
                .iter()
                .any(|t| t.1.intersection(full).is_some())
        );
        let (x, y) = (full.x + 16, full.y + 16);
        assert_eq!(
            buttons.iter().find(|b| b.1.contains(x, y)).map(|b| b.0),
            Some(ScreenFull)
        );
        scene.event(Event::Move(x, y), 0);
        scene.event(Event::Down, 0);
        scene.event(Event::Up, 0);
        assert!(scene.screen_full());
    }

    #[test]
    #[ignore = "writes synthetic direct call snapshots"]
    fn voice_direct_call_preview() {
        use std::io::Write;
        let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
        let save = |scene: &ChatScene, name: &str, w: u32, h: u32| {
            let mut s = Surface::new(w, h);
            scene.draw(&mut s);
            let path = dir.join(format!("dm-{name}-{w}.ppm"));
            let mut file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
            write!(file, "P6\n{w} {h}\n255\n").unwrap();
            for p in s.pixels().as_chunks::<4>().0 {
                file.write_all(&p[..3]).unwrap()
            }
        };
        for (w, h) in [(320, 600), (680, 680), (1280, 800), (1920, 1080)] {
            let mut scene = direct(w, h);
            scene.tick(1_000);
            save(&scene, "calling", w, h);
            join(&mut scene, true);
            scene.voice_update(Update::Speakers(1, vec!["Osoba 0".into()]));
            scene.tick(84_000);
            save(&scene, "joined", w, h);
            let mut scene = direct(w, h);
            scene.voice.as_mut().unwrap().fixture_crowd(1, 1);
            save(&scene, "screen", w, h);
            let screen = scene
                .voice
                .as_ref()
                .unwrap()
                .tiles()
                .iter()
                .position(|t| t.screen);
            scene.media_action(Tile(screen.unwrap()));
            feed(&mut scene);
            scene.pointer = Some((w as i32 / 2, h as i32 / 3));
            save(&scene, "watching", w, h);
            let mut camera = scene.voice.as_ref().unwrap().sources.clone();
            camera.retain(|t| t.source == Source::Camera);
            scene.voice_update(Update::Sources(1, camera));
            save(&scene, "camera", w, h);
        }
    }
}
