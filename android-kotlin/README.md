# Spike kulit Kotlin

Modul Android terpisah yang membuktikan jalur **Kotlin → JNI → inti Rust**
(`crates/ffi`). Ini BUKAN pengganti `android/` — aplikasi v0.7 yang jalan
tidak disentuh, dan spike memakai `applicationId`
`com.pedjoeangsolo.taliat3d.spike` supaya bisa terpasang berdampingan.

Yang sudah jalan di spike:

- `SurfaceView` tersambung langsung ke renderer **wgpu** di `crates/ffi`
  (`ANativeWindow_fromSurface` -> `wgpu::Surface`) dengan **grid lantai +
  sumbu XYZ**, orbit 1 jari, **pan + pinch zoom 2 jari**, Reset Kamera,
  dan **mode Sculpt** sentuh (`draw`/`smooth`/`inflate`/`crease`/
  `flatten`/`pinch`/`clay` + `Sym X` + slider ukuran & kekuatan brush).
- UI Kotlin native **tema gelap** (insets aman, target sentuh ≥44dp, bar
  gulir horizontal, panel bawah bisa dilipat): daftar objek, tambah
  primitive lengkap (`Sphere`/`Cube`/`Cyl`/`Cone`/`Torus`/`Karakter`),
  Detail+/Remesh/Duplikat/Hapus, 6 swatch warna cepat, dan Undo/Redo.
- Dibangun otomatis di GitHub Actions (artifact `taliat3d-kotlin-spike-apk`).

Yang BELUM:

- Belum ada gizmo sentuh, slider transform numerik di UI (fungsi JNI
  transform sudah ada), file picker/SAF, atau autosave.

Build manual (butuh Android SDK + NDK + cargo-ndk):

```sh
cargo ndk -t arm64-v8a -o android-kotlin/app/src/main/jniLibs \
  build --release -p taliat3d-ffi --lib
gradle -p android-kotlin assembleDebug
```

Rencana lengkap dan checklist paritas: `docs/arsitektur-kotlin.md`.
