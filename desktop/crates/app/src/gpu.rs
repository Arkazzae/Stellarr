use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use stellarr_ui::paint::Surface;
use wgpu::{self as w, util::TextureBlitterBuilder};
use winit::{
    dpi::PhysicalSize,
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

use crate::{Result, journal};

/// Wakes the event loop from the thread a GPU callback runs on.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// The adapter and device every window draws with.
#[derive(Clone)]
struct Shared {
    instance: w::Instance,
    adapter: w::Adapter,
    device: w::Device,
    queue: w::Queue,
    /// Set when the device is gone, by a driver reset, a driver update, a
    /// GPU unplugged or memory run out. Every window then waits for a new
    /// one, see [Gpu::lost].
    lost: Arc<AtomicBool>,
}

/// What asking the surface for the next frame gave.
pub enum Acquired {
    Frame(w::SurfaceTexture),
    /// No frame this time: the surface timed out, was out of date or
    /// failed for a moment. Try again a little later.
    Retry,
}

/// One window's surface and canvas on the shared device.
pub struct Gpu {
    shared: Shared,
    window: Arc<Window>,
    surface: w::Surface<'static>,
    config: w::SurfaceConfiguration,
    quads: crate::quads::Quads,
    blitter: w::util::TextureBlitter,
    image: w::Texture,
    view: w::TextureView,
}

/// The window system of a desktop that has more than one.
pub fn server(window: &Window) -> Option<&'static str> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Wayland(_) => Some("Wayland"),
        RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_) => {
            let within = std::env::var_os("WAYLAND_DISPLAY").is_some();
            Some(if within { "X11 within Wayland" } else { "X11" })
        }
        _ => None,
    }
}

/// How the frames of a window take turns on the display. The first mode a
/// driver offers says nothing: Mesa's on X11 and Direct3D 12's wait for no
/// refresh, so that a motion drew as often as the machine could, and on X11
/// tore. In turn, which every surface has, each frame gets a refresh of its
/// own.
///
/// On Wayland winit draws only once the compositor asks for a frame, so the
/// latest one is always due. Drivers that queue frames there wait for the
/// compositor a second time, inside present, and it asks nothing of a window
/// nobody sees: the app would stand still with it.
fn turns(offered: &[w::PresentMode], window: &Window) -> w::PresentMode {
    let latest = w::PresentMode::Mailbox;
    if server(window) == Some("Wayland") && offered.contains(&latest) {
        latest
    } else {
        w::PresentMode::Fifo
    }
}

/// What the log counts together.
const ERRORS: &str = "graphics errors";

