//! How the viewer lies on its page and is drawn, after `.mv-wrap`.
use super::*;
use crate::accessibility::{Snapshot, Target};
use accesskit::{Node, Role};
use stellarr_ui::motion::{Calm, FAST, Keyframes, Pose, STANDARD, Timing};
use stellarr_ui::text::{Face, centred};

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
pub(super) fn places(page: Rect, many: bool) -> Places {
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
    Places {
        bar,
        save: Rect::new(right - 92, page.y + 12, 32, 32),
        close: Rect::new(right - 48, page.y + 12, 32, 32),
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
    /// The buttons in the order Tab takes them.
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
            self.paint_gallery_page(s, g, page);
        });
        self.paint_gallery_menu(s, g);
    }
    fn paint_gallery_page(&self, s: &mut Surface, g: &Gallery, page: Rect) {
        let at = places(page, g.many());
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
                at.room.y + centred(14, at.room.height),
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
            COUNT.draw(s, end, at.bar.y + centred(12, 56), &count, dim);
            end -= 12;
        }
        // A private picture and a video are saved as their message's file is.
        let saved = match &g.video {
            Some(video) => Some(video.file().id.clone()),
            None => g.sealed.as_ref().and_then(|op| op.saves()),
        };
        let note = match saved.and_then(|file| self.save_words(&file)) {
            Some((words, _)) => words,
            None => g.note.into(),
        };
        if !note.is_empty() {
            end -= width(&note, 12) as i32;
            draw(s, end, at.bar.y + centred(12, 56), &note, 12, body);
            end -= 12;
        }
        view::label_face(
            s,
            at.bar.x + 16,
            at.bar.y + centred(14, 56),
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
    /// The viewer for readers: a dialog named for its picture, the picture,
    /// its place in the gallery and the buttons.
    pub(crate) fn accessible_gallery(&self, tree: &mut Snapshot) {
        let Some(g) = &self.images.gallery else {
            return;
        };
        if self.accessible_gallery_menu(tree, g) {
            return;
        }
        let page = self.gallery_page();
        let at = places(page, g.many());
        let name = g.name();
        let mut dialog = Node::new(Role::Dialog);
        dialog.set_label(name);
        tree.plain(Target::Read, page, dialog);
        if let Some((_, whole)) = self.viewed() {
            let mut picture = Node::new(Role::Image);
            picture.set_label(name);
            tree.plain(Target::Read, g.place(at.room, whole), picture);
        }
        if g.many() {
            let mut count = Node::new(Role::Label);
            count.set_value(format!("{} / {}", g.index + 1, g.items.len()));
            tree.plain(Target::Read, at.bar, count);
        }
        for (tool, r) in at.tools(g.saves()) {
            let mut node = Node::new(Role::Button);
            node.set_label(tool.label());
            tree.push(Target::Read, r, node, g.focus == Some(tool));
        }
        if g.video.is_some() {
            self.accessible_clip_screen(tree);
        }
    }
}
