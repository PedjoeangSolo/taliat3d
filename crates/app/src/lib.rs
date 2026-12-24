//! Taliat3D app: viewport wgpu + winit + egui di atas taliat3d-core.
//! Android via android-activity (GameActivity), desktop untuk pengembangan.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use taliat3d_core::{Axis, Brush, History, Scene, Vec3};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

mod mcp;

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

// ---------- logging ----------
/// Log satu baris: logcat di Android, stderr di desktop. Tanpa dependensi.
pub(crate) fn log(msg: &str) {
    #[cfg(target_os = "android")]
    {
        use std::ffi::CString;
        #[link(name = "log")]
        extern "C" {
            fn __android_log_write(prio: i32, tag: *const u8, text: *const u8) -> i32;
        }
        if let (Ok(tag), Ok(text)) = (CString::new("Taliat3D"), CString::new(msg)) {
            // ANDROID_LOG_INFO = 4.
            unsafe { __android_log_write(4, tag.as_ptr().cast(), text.as_ptr().cast()) };
        }
    }
    #[cfg(not(target_os = "android"))]
    eprintln!("[Taliat3D] {msg}");
}

fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        log(&format!("panic: {info}"));
    }));
}

// ---------- matematika kecil (column-major, gaya wgpu) ----------
type Mat4 = [f32; 16];
const IDENTITY: Mat4 = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

fn mul(a: Mat4, b: Mat4) -> Mat4 {
    let mut out = [0.0; 16];
    for col in 0..4 {
        for row in 0..4 {
            out[col * 4 + row] = (0..4).map(|k| a[k * 4 + row] * b[col * 4 + k]).sum();
        }
    }
    out
}

fn perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fov_y / 2.0).tan();
    let mut m = [0.0; 16];
    m[0] = f / aspect;
    m[5] = f;
    m[10] = far / (near - far);
    m[11] = -1.0;
    m[14] = near * far / (near - far);
    m
}

fn look_at(eye: Vec3, target: Vec3, up: Vec3) -> Mat4 {
    let f = taliat3d_core::normalize(taliat3d_core::sub(target, eye));
    let s = taliat3d_core::normalize(taliat3d_core::cross(f, up));
    let u = taliat3d_core::cross(s, f);
    [
        s[0], u[0], -f[0], 0.0, //
        s[1], u[1], -f[1], 0.0, //
        s[2], u[2], -f[2], 0.0, //
        -taliat3d_core::dot(s, eye),
        -taliat3d_core::dot(u, eye),
        taliat3d_core::dot(f, eye),
        1.0,
    ]
}

/// Matriks model objek: T * Rz * Ry * Rx * S (sama urutannya dengan core).
fn model_matrix(obj: &taliat3d_core::Object) -> Mat4 {
    let (sx, cx) = obj.rotation[0].sin_cos();
    let (sy, cy) = obj.rotation[1].sin_cos();
    let (sz, cz) = obj.rotation[2].sin_cos();
    let rx: Mat4 = [
        1.0, 0.0, 0.0, 0.0, 0.0, cx, sx, 0.0, 0.0, -sx, cx, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    let ry: Mat4 = [
        cy, 0.0, -sy, 0.0, 0.0, 1.0, 0.0, 0.0, sy, 0.0, cy, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    let rz: Mat4 = [
        cz, sz, 0.0, 0.0, -sz, cz, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    let mut s = IDENTITY;
    s[0] = obj.scale[0];
    s[5] = obj.scale[1];
    s[10] = obj.scale[2];
    let mut t = IDENTITY;
    t[12] = obj.position[0];
    t[13] = obj.position[1];
    t[14] = obj.position[2];
    mul(t, mul(rz, mul(ry, mul(rx, s))))
}

/// Delta dunia -> lokal (kebalikan rotasi Euler XYZ + bagi scale).
fn world_delta_to_local(obj: &taliat3d_core::Object, d: Vec3) -> Vec3 {
    fn rot(p: Vec3, axis: usize, angle: f32) -> Vec3 {
        let (s, c) = angle.sin_cos();
        match axis {
            0 => [p[0], c * p[1] - s * p[2], s * p[1] + c * p[2]],
            1 => [c * p[0] + s * p[2], p[1], -s * p[0] + c * p[2]],
            _ => [c * p[0] - s * p[1], s * p[0] + c * p[1], p[2]],
        }
    }
    let d = rot(rot(rot(d, 2, -obj.rotation[2]), 1, -obj.rotation[1]), 0, -obj.rotation[0]);
    [
        d[0] / obj.scale[0].max(1e-6),
        d[1] / obj.scale[1].max(1e-6),
        d[2] / obj.scale[2].max(1e-6),
    ]
}

// ---------- gizmo transform (fungsi murni, diuji unit) ----------
const GIZMO_LEN: f32 = 1.2; // panjang panah dalam satuan dunia
const GIZMO_PICK_PX: f32 = 48.0; // ambang sentuh ke segmen panah (piksel fisik)

#[derive(Clone, Copy, PartialEq)]
enum GizmoMode {
    Move,
    Rotate,
    Scale,
}

#[derive(Clone, Copy)]
struct GizmoDrag {
    axis: usize,
    seg: ((f32, f32), (f32, f32)), // segmen layar saat drag mulai (stabil)
}

/// Anggaran tinggi panel (points egui). Panel bawah terbuka maks 45%
/// layar, panel atas mengambil sisa anggaran panel 60%, sehingga area
/// viewport di antara keduanya selalu minimal 40% tinggi layar.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PanelLayout {
    top_max: f32,
    bottom_max: f32,
    bottom_scroll_max: f32,
    viewport_min: f32,
}

fn panel_layout(screen_height: f32, bottom_open: bool) -> PanelLayout {
    let h = screen_height.max(1.0);
    // Header portrait dua baris (v1.4.1: File+mode, lalu
    // transform+pandangan+Undo) + inset status bar + baris status
    // butuh ~132dp tetap; dulu header satu baris scroll-horizontal
    // sehingga tombol kanan terpotong keluar layar di portrait.
    let top_max = 132.0_f32.min(h * 0.30);
    let bottom_max = if bottom_open {
        // Sisa anggaran panel 60%, maks 45% layar.
        (h * 0.60 - top_max).clamp(0.0, h * 0.45)
    } else {
        // Header toggle + inset gesture bar saja.
        56.0_f32.min(h * 0.45)
    };
    PanelLayout {
        top_max,
        bottom_max,
        // Header toggle (36) + jarak (4) + inset bawah (16).
        bottom_scroll_max: (bottom_max - 56.0).max(0.0),
        viewport_min: h * 0.40,
    }
}

/// Rect overlay menu File (v1.2): jendela melayang di bawah bar atas,
/// bukan lagi baris di dalam panel atas. Dulu menu dirender di dalam
/// ScrollArea horizontal + horizontal_wrapped di panel atas yang
/// tingginya dibatasi panel_layout, sehingga tombol-tombolnya lari ke
/// kanan/bawah lipatan scroll dan tap "File" terasa tidak membuka
/// apa-apa. Overlay ini selalu utuh di dalam layar: lebar maks 380dp
/// dengan margin 8dp, mulai di bawah inset status bar (28) + baris
/// mode (36) + status, dan berhenti sebelum header panel bawah.
fn file_menu_rect(screen: egui::Rect) -> egui::Rect {
    let width = (screen.width() - 16.0).clamp(160.0, 380.0);
    let x = screen.center().x - width / 2.0;
    // Di bawah header: portrait dua baris + inset + status (~140dp),
    // landscape header tipis satu baris (~64dp).
    let y = screen.top()
        + if screen.width() > screen.height() {
            64.0
        } else {
            140.0
        };
    // Sisakan 64dp untuk header panel bawah di dasar layar.
    let max_height = (screen.bottom() - 64.0 - y).max(120.0);
    egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(width, max_height))
}

/// Titik piksel fisik berada di rect viewport (points egui)?
fn point_in_viewport(pos_px: (f32, f32), viewport: egui::Rect, pixels_per_point: f32) -> bool {
    let ppp = pixels_per_point.max(0.01);
    viewport.contains(egui::pos2(pos_px.0 / ppp, pos_px.1 / ppp))
}

fn view_projection(
    yaw: f32,
    pitch: f32,
    distance: f32,
    target: Vec3,
    width: u32,
    height: u32,
) -> Mat4 {
    let eye = [
        target[0] + distance * pitch.cos() * yaw.sin(),
        target[1] + distance * pitch.sin(),
        target[2] + distance * pitch.cos() * yaw.cos(),
    ];
    let aspect = width.max(1) as f32 / height.max(1) as f32;
    mul(
        perspective(50f32.to_radians(), aspect, 0.05, 100.0),
        look_at(eye, target, [0.0, 1.0, 0.0]),
    )
}

/// Pandangan cepat ala numpad Blender: (yaw, pitch, jarak, target).
/// Depan = kamera di +Z melihat -Z; Samping = kamera di +X;
/// Atas = pitch hampir 90 derajat (dijaga di bawah singularitas
/// look_at); Perspektif = sudut awal aplikasi.
#[derive(Clone, Copy, PartialEq, Debug)]
enum ViewPreset {
    Front,
    Side,
    Top,
    Perspective,
}

/// Jarak kamera awal/preset. 7.0 (v1.4.1, dulu 4.5): sphere awal
/// radius 1 tidak lagi memenuhi viewport portrait yang sempit
/// (FOV horizontal kecil), grid di sekitarnya ikut terlihat.
const DEFAULT_DISTANCE: f32 = 7.0;

fn view_preset(preset: ViewPreset) -> (f32, f32, f32, Vec3) {
    match preset {
        ViewPreset::Front => (0.0, 0.0, DEFAULT_DISTANCE, [0.0; 3]),
        ViewPreset::Side => (std::f32::consts::FRAC_PI_2, 0.0, DEFAULT_DISTANCE, [0.0; 3]),
        ViewPreset::Top => (0.0, 1.45, DEFAULT_DISTANCE, [0.0; 3]),
        ViewPreset::Perspective => (0.6, 0.45, DEFAULT_DISTANCE, [0.0; 3]),
    }
}

/// Geser target kamera (pan ala Blender, Shift+drag tengah): drag
/// kanan/bawah menggeser adegan mengikuti jari, jadi target bergerak
/// berlawanan arah kanan kamera dan searah atas kamera. Skala piksel
/// -> dunia dari tinggi frustum di jarak target.
fn pan_target(
    target: Vec3,
    right: Vec3,
    up: Vec3,
    dx_px: f32,
    dy_px: f32,
    distance: f32,
    viewport_height_px: f32,
) -> Vec3 {
    let world_per_px =
        2.0 * distance.max(0.1) * (25f32.to_radians()).tan() / viewport_height_px.max(1.0);
    let mut out = target;
    for i in 0..3 {
        out[i] = (out[i] - right[i] * dx_px * world_per_px
            + up[i] * dy_px * world_per_px)
            .clamp(-5.0, 5.0);
    }
    out
}

/// Rotasi X baru untuk menegakkan model Z-up (impor AssetStudio:
/// tinggi di sumbu Z, masuk rebahan di Taliat3D yang Y-up).
/// Menambah -90 derajat ke rotasi X memetakan +Z ke +Y dan +Y ke
/// -Z. Manual lewat tombol, bukan deteksi otomatis, supaya OBJ
/// Y-up normal (Blender/Taliat3D) tidak pernah diubah diam-diam.
/// Hasil dinormalkan ke -pi..pi.
fn upright_rotation_x(current: f32) -> f32 {
    let r = (current - std::f32::consts::FRAC_PI_2)
        .rem_euclid(std::f32::consts::TAU);
    if r > std::f32::consts::PI {
        r - std::f32::consts::TAU
    } else {
        r
    }
}

/// Orientasi layar dari ukuran points egui.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Orientation {
    Portrait,
    Landscape,
}

fn orientation_of(width: f32, height: f32) -> Orientation {
    if width > height {
        Orientation::Landscape
    } else {
        Orientation::Portrait
    }
}

/// Anggaran layout dua orientasi (v1.4, ala Blender):
/// - Landscape: header tipis, toolbar mode vertikal kiri 76dp,
///   Properties kanan 300dp (maks 36% lebar) atau 44dp saat dilipat,
///   status bar bawah tipis; viewport tengah sisanya.
/// - Portrait: seperti v1.2/v1.3, panel bawah maks 45%.
#[derive(Clone, Copy, Debug, PartialEq)]
struct UiLayout {
    orientation: Orientation,
    header_max: f32,
    toolbar_width: f32,
    properties_width: f32,
    bottom_max: f32,
    bottom_scroll_max: f32,
    viewport_min_width: f32,
    viewport_min_height: f32,
}

fn ui_layout(width: f32, height: f32, properties_open: bool) -> UiLayout {
    let w = width.max(1.0);
    let h = height.max(1.0);
    match orientation_of(w, h) {
        Orientation::Landscape => {
            let toolbar_width = 76.0_f32.min(w * 0.2);
            let properties_width = if properties_open {
                300.0_f32.min(w * 0.36)
            } else {
                44.0
            };
            let header_max = 76.0_f32.min(h * 0.3);
            let bottom_max = 34.0_f32.min(h * 0.15);
            UiLayout {
                orientation: Orientation::Landscape,
                header_max,
                toolbar_width,
                properties_width,
                bottom_max,
                bottom_scroll_max: (h - header_max - bottom_max).max(0.0),
                viewport_min_width: (w - toolbar_width - properties_width).max(0.0),
                viewport_min_height: (h - header_max - bottom_max).max(0.0),
            }
        }
        Orientation::Portrait => {
            let panel = panel_layout(h, properties_open);
            UiLayout {
                orientation: Orientation::Portrait,
                header_max: panel.top_max,
                toolbar_width: 0.0,
                properties_width: w,
                bottom_max: panel.bottom_max,
                bottom_scroll_max: panel.bottom_scroll_max,
                viewport_min_width: w,
                viewport_min_height: panel.viewport_min,
            }
        }
    }
}

/// Titik dunia -> piksel fisik layar. None bila di belakang kamera.
fn project_to_screen(vp: Mat4, p: Vec3, width: u32, height: u32) -> Option<(f32, f32)> {
    let clip = [
        vp[0] * p[0] + vp[4] * p[1] + vp[8] * p[2] + vp[12],
        vp[1] * p[0] + vp[5] * p[1] + vp[9] * p[2] + vp[13],
        vp[3] * p[0] + vp[7] * p[1] + vp[11] * p[2] + vp[15],
    ];
    if clip[2] <= 1e-6 {
        return None;
    }
    let (ndc_x, ndc_y) = (clip[0] / clip[2], clip[1] / clip[2]);
    Some((
        (ndc_x + 1.0) / 2.0 * width as f32,
        (1.0 - ndc_y) / 2.0 * height as f32,
    ))
}

/// Segmen layar 3 panah sumbu dari pusat objek aktif.
fn gizmo_segments(
    vp: Mat4,
    center: Vec3,
    width: u32,
    height: u32,
) -> Option<[((f32, f32), (f32, f32)); 3]> {
    let a = project_to_screen(vp, center, width, height)?;
    let mut out = [(a, a); 3];
    for (axis, seg) in out.iter_mut().enumerate() {
        let mut tip = center;
        tip[axis] += GIZMO_LEN;
        *seg = (a, project_to_screen(vp, tip, width, height)?);
    }
    Some(out)
}

/// Titik-titik ring putar gizmo untuk sumbu `axis`: lingkaran radius
/// GIZMO_LEN di bidang tegak lurus sumbu itu, diproyeksikan ke layar.
/// Murni visual (picking tetap panah); None bila ada titik di belakang
/// kamera.
fn gizmo_ring_points(
    vp: Mat4,
    center: Vec3,
    axis: usize,
    width: u32,
    height: u32,
) -> Option<Vec<(f32, f32)>> {
    let (u, v) = match axis {
        0 => ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        1 => ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        _ => ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    };
    let mut out = Vec::with_capacity(49);
    for i in 0..=48 {
        let t = i as f32 / 48.0 * std::f32::consts::TAU;
        let (sin, cos) = t.sin_cos();
        let point = [
            center[0] + GIZMO_LEN * (cos * u[0] + sin * v[0]),
            center[1] + GIZMO_LEN * (cos * u[1] + sin * v[1]),
            center[2] + GIZMO_LEN * (cos * u[2] + sin * v[2]),
        ];
        out.push(project_to_screen(vp, point, width, height)?);
    }
    Some(out)
}

fn point_segment_distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (ab, ap) = ((b.0 - a.0, b.1 - a.1), (p.0 - a.0, p.1 - a.1));
    let len2 = ab.0 * ab.0 + ab.1 * ab.1;
    let t = if len2 > 0.0 {
        ((ap.0 * ab.0 + ap.1 * ab.1) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (dx, dy) = (ap.0 - ab.0 * t, ap.1 - ab.1 * t);
    (dx * dx + dy * dy).sqrt()
}

/// Sumbu terdekat dalam ambang, bila ada.
fn pick_gizmo_axis(
    pos: (f32, f32),
    segments: &[((f32, f32), (f32, f32)); 3],
    threshold: f32,
) -> Option<usize> {
    segments
        .iter()
        .enumerate()
        .map(|(axis, &(a, b))| (axis, point_segment_distance(pos, a, b)))
        .filter(|&(_, d)| d <= threshold)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(axis, _)| axis)
}

/// Delta layar -> delta dunia sepanjang sumbu: proyeksi ke arah sumbu di
/// layar, diskala panjang segmen (GIZMO_LEN dunia = panjang segmen piksel).
/// Sumbu menghadap kamera (segmen ~0 px) menghasilkan 0.
fn screen_delta_to_axis_world(
    from: (f32, f32),
    to: (f32, f32),
    seg: ((f32, f32), (f32, f32)),
) -> f32 {
    let axis_px = (seg.1 .0 - seg.0 .0, seg.1 .1 - seg.0 .1);
    let len = (axis_px.0 * axis_px.0 + axis_px.1 * axis_px.1).sqrt();
    if len < 1.0 {
        return 0.0;
    }
    let along_px = ((to.0 - from.0) * axis_px.0 + (to.1 - from.1) * axis_px.1) / len;
    along_px / len * GIZMO_LEN
}

fn project_file_name(slot: usize) -> String {
    format!("taliat3d-project-{slot}.txt")
}

// ---------- GPU ----------
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuVertex {
    position: [f32; 3],
    normal: [f32; 3],
    color: [f32; 3],
    uv: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniform {
    mvp: Mat4,
    model: Mat4,
    tint: [f32; 4],
    // params: x ambient, y diffuse, z specular, w shininess.
    params: [f32; 4],
    // Posisi kamera dunia (untuk specular/fresnel); grid mengabaikannya.
    camera: [f32; 4],
    // lights: intensitas key/fill/rim, w = 1 bila grading render aktif.
    lights: [f32; 4],
    // grade: exposure, contrast, saturation, vignette (compositing ringan).
    grade: [f32; 4],
    // Latar render: warna atas/bawah (gradien); solid memakai atas saja.
    bg_top: [f32; 4],
    bg_bottom: [f32; 4],
    // screen: lebar/tinggi piksel untuk vignette.
    screen: [f32; 4],
}

impl Uniform {
    fn base(mvp: Mat4, model: Mat4, tint: [f32; 4], params: [f32; 4], camera: [f32; 4]) -> Self {
        Self {
            mvp,
            model,
            tint,
            params,
            camera,
            lights: [1.0, 0.0, 0.0, 0.0],
            grade: [1.0, 1.0, 1.0, 0.0],
            bg_top: [0.08, 0.09, 0.11, 1.0],
            bg_bottom: [0.08, 0.09, 0.11, 1.0],
            screen: [1.0, 1.0, 0.0, 0.0],
        }
    }
}

/// Latar mode Render.
#[derive(Clone, Copy, PartialEq)]
enum RenderBackground {
    Dark,
    Light,
    Gradient,
}

impl RenderBackground {
    /// (warna atas, warna bawah) RGB.
    fn colors(self) -> ([f32; 3], [f32; 3]) {
        match self {
            RenderBackground::Dark => ([0.05, 0.06, 0.08], [0.05, 0.06, 0.08]),
            RenderBackground::Light => ([0.88, 0.89, 0.90], [0.88, 0.89, 0.90]),
            RenderBackground::Gradient => ([0.35, 0.55, 0.85], [0.92, 0.85, 0.72]),
        }
    }
}

/// Pengaturan render ringan + compositing (mode Render saja; mode lain
/// memakai pencahayaan viewport lama tanpa grading).
#[derive(Clone, Copy)]
struct RenderSettings {
    background: RenderBackground,
    key: f32,
    fill: f32,
    rim: f32,
    shadow: f32,
    exposure: f32,
    contrast: f32,
    saturation: f32,
    vignette: f32,
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self::studio()
    }
}

impl RenderSettings {
    fn studio() -> Self {
        Self {
            background: RenderBackground::Dark,
            key: 1.1,
            fill: 0.45,
            rim: 0.7,
            shadow: 0.55,
            exposure: 1.05,
            contrast: 1.05,
            saturation: 1.05,
            vignette: 0.35,
        }
    }
    fn outdoor() -> Self {
        Self {
            background: RenderBackground::Gradient,
            key: 1.35,
            fill: 0.7,
            rim: 0.35,
            shadow: 0.45,
            exposure: 1.1,
            contrast: 1.0,
            saturation: 1.15,
            vignette: 0.15,
        }
    }
    fn night() -> Self {
        Self {
            background: RenderBackground::Dark,
            key: 0.55,
            fill: 0.15,
            rim: 1.3,
            shadow: 0.7,
            exposure: 0.9,
            contrast: 1.2,
            saturation: 0.85,
            vignette: 0.65,
        }
    }
    /// Tulis pengaturan ke uniform yang sudah terisi mvp/model/dll.
    fn apply(&self, uniform: &mut Uniform, width: u32, height: u32) {
        let (top, bottom) = self.background.colors();
        uniform.lights = [self.key, self.fill, self.rim, 1.0];
        uniform.grade = [self.exposure, self.contrast, self.saturation, self.vignette];
        uniform.bg_top = [top[0], top[1], top[2], 1.0];
        uniform.bg_bottom = [bottom[0], bottom[1], bottom[2], 1.0];
        uniform.screen = [width.max(1) as f32, height.max(1) as f32, 0.0, 0.0];
    }
}

/// Tampilan material viewport (matcap sederhana lewat parameter shader,
/// bukan tekstur matcap): Tanah Liat doff, Kulit hangat agak mengkilap,
/// Logam dingin specular kuat.
#[derive(Clone, Copy, PartialEq)]
enum MaterialView {
    Clay,
    Skin,
    Metal,
}

impl MaterialView {
    /// (tint RGB, [ambient, diffuse, specular, shininess])
    fn params(self) -> ([f32; 3], [f32; 4]) {
        match self {
            MaterialView::Clay => ([1.0, 1.0, 1.0], [0.35, 0.65, 0.05, 8.0]),
            MaterialView::Skin => ([1.0, 0.93, 0.88], [0.45, 0.55, 0.25, 24.0]),
            MaterialView::Metal => ([0.85, 0.9, 1.0], [0.18, 0.35, 1.2, 64.0]),
        }
    }
}

struct ObjectBuffers {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    vertex_count: u32,
    index_count: u32,
    // Salinan indices untuk memastikan jalur cepat tidak memakai index basi
    // (mis. proyek baru dengan jumlah sama tapi topologi beda).
    indices_copy: Vec<u32>,
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    // Hash bytes tekstur yang sedang terpasang di bind_group
    // (0 = putih polos); berubah -> bind group dibuat ulang.
    texture_key: u64,
}

