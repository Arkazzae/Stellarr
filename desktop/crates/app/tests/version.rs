//! The built program answers `--version` on its own, before any window,
//! log or running copy is touched.
use std::process::Command;

#[test]
fn version_prints_the_release_and_exits() {
    for flag in ["--version", "-V"] {
        let output = Command::new(env!("CARGO_BIN_EXE_stellarr-desktop"))
            .arg(flag)
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("DISPLAY")
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!("stellarr-desktop {}\n", env!("CARGO_PKG_VERSION"))
        );
    }
}

#[test]
fn an_unknown_argument_shows_the_usage() {
    let output = Command::new(env!("CARGO_BIN_EXE_stellarr-desktop"))
        .arg("--nope")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--version"));
}
