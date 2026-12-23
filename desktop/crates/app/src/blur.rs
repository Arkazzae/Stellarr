//! What lies behind a dialog, blurred: CSS `backdrop-filter` on the GPU.
//! Each blur is made in three small passes and kept until something behind
//! it changes. Where dialogs lie on each other a frame makes one of their
//! blurs, by turns. Without a dialog there is nothing here but the pipelines,
//! made ahead or with the first one, and the pictures go with the last.
use crate::quads::{Instance, clip_space, pipeline};
use std::thread::{Builder, JoinHandle};
use stellarr_ui::paint::{Behind, Command, Layer, Rect, Shrunk, Surface, Video};
use wgpu as w;

#[derive(Default)]
pub struct Blurs {
    tools: Option<Tools>,
    /// They are being made on another thread.
    coming: Option<JoinHandle<Option<Tools>>>,
    /// The GPU refused something a blur needs. What lies behind a dialog is
    /// then only darkened, for as long as the device lasts.
    refused: bool,
    /// One for each of the frame's blurs, in their order.
    kept: Vec<Option<Blur>>,
    shown: Vec<Shown>,
    /// How many were made so far.
    count: u64,
    /// One of the frame's blurs still shows what was behind it before.
    unfinished: bool,
}

struct Tools {
    shrink: w::RenderPipeline,
    spread: w::RenderPipeline,
    place: w::RenderPipeline,
    soft: w::Sampler,
}

/// One blur of this frame.
pub struct Shown {
    /// Its place among the instances.
    pub at: u32,
    /// The group it is drawn into.
    pub within: Option<usize>,
    /// It has to be made first: the first of the three instances that do,
    /// and the target behind as they read it. None while the kept one holds
    /// and where there is nothing to draw.
    make: Option<(u32, w::BindGroup)>,
    /// It covers the whole window and hides all that was drawn before it.
    covers: bool,
}

/// A blur kept on the GPU, and what it was made from.
struct Blur {
    /// Shrunk and then blurred down, and blurred across between the two.
    pictures: [(w::Texture, w::TextureView); 2],
    across: w::BindGroup,
    down: w::BindGroup,
    place: w::BindGroup,
    made: Made,
    /// Tells what it holds from all it held before.
    serial: u64,
    /// Frames in a row that made another one though this had changed.
    waited: u32,
}

/// All that decides how what lies behind a blur looks, borrowed from a
/// frame.
struct Seen<'a> {
    region: Rect,
    how: Shrunk,
    /// The part of the frame the target behind shows.
    extent: Rect,
    packing: (u64, u64),
    commands: &'a [Command],
    layers: &'a [Layer],
    behinds: &'a [Behind],
    videos: &'a [Video],
    sprites: &'a [u8],
}

/// A [Seen] of its own.
#[derive(Default)]
struct Made {
    place: Option<(Rect, Shrunk, Rect)>,
    packing: (u64, u64),
    commands: Vec<Command>,
    layers: Vec<Layer>,
    behinds: Vec<Behind>,
    videos: Vec<(usize, u64, u64)>,
    sprites: Vec<u8>,
    /// The serials of the blurs among what it shows.
    under: Vec<u64>,
}

impl Seen<'_> {
    /// Where it lies: as long as this stays, the kept blur fits its place
    /// even if something in it has changed.
    fn place(&self) -> (Rect, Shrunk, Rect) {
        (self.region, self.how, self.extent)
    }
}

impl Made {
    /// Whether it was made from this, but for the blurs in it.
    fn is(&self, seen: &Seen) -> bool {
        let videos = seen.videos.iter().map(video);
        self.place == Some(seen.place())
            && self.packing == seen.packing
            && self.commands == seen.commands
            && self.layers == seen.layers
            && self.behinds == seen.behinds
            && self.videos.iter().copied().eq(videos)
            && self.sprites == seen.sprites
    }

    fn take(&mut self, seen: &Seen, under: Vec<u64>) {
        self.under = under;
        self.place = Some(seen.place());
        self.packing = seen.packing;
        self.commands.clear();
        self.commands.extend_from_slice(seen.commands);
        self.layers.clear();
        self.layers.extend_from_slice(seen.layers);
        self.behinds.clear();
        self.behinds.extend_from_slice(seen.behinds);
        self.videos.clear();
        self.videos.extend(seen.videos.iter().map(video));
        self.sprites.clear();
        self.sprites.extend_from_slice(seen.sprites);
    }
}

/// Its place among the commands says where it is drawn; a stream's serial
/// says which picture.
fn video(v: &Video) -> (usize, u64, u64) {
    (v.command, v.frame.stream, v.frame.serial)
}

