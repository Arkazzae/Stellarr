//! Messages between the app and the activity helper. Each one travels as a
//! little-endian `u32` length followed by that many bytes: a tag byte, then
//! the fields in order. Integers and floats are little-endian; strings,
//! lists and sample buffers carry a `u32` count first.

use std::io::{self, Read, Write};

/// Bumped whenever a message changes shape; the helper says which it speaks.
pub const PROTOCOL: u32 = 7;
/// The longest message either side accepts: room for a 16 MiB shared file in
/// base64 inside one bridge request or reply.
pub const MAX_MESSAGE: usize = 32 << 20;

/// What the helper says on the page's console, while the app tests the
/// engine, of a picture that waits because the app holds every slot.
pub const HELD: &str = "every slot is held";

/// A rectangle in physical pixels of the frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    pub const fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
    pub fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }
    /// The smallest rectangle holding both.
    pub fn union(self, other: Rect) -> Rect {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let right = (self.x + self.width).max(other.x + other.width);
        let bottom = (self.y + self.height).max(other.y + other.height);
        Rect::new(x, y, right - x, bottom - y)
    }
    /// The part inside a picture of the given size.
    pub fn clamp(self, width: u32, height: u32) -> Rect {
        let x = self.x.min(width);
        let y = self.y.min(height);
        let right = self.x.saturating_add(self.width).min(width);
        let bottom = self.y.saturating_add(self.height).min(height);
        Rect::new(x, y, right - x, bottom - y)
    }
}

/// Modifier bits as CEF's `cef_event_flags_t` numbers them.
pub mod modifiers {
    pub const SHIFT: u32 = 1 << 1;
    pub const CONTROL: u32 = 1 << 2;
    pub const ALT: u32 = 1 << 3;
    pub const LEFT_BUTTON: u32 = 1 << 4;
    pub const MIDDLE_BUTTON: u32 = 1 << 5;
    pub const RIGHT_BUTTON: u32 = 1 << 6;
    pub const COMMAND: u32 = 1 << 7;
    /// The key is on the numeric keypad.
    pub const IS_KEY_PAD: u32 = 1 << 9;
    /// The left or the right one of a pair, such as Shift.
    pub const IS_LEFT: u32 = 1 << 10;
    pub const IS_RIGHT: u32 = 1 << 11;
    pub const ALT_GR: u32 = 1 << 12;
    /// The system repeats a key held down.
    pub const IS_REPEAT: u32 = 1 << 13;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}

/// What the pointer did at a point of the frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointer {
    Move,
    Leave,
    /// A press with its click count (2 for a double click).
    Down(Button, u32),
    Up(Button, u32),
}

/// What a finger did on the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touch {
    Down,
    Move,
    Up,
    /// The system or the app took it away: nothing comes of it.
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyKind {
    /// A key went down; `code` is its Windows virtual key code.
    Down,
    Up,
    /// The text a key produced; `character` is one UTF-16 unit of it.
    Char,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub kind: KeyKind,
    pub code: i32,
    pub native: i32,
    pub character: u16,
    pub unmodified: u16,
    pub modifiers: u32,
}

/// What the server lets the frame read an activity by, when the activity has
/// an origin of its own: the cookie the app got for the launch's ticket.
#[derive(Clone, PartialEq, Eq)]
pub struct Pass {
    pub name: String,
    pub value: String,
}

impl std::fmt::Debug for Pass {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Pass")
    }
}

/// What the helper shows: the host page at the instance's own address, which
/// frames the activity, or the video provider's player, at `src`. Debug
/// leaves `src` out: it carries the launch's capability.
#[derive(Clone, Default, PartialEq)]
pub struct Open {
    /// The instance origin, `https://host[:port]`, the host page's own.
    pub origin: String,
    /// The frame's address: under the same origin, or with `pass` on the
    /// activity's own.
    pub src: String,
    /// The activity has an origin of its own, as an instance with an activity
    /// domain gives every release one.
    pub pass: Option<Box<Pass>>,
    pub title: String,
    /// The release's permissions, which add to the frame's sandbox and allow.
    pub permissions: Vec<String>,
    /// Hosts the release may embed (from the launch), for the SDK's media host.
    pub embed_hosts: Vec<String>,
    pub locale: String,
    /// Game audio for this listener, 0–1, as the activity is told it.
    pub volume: f32,
    /// The app draws the call dock over a full-screen activity, so the page
    /// offers `session.shell.dock` and relays its `shell` requests.
    pub dock: bool,
    /// The app sends and fetches shared files (`filePut`, `fileGet`).
    pub files: bool,
    /// The app answers GIF searches and loads (`gifSearch`, `gifLoad`).
    pub gifs: bool,
    /// The folder the page's downloads are saved in; empty refuses them.
    pub downloads: String,
    /// `src` is a video provider's player and not an activity: the host page
    /// has no scripts and no bridge, the frame stays at the address's own
    /// origin, nothing of it reaches the person's own network, and an
    /// address it opens comes as `Popup`.
    pub player: bool,
}

