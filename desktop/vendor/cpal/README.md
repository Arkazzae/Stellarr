# cpal 0.16.0 for macOS

The sound library [cpal](https://github.com/RustAudio/cpal) as crates.io has it in version 0.16.0 (commit `36b9fed079e3d3066acaa58b1ae935caf5c2bfb1`), under the Apache License 2.0 in [LICENSE](LICENSE). Only the macOS app builds it, through `[patch.crates-io]` in [`desktop/Cargo.toml`](../../Cargo.toml). Linux and Windows take cpal 0.15 from crates.io.

What macOS never compiles is left out: the other systems' folders in `src/host/`, their dependencies, the build script and the examples. To see how the rest differs from the published crate:

```sh
curl -sSfL https://static.crates.io/crates/cpal/cpal-0.16.0.crate | tar xz -C /tmp
diff -r /tmp/cpal-0.16.0/src desktop/vendor/cpal/src
```
