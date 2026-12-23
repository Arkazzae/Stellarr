//! A ring of samples between one writer and one reader that never locks or
//! waits, as a device callback needs. Samples sit in atomics as their bits,
//! so nothing here is `unsafe`. The writer fills slots, then publishes how
//! far it got with release; the reader learns that with acquire, reads the
//! slots, then hands them back the same way. Each half owns its own end,
//! so the ring cannot be shared any other way.
use std::sync::{
    Arc,
    atomic::{AtomicU32, AtomicUsize, Ordering},
};

struct Shared {
    slots: Box<[AtomicU32]>,
    /// The capacity less one, a power of two less one.
    mask: usize,
    /// Samples ever written and ever read; they run on and wrap.
    written: AtomicUsize,
    read: AtomicUsize,
}

/// A ring holding at least `capacity` samples, as its writing and reading halves.
pub(in crate::voice) fn ring(capacity: usize) -> (Writer, Reader) {
    let capacity = capacity.max(2).next_power_of_two();
    let shared = Arc::new(Shared {
        slots: (0..capacity).map(|_| AtomicU32::new(0)).collect(),
        mask: capacity - 1,
        written: AtomicUsize::new(0),
        read: AtomicUsize::new(0),
    });
    (
        Writer {
            shared: shared.clone(),
            written: 0,
        },
        Reader { shared, read: 0 },
    )
}

pub(in crate::voice) struct Writer {
    shared: Arc<Shared>,
    written: usize,
}

impl Writer {
    pub fn capacity(&self) -> usize {
        self.shared.slots.len()
    }
    /// Whether the reading half is still there.
    #[cfg(test)]
    pub fn is_read(&self) -> bool {
        Arc::strong_count(&self.shared) > 1
    }
    /// Samples ever read.
    #[cfg(test)]
    pub fn taken(&self) -> usize {
        self.shared.read.load(Ordering::Acquire)
    }
    /// Samples written and not read yet.
    pub fn queued(&self) -> usize {
        self.written
            .wrapping_sub(self.shared.read.load(Ordering::Acquire))
    }
    /// Writes what fits of `samples`, returning how many did.
    pub fn write(&mut self, samples: &[f32]) -> usize {
        let n = samples.len().min(self.capacity() - self.queued());
        for (i, s) in samples[..n].iter().enumerate() {
            let slot = self.written.wrapping_add(i) & self.shared.mask;
            self.shared.slots[slot].store(s.to_bits(), Ordering::Relaxed);
        }
        self.written = self.written.wrapping_add(n);
        self.shared.written.store(self.written, Ordering::Release);
        n
    }
}

pub(in crate::voice) struct Reader {
    shared: Arc<Shared>,
    read: usize,
}

impl Reader {
    /// Samples waiting to be read.
    pub fn available(&self) -> usize {
        self.shared
            .written
            .load(Ordering::Acquire)
            .wrapping_sub(self.read)
    }
    /// Hands up to `most` waiting samples to `each` in order, returning how
    /// many it handed.
    pub fn read(&mut self, most: usize, mut each: impl FnMut(f32)) -> usize {
        let n = most.min(self.available());
        for i in 0..n {
            let slot = self.read.wrapping_add(i) & self.shared.mask;
            each(f32::from_bits(
                self.shared.slots[slot].load(Ordering::Relaxed),
            ));
        }
        self.read = self.read.wrapping_add(n);
        self.shared.read.store(self.read, Ordering::Release);
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_holds_what_fits_and_gives_it_back_in_order() {
        let (mut writer, mut reader) = ring(3);
        assert_eq!(writer.capacity(), 4);
        assert_eq!(writer.write(&[1., 2., 3., 4., 5.]), 4);
        assert_eq!((writer.queued(), reader.available()), (4, 4));
        let mut got = vec![];
        assert_eq!(reader.read(3, |s| got.push(s)), 3);
        assert_eq!(writer.write(&[6., 7., 8.]), 3);
        assert_eq!(reader.read(10, |s| got.push(s)), 4);
        assert_eq!(got, [1., 2., 3., 4., 6., 7., 8.]);
        assert_eq!((writer.queued(), reader.available()), (0, 0));
    }

    // One thread writes a counting sequence in uneven pieces through a small
    // ring while another reads it in other pieces: every sample comes out
    // once, in order, across many thousands of wraps.
    #[test]
    fn two_threads_pass_millions_of_samples_without_loss_or_reordering() {
        const TOTAL: u32 = 4_000_000;
        let (mut writer, mut reader) = ring(1024);
        let writing = std::thread::spawn(move || {
            let mut next = 0u32;
            let mut piece = [0f32; 97];
            let mut size = 1;
            while next < TOTAL {
                size = size % 97 + 1;
                let n = size.min((TOTAL - next) as usize);
                for (i, s) in piece[..n].iter_mut().enumerate() {
                    // Exact in an f32 below 2^24.
                    *s = ((next + i as u32) % (1 << 24)) as f32;
                }
                let mut done = 0;
                while done < n {
                    let wrote = writer.write(&piece[done..n]);
                    if wrote == 0 {
                        std::thread::yield_now();
                    }
                    done += wrote;
                }
                next += n as u32;
            }
        });
        let mut expected = 0u32;
        let mut size = 1;
        while expected < TOTAL {
            size = size % 131 + 1;
            let got = reader.read(size, |s| {
                assert_eq!(s, (expected % (1 << 24)) as f32, "sample {expected}");
                expected += 1;
            });
            if got == 0 {
                std::thread::yield_now();
            }
        }
        writing.join().unwrap();
        assert_eq!(reader.available(), 0);
    }
}
