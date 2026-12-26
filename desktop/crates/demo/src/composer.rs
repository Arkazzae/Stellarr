//! Composer chrome shared by channel, thread and direct conversations.
//! Metrics follow web `composer.css`: a 54 px box with a 30 px plus, 34 px
//! round actions and a 34 px send shown only while there is something to
//! send. Narrow windows and touch use 44 px targets. The box grows to eight
//! rows or a third of the window, as `useAutosizedField` does.
use super::*;
use code::head::Space;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{BASE, Calm, FAST, Keyframes, Pose};
use stellarr_ui::text::{Face, LineBox};
pub(crate) mod chips;
mod emoji;
mod intake;
pub(crate) mod later;
mod titles;
pub(crate) mod voice;

/// `emoPopIn` and `gifPanelIn`: how what stands over a field comes in.
pub(crate) const POP_IN: Keyframes<Pose> = Keyframes::new(
    BASE.ms,
    BASE.curve,
    Pose::REST,
    &[(0., Pose::faded(0.).moved(0., 6.)), (1., Pose::REST)],
)
.calm(Calm::None);
/// `msgIn` of the bar over the field.
const BAR_IN: Keyframes<Pose> = Keyframes::new(
    BASE.ms,
    BASE.curve,
    Pose::REST,
    &[(0., Pose::faded(0.).moved(0., 8.)), (1., Pose::REST)],
);

/// What the web's media rules make of the row: `compact` under 768 px or
/// for a finger, `coarse` for a finger alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Fit {
    pub compact: bool,
    pub coarse: bool,
    /// Beside a private call, where the buttons stand further apart.
    pub beside: bool,
}
impl Fit {
    /// The width and height of the round buttons, and of send.
    pub(crate) fn buttons(self) -> (u32, u32) {
        let size = |large| if large { 44 } else { 34 };
        (size(self.compact), size(self.coarse))
    }
    /// The room between two of the round buttons.
    fn apart(self) -> i32 {
        if self.beside { 4 } else { 2 }
    }
    /// The padding and edge over and under the row, and the box's least
    /// height.
    fn frame(self) -> (u32, u32) {
        if self.coarse { (16, 60) } else { (18, 54) }
    }
}

/// How high the box round a field `field` high is: its padding and edge
/// round the field or its buttons, whichever is taller.
pub(crate) fn box_height(field: u32, fit: Fit) -> u32 {
    let (around, least) = fit.frame();
    (around + field.max(fit.buttons().0)).max(least)
}

/// The wrapped line count of the last draft laid out. Thread and message
/// rows are laid out several times per event and wrapping is the costly
/// part, so the count is kept for one text, hand and width.
#[derive(Default)]
pub(crate) struct LineMemo(std::cell::RefCell<Option<Counted>>);
struct Counted {
    body: String,
    hand: Hand,
    width: u32,
    lines: usize,
}

impl LineMemo {
    pub(crate) fn count(&self, draft: &Draft, width: u32, hand: Hand) -> usize {
        let mut memo = self.0.borrow_mut();
        if let Some(last) = &*memo
            && (last.hand, last.width) == (hand, width)
            && last.body == draft.body
        {
            return last.lines;
        }
        let lines = draft.lines(width, hand).len();
        *memo = Some(Counted {
            body: draft.body.clone(),
            hand,
            width,
            lines,
        });
        lines
    }
}

pub(crate) struct Strip {
    pub lead: Rect,
    pub text: Rect,
    pub actions: Vec<Rect>,
    pub send: Rect,
}

/// Places the plus, the field, `actions` round buttons and send inside
/// `frame`. Everything is centred vertically, as in the web flex row.
pub(crate) fn row(
    frame: Rect,
    field: u32,
    fit: Fit,
    lead: bool,
    actions: usize,
    send: bool,
) -> Strip {
    let (size, go) = fit.buttons();
    let touch = fit.compact;
    let plus = if touch { 44 } else { 30 };
    let mid = |h: u32| frame.y + (frame.height as i32 - h as i32) / 2;
    let right = frame.x + frame.width as i32 - 11;
    let send_rect = Rect::new(right - go as i32, mid(go), go, go);
    // A send button folded away keeps the gap before it.
    let mut end = if send { send_rect.x - 4 } else { right - 2 };
    let mut list = Vec::with_capacity(actions);
    for i in 0..actions {
        end -= size as i32 + if i > 0 { fit.apart() } else { 0 };
        list.push(Rect::new(end, mid(size), size, size));
    }
    if actions > 0 {
        end -= 2
    }
    list.reverse();
    let lead_rect = Rect::new(frame.x + if touch { 11 } else { 17 }, mid(plus), plus, plus);
    let x = if lead {
        lead_rect.x + plus as i32 + if touch { 4 } else { 8 }
    } else {
        frame.x + 17
    };
    Strip {
        lead: lead_rect,
        text: Rect::new(x, mid(field), (end - x).max(0) as u32, field),
        actions: list,
        send: send_rect,
    }
}