/// Runs `make`, and gives None when the GPU refuses any of it.
fn allowed<T>(device: &w::Device, make: impl FnOnce() -> T) -> Option<T> {
    use w::ErrorFilter::{Internal, OutOfMemory, Validation};
    for filter in [Internal, OutOfMemory, Validation] {
        device.push_error_scope(filter);
    }
    let made = make();
    let errors: [_; 3] = std::array::from_fn(|_| pollster::block_on(device.pop_error_scope()));
    match errors.into_iter().flatten().next() {
        Some(error) => {
            eprintln!("No blur behind dialogs: {error}");
            None
        }
        None => Some(made),
    }
}

/// The instances of the three steps that make a blur on pictures of `size`.
fn steps(seen: &Seen, size: (u32, u32), instances: &mut Vec<Instance>) {
    let Seen {
        region,
        how,
        extent,
        ..
    } = *seen;
    let scale = clip_space(size.0, size.1);
    let reach = how.reach as f32;
    let (width, height) = (how.width as f32, how.height as f32);
    // Only what the next step reads.
    let columns = [reach, 0., width - 2. * reach, height];
    let inside = [reach, reach, width - 2. * reach, height - 2. * reach];
    let from = [
        (region.x - extent.x) as f32,
        (region.y - extent.y) as f32,
        region.width as f32,
        region.height as f32,
    ];
    for (rect, clip, shape) in [
        (
            from,
            [0., 0., width, height],
            [how.side as f32, how.pad as f32, 0., 0.],
        ),
        ([0.; 4], columns, [1., 0., how.sigma, reach]),
        ([0.; 4], inside, [0., 1., how.sigma, reach]),
    ] {
        let mut instance = [0.; 18];
        instance[..4].copy_from_slice(&rect);
        instance[4..8].copy_from_slice(&clip);
        instance[8..12].copy_from_slice(&shape);
        instance[16..].copy_from_slice(&scale);
        instances.push(instance);
    }
}

impl Tools {
    fn new(device: &w::Device) -> Self {
        let made = |label, fragment, blend| {
            let shader = w::include_wgsl!("blur.wgsl");
            pipeline(device, label, shader, fragment, blend)
        };
        let replace = w::BlendState::REPLACE;
        Self {
            shrink: made("Behind, shrunk", "shrink", replace),
            spread: made("Behind, blurred", "spread", replace),
            place: made(
                "Behind",
                "fragment",
                w::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
            ),
            soft: device.create_sampler(&w::SamplerDescriptor {
                label: Some("Behind"),
                mag_filter: w::FilterMode::Linear,
                min_filter: w::FilterMode::Linear,
                ..Default::default()
            }),
        }
    }

    fn reads(
        &self,
        device: &w::Device,
        pipeline: &w::RenderPipeline,
        view: &w::TextureView,
    ) -> w::BindGroup {
        device.create_bind_group(&w::BindGroupDescriptor {
            label: Some("Behind"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                w::BindGroupEntry {
                    binding: 0,
                    resource: w::BindingResource::TextureView(view),
                },
                w::BindGroupEntry {
                    binding: 1,
                    resource: w::BindingResource::Sampler(&self.soft),
                },
            ],
        })
    }
}

