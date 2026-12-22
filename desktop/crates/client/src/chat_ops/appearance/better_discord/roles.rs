//! Which of Discord's variables paint what our palette's roles paint, in the
//! order they are tried, and the palette made of them, as
//! lib/betterDiscord/roles.ts. The names are its table's.
use super::{
    super::{
        Custom,
        color::{Pixel, blend, legible, lum, pack, solid},
    },
    Backgrounds,
};
use std::collections::{BTreeSet, HashMap};

const ACCENT: [&str; 21] = [
    "--brand-500",
    "--brand-experiment",
    "--control-brand-foreground",
    "--text-brand",
    "--brand-560",
    "--dplus-accent-ui",
    "--main-theme-color",
    "--darkplus-sec",
    "--themeColor1",
    "--mainColor",
    "--primary1-colour",
    "--ocean-color1",
    "--accent",
    "--primary-color",
    "--nox-accent",
    "--gx-accent",
    "--var-accent",
    "--custom-accent",
    "--nord-blue",
    "--ieytd-color-1",
    "--text-link",
];
/// The channel list and the member list.
const SIDEBAR: [&str; 8] = [
    "--background-base-lower",
    "--background-secondary",
    "--sidebar-panel-color",
    "--bg-secondary",
    "--darkplus-bg2",
    "--custom-secondary-bg",
    "--nox-level2",
    "--stellarr-sidebar",
];
/// In the order of `ROLES`.
const NAMES: [&[&str]; 18] = [
    // The frame around everything: the server list, the title bar.
    &[
        "--background-base-lowest",
        "--background-tertiary",
        "--app-frame-background",
        "--app-background",
        "--app-bg",
        "--darkplus-bg",
        "--backgroundColor02",
        "--gx-main-bg",
        "--stellarr-frame",
    ],
    &SIDEBAR,
    // The chat itself.
    &[
        "--background-base-low",
        "--chat-background-default",
        "--background-primary",
        "--chat-color",
        "--app-foreground",
        "--dplus-bgc-ui-base",
        "--bg-primary",
        "--darkplus-bg",
        "--backgroundColor01",
        "--ocean-bg",
        "--gx-main-bg",
        "--custom-bg",
        "--nord-dark1",
        "--stellarr-chat",
        "--stellarr-backdrop",
        "--custom-theme-base-color",
    ],
    &SIDEBAR,
    // Fields: the message box and inputs.
    &[
        "--input-background-default",
        "--channeltextarea-background",
        "--background-surface-high",
        "--background-secondary-alt",
        "--main-textarea-color",
        "--textbox-background",
        "--textarea-background",
        "--message-box-transparency",
        "--nox-level1-5",
        "--stellarr-input",
    ],
    &[
        "--background-mod-subtle",
        "--interactive-background-hover",
        "--background-modifier-hover",
        "--message-color-hover",
        "--hover-color",
    ],
    &[
        "--background-mod-normal",
        "--interactive-background-selected",
        "--background-modifier-selected",
        "--background-modifier-active",
    ],
    // Popouts, menus and cards.
    &[
        "--background-surface-higher",
        "--background-surface-high",
        "--background-floating",
        "--card-background-default",
        "--popout-color",
        "--dplus-bgc-popout",
        "--modal-background",
        "--var-popout-color",
        "--tooltip-color",
    ],
    &[
        "--text-default",
        "--text-normal",
        "--chat-font-color",
        "--text-color",
        "--xp-txt-color",
        "--header-primary",
        "--gx-text-normal",
        "--custom-text",
        "--nord-light1",
        "--ieytd-color-2",
        "--stellarr-message",
    ],
    // Channel names, icons, secondary lines.
    &[
        "--text-subtle",
        "--channels-default",
        "--interactive-normal",
        "--interactive-text-default",
        "--header-secondary",
        "--chat-subtext-color",
        "--inactivetext-colour",
    ],
    // Timestamps and muted channels: Discord's dimmest tier.
    &[
        "--text-muted",
        "--channel-text-area-placeholder",
        "--interactive-muted",
        "--input-placeholder-color",
    ],
    &[
        "--border-subtle",
        "--border-muted",
        "--background-modifier-accent",
        "--separator-color",
        "--border-color",
    ],
    &[
        "--border-normal",
        "--border-subtle",
        "--background-modifier-accent",
        "--separator-color",
        "--border-color",
    ],
    &["--border-strong", "--border-normal"],
    &[
        "--status-positive",
        "--text-feedback-positive",
        "--status-online",
        "--green-360",
        "--rs-online-color",
        "--green-color",
        "--online-color",
    ],
    &[
        "--status-warning",
        "--text-feedback-warning",
        "--status-idle",
        "--yellow-300",
        "--rs-idle-color",
        "--yellow-color",
        "--idle-color",
    ],
    &[
        "--status-danger",
        "--text-feedback-critical",
        "--status-dnd",
        "--red-400",
        "--rs-dnd-color",
        "--red-color",
        "--dnd-color",
        "--nox-important-notification",
        "--nord-red",
    ],
    &[
        "--text-feedback-info",
        "--text-link",
        "--info-help-foreground",
    ],
];
/// Over the wallpaper, in themes that leave the chat clear.
pub(super) const SHADING: [&str; 4] = [
    "--background-shading",
    "--middle-shading",
    "--theme-transparency",
    "--backgroundColor",
];
const NORD: [&str; 1] = ["--neutral-83"];
/// Where they stand in `ROLES`.
const DARKEST: usize = 0;
const SIDE: usize = 1;
const PRIMARY: usize = 2;
const SECONDARY: usize = 3;
const NORMAL: usize = 8;