/// Web `.fmt-pop`: bold, italic, strike, spoiler and inline code in a
/// small bar whose corner stands at `(right, bottom)`.
pub(crate) fn format_bar((right, bottom): (i32, i32), touch: bool) -> Vec<(Control, Rect)> {
    use Control::*;
    let (w, h) = if touch { (44, 44) } else { (33, 32) };
    let x = right - (5 * (w + 2) + 8) as i32;
    let y = bottom - (h + 10) as i32;
    [
        Style(Key::Bold),
        Style(Key::Italic),
        Style(Key::Strike),
        Spoiler,
        Style(Key::Code),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, c)| (c, Rect::new(x + 5 + i as i32 * (w as i32 + 2), y + 5, w, h)))
    .collect()
}

/// What the controls for code and formatting are called, over any field.
pub(crate) fn writing_name(c: Control) -> Option<&'static str> {
    use Control::*;
    Some(match c {
        Format => web!("composer.format"),
        CodeMode => web!("composer.sendAsCode"),
        Language => web!("composer.codeLanguage"),
        CodeOff => web!("composer.disableCode"),
        Spoiler => web!("composer.formatSpoiler"),
        Style(Key::Bold) => web!("composer.formatBold"),
        Style(Key::Italic) => web!("composer.formatItalic"),
        Style(Key::Strike) => web!("composer.formatStrike"),
        Style(_) => web!("composer.formatCode"),
        _ => return None,
    })
}

/// The formatting bar around its buttons.
pub(crate) fn bar_area(rects: &[(Control, Rect)]) -> Rect {
    let (Some(first), Some(last)) = (rects.first(), rects.last()) else {
        return Rect::default();
    };
    Rect::new(
        first.1.x - 5,
        first.1.y - 5,
        (last.1.x + last.1.width as i32 + 10 - first.1.x) as u32,
        first.1.height + 10,
    )
}

/// Whose box a control stands in, so that each moves on its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Site {
    #[default]
    Channel,
    Thread,
    Private,
}
/// State of one round composer control.
#[derive(Clone, Copy, Default)]
pub(crate) struct Look {
    pub site: Site,
    pub hover: bool,
    pub focus: bool,
    pub pressed: bool,
    /// What it opens is open.
    pub active: bool,
    pub disabled: bool,
    /// It has square corners, as in a phone's row under code.
    pub square: bool,
}
impl Look {
    /// The ground of a button in `r`, and how round it is.
    fn ground(self, r: Rect) -> (Rect, u32) {
        if self.square {
            return (r, 6);
        }
        let c = circle(r);
        (c, c.width / 2)
    }
}
/// What the send button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Go {
    /// Folded away: there is nothing to send.
    Away,
    Ready,
    /// `.waiting`: until the files are up.
    Waiting,
    /// `.sending`.
    Sending,
}

fn circle(r: Rect) -> Rect {
    let d = r.width.min(r.height);
    Rect::new(
        r.x + (r.width - d) as i32 / 2,
        r.y + (r.height - d) as i32 / 2,
        d,
        d,
    )
}

