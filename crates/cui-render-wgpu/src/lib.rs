//! WGPU rendering backend for CUI.
//!
//! This crate is deliberately separate from `cui-core`: it owns GPU objects,
//! while the core remains backend-neutral. It renders rounded rectangles,
//! procedural grain/frosted tints, and nested clipping scopes. Text and image
//! commands remain unsupported by the frame renderer; the crate also exposes
//! a standalone R8 glyph-atlas upload primitive for application-owned text pipelines.

#![forbid(unsafe_code)]
#![deny(missing_debug_implementations)]

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;
use cui_core::{Color, DrawCommand, DrawList, Rect, Size};

const SHADER: &str = r#"
struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) rect_size: vec2<f32>,
    @location(2) radius: f32,
    @location(3) fill: vec4<f32>,
    @location(4) stroke: vec4<f32>,
    @location(5) stroke_width: f32,
    @location(6) opacity: f32,
    @location(7) grain: f32,
    @location(8) seed: f32,
    @location(9) grain_scale: f32,
};

@vertex
fn vs_main(
    @location(0) position: vec2<f32>,
    @location(1) local: vec2<f32>,
    @location(2) rect_size: vec2<f32>,
    @location(3) radius: f32,
    @location(4) fill: vec4<f32>,
    @location(5) stroke: vec4<f32>,
    @location(6) stroke_width: f32,
    @location(7) opacity: f32,
    @location(8) grain: f32,
    @location(9) seed: f32,
    @location(10) grain_scale: f32,
) -> VertexOut {
    var out: VertexOut;
    out.position = vec4<f32>(position, 0.0, 1.0);
    out.local = local;
    out.rect_size = rect_size;
    out.radius = radius;
    out.fill = fill;
    out.stroke = stroke;
    out.stroke_width = stroke_width;
    out.opacity = opacity;
    out.grain = grain;
    out.seed = seed;
    out.grain_scale = grain_scale;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let half_size = in.rect_size * 0.5;
    let p = abs(in.local - half_size) - (half_size - vec2<f32>(in.radius));
    let distance = length(max(p, vec2<f32>(0.0))) + min(max(p.x, p.y), 0.0) - in.radius;
    let aa = max(fwidth(distance), 0.0001);
    let coverage = 1.0 - smoothstep(-aa, aa, distance);
    let edge_distance = min(min(in.local.x, in.local.y), min(in.rect_size.x - in.local.x, in.rect_size.y - in.local.y));
    let color = select(in.fill, in.stroke, in.stroke_width > 0.0 && edge_distance <= in.stroke_width);
    // Anchor grain to framebuffer coordinates so adjacent material panels do not restart the same pattern.
    // In the fragment stage, @builtin(position) is expressed in framebuffer pixels.
    let cell = floor(in.position.xy / max(in.grain_scale, 0.25));
    let random_value = fract(sin(dot(cell + vec2<f32>(in.seed, in.seed * 0.37), vec2<f32>(12.9898, 78.233))) * 43758.5453);
    let noise = (random_value - 0.5) * in.grain;
    let textured = clamp(color.rgb + vec3<f32>(noise), vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(textured, color.a * in.opacity * coverage);
}
"#;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    position: [f32; 2],
    local: [f32; 2],
    rect_size: [f32; 2],
    radius: f32,
    fill: [f32; 4],
    stroke: [f32; 4],
    stroke_width: f32,
    opacity: f32,
    grain: f32,
    seed: f32,
    grain_scale: f32,
}

impl std::fmt::Debug for Vertex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Vertex").field("position", &self.position).finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RenderReport {
    pub rectangles_drawn: usize,
    pub draw_calls: usize,
    pub unsupported_commands: usize,
}

#[derive(Debug)]
pub enum GpuRendererError {
    NoAdapter,
    RequestDevice(wgpu::RequestDeviceError),
    InvalidTargetSize,
    InvalidGlyphPage(usize),
    InvalidDrawList(cui_core::DrawListError),
}

