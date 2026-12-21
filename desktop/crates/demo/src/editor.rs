use super::*;
use std::ops::Range;
use stellarr_ui::text::{bidi, mono};
use unicode_segmentation::UnicodeSegmentation;

impl Draft {
    pub(super) fn selection(&self) -> Range<usize> {
        let a = self.anchor.unwrap_or(self.caret);
        a.min(self.caret)..a.max(self.caret)
    }
    pub(super) fn insert(&mut self, text: &str) {
        self.insert_limited(text, 32768)
    }
    pub(super) fn insert_limited(&mut self, text: &str, limit: usize) {
        let range = self.selection();
        if self.body.len() - range.len() + text.len() > limit.max(self.body.len()) {
            return;
        }
        self.caret = range.start + text.len();
        self.body.replace_range(range, text);
        self.anchor = None;
    }
    pub(super) fn edit(&mut self, key: Key) {
        self.move_key(key, false);
    }
    pub(super) fn move_key(&mut self, key: Key, extend: bool) {
        let sel = self.selection();
        let left = self.body[..self.caret]
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(i, _)| i);
        let right = self.caret
            + self.body[self.caret..]
                .graphemes(true)
                .next()
                .map_or(0, str::len);
        match key {
            Key::Backspace | Key::Delete => {
                if sel.is_empty() {
                    self.anchor = Some(if key == Key::Backspace { left } else { right });
                }
                self.insert("");
            }
            Key::Left | Key::Right | Key::Home | Key::End => {
                let pos = match key {
                    Key::Left if !extend && !sel.is_empty() => sel.start,
                    Key::Right if !extend && !sel.is_empty() => sel.end,
                    Key::Left => left,
                    Key::Right => right,
                    Key::Home => 0,
                    _ => self.body.len(),
                };
                self.jump(pos, extend);
            }
            _ => {}
        }
    }
    fn jump(&mut self, pos: usize, extend: bool) {
        self.anchor = extend.then_some(self.anchor.unwrap_or(self.caret));
        self.caret = pos;
    }
    pub(super) fn point_single(&mut self, r: Rect, x: i32) {
        let l = self.layout(r, false, false);
        self.jump(
            l.caret(&self.body, 15, (x - Lines::origin(r, l.x)).max(0) as u32),
            false,
        );
    }
    pub(super) fn point_draft(&mut self, r: Rect, x: i32, y: i32) {
        let l = self.layout(r, true, false);
        let i =
            (l.first as i32 + (y - r.y).div_euclid(22)).clamp(0, l.lines.len() as i32 - 1) as usize;
        let range = &l.lines[i];
        let pos = range.start + l.caret(&self.body[range.clone()], 15, (x - r.x).max(0) as u32);
        self.jump(pos, false);
    }
    fn lines(&self, r: Rect, code: bool) -> Vec<Range<usize>> {
        let width = if code { mono::width } else { width };
        let mut lines = Vec::new();
        let mut offset = 0;
        for paragraph in self.body.split('\n') {
            let mut start = 0;
            if !code && bidi::directional(paragraph) {
                while start < paragraph.len() {
                    let end = start
                        + bidi::fitting_prefix(&paragraph[start..], 15, r.width.saturating_sub(6));
                    lines.push(offset + start..offset + end);
                    start = end;
                }
                offset += paragraph.len() + 1;
                continue;
            }
            let mut pen = 0;
            for (i, cluster) in paragraph.grapheme_indices(true) {
                let advance = width(cluster, 15);
                if i > start && pen + advance > r.width.saturating_sub(6) {
                    lines.push(offset + start..offset + i);
                    start = i;
                    pen = 0;
                }
                pen += advance;
            }
            lines.push(offset + start..offset + paragraph.len());
            offset += paragraph.len() + 1;
        }
        lines
    }
    fn layout(&self, r: Rect, multi: bool, code: bool) -> Lines {
        let width = if code { mono::width } else { width };
        let lines = if multi {
            self.lines(r, code)
        } else {
            std::iter::once(0..self.body.len()).collect()
        };
        let current = lines.partition_point(|range| range.start <= self.caret) - 1;
        let text = &self.body[lines[current].clone()];
        let at = self.caret - lines[current].start;
        let x = if !code && bidi::directional(text) {
            bidi::caret_x(text, 15, at)
        } else {
            width(&text[..at], 15)
        } as i32;
        let first = (current + 1).saturating_sub((r.height / 22).max(1) as usize);
        Lines {
            code,
            lines,
            current,
            first,
            x,
        }
    }
}
struct Lines {
    code: bool,
    lines: Vec<Range<usize>>,
    current: usize,
    first: usize,
    x: i32,
}
impl Lines {
    fn measure(&self, text: &str, size: u32) -> u32 {
        if self.code {
            mono::width(text, size)
        } else {
            width(text, size)
        }
    }
    fn caret(&self, text: &str, size: u32, x: u32) -> usize {
        if self.code {
            mono::caret_at(text, size, x)
        } else {
            caret_at(text, size, x)
        }
    }
    // Shape the entire composition so joining letters on either side of
    // the insertion point stay connected. The draft keeps logical offsets.
    fn composition(&self, draft: &Draft, ime: &str) -> Option<(String, Range<usize>, i32)> {
        if self.code || ime.is_empty() {
            return None;
        }
        let range = &self.lines[self.current];
        let text = &draft.body[range.clone()];
        if !bidi::directional(text) && !bidi::directional(ime) {
            return None;
        }
        let start = draft.caret - range.start;
        let end = start + ime.len();
        let mut composed = text.to_owned();
        composed.insert_str(start, ime);
        let x = bidi::caret_x(&composed, 15, end) as i32;
        Some((composed, start..end, x))
    }
    fn origin(r: Rect, caret: i32) -> i32 {
        r.x - (caret + 2 - r.width as i32).max(0)
    }
    fn y(&self, r: Rect) -> i32 {
        r.y + 22 * (self.current - self.first) as i32
    }
}