impl ChatScene {
    /// A palette role with transparency, for web's translucent lines and
    /// disabled controls. Roles alone are always opaque.
    pub(crate) fn role_tint(&self, role: usize, alpha: u8) -> Color {
        let c = self.appearance.colors[role];
        Color::rgba(c.r, c.g, c.b, alpha)
    }
    /// The field: `line-subtle` at rest, `line` and the hover surface while
    /// anything inside it has focus, the GIF browser over it included.
    /// There is no separate ring. Over `code` the edge is always lit.
    pub(crate) fn paint_box(
        &self,
        s: &mut Surface,
        r: Rect,
        site: Site,
        focused: bool,
        code: bool,
    ) {
        let focused = (focused || self.gifs.open()) && !self.choosing_time();
        let back = if focused { OVER } else { FIELD };
        let edge = if focused || code {
            LINE
        } else {
            self.appearance.tones.line_subtle
        };
        let back = s.ease("composer.box.back", site, back, FAST);
        s.rounded(r, 16, back);
        let edge = s.ease("composer.box.edge", site, edge, FAST);
        s.border(r, 16, 1, edge);
    }
    /// The page's `:focus-visible` round a disc: two pixels of the quiet
    /// accent, two away.
    pub(crate) fn ring(&self, s: &mut Surface, r: Rect) {
        let c = circle(r);
        s.border(
            Rect::new(c.x - 4, c.y - 4, c.width + 8, c.height + 8),
            c.width / 2 + 4,
            2,
            self.appearance.tones.accent_quiet,
        );
    }
    /// A round action: faint at rest, full ink with the hover surface when
    /// pointed at, and at 55 % while it can do nothing.
    pub(crate) fn paint_round(&self, s: &mut Surface, r: Rect, name: &'static str, look: Look) {
        let (c, radius) = look.ground(r);
        // In a wide row only GIF shows that what it opens is open.
        let open = look.active && (name == "GIF" || self.fit().compact);
        let tint = |role| self.role_tint(role, if look.disabled { 140 } else { 255 });
        let back = match look {
            _ if look.pressed && !look.disabled => tint(1),
            _ if look.hover || open => tint(10),
            _ => Color::default(),
        };
        let lit = look.hover || look.pressed || open;
        let back = s.ease("composer.act.back", (look.site, name), back, FAST);
        let color = tint(if lit { 4 } else { 6 });
        let color = s.ease("composer.act.ink", (look.site, name), color, FAST);
        s.rounded(c, radius, back);
        self.paint_focus(s, r, look);
        if name == "GIF" {
            // `.gif-trigger`: 10 px at 700, 0.01 em apart.
            let face = Face::new(10, 700).tracking(10);
            face.draw(
                s,
                c.x + (c.width as i32 - face.width(name) as i32) / 2,
                LineBox::centred(10, c.y, c.height),
                name,
                color,
            )
        } else {
            icon(
                s,
                name,
                c.x + (c.width as i32 - 18) / 2,
                c.y + (c.height as i32 - 18) / 2,
                18,
                color,
            )
        }
    }
    /// The ring of a round action, or of a square one.
    fn paint_focus(&self, s: &mut Surface, r: Rect, look: Look) {
        if look.focus && look.square {
            self.rail_ring(s, r, 6, 2, false)
        } else if look.focus {
            self.ring(s, r)
        }
    }
    /// The code button while the draft is code.
    pub(crate) fn paint_code_on(&self, s: &mut Surface, r: Rect, look: Look) {
        let (c, radius) = look.ground(r);
        s.rounded(c, radius, self.appearance.tones.accent_soft);
        self.paint_focus(s, r, look);
        let (x, y) = (
            c.x + (c.width as i32 - 18) / 2,
            c.y + (c.height as i32 - 18) / 2,
        );
        icon(s, "code", x, y, 18, LILAC)
    }
    /// How far to the right of their place the actions still are, while the
    /// send button beside them unfolds or folds away. A finger's button has
    /// its full width at once.
    pub(crate) fn send_slide(&self, s: &mut Surface, site: Site, shown: bool) -> i32 {
        let to = if shown { 1. } else { 0. };
        let wide = s.ease("composer.send.wide", site, to, BASE);
        if self.fit().coarse {
            0
        } else {
            (34. * (to - wide)).round() as i32
        }
    }
    /// Send: an accent disc that grows in once there is something to send
    /// and shrinks away with it, and stands back while it waits.
    pub(crate) fn paint_send(&self, s: &mut Surface, r: Rect, look: Look, go: Go) {
        self.paint_send_as(s, r, look, go, false)
    }
    /// Send, or while the draft is `timed` a wider button that says that it
    /// schedules, and goes at once with what there was to send.
    pub(crate) fn paint_send_as(&self, s: &mut Surface, r: Rect, look: Look, go: Go, timed: bool) {
        let site = look.site;
        let (level, size, wide) = match go {
            Go::Away => (0., 0.6, 0.),
            Go::Ready => (1., 1., 1.),
            Go::Waiting => (0.45, 1., 1.),
            Go::Sending => (0.55, 1., 1.),
        };
        let hot = look.hover && go == Go::Ready;
        let back = if hot {
            self.appearance.tones.accent_hover
        } else {
            BRAND
        };
        let level = s.ease("composer.send.level", site, level, BASE);
        let size = s.ease("composer.send.size", site, size, BASE);
        let wide = s.ease("composer.send.wide", site, wide, BASE);
        let back = s.ease("composer.send.back", site, back, FAST);
        if level <= 0. || timed && go == Go::Away {
            return;
        }
        let d = r.width.min(r.height);
        let radius = if timed { 10 } else { d / 2 };
        let aside = if timed || self.fit().coarse {
            0.
        } else {
            d as f32 / 2. * (1. - wide)
        };
        s.group(Pose::faded(level).scaled(size).moved(aside, 0.), r, |s| {
            if look.active {
                self.paint_soft_ring(s, r, radius);
            }
            s.rounded(r, radius, back);
            if timed {
                self.paint_later_words(s, r);
            } else {
                let inset = (d as i32 + 1 - 15) / 2;
                icon(s, "send", r.x + inset, r.y + inset, 15, ON_BRAND);
            }
            if look.focus {
                self.rail_ring(s, r, radius, 2, false);
            }
        });
    }
    /// The bar over the field while replying: web `.comp-reply`, with the
    /// verb faint and the author in ink. What the answer `does`, if anything,
    /// stays whole at its end.
    pub(crate) fn paint_bar(
        &self,
        s: &mut Surface,
        r: Rect,
        parts: [(&str, Face, Color); 3],
        does: Option<&str>,
        close: Option<(Rect, Look)>,
    ) {
        let tones = &self.appearance.tones;
        let pose = s.play("composer.bar", (), &BAR_IN);
        s.group(pose, r, |s| {
            s.rounded(r, 10, tones.surface_pop);
            s.border(r, 10, 1, tones.line_subtle);
            let mut end = match close {
                Some((x, _)) => x.x - 10,
                None => r.x + r.width as i32 - 11,
            };
            if let Some(does) = does {
                // `.comp-reply-calls`.
                let face = Face::regular(12);
                let x = (end - face.width(does) as i32).max(r.x + 13);
                let y = LineBox::centred(12, r.y, r.height);
                view::label_face(s, x, y, end, does, face, BODY);
                end = x - 10;
            }
            let mut x = r.x + 13;
            for (text, face, color) in parts {
                if text.is_empty() || x >= end {
                    continue;
                }
                let y = LineBox::centred(face.size(), r.y, r.height);
                view::label_face(s, x, y, end, text, face, color);
                x += face.width(text) as i32 + 6;
            }
            if let Some((r, look)) = close {
                self.paint_close(s, r, look)
            }
        });
    }
    /// Web `.comp-lead`: the plus, faint at rest and muted while the field
    /// has focus. It is a cross while what it opened is open.
    pub(crate) fn paint_lead(&self, s: &mut Surface, r: Rect, look: Look, within: bool) {
        let c = circle(r);
        let back = match look {
            _ if look.pressed => PANEL,
            _ if look.hover || look.active => OVER,
            _ => Color::default(),
        };
        let color = if look.hover || look.pressed || look.active {
            INK
        } else if within {
            BODY
        } else {
            DIM
        };
        let back = s.ease("composer.lead.back", look.site, back, FAST);
        let color = s.ease("composer.lead.ink", look.site, color, BASE);
        s.rounded(c, c.width / 2, back);
        if look.focus {
            self.ring(s, r)
        }
        icon(
            s,
            if look.active { "x" } else { "plus" },
            c.x + (c.width as i32 - 18) / 2,
            c.y + (c.height as i32 - 18) / 2,
            18,
            color,
        )
    }
    /// `.comp-reply-x`, all of `r`.
    pub(crate) fn paint_close(&self, s: &mut Surface, r: Rect, look: Look) {
        let (back, color) = if look.hover {
            (OVER, INK)
        } else {
            (Color::default(), DIM)
        };
        let back = s.ease("composer.bar.close.back", look.site, back, FAST);
        let color = s.ease("composer.bar.close.ink", look.site, color, FAST);
        s.rounded(r, 6, back);
        if look.focus {
            self.rail_ring(s, r, 6, 2, false)
        }
        let inset = (r.width as i32 - 14) / 2;
        icon(s, "x", r.x + inset, r.y + inset, 14, color)
    }
    /// `.composer-error` under a box: 12 px at 1.5, six under it.
    pub(crate) fn paint_refusal(&self, s: &mut Surface, frame: Rect, words: &str) {
        let top = frame.y + frame.height as i32 + 6;
        let face = Face::regular(12);
        for (i, line) in face.wrap(words, frame.width).enumerate() {
            let y = LineBox::below(12, 1800, top, 1800 * i as i32);
            face.draw(s, frame.x, y, line, RED);
        }
    }
}
/// What `.composer-error` takes under a box `width` wide.
pub(crate) fn refusal_height(words: &str, width: u32) -> u32 {
    if words.is_empty() {
        0
    } else {
        6 + 18 * Face::regular(12).line_count(words, width)
    }
}

