//! How a player looks, after the web's `.att-audio` and `.att-video`: a
//! sound's card with its waveform and time, a video's picture with the bar
//! of controls along its foot, shown while the pointer or the keyboard is
//! on it.
use super::*;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{baseline, centred};

const VEIL: Color = Color::rgba(9, 9, 11, 191);
const VEIL_HOT: Color = Color::rgba(9, 9, 11, 232);
const ON_VEIL: Color = rgb(244, 244, 245);
const EDGE: Color = Color::rgba(244, 244, 245, 61);
const TRACK: Color = Color::rgba(244, 244, 245, 90);

/// The waveform's bars: a floor that keeps silence a line, and the range
/// above it.
const BAR_FLOOR: f32 = 3.;
const BAR_RANGE: f32 = 19.;

/// The words in a sound's time slot: why it does not play, that it is on
/// its way, or the time against the length. At `preview`, the time a click
/// there would go to.
pub(super) fn sound_time(f: &Attachment, clip: Option<&Clip>, preview: Option<f64>) -> String {
    let state = clip.map(|c| &c.state);
    if state.is_some_and(|s| s.failed || s.fetch_failed) {
        return web!("attachment.playbackError").into();
    }
    if state.is_some_and(|s| s.loading) {
        return web!("common.loading").into();
    }
    let Some(total) = total(f, clip) else {
        return String::new();
    };
    let now = match (preview, clip) {
        (Some(at), _) => at,
        (None, Some(c)) => c.state.position,
        (None, None) => 0.,
    };
    format!("{} / {total}", clock(now))
}

/// The download link under the words of a video that cannot be played.
pub(super) fn fallback_link(card: Rect) -> Rect {
    let w = width(web!("common.download"), 13);
    Rect::new(
        card.x + (card.width as i32 - w as i32) / 2,
        card.y + card.height as i32 / 2 + 8,
        w,
        20,
    )
}

/// A thin bar with what has passed in the accent and a round thumb, as the
/// web's range inputs.
fn slider(s: &mut Surface, r: Rect, value: f64, rest: Color, thumb: Color) {
    let mid = r.y + r.height as i32 / 2;
    let track = Rect::new(r.x, mid - 1, r.width, 3);
    s.rounded(track, 1, rest);
    let done = (value.clamp(0., 1.) * r.width as f64).round() as u32;
    if done > 0 {
        s.rounded(
            Rect {
                width: done,
                ..track
            },
            1,
            BRAND,
        );
    }
    let x = (r.x + done as i32 - 5).clamp(r.x, r.x + r.width as i32 - 10);
    s.rounded(Rect::new(x, mid - 5, 10, 10), 5, thumb);
}

/// The keyboard's ring around a part.
fn ring(s: &mut Surface, r: Rect, radius: u32) {
    s.border(
        Rect::new(r.x - 2, r.y - 2, r.width + 4, r.height + 4),
        radius + 2,
        2,
        LILAC,
    );
}

/// `picture`'s place inside `area` at its own shape, as `object-fit:
/// contain`.
fn contain(area: Rect, w: u32, h: u32) -> Rect {
    let scale = (area.width as f64 / w.max(1) as f64).min(area.height as f64 / h.max(1) as f64);
    let (dw, dh) = (
        (w as f64 * scale).round().max(1.) as u32,
        (h as f64 * scale).round().max(1.) as u32,
    );
    Rect::new(
        area.x + (area.width as i32 - dw as i32) / 2,
        area.y + (area.height as i32 - dh as i32) / 2,
        dw,
        dh,
    )
}

