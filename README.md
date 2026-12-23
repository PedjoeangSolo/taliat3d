# Taliat3D

![Logo Taliat3D: kubus tanah liat oranye di latar gelap](assets/logo.png)

Aplikasi Android modeling + sculpting 3D di HP, full Rust — singkatan dari
**Tanah Liat 3D**. Dirancang ringan dan sentuh-pertama, target lancar di HP
kelas Helio G99. Hasil kerja bisa diekspor (OBJ/STL/glTF) dan dilanjutkan di
Blender desktop.

Status: **v0.5 — UI dipoles untuk layar HP (inset status/gesture bar,
panel ringkas, grid brush), brush Pinch + Clay, primitive Torus,
ekspor glTF**. v0.1 dan v0.2
sudah dites normal di Tecno Pova 7 4G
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
  Flatten (meratakan ke bidang singgung), Crease (lekukan tajam),
  Pinch (menarik ke pusat stroke, mempertajam tepi),
  Clay (membangun lapisan rata berbatas tinggi).
  Atur ukuran & kekuatan brush dengan slider bawah. **Symmetry X**:
  stroke dicerminkan terhadap bidang X objek, untuk bentuk simetris
  kiri-kanan.
- **Dua jari**: orbit + pinch zoom, di mode apa pun.
- **Mode Objek**: satu jari orbit; seret panah gizmo X/Y/Z (merah/hijau/
  biru) di pusat objek aktif untuk geser/putar/skala sepanjang sumbu
  (tombol Geser/Putar/Skala di panel bawah); slider bawah tetap ada
  sebagai cadangan.
- **+ Sphere / + Cube / + Cyl / + Cone / + Plane / + Torus**, **Ganti**,
  **Hapus** di panel bawah. Objek aktif tampil lebih terang.
- **Daftar objek** di panel bawah: tap nama objek untuk menjadikannya aktif.
- **Duplikat** menyalin objek aktif (digeser sedikit, jadi objek
  aktif); **Mirror X/Y/Z** membuat objek baru hasil cermin objek aktif
  terhadap bidang sumbu tersebut lewat titik asal, lalu menjadikannya
  aktif. Keduanya bisa di-undo.
- **Warna**: swatch preset sekali tap, atau warna bebas lewat color
  picker **Bebas** di baris yang sama, untuk objek aktif; tersimpan di
  file proyek dan ikut ekspor OBJ (komentar `taliat3d-color` + `usemtl`).
- **Subdivide** di panel bawah: membagi tiap segitiga objek aktif jadi 4
  (titik tengah bersama, tanpa retak) supaya sculpt lebih halus;
  ditolak dengan pesan bila hasilnya melebihi 250.000 vertex.
  Bisa di-undo.
- **Undo** di panel atas (riwayat sampai 30 langkah).
- **Ekspor OBJ**: menyimpan `taliat3d.obj`; **Ekspor STL**: menyimpan
  `taliat3d.stl` di folder yang sama (mis. untuk 3D printing);
  **Ekspor glTF**: menyimpan `taliat3d.gltf` (JSON + buffer tertanam,
  mesh + warna material, untuk dibuka di Blender/viewer glTF);
  **Impor OBJ**: membaca
  `taliat3d.obj` dari folder yang sama menjadi objek baru (vertex+face,
  material/UV diabaikan, semua objek di file digabung jadi satu);
  **Simpan/Buka**:
  `taliat3d-project-1.txt` / `-2.txt` / `-3.txt` sesuai pemilih
  **Slot: 1 2 3** di panel atas (file lama `taliat3d-project.txt`
  tidak lagi dibaca; draft autosave tetap file terpisah).
  Aplikasi mencoba folder
  `Download/Taliat3D` dulu; bila ditolak Android (scoped storage),
  jatuh ke `Android/data/com.pedjoeangsolo.taliat3d/files/Taliat3D`.
  Path persisnya selalu ditampilkan di panel atas setelah berhasil/gagal.

## Batasan v0.5

- Primitive sphere/cube/cylinder/cone/plane/torus; subdivisi manual per objek
  (belum remesh otomatis), sculpt tetap kasar sebelum di-subdivide.
- Gizmo sentuh sederhana: panah sumbu saja, tanpa ring putar/kubus skala
  dan tanpa penanda sumbu terpilih; sumbu yang menghadap kamera sulit
  diseret, orbit sedikit dulu.
- Warna material polos (preset + color picker); belum tekstur/UV,
  edit mode, rigging, animasi, render realistis.
- Symmetry sculpt baru sumbu X; mirror per objek aktif saja.
- Impor OBJ dasar: hanya vertex+face, satu objek gabungan per file.
- Nama file ekspor tetap; proyek 3 slot tetap (menimpa slot yang sama).
- Satu APK arm64 saja (HP 64-bit); emulator x86_64 hanya untuk smoke test CI.

## Referensi fitur

Prisma3D (Android) dan Blender dipakai hanya sebagai referensi UX/fitur:
Prisma3D untuk pola modeling sentuh di HP (toolbar bawah, gizmo transform,
daftar objek, material sederhana), Blender untuk konsep mode objek/sculpt
dan brush. Clean-room: tidak ada kode, aset, atau ikon mereka yang disalin.

## Struktur

- `crates/core` (`taliat3d-core`) — mesh, primitive (sphere, cube,
  cylinder, cone, plane, torus), subdivisi, scene/objek + warna,
  duplikat, mirror, raycast,
  brush sculpt (Draw/Smooth/Grab/Inflate/Flatten/Crease/Pinch/Clay)
  + Symmetry X, undo, ekspor OBJ/STL/glTF, impor OBJ,
  simpan/buka proyek (file lama tanpa warna tetap terbaca).
  Murni Rust, tanpa dependensi grafis/Android.
- `crates/app` (`taliat3d-app`) — aplikasi wgpu + winit + egui;
  `android_main` via android-activity (GameActivity), desktop untuk dev.
- `android/` — wrapper Gradle minimal (package
  `com.pedjoeangsolo.taliat3d`, minSdk 26, targetSdk 35) membungkus
  `libtaliat3d_app.so` hasil cargo-ndk; ikon launcher (mipmap +
  adaptive icon) di `android/app/src/main/res/`.
- `assets/logo.png` — logo proyek (kubus tanah liat oranye).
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

## Roadmap (di luar v0.5)

- Gizmo transform sentuh penuh (ring putar, kubus skala, penanda sumbu)
- Remesh otomatis / subdivisi adaptif
- Brush Blender lain (Snake Hook, dll.), symmetry sumbu Y/Z
- Material lebih kaya
- Edit mode vertex/edge/face
- Tekstur/UV, rigging, animasi

## Lisensi

MIT — lihat [LICENSE](LICENSE).