impl ChatScene {
    pub(super) fn picker_area(&self) -> Rect {
        if self.panel.reading() {
            return self.panel_rect();
        }
        let v = self.geometry.viewport;
        Rect::new(
            v.x,
            v.y,
            v.width,
            self.geometry.h.saturating_sub(v.y as u32),
        )
    }
    pub fn channel_emoji(&mut self, values: &[String]) -> bool {
        if self.emoji.is_open() {
            self.emoji.server(values.to_vec());
            return true;
        }
        false
    }
    pub(super) fn composer_hint(&self) -> String {
        if self.no_text() || !self.room().draft.body.is_empty() {
            return String::new();
        }
        if self.room().language().is_some() {
            return tr!("Wpisz kod", "Enter code", "Code eingeben").to_owned();
        }
        let name = self.channel(self.active);
        tr_fmt!(
            "Napisz na #{name}",
            "Message #{name}",
            "Nachricht an #{name}"
        )
    }
    pub(super) fn show_send(&self) -> bool {
        self.live.as_ref().is_none_or(|l| {
            l.pending[self.active].is_some()
                || !self.room().draft.body.trim().is_empty()
                    && !matches!(self.room().mode, Some(Mode::Delete(..)))
        })
    }
    pub(super) fn compact_composer(&self, g: &Geometry) -> bool {
        self.live.is_some() && (g.w < 768 || self.shell.coarse)
    }
    pub(super) fn toolbar(&self, g: &Geometry) -> impl Iterator<Item = Control> {
        use Control::*;
        let show_code = (self.compact_composer(g) || g.field.width < 480)
            && !matches!(self.room().mode, Some(Mode::Edit(..) | Mode::Delete(..)));
        [
            Some(Style(Key::Bold)),
            Some(Style(Key::Italic)),
            Some(Style(Key::Strike)),
            Some(Style(Key::Code)),
            Some(Mention),
            Some(Spoiler),
            show_code.then_some(CodeMode),
            self.compact_composer(g).then_some(Format),
        ]
        .into_iter()
        .flatten()
    }
    pub(super) fn button_step(&self, g: &Geometry) -> u32 {
        if self.compact_composer(g) { 44 } else { 36 }
    }
    pub(super) fn button_columns(&self, g: &Geometry) -> u32 {
        (g.field.width.saturating_sub(20) / self.button_step(g)).max(1)
    }
    pub(super) fn composer_buttons(&self, g: &Geometry) -> impl Iterator<Item = Control> {
        use Control::*;
        if self.room().language().is_some() {
            return [Some(CodeMode), None, None, None, None]
                .into_iter()
                .flatten();
        }
        let code = !self.compact_composer(g)
            && g.field.width >= 480
            && !matches!(self.room().mode, Some(Mode::Edit(..) | Mode::Delete(..)));
        let record =
            self.live.is_some() && self.room().draft.body.is_empty() && self.recorder_available();
        [
            record.then_some(Record),
            Some(Emoji),
            self.gif_offered().then_some(Gif),
            code.then_some(CodeMode),
            (!self.compact_composer(g)).then_some(Format),
        ]
        .into_iter()
        .flatten()
    }
    pub(super) fn grow_field(&self, g: &mut Geometry) {
        let step = self.button_step(g);
        let buttons = self.composer_buttons(g).count() as u32 + u32::from(self.show_send());
        if step == 44 {
            g.field.height += 8;
            g.field.y -= 8;
            g.text.y -= 4;
            g.viewport.height = g.viewport.height.saturating_sub(8)
        }
        g.send = Rect::new(
            g.field.x + g.field.width as i32 - 11 - step as i32,
            g.field.y + (g.field.height as i32 - step as i32) / 2,
            step,
            step,
        );
        if self.live.is_some() {
            g.text.x = g.field.x + if step == 44 { 58 } else { 55 };
        }
        let end = g.field.x + g.field.width as i32 - 16 - (buttons * step) as i32;
        g.text.width = (end - g.text.x).max(0) as u32;
        let count = if self.room().draft.body.is_empty() && g.text.width > 0 && g.text.width < 220 {
            wrap(&self.composer_hint(), 15, g.text.width)
                .take(2)
                .count()
                .max(1) as u32
        } else {
            self.room()
                .draft
                .lines(g.text, self.room().language().is_some())
                .len() as u32
        };
        let dy = 22
            * (count - 1)
                .min(5)
                .min(g.viewport.height.saturating_sub(40) / 22);
        if self.shell.format || self.room().language().is_some() {
            let tray = if self.shell.format && self.room().language().is_none() && step == 44 {
                6 + step * (self.toolbar(g).count() as u32).div_ceil(self.button_columns(g))
            } else {
                32
            };
            g.viewport.height = g.viewport.height.saturating_sub(tray);
            g.field.height += tray;
            g.field.y -= tray as i32;
        }
        g.field.y -= dy as i32;
        g.field.height += dy;
        g.text.y -= dy as i32;
        g.text.height += dy;
        g.viewport.height = g.viewport.height.saturating_sub(dy);
    }
    pub fn ime_position(&self) -> Option<(i32, i32)> {
        if self.shell.card.is_some() {
            return self.profile_ime();
        }
        if self.gifs.open() {
            return Some(self.gif_ime());
        }
        let empty = Draft::default();
        let (r, draft, multi, code) = if let Some((r, d)) = self.thread_editor() {
            (r, d.unwrap_or(&empty), true, false)
        } else {
            if !matches!(self.focus.focused, Some(Control::Input | Control::Query)) {
                return None;
            }
            let multi = self.focus.focused == Some(Control::Input);
            (
                self.editor_rect(),
                self.editor(),
                multi,
                multi && self.room().language().is_some(),
            )
        };
        let l = draft.layout(r, multi, code);
        let caret = l
            .composition(draft, &self.preedit)
            .map_or_else(|| l.x + l.measure(&self.preedit, 15) as i32, |(_, _, x)| x);
        Some((Lines::origin(r, caret) + caret, l.y(r) + 22))
    }
    pub(super) fn point_editor(&mut self, x: i32, y: i32, extend: bool) {
        let r = self.editor_rect();
        let draft = self.editor();
        let l = draft.layout(
            r,
            self.focus.focused == Some(Control::Input),
            self.focus.focused == Some(Control::Input) && self.room().language().is_some(),
        );
        let i =
            (l.first as i32 + (y - r.y).div_euclid(22)).clamp(0, l.lines.len() as i32 - 1) as usize;
        let range = &l.lines[i];
        let pos = range.start
            + l.caret(
                &draft.body[range.clone()],
                15,
                (x - Lines::origin(r, l.x)).max(0) as u32,
            );
        self.editor_mut().jump(pos, extend);
    }
    pub(super) fn edit_key(&mut self, key: Key, extend: bool) {
        let multi = self.focus.focused == Some(Control::Input);
        let r = self.editor_rect();
        let code = multi && self.room().language().is_some();
        if let Some(data) = self.editor_mut().key_at(r, multi, code, key, extend) {
            self.action = Some(Action::Copy(data))
        }
    }
}
impl Draft {
    pub(crate) fn key_at(
        &mut self,
        r: Rect,
        multi: bool,
        code: bool,
        key: Key,
        extend: bool,
    ) -> Option<String> {
        use Key::*;
        let draft = self;
        let sel = draft.selection();
        match key {
            SelectAll => {
                draft.anchor = Some(0);
                draft.caret = draft.body.len();
            }
            Cut | Copy if !sel.is_empty() => {
                let data = draft.body[sel].to_owned();
                if key == Cut {
                    draft.insert("")
                }
                return Some(data);
            }
            Home | End | Up | Down if multi => {
                let l = draft.layout(r, true, code);
                let current = &l.lines[l.current];
                let pos = match key {
                    Home => current.start,
                    End => current.end,
                    _ => {
                        let next = l
                            .current
                            .saturating_add_signed(if key == Up { -1 } else { 1 })
                            .min(l.lines.len() - 1);
                        let range = &l.lines[next];
                        range.start + l.caret(&draft.body[range.clone()], 15, l.x as u32)
                    }
                };
                draft.jump(pos, extend)
            }
            Bold | Italic | Strike | Code if multi => {
                let m = match key {
                    Bold => "**",
                    Italic => "*",
                    Strike => "~~",
                    _ => "`",
                };
                let text = format!("{m}{}{m}", &draft.body[sel.clone()]);
                if draft.body.len() + 2 * m.len() <= 32768 {
                    draft.insert(&text);
                    draft.caret -= m.len();
                    if !sel.is_empty() {
                        draft.anchor = Some(sel.start + m.len());
                    }
                }
            }
            _ => draft.move_key(key, extend),
        }
        None
    }
}
impl ChatScene {
    pub(super) fn paint_edit(
        &self,
        s: &mut Surface,
        c: Control,
        r: Rect,
        draft: &Draft,
        hint: &str,
    ) {
        self.paint_draft(s, r, draft, hint, self.focus.focused == Some(c), Some(c));
    }
    pub(super) fn paint_draft(
        &self,
        s: &mut Surface,
        r: Rect,
        draft: &Draft,
        hint: &str,
        focused: bool,
        control: Option<Control>,
    ) {
        let c = control.unwrap_or(Control::Input);
        let ime = if focused { self.preedit.as_str() } else { "" };
        let l = draft.layout(
            r,
            c == Control::Input,
            control == Some(Control::Input) && self.room().language().is_some(),
        );
        let composition = l.composition(draft, ime);
        let caret = composition
            .as_ref()
            .map_or_else(|| l.x + l.measure(ime, 15) as i32, |c| c.2);
        let draw = if l.code { mono::draw } else { draw };
        let sel = draft.selection();
        s.with_clip(r, |s| {
            if draft.body.is_empty() && ime.is_empty() {
                if control == Some(Control::Input) && r.height >= 44 && r.width > 0 {
                    for (i, line) in wrap(hint, 15, r.width).take(2).enumerate() {
                        draw(s, r.x, r.y + 1 + 22 * i as i32, line, 15, DIM);
                    }
                } else {
                    draw(s, r.x, r.y + 1, hint, 15, DIM);
                }
            }
            for (i, range) in l
                .lines
                .iter()
                .enumerate()
                .skip(l.first)
                .take((r.height / 22) as usize)
            {
                let y = r.y + 22 * (i - l.first) as i32;
                let x = if i == l.current {
                    Lines::origin(r, caret)
                } else {
                    r.x
                };
                let line = &draft.body[range.clone()];
                let directional = !l.code && bidi::directional(line);
                if focused && !sel.is_empty() {
                    let at = |p: usize| p.clamp(range.start, range.end) - range.start;
                    let mark = at(sel.start)..at(sel.end);
                    if directional {
                        bidi::selection(line, 15, mark, |span| {
                            s.fill(
                                Rect::new(x + span.start as i32, y, span.end - span.start, 22),
                                BRAND,
                            )
                        });
                    } else {
                        let a = l.measure(&line[..mark.start], 15);
                        let b = l.measure(&line[..mark.end], 15);
                        if b > a {
                            s.fill(Rect::new(x + a as i32, y, b - a, 22), BRAND)
                        }
                    }
                }
                if control == Some(Control::Input)
                    && ime.is_empty()
                    && let Some(language) = self.room().language()
                {
                    code::highlight(s, x, y + 1, &draft.body[range.clone()], 15, language);
                    if focused && i == l.current {
                        s.fill(Rect::new(x + l.x, y, 1, 22), LILAC)
                    }
                } else if focused && i == l.current && (directional || composition.is_some()) {
                    if let Some((text, mark, _)) = &composition {
                        draw(s, x, y + 1, text, 15, INK);
                        bidi::selection(text, 15, mark.clone(), |span| {
                            s.fill(
                                Rect::new(x + span.start as i32, y + 20, span.end - span.start, 1),
                                LILAC,
                            )
                        });
                    } else {
                        draw(s, x, y + 1, line, 15, INK);
                    }
                    s.fill(Rect::new(x + caret, y, 1, 22), LILAC)
                } else if focused && i == l.current {
                    let (a, b) = draft.body[range.clone()].split_at(draft.caret - range.start);
                    draw(s, x, y + 1, a, 15, INK);
                    draw(s, x + l.x, y + 1, ime, 15, LILAC);
                    let end = x + l.x + l.measure(ime, 15) as i32;
                    draw(s, end, y + 1, b, 15, INK);
                    s.fill(Rect::new(end, y, 1, 22), LILAC)
                } else {
                    draw(s, x, y + 1, &draft.body[range.clone()], 15, INK)
                }
            }
        });
    }
}
#[test]
fn emoji_uses_caret_and_does_not_send_or_hide_the_input() {
    for w in [320, 1280] {
        let mut scene =
            ChatScene::connected(w, 620, "Serwer".into(), "Ja".into(), vec!["ogólny".into()]);
        scene.event(Event::Text("A B".into()), 0);
        scene.event(Event::Key(Key::Left), 0);
        scene.activate(Control::Emoji);
        assert!(scene.emoji.is_open());
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(stellarr_client::social::Op::Emoji))
        );
        scene.channel_emoji(&[":wave:".into()]);
        scene.draw(&mut Surface::new(w, 620));
        scene.event(Event::Key(Key::Enter), 0);
        assert_eq!(scene.room().draft.body, "A :wave:B");
        assert_eq!(scene.take_action(), None);
        assert!(!scene.emoji.is_open());
        for (c, b) in scene.controls() {
            if matches!(
                c,
                Control::Emoji | Control::Format | Control::Attach | Control::Send
            ) {
                assert!(b.intersection(scene.geometry.text).is_none());
            }
        }
    }
}
impl ChatScene {
    pub(super) fn insert_spoiler(&mut self) {
        self.focus.focused = Some(Control::Input);
        let d = self.editor_mut();
        let selection = d.selection();
        if d.body.len() + 4 > 32768 {
            return;
        }
        let start = selection.start;
        let empty = selection.is_empty();
        let text = format!("||{}||", &d.body[selection]);
        d.insert(&text);
        d.caret -= 2;
        if !empty {
            d.anchor = Some(start + 2)
        }
        self.relayout();
    }
}
#[test]
fn code_pointer_grid_and_copy_use_the_same_source_boundaries() {
    let mut scene = ChatScene::connected(
        320,
        680,
        "Serwer".into(),
        "Ja".into(),
        vec!["ogólny".into()],
    );
    scene.activate(Control::CodeMode);
    scene.event(Event::Text("iW界a\u{301}👋🏽".into()), 0);
    let r = scene.geometry.text;
    assert_eq!(scene.ime_position().unwrap().0, r.x + 7 * 9);
    scene.point_editor(r.x + 18, r.y, false);
    scene.point_editor(r.x + 45, r.y, true);
    scene.event(Event::Key(Key::Copy), 0);
    assert_eq!(scene.take_action(), Some(Action::Copy("界a\u{301}".into())));
}

