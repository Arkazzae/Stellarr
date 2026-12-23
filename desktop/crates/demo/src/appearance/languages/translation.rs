//! "Tłumaczenie wiadomości" on the page of languages, after the web's
//! `LanguagePane.tsx`: what a translated message looks like, dimmed while
//! translation is off, then the settings, and how the model is last of all.
use super::super::looks;
use super::*;
use crate::accessibility::Snapshot;
use crate::accessibility::groups::Group;
use crate::appearance::rows::LABEL;
use crate::controls::{Button, Look, Place};
use accesskit::{Live, Node, Role, Toggled};
use std::borrow::Cow;
use stellarr_client::translation::{Choice, Language, Model};
use stellarr_ui::motion::{BASE, Pose};
use stellarr_ui::text::{Face, baseline};

/// `TRANSLATION_TARGETS`.
const TARGETS: [Language; 2] = [Language::English, Language::Polish];

/// `.lang-demo-av`, and what stands between it and the words.
const FACE: u32 = 36;
const ASIDE: i32 = 12;
const HOUR: Words = Words::new(12, 400, 160, DIM);
/// The icon before the last line of the example, and the gap after it.
const SOURCE: (u32, u32) = (13, 6);

/// `.lang-model-ico`, `b` and `span` of `.lang-model-txt`, and
/// `.lang-progress`, which is shorter in a window under 480.
const SIGN: u32 = 34;
const STATE: Words = Words::new(14, 550, 160, INK);
const DETAIL: Words = Words::new(13, 400, 160, DIM);
const SHARE: Words = Words::new(12, 400, 160, BODY);
const BAR: (u32, u32, u32) = (200, 96, 6);
/// The model's line has this much room for its words, or what stands at its
/// end goes under them. On the web it can leave them less than a word's.
const COPY: u32 = 130;

/// A control of the group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::appearance) enum Knob {
    /// Whether messages are translated at all.
    On,
    /// The language they are read in.
    Into(Language),
    /// Translating them without being asked.
    Alone,
    /// Fetches the model once more.
    Again,
}

/// What the group draws that is not a control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::appearance) enum Part {
    /// The example, and how far under its whole pixel it begins, in 64ths.
    Example(i32),
    Sign(Tone, &'static str),
    /// How much of the model is here, in percent.
    Bar(u8),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::appearance) enum Tone {
    Plain,
    Good,
    Bad,
}

/// What a language calls itself.
fn own_name(language: Language) -> &'static str {
    match language {
        Language::Polish => Locale::Pl.name(),
        Language::English => Locale::En.name(),
    }
}

/// The lines beside the example's face, with what stands over each.
fn example() -> [(&'static str, Words, i32); 4] {
    let line = |size, weight, color| Words::new(size, weight, 160, color);
    let source = line(12, 400, LILAC).after(SOURCE.0 + SOURCE.1);
    [
        ("Marta", line(14, 600, INK), 0),
        (web!("language.demo.original"), line(13, 400, DIM), 3),
        (web!("language.demo.translated"), line(15, 400, INK), 3),
        (web!("language.demo.from"), source, 6),
    ]
}
/// The padding of the example in a window this wide, and the room it leaves
/// the words in a box of `wide`.
fn example_room(window: u32, wide: u32) -> ((i32, i32), u32) {
    let pad = if window < 480 { (16, 16) } else { (20, 18) };
    let taken = 2 * pad.0 as u32 + FACE + ASIDE as u32;
    (pad, wide.saturating_sub(taken))
}
/// How tall the example is with the line under it, in 64ths of a pixel.
fn example_height(window: u32, wide: u32) -> i32 {
    let ((_, pad), room) = example_room(window, wide);
    let lines = example().into_iter();
    let lines = lines.map(|(text, how, over)| px(over) + how.tall(text, room));
    px(2 * pad + 1) + lines.sum::<i32>().max(px(FACE as i32))
}

/// The model's line: what stands at its head, its words, and a sentence
/// under them.
fn model_state(model: Model) -> (Tone, &'static str, Cow<'static, str>, &'static str) {
    let plain = |icon, words: Cow<'static, str>| (Tone::Plain, icon, words, "");
    match model {
        Model::Checking => plain("refresh", web!("language.model.checking").into()),
        Model::Missing(size) => {
            let size = size.to_string();
            let form = web_form!("language.model.preparing");
            plain(
                "download",
                language::filled(form, &[("size", &size)]).into(),
            )
        }
        Model::Fetching(_) => plain("download", web!("language.model.downloading").into()),
        Model::Ready => (
            Tone::Good,
            "tick",
            web!("language.model.ready").into(),
            tr!(
                "Model jest zapisany tylko na tym komputerze. Tłumaczeń aplikacja nie zapisuje.",
                "The model is stored only on this computer. The app does not store translations.",
                "Das Modell wird nur auf diesem Computer gespeichert. Übersetzungen speichert die App nicht."
            ),
        ),
        Model::Unavailable => (
            Tone::Bad,
            "warning",
            web!("language.model.unavailable").into(),
            tr!(
                "Ten serwer nie ma modelu, którego używa ta wersja aplikacji.",
                "This server does not have the model that this version of the app uses.",
                "Dieser Server hat das Modell nicht, das diese Version der App verwendet."
            ),
        ),
        Model::Failed => (
            Tone::Bad,
            "warning",
            web!("language.model.failed").into(),
            "",
        ),
    }
}
fn again() -> Button<'static> {
    Button::new(Look::Plain, web!("language.model.retry")).small()
}

