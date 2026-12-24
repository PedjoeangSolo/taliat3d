//! Viewport wgpu tipis untuk kulit Kotlin (SurfaceView -> ANativeWindow -> wgpu).
//!
//! Kamera orbit/zoom dan matriks murni Rust (bisa dites di host tanpa GPU).
//! Hanya pembuatan surface dari `android.view.Surface` yang khusus Android.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use taliat3d_core::{cross, dot, normalize, sub, Object, Scene, Vec3};
use wgpu::util::DeviceExt;

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

type Mat4 = [[f32; 4]; 4];

const IDENTITY: Mat4 = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

/// Kamera orbit sederhana di sekitar `target`.
#[derive(Debug, Clone, Copy)]
pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: Vec3,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            yaw: 0.6,
            pitch: 0.35,
            distance: 4.5,
            target: [0.0; 3],
        }
    }
}

impl Camera {
    pub fn orbit(&mut self, dx: f32, dy: f32) {
        if !dx.is_finite() || !dy.is_finite() {
            return;
        }
        self.yaw -= dx * 0.008;
        self.pitch = (self.pitch + dy * 0.008).clamp(-1.45, 1.45);
    }

    pub fn zoom(&mut self, scale_factor: f32) {
        if !scale_factor.is_finite() || scale_factor <= 0.0 {
            return;
        }
        self.distance = (self.distance / scale_factor).clamp(1.2, 30.0);
    }

    pub fn pan(&mut self, dx: f32, dy: f32) {
        if !dx.is_finite() || !dy.is_finite() {
            return;
        }
        let eye = self.eye();
        let forward = normalize(sub(self.target, eye));
        let right = normalize(cross(forward, [0.0, 1.0, 0.0]));
        let up = cross(right, forward);
        let speed = self.distance * 0.002;
        for i in 0..3 {
            self.target[i] += (-right[i] * dx + up[i] * dy) * speed;
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn eye(&self) -> Vec3 {
        let cp = self.pitch.cos();
        [
            self.target[0] + self.distance * cp * self.yaw.sin(),
            self.target[1] + self.distance * self.pitch.sin(),
            self.target[2] + self.distance * cp * self.yaw.cos(),
        ]
    }

    pub fn view_projection(&self, width: u32, height: u32) -> Mat4 {
        let aspect = (width.max(1) as f32) / (height.max(1) as f32);
        let proj = perspective(45.0f32.to_radians(), aspect, 0.1, 100.0);
        let view = look_at(self.eye(), self.target, [0.0, 1.0, 0.0]);
        mul(proj, view)
    }

    /// Ray dunia `(origin, dir_normalized)` dari piksel layar `(x, y)`.
    pub fn screen_ray(&self, x: f32, y: f32, width: u32, height: u32) -> (Vec3, Vec3) {
        let w = width.max(1) as f32;
        let h = height.max(1) as f32;
        let ndc_x = (2.0 * x / w) - 1.0;
        let ndc_y = 1.0 - (2.0 * y / h);
        let aspect = w / h;
        let tan_half = (45.0f32.to_radians() * 0.5).tan();
        let eye = self.eye();
        let forward = normalize(sub(self.target, eye));
        let right = normalize(cross(forward, [0.0, 1.0, 0.0]));
        let up = cross(right, forward);
        let dir = normalize([
            forward[0] + right[0] * ndc_x * aspect * tan_half + up[0] * ndc_y * tan_half,
            forward[1] + right[1] * ndc_x * aspect * tan_half + up[1] * ndc_y * tan_half,
            forward[2] + right[2] * ndc_x * aspect * tan_half + up[2] * ndc_y * tan_half,
        ]);
        (eye, dir)
    }
}

fn mul(a: Mat4, b: Mat4) -> Mat4 {
    let mut out = [[0.0; 4]; 4];
    for c in 0..4 {
        for r in 0..4 {
            out[c][r] = (0..4).map(|k| a[k][r] * b[c][k]).sum();
        }
    }
    out
}

fn perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fov_y * 0.5).tan();
    let nf = 1.0 / (near - far);
    [
        [f / aspect, 0.0, 0.0, 0.0],
        [0.0, f, 0.0, 0.0],
        [0.0, 0.0, far * nf, -1.0],
        [0.0, 0.0, near * far * nf, 0.0],
    ]
}

