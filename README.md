# Taliat3D

![Logo Taliat3D: kubus tanah liat oranye di latar gelap](assets/logo.png)

Aplikasi Android modeling + sculpting 3D di HP, full Rust — singkatan dari
**Tanah Liat 3D**. Dirancang ringan dan sentuh-pertama, target lancar di HP
kelas Helio G99. Hasil kerja bisa diekspor (OBJ/STL/glTF) dan dilanjutkan di
Blender desktop.

Status: **v1.6.1 — perbaikan keamanan server MCP (validasi Host
IP/localhost/*.ts.net, cap batch 32 + antrean perintah terbatas,
batas laju token salah per IP, penanda uji hanya build debug) di atas
v1.6.0 server MCP tertanam di aplikasi (toggle File >
Server MCP, default mati, token wajib) dan v1.5.1 kualitas+bukti: inisialisasi grafis async di
thread pekerja (startup tidak memblokir UI/input, anti dialog ANR di
GPU lambat), tekstur diffuse sRGB + mipmap trilinear, dan smoke test
emulator yang menunggu frame pertama, menggagalkan dialog ANR, serta
mengimpor kubus bertekstur dan memverifikasi teksturnya terlihat di
screenshot**. Di atas v1.5 tekstur (impor OBJ+PNG/JPG multi-file,
tekstur per bagian) dan v1.4 UI ala Blender (landscape/portrait
mengikuti sistem); tampilan bertekstur v1.5 belum terbukti screenshot
emulator (dialog ANR SwiftShader) dan belum ada hasil tes v1.5 di HP
pemilik — v1.5.1 dibuat untuk membuktikan keduanya. Riwayat lama:
v1.1 — perbaikan UI dari screenshot HP: panel atas ringkas
(mode satu baris gulir, menu File terlipat), panel bawah bisa
dilipat (Sembunyi/Tampil) dan maks 45% layar dengan scroll internal,
viewport selalu minimal 40% layar, gizmo/tulang hanya digambar di
area viewport**. Di atas tonggak v1.0: modeling + sculpt +
vertex paint + rigging + animasi keyframe + render ringan +
compositing (mode Render: preset Studio/Outdoor/Malam, cahaya
3 titik, bayangan lantai, grading, ekspor PNG).
MCP server
sempat ditunda, lalu dimasukkan di v1.6 atas permintaan pemilik. v0.1 dan v0.2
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


## Server MCP (v1.6)

AI bisa membuat/mengubah bentuk 3D langsung di scene yang sedang
dibuka, hasilnya terlihat real-time di layar. Servernya jalan di
dalam aplikasi di HP ini — bukan VPS, bukan server internet publik.

1. Buka menu **File** → bagian **Server MCP** → tap toggle untuk
   menyalakan. Status menunjukkan alamat + port (8765, endpoint
   `/mcp`). Alamat Tailscale (100.x) mungkin tidak terdeteksi
   otomatis; lihat aplikasi Tailscale untuk alamatnya, port dan
   endpoint sama.
2. Salin **token akses** yang ditampilkan (tombol Salin token).
   Semua request tanpa token yang benar ditolak (401). Tombol Buat
   ulang token mengganti token dan token lama langsung tidak berlaku.
3. Hubungkan klien MCP (streamable HTTP) ke alamat itu, contoh
   konfigurasi:

```json
{
  "mcpServers": {
    "taliat3d": {
      "type": "http",
      "url": "http://100.x.y.z:8765/mcp",
      "headers": { "Authorization": "Bearer TOKEN_DARI_APLIKASI" }
    }
  }
}
```

Contoh curl (initialize, lalu tambah kubus):

```bash
curl -s http://100.x.y.z:8765/mcp \
  -H "Authorization: Bearer TOKEN_DARI_APLIKASI" \
  -H "Content-Type: application/json" \
  -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"curl","version":"0"}}}'

curl -s http://100.x.y.z:8765/mcp \
  -H "Authorization: Bearer TOKEN_DARI_APLIKASI" \
  -H "Content-Type: application/json" \
  -d '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"add_primitive","arguments":{"type":"cube","position":[2,0.5,0],"color":[1,0,0]}}}'
```

Tools: `scene_info`, `add_primitive`
(cube/sphere/cylinder/cone/plane/torus), `set_transform`,
`set_color`, `duplicate_object`, `delete_object`, `select_object`,
`sculpt`, `undo`, `redo`, `subdivide`, `remesh`, `mirror_object`,
`export_obj`, `save_draft`. Setiap mutasi satu langkah undo di aplikasi.

**Peringatan keamanan:** server hanya jalan saat toggle menyala dan
aplikasi di depan, tapi koneksinya HTTP biasa (tidak terenkripsi):
di Wi-Fi asing token bisa disadap orang lain di jaringan yang sama,
dan siapa pun yang tahu token bisa mengubah scene. Hanya nyalakan
lewat Tailscale atau Wi-Fi tepercaya, jangan bagikan token, dan
matikan bila tidak dipakai. Request dengan Host selain IP literal /
localhost / *.ts.net ditolak, batch dibatasi 32 item, dan alamat
yang berulang kali salah token dikunci sementara.

## Cara pakai dasar

- **Panel**: mode (Objek/Sculpt/Paint/Pose-Animasi/Render) di baris
  atas yang bisa digeser menyamping; **File** membuka lipatan
  Ekspor/Impor/Slot/Simpan/Buka. Panel bawah maks 45% tinggi layar
  dan isinya digulir; tombol **Sembunyi/Tampil** di header panel
  bawah melipatnya jadi satu baris supaya viewport lega. Viewport
  selalu kebagian minimal 40% layar, dan panah gizmo/garis tulang
  hanya tampil di area viewport (tidak menimpa panel).

- **Bikin karakter**: tap **+ Karakter** untuk susunan awal Kepala,
  Badan, Lengan Kiri/Kanan, Kaki Kiri/Kanan (Kepala aktif, Symmetry X
  langsung menyala). Sculpt tiap bagian, **Detail+** untuk menambah
  kepadatan mesh sebelum detail wajah/rambut/baju, **Detail-** untuk
  menguranginya lagi, lalu mode **Paint** untuk mewarnai kulit, mata,
  rambut, dan pakaian langsung di permukaan. Template karakter
  langsung dapat **rig** (Pinggul, Dada, Kepala, lengan atas/bawah,
  paha/betis kiri-kanan) dengan skinning otomatis, jadi sesudah
  sculpt bisa masuk mode **Pose**. **Gabung** bila ingin
  menyatukannya jadi satu mesh sebelum ekspor (rig dibuang saat
  gabung; buat **Rig Otomatis** lagi untuk mesh gabungan).
- **Mode Pose/Animasi**: tap nama tulang untuk menjadikannya aktif
  (tulang tampil sebagai garis kuning di viewport, yang aktif putih
  + berlabel), putar slider rotasi X/Y/Z untuk mem-pose; anak
  tulang ikut induknya. **Reset Pose** mengembalikan mesh persis
  ke bentuk bind. Objek tanpa rig: tombol **Rig Otomatis** membuat
  skeleton proporsional bounding box objek aktif + skinning bobot
  dua tulang terdekat. Rig + pose tersimpan di file proyek (blok
  opsional; file lama tanpa rig tetap terbaca, file ber-rig tidak
  bisa dibuka versi sebelum v0.8). Sculpt/transform objek sebaiknya
  sesudah Reset Pose; Detail+/Detail-/Remesh otomatis me-reset pose
  dan mengikat ulang. Satu jari di mode Pose = orbit.
- **Mode Paint**: usap permukaan untuk mewarnai vertex dengan warna
  aktif dari baris **Warna** (preset atau picker Bebas); ukuran &
  kekuatan cat dari slider, Symmetry X mencerminkan stroke, area
  termask tidak ikut terwarnai. Warna cat tersimpan di file proyek
  dan ikut ekspor OBJ (`v x y z r g b`) serta glTF (`COLOR_0`).
- **Mode Sculpt** (awal): usap satu jari di objek untuk membentuk.
  Brush: Draw (menonjolkan searah permukaan), Smooth (menghaluskan),
  Grab (menarik), Inflate (mengembang sepanjang normal),
  Flatten (meratakan ke bidang singgung), Crease (lekukan tajam),
  Pinch (menarik ke pusat stroke, mempertajam tepi),
  Clay (membangun lapisan rata berbatas tinggi),
  Snake Hook (menarik permukaan mengikuti stroke seperti tentakel).
  **Mask**: nyalakan toggle Mask lalu usap untuk menandai area
  terlindungi (tampil lebih gelap, tidak diubah brush apa pun);
  **Hapus Mask** membersihkannya. Mask tersimpan di file proyek.
  Atur ukuran & kekuatan brush dengan slider bawah. **Symmetry X**:
  stroke dicerminkan terhadap bidang X objek, untuk bentuk simetris
  kiri-kanan.
- **Dua jari**: orbit + pinch zoom, di mode apa pun.
- **Mode Objek**: satu jari orbit; seret panah gizmo X/Y/Z (merah/hijau/
  biru) di pusat objek aktif untuk geser/putar/skala sepanjang sumbu
  (tombol Geser/Putar/Skala di panel bawah); slider bawah tetap ada
  sebagai cadangan. Sumbu yang terakhir disentuh ditandai garis putih
  + label X/Y/Z; di mode Putar tampil ring lingkaran tiap sumbu
  (visual saja, yang diseret tetap panahnya).
- **+ Sphere / + Cube / + Cyl / + Cone / + Plane / + Torus**, **Ganti**,
  **Hapus** di panel bawah. Objek aktif tampil lebih terang.
- **Daftar objek** di panel bawah: tap nama objek untuk menjadikannya aktif.
- **Duplikat** menyalin objek aktif (digeser sedikit, jadi objek
  aktif); **Mirror X/Y/Z** membuat objek baru hasil cermin objek aktif
  terhadap bidang sumbu tersebut lewat titik asal, lalu menjadikannya
  aktif. Keduanya bisa di-undo.
- **Warna**: swatch preset sekali tap, atau warna bebas lewat color
  picker **Bebas** di baris yang sama, untuk objek aktif (di mode
  Paint: warna cat); tersimpan di file proyek dan ikut ekspor OBJ
  (komentar `taliat3d-color` + `usemtl`, plus vertex color bila dicat).
- **Tampilan**: Tanah Liat / Kulit / Logam — preset shading viewport
  (ambient/diffuse/specular/fresnel sederhana), hanya tampilan,
  tidak mengubah mesh atau file ekspor.
- **Mode Render**: hasil bersih tanpa grid/penanda objek aktif.
  Preset **Studio / Outdoor / Malam**, latar **Gelap / Terang /
  Gradien**, slider cahaya **key/fill/rim**, **bayangan lantai**
  (blob shadow elips di dasar scene), dan compositing ringan di
  shader: **exposure** (tone mapping filmic sederhana), **kontras**,
  **saturasi**, **vignette**. Satu jari orbit untuk membingkai.
  **Ekspor PNG** me-render offscreen (tanpa panel) ke
  `taliat3d.png` di folder ekspor yang sama, sisi terpanjang maks
  1280 px.
- **Remesh** di panel bawah: subdivisi sekali (bila masih di bawah
  batas 250.000 vertex) lalu penghalusan Taubin terbatas supaya
  topologi lebih rata untuk sculpt berikutnya; area termask dan tepi
  terbuka tidak digerakkan. Ini bukan voxel remesh: tidak menutup
  lubang dan tidak menyatukan permukaan yang bersinggungan.
  **Gabung**: menyatukan semua objek jadi satu mesh (transform
  diterapkan, nama/warna objek aktif). Keduanya bisa di-undo.
- **Detail+** di panel bawah: membagi tiap segitiga objek aktif jadi 4
  (titik tengah bersama, tanpa retak) supaya sculpt lebih halus;
  ditolak dengan pesan bila hasilnya melebihi 250.000 vertex.
  **Detail-**: decimation sederhana berbasis penggabungan vertex
  grid (detail halus bisa hilang). Keduanya bisa di-undo, dan jumlah
  vertex objek aktif + total scene tampil di panel bawah.
- **Undo / Redo** di panel atas (riwayat sampai 30 langkah per arah).
- **Ekspor OBJ**: menyimpan `taliat3d.obj`; **Ekspor STL**: menyimpan
  `taliat3d.stl` di folder yang sama (mis. untuk 3D printing);
  **Ekspor glTF**: menyimpan `taliat3d.gltf` (JSON + buffer tertanam,
  mesh + warna material, untuk dibuka di Blender/viewer glTF);
  **Impor OBJ + tekstur**: lewat pemilih file Android (SAF), bisa
  memilih file `.obj` beserta gambar `.png`/`.jpg` pendampingnya
  sekaligus (mendukung UV & tekstur per bagian), atau gambar saja
  untuk dipasang ke objek aktif;
  **Simpan/Buka**:
  `taliat3d-project-1.txt` / `-2.txt` / `-3.txt` sesuai pemilih
  **Slot: 1 2 3** di panel atas (file lama `taliat3d-project.txt`
  tidak lagi dibaca; draft autosave tetap file terpisah).
  Aplikasi mencoba folder
  `Download/Taliat3D` dulu; bila ditolak Android (scoped storage),
  jatuh ke `Android/data/com.pedjoeangsolo.taliat3d/files/Taliat3D`.
  Path persisnya selalu ditampilkan di panel atas setelah berhasil/gagal.

## Batasan saat ini

- Primitive sphere/cube/cylinder/cone/plane/torus; remesh masih
  sederhana (subdivisi + penghalusan, bukan voxel/adaptif), sculpt
  tetap kasar sebelum di-subdivide/remesh.
- Gizmo sentuh: panah sumbu + penanda sumbu aktif + ring putar visual,
  belum kubus skala dan ring belum bisa diseret langsung; sumbu yang
  menghadap kamera sulit diseret, orbit sedikit dulu.
- Rigging sederhana: satu skeleton per scene, bobot otomatis dua
  tulang terdekat (belum weight paint manual), rotasi pose saja
  (belum geser tulang atau IK). Animasi keyframe rotasi per tulang
  dengan interpolasi linear (belum kurva easing, geser posisi
  tulang/root motion, atau banyak klip). Ekspor OBJ/STL/glTF
  menulis mesh ter-pose saat itu, belum menyertakan skeleton
  maupun animasi (ekspor glTF ber-skin/animasi masuk roadmap).
- Vertex paint per-vertex (ketajaman warna mengikuti kepadatan mesh);
  tekstur diffuse PNG/JPG + UV sudah didukung lewat impor OBJ, namun
  belum ada UV unwrap/texture paint langsung atau edit mode. Render
  adalah real-time ringan (bukan path tracing ala Cycles): bayangan
  blob sederhana, belum bayangan dari cahaya, refleksi lingkungan,
  atau depth of field. PNG hasil ekspor tanpa kompresi DEFLATE (file
  lebih besar dari PNG biasa) dan dibatasi 1280 px sisi terpanjang.
  Detail- adalah penggabungan vertex grid kasar, bukan multires
  sejati: naik-turun Detail tidak mengembalikan bentuk persis.
  Tampilan material adalah preset shading, bukan shader node.
- Symmetry sculpt baru sumbu X; mirror per objek aktif saja.
- Nama file ekspor tetap; proyek 3 slot tetap (menimpa slot yang sama).
- Panel egui masih sementara (spike kulit Kotlin terpisah); di
  landscape pendek panel atas/bawah digulir dan viewport tetap
  minimal 40%, tapi kontrol yang jauh perlu digulir dulu.
- Satu APK arm64 saja (HP 64-bit); emulator x86_64 hanya untuk smoke test CI.

## Referensi fitur

Prisma3D (Android) dan Blender dipakai hanya sebagai referensi UX/fitur:
Prisma3D untuk pola modeling sentuh di HP (toolbar bawah, gizmo transform,
daftar objek, material sederhana), Blender untuk konsep mode objek/sculpt
dan brush. Clean-room: tidak ada kode, aset, atau ikon mereka yang disalin.

## Struktur

- `crates/core` (`taliat3d-core`) — mesh, primitive (sphere, cube,
  cylinder, cone, plane, torus), subdivisi, scene/objek + warna,
  duplikat, mirror, gabung objek, remesh sederhana, template
  karakter, rigging (skeleton + skinning CPU bobot otomatis +
  pose/reset), animasi keyframe (interpolasi linear, loop, preset
  jalan), decimation grid, raycast,
  brush sculpt (Draw/Smooth/Grab/Inflate/Flatten/Crease/Pinch/Clay/
  Snake Hook) + Symmetry X + Mask + Vertex Paint per-vertex, undo,
  ekspor OBJ (termasuk vertex color)/STL/glTF (COLOR_0)/PNG
  (encoder RGBA manual), impor OBJ,
  simpan/buka proyek (file lama tanpa warna/mask/cat/rig/animasi tetap terbaca).
  Murni Rust, tanpa dependensi grafis/Android.
- `crates/app` (`taliat3d-app`) — aplikasi wgpu + winit + egui;
  mode Render (cahaya 3 titik, latar gradien, blob shadow, grading
  di shader, ekspor PNG offscreen); `android_main` via
  android-activity (GameActivity), desktop untuk dev.
- `android/` — wrapper Gradle minimal (package
  `com.pedjoeangsolo.taliat3d`, minSdk 26, targetSdk 35) membungkus
  `libtaliat3d_app.so` hasil cargo-ndk; ikon launcher (mipmap +
  adaptive icon) di `android/app/src/main/res/`.
- `crates/ffi` (`taliat3d-ffi`) + `android-kotlin/` — **spike kulit
  Kotlin** (inti Rust + kulit Kotlin tipis, egui sementara): API kasar
  ber-batch bebas egui + JNI `NativeBridge` + panel native sederhana
  dengan viewport placeholder. Terpisah dari aplikasi v1.1 yang jalan
  (applicationId `...taliat3d.spike`); rencana dan checklist paritas
  di `docs/arsitektur-kotlin.md`.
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

## Roadmap (di luar v1.1)

- Gizmo transform sentuh penuh (ring bisa diseret, kubus skala)
- Voxel remesh / subdivisi adaptif
- Brush Blender lain, symmetry sumbu Y/Z
- MCP server tertanam di aplikasi (sudah masuk v1.6 atas permintaan
  pemilik; lihat bagian Server MCP di atas)
- Material lebih kaya, tekstur/UV
- Edit mode vertex/edge/face
- Ekspor glTF ber-skin + animasi, kurva easing, weight paint manual, IK

## Lisensi

MIT — lihat [LICENSE](LICENSE).
