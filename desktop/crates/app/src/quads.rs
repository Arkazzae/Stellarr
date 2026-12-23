//! One ordered, instanced triangle strip draw for all shapes and glyphs.
use std::collections::HashMap;
use std::ops::Range;
use stellarr_ui::paint::{ART, ART_HEIGHT, ART_WIDTH, SPRITE_ROWS, SPRITE_SIDE, Surface};
use stellarr_ui::paint::{Layer, Rect, Video, Yuv};
use wgpu as w;

use crate::blur::Blurs;

pub type Instance = [f32; 18];

pub struct Quads {
    pipeline: w::RenderPipeline,
    textures: Option<Textures>,
    instances: Vec<Instance>,
    buffer: w::Buffer,
    /// Bytes the last frame wrote to the GPU: atlas rows, sprites and
    /// instances.
    uploaded: u64,
    videos: Videos,
    layers: Layers,
    blurs: Blurs,
    /// The revision of the kept pictures the sprite texture holds.
    kept: u64,
}

/// What every shape, letter and picture is drawn from.
struct Textures {
    /// The masks, and the revision of them it holds.
    atlas: w::Texture,
    revision: u64,
    art: w::Texture,
    /// The frame's own pictures, and below them the kept ones.
    sprites: w::Texture,
    group: w::BindGroup,
}