pub(in crate::appearance) fn role(knob: Knob) -> Role {
    match knob {
        Knob::On | Knob::Alone => Role::Switch,
        Knob::Into(_) => Role::RadioButton,
        Knob::Again => Role::Button,
    }
}
/// The web's named group a control stands in.
pub(in crate::appearance) fn group(knob: Knob) -> Option<Group> {
    matches!(knob, Knob::Into(_))
        .then(|| (Role::RadioGroup, web!("language.translation.targetLabel")))
}

impl ChatScene {
    pub(super) fn translation_rows(&self, r: &mut Rows) {
        let window = self.geometry.w;
        let (x, w) = r.inside();
        let top = r.fine();
        r.resume(top + example_height(window, w));
        let high = (r.y() - snap(top)) as u32;
        let Seat { at, rest } = Seat::new(x, top, (w, high));
        r.decor(Decor::Translation(at, Part::Example(rest)));
        r.switch(
            Target::Translation(Knob::On),
            web!("language.translation.enable"),
            tr!(
                "Działa na tym komputerze. Treść wiadomości nie trafia do zewnętrznej usługi tłumaczącej.",
                "Runs on this computer. Message content is not sent to an external translation service.",
                "Die Übersetzung läuft auf diesem Computer. Nachrichten werden an keinen externen Übersetzungsdienst gesendet."
            ),
            None,
        );
        if !self.translations.choice().on {
            return;
        }
        r.rule();
        let choices = TARGETS.map(|language| {
            let name = own_name(language);
            let wide = Face::new(12, 600).run_advance(name) as i32;
            (wide, Target::Translation(Knob::Into(language)), name)
        });
        let copy = [(web!("language.translation.target"), LABEL)];
        looks::pill_row(r, &copy, &choices);
        r.rule();
        let detail = if self.translations.model() == Model::Ready {
            web!("language.translation.autoDescription")
        } else {
            web!("language.translation.autoWaiting")
        };
        let alone = Target::Translation(Knob::Alone);
        r.switch(alone, web!("language.translation.auto"), detail, None);
        r.rule();
        self.translation_model_row(r);
    }
    /// `.lang-model-row`: what the model is doing in one line, with a bar
    /// while it comes and a button where it did not.
    fn translation_model_row(&self, r: &mut Rows) {
        let model = self.translations.model();
        let (tone, icon, title, detail) = model_state(model);
        let title_ink = if tone == Tone::Bad { RED } else { INK };
        let bar = if self.geometry.w < 480 { BAR.1 } else { BAR.0 };
        let end = match model {
            Model::Fetching(_) => Some((bar + 10 + SHARE.fit("100%"), SHARE.line())),
            Model::Failed => {
                let button = again();
                let tall = self.screen().button(Place::Sheet.height(&button));
                Some((Place::Sheet.width(&button), px(tall as i32)))
            }
            _ => None,
        };
        let lead = SIGN + ASIDE as u32;
        let whole = r.w().saturating_sub(lead);
        let left = |w: u32| whole.saturating_sub(w + ASIDE as u32);
        let under = end.is_some_and(|(w, _)| left(w) < COPY);
        let room = end.filter(|_| !under).map_or(whole, |(w, _)| left(w));
        let mut copy = vec![(&*title, STATE.tint(title_ink))];
        if !detail.is_empty() {
            copy.push((detail, DETAIL));
        }
        let gaps = px(2) * (copy.len() as i32 - 1);
        let words = copy.iter().map(|(t, how)| how.tall(t, room)).sum::<i32>() + gaps;
        let below = end.filter(|_| under).map_or(0, |(_, h)| h + px(8));
        let beside = end.filter(|_| !under).map_or(0, |(_, h)| h);
        r.skip(14);
        let (top, x) = (r.fine(), r.x());
        let tall = (words + below).max(px(SIGN as i32)).max(beside);
        let middle = |h: i32| top + (tall - h) / 2;
        let sign = Seat::new(x, middle(px(SIGN as i32)), (SIGN, SIGN)).at;
        r.decor(Decor::Translation(sign, Part::Sign(tone, icon)));
        let x = x + lead as i32;
        let mut y = middle(words + below);
        for (text, how) in copy {
            y = r.set(x, y, room, text, how) + px(2);
        }
        if let Some((w, h)) = end {
            let (x, y) = if under {
                (x, y - px(2) + px(8))
            } else {
                (r.x() + (r.w() - w.min(r.w())) as i32, middle(h))
            };
            if let Model::Fetching(share) = model {
                let line = Seat::new(x, y + (h - px(BAR.2 as i32)) / 2, (bar, BAR.2));
                r.decor(Decor::Translation(line.at, Part::Bar(share)));
                let past = bar as i32 + 10;
                let room = w.saturating_sub(past as u32);
                r.set(x + past, y, room, &format!("{share}%"), SHARE);
            } else {
                let at = Seat::new(x, y, (w.min(whole), (h >> 6) as u32));
                r.control(at, Target::Translation(Knob::Again), again().label);
            }
        }
        r.resume(top + tall);
        r.skip(16);
    }

