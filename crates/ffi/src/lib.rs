//! Jembatan antara inti Rust (`taliat3d-core`) dan kulit Kotlin.
//!
//! Aturan batas (lihat docs/arsitektur-kotlin.md):
//! - Rust pemilik scene; Kotlin hanya memegang handle buram (i64).
//! - API kasar ber-batch: satu panggilan = satu aksi pengguna atau satu
//!   ringkasan untuk digambar UI. Tidak ada panggilan per-vertex.
//! - Tidak ada egui/wgpu di crate ini.

use taliat3d_core::{export_obj, load_project, save_project, Scene};

/// Ringkasan satu objek untuk daftar di UI Kotlin.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectInfo {
    pub name: String,
    pub vertices: usize,
    pub active: bool,
}

/// Mesin di balik handle: scene + (nanti) history/viewport state.
/// Kotlin tidak pernah melihat isi struct ini.
pub struct Engine {
    scene: Scene,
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
        }
    }

    /// Tambah primitive berdasarkan nama UI: sphere/cube/cylinder/cone/
    /// plane/torus. Objek baru jadi aktif (perilaku core).
    pub fn add_primitive(&mut self, kind: &str) -> Result<(), String> {
        match kind {
            "sphere" => self.scene.add_sphere(),
            "cube" => self.scene.add_cube(),
            "cylinder" => self.scene.add_cylinder(),
            "cone" => self.scene.add_cone(),
            "plane" => self.scene.add_plane(),
            "torus" => self.scene.add_torus(),
            other => return Err(format!("Primitive tidak dikenal: {other}")),
        }
        Ok(())
    }

    /// Template karakter 6 objek; mengembalikan jumlah yang ditambah.
    pub fn add_character(&mut self) -> usize {
        self.scene.add_character()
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
        {
            return false;
        }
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
        self.scene.active_mut().color = rgb.map(|v| v.clamp(0.0, 1.0));
        true
    }

    pub fn subdivide_active(&mut self) -> Result<usize, String> {
        self.scene.subdivide_active()
    }

    pub fn remesh_active(&mut self) -> Result<usize, String> {
        self.scene.remesh_active()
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
        self.scene = load_project(text)?;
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

use jni::objects::{JClass, JString};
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
}
