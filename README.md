# Taliat3D

Aplikasi Android modeling + sculpting 3D di HP, full Rust — singkatan dari
**Tanah Liat 3D**. Dirancang ringan dan sentuh-pertama, target lancar di HP
kelas Helio G99. Hasil kerja bisa diekspor (OBJ) dan dilanjutkan di
Blender desktop.

Status: **v0.2 — primitive & brush lebih lengkap, warna per objek,
daftar objek, impor OBJ**. v0.1 sudah dites normal di Tecno Pova 7 4G
(Android 16); APK arm64 dibangun dan diverifikasi di GitHub Actions,
termasuk smoke test emulator (install, launch, tap/swipe, tanpa crash).

## Download & install APK

1. Buka tab **Actions** repo ini → workflow **Android APK** → run terbaru
   yang hijau.
2. Unduh artifact **taliat3d-debug-apk**, ekstrak, dapat `app-debug.apk`.
3. Install di HP Android arm64 (minSdk 26 / Android 8+). Ini APK debug
   untuk install manual, bukan rilis Play Store; Android akan minta izin
   install dari sumber ini.

## Cara pakai dasar

- **Mode Sculpt** (awal): usap satu jari di objek untuk membentuk.
  Brush: Draw (menonjolkan searah permukaan), Smooth (menghaluskan),
  Grab (menarik), Inflate (mengembang sepanjang normal),
  Flatten (meratakan ke bidang singgung).
  Atur ukuran & kekuatan brush dengan slider bawah.
- **Dua jari**: orbit + pinch zoom, di mode apa pun.
- **Mode Objek**: satu jari orbit; slider bawah untuk geser/putar/skala
  objek aktif.
- **+ Sphere / + Cube / + Cylinder / + Cone / + Plane**, **Ganti objek**,
  **Hapus** di panel bawah. Objek aktif tampil lebih terang.
- **Daftar objek** di panel bawah: tap nama objek untuk menjadikannya aktif.
- **Warna**: preset material sekali tap untuk objek aktif; tersimpan di
  file proyek dan ikut ekspor OBJ (komentar `taliat3d-color` + `usemtl`).
- **Undo** di panel atas (riwayat sampai 30 langkah).
- **Ekspor OBJ**: menyimpan `taliat3d.obj`; **Impor OBJ**: membaca
  `taliat3d.obj` dari folder yang sama menjadi objek baru (vertex+face,
  material/UV diabaikan, semua objek di file digabung jadi satu);
  **Simpan/Buka**:
  `taliat3d-project.txt`. Aplikasi mencoba folder
  `Download/Taliat3D` dulu; bila ditolak Android (scoped storage),
  jatuh ke `Android/data/com.pedjoeangsolo.taliat3d/files/Taliat3D`.
  Path persisnya selalu ditampilkan di panel atas setelah berhasil/gagal.

## Batasan v0.2

- Primitive sphere/cube/cylinder/cone/plane; belum subdivisi/remesh,
  jadi sculpt di cube/cylinder/cone terasa kasar (vertex sedikit).
- Transform lewat slider, belum gizmo sentuh.
- Warna material preset saja; belum tekstur/UV, edit mode,
  rigging, animasi, render realistis.
- Impor OBJ dasar: hanya vertex+face, satu objek gabungan per file.
- Nama file ekspor/proyek tetap (menimpa file sebelumnya).
- Satu APK arm64 saja (HP 64-bit); emulator x86_64 hanya untuk smoke test CI.

## Referensi fitur

Prisma3D (Android) dan Blender dipakai hanya sebagai referensi UX/fitur:
Prisma3D untuk pola modeling sentuh di HP (toolbar bawah, gizmo transform,
daftar objek, material sederhana), Blender untuk konsep mode objek/sculpt
dan brush. Clean-room: tidak ada kode, aset, atau ikon mereka yang disalin.

## Struktur

- `crates/core` (`taliat3d-core`) — mesh, primitive (sphere, cube,
  cylinder, cone, plane), scene/objek + warna, raycast, brush sculpt
  (Draw/Smooth/Grab/Inflate/Flatten), undo, ekspor/impor OBJ,
  simpan/buka proyek (file lama tanpa warna tetap terbaca).
  Murni Rust, tanpa dependensi grafis/Android.
- `crates/app` (`taliat3d-app`) — aplikasi wgpu + winit + egui;
  `android_main` via android-activity (GameActivity), desktop untuk dev.
- `android/` — wrapper Gradle minimal (package
  `com.pedjoeangsolo.taliat3d`, minSdk 26, targetSdk 35) membungkus
  `libtaliat3d_app.so` hasil cargo-ndk.
- `.github/workflows/android.yml` — build + verifikasi APK arm64
  (artifact `taliat3d-debug-apk`) dan job smoke test emulator x86_64
  terpisah yang tidak memblokir artifact.

## Tes

```sh
cargo test -p taliat3d-core   # sculpt, raycast, transform, undo, OBJ, proyek
cargo test -p taliat3d-app --lib  # logika kamera/gesture/matrik tanpa layar
```

Di CI: workflow Android memeriksa APK (ada, ukuran, package/minSdk,
signature debug, `lib/arm64-v8a/libtaliat3d_app.so` di dalam APK) dan
menjalankan smoke test emulator (install, launch, tap/swipe, screenshot,
logcat) sebagai job terpisah `continue-on-error` — GPU runner bisa tidak
mendukung wgpu, jadi kegagalan emulator bukan bukti aplikasi rusak di HP.

## Roadmap (di luar v0.2)

- Gizmo transform sentuh penuh (ala Prisma3D)
- Subdivisi/remesh supaya sculpt primitive kasar jadi halus
- Brush Crease dan brush Blender lain
- Warna bebas (color picker), material lebih kaya
- Edit mode vertex/edge/face, ekspor STL/glTF
- Tekstur/UV, rigging, animasi

## Lisensi

MIT — lihat [LICENSE](LICENSE).