struct Gfx {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    mesh_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    bg_pipeline: wgpu::RenderPipeline,
    shadow_pipeline: wgpu::RenderPipeline,
    uniform_layout: wgpu::BindGroupLayout,
    // Tekstur putih 1x1 + sampler bersama: objek tanpa tekstur
    // memakai pipeline yang sama persis.
    white_view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    // Bayangan blob: buffer segitiga elips yang ditulis ulang tiap
    // frame mode Render (kecil, 32 segitiga).
    shadow_vertices: wgpu::Buffer,
    shadow_uniform: wgpu::Buffer,
    shadow_bind_group: wgpu::BindGroup,
    bg_uniform: wgpu::Buffer,
    bg_bind_group: wgpu::BindGroup,
    depth_view: wgpu::TextureView,
    grid_vertices: wgpu::Buffer,
    grid_count: u32,
    grid_uniform: wgpu::Buffer,
    grid_bind_group: wgpu::BindGroup,
    objects: Vec<ObjectBuffers>,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
}

const SHADER: &str = r#"
struct Uniform { mvp: mat4x4<f32>, model: mat4x4<f32>, tint: vec4<f32>, params: vec4<f32>, camera: vec4<f32>, lights: vec4<f32>, grade: vec4<f32>, bg_top: vec4<f32>, bg_bottom: vec4<f32>, screen: vec4<f32> }
@group(0) @binding(0) var<uniform> u: Uniform;
struct VsIn { @location(0) pos: vec3<f32>, @location(1) normal: vec3<f32>, @location(2) color: vec3<f32>, @location(3) uv: vec2<f32> }
struct VsOut { @builtin(position) clip: vec4<f32>, @location(0) normal: vec3<f32>, @location(1) color: vec3<f32>, @location(2) world: vec3<f32>, @location(3) uv: vec2<f32> }
@group(0) @binding(1) var diffuse_tex: texture_2d<f32>;
@group(0) @binding(2) var diffuse_sampler: sampler;
// Compositing ringan: tone mapping filmic sederhana + kontras +
// saturasi + vignette. Hanya aktif di mode Render (lights.w = 1);
// mode lain lolos apa adanya agar viewport sculpt tidak berubah rasa.
fn grade(color: vec3<f32>, frag_pos: vec2<f32>) -> vec3<f32> {
    if (u.lights.w < 0.5) { return color; }
    var c = color * u.grade.x;
    c = c / (c + vec3<f32>(0.85)) * 1.85;
    c = (c - vec3<f32>(0.5)) * u.grade.y + vec3<f32>(0.5);
    let lum = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    c = mix(vec3<f32>(lum), c, u.grade.z);
    let uv = frag_pos / max(u.screen.xy, vec2<f32>(1.0)) - vec2<f32>(0.5);
    c *= 1.0 - u.grade.w * dot(uv, uv) * 1.6;
    return clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
}
@vertex fn vs_mesh(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip = u.mvp * vec4<f32>(in.pos, 1.0);
    out.normal = mat3x3<f32>(u.model[0].xyz, u.model[1].xyz, u.model[2].xyz) * in.normal;
    out.color = in.color;
    out.world = (u.model * vec4<f32>(in.pos, 1.0)).xyz;
    out.uv = in.uv;
    return out;
}
@fragment fn fs_mesh(in: VsOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let view = normalize(u.camera.xyz - in.world);
    // Pencahayaan 3 titik: key hangat dari kanan atas, fill dingin
    // dari kiri, rim dari belakang untuk memisahkan siluet dari latar.
    // Di luar mode Render fill/rim = 0 dan key = 1 (rasa lama).
    let key_dir = normalize(vec3<f32>(0.5, 0.8, 0.6));
    let fill_dir = normalize(vec3<f32>(-0.65, 0.25, 0.55));
    let rim_dir = normalize(vec3<f32>(-0.35, 0.65, -0.8));
    let key = u.lights.x * max(dot(n, key_dir), 0.0);
    let fill = u.lights.y * max(dot(n, fill_dir), 0.0);
    let rim = u.lights.z * pow(max(dot(n, rim_dir), 0.0), 2.0)
        * pow(1.0 - max(dot(n, view), 0.0), 1.5);
    // params: ambient, diffuse, specular, shininess (matcap sederhana).
    let shade = u.params.x + u.params.y * (key + 0.55 * fill);
    let halfway = normalize(key_dir + view);
    let specular = u.params.z * u.lights.x * pow(max(dot(n, halfway), 0.0), u.params.w);
    let fresnel = pow(1.0 - max(dot(n, view), 0.0), 3.0) * u.params.z * 0.35;
    // Tekstur diffuse (putih 1x1 bila objek tanpa tekstur) dikali
    // warna vertex/material. V dibalik: UV OBJ asal bawah-kiri,
    // gambar asal atas-kiri.
    // Tekstur sRGB: hardware memberi nilai linear; encode ulang ke
    // sRGB karena surface non-sRGB dan warna vertex/tint adalah nilai
    // tampilan. Putih 1x1 tetap 1.0, jadi objek tanpa tekstur sama.
    let tex_lin = textureSample(diffuse_tex, diffuse_sampler, vec2<f32>(in.uv.x, 1.0 - in.uv.y)).rgb;
    let tex = mix(tex_lin * 12.92, 1.055 * pow(tex_lin, vec3<f32>(1.0 / 2.4)) - 0.055, step(vec3<f32>(0.0031308), tex_lin));
    let lit = in.color * tex * u.tint.rgb * shade
        + vec3<f32>(specular + fresnel)
        + vec3<f32>(0.85, 0.9, 1.0) * rim * 0.55;
    return vec4<f32>(grade(lit, in.clip.xy), 1.0);
}
@vertex fn vs_line(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip = u.mvp * vec4<f32>(in.pos, 1.0);
    out.normal = vec3<f32>(0.0, 1.0, 0.0);
    out.color = in.color;
    out.world = in.pos;
    out.uv = in.uv;
    return out;
}
@fragment fn fs_line(in: VsOut) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, 1.0);
}
// Latar fullscreen: segitiga besar dari vertex_index, gradien
// bg_top -> bg_bottom mengikuti posisi layar.
struct BgOut { @builtin(position) clip: vec4<f32>, @location(0) t: f32 }
@vertex fn vs_bg(@builtin(vertex_index) idx: u32) -> BgOut {
    var out: BgOut;
    let x = f32(i32(idx & 1u) * 4 - 1);
    let y = f32(i32(idx >> 1u) * 4 - 1);
    out.clip = vec4<f32>(x, y, 1.0, 1.0);
    out.t = (y + 1.0) * 0.5;
    return out;
}
@fragment fn fs_bg(in: BgOut) -> @location(0) vec4<f32> {
    let color = mix(u.bg_bottom.rgb, u.bg_top.rgb, in.t);
    return vec4<f32>(grade(color, in.clip.xy), 1.0);
}
// Bayangan lantai blob: alpha dari normal.x (faktor radial 1 di
// tengah, 0 di tepi) dikali tint.a (kekuatan bayangan).
@fragment fn fs_shadow(in: VsOut) -> @location(0) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, in.normal.x * u.tint.a);
}
"#;

fn make_depth(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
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

fn make_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniform: &wgpu::Buffer,
    texture_view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(texture_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

fn make_uniform(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    texture_view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> (wgpu::Buffer, wgpu::BindGroup) {
    use wgpu::util::DeviceExt;
    let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("uniform"),
        contents: bytemuck::bytes_of(&Uniform::base(
            IDENTITY,
            IDENTITY,
            [1.0; 4],
            [0.35, 0.65, 0.05, 8.0],
            [0.0, 0.0, 5.0, 1.0],
        )),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    });
    let bind_group = make_bind_group(device, layout, &buffer, texture_view, sampler);
    (buffer, bind_group)
}

/// Batas sisi tekstur yang disimpan/diupload; gambar lebih besar
/// diperkecil proporsional saat dipasang (hemat RAM/VRAM HP).
const MAX_TEXTURE_EDGE: u32 = 2048;

/// Dekode PNG/JPG jadi RGBA, perkecil bila sisi > MAX_TEXTURE_EDGE.
/// None bila bytes bukan gambar yang dikenal.
fn decode_texture(encoded: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let image = image::load_from_memory(encoded).ok()?;
    let image = if image.width() > MAX_TEXTURE_EDGE || image.height() > MAX_TEXTURE_EDGE {
        image.thumbnail(MAX_TEXTURE_EDGE, MAX_TEXTURE_EDGE)
    } else {
        image
    };
    let rgba = image.to_rgba8();
    let (w, h) = rgba.dimensions();
    Some((w, h, rgba.into_raw()))
}

/// Siapkan tekstur untuk disimpan di objek: validasi dekode, dan bila
/// harus diperkecil, simpan ulang sebagai PNG hasil perkecilan supaya
/// file proyek/draft tidak membawa gambar raksasa.
fn prepare_texture(
    name: &str,
    encoded: Vec<u8>,
) -> Result<taliat3d_core::Texture, String> {
    let image = image::load_from_memory(&encoded)
        .map_err(|e| format!("{name} bukan PNG/JPG yang terbaca: {e}"))?;
    if image.width() <= MAX_TEXTURE_EDGE && image.height() <= MAX_TEXTURE_EDGE {
        return Ok(taliat3d_core::Texture {
            name: name.to_string(),
            encoded: encoded.into(),
        });
    }
    let small = image.thumbnail(MAX_TEXTURE_EDGE, MAX_TEXTURE_EDGE).to_rgba8();
    let (w, h) = small.dimensions();
    let png = taliat3d_core::encode_png_rgba(w, h, &small)?;
    Ok(taliat3d_core::Texture {
        name: name.to_string(),
        encoded: png.into(),
    })
}

/// Kunci identitas tekstur untuk cache bind group (0 = tanpa tekstur).
fn texture_key(texture: &Option<taliat3d_core::Texture>) -> u64 {
    use std::hash::{Hash, Hasher};
    match texture {
        None => 0,
        Some(t) => {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            t.encoded.hash(&mut hasher);
            hasher.finish() | 1
        }
    }
}

/// Dekode satu kanal sRGB 0..1 ke linear (rumus IEC 61966-2-1).
fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Encode satu kanal linear 0..1 ke sRGB.
fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Rantai mipmap lengkap (level 0 = gambar asli) hasil box filter 2x2
/// di CPU. Rata-rata dihitung di ruang linear supaya mip jauh tidak
/// menggelap (rata-rata byte sRGB langsung = terlalu gelap); alpha
/// dirata-rata apa adanya. Dimensi ganjil: texel tepi dipakai ulang
/// (clamp), ukuran level berikutnya ceil(w/2) x ceil(h/2) sesuai
/// aturan wgpu. Biaya sekali saat tekstur dipasang, bukan per frame.
fn mip_chain(width: u32, height: u32, rgba: &[u8]) -> Vec<(u32, u32, Vec<u8>)> {
    let mut levels = vec![(width, height, rgba.to_vec())];
    loop {
        let (w, h, prev) = levels.last().unwrap();
        if *w == 1 && *h == 1 {
            break;
        }
        let (nw, nh) = ((w.div_ceil(2)).max(1), (h.div_ceil(2)).max(1));
        let mut next = vec![0u8; (nw * nh * 4) as usize];
        for y in 0..nh {
            for x in 0..nw {
                let mut sum = [0.0f32; 4];
                for dy in 0..2 {
                    for dx in 0..2 {
                        let sx = (x * 2 + dx).min(w - 1);
                        let sy = (y * 2 + dy).min(h - 1);
                        let i = ((sy * w + sx) * 4) as usize;
                        for c in 0..3 {
                            sum[c] += srgb_to_linear(prev[i + c] as f32 / 255.0);
                        }
                        sum[3] += prev[i + 3] as f32 / 255.0;
                    }
                }
                let o = ((y * nw + x) * 4) as usize;
                for c in 0..3 {
                    next[o + c] = (linear_to_srgb(sum[c] / 4.0) * 255.0).round() as u8;
                }
                next[o + 3] = (sum[3] / 4.0 * 255.0).round() as u8;
            }
        }
        levels.push((nw, nh, next));
    }
    levels
}

/// Upload tekstur diffuse ke GPU; None bila dekode gagal (pemanggil
/// memakai putih polos).
///
/// Format Rgba8UnormSrgb: diffuse PNG/JPG memang sRGB, jadi hardware
/// mendekode ke linear sebelum filter/mip (filter linear yang benar,
/// tidak menggelap/menyilaukan di kejauhan). Surface viewport sengaja
/// non-sRGB (egui mengharapkan gamma) dan warna vertex/tint adalah
/// nilai tampilan, jadi shader meng-encode ulang hasil sample ke
/// sRGB — kecerahan tekstur sama seperti sebelum v1.5.1, jalur warna
/// non-tekstur dan ekspor PNG (format Unorm, shader sama) tidak
/// berubah.
fn upload_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &taliat3d_core::Texture,
) -> Option<wgpu::TextureView> {
    let (width, height, rgba) = decode_texture(&texture.encoded)?;
    let levels = mip_chain(width, height, &rgba);
    let gpu = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("diffuse"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (level, (w, h, data)) in levels.iter().enumerate() {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &gpu,
                mip_level: level as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(*h),
            },
            wgpu::Extent3d {
                width: *w,
                height: *h,
                depth_or_array_layers: 1,
            },
        );
    }
    log(&format!(
        "tekstur GPU diupload: {width}x{height}, {} level mip",
        levels.len()
    ));
    Some(gpu.create_view(&wgpu::TextureViewDescriptor::default()))
}

const SHADOW_SEGMENTS: usize = 32;

/// Empat pipeline untuk satu format warna: mesh, garis grid, latar
/// fullscreen, bayangan blob. Dipakai surface dan ekspor PNG offscreen
/// (formatnya bisa beda dari surface).
fn make_pipelines(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
) -> (
    wgpu::RenderPipeline,
    wgpu::RenderPipeline,
    wgpu::RenderPipeline,
    wgpu::RenderPipeline,
) {
    let vertex_layout = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<GpuVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x2],
    };
    let make = |vs: &str,
                fs: &str,
                topology: wgpu::PrimitiveTopology,
                with_vertices: bool,
                blend: wgpu::BlendState,
                depth_write: bool,
                depth_compare: wgpu::CompareFunction| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some(vs),
                buffers: if with_vertices {
                    std::slice::from_ref(&vertex_layout)
                } else {
                    &[]
                },
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some(fs),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology,
                cull_mode: None, // dua sisi: sculpt dari dalam tetap terlihat
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: depth_write,
                depth_compare,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview: None,
            cache: None,
        })
    };
    use wgpu::CompareFunction as Cmp;
    use wgpu::PrimitiveTopology as Topo;
    (
        make("vs_mesh", "fs_mesh", Topo::TriangleList, true, wgpu::BlendState::REPLACE, true, Cmp::Less),
        make("vs_line", "fs_line", Topo::LineList, true, wgpu::BlendState::REPLACE, true, Cmp::Less),
        // Latar digambar pertama di kedalaman terjauh, tanpa tulis depth.
        make("vs_bg", "fs_bg", Topo::TriangleList, false, wgpu::BlendState::REPLACE, false, Cmp::Always),
        make("vs_mesh", "fs_shadow", Topo::TriangleList, true, wgpu::BlendState::ALPHA_BLENDING, false, Cmp::LessEqual),
    )
}

/// Bounds dunia scene (min, maks) dari vertex tertransformasi.
/// None bila scene kosong.
fn scene_bounds(scene: &Scene) -> Option<(Vec3, Vec3)> {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    let mut any = false;
    for obj in &scene.objects {
        for v in &obj.mesh.vertices {
            let p = taliat3d_core::transform_point(obj, v.position);
            any = true;
            for i in 0..3 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
    }
    any.then_some((min, max))
}

/// Segitiga elips bayangan blob di lantai (y = dasar scene), faktor
/// radial di normal.x: 1 di tengah memudar ke 0 di tepi.
fn shadow_vertices(bounds: (Vec3, Vec3)) -> Vec<GpuVertex> {
    let (min, max) = bounds;
    let center = [(min[0] + max[0]) / 2.0, min[1] + 0.01, (min[2] + max[2]) / 2.0];
    let radius = [
        ((max[0] - min[0]) / 2.0 * 1.15).max(0.3),
        ((max[2] - min[2]) / 2.0 * 1.15).max(0.3),
    ];
    let rim = |i: usize, scale: f32, factor: f32| {
        let t = i as f32 / SHADOW_SEGMENTS as f32 * std::f32::consts::TAU;
        GpuVertex {
            position: [
                center[0] + radius[0] * scale * t.cos(),
                center[1],
                center[2] + radius[1] * scale * t.sin(),
            ],
            normal: [factor, 1.0, 0.0],
            color: [0.0; 3],
            uv: [0.0; 2],
        }
    };
    let middle = GpuVertex {
        position: center,
        normal: [1.0, 1.0, 0.0],
        color: [0.0; 3],
        uv: [0.0; 2],
    };
    let mut out = Vec::with_capacity(SHADOW_SEGMENTS * 3);
    for i in 0..SHADOW_SEGMENTS {
        // Cincin dalam (faktor 0,85) ke tepi luar (0) lewat dua segitiga
        // per segmen tidak muat buffer tetap; satu kipas tengah->tepi
        // dengan faktor tengah 1 sudah memudar halus.
        out.push(middle);
        out.push(rim(i, 1.0, 0.0));
        out.push(rim(i + 1, 1.0, 0.0));
    }
    out
}

/// Uniform satu objek untuk viewport/PNG. Di mode Render: tanpa
/// penanda objek aktif (hasil bersih) + cahaya/grading dari pengaturan.
fn object_uniform(
    vp: Mat4,
    obj: &taliat3d_core::Object,
    active: bool,
    eye: Vec3,
    material: MaterialView,
    render: Option<&RenderSettings>,
    width: u32,
    height: u32,
) -> Uniform {
    let model = model_matrix(obj);
    let (mat_tint, mat_params) = material.params();
    let bright = match render {
        Some(_) => 1.0,
        None if active => 1.25,
        None => 0.75,
    };
    let mut uniform = Uniform::base(
        mul(vp, model),
        model,
        [mat_tint[0] * bright, mat_tint[1] * bright, mat_tint[2] * bright, 1.0],
        mat_params,
        [eye[0], eye[1], eye[2], 1.0],
    );
    if let Some(settings) = render {
        settings.apply(&mut uniform, width, height);
    }
    uniform
}

/// Inisialisasi grafis yang sedang berjalan di thread pekerja.
/// `cancelled` disetel saat aplikasi di-suspend di tengah inisialisasi:
/// hasil pekerja dibuang dan inisialisasi diulang saat resume, supaya
/// surface lama yang sudah tidak valid tidak dipakai.
struct GfxPending {
    rx: std::sync::mpsc::Receiver<Option<Gfx>>,
    cancelled: Arc<std::sync::atomic::AtomicBool>,
}

impl Gfx {
    /// Mulai inisialisasi grafis TANPA memblokir thread event/UI.
    ///
    /// Diagnosis ANR startup (emulator SwiftShader, dialog "Taliat3D
    /// isn't responding"): dulu `resumed()` memanggil request_adapter
    /// + request_device + compile pipeline secara sinkron. Di GPU
    /// software itu bisa >5 detik; selama itu thread event tidak
    /// menguras antrean input GameActivity, Android menganggap
    /// aplikasi tidak merespons (input dispatch timeout) dan
    /// menampilkan dialog ANR. Di HP asli lebih cepat, tapi prinsipnya
    /// sama dan driver lambat bisa memicunya.
    ///
    /// Sekarang hanya create_window yang di thread event (cepat dan
    /// memang harus di sana); sisanya — instance, surface, adapter,
    /// device, compile shader/pipeline, egui renderer — di thread
    /// pekerja. Thread event tetap memproses event (sentuhan selama
    /// memuat diabaikan, bukan menumpuk), dan hasil diambil di
    /// `about_to_wait` lewat channel.
    fn start(event_loop: &ActiveEventLoop) -> Option<GfxPending> {
        let window = Arc::new(
            event_loop
                .create_window(Window::default_attributes().with_title("Taliat3D"))
                .map_err(|e| log(&format!("create_window gagal: {e}")))
                .ok()?,
        );
        let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel();
        let worker_cancelled = cancelled.clone();
        std::thread::Builder::new()
            .name("taliat3d-gfx-init".into())
            .spawn(move || {
                let _ = tx.send(Self::build(window, &worker_cancelled));
            })
            .map_err(|e| log(&format!("thread inisialisasi grafis gagal: {e}")))
            .ok()?;
        Some(GfxPending { rx, cancelled })
    }

    /// Isi inisialisasi berat; jalan di thread pekerja, bukan UI.
    fn build(
        window: Arc<Window>,
        cancelled: &std::sync::atomic::AtomicBool,
    ) -> Option<Self> {
        use std::sync::atomic::Ordering;
        let started = std::time::Instant::now();
        let size = window.inner_size();
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..Default::default()
        });
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| log(&format!("create_surface gagal: {e}")))
            .ok()?;
        let adapter = pollster::block_on(instance.request_adapter(
            &wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            },
        ))
        .or_else(|| {
            // Emulator/HP lemah: coba adapter fallback (software) sebelum menyerah.
            log("request_adapter: coba fallback adapter");
            pollster::block_on(instance.request_adapter(
                &wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::LowPower,
                    compatible_surface: Some(&surface),
                    force_fallback_adapter: true,
                },
            ))
        })
        .or_else(|| {
            log("request_adapter: tidak ada adapter yang cocok");
            None
        })?;
        if cancelled.load(Ordering::Relaxed) {
            log("inisialisasi grafis dibatalkan (suspend) sebelum request_device");
            return None;
        }
        let info = adapter.get_info();
        log(&format!(
            "adapter grafis: {} ({:?}), {} ms",
            info.name,
            info.backend,
            started.elapsed().as_millis()
        ));
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("taliat3d"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                    .using_resolution(adapter.limits()),
                memory_hints: wgpu::MemoryHints::default(),
            },
            None,
        ))
        .map_err(|e| log(&format!("request_device gagal: {e}")))
        .ok()?;

        let caps = surface.get_capabilities(&adapter);
        if caps.formats.is_empty() || caps.alpha_modes.is_empty() {
            log(&format!(
                "surface caps kosong: formats={} alpha_modes={}",
                caps.formats.len(),
                caps.alpha_modes.len()
            ));
            return None;
        }
        // egui mengharapkan format gamma (non-sRGB) bila tersedia.
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        if cancelled.load(Ordering::Relaxed) {
            log("inisialisasi grafis dibatalkan (suspend) sebelum configure surface");
            return None;
        }
        surface.configure(&device, &config);

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("taliat3d"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let uniform_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: None,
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
        let pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[&uniform_layout],
                push_constant_ranges: &[],
            });
        let pipelines = make_pipelines(&device, &pipeline_layout, &shader, format);
        let (mesh_pipeline, line_pipeline, bg_pipeline, shadow_pipeline) = pipelines;

        // Tekstur putih 1x1 untuk objek tanpa tekstur + sampler bersama
        // (linear, repeat supaya UV di luar 0..1 tetap masuk akal).
        let white = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("white"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            // Sama seperti tekstur diffuse (sRGB); 255 tetap 1.0.
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &white,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[255, 255, 255, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let white_view = white.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("diffuse sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            // Trilinear: transisi antar level mip halus, tekstur jauh
            // tidak berkilau (shimmer) saat orbit.
            mipmap_filter: wgpu::FilterMode::Linear,
            lod_min_clamp: 0.0,
            lod_max_clamp: 12.0,
            ..Default::default()
        });

        // Grid lantai + sumbu XYZ.
        let mut grid: Vec<GpuVertex> = Vec::new();
        let mut line = |a: Vec3, b: Vec3, color: [f32; 3]| {
            for position in [a, b] {
                grid.push(GpuVertex {
                    position,
                    normal: [0.0, 1.0, 0.0],
                    color,
                    uv: [0.0; 2],
                });
            }
        };
        for i in -5..=5 {
            let c = if i == 0 { 0.45 } else { 0.25 };
            line([i as f32, 0.0, -5.0], [i as f32, 0.0, 5.0], [c, c, c]);
            line([-5.0, 0.0, i as f32], [5.0, 0.0, i as f32], [c, c, c]);
        }
        line([0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.9, 0.25, 0.25]);
        line([0.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.3, 0.9, 0.3]);
        line([0.0, 0.0, 0.0], [0.0, 0.0, 2.0], [0.3, 0.45, 0.95]);
        use wgpu::util::DeviceExt;
        let grid_vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("grid"),
            contents: bytemuck::cast_slice(&grid),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let (grid_uniform, grid_bind_group) = make_uniform(&device, &uniform_layout, &white_view, &sampler);
        let (bg_uniform, bg_bind_group) = make_uniform(&device, &uniform_layout, &white_view, &sampler);
        let (shadow_uniform, shadow_bind_group) = make_uniform(&device, &uniform_layout, &white_view, &sampler);
        let shadow_vertices = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("blob shadow"),
            size: (SHADOW_SEGMENTS * 3 * std::mem::size_of::<GpuVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let egui_ctx = egui::Context::default();
        egui_ctx.set_zoom_factor(1.25); // tombol ramah jari
        let egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            Some(device.limits().max_texture_dimension_2d as usize),
        );
        let egui_renderer =
            egui_wgpu::Renderer::new(&device, format, Some(DEPTH_FORMAT), 1, false);

        log(&format!(
            "grafis siap dalam {} ms (thread pekerja, UI tidak diblokir)",
            started.elapsed().as_millis()
        ));
        Some(Self {
            depth_view: make_depth(&device, config.width, config.height),
            window,
            surface,
            config,
            device,
            queue,
            mesh_pipeline,
            line_pipeline,
            bg_pipeline,
            shadow_pipeline,
            uniform_layout,
            white_view,
            sampler,
            shadow_vertices,
            shadow_uniform,
            shadow_bind_group,
            bg_uniform,
            bg_bind_group,
            grid_vertices,
            grid_count: grid.len() as u32,
            grid_uniform,
            grid_bind_group,
            objects: Vec::new(),
            egui_ctx,
            egui_state,
            egui_renderer,
        })
    }

    fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        self.depth_view = make_depth(&self.device, width, height);
    }

    /// Bind group objek: teksturnya sendiri bila ada dan terbaca,
    /// selain itu putih polos.
    fn object_bind_group(
        &self,
        uniform: &wgpu::Buffer,
        obj: &taliat3d_core::Object,
    ) -> wgpu::BindGroup {
        let view = obj
            .texture
            .as_ref()
            .and_then(|t| upload_texture(&self.device, &self.queue, t));
        make_bind_group(
            &self.device,
            &self.uniform_layout,
            uniform,
            view.as_ref().unwrap_or(&self.white_view),
            &self.sampler,
        )
    }

    fn rebuild_objects(&mut self, scene: &Scene) {
        use wgpu::util::DeviceExt;
        // Jalur cepat sculpt/transform: jumlah objek & vertex/index tidak
        // berubah, cukup tulis ulang isi buffer vertex (tanpa alokasi baru).
        if self.objects.len() == scene.objects.len()
            && self.objects.iter().zip(&scene.objects).all(|(b, o)| {
                b.vertex_count as usize == o.mesh.vertices.len()
                    && b.indices_copy == o.mesh.indices
            })
        {
            // Tekstur berubah (pasang/hapus/undo) -> bind group saja
            // yang dibuat ulang, buffer vertex tetap jalur cepat.
            let mut refreshed: Vec<Option<wgpu::BindGroup>> = Vec::new();
            for (buffers, obj) in self.objects.iter().zip(&scene.objects) {
                refreshed.push(
                    (buffers.texture_key != texture_key(&obj.texture))
                        .then(|| self.object_bind_group(&buffers.uniform, obj)),
                );
            }
            for ((buffers, obj), bind_group) in
                self.objects.iter_mut().zip(&scene.objects).zip(refreshed)
            {
                if let Some(bind_group) = bind_group {
                    buffers.bind_group = bind_group;
                    buffers.texture_key = texture_key(&obj.texture);
                }
                let vertices: Vec<GpuVertex> = obj
                    .mesh
                    .vertices
                    .iter()
                    .enumerate()
                    .map(|(i, v)| {
                        // Warna cat per-vertex bila ada, selain itu warna
                        // material objek; vertex termask digelapkan supaya
                        // area terlindungi kelihatan di viewport.
                        let color = obj.mesh.color_at(i, obj.color);
                        let shade = 1.0 - 0.7 * obj.mesh.mask_at(i);
                        GpuVertex {
                            position: v.position,
                            normal: v.normal,
                            color: [color[0] * shade, color[1] * shade, color[2] * shade],
                            uv: obj.mesh.uv_at(i),
                        }
                    })
                    .collect();
                self.queue
                    .write_buffer(&buffers.vertices, 0, bytemuck::cast_slice(&vertices));
            }
            return;
        }
        self.objects = scene
            .objects
            .iter()
            .map(|obj| {
                let vertices: Vec<GpuVertex> = obj
                    .mesh
                    .vertices
                    .iter()
                    .enumerate()
                    .map(|(i, v)| {
                        // Warna cat per-vertex bila ada, selain itu warna
                        // material objek; vertex termask digelapkan supaya
                        // area terlindungi kelihatan di viewport.
                        let color = obj.mesh.color_at(i, obj.color);
                        let shade = 1.0 - 0.7 * obj.mesh.mask_at(i);
                        GpuVertex {
                            position: v.position,
                            normal: v.normal,
                            color: [color[0] * shade, color[1] * shade, color[2] * shade],
                            uv: obj.mesh.uv_at(i),
                        }
                    })
                    .collect();
                let (uniform, _) =
                    make_uniform(&self.device, &self.uniform_layout, &self.white_view, &self.sampler);
                let bind_group = self.object_bind_group(&uniform, obj);
                ObjectBuffers {
                    vertices: self.device.create_buffer_init(
                        &wgpu::util::BufferInitDescriptor {
                            label: Some("mesh vertices"),
                            contents: bytemuck::cast_slice(&vertices),
                            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                        },
                    ),
                    indices: self.device.create_buffer_init(
                        &wgpu::util::BufferInitDescriptor {
                            label: Some("mesh indices"),
                            contents: bytemuck::cast_slice(&obj.mesh.indices),
                            usage: wgpu::BufferUsages::INDEX,
                        },
                    ),
                    vertex_count: obj.mesh.vertices.len() as u32,
                    index_count: obj.mesh.indices.len() as u32,
                    indices_copy: obj.mesh.indices.clone(),
                    uniform,
                    bind_group,
                    texture_key: texture_key(&obj.texture),
                }
            })
            .collect();
    }
}