impl Gpu {
    /// The first window, on a device of its own. `wake` runs when the
    /// device is lost.
    pub async fn new(window: Arc<Window>, wake: Waker) -> Result<Self> {
        let instance = w::Instance::new(&w::InstanceDescriptor::from_env_or_default());
        let surface = instance.create_surface(window.clone())?;
        let adapter = instance
            .request_adapter(&w::RequestAdapterOptions {
                // A browser draws ordinary pages on the integrated GPU and
                // leaves the discrete one, and its battery cost, asleep.
                power_preference: w::PowerPreference::LowPower,
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await?;
        let info = adapter.get_info();
        let offered = surface.get_capabilities(&adapter).present_modes;
        let mut told = format!(
            "{} {} • {} {:?} {:?} {} {}",
            std::env::consts::OS,
            std::env::consts::ARCH,
            info.name,
            info.backend,
            info.device_type,
            info.driver,
            info.driver_info
        );
        let on = server(&window).map_or(String::new(), |server| format!("{server}, "));
        told += &format!(" • {on}{:?} of {offered:?}", turns(&offered, &window));
        println!("{told}");
        journal::fact(journal::Fact::Graphics, &told);
        let (device, queue) = adapter
            .request_device(&w::DeviceDescriptor {
                required_limits: w::Limits::downlevel_webgl2_defaults()
                    .using_resolution(adapter.limits()),
                ..Default::default()
            })
            .await?;
        // One that the processor plays is no card.
        stellarr_demo::ChatScene::drawn_with_vulkan(
            info.backend == w::Backend::Vulkan && info.device_type != w::DeviceType::Cpu,
        );
        let lost = Arc::new(AtomicBool::new(false));
        let lose = {
            let lost = lost.clone();
            move || {
                lost.store(true, Ordering::Release);
                wake();
            }
        };
        device.set_device_lost_callback({
            let lose = lose.clone();
            move |reason, message| {
                let told = format!("The GPU device was lost ({reason:?}): {message}");
                journal::warn(ERRORS, &told);
                lose()
            }
        });
        // Without a handler wgpu panics. A validation error is a bug to
        // report, not a reason to close; running out of memory or an
        // internal failure leaves the device unusable, so it goes as a
        // lost one does.
        device.on_uncaptured_error(Box::new(move |error| {
            journal::warn(ERRORS, &format!("GPU error: {error}"));
            if matches!(
                error,
                w::Error::OutOfMemory { .. } | w::Error::Internal { .. }
            ) {
                lose()
            }
        }));
        Self::with(
            Shared {
                instance,
                adapter,
                device,
                queue,
                lost,
            },
            window,
            surface,
        )
    }

    /// Whether the device is gone and every window needs a new one.
    pub fn lost(&self) -> bool {
        self.shared.lost.load(Ordering::Acquire)
    }

    /// Ends the device as a driver reset would, for the smoke test. The
    /// lost callback may come later, so the flag goes up now.
    pub fn lose(&self) {
        self.shared.device.destroy();
        self.shared.lost.store(true, Ordering::Release);
    }

    /// Another window on the same device: its own surface, canvas and
    /// atlases, sharing the adapter, device and queue.
    pub fn another(&self, window: Arc<Window>) -> Result<Self> {
        let surface = self.shared.instance.create_surface(window.clone())?;
        if !self.shared.adapter.is_surface_supported(&surface) {
            return Err("The GPU cannot draw into another window".into());
        }
        Self::with(self.shared.clone(), window, surface)
    }

    fn with(shared: Shared, window: Arc<Window>, surface: w::Surface<'static>) -> Result<Self> {
        let Shared {
            adapter, device, ..
        } = &shared;
        let mut config = surface
            .get_default_config(adapter, 1, 1)
            .ok_or("Unsupported display surface")?;
        // GLES can present unorm surfaces but may not support sRGB view aliases.
        if config.format.is_srgb()
            && !adapter
                .get_downlevel_capabilities()
                .flags
                .contains(w::DownlevelFlags::VIEW_FORMATS)
        {
            config.format = surface
                .get_capabilities(adapter)
                .formats
                .into_iter()
                .find(|f| {
                    matches!(
                        f,
                        w::TextureFormat::Bgra8Unorm | w::TextureFormat::Rgba8Unorm
                    )
                })
                .ok_or("Adapter lacks compatible RGBA8 display views")?;
        }
        config.present_mode = turns(&surface.get_capabilities(adapter).present_modes, &window);
        // The canvas has the surface's size: a copy, pixel for pixel.
        let blitter = TextureBlitterBuilder::new(device, config.format)
            .sample_type(w::FilterMode::Nearest)
            .build();
        let (image, view) = canvas(device, config.format, 1, 1);
        Ok(Self {
            quads: crate::quads::Quads::new(device),
            shared,
            window,
            surface,
            config,
            blitter,
            image,
            view,
        })
    }

    /// The device pixels this window draws, `size` within the GPU's
    /// texture limit: a larger window shows the part that fits rather than
    /// closing.
    pub fn fit(&self, size: PhysicalSize<u32>) -> PhysicalSize<u32> {
        let limit = self.largest_texture();
        PhysicalSize::new(size.width.clamp(1, limit), size.height.clamp(1, limit))
    }

    /// The GPU's largest texture side.
    pub fn largest_texture(&self) -> u32 {
        self.shared.device.limits().max_texture_dimension_2d
    }

    /// Sets the surface and the canvas to the window's device pixels.
    pub fn resize(&mut self, size: PhysicalSize<u32>) {
        self.configure(size);
        let (width, height) = (self.config.width, self.config.height);
        if (width, height) != (self.image.width(), self.image.height()) {
            (self.image, self.view) =
                canvas(&self.shared.device, self.config.format, width, height);
        }
    }

    /// Forgets the glyph atlas the GPU holds, for a new recorder whose own
    /// starts over.
    pub fn forget_atlas(&mut self) {
        self.quads.reset();
    }

    /// Sets the surface to `size`. A refusal is reported, not fatal: the
    /// next acquire fails and tries again.
    fn configure(&mut self, size: PhysicalSize<u32>) -> bool {
        let size = self.fit(size);
        self.config.width = size.width;
        self.config.height = size.height;
        let device = &self.shared.device;
        device.push_error_scope(w::ErrorFilter::Validation);
        self.surface.configure(device, &self.config);
        match pollster::block_on(device.pop_error_scope()) {
            Some(error) => {
                journal::warn(
                    ERRORS,
                    &format!("The window's surface was refused: {error}"),
                );
                false
            }
            None => true,
        }
    }

    pub fn acquire(&mut self) -> Acquired {
        match self.surface.get_current_texture() {
            Ok(frame) if frame.suboptimal => {
                // Presentable, but the next one should match the window.
                let size = self.window.inner_size();
                if (size.width, size.height) != (self.config.width, self.config.height) {
                    drop(frame);
                    self.configure(size);
                    return Acquired::Retry;
                }
                Acquired::Frame(frame)
            }
            Ok(frame) => Acquired::Frame(frame),
            Err(w::SurfaceError::Timeout) => Acquired::Retry,
            Err(w::SurfaceError::OutOfMemory) => {
                // Nothing on this device can be trusted to recover.
                self.shared.lost.store(true, Ordering::Release);
                Acquired::Retry
            }
            Err(error) => {
                // Lost, out of date or another failure: the window may have
                // changed since the surface was set, so take its size now.
                if !matches!(error, w::SurfaceError::Lost | w::SurfaceError::Outdated) {
                    journal::warn(ERRORS, &format!("The window's next frame failed: {error}"));
                }
                self.configure(self.window.inner_size());
                Acquired::Retry
            }
        }
    }

    pub fn submit(&mut self, frame: &w::SurfaceTexture, list: &Surface) {
        let mut encoder = self
            .shared
            .device
            .create_command_encoder(&Default::default());
        let target = self.image.create_view(&Default::default());
        self.quads.draw(
            &self.shared.device,
            &self.shared.queue,
            &mut encoder,
            (&target, self.image.width(), self.image.height()),
            list,
        );
        let output = frame.texture.create_view(&Default::default());
        self.blitter
            .copy(&self.shared.device, &mut encoder, &self.view, &output);
        self.shared.queue.submit([encoder.finish()]);
    }

    /// Prepares what the first dialog needs, off the UI thread. OpenGL has
    /// one thread at a time in its context, so the first dialog makes it.
    pub fn ahead(&mut self) {
        if self.shared.adapter.get_info().backend != w::Backend::Gl {
            self.quads.ahead(&self.shared.device)
        }
    }

    /// What this window holds on the GPU, in bytes: its canvas, atlases
    /// and the swap chain's images.
    pub fn bytes(&self) -> u64 {
        let canvas = u64::from(self.image.width()) * u64::from(self.image.height()) * 4;
        let frames = u64::from(self.config.desired_maximum_frame_latency) + 1;
        let chain = u64::from(self.config.width) * u64::from(self.config.height) * 4 * frames;
        canvas + chain + self.quads.bytes()
    }

    /// Bytes the last frame wrote to the GPU.
    pub fn uploaded(&self) -> u64 {
        self.quads.uploaded()
    }

    /// Whether another frame is due though nothing changes; see
    /// [Quads::unfinished](crate::quads::Quads::unfinished).
    pub fn unfinished(&self) -> bool {
        self.quads.unfinished()
    }

    pub fn wait(&self) -> Result<()> {
        self.shared.device.poll(w::PollType::Wait)?;
        Ok(())
    }

    /// The canvas as the GPU holds it: its size, and its pixels as RGBA.
    pub fn read(&self) -> Result<(u32, u32, Vec<u8>)> {
        let row = self.image.width() * 4;
        let stride = row.next_multiple_of(w::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.shared.device.create_buffer(&w::BufferDescriptor {
            label: Some("Smoke test readback"),
            size: u64::from(stride) * u64::from(self.image.height()),
            usage: w::BufferUsages::COPY_DST | w::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .shared
            .device
            .create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            self.image.as_image_copy(),
            w::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: w::TexelCopyBufferLayout {
                    bytes_per_row: Some(stride),
                    ..Default::default()
                },
            },
            self.image.size(),
        );
        self.shared.queue.submit([encoder.finish()]);
        let slice = buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(w::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        self.wait()?;
        rx.recv()??;
        let bytes = slice.get_mapped_range();
        let pixels = bytes
            .chunks_exact(stride as usize)
            .flat_map(|line| &line[..row as usize])
            .copied()
            .collect();
        Ok((self.image.width(), self.image.height(), pixels))
    }

    /// Compares the canvas with the CPU's picture where both have pixels:
    /// the window may show a little less than the view lays out.
    pub fn verify(&self, reference: &Surface) -> Result<()> {
        let (wide, _, bytes) = self.read()?;
        let width = wide.min(reference.device_width());
        let stride = wide * 4;
        let cpu = reference.device_width() as usize * 4;
        // The largest difference, and the first pixel that has it.
        let (max_delta, at) = bytes
            .chunks_exact(stride as usize)
            .zip(reference.pixels().chunks_exact(cpu))
            .enumerate()
            .flat_map(|(y, (gpu, cpu))| {
                let pairs = gpu[..width as usize * 4].iter().zip(cpu);
                pairs
                    .enumerate()
                    .map(move |(i, (a, b))| (a.abs_diff(*b), (i / 4, y)))
            })
            .fold(
                (0, (0, 0)),
                |worst, next| if next.0 > worst.0 { next } else { worst },
            );
        println!("RGBA readback max channel delta = {max_delta}");
        if max_delta > 2 {
            let (x, y) = at;
            let pixel = |data: &[u8], row: usize| {
                let i = y * row + x * 4;
                data.get(i..i + 4).map(<[u8]>::to_vec).unwrap_or_default()
            };
            println!(
                "first at ({x}, {y}): GPU {:?}, CPU {:?}",
                pixel(&bytes, stride as usize),
                pixel(reference.pixels(), cpu)
            );
            return Err("GPU image differs from CPU reference".into());
        }
        Ok(())
    }
}

fn canvas(
    device: &w::Device,
    format: w::TextureFormat,
    width: u32,
    height: u32,
) -> (w::Texture, w::TextureView) {
    // Match the surface's transfer function while keeping UI blending in RGBA8.
    let srgb = w::TextureFormat::Rgba8UnormSrgb;
    let image = device.create_texture(&w::TextureDescriptor {
        label: Some("Chat canvas"),
        size: w::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: w::TextureDimension::D2,
        format: w::TextureFormat::Rgba8Unorm,
        usage: w::TextureUsages::TEXTURE_BINDING
            | w::TextureUsages::COPY_SRC
            | w::TextureUsages::RENDER_ATTACHMENT,
        view_formats: if format.is_srgb() {
            std::slice::from_ref(&srgb)
        } else {
            &[]
        },
    });
    let view = image.create_view(&w::TextureViewDescriptor {
        format: format.is_srgb().then_some(srgb),
        ..Default::default()
    });
    (image, view)
}
