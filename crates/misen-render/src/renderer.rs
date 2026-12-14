use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use misen_core::{CameraState, LightPreset, LightSpec, MisenError, StageKind, StageSpec};
use misen_rig::{Bone, EvaluatedActor, SceneMesh, SkinnedVertex, MAX_SCENE_BONES};
use wgpu::util::DeviceExt;

const SHADOW_SIZE: u32 = 2048;
const MSAA_SAMPLES: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    view_proj: [[f32; 4]; 4],
    prev_view_proj: [[f32; 4]; 4],
    view: [[f32; 4]; 4],
    light_view_proj: [[f32; 4]; 4],
    cam_pos: [f32; 4],
    light_dir: [f32; 4],
    light_target: [f32; 4],
    stage_params: [f32; 4],
    mood_params: [f32; 4],
    extra_params: [f32; 4],
    contacts: [[f32; 4]; 18],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PostUniforms {
    params: [f32; 4],
    grade: [f32; 4],
    cinema: [f32; 4],
}

pub struct RenderedTargets {
    pub clay: Vec<u8>,
    pub depth: Vec<u8>,
    pub normal: Vec<u8>,
}

struct StagingSlot {
    clay: wgpu::Buffer,
    depth: wgpu::Buffer,
    normal: wgpu::Buffer,
}

#[derive(Default)]
struct SlotMapState {
    sub: Option<wgpu::SubmissionIndex>,
    clay_rx: Option<std::sync::mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>>,
    depth_rx: Option<std::sync::mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>>,
    normal_rx: Option<std::sync::mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>>,
}

pub struct HeadlessRenderer {
    pub adapter_name: String,
    pub backend_name: String,
    pub width: u32,
    pub height: u32,
    padded_bytes_per_row: u32,

    device: wgpu::Device,
    queue: wgpu::Queue,
    vertex_buf: wgpu::Buffer,
    index_buf: wgpu::Buffer,
    index_count: u32,
    cloth_vertex_buf: Option<wgpu::Buffer>,
    cloth_prev_pos_buf: Option<wgpu::Buffer>,
    cloth_index_buf: Option<wgpu::Buffer>,
    cloth_index_count: u32,
    uniform_buf: wgpu::Buffer,
    post_uniform_buf: wgpu::Buffer,
    bones_buf: wgpu::Buffer,
    prev_bones_buf: wgpu::Buffer,
    shadow_bind_group: wgpu::BindGroup,
    main_bind_group: wgpu::BindGroup,
    resolve_bind_group: wgpu::BindGroup,
    post_bind_group: wgpu::BindGroup,
    post_bind_group_blurred: wgpu::BindGroup,

    shadow_pipeline: wgpu::RenderPipeline,
    cloth_shadow_pipeline: wgpu::RenderPipeline,
    backdrop_pipeline: wgpu::RenderPipeline,
    main_pipeline: wgpu::RenderPipeline,
    cloth_main_pipeline: wgpu::RenderPipeline,
    resolve_pipeline: wgpu::RenderPipeline,
    motion_blur_pipeline: wgpu::RenderPipeline,
    post_pipeline: wgpu::RenderPipeline,

    shadow_view: wgpu::TextureView,
    depth_msaa_view: wgpu::TextureView,

    clay_msaa_view: wgpu::TextureView,
    clay_hdr_view: wgpu::TextureView,
    post_mid_view: wgpu::TextureView,
    depth_msaa_color_view: wgpu::TextureView,
    depth_pass_tex: wgpu::Texture,
    depth_pass_view: wgpu::TextureView,
    normal_msaa_view: wgpu::TextureView,
    normal_tex: wgpu::Texture,
    normal_view: wgpu::TextureView,
    vel_msaa_view: wgpu::TextureView,
    vel_view: wgpu::TextureView,

    clay_out_tex: wgpu::Texture,
    clay_out_view: wgpu::TextureView,

    /// Ping-pong A/B staging slots to overlap GPU rendering with CPU readback + FFmpeg encoding
    slots: [StagingSlot; 2],
    slot_states: [std::cell::RefCell<SlotMapState>; 2],
}

fn light_dir_from_spec(light: &LightSpec) -> Vec3 {
    let yaw = light.yaw_deg.to_radians();
    let pitch = light.pitch_deg.to_radians();
    Vec3::new(
        pitch.cos() * yaw.sin(),
        pitch.sin(),
        pitch.cos() * yaw.cos(),
    )
    .normalize()
}

