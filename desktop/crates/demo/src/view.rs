use super::*;
impl ChatScene {
    pub fn draw_messages(&self, s: &mut Surface) {
        self.paint_region(s, self.geometry.viewport);
    }

    pub fn scroll_and_draw(&mut self, s: &mut Surface, delta: i64) {
        let before = self.room().timeline.offset();
        self.scroll_by(delta);
        let movement = before as i64 - self.room().timeline.offset() as i64;
        let limit = self.geometry.viewport.height as i64;
        if let Some(strip) =
            s.scroll_y(self.geometry.viewport, movement.clamp(-limit, limit) as i32)
        {
            self.paint_region(s, strip);
        }
    }

    fn paint_region(&self, s: &mut Surface, region: Rect) {
        s.with_clip(region, |s| {
            s.fill(self.geometry.viewport, ROOM);
            let visible = self.room().timeline.visible();
            let mut y = self.geometry.viewport.y + self.room().timeline.row_y(visible.start) as i32;
            for row in visible {
                if y >= region.y + region.height as i32 {
                    break;
                }
                let row_height = self.room().timeline.height(row) as i32;
                if y + row_height <= region.y {
                    y += row_height;
                    continue;
                }
                let msg = &self.room().messages[row];
                let (mut name, initials, accent) = PEOPLE[msg.author];
                let initials = if let Some(meta) = &msg.remote {
                    name = &meta.name;
                    &meta.initials
                } else {
                    initials
                };
                avatar(
                    s,
                    self.geometry.viewport.x + self.geometry.padding(),
                    y + 14,
                    initials,
                    accent,
                    40,
                );
                let x = self.geometry.viewport.x + self.geometry.padding() + 54;
                let span = self
                    .geometry
                    .column()
                    .saturating_sub(width(&msg.time, 12) + 14);
                s.with_clip(Rect::new(x, y + 11, span, 22), |s| {
                    draw(s, x, y + 11, name, 16, accent)
                });
                draw(
                    s,
                    x + width(name, 16).min(span) as i32 + 12,
                    y + 14,
                    &msg.time,
                    12,
                    DIM,
                );
                if msg.remote.as_ref().is_some_and(|m| m.edited) {
                    draw(
                        s,
                        x + width(name, 16).min(span) as i32 + width(&msg.time, 12) as i32 + 18,
                        y + 14,
                        "(edytowano)",
                        12,
                        DIM,
                    );
                }
                let mut baseline = y + 35;
                for line in wrap(&msg.body, 15, self.geometry.column()) {
                    draw(s, x, baseline, line, 15, BODY);
                    baseline += 20;
                }
                if let Some(count) = msg.likes {
                    draw(s, x, baseline + 6, "Polubienia", 14, LILAC);
                    draw(s, x + 74, baseline + 6, count, 14, INK);
                }
                y += row_height;
            }
        });
    }
}
fn avatar(s: &mut Surface, x: i32, y: i32, initials: &str, accent: Color, size: u32) {
    let radius = size / 2;
    let rect = Rect::new(x, y, size, size);
    s.rounded(rect, radius, accent);
    let font = if size >= 36 { 14 } else { 12 };
    draw(
        s,
        x + ((size.saturating_sub(width(initials, font))) / 2) as i32,
        y + ((size - font - 4) / 2) as i32,
        initials,
        font,
        PANEL,
    );
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    rgb(f(a.r, b.r), f(a.g, b.g), f(a.b, b.b))
}