impl std::fmt::Display for GpuRendererError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoAdapter => f.write_str("no compatible WGPU adapter was found"),
            Self::RequestDevice(error) => write!(f, "failed to create WGPU device: {error}"),
            Self::InvalidTargetSize => f.write_str("render target dimensions must be finite and non-zero"),
            Self::InvalidGlyphPage(page) => write!(f, "glyph atlas page {page} does not exist"),
            Self::InvalidDrawList(error) => write!(f, "invalid CUI draw list: {error}"),
        }
    }
}
impl std::error::Error for GpuRendererError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self { Self::RequestDevice(error) => Some(error), Self::InvalidDrawList(error) => Some(error), _ => None }
    }
}

/// GPU renderer for a caller-owned WGPU render target.
pub struct WgpuRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    format: wgpu::TextureFormat,
}

/// GPU mirror of a CPU-side CUI glyph atlas. Each page is an R8Unorm texture;
/// [`sync_from_cpu`](Self::sync_from_cpu) uploads only dirty rectangles after
/// the initial full-page upload. Text shaping and glyph rasterization remain
/// the responsibility of the host application.
pub struct GpuGlyphAtlas {
    width: u32,
    height: u32,
    generation: u64,
    pages: Vec<GpuGlyphPage>,
}

struct GpuGlyphPage {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

impl std::fmt::Debug for GpuGlyphAtlas {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GpuGlyphAtlas")
            .field("dimensions", &(self.width, self.height))
            .field("generation", &self.generation)
            .field("page_count", &self.pages.len())
            .finish()
    }
}

impl GpuGlyphAtlas {
    pub fn new(width: u32, height: u32) -> Result<Self, GpuRendererError> {
        if width == 0 || height == 0 { return Err(GpuRendererError::InvalidTargetSize); }
        Ok(Self { width, height, generation: u64::MAX, pages: Vec::new() })
    }

    pub fn page_count(&self) -> usize { self.pages.len() }
    pub fn page_view(&self, page: usize) -> Option<&wgpu::TextureView> {
        self.pages.get(page).map(|page| &page.view)
    }

    /// Creates the standard layout used by [`Self::create_bind_group`].
    /// Binding 0 is a filterable 2D coverage texture; binding 1 is its sampler.
    pub fn create_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("CUI glyph atlas bind group layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        })
    }