// ---------- penyimpanan ----------
#[cfg(target_os = "android")]
static ANDROID_PATHS: std::sync::OnceLock<(Option<PathBuf>, Option<PathBuf>)> =
    std::sync::OnceLock::new();

/// Kandidat folder simpan, urutan dari yang paling mudah diakses pengguna.
/// Download publik dicoba dulu; di Android modern itu biasanya ditolak
/// scoped storage, lalu jatuh ke folder eksternal aplikasi (tetap terlihat
/// di file manager: Android/data/<package>/files/Taliat3D).
fn save_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    #[cfg(target_os = "android")]
    {
        dirs.push(PathBuf::from("/storage/emulated/0/Download/Taliat3D"));
        if let Some((internal, external)) = ANDROID_PATHS.get() {
            if let Some(p) = external {
                dirs.push(p.join("Taliat3D"));
            }
            if let Some(p) = internal {
                dirs.push(p.join("Taliat3D"));
            }
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        if let Ok(home) = std::env::var("HOME") {
            dirs.push(PathBuf::from(home).join("Downloads/Taliat3D"));
        }
        dirs.push(PathBuf::from("taliat3d-files"));
    }
    dirs
}

fn write_file(name: &str, contents: &str) -> Result<PathBuf, String> {
    write_bytes(name, contents.as_bytes())
}

/// Sama seperti write_file, untuk format biner (STL).
fn write_bytes(name: &str, contents: &[u8]) -> Result<PathBuf, String> {
    let mut last_err = String::from("tidak ada folder tujuan");
    for dir in save_dirs() {
        match std::fs::create_dir_all(&dir).and_then(|()| {
            let path = dir.join(name);
            std::fs::write(&path, contents).map(|()| path)
        }) {
            Ok(path) => return Ok(path),
            Err(e) => last_err = format!("{}: {e}", dir.display()),
        }
    }
    Err(last_err)
}

fn read_file(name: &str) -> Result<(PathBuf, String), String> {
    // Pilih salinan yang paling baru ditulis: folder pertama di daftar
    // belum tentu yang terakhir berhasil ditulis (izin bisa berubah).
    let mut candidates: Vec<(std::time::SystemTime, PathBuf)> = save_dirs()
        .into_iter()
        .map(|dir| dir.join(name))
        .filter_map(|path| {
            let modified = std::fs::metadata(&path).ok()?.modified().ok()?;
            Some((modified, path))
        })
        .collect();
    candidates.sort_by_key(|(modified, _)| *modified);
    let mut last_err = String::from("file tidak ditemukan");
    for (_, path) in candidates.into_iter().rev() {
        match std::fs::read_to_string(&path) {
            Ok(text) => return Ok((path, text)),
            Err(e) => last_err = format!("{}: {e}", path.display()),
        }
    }
    Err(last_err)
}

// ---------- jembatan pemilih file Kotlin/SAF (v1.3) ----------
// Lapisan Kotlin tipis (MainActivity.kt) membuka pemilih file native
// Android (SAF OpenDocument). Rust dan Kotlin tidak saling memanggil
// lewat JNI; mereka bertukar file penanda di folder internal aplikasi
// (filesDir/Taliat3D, sama dengan internal_data_path Rust):
//   Rust menulis   minta-impor.txt        -> Kotlin membuka SAF
//   Kotlin menulis impor-terpilih.obj     (salinan file pilihan)
//   Kotlin menulis impor-terpilih.nama    (nama asli; penanda selesai,
//                                          ditulis terakhir)
//   Kotlin menulis impor-batal.txt        -> pengguna membatalkan
// Rust mengecek penanda hasil tiap frame dan menghapusnya sesudah
// diproses, jadi tidak ada impor berulang. Core/UI Rust tidak berubah.

/// Folder internal aplikasi untuk penanda jembatan. None di desktop.
fn bridge_dir() -> Option<PathBuf> {
    #[cfg(target_os = "android")]
    {
        ANDROID_PATHS
            .get()
            .and_then(|(internal, _)| internal.clone())
            .map(|p| p.join("Taliat3D"))
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

/// Minta Kotlin membuka pemilih file SAF. Err bila bukan Android
/// (pemanggil memakai fallback desktop).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn request_import_picker() -> Result<(), String> {
    let dir = bridge_dir().ok_or("pemilih file hanya di Android")?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    // Bersihkan hasil lama supaya tidak terbaca sebagai pilihan baru.
    for name in ["impor-terpilih.obj", "impor-terpilih.nama", "impor-batal.txt"] {
        let _ = std::fs::remove_file(dir.join(name));
    }
    let _ = std::fs::remove_dir_all(dir.join("tekstur"));
    std::fs::write(dir.join("minta-impor.txt"), "obj")
        .map_err(|e| format!("{}: {e}", dir.display()))
}

/// Hasil pemilih file yang menunggu diproses Rust.
enum ImportPick {
    Picked {
        /// (nama asli, isi OBJ); None bila hanya gambar yang dipilih
        /// (tekstur untuk objek aktif).
        obj: Option<(String, String)>,
        /// (nama file, bytes) gambar tekstur pendamping.
        textures: Vec<(String, Vec<u8>)>,
    },
    Cancelled,
}

/// Skor kecocokan nama tekstur untuk satu objek; <= 0 = tidak cocok.
/// Pola ekstrak AssetStudio: objek `..._body01`, diffuse
/// `..._body01_d.png`; peta lain (_n normal, _m metal, _e emissive,
/// _g gloss) dihukum supaya tidak salah pasang.
fn texture_match_score(object_name: &str, texture_name: &str) -> i32 {
    let norm = |s: &str| {
        s.to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
    };
    let obj = norm(object_name);
    let stem = texture_name
        .rsplit_once('.')
        .map(|(stem, _)| stem)
        .unwrap_or(texture_name);
    let tex = norm(stem);
    if obj.is_empty() || tex.is_empty() {
        return 0;
    }
    let mut score = if tex == obj {
        100
    } else if tex.starts_with(&obj) {
        80
    } else if obj.starts_with(&tex) {
        60
    } else if tex.contains(&obj) || obj.contains(&tex) {
        40
    } else {
        return 0;
    };
    let lower = stem.to_lowercase();
    if ["_d", "_diffuse", "_albedo", "_basecolor", "_base", "_color"]
        .iter()
        .any(|suffix| lower.ends_with(suffix))
    {
        score += 30;
    }
    if ["_n", "_normal", "_m", "_metal", "_e", "_emissive", "_g", "_gloss", "_s", "_r", "_ao", "_rough"]
        .iter()
        .any(|suffix| lower.ends_with(suffix))
    {
        score -= 90;
    }
    score
}

/// Pasangkan tekstur ke objek berdasarkan nama: hasil per objek
/// indeks teksturnya, plus daftar tekstur yang tidak terpakai.
/// Satu tekstur + satu objek selalu dipasangkan apa pun namanya.
fn match_textures(
    object_names: &[String],
    texture_names: &[String],
) -> (Vec<Option<usize>>, Vec<usize>) {
    let mut assignment: Vec<Option<usize>> = vec![None; object_names.len()];
    let mut used = vec![false; texture_names.len()];
    if object_names.len() == 1 && texture_names.len() == 1 {
        assignment[0] = Some(0);
        used[0] = true;
    } else {
        // Serakah dari skor tertinggi: tiap tekstur sekali pakai.
        let mut pairs: Vec<(i32, usize, usize)> = Vec::new();
        for (oi, obj) in object_names.iter().enumerate() {
            for (ti, tex) in texture_names.iter().enumerate() {
                let score = texture_match_score(obj, tex);
                if score > 0 {
                    pairs.push((score, oi, ti));
                }
            }
        }
        pairs.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, oi, ti) in pairs {
            if assignment[oi].is_none() && !used[ti] {
                assignment[oi] = Some(ti);
                used[ti] = true;
            }
        }
    }
    let unused = used
        .iter()
        .enumerate()
        .filter(|(_, &u)| !u)
        .map(|(i, _)| i)
        .collect();
    (assignment, unused)
}

/// Impor OBJ (multi-grup jadi multi-objek) + pasang tekstur
/// pendampingnya ke scene. Mengembalikan ringkasan untuk status.
/// Err hanya bila OBJ-nya sendiri rusak; tekstur yang gagal/tidak
/// cocok dilaporkan di ringkasan, bukan menggagalkan impor.
fn import_with_textures(
    scene: &mut Scene,
    obj_text: &str,
    textures: &[(String, Vec<u8>)],
) -> Result<String, String> {
    let objects = taliat3d_core::import_obj_objects(obj_text)?;
    let names: Vec<String> = objects.iter().map(|o| o.name.clone()).collect();
    let texture_names: Vec<String> = textures.iter().map(|(n, _)| n.clone()).collect();
    let (assignment, unused) = match_textures(&names, &texture_names);
    let first = scene.objects.len();
    for obj in objects {
        scene.add_imported(obj);
    }
    let mut notes: Vec<String> = Vec::new();
    let mut attached = 0usize;
    for (i, slot) in assignment.iter().enumerate() {
        if let Some(ti) = slot {
            let (name, bytes) = &textures[*ti];
            match prepare_texture(name, bytes.clone()) {
                Ok(texture) => {
                    scene.objects[first + i].texture = Some(texture);
                    // Warna material mengalikan tekstur; putih supaya
                    // warna tekstur tampil asli, bukan tertintai tanah liat.
                    scene.objects[first + i].color = [1.0, 1.0, 1.0];
                    attached += 1;
                }
                Err(e) => notes.push(e),
            }
        }
    }
    if !unused.is_empty() {
        let names: Vec<&str> = unused.iter().map(|&i| textures[i].0.as_str()).collect();
        notes.push(format!("tekstur tidak terpasang: {}", names.join(", ")));
    }
    let mut summary = format!("{} objek", names.len());
    if attached > 0 {
        summary.push_str(&format!(", {attached} bertekstur"));
    }
    if !notes.is_empty() {
        summary.push_str(&format!(" ({})", notes.join("; ")));
    }
    Ok(summary)
}

/// Ambil hasil pilihan SAF bila sudah ada; penanda selalu dihapus
/// sebelum isi diproses agar satu pilihan tidak diimpor dua kali.
fn take_import_pick() -> Option<ImportPick> {
    let dir = bridge_dir()?;
    let cancel = dir.join("impor-batal.txt");
    if cancel.exists() {
        let _ = std::fs::remove_file(&cancel);
        return Some(ImportPick::Cancelled);
    }
    let name_path = dir.join("impor-terpilih.nama");
    let manifest = std::fs::read_to_string(&name_path).ok()?;
    let mut lines = manifest.lines();
    let obj_name = lines.next().unwrap_or("").trim().to_string();
    let texture_names: Vec<String> = lines
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    let obj_path = dir.join("impor-terpilih.obj");
    let obj = if obj_name.is_empty() {
        None
    } else {
        Some((
            obj_name,
            std::fs::read_to_string(&obj_path).unwrap_or_default(),
        ))
    };
    let mut textures = Vec::new();
    for name in &texture_names {
        // Nama sudah disanitasi Kotlin; tetap jaga-jaga dari path liar.
        let safe = name.rsplit(['/', '\\']).next().unwrap_or(name);
        if let Ok(bytes) = std::fs::read(dir.join("tekstur").join(safe)) {
            textures.push((name.clone(), bytes));
        }
    }
    let _ = std::fs::remove_file(&name_path);
    let _ = std::fs::remove_file(&obj_path);
    let _ = std::fs::remove_dir_all(dir.join("tekstur"));
    Some(ImportPick::Picked { obj, textures })
}

/// Draft autosave: file terpisah di penyimpanan internal aplikasi, tidak
/// pernah menimpa file proyek pilihan pengguna.
fn draft_path() -> Option<PathBuf> {
    #[cfg(target_os = "android")]
    {
        ANDROID_PATHS
            .get()
            .and_then(|(internal, _)| internal.clone())
            .map(|p| p.join("Taliat3D").join("draft.txt"))
    }
    #[cfg(not(target_os = "android"))]
    {
        Some(PathBuf::from("taliat3d-files").join("draft.txt"))
    }
}

fn save_draft(scene: &Scene) {
    let Some(path) = draft_path() else { return };
    let Some(dir) = path.parent() else { return };
    // Tulis ke file sementara lalu rename: draft lama utuh bila mati di tengah.
    let tmp = path.with_extension("tmp");
    let result = std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(&tmp, taliat3d_core::save_project(scene)))
        .and_then(|()| std::fs::rename(&tmp, &path));
    if let Err(e) = result {
        log(&format!("autosave draft gagal: {e}"));
    }
}

fn load_draft() -> Option<Scene> {
    let path = draft_path()?;
    let text = std::fs::read_to_string(&path).ok()?;
    match taliat3d_core::load_project(&text) {
        Ok(scene) => {
            log(&format!("draft dimuat: {}", path.display()));
            Some(scene)
        }
        Err(e) => {
            log(&format!("draft rusak, diabaikan: {e}"));
            None
        }
    }
}

// ---------- aplikasi ----------
/// Aksi server MCP dari UI, dieksekusi App sesudah frame UI.
#[derive(Clone, Copy, PartialEq)]
enum McpAction {
    None,
    Start,
    Stop,
    RegenerateToken,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Object,
    Sculpt,
    Paint,
    Pose,
    Render,
}

struct App {
    gfx: Option<Gfx>,
    // Inisialisasi grafis async (v1.5.1 anti-ANR): Some selama thread
    // pekerja belum selesai; event tetap diproses/dibuang, bukan
    // menumpuk di antrean input.
    gfx_pending: Option<GfxPending>,
    // Keadaan resume terakhir, untuk memutuskan hasil pekerja dipakai
    // atau inisialisasi diulang sesudah suspend di tengah jalan.
    resumed: bool,
    first_frame_logged: bool,
    scene: Scene,
    history: History,
    mode: Mode,
    brush: Brush,
    brush_radius: f32,
    brush_strength: f32,
    symmetry_x: bool,
    mask_mode: bool,
    paint_color: Vec3,
    material: MaterialView,
    render: RenderSettings,
    // Tombol Ekspor PNG di UI meminta render offscreen sesudah frame ini.
    export_png: bool,
    slot: usize,
    // Panel bawah bisa dilipat; menu File di panel atas default tertutup
    // supaya viewport selalu kebagian ruang (v1.1).
    panel_bottom_open: bool,
    file_open: bool,
    // Rect viewport (points) dari frame terakhir, untuk clip gizmo/tulang
    // dan menolak picking gizmo di area panel.
    viewport_rect: Option<egui::Rect>,
    gizmo_mode: GizmoMode,
    gizmo_drag: Option<GizmoDrag>,
    // Sumbu gizmo terakhir disentuh: penanda highlight tetap tampil
    // sesudah drag selesai.
    gizmo_axis: Option<usize>,
    // Tulang aktif di mode Pose.
    active_bone: usize,
    // Timeline animasi mode Pose/Animasi: frame saat ini (pecahan
    // saat playback), status play, dan cap waktu frame terakhir.
    anim_frame: f32,
    anim_playing: bool,
    anim_last: Option<std::time::Instant>,
    status: String,
    dirty: bool,
    // kamera orbit
    yaw: f32,
    pitch: f32,
    distance: f32,
    // Target orbit/pan kamera (v1.4): pan dua jari menggeser ini.
    target: Vec3,
    // input
    touches: HashMap<u64, (f32, f32)>,
    ui_touches: std::collections::HashSet<u64>,
    pinch_distance: Option<f32>,
    // Titik tengah dua jari frame sebelumnya, untuk pan/orbit dua jari.
    two_finger_mid: Option<(f32, f32)>,
    // Awal sentuhan satu jari (posisi, waktu) untuk deteksi tap pilih
    // objek di mode Objek.
    tap_start: Option<((f32, f32), std::time::Instant)>,
    mouse_pos: (f32, f32),
    mouse_down: bool,
    mouse_pan: bool,
    // stroke sculpt berjalan
    stroke_pushed: bool,
    grab_center: Option<Vec3>,
    grab_prev_world: Option<Vec3>,
    // gestur dua jari pernah aktif: sculpt ditahan sampai semua jari lepas,
    // supaya transisi 1->2->1 jari tidak memecah undo / melompat.
    multitouch: bool,
    // autosave draft: tertunda + throttle agar slider tidak menulis tiap frame
    autosave_pending: bool,
    last_autosave: Option<std::time::Instant>,
    // Server MCP tertanam (v1.6): default mati, toggle di menu File.
    mcp_enabled: bool,
    mcp_server: Option<mcp::McpServer>,
    mcp_token: Arc<std::sync::RwLock<String>>,
    mcp_cmd_tx: std::sync::mpsc::SyncSender<mcp::McpCommand>,
    mcp_cmd_rx: std::sync::mpsc::Receiver<mcp::McpCommand>,
    mcp_status: String,
    #[cfg_attr(not(debug_assertions), allow(dead_code))]
    mcp_last_marker_check: Option<std::time::Instant>,
}

