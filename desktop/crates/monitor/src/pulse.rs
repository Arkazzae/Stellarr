//! What the computer's other programs play, mixed. Each of their streams is
//! recorded by itself, by the server's own number for it, so that Stellarr's
//! is never among them: a call heard in a shared screen would come back to
//! the people in it. No device is recorded, neither a microphone nor what a
//! speaker plays as a whole.
use crate::mix::{CHANNELS, FRAME, Mix};
use libpulse_binding::{
    callbacks::ListResult,
    context::{self, subscribe::InterestMaskSet},
    def::BufferAttr,
    mainloop::standard::Mainloop,
    operation,
    proplist::{Proplist, properties},
    sample::{Format, Spec},
    stream::{self, FlagSet, PeekResult, Stream},
    time::MicroSeconds,
};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    io::{self, Write},
    rc::Rc,
    time::{Duration, Instant},
};

/// How long 960 pairs last at 48 kHz.
const EVERY: Duration = Duration::from_millis(20);
/// How long the server may take to let the helper in, and to answer.
const ANSWER: Duration = Duration::from_secs(5);
/// How the desktop client names itself to the server.
const OURS: &str = "online.stellarr.Stellarr";

/// A stream some program plays.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Source {
    input: u32,
    /// The device it plays on. Moved to another, it is recorded anew.
    sink: u32,
}

/// Whether the process is the desktop client or one it started, as the engine
/// that plays an activity's sound is.
fn ours(mut pid: u32, client: u32) -> bool {
    for _ in 0..32 {
        if pid == client {
            return true;
        }
        // "pid (name) state parent": the name may have spaces and brackets.
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        let parent = stat
            .rsplit_once(')')
            .and_then(|(_, rest)| rest.split_whitespace().nth(1)?.parse().ok());
        match parent {
            Some(parent) if parent > 1 => pid = parent,
            _ => return false,
        }
    }
    false
}

/// Whether a stream with these properties is another program's. One that only
/// hands on what others play, as effects and loopbacks do, would bring it a
/// second time, the call with it.
fn anothers(about: &Proplist, client: u32) -> bool {
    let is = |key: &str, value: &str| about.get_str(key).as_deref() == Some(value);
    let pid = about.get_str(properties::APPLICATION_PROCESS_ID);
    let pid = pid.and_then(|pid| pid.parse().ok());
    !(about.contains("node.link-group") == Some(true)
        || is(properties::APPLICATION_ID, OURS)
        || is(properties::APPLICATION_ID, "com.github.wwmm.easyeffects")
        || pid.is_some_and(|pid| ours(pid, client)))
}

fn turn(turning: &mut Mainloop, wait: Duration) -> Result<(), ()> {
    // Rounded up, so that the last wait does not end just short of it.
    let wait = MicroSeconds(wait.as_micros() as u64 + 1);
    turning.prepare(Some(wait)).map_err(|_| ())?;
    turning.poll().map_err(|_| ())?;
    turning.dispatch().map_err(|_| ())?;
    Ok(())
}

type Told = dyn FnMut(ListResult<&context::introspect::SinkInputInfo>);
/// A question about what plays now.
struct Survey {
    found: Rc<RefCell<Vec<Source>>>,
    failed: Rc<Cell<bool>>,
    asked: operation::Operation<Told>,
    since: Instant,
}
impl Survey {
    fn ask(ctx: &context::Context, client: u32) -> Self {
        let found = Rc::new(RefCell::new(Vec::new()));
        let failed = Rc::new(Cell::new(false));
        let (into, broke) = (found.clone(), failed.clone());
        let asked = ctx
            .introspect()
            .get_sink_input_info_list(move |said| match said {
                ListResult::Item(info) => {
                    // A module's own, as a loopback's, hands on what others play.
                    if info.owner_module.is_none() && anothers(&info.proplist, client) {
                        into.borrow_mut().push(Source {
                            input: info.index,
                            sink: info.sink,
                        });
                    }
                }
                ListResult::End => {}
                ListResult::Error => broke.set(true),
            });
        Self {
            found,
            failed,
            asked,
            since: Instant::now(),
        }
    }
}

