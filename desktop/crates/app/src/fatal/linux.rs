//! The dialog about a stop on Linux, which has no message box of its own:
//! the desktop's program for one, or else a window drawn here. That window
//! needs only an X server, which Wayland desktops run too, since the app's
//! own window and the graphics card may be what failed.
use crate::journal;
use std::{
    borrow::Cow,
    error::Error,
    process::{Command, Stdio},
};
use stellarr_ui::{
    paint::{Color, Rect, Surface},
    text::{Face, LineBox},
};
use x11rb::{
    COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT,
    connection::Connection,
    image::{BitsPerPixel, ColorComponent, Image, ImageOrder, PixelLayout, ScanlinePad},
    properties::WmSizeHints,
    protocol::{
        Event,
        xproto::{
            AtomEnum, ConnectionExt as _, CreateGCAux, CreateWindowAux, EventMask, PropMode,
            WindowClass,
        },
    },
    resource_manager,
    wrapper::ConnectionExt as _,
};

const WIDE: u32 = 440;
const PAD: i32 = 24;
const TITLE: Face = Face::new(16, 600);
const WORDS: Face = Face::new(14, 400);
const GROUND: Color = Color::rgb(24, 24, 27);
const INK: Color = Color::rgb(243, 244, 246);
const BODY: Color = Color::rgb(185, 190, 201);
const BRAND: Color = Color::rgb(111, 101, 209);
const ON_BRAND: Color = Color::rgb(255, 255, 255);
/// Escape, Enter, the space bar and the number pad's Enter: the numbers a
/// key has on every Linux X server, whatever the layout.
const KEYS: [u8; 4] = [9, 36, 65, 104];

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        WM_PROTOCOLS,
        WM_DELETE_WINDOW,
        _NET_WM_NAME,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DIALOG,
        UTF8_STRING,
    }
}

pub fn dialog(title: &str, text: &str) {
    // zenity reads its text as Pango markup.
    let marked = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    if told("zenity", &["--error", "--title", title, "--text", &marked])
        || told("kdialog", &["--title", title, "--error", text])
    {
        return;
    }
    let (title, text) = (title.to_owned(), text.to_owned());
    // On a thread of its own, away from what the stop left half done here.
    let shown =
        std::thread::spawn(move || window(None, &title, &text).map_err(|error| error.to_string()));
    if let Ok(Err(why)) = shown.join() {
        journal::note(format!("no dialog could be shown: {why}"));
        journal::flush();
    }
}

/// Whether `program` was there to say it. A shell's numbers for one that
/// cannot run start at 126.
fn told(program: &str, args: &[&str]) -> bool {
    let ran = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .status();
    ran.is_ok_and(|status| status.code().is_some_and(|code| code < 126))
}

/// The text over a button, and where that is.
fn picture(text: &str, scale: f32) -> (Surface, Rect) {
    let room = WIDE - 2 * PAD as u32;
    let mut lines = Vec::new();
    let mut y = PAD;
    for (n, part) in text.split('\n').enumerate() {
        if part.is_empty() {
            y += 10;
            continue;
        }
        let (face, size, tall, color) = if n == 0 {
            (TITLE, 16, 26, INK)
        } else {
            (WORDS, 14, 21, BODY)
        };
        for words in face.wrap(part, room) {
            lines.push((face, LineBox::centred(size, y, tall), words, color));
            y += tall as i32;
        }
    }
    y += 20;
    let button = Rect::new(WIDE as i32 - PAD - 88, y, 88, 36);
    let mut s = Surface::scaled(WIDE, (y + 36 + PAD) as u32, scale);
    s.clear(GROUND);
    for (face, line, words, color) in lines {
        face.draw(&mut s, PAD, line, words, color);
    }
    s.rounded(button, 8, BRAND);
    let face = Face::new(14, 600);
    let x = button.x + (button.width as i32 - face.width("OK") as i32) / 2;
    face.draw(&mut s, x, LineBox::centred(14, y, 36), "OK", ON_BRAND);
    (s, button)
}

