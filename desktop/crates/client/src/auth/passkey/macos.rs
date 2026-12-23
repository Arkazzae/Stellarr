//! USB security keys through IOKit. The system lends an app its own passkeys
//! only with a signature this one lacks, but any app may speak to a key: the
//! part of it that does FIDO is no keyboard, so macOS asks for no leave.
use super::{
    ctap::{self, Lost, Wire},
    *,
};
use objc2_core_foundation::{
    CFDictionary, CFIndex, CFNumber, CFRetained, CFRunLoop, CFRunLoopRunResult, CFString,
};
use objc2_io_kit::{
    IOHIDDevice, IOHIDManager, IOHIDReportType, IORegistryEntryGetRegistryEntryID, IOReturn,
    kIOReturnExclusiveAccess, kIOReturnSuccess,
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    ffi::c_void,
    ptr::{NonNull, null_mut},
};

/// FIDO's page among the kinds of device, and its one use there.
const PAGE: (&str, i32) = ("DeviceUsagePage", 0xf1d0);
const USE: (&str, i32) = ("DeviceUsage", 1);
/// Only this part of the run loop turns while a key is waited for.
const MODE: &str = "online.stellarr.security-key";
/// More reports than any answer has; what comes on top is nobody's answer.
const MOST: usize = 512;

/// What the system said of a key since the last look.
#[derive(Default)]
struct Told {
    reports: RefCell<VecDeque<[u8; 64]>>,
    gone: Cell<bool>,
}
/// A key opened on this thread, whose run loop brings its reports.
struct Usb {
    device: CFRetained<IOHIDDevice>,
    run_loop: CFRetained<CFRunLoop>,
    mode: CFRetained<CFString>,
    number: u64,
    /// Where the system leaves a report, and what it is told to tell. Both
    /// are boxes given away until the drop, as it keeps their addresses.
    report: NonNull<[u8; 64]>,
    told: NonNull<Told>,
    /// Why it cannot be used, for it may be the key that was meant.
    shut: Option<Lost>,
}

unsafe extern "C-unwind" fn heard(
    told: *mut c_void,
    result: IOReturn,
    _: *mut c_void,
    _: IOHIDReportType,
    _: u32,
    report: NonNull<u8>,
    length: CFIndex,
) {
    // SAFETY: `told` is the key's, and it lives until after the system was
    // told to call no more. The system hands over `length` bytes.
    let (told, report) = unsafe {
        let length = usize::try_from(length).unwrap_or_default();
        let report = std::slice::from_raw_parts(report.as_ptr(), length);
        (&*told.cast::<Told>(), report)
    };
    let mut reports = told.reports.borrow_mut();
    if result == kIOReturnSuccess
        && reports.len() < MOST
        && let Ok(report) = report.try_into()
    {
        reports.push_back(report);
    }
}
unsafe extern "C-unwind" fn removed(told: *mut c_void, _: IOReturn, _: *mut c_void) {
    // SAFETY: as in `heard`.
    unsafe { &*told.cast::<Told>() }.gone.set(true);
}

