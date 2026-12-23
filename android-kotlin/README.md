# Spike kulit Kotlin

Modul Android terpisah yang membuktikan jalur **Kotlin → JNI → inti Rust**
(`crates/ffi`). Ini BUKAN pengganti `android/` — aplikasi v0.7 yang jalan
tidak disentuh, dan spike memakai `applicationId`
`com.pedjoeangsolo.taliat3d.spike` supaya bisa terpasang berdampingan.

Yang sudah jalan di spike:

- `MainActivity` Kotlin dengan panel native: daftar objek (tap = aktif),
  tombol + Sphere / + Karakter / Subdivide / Remesh, status jumlah vertex.
- Semua aksi mengubah scene sungguhan di Rust lewat `NativeBridge`
  (handle buram, API kasar ber-batch).

Yang BELUM (jujur):

- Viewport masih placeholder `SurfaceView` berwarna + teks status.
  wgpu menggambar ke surface itu fase berikutnya.
- Belum ada sculpt sentuh, gizmo, slider transform/warna di UI
  (fungsi JNI-nya sudah ada), file picker/SAF, atau autosave.
- APK spike belum terbuild di mesin dev ini (tidak ada Android SDK/NDK
  lokal); build dibuktikan lewat CI/manual dengan langkah di bawah.

Build manual (butuh Android SDK + NDK + cargo-ndk):

```sh
cargo ndk -t arm64-v8a -o android-kotlin/app/src/main/jniLibs \
  build --release -p taliat3d-ffi --lib
gradle -p android-kotlin assembleDebug
```

Rencana lengkap dan checklist paritas: `docs/arsitektur-kotlin.md`.