#[test]
fn live_toolbar_reflows_across_send_and_touch_disclosure() {
    use Control::*;
    for w in [320, 360, 479, 680, 980, 1280] {
        let mut c = ChatScene::connected(w, 640, "Noc".into(), "Ja".into(), vec!["ogólny".into()]);
        let buttons = |c: &ChatScene| {
            c.controls()
                .into_iter()
                .filter(|(k, _)| {
                    matches!(
                        k,
                        Attach
                            | Emoji
                            | Format
                            | Style(_)
                            | Record
                            | CodeMode
                            | Mention
                            | Spoiler
                            | Send
                    )
                })
                .collect::<Vec<_>>()
        };
        assert!(!buttons(&c).iter().any(|(k, _)| *k == Send));
        if w < 768 {
            assert!(c.geometry.text.width >= 130);
            assert!(!buttons(&c).iter().any(|(k, _)| *k == Format));
            c.activate(Attach);
            c.event(Event::Key(Key::Enter), 0);
            assert!(c.shell.format);
        } else {
            c.activate(Format);
        }
        for body in ["", "tekst"] {
            c.event(Event::Text(body.into()), 0);
            let all = buttons(&c);
            assert!(all.iter().any(|(k, _)| *k == CodeMode));
            assert!(all.iter().any(|(k, _)| *k == Attach));
            assert_eq!(all.iter().any(|(k, _)| *k == Send), !body.is_empty());
            for (i, (key, r)) in all.iter().enumerate() {
                assert!(r.intersection(c.geometry.text).is_none(), "{key:?} at {w}");
                assert_eq!(r.intersection(c.geometry.field), Some(*r), "{key:?} at {w}");
                assert!(all[..i].iter().all(|(_, b)| r.intersection(*b).is_none()));
                if w < 768 {
                    assert_eq!((r.width, r.height), (44, 44))
                }
                c.event(Event::Move(r.x + 10, r.y + 10), 0);
                assert_eq!(c.focus.hovered, Some(*key), "{w}");
            }
            assert_eq!(c.focus.focused, Some(Input));
        }
    }
}