fn mood_strengths(preset: LightPreset) -> (f32, f32, f32, f32, f32) {
    // (rim_strength, key_strength, studio_mode, vignette_strength, exposure)
    match preset {
        LightPreset::Studio => (0.34, 1.06, 1.0, 0.14, 0.96),
        LightPreset::Rembrandt => (0.56, 1.32, 2.0, 0.24, 0.98),
        LightPreset::RimNoir => (0.92, 1.18, 3.0, 0.34, 0.95),
        LightPreset::Overhead => (0.30, 1.24, 4.0, 0.22, 0.96),
    }
}

impl HeadlessRenderer {
    pub fn new(
        mesh: &SceneMesh,
        width: u32,
        height: u32,
        _stage: &StageSpec,
    ) -> Result<Self, MisenError> {
        if width == 0 || height == 0 {
            return Err(MisenError::Render(format!(
                "invalid render resolution {width}x{height} (width and height must be > 0)"
            )));
        }
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });

        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))
        .or_else(|| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: None,
                force_fallback_adapter: true,
            }))
        })
        .ok_or_else(|| MisenError::Render("no suitable GPU adapter found for wgpu".into()))?;

        let info = adapter.get_info();
        let adapter_name = info.name.clone();
        let backend_name = format!("{:?}", info.backend);

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("misen-device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::Performance,
            },
            None,
        ))
        .map_err(|e| MisenError::Render(format!("request_device failed: {e}")))?;

        let max_dim = device.limits().max_texture_dimension_2d;
        if width > max_dim || height > max_dim {
            return Err(MisenError::Render(format!(
                "render resolution {width}x{height} exceeds GPU max_texture_dimension_2d ({max_dim})"
            )));
        }

        let vertex_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("scene-vb"),
            contents: bytemuck::cast_slice(&mesh.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("scene-ib"),
            contents: bytemuck::cast_slice(&mesh.indices),
            usage: wgpu::BufferUsages::INDEX,
        });

        let uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("uniforms"),
            contents: bytemuck::bytes_of(&Uniforms::zeroed()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let post_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("post-uniforms"),
            contents: bytemuck::bytes_of(&PostUniforms::zeroed()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let init_bones = vec![Mat4::IDENTITY.to_cols_array_2d(); MAX_SCENE_BONES];
        let bones_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("bone-palette"),
            contents: bytemuck::cast_slice(&init_bones),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let prev_bones_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("prev-bone-palette"),
            contents: bytemuck::cast_slice(&init_bones),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });

        let shadow_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow-map"),
            size: wgpu::Extent3d {
                width: SHADOW_SIZE,
                height: SHADOW_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_view = shadow_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });

        let lin_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("post-lin-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let depth_msaa_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("main-depth-msaa"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: MSAA_SAMPLES,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let depth_msaa_view = depth_msaa_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let make_tex =
            |label: &str, format: wgpu::TextureFormat, samples: u32, usage: wgpu::TextureUsages| {
                let tex = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                });
                let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
                (tex, view)
            };

        let (_, clay_msaa_view) = make_tex(
            "mrt-clay-msaa",
            wgpu::TextureFormat::Rgba16Float,
            MSAA_SAMPLES,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let (_clay_hdr_tex, clay_hdr_view) = make_tex(
            "mrt-clay-hdr",
            wgpu::TextureFormat::Rgba16Float,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let (_, post_mid_view) = make_tex(
            "post-motion-blur-mid",
            wgpu::TextureFormat::Rgba16Float,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let (_, depth_msaa_color_view) = make_tex(
            "mrt-depth-msaa",
            wgpu::TextureFormat::Rgba8Unorm,
            MSAA_SAMPLES,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let (depth_pass_tex, depth_pass_view) = make_tex(
            "mrt-depth",
            wgpu::TextureFormat::Rgba8Unorm,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        let (_, normal_msaa_view) = make_tex(
            "mrt-normal-msaa",
            wgpu::TextureFormat::Rgba8Unorm,
            MSAA_SAMPLES,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let (normal_tex, normal_view) = make_tex(
            "mrt-normal",
            wgpu::TextureFormat::Rgba8Unorm,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
        );
        let (_, vel_msaa_view) = make_tex(
            "mrt-vel-msaa",
            wgpu::TextureFormat::Rg16Float,
            MSAA_SAMPLES,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let (_, vel_view) = make_tex(
            "mrt-vel",
            wgpu::TextureFormat::Rg16Float,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let (clay_out_tex, clay_out_view) = make_tex(
            "post-clay-out",
            wgpu::TextureFormat::Rgba8Unorm,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );

        let unpadded = width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bytes_per_row = unpadded.div_ceil(align) * align;
        let staging_size = (padded_bytes_per_row * height) as u64;

        let make_slot = |idx: usize| StagingSlot {
            clay: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(&format!("staging-clay-{idx}")),
                size: staging_size,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }),
            depth: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(&format!("staging-depth-{idx}")),
                size: staging_size,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }),
            normal: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(&format!("staging-normal-{idx}")),
                size: staging_size,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }),
        };
        let slots = [make_slot(0), make_slot(1)];

        let shadow_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let shadow_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow-bg"),
            layout: &shadow_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: bones_buf.as_entire_binding(),
                },
            ],
        });

        let main_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("main-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let main_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("main-bg"),
            layout: &main_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: bones_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&shadow_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: prev_bones_buf.as_entire_binding(),
                },
            ],
        });

        let resolve_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("resolve-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: true,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: true,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: true,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: true,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: true,
                    },
                    count: None,
                },
            ],
        });
        let resolve_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("resolve-bg"),
            layout: &resolve_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&depth_msaa_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&clay_msaa_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&depth_msaa_color_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&normal_msaa_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&vel_msaa_view),
                },
            ],
        });

        let post_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let post_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("post-bg"),
            layout: &post_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: post_uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&clay_hdr_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&normal_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&lin_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&vel_view),
                },
            ],
        });
        let post_bind_group_blurred = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("post-bg-blurred"),
            layout: &post_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: post_uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&post_mid_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&normal_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&lin_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&vel_view),
                },
            ],
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mrt-clay-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/mrt_clay.wgsl").into()),
        });
        let resolve_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("msaa-resolve-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/msaa_resolve.wgsl").into()),
        });
        let post_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("studio-post-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/studio_post.wgsl").into()),
        });

        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<SkinnedVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 12,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 24,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 36,
                    shader_location: 3,
                    format: wgpu::VertexFormat::Uint32x4,
                },
                wgpu::VertexAttribute {
                    offset: 52,
                    shader_location: 4,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    offset: 68,
                    shader_location: 5,
                    format: wgpu::VertexFormat::Uint32,
                },
            ],
        };

        let cloth_prev_pos_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<[f32; 3]>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[wgpu::VertexAttribute {
                offset: 0,
                shader_location: 6,
                format: wgpu::VertexFormat::Float32x3,
            }],
        };

        let shadow_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shadow-pl"),
            bind_group_layouts: &[&shadow_bgl],
            push_constant_ranges: &[],
        });
        let main_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("main-pl"),
            bind_group_layouts: &[&main_bgl],
            push_constant_ranges: &[],
        });
        let resolve_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("resolve-pl"),
            bind_group_layouts: &[&resolve_bgl],
            push_constant_ranges: &[],
        });
        let post_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post-pl"),
            bind_group_layouts: &[&post_bgl],
            push_constant_ranges: &[],
        });

        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow-pipe"),
            layout: Some(&shadow_pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_shadow"),
                buffers: std::slice::from_ref(&vertex_layout),
                compilation_options: Default::default(),
            },
            fragment: None,
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: Some(wgpu::Face::Front),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 1.5,
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let cloth_shadow_pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("cloth-shadow-pipe"),
                layout: Some(&shadow_pl),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_shadow"),
                    buffers: std::slice::from_ref(&vertex_layout),
                    compilation_options: Default::default(),
                },
                fragment: None,
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: true,
                    depth_compare: wgpu::CompareFunction::Less,
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState {
                        constant: 3,
                        slope_scale: 2.0,
                        clamp: 0.0,
                    },
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            });

        let mrt_targets = [
            Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba16Float,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            }),
            Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            }),
            Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            }),
            Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rg16Float,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            }),
        ];

        let backdrop_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("backdrop-pipe"),
            layout: Some(&main_pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_backdrop"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_backdrop"),
                targets: &mrt_targets,
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::Always,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: MSAA_SAMPLES,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });

        let main_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("main-mrt-pipe"),
            layout: Some(&main_pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: std::slice::from_ref(&vertex_layout),
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &mrt_targets,
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: MSAA_SAMPLES,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });

        let cloth_main_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("cloth-mrt-pipe"),
            layout: Some(&main_pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_cloth_main"),
                buffers: &[vertex_layout, cloth_prev_pos_layout],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &mrt_targets,
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: MSAA_SAMPLES,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });

        let resolve_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("msaa-resolve-pipe"),
            layout: Some(&resolve_pl),
            vertex: wgpu::VertexState {
                module: &resolve_shader,
                entry_point: Some("vs_resolve"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &resolve_shader,
                entry_point: Some("fs_resolve"),
                targets: &mrt_targets,
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let motion_blur_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("motion-blur-pipe"),
            layout: Some(&post_pl),
            vertex: wgpu::VertexState {
                module: &post_shader,
                entry_point: Some("vs_post"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &post_shader,
                entry_point: Some("fs_motion_blur"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let post_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("studio-post-pipe"),
            layout: Some(&post_pl),
            vertex: wgpu::VertexState {
                module: &post_shader,
                entry_point: Some("vs_post"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &post_shader,
                entry_point: Some("fs_post"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        Ok(Self {
            adapter_name,
            backend_name,
            width,
            height,
            padded_bytes_per_row,
            device,
            queue,
            vertex_buf,
            index_buf,
            index_count: mesh.indices.len() as u32,
            cloth_vertex_buf: None,
            cloth_prev_pos_buf: None,
            cloth_index_buf: None,
            cloth_index_count: 0,
            uniform_buf,
            post_uniform_buf,
            bones_buf,
            prev_bones_buf,
            shadow_bind_group,
            main_bind_group,
            resolve_bind_group,
            post_bind_group,
            post_bind_group_blurred,
            shadow_pipeline,
            cloth_shadow_pipeline,
            backdrop_pipeline,
            main_pipeline,
            cloth_main_pipeline,
            resolve_pipeline,
            motion_blur_pipeline,
            post_pipeline,
            shadow_view,
            depth_msaa_view,
            clay_msaa_view,
            clay_hdr_view,
            post_mid_view,
            depth_msaa_color_view,
            depth_pass_tex,
            depth_pass_view,
            normal_msaa_view,
            normal_tex,
            normal_view,
            vel_msaa_view,
            vel_view,
            clay_out_tex,
            clay_out_view,
            slots,
            slot_states: [
                std::cell::RefCell::new(SlotMapState::default()),
                std::cell::RefCell::new(SlotMapState::default()),
            ],
        })
    }

    /// Allocate dynamic GPU vertex, previous-position, & static index buffers for NeDO cloth rendering.
    pub fn init_cloth_buffers(&mut self, num_vertices: usize, indices: &[u32]) {
        if num_vertices == 0 || indices.is_empty() {
            self.cloth_vertex_buf = None;
            self.cloth_prev_pos_buf = None;
            self.cloth_index_buf = None;
            self.cloth_index_count = 0;
            return;
        }
        let vb_size = (num_vertices * std::mem::size_of::<SkinnedVertex>()) as u64;
        let vb = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cloth-vb"),
            size: vb_size,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let prev_vb_size = (num_vertices * std::mem::size_of::<[f32; 3]>()) as u64;
        let prev_vb = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cloth-prev-pos-vb"),
            size: prev_vb_size,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let ib = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("cloth-ib"),
                contents: bytemuck::cast_slice(indices),
                usage: wgpu::BufferUsages::INDEX,
            });
        self.cloth_vertex_buf = Some(vb);
        self.cloth_prev_pos_buf = Some(prev_vb);
        self.cloth_index_buf = Some(ib);
        self.cloth_index_count = indices.len() as u32;
    }

    /// Upload current frame's simulated NeDO cloth vertices to GPU (zero cloth velocity; e.g. frame 0 or hard cuts).
    pub fn upload_cloth_vertices(&self, verts: &[SkinnedVertex]) {
        if verts.is_empty() {
            return;
        }
        if let Some(ref vb) = self.cloth_vertex_buf {
            self.queue.write_buffer(vb, 0, bytemuck::cast_slice(verts));
        }
        if let Some(ref prev_vb) = self.cloth_prev_pos_buf {
            let cur_pos: Vec<[f32; 3]> = verts.iter().map(|v| v.pos).collect();
            self.queue
                .write_buffer(prev_vb, 0, bytemuck::cast_slice(&cur_pos));
        }
    }

    /// Upload current frame's simulated NeDO cloth vertices along with previous-frame world positions
    /// for true per-vertex cloth motion blur.
    pub fn upload_cloth_vertices_with_prev(
        &self,
        verts: &[SkinnedVertex],
        prev_positions: &[[f32; 3]],
    ) {
        if verts.is_empty() {
            return;
        }
        if let Some(ref vb) = self.cloth_vertex_buf {
            self.queue.write_buffer(vb, 0, bytemuck::cast_slice(verts));
        }
        if let Some(ref prev_vb) = self.cloth_prev_pos_buf {
            if prev_positions.len() == verts.len() {
                self.queue
                    .write_buffer(prev_vb, 0, bytemuck::cast_slice(prev_positions));
            } else {
                let cur_pos: Vec<[f32; 3]> = verts.iter().map(|v| v.pos).collect();
                self.queue
                    .write_buffer(prev_vb, 0, bytemuck::cast_slice(&cur_pos));
            }
        }
    }

    /// Submit GPU shadow + 4x MSAA MRT + SSAO/DoF/Velocity-Motion-Blur post-process (no motion blur).
    #[allow(clippy::too_many_arguments)]
    pub fn submit_frame(
        &self,
        slot_idx: usize,
        cam: &CameraState,
        bones: &[Mat4; MAX_SCENE_BONES],
        actors: &[EvaluatedActor],
        stage: &StageSpec,
        fade_factor: f32,
        need_depth: bool,
        need_normal: bool,
    ) {
        self.submit_frame_with_motion(
            slot_idx,
            cam,
            cam,
            bones,
            bones,
            actors,
            stage,
            fade_factor,
            0.0,
            need_depth,
            need_normal,
        );
    }

    /// Submit GPU shadow + 4x MSAA MRT (with per-pixel velocity buffer) + Linear-HDR Motion Blur / DoF / SSAO.
    #[allow(clippy::too_many_arguments)]
    pub fn submit_frame_with_motion(
        &self,
        slot_idx: usize,
        cam: &CameraState,
        prev_cam: &CameraState,
        bones: &[Mat4; MAX_SCENE_BONES],
        prev_bones: &[Mat4; MAX_SCENE_BONES],
        actors: &[EvaluatedActor],
        stage: &StageSpec,
        fade_factor: f32,
        motion_blur_shutter: f32,
        need_depth: bool,
        need_normal: bool,
    ) {
        let aspect = self.width as f32 / self.height as f32;
        let view = cam.view_matrix();
        let proj = cam.proj_matrix(aspect);
        let view_proj = proj * view;
        let prev_view_proj = prev_cam.proj_matrix(aspect) * prev_cam.view_matrix();

        let has_arch = !stage.boxes.is_empty() || !stage.props.is_empty();
        let light_dir = light_dir_from_spec(&stage.light);
        let light_target = Vec3::new(cam.target.x, 0.9, cam.target.z);

        // Dynamic shadow frustum: expands cleanly when multiple actors or architectural corridors span > 4m
        let mut max_span = 4.2_f32;
        for act in actors {
            let p = act.joint_pos[Bone::Pelvis as usize];
            let d = (p.x - light_target.x)
                .abs()
                .max((p.z - light_target.z).abs())
                + 1.8;
            max_span = max_span.max(d);
        }
        if has_arch {
            max_span = max_span.max(6.8);
        }
        let shadow_half = max_span.clamp(4.2, 9.5);
        let light_pos = light_target + light_dir * (shadow_half * 1.9 + 2.0);
        let light_up = if light_dir.y.abs() > 0.98 {
            Vec3::Z
        } else {
            Vec3::Y
        };
        let light_view = Mat4::look_at_rh(light_pos, light_target, light_up);
        let light_proj = Mat4::orthographic_rh(
            -shadow_half,
            shadow_half,
            -shadow_half,
            shadow_half,
            0.5,
            shadow_half * 4.5 + 8.0,
        );
        let light_view_proj = light_proj * light_view;

        let (rim_str, key_str, preset_mode, vig_str, exposure) = mood_strengths(stage.light.preset);
        let studio_mode = if stage.kind == StageKind::Void {
            0.0
        } else {
            preset_mode
        };

        // Pack up to 18 ground-contact shadow spheres (LFoot, RFoot, Pelvis for up to 6 actors!)
        let mut contacts = [[0.0_f32; 4]; 18];
        let mut num_contacts = 0usize;
        for act in actors.iter().take(6) {
            for (bone, radius) in [
                (Bone::LFoot, 0.14_f32),
                (Bone::RFoot, 0.14_f32),
                (Bone::Pelvis, 0.34_f32),
            ] {
                if num_contacts < 18 {
                    let p = act.joint_pos[bone as usize];
                    let ground_y = if matches!(bone, Bone::LFoot | Bone::RFoot) {
                        (p.y - 0.10).max(0.0)
                    } else {
                        (p.y * 0.55).max(0.15)
                    };
                    contacts[num_contacts] = [p.x, ground_y, p.z, radius];
                    num_contacts += 1;
                }
            }
        }

        // Adaptive ControlNet depth framing centered on subject distance
        let cam_dist = (cam.target - cam.eye).length().max(0.8);
        let depth_near = (cam_dist - 2.4).max(0.35);
        let depth_span = (cam_dist * 1.9).clamp(4.5, 14.0);

        // Gentle telephoto optical DoF when architectural depth is present & lens >= 52mm
        let tan_half_fov = (cam.fov_y_rad * 0.5).tan().max(0.05);
        let equiv_lens_mm = 12.0 / tan_half_fov;
        let dof_strength = if has_arch && equiv_lens_mm >= 50.0 {
            ((equiv_lens_mm - 50.0) / 55.0).clamp(0.0, 1.0) * 0.85
        } else {
            0.0
        };

        let u = Uniforms {
            view_proj: view_proj.to_cols_array_2d(),
            prev_view_proj: prev_view_proj.to_cols_array_2d(),
            view: view.to_cols_array_2d(),
            light_view_proj: light_view_proj.to_cols_array_2d(),
            cam_pos: [
                cam.eye.x,
                cam.eye.y,
                cam.eye.z,
                if has_arch { 1.0 } else { 0.0 },
            ],
            light_dir: [light_dir.x, light_dir.y, light_dir.z, 0.0],
            light_target: [light_target.x, light_target.y, light_target.z, 0.0],
            stage_params: [stage.grey, stage.shadow, stage.light.fill, stage.light.soft],
            mood_params: [rim_str, key_str, fade_factor, studio_mode],
            extra_params: [depth_near, depth_span, num_contacts as f32, aspect],
            contacts,
        };
        let post_u = PostUniforms {
            params: [
                1.0 / self.width as f32,
                1.0 / self.height as f32,
                fade_factor,
                studio_mode,
            ],
            grade: [0.82, vig_str, exposure, tan_half_fov],
            cinema: [
                motion_blur_shutter.clamp(0.0, 1.0),
                cam_dist,
                dof_strength,
                0.0,
            ],
        };
        let bone_arr: [[[f32; 4]; 4]; MAX_SCENE_BONES] =
            std::array::from_fn(|i| bones[i].to_cols_array_2d());
        let prev_bone_arr: [[[f32; 4]; 4]; MAX_SCENE_BONES] =
            std::array::from_fn(|i| prev_bones[i].to_cols_array_2d());

        self.queue
            .write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&u));
        self.queue
            .write_buffer(&self.post_uniform_buf, 0, bytemuck::bytes_of(&post_u));
        self.queue
            .write_buffer(&self.bones_buf, 0, bytemuck::cast_slice(&bone_arr));
        self.queue.write_buffer(
            &self.prev_bones_buf,
            0,
            bytemuck::cast_slice(&prev_bone_arr),
        );

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame-encoder"),
            });

        // Pass 1: 2048x2048 Softbox Shadow Map
        {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow-pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            rp.set_pipeline(&self.shadow_pipeline);
            rp.set_bind_group(0, &self.shadow_bind_group, &[]);
            rp.set_vertex_buffer(0, self.vertex_buf.slice(..));
            rp.set_index_buffer(self.index_buf.slice(..), wgpu::IndexFormat::Uint32);
            rp.draw_indexed(0..self.index_count, 0, 0..1);

            if let (Some(cvb), Some(cib)) = (&self.cloth_vertex_buf, &self.cloth_index_buf) {
                if self.cloth_index_count > 0 {
                    rp.set_pipeline(&self.cloth_shadow_pipeline);
                    rp.set_vertex_buffer(0, cvb.slice(..));
                    rp.set_index_buffer(cib.slice(..), wgpu::IndexFormat::Uint32);
                    rp.draw_indexed(0..self.cloth_index_count, 0, 0..1);
                }
            }
        }

        // Pass 2: 4x MSAA Studio Cyclorama Backdrop + Skinned MRT (stored for custom foreground-depth resolve)
        {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("main-mrt-pass"),
                color_attachments: &[
                    Some(wgpu::RenderPassColorAttachment {
                        view: &self.clay_msaa_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &self.depth_msaa_color_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &self.normal_msaa_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: 0.5,
                                g: 0.5,
                                b: 1.0,
                                a: 1.0,
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &self.vel_msaa_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                ],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_msaa_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            // 2a. Fullscreen studio cove backdrop
            rp.set_pipeline(&self.backdrop_pipeline);
            rp.set_bind_group(0, &self.main_bind_group, &[]);
            rp.draw(0..3, 0..1);

            // 2b. Skinned clay mannequins, props, and studio floor
            rp.set_pipeline(&self.main_pipeline);
            rp.set_bind_group(0, &self.main_bind_group, &[]);
            rp.set_vertex_buffer(0, self.vertex_buf.slice(..));
            rp.set_index_buffer(self.index_buf.slice(..), wgpu::IndexFormat::Uint32);
            rp.draw_indexed(0..self.index_count, 0, 0..1);

            // 2c. Double-sided NeDO dynamic cloth garments (with per-vertex prev_pos for cloth motion blur)
            if let (Some(cvb), Some(cpvb), Some(cib)) = (
                &self.cloth_vertex_buf,
                &self.cloth_prev_pos_buf,
                &self.cloth_index_buf,
            ) {
                if self.cloth_index_count > 0 {
                    rp.set_pipeline(&self.cloth_main_pipeline);
                    rp.set_bind_group(0, &self.main_bind_group, &[]);
                    rp.set_vertex_buffer(0, cvb.slice(..));
                    rp.set_vertex_buffer(1, cpvb.slice(..));
                    rp.set_index_buffer(cib.slice(..), wgpu::IndexFormat::Uint32);
                    rp.draw_indexed(0..self.cloth_index_count, 0, 0..1);
                }
            }
        }

        // Pass 2.5: Custom 4x MSAA Resolve (averages clay.rgb, picks nearest foreground depth sample for depth/normal/velocity)
        {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("msaa-resolve-pass"),
                color_attachments: &[
                    Some(wgpu::RenderPassColorAttachment {
                        view: &self.clay_hdr_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &self.depth_pass_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &self.normal_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: 0.5,
                                g: 0.5,
                                b: 1.0,
                                a: 1.0,
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &self.vel_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                ],
                depth_stencil_attachment: None,
                ..Default::default()
            });
            rp.set_pipeline(&self.resolve_pipeline);
            rp.set_bind_group(0, &self.resolve_bind_group, &[]);
            rp.draw(0..3, 0..1);
        }

        // Pass 3a (Optional): Linear-HDR Velocity-Buffer Motion Blur -> post_mid_view
        // Decoupled from Pass 3b so optical DoF reads motion-blurred HDR instead of raw clay_hdr_view.
        let use_motion_blur = motion_blur_shutter > 0.001;
        if use_motion_blur {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("motion-blur-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.post_mid_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                ..Default::default()
            });
            rp.set_pipeline(&self.motion_blur_pipeline);
            rp.set_bind_group(0, &self.post_bind_group, &[]);
            rp.draw(0..3, 0..1);
        }

        // Pass 3b: Optical DoF + Screen-Space Cavity AO + Filmic Studio Tone Mapping + Anti-Banding Dither
        {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("studio-post-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.clay_out_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                ..Default::default()
            });
            rp.set_pipeline(&self.post_pipeline);
            let post_bg = if use_motion_blur {
                &self.post_bind_group_blurred
            } else {
                &self.post_bind_group
            };
            rp.set_bind_group(0, post_bg, &[]);
            rp.draw(0..3, 0..1);
        }

        let slot = &self.slots[slot_idx & 1];
        let copy_size = wgpu::Extent3d {
            width: self.width,
            height: self.height,
            depth_or_array_layers: 1,
        };
        let layout = wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(self.padded_bytes_per_row),
            rows_per_image: Some(self.height),
        };

        encoder.copy_texture_to_buffer(
            self.clay_out_tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &slot.clay,
                layout,
            },
            copy_size,
        );
        if need_depth {
            encoder.copy_texture_to_buffer(
                self.depth_pass_tex.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &slot.depth,
                    layout,
                },
                copy_size,
            );
        }
        if need_normal {
            encoder.copy_texture_to_buffer(
                self.normal_tex.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &slot.normal,
                    layout,
                },
                copy_size,
            );
        }

        let sub_idx = self.queue.submit(Some(encoder.finish()));

        // Kick off async map immediately so GPU completion overlaps with next submission!
        let (clay_tx, clay_rx) = std::sync::mpsc::channel();
        slot.clay
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |res| {
                let _ = clay_tx.send(res);
            });
        let depth_rx = if need_depth {
            let (tx, rx) = std::sync::mpsc::channel();
            slot.depth
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |res| {
                    let _ = tx.send(res);
                });
            Some(rx)
        } else {
            None
        };
        let normal_rx = if need_normal {
            let (tx, rx) = std::sync::mpsc::channel();
            slot.normal
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |res| {
                    let _ = tx.send(res);
                });
            Some(rx)
        } else {
            None
        };

        *self.slot_states[slot_idx & 1].borrow_mut() = SlotMapState {
            sub: Some(sub_idx),
            clay_rx: Some(clay_rx),
            depth_rx,
            normal_rx,
        };
    }

    fn await_map(
        &self,
        rx: Option<std::sync::mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>>,
        label: &str,
    ) {
        let Some(rx) = rx else {
            return;
        };
        loop {
            match rx.try_recv() {
                Ok(Ok(())) => return,
                Ok(Err(e)) => panic!("wgpu staging buffer map failed ({label}): {e}"),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    panic!("wgpu staging buffer map callback dropped ({label})")
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    self.device.poll(wgpu::Maintain::Wait);
                }
            }
        }
    }

    pub fn read_slot(
        &self,
        slot_idx: usize,
        need_depth: bool,
        need_normal: bool,
    ) -> RenderedTargets {
        let idx = slot_idx & 1;
        let state = std::mem::take(&mut *self.slot_states[idx].borrow_mut());
        if let Some(sub) = state.sub {
            self.device
                .poll(wgpu::Maintain::WaitForSubmissionIndex(sub));
        } else {
            self.device.poll(wgpu::Maintain::Wait);
        }
        self.await_map(state.clay_rx, "clay");
        if need_depth {
            self.await_map(state.depth_rx, "depth");
        }
        if need_normal {
            self.await_map(state.normal_rx, "normal");
        }

        let slot = &self.slots[idx];

        let clay = self.unpack_rgba(&slot.clay.slice(..).get_mapped_range());
        slot.clay.unmap();

        let depth = if need_depth {
            let d = self.unpack_rgba(&slot.depth.slice(..).get_mapped_range());
            slot.depth.unmap();
            d
        } else {
            Vec::new()
        };

        let normal = if need_normal {
            let n = self.unpack_rgba(&slot.normal.slice(..).get_mapped_range());
            slot.normal.unmap();
            n
        } else {
            Vec::new()
        };

        RenderedTargets {
            clay,
            depth,
            normal,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_single_sync(
        &self,
        cam: &CameraState,
        bones: &[Mat4; MAX_SCENE_BONES],
        actors: &[EvaluatedActor],
        stage: &StageSpec,
        fade_factor: f32,
        need_depth: bool,
        need_normal: bool,
    ) -> RenderedTargets {
        self.submit_frame(
            0,
            cam,
            bones,
            actors,
            stage,
            fade_factor,
            need_depth,
            need_normal,
        );
        self.read_slot(0, need_depth, need_normal)
    }

    fn unpack_rgba(&self, mapped: &[u8]) -> Vec<u8> {
        let row_bytes = (self.width * 4) as usize;
        let stride = self.padded_bytes_per_row as usize;
        if row_bytes == stride {
            return mapped[..row_bytes * self.height as usize].to_vec();
        }
        let mut out = vec![0u8; row_bytes * self.height as usize];
        for y in 0..self.height as usize {
            let src = y * stride;
            let dst = y * row_bytes;
            out[dst..dst + row_bytes].copy_from_slice(&mapped[src..src + row_bytes]);
        }
        out
    }
}
