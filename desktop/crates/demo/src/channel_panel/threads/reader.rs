use super::*;
const STYLES: [(Key, &str); 4] = [
    (Key::Bold, "bold"),
    (Key::Italic, "italic"),
    (Key::Strike, "strike"),
    (Key::Code, "inlineCode"),
];
pub(super) fn body(r: Rect) -> Rect {
    Rect::new(r.x, r.y + 52, r.width, r.height.saturating_sub(142))
}
pub(super) fn column(b: Rect) -> u32 {
    b.width.saturating_sub(84).max(1)
}
pub(super) fn field(r: Rect) -> Rect {
    Rect::new(
        r.x + 58,
        r.y + r.height as i32 - 64,
        r.width.saturating_sub(208),
        44,
    )
}
impl ChatScene {
    pub(crate) fn thread_editor(&self) -> Option<(Rect, Option<&Draft>)> {
        let reader = self.panel.reader.as_ref()?;
        self.panel.focused.then(|| {
            (
                field(self.panel_rect()),
                self.threads.drafts.get(&reader.target),
            )
        })
    }
    pub(crate) fn insert_thread_emoji(&mut self, text: &str) -> bool {
        let Some(t) = &self.panel.reader else {
            return false;
        };
        self.threads
            .drafts
            .entry(t.target.clone())
            .or_default()
            .insert(text);
        true
    }
    pub(in crate::channel_panel) fn thread_event(&mut self, e: &Event, r: Rect) -> bool {
        let row_hit = if matches!(e, Event::Down | Event::Up) {
            self.panel
                .pointer
                .and_then(|(x, y)| self.transcript_hit(body(r), x, y))
        } else {
            None
        };
        let p = &mut self.panel;
        if let Event::Move(x, y) = e {
            p.pointer = Some((*x, *y))
        }
        let inside = p.pointer.is_some_and(|(x, y)| r.contains(x, y));
        let current = p.reader.as_mut().unwrap();
        let key = &current.target;
        let (x, y) = p.pointer.unwrap_or_default();
        let end = r.x + r.width as i32;
        let hit = if !inside {
            None
        } else if y < r.y + 52 {
            if x >= end - 42 {
                Some(Hit::Close)
            } else if x >= end - 84 && self.geometry.w >= 1280 {
                Some(Hit::Expand)
            } else {
                None
            }
        } else if p.error.is_some()
            && self
                .threads
                .drafts
                .get(key)
                .is_some_and(|d| !d.body.is_empty())
            && (r.y + 92..r.y + 132).contains(&y)
        {
            Some(Hit::Discard)
        } else if current.format && y >= field(r).y - 50 && y < field(r).y - 10 {
            STYLES
                .get(((x - r.x).saturating_sub(16).max(0) / 42) as usize)
                .map(|(key, _)| Hit::Style(*key))
        } else if y >= field(r).y - 8 {
            if x >= end - 60 {
                Some(Hit::Send)
            } else if x >= end - 102 {
                Some(Hit::Emoji)
            } else if x >= end - 144 {
                Some(Hit::Format)
            } else if x < r.x + 56 {
                Some(Hit::Extras)
            } else {
                None
            }
        } else {
            None
        };
        match e {
            Event::Leave | Event::Blur => {
                current.down = None;
                p.pointer = None;
                p.pressed = None;
                self.preedit.clear();
                return false;
            }
            Event::Move(..) if inside => {
                self.pointer = None;
                self.focus.hovered = None
            }
            Event::Down if inside => {
                self.focus = Focus::default();
                p.focused = true;
                p.pressed = hit;
                current.selected = None;
                current.down = if hit.is_none() { row_hit } else { None };
                if field(r).contains(x, y) {
                    self.threads
                        .drafts
                        .entry(key.clone())
                        .or_default()
                        .point_draft(field(r), x, y)
                }
            }
            Event::Down => {
                current.down = None;
                p.focused = false;
                self.preedit.clear();
                return false;
            }
            Event::Up if p.pressed.is_some() || current.down.is_some() || inside => {
                if let Some(down) = current.down.take() {
                    if hit.is_none() && row_hit.as_ref() == Some(&down) {
                        self.activate_thread_row(down.0, down.1, body(r))
                    }
                    return true;
                }
                if p.pressed.take() == hit {
                    match hit {
                        Some(Hit::Close) => self.close_channel_panel(),
                        Some(Hit::Expand) => {
                            current.expanded = !current.expanded;
                            self.relayout()
                        }
                        Some(Hit::Discard) if current.confirming => {
                            self.threads.drafts.remove(key);
                            if self.threads.rail == Some(key.0) {
                                self.threads.rows.retain(|row| row.id != key.1);
                            }
                            self.close_channel_panel();
                        }
                        Some(Hit::Discard) => current.confirming = true,
                        Some(Hit::Extras) => {
                            current.format = false;
                            self.thread_menu()
                        }
                        Some(Hit::Format) => current.format = !current.format,
                        Some(Hit::Emoji) => {
                            current.format = false;
                            self.emoji.open();
                            self.action = Some(Action::Social(stellarr_client::social::Op::Emoji))
                        }
                        Some(Hit::Style(k)) => {
                            current.format = false;
                            self.threads.drafts.entry(key.clone()).or_default().key_at(
                                field(r),
                                true,
                                false,
                                k,
                                false,
                            );
                        }
                        Some(Hit::Send) => self.send_thread(),
                        _ => {}
                    }
                }
            }
            Event::Scroll(d) if inside => current.timeline.scroll_by(*d),
            Event::Key(Key::Escape) if current.selected.take().is_some() => {}
            Event::Key(Key::Escape) if current.format => current.format = false,
            Event::Key(Key::Escape) => self.close_channel_panel(),
            Event::Move(..) | Event::Up | Event::Scroll(_) => return false,
            _ if !p.focused => return false,
            Event::Key(_) if !self.preedit.is_empty() => return false,
            Event::Key(Key::Up | Key::Down)
                if !current.rows.is_empty()
                    && (current.selected.is_some()
                        || matches!(e, Event::Key(Key::Up))
                            && self
                                .threads
                                .drafts
                                .get(key)
                                .is_none_or(|d| d.body.is_empty())) =>
            {
                let n = match current.selected {
                    None => current.timeline.visible().end.saturating_sub(1),
                    Some(i) if matches!(e, Event::Key(Key::Up)) => i.saturating_sub(1),
                    Some(i) => i + 1,
                };
                current.selected = (n < current.rows.len()).then_some(n);
                if n < current.rows.len() {
                    let top = current.timeline.row_y(n);
                    let bottom = current.timeline.row_y(n + 1) - body(r).height as i64;
                    current
                        .timeline
                        .scroll_by(if top < 0 { top } else { bottom.max(0).min(top) });
                }
            }
            Event::Key(Key::Enter) if current.selected.is_some() => {
                let n = current.selected.unwrap();
                self.activate_thread_row(n, RowTarget::Menu, body(r))
            }
            Event::Key(Key::PageDown) => current.timeline.scroll_by(body(r).height as i64),
            Event::Key(Key::PageUp) => current.timeline.scroll_by(-(body(r).height as i64)),
            Event::Tab { .. } if self.geometry.w >= 1280 => {
                current.expanded = !current.expanded;
                self.relayout()
            }
            Event::Key(Key::Enter | Key::Submit) => self.send_thread(),
            Event::Preedit(text) => {
                current.selected = None;
                self.preedit.clone_from(text)
            }
            _ => {
                let d = self.threads.drafts.entry(key.clone()).or_default();
                match e {
                    Event::Key(k) | Event::Extend(k) => {
                        if let Some(data) =
                            d.key_at(field(r), true, false, *k, matches!(e, Event::Extend(_)))
                        {
                            self.action = Some(Action::Copy(data))
                        }
                    }
                    Event::Text(text) => {
                        current.selected = None;
                        self.preedit.clear();
                        let value = text
                            .replace("\r\n", "\n")
                            .replace('\r', "\n")
                            .replace('\t', " ");
                        let value: String = value
                            .chars()
                            .filter(|c| !c.is_control() || *c == '\n')
                            .collect();
                        if !value.is_empty() {
                            d.insert(&value)
                        }
                    }
                    _ => {}
                }
            }
        }
        true
    }
    pub(in crate::channel_panel) fn paint_thread(&self, s: &mut Surface, r: Rect, t: &Reader) {
        let x = r.x;
        let end = x + r.width as i32;
        let y = r.y;
        let b = body(r);
        let f = field(r);
        s.with_clip(r, |s| {
            s.fill(r, PANEL);
            s.fill(Rect::new(x, y, 1, r.height), LINE);
            s.fill(Rect::new(x, y + 51, r.width, 1), LINE);
            stellarr_ui::text::draw_author(s, x + 16, y + 15, web!("room.thread"), INK);
            if self.geometry.w >= 1280 {
                icon(
                    s,
                    if t.expanded { "collapse" } else { "expand" },
                    end - 72,
                    y + 17,
                    18,
                    BODY,
                )
            }
            icon(s, "x", end - 30, y + 17, 18, BODY);
            if self.panel.error.is_some()
                && self
                    .threads
                    .drafts
                    .get(&t.target)
                    .is_some_and(|d| !d.body.is_empty())
            {
                s.rounded(
                    Rect::new(x + 16, y + 92, r.width.saturating_sub(32), 40),
                    10,
                    OVER,
                );
                label(
                    s,
                    x + 26,
                    y + 102,
                    end - 20,
                    if t.confirming {
                        tr!(
                            "Potwierdź usunięcie szkicu",
                            "Confirm discard",
                            "Löschen bestätigen"
                        )
                    } else {
                        tr!("Usuń szkic", "Discard draft", "Entwurf löschen")
                    },
                    14,
                    RED,
                )
            }
            if t.rows.is_empty() {
                label(
                    s,
                    x + 16,
                    y + 64,
                    end - 16,
                    self.panel.error.unwrap_or(web!("common.loading")),
                    14,
                    BODY,
                )
            }
            s.with_clip(b, |s| {
                for n in t.timeline.visible() {
                    let row = &t.rows[n];
                    let at = t.at(b, n);
                    view::day_divider(s, row, b, at, 16);
                    let top = at + row.day_inset() as i32 + 10;
                    let id = &row.remote.as_ref().unwrap().author_id;
                    view::avatar(self, s, x + 16, top, 40, id, None);
                    let left = x + 68;
                    let span = stellarr_ui::text::author_width(row.name()).min(column(b) / 2);
                    s.with_clip(Rect::new(left, top, span, 23), |s| {
                        stellarr_ui::text::draw_author(
                            s,
                            left,
                            top,
                            row.name(),
                            if self.appearance.light() {
                                LILAC
                            } else {
                                view::identity(id).1
                            },
                        )
                    });
                    label(
                        s,
                        left + span as i32 + 8,
                        top + 3,
                        end - 44,
                        row.stamp(),
                        12,
                        DIM,
                    );
                    if t.selected == Some(n) {
                        s.border(Rect::new(end - 40, top - 5, 32, 32), 7, 2, LILAC)
                    }
                    icon(s, "dots", end - 33, top + 2, 18, DIM);
                    let baseline =
                        row.paint_body(s, left, top + 23, column(b), self.appearance.style);
                    if row.edited {
                        draw(s, left, baseline, web!("message.edited"), 12, DIM)
                    }
                    self.draw_row_extra(s, row, None, t.extra(b, n));
                }
            });
            if t.format {
                s.rounded(Rect::new(x + 16, f.y - 50, 168, 40), 10, OVER);
                for (n, (_, name)) in STYLES.iter().enumerate() {
                    icon(s, name, x + 28 + 42 * n as i32, f.y - 39, 18, BODY)
                }
            } else if let Some(msg) = &t.error {
                label(s, x + 16, f.y - 27, end - 16, msg, 13, RED)
            }
            s.rounded(
                Rect::new(x + 10, f.y - 9, r.width.saturating_sub(20), 62),
                13,
                FIELD,
            );
            icon(s, "plus", x + 26, f.y + 12, 20, BODY);
            icon(
                s,
                "textFormat",
                end - 132,
                f.y + 12,
                20,
                if t.format { LILAC } else { BODY },
            );
            icon(s, "smiley", end - 90, f.y + 12, 20, BODY);
            let empty = Draft::default();
            let draft = self.threads.drafts.get(&t.target).unwrap_or(&empty);
            self.paint_draft(
                s,
                if draft.body.is_empty() && self.preedit.is_empty() {
                    Rect::new(f.x, f.y + 11, f.width, 22)
                } else {
                    f
                },
                draft,
                if f.width < 150 {
                    tr!("Odpowiedz", "Reply", "Antwort")
                } else {
                    tr!("Napisz w wątku", "Reply in thread", "Im Thread antworten")
                },
                self.panel.focused,
                None,
            );
            let enabled = !draft.body.trim().is_empty()
                && !t.rows.is_empty()
                && self
                    .live
                    .as_ref()
                    .is_some_and(|l| l.pending[self.active].is_none());
            s.rounded(
                Rect::new(end - 57, f.y + 3, 38, 38),
                12,
                if enabled { BRAND } else { LINE },
            );
            icon(
                s,
                "send",
                end - 48,
                f.y + 12,
                20,
                if enabled { ON_BRAND } else { DIM },
            );
        })
    }
    pub(crate) fn paint_thread_row(&self, s: &mut Surface, r: Rect, i: usize, n: usize) {
        let end = r.x + r.width as i32 - 8;
        let Some(card) = self.threads.rows.get(n) else {
            label(
                s,
                r.x + 32,
                r.y + 12,
                end,
                if self.threads.busy {
                    web!("common.loading")
                } else if self.threads.failed {
                    tr!("Ponów", "Retry", "Erneut versuchen")
                } else {
                    tr!("Brak wątków", "No threads", "Keine Threads")
                },
                13,
                DIM,
            );
            return;
        };
        let active = self
            .panel
            .reader
            .as_ref()
            .is_some_and(|t| t.target.0 == i && t.target.1 == card.id);
        if active || self.focus.hovered == Some(ThreadRow(i, n)) {
            s.rounded(r, 7, if active { SOFT } else { OVER })
        }
        icon(
            s,
            "thread",
            r.x + 22,
            r.y + 17,
            14,
            if active { LILAC } else { DIM },
        );
        label(s, r.x + 44, r.y + 4, end, &card.preview, 13, INK);
        label(s, r.x + 44, r.y + 23, end, &card.author, 12, DIM)
    }
}
