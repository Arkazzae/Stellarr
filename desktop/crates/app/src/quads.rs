//! One ordered, instanced triangle strip draw for all shapes and glyphs.
use stellarr_ui::paint::{ART, ART_HEIGHT, ART_WIDTH, Surface};
use wgpu as w;

type Instance = [f32; 18];

pub struct Quads {
    pipeline: w::RenderPipeline,
    atlas: Option<(w::Texture, w::Texture, w::BindGroup, u64)>,
    instances: Vec<Instance>,
    buffer: w::Buffer,
    /// Bytes the last frame wrote to the GPU: atlas rows, sprites and
    /// instances.
    uploaded: u64,
}

impl Quads {
    pub fn new(device: &w::Device) -> Self {
        let shader = device.create_shader_module(w::include_wgsl!("ui.wgsl"));
        let attributes = w::vertex_attr_array![
            0 => Float32x4,
            1 => Float32x4,
            2 => Float32x4,
            3 => Float32x4,
            4 => Float32x2,
        ];
        let pipeline = device.create_render_pipeline(&w::RenderPipelineDescriptor {
            label: Some("Stellarr UI"),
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
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(w::ColorTargetState {
                    format: w::TextureFormat::Rgba8Unorm,
                    blend: Some(w::BlendState::ALPHA_BLENDING),
                    write_mask: w::ColorWrites::ALL,
                })],
            }),
            multiview: None,
            cache: None,
        });
        Self {
            pipeline,
            atlas: None,
            instances: Vec::new(),
            buffer: vertex_buffer(device, 65536),
            uploaded: 0,
        }
    }

    pub fn reset(&mut self) {
        self.atlas = None;
    }

    /// Bytes the last frame wrote to the GPU.
    pub fn uploaded(&self) -> u64 {
        self.uploaded
    }

    /// What its textures and buffer hold on the GPU, in bytes.
    pub fn bytes(&self) -> u64 {
        let texture = |t: &w::Texture| {
            u64::from(t.width())
                * u64::from(t.height())
                * u64::from(t.format().block_copy_size(None).unwrap_or(4))
        };
        let art = u64::from(ART_WIDTH) * u64::from(ART_HEIGHT) * 4;
        self.buffer.size()
            + self.atlas.as_ref().map_or(0, |(atlas, sprites, ..)| {
                texture(atlas) + texture(sprites) + art
            })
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
        let (atlas, sprites, group, revision) = self.atlas.get_or_insert_with(|| {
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
            let sprites = device.create_texture(&w::TextureDescriptor {
                label: Some("Dynamic RGBA sprites"),
                size: w::Extent3d {
                    width: 2048,
                    height: 2048,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: w::TextureDimension::D2,
                format: w::TextureFormat::Rgba8Unorm,
                usage: w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let group = device.create_bind_group(&w::BindGroupDescriptor {
                label: None,
                layout: &self.pipeline.get_bind_group_layout(0),
                entries: &[
                    w::BindGroupEntry {
                        binding: 2,
                        resource: w::BindingResource::TextureView(
                            &sprites.create_view(&Default::default()),
                        ),
                    },
                    w::BindGroupEntry {
                        binding: 0,
                        resource: w::BindingResource::TextureView(
                            &atlas.create_view(&Default::default()),
                        ),
                    },
                    w::BindGroupEntry {
                        binding: 1,
                        resource: w::BindingResource::TextureView(
                            &art.create_view(&Default::default()),
                        ),
                    },
                ],
            });
            (atlas, sprites, group, u64::MAX)
        });
        if *revision != list.atlas_revision() {
            // Holding the revision this frame started from, the texture
            // needs only the rows the frame wrote.
            let (clean, rows) = list.atlas_rows();
            let rows = if *revision == clean { rows } else { 0..height };
            let mut dest = atlas.as_image_copy();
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
            *revision = list.atlas_revision();
        }
        let data = list.sprites();
        let stride = 2048 * 4;
        let rows = data.len() / stride;
        for (start, width, height) in [(0, 2048, rows), (rows, (data.len() % stride) / 4, 1)] {
            if width == 0 || height == 0 {
                continue;
            }
            let mut dest = sprites.as_image_copy();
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
        self.instances.clear();
        // Commands are in device pixels, one to a pixel of the target; what
        // lies past its edges is cut off.
        let sx = 2. / target_width as f32;
        let sy = -2. / target_height as f32;
        for cmd in list.commands() {
            let r = cmd.rect;
            let Some(c) = r.intersection(cmd.clip) else {
                continue;
            };
            let t = cmd.color;
            let (x, y) = cmd.mask.map_or((-1., -1.), |(x, y)| (x as f32, y as f32));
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
                cmd.stroke.unwrap_or(0) as f32,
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
        let bytes = bytemuck::cast_slice(&self.instances);
        if bytes.len() as u64 > self.buffer.size() {
            self.buffer = vertex_buffer(device, bytes.len().next_power_of_two() as u64);
        }
        self.uploaded += bytes.len() as u64;
        queue.write_buffer(&self.buffer, 0, bytes);
        let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
            label: Some("Chat"),
            color_attachments: &[Some(w::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: w::Operations {
                    load: w::LoadOp::Clear(w::Color::BLACK),
                    store: w::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &*group, &[]);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        pass.draw(0..4, 0..self.instances.len() as u32);
    }
}

fn vertex_buffer(device: &w::Device, size: u64) -> w::Buffer {
    device.create_buffer(&w::BufferDescriptor {
        label: Some("UI instances"),
        size,
        usage: w::BufferUsages::VERTEX | w::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}