impl Usb {
    fn new(device: CFRetained<IOHIDDevice>) -> Option<Self> {
        let mut number = 0;
        // SAFETY: the device's own service, and room for the answer.
        let named = unsafe { IORegistryEntryGetRegistryEntryID(device.service(), &mut number) };
        if named != kIOReturnSuccess {
            return None;
        }
        let size = |name| {
            let size = device.property(&CFString::from_static_str(name))?;
            size.downcast::<CFNumber>().ok()?.as_i32()
        };
        let sizes = ["MaxInputReportSize", "MaxOutputReportSize"].map(size);
        let shut = if sizes != [Some(64); 2] {
            Some(Lost::Old)
        } else {
            // Without taking it from the others: a browser may have it open.
            let opened = device.open(0);
            let busy = opened == kIOReturnExclusiveAccess as IOReturn;
            let wrong = if busy { Lost::Busy } else { Lost::Broken };
            (opened != kIOReturnSuccess).then_some(wrong)
        };
        let key = Self {
            run_loop: CFRunLoop::current()?,
            mode: CFString::from_static_str(MODE),
            number,
            report: NonNull::from(Box::leak(Box::new([0; 64]))),
            told: NonNull::from(Box::leak(Box::default())),
            shut,
            device,
        };
        if shut.is_none() {
            let told = key.told.as_ptr().cast();
            // SAFETY: both addresses hold until `drop` takes them back.
            unsafe {
                key.device
                    .register_input_report_callback(key.report.cast(), 64, Some(heard), told);
                key.device.register_removal_callback(Some(removed), told);
                key.device.schedule_with_run_loop(&key.run_loop, &key.mode);
            }
        }
        Some(key)
    }
    fn told(&self) -> &Told {
        // SAFETY: given away in `new`, taken back in `drop`, and only ever
        // shared in between, on this one thread.
        unsafe { self.told.as_ref() }
    }
    fn there(&self) -> Result<(), Lost> {
        match self.shut {
            Some(lost) => Err(lost),
            None if self.told().gone.get() => Err(Lost::Gone),
            None => Ok(()),
        }
    }
}
impl Drop for Usb {
    fn drop(&mut self) {
        // SAFETY: once the callbacks are gone and the run loop has let the
        // device go, the system holds neither address, so both boxes come
        // back to be freed.
        unsafe {
            if self.shut.is_none() {
                self.device.register_input_report_callback(
                    self.report.cast(),
                    64,
                    None,
                    null_mut(),
                );
                self.device.register_removal_callback(None, null_mut());
                self.device
                    .unschedule_from_run_loop(&self.run_loop, &self.mode);
                self.device.close(0);
            }
            drop(Box::from_raw(self.report.as_ptr()));
            drop(Box::from_raw(self.told.as_ptr()));
        }
    }
}
impl Wire for Usb {
    fn id(&self) -> u64 {
        self.number
    }
    fn send(&mut self, report: &[u8; 64]) -> Result<(), Lost> {
        self.there()?;
        // SAFETY: the system reads the 64 bytes before it returns.
        let sent = unsafe {
            let report = NonNull::from(report).cast();
            self.device
                .set_report(IOHIDReportType::Output, 0, report, 64)
        };
        // One that takes no report any more is as good as pulled out.
        (sent == kIOReturnSuccess).then_some(()).ok_or(Lost::Gone)
    }
    fn take(&mut self, wait: Duration) -> Result<Option<[u8; 64]>, Lost> {
        let until = Instant::now() + wait;
        loop {
            if let Some(report) = self.told().reports.borrow_mut().pop_front() {
                return Ok(Some(report));
            }
            self.there()?;
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            // Brings the reports of every key of this ceremony, each to its own.
            let turned = CFRunLoop::run_in_mode(Some(&self.mode), left.as_secs_f64(), true);
            if turned == CFRunLoopRunResult::Finished {
                // Nothing to turn for, so it would not wait either.
                std::thread::sleep(left.min(Duration::from_millis(5)));
            }
        }
    }
}

/// The keys plugged in now.
fn keys() -> Vec<Box<dyn Wire>> {
    let manager = IOHIDManager::new(None, 0);
    let names = [PAGE.0, USE.0].map(CFString::from_static_str);
    let numbers = [PAGE.1, USE.1].map(CFNumber::new_i32);
    let wanted =
        CFDictionary::from_slices(&[&*names[0], &*names[1]], &[&*numbers[0], &*numbers[1]]);
    // SAFETY: a dictionary of names to numbers, as the call takes it.
    unsafe { manager.set_device_matching(Some(wanted.as_opaque())) };
    let Some(all) = manager.devices() else {
        return Vec::new();
    };
    let mut found = vec![std::ptr::null(); usize::try_from(all.count()).unwrap_or_default()];
    // SAFETY: there is room for as many as it counts, and each is a device,
    // held by the set while it is retained here.
    let devices = unsafe {
        all.values(found.as_mut_ptr());
        let device = |at: &*const c_void| NonNull::new(at.cast_mut().cast::<IOHIDDevice>());
        let held = found.iter().filter_map(device);
        held.map(|device| CFRetained::retain(device))
            .collect::<Vec<_>>()
    };
    let wire = |device: CFRetained<IOHIDDevice>| {
        // A device of its own, which outlives the manager and is opened and
        // closed for this ceremony alone.
        let device = IOHIDDevice::new(None, device.service())?;
        Some(Box::new(Usb::new(device)?) as Box<dyn Wire>)
    };
    devices.into_iter().filter_map(wire).collect()
}

pub(super) fn perform(
    options: &Options,
    pin: &Secret,
    consent: Option<u64>,
    watch: &Watch,
) -> Result<Value, Fail> {
    let _work = at_work::AtWork::new(watch);
    ctap::run(keys(), options, pin, consent, watch)
}

/// Looks for keys as a sign-in does. One plugged into this Mac is left alone:
/// it would blink.
#[test]
fn without_a_key_the_person_is_told_to_plug_one_in() {
    if !keys().is_empty() {
        return;
    }
    let options = Options {
        rp: "chat.example".into(),
        client: Vec::new(),
        ids: Vec::new(),
        user: None,
        timeout: 60_000,
    };
    let watch = Watch {
        stop: Arc::default(),
        until: Instant::now() + Duration::from_secs(60),
    };
    let none = perform(&options, &Secret::new("2580".into()), None, &watch);
    assert_eq!(none, Err(Fail::Mend(ctap::NO_KEY)));
}
