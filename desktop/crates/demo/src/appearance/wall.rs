//! The layer behind the whole app, the web's `WallpaperLayer.tsx`: the
//! account's picture, its stand-in until it is here, and the shade.
use super::*;
use std::cell::RefCell;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use stellarr_client::chat_ops::appearance::Backdrop;
use stellarr_client::images::{Wall, Wallpaper};
use stellarr_client::voice::Picture;
use stellarr_ui::motion::{Calm, Pose, SLOW};
use stellarr_ui::paint::Fit;

/// What lies behind the app, and what was made of it to be drawn.
#[derive(Default)]
pub(crate) struct Layer {
    wall: Wall,
    /// Which wall it is: each picture fades in once.
    serial: u64,
    /// The theme's stand-in with the text it was read from.
    stand_in: RefCell<Option<(Arc<str>, Option<Wallpaper>)>>,
    made: RefCell<Vec<Made>>,
}

/// Where it is drawn. The blur counts in pixels of the screen, so each has
/// a copy of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Place {
    App,
    /// The sample in the appearance pane.
    Sample,
}

/// What a wall is made into a picture for.
#[derive(Clone, Copy)]
struct Look {
    ground: [u8; 3],
    /// The blur in the picture's own pixels.
    sigma: f32,
}
impl Look {
    /// While the window's size changes a picture is made again only once
    /// its blur is visibly another.
    fn near(self, other: Self) -> bool {
        self.ground == other.ground && (self.sigma - other.sigma).abs() <= other.sigma * 0.03
    }
}

/// A picture as it is drawn, made once for all frames that show it so.
struct Made {
    place: Place,
    stand_in: bool,
    /// The textures it takes on the screen, from one copy to the next.
    stream: u64,
    picture: Option<Picture>,
    look: Option<Look>,
    /// The next one, on its way from a thread of its own.
    coming: Option<(Look, Receiver<Option<Picture>>)>,
}

impl Layer {
    /// `wall` blurred by `blur` pixels of the screen where it covers
    /// `area`. Blurring a large picture takes longer than a frame may, so
    /// the last copy, or none, is shown until the next one is made.
    fn made(
        &self,
        s: &mut Surface,
        (place, area): (Place, Rect),
        (wall, stand_in): (&Wallpaper, bool),
        ground: [u8; 3],
        blur: f32,
    ) -> Option<Picture> {
        let (w, h) = wall.size();
        let cover = (area.width as f32 / w as f32).max(area.height as f32 / h as f32);
        let clear = wall.clear();
        let look = Look {
            ground: if clear { ground } else { [0; 3] },
            sigma: blur / cover,
        };
        let mut made = self.made.borrow_mut();
        let kept = (made.iter()).position(|m| (m.place, m.stand_in) == (place, stand_in));
        let i = kept.unwrap_or(made.len());
        if kept.is_none() {
            made.push(Made {
                place,
                stand_in,
                stream: Picture::stream_id(),
                picture: None,
                look: None,
                coming: None,
            })
        }
        let m = &mut made[i];
        let now = s.now();
        if let Some((look, picture)) = &m.coming {
            match picture.try_recv() {
                Err(TryRecvError::Empty) => {}
                done => {
                    m.look = Some(*look);
                    m.picture = done.ok().flatten();
                    m.coming = None
                }
            }
        }
        if m.look.is_none_or(|made| !made.near(look)) {
            // Without a clock a surface shows everything at rest, a
            // stand-in is small, and an opaque picture is there as it is.
            let ready = look.sigma <= 0. && !clear;
            if now.is_none() || stand_in || ready {
                m.look = Some(look);
                m.picture = wall.shown(look.ground, look.sigma, m.stream);
                m.coming = None
            } else if m.coming.is_none() {
                let (tx, rx) = channel();
                let (wall, stream) = (wall.clone(), m.stream);
                std::thread::spawn(move || {
                    let _ = tx.send(wall.shown(look.ground, look.sigma, stream));
                });
                m.coming = Some((look, rx))
            }
        }
        if let (Some(now), Some(_)) = (now, &m.coming) {
            s.wake(now)
        }
        m.picture.clone()
    }
}

