//! How the viewer lies on its page and is drawn, after `.mv-wrap`.
use super::*;
use crate::accessibility::{Snapshot, Target};
use crate::chat_ops::saves::stop_words;
use crate::controls;
use accesskit::{Live, Node, Role};
use stellarr_ui::motion::{Calm, FAST, Keyframes, Pose, STANDARD, Timing};
use stellarr_ui::text::{Face, LineBox};

/// `viewIn`: the page comes up 6 px out of nothing.
const VIEW_IN: Keyframes<Pose> = Keyframes::new(
    140,
    STANDARD,
    Pose::REST,
    &[(0., Pose::faded(0.).moved(0., 6.)), (1., Pose::REST)],
);
/// `oklch(0.08 0 0)`, in both schemes.
const PAGE: Color = rgb(2, 2, 2);
const NAME: Face = Face::new(14, 550);
const COUNT: Face = Face::regular(12).tabular();

/// The viewer's parts on its page. The rules under 768 px follow the window.
pub(super) struct Places {
    pub(super) bar: Rect,
    pub(super) save: Rect,
    pub(super) close: Rect,
    /// `.mv-stage`: a press on what the picture leaves of it closes the
    /// viewer.
    pub(super) stage: Rect,
    /// The stage without its padding, which the picture fits.
    pub(super) room: Rect,
    /// The arrows, where there is more than one picture.
    pub(super) around: Option<(Rect, Rect)>,
}
pub(super) fn places(screen: controls::Screen, many: bool) -> Places {
    let page = Rect::new(0, 0, screen.w, screen.h);
    let (side, foot, inset) = if page.width < 768 {
        (8, 16, 4)
    } else {
        (16, 24, 16)
    };
    let right = page.x + page.width as i32;
    let bar = Rect::new(page.x, page.y, page.width, 56);
    let stage = Rect::new(
        page.x,
        page.y + 56,
        page.width,
        page.height.saturating_sub(56),
    );
    let y = stage.y + (stage.height as i32 - 44) / 2;
    // The two at the bar's end, 12 px apart.
    let small = screen.button(32);
    let tool = |from: i32| {
        let top = page.y + (56 - small as i32) / 2;
        Rect::new(right - from, top, small, small)
    };
    Places {
        bar,
        save: tool(28 + 2 * small as i32),
        close: tool(16 + small as i32),
        stage,
        room: Rect::new(
            stage.x + side,
            stage.y,
            stage.width.saturating_sub(2 * side as u32),
            stage.height.saturating_sub(foot),
        ),
        around: many.then(|| {
            (
                Rect::new(page.x + inset, y, 44, 44),
                Rect::new(right - inset - 44, y, 44, 44),
            )
        }),
    }
}
impl Places {
    /// The buttons in the order a reader finds them.
    pub(super) fn tools(&self, saves: bool) -> Vec<(Tool, Rect)> {
        let mut list = vec![];
        if saves {
            list.push((Tool::Save, self.save))
        }
        list.push((Tool::Close, self.close));
        if let Some((prev, next)) = self.around {
            list.extend([(Tool::Prev, prev), (Tool::Next, next)])
        }
        list
    }
}
impl ChatScene {
    /// The viewer's entrance; None while it is closed.
    pub(crate) fn gallery_pose(&self, s: &mut Surface) -> Option<Pose> {
        let g = self.images.gallery.as_ref()?;
        Some(s.play("viewer", g.opening, &VIEW_IN))
    }
    pub(crate) fn paint_gallery(&self, s: &mut Surface, pose: Pose) {
        let Some(g) = &self.images.gallery else {
            return;
        };
        let page = self.gallery_page();
        s.group(pose, page, |s| {
            s.fill(page, PAGE);
            self.paint_gallery_page(s, g);
        });
        self.paint_gallery_menu(s, g);
    }
    fn paint_gallery_page(&self, s: &mut Surface, g: &Gallery) {
        let at = places(self.screen(), g.many());
        // The page is black under a light theme too, whose own text would
        // not be read on it: `--on-veil` and `--on-veil-muted` are.
        let (ink, body, dim) = if self.appearance.light() {
            (rgb(242, 242, 242), rgb(196, 196, 196), rgb(196, 196, 196))
        } else {
            (INK, BODY, DIM)
        };
        // The picture first: larger than its place it runs under the arrows.
        if g.video.is_some() {
            self.paint_clip_screen(s);
        } else if let Some((picture, whole)) = self.viewed() {
            let mut r = g.place(at.room, whole);
            r.x += self.gallery_swipe(s, g);
            s.with_clip(at.stage, |s| {
                s.kept_cover(r, picture, 10);
            });
        } else if g.failed {
            let text = tr!(
                "Obraz niedostępny",
                "Image unavailable",
                "Bild nicht verfügbar"
            );
            let x = at.room.x + (at.room.width as i32 - width(text, 14) as i32) / 2;
            draw(
                s,
                x,
                LineBox::centred(14, at.room.y, at.room.height),
                text,
                14,
                body,
            );
        }
        let tools = at.tools(g.saves());
        let mut end = tools[0].1.x - 12;
        if g.many() {
            let count = format!("{} / {}", g.index + 1, g.items.len());
            end -= COUNT.width(&count) as i32;
            COUNT.draw(s, end, LineBox::centred(12, at.bar.y, 56), &count, dim);
            end -= 12;
        }
        let note = self.gallery_note(g);
        if !note.is_empty() {
            end -= width(&note, 12) as i32;
            draw(s, end, LineBox::centred(12, at.bar.y, 56), &note, 12, body);
            end -= 12;
        }
        view::label_face(
            s,
            at.bar.x + 16,
            LineBox::centred(14, at.bar.y, 56),
            end,
            g.name(),
            NAME,
            ink,
        );
        for (tool, r) in tools {
            let hot = g.menu.is_none() && self.pointer.is_some_and(|(x, y)| r.contains(x, y));
            let white = |alpha| Color::rgba(255, 255, 255, alpha);
            // `.mv-nav` and the quiet buttons of the bar.
            let (icon, size, radius, rest, lit, color) = match tool {
                Tool::Save if self.gallery_saves(g) => ("x", 16, 6, 0, 26, body),
                Tool::Save => ("download", 16, 6, 0, 26, body),
                Tool::Close => ("x", 18, 6, 0, 26, body),
                Tool::Prev => ("prev", 20, 22, 20, 41, ink),
                Tool::Next => ("next", 20, 22, 20, 41, ink),
            };
            let id = (g.opening, tool);
            let ground = white(if hot { lit } else { rest });
            let ground = s.ease("viewer tool ground", id, ground, FAST);
            s.rounded(r, radius, ground);
            let color = s.ease("viewer tool", id, if hot { ink } else { color }, FAST);
            let inset = (r.width as i32 - size as i32) / 2;
            stellarr_ui::icons::draw(s, icon, r.x + inset, r.y + inset, size, color);
            if g.focus == Some(tool) {
                self.rail_ring(s, r, radius, 2, false)
            }
        }
    }
    /// How far the picture is from its place: with the finger that swipes,
    /// then back in 160 ms. The next picture starts in its place.
    fn gallery_swipe(&self, s: &mut Surface, g: &Gallery) -> i32 {
        let (x, ms) = match g.held {
            Some(Held::Swipe {
                along: Some(true),
                dx,
                ..
            }) => (dx.clamp(-SWIPE_FOLLOW, SWIPE_FOLLOW), 0),
            Some(Held::Swipe { .. }) => (0, 0),
            _ => (0, 160),
        };
        let settle = Timing::new(ms, STANDARD).calm(Calm::None);
        s.ease("viewer swipe", (g.opening, g.index), x as f32, settle)
            .round() as i32
    }
    /// How saving what is on show went. A private picture and a video are
    /// saved as their message's file is.
    fn gallery_note(&self, g: &Gallery) -> String {
        match g.saved().and_then(|file| self.save_words(&file)) {
            Some((words, _)) => words,
            None => g.note.into(),
        }
    }
    /// Whether what is on show is on its way, so that its button gives it up.
    fn gallery_saves(&self, g: &Gallery) -> bool {
        g.saved().is_some_and(|file| self.save_runs(&file))
    }
    /// The viewer for readers, in the order of the web's page: a dialog under
    /// its picture's name, the place in the gallery, which is told as it
    /// changes, and the picture between the arrows.
    pub(crate) fn accessible_gallery(&self, tree: &mut Snapshot) {
        let Some(g) = &self.images.gallery else {
            return;
        };
        if self.accessible_gallery_menu(tree, g) {
            return;
        }
        let page = self.gallery_page();
        let at = places(self.screen(), g.many());
        let name = g.name();
        let mut dialog = Node::new(Role::Dialog);
        dialog.set_label(name);
        dialog.set_modal();
        tree.plain(Target::Read, page, dialog);
        tree.enter();
        let mut title = Node::new(Role::Heading);
        title.set_level(2);
        title.set_label(name);
        tree.plain(Target::Read, at.bar, title);
        if g.many() {
            let count = format!("{} / {}", g.index + 1, g.items.len());
            tree.notice(at.bar, &count, Live::Polite);
        }
        let note = self.gallery_note(g);
        if !note.is_empty() {
            tree.notice(at.bar, &note, Live::Polite);
        }
        let mut picture = self.viewed().map(|(_, whole)| {
            let mut node = Node::new(Role::Image);
            node.set_label(name);
            (g.place(at.room, whole), node)
        });
        let tools = at.tools(g.saves());
        let after = tools.len();
        for (k, (tool, r)) in tools.into_iter().enumerate() {
            if tool == Tool::Next
                && let Some((r, node)) = picture.take()
            {
                tree.plain(Target::Read, r, node);
            }
            let focused = g.focus == Some(tool);
            let name = match tool {
                Tool::Save if self.gallery_saves(g) => stop_words(),
                _ => tool.label(),
            };
            let node = tree.control(Target::Viewer(k), r, Role::Button, name, focused);
            if tool == Tool::Save && g.saving {
                node.set_busy();
            }
        }
        if let Some((r, node)) = picture {
            tree.plain(Target::Read, r, node);
        }
        if g.video.is_some() {
            self.accessible_clip_screen(tree, after);
        }
    }
    /// Puts the keyboard on control `k` of the picture or the video over the
    /// whole window, or on entry `k` of the picture's menu.
    pub(crate) fn focus_viewer(&mut self, k: usize) -> bool {
        if self.player_full() {
            return self.focus_full_player();
        }
        if self.clip_viewer_open() {
            return self.focus_clip_screen(k);
        }
        let screen = self.screen();
        let Some(g) = &mut self.images.gallery else {
            return false;
        };
        let entries = g.entries().len();
        if let Some(menu) = &mut g.menu {
            if k < entries {
                menu.cursor = k;
            }
            return k < entries;
        }
        let tools = places(screen, g.many()).tools(g.saves());
        g.focus = tools.get(k).map(|(tool, _)| *tool);
        if let Some(video) = &mut g.video {
            video.focus = None;
        }
        g.focus.is_some() || self.focus_clip_screen(k.saturating_sub(tools.len()))
    }
}
