//! Files dragged over the main window on Wayland.
//!
//! winit tells of them on X11, Windows and macOS, and on Wayland not at all:
//! it never asks the compositor for the seat's data device, so the window
//! takes no drag. This asks on winit's own connection, as a drag comes only
//! to the program whose surface it is over, and hands on what winit says
//! elsewhere.
//!
//! A thread of its own listens. winit reads the connection as well, but does
//! not wake the app for what belongs to another queue.
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::{
    io::{ErrorKind, PipeReader, PipeWriter, Read},
    os::{fd::AsFd, unix::ffi::OsStringExt},
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    thread::JoinHandle,
    time::{Duration, Instant},
};
use wayland_backend::client::{Backend, WaylandError};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, event_created_child,
    protocol::{
        wl_data_device::{self, WlDataDevice},
        wl_data_device_manager::{DndAction, WlDataDeviceManager},
        wl_data_offer::{self, WlDataOffer},
        wl_registry::{self, WlRegistry},
        wl_seat::WlSeat,
    },
};

/// What file managers name a list of files.
const FILES: &str = "text/uri-list";
/// How long the program the files come from has to name them.
const PATIENCE: Duration = Duration::from_secs(5);
/// The longest list read.
const LONGEST: usize = 1 << 20;

/// What a drag of files over the window comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Told {
    Over,
    Away,
    Dropped(Vec<PathBuf>),
}

/// Listens until it is dropped.
pub struct Drops {
    stop: Option<PipeWriter>,
    thread: Option<JoinHandle<()>>,
    /// Keeps the connection open until the thread has ended.
    _display: Box<dyn HasDisplayHandle>,
}

impl Drops {
    /// None where the window is not on Wayland. `owner` has to keep the
    /// connection open by itself, as winit's `OwnedDisplayHandle` does and
    /// its window does not.
    pub fn follow(
        owner: impl HasDisplayHandle + 'static,
        window: &impl HasWindowHandle,
        tell: impl Fn(Told) + Send + 'static,
    ) -> Option<Self> {
        let RawDisplayHandle::Wayland(display) = owner.display_handle().ok()?.as_raw() else {
            return None;
        };
        let RawWindowHandle::Wayland(surface) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: the display is open for as long as its owner is there, and
        // the thread that uses it is joined before this lets go of that.
        let backend = unsafe { Backend::from_foreign_display(display.display.as_ptr().cast()) };
        let connection = Connection::from_backend(backend);
        let surface = surface.surface.as_ptr().addr();
        let (stopped, stop) = std::io::pipe().ok()?;
        let thread = std::thread::Builder::new()
            .name("file-drops".into())
            .spawn(move || listen(&connection, surface, &stopped, tell))
            .ok()?;
        Some(Self {
            stop: Some(stop),
            thread: Some(thread),
            _display: Box::new(owner),
        })
    }
}

