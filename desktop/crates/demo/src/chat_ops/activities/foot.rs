//! The controls outside the activity, in the web's pills: what it is, its
//! tools, and the way out with the host's menu. In the room they stand under
//! the activity, in a call in the call's bar (`stage.rs`).
use super::window::{Parts, Target, id_face, leave_face, leave_label};
use super::*;
use stellarr_ui::motion::{BASE, Calm, FAST, Keyframes, Pose, STANDARD};
use stellarr_ui::text::{LineBox, line_count};

/// `.act-id`, and the tools' pill under a mouse, with their borders.
const PILL: u32 = 50;
/// From the way out to the control before it, the line in between:
/// `.act-sep` with its margins and a gap of 4 at either side.
pub(super) const LINE_SPACE: i32 = 21;
/// `.activity-giphy`: the mark between two paddings of 6.
pub(super) const MARK: i32 = 12 + page::GIPHY.0 as i32;
/// The host's menu: `.dock-pop.act-menu`, its padding with its border.
const MENU: u32 = 288;
const MENU_PAD: i32 = 7;
/// `msgIn`, as the host's menu comes in.
const RISE: Keyframes<Pose> = Keyframes::new(
    140,
    STANDARD,
    Pose::REST,
    &[(0., Pose::faded(0.).moved(0., 8.)), (1., Pose::REST)],
);

/// How the way out stands on a bar: with its word or without, and the
/// padding beside its content.
#[derive(Clone, Copy)]
pub(super) struct WayOut {
    pub(super) word: bool,
    pub(super) left: u32,
    pub(super) right: u32,
}
impl WayOut {
    /// `.act-leave-btn`, narrower at the end where the host's menu follows.
    pub(super) fn new(word: bool, host: bool) -> Self {
        let left = if word { 14 } else { 12 };
        let right = if host { 10 } else { left };
        Self { word, left, right }
    }
}