impl Blur {
    fn new(device: &w::Device, tools: &Tools, (width, height): (u32, u32)) -> Self {
        let pictures = [(); 2].map(|()| {
            let texture = device.create_texture(&w::TextureDescriptor {
                label: Some("Behind"),
                size: w::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: w::TextureDimension::D2,
                format: w::TextureFormat::Rgba8Unorm,
                usage: w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            (texture, view)
        });
        Self {
            across: tools.reads(device, &tools.spread, &pictures[0].1),
            down: tools.reads(device, &tools.spread, &pictures[1].1),
            place: tools.reads(device, &tools.place, &pictures[0].1),
            pictures,
            made: Made::default(),
            serial: 0,
            waited: 0,
        }
    }

    fn size(&self) -> (u32, u32) {
        (self.pictures[0].0.width(), self.pictures[0].0.height())
    }
}

/// An app that ends lets the driver finish first.
impl Drop for Blurs {
    fn drop(&mut self) {
        if let Some(coming) = self.coming.take() {
            let _ = coming.join();
        }
    }
}

impl Blurs {
    /// Makes the pipelines on a thread of their own. A driver can take a tenth
    /// of a second to compile them, for which the first dialog would wait. The
    /// device has one stack of error scopes, so what the UI thread is refused
    /// meanwhile can count as theirs: only the UI thread's own try, once this
    /// one gave none, says that the GPU refuses them.
    pub fn ahead(&mut self, device: &w::Device) {
        if self.tools.is_some() {
            return;
        }
        let device = device.clone();
        let make = move || allowed(&device, || Tools::new(&device));
        self.coming = Builder::new().name("blur".into()).spawn(make).ok();
    }
    /// The other thread took a refusal of something else for its own.
    #[cfg(test)]
    pub fn foiled(&mut self) {
        self.coming = Some(std::thread::spawn(|| None));
    }

    pub fn bytes(&self) -> u64 {
        let pictures = self.kept.iter().flatten().flat_map(|b| &b.pictures);
        pictures
            .map(|(t, _)| 4 * u64::from(t.width()) * u64::from(t.height()))
            .sum()
    }

    /// Turns each blur's placeholder instance into the blur's, and adds
    /// three more for each that has to be made. `starts` gives a command's
    /// place among the instances, and `target` the picture of a group, or
    /// the window's for None, with the part of the frame it shows.
    pub fn prepare<'a>(
        &mut self,
        device: &w::Device,
        list: &Surface,
        starts: &[u32],
        instances: &mut Vec<Instance>,
        target: impl Fn(Option<usize>) -> (&'a w::TextureView, Rect),
    ) {
        self.shown.clear();
        self.unfinished = false;
        let behinds = list.backdrops();
        self.kept.truncate(behinds.len());
        if behinds.is_empty() || self.refused {
            return;
        }
        self.kept.resize_with(behinds.len(), || None);
        if self
            .blurs(device, list, starts, instances, target)
            .is_none()
        {
            self.refused = true;
            self.unfinished = false;
            self.shown.clear();
            self.kept.clear();
            // Transparent placeholders again.
            for behind in behinds {
                instances[starts[behind.command] as usize][8..16].fill(0.);
            }
        }
    }

    /// [Blurs::prepare] for a frame with blurs; None once the GPU refuses
    /// something they need.
    fn blurs<'a>(
        &mut self,
        device: &w::Device,
        list: &Surface,
        starts: &[u32],
        instances: &mut Vec<Instance>,
        target: impl Fn(Option<usize>) -> (&'a w::TextureView, Rect),
    ) -> Option<()> {
        if self.tools.is_none() {
            let ahead = self.coming.take();
            let made = ahead.and_then(|ahead| ahead.join().ok().flatten());
            self.tools = Some(match made {
                Some(made) => made,
                None => allowed(device, || Tools::new(device))?,
            });
        }
        let tools = self.tools.as_ref()?;
        let behinds = list.backdrops();
        let (commands, layers) = (list.commands(), list.layers());
        // What each shows now, and whether the kept one was made from it.
        let mut frame = Vec::with_capacity(behinds.len());
        for (behind, kept) in behinds.iter().zip(&mut self.kept) {
            // The group it is in, the target that one covers, and the first
            // command that is not behind it.
            let group = behind.within.map(|i| &layers[i]);
            let (view, extent) = target(group.and_then(|l| l.within));
            let first = group.map_or(behind.command, |l| l.commands.start);
            let Some(region) = behind.region.intersection(extent) else {
                *kept = None;
                frame.push(None);
                continue;
            };
            let how = Shrunk::new(behind.sigma, region.width, region.height);
            let seen = Seen {
                region,
                how,
                extent,
                packing: list.packing(),
                commands: &commands[..first],
                layers: &layers[..layers.partition_point(|l| l.commands.end <= first)],
                behinds: &behinds[..behinds.partition_point(|b| b.command < first)],
                videos: &list.videos()[..list.videos().partition_point(|v| v.command < first)],
                sprites: &list.sprites()[..behind.sprites],
            };
            // A little room to spare keeps the pictures while the box moves.
            let limit = device.limits().max_texture_dimension_2d;
            let side = |length: u32| length.next_multiple_of(32).min(limit);
            let size = (side(how.width), side(how.height));
            if kept.as_ref().is_none_or(|b| b.size() != size) {
                *kept = Some(allowed(device, || Blur::new(device, tools, size))?);
            }
            let same = kept.as_ref().is_some_and(|b| b.made.is(&seen));
            frame.push(Some((seen, view, same)));
        }
        let turns = self.turns(&frame);
        for (i, behind) in behinds.iter().enumerate() {
            let at = starts[behind.command];
            let mut shown = Shown {
                at,
                within: behind.within,
                make: None,
                covers: false,
            };
            let Some((seen, view, same)) = &frame[i] else {
                self.shown.push(shown);
                continue;
            };
            let under = self.under(seen);
            let blur = self.kept[i].as_mut()?;
            let Seen {
                region,
                how,
                extent,
                ..
            } = *seen;
            if turns[i] {
                let source = allowed(device, || tools.reads(device, &tools.shrink, view))?;
                shown.make = Some((instances.len() as u32, source));
                steps(seen, blur.size(), instances);
                blur.made.take(seen, under);
                self.count += 1;
                (blur.serial, blur.waited) = (self.count, 0);
            } else if *same && blur.made.under == under {
                blur.waited = 0;
            } else {
                blur.waited += 1;
                self.unfinished = true;
            }
            // From a pixel where it is drawn to one of the small picture.
            let group = behind.within.map(|i| &layers[i]);
            let (x, y) = group.map_or((0., 0.), |l| (l.area.x as f32, l.area.y as f32));
            let ([a, b, c, d], [mx, my]) = (behind.there, behind.moved);
            let (side, pad) = (how.side as f32, how.pad as f32);
            instances[at as usize][8..16].copy_from_slice(&[
                (a * x + b * y + mx - region.x as f32) / side + pad,
                (c * x + d * y + my - region.y as f32) / side + pad,
                behind.radius as f32,
                behind.saturate,
                a / side,
                b / side,
                c / side,
                d / side,
            ]);
            let whole = |r: Rect| r.intersection(extent) == Some(extent);
            let command = &commands[behind.command];
            shown.covers =
                group.is_none() && behind.radius == 0 && whole(command.rect) && whole(command.clip);
            self.shown.push(shown);
        }
        Some(())
    }

    /// The serials of the blurs behind one, as they stand.
    fn under(&self, seen: &Seen) -> Vec<u64> {
        let under = self.kept[..seen.behinds.len()].iter();
        under.map(|b| b.as_ref().map_or(0, |b| b.serial)).collect()
    }

    /// Which blurs the frame makes: all that have nothing to show in their
    /// place yet, or else one of those that changed, the one that waited
    /// longest. So a video behind two dialogs costs a frame one blur, and
    /// each of them follows it every other frame.
    fn turns(&self, frame: &[Option<(Seen, &w::TextureView, bool)>]) -> Vec<bool> {
        let needs = frame.iter().zip(&self.kept).map(|(seen, kept)| {
            let ((seen, _, same), blur) = (seen.as_ref()?, kept.as_ref()?);
            if blur.made.place != Some(seen.place()) {
                Some(u32::MAX)
            } else if *same && blur.made.under == self.under(seen) {
                None
            } else {
                Some(blur.waited)
            }
        });
        let needs: Vec<Option<u32>> = needs.collect();
        let most = needs.iter().copied().max().flatten();
        let next = needs.iter().position(|n| *n == most);
        let turn = |(i, need): (usize, &Option<u32>)| {
            need.is_some() && (*need == Some(u32::MAX) || most != Some(u32::MAX) && next == Some(i))
        };
        needs.iter().enumerate().map(turn).collect()
    }

    /// Whether a blur waits for its turn, so that another frame is due.
    pub fn unfinished(&self) -> bool {
        self.unfinished
    }

    pub fn shown(&self) -> &[Shown] {
        &self.shown
    }

    /// The last blur that hides all before it while nothing before it is
    /// needed to make one: the window's drawing starts there.
    pub fn first(&self) -> Option<&Shown> {
        let makes = self.shown.iter().position(|b| b.make.is_some());
        let before = &self.shown[..makes.unwrap_or(self.shown.len())];
        before.iter().rev().find(|b| b.covers)
    }

    /// Whether blur `i` still has to be made from what lies behind it.
    pub fn waits(&self, i: usize) -> bool {
        self.shown[i].make.is_some()
    }

    /// Makes blur `i` from its target as it stands, with the instances in
    /// `buffer`.
    pub fn make(&self, encoder: &mut w::CommandEncoder, buffer: &w::Buffer, i: usize) {
        let (Some((at, source)), Some(blur), Some(tools)) =
            (&self.shown[i].make, &self.kept[i], &self.tools)
        else {
            return;
        };
        let [small, across] = &blur.pictures;
        for (step, (view, pipeline, group)) in [
            (&small.1, &tools.shrink, source),
            (&across.1, &tools.spread, &blur.across),
            (&small.1, &tools.spread, &blur.down),
        ]
        .into_iter()
        .enumerate()
        {
            let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                label: Some("Behind"),
                color_attachments: &[Some(w::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: w::Operations {
                        load: w::LoadOp::Clear(w::Color::TRANSPARENT),
                        store: w::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.set_vertex_buffer(0, buffer.slice(..));
            let at = at + step as u32;
            pass.draw(0..4, at..at + 1);
        }
    }

    /// Draws blur `i` in its place.
    pub fn draw(&self, pass: &mut w::RenderPass<'_>, i: usize) {
        if let (Some(blur), Some(tools)) = (&self.kept[i], &self.tools) {
            let at = self.shown[i].at;
            pass.set_pipeline(&tools.place);
            pass.set_bind_group(0, &blur.place, &[]);
            pass.draw(0..4, at..at + 1);
        }
    }
}
