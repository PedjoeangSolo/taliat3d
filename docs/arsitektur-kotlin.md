# Arsitektur: inti Rust + kulit Kotlin

Keputusan pemilik (2026-12-23): Taliat3D diarahkan jadi Prisma3D yang
lebih ringan. Rumusnya **inti Rust murni, kulit Kotlin tipis** — bukan
pure Rust di semua lapisan. egui yang sekarang dipakai aplikasi v0.7
bersifat sementara (HUD/debug), bukan fondasi UI jangka panjang.
Migrasi tidak dilakukan sekaligus: spike membuktikan jalur, paritas
dicapai bertahap, baru pindah sekali jalan. Aplikasi v0.7 (`android/` +
`crates/app`) tetap yang dipakai sampai kulit Kotlin setara.

## Batas Rust / Kotlin

Rust (`crates/core` + `crates/ffi`, nanti viewport wgpu) memegang:

- Scene/mesh, sculpting, akselerasi spasial, undo, simpan/buka,
  impor/ekspor (OBJ/STL/glTF), subdivisi/remesh/decimation.
- Nanti: skinning/animasi, logika viewport, render real-time.
- Kepemilikan data: Rust pemilik scene. Kotlin hanya memegang handle
  buram (`Long`/`i64`) dari `nativeCreate`, dibebaskan `nativeDestroy`.

Kotlin (`android-kotlin/`) memegang:

- Activity/lifecycle, panel dan daftar objek, slider/tombol native.
- File picker/SAF, izin, insets status/gesture bar, keyboard,
  aksesibilitas, rasa native Android.

Aturan jembatan JNI:

- Kasar dan ber-batch: satu panggilan = satu aksi pengguna atau satu
  ringkasan untuk UI. Tidak ada panggilan per-vertex/per-frame dari
  Kotlin; data panas (buffer GPU, brush lokal) tidak menyeberang JNI.
- String hanya untuk ringkasan kecil dan file (proyek/OBJ) — itu
  operasi sesekali, bukan jalur panas.
- Fungsi JNI aman terhadap handle 0 (rotasi layar/destroy), error
  dikembalikan sebagai pesan untuk UI, bukan crash.
- Crate `jni` dipakai (bukan tabel fungsi manual) supaya tidak ada
  indeks JNI yang disalin tangan.

Yang menentukan ringan di Helio G99/G100, berurutan: jalur data panas
(layout rapat, nol alokasi per frame, brush lokal, unggah GPU hanya
rentang kotor), anggaran poligon adaptif + batas resolusi/MSAA Mali,
lalu undo delta/autosave tanpa salinan scene penuh. Bahasa UI bukan
penentunya; kulit Kotlin dipilih untuk rasa native, bukan kecepatan.

## Status spike (fase ini)

- [x] `crates/ffi`: API kasar bebas egui (handle, primitive/karakter,
      daftar objek, aktif, transform derajat, warna, subdivisi/remesh,
      ekspor OBJ, simpan/buka proyek) + unit test Rust.
- [x] JNI tipis `NativeBridge` (Kotlin) ↔ simbol `Java_..._NativeBridge_*`.
- [x] `android-kotlin/`: panel native sederhana, viewport placeholder
      SurfaceView. applicationId terpisah, tidak menimpa v0.7.
- [x] CI: job non-blocking `ffi-spike` (cargo test ffi + cek sintaks
      Kotlin bila kotlinc tersedia di runner).
- [ ] APK spike terbuild dan terpasang di HP asli (belum terbukti lokal:
      mesin dev tidak punya Android SDK/NDK).

## Checklist paritas (sebelum pindah dari egui)

Viewport & sentuh:

- [ ] SurfaceView + wgpu: surface lifecycle (buat/resize/hancur),
      render scene dari Rust, kamera orbit/pinch.
- [ ] Sculpt sentuh (raycast + brush + symmetry + mask + paint)
      lewat event batch, bukan per-vertex.
- [ ] Gizmo transform sentuh + slider cadangan.

Panel (Kotlin native):

- [ ] Mode Objek/Sculpt/Paint, grid brush, slider ukuran/kekuatan.
- [ ] Daftar objek, tambah primitive/karakter, duplikat/mirror/gabung,
      Detail+/Detail-/Remesh, warna preset + picker.
- [ ] Slot proyek 1/2/3, ekspor OBJ/STL/glTF, impor OBJ via SAF.
- [ ] Undo, autosave draft, pemulihan sesudah proses dibunuh.
- [ ] Insets aman, target sentuh ≥40dp, tema gelap.

Sesudah paritas: ganti `android/` dengan kulit Kotlin sekali jalan,
egui tinggal HUD/debug atau dibuang. Fitur baru sebelum itu masuk core
dengan API bebas egui (seperti `crates/ffi`), jangan tambah UI egui
yang dalam.

## Fase berikutnya

1. Build APK spike di CI (cargo-ndk ffi + gradle android-kotlin),
   pasang di Pova 7 berdampingan dengan v0.7, buktikan tombol/daftar.
2. SurfaceView + wgpu di `crates/ffi` (atau crate viewport terpisah):
   Kotlin menyerahkan Surface, Rust menggambar; ukur FPS/panas.
3. Panel penuh + SAF, kejar checklist paritas di atas.
4. Pindah sekali jalan; MCP tetap ditunda sampai aplikasi siap pakai.
