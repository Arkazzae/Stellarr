//! The web's cases, and what the browser did for it there: the tables below
//! hold what Chromium 159 answered for the same sheets.
use super::{
    net::{canonical, is_public, public, released},
    sources::Repository,
    *,
};
use std::collections::HashMap;

/// The variable the small sheets set, which the tables of roles read.
const X: &str = "--accent";
fn evaluated(css: &str, variant: Variant) -> Evaluation {
    let parts = sheet::read(css);
    cascade::evaluate(&parts, &sheet::custom_names(&parts), variant)
}
/// What `--x` comes to on Discord's page.
fn x(css: &str) -> Option<u32> {
    let css = css.replace("--x", X);
    evaluated(&css, Variant::Dark).colours.get(X).copied()
}
fn close(a: u32, b: u32, most: u32) -> bool {
    a.to_be_bytes()
        .into_iter()
        .zip(b.to_be_bytes())
        .all(|(a, b)| u32::from(a.abs_diff(b)) <= most)
}
#[track_caller]
fn all_red(sheets: &[&str]) {
    for css in sheets {
        assert_eq!(x(css), Some(0xff0000ff), "{css}");
    }
}
#[track_caller]
fn all_unset(sheets: &[&str]) {
    for css in sheets {
        assert_eq!(x(css), None, "{css}");
    }
}