    fn translation_on(&self, knob: Knob) -> bool {
        let t = &self.translations;
        match knob {
            Knob::On => t.choice().on,
            Knob::Into(language) => t.choice().into == language,
            Knob::Alone => t.automatic(),
            Knob::Again => false,
        }
    }
    /// Messages are translated by themselves only once the model is here.
    fn translation_off(&self, knob: Knob) -> bool {
        knob == Knob::Alone && self.translations.model() != Model::Ready
    }
    pub(in crate::appearance) fn translation_stop(&self, knob: Knob) -> bool {
        match knob {
            Knob::Into(_) => self.translation_on(knob),
            _ => !self.translation_off(knob),
        }
    }
    pub(in crate::appearance) fn translation_action(&mut self, knob: Knob) {
        if self.translation_off(knob) {
            return;
        }
        let choice = self.translations.choice();
        match knob {
            Knob::On => self.choose_translation(Choice {
                on: !choice.on,
                ..choice
            }),
            Knob::Into(into) => self.choose_translation(Choice { into, ..choice }),
            Knob::Alone => self.translate_by_itself(!self.translations.automatic()),
            Knob::Again => self.fetch_translation_model(),
        }
    }
    /// The arrows choose the language, as among the web's radio buttons.
    pub(super) fn translation_key(&mut self, from: Language, key: Key) -> bool {
        let from = TARGETS.iter().position(|l| *l == from).unwrap_or_default();
        let Some(to) = rove(key, from, TARGETS.len()) else {
            return false;
        };
        let to = Target::Translation(Knob::Into(TARGETS[to]));
        self.appearance.focus = Some(to);
        self.activate_setting(to);
        true
    }