impl std::fmt::Debug for Open {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Open")
            .field("origin", &self.origin)
            .field("title", &self.title)
            .field("permissions", &self.permissions)
            .field("embed_hosts", &self.embed_hosts)
            .field("locale", &self.locale)
            .field("volume", &self.volume)
            .field("dock", &self.dock)
            .field("files", &self.files)
            .field("gifs", &self.gifs)
            .field("downloads", &self.downloads)
            .field("player", &self.player)
            .finish_non_exhaustive()
    }
}

/// What the app asks of the helper.
#[derive(Clone, Debug, PartialEq)]
pub enum ToHelper {
    /// Always the first message, read before the engine starts: the origin
    /// the engine keeps in a process of its own, empty for none. It comes
    /// here and not as an argument, which others on the computer can read.
    Start {
        apart: String,
    },
    Open(Open),
    /// The view in physical pixels and the device scale factor.
    Resize {
        width: u32,
        height: u32,
        scale: f32,
    },
    /// In physical pixels of the view.
    Pointer {
        x: i32,
        y: i32,
        event: Pointer,
        modifiers: u32,
    },
    Wheel {
        x: i32,
        y: i32,
        dx: i32,
        dy: i32,
        modifiers: u32,
    },
    Key(Key),
    /// Text being composed by an input method, with the caret in UTF-16 units.
    Compose {
        text: String,
        cursor: u32,
    },
    Commit {
        text: String,
    },
    CancelComposition,
    Focus(bool),
    /// The answer to a `Bridge` request: a JSON value, or on `ok == false`
    /// a JSON `{ error, status, code? }`.
    Reply {
        id: u64,
        ok: bool,
        body: String,
    },
    /// A JSON message for the host page (room updates, volume).
    Push {
        body: String,
    },
    /// The app is done reading a frame slot.
    Release {
        slot: u32,
    },
    Close,
    /// The answer to the page's `PointerLock(true)`: the app holds the
    /// pointer for it (true), or it refused or let go (false), as Esc does.
    PointerLock(bool),
    /// How far the pointer moved while the page holds it, in the page's
    /// own pixels (the app's logical pixels).
    Motion {
        dx: f32,
        dy: f32,
    },
    /// The app left the page's full screen, so the page leaves it too.
    LeaveFullscreen,
    /// Whether the app's window shows, as a browser tells a page whether its
    /// tab does. Pages take it to show until told.
    Seen(bool),
    /// One of the fingers on the page, which keeps its number from landing to
    /// lifting. In physical pixels of the view, parts of them too.
    Finger {
        number: u8,
        x: f32,
        y: f32,
        event: Touch,
    },
    /// The person pastes: the page gets the system's clipboard as from a
    /// browser. `text` is what it holds in words, for an engine whose own
    /// clipboard is not the system's; empty when it holds none.
    Paste {
        text: String,
    },
}

/// What a video or a sound of a page did, for the app's log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Media {
    Plays,
    Paused,
    Ended,
    /// It has nothing left to play and waits for more.
    Starved,
    /// It has enough to play.
    Fed,
    /// It failed: Chromium's status, then what caused it, each as the name
    /// of its list and its number there.
    Failed(Vec<(String, i32)>),
    /// The page let go of it.
    Gone,
}

/// The most statuses a failed video brings.
const MOST_STATUSES: u32 = 8;

