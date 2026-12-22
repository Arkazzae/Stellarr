//! `.sound-editor`: one sound on a page of its own: the way back, its symbol
//! and name, the stretch of the recording that plays, and saving.
use super::super::form::field_face;
use super::super::frame::{Frame, Paint, sized};
use super::super::panes::Button;
use super::super::piece::{Drawn, Piece, Said};
use super::super::typing::words_in;
use super::*;
use crate::chat_ops::card::Entry;
use crate::controls::{Place, State, Well};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{FAST, Pose};
use stellarr_ui::text::{Face, centred};

pub(super) struct Page {
    pub title: &'static str,
    pub glyph: String,
    /// Whether the emoji grid is open over it.
    pub picking: bool,
    /// How much of the name's limit is used.
    pub count: String,
    /// Where the recording comes from and how long it is.
    pub source: String,
    pub peaks: Vec<f32>,
    /// The kept stretch in seconds, and the whole recording.
    pub start: f64,
    pub end: f64,
    pub duration: f64,
    pub listen: Button,
    pub buttons: [Button; 2],
    /// It is being saved and holds still until the answer.
    pub off: bool,
}
/// Under the web's 480 px.
pub(super) fn narrow(f: &Frame) -> bool {
    f.full && f.dialog.width < 480
}
/// `.sound-label`.
const LABEL: Face = Face::new(12, 600);
const SMALL: Face = Face::regular(12);
const VALUE: Face = Face::new(12, 500).tabular();
const COUNT: Face = Face::regular(11).tabular();
/// A line of 12 px text.
const LINE_HIGH: u32 = 19;

/// `m:ss.cc`, as the web reads out where a clip is cut.
fn timecode(value: f64) -> String {
    let hundredths = (value.max(0.) * 100.).round() as u64;
    let (minutes, rest) = (hundredths / 6000, hundredths % 6000);
    format!("{minutes}:{:02}.{:02}", rest / 100, rest % 100)
}

impl Piece for Page {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        let (x, w) = (at.x, at.width.min(680));
        let right = x + w as i32;
        let (touch, narrow) = (f.touch, narrow(f));
        let line = |f: &mut Frame, r: Rect, text: String, face: Face, ink: Color| {
            f.paint.push(Paint::Faced(r, text, face, r.height, ink));
        };
        let mut y = at.y;
        let back = Leave { off: self.off };
        let r = Rect::new(x - 8, y, back.width(), if touch { 44 } else { 32 });
        f.targets.push((r, Hit::Back, true));
        f.paint.push(Paint::Own(r, Box::new(back)));
        y += r.height as i32 + 12;
        let title = Rect::new(x, y, w, 26);
        line(f, title, self.title.into(), Face::new(16, 600), INK);
        y += 26 + 20;

        // The symbol beside the name, each under its label.
        let (side, high) = if touch { (48, 44) } else { (44, 40) };
        let left = x + side as i32 + 12;
        let long = (right - left).max(1) as u32;
        let label = Rect::new(x, y, side + 8, LINE_HIGH);
        line(f, label, web!("settings.soundSymbol").into(), LABEL, BODY);
        let label = Rect::new(left, y, long, LINE_HIGH);
        line(f, label, web!("settings.soundName").into(), LABEL, BODY);
        y += LINE_HIGH as i32 + 8;
        let pick = Rect::new(x, y, side, high);
        f.targets.push((pick, Hit::Act(Act::SoundGlyph), true));
        f.paint.push(Paint::Own(
            pick,
            Box::new(Symbol {
                glyph: self.glyph,
                open: self.picking,
                off: self.off,
            }),
        ));
        let name = Rect::new(left, y, long, high);
        f.targets.push((name, Hit::Field(LOOSE), true));
        f.paint.push(Paint::Own(
            name,
            Box::new(Called {
                count: self.count,
                off: self.off,
            }),
        ));
        y += high as i32 + 20;

        // The recording, with where it comes from at the end of its label's
        // line, or under it where there is no room.
        let label = web!("settings.soundClip");
        let own = LABEL.width(label) + 1;
        line(
            f,
            Rect::new(x, y, own, LINE_HIGH),
            label.into(),
            LABEL,
            BODY,
        );
        let room = if narrow {
            w
        } else {
            w.saturating_sub(own + 12).max(60)
        };
        let lines: Vec<String> = SMALL.wrap(&self.source, room).map(String::from).collect();
        if narrow {
            y += LINE_HIGH as i32 + 4;
        }
        for text in &lines {
            let long = SMALL.width(text);
            let from = if narrow { x } else { right - long as i32 };
            let r = Rect::new(from, y, long, LINE_HIGH);
            line(f, r, text.clone(), SMALL, DIM);
            y += LINE_HIGH as i32;
        }
        y += 8;
        let wave = Rect::new(x, y, w, 112);
        let part = |value: f64| (value / self.duration.max(f64::EPSILON)).clamp(0., 1.);
        let kept = (part(self.start), part(self.end));
        place_wave(f, wave, self.peaks, kept, [self.start, self.end]);
        y += 112 + 8;

