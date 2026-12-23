//! Drawing with the graphics card.

use crate::atlas::{self, Atlas};
use crate::dissolve::{self, MAX_ROWS, TRAIL, Tear, WAITING};
use crate::options::Options;
use crate::stream::{CELL_WIDTH, LAYERS, View, hash};
use bytemuck::{Pod, Zeroable};

/// Colors are written as they are, with no gamma conversion, so that the
/// captured desktop looks exactly as it did.
pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

const BACKGROUND: wgpu::Color = wgpu::Color {
    r: 0.022,
    g: 0.010,
    b: 0.008,
    a: 1.0,
};

/// The screen height that the size and speed settings are meant for.
const REFERENCE_HEIGHT: f32 = 1440.0;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Screen {
    size: [f32; 2],
    row_height: f32,
    top: f32,
    symbol: f32,
    trail: f32,
    rows: u32,
    seed: u32,
    heads: [f32; MAX_ROWS],
}

/// The symbols leading each tear, front first: how bright, and how white.
const LEADERS: [(f32, f32); 5] = [
    (1.0, 0.85),
    (0.95, 0.5),
    (0.85, 0.25),
    (0.65, 0.1),
    (0.45, 0.0),
];

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Symbol {
    rect: [f32; 4],
    uv: [f32; 4],
    core: [f32; 4],
    halo: [f32; 4],
}

/// A picture in memory: rows of blue, green, red, alpha, top row first.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Everything shared by all the windows.
pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    layout: wgpu::BindGroupLayout,
    desktop_pipeline: wgpu::RenderPipeline,
    symbol_pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    atlas: wgpu::TextureView,
    glyphs: u32,
}

impl Gpu {
    pub fn new() -> Result<Self, String> {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = wgpu::Backends::DX12;
        let instance = wgpu::Instance::new(descriptor);
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .map_err(|e| format!("No usable graphics adapter: {e}"))?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .map_err(|e| format!("The graphics device failed to start: {e}"))?;

        let shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
        let layout = bind_group_layout(&device);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |vertex: &str, fragment: &str, topology, buffers: &[_]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: FORMAT,
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4
        ];
        let symbols = wgpu::VertexBufferLayout {
            array_stride: size_of::<Symbol>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &attributes,
        };
        let desktop_pipeline = pipeline(
            "desktop_vertex",
            "desktop_fragment",
            wgpu::PrimitiveTopology::TriangleList,
            &[],
        );
        let symbol_pipeline = pipeline(
            "symbol_vertex",
            "symbol_fragment",
            wgpu::PrimitiveTopology::TriangleStrip,
            &[Some(symbols)],
        );

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        let symbols = Atlas::build()?;
        let atlas = texture(
            &device,
            &queue,
            wgpu::TextureFormat::R8Unorm,
            atlas::SIZE as u32,
            atlas::SIZE as u32,
            1,
            &symbols.mips,
        );

        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            layout,
            desktop_pipeline,
            symbol_pipeline,
            sampler,
            atlas,
            glyphs: symbols.glyphs,
        })
    }
}

fn bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty,
        count: None,
    };
    let picture = wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Float { filterable: true },
        view_dimension: wgpu::TextureViewDimension::D2,
        multisampled: false,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
        entries: &[
            entry(
                0,
                wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
            ),
            entry(1, picture),
            entry(
                2,
                wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            ),
            entry(3, picture),
        ],
    })
}

/// Creates a texture and fills each of its mip levels.
fn texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    bytes_per_pixel: u32,
    mips: &[Vec<u8>],
) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: mips.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    for (level, pixels) in mips.iter().enumerate() {
        let (width, height) = (width >> level, height >> level);
        let mut target = texture.as_image_copy();
        target.mip_level = level as u32;
        queue.write_texture(
            target,
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * bytes_per_pixel),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
    }
    texture.create_view(&Default::default())
}

