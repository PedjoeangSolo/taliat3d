//! Jembatan antara inti Rust (`taliat3d-core`) dan kulit Kotlin.
//!
//! Aturan batas (lihat docs/arsitektur-kotlin.md):
//! - Rust pemilik scene dan viewport wgpu; Kotlin hanya memegang handle buram (i64).
//! - API kasar ber-batch: satu panggilan = satu aksi pengguna atau satu
//!   ringkasan untuk digambar UI. Tidak ada panggilan per-vertex.

mod viewport;

use taliat3d_core::{export_obj, load_project, save_project, History, Scene};
use viewport::{Camera, Viewport};

/// Ringkasan satu objek untuk daftar di UI Kotlin.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectInfo {
    pub name: String,
    pub vertices: usize,
    pub active: bool,
}

/// Mesin di balik handle: scene, riwayat undo/redo, kamera, dan viewport wgpu.
/// Kotlin tidak pernah melihat isi struct ini.
pub struct Engine {
    scene: Scene,
    history: History,
    camera: Camera,
    viewport: Option<Viewport>,
    dirty: bool,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

impl Engine {
    pub fn new() -> Self {
        Self {
            scene: Scene::new(),
            history: History::new(),
            camera: Camera::default(),
            viewport: None,
            dirty: true,
        }
    }

    /// Tambah primitive berdasarkan nama UI: sphere/cube/cylinder/cone/
    /// plane/torus. Objek baru jadi aktif (perilaku core).
    pub fn add_primitive(&mut self, kind: &str) -> Result<(), String> {
        if !matches!(
            kind,
            "sphere" | "cube" | "cylinder" | "cone" | "plane" | "torus"
        ) {
            return Err(format!("Primitive tidak dikenal: {kind}"));
        }
        self.history.push(&self.scene);
        match kind {
            "sphere" => self.scene.add_sphere(),
            "cube" => self.scene.add_cube(),
            "cylinder" => self.scene.add_cylinder(),
            "cone" => self.scene.add_cone(),
            "plane" => self.scene.add_plane(),
            _ => self.scene.add_torus(),
        }
        self.dirty = true;
        Ok(())
    }

    /// Template karakter 6 objek; mengembalikan jumlah yang ditambah.
    pub fn add_character(&mut self) -> usize {
        self.history.push(&self.scene);
        let added = self.scene.add_character();
        self.dirty = true;
        added
    }

    pub fn objects(&self) -> Vec<ObjectInfo> {
        self.scene
            .objects
            .iter()
            .enumerate()
            .map(|(i, o)| ObjectInfo {
                name: o.name.clone(),
                vertices: o.mesh.vertices.len(),
                active: i == self.scene.active,
            })
            .collect()
    }

