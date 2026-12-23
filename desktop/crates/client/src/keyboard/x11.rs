//! X11 has no question about one key: its server gives the state of the
//! whole keyboard. [`chosen`] takes that and gives back the keys that were
//! asked for; the rest is dropped there, before anything else sees it.
use super::{Held, Leave};
use x11rb::{
    connection::{Connection, RequestConnection},
    protocol::xproto::{ConnectionExt, KeyButMask, Window},
    rust_connection::RustConnection,
};

/// A Wayland desktop answers X11's question too, for the X11 programs that
/// run in it, but only while one of those has the keyboard. So what counts
/// is the session the window is in.
pub fn leave(wayland: bool) -> Leave {
    let set = |name| std::env::var_os(name).is_some_and(|v| !v.is_empty());
    let session = std::env::var_os("XDG_SESSION_TYPE");
    if wayland || set("WAYLAND_DISPLAY") || session.is_some_and(|kind| kind == "wayland") {
        return Leave::No;
    }
    match Keyboard::open() {
        Some(keyboard) if !keyboard.nested() => Leave::Free,
        _ => Leave::No,
    }
}

/// How many more than Linux's the X server's numbers for the keys are.
const FIRST: u32 = 8;

/// Which of `keys` are down in the state of the whole keyboard, a bit for
/// each key it may have.
fn chosen(whole: [u8; 32], keys: &[Option<u32>]) -> Vec<bool> {
    let down = |key: &Option<u32>| {
        let place = key.and_then(|key| usize::try_from(key + FIRST).ok());
        let byte = place.and_then(|place| Some((whole.get(place / 8)?, place % 8)));
        byte.is_some_and(|(byte, bit)| byte & (1 << bit) != 0)
    };
    keys.iter().map(down).collect()
}

pub struct Keyboard {
    server: RustConnection,
    root: Window,
}
impl Keyboard {
    pub fn open() -> Option<Self> {
        let (server, screen) = x11rb::connect(None).ok()?;
        let root = server.setup().roots.get(screen)?.root;
        Some(Self { server, root })
    }
    /// The server is one inside a Wayland desktop, which newer ones say.
    fn nested(&self) -> bool {
        let known = self.server.extension_information("XWAYLAND");
        known.is_ok_and(|extension| extension.is_some())
    }
    pub fn down(&mut self, keys: &[Option<u32>]) -> Option<Vec<bool>> {
        let answer = self.server.query_keymap().ok()?.reply().ok()?;
        Some(chosen(answer.keys, keys))
    }
    pub fn held(&mut self) -> Option<Held> {
        let answer = self.server.query_pointer(self.root).ok()?.reply().ok()?;
        let held = |mask: KeyButMask| answer.mask.contains(mask);
        Some(Held {
            ctrl: held(KeyButMask::CONTROL),
            alt: held(KeyButMask::MOD1),
            shift: held(KeyButMask::SHIFT),
            meta: held(KeyButMask::MOD4),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use x11rb::protocol::{xproto, xtest::ConnectionExt as _};

    #[test]
    fn only_the_chosen_keys_come_out_of_the_whole_keyboard() {
        // Somebody holds V and types a password beside it.
        let (v, f8) = (47, 66);
        let mut whole = [0u8; 32];
        for key in [v, 30, 31, 32, 57] {
            let place = key + FIRST as usize;
            whole[place / 8] |= 1 << (place % 8);
        }
        assert_eq!(chosen(whole, &[Some(v as u32)]), [true]);
        assert_eq!(chosen(whole, &[Some(f8)]), [false]);
        // As many answers as questions, whatever else is down.
        assert_eq!(chosen([0xff; 32], &[]), Vec::<bool>::new());
        assert_eq!(chosen([0xff; 32], &[None, Some(f8)]), [false, true]);
        // A number past the end of the keyboard is no key.
        assert_eq!(chosen([0xff; 32], &[Some(247), Some(248)]), [true, false]);
        // Each key has a bit of its own.
        for key in 0..248usize {
            let place = key + FIRST as usize;
            let mut whole = [0u8; 32];
            whole[place / 8] = 1 << (place % 8);
            let all: Vec<_> = (0..248).map(Some).collect();
            let down = chosen(whole, &all);
            assert!(down.iter().enumerate().all(|(i, down)| *down == (i == key)));
        }
    }

    /// Runs the ignored test on an X server made for it, so never on the
    /// keyboard of the person running the tests.
    #[test]
    fn a_key_pressed_in_another_window_is_seen() {
        let ran = std::process::Command::new("xvfb-run")
            .arg("--auto-servernum")
            .arg(std::env::current_exe().unwrap())
            .args(["keyboard::system::tests::keys_are_pressed", "--ignored"])
            .arg("--nocapture")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("XDG_SESSION_TYPE")
            .output();
        match ran {
            Ok(out) => {
                let said = String::from_utf8_lossy(&out.stdout);
                assert!(out.status.success(), "{said}");
                assert!(said.contains("1 passed"), "{said}");
            }
            Err(e) if std::env::var_os("CI").is_none() => eprintln!("skipped: {e}"),
            Err(e) => panic!("xvfb-run: {e}"),
        }
    }
    #[test]
    #[ignore = "needs an X server of its own, see above"]
    fn keys_are_pressed() {
        const F8: u32 = 66;
        const SHIFT: u32 = 42;
        // First, as a server without programs left starts anew.
        let mut keyboard = Keyboard::open().unwrap();
        assert_eq!(leave(false), Leave::Free);
        assert_eq!(leave(true), Leave::No);
        let press = |key: u32, down| {
            let kind = if down {
                xproto::KEY_PRESS_EVENT
            } else {
                xproto::KEY_RELEASE_EVENT
            };
            let hand = Keyboard::open().unwrap();
            let sent =
                hand.server
                    .xtest_fake_input(kind, (key + FIRST) as u8, 0, hand.root, 0, 0, 0);
            sent.unwrap().check().unwrap();
            // The server passes it on by itself.
            std::thread::sleep(Duration::from_millis(50));
        };
        let asked = [Some(F8), None, Some(F8 + 1)];
        assert_eq!(keyboard.down(&asked).unwrap(), [false; 3]);
        press(F8, true);
        assert_eq!(keyboard.down(&asked).unwrap(), [true, false, false]);
        assert_eq!(keyboard.held().unwrap(), Held::default());
        press(SHIFT, true);
        let shift = Held {
            shift: true,
            ..Held::default()
        };
        assert_eq!(keyboard.held().unwrap(), shift);
        press(SHIFT, false);
        press(F8, false);
        assert_eq!(keyboard.down(&asked).unwrap(), [false; 3]);
        assert_eq!(keyboard.held().unwrap(), Held::default());
    }
}
