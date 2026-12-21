//! Compiles SpeexDSP's preprocessor, RNNoise and GTCRN from `upstream/`,
//! which `tools/bake-denoise.mjs` copies from the commits and the models the
//! web's recipes pin (`artifacts/recipes/speex`, `rnnoise` and `gtcrn`), with
//! the recipes' configuration. GTCRN's network is C that the recipe's
//! generator wrote from the model, which the tool runs and commits.
//!
//! The web runs them as WebAssembly, whose float arithmetic is plain IEEE
//! single and double precision: nothing fused, nothing reordered. This build
//! is held to the same. Fast math stays off, a multiply and an add are never
//! contracted into one rounding, the code is optimised at -O2 in every
//! profile, and RNNoise runs vec.h's generic kernels (see
//! `c/rnnoise_generic.h`). The oracle tests check the output against the
//! web's records.
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=upstream");
    println!("cargo:rerun-if-changed=c");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc");
    let aarch64 = std::env::var("CARGO_CFG_TARGET_ARCH").is_ok_and(|arch| arch == "aarch64");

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

    let rnnoise = Path::new("upstream/rnnoise");
    let mut build = base(msvc);
    build
        .define("DISABLE_DEBUG_FLOAT", None)
        .define("USE_WEIGHTS_FILE", None)
        .include(rnnoise.join("model"))
        .include(rnnoise.join("include"))
        .include(rnnoise.join("src"));
    if !msvc {
        // vec.h and nnet.h warn that the generic kernels are slow and that
        // an x86-64 build without AVX2 has only SSE2 ones: both by design.
        build
            .flag_if_supported("-Wno-cpp")
            .flag_if_supported("-Wno-#warnings");
    }
    for file in [
        "denoise",
        "rnn",
        "pitch",
        "kiss_fft",
        "celt_lpc",
        "parse_lpcnet_weights",
        "rnnoise_tables",
    ] {
        build.file(rnnoise.join(format!("src/{file}.c")));
    }
    build
        .file(rnnoise.join("model/rnnoise_data.c"))
        .file("c/rnnoise_nnet.c")
        .file("c/rnnoise_layers.c")
        .compile("rnnoise");

    // GTCRN as gtcrn-wasm's build-wasm.sh compiles it. The front end, the
    // glue that chains the network's three parts and the GRU the glue runs
    // by hand come first. The glue's `entry` is the whole network, which the
    // front end calls; it gets a name of its own here, out of the way of
    // anything else the program links.
    let gtcrn = Path::new("upstream/gtcrn");
    let pffft = Path::new("upstream/pffft");
    let mut build = base(msvc);
    build
        .define("entry", "gtcrn_entry")
        // pffft.h declares its functions dllimport on Windows unless told
        // they are linked statically, as they are here.
        .define("PFFFT_STATIC_DEFINE", None)
        .include("c/emscripten")
        .include(pffft.join("include/pffft"));
    if msvc {
        // M_PI, which the front end uses, is behind this in MSVC's math.h.
        build.define("_USE_MATH_DEFINES", None);
    }
    build
        .file(gtcrn.join("gtcrn_dsp.c"))
        .file(gtcrn.join("gtcrn_gru.c"))
        .file(gtcrn.join("model/gtcrn_glue.c"))
        .file(gtcrn.join("model/gtcrn_gru_weights.c"))
        .compile("gtcrn");
    // Each part on its own, its `entry` renamed to the one the glue calls.
    for part in 0..3 {
        base(msvc)
            .define("entry", format!("entry_p{part}").as_str())
            .file(gtcrn.join(format!("model/gtcrn_part{part}.c")))
            .compile(&format!("gtcrn_part{part}"));
    }
    // The web's build has pffft's four-wide kernels: Emscripten's SSE, which
    // x86-64 has too. On ARM they come as NEON only when asked for; the
    // scalar ones pffft falls back to otherwise add in another order.
    let mut build = base(msvc);
    build
        .define("PFFFT_STATIC_DEFINE", None)
        .include(pffft.join("include/pffft"));
    if aarch64 {
        build.define("PFFFT_ENABLE_NEON", None);
    }
    build
        .file(pffft.join("src/pffft.c"))
        .file(pffft.join("src/pffft_common.c"))
        // pffft names the kernels it picked in a #pragma message on every
        // build, which no GCC flag silences. A failure still fails the
        // build, with the command that failed.
        .cargo_warnings(false)
        .compile("pffft");
}

fn base(msvc: bool) -> cc::Build {
    let mut build = cc::Build::new();
    // Upstream's code, built as upstream ships it: its warnings are not ours.
    build.opt_level(2).warnings(false);
    if msvc {
        // C11 for `restrict`, which MSVC's older C dialect lacks.
        let shim = Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("c/msvc.h");
        build
            .flag("/std:c11")
            .flag("/fp:precise")
            .flag(format!("/FI{}", shim.display()));
    } else {
        build.flag("-ffp-contract=off").flag("-fno-fast-math");
    }
    build
}