impl Default for App {
    fn default() -> Self {
        let (mcp_cmd_tx, mcp_cmd_rx) =
            std::sync::mpsc::sync_channel(mcp::MCP_COMMAND_QUEUE);
        Self {
            gfx: None,
            gfx_pending: None,
            resumed: false,
            first_frame_logged: false,
            scene: Scene::new(),
            history: History::new(),
            mode: Mode::Object,
            brush: Brush::Draw,
            brush_radius: 0.45,
            brush_strength: 0.35,
            symmetry_x: false,
            mask_mode: false,
            paint_color: [0.85, 0.35, 0.35],
            material: MaterialView::Clay,
            render: RenderSettings::default(),
            export_png: false,
            slot: 1,
            panel_bottom_open: true,
            file_open: false,
            viewport_rect: None,
            gizmo_mode: GizmoMode::Move,
            gizmo_drag: None,
            gizmo_axis: None,
            active_bone: 0,
            anim_frame: 0.0,
            anim_playing: false,
            anim_last: None,
            status: "Objek: seret untuk orbit, tap objek untuk memilih, dua jari geser/zoom kamera. Sculpt untuk membentuk.".into(),
            dirty: true,
            yaw: 0.6,
            pitch: 0.45,
            distance: DEFAULT_DISTANCE,
            target: [0.0; 3],
            touches: HashMap::new(),
            ui_touches: Default::default(),
            pinch_distance: None,
            two_finger_mid: None,
            tap_start: None,
            mouse_pos: (0.0, 0.0),
            mouse_down: false,
            mouse_pan: false,
            stroke_pushed: false,
            grab_center: None,
            grab_prev_world: None,
            multitouch: false,
            autosave_pending: false,
            last_autosave: None,
            mcp_enabled: false,
            mcp_server: None,
            mcp_token: Arc::new(std::sync::RwLock::new(mcp::generate_token())),
            mcp_cmd_tx,
            mcp_cmd_rx,
            mcp_status: "Mati. Nyalakan hanya di jaringan tepercaya / Tailscale.".into(),
            mcp_last_marker_check: None,
        }
    }
}


/// Nyalakan server MCP; status berisi alamat terdeteksi, token tidak
/// pernah dilog. Dipakai toggle UI, resume, dan penanda uji.
fn start_mcp_server(
    server: &mut Option<mcp::McpServer>,
    token: &Arc<std::sync::RwLock<String>>,
    cmd_tx: &std::sync::mpsc::SyncSender<mcp::McpCommand>,
    status: &mut String,
    enabled: &mut bool,
) {
    if server.is_some() {
        return;
    }
    match mcp::McpServer::start(token.clone(), cmd_tx.clone()) {
        Ok(started) => {
            let port = started.port;
            *server = Some(started);
            let addresses = mcp::local_addresses();
            let mut lines = vec![format!("Jalan di port {port}, endpoint /mcp")];
            for ip in &addresses {
                let label = if mcp::is_tailscale_ip(ip) {
                    "Tailscale"
                } else {
                    "Lokal"
                };
                lines.push(format!("{label}: http://{ip}:{port}/mcp"));
            }
            if !addresses.iter().any(|ip| mcp::is_tailscale_ip(ip)) {
                lines.push(
                    "Alamat Tailscale (100.x) tidak terdeteksi otomatis; lihat aplikasi Tailscale, port & endpoint sama."
                        .into(),
                );
            }
            *status = lines.join("\n");
            log("server MCP jalan");
        }
        Err(e) => {
            *enabled = false;
            *status = format!("Gagal menyalakan server MCP: {e}");
            log(&format!("server MCP gagal jalan: {e}"));
        }
    }
}

impl App {
    fn mcp_start(&mut self) {
        start_mcp_server(
            &mut self.mcp_server,
            &self.mcp_token,
            &self.mcp_cmd_tx,
            &mut self.mcp_status,
            &mut self.mcp_enabled,
        );
    }

    fn mcp_stop(&mut self) {
        if let Some(server) = self.mcp_server.take() {
            server.stop();
            log("server MCP mati");
        }
    }

    /// Eksekusi perintah MCP yang mengantre, di thread UI/render ini.
    /// Thread server tidak pernah menyentuh scene. Maksimal beberapa
    /// perintah per panggilan supaya antrean penuh tidak membekukan
    /// UI satu frame; sisanya frame berikutnya. true = mungkin masih
    /// ada antrean (pemanggil menjadwalkan bangun lagi).
    fn drain_mcp(&mut self) -> bool {
        const MAX_PER_DRAIN: usize = 4;
        let mut done = 0;
        while done < MAX_PER_DRAIN {
            let Ok(command) = self.mcp_cmd_rx.try_recv() else {
                break;
            };
            done += 1;
            let name = command.name.clone();
            let result =
                mcp::execute_tool(&mut self.scene, &mut self.history, &name, &command.args);
            let reply = match result {
                Ok((json, effect)) => {
                    match effect {
                        mcp::McpEffect::SceneChanged => {
                            self.dirty = true;
                            self.autosave_pending = true;
                            self.status = format!("MCP: {name} selesai.");
                        }
                        mcp::McpEffect::SaveDraft => {
                            save_draft(&self.scene);
                            self.autosave_pending = false;
                            self.last_autosave = Some(std::time::Instant::now());
                            self.status = "MCP: draft tersimpan.".into();
                        }
                        mcp::McpEffect::None => {}
                    }
                    Ok(json)
                }
                Err(message) => Err(message),
            };
            let _ = command.reply.send(reply);
        }
        if done >= MAX_PER_DRAIN {
            if let Some(gfx) = &self.gfx {
                gfx.window.request_redraw();
            }
            true
        } else {
            false
        }
    }

    /// Jalur uji jujur untuk smoke test: file penanda mcp-uji.txt di
    /// folder internal aplikasi (hanya bisa ditulis aplikasi sendiri
    /// atau run-as pada APK debug) berisi token uji; aplikasi
    /// membacanya, menghapus penanda, dan menyalakan server dengan
    /// token itu. Token tidak dilog. Di luar uji, toggle UI jalurnya.
    ///
    /// HANYA build debug (cfg(debug_assertions)): build release yang
    /// diinstall pengguna tidak pernah membaca penanda ini. Job
    /// emulator CI membangun .so release dengan debug-assertions
    /// dinyalakan khusus supaya smoke test tetap bisa memakainya;
    /// job APK arm64 untuk pengguna tidak.
    #[cfg(debug_assertions)]
    fn check_mcp_marker(&mut self) {
        // Server hanya jalan saat aplikasi di depan; penanda menunggu
        // sampai resume berikutnya.
        if !self.resumed || self.gfx.is_none() {
            // Selama grafis dimuat thread event harus bebas menguras
            // input/focus; penanda menunggu frame pertama tampil.
            return;
        }
        if self
            .mcp_last_marker_check
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(500))
        {
            return;
        }
        self.mcp_last_marker_check = Some(std::time::Instant::now());
        let Some(dir) = bridge_dir() else { return };
        let path = dir.join("mcp-uji.txt");
        let Ok(content) = std::fs::read_to_string(&path) else {
            return;
        };
        let _ = std::fs::remove_file(&path);
        let token = content.trim().to_string();
        // Setara token aplikasi: minimal 32 karakter hex (128-bit).
        if token.len() < 32 || !token.chars().all(|c| c.is_ascii_hexdigit()) {
            log("penanda uji MCP ditolak: token bukan hex minimal 32 karakter");
            return;
        }
        if let Ok(mut guard) = self.mcp_token.write() {
            *guard = token;
        }
        self.mcp_enabled = true;
        self.mcp_start();
        log("server MCP dinyalakan lewat penanda uji");
    }

    /// Build release: penanda uji tidak ada; server hanya lewat toggle UI.
    #[cfg(not(debug_assertions))]
    fn check_mcp_marker(&mut self) {}

    fn camera(&self) -> (Vec3, Vec3, Vec3, Vec3) {
        // (eye, forward, right, up)
        let eye = [
            self.target[0] + self.distance * self.pitch.cos() * self.yaw.sin(),
            self.target[1] + self.distance * self.pitch.sin(),
            self.target[2] + self.distance * self.pitch.cos() * self.yaw.cos(),
        ];
        let forward = taliat3d_core::normalize(taliat3d_core::sub(self.target, eye));
        let right = taliat3d_core::normalize(taliat3d_core::cross(forward, [0.0, 1.0, 0.0]));
        let up = taliat3d_core::cross(right, forward);
        (eye, forward, right, up)
    }

    fn ray(&self, x: f32, y: f32, width: u32, height: u32) -> (Vec3, Vec3) {
        let (eye, forward, right, up) = self.camera();
        let aspect = width.max(1) as f32 / height.max(1) as f32;
        let tan = (25f32.to_radians()).tan();
        let ndc_x = 2.0 * x / width.max(1) as f32 - 1.0;
        let ndc_y = 1.0 - 2.0 * y / height.max(1) as f32;
        let dir = taliat3d_core::normalize(taliat3d_core::add(
            forward,
            taliat3d_core::add(
                [right[0] * ndc_x * tan * aspect, right[1] * ndc_x * tan * aspect, right[2] * ndc_x * tan * aspect],
                [up[0] * ndc_y * tan, up[1] * ndc_y * tan, up[2] * ndc_y * tan],
            ),
        ));
        (eye, dir)
    }

    fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * 0.008;
        self.pitch = (self.pitch + dy * 0.008).clamp(-1.45, 1.45);
    }

    /// Pan kamera ala Blender: geser target mengikuti drag.
    fn pan(&mut self, dx: f32, dy: f32) {
        let Some(gfx) = &self.gfx else { return };
        let (_, _, right, up) = self.camera();
        self.target = pan_target(
            self.target,
            right,
            up,
            dx,
            dy,
            self.distance,
            gfx.config.height as f32,
        );
    }

    /// Tap di mode Objek: pilih objek terdekat di bawah jari
    /// (raycast core yang sama dengan sculpt). Tap di area kosong
    /// tidak mengubah pilihan.
    fn tap_select(&mut self, pos: (f32, f32)) {
        if self.mode != Mode::Object {
            return;
        }
        if let Some(viewport) = self.viewport_rect {
            let Some(gfx) = &self.gfx else { return };
            if !point_in_viewport(pos, viewport, gfx.egui_ctx.pixels_per_point()) {
                return;
            }
        }
        let Some(gfx) = &self.gfx else { return };
        let (origin, dir) = self.ray(pos.0, pos.1, gfx.config.width, gfx.config.height);
        let mut best: Option<(f32, usize)> = None;
        for (i, obj) in self.scene.objects.iter().enumerate() {
            let (local_origin, local_dir) =
                taliat3d_core::inverse_transform_ray(obj, origin, dir);
            if let Some((t, _)) = taliat3d_core::raycast(&obj.mesh, local_origin, local_dir) {
                // t lokal diskala rata-rata scale agar sebanding antar objek.
                let avg_scale = (obj.scale[0] + obj.scale[1] + obj.scale[2]) / 3.0;
                let dist = t * avg_scale.max(1e-6);
                if best.is_none_or(|(b, _)| dist < b) {
                    best = Some((dist, i));
                }
            }
        }
        if let Some((_, i)) = best {
            if i != self.scene.active {
                self.scene.active = i;
                self.dirty = true;
                self.status = format!("Objek aktif: {}", self.scene.objects[i].name);
            }
        }
    }

    /// Satu titik stroke sculpt di posisi piksel (x, y).
    fn sculpt_at(&mut self, x: f32, y: f32) {
        let Some(gfx) = &self.gfx else { return };
        let (origin, dir) = self.ray(x, y, gfx.config.width, gfx.config.height);
        let active = self.scene.active;
        let obj = &self.scene.objects[active];
        let (local_origin, local_dir) =
            taliat3d_core::inverse_transform_ray(obj, origin, dir);
        let Some((_, hit)) = taliat3d_core::raycast(&obj.mesh, local_origin, local_dir)
        else {
            return;
        };
        if !self.stroke_pushed {
            self.history.push(&self.scene);
            self.stroke_pushed = true;
        }
        let avg_scale = (obj.scale[0] + obj.scale[1] + obj.scale[2]) / 3.0;
        let radius = self.brush_radius / avg_scale.max(1e-6);
        let world_hit = taliat3d_core::transform_point(obj, hit);
        if self.mode == Mode::Paint {
            // Vertex paint: warna aktif dicampur ke vertex dalam radius
            // brush; Symmetry X mencerminkan stroke-nya.
            let (strength, color, base) =
                (self.brush_strength, self.paint_color, obj.color);
            if self.symmetry_x {
                taliat3d_core::paint_color_mirrored_x(
                    &mut self.scene.objects[active].mesh,
                    hit,
                    radius,
                    strength,
                    color,
                    base,
                );
            } else {
                taliat3d_core::paint_color(
                    &mut self.scene.objects[active].mesh,
                    hit,
                    radius,
                    strength,
                    color,
                    base,
                );
            }
            self.grab_prev_world = Some(world_hit);
            self.dirty = true;
            return;
        }
        if self.mask_mode {
            // Mode Mask: usapan menandai vertex terlindungi, bukan
            // mengubah bentuk. Symmetry X ikut mencerminkan mask.
            let strength = self.brush_strength;
            taliat3d_core::paint_mask(
                &mut self.scene.objects[active].mesh,
                hit,
                radius,
                strength,
            );
            if self.symmetry_x {
                taliat3d_core::paint_mask(
                    &mut self.scene.objects[active].mesh,
                    [-hit[0], hit[1], hit[2]],
                    radius,
                    strength,
                );
            }
            self.grab_prev_world = Some(world_hit);
            self.dirty = true;
            return;
        }
        let (center, strength, grab_delta) = match self.brush {
            Brush::Draw | Brush::Inflate => (hit, self.brush_strength * 0.12, [0.0; 3]),
            Brush::Smooth | Brush::Flatten | Brush::Crease | Brush::Pinch | Brush::Clay => {
                (hit, self.brush_strength, [0.0; 3])
            }
            Brush::SnakeHook => {
                // Pusat mengikuti titik sentuh tiap gerakan (tentakel),
                // delta = gerakan dunia sejak titik sebelumnya.
                let delta_world = match self.grab_prev_world {
                    Some(prev) => taliat3d_core::sub(world_hit, prev),
                    None => [0.0; 3],
                };
                (hit, self.brush_strength, world_delta_to_local(obj, delta_world))
            }
            Brush::Grab => {
                let center = *self.grab_center.get_or_insert(hit);
                let delta_world = match self.grab_prev_world {
                    Some(prev) => taliat3d_core::sub(world_hit, prev),
                    None => [0.0; 3],
                };
                (center, 0.0, world_delta_to_local(obj, delta_world))
            }
        };
        self.grab_prev_world = Some(world_hit);
        let brush = self.brush;
        if self.symmetry_x {
            // Cerminan stroke terhadap bidang X=0 lokal objek (core).
            taliat3d_core::sculpt_mirrored_x(
                &mut self.scene.objects[active].mesh,
                center,
                radius,
                strength,
                brush,
                grab_delta,
            );
        } else {
            taliat3d_core::sculpt(
                &mut self.scene.objects[active].mesh,
                center,
                radius,
                strength,
                brush,
                grab_delta,
            );
        }
        self.dirty = true;
    }

    fn end_stroke(&mut self) {
        if self.stroke_pushed {
            self.autosave_pending = true;
            self.flush_autosave(true);
        }
        self.stroke_pushed = false;
        self.grab_center = None;
        self.grab_prev_world = None;
    }

    /// Simpan draft bila tertunda. `force` melewati throttle 3 detik
    /// (stroke selesai / suspend); perubahan UI memakai throttle.
    fn flush_autosave(&mut self, force: bool) {
        if !self.autosave_pending {
            return;
        }
        let throttled = self
            .last_autosave
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(3));
        if throttled && !force {
            return;
        }
        save_draft(&self.scene);
        self.autosave_pending = false;
        self.last_autosave = Some(std::time::Instant::now());
    }

    /// Mulai drag gizmo bila sentuhan mengenai panah (mode Objek).
    /// History di-push sekali di sini; true = sentuhan milik gizmo.
    fn start_gizmo_drag(&mut self, pos: (f32, f32)) -> bool {
        if self.mode != Mode::Object {
            return false;
        }
        let Some(gfx) = &self.gfx else { return false };
        let (width, height) = (gfx.config.width, gfx.config.height);
        let vp = view_projection(self.yaw, self.pitch, self.distance, self.target, width, height);
        let center = self.scene.objects[self.scene.active].position;
        let Some(segments) = gizmo_segments(vp, center, width, height) else {
            return false;
        };
        // Gizmo hanya aktif bila pusat + sentuhannya di area viewport,
        // bukan di atas panel atas/bawah.
        if let Some(viewport) = self.viewport_rect {
            let ppp = gfx.egui_ctx.pixels_per_point();
            if !point_in_viewport(segments[0].0, viewport, ppp)
                || !point_in_viewport(pos, viewport, ppp)
            {
                return false;
            }
        }
        let Some(axis) = pick_gizmo_axis(pos, &segments, GIZMO_PICK_PX) else {
            return false;
        };
        self.history.push(&self.scene);
        self.gizmo_axis = Some(axis);
        self.gizmo_drag = Some(GizmoDrag {
            axis,
            seg: segments[axis],
        });
        true
    }

    fn end_gizmo_drag(&mut self) {
        if self.gizmo_drag.take().is_some() {
            self.autosave_pending = true;
            self.flush_autosave(true);
        }
    }

    fn pointer_drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        if matches!(self.mode, Mode::Pose | Mode::Render) {
            // Mode Pose/Render: satu jari orbit, sisanya slider panel.
            self.orbit(to.0 - from.0, to.1 - from.1);
        } else if self.mode == Mode::Object {
            if let Some(drag) = self.gizmo_drag {
                let obj = self.scene.active_mut();
                match self.gizmo_mode {
                    GizmoMode::Move => {
                        let d = screen_delta_to_axis_world(from, to, drag.seg);
                        obj.position[drag.axis] =
                            (obj.position[drag.axis] + d).clamp(-3.0, 3.0);
                    }
                    GizmoMode::Rotate => {
                        let r = (obj.rotation[drag.axis] + (to.0 - from.0) * 0.01)
                            .rem_euclid(std::f32::consts::TAU);
                        obj.rotation[drag.axis] = if r > std::f32::consts::PI {
                            r - std::f32::consts::TAU
                        } else {
                            r
                        };
                    }
                    GizmoMode::Scale => {
                        let dist = |p: (f32, f32)| {
                            ((p.0 - drag.seg.0 .0).powi(2) + (p.1 - drag.seg.0 .1).powi(2))
                                .sqrt()
                        };
                        obj.scale[drag.axis] = (obj.scale[drag.axis]
                            + (dist(to) - dist(from)) * 0.005)
                            .clamp(0.1, 3.0);
                    }
                }
                self.dirty = true;
                self.autosave_pending = true;
                return;
            }
            self.orbit(to.0 - from.0, to.1 - from.1);
        } else {
            self.sculpt_at(to.0, to.1);
        }
    }
}

/// UI egui. Mengembalikan true bila scene berubah (buffer perlu dibangun ulang).
#[allow(clippy::too_many_arguments)]
/// Lebar rel slider agar label + rel + kotak nilai muat dalam lebar
/// yang tersedia (tidak terpotong kanan di layar sempit).
fn slider_rail_width(available: f32, label_width: f32) -> f32 {
    // Kotak nilai (~48) + jarak antar elemen (~12).
    (available - label_width - 60.0).max(72.0)
}

/// Satu slider per baris, full width (v1.2). Dulu tiga slider sumbu
/// X/Y/Z dijejer dalam satu baris horizontal dengan slider_width
/// default egui (100dp) sehingga di layar 393dp slider ketiga
/// terpotong keluar kanan; handle-nya juga raksasa (diameter 36dp)
/// karena thickness slider mengikuti interact_size.y global 36dp
/// yang diset untuk target sentuh tombol. Di sini label tetap di
/// kiri, rel mengisi sisa lebar, dan interact_size.y lokal 28dp
/// membuat handle wajar sementara baris tetap mudah disentuh.
fn slider_row(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
) -> egui::Response {
    const LABEL_W: f32 = 104.0;
    let mut response = None;
    ui.horizontal(|ui| {
        ui.add_sized(
            [LABEL_W, 28.0],
            egui::Label::new(label).truncate(),
        );
        ui.spacing_mut().slider_width = slider_rail_width(ui.available_width(), 0.0);
        ui.spacing_mut().interact_size.y = 28.0;
        response = Some(ui.add(egui::Slider::new(value, range)));
    });
    response.expect("slider_row selalu merender slider")
}