    /// Creates a bind group for one atlas page. The sampler uses linear
    /// filtering and clamp-to-edge addressing; glyph coverage is sampled from
    /// the red channel of the R8 texture.
    pub fn create_bind_group(
        &self,
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        page: usize,
    ) -> Option<wgpu::BindGroup> {
        let page = self.pages.get(page)?;
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("CUI glyph atlas sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("CUI glyph atlas page bind group"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&page.view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        }))
    }

    /// Mirrors the CPU atlas into GPU textures. A reset or first sync uploads
    /// complete pages (including transparent zeroed space); later syncs upload
    /// only accumulated dirty rectangles.
    pub fn sync_from_cpu(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        atlas: &mut cui_core::glyph_bitmap::GlyphBitmapAtlas,
    ) -> Result<usize, GpuRendererError> {
        let (width, height) = atlas.page_dimensions();
        if width != self.width || height != self.height {
            return Err(GpuRendererError::InvalidTargetSize);
        }
        let reset = self.generation != atlas.generation() || self.pages.len() > atlas.page_count();
        if reset { self.pages.clear(); }
        self.generation = atlas.generation();

        let mut uploaded = 0usize;
        while self.pages.len() < atlas.page_count() {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("CUI glyph coverage atlas page"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let page_index = self.pages.len();
            let pixels = atlas.page_pixels(page_index).ok_or(GpuRendererError::InvalidTargetSize)?;
            queue.write_texture(
                wgpu::ImageCopyTexture { texture: &texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                pixels,
                wgpu::ImageDataLayout { offset: 0, bytes_per_row: Some(width), rows_per_image: Some(height) },
                wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            );
            self.pages.push(GpuGlyphPage { texture, view });
            uploaded += 1;
            let _ = atlas.take_dirty(page_index);
        }

        for (page_index, dirty) in atlas.take_all_dirty() {
            if page_index >= self.pages.len() { continue; }
            let Some(pixels) = atlas.page_pixels(page_index) else { continue; };
            let mut region = Vec::with_capacity(dirty.width as usize * dirty.height as usize);
            for row in dirty.y..dirty.y.saturating_add(dirty.height) {
                let start = row as usize * width as usize + dirty.x as usize;
                let end = start.saturating_add(dirty.width as usize);
                if end > pixels.len() { break; }
                region.extend_from_slice(&pixels[start..end]);
            }
            if region.len() != dirty.width as usize * dirty.height as usize { continue; }
            queue.write_texture(
                wgpu::ImageCopyTexture {
                    texture: &self.pages[page_index].texture, mip_level: 0,
                    origin: wgpu::Origin3d { x: dirty.x, y: dirty.y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                &region,
                wgpu::ImageDataLayout { offset: 0, bytes_per_row: Some(dirty.width), rows_per_image: Some(dirty.height) },
                wgpu::Extent3d { width: dirty.width, height: dirty.height, depth_or_array_layers: 1 },
            );
            uploaded += 1;
        }
        Ok(uploaded)
    }
}

/// One positioned glyph quad in framebuffer pixel coordinates. UV coordinates
/// are normalized against the selected atlas page and should include only the
/// glyph bitmap (not its packing padding).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphQuad {
    pub rect: [f32; 4],
    pub uv: [f32; 4],
    pub color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GlyphVertex {
    position: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
}

const GLYPH_SHADER: &str = r#"
struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};
@group(0) @binding(0) var glyph_texture: texture_2d<f32>;
@group(0) @binding(1) var glyph_sampler: sampler;
@vertex
fn vs_main(@location(0) position: vec2<f32>, @location(1) uv: vec2<f32>, @location(2) color: vec4<f32>) -> VertexOut {
    var out: VertexOut;
    out.position = vec4<f32>(position, 0.0, 1.0);
    out.uv = uv;
    out.color = color;
    return out;
}
@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let coverage = textureSample(glyph_texture, glyph_sampler, in.uv).r;
    return vec4<f32>(in.color.rgb, in.color.a * coverage);
}
"#;

/// Minimal GPU text-quad pipeline consuming [`GpuGlyphAtlas`] pages.
/// Shaping, glyph selection, and baseline placement remain backend-neutral
/// responsibilities of the caller; this type performs actual coverage-texture
/// sampling and alpha-blended glyph rendering.
pub struct GlyphTextRenderer {
    pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
}

impl std::fmt::Debug for GlyphTextRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GlyphTextRenderer").finish_non_exhaustive()
    }
}

impl GlyphTextRenderer {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let bind_group_layout = GpuGlyphAtlas::create_bind_group_layout(device);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("CUI glyph text shader"),
            source: wgpu::ShaderSource::Wgsl(GLYPH_SHADER.into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("CUI glyph text pipeline layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });
        let attributes = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("CUI glyph text pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<GlyphVertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attributes,
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });
        Self { pipeline, bind_group_layout }
    }

    pub fn bind_group_layout(&self) -> &wgpu::BindGroupLayout { &self.bind_group_layout }

    /// Encodes and submits a batch of glyph quads for one atlas page.
    /// Returns the number of rendered glyphs. Invalid or zero-sized glyph
    /// rectangles are rejected rather than producing undefined GPU geometry.
    pub fn render_page(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        target_size: [u32; 2],
        atlas: &GpuGlyphAtlas,
        page: usize,
        glyphs: &[GlyphQuad],
    ) -> Result<usize, GpuRendererError> {
        if target_size[0] == 0 || target_size[1] == 0 || glyphs.iter().any(|glyph| {
            glyph.rect.iter().chain(glyph.uv.iter()).chain(glyph.color.iter()).any(|v| !v.is_finite())
                || glyph.rect[2] <= 0.0 || glyph.rect[3] <= 0.0
                || glyph.uv[0] < 0.0 || glyph.uv[1] < 0.0 || glyph.uv[2] <= 0.0 || glyph.uv[3] <= 0.0
                || glyph.uv[0] + glyph.uv[2] > 1.0 || glyph.uv[1] + glyph.uv[3] > 1.0
        }) {
            return Err(GpuRendererError::InvalidTargetSize);
        }
        if glyphs.is_empty() { return Ok(0); }
        let bind_group = atlas.create_bind_group(device, &self.bind_group_layout, page)
            .ok_or(GpuRendererError::InvalidGlyphPage(page))?;
        let width = target_size[0] as f32;
        let height = target_size[1] as f32;
        let mut vertices = Vec::with_capacity(glyphs.len() * 6);
        for glyph in glyphs {
            let [x, y, w, h] = glyph.rect;
            let [u, v, uw, vh] = glyph.uv;
            let pos = |px: f32, py: f32| [px / width * 2.0 - 1.0, 1.0 - py / height * 2.0];
            let make = |px, py, tx, ty| GlyphVertex { position: pos(px, py), uv: [tx, ty], color: glyph.color };
            vertices.extend_from_slice(&[
                make(x, y, u, v), make(x + w, y, u + uw, v), make(x, y + h, u, v + vh),
                make(x, y + h, u, v + vh), make(x + w, y, u + uw, v), make(x + w, y + h, u + uw, v + vh),
            ]);
        }
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("CUI glyph text vertices"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("CUI glyph text encoder") });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("CUI glyph text pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..vertices.len() as u32, 0..1);
        }
        queue.submit(Some(encoder.finish()));
        Ok(glyphs.len())
    }
}

