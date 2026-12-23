//! The cameras AVFoundation lists: the built-in one, those plugged in, and
//! an iPhone used as one. Each is opened by its id, which for most changes
//! with the port it is plugged into.
use super::*;
use objc2_av_foundation::{
    AVCaptureConnection, AVCaptureDevice, AVCaptureDeviceDiscoverySession, AVCaptureDeviceFormat,
    AVCaptureDeviceInput, AVCaptureDevicePosition, AVCaptureDeviceTypeBuiltInWideAngleCamera,
    AVCaptureOutput, AVCaptureSession, AVCaptureVideoDataOutput,
    AVCaptureVideoDataOutputSampleBufferDelegate, AVMediaTypeVideo,
};
use objc2_core_media::CMVideoFormatDescriptionGetDimensions;
use objc2_core_video::{
    kCVPixelBufferHeightKey, kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey,
};

fn devices() -> Retained<NSArray<AVCaptureDevice>> {
    // The second is the name macOS 13 knows; later ones take it for the new
    // one, which 13 lacks.
    #[allow(deprecated)]
    // SAFETY: constants of AVFoundation and a query that opens nothing.
    unsafe {
        let kinds = NSArray::from_slice(&[
            AVCaptureDeviceTypeBuiltInWideAngleCamera,
            objc2_av_foundation::AVCaptureDeviceTypeExternalUnknown,
        ]);
        AVCaptureDeviceDiscoverySession::discoverySessionWithDeviceTypes_mediaType_position(
            &kinds,
            AVMediaTypeVideo,
            AVCaptureDevicePosition::Unspecified,
        )
        .devices()
    }
}

fn id(device: &AVCaptureDevice) -> String {
    // SAFETY: a property read from any thread.
    unsafe { device.uniqueID() }.to_string()
}

/// The cameras. Asks nobody: only opening one needs leave.
pub(in crate::voice::video) fn all() -> Vec<Plugged> {
    let known = |device: Retained<AVCaptureDevice>| {
        // SAFETY: a property read from any thread.
        let name = unsafe { device.localizedName() }.to_string();
        Plugged::known(&name, &id(&device))
    };
    autoreleasepool(|_| devices().iter().map(known).collect())
}

fn system() -> Option<Retained<AVCaptureDevice>> {
    // SAFETY: queries that open nothing.
    unsafe {
        AVCaptureDevice::systemPreferredCamera()
            .or_else(|| AVCaptureDevice::defaultDeviceWithMediaType(AVMediaTypeVideo?))
    }
}

/// The id of the camera the system prefers.
pub(in crate::voice::video) fn preferred() -> Option<String> {
    autoreleasepool(|_| system().map(|d| id(&d)))
}

fn device(wanted: &str) -> Option<Retained<AVCaptureDevice>> {
    let listed = devices();
    let mut all = listed.iter().chain(system());
    all.find(|d| id(d) == wanted)
}

/// What a camera offers, one entry a format, in the system's order.
fn modes(formats: &NSArray<AVCaptureDeviceFormat>) -> Vec<profile::Mode> {
    let mode = |format: Retained<AVCaptureDeviceFormat>| {
        // SAFETY: properties of a format the device lists, which for a
        // camera has a video description.
        unsafe {
            let size = CMVideoFormatDescriptionGetDimensions(&format.formatDescription());
            let rates = format.videoSupportedFrameRateRanges();
            let fps = rates.iter().map(|r| r.maxFrameRate() as f32);
            profile::Mode {
                // The system decodes MJPEG itself, so formats cost the same.
                format: "raw".into(),
                width: size.width.max(0) as u32,
                height: size.height.max(0) as u32,
                fps: fps.reduce(f32::max),
            }
        }
    };
    formats.iter().map(mode).collect()
}

define_class!(
    // SAFETY: NSObject asks nothing of a subclass, and this one is not
    // dropped in a way of its own.
    #[unsafe(super(NSObject))]
    #[name = "StellarrCameraPictures"]
    #[ivars = Arc<Feed>]
    struct Pictures;

    unsafe impl NSObjectProtocol for Pictures {}

    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for Pictures {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn taken(
            &self,
            _output: &AVCaptureOutput,
            buffer: &CMSampleBuffer,
            _connection: &AVCaptureConnection,
        ) {
            self.ivars().put(|| picture(buffer));
        }
    }
);
impl Pictures {
    fn new(feed: Arc<Feed>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(feed);
        // SAFETY: NSObject's own initializer.
        unsafe { msg_send![super(this), init] }
    }
}