#[test]
fn the_strongest_declaration_wins() {
    all_red(&[
        ":root{--x:lime}:root{--x:red}",
        ":root{--x:red!important}:root{--x:lime}",
        ":root{--x:lime;--x:red ! important;--x:blue}",
        // The element's own beats a stronger one it would inherit.
        "body.theme-dark{--x:lime!important}#stellarr-probe{--x:red}",
        ":is(#nope, body){--x:red}body.theme-dark{--x:lime}",
        ":where(#app-mount){--x:lime}div{--x:red}",
        "#nope, :root{& body{--x:red}}html.theme-dark.theme-dark body{--x:lime}",
        "@layer a{:root{--x:lime}}:root{--x:red}",
        "@layer a,b;@layer b{:root{--x:red}}@layer a{:root{--x:lime}}",
        "@layer a{@layer b{:root{--x:lime}}:root{--x:red}}",
        "@layer a,b;@layer b{:root{--x:lime!important}}\
         @layer a{:root{--x:red!important}}:root{--x:blue!important}",
        "@layer a{:root{--x:red}}:root{--x:revert-layer}",
        ":root{--x:lime;&{--x:blue}--x:red}",
        // What cannot be read never takes part.
        ":root{--x:red;--x:blue)}",
        ":root{--x:red;--y:(;}body{--x:lime}",
        ":root{--x:red;--y:{a:b};}",
        ":root{--x:red}body, :nonsense{--x:lime}",
        ":root{--x:red};:root{--x:lime}",
        "@frob x{:root{--x:lime}}:root{--x:red}",
    ]);
    all_unset(&[
        ":root{--x:red}body{--x:initial}",
        "@media screen{;:root{--x:red}}",
    ]);
}
#[test]
fn a_variable_takes_its_fallback_only_when_it_is_not_set() {
    all_red(&[
        ":root{--a:red;--x:var(--a, lime)}",
        ":root{--x:var(--a, var(--b, red))}",
        ":root{--e:;--x:var(--e) red}",
        ":root{--x:var(--e,) red}",
        ":root{--x:red}body{--x:unset}",
        // Where it is used, not where it was written.
        ":root{--a:lime;--x:var(--a)}body{--a:red;--x:var(--a)}",
        ":root{--y:lime}body{--y:var(--missing)}#stellarr-probe{--x:var(--y, red)}",
    ]);
    all_unset(&[
        ":root{--x:var(--a)}",
        // Not its parent's.
        ":root{--x:red}body{--x:var(--missing)}",
        ":root{--x:currentcolor}",
        ":root{--x:var(--y, unset)}",
        ":root{--x:env(nope, red)}",
    ]);
}
#[test]
fn variables_that_wait_for_each_other_are_not_set() {
    all_red(&[
        ":root{--a:var(--b, lime);--b:var(--a, blue);--x:var(--a, red)}",
        ":root{--a:var(--b);--b:var(--a);--w:var(--b, red);--x:var(--w)}",
        // A fallback nobody takes is no circle.
        ":root{--a:var(--b, var(--a));--b:red;--x:var(--a)}",
    ]);
    all_unset(&[
        ":root{--x:var(--x, red)}",
        ":root{--x:red}body{--x:var(--x)}",
    ]);
}
#[test]
fn a_hostile_sheet_ends_without_an_answer() {
    // Each doubles the one before.
    let mut css = String::from(":root{--v0:red red;");
    for i in 1..64 {
        css += &format!("--v{i}:var(--v{0}) var(--v{0});", i - 1);
    }
    assert_eq!(x(&(css + "--x:var(--v63)}")), None);
    // Each waits for the one before.
    let mut css = String::from(":root{--v0:red;");
    for i in 1..20_000 {
        css += &format!("--v{i}:var(--v{});", i - 1);
    }
    assert_eq!(x(&(css + "--x:var(--v19999)}")), None);
    // The same through as many brackets as one value may have.
    let mut css = String::from(":root{--v0:red;");
    for i in 1..200 {
        let (open, close) = ("(".repeat(40), ")".repeat(40));
        css += &format!("--v{i}:{open}var(--v{}){close};", i - 1);
    }
    assert_eq!(x(&(css + "--x:var(--v199)}")), None);
    let deep = |open: &str, close: &str| open.repeat(20_000) + &close.repeat(20_000);
    for css in [
        format!(":root{{--x:{}}}", deep("(", ")")),
        deep("a{", "}"),
        deep("@media screen{", "}"),
        format!("{}{{--x:red}}", deep(":is(", ")")),
        format!("@layer {}b{{:root{{--x:red}}}}", "a.".repeat(20_000)),
    ] {
        assert_eq!(x(&css), None);
    }
}
#[test]
fn selectors_find_discords_elements() {
    all_red(&[
        ":root:has(#stellarr-chat){--x:red}",
        ":root:not(:has(.nothing)){--x:red}",
        ":is(:nonsense, body){--x:red}",
        "body, body::-webkit-thing{--x:red}",
        "body:not(:hover):dir(ltr){--x:red}",
        "[class^=\"theme\"]{--x:red}",
        "[class*=\"THEME-DARK\" i]{--x:red}",
        "[class|=theme]{--x:red}",
        ".theme\\-dark{--x:red}",
        "BODY{--x:red}",
        "head + body > div[id]{--x:red}",
        "head{+ body{--x:red}}",
        "body{html &{--x:red}}",
        "html{:nonsense &{--x:lime}--x:red}",
        ":root{@media screen{--x:red}}",
        "body:nth-child(2){--x:red}",
        "body:nth-child(-n + 2){--x:red}",
        "div:nth-child(1 of #app-mount){--x:red}",
        "#stellarr-probe:empty{--x:red}",
        // A stray quote real themes have, which would swallow the sheet.
        "[class*=nope_\"]{--x:lime}body{--x:red}",
    ]);
    all_unset(&[
        "body:not(:nonsense){--x:red}",
        "body, body::-moz-thing{--x:red}",
        ".THEME-dark{--x:red}",
        "body:lang(en){--x:red}",
        "body::before{--x:red}",
        "#stellarr-chat{--x:red}",
        "> body{--x:red}",
    ]);
}
#[test]
fn conditions_answer_as_discords_window_would() {
    all_red(&[
        "@supports (color: color-mix(in lch, red, blue)){:root{--x:red}}",
        "@supports not (-moz-appearance: none){:root{--x:red}}",
        "@supports selector(div:has(+a)){:root{--x:red}}",
        "@supports (not (selector(a:nonsense))) or (color: nonsense){:root{--x:red}}",
        "@media (1000px < width <= 1300px){:root{--x:red}}",
        "@media (min-width: calc(1000px + 1px)) and (min-width: 60em){:root{--x:red}}",
        "@media screen and (min-width: 0px)and (max-width: 6000px){:root{--x:red}}",
        "@media print, (orientation: landscape){:root{--x:red}}",
        "@media not print{:root{--x:red}}",
    ]);
    all_unset(&[
        "@supports (frobnicate: 1){:root{--x:red}}",
        "@media (frobnicate: 1){:root{--x:red}}",
        "@media not (frobnicate: 1){:root{--x:red}}",
        "@media screen and(min-width: 0px){:root{--x:red}}",
        "@media (max-width: 800px){:root{--x:red}}",
        "@media (forced-colors){:root{--x:red}}",
    ]);
    // A rule that may or may not hold leaves the property unknown, not
    // whatever it would have covered.
    all_unset(&[":root{--x:lime}@media (frobnicate: 1){:root{--x:red}}"]);
}
#[test]
fn a_style_query_asks_the_nearest_container() {
    all_red(&[
        ":root{--on:1}@container style(--on: 1){body{--x:red}}",
        ":root{--on:1}body{--on:2}@container root style(--on:1){#app-mount{--x:red}}",
        ":root{--on:1}@container style(--on){body{--x:red}}",
        ":root{--on:1;--want:1}@container style(--on: var(--want)){body{--x:red}}",
        ":root{--on:1;--b:2}@container style((--on:1) and (--b:2)){body{--x:red}}",
        "@container not style(--on:1){body{--x:red}}",
    ]);
    all_unset(&[
        // Never the element itself.
        ":root{--on:1}@container style(--on:1){:root{--x:red}}",
        ":root{--on:1}body{--on:2}@container style(--on:1){#app-mount{--x:red}}",
        ":root{--on:1}@container nope style(--on:1){body{--x:red}}",
        "@container not (min-width:1000px){body{--x:red}}",
        ":root{--on:ON}@container style(--on:on){body{--x:red}}",
    ]);
}
#[test]
fn a_registered_property_falls_back_on_its_initial_value() {
    let color = "syntax:\"<color>\";inherits:true;initial-value:red";
    all_red(&[
        &format!("@property --x{{{color}}}"),
        &format!("@property --x{{{color}}}body{{--x:12px}}"),
    ]);
    all_unset(&[
        "@property --x{syntax:\"<boolean>\";inherits:true;initial-value:red}",
        "@property --x{syntax:\"*\";inherits:false}body{--x:red}",
    ]);
}