/// Begins to record one program's stream.
fn record(ctx: &mut context::Context, from: Source) -> Option<Stream> {
    let spec = Spec {
        format: Format::F32le,
        rate: 48000,
        channels: CHANNELS as u8,
    };
    let piece = (FRAME * size_of::<f32>()) as u32;
    let mut about = Proplist::new()?;
    // Never another source in its place, as a microphone would be, once the
    // program has stopped playing. PulseAudio ends such a stream by itself.
    for key in [
        "node.dont-reconnect",
        "node.dont-fallback",
        "node.dont-move",
    ] {
        about.set_str(key, "true").ok()?;
    }
    let mut stream = Stream::new_with_proplist(ctx, "Screen audio", &spec, None, &mut about)?;
    stream.set_monitor_stream(from.input).ok()?;
    let attr = BufferAttr {
        maxlength: piece * 6,
        tlength: u32::MAX,
        prebuf: u32::MAX,
        minreq: u32::MAX,
        fragsize: piece / 2,
    };
    let flags = FlagSet::DONT_MOVE | FlagSet::ADJUST_LATENCY;
    stream.connect_record(None, Some(&attr), flags).ok()?;
    Some(stream)
}

/// Hands what one program played to `mix`. False once its stream is over.
fn take(stream: &mut Stream, from: Source, mix: &mut Mix) -> bool {
    match stream.get_state() {
        stream::State::Ready => {}
        state => return state.is_good(),
    }
    while stream.readable_size().is_some_and(|bytes| bytes > 0) {
        match stream.peek() {
            Ok(PeekResult::Data(bytes)) => {
                let samples = bytes.as_chunks::<4>().0.iter();
                mix.give(from.input, samples.map(|&x| f32::from_le_bytes(x)));
            }
            Ok(PeekResult::Hole(_)) => {}
            Ok(PeekResult::Empty) => break,
            Err(_) => return false,
        }
        if stream.discard().is_err() {
            return false;
        }
    }
    true
}

pub fn run() -> Result<(), ()> {
    let client = std::os::unix::process::parent_id();
    let mut turning = Mainloop::new().ok_or(())?;
    let mut ctx = context::Context::new(&turning, "Stellarr").ok_or(())?;
    ctx.connect(None, context::FlagSet::NOAUTOSPAWN, None)
        .map_err(|_| ())?;
    let began = Instant::now();
    while ctx.get_state() != context::State::Ready {
        if !ctx.get_state().is_good() || began.elapsed() >= ANSWER {
            return Err(());
        }
        turn(&mut turning, EVERY)?;
    }
    let stirred = Rc::new(Cell::new(true));
    let told = stirred.clone();
    ctx.set_subscribe_callback(Some(Box::new(move |_, _, _| told.set(true))));
    let _subscribed = ctx.subscribe(InterestMaskSet::SINK_INPUT, |_| ());

    let mut survey: Option<Survey> = None;
    let mut streams: BTreeMap<Source, Stream> = BTreeMap::new();
    let mut mix = Mix::default();
    let mut out = io::stdout().lock();
    let mut due = Instant::now() + EVERY;
    loop {
        turn(&mut turning, due.saturating_duration_since(Instant::now()))?;
        if !ctx.get_state().is_good() {
            return Err(());
        }
        if survey.is_none() && stirred.take() {
            survey = Some(Survey::ask(&ctx, client));
        }
        if let Some(asked) = survey.take_if(|s| s.asked.get_state() != operation::State::Running) {
            if asked.failed.get() {
                return Err(());
            }
            let now = asked.found.take();
            streams.retain(|from, stream| {
                let stays = now.contains(from);
                if !stays {
                    let _ = stream.disconnect();
                    mix.end(from.input);
                }
                stays
            });
            for from in now {
                if !streams.contains_key(&from)
                    && let Some(stream) = record(&mut ctx, from)
                {
                    streams.insert(from, stream);
                }
            }
        } else if survey.as_ref().is_some_and(|s| s.since.elapsed() >= ANSWER) {
            return Err(());
        }
        streams.retain(|from, stream| {
            let goes_on = take(stream, *from, &mut mix);
            if !goes_on {
                mix.end(from.input);
            }
            goes_on
        });
        let now = Instant::now();
        // Held up for long, as by a sleeping computer, it begins afresh.
        if now.duration_since(due.min(now)) > 10 * EVERY {
            due = now;
        }
        while due <= now {
            due += EVERY;
            if let Some(frame) = mix.next() {
                let bytes: Vec<u8> = frame.iter().flat_map(|x| x.to_le_bytes()).collect();
                out.write_all(&bytes).map_err(|_| ())?;
                out.flush().map_err(|_| ())?;
            }
        }
    }
}
