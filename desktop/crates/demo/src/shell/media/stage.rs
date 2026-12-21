use super::tiles::StageLayout;
use super::*;
use stellarr_client::voice::Controller;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, centred, centred_in};

pub(super) type Button = (Control, Rect, &'static str);

pub(super) fn fit(text: &str, size: u32, space: u32) -> String {
    fit_face(text, Face::regular(size), space)
}
/// `fit` measured in another weight.
pub(super) fn fit_face(text: &str, face: Face, space: u32) -> String {
    if face.width(text) <= space {
        return text.into();
    }
    if space < face.width("…") {
        return String::new();
    }
    let mut result = String::new();
    for c in text.chars() {
        result.push(c);
        result.push('…');
        let too_wide = face.width(&result) > space;
        result.pop();
        if too_wide {
            result.pop();
            break;
        }
    }
    result.push('…');
    result
}
impl ChatScene {
    /// What the window says each frame: whether it is hidden, and its
    /// device pixels per logical pixel, which the activity's slot passes on.
    /// In its own window the stage follows that window instead. The slot
    /// is the main window's, as an activity keeps the stage there.
    pub fn stage_visibility(&mut self, hidden: bool, scale: f64) {
        if self.parked() {
            return;
        }
        if !self.in_popout() {
            let slot = &self.shell.stage.slot;
            let changed = slot.window_hidden != hidden || slot.scale != scale as f32;
            self.shell.stage.slot.window_hidden = hidden;
            self.shell.stage.slot.scale = scale as f32;
            if changed {
                self.place_activity();
            }
        }
        let obscured = hidden || !self.stage_panel();
        if let Some(v) = &mut self.voice {
            v.stage_hidden(obscured)
        }
    }
    /// The window goes full screen for the stage, or for a screen on it.
    pub fn stage_fullscreen(&self) -> bool {
        self.shell.media_open && (self.shell.stage_full || self.screen_full())
    }
    pub(crate) fn stage_panel(&self) -> bool {
        self.shell.media_open
            && self.shell.sound_page.is_none()
            && !self.shell.devices_open
            && !self.shell.share_warning
    }
    pub(super) fn stage_rect(&self) -> Rect {
        let g = &self.geometry;
        let pad = if self.shell.stage_full {
            0
        } else if g.w < 580 || g.h < 420 {
            6
        } else {
            24
        };
        Rect::new(pad, pad, g.w - 2 * pad as u32, g.h - 2 * pad as u32)
    }
    /// The tiles' part of the stage: under the title, over the hint and the
    /// bar. A screen in full screen has the whole window.
    pub(super) fn stage_area(&self, v: &Controller) -> Rect {
        if self.screen_full() {
            return Rect::new(0, 0, self.geometry.w, self.geometry.h);
        }
        let r = self.stage_rect();
        // The bar 10 px over the edge, the activity's own row over it when
        // it has one, and the hint over that.
        let below = 10
            + self.call_bar_height(r)
            + self.activity_row(v)
            + if r.width > 540 { 28 } else { 26 };
        Rect::new(
            r.x + 10,
            r.y + 44,
            r.width.saturating_sub(20),
            r.height.saturating_sub(44 + below),
        )
    }
    pub(super) fn stage_buttons(&self, v: &Controller) -> Vec<Button> {
        self.stage_buttons_in(v, &self.stage_layout(v, self.stage_area(v)))
    }
    fn stage_buttons_in(&self, v: &Controller, layout: &StageLayout) -> Vec<Button> {
        let mut buttons = self.stage_controls(v, layout);
        if self.screen_full() {
            return buttons;
        }
        let r = self.stage_rect();
        let (panel, bar) = self.call_bar(v, r);
        buttons.splice(0..0, panel);
        // The activity's own controls, in the bar's order on the web: what
        // it is and its tools before the call's, the way out after them.
        let (first, last) = self.activity_stops();
        buttons.extend(first);
        buttons.extend(bar);
        // The view's controls at the bar's right end, before the
        // activity's way out there, in the web's order.
        let mid = r.y + r.height as i32 - 10 - self.call_bar_height(r) as i32 / 2;
        let end = last
            .iter()
            .filter(|b| b.1.y <= mid && mid < b.1.y + b.1.height as i32)
            .map(|b| b.1.x - 4)
            .min()
            .unwrap_or(r.x + r.width as i32 - 16);
        buttons.extend(self.bar_side(r, layout.activity.is_some(), end));
        buttons.extend(last);
        // The stage is a panel of its own here, closed from its header; the
        // web's is the room's view.
        let mut end = r.x + r.width as i32 - 8;
        let mut header = |c, title, w: u32| {
            end -= w as i32;
            buttons.push((c, Rect::new(end, r.y + 7, w, 30), title));
            end -= 5;
        };
        header(Media, web!("e2ee.safety.close"), 30);
        if let Some(t) = self.stage_focus(v)
            && t.user != self.shell.me_id
            && let Some(i) = v.participants().iter().position(|m| m.user_id == t.user)
        {
            header(Level(i), tr!("Głośność", "Volume", "Lautstärke"), 54);
        }
        buttons
    }
    pub(super) fn paint_stage(&self, s: &mut Surface, v: &Controller) {
        let layout = self.stage_layout(v, self.stage_area(v));
        let buttons = self.stage_buttons_in(v, &layout);
        if self.screen_full() {
            s.clear(CANVAS);
            self.paint_tiles(s, v, &layout, &buttons);
            return;
        }
        let r = self.stage_rect();
        s.rounded(r, if self.shell.stage_full { 0 } else { 16 }, PANEL);
        let hover = self
            .pointer
            .and_then(|(x, y)| {
                buttons
                    .iter()
                    .find(|(_, b, _)| b.contains(x, y))
                    .map(|b| b.0)
            })
            .or(self.shell.media_focus);
        let right = buttons
            .iter()
            .filter(|(_, b, _)| b.y == r.y + 7)
            .map(|(_, b, _)| b.x)
            .min()
            .unwrap_or(r.x + r.width as i32);
        let name = v
            .current
            .map_or(web!("dm.toolbar"), |i| v.rooms[i].name.as_str());
        let title = format!("{}{}", if v.encrypted() { "E2EE · " } else { "" }, name);
        icon(
            s,
            if v.encrypted() { "lock" } else { "signal" },
            r.x + 14,
            r.y + 13,
            18,
            MINT,
        );
        // `.room-header h2`: 16 px at 550.
        let face = Face::new(16, 550);
        let title = fit_face(&title, face, (right - r.x - 44).max(0) as u32);
        crate::view::label_face(
            s,
            r.x + 40,
            r.y + centred_in(16, 16 * 140, 44),
            right - 4,
            &title,
            face,
            INK,
        );
        self.paint_tiles(s, v, &layout, &buttons);
        let mut hint = if v.preview_only() {
            tr!(
                "Podgląd kamery · tylko dla Ciebie",
                "Camera preview · only you can see this",
                "Kameravorschau · nur für dich"
            )
            .to_string()
        } else if v.sharing_audio() {
            tr!(
                "Udostępniasz ekran i dźwięk systemu",
                "Sharing screen and system audio",
                "Bildschirm und Systemton geteilt"
            )
            .to_string()
        } else if v.push_to_talk() {
            tr_fmt!(
                "Mów · {}",
                "Talk · {}",
                "Sprechen · {}",
                super::dock::talk_key(v)
            )
        } else {
            if v.save_notice.is_empty() {
                v.activity.as_ref().map_or_else(String::new, |a| {
                    tr_fmt!("Trwa · {}", "Playing · {}", "Läuft · {}", a.name)
                })
            } else {
                v.save_notice.to_string()
            }
        };
        for (c, b, title) in buttons {
            // The tiles paint their own controls.
            if super::tiles::on_tiles(c) {
                continue;
            }
            let hot = hover == Some(c);
            if hot {
                hint = title.into()
            }
            if matches!(c, Cinema | FullStage | PopOut | Control::Call(Call::Invite)) {
                self.paint_side(s, c, b, hot);
                continue;
            }
            // The bar and the activity paint theirs.
            if bar::bar_control(c) || matches!(c, Act(_)) {
                continue;
            }
            let glyph = match c {
                Media => "x",
                MicToggle if v.muted => "micSlash",
                MicToggle => "mic",
                SoundToggle if v.deaf => "headphonesSlash",
                SoundToggle => "headphones",
                PublishCamera => "broadcast",
                StopCamera => "cameraSlash",
                Camera => "camera",
                Share => "screencast",
                StopScreen => "screencastOff",
                Tune(26, _) => "apps",
                Tune(..) => "board",
                Hangup => "phoneX",
                _ => "sliders",
            };
            let bg = match c {
                Hangup | StopScreen | StopCamera => rgb(171, 48, 62),
                PublishCamera => BRAND,
                _ if hot => SOFT,
                _ => ROOM,
            };
            s.rounded(b, b.height / 2, bg);
            if hot {
                s.border(b, b.height / 2, 1, LILAC)
            }
            if let Level(i) = c {
                let level = v.level(&v.participants()[i].user_id);
                label(
                    s,
                    b.x + 9,
                    b.y + centred(13, b.height),
                    b.x + 53,
                    &format!("{level}%"),
                    13,
                    LILAC,
                );
            } else {
                let size = if b.width >= 42 { 20 } else { 16 };
                icon(
                    s,
                    glyph,
                    b.x + ((b.width - size) / 2) as i32,
                    b.y + ((b.height - size) / 2) as i32,
                    size,
                    if matches!(c, Hangup | StopScreen | StopCamera | PublishCamera) {
                        WHITE
                    } else {
                        INK
                    },
                );
            }
        }
        let over = 10
            + self.call_bar_height(r)
            + self.activity_row(v)
            + if r.width > 540 { 18 } else { 16 };
        let top = r.y + r.height as i32 - over as i32;
        label(
            s,
            r.x + (r.width.saturating_sub(width(&hint, 12)) / 2) as i32,
            top + 1,
            r.x + r.width as i32 - 5,
            &hint,
            12,
            BODY,
        );
        self.paint_call_bar(s, v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::voice::{Update, fixture};
    fn stage(w: u32, h: u32) -> ChatScene {
        let mut scene = ChatScene::new(w, h, 12);
        scene.voice = Some(fixture());
        scene.activate(Voice(0));
        scene.voice_update(Update::Connected(1));
        scene.voice.as_mut().unwrap().fixture_tracks();
        scene.media_action(Media);
        scene.voice_update(Update::Speakers(1, vec!["Mira Lis".into()]));
        scene
    }
    #[test]
    fn voice_compact_captions_keep_ellipsis_within_badge() {
        for n in 0..180 {
            let text = fit("Zażółć gęślą jaźń", 12, n);
            assert!(width(&text, 12) <= n);
            if !text.is_empty() && n < width("Zażółć gęślą jaźń", 12) {
                assert!(text.ends_with('…'))
            }
        }
    }
    #[test]
    fn voice_grid_focus_keyboard_and_capture() {
        for (w, h) in [(320, 300), (680, 680), (1440, 900)] {
            let mut scene = stage(w, h);
            for c in [
                Tile(0),
                ShareVolume,
                FullStage,
                Grid,
                Camera,
                Share,
                ConfirmShare,
                StopScreen,
                StopCamera,
            ] {
                let buttons = scene.media_buttons();
                // Controls over a tile lie on it; nothing else overlaps.
                for (i, (c, rect, _)) in buttons.iter().enumerate() {
                    assert!(
                        rect.x >= 0
                            && rect.y >= 0
                            && rect.x as u32 + rect.width <= w
                            && rect.y as u32 + rect.height <= h
                    );
                    assert!(buttons[..i].iter().all(|(other, r, _)| {
                        matches!(c, Tile(_)) != matches!(other, Tile(_))
                            || r.intersection(*rect).is_none()
                    }));
                }
                // At 920 px and below full screen waits in More, as on the web.
                if c == FullStage && scene.stage_rect().width <= 920 {
                    assert!(buttons.iter().all(|b| b.0 != c));
                    scene.media_action(Control::Call(Call::Menu(Menu::More)));
                    scene.media_action(Control::Call(Call::More(1)));
                } else {
                    assert!(buttons.iter().any(|b| b.0 == c));
                    scene.media_action(c);
                }
                let v = scene.voice.as_ref().unwrap();
                match c {
                    ShareVolume => assert!(v.listening()),
                    FullStage => assert!(scene.stage_fullscreen()),
                    Grid => {
                        assert!(v.listening() && v.watching().is_some() && v.focused().is_none())
                    }
                    ConfirmShare => assert!(v.camera() && v.sharing()),
                    StopScreen => assert!(v.camera() && !v.sharing()),
                    StopCamera => assert!(!v.camera()),
                    _ => {}
                }
            }
            scene.event(Event::Key(Key::Escape), 0);
            assert!(!scene.stage_fullscreen() && scene.stage_panel());
            scene.event(Event::Key(Key::Escape), 0);
            assert!(!scene.stage_panel());
        }
    }

    /// Layout is `media_buttons`, paint is `paint_media` into a recorder.
    /// Every camera and the screen receive a synthetic frame first.
    #[test]
    #[ignore = "records stage layout and paint costs"]
    fn voice_stage_bench() {
        use std::time::Instant;
        let frame = fixture_picture(1920, 1080, |frame| {
            frame.clear(rgb(22, 31, 53));
            frame.rounded(Rect::new(240, 180, 1440, 720), 48, LILAC);
        });
        let p = |v: &[u128], q: usize| v[q * v.len() / 100];
        for (w, h) in [(320, 600), (680, 680), (1280, 800), (1920, 1080)] {
            for people in [1, 2, 4, 7, 12, 16] {
                for focus in [false, true] {
                    let mut scene = ChatScene::new(w, h, 12);
                    scene.voice = Some(fixture());
                    scene.activate(Voice(0));
                    scene.voice_update(Update::Connected(1));
                    scene
                        .voice
                        .as_mut()
                        .unwrap()
                        .fixture_crowd(people, people.min(8));
                    scene.media_action(Media);
                    if focus {
                        scene.media_action(Tile(0));
                    }
                    for track in scene.voice.as_ref().unwrap().sources.clone() {
                        scene.voice_update(Update::Picture(1, track, frame.clone()));
                    }
                    let (mut layout, mut paint) = (vec![], vec![]);
                    let mut rec = Surface::recorder(w, h);
                    for n in 0..110 {
                        let t = Instant::now();
                        std::hint::black_box(scene.media_buttons());
                        let laid = t.elapsed().as_nanos();
                        rec.reset();
                        let t = Instant::now();
                        scene.paint_media(&mut rec);
                        let painted = t.elapsed().as_nanos();
                        if n >= 10 {
                            layout.push(laid);
                            paint.push(painted);
                        }
                    }
                    layout.sort();
                    paint.sort();
                    println!(
                        "stage w={w} people={people} focus={focus} commands={} layout_ns p50={} p95={} paint_ns p50={} p95={}",
                        rec.commands().len(),
                        p(&layout, 50),
                        p(&layout, 95),
                        p(&paint, 50),
                        p(&paint, 95)
                    );
                }
            }
        }
    }
}
