//! Rail rows as the web draws them: the header buttons, spaced captions with
//! their carets, channel rows with unread weight, mute mark and the managers'
//! cog, and voice rooms with who is speaking, muted, on camera or live.
use super::*;
use stellarr_client::voice::Source;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{centred, draw_heavy, draw_weighted, heavy_width, weighted_width};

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
    /// The managers' cog on a hovered or focused row, at its right edge, or
    /// just before a text channel's thread toggle. The toggle keeps its place
    /// so nothing moves under a pointer that lands on it.
    pub(super) fn row_cog(&self, c: Control, r: Rect) -> Option<(Control, Rect)> {
        // The cheap test first: controls() asks this for every rail row.
        if !self.rail_row_hot(c) || !self.suggestions.allowed("manageChannels") {
            return None;
        }
        let (cog, end) = match c {
            Channel(i) if self.shell.navigation.is_some() => (ChannelCog(i), 50),
            Channel(i) => (ChannelCog(i), 22),
            Voice(i) => (VoiceCog(i), 22),
            _ => return None,
        };
        Some((cog, Rect::new(r.x + r.width as i32 - end, r.y + 6, 20, 20)))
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
    pub(crate) fn paint_caption(&self, s: &mut Surface, c: Control, r: Rect) {
        let end = r.x + r.width as i32;
        let (title, folded, i) = match c {
            Group(i) => (self.group(i), self.shell.collapsed.contains(&i), Some(i)),
            _ => (web!("shell.voiceChannels"), self.shell.voice_folded, None),
        };
        if let Some(i) = i
            && self.empty_section(i)
        {
            view::label(
                s,
                r.x + 8,
                r.y + 32,
                end - 8,
                web!("section.empty"),
                12,
                DIM,
            );
        }
        let hover = self.focus.hovered == Some(c)
            || i.is_some_and(|i| self.focus.hovered == Some(RailSettings(Some(i))));
        let ink = if hover { BODY } else { DIM };
        icon(
            s,
            if folded { "caretR" } else { "caret" },
            end - 18,
            r.y + 6,
            10,
            ink,
        );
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
        let open = self.threads.count(i) > 0;
        if !open && !self.rail_row_hot(Channel(i)) {
            return;
        }
        let hover = self.rail_hover(c);
        let b = Rect::new(r.x + 5, r.y + 6, 20, 20);
        self.rail_wash(s, b, 6, ROOM, hover);
        let ink = self.rail_lit(DIM, INK, if i == self.active { 255 } else { hover });
        icon(
            s,
            if open { "caret" } else { "caretR" },
            b.x + 5,
            b.y + 5,
            10,
            ink,
        );
    }
    pub(crate) fn paint_cog(&self, s: &mut Surface, c: Control, r: Rect) {
        let hover = self.rail_hover(c);
        self.rail_wash(s, r, 6, ROOM, hover);
        let active = matches!(c, ChannelCog(i) if i == self.active);
        let ink = self.rail_lit(DIM, INK, if active { 255 } else { hover });
        icon(s, "gear", r.x + 4, r.y + 4, 13, ink);
    }
    pub(crate) fn paint_channel(&self, s: &mut Surface, c: Control, r: Rect, i: usize) {
        let on = i == self.active;
        let hot = self.rail_row_hot(c);
        let hover = self.rail_row(c);
        if on {
            s.rounded(r, 6, ROOM);
        } else {
            self.rail_wash(s, r, 6, OVER, hover);
        }
        let unread = if on {
            0
        } else {
            self.shell.unread.get(i).copied().unwrap_or(0)
        };
        let muted = self
            .rail_room_id(c)
            .is_some_and(|id| self.shell.muted.contains(id));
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
        let right = r.x + r.width as i32;
        let cog = self.row_cog(c, r).is_some();
        let mut end = if self.thread_controls() && (self.threads.count(i) > 0 || hot) {
            right - if cog { 52 } else { 29 }
        } else if cog {
            right - 26
        } else {
            right - 8
        };
        let ink = self.rail_lit(BODY, INK, if on || unread > 0 { 255 } else { hover });
        if unread > 0 && !hot {
            let n = if unread > 99 {
                "99+".to_string()
            } else {
                unread.to_string()
            };
            let w = heavy_width(&n, 11).max(8) + 10;
            end -= w as i32;
            s.rounded(Rect::new(end, r.y + 7, w, 18), 9, BRAND);
            draw_heavy(
                s,
                end + (w - heavy_width(&n, 11)) as i32 / 2,
                r.y + 8,
                &n,
                11,
                ON_BRAND,
            );
            end -= 8;
        }
        if muted {
            end -= 13;
            icon(s, "bellSlash", end, r.y + 10, 13, DIM);
            end -= 8;
        }
        let name = self.channel(i);
        if unread > 0 {
            s.with_clip(
                Rect::new(r.x + 32, r.y, (end - r.x - 32).max(0) as u32, 32),
                |s| draw_heavy(s, r.x + 32, r.y + centred(13, r.height), name, 13, ink),
            );
        } else {
            view::label(s, r.x + 32, r.y + centred(13, r.height), end, name, 13, ink);
        }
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
    pub(crate) fn paint_voice(&self, s: &mut Surface, c: Control, r: Rect, i: usize) {
        let Some(v) = &self.voice else { return };
        let rail = self.geometry.rail;
        let room = &v.rooms[i];
        let here = v.current == Some(i);
        let hot = self.rail_row_hot(c);
        let hover = self.rail_row(c);
        let head = Rect::new(r.x, r.y, r.width, 32);
        if here {
            s.rounded(head, 6, ROOM);
        } else {
            self.rail_wash(s, head, 6, OVER, hover);
        }
        let ink = if here {
            MINT
        } else {
            self.rail_lit(BODY, INK, hover)
        };
        icon(
            s,
            "speaker",
            r.x + 9,
            r.y + 9,
            14,
            if here { MINT } else { DIM },
        );
        let members = v.members.get(&room.id).filter(|m| !m.is_empty());
        let mut end = r.x + r.width as i32 - 8;
        if self.row_cog(c, head).is_some() {
            end -= 20;
        } else if let Some(members) = members
            && !hot
        {
            // `.channel .count`: 11 px at 500.
            let count = members.len().to_string();
            end -= weighted_width(&count, 11, 500) as i32;
            draw_weighted(
                s,
                end,
                r.y + centred(11, head.height),
                &count,
                11,
                500,
                if here { INK } else { DIM },
            );
            end -= 8;
        }
        view::label(
            s,
            r.x + 32,
            r.y + centred(13, head.height),
            end,
            &room.name,
            13,
            ink,
        );
        let Some(members) = members else { return };
        let row_end = r.x + r.width as i32;
        for (n, m) in members.iter().enumerate() {
            let y = r.y + 34 + 30 * n as i32;
            if y + 30 < rail.y || y > rail.y + rail.height as i32 {
                continue;
            }
            let me = m.user_id == self.shell.me_id;
            let seat = Occupant(i, n);
            let lit = self.rail_hover(seat);
            let wash = if self.occupant_movable(&m.user_id) {
                lit
            } else {
                0
            };
            self.rail_wash(s, Rect::new(r.x + 28, y, r.width - 28, 30), 6, OVER, wash);
            let face = Rect::new(r.x + 32, y + 3, 24, 24);
            let marks = self.occupant_marks(i, n);
            if marks.speaking {
                s.border(Rect::new(face.x - 3, face.y - 3, 30, 30), 15, 2, BRAND);
            }
            view::avatar(self, s, face.x, face.y, 24, &m.user_id, None);
            if m.muted {
                s.fill(face, self.role_tint(1, 89));
            }
            let mut end = row_end - 8 - if here && !me { 56 } else { 0 };
            if m.muted {
                end -= 13;
                icon(s, "micSlash", end, y + 8, 13, RED);
                end -= 6;
            }
            if marks.live {
                let label = web!("share.live").to_uppercase();
                let w = heavy_width(&label, 11) + 10;
                end -= w as i32;
                s.rounded(
                    Rect::new(end, y + 7, w, 16),
                    4,
                    self.appearance.tones.live_line,
                );
                draw_heavy(s, end + 5, y + 7, &label, 11, CANVAS);
                end -= 6;
            }
            if marks.camera {
                end -= 13;
                icon(s, "camera", end, y + 8, 13, DIM);
                end -= 6;
            }
            let ink = if m.muted {
                self.rail_tone(DIM)
            } else {
                self.rail_lit(BODY, INK, if me { 255 } else { lit })
            };
            view::label(
                s,
                r.x + 64,
                y + centred(13, 30),
                end,
                &m.display_name,
                13,
                ink,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::voice::{Member, Roster, Update, fixture};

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