impl Drop for Drops {
    fn drop(&mut self) {
        // The other end of the pipe wakes when this one closes.
        self.stop = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn listen(
    connection: &Connection,
    surface: usize,
    stopped: &PipeReader,
    tell: impl Fn(Told) + 'static,
) {
    let mut queue: EventQueue<Listener> = connection.new_event_queue();
    let handle = queue.handle();
    let _registry = connection.display().get_registry(&handle, ());
    let mut listener = Listener {
        surface,
        tell: Box::new(tell),
        manager: None,
        seats: Vec::new(),
        over: None,
        dropped: None,
    };
    loop {
        if queue.dispatch_pending(&mut listener).is_err() {
            return;
        }
        if let Some(offer) = listener.dropped.take() {
            let files = take(connection, &offer, stopped);
            (listener.tell)(if files.is_empty() {
                Told::Away
            } else {
                Told::Dropped(files)
            });
        }
        // A full socket is written by whoever flushes next, winit included.
        let _ = connection.flush();
        let Some(guard) = queue.prepare_read() else {
            continue;
        };
        let ready = {
            let fd = guard.connection_fd();
            let mut fds = [
                PollFd::new(&fd, PollFlags::IN),
                PollFd::new(stopped, PollFlags::IN),
            ];
            match poll(&mut fds, None) {
                Ok(_) if !fds[1].revents().is_empty() => return,
                Ok(_) => !fds[0].revents().is_empty(),
                Err(rustix::io::Errno::INTR) => false,
                Err(_) => return,
            }
        };
        if ready {
            match guard.read() {
                Ok(_) => {}
                // winit's thread was first.
                Err(WaylandError::Io(err)) if err.kind() == ErrorKind::WouldBlock => {}
                Err(_) => return,
            }
        }
    }
}

/// The files of a drop, and the word to its source that they are taken.
fn take(connection: &Connection, offer: &WlDataOffer, stopped: &PipeReader) -> Vec<PathBuf> {
    let list = std::io::pipe().ok().and_then(|(list, theirs)| {
        offer.receive(FILES.into(), theirs.as_fd());
        connection.flush().ok()?;
        // Theirs is the only end left to write to, so the list has an end.
        drop(theirs);
        read(list, stopped)
    });
    // To finish a drop without an action is an error that would end the
    // connection, and the app with it.
    let agreed = offer
        .data::<Offer>()
        .is_some_and(|told| told.copies.load(Ordering::Relaxed));
    if list.is_some() && agreed && offer.version() >= wl_data_offer::REQ_FINISH_SINCE {
        offer.finish();
    }
    offer.destroy();
    files(
        &list.unwrap_or_default(),
        rustix::system::uname().nodename().to_bytes(),
    )
}

/// All that comes through the pipe, unless it takes too long, is too much or
/// the app closes.
fn read(mut list: PipeReader, stopped: &PipeReader) -> Option<Vec<u8>> {
    let until = Instant::now() + PATIENCE;
    let mut all = Vec::new();
    let mut part = [0; 4096];
    loop {
        let left = until.checked_duration_since(Instant::now())?;
        let mut fds = [
            PollFd::new(&list, PollFlags::IN),
            PollFd::new(stopped, PollFlags::IN),
        ];
        match poll(&mut fds, Some(&Timespec::try_from(left).ok()?)) {
            Err(rustix::io::Errno::INTR) => continue,
            Err(_) | Ok(0) => return None,
            Ok(_) if !fds[1].revents().is_empty() => return None,
            Ok(_) => {}
        }
        match list.read(&mut part) {
            Ok(0) => return Some(all),
            Ok(n) if all.len() + n <= LONGEST => all.extend_from_slice(&part[..n]),
            Err(err) if err.kind() == ErrorKind::Interrupted => {}
            _ => return None,
        }
    }
}

/// The files on this computer a `text/uri-list` names (RFC 2483).
fn files(list: &[u8], local: &[u8]) -> Vec<PathBuf> {
    list.split(|byte| matches!(byte, b'\r' | b'\n' | 0))
        .filter_map(|line| {
            let rest = line.strip_prefix(b"file:")?;
            let path = match rest.strip_prefix(b"//") {
                // A file on another computer may have the same path as a
                // local one. Never attach the local one in its place.
                Some(named) => {
                    let (host, path) = named.split_at(named.iter().position(|byte| *byte == b'/')?);
                    if !host.is_empty()
                        && !host.eq_ignore_ascii_case(b"localhost")
                        && !host.eq_ignore_ascii_case(local)
                    {
                        return None;
                    }
                    path
                }
                None => rest,
            };
            let path: Vec<u8> = percent_encoding::percent_decode(path).collect();
            let whole = path.starts_with(b"/") && !path.contains(&0);
            whole.then(|| std::ffi::OsString::from_vec(path).into())
        })
        .collect()
}

/// What the compositor said of one offer.
#[derive(Default)]
struct Offer {
    files: AtomicBool,
    /// Both sides agreed that the files are copied.
    copies: AtomicBool,
}

struct Seat {
    name: u32,
    seat: WlSeat,
    device: Option<WlDataDevice>,
}

struct Listener {
    /// The main window's, by its address.
    surface: usize,
    tell: Box<dyn Fn(Told)>,
    manager: Option<WlDataDeviceManager>,
    seats: Vec<Seat>,
    /// The files held over the window.
    over: Option<WlDataOffer>,
    /// The files let go of there, not read yet.
    dropped: Option<WlDataOffer>,
}

impl Dispatch<WlRegistry, ()> for Listener {
    fn event(
        listener: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } => {
                if interface == WlDataDeviceManager::interface().name {
                    listener.manager = Some(registry.bind(name, version.min(3), handle, ()));
                } else if interface == WlSeat::interface().name {
                    listener.seats.push(Seat {
                        name,
                        seat: registry.bind(name, 1, handle, ()),
                        device: None,
                    });
                }
                // The two are told in any order.
                if let Some(manager) = &listener.manager {
                    for seat in listener
                        .seats
                        .iter_mut()
                        .filter(|seat| seat.device.is_none())
                    {
                        seat.device = Some(manager.get_data_device(&seat.seat, handle, ()));
                    }
                }
            }
            wl_registry::Event::GlobalRemove { name } => listener.seats.retain(|seat| {
                if seat.name == name
                    && let Some(device) = &seat.device
                    && device.version() >= wl_data_device::REQ_RELEASE_SINCE
                {
                    device.release();
                }
                seat.name != name
            }),
            _ => {}
        }
    }
}