impl ChatScene {
    /// Draws a player in place of the file card; false when the file is
    /// not one that plays. `key` is the row and attachment of a channel
    /// row, whose parts take the keyboard.
    pub(crate) fn draw_clip_card(
        &self,
        s: &mut Surface,
        f: &Attachment,
        key: Option<(usize, usize)>,
        x: i32,
        y: i32,
        w: u32,
    ) -> bool {
        let Some((cw, ch)) = card_size(f, w) else {
            return false;
        };
        let card = Rect::new(x, y, cw, ch);
        match plays(f) {
            Some(Kind::Video) => self.paint_clip_video(s, f, key, card),
            _ => self.paint_clip_sound(s, f, key, card),
        }
        true
    }
    /// Whether `part` of this player has the keyboard.
    fn clip_focused(&self, key: Option<(usize, usize)>, part: Part) -> bool {
        key.is_some_and(|(i, n)| self.focus.focused == Some(Control::Clip(i, n, part)))
    }
    fn clip_pointed(&self, r: Rect) -> bool {
        self.pointer.is_some_and(|(x, y)| r.contains(x, y))
    }

    fn paint_clip_sound(
        &self,
        s: &mut Surface,
        f: &Attachment,
        key: Option<(usize, usize)>,
        card: Rect,
    ) {
        let clip = self.clip(&f.id);
        let state = clip.map(|c| &c.state);
        s.rounded(card, 10, PANEL);
        s.border(card, 10, 1, LINE);
        let time = sound_time(f, clip, None);
        let parts = sound_parts(f, card, &time);
        let rect = |p: Part| parts.iter().find(|(q, _)| *q == p).map(|(_, r)| *r);
        let failed = state.is_some_and(|s| s.failed);
        // Play: the accent circle, faded when the file cannot be played.
        if let Some(r) = rect(Part::Play) {
            let playing = state.is_some_and(|s| s.playing);
            let fill = if failed || state.is_some_and(|s| s.loading) {
                OVER
            } else {
                BRAND
            };
            s.rounded(r, 16, fill);
            icon(
                s,
                if playing { "pause" } else { "play" },
                r.x + 9,
                r.y + 9,
                14,
                if fill == BRAND { ON_BRAND } else { DIM },
            );
            if self.clip_focused(key, Part::Play) {
                ring(s, r, 16);
            }
        }
        // The waveform: what has played, what a click would add, what is
        // ahead, and a line where the pointer is.
        let seekable = self.clip_seekable(f);
        let drag = self
            .clips
            .drag
            .as_ref()
            .filter(|d| d.id == f.id && d.part == Part::Seek);
        if let Some(wave) = rect(Part::Seek) {
            let hover = drag.map(|d| d.ratio).or_else(|| {
                self.pointer
                    .filter(|&(x, y)| seekable && wave.contains(x, y))
                    .map(|(x, _)| along(wave, x))
            });
            let peaks = clip
                .and_then(|c| c.peaks.as_deref())
                .map(<[f32]>::to_vec)
                .unwrap_or_else(|| vec![media::peaks::PLACEHOLDER; media::peaks::BAR_COUNT]);
            let bars = peaks.len().max(1);
            let progress = state.map_or(0., |s| s.progress());
            let played = (progress * bars as f64).round() as usize;
            let previewed = hover.map(|h| (h * bars as f64).round() as usize);
            let step = (wave.width as f64 + 2.) / bars as f64;
            for (k, peak) in peaks.iter().enumerate() {
                let left = wave.x + (k as f64 * step).round() as i32;
                let right = wave.x + ((k + 1) as f64 * step - 2.).round() as i32;
                let h = (BAR_FLOOR + (peak.clamp(0., 1.) * BAR_RANGE).round()) as u32;
                let bar = Rect::new(
                    left,
                    wave.y + (24 - h as i32) / 2,
                    (right - left).max(1) as u32,
                    h,
                );
                let color = if k < played {
                    BRAND
                } else if previewed.is_some_and(|p| k < p) {
                    SOFT
                } else {
                    LINE
                };
                s.rounded(bar, 1, color);
            }
            if let Some(h) = hover {
                let x = wave.x + (h * wave.width as f64).round() as i32 - 1;
                s.rounded(Rect::new(x, wave.y, 2, 24), 1, INK);
            }
            if self.clip_focused(key, Part::Seek) && seekable {
                ring(s, wave, 3);
            }
            // The time, against the right edge of its slot.
            let preview = hover.map(|h| h * state.map_or(0., |s| s.duration));
            let shown = sound_time(f, clip, preview.filter(|_| seekable));
            let size = if failed { 11 } else { 12 };
            let color = if failed || state.is_some_and(|s| s.fetch_failed) {
                RED
            } else if hover.is_some() && seekable {
                LILAC
            } else {
                DIM
            };
            let right = card.x + card.width as i32 - 13;
            draw(
                s,
                right - width(&shown, size) as i32,
                card.y + 19,
                &shown,
                size,
                color,
            );
        }
        // The foot: what the file is, then its volume and download.
        let foot = card.y + 52;
        let mut x = card.x + 13;
        let end = rect(Part::Mute).map_or(card.x + card.width as i32 - 13, |r| r.x - 10);
        if f.is_voice_message {
            icon(s, "mic", x, foot + 3, 12, DIM);
            x += 19;
        }
        let name = if f.is_voice_message {
            web!("attachment.voiceMessageLabel").to_string()
        } else {
            f.name.clone()
        };
        let text_y = if f.is_voice_message {
            foot + 1
        } else {
            foot + 5
        };
        view::label(s, x, text_y, end, &name, 12, BODY);
        if !f.is_voice_message {
            let size = format!("·  {} KB", f.size.div_ceil(1024));
            let after = x + width(&name, 12) as i32 + 7;
            if after + (width(&size, 12) as i32) < end {
                draw(s, after, text_y, &size, 12, DIM);
            }
        }
        if !failed {
            self.paint_clip_volume(s, f, key, &parts, DIM, LILAC, LINE);
        }
        if let Some(r) = rect(Part::Download) {
            icon(s, "download", r.x + 6, r.y + 6, 14, DIM);
            if self.clip_focused(key, Part::Download) {
                ring(s, r, 13);
            }
        }
    }

