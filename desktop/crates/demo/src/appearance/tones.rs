//! The theme's colours the sixteen palette roles leave out, each named
//! after the web's token it stands for. They follow `design/themes.ts` and
//! `styles/themes/recipe.css` on every preset, on a person's own colours, on
//! both schemes and at high contrast. The see-through ones carry their
//! opacity, so they are painted straight over what they lie on.
use super::*;
use crate::code::tokens::Kind;
use stellarr_client::chat_ops::appearance::color::{mixed, neutral};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Tones {
    /// `--line-subtle`: the rules inside a panel.
    pub line_subtle: Color,
    /// `--line-strong`: a hovered or dropped-on edge.
    pub line_strong: Color,
    /// `--live-line`: the success colour as chosen, under `--on-live`.
    pub live_line: Color,
    /// `--info-line`: the server's own face.
    pub info_line: Color,
    /// `--danger-soft`: under a dangerous choice.
    pub danger_soft: Color,
    /// `--presence-*`.
    pub presence_online: Color,
    pub presence_idle: Color,
    pub presence_dnd: Color,
    pub presence_offline: Color,
    /// `OFFLINE_AVATAR`: behind the face of someone who is away.
    pub face_away: Color,
    /// `--surface-pop`: under menus, tooltips and floating toolbars.
    pub surface_pop: Color,
    /// `--surface-dark`: under a role's name. The light scheme keeps it dark.
    pub surface_dark: Color,
    /// `--surface-stage`: the ground behind a call, a video and an activity.
    pub surface_stage: Color,
    /// `--surface-hover`: under what the pointer rests on. See-through on
    /// the dark scheme.
    pub surface_hover: Color,
    /// `--surface-active`: under what is held down or chosen.
    pub surface_active: Color,
    /// `--accent-soft`: under what is chosen, over whatever it lies on.
    pub accent_soft: Color,
    /// `--accent-quiet`: focus rings, marks and quiet edges.
    pub accent_quiet: Color,
    /// `--accent-hover`: an accent button under the pointer.
    pub accent_hover: Color,
    /// `--scrim`: over the page while a drawer is out.
    pub scrim: Color,
    /// `--scrim-strong`: over the page while a dialog is open.
    pub scrim_strong: Color,
    /// The colour of `--elev-drawer`, cast 8 px down over 24.
    pub elev_drawer: Color,
    /// The colour of `--elev-pop`, cast 4 px down over 14.
    pub elev_pop: Color,
    /// The colour of `--elev-modal`, cast 34 px down over 90.
    pub elev_modal: Color,
    /// The bubble of the Stellarr mark.
    pub mark: Color,
    /// The edge and the soft shadow under a sticker, whose white body would
    /// melt into a light page. Nothing on the dark scheme.
    pub sticker: [Color; 2],
    /// `--danger-line`: the danger colour as chosen, under what destroys and
    /// round what refuses.
    pub danger_line: Color,
    /// `--warn-line`: the warning colour as chosen, round what waits for an
    /// answer.
    pub warn_line: Color,
    /// `--warn-text`: a sentence that asks for attention, not an error.
    pub warn_text: Color,
    /// `--accent-edge`, `--neutral-edge` and `--danger-edge`: the solid edge
    /// a standing button sinks onto.
    pub accent_edge: Color,
    pub neutral_edge: Color,
    pub danger_edge: Color,
    /// `--hang`, `--hang-hover` and `--hang-edge`: the button that ends a
    /// call, and `--on-hang`, its glyph.
    pub hang: Color,
    pub hang_hover: Color,
    pub hang_edge: Color,
    pub on_hang: Color,
    /// `--syntax-string`, `--syntax-number`, `--syntax-type` and
    /// `--syntax-function`: what stands out in code.
    pub syntax: [Color; 4],
}
/// A colour written with its opacity in the lowest byte.
fn rgba(n: u32) -> Color {
    let [r, g, b, a] = n.to_be_bytes();
    Color::rgba(r, g, b, a)
}
/// White or black, whichever reads better on `ground`.
fn lettering(ground: u32) -> u32 {
    let on = |c| contrast(color(ground), c);
    if on(WHITE) >= on(rgb(0, 0, 0)) {
        0xffffff
    } else {
        0
    }
}
impl Tones {
    pub fn of(theme: &Theme, light: bool) -> Self {
        let preset = &PRESETS[theme.preset];
        let own = theme.selected();
        let [subtle, strong, faint, warning, info] = own.map_or(preset.asides, |c| c.asides());
        let hue = own.map_or(preset.hue, |c| c.hue());
        let ramp = own.map(|c| c.ramp(light));
        let success = ramp.map_or(preset.success, |r| r[9]);
        let danger = ramp.map_or(preset.danger, |r| r[10]);
        let grey = |l, ch| color(neutral(hue, l, ch));
        let (line_subtle, line_strong) = match (light, theme.high, ramp) {
            (true, false, _) => (grey(905, 8), grey(720, 18)),
            (true, true, _) => (grey(780, 10), grey(500, 18)),
            (false, false, _) => (rgba(subtle), rgba(strong)),
            (false, true, None) => (grey(380, 14), grey(620, 22)),
            // Colours of one's own may be pale under the dark scheme too, so
            // their lines lean on whichever text reads there.
            (false, true, Some(r)) => {
                let ink = lettering(r[0]);
                (color(mixed(ink, 32, r[0])), color(mixed(ink, 58, r[0])))
            }
        };
        // Darker, and no less saturated, on a pale surface.
        let mark = |c, share| color(if light { mixed(c, share, 0) } else { c });
        let [pop, active] = own.map_or(preset.raised, |c| c.raised());
        let accent = theme
            .accent
            .unwrap_or_else(|| own.map_or(preset.accent, |c| c.accent));
        let (surface_pop, surface_hover, surface_active) = if light {
            (grey(985, 4), grey(955, 6), grey(900, 10))
        } else {
            let over = ramp.map_or(preset.dark[7], |r| r[7]);
            (color(pop), rgba(over << 8 | 148), color(active))
        };
        let surface_stage = if light {
            grey(900, 6)
        } else {
            color(ramp.map_or(preset.dark[8], |r| r[8]))
        };
        // Colours of one's own say how the accent reads on them: it goes
        // quiet towards the room and stands out towards its own lettering.
        let (quiet, stronger) = match (light, ramp) {
            (true, _) => (mixed(accent, 70, 0), mixed(accent, 64, 0)),
            (false, None) => (mixed(accent, 82, 0), mixed(accent, 82, 0xffffff)),
            (false, Some(r)) => {
                let c = color(accent);
                let black = contrast(c, rgb(0, 0, 0)) >= contrast(c, WHITE);
                let on = if black { 0 } else { 0xffffff };
                (mixed(accent, 82, r[0]), mixed(accent, 82, on))
            }
        };
        // Hanging up is loud in every theme; colours of one's own bring
        // their danger to it.
        let red = |l| neutral((25, 10), l, 200);
        let [hang, hang_hover, on_hang] = match ramp {
            None => [
                neutral((25, 10), 550, 190),
                red(if light { 480 } else { 600 }),
                neutral((25, 10), 990, 10),
            ],
            Some(_) => {
                let on = lettering(danger);
                [danger, mixed(danger, 88, on), on]
            }
        };
        // `--shadow-color` is black, or a dark grey of the theme's hue. Its
        // tint is the recipe's own, whatever the theme's.
        let shadow = if light {
            neutral((hue.0, 10), 300, 20)
        } else {
            0
        };
        let cast =
            |dark: u8, pale: u8| rgba(shadow << 8 | u32::from(if light { pale } else { dark }));
        Self {
            line_subtle,
            line_strong,
            live_line: color(success),
            info_line: color(info),
            danger_soft: rgba(danger << 8 | if light { 31 } else { 36 }),
            presence_online: mark(success, 74),
            presence_idle: mark(warning, 72),
            presence_dnd: mark(danger, 82),
            presence_offline: if light { grey(680, 12) } else { color(faint) },
            face_away: color(neutral((hue.0, 10), 420, 15)),
            surface_pop,
            // Every preset has its sidebar in the same colour.
            surface_dark: color(own.map_or(preset.dark[1], |c| c.dark())),
            surface_stage,
            surface_hover,
            surface_active,
            accent_soft: rgba(accent << 8 | if light { 31 } else { 36 }),
            accent_quiet: color(quiet),
            accent_hover: color(stronger),
            scrim: cast(128, 82),
            scrim_strong: cast(140, 97),
            elev_drawer: cast(128, 46),
            elev_pop: cast(115, 36),
            elev_modal: cast(158, 61),
            mark: color(if light { 0x09090b } else { 0xf3f4f6 }),
            sticker: [cast(0, 179), cast(0, 31)],
            danger_line: color(danger),
            warn_line: color(warning),
            // High contrast leaves this one as it is.
            warn_text: color(match (light, ramp) {
                (true, _) => mixed(warning, 62, 0),
                (false, None) => mixed(warning, 72, 0xffffff),
                (false, Some(r)) => mixed(warning, 72, lettering(r[0])),
            }),
            accent_edge: color(mixed(
                if light { mixed(accent, 76, 0) } else { accent },
                60,
                0,
            )),
            neutral_edge: blend(surface_active, 55, rgb(0, 0, 0)),
            danger_edge: color(mixed(danger, 55, 0)),
            hang: color(hang),
            hang_hover: color(hang_hover),
            hang_edge: color(mixed(hang, 55, 0)),
            on_hang: color(on_hang),
            syntax: match (light, ramp) {
                (true, _) => [
                    color(mixed(success, 64, 0)),
                    color(mixed(warning, 62, 0)),
                    color(mixed(info, 66, 0)),
                    color(mixed(accent, 58, 0)),
                ],
                (false, None) => [
                    color(mixed(success, 62, 0xffffff)),
                    color(mixed(warning, 70, 0xffffff)),
                    color(mixed(info, 62, 0xffffff)),
                    color(mixed(accent, 42, 0xffffff)),
                ],
                (false, Some(r)) => {
                    let ink = lettering(r[0]);
                    [
                        color(mixed(success, 72, ink)),
                        color(mixed(warning, 72, ink)),
                        color(mixed(info, 66, ink)),
                        color(mixed(accent, 55, ink)),
                    ]
                }
            },
        }
    }
    /// The colour of a part of code, or of what is none.
    pub fn syntax(&self, kind: Option<Kind>) -> Color {
        let [text, number, type_, function] = self.syntax;
        match kind {
            None => BODY,
            Some(Kind::Keyword) => LILAC,
            Some(Kind::Comment) => DIM,
            Some(Kind::Text) => text,
            Some(Kind::Number) => number,
            Some(Kind::Type) => type_,
            Some(Kind::Function) => function,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What Chrome paints for `--line-subtle`, `--line-strong`, the four
    /// `--presence-*`, `--shadow-color`, `--surface-pop`, `--surface-hover`,
    /// `--surface-active`, `--accent-quiet`, `--accent-hover`,
    /// `--surface-stage` and `OFFLINE_AVATAR` under the web's own style
    /// sheets: every preset and then the colours below, each dark, dark at
    /// high contrast, light and light at high contrast.
    const CHROME: [[u32; 14]; 28] = [
        [
            0xffffff0f, 0xffffff33, 0x3dd68cff, 0xf0b232ff, 0xf2555aff, 0x747b89ff, 0x000000ff,
            0x101113ff, 0x28282994, 0x33343aff, 0x544ca0ff, 0x8681dbff, 0x09090bff, 0x4b4c55ff,
        ],
        [
            0x40424aff, 0x828594ff, 0x3dd68cff, 0xf0b232ff, 0xf2555aff, 0x747b89ff, 0x000000ff,
            0x101113ff, 0x28282994, 0x33343aff, 0x544ca0ff, 0x8681dbff, 0x09090bff, 0x4b4c55ff,
        ],
        [
            0xdedfe5ff, 0xa1a4b0ff, 0x258e5cff, 0x9a711cff, 0xba3f43ff, 0x9698a0ff, 0x2b2d38ff,
            0xf9fafdff, 0xeff0f4ff, 0xdcdde5ff, 0x423c81ff, 0x3a3472ff, 0xdddee2ff, 0x4b4c55ff,
        ],
        [
            0xb5b7beff, 0x60636eff, 0x258e5cff, 0x9a711cff, 0xba3f43ff, 0x9698a0ff, 0x2b2d38ff,
            0xf9fafdff, 0xeff0f4ff, 0xdcdde5ff, 0x423c81ff, 0x3a3472ff, 0xdddee2ff, 0x4b4c55ff,
        ],
        [
            0xffffff0f, 0xffffff33, 0x23a559ff, 0xf0b232ff, 0xf23f42ff, 0x80848eff, 0x000000ff,
            0x111214ff, 0x35373c94, 0x3f4147ff, 0x544ca0ff, 0x8681dbff, 0x111214ff, 0x4a4d56ff,
        ],
        [
            0x3f424cff, 0x808697ff, 0x23a559ff, 0xf0b232ff, 0xf23f42ff, 0x80848eff, 0x000000ff,
            0x111214ff, 0x35373c94, 0x3f4147ff, 0x544ca0ff, 0x8681dbff, 0x111214ff, 0x4a4d56ff,
        ],
        [
            0xdddfe6ff, 0x9fa4b3ff, 0x146d39ff, 0x9a711cff, 0xba2e30ff, 0x9598a2ff, 0x2a2d38ff,
            0xf9fafdff, 0xeef0f5ff, 0xdbdee6ff, 0x423c81ff, 0x3a3472ff, 0xdcdee3ff, 0x4a4d56ff,
        ],
        [
            0xb4b7bfff, 0x5e6370ff, 0x146d39ff, 0x9a711cff, 0xba2e30ff, 0x9598a2ff, 0x2a2d38ff,
            0xf9fafdff, 0xeef0f5ff, 0xdbdee6ff, 0x423c81ff, 0x3a3472ff, 0xdcdee3ff, 0x4a4d56ff,
        ],
        [
            0xffffff0f, 0xffffff2e, 0x1db954ff, 0xf0b232ff, 0xe91429ff, 0x6a6a6aff, 0x000000ff,
            0x0e0e0eff, 0x28282894, 0x333333ff, 0x148d3eff, 0x5cc674ff, 0x0a0a0aff, 0x544a4dff,
        ],
        [
            0x424242ff, 0x868686ff, 0x1db954ff, 0xf0b232ff, 0xe91429ff, 0x6a6a6aff, 0x000000ff,
            0x0e0e0eff, 0x28282894, 0x333333ff, 0x148d3eff, 0x5cc674ff, 0x0a0a0aff, 0x544a4dff,
        ],
        [
            0xdfdfdfff, 0xa4a4a4ff, 0x107b35ff, 0x9a711cff, 0xb30d1dff, 0x989898ff, 0x372a2dff,
            0xfafafaff, 0xf0f0f0ff, 0xdededeff, 0x0e7131ff, 0x0b642aff, 0xdededeff, 0x544a4dff,
        ],
        [
            0xb7b7b7ff, 0x636363ff, 0x107b35ff, 0x9a711cff, 0xb30d1dff, 0x989898ff, 0x372a2dff,
            0xfafafaff, 0xf0f0f0ff, 0xdededeff, 0x0e7131ff, 0x0b642aff, 0xdededeff, 0x544a4dff,
        ],
        [
            0xc7d5e014, 0x66c0f461, 0x75b022ff, 0xe5b13aff, 0xd94126ff, 0x7d8b96ff, 0x000000ff,
            0x111419ff, 0x29475f94, 0x335573ff, 0x1179c4ff, 0x57b2ffff, 0x0e1116ff, 0x484e55ff,
        ],
        [
            0x2f445dff, 0x6489b5ff, 0x75b022ff, 0xe5b13aff, 0xd94126ff, 0x7d8b96ff, 0x000000ff,
            0x111419ff, 0x29475f94, 0x335573ff, 0x1179c4ff, 0x57b2ffff, 0x0e1116ff, 0x484e55ff,
        ],
        [
            0xd3e1f3ff, 0x89a7cdff, 0x4c7413ff, 0x937122ff, 0xa6301bff, 0x869ab3ff, 0x272f38ff,
            0xf4fbffff, 0xe6f1ffff, 0xcee0f6ff, 0x0c619eff, 0x09558cff, 0xd4dfecff, 0x484e55ff,
        ],
        [
            0xa8b9cfff, 0x496588ff, 0x4c7413ff, 0x937122ff, 0xa6301bff, 0x869ab3ff, 0x272f38ff,
            0xf4fbffff, 0xe6f1ffff, 0xcee0f6ff, 0x0c619eff, 0x09558cff, 0xd4dfecff, 0x484e55ff,
        ],
        [
            0xffffff0f, 0xffffff33, 0x00f593ff, 0xffb31aff, 0xeb0400ff, 0x7a7a85ff, 0x000000ff,
            0x0c0c0eff, 0x26262d94, 0x323239ff, 0x6e34c4ff, 0xa270ffff, 0x0a0a0cff, 0x4c4c55ff,
        ],
        [
            0x424247ff, 0x85858fff, 0x00f593ff, 0xffb31aff, 0xeb0400ff, 0x7a7a85ff, 0x000000ff,
            0x0c0c0eff, 0x26262d94, 0x323239ff, 0x6e34c4ff, 0xa270ffff, 0x0a0a0cff, 0x4c4c55ff,
        ],
        [
            0xdfdfe3ff, 0xa4a4acff, 0x00a460ff, 0xa4720dff, 0xb40200ff, 0x98989dff, 0x2d2c38ff,
            0xfafafcff, 0xf0f0f3ff, 0xdddde3ff, 0x58289eff, 0x4d228cff, 0xdddee1ff, 0x4c4c55ff,
        ],
        [
            0xb7b7bcff, 0x62626aff, 0x00a460ff, 0xa4720dff, 0xb40200ff, 0x98989dff, 0x2d2c38ff,
            0xfafafcff, 0xf0f0f3ff, 0xdddde3ff, 0x58289eff, 0x4d228cff, 0xdddee1ff, 0x4c4c55ff,
        ],
        [
            0xf0f6fc14, 0x484f58ff, 0x3fb950ff, 0xd29922ff, 0xf85149ff, 0x7d8590ff, 0x000000ff,
            0x090c10ff, 0x1f293794, 0x272e38ff, 0x427ec4ff, 0x78b7ffff, 0x010409ff, 0x484d55ff,
        ],
        [
            0x394351ff, 0x7687a1ff, 0x3fb950ff, 0xd29922ff, 0xf85149ff, 0x7d8590ff, 0x000000ff,
            0x090c10ff, 0x1f293794, 0x272e38ff, 0x427ec4ff, 0x78b7ffff, 0x010409ff, 0x484d55ff,
        ],
        [
            0xd9e0ebff, 0x97a6bcff, 0x277b33ff, 0x876112ff, 0xbe3c36ff, 0x8f99a7ff, 0x282e38ff,
            0xf7faffff, 0xebf1f8ff, 0xd6dfecff, 0x33659eff, 0x2c598cff, 0xd9dee6ff, 0x484d55ff,
        ],
        [
            0xb0b8c4ff, 0x576478ff, 0x277b33ff, 0x876112ff, 0xbe3c36ff, 0x8f99a7ff, 0x282e38ff,
            0xf7faffff, 0xebf1f8ff, 0xd6dfecff, 0x33659eff, 0x2c598cff, 0xd9dee6ff, 0x484d55ff,
        ],
        [
            0x00000014, 0x9b917fff, 0x2e8b57ff, 0xb8860bff, 0xc0392bff, 0x857b6bff, 0x000000ff,
            0xfffdf8ff, 0xddd6c894, 0xd0c6b6ff, 0x56affdff, 0x1179c4ff, 0xe9e4dcff, 0x514c44ff,
        ],
        [
            0x938f8aff, 0x4a4845ff, 0x2e8b57ff, 0xb8860bff, 0xc0392bff, 0x857b6bff, 0x000000ff,
            0xfffdf8ff, 0xddd6c894, 0xd0c6b6ff, 0x56affdff, 0x1179c4ff, 0xe9e4dcff, 0x514c44ff,
        ],
        [
            0xe4dfd6ff, 0xaea391ff, 0x1b5b37ff, 0x755404ff, 0x93291eff, 0x9e978bff, 0x332d22ff,
            0xfcfaf5ff, 0xf3f0e9ff, 0xe3ddd2ff, 0x0c619eff, 0x09558cff, 0xe1ddd7ff, 0x514c44ff,
        ],
        [
            0xbcb7acff, 0x6c6251ff, 0x1b5b37ff, 0x755404ff, 0x93291eff, 0x9e978bff, 0x332d22ff,
            0xfcfaf5ff, 0xf3f0e9ff, 0xe3ddd2ff, 0x0c619eff, 0x09558cff, 0xe1ddd7ff, 0x514c44ff,
        ],
    ];
    /// Pale paper colours in the order of the theme file's roles.
    const PAPER: [&str; 18] = [
        "e9e4dc", "efe9e0", "f6f1e8", "efe9e0", "e7e0d5", "ddd5c8", "d0c6b6", "fffdf8", "221d15",
        "554d40", "857b6b", "00000014", "cfc6b8", "9b917f", "2e8b57", "b8860b", "c0392b", "2f6f9f",
    ];

    /// The theme and scheme of a row of the tables here.
    fn themed(row: usize) -> (Theme, bool) {
        let mut theme = Theme {
            high: row % 2 == 1,
            ..Theme::default()
        };
        if row < 24 {
            theme.preset = row / 4;
        } else {
            let mut paper = Custom::fork(3);
            for (i, hex) in PAPER.iter().enumerate() {
                assert!(paper.set_hex(i, hex));
            }
            theme.own = true;
            theme.custom = Some(Arc::new(paper));
        }
        (theme, row % 4 > 1)
    }
    /// Browsers round a mixed channel their own way.
    fn near(got: Color, want: u32) -> bool {
        [got.r, got.g, got.b, got.a]
            .into_iter()
            .zip(want.to_be_bytes())
            .all(|(a, b)| a.abs_diff(b) <= 1)
    }

    #[test]
    fn every_theme_has_the_tones_a_browser_paints() {
        let solid = |c: Color| rgb(c.r, c.g, c.b);
        for (row, want) in CHROME.iter().enumerate() {
            let (theme, light) = themed(row);
            let t = Tones::of(&theme, light);
            let got = [
                t.line_subtle,
                t.line_strong,
                t.presence_online,
                t.presence_idle,
                t.presence_dnd,
                t.presence_offline,
                solid(t.scrim),
                t.surface_pop,
                t.surface_hover,
                t.surface_active,
                t.accent_quiet,
                t.accent_hover,
                t.surface_stage,
                t.face_away,
            ];
            for (i, (got, want)) in got.into_iter().zip(want).enumerate() {
                assert!(
                    near(got, *want),
                    "row {row}, tone {i}: {got:?} for {want:08x}"
                );
            }
            let casts = [
                t.scrim,
                t.scrim_strong,
                t.elev_drawer,
                t.elev_pop,
                t.elev_modal,
            ];
            let want = if light {
                [82, 97, 46, 36, 61]
            } else {
                [128, 140, 128, 115, 158]
            };
            assert_eq!(casts.map(|c| c.a), want);
        }
    }
    #[test]
    fn a_roles_ground_is_the_palettes_dark_one_on_both_schemes() {
        for row in 0..CHROME.len() {
            let (theme, light) = themed(row);
            let want = match row / 4 {
                6 => 0xefe9e0,
                preset => Custom::fork(preset).dark(),
            };
            let got = Tones::of(&theme, light).surface_dark;
            assert_eq!(got, color(want), "row {row}");
        }
    }
    /// The same for `--warn-text`, dark and light: high contrast leaves it.
    const WARNING: [[u32; 2]; 7] = [
        [0xf5c87a, 0x7e5c15],
        [0xf5c87a, 0x7e5c15],
        [0xf5c87a, 0x7e5c15],
        [0xedc87d, 0x785b1a],
        [0xffca75, 0x865c08],
        [0xdfb66f, 0x6d4e0c],
        [0x755404, 0x5f4303],
    ];
    #[test]
    fn every_theme_warns_in_the_words_colour_of_a_browser() {
        for row in 0..CHROME.len() {
            let (theme, light) = themed(row);
            let got = Tones::of(&theme, light).warn_text;
            let want = WARNING[row / 4][usize::from(light)];
            assert!(near(got, want << 8 | 255), "row {row}: {got:?}");
        }
    }
    /// The same for `--text`, `--text-muted`, `--text-faint`, `--line`,
    /// `--accent`, `--on-accent`, `--accent-text`, `--live`, `--danger-text`,
    /// `--accent-edge`, `--neutral-edge` and `--danger-edge`.
    const LETTERING: [[u32; 12]; 28] = [
        [
            0xf3f4f6, 0xb9bec9, 0x9aa0ad, 0x292e39, 0x6f65d1, 0xffffff, 0xc4c5f1, 0x94e6b5,
            0xffa29e, 0x342f68, 0x111114, 0x6b2123,
        ],
        [
            0xffffff, 0xdddee2, 0xcecfd5, 0x5b5d68, 0x6f65d1, 0xffffff, 0xdcddf7, 0xcff4dc,
            0xffccc9, 0x342f68, 0x111114, 0x6b2123,
        ],
        [
            0x1c1e24, 0x50525a, 0x61636d, 0xccced6, 0x4b4490, 0xffffff, 0x2f2a5e, 0x248958,
            0x9c3437, 0x211d46, 0x616265, 0x6b2123,
        ],
        [
            0x090909, 0x2c2d34, 0x3b3d45, 0x90929b, 0x4b4490, 0xffffff, 0x24204b, 0x186540,
            0x7f282b, 0x211d46, 0x616265, 0x6b2123,
        ],
        [
            0xf2f3f5, 0xb5bac1, 0xafb3bb, 0x3f4147, 0x6f65d1, 0xffffff, 0xc4c5f1, 0x82c694,
            0xff9a92, 0x342f68, 0x16171a, 0x6b1618,
        ],
        [
            0xffffff, 0xdcdee3, 0xcdcfd6, 0x595d6a, 0x6f65d1, 0xffffff, 0xdcddf7, 0xc5e5cc,
            0xffc8c2, 0x342f68, 0x16171a, 0x6b1618,
        ],
        [
            0x1b1e25, 0x4f525c, 0x5f636f, 0xcaced8, 0x4b4490, 0xffffff, 0x2f2a5e, 0x126936,
            0x9c2527, 0x211d46, 0x606266, 0x6b1618,
        ],
        [
            0x090909, 0x2b2e35, 0x3a3d46, 0x8e929d, 0x4b4490, 0xffffff, 0x24204b, 0x0b4d26,
            0x7f1c1e, 0x211d46, 0x606266, 0x6b1618,
        ],
        [
            0xe8e8e8, 0xa7a7a7, 0xa0a0a0, 0x282828, 0x1db954, 0x000000, 0xb8e6bf, 0x85d493,
            0xfd8e85, 0x095b26, 0x111111, 0x67040c,
        ],
        [
            0xffffff, 0xdedede, 0xcfcfcf, 0x5d5d5d, 0x1db954, 0x000000, 0xd6f1da, 0xc7ebcc,
            0xffc2bb, 0x095b26, 0x111111, 0x67040c,
        ],
        [
            0x1e1e1e, 0x525252, 0x636363, 0xcecece, 0x117f38, 0xffffff, 0x075221, 0x0f7633,
            0x960916, 0x043d17, 0x626262, 0x67040c,
        ],
        [
            0x090909, 0x2e2e2e, 0x3d3d3d, 0x929292, 0x117f38, 0xffffff, 0x044119, 0x085724,
            0x7a0510, 0x043d17, 0x626262, 0x67040c,
        ],
        [
            0xf1f1f1, 0xc7d5e0, 0xd1d9df, 0x2a475e, 0x1a9fff, 0x000000, 0xb5dcff, 0xa6cd7f,
            0xf19785, 0x074d80, 0x11212f, 0x5f170b,
        ],
        [
            0xffffff, 0xd4dfec, 0xc3d1e2, 0x445f82, 0x1a9fff, 0x000000, 0xd4ebff, 0xd5e8c4,
            0xfac6bb, 0x074d80, 0x11212f, 0x5f170b,
        ],
        [
            0x0f1f32, 0x3f546e, 0x4c6584, 0xbbd1eb, 0x0e6db1, 0xffffff, 0x064674, 0x497012,
            0x8b2614, 0x033357, 0x5a636d, 0x5f170b,
        ],
        [
            0x090909, 0x1e2f43, 0x2a3e57, 0x7d94b1, 0x0e6db1, 0xffffff, 0x04375d, 0x34520a,
            0x711d0f, 0x033357, 0x5a636d, 0x5f170b,
        ],
        [
            0xefeff1, 0xadadb8, 0xa4a4ae, 0x35353b, 0x9146ff, 0xffffff, 0xd1bfff, 0x92fabb,
            0xfe8d7d, 0x461e80, 0x101014, 0x680100,
        ],
        [
            0xffffff, 0xdddee1, 0xcfcfd3, 0x5d5d65, 0x9146ff, 0xffffff, 0xe4daff, 0xd0fedf,
            0xffc2b7, 0x461e80, 0x101014, 0x680100,
        ],
        [
            0x1e1e22, 0x525258, 0x62626a, 0xceced4, 0x632eb1, 0xffffff, 0x3f1b74, 0x009e5d,
            0x970100, 0x2e1157, 0x616164, 0x680100,
        ],
        [
            0x090909, 0x2d2d32, 0x3c3c42, 0x919198, 0x632eb1, 0xffffff, 0x32145d, 0x007543,
            0x7b0100, 0x2e1157, 0x616164, 0x680100,
        ],
        [
            0xf0f6fc, 0xb1bac4, 0xa8b1bb, 0x30363d, 0x58a6ff, 0x000000, 0xc1deff, 0x8ed391,
            0xffa196, 0x285180, 0x0b0e13, 0x6e1f1b,
        ],
        [
            0xffffff, 0xd9dee6, 0xc9d0da, 0x515f72, 0x58a6ff, 0x000000, 0xdbecff, 0xcbebcc,
            0xffccc5, 0x285180, 0x0b0e13, 0x6e1f1b,
        ],
        [
            0x171e29, 0x495362, 0x586476, 0xc5cfde, 0x3a72b1, 0xffffff, 0x234974, 0x257630,
            0xa0312c, 0x183557, 0x5e6268, 0x6e1f1b,
        ],
        [
            0x090909, 0x262e3a, 0x343e4c, 0x8893a4, 0x3a72b1, 0xffffff, 0x1b3a5d, 0x195722,
            0x822622, 0x183557, 0x5e6268, 0x6e1f1b,
        ],
        [
            0x221d15, 0x554d40, 0x5b5f66, 0xcfc6b8, 0x1a9fff, 0x000000, 0x064471, 0x1a5735,
            0x7b2118, 0x074d80, 0x5b564f, 0x54140d,
        ],
        [
            0x000000, 0x030303, 0x0a0a09, 0x706e69, 0x1a9fff, 0x000000, 0x01182e, 0x062312,
            0x340905, 0x074d80, 0x5b564f, 0x54140d,
        ],
        [
            0x231d14, 0x595245, 0x6b6253, 0xd5cdc1, 0x0e6db1, 0xffffff, 0x064674, 0x1a5735,
            0x7b2118, 0x033357, 0x64615c, 0x54140d,
        ],
        [
            0x090909, 0x332d23, 0x433c30, 0x999183, 0x0e6db1, 0xffffff, 0x04375d, 0x103f25,
            0x631911, 0x033357, 0x64615c, 0x54140d,
        ],
    ];
    #[test]
    fn every_theme_has_the_lettering_a_browser_paints() {
        for (row, want) in LETTERING.iter().enumerate() {
            let (theme, light) = themed(row);
            let t = Tones::of(&theme, light);
            let p = palette(theme, light);
            let edges = [t.accent_edge, t.neutral_edge, t.danger_edge];
            let roles = [4, 5, 6, 3, 7, 14, 8, 9, 12].map(|i| p[i]);
            for (i, (got, want)) in roles.into_iter().chain(edges).zip(want).enumerate() {
                // The faint of one's own colours is worked out here, and the
                // page the table is from was given one.
                let given = i == 2 && row == 24;
                assert!(
                    given || near(got, want << 8 | 255),
                    "row {row}, {i}: {got:?} for {want:06x}"
                );
            }
        }
    }
}
