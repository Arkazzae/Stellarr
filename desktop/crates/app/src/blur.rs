//! What lies behind a dialog, blurred: CSS `backdrop-filter` on the GPU.
//! Each blur is made in three small passes and kept until something behind
//! it changes. Without a dialog there is nothing here: the pipelines come
//! with the first one, and the pictures go with the last.
use crate::quads::{Instance, clip_space, pipeline};
use stellarr_ui::paint::{Behind, Command, Layer, Rect, Shrunk, Surface, Video};
use wgpu as w;

#[derive(Default)]
pub struct Blurs {
    tools: Option<Tools>,
    /// The GPU refused something a blur needs. What lies behind a dialog is
    /// then only darkened, for as long as the device lasts.
    refused: bool,
    /// One for each of the frame's blurs, in their order.
    kept: Vec<Option<Blur>>,
    shown: Vec<Shown>,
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
    from: Option<(Rect, Shrunk, Rect, (u64, u64))>,
    commands: Vec<Command>,
    layers: Vec<Layer>,
    behinds: Vec<Behind>,
    videos: Vec<(usize, u64, u64)>,
    sprites: Vec<u8>,
}

impl Made {
    fn is(&self, seen: &Seen) -> bool {
        let videos = seen.videos.iter().map(video);
        self.from == Some((seen.region, seen.how, seen.extent, seen.packing))
            && self.commands == seen.commands
            && self.layers == seen.layers
            && self.behinds == seen.behinds
            && self.videos.iter().copied().eq(videos)
            && self.sprites == seen.sprites
    }

    fn take(&mut self, seen: &Seen) {
        self.from = Some((seen.region, seen.how, seen.extent, seen.packing));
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
        }
    }

    fn size(&self) -> (u32, u32) {
        (self.pictures[0].0.width(), self.pictures[0].0.height())
    }
}

impl Blurs {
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
        let behinds = list.backdrops();
        self.kept.truncate(behinds.len());
        if behinds.is_empty() || self.refused {
            return;
        }
        if self.tools.is_none() {
            self.tools = allowed(device, || Tools::new(device));
        }
        let Some(tools) = &self.tools else {
            self.refused = true;
            return;
        };
        self.kept.resize_with(behinds.len(), || None);
        let (commands, layers) = (list.commands(), list.layers());
        for (behind, kept) in behinds.iter().zip(&mut self.kept) {
            // The group it is in, the target that one covers, and the first
            // command that is not behind it.
            let group = behind.within.map(|i| &layers[i]);
            let (view, extent) = target(group.and_then(|l| l.within));
            let first = group.map_or(behind.command, |l| l.commands.start);
            let at = starts[behind.command];
            let mut shown = Shown {
                at,
                within: behind.within,
                make: None,
                covers: false,
            };
            let Some(region) = behind.region.intersection(extent) else {
                *kept = None;
                self.shown.push(shown);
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
                *kept = allowed(device, || Blur::new(device, tools, size));
            }
            let holds = kept.as_ref().is_some_and(|b| b.made.is(&seen));
            let source = if holds {
                None
            } else {
                allowed(device, || tools.reads(device, &tools.shrink, view))
            };
            let Some(blur) = kept.as_mut().filter(|_| holds || source.is_some()) else {
                self.refused = true;
                break;
            };
            if let Some(source) = source {
                blur.made.take(&seen);
                shown.make = Some((instances.len() as u32, source));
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
            // From a pixel where it is drawn to one of the small picture.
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
        if self.refused {
            self.shown.clear();
            self.kept.clear();
        }
    }

    pub fn shown(&self) -> &[Shown] {
        &self.shown
    }

    /// The last blur that hides all before it and needs none of it: the
    /// window's drawing starts there.
    pub fn first(&self) -> Option<&Shown> {
        self.shown
            .iter()
            .rev()
            .find(|b| b.covers && b.make.is_none())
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
