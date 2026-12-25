//! Drawing with the graphics card.

use crate::atlas::{self, Atlas};
use crate::backchannel;
use crate::dissolve::{self, MAX_ROWS, TRAIL, Tear, WAITING};
use crate::glitch;
use crate::messages::{self, Level, Message, Schedule, Shape};
use crate::options::Options;
use crate::sound;
use crate::stream::{CELL_WIDTH, LAYERS, ROW_HEIGHT, View, hash, row_top, unit};
use bytemuck::{Pod, Zeroable};
use std::collections::HashSet;
use std::sync::{Arc, OnceLock};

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
    /// How much of the desktop is taken away behind each head, from 0 (none,
    /// the desktop stays in view) to 1 (all of it, leaving the dark).
    dark: f32,
    /// How bright the symbols are, from 0 to 1.
    dim: f32,
    /// Keeps `heads` on a 16 byte boundary, as the shader does.
    _pad: [f32; 2],
    heads: [f32; MAX_ROWS],
}

/// How dark the ground behind the symbols is, early in the opening and later.
/// The first symbols cross over the desktop, which then goes dark as the
/// screen saver takes over.
fn darkness(progress: f32) -> f32 {
    let t = ((progress - 0.3) / 0.5).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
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

/// A symbol taken from the stream to make a letter.
#[derive(Clone, Copy)]
struct Pull {
    /// Its cell in the front layer.
    row: i64,
    column: i64,
    glyph: u32,
    /// Where it was as it left.
    from: [f32; 2],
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
    lettered: bool,
    /// The first error the device reported.
    failure: Arc<OnceLock<String>>,
}

impl Gpu {
    pub fn new() -> Result<Self, String> {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = wgpu::Backends::DX12;
        let instance = wgpu::Instance::new(descriptor);
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            ..Default::default()
        }))
        .map_err(|e| format!("No usable graphics adapter: {e}"))?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .map_err(|e| format!("The graphics device failed to start: {e}"))?;

        // Left to itself, wgpu panics on an error. Keep it, to be reported
        // once the screen has been given back.
        let failure = Arc::new(OnceLock::new());
        let first = Arc::clone(&failure);
        device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
            let _ = first.set(error.to_string());
        }));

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
            atlas::WIDTH as u32,
            atlas::HEIGHT as u32,
            1,
            &symbols.mips,
        );

        let gpu = Self {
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
            lettered: symbols.lettered,
            failure,
        };
        gpu.check()?;
        Ok(gpu)
    }

    /// An error once the device has reported one.
    pub fn check(&self) -> Result<(), String> {
        match self.failure.get() {
            Some(error) => Err(format!("The graphics device failed: {error}")),
            None => Ok(()),
        }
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
    /// Only one screen carries the messages.
    schedule: Option<Schedule>,
    /// The message whose arrival has been heard.
    beeped: Option<u64>,
    /// Whether a message arrives with a sound.
    sound: bool,
    /// How bright the symbols are, from 0 to 1.
    dim: f32,
    /// What has been pulled for each place of the message with this number.
    pulls: (u64, Vec<Option<Pull>>),
    /// The front cells that are gone from the stream, leaving holes.
    taken: HashSet<(i64, i64)>,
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
            schedule: None,
            beeped: None,
            sound: options.sound,
            dim: 1.0,
            pulls: (0, Vec::new()),
            taken: HashSet::new(),
            uniform,
            bind_group,
            symbols: Vec::new(),
            buffer: symbol_buffer(gpu, 1024),
        }
    }

    /// Sets how bright the symbols are, from 0 to 1.
    pub fn set_dim(&mut self, dim: f32) {
        self.dim = dim;
    }

    /// Has this screen show the messages.
    pub fn carry_messages(&mut self, schedule: Schedule) {
        self.schedule = Some(schedule);
    }

    /// Draws one frame. `progress` runs from 0 to 1 during the opening, and
    /// `collapse` from 0 to 1 once the user has asked for the screen back.
    pub fn draw(
        &mut self,
        gpu: &Gpu,
        target: &wgpu::TextureView,
        seconds: f64,
        progress: f32,
        collapse: Option<f32>,
    ) {
        self.collect_symbols(gpu.glyphs, seconds, progress);
        self.interfere(seconds, progress, collapse);
        if gpu.lettered && progress >= 1.0 {
            self.collect_message(gpu.glyphs, seconds, collapse);
        }
        self.present_symbols(gpu, target, seconds, progress, collapse);
    }

    /// Sends the collected symbols to the graphics card.
    fn present_symbols(
        &mut self,
        gpu: &Gpu,
        target: &wgpu::TextureView,
        seconds: f64,
        progress: f32,
        collapse: Option<f32>,
    ) {
        let bytes: &[u8] = bytemuck::cast_slice(&self.symbols);
        if bytes.len() as u64 > self.buffer.size() {
            self.buffer = symbol_buffer(gpu, bytes.len() as u64 * 2);
        }
        gpu.queue.write_buffer(&self.buffer, 0, bytes);

        // Without a desktop picture the tears run across black.
        let mut heads = [WAITING; MAX_ROWS];
        for (row, head) in heads.iter_mut().enumerate().take(self.tear.rows()) {
            *head = self.tear.head(row, progress);
            // In the collapse, a row is either all data or all desktop.
            if let Some(collapse) = collapse {
                if glitch::row_lost(self.seed, row, collapse) {
                    *head = WAITING;
                } else if progress >= 1.0 {
                    *head = self.width as f32 + TRAIL * self.symbol;
                }
            }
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
            // The collapse is always over the dark.
            dark: if collapse.is_some() {
                1.0
            } else {
                darkness(progress)
            },
            dim: self.dim,
            _pad: [0.0; 2],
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
            if self.has_desktop && (progress < 1.0 || collapse.is_some()) {
                pass.set_pipeline(&gpu.desktop_pipeline);
                pass.draw(0..3, 0..1);
            }
            pass.set_pipeline(&gpu.symbol_pipeline);
            pass.set_vertex_buffer(0, self.buffer.slice(..));
            pass.draw(0..4, 0..self.symbols.len() as u32);
        }
        gpu.queue.submit([encoder.finish()]);
    }

    /// Throws rows sideways, and in the collapse removes them.
    fn interfere(&mut self, seconds: f64, progress: f32, collapse: Option<f32>) {
        if progress >= 1.0 && collapse.is_none() {
            return;
        }
        let rows = self.tear.rows();
        let shifts: Vec<Option<f32>> = (0..rows)
            .map(|row| match collapse {
                Some(c) if glitch::row_lost(self.seed, row, c) => None,
                Some(c) => Some(glitch::collapse_shift(
                    self.seed,
                    row,
                    seconds,
                    c,
                    self.width as f32,
                )),
                None => Some(glitch::opening_shift(
                    self.seed,
                    row,
                    seconds,
                    progress,
                    self.tear.failing(row, progress),
                    self.symbol,
                )),
            })
            .collect();

        let mut ghosts = Vec::new();
        let (top, height) = (self.tear.top, self.tear.row_height);
        let split = 0.35 * self.symbol;
        self.symbols.retain_mut(|symbol| {
            let middle = symbol.rect[1] + 0.5 * symbol.rect[3];
            let row = (((middle - top) / height).max(0.0) as usize).min(rows - 1);
            let Some(shift) = shifts[row] else {
                return false;
            };
            if shift != 0.0 {
                symbol.rect[0] += shift;
                // A red echo beside the brighter symbols, as colors split.
                if symbol.core[3] > 0.5 {
                    let mut ghost = *symbol;
                    ghost.rect[0] += split.copysign(shift);
                    ghost.core = [1.0, 0.12, 0.08, 0.55 * symbol.core[3]];
                    ghost.halo = [0.8, 0.0, 0.0, 0.0];
                    ghosts.push(ghost);
                }
                // The first instant of the collapse flares white.
                if collapse.is_some_and(|c| c < 0.22) {
                    symbol.core[..3]
                        .iter_mut()
                        .for_each(|c| *c = 0.4 + 0.6 * *c);
                }
            }
            true
        });
        self.symbols.append(&mut ghosts);
    }

    /// The message being translated, if one has arrived.
    fn collect_message(&mut self, glyphs: u32, seconds: f64, collapse: Option<f32>) {
        let Some(mut schedule) = self.schedule.take() else {
            return;
        };
        if let Some((message, age)) = schedule.at(seconds) {
            // Each message and alert comes in with a swell of beeps, if they are wanted.
            if self.beeped != Some(message.id()) {
                self.beeped = Some(message.id());
                if self.sound {
                    sound::incoming(message.level);
                }
            }
            // It goes early in the collapse.
            let fade = 1.0 - (collapse.unwrap_or(0.0) * 3.0).min(1.0);
            self.draw_message(message, age, glyphs, seconds, fade);
        }
        self.schedule = Some(schedule);
    }

    fn draw_message(&mut self, message: &Message, age: f64, glyphs: u32, seconds: f64, fade: f32) {
        if message.width() == 0 {
            return;
        }
        let front = LAYERS.len() - 1;
        // Lettering is a little larger than the data, to be read.
        let longest = messages::LINE as f32 * 0.92 + 4.0;
        let size = (self.symbol * 1.15).min(self.width as f32 / longest);
        let cell = 0.9 * size;
        // It sits on the front layer's own rows.
        let row = self.symbol * ROW_HEIGHT;
        let lines = message.lines.len();
        let first = ((0.5 * self.height as f32 - row_top(front, row)) / row - 0.5 * lines as f32)
            .round()
            .max(0.0);
        let top = row_top(front, row) + first * row;
        let block = [cell * message.width() as f32, row * lines as f32];
        let left = (self.width as f32 - block[0]) / 2.0;

        // Dim the stream behind.
        let backing = message.backing(age) * fade;
        let (x, y) = (left - 1.5 * cell, top - 0.6 * row);
        let (w, h) = (block[0] + 3.0 * cell, block[1] + 0.75 * row);
        let [r, g, b, _] = [BACKGROUND.r, BACKGROUND.g, BACKGROUND.b, 1.0].map(|c| c as f32);
        // The soft block's edges are inside its tile, so draw it oversize.
        self.symbols.push(flat(
            atlas::SOFT_BLOCK,
            [x - 0.12 * w, y - 0.2 * h, 1.24 * w, 1.4 * h],
            [r, g, b, 0.9 * backing],
        ));

        let pulse = 0.85 + 0.15 * (seconds * 5.0).sin() as f32;
        let (core, halo) = match message.level {
            Level::Message => (
                self.color.map(|c| c + (1.0 - c) * 0.45),
                [self.color[0], self.color[1] * 0.85, self.color[2]],
            ),
            Level::Alert => (self.color.map(|c| c + (1.0 - c) * 0.82), self.color),
            Level::Critical => ([1.0, 0.26, 0.16], [0.95, 0.04, 0.02]),
        };
        if message.level == Level::Critical {
            let line = (0.06 * size).max(1.0);
            let color = [0.95, 0.1, 0.06, backing * pulse];
            for rect in [
                [x, y, w, line],
                [x, y + h - line, w, line],
                [x, y, line, h],
                [x + w - line, y, line, h],
            ] {
                self.symbols.push(flat(atlas::SOLID_BLOCK, rect, color));
            }
        }

        let places = message.places(age);
        if self.pulls.0 != message.id() || self.pulls.1.len() != places.len() {
            self.pulls = (message.id(), vec![None; places.len()]);
        }
        // Forget the holes that have drifted off the screen.
        let advance = self.symbol * CELL_WIDTH;
        let travelled = (seconds * f64::from(self.speed)) as f32;
        let width = self.width as f32;
        self.taken
            .retain(|&(_, column)| column as f32 * advance + travelled <= width);
        let avoid = [top - row, top + block[1] + 0.5 * row];

        for (i, place) in places.into_iter().enumerate() {
            let goal = [
                left + (place.column as f32 + 0.5) * cell,
                top + place.line as f32 * row + 0.5 * self.symbol,
            ];
            let gone = place.drifting > 0.0;
            if !gone && !matches!(place.shape, Shape::Blank | Shape::Waiting) {
                if self.pulls.1[i].is_none() {
                    self.pulls.1[i] = self.pull(message.id(), i, seconds, place.travel, avoid);
                }
                if let Some(pull) = self.pulls.1[i]
                    && place.travel >= 0.0
                {
                    self.taken.insert((pull.row, pull.column));
                }
            }
            let pull = self.pulls.1[i].filter(|_| !gone && place.travel < 1.0);

            // Symbols are smaller than letters, to fit the narrow places.
            let (uv, mut height) = match place.shape {
                Shape::Symbol(pick) => (tile_of(front, pick % glyphs), 0.74 * size),
                Shape::Letter(letter) => (extra_tile(atlas::letter_index(letter)), size),
                Shape::Source => match pull {
                    Some(pull) => (tile_of(front, pull.glyph % glyphs), 0.74 * size),
                    None => continue,
                },
                Shape::Blank | Shape::Waiting => continue,
            };
            // On the way out they pick up speed again.
            let drift = self.speed * (place.drifting + 1.5 * place.drifting.powi(2)) as f32;
            let core = core.map(|c| c + (1.0 - c) * 0.7 * place.flare);
            let mut opacity = place.opacity * fade;
            if message.level != Level::Message {
                opacity *= pulse + (1.0 - pulse) * place.flare;
            }

            // In flight, it follows a curve from the stream, with a faint
            // trail behind it.
            let echoes: &[(f64, f32)] = if pull.is_some() && place.travel > 0.0 {
                &[(0.14, 0.18), (0.07, 0.35), (0.0, 1.0)]
            } else {
                &[(0.0, 1.0)]
            };
            let settled = height;
            for &(behind, strength) in echoes {
                let mut center = [goal[0] + drift, goal[1]];
                if let Some(pull) = pull {
                    if place.travel < 0.0 {
                        // Marked, and still moving with the stream.
                        let waits = (-place.travel * messages::FLIGHT) as f32;
                        center = [pull.from[0] - self.speed * waits, pull.from[1]];
                        height = self.symbol;
                        opacity = fade * (1.0 - waits / messages::LIFT as f32).clamp(0.0, 1.0);
                    } else {
                        let along = (place.travel - behind).max(0.0) as f32;
                        let eased = along * along * (3.0 - 2.0 * along);
                        let [dx, dy] = [goal[0] - pull.from[0], goal[1] - pull.from[1]];
                        // Bowed to one side or the other.
                        let side = if (pull.column + pull.row) % 2 == 0 {
                            0.18
                        } else {
                            -0.18
                        };
                        let bow = side * (std::f32::consts::PI * eased).sin();
                        center = [
                            pull.from[0] + dx * eased - dy * bow,
                            pull.from[1] + dy * eased + dx * bow,
                        ];
                        height = self.symbol + (settled - self.symbol) * eased;
                    }
                }
                let quad = height * atlas::TILE as f32 / atlas::GLYPH as f32;
                self.symbols.push(Symbol {
                    rect: [center[0] - quad / 2.0, center[1] - quad / 2.0, quad, quad],
                    uv,
                    core: [core[0], core[1], core[2], opacity * strength],
                    halo: [halo[0], halo[1], halo[2], 0.0],
                });
            }
        }

        // Acknowledge it.
        let lanes = (first as usize).saturating_sub(1)..first as usize + lines + 1;
        let since = age - message.translated();
        let small = backchannel::size(front, self.symbol);
        let quad = small * atlas::TILE as f32 / atlas::GLYPH as f32;
        for packet in backchannel::flurry(self.seed, lanes, x, self.symbol, since) {
            for i in 0..packet.length {
                let Some(pick) = backchannel::symbol(packet.id, i, seconds) else {
                    continue;
                };
                let left = packet.x + i as f32 * backchannel::spacing(small);
                let top = self.lane_top(packet.lane);
                let margin = (quad - small) / 2.0;
                let [r, g, b] = self.color;
                self.symbols.push(Symbol {
                    rect: [left - margin, top - margin, quad, quad],
                    uv: tile_of(front, pick % glyphs),
                    core: [r, g * 0.66, b.max(0.14), 0.95 * fade],
                    halo: [r * 0.9, g * 0.32, b, 0.0],
                });
            }
        }
    }

    /// Chooses a symbol of the front layer, somewhere away from the message,
    /// for one place in it.
    fn pull(
        &self,
        id: u64,
        place: usize,
        seconds: f64,
        travel: f64,
        avoid: [f32; 2],
    ) -> Option<Pull> {
        let roll = hash(id, place as i64, 0, 404);
        let (width, height) = (self.width as f32, self.height as f32);
        // How long until it leaves; less than 0 if it already has.
        let wait = (-travel * messages::FLIGHT) as f32;
        let aim = [
            width * (0.08 + 0.84 * unit(roll)),
            height * (0.06 + 0.88 * unit(roll >> 16)),
        ];
        let size = self.symbol;
        let view = View {
            width,
            height,
            symbol: size,
            speed: self.speed,
            seconds,
            seed: self.seed,
        };
        let distance = |x: f32, y: f32| (x - aim[0]).powi(2) + (y - aim[1]).powi(2);
        view.cells(LAYERS.len() - 1)
            .filter(|c| !(avoid[0]..avoid[1]).contains(&c.y))
            .filter(|c| !self.taken.contains(&(c.row, c.column)))
            .map(|c| {
                let center = [c.x + 0.5 * size + self.speed * wait, c.y + 0.5 * size];
                (c, center)
            })
            .filter(|(_, at)| (0.0..width).contains(&at[0]) && (0.0..height).contains(&at[1]))
            .min_by(|(_, a), (_, b)| distance(a[0], a[1]).total_cmp(&distance(b[0], b[1])))
            .map(|(c, from)| Pull {
                row: c.row,
                column: c.column,
                glyph: c.glyph,
                from,
            })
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
        let packets = backchannel::traffic(
            self.seed,
            self.tear.rows(),
            self.width as f32,
            self.symbol,
            self.speed,
            seconds,
        );
        for (depth, layer) in LAYERS.iter().enumerate() {
            // Each layer's return traffic runs just behind it.
            self.collect_traffic(&packets, depth, glyphs, seconds, progress);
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
                let front = depth == LAYERS.len() - 1;
                if front && self.taken.contains(&(cell.row, cell.column)) {
                    continue;
                }
                let middle = cell.y + 0.5 * size;
                let lag = layer.lag * self.symbol;
                let shown = self.shown(cell.x + lag, middle, progress);
                if shown <= 0.0 {
                    continue;
                }
                // A symbol swapping places flashes in the contrasting color.
                let (core, halo) = if cell.flash > 0.0 {
                    let flash = contrasting(self.color, cell.shift);
                    let blend = |color: [f32; 3]| {
                        [0, 1, 2].map(|i| color[i] + (flash[i] - color[i]) * cell.flash)
                    };
                    (blend(core), blend(halo))
                } else {
                    (core, halo)
                };
                // After spinning, its glow flashes: whiter, and brighter than the layer's own light.
                let lit = cell.pulse * (0.35 + 0.65 * layer.scale);
                let whiten = |color: [f32; 3]| color.map(|c| c + (1.0 - c) * 0.6 * cell.pulse);
                let (core, halo) = (whiten(core), whiten(halo));
                let opacity = layer.opacity * cell.brightness * shown;
                self.symbols.push(Symbol {
                    rect: [cell.x - margin, cell.y - margin, quad, quad],
                    uv: tile_of(depth, cell.glyph % glyphs),
                    core: [core[0], core[1], core[2], opacity + (1.0 - opacity) * lit],
                    // The last number is how far the symbol is turned.
                    halo: [halo[0], halo[1], halo[2], cell.turn],
                });
            }
        }
        if progress < 1.0 {
            self.collect_leaders(glyphs, seconds, progress);
            self.collect_probes(glyphs, seconds, progress);
        }
    }

    /// How much of the data at a point has come through: during the opening,
    /// it only shows where a tear has passed.
    fn shown(&self, x: f32, y: f32, progress: f32) -> f32 {
        if progress >= 1.0 {
            return 1.0;
        }
        let row = ((y - self.tear.top) / self.tear.row_height).max(0.0) as usize;
        let head = self.tear.head(row.min(self.tear.rows() - 1), progress);
        ((head - x) / (4.0 * self.symbol)).clamp(0.0, 1.0)
    }

    /// The top of a symbol in the gap below a front row.
    fn lane_top(&self, lane: usize) -> f32 {
        self.tear.top + lane as f32 * self.tear.row_height + 1.02 * self.symbol
    }

    /// The small packets heading back the other way, at one depth.
    fn collect_traffic(
        &mut self,
        packets: &[backchannel::Packet],
        depth: usize,
        glyphs: u32,
        seconds: f64,
        progress: f32,
    ) {
        let layer = &LAYERS[depth];
        let size = backchannel::size(depth, self.symbol);
        // Fainter the further away, though not as faint as the data.
        let strength = [0.70, 0.74, 0.80, 0.84][depth];
        // This layer's own rows, to sit in the gaps between them.
        let symbol = self.symbol * layer.scale;
        let row_height = symbol * ROW_HEIGHT;
        let top = row_top(depth, row_height);
        let quad = size * atlas::TILE as f32 / atlas::GLYPH as f32;
        let margin = (quad - size) / 2.0;
        let [r, g, b] = self.color;
        for packet in packets.iter().filter(|p| p.depth == depth) {
            // The row of this layer nearest to the packet's lane.
            let near = ((self.lane_top(packet.lane) - top) / row_height).floor();
            let y = top + near * row_height + 1.02 * symbol;
            for i in 0..packet.length {
                let x = packet.x + i as f32 * backchannel::spacing(size);
                let shown = self.shown(x + (layer.lag + 2.0) * self.symbol, y, progress);
                if shown <= 0.0 {
                    continue;
                }
                let Some(pick) = backchannel::symbol(packet.id, i, seconds) else {
                    continue;
                };
                let glyph = pick % glyphs;
                self.symbols.push(Symbol {
                    rect: [x - margin, y - margin, quad, quad],
                    uv: tile_of(depth, glyph),
                    // Redder than the data, to mark it as another channel.
                    core: [r, g * 0.66, b.max(0.14), strength * shown],
                    halo: [r * 0.9, g * 0.32, b, 0.0],
                });
            }
        }
    }

    /// The calls for a connection, drawn over whatever is there.
    fn collect_probes(&mut self, glyphs: u32, seconds: f64, progress: f32) {
        let size = self.symbol * backchannel::PROBE_SCALE;
        let quad = size * atlas::TILE as f32 / atlas::GLYPH as f32;
        let [r, g, b] = self.color;
        let probes = backchannel::probes(
            self.seed,
            self.tear.rows(),
            self.width as f32,
            self.symbol,
            progress,
        );
        for packet in probes {
            let middle = self.lane_top(packet.lane) + 0.2 * self.symbol;
            for i in 0..packet.length {
                let center = packet.x + i as f32 * backchannel::spacing(size) + 0.5 * size;
                let Some(pick) = backchannel::symbol(packet.id, i, seconds) else {
                    continue;
                };
                let glyph = pick % glyphs;
                // The head of the packet is on the left, where it is going.
                let strength = 1.0 - 0.18 * i as f32;
                let around = |side: f32| [center - side / 2.0, middle - side / 2.0, side, side];
                // A soft dark patch, so that it shows on a bright desktop. It
                // is not there at first, while the desktop is still in view.
                let patch = strength * darkness(progress);
                if patch > 0.0 {
                    self.symbols.push(Symbol {
                        rect: around(quad * 1.5),
                        uv: tile_of(0, glyph),
                        core: [0.0, 0.0, 0.0, patch],
                        halo: [0.0, 0.0, 0.0, 0.0],
                    });
                }
                self.symbols.push(Symbol {
                    rect: around(quad),
                    uv: tile_of(LAYERS.len() - 1, glyph),
                    core: [r, (g * 1.15).min(1.0), b + 0.35, strength],
                    halo: [r, g * 0.45, b, 0.0],
                });
            }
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

/// Where a tile sits in the atlas, from 0 to 1.
/// The widest turn of hue, in degrees, from the glow's opposite.
const SHIFT: f32 = 50.0;

/// A color that stands out from the glow: its opposite, or cyan if the glow is nearly gray,
/// turned in hue by `shift` (from -1 to 1) times `SHIFT`.
fn contrasting(color: [f32; 3], shift: f32) -> [f32; 3] {
    let high = color[0].max(color[1]).max(color[2]);
    let low = color[0].min(color[1]).min(color[2]);
    let opposite = if high - low < 0.25 {
        [0.0, 0.85, 1.0]
    } else {
        color.map(|c| high + low - c)
    };
    let (sin, cos) = (shift * SHIFT).to_radians().sin_cos();
    let [r, g, b] = opposite;
    [
        r * (0.213 + cos * 0.787 - sin * 0.213)
            + g * (0.715 - cos * 0.715 - sin * 0.715)
            + b * (0.072 - cos * 0.072 + sin * 0.928),
        r * (0.213 - cos * 0.213 + sin * 0.143)
            + g * (0.715 + cos * 0.285 + sin * 0.140)
            + b * (0.072 - cos * 0.072 - sin * 0.283),
        r * (0.213 - cos * 0.213 - sin * 0.787)
            + g * (0.715 - cos * 0.715 + sin * 0.715)
            + b * (0.072 + cos * 0.928 + sin * 0.072),
    ]
    .map(|c| c.clamp(0.0, 1.0))
}

fn tile_at(column: usize, row: usize) -> [f32; 4] {
    let width = atlas::TILE as f32 / atlas::WIDTH as f32;
    let height = atlas::TILE as f32 / atlas::HEIGHT as f32;
    [column as f32 * width, row as f32 * height, width, height]
}

/// Where a symbol sits in the atlas, for one layer.
fn tile_of(depth: usize, glyph: u32) -> [f32; 4] {
    tile_at(
        glyph as usize % atlas::COLUMNS,
        depth * atlas::ROWS_PER_LAYER + glyph as usize / atlas::COLUMNS,
    )
}

/// Where a letter or block sits in the atlas.
fn extra_tile(index: usize) -> [f32; 4] {
    let (column, row) = atlas::extra_tile(index);
    tile_at(column, row)
}

/// A plain rectangle of one color.
fn flat(block: usize, rect: [f32; 4], color: [f32; 4]) -> Symbol {
    let mut uv = extra_tile(block);
    if block == atlas::SOLID_BLOCK {
        // Stay clear of the neighbouring tiles.
        uv = [
            uv[0] + 0.25 * uv[2],
            uv[1] + 0.25 * uv[3],
            0.5 * uv[2],
            0.5 * uv[3],
        ];
    }
    Symbol {
        rect,
        uv,
        core: color,
        halo: [color[0], color[1], color[2], 0.0],
    }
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
    #[test]
    fn the_flash_contrasts_with_the_glow() {
        let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.01);
        assert!(close(
            super::contrasting([1.0, 0.5, 0.0], 0.0),
            [0.0, 0.5, 1.0]
        ));
        assert!(close(
            super::contrasting([1.0, 1.0, 1.0], 0.0),
            [0.0, 0.85, 1.0]
        ));
        // Turning the hue gives other colors, which still differ from the glow.
        let (low, high) = (
            super::contrasting([1.0, 0.5, 0.0], -1.0),
            super::contrasting([1.0, 0.5, 0.0], 1.0),
        );
        assert!(!close(low, high));
        assert!(low[2] > low[0] && high[2] > high[0]);
    }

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

    fn save(folder: &str, name: &str, gpu: &Gpu, texture: &wgpu::Texture) {
        let mut pixels = read_back(gpu, texture);
        pixels.chunks_mut(4).for_each(|p| p.swap(0, 2));
        let file = std::fs::File::create(format!("{folder}/{name}.png")).unwrap();
        let mut encoder = png::Encoder::new(file, texture.width(), texture.height());
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&pixels).unwrap();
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

        scene.draw(&gpu, &view, 0.0, 0.0, None);
        assert!(read_back(&gpu, &texture) == desktop.pixels);

        scene.draw(&gpu, &view, 5.0, 1.0, None);
        let frame = read_back(&gpu, &texture);
        let dark = frame.chunks(4).filter(|p| p[2] < 30).count();
        let amber = frame
            .chunks(4)
            .filter(|p| p[2] > 120 && p[0] < p[2])
            .count();
        assert!(dark > 640 * 360 / 3, "{dark}");
        assert!(amber > 1000, "{amber}");

        // The collapse ends with nothing but the desktop.
        scene.draw(&gpu, &view, 6.0, 1.0, Some(1.0));
        assert!(read_back(&gpu, &texture) == desktop.pixels);
        assert_eq!(gpu.check(), Ok(()));
    }

    #[test]
    fn a_device_error_is_kept_instead_of_panicking() {
        let gpu = Gpu::new().unwrap();
        assert_eq!(gpu.check(), Ok(()));
        // Larger than any texture may be.
        target(&gpu, 1 << 20, 1);
        assert!(gpu.check().is_err());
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
            ("tear-0-handshake", 0.8, 0.075),
            ("tear-1-start", 2.8, 0.26),
            ("tear-3-nearly", 8.0, 0.75),
            ("stream", 12.0, 1.0),
        ] {
            scene.draw(&gpu, &view, seconds, progress, None);
            save(&folder, name, &gpu, &texture);
        }

        for (name, line, age) in [
            (
                "message-translating",
                "Traveler 3468: proceed to the rendezvous at 2100 hours.",
                4.0,
            ),
            (
                "message",
                "Traveler 3468: proceed to the rendezvous at 2100 hours.",
                12.0,
            ),
            (
                "alert",
                "!Your cover may be compromised. Change your routine.",
                12.0,
            ),
            (
                "critical",
                "!!Abort the mission. Leave the building now.",
                5.1,
            ),
            (
                "readout",
                "T.E.L.L. CONFIRMED //|ELEVATION: 42M //|LAT: 47.6062° N //|LON: 122.3321° W",
                12.0,
            ),
        ] {
            let text = &messages::parse(line)[0];
            let message = Message::new(text, 9);
            scene.symbols.clear();
            scene.collect_symbols(gpu.glyphs, 100.0, 1.0);
            scene.draw_message(&message, age, gpu.glyphs, 100.0, 1.0);
            scene.present_symbols(&gpu, &view, 100.0, 1.0, None);
            save(&folder, name, &gpu, &texture);
        }

        let start = std::time::Instant::now();
        for frame in 0..200 {
            scene.draw(&gpu, &view, 12.0 + f64::from(frame) / 60.0, 1.0, None);
        }
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        println!(
            "{width}x{height}: {:.2} ms per frame on {}",
            start.elapsed().as_secs_f64() * 5.0,
            gpu.adapter.get_info().name
        );
        assert_eq!(gpu.check(), Ok(()));
    }
}