impl std::fmt::Debug for WgpuRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WgpuRenderer").field("format", &self.format).finish_non_exhaustive()
    }
}

impl WgpuRenderer {
    /// Requests a compatible adapter and creates the GPU pipeline.
    pub async fn new(
        instance: &wgpu::Instance,
        compatible_surface: Option<&wgpu::Surface<'_>>,
        format: wgpu::TextureFormat,
        power_preference: wgpu::PowerPreference,
    ) -> Result<Self, GpuRendererError> {
        let adapter = instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference,
            compatible_surface,
            force_fallback_adapter: false,
        }).await.ok_or(GpuRendererError::NoAdapter)?;
        let (device, queue) = adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("CUI WGPU device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::downlevel_defaults(),
        }, None).await.map_err(GpuRendererError::RequestDevice)?;

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("CUI rounded rectangle shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("CUI pipeline layout"),
            bind_group_layouts: &[],
            push_constant_ranges: &[],
        });
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x2, 1 => Float32x2, 2 => Float32x2, 3 => Float32,
            4 => Float32x4, 5 => Float32x4, 6 => Float32, 7 => Float32,
            8 => Float32, 9 => Float32, 10 => Float32
        ];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("CUI rounded rectangle pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attributes,
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });
        Ok(Self { device, queue, pipeline, format })
    }

    pub fn device(&self) -> &wgpu::Device { &self.device }
    pub fn queue(&self) -> &wgpu::Queue { &self.queue }
    pub fn format(&self) -> wgpu::TextureFormat { self.format }

    /// Encodes a CUI draw list into a caller-owned render pass target.
    /// The caller controls submission and presentation. Text, image and video
    /// commands are counted in the report rather than silently misrendered.
    pub fn render_to_view(
        &self,
        target: &wgpu::TextureView,
        size: Size,
        list: &DrawList,
        clear: Option<wgpu::Color>,
    ) -> Result<RenderReport, GpuRendererError> {
        if !size.width.is_finite() || !size.height.is_finite()
            || size.width <= 0.0 || size.height <= 0.0
            || size.width > u32::MAX as f32 || size.height > u32::MAX as f32 {
            return Err(GpuRendererError::InvalidTargetSize);
        }
        list.validate().map_err(GpuRendererError::InvalidDrawList)?;
        let width = size.width.round().max(1.0) as u32;
        let height = size.height.round().max(1.0) as u32;

        let mut report = RenderReport::default();
        let screen = Rect::new(0.0, 0.0, width as f32, height as f32);
        let mut clips = vec![screen];
        let mut vertices = Vec::<Vertex>::new();
        let mut batches: Vec<(u32, u32, Rect)> = Vec::new();
        for command in &list.commands {
            match command {
                DrawCommand::ClipPush { rect } => clips.push(intersect(*clips.last().unwrap_or(&screen), *rect)),
                DrawCommand::ClipPop => { if clips.len() > 1 { clips.pop(); } },
                DrawCommand::RoundedRect { rect, radius, fill, stroke, stroke_width, opacity } => {
                    let clip = *clips.last().unwrap_or(&screen);
                    if let Some(scissor) = pixel_scissor(clip, width, height) {
                        let rect_vertices = rectangle_vertices(*rect, *radius, *fill, *stroke, *stroke_width, *opacity, 0.0, 0.0, 1.0, width as f32, height as f32);
                        let first = vertices.len() as u32;
                        vertices.extend_from_slice(&rect_vertices);
                        let scissor_rect = Rect::new(scissor.0 as f32, scissor.1 as f32, scissor.2 as f32, scissor.3 as f32);
                        append_batch(&mut batches, first, 6, scissor_rect);
                        report.rectangles_drawn += 1;
                    }
                }
                DrawCommand::MaterialRect { rect, radius, material, stroke, stroke_width } => {
                    let clip = *clips.last().unwrap_or(&screen);
                    if let Some(scissor) = pixel_scissor(clip, width, height) {
                        let (fill, grain, seed, grain_scale) = material_parameters(*material);
                        let rect_vertices = rectangle_vertices(*rect, *radius, fill, *stroke, *stroke_width, 1.0, grain, seed, grain_scale, width as f32, height as f32);
                        let first = vertices.len() as u32;
                        vertices.extend_from_slice(&rect_vertices);
                        let scissor_rect = Rect::new(scissor.0 as f32, scissor.1 as f32, scissor.2 as f32, scissor.3 as f32);
                        append_batch(&mut batches, first, 6, scissor_rect);
                        report.rectangles_drawn += 1;
                    }
                }
                DrawCommand::Text { .. } | DrawCommand::TextOwned { .. }
                | DrawCommand::Image { .. } | DrawCommand::Video { .. } => report.unsupported_commands += 1,
            }
        }

        let vertex_buffer = if vertices.is_empty() { None } else {
            Some(self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("CUI frame vertices"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            }))
        };
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("CUI frame encoder") });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("CUI frame"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: clear.map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipeline);
            if let Some(buffer) = &vertex_buffer {
                pass.set_vertex_buffer(0, buffer.slice(..));
                for (first, count, scissor) in &batches {
                    pass.set_scissor_rect(scissor.x as u32, scissor.y as u32, scissor.width as u32, scissor.height as u32);
                    pass.draw(*first..(*first + *count), 0..1);
                    report.draw_calls += 1;
                }
            }
        }
        self.queue.submit(Some(encoder.finish()));
        Ok(report)
    }
}