/// Isi panel Properties (objek, transform, brush, pose, render).
/// Dipakai panel bawah di portrait dan panel kanan di landscape
/// (v1.4) supaya tidak ada fitur yang hilang di salah satu orientasi.
#[allow(clippy::too_many_arguments)]
fn properties_content(
    ui: &mut egui::Ui,
    scene: &mut Scene,
    history: &mut History,
    mode: &mut Mode,
    brush: &mut Brush,
    brush_radius: &mut f32,
    brush_strength: &mut f32,
    symmetry_x: &mut bool,
    mask_mode: &mut bool,
    paint_color: &mut Vec3,
    material: &mut MaterialView,
    render: &mut RenderSettings,
    export_png: &mut bool,
    gizmo_mode: &mut GizmoMode,
    active_bone: &mut usize,
    anim_frame: &mut f32,
    anim_playing: &mut bool,
    status: &mut String,
) -> bool {
    let mut changed = false;

ui.horizontal_wrapped(|ui| {
    if ui.button("+ Sphere").clicked() {
        history.push(scene);
        scene.add_sphere();
        changed = true;
    }
    if ui.button("+ Cube").clicked() {
        history.push(scene);
        scene.add_cube();
        changed = true;
    }
    if ui.button("+ Cyl").clicked() {
        history.push(scene);
        scene.add_cylinder();
        changed = true;
    }
    if ui.button("+ Cone").clicked() {
        history.push(scene);
        scene.add_cone();
        changed = true;
    }
    if ui.button("+ Plane").clicked() {
        history.push(scene);
        scene.add_plane();
        changed = true;
    }
    if ui.button("+ Torus").clicked() {
        history.push(scene);
        scene.add_torus();
        changed = true;
    }
    if ui.button("+ Karakter").clicked() {
        history.push(scene);
        scene.add_character();
        // Karakter simetris: Symmetry X langsung menyala.
        *symmetry_x = true;
        *anim_playing = false;
        *anim_frame = 0.0;
        *mode = Mode::Sculpt;
        changed = true;
        *status =
            "Template karakter + rig: Kepala aktif, Symmetry X menyala. Sculpt, lalu Pose!".into();
    }
});
// Baris aksi objek terpisah dari primitive supaya tidak overflow.
ui.horizontal_wrapped(|ui| {
    if ui.button("Ganti").clicked() {
        scene.cycle_active();
        changed = true;
    }
    if ui.button("Hapus").clicked() {
        history.push(scene);
        scene.delete_active();
        changed = true;
    }
    if ui.button("Detail+").clicked() {
        // History core tidak punya pop: snapshot dulu, push hanya
        // bila berhasil agar Err tidak meninggalkan undo kosong.
        let before = scene.clone();
        match scene.subdivide_active() {
            Ok(total_vertices) => {
                history.push(&before);
                changed = true; // rebuild buffer + autosave draft
                *status =
                    format!("Detail+ selesai: sekarang {total_vertices} vertex.");
            }
            Err(e) => *status = e,
        }
    }
    if ui.button("Detail-").clicked() {
        let before = scene.clone();
        match scene.decimate_active() {
            Ok(total_vertices) => {
                history.push(&before);
                changed = true;
                *status =
                    format!("Detail- selesai: sekarang {total_vertices} vertex.");
            }
            Err(e) => *status = e,
        }
    }
    if ui.button("Duplikat").clicked() {
        // Snapshot dulu (seperti Subdivide): push history hanya
        // bila berhasil, agar kegagalan tidak meninggalkan undo kosong.
        let before = scene.clone();
        if scene.duplicate_active() {
            history.push(&before);
            changed = true; // rebuild buffer + autosave draft
            *status = "Objek aktif diduplikat.".into();
        } else {
            *status = "Duplikat gagal: tidak ada objek aktif.".into();
        }
    }
    for (label, axis) in [
        ("Mirror X", Axis::X),
        ("Mirror Y", Axis::Y),
        ("Mirror Z", Axis::Z),
    ] {
        if ui.button(label).clicked() {
            let before = scene.clone();
            if scene.mirror_active(axis) {
                history.push(&before);
                changed = true;
                *status = format!("{label}: objek cermin baru dibuat.");
            } else {
                *status = format!("{label} gagal: tidak ada objek aktif.");
            }
        }
    }
    if ui.button("Remesh").clicked() {
        let before = scene.clone();
        match scene.remesh_active() {
            Ok(total_vertices) => {
                history.push(&before);
                changed = true;
                *status = format!(
                    "Remesh selesai: sekarang {total_vertices} vertex."
                );
            }
            Err(e) => *status = e,
        }
    }
    if ui.button("Gabung").clicked() {
        let before = scene.clone();
        if scene.join_all() {
            history.push(&before);
            changed = true;
            *status = "Semua objek digabung jadi satu.".into();
        } else {
            *status = "Gabung butuh minimal dua objek.".into();
        }
    }
});
// Daftar objek: tap nama untuk menjadikannya aktif.
ui.horizontal_wrapped(|ui| {
    ui.label("Objek:");
    for i in 0..scene.objects.len() {
        let name = scene.objects[i].name.clone();
        if ui.selectable_label(i == scene.active, name).clicked() && i != scene.active {
            scene.active = i;
            changed = true;
        }
    }
});
// Tampilan material viewport (matcap sederhana).
ui.horizontal_wrapped(|ui| {
    ui.label("Tampilan:");
    ui.selectable_value(material, MaterialView::Clay, "Tanah Liat");
    ui.selectable_value(material, MaterialView::Skin, "Kulit");
    ui.selectable_value(material, MaterialView::Metal, "Logam");
});
// Tekstur diffuse objek aktif (v1.5): status + pasang/hapus.
ui.horizontal_wrapped(|ui| {
    ui.label("Tekstur:");
    match &scene.objects[scene.active].texture {
        Some(texture) => {
            let kb = texture.encoded.len() / 1024;
            ui.label(format!("{} ({kb} KB)", texture.name));
            if ui.button("Hapus Tekstur").clicked() {
                history.push(scene);
                scene.active_mut().texture = None;
                changed = true;
                *status = "Tekstur objek aktif dihapus.".into();
            }
        }
        None => {
            ui.label(if scene.objects[scene.active].mesh.has_uvs() {
                "tanpa tekstur"
            } else {
                "tanpa tekstur (mesh tanpa UV)"
            });
        }
    }
    if ui
        .button("Pilih Tekstur")
        .on_hover_text("Pilih gambar PNG/JPG untuk objek aktif (atau OBJ + teksturnya sekaligus lewat File > Impor OBJ)")
        .clicked()
    {
        #[cfg(target_os = "android")]
        {
            *status = match request_import_picker() {
                Ok(()) => "Memilih gambar tekstur…".into(),
                Err(e) => format!("Pilih tekstur gagal: {e}"),
            };
        }
        #[cfg(not(target_os = "android"))]
        {
            *status =
                "Desktop: taruh PNG/JPG di folder yang sama dengan taliat3d.obj, lalu Impor OBJ.".into();
        }
    }
});
// Warna material objek aktif: preset sekali tap. Di mode Paint,
// preset/picker memilih warna cat, bukan warna material.
ui.horizontal_wrapped(|ui| {
    ui.label("Warna:");
    for (name, rgb) in taliat3d_core::COLOR_PRESETS {
        let fill = egui::Color32::from_rgb(
            (rgb[0] * 255.0) as u8,
            (rgb[1] * 255.0) as u8,
            (rgb[2] * 255.0) as u8,
        );
        let selected = if *mode == Mode::Paint {
            *paint_color == rgb
        } else {
            scene.objects[scene.active].color == rgb
        };
        // Swatch 36x36 tanpa teks: 6 preset + picker muat satu
        // baris di 360dp (nama tetap ada sebagai tooltip).
        let button = egui::Button::new("").fill(fill).min_size(egui::vec2(36.0, 36.0));
        let button = if selected {
            button.stroke(egui::Stroke::new(2.0_f32, egui::Color32::WHITE))
        } else {
            button
        };
        if ui.add(button).on_hover_text(name).clicked() && !selected {
            if *mode == Mode::Paint {
                *paint_color = rgb;
            } else {
                history.push(scene);
                scene.active_mut().color = rgb;
                changed = true;
            }
        }
    }
    // Warna bebas: picker egui. Tanpa push history (berubah tiap
    // frame saat menyeret); cukup rebuild + autosave ter-throttle.
    ui.label("Bebas:");
    let rgb = if *mode == Mode::Paint {
        *paint_color
    } else {
        scene.objects[scene.active].color
    };
    let mut color = egui::Color32::from_rgb(
        (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8,
    );
    if egui::color_picker::color_edit_button_srgba(
        ui,
        &mut color,
        egui::color_picker::Alpha::Opaque,
    )
    .changed()
    {
        let picked = [
            color.r() as f32 / 255.0,
            color.g() as f32 / 255.0,
            color.b() as f32 / 255.0,
        ];
        if *mode == Mode::Paint {
            *paint_color = picked;
        } else {
            scene.active_mut().color = picked;
            changed = true;
        }
    }
});

match mode {
    Mode::Sculpt => {
        // Grid brush 3 kolom: tidak ada lagi brush turun baris
        // sendirian di lebar ~360dp.
        let brushes = [
            (Brush::Draw, "Draw"),
            (Brush::Smooth, "Smooth"),
            (Brush::Grab, "Grab"),
            (Brush::Inflate, "Inflate"),
            (Brush::Flatten, "Flatten"),
            (Brush::Crease, "Crease"),
            (Brush::Pinch, "Pinch"),
            (Brush::Clay, "Clay"),
            (Brush::SnakeHook, "Snake Hook"),
        ];
        let cell = (ui.available_width() - 12.0) / 3.0;
        for row in brushes.chunks(3) {
            ui.horizontal(|ui| {
                for (value, label) in row {
                    if ui
                        .add_sized(
                            [cell, 36.0],
                            egui::Button::new(*label)
                                .selected(*brush == *value),
                        )
                        .clicked()
                    {
                        *brush = *value;
                    }
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(symmetry_x, "Symmetry X");
            if ui.checkbox(mask_mode, "Mask").changed() {
                *status = if *mask_mode {
                    "Mode Mask: usap untuk melindungi area dari brush."
                        .into()
                } else {
                    "Mode Mask mati.".into()
                };
            }
            if ui.button("Hapus Mask").clicked() {
                let before = scene.clone();
                if scene.active_mut().mesh.clear_mask() {
                    history.push(&before);
                    changed = true;
                    *status = "Mask objek aktif dihapus.".into();
                } else {
                    *status = "Objek aktif tidak punya mask.".into();
                }
            }
        });
        slider_row(ui, "Ukuran brush", brush_radius, 0.05..=1.2);
        slider_row(ui, "Kekuatan", brush_strength, 0.02..=1.0);
    }
    Mode::Paint => {
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(symmetry_x, "Symmetry X");
            ui.label("usap permukaan untuk mewarnai; warna dari baris Warna");
        });
        slider_row(ui, "Ukuran brush", brush_radius, 0.05..=1.2);
        slider_row(ui, "Kekuatan cat", brush_strength, 0.02..=1.0);
    }
    Mode::Object => {
        ui.horizontal_wrapped(|ui| {
            ui.label("Gizmo:");
            ui.selectable_value(gizmo_mode, GizmoMode::Move, "Geser");
            ui.selectable_value(gizmo_mode, GizmoMode::Rotate, "Putar");
            ui.selectable_value(gizmo_mode, GizmoMode::Scale, "Skala");
            ui.label("seret panah sumbu di viewport");
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("Tegakkan (Putar X -90°)")
                .on_hover_text(
                    "Untuk model impor Z-up yang masuk rebahan (mis. AssetStudio)",
                )
                .clicked()
            {
                history.push(scene);
                let obj = scene.active_mut();
                obj.rotation[0] = upright_rotation_x(obj.rotation[0]);
                changed = true;
                *status =
                    "Objek ditegakkan (rotasi X -90°). Undo bila arahnya salah.".into();
            }
            ui.label("satu jari orbit · dua jari pan/zoom · tap = pilih objek");
        });
        // Salin nilai dulu: history.push harus sebelum scene berubah.
        let obj = &scene.objects[scene.active];
        let (mut pos, mut rot_deg, mut scale) = (
            obj.position,
            [
                obj.rotation[0].to_degrees(),
                obj.rotation[1].to_degrees(),
                obj.rotation[2].to_degrees(),
            ],
            obj.scale,
        );
        let mut drag_started = false;
        let mut edited = false;
        // Satu slider per baris (Geser X, Geser Y, ...): tiga
        // slider sebaris tidak muat di layar portrait sempit.
        for (label, values, range) in [
            ("Geser", &mut pos, -3.0..=3.0),
            ("Putar°", &mut rot_deg, -180.0..=180.0),
            ("Skala", &mut scale, 0.1..=3.0),
        ] {
            for (i, axis) in ["X", "Y", "Z"].iter().enumerate() {
                let r = slider_row(
                    ui,
                    &format!("{label} {axis}"),
                    &mut values[i],
                    range.clone(),
                );
                drag_started |= r.drag_started();
                edited |= r.changed();
            }
        }
        if drag_started {
            history.push(scene);
        }
        if edited {
            let obj = scene.active_mut();
            obj.position = pos;
            obj.rotation = [
                rot_deg[0].to_radians(),
                rot_deg[1].to_radians(),
                rot_deg[2].to_radians(),
            ];
            obj.scale = scale;
            changed = true;
        }
    }
    Mode::Pose => {
        // Rigging sederhana: daftar tulang + slider rotasi
        // tulang aktif. Tanpa rig, tawarkan Rig Otomatis.
        if scene.rig.is_none() {
            ui.horizontal_wrapped(|ui| {
                ui.label("Belum ada rig.");
                if ui.button("Rig Otomatis").clicked() {
                    let before = scene.clone();
                    if scene.rig_active_auto() {
                        history.push(&before);
                        *active_bone = 0;
                        changed = true;
                        *status =
                            "Rig Otomatis dibuat untuk objek aktif. Pilih tulang, putar slidernya.".into();
                    } else {
                        *status = "Rig Otomatis gagal: objek aktif kosong.".into();
                    }
                }
            });
        } else {
            let bone_count = scene.rig.as_ref().unwrap().bones.len();
            if *active_bone >= bone_count {
                *active_bone = 0;
            }
            ui.horizontal_wrapped(|ui| {
                ui.label("Tulang:");
                for i in 0..bone_count {
                    let name = scene.rig.as_ref().unwrap().bones[i].name.clone();
                    if ui.selectable_label(i == *active_bone, name).clicked() {
                        *active_bone = i;
                    }
                }
            });
            let bone = *active_bone;
            let mut rot_deg = {
                let r = scene.rig.as_ref().unwrap().bones[bone].pose_rotation;
                [r[0].to_degrees(), r[1].to_degrees(), r[2].to_degrees()]
            };
            let mut drag_started = false;
            let mut edited = false;
            for (i, axis) in ["X", "Y", "Z"].iter().enumerate() {
                let r = slider_row(
                    ui,
                    &format!("Putar° {axis}"),
                    &mut rot_deg[i],
                    -180.0..=180.0,
                );
                drag_started |= r.drag_started();
                edited |= r.changed();
            }
            if drag_started {
                history.push(scene);
            }
            if edited {
                let rotation = [
                    rot_deg[0].to_radians(),
                    rot_deg[1].to_radians(),
                    rot_deg[2].to_radians(),
                ];
                if scene.set_bone_pose(bone, rotation) {
                    changed = true;
                } else {
                    *status =
                        "Pose gagal: rig tidak konsisten, buat Rig Otomatis lagi.".into();
                }
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("Reset Pose").clicked() {
                    let before = scene.clone();
                    if scene.reset_pose() {
                        history.push(&before);
                        changed = true;
                        *status = "Pose di-reset ke bind.".into();
                    }
                }
                if ui.button("Rig Otomatis").clicked() {
                    let before = scene.clone();
                    if scene.rig_active_auto() {
                        history.push(&before);
                        *active_bone = 0;
                        changed = true;
                        *status =
                            "Rig Otomatis dibuat ulang untuk objek aktif.".into();
                    } else {
                        *status = "Rig Otomatis gagal: objek aktif kosong.".into();
                    }
                }
                ui.label("satu jari orbit; garis kuning = tulang");
            });
            // Timeline animasi keyframe: slider frame, rekam/
            // hapus keyframe pose saat ini, play 24 fps, loop,
            // preset Jalan di tempat.
            let duration = scene
                .animation
                .as_ref()
                .map(|a| a.duration_frames)
                .unwrap_or(60) as f32;
            if *anim_frame > duration {
                *anim_frame = duration;
            }
            {
                let r = slider_row(ui, "Animasi frame", anim_frame, 0.0..=duration);
                if r.changed() {
                    // Frame selalu bilangan bulat (pengganti step_by).
                    *anim_frame = anim_frame.round();
                    *anim_playing = false;
                    if scene.animation.is_some()
                        && scene.apply_animation(*anim_frame)
                    {
                        changed = true;
                    }
                }
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("Rekam Keyframe").clicked() {
                    let before = scene.clone();
                    if scene.record_keyframe(anim_frame.round() as u32) {
                        history.push(&before);
                        changed = true;
                        *status = format!(
                            "Keyframe direkam di frame {}.",
                            anim_frame.round() as u32
                        );
                    } else {
                        *status = "Rekam gagal: belum ada rig.".into();
                    }
                }
                if ui.button("Hapus Keyframe").clicked() {
                    let before = scene.clone();
                    if scene.delete_keyframe(anim_frame.round() as u32) {
                        history.push(&before);
                        changed = true;
                        *status = format!(
                            "Keyframe frame {} dihapus.",
                            anim_frame.round() as u32
                        );
                    } else {
                        *status = "Tidak ada keyframe di frame ini.".into();
                    }
                }
                let play_label = if *anim_playing { "Pause" } else { "Play" };
                if ui.button(play_label).clicked() {
                    if scene.animation.is_some() {
                        *anim_playing = !*anim_playing;
                        *status = if *anim_playing {
                            "Animasi diputar 24 fps.".into()
                        } else {
                            "Animasi dijeda.".into()
                        };
                    } else {
                        *status =
                            "Belum ada animasi: rekam keyframe atau preset Jalan dulu."
                                .into();
                    }
                }
                let mut looping = scene
                    .animation
                    .as_ref()
                    .map(|a| a.looping)
                    .unwrap_or(true);
                if ui
                    .add_enabled(
                        scene.animation.is_some(),
                        egui::Checkbox::new(&mut looping, "Loop"),
                    )
                    .changed()
                {
                    if let Some(animation) = &mut scene.animation {
                        animation.looping = looping;
                    }
                    changed = true;
                }
                if ui.button("Preset Jalan").clicked() {
                    let before = scene.clone();
                    if scene.preset_walk() {
                        history.push(&before);
                        *anim_frame = 0.0;
                        *anim_playing = true;
                        changed = true;
                        *status =
                            "Preset Jalan di tempat: 48 frame looping, langsung diputar."
                                .into();
                    } else {
                        *status =
                            "Preset Jalan gagal: perlu rig karakter/Rig Otomatis."
                                .into();
                    }
                }
            });
            if let Some(animation) = &scene.animation {
                let frames: Vec<String> = animation
                    .keyframe_frames()
                    .iter()
                    .map(|f| f.to_string())
                    .collect();
                ui.label(format!(
                    "Keyframe: {} (durasi {} frame)",
                    if frames.is_empty() {
                        "-".into()
                    } else {
                        frames.join(", ")
                    },
                    animation.duration_frames
                ));
            }
        }
    }
    Mode::Render => {
        // Render ringan + compositing: preset, latar, cahaya
        // 3 titik, bayangan blob, grading. Grid disembunyikan
        // di mode ini; satu jari orbit untuk membingkai hasil.
        ui.horizontal_wrapped(|ui| {
            ui.label("Preset:");
            if ui.button("Studio").clicked() {
                *render = RenderSettings::studio();
            }
            if ui.button("Outdoor").clicked() {
                *render = RenderSettings::outdoor();
            }
            if ui.button("Malam").clicked() {
                *render = RenderSettings::night();
            }
            if ui.button("Ekspor PNG").clicked() {
                *export_png = true;
                *status = "Merender PNG…".into();
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Latar:");
            ui.selectable_value(&mut render.background, RenderBackground::Dark, "Gelap");
            ui.selectable_value(&mut render.background, RenderBackground::Light, "Terang");
            ui.selectable_value(
                &mut render.background,
                RenderBackground::Gradient,
                "Gradien",
            );
            ui.label("satu jari orbit; hasil tanpa grid/panel");
        });
        slider_row(ui, "Cahaya key", &mut render.key, 0.0..=2.0);
        slider_row(ui, "Cahaya fill", &mut render.fill, 0.0..=1.5);
        slider_row(ui, "Cahaya rim", &mut render.rim, 0.0..=2.0);
        slider_row(ui, "Bayangan lantai", &mut render.shadow, 0.0..=1.0);
        slider_row(ui, "Exposure", &mut render.exposure, 0.3..=2.0);
        slider_row(ui, "Kontras", &mut render.contrast, 0.5..=1.8);
        slider_row(ui, "Saturasi", &mut render.saturation, 0.0..=2.0);
        slider_row(ui, "Vignette", &mut render.vignette, 0.0..=1.0);
    }
}
    changed
}

/// Baris alat header: mode transform (Geser/Putar/Skala ala G/R/S
/// Blender), pandangan cepat (Depan/Sisi/Atas/Persp), Undo.
/// Dipakai sebagai baris kedua header portrait dan lanjutan baris
/// tunggal header landscape. Label dipendekkan ("Sisi", bukan
/// "Samping") supaya baris ini muat utuh di lebar portrait 393dp
/// tanpa scroll horizontal (v1.4.1). Di portrait v1.4.1 Undo masih
/// terpotong kanan ("U") di 393dp, jadi v1.4.2 portrait memakai
/// mode kompak: tanpa separator, padding/spacing rapat.
/// Perkiraan lebar baris alat header (dp) untuk test layout:
/// lebar teks ~7,5dp/karakter pada font tombol 13, padding tombol,
/// spacing antar tombol, dan separator (landscape saja).
#[cfg(test)]
fn header_tools_estimated_width(compact: bool) -> f32 {
    const LABELS: [&str; 8] = [
        "Geser", "Putar", "Skala", "Depan", "Sisi", "Atas", "Persp", "Undo",
    ];
    let text: f32 = LABELS.iter().map(|l| l.len() as f32 * 7.5).sum();
    let (padding, spacing, separators) = if compact {
        (3.0, 1.0, 0.0)
    } else {
        (5.0, 2.0, 2.0 * 8.0)
    };
    text + LABELS.len() as f32 * 2.0 * padding
        + (LABELS.len() - 1) as f32 * spacing
        + separators
}

#[allow(clippy::too_many_arguments)]
fn header_tools(
    ui: &mut egui::Ui,
    scene: &mut Scene,
    history: &mut History,
    gizmo_mode: &mut GizmoMode,
    yaw: &mut f32,
    pitch: &mut f32,
    distance: &mut f32,
    target: &mut Vec3,
    status: &mut String,
    changed: &mut bool,
    compact: bool,
) {
    if compact {
        ui.spacing_mut().button_padding = egui::vec2(3.0, 4.0);
        ui.spacing_mut().item_spacing = egui::vec2(1.0, 2.0);
    }
    ui.selectable_value(gizmo_mode, GizmoMode::Move, "Geser");
    ui.selectable_value(gizmo_mode, GizmoMode::Rotate, "Putar");
    ui.selectable_value(gizmo_mode, GizmoMode::Scale, "Skala");
    if !compact {
        ui.separator();
    }
    for (preset, label) in [
        (ViewPreset::Front, "Depan"),
        (ViewPreset::Side, "Sisi"),
        (ViewPreset::Top, "Atas"),
        (ViewPreset::Perspective, "Persp"),
    ] {
        if ui.button(label).clicked() {
            let (y, p, d, t) = view_preset(preset);
            *yaw = y;
            *pitch = p;
            *distance = d;
            *target = t;
            *status = format!("Pandangan {label}.");
        }
    }
    if !compact {
        ui.separator();
    }
    if ui.button("Undo").clicked() {
        if history.undo(scene) {
            *changed = true;
            *status = "Undo.".into();
        } else {
            *status = "Tidak ada yang bisa di-undo.".into();
        }
    }
}

