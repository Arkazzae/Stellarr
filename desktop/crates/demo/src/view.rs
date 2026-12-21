use super::*;
use Control::*;
use stellarr_ui::icons::{self, draw as icon};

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
        label(s, x1.max(left), y + 11, right, &day, 12, DIM);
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
pub(super) fn label(
    s: &mut Surface,
    x: i32,
    y: i32,
    end: i32,
    value: &str,
    size: u32,
    color: Color,
) {
    s.with_clip(Rect::new(x, y, (end - x).max(0) as u32, size + 8), |s| {
        draw(s, x, y, value, size, color)
    });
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
        let hovered = self.hover_row();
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
                let active = hovered == Some(i);
                let inset = msg.day_inset();
                day_divider(s, msg, v, y, g.padding());
                reading::unread_line(s, msg, v, y, g.padding());
                let row_top = y + inset as i32;
                let h = h.saturating_sub(inset);
                if let Some(wash) = self.flash(i) {
                    s.fill(Rect::new(v.x, row_top, v.width, h), wash)
                } else if self.shell.found == Some(i) {
                    s.fill(Rect::new(v.x, row_top, v.width, h), SOFT)
                } else if active {
                    s.rounded(
                        Rect::new(
                            x - 8,
                            row_top,
                            v.width.saturating_sub(52 + 2 * g.padding() as u32 - 16),
                            h,
                        ),
                        6,
                        OVER,
                    )
                }
                let mut top = row_top + 9;
                if let Some(reply) = &msg.reply {
                    s.fill(Rect::new(left + 20, top + 11, 1, 9), DIM);
                    s.fill(Rect::new(left + 21, top + 9, 2, 2), DIM);
                    s.fill(Rect::new(left + 23, top + 8, 22, 1), DIM);
                    let end = g.end() - 20;
                    let mut start = x;
                    if let Some(q) = msg.wire().and_then(|m| m.reply_to.as_ref()) {
                        let name = format!("@{}", q.author_name);
                        let span = width(&name, 13).min(g.column() / 2) as i32;
                        label(s, x, top, x + span, &name, 13, BODY);
                        start += span + 6;
                    }
                    label(s, start, top, end, &channel_panel::snippet(reply), 13, DIM);
                    top += 22;
                }
                if !msg.grouped {
                    let user_id = msg
                        .remote
                        .as_ref()
                        .map_or_else(|| msg.name(), |m| m.author_id.as_str());
                    avatar(self, s, left, top + 2, 40, user_id, None);
                    let stamp = msg.stamp();
                    let badge = msg.tag().map_or(0, |name| width(name, 12) + 20);
                    let span = g.column().saturating_sub(width(stamp, 12) + 8 + badge);
                    let span = stellarr_ui::text::author_width(msg.name()).min(span);
                    let end = x + span as i32;
                    s.with_clip(Rect::new(x, top, span, 23), |s| {
                        stellarr_ui::text::draw_author(
                            s,
                            x,
                            top,
                            msg.name(),
                            if self.appearance.light() {
                                LILAC
                            } else {
                                identity(user_id).1
                            },
                        )
                    });
                    if let Some(tag) = msg.tag() {
                        s.rounded(Rect::new(end + 6, top + 2, badge - 6, 18), 5, SOFT);
                        draw(s, end + 13, top + 3, tag, 12, LILAC);
                    }
                    draw(s, end + 8 + badge as i32, top + 4, stamp, 12, DIM);
                } else if active {
                    label(
                        s,
                        left,
                        y + 4,
                        x - 2,
                        msg.time.rsplit(' ').next().unwrap_or(""),
                        12,
                        DIM,
                    )
                }
                let style = self.appearance.style;
                let baseline = msg.paint_body(s, x, y + msg.head() as i32 + 2, g.column(), style);
                if msg.edited {
                    draw(s, x, baseline, web!("message.edited"), 12, DIM)
                }
                self.draw_extra(
                    s,
                    i,
                    x,
                    row_top + h as i32 - style.pad as i32 - msg.extra_height(g.column()) as i32,
                );
                if msg.likes > 0 {
                    let r = self.reaction(i);
                    s.rounded(r, 8, if msg.liked { SOFT } else { PANEL });
                    s.border(r, 8, 1, if msg.liked { BRAND } else { LINE });
                    icon(s, "heart", x + 7, r.y + 4, 16, RED);
                    draw(s, x + 29, r.y + 3, &msg.likes.to_string(), 13, INK);
                }
                if let Some(r) = self.more_rect(i) {
                    self.button(s, More(i), r, "dots")
                } else if active {
                    for (c, r) in self.tools(i) {
                        s.fill(r, PANEL);
                        self.button(
                            s,
                            c,
                            r,
                            match c {
                                More(_) => "dots",
                                Like(_) => "heart",
                                Reply(_) => "reply",
                                Copy(_) => "copy",
                                Edit(_) => "edit",
                                _ => "trash",
                            },
                        );
                    }
                }
            }
        });
    }
    fn button(&self, s: &mut Surface, c: Control, r: Rect, name: &str) {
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
        let color = match c {
            Send if !self.room().draft.body.trim().is_empty() => ON_BRAND,
            Delete(_) => RED,
            Like(i) if self.room().messages[i].liked => RED,
            _ => BODY,
        };
        icon(
            s,
            name,
            r.x + (r.width as i32 - 18) / 2,
            r.y + (r.height as i32 - 18) / 2,
            18,
            color,
        )
    }
    fn paint_rail(&self, s: &mut Surface, list: &[(Control, Rect)]) {
        let g = &self.geometry;
        let rail = g.rail;
        let x = rail.x;
        let end = x + rail.width as i32;
        let h = g.h as i32
            - if self.shell.drawer {
                self.voice_inset() as i32
            } else {
                0
            };
        s.fill(Rect::new(0, 0, x as u32, g.h), CANVAS);
        s.fill(Rect::new(x, 0, rail.width, g.h), PANEL);
        s.fill(Rect::new(x - 1, 0, 1, g.h), LINE);
        s.fill(Rect::new(end - 1, 0, 1, g.h), LINE);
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
        label(
            s,
            x + 10,
            13,
            end - if self.create_in_header() {
                84
            } else if self.live.is_some() {
                50
            } else {
                12
            },
            server,
            20,
            INK,
        );
        s.fill(Rect::new(x, 51, rail.width, 1), LINE);
        s.fill(Rect::new(x, h - 78, rail.width, 1), LINE);
        let member = self.shell.members.iter().find(|m| m.id == self.shell.me_id);
        let status = if let Some(m) = member.filter(|_| status == "Połączono") {
            self.member_avatar(s, x + 12, h - 55, 32, m);
            m.custom_status
                .as_deref()
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| roster::state(m))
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
        label(s, x + 50, h - 56, limit, me, 13, INK);
        label(s, x + 50, h - 39, limit, status, 12, DIM);
        let shifted = self.shifted_rail(list);
        let list = shifted
            .as_ref()
            .map_or(list, |preview| preview.rows.as_slice());
        for &(c, r) in list {
            if let Some(preview) = &shifted
                && c == preview.handle
            {
                let rect = preview.rect;
                s.with_clip(rail, |s| {
                    s.rounded(
                        Rect::new(rect.x, rect.y + 4, rect.width, rect.height),
                        6,
                        CANVAS,
                    );
                    s.rounded(rect, 6, OVER);
                });
            }
            match c {
                Server(i) => s.with_clip(self.server_clip(), |s| {
                    let on = i == self.shell.server;
                    if on {
                        s.rounded(Rect::new(0, r.y + 8, 4, 30), 2, BRAND)
                    }
                    s.rounded(
                        Rect::new(r.x, r.y + 3, 46, 46),
                        16,
                        if on { BRAND } else { LINE },
                    );
                    s.rounded(
                        r,
                        16,
                        if on {
                            SOFT
                        } else if self.focus.hovered == Some(c) {
                            OVER
                        } else {
                            PANEL
                        },
                    );
                    if let Some(path) = self.shell.server_icons.get(&i)
                        && self.draw_server_icon(s, path, r)
                    {
                        return;
                    }
                    let initials = self.shell.servers[i]
                        .split_whitespace()
                        .filter_map(|s| s.chars().next())
                        .take(2)
                        .collect::<String>()
                        .to_uppercase();
                    draw(
                        s,
                        r.x + (46 - width(&initials, 16) as i32) / 2,
                        r.y + 12,
                        &initials,
                        16,
                        INK,
                    );
                }),
                RailSettings(None) => self.button(s, c, r, "plus"),
                RailSettings(Some(i)) => s.with_clip(rail, |s| {
                    if self.focus.hovered == Some(c)
                        || self.focus.hovered == Some(Group(i))
                        || self.focus.focused == Some(c)
                    {
                        if self.focus.hovered == Some(c) {
                            s.rounded(r, 5, OVER);
                        }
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
                            DIM,
                        );
                    }
                }),
                Group(_) | VoiceGroup => s.with_clip(rail, |s| {
                    if let Group(i) = c
                        && self.empty_section(i)
                    {
                        label(
                            s,
                            r.x + 8,
                            r.y + 30,
                            end - 16,
                            web!("section.empty"),
                            12,
                            DIM,
                        );
                    }
                    let (title, folded) = if let Group(i) = c {
                        (self.group(i), self.shell.collapsed.contains(&i))
                    } else {
                        (web!("shell.voiceChannels"), self.shell.voice_folded)
                    };
                    icon(
                        s,
                        if folded { "caretR" } else { "caret" },
                        end - 28,
                        r.y + 5,
                        12,
                        DIM,
                    );
                    label(
                        s,
                        r.x + 8,
                        r.y + 2,
                        end - if self.suggestions.allowed("manageChannels") {
                            66
                        } else {
                            39
                        },
                        &title.to_uppercase(),
                        12,
                        DIM,
                    );
                }),
                ThreadList(i) => s.with_clip(rail, |s| {
                    let open = self.threads.count(i) > 0;
                    icon(
                        s,
                        if open { "caretUp" } else { "thread" },
                        r.x + 7,
                        r.y + 9,
                        14,
                        if self.focus.hovered == Some(c) || open {
                            LILAC
                        } else {
                            DIM
                        },
                    )
                }),
                ThreadRow(i, n) => s.with_clip(rail, |s| self.paint_thread_row(s, r, i, n)),
                Channel(i) => s.with_clip(rail, |s| {
                    let end = end - if self.thread_controls() { 28 } else { 0 };
                    let on = i == self.active;
                    if on || self.focus.hovered == Some(c) {
                        s.rounded(r, 6, if on { ROOM } else { OVER })
                    }
                    let unread = if on {
                        0
                    } else {
                        self.shell.unread.get(i).copied().unwrap_or(0)
                    };
                    let color = if on || unread > 0 { INK } else { BODY };
                    icon(
                        s,
                        "hash",
                        r.x + 10,
                        r.y + 10,
                        12,
                        if on { INK } else { DIM },
                    );
                    label(
                        s,
                        r.x + 32,
                        r.y + 7,
                        end - if unread > 0 { 48 } else { 18 },
                        self.channel(i),
                        13,
                        color,
                    );
                    if unread > 0 {
                        let n = unread.min(99).to_string();
                        s.rounded(Rect::new(end - 40, r.y + 7, 24, 18), 9, BRAND);
                        draw(
                            s,
                            end - 28 - width(&n, 12) as i32 / 2,
                            r.y + 8,
                            &n,
                            12,
                            ON_BRAND,
                        )
                    }
                }),
                Voice(i) => s.with_clip(rail, |s| {
                    let Some(v) = &self.voice else { return };
                    let room = &v.rooms[i];
                    let on = v.current == Some(i);
                    let color = if on { MINT } else { BODY };
                    if on || self.focus.hovered == Some(c) {
                        s.rounded(
                            Rect::new(r.x, r.y, r.width, 32),
                            6,
                            if on { ROOM } else { OVER },
                        );
                    }
                    icon(s, "speaker", r.x + 9, r.y + 9, 14, color);
                    let members = v.members.get(&room.id).filter(|m| !m.is_empty());
                    let right = end - if members.is_some() { 48 } else { 16 };
                    label(s, r.x + 32, r.y + 7, right, &room.name, 13, color);
                    if let Some(members) = members {
                        let count = members.len().to_string();
                        draw(
                            s,
                            end - 24 - width(&count, 12) as i32,
                            r.y + 8,
                            &count,
                            12,
                            DIM,
                        );
                        for (n, m) in members.iter().enumerate() {
                            let y = r.y + 37 + 30 * n as i32;
                            if y + 24 < rail.y || y > rail.y + rail.height as i32 {
                                continue;
                            }
                            avatar(self, s, r.x + 32, y, 24, &m.user_id, None);
                            if m.muted {
                                s.mask(Rect::new(r.x + 32, y, 24, 24), &[89; 24 * 24], PANEL);
                            }
                            let right = end
                                - if on && m.user_id != self.shell.me_id {
                                    64
                                } else {
                                    10
                                };
                            label(
                                s,
                                r.x + 64,
                                y + 3,
                                right - if m.muted { 20 } else { 4 },
                                &m.display_name,
                                13,
                                if m.muted {
                                    DIM
                                } else if m.user_id == self.shell.me_id {
                                    INK
                                } else {
                                    BODY
                                },
                            );
                            if m.muted {
                                icon(s, "micSlash", right - 18, y + 5, 14, RED);
                            }
                        }
                    }
                }),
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
                    if self.focus.hovered == Some(c) || self.focus.focused == Some(c) {
                        s.rounded(r, 6, OVER);
                    }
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
                    draw(s, r.x + 16, r.y + 2, &format!("{level}%"), 12, color)
                }),
                Admin => self.button(s, c, r, "gear"),
                Manage => self.button(s, c, r, "edit"),
                Social | Directory => {
                    let hover = self.focus.hovered == Some(c);
                    s.rounded(Rect::new(r.x, r.y + 3, 46, 46), 16, ROOM);
                    s.rounded(r, 16, if hover { OVER } else { PANEL });
                    icon(
                        s,
                        if c == Social { "thread" } else { "apps" },
                        r.x + 13,
                        r.y + 13,
                        20,
                        BODY,
                    );
                    if c == Social && self.social.unread {
                        s.rounded(Rect::new(r.x + 34, r.y + 3, 10, 10), 5, MINT);
                    }
                }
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
            if self.focus.focused == Some(c) && !self.dragging_rail() {
                s.border(r, 6, 1, LILAC)
            }
        }
        self.paint_rail_drag(s);
    }
    pub fn draw(&self, s: &mut Surface) {
        s.with_palette(self.appearance.colors, |s| {
            self.paint_scene(s);
            self.paint_menu(s);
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
        if self.social.open {
            self.draw_social(s);
            self.paint_voice_overlay(s);
            return;
        }
        let g = &self.geometry;
        let v = g.viewport;
        let end = g.end();
        let compact = v.x == 0;
        let list = self.controls();
        s.clear(ROOM);
        let left = v.x + if compact { 48 } else { 20 };
        let name = if self.no_text() {
            web!("srv.audit.kind.server")
        } else {
            self.channel(self.active)
        };
        let right = list
            .iter()
            .filter(|(c, r)| {
                r.x >= v.x && matches!(c, Older | History | Search | Notifications | Roster)
            })
            .map(|(_, r)| r.x - 6)
            .min()
            .unwrap_or(end - 12);
        icon(
            s,
            if self.no_text() { "server" } else { "hash" },
            left,
            17,
            18,
            DIM,
        );
        label(s, left + 30, 15, right, name, 16, INK);
        let start = left + 42 + width(name, 16) as i32;
        if !compact
            && right - start > 60
            && let Some((topic, _)) = self.shell.channels.get(self.active)
            && !topic.is_empty()
        {
            s.fill(Rect::new(start, 17, 1, 18), LINE);
            label(s, start + 12, 17, right, topic, 13, DIM);
        }
        s.fill(
            Rect::new(v.x, 51, (self.header_end() - v.x) as u32, 1),
            LINE,
        );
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
        if self.voice_inset() > 0 && self.voice_overlay().is_none() {
            self.paint_voice_status(
                s,
                Rect::new(v.x, v.y - 42, v.width, 42),
                end - if self.voice.as_ref().is_some_and(|v| v.source().is_some()) {
                    244
                } else {
                    182
                },
            );
        }
        self.draw_messages(s);
        self.paint_latest(s);
        self.draw_typing(s);
        if !self.panel.reading()
            && let Some(mode) = &self.room().mode
        {
            let y = g.field.y - 42;
            s.rounded(Rect::new(g.field.x, y, g.field.width, 36), 10, PANEL);
            let (text, right) = match mode {
                Mode::Edit(..) => (
                    tr!(
                        "Edytujesz wiadomość",
                        "Editing message",
                        "Nachricht bearbeiten"
                    )
                    .into(),
                    end - 62,
                ),
                Mode::Reply(_, text) => (
                    tr_fmt!(
                        "Odpowiadasz · {text}",
                        "Replying · {text}",
                        "Antwort · {text}"
                    ),
                    end - 62,
                ),
                Mode::Delete(_, text) => (
                    tr_fmt!(
                        "Usunąć wiadomość? {text}",
                        "Delete message? {text}",
                        "Nachricht löschen? {text}"
                    ),
                    end - 128,
                ),
            };
            label(s, g.field.x + 12, y + 9, right, &text, 13, BODY)
        }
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
                y + 4,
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
                    0,
                    tr!(
                        "Brak kanałów tekstowych",
                        "No text channels",
                        "Keine Textkanäle"
                    ),
                    18,
                    INK,
                ),
                (
                    31,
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
        } else if !self.panel.reading() {
            let focused = self.focus.focused == Some(Input);
            s.rounded(g.field, 16, if focused { OVER } else { FIELD });
            s.border(g.field, 16, 1, LINE);
            self.paint_edit(s, Input, g.text, &self.room().draft, &self.composer_hint());
            let can_send = !pending
                && !self.room().draft.body.trim().is_empty()
                && !matches!(self.room().mode, Some(Mode::Delete(..)));
            if self.show_send() {
                s.rounded(
                    Rect::new(
                        g.send.x + (g.send.width as i32 - 34) / 2,
                        g.send.y + (g.send.height as i32 - 34) / 2,
                        34,
                        34,
                    ),
                    17,
                    if can_send { BRAND } else { OVER },
                );
            }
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
                        r.y + 9,
                        label,
                        15,
                        if settings { INK } else { ON_BRAND },
                    );
                }
                Language => self.paint_code_header(s, r),
                Spoiler => self.button(s, c, r, "spoiler"),
                CodeMode => self.button(s, c, r, "code"),
                Gif => {
                    let active = self.gifs.open()
                        || self.focus.hovered == Some(c)
                        || self.focus.focused == Some(c);
                    if active {
                        s.rounded(r, 8, OVER)
                    }
                    draw(
                        s,
                        r.x + (r.width as i32 - 20) / 2,
                        r.y + (r.height as i32 - 14) / 2,
                        "GIF",
                        12,
                        if active { INK } else { DIM },
                    )
                }
                Emoji => self.button(s, c, r, "smiley"),
                Mention => self.button(s, c, r, "at"),
                Record => self.button(s, c, r, "mic"),
                Format => self.button(s, c, r, if r.width == 44 { "dots" } else { "textFormat" }),
                Style(k) => self.button(
                    s,
                    c,
                    r,
                    match k {
                        Key::Bold => "bold",
                        Key::Italic => "italic",
                        Key::Strike => "strike",
                        _ => "inlineCode",
                    },
                ),
                Attach => self.button(s, c, r, "plus"),
                Menu => self.button(s, c, r, "list"),
                Mute => self.button(
                    s,
                    c,
                    r,
                    if self.voice.as_ref().is_some_and(|v| v.muted) {
                        "micSlash"
                    } else {
                        "mic"
                    },
                ),
                Deafen => self.button(
                    s,
                    c,
                    r,
                    if self.voice.as_ref().is_some_and(|v| v.deaf) {
                        "headphonesSlash"
                    } else {
                        "headphones"
                    },
                ),
                Media | StopVideo => {
                    let (name, bg) = if c == StopVideo {
                        ("STOP", rgb(160, 44, 55))
                    } else {
                        ("A/V", SOFT)
                    };
                    s.rounded(r, 8, bg);
                    if self.focus.focused == Some(c) || self.focus.hovered == Some(c) {
                        s.border(r, 8, 1, LILAC);
                    }
                    draw(
                        s,
                        r.x + (r.width as i32 - width(name, 14) as i32) / 2,
                        r.y + 8,
                        name,
                        14,
                        INK,
                    );
                }
                Hangup => {
                    s.rounded(r, 10, rgb(142, 47, 51));
                    self.button(s, c, r, "phoneX");
                }
                History => self.button(s, c, r, "channelPanel"),
                Notifications => {
                    self.button(s, c, r, "bell");
                    if self.inbox_unread > 0 {
                        let text = self.inbox_unread.min(99).to_string();
                        let w = width(&text, 11) + 8;
                        let x = r.x + r.width as i32 - w as i32;
                        s.rounded(Rect::new(x, r.y, w, 15), 7, rgb(182, 38, 58));
                        draw(s, x + 4, r.y + 1, &text, 11, WHITE);
                    }
                }
                Search => self.button(s, c, r, "search"),
                Older => {
                    s.rounded(r, 6, OVER);
                    draw(
                        s,
                        r.x + 10,
                        r.y + 7,
                        tr!("Starsze", "Older", "Ältere"),
                        13,
                        BODY,
                    )
                }
                Roster if g.roster.width == 0 => self.button(s, c, r, "users"),
                Prev => self.button(s, c, r, "arrowUp"),
                Next => self.button(s, c, r, "arrowDown"),
                Cancel | Close if r.height == 30 => self.button(s, c, r, "x"),
                Confirm => {
                    s.rounded(r, 6, rgb(142, 47, 51));
                    draw(s, r.x + 16, r.y + 6, web!("common.remove"), 13, WHITE)
                }
                Send => self.button(
                    s,
                    c,
                    r,
                    if matches!(self.room().mode, Some(Mode::Edit(..))) {
                        "tick"
                    } else {
                        "send"
                    },
                ),
                _ => {}
            }
        }
        self.paint_activity_room(s);
        if !compact {
            self.paint_rail(s, &list)
        }
        if self.overlay() || self.shell.drawer {
            s.fill(Rect::new(0, 0, g.w, g.h), Color::rgba(0, 0, 0, 130));
        }
        if self.shell.drawer {
            self.paint_rail(s, &list)
        }
        if g.roster.width > 0 {
            self.paint_roster(s)
        }
        self.paint_channel_panel(s);
        self.paint_suggestions(s);
        self.paint_card(s);
        self.emoji.draw(s, self.picker_area(), &self.images.emoji);
        self.draw_gifs(s);
        self.paint_activity_overlay(s);
        if self.appearance.open {
            self.draw_appearance(s);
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
            label(s, r.x + 36, r.y + 3, right, name, size, accent);
            label(s, r.x + 36, r.y + 21, right, status, 12, color);
        } else if width(name, size) <= space {
            label(s, r.x + 36, r.y + 12, right, name, size, accent);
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
                b.y + 8,
                name,
                14,
                INK,
            );
        }
    }
}