impl ChatScene {
    /// A narrow window always uses the sheet. Above 767 logical pixels the
    /// active pointer decides, independently of rails or sidebar widths.
    pub fn pointer_coarse(&mut self, coarse: bool) {
        if self.shell.coarse != coarse {
            self.shell.coarse = coarse;
            if self.geometry.w >= 768 {
                self.relayout()
            }
        }
    }
    pub fn channel_touch(&mut self, x: i32, y: i32, begin: bool) -> bool {
        // Taps reach the list panel's own controls, docked or as a drawer.
        let in_panel = self.panel.open && !self.panel.reading() && self.panel_rect().contains(x, y);
        if self.live.is_none()
            || self.social.open
            || self.gallery_open()
            || self.appearance.open
            || self.emoji.is_open()
            || (self.panel_covers_room() && !in_panel)
            || self.shell.drawer
            || self.overlay()
            || self.shell.card.is_some()
            || self.shell.media_open
            || self.suggesting()
        {
            return false;
        }
        if begin {
            self.pointer_coarse(true)
        }
        self.pointer = Some((x, y));
        !begin
            || in_panel
            || self.tools.is_open()
            || self.geometry.field.contains(x, y)
            || matches!(self.hit(), Some(Control::More(_) | Control::Preview(..)))
    }
}