#[test]
fn colours_come_out_as_in_a_browser() {
    let table = [
        ("#abc", 0xaabbccff),
        ("#abcd", 0xaabbccdd),
        ("RebeccaPurple", 0x663399ff),
        ("rgb(300, -20, 10)", 0xff000aff),
        ("rgb(10% 20% 30%)", 0x1a334dff),
        ("rgba(var(--trip), .5)", 0x2780e680),
        ("hsl(220, 15%, 10%)", 0x16181dff),
        ("hsl(220 15 10)", 0x16181dff),
        ("hsl(-120, 50%, 50%)", 0x4040bfff),
        ("hsl(calc(1turn / 3) 50% 50%)", 0x40bf40ff),
        (
            "hsl(calc(200 + 20) calc(var(--sf, 1) * 50%) 40%)",
            0x335599ff,
        ),
        ("rgb(calc(10 * 3), min(200, 90), max(10, 20))", 0x1e5a14ff),
        ("rgb(clamp(0, 300, 128) round(12.6) calc(1/0))", 0x800dffff),
        ("hwb(200 20% 30%)", 0x3388b3ff),
        ("hwb(200 70% 80%)", 0x777777ff),
        ("lab(50% 40 -30)", 0xa55babff),
        ("lch(60 50% 120)", 0x61a100ff),
        ("oklab(60% 25% -25%)", 0x9f63baff),
        ("oklch(0.7 0.15 30deg)", 0xed7665ff),
        ("oklch(1.2 0.1 30)", 0xffe6d7ff),
        ("color(srgb-linear 0.1 0.5 0.9)", 0x59bcf3ff),
        ("color(display-p3 0.2 0.5 0.8)", 0x0082d2ff),
        ("color(a98-rgb 0.2 0.5 0.8)", 0x0080d0ff),
        ("color(prophoto-rgb 0.3 0.5 0.7)", 0x009bc6ff),
        ("color(rec2020 0.2 0.5 0.8)", 0x0091d8ff),
        ("color(xyz 0.2 0.3 0.4)", 0x00a7a4ff),
        ("color(xyz-d50 0.2 0.3 0.4)", 0x00a8bdff),
        // Relative ones.
        ("hsl(from #2780e6 h s calc(l - 20))", 0x114f96ff),
        ("rgb(from #2780e680 calc(255 - r) g b)", 0xd880e680),
        (
            "oklch(from #2780e6 calc(l * 0.8) c calc(h + 40))",
            0x6940b4ff,
        ),
        ("lab(from #2780e6 calc(l + 10) a b)", 0x509affff),
        ("hwb(from var(--c1) h w b / 40%)", 0x2780e666),
        ("color(from #2780e6 srgb r g calc(b / 2))", 0x278073ff),
        ("color(from #2780e6 display-p3 r g b)", 0x2780e6ff),
        // Mixed ones.
        ("color-mix(in srgb, red 30%, blue 30%)", 0x80008099),
        ("color-mix(in srgb, #2780e680, #ff000040)", 0x6f559960),
        ("color-mix(in oklab, #2780e6 40%, white)", 0xadcef9ff),
        ("color-mix(in oklch, red, blue)", 0xba00c2ff),
        ("color-mix(in oklch longer hue, red, blue)", 0x009300ff),
        ("color-mix(in hsl, #2780e6, white)", 0xabc1dbff),
        ("color-mix(in lch, #2780e6 25%, black)", 0x182237ff),
        ("color-mix(in lch, white, blue)", 0xaf89ffff),
        ("color-mix(in hwb, #2780e6, #e6a227)", 0x27e638ff),
        ("color-mix(in srgb-linear, #2780e6, #e6a227)", 0xab92abff),
        ("color-mix(#2780e6, #e6a227)", 0x9399a0ff),
        ("color-mix(in srgb, #2780e6 25%, transparent)", 0x2780e640),
        (
            "color-mix(in oklch, oklch(0.7 none 30), oklch(0.5 0.1 200))",
            0x7e873cff,
        ),
        // The hue of a tinted grey says nothing, and neither does what is
        // made from it.
        ("oklch(from #313338 l 0.1 h)", 0x591631ff),
        ("oklch(from #313338 l 0.1 calc(h + 40))", 0x5b1b01ff),
        ("oklch(from oklch(0.5 0.01 200) l 0.1 h)", 0x00747aff),
        ("lch(from #808080 l 30 calc(h + 40))", 0xac7060ff),
        ("hsl(from oklch(from #313338 l 0.1 h) h 80% l)", 0x640b0bff),
        ("color-mix(in oklch, #e4ccff, #111112 60%)", 0x5c5466ff),
        ("color-mix(in oklch, #313338, #5865f2)", 0x434e91ff),
        (
            "color-mix(in lch, oklch(from #313338 l 0.1 h), #5865f2)",
            0x4247a4ff,
        ),
        (
            "color-mix(in srgb, oklch(from #313338 l 0.1 h), #5865f2)",
            0x583e91ff,
        ),
        (
            "color-mix(in hwb, color-mix(in oklch, #313338, white), #5865f2)",
            0x757bc3ff,
        ),
        ("light-dark(red, blue)", 0x0000ffff),
    ];
    for (text, want) in table {
        let css = format!(":root{{--c1:#2780e6;--trip:39, 128, 230;--x:{text}}}");
        let found = x(&css).unwrap_or_else(|| panic!("{text} is not set"));
        assert!(close(found, want, 1), "{text}: {found:08x}, not {want:08x}");
    }
    for text in [
        "rgb(10, 20 30)",
        "rgb(10%, 20, 30)",
        "rgb(1 2 3 4)",
        "rgb(var(--trip) / 50%)",
        "hsl(10, 20, 30)",
        "hsl(0 calc(50% + 10) 50%)",
        "hsl(from red h s)",
        "rgb(from currentcolor r g b)",
        "color-mix(in srgb, currentcolor, red)",
        "linear-gradient(red, blue)",
        "Canvas",
        "red red",
    ] {
        let css = format!(":root{{--trip:39, 128, 230;--x:{text}}}");
        assert_eq!(x(&css), None, "{text}");
    }
    let light = ":root{--x:light-dark(red, blue)}";
    all_red(&[&format!("#stellarr-parent{{color-scheme:light}}{light}")]);
    let css = light.replace("--x", X);
    let seen = evaluated(&css, Variant::Light);
    assert_eq!(seen.colours[X], 0xff0000ff);
}
#[test]
fn painted_panels_count_as_colours() {
    let chat = |css: &str| {
        let css = format!("#stellarr-chat{{{css}}}");
        let seen = evaluated(&css, Variant::Dark).colours;
        seen.get("--stellarr-chat").copied()
    };
    for (css, want) in [
        (
            "background:red url(x) no-repeat center/cover",
            Some(0xff0000ff),
        ),
        ("background:lime;background:red cover", Some(0x00ff00ff)),
        ("background:lime;background:red 5", Some(0x00ff00ff)),
        ("background:lime;background:red, none", Some(0x00ff00ff)),
        ("background:none, red", Some(0xff0000ff)),
        ("background:lime;background:var(--nope)", None),
        ("color:red;background:currentcolor", Some(0xff0000ff)),
        ("background:lime;all:unset", None),
        (
            "background:linear-gradient(to right, red 10%, lime 20% 40%, blue)",
            Some(0x00ff00ff),
        ),
        (
            "background:linear-gradient(45deg in oklch, #111, #222 5px, 30%, #333)",
            Some(0x222222ff),
        ),
        (
            "background:linear-gradient(#0000, #1118, #222)",
            Some(0x222222ff),
        ),
        (
            "background:lime;background:linear-gradient(red, 20%)",
            Some(0x00ff00ff),
        ),
        ("background:radial-gradient(red, blue)", None),
    ] {
        assert_eq!(chat(css), want, "{css}");
    }
    // The text's colour only when it is set below the app's frame.
    let message = |css: &str| {
        let seen = evaluated(css, Variant::Dark).colours;
        seen.get("--stellarr-message").copied()
    };
    assert_eq!(message("#app-mount{color:red}"), None);
    assert_eq!(message("main{color:red}"), Some(0xff0000ff));
    let mixed = "main{color:color-mix(in srgb, currentcolor, red)}";
    assert_eq!(message(mixed), None);
}
#[test]
fn a_typeface_is_the_first_family_that_can_be_read() {
    for (css, want) in [
        ("main{font-family:\"Foo Bar\", serif}", Some("Foo Bar")),
        (
            "main{font:italic 700 14px/1.5 Foo Bar, serif}",
            Some("Foo Bar"),
        ),
        ("main{font-family:Foo;font-family:Bar 12px}", Some("Foo")),
        (
            "body{font-family:Foo}main{font-family:var(--n)}",
            Some("Foo"),
        ),
        ("body{--font:'figtree';font-family:Foo}", Some("figtree")),
        ("body{color:red}", None),
    ] {
        let font = evaluated(css, Variant::Dark).font;
        assert_eq!(font.as_deref(), want, "{css}");
    }
}