/// `picture` over all of `area` and `grown` beyond it: blurring fades the
/// edges on the web, and neither lets them be seen.
fn cover(s: &mut Surface, area: Rect, picture: &Picture, grown: f32) {
    let more = |side: u32| (side as f32 * (grown - 1.) / 2.).ceil() as u32;
    let (x, y) = (more(area.width), more(area.height));
    let r = Rect::new(
        area.x - x as i32,
        area.y - y as i32,
        area.width + 2 * x,
        area.height + 2 * y,
    );
    crate::shell::video(s, r, picture, Fit::Cover, 0);
}

impl ChatScene {
    pub fn set_wallpaper(&mut self, wall: Wall) {
        let layer = &mut self.images.wallpaper;
        layer.wall = wall;
        layer.serial += 1;
        layer.made.get_mut().clear();
    }
    /// How the theme shows the wallpaper, while there is one to show. Until
    /// it is known whether there is, the stand-in holds its place.
    fn shown_wallpaper(&self) -> Option<&Backdrop> {
        let theme = &self.appearance.current;
        let sharing = |v: &stellarr_client::voice::Controller| {
            v.source() == Some(stellarr_client::voice::Source::Screen)
        };
        if theme.high
            || matches!(self.images.wallpaper.wall, Wall::None)
            || self.voice.as_ref().is_some_and(sharing)
        {
            return None;
        }
        theme.wallpaper.as_ref()
    }
    /// A wallpaper lies behind the app, and what stands on it lets it
    /// through.
    pub(crate) fn wallpapered(&self) -> bool {
        self.shown_wallpaper().is_some()
    }
    /// The picture over all of `area` under the theme's shade.
    fn paint_wall(&self, s: &mut Surface, area: Rect, place: Place) {
        let Some(shown) = self.shown_wallpaper() else {
            return;
        };
        if area.width == 0 || area.height == 0 {
            return;
        }
        let canvas = self.solid(CANVAS);
        if shown.shade < 100 {
            s.with_clip(area, |s| {
                self.paint_picture(s, (place, area), shown, [canvas.r, canvas.g, canvas.b])
            })
        }
        let shade = (u32::from(shown.shade) * 255 / 100) as u8;
        s.fill(area, crate::shell::fade(canvas, shade))
    }
    fn paint_picture(&self, s: &mut Surface, at: (Place, Rect), shown: &Backdrop, ground: [u8; 3]) {
        let layer = &self.images.wallpaper;
        let (place, area) = at;
        let blur = f32::from(shown.blur);
        let here = match &layer.wall {
            Wall::Here(wall) => layer.made(s, at, (wall, false), ground, blur),
            _ => None,
        };
        // .wallpaper-picture: it fades in over the stand-in once loaded.
        let seen = here.as_ref().map_or(0., |_| {
            let key = (layer.serial, place);
            s.ease_in("wallpaper", key, 0., 1., SLOW.calm(Calm::None))
        });
        if seen < 1.
            && let Some(text) = &shown.placeholder
        {
            let mut kept = layer.stand_in.borrow_mut();
            if kept.as_ref().is_none_or(|(of, _)| of != text) {
                *kept = Some((text.clone(), Wallpaper::stand_in(text)));
                (layer.made.borrow_mut()).retain(|m| !m.stand_in);
            }
            if let Some((_, Some(wall))) = &*kept
                && let Some(picture) = layer.made(s, at, (wall, true), ground, 32.)
            {
                cover(s, area, &picture, 1.15);
            }
        }
        if let Some(picture) = here {
            s.group(Pose::faded(seen), area, |s| {
                cover(s, area, &picture, 1. + blur / 120.)
            });
        }
    }
    /// The theme's own value of a colour, to make a see-through one of it.
    fn solid(&self, color: Color) -> Color {
        let i = match color {
            CANVAS => 13,
            PANEL => 1,
            _ => 0,
        };
        self.appearance.colors[i]
    }
    /// What the whole app stands on: the room's colour, or the wallpaper
    /// with the room on it from `left` on.
    pub(crate) fn paint_ground(&self, s: &mut Surface, left: i32, right: i32) {
        if !self.wallpapered() {
            return s.clear(ROOM);
        }
        let (w, h) = (self.geometry.w, self.geometry.h);
        s.clear(CANVAS);
        self.paint_wall(s, Rect::new(0, 0, w, h), Place::App);
        let room = Rect::new(left, 0, (right - left).max(0) as u32, h);
        self.surface(s, room, ROOM);
    }
    /// One of the app's structural surfaces (wallpaper.css): the servers'
    /// column in CANVAS, the columns beside the room in PANEL and the room
    /// in ROOM. A wallpaper shows through them. What floats over the app, a
    /// drawer too, keeps its solid colour.
    pub(crate) fn surface(&self, s: &mut Surface, r: Rect, color: Color) {
        if !self.wallpapered() {
            s.fill(r, color)
        } else if color != CANVAS {
            s.fill(r, crate::shell::fade(self.solid(color), 153))
        }
    }
    /// The wallpaper under its shade in a box of its own, if there is one.
    pub(crate) fn wallpaper_sample(&self, s: &mut Surface, area: Rect) -> bool {
        self.paint_wall(s, area, Place::Sample);
        self.wallpapered()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_ui::motion::Reduce;

    /// White and unshaded, it lights what stands on it by exactly what the
    /// web's surfaces let through (wallpaper.css); drawers let nothing.
    #[test]
    fn a_wallpaper_lies_behind_the_app_and_not_behind_drawers() {
        let white = || Wall::Here(Wallpaper::new(4, 4, vec![255; 64]).unwrap());
        let start = |w: u32| {
            let mut c = ChatScene::connected(w, 800, "Test".into(), "Ja".into(), vec!["a".into()]);
            let look = c.appearance.current.wallpaper.get_or_insert_default();
            (look.shade, look.blur) = (0, 0);
            c.set_wallpaper(white());
            c
        };
        let at = |c: &ChatScene, (x, y): (u32, u32)| {
            let mut s = Surface::new(c.geometry.w, 800);
            c.draw(&mut s);
            let i = ((y * c.geometry.w + x) * 4) as usize;
            [0, 1, 2].map(|k| s.pixels()[i + k])
        };
        let over = |c: &ChatScene, under: [u8; 3], role: usize| {
            let color = c.appearance.colors[role];
            let mut k = 0;
            [color.r, color.g, color.b].map(|v| {
                k += 1;
                (f32::from(under[k - 1]) * 0.4 + f32::from(v) * 0.6).round() as i32
            })
        };
        let near = |is: [u8; 3], want: [i32; 3]| {
            let apart = |k: usize| (i32::from(is[k]) - want[k]).abs();
            assert!((0..3).all(|k| apart(k) <= 2), "{is:?} is not {want:?}");
        };
        let mut c = start(1280);
        let light = [255; 3];
        let (servers, rail, room, people) = ((6, 500), (200, 600), (640, 300), (1270, 700));
        near(at(&c, servers), [255; 3]);
        near(at(&c, rail), over(&c, light, 1));
        near(at(&c, room), over(&c, light, 0));
        near(at(&c, people), over(&c, light, 1));
        // A docked panel stands on the room, as the web's grid nests them.
        c.open_channel_panel(1);
        let r = c.panel_rect();
        let panel = (r.x as u32 + 40, 700);
        let under = over(&c, light, 0).map(|v| v as u8);
        near(at(&c, panel), over(&c, under, 1));
        // The shade is the canvas over the picture.
        c.close_channel_panel();
        c.wallpaper_shaded(100);
        let canvas = c.appearance.colors[13];
        near(
            at(&c, servers),
            [canvas.r, canvas.g, canvas.b].map(i32::from),
        );
        // Both drawers of a narrow window keep their own colour.
        let mut c = start(680);
        let solid = c.appearance.colors[1];
        let solid = [solid.r, solid.g, solid.b].map(i32::from);
        c.activate(Control::Menu);
        near(at(&c, rail), solid);
        c.show_roster(true);
        near(at(&c, (670, 700)), solid);
    }
    /// A picture of the window's own size.
    fn window(blur: u8) -> ChatScene {
        let mut c = ChatScene::connected(640, 400, "T".into(), "J".into(), vec!["a".into()]);
        let look = c.appearance.current.wallpaper.get_or_insert_default();
        (look.shade, look.blur) = (0, blur);
        let light = Wallpaper::new(640, 400, vec![255; 640 * 400 * 4]);
        c.set_wallpaper(Wall::Here(light.unwrap()));
        c
    }
    fn picture(c: &ChatScene, place: Place, area: Rect) -> Picture {
        let mut s = Surface::recorder(640, 400);
        s.reset();
        c.paint_wall(&mut s, area, place);
        assert_eq!(s.videos().len(), 1);
        let made = c.images.wallpaper.made.borrow();
        let m = made.iter().find(|m| m.place == place && !m.stand_in);
        let picture = m.unwrap().picture.clone().unwrap();
        assert_eq!(s.videos()[0].frame.serial, picture.serial());
        picture
    }
    #[test]
    fn a_blur_is_made_once_and_again_only_for_another_look() {
        let mut c = window(12);
        let window = Rect::new(0, 0, 640, 400);
        let first = picture(&c, Place::App, window);
        assert_eq!(picture(&c, Place::App, window), first);
        // A window a little wider shows the same copy, a much wider one its
        // own, on the same textures.
        assert_eq!(picture(&c, Place::App, Rect::new(0, 0, 650, 400)), first);
        let wide = picture(&c, Place::App, Rect::new(0, 0, 1280, 400));
        assert!(wide != first && wide.stream() == first.stream());
        // The sample beside it has a copy and textures of its own.
        let sample = picture(&c, Place::Sample, Rect::new(0, 0, 300, 82));
        assert_ne!(sample.stream(), wide.stream());
        assert_eq!(picture(&c, Place::App, Rect::new(0, 0, 1280, 400)), wide);
        c.appearance.current.wallpaper.as_mut().unwrap().blur = 0;
        let clear = picture(&c, Place::App, window);
        assert_eq!((clear.width(), clear.height()), (640, 400));
        assert_eq!(picture(&c, Place::Sample, window), clear);
    }
    /// The app drawn at its clock, frame by frame.
    struct Frames(Surface, u64);
    impl Frames {
        fn new() -> Self {
            Self(Surface::recorder(640, 400), 0)
        }
        /// The blur and the picture the next one shows.
        fn next(&mut self, c: &ChatScene) -> (Option<f32>, Option<Picture>) {
            self.1 += 16;
            self.0.frame(self.1, Reduce::Off);
            self.0.reset();
            c.paint_wall(&mut self.0, Rect::new(0, 0, 640, 400), Place::App);
            let made = c.images.wallpaper.made.borrow();
            let m = &made[0];
            let again = self.0.next_frame() == Some(self.1);
            assert!(m.coming.is_none() || again, "nothing asks for the copy");
            (m.look.map(|l| l.sigma), m.picture.clone())
        }
        /// The first picture blurred by `sigma`.
        fn until(&mut self, c: &ChatScene, sigma: f32) -> Picture {
            for _ in 0..5000 {
                if let (Some(is), Some(picture)) = self.next(c)
                    && is == sigma
                {
                    return picture;
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            panic!("the copy never came")
        }
    }
    fn blur(c: &mut ChatScene, blur: u8) {
        c.appearance.current.wallpaper.as_mut().unwrap().blur = blur;
    }
    /// The window goes on drawing while a copy is made, and shows the last
    /// one until then.
    #[test]
    fn a_blur_is_made_beside_the_window() {
        let (mut c, mut frames) = (window(12), Frames::new());
        let first = frames.until(&c, 12.);
        blur(&mut c, 24);
        let second = frames.until(&c, 24.);
        assert!(first != second && first.stream() == second.stream());
        // Nothing to blur is there at once.
        blur(&mut c, 0);
        assert_eq!(frames.next(&c).0, Some(0.));
    }
    /// The last copy stays for another blur and other colours, and goes with
    /// its picture: neither it nor one still being made shows again.
    #[test]
    fn another_wallpaper_takes_the_last_copy_away() {
        let (mut c, mut frames) = (window(12), Frames::new());
        let light = frames.until(&c, 12.);
        c.apply_theme(Theme {
            preset: 3,
            ..c.appearance.current.clone()
        });
        assert_eq!(frames.next(&c), (Some(12.), Some(light)));
        blur(&mut c, 24);
        frames.next(&c);
        let dark = [0, 0, 0, 255].repeat(640 * 400);
        c.set_wallpaper(Wall::Here(Wallpaper::new(640, 400, dark).unwrap()));
        let (_, at_once) = frames.next(&c);
        assert!(at_once.is_none_or(|p| p.planes()[0][0] == 16));
        assert_eq!(frames.until(&c, 24.).planes()[0][0], 16);
        // Neither does it while the next one is still on its way.
        c.set_wallpaper(Wall::Awaited);
        frames.0.frame(frames.1 + 16, Reduce::Off);
        frames.0.reset();
        c.paint_wall(&mut frames.0, Rect::new(0, 0, 640, 400), Place::App);
        assert!(frames.0.videos().is_empty());
    }
    #[test]
    fn another_server_leaves_the_wallpaper_as_it_stands() {
        let mut old = window(12);
        let area = Rect::new(0, 0, 640, 400);
        let before = picture(&old, Place::App, area);
        let mut new = ChatScene::connected(640, 400, "N".into(), "J".into(), vec!["a".into()]);
        new.adopt_theme(&mut old);
        assert_eq!(picture(&new, Place::App, area), before);
    }
    #[test]
    fn a_stand_in_holds_the_place_until_the_picture_has_faded_in() {
        let mut c = window(0);
        let look = c.appearance.current.wallpaper.as_mut().unwrap();
        look.placeholder = Some("KaVyTs7u4u7u7u7u7O7u8t48S7u81i7S7u4=".into());
        let window = Rect::new(0, 0, 640, 400);
        let mut s = Surface::recorder(640, 400);
        let mut frame = |c: &ChatScene, now: u64| {
            s.frame(now, Reduce::Off);
            s.reset();
            c.paint_wall(&mut s, window, Place::App);
            (s.videos().len(), s.layers().len())
        };
        // Nothing is known of the account yet, then its picture is loading.
        c.set_wallpaper(Wall::Awaited);
        assert!(c.wallpapered());
        assert_eq!(frame(&c, 0), (1, 0));
        let rgba = vec![255; 4 * 4 * 4];
        c.set_wallpaper(Wall::Here(Wallpaper::new(4, 4, rgba).unwrap()));
        assert_eq!(frame(&c, 1000), (1, 0));
        assert_eq!(frame(&c, 1100), (2, 1));
        assert_eq!(frame(&c, 1300), (1, 0));
        // An account without a picture has nothing behind the app.
        c.set_wallpaper(Wall::None);
        assert!(!c.wallpapered());
        assert_eq!(frame(&c, 1400), (0, 0));
    }
}