    /// The mute button and the volume slider, where the parts place them.
    #[allow(clippy::too_many_arguments)]
    fn paint_clip_volume(
        &self,
        s: &mut Surface,
        f: &Attachment,
        key: Option<(usize, usize)>,
        parts: &[(Part, Rect)],
        ink: Color,
        thumb: Color,
        rest: Color,
    ) {
        let level = self
            .clips
            .drag
            .as_ref()
            .filter(|d| d.id == f.id && d.part == Part::Volume)
            .map(|d| d.ratio)
            .unwrap_or_else(|| self.clip(&f.id).map_or(1., |c| c.state.volume()));
        for (part, r) in parts {
            match part {
                Part::Mute => {
                    let name = if (level * 100.).round() == 0. {
                        "volumeCross"
                    } else {
                        "speaker"
                    };
                    icon(
                        s,
                        name,
                        r.x + (r.width as i32 - 14) / 2,
                        r.y + (r.height as i32 - 14) / 2,
                        14,
                        ink,
                    );
                    if self.clip_focused(key, Part::Mute) || self.clip_viewer_focus(*part) {
                        ring(s, *r, 6);
                    }
                }
                Part::Volume => {
                    slider(s, *r, level, rest, thumb);
                    if self.clip_focused(key, Part::Volume) || self.clip_viewer_focus(*part) {
                        ring(s, *r, 4);
                    }
                }
                _ => {}
            }
        }
    }
    fn clip_viewer_focus(&self, part: Part) -> bool {
        self.clips
            .full
            .as_ref()
            .is_some_and(|f| f.focus == Some(part))
    }

    fn paint_clip_video(
        &self,
        s: &mut Surface,
        f: &Attachment,
        key: Option<(usize, usize)>,
        card: Rect,
    ) {
        s.rounded(card, 10, CANVAS);
        let stage = inner(card);
        s.with_clip(stage, |s| self.paint_clip_stage(s, f, key, stage, false));
        s.border(card, 10, 1, LINE);
    }