/// A texture for the frame's own pictures and `kept` rows of kept ones.
fn sprites(device: &w::Device, kept: u32) -> w::Texture {
    device.create_texture(&w::TextureDescriptor {
        label: Some("Dynamic RGBA sprites"),
        size: w::Extent3d {
            width: SPRITE_SIDE,
            height: SPRITE_ROWS + kept,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: w::TextureDimension::D2,
        format: w::TextureFormat::Rgba8Unorm,
        usage: w::TextureUsages::TEXTURE_BINDING
            | w::TextureUsages::COPY_DST
            | w::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// What the shader reads the three from.
fn group(
    device: &w::Device,
    pipeline: &w::RenderPipeline,
    textures: [&w::Texture; 3],
) -> w::BindGroup {
    let views = textures.map(|texture| texture.create_view(&Default::default()));
    let entries = [0, 1, 2].map(|i| w::BindGroupEntry {
        binding: i as u32,
        resource: w::BindingResource::TextureView(&views[i]),
    });
    device.create_bind_group(&w::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    })
}

impl Quads {
    pub fn new(device: &w::Device) -> Self {
        let pipeline = pipeline(
            device,
            "Stellarr UI",
            w::include_wgsl!("ui.wgsl"),
            "fragment",
            w::BlendState::ALPHA_BLENDING,
        );
        Self {
            pipeline,
            textures: None,
            instances: Vec::new(),
            buffer: vertex_buffer(device, 65536),
            uploaded: 0,
            videos: Videos::new(device),
            layers: Layers::new(device),
            blurs: Blurs::default(),
            kept: u64::MAX,
        }
    }

    pub fn reset(&mut self) {
        self.textures = None;
        self.kept = u64::MAX;
    }

    /// Bytes the last frame wrote to the GPU.
    pub fn uploaded(&self) -> u64 {
        self.uploaded
    }

    /// Makes the pipelines of the blur before a dialog needs them.
    pub fn ahead(&mut self, device: &w::Device) {
        self.blurs.ahead(device)
    }

    /// Whether the last frame left a blur for the next one to make, which
    /// is due though nothing else changes.
    pub fn unfinished(&self) -> bool {
        self.blurs.unfinished()
    }

    /// What its textures and buffer hold on the GPU, in bytes.
    pub fn bytes(&self) -> u64 {
        let texture = |t: &w::Texture| {
            u64::from(t.width())
                * u64::from(t.height())
                * u64::from(t.format().block_copy_size(None).unwrap_or(4))
        };
        self.buffer.size()
            + self.textures.as_ref().map_or(0, |s| {
                texture(&s.atlas) + texture(&s.art) + texture(&s.sprites)
            })
            + self.videos.bytes()
            + self.layers.bytes()
            + self.blurs.bytes()
    }

    pub fn draw(
        &mut self,
        device: &w::Device,
        queue: &w::Queue,
        encoder: &mut w::CommandEncoder,
        (target, target_width, target_height): (&w::TextureView, u32, u32),
        list: &Surface,
    ) {
        self.uploaded = 0;
        let (data, width, height) = list.atlas();
        let (kept, kept_rows, kept_used, kept_revision) = list.kept();
        // Another height for the kept pictures takes a new sprite texture.
        // The masks and the artwork stay where they are, and pictures that
        // the last frame left there move over on the GPU.
        if let Some(textures) = &mut self.textures
            && textures.sprites.height() != SPRITE_ROWS + kept_rows
        {
            let old = std::mem::replace(&mut textures.sprites, sprites(device, kept_rows));
            textures.group = group(
                device,
                &self.pipeline,
                [&textures.atlas, &textures.art, &textures.sprites],
            );
            let (clean, written) = list.kept_rows();
            if self.kept == clean {
                let kept = |texture| w::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: w::Origin3d {
                        x: 0,
                        y: SPRITE_ROWS,
                        z: 0,
                    },
                    aspect: w::TextureAspect::All,
                };
                // What this frame wrote goes in before the copy.
                let rows = written.start.min(old.height() - SPRITE_ROWS);
                if rows > 0 {
                    encoder.copy_texture_to_texture(
                        kept(&old),
                        kept(&textures.sprites),
                        w::Extent3d {
                            width: SPRITE_SIDE,
                            height: rows,
                            depth_or_array_layers: 1,
                        },
                    );
                }
            }
        }
        let textures = self.textures.get_or_insert_with(|| {
            let atlas = device.create_texture(&w::TextureDescriptor {
                label: Some("Glyph atlas"),
                size: w::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: w::TextureDimension::D2,
                format: w::TextureFormat::R8Unorm,
                usage: w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let art = device.create_texture(&w::TextureDescriptor {
                label: Some("Stellarr artwork"),
                size: w::Extent3d {
                    width: ART_WIDTH,
                    height: ART_HEIGHT,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: w::TextureDimension::D2,
                format: w::TextureFormat::Rgba8Unorm,
                usage: w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            self.uploaded += ART.len() as u64;
            queue.write_texture(
                art.as_image_copy(),
                ART,
                w::TexelCopyBufferLayout {
                    bytes_per_row: Some(4 * ART_WIDTH),
                    ..Default::default()
                },
                art.size(),
            );
            let sprites = sprites(device, kept_rows);
            Textures {
                group: group(device, &self.pipeline, [&atlas, &art, &sprites]),
                atlas,
                art,
                sprites,
                revision: u64::MAX,
            }
        });
        if textures.revision != list.atlas_revision() {
            // Holding the revision this frame started from, the texture
            // needs only the rows the frame wrote. No mask lies further down
            // than the atlas is used.
            let (clean, rows) = list.atlas_rows();
            let rows = if textures.revision == clean {
                rows
            } else {
                std::iter::once(0..list.atlas_used()).collect()
            };
            for rows in rows.into_iter().filter(|rows| !rows.is_empty()) {
                let mut dest = textures.atlas.as_image_copy();
                dest.origin.y = rows.start;
                self.uploaded += u64::from(rows.len() as u32 * width);
                queue.write_texture(
                    dest,
                    &data[(rows.start * width) as usize..(rows.end * width) as usize],
                    w::TexelCopyBufferLayout {
                        bytes_per_row: Some(width),
                        ..Default::default()
                    },
                    w::Extent3d {
                        width,
                        height: rows.len() as u32,
                        depth_or_array_layers: 1,
                    },
                );
            }
            textures.revision = list.atlas_revision();
        }
        let data = list.sprites();
        let stride = 2048 * 4;
        let rows = data.len() / stride;
        for (start, width, height) in [(0, 2048, rows), (rows, (data.len() % stride) / 4, 1)] {
            if width == 0 || height == 0 {
                continue;
            }
            let mut dest = textures.sprites.as_image_copy();
            dest.origin.y = start as u32;
            self.uploaded += (width * height * 4) as u64;
            queue.write_texture(
                dest,
                &data[start * stride..],
                w::TexelCopyBufferLayout {
                    bytes_per_row: Some(stride as u32),
                    ..Default::default()
                },
                w::Extent3d {
                    width: width as u32,
                    height: height as u32,
                    depth_or_array_layers: 1,
                },
            );
        }
        if self.kept != kept_revision {
            // Holding the revision this frame started from, the texture
            // needs only the kept rows the frame wrote.
            let (clean, rows) = list.kept_rows();
            let rows = if self.kept == clean {
                rows
            } else {
                0..kept_used
            };
            let row = SPRITE_SIDE as usize * 4;
            if !rows.is_empty() {
                let mut dest = textures.sprites.as_image_copy();
                dest.origin.y = SPRITE_ROWS + rows.start;
                self.uploaded += (rows.len() * row) as u64;
                queue.write_texture(
                    dest,
                    &kept[rows.start as usize * row..rows.end as usize * row],
                    w::TexelCopyBufferLayout {
                        bytes_per_row: Some(row as u32),
                        ..Default::default()
                    },
                    w::Extent3d {
                        width: SPRITE_SIDE,
                        height: rows.len() as u32,
                        depth_or_array_layers: 1,
                    },
                );
            }
            self.kept = kept_revision;
        }
        self.instances.clear();
        // Commands are in device pixels, one to a pixel of the target; what
        // lies past its edges is cut off.
        let [sx, sy] = clip_space(target_width, target_height);
        for cmd in list.commands() {
            let r = cmd.rect;
            let Some(c) = r.intersection(cmd.clip) else {
                continue;
            };
            let t = cmd.color;
            let (x, y) = cmd.mask.map_or((-1., -1.), |(x, y)| (x as f32, y as f32));
            // A shadow has neither stroke nor mask: its two lengths take
            // their places. From -2 down the mask's first says how far below
            // its box one falls that stays outside it.
            let (stroke, x, y) = match cmd.shadow() {
                Some((sigma, reach)) => {
                    let x = cmd.around().map_or(-1., |drop| -2. - drop as f32);
                    (sigma, x, reach as f32)
                }
                None => (cmd.stroke.unwrap_or(0) as f32, x, y),
            };
            // Negative shape.x selects the immutable picture texture. Reuse
            // the colour slot for its source rectangle, keeping the stride,
            // and the stroke slot for a sprite's corner radius.
            let (radius, color) = if let Some(src) = cmd.picture {
                (
                    -1. - cmd.radius as f32,
                    [
                        src.x as f32,
                        src.y as f32,
                        src.width as f32,
                        src.height as f32,
                    ],
                )
            } else {
                (
                    cmd.radius as f32,
                    [t.r, t.g, t.b, t.a].map(|v| v as f32 / 255.),
                )
            };
            self.instances.push([
                r.x as f32,
                r.y as f32,
                r.width as f32,
                r.height as f32,
                c.x as f32,
                c.y as f32,
                c.width as f32,
                c.height as f32,
                radius,
                stroke,
                x,
                y,
                color[0],
                color[1],
                color[2],
                color[3],
                sx,
                sy,
            ]);
        }
        self.videos.prepare(
            (device, queue),
            list.videos(),
            list.commands(),
            &mut self.instances,
            &mut self.uploaded,
        );
        let count = self.instances.len() as u32;
        // Where each command's instance is: one with nothing to draw has none.
        let starts = if list.layers().is_empty() && list.backdrops().is_empty() {
            Vec::new()
        } else {
            let mut at = 0;
            let commands = list.commands().iter().map(|c| {
                let start = at;
                at += u32::from(c.rect.intersection(c.clip).is_some());
                start
            });
            commands.chain([count]).collect()
        };
        self.layers.prepare(
            device,
            list,
            (target_width, target_height),
            &starts,
            &mut self.instances,
            &self.videos.runs,
        );
        let pool = &self.layers.pool;
        self.blurs.prepare(
            device,
            list,
            &starts,
            &mut self.instances,
            |group| match group {
                Some(i) => {
                    let Rect {
                        x,
                        y,
                        width,
                        height,
                    } = list.layers()[i].area;
                    let Sheet { texture, view, .. } = &pool[i];
                    let (width, height) =
                        (width.min(texture.width()), height.min(texture.height()));
                    (view, Rect::new(x, y, width, height))
                }
                None => (target, Rect::new(0, 0, target_width, target_height)),
            },
        );
        let bytes = bytemuck::cast_slice(&self.instances);
        if bytes.len() as u64 > self.buffer.size() {
            self.buffer = vertex_buffer(device, bytes.len().next_power_of_two() as u64);
        }
        self.uploaded += bytes.len() as u64;
        queue.write_buffer(&self.buffer, 0, bytes);
        let frame = Frame {
            pipeline: &self.pipeline,
            group: &textures.group,
            buffer: &self.buffer,
            videos: &self.videos,
            layers: &self.layers,
            blurs: &self.blurs,
            target,
            count,
        };
        frame.draw(encoder, None);
    }
}

/// A prepared frame, on its way to the GPU.
struct Frame<'a> {
    pipeline: &'a w::RenderPipeline,
    group: &'a w::BindGroup,
    buffer: &'a w::Buffer,
    videos: &'a Videos,
    layers: &'a Layers,
    blurs: &'a Blurs,
    target: &'a w::TextureView,
    /// The commands' instances; those that place the groups come after.
    count: u32,
}

/// What a target takes among its own instances.
#[derive(Clone, Copy)]
enum Part {
    /// A group's picture.
    Group(usize),
    /// A blur of what the target holds so far.
    Blur(usize),
}

impl Frame<'_> {
    /// Draws a group into its picture, or the window for None: first the
    /// groups inside it, so their pictures are there to be placed. Where
    /// something shows what lies behind it blurred, the pass ends, the blur
    /// is made from what is drawn so far, and another pass goes on.
    fn draw(&self, encoder: &mut w::CommandEncoder, at: Option<usize>) {
        let (view, clear, mut instances) = match at {
            Some(i) => (
                &self.layers.pool[i].view,
                w::Color::TRANSPARENT,
                self.layers.shown[i].instances.clone(),
            ),
            None => (self.target, w::Color::BLACK, 0..self.count),
        };
        // A kept blur over all of the window: what it hides stays undrawn.
        if at.is_none()
            && let Some(blur) = self.blurs.first()
        {
            instances.start = blur.at;
        }
        let groups = self.layers.shown.iter().enumerate();
        let groups = groups.filter(|(_, l)| l.within == at && l.instances.start >= instances.start);
        let groups = groups.map(|(i, l)| (l.instances.clone(), Part::Group(i)));
        let blurs = self.blurs.shown().iter().enumerate();
        let blurs = blurs.filter(|(_, b)| b.within == at && b.at >= instances.start);
        let blurs = blurs.map(|(i, b)| (b.at..b.at + 1, Part::Blur(i)));
        let mut parts: Vec<_> = groups.chain(blurs).collect();
        parts.sort_by_key(|(range, _)| range.start);
        for &(_, part) in &parts {
            if let Part::Group(i) = part
                && self.behind(i).next().is_none()
            {
                self.draw(encoder, Some(i));
            }
        }
        let mut pass = self.pass(encoder, view, at, w::LoadOp::Clear(clear));
        let mut start = instances.start;
        for (range, part) in parts {
            self.videos
                .draw(&mut pass, self.pipeline, self.group, start..range.start);
            start = range.end;
            match part {
                Part::Group(i) => {
                    if self.behind(i).next().is_some() {
                        drop(pass);
                        for blur in self.behind(i) {
                            self.blurs.make(encoder, self.buffer, blur);
                        }
                        self.draw(encoder, Some(i));
                        pass = self.pass(encoder, view, at, w::LoadOp::Load);
                    }
                    let place = self.count + i as u32;
                    pass.set_pipeline(&self.layers.pipeline);
                    pass.set_bind_group(0, &self.layers.pool[i].group, &[]);
                    pass.draw(0..4, place..place + 1);
                }
                Part::Blur(i) => {
                    // One in a group shows what lies behind the group,
                    // which made it before this began.
                    if at.is_none() && self.blurs.waits(i) {
                        drop(pass);
                        self.blurs.make(encoder, self.buffer, i);
                        pass = self.pass(encoder, view, at, w::LoadOp::Load);
                    }
                    self.blurs.draw(&mut pass, i);
                }
            }
            pass.set_pipeline(self.pipeline);
            pass.set_bind_group(0, self.group, &[]);
        }
        self.videos
            .draw(&mut pass, self.pipeline, self.group, start..instances.end);
    }

    /// The blurs in group `i` that are still to be made from what lies
    /// behind it.
    fn behind(&self, i: usize) -> impl Iterator<Item = usize> {
        let shown = self.blurs.shown().iter().enumerate();
        shown
            .filter(move |(b, shown)| shown.within == Some(i) && self.blurs.waits(*b))
            .map(|(b, _)| b)
    }

    /// A pass onto a target with the UI's pipeline set.
    fn pass<'e>(
        &self,
        encoder: &'e mut w::CommandEncoder,
        view: &w::TextureView,
        at: Option<usize>,
        load: w::LoadOp<w::Color>,
    ) -> w::RenderPass<'e> {
        let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
            label: Some(if at.is_some() { "Group" } else { "Chat" }),
            color_attachments: &[Some(w::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: w::Operations {
                    load,
                    store: w::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(self.pipeline);
        pass.set_bind_group(0, self.group, &[]);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        pass
    }
}

/// What takes a target's pixels to clip space.
pub fn clip_space(width: u32, height: u32) -> [f32; 2] {
    [2. / width as f32, -2. / height as f32]
}

/// A pipeline that draws each [Instance] as a strip of its shader's, with
/// one of the shader's fragment entry points.
pub fn pipeline(
    device: &w::Device,
    label: &str,
    shader: w::ShaderModuleDescriptor<'_>,
    fragment: &str,
    blend: w::BlendState,
) -> w::RenderPipeline {
    let shader = device.create_shader_module(shader);
    let attributes = w::vertex_attr_array![
        0 => Float32x4,
        1 => Float32x4,
        2 => Float32x4,
        3 => Float32x4,
        4 => Float32x2,
    ];
    device.create_render_pipeline(&w::RenderPipelineDescriptor {
        label: Some(label),
        layout: None,
        vertex: w::VertexState {
            module: &shader,
            entry_point: Some("vertex"),
            compilation_options: Default::default(),
            buffers: &[w::VertexBufferLayout {
                array_stride: size_of::<Instance>() as u64,
                step_mode: w::VertexStepMode::Instance,
                attributes: &attributes,
            }],
        },
        primitive: w::PrimitiveState {
            topology: w::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(w::FragmentState {
            module: &shader,
            entry_point: Some(fragment),
            compilation_options: Default::default(),
            targets: &[Some(w::ColorTargetState {
                format: w::TextureFormat::Rgba8Unorm,
                blend: Some(blend),
                write_mask: w::ColorWrites::ALL,
            })],
        }),
        multiview: None,
        cache: None,
    })
}

fn vertex_buffer(device: &w::Device, size: u64) -> w::Buffer {
    device.create_buffer(&w::BufferDescriptor {
        label: Some("UI instances"),
        size,
        usage: w::BufferUsages::VERTEX | w::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// Video pictures: a pipeline of their own, and one set of plane textures
/// per stream that takes each picture once.
struct Videos {
    pipeline: w::RenderPipeline,
    streams: HashMap<u64, Planes>,
    /// This frame's video instances, in order, with the stream each
    /// draws: None for a picture the GPU cannot hold, drawn by neither.
    runs: Vec<(u32, Option<u64>)>,
    /// Draws so far, to tell how long a stream has gone unseen.
    draws: u64,
}

/// One stream's Y, U and V planes and the picture they hold.
struct Planes {
    size: (u32, u32),
    serial: Option<u64>,
    textures: [w::Texture; 3],
    group: w::BindGroup,
    last_used: u64,
}

/// What the instance loop makes of a video's placeholder: no corners, no
/// mask and a transparent colour.
const PLACEHOLDER: [f32; 8] = [0., 0., -1., -1., 0., 0., 0., 0.];

impl Videos {
    /// Draws a stream may go unseen before its planes are let go.
    const KEEP: u64 = 120;

    fn new(device: &w::Device) -> Self {
        let pipeline = pipeline(
            device,
            "Stellarr video",
            w::include_wgsl!("video.wgsl"),
            "fragment",
            w::BlendState::ALPHA_BLENDING,
        );
        Self {
            pipeline,
            streams: HashMap::new(),
            runs: Vec::new(),
            draws: 0,
        }
    }

    fn bytes(&self) -> u64 {
        self.streams.values().map(Planes::bytes).sum()
    }

    /// Turns each video's placeholder instance into the video's, uploading
    /// a picture's planes only when its serial is new, then lets go of the
    /// streams unseen for [Self::KEEP] draws.
    fn prepare(
        &mut self,
        (device, queue): (&w::Device, &w::Queue),
        videos: &[Video],
        commands: &[stellarr_ui::paint::Command],
        instances: &mut [Instance],
        uploaded: &mut u64,
    ) {
        self.draws += 1;
        self.runs.clear();
        // The instance loop leaves out a command with nothing to draw:
        // count those to find each placeholder's instance.
        let (mut seen, mut skipped) = (0, 0);
        for video in videos {
            let Some(before) = commands.get(seen..video.command) else {
                continue;
            };
            skipped += before
                .iter()
                .filter(|c| c.rect.intersection(c.clip).is_none())
                .count();
            seen = video.command;
            let index = video.command - skipped;
            // Anything but a placeholder there means the count went wrong:
            // the UI's own instance stays as it is.
            let Some(instance) = instances.get_mut(index) else {
                continue;
            };
            if instance[8..16] != PLACEHOLDER {
                continue;
            }
            let stream = self.upload(device, queue, &video.frame, uploaded);
            if stream.is_some() {
                let (r, d) = (video.rect, video.dest);
                let radius = video.radius.min(r.width.min(r.height) / 2);
                instance[8..16].copy_from_slice(&[
                    radius as f32,
                    video.frame.colours.code() as f32,
                    d.x as f32,
                    d.y as f32,
                    d.width as f32,
                    d.height as f32,
                    0.,
                    0.,
                ]);
            }
            self.runs.push((index as u32, stream));
        }
        let draws = self.draws;
        self.streams
            .retain(|_, set| draws - set.last_used < Self::KEEP);
    }

    /// The stream's planes, holding `frame` now; None for a malformed
    /// frame or one larger than the GPU's textures, which draws nothing:
    /// a texture past the limit would lose the device.
    fn upload(
        &mut self,
        device: &w::Device,
        queue: &w::Queue,
        frame: &Yuv,
        uploaded: &mut u64,
    ) -> Option<u64> {
        let planes = frame.planes()?;
        let limit = device.limits().max_texture_dimension_2d;
        if frame.width > limit || frame.height > limit {
            return None;
        }
        let size = (frame.width, frame.height);
        let set = self
            .streams
            .entry(frame.stream)
            .or_insert_with(|| Planes::new(device, &self.pipeline, size));
        if set.size != size {
            *set = Planes::new(device, &self.pipeline, size);
        }
        if set.serial != Some(frame.serial) {
            for (texture, data) in set.textures.iter().zip(planes) {
                // A texture write needs no aligned rows, unlike a copy
                // from a buffer.
                queue.write_texture(
                    texture.as_image_copy(),
                    data,
                    w::TexelCopyBufferLayout {
                        bytes_per_row: Some(texture.width()),
                        ..Default::default()
                    },
                    texture.size(),
                );
                *uploaded += data.len() as u64;
            }
            set.serial = Some(frame.serial);
        }
        set.last_used = self.draws;
        Some(frame.stream)
    }

    /// Draws `instances` of the UI in runs with each video between them on
    /// its own pipeline, so what comes after a video stays on top of it.
    fn draw(
        &self,
        pass: &mut w::RenderPass<'_>,
        ui: &w::RenderPipeline,
        group: &w::BindGroup,
        instances: Range<u32>,
    ) {
        let mut start = instances.start;
        for &(at, stream) in self.runs.iter().filter(|(at, _)| instances.contains(at)) {
            if start < at {
                pass.draw(0..4, start..at);
            }
            if let Some(set) = stream.and_then(|s| self.streams.get(&s)) {
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &set.group, &[]);
                pass.draw(0..4, at..at + 1);
                pass.set_pipeline(ui);
                pass.set_bind_group(0, group, &[]);
            }
            start = at + 1;
        }
        if start < instances.end {
            pass.draw(0..4, start..instances.end);
        }
    }
}

impl Planes {
    fn new(device: &w::Device, pipeline: &w::RenderPipeline, (width, height): (u32, u32)) -> Self {
        let half = (width.div_ceil(2), height.div_ceil(2));
        let textures = [(width, height), half, half].map(|(width, height)| {
            device.create_texture(&w::TextureDescriptor {
                label: Some("Video plane"),
                size: w::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: w::TextureDimension::D2,
                format: w::TextureFormat::R8Unorm,
                usage: w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        });
        let views = textures
            .each_ref()
            .map(|t| t.create_view(&Default::default()));
        let entries: [w::BindGroupEntry; 3] = std::array::from_fn(|i| w::BindGroupEntry {
            binding: i as u32,
            resource: w::BindingResource::TextureView(&views[i]),
        });
        let group = device.create_bind_group(&w::BindGroupDescriptor {
            label: Some("Video planes"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        Self {
            size: (width, height),
            serial: None,
            textures,
            group,
            last_used: 0,
        }
    }

    fn bytes(&self) -> u64 {
        self.textures
            .iter()
            .map(|t| u64::from(t.width()) * u64::from(t.height()))
            .sum()
    }
}

/// The pictures groups are drawn into before they go in their places, and
/// the pipeline that puts them there.
struct Layers {
    pipeline: w::RenderPipeline,
    /// This frame's groups, inner ones first, and a picture for each.
    shown: Vec<Shown>,
    pool: Vec<Sheet>,
}

/// One group of this frame.
struct Shown {
    instances: Range<u32>,
    within: Option<usize>,
}

/// A picture a group is drawn into, kept while groups are moving.
struct Sheet {
    texture: w::Texture,
    view: w::TextureView,
    group: w::BindGroup,
}

impl Layers {
    fn new(device: &w::Device) -> Self {
        Self {
            pipeline: pipeline(
                device,
                "Stellarr group",
                w::include_wgsl!("layer.wgsl"),
                "fragment",
                w::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
            ),
            shown: Vec::new(),
            pool: Vec::new(),
        }
    }

    fn bytes(&self) -> u64 {
        self.pool
            .iter()
            .map(|s| 4 * u64::from(s.texture.width()) * u64::from(s.texture.height()))
            .sum()
    }

    /// Moves each group's instances to its own picture and adds one for
    /// each group that puts the picture in its place. `starts` gives a
    /// command's place among the instances. A frame without groups lets the
    /// pictures go.
    fn prepare(
        &mut self,
        device: &w::Device,
        list: &Surface,
        (width, height): (u32, u32),
        starts: &[u32],
        instances: &mut Vec<Instance>,
        videos: &[(u32, Option<u64>)],
    ) {
        let layers = list.layers();
        self.shown.clear();
        self.pool.truncate(layers.len());
        if layers.is_empty() {
            return;
        }
        for (i, layer) in layers.iter().enumerate() {
            let range = starts[layer.commands.start]..starts[layer.commands.end];
            self.sheet(device, i, layer.area);
            let texture = &self.pool[i].texture;
            let scale = clip_space(texture.width(), texture.height());
            let (x, y) = (layer.area.x as f32, layer.area.y as f32);
            // What lies between the groups inside this one is its own.
            let inner = self.shown.iter().filter(|l| l.within == Some(i));
            let mut start = range.start;
            for next in inner
                .map(|l| l.instances.clone())
                .chain(std::iter::once(range.end..range.end))
            {
                for at in start..next.start {
                    let instance = &mut instances[at as usize];
                    instance[0] -= x;
                    instance[1] -= y;
                    instance[4] -= x;
                    instance[5] -= y;
                    // A video's instance also says where its picture lies.
                    if videos
                        .iter()
                        .any(|&(v, stream)| v == at && stream.is_some())
                    {
                        instance[10] -= x;
                        instance[11] -= y;
                    }
                    instance[16..].copy_from_slice(&scale);
                }
                start = next.end;
            }
            self.shown.push(Shown {
                instances: range,
                within: layer.within,
            });
        }
        for layer in layers {
            let Layer { area, clip, .. } = layer;
            // Where it goes in the group it is in, or in the window.
            let (x, y, scale) = match layer.within {
                Some(i) => {
                    let texture = &self.pool[i].texture;
                    let scale = clip_space(texture.width(), texture.height());
                    (layers[i].area.x as f32, layers[i].area.y as f32, scale)
                }
                None => (0., 0., clip_space(width, height)),
            };
            let [a, b, c, d] = layer.back;
            instances.push([
                a,
                b,
                c,
                d,
                clip.x as f32 - x,
                clip.y as f32 - y,
                clip.width as f32,
                clip.height as f32,
                layer.shift[0] + a * x + b * y - area.x as f32,
                layer.shift[1] + c * x + d * y - area.y as f32,
                layer.opacity,
                0.,
                area.width as f32,
                area.height as f32,
                0.,
                0.,
                scale[0],
                scale[1],
            ]);
        }
    }

    /// Makes picture `i` hold `area`, keeping one that does. The GPU's
    /// largest texture cuts an area larger still.
    fn sheet(&mut self, device: &w::Device, i: usize, area: Rect) {
        let limit = device.limits().max_texture_dimension_2d;
        let side = |length: u32| length.next_multiple_of(64).min(limit);
        let (width, height) = (side(area.width), side(area.height));
        if self
            .pool
            .get(i)
            .is_some_and(|s| s.texture.width() >= width && s.texture.height() >= height)
        {
            return;
        }
        let texture = device.create_texture(&w::TextureDescriptor {
            label: Some("Group"),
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
        let group = device.create_bind_group(&w::BindGroupDescriptor {
            label: Some("Group"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[w::BindGroupEntry {
                binding: 0,
                resource: w::BindingResource::TextureView(&view),
            }],
        });
        let sheet = Sheet {
            texture,
            view,
            group,
        };
        match self.pool.get_mut(i) {
            Some(slot) => *slot = sheet,
            None => self.pool.push(sheet),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    use stellarr_ui::motion::Pose;
    use stellarr_ui::paint::{Backdrop, Color, Colours, Fit, Matrix, Picture};

    const W: u32 = 1600;
    const H: u32 = 1200;
    /// The planes of one 1920 by 1080 picture and one 1280 by 720.
    const PLANES: u64 = 1920 * 1080 * 3 / 2 + 1280 * 720 * 3 / 2;
    /// The kept pictures' canvas.
    const KEPT_W: u32 = 640;
    const KEPT_H: u32 = 480;
    /// Bytes of one row of the sprite texture.
    const ROW: u64 = SPRITE_SIDE as u64 * 4;

    /// A device with no window, and the adapter's name.
    fn headless() -> (w::Device, w::Queue, String) {
        let instance = w::Instance::new(&w::InstanceDescriptor::from_env_or_default());
        let adapter = [false, true]
            .into_iter()
            .find_map(|fallback| {
                pollster::block_on(instance.request_adapter(&w::RequestAdapterOptions {
                    force_fallback_adapter: fallback,
                    ..Default::default()
                }))
                .ok()
            })
            .expect("no adapter: for lavapipe set VK_ICD_FILENAMES and WGPU_BACKEND=vulkan");
        let info = adapter.get_info();
        let (device, queue) = pollster::block_on(adapter.request_device(&w::DeviceDescriptor {
            required_limits:
                w::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .expect("device");
        (device, queue, format!("{} ({:?})", info.name, info.backend))
    }

    fn canvas(device: &w::Device, width: u32, height: u32) -> w::Texture {
        device.create_texture(&w::TextureDescriptor {
            label: Some("Test canvas"),
            size: w::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: w::TextureDimension::D2,
            format: w::TextureFormat::Rgba8Unorm,
            usage: w::TextureUsages::RENDER_ATTACHMENT
                | w::TextureUsages::TEXTURE_BINDING
                | w::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
    }

    fn render(
        (device, queue): (&w::Device, &w::Queue),
        quads: &mut Quads,
        target: &w::Texture,
        list: &Surface,
    ) {
        let view = target.create_view(&Default::default());
        let mut encoder = device.create_command_encoder(&Default::default());
        let size = (&view, target.width(), target.height());
        quads.draw(device, queue, &mut encoder, size, list);
        queue.submit([encoder.finish()]);
    }

    /// The canvas, tightly packed.
    fn read(device: &w::Device, queue: &w::Queue, target: &w::Texture) -> Vec<u8> {
        let row = target.width() * 4;
        let stride = row.next_multiple_of(w::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = device.create_buffer(&w::BufferDescriptor {
            label: Some("Test readback"),
            size: u64::from(stride) * u64::from(target.height()),
            usage: w::BufferUsages::COPY_DST | w::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            w::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: w::TexelCopyBufferLayout {
                    bytes_per_row: Some(stride),
                    ..Default::default()
                },
            },
            target.size(),
        );
        queue.submit([encoder.finish()]);
        let slice = buffer.slice(..);
        slice.map_async(w::MapMode::Read, |result| result.expect("readback"));
        device.poll(w::PollType::Wait).expect("poll");
        let bytes = slice.get_mapped_range();
        bytes
            .chunks_exact(stride as usize)
            .flat_map(|line| &line[..row as usize])
            .copied()
            .collect()
    }

    /// Ramps, one-texel lines, sharp blocks, a thin grid and saturated
    /// colour blocks; the serial moves them.
    fn picture(width: u32, height: u32, stream: u64, serial: u64) -> Yuv {
        let (w, h) = (width as usize, height as usize);
        let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
        let shift = serial as usize * 37;
        let mut data = Vec::with_capacity(w * h + 2 * cw * ch);
        for y in 0..h {
            data.extend((0..w).map(|x| match 4 * y / h {
                0 => 16 + ((x + shift) * 219 / w % 220) as u8,
                1 if x < w / 2 => [235, 16][x % 2],
                1 => [235, 16][y % 2],
                2 => [220, 30][((x + shift) / 24 + y / 24) % 2],
                _ if x % 64 == 0 || y % 48 == 0 => 235,
                _ => 16 + (y * 200 / h) as u8,
            }));
        }
        let colours: [(u8, u8); 7] = [
            (90, 240),
            (54, 34),
            (240, 110),
            (128, 128),
            (16, 146),
            (166, 16),
            (200, 200),
        ];
        for plane in 0..2 {
            for y in 0..ch {
                data.extend((0..cw).map(|x| {
                    let (u, v) = if 4 * y < ch {
                        let ramp = 16 + (x * 224 / cw) as u8;
                        (ramp, 255 - ramp)
                    } else {
                        colours[(x / 20 + 3 * (y / 20) + shift) % colours.len()]
                    };
                    if plane == 0 { u } else { v }
                }));
            }
        }
        Yuv {
            width,
            height,
            stream,
            serial,
            colours: Colours::default(),
            data: data.into(),
        }
    }

    fn scene(s: &mut Surface, big: &Yuv, small: &Yuv) {
        s.fill(Rect::new(0, 0, W, H), Color::rgb(24, 26, 33));
        // About 0.55 of the picture, cropped at the sides, rounded.
        assert!(s.video(Rect::new(20, 20, 1000, 620), big, Fit::Cover, 24));
        // Whole in a square, with bars above and below.
        assert!(s.video(Rect::new(1040, 20, 540, 540), big, Fit::Contain, 40));
        // A tile a sixth of the picture: three taps a side.
        assert!(s.video(Rect::new(1040, 580, 320, 180), big, Fit::Cover, 12));
        // Whole in a tall rectangle, and in a wide one with side bars.
        assert!(s.video(Rect::new(1380, 580, 200, 300), small, Fit::Contain, 16));
        assert!(s.video(Rect::new(1240, 900, 340, 100), small, Fit::Contain, 16));
        // At its own size, cut by a clip and by the canvas's edge.
        s.with_clip(Rect::new(0, 660, 1200, H), |s| {
            assert!(s.video(Rect::new(20, 660, 1280, 720), small, Fit::Cover, 0));
        });
        // A veil and a name over that one and a wash over the first:
        // painter's order keeps them on top.
        s.fill(Rect::new(20, 1000, 1180, 200), Color::rgba(0, 0, 0, 140));
        s.rounded(Rect::new(40, 1020, 220, 40), 12, Color::rgb(240, 240, 250));
        s.fill(Rect::new(500, 300, 300, 120), Color::rgba(200, 40, 40, 200));
    }

    /// The largest channel difference, how many pixels differ at all, and
    /// where the largest is.
    fn compare(gpu: &[u8], cpu: &Surface) -> (u8, usize, String) {
        assert_eq!(
            gpu.len(),
            cpu.pixels().len(),
            "the canvas and the CPU differ in size"
        );
        let mut worst = (0, 0, String::new());
        let width = cpu.device_width() as usize;
        let pixels = gpu.as_chunks::<4>().0.iter();
        let pixels = pixels.zip(cpu.pixels().as_chunks::<4>().0);
        for (i, (g, c)) in pixels.enumerate() {
            let delta = g.iter().zip(c).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            worst.1 += usize::from(delta > 0);
            if delta > worst.0 {
                let (x, y) = (i % width, i / width);
                worst.0 = delta;
                worst.2 = format!("({x}, {y}): gpu {g:?}, cpu {c:?}");
            }
        }
        worst
    }

    #[test]
    #[ignore = "needs a GPU, or lavapipe through VK_ICD_FILENAMES and WGPU_BACKEND=vulkan"]
    fn video_on_a_scaled_surface_draws_as_the_cpu_does() {
        let (device, queue, name) = headless();
        println!("adapter: {name}");
        let mut quads = Quads::new(&device);
        let (big, small) = (picture(1920, 1080, 1, 1), picture(1280, 720, 2, 1));
        let mut list = Surface::scaled_recorder(W, H, 1.5, 8192);
        scene(&mut list, &big, &small);
        assert_eq!(list.videos().len(), 6);
        let target = canvas(&device, list.device_width(), list.device_height());
        render((&device, &queue), &mut quads, &target, &list);
        let mut cpu = Surface::scaled(W, H, 1.5);
        scene(&mut cpu, &big, &small);
        assert_eq!((cpu.device_width(), cpu.device_height()), (2400, 1800));
        let (delta, differ, at) = compare(&read(&device, &queue, &target), &cpu);
        println!(
            "at 150 %: max channel delta {delta}, {differ} of 2400 x 1800 pixels differ; worst at {at}"
        );
        assert!(delta <= 2, "GPU differs from the CPU by {delta} at {at}");
    }

    /// Groups moved, scaled, turned and faded, one in another, with text,
    /// a shadow, a picture and a video in them.
    fn grouped(s: &mut Surface, photo: &[u8], video: &Yuv) {
        s.clear(Color::rgb(24, 26, 33));
        let text = |s: &mut Surface, x, y, size| {
            stellarr_ui::text::draw(s, x, y, "Pokój główny", size, Color::rgb(230, 231, 235))
        };
        let card = Rect::new(40, 30, 260, 180);
        let opening = Pose::faded(0.6).moved(0., 5.3).scaled(0.985);
        s.group(opening, card, |s| {
            s.shadow(card, 12, 8, 32, Color::rgba(0, 0, 0, 120));
            s.rounded(card, 12, Color::rgb(40, 44, 52));
            text(s, 60, 50, 15);
            assert!(s.bitmap(Rect::new(60, 80, 64, 64), 64, 64, photo, true));
            let chip = Rect::new(150, 90, 120, 60);
            s.group(Pose::faded(0.7).scaled(1.2), chip, |s| {
                s.rounded(chip, 8, Color::rgba(88, 101, 242, 200));
                text(s, 160, 100, 13);
            });
            text(s, 60, 170, 13);
        });
        // A shadow that stays outside the glass it falls from.
        let glass = Rect::new(440, 40, 140, 52);
        s.shadow_around(glass, 18, 14, 40, Color::rgba(0, 0, 0, 128));
        s.rounded(glass, 18, Color::rgba(88, 101, 242, 60));
        let spinner = Rect::new(340, 40, 60, 60);
        s.group(Pose::REST.turned(37.), spinner, |s| {
            s.rounded(spinner, 10, Color::rgb(200, 60, 60));
        });
        // Cut by a clip and by the window's edge.
        s.with_clip(Rect::new(330, 120, 90, 200), |s| {
            let list = Rect::new(320, 110, 180, 100);
            s.group(Pose::faded(0.5).moved(-7.5, 0.), list, |s| {
                s.fill(list, Color::rgb(60, 180, 120));
                text(s, 340, 130, 14);
            });
        });
        let film = Rect::new(300, 230, 320, 180);
        s.group(Pose::faded(0.8).scaled(0.9), film, |s| {
            assert!(s.video(film, video, Fit::Cover, 12));
            s.fill(Rect::new(320, 380, 200, 20), Color::rgba(0, 0, 0, 140));
        });
        text(s, 40, 300, 15);
    }

    #[test]
    #[ignore = "needs a GPU, or lavapipe through VK_ICD_FILENAMES and WGPU_BACKEND=vulkan"]
    fn groups_draw_as_the_cpu_does() {
        let (device, queue, name) = headless();
        println!("adapter: {name}");
        let (photo, video) = (photo(64, 64, 40), picture(1280, 720, 1, 1));
        for scale in [1., 1.25, 1.5, 2.] {
            let mut quads = Quads::new(&device);
            let mut list = Surface::scaled_recorder(560, 420, scale, 8192);
            grouped(&mut list, &photo, &video);
            assert_eq!(list.layers().len(), 5);
            let target = canvas(&device, list.device_width(), list.device_height());
            let bare = quads.bytes();
            render((&device, &queue), &mut quads, &target, &list);
            let mut cpu = Surface::scaled(560, 420, scale);
            grouped(&mut cpu, &photo, &video);
            let (delta, differ, at) = compare(&read(&device, &queue, &target), &cpu);
            println!(
                "groups at {scale}: max channel delta {delta}, {differ} of {} pixels differ; worst at {at}",
                cpu.device_width() * cpu.device_height()
            );
            assert!(delta <= 3, "GPU differs from the CPU by {delta} at {at}");
            // A frame without groups keeps no picture for them.
            let held = quads.layers.bytes();
            assert!(held > 0 && quads.bytes() > bare + held);
            list.reset();
            list.clear(Color::rgb(24, 26, 33));
            render((&device, &queue), &mut quads, &target, &list);
            assert_eq!(quads.layers.bytes(), 0);
        }
    }

    #[test]
    #[ignore = "needs a GPU, or lavapipe through VK_ICD_FILENAMES and WGPU_BACKEND=vulkan"]
    fn a_closed_overlay_goes_out_as_the_cpu_draws_it() {
        use stellarr_ui::motion::{Pose, Reduce};
        let (device, queue, name) = headless();
        println!("adapter: {name}");
        let (photo, video) = (photo(64, 64, 40), picture(1280, 720, 1, 1));
        let area = Rect::new(0, 0, 560, 420);
        // Another room under it, whose sprite takes the first one's place.
        let room = |s: &mut Surface, side: i32| {
            s.clear(Color::rgb(90, 20, 40));
            let at = Rect::new(500, 8, side as u32, side as u32);
            assert!(s.bitmap(at, 64, 64, &photo, true));
        };
        for scale in [1., 1.5] {
            let mut quads = Quads::new(&device);
            let mut list = Surface::scaled_recorder(560, 420, scale, 8192);
            let target = canvas(&device, list.device_width(), list.device_height());
            for (now, open) in [(0, true), (16, false), (32, false)] {
                list.frame(now, Reduce::Off);
                list.reset();
                room(&mut list, 10 + now as i32);
                let pose = Pose::faded(1. - now as f32 / 64.);
                list.group(pose, area, |s| {
                    s.again("card", 0, open, |s| grouped(s, &photo, &video))
                });
                render((&device, &queue), &mut quads, &target, &list);
                let mut cpu = Surface::scaled(560, 420, scale);
                room(&mut cpu, 10 + now as i32);
                cpu.group(pose, area, |s| grouped(s, &photo, &video));
                let (delta, differ, at) = compare(&read(&device, &queue, &target), &cpu);
                println!(
                    "exit at {scale}, {now} ms: max channel delta {delta}, {differ} pixels differ; worst at {at}"
                );
                assert!(delta <= 3, "GPU differs from the CPU by {delta} at {at}");
            }
        }
    }

    /// Opaque pixels no two neighbours share, so a picture read one texel
    /// off shows.
    fn photo(width: u32, height: u32, seed: u32) -> Vec<u8> {
        (0..height)
            .flat_map(|y| {
                (0..width).flat_map(move |x| {
                    [
                        (x * 7 + y * 3 + seed) as u8,
                        ((x ^ y) * 5 + seed) as u8,
                        (y * 11 + x / 3 + seed) as u8,
                        255,
                    ]
                })
            })
            .collect()
    }

    struct Shown {
        large: Vec<u8>,
        version: u64,
        avatar: Vec<u8>,
        banner: Vec<u8>,
        /// One that fades out towards its foot.
        sticker: Vec<u8>,
        /// A picture of a million pixels, once the kept space must grow.
        huge: Option<Vec<u8>>,
    }

    fn kept_scene(s: &mut Surface, shown: &Shown) {
        let picture = |id, version, width, height, rgba| Picture {
            id,
            version,
            width,
            height,
            rgba,
        };
        let large = picture(1, shown.version, 300, 200, &shown.large);
        let avatar = picture(2, 1, 64, 64, &shown.avatar);
        let banner = picture(3, 1, 400, 100, &shown.banner);
        let sticker = picture(5, 1, 48, 48, &shown.sticker);
        s.clear(Color::rgb(24, 26, 33));
        // At its own size and at half.
        assert!(s.kept_bitmap(Rect::new(10, 10, 300, 200), large, false));
        assert!(s.kept_bitmap(Rect::new(320, 10, 150, 100), large, false));
        // One avatar three times, round, at three sizes.
        for (i, side) in [32, 40, 64].into_iter().enumerate() {
            let at = Rect::new(320 + 80 * i as i32, 130, side, side);
            assert!(s.kept_bitmap(at, avatar, true));
        }
        // One with clear parts, shrunk and grown.
        for (x, side) in [(400, 20), (430, 70)] {
            assert!(s.kept_bitmap(Rect::new(x, 390, side, side), sticker, false));
        }
        // Covers with rounded corners, one cut by a clip.
        assert!(s.kept_cover(Rect::new(10, 230, 200, 200), banner, 16));
        s.with_clip(Rect::new(230, 230, 150, 120), |s| {
            assert!(s.kept_cover(Rect::new(230, 230, 300, 200), banner, 0));
        });
        // A frame's own picture between kept ones, and a veil over them.
        assert!(s.bitmap(Rect::new(400, 230, 64, 64), 64, 64, &shown.avatar, true));
        s.fill(Rect::new(300, 180, 200, 40), Color::rgba(200, 40, 40, 160));
        if let Some(huge) = &shown.huge {
            let huge = picture(4, 1, 1024, 1024, huge);
            assert!(s.kept_bitmap(Rect::new(480, 320, 150, 140), huge, false));
        }
    }

    #[test]
    #[ignore = "needs a GPU, or lavapipe through VK_ICD_FILENAMES and WGPU_BACKEND=vulkan"]
    fn video_draws_as_the_cpu_does_and_uploads_each_picture_once() {
        let (device, queue, name) = headless();
        println!("adapter: {name}");
        let gpu = (&device, &queue);
        let mut quads = Quads::new(&device);
        let target = canvas(&device, W, H);
        let mut list = Surface::recorder(W, H);
        let mut uploads = Vec::new();
        for serial in [1, 2, 2] {
            let big = picture(1920, 1080, 1, serial);
            // A call's picture beside a film's.
            let mut small = picture(1280, 720, 2, serial);
            small.colours = Colours {
                matrix: Matrix::Bt709,
                full: serial == 1,
            };
            list.reset();
            scene(&mut list, &big, &small);
            assert_eq!(list.videos().len(), 6);
            render(gpu, &mut quads, &target, &list);
            uploads.push(quads.uploaded());
            let mut cpu = Surface::new(W, H);
            scene(&mut cpu, &big, &small);
            let (delta, differ, at) = compare(&read(&device, &queue, &target), &cpu);
            println!(
                "serial {serial}: max channel delta {delta}, {differ} of {} pixels differ; worst at {at}",
                W * H
            );
            assert!(delta <= 2, "GPU differs from the CPU by {delta} at {at}");
        }
        // A new serial uploads both streams' planes once, though the big
        // picture is drawn three times; the same serial uploads none and
        // only the instances go.
        let instances = (list.commands().len() * size_of::<Instance>()) as u64;
        assert_eq!(uploads[1] - uploads[2], PLANES, "{uploads:?}");
        assert_eq!(uploads[2], instances, "{uploads:?}");
        // Unseen for KEEP draws, a stream's planes are let go.
        let held = quads.bytes();
        let small_target = canvas(&device, 64, 64);
        list.reset();
        list.fill(Rect::new(0, 0, 64, 64), Color::rgb(1, 2, 3));
        for _ in 1..Videos::KEEP {
            render(gpu, &mut quads, &small_target, &list);
        }
        assert_eq!(quads.bytes(), held);
        render(gpu, &mut quads, &small_target, &list);
        assert_eq!(held - quads.bytes(), PLANES);
        device.poll(w::PollType::Wait).expect("poll");

        // A new picture every draw: upload, draw and wait.
        let stage = canvas(&device, 1920, 1080);
        let mut list = Surface::recorder(1920, 1080);
        let full = Rect::new(0, 0, 1920, 1080);
        for (width, height, stream) in [(1280, 720, 3), (1920, 1080, 4)] {
            let mut frame = picture(width, height, stream, 0);
            let mut draw = |frame: &Yuv| {
                list.reset();
                list.fill(full, Color::rgb(0, 0, 0));
                assert!(list.video(full, frame, Fit::Contain, 0));
                render(gpu, &mut quads, &stage, &list);
                device.poll(w::PollType::Wait).expect("poll");
            };
            draw(&frame);
            let start = Instant::now();
            for serial in 1..=50 {
                frame.serial = serial;
                draw(&frame);
            }
            let ms = start.elapsed().as_secs_f64() * 1000.0 / 50.0;
            println!(
                "{width}x{height} picture, new each draw, onto 1920x1080: {ms:.2} ms per frame \
                 (upload + draw + wait; software raster on {name})"
            );
        }
    }

    #[test]
    #[ignore = "needs a GPU, or lavapipe through VK_ICD_FILENAMES and WGPU_BACKEND=vulkan"]
    fn letters_draw_as_the_cpu_does_however_full_the_atlas_is() {
        let (device, queue, name) = headless();
        println!("adapter: {name}");
        let mut quads = Quads::new(&device);
        let target = canvas(&device, W, H);
        let mut list = Surface::scaled_recorder(W, H, 1., 2048);
        let words = |s: &mut Surface, text: &str| {
            s.fill(Rect::new(0, 0, W, H), Color::rgb(20, 30, 40));
            for (i, size) in [11, 13, 15, 18, 24, 30].into_iter().enumerate() {
                let y = 6 + 34 * i as i32;
                stellarr_ui::text::draw(s, 4, y, text, size, Color::rgb(220, 230, 240));
            }
        };
        let mut frame = |text: &str, crowded: bool| {
            list.draw_frame(|s| {
                if crowded {
                    for _ in 0..2 {
                        s.mask(
                            Rect::new(0, 0, 2048, 1008),
                            &[0; 2048 * 1008],
                            Color::rgb(1, 2, 3),
                        );
                    }
                }
                words(s, text)
            });
            render((&device, &queue), &mut quads, &target, &list);
            let mut cpu = Surface::new(W, H);
            words(&mut cpu, text);
            let (delta, differ, at) = compare(&read(&device, &queue, &target), &cpu);
            println!("{text}, crowded {crowded}: {differ} pixels differ by up to {delta}");
            assert!(delta <= 2, "GPU differs from the CPU by {delta} at {at}");
            quads.uploaded() - (list.commands().len() * size_of::<Instance>()) as u64
        };
        let atlas = 2048 * 2048;
        // The artwork, and of the atlas what lies in it.
        let first = frame("Zażółć gęślą jaźń", false) - ART.len() as u64;
        assert!(first > 0 && first < atlas / 4, "{first}");
        assert_eq!(frame("Zażółć gęślą jaźń", false), 0);
        // New letters upload the shelves they lie on, not all between.
        let few = frame("Zażółć gęślą jaźń 0123", false);
        assert!(few > 0 && few < atlas / 4, "{few}");
        // Room for some letters only, then for all of them again.
        frame("Größe 456", true);
        frame("Größe 456", false);
    }

    #[test]
    #[ignore = "needs a GPU, or lavapipe through VK_ICD_FILENAMES and WGPU_BACKEND=vulkan"]
    fn kept_pictures_draw_as_the_cpu_does_and_upload_once() {
        kept_pictures_at(1.);
    }

    #[test]
    #[ignore = "needs a GPU, or lavapipe through VK_ICD_FILENAMES and WGPU_BACKEND=vulkan"]
    fn kept_pictures_draw_as_the_cpu_does_at_150_percent() {
        kept_pictures_at(1.5);
    }

    /// Kept pictures drawn at `scale`, frame after frame, against the CPU,
    /// with the bytes each frame uploads.
    fn kept_pictures_at(scale: f32) {
        let (device, queue, name) = headless();
        println!("adapter: {name}, scale {scale}");
        let largest = device.limits().max_texture_dimension_2d;
        let mut list = Surface::scaled_recorder(KEPT_W, KEPT_H, scale, largest);
        let target = canvas(&device, list.device_width(), list.device_height());
        // Draws a frame, checks it against the CPU, and gives the bytes
        // uploaded besides the frame's instances and its own pictures.
        let frame = |quads: &mut Quads, list: &mut Surface, shown: &Shown, label: &str| {
            list.reset();
            kept_scene(list, shown);
            render((&device, &queue), quads, &target, list);
            let mut cpu = Surface::scaled(KEPT_W, KEPT_H, scale);
            kept_scene(&mut cpu, shown);
            let (delta, differ, at) = compare(&read(&device, &queue, &target), &cpu);
            println!(
                "{label}: max channel delta {delta}, {differ} of {} pixels differ; worst at {at}",
                cpu.device_width() * cpu.device_height()
            );
            assert!(
                delta <= 2,
                "{label}: GPU differs from the CPU by {delta} at {at}"
            );
            let own = quads.instances.len() * size_of::<Instance>() + list.sprites().len();
            quads.uploaded() - own as u64
        };
        // A new texture takes the artwork, and of the glyph atlas and the
        // kept rows those that hold something.
        let whole = |list: &Surface| {
            let (_, width, _) = list.atlas();
            let used = u64::from(list.kept().2);
            ART.len() as u64 + u64::from(width * list.atlas_used()) + used * ROW
        };
        let mut quads = Quads::new(&device);
        let mut shown = Shown {
            large: photo(300, 200, 0),
            version: 1,
            avatar: photo(64, 64, 40),
            banner: photo(400, 100, 90),
            sticker: photo(48, 48, 7),
            huge: None,
        };
        for (i, texel) in shown.sticker.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            texel[3] = 255 - (i / 48 * 5) as u8;
        }
        assert_eq!(frame(&mut quads, &mut list, &shown, "first"), whole(&list));
        assert_eq!(list.sprites().len(), 64 * 64 * 4);
        // The same pictures again: nothing of theirs is uploaded.
        assert_eq!(frame(&mut quads, &mut list, &shown, "again"), 0);
        // A new version: only the rows its copy took.
        shown.large = photo(300, 200, 120);
        shown.version = 2;
        let kept = frame(&mut quads, &mut list, &shown, "new version");
        let rows = list.kept_rows().1;
        assert!(!rows.is_empty() && rows.len() <= (300 * 200usize).div_ceil(2048) + 1);
        assert_eq!(kept, rows.len() as u64 * ROW);
        // A device lost and made again starts from nothing.
        let mut fresh = Quads::new(&device);
        assert_eq!(
            frame(&mut fresh, &mut list, &shown, "new device"),
            whole(&list)
        );
        assert_eq!(frame(&mut fresh, &mut list, &shown, "new device again"), 0);
        // A picture the space has no room for grows it: the texture is made
        // again, larger, and takes that picture from here and the others
        // from the one before.
        let (rows, held) = (list.kept().1, fresh.bytes());
        shown.huge = Some(photo(1024, 1024, 200));
        let written = frame(&mut fresh, &mut list, &shown, "grown");
        assert_eq!(written, list.kept_rows().1.len() as u64 * ROW);
        assert!(written < whole(&list));
        assert!(list.kept().1 > rows);
        assert_eq!(
            fresh.bytes() - held,
            u64::from(list.kept().1 - rows) * ROW,
            "the sprite texture grows by the kept rows added"
        );
        assert_eq!(frame(&mut fresh, &mut list, &shown, "grown again"), 0);
        // Frames that draw little of the grown space give its rows back: the
        // texture is made again, smaller, and takes what they draw.
        shown.huge = None;
        let (grown, held) = (list.kept().1, fresh.bytes());
        let mut quiet = 0;
        while list.kept().1 == grown {
            assert!(quiet < 1000, "the kept space keeps its grown rows");
            list.reset();
            kept_scene(&mut list, &shown);
            render((&device, &queue), &mut fresh, &target, &list);
            quiet += 1;
        }
        println!("shrank after {quiet} quiet frames");
        assert!(list.kept().1 < grown);
        assert_eq!(frame(&mut fresh, &mut list, &shown, "shrunk"), 0);
        assert_eq!(
            held - fresh.bytes(),
            u64::from(grown - list.kept().1) * ROW,
            "the sprite texture gives back the kept rows taken away"
        );
    }

    /// The size the dialogs' room is laid out at.
    const ROOM: Rect = Rect::new(0, 0, 640, 480);
    const SHEET: Backdrop = Backdrop {
        blur: 12.,
        saturate: 0.9,
    };
    const CONFIRM: Backdrop = Backdrop {
        blur: 8.,
        saturate: 0.9,
    };

    /// What a frame with dialogs shows.
    struct Dialogs<'a> {
        /// A picture kept between frames, and which of its own it shows.
        photo: &'a [u8],
        version: u64,
        page: &'a [u8],
        film: &'a Yuv,
        /// The badge in the room.
        badge: Color,
        /// The opacity of a settings sheet, and of a question over it.
        sheet: Option<f32>,
        question: Option<f32>,
        /// The colour of a button on the sheet.
        button: Color,
        /// How the two show what lies behind them; None only darkens it.
        blurs: [Option<Backdrop>; 2],
    }

    /// A room with text, a picture, an activity page, a call's video and a
    /// group in motion, and dialogs over it.
    fn dialogs(s: &mut Surface, shown: &Dialogs) {
        let text = |s: &mut Surface, x, y, size| {
            stellarr_ui::text::draw(s, x, y, "Pokój główny", size, Color::rgb(230, 231, 235))
        };
        s.clear(Color::rgb(24, 26, 33));
        s.fill(Rect::new(0, 0, 180, 480), Color::rgb(34, 37, 46));
        for row in 0..12 {
            text(s, 20, 20 + 36 * row, 14);
        }
        let photo = Picture {
            id: 1,
            version: shown.version,
            width: 64,
            height: 64,
            rgba: shown.photo,
        };
        assert!(s.kept_bitmap(Rect::new(600, 0, 40, 200), photo, false));
        assert!(s.bitmap(Rect::new(200, 20, 180, 120), 90, 60, shown.page, false));
        assert!(s.video(Rect::new(200, 160, 320, 180), shown.film, Fit::Cover, 12));
        s.rounded(Rect::new(560, 310, 80, 40), 12, shown.badge);
        let chip = Rect::new(400, 60, 120, 60);
        s.group(Pose::faded(0.7).scaled(1.1), chip, |s| {
            s.rounded(chip, 8, Color::rgba(88, 101, 242, 200));
            text(s, 410, 70, 13);
        });
        let [sheet, question] = shown.blurs;
        if let Some(opacity) = shown.sheet {
            s.group(Pose::faded(opacity), ROOM, |s| {
                if let Some(how) = sheet {
                    s.backdrop(ROOM, 0, how);
                }
                s.fill(ROOM, Color::rgba(0, 0, 0, 140));
                let card = Rect::new(80, 50, 480, 380);
                s.group(Pose::faded(opacity).scaled(0.98), card, |s| {
                    s.shadow(card, 16, 34, 90, Color::rgba(0, 0, 0, 158));
                    s.rounded(card, 16, Color::rgb(40, 44, 52));
                    text(s, 110, 80, 20);
                    s.rounded(Rect::new(110, 340, 120, 36), 8, shown.button);
                });
            });
        }
        if let Some(opacity) = shown.question {
            // A wrapper that moves in with its scrim.
            let pose = Pose::faded(opacity).moved(0., 6. * (1. - opacity));
            s.group(pose, ROOM, |s| {
                if let Some(how) = question {
                    s.backdrop(ROOM, 0, how);
                }
                s.fill(ROOM, Color::rgba(0, 0, 0, 140));
                let card = Rect::new(200, 180, 240, 120);
                s.rounded(card, 16, Color::rgb(40, 44, 52));
                text(s, 220, 200, 15);
            });
        }
    }

    #[test]
    #[ignore = "needs a GPU, or lavapipe through VK_ICD_FILENAMES and WGPU_BACKEND=vulkan"]
    fn what_lies_behind_dialogs_is_blurred_as_on_the_cpu() {
        let (device, queue, name) = headless();
        println!("adapter: {name}");
        let (photo, page) = (photo(64, 64, 40), photo(90, 60, 90));
        let film = picture(1280, 720, 1, 1);
        let open = Dialogs {
            photo: &photo,
            version: 1,
            page: &page,
            film: &film,
            badge: Color::rgb(250, 60, 67),
            sheet: Some(1.),
            question: None,
            button: Color::rgb(88, 101, 242),
            blurs: [Some(SHEET), Some(CONFIRM)],
        };
        for scale in [1., 1.25, 1.5, 2.] {
            let mut quads = Quads::new(&device);
            let mut list = Surface::scaled_recorder(ROOM.width, ROOM.height, scale, 8192);
            let target = canvas(&device, list.device_width(), list.device_height());
            for (label, shown) in [
                ("open", Dialogs { ..open }),
                (
                    "half open",
                    Dialogs {
                        sheet: Some(0.5),
                        ..open
                    },
                ),
                (
                    "a question over the sheet",
                    Dialogs {
                        question: Some(1.),
                        ..open
                    },
                ),
                (
                    "a question on its way over it",
                    Dialogs {
                        question: Some(0.4),
                        ..open
                    },
                ),
                (
                    "both on their way",
                    Dialogs {
                        sheet: Some(0.8),
                        question: Some(0.3),
                        ..open
                    },
                ),
            ] {
                list.reset();
                dialogs(&mut list, &shown);
                render((&device, &queue), &mut quads, &target, &list);
                let mut cpu = Surface::scaled(ROOM.width, ROOM.height, scale);
                dialogs(&mut cpu, &shown);
                let (delta, differ, at) = compare(&read(&device, &queue, &target), &cpu);
                println!(
                    "{label} at {scale}: max channel delta {delta}, {differ} of {} pixels \
                     differ; worst at {at}",
                    cpu.device_width() * cpu.device_height()
                );
                assert!(delta <= 3, "{label}: GPU differs by {delta} at {at}");
            }
        }
    }

    #[test]
    #[ignore = "needs a GPU, or lavapipe through VK_ICD_FILENAMES and WGPU_BACKEND=vulkan"]
    fn a_blur_is_made_once_and_again_when_what_it_shows_changes() {
        let (device, queue, name) = headless();
        println!("adapter: {name}");
        let gpu = (&device, &queue);
        let (photo, page) = (photo(64, 64, 40), photo(90, 60, 90));
        let other = page.iter().rev().copied().collect::<Vec<_>>();
        let still = photo.iter().rev().copied().collect::<Vec<_>>();
        let film = picture(1280, 720, 1, 1);
        let next = picture(1280, 720, 1, 2);
        let mut list = Surface::scaled_recorder(ROOM.width, ROOM.height, 1.5, 8192);
        let target = canvas(&device, list.device_width(), list.device_height());
        let mut quads = Quads::new(&device);
        let mut shown = Dialogs {
            photo: &photo,
            version: 1,
            page: &page,
            film: &film,
            badge: Color::rgb(250, 60, 67),
            sheet: None,
            question: None,
            button: Color::rgb(88, 101, 242),
            blurs: [Some(SHEET), Some(CONFIRM)],
        };
        // Which blurs a frame made, what it held on the GPU for them, and
        // whether it drew what a fresh renderer draws.
        let mut frame = |quads: &mut Quads, shown: &Dialogs| {
            list.reset();
            dialogs(&mut list, shown);
            render(gpu, quads, &target, &list);
            let blurs = &quads.blurs;
            let made: Vec<bool> = (0..blurs.shown().len()).map(|i| blurs.waits(i)).collect();
            let drawn = read(&device, &queue, &target);
            render(gpu, &mut Quads::new(&device), &target, &list);
            let same = drawn == read(&device, &queue, &target);
            assert!(same || quads.unfinished(), "{made:?}");
            made
        };
        // Without a dialog there is nothing of it on the GPU.
        assert_eq!(frame(&mut quads, &shown), [false; 0]);
        assert_eq!(quads.blurs.bytes(), 0);
        // On its way in it is made once: only its opacity moves.
        shown.sheet = Some(0.2);
        assert_eq!(frame(&mut quads, &shown), [true]);
        assert!(quads.blurs.bytes() > 0);
        for opacity in [0.5, 0.9, 1.] {
            shown.sheet = Some(opacity);
            assert_eq!(frame(&mut quads, &shown), [false]);
        }
        // Open, the room under it is not even drawn, whatever moves on it.
        assert!(quads.blurs.first().is_some());
        shown.button = Color::rgb(120, 130, 250);
        assert_eq!(frame(&mut quads, &shown), [false]);
        // A video's next picture, a page's and a badge each make it again.
        shown.film = &next;
        assert_eq!(frame(&mut quads, &shown), [true]);
        assert!(quads.blurs.first().is_none());
        shown.page = &other;
        assert_eq!(frame(&mut quads, &shown), [true]);
        shown.badge = Color::rgb(250, 160, 67);
        assert_eq!(frame(&mut quads, &shown), [true]);
        // So does the next picture of an animated one.
        (shown.photo, shown.version) = (&still, 2);
        assert_eq!(frame(&mut quads, &shown), [true]);
        assert_eq!(frame(&mut quads, &shown), [false]);
        // A question over the sheet has a blur of its own, and only that one
        // follows the sheet.
        shown.question = Some(1.);
        assert_eq!(frame(&mut quads, &shown), [false, true]);
        shown.button = Color::rgb(20, 130, 50);
        assert_eq!(frame(&mut quads, &shown), [false, true]);
        assert_eq!(frame(&mut quads, &shown), [false, false]);
        // What moves behind both makes one of them in a frame, by turns, and
        // when it stops they go on until both show it.
        for i in 0..6 {
            shown.badge = Color::rgb(40 * i, 160, 67);
            let first = i % 2 == 0;
            assert_eq!(frame(&mut quads, &shown), [first, !first]);
            assert!(quads.unfinished());
        }
        assert_eq!(frame(&mut quads, &shown), [true, false]);
        assert!(quads.unfinished());
        assert_eq!(frame(&mut quads, &shown), [false, true]);
        assert!(!quads.unfinished());
        assert_eq!(frame(&mut quads, &shown), [false, false]);
        // Another window has its own.
        let mut second = Quads::new(&device);
        assert_eq!(frame(&mut second, &shown), [true, true]);
        assert_eq!(frame(&mut quads, &shown), [false, false]);
        // Closed, both are gone.
        (shown.sheet, shown.question) = (None, None);
        frame(&mut quads, &shown);
        assert_eq!(quads.blurs.bytes(), 0);
    }

    #[test]
    #[ignore = "needs a GPU, or lavapipe through VK_ICD_FILENAMES and WGPU_BACKEND=vulkan"]
    fn a_blur_comes_however_its_pipelines_were_made() {
        let (device, queue, name) = headless();
        println!("adapter: {name}");
        let (photo, page) = (photo(64, 64, 40), photo(90, 60, 90));
        let film = picture(1280, 720, 1, 1);
        let mut list = Surface::recorder(ROOM.width, ROOM.height);
        let shown = Dialogs {
            photo: &photo,
            version: 1,
            page: &page,
            film: &film,
            badge: Color::rgb(250, 60, 67),
            sheet: Some(1.),
            question: None,
            button: Color::rgb(88, 101, 242),
            blurs: [Some(SHEET), Some(CONFIRM)],
        };
        dialogs(&mut list, &shown);
        let target = canvas(&device, ROOM.width, ROOM.height);
        let [mut late, mut ahead, mut foiled] = [(); 3].map(|()| Quads::new(&device));
        ahead.ahead(&device);
        foiled.blurs.foiled();
        let [late, ahead, foiled] = [&mut late, &mut ahead, &mut foiled].map(|quads| {
            render((&device, &queue), quads, &target, &list);
            assert!(quads.blurs.bytes() > 0);
            read(&device, &queue, &target)
        });
        assert!(ahead == late && foiled == late);
    }

    #[test]
    #[ignore = "needs a GPU, or lavapipe through VK_ICD_FILENAMES and WGPU_BACKEND=vulkan"]
    fn a_gpu_that_refuses_a_blur_darkens_only() {
        let (device, queue, name) = headless();
        println!("adapter: {name}");
        device.on_uncaptured_error(Box::new(|error| panic!("{error}")));
        let (photo, page) = (photo(64, 64, 40), photo(90, 60, 90));
        let film = picture(1280, 720, 1, 1);
        let mut shown = Dialogs {
            photo: &photo,
            version: 1,
            page: &page,
            film: &film,
            badge: Color::rgb(250, 60, 67),
            sheet: Some(0.6),
            question: Some(1.),
            button: Color::rgb(88, 101, 242),
            blurs: [Some(SHEET), Some(CONFIRM)],
        };
        let mut list = Surface::recorder(ROOM.width, ROOM.height);
        // A window whose picture cannot be read back into a blur.
        let sealed = device.create_texture(&w::TextureDescriptor {
            label: Some("Sealed canvas"),
            size: w::Extent3d {
                width: ROOM.width,
                height: ROOM.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: w::TextureDimension::D2,
            format: w::TextureFormat::Rgba8Unorm,
            usage: w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let mut quads = Quads::new(&device);
        for _ in 0..2 {
            list.reset();
            dialogs(&mut list, &shown);
            render((&device, &queue), &mut quads, &sealed, &list);
            assert_eq!(quads.blurs.bytes(), 0);
        }
        let refused = read(&device, &queue, &sealed);
        shown.blurs = [None; 2];
        list.reset();
        dialogs(&mut list, &shown);
        render((&device, &queue), &mut Quads::new(&device), &sealed, &list);
        assert!(refused == read(&device, &queue, &sealed));
    }

    /// The shaders are compiled as a window opens, and the tests that draw
    /// with them need a GPU: this one tells a broken shader without.
    #[test]
    fn every_shader_compiles() {
        use w::naga::front::wgsl::parse_str;
        use w::naga::valid::{Capabilities, ValidationFlags, Validator};
        for (name, source) in [
            ("ui", include_str!("ui.wgsl")),
            ("video", include_str!("video.wgsl")),
            ("layer", include_str!("layer.wgsl")),
            ("blur", include_str!("blur.wgsl")),
        ] {
            let module = parse_str(source).unwrap_or_else(|e| panic!("{name}.wgsl: {e:?}"));
            let mut validator = Validator::new(ValidationFlags::all(), Capabilities::empty());
            let checked = validator.validate(&module);
            assert!(checked.is_ok(), "{name}.wgsl: {:?}", checked.err());
        }
    }

    #[test]
    #[ignore = "a measurement; needs a GPU, or lavapipe through VK_ICD_FILENAMES and WGPU_BACKEND=vulkan"]
    fn time_pictures() {
        let (device, queue, name) = headless();
        println!("adapter: {name}");
        let (still, large, small) = (photo(800, 600, 0), photo(2048, 1536, 7), photo(384, 256, 9));
        let of = |id, width, height, rgba| Picture {
            id,
            version: 1,
            width,
            height,
            rgba,
        };
        for scale in [1., 2.] {
            let mut list = Surface::scaled_recorder(1280, 800, scale, 8192);
            let target = canvas(&device, list.device_width(), list.device_height());
            let mut quads = Quads::new(&device);
            let mut run = |label: &str, draw: &dyn Fn(&mut Surface)| {
                let mut times = Vec::new();
                for _ in 0..60 {
                    list.reset();
                    list.clear(Color::rgb(24, 26, 33));
                    draw(&mut list);
                    let start = Instant::now();
                    render((&device, &queue), &mut quads, &target, &list);
                    device.poll(w::PollType::Wait).expect("poll");
                    times.push(start.elapsed().as_secs_f64() * 1000.);
                }
                let first = times[0];
                times.sort_by(f64::total_cmp);
                println!(
                    "{scale}x {label}: {:.2} ms median, {:.2} least, {first:.2} the first",
                    times[times.len() / 2],
                    times[0],
                );
            };
            run("an empty window", &|_| ());
            run("six pictures of messages", &|s| {
                for i in 0..6 {
                    let at = Rect::new(20 + i % 3 * 410, 20 + i / 3 * 310, 398, 298);
                    assert!(s.kept_cover(at, of(i as u64, 800, 600, &still), 9));
                }
            });
            run("sixty links' pictures", &|s| {
                for i in 0..60 {
                    let at = Rect::new(20 + i % 12 * 100, 20 + i / 12 * 100, 38, 38);
                    assert!(s.kept_cover(at, of(6, 384, 256, &small), 6));
                }
            });
            run("the viewer's picture", &|s| {
                let at = Rect::new(160, 40, 960, 720);
                assert!(s.kept_cover(at, of(7, 2048, 1536, &large), 10));
            });
        }
    }

    #[test]
    #[ignore = "a measurement; needs a GPU, or lavapipe through VK_ICD_FILENAMES and WGPU_BACKEND=vulkan"]
    fn time_dialogs() {
        let (device, queue, name) = headless();
        println!("adapter: {name}");
        let (photo, page) = (photo(64, 64, 40), photo(90, 60, 90));
        let film = picture(1280, 720, 1, 1);
        for (width, height) in [(1920, 1080), (2880, 1620)] {
            let scale = width as f32 / ROOM.width as f32;
            let mut list = Surface::scaled_recorder(ROOM.width, height * 640 / width, scale, 8192);
            let target = canvas(&device, width, height);
            let mut quads = Quads::new(&device);
            // A blur's lengths go with the scale: the window stands for one
            // at 150 %.
            let at = |how: Backdrop| Backdrop {
                blur: how.blur * 1.5 / scale,
                ..how
            };
            let mut shown = Dialogs {
                photo: &photo,
                version: 1,
                page: &page,
                film: &film,
                badge: Color::rgb(250, 60, 67),
                sheet: None,
                question: None,
                button: Color::rgb(88, 101, 242),
                blurs: [None; 2],
            };
            // `made` blurs are made in each frame, the rest are kept.
            let mut run = |label: &str,
                           made: usize,
                           shown: &mut Dialogs,
                           step: &dyn Fn(&mut Dialogs, u8)| {
                let mut times = Vec::new();
                for i in 0..120u8 {
                    step(shown, i);
                    list.reset();
                    dialogs(&mut list, shown);
                    let start = Instant::now();
                    render((&device, &queue), &mut quads, &target, &list);
                    device.poll(w::PollType::Wait).expect("poll");
                    times.push(start.elapsed().as_secs_f64() * 1000.);
                    let blurs = &quads.blurs;
                    let new = (0..blurs.shown().len()).filter(|&b| blurs.waits(b));
                    assert!(i == 0 || new.count() == made, "{label}: frame {i}");
                }
                let first = times[0];
                times.sort_by(f64::total_cmp);
                println!(
                    "{width}x{height} {label}: {:.2} ms median, {:.2} least, {first:.2} the first",
                    times[times.len() / 2],
                    times[0],
                );
            };
            run("room alone", 0, &mut shown, &|_, _| ());
            shown.sheet = Some(1.);
            run("sheet, darkened", 0, &mut shown, &|_, _| ());
            shown.blurs = [Some(at(SHEET)), Some(at(CONFIRM))];
            run("sheet, blur kept", 0, &mut shown, &|_, _| ());
            run("sheet, blur made each frame", 1, &mut shown, &|shown, i| {
                shown.badge = Color::rgb(250, i, 67)
            });
            shown.sheet = Some(0.5);
            run("sheet half open, blur made", 1, &mut shown, &|shown, i| {
                shown.badge = Color::rgb(250, i, 167)
            });
            (shown.sheet, shown.question) = (Some(1.), Some(1.));
            run("and a question, one made", 1, &mut shown, &|shown, i| {
                shown.badge = Color::rgb(150, i, 67)
            });
        }
    }
}
