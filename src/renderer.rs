use std::collections::BTreeMap;
use std::num::NonZeroU64;

use wgpu::util::DeviceExt;

use crate::Error;
use crate::scene::{
    FrameScene, MAX_DRAWS, MAX_POINT_LIGHTS, MeshData, RenderVertex, TEX_FLAT_NORMAL, TEX_WHITE,
};
use crate::ue3::material::BlendMode;

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;
// Globals: view_proj(64) + cam(16) + key_dir(16) + key_col(16) + flash(16) + fog_amb(16) + 8*pos_rad(128) + 8*col_int(128) = 400B
const GLOBALS_SIZE: usize = 400;
// ObjectUniform: model(64) + tint(16) + spec_color_power(16) + params(16) = 112B
const OBJECT_SIZE: usize = 112;

const VERTEX_ATTRS: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
    0 => Float32x3,
    1 => Float32x3,
    2 => Float32x2,
    3 => Float32x3,
];

const SHADER_WGSL: &str = r#"
struct Globals {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    key_light_dir: vec4<f32>,
    key_light_color: vec4<f32>,
    flash_tint: vec4<f32>,
    fog_amb: vec4<f32>,
    pt_pos_rad: array<vec4<f32>, 8>,
    pt_col_int: array<vec4<f32>, 8>,
}

struct ObjectUniform {
    model: mat4x4<f32>,
    tint: vec4<f32>,
    spec_color_power: vec4<f32>,
    params: vec4<f32>,
}

@group(0) @binding(0) var<uniform> globals: Globals;
@group(1) @binding(0) var<uniform> object: ObjectUniform;
@group(2) @binding(0) var diffuse_tex: texture_2d<f32>;
@group(2) @binding(1) var normal_tex: texture_2d<f32>;
@group(2) @binding(2) var mat_sampler: sampler;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec3<f32>,
}

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec3<f32>,
    @location(4) @interpolate(flat) det_sign: f32,
}

