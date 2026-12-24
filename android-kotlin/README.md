# Spike kulit Kotlin

Modul Android terpisah yang membuktikan jalur **Kotlin → JNI → inti Rust**
(`crates/ffi`). Ini BUKAN pengganti `android/` — aplikasi v0.7 yang jalan
tidak disentuh, dan spike memakai `applicationId`
`com.pedjoeangsolo.taliat3d.spike` supaya bisa terpasang berdampingan.

Yang sudah jalan di spike:

- `SurfaceView` tersambung langsung ke renderer **wgpu** di `crates/ffi`
  (`ANativeWindow_fromSurface` -> `wgpu::Surface`), dengan orbit 1 jari,
  pinch zoom 2 jari, dan **mode Sculpt** sentuh (`draw` / `smooth` /
  `inflate` / `crease` + `Sym X`).
- `MainActivity` Kotlin dengan panel native: daftar objek (tap = aktif),
  tombol + Sphere / + Karakter / Subdivide / Remesh / Duplikat / Hapus /
  Undo / Redo, status jumlah vertex.
- Semua aksi mengubah scene sungguhan di Rust lewat `NativeBridge`
  (handle buram, API kasar ber-batch) dan dibangun otomatis di GitHub
  Actions (artifact `taliat3d-kotlin-spike-apk`).

Yang BELUM:

- Belum ada gizmo, slider ukuran/kekuatan brush & transform/warna di UI
  (fungsi JNI transform/warna sudah ada), file picker/SAF, atau autosave.

Build manual (butuh Android SDK + NDK + cargo-ndk):

```sh
cargo ndk -t arm64-v8a -o android-kotlin/app/src/main/jniLibs \
  build --release -p taliat3d-ffi --lib
gradle -p android-kotlin assembleDebug
```

Rencana lengkap dan checklist paritas: `docs/arsitektur-kotlin.md`.