    /// Daftar objek sebagai teks ber-batch untuk UI sederhana:
    /// satu baris per objek, `nama<TAB>vertex<TAB>1 bila aktif`.
    /// Kotlin mem-parse ini; format ini kontrak spike, bukan format file.
    pub fn objects_text(&self) -> String {
        self.objects()
            .iter()
            .map(|o| {
                format!(
                    "{}\t{}\t{}",
                    o.name,
                    o.vertices,
                    if o.active { 1 } else { 0 }
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn total_vertices(&self) -> usize {
        self.scene
            .objects
            .iter()
            .map(|o| o.mesh.vertices.len())
            .sum()
    }

    pub fn set_active(&mut self, index: usize) -> bool {
        if index >= self.scene.objects.len() {
            return false;
        }
        self.scene.active = index;
        true
    }

    /// Transform objek aktif. Rotasi dalam DERAJAT (ramah UI slider);
    /// core menyimpan radian.
    pub fn set_transform_active(
        &mut self,
        position: [f32; 3],
        rotation_deg: [f32; 3],
        scale: [f32; 3],
    ) -> bool {
        if self.scene.active >= self.scene.objects.len()
            || position.iter().chain(&rotation_deg).chain(&scale).any(|v| !v.is_finite())
            || scale.iter().any(|s| *s <= 0.0)
        {
            return false;
        }
        self.history.push(&self.scene);
        let obj = self.scene.active_mut();
        obj.position = position;
        obj.rotation = rotation_deg.map(|d| d.to_radians());
        obj.scale = scale;
        true
    }

    /// Warna material objek aktif, komponen 0..1 (di-clamp).
    pub fn set_color_active(&mut self, rgb: [f32; 3]) -> bool {
        if self.scene.active >= self.scene.objects.len() || rgb.iter().any(|v| !v.is_finite()) {
            return false;
        }
        self.history.push(&self.scene);
        self.scene.active_mut().color = rgb.map(|v| v.clamp(0.0, 1.0));
        self.dirty = true;
        true
    }

    pub fn subdivide_active(&mut self) -> Result<usize, String> {
        let snapshot = self.scene.clone();
        let verts = self.scene.subdivide_active()?;
        self.history.push(&snapshot);
        self.dirty = true;
        Ok(verts)
    }

    pub fn remesh_active(&mut self) -> Result<usize, String> {
        let snapshot = self.scene.clone();
        let verts = self.scene.remesh_active()?;
        self.history.push(&snapshot);
        self.dirty = true;
        Ok(verts)
    }

    pub fn undo(&mut self) -> bool {
        if self.history.undo(&mut self.scene) {
            self.dirty = true;
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if self.history.redo(&mut self.scene) {
            self.dirty = true;
            true
        } else {
            false
        }
    }

    pub fn duplicate_active(&mut self) -> bool {
        if self.scene.objects.is_empty() {
            return false;
        }
        let snapshot = self.scene.clone();
        if self.scene.duplicate_active() {
            self.history.push(&snapshot);
            self.dirty = true;
            true
        } else {
            false
        }
    }

    pub fn delete_active(&mut self) -> bool {
        if self.scene.objects.len() <= 1 {
            return false;
        }
        self.history.push(&self.scene);
        self.scene.delete_active();
        self.dirty = true;
        true
    }

    /// Satu titik sapuan sculpt di koordinat layar `(x, y)` pada objek aktif.
    #[allow(clippy::too_many_arguments)]
    pub fn sculpt_at(
        &mut self,
        x: f32,
        y: f32,
        width: u32,
        height: u32,
        brush_name: &str,
        radius: f32,
        strength: f32,
        symmetry_x: bool,
        begin_stroke: bool,
    ) -> bool {
        if !x.is_finite() || !y.is_finite() || !radius.is_finite() || !strength.is_finite() {
            return false;
        }
        let brush = match brush_name {
            "draw" => taliat3d_core::Brush::Draw,
            "smooth" => taliat3d_core::Brush::Smooth,
            "inflate" => taliat3d_core::Brush::Inflate,
            "flatten" => taliat3d_core::Brush::Flatten,
            "crease" => taliat3d_core::Brush::Crease,
            "pinch" => taliat3d_core::Brush::Pinch,
            "clay" => taliat3d_core::Brush::Clay,
            _ => return false,
        };
        let Some(obj) = self.scene.objects.get(self.scene.active) else {
            return false;
        };
        let (origin, dir) = self.camera.screen_ray(x, y, width, height);
        let (local_origin, local_dir) = taliat3d_core::inverse_transform_ray(obj, origin, dir);
        let Some((_, hit)) = taliat3d_core::raycast(&obj.mesh, local_origin, local_dir) else {
            return false;
        };
        let avg_scale = ((obj.scale[0].abs() + obj.scale[1].abs() + obj.scale[2].abs()) / 3.0)
            .max(1e-6);
        if begin_stroke {
            self.history.push(&self.scene);
        }
        let r = radius.clamp(0.05, 2.5) / avg_scale;
        let s = strength.clamp(-1.0, 1.0);
        let mesh = &mut self.scene.active_mut().mesh;
        if symmetry_x {
            taliat3d_core::sculpt_mirrored_x(mesh, hit, r, s, brush, [0.0; 3]);
        } else {
            taliat3d_core::sculpt(mesh, hit, r, s, brush, [0.0; 3]);
        }
        self.dirty = true;
        true
    }

    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.camera.orbit(dx, dy);
    }

    pub fn zoom(&mut self, scale_factor: f32) {
        self.camera.zoom(scale_factor);
    }

    pub fn pan(&mut self, dx: f32, dy: f32) {
        self.camera.pan(dx, dy);
    }

    pub fn reset_camera(&mut self) {
        self.camera.reset();
    }

    pub fn resize_surface(&mut self, width: u32, height: u32) {
        if let Some(vp) = self.viewport.as_mut() {
            vp.resize(width, height);
        }
    }

    pub fn detach_surface(&mut self) {
        self.viewport = None;
    }

    pub fn render(&mut self) -> Result<(), String> {
        let Some(vp) = self.viewport.as_mut() else {
            return Ok(());
        };
        vp.render(&self.scene, &self.camera, &mut self.dirty)
    }

    pub fn export_obj(&self) -> String {
        export_obj(&self.scene)
    }

    pub fn save_project(&self) -> String {
        save_project(&self.scene)
    }

    /// Buka proyek dari teks; scene lama hanya diganti bila parse sukses
    /// (load_project core sudah memvalidasi batas/NaN).
    pub fn load_project(&mut self, text: &str) -> Result<(), String> {
        let loaded = load_project(text)?;
        self.history.push(&self.scene);
        self.scene = loaded;
        self.dirty = true;
        Ok(())
    }
}

// ---------------------------------------------------------------------
// JNI tipis. Kotlin: object NativeBridge di paket
// com.pedjoeangsolo.taliat3d.spike. Handle = alamat Box<Engine> sebagai
// i64; 0 berarti tidak ada. Semua fungsi aman dipanggil dengan handle 0
// (mengembalikan nilai netral), karena kulit Kotlin bisa saja memanggil
// sesudah destroy saat rotasi layar.
// ---------------------------------------------------------------------

use jni::objects::{JClass, JObject, JString};
use jni::sys::{jboolean, jint, jlong, jstring, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;

fn engine<'a>(handle: jlong) -> Option<&'a mut Engine> {
    if handle == 0 {
        return None;
    }
    // SAFETY: handle hanya berasal dari nativeCreate dan dibebaskan sekali
    // oleh nativeDestroy; Kotlin wajib berhenti memakai handle sesudah itu.
    Some(unsafe { &mut *(handle as *mut Engine) })
}

fn to_jstring(env: &mut JNIEnv, text: &str) -> jstring {
    match env.new_string(text) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

fn from_jstring(env: &mut JNIEnv, text: &JString) -> Option<String> {
    env.get_string(text).ok().map(|s| s.into())
}

#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeCreate(
    _env: JNIEnv,
    _class: JClass,
) -> jlong {
    Box::into_raw(Box::new(Engine::new())) as jlong
}

#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeDestroy(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    if handle != 0 {
        // SAFETY: pasangan nativeCreate; lihat catatan di engine().
        drop(unsafe { Box::from_raw(handle as *mut Engine) });
    }
}

/// "OK" bila berhasil, selain itu pesan error untuk ditampilkan UI.
#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeAddPrimitive(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    kind: JString,
) -> jstring {
    let result = match (engine(handle), from_jstring(&mut env, &kind)) {
        (Some(e), Some(kind)) => e.add_primitive(&kind),
        _ => Err("Handle/jenis primitive tidak valid.".into()),
    };
    to_jstring(&mut env, &result.map(|_| "OK".to_string()).unwrap_or_else(|e| e))
}

#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeAddCharacter(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    engine(handle).map(|e| e.add_character() as jint).unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeObjectsText(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    let text = engine(handle).map(|e| e.objects_text()).unwrap_or_default();
    to_jstring(&mut env, &text)
}

#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeTotalVertices(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    engine(handle)
        .map(|e| e.total_vertices().min(i32::MAX as usize) as jint)
        .unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeSetActive(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    index: jint,
) -> jboolean {
    let ok = index >= 0
        && engine(handle)
            .map(|e| e.set_active(index as usize))
            .unwrap_or(false);
    if ok { JNI_TRUE } else { JNI_FALSE }
}

/// 9 float berurutan: posisi xyz, rotasi derajat xyz, skala xyz.
#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeSetTransform(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    px: f32, py: f32, pz: f32,
    rx: f32, ry: f32, rz: f32,
    sx: f32, sy: f32, sz: f32,
) -> jboolean {
    let ok = engine(handle)
        .map(|e| e.set_transform_active([px, py, pz], [rx, ry, rz], [sx, sy, sz]))
        .unwrap_or(false);
    if ok { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeSetColor(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    r: f32, g: f32, b: f32,
) -> jboolean {
    let ok = engine(handle)
        .map(|e| e.set_color_active([r, g, b]))
        .unwrap_or(false);
    if ok { JNI_TRUE } else { JNI_FALSE }
}

/// Jumlah vertex baru, atau -1 bila ditolak (pesan detail menyusul fase
/// paritas; UI spike cukup menampilkan status gagal).
#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeSubdivide(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    engine(handle)
        .and_then(|e| e.subdivide_active().ok())
        .map(|n| n.min(i32::MAX as usize) as jint)
        .unwrap_or(-1)
}

#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeRemesh(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    engine(handle)
        .and_then(|e| e.remesh_active().ok())
        .map(|n| n.min(i32::MAX as usize) as jint)
        .unwrap_or(-1)
}

#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeExportObj(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    let text = engine(handle).map(|e| e.export_obj()).unwrap_or_default();
    to_jstring(&mut env, &text)
}

