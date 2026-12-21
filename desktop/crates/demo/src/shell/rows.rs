//! Rail rows as the web draws them: the header buttons, spaced captions with
//! their carets, channel rows with unread weight, mute mark and the managers'
//! cog, and voice rooms with who is speaking, muted, on camera or live.
use super::*;
use crate::channel_panel::{replies, snippet};
use navigation::{LIFTED, Look};
use stellarr_client::voice::{Member, Source};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, LineBox, centred, centred_in, draw_heavy, heavy_width};
use view::label_face;

/// `--on-live`, over the badge of a screen being shared.
const ON_LIVE: Color = Color::rgb(0, 28, 11);

/// How far down the rail the first `n` threads of a channel reach. Each row
/// is 41.5 px: 5 px, a line of 12 px at 1.35, 1 px, one of 11 px at 1.3 and
/// 5 px. The browser rounds where each one starts.
pub(super) const fn threads_height(n: usize) -> u32 {
    (83 * n as u32).div_ceil(2)
}

/// `button.group-caption` in its row: a line of 17.6 px in the middle of 22.
pub(super) fn caption_box(r: Rect) -> Rect {
    Rect::new(r.x, r.y + 2, r.width, 18)
}

/// The marks on a seat in the rail.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct OccupantMarks {
    pub speaking: bool,
    pub camera: bool,
    pub live: bool,
}

impl ChatScene {
    /// Header buttons from the right: invite, edit, create, 32 px round with
    /// 4 px between them and 12 px to the rail's edge.
    pub(super) fn header_button(&self, slot: u8) -> Rect {
        let end = self.geometry.rail.x + self.geometry.rail.width as i32;
        let shown = [
            self.suggestions.allowed("manageServer"),
            self.can_open_server_settings(),
            self.create_in_header(),
        ];
        let before = shown[..usize::from(slot)].iter().filter(|&&b| b).count() as i32;
        Rect::new(end - 44 - 36 * before, 10, 32, 32)
    }
    /// Where the server name stops: before the leftmost header button.
    pub(crate) fn header_name_end(&self) -> i32 {
        let g = &self.geometry;
        let end = g.rail.x + g.rail.width as i32;
        if self.live.is_none() {
            return end - 12;
        }
        self.controls()
            .iter()
            .filter(|(c, _)| matches!(c, Invite | Manage | RailSettings(None)))
            .map(|(_, r)| r.x - 4)
            .min()
            .unwrap_or(end - 12)
    }
    fn rail_row_hot(&self, row: Control) -> bool {
        let hot = |c: Option<Control>| match (c, row) {
            (Some(Channel(i) | ThreadList(i) | ChannelCog(i)), Channel(j)) => i == j,
            (Some(Voice(i) | VoiceCog(i)), Voice(j)) => i == j,
            _ => false,
        };
        hot(self.focus.hovered) || hot(self.focus.focused)
    }
    /// The managers' cog on a hovered or focused row, at its right edge. A
    /// channel's thread toggle makes room for it.
    pub(super) fn row_cog(&self, c: Control, r: Rect) -> Option<(Control, Rect)> {
        // The cheap test first: controls() asks this for every rail row.
        if !self.rail_row_hot(c) || !self.suggestions.allowed("manageChannels") {
            return None;
        }
        let cog = match c {
            Channel(i) => ChannelCog(i),
            Voice(i) => VoiceCog(i),
            _ => return None,
        };
        Some((cog, Rect::new(r.x + r.width as i32 - 20, r.y + 6, 20, 20)))
    }
    /// The toggle of a channel that has threads, at the row's right edge or
    /// before the cog.
    pub(super) fn thread_toggle(&self, i: usize, r: Rect) -> Option<Rect> {
        if self.threads.of(i).is_empty() {
            return None;
        }
        let cog = self.row_cog(Channel(i), r).map_or(0, |_| 20);
        Some(Rect::new(r.x + r.width as i32 - 20 - cog, r.y + 6, 20, 20))
    }
    /// `.channel-main`: the row up to its buttons, which is what opens it.
    pub(super) fn row_main(&self, c: Control, r: Rect) -> Rect {
        let cog = self.row_cog(c, r).map_or(0, |_| 20);
        let toggle = match c {
            Channel(i) => self.thread_toggle(i, r).map_or(0, |_| 20),
            _ => 0,
        };
        Rect::new(r.x, r.y, r.width - cog - toggle, 32)
    }
    /// The room shows this channel itself, not a thread of it nor the call.
    pub(crate) fn channel_shown(&self, i: usize) -> bool {
        i == self.active && !self.in_thread() && !self.shell.media_open
    }
    /// The room shows the call in this channel. Being in the call lights
    /// nothing by itself.
    pub(crate) fn call_shown(&self, i: usize) -> bool {
        self.shell.media_open && self.voice.as_ref().is_some_and(|v| v.current == Some(i))
    }
    pub(super) fn rail_cog(&mut self, c: Control) {
        let row = match c {
            ChannelCog(i) => Channel(i),
            VoiceCog(i) => Voice(i),
            _ => return,
        };
        if let Some(room) = self.rail_room(row) {
            self.open_channel_settings(&room.id);
        }
    }