fn aces_filmic(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

@vertex
fn vs_main(v_in: VsIn) -> VsOut {
    let world = object.model * vec4<f32>(v_in.pos, 1.0);
    let c0 = object.model[0].xyz;
    let c1 = object.model[1].xyz;
    let c2 = object.model[2].xyz;
    let det = dot(c0, cross(c1, c2));
    let sign_det = select(1.0, -1.0, det < 0.0);
    let cof = mat3x3<f32>(cross(c1, c2), cross(c2, c0), cross(c0, c1)) * v_in.normal * sign_det;
    let linear_n = mat3x3<f32>(c0, c1, c2) * v_in.normal;
    let wn_raw = select(linear_n, cof, length(cof) > 1e-8);
    let wn_len = length(wn_raw);
    let wn = select(
        vec3<f32>(0.0, 1.0, 0.0),
        wn_raw / max(wn_len, 1e-5),
        wn_len > 1e-5,
    );

    var out: VsOut;
    out.clip_pos = globals.view_proj * world;
    out.world_pos = world.xyz;
    out.world_normal = wn;
    out.uv = v_in.uv;
    out.color = v_in.color;
    out.det_sign = sign_det;
    return out;
}

@fragment
fn fs_main(f_in: VsOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let texel = textureSample(diffuse_tex, mat_sampler, f_in.uv);
    let alpha_mask = object.params.y;
    if (alpha_mask > 0.5 && texel.a < 0.35) {
        discard;
    }

    let base_color = texel.rgb * f_in.color * object.tint.rgb;
    let inv_gamma = max(globals.camera_pos.w, 0.35);

    // Unlit materials (e.g. M_SkyDome_04 / SM_ShaneSky_01 sky domes & additive VFX): full-bright, zero fog!
    if (object.params.z > 0.5) {
        let emissive_u = max(object.params.x, 0.0);
        let lift = select(1.12, 1.0 + min(emissive_u, 3.0) * 0.65, emissive_u > 0.01);
        let lifted = base_color * lift;
        var sky = lifted / (vec3<f32>(1.0) + max(lifted - vec3<f32>(0.85), vec3<f32>(0.0)) * 0.45);
        let flash_amt = clamp(globals.flash_tint.a, 0.0, 1.0) * 0.30;
        sky = mix(sky, globals.flash_tint.rgb, flash_amt);
        let encoded = pow(clamp(sky, vec3<f32>(1e-6), vec3<f32>(1.0)), vec3<f32>(inv_gamma));
        let out_alpha = clamp(texel.a * object.tint.a, 0.0, 1.0);
        return vec4<f32>(encoded, out_alpha);
    }

    let n_len = length(f_in.world_normal);
    var n = select(
        vec3<f32>(0.0, 1.0, 0.0),
        f_in.world_normal / max(n_len, 1e-5),
        n_len > 1e-5,
    );
    let is_front = select(!front, front, f_in.det_sign >= 0.0);
    if (!is_front) {
        n = -n;
    }

    // Screen-space cotangent normal perturbation (crisp stone carving & armor bevel detail)
    let nmap = textureSample(normal_tex, mat_sampler, f_in.uv).xyz * 2.0 - vec3<f32>(1.0);
    let dp1 = dpdx(f_in.world_pos);
    let dp2 = dpdy(f_in.world_pos);
    let duv1 = dpdx(f_in.uv);
    let duv2 = dpdy(f_in.uv);
    let dp2perp = cross(dp2, n);
    let dp1perp = cross(n, dp1);
    let t_vec = dp2perp * duv1.x + dp1perp * duv2.x;
    let b_vec = dp2perp * duv1.y + dp1perp * duv2.y;
    let invmax = max(dot(t_vec, t_vec), dot(b_vec, b_vec));
    if (invmax > 1e-10) {
        let scale = inverseSqrt(invmax);
        let perturbed = normalize(
            t_vec * (scale * nmap.x * 1.15) + b_vec * (scale * nmap.y * 1.15) + n * max(nmap.z, 0.12)
        );
        if (all(perturbed == perturbed)) {
            n = perturbed;
        }
    }

    let to_cam = globals.camera_pos.xyz - f_in.world_pos;
    let dist = length(to_cam);
    let view_dir = select(
        vec3<f32>(0.0, 0.0, 1.0),
        to_cam / max(dist, 1e-5),
        dist > 1e-5,
    );

    let key_len = length(globals.key_light_dir.xyz);
    let key_dir = select(
        normalize(vec3<f32>(0.45, 0.8, 0.35)),
        globals.key_light_dir.xyz / max(key_len, 1e-5),
        key_len > 1e-5,
    );
    let ndl = dot(n, key_dir);
    var total_diff = globals.key_light_color.rgb * max(ndl, 0.0);

    let spec_power = clamp(object.spec_color_power.w, 4.0, 128.0);
    let spec_col = object.spec_color_power.rgb;
    let half_raw = key_dir + view_dir;
    let half_len = length(half_raw);
    let half_vec = select(vec3<f32>(0.0, 1.0, 0.0), half_raw / max(half_len, 1e-5), half_len > 1e-5);
    let spec_gate = select(0.0, 1.0, ndl > 0.0);
    var total_spec = pow(max(dot(n, half_vec), 1e-4), spec_power) * 0.55 * spec_gate * globals.key_light_color.rgb * spec_col;

    // Real UE3 StaticLightCollectionActor point lights (torches, braziers, citadel lanterns)
    for (var i: u32 = 0u; i < 8u; i = i + 1u) {
        let rad = globals.pt_pos_rad[i].w;
        if (rad > 0.1) {
            let to_l = globals.pt_pos_rad[i].xyz - f_in.world_pos;
            let d = length(to_l);
            if (d < rad && d > 1e-4) {
                let ldir = to_l / d;
                let u = clamp(1.0 - d / rad, 0.0, 1.0);
                let atten = u * u;
                let p_ndl = max(dot(n, ldir), 0.0);
                let lcol = globals.pt_col_int[i].rgb * atten;
                total_diff = total_diff + lcol * p_ndl;
                if (p_ndl > 0.0) {
                    let ph_raw = ldir + view_dir;
                    let ph_len = length(ph_raw);
                    let ph = select(vec3<f32>(0.0, 1.0, 0.0), ph_raw / max(ph_len, 1e-5), ph_len > 1e-5);
                    total_spec = total_spec + pow(max(dot(n, ph), 1e-4), spec_power) * 0.35 * lcol * spec_col;
                }
            }
        }
    }

    // Cool sky bounce fill + metallic Fresnel rim
    let fill_dir = normalize(vec3<f32>(-key_dir.x, 0.48, -key_dir.z));
    let fill_diff = vec3<f32>(0.16, 0.22, 0.34) * max(dot(n, fill_dir), 0.0);
    let fresnel = pow(1.0 - max(dot(n, view_dir), 0.0), 3.2);
    let rim = fresnel * (0.12 + 0.16 * max(spec_col.r, max(spec_col.g, spec_col.b))) * vec3<f32>(0.68, 0.80, 1.0);

    let amb_scale = max(globals.fog_amb.w, 0.5);
    let ambient = mix(
        vec3<f32>(0.075, 0.082, 0.105),
        vec3<f32>(0.20, 0.25, 0.33),
        n.y * 0.5 + 0.5,
    ) * amb_scale;

    let lit = base_color * (ambient + total_diff + fill_diff) + total_spec + rim;

    let emissive = max(object.params.x, 0.0);
    let e_mix = clamp(emissive, 0.0, 1.0);
    let glow = base_color * (1.0 + min(emissive, 3.0) * 0.65);
    let hdr = mix(lit, glow, e_mix);

    // Atmospheric distance haze tuned to outdoor daylight sky or indoor citadel stone
    let fog_color = globals.fog_amb.rgb;
    let fog_factor = clamp(1.0 - exp(-max(dist - 36.0, 0.0) * 0.011), 0.0, 0.58);
    var color = aces_filmic(mix(hdr * 1.12, fog_color, fog_factor * (1.0 - e_mix * 0.75)));

    let flash_amt = clamp(globals.flash_tint.a, 0.0, 1.0) * 0.35;
    color = mix(color, globals.flash_tint.rgb, flash_amt);

    let encoded = pow(clamp(color, vec3<f32>(1e-6), vec3<f32>(1.0)), vec3<f32>(inv_gamma));
    let out_alpha = clamp(texel.a * object.tint.a, 0.0, 1.0);
    return vec4<f32>(encoded, out_alpha);
}
"#;

struct GpuMesh {
    vertex_buffer: wgpu::Buffer,
    vertex_capacity_bytes: usize,
    index_buffer: wgpu::Buffer,
    index_count: u32,
}

struct GpuTexture {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
}

struct GpuContext {
    surface: wgpu::Surface<'static>,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    backend_name: &'static str,
}

pub struct Renderer {
    canvas: web_sys::HtmlCanvasElement,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    max_dim: u32,
    aspect: f32,
    depth_view: wgpu::TextureView,
    opaque_pipeline: wgpu::RenderPipeline,
    translucent_pipeline: wgpu::RenderPipeline,
    additive_pipeline: wgpu::RenderPipeline,
    globals_buffer: wgpu::Buffer,
    globals_bind_group: wgpu::BindGroup,
    object_buffer: wgpu::Buffer,
    object_bind_group: wgpu::BindGroup,
    object_stride: usize,
    object_staging: Vec<u8>,
    material_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    meshes: Vec<Option<GpuMesh>>,
    textures: Vec<Option<GpuTexture>>,
    mat_bind_groups: BTreeMap<(u32, u32), wgpu::BindGroup>,
    vertex_scratch: Vec<u8>,
    backend_name: &'static str,
}

impl Renderer {
    pub async fn new(
        canvas: web_sys::HtmlCanvasElement,
        vfx_meshes: &[MeshData],
    ) -> Result<Self, Error> {
        let GpuContext {
            surface,
            adapter,
            device,
            queue,
            backend_name,
        } = init_gpu(canvas.clone()).await?;

        let raw_w = canvas.width();
        let raw_h = canvas.height();
        let aspect = raw_w.max(1) as f32 / raw_h.max(1) as f32;
        let max_dim = device.limits().max_texture_dimension_2d.max(1);
        let width = raw_w.clamp(1, max_dim);
        let height = raw_h.clamp(1, max_dim);
        sync_canvas_dims(&canvas, width, height);

        let config = surface
            .get_default_config(&adapter, width, height)
            .ok_or_else(|| Error::new("surface unsupported by graphics adapter"))?;
        surface.configure(&device, &config);

        let depth_view = create_depth_view(&device, width, height);

        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals-layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: NonZeroU64::new(GLOBALS_SIZE as u64),
                },
                count: None,
            }],
        });

        let object_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("object-layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: NonZeroU64::new(OBJECT_SIZE as u64),
                },
                count: None,
            }],
        });

        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("material-layout"),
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
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("trilinear-aniso-sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: if backend_name == "WebGPU" { 4 } else { 1 },
            ..Default::default()
        });

        let globals_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals-ubo"),
            size: GLOBALS_SIZE as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let align = device.limits().min_uniform_buffer_offset_alignment.max(256) as usize;
        let object_stride = OBJECT_SIZE.div_ceil(align) * align;
        let object_buf_bytes = MAX_DRAWS * object_stride;

        let object_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("object-ubo"),
            size: object_buf_bytes as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let globals_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals-bg"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals_buffer.as_entire_binding(),
            }],
        });

        let object_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("object-bg"),
            layout: &object_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &object_buffer,
                    offset: 0,
                    size: NonZeroU64::new(OBJECT_SIZE as u64),
                }),
            }],
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ib-shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER_WGSL.into()),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ib-pipeline-layout"),
            bind_group_layouts: &[
                Some(&globals_layout),
                Some(&object_layout),
                Some(&material_layout),
            ],
            immediate_size: 0,
        });

        let opaque_pipeline = build_pipeline(
            &device,
            &pipeline_layout,
            &shader,
            config.format,
            "opaque-pipeline",
            true,
            wgpu::BlendState::REPLACE,
        );
        let translucent_pipeline = build_pipeline(
            &device,
            &pipeline_layout,
            &shader,
            config.format,
            "translucent-pipeline",
            false,
            wgpu::BlendState::ALPHA_BLENDING,
        );
        let additive_pipeline = build_pipeline(
            &device,
            &pipeline_layout,
            &shader,
            config.format,
            "additive-pipeline",
            false,
            wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::SrcAlpha,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent::OVER,
            },
        );

        let mut renderer = Self {
            canvas,
            surface,
            device,
            queue,
            config,
            max_dim,
            aspect,
            depth_view,
            opaque_pipeline,
            translucent_pipeline,
            additive_pipeline,
            globals_buffer,
            globals_bind_group,
            object_buffer,
            object_bind_group,
            object_stride,
            object_staging: vec![0u8; object_buf_bytes],
            material_layout,
            sampler,
            meshes: Vec::new(),
            textures: Vec::new(),
            mat_bind_groups: BTreeMap::new(),
            vertex_scratch: Vec::new(),
            backend_name,
        };

        let white_id = renderer.upload_texture(1, 1, &[255, 255, 255, 255], true);
        let norm_id = renderer.upload_texture(1, 1, &[128, 128, 255, 255], false);
        debug_assert_eq!(white_id, TEX_WHITE);
        debug_assert_eq!(norm_id, TEX_FLAT_NORMAL);

        for m in vfx_meshes {
            renderer.upload_static_mesh(&m.vertices, &m.indices);
        }

        Ok(renderer)
    }

    pub fn backend_name(&self) -> &'static str {
        self.backend_name
    }

    pub fn aspect(&self) -> f32 {
        self.aspect
    }

    pub fn upload_static_mesh(&mut self, vertices: &[RenderVertex], indices: &[u16]) -> u32 {
        let gpu = create_gpu_mesh(&self.device, &mut self.vertex_scratch, vertices, indices, false);
        self.insert_mesh(gpu)
    }

    pub fn upload_dynamic_mesh(&mut self, vertices: &[RenderVertex], indices: &[u16]) -> u32 {
        let gpu = create_gpu_mesh(&self.device, &mut self.vertex_scratch, vertices, indices, true);
        self.insert_mesh(gpu)
    }

    pub fn update_dynamic_mesh(&mut self, handle: u32, vertices: &[RenderVertex]) {
        let Some(Some(mesh)) = self.meshes.get_mut(handle as usize) else {
            return;
        };
        let need = vertices.len() * RenderVertex::BYTE_STRIDE;
        if need == 0 {
            return;
        }
        self.vertex_scratch.clear();
        self.vertex_scratch.reserve(need);
        for v in vertices {
            v.append_le_bytes(&mut self.vertex_scratch);
        }
        if need <= mesh.vertex_capacity_bytes {
            self.queue.write_buffer(&mesh.vertex_buffer, 0, &self.vertex_scratch);
        } else {
            mesh.vertex_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("dyn-vb-grown"),
                contents: &self.vertex_scratch,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            });
            mesh.vertex_capacity_bytes = need;
        }
    }

    pub fn free_mesh(&mut self, handle: u32) {
        if handle >= 4 {
            if let Some(slot) = self.meshes.get_mut(handle as usize) {
                *slot = None;
            }
        }
    }

    /// Uploads an RGBA8 texture and generates a complete box-filtered GPU mipmap chain for crisp filtering.
    pub fn upload_texture(&mut self, width: u32, height: u32, rgba8: &[u8], srgb: bool) -> u32 {
        let w = width.clamp(1, self.max_dim);
        let h = height.clamp(1, self.max_dim);
        let need = (w as usize) * (h as usize) * 4;
        let has_data = rgba8.len() >= need;
        let mip_count = if has_data && (w > 1 || h > 1) {
            (w.max(h).ilog2() + 1).min(12)
        } else {
            1
        };
        let format = if srgb {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ue3-tex"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: mip_count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            texture_binding_view_dimension: None,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        if has_data {
            let mut mw = w;
            let mut mh = h;
            let mut cur_data: Vec<u8> = rgba8[..need].to_vec();
            for level in 0..mip_count {
                self.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &texture,
                        mip_level: level,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    &cur_data,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(mw * 4),
                        rows_per_image: Some(mh),
                    },
                    wgpu::Extent3d {
                        width: mw,
                        height: mh,
                        depth_or_array_layers: 1,
                    },
                );
                if level + 1 < mip_count {
                    let (nw, nh, next) = downsample_rgba8_2x(&cur_data, mw, mh);
                    mw = nw;
                    mh = nh;
                    cur_data = next;
                }
            }
        }

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let gpu_tex = GpuTexture {
            _texture: texture,
            view,
        };
        for (i, slot) in self.textures.iter_mut().enumerate().skip(2) {
            if slot.is_none() {
                *slot = Some(gpu_tex);
                return i as u32;
            }
        }
        let id = self.textures.len() as u32;
        self.textures.push(Some(gpu_tex));
        id
    }

    pub fn free_texture(&mut self, handle: u32) {
        if handle >= 2 {
            if let Some(slot) = self.textures.get_mut(handle as usize) {
                *slot = None;
            }
            self.mat_bind_groups
                .retain(|&(d, n), _| d != handle && n != handle);
        }
    }

    fn insert_mesh(&mut self, gpu: Option<GpuMesh>) -> u32 {
        for (i, slot) in self.meshes.iter_mut().enumerate().skip(4) {
            if slot.is_none() {
                *slot = gpu;
                return i as u32;
            }
        }
        let id = self.meshes.len() as u32;
        self.meshes.push(gpu);
        id
    }

    fn ensure_material_bind_group(&mut self, diffuse_id: u32, normal_id: u32) -> (u32, u32) {
        let d = if matches!(self.textures.get(diffuse_id as usize), Some(Some(_))) {
            diffuse_id
        } else {
            TEX_WHITE
        };
        let n = if matches!(self.textures.get(normal_id as usize), Some(Some(_))) {
            normal_id
        } else {
            TEX_FLAT_NORMAL
        };
        let key = (d, n);
        if !self.mat_bind_groups.contains_key(&key) {
            let d_view = &self.textures[d as usize].as_ref().unwrap().view;
            let n_view = &self.textures[n as usize].as_ref().unwrap().view;
            let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("mat-bg"),
                layout: &self.material_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(d_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(n_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
            self.mat_bind_groups.insert(key, bg);
        }
        key
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.aspect = width.max(1) as f32 / height.max(1) as f32;
        let clamped_w = width.clamp(1, self.max_dim);
        let clamped_h = height.clamp(1, self.max_dim);
        if clamped_w == self.config.width
            && clamped_h == self.config.height
            && self.canvas.width() == clamped_w
            && self.canvas.height() == clamped_h
        {
            return;
        }
        sync_canvas_dims(&self.canvas, clamped_w, clamped_h);
        self.config.width = clamped_w;
        self.config.height = clamped_h;
        self.surface.configure(&self.device, &self.config);
        self.depth_view = create_depth_view(&self.device, clamped_w, clamped_h);
    }

    pub fn render(&mut self, scene: &FrameScene) -> Result<(), Error> {
        if self.canvas.width() != self.config.width || self.canvas.height() != self.config.height {
            sync_canvas_dims(&self.canvas, self.config.width, self.config.height);
            self.surface.configure(&self.device, &self.config);
        }

        let (frame, suboptimal) = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(tex) => (tex, false),
            wgpu::CurrentSurfaceTexture::Suboptimal(tex) => (tex, true),
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.device, &self.config);
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err(Error::new("surface texture validation error"));
            }
        };

        let surface_is_srgb = matches!(
            self.config.format,
            wgpu::TextureFormat::Rgba8UnormSrgb | wgpu::TextureFormat::Bgra8UnormSrgb
        );
        let inv_gamma: f32 = if surface_is_srgb { 1.0 } else { 1.0 / 2.2 };
        let globals_bytes = pack_globals(scene, inv_gamma);
        self.queue
            .write_buffer(&self.globals_buffer, 0, &globals_bytes);

        let mut sorted: Vec<(usize, (u32, u32), u32)> =
            Vec::with_capacity(scene.draws.len().min(MAX_DRAWS));
        let mut packed = 0usize;
        for (orig_idx, draw) in scene.draws.iter().take(MAX_DRAWS).enumerate() {
            if !matches!(self.meshes.get(draw.mesh_handle as usize), Some(Some(_))) {
                continue;
            }
            let mat_key = self.ensure_material_bind_group(draw.diffuse_tex, draw.normal_tex);
            let base = packed * self.object_stride;
            let slot = &mut self.object_staging[base..base + OBJECT_SIZE];
            slot[0..64].copy_from_slice(&draw.model.to_le_bytes());
            write_vec4(&mut slot[64..80], draw.tint);
            write_vec4(
                &mut slot[80..96],
                [
                    draw.spec_color[0],
                    draw.spec_color[1],
                    draw.spec_color[2],
                    draw.spec_power,
                ],
            );
            let alpha_mask = if draw.blend == BlendMode::Masked { 1.0 } else { 0.0 };
            let unlit = if draw.unlit { 1.0 } else { 0.0 };
            write_vec4(&mut slot[96..112], [draw.emissive, alpha_mask, unlit, 0.0]);
            sorted.push((orig_idx, mat_key, (packed * self.object_stride) as u32));
            packed += 1;
        }
        if packed > 0 {
            self.queue.write_buffer(
                &self.object_buffer,
                0,
                &self.object_staging[..packed * self.object_stride],
            );
        }
        sorted.sort_by_key(|&(i, _, _)| match scene.draws[i].blend {
            BlendMode::Opaque => 0u8,
            BlendMode::Masked => 1u8,
            BlendMode::Translucent => 2u8,
            BlendMode::Additive => 3u8,
        });

        let color_view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let fa = f64::from(scene.flash_tint[3].clamp(0.0, 1.0)) * 0.35;
        let encode_c = |lin: f32, flash: f32| -> f64 {
            let x = f64::from(lin).max(0.0);
            let mapped = ((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)).clamp(0.0, 1.0);
            let v = (mapped * (1.0 - fa) + f64::from(flash) * fa).clamp(0.0, 1.0);
            if surface_is_srgb {
                v
            } else {
                v.powf(1.0 / 2.2)
            }
        };
        let clear_color = wgpu::Color {
            r: encode_c(scene.fog_color[0], scene.flash_tint[0]),
            g: encode_c(scene.fog_color[1], scene.flash_tint[1]),
            b: encode_c(scene.fog_color[2], scene.flash_tint[2]),
            a: 1.0,
        };

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("ib-encoder"),
            });

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ib-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear_color),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            pass.set_bind_group(0, &self.globals_bind_group, &[]);
            let mut cur_pipe = 255u8;

            for &(orig_idx, mat_key, ubo_off) in &sorted {
                let draw = &scene.draws[orig_idx];
                let Some(Some(mesh)) = self.meshes.get(draw.mesh_handle as usize) else {
                    continue;
                };
                let pipe_id = match draw.blend {
                    BlendMode::Opaque | BlendMode::Masked => 0u8,
                    BlendMode::Translucent => 1u8,
                    BlendMode::Additive => 2u8,
                };
                if pipe_id != cur_pipe {
                    let p = match pipe_id {
                        0 => &self.opaque_pipeline,
                        1 => &self.translucent_pipeline,
                        _ => &self.additive_pipeline,
                    };
                    pass.set_pipeline(p);
                    cur_pipe = pipe_id;
                }
                let start = draw.first_index.min(mesh.index_count);
                let end = draw
                    .first_index
                    .saturating_add(draw.index_count)
                    .min(mesh.index_count);
                if start >= end {
                    continue;
                }
                if let Some(mat_bg) = self.mat_bind_groups.get(&mat_key) {
                    pass.set_bind_group(1, &self.object_bind_group, &[ubo_off]);
                    pass.set_bind_group(2, mat_bg, &[]);
                    pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
                    pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint16);
                    pass.draw_indexed(start..end, 0, 0..1);
                }
            }
        }

        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);

        if suboptimal {
            self.surface.configure(&self.device, &self.config);
        }
        Ok(())
    }
}