/// What the helper tells the app.
#[derive(Clone, Debug, PartialEq)]
pub enum FromHelper {
    Hello {
        protocol: u32,
        engine: String,
        sandbox: bool,
    },
    /// A new picture in `slot`; `dirty` changed since the last one sent.
    Frame {
        slot: u32,
        width: u32,
        height: u32,
        dirty: Rect,
    },
    /// CEF's `cef_cursor_type_t`.
    Cursor(u32),
    /// A request the host page relays for the activity, in JSON.
    Bridge {
        id: u64,
        body: String,
    },
    Loaded {
        url: String,
        status: i32,
        main: bool,
    },
    Failed {
        url: String,
        code: i32,
        text: String,
    },
    /// The status and headers a document of the page arrived with.
    Response {
        url: String,
        status: i32,
        headers: Vec<(String, String)>,
    },
    Console {
        level: i32,
        source: String,
        line: i32,
        text: String,
    },
    AudioStart {
        rate: u32,
        channels: u32,
    },
    /// Interleaved samples, `channels` per frame.
    Audio {
        pts: i64,
        channels: u32,
        samples: Vec<f32>,
    },
    AudioStop,
    /// A download the page started, under the name the page gave it. It is
    /// refused when `Open` named no folder, else saved there and followed by
    /// `Downloaded`.
    Download {
        url: String,
        name: String,
        mime: String,
    },
    /// A download finished: the file's name in the folder, and its path.
    Downloaded {
        name: String,
        path: String,
    },
    /// Focus left the page past its last control (`next`) or its first, as
    /// Tab and Shift+Tab move it; the app gives it back, and it starts over.
    TakeFocus {
        next: bool,
    },
    Fullscreen(bool),
    /// A permission the page asked for; the helper denied it.
    Denied {
        what: String,
        origin: String,
    },
    /// A popup or a navigation of the top page the helper refused.
    Refused {
        what: String,
        url: String,
    },
    Crashed {
        status: i32,
    },
    Closed,
    /// The page asks to hold the pointer (true) or gave it back (false).
    PointerLock(bool),
    /// Text the page copied, for the system's clipboard.
    Clipboard {
        text: String,
    },
    /// An https address a player's page opened in a new window after a press
    /// of the person's: the app decides whether their browser gets it.
    Popup {
        url: String,
    },
    /// Something the page asked for did not come: the server answered with
    /// `status`, or it did not answer and `code` is the engine's reason. For
    /// the app's log, as the three below; their addresses have no query.
    Missed {
        url: String,
        status: i32,
        code: i32,
    },
    /// What the video or sound numbered `player` did, in the frame at `url`.
    Media {
        url: String,
        player: u32,
        event: Media,
    },
    /// The process behind one of the page's frames ended, and the page's own
    /// did not.
    Lost {
        url: String,
    },
    /// A video provider's player told its page why it plays nothing, by the
    /// provider's own number; 0 while it waits for a press.
    Unplayable {
        code: i32,
    },
    /// Where in the pictures that follow the page has a list open, as a
    /// `<select>`'s; empty once it closed.
    List(Rect),
}

#[derive(Default)]
struct Out(Vec<u8>);

impl Out {
    fn u8(&mut self, v: u8) -> &mut Self {
        self.0.push(v);
        self
    }
    fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn i32(&mut self, v: i32) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn u64(&mut self, v: u64) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn i64(&mut self, v: i64) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn f32(&mut self, v: f32) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn bool(&mut self, v: bool) -> &mut Self {
        self.u8(v as u8)
    }
    fn str(&mut self, v: &str) -> &mut Self {
        self.u32(v.len() as u32);
        self.0.extend_from_slice(v.as_bytes());
        self
    }
    fn rect(&mut self, r: Rect) -> &mut Self {
        self.u32(r.x).u32(r.y).u32(r.width).u32(r.height)
    }
}

struct In<'a>(&'a [u8]);

fn invalid(what: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("engine message: {what}"),
    )
}

impl In<'_> {
    fn take<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let (head, rest) = self
            .0
            .split_first_chunk::<N>()
            .ok_or_else(|| invalid("short"))?;
        self.0 = rest;
        Ok(*head)
    }
    fn u8(&mut self) -> io::Result<u8> {
        Ok(self.take::<1>()?[0])
    }
    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(self.take()?))
    }
    fn i32(&mut self) -> io::Result<i32> {
        Ok(i32::from_le_bytes(self.take()?))
    }
    fn u64(&mut self) -> io::Result<u64> {
        Ok(u64::from_le_bytes(self.take()?))
    }
    fn i64(&mut self) -> io::Result<i64> {
        Ok(i64::from_le_bytes(self.take()?))
    }
    fn f32(&mut self) -> io::Result<f32> {
        Ok(f32::from_le_bytes(self.take()?))
    }
    fn bool(&mut self) -> io::Result<bool> {
        Ok(self.u8()? != 0)
    }
    fn bytes(&mut self, len: usize) -> io::Result<&[u8]> {
        if self.0.len() < len {
            return Err(invalid("short"));
        }
        let (head, rest) = self.0.split_at(len);
        self.0 = rest;
        Ok(head)
    }
    fn str(&mut self) -> io::Result<String> {
        let len = self.u32()? as usize;
        String::from_utf8(self.bytes(len)?.to_vec()).map_err(|_| invalid("text"))
    }
    fn rect(&mut self) -> io::Result<Rect> {
        Ok(Rect::new(
            self.u32()?,
            self.u32()?,
            self.u32()?,
            self.u32()?,
        ))
    }
    fn end(self) -> io::Result<()> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(invalid("trailing bytes"))
        }
    }
}

fn button(b: Button) -> u8 {
    match b {
        Button::Left => 0,
        Button::Middle => 1,
        Button::Right => 2,
    }
}

