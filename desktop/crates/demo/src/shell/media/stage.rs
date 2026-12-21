use super::*;
use stellarr_client::voice::Controller;
use stellarr_ui::icons::draw as icon;

type Button = (Control, Rect, &'static str);

// Maximise 16:9 video area. Centre a short final row, including on portrait screens.
fn layout(r: Rect, n: usize, focus: bool) -> Vec<Rect> {
    if n == 0 {
        return vec![];
    }
    let gap = if r.width < 520 || r.height < 250 {
        4
    } else {
        10
    };
    if focus && n > 1 {
        let h = (r.height / 4).min(118);
        let mut frames = vec![Rect::new(
            r.x,
            r.y,
            r.width,
            r.height.saturating_sub(h + gap),
        )];
        frames.extend(layout(
            Rect::new(r.x, r.y + (r.height - h) as i32, r.width, h),
            n - 1,
            false,
        ));
        return frames;
    }
    let mut best = 0.;
    let n = n as u32;
    let mut columns = 1;
    for cols in 1..=n {
        let rows = n.div_ceil(cols);
        let size = (r.width.saturating_sub((cols - 1) * gap) as f32 / cols as f32)
            .min(r.height.saturating_sub((rows - 1) * gap) as f32 * 16. / (9. * rows as f32));
        if size > best + 0.5 {
            columns = cols;
            best = size;
        }
    }
    let rows = n.div_ceil(columns);
    let w = (r.width - (columns - 1) * gap) / columns;
    let h = (r.height - (rows - 1) * gap) / rows;
    (0..n)
        .map(|i| {
            let row = i / columns;
            let len = columns.min(n - row * columns);
            Rect::new(
                r.x + ((columns - len) * (w + gap) / 2 + (i % columns) * (w + gap)) as i32,
                r.y + (row * (h + gap)) as i32,
                w,
                h,
            )
        })
        .collect()
}

fn fit(text: &str, size: u32, space: u32) -> String {
    if width(text, size) <= space {
        return text.into();
    }
    if space < width("…", size) {
        return String::new();
    }
    let mut result = String::new();
    for c in text.chars() {
        result.push(c);
        result.push('…');
        let too_wide = width(&result, size) > space;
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
    pub fn stage_visibility(&mut self, hidden: bool) {
        let obscured = hidden || !self.stage_panel();
        if let Some(v) = &mut self.voice {
            v.stage_hidden(obscured)
        }
    }
    pub fn stage_fullscreen(&self) -> bool {
        self.shell.media_open && self.shell.stage_full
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
    pub(super) fn stage_buttons(&self, v: &Controller) -> Vec<Button> {
        let r = self.stage_rect();
        let bottom = r.y + r.height as i32;
        let mut buttons = vec![];
        let screen = v.watching().is_some_and(|t| t.source == Source::Screen);
        let mut bar = vec![];
        if !v.push_to_talk() && !v.deaf {
            bar.push((
                MicToggle,
                if v.muted {
                    tr!("Włącz mikrofon", "Unmute mic", "Mikrofon an")
                } else {
                    tr!("Wycisz mikrofon", "Mute mic", "Mikrofon aus")
                },
            ));
        }
        bar.push((
            SoundToggle,
            if v.deaf {
                web!("shell.unmuteSound")
            } else {
                tr!("Wyłącz dźwięk", "Deafen", "Ton aus")
            },
        ));
        if v.camera() {
            if v.preview_only() && v.preview.is_some() {
                bar.push((
                    PublishCamera,
                    tr!("Nadaj obraz", "Start video", "Video starten"),
                ))
            }
            bar.push((StopCamera, web!("voiceBar.cameraStop")));
        } else {
            bar.push((
                Camera,
                tr!("Podgląd kamery", "Camera preview", "Kameravorschau"),
            ))
        }
        if v.sharing() {
            bar.push((StopScreen, web!("voiceBar.stopSharing")))
        } else if v.can_share_screen() && !self.social.private_fields() {
            bar.push((
                Share,
                tr!("Pokaż ekran…", "Share screen…", "Bildschirm teilen…"),
            ))
        }
        if screen {
            bar.push((
                ListenShare,
                if v.listening() {
                    tr!("Wycisz ekran", "Mute screen", "Bildschirm stumm")
                } else {
                    tr!("Dźwięk ekranu", "Screen audio", "Bildschirmton")
                },
            ))
        }
        if v.direct().is_none() && self.live.is_some() && !self.social.open {
            bar.push((Tune(24, true), web!("srv.sounds.title")));
            bar.push((Tune(26, true), web!("activities.title")))
        }
        if v.source().is_none() {
            bar.push((Devices, tr!("Urządzenia", "Devices", "Geräte")))
        } else {
            bar.push((AudioPage, tr!("Ustawienia", "Settings", "Einstellungen")))
        }
        bar.push((Hangup, tr!("Rozłącz", "Leave", "Auflegen")));
        let size = if r.width > 540 { 44 } else { 32 };
        let gap = if r.width > 540 { 8 } else { 3 };
        let w = (r.width - 16 + gap) / bar.len() as u32 - gap;
        let w = w.min(size);
        let start = r.x + ((r.width + gap - (w + gap) * bar.len() as u32) / 2) as i32;
        for (i, (c, title)) in bar.into_iter().enumerate() {
            buttons.push((
                c,
                Rect::new(
                    start + (i as u32 * (w + gap)) as i32,
                    bottom - 10 - size as i32,
                    w,
                    size,
                ),
                title,
            ))
        }
        let mut end = r.x + r.width as i32 - 8;
        let mut header = |c, title, w: u32| {
            end -= w as i32;
            buttons.push((c, Rect::new(end, r.y + 7, w, 30), title));
            end -= 5;
        };
        header(Media, web!("e2ee.safety.close"), 30);
        header(
            FullStage,
            if self.shell.stage_full {
                web!("common.reset")
            } else {
                web!("voiceBar.fullscreen")
            },
            30,
        );
        if v.page().1 > 1 {
            header(
                StagePage,
                tr!("Następna strona", "Next page", "Nächste Seite"),
                30,
            )
        }
        if let Some(t) = v.focused() {
            header(Grid, web!("stage.grid"), 30);
            if t.user != self.shell.me_id
                && let Some(i) = v.participants().iter().position(|m| m.user_id == t.user)
            {
                header(Level(i), tr!("Głośność", "Volume", "Lautstärke"), 54);
            }
        }
        let area = Rect::new(r.x + 10, r.y + 44, r.width - 20, r.height - 88 - size);
        for (i, frame) in layout(area, v.visible().len(), v.focused().is_some())
            .into_iter()
            .enumerate()
        {
            buttons.push((Tile(i), frame, ""))
        }
        buttons
    }
    pub(super) fn paint_stage(&self, s: &mut Surface, v: &Controller) {
        let r = self.stage_rect();
        s.rounded(r, if self.shell.stage_full { 0 } else { 16 }, PANEL);
        let buttons = self.stage_buttons(v);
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
        let (page, count) = v.page();
        let name = v
            .current
            .map_or(web!("dm.toolbar"), |i| v.rooms[i].name.as_str());
        let title = format!(
            "{}{}{}",
            if v.encrypted() { "E2EE · " } else { "" },
            name,
            if count > 1 {
                format!("   {}/{}", page + 1, count)
            } else {
                String::new()
            }
        );
        icon(
            s,
            if v.encrypted() { "lock" } else { "signal" },
            r.x + 14,
            r.y + 13,
            18,
            MINT,
        );
        let title = fit(&title, 16, (right - r.x - 44).max(0) as u32);
        label(s, r.x + 40, r.y + 11, right - 4, &title, 16, INK);
        let tiles = v.visible();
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
            tr_fmt!("Mów · {}", "Talk · {}", "Sprechen · {}", v.keys.label(4))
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
            let hot = hover == Some(c);
            if let Tile(i) = c {
                let tile = &tiles[i];
                let me = tile.user == self.shell.me_id;
                let member = v.participants().iter().find(|p| p.user_id == tile.user);
                let name = if me {
                    web!("srv.members.you")
                } else {
                    member.map_or(tr!("Uczestnik", "Participant", "Teilnehmer"), |m| {
                        m.display_name.as_str()
                    })
                };
                let muted = if me {
                    v.muted
                } else {
                    member.is_none_or(|m| m.muted)
                };
                let speaking = !muted && !tile.screen && v.speaking(&tile.user);
                let x = b.x + (b.width / 2) as i32;
                let y = b.y + (b.height / 2) as i32;
                s.rounded(b, 10, if hot { SOFT } else { ROOM });
                if let Some(pixels) = v.frame(tile) {
                    let w = b.width.min(b.height * 16 / 9);
                    let h = w * 9 / 16;
                    s.bitmap(
                        Rect::new(x - (w / 2) as i32, y - (h / 2) as i32, w, h),
                        960,
                        540,
                        pixels,
                        false,
                    );
                } else if tile.screen {
                    let text = if me {
                        tr!("Udostępniasz ekran", "Sharing screen", "Bildschirm geteilt")
                    } else if v.focused() == Some(tile) {
                        tr!("Łączenie…", "Connecting…", "Verbinde…")
                    } else {
                        tr!("Oglądaj ekran", "Watch screen", "Bildschirm ansehen")
                    };
                    if (44..84).contains(&b.height) {
                        icon(s, "monitor", x - 8, b.y + 5, 16, LILAC);
                    }
                    if b.height >= 84 {
                        icon(s, "monitor", x - 12, y - 27, 24, LILAC);
                    }
                    if b.height >= 64 && b.width >= 130 {
                        label(
                            s,
                            x - width(text, 13) as i32 / 2,
                            y + 2,
                            b.x + b.width as i32,
                            text,
                            13,
                            LILAC,
                        );
                    }
                } else {
                    let side = b
                        .width
                        .saturating_sub(12)
                        .min(b.height.saturating_sub(34))
                        .min(48);
                    if side >= 16 {
                        crate::view::avatar(
                            self,
                            s,
                            x - (side / 2) as i32,
                            y - (side / 2) as i32 - 6,
                            side,
                            &tile.user,
                            None,
                        );
                    }
                }
                let state = if tile.screen {
                    "screencast"
                } else if me && v.deaf {
                    "headphonesSlash"
                } else if muted {
                    "micSlash"
                } else if speaking {
                    "wave"
                } else {
                    "mic"
                };
                if b.height >= 28 {
                    let by = b.y + b.height as i32 - 26;
                    let w = (width(name, 12) + 32).min(b.width.saturating_sub(10));
                    s.rounded(Rect::new(b.x + 5, by, w, 21), 7, CANVAS);
                    icon(
                        s,
                        state,
                        b.x + 10,
                        by + 4,
                        14,
                        if tile.screen {
                            LILAC
                        } else if muted {
                            RED
                        } else if speaking {
                            MINT
                        } else {
                            BODY
                        },
                    );
                    let text = fit(name, 12, w.saturating_sub(28));
                    label(s, b.x + 28, by + 2, b.x + w as i32, &text, 12, INK);
                }
                if !tile.screen
                    && b.height >= 72
                    && v.activity
                        .as_ref()
                        .is_some_and(|a| a.participants.contains(&tile.user))
                {
                    s.rounded(Rect::new(b.x + 6, b.y + 6, 24, 24), 8, SOFT);
                    icon(s, "apps", b.x + 10, b.y + 10, 16, LILAC);
                }
                if speaking || hot {
                    s.border(b, 10, 2, if speaking { MINT } else { LILAC });
                }
                continue;
            }
            if hot {
                hint = title.into()
            }
            let glyph = match c {
                Media => "x",
                FullStage if self.shell.stage_full => "collapse",
                FullStage => "expand",
                StagePage => "arrowRight",
                Grid => "dashboard",
                MicToggle if v.muted => "micSlash",
                MicToggle => "mic",
                SoundToggle if v.deaf => "headphonesSlash",
                SoundToggle => "headphones",
                PublishCamera => "broadcast",
                StopCamera => "cameraSlash",
                Camera => "camera",
                Share => "screencast",
                StopScreen => "screencastOff",
                ListenShare if v.listening() => "volumeCross",
                ListenShare => "speaker",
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
                    b.y + 6,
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
        let top = r.y + r.height as i32 - if r.width > 540 { 78 } else { 66 };
        label(
            s,
            r.x + (r.width.saturating_sub(width(&hint, 12)) / 2) as i32,
            top,
            r.x + r.width as i32 - 5,
            &hint,
            12,
            BODY,
        );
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
                ListenShare,
                FullStage,
                Grid,
                Camera,
                Share,
                ConfirmShare,
                StopScreen,
                StopCamera,
            ] {
                let buttons = scene.media_buttons();
                for (i, (_, rect, _)) in buttons.iter().enumerate() {
                    assert!(
                        rect.x >= 0
                            && rect.y >= 0
                            && rect.x as u32 + rect.width <= w
                            && rect.y as u32 + rect.height <= h
                    );
                    assert!(
                        buttons[..i]
                            .iter()
                            .all(|(_, r, _)| r.intersection(*rect).is_none())
                    );
                }
                assert!(buttons.iter().any(|b| b.0 == c));
                scene.media_action(c);
                let v = scene.voice.as_ref().unwrap();
                match c {
                    ListenShare => assert!(v.listening()),
                    FullStage => assert!(scene.stage_fullscreen()),
                    Grid => assert!(!v.listening() && v.focused().is_none()),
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
        let mut frame = Surface::new(960, 540);
        frame.clear(rgb(22, 31, 53));
        frame.rounded(Rect::new(120, 90, 720, 360), 24, LILAC);
        let frame = frame.pixels().to_vec();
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

    #[test]
    #[ignore = "writes synthetic stage snapshots and records CPU command costs"]
    fn voice_stage_preview() {
        use std::{io::Write, time::Instant};
        let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
        for (w, h) in [(320, 300), (680, 680), (1440, 900)] {
            let mut scene = stage(w, h);
            for name in ["grid", "focus"] {
                if name == "focus" {
                    scene.media_action(Tile(0))
                }
                for i in 0..2 {
                    let mut frame = Surface::new(960, 540);
                    frame.clear(if i == 0 {
                        rgb(22, 31, 53)
                    } else {
                        rgb(16, 54, 70)
                    });
                    for j in 0..12 {
                        let size = 140 + 260 * ((j + i * 3) % 8) / 8;
                        frame.rounded(
                            Rect::new(24 + j as i32 * 77, 450 - size as i32, 64, size as u32),
                            9,
                            if i == 0 { LILAC } else { MINT },
                        );
                    }
                    let track = scene.voice.as_ref().unwrap().sources[i].clone();
                    scene.voice_update(Update::Picture(1, track, frame.pixels().to_vec()));
                }
                let mut s = Surface::new(w, h);
                scene.draw(&mut s);
                let mut file = std::io::BufWriter::new(
                    std::fs::File::create(dir.join(format!("{name}-{w}.ppm"))).unwrap(),
                );
                write!(file, "P6\n{w} {h}\n255\n").unwrap();
                for p in s.pixels().as_chunks::<4>().0 {
                    file.write_all(&p[..3]).unwrap()
                }
                let mut rec = Surface::recorder(w, h);
                let mut times = vec![];
                for n in 0..110 {
                    rec.reset();
                    let t = Instant::now();
                    scene.paint_media(&mut rec);
                    if n >= 10 {
                        times.push(t.elapsed())
                    }
                }
                times.sort();
                println!(
                    "{name} {w} sprites={} p50={:?} p95={:?}",
                    rec.sprites().len(),
                    times[49],
                    times[94]
                );
            }
        }
    }
}