fn look_at(eye: Vec3, target: Vec3, up: Vec3) -> Mat4 {
    let f = normalize(sub(target, eye));
    let s = normalize(cross(f, up));
    let u = cross(s, f);
    [
        [s[0], u[0], -f[0], 0.0],
        [s[1], u[1], -f[1], 0.0],
        [s[2], u[2], -f[2], 0.0],
        [-dot(s, eye), -dot(u, eye), dot(f, eye), 1.0],
    ]
}

fn model_matrix(obj: &Object) -> Mat4 {
    let (sx, cx) = obj.rotation[0].sin_cos();
    let (sy, cy) = obj.rotation[1].sin_cos();
    let (sz, cz) = obj.rotation[2].sin_cos();
    let rx: Mat4 = [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, cx, sx, 0.0],
        [0.0, -sx, cx, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ];
    let ry: Mat4 = [
        [cy, 0.0, -sy, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [sy, 0.0, cy, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ];
    let rz: Mat4 = [
        [cz, sz, 0.0, 0.0],
        [-sz, cz, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ];
    let s: Mat4 = [
        [obj.scale[0], 0.0, 0.0, 0.0],
        [0.0, obj.scale[1], 0.0, 0.0],
        [0.0, 0.0, obj.scale[2], 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ];
    let t: Mat4 = [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [obj.position[0], obj.position[1], obj.position[2], 1.0],
    ];
    mul(t, mul(rz, mul(ry, mul(rx, s))))
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuVertex {
    position: [f32; 3],
    normal: [f32; 3],
    color: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniform {
    mvp: Mat4,
    model: Mat4,
    tint: [f32; 4],
}

#[cfg(target_os = "android")]
const SHADER: &str = r#"
struct Uniform {
    mvp: mat4x4<f32>,
    model: mat4x4<f32>,
    tint: vec4<f32>,
}
@group(0) @binding(0) var<uniform> u: Uniform;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
}
struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec3<f32>,
}

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip = u.mvp * vec4<f32>(in.pos, 1.0);
    out.normal = normalize((u.model * vec4<f32>(in.normal, 0.0)).xyz);
    out.color = in.color;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let key = max(dot(n, normalize(vec3<f32>(0.6, 0.8, 0.5))), 0.0);
    let fill = max(dot(n, normalize(vec3<f32>(-0.5, -0.2, -0.6))), 0.0) * 0.25;
    let light = 0.28 + key * 0.72 + fill;
    return vec4<f32>(in.color * u.tint.rgb * light, 1.0);
}

@fragment
fn fs_line(in: VsOut) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, 1.0);
}
"#;

fn indices_hash(indices: &[u32]) -> u64 {
    let mut hasher = DefaultHasher::new();
    indices.hash(&mut hasher);
    hasher.finish()
}

fn make_depth(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("spike depth"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

struct ObjectGpu {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    vertex_count: u32,
    index_count: u32,
    indices_hash: u64,
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

#[cfg(target_os = "android")]
#[link(name = "android")]
extern "C" {
    fn ANativeWindow_fromSurface(
        env: *mut std::ffi::c_void,
        surface: *mut std::ffi::c_void,
    ) -> *mut std::ffi::c_void;
    fn ANativeWindow_release(window: *mut std::ffi::c_void);
}

#[cfg(target_os = "android")]
struct NativeWindowGuard(std::ptr::NonNull<std::ffi::c_void>);

#[cfg(target_os = "android")]
impl Drop for NativeWindowGuard {
    fn drop(&mut self) {
        // SAFETY: pasangan ANativeWindow_fromSurface; field ini dideklarasikan
        // sesudah `surface` di Viewport sehingga surface sudah dilepas lebih dulu.
        unsafe { ANativeWindow_release(self.0.as_ptr()) };
    }
}

pub struct Viewport {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    uniform_layout: wgpu::BindGroupLayout,
    depth_view: wgpu::TextureView,
    grid_vertices: wgpu::Buffer,
    grid_count: u32,
    grid_uniform: wgpu::Buffer,
    grid_bind_group: wgpu::BindGroup,
    objects: Vec<ObjectGpu>,
    vertex_scratch: Vec<GpuVertex>,
    // Harus di bawah `surface` agar ANativeWindow dilepas sesudah surface.
    #[cfg(target_os = "android")]
    _window: NativeWindowGuard,
}

impl Viewport {
    #[cfg(target_os = "android")]
    pub fn from_android_surface(
        env: *mut std::ffi::c_void,
        surface_obj: *mut std::ffi::c_void,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        use raw_window_handle::{
            AndroidDisplayHandle, AndroidNdkWindowHandle, RawDisplayHandle, RawWindowHandle,
        };
        let raw_window = unsafe { ANativeWindow_fromSurface(env, surface_obj) };
        let non_null = std::ptr::NonNull::new(raw_window)
            .ok_or_else(|| "ANativeWindow_fromSurface mengembalikan null".to_string())?;
        let window_guard = NativeWindowGuard(non_null);

        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..Default::default()
        });
        let surface = unsafe {
            instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                raw_display_handle: RawDisplayHandle::Android(AndroidDisplayHandle::new()),
                raw_window_handle: RawWindowHandle::AndroidNdk(AndroidNdkWindowHandle::new(
                    non_null,
                )),
            })
        }
        .map_err(|e| format!("create_surface gagal: {e}"))?;

        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .or_else(|| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: Some(&surface),
                force_fallback_adapter: true,
            }))
        })
        .ok_or_else(|| "Adapter GPU tidak ditemukan".to_string())?;

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("taliat3d-spike"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                    .using_resolution(adapter.limits()),
                memory_hints: wgpu::MemoryHints::default(),
            },
            None,
        ))
        .map_err(|e| format!("request_device gagal: {e}"))?;

        let caps = surface.get_capabilities(&adapter);
        let format = *caps
            .formats
            .first()
            .ok_or_else(|| "Surface tidak punya format warna".to_string())?;
        let alpha_mode = *caps
            .alpha_modes
            .first()
            .ok_or_else(|| "Surface tidak punya alpha mode".to_string())?;
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: width.max(1),
            height: height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("spike shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let uniform_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&uniform_layout],
            push_constant_ranges: &[],
        });
        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<GpuVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3],
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("spike mesh pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: std::slice::from_ref(&vertex_layout),
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });

        let line_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("spike line pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: std::slice::from_ref(&vertex_layout),
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_line"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::LineList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });

        let mut grid: Vec<GpuVertex> = Vec::new();
        let mut push_line = |a: Vec3, b: Vec3, color: [f32; 3]| {
            for position in [a, b] {
                grid.push(GpuVertex {
                    position,
                    normal: [0.0, 1.0, 0.0],
                    color,
                });
            }
        };
        for i in -5..=5 {
            let c = if i == 0 { 0.42 } else { 0.24 };
            push_line([i as f32, 0.0, -5.0], [i as f32, 0.0, 5.0], [c, c, c]);
            push_line([-5.0, 0.0, i as f32], [5.0, 0.0, i as f32], [c, c, c]);
        }
        push_line([0.0, 0.002, 0.0], [2.0, 0.002, 0.0], [0.9, 0.3, 0.3]);
        push_line([0.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.3, 0.85, 0.35]);
        push_line([0.0, 0.002, 0.0], [0.0, 0.002, 2.0], [0.35, 0.5, 0.95]);
        let grid_vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("spike grid"),
            contents: bytemuck::cast_slice(&grid),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let grid_uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("spike grid uniform"),
            contents: bytemuck::bytes_of(&Uniform {
                mvp: IDENTITY,
                model: IDENTITY,
                tint: [1.0; 4],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let grid_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &uniform_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: grid_uniform.as_entire_binding(),
            }],
        });

        let depth_view = make_depth(&device, config.width, config.height);
        Ok(Self {
            surface,
            device,
            queue,
            config,
            pipeline,
            line_pipeline,
            uniform_layout,
            depth_view,
            grid_vertices,
            grid_count: grid.len() as u32,
            grid_uniform,
            grid_bind_group,
            objects: Vec::new(),
            vertex_scratch: Vec::new(),
            _window: window_guard,
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        self.depth_view = make_depth(&self.device, width, height);
    }

    fn fill_vertices(scratch: &mut Vec<GpuVertex>, obj: &Object) {
        scratch.clear();
        scratch.reserve(obj.mesh.vertices.len());
        for (i, v) in obj.mesh.vertices.iter().enumerate() {
            let color = obj.mesh.color_at(i, obj.color);
            scratch.push(GpuVertex {
                position: v.position,
                normal: v.normal,
                color,
            });
        }
    }

    fn sync_scene(&mut self, scene: &Scene) {
        if self.objects.len() == scene.objects.len()
            && self.objects.iter().zip(&scene.objects).all(|(gpu, obj)| {
                gpu.vertex_count as usize == obj.mesh.vertices.len()
                    && gpu.index_count as usize == obj.mesh.indices.len()
                    && gpu.indices_hash == indices_hash(&obj.mesh.indices)
            })
        {
            let queue = &self.queue;
            let scratch = &mut self.vertex_scratch;
            for (gpu, obj) in self.objects.iter().zip(&scene.objects) {
                Self::fill_vertices(scratch, obj);
                queue.write_buffer(&gpu.vertices, 0, bytemuck::cast_slice(scratch));
            }
            return;
        }
        let mut next = Vec::with_capacity(scene.objects.len());
        for obj in &scene.objects {
            Self::fill_vertices(&mut self.vertex_scratch, obj);
            let vertices = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("spike vertices"),
                contents: bytemuck::cast_slice(&self.vertex_scratch),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            });
            let indices = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("spike indices"),
                contents: bytemuck::cast_slice(&obj.mesh.indices),
                usage: wgpu::BufferUsages::INDEX,
            });
            let uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("spike uniform"),
                contents: bytemuck::bytes_of(&Uniform {
                    mvp: IDENTITY,
                    model: IDENTITY,
                    tint: [1.0; 4],
                }),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.uniform_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                }],
            });
            next.push(ObjectGpu {
                vertices,
                indices,
                vertex_count: obj.mesh.vertices.len() as u32,
                index_count: obj.mesh.indices.len() as u32,
                indices_hash: indices_hash(&obj.mesh.indices),
                uniform,
                bind_group,
            });
        }
        self.objects = next;
    }

    pub fn render(&mut self, scene: &Scene, camera: &Camera, dirty: &mut bool) -> Result<(), String> {
        if *dirty || self.objects.len() != scene.objects.len() {
            self.sync_scene(scene);
            *dirty = false;
        }
        let vp = camera.view_projection(self.config.width, self.config.height);
        self.queue.write_buffer(
            &self.grid_uniform,
            0,
            bytemuck::bytes_of(&Uniform {
                mvp: vp,
                model: IDENTITY,
                tint: [1.0; 4],
            }),
        );
        for (i, (gpu, obj)) in self.objects.iter().zip(&scene.objects).enumerate() {
            let model = model_matrix(obj);
            let bright = if i == scene.active { 1.15 } else { 0.78 };
            let uniform = Uniform {
                mvp: mul(vp, model),
                model,
                tint: [bright, bright, bright, 1.0],
            };
            self.queue
                .write_buffer(&gpu.uniform, 0, bytemuck::bytes_of(&uniform));
        }
        let frame = match self.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(&self.device, &self.config);
                return Ok(());
            }
            Err(e) => return Err(format!("surface frame error: {e}")),
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("spike render"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("spike pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.14,
                            g: 0.14,
                            b: 0.16,
                            a: 1.0,
                        }),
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
            });
            pass.set_pipeline(&self.line_pipeline);
            pass.set_bind_group(0, &self.grid_bind_group, &[]);
            pass.set_vertex_buffer(0, self.grid_vertices.slice(..));
            pass.draw(0..self.grid_count, 0..1);

            pass.set_pipeline(&self.pipeline);
            for gpu in &self.objects {
                if gpu.index_count == 0 {
                    continue;
                }
                pass.set_bind_group(0, &gpu.bind_group, &[]);
                pass.set_vertex_buffer(0, gpu.vertices.slice(..));
                pass.set_index_buffer(gpu.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..gpu.index_count, 0, 0..1);
            }
        }
        self.queue.submit(Some(encoder.finish()));
        frame.present();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_orbit_and_zoom_clamp_safely() {
        let mut cam = Camera::default();
        cam.orbit(100.0, 10_000.0);
        assert!(cam.pitch <= 1.45 && cam.pitch >= -1.45);
        cam.orbit(f32::NAN, 10.0);
        assert!(cam.yaw.is_finite() && cam.pitch.is_finite());

        cam.zoom(100.0);
        assert!((cam.distance - 1.2).abs() < 1e-5);
        cam.zoom(0.001);
        assert!((cam.distance - 30.0).abs() < 1e-5);
        cam.zoom(-1.0);
        assert!(cam.distance.is_finite());

        cam.pan(50.0, -30.0);
        assert!(cam.target.iter().any(|v| v.abs() > 1e-4));
        cam.reset();
        assert_eq!(cam.target, [0.0; 3]);

        let vp = cam.view_projection(800, 600);
        assert!(vp.iter().flatten().all(|v| v.is_finite()));
    }
}
