//! The call's bar under the stage, as the web's `VoiceControlBar`: the
//! microphone, sound and camera share the first group, the screen and
//! activities the second, then the soundboard and hang up. Each caret opens
//! its quality panel. The view's own controls stand at the right end, as
//! the web's `vc-side`: cinema, full screen and the call's own window. At
//! 920 px and below the carets, the soundboard, cinema and full screen give
//! way to More, as the web's compact bar, and the own window is not offered.
use super::*;
use stellarr_client::voice::Controller;
use stellarr_ui::icons::draw as icon;

type Button = (Control, Rect, &'static str);
const HANG: Color = rgb(171, 48, 62);
const DANGER_SOFT: Color = Color::rgba(255, 131, 136, 40);
const COMPACT: u32 = 920;

/// Whether the bar draws this stage control itself.
pub(super) fn bar_control(c: Control) -> bool {
    matches!(
        c,
        MicToggle
            | SoundToggle
            | Camera
            | StopCamera
            | PublishCamera
            | Share
            | StopScreen
            | Tune(24 | 26, true)
            | Hangup
            | Control::Call(_)
    )
}

impl ChatScene {
    /// The view's own controls at the bar's right end, ending at `end`, as
    /// the web's `vc-side`: cinema while an activity has the stage, full
    /// screen, and the call's own window where the call can have one.
    /// None at 920 px and below, where the web keeps them in More.
    pub(super) fn bar_side(&self, r: Rect, cinema: bool, end: i32) -> Vec<Button> {
        if r.width <= COMPACT {
            return vec![];
        }
        let mut side = vec![];
        if cinema {
            let on = self.shell.stage.activity.as_ref().is_some_and(|a| a.cinema);
            side.push((
                Cinema,
                if on {
                    web!("voiceBar.cinemaExit")
                } else {
                    web!("voiceBar.cinema")
                },
            ));
        }
        side.push((
            FullStage,
            if self.shell.stage_full {
                web!("voiceBar.fullscreenExit")
            } else {
                web!("voiceBar.fullscreen")
            },
        ));
        if self.can_pop_out() {
            side.push((PopOut, web!("voiceBar.popOut")));
        }
        let size = if self.shell.coarse { 44 } else { 40 };
        let bar = self.call_bar_height(r);
        let y = r.y + r.height as i32 - 10 - bar as i32 + (bar as i32 - size as i32) / 2;
        let mut x = end - (side.len() as i32 * (size as i32 + 4) - 4);
        side.into_iter()
            .map(|(c, title)| {
                let b = (c, Rect::new(x, y, size, size), title);
                x += size as i32 + 4;
                b
            })
            .collect()
    }
    /// Paints a view control as the web's plain bar button: no fill until
    /// the pointer is over it, lit while it is on.
    pub(super) fn paint_side(&self, s: &mut Surface, c: Control, b: Rect, hot: bool) {
        let on = match c {
            Cinema => self.shell.stage.activity.as_ref().is_some_and(|a| a.cinema),
            FullStage => self.shell.stage_full,
            _ => false,
        };
        let (glyph, size) = match c {
            Cinema if on => ("cinemaOff", 21),
            Cinema => ("cinema", 18),
            FullStage if on => ("collapse", 18),
            FullStage => ("expand", 18),
            _ => ("popout", 18),
        };
        if on || hot {
            s.rounded(b, 12, OVER);
        }
        let fg = if on {
            LILAC
        } else if hot {
            INK
        } else {
            DIM
        };
        let (x, y) = (
            b.x + (b.width as i32 - size) / 2,
            b.y + (b.height as i32 - size) / 2,
        );
        icon(s, glyph, x, y, size as u32, fg);
        if self.shell.media_focus == Some(c) {
            s.border(b, 12, 1, LILAC);
        }
    }
    fn bar_groups(&self, v: &Controller, compact: bool) -> Vec<Vec<(Control, &'static str)>> {
        let caret = |m: Menu| (Control::Call(Call::Menu(m)), m.label());
        let mut say = vec![(
            MicToggle,
            if v.muted {
                web!("voiceBar.unmute")
            } else {
                web!("voiceBar.mute")
            },
        )];
        if !compact {
            say.push(caret(Menu::Mic));
        }
        say.push((
            SoundToggle,
            if v.deaf {
                web!("shell.unmuteSound")
            } else {
                web!("shell.muteSound")
            },
        ));
        if v.camera() {
            if v.preview_only() && v.preview.is_some() {
                say.push((
                    PublishCamera,
                    tr!("Nadaj obraz", "Start video", "Video starten"),
                ))
            }
            say.push((StopCamera, web!("voiceBar.cameraStop")));
        } else {
            say.push((
                Camera,
                tr!("Podgląd kamery", "Camera preview", "Kameravorschau"),
            ))
        }
        if !compact {
            say.push(caret(Menu::Camera));
        }
        let mut show = vec![];
        if v.sharing() {
            show.push((StopScreen, web!("shell.stopSharing")))
        } else if v.can_share_screen() && !self.social.private_fields() {
            show.push((Share, web!("voiceBar.shareScreen")))
        }
        if !compact && !show.is_empty() {
            show.push(caret(Menu::Screen));
        }
        let server = v.direct().is_none() && self.live.is_some() && !self.social.open;
        // Inside an activity the way to another is its host's menu.
        if server && self.shell.stage.activity.is_none() {
            show.push((Tune(26, true), web!("activities.title")))
        }
        let mut groups = vec![say, show];
        if compact {
            groups.push(vec![caret(Menu::More)]);
        } else if server {
            groups.push(vec![(Tune(24, true), web!("voice.soundboard"))]);
        }
        groups.push(vec![(Hangup, web!("voiceBar.disconnect"))]);
        groups.retain(|g| !g.is_empty());
        groups
    }
    /// The bar's button width, button height, padding and gap between groups
    /// on a stage this wide. A finger gets 44 px targets, carets included, as
    /// the web's coarse rule.
    fn bar_metrics(&self, r: Rect) -> (u32, u32, u32, u32) {
        match (self.shell.coarse, r.width <= 540) {
            (true, true) => (44, 44, 3, 4),
            (true, false) => (44, 44, 4, 10),
            (false, true) => (32, 32, 3, 4),
            (false, false) => (44, 40, 4, 10),
        }
    }
    /// The bar's height, which the stage keeps clear under its tiles and hint.
    pub(super) fn call_bar_height(&self, r: Rect) -> u32 {
        let (_, tall, pad, _) = self.bar_metrics(r);
        tall + 2 * pad + 2
    }
    /// The bar's controls, the pills its two groups sit in, and its height.
    pub(super) fn bar_layout(&self, v: &Controller, r: Rect) -> (Vec<Button>, Vec<Rect>, u32) {
        let compact = r.width <= COMPACT;
        let narrow = r.width <= 540;
        let coarse = self.shell.coarse;
        let (button, tall, pad, gap) = self.bar_metrics(r);
        let size = self.call_bar_height(r);
        let groups = self.bar_groups(v, compact);
        let widths: Vec<Vec<u32>> = groups
            .iter()
            .map(|g| {
                g.iter()
                    .map(|(c, _)| match c {
                        Control::Call(Call::Menu(Menu::More)) => button,
                        Control::Call(_) if coarse => 44,
                        Control::Call(_) => 22,
                        Hangup if narrow => 48,
                        Hangup if compact => 56,
                        Hangup => 72,
                        _ => button,
                    })
                    .collect()
            })
            .collect();
        let pill =
            |g: &[(Control, &str)]| g.len() > 1 || matches!(g[0].0, MicToggle | Share | StopScreen);
        let mut fixed = gap * (groups.len() as u32 - 1);
        let mut flex = 0;
        for (g, w) in groups.iter().zip(&widths) {
            if pill(g) {
                fixed += 2 * pad + 2 + 2 * (g.len() as u32 - 1);
            }
            for (c, w) in g.iter().zip(w) {
                if c.0 == Hangup { fixed += w } else { flex += w }
            }
        }
        let room = r.width.saturating_sub(16);
        let scale = |w: u32| {
            if fixed + flex <= room {
                w
            } else {
                w * room.saturating_sub(fixed) / flex.max(1)
            }
        };
        let total = fixed
            + groups
                .iter()
                .zip(&widths)
                .flat_map(|(g, w)| g.iter().zip(w))
                .map(|(c, w)| if c.0 == Hangup { 0 } else { scale(*w) })
                .sum::<u32>();
        let top = r.y + r.height as i32 - 10 - size as i32;
        let mut x = r.x + (r.width.saturating_sub(total) / 2) as i32;
        let (mut list, mut pills) = (vec![], vec![]);
        for (g, w) in groups.into_iter().zip(widths) {
            let boxed = pill(&g);
            let start = x;
            if boxed {
                x += pad as i32 + 1;
            }
            for ((c, title), w) in g.into_iter().zip(w) {
                let w = if c == Hangup { w } else { scale(w) };
                let (y, h) = if c == Hangup {
                    (top + 1, size - 2)
                } else {
                    (top + (size - tall) as i32 / 2, tall)
                };
                list.push((c, Rect::new(x, y, w, h), title));
                x += w as i32 + if boxed { 2 } else { 0 };
            }
            if boxed {
                x += pad as i32 + 1 - 2;
                pills.push(Rect::new(start, top, (x - start) as u32, size));
            }
            x += gap as i32;
        }
        (list, pills, size)
    }
    /// The open panel's rows, which go before the stage's tiles so they take
    /// the pointer first, and the bar's controls.
    pub(super) fn call_bar(&self, v: &Controller, r: Rect) -> (Vec<Button>, Vec<Button>) {
        (self.pop_buttons(), self.bar_layout(v, r).0)
    }
    pub(super) fn paint_call_bar(&self, s: &mut Surface, v: &Controller) {
        let (bar, pills, _) = self.bar_layout(v, self.stage_rect());
        let narrow = self.stage_rect().width <= 540;
        let radius = if narrow { 9 } else { 12 };
        for p in pills {
            s.rounded(p, radius + 4, FIELD);
            s.border(p, radius + 4, 1, LINE);
        }
        let pointer = self.pointer.filter(|_| !self.pop_covers_pointer());
        let talking = v.push_to_talk() && !v.muted;
        for (c, b, _) in bar {
            let hot = pointer.is_some_and(|(x, y)| b.contains(x, y));
            let size = if narrow { 16 } else { 20 };
            if c == Hangup {
                s.rounded(b, radius + 4, if hot { rgb(190, 58, 72) } else { HANG });
                icon(
                    s,
                    "phoneX",
                    b.x + (b.width as i32 - size as i32) / 2,
                    b.y + (b.height as i32 - size as i32) / 2,
                    size,
                    WHITE,
                );
            } else {
                let open =
                    matches!(c, Control::Call(Call::Menu(m)) if self.shell.pop.menu == Some(m));
                let (glyph, state) = match c {
                    MicToggle if v.muted => ("micSlash", 2),
                    MicToggle => ("mic", u8::from(talking) * 3),
                    SoundToggle if v.deaf => ("headphonesSlash", 2),
                    SoundToggle => ("headphones", 0),
                    PublishCamera => ("broadcast", 3),
                    StopCamera if v.preview_only() => ("camera", 1),
                    StopCamera => ("camera", 3),
                    Camera => ("camera", 0),
                    StopScreen => ("screencast", 3),
                    Share => ("screencast", 0),
                    Tune(26, _) => ("game", 0),
                    Tune(..) => ("board", 0),
                    Control::Call(Call::Menu(Menu::More)) => ("dots", u8::from(open)),
                    _ if open => ("caretUp", 4),
                    _ => ("caret", 0),
                };
                let (bg, fg) = match state {
                    2 => (Some(DANGER_SOFT), RED),
                    3 => (Some(BRAND), ON_BRAND),
                    1 => (Some(OVER), INK),
                    4 => (Some(OVER), LILAC),
                    _ if hot => (Some(OVER), INK),
                    _ if matches!(c, Control::Call(_)) => (None, DIM),
                    _ => (None, BODY),
                };
                if let Some(bg) = bg {
                    s.rounded(b, radius, bg);
                }
                let size = if matches!(c, Control::Call(Call::Menu(m)) if m != Menu::More) {
                    12
                } else {
                    size
                };
                icon(
                    s,
                    glyph,
                    b.x + (b.width as i32 - size as i32) / 2,
                    b.y + (b.height as i32 - size as i32) / 2,
                    size,
                    fg,
                );
            }
            if self.shell.media_focus == Some(c) {
                s.border(b, radius, 1, LILAC);
            }
        }
        // The activity's controls, under the call's open panel.
        self.paint_stage_controls(s);
        self.paint_pop(s);
    }
}

#[cfg(test)]
mod tests {
    use super::super::dock::tests::shot;
    use super::*;
    use stellarr_client::voice::{Update, fixture};
    fn stage(w: u32, h: u32) -> ChatScene {
        let mut scene = ChatScene::new(w, h, 12);
        scene.voice = Some(fixture());
        scene.activate(Voice(0));
        scene.voice_update(Update::Connected(1));
        scene.media_action(Media);
        scene
    }
    fn find(scene: &ChatScene, c: Control) -> Rect {
        let list = if scene.shell.media_open {
            scene
                .media_buttons()
                .into_iter()
                .map(|b| (b.0, b.1))
                .collect()
        } else {
            scene.controls()
        };
        list.into_iter()
            .find(|b| b.0 == c)
            .unwrap_or_else(|| panic!("missing {c:?}"))
            .1
    }
    fn click_at(scene: &mut ChatScene, x: i32, y: i32) {
        for event in [Event::Move(x, y), Event::Down, Event::Up] {
            scene.event(event, 0);
        }
    }
    fn click(scene: &mut ChatScene, c: Control) {
        let r = find(scene, c);
        click_at(scene, r.x + r.width as i32 / 2, r.y + r.height as i32 / 2)
    }
    fn bar(scene: &ChatScene) -> Vec<Control> {
        let v = scene.voice.as_ref().unwrap();
        scene
            .bar_layout(v, scene.stage_rect())
            .0
            .into_iter()
            .map(|b| b.0)
            .collect()
    }
    const MIC: Control = Control::Call(Call::Menu(Menu::Mic));
    #[test]
    fn voice_bar_gives_a_finger_44_px_targets() {
        for w in [1440, 680] {
            let mut scene = stage(w, 900);
            scene.shell.coarse = true;
            let v = scene.voice.as_ref().unwrap();
            let (buttons, _, _) = scene.bar_layout(v, scene.stage_rect());
            assert!(
                buttons.iter().all(|b| b.1.height >= 44 && b.1.width >= 44),
                "{w}: {:?}",
                buttons.iter().map(|b| (b.0, b.1)).collect::<Vec<_>>()
            );
        }
    }
    #[test]
    fn voice_bar_keeps_web_order_and_gives_carets_way_to_more() {
        let wide = bar(&stage(1440, 900));
        assert_eq!(
            wide.iter()
                .filter(|c| !matches!(c, Tune(..)))
                .copied()
                .collect::<Vec<_>>(),
            [
                MicToggle,
                MIC,
                SoundToggle,
                Camera,
                Control::Call(Call::Menu(Menu::Camera)),
                Share,
                Control::Call(Call::Menu(Menu::Screen)),
                Hangup
            ]
        );
        for (w, h) in [(920, 700), (680, 680), (320, 300)] {
            let scene = stage(w, h);
            let list = bar(&scene);
            assert!(!list.contains(&MIC) && !list.contains(&Tune(24, true)));
            assert_eq!(list[list.len() - 2], Control::Call(Call::Menu(Menu::More)));
            let v = scene.voice.as_ref().unwrap();
            let (buttons, pills, size) = scene.bar_layout(v, scene.stage_rect());
            for (_, b, _) in &buttons {
                assert!(b.x >= 0 && b.x as u32 + b.width <= w && b.height <= size);
            }
            assert_eq!(pills.len(), 2);
        }
        // Push to talk and a deafened call keep the microphone's button, as on the web.
        let mut scene = stage(1440, 900);
        scene.voice.as_mut().unwrap().toggle_talk_mode();
        scene.voice.as_mut().unwrap().deafen();
        assert_eq!(bar(&scene)[0], MicToggle);
    }
    #[test]
    fn voice_menus_pick_close_on_escape_and_pass_outside_clicks_on() {
        let mut scene = stage(1440, 900);
        click(&mut scene, MIC);
        assert_eq!(scene.shell.pop.menu, Some(Menu::Mic));
        click(&mut scene, Control::Call(Call::Pick(5)));
        click(&mut scene, Control::Call(Call::Pick(13)));
        let v = scene.voice.as_ref().unwrap();
        assert_eq!((v.choice(3), v.choice(4)), (5, 3));
        assert_eq!(scene.shell.pop.menu, Some(Menu::Mic));
        // The panel's own background takes a click without closing.
        let panel = find(&scene, Control::Call(Call::Pop));
        click_at(&mut scene, panel.x + 12, panel.y + 12);
        assert_eq!(scene.shell.pop.menu, Some(Menu::Mic));
        scene.event(Event::Key(Key::Escape), 0);
        assert!(scene.shell.pop.menu.is_none() && scene.stage_panel());
        // The caret toggles; a press elsewhere closes and still lands.
        click(&mut scene, MIC);
        click(&mut scene, MIC);
        assert!(scene.shell.pop.menu.is_none());
        click(&mut scene, Control::Call(Call::Menu(Menu::Camera)));
        click(&mut scene, SoundToggle);
        assert!(scene.shell.pop.menu.is_none() && scene.voice.as_ref().unwrap().deaf);
        // Keyboard: Tab stays in the panel, Enter picks.
        click(&mut scene, Control::Call(Call::Menu(Menu::Screen)));
        for _ in 0..3 {
            scene.event(Event::Tab { reverse: false }, 0);
            assert!(matches!(
                scene.shell.media_focus,
                Some(Control::Call(Call::Pick(30..)))
            ));
        }
        scene.event(Event::Key(Key::Enter), 0);
        assert_eq!(scene.voice.as_ref().unwrap().choice(16), 1);
        // The way out to the settings closes the panel.
        click(&mut scene, MIC);
        click(&mut scene, Control::Call(Call::Footer));
        assert!(scene.shell.pop.menu.is_none() && scene.shell.sound_page.is_some());
        // Settings wait while video runs; the call's device list opens instead.
        let mut scene = stage(1440, 900);
        scene.media_action(Camera);
        click(&mut scene, MIC);
        click(&mut scene, Control::Call(Call::Footer));
        assert!(scene.shell.devices_open && scene.shell.sound_page.is_none());
    }
    #[test]
    fn voice_view_controls_end_the_bar_and_wait_in_more_when_narrow() {
        // Full screen and the call's own window at the bar's right end,
        // after hanging up, in the web's order and with its names. The
        // stage's close stays in its header.
        let mut scene = stage(1440, 900);
        let r = scene.stage_rect();
        let (hang, full, out) = (
            find(&scene, Hangup),
            find(&scene, FullStage),
            find(&scene, PopOut),
        );
        assert!(hang.x + hang.width as i32 <= full.x && full.x < out.x);
        assert_eq!(out.x + out.width as i32, r.x + r.width as i32 - 16);
        let mid = |b: Rect| b.y + b.height as i32 / 2;
        assert_eq!(mid(full), mid(hang));
        assert_eq!((full.width, full.height), (40, 40));
        assert!(find(&scene, Media).y < r.y + 44);
        let order: Vec<Control> = scene.media_buttons().into_iter().map(|b| b.0).collect();
        let at = |c| order.iter().position(|&k| k == c).unwrap();
        assert!(at(Hangup) < at(FullStage) && at(FullStage) < at(PopOut));
        let title = |s: &ChatScene, c| {
            s.media_buttons()
                .into_iter()
                .find(|b| b.0 == c)
                .map(|b| b.2)
        };
        assert_eq!(title(&scene, FullStage), Some(web!("voiceBar.fullscreen")));
        assert_eq!(title(&scene, PopOut), Some(web!("voiceBar.popOut")));
        click(&mut scene, FullStage);
        assert!(scene.stage_fullscreen());
        assert_eq!(
            title(&scene, FullStage),
            Some(web!("voiceBar.fullscreenExit"))
        );
        // A finger gets 44 px.
        let mut scene = stage(1440, 900);
        scene.shell.coarse = true;
        let full = find(&scene, FullStage);
        assert_eq!((full.width, full.height), (44, 44));
        // At 920 px and below full screen waits in More and the call keeps
        // to this window, as the web's compact bar.
        let mut scene = stage(860, 800);
        let present: Vec<Control> = scene.media_buttons().into_iter().map(|b| b.0).collect();
        assert!(
            !present
                .iter()
                .any(|c| matches!(c, FullStage | PopOut | Cinema))
        );
        click(&mut scene, Control::Call(Call::Menu(Menu::More)));
        click(&mut scene, Control::Call(Call::More(1)));
        assert!(scene.stage_fullscreen());
    }
    #[test]
    fn voice_more_and_dock_menus_open_in_place() {
        let mut scene = stage(680, 680);
        click(&mut scene, Control::Call(Call::Menu(Menu::More)));
        click(&mut scene, Control::Call(Call::More(1)));
        assert!(scene.stage_fullscreen() && scene.shell.pop.menu.is_none());
        let mut scene = stage(1280, 800);
        scene.media_action(Media);
        click(&mut scene, MIC);
        assert_eq!(scene.shell.pop.menu, Some(Menu::Mic));
        let panel = find(&scene, Control::Call(Call::Pop));
        assert!(
            panel.y + panel.height as i32
                <= scene.geometry.rail.y + scene.geometry.rail.height as i32 + 6
        );
        click(&mut scene, Control::Call(Call::Pick(12)));
        assert_eq!(scene.voice.as_ref().unwrap().choice(4), 2);
        let next = scene.next(Some(Control::Call(Call::Pick(14))), false);
        assert_ne!(next, Some(Control::Call(Call::Pop)));
        let v = scene.geometry.viewport;
        click_at(&mut scene, v.x + v.width as i32 / 2, v.y + 40);
        assert!(scene.shell.pop.menu.is_none());
        // A short window scrolls the panel inside itself.
        let mut scene = stage(1440, 420);
        click(&mut scene, MIC);
        let panel = find(&scene, Control::Call(Call::Pop));
        assert!(panel.y >= 0 && panel.height < 400);
        let footer = scene
            .media_buttons()
            .into_iter()
            .any(|b| b.0 == Control::Call(Call::Footer));
        scene.pointer = Some((panel.x + 20, panel.y + 20));
        assert!(scene.voice_event(&Event::Scroll(2000)));
        assert!(
            !footer
                && scene
                    .media_buttons()
                    .iter()
                    .any(|b| b.0 == Control::Call(Call::Footer))
        );
    }
    #[test]
    #[ignore = "writes the call's bar and panels as images"]
    fn voice_bar_preview() {
        for (w, h) in [(1440, 900), (680, 680), (320, 700)] {
            let mut scene = stage(w, h);
            shot(&scene, "bar");
            let menus = if w > COMPACT {
                vec![
                    ("bar-mic", MIC),
                    ("bar-camera", Control::Call(Call::Menu(Menu::Camera))),
                ]
            } else {
                vec![("bar-more", Control::Call(Call::Menu(Menu::More)))]
            };
            for (name, c) in menus {
                click(&mut scene, c);
                shot(&scene, name);
                scene.event(Event::Key(Key::Escape), 0);
            }
        }
        let mut scene = stage(1280, 800);
        scene.media_action(Media);
        click(&mut scene, MIC);
        shot(&scene, "dock-mic");
    }
}
