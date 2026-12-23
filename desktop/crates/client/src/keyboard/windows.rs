//! Windows says of one key at a time whether it is down. While a program
//! with more rights than ours has the keyboard it says of every key that it
//! is up, and so it does behind the lock screen.
use super::{Held, Leave};
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::{
        GetAsyncKeyState, GetKeyboardLayout, MAPVK_VSC_TO_VK_EX, MapVirtualKeyExW, VK_CANCEL,
        VK_CONTROL, VK_DECIMAL, VK_LCONTROL, VK_LMENU, VK_LWIN, VK_MENU, VK_NUMPAD0, VK_PAUSE,
        VK_RCONTROL, VK_RMENU, VK_RWIN, VK_SHIFT,
    },
    WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
};

pub fn leave(_: bool) -> Leave {
    Leave::Free
}

fn is_down(key: u16) -> bool {
    // SAFETY: takes a number and gives one.
    let state = unsafe { GetAsyncKeyState(i32::from(key)) };
    // The top bit is whether it is down; the lowest, whether it was pressed
    // since anybody asked, belongs to whoever asked first.
    state < 0
}

/// The keys that a scancode may be to the program in front, whose layout
/// says which: Windows answers by a key's name, not by its place.
fn names(scan: u32) -> [u16; 2] {
    /// The digits' places on the numeric keypad, from 0 to 9.
    const DIGITS: [u32; 10] = [0x52, 0x4f, 0x50, 0x51, 0x4b, 0x4c, 0x4d, 0x47, 0x48, 0x49];
    if let Some(digit) = DIGITS.iter().position(|place| *place == scan) {
        // By their place they are the arrows and the like.
        return [VK_NUMPAD0 + digit as u16, 0];
    }
    match scan {
        0x53 => [VK_DECIMAL, 0],
        // Another key once Ctrl is held.
        0x45 => [VK_PAUSE, VK_CANCEL],
        _ => {
            // SAFETY: numbers and a handle Windows gave, which may be of a
            // window gone since: the answer is the default layout then.
            let name = unsafe {
                let thread = GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut());
                MapVirtualKeyExW(scan, MAPVK_VSC_TO_VK_EX, GetKeyboardLayout(thread))
            };
            [name as u16, 0]
        }
    }
}

pub struct Keyboard;
impl Keyboard {
    pub fn open() -> Option<Self> {
        Some(Self)
    }
    pub fn down(&mut self, keys: &[Option<u32>]) -> Option<Vec<bool>> {
        let down = |scan| names(scan).into_iter().any(|key| key != 0 && is_down(key));
        Some(keys.iter().map(|key| key.is_some_and(down)).collect())
    }
    pub fn held(&mut self) -> Option<Held> {
        // AltGr is the right Alt with a left Ctrl nobody pressed; it writes
        // letters, and winit takes it for neither.
        let written = is_down(VK_RMENU) && is_down(VK_LCONTROL);
        let either = |any, other| is_down(if written { other } else { any });
        Some(Held {
            ctrl: either(VK_CONTROL, VK_RCONTROL),
            alt: either(VK_MENU, VK_LMENU),
            shift: is_down(VK_SHIFT),
            meta: is_down(VK_LWIN) || is_down(VK_RWIN),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, SendInput,
    };

    /// Presses or lets go of a key, as a keyboard does. False where nobody
    /// is signed in at a screen, so that there is no keyboard either.
    fn press(scan: u16, down: bool) -> bool {
        let up = if down { 0 } else { KEYEVENTF_KEYUP };
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: 0,
                    wScan: scan,
                    dwFlags: KEYEVENTF_SCANCODE | up,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        // SAFETY: one input, of the size it is said to have.
        unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) == 1 }
    }

    /// F24, which is on no keyboard and does nothing anywhere.
    #[test]
    fn a_key_pressed_anywhere_is_seen_and_no_other_is() {
        const F23: Option<u32> = Some(0x6e);
        const F24: Option<u32> = Some(0x76);
        let mut keyboard = Keyboard::open().unwrap();
        let mut seen = || keyboard.down(&[F24, None, F23]).unwrap();
        assert_eq!(seen(), [false; 3]);
        if !press(0x76, true) {
            return eprintln!("skipped: no keyboard to press");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        let down = seen();
        assert!(press(0x76, false));
        std::thread::sleep(std::time::Duration::from_millis(50));
        println!("F24 pressed: {down:?}");
        assert_eq!(down, [true, false, false]);
        assert_eq!(seen(), [false; 3]);
    }
    #[test]
    fn the_keypad_and_pause_go_by_their_names() {
        assert_eq!(names(0x52), [0x60, 0]);
        assert_eq!(names(0x49), [0x69, 0]);
        assert_eq!(names(0x45), [0x13, 0x03]);
        // F8 is F8 on every layout.
        assert_eq!(names(0x42), [0x77, 0]);
    }
}