fn read_button(v: u8) -> io::Result<Button> {
    Ok(match v {
        0 => Button::Left,
        1 => Button::Middle,
        2 => Button::Right,
        _ => return Err(invalid("button")),
    })
}

/// A message either side sends.
pub trait Message: Sized {
    fn encode(&self) -> Vec<u8>;
    fn decode(bytes: &[u8]) -> io::Result<Self>;
}

impl Message for ToHelper {
    fn encode(&self) -> Vec<u8> {
        let mut o = Out::default();
        match self {
            ToHelper::Start { apart } => {
                o.u8(18).str(apart);
            }
            ToHelper::Open(open) => {
                o.u8(1).str(&open.origin).str(&open.src);
                o.bool(open.pass.is_some());
                if let Some(pass) = &open.pass {
                    o.str(&pass.name).str(&pass.value);
                }
                o.str(&open.title).u32(open.permissions.len() as u32);
                for p in &open.permissions {
                    o.str(p);
                }
                o.u32(open.embed_hosts.len() as u32);
                for h in &open.embed_hosts {
                    o.str(h);
                }
                o.str(&open.locale)
                    .f32(open.volume)
                    .bool(open.dock)
                    .bool(open.files)
                    .bool(open.gifs)
                    .str(&open.downloads)
                    .bool(open.player);
            }
            ToHelper::Resize {
                width,
                height,
                scale,
            } => {
                o.u8(2).u32(*width).u32(*height).f32(*scale);
            }
            ToHelper::Pointer {
                x,
                y,
                event,
                modifiers,
            } => {
                o.u8(3).i32(*x).i32(*y).u32(*modifiers);
                match event {
                    Pointer::Move => o.u8(0),
                    Pointer::Leave => o.u8(1),
                    Pointer::Down(b, n) => o.u8(2).u8(button(*b)).u32(*n),
                    Pointer::Up(b, n) => o.u8(3).u8(button(*b)).u32(*n),
                };
            }
            ToHelper::Wheel {
                x,
                y,
                dx,
                dy,
                modifiers,
            } => {
                o.u8(4).i32(*x).i32(*y).i32(*dx).i32(*dy).u32(*modifiers);
            }
            ToHelper::Key(k) => {
                let kind = match k.kind {
                    KeyKind::Down => 0,
                    KeyKind::Up => 1,
                    KeyKind::Char => 2,
                };
                o.u8(5)
                    .u8(kind)
                    .i32(k.code)
                    .i32(k.native)
                    .u32(k.character.into())
                    .u32(k.unmodified.into())
                    .u32(k.modifiers);
            }
            ToHelper::Compose { text, cursor } => {
                o.u8(6).str(text).u32(*cursor);
            }
            ToHelper::Commit { text } => {
                o.u8(7).str(text);
            }
            ToHelper::CancelComposition => {
                o.u8(8);
            }
            ToHelper::Focus(on) => {
                o.u8(9).bool(*on);
            }
            ToHelper::Reply { id, ok, body } => {
                o.u8(10).u64(*id).bool(*ok).str(body);
            }
            ToHelper::Push { body } => {
                o.u8(11).str(body);
            }
            ToHelper::Release { slot } => {
                o.u8(12).u32(*slot);
            }
            ToHelper::Close => {
                o.u8(13);
            }
            ToHelper::PointerLock(on) => {
                o.u8(14).bool(*on);
            }
            ToHelper::Motion { dx, dy } => {
                o.u8(15).f32(*dx).f32(*dy);
            }
            ToHelper::LeaveFullscreen => {
                o.u8(16);
            }
            ToHelper::Seen(seen) => {
                o.u8(17).bool(*seen);
            }
            ToHelper::Finger {
                number,
                x,
                y,
                event,
            } => {
                let event = match event {
                    Touch::Down => 0,
                    Touch::Move => 1,
                    Touch::Up => 2,
                    Touch::Cancel => 3,
                };
                o.u8(19).u8(*number).f32(*x).f32(*y).u8(event);
            }
            ToHelper::Paste { text } => {
                o.u8(20).str(text);
            }
        }
        o.0
    }