fn color(c: Color) -> [f32; 4] { [c.r as f32 / 255.0, c.g as f32 / 255.0, c.b as f32 / 255.0, c.a as f32 / 255.0] }

fn material_parameters(material: cui_core::Material) -> (Color, f32, f32, f32) {
    match material {
        cui_core::Material::Solid => (Color::TRANSPARENT, 0.0, 0.0, 1.0),
        cui_core::Material::Grain { amount, scale, seed } => {
            let grain = amount.clamp(0.0, 1.0) * 0.16;
            (Color::rgba(128, 128, 128, 42), grain, seed as f32, scale.max(0.25))
        }
        cui_core::Material::FrostedGlass { tint, opacity, grain, seed, .. } => {
            (Color::rgba(tint.r, tint.g, tint.b, (opacity.clamp(0.0, 1.0) * 255.0) as u8), grain.clamp(0.0, 1.0) * 0.16, seed as f32, 1.0)
        }
    }
}

fn rectangle_vertices(rect: Rect, radius: f32, fill: Color, stroke: Color, stroke_width: f32, opacity: f32, grain: f32, seed: f32, grain_scale: f32, width: f32, height: f32) -> [Vertex; 6] {
    let left = rect.x;
    let top = rect.y;
    let right = rect.x + rect.width;
    let bottom = rect.y + rect.height;
    let pos = |x: f32, y: f32| [x / width * 2.0 - 1.0, 1.0 - y / height * 2.0];
    let make = |x: f32, y: f32| Vertex {
        position: pos(x, y), local: [x - left, y - top], rect_size: [rect.width, rect.height],
        radius: radius.max(0.0).min(rect.width.min(rect.height) * 0.5), fill: color(fill),
        stroke: color(stroke), stroke_width: stroke_width.max(0.0), opacity: opacity.clamp(0.0, 1.0), grain, seed, grain_scale: grain_scale.max(0.25),
    };
    [make(left, top), make(right, top), make(left, bottom), make(left, bottom), make(right, top), make(right, bottom)]
}