/// 2x2 box-filter downsampler for mipmap chain generation (handles odd dimensions cleanly).
pub(crate) fn downsample_rgba8_2x(src: &[u8], w: u32, h: u32) -> (u32, u32, Vec<u8>) {
    let nw = (w / 2).max(1);
    let nh = (h / 2).max(1);
    let mut dst = vec![0u8; (nw as usize) * (nh as usize) * 4];
    for y in 0..nh {
        let sy0 = (y * 2).min(h - 1);
        let sy1 = (sy0 + 1).min(h - 1);
        for x in 0..nw {
            let sx0 = (x * 2).min(w - 1);
            let sx1 = (sx0 + 1).min(w - 1);
            let i00 = ((sy0 * w + sx0) * 4) as usize;
            let i10 = ((sy0 * w + sx1) * 4) as usize;
            let i01 = ((sy1 * w + sx0) * 4) as usize;
            let i11 = ((sy1 * w + sx1) * 4) as usize;
            let di = ((y * nw + x) * 4) as usize;
            for c in 0..4 {
                let avg = (u16::from(src[i00 + c])
                    + u16::from(src[i10 + c])
                    + u16::from(src[i01 + c])
                    + u16::from(src[i11 + c])
                    + 2)
                    >> 2;
                dst[di + c] = avg as u8;
            }
        }
    }
    (nw, nh, dst)
}

