//! Compiles SpeexDSP's preprocessor and RNNoise from `upstream/`, which
//! `tools/bake-denoise.mjs` copies from the commits and the model the web's
//! recipes pin (`artifacts/recipes/speex` and `rnnoise`), with the recipes'
//! configuration.
//!
//! The web runs both as WebAssembly, whose float arithmetic is plain IEEE
//! single and double precision: nothing fused, nothing reordered. This build
//! is held to the same. Fast math stays off, a multiply and an add are never
//! contracted into one rounding, the code is optimised at -O2 as the recipes
//! build it in every profile, and RNNoise runs vec.h's generic kernels (see
//! `c/rnnoise_generic.h`). The oracle tests check the output against the
//! web's records.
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