impl ChatScene {
    pub fn draw(&self, s: &mut Surface) {
        let g = &self.geometry;
        let x = g.viewport.x;
        let w = s.width() as i32;
        let h = s.height() as i32;
        let wide = x > 0;
        s.clear(ROOM);
        if wide {
            s.fill(Rect::new(0, 0, x as u32, h as u32), PANEL);
            s.fill(Rect::new(x - 1, 0, 1, h as u32), LINE);
            s.rounded(Rect::new(22, 20, 36, 36), 11, BRAND);
            for dy in -12i32..=12 {
                let half = 1 + (12 - dy.abs()).pow(3) / 160;
                s.fill(Rect::new(40 - half, 38 + dy, 2 * half as u32, 1), INK);
            }
            draw(s, 70, 25, "Stellarr", 20, INK);
            draw(s, 24, 98, "KANAŁY", 12, DIM);
            if let Some(l) = &self.live {
                s.with_clip(Rect::new(24, 62, 220, 26), |s| {
                    draw(s, 24, 66, &l.server, 16, INK)
                });
                if l.names.len() > 4 {
                    let page = format!(
                        "{}–{} z {}",
                        l.start + 1,
                        (l.start + 4).min(l.names.len()),
                        l.names.len()
                    );
                    draw(s, 136, 317, &page, 12, DIM);
                }
                s.fill(Rect::new(16, h - 64, 232, 1), LINE);
                s.with_clip(Rect::new(24, h - 52, 220, 36), |s| {
                    draw(s, 24, h - 44, &l.me, 16, INK)
                });
            } else {
                if h >= 640 {
                    draw(s, 24, 336, "UCZESTNICY", 12, DIM);
                    for (id, (name, _, _)) in PEOPLE[..4].iter().enumerate() {
                        let y = 372 + id as i32 * 46;
                        avatar(s, 24, y, PEOPLE[id].1, PEOPLE[id].2, 30);
                        draw(s, 68, y + 5, name, 15, BODY);
                    }
                }
                s.fill(Rect::new(16, h - 92, 232, 1), LINE);
                avatar(s, 24, h - 68, PEOPLE[4].1, PEOPLE[4].2, 38);
                draw(s, 76, h - 69, PEOPLE[4].0, 16, INK);
                draw(s, 76, h - 47, "Twój profil testowy", 12, DIM);
            }
        }
        let left = x + g.padding();
        let top = if wide { 24 } else { 14 };
        let controls = self.controls();
        if let Some(l) = &self.live {
            let available = (w - left - 190).max(0) as u32;
            s.with_clip(Rect::new(left, 10, available, 34), |s| {
                draw(s, left, 14, "#", 20, LILAC);
                draw(s, left + 24, 14, &l.names[self.active], 20, INK);
            });
            for (i, label) in ["<", ">", "Starsze", "Wyloguj"].iter().enumerate() {
                let (id, r) = controls.0[6 + i];
                if r.width == 0 {
                    continue;
                }
                s.rounded(
                    r,
                    8,
                    if self.focus.hovered == Some(id) {
                        BRAND
                    } else {
                        FIELD
                    },
                );
                if self.focus.focused == Some(id) {
                    s.border(r, 8, 1, LILAC);
                }
                draw(
                    s,
                    r.x + (r.width - width(label, 14)) as i32 / 2,
                    r.y + 6,
                    label,
                    14,
                    INK,
                );
            }
            if !wide {
                s.with_clip(
                    Rect::new(130, 98, g.viewport.width.saturating_sub(140), 22),
                    |s| draw(s, 130, 101, &format!("{} · {}", l.server, l.me), 14, BODY),
                );
            }
            let y = g.viewport.y - 24;
            let status = if l.pending[self.active].is_some() {
                "Wysyłanie…"
            } else {
                &l.status
            };

            let start = left + width(status, 12) as i32 + 12;
            let alert = rgb(255, 176, 154);
            if start + width(&l.notice, 12) as i32 > w - 8 {
                for (i, line) in wrap(&l.notice, 12, g.viewport.width.saturating_sub(28))
                    .take(2)
                    .enumerate()
                {
                    draw(s, left, y - 14 + 16 * i as i32, line, 12, alert);
                }
            } else {
                draw(s, left, y, status, 12, MINT);
                draw(s, start, y, &l.notice, 12, alert);
            }
        } else {
            draw(s, left, top, "#", 20, LILAC);
            draw(s, left + 24, top, CHANNELS[self.active], 20, INK);
            if g.viewport.width >= 690 {
                s.fill(Rect::new(x + 219, top + 2, 1, 22), LINE);
                draw(
                    s,
                    x + 239,
                    top + 4,
                    [
                        "Sprawy klubowe i spotkania",
                        "Trasy, zbiórki i zdjęcia z wypraw",
                        "Kadry, technika i inspiracje",
                        "Wymiana i sprzedaż",
                    ][self.active],
                    14,
                    DIM,
                );
            }
            draw(s, w - 112, top + 5, "Demo · Esc: wróć", 12, MINT);
        }
        s.fill(Rect::new(x, g.viewport.y - 1, g.viewport.width, 1), LINE);
        for (slot, &(_, r)) in controls.0[..4].iter().enumerate() {
            if r.width == 0 {
                continue;
            }
            let i = slot + self.live.as_ref().map_or(0, |l| l.start);
            let channel = self
                .live
                .as_ref()
                .map_or_else(|| CHANNELS[i], |l| l.names[i].as_str());
            let id = Some(Control::Channel(i));
            let active = i == self.active;
            let bg = if active {
                rgb(51, 47, 83)
            } else if wide {
                PANEL
            } else {
                ROOM
            };
            let hover = if active { rgb(68, 62, 107) } else { FIELD };
            let pressed = self.focus.pressed == id && self.focus.hovered == id;
            s.rounded(
                r,
                10,
                if pressed {
                    BRAND
                } else {
                    mix(bg, hover, self.fades[slot].value())
                },
            );
            if self.focus.focused == id {
                s.border(r, 10, 1, LILAC)
            }
            let fg = if active || pressed { INK } else { BODY };
            if wide {
                draw(
                    s,
                    r.x + 14,
                    r.y + 10,
                    "#",
                    16,
                    if active { LILAC } else { DIM },
                );
                s.with_clip(r, |s| draw(s, r.x + 40, r.y + 10, channel, 16, fg));
            } else {
                let label = if self.live.is_some() {
                    channel
                } else {
                    ["Ogólny", "Wypady", "Zdjęcia", "Giełda"][i]
                };
                s.with_clip(r, |s| {
                    draw(
                        s,
                        r.x + (r.width as i32 - width(label, 14) as i32).max(6) / 2,
                        r.y + 9,
                        label,
                        14,
                        fg,
                    );
                });
            }
        }
        self.draw_messages(s);
        let draft = &self.room().draft;
        let focused = self.focus.focused == Some(Control::Input);
        s.rounded(g.field, 14, FIELD);
        s.border(
            g.field,
            14,
            1,
            if focused {
                LILAC
            } else {
                mix(LINE, BRAND, self.fades[4].value())
            },
        );
        let t = g.text;
        s.with_clip(t, |s| {
            let x = self.origin();
            let y = t.y + 1;
            if draft.body.is_empty() && self.preedit.is_empty() {
                draw(
                    s,
                    t.x + 3,
                    y,
                    if self.live.is_some() {
                        "Napisz wiadomość…"
                    } else {
                        [
                            "Napisz na #ogólny",
                            "Napisz na #nocne-wypady",
                            "Napisz na #fotografia",
                            "Napisz na #giełda-sprzętu",
                        ][self.active]
                    },
                    15,
                    DIM,
                );
            } else {
                let (before, after) = draft.body.split_at(draft.caret);
                draw(s, x, y, before, 15, INK);
                let start = x + width(before, 15) as i32;
                draw(s, start, y, &self.preedit, 15, LILAC);
                s.fill(Rect::new(start, y + 19, width(&self.preedit, 15), 1), LILAC);
                draw(s, x + self.caret(), y, after, 15, INK);
            }
            if focused {
                s.fill(Rect::new(x + self.caret(), t.y, 2, 22), LILAC)
            }
        });
        let send = g.send;
        let enabled = !draft.body.trim().is_empty()
            && self
                .live
                .as_ref()
                .is_none_or(|l| l.pending[self.active].is_none());
        let color = if !enabled {
            LINE
        } else if self.focus.pressed == Some(Control::Send) {
            LILAC
        } else {
            mix(BRAND, rgb(137, 125, 236), self.fades[5].value())
        };
        s.rounded(send, 11, color);
        if self.focus.focused == Some(Control::Send) {
            s.border(send, 11, 2, LILAC)
        }
        let arrow = if enabled { INK } else { DIM };
        s.fill(Rect::new(send.x + 17, send.y + 12, 2, 14), arrow);
        for i in 0..7 {
            for sign in [-1, 1] {
                s.fill(
                    Rect::new(send.x + 17 + sign * i, send.y + 10 + i, 2, 3),
                    arrow,
                );
            }
        }
    }
}