/// A camera under way.
struct Camera {
    device: Retained<AVCaptureDevice>,
    session: Retained<AVCaptureSession>,
    output: Retained<AVCaptureVideoDataOutput>,
    /// The output does not hold on to it.
    _pictures: Retained<Pictures>,
}
// SAFETY: one thread at a time has it. AVFoundation takes a session's and a
// device's calls on any thread, and counts references atomically.
unsafe impl Send for Camera {}
impl Drop for Camera {
    fn drop(&mut self) {
        // SAFETY: the session is this thread's own; stopping waits for the
        // buffer being handed over, after which none comes.
        autoreleasepool(|_| unsafe {
            self.session.stopRunning();
            self.output.setSampleBufferDelegate_queue(None, None);
        });
    }
}
impl Device for Camera {
    fn tend(&mut self) -> bool {
        // SAFETY: properties read from any thread. A session ends by itself
        // when its camera fails.
        autoreleasepool(|_| unsafe { self.device.isConnected() && self.session.isRunning() })
    }
    fn rests(&self) -> bool {
        false
    }
}

/// Opens the camera of an id for a preset; its pictures go to `feed`.
pub(in crate::voice::video) fn open(id: &str, want: Profile, feed: Arc<Feed>) -> ResultWire<Fed> {
    let camera = autoreleasepool(|_| start(device(id).ok_or(ERROR)?, want, &feed))?;
    Ok(Fed::new(feed, Box::new(camera)))
}

fn start(device: Retained<AVCaptureDevice>, want: Profile, feed: &Arc<Feed>) -> ResultWire<Camera> {
    // SAFETY: every object is made and set up here, on one thread, before
    // the session runs. What throws for a value the device does not list is
    // given only values it lists.
    unsafe {
        let formats = device.formats();
        let modes = modes(&formats);
        let mode = profile::choose(&modes, want).ok_or(ERROR)?;
        let at = modes.iter().position(|m| std::ptr::eq(m, mode));
        let format = formats.objectAtIndex(at.ok_or(ERROR)?);
        let (width, height) = fit(want, (mode.width, mode.height));

        let session = AVCaptureSession::new();
        let input =
            AVCaptureDeviceInput::deviceInputWithDevice_error(&device).map_err(|_| ERROR)?;
        let output = AVCaptureVideoDataOutput::new();
        let pictures = Pictures::new(feed.clone());
        output.setAlwaysDiscardsLateVideoFrames(true);
        output.setSampleBufferDelegate_queue(
            Some(ProtocolObject::from_ref(&*pictures)),
            Some(&queue("stellarr.camera")),
        );
        let keys = [
            named(kCVPixelBufferPixelFormatTypeKey),
            named(kCVPixelBufferWidthKey),
            named(kCVPixelBufferHeightKey),
        ];
        let values = [NV12, width, height].map(NSNumber::new_u32);
        let values = values.each_ref().map(|n| n.as_ref() as &AnyObject);
        output.setVideoSettings(Some(&NSDictionary::from_slices(&keys, &values)));
        session.beginConfiguration();
        let fits = session.canAddInput(&input) && session.canAddOutput(&output);
        if fits {
            session.addInput(&input);
            session.addOutput(&output);
        }
        session.commitConfiguration();
        if !fits {
            return Err(ERROR);
        }
        // Held until the session runs, or starting it would put a format of
        // its own choosing in place of this one.
        device.lockForConfiguration().map_err(|_| ERROR)?;
        device.setActiveFormat(&format);
        // At most the preset's rate, and none that the format does not list.
        let rate = f64::from(want.fps);
        let ranges = format.videoSupportedFrameRateRanges();
        let gap = ranges
            .iter()
            .find(|r| r.minFrameRate() <= rate && rate < r.maxFrameRate())
            .map(|_| frame(want.fps))
            .or_else(|| {
                let below = ranges.iter().filter(|r| r.maxFrameRate() <= rate + 0.5);
                let best = below.max_by(|a, b| a.maxFrameRate().total_cmp(&b.maxFrameRate()));
                best.map(|r| r.minFrameDuration())
            });
        if let Some(gap) = gap {
            device.setActiveVideoMinFrameDuration(gap);
            device.setActiveVideoMaxFrameDuration(gap);
        }
        session.startRunning();
        device.unlockForConfiguration();
        let camera = Camera {
            device,
            session,
            output,
            _pictures: pictures,
        };
        if !camera.session.isRunning() {
            return Err(ERROR);
        }
        Ok(camera)
    }
}
