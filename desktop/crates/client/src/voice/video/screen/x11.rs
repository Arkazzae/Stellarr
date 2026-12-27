//! X11 application windows from the window manager's EWMH list.
//! Titles stay local. FFmpeg receives only a validated window number.
use super::{ERROR, ResultWire, Screen};
use std::process::Command;
use x11rb::{
    connection::Connection,
    protocol::xproto::{Atom, AtomEnum, ConnectionExt, MapState, Window},
    rust_connection::RustConnection,
};

struct Desktop {
    conn: RustConnection,
    root: Window,
    clients: Atom,
    name: Atom,
    pid: Atom,
}
impl Desktop {
    fn open() -> Option<Self> {
        let (conn, index) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots.get(index)?.root;
        let atom = |name| Some(conn.intern_atom(false, name).ok()?.reply().ok()?.atom);
        Some(Self {
            root,
            clients: atom(b"_NET_CLIENT_LIST")?,
            name: atom(b"_NET_WM_NAME")?,
            pid: atom(b"_NET_WM_PID")?,
            conn,
        })
    }

    fn windows(&self) -> Option<Vec<Window>> {
        let list = self
            .conn
            .get_property(false, self.root, self.clients, AtomEnum::WINDOW, 0, 512)
            .ok()?
            .reply()
            .ok()?;
        Some(
            list.value32()?
                .filter(|&id| id != 0 && id != self.root)
                .collect(),
        )
    }

    fn describe(&self, id: Window) -> Option<Screen> {
        if id == 0 || id == self.root {
            return None;
        }
        let attr = self.conn.get_window_attributes(id).ok()?.reply().ok()?;
        if attr.override_redirect || attr.map_state != MapState::VIEWABLE {
            return None;
        }
        let prop = |atom| {
            self.conn
                .get_property(false, id, atom, AtomEnum::ANY, 0, 256)
                .ok()?
                .reply()
                .ok()
        };
        let pid = prop(self.pid)?.value32()?.next()?;
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let raw = prop(self.name)?.value;
        let raw = if raw.is_empty() {
            prop(AtomEnum::WM_NAME.into())?.value
        } else {
            raw
        };
        let title: String = String::from_utf8_lossy(&raw)
            .trim()
            .chars()
            .filter(|ch| !ch.is_control())
            .take(160)
            .collect();
        if title.is_empty() {
            return None;
        }
        Some(Screen::Window {
            hwnd: id as usize,
            pid,
            title,
        })
    }
}

pub(super) fn enumerate(out: &mut Vec<Screen>) {
    if let Some(desktop) = Desktop::open()
        && let Some(windows) = desktop.windows()
    {
        out.extend(
            windows
                .into_iter()
                .rev()
                .filter_map(|id| desktop.describe(id))
                .take(80),
        );
    }
}

pub(in crate::voice::video) fn capture(
    screen: &Screen,
    cmd: &mut Command,
    fps: u32,
) -> ResultWire<()> {
    let Screen::Window { hwnd, pid, .. } = screen else {
        return Err(ERROR);
    };
    let id = u32::try_from(*hwnd).map_err(|_| ERROR)?;
    let desktop = Desktop::open().ok_or(ERROR)?;
    // A window can disappear while the consent dialog is open. Never
    // substitute the display, or a new process that reused the same XID.
    if !desktop.windows().is_some_and(|ids| ids.contains(&id))
        || !matches!(desktop.describe(id), Some(Screen::Window { pid: current, .. }) if current == *pid)
    {
        return Err(ERROR);
    }
    let display = std::env::var("DISPLAY").map_err(|_| ERROR)?;
    cmd.args([
        "-f",
        "x11grab",
        "-framerate",
        &fps.to_string(),
        "-window_id",
        &id.to_string(),
        "-i",
        &display,
    ]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use x11rb::{
        COPY_DEPTH_FROM_PARENT,
        protocol::xproto::{PropMode, WindowClass},
        wrapper::ConnectionExt as _,
    };

    #[test]
    #[ignore = "private Xvfb display"]
    fn only_a_selected_live_window_reaches_the_capturer() {
        let d = Desktop::open().unwrap();
        let id = d.conn.generate_id().unwrap();
        d.conn
            .create_window(
                COPY_DEPTH_FROM_PARENT,
                id,
                d.root,
                10,
                10,
                320,
                240,
                0,
                WindowClass::INPUT_OUTPUT,
                0,
                &Default::default(),
            )
            .unwrap()
            .check()
            .unwrap();
        d.conn
            .change_property32(
                PropMode::REPLACE,
                d.root,
                d.clients,
                AtomEnum::WINDOW,
                &[id],
            )
            .unwrap();
        d.conn
            .change_property32(PropMode::REPLACE, id, d.pid, AtomEnum::CARDINAL, &[123456])
            .unwrap();
        d.conn
            .change_property8(
                PropMode::REPLACE,
                id,
                d.name,
                AtomEnum::STRING,
                b"Test movie",
            )
            .unwrap();
        d.conn.map_window(id).unwrap().check().unwrap();
        let mut choices = vec![];
        enumerate(&mut choices);
        let [window] = choices.as_slice() else {
            panic!("expected one window")
        };
        let mut cmd = Command::new("ffmpeg");
        capture(window, &mut cmd, 30).unwrap();
        let args: Vec<_> = cmd.get_args().map(|arg| arg.to_str().unwrap()).collect();
        assert!(
            args.windows(2)
                .any(|a| a == ["-window_id", &id.to_string()])
        );
        assert!(!args.join(" ").contains("Test movie"));
        if let Some(path) = std::env::var_os("STELLARR_FFMPEG") {
            let frame = Command::new(path)
                .args(args)
                .args([
                    "-frames:v",
                    "1",
                    "-f",
                    "rawvideo",
                    "-pix_fmt",
                    "rgb24",
                    "pipe:1",
                ])
                .output()
                .unwrap();
            assert!(
                frame.status.success(),
                "{}",
                String::from_utf8_lossy(&frame.stderr)
            );
            assert_eq!(frame.stdout.len(), 320 * 240 * 3);
        }
        d.conn.destroy_window(id).unwrap().check().unwrap();
        assert!(capture(window, &mut cmd, 30).is_err());
    }
}
