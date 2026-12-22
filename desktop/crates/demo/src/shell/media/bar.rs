//! The call's bar under the stage, as the web's `VoiceControlBar`: the
//! microphone, sound and camera share the first group, the screen and
//! activities the second, then the soundboard and hang up. Each caret opens
//! its quality panel. The view's own controls stand at the right end, as
//! the web's `vc-side`: the invite, cinema, full screen and the call's own
//! window. At 920 px and below the carets, the soundboard, the invite, cinema
//! and full screen give way to More, as the web's compact bar, and the own
//! window is not offered.
use super::*;
use crate::controls::Place;
use std::mem::discriminant as kind;
use stellarr_client::voice::Controller;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{BASE, Calm, FAST, Pose};

type Button = (Control, Rect, &'static str);
/// `room-view`: this wide and narrower, the bar is compact.
pub(super) const COMPACT: u32 = 920;
/// `.vc-hang`'s height, whatever the room's width.
const HANG: u32 = 48;

/// The bar's measures in a room, as the web's `.vc-bar` and what is in it.
struct Sizes {
    /// The padding over, under and beside the controls.
    above: u32,
    below: u32,
    side: u32,
    /// A button's width and height, a caret's width, and the hang-up's.
    button: u32,
    tall: u32,
    caret: u32,
    hang: u32,
    /// A group's padding, the gap in it and between groups.
    pad: u32,
    inner: u32,
    gap: u32,
    /// What stands before the way into the call's activity, and its width.
    join: Option<(u32, u32)>,
}

impl ChatScene {
    /// The view's own controls at the bar's right end, ending at `end`, as
    /// the web's `vc-side`: the invite for whoever may invite, cinema, full
    /// screen, and the call's own window where the call can have one. None at
    /// 920 px and below, where the web keeps them in More.
    pub(super) fn bar_side(&self, r: Rect, end: i32) -> Vec<Button> {
        if r.width <= COMPACT {
            return vec![];
        }
        let mut side = vec![];
        if self.call_invites() {
            side.push((Control::Call(Call::Invite), web!("voiceBar.inviteChannel")));
        }
        side.push((
            Cinema,
            if self.cinema() {
                web!("voiceBar.cinemaExit")
            } else {
                web!("voiceBar.cinema")
            },
        ));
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
        let line = self.bar_line(r);
        let y = line.y + (line.height as i32 - size as i32) / 2;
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
            Cinema => self.cinema(),
            FullStage => self.shell.stage_full,
            _ => false,
        };
        let (glyph, size) = match c {
            Control::Call(Call::Invite) => ("userAdd", 19),
            Cinema if on => ("cinemaOff", 21),
            Cinema => ("cinema", 18),
            FullStage if on => ("collapse", 18),
            FullStage => ("expand", 18),
            _ => ("popout", 18),
        };
        let fg = if on {
            LILAC
        } else if hot {
            INK
        } else {
            DIM
        };
        ground(s, c, b, (on || hot).then_some(OVER));
        let fg = s.ease("call bar ink", button(c), fg, FAST);
        centred_icon(s, glyph, b, size, fg);
        self.ring_control(s, c, b, 12);
    }
    /// The web's invite in a call: a channel call, for whoever may manage
    /// the server, as the rail header's invite and `CallStage`'s
    /// `canManageServer`. A direct call has none.
    pub(crate) fn call_invites(&self) -> bool {
        self.live.is_some()
            && !self.social.open
            && self.live_call().is_some_and(|v| v.direct().is_none())
            && self.may("manageServer")
    }
    /// The bar's invite and More's: the server's invite dialog, which the
    /// rail opens too, over the stage. From the stage's own window it opens
    /// in the main one.
    pub(crate) fn invite_from_call(&mut self) {
        if !self.call_invites() {
            return;
        }
        if let Some(p) = self.shell.popout.as_mut().filter(|p| p.active) {
            p.invite = true;
            return;
        }
        self.leave_full_screen();
        self.open_server_invites();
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
    /// The web's rules by the room's width; a finger gets 44 px targets,
    /// carets included.
    fn bar_sizes(&self, r: Rect) -> Sizes {
        let (w, coarse) = (r.width, self.shell.coarse);
        let compact = w <= COMPACT;
        Sizes {
            above: if compact { 8 } else { 12 },
            below: if compact { 12 } else { 18 },
            side: match w {
                0..=351 => 0,
                352..=400 => 6,
                401..=COMPACT => 12,
                _ => 20,
            },
            button: 44,
            tall: if compact || coarse { 44 } else { 40 },
            caret: if coarse { 44 } else { 22 },
            hang: match w {
                0..=400 => 44,
                401..=COMPACT => 56,
                _ => 72,
            },
            pad: match w {
                0..=351 => 0,
                352..=400 => 3,
                _ => 4,
            },
            inner: if w <= 351 { 0 } else { 2 },
            gap: match w {
                0..=351 => 2,
                352..=400 => 4,
                401..=COMPACT => 8,
                _ => 10,
            },
            join: self.stage_join_width(r),
        }
    }
    /// Where the bar's controls stand, between its paddings: as high as its
    /// groups, or as the hang-up where that is higher.
    pub(super) fn bar_line(&self, r: Rect) -> Rect {
        let m = self.bar_sizes(r);
        let height = (m.tall + 2 * m.pad + 2).max(HANG);
        Rect::new(
            r.x + m.side as i32,
            r.y + r.height as i32 - (m.below + height) as i32,
            r.width.saturating_sub(2 * m.side),
            height,
        )
    }
    /// What the bar takes of the room's foot, with the activity's own row
    /// over it.
    pub(super) fn bar_space(&self, v: &Controller, r: Rect) -> u32 {
        let m = self.bar_sizes(r);
        m.above + self.bar_line(r).height + m.below + self.activity_row(v)
    }
    /// The bar's controls, the pills its two groups sit in, and the height
    /// of their line. They stand in the middle of the room, or short of the
    /// view's own controls where those need the space.
    pub(super) fn bar_layout(&self, v: &Controller, r: Rect) -> (Vec<Button>, Vec<Rect>, u32) {
        let line = self.bar_line(r);
        let groups = self.bar_groups(v, r.width <= COMPACT);
        let mut m = self.bar_sizes(r);
        let mut laid = self.lay_call_bar(&groups, &m, line);
        if laid.2 > line.width {
            // The web wraps here; one line narrows its buttons instead.
            let n = groups.iter().map(Vec::len).sum::<usize>() as u32 - 1;
            let less = (laid.2 - line.width).div_ceil(n.max(1));
            m.button = m.button.saturating_sub(less);
            // An icon alone, as the buttons are.
            let button = m.button;
            m.join = m
                .join
                .map(|(before, w)| (before, if w <= 44 { button } else { w }));
            laid = self.lay_call_bar(&groups, &m, line);
        }
        let (mut list, mut pills, wide) = laid;
        let end = line.x + line.width as i32;
        let side = self.bar_side(r, end);
        let most = side.first().map_or(end, |b| b.1.x - 12) - wide as i32;
        let x = line.x + (line.width.saturating_sub(wide) / 2) as i32;
        let x = x.min(most).max(line.x);
        for r in list.iter_mut().map(|b| &mut b.1).chain(&mut pills) {
            r.x += x
        }
        (list, pills, line.height)
    }
    /// The groups from 0 on, their pills, and how wide they are.
    fn lay_call_bar(
        &self,
        groups: &[Vec<(Control, &'static str)>],
        m: &Sizes,
        line: Rect,
    ) -> (Vec<Button>, Vec<Rect>, u32) {
        let mid = |h: u32| line.y + (line.height - h) as i32 / 2;
        let (mut list, mut pills) = (vec![], vec![]);
        let mut x = 0;
        for (i, group) in groups.iter().enumerate() {
            if i > 0 {
                x += m.gap as i32;
            }
            // The microphone's and the screen's group have a pill.
            let start = x;
            let boxed = matches!(group[0].0, MicToggle | Share | StopScreen | Tune(26, _));
            if boxed {
                x += m.pad as i32 + 1;
            }
            for (k, &(c, title)) in group.iter().enumerate() {
                if k > 0 {
                    x += m.inner as i32;
                }
                let caret = matches!(c, Control::Call(Call::Menu(n)) if n != Menu::More);
                let join = m.join.filter(|_| matches!(c, Tune(26, _)));
                x += join.map_or(0, |(before, _)| before as i32);
                let (w, h) = match c {
                    Tune(26, _) => (join.map_or(m.button, |(_, w)| w), m.tall),
                    Hangup => (m.hang, HANG),
                    _ if caret => (m.caret, m.tall),
                    _ => (m.button, m.tall),
                };
                list.push((c, Rect::new(x, mid(h), w, h), title));
                x += w as i32;
                // `margin-right` of a caret for a mouse.
                if caret && !self.shell.coarse {
                    x += 2;
                }
            }
            if boxed {
                x += m.pad as i32 + 1;
                let h = m.tall + 2 * m.pad + 2;
                pills.push(Rect::new(start, mid(h), (x - start) as u32, h));
            }
        }
        (list, pills, x as u32)
    }
    /// The open panel's rows, which go before the stage's tiles so they take
    /// the pointer first, and the bar's controls.
    pub(super) fn call_bar(&self, v: &Controller, r: Rect) -> (Vec<Button>, Vec<Button>) {
        (self.pop_buttons(), self.bar_layout(v, r).0)
    }
    pub(super) fn paint_call_bar(&self, s: &mut Surface, v: &Controller) {
        let (bar, pills, _) = self.bar_layout(v, self.stage_rect());
        let tones = &self.appearance.tones;
        for p in pills {
            s.rounded(p, 16, tones.surface_pop);
            s.border(p, 16, 1, LINE);
        }
        let pointer = self
            .stage_pointer()
            .filter(|&(x, y)| !self.pop_covers(x, y));
        let mut refused = None;
        for (c, b, _) in bar {
            let hot = pointer.is_some_and(|(x, y)| b.contains(x, y));
            if c == Hangup {
                let fill = if hot { tones.hang_hover } else { tones.hang };
                let fill = s.ease("call bar fill", button(c), fill, FAST);
                // It rises a pixel to the pointer.
                let up = s.ease("call bar rise", (), if hot { 1f32 } else { 0. }, FAST);
                let b = Rect::new(b.x, b.y - up.round() as i32, b.width, b.height);
                s.rounded(b, 16, fill);
                centred_icon(s, "phoneX", b, 20, tones.on_hang);
                self.ring_control(s, c, b, 16);
                continue;
            }
            if matches!(c, Tune(26, _)) && self.live_activity().is_some() {
                self.paint_stage_join(s, b, hot);
                self.ring_control(s, c, b, 12);
                refused = Some(b);
                continue;
            }
            let open = match c {
                Tune(24, _) | Control::Call(Call::Menu(Menu::More)) if self.board_open() => true,
                // More's own panel leaves it as it is, unlike a caret's.
                Control::Call(Call::Menu(Menu::More)) => false,
                Control::Call(Call::Menu(m)) => self.shell.pop.menu == Some(m),
                _ => false,
            };
            let (glyph, size, state) = match c {
                MicToggle if v.muted => ("micSlash", 19, 2),
                // Push to talk lets it through while its key is down.
                MicToggle => ("mic", 19, u8::from(v.talking()) * 3),
                SoundToggle if v.deaf => ("headphonesSlash", 19, 2),
                SoundToggle => ("headphones", 19, 0),
                PublishCamera => ("broadcast", 19, 3),
                StopCamera if v.preview_only() => ("camera", 19, 1),
                StopCamera => ("camera", 19, 3),
                Camera => ("camera", 19, 0),
                StopScreen => ("screencast", 22, 3),
                Share => ("screencast", 22, 0),
                Tune(26, _) => ("game", 20, 0),
                Tune(..) => ("board", 19, u8::from(open)),
                Control::Call(Call::Menu(Menu::More)) => ("dots", 19, u8::from(open)),
                _ => ("caret", 12, u8::from(open) * 4),
            };
            let (bg, fg) = match state {
                2 => (Some(tones.danger_soft), RED),
                3 => (Some(BRAND), ON_BRAND),
                1 => (Some(OVER), INK),
                4 => (Some(OVER), LILAC),
                _ if hot => (Some(OVER), INK),
                _ if size == 12 => (None, DIM),
                _ => (None, BODY),
            };
            ground(s, c, b, bg);
            let fg = s.ease("call bar ink", button(c), fg, FAST);
            if size == 12 {
                paint_turned_caret(s, c, b, open, fg);
            } else {
                centred_icon(s, glyph, b, size, fg);
            }
            self.ring_control(s, c, b, 12);
        }
        // The activity's controls, under the call's open panel.
        self.paint_stage_controls(s);
        if let Some(slot) = refused {
            self.paint_stage_refused(s, slot, self.stage_rect());
        }
        self.paint_pop(s);
    }
    /// The keyboard's ring round a control of the bar.
    fn ring_control(&self, s: &mut Surface, c: Control, b: Rect, radius: u32) {
        if self.shell.media_focus == Some(c) {
            self.kit(Place::Room, ROOM).ring(s, b, radius);
        }
    }
}

/// Which button of the bar this is in motion: one that comes to do something
/// else stays the button it was, and its colours go over.
pub(super) fn button(c: Control) -> impl std::hash::Hash + Copy {
    let c = match c {
        StopCamera => Camera,
        StopScreen => Share,
        c => c,
    };
    let (call, own) = match c {
        Control::Call(call) => (Some(call), 0),
        Tune(own, _) => (None, usize::from(own)),
        TileMore(at) => (None, at.map_or(0, |i| i + 1)),
        _ => (None, 0),
    };
    (kind(&c), call, own)
}

/// The tile under what a button shows, which comes and goes.
pub(super) fn ground(s: &mut Surface, c: Control, b: Rect, fill: Option<Color>) {
    let fill = s.ease("call bar fill", button(c), fill.unwrap_or_default(), FAST);
    s.rounded(b, 12, fill);
}

/// `.vc-caret svg`: half a turn while its panel is open.
fn paint_turned_caret(s: &mut Surface, c: Control, b: Rect, open: bool, ink: Color) {
    let turn = if open { 180. } else { 0. };
    let turn = s.ease("call bar caret", button(c), turn, BASE.calm(Calm::None));
    if turn == 180. {
        return centred_icon(s, "caretUp", b, 12, ink);
    }
    s.group(Pose::REST.turned(turn), b, |s| {
        centred_icon(s, "caret", b, 12, ink)
    });
}

/// An icon in the middle of `b`. Half a pixel goes to the right and down, as
/// the browser rounds it.
pub(super) fn centred_icon(s: &mut Surface, glyph: &str, b: Rect, size: u32, color: Color) {
    let half = |side: u32| (side as i32 - size as i32 + 1).div_euclid(2);
    icon(
        s,
        glyph,
        b.x + half(b.width),
        b.y + half(b.height),
        size,
        color,
    );
}

#[cfg(test)]
mod tests {
    use super::super::dock::tests::shot;
    use super::*;
    use stellarr_client::voice::{Update, fixture};
    use stellarr_ui::motion::Reduce;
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
        for w in [1600, 680] {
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
    /// `.vc-bar` and its container rules, read off the web's own pictures at
    /// 964 and 420 px: where the bar stands and how much of the room it takes.
    #[test]
    fn voice_bar_has_the_webs_measures() {
        let scene = stage(1600, 900);
        let v = scene.voice.as_ref().unwrap();
        // The room's width; the bar's left end and width; its pills' height
        // and how far they stand off the foot; the hang-up; the whole bar.
        for (w, x, wide, pill, foot, hang, all) in [
            (964, 297, 370, 50, 18, 72, 80),
            (921, 275, 370, 50, 18, 72, 80),
            (920, 298, 324, 54, 12, 56, 74),
            (420, 48, 324, 54, 12, 56, 74),
            (400, 52, 296, 52, 12, 44, 72),
            (352, 28, 296, 52, 12, 44, 72),
            (351, 38, 274, 46, 13, 44, 68),
        ] {
            let r = Rect::new(0, 52, w, 748);
            let (list, pills, _) = scene.bar_layout(v, r);
            let last = list.last().unwrap();
            assert_eq!((last.0, last.1.width, last.1.height), (Hangup, hang, 48));
            assert_eq!(pills.len(), 2, "{w}");
            let end = last.1.x + last.1.width as i32;
            assert_eq!((pills[0].x, end - pills[0].x), (x, wide), "{w}");
            for p in pills {
                assert_eq!(p.height, pill, "{w}");
                assert_eq!(800 - (p.y + p.height as i32), foot, "{w}");
            }
            assert_eq!(scene.bar_space(v, r), all, "{w}");
        }
        // Too little room for a line: the buttons get narrower, all of them
        // stay on it.
        let (list, ..) = scene.bar_layout(v, Rect::new(0, 0, 200, 300));
        let end = list.last().unwrap().1;
        assert!(list[0].1.x >= 0 && end.x + end.width as i32 <= 200);
    }
    /// The hang-up rises a pixel to the pointer and a caret turns over as
    /// its panel opens; then the bar rests.
    #[test]
    fn voice_bar_moves_under_the_pointer_and_rests() {
        let mut scene = stage(1600, 900);
        let mut s = Surface::new(1600, 900);
        let frame = |scene: &ChatScene, s: &mut Surface, now| {
            s.frame(now, Reduce::Off);
            scene.paint_call_view(s);
            s.next_frame() == Some(now)
        };
        let hang = find(&scene, Hangup);
        // The row over the button, in its middle.
        let (x, y) = (hang.x + hang.width as i32 / 2, hang.y - 1);
        let over = |s: &Surface| s.pixels()[(y as usize * 1600 + x as usize) * 4];
        frame(&scene, &mut s, 1_000);
        assert!(!frame(&scene, &mut s, 1_700));
        let ground = over(&s);
        scene.event(Event::Move(x, hang.y + 4), 1_800);
        assert!(frame(&scene, &mut s, 1_800));
        frame(&scene, &mut s, 1_890);
        assert_ne!(over(&s), ground);
        // Its words fade in half a second on, and then nothing moves.
        assert!(!frame(&scene, &mut s, 1_900));
        assert!(!frame(&scene, &mut s, 2_500));
        scene.event(Event::Leave, 2_600);
        assert!(frame(&scene, &mut s, 2_600));
        assert!(!frame(&scene, &mut s, 2_700));
        assert_eq!(over(&s), ground);
        scene.media_action(MIC);
        assert!(frame(&scene, &mut s, 3_000));
        assert!(!frame(&scene, &mut s, 3_300));
        // A button that comes to do something else is still the same one.
        scene.media_action(MIC);
        frame(&scene, &mut s, 4_000);
        frame(&scene, &mut s, 4_300);
        scene.voice.as_mut().unwrap().deafen();
        assert!(frame(&scene, &mut s, 4_400));
        assert!(!frame(&scene, &mut s, 4_500));
    }
    #[test]
    fn voice_bar_keeps_web_order_and_gives_carets_way_to_more() {
        let wide = bar(&stage(1600, 900));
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
        let mut scene = stage(1600, 900);
        scene.voice.as_mut().unwrap().toggle_talk_mode();
        scene.voice.as_mut().unwrap().deafen();
        assert_eq!(bar(&scene)[0], MicToggle);
    }
    #[test]
    fn voice_menus_pick_close_on_escape_and_pass_outside_clicks_on() {
        let mut scene = stage(1600, 900);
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
        // Keyboard: Tab comes in at the choice in force and stays, an arrow
        // moves on: economy, balanced, sharp and ultra.
        click(&mut scene, Control::Call(Call::Menu(Menu::Screen)));
        for _ in 0..3 {
            scene.event(Event::Tab { reverse: false }, 0);
            let at = Some(Control::Call(Call::Pick(30)));
            assert_eq!(scene.shell.media_focus, at);
        }
        scene.event(Event::Key(Key::Down), 0);
        assert_eq!(scene.voice.as_ref().unwrap().choice(16), 2);
        // The way out to the settings closes the panel. They open over the
        // stage, which is there after them with the camera as it was.
        scene.media_action(Camera);
        scene.voice.as_mut().unwrap().preview = Some(fixture_picture(64, 36, |_| {}));
        scene.media_action(PublishCamera);
        click(&mut scene, MIC);
        click(&mut scene, Control::Call(Call::Footer));
        assert!(scene.shell.pop.menu.is_none() && scene.appearance.open);
        assert!(scene.stage_shown() && scene.call_covered());
        scene.event(Event::Key(Key::Escape), 0);
        assert!(!scene.appearance.open && scene.stage_panel());
        assert!(scene.voice.as_ref().unwrap().camera());
    }
    #[test]
    fn voice_view_controls_end_the_bar_and_wait_in_more_when_narrow() {
        // Full screen and the call's own window at the bar's right end,
        // after hanging up, in the web's order and with its names. The
        // members have their column beside the bar.
        let mut scene = stage(1600, 900);
        let r = scene.stage_rect();
        let (hang, full, out) = (
            find(&scene, Hangup),
            find(&scene, FullStage),
            find(&scene, PopOut),
        );
        assert!(hang.x + hang.width as i32 <= full.x && full.x < out.x);
        assert_eq!(out.x + out.width as i32, r.x + r.width as i32 - 20);
        let mid = |b: Rect| b.y + b.height as i32 / 2;
        assert_eq!(mid(full), mid(hang));
        assert_eq!((full.width, full.height), (40, 40));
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
        let mut scene = stage(1600, 900);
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
    const INVITE: Control = Control::Call(Call::Invite);
    /// A call on a server you are signed in to, with these rights.
    fn server_call(w: u32, h: u32, rights: &[&str]) -> ChatScene {
        let mut scene = ChatScene::connected(w, h, "Test".into(), "Ja".into(), vec!["one".into()]);
        scene.composer_permissions(rights.iter().map(|r| (*r).to_owned()).collect());
        scene.voice = Some(fixture());
        scene.activate(Voice(0));
        scene.voice_update(Update::Connected(1));
        scene.media_action(Media);
        while scene.take_action().is_some() {}
        scene
    }
    fn inviting(w: u32, h: u32) -> ChatScene {
        server_call(w, h, &["manageServer"])
    }
    fn more_actions(scene: &ChatScene) -> Vec<(Control, &'static str)> {
        scene
            .pop_buttons()
            .into_iter()
            .filter(|b| matches!(b.0, Control::Call(Call::More(_))))
            .map(|b| (b.0, b.2))
            .collect()
    }
    #[test]
    fn the_invite_leads_the_view_controls_or_waits_in_more() {
        // In a wide room it comes first at the bar's right end, before full
        // screen and the call's own window, with the web's name.
        let scene = inviting(1600, 900);
        let order: Vec<Control> = scene.media_buttons().into_iter().map(|b| b.0).collect();
        let at = |c| order.iter().position(|&k| k == c).unwrap();
        assert!(
            at(Hangup) < at(INVITE) && at(INVITE) < at(FullStage) && at(FullStage) < at(PopOut)
        );
        let (invite, cinema, full, hang) = (
            find(&scene, INVITE),
            find(&scene, Cinema),
            find(&scene, FullStage),
            find(&scene, Hangup),
        );
        assert_eq!(invite.x + invite.width as i32 + 4, cinema.x);
        assert_eq!(cinema.x + cinema.width as i32 + 4, full.x);
        assert_eq!((invite.width, invite.height), (40, 40));
        assert!(hang.x + hang.width as i32 <= invite.x);
        let title = scene
            .media_buttons()
            .into_iter()
            .find(|b| b.0 == INVITE)
            .unwrap()
            .2;
        assert_eq!(title, web!("voiceBar.inviteChannel"));
        let v = scene.voice.as_ref().unwrap();
        assert_eq!(Call::Invite.label(v), web!("voiceBar.inviteChannel"));
        // Just above the compact width, the right end keeps clear of the
        // call's own controls.
        for w in [1505, 1540] {
            let scene = inviting(w, 900);
            let v = scene.voice.as_ref().unwrap();
            let r = scene.stage_rect();
            assert!(r.width > COMPACT && r.width < COMPACT + 50, "{}", r.width);
            let right = scene
                .bar_layout(v, r)
                .0
                .iter()
                .map(|b| b.1.x + b.1.width as i32)
                .max()
                .unwrap();
            let side = scene.bar_side(r, r.x + r.width as i32 - 16);
            assert_eq!(side.len(), 4, "{w}");
            assert!(right < side[0].1.x, "{w}: {right} overlaps {:?}", side[0].1);
        }
        // At 920 px and below it waits in More, under the web's other words,
        // after the soundboard and before full screen.
        for (w, h) in [(860, 800), (680, 680), (320, 700)] {
            let mut scene = inviting(w, h);
            assert!(!scene.media_buttons().iter().any(|b| b.0 == INVITE));
            click(&mut scene, Control::Call(Call::Menu(Menu::More)));
            let more = more_actions(&scene);
            let ids: Vec<Control> = more.iter().map(|m| m.0).collect();
            assert_eq!(
                ids[..4],
                [
                    Control::Call(Call::More(0)),
                    Control::Call(Call::More(5)),
                    Control::Call(Call::More(4)),
                    Control::Call(Call::More(1)),
                ],
                "{w}"
            );
            assert_eq!(more[1].1, web!("voiceBar.invitePerson"));
        }
        // Without the right to manage the server, and in a direct call,
        // there is none, as on the web.
        let scene = server_call(1600, 900, &[]);
        assert!(scene.stage_panel() && !scene.call_invites());
        assert!(!scene.media_buttons().iter().any(|b| b.0 == INVITE));
        let mut scene = server_call(680, 680, &[]);
        click(&mut scene, Control::Call(Call::Menu(Menu::More)));
        assert!(
            !more_actions(&scene)
                .iter()
                .any(|m| m.0 == Control::Call(Call::More(5)))
        );
        let mut dm = crate::social::in_call(1600, 900);
        dm.composer_permissions(vec!["manageServer".into()]);
        assert!(dm.stage_panel() && !dm.call_invites());
        assert!(!dm.media_buttons().iter().any(|b| b.0 == INVITE));
    }
    #[test]
    fn the_calls_invite_opens_the_servers_invite_dialog() {
        use crate::chat_ops::sheet::{Pane, Scope};
        use stellarr_client::chat_ops::{Op, moderation::Task};
        let opened = |scene: &mut ChatScene| {
            assert_eq!(
                scene.sheet_target().map(|t| (t.0, t.1)),
                Some((Scope::Invite, Pane::Room))
            );
            assert!(matches!(
                scene.take_action(),
                Some(crate::Action::Chat(_, Op::Moderate(Task::Invites)))
            ));
            // Over the stage, which waits for it wherever it is.
            assert!(scene.stage_anywhere());
            assert!(scene.voice.as_ref().unwrap().connected);
        };
        let mut scene = inviting(1600, 900);
        click(&mut scene, INVITE);
        opened(&mut scene);
        scene.event(Event::Key(Key::Escape), 0);
        assert!(scene.sheet_target().is_none());
        assert!(scene.stage_panel() && !scene.call_covered());
        // The same from More on a narrow bar.
        let mut scene = inviting(680, 680);
        click(&mut scene, Control::Call(Call::Menu(Menu::More)));
        click(&mut scene, Control::Call(Call::More(5)));
        opened(&mut scene);
        assert!(scene.shell.pop.menu.is_none());
        // From the stage's own window the dialog opens in the main window,
        // which comes to the front, and the stage stays where it is.
        let mut scene = inviting(1280, 800);
        scene.media_action(PopOut);
        assert!(scene.parked());
        scene.with_popout(|c| {
            let b = c
                .media_buttons()
                .into_iter()
                .find(|b| b.0 == INVITE)
                .unwrap()
                .1;
            click_at(c, b.x + 4, b.y + 4);
        });
        assert!(scene.parked() && scene.windows().front);
        opened(&mut scene);
    }
    #[test]
    fn voice_more_and_dock_menus_open_in_place() {
        let mut scene = stage(680, 680);
        click(&mut scene, Control::Call(Call::Menu(Menu::More)));
        click(&mut scene, Control::Call(Call::More(1)));
        assert!(scene.stage_fullscreen() && scene.shell.pop.menu.is_none());
        let mut scene = stage(1280, 800);
        scene.leave_call_view();
        click(&mut scene, MIC);
        assert_eq!(scene.shell.pop.menu, Some(Menu::Mic));
        click(&mut scene, Control::Call(Call::Pick(12)));
        assert_eq!(scene.voice.as_ref().unwrap().choice(4), 2);
        let next = scene.next(Some(Control::Call(Call::Pick(14))), false);
        assert_ne!(next, Some(Control::Call(Call::Pop)));
        let v = scene.geometry.viewport;
        click_at(&mut scene, v.x + v.width as i32 / 2, v.y + 40);
        assert!(scene.shell.pop.menu.is_none());
        // A short window scrolls the panel inside itself.
        let mut scene = stage(1600, 420);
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
        // Someone who may manage the server, so the bar carries the invite.
        for (w, h) in [(1440, 900), (1280, 800), (680, 680), (320, 700)] {
            let mut scene = inviting(w, h);
            shot(&scene, "bar");
            let menus = if w > COMPACT {
                vec![
                    ("bar-mic", MIC),
                    ("bar-camera", Control::Call(Call::Menu(Menu::Camera))),
                    ("bar-screen", Control::Call(Call::Menu(Menu::Screen))),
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
        scene.leave_call_view();
        click(&mut scene, MIC);
        shot(&scene, "dock-mic");
    }
}