    /// A video's picture and, while pointed at or reached by the keyboard,
    /// its controls; or why it cannot be played.
    fn paint_clip_stage(
        &self,
        s: &mut Surface,
        f: &Attachment,
        key: Option<(usize, usize)>,
        stage: Rect,
        full: bool,
    ) {
        let clip = self.clip(&f.id);
        let state = clip.map(|c| &c.state);
        // The newest picture, else the uploader's poster.
        if let Some(p) = clip.and_then(|c| c.picture.as_ref()) {
            s.bitmap(
                contain(stage, p.width, p.height),
                p.width,
                p.height,
                &p.rgba,
                false,
            );
        } else if let Some(path) = f.poster() {
            self.draw_preview_image(s, &path, stage, true);
        }
        let name = spoken_name(f);
        if let Some(state) = state.filter(|s| s.failed) {
            s.fill(stage, VEIL);
            // A format no FFmpeg here reads says so and points to the
            // download, in up to three lines above it.
            let words = if state.unsupported {
                web!("attachment.formatUnsupported").to_owned()
            } else {
                tr_fmt!(
                    "Nie można odtworzyć {}",
                    "Cannot play {}",
                    "{} kann nicht wiedergegeben werden",
                    name
                )
            };
            let room = stage.width.saturating_sub(24);
            let lines: Vec<&str> = wrap(&words, 13, room).take(3).collect();
            let cx = stage.x + stage.width as i32 / 2;
            let cy = stage.y + stage.height as i32 / 2;
            let top = cy - 16 - 17 * (lines.len() as i32 - 1);
            s.with_clip(
                Rect::new(stage.x + 12, top - 2, room, 17 * lines.len() as u32 + 7),
                |s| {
                    for (n, line) in lines.iter().enumerate() {
                        draw(
                            s,
                            cx - width(line, 13) as i32 / 2,
                            top + 17 * n as i32,
                            line,
                            13,
                            ON_VEIL,
                        )
                    }
                },
            );
            if !full {
                let link = fallback_link(Rect::new(
                    stage.x - 1,
                    stage.y - 1,
                    stage.width + 2,
                    stage.height + 2,
                ));
                draw(s, link.x, link.y, web!("common.download"), 13, ON_VEIL);
                let line = link.y + baseline(13) + 1;
                s.fill(Rect::new(link.x, line, link.width, 1), ON_VEIL);
                if self.clip_focused(key, Part::Download) {
                    ring(s, link, 3);
                }
            }
            return;
        }
        let parts = video_parts(stage, full);
        let rect = |p: Part| parts.iter().find(|(q, _)| *q == p).map(|(_, r)| *r);
        let focused = |p: Part| {
            if full {
                self.clip_viewer_focus(p)
            } else {
                self.clip_focused(key, p)
            }
        };
        let playing = state.is_some_and(|s| s.playing);
        let pointed = self.clip_pointed(stage);
        let dragging = self.clips.drag.as_ref().is_some_and(|d| d.id == f.id);
        let reached = [Part::Seek, Part::Play, Part::Mute, Part::Volume, Part::Full]
            .into_iter()
            .any(focused);
        // The round mark in the middle, hidden while it plays unless the
        // picture itself has the keyboard.
        if !playing || focused(Part::Surface) {
            let mark = Rect::new(
                stage.x + stage.width as i32 / 2 - 29,
                stage.y + stage.height as i32 / 2 - 29,
                58,
                58,
            );
            let hot = pointed || focused(Part::Surface);
            s.rounded(mark, 29, if hot { BRAND } else { VEIL_HOT });
            if !hot {
                s.border(mark, 29, 1, EDGE);
            }
            icon(
                s,
                if playing { "pause" } else { "play" },
                mark.x + 17,
                mark.y + 17,
                24,
                if hot { ON_BRAND } else { ON_VEIL },
            );
            if focused(Part::Surface) {
                ring(s, mark, 29);
            }
        }
        // News of the file under way, in the corner.
        if let Some(words) = state.and_then(|s| {
            if s.loading {
                Some(web!("common.loading"))
            } else if s.fetch_failed {
                Some(web!("attachment.playbackError"))
            } else {
                None
            }
        }) {
            let w = width(words, 11) + 12;
            let badge = Rect::new(
                stage.x + stage.width as i32 - 8 - w as i32,
                stage.y + stage.height as i32 - 8 - 18,
                w,
                18,
            );
            s.rounded(badge, 4, VEIL_HOT);
            draw(
                s,
                badge.x + 6,
                badge.y + centred(11, badge.height),
                words,
                11,
                ON_VEIL,
            );
        }
        if !(pointed || reached || dragging) {
            return;
        }
        // The controls over a fade to the veil.
        let top = rect(Part::Seek).map_or(stage.y, |r| r.y - 14);
        let tall = (stage.y + stage.height as i32 - top).max(0) as u32;
        for band in 0..8u32 {
            let y = top + (band * tall / 8) as i32;
            let next = top + ((band + 1) * tall / 8) as i32;
            let alpha = (191 * (band + 1).min(4) / 4) as u8;
            s.fill(
                Rect::new(stage.x, y, stage.width, (next - y).max(0) as u32),
                Color::rgba(9, 9, 11, alpha),
            );
        }
        let duration = state.map_or(0., |s| s.duration);
        if let Some(r) = rect(Part::Seek) {
            let value = self
                .clips
                .drag
                .as_ref()
                .filter(|d| d.id == f.id && d.part == Part::Seek)
                .map(|d| d.ratio)
                .unwrap_or_else(|| state.map_or(0., |s| s.progress()));
            slider(s, r, value, TRACK, LILAC);
            if focused(Part::Seek) {
                ring(s, r, 4);
            }
        }
        if let Some(r) = rect(Part::Play) {
            icon(
                s,
                if playing { "pause" } else { "play" },
                r.x + 8,
                r.y + 8,
                14,
                ON_VEIL,
            );
            if focused(Part::Play) {
                ring(s, r, 6);
            }
        }
        // The time, unless the stage is too narrow for it.
        if stage.width >= 210 || full {
            let now = clock(state.map_or(0., |s| s.position));
            let words = match total(f, clip) {
                Some(total) if duration > 0. || f.duration().is_some() => {
                    format!("{now} / {total}")
                }
                _ => now,
            };
            let x = rect(Part::Play).map_or(stage.x + 8, |r| r.x + r.width as i32 + 5);
            let end = rect(Part::Mute).map_or(stage.x + stage.width as i32, |r| r.x - 4);
            view::label(
                s,
                x,
                rect(Part::Play).map_or(stage.y, |r| r.y + centred(12, r.height)),
                end,
                &words,
                12,
                ON_VEIL,
            );
        }
        self.paint_clip_volume_on_veil(s, f, key, &parts, full);
        if let Some(r) = rect(Part::Full) {
            icon(
                s,
                if full { "collapse" } else { "expand" },
                r.x + 7,
                r.y + 7,
                16,
                ON_VEIL,
            );
            if focused(Part::Full) {
                ring(s, r, 6);
            }
        }
    }
    fn paint_clip_volume_on_veil(
        &self,
        s: &mut Surface,
        f: &Attachment,
        key: Option<(usize, usize)>,
        parts: &[(Part, Rect)],
        full: bool,
    ) {
        let key = if full { None } else { key };
        self.paint_clip_volume(s, f, key, parts, ON_VEIL, LILAC, TRACK);
    }

    /// The video over the whole window, while it is open.
    pub(crate) fn paint_clip_viewer(&self, s: &mut Surface) -> bool {
        let Some((m, n, stage)) = self.clip_viewer_stage() else {
            return false;
        };
        s.clear(CANVAS);
        let f = &m.attachments[n];
        s.with_clip(stage, |s| self.paint_clip_stage(s, f, None, stage, true));
        true
    }
}
