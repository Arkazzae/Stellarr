//! Local hardware tests never use the negotiated peer's queues.
use super::*;
use crate::voice::{Controller, devices::Choices};
use std::sync::atomic::AtomicU8;
use std::time::{Duration, Instant};
#[derive(Debug)]
pub(in crate::voice) struct Probe {
    stop: Flag,
    meter: Arc<AtomicU8>,
    input: bool,
    job: std::thread::JoinHandle<ResultWire<()>>,
}
impl Drop for Probe {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}
impl Controller {
    pub fn stop_probe(&mut self) {
        self.probe = None;
    }
    pub fn poll_probe(&mut self) -> bool {
        if self.scan.as_ref().is_some_and(|job| job.is_finished()) {
            self.choices = self.scan.take().unwrap().join().ok();
        }
        self.scan.is_some() || self.probe.as_ref().is_some_and(|p| !p.job.is_finished())
    }
    pub fn probe_status(&self) -> String {
        let Some(p) = &self.probe else {
            return crate::tr!(
                "Test lokalny · bez wysyłania",
                "Local test · no transmission",
                "Lokaler Test · ohne Übertragung"
            )
            .into();
        };
        let value = p.meter.load(Ordering::Acquire);
        if value == 255 {
            return crate::tr!(
                "Brak dostępu do urządzenia",
                "Device access denied",
                "Gerätezugriff verweigert"
            )
            .into();
        }
        if p.input {
            format!(
                "{} · {}%",
                if p.job.is_finished() {
                    crate::tr!("Szczyt", "Peak", "Spitze")
                } else {
                    crate::tr!("Mikrofon aktywny", "Mic active", "Mikrofon aktiv")
                },
                value
            )
        } else if p.job.is_finished() {
            crate::tr!("Koniec testu", "Test finished", "Test beendet").into()
        } else {
            crate::tr!("Test głośników", "Speaker test", "Lautsprechertest").into()
        }
    }
    pub fn scan_local(&mut self) {
        if self.current.is_none() && self.scan.is_none() && !self.tx.is_closed() {
            self.scan = std::thread::Builder::new().spawn(Choices::scan).ok();
        }
    }
    pub fn test_device(&mut self, input: bool) {
        if self.current.is_some() || self.tx.is_closed() {
            return;
        }
        self.stop_probe();
        let routes = self.routes.clone();
        let meter = Arc::new(AtomicU8::default());
        let stop = Flag::default();
        let cancel = stop.clone();
        let status = meter.clone();
        let job = std::thread::Builder::new().spawn(move || {
            let result = (|| {
                if cancel.load(Ordering::Acquire) {
                    return Ok(());
                }
                let samples = queue();
                let failed = Flag::default();
                let _stream = start(
                    routes.selected[usize::from(!input)].as_deref(),
                    input,
                    samples.clone(),
                    failed.clone(),
                )?;
                let start = Instant::now();
                let mut seed = 77u32;
                let gain = 10f32.powf(routes.tuning.input_gain_db as f32 / 20.);
                while !cancel.load(Ordering::Acquire)
                    && start.elapsed() < Duration::from_millis(if input { 5000 } else { 600 })
                {
                    if failed.load(Ordering::Acquire) {
                        return Err(DEVICE);
                    }
                    {
                        let mut q = samples.lock().unwrap();
                        if input {
                            let peak = q.drain(..).map(f32::abs).fold(0., f32::max);
                            status
                                .fetch_max((peak * gain * 100.).min(100.) as u8, Ordering::Release);
                        } else if q.len() < N {
                            for _ in 0..N {
                                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                                q.push_back(
                                    seed as i32 as f32 * 1e-13 * routes.tuning.output_volume as f32,
                                );
                            }
                        }
                    }
                    std::thread::sleep(Duration::from_millis(8));
                }
                Ok(())
            })();
            if result.is_err() {
                status.store(255, Ordering::Release);
            }
            result
        });
        if let Ok(job) = job {
            self.probe = Some(Probe {
                stop,
                meter,
                input,
                job,
            })
        }
    }
}