    fn decode(bytes: &[u8]) -> io::Result<Self> {
        let mut i = In(bytes);
        let message = match i.u8()? {
            1 => {
                let origin = i.str()?;
                let src = i.str()?;
                let pass = match i.bool()? {
                    true => Some(Box::new(Pass {
                        name: i.str()?,
                        value: i.str()?,
                    })),
                    false => None,
                };
                let title = i.str()?;
                let count = i.u32()?;
                if count > 64 {
                    return Err(invalid("permissions"));
                }
                let permissions = (0..count).map(|_| i.str()).collect::<io::Result<_>>()?;
                let count = i.u32()?;
                if count > 64 {
                    return Err(invalid("embed hosts"));
                }
                let embed_hosts = (0..count).map(|_| i.str()).collect::<io::Result<_>>()?;
                ToHelper::Open(Open {
                    origin,
                    src,
                    pass,
                    title,
                    permissions,
                    embed_hosts,
                    locale: i.str()?,
                    volume: i.f32()?,
                    dock: i.bool()?,
                    files: i.bool()?,
                    gifs: i.bool()?,
                    downloads: i.str()?,
                    player: i.bool()?,
                })
            }
            2 => ToHelper::Resize {
                width: i.u32()?,
                height: i.u32()?,
                scale: i.f32()?,
            },
            3 => {
                let (x, y, modifiers) = (i.i32()?, i.i32()?, i.u32()?);
                let event = match i.u8()? {
                    0 => Pointer::Move,
                    1 => Pointer::Leave,
                    2 => Pointer::Down(read_button(i.u8()?)?, i.u32()?),
                    3 => Pointer::Up(read_button(i.u8()?)?, i.u32()?),
                    _ => return Err(invalid("pointer")),
                };
                ToHelper::Pointer {
                    x,
                    y,
                    event,
                    modifiers,
                }
            }
            4 => ToHelper::Wheel {
                x: i.i32()?,
                y: i.i32()?,
                dx: i.i32()?,
                dy: i.i32()?,
                modifiers: i.u32()?,
            },
            5 => {
                let kind = match i.u8()? {
                    0 => KeyKind::Down,
                    1 => KeyKind::Up,
                    2 => KeyKind::Char,
                    _ => return Err(invalid("key")),
                };
                ToHelper::Key(Key {
                    kind,
                    code: i.i32()?,
                    native: i.i32()?,
                    character: i.u32()? as u16,
                    unmodified: i.u32()? as u16,
                    modifiers: i.u32()?,
                })
            }
            6 => ToHelper::Compose {
                text: i.str()?,
                cursor: i.u32()?,
            },
            7 => ToHelper::Commit { text: i.str()? },
            8 => ToHelper::CancelComposition,
            9 => ToHelper::Focus(i.bool()?),
            10 => ToHelper::Reply {
                id: i.u64()?,
                ok: i.bool()?,
                body: i.str()?,
            },
            11 => ToHelper::Push { body: i.str()? },
            12 => ToHelper::Release { slot: i.u32()? },
            13 => ToHelper::Close,
            14 => ToHelper::PointerLock(i.bool()?),
            15 => ToHelper::Motion {
                dx: i.f32()?,
                dy: i.f32()?,
            },
            16 => ToHelper::LeaveFullscreen,
            17 => ToHelper::Seen(i.bool()?),
            18 => ToHelper::Start { apart: i.str()? },
            19 => ToHelper::Finger {
                number: i.u8()?,
                x: i.f32()?,
                y: i.f32()?,
                event: match i.u8()? {
                    0 => Touch::Down,
                    1 => Touch::Move,
                    2 => Touch::Up,
                    3 => Touch::Cancel,
                    _ => return Err(invalid("finger")),
                },
            },
            20 => ToHelper::Paste { text: i.str()? },
            _ => return Err(invalid("tag")),
        };
        i.end()?;
        Ok(message)
    }
}