// Channel composer.
impl ChatScene {
    /// The last message of the channel or its thread waits for its answer.
    pub(crate) fn message_pending(&self) -> bool {
        let live = self.live.as_ref();
        live.is_some_and(|l| l.pending[self.active].is_some())
    }
    /// What the send button sent is on its way, for now or for later.
    pub(crate) fn message_going(&self) -> bool {
        self.message_pending() || self.channel_sending_later(self.active)
    }
    pub(super) fn show_send(&self) -> bool {
        self.live.as_ref().is_none_or(|l| {
            l.pending[self.active].is_some()
                || !self.room().draft.body.trim().is_empty()
                || self.chips_go()
        })
    }
    /// The channel's chips go with the next message, a post or a reply:
    /// a message is edited in place and keeps its files as they are.
    pub(crate) fn chips_go(&self) -> bool {
        self.live.is_some() && self.chips.any(self.active)
    }
    pub(super) fn compact_composer(&self, g: &Geometry) -> bool {
        self.fit_at(g.w).compact
    }
    pub(super) fn fit_at(&self, w: u32) -> Fit {
        let live = self.live.is_some();
        Fit {
            compact: live && (w < 768 || self.shell.coarse),
            coarse: live && self.shell.coarse,
            beside: false,
        }
    }
    pub(crate) fn fit(&self) -> Fit {
        self.fit_at(self.geometry.w)
    }
    /// What the bar of a reply takes over the channel's field in a window
    /// `w` wide, its margin included.
    pub(super) fn reply_bar(&self, w: u32) -> u32 {
        match (&self.room().mode, self.fit_at(w).compact) {
            (None, _) => 0,
            (_, true) => 66,
            (_, false) => 46,
        }
    }
    /// The top of all that stands on the channel's field.
    pub(crate) fn over_bar(&self) -> i32 {
        self.over_chips() - self.reply_bar(self.geometry.w) as i32
    }
    /// The corner of what the web hangs over the open field: 20 px from
    /// the right edge of its form and 4 px into it.
    pub(crate) fn popover_corner(&self) -> (i32, i32) {
        if self.panel.reading() {
            let r = self.thread_rect();
            let top = self.thread_field_top(&self.thread_box(r));
            return (r.x + r.width as i32 - 20, top - 4);
        }
        let into = if self.geometry.w < 768 { 2 } else { 0 };
        (self.geometry.end() - 20, self.over_bar() + into)
    }
    /// What stands under the channel's field.
    pub(crate) fn field_told(&self) -> &str {
        let room = self.room();
        let files = self.chips.any(self.active);
        room.draft.told(&room.refusal, files)
    }
    /// Why the last message did not go, under the channel's field until
    /// the next is written.
    pub(crate) fn refuse(&mut self, room: usize, why: &str) {
        let Some(at) = self.rooms.get_mut(room) else {
            return;
        };
        if at.refusal != why {
            at.refusal = why.into();
            if room == self.active {
                self.relayout();
            }
        }
    }
    /// Right-hand actions in web order. The touch row keeps emoji and the
    /// microphone, which gives way to send once there is something to send;
    /// formatting, code and GIFs move to the plus menu.
    pub(super) fn composer_slots(&self, g: &Geometry) -> Vec<Control> {
        use Control::*;
        let room = self.room();
        let record = self.live.is_some();
        // The plus stays for files only: a slash there is code.
        if room.draft.is_code() {
            return [
                Some(CodeMode),
                record.then_some(Attach),
                self.gif_offered().then_some(Gif),
                record.then_some(Record),
            ]
            .into_iter()
            .flatten()
            .collect();
        }
        if self.compact_composer(g) {
            let payload = !room.draft.body.trim().is_empty() || self.chips_go();
            return [Some(Emoji), (record && !payload).then_some(Record)]
                .into_iter()
                .flatten()
                .collect();
        }
        [
            Some(Format),
            Some(CodeMode),
            self.gif_offered().then_some(Gif),
            Some(Emoji),
            record.then_some(Record),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
    /// How many lines a field `width` wide holds: of what is written, or of
    /// `hint`, which breaks once where the field is narrow.
    pub(crate) fn field_lines(&self, draft: &Draft, hint: &str, width: u32, hand: Hand) -> usize {
        if !draft.body.is_empty() {
            return self.shell.wrapped.count(draft, width, hand);
        }
        match width {
            1..220 => hand.hinted(hint, width).len().min(2),
            _ => 1,
        }
    }
    /// The wheel over the channel's field turns a draft that does not fit.
    pub(super) fn roll_field(&mut self, delta: i64, aside: bool) -> bool {
        let text = self.geometry.text;
        self.hit() == Some(Control::Input)
            && self.pointer.is_some_and(|(x, y)| text.contains(x, y))
            && self
                .room()
                .draft
                .roll(text, self.channel_hand(self.geometry.w), delta, aside)
    }
    pub(super) fn grow_field(&self, g: &mut Geometry) {
        let fit = self.fit_at(g.w);
        let lead = self.live.is_some();
        let slots = self.composer_slots(g);
        let send = self.show_send();
        let told = refusal_height(self.field_told(), g.field.width);
        g.viewport.height = g.viewport.height.saturating_sub(told);
        // A finger's taller box stands in the middle of the same band.
        let low = if fit.coarse && g.w >= 768 { 3 } else { 0 };
        let bottom = g.field.y + g.field.height as i32 + low - told as i32;
        // A recording takes the whole box, and its buttons are its own.
        if self.taping()
            && let Some(height) = self.tape_height(g.field.width)
        {
            g.field = Rect::new(g.field.x, bottom - height as i32, g.field.width, height);
            g.viewport.height = g.viewport.height.saturating_sub(height - low as u32 - 54);
            (g.lead, g.text, g.send) = Default::default();
            g.slots = self.tape_knobs(g.field);
            return;
        }
        // A command in the field takes the row between the plus and send.
        if !self.panel.reading()
            && let Some(height) = self.argument_height(g.field.width, g.w)
        {
            g.field = Rect::new(g.field.x, bottom - height as i32, g.field.width, height);
            g.viewport.height = g.viewport.height.saturating_sub(height - low as u32 - 54);
            let r = row(g.field, 1, fit, true, 1, true);
            (g.lead, g.text, g.send) = (r.lead, r.text, r.send);
            g.slots.clear();
            return;
        }
        // A time for the draft takes room from the words: the chip where the
        // row has room for it, and the wider send button.
        let size = fit.buttons().1;
        let (shift, grow) = self.channel_time_room(g.field, send.then_some(size));
        let (draft, hand) = (&self.room().draft, self.channel_hand(g.w));
        if draft.is_code() {
            let space = Space {
                x: g.field.x,
                bottom,
                width: g.field.width,
                window: g.h,
                most: g.viewport.height.saturating_sub(40) + 54,
            };
            let send = send.then_some(size + grow);
            let (frame, laid) = code::head::lay(space, (draft, hand), fit, slots.len(), send);
            g.field = frame;
            let more = frame.height.saturating_sub(low as u32 + 54);
            g.viewport.height = g.viewport.height.saturating_sub(more);
            (g.lead, g.text, g.send) = (laid.lead, laid.text, laid.send);
            g.slots = slots.into_iter().zip(laid.actions).collect();
            return;
        }
        let narrowed = |t: Rect| {
            Rect::new(
                t.x + shift as i32,
                t.y,
                t.width.saturating_sub(shift + grow),
                t.height,
            )
        };
        let probe = narrowed(row(g.field, 1, fit, lead, slots.len(), send).text);
        let lines = self.field_lines(draft, &self.composer_hint(), probe.width, hand);
        let most = g.viewport.height.saturating_sub(40) + hand.tall(1);
        let field = hand.grown(lines, g.h, most);
        let height = box_height(field, fit);
        g.field = Rect::new(g.field.x, bottom - height as i32, g.field.width, height);
        g.viewport.height = g.viewport.height.saturating_sub(height - low as u32 - 54);
        let mut r = row(g.field, field, fit, lead, slots.len(), send);
        // The send button widens to the left to say it schedules.
        r.send = Rect::new(
            r.send.x - grow as i32,
            r.send.y,
            r.send.width + grow,
            r.send.height,
        );
        for a in &mut r.actions {
            a.x -= grow as i32;
        }
        g.lead = r.lead;
        g.text = narrowed(r.text);
        g.send = r.send;
        g.slots = slots.into_iter().zip(r.actions).collect();
    }
    /// Web `.fmt-pop`: bold, italic, strike, spoiler and inline code in a
    /// small bar right-aligned over the composer.
    pub(super) fn format_rects(&self) -> Vec<(Control, Rect)> {
        format_bar(self.popover_corner(), self.fit().compact)
    }
    /// The open formatting bar, padding included.
    pub(super) fn format_pop(&self) -> Option<Rect> {
        if !self.shell.format || self.room().draft.is_code() {
            return None;
        }
        Some(bar_area(&self.format_rects()))
    }
    /// Cancel inside the reply bar over the field; then the bar of
    /// scheduled messages under it.
    pub(super) fn bar_controls(&self, list: &mut Vec<(Control, Rect)>) {
        let g = &self.geometry;
        if self.room().mode.is_none() {
            self.chip_controls(list);
            return self.waiting_controls(list);
        }
        let size = if self.fit().compact { 44 } else { 24 };
        let right = g.field.x + g.field.width as i32 - 11;
        let cancel = Rect::new(right - size, self.over_bar() + 8, size as u32, size as u32);
        list.push((Control::Cancel, cancel));
        self.chip_controls(list);
        self.waiting_controls(list)
    }
    /// A press beside a formatting bar closes it, as `useDismissible` does,
    /// whatever takes the press then. The thread's panel sees to its bar for
    /// the presses in it.
    pub(super) fn close_popovers_outside(&mut self) {
        let away = |(x, y)| !self.thread_rect().contains(x, y);
        if self.panel.reading() && self.pointer.is_some_and(away) {
            self.show_thread_format(false)
        }
        if self.shell.format
            && !matches!(
                self.hit(),
                Some(Control::Format | Control::Style(_) | Control::Spoiler)
            )
        {
            self.shell.format = false
        }
    }
    /// Up in an empty channel draft edits your latest message. Web lacks
    /// this; it is the desktop chat habit.
    pub(super) fn edit_last_on_up(&mut self) -> bool {
        let room = self.room();
        if !room.draft.body.is_empty()
            || room.mode.is_some()
            || room.draft.is_code()
            || self
                .live
                .as_ref()
                .is_some_and(|l| l.pending[self.active].is_some())
        {
            return false;
        }
        let live = self.live.is_some();
        let Some(i) = room
            .messages
            .iter()
            .rposition(|m| m.own() && (!live || m.remote.is_some()))
        else {
            return false;
        };
        self.activate(Control::Edit(i));
        if let Some(edit) = &mut self.rooms[self.active].messages[i].edit {
            edit.from_field = true
        }
        true
    }
    /// The place of `c` in the composer, as in the web DOM: the time's strip over
    /// a narrow box, plus, the time in the row or the head over code, field,
    /// actions, send, then the formatting bar.
    pub(super) fn composer_rank(&self, c: Control) -> usize {
        use Control::*;
        match c {
            DropTime if self.channel_time_strip_at(self.geometry.field) > 0 => 0,
            Attach if !self.room().draft.is_code() => 1,
            Language => 1,
            DropTime | CodeOff => 2,
            Input => 3,
            Send => 5 + self.geometry.slots.len(),
            Style(Key::Bold) => 20,
            Style(Key::Italic) => 21,
            Style(Key::Strike) => 22,
            Spoiler => 23,
            Style(_) => 24,
            _ => self
                .geometry
                .slots
                .iter()
                .position(|p| p.0 == c)
                .map_or(usize::MAX, |i| 5 + i),
        }
    }
    fn composer_focused(&self) -> bool {
        use Control::*;
        matches!(
            self.focus.focused,
            Some(
                Input
                    | Attach
                    | Format
                    | CodeMode
                    | Gif
                    | Emoji
                    | Record
                    | Send
                    | Language
                    | CodeOff
                    | DropTime
            )
        )
    }
    fn look(&self, c: Control) -> Look {
        Look {
            hover: self.focus.hovered == Some(c),
            focus: self.keyed(self.focus.focused == Some(c)),
            pressed: self.focus.pressed == Some(c),
            ..Look::default()
        }
    }
    pub(super) fn paint_composer(&self, s: &mut Surface, list: &[(Control, Rect)]) {
        use Control::*;
        if self.no_text() || self.panel.reading() {
            return;
        }
        let g = &self.geometry;
        let control = |c: Control| list.iter().find(|p| p.0 == c).map(|p| p.1);
        if let Some(mode) = &self.room().mode {
            let high = self.reply_bar(g.w) - 6;
            let bar = Rect::new(g.field.x, self.over_bar(), g.field.width, high);
            let Mode::Reply(_, excerpt) = mode;
            let (author, preview) = excerpt.split_once(" · ").unwrap_or(("", excerpt.as_str()));
            let flat = preview.replace('\n', " ");
            // `.comp-reply-txt` is 13 px, its `b` (the author) at 600.
            let plain = Face::regular(13);
            let parts = [
                (web!("composer.replyingTo"), plain, DIM),
                (author, Face::new(13, 600), INK),
                (flat.as_str(), plain, DIM),
            ];
            let close = control(Cancel).map(|r| (r, self.look(Cancel)));
            self.paint_bar(s, bar, parts, self.reply_calls(), close);
        }
        self.paint_chips(s);
        if self.taping() {
            let within = matches!(self.focus.focused, Some(Tape(_)));
            self.paint_tape(s, g.field, within, |knob, _| self.look(Tape(knob)));
            return self.paint_refusal(s, g.field, self.field_told());
        }
        self.paint_waiting(s, list);
        let within = self.composer_focused();
        let code = self.code_box().is_some();
        self.paint_box(s, g.field, Site::Channel, within, code);
        self.paint_refusal(s, g.field, self.field_told());
        if self.commanding() {
            self.paint_channel_time(s);
            if let Some(r) = control(Attach) {
                self.paint_lead(s, r, self.look(Attach), within);
            }
            return self.paint_arguments(s);
        }
        self.paint_code_head(s, Site::Channel, |c| self.look(c));
        self.paint_draft(
            s,
            g.text,
            &self.room().draft,
            self.channel_hand(g.w),
            &self.composer_hint(),
            self.focus.focused == Some(Input) && !self.keys_over_field(),
        );
        let pending = self.message_pending();
        // A draft with a time: the accent edge, its chip and Zaplanuj.
        let timed = self.channel_later_at().is_some();
        self.paint_channel_time(s);
        let empty = self.live.is_some() && self.room().draft.body.trim().is_empty();
        let go = if self.message_going() {
            Go::Sending
        } else if self.chips_go() && self.chips.blocked(self.active) {
            Go::Waiting
        } else if empty && !self.chips_go() {
            Go::Away
        } else {
            Go::Ready
        };
        let send = Look {
            active: self.later_menu_layout().is_some(),
            ..self.look(Send)
        };
        self.paint_send_as(s, g.send, send, go, timed);
        let slide = if timed {
            0
        } else {
            self.send_slide(s, Site::Channel, go != Go::Away)
        };
        for &(c, r) in list {
            let square = code && self.fit().compact;
            let look = Look {
                square,
                ..self.look(c)
            };
            let r = match c {
                Attach if !code => r,
                Attach | Format | CodeMode | Gif | Emoji | Record if !square => {
                    Rect::new(r.x + slide, r.y, r.width, r.height)
                }
                _ => r,
            };
            match c {
                Attach if code => {
                    let disabled = self.file_told().is_some();
                    self.paint_round(s, r, "plus", Look { disabled, ..look })
                }
                Attach => {
                    let active = self.plus_open();
                    self.paint_lead(s, r, Look { active, ..look }, within)
                }
                Format => self.paint_round(
                    s,
                    r,
                    "textFormat",
                    Look {
                        active: self.shell.format,
                        ..look
                    },
                ),
                CodeMode if code => self.paint_code_on(s, r, look),
                CodeMode => self.paint_round(s, r, "code", look),
                Gif => self.paint_round(
                    s,
                    r,
                    "GIF",
                    Look {
                        active: self.gifs.open(),
                        ..look
                    },
                ),
                Emoji => self.paint_round(
                    s,
                    r,
                    "smiley",
                    Look {
                        active: self.emoji.is_open(),
                        ..look
                    },
                ),
                Record => self.paint_round(
                    s,
                    r,
                    "mic",
                    Look {
                        disabled: pending || !self.recorder_available() || self.chips_go(),
                        ..look
                    },
                ),
                _ => {}
            }
        }
        if self.format_pop().is_some() {
            let hovered = self.focus.hovered;
            let focused = self.focus.focused;
            self.paint_format_bar(s, &self.format_rects(), |c| {
                (hovered == Some(c), self.keyed(focused == Some(c)))
            });
        }
    }
    /// The formatting bar with its five buttons; `state` gives hover and focus.
    pub(crate) fn paint_format_bar(
        &self,
        s: &mut Surface,
        rects: &[(Control, Rect)],
        state: impl Fn(Control) -> (bool, bool),
    ) {
        let pop = bar_area(rects);
        let pose = s.play("composer.format", (), &POP_IN.calm(Calm::Same));
        s.group(pose, pop, |s| self.paint_format(s, pop, rects, state));
    }
    fn paint_format(
        &self,
        s: &mut Surface,
        pop: Rect,
        rects: &[(Control, Rect)],
        state: impl Fn(Control) -> (bool, bool),
    ) {
        use Control::*;
        self.rail_pop_shadow(s, pop, 10, 255);
        s.rounded(pop, 10, PANEL);
        s.border(pop, 10, 1, LINE);
        for &(c, r) in rects {
            let (hover, focus) = state(c);
            if hover {
                s.rounded(r, 7, OVER)
            }
            if focus {
                self.rail_ring(s, r, 7, 1, true)
            }
            let name = match c {
                Style(Key::Bold) => "bold",
                Style(Key::Italic) => "italic",
                Style(Key::Strike) => "strike",
                Spoiler => "spoiler",
                _ => "inlineCode",
            };
            icon(
                s,
                name,
                r.x + (r.width as i32 + 1 - 17) / 2,
                r.y + (r.height as i32 + 1 - 17) / 2,
                17,
                if hover { INK } else { BODY },
            )
        }
    }
}

#[cfg(test)]
mod code_tests;
#[cfg(test)]
mod tests;
