//! wgpu renderer for the QUAZAR 3D universe, drawn through an egui-wgpu paint
//! callback.
//!
//! # Frame structure
//!
//! For every frame the callback's `prepare` records (into egui's encoder):
//!
//! 1. **Scene pass** → `Rgba16Float` HDR colour + `Depth32Float` at
//!    `native_size × snapshot.render_scale` (scale clamped to `0.67..=1.0`):
//!    full-screen black hole shader (HDR, no depth write) → lit GLB meshes
//!    (depth test `Less`, depth write on) → additive star billboards and
//!    additive lines (depth test `LessEqual`, no depth write). Meshes first so
//!    planets occlude stars behind them.
//! 2. **Bloom chain**: bright-pass + downsample to half res (mip 0), then three
//!    plain 2× downsamples (quarter, eighth, 1/16). All `Rgba16Float`.
//! 3. **Composite pass** → LDR texture at native resolution (`Rgba8UnormSrgb`
//!    when the egui target is sRGB, else `Rgba8Unorm` with manual gamma 2.2):
//!    scene + weighted bloom → exposure → ACES → palette-tinted vignette →
//!    optional lock glow → grain/dither.
//!
//! The callback's `paint` then blits the LDR texture into egui's render pass
//! with a pipeline matching `target_format` (egui sets the viewport to the
//! callback rect).
//!
//! `SceneRenderer` is created once and stored in
//! `render_state.renderer.write().callback_resources`; each frame the app adds
//! `egui_wgpu::Callback::new_paint_callback(rect, SceneCallback { snapshot })`.
//!
//! # Fullscreen-UV convention
//!
//! Every fullscreen vertex shader emits `uv = xy` with `uv.y = 0` at NDC
//! bottom. Passes sampling a previous offscreen texture flip `v`; the final
//! `paint` pass samples the LDR texture with the same flip. Offscreen targets
//! are therefore never upside-down.

mod models;

use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

use crate::scene3d::{CameraFrame, LineVertex, Palette, SceneSnapshot, StarInstance};
use models::{MeshGpuInstance, MeshVertex, ModelStore};

/// Offscreen HDR scene format.
pub const SCENE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// Offscreen depth format.
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Number of bloom mip levels (half, quarter, eighth, 1/16).
pub const BLOOM_LEVELS: usize = 4;
/// Lowest dynamic-resolution scale the renderer accepts.
pub const MIN_RENDER_SCALE: f32 = 0.67;
/// Highest dynamic-resolution scale.
pub const MAX_RENDER_SCALE: f32 = 1.0;

