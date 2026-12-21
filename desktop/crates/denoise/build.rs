//! Compiles SpeexDSP's preprocessor from `upstream/`, which
//! `tools/bake-denoise.mjs` copies from the commit the web's recipe pins
//! (`artifacts/recipes/speex`), with the recipe's configuration.
//!
//! The web runs it as WebAssembly, whose float arithmetic is plain IEEE
//! single and double precision: nothing fused, nothing reordered. This build
//! is held to the same. Fast math stays off, a multiply and an add are never
//! contracted into one rounding, and the code is optimised at -O2 as the
//! recipe builds it in every profile. The oracle test checks the output
//! against the web's record.
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=upstream");
    println!("cargo:rerun-if-changed=c");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc");

    let speex = Path::new("upstream/speexdsp");
    let mut build = base(msvc);
    build
        .define("FLOATING_POINT", None)
        .define("USE_SMALLFT", None)
        .define("EXPORT", Some(""))
        .define("OS_SUPPORT_CUSTOM", None)
        .include(speex.join("recipe/include"))
        .include(speex.join("include"));
    // The recipe's scratch arrays are C99 variable-length arrays, which MSVC
    // lacks. Only the fixed-point build uses them, so leaving them out there
    // changes nothing this build runs.
    if !msvc {
        build.define("VAR_ARRAYS", None);
    }
    for file in ["preprocess", "filterbank", "fftwrap", "smallft"] {
        build.file(speex.join(format!("libspeexdsp/{file}.c")));
    }
    build
        .file(speex.join("recipe/no_echo.c"))
        .compile("speexdsp");
}

fn base(msvc: bool) -> cc::Build {
    let mut build = cc::Build::new();
    // Upstream's code, built as upstream ships it: its warnings are not ours.
    build.opt_level(2).warnings(false);
    if msvc {
        let shim = Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("c/msvc.h");
        build
            .flag("/fp:precise")
            .flag(format!("/FI{}", shim.display()));
    } else {
        build.flag("-ffp-contract=off").flag("-fno-fast-math");
    }
    build
}