/// One of a palette's roles, as its file writes it.
fn role(palette: &Custom, group: &str, name: &str) -> String {
    let at = ROLES.iter().position(|role| *role == (group, name));
    palette.hex(at.unwrap())
}
fn mapped(colours: &[(&'static str, u32)], pictured: bool) -> (Option<Custom>, roles::Mapped) {
    let colours: HashMap<_, _> = colours.iter().copied().collect();
    let mapped = roles::map(&colours, pictured);
    let palette = mapped.palette.as_ref();
    let palette = palette.and_then(|palette| custom(&Meta::default(), None, palette));
    (palette, mapped)
}
#[test]
fn older_names_of_discords_variables_paint_the_same_roles() {
    let (now, _) = mapped(
        &[
            ("--background-base-lowest", 0x0a0b0dff),
            ("--background-base-low", 0x16181dff),
            ("--text-default", 0x8592adff),
            ("--brand-500", 0x46aec5ff),
        ],
        false,
    );
    let (before, _) = mapped(
        &[
            ("--background-tertiary", 0x0a0b0dff),
            ("--background-primary", 0x16181dff),
            ("--text-normal", 0x8592adff),
            ("--brand-experiment", 0x46aec5ff),
        ],
        false,
    );
    let now = now.unwrap();
    assert_eq!(Some(&now), before.as_ref());
    assert_eq!(role(&now, "backgrounds", "primary"), "16181d");
    assert_eq!(role(&now, "text", "normal"), "8592ad");
    assert_eq!(now.accent, 0x46aec5);
}
#[test]
fn a_palette_needs_a_background_of_the_themes() {
    let (palette, found) = mapped(
        &[("--text-brand", 0x2780e6ff), ("--text-default", 0xddddddff)],
        false,
    );
    assert_eq!((palette, found.accent), (None, Some(0x2780e6)));
    // A ramp of greys on its own is no theme.
    assert_eq!(mapped(&[("--neutral-83", 0x0a0607ff)], false).0, None);
}
#[test]
fn translucent_backgrounds_are_flattened_and_lines_keep_their_opacity() {
    let (palette, _) = mapped(
        &[
            ("--background-base-lowest", 0x000000ff),
            ("--background-base-low", 0xffffff80),
            ("--text-default", 0xeeeeeeff),
            ("--border-subtle", 0xffffff14),
        ],
        false,
    );
    let palette = palette.unwrap();
    assert_eq!(role(&palette, "backgrounds", "primary"), "808080");
    assert_eq!(role(&palette, "borders", "subtle"), "ffffff14");
}
#[test]
fn a_picture_theme_is_painted_with_its_shading() {
    let shaded = [
        ("--text-default", 0xddddddff),
        ("--background-shading", 0x66),
    ];
    assert_eq!(mapped(&shaded, false).0, None);
    for (colours, want) in [
        (&shaded[..], Backgrounds::Shaded),
        (&shaded[..1], Backgrounds::Unshaded),
    ] {
        let (palette, found) = mapped(colours, true);
        let palette = palette.unwrap();
        assert_eq!(role(&palette, "backgrounds", "primary"), "000000");
        assert_eq!(found.palette.unwrap().backgrounds, want);
    }
}

const NOCTURNE: &str = "/**
 * @name nocturne
 * @author ada
 * @version 1.2.0
 * @source https://github.com/ada/nocturne
 */
@import url('https://ada.github.io/nocturne/build.css');
:root { --colors: on; --bg-4: hsl(220, 15%, 10%); --text-3: hsl(220, 20%, 60%); }
body { --font: 'figtree'; }";
const BUILD: &str = "@import \"parts/colours.css\" screen;
@import url('https://fonts.googleapis.com/css2?family=Figtree:wght@400;700&display=swap');
:root { container-name: root; }
@container root style(--colors: on) {
  body, .theme-dark:not(.custom-user-profile-theme) {
    --background-base-low: var(--bg-4);
    --text-default: var(--text-3);
  }
}
@font-face { font-family: X; src: url(https://ada.github.io/x.woff2); }";
type Kept = (&'static str, String, &'static str);
fn kept(address: &'static str, text: &str) -> Kept {
    (address, text.to_owned(), address)
}
async fn converted(text: &str, base: Option<&str>, sheets: Vec<Kept>) -> Conversion {
    let base = base.map(|base| base.parse().unwrap());
    let shelf = Shelf::Kept(sheets);
    let theme = convert(&shelf, text.to_owned(), base, Extra::default());
    theme.await.unwrap()
}
#[tokio::test]
async fn a_theme_is_read_with_its_imports() {
    let address = "https://raw.githubusercontent.com/ada/nocturne/main/n.theme.css";
    let sheets = vec![
        kept("https://ada.github.io/nocturne/build.css", BUILD),
        kept(
            "https://ada.github.io/nocturne/parts/colours.css",
            ":root { --accent-2: #46aec5; --brand-500: var(--accent-2); }",
        ),
    ];
    let theme = converted(NOCTURNE, Some(address), sheets).await;
    let source = "https://github.com/ada/nocturne";
    assert_eq!(
        theme.meta,
        Meta {
            name: Some("nocturne".into()),
            author: Some("ada".into()),
            version: Some("1.2.0".into()),
            source: Some(source.into()),
        }
    );
    let palette = theme.palette.unwrap();
    assert_eq!(role(&palette, "backgrounds", "primary"), "16181d");
    assert_eq!(role(&palette, "text", "normal"), "8592ad");
    assert_eq!(palette.name, "nocturne");
    assert_eq!(palette.write()["source"], source);
    assert_eq!(theme.accent, Some(0x46aec5));
    assert_eq!(theme.skipped_font.as_deref(), Some("figtree"));
    assert_eq!((theme.skipped, theme.filled), (0, true));
    assert_eq!(theme.backgrounds, Backgrounds::Colours);
}
#[tokio::test]
async fn sheets_that_are_minified_or_broken_keep_what_follows() {
    let build =
        "@import\"https://fonts.googleapis.com/css2?family=Inter:wght@400;500&family=Figtree\";
      [class*=sidebar_\"] { background: blue; }
      .notice::before { content: \"literal @import 'x.css'; /* text */\"; }
      /* unterminated comment";
    let theme = converted(
        "@import\"build.css\"; :root{--accent:#40aaff}",
        Some("https://example.com/theme.css"),
        vec![kept("https://example.com/build.css", build)],
    )
    .await;
    assert_eq!(theme.accent, Some(0x40aaff));
    assert_eq!(theme.skipped_font.as_deref(), Some("Inter"));
    assert_eq!(theme.skipped, 0);
    let palette = theme.palette.unwrap();
    assert_eq!(role(&palette, "backgrounds", "dark"), "0000ff");
}
#[tokio::test]
async fn imports_stop_at_a_circle_a_depth_a_size_and_plain_http() {
    let count = async |css: &str, sheets| converted(css, None, sheets).await.skipped;
    let import = |to: &str| format!("@import \"{to}\";:root{{--accent:red}}");
    let circle = || {
        vec![
            kept("https://a.example/1.css", &import("2.css")),
            kept("https://a.example/2.css", &import("1.css")),
        ]
    };
    assert_eq!(count(&import("https://a.example/1.css"), circle()).await, 1);
    assert_eq!(count(&import("http://a.example/1.css"), circle()).await, 1);
    assert_eq!(
        count("/* @import \"https://a.example/1.css\"; */", circle()).await,
        0
    );
    let names = [
        "https://a.example/a.css",
        "https://a.example/b.css",
        "https://a.example/c.css",
        "https://a.example/d.css",
        "https://a.example/e.css",
    ];
    let mut chain: Vec<_> = names
        .windows(2)
        .map(|pair| kept(pair[0], &import(pair[1])))
        .collect();
    chain.push(kept(names[4], ""));
    assert_eq!(count(&import(names[1]), chain.clone()).await, 0);
    assert_eq!(count(&import(names[0]), chain).await, 1);
    let huge = vec![kept(names[0], &"y".repeat(LIMIT))];
    assert_eq!(count(&import(names[0]), huge).await, 1);
}
#[tokio::test]
async fn a_picture_theme_names_its_wallpaper_without_fetching_it() {
    let css = ":root {
        --main-color: #2780e6;
        --background-image: url(https://clearvision.github.io/images/sapphire.jpg);
        --background-shading: rgba(0, 0, 0, 0.4);
      }
      .theme-dark { --text-brand: hsl(from var(--main-color) h s l); }";
    let theme = converted(css, None, Vec::new()).await;
    let wallpaper = |url: &str, host: &str, shade| {
        Some(Wallpaper {
            url: url.into(),
            host: Some(host.into()),
            shade,
        })
    };
    let address = "https://clearvision.github.io/images/sapphire.jpg";
    assert_eq!(
        theme.wallpaper,
        wallpaper(address, "clearvision.github.io", Some(40))
    );
    assert_eq!(theme.backgrounds, Backgrounds::Shaded);
    assert_eq!(theme.accent, Some(0x2780e6));

    // The one that wins, not the last or the first in the text.
    let css = format!(
        "{css} :root {{ --background-image: url(\"https://example.com/override.png\") }}
        .preview {{ --background-image: url(\"https://example.com/other.png\") }}
        body {{ --icon-background: url(https://example.com/file.svg) }}"
    );
    let theme = converted(&css, None, Vec::new()).await;
    let address = "https://example.com/override.png";
    assert_eq!(theme.wallpaper, wallpaper(address, "example.com", Some(40)));

    // Against the address the sheet came from in the end, on a layer that
    // is only there with a content.
    let text = "#app-mount::before { content: ''; background: url(\"./images/night.jpg\") }
      #app-mount::after { background: url(\"./images/day.jpg\") }";
    let moved = (
        "https://a.example/redirect.css",
        text.to_owned(),
        "https://cdn.example/themes/base.css",
    );
    let theme = converted(
        "@import \"https://a.example/redirect.css\";",
        None,
        vec![moved],
    )
    .await;
    let address = "https://cdn.example/themes/images/night.jpg";
    assert_eq!(theme.wallpaper, wallpaper(address, "cdn.example", None));
}
#[tokio::test]
async fn another_of_discords_themes_is_read_when_the_dark_one_is_left_alone() {
    let css = ".theme-light{--background-base-low:#f5e8d0}#stellarr-chat{background:#000}";
    let light = converted(css, None, Vec::new()).await.palette.unwrap();
    assert_eq!(role(&light, "backgrounds", "primary"), "f5e8d0");
    let css = format!("{css}.theme-dark{{--background-base-low:#101010}}");
    let dark = converted(&css, None, Vec::new()).await.palette.unwrap();
    assert_eq!(role(&dark, "backgrounds", "primary"), "101010");
}
#[tokio::test]
async fn a_file_without_a_header_goes_by_its_own_name() {
    let dir = std::env::temp_dir().join(format!("stellarr-theme-{}", crate::new_message_id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("Quiet Night.theme.css");
    std::fs::write(&path, ":root{--accent:#40aaff}").unwrap();
    let found = from_file(&path).await;
    std::fs::write(&path, " ".repeat(LIMIT + 1)).unwrap();
    let huge = from_file(&path).await;
    let missing = from_file(&dir).await;
    std::fs::remove_dir_all(&dir).unwrap();
    let Ok(Found::Theme(theme, None)) = found else {
        panic!("{found:?}");
    };
    assert_eq!(theme.meta.name.as_deref(), Some("Quiet Night"));
    assert_eq!(theme.accent, Some(0x40aaff));
    assert_eq!(huge, Err(Refusal::TooLarge));
    assert_eq!(missing, Err(Refusal::Failed));
}

#[test]
fn an_address_is_told_from_a_repository_a_store_page_and_a_search() {
    let repository = |name: &str, branch: &str, directory: &str| {
        Ok(Source::Repository(Repository {
            name: name.into(),
            branch: branch.into(),
            directory: directory.into(),
        }))
    };
    let raw = "https://raw.githubusercontent.com/ada/nocturne/main/themes/n.theme.css";
    let sheet = || Ok(Source::Sheet(raw.parse().unwrap()));
    for (text, want) in [
        (
            "https://github.com/ada/nocturne/blob/main/themes/n.theme.css",
            sheet(),
        ),
        (
            "raw.githubusercontent.com/ada/nocturne/main/themes/n.theme.css",
            sheet(),
        ),
        (
            "https://betterdiscord.app/Download?id=174",
            Ok(Source::Store("174".into())),
        ),
        (
            "betterdiscord.app/themes/Frosted%20Glass",
            Ok(Source::Store("Frosted Glass".into())),
        ),
        (
            "betterdiscord.app/themes",
            Ok(Source::Search(String::new())),
        ),
        ("ada/nocturne", repository("ada/nocturne", "HEAD", "")),
        (
            "https://github.com/ada/nocturne/tree/dev/themes",
            repository("ada/nocturne", "dev", "themes"),
        ),
        ("frosted glass", Ok(Source::Search("frosted glass".into()))),
        ("http://ada.github.io/n.css", Err(Refusal::NotHttps)),
        ("file:///etc/passwd", Err(Refusal::NotHttps)),
        (
            "https://ada:secret@example.com/n.css",
            Err(Refusal::Invalid),
        ),
        ("github.com/ada", Err(Refusal::Invalid)),
        ("  ", Err(Refusal::Invalid)),
    ] {
        assert_eq!(sources::read(text), want, "{text}");
    }
}
#[test]
fn a_sheet_gone_from_its_host_is_looked_for_in_the_themes_own_release() {
    let url = |text: &str| Url::parse(text).unwrap();
    assert_eq!(
        canonical(&url("https://cdn.rawgit.com/ada/theme/main/base.css")).as_str(),
        "https://raw.githubusercontent.com/ada/theme/main/base.css"
    );
    let commit = "a".repeat(40);
    let release =
        format!("https://raw.githubusercontent.com/Ada/Theme/{commit}/release/main.theme.css");
    let found = |from: &str, release: &str| released(&url(from), &url(release));
    assert_eq!(
        found("https://ada.github.io/theme/dist/main.css", &release),
        Some(url(&format!(
            "https://raw.githubusercontent.com/Ada/Theme/{commit}/dist/main.css"
        )))
    );
    for other in [
        "https://ada.github.io/AnotherTheme/main.css",
        "https://bo.github.io/theme/main.css",
    ] {
        assert_eq!(found(other, &release), None);
    }
    let latest = release.replace(&commit, "HEAD");
    assert_eq!(
        found("https://ada.github.io/theme/dist/main.css", &latest),
        None
    );
}

#[test]
fn only_addresses_out_on_the_internet_are_asked() {
    for address in [
        "0.0.0.0",
        "10.1.2.3",
        "100.100.0.1",
        "127.0.0.1",
        "169.254.169.254",
        "172.31.255.255",
        "192.168.1.1",
        "224.0.0.1",
        "255.255.255.255",
        "::",
        "::1",
        "::ffff:127.0.0.1",
        "::ffff:0:10.0.0.1",
        "64:ff9b::10.0.0.1",
        "64:ff9b:1::1",
        "2002:7f00:1::",
        "2001::1",
        "fd00::1",
        "fe80::1",
        "ff02::1",
    ] {
        assert!(!is_public(address.parse().unwrap()), "{address}");
    }
    for address in [
        "1.1.1.1",
        "100.63.255.255",
        "172.32.0.1",
        "185.199.108.133",
        "::ffff:1.1.1.1",
        "64:ff9b::1.1.1.1",
        "2606:50c0:8000::154",
    ] {
        assert!(is_public(address.parse().unwrap()), "{address}");
    }
    // A name with both keeps only the ones outside.
    let found = ["10.0.0.1:0", "1.1.1.1:0", "[::1]:0"].map(|a| a.parse().unwrap());
    assert_eq!(public(found.into_iter()), ["1.1.1.1:0".parse().unwrap()]);
}
#[test]
fn every_address_on_the_way_is_judged() {
    let from = Url::parse("https://example.com/themes/a.css").unwrap();
    let to = |place: &str, kind: Kind| kind.allows(&from.join(place).unwrap());
    assert!(to("/b.css", Kind::Css));
    assert!(to("https://1.1.1.1/b.css", Kind::Picture));
    for place in [
        "http://example.com/a.css",
        "https://127.0.0.1/a.css",
        "https://2130706433/a.css",
        "https://0x7f.1/a.css",
        "https://10.0.0.1/a.css",
        "https://[::1]/a.css",
        "https://[::ffff:192.168.0.1]/a.css",
        "https://example.com:8443/a.css",
        "https://ada:secret@example.com/a.css",
        "file:///etc/passwd",
    ] {
        assert!(
            !to(place, Kind::Css) && !to(place, Kind::Picture),
            "{place}"
        );
    }
    let catalog = "https://api.github.com/repos/ada/theme/git/trees/HEAD?recursive=1";
    assert!(to(catalog, Kind::Catalog));
    assert!(!to("https://api.github.com/user", Kind::Catalog));
    assert!(!to("https://example.com/v3/store/themes", Kind::Catalog));
}
#[tokio::test]
async fn a_name_for_this_machine_leads_nowhere() {
    for address in [
        "https://localhost/a.theme.css",
        "https://127.0.0.1/a.theme.css",
    ] {
        assert_eq!(from_address(address).await, Err(Refusal::Failed));
        assert_eq!(picture(address).await, Err(Refusal::Failed));
    }
    let refused = picture("http://example.com/a.png").await;
    assert_eq!(refused, Err(Refusal::NotHttps));
}
#[tokio::test]
async fn an_embedded_picture_needs_no_address() {
    // Long enough to be a wallpaper and not a texture.
    let data = "A".repeat(1400);
    let address = format!("data:image/png;base64,{data}");
    let css = format!(
        ":root{{--background-image:url({address});--small:url(data:image/png;base64,AAAA)}}"
    );
    let wallpaper = converted(&css, None, Vec::new()).await.wallpaper.unwrap();
    assert_eq!((&wallpaper.url, wallpaper.host), (&address, None));
    assert_eq!(picture(&address).await.unwrap().len(), 1050);
}
