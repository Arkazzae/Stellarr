use super::*;
use Control::*;
use stellarr_ui::icons::{self, draw as icon};
use stellarr_ui::text::{Face, LineBox, centred};

// identity.ts uses twelve hue stops from 277°, with OKLCH (0.58, 0.17)
// for faces and (0.79, 0.14) for names. Store the converted sRGB pairs.
pub(super) fn identity(id: &str) -> (Color, Color) {
    const COLORS: [(Color, Color); 12] = [
        (rgb(100, 107, 220), rgb(164, 177, 255)),
        (rgb(149, 89, 199), rgb(210, 161, 255)),
        (rgb(182, 74, 158), rgb(243, 150, 219)),
        (rgb(200, 67, 105), rgb(255, 146, 171)),
        (rgb(202, 75, 35), rgb(255, 152, 120)),
        (rgb(186, 95, 0), rgb(246, 167, 76)),
        (rgb(151, 119, 0), rgb(212, 186, 64)),
        (rgb(95, 139, 0), rgb(162, 203, 99)),
        (rgb(0, 150, 79), rgb(97, 213, 150)),
        (rgb(0, 152, 139), rgb(0, 215, 202)),
        (rgb(0, 143, 187), rgb(11, 208, 245)),
        (rgb(0, 126, 216), rgb(105, 194, 255)),
    ];
    let hash = id.encode_utf16().fold(0x811c9dc5u32, |h, c| {
        (h ^ u32::from(c)).wrapping_mul(0x01000193)
    });
    COLORS[hash as usize % 12]
}
pub(super) fn day_divider(s: &mut Surface, msg: &Row, v: Rect, y: i32, pad: i32) {
    let left = v.x + pad;
    let right = v.x + v.width as i32 - pad;
    if msg.remote.as_ref().is_some_and(|m| m.day_start)
        && let Some(day) = msg.time.get(..10).and_then(|iso| {
            stellarr_client::chat_ops::agenda::clock::day_heading(iso, language::current())
        })
    {
        let center = v.x + v.width as i32 / 2;
        let len = width(&day, 12) as i32;
        let x1 = center - len / 2;
        let x2 = x1 + len;

        s.fill(
            Rect::new(left, y + 19, (x1 - left - 12).max(0) as u32, 1),
            LINE,
        );
        s.fill(
            Rect::new(x2 + 12, y + 19, (right - x2 - 12).max(0) as u32, 1),
            LINE,
        );
        label(s, x1.max(left), y + 12, right, &day, 12, DIM);
    }
}
pub(super) fn avatar(
    scene: &ChatScene,
    s: &mut Surface,
    x: i32,
    y: i32,
    size: u32,
    name: &str,
    status: Option<bool>,
) {
    let id = icons::avatar_index(name);
    s.rounded(
        Rect::new(x, y, size, size),
        size / 2,
        if status == Some(false) {
            rgb(75, 76, 85)
        } else {
            identity(name).0
        },
    );
    if !scene.draw_avatar(s, name, Rect::new(x, y, size, size)) {
        icons::avatar(s, id, x, y, size);
    }
    if let Some(online) = status {
        let x = x + size as i32 - 12;
        let y = y + size as i32 - 12;
        s.rounded(Rect::new(x, y, 14, 14), 7, PANEL);
        s.rounded(
            Rect::new(x + 2, y + 2, 10, 10),
            5,
            if online { MINT } else { DIM },
        );
    }
}
/// The web's `.pdot` riding a face of `size` at `x`, `y`: a disc while
/// online, bitten while idle, barred for do not disturb and hollow while
/// offline, in a keyline of `line` just outside the circle's lower right.
pub(super) fn presence_dot(
    s: &mut Surface,
    x: i32,
    y: i32,
    size: u32,
    presence: &str,
    line: Color,
    tones: &appearance::Tones,
) {
    // `--av-dot` and `--av-dot-line` for the avatar scale's steps.
    let (dot, keyline) = match size {
        0..=24 => (8, 2),
        25..=32 => (10, 2),
        33..=40 => (12, 2),
        _ => (16, 3),
    };
    let past = dot as i32 * 3 / 10;
    let (ox, oy) = (
        x + size as i32 + past - dot as i32,
        y + size as i32 + past - dot as i32,
    );
    s.rounded(Rect::new(ox, oy, dot, dot), dot / 2, line);
    let inner = dot - 2 * keyline;
    let (ix, iy) = (ox + keyline as i32, oy + keyline as i32);
    let part = |p: u32| (inner * p + 50) / 100;
    let away = matches!(presence, "offline" | "invisible" | "");
    let color = match presence {
        "idle" => tones.presence_idle,
        "dnd" => tones.presence_dnd,
        _ if away => tones.presence_offline,
        _ => tones.presence_online,
    };
    s.rounded(Rect::new(ix, iy, inner, inner), inner / 2, color);
    match presence {
        "idle" => {
            let (bite, over) = (part(62), part(14) as i32);
            s.rounded(
                Rect::new(ix + (inner - bite) as i32 + over, iy - over, bite, bite),
                bite / 2,
                line,
            )
        }
        "dnd" => s.rounded(
            Rect::new(
                ix + part(17) as i32,
                iy + part(38) as i32,
                inner - 2 * part(17),
                part(24).max(1),
            ),
            1,
            line,
        ),
        _ if away => {
            let k = part(24);
            s.rounded(
                Rect::new(ix + k as i32, iy + k as i32, inner - 2 * k, inner - 2 * k),
                (inner - 2 * k) / 2,
                line,
            )
        }
        _ => {}
    }
}
pub(super) fn label(
    s: &mut Surface,
    x: i32,
    y: impl Into<LineBox>,
    end: i32,
    value: &str,
    size: u32,
    color: Color,
) {
    label_face(s, x, y, end, value, Face::regular(size), color)
}
/// `label` in another face.
pub(super) fn label_face(
    s: &mut Surface,
    x: i32,
    y: impl Into<LineBox>,
    end: i32,
    value: &str,
    face: Face,
    color: Color,
) {
    let space = (end - x).max(0) as u32;
    if face.width(value) <= space {
        face.draw(s, x, y, value, color);
    } else {
        let cut = crate::shell::ellipsize_face(value, face, space);
        face.draw(s, x, y, &cut, color);
    }
}
/// `.msg-head`: the name at 15/600, 550 for `.sys-name`, the `.msg-tag`
/// pill at 11/600 and the time at 12 px with tabular figures.
pub(super) fn name_face(msg: &Row) -> Face {
    let system = msg.remote.as_ref().is_some_and(|m| m.author_id == "system");
    Face::new(15, if system { 550 } else { 600 })
}
fn tag_face() -> Face {
    Face::new(11, 600)
}
fn time_face() -> Face {
    Face::new(12, 400).tabular()
}
/// A `.react-chip` count: 12 px with tabular figures.
pub(super) fn reaction_face() -> Face {
    Face::new(12, 400).tabular()
}
impl ChatScene {
    pub fn draw_messages(&self, s: &mut Surface) {
        s.with_palette(self.appearance.colors, |s| {
            self.paint_region(s, self.geometry.viewport)
        })
    }
    pub fn scroll_and_draw(&mut self, s: &mut Surface, delta: i64) {
        let before = self.room().timeline.offset();
        self.scroll_by(delta);
        if self.appearance.open
            || self.images.wallpaper.is_some()
            || self.gallery_open()
            || self.suggesting()
            || self.pointer.is_some()
            || self.live.is_some()
            || self.overlay()
            || self.shell.drawer
        {
            self.draw(s);
            return;
        }
        let movement = before as i64 - self.room().timeline.offset() as i64;
        let limit = self.geometry.viewport.height as i64;
        if let Some(strip) =
            s.scroll_y(self.geometry.viewport, movement.clamp(-limit, limit) as i32)
        {
            s.with_palette(self.appearance.colors, |s| self.paint_region(s, strip));
        }
    }
    fn paint_region(&self, s: &mut Surface, region: Rect) {
        let g = &self.geometry;
        let v = g.viewport;
        let room = self.room();
        let left = v.x + g.padding();
        let x = left + 52;
        let washed = self.washed_entry();
        let wash = self.wash();
        s.with_clip(region, |s| {
            s.fill(v, ROOM);
            self.wallpaper(s, v);
            for i in room.timeline.visible() {
                let y = self.row_y(i);
                let h = room.timeline.height(i);
                if y >= region.y + region.height as i32 || y + h as i32 <= region.y {
                    continue;
                }
                let msg = &room.messages[i];
                let style = self.appearance.style;
                let lead = msg.block_lead(style) as i32;
                let inset = msg.day_inset(style);
                day_divider(s, msg, v, y + lead, g.padding());
                reading::unread_line(s, msg, v, y + lead, g.padding());
                let row_top = y + inset as i32;
                let h = h.saturating_sub(inset);
                if let Some((_, wash)) = wash.as_ref().filter(|(rows, _)| rows.contains(&i)) {
                    s.fill(Rect::new(v.x, row_top, v.width, h), *wash)
                } else if self.shell.found == Some(i) {
                    s.fill(Rect::new(v.x, row_top, v.width, h), SOFT)
                } else if washed == Some(i) {
                    // `--surface-hover` is the hover colour at 58 %.
                    s.rounded(self.entry_rect(i), 6, self.role_tint(10, 148));
                }
                if !msg.grouped {
                    self.paint_block_head(s, i, y);
                }
                if msg.pinned() {
                    let top = y + msg.head(style) as i32 + 2;
                    stellarr_ui::icons::draw(s, "pin", x, top + 3, 12, LILAC);
                    draw(s, x + 16, top + 1, web!("message.pinned"), 11, LILAC);
                }
                if msg.edit.is_some() {
                    self.paint_inline_edit(s, i);
                } else {
                    let top = y + msg.body_top(style) as i32;
                    let end = msg.paint_body(s, x, top, g.column(), msg.body_type(style));
                    if msg.edited {
                        draw(s, x, end + 1, web!("message.edited"), 11, DIM)
                    }
                }
                self.draw_extra(
                    s,
                    i,
                    x,
                    row_top + h as i32 - style.pad as i32 - msg.extra_height(g.column()) as i32,
                );
                self.paint_reaction_chips(s, i);
                if let Some(r) = self.more_rect(i) {
                    let dots = Rect::new(r.x + 6, r.y + 6, 32, 32);
                    if self.focus.hovered == Some(More(i)) {
                        s.rounded(dots, 16, OVER);
                    }
                    if self.focus.focused == Some(More(i)) {
                        self.rail_focus_ring(s, dots, 16, 0, false);
                    }
                    stellarr_ui::icons::draw(s, "dots", dots.x + 7, dots.y + 7, 18, DIM);
                }
            }
            self.paint_older(s);
            self.paint_entries_over(s);
        });
    }
    /// A block's own lines over its first message: the reply line, the
    /// face, the command a bot answered, the name, its tag and the time.
    fn paint_block_head(&self, s: &mut Surface, i: usize, y: i32) {
        let g = &self.geometry;
        let style = self.appearance.style;
        let msg = &self.room().messages[i];
        let left = g.viewport.x + g.padding();
        let x = left + 52;
        let end = g.end() - g.padding();
        let top = y + msg.head_top(style) as i32;
        if let Some(reply) = &msg.reply {
            // `.reply-elbow`: 26 by 11 px, a 2 px line round a 6 px corner.
            let strong = shell::mix(self.rail_tone(LINE), self.rail_tone(INK), 46);
            let elbow = Rect::new(left + 14, top + 12, 26, 11);
            s.with_clip(elbow, |s| {
                s.border(Rect::new(elbow.x, elbow.y, 52, 30), 6, 2, strong)
            });
            let mut start = x;
            if let Some(q) = msg.wire().and_then(|m| m.reply_to.as_ref()) {
                let name = format!("@{}", q.author_name);
                let face = Face::new(13, 550);
                let span = face.width(&name).min(180) as i32;
                label_face(s, x, top + 3, x + span, &name, face, BODY);
                start += span + 6;
            }
            label(
                s,
                start,
                top + 3,
                end,
                &channel_panel::snippet(reply),
                13,
                DIM,
            );
        }
        let user_id = msg
            .remote
            .as_ref()
            .map_or_else(|| msg.name(), |m| m.author_id.as_str());
        avatar(
            self,
            s,
            left,
            y + msg.face_top(style) as i32,
            40,
            user_id,
            None,
        );
        if let Some(used) = msg.used_command() {
            let at = top
                + if msg.reply.is_some() {
                    REPLY_LINE as i32
                } else {
                    0
                };
            label(s, x, at + 2, end, &used, 13, DIM);
        }
        let top = y + msg.author_top(style) as i32;
        let stamp = msg.stamp();
        let tag = msg.tag();
        // `.msg-tag`: 11 px at 600, faint on the overlay, 6 px inside.
        let badge = tag.map_or(0, |name| tag_face().width(name) + 12);
        let span = g
            .column()
            .saturating_sub(time_face().width(stamp) + 8 + badge + if badge > 0 { 8 } else { 0 });
        let name = name_face(msg);
        let span = name.width(msg.name()).min(span);
        let mut after = x + span as i32;
        // The web keeps the per-person name in the light theme too, where
        // its light tone falls far under 4.5:1 on the light canvas.
        let ink = if self.appearance.light() {
            LILAC
        } else {
            identity(user_id).1
        };
        s.with_clip(Rect::new(x, top, span, 24), |s| {
            name.draw(s, x, top + 2, msg.name(), ink)
        });
        if let Some(tag) = tag {
            let r = Rect::new(after + 8, top + 3, badge, 18);
            s.rounded(r, 5, OVER);
            tag_face().draw(s, r.x + 6, r.y + 1, tag, DIM);
            after = r.x + r.width as i32;
        }
        // `.msg-head` sets its items on one baseline: the time on the name's.
        let line = top + 2 + stellarr_ui::text::baseline(15) - stellarr_ui::text::baseline(12);
        time_face().draw(s, after + 8, line, stamp, DIM);
    }
    pub(super) fn button(&self, s: &mut Surface, c: Control, r: Rect, name: &str) {
        if self.focus.hovered == Some(c) {
            s.rounded(
                r,
                6,
                Color::rgba(255, 255, 255, (25. * self.fade.value()) as u8),
            )
        }
        if self.focus.focused == Some(c) {
            s.border(r, 6, 1, LILAC)
        }
        let color = BODY;
        icon(
            s,
            name,
            r.x + (r.width as i32 - 18) / 2,
            r.y + (r.height as i32 - 18) / 2,
            18,
            color,
        )
    }
    /// `--elev-drawer` under a panel lying over the room.
    pub(super) fn drawer_shadow(&self, s: &mut Surface, r: Rect) {
        s.shadow(r, 0, 8, 24, self.appearance.tones.elev_drawer);
    }
    fn paint_rail(&self, s: &mut Surface, list: &[(Control, Rect)]) {
        let g = &self.geometry;
        let rail = g.rail;
        let x = rail.x;
        let end = x + rail.width as i32;
        let h = g.h as i32;
        // Both columns are one drawer under 768 px: a shadow in place of the
        // line at its edge.
        let drawer = g.w < 768;
        if drawer {
            self.drawer_shadow(s, Rect::new(0, 0, end as u32, g.h));
        }
        s.fill(Rect::new(0, 0, x as u32, g.h), CANVAS);
        s.fill(Rect::new(x, 0, rail.width, g.h), PANEL);
        s.fill(Rect::new(x - 1, 0, 1, g.h), LINE);
        if !drawer {
            s.fill(Rect::new(end - 1, 0, 1, g.h), LINE);
        }
        if self.live.is_none() {
            icon(s, "brand", (x - 32) / 2, 19, 32, INK);
        }
        s.fill(Rect::new((x - 28) / 2, 68, 28, 1), LINE);
        let (server, me, status) = self.live.as_ref().map_or(
            (
                "Klub Nocny",
                PEOPLE[4].0,
                tr!(
                    "Demo · Esc: wróć",
                    "Demo · Esc to return",
                    "Demo · Esc zurück"
                ),
            ),
            |l| (l.server.as_str(), l.me.as_str(), l.status.as_str()),
        );
        label(s, x + 10, 14, self.header_name_end(), server, 20, INK);
        let inside = rail.width - u32::from(!drawer);
        let rule = self.appearance.tones.line_subtle;
        s.fill(Rect::new(x, 51, inside, 1), rule);
        s.fill(Rect::new(x, h - 78, inside, 1), rule);
        let member = self.shell.members.iter().find(|m| m.id == self.shell.me_id);
        let status = if let Some(m) = member.filter(|_| status == "Połączono") {
            self.member_avatar(s, x + 12, h - 55, 32, m);
            m.custom_status
                .as_deref()
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| roster::own_state(m))
        } else {
            avatar(
                self,
                s,
                x + 12,
                h - 55,
                32,
                if self.shell.me_id.is_empty() {
                    me
                } else {
                    &self.shell.me_id
                },
                Some(self.live.is_none() || status.contains("Połączono")),
            );
            language::connection(status)
        };
        let limit = end - if self.live.is_some() { 50 } else { 12 };
        // `.account .who b`: 13 px at 550.
        label_face(s, x + 50, h - 55, limit, me, Face::new(13, 550), INK);
        label(s, x + 50, h - 38, limit, status, 12, DIM);
        let shifted = self.shifted_rail(list);
        let list = shifted
            .as_ref()
            .map_or(list, |preview| preview.rows.as_slice());
        for &(c, r) in list {
            if let Some(preview) = &shifted
                && c == preview.handle
            {
                // `.drag-chosen`: lifted on the overlay with a soft shadow.
                let rect = preview.rect;
                s.with_clip(rail, |s| {
                    s.shadow(rect, 6, 4, 14, Color::rgba(0, 0, 0, 115));
                    s.rounded(rect, 6, OVER);
                });
            }
            match c {
                Server(i) => self.paint_server(s, c, r, i),
                RailSettings(None) | Manage | Invite => self.paint_header_button(s, c, r),
                // `.rail-add`: fades in with its caption's hover.
                RailSettings(Some(i)) => s.with_clip(rail, |s| {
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
                    icon(
                        s,
                        if self.section_heading(i) {
                            "gear"
                        } else {
                            "plus"
                        },
                        r.x + 4,
                        r.y + 4,
                        14,
                        crate::shell::fade(self.rail_lit(DIM, INK, hover), shown),
                    );
                }),
                Group(_) | VoiceGroup => s.with_clip(rail, |s| self.paint_caption(s, c, r)),
                ThreadList(i) => s.with_clip(rail, |s| self.paint_thread_toggle(s, c, r, i)),
                ThreadRow(i, n) => s.with_clip(rail, |s| self.paint_thread_row(s, r, i, n)),
                Channel(i) => s.with_clip(rail, |s| self.paint_channel(s, c, r, i)),
                Voice(i) => s.with_clip(rail, |s| self.paint_voice(s, c, r, i)),
                ChannelCog(_) | VoiceCog(_) => s.with_clip(rail, |s| self.paint_cog(s, c, r)),
                RailMenu(_) => {}
                Occupant(..) => {}
                Level(n) => s.with_clip(rail, |s| {
                    let Some(v) = &self.voice else { return };
                    let Some(member) = v
                        .current
                        .and_then(|i| v.members.get(&v.rooms[i].id))
                        .and_then(|members| members.get(n))
                    else {
                        return;
                    };
                    let level = v.level(&member.user_id);
                    let color = if level == 0 {
                        RED
                    } else if level == 100 {
                        BODY
                    } else {
                        LILAC
                    };
                    self.rail_wash(s, r, 6, OVER, self.rail_hover(c));
                    icon(
                        s,
                        if level == 0 {
                            "volumeCross"
                        } else {
                            "volumeLow"
                        },
                        r.x + 1,
                        r.y + 4,
                        12,
                        color,
                    );
                    let y = r.y + centred(12, r.height);
                    draw(s, r.x + 16, y, &format!("{level}%"), 12, color)
                }),
                Admin => {
                    let hover = self.rail_hover(c);
                    self.rail_wash(s, r, 6, OVER, hover);
                    let at = (r.width as i32 - 18) / 2;
                    icon(
                        s,
                        "gear",
                        r.x + at,
                        r.y + at,
                        18,
                        self.rail_lit(BODY, INK, hover),
                    );
                }
                Social | Directory | Launch(_) => self.paint_column_tile(s, c, r),
                AccountMenu => {
                    if self.focus.hovered == Some(c) {
                        s.border(r, 8, 1, LINE);
                    }
                }
                _ => continue,
            }
            if let Some(preview) = &shifted
                && preview.keyboard
                && preview.handle == c
            {
                let mut focus = r;
                if matches!(c, Channel(_)) {
                    focus.width = focus.width.saturating_sub(30);
                }
                focus.height = focus.height.min(32);
                s.with_clip(rail, |s| s.border(focus, 6, 2, LILAC));
            }
            self.rail_focus(s, c, r);
        }
        self.paint_rail_activity(s);
        self.paint_dock(s);
        self.paint_column_tip(s, list);
        self.paint_rail_drag(s);
        self.paint_channel_menu(s);
    }
    pub fn draw(&self, s: &mut Surface) {
        s.with_palette(self.appearance.colors, |s| {
            self.paint_scene(s);
            self.paint_drop_overlay(s);
            self.paint_menu(s);
            self.paint_consent(s);
            self.draw_incoming(s)
        })
    }
    fn paint_scene(&self, s: &mut Surface) {
        // Reserve the transient sprite atlas for live video. A gallery or
        // attachment behind the call must not displace a visible participant.
        if self.stage_panel() {
            s.clear(CANVAS);
            self.paint_media(s);
            self.paint_activity_overlay(s);
            return;
        }
        if self.paint_gallery(s) {
            self.paint_voice_overlay(s);
            return;
        }
        if self.paint_clip_viewer(s) {
            self.paint_voice_overlay(s);
            return;
        }
        if self.social.open {
            self.draw_social(s);
            // The dock in the messages rail opens its panel and the
            // soundboard as the server rail's does.
            if !self.shell.media_open {
                self.paint_pop(s);
            }
            if self.conversation_list_open() || self.dock_board_open() {
                self.draw_tools(s);
            }
            self.paint_dm_menu(s);
            self.paint_voice_overlay(s);
            self.paint_card(s);
            return;
        }
        let g = &self.geometry;
        let v = g.viewport;
        let end = g.end();
        let compact = v.x == 0;
        let list = self.controls();
        s.clear(ROOM);
        self.paint_header(s, &list);
        if self.shell.search {
            s.fill(Rect::new(v.x, 52, v.width, 42), PANEL);
            self.paint_edit(
                s,
                Query,
                g.query,
                &self.shell.query,
                tr!(
                    "Szukaj w historii kanału",
                    "Search channel history",
                    "Kanal durchsuchen"
                ),
            );
            if self.shell.found.is_none() && !self.shell.query.body.is_empty() {
                icon(s, "warning", end - 125, 62, 18, RED)
            }
        }
        self.draw_messages(s);
        self.paint_latest(s, list.iter().find(|(c, _)| *c == Latest).map(|&(_, r)| r));
        self.draw_typing(s);
        let pending = self
            .live
            .as_ref()
            .is_some_and(|l| l.pending[self.active].is_some());
        if let Some(l) = &self.live
            && (!l.notice.is_empty() || pending || compact && l.status != "Połączono")
        {
            let text = if pending {
                tr!("Wysyłanie…", "Sending…", "Sende…")
            } else if l.notice.is_empty() {
                language::connection(&l.status)
            } else {
                &l.notice
            };
            let y = g.viewport.y + 2;
            s.rounded(Rect::new(g.field.x, y, g.field.width, 26), 8, PANEL);
            label(
                s,
                g.field.x + 10,
                y + centred(12, 26),
                end - 22,
                text,
                12,
                if l.notice.is_empty() { DIM } else { RED },
            );
        }
        if self.no_text() {
            let y = self.welcome_y();
            let center = v.x + v.width as i32 / 2;
            for (dy, label, size, c) in [
                (
                    1,
                    tr!(
                        "Brak kanałów tekstowych",
                        "No text channels",
                        "Keine Textkanäle"
                    ),
                    18,
                    INK,
                ),
                (
                    32,
                    tr!(
                        "Nie masz tu dostępu do czatu.",
                        "You cannot chat here.",
                        "Du hast hier keinen Chat-Zugriff."
                    ),
                    14,
                    BODY,
                ),
            ] {
                draw(
                    s,
                    center - width(label, size) as i32 / 2,
                    y + dy,
                    label,
                    size,
                    c,
                );
            }
        } else {
            self.paint_composer(s, &list);
        }
        for &(c, r) in &list {
            match c {
                Welcome(settings) => {
                    let label = if settings {
                        web!("srv.audit.kind.server")
                    } else {
                        web!("friends.title")
                    };
                    s.rounded(r, 10, if settings { FIELD } else { BRAND });
                    if self.focus.hovered == Some(c) || self.focus.focused == Some(c) {
                        s.border(r, 10, 2, LILAC);
                    }
                    draw(
                        s,
                        r.x + (r.width as i32 - width(label, 15) as i32) / 2,
                        r.y + centred(15, r.height),
                        label,
                        15,
                        if settings { INK } else { ON_BRAND },
                    );
                }
                Prev => self.button(s, c, r, "arrowUp"),
                Next => self.button(s, c, r, "arrowDown"),
                Close if r.height == 30 => self.button(s, c, r, "x"),
                _ => {}
            }
        }
        self.paint_activity_room(s);
        // The room's own panel, so the drawers and their dimmer go over it.
        self.paint_channel_panel(s);
        if !compact {
            self.paint_rail(s, &list)
        }
        if self.overlay() || self.shell.drawer {
            s.fill(Rect::new(0, 0, g.w, g.h), self.appearance.tones.scrim);
        }
        if self.shell.drawer {
            self.paint_rail(s, &list)
        }
        if g.roster.width > 0 {
            self.paint_roster(s)
        }
        self.paint_suggestions(s);
        self.paint_card(s);
        // The settings draw the grid themselves when the bio opened it.
        if !self.appearance.open {
            self.emoji.draw(s, self.picker_area(), &self.images.emoji);
        }
        self.paint_entry_layers(s);
        self.draw_gifs(s);
        self.paint_channel_timing(s);
        self.paint_activity_overlay(s);
        self.draw_server_sheet(s);
        if !self.shell.media_open {
            self.paint_pop(s);
        }
        if self.appearance.open {
            self.draw_appearance(s);
            self.paint_security_step(s);
        }
        self.draw_tools(s);
        self.paint_voice_overlay(s);
    }
}

