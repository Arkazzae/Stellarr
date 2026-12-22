use libpulse_binding::{
    callbacks::ListResult,
    context,
    def::BufferAttr,
    mainloop::standard::{IterateResult, Mainloop},
    operation,
    sample::{Format, Spec},
    stream::{self, FlagSet, PeekResult, Stream},
};
use std::{
    cell::{Cell, RefCell},
    io::{self, Write},
    rc::Rc,
    time::{Duration, Instant},
};

fn step(loop_: &mut Mainloop, deadline: Instant) -> Result<(), ()> {
    if Instant::now() >= deadline || !matches!(loop_.iterate(false), IterateResult::Success(_)) {
        return Err(());
    }
    std::thread::sleep(Duration::from_millis(2));
    Ok(())
}

pub fn run() -> Result<(), ()> {
    let mut loop_ = Mainloop::new().ok_or(())?;
    let mut ctx = context::Context::new(&loop_, "Stellarr").ok_or(())?;
    ctx.connect(None, context::FlagSet::NOAUTOSPAWN, None)
        .map_err(|_| ())?;
    let deadline = Instant::now() + Duration::from_secs(5);
    while ctx.get_state() != context::State::Ready {
        if !ctx.get_state().is_good() {
            return Err(());
        }
        step(&mut loop_, deadline)?;
    }
    // Resolve the *output* sink and its dedicated monitor. Never ask for
    // the default input source or trust a ".monitor" suffix.
    let sink = Rc::new(RefCell::new(None));
    let found = sink.clone();
    let op = ctx
        .introspect()
        .get_sink_info_by_name("@DEFAULT_SINK@", move |result| {
            if let ListResult::Item(info) = result
                && let Some(name) = &info.monitor_source_name
            {
                found.replace(Some((info.index, info.monitor_source, name.to_string())));
            }
        });
    while op.get_state() == operation::State::Running {
        step(&mut loop_, deadline)?;
    }
    let (output, monitor, name) = sink.take().ok_or(())?;
    if monitor == u32::MAX || output == u32::MAX || name.is_empty() {
        return Err(());
    }
    let verified = Rc::new(Cell::new(false));
    let matched = verified.clone();
    let op = ctx
        .introspect()
        .get_source_info_by_index(monitor, move |result| {
            if let ListResult::Item(info) = result {
                matched.set(info.index == monitor && info.monitor_of_sink == Some(output));
            }
        });
    while op.get_state() == operation::State::Running {
        step(&mut loop_, deadline)?;
    }
    if !verified.get() {
        return Err(());
    }
    let spec = Spec {
        format: Format::F32le,
        rate: 48000,
        // The left and the right, whatever the output has: a mono one gives
        // both the same.
        channels: 2,
    };
    // 20 ms of both.
    let frame = 2 * 4 * 960;
    let mut capture = Stream::new(&mut ctx, "Screen audio", &spec, None).ok_or(())?;
    let attr = BufferAttr {
        maxlength: frame * 6,
        tlength: u32::MAX,
        prebuf: u32::MAX,
        minreq: u32::MAX,
        fragsize: frame,
    };
    capture
        .connect_record(
            Some(&name),
            Some(&attr),
            FlagSet::DONT_MOVE | FlagSet::START_CORKED | FlagSet::ADJUST_LATENCY,
        )
        .map_err(|_| ())?;
    while capture.get_state() != stream::State::Ready {
        if !capture.get_state().is_good() {
            return Err(());
        }
        step(&mut loop_, deadline)?;
    }
    let valid = |s: &Stream| {
        s.get_state() == stream::State::Ready
            && s.get_device_index() == Some(monitor)
            && s.get_device_name().as_deref() == Some(&name)
    };
    if !valid(&capture) {
        return Err(());
    }
    let _uncork = capture.uncork(None);
    let mut out = io::stdout().lock();
    loop {
        if !matches!(loop_.iterate(true), IterateResult::Success(_)) || !valid(&capture) {
            return Err(());
        }
        while capture.readable_size().ok_or(())? > 0 {
            match capture.peek().map_err(|_| ())? {
                PeekResult::Empty => break,
                PeekResult::Hole(_) => {}
                PeekResult::Data(bytes) => {
                    out.write_all(bytes).map_err(|_| ())?;
                    out.flush().map_err(|_| ())?;
                }
            }
            capture.discard().map_err(|_| ())?;
        }
    }
}