        // How the clip is cut, with the way to hear it at the end.
        let times = [
            (web!("settings.soundStart"), self.start),
            (web!("settings.soundLength"), self.end - self.start),
            (web!("settings.soundEnd"), self.end),
        ];
        let hear = (sized(&self.listen), if touch { 44 } else { 32 });
        let space = SMALL.width(" ") + 4;
        let words: Vec<_> = times
            .iter()
            .map(|(label, value)| {
                let value = seconds(*value);
                (SMALL.width(label) + space, VALUE.width(&value), value)
            })
            .collect();
        // Where each stands and in which row, the button last.
        let mut spots = vec![];
        let (mut across, mut row) = (0, 0);
        let widths = words.iter().map(|w| w.0 + w.1).chain([hear.0]);
        for wide in widths {
            if across > 0 && across + wide > w {
                (across, row) = (0, row + 1);
            }
            spots.push((across, row));
            across += wide + 20;
        }
        let last = row;
        // The button makes its row taller than a line of the times.
        let drop = |row: i32| y + row * (LINE_HIGH as i32 + 8);
        let lead = |row: i32| {
            if row == last {
                (hear.1 - LINE_HIGH) as i32 / 2
            } else {
                0
            }
        };
        for (((label, _), (before, wide, value)), (across, row)) in
            times.iter().zip(words).zip(&spots)
        {
            let top = drop(*row) + lead(*row);
            let r = Rect::new(x + *across as i32, top, before, LINE_HIGH);
            line(f, r, (*label).into(), SMALL, DIM);
            let r = Rect::new(r.x + before as i32, top, wide, LINE_HIGH);
            line(f, r, value, VALUE, BODY);
        }
        let r = Rect::new(right - hear.0 as i32, drop(last), hear.0, hear.1);
        f.targets.push((r, Hit::Act(self.listen.act.clone()), true));
        f.paint.push(Paint::Button(r, self.listen));
        y = r.y + hear.1 as i32 + 20 + 4;

        // The ways on share the row on a narrow phone.
        let sizes = self.buttons.each_ref().map(sized);
        let tall = Place::Sheet.height(&self.buttons[0].control());
        let (sizes, tall) = if narrow {
            ([(w - 8) / 2; 2], 44)
        } else {
            (sizes, tall)
        };
        let mut left = right - (sizes[0] + 8 + sizes[1]) as i32;
        for (b, wide) in self.buttons.into_iter().zip(sizes) {
            let r = Rect::new(left, y, wide, tall);
            f.targets.push((r, Hit::Act(b.act.clone()), true));
            f.paint.push(Paint::Button(r, b));
            left += wide as i32 + 8;
        }
        (y - at.y) as u32 + tall
    }
    #[cfg(test)]
    fn words(&self) -> String {
        let times = [self.start, self.end - self.start, self.end].map(seconds);
        let [cancel, save] = &self.buttons;
        format!(
            "{} | {} {} | {} | {} | {} | {} | {}",
            self.title,
            self.glyph,
            self.count,
            self.source,
            times.join(" "),
            self.listen.label,
            cancel.label,
            save.label
        )
    }
}

/// `.sound-back`: the way back to the list.
struct Leave {
    off: bool,
}
const OUT: Face = Face::regular(13);
impl Leave {
    fn width(&self) -> u32 {
        6 + 16 + 6 + OUT.width(web!("settings.allSounds")) + 10
    }
}
impl Drawn for Leave {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, at: State) {
        let hot = at.hot && !self.off;
        if hot {
            s.rounded(r, 10, OVER);
        }
        let ink = if hot { INK } else { BODY };
        let y = r.y + (r.height as i32 - 16) / 2;
        icon(s, "caretL", r.x + 6, y, 16, ink);
        let y = r.y + centred(13, r.height);
        OUT.draw(s, r.x + 28, y, web!("settings.allSounds"), ink);
        if at.focus {
            c.kit(Place::Sheet, SHEET).ring(s, r, 10);
        }
    }
    fn said(&self) -> Said {
        Said {
            name: web!("settings.allSounds").into(),
            off: self.off,
            ..Said::default()
        }
    }
}
/// `.sound-glyph-pick`: the symbol, which opens the emoji grid.
struct Symbol {
    glyph: String,
    open: bool,
    off: bool,
}
impl Drawn for Symbol {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, at: State) {
        let lit = self.open || at.hot && !self.off;
        let edge = if lit {
            c.appearance.tones.line_strong
        } else {
            c.appearance.colors[3]
        };
        let edge = s.ease("sheet.sound.symbol", (), edge, FAST);
        s.group(Pose::faded(if self.off { 0.55 } else { 1. }), r, |s| {
            s.rounded(r, 10, FIELD);
            s.border(r, 10, 1, edge);
            let x = r.x + (r.width as i32 - width(&self.glyph, 20) as i32) / 2;
            let y = r.y + centred(20, r.height);
            s.with_clip(r, |s| draw(s, x, y, &self.glyph, 20, INK));
        });
        if at.focus {
            c.kit(Place::Sheet, SHEET).ring(s, r, 10);
        }
    }
    fn said(&self) -> Said {
        Said {
            name: web!("settings.chooseSoundEmoji").into(),
            open: Some(self.open),
            off: self.off,
            ..Said::default()
        }
    }
}
/// `.sound-name-field`: the name, with how much of its limit it takes.
struct Called {
    count: String,
    off: bool,
}
impl Drawn for Called {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, at: State) {
        let focus = !self.off && c.sheet.focus == Some(Hit::Field(LOOSE));
        let state = State { focus, ..at };
        c.kit(Place::Sheet, SHEET)
            .field(s, r, Well::Set, state, false);
        if let Some((words, entry)) = self.entry(c, r) {
            c.paint_entry(s, words, &entry, focus);
        }
        let x = r.x + r.width as i32 - 12 - COUNT.width(&self.count) as i32;
        COUNT.draw(s, x, r.y + centred(11, r.height), &self.count, DIM);
    }
    fn entry(&self, c: &ChatScene, r: Rect) -> Option<(Rect, Entry<Hit>)> {
        let draft = c.sheet.field(LOOSE);
        let entry = Entry::new(Hit::Field(LOOSE), draft, "", field_face(c.geometry.w));
        // 56 px stay free at the end for the count.
        let room = Rect::new(r.x, r.y, r.width.saturating_sub(42), r.height);
        Some((words_in(room, 15), entry))
    }
    fn said(&self) -> Said {
        Said {
            name: web!("settings.soundName").into(),
            detail: self.count.clone(),
            off: self.off,
            ..Said::default()
        }
    }
}