fn append_batch(batches: &mut Vec<(u32, u32, Rect)>, first: u32, count: u32, scissor: Rect) {
    if let Some((_, previous_count, previous_scissor)) = batches.last_mut() {
        if *previous_scissor == scissor {
            *previous_count += count;
            return;
        }
    }
    batches.push((first, count, scissor));
}

fn intersect(a: Rect, b: Rect) -> Rect {
    let x = a.x.max(b.x); let y = a.y.max(b.y);
    let right = (a.x + a.width).min(b.x + b.width);
    let bottom = (a.y + a.height).min(b.y + b.height);
    Rect::new(x, y, (right - x).max(0.0), (bottom - y).max(0.0))
}

fn pixel_scissor(rect: Rect, width: u32, height: u32) -> Option<(u32, u32, u32, u32)> {
    let x = rect.x.floor().max(0.0).min(width as f32) as u32;
    let y = rect.y.floor().max(0.0).min(height as f32) as u32;
    let right = (rect.x + rect.width).ceil().max(0.0).min(width as f32) as u32;
    let bottom = (rect.y + rect.height).ceil().max(0.0).min(height as f32) as u32;
    (right > x && bottom > y).then_some((x, y, right - x, bottom - y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn material_parameters_preserve_frosted_tint_and_grain() {
        let (fill, grain, seed, grain_scale) = material_parameters(cui_core::Material::FrostedGlass {
            tint: Color::rgb(20, 30, 40), opacity: 0.5, grain: 0.25, blur_radius: 8.0, seed: 17,
        });
        assert_eq!(fill, Color::rgba(20, 30, 40, 127));
        assert!((grain - 0.04).abs() < 0.0001);
        assert_eq!(seed, 17.0);
        assert_eq!(grain_scale, 1.0);
    }

    #[test]
    fn grain_shader_uses_framebuffer_space_for_non_repeating_surfaces() {
        assert!(SHADER.contains("In the fragment stage, @builtin(position) is expressed in framebuffer pixels."));
        assert!(SHADER.contains("floor(in.position.xy / max(in.grain_scale, 0.25))"));
        assert!(!SHADER.contains("floor(in.local / max(in.grain_scale, 0.25))"));
    }

    #[test]
    fn grain_material_preserves_requested_texture_scale() {
        let (_, grain, seed, scale) = material_parameters(cui_core::Material::Grain {
            amount: 0.5, scale: 3.5, seed: 99,
        });
        assert!((grain - 0.08).abs() < 0.0001);
        assert_eq!(seed, 99.0);
        assert_eq!(scale, 3.5);
    }

    #[test]
    fn rectangle_vertex_generation_keeps_local_coordinates() {
        let vertices = rectangle_vertices(Rect::new(10.0, 20.0, 30.0, 40.0), 6.0,
            Color::WHITE, Color::BLACK, 1.0, 0.5, 0.0, 0.0, 1.0, 100.0, 100.0);
        assert_eq!(vertices[0].local, [0.0, 0.0]);
        assert_eq!(vertices[5].local, [30.0, 40.0]);
        assert_eq!(vertices[0].radius, 6.0);
    }

    #[test]
    fn adjacent_rectangles_with_same_scissor_share_a_draw_batch() {
        let clip = Rect::new(0.0, 0.0, 100.0, 100.0);
        let mut batches = Vec::new();
        append_batch(&mut batches, 0, 6, clip);
        append_batch(&mut batches, 6, 6, clip);
        assert_eq!(batches, vec![(0, 12, clip)]);
    }

    #[test]
    fn different_scissors_preserve_separate_batches_and_order() {
        let a = Rect::new(0.0, 0.0, 50.0, 50.0);
        let b = Rect::new(10.0, 10.0, 20.0, 20.0);
        let mut batches = Vec::new();
        append_batch(&mut batches, 0, 6, a);
        append_batch(&mut batches, 6, 6, b);
        assert_eq!(batches, vec![(0, 6, a), (6, 6, b)]);
    }

    #[test]
    fn clipping_intersects_nested_regions() {
        let clip = intersect(Rect::new(0.0, 0.0, 20.0, 20.0), Rect::new(5.0, 4.0, 20.0, 2.0));
        assert_eq!(clip, Rect::new(5.0, 4.0, 15.0, 2.0));
    }
}