fn build_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    label: &str,
    depth_write: bool,
    blend: wgpu::BlendState,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: RenderVertex::BYTE_STRIDE as wgpu::BufferAddress,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &VERTEX_ATTRS,
            })],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            polygon_mode: wgpu::PolygonMode::Fill,
            unclipped_depth: false,
            conservative: false,
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(depth_write),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(blend),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn create_gpu_mesh(
    device: &wgpu::Device,
    scratch: &mut Vec<u8>,
    vertices: &[RenderVertex],
    indices: &[u16],
    dynamic: bool,
) -> Option<GpuMesh> {
    if vertices.is_empty() || indices.is_empty() {
        return None;
    }
    scratch.clear();
    scratch.reserve(vertices.len() * RenderVertex::BYTE_STRIDE);
    for v in vertices {
        v.append_le_bytes(scratch);
    }
    let usage = if dynamic {
        wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST
    } else {
        wgpu::BufferUsages::VERTEX
    };
    let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("mesh-vb"),
        contents: scratch,
        usage,
    });
    let mut ibytes = Vec::with_capacity(indices.len() * 2);
    for &idx in indices {
        ibytes.extend_from_slice(&idx.to_le_bytes());
    }
    let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("mesh-ib"),
        contents: &ibytes,
        usage: wgpu::BufferUsages::INDEX,
    });
    Some(GpuMesh {
        vertex_buffer,
        vertex_capacity_bytes: scratch.len(),
        index_buffer,
        index_count: indices.len() as u32,
    })
}