    pub(crate) fn paint_header_button(&self, s: &mut Surface, c: Control, r: Rect) {
        let hover = self.rail_hover(c);
        self.rail_wash(s, r, 16, OVER, hover);
        let (name, size) = match c {
            Invite => ("userAdd", 17),
            Manage => ("edit", 16),
            _ => ("plus", 16),
        };
        let ink = self.rail_lit(DIM, if c == Invite { LILAC } else { INK }, hover);
        let at = (32 - size) / 2;
        icon(s, name, r.x + at, r.y + at, size as u32, ink);
    }
    /// Uppercase 11 px at 600 with the web's 0.08 em letter spacing.
    pub(crate) fn spaced(s: &mut Surface, x: i32, y: i32, end: i32, value: &str, color: Color) {
        let mut pen = x * 100;
        s.with_clip(Rect::new(x, y, (end - x).max(0) as u32, 19), |s| {
            let mut buf = [0; 4];
            for ch in value.chars() {
                let ch = ch.encode_utf8(&mut buf);
                draw_heavy(s, pen / 100, y, ch, 11, color);
                pen += heavy_width(ch, 11) as i32 * 100 + 88;
            }
        });
    }
    /// The button over a group's caption, before its caret.
    pub(super) fn caption_button(&self, c: Control, r: Rect) -> Option<(Control, Rect)> {
        let Group(i) = c else { return None };
        let shown = self.shell.navigation.is_some() && self.suggestions.allowed("manageChannels");
        let at = Rect::new(r.x + r.width as i32 - 46, r.y, 22, 22);
        shown.then_some((RailSettings(Some(i)), at))
    }
    /// `.rail-add` and `.rail-section-cog`: they come in with the caption's
    /// hover.
    pub(super) fn paint_caption_button(&self, s: &mut Surface, c: Control, r: Rect) {
        let RailSettings(Some(i)) = c else { return };
        let shown = if self.focus.focused == Some(c) {
            255
        } else {
            self.rail_row(Group(i))
        };
        if shown == 0 {
            return;
        }
        let hover = self.rail_hover(c);
        self.rail_wash(s, r, 6, OVER, hover.min(shown));
        let name = if self.section_heading(i) {
            "gear"
        } else {
            "plus"
        };
        let ink = fade(self.rail_lit(DIM, INK, hover), shown);
        icon(s, name, r.x + 4, r.y + 4, 14, ink);
    }
    pub(super) fn paint_caption(&self, s: &mut Surface, c: Control, r: Rect, look: Look) {
        let end = r.x + r.width as i32;
        let (title, folded, i) = match c {
            Group(i) => (self.group(i), self.shell.collapsed.contains(&i), Some(i)),
            _ => (web!("shell.voiceChannels"), self.shell.voice_folded, None),
        };
        let hover = self.focus.hovered == Some(c)
            || i.is_some_and(|i| self.focus.hovered == Some(RailSettings(Some(i))));
        let ink = match (look.taking, hover) {
            (true, _) => INK,
            (_, true) => BODY,
            _ => DIM,
        };
        if look.taking {
            s.rounded(caption_box(r), 6, OVER);
        }
        self.paint_caret(s, c, (end - 18, r.y + 6), folded, ink);
        let room = if i.is_some() && self.suggestions.allowed("manageChannels") {
            54
        } else {
            22
        };
        Self::spaced(
            s,
            r.x + 8,
            r.y + centred(11, 22),
            end - room,
            &title.to_uppercase(),
            ink,
        );
    }
    pub(crate) fn paint_thread_toggle(&self, s: &mut Surface, c: Control, r: Rect, i: usize) {
        let hover = self.rail_hover(c);
        self.rail_wash(s, r, 6, self.appearance.tones.surface_pop, hover);
        let folded = self.listed_threads(i) == 0;
        let ink = self.rail_lit(DIM, INK, hover);
        self.paint_caret(s, c, (r.x + 5, r.y + 5), folded, ink);
    }
    /// The ground of a channel's row.
    fn paint_row_ground(&self, s: &mut Surface, r: Rect, on: bool, hover: u8, look: Look) {
        if look.carried {
            s.shadow(r, 6, 4, 14, LIFTED);
            s.rounded(r, 6, OVER);
        } else if on {
            s.rounded(r, 6, ROOM);
        } else {
            self.rail_wash(s, r, 6, OVER, hover);
        }
    }
    pub(crate) fn paint_cog(&self, s: &mut Surface, c: Control, r: Rect) {
        let hover = self.rail_hover(c);
        let active = match c {
            ChannelCog(i) => self.channel_shown(i),
            VoiceCog(i) => self.call_shown(i),
            _ => false,
        };
        let ground = if active {
            OVER
        } else {
            self.appearance.tones.surface_pop
        };
        self.rail_wash(s, r, 6, ground, hover);
        let ink = self.rail_lit(DIM, INK, if active { 255 } else { hover });
        icon(s, "gear", r.x + 4, r.y + 4, 13, ink);
    }
    pub(super) fn paint_channel(&self, s: &mut Surface, c: Control, r: Rect, i: usize, look: Look) {
        let on = self.channel_shown(i);
        let hover = self.rail_row(c);
        self.paint_row_ground(s, r, on, hover, look);
        let unread = if i == self.active {
            0
        } else {
            self.shell.unread.get(i).copied().unwrap_or(0)
        };
        let glyph = if on {
            INK
        } else if unread > 0 {
            BODY
        } else {
            DIM
        };
        draw(
            s,
            r.x + 8 + (16 - width("#", 13) as i32) / 2,
            r.y + centred(13, r.height),
            "#",
            13,
            glyph,
        );
        let main = self.row_main(c, r);
        let mut end = main.x + main.width as i32 - 8;
        if unread > 0 && !self.rail_row_hot(c) {
            let n = if unread > 99 {
                "99+".to_string()
            } else {
                unread.to_string()
            };
            let face = Face::new(11, 600).tabular();
            let wide = face.width(&n);
            let w = wide.max(8) + 10;
            end -= w as i32;
            s.rounded(Rect::new(end, r.y + 7, w, 18), 9, BRAND);
            let y = LineBox::centred(11, r.y + 7, 18);
            face.draw(s, end + (w - wide) as i32 / 2, y, &n, ON_BRAND);
            end -= 8;
        }
        let muted = self
            .rail_room_id(c)
            .is_some_and(|id| self.shell.muted.contains(id));
        if muted {
            end -= 13;
            icon(s, "bellSlash", end, r.y + 10, 13, DIM);
            end -= 8;
        }
        let ink = self.rail_lit(BODY, INK, if on || unread > 0 { 255 } else { hover });
        let face = Face::new(13, if unread > 0 { 600 } else { 400 });
        let y = r.y + centred(13, r.height);
        label_face(s, r.x + 32, y, end, self.channel(i), face, ink);
    }
    /// `.channel-thread`: the first message's words over who wrote it and how
    /// many answers it has.
    pub(crate) fn paint_thread_row(&self, s: &mut Surface, r: Rect, i: usize, n: usize) {
        let Some(thread) = self.threads.of(i).get(n) else {
            return;
        };
        let hover = self.rail_hover(ThreadRow(i, n));
        let shown = self.shows_thread(i, &thread.root.id);
        if shown == Some(true) {
            s.rounded(r, 6, ROOM);
        } else {
            self.rail_wash(s, r, 6, OVER, hover);
        }
        // One being opened stands back until it is read.
        let level = if shown == Some(false) { 140 } else { 255 };
        let ink = |from, to| {
            let lit = if shown == Some(true) { 255 } else { hover };
            fade(self.rail_lit(from, to, lit), level)
        };
        let end = r.x + r.width as i32 - 8;
        icon(s, "thread", r.x + 28, r.y + 7, 13, ink(DIM, DIM));
        let words = snippet(&thread.root.preview);
        let face = Face::new(12, 550);
        // Two lines, 16.2 px and 14.3 px tall, from 5 px down.
        let y = r.y + 5 + centred_in(12, 1620, 16);
        label_face(s, r.x + 50, y, end, &words, face, ink(BODY, INK));
        let about = format!(
            "{} · {}",
            thread.root.author_name,
            replies(thread.reply_count)
        );
        let y = r.y + 22 + centred_in(11, 1430, 14);
        view::label(s, r.x + 50, y, end, &about, 11, ink(DIM, BODY));
    }
    /// What a seat's row marks, as the web's `VoiceOccupantRow`: someone in
    /// this client's call is drawn from their seat, anyone else from what
    /// the server says of them. The server's roster carries the microphone,
    /// the camera and a shared screen but no speech, so speaking is known
    /// only in the room this client is in, on the web as here.
    pub(crate) fn occupant_marks(&self, i: usize, n: usize) -> OccupantMarks {
        let Some(v) = &self.voice else {
            return OccupantMarks::default();
        };
        let Some(m) = v
            .rooms
            .get(i)
            .and_then(|room| v.members.get(&room.id)?.get(n))
        else {
            return OccupantMarks::default();
        };
        if v.current != Some(i) {
            return OccupantMarks {
                speaking: false,
                camera: m.camera,
                live: m.sharing,
            };
        }
        let me = m.user_id == self.shell.me_id;
        let shows = |kind: Source| {
            v.sources
                .iter()
                .any(|t| t.user == m.user_id && t.source == kind)
                || me && v.source() == Some(kind)
        };
        OccupantMarks {
            speaking: v.speaking(&m.user_id),
            camera: shows(Source::Camera),
            live: shows(Source::Screen),
        }
    }
    /// A voice room and its occupants, with the marks of `occupant_marks`.
    pub(super) fn paint_voice(&self, s: &mut Surface, c: Control, r: Rect, i: usize, look: Look) {
        let Some(v) = &self.voice else { return };
        let room = &v.rooms[i];
        let members = v.members.get(&room.id).map_or(&[][..], Vec::as_slice);
        self.paint_zone(s, &room.id, r, look.taking, |s| {
            let head = Rect::new(r.x, r.y, r.width, 32);
            self.paint_voice_head(s, c, head, (i, &room.name, members.len()), look);
            for (n, m) in members.iter().enumerate() {
                let row = Rect::new(r.x + 28, r.y + 34 + 30 * n as i32, r.width - 32, 30);
                let pose = self.seat_pose(s, &m.user_id);
                if row.intersection(self.geometry.rail).is_some() {
                    s.group(pose, row, |s| self.paint_occupant(s, row, (i, n), m));
                }
            }
        });
    }
    fn paint_voice_head(
        &self,
        s: &mut Surface,
        c: Control,
        r: Rect,
        (i, name, seated): (usize, &str, usize),
        look: Look,
    ) {
        let on = self.call_shown(i);
        let hover = self.rail_row(c);
        self.paint_row_ground(s, r, on, hover, look);
        let quiet = if on { INK } else { DIM };
        icon(s, "speaker", r.x + 9, r.y + 9, 14, quiet);
        let main = self.row_main(c, r);
        let mut end = main.x + main.width as i32 - 8;
        if seated > 0 && !self.rail_row_hot(c) {
            // `.channel .count`: 11 px at 500, tabular.
            let count = seated.to_string();
            let face = Face::new(11, 500).tabular();
            end -= face.width(&count) as i32;
            let y = LineBox::centred(11, r.y, r.height);
            face.draw(s, end, y, &count, quiet);
            end -= 8;
        }
        let lit = if on || look.taking { 255 } else { hover };
        let ink = self.rail_lit(BODY, INK, lit);
        let y = r.y + centred(13, r.height);
        view::label(s, r.x + 32, y, end, name, 13, ink);
    }
    /// `VoiceOccupantRow`: someone's face, name and marks.
    fn paint_occupant(&self, s: &mut Surface, r: Rect, (i, n): (usize, usize), m: &Member) {
        let me = m.user_id == self.shell.me_id;
        let lit = self.rail_hover(Occupant(i, n));
        let wash = if self.occupant_movable(&m.user_id) {
            lit
        } else {
            0
        };
        self.rail_wash(s, r, 6, OVER, wash);
        let face = Rect::new(r.x + 4, r.y + 3, 24, 24);
        let marks = self.occupant_marks(i, n);
        self.speaking_ring(s, "rail", face, &m.user_id, marks.speaking);
        self.person_face(s, face, &m.user_id, None, PANEL);
        if m.muted {
            s.fill(face, self.role_tint(1, 89));
        }
        let mut end = r.x + r.width as i32 - 4;
        if m.muted {
            end -= 13;
            icon(s, "micSlash", end, r.y + 8, 13, RED);
            end -= 8;
        }
        if marks.live {
            // `.live-badge`: 10 px at 650, spaced 0.02 em.
            let face = Face::new(10, 650).tracking(20);
            let words = web!("share.live");
            let w = face.width(words) + 10;
            end -= w as i32;
            let badge = Rect::new(end, r.y + 7, w, 16);
            s.rounded(badge, 4, self.appearance.tones.live_line);
            face.draw(s, end + 5, badge.y + centred(10, 16), words, ON_LIVE);
            end -= 8;
        }
        if marks.camera {
            end -= 13;
            icon(s, "camera", end, r.y + 8, 13, DIM);
            end -= 8;
        }
        let ink = if m.muted {
            self.rail_tone(DIM)
        } else {
            self.rail_lit(BODY, INK, if me { 255 } else { lit })
        };
        let y = r.y + centred(13, r.height);
        view::label(s, r.x + 36, y, end, &m.display_name, 13, ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::voice::{Roster, Update, fixture};

    fn seat(id: &str, camera: bool, sharing: bool) -> Member {
        Member {
            user_id: id.into(),
            display_name: id.into(),
            camera,
            sharing,
            ..Default::default()
        }
    }

    #[test]
    fn rooms_you_are_not_in_mark_camera_and_live_from_the_roster() {
        let mut scene = ChatScene::new(1280, 800, 12);
        scene.voice = Some(fixture());
        // The server's roster of a room nobody here sits in: one camera,
        // one share, one of neither.
        scene.voice_update(Update::Roster(Roster {
            channel_id: "Planowanie".into(),
            sequence: 1,
            participants: vec![
                seat("Ola", true, false),
                seat("Piotr", false, true),
                seat("Zosia", false, false),
            ],
        }));
        let marks = |s: &ChatScene, n| s.occupant_marks(1, n);
        let plain = OccupantMarks::default();
        assert_eq!(
            marks(&scene, 0),
            OccupantMarks {
                camera: true,
                ..plain
            }
        );
        assert_eq!(
            marks(&scene, 1),
            OccupantMarks {
                live: true,
                ..plain
            }
        );
        assert_eq!(marks(&scene, 2), plain);
        // Speech is not in the roster: a voice heard in this client's call
        // never lights a seat elsewhere.
        scene.voice_update(Update::Speakers(0, vec!["Ola".into()]));
        assert!(!marks(&scene, 0).speaking);

        // In the room this client joins, the seat speaks for itself: the
        // roster's flags give way to the streams the call receives.
        scene.activate(Voice(0));
        scene.voice_update(Update::Connected(1));
        scene.voice_update(Update::Roster(Roster {
            channel_id: "Przy ognisku".into(),
            sequence: 1,
            participants: vec![
                seat("Mira Lis", false, true),
                seat("Norbert Rak", true, false),
                seat("Stefan Król", true, true),
            ],
        }));
        let v = scene.voice.as_mut().unwrap();
        v.fixture_tracks();
        scene.voice_update(Update::Speakers(1, vec!["Norbert Rak".into()]));
        let here = |s: &ChatScene, n| s.occupant_marks(0, n);
        assert_eq!(
            here(&scene, 0),
            OccupantMarks {
                live: true,
                ..plain
            }
        );
        assert_eq!(
            here(&scene, 1),
            OccupantMarks {
                speaking: true,
                camera: true,
                live: false
            }
        );
        // The roster says Stefan has both; nothing of his arrives here.
        assert_eq!(here(&scene, 2), plain);
        // The room left behind keeps the roster's marks.
        assert!(marks(&scene, 0).camera && marks(&scene, 1).live);
    }
}