impl ChatScene {
    /// `.vc-btn`, as large as a finger where one points.
    fn tool_size(&self) -> (i32, i32) {
        (44, if self.shell.coarse { 44 } else { 40 })
    }
    /// `.vc-plain`.
    pub(super) fn plain_size(&self) -> i32 {
        if self.shell.coarse { 44 } else { 40 }
    }
    /// `.qm-more`: a menu's row.
    pub(super) fn menu_row_height(&self) -> u32 {
        if self.shell.coarse { 44 } else { 37 }
    }
    /// `.vc-grp.act-tools` from `x` on, around the middle `mid`: its box, and
    /// its buttons `pad` inside its border.
    pub(super) fn tools_pill(
        &self,
        tools: &[Target],
        (x, mid): (i32, i32),
        pad: i32,
    ) -> (Rect, Vec<(Target, Rect)>) {
        let (w, h) = self.tool_size();
        let tall = h + 2 * pad + 2;
        let wide = self.tools_width(tools, pad);
        let pill = Rect::new(x, mid - tall / 2, wide as u32, tall as u32);
        let place = |(i, t): (usize, &Target)| {
            let at = x + pad + 1 + i as i32 * (w + 2);
            (*t, Rect::new(at, pill.y + pad + 1, w as u32, h as u32))
        };
        (pill, tools.iter().enumerate().map(place).collect())
    }
    pub(super) fn tools_width(&self, tools: &[Target], pad: i32) -> i32 {
        tools.len() as i32 * (self.tool_size().0 + 2) + 2 * pad
    }
    /// The tools a bar has room for: one short of space leaves out the sound
    /// switch, which the settings hold too, but never a Stop.
    pub(super) fn tools_in(&self, s: &Session, space: i32, pad: i32) -> Vec<Target> {
        let mut all = tools(s);
        if self.tools_width(&all, pad) > space {
            all.remove(0);
        }
        all
    }
    /// `.act-leave` up to `end`: the way out and, for the host, the button of
    /// the menu.
    pub(super) fn way_out(
        &self,
        s: &Session,
        (end, mid): (i32, i32),
        way: WayOut,
    ) -> Vec<(Target, Rect)> {
        let more = if self.shell.coarse { 44 } else { 28 };
        let host = s.voice() && s.presence.host;
        let x = end - if host { more } else { 0 };
        let word = if way.word {
            7 + leave_face().width(leave_label(s))
        } else {
            0
        };
        let w = way.left + 16 + word + way.right;
        let leave = Rect::new(x - w as i32, mid - 22, w, 44);
        let more = Rect::new(x, mid - 22, more as u32, 44);
        let mut out = vec![(Target::Leave, leave)];
        out.extend(host.then_some((Target::More, more)));
        out
    }
    /// `.act-id` from `x` on in at most `space`, with its name and its second
    /// line, or its mark alone. None where not even the mark fits.
    pub(super) fn identity_box(
        s: &Session,
        (x, mid): (i32, i32),
        space: i32,
        (name, second): (bool, bool),
    ) -> Option<Rect> {
        let mut text = id_face().width(&s.handle.title);
        if second {
            text = text.max(width(&Self::identity_line(s), 12));
        }
        let full = if name { 65 + text } else { PILL };
        let w = full.min(space.max(0) as u32);
        (w >= PILL).then(|| Rect::new(x, mid - PILL as i32 / 2, w, PILL))
    }
    /// The host's menu over the button that opens it, within `from`.
    pub(super) fn host_menu(&self, s: &Session, from: i32, parts: &mut Parts) {
        let more = parts.targets.iter().find(|(t, _)| *t == Target::More);
        let Some(more) = more.map(|(_, r)| *r).filter(|_| s.menu) else {
            return;
        };
        let end = more.x + more.width as i32;
        let w = MENU.min((end - from).max(120) as u32);
        let row = self.menu_row_height();
        // The note: 6 px over it, 8 beside it, 4 under it.
        let note = line_count(&Self::handover(s), 12, w - 30) * 17;
        let h = 2 * MENU_PAD as u32 + 2 * row + 6 + note + 4;
        let r = Rect::new(end - w as i32, more.y - 8 - h as i32, w, h);
        let mut y = r.y + MENU_PAD;
        for t in [Target::Change, Target::End] {
            let inner = w - 2 * MENU_PAD as u32;
            parts
                .targets
                .push((t, Rect::new(r.x + MENU_PAD, y, inner, row)));
            y += row as i32;
        }
        parts.menu = Some(r);
    }
    /// The activity in the room: the page over its bar.
    pub(super) fn room_parts(&self, s: &Session) -> Parts {
        let g = &self.geometry;
        let frame = self.room_frame();
        // `.act-foot`, and what it is below 640 px of the window's width.
        let narrow = g.w <= 640;
        let (top, side, bottom, gap) = if narrow {
            (8, 10, 12, 6)
        } else {
            (12, 20, 18, 8)
        };
        let inner = (PILL as i32).max(self.tool_size().1 + 10);
        let height = top + inner + bottom;
        let y = frame.y + frame.height as i32 - height;
        let foot = Rect::new(frame.x, y, frame.width, height as u32);
        let mid = y + top + inner / 2;
        let mut parts = Parts::new(
            frame,
            Rect::new(
                frame.x + 16,
                frame.y + 12,
                frame.width.saturating_sub(32),
                (y - frame.y - 12).max(0) as u32,
            ),
        );
        // Where the rail is a drawer, the way to it stands first.
        let own = !s.voice();
        let drawer = g.w < 768;
        let mut x = foot.x + side;
        if own && drawer {
            let size = if self.shell.coarse { 44 } else { 32 };
            let at = Rect::new(x, mid - size / 2, size as u32, size as u32);
            parts.targets.push((Target::Rail, at));
            x += size + gap;
        }
        // From the other end: the way out, a line, full screen, back to the
        // window, and GIPHY's mark.
        let host = s.voice() && s.presence.host;
        let end = foot.x + foot.width as i32 - side;
        let out = self.way_out(s, (end, mid), WayOut::new(!narrow, host));
        let leave = out[0].1;
        parts.line = Some(Rect::new(leave.x - 11, mid - 12, 1, 24));
        let plain = self.plain_size();
        let button = |x: i32| Rect::new(x, mid - plain / 2, plain as u32, plain as u32);
        let mut left = leave.x - LINE_SPACE - plain;
        let mut ways = vec![(Target::Full, button(left))];
        if own && !drawer {
            left -= 4 + plain;
            ways.insert(0, (Target::Restore, button(left)));
        }
        let list = self.tools_in(s, left - gap - x, 4);
        let tools = self.tools_width(&list, 4);
        if s.body.giphy() && left - 4 - MARK - x >= tools + 2 * gap {
            left -= 4 + MARK;
            parts.mark = Some((left + 6, mid - page::GIPHY.1 as i32 / 2));
        }
        let space = left - gap - tools - gap - x;
        parts.identity = Self::identity_box(s, (x, mid), space, (true, !narrow));
        x += parts.identity.map_or(0, |r| r.width as i32 + gap);
        let (pill, buttons) = self.tools_pill(&list, (x, mid), 4);
        parts.tools = Some(pill);
        parts.targets.extend(buttons);
        parts.targets.extend(ways);
        parts.targets.extend(out);
        parts.foot = Some(foot);
        self.host_menu(s, frame.x + 8, &mut parts);
        parts
    }

