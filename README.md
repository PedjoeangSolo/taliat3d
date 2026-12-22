# Taliat3D

Aplikasi Android modeling + sculpting 3D di HP, full Rust — singkatan dari
**Tanah Liat 3D**. Dirancang ringan dan sentuh-pertama, target lancar di HP
kelas Helio G99. Hasil kerja bisa diekspor (OBJ/STL) dan dilanjutkan di
Blender desktop.

Status: **Tahap 0 (kerangka)** — workspace Rust + crate inti mesh.
Belum ada viewport/APK.

## Struktur

- `crates/core` (`taliat3d-core`) — mesh (vertex/index/normal), primitive
  cube & UV sphere, nanti operasi sculpt + undo. Murni Rust, tanpa
  dependensi grafis/Android, ada unit test.
- `crates/app` (`taliat3d-app`) — placeholder aplikasi. Nanti: viewport
  wgpu + winit + egui, dibungkus ke Android via cargo-ndk.

Rencana lengkap: dokumen rencana MVP (23 Desember 2026).

## Menjalankan test

```sh
cargo test -p taliat3d-core
cargo run -p taliat3d-app   # placeholder, mencetak statistik primitive
```

## Lisensi

MIT — lihat [LICENSE](LICENSE).