impl Dispatch<WlDataDevice, ()> for Listener {
    fn event(
        listener: &mut Self,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_device::Event::Enter {
                serial,
                surface,
                id: Some(offer),
                ..
            } => {
                let ours = surface.id().as_ptr().addr() == listener.surface;
                let files = offer
                    .data::<Offer>()
                    .is_some_and(|told| told.files.load(Ordering::Relaxed));
                if !ours || !files {
                    offer.accept(serial, None);
                    offer.destroy();
                    return;
                }
                offer.accept(serial, Some(FILES.into()));
                if offer.version() >= wl_data_offer::REQ_SET_ACTIONS_SINCE {
                    offer.set_actions(DndAction::Copy, DndAction::Copy);
                }
                if let Some(before) = listener.over.replace(offer) {
                    before.destroy()
                }
                (listener.tell)(Told::Over);
            }
            wl_data_device::Event::Leave => {
                if let Some(offer) = listener.over.take() {
                    offer.destroy();
                    (listener.tell)(Told::Away);
                }
            }
            wl_data_device::Event::Drop => {
                if let Some(offer) = listener.over.take()
                    && let Some(before) = listener.dropped.replace(offer)
                {
                    before.destroy()
                }
            }
            // The clipboard, which arboard reads.
            wl_data_device::Event::Selection { id: Some(offer) } => offer.destroy(),
            _ => {}
        }
    }

    event_created_child!(Listener, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, Offer::default()),
    ]);
}

impl Dispatch<WlDataOffer, Offer> for Listener {
    fn event(
        _: &mut Self,
        _: &WlDataOffer,
        event: wl_data_offer::Event,
        told: &Offer,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_offer::Event::Offer { mime_type } if mime_type == FILES => {
                told.files.store(true, Ordering::Relaxed)
            }
            wl_data_offer::Event::Action { dnd_action } => told.copies.store(
                dnd_action == WEnum::Value(DndAction::Copy),
                Ordering::Relaxed,
            ),
            _ => {}
        }
    }
}

wayland_client::delegate_noop!(Listener: ignore WlSeat);
wayland_client::delegate_noop!(Listener: WlDataDeviceManager);

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn a_list_names_the_files_of_this_computer() {
        let list = b"# from a file manager\r\n\
            file:///home/me/Za%C5%BC%C3%B3%C5%82%C4%87%20100%25.png\r\n\
            file://desk/tmp/a.txt\r\n\
            file:/tmp/b.txt\n\
            https://example.com/c.png\r\n\
            file://desk\r\n\
            file:///tmp/no%00.txt\r\n\
            file:///tmp/%FF\0";
        let named = files(list, b"desk");
        let odd = std::ffi::OsString::from_vec(b"/tmp/\xff".to_vec());
        assert_eq!(
            named,
            [
                PathBuf::from("/home/me/Zażółć 100%.png"),
                "/tmp/a.txt".into(),
                "/tmp/b.txt".into(),
                odd.into(),
            ]
        );
        assert!(files(b"", b"desk").is_empty());
    }

    #[test]
    fn a_remote_file_never_names_a_local_attachment() {
        let list = b"file://elsewhere/tmp/private.txt\r\n\
            file://desk@elsewhere/tmp/private.txt\r\n\
            file://LOCALHOST/tmp/a.txt\r\n\
            file://Desk/tmp/b.txt\r\n";
        assert_eq!(
            files(list, b"desk"),
            [PathBuf::from("/tmp/a.txt"), PathBuf::from("/tmp/b.txt")]
        );
    }

    #[test]
    fn a_list_is_read_to_its_end_unless_the_app_closes() {
        let (stopped, stop) = std::io::pipe().unwrap();
        let (list, mut theirs) = std::io::pipe().unwrap();
        let writer = std::thread::spawn(move || {
            theirs.write_all(b"file:///tmp/a").unwrap();
            std::thread::sleep(Duration::from_millis(20));
            theirs.write_all(b".txt\r\n").unwrap();
        });
        assert_eq!(
            read(list, &stopped).as_deref(),
            Some(&b"file:///tmp/a.txt\r\n"[..])
        );
        writer.join().unwrap();
        // One that never comes to its end does not hold up the app's.
        let (list, _theirs) = std::io::pipe().unwrap();
        drop(stop);
        assert_eq!(read(list, &stopped), None);
    }
}
