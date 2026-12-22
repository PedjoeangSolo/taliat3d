# Taliat3D

Aplikasi Android modeling + sculpting 3D di HP, full Rust — singkatan dari
**Tanah Liat 3D**. Dirancang ringan dan sentuh-pertama, target lancar di HP
kelas Helio G99. Hasil kerja bisa diekspor (OBJ) dan dilanjutkan di
Blender desktop.

Status: **inti v0.1 selesai, aplikasi Android belum** — crate core sudah
berisi scene, sculpt brush, undo, ekspor OBJ, dan simpan/buka proyek
(18 unit test lulus). Viewport/APK masih dikerjakan; belum ada APK yang
bisa diunduh.

## Referensi fitur

Prisma3D (Android) dan Blender dipakai hanya sebagai referensi UX/fitur:
Prisma3D untuk pola modeling sentuh di HP (toolbar bawah, gizmo transform,
daftar objek, material sederhana), Blender untuk konsep mode objek/sculpt
dan brush. Clean-room: tidak ada kode, aset, atau ikon mereka yang disalin.

## Struktur

- `crates/core` (`taliat3d-core`) — mesh, primitive cube & UV sphere,
  scene/objek, raycast, brush sculpt (Draw/Smooth/Grab), undo, ekspor OBJ,
  simpan/buka proyek. Murni Rust, tanpa dependensi grafis/Android.
- `crates/app` (`taliat3d-app`) — aplikasi viewport (wgpu + winit + egui),
  dibungkus ke Android; APK debug dibangun lewat GitHub Actions.

## Roadmap (di luar v0.1)

- Gizmo transform sentuh penuh dan daftar objek visual (ala Prisma3D)
- Material/warna sederhana per objek
- Primitive lain: cylinder, plane, cone; subdivisi/remesh
- Brush tambahan: Inflate, Flatten, Crease (ala Blender)
- Edit mode vertex/edge/face, impor OBJ, ekspor STL/glTF
- Tekstur/UV, rigging, animasi

## Menjalankan test

```sh
cargo test -p taliat3d-core
```

## Lisensi

MIT — lihat [LICENSE](LICENSE).