fn ui(
    ctx: &egui::Context,
    scene: &mut Scene,
    history: &mut History,
    mode: &mut Mode,
    brush: &mut Brush,
    brush_radius: &mut f32,
    brush_strength: &mut f32,
    symmetry_x: &mut bool,
    mask_mode: &mut bool,
    paint_color: &mut Vec3,
    material: &mut MaterialView,
    render: &mut RenderSettings,
    export_png: &mut bool,
    slot: &mut usize,
    gizmo_mode: &mut GizmoMode,
    gizmo: Option<[((f32, f32), (f32, f32)); 3]>,
    gizmo_rings: &[Option<Vec<(f32, f32)>>; 3],
    gizmo_axis: Option<usize>,
    active_bone: &mut usize,
    anim_frame: &mut f32,
    anim_playing: &mut bool,
    bone_segments: &[Option<((f32, f32), (f32, f32))>],
    status: &mut String,
    panel_bottom_open: &mut bool,
    file_open: &mut bool,
    yaw: &mut f32,
    pitch: &mut f32,
    distance: &mut f32,
    target: &mut Vec3,
    mcp_enabled: bool,
    mcp_running: bool,
    mcp_token: &Arc<std::sync::RwLock<String>>,
    mcp_status: &str,
) -> (bool, egui::Rect, McpAction) {
    let mut changed = false;
    let mut mcp_action = McpAction::None;
    // v1.4 ala Blender: layout mengikuti orientasi sistem.
    // Landscape = toolbar kiri + Properties kanan; portrait = panel
    // bawah seperti v1.2/v1.3. panel_bottom_open dipakai bersama
    // sebagai "Properties terbuka" di kedua orientasi.
    let screen = ctx.screen_rect();
    let layout = ui_layout(screen.width(), screen.height(), *panel_bottom_open);
    let landscape = layout.orientation == Orientation::Landscape;
    ctx.style_mut(|style| {
        style.spacing.interact_size = egui::vec2(36.0, 36.0);
        style.spacing.button_padding = egui::vec2(6.0, 4.0);
        style.spacing.item_spacing = egui::vec2(4.0, 4.0);
        style.text_styles.insert(
            egui::TextStyle::Body,
            egui::FontId::proportional(13.0),
        );
        style.text_styles.insert(
            egui::TextStyle::Button,
            egui::FontId::proportional(13.0),
        );
        style.text_styles.insert(
            egui::TextStyle::Small,
            egui::FontId::proportional(11.0),
        );
        // Tema gelap ala Blender: panel abu gelap, aksen oranye untuk
        // elemen aktif/terpilih.
        let v = &mut style.visuals;
        v.dark_mode = true;
        v.panel_fill = egui::Color32::from_rgb(35, 35, 35);
        v.window_fill = egui::Color32::from_rgb(40, 40, 40);
        v.extreme_bg_color = egui::Color32::from_rgb(26, 26, 26);
        v.selection.bg_fill = egui::Color32::from_rgb(232, 119, 34);
        v.selection.stroke.color = egui::Color32::WHITE;
        v.widgets.active.bg_fill = egui::Color32::from_rgb(232, 119, 34);
        v.widgets.hovered.bg_fill = egui::Color32::from_rgb(80, 80, 80);
        v.widgets.inactive.bg_fill = egui::Color32::from_rgb(56, 56, 56);
    });
    // Header atas ala Blender. Portrait (v1.4.1): DUA baris tanpa
    // scroll horizontal — baris 1 File + mode, baris 2 transform +
    // pandangan + Undo, lalu status. Dulu satu baris di dalam
    // ScrollArea horizontal: di lebar 393dp "Render" terpotong jadi
    // "Ren" dan tombol transform/pandangan tidak terlihat sama
    // sekali (temuan screenshot emulator v1.4). Landscape: satu
    // baris File + alat, mode di toolbar kiri.
    egui::TopBottomPanel::top("atas")
        .resizable(false)
        .max_height(layout.header_max)
        .show(ctx, |ui| {
            // Baris header kompak: target sentuh 32dp, jarak rapat,
            // supaya dua baris + inset + status muat di anggaran
            // header portrait (panel_layout top_max ~132dp).
            ui.spacing_mut().interact_size = egui::vec2(32.0, 32.0);
            ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
            ui.spacing_mut().button_padding = egui::vec2(5.0, 4.0);
            // Inset aman status bar Android (~28dp) hanya di portrait;
            // di landscape status bar biasanya di sisi, header tipis.
            if !landscape {
                ui.add_space(28.0);
            }
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(*file_open, "File")
                    .on_hover_text("Ekspor, impor, slot proyek")
                    .clicked()
                {
                    *file_open = !*file_open;
                }
                if landscape {
                    ui.separator();
                    header_tools(
                        ui,
                        scene,
                        history,
                        gizmo_mode,
                        yaw,
                        pitch,
                        distance,
                        target,
                        status,
                        &mut changed,
                        false,
                    );
                } else {
                    ui.separator();
                    ui.selectable_value(mode, Mode::Object, "Objek");
                    ui.selectable_value(mode, Mode::Sculpt, "Sculpt");
                    ui.selectable_value(mode, Mode::Paint, "Paint");
                    // "Pose", bukan "Pose/Animasi": label panjang
                    // mendorong "Render" keluar layar portrait.
                    ui.selectable_value(mode, Mode::Pose, "Pose");
                    ui.selectable_value(mode, Mode::Render, "Render");
                }
            });
            if !landscape {
                ui.horizontal(|ui| {
                    header_tools(
                        ui,
                        scene,
                        history,
                        gizmo_mode,
                        yaw,
                        pitch,
                        distance,
                        target,
                        status,
                        &mut changed,
                        true,
                    );
                });
                ui.add(
                    egui::Label::new(egui::RichText::new(&*status).small()).truncate(),
                );
            }
        });
    // Toolbar vertikal kiri (landscape): mode sebagai tombol
    // ikon+label pendek ala toolbar Blender.
    if landscape {
        egui::SidePanel::left("toolbar")
            .resizable(false)
            .exact_width(layout.toolbar_width)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("toolbar-scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        // Label teks saja: glyph emoji berisiko
                        // tofu di font bawaan egui.
                        for (value, label) in [
                            (Mode::Object, "Objek"),
                            (Mode::Sculpt, "Sculpt"),
                            (Mode::Paint, "Paint"),
                            (Mode::Pose, "Pose"),
                            (Mode::Render, "Render"),
                        ] {
                            let text = label.to_string();
                            if ui
                                .add_sized(
                                    [layout.toolbar_width - 12.0, 52.0],
                                    egui::Button::new(text).selected(*mode == value),
                                )
                                .clicked()
                            {
                                *mode = value;
                            }
                        }
                    });
            });
    }


    // Menu File sebagai overlay melayang (v1.2): selalu terlihat utuh
    // saat dibuka, tombol besar >= 44dp, tidak tertutup panel mana pun.
    if *file_open {
        let menu_rect = file_menu_rect(ctx.screen_rect());
        egui::Window::new("File")
            .id(egui::Id::new("menu-file"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .movable(false)
            .order(egui::Order::Foreground)
            .fixed_pos(menu_rect.min)
            .fixed_size(menu_rect.size())
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("menu-file-scroll")
                    .max_height(menu_rect.height())
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.heading("File");
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .add_sized([72.0, 44.0], egui::Button::new("Tutup"))
                                        .clicked()
                                    {
                                        *file_open = false;
                                    }
                                },
                            );
                        });
                        ui.separator();
                        // Dua kolom tombol besar; lebar mengikuti jendela.
                        let col = (ui.available_width() - 4.0) / 2.0;
                        let big = |label: &str| {
                            egui::Button::new(egui::RichText::new(label).size(15.0))
                        };
                        ui.horizontal(|ui| {
                            if ui.add_sized([col, 48.0], big("Ekspor OBJ")).clicked() {
                                // Nama ekspor dipisah dari file impor
                                // (v1.3): dulu sama-sama taliat3d.obj
                                // sehingga hasil ekspor sendiri
                                // keimpor ulang tanpa sengaja.
                                *status = match write_file(
                                    "taliat3d-ekspor.obj",
                                    &taliat3d_core::export_obj(scene),
                                ) {
                                    Ok(p) => format!("OBJ tersimpan: {}", p.display()),
                                    Err(e) => format!("Ekspor gagal: {e}"),
                                };
                            }
                            if ui.add_sized([col, 48.0], big("Ekspor STL")).clicked() {
                                *status = match write_bytes(
                                    "taliat3d.stl",
                                    &taliat3d_core::export_stl(scene),
                                ) {
                                    Ok(p) => format!("STL tersimpan: {}", p.display()),
                                    Err(e) => format!("Ekspor STL gagal: {e}"),
                                };
                            }
                        });
                        ui.horizontal(|ui| {
                            if ui.add_sized([col, 48.0], big("Ekspor glTF")).clicked() {
                                *status = match write_file(
                                    "taliat3d.gltf",
                                    &taliat3d_core::export_gltf(scene),
                                ) {
                                    Ok(p) => format!("glTF tersimpan: {}", p.display()),
                                    Err(e) => format!("Ekspor glTF gagal: {e}"),
                                };
                            }
                            if ui.add_sized([col, 48.0], big("Impor OBJ")).clicked() {
                                // Android: pemilih file native SAF lewat
                                // lapisan Kotlin (penanda minta-impor).
                                // Desktop: fallback nama tetap di folder
                                // Downloads/Taliat3D.
                                #[cfg(target_os = "android")]
                                {
                                    *status = match request_import_picker() {
                                        Ok(()) => "Memilih file OBJ…".into(),
                                        Err(e) => format!("Impor gagal: {e}"),
                                    };
                                }
                                #[cfg(not(target_os = "android"))]
                                {
                                    *status = match read_file("taliat3d.obj") {
                                        Ok((path, text)) => {
                                            // Tekstur pendamping: PNG/JPG di
                                            // folder yang sama dengan OBJ.
                                            let mut textures = Vec::new();
                                            if let Some(dir) = path.parent() {
                                                if let Ok(entries) =
                                                    std::fs::read_dir(dir)
                                                {
                                                    for entry in entries.flatten() {
                                                        let name = entry
                                                            .file_name()
                                                            .to_string_lossy()
                                                            .to_string();
                                                        let lower =
                                                            name.to_lowercase();
                                                        if lower.ends_with(".png")
                                                            || lower.ends_with(".jpg")
                                                            || lower.ends_with(".jpeg")
                                                        {
                                                            if let Ok(bytes) =
                                                                std::fs::read(entry.path())
                                                            {
                                                                textures
                                                                    .push((name, bytes));
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                            let before = scene.clone();
                                            match import_with_textures(
                                                scene, &text, &textures,
                                            ) {
                                                Ok(summary) => {
                                                    history.push(&before);
                                                    changed = true;
                                                    format!(
                                                        "OBJ diimpor ({summary}): {}",
                                                        path.display()
                                                    )
                                                }
                                                Err(e) => {
                                                    format!("File OBJ rusak: {e}")
                                                }
                                            }
                                        }
                                        Err(e) => format!("Impor gagal: {e}"),
                                    };
                                }
                            }
                        });
                        ui.separator();
                        ui.label("Slot proyek:");
                        ui.horizontal(|ui| {
                            let slot_w = (ui.available_width() - 8.0) / 3.0;
                            for n in 1..=3 {
                                if ui
                                    .add_sized(
                                        [slot_w, 44.0],
                                        egui::Button::new(
                                            egui::RichText::new(n.to_string()).size(15.0),
                                        )
                                        .selected(*slot == n),
                                    )
                                    .clicked()
                                {
                                    *slot = n;
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            if ui.add_sized([col, 48.0], big("Simpan")).clicked() {
                                *status = match write_file(
                                    &project_file_name(*slot),
                                    &taliat3d_core::save_project(scene),
                                ) {
                                    Ok(p) => {
                                        format!("Slot {} tersimpan: {}", slot, p.display())
                                    }
                                    Err(e) => format!("Simpan slot {} gagal: {e}", slot),
                                };
                            }
                            if ui.add_sized([col, 48.0], big("Buka")).clicked() {
                                match read_file(&project_file_name(*slot)) {
                                    Ok((path, text)) => {
                                        match taliat3d_core::load_project(&text) {
                                            Ok(loaded) => {
                                                history.push(scene);
                                                *scene = loaded;
                                                *anim_playing = false;
                                                *anim_frame = 0.0;
                                                changed = true;
                                                *status = format!(
                                                    "Slot {} dibuka: {}",
                                                    slot,
                                                    path.display()
                                                );
                                            }
                                            Err(e) => {
                                                *status =
                                                    format!("File proyek rusak: {e}")
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        *status = format!("Buka slot {} gagal: {e}", slot)
                                    }
                                }
                            }
                        });
                        ui.separator();
                        // Server MCP tertanam (v1.6): AI (mis. Argenta
                        // via Tailscale) bisa membuat/mengubah bentuk
                        // di scene ini. Default mati; token wajib.
                        ui.heading("Server MCP");
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(
                                    "AI terhubung bisa membuat/mengubah bentuk 3D di scene ini, terlihat real-time. Peringatan: koneksi ini HTTP biasa, tidak terenkripsi — di Wi-Fi asing tokenmu bisa disadap orang lain di jaringan yang sama. Hanya nyalakan lewat Tailscale atau Wi-Fi tepercaya, dan matikan bila tidak dipakai.",
                                )
                                .small(),
                            )
                            .wrap(),
                        );
                        let toggle_label = if mcp_running {
                            "Server MCP: JALAN — tap untuk matikan"
                        } else if mcp_enabled {
                            "Server MCP: menyala tapi berhenti — tap untuk matikan"
                        } else {
                            "Server MCP: MATI — tap untuk nyalakan"
                        };
                        if ui
                            .add_sized(
                                [ui.available_width(), 48.0],
                                egui::Button::new(
                                    egui::RichText::new(toggle_label).size(15.0),
                                )
                                .selected(mcp_running),
                            )
                            .clicked()
                        {
                            mcp_action = if mcp_enabled {
                                McpAction::Stop
                            } else {
                                McpAction::Start
                            };
                        }
                        ui.add(
                            egui::Label::new(egui::RichText::new(mcp_status).small())
                                .wrap(),
                        );
                        ui.label("Token akses (wajib, jangan dibagikan):");
                        let token_text = mcp_token
                            .read()
                            .map(|t| t.clone())
                            .unwrap_or_default();
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&token_text).monospace().size(13.0),
                            )
                            .selectable(true)
                            .wrap(),
                        );
                        ui.horizontal(|ui| {
                            if ui.add_sized([col, 44.0], big("Salin token")).clicked() {
                                ui.ctx().copy_text(token_text.clone());
                                *status = "Token MCP tersalin.".into();
                            }
                            if ui
                                .add_sized([col, 44.0], big("Buat ulang token"))
                                .clicked()
                            {
                                mcp_action = McpAction::RegenerateToken;
                            }
                        });
                        ui.separator();
                        ui.add(
                            egui::Label::new(egui::RichText::new(&*status).small()).wrap(),
                        );
                    });
            });
    }

    if landscape {
        // Properties kanan yang bisa dilipat (ala Blender).
        egui::SidePanel::right("properties")
            .resizable(false)
            .exact_width(layout.properties_width)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let label = if *panel_bottom_open { "»" } else { "«" };
                    if ui
                        .add_sized([36.0, 36.0], egui::Button::new(label))
                        .on_hover_text("Lipat/buka Properties")
                        .clicked()
                    {
                        *panel_bottom_open = !*panel_bottom_open;
                    }
                    if *panel_bottom_open {
                        ui.heading("Properties");
                    }
                });
                if *panel_bottom_open {
                    egui::ScrollArea::vertical()
                        .id_salt("properties-scroll")
                        .auto_shrink([false, false])
                        .scroll_bar_visibility(
                            egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                        )
                        .show(ui, |ui| {
                            ui.set_max_width(ui.available_width());
                            changed |= properties_content(
                                ui,
                                scene,
                                history,
                                mode,
                                brush,
                                brush_radius,
                                brush_strength,
                                symmetry_x,
                                mask_mode,
                                paint_color,
                                material,
                                render,
                                export_png,
                                gizmo_mode,
                                active_bone,
                                anim_frame,
                                anim_playing,
                                status,
                            );
                            ui.add_space(16.0);
                        });
                }
            });
        // Status bar bawah tipis ala Blender.
        egui::TopBottomPanel::bottom("statusbar")
            .resizable(false)
            .exact_height(layout.bottom_max)
            .show(ctx, |ui| {
                let active_vertices = scene.objects[scene.active].mesh.vertices.len();
                let total_vertices: usize =
                    scene.objects.iter().map(|o| o.mesh.vertices.len()).sum();
                ui.horizontal(|ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(format!(
                                "{} · Vertex: {active_vertices} (total {total_vertices}) · {}",
                                scene.objects[scene.active].name, status
                            ))
                            .small(),
                        )
                        .truncate(),
                    );
                });
            });
    } else {
        egui::TopBottomPanel::bottom("bawah")
            .resizable(false)
            .max_height(layout.bottom_max)
            .show(ctx, |ui| {
                // Header lipat selalu tampil; isi panel di bawahnya
                // bisa disembunyikan dan digulir internal (maks 45%).
                ui.horizontal(|ui| {
                    let label = if *panel_bottom_open {
                        "Sembunyi"
                    } else {
                        "Tampil"
                    };
                    if ui.button(label).clicked() {
                        *panel_bottom_open = !*panel_bottom_open;
                    }
                    let active_vertices =
                        scene.objects[scene.active].mesh.vertices.len();
                    let total_vertices: usize =
                        scene.objects.iter().map(|o| o.mesh.vertices.len()).sum();
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(format!(
                                "{} · Vertex: {active_vertices} (total {total_vertices})",
                                scene.objects[scene.active].name
                            ))
                            .small(),
                        )
                        .truncate(),
                    );
                });
                if *panel_bottom_open {
                    egui::ScrollArea::vertical()
                        .id_salt("bawah-scroll")
                        .max_height(layout.bottom_scroll_max)
                        .auto_shrink([false, false])
                        .scroll_bar_visibility(
                            egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                        )
                        .show(ui, |ui| {
                            ui.set_max_width(ui.available_width());
                            changed |= properties_content(
                                ui,
                                scene,
                                history,
                                mode,
                                brush,
                                brush_radius,
                                brush_strength,
                                symmetry_x,
                                mask_mode,
                                paint_color,
                                material,
                                render,
                                export_png,
                                gizmo_mode,
                                active_bone,
                                anim_frame,
                                anim_playing,
                                status,
                            );
                            // Inset aman gesture bar Android.
                            ui.add_space(16.0);
                        });
                }
            });
    }

    // Area tersisa di antara panel = viewport; gizmo/tulang di-clip ke sini.
    let viewport = ctx.available_rect();
    if let Some(segments) = gizmo.filter(|segments| {
        // Hanya gambar bila pusat gizmo di area viewport, bukan panel.
        point_in_viewport(segments[0].0, viewport, ctx.pixels_per_point())
    }) {
        // Segmen dalam piksel fisik; painter egui memakai points.
        let ppp = ctx.pixels_per_point();
        let painter = ctx
            .layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("gizmo"),
            ))
            .with_clip_rect(viewport);
        let colors = [
            egui::Color32::from_rgb(230, 64, 64),  // X merah
            egui::Color32::from_rgb(77, 230, 77),  // Y hijau
            egui::Color32::from_rgb(77, 115, 242), // Z biru
        ];
        // Ring putar (mode Putar): lingkaran tiap sumbu, sumbu aktif
        // lebih tebal/terang. Visual saja, picking tetap panah.
        for (axis, ring) in gizmo_rings.iter().enumerate() {
            if let Some(points) = ring {
                let active = gizmo_axis == Some(axis);
                let width = if active { 3.5_f32 } else { 1.5_f32 };
                let color = if active {
                    colors[axis]
                } else {
                    colors[axis].gamma_multiply(0.45)
                };
                for pair in points.windows(2) {
                    painter.line_segment(
                        [
                            egui::pos2(pair[0].0 / ppp, pair[0].1 / ppp),
                            egui::pos2(pair[1].0 / ppp, pair[1].1 / ppp),
                        ],
                        egui::Stroke::new(width, color),
                    );
                }
            }
        }
        for (axis, (&(a, b), color)) in segments.iter().zip(colors).enumerate() {
            let active = gizmo_axis == Some(axis);
            let a = egui::pos2(a.0 / ppp, a.1 / ppp);
            let b = egui::pos2(b.0 / ppp, b.1 / ppp);
            let dir = (b - a).normalized();
            let perp = egui::vec2(-dir.y, dir.x);
            if active {
                // Penanda sumbu aktif: garis putih tebal di belakang panah
                // + label huruf sumbu di ujungnya.
                painter.line_segment([a, b], egui::Stroke::new(7.0_f32, egui::Color32::WHITE));
                painter.text(
                    b + dir * 16.0,
                    egui::Align2::CENTER_CENTER,
                    ["X", "Y", "Z"][axis],
                    egui::FontId::proportional(18.0),
                    egui::Color32::WHITE,
                );
            }
            let width = if active { 4.5_f32 } else { 3.0_f32 };
            painter.line_segment([a, b], egui::Stroke::new(width, color));
            // Kepala panah: dua garis pendek dari ujung.
            for side in [1.0, -1.0] {
                painter.line_segment(
                    [b, b - dir * 14.0 + perp * 7.0 * side],
                    egui::Stroke::new(width, color),
                );
            }
            painter.circle_filled(b, if active { 7.0 } else { 5.0 }, color);
        }
        let c = segments[0].0;
        painter.circle_filled(egui::pos2(c.0 / ppp, c.1 / ppp), 5.0, egui::Color32::WHITE);
    }
    if !bone_segments.is_empty() {
        // Tulang mode Pose: garis kuning head->tail, tulang aktif
        // putih lebih tebal + label namanya di head.
        let ppp = ctx.pixels_per_point();
        let painter = ctx
            .layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("tulang"),
            ))
            .with_clip_rect(viewport);
        for (i, segment) in bone_segments.iter().enumerate() {
            let Some((a, b)) = segment else { continue };
            if !point_in_viewport(*a, viewport, ppp) {
                continue;
            }
            let a = egui::pos2(a.0 / ppp, a.1 / ppp);
            let b = egui::pos2(b.0 / ppp, b.1 / ppp);
            let active = i == *active_bone;
            if active {
                painter.line_segment([a, b], egui::Stroke::new(7.0_f32, egui::Color32::WHITE));
                if let Some(rig) = &scene.rig {
                    if let Some(bone) = rig.bones.get(i) {
                        painter.text(
                            a + egui::vec2(0.0, -18.0),
                            egui::Align2::CENTER_CENTER,
                            &bone.name,
                            egui::FontId::proportional(16.0),
                            egui::Color32::WHITE,
                        );
                    }
                }
            }
            let color = if active {
                egui::Color32::from_rgb(255, 190, 40)
            } else {
                egui::Color32::from_rgb(230, 200, 90)
            };
            painter.line_segment(
                [a, b],
                egui::Stroke::new(if active { 4.0_f32 } else { 2.5_f32 }, color),
            );
            painter.circle_filled(a, if active { 6.0 } else { 4.0 }, color);
            painter.circle_filled(b, 3.5, color);
        }
    }
    (changed, viewport, mcp_action)
}