fn sync_canvas_dims(canvas: &web_sys::HtmlCanvasElement, width: u32, height: u32) {
    if canvas.width() != width {
        canvas.set_width(width);
    }
    if canvas.height() != height {
        canvas.set_height(height);
    }
}

async fn init_gpu(canvas: web_sys::HtmlCanvasElement) -> Result<GpuContext, Error> {
    let webgpu_err = match try_webgpu(&canvas).await {
        Ok(ctx) => return Ok(ctx),
        Err(e) => e,
    };
    try_webgl2(canvas).await.map_err(|webgl_err| {
        Error::new(format!(
            "no WebGPU or WebGL2 context available (WebGPU: {webgpu_err}; WebGL2: {webgl_err})"
        ))
    })
}

async fn request_device_ctx(
    instance: &wgpu::Instance,
    compatible_surface: Option<&wgpu::Surface<'static>>,
    label: &str,
) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue), String> {
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        })
        .await
        .map_err(|e| e.to_string())?;
    let limits = wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some(label),
            required_limits: limits,
            ..Default::default()
        })
        .await
        .map_err(|e| e.to_string())?;
    Ok((adapter, device, queue))
}

async fn try_webgpu(canvas: &web_sys::HtmlCanvasElement) -> Result<GpuContext, String> {
    if !wgpu::util::is_browser_webgpu_supported().await {
        return Err("unsupported".into());
    }
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::BROWSER_WEBGPU;
    let instance = wgpu::Instance::new(desc);
    let surface = instance
        .create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))
        .map_err(|e| e.to_string())?;
    let (adapter, device, queue) =
        request_device_ctx(&instance, Some(&surface), "ib-webgpu-device").await?;
    Ok(GpuContext {
        surface,
        adapter,
        device,
        queue,
        backend_name: "WebGPU",
    })
}

