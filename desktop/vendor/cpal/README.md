# cpal 0.16.0 for macOS

The sound library [cpal](https://github.com/RustAudio/cpal) as crates.io has it in version 0.16.0 (commit `36b9fed079e3d3066acaa58b1ae935caf5c2bfb1`), under the Apache License 2.0 in [LICENSE](LICENSE). Only the macOS app builds it, through `[patch.crates-io]` in [`desktop/Cargo.toml`](../../Cargo.toml). Linux and Windows take cpal 0.15 from crates.io.

What macOS never compiles is left out: the other systems' folders in `src/host/`, their dependencies, the build script and the examples. To see how the rest differs from the published crate:

```sh
curl -sSfL https://static.crates.io/crates/cpal/cpal-0.16.0.crate | tar xz -C /tmp
diff -r /tmp/cpal-0.16.0/src desktop/vendor/cpal/src
```

## Changes

All of them are in `src/host/coreaudio/macos/`:

- Every size that Core Audio writes to is `mut`. As it was, the compiler could take the number of devices for the 0 it began with, and listing them crashed the app. From [#1052](https://github.com/RustAudio/cpal/pull/1052), and here also in `default_input_device` and `default_output_device`.
- The ranges of sample rates are read into aligned memory, the buffer list without assuming alignment, and a sample rate is set from one number instead of a list read past its end. A device whose range spans the asked rate now takes it. From [#1055](https://github.com/RustAudio/cpal/pull/1055).
- The lists of devices and of sample rates end where Core Audio stopped writing, in case one got shorter since it was asked for its length. Not in cpal.

`coreaudio-rs` 0.13 has the same fault in `get_device_name`, which reads no size afterwards.

## When it can go

cpal 0.17 has the first two, but calls `AudioHardwareCreateProcessTap`, which macOS has since 14.2, and the app runs from 13. Once the app asks for 14.2, or cpal does without that function on an older macOS, take a cpal from crates.io: delete this folder, the `[patch.crates-io]` section, the line in `.github/codeql/rust.yml` and the note in `packaging/ACCESSKIT.txt`.
