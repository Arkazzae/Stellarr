//! Geometry shared by drawing, pointer hit tests and keyboard traversal.
use super::*;
mod details;
use crate::{
    BODY, BRAND, DIM, FIELD, INK, LILAC, LINE, ON_BRAND, PANEL, Rect, Surface, caret_x, draw, wrap,
};
use stellarr_ui::text::{Face, centred, in_input};

enum Style {
    Value,
    Meter,
    Heading,
    /// A field's label.
    Caption,
    /// A group's legend.
    Legend,
    Text,
    Link,
    Input,
    Button,
    Primary,
    Quiet,
    Close,
    Check(bool),
    Radio(bool),
    Frame,
    Divider,
}
struct Item {
    rect: Rect,
    style: Style,
    text: String,
    target: Option<usize>,
    pinned: bool,
}
#[derive(Default)]
struct Sheet {
    frame: Rect,
    body: Rect,
    list: Rect,
    items: Vec<Item>,
    scroll: u32,
    limit: u32,
    first: usize,
    visible: usize,
}

const CHANNEL_BASE: usize = 3;
/// The modal stands outside the settings sheet, so its buttons keep the
/// `Button`'s own 13/600.
fn button_type() -> Face {
    Face::new(13, 600)
}
fn step(t: &Tools, index: usize) -> Option<Step> {
    match t.choices.get(index)?.1 {
        Pick::Import(s) => Some(s),
        _ => None,
    }
}
fn index(t: &Tools, step: Step) -> Option<usize> {
    t.choices
        .iter()
        .rposition(|(_, p)| matches!(p,Pick::Import(s) if *s==step))
}
impl Sheet {
    fn item(&mut self, rect: Rect, style: Style, text: impl Into<String>, target: Option<usize>) {
        self.items.push(Item {
            rect,
            style,
            text: text.into(),
            target,
            pinned: false,
        })
    }
    fn note(&mut self, x: i32, y: i32, w: u32, text: &str) -> i32 {
        let mut top = y;
        for line in wrap(text, 14, w.max(1)) {
            self.item(Rect::new(x, top, w, 21), Style::Text, line, None);
            top += 21;
        }
        top
    }
    fn connect(&mut self, t: &Tools, x: i32, w: u32) -> i32 {
        self.item(
            Rect::new(x, 23, w, 24),
            Style::Heading,
            tr!(
                "Połącz bota Discorda",
                "Connect a Discord bot",
                "Discord-Bot verbinden"
            ),
            None,
        );
        self.item(
            Rect::new(x, 56, w, 36),
            Style::Link,
            "Discord Developer Portal",
            Some(1),
        );
        let y=self.note(x+20,99,w.saturating_sub(20),tr!("Otwórz aplikację bota w portalu Discorda. Skopiuj token z zakładki Bot i wklej go poniżej.","Open the bot application in the Discord portal. Copy the token from the Bot tab and paste it below.","Öffne die Bot-Anwendung im Discord-Portal. Kopiere den Token aus dem Tab Bot und füge ihn unten ein."));
        let y = self.note(
            x + 20,
            y + 6,
            w.saturating_sub(20),
            tr!(
                "Jeśli przenosisz wiadomości, w zakładce Bot włącz Message Content Intent.",
                "To transfer messages, enable Message Content Intent in the Bot tab.",
                "Aktiviere für Nachrichten im Tab Bot den Message Content Intent."
            ),
        );
        let y = self.note(
            x + 20,
            y + 6,
            w.saturating_sub(20),
            tr!(
                "Token otrzyma serwer Stellarr.",
                "Your Stellarr server receives the token.",
                "Dein Stellarr-Server erhält den Token."
            ),
        );
        self.item(
            Rect::new(x, y + 14, w, 20),
            Style::Caption,
            tr!("Token bota", "Bot token", "Bot-Token"),
            None,
        );
        self.item(
            Rect::new(x, y + 40, w, 44),
            Style::Input,
            &t.edit.body,
            Some(0),
        );
        y + 106
    }
    fn channels(&mut self, t: &Tools, a: &Wizard, x: i32, w: u32, viewport: u32) -> i32 {
        let p = a.preview.as_ref().unwrap();
        let wide = viewport >= 701;
        let compact = viewport <= 520;
        let left = if wide { (w - 20) * 165 / 265 } else { w };
        self.item(
            Rect::new(x, 23, w, 24),
            Style::Heading,
            tr!(
                "Wybierz, co przenieść",
                "Choose what to transfer",
                "Importumfang wählen"
            ),
            None,
        );
        self.item(
            Rect::new(x, 63, w, 20),
            Style::Caption,
            tr!("Nazwa serwera", "Server name", "Servername"),
            None,
        );
        self.item(Rect::new(x, 89, w, 44), Style::Input, &a.name.body, Some(0));
        self.item(
            Rect::new(x, 156, left, 20),
            Style::Legend,
            tr!("Kanały", "Channels", "Kanäle"),
            None,
        );
        let mut y = self.note(
            x,
            184,
            left,
            tr!(
                "Możesz wybrać kanały widoczne dla wszystkich członków serwera Discord.",
                "Choose channels visible to all members of the Discord server.",
                "Wähle Kanäle aus, die alle Mitglieder des Discord-Servers sehen können."
            ),
        );
        if p.restricted_channels > 0 {
            let n = p.restricted_channels;
            y = self.note(
                x,
                y + 8,
                left,
                &tr_fmt!(
                    "Kanały pominięte ze względu na ograniczony dostęp: {n}",
                    "Channels skipped due to restricted access: {n}",
                    "Wegen eingeschränktem Zugriff übersprungene Kanäle: {n}"
                ),
            );
        }
        y += 8;
        let horizontal = !compact && left >= 345;
        let bw = if horizontal { 158 } else { left };
        let sw = if horizontal { left - bw - 8 } else { left };
        self.item(
            Rect::new(x, y, sw, 44),
            Style::Input,
            &a.search.body,
            Some(1),
        );
        let all = a.channel_count > 0
            && t.choices[CHANNEL_BASE..CHANNEL_BASE + a.channel_count]
                .iter()
                .all(|(_, pick)| match pick {
                    Pick::Import(Toggle(i)) => a.selected.contains(&p.channels[*i].id),
                    _ => true,
                });
        let toggle = match (a.filter.is_empty(), all) {
            (true, false) => tr!("Zaznacz wszystkie", "Select all", "Alle auswählen"),
            (true, true) => tr!("Odznacz wszystkie", "Clear all", "Alle abwählen"),
            (false, false) => tr!("Zaznacz widoczne", "Select visible", "Sichtbare auswählen"),
            (false, true) => tr!("Odznacz widoczne", "Clear visible", "Sichtbare abwählen"),
        };
        let (bx, by) = if horizontal {
            (x + sw as i32 + 8, y + 4)
        } else {
            (x, y + 52)
        };
        self.item(Rect::new(bx, by, bw, 36), Style::Button, toggle, Some(2));
        y += if horizontal { 52 } else { 96 };
        let cap = if compact { 4 } else { 6 };
        self.visible = cap.min(a.channel_count);
        self.first = a.list_start.min(a.channel_count - self.visible);
        let h = (self.visible.max(1) * 37 + 10) as u32;
        self.list = Rect::new(x, y, left, h);
        self.item(self.list, Style::Frame, "", None);
        if self.visible == 0 {
            self.item(
                Rect::new(x + 12, y + 10, left.saturating_sub(24), 24),
                Style::Text,
                tr!("Brak kanałów", "No channels", "Keine Kanäle"),
                None,
            )
        }
        for j in 0..self.visible {
            let i = CHANNEL_BASE + self.first + j;
            let (text, _) = &t.choices[i];
            let s = step(t, i).unwrap();
            let (style, caption) = match s {
                Section(_) => (Style::Link, text.clone()),
                Toggle(k) => {
                    let c = &p.channels[k];

                    (Style::Check(a.selected.contains(&c.id)), text.clone())
                }
                _ => unreachable!(),
            };
            self.item(
                Rect::new(x + 10, y + 5 + (j * 37) as i32, left.saturating_sub(20), 36),
                style,
                caption,
                Some(i),
            );
        }
        y += h as i32 + 8;
        let n = a.selected.len();
        let bottom = self.note(
            x,
            y,
            left,
            &tr_fmt!(
                "Wybrane kanały ({n})",
                "Selected channels ({n})",
                "Ausgewählte Kanäle ({n})"
            ),
        );
        let (right, top, area) = if wide {
            (x + left as i32 + 40, 156, w - left - 40)
        } else {
            (x, bottom + 24, w)
        };
        self.item(
            Rect::new(right, top, area, 20),
            Style::Legend,
            tr!(
                "Historia wiadomości",
                "Message history",
                "Nachrichtenverlauf"
            ),
            None,
        );
        let mut y = top + 28;
        if a.history.is_none() {
            y = self.note(
                right,
                y,
                area,
                tr!(
                    "Wybierz zakres historii, żeby przejść dalej.",
                    "Choose a history range to continue.",
                    "Wähle einen Zeitraum, um fortzufahren."
                ),
            ) + 6
        }
        for (action, checked, text) in [
            (
                Structure,
                matches!(a.history, Some(Mode::Structure)),
                tr!(
                    "Sama struktura kanałów",
                    "Channel structure only",
                    "Nur Kanalstruktur"
                ),
            ),
            (
                History,
                matches!(a.history, Some(Mode::All)),
                tr!(
                    "Cała dostępna historia",
                    "All available history",
                    "Gesamter Verlauf"
                ),
            ),
            (
                Since,
                matches!(a.history, Some(Mode::Since { .. })),
                tr!(
                    "Historia od wybranej daty",
                    "From a specific date",
                    "Ab bestimmtem Datum"
                ),
            ),
            (
                Threads,
                a.threads,
                tr!("Uwzględnij wątki", "Include threads", "Threads einbeziehen"),
            ),
        ] {
            let slot = index(t, action);
            if action == Threads && slot.is_none() {
                continue;
            }
            self.item(
                Rect::new(right, y, area, 38),
                if action == Threads {
                    Style::Check(checked)
                } else {
                    Style::Radio(checked)
                },
                text,
                slot,
            );
            y += 38;
            if action == Since && checked {
                y = self.note(right + 25, y, area.saturating_sub(25), &a.date)
            }
        }
        if !p.message_content {
            y = self.note(right, y + 4, area, problem("discord-message-content"))
        } else if matches!(a.history, Some(Mode::All | Mode::Since { .. }))
            && let Some(c) = p.channels.iter().find(|c| {
                a.selected.contains(&c.id)
                    && !c.can_copy_history
                    && (c.has_own_messages || a.threads && c.kind == Kind::Text)
            })
        {
            y = self.note(
                right,
                y + 4,
                area,
                &format!("#{} · {}", c.name, problem("discord-history-restricted")),
            );
        }
        self.item(
            Rect::new(right, y + 6, area, 36),
            Style::Link,
            tr!(
                "Odśwież uprawnienia",
                "Refresh permissions",
                "Berechtigungen aktualisieren"
            ),
            index(t, Refresh),
        );
        let end = bottom.max(y + 42);
        if wide {
            self.item(
                Rect::new(right - 20, top + 6, 1, (end - top - 6) as u32),
                Style::Divider,
                "",
                None,
            )
        }
        end + 23
    }
    fn supports(page: Option<Step>) -> bool {
        matches!(
            page,
            Some(Connect | Channels | Sources | Review | Progress | Resume | Discard)
        )
    }
    fn build(scene: &ChatScene) -> Option<Self> {
        let t = &scene.tools;
        let a = t.import.as_ref()?;
        if !Self::supports(a.page) {
            return None;
        }
        let page = a.page?;
        let last = t.choices.len() - 1;
        let (primary_slot, back_slot) = match page {
            Review | Discard => (last - 1, Some(0)),
            Progress => {
                let action = [Resume, Open, Poll, Connect]
                    .iter()
                    .find_map(|s| index(t, *s))?;
                (action, None)
            }
            _ => (last - 1, Some(last - 2)),
        };
        let mut s = Self::default();
        let g = &scene.geometry;
        let compact = g.w <= 520;
        let pad = if compact { 17 } else { 25 };
        let inset = scene.voice_inset();
        let available = g.h.saturating_sub(inset);
        let max = available.saturating_sub(if compact { 24 } else { 48 });
        let w = if compact {
            g.w
        } else {
            g.w.saturating_sub(48).min(720)
        };
        let x = ((g.w - w) / 2) as i32;
        let inner = w.saturating_sub(2 * pad);
        let left = x + pad as i32;
        let natural = match page {
            Connect => s.connect(t, left, inner),
            Channels => s.channels(t, a, left, inner, g.w),
            _ => s.details(t, a, left, inner, primary_slot),
        };
        let head = if compact { 81 } else { 73 };
        let mut foot = 73;
        if !t.error.is_empty() {
            foot += 28
        }
        let h = if compact {
            max
        } else {
            max.min(natural as u32 + head + foot)
        };
        let y = (inset + if compact { 0 } else { (available - h) / 2 }) as i32;
        s.frame = Rect::new(x, y, w, h);
        s.body = Rect::new(x, y + head as i32, w, h.saturating_sub(head + foot));
        s.limit = (natural as u32).saturating_sub(s.body.height);
        s.scroll = a.scroll.min(s.limit);
        let offset = s.body.y - s.scroll as i32;
        s.list.y += offset;
        for e in &mut s.items {
            e.rect.y += offset
        }
        let bottom = (s.body.y + natural).min(y + h as i32 - foot as i32);
        let right = left + inner as i32;
        let first = s.items.len();
        s.item(
            Rect::new(
                left,
                y + (head as i32 - 29) / 2,
                inner.saturating_sub(38),
                29,
            ),
            Style::Heading,
            title(),
            None,
        );
        s.item(
            Rect::new(right - 36, y + (head as i32 - 36) / 2, 36, 36),
            Style::Close,
            "×",
            Some(t.choices.len() - 1),
        );
        s.item(Rect::new(x, s.body.y - 1, w, 1), Style::Divider, "", None);
        s.item(Rect::new(x, bottom, w, 1), Style::Divider, "", None);
        if !t.error.is_empty() {
            s.item(
                Rect::new(left, bottom + 4, inner, 24),
                Style::Text,
                &t.error,
                None,
            )
        }
        let y = bottom + foot as i32 - 54;
        let primary = if t.busy {
            "…"
        } else {
            match page {
                Connect => tr!("Znajdź serwery", "Find servers", "Server finden"),
                Channels => tr!("Dalej", "Next", "Weiter"),
                _ => &t.choices[primary_slot].0,
            }
        };
        let bw = (button_type().width(primary) + 36).min(inner);
        s.item(
            Rect::new(right - bw as i32, y, bw, 36),
            Style::Primary,
            primary,
            Some(primary_slot),
        );
        if let Some(i) = back_slot {
            let back = 90.min(inner.saturating_sub(bw + 8));
            s.item(
                Rect::new(right - bw as i32 - back as i32 - 8, y, back, 36),
                Style::Quiet,
                tr!("Wstecz", "Back", "Zurück"),
                Some(i),
            );
        }
        for e in &mut s.items[first..] {
            e.pinned = true
        }
        Some(s)
    }
    fn hit(&self, pointer: Option<(i32, i32)>) -> Option<usize> {
        let (x, y) = pointer?;
        self.items.iter().find_map(|e| {
            if (e.pinned || self.body.contains(x, y)) && e.rect.contains(x, y) {
                e.target
            } else {
                None
            }
        })
    }
    fn draw(&self, t: &Tools, s: &mut Surface) {
        s.rounded(self.frame, 18, PANEL);
        s.border(self.frame, 18, 1, LINE);
        for item in &self.items {
            if item.pinned {
                item.draw(t, s)
            } else if item.rect.y < self.body.y + self.body.height as i32
                && item.rect.y + item.rect.height as i32 > self.body.y
            {
                s.with_clip(self.body, |s| item.draw(t, s));
            }
        }
        let a = t.import.as_ref().unwrap();
        s.with_clip(self.body, |s| {
            scrollbar(s, self.body, self.scroll, self.limit);
            scrollbar(
                s,
                self.list,
                self.first as u32,
                (a.channel_count - self.visible) as u32,
            );
        })
    }
}
fn scrollbar(s: &mut Surface, r: Rect, offset: u32, limit: u32) {
    if limit == 0 || r.height < 32 {
        return;
    }
    let h = (r.height / 4).max(16);
    let y = r.y + 4 + ((r.height - 8 - h) * offset / limit) as i32;
    s.rounded(Rect::new(r.x + r.width as i32 - 7, y, 3, h), 1, DIM)
}
impl Item {
    fn draw(&self, t: &Tools, s: &mut Surface) {
        use Style::*;
        let r = self.rect;
        let focused = self.target == Some(t.selected);
        let (mut x, mut size, mut color) = (r.x, 14, INK);
        let mut face = None;
        match self.style {
            Value => {}
            Meter => {
                s.rounded(r, 3, BRAND);
                return;
            }
            Divider => {
                s.fill(r, LINE);
                return;
            }
            Frame => {
                s.border(r, 10, 1, LINE);
                return;
            }
            // `.header h2` is 20/650, `.body h3` 18/650.
            Heading => {
                size = if self.pinned { 20 } else { 18 };
                face = Some(Face::new(size, 650));
            }
            // A `.field` label is 14/550, a group's legend 14/650.
            Caption | Legend => {
                let weight = if matches!(self.style, Legend) {
                    650
                } else {
                    550
                };
                Face::new(14, weight).draw(s, x, r.y + centred(14, r.height), &self.text, INK);
                return;
            }
            Text => color = BODY,
            Link => {
                color = if focused { LILAC } else { BODY };
                if focused {
                    s.rounded(r, 6, FIELD)
                }
            }
            Input => {
                s.rounded(r, 10, FIELD);
                s.border(r, 10, 1, if focused { LILAC } else { LINE });
                let a = t.import.as_ref().unwrap();
                let field = match self.target.and_then(|i| step(t, i)) {
                    Some(Search) => &a.search,
                    Some(Rename) => &a.name,
                    _ => &t.edit,
                };
                let search = matches!(self.target.and_then(|i| step(t, i)), Some(Search));
                let value = if self.text.is_empty() && search {
                    color = DIM;
                    tr!("Szukaj kanałów", "Search channels", "Kanäle suchen")
                } else {
                    &self.text
                };
                let caret = caret_x(&field.body, 14, field.caret);
                let start = r.x + 14
                    - if focused {
                        caret.saturating_sub(r.width.saturating_sub(30)) as i32
                    } else {
                        0
                    };
                let y = r.y + in_input(14, r.height);
                s.with_clip(
                    Rect::new(r.x + 10, r.y, r.width.saturating_sub(20), r.height),
                    |s| {
                        if focused {
                            let sel = field.selection();
                            if !sel.is_empty() {
                                let a = caret_x(&field.body, 14, sel.start);
                                let b = caret_x(&field.body, 14, sel.end);
                                s.fill(
                                    Rect::new(start + a as i32, y - 1, b.saturating_sub(a), 20),
                                    BRAND,
                                )
                            }
                            s.fill(Rect::new(start + caret as i32, y - 1, 1, 20), LILAC)
                        }
                        draw(s, start, y, value, 14, color)
                    },
                );
                return;
            }
            Radio(on) | Check(on) => {
                if focused {
                    s.rounded(r, 6, FIELD)
                }
                let ball = matches!(self.style, Radio(_));
                let box_rect = Rect::new(r.x, r.y + 10, 16, 16);
                let radius = if ball { 8 } else { 3 };
                if on {
                    s.rounded(box_rect, radius, BRAND);
                    if ball {
                        s.rounded(Rect::new(r.x + 5, r.y + 15, 6, 6), 3, ON_BRAND)
                    } else {
                        draw(s, r.x + 2, r.y + 9, "✓", 13, ON_BRAND)
                    }
                } else {
                    s.border(box_rect, radius, 1, if focused { LILAC } else { DIM })
                }
                x += 25;
                if let Some(Toggle(i)) = self.target.and_then(|i| step(t, i))
                    && let Some(p) = t.import.as_ref().and_then(|a| a.preview.as_ref())
                {
                    let icon = if p.channels[i].kind == Kind::Text {
                        "hash"
                    } else {
                        "speaker"
                    };
                    stellarr_ui::icons::draw(s, icon, x, r.y + 10, 16, BODY);
                    x += 24;
                }
                if self.target.is_none() {
                    color = DIM
                }
            }
            Close | Primary | Quiet | Button => {
                size = if matches!(self.style, Close) { 19 } else { 13 };
                if matches!(self.style, Primary) {
                    s.rounded(r, 18, BRAND);
                    color = ON_BRAND
                } else if matches!(self.style, Button) {
                    s.rounded(r, 18, LINE)
                } else {
                    color = DIM
                }
                if focused {
                    s.border(r, 18, 1, LILAC)
                }
                let look = if matches!(self.style, Close) {
                    Face::regular(size)
                } else {
                    button_type()
                };
                face = Some(look);
                x += (r.width.saturating_sub(look.width(&self.text)) / 2) as i32;
            }
        }
        let y = r.y + centred(size, r.height);
        let face = face.unwrap_or(Face::regular(size));
        s.with_clip(r, |s| face.draw(s, x, y, &self.text, color));
    }
}
impl ChatScene {
    pub(in crate::chat_ops) fn draw_import_sheet(&self, s: &mut Surface) -> bool {
        let layout = Sheet::build(self);
        let open = layout.is_some();
        crate::dialog::show(
            s,
            "import",
            &crate::dialog::CREATE,
            self.appearance.tones.scrim_strong,
            layout.map(|l| (l.frame, l)),
            |s, l| l.draw(&self.tools, s),
        );
        open
    }
    fn focus_sheet(&mut self, layout: &Sheet, i: usize) {
        let t = &mut self.tools;
        t.selected = i;
        let a = t.import.as_mut().unwrap();
        if (CHANNEL_BASE..CHANNEL_BASE + a.channel_count).contains(&i) {
            let n = i - CHANNEL_BASE;
            a.list_start = layout
                .first
                .min(n)
                .max((n + 1).saturating_sub(layout.visible));
        }
        let r = if (CHANNEL_BASE..CHANNEL_BASE + a.channel_count).contains(&i) {
            layout.list
        } else {
            let Some(item) = layout
                .items
                .iter()
                .find(|e| e.target == Some(i) && !e.pinned)
            else {
                return;
            };
            item.rect
        };
        let top = r.y - layout.body.y;
        let bottom = top + r.height as i32 - layout.body.height as i32;
        let delta = if top < 0 { top } else { bottom.max(0) };
        a.scroll = layout.scroll.saturating_add_signed(delta).min(layout.limit)
    }
    pub(super) fn sheet_event(&mut self, e: &Event) -> bool {
        let Some(a) = self.tools.import.as_ref() else {
            return false;
        };
        if !Sheet::supports(a.page) {
            return false;
        }
        if self.masked_event(e) {
            return true;
        }
        if self.tools.busy {
            return true;
        }
        let t = &mut self.tools;
        let current = step(t, t.selected);
        if let Some(Search | Rename) = current {
            let mut a = t.import.take().unwrap();
            let search = current == Some(Search);
            let draft = if search { &mut a.search } else { &mut a.name };
            let edit = match e {
                Event::Text(v) => {
                    draft.insert_limited(&v.replace(['\n', '\r'], " "), 320);
                    true
                }
                Event::Extend(k) => {
                    draft.move_key(*k, true);
                    true
                }
                Event::Key(Key::SelectAll) => {
                    draft.anchor = Some(0);
                    draft.caret = draft.body.len();
                    true
                }
                Event::Key(
                    k @ (Key::Backspace
                    | Key::Delete
                    | Key::Home
                    | Key::End
                    | Key::Left
                    | Key::Right),
                ) => {
                    draft.edit(*k);
                    true
                }
                _ => false,
            };
            if edit {
                t.error.clear();
                if search {
                    a.filter = a.search.body.trim().to_lowercase();
                    a.list_start = 0;
                    a.show_channels(t);
                    t.selected = 1;
                }
            }
            t.import = Some(a);
            if edit {
                return true;
            }
        }
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Blur | Event::Leave => {
                self.pointer = None;
                t.down = None
            }
            Event::Key(Key::Enter | Key::Submit) => {
                let i = if current == Some(TokenField) && index(t, Fetch).is_some() {
                    index(t, Fetch).unwrap()
                } else {
                    t.selected
                };
                self.choose(i)
            }
            Event::Down
            | Event::Up
            | Event::Scroll(_)
            | Event::Tab { .. }
            | Event::Key(Key::Up | Key::Down | Key::PageUp | Key::PageDown) => {
                let layout = Sheet::build(self).unwrap();
                let hit = layout.hit(self.pointer);
                let t = &mut self.tools;
                match e {
                    Event::Down => t.down = hit,
                    Event::Up => {
                        if let Some(i) = t.down.take().filter(|&i| Some(i) == hit) {
                            t.selected = i;
                            self.choose(i);
                        }
                    }
                    Event::Scroll(d) => {
                        t.down = None;
                        let a = t.import.as_mut().unwrap();
                        if self.pointer.is_some_and(|(x, y)| {
                            layout.body.contains(x, y) && layout.list.contains(x, y)
                        }) {
                            let new = layout
                                .first
                                .saturating_add_signed(d.signum() as isize)
                                .min(a.channel_count - layout.visible);
                            if new != layout.first {
                                a.list_start = new;
                                return true;
                            }
                        }
                        a.scroll = layout
                            .scroll
                            .saturating_add_signed((*d).clamp(-240, 240) as i32)
                            .min(layout.limit);
                    }
                    Event::Key(Key::PageDown | Key::PageUp) => {
                        let a = t.import.as_mut().unwrap();
                        let sign = if matches!(e, Event::Key(Key::PageUp)) {
                            -1
                        } else {
                            1
                        };
                        a.scroll = layout
                            .scroll
                            .saturating_add_signed(sign * (layout.body.height as i32 - 30).max(1))
                            .min(layout.limit)
                    }
                    _ => {
                        let len = t.choices.len();
                        let reverse =
                            matches!(e, Event::Tab { reverse: true } | Event::Key(Key::Up));
                        let i = if reverse {
                            (t.selected + len - 1) % len
                        } else {
                            (t.selected + 1) % len
                        };
                        self.focus_sheet(&layout, i)
                    }
                }
            }
            _ => {}
        }
        true
    }
}

