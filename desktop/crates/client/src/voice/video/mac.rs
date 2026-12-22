//! Cameras and screens on macOS, straight from AVFoundation and
//! ScreenCaptureKit. FFmpeg's own input for both cannot tell a refusal from
//! a wait, nor that a camera was unplugged, and takes no single window.
use super::{feed::*, profile::Profile, *};
use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchQueueAttr, DispatchRetained};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_core_foundation::{CFArray, CFDictionary, CFRetained, CFString, CGRect};
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRowOfPlane,
    CVPixelBufferGetHeight, CVPixelBufferGetHeightOfPlane, CVPixelBufferGetPixelFormatType,
    CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress, kCVImageBufferYCbCrMatrix_ITU_R_709_2,
    kCVImageBufferYCbCrMatrixKey, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange as NV12,
};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSString};
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) mod camera;
pub(in crate::voice) mod screen;

/// A queue of ours, on which the system hands over one buffer at a time.
fn queue(name: &str) -> DispatchRetained<DispatchQueue> {
    DispatchQueue::new(name, DispatchQueueAttr::SERIAL)
}

/// One frame in `fps` parts of a second.
fn frame(fps: u32) -> CMTime {
    // SAFETY: only fills the time in; the scale is not zero.
    unsafe { CMTime::new(1, fps.max(1) as i32) }
}

/// A name of Core Foundation's as Foundation's: the two are one type.
fn named(name: &CFString) -> &NSString {
    // SAFETY: CFString and NSString are toll-free bridged.
    unsafe { &*std::ptr::from_ref(name).cast() }
}

type Entry = NSDictionary<NSString, AnyObject>;

/// A system's list of descriptions as Foundation's.
///
/// # Safety
/// The list holds dictionaries whose keys are strings.
unsafe fn entries(list: CFRetained<CFArray>) -> Retained<NSArray<Entry>> {
    // SAFETY: CFArray and CFDictionary are toll-free bridged, and the
    // reference `list` held goes over to the one returned.
    unsafe { Retained::from_raw(CFRetained::into_raw(list).as_ptr().cast()).unwrap() }
}

/// The number an entry holds under `key`.
fn number(entry: &Entry, key: &NSString) -> Option<Retained<NSNumber>> {
    entry.objectForKey(key)?.downcast::<NSNumber>().ok()
}

/// The picture in a buffer, as the encoders read it.
fn picture(buffer: &CMSampleBuffer) -> Option<Raw> {
    // SAFETY: the buffer is the system's, alive for the whole of its call.
    let image = unsafe { buffer.image_buffer() }?;
    read(&image)
}

fn read(image: &CVPixelBuffer) -> Option<Raw> {
    if CVPixelBufferGetPixelFormatType(image) != NV12 {
        return None;
    }
    // SAFETY: the key and the value are the system's constants, and the
    // buffer keeps what it returns.
    let hd = unsafe {
        image
            .attachment(kCVImageBufferYCbCrMatrixKey, std::ptr::null_mut())
            .and_then(|m| m.downcast::<CFString>().ok())
            .is_some_and(|m| *m == *kCVImageBufferYCbCrMatrix_ITU_R_709_2)
    };
    let flags = CVPixelBufferLockFlags::ReadOnly;
    // SAFETY: the planes are read only between the lock and the unlock, and
    // each is as long as its rows and their stride say.
    unsafe {
        if CVPixelBufferLockBaseAddress(image, flags) != 0 {
            return None;
        }
        let plane = |i| {
            let stride = CVPixelBufferGetBytesPerRowOfPlane(image, i);
            let start = CVPixelBufferGetBaseAddressOfPlane(image, i);
            let len = stride * CVPixelBufferGetHeightOfPlane(image, i);
            (!start.is_null()).then(|| (std::slice::from_raw_parts(start.cast(), len), stride))
        };
        let raw = plane(0).zip(plane(1)).and_then(|(luma, chroma)| {
            Nv12 {
                luma,
                chroma,
                width: CVPixelBufferGetWidth(image) as u32,
                height: CVPixelBufferGetHeight(image) as u32,
                hd,
            }
            .i420()
        });
        CVPixelBufferUnlockBaseAddress(image, flags);
        raw
    }
}