    /// Everything a bar holds: the pill of what it is, the tools, the line
    /// before the way out and GIPHY's mark, owed while GIPHY's pictures show.
    pub(super) fn paint_foot(
        &self,
        s: &mut Surface,
        parts: &Parts,
        session: &Session,
        hover: Option<Target>,
        second: bool,
    ) {
        let tones = &self.appearance.tones;
        for r in [parts.identity, parts.tools].into_iter().flatten() {
            s.rounded(r, 16, tones.surface_pop);
            s.border(r, 16, 1, LINE);
        }
        if let Some(r) = parts.identity {
            let handle = &session.handle;
            self.activity_mark(s, &handle.install, &handle.title, r.x + 8, r.y + 8, 34);
            let (x, end) = (r.x + 52, r.x + r.width as i32 - 13);
            // Narrower than a word, the mark is alone.
            if end - x >= 12 {
                let y = r.y + if second { 8 } else { 15 };
                view::label_face(s, x, y, end, &handle.title, id_face(), INK);
                if second {
                    let line = Self::identity_line(session);
                    view::label(s, x, r.y + 26, end, &line, 12, DIM);
                }
            }
        }
        self.paint_tools(s, parts, session, hover);
        if let Some((x, y)) = parts.mark {
            page::paint_giphy(s, x, y);
        }
        if let Some(r) = parts.line {
            s.fill(r, LINE);
        }
        self.paint_way_out(s, parts, session, hover);
        self.paint_host_menu(s, parts, session, hover);
    }
    fn paint_way_out(
        &self,
        s: &mut Surface,
        parts: &Parts,
        session: &Session,
        hover: Option<Target>,
    ) {
        let at = |t: Target| parts.targets.iter().find(|(k, _)| *k == t).map(|(_, r)| *r);
        let Some(leave) = at(Target::Leave) else {
            return;
        };
        let more = at(Target::More);
        // One pill, and over it a share of the same red under the pointer.
        let soft = self.appearance.tones.danger_soft;
        let side = session.side();
        let red = |a: u8| Color::rgba(soft.r, soft.g, soft.b, a);
        let pill = Rect::new(
            leave.x,
            leave.y,
            leave.width + more.map_or(0, |m| m.width),
            leave.height,
        );
        s.rounded(pill, 14, soft);
        let mut lit = |t: Target, r: Rect, on: bool| {
            let wash = red(if on { 41 } else { 0 });
            let wash = s.ease("activity way out", (side, t), wash, FAST);
            if wash.a > 0 {
                s.with_clip(r, |s| s.rounded(pill, 14, wash));
            }
        };
        lit(Target::Leave, leave, hover == Some(Target::Leave));
        if let Some(m) = more {
            let on = hover == Some(Target::More) || session.menu;
            lit(Target::More, m, on);
            s.border_start(Rect::new(m.x, m.y, 1, m.height), red(77));
            let caret = Rect::new(m.x + (m.width as i32 - 11) / 2, m.y + 16, 12, 12);
            let turn = if session.menu { 180. } else { 0. };
            let turn = s.ease("activity caret", (), turn, BASE.calm(Calm::None));
            s.group(Pose::REST.turned(turn), caret, |s| {
                icon(s, "caretUp", caret.x, caret.y, 12, RED)
            });
        }
        let word = leave_face().width(leave_label(session));
        let named = leave.width >= 12 + 16 + 7 + word;
        let x = leave.x + if named { 14 } else { 12 };
        icon(s, "signout", x, leave.y + 14, 16, RED);
        if named {
            let y = LineBox::centred(13, leave.y, leave.height);
            leave_face().draw(s, x + 23, y, leave_label(session), RED);
        }
        for (t, r) in [(Target::Leave, Some(leave)), (Target::More, more)] {
            if let Some(r) = r.filter(|_| session.rings(t)) {
                self.rail_ring(s, r, 14, 2, false);
            }
        }
    }
    fn paint_host_menu(
        &self,
        s: &mut Surface,
        parts: &Parts,
        session: &Session,
        hover: Option<Target>,
    ) {
        let Some(m) = parts.menu else {
            return;
        };
        let pose = s.play("activity menu", (), &RISE);
        s.group(pose, m, |s| {
            s.shadow(m, 14, 16, 40, Color::rgba(0, 0, 0, 140));
            s.rounded(m, 14, PANEL);
            s.border(m, 14, 1, LINE);
            for (t, r) in &parts.targets {
                let (name, label) = match t {
                    Target::Change => ("game", web!("activities.change")),
                    Target::End => ("stop", web!("activities.endForAll")),
                    _ => continue,
                };
                self.paint_menu_row(s, session, (*t, *r), (name, label), hover == Some(*t));
            }
            let (x, inner) = (m.x + MENU_PAD + 8, m.width - 30);
            let mut y = m.y + MENU_PAD + 2 * self.menu_row_height() as i32 + 6;
            for line in wrap(&Self::handover(session), 12, inner) {
                draw(s, x, y, line, 12, DIM);
                y += 17;
            }
        });
    }
    /// `.qm-more`: a menu's row, its icon and its words, red where it ends
    /// something.
    pub(super) fn paint_menu_row(
        &self,
        s: &mut Surface,
        session: &Session,
        (t, r): (Target, Rect),
        (name, label): (&str, &str),
        hot: bool,
    ) {
        let danger = t == Target::End;
        let (ground, ink) = match (danger, hot) {
            (true, true) => (self.appearance.tones.danger_soft, RED),
            (true, false) => (Color::default(), RED),
            (false, true) => (OVER, INK),
            (false, false) => (Color::default(), BODY),
        };
        let ground = s.ease("activity menu row", t, ground, FAST);
        let ink = s.ease("activity menu row ink", t, ink, FAST);
        s.rounded(r, 10, ground);
        let y = r.y + (r.height as i32 - 15) / 2;
        icon(s, name, r.x + 8, y, 15, if danger { RED } else { DIM });
        draw(
            s,
            r.x + 33,
            LineBox::centred(13, r.y, r.height),
            label,
            13,
            ink,
        );
        if session.rings(t) {
            self.rail_ring(s, r, 10, 2, false);
        }
    }
}

/// The Stop of each device the activity uses.
pub(super) fn stops(s: &Session) -> impl Iterator<Item = Target> {
    let used = s.body.devices().into_iter().filter(|(_, used)| *used);
    used.map(|(device, _)| Target::Stop(device))
}
/// The activity's tools, in the web's order.
pub(super) fn tools(s: &Session) -> Vec<Target> {
    let mut tools = vec![Target::Sound];
    tools.extend(stops(s));
    tools.push(Target::Settings);
    tools
}