impl Message for FromHelper {
    fn encode(&self) -> Vec<u8> {
        let mut o = Out::default();
        match self {
            FromHelper::Hello {
                protocol,
                engine,
                sandbox,
            } => {
                o.u8(1).u32(*protocol).str(engine).bool(*sandbox);
            }
            FromHelper::Frame {
                slot,
                width,
                height,
                dirty,
            } => {
                o.u8(2).u32(*slot).u32(*width).u32(*height).rect(*dirty);
            }
            FromHelper::Cursor(kind) => {
                o.u8(3).u32(*kind);
            }
            FromHelper::Bridge { id, body } => {
                o.u8(4).u64(*id).str(body);
            }
            FromHelper::Loaded { url, status, main } => {
                o.u8(5).str(url).i32(*status).bool(*main);
            }
            FromHelper::Failed { url, code, text } => {
                o.u8(6).str(url).i32(*code).str(text);
            }
            FromHelper::Response {
                url,
                status,
                headers,
            } => {
                o.u8(7).str(url).i32(*status).u32(headers.len() as u32);
                for (name, value) in headers {
                    o.str(name).str(value);
                }
            }
            FromHelper::Console {
                level,
                source,
                line,
                text,
            } => {
                o.u8(8).i32(*level).str(source).i32(*line).str(text);
            }
            FromHelper::AudioStart { rate, channels } => {
                o.u8(9).u32(*rate).u32(*channels);
            }
            FromHelper::Audio {
                pts,
                channels,
                samples,
            } => {
                o.u8(10).i64(*pts).u32(*channels).u32(samples.len() as u32);
                for s in samples {
                    o.f32(*s);
                }
            }
            FromHelper::AudioStop => {
                o.u8(11);
            }
            FromHelper::Download { url, name, mime } => {
                o.u8(12).str(url).str(name).str(mime);
            }
            FromHelper::Fullscreen(on) => {
                o.u8(13).bool(*on);
            }
            FromHelper::Denied { what, origin } => {
                o.u8(14).str(what).str(origin);
            }
            FromHelper::Refused { what, url } => {
                o.u8(15).str(what).str(url);
            }
            FromHelper::Crashed { status } => {
                o.u8(16).i32(*status);
            }
            FromHelper::Closed => {
                o.u8(17);
            }
            FromHelper::Downloaded { name, path } => {
                o.u8(18).str(name).str(path);
            }
            FromHelper::TakeFocus { next } => {
                o.u8(19).bool(*next);
            }
            FromHelper::PointerLock(on) => {
                o.u8(20).bool(*on);
            }
            FromHelper::Clipboard { text } => {
                o.u8(21).str(text);
            }
            FromHelper::Popup { url } => {
                o.u8(22).str(url);
            }
            FromHelper::Missed { url, status, code } => {
                o.u8(23).str(url).i32(*status).i32(*code);
            }
            FromHelper::Media { url, player, event } => {
                o.u8(24).str(url).u32(*player);
                match event {
                    Media::Plays => o.u8(0),
                    Media::Paused => o.u8(1),
                    Media::Ended => o.u8(2),
                    Media::Starved => o.u8(3),
                    Media::Fed => o.u8(4),
                    Media::Gone => o.u8(5),
                    Media::Failed(why) => {
                        o.u8(6).u32(why.len() as u32);
                        for (list, code) in why {
                            o.str(list).i32(*code);
                        }
                        &mut o
                    }
                };
            }
            FromHelper::Lost { url } => {
                o.u8(25).str(url);
            }
            FromHelper::Unplayable { code } => {
                o.u8(26).i32(*code);
            }
            FromHelper::List(at) => {
                o.u8(27).rect(*at);
            }
        }
        o.0
    }

    fn decode(bytes: &[u8]) -> io::Result<Self> {
        let mut i = In(bytes);
        let message = match i.u8()? {
            1 => FromHelper::Hello {
                protocol: i.u32()?,
                engine: i.str()?,
                sandbox: i.bool()?,
            },
            2 => FromHelper::Frame {
                slot: i.u32()?,
                width: i.u32()?,
                height: i.u32()?,
                dirty: i.rect()?,
            },
            3 => FromHelper::Cursor(i.u32()?),
            4 => FromHelper::Bridge {
                id: i.u64()?,
                body: i.str()?,
            },
            5 => FromHelper::Loaded {
                url: i.str()?,
                status: i.i32()?,
                main: i.bool()?,
            },
            6 => FromHelper::Failed {
                url: i.str()?,
                code: i.i32()?,
                text: i.str()?,
            },
            7 => {
                let url = i.str()?;
                let status = i.i32()?;
                let count = i.u32()?;
                if count > 512 {
                    return Err(invalid("headers"));
                }
                let headers = (0..count)
                    .map(|_| Ok((i.str()?, i.str()?)))
                    .collect::<io::Result<_>>()?;
                FromHelper::Response {
                    url,
                    status,
                    headers,
                }
            }
            8 => FromHelper::Console {
                level: i.i32()?,
                source: i.str()?,
                line: i.i32()?,
                text: i.str()?,
            },
            9 => FromHelper::AudioStart {
                rate: i.u32()?,
                channels: i.u32()?,
            },
            10 => {
                let pts = i.i64()?;
                let channels = i.u32()?;
                let count = i.u32()? as usize;
                let raw = i.bytes(count.checked_mul(4).ok_or_else(|| invalid("samples"))?)?;
                let samples = raw
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| f32::from_le_bytes(*c))
                    .collect();
                FromHelper::Audio {
                    pts,
                    channels,
                    samples,
                }
            }
            11 => FromHelper::AudioStop,
            12 => FromHelper::Download {
                url: i.str()?,
                name: i.str()?,
                mime: i.str()?,
            },
            13 => FromHelper::Fullscreen(i.bool()?),
            14 => FromHelper::Denied {
                what: i.str()?,
                origin: i.str()?,
            },
            15 => FromHelper::Refused {
                what: i.str()?,
                url: i.str()?,
            },
            16 => FromHelper::Crashed { status: i.i32()? },
            17 => FromHelper::Closed,
            18 => FromHelper::Downloaded {
                name: i.str()?,
                path: i.str()?,
            },
            19 => FromHelper::TakeFocus { next: i.bool()? },
            20 => FromHelper::PointerLock(i.bool()?),
            21 => FromHelper::Clipboard { text: i.str()? },
            22 => FromHelper::Popup { url: i.str()? },
            23 => FromHelper::Missed {
                url: i.str()?,
                status: i.i32()?,
                code: i.i32()?,
            },
            24 => FromHelper::Media {
                url: i.str()?,
                player: i.u32()?,
                event: match i.u8()? {
                    0 => Media::Plays,
                    1 => Media::Paused,
                    2 => Media::Ended,
                    3 => Media::Starved,
                    4 => Media::Fed,
                    5 => Media::Gone,
                    6 => {
                        let count = i.u32()?;
                        if count > MOST_STATUSES {
                            return Err(invalid("statuses"));
                        }
                        let why = (0..count).map(|_| Ok((i.str()?, i.i32()?)));
                        Media::Failed(why.collect::<io::Result<_>>()?)
                    }
                    _ => return Err(invalid("media")),
                },
            },
            25 => FromHelper::Lost { url: i.str()? },
            26 => FromHelper::Unplayable { code: i.i32()? },
            27 => FromHelper::List(i.rect()?),
            _ => return Err(invalid("tag")),
        };
        i.end()?;
        Ok(message)
    }
}

