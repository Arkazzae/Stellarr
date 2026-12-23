//! Where the pane's parts stand, after the web's `settings.css` and
//! `PaletteBoard.module.css`.
use super::super::rows::{LABEL, Rows, SENTENCE, Seat, Words, px, snap};
use super::super::wallpaper::Source;
use super::*;
use crate::controls::{Button, Look, Place};
use stellarr_client::chat_ops::appearance::ROLES;
use stellarr_ui::text::Face;

/// `.ap-stage`, and on a phone, where only the room is left of it.
const STAGE: u32 = 268;
const STAGE_PHONE: u32 = 216;
/// `.ap-tile`: its border and padding, the swatch, 8 px and a line of 20.8.
const TILE: i32 = px(90) + 51;
/// A role: its chip, name and code.
const ROLE: i32 = px(79) + 51;
/// The words beside a row's controls keep this much room. On the web they
/// can be left with less than fifty in a window of 800.
const COPY: u32 = 160;
/// `.vad-range` in a row, and what stands beside it.
const TRACK: u32 = 129;
pub(super) const READING: u32 = 44;

/// `GROUPS`: the roles in the order a palette is built up.
const GROUPS: [&str; 4] = ["backgrounds", "text", "borders", "semantic"];

pub(super) fn group_name(group: &str) -> &'static str {
    match group {
        "backgrounds" => web!("theme.paletteBackgrounds"),
        "text" => web!("theme.paletteText"),
        "borders" => web!("theme.paletteBorders"),
        _ => web!("theme.paletteStates"),
    }
}
pub(super) fn role_name(i: usize) -> &'static str {
    match ROLES[i].1 {
        "darkest" => web!("theme.color.darkest"),
        "dark" => web!("theme.color.dark"),
        "primary" => web!("theme.color.primary"),
        "secondary" => web!("theme.color.secondary"),
        "tertiary" => web!("theme.color.tertiary"),
        "hover" => web!("theme.color.hover"),
        "active" => web!("theme.color.active"),
        "floating" => web!("theme.color.floating"),
        "normal" => web!("theme.color.normal"),
        "muted" => web!("theme.color.muted"),
        "faint" => web!("theme.color.faint"),
        "subtle" => web!("theme.color.subtle"),
        "default" => web!("theme.color.default"),
        "strong" => web!("theme.color.strong"),
        "success" => web!("theme.color.success"),
        "warning" => web!("theme.color.warning"),
        "danger" => web!("theme.color.danger"),
        _ => web!("theme.color.info"),
    }
}
/// The sample before a text size, set in the size it offers.
pub(super) fn sample(size: i8) -> Face {
    let theme = Theme {
        size,
        ..Default::default()
    };
    Type::from(theme).weighing(600).tracking(-10)
}
/// What stands before the words of a joined pill's choice, and its width.
pub(super) fn lead(knob: Knob) -> u32 {
    match knob {
        Knob::Scheme(_) => 16,
        Knob::Size(size) => sample(size).width("Aa").max(22),
        _ => 0,
    }
}
pub(super) fn choice_name(knob: Knob) -> &'static str {
    match knob {
        Knob::Scheme(2) => web!("theme.scheme.system"),
        Knob::Scheme(0) => web!("theme.scheme.dark"),
        Knob::Scheme(_) => web!("theme.scheme.light"),
        Knob::Size(-1) => web!("theme.size.sm"),
        Knob::Size(0) => web!("theme.size.md"),
        Knob::Size(_) => web!("theme.size.lg"),
        Knob::Density(false) => web!("theme.density.cozy"),
        _ => web!("theme.density.compact"),
    }
}
/// The choice's words with what leads them, 7 px between, in 64ths of a pixel.
pub(super) fn choice_run(knob: Knob) -> i32 {
    let lead = lead(knob);
    let gap = if lead > 0 { 7 } else { 0 };
    let words = Face::new(12, 600).run_advance(choice_name(knob));
    px((lead + gap) as i32) + words as i32
}

