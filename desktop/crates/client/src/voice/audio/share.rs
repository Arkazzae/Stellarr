//! A separate, explicitly authorized output-monitor stream. Never resolve a
//! microphone, inherit the voice input queue, or retry on device changes.
use super::*;
use crate::voice::video::Permit;
use std::thread;

pub(in crate::voice) struct Share {
    encoder: opus::Encoder,
    samples: Samples,
    failed: Flag,
    sealed: bool,
}

impl Share {
    pub fn start(permit: Arc<Permit>) -> ResultWire<Self> {
        if !permit.system || permit.local || permit.revoked() {
            return Err(DEVICE);
        }
        let encoder = opus::Encoder::new(48000, opus::Channels::Mono, opus::Application::Audio)
            .map_err(|_| DEVICE)?;
        let samples = queue();
        let failed = Flag::default();
        let pcm = samples.clone();
        let status = failed.clone();
        thread::Builder::new()
            .name("screen-audio".into())
            .spawn(move || {
                if run(&permit, pcm, status.clone()).is_err() {
                    status.store(true, Ordering::Release);
                    permit.stop();
                }
            })
            .map_err(|_| DEVICE)?;
        Ok(Self {
            encoder,
            samples,
            failed,
            sealed: false,
        })
    }
    /// The next 20 ms, asked for as often. In an encrypted call, `sealed`,
    /// neither its size nor its time tells what plays, as on the web: silence
    /// goes out while the system gives nothing, as when nothing plays.
    pub fn packet(&mut self, permit: &Permit, sealed: bool) -> ResultWire<Option<Vec<u8>>> {
        if !permit.system || permit.revoked() || self.failed.load(Ordering::Acquire) {
            return Err(DEVICE);
        }
        if sealed != self.sealed {
            self.encoder.set_vbr(!sealed).map_err(|_| DEVICE)?;
            self.sealed = sealed;
        }
        let mut frame = [0.; N];
        let mut q = self.samples.lock().unwrap();
        if q.len() >= N {
            for (out, sample) in frame.iter_mut().zip(q.drain(..N)) {
                *out = sample;
            }
        } else if !sealed {
            return Ok(None);
        }
        drop(q);
        let packet = self
            .encoder
            .encode_vec_float(&frame, 1000)
            .map_err(|_| DEVICE)?;
        if permit.revoked() {
            return Err(DEVICE);
        }
        Ok(Some(packet))
    }
}

#[cfg(windows)]
fn run(permit: &Permit, samples: Samples, failed: Flag) -> ResultWire<()> {
    if permit.revoked() {
        return Err(DEVICE);
    }
    // CPAL WASAPI explicitly sets AUDCLNT_STREAMFLAGS_LOOPBACK when
    // building an input stream on a render endpoint. Require output config.
    let output = cpal::default_host().default_output_device().ok_or(DEVICE)?;
    let config = output.default_output_config().map_err(|_| DEVICE)?;
    if permit.revoked() {
        return Err(DEVICE);
    }
    // The microphone's source, on the render endpoint: what plays, mixed
    // down to one channel at 48 kHz. Its stream stays on this thread, which
    // closes it as it ends.
    let held = super::opener::Held::none();
    let (_stream, mut source) =
        super::source::Source::open(output, config, failed.clone(), &Flag::default(), held)?;
    while !permit.revoked() {
        if failed.load(Ordering::Acquire) {
            return Err(DEVICE);
        }
        let ring = source.frames();
        if ring.available() > 0 {
            let mut q = samples.lock().unwrap();
            ring.read(usize::MAX, |sample| q.push_back(sample));
            let late = q.len().saturating_sub(N * 5);
            q.drain(..late);
        }
        thread::sleep(std::time::Duration::from_millis(5));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn run(permit: &Permit, samples: Samples, _failed: Flag) -> ResultWire<()> {
    use std::io::Read;
    let mut pipe = permit.loopback()?;
    let mut frame = [0u8; N * 4];
    while !permit.revoked() {
        pipe.read_exact(&mut frame).map_err(|_| DEVICE)?;
        let mut q = samples.lock().unwrap();
        while q.len() > N * 5 {
            q.pop_front();
        }
        q.extend(
            frame
                .as_chunks::<4>()
                .0
                .iter()
                .map(|bytes| f32::from_le_bytes(*bytes)),
        );
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn run(_: &Permit, _: Samples, _: Flag) -> ResultWire<()> {
    Err(DEVICE)
}

#[test]
fn muted_monitor_never_opens_and_stop_discards_buffered_audio() {
    assert!(Share::start(Default::default()).is_err());
    let permit = Permit::publish(true);
    permit.stop();
    let mut share = Share {
        encoder: opus::Encoder::new(48000, opus::Channels::Mono, opus::Application::Audio).unwrap(),
        samples: queue(),
        failed: Default::default(),
        sealed: false,
    };
    share.samples.lock().unwrap().extend([0.; N]);
    assert!(share.packet(&permit, false).is_err());
    assert!(Share::start(Arc::new(permit)).is_err());
}

#[test]
fn a_shared_sound_in_an_encrypted_call_looks_the_same_whatever_plays() {
    let permit = Permit::publish(true);
    let mut share = Share {
        encoder: opus::Encoder::new(48000, opus::Channels::Mono, opus::Application::Audio).unwrap(),
        samples: queue(),
        failed: Default::default(),
        sealed: false,
    };
    // Music for a second, then nothing comes from the system.
    let mut sizes = |sealed: bool| {
        (0..100)
            .map(|i| {
                if i < 50 {
                    let tone = |j: usize| ((i * N + j) as f32 * 0.05).sin() * 0.3;
                    share.samples.lock().unwrap().extend((0..N).map(tone));
                }
                (share.packet(&permit, sealed).unwrap()).map(|packet| packet.len())
            })
            .collect::<Vec<_>>()
    };
    assert!(sizes(false)[50..].iter().all(Option::is_none));
    let sealed = sizes(true);
    assert!(sealed[0].is_some() && sealed.iter().all(|size| *size == sealed[0]));
}