/// Draws the stream for one screen.
pub struct Scene {
    width: u32,
    height: u32,
    /// The front layer's symbol size and speed, in pixels.
    symbol: f32,
    speed: f32,
    color: [f32; 3],
    seed: u64,
    tear: Tear,
    has_desktop: bool,
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    symbols: Vec<Symbol>,
    buffer: wgpu::Buffer,
}

impl Scene {
    pub fn new(
        gpu: &Gpu,
        options: &Options,
        color: u32,
        (width, height): (u32, u32),
        desktop: Option<&Picture>,
        seed: u64,
    ) -> Self {
        let (width, height) = (width.max(1), height.max(1));
        // Keep symbols readable in the small preview box.
        let scale = (height as f32 / REFERENCE_HEIGHT).max(0.3);

        let view = match desktop {
            Some(picture) => texture(
                &gpu.device,
                &gpu.queue,
                FORMAT,
                picture.width,
                picture.height,
                4,
                std::slice::from_ref(&picture.pixels),
            ),
            // Never drawn, but the slot needs something.
            None => texture(&gpu.device, &gpu.queue, FORMAT, 1, 1, 4, &[vec![0; 4]]),
        };
        let uniform = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: size_of::<Screen>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &gpu.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&gpu.atlas),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&gpu.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
            ],
        });

        let symbol = options.symbol_size as f32 * scale;
        let tear = Tear::new(width as f32, height as f32, symbol, seed);
        Self {
            width,
            height,
            tear,
            symbol,
            speed: options.scroll_speed as f32 * scale,
            color: [16, 8, 0].map(|shift| ((color >> shift) & 0xFF) as f32 / 255.0),
            seed,
            has_desktop: desktop.is_some(),
            uniform,
            bind_group,
            symbols: Vec::new(),
            buffer: symbol_buffer(gpu, 1024),
        }
    }

    /// Draws one frame. `progress` runs from 0 to 1 during the opening.
    pub fn draw(&mut self, gpu: &Gpu, target: &wgpu::TextureView, seconds: f64, progress: f32) {
        self.collect_symbols(gpu.glyphs, seconds, progress);
        let bytes: &[u8] = bytemuck::cast_slice(&self.symbols);
        if bytes.len() as u64 > self.buffer.size() {
            self.buffer = symbol_buffer(gpu, bytes.len() as u64 * 2);
        }
        gpu.queue.write_buffer(&self.buffer, 0, bytes);

        // Without a desktop picture the tears run across black.
        let mut heads = [WAITING; MAX_ROWS];
        for (row, head) in heads.iter_mut().enumerate().take(self.tear.rows()) {
            *head = self.tear.head(row, progress);
        }
        let screen = Screen {
            size: [self.width as f32, self.height as f32],
            row_height: self.tear.row_height,
            top: self.tear.top,
            symbol: self.symbol,
            trail: TRAIL * self.symbol,
            rows: self.tear.rows() as u32,
            // Changing the seed makes the torn edges twitch.
            seed: self.seed as u32 ^ (seconds * 14.0) as u32,
            heads,
        };
        gpu.queue
            .write_buffer(&self.uniform, 0, bytemuck::bytes_of(&screen));

        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(BACKGROUND),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.bind_group, &[]);
            if self.has_desktop && progress < 1.0 {
                pass.set_pipeline(&gpu.desktop_pipeline);
                pass.draw(0..3, 0..1);
            }
            pass.set_pipeline(&gpu.symbol_pipeline);
            pass.set_vertex_buffer(0, self.buffer.slice(..));
            pass.draw(0..4, 0..self.symbols.len() as u32);
        }
        gpu.queue.submit([encoder.finish()]);
    }

    fn collect_symbols(&mut self, glyphs: u32, seconds: f64, progress: f32) {
        let view = View {
            width: self.width as f32,
            height: self.height as f32,
            symbol: self.symbol,
            speed: self.speed,
            seconds,
            seed: self.seed,
        };
        self.symbols.clear();
        for (depth, layer) in LAYERS.iter().enumerate() {
            let size = self.symbol * layer.scale;
            // A tile is larger than its symbol, to make room for the glow.
            let quad = size * atlas::TILE as f32 / atlas::GLYPH as f32;
            let margin = (quad - size) / 2.0;

            let mut core = self.color.map(|c| c + (1.0 - c) * layer.whiten);
            let mut halo = self.color;
            // Data further away is redder as well as dimmer.
            let far = 1.0 - layer.scale;
            core[1] *= 1.0 - 0.5 * far;
            halo[1] *= 0.85 - 0.5 * far;

            for cell in view.cells(depth) {
                // During the opening, data only shows where a tear has passed.
                let shown = if progress < 1.0 {
                    let middle = cell.y + 0.5 * size - self.tear.top;
                    let row = (middle / self.tear.row_height).max(0.0) as usize;
                    let head = self.tear.head(row.min(self.tear.rows() - 1), progress);
                    let behind = head - cell.x - layer.lag * self.symbol;
                    (behind / (4.0 * self.symbol)).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                if shown <= 0.0 {
                    continue;
                }
                self.symbols.push(Symbol {
                    rect: [cell.x - margin, cell.y - margin, quad, quad],
                    uv: tile_of(depth, cell.glyph % glyphs),
                    core: [
                        core[0],
                        core[1],
                        core[2],
                        layer.opacity * cell.brightness * shown,
                    ],
                    halo: [halo[0], halo[1], halo[2], 0.0],
                });
            }
        }
        if progress < 1.0 {
            self.collect_leaders(glyphs, seconds, progress);
        }
    }

    /// The bright symbols at the head of each tear.
    fn collect_leaders(&mut self, glyphs: u32, seconds: f64, progress: f32) {
        let size = self.symbol;
        let quad = size * atlas::TILE as f32 / atlas::GLYPH as f32;
        let margin = (quad - size) / 2.0;
        let [r, g, b] = self.color;
        for row in 0..self.tear.rows() {
            let head = self.tear.head(row, progress);
            if head <= WAITING {
                continue;
            }
            // Level with the front layer's own rows.
            let y = self.tear.top + row as f32 * self.tear.row_height;
            for (place, &(opacity, white)) in LEADERS.iter().enumerate() {
                let x = head - place as f32 * size * CELL_WIDTH;
                if x < -size || x > self.width as f32 {
                    continue;
                }
                // They change quickly, unlike the settled data.
                let turn = (seconds * 9.0) as u64;
                let glyph = hash(self.seed, row as i64, place as i64, turn) as u32 % glyphs;
                let core = self.color.map(|c| c + (1.0 - c) * (0.4 + 0.6 * white));
                // While nothing gets through, the waiting symbols flicker.
                let flicker = if dissolve::stalled(progress) {
                    let beat = (seconds * 18.0) as u64;
                    let level = hash(self.seed, row as i64, place as i64, beat) % 100;
                    if level < 35 { 0.15 } else { 1.0 }
                } else {
                    1.0
                };
                self.symbols.push(Symbol {
                    rect: [x - margin, y - margin, quad, quad],
                    uv: tile_of(LAYERS.len() - 1, glyph),
                    core: [core[0], core[1], core[2], opacity * flicker],
                    halo: [r, g * 0.85, b, 0.0],
                });
            }
        }
    }
}