#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeSaveProject(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    let text = engine(handle).map(|e| e.save_project()).unwrap_or_default();
    to_jstring(&mut env, &text)
}

/// "OK" bila berhasil, selain itu pesan error; scene lama utuh bila gagal.
#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeLoadProject(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    text: JString,
) -> jstring {
    let result = match (engine(handle), from_jstring(&mut env, &text)) {
        (Some(e), Some(text)) => e.load_project(&text),
        _ => Err("Handle/teks proyek tidak valid.".into()),
    };
    to_jstring(&mut env, &result.map(|_| "OK".to_string()).unwrap_or_else(|e| e))
}

#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeUndo(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jboolean {
    let ok = engine(handle).map(|e| e.undo()).unwrap_or(false);
    if ok { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeRedo(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jboolean {
    let ok = engine(handle).map(|e| e.redo()).unwrap_or(false);
    if ok { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeOrbit(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    dx: f32,
    dy: f32,
) {
    if let Some(e) = engine(handle) {
        e.orbit(dx, dy);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeZoom(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    scale_factor: f32,
) {
    if let Some(e) = engine(handle) {
        e.zoom(scale_factor);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativePan(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    dx: f32,
    dy: f32,
) {
    if let Some(e) = engine(handle) {
        e.pan(dx, dy);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeResetCamera(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    if let Some(e) = engine(handle) {
        e.reset_camera();
    }
}

/// Pasang `android.view.Surface` ke viewport wgpu. Mengembalikan "OK" atau pesan error.
#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeAttachSurface(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    surface: JObject,
    width: jint,
    height: jint,
) -> jstring {
    let result: Result<(), String> = match engine(handle) {
        None => Err("Handle tidak valid.".into()),
        Some(_) if surface.is_null() => Err("Surface null.".into()),
        Some(e) => {
            // Lepas surface lama dulu sebelum membuat surface baru.
            e.detach_surface();
            #[cfg(target_os = "android")]
            {
                match Viewport::from_android_surface(
                    env.get_raw() as *mut std::ffi::c_void,
                    surface.as_raw() as *mut std::ffi::c_void,
                    width.max(1) as u32,
                    height.max(1) as u32,
                ) {
                    Ok(vp) => {
                        e.viewport = Some(vp);
                        e.dirty = true;
                        Ok(())
                    }
                    Err(err) => Err(err),
                }
            }
            #[cfg(not(target_os = "android"))]
            {
                let _ = (e, width, height);
                Err("Surface hanya didukung di Android.".into())
            }
        }
    };
    to_jstring(&mut env, &result.map(|_| "OK".to_string()).unwrap_or_else(|e| e))
}

#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeDuplicate(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jboolean {
    let ok = engine(handle).map(|e| e.duplicate_active()).unwrap_or(false);
    if ok { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeDelete(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jboolean {
    let ok = engine(handle).map(|e| e.delete_active()).unwrap_or(false);
    if ok { JNI_TRUE } else { JNI_FALSE }
}

#[allow(clippy::too_many_arguments)]
#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeSculptAt(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    x: f32,
    y: f32,
    width: jint,
    height: jint,
    brush: JString,
    radius: f32,
    strength: f32,
    symmetry_x: jboolean,
    begin_stroke: jboolean,
) -> jboolean {
    let ok = match (engine(handle), from_jstring(&mut env, &brush)) {
        (Some(e), Some(name)) if width > 0 && height > 0 => e.sculpt_at(
            x,
            y,
            width as u32,
            height as u32,
            &name,
            radius,
            strength,
            symmetry_x != JNI_FALSE,
            begin_stroke != JNI_FALSE,
        ),
        _ => false,
    };
    if ok { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeResizeSurface(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    width: jint,
    height: jint,
) {
    if let Some(e) = engine(handle) {
        if width > 0 && height > 0 {
            e.resize_surface(width as u32, height as u32);
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeDetachSurface(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    if let Some(e) = engine(handle) {
        e.detach_surface();
    }
}

#[no_mangle]
pub extern "system" fn Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_nativeRender(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jboolean {
    let ok = engine(handle).map(|e| e.render().is_ok()).unwrap_or(false);
    if ok { JNI_TRUE } else { JNI_FALSE }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primitive_dan_daftar_objek() {
        let mut e = Engine::new();
        assert_eq!(e.objects().len(), 1); // Sphere awal
        e.add_primitive("cube").unwrap();
        e.add_primitive("torus").unwrap();
        assert!(e.add_primitive("teko").is_err());
        let objs = e.objects();
        assert_eq!(objs.len(), 3);
        assert!(objs[2].active && objs[2].name == "Torus" && objs[2].vertices > 0);
        assert!(e.objects_text().contains("Cube\t"));
        assert!(e.total_vertices() > 0);
    }

    #[test]
    fn karakter_transform_warna_aktif() {
        let mut e = Engine::new();
        assert_eq!(e.add_character(), 6);
        assert_eq!(e.objects().len(), 7);
        assert!(e.objects()[1].active); // Kepala
        assert!(e.set_active(0));
        assert!(!e.set_active(99));
        assert!(e.set_transform_active([1.0, 2.0, 3.0], [0.0, 90.0, 0.0], [2.0; 3]));
        assert!(!e.set_transform_active([f32::NAN, 0.0, 0.0], [0.0; 3], [1.0; 3]));
        assert!(!e.set_transform_active([0.0; 3], [0.0; 3], [0.0, 1.0, 1.0]));
        assert!(!e.set_transform_active([0.0; 3], [0.0; 3], [-1.0, 1.0, 1.0]));
        assert!(e.set_color_active([2.0, -1.0, 0.5])); // di-clamp, bukan error
        let obj = e.export_obj();
        assert!(obj.contains("\nv ") || obj.starts_with("v ") || obj.contains("o "));
    }

    #[test]
    fn subdivisi_remesh_dan_proyek_roundtrip() {
        let mut e = Engine::new();
        let before = e.objects()[0].vertices;
        let after = e.subdivide_active().unwrap();
        assert!(after > before);
        assert!(e.remesh_active().is_ok());
        let saved = e.save_project();
        let mut e2 = Engine::new();
        e2.load_project(&saved).unwrap();
        assert_eq!(e2.objects().len(), e.objects().len());
        assert_eq!(e2.total_vertices(), e.total_vertices());
        // Teks rusak ditolak dan scene lama tidak berubah.
        let n = e2.total_vertices();
        assert!(e2.load_project("bukan proyek").is_err());
        assert_eq!(e2.total_vertices(), n);
    }

    #[test]
    fn undo_redo_dan_kamera_aman_tanpa_surface() {
        let mut e = Engine::new();
        assert!(!e.undo());
        e.add_primitive("cube").unwrap();
        assert_eq!(e.objects().len(), 2);
        assert!(e.undo());
        assert_eq!(e.objects().len(), 1);
        assert!(e.redo());
        assert_eq!(e.objects().len(), 2);
        e.orbit(30.0, -15.0);
        e.zoom(1.5);
        // Render tanpa surface harus aman (no-op Ok).
        assert!(e.render().is_ok());
    }

    #[test]
    fn sculpt_duplikat_dan_hapus() {
        let mut e = Engine::new();
        // Tengah layar (400, 300) menghadap sphere di titik asal -> harus kena.
        let before = e.scene.objects[0].mesh.vertices.clone();
        assert!(e.sculpt_at(400.0, 300.0, 800, 600, "draw", 0.5, 0.2, true, true));
        assert_ne!(e.scene.objects[0].mesh.vertices, before);
        // Undo mengembalikan posisi sebelum stroke.
        assert!(e.undo());
        assert_eq!(e.scene.objects[0].mesh.vertices, before);
        // Pojok layar meleset dari sphere.
        assert!(!e.sculpt_at(0.0, 0.0, 800, 600, "draw", 0.5, 0.2, false, true));

        // Duplikat & hapus (objek terakhir tidak bisa dihapus).
        assert!(!e.delete_active());
        assert!(e.duplicate_active());
        assert_eq!(e.objects().len(), 2);
        assert!(e.delete_active());
        assert_eq!(e.objects().len(), 1);
    }
}