/// Every variable of Discord's the tables name. The `--stellarr-*` ones are
/// read off painted elements instead.
pub(super) fn variables() -> BTreeSet<&'static str> {
    let own = |name: &&str| !name.starts_with("--stellarr-");
    NAMES
        .into_iter()
        .flatten()
        .chain(&ACCENT)
        .chain(&SHADING)
        .chain(&NORD)
        .copied()
        .filter(own)
        .collect()
}

pub(super) struct Mapped {
    /// 0xrrggbb, when the theme sets one.
    pub accent: Option<u32>,
    /// Only when the theme's backgrounds came across.
    pub palette: Option<Palette>,
}
pub(super) struct Palette {
    /// 0xrrggbb, ours when the theme sets none.
    pub accent: u32,
    /// 0xrrggbbaa in the order of `ROLES`.
    pub roles: [u32; 18],
    pub filled: bool,
    pub backgrounds: Backgrounds,
    /// The frame, the chat or the sidebar is one of Discord's variables, not
    /// the paint of an element.
    pub declared: bool,
}
/// A colour and the variable it was read from, without one when it is ours.
#[derive(Clone, Copy)]
struct Read {
    name: Option<&'static str>,
    colour: u32,
}
const BLACK: Pixel = [0.; 3];
fn mix(a: Pixel, b: Pixel, amount: f64) -> Pixel {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * amount)
}

/// Keeps the paint the theme defines, then fills in the rest from a real
/// surface or the wallpaper. `colours` are 0xrrggbbaa.
pub(super) fn map(colours: &HashMap<&'static str, u32>, pictured: bool) -> Mapped {
    let pick = |names: &[&'static str]| {
        let mut names = names.iter();
        names.find_map(|&name| {
            let colour = *colours.get(name)?;
            let name = Some(name);
            (colour & 255 > 0).then_some(Read { name, colour })
        })
    };
    let role = |role: usize| pick(NAMES[role]);
    let accent = pick(&ACCENT).map(|found| pack(blend(found.colour, BLACK)));

    // A picture theme leaves the chat unset or clear: what is there is the
    // picture under its shading, or under black, which is then ours.
    let chat = role(PRIMARY);
    let shading = (pictured && chat.is_none()).then(|| {
        pick(&SHADING).unwrap_or(Read {
            name: None,
            colour: 255,
        })
    });
    let nord = colours.get("--nord-dark1").and_then(|_| pick(&NORD));
    let darkest = role(DARKEST).or(nord).or(shading);
    let side = role(SIDE).or(nord);
    let primary = chat.or(shading);
    let Some(surface) = primary.or(side).or(darkest) else {
        return Mapped {
            accent,
            palette: None,
        };
    };

    // The frame first, onto black; everything else onto the frame.
    let frame = blend(darkest.or(side).unwrap_or(surface).colour, BLACK);
    let room = blend(surface.colour, frame);
    let half = mix(frame, room, 0.5);
    let near = solid(pack(room));
    let safe = if (lum(near) + 0.05).powi(2) >= 0.05 * 1.05 {
        BLACK
    } else {
        [1.; 3]
    };
    let normal = role(NORMAL);
    let text = normal.map_or(safe, |found| {
        solid(legible(blend(found.colour, near), safe, near))
    });
    let step = |amount| mix(room, text, amount);
    let line = if lum(text) > lum(room) {
        0xffff_ff00
    } else {
        0
    };
    let ours = Custom::fork(0);

    let found: [Option<Read>; 18] = std::array::from_fn(|i| match i {
        DARKEST => darkest,
        SIDE => side,
        PRIMARY => primary,
        _ => role(i),
    });
    let opaque = |colour: Pixel| pack(colour) << 8 | 255;
    let roles = std::array::from_fn(|i| match (i, found[i]) {
        (NORMAL, _) => opaque(text),
        (11..=13, Some(found)) => found.colour,
        (_, Some(found)) => opaque(blend(
            found.colour,
            match i {
                DARKEST => BLACK,
                SIDE | PRIMARY | SECONDARY | 7 => frame,
                _ => room,
            },
        )),
        (DARKEST | 7, None) => opaque(frame),
        (PRIMARY, None) => opaque(room),
        (SIDE | SECONDARY, None) => opaque(half),
        (4, None) => opaque(step(0.04)),
        (5, None) => opaque(step(0.06)),
        (6, None) => opaque(step(0.12)),
        (9, None) => opaque(step(0.75)),
        (10, None) => opaque(step(0.5)),
        (11, None) => line | 0x0f,
        (12, None) => line | 0x1f,
        (13, None) => line | 0x33,
        (_, None) => ours.roles[i],
    });
    let read = |found: Option<Read>| found.and_then(|found| found.name);
    let declared = |i: usize| {
        read(found[i]).is_some_and(|name| {
            name != "--custom-theme-base-color" && !name.starts_with("--stellarr-")
        })
    };
    Mapped {
        accent,
        palette: Some(Palette {
            accent: accent.unwrap_or(ours.accent),
            roles,
            filled: found.iter().any(|&found| read(found).is_none()),
            backgrounds: match shading {
                None => Backgrounds::Colours,
                Some(Read { name: Some(_), .. }) => Backgrounds::Shaded,
                Some(_) => Backgrounds::Unshaded,
            },
            declared: [PRIMARY, DARKEST, SECONDARY].into_iter().any(declared),
        }),
    }
}