/// Where a symbol sits in the atlas, for one layer.
fn tile_of(depth: usize, glyph: u32) -> [f32; 4] {
    let tile = atlas::TILE as f32 / atlas::SIZE as f32;
    let column = glyph as usize % atlas::COLUMNS;
    let row = depth * atlas::ROWS_PER_LAYER + glyph as usize / atlas::COLUMNS;
    [column as f32 * tile, row as f32 * tile, tile, tile]
}

fn symbol_buffer(gpu: &Gpu, size: u64) -> wgpu::Buffer {
    gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// Renders frames without a window, to look at and to time.
///
/// `cargo test --release snapshots -- --ignored --nocapture` writes PNG files
/// to the folder named by the `SNAPSHOTS` environment variable.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::colors;

    fn read_back(gpu: &Gpu, texture: &wgpu::Texture) -> Vec<u8> {
        let (width, height) = (texture.width(), texture.height());
        let stride = (width * 4).next_multiple_of(256);
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(stride * height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
            },
            texture.size(),
        );
        gpu.queue.submit([encoder.finish()]);
        buffer.map_async(wgpu::MapMode::Read, .., |result| result.unwrap());
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        let data = buffer.get_mapped_range(..).unwrap();
        data.chunks(stride as usize)
            .flat_map(|row| &row[..width as usize * 4])
            .copied()
            .collect()
    }

    fn target(gpu: &Gpu, width: u32, height: u32) -> wgpu::Texture {
        gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
    }

    /// A stand-in for a desktop, so that no real screen ends up in a file.
    fn pretend_desktop(width: u32, height: u32) -> Picture {
        let mut pixels = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let window =
                    x > width / 8 && x < width * 5 / 8 && y > height / 6 && y < height * 3 / 4;
                let title = window && y < height / 6 + height / 30;
                let [b, g, r] = if y > height - height / 30 {
                    [45, 35, 30]
                } else if title {
                    [200, 140, 60]
                } else if window {
                    [240, 240, 240]
                } else {
                    [150, (90 + 90 * y / height) as u8, 40]
                };
                pixels.extend_from_slice(&[b, g, r, 255]);
            }
        }
        Picture {
            width,
            height,
            pixels,
        }
    }

    #[test]
    fn draws_the_desktop_first_and_the_stream_later() {
        let gpu = Gpu::new().unwrap();
        let desktop = pretend_desktop(640, 360);
        let texture = target(&gpu, 640, 360);
        let view = texture.create_view(&Default::default());
        let orange = colors::argb("Orange");
        let mut scene = Scene::new(
            &gpu,
            &Options::default(),
            orange,
            (640, 360),
            Some(&desktop),
            3,
        );

        scene.draw(&gpu, &view, 0.0, 0.0);
        assert!(read_back(&gpu, &texture) == desktop.pixels);

        scene.draw(&gpu, &view, 5.0, 1.0);
        let frame = read_back(&gpu, &texture);
        let dark = frame.chunks(4).filter(|p| p[2] < 30).count();
        let amber = frame
            .chunks(4)
            .filter(|p| p[2] > 120 && p[0] < p[2])
            .count();
        assert!(dark > 640 * 360 / 3, "{dark}");
        assert!(amber > 1000, "{amber}");
    }

    #[test]
    #[ignore = "writes picture files"]
    fn snapshots() {
        let folder = std::env::var("SNAPSHOTS").expect("set SNAPSHOTS to a folder");
        let (width, height) = (3440, 1440);
        let gpu = Gpu::new().unwrap();
        let desktop = pretend_desktop(width, height);
        let texture = target(&gpu, width, height);
        let view = texture.create_view(&Default::default());
        let orange = colors::argb("Orange");
        let options = Options::default();
        let mut scene = Scene::new(&gpu, &options, orange, (width, height), Some(&desktop), 11);

        for (name, seconds, progress) in [
            ("tear-1-start", 1.4, 0.16),
            ("tear-2-building", 3.2, 0.36),
            ("tear-3-nearly", 6.0, 0.68),
            ("stream", 12.0, 1.0),
        ] {
            scene.draw(&gpu, &view, seconds, progress);
            let mut pixels = read_back(&gpu, &texture);
            pixels.chunks_mut(4).for_each(|p| p.swap(0, 2));
            let file = std::fs::File::create(format!("{folder}/{name}.png")).unwrap();
            let mut encoder = png::Encoder::new(file, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&pixels)
                .unwrap();
        }

        let start = std::time::Instant::now();
        for frame in 0..200 {
            scene.draw(&gpu, &view, 12.0 + f64::from(frame) / 60.0, 1.0);
        }
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        println!(
            "{width}x{height}: {:.2} ms per frame on {}",
            start.elapsed().as_secs_f64() * 5.0,
            gpu.adapter.get_info().name
        );
    }
}