/// `.wave-editor`: the bars, the kept stretch and a handle at each of its
/// ends, as targets the pointer and the keys can hold.
fn place_wave(f: &mut Frame, r: Rect, peaks: Vec<f32>, kept: (f64, f64), cut: [f64; 2]) {
    let plot = Rect::new(r.x + 10, r.y + 12, r.width.saturating_sub(20), 88);
    let x = |p: f64| plot.x + (p * plot.width as f64).round() as i32;
    let (a, b) = (x(kept.0), x(kept.1));
    f.paint
        .push(Paint::Own(r, Box::new(Wave { plot, peaks, kept })));
    let [start, end] = cut.map(timecode);
    let both = format!("{start}–{end}");
    let wide = if f.touch { 44 } else { 18 };
    let clamp = |at: i32| {
        let left = at - wide as i32 / 2;
        Rect::new(left, plot.y - 6, wide, plot.height + 12)
    };
    let held = Rect::new(a, plot.y, (b - a).max(1) as u32, plot.height);
    for (edge, r, name, value) in [
        (Edge::Selection, held, web!("waveform.selection"), both),
        (Edge::Start, clamp(a), web!("waveform.start"), start),
        (Edge::End, clamp(b), web!("waveform.end"), end),
    ] {
        f.targets.push((r, Hit::Trim(edge), true));
        f.paint
            .push(Paint::Own(r, Box::new(Handle { edge, name, value })));
    }
    f.wave = Some(plot);
}
struct Wave {
    plot: Rect,
    peaks: Vec<f32>,
    /// The kept stretch, as parts of the whole.
    kept: (f64, f64),
}
impl Drawn for Wave {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, _: State) {
        s.rounded(r, 10, FIELD);
        s.border(r, 10, 1, LINE);
        let plot = self.plot;
        // Two parts of bar to one of gap.
        let count = self.peaks.len().max(1);
        let step = plot.width as f32 / count as f32;
        let bar = (step * 2. / 3.).max(1.) as u32;
        for (i, peak) in self.peaks.iter().enumerate() {
            let peak = peak.clamp(0.04, 1.);
            let high = ((peak * plot.height as f32) as u32).max(1);
            let x = plot.x + (i as f32 * step) as i32;
            let y = plot.y + (plot.height as i32 - high as i32) / 2;
            // A bar is part of the clip when its middle is.
            let middle = (i as f64 + 0.5) / count as f64;
            let kept = middle >= self.kept.0 && middle <= self.kept.1;
            let ink = if kept {
                BRAND
            } else {
                c.appearance.tones.line_strong
            };
            s.fill(Rect::new(x, y, bar, high), ink);
        }
    }
}
/// One end of the kept stretch, or all of it.
struct Handle {
    edge: Edge,
    name: &'static str,
    value: String,
}
impl Drawn for Handle {
    fn draw(&self, _: &ChatScene, s: &mut Surface, r: Rect, at: State) {
        let bar = if self.edge == Edge::Selection {
            r
        } else {
            let bar = Rect::new(r.x + r.width as i32 / 2 - 2, r.y, 4, r.height);
            s.rounded(bar, 2, INK);
            bar
        };
        if at.focus {
            let ring = Rect::new(bar.x - 2, bar.y - 2, bar.width + 4, bar.height + 4);
            s.border(ring, 4, 2, BRAND);
        }
    }
    fn said(&self) -> Said {
        Said {
            name: self.name.into(),
            detail: self.value.clone(),
            ..Said::default()
        }
    }
}