impl App {
    fn render(&mut self) {
        self.check_mcp_marker();
        self.drain_mcp();
        let App {
            gfx,
            scene,
            history,
            mode,
            brush,
            brush_radius,
            brush_strength,
            symmetry_x,
            mask_mode,
            paint_color,
            material,
            render,
            export_png,
            slot,
            panel_bottom_open,
            file_open,
            viewport_rect,
            gizmo_mode,
            gizmo_axis,
            active_bone,
            anim_frame,
            anim_playing,
            anim_last,
            status,
            dirty,
            yaw,
            pitch,
            distance,
            target,
            autosave_pending,
            last_autosave,
            first_frame_logged,
            mcp_enabled,
            mcp_server,
            mcp_token,
            mcp_cmd_tx,
            mcp_status,
            ..
        } = self;
        let Some(gfx) = gfx.as_mut() else { return };
        if *dirty || gfx.objects.len() != scene.objects.len() {
            gfx.rebuild_objects(scene);
            *dirty = false;
        }

        let vp = view_projection(*yaw, *pitch, *distance, *target, gfx.config.width, gfx.config.height);
        let gizmo = if *mode == Mode::Object {
            gizmo_segments(
                vp,
                scene.objects[scene.active].position,
                gfx.config.width,
                gfx.config.height,
            )
        } else {
            None
        };
        // Ring putar hanya di mode Putar supaya viewport tidak ramai.
        let gizmo_rings: [Option<Vec<(f32, f32)>>; 3] =
            if *mode == Mode::Object && *gizmo_mode == GizmoMode::Rotate {
                let center = scene.objects[scene.active].position;
                [0, 1, 2].map(|axis| {
                    gizmo_ring_points(vp, center, axis, gfx.config.width, gfx.config.height)
                })
            } else {
                [None, None, None]
            };
        // Segmen tulang ter-pose untuk digambar di mode Pose.
        let bone_segments: Vec<Option<((f32, f32), (f32, f32))>> =
            if *mode == Mode::Pose {
                match &scene.rig {
                    Some(rig) => rig
                        .posed_segments()
                        .iter()
                        .map(|&(head, tail)| {
                            Some((
                                project_to_screen(vp, head, gfx.config.width, gfx.config.height)?,
                                project_to_screen(vp, tail, gfx.config.width, gfx.config.height)?,
                            ))
                        })
                        .collect(),
                    None => Vec::new(),
                }
            } else {
                Vec::new()
            };
        // Playback animasi waktu nyata 24 fps: frame maju sesuai
        // waktu berlalu, pose di-sample + skinning tiap render.
        if *anim_playing {
            let now = std::time::Instant::now();
            let dt = anim_last
                .map(|t| now.duration_since(t).as_secs_f32())
                .unwrap_or(0.0)
                .min(0.25);
            *anim_last = Some(now);
            if let Some(animation) = &scene.animation {
                let duration = animation.duration_frames as f32;
                *anim_frame += dt * 24.0;
                if *anim_frame >= duration {
                    if animation.looping {
                        *anim_frame %= duration.max(1.0);
                    } else {
                        *anim_frame = duration;
                        *anim_playing = false;
                    }
                }
                if scene.apply_animation(*anim_frame) {
                    *dirty = true;
                }
            } else {
                *anim_playing = false;
            }
        } else {
            *anim_last = None;
        }
        // Hasil pemilih file SAF (Kotlin) dicek tiap frame; penanda
        // sudah dihapus take_import_pick sebelum diproses di sini.
        match take_import_pick() {
            Some(ImportPick::Picked { obj, textures }) => {
                match obj {
                    Some((file_name, text)) => {
                        let before = scene.clone();
                        match import_with_textures(scene, &text, &textures) {
                            Ok(summary) => {
                                history.push(&before);
                                *dirty = true;
                                *autosave_pending = true;
                                log(&format!("impor selesai: {file_name}: {summary}"));
                                *status = format!("OBJ {file_name} diimpor: {summary}. Bila rebahan: mode Objek > Tegakkan.");
                            }
                            Err(e) => *status = format!("File {file_name} rusak: {e}"),
                        }
                    }
                    None if !textures.is_empty() => {
                        // Hanya gambar dipilih: pasang ke objek aktif
                        // (yang paling cocok namanya, atau yang pertama).
                        let active_name = scene.objects[scene.active].name.clone();
                        let texture_names: Vec<String> =
                            textures.iter().map(|(n, _)| n.clone()).collect();
                        let (assignment, _) =
                            match_textures(&[active_name], &texture_names);
                        let ti = assignment[0].unwrap_or(0);
                        let (name, bytes) = &textures[ti];
                        match prepare_texture(name, bytes.clone()) {
                            Ok(texture) => {
                                history.push(scene);
                                scene.objects[scene.active].texture = Some(texture);
                                *dirty = true;
                                *autosave_pending = true;
                                *status = format!(
                                    "Tekstur {name} dipasang ke {}.",
                                    scene.objects[scene.active].name
                                );
                            }
                            Err(e) => *status = e,
                        }
                    }
                    None => *status = "Tidak ada file yang dipilih.".into(),
                }
            }
            Some(ImportPick::Cancelled) => {
                *status = "Impor OBJ dibatalkan.".into();
            }
            None => {}
        }
        let raw_input = gfx.egui_state.take_egui_input(&gfx.window);
        let mut mcp_action = McpAction::None;
        let mcp_running = mcp_server.is_some();
        let full_output = gfx.egui_ctx.run(raw_input, |ctx| {
            let (ui_changed, viewport, action) = ui(
                ctx,
                scene,
                history,
                mode,
                brush,
                brush_radius,
                brush_strength,
                symmetry_x,
                mask_mode,
                paint_color,
                material,
                render,
                export_png,
                slot,
                gizmo_mode,
                gizmo,
                &gizmo_rings,
                *gizmo_axis,
                active_bone,
                anim_frame,
                anim_playing,
                &bone_segments,
                status,
                panel_bottom_open,
                file_open,
                yaw,
                pitch,
                distance,
                target,
                *mcp_enabled,
                mcp_running,
                mcp_token,
                mcp_status,
            );
            mcp_action = action;
            *viewport_rect = Some(viewport);
            if ui_changed {
                *dirty = true;
                *autosave_pending = true;
            }
        });
        match mcp_action {
            McpAction::Start => {
                *mcp_enabled = true;
                start_mcp_server(mcp_server, mcp_token, mcp_cmd_tx, mcp_status, mcp_enabled);
            }
            McpAction::Stop => {
                *mcp_enabled = false;
                if let Some(server) = mcp_server.take() {
                    server.stop();
                    log("server MCP mati");
                }
                *mcp_status =
                    "Mati. Nyalakan hanya di jaringan tepercaya / Tailscale.".into();
            }
            McpAction::RegenerateToken => {
                if let Ok(mut guard) = mcp_token.write() {
                    *guard = mcp::generate_token();
                }
                *status = "Token MCP baru dibuat; token lama tidak berlaku.".into();
            }
            McpAction::None => {}
        }
        // Autosave perubahan UI/transform, maksimal sekali per 3 detik.
        if *autosave_pending
            && last_autosave
                .is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(3))
        {
            save_draft(scene);
            *autosave_pending = false;
            *last_autosave = Some(std::time::Instant::now());
        }
        gfx.egui_state
            .handle_platform_output(&gfx.window, full_output.platform_output);
        if *dirty {
            gfx.rebuild_objects(scene);
            *dirty = false;
        }
        let paint_jobs = gfx
            .egui_ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [gfx.config.width, gfx.config.height],
            pixels_per_point: full_output.pixels_per_point,
        };
        for (id, delta) in &full_output.textures_delta.set {
            gfx.egui_renderer
                .update_texture(&gfx.device, &gfx.queue, *id, delta);
        }
        for id in &full_output.textures_delta.free {
            gfx.egui_renderer.free_texture(id);
        }

        let frame = match gfx.surface.get_current_texture() {
            Ok(frame) => frame,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                let (w, h) = (gfx.config.width, gfx.config.height);
                gfx.resize(w, h);
                return;
            }
            Err(_) => return,
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        // Uniform kamera + objek (vp dihitung sebelum UI untuk gizmo).
        let in_render = *mode == Mode::Render;
        let settings = in_render.then_some(&*render);
        gfx.queue.write_buffer(
            &gfx.grid_uniform,
            0,
            bytemuck::bytes_of(&Uniform::base(
                vp,
                IDENTITY,
                [1.0; 4],
                [0.35, 0.65, 0.05, 8.0],
                [0.0, 0.0, 5.0, 1.0],
            )),
        );
        // Latar: di luar mode Render warna viewport lama; di Render
        // mengikuti pilihan latar + grading yang sama dengan mesh.
        let mut bg_uniform = Uniform::base(
            IDENTITY,
            IDENTITY,
            [1.0; 4],
            [0.35, 0.65, 0.05, 8.0],
            [0.0, 0.0, 5.0, 1.0],
        );
        if let Some(settings) = settings {
            settings.apply(&mut bg_uniform, gfx.config.width, gfx.config.height);
        }
        gfx.queue
            .write_buffer(&gfx.bg_uniform, 0, bytemuck::bytes_of(&bg_uniform));
        let eye = [
            target[0] + *distance * pitch.cos() * yaw.sin(),
            target[1] + *distance * pitch.sin(),
            target[2] + *distance * pitch.cos() * yaw.cos(),
        ];
        for (i, (obj, buffers)) in scene.objects.iter().zip(&gfx.objects).enumerate() {
            let uniform = object_uniform(
                vp,
                obj,
                i == scene.active,
                eye,
                *material,
                settings,
                gfx.config.width,
                gfx.config.height,
            );
            gfx.queue
                .write_buffer(&buffers.uniform, 0, bytemuck::bytes_of(&uniform));
        }
        // Bayangan blob mode Render di dasar scene.
        let shadow_count = if in_render && render.shadow > 0.0 {
            match scene_bounds(scene) {
                Some(bounds) => {
                    let vertices = shadow_vertices(bounds);
                    gfx.queue.write_buffer(
                        &gfx.shadow_vertices,
                        0,
                        bytemuck::cast_slice(&vertices),
                    );
                    let mut uniform = Uniform::base(
                        vp,
                        IDENTITY,
                        [0.0, 0.0, 0.0, render.shadow * 0.55],
                        [0.35, 0.65, 0.05, 8.0],
                        [eye[0], eye[1], eye[2], 1.0],
                    );
                    render.apply(&mut uniform, gfx.config.width, gfx.config.height);
                    // fs_shadow tidak memakai grading; tint.a harus utuh.
                    uniform.tint[3] = render.shadow * 0.55;
                    gfx.queue.write_buffer(
                        &gfx.shadow_uniform,
                        0,
                        bytemuck::bytes_of(&uniform),
                    );
                    vertices.len() as u32
                }
                None => 0,
            }
        } else {
            0
        };

        let mut encoder = gfx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        let mut egui_cmds = gfx.egui_renderer.update_buffers(
            &gfx.device,
            &gfx.queue,
            &mut encoder,
            &paint_jobs,
            &screen,
        );
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.08,
                            g: 0.09,
                            b: 0.11,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &gfx.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            // Latar dulu (gradien/solid), grid hanya di luar Render.
            pass.set_pipeline(&gfx.bg_pipeline);
            pass.set_bind_group(0, &gfx.bg_bind_group, &[]);
            pass.draw(0..3, 0..1);
            if !in_render {
                pass.set_pipeline(&gfx.line_pipeline);
                pass.set_bind_group(0, &gfx.grid_bind_group, &[]);
                pass.set_vertex_buffer(0, gfx.grid_vertices.slice(..));
                pass.draw(0..gfx.grid_count, 0..1);
            }
            if shadow_count > 0 {
                pass.set_pipeline(&gfx.shadow_pipeline);
                pass.set_bind_group(0, &gfx.shadow_bind_group, &[]);
                pass.set_vertex_buffer(0, gfx.shadow_vertices.slice(..));
                pass.draw(0..shadow_count, 0..1);
            }

            pass.set_pipeline(&gfx.mesh_pipeline);
            for buffers in &gfx.objects {
                pass.set_bind_group(0, &buffers.bind_group, &[]);
                pass.set_vertex_buffer(0, buffers.vertices.slice(..));
                pass.set_index_buffer(buffers.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..buffers.index_count, 0, 0..1);
            }

            gfx.egui_renderer
                .render(&mut pass.forget_lifetime(), &paint_jobs, &screen);
        }
        egui_cmds.push(encoder.finish());
        gfx.queue.submit(egui_cmds);
        frame.present();
        if !*first_frame_logged {
            *first_frame_logged = true;
            log("frame pertama tampil");
        }
        if *export_png {
            *export_png = false;
            *status = match gfx.render_png(scene, *yaw, *pitch, *distance, *target, *material, render) {
                Ok(png) => match write_bytes("taliat3d.png", &png) {
                    Ok(p) => format!(
                        "PNG tersimpan ({} KB): {}",
                        png.len() / 1024,
                        p.display()
                    ),
                    Err(e) => format!("Ekspor PNG gagal: {e}"),
                },
                Err(e) => format!("Render PNG gagal: {e}"),
            };
        }
        gfx.window.request_redraw();
    }
}

impl Gfx {
    /// Render scene offscreen (tanpa grid/panel) ke PNG RGBA.
    /// Ukuran mengikuti viewport, sisi terpanjang dibatasi 1280 px
    /// agar file stored-PNG tetap wajar di HP.
    fn render_png(
        &mut self,
        scene: &Scene,
        yaw: f32,
        pitch: f32,
        distance: f32,
        target: Vec3,
        material: MaterialView,
        settings: &RenderSettings,
    ) -> Result<Vec<u8>, String> {
        const MAX_EDGE: u32 = 1280;
        let (vw, vh) = (self.config.width.max(1), self.config.height.max(1));
        let scale = (MAX_EDGE as f32 / vw.max(vh) as f32).min(1.0);
        let width = ((vw as f32 * scale) as u32).max(1);
        let height = ((vh as f32 * scale) as u32).max(1);
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let color = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("png color"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let color_view = color.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_view = make_depth(&self.device, width, height);
        let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("taliat3d png"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline_layout =
            self.device
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: None,
                    bind_group_layouts: &[&self.uniform_layout],
                    push_constant_ranges: &[],
                });
        let (mesh_pipeline, _line, bg_pipeline, shadow_pipeline) =
            make_pipelines(&self.device, &pipeline_layout, &shader, format);

        let vp = view_projection(yaw, pitch, distance, target, width, height);
        let eye = [
            target[0] + distance * pitch.cos() * yaw.sin(),
            target[1] + distance * pitch.sin(),
            target[2] + distance * pitch.cos() * yaw.cos(),
        ];
        // Uniform latar + objek + bayangan khusus ukuran PNG.
        let mut bg = Uniform::base(IDENTITY, IDENTITY, [1.0; 4], [0.35, 0.65, 0.05, 8.0], [eye[0], eye[1], eye[2], 1.0]);
        settings.apply(&mut bg, width, height);
        self.queue
            .write_buffer(&self.bg_uniform, 0, bytemuck::bytes_of(&bg));
        for (obj, buffers) in scene.objects.iter().zip(&self.objects) {
            let uniform =
                object_uniform(vp, obj, false, eye, material, Some(settings), width, height);
            self.queue
                .write_buffer(&buffers.uniform, 0, bytemuck::bytes_of(&uniform));
        }
        let shadow_count = if settings.shadow > 0.0 {
            match scene_bounds(scene) {
                Some(bounds) => {
                    let vertices = shadow_vertices(bounds);
                    self.queue.write_buffer(
                        &self.shadow_vertices,
                        0,
                        bytemuck::cast_slice(&vertices),
                    );
                    let mut uniform = Uniform::base(
                        vp,
                        IDENTITY,
                        [0.0, 0.0, 0.0, settings.shadow * 0.55],
                        [0.35, 0.65, 0.05, 8.0],
                        [eye[0], eye[1], eye[2], 1.0],
                    );
                    settings.apply(&mut uniform, width, height);
                    uniform.tint[3] = settings.shadow * 0.55;
                    self.queue.write_buffer(
                        &self.shadow_uniform,
                        0,
                        bytemuck::bytes_of(&uniform),
                    );
                    vertices.len() as u32
                }
                None => 0,
            }
        } else {
            0
        };

        // Readback: baris GPU dipad ke kelipatan 256 byte.
        let padded_row = (width * 4).div_ceil(256) * 256;
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("png readback"),
            size: (padded_row * height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("png"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&bg_pipeline);
            pass.set_bind_group(0, &self.bg_bind_group, &[]);
            pass.draw(0..3, 0..1);
            if shadow_count > 0 {
                pass.set_pipeline(&shadow_pipeline);
                pass.set_bind_group(0, &self.shadow_bind_group, &[]);
                pass.set_vertex_buffer(0, self.shadow_vertices.slice(..));
                pass.draw(0..shadow_count, 0..1);
            }
            pass.set_pipeline(&mesh_pipeline);
            for buffers in &self.objects {
                pass.set_bind_group(0, &buffers.bind_group, &[]);
                pass.set_vertex_buffer(0, buffers.vertices.slice(..));
                pass.set_index_buffer(buffers.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..buffers.index_count, 0, 0..1);
            }
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &color,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([encoder.finish()]);
        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        self.device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|_| "readback PNG terputus".to_string())?
            .map_err(|e| format!("map readback gagal: {e}"))?;
        let data = slice.get_mapped_range();
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for row in 0..height {
            let start = (row * padded_row) as usize;
            rgba.extend_from_slice(&data[start..start + (width * 4) as usize]);
        }
        drop(data);
        readback.unmap();
        taliat3d_core::encode_png_rgba(width, height, &rgba)
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        log("lifecycle: resumed");
        self.resumed = true;
        if self.mcp_enabled && self.mcp_server.is_none() {
            self.mcp_start();
        }
        // Mulai inisialisasi di thread pekerja dan langsung kembali:
        // thread event tidak boleh berhenti >5 detik (ANR). Hasilnya
        // diambil di about_to_wait.
        if self.gfx.is_none() && self.gfx_pending.is_none() {
            self.gfx_pending = Gfx::start(event_loop);
            if self.gfx_pending.is_none() {
                self.status = "Gagal membuat permukaan grafis.".into();
            } else {
                self.status = "Memuat grafis…".into();
            }
        }
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        log("lifecycle: suspended");
        self.resumed = false;
        // Server hanya jalan saat aplikasi hidup di depan.
        self.mcp_stop();
        // Simpan draft sebelum surface dibuang: scene selamat dari recreate.
        self.end_stroke();
        self.end_gizmo_drag();
        // Hanya flush draft yang memang tertunda. Memaksa autosave di
        // setiap suspend menulis file di thread event walau tidak ada
        // perubahan (mis. suspend sesaat sesudah launch di emulator
        // lambat) dan bisa menahan antrean input sampai ANR.
        self.flush_autosave(true);
        // Surface Android tidak valid setelah suspend; buat ulang saat resume.
        self.gfx = None;
        // Inisialisasi yang masih jalan dibatalkan; receiver tetap
        // dipegang supaya inisialisasi baru tidak tumpang tindih
        // dengan pekerja lama (hasilnya dibuang di about_to_wait).
        if let Some(pending) = &self.gfx_pending {
            pending
                .cancelled
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.touches.clear();
        self.ui_touches.clear();
        self.multitouch = false;
        self.pinch_distance = None;
        self.two_finger_mid = None;
        self.tap_start = None;
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.check_mcp_marker();
        // Perintah MCP (sculpt/ekspor bisa berat) tidak dieksekusi
        // selama grafis dimuat: thread event fokus menguras
        // input/focus supaya tidak ANR. Antrean menunggu di channel
        // dan dikuras render()/about_to_wait sesudah grafis siap.
        let mcp_pending = if self.gfx.is_some() {
            self.drain_mcp()
        } else {
            false
        };
        use std::sync::mpsc::TryRecvError;
        let Some(pending) = &self.gfx_pending else {
            // Antrean MCP tersisa: bangun lagi sebentar lagi untuk
            // mengurasnya, jangan menunggu event pengguna.
            if mcp_pending {
                event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(
                    std::time::Instant::now() + std::time::Duration::from_millis(16),
                ));
            } else {
                event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);
            }
            return;
        };
        match pending.rx.try_recv() {
            Ok(result) => {
                let was_cancelled = pending
                    .cancelled
                    .load(std::sync::atomic::Ordering::Relaxed);
                self.gfx_pending = None;
                if self.resumed && !was_cancelled {
                    match result {
                        Some(mut gfx) => {
                            // Ukuran bisa berubah selama memuat
                            // (rotasi); samakan dengan window sekarang.
                            let size = gfx.window.inner_size();
                            gfx.resize(size.width, size.height);
                            gfx.window.request_redraw();
                            self.gfx = Some(gfx);
                            self.dirty = true;
                            self.status = "Objek: seret untuk orbit, tap objek untuk memilih, dua jari geser/zoom kamera. Sculpt untuk membentuk.".into();
                        }
                        None => {
                            self.status = "Gagal membuat permukaan grafis.".into();
                        }
                    }
                } else if self.resumed {
                    // Suspend lalu resume lagi sebelum pekerja lama
                    // selesai: ulangi inisialisasi dari awal.
                    self.gfx_pending = Gfx::start(event_loop);
                    if self.gfx_pending.is_none() {
                        self.status = "Gagal membuat permukaan grafis.".into();
                    }
                }
                // Bila inisialisasi diulang (suspend->resume cepat),
                // pekerja baru harus tetap dipolling. ControlFlow::Wait
                // di sini memarkir event loop tanpa batas: hasil
                // pekerja tidak pernah diambil dan FocusEvent bisa
                // menunggu >5 detik (ANR run #119).
                if self.gfx_pending.is_some() {
                    event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(
                        std::time::Instant::now() + std::time::Duration::from_millis(50),
                    ));
                } else {
                    event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);
                }
            }
            Err(TryRecvError::Empty) => {
                // Bangun lagi sebentar lagi untuk mengecek channel;
                // di antaranya thread event bebas memproses input.
                event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(
                    std::time::Instant::now() + std::time::Duration::from_millis(50),
                ));
            }
            Err(TryRecvError::Disconnected) => {
                self.gfx_pending = None;
                if self.resumed {
                    self.status = "Gagal membuat permukaan grafis.".into();
                }
                event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        // Selama grafis dimuat di thread pekerja event tetap datang
        // dan harus dikuras supaya antrean input tidak memicu ANR;
        // sentuhan diabaikan, tutup aplikasi tetap dihormati.
        if self.gfx.is_none() {
            if matches!(event, WindowEvent::CloseRequested) {
                event_loop.exit();
            }
            return;
        }
        let Some(gfx) = &mut self.gfx else { return };
        let consumed = gfx.egui_state.on_window_event(&gfx.window, &event).consumed;

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(gfx) = &mut self.gfx {
                    gfx.resize(size.width, size.height);
                }
            }
            WindowEvent::RedrawRequested => self.render(),
            WindowEvent::Touch(touch) => {
                let pos = (touch.location.x as f32, touch.location.y as f32);
                match touch.phase {
                    TouchPhase::Started => {
                        if consumed {
                            self.ui_touches.insert(touch.id);
                        } else {
                            self.touches.insert(touch.id, pos);
                            if self.touches.len() >= 2 {
                                // Jari kedua turun: akhiri stroke sekali,
                                // lalu tahan sculpt sampai semua jari lepas.
                                self.multitouch = true;
                                self.tap_start = None;
                                self.end_stroke();
                                self.end_gizmo_drag();
                            } else if !self.multitouch
                                && self.mode == Mode::Object
                            {
                                // Catat awal tap untuk pilih objek;
                                // mengenai panah = drag gizmo, jauh dari
                                // panah = orbit satu jari ala Blender.
                                self.tap_start =
                                    Some((pos, std::time::Instant::now()));
                                self.start_gizmo_drag(pos);
                            } else if !self.multitouch
                                && matches!(self.mode, Mode::Sculpt | Mode::Paint)
                            {
                                self.sculpt_at(pos.0, pos.1);
                            }
                            self.pinch_distance = None;
                            self.two_finger_mid = None;
                        }
                    }
                    TouchPhase::Moved => {
                        if self.ui_touches.contains(&touch.id) {
                            return;
                        }
                        let Some(prev) = self.touches.insert(touch.id, pos) else {
                            return;
                        };
                        if self.touches.len() >= 2 {
                            // Dua jari ala Blender: cubit = zoom;
                            // geser titik tengah = pan kamera, kecuali
                            // mode Sculpt/Paint yang satu jarinya untuk
                            // brush sehingga dua jari = orbit.
                            let pts: Vec<(f32, f32)> =
                                self.touches.values().copied().collect();
                            let d = ((pts[0].0 - pts[1].0).powi(2)
                                + (pts[0].1 - pts[1].1).powi(2))
                            .sqrt()
                            .max(1.0);
                            if let Some(old) = self.pinch_distance {
                                self.distance =
                                    (self.distance * old / d).clamp(1.5, 15.0);
                            }
                            self.pinch_distance = Some(d);
                            let mid = (
                                (pts[0].0 + pts[1].0) / 2.0,
                                (pts[0].1 + pts[1].1) / 2.0,
                            );
                            if let Some(old_mid) = self.two_finger_mid {
                                let (dx, dy) = (mid.0 - old_mid.0, mid.1 - old_mid.1);
                                if matches!(self.mode, Mode::Sculpt | Mode::Paint) {
                                    self.orbit(dx, dy);
                                } else {
                                    self.pan(dx, dy);
                                }
                            }
                            self.two_finger_mid = Some(mid);
                        } else if self.multitouch {
                            // Sisa satu jari setelah pinch: orbit saja, jangan
                            // sculpt melompat ke posisi jari yang tersisa.
                            self.orbit(pos.0 - prev.0, pos.1 - prev.1);
                        } else {
                            self.pointer_drag(prev, pos);
                        }
                    }
                    TouchPhase::Ended | TouchPhase::Cancelled => {
                        let was_single = self.touches.len() == 1
                            && self.touches.contains_key(&touch.id);
                        self.touches.remove(&touch.id);
                        self.ui_touches.remove(&touch.id);
                        self.pinch_distance = None;
                        self.two_finger_mid = None;
                        if was_single && !self.multitouch {
                            // Tap singkat tanpa geser jauh dan tanpa
                            // drag gizmo = pilih objek di bawah jari.
                            if let Some((start, at)) = self.tap_start.take() {
                                let moved = ((pos.0 - start.0).powi(2)
                                    + (pos.1 - start.1).powi(2))
                                .sqrt();
                                if moved < 24.0
                                    && at.elapsed()
                                        < std::time::Duration::from_millis(300)
                                    && self.gizmo_drag.is_none()
                                {
                                    self.tap_select(pos);
                                }
                            }
                        } else {
                            self.tap_start = None;
                        }
                        if self.touches.is_empty() {
                            self.multitouch = false;
                            self.end_stroke();
                            self.end_gizmo_drag();
                        }
                    }
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Right | MouseButton::Middle,
                ..
            } => {
                // Desktop ala Blender: drag kanan/tengah = pan.
                self.mouse_pan = state == ElementState::Pressed && !consumed;
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                self.mouse_down = state == ElementState::Pressed && !consumed;
                if self.mouse_down && matches!(self.mode, Mode::Sculpt | Mode::Paint) {
                    let (x, y) = self.mouse_pos;
                    self.sculpt_at(x, y);
                } else if self.mouse_down && self.mode == Mode::Object {
                    self.start_gizmo_drag(self.mouse_pos);
                }
                if !self.mouse_down {
                    self.end_stroke();
                    self.end_gizmo_drag();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let pos = (position.x as f32, position.y as f32);
                if self.mouse_pan {
                    let prev = self.mouse_pos;
                    self.pan(pos.0 - prev.0, pos.1 - prev.1);
                } else if self.mouse_down {
                    let prev = self.mouse_pos;
                    self.pointer_drag(prev, pos);
                }
                self.mouse_pos = pos;
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let scroll = match delta {
                    winit::event::MouseScrollDelta::LineDelta(_, y) => y,
                    winit::event::MouseScrollDelta::PixelDelta(p) => p.y as f32 * 0.01,
                };
                self.distance = (self.distance * (1.0 - scroll * 0.1)).clamp(1.5, 15.0);
            }
            _ => {}
        }
    }
}

fn run(event_loop: EventLoop<()>) {
    install_panic_hook();
    log("Taliat3D mulai");
    let mut app = App::default();
    if let Some(scene) = load_draft() {
        app.scene = scene;
        app.status = "Draft terakhir dimuat. Simpan untuk menjadikannya file proyek.".into();
    }
    let _ = event_loop.run_app(&mut app);
}