/// Things one after another, as many to a line as there is room for.
struct Flow {
    /// The width of each line.
    lines: Vec<u32>,
    /// Which line each thing is in, and where.
    at: Vec<(usize, u32)>,
}
/// `things` are widths, each with the gap after it.
fn flow(things: &[(u32, u32)], room: u32) -> Flow {
    let (mut lines, mut at, mut x) = (vec![0], vec![], 0);
    for &(wide, gap) in things {
        if x > 0 && x + wide > room {
            lines.push(0);
            x = 0;
        }
        let line = lines.len() - 1;
        at.push((line, x));
        lines[line] = x + wide;
        x += wide + gap;
    }
    Flow { lines, at }
}

/// `.frm-row.ap-row`: words, and at the row's end a place `wide` by `tall`,
/// the height in 64ths. On a phone it is at the left under the words.
fn beside(r: &mut Rows, copy: &[(&str, Words)], wide: u32, tall: i32) -> Seat {
    let wide = wide.min(r.w());
    let seat = r.form(copy, Some((wide, tall)), true);
    let mut seat = seat.unwrap_or(Rect::new(r.x(), r.y(), wide, 0).into());
    if r.phone() {
        seat.at.x = r.x();
    }
    seat
}
/// A row that ends in a joined pill: of each choice how wide what it says
/// is, in 64ths of a pixel, then what it is and its name.
pub(in crate::appearance) fn pill_row(
    r: &mut Rows,
    copy: &[(&str, Words)],
    choices: &[(i32, Target, &'static str)],
) {
    // 12 px at either side of a choice, and 6 on a phone.
    let pad = px(if r.phone() { 12 } else { 24 });
    let all: i32 = choices.iter().map(|choice| choice.0 + pad).sum();
    let tall = if r.large() { 50 } else { 32 };
    let Seat { at, rest } = beside(r, copy, snap(all) as u32 + 6, px(tall));
    r.decor(Decor::Looks(at, Part::Track));
    let room = at.width as i32 - 6;
    let real = if snap(all) > room { px(room) } else { all };
    // Its own end is the row's, but for a phone, where it begins the line.
    let start = if r.phone() {
        px(at.x + 3)
    } else {
        px(at.x + 3 + room) - real
    };
    let edge = |gone: i32| {
        let part = i64::from(real) * i64::from(gone) / i64::from(all.max(1));
        snap(start + part as i32)
    };
    let mut gone = 0;
    for &(run, target, name) in choices {
        let from = edge(gone);
        gone += run + pad;
        let cell = Rect::new(
            from,
            at.y + 3,
            (edge(gone) - from).max(0) as u32,
            at.height.saturating_sub(6),
        );
        r.control(Seat { at: cell, rest }, target, name);
    }
}
/// How wide what stands there can be.
fn beside_room(r: &Rows) -> u32 {
    if r.phone() {
        r.w()
    } else {
        r.w().saturating_sub(28 + COPY)
    }
}
/// The same with several things, `tall` each, in as many lines as it takes.
fn beside_flow(
    r: &mut Rows,
    copy: &[(&str, Words)],
    things: &[(u32, u32)],
    tall: u32,
) -> Vec<Seat> {
    let phone = r.phone();
    let f = flow(things, beside_room(r));
    let wide = f.lines.iter().copied().max().unwrap_or_default();
    let step = tall as i32 + 8;
    let high = f.lines.len() as i32 * step - 8;
    let Seat { at, rest } = beside(r, copy, wide, px(high));
    let place = |(&(line, x), &(wide, _)): (&(usize, u32), &(u32, u32))| {
        let lead = if phone {
            0
        } else {
            at.width.saturating_sub(f.lines[line])
        };
        let (x, y) = (at.x + (lead + x) as i32, at.y + line as i32 * step);
        Seat {
            at: Rect::new(x, y, wide, tall),
            rest,
        }
    };
    f.at.iter().zip(things).map(place).collect()
}

impl ChatScene {
    /// The picture on its way: whether it came out of a theme file.
    fn look_uploading(&self) -> Option<bool> {
        match &self.appearance.picture {
            Some(Task::Upload(Source::Bytes(_), _)) => Some(true),
            Some(Task::Upload(Source::File(_), _)) => Some(false),
            _ => None,
        }
    }
    pub(super) fn look_button(&self, knob: Knob) -> Option<Button<'static>> {
        let plain = |label| Button::new(Look::Plain, label);
        let quiet = |label| Button::new(Look::Quiet, label);
        let writing = matches!(self.appearance.picture, Some(Task::Export(_)));
        let button = match knob {
            Knob::Css => plain(web!("theme.css.edit")).icon("code", 15),
            Knob::Save => plain(web!("theme.file.save"))
                .icon("download", 15)
                .busy(writing || self.look_uploading() == Some(true)),
            Knob::Load => plain(web!("theme.file.load")).icon("upload", 15),
            Knob::Bring => plain(web!("theme.bd.open")).icon("sparkle", 15),
            Knob::Show => plain(web!("theme.wallpaper.show")),
            Knob::Choose => {
                let label = if self.has_wallpaper() {
                    web!("theme.wallpaper.change")
                } else {
                    web!("theme.wallpaper.choose")
                };
                let busy = self.look_uploading() == Some(false);
                plain(label).icon("image", 15).busy(busy)
            }
            Knob::Remove => quiet(web!("theme.wallpaper.remove")).icon("trash", 15),
            Knob::Discard => quiet(web!("theme.custom.discard")).icon("trash", 15),
            Knob::Reset => quiet(web!("common.resetDefaults")).icon("refresh", 15),
            _ => return None,
        };
        Some(button.small())
    }
    fn look_button_size(&self, knob: Knob) -> (u32, u32) {
        let button = self.look_button(knob);
        button.map_or((0, 0), |b| {
            let tall = self.screen().button(Place::Sheet.height(&b));
            (Place::Sheet.width(&b), tall)
        })
    }

    pub(in crate::appearance) fn looks_pane(&self, p: &mut Pane) {
        let (tall, gap) = if p.phone {
            (STAGE_PHONE, 24)
        } else {
            (STAGE, 30)
        };
        let stage = Rect::new(p.x, p.y, p.width, tall);
        let rest = p.fine() - px(p.y);
        p.decor.push(Decor::Looks(stage, Part::Stage(rest)));
        p.y += tall as i32 + gap;
        let mut r = Rows::new(p, self.geometry.w);
        r.group(web!("theme.theme"), |r| self.theme_rows(r));
        if self.live.is_some() {
            r.group(web!("theme.wallpaper.title"), |r| self.wallpaper_rows(r));
        }
        r.group(web!("theme.readability"), |r| self.reading_rows(r));
        self.looks_foot(&mut r);
        r.done();
    }
    fn theme_rows(&self, r: &mut Rows) {
        let t = &self.appearance.current;
        r.skip(if r.phone() { 16 } else { 20 });
        self.look_tiles(r);
        r.skip(20);
        r.rule();
        let copy = [
            (web!("theme.brightness"), LABEL),
            (web!("theme.systemBrightnessDetail"), SENTENCE),
        ];
        self.look_pill(r, &copy, &[2, 0, 1].map(Knob::Scheme));
        r.rule();
        let accents = accents(t);
        let side: u32 = if self.shell.coarse { 36 } else { 26 };
        let step = side as i32 + 8;
        // The theme's own stands apart, a line between it and the rest.
        let dots: Vec<_> = (0..accents.len())
            .map(|i| (side, if i == 0 { 17 } else { 8 }))
            .collect();
        let copy = [
            (web!("theme.accentColor"), LABEL),
            (web!("theme.accentDetail"), SENTENCE),
        ];
        // The wheel stands after all their lines, half way down them.
        let room = beside_room(r).saturating_sub(side + 8);
        let dots = flow(&dots, room);
        let wide = match dots.lines[..] {
            [one] => one,
            _ => room,
        };
        let tall = step * dots.lines.len() as i32 - 8;
        let at = beside(r, &copy, wide + side + 8, px(tall)).at;
        for (i, ((line, x), (_, name))) in dots.at.iter().zip(accents).enumerate() {
            let y = at.y + step * *line as i32;
            let dot = Rect::new(at.x + *x as i32, y, side, side);
            r.control(dot, Target::Looks(Knob::Accent(i)), name);
        }
        let y = at.y + (tall - side as i32) / 2;
        let wheel = Rect::new(at.x + wide as i32 + 8, y, side, side);
        let name = web!("theme.customAccent");
        r.control(wheel, Target::Looks(Knob::Any), name);
        r.rule();
        let detail = web!("theme.contrast.highDetail");
        let contrast = Target::Looks(Knob::Contrast);
        r.switch(contrast, web!("theme.highContrast"), detail, None);
        r.rule();
        let copy = [
            (web!("theme.css.title"), LABEL),
            (web!("theme.css.detail"), SENTENCE),
        ];
        self.look_buttons(r, &copy, &[Knob::Css]);
        r.rule();
        let busy = self.look_uploading() == Some(true)
            || matches!(self.appearance.picture, Some(Task::Export(_)));
        let detail = web!("theme.file.detail");
        let note = self.appearance.looks.file_note;
        let copy = [(web!("theme.file.title"), LABEL), said(busy, note, detail)];
        self.look_buttons(r, &copy, &[Knob::Save, Knob::Load]);
        if t.wallpaper.is_some() && self.has_wallpaper() {
            r.rule();
            r.switch(
                Target::Looks(Knob::Picture),
                web!("theme.file.withWallpaper"),
                web!("theme.file.withWallpaperDetail"),
                None,
            );
        }
        r.rule();
        let copy = [
            (web!("theme.bd.row"), LABEL),
            (web!("theme.bd.rowDetail"), SENTENCE),
        ];
        self.look_buttons(r, &copy, &[Knob::Bring]);
        r.rule();
        let board = Rect::new(r.x(), r.y(), r.w(), 48);
        let name = web!("theme.fullPalette");
        r.control(board, Target::Looks(Knob::Board), name);
        r.skip(48);
        if self.appearance.looks.open {
            self.board_rows(r)
        }
    }
    fn look_tiles(&self, r: &mut Rows) {
        let own = self.appearance.current.custom.is_some();
        let across = match (self.geometry.w <= 1100, own) {
            (false, own) => 6 + u32::from(own),
            (true, own) => 3 + u32::from(own),
        };
        let count = PRESETS.len() + usize::from(own);
        let (x, w, y) = (r.x(), r.w(), r.fine());
        let step = TILE + px(10);
        for i in 0..count {
            let (column, line) = (i as u32 % across, (i as u32 / across) as i32);
            let left = |c: u32| (((w + 10) * c + across / 2) / across) as i32;
            let (from, to) = (left(column), left(column + 1) - 10);
            let top = snap(y + line * step);
            let high = snap(y + line * step + TILE) - top;
            let at = Rect::new(x + from, top, (to - from).max(0) as u32, high as u32);
            let label = PRESETS.get(i).map_or("", |p| p.label);
            r.control(at, Target::Looks(Knob::Tile(i)), label);
        }
        let lines = (count as u32).div_ceil(across) as i32;
        r.resume(y + lines * step - px(10));
    }
    /// A row that ends in a joined pill.
    fn look_pill(&self, r: &mut Rows, copy: &[(&str, Words)], knobs: &[Knob]) {
        let choice = |knob: &Knob| (choice_run(*knob), Target::Looks(*knob), choice_name(*knob));
        let choices: Vec<_> = knobs.iter().map(choice).collect();
        pill_row(r, copy, &choices)
    }
    /// A row that ends in buttons.
    fn look_buttons(&self, r: &mut Rows, copy: &[(&str, Words)], knobs: &[Knob]) {
        let sizes: Vec<_> = (knobs.iter())
            .map(|knob| (self.look_button_size(*knob).0, 8))
            .collect();
        let tall = r.tall(32);
        for (knob, at) in knobs.iter().zip(beside_flow(r, copy, &sizes, tall)) {
            let label = self.look_button(*knob).map_or("", |b| b.label);
            r.control(at, Target::Looks(*knob), label);
        }
    }
    fn board_rows(&self, r: &mut Rows) {
        let t = &self.appearance.current;
        if t.own {
            r.skip(4);
            // `.set-input`: 11 px and a line, in 16 px type on a phone and
            // for a finger.
            let tall = if r.large() { px(49) + 38 } else { px(46) + 26 };
            let name = web!("theme.custom.name");
            let (x, w) = (r.x(), r.w());
            let at = if r.stacks() {
                r.say(name, LABEL);
                r.skip(8);
                Rect::new(x, r.y(), w, snap(tall) as u32)
            } else {
                let first = (f64::from(w.saturating_sub(28)) / 2.25) as u32;
                let y = r.fine();
                r.set(x, y + (tall - LABEL.line()) / 2, first, name, LABEL);
                let left = x + first as i32 + 28;
                Rect::new(left, r.y(), w - first - 28, snap(tall) as u32)
            };
            r.control(at, Target::Looks(Knob::Name), name);
            r.resume(r.fine() + tall);
            r.skip(18);
        }
        r.skip(2);
        for (n, group) in GROUPS.into_iter().enumerate() {
            if n > 0 {
                r.skip(18);
            }
            self.board_group(r, group);
        }
        r.skip(14);
        let note = if t.own {
            web!("theme.paletteNote")
        } else {
            web!("theme.paletteForkNote")
        };
        r.say(note, Words::new(12, 400, 150, DIM));
        r.skip(14);
        if t.custom.is_some() {
            let (wide, tall) = self.look_button_size(Knob::Discard);
            let wide = wide.min(r.w());
            let x = r.x() + (r.w() - wide) as i32;
            let at = Seat::new(x, r.fine(), (wide, tall));
            let label = web!("theme.custom.discard");
            r.control(at, Target::Looks(Knob::Discard), label);
            r.skip(tall as i32 + 14);
        }
    }
    fn board_group(&self, r: &mut Rows, group: &str) {
        const HEAD: Words = Words::new(12, 600, 160, DIM);
        let (x, w) = (r.x(), r.w());
        let name = group_name(group);
        let lead = HEAD.face().width(name) + 8;
        let middle = snap(r.fine() + HEAD.line() / 2);
        let rule = Rect::new(x + lead as i32, middle, w.saturating_sub(lead), 1);
        r.decor(Decor::Rest(rule));
        r.say(name, HEAD);
        r.skip(10);
        // `repeat(auto-fill, minmax(104px, 1fr))`, 10 px between.
        let across = ((w + 10) / 114).max(1);
        let y = r.fine();
        let step = ROLE + px(12);
        let roles = (0..ROLES.len()).filter(|i| ROLES[*i].0 == group);
        let mut lines = 0;
        for (n, i) in roles.enumerate() {
            let (column, line) = (n as u32 % across, (n as u32 / across) as i32);
            lines = line + 1;
            let left = |c: u32| x + (((w + 10) * c + across / 2) / across) as i32;
            let (from, to) = (left(column), left(column + 1) - 10);
            let wide = (to - from).max(0) as u32;
            let top = y + line * step;
            let name = role_name(i);
            let chip = Rect::new(from, snap(top), wide, 30);
            r.control(chip, Target::Looks(Knob::Chip(i)), name);
            const NAME: Words = Words::new(12, 400, 160, BODY);
            let at = snap(top + px(36)) + stellarr_ui::text::centred_in(12, 1920, 19);
            r.decor(Decor::Text(
                from,
                at.into(),
                to,
                name.into(),
                NAME.face(),
                BODY,
            ));
            let under = snap(top + px(39) + NAME.line());
            let code = Rect::new(from - 4, under, wide, 22);
            r.control(code, Target::Looks(Knob::Code(i)), name);
        }
        r.resume(y + lines * step - px(12));
    }
    fn wallpaper_rows(&self, r: &mut Rows) {
        let has = self.has_wallpaper();
        let shown = self.appearance.current.wallpaper.is_some();
        let busy = self.look_uploading() == Some(false);
        let detail = web!("theme.wallpaper.detail");
        let note = self.appearance.looks.picture_note;
        let copy = [
            (web!("theme.wallpaper.picture"), LABEL),
            said(busy, note, detail),
        ];
        let mut knobs = vec![];
        if has && !shown {
            knobs.push(Knob::Show);
        }
        knobs.push(Knob::Choose);
        if has {
            knobs.push(Knob::Remove);
        }
        self.look_buttons(r, &copy, &knobs);
        if !(has && shown) {
            return;
        }
        for (knob, title, detail) in [
            (
                Knob::Shade,
                web!("theme.wallpaper.shade"),
                web!("theme.wallpaper.shadeDetail"),
            ),
            (
                Knob::Blur,
                web!("theme.wallpaper.blur"),
                web!("theme.wallpaper.blurDetail"),
            ),
        ] {
            r.rule();
            let tall = if r.large() { 44 } else { 20 };
            let copy = [(title, LABEL), (detail, SENTENCE)];
            let at = beside(r, &copy, TRACK + 12 + READING, px(tall)).at;
            let track = Rect::new(at.x, at.y, TRACK.min(at.width), at.height);
            r.control(track, Target::Looks(knob), title);
        }
    }
    fn reading_rows(&self, r: &mut Rows) {
        let copy = [
            (web!("theme.textSize"), LABEL),
            (web!("theme.textSizeDetail"), SENTENCE),
        ];
        self.look_pill(r, &copy, &[-1, 0, 1].map(Knob::Size));
        r.rule();
        let copy = [
            (web!("theme.density"), LABEL),
            (web!("theme.densityDetail"), SENTENCE),
        ];
        self.look_pill(r, &copy, &[false, true].map(Knob::Density));
        // The account keeps this one.
        if self.live.is_some() && self.appearance.profile.account.is_some() {
            r.rule();
            let still = Target::Switch("reducedMotion");
            let detail = format!(
                "{} {}",
                web!("preference.reducedMotionDetail"),
                web!("preference.reducedMotionNote")
            );
            let title = web!("preference.reducedMotion");
            r.switch(still, title, &detail, self.failed(still));
        }
    }
    /// `.ap-foot`: where the look is kept, and the way back.
    fn looks_foot(&self, r: &mut Rows) {
        const NOTE: Words = SENTENCE.cut();
        r.skip(-12);
        let (x, all) = r.inside();
        let (x, all) = (x + 3, all.saturating_sub(6));
        let (wide, tall) = self.look_button_size(Knob::Reset);
        let note = web!("theme.appearanceNote");
        let label = web!("common.resetDefaults");
        let target = Target::Looks(Knob::Reset);
        if r.phone() {
            r.words(x, all, note, NOTE);
            r.skip(8);
            r.control(Seat::new(x, r.fine(), (wide, tall)), target, label);
            r.skip(tall as i32);
            return;
        }
        let room = all.saturating_sub(wide + 16);
        let words = NOTE.tall(note, room);
        let high = words.max(px(tall as i32));
        let y = r.fine();
        r.set(x, y + (high - words) / 2, room, note, NOTE);
        let top = y + (high - px(tall as i32)) / 2;
        let at = Seat::new(x + (all - wide) as i32, top, (wide, tall));
        r.control(at, target, label);
        r.resume(y + high);
    }
}
/// A row's sentence, or what happened there instead of it.
fn said(busy: bool, note: Option<Note>, usual: &'static str) -> (&'static str, Words) {
    match note {
        _ if busy => (web!("theme.wallpaper.uploading"), SENTENCE),
        Some((text, true)) => (text, SENTENCE.tint(RED)),
        Some((text, false)) => (text, SENTENCE),
        None => (usual, SENTENCE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_does_not_fit_goes_on_in_the_next_line() {
        let things = [(100, 8), (60, 8), (40, 8)];
        assert_eq!(flow(&things, 216).lines, [216]);
        let two = flow(&things, 215);
        assert_eq!((two.lines, two.at[2]), (vec![168, 40], (1, 0)));
        // One wider than the room still gets its line.
        assert_eq!(flow(&things, 50).lines.len(), 3);
    }
}