// ---------------------------------------------------------------------------
// GPU uniform layouts (all fields are 16-byte aligned vec4s / mat4s).
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct BhParams {
    inv_view_proj: [[f32; 4]; 4],
    cam_pos_energy: [f32; 4],
    time_aspect_density_glow: [f32; 4],
    disk_hot: [f32; 4],
    disk_mid: [f32; 4],
    disk_cool: [f32; 4],
    ring: [f32; 4],
    bg_tint: [f32; 4],
    nebula_a: [f32; 4],
    nebula_b: [f32; 4],
    viewport: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct StarParams {
    view: [[f32; 4]; 4],
    proj: [[f32; 4]; 4],
    viewport_time: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LineParams {
    view_proj: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MeshParams {
    view_proj: [[f32; 4]; 4],
    cam_pos_time: [f32; 4],
    light_col: [f32; 4],
    fill_col: [f32; 4],
    glow: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct BloomParams {
    data: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CompositeParams {
    time_exposure_bloom_vignette: [f32; 4],
    grain_gamma_lock_glow: [f32; 4],
    vignette_tint: [f32; 4],
    inv_ldr_res: [f32; 4],
}

const _: () = {
    assert!(std::mem::size_of::<BhParams>() == 64 + 10 * 16);
    assert!(std::mem::size_of::<StarParams>() == 64 + 64 + 16);
    assert!(std::mem::size_of::<LineParams>() == 64);
    assert!(std::mem::size_of::<MeshParams>() == 64 + 4 * 16);
    assert!(std::mem::size_of::<BloomParams>() == 16);
    assert!(std::mem::size_of::<CompositeParams>() == 64);
};

// ---------------------------------------------------------------------------
// Public callback
// ---------------------------------------------------------------------------

/// Egui paint callback that renders one [`SceneSnapshot`].
///
/// Clone-free: wrap the snapshot in `Arc` and add the callback each frame with
/// `egui_wgpu::Callback::new_paint_callback(rect, SceneCallback { snapshot })`.
pub struct SceneCallback {
    pub snapshot: Arc<SceneSnapshot>,
}

impl egui_wgpu::CallbackTrait for SceneCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen_descriptor: &egui_wgpu::ScreenDescriptor,
        egui_encoder: &mut wgpu::CommandEncoder,
        callback_resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(renderer) = callback_resources.get_mut::<SceneRenderer>() {
            renderer.prepare(
                &self.snapshot,
                device,
                queue,
                screen_descriptor,
                egui_encoder,
            );
        } else {
            log::warn!("SceneRenderer missing from egui callback resources");
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        callback_resources: &egui_wgpu::CallbackResources,
    ) {
        if let Some(renderer) = callback_resources.get::<SceneRenderer>() {
            renderer.paint(render_pass);
        }
    }
}

// ---------------------------------------------------------------------------
// Render targets + their bind groups
// ---------------------------------------------------------------------------

struct Targets {
    screen_size: [u32; 2],
    render_size: [u32; 2],
    /// Kept alive for the views/bind groups below.
    _textures: Vec<wgpu::Texture>,
    scene_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    bloom_views: [wgpu::TextureView; BLOOM_LEVELS],
    ldr_view: wgpu::TextureView,
    bright_bg: wgpu::BindGroup,
    /// `down_bgs[i]` samples bloom mip `i` and renders into bloom mip `i + 1`.
    down_bgs: [wgpu::BindGroup; BLOOM_LEVELS - 1],
    composite_bg: wgpu::BindGroup,
    paint_bg: wgpu::BindGroup,
}

// ---------------------------------------------------------------------------
// SceneRenderer
// ---------------------------------------------------------------------------

/// Owns every GPU resource needed to draw the QUAZAR scene.
///
/// Insert into `CallbackResources` once after creating the eframe window:
/// ```ignore
/// let renderer = SceneRenderer::new(&rs.device, &rs.queue, rs.target_format);
/// rs.renderer.write().callback_resources.insert(renderer);
/// ```
pub struct SceneRenderer {
    ldr_format: wgpu::TextureFormat,
    ldr_is_srgb: bool,

    // Pipelines
    bh_pipeline: wgpu::RenderPipeline,
    star_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    mesh_pipeline: wgpu::RenderPipeline,
    bright_pipeline: wgpu::RenderPipeline,
    down_pipeline: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,
    paint_pipeline: wgpu::RenderPipeline,

    // Layouts needed after construction (to rebuild targets on resize)
    bright_bgl: wgpu::BindGroupLayout,
    composite_bgl: wgpu::BindGroupLayout,
    paint_bgl: wgpu::BindGroupLayout,

    // Uniform buffers + static bind groups
    bh_uni_buf: wgpu::Buffer,
    bh_bg: wgpu::BindGroup,
    star_uni_buf: wgpu::Buffer,
    star_bg: wgpu::BindGroup,
    line_uni_buf: wgpu::Buffer,
    line_bg: wgpu::BindGroup,
    mesh_uni_buf: wgpu::Buffer,
    mesh_bg: wgpu::BindGroup,
    bloom_uni_buf: wgpu::Buffer,
    composite_uni_buf: wgpu::Buffer,
    sampler: wgpu::Sampler,

    // Geometry
    quad_buf: wgpu::Buffer,
    models: ModelStore,

    // Dynamically grown per-frame instance/vertex buffers
    star_inst_buf: wgpu::Buffer,
    star_inst_cap: u32,
    line_vert_buf: wgpu::Buffer,
    line_vert_cap: u32,
    mesh_inst_buf: wgpu::Buffer,
    mesh_inst_cap: u32,
    mesh_batches: [Vec<MeshGpuInstance>; 6],

    // Current frame targets (recreated on resize / scale change)
    targets: Option<Targets>,

    // Diagnostics (read by the F3 overlay / logs)
    last_render_size: [u32; 2],
    frames_prepared: u64,
}

impl SceneRenderer {
    /// Build pipelines, load embedded GLB models and initialise buffers.
    ///
    /// `target_format` is `render_state.target_format` (the window surface
    /// format egui renders into).
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target_format: wgpu::TextureFormat,
    ) -> Self {
        let ldr_is_srgb = target_format.is_srgb();
        let ldr_format = if ldr_is_srgb {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };
        log::info!(
            "SceneRenderer: target_format={target_format:?}, ldr_format={ldr_format:?}, scene_format={SCENE_FORMAT:?}"
        );

        // ---- Shader modules ----
        let bh_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("quazar.blackhole.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/blackhole.wgsl").into()),
        });
        let star_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("quazar.star.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/star.wgsl").into()),
        });
        let line_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("quazar.line.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/line.wgsl").into()),
        });
        let mesh_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("quazar.mesh.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/mesh.wgsl").into()),
        });
        let bloom_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("quazar.bloom.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/bloom.wgsl").into()),
        });
        let composite_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("quazar.composite.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/composite.wgsl").into()),
        });
        let paint_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("quazar.paint.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/paint.wgsl").into()),
        });

        // ---- Bind group layouts ----
        let uniform_entry = |visibility: wgpu::ShaderStages| wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let tex_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let sampler_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };

        let bh_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("quazar.bh_bgl"),
            entries: &[uniform_entry(wgpu::ShaderStages::FRAGMENT)],
        });
        let star_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("quazar.star_bgl"),
            entries: &[uniform_entry(wgpu::ShaderStages::VERTEX_FRAGMENT)],
        });
        let line_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("quazar.line_bgl"),
            entries: &[uniform_entry(wgpu::ShaderStages::VERTEX)],
        });
        let mesh_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("quazar.mesh_bgl"),
            entries: &[uniform_entry(wgpu::ShaderStages::VERTEX_FRAGMENT)],
        });
        let bright_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("quazar.bright_bgl"),
            entries: &[
                uniform_entry(wgpu::ShaderStages::FRAGMENT),
                tex_entry(1),
                sampler_entry(2),
            ],
        });
        let composite_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("quazar.composite_bgl"),
            entries: &[
                uniform_entry(wgpu::ShaderStages::FRAGMENT),
                tex_entry(1),
                sampler_entry(2),
                tex_entry(3),
                tex_entry(4),
                tex_entry(5),
                tex_entry(6),
            ],
        });
        let paint_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("quazar.paint_bgl"),
            entries: &[tex_entry(0), sampler_entry(1)],
        });

        // ---- Uniform buffers + static bind groups ----
        let make_uni = |label: &str, size: u64| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let bh_uni_buf = make_uni("quazar.bh_uni", std::mem::size_of::<BhParams>() as u64);
        let star_uni_buf = make_uni("quazar.star_uni", std::mem::size_of::<StarParams>() as u64);
        let line_uni_buf = make_uni("quazar.line_uni", std::mem::size_of::<LineParams>() as u64);
        let mesh_uni_buf = make_uni("quazar.mesh_uni", std::mem::size_of::<MeshParams>() as u64);
        let bloom_uni_buf = make_uni(
            "quazar.bloom_uni",
            std::mem::size_of::<BloomParams>() as u64,
        );
        let composite_uni_buf = make_uni(
            "quazar.composite_uni",
            std::mem::size_of::<CompositeParams>() as u64,
        );

        let make_uni_bg = |label: &str, bgl: &wgpu::BindGroupLayout, buf: &wgpu::Buffer| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buf.as_entire_binding(),
                }],
            })
        };
        let bh_bg = make_uni_bg("quazar.bh_bg", &bh_bgl, &bh_uni_buf);
        let star_bg = make_uni_bg("quazar.star_bg", &star_bgl, &star_uni_buf);
        let line_bg = make_uni_bg("quazar.line_bg", &line_bgl, &line_uni_buf);
        let mesh_bg = make_uni_bg("quazar.mesh_bg", &mesh_bgl, &mesh_uni_buf);

        // ---- Sampler + fullscreen triangle vertex data ----
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("quazar.linear_clamp"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        // Unit billboard corners (triangle list, 2 triangles).
        let quad_vertices: [[f32; 2]; 6] = [
            [-1.0, -1.0],
            [1.0, -1.0],
            [-1.0, 1.0],
            [-1.0, 1.0],
            [1.0, -1.0],
            [1.0, 1.0],
        ];
        let quad_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("quazar.star_quad"),
            contents: bytemuck::cast_slice(&quad_vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });

        // ---- Pipeline layouts ----
        let layout_bh = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("quazar.bh_layout"),
            bind_group_layouts: &[&bh_bgl],
            push_constant_ranges: &[],
        });
        let layout_star = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("quazar.star_layout"),
            bind_group_layouts: &[&star_bgl],
            push_constant_ranges: &[],
        });
        let layout_line = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("quazar.line_layout"),
            bind_group_layouts: &[&line_bgl],
            push_constant_ranges: &[],
        });
        let layout_mesh = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("quazar.mesh_layout"),
            bind_group_layouts: &[&mesh_bgl],
            push_constant_ranges: &[],
        });
        let layout_bright = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("quazar.bright_layout"),
            bind_group_layouts: &[&bright_bgl],
            push_constant_ranges: &[],
        });
        // Both bloom entry points live in one WGSL module (uniform @0, texture @1, sampler @2),
        // so the downsample pipeline shares the bright pass bind group layout.
        let layout_down = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("quazar.down_layout"),
            bind_group_layouts: &[&bright_bgl],
            push_constant_ranges: &[],
        });
        let layout_composite = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("quazar.composite_layout"),
            bind_group_layouts: &[&composite_bgl],
            push_constant_ranges: &[],
        });
        let layout_paint = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("quazar.paint_layout"),
            bind_group_layouts: &[&paint_bgl],
            push_constant_ranges: &[],
        });

        // ---- Pipelines ----
        let additive = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let scene_depth = |depth_write_enabled: bool, depth_compare: wgpu::CompareFunction| {
            Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled,
                depth_compare,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            })
        };
        let no_blend_target = |format: wgpu::TextureFormat| {
            Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })
        };

        // Black hole: full-screen triangle, HDR out, depth attachment present but unused.
        let bh_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("quazar.bh_pipeline"),
            layout: Some(&layout_bh),
            vertex: wgpu::VertexState {
                module: &bh_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &bh_shader,
                entry_point: Some("fs_main"),
                targets: &[no_blend_target(SCENE_FORMAT)],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: scene_depth(false, wgpu::CompareFunction::Always),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        // Stars: unit quad (slot 0) + StarInstance (slot 1, per instance), additive.
        let star_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("quazar.star_pipeline"),
            layout: Some(&layout_star),
            vertex: wgpu::VertexState {
                module: &star_shader,
                entry_point: Some("vs_main"),
                buffers: &[
                    wgpu::VertexBufferLayout {
                        array_stride: 8,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &[wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x2,
                            offset: 0,
                            shader_location: 0,
                        }],
                    },
                    wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<StarInstance>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &[
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x4,
                                offset: 0,
                                shader_location: 1,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x4,
                                offset: 16,
                                shader_location: 2,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x4,
                                offset: 32,
                                shader_location: 3,
                            },
                        ],
                    },
                ],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &star_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: SCENE_FORMAT,
                    blend: Some(additive),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: scene_depth(false, wgpu::CompareFunction::LessEqual),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        // Lines: LineList, additive, depth-tested against meshes only.
        let line_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("quazar.line_pipeline"),
            layout: Some(&layout_line),
            vertex: wgpu::VertexState {
                module: &line_shader,
                entry_point: Some("vs_main"),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<LineVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x3,
                            offset: 0,
                            shader_location: 0,
                        },
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x4,
                            offset: 12,
                            shader_location: 1,
                        },
                    ],
                }],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &line_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: SCENE_FORMAT,
                    blend: Some(additive),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::LineList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: scene_depth(false, wgpu::CompareFunction::LessEqual),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        // Meshes: MeshVertex (slot 0) + MeshGpuInstance (slot 1, per instance).
        let mesh_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("quazar.mesh_pipeline"),
            layout: Some(&layout_mesh),
            vertex: wgpu::VertexState {
                module: &mesh_shader,
                entry_point: Some("vs_main"),
                buffers: &[
                    wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<MeshVertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &[
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x3,
                                offset: 0,
                                shader_location: 0,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x3,
                                offset: 12,
                                shader_location: 1,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x3,
                                offset: 24,
                                shader_location: 2,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x3,
                                offset: 36,
                                shader_location: 3,
                            },
                        ],
                    },
                    wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<MeshGpuInstance>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &[
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x4,
                                offset: 0,
                                shader_location: 4,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x4,
                                offset: 16,
                                shader_location: 5,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x4,
                                offset: 32,
                                shader_location: 6,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x4,
                                offset: 48,
                                shader_location: 7,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x4,
                                offset: 64,
                                shader_location: 8,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x4,
                                offset: 80,
                                shader_location: 9,
                            },
                        ],
                    },
                ],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &mesh_shader,
                entry_point: Some("fs_main"),
                targets: &[no_blend_target(SCENE_FORMAT)],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: scene_depth(true, wgpu::CompareFunction::Less),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        // Bloom bright pass.
        let bright_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("quazar.bright_pipeline"),
            layout: Some(&layout_bright),
            vertex: wgpu::VertexState {
                module: &bloom_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &bloom_shader,
                entry_point: Some("fs_bright"),
                targets: &[no_blend_target(SCENE_FORMAT)],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        // Bloom downsample.
        let down_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("quazar.down_pipeline"),
            layout: Some(&layout_down),
            vertex: wgpu::VertexState {
                module: &bloom_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &bloom_shader,
                entry_point: Some("fs_down"),
                targets: &[no_blend_target(SCENE_FORMAT)],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        // Composite → LDR target.
        let composite_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("quazar.composite_pipeline"),
            layout: Some(&layout_composite),
            vertex: wgpu::VertexState {
                module: &composite_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &composite_shader,
                entry_point: Some("fs_main"),
                targets: &[no_blend_target(ldr_format)],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        // Final blit into the egui render pass (window target format).
        let paint_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("quazar.paint_pipeline"),
            layout: Some(&layout_paint),
            vertex: wgpu::VertexState {
                module: &paint_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &paint_shader,
                entry_point: Some("fs_main"),
                targets: &[no_blend_target(target_format)],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        // ---- Embedded models ----
        let models = ModelStore::load(device, queue);

        // ---- Dynamic buffers (initial capacities) ----
        let vertex_dst = wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST;
        let make_dyn = |label: &str, cap: u32, stride: u64| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: cap as u64 * stride,
                usage: vertex_dst,
                mapped_at_creation: false,
            })
        };
        let star_inst_cap = 256;
        let line_vert_cap = 1024;
        let mesh_inst_cap = 64;
        let star_inst_buf = make_dyn(
            "quazar.star_instances",
            star_inst_cap,
            std::mem::size_of::<StarInstance>() as u64,
        );
        let line_vert_buf = make_dyn(
            "quazar.line_vertices",
            line_vert_cap,
            std::mem::size_of::<LineVertex>() as u64,
        );
        let mesh_inst_buf = make_dyn(
            "quazar.mesh_instances",
            mesh_inst_cap,
            std::mem::size_of::<MeshGpuInstance>() as u64,
        );

        Self {
            ldr_format,
            ldr_is_srgb,
            bh_pipeline,
            star_pipeline,
            line_pipeline,
            mesh_pipeline,
            bright_pipeline,
            down_pipeline,
            composite_pipeline,
            paint_pipeline,
            bright_bgl,
            composite_bgl,
            paint_bgl,
            bh_uni_buf,
            bh_bg,
            star_uni_buf,
            star_bg,
            line_uni_buf,
            line_bg,
            mesh_uni_buf,
            mesh_bg,
            bloom_uni_buf,
            composite_uni_buf,
            sampler,
            quad_buf,
            models,
            star_inst_buf,
            star_inst_cap,
            line_vert_buf,
            line_vert_cap,
            mesh_inst_buf,
            mesh_inst_cap,
            mesh_batches: std::array::from_fn(|_| Vec::new()),
            targets: None,
            last_render_size: [0, 0],
            frames_prepared: 0,
        }
    }

    /// Size of the most recent offscreen HDR render target (physical pixels).
    pub fn last_render_size(&self) -> [u32; 2] {
        self.last_render_size
    }

    /// Number of frames recorded so far.
    pub fn frames_prepared(&self) -> u64 {
        self.frames_prepared
    }

    // -- target creation -----------------------------------------------------

    /// Bind group for a bloom downsample source: uniform @0 (unused by fs_down),
    /// texture @1, sampler @2 — matching `bloom.wgsl` globals.
    fn make_bloom_src_bg(
        &self,
        device: &wgpu::Device,
        view: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("quazar.down_bg"),
            layout: &self.bright_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.bloom_uni_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }

    fn make_tex_bg(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        view: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("quazar.tex_bg"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        })
    }

    fn create_targets(
        &self,
        device: &wgpu::Device,
        screen_size: [u32; 2],
        render_size: [u32; 2],
    ) -> Targets {
        let mut textures: Vec<wgpu::Texture> = Vec::with_capacity(1 + 1 + BLOOM_LEVELS + 1);
        let mut make_view = |label: &str,
                             size: [u32; 2],
                             format: wgpu::TextureFormat,
                             usage: wgpu::TextureUsages|
         -> wgpu::TextureView {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size[0].max(1),
                    height: size[1].max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            });
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            textures.push(tex);
            view
        };

        let color_usage =
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let scene_view = make_view("quazar.scene_hdr", render_size, SCENE_FORMAT, color_usage);
        let depth_view = make_view(
            "quazar.scene_depth",
            render_size,
            DEPTH_FORMAT,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );

        let mut bloom_sizes = [[0u32; 2]; BLOOM_LEVELS];
        bloom_sizes[0] = [(render_size[0] / 2).max(1), (render_size[1] / 2).max(1)];
        for i in 1..BLOOM_LEVELS {
            bloom_sizes[i] = [
                (bloom_sizes[i - 1][0] / 2).max(1),
                (bloom_sizes[i - 1][1] / 2).max(1),
            ];
        }
        let bloom_views: [wgpu::TextureView; BLOOM_LEVELS] = std::array::from_fn(|i| {
            make_view(
                &format!("quazar.bloom{i}"),
                bloom_sizes[i],
                SCENE_FORMAT,
                color_usage,
            )
        });

        let ldr_view = make_view(
            "quazar.composite_ldr",
            screen_size,
            self.ldr_format,
            color_usage,
        );

        // Bind groups that reference this target set.
        let bright_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("quazar.bright_bg"),
            layout: &self.bright_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.bloom_uni_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&scene_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        let down_bgs = [
            self.make_bloom_src_bg(device, &bloom_views[0]),
            self.make_bloom_src_bg(device, &bloom_views[1]),
            self.make_bloom_src_bg(device, &bloom_views[2]),
        ];
        let composite_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("quazar.composite_bg"),
            layout: &self.composite_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.composite_uni_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&scene_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&bloom_views[0]),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&bloom_views[1]),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&bloom_views[2]),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&bloom_views[3]),
                },
            ],
        });
        let paint_bg = Self::make_tex_bg(device, &self.paint_bgl, &ldr_view, &self.sampler);

        Targets {
            screen_size,
            render_size,
            _textures: textures,
            scene_view,
            depth_view,
            bloom_views,
            ldr_view,
            bright_bg,
            down_bgs,
            composite_bg,
            paint_bg,
        }
    }

    // -- per-frame preparation ----------------------------------------------

    fn prepare(
        &mut self,
        snapshot: &SceneSnapshot,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: &egui_wgpu::ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
    ) {
        let sw = screen.size_in_pixels[0].max(1);
        let sh = screen.size_in_pixels[1].max(1);
        let screen_size = [sw, sh];
        let scale = snapshot
            .render_scale
            .clamp(MIN_RENDER_SCALE, MAX_RENDER_SCALE);
        let render_size = scaled_render_size(screen_size, scale);
        let [rw, rh] = render_size;

        let needs_targets = match &self.targets {
            Some(t) => t.screen_size != screen_size || t.render_size != render_size,
            None => true,
        };
        if needs_targets {
            log::debug!(
                "render targets: screen {}x{} -> render {}x{} (scale {:.2})",
                sw,
                sh,
                rw,
                rh,
                scale
            );
            let targets = self.create_targets(device, screen_size, render_size);
            self.targets = Some(targets);
        }
        self.last_render_size = render_size;
        self.frames_prepared += 1;

        let cam: &CameraFrame = &snapshot.camera;
        let pal: &Palette = &snapshot.palette;
        let aspect = rw as f32 / rh as f32;

        // ---- Upload dynamic geometry ----
        let star_count = snapshot.stars.len().min(u32::MAX as usize) as u32;
        if star_count > 0 {
            ensure_buffer(
                device,
                &mut self.star_inst_buf,
                &mut self.star_inst_cap,
                star_count,
                "quazar.star_instances",
                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                std::mem::size_of::<StarInstance>() as u64,
                256,
            );
            queue.write_buffer(
                &self.star_inst_buf,
                0,
                bytemuck::cast_slice(&snapshot.stars),
            );
        }

        // LineList needs whole pairs: drop a trailing odd vertex if present.
        let line_verts = (snapshot.lines.len() & !1).min(u32::MAX as usize) as u32;
        if line_verts > 0 {
            ensure_buffer(
                device,
                &mut self.line_vert_buf,
                &mut self.line_vert_cap,
                line_verts,
                "quazar.line_vertices",
                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                std::mem::size_of::<LineVertex>() as u64,
                1024,
            );
            queue.write_buffer(
                &self.line_vert_buf,
                0,
                bytemuck::cast_slice(&snapshot.lines[..line_verts as usize]),
            );
        }

        // Batch mesh instances per model kind.
        for batch in &mut self.mesh_batches {
            batch.clear();
        }
        for m in &snapshot.meshes {
            self.mesh_batches[m.model.index()].push(MeshGpuInstance {
                model: m.transform,
                tint: m.tint,
                emissive: m.emissive,
            });
        }
        let mesh_total: u32 = self.mesh_batches.iter().map(|b| b.len() as u32).sum();
        if mesh_total > 0 {
            ensure_buffer(
                device,
                &mut self.mesh_inst_buf,
                &mut self.mesh_inst_cap,
                mesh_total,
                "quazar.mesh_instances",
                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                std::mem::size_of::<MeshGpuInstance>() as u64,
                64,
            );
            let mut elem_offset = 0usize;
            for batch in &self.mesh_batches {
                if batch.is_empty() {
                    continue;
                }
                let byte_offset = (elem_offset * std::mem::size_of::<MeshGpuInstance>()) as u64;
                queue.write_buffer(
                    &self.mesh_inst_buf,
                    byte_offset,
                    bytemuck::cast_slice(batch),
                );
                elem_offset += batch.len();
            }
        }

        // ---- Upload uniforms ----
        let glow = snapshot.temporal_glow.clamp(0.0, 1.0);
        let density = snapshot.star_density.clamp(0.0, 1.0);
        let bh = BhParams {
            inv_view_proj: cam.inv_view_proj,
            cam_pos_energy: [cam.cam_pos[0], cam.cam_pos[1], cam.cam_pos[2], cam.energy],
            time_aspect_density_glow: [snapshot.time, aspect, density, glow],
            disk_hot: [pal.disk_hot[0], pal.disk_hot[1], pal.disk_hot[2], 0.0],
            disk_mid: [pal.disk_mid[0], pal.disk_mid[1], pal.disk_mid[2], 0.0],
            disk_cool: [pal.disk_cool[0], pal.disk_cool[1], pal.disk_cool[2], 0.0],
            ring: [pal.ring[0], pal.ring[1], pal.ring[2], 0.0],
            bg_tint: [pal.bg_tint[0], pal.bg_tint[1], pal.bg_tint[2], 0.0],
            nebula_a: [pal.nebula_a[0], pal.nebula_a[1], pal.nebula_a[2], 0.0],
            nebula_b: [pal.nebula_b[0], pal.nebula_b[1], pal.nebula_b[2], 0.0],
            viewport: [rw as f32, rh as f32, 1.0 / rw as f32, 1.0 / rh as f32],
        };
        queue.write_buffer(&self.bh_uni_buf, 0, bytemuck::bytes_of(&bh));

        let star = StarParams {
            view: cam.view,
            proj: cam.proj,
            viewport_time: [rw as f32, rh as f32, snapshot.time, glow],
        };
        queue.write_buffer(&self.star_uni_buf, 0, bytemuck::bytes_of(&star));

        let line = LineParams {
            view_proj: cam.view_proj,
        };
        queue.write_buffer(&self.line_uni_buf, 0, bytemuck::bytes_of(&line));

        // Model lighting: warm point light from the black hole at the origin,
        // weak cool fill from the camera/top, a little ambient.
        let light_rgb = [
            pal.disk_mid[0] * 5.2 + pal.disk_hot[0] * 2.0,
            pal.disk_mid[1] * 5.2 + pal.disk_hot[1] * 2.0,
            pal.disk_mid[2] * 5.2 + pal.disk_hot[2] * 2.0,
        ];
        let fill_rgb = [
            0.12 + pal.disk_cool[0] * 0.12 + pal.ring[0] * 0.04,
            0.16 + pal.disk_cool[1] * 0.12 + pal.ring[1] * 0.04,
            0.28 + pal.disk_cool[2] * 0.12 + pal.ring[2] * 0.04,
        ];
        let mesh = MeshParams {
            view_proj: cam.view_proj,
            cam_pos_time: [
                cam.cam_pos[0],
                cam.cam_pos[1],
                cam.cam_pos[2],
                snapshot.time,
            ],
            light_col: [light_rgb[0], light_rgb[1], light_rgb[2], 0.085],
            fill_col: [fill_rgb[0], fill_rgb[1], fill_rgb[2], 0.0],
            glow: [glow, snapshot.lock_glow.clamp(0.0, 1.0), 0.0, 0.0],
        };
        queue.write_buffer(&self.mesh_uni_buf, 0, bytemuck::bytes_of(&mesh));

        // Bloom prefilter parameters: source texel size + soft bright threshold.
        let bloom = BloomParams {
            data: [1.0 / rw as f32, 1.0 / rh as f32, 0.58, 0.55],
        };
        queue.write_buffer(&self.bloom_uni_buf, 0, bytemuck::bytes_of(&bloom));

        // Composite parameters (palette-aware vignette tint).
        let bg = pal.bg_tint;
        let mx = bg[0].max(bg[1]).max(bg[2]).max(1e-5);
        let tint = [
            (0.74 + 0.26 * bg[0] / mx).clamp(0.6, 1.0),
            (0.74 + 0.26 * bg[1] / mx).clamp(0.6, 1.0),
            (0.80 + 0.20 * bg[2] / mx).clamp(0.6, 1.0),
        ];
        let comp = CompositeParams {
            time_exposure_bloom_vignette: [snapshot.time, 1.10, 0.60 * (1.0 + 0.25 * glow), 0.26],
            grain_gamma_lock_glow: [
                0.014,
                if self.ldr_is_srgb { 0.0 } else { 1.0 },
                snapshot.lock_glow.clamp(0.0, 1.0),
                glow,
            ],
            vignette_tint: [tint[0], tint[1], tint[2], 1.0],
            inv_ldr_res: [1.0 / sw as f32, 1.0 / sh as f32, sw as f32, sh as f32],
        };
        queue.write_buffer(&self.composite_uni_buf, 0, bytemuck::bytes_of(&comp));

        // ---- Encode passes ----
        let t = self
            .targets
            .as_ref()
            .expect("render targets were just created");

        // 1) Scene pass: HDR colour + depth.
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("quazar.scene_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.scene_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            // Black hole (full-screen triangle; no depth write).
            pass.set_pipeline(&self.bh_pipeline);
            pass.set_bind_group(0, &self.bh_bg, &[]);
            pass.draw(0..3, 0..1);

            // Lit GLB meshes (write depth so planets occlude stars/lines behind them).
            if mesh_total > 0 {
                pass.set_pipeline(&self.mesh_pipeline);
                pass.set_bind_group(0, &self.mesh_bg, &[]);
                let mut elem_offset = 0usize;
                for (kind_index, batch) in self.mesh_batches.iter().enumerate() {
                    if batch.is_empty() {
                        continue;
                    }
                    let model = self.models.get_index(kind_index);
                    let byte_offset = (elem_offset * std::mem::size_of::<MeshGpuInstance>()) as u64;
                    pass.set_vertex_buffer(0, model.vertices.slice(..));
                    pass.set_vertex_buffer(1, self.mesh_inst_buf.slice(byte_offset..));
                    pass.set_index_buffer(model.indices.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..model.index_count, 0, 0..batch.len() as u32);
                    elem_offset += batch.len();
                }
            }

            // Additive star billboards.
            if star_count > 0 {
                pass.set_pipeline(&self.star_pipeline);
                pass.set_bind_group(0, &self.star_bg, &[]);
                pass.set_vertex_buffer(0, self.quad_buf.slice(..));
                pass.set_vertex_buffer(1, self.star_inst_buf.slice(..));
                pass.draw(0..6, 0..star_count);
            }

            // Additive lines.
            if line_verts > 0 {
                pass.set_pipeline(&self.line_pipeline);
                pass.set_bind_group(0, &self.line_bg, &[]);
                pass.set_vertex_buffer(0, self.line_vert_buf.slice(..));
                pass.draw(0..line_verts, 0..1);
            }
        }

        // 2) Bloom: bright pass (scene → mip 0) + three 2× downsamples.
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("quazar.bloom_bright"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.bloom_views[0],
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.bright_pipeline);
            pass.set_bind_group(0, &t.bright_bg, &[]);
            pass.draw(0..3, 0..1);
        }
        for i in 0..(BLOOM_LEVELS - 1) {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("quazar.bloom_down"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.bloom_views[i + 1],
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.down_pipeline);
            pass.set_bind_group(0, &t.down_bgs[i], &[]);
            pass.draw(0..3, 0..1);
        }

        // 3) Composite → LDR texture at native resolution.
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("quazar.composite_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.ldr_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.composite_pipeline);
            pass.set_bind_group(0, &t.composite_bg, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    /// Draw the final LDR texture into egui's render pass (viewport = callback rect).
    fn paint(&self, pass: &mut wgpu::RenderPass<'static>) {
        let Some(t) = self.targets.as_ref() else {
            return;
        };
        pass.set_pipeline(&self.paint_pipeline);
        pass.set_bind_group(0, &t.paint_bg, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// Offscreen HDR render target size for a native `screen` size (physical px)
/// and dynamic resolution `scale` (clamped to `0.67..=1.0`). Never smaller
/// than 2×2 and never larger than the native screen.
pub fn scaled_render_size(screen: [u32; 2], scale: f32) -> [u32; 2] {
    let scale = scale.clamp(MIN_RENDER_SCALE, MAX_RENDER_SCALE);
    let axis = |s: u32| -> u32 {
        let target = ((s.max(1) as f32) * scale).round() as u32;
        target.clamp(2, s.max(2))
    };
    [axis(screen[0]), axis(screen[1])]
}

/// Grow an instance/vertex buffer if `needed` elements exceed `cap_elems`.
#[allow(clippy::too_many_arguments)]
fn ensure_buffer(
    device: &wgpu::Device,
    buf: &mut wgpu::Buffer,
    cap_elems: &mut u32,
    needed: u32,
    label: &str,
    usage: wgpu::BufferUsages,
    stride: u64,
    initial: u32,
) {
    if needed == 0 || needed <= *cap_elems {
        return;
    }
    let new_cap = needed.max(initial).next_power_of_two();
    *buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: new_cap as u64 * stride,
        usage,
        mapped_at_creation: false,
    });
    *cap_elems = new_cap;
}
