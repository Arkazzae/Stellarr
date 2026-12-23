//! The stand-in helper of `stellarr_engine::fake` as a process, started as
//! the real helper is. Switches pick other behaviour for tests of stopping
//! it: with `fake-silent` it opens the stream, says nothing, and leaves a
//! mark in the profile if it still runs two seconds later; with
//! `fake-stubborn` it says hello and then ignores everything, `Close`
//! included; with `fake-crash` it crashes after `Open`; with `fake-refused` it
//! ends before its hello, as the helper does where it must have a sandbox and
//! the system gives none.

use std::io::{BufReader, BufWriter};
use stellarr_engine::Sandbox;
use stellarr_engine::fake::{self, Mode};
use stellarr_engine::frames::Frames;
use stellarr_engine::wire::{self, FromHelper, ToHelper};

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let link = stellarr_engine::link::connect(&args)?;
    let path = args
        .iter()
        .find_map(|a| a.strip_prefix("--stellarr-frames="))
        .expect("--stellarr-frames");
    let frames = Frames::open(path.as_ref())?;
    let switch = |name: &str| {
        args.iter()
            .any(|a| a.strip_prefix("--stellarr-switch=") == Some(name))
    };
    if switch("fake-refused") {
        std::process::exit(stellarr_engine::exit::NO_SANDBOX);
    }
    if switch("fake-silent") {
        // Connected but mute: the app has to give up and stop this process.
        std::thread::sleep(std::time::Duration::from_secs(2));
        if let Some(profile) = args
            .iter()
            .find_map(|a| a.strip_prefix("--stellarr-profile="))
        {
            std::fs::create_dir_all(profile)?;
            std::fs::write(std::path::Path::new(profile).join("silent-alive"), "")?;
        }
        return Ok(());
    }
    if switch("fake-stubborn") {
        let mut out = BufWriter::new(link.writer);
        wire::send(
            &mut out,
            &FromHelper::Hello {
                protocol: wire::PROTOCOL,
                engine: "fake".into(),
                sandbox: false,
            },
        )?;
        let mut reader = BufReader::new(link.reader);
        while wire::receive::<ToHelper>(&mut reader)?.is_some() {}
        return Ok(());
    }
    let mode = if switch("fake-crash") {
        Mode::Crash
    } else {
        Mode::Normal
    };
    fake::run(link, frames, mode, Sandbox::Off)
}