/// Shows the text in a window on `display`, or on the session's own, until
/// it is closed.
fn window(display: Option<&str>, title: &str, text: &str) -> Result<(), Box<dyn Error>> {
    let (conn, screen) = x11rb::connect(display)?;
    let (setup, screen) = (conn.setup(), &conn.setup().roots[screen]);
    let settings = resource_manager::new_from_default(&conn)?;
    let dpi = settings.get_value::<f32>("Xft.dpi", "").ok().flatten();
    let (s, button) = picture(text, dpi.map_or(1., |dpi| (dpi / 96.).clamp(1., 4.)));
    let (wide, tall) = (s.device_width() as u16, s.device_height() as u16);
    let button = s.device(button);
    let over = |x: i16, y: i16| {
        let (x, y) = (i32::from(x) - button.x, i32::from(y) - button.y);
        (0..button.width as i32).contains(&x) && (0..button.height as i32).contains(&y)
    };

    let visuals = screen.allowed_depths.iter().flat_map(|d| &d.visuals);
    let visual = visuals
        .copied()
        .find(|v| v.visual_id == screen.root_visual)
        .ok_or("the screen names no visual")?;
    let part = |shift| ColorComponent::new(8, shift);
    let image = Image::new(
        wide,
        tall,
        ScanlinePad::Pad32,
        24,
        BitsPerPixel::B32,
        ImageOrder::LsbFirst,
        Cow::Borrowed(s.pixels()),
    )?;
    let image = image.reencode(
        PixelLayout::new(part(0)?, part(8)?, part(16)?),
        PixelLayout::from_visual_type(visual)?,
        setup,
    )?;

    let atoms = Atoms::new(&conn)?.reply()?;
    let (id, gc) = (conn.generate_id()?, conn.generate_id()?);
    conn.create_window(
        COPY_DEPTH_FROM_PARENT,
        id,
        screen.root,
        0,
        0,
        wide,
        tall,
        0,
        WindowClass::INPUT_OUTPUT,
        COPY_FROM_PARENT,
        &CreateWindowAux::new()
            .event_mask(EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_RELEASE),
    )?;
    let string = AtomEnum::STRING;
    let set = PropMode::REPLACE;
    conn.change_property8(set, id, AtomEnum::WM_NAME, string, title.as_bytes())?;
    conn.change_property8(
        set,
        id,
        atoms._NET_WM_NAME,
        atoms.UTF8_STRING,
        title.as_bytes(),
    )?;
    let class = b"online.stellarr.Stellarr\0online.stellarr.Stellarr\0";
    conn.change_property8(set, id, AtomEnum::WM_CLASS, string, class)?;
    let atom = AtomEnum::ATOM;
    conn.change_property32(
        set,
        id,
        atoms._NET_WM_WINDOW_TYPE,
        atom,
        &[atoms._NET_WM_WINDOW_TYPE_DIALOG],
    )?;
    conn.change_property32(set, id, atoms.WM_PROTOCOLS, atom, &[atoms.WM_DELETE_WINDOW])?;
    let size = Some((i32::from(wide), i32::from(tall)));
    let mut hints = WmSizeHints::new();
    (hints.min_size, hints.max_size) = (size, size);
    hints.set_normal_hints(&conn, id)?;
    conn.create_gc(gc, id, &CreateGCAux::new())?;
    conn.map_window(id)?;
    conn.flush()?;
    loop {
        match conn.wait_for_event()? {
            Event::Expose(e) if e.count == 0 => {
                image.put(&conn, id, gc, 0, 0)?;
                conn.flush()?;
            }
            Event::KeyPress(e) if KEYS.contains(&e.detail) => return Ok(()),
            Event::ButtonRelease(e) if e.detail == 1 && over(e.event_x, e.event_y) => {
                return Ok(());
            }
            Event::ClientMessage(e) if e.data.as_data32()[0] == atoms.WM_DELETE_WINDOW => {
                return Ok(());
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::time::{Duration, Instant};
    use x11rb::protocol::xproto::ClientMessageEvent;

    const TEXT: &str = "Stellarr had to close.\n\nThe app ran into an internal error.\n\nThe details are in the log:\n/home/ada/.local/state/a-folder-with-a-name-longer-than-the-window/stellarr.log";

    #[test]
    fn the_words_stay_inside_the_window_over_the_button() {
        for scale in [1., 1.5, 2.] {
            let (s, button) = picture(TEXT, scale);
            let (wide, tall) = (s.device_width() as usize, s.device_height() as usize);
            assert_eq!(wide, (WIDE as f32 * scale) as usize);
            assert!(button.y + (button.height as i32) + PAD == s.height() as i32);
            let ground = |x: usize, y: usize| {
                let at = 4 * (y * wide + x);
                s.pixels()[at..at + 3] == [GROUND.r, GROUND.g, GROUND.b]
            };
            let edge = (PAD as f32 * scale) as usize - 2;
            for y in 0..tall {
                assert!((0..edge).all(|x| ground(x, y) && ground(wide - 1 - x, y)));
            }
            // Something is written over the button.
            let top = s.device(button).y as usize;
            assert!((0..top).any(|y| (0..wide).any(|x| !ground(x, y))));
        }
    }

    /// Runs where a server without a screen is installed, as on the CI.
    #[test]
    fn a_window_shows_it_until_it_is_closed() {
        let mut server = match Command::new("Xvfb")
            .args(["-displayfd", "1", "-screen", "0", "1280x800x24"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(server) => server,
            Err(error) => return eprintln!("skipped: {error}"),
        };
        let mut number = String::new();
        BufReader::new(server.stdout.take().unwrap())
            .read_line(&mut number)
            .unwrap();
        let display = format!(":{}", number.trim());
        let there = display.clone();
        let shown = std::thread::spawn(move || {
            window(Some(&there), "Stellarr", TEXT).map_err(|error| error.to_string())
        });

        let (conn, screen) = x11rb::connect(Some(&display)).unwrap();
        let root = conn.setup().roots[screen].root;
        let (_, button) = picture(TEXT, 1.);
        let (x, y) = (button.x as i16 + 10, button.y as i16 + 10);
        let begun = Instant::now();
        let id = loop {
            assert!(begun.elapsed() < Duration::from_secs(20), "no window");
            let windows = conn.query_tree(root).unwrap().reply().unwrap().children;
            let painted = windows.into_iter().find(|&id| {
                Image::get(&conn, id, x, y, 1, 1)
                    .is_ok_and(|(image, _)| image.get_pixel(0, 0) & 0xff_ffff == 0x6f_65d1)
            });
            match painted {
                Some(id) => break id,
                None => std::thread::sleep(Duration::from_millis(20)),
            }
        };
        assert!(!shown.is_finished());
        let atoms = Atoms::new(&conn).unwrap().reply().unwrap();
        let name = conn.get_property(false, id, atoms._NET_WM_NAME, atoms.UTF8_STRING, 0, 64);
        assert_eq!(name.unwrap().reply().unwrap().value, b"Stellarr");
        let close = ClientMessageEvent::new(
            32,
            id,
            atoms.WM_PROTOCOLS,
            [atoms.WM_DELETE_WINDOW, 0, 0, 0, 0],
        );
        conn.send_event(false, id, EventMask::NO_EVENT, close)
            .unwrap();
        conn.flush().unwrap();
        assert_eq!(shown.join().unwrap(), Ok(()));
        server.kill().unwrap();
        server.wait().unwrap();
    }
}