impl ChatScene {
    fn paint_voice_status(&self, s: &mut Surface, r: Rect, right: i32) {
        let Some(v) = &self.voice else { return };
        let Some(i) = v.current else { return };
        let status = if !v.connected {
            tr!("Łączenie…", "Connecting…", "Verbinde…")
        } else if v.deaf {
            tr!("Dźwięk wyłączony", "Deafened", "Ton aus")
        } else if v.muted {
            web!("shell.micOff")
        } else {
            tr!("Mikrofon włączony", "Mic on", "Mikrofon an")
        };
        let color = if v.muted { BODY } else { MINT };
        s.fill(r, PANEL);
        icon(
            s,
            if v.muted { "micSlash" } else { "mic" },
            r.x + 12,
            r.y + 12,
            18,
            color,
        );
        let (name, accent) = match v.source() {
            Some(stellarr_client::voice::Source::Camera) => {
                (web!("voiceBar.cameraDrawerTitle"), RED)
            }
            Some(stellarr_client::voice::Source::Screen) if v.camera() && v.sharing_audio() => (
                tr!(
                    "Kamera + ekran + audio",
                    "Camera + screen + audio",
                    "Kamera + Bildschirm + Ton"
                ),
                RED,
            ),
            Some(stellarr_client::voice::Source::Screen) if v.camera() => (
                tr!("Kamera + ekran", "Camera + screen", "Kamera + Bildschirm"),
                RED,
            ),
            Some(stellarr_client::voice::Source::Screen) if v.sharing_audio() => (
                tr!("Ekran + audio", "Screen + audio", "Bildschirm + Ton"),
                RED,
            ),
            Some(stellarr_client::voice::Source::Screen) => {
                (tr!("Ekran", "Screen", "Bildschirm"), RED)
            }
            None => (v.rooms[i].name.as_str(), color),
        };
        let space = (right - r.x - 36).max(0) as u32;
        let size = if width(name, 13) > space { 11 } else { 13 };
        if space >= width(status, 12) {
            label(s, r.x + 36, r.y + 4, right, name, size, accent);
            label(s, r.x + 36, r.y + 22, right, status, 12, color);
        } else if width(name, size) <= space {
            label(s, r.x + 36, r.y + 13, right, name, size, accent);
        }
    }
    fn paint_voice_overlay(&self, s: &mut Surface) {
        if self.shell.media_open {
            self.paint_media(s);
            return;
        }
        let Some(r) = self.voice_overlay() else {
            return;
        };
        let right = self
            .voice_safety_buttons(r)
            .map(|(_, b)| b.x)
            .min()
            .unwrap_or_default()
            - 4;
        self.paint_voice_status(s, r, right);
        for (c, b) in self.voice_safety_buttons(r) {
            let (name, bg) = if c == Media {
                ("A/V", SOFT)
            } else if c == StopVideo {
                ("STOP", rgb(160, 44, 55))
            } else if c == Mute {
                (tr!("Wycisz", "Mute", "Stumm"), SOFT)
            } else {
                (tr!("Rozłącz", "Leave", "Ende"), rgb(142, 47, 51))
            };
            s.rounded(b, 9, bg);
            if self.voice_overlay_hit() == Some(c) {
                s.border(b, 9, 1, LILAC);
            }
            draw(
                s,
                b.x + (b.width as i32 - width(name, 14) as i32) / 2,
                b.y + centred(14, b.height),
                name,
                14,
                INK,
            );
        }
    }
}