#[test]
fn rtl_composer_keeps_logical_copy_and_visual_selection() {
    let mut scene = ChatScene::connected(800, 600, "Club".into(), "Me".into(), vec!["room".into()]);
    let text = "שָׁלוֹם";
    scene.event(Event::Text(text.into()), 0);
    let r = scene.geometry.text;
    assert_eq!(scene.ime_position().unwrap().0, r.x);
    scene.point_editor(r.x + width(text, 15) as i32, r.y, false);
    assert_eq!(scene.editor().caret, 0);
    scene.point_editor(r.x, r.y, true);
    assert_eq!(scene.editor().selection(), 0..text.len());
    scene.event(Event::Key(Key::Copy), 0);
    assert_eq!(scene.take_action(), Some(Action::Copy(text.into())));
    scene.event(Event::Key(Key::SelectAll), 0);
    scene.event(Event::Text("مرحبا".into()), 0);
    scene.preedit = " بالعالم".into();
    let mut surface = Surface::recorder(800, 600);
    scene.draw(&mut surface);
    assert_eq!(scene.editor().body, "مرحبا");
    assert_eq!(scene.ime_position().unwrap().0, scene.geometry.text.x);
    let draft = Draft {
        body: "بِسْمِ الله שלום 👋🏽".into(),
        ..Draft::default()
    };
    let ranges = draft.lines(Rect::new(0, 0, 45, 200), false);
    assert!(ranges.len() > 1);
    for range in ranges {
        assert!(
            draft
                .body
                .grapheme_indices(true)
                .any(|(i, _)| i == range.start)
        );
        assert!(width(&draft.body[range], 15) <= 39);
    }
}
