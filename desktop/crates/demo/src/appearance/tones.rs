//! The theme's colours the sixteen palette roles leave out, each named
//! after the web's token it stands for. They follow `design/themes.ts` and
//! `styles/themes/recipe.css` on every preset, on a person's own colours, on
//! both schemes and at high contrast. The see-through ones carry their
//! opacity, so they are painted straight over what they lie on.
use super::*;
use stellarr_client::chat_ops::appearance::color::{mixed, neutral};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Tones {
    /// `--line-subtle`: the rules inside a panel.
    pub line_subtle: Color,
    /// `--line-strong`: a hovered or dropped-on edge.
    pub line_strong: Color,
    /// `--live-line`: the success colour as chosen, under `--on-live`.
    pub live_line: Color,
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
    /// `--surface-stage`: the ground behind a call, a video and an activity.
    pub surface_stage: Color,
    /// `--surface-hover`: under what the pointer rests on. See-through on
    /// the dark scheme.
    pub surface_hover: Color,
    /// `--surface-active`: under what is held down or chosen.
    pub surface_active: Color,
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
}
/// A colour written with its opacity in the lowest byte.
fn rgba(n: u32) -> Color {
    let [r, g, b, a] = n.to_be_bytes();
    Color::rgba(r, g, b, a)
}
impl Tones {
    pub fn of(theme: &Theme, light: bool) -> Self {
        let preset = &PRESETS[theme.preset];
        let own = theme.selected();
        let [subtle, strong, faint, warning] = own.map_or(preset.asides, |c| c.asides());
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
                let ink = if contrast(color(r[0]), WHITE) >= contrast(color(r[0]), rgb(0, 0, 0)) {
                    0xffffff
                } else {
                    0
                };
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
            danger_soft: rgba(danger << 8 | if light { 31 } else { 36 }),
            presence_online: mark(success, 74),
            presence_idle: mark(warning, 72),
            presence_dnd: mark(danger, 82),
            presence_offline: if light { grey(680, 12) } else { color(faint) },
            face_away: color(neutral((hue.0, 10), 420, 15)),
            surface_pop,
            surface_stage,
            surface_hover,
            surface_active,
            accent_quiet: color(quiet),
            accent_hover: color(stronger),
            scrim: cast(128, 82),
            scrim_strong: cast(140, 97),
            elev_drawer: cast(128, 46),
            elev_pop: cast(115, 36),
            elev_modal: cast(158, 61),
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

    #[test]
    fn every_theme_has_the_tones_a_browser_paints() {
        let mut paper = Custom::fork(3);
        for (i, hex) in PAPER.iter().enumerate() {
            assert!(paper.set_hex(i, hex));
        }
        let channels = |c: Color| [c.r, c.g, c.b, c.a];
        let solid = |c: Color| rgb(c.r, c.g, c.b);
        for (row, want) in CHROME.iter().enumerate() {
            let (light, high) = (row % 4 > 1, row % 2 == 1);
            let mut theme = Theme {
                high,
                ..Theme::default()
            };
            if row < 24 {
                theme.preset = row / 4;
            } else {
                theme.own = true;
                theme.custom = Some(Arc::new(paper.clone()));
            }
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
                // Browsers round a mixed channel their own way.
                let near = channels(got)
                    .into_iter()
                    .zip(want.to_be_bytes())
                    .all(|(a, b)| a.abs_diff(b) <= 1);
                assert!(near, "row {row}, tone {i}: {got:?} for {want:08x}");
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
}