async fn try_webgl2(canvas: web_sys::HtmlCanvasElement) -> Result<GpuContext, String> {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::GL;
    let instance = wgpu::Instance::new(desc);
    let surface = instance
        .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
        .map_err(|e| e.to_string())?;
    let (adapter, device, queue) =
        request_device_ctx(&instance, Some(&surface), "ib-webgl2-device").await?;
    Ok(GpuContext {
        surface,
        adapter,
        device,
        queue,
        backend_name: "WebGL2",
    })
}

fn create_depth_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("depth-buffer"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        texture_binding_view_dimension: None,
        format: DEPTH_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

fn pack_globals(scene: &FrameScene, inv_gamma: f32) -> [u8; GLOBALS_SIZE] {
    let mut buf = [0u8; GLOBALS_SIZE];
    buf[0..64].copy_from_slice(&scene.view_proj.to_le_bytes());
    write_vec4(
        &mut buf[64..80],
        [
            scene.camera_pos[0],
            scene.camera_pos[1],
            scene.camera_pos[2],
            inv_gamma,
        ],
    );
    write_vec4(
        &mut buf[80..96],
        [
            scene.key_light_dir[0],
            scene.key_light_dir[1],
            scene.key_light_dir[2],
            0.0,
        ],
    );
    write_vec4(
        &mut buf[96..112],
        [
            scene.key_light_color[0],
            scene.key_light_color[1],
            scene.key_light_color[2],
            0.0,
        ],
    );
    write_vec4(&mut buf[112..128], scene.flash_tint);
    write_vec4(
        &mut buf[128..144],
        [
            scene.fog_color[0],
            scene.fog_color[1],
            scene.fog_color[2],
            scene.ambient_boost,
        ],
    );
    for (i, pl) in scene.point_lights.iter().take(MAX_POINT_LIGHTS).enumerate() {
        let po = 144 + i * 16;
        let co = 272 + i * 16;
        write_vec4(&mut buf[po..po + 16], [pl.pos[0], pl.pos[1], pl.pos[2], pl.radius]);
        write_vec4(&mut buf[co..co + 16], [pl.color[0], pl.color[1], pl.color[2], 1.0]);
    }
    buf
}

fn write_vec4(dst: &mut [u8], v: [f32; 4]) {
    for (i, val) in v.into_iter().enumerate() {
        dst[i * 4..i * 4 + 4].copy_from_slice(&val.to_le_bytes());
    }
}