/// Writes one message with its length.
pub fn send(out: &mut impl Write, message: &impl Message) -> io::Result<()> {
    let body = message.encode();
    if body.len() > MAX_MESSAGE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "engine message too long",
        ));
    }
    let mut framed = Vec::with_capacity(4 + body.len());
    framed.extend_from_slice(&(body.len() as u32).to_le_bytes());
    framed.extend_from_slice(&body);
    out.write_all(&framed)?;
    out.flush()
}

/// Reads one message; `None` when the other side closed between messages.
pub fn receive<M: Message>(input: &mut impl Read) -> io::Result<Option<M>> {
    let mut len = [0; 4];
    match input.read_exact(&mut len) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let len = u32::from_le_bytes(len) as usize;
    if len == 0 || len > MAX_MESSAGE {
        return Err(invalid("length"));
    }
    let mut body = vec![0; len];
    input.read_exact(&mut body)?;
    M::decode(&body).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round<M: Message + PartialEq + std::fmt::Debug>(m: M) {
        let mut buf = Vec::new();
        send(&mut buf, &m).unwrap();
        let mut input = &buf[..];
        assert_eq!(receive::<M>(&mut input).unwrap(), Some(m));
        assert_eq!(receive::<M>(&mut input).unwrap(), None);
    }

    #[test]
    fn every_message_survives_the_wire() {
        round(ToHelper::Open(Open {
            origin: "https://chat.test".into(),
            src: "https://chat.test/_activity/k/index.html".into(),
            pass: None,
            title: "Orbita ą".into(),
            permissions: vec!["input.pointerLock".into()],
            embed_hosts: vec!["www.youtube-nocookie.com".into()],
            locale: "pl".into(),
            volume: 0.5,
            dock: true,
            files: false,
            gifs: true,
            downloads: "/home/a/Pobrane/Stellarr".into(),
            player: true,
        }));
        let own = Open {
            src: "https://a.act.test/index.html".into(),
            pass: Some(Box::new(Pass {
                name: "planted-name".into(),
                value: "planted-value".into(),
            })),
            ..Default::default()
        };
        let printed = format!("{own:?} {:?}", own.pass);
        assert!(!printed.contains("planted") && !printed.contains("act.test"));
        round(ToHelper::Open(own));
        round(ToHelper::Start {
            apart: "https://a.act.test".into(),
        });
        round(ToHelper::Resize {
            width: 1280,
            height: 720,
            scale: 1.5,
        });
        for event in [
            Pointer::Move,
            Pointer::Leave,
            Pointer::Down(Button::Right, 2),
            Pointer::Up(Button::Left, 1),
        ] {
            round(ToHelper::Pointer {
                x: -3,
                y: 9,
                event,
                modifiers: modifiers::SHIFT,
            });
        }
        round(ToHelper::Wheel {
            x: 1,
            y: 2,
            dx: 0,
            dy: -120,
            modifiers: 0,
        });
        round(ToHelper::Key(Key {
            kind: KeyKind::Char,
            code: 0x41,
            native: 38,
            character: 'ą' as u16,
            unmodified: 'a' as u16,
            modifiers: modifiers::ALT_GR,
        }));
        round(ToHelper::Compose {
            text: "にほ".into(),
            cursor: 2,
        });
        round(ToHelper::Commit {
            text: "日本".into(),
        });
        round(ToHelper::CancelComposition);
        round(ToHelper::Focus(true));
        round(ToHelper::Reply {
            id: 7,
            ok: false,
            body: "{}".into(),
        });
        round(ToHelper::Push {
            body: "{\"update\":{}}".into(),
        });
        round(ToHelper::Release { slot: 2 });
        round(ToHelper::Close);
        round(ToHelper::PointerLock(true));
        round(ToHelper::Motion { dx: -3.5, dy: 12.0 });
        round(ToHelper::LeaveFullscreen);
        round(ToHelper::Seen(false));
        round(ToHelper::Paste { text: "ź".into() });
        for event in [Touch::Down, Touch::Move, Touch::Up, Touch::Cancel] {
            round(ToHelper::Finger {
                number: 3,
                x: 10.25,
                y: -0.5,
                event,
            });
        }
        round(FromHelper::Hello {
            protocol: PROTOCOL,
            engine: "158".into(),
            sandbox: true,
        });
        round(FromHelper::Frame {
            slot: 1,
            width: 4,
            height: 3,
            dirty: Rect::new(0, 1, 2, 2),
        });
        round(FromHelper::Cursor(2));
        round(FromHelper::Bridge {
            id: 9,
            body: "{\"kind\":\"call\"}".into(),
        });
        round(FromHelper::Loaded {
            url: "u".into(),
            status: 200,
            main: true,
        });
        round(FromHelper::Failed {
            url: "u".into(),
            code: -3,
            text: "aborted".into(),
        });
        round(FromHelper::Response {
            url: "u".into(),
            status: 200,
            headers: vec![("content-security-policy".into(), "frame-ancestors x".into())],
        });
        round(FromHelper::Console {
            level: 2,
            source: "s".into(),
            line: 3,
            text: "t".into(),
        });
        round(FromHelper::AudioStart {
            rate: 48000,
            channels: 2,
        });
        round(FromHelper::Audio {
            pts: 5,
            channels: 2,
            samples: vec![0.25, -0.5],
        });
        round(FromHelper::AudioStop);
        round(FromHelper::Download {
            url: "blob:null/x".into(),
            name: "a.txt".into(),
            mime: "text/plain".into(),
        });
        round(FromHelper::Downloaded {
            name: "a (2).txt".into(),
            path: "/home/a/Pobrane/Stellarr/a (2).txt".into(),
        });
        round(FromHelper::TakeFocus { next: false });
        round(FromHelper::Fullscreen(true));
        round(FromHelper::Denied {
            what: "camera".into(),
            origin: "null".into(),
        });
        round(FromHelper::Refused {
            what: "popup".into(),
            url: "https://x".into(),
        });
        round(FromHelper::Crashed { status: 1 });
        round(FromHelper::Closed);
        round(FromHelper::PointerLock(false));
        round(FromHelper::Clipboard {
            text: "kopia ą".into(),
        });
        round(FromHelper::Popup {
            url: "https://www.youtube.com/watch?v=x".into(),
        });
        round(FromHelper::Missed {
            url: "https://x/y".into(),
            status: 403,
            code: 0,
        });
        for event in [
            Media::Plays,
            Media::Paused,
            Media::Ended,
            Media::Starved,
            Media::Fed,
            Media::Failed(vec![("PipelineStatus".into(), 3), ("X".into(), -1)]),
            Media::Gone,
        ] {
            round(FromHelper::Media {
                url: "u".into(),
                player: 2,
                event,
            });
        }
        round(FromHelper::Lost { url: "u".into() });
        round(FromHelper::Unplayable { code: 150 });
        round(FromHelper::List(Rect::new(1, 2, 3, 4)));
    }

    #[test]
    fn an_open_never_prints_its_address() {
        let open = ToHelper::Open(Open {
            origin: "https://chat.test".into(),
            src: "https://chat.test/_activity/secret-key/index.html".into(),
            title: "Orbita".into(),
            ..Default::default()
        });
        let printed = format!("{open:?}");
        assert!(printed.contains("chat.test") && !printed.contains("secret-key"));
    }

    #[test]
    fn broken_messages_are_refused() {
        let mut input: &[u8] = &[2, 0, 0, 0, 99, 0];
        assert!(receive::<ToHelper>(&mut input).is_err());
        let mut short: &[u8] = &[5, 0, 0, 0, 2, 0];
        assert!(receive::<ToHelper>(&mut short).is_err());
        let mut long: &[u8] = &[0xff, 0xff, 0xff, 0x7f];
        assert!(receive::<FromHelper>(&mut long).is_err());
    }

    #[test]
    fn rectangles_join_and_clamp() {
        let a = Rect::new(1, 1, 2, 2);
        assert_eq!(a.union(Rect::default()), a);
        assert_eq!(a.union(Rect::new(5, 0, 1, 1)), Rect::new(1, 0, 5, 3));
        assert_eq!(Rect::new(3, 3, 10, 10).clamp(5, 4), Rect::new(3, 3, 2, 1));
    }
}
