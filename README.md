# Taliat3D

Aplikasi Android modeling + sculpting 3D di HP, full Rust — singkatan dari
**Tanah Liat 3D**. Dirancang ringan dan sentuh-pertama, target lancar di HP
kelas Helio G99. Hasil kerja bisa diekspor (OBJ) dan dilanjutkan di
Blender desktop.

Status: **v0.1 — aplikasi + build APK lewat GitHub Actions**. Inti (scene,
sculpt, undo, ekspor, simpan/buka) teruji unit test; aplikasi wgpu/egui
sudah ditulis dan lulus `cargo check` di host. APK arm64 dibangun dan
diverifikasi di GitHub Actions; rasa sentuhan dan performa di Helio G99
asli tetap harus dibuktikan di HP.

## Download & install APK

1. Buka tab **Actions** repo ini → workflow **Android APK** → run terbaru
   yang hijau.
2. Unduh artifact **taliat3d-debug-apk**, ekstrak, dapat `app-debug.apk`.
3. Install di HP Android arm64 (minSdk 26 / Android 8+). Ini APK debug
   untuk install manual, bukan rilis Play Store; Android akan minta izin
   install dari sumber ini.

## Cara pakai dasar

- **Mode Sculpt** (awal): usap satu jari di sphere untuk membentuk.
  Brush: Draw (menonjolkan), Smooth (menghaluskan), Grab (menarik).
  Atur ukuran & kekuatan brush dengan slider bawah.
- **Dua jari**: orbit + pinch zoom, di mode apa pun.
- **Mode Objek**: satu jari orbit; slider bawah untuk geser/putar/skala
  objek aktif.
- **+ Sphere / + Cube**, **Ganti objek**, **Hapus** di panel bawah.
  Objek aktif tampil lebih terang.
- **Undo** di panel atas (riwayat sampai 30 langkah).
- **Ekspor OBJ**: menyimpan `taliat3d.obj`; **Simpan/Buka**:
  `taliat3d-project.txt`. Aplikasi mencoba folder
  `Download/Taliat3D` dulu; bila ditolak Android (scoped storage),
  jatuh ke `Android/data/com.pedjoeangsolo.taliat3d/files/Taliat3D`.
  Path persisnya selalu ditampilkan di panel atas setelah berhasil/gagal.

## Batasan v0.1

- Hanya sphere & cube; belum ada cylinder/plane/cone, subdivisi/remesh.
- Transform lewat slider, belum gizmo sentuh; belum ada daftar objek visual.
- Belum ada material/warna per objek, tekstur/UV, edit mode, impor OBJ,
  rigging, animasi, render realistis.
- Nama file ekspor/proyek tetap (menimpa file sebelumnya).
- Satu APK arm64 saja (HP 64-bit); emulator x86_64 hanya untuk smoke test CI.

## Referensi fitur

Prisma3D (Android) dan Blender dipakai hanya sebagai referensi UX/fitur:
Prisma3D untuk pola modeling sentuh di HP (toolbar bawah, gizmo transform,
daftar objek, material sederhana), Blender untuk konsep mode objek/sculpt
dan brush. Clean-room: tidak ada kode, aset, atau ikon mereka yang disalin.

## Struktur

- `crates/core` (`taliat3d-core`) — mesh, primitive cube & UV sphere,
  scene/objek, raycast, brush sculpt (Draw/Smooth/Grab), undo, ekspor OBJ,
  simpan/buka proyek. Murni Rust, tanpa dependensi grafis/Android.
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

## Roadmap (di luar v0.1)

- Gizmo transform sentuh penuh dan daftar objek visual (ala Prisma3D)
- Material/warna sederhana per objek
- Primitive lain: cylinder, plane, cone; subdivisi/remesh
- Brush tambahan: Inflate, Flatten, Crease (ala Blender)
- Edit mode vertex/edge/face, impor OBJ, ekspor STL/glTF
- Tekstur/UV, rigging, animasi

## Lisensi

MIT — lihat [LICENSE](LICENSE).