#[test]
fn compact_and_wide_hit_targets_follow_nested_scrolling() {
    fn click(c: &mut ChatScene, action: Step) {
        let sheet = Sheet::build(c).unwrap();
        let i = index(&c.tools, action).unwrap();
        let r = sheet
            .items
            .iter()
            .find(|e| e.target == Some(i))
            .unwrap()
            .rect;
        let x = r.x + r.width as i32 / 2;
        let y = r.y + r.height as i32 / 2;
        assert_eq!(sheet.hit(Some((x, y))), Some(i));
        for e in [Event::Move(x, y), Event::Down, Event::Up] {
            c.event(e, 0);
        }
    }
    for locale in crate::language::Locale::ALL {
        crate::language::sign_in(locale);
        for (width, height) in [(320, 700), (680, 680), (1280, 800)] {
            let mut c = tests::scene(width, height);
            tests::connect(&mut c, 500);
            click(&mut c, Rename);
            c.event(Event::Key(Key::SelectAll), 0);
            c.event(Event::Text("Night".into()), 0);
            click(&mut c, Toggle(0));
            c.event(Event::Scroll(38), 0);
            assert_eq!(c.tools.import.as_ref().unwrap().list_start, 1);
            click(&mut c, Toggle(1));
            c.event(Event::Key(Key::PageDown), 0);
            click(&mut c, Structure);
            click(&mut c, Review);
            let plan = c.tools.import.as_ref().unwrap().options().unwrap();
            assert_eq!(plan.name, "Night");
            assert_eq!(plan.channel_ids, ["10", "11"]);
            assert!(c.take_action().is_none());
        }
    }
}