    pub(in crate::appearance) fn paint_translation_part(
        &self,
        s: &mut Surface,
        r: Rect,
        part: Part,
    ) {
        let tones = &self.appearance.tones;
        match part {
            Part::Example(rest) => {
                let on = self.translations.choice().on;
                let shown = if on { 1f32 } else { 0.55 };
                let shown = s.ease("translation example", 0, shown, BASE);
                s.group(Pose::faded(shown), r, |s| {
                    self.paint_translation_example(s, r, rest)
                });
            }
            Part::Sign(tone, name) => {
                let (fill, ink) = match tone {
                    Tone::Plain => (self.tint(13), BODY),
                    Tone::Good => {
                        let live = tones.live_line;
                        (Color::rgba(live.r, live.g, live.b, 41), MINT)
                    }
                    Tone::Bad => (tones.danger_soft, RED),
                };
                s.rounded(r, 10, fill);
                let inset = (SIGN as i32 - 16) / 2;
                icon(s, name, r.x + inset, r.y + inset, 16, ink);
            }
            Part::Bar(share) => {
                let radius = r.height / 2;
                s.rounded(r, radius, self.tint(23));
                let width = r.width * u32::from(share.min(100)) / 100;
                if width > 0 {
                    let filled = Rect::new(r.x, r.y, width, r.height);
                    s.with_clip(r, |s| s.rounded(filled, radius, BRAND));
                }
            }
        }
    }
    fn paint_translation_example(&self, s: &mut Surface, r: Rect, rest: i32) {
        let a = &self.appearance;
        let ground = blend(a.colors[13], 30, a.colors[0]);
        // Its upper corners are the box's; the lower ones lie past its end.
        let past = Rect::new(r.x, r.y, r.width, r.height + CORNER);
        s.with_clip(r, |s| s.rounded(past, CORNER, ground));
        let end = r.y + r.height as i32;
        s.fill(Rect::new(r.x, end - 1, r.width, 1), a.tones.line_subtle);
        let ((left, over), room) = example_room(self.geometry.w, r.width);
        let mut y = px(r.y + over) + rest;
        let face = Rect::new(r.x + left, snap(y), FACE, FACE);
        s.rounded(face, FACE / 2, a.tones.accent_soft);
        let letters = Face::new(12, 650);
        let x = face.x + (FACE - letters.width("MK")) as i32 / 2;
        let line = letters.line_from(face.y, 0, FACE);
        letters.draw(s, x, line, "MK", LILAC);
        let x = face.x + FACE as i32 + ASIDE;
        let end = x + room as i32 + 1;
        for (i, (text, how, over)) in example().into_iter().enumerate() {
            y += px(over);
            if i == 0 {
                let hour = x + how.fit(text) as i32 + 8;
                let line = how.at(y) + baseline(14) - baseline(12);
                view::label_face(s, hour, line, end, "19:04", HOUR.face(), HOUR.color());
            }
            if i == 3 {
                let mark = snap(y + (how.line() - px(SOURCE.0 as i32)) / 2);
                icon(s, "language", x, mark, SOURCE.0, how.color());
            }
            let past = if i == 3 { SOURCE.0 + SOURCE.1 } else { 0 };
            for (at, line) in how.lines(text, y, room) {
                view::label_face(s, x + past as i32, at, end, line, how.face(), how.color());
            }
            y += how.tall(text, room);
        }
    }
    pub(in crate::appearance) fn paint_translation_item(
        &self,
        s: &mut Surface,
        item: &Item,
        state: State,
    ) -> bool {
        let Target::Translation(knob) = item.target else {
            return false;
        };
        let (kit, r) = (self.kit(Place::Sheet, ROOM), item.rect);
        let state = State {
            off: self.translation_off(knob),
            ..state
        };
        let on = self.translation_on(knob);
        match knob {
            Knob::On | Knob::Alone => {
                let at = Rect::new(r.x, r.y + 9, r.width, crate::controls::SWITCH.1);
                let state = State {
                    hot: false,
                    down: false,
                    ..state
                };
                kit.switch(s, at, on, state)
            }
            Knob::Into(_) => kit.cell(s, r, item.label, on, None, state),
            Knob::Again => {
                let rest = item.rest;
                kit.button(s, r, &Button { rest, ..again() }, state)
            }
        }
        true
    }

    pub(in crate::appearance) fn accessible_translation(&self, node: &mut Node, knob: Knob) {
        if self.translation_off(knob) {
            node.set_disabled();
        }
        if knob != Knob::Again {
            node.set_toggled(Toggled::from(self.translation_on(knob)));
        }
    }
    /// Says how the model is, as the web's line does, each time that changes.
    pub(in crate::appearance) fn accessible_translation_status(
        &self,
        tree: &mut Snapshot,
        l: &Layout,
    ) {
        let sign = l.decor.iter().any(|d| {
            let Decor::Translation(_, part) = d else {
                return false;
            };
            matches!(part, Part::Sign(..))
        });
        if !sign {
            return;
        }
        let (tone, _, title, _) = model_state(self.translations.model());
        let live = if tone == Tone::Bad {
            Live::Assertive
        } else {
            Live::Polite
        };
        tree.notice(l.body, &title, live);
    }
}