#[cfg(not(target_os = "android"))]
pub fn run_desktop() {
    run(EventLoop::new().expect("gagal membuat event loop"));
}

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: android_activity::AndroidApp) {
    let _ = ANDROID_PATHS.set((app.internal_data_path(), app.external_data_path()));
    use winit::platform::android::EventLoopBuilderExtAndroid;
    let mut builder = EventLoop::builder();
    builder.with_android_app(app);
    run(builder.build().expect("gagal membuat event loop"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_matrix_applies_scale_then_translation() {
        let mut scene = Scene::new();
        let obj = scene.active_mut();
        obj.position = [1.0, 2.0, 3.0];
        obj.scale = [2.0, 1.0, 1.0];
        let m = model_matrix(&scene.objects[0]);
        // Titik lokal (1,0,0) -> skala (2,0,0) -> translasi (3,2,3).
        let p = [
            m[0] + m[12],
            m[1] + m[13],
            m[2] + m[14],
        ];
        assert_eq!(p, [3.0, 2.0, 3.0]);
    }

    #[test]
    fn world_delta_to_local_inverts_rotation() {
        let mut scene = Scene::new();
        scene.active_mut().rotation = [0.0, std::f32::consts::FRAC_PI_2, 0.0];
        // Rotasi Y 90°: delta lokal +X menjadi delta dunia -Z,
        // jadi delta dunia -Z harus kembali ke lokal +X.
        let local = world_delta_to_local(&scene.objects[0], [0.0, 0.0, -1.0]);
        assert!((local[0] - 1.0).abs() < 1e-5, "{local:?}");
        assert!(local[1].abs() < 1e-5 && local[2].abs() < 1e-5, "{local:?}");
    }

    #[test]
    fn camera_ray_center_points_forward() {
        let app = App::default();
        let (_, dir) = app.ray(400.0, 300.0, 800, 600);
        let (_, forward, _, _) = app.camera();
        for i in 0..3 {
            assert!((dir[i] - forward[i]).abs() < 1e-5);
        }
    }

    #[test]
    fn project_to_screen_center_and_behind_camera() {
        assert_eq!(project_to_screen(IDENTITY, [0.0; 3], 800, 600), Some((400.0, 300.0)));
        assert_eq!(project_to_screen(IDENTITY, [1.0, 1.0, 0.0], 800, 600), Some((800.0, 0.0)));
        let persp = perspective(50f32.to_radians(), 800.0 / 600.0, 0.05, 100.0);
        assert_eq!(project_to_screen(persp, [0.0, 0.0, -5.0], 800, 600), Some((400.0, 300.0)));
        assert_eq!(project_to_screen(persp, [0.0, 0.0, 1.0], 800, 600), None);
    }

    #[test]
    fn gizmo_segments_and_picking() {
        let segs = gizmo_segments(IDENTITY, [0.0; 3], 800, 600).unwrap();
        // X ke kanan, Y ke atas layar (y piksel mengecil), Z titik di pusat.
        assert!((segs[0].1 .0 - (400.0 + GIZMO_LEN / 2.0 * 800.0)).abs() < 1e-4);
        assert!(segs[1].1 .1 < 300.0 && (segs[1].1 .0 - 400.0).abs() < 1e-4);
        assert_eq!(pick_gizmo_axis((700.0, 310.0), &segs, GIZMO_PICK_PX), Some(0));
        assert_eq!(pick_gizmo_axis((410.0, 100.0), &segs, GIZMO_PICK_PX), Some(1));
        assert_eq!(pick_gizmo_axis((0.0, 0.0), &segs, GIZMO_PICK_PX), None);
        assert!((point_segment_distance((0.0, 3.0), (-4.0, 0.0), (4.0, 0.0)) - 3.0).abs() < 1e-6);
        assert!((point_segment_distance((10.0, 0.0), (-4.0, 0.0), (4.0, 0.0)) - 6.0).abs() < 1e-6);
    }

    #[test]
    fn gizmo_ring_points_form_closed_circle() {
        // Ring sumbu Z di proyeksi identitas: lingkaran layar radius
        // GIZMO_LEN/2 * lebar piksel, tertutup (titik awal = akhir).
        let ring = gizmo_ring_points(IDENTITY, [0.0; 3], 2, 800, 600).unwrap();
        assert_eq!(ring.len(), 49);
        assert!((ring[0].0 - ring[48].0).abs() < 1e-4);
        assert!((ring[0].1 - ring[48].1).abs() < 1e-4);
        for &(x, y) in &ring {
            // Elips karena aspect layar: cek titik di dalam kotak ring.
            assert!((x - 400.0).abs() <= GIZMO_LEN / 2.0 * 800.0 + 1e-3);
            assert!((y - 300.0).abs() <= GIZMO_LEN / 2.0 * 600.0 + 1e-3);
        }
        // Titik ring terjauh dari pusat mendekati radius penuh sumbu X.
        let max_dx = ring.iter().map(|&(x, _)| (x - 400.0).abs()).fold(0.0, f32::max);
        assert!((max_dx - GIZMO_LEN / 2.0 * 800.0).abs() < 1.0);
    }

    #[test]
    fn screen_delta_along_axis() {
        let seg = ((400.0, 300.0), (500.0, 300.0)); // 100 px = GIZMO_LEN dunia
        let d = screen_delta_to_axis_world((400.0, 300.0), (450.0, 320.0), seg);
        assert!((d - GIZMO_LEN / 2.0).abs() < 1e-6, "{d}");
        // Drag tegak lurus sumbu tidak menggerakkan objek.
        assert!(screen_delta_to_axis_world((400.0, 300.0), (400.0, 400.0), seg).abs() < 1e-6);
        // Segmen degenerat (sumbu menghadap kamera) aman.
        let dot = ((400.0, 300.0), (400.0, 300.0));
        assert_eq!(screen_delta_to_axis_world((0.0, 0.0), (100.0, 0.0), dot), 0.0);
    }

    #[test]
    fn panel_layout_guarantees_viewport_space() {
        // Portrait HP, landscape pendek, dan desktop: panel bawah
        // terbuka maks 45%, total panel maks 60%, viewport min 40%.
        for h in [873.0, 400.0, 1000.0, 240.0] {
            let open = panel_layout(h, true);
            assert!(open.bottom_max <= h * 0.45 + 1e-4, "{h} {open:?}");
            assert!(open.top_max + open.bottom_max <= h * 0.60 + 1e-4, "{h} {open:?}");
            assert!((open.viewport_min - h * 0.40).abs() < 1e-4);
            assert!(open.bottom_scroll_max < open.bottom_max);
            let closed = panel_layout(h, false);
            assert!(closed.bottom_max <= 56.0, "{h} {closed:?}");
            assert!(closed.top_max <= 160.0, "{h} {closed:?}");
            assert!(closed.top_max + closed.bottom_max <= h * 0.60 + 1e-4 || h < 400.0, "{h} {closed:?}");
        }
        // Angka konkret portrait ~873dp (screenshot Pova 7).
        // Header dua baris v1.4.1 dapat jatah tetap 132dp, panel
        // bawah mengambil sisa anggaran 60%.
        let layout = panel_layout(873.0, true);
        assert!((layout.bottom_max - 391.8).abs() < 0.01);
        assert!((layout.top_max - 132.0).abs() < 0.01);
        assert!((layout.viewport_min - 349.2).abs() < 0.01);
    }

    #[test]
    fn file_menu_overlay_always_visible_on_screen() {
        // Portrait HP (393x873), landscape pendek, dan layar sempit:
        // overlay menu File harus utuh di dalam layar, di bawah
        // header (portrait dua baris ~140dp, landscape ~64dp), dan
        // tidak menutupi header
        // panel bawah di dasar layar.
        for (w, h) in [(393.0, 873.0), (873.0, 393.0), (320.0, 568.0), (1080.0, 800.0)] {
            let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(w, h));
            let menu = file_menu_rect(screen);
            assert!(menu.left() >= screen.left() + 7.0, "{w}x{h} {menu:?}");
            assert!(menu.right() <= screen.right() - 7.0, "{w}x{h} {menu:?}");
            assert!(menu.top() >= if w > h { 64.0 } else { 140.0 }, "{w}x{h} {menu:?}");
            assert!(menu.bottom() <= screen.bottom() - 64.0 + 0.01 || h < 300.0, "{w}x{h} {menu:?}");
            assert!(menu.width() >= 160.0 && menu.width() <= 380.0, "{w}x{h} {menu:?}");
            // Cukup tinggi untuk tombol-tombol besar tanpa scroll di HP.
            if h >= 568.0 {
                assert!(menu.height() >= 360.0, "{w}x{h} {menu:?}");
            }
        }
        // Angka konkret portrait Pova 7: lebar penuh minus margin.
        let menu = file_menu_rect(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(393.0, 873.0),
        ));
        assert!((menu.width() - 377.0).abs() < 0.01, "{menu:?}");
        // Di bawah header portrait dua baris v1.4.1.
        assert!((menu.top() - 140.0).abs() < 0.01, "{menu:?}");
    }

    #[test]
    fn slider_rows_fit_narrow_portrait_width() {
        // Layar portrait 393dp, panel dengan margin: label 104 +
        // rel + kotak nilai/jarak 60 harus muat tanpa potong kanan.
        for available in [393.0, 360.0, 320.0] {
            let rail = slider_rail_width(available - 104.0, 0.0);
            assert!(104.0 + rail + 60.0 <= available + 0.01, "{available} {rail}");
            assert!(rail >= 72.0, "{available} {rail}");
        }
        // Angka konkret: sisa setelah label di 393dp.
        assert!((slider_rail_width(393.0 - 104.0, 0.0) - 229.0).abs() < 0.01);
        // Layar sangat sempit: rel minimum tetap bisa disentuh.
        assert_eq!(slider_rail_width(50.0, 0.0), 72.0);
    }

    #[test]
    fn import_bridge_desktop_has_no_picker() {
        // Di desktop tidak ada lapisan Kotlin: jembatan kosong dan
        // Impor OBJ memakai fallback folder Downloads.
        #[cfg(not(target_os = "android"))]
        {
            assert!(bridge_dir().is_none());
            assert!(take_import_pick().is_none());
            assert!(request_import_picker().is_err());
        }
    }

    #[test]
    fn gizmo_center_must_be_inside_viewport() {
        // Viewport di antara panel: y 131..524 points, ppp 2.75.
        let viewport = egui::Rect::from_min_max(egui::pos2(0.0, 131.0), egui::pos2(393.0, 524.0));
        assert!(point_in_viewport((540.0, 900.0), viewport, 2.75));
        // Pusat di panel bawah (screenshot v1.0) ditolak.
        assert!(!point_in_viewport((540.0, 1600.0), viewport, 2.75));
        // Pusat di panel atas juga ditolak.
        assert!(!point_in_viewport((540.0, 200.0), viewport, 2.75));
    }

    #[test]
    fn project_slots_have_separate_files() {
        assert_eq!(project_file_name(1), "taliat3d-project-1.txt");
        assert_eq!(project_file_name(2), "taliat3d-project-2.txt");
        assert_eq!(project_file_name(3), "taliat3d-project-3.txt");
    }

    #[test]
    fn material_views_have_distinct_params() {
        let clay = MaterialView::Clay.params();
        let skin = MaterialView::Skin.params();
        let metal = MaterialView::Metal.params();
        // Logam specular jauh lebih kuat & tajam dari tanah liat;
        // kulit di tengah dengan tint hangat.
        assert!(metal.1[2] > skin.1[2] && skin.1[2] > clay.1[2]);
        assert!(metal.1[3] > skin.1[3] && skin.1[3] > clay.1[3]);
        assert!(skin.0[0] > skin.0[2], "tint kulit harus hangat");
        assert!(metal.0[2] > metal.0[0], "tint logam harus dingin");
    }

    #[test]
    fn render_presets_and_shadow_geometry() {
        let studio = RenderSettings::studio();
        let outdoor = RenderSettings::outdoor();
        let night = RenderSettings::night();
        assert!(studio.background == RenderBackground::Dark);
        assert!(outdoor.background == RenderBackground::Gradient);
        assert!(outdoor.key > studio.key && studio.key > night.key);
        assert!(night.rim > studio.rim && night.vignette > outdoor.vignette);
        // Gradien: atas dan bawah beda; solid sama.
        let (top, bottom) = RenderBackground::Gradient.colors();
        assert_ne!(top, bottom);
        let (top, bottom) = RenderBackground::Light.colors();
        assert_eq!(top, bottom);
        // Uniform render membawa cahaya + grading + latar.
        let mut uniform = Uniform::base(IDENTITY, IDENTITY, [1.0; 4], [0.0; 4], [0.0; 4]);
        outdoor.apply(&mut uniform, 800, 600);
        assert_eq!(uniform.lights, [outdoor.key, outdoor.fill, outdoor.rim, 1.0]);
        assert_eq!(uniform.screen, [800.0, 600.0, 0.0, 0.0]);
        // Bounds scene awal (sphere r=1 di asal) dan elips bayangan.
        let scene = Scene::new();
        let (min, max) = scene_bounds(&scene).unwrap();
        assert!(min[1] < -0.99 && max[1] > 0.99, "{min:?} {max:?}");
        let shadow = shadow_vertices((min, max));
        assert_eq!(shadow.len(), SHADOW_SEGMENTS * 3);
        // Tengah faktor 1, tepi 0, semua di lantai dasar scene.
        assert_eq!(shadow[0].normal[0], 1.0);
        assert_eq!(shadow[1].normal[0], 0.0);
        assert!(shadow.iter().all(|v| (v.position[1] - (min[1] + 0.01)).abs() < 1e-6));
    }

    #[test]
    fn orbit_clamps_pitch() {
        let mut app = App::default();
        app.orbit(0.0, 10_000.0);
        assert!(app.pitch <= 1.45);
        app.orbit(0.0, -20_000.0);
        assert!(app.pitch >= -1.45);
    }

    #[test]
    fn ui_layout_portrait_and_landscape() {
        // Portrait Pova 7 ~393x873: panel bawah, tanpa toolbar kiri.
        let portrait = ui_layout(393.0, 873.0, true);
        assert_eq!(portrait.orientation, Orientation::Portrait);
        assert_eq!(portrait.toolbar_width, 0.0);
        assert!(portrait.bottom_max <= 873.0 * 0.45 + 1e-4);
        assert!(portrait.viewport_min_height >= 873.0 * 0.40 - 1e-4);
        // Landscape 873x393: toolbar kiri + Properties kanan,
        // viewport tengah tetap mayoritas lebar.
        let landscape = ui_layout(873.0, 393.0, true);
        assert_eq!(landscape.orientation, Orientation::Landscape);
        assert_eq!(landscape.toolbar_width, 76.0);
        assert_eq!(landscape.properties_width, 300.0);
        assert!(landscape.viewport_min_width > 873.0 * 0.5);
        assert!(landscape.header_max + landscape.bottom_max < 393.0 * 0.35);
        // Properties dilipat: viewport makin lebar.
        let folded = ui_layout(873.0, 393.0, false);
        assert_eq!(folded.properties_width, 44.0);
        assert!(folded.viewport_min_width > landscape.viewport_min_width);
        // Layar landscape sempit: Properties dibatasi 36% lebar.
        let narrow = ui_layout(640.0, 360.0, true);
        assert!(narrow.properties_width <= 640.0 * 0.36 + 1e-4);
        assert!(narrow.viewport_min_width > 0.0);
        // Persegi dianggap portrait (aman untuk panel bawah).
        assert_eq!(orientation_of(500.0, 500.0), Orientation::Portrait);
        // v1.4.2: baris alat header portrait kompak (termasuk Undo
        // utuh) muat di lebar 393dp dikurangi margin panel 2x8dp;
        // versi non-kompak memang tidak muat (Undo terpotong "U"
        // di screenshot emulator v1.4.1).
        assert!(header_tools_estimated_width(true) <= 393.0 - 16.0);
        assert!(header_tools_estimated_width(false) > 393.0 - 16.0);
        // Landscape lebar: versi non-kompak muat dengan lega.
        assert!(header_tools_estimated_width(false) < 873.0 * 0.6);
    }

    #[test]
    fn view_presets_are_blender_like() {
        let (yaw, pitch, dist, target) = view_preset(ViewPreset::Front);
        assert_eq!((yaw, pitch), (0.0, 0.0));
        assert_eq!(target, [0.0; 3]);
        assert!(dist > 0.0);
        let (yaw, pitch, _, _) = view_preset(ViewPreset::Side);
        assert!((yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        assert_eq!(pitch, 0.0);
        let (_, pitch, _, _) = view_preset(ViewPreset::Top);
        assert!(pitch > 1.4 && pitch <= 1.45, "atas tanpa singularitas");
        // Perspektif = sudut awal App; aplikasi mulai di mode Objek
        // (v1.4.1, ala Blender) dengan kamera cukup jauh sehingga
        // sphere awal tidak memenuhi viewport portrait.
        let app = App::default();
        assert!(app.mode == Mode::Object);
        assert!(app.distance >= 6.0, "jarak awal {}", app.distance);
        let (yaw, pitch, dist, target) = view_preset(ViewPreset::Perspective);
        assert_eq!((yaw, pitch, dist), (app.yaw, app.pitch, app.distance));
        assert_eq!(target, app.target);
    }

    #[test]
    fn pan_target_moves_scene_with_finger() {
        // Kamera menghadap -Z: kanan=+X, atas=+Y.
        let right = [1.0, 0.0, 0.0];
        let up = [0.0, 1.0, 0.0];
        // Drag kanan: target ke kiri (adegan ikut jari ke kanan).
        let t = pan_target([0.0; 3], right, up, 100.0, 0.0, 4.5, 1000.0);
        assert!(t[0] < 0.0 && t[1] == 0.0 && t[2] == 0.0);
        // Drag bawah: target ke atas.
        let t = pan_target([0.0; 3], right, up, 0.0, 100.0, 4.5, 1000.0);
        assert!(t[1] > 0.0 && t[0] == 0.0);
        // Tanpa drag tidak berubah; drag raksasa di-clamp.
        assert_eq!(pan_target([1.0, 2.0, 3.0], right, up, 0.0, 0.0, 4.5, 1000.0), [1.0, 2.0, 3.0]);
        let t = pan_target([0.0; 3], right, up, -1e6, 1e6, 4.5, 1000.0);
        assert!(t.iter().all(|v| v.abs() <= 5.0));
    }

    #[test]
    fn upright_rotation_maps_z_up_to_y_up() {
        // Model Z-up tanpa rotasi: jadi -90 derajat di X.
        let r = upright_rotation_x(0.0);
        assert!((r + std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        // Titik tinggi (0,0,1) sesudah Rx(r): y'=c*0-s*1=1, z'=s*0+c*1=0.
        let (s, c) = r.sin_cos();
        assert!(((-s) - 1.0).abs() < 1e-6 && c.abs() < 1e-6);
        // Empat kali tegakkan = kembali ke awal (ternormalisasi).
        let mut r = 0.3;
        for _ in 0..4 {
            r = upright_rotation_x(r);
        }
        assert!((r - 0.3).abs() < 1e-5, "{r}");
        // Selalu dalam -pi..pi.
        for start in [-10.0, -3.0, 0.0, 3.0, 10.0] {
            let r = upright_rotation_x(start);
            assert!(r.abs() <= std::f32::consts::PI, "{start} -> {r}");
        }
    }

    #[test]
    fn texture_matching_zhuxin_pattern() {
        // Pola ekstrak AssetStudio: grup per bagian, diffuse _d,
        // peta lain yang tidak boleh salah pasang.
        let objects: Vec<String> = [
            "125_zhuxin_skin04_high_body01",
            "125_zhuxin_skin04_high_hair",
            "125_zhuxin_skin04_high_weapon",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let textures: Vec<String> = [
            "125_zhuxin_skin04_high_body01_n5x5.png",
            "125_zhuxin_skin04_high_hair_d.png",
            "125_zhuxin_skin04_high_body01_d.png",
            "125_zhuxin_skin04_high_weapon_m.png",
            "tidak_nyambung.png",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let (assignment, unused) = match_textures(&objects, &textures);
        assert_eq!(assignment[0], Some(2), "body01 dapat diffuse-nya");
        assert_eq!(assignment[1], Some(1), "hair dapat diffuse-nya");
        assert_eq!(assignment[2], None, "weapon hanya punya peta _m");
        assert!(unused.contains(&0) && unused.contains(&3) && unused.contains(&4));
        // Satu tekstur + satu objek: selalu pasang.
        let (assignment, unused) =
            match_textures(&["Apa".into()], &["gambar.png".into()]);
        assert_eq!(assignment, vec![Some(0)]);
        assert!(unused.is_empty());
    }

    #[test]
    fn import_with_textures_attaches_and_reports() {
        let png = taliat3d_core::encode_png_rgba(2, 2, &[255, 0, 0, 255].repeat(4))
            .expect("png tes");
        // Dekode + siapkan tekstur valid; bytes rusak ditolak.
        let (w, h, rgba) = decode_texture(&png).expect("dekode png");
        assert_eq!((w, h, rgba.len()), (2, 2, 16));
        assert!(prepare_texture("x.png", vec![1, 2, 3]).is_err());

        let obj = "\
o hero_body01
v 0 0 0
v 1 0 0
v 0 1 0
vt 0 0
vt 1 0
vt 0 1
f 1/1 2/2 3/3
o hero_hair
v 0 2 0
v 1 2 0
v 0 3 0
f 4/1 5/2 6/3
";
        let mut scene = Scene::new();
        let before = scene.objects.len();
        let summary = import_with_textures(
            &mut scene,
            obj,
            &[
                ("hero_body01_d.png".into(), png.clone()),
                ("hero_hair_d.png".into(), png),
                ("sisa.png".into(), vec![9, 9, 9]),
            ],
        )
        .expect("impor bertekstur");
        assert_eq!(scene.objects.len(), before + 2);
        assert!(scene.objects[before].texture.is_some());
        assert!(scene.objects[before + 1].texture.is_some());
        assert!(summary.contains("2 objek, 2 bertekstur"), "{summary}");
        assert!(summary.contains("sisa.png"), "{summary}");
    }

    #[test]
    fn srgb_roundtrip_and_mip_chain() {
        for v in [0.0f32, 0.04, 0.18, 0.5, 0.85, 1.0] {
            assert!((linear_to_srgb(srgb_to_linear(v)) - v).abs() < 1e-5, "{v}");
        }
        // 4x2 hitam-putih: level 4x2, 2x1, 1x1. Rata-rata linear
        // hitam+putih = 0,5 linear -> sRGB ~188, BUKAN 128 (rata-rata
        // byte) yang akan menggelapkan tekstur di kejauhan.
        let mut rgba = Vec::new();
        for _ in 0..4 {
            rgba.extend_from_slice(&[0, 0, 0, 255]);
            rgba.extend_from_slice(&[255, 255, 255, 255]);
        }
        let levels = mip_chain(4, 2, &rgba);
        let dims: Vec<(u32, u32)> = levels.iter().map(|(w, h, _)| (*w, *h)).collect();
        assert_eq!(dims, vec![(4, 2), (2, 1), (1, 1)]);
        assert_eq!(levels[0].2, rgba, "level 0 gambar asli apa adanya");
        let mid = levels[1].2[0];
        assert!((185..=191).contains(&mid), "mip tengah {mid}, mau ~188");
        assert_eq!(levels[2].2[3], 255, "alpha utuh");
        // Dimensi ganjil tidak panic dan tetap berakhir 1x1.
        let odd = mip_chain(3, 5, &[10, 20, 30, 40].repeat(15));
        let dims: Vec<(u32, u32)> = odd.iter().map(|(w, h, _)| (*w, *h)).collect();
        assert_eq!(dims, vec![(3, 5), (2, 3), (1, 2), (1, 1)]);
        for (w, h, data) in &odd {
            assert_eq!(data.len(), (w * h * 4) as usize);
        }
        // Warna solid tetap solid di semua level.
        let solid = mip_chain(8, 8, &[200, 40, 90, 255].repeat(64));
        assert!(solid.iter().all(|(_, _, d)| d
            .chunks_exact(4)
            .all(|px| px == [200, 40, 90, 255])));
    }
}
