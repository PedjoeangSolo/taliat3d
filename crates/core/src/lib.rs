//! Inti Taliat3D: representasi mesh dan primitive dasar.
//!
//! Crate ini murni Rust tanpa dependensi grafis/Android, supaya logika
//! mesh & sculpt bisa dikembangkan dan diuji di desktop, lalu dibungkus
//! ke HP (target: lancar di Helio G99).

/// Vektor 3D sederhana `[x, y, z]`.
pub type Vec3 = [f32; 3];

/// Satu vertex: posisi + normal permukaan.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    pub position: Vec3,
    pub normal: Vec3,
}

/// Mesh segitiga terindeks.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    /// Mask sculpt per-vertex 0..1 (1 = terlindungi penuh dari brush).
    /// Kosong = belum ada mask (lazy, hemat memori/file); bila terisi
    /// panjangnya harus sama dengan `vertices`.
    pub mask: Vec<f32>,
    /// Warna vertex paint per-vertex RGB 0..1. Kosong = belum dicat
    /// (render memakai warna material objek); bila terisi panjangnya
    /// harus sama dengan `vertices`.
    pub colors: Vec<Vec3>,
    /// Koordinat UV per-vertex 0..1 (boleh di luar rentang, sampler
    /// repeat). Kosong = mesh tanpa UV; bila terisi panjangnya harus
    /// sama dengan `vertices`.
    pub uvs: Vec<[f32; 2]>,
}

impl Mesh {
    pub fn new() -> Self {
        Self::default()
    }

    /// Nilai mask vertex `i` (0 bila mask belum dibuat).
    pub fn mask_at(&self, i: usize) -> f32 {
        self.mask.get(i).copied().unwrap_or(0.0).clamp(0.0, 1.0)
    }

    /// Pastikan vec mask ada sepanjang vertices (diisi 0).
    pub fn ensure_mask(&mut self) {
        if self.mask.len() != self.vertices.len() {
            self.mask.resize(self.vertices.len(), 0.0);
        }
    }

    /// Hapus semua mask. True bila memang ada mask yang terhapus.
    pub fn clear_mask(&mut self) -> bool {
        let had = self.mask.iter().any(|&m| m > 0.0);
        self.mask.clear();
        had
    }

    /// Jumlah vertex dengan mask > 0.
    pub fn masked_count(&self) -> usize {
        self.mask.iter().filter(|&&m| m > 0.0).count()
    }

    /// Warna vertex `i`, atau `fallback` (warna material objek) bila
    /// vertex belum dicat.
    pub fn color_at(&self, i: usize, fallback: Vec3) -> Vec3 {
        self.colors.get(i).copied().unwrap_or(fallback)
    }

    /// Pastikan vec warna ada sepanjang vertices, diisi `base` untuk
    /// vertex yang belum punya warna cat.
    pub fn ensure_colors(&mut self, base: Vec3) {
        if self.colors.len() != self.vertices.len() {
            self.colors.resize(self.vertices.len(), base);
        }
    }

    /// True bila mesh punya warna cat per-vertex.
    pub fn has_colors(&self) -> bool {
        self.colors.len() == self.vertices.len() && !self.colors.is_empty()
    }

    /// True bila mesh punya UV per-vertex.
    pub fn has_uvs(&self) -> bool {
        self.uvs.len() == self.vertices.len() && !self.uvs.is_empty()
    }

    /// UV vertex `i`, atau [0,0] bila mesh tanpa UV.
    pub fn uv_at(&self, i: usize) -> [f32; 2] {
        self.uvs.get(i).copied().unwrap_or([0.0; 2])
    }

    /// Jumlah segitiga.
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// Hitung ulang normal per-vertex (rata-rata normal segitiga tetangga).
    /// Vertex yang tidak dipakai segitiga mana pun normalnya jadi nol.
    pub fn recompute_normals(&mut self) {
        for v in &mut self.vertices {
            v.normal = [0.0; 3];
        }
        for tri in self.indices.chunks_exact(3) {
            let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            let pa = self.vertices[a].position;
            let pb = self.vertices[b].position;
            let pc = self.vertices[c].position;
            let n = cross(sub(pb, pa), sub(pc, pa));
            for i in [a, b, c] {
                self.vertices[i].normal = add(self.vertices[i].normal, n);
            }
        }
        for v in &mut self.vertices {
            v.normal = normalize(v.normal);
        }
    }
}

pub fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn length(v: Vec3) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

/// Normalisasi; vektor nol tetap nol (tidak NaN).
pub fn normalize(v: Vec3) -> Vec3 {
    let l = length(v);
    if l == 0.0 {
        [0.0; 3]
    } else {
        [v[0] / l, v[1] / l, v[2] / l]
    }
}

/// Cube berpusat di origin, sisi `size`, normal datar per muka
/// (24 vertex, 36 index / 12 segitiga).
pub fn cube(size: f32) -> Mesh {
    let h = size / 2.0;
    // Setiap muka: normal + 4 sudut berlawanan arah jarum jam dari luar.
    let faces: [(Vec3, [Vec3; 4]); 6] = [
        // +X
        ([1.0, 0.0, 0.0], [[h, -h, h], [h, -h, -h], [h, h, -h], [h, h, h]]),
        // -X
        ([-1.0, 0.0, 0.0], [[-h, -h, -h], [-h, -h, h], [-h, h, h], [-h, h, -h]]),
        // +Y
        ([0.0, 1.0, 0.0], [[-h, h, h], [h, h, h], [h, h, -h], [-h, h, -h]]),
        // -Y
        ([0.0, -1.0, 0.0], [[-h, -h, -h], [h, -h, -h], [h, -h, h], [-h, -h, h]]),
        // +Z
        ([0.0, 0.0, 1.0], [[-h, -h, h], [h, -h, h], [h, h, h], [-h, h, h]]),
        // -Z
        ([0.0, 0.0, -1.0], [[h, -h, -h], [-h, -h, -h], [-h, h, -h], [h, h, -h]]),
    ];
    let mut mesh = Mesh::new();
    for (normal, corners) in faces {
        let base = mesh.vertices.len() as u32;
        for (position, uv) in corners
            .iter()
            .zip([[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]])
        {
            mesh.vertices.push(Vertex {
                position: *position,
                normal,
            });
            mesh.uvs.push(uv);
        }
        mesh.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    mesh
}

/// UV sphere berpusat di origin. `segments` = keliling (longitude),
/// `rings` = tumpukan (latitude). Normal halus = arah posisi ternormalisasi.
/// Jumlah vertex = (rings + 1) * (segments + 1) (kutub & jahitan diduplikat,
/// sederhana dan cukup untuk kanvas sculpt awal).
pub fn uv_sphere(radius: f32, segments: u32, rings: u32) -> Mesh {
    assert!(segments >= 3, "segments minimal 3");
    assert!(rings >= 2, "rings minimal 2");
    let mut mesh = Mesh::new();
    for ring in 0..=rings {
        let phi = std::f32::consts::PI * ring as f32 / rings as f32; // 0..PI dari kutub atas
        let (sin_phi, cos_phi) = phi.sin_cos();
        for seg in 0..=segments {
            let theta = 2.0 * std::f32::consts::TAU * seg as f32 / segments as f32;
            let (sin_theta, cos_theta) = theta.sin_cos();
            let dir = [sin_phi * cos_theta, cos_phi, sin_phi * sin_theta];
            mesh.vertices.push(Vertex {
                position: [dir[0] * radius, dir[1] * radius, dir[2] * radius],
                normal: dir,
            });
            mesh.uvs.push([
                seg as f32 / segments as f32,
                1.0 - ring as f32 / rings as f32,
            ]);
        }
    }
    let cols = segments + 1;
    for ring in 0..rings {
        for seg in 0..segments {
            let a = ring * cols + seg;
            let b = a + cols;
            // Winding berlawanan jarum jam dilihat dari luar.
            mesh.indices
                .extend_from_slice(&[a, a + 1, b, a + 1, b + 1, b]);
        }
    }
    mesh
}

/// Cylinder berpusat di origin, sumbu Y, dengan tutup atas/bawah.
/// Normal sisi radial (halus), normal tutup datar.
pub fn cylinder(radius: f32, height: f32, segments: u32) -> Mesh {
    assert!(segments >= 3, "segments minimal 3");
    let h = height / 2.0;
    let mut mesh = Mesh::new();
    // Sisi: dua ring (bawah, atas), jahitan diduplikat seperti sphere.
    for (y, v) in [(-h, 0.0), (h, 1.0)] {
        for seg in 0..=segments {
            let theta = std::f32::consts::TAU * seg as f32 / segments as f32;
            let (sin, cos) = theta.sin_cos();
            mesh.vertices.push(Vertex {
                position: [radius * cos, y, radius * sin],
                normal: [cos, 0.0, sin],
            });
            mesh.uvs.push([seg as f32 / segments as f32, v]);
        }
    }
    let cols = segments + 1;
    for seg in 0..segments {
        let (a, b) = (seg, seg + cols);
        mesh.indices
            .extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
    }
    // Tutup: kipas segitiga dari pusat, ring diduplikat (normal datar).
    for (y, normal, flip) in [(h, [0.0, 1.0, 0.0], false), (-h, [0.0, -1.0, 0.0], true)] {
        let center = mesh.vertices.len() as u32;
        mesh.vertices.push(Vertex {
            position: [0.0, y, 0.0],
            normal,
        });
        mesh.uvs.push([0.5, 0.5]);
        let ring = mesh.vertices.len() as u32;
        for seg in 0..=segments {
            let theta = std::f32::consts::TAU * seg as f32 / segments as f32;
            let (sin, cos) = theta.sin_cos();
            mesh.vertices.push(Vertex {
                position: [radius * cos, y, radius * sin],
                normal,
            });
            mesh.uvs.push([0.5 + 0.5 * cos, 0.5 + 0.5 * sin]);
        }
        for seg in 0..segments {
            let (a, b) = (ring + seg, ring + seg + 1);
            if flip {
                mesh.indices.extend_from_slice(&[center, a, b]);
            } else {
                mesh.indices.extend_from_slice(&[center, b, a]);
            }
        }
    }
    mesh
}

/// Cone berpusat di origin, sumbu Y: alas lingkaran di -h, puncak di +h.
/// Normal sisi miring mengikuti kemiringan dinding.
pub fn cone(radius: f32, height: f32, segments: u32) -> Mesh {
    assert!(segments >= 3, "segments minimal 3");
    let h = height / 2.0;
    // Normal dinding: komponen radial sebanding height, komponen Y radius.
    let slope = normalize([height, radius, 0.0]);
    let mut mesh = Mesh::new();
    // Sisi: ring alas + puncak diduplikat per segmen (normal beda arah).
    for seg in 0..=segments {
        let theta = std::f32::consts::TAU * seg as f32 / segments as f32;
        let (sin, cos) = theta.sin_cos();
        mesh.vertices.push(Vertex {
            position: [radius * cos, -h, radius * sin],
            normal: [slope[0] * cos, slope[1], slope[0] * sin],
        });
        mesh.uvs.push([seg as f32 / segments as f32, 0.0]);
    }
    for seg in 0..=segments {
        let theta = std::f32::consts::TAU * seg as f32 / segments as f32;
        let (sin, cos) = theta.sin_cos();
        mesh.vertices.push(Vertex {
            position: [0.0, h, 0.0],
            normal: [slope[0] * cos, slope[1], slope[0] * sin],
        });
        mesh.uvs.push([(seg as f32 + 0.5) / segments as f32, 1.0]);
    }
    let cols = segments + 1;
    for seg in 0..segments {
        let (a, b) = (seg, seg + cols);
        mesh.indices
            .extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
    }
    // Tutup alas: kipas menghadap bawah.
    let center = mesh.vertices.len() as u32;
    mesh.vertices.push(Vertex {
        position: [0.0, -h, 0.0],
        normal: [0.0, -1.0, 0.0],
    });
    mesh.uvs.push([0.5, 0.5]);
    let ring = mesh.vertices.len() as u32;
    for seg in 0..=segments {
        let theta = std::f32::consts::TAU * seg as f32 / segments as f32;
        let (sin, cos) = theta.sin_cos();
        mesh.vertices.push(Vertex {
            position: [radius * cos, -h, radius * sin],
            normal: [0.0, -1.0, 0.0],
        });
        mesh.uvs.push([0.5 + 0.5 * cos, 0.5 + 0.5 * sin]);
    }
    for seg in 0..segments {
        mesh.indices
            .extend_from_slice(&[center, ring + seg, ring + seg + 1]);
    }
    mesh
}

/// Plane grid di bidang XZ menghadap +Y, berpusat di origin.
/// `segments` subdivisi per sisi supaya bisa di-sculpt.
pub fn plane(size: f32, segments: u32) -> Mesh {
    assert!(segments >= 1, "segments minimal 1");
    let mut mesh = Mesh::new();
    for row in 0..=segments {
        for col in 0..=segments {
            let x = -size / 2.0 + size * col as f32 / segments as f32;
            let z = -size / 2.0 + size * row as f32 / segments as f32;
            mesh.vertices.push(Vertex {
                position: [x, 0.0, z],
                normal: [0.0, 1.0, 0.0],
            });
            mesh.uvs.push([
                col as f32 / segments as f32,
                row as f32 / segments as f32,
            ]);
        }
    }
    let cols = segments + 1;
    for row in 0..segments {
        for col in 0..segments {
            let a = row * cols + col;
            let b = a + cols;
            // Winding berlawanan jarum jam dilihat dari atas (+Y).
            mesh.indices
                .extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    mesh
}

/// Torus berpusat di origin, cincin di bidang XZ (sumbu Y).
/// `major_radius` jarak origin ke pusat tabung, `minor_radius` jari-jari
/// tabung. Normal halus = arah dari pusat tabung ke vertex.
/// Jahitan kedua arah diduplikat seperti sphere.
pub fn torus(
    major_radius: f32,
    minor_radius: f32,
    major_segments: u32,
    minor_segments: u32,
) -> Mesh {
    assert!(major_segments >= 3, "major_segments minimal 3");
    assert!(minor_segments >= 3, "minor_segments minimal 3");
    let mut mesh = Mesh::new();
    for i in 0..=major_segments {
        let theta = std::f32::consts::TAU * i as f32 / major_segments as f32;
        let (sin_t, cos_t) = theta.sin_cos();
        let tube_center = [major_radius * cos_t, 0.0, major_radius * sin_t];
        for j in 0..=minor_segments {
            let phi = std::f32::consts::TAU * j as f32 / minor_segments as f32;
            let (sin_p, cos_p) = phi.sin_cos();
            // Arah keluar tabung: radial cincin * cos(phi) + Y * sin(phi).
            let normal = [cos_t * cos_p, sin_p, sin_t * cos_p];
            mesh.vertices.push(Vertex {
                position: [
                    tube_center[0] + minor_radius * normal[0],
                    tube_center[1] + minor_radius * normal[1],
                    tube_center[2] + minor_radius * normal[2],
                ],
                normal,
            });
            mesh.uvs.push([
                i as f32 / major_segments as f32,
                j as f32 / minor_segments as f32,
            ]);
        }
    }
    let cols = minor_segments + 1;
    for i in 0..major_segments {
        for j in 0..minor_segments {
            let a = i * cols + j;
            let b = a + cols;
            // Winding berlawanan jarum jam dilihat dari luar tabung.
            mesh.indices
                .extend_from_slice(&[a, a + 1, b, a + 1, b + 1, b]);
        }
    }
    mesh
}

pub fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn scale_vec(v: Vec3, s: f32) -> Vec3 {
    [v[0] * s, v[1] * s, v[2] * s]
}

/// Preset warna material sederhana: (nama, RGB 0..1).
pub const COLOR_PRESETS: [(&str, Vec3); 6] = [
    ("Tanah liat", [0.85, 0.55, 0.35]),
    ("Biru", [0.45, 0.65, 0.85]),
    ("Hijau", [0.55, 0.8, 0.5]),
    ("Ungu", [0.8, 0.6, 0.85]),
    ("Merah", [0.85, 0.35, 0.35]),
    ("Abu", [0.75, 0.75, 0.75]),
];

/// Tekstur diffuse satu objek: nama file asli + bytes gambar terenkode
/// (PNG/JPG apa adanya). Core tidak mendekode gambar; aplikasi yang
/// mendekode untuk GPU. Menyimpan bytes terenkode membuat file proyek/
/// draft tetap ringkas dibanding piksel RGBA mentah.
#[derive(Debug, Clone, PartialEq)]
pub struct Texture {
    pub name: String,
    pub encoded: std::sync::Arc<Vec<u8>>,
}

impl Texture {
    pub fn new(name: String, encoded: Vec<u8>) -> Self {
        Self {
            name,
            encoded: std::sync::Arc::new(encoded),
        }
    }
}

/// Satu objek di scene: mesh lokal + transform dunia + warna material.
/// `rotation` radian Euler XYZ (diterapkan X, lalu Y, lalu Z).
#[derive(Debug, Clone, PartialEq)]
pub struct Object {
    pub name: String,
    pub mesh: Mesh,
    pub position: Vec3,
    pub rotation: Vec3,
    pub scale: Vec3,
    pub color: Vec3,
    /// Tekstur diffuse opsional (v1.5); None = warna material polos.
    pub texture: Option<Texture>,
}

impl Object {
    fn new(name: String, mesh: Mesh) -> Self {
        Self {
            name,
            mesh,
            position: [0.0; 3],
            rotation: [0.0; 3],
            scale: [1.0; 3],
            color: COLOR_PRESETS[0].1,
            texture: None,
        }
    }
}

/// Batas jumlah vertex hasil subdivisi satu objek (jaga RAM/performa HP).
pub const MAX_SUBDIVIDE_VERTICES: usize = 250_000;

/// Sumbu dunia/lokal untuk operasi cermin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    fn index(self) -> usize {
        match self {
            Axis::X => 0,
            Axis::Y => 1,
            Axis::Z => 2,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Axis::X => "X",
            Axis::Y => "Y",
            Axis::Z => "Z",
        }
    }
}


/// Satu tulang rig sederhana. `head`/`tail` adalah posisi istirahat
/// (bind pose) di ruang dunia scene, `parent` indeks tulang induk
/// (selalu lebih kecil dari indeks tulang ini), dan `pose_rotation`
/// rotasi Euler XYZ radian terhadap `head` untuk pose saat ini.
#[derive(Debug, Clone, PartialEq)]
pub struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    pub head: Vec3,
    pub tail: Vec3,
    pub pose_rotation: Vec3,
}

impl Bone {
    fn new(name: &str, parent: Option<usize>, head: Vec3, tail: Vec3) -> Self {
        Self {
            name: name.into(),
            parent,
            head,
            tail,
            pose_rotation: [0.0; 3],
        }
    }
}

/// Ikatan skinning satu objek: posisi bind tiap vertex di ruang dunia
/// plus bobot dua tulang terdekat (jumlah bobot = 1). Pose selalu
/// dihitung dari `bind_positions`, jadi Reset Pose mengembalikan mesh
/// persis ke bentuk saat rig dibuat/diikat ulang.
#[derive(Debug, Clone, PartialEq)]
pub struct SkinBinding {
    pub object: usize,
    pub bind_positions: Vec<Vec3>,
    pub weights: Vec<[(usize, f32); 2]>,
}

/// Skeleton scene: daftar tulang + ikatan skinning objek-objek yang
/// terikat. Objek tanpa binding tidak ikut ter-pose.
#[derive(Debug, Clone, PartialEq)]
pub struct Skeleton {
    pub bones: Vec<Bone>,
    pub bindings: Vec<SkinBinding>,
}

/// Jarak titik ke segmen garis head-tail tulang.
fn distance_to_segment(point: Vec3, head: Vec3, tail: Vec3) -> f32 {
    let axis = sub(tail, head);
    let len2 = dot(axis, axis);
    let t = if len2 <= 0.0 {
        0.0
    } else {
        (dot(sub(point, head), axis) / len2).clamp(0.0, 1.0)
    };
    length(sub(point, add(head, scale_vec(axis, t))))
}

impl Skeleton {
    /// Skeleton template karakter, proporsional dengan susunan objek
    /// `Scene::add_character` (kepala di y~1,55, kaki sampai y~-1,22).
    pub fn character() -> Self {
        let bones = vec![
            Bone::new("Pinggul", None, [0.0, 0.0, 0.0], [0.0, 0.45, 0.0]),
            Bone::new("Dada", Some(0), [0.0, 0.45, 0.0], [0.0, 1.05, 0.0]),
            Bone::new("Kepala", Some(1), [0.0, 1.05, 0.0], [0.0, 2.0, 0.0]),
            Bone::new("Lengan Atas Kiri", Some(1), [-0.5, 0.95, 0.0], [-0.92, 0.48, 0.0]),
            Bone::new("Lengan Bawah Kiri", Some(3), [-0.92, 0.48, 0.0], [-1.12, 0.0, 0.0]),
            Bone::new("Lengan Atas Kanan", Some(1), [0.5, 0.95, 0.0], [0.92, 0.48, 0.0]),
            Bone::new("Lengan Bawah Kanan", Some(5), [0.92, 0.48, 0.0], [1.12, 0.0, 0.0]),
            Bone::new("Paha Kiri", Some(0), [-0.3, -0.05, 0.0], [-0.3, -0.72, 0.0]),
            Bone::new("Betis Kiri", Some(7), [-0.3, -0.72, 0.0], [-0.3, -1.22, 0.0]),
            Bone::new("Paha Kanan", Some(0), [0.3, -0.05, 0.0], [0.3, -0.72, 0.0]),
            Bone::new("Betis Kanan", Some(9), [0.3, -0.72, 0.0], [0.3, -1.22, 0.0]),
        ];
        Self { bones, bindings: Vec::new() }
    }

    /// Skeleton proporsional bounding box dunia (untuk Rig Otomatis
    /// pada objek apa pun): tulang karakter yang sama, diskalakan ke
    /// kotak min..max dengan sumbu tegak Y.
    pub fn from_bounds(min: Vec3, max: Vec3) -> Self {
        let cx = (min[0] + max[0]) * 0.5;
        let cz = (min[2] + max[2]) * 0.5;
        let h = (max[1] - min[1]).max(0.01);
        let w = (max[0] - min[0]).max(h * 0.35);
        let y = |f: f32| min[1] + h * f;
        let bones = vec![
            Bone::new("Pinggul", None, [cx, y(0.45), cz], [cx, y(0.58), cz]),
            Bone::new("Dada", Some(0), [cx, y(0.58), cz], [cx, y(0.78), cz]),
            Bone::new("Kepala", Some(1), [cx, y(0.78), cz], [cx, y(1.0), cz]),
            Bone::new("Lengan Atas Kiri", Some(1), [cx - w * 0.22, y(0.74), cz], [cx - w * 0.42, y(0.56), cz]),
            Bone::new("Lengan Bawah Kiri", Some(3), [cx - w * 0.42, y(0.56), cz], [cx - w * 0.48, y(0.38), cz]),
            Bone::new("Lengan Atas Kanan", Some(1), [cx + w * 0.22, y(0.74), cz], [cx + w * 0.42, y(0.56), cz]),
            Bone::new("Lengan Bawah Kanan", Some(5), [cx + w * 0.42, y(0.56), cz], [cx + w * 0.48, y(0.38), cz]),
            Bone::new("Paha Kiri", Some(0), [cx - w * 0.12, y(0.45), cz], [cx - w * 0.12, y(0.24), cz]),
            Bone::new("Betis Kiri", Some(7), [cx - w * 0.12, y(0.24), cz], [cx - w * 0.12, y(0.02), cz]),
            Bone::new("Paha Kanan", Some(0), [cx + w * 0.12, y(0.45), cz], [cx + w * 0.12, y(0.24), cz]),
            Bone::new("Betis Kanan", Some(9), [cx + w * 0.12, y(0.24), cz], [cx + w * 0.12, y(0.02), cz]),
        ];
        Self { bones, bindings: Vec::new() }
    }

    /// Bobot skinning otomatis untuk satu titik dunia: dua tulang
    /// terdekat ke segmennya, bobot 1/(jarak^2+eps) ternormalisasi.
    pub fn weights_for(&self, point: Vec3) -> [(usize, f32); 2] {
        if self.bones.is_empty() {
            return [(0, 1.0), (0, 0.0)];
        }
        let mut ranked: Vec<(usize, f32)> = self
            .bones
            .iter()
            .enumerate()
            .map(|(i, b)| (i, distance_to_segment(point, b.head, b.tail)))
            .collect();
        ranked.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        let inv = |d: f32| 1.0 / (d * d + 0.0001);
        let first = inv(ranked[0].1);
        if ranked.len() == 1 {
            return [(ranked[0].0, 1.0), (ranked[0].0, 0.0)];
        }
        let second = inv(ranked[1].1);
        let total = first + second;
        [(ranked[0].0, first / total), (ranked[1].0, second / total)]
    }

    /// Terapkan rantai rotasi pose tulang `bone` beserta leluhurnya
    /// ke titik bind dunia. Rotasi tulang sendiri dulu (terhadap
    /// head-nya), lalu induk, kakek, dst.
    fn transform_by_bone(&self, bone: usize, point: Vec3) -> Vec3 {
        let mut p = point;
        let mut current = Some(bone);
        while let Some(i) = current {
            let b = &self.bones[i];
            p = add(b.head, rotate(sub(p, b.head), b.pose_rotation));
            current = b.parent;
        }
        p
    }

    /// Segmen tulang dalam pose saat ini (head ter-pose oleh leluhur,
    /// tail oleh tulang itu sendiri + leluhur), untuk digambar UI.
    pub fn posed_segments(&self) -> Vec<(Vec3, Vec3)> {
        self.bones
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let head = match b.parent {
                    Some(parent) => self.transform_by_bone(parent, b.head),
                    None => b.head,
                };
                (head, self.transform_by_bone(i, b.tail))
            })
            .collect()
    }

    pub fn is_posed(&self) -> bool {
        self.bones.iter().any(|b| b.pose_rotation != [0.0; 3])
    }
}

/// Satu keyframe: rotasi Euler XYZ radian satu tulang pada frame
/// tertentu (24 fps di UI; frame di sini satuan timeline).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Keyframe {
    pub frame: u32,
    pub rotation: Vec3,
}

/// Animasi keyframe di atas rig: satu track per tulang (indeks sama
/// dengan `Skeleton::bones`), interpolasi linear antar keyframe.
/// `duration_frames` panjang timeline; frame == durasi adalah titik
/// loop kembali ke frame 0 bila `looping`.
#[derive(Debug, Clone, PartialEq)]
pub struct Animation {
    pub duration_frames: u32,
    pub looping: bool,
    pub tracks: Vec<Vec<Keyframe>>,
}

impl Animation {
    pub fn new(duration_frames: u32, bone_count: usize) -> Self {
        Self {
            duration_frames: duration_frames.max(1),
            looping: true,
            tracks: vec![Vec::new(); bone_count],
        }
    }

    pub fn has_keyframes(&self) -> bool {
        self.tracks.iter().any(|t| !t.is_empty())
    }

    pub fn keyframe_frames(&self) -> Vec<u32> {
        let mut frames: Vec<u32> = self
            .tracks
            .iter()
            .flat_map(|t| t.iter().map(|k| k.frame))
            .collect();
        frames.sort_unstable();
        frames.dedup();
        frames
    }

    pub fn has_keyframe_at(&self, frame: u32) -> bool {
        self.tracks.iter().any(|t| t.iter().any(|k| k.frame == frame))
    }

    /// Rekam pose penuh (rotasi semua tulang) sebagai keyframe di
    /// `frame`; keyframe lama di frame yang sama ditimpa. Track
    /// diperluas bila jumlah tulang bertambah.
    pub fn record(&mut self, frame: u32, rotations: &[Vec3]) {
        let frame = frame.min(self.duration_frames);
        if self.tracks.len() < rotations.len() {
            self.tracks.resize(rotations.len(), Vec::new());
        }
        for (track, &rotation) in self.tracks.iter_mut().zip(rotations) {
            if rotation.iter().any(|v| !v.is_finite()) {
                continue;
            }
            match track.binary_search_by_key(&frame, |k| k.frame) {
                Ok(i) => track[i].rotation = rotation,
                Err(i) => track.insert(i, Keyframe { frame, rotation }),
            }
        }
    }

    /// Hapus keyframe di `frame` dari semua track. True bila ada
    /// yang terhapus.
    pub fn delete_at(&mut self, frame: u32) -> bool {
        let mut removed = false;
        for track in &mut self.tracks {
            let before = track.len();
            track.retain(|k| k.frame != frame);
            removed |= track.len() != before;
        }
        removed
    }

    /// Rotasi semua tulang pada `frame` (boleh pecahan untuk
    /// playback halus): interpolasi linear antar keyframe terdekat;
    /// sebelum keyframe pertama / sesudah terakhir ditahan, kecuali
    /// looping yang menginterpolasi melintasi batas durasi kembali
    /// ke keyframe pertama. Track kosong = rotasi nol.
    pub fn sample(&self, frame: f32) -> Vec<Vec3> {
        let duration = self.duration_frames.max(1) as f32;
        let frame = if !frame.is_finite() {
            0.0
        } else if self.looping {
            frame.rem_euclid(duration)
        } else {
            frame.clamp(0.0, duration)
        };
        self.tracks
            .iter()
            .map(|track| sample_track(track, frame, duration, self.looping))
            .collect()
    }
}

fn lerp_vec3(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn sample_track(track: &[Keyframe], frame: f32, duration: f32, looping: bool) -> Vec3 {
    let Some(first) = track.first() else { return [0.0; 3] };
    let last = track.last().unwrap();
    if frame <= first.frame as f32 {
        // Looping dan frame sebelum keyframe pertama: interpolasi
        // dari keyframe terakhir (di frame-nya dikurangi durasi).
        if looping && track.len() > 1 && first.frame > 0 {
            let span = duration - last.frame as f32 + first.frame as f32;
            if span > 0.0 {
                let t = (frame + duration - last.frame as f32) / span;
                return lerp_vec3(last.rotation, first.rotation, t.clamp(0.0, 1.0));
            }
        }
        return first.rotation;
    }
    if frame >= last.frame as f32 {
        if looping && track.len() > 1 && last.frame as f32 > first.frame as f32 {
            let span = duration - last.frame as f32 + first.frame as f32;
            if span > 0.0 {
                let t = (frame - last.frame as f32) / span;
                return lerp_vec3(last.rotation, first.rotation, t.clamp(0.0, 1.0));
            }
        }
        return last.rotation;
    }
    let i = track.partition_point(|k| (k.frame as f32) <= frame);
    let (a, b) = (&track[i - 1], &track[i]);
    let span = (b.frame - a.frame) as f32;
    if span <= 0.0 {
        return b.rotation;
    }
    lerp_vec3(a.rotation, b.rotation, (frame - a.frame as f32) / span)
}

/// Scene: daftar objek + indeks objek aktif. Selalu minimal satu objek
/// lewat API ini (delete_active menolak menghapus yang terakhir).
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub objects: Vec<Object>,
    pub active: usize,
    /// Rig scene (skeleton + skinning), bila sudah dibuat lewat
    /// template karakter atau Rig Otomatis.
    pub rig: Option<Skeleton>,
    /// Animasi keyframe di atas rig, bila sudah direkam/dipreset.
    pub animation: Option<Animation>,
}

impl Default for Scene {
    fn default() -> Self {
        Self::new()
    }
}

impl Scene {
    /// Scene awal: satu sphere sculpt subdivisi bernama "Sphere".
    pub fn new() -> Self {
        Self {
            objects: vec![Object::new("Sphere".into(), uv_sphere(1.0, 48, 32))],
            active: 0,
            rig: None,
            animation: None,
        }
    }

    fn unique_name(&self, base: &str) -> String {
        if !self.objects.iter().any(|o| o.name == base) {
            return base.into();
        }
        (2..)
            .map(|n| format!("{base}{n}"))
            .find(|name| !self.objects.iter().any(|o| &o.name == name))
            .unwrap()
    }

    fn add(&mut self, base: &str, mesh: Mesh) {
        let name = self.unique_name(base);
        let mut obj = Object::new(name, mesh);
        // Warna awal bergiliran preset supaya objek baru langsung terbedakan.
        obj.color = COLOR_PRESETS[self.objects.len() % COLOR_PRESETS.len()].1;
        self.objects.push(obj);
        self.active = self.objects.len() - 1;
    }

    pub fn add_cube(&mut self) {
        self.add("Cube", cube(1.4));
    }

    pub fn add_sphere(&mut self) {
        self.add("Sphere", uv_sphere(1.0, 48, 32));
    }

    pub fn add_cylinder(&mut self) {
        self.add("Cylinder", cylinder(0.7, 1.6, 32));
    }

    pub fn add_cone(&mut self) {
        self.add("Cone", cone(0.8, 1.6, 32));
    }

    pub fn add_plane(&mut self) {
        self.add("Plane", plane(2.2, 16));
    }

    pub fn add_torus(&mut self) {
        self.add("Torus", torus(0.75, 0.32, 40, 24));
    }

    /// Tambah mesh dari luar sebagai objek aktif.
    pub fn add_mesh(&mut self, base: &str, mesh: Mesh) {
        self.add(base, mesh);
    }

    /// Tambah objek hasil impor (nama dibuat unik, warna dipertahankan).
    pub fn add_imported(&mut self, mut obj: Object) {
        obj.name = self.unique_name(&obj.name.clone());
        self.objects.push(obj);
        self.active = self.objects.len() - 1;
    }

    /// Duplikat objek aktif: salinan mandiri (mesh/transform/warna sama),
    /// nama unik pola `unique_name`, digeser +0.3 di X dan Z supaya tidak
    /// menumpuk persis, lalu jadi objek aktif. False bila tidak ada aktif.
    pub fn duplicate_active(&mut self) -> bool {
        if self.active >= self.objects.len() {
            return false;
        }
        let mut obj = self.objects[self.active].clone();
        obj.name = self.unique_name(&obj.name.clone());
        obj.position[0] += 0.3;
        obj.position[2] += 0.3;
        self.objects.push(obj);
        self.active = self.objects.len() - 1;
        true
    }

    /// Objek BARU hasil cermin objek aktif terhadap bidang sumbu `axis`
    /// melalui titik asal dunia (mis. Axis::X: bidang x=0), jadi aktif.
    /// Posisi dan vertex lokal komponen sumbu itu dinegasikan, winding
    /// tiap segitiga dibalik, normal dihitung ulang.
    /// shortcut: rotasi/skala disalin apa adanya, jadi cermin dunia hanya
    /// persis bila rotasi nol (rotasi non-nol tidak dikonjugasikan);
    /// upgrade ke transform cermin penuh bila itu dibutuhkan.
    /// False bila tidak ada objek aktif.
    pub fn mirror_active(&mut self, axis: Axis) -> bool {
        if self.active >= self.objects.len() {
            return false;
        }
        let i = axis.index();
        let mut obj = self.objects[self.active].clone();
        obj.name = self.unique_name(&format!("{} cermin {}", obj.name, axis.label()));
        obj.position[i] = -obj.position[i];
        for v in &mut obj.mesh.vertices {
            v.position[i] = -v.position[i];
        }
        for tri in obj.mesh.indices.chunks_exact_mut(3) {
            tri.swap(1, 2);
        }
        obj.mesh.recompute_normals();
        self.objects.push(obj);
        self.active = self.objects.len() - 1;
        true
    }

    /// Template karakter siap sculpt: Kepala, Badan, Lengan Kiri/Kanan,
    /// Kaki Kiri/Kanan sebagai objek terpisah bernama jelas, tersusun
    /// tegak di titik asal. Kepala jadi objek aktif. Mengembalikan
    /// jumlah objek yang ditambahkan (6). Symmetry X disarankan menyala
    /// (diatur pemanggil/UI).
    pub fn add_character(&mut self) -> usize {
        // Rig lama di-reset dulu: mesh terikat lama kembali ke bind
        // sebelum skeleton diganti skeleton karakter baru.
        self.reset_pose();
        // (nama, mesh, posisi, rotasi, skala, warna)
        let skin = [0.92, 0.72, 0.58];
        let shirt = [0.35, 0.55, 0.85];
        let pants = [0.3, 0.32, 0.45];
        let parts: [(&str, Mesh, Vec3, Vec3, Vec3, Vec3); 6] = [
            ("Kepala", uv_sphere(0.55, 48, 32), [0.0, 1.55, 0.0], [0.0; 3], [0.9, 1.05, 0.95], skin),
            ("Badan", uv_sphere(0.62, 40, 28), [0.0, 0.55, 0.0], [0.0; 3], [1.05, 1.25, 0.75], shirt),
            ("Lengan Kiri", cylinder(0.17, 1.05, 24), [-0.78, 0.62, 0.0], [0.0, 0.0, 0.35], [1.0; 3], skin),
            ("Lengan Kanan", cylinder(0.17, 1.05, 24), [0.78, 0.62, 0.0], [0.0, 0.0, -0.35], [1.0; 3], skin),
            ("Kaki Kiri", cylinder(0.21, 1.0, 24), [-0.3, -0.72, 0.0], [0.0; 3], [1.0; 3], pants),
            ("Kaki Kanan", cylinder(0.21, 1.0, 24), [0.3, -0.72, 0.0], [0.0; 3], [1.0; 3], pants),
        ];
        let first = self.objects.len();
        for (base, mesh, position, rotation, scale, color) in parts {
            let name = self.unique_name(base);
            let mut obj = Object::new(name, mesh);
            obj.position = position;
            obj.rotation = rotation;
            obj.scale = scale;
            obj.color = color;
            self.objects.push(obj);
        }
        self.active = first; // Kepala
        // Template karakter langsung dapat rig + skinning otomatis
        // untuk keenam bagiannya, siap mode Pose.
        self.rig = Some(Skeleton::character());
        self.animation = None;
        let parts: Vec<usize> = (first..first + 6).collect();
        self.bind_objects(&parts);
        6
    }


    /// Ikat objek-objek `indices` ke rig saat ini: posisi bind dunia
    /// dicatat dan bobot skinning dihitung otomatis dari jarak ke
    /// tulang. Binding lama untuk objek yang sama diganti.
    fn bind_objects(&mut self, indices: &[usize]) {
        let Some(rig) = &self.rig else { return };
        let mut bindings: Vec<SkinBinding> = rig
            .bindings
            .iter()
            .filter(|b| !indices.contains(&b.object))
            .cloned()
            .collect();
        for &i in indices {
            if i >= self.objects.len() {
                continue;
            }
            let obj = &self.objects[i];
            let bind_positions: Vec<Vec3> = obj
                .mesh
                .vertices
                .iter()
                .map(|v| transform_point(obj, v.position))
                .collect();
            let weights = bind_positions.iter().map(|&pos| rig.weights_for(pos)).collect();
            bindings.push(SkinBinding { object: i, bind_positions, weights });
        }
        if let Some(rig) = &mut self.rig {
            rig.bindings = bindings;
        }
    }

    /// Rig Otomatis untuk objek aktif: skeleton proporsional bounding
    /// box dunia objek aktif, lalu objek aktif diikat ke skeleton itu.
    /// Rig lama (bila ada) di-reset posenya dulu supaya mesh terikat
    /// lama kembali ke bind sebelum diganti. False bila tidak ada
    /// objek aktif / mesh kosong.
    pub fn rig_active_auto(&mut self) -> bool {
        if self.active >= self.objects.len()
            || self.objects[self.active].mesh.vertices.is_empty()
        {
            return false;
        }
        self.reset_pose();
        let obj = &self.objects[self.active];
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for v in &obj.mesh.vertices {
            let w = transform_point(obj, v.position);
            for k in 0..3 {
                min[k] = min[k].min(w[k]);
                max[k] = max[k].max(w[k]);
            }
        }
        self.rig = Some(Skeleton::from_bounds(min, max));
        self.animation = None;
        let active = self.active;
        self.bind_objects(&[active]);
        true
    }

    /// Terapkan pose saat ini ke semua objek terikat (CPU skinning
    /// dari posisi bind, jadi tidak menumpuk). Normal dihitung ulang.
    /// Err bila binding tidak konsisten (jumlah vertex berubah di
    /// luar jalur yang mengikat ulang, mis. sculpt sesudah pose).
    pub fn apply_pose(&mut self) -> Result<(), String> {
        let Some(rig) = self.rig.clone() else {
            return Ok(());
        };
        for binding in &rig.bindings {
            let Some(obj) = self.objects.get(binding.object) else {
                return Err("Rig tidak konsisten: objek terikat hilang.".into());
            };
            if binding.bind_positions.len() != obj.mesh.vertices.len()
                || binding.weights.len() != obj.mesh.vertices.len()
            {
                return Err(
                    "Rig tidak konsisten: jumlah vertex berubah. Buat Rig Otomatis lagi."
                        .into(),
                );
            }
        }
        for binding in &rig.bindings {
            let deformed: Vec<Vec3> = binding
                .bind_positions
                .iter()
                .zip(&binding.weights)
                .map(|(&bind, weights)| {
                    let mut out = [0.0; 3];
                    for &(bone, weight) in weights {
                        if weight == 0.0 || bone >= rig.bones.len() {
                            continue;
                        }
                        let p = rig.transform_by_bone(bone, bind);
                        out = add(out, scale_vec(p, weight));
                    }
                    out
                })
                .collect();
            let obj = &mut self.objects[binding.object];
            for (vertex, world) in obj.mesh.vertices.iter_mut().zip(deformed) {
                // Dunia -> lokal objek (kebalikan transform_point).
                let local = rotate_inv(sub(world, obj.position), obj.rotation);
                vertex.position = [
                    local[0] * inv_scale_component(obj.scale[0]),
                    local[1] * inv_scale_component(obj.scale[1]),
                    local[2] * inv_scale_component(obj.scale[2]),
                ];
            }
            obj.mesh.recompute_normals();
        }
        Ok(())
    }

    /// Atur rotasi pose satu tulang lalu terapkan skinning.
    /// False bila tidak ada rig / indeks tulang di luar jangkauan.
    pub fn set_bone_pose(&mut self, bone: usize, rotation: Vec3) -> bool {
        let Some(rig) = &mut self.rig else { return false };
        let Some(b) = rig.bones.get_mut(bone) else { return false };
        if rotation.iter().any(|v| !v.is_finite()) {
            return false;
        }
        b.pose_rotation = rotation;
        self.apply_pose().is_ok()
    }

    /// Reset semua rotasi pose ke nol dan kembalikan mesh terikat
    /// persis ke posisi bind. False bila tidak ada rig.
    pub fn reset_pose(&mut self) -> bool {
        let Some(rig) = &mut self.rig else { return false };
        for bone in &mut rig.bones {
            bone.pose_rotation = [0.0; 3];
        }
        self.apply_pose().is_ok()
    }

/// Rekam pose saat ini sebagai keyframe di `frame` (timeline
    /// 0..=60, looping secara bawaan). False bila tidak ada rig.
    pub fn record_keyframe(&mut self, frame: u32) -> bool {
        let Some(rig) = &self.rig else { return false };
        let rotations: Vec<Vec3> = rig.bones.iter().map(|b| b.pose_rotation).collect();
        let bone_count = rig.bones.len();
        let animation = self
            .animation
            .get_or_insert_with(|| Animation::new(60, bone_count));
        animation.record(frame, &rotations);
        true
    }

    /// Hapus keyframe di `frame`. False bila tidak ada animasi /
    /// tidak ada keyframe di frame itu.
    pub fn delete_keyframe(&mut self, frame: u32) -> bool {
        match &mut self.animation {
            Some(animation) => animation.delete_at(frame),
            None => false,
        }
    }

    /// Terapkan pose hasil sample animasi pada `frame` (boleh
    /// pecahan) ke rig + skinning. False bila tidak ada rig/animasi.
    pub fn apply_animation(&mut self, frame: f32) -> bool {
        let (Some(rig), Some(animation)) = (&mut self.rig, &self.animation) else {
            return false;
        };
        let rotations = animation.sample(frame);
        for (bone, rotation) in rig.bones.iter_mut().zip(rotations) {
            bone.pose_rotation = rotation;
        }
        self.apply_pose().is_ok()
    }

    /// Preset "Jalan di tempat": ayunan lengan/kaki berlawanan
    /// (rotasi X) selama 48 frame looping untuk rig template /
    /// Rig Otomatis (tulang dicari dari namanya). Keyframe di frame
    /// 0/12/24/36, interpolasi + loop menutup siklusnya. Pose
    /// langsung diterapkan di frame 0. False bila tidak ada rig
    /// atau tulang ayun tidak ditemukan.
    pub fn preset_walk(&mut self) -> bool {
        let Some(rig) = &self.rig else { return false };
        let find = |name: &str| rig.bones.iter().position(|b| b.name == name);
        let (Some(arm_l), Some(arm_r), Some(leg_l), Some(leg_r)) = (
            find("Lengan Atas Kiri"),
            find("Lengan Atas Kanan"),
            find("Paha Kiri"),
            find("Paha Kanan"),
        ) else {
            return false;
        };
        let lower_l = find("Lengan Bawah Kiri");
        let lower_r = find("Lengan Bawah Kanan");
        let shin_l = find("Betis Kiri");
        let shin_r = find("Betis Kanan");
        let bone_count = rig.bones.len();
        let mut animation = Animation::new(48, bone_count);
        animation.looping = true;
        // (frame, ayun kaki kiri, ayun kaki kanan); lengan berlawanan
        // arah kaki sisi yang sama, betis/lengan bawah menekuk
        // mengikuti ayunan ke belakang.
        for (frame, leg_l_x, leg_r_x) in [
            // frame, kaki kiri, kaki kanan (f32)
            (0, 0.55f32, -0.55f32),
            (12, 0.0f32, 0.0f32),
            (24, -0.55f32, 0.55f32),
            (36, 0.0f32, 0.0f32),
        ] {
            let mut rotations = vec![[0.0; 3]; bone_count];
            rotations[leg_l][0] = leg_l_x;
            rotations[leg_r][0] = leg_r_x;
            rotations[arm_l][0] = -leg_l_x * 0.8;
            rotations[arm_r][0] = -leg_r_x * 0.8;
            if let Some(i) = lower_l {
                rotations[i][0] = -0.25 - leg_l_x.max(0.0) * 0.3;
            }
            if let Some(i) = lower_r {
                rotations[i][0] = -0.25 - leg_r_x.max(0.0) * 0.3;
            }
            if let Some(i) = shin_l {
                rotations[i][0] = (-leg_l_x).max(0.0) * 0.7;
            }
            if let Some(i) = shin_r {
                rotations[i][0] = (-leg_r_x).max(0.0) * 0.7;
            }
            animation.record(frame, &rotations);
        }
        self.animation = Some(animation);
        self.apply_animation(0.0)
    }

    /// Siapkan perubahan topologi objek aktif yang terikat rig:
    /// pose di-reset dulu (mesh kembali ke bind) dan rotasi lama
    /// disimpan untuk dipulihkan bila operasi gagal. Mengembalikan
    /// rotasi tersimpan, atau None bila objek aktif tidak terikat.
    fn prepare_topology_active(&mut self) -> Option<Vec<Vec3>> {
        let bound = self.rig.as_ref().is_some_and(|rig| {
            rig.bindings.iter().any(|b| b.object == self.active)
        });
        if !bound {
            return None;
        }
        let saved: Vec<Vec3> = self
            .rig
            .as_ref()
            .unwrap()
            .bones
            .iter()
            .map(|b| b.pose_rotation)
            .collect();
        self.reset_pose();
        Some(saved)
    }

    /// Selesai perubahan topologi: sukses = ikat ulang objek aktif
    /// (bind baru dari bentuk sekarang, pose mulai dari nol);
    /// gagal = pulihkan rotasi pose lama.
    fn finish_topology_active(&mut self, saved: Option<Vec<Vec3>>, ok: bool) {
        let Some(saved) = saved else { return };
        if ok {
            let active = self.active;
            self.bind_objects(&[active]);
        } else if let Some(rig) = &mut self.rig {
            for (bone, rotation) in rig.bones.iter_mut().zip(saved) {
                bone.pose_rotation = rotation;
            }
            let _ = self.apply_pose();
        }
    }

    /// Detail- (decimation sederhana): gabungkan vertex yang jatuh di
    /// sel grid yang sama (ukuran sel dari diagonal bounding box),
    /// buang segitiga degenerat/duplikat, normal dihitung ulang.
    /// Warna cat dirata-rata, mask diambil terbesar. Ini penggabungan
    /// vertex kasar, BUKAN edge-collapse cerdas: detail halus bisa
    /// hilang, jadi bisa di-undo. Ditolak tanpa mengubah mesh bila
    /// hasilnya tidak lebih kecil atau segitiga habis.
    pub fn decimate_active(&mut self) -> Result<usize, String> {
        let saved_pose = self.prepare_topology_active();
        let result = self.decimate_active_inner();
        self.finish_topology_active(saved_pose, result.is_ok());
        result
    }

    fn decimate_active_inner(&mut self) -> Result<usize, String> {
        if self.active >= self.objects.len() {
            return Err("Detail- ditolak: tidak ada objek aktif.".into());
        }
        let mesh = &self.objects[self.active].mesh;
        if mesh.vertices.len() < 8 || mesh.indices.is_empty() {
            return Err("Detail- ditolak: mesh terlalu kecil.".into());
        }
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for v in &mesh.vertices {
            for k in 0..3 {
                min[k] = min[k].min(v.position[k]);
                max[k] = max[k].max(v.position[k]);
            }
        }
        let diag = length(sub(max, min));
        if !(diag > 0.0) {
            return Err("Detail- ditolak: mesh tanpa volume.".into());
        }
        let cell = diag / 16.0;
        use std::collections::HashMap;
        let mut cluster_of: Vec<u32> = Vec::with_capacity(mesh.vertices.len());
        let mut sums: Vec<(Vec3, Vec3, f32, u32, [f32; 2])> = Vec::new(); // pos, warna, mask maks, hitungan, uv
        let mut by_cell: HashMap<(i64, i64, i64), u32> = HashMap::new();
        for (i, v) in mesh.vertices.iter().enumerate() {
            let key = (
                ((v.position[0] - min[0]) / cell).floor() as i64,
                ((v.position[1] - min[1]) / cell).floor() as i64,
                ((v.position[2] - min[2]) / cell).floor() as i64,
            );
            let id = *by_cell.entry(key).or_insert_with(|| {
                sums.push(([0.0; 3], [0.0; 3], 0.0, 0, [0.0; 2]));
                sums.len() as u32 - 1
            });
            let entry = &mut sums[id as usize];
            entry.0 = add(entry.0, v.position);
            entry.1 = add(entry.1, mesh.color_at(i, [1.0; 3]));
            entry.2 = entry.2.max(mesh.mask_at(i));
            entry.3 += 1;
            let uv = mesh.uv_at(i);
            entry.4[0] += uv[0];
            entry.4[1] += uv[1];
            cluster_of.push(id);
        }
        if sums.len() >= mesh.vertices.len() {
            return Err("Detail- ditolak: vertex sudah terlalu jarang.".into());
        }
        let mut indices: Vec<u32> = Vec::new();
        let mut seen: Vec<(u32, u32, u32)> = Vec::new();
        for tri in mesh.indices.chunks_exact(3) {
            let t = (
                cluster_of[tri[0] as usize],
                cluster_of[tri[1] as usize],
                cluster_of[tri[2] as usize],
            );
            if t.0 == t.1 || t.1 == t.2 || t.0 == t.2 {
                continue;
            }
            let mut sorted = [t.0, t.1, t.2];
            sorted.sort_unstable();
            seen.push((sorted[0], sorted[1], sorted[2]));
            indices.extend_from_slice(&[t.0, t.1, t.2]);
        }
        // Buang segitiga duplikat (himpunan vertex sama) dari belakang.
        let mut deduped: Vec<u32> = Vec::with_capacity(indices.len());
        let mut kept: Vec<(u32, u32, u32)> = Vec::new();
        for (tri, key) in indices.chunks_exact(3).zip(&seen) {
            if !kept.contains(key) {
                kept.push(*key);
                deduped.extend_from_slice(tri);
            }
        }
        if deduped.is_empty() {
            return Err("Detail- ditolak: semua segitiga runtuh.".into());
        }
        let had_colors = mesh.has_colors();
        let had_uvs = mesh.has_uvs();
        let mut new_mesh = Mesh {
            vertices: sums
                .iter()
                .map(|(pos, _, _, n, _)| Vertex {
                    position: scale_vec(*pos, 1.0 / *n as f32),
                    normal: [0.0; 3],
                })
                .collect(),
            indices: deduped,
            mask: sums.iter().map(|e| e.2).collect(),
            colors: if had_colors {
                sums.iter()
                    .map(|(_, c, _, n, _)| scale_vec(*c, 1.0 / *n as f32))
                    .collect()
            } else {
                Vec::new()
            },
            // UV cluster dirata-rata; di seam tekstur bisa meleset,
            // tapi tetap sejajar dan tidak merusak topologi.
            uvs: if had_uvs {
                sums.iter()
                    .map(|(_, _, _, n, uv)| [uv[0] / *n as f32, uv[1] / *n as f32])
                    .collect()
            } else {
                Vec::new()
            },
        };
        if new_mesh.mask.iter().all(|&m| m == 0.0) {
            new_mesh.mask.clear();
        }
        new_mesh.recompute_normals();
        let total = new_mesh.vertices.len();
        self.objects[self.active].mesh = new_mesh;
        Ok(total)
    }

    /// Hapus objek aktif; objek terakhir tidak pernah dihapus.
    pub fn delete_active(&mut self) {
        if self.objects.len() <= 1 || self.active >= self.objects.len() {
            return;
        }
        let removed = self.active;
        self.objects.remove(removed);
        // Binding objek yang dihapus dibuang, indeks sesudahnya geser.
        if let Some(rig) = &mut self.rig {
            rig.bindings.retain(|b| b.object != removed);
            for binding in &mut rig.bindings {
                if binding.object > removed {
                    binding.object -= 1;
                }
            }
        }
        if self.active >= self.objects.len() {
            self.active = self.objects.len() - 1;
        }
    }

    pub fn cycle_active(&mut self) {
        if !self.objects.is_empty() {
            self.active = (self.active + 1) % self.objects.len();
        }
    }

    pub fn active_mut(&mut self) -> &mut Object {
        &mut self.objects[self.active]
    }

    /// Subdivisi mesh objek aktif: tiap segitiga jadi 4 memakai titik
    /// tengah edge bersama (satu vertex per pasangan indeks terurut,
    /// jadi edge yang dipakai dua segitiga tidak retak), posisi titik
    /// tengah = rata-rata kedua ujung, normal dihitung ulang.
    /// Mengembalikan total jumlah vertex sesudah subdivisi. Bila hasil
    /// melebihi MAX_SUBDIVIDE_VERTICES, ditolak tanpa mengubah mesh.
    pub fn subdivide_active(&mut self) -> Result<usize, String> {
        let saved_pose = self.prepare_topology_active();
        let result = self.subdivide_active_inner();
        self.finish_topology_active(saved_pose, result.is_ok());
        result
    }

    fn subdivide_active_inner(&mut self) -> Result<usize, String> {
        if self.active >= self.objects.len() {
            return Err("Subdivisi ditolak: tidak ada objek aktif.".into());
        }
        let mesh = &mut self.objects[self.active].mesh;
        // Edge unik terurut: sekaligus hitungan hasil untuk cek batas
        // sebelum mesh diubah, dan tabel lookup titik tengah.
        let mut edges: Vec<(u32, u32)> = Vec::with_capacity(mesh.indices.len());
        for tri in mesh.indices.chunks_exact(3) {
            for (a, b) in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
                edges.push(if a < b { (a, b) } else { (b, a) });
            }
        }
        edges.sort_unstable();
        edges.dedup();
        let total = mesh.vertices.len() + edges.len();
        if total > MAX_SUBDIVIDE_VERTICES {
            return Err(format!(
                "Subdivisi ditolak: hasilnya {total} vertex, melebihi batas {MAX_SUBDIVIDE_VERTICES} vertex."
            ));
        }
        let base = mesh.vertices.len() as u32;
        let midpoint = |a: u32, b: u32| {
            let key = if a < b { (a, b) } else { (b, a) };
            base + edges.binary_search(&key).unwrap() as u32
        };
        let mut vertices = mesh.vertices.clone();
        // Mask titik tengah = rata-rata mask kedua ujung (tetap kosong
        // bila mesh belum punya mask).
        let mut mask = mesh.mask.clone();
        let mut colors = mesh.colors.clone();
        let mut uvs = mesh.uvs.clone();
        for &(a, b) in &edges {
            if !mask.is_empty() {
                mask.push((mesh.mask_at(a as usize) + mesh.mask_at(b as usize)) * 0.5);
            }
            if !colors.is_empty() {
                let (ca, cb) = (
                    mesh.color_at(a as usize, [1.0; 3]),
                    mesh.color_at(b as usize, [1.0; 3]),
                );
                colors.push(scale_vec(add(ca, cb), 0.5));
            }
            if !uvs.is_empty() {
                let (ua, ub) = (mesh.uv_at(a as usize), mesh.uv_at(b as usize));
                uvs.push([(ua[0] + ub[0]) * 0.5, (ua[1] + ub[1]) * 0.5]);
            }
            let (va, vb) = (mesh.vertices[a as usize], mesh.vertices[b as usize]);
            vertices.push(Vertex {
                position: scale_vec(add(va.position, vb.position), 0.5),
                normal: scale_vec(add(va.normal, vb.normal), 0.5),
            });
        }
        let mut indices = Vec::with_capacity(mesh.indices.len() * 4);
        for tri in mesh.indices.chunks_exact(3) {
            let (a, b, c) = (tri[0], tri[1], tri[2]);
            let (ab, bc, ca) = (midpoint(a, b), midpoint(b, c), midpoint(c, a));
            indices.extend_from_slice(&[a, ab, ca, ab, b, bc, ca, bc, c, ab, bc, ca]);
        }
        mesh.vertices = vertices;
        mesh.indices = indices;
        mesh.mask = mask;
        mesh.colors = colors;
        mesh.uvs = uvs;
        mesh.recompute_normals();
        Ok(total)
    }

    /// Remesh sederhana objek aktif: subdivisi sekali (bila hasil masih
    /// di bawah MAX_SUBDIVIDE_VERTICES) lalu penghalusan Taubin terbatas
    /// (lambda/mu bergantian, nyaris tanpa penyusutan volume) supaya
    /// topologi lebih rata untuk sculpt berikutnya. Ini BUKAN voxel
    /// remesh: bentuk asal dipertahankan, tidak menutup lubang dan tidak
    /// menyatukan permukaan yang bersinggungan. Bila subdivisi sudah
    /// mentok batas, hanya penghalusan yang jalan. Vertex termask dan
    /// tepi terbuka (boundary) tidak digerakkan penghalusan.
    /// Mengembalikan total vertex sesudahnya.
    pub fn remesh_active(&mut self) -> Result<usize, String> {
        if self.active >= self.objects.len() {
            return Err("Remesh ditolak: tidak ada objek aktif.".into());
        }
        if self.objects[self.active].mesh.vertices.is_empty() {
            return Err("Remesh ditolak: mesh kosong.".into());
        }
        // Pose di-reset + ikat ulang sesudahnya (seperti Detail+/-),
        // supaya bind tidak basi oleh penghalusan.
        let saved_pose = self.prepare_topology_active();
        // Err subdivisi (melebihi batas) bukan kegagalan remesh:
        // mesh yang sudah padat cukup dihaluskan saja.
        let _ = self.subdivide_active_inner();
        let mesh = &mut self.objects[self.active].mesh;
        smooth_taubin(mesh, 4);
        mesh.recompute_normals();
        let total = mesh.vertices.len();
        self.finish_topology_active(saved_pose, true);
        Ok(total)
    }

    /// Gabung SEMUA objek jadi satu mesh: transform tiap objek diterapkan
    /// ke vertex (objek hasil di titik asal, tanpa rotasi/skala), nama dan
    /// warna mengikuti objek aktif, mask tiap objek ikut terbawa.
    /// False bila objek kurang dari dua. Bisa di-undo lewat History.
    pub fn join_all(&mut self) -> bool {
        if self.objects.len() < 2 || self.active >= self.objects.len() {
            return false;
        }
        // Pose di-reset supaya gabungan dari bentuk bind, lalu rig
        // dibuang (indeks objek berubah total); Rig Otomatis bisa
        // dibuat lagi untuk mesh gabungan.
        self.reset_pose();
        let active = &self.objects[self.active];
        let (name, color) = (active.name.clone(), active.color);
        let any_colors = self.objects.iter().any(|o| o.mesh.has_colors());
        let any_uvs = self.objects.iter().any(|o| o.mesh.has_uvs());
        let active_texture = active.texture.clone();
        let mut mesh = Mesh::new();
        for obj in &self.objects {
            let base = mesh.vertices.len() as u32;
            for (i, v) in obj.mesh.vertices.iter().enumerate() {
                // Normal dunia pendekatan: skala lalu rotasi, normalisasi.
                let scaled = [
                    v.normal[0] * obj.scale[0],
                    v.normal[1] * obj.scale[1],
                    v.normal[2] * obj.scale[2],
                ];
                mesh.vertices.push(Vertex {
                    position: transform_point(obj, v.position),
                    normal: normalize(rotate(scaled, obj.rotation)),
                });
                mesh.mask.push(obj.mesh.mask_at(i));
                if any_colors {
                    mesh.colors.push(obj.mesh.color_at(i, obj.color));
                }
                if any_uvs {
                    mesh.uvs.push(obj.mesh.uv_at(i));
                }
            }
            mesh.indices
                .extend(obj.mesh.indices.iter().map(|&i| i + base));
        }
        if mesh.mask.iter().all(|&m| m == 0.0) {
            mesh.mask.clear(); // tetap lazy bila tidak ada mask sama sekali
        }
        let mut joined = Object::new(name, mesh);
        joined.color = color;
        // Tekstur gabungan mengikuti objek aktif; tekstur objek lain
        // tidak bisa ikut dalam satu material (bisa di-undo).
        joined.texture = active_texture;
        self.objects = vec![joined];
        self.active = 0;
        self.rig = None;
        self.animation = None;
        true
    }
}

/// Penghalusan Taubin: pasangan langkah lambda positif / mu negatif
/// sedikit lebih besar, menghaluskan tanpa menyusutkan volume seperti
/// Laplacian biasa. Vertex berposisi sama (seam cube/sphere yang
/// diduplikat) digerakkan serempak supaya permukaan tidak retak;
/// vertex tepi terbuka dan termask penuh dipaku.
fn smooth_taubin(mesh: &mut Mesh, pairs: usize) {
    use std::collections::HashMap;
    // Kelompokkan vertex berposisi (nyaris) sama.
    let mut canon_of: Vec<usize> = Vec::with_capacity(mesh.vertices.len());
    let mut canon_pos: Vec<Vec3> = Vec::new();
    let mut by_pos: HashMap<(i64, i64, i64), usize> = HashMap::new();
    for v in &mesh.vertices {
        let key = (
            (v.position[0] * 100_000.0).round() as i64,
            (v.position[1] * 100_000.0).round() as i64,
            (v.position[2] * 100_000.0).round() as i64,
        );
        let id = *by_pos.entry(key).or_insert_with(|| {
            canon_pos.push(v.position);
            canon_pos.len() - 1
        });
        canon_of.push(id);
    }
    // Edge unik antar-kelompok + deteksi tepi terbuka (edge dipakai
    // satu segitiga saja) dari edge vertex aslinya.
    let mut edges: Vec<(usize, usize)> = Vec::new();
    let mut raw_edges: Vec<(u32, u32)> = Vec::new();
    for tri in mesh.indices.chunks_exact(3) {
        for (a, b) in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
            raw_edges.push(if a < b { (a, b) } else { (b, a) });
            let (ca, cb) = (canon_of[a as usize], canon_of[b as usize]);
            if ca != cb {
                edges.push(if ca < cb { (ca, cb) } else { (cb, ca) });
            }
        }
    }
    edges.sort_unstable();
    edges.dedup();
    raw_edges.sort_unstable();
    let mut pinned = vec![false; canon_pos.len()];
    let mut run = 0;
    while run < raw_edges.len() {
        let mut end = run + 1;
        while end < raw_edges.len() && raw_edges[end] == raw_edges[run] {
            end += 1;
        }
        if end - run == 1 {
            pinned[canon_of[raw_edges[run].0 as usize]] = true;
            pinned[canon_of[raw_edges[run].1 as usize]] = true;
        }
        run = end;
    }
    // Faktor bebas per kelompok dari mask terbesar anggotanya.
    let mut free = vec![1.0f32; canon_pos.len()];
    for (i, &c) in canon_of.iter().enumerate() {
        free[c] = free[c].min(1.0 - mesh.mask_at(i));
    }
    for _ in 0..pairs {
        for factor in [0.5f32, -0.53] {
            let mut sums = vec![[0.0f32; 3]; canon_pos.len()];
            let mut counts = vec![0u32; canon_pos.len()];
            for &(a, b) in &edges {
                sums[a] = add(sums[a], canon_pos[b]);
                counts[a] += 1;
                sums[b] = add(sums[b], canon_pos[a]);
                counts[b] += 1;
            }
            for c in 0..canon_pos.len() {
                if pinned[c] || counts[c] == 0 || free[c] <= 0.0 {
                    continue;
                }
                let avg = scale_vec(sums[c], 1.0 / counts[c] as f32);
                canon_pos[c] = add(
                    canon_pos[c],
                    scale_vec(sub(avg, canon_pos[c]), factor * free[c]),
                );
            }
        }
    }
    for (v, &c) in mesh.vertices.iter_mut().zip(&canon_of) {
        v.position = canon_pos[c];
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Brush {
    Draw,
    Smooth,
    Grab,
    Inflate,
    Flatten,
    Crease,
    Pinch,
    Clay,
    SnakeHook,
}

/// Uji cepat ray terhadap AABB (metode slab); menolak cepat sebelum
/// menguji semua segitiga di mesh.
fn ray_hits_aabb(origin: Vec3, dir: Vec3, min: Vec3, max: Vec3) -> bool {
    let mut tmin = 0.0f32;
    let mut tmax = f32::INFINITY;
    for i in 0..3 {
        if dir[i].abs() < 1e-12 {
            if origin[i] < min[i] - 1e-6 || origin[i] > max[i] + 1e-6 {
                return false;
            }
        } else {
            let inv = 1.0 / dir[i];
            let mut t0 = (min[i] - origin[i]) * inv;
            let mut t1 = (max[i] - origin[i]) * inv;
            if t0 > t1 {
                std::mem::swap(&mut t0, &mut t1);
            }
            tmin = tmin.max(t0);
            tmax = tmax.min(t1);
            if tmax < tmin {
                return false;
            }
        }
    }
    tmax >= 0.0
}

/// Raycast segitiga dua sisi (Möller–Trumbore). Mengembalikan
/// (jarak sepanjang `dir`, titik hit) terdekat; `dir` ternormalisasi
/// berarti jarak = jarak dunia sebenarnya.
pub fn raycast(mesh: &Mesh, origin: Vec3, dir: Vec3) -> Option<(f32, Vec3)> {
    if mesh.vertices.is_empty() || mesh.indices.len() < 3 {
        return None;
    }
    let mut bmin = mesh.vertices[0].position;
    let mut bmax = bmin;
    for v in &mesh.vertices[1..] {
        for i in 0..3 {
            bmin[i] = bmin[i].min(v.position[i]);
            bmax[i] = bmax[i].max(v.position[i]);
        }
    }
    if !ray_hits_aabb(origin, dir, bmin, bmax) {
        return None;
    }
    let mut best: Option<(f32, Vec3)> = None;
    for tri in mesh.indices.chunks_exact(3) {
        let p0 = mesh.vertices[tri[0] as usize].position;
        let e1 = sub(mesh.vertices[tri[1] as usize].position, p0);
        let e2 = sub(mesh.vertices[tri[2] as usize].position, p0);
        let pv = cross(dir, e2);
        let det = dot(e1, pv);
        if det.abs() < 1e-8 {
            continue; // ray sejajar segitiga
        }
        let inv_det = 1.0 / det;
        let tv = sub(origin, p0);
        let u = dot(tv, pv) * inv_det;
        if !(-1e-6..=1.0 + 1e-6).contains(&u) {
            continue;
        }
        let qv = cross(tv, e1);
        let v = dot(dir, qv) * inv_det;
        if v < -1e-6 || u + v > 1.0 + 1e-6 {
            continue;
        }
        let t = dot(e2, qv) * inv_det;
        if t > 1e-6 && best.is_none_or(|(bt, _)| t < bt) {
            best = Some((t, add(origin, scale_vec(dir, t))));
        }
    }
    best
}

/// Falloff smoothstep: 1 di pusat, 0 di tepi radius.
fn falloff(distance: f32, radius: f32) -> f32 {
    let t = (1.0 - distance / radius).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn dist_sq(a: Vec3, b: Vec3) -> f32 {
    let d = sub(a, b);
    dot(d, d)
}

/// Rata-rata normal vertex dalam radius brush, terbobot falloff.
/// Dipakai Draw/Flatten sebagai arah permukaan di titik sentuh.
fn brush_normal(mesh: &Mesh, center: Vec3, radius: f32) -> Vec3 {
    let radius_sq = radius * radius;
    let mut sum = [0.0; 3];
    for v in &mesh.vertices {
        let d2 = dist_sq(v.position, center);
        if d2 >= radius_sq {
            continue;
        }
        let f = falloff(d2.sqrt(), radius);
        if f > 0.0 {
            sum = add(sum, scale_vec(v.normal, f));
        }
    }
    normalize(sum)
}

/// Sculpt di ruang lokal mesh. `center`/`radius`/`strength` satuan lokal.
/// Draw: geser sepanjang normal permukaan rata-rata (strength boleh negatif).
/// Smooth: tarik ke rata-rata tetangga topologis, strength 0..1.
/// Grab: geser sebesar `grab_delta`.
/// Inflate: geser sepanjang normal tiap vertex (mengembang, strength boleh negatif).
/// Flatten: proyeksikan ke bidang singgung di `center`, strength 0..1.
/// Crease: seperti Flatten, tapi sekaligus ditekan ke dalam sepanjang
/// -normal rata-rata sedalam strength * radius * 0.2 di pusat brush,
/// strength 0..1; hasilnya lekukan tajam di garis stroke.
/// Pinch: tarik vertex ke arah pusat brush di bidang singgung
/// (komponen normal dibuang), strength 0..1; mempertajam tepi/lekukan.
/// Clay: bangun lapisan rata setinggi radius * 0.3 * strength di atas
/// bidang singgung di `center`; vertex yang sudah setinggi itu tidak
/// naik lagi, jadi stroke berulang tidak menumpuk tanpa batas.
/// SnakeHook: tarik vertex mengikuti `grab_delta` seperti Grab, tapi
/// falloff dipertajam (pangkat 2 - strength, strength 0..1): pusat
/// mengikuti penuh, tepi nyaris diam, jadi permukaan memanjang seperti
/// tentakel/ular mengikuti stroke. Pusat brush sebaiknya mengikuti
/// titik sentuh tiap gerakan (bukan titik awal seperti Grab).
/// Semua brush menghormati mask: vertex termask penuh (1) tidak bergerak,
/// mask sebagian mengurangi gerakan sebanding (1 - mask).
/// Normal dihitung ulang di akhir.
pub fn sculpt(
    mesh: &mut Mesh,
    center: Vec3,
    radius: f32,
    strength: f32,
    brush: Brush,
    grab_delta: Vec3,
) {
    if radius <= 0.0 || mesh.vertices.is_empty() {
        return;
    }
    let radius_sq = radius * radius;
    let has_mask = mesh.mask.len() == mesh.vertices.len();
    let mut moved = false;
    match brush {
        Brush::Draw => {
            let dir = brush_normal(mesh, center, radius);
            if length(dir) > 0.0 {
                for (i, v) in mesh.vertices.iter_mut().enumerate() {
                    let d2 = dist_sq(v.position, center);
                    if d2 >= radius_sq {
                        continue;
                    }
                    let free = if has_mask { 1.0 - mesh.mask[i] } else { 1.0 };
                    let f = falloff(d2.sqrt(), radius) * free;
                    if f > 0.0 {
                        v.position = add(v.position, scale_vec(dir, strength * f));
                        moved = true;
                    }
                }
            }
        }
        Brush::Inflate => {
            for (i, v) in mesh.vertices.iter_mut().enumerate() {
                let d2 = dist_sq(v.position, center);
                if d2 >= radius_sq {
                    continue;
                }
                let free = if has_mask { 1.0 - mesh.mask[i] } else { 1.0 };
                let f = falloff(d2.sqrt(), radius) * free;
                if f > 0.0 {
                    v.position = add(v.position, scale_vec(v.normal, strength * f));
                    moved = true;
                }
            }
        }
        Brush::Flatten => {
            let n = brush_normal(mesh, center, radius);
            if length(n) > 0.0 {
                let strength = strength.clamp(0.0, 1.0);
                for (i, v) in mesh.vertices.iter_mut().enumerate() {
                    let d2 = dist_sq(v.position, center);
                    if d2 >= radius_sq {
                        continue;
                    }
                    let free = if has_mask { 1.0 - mesh.mask[i] } else { 1.0 };
                    let f = falloff(d2.sqrt(), radius) * free;
                    if f > 0.0 {
                        // Jarak bertanda ke bidang singgung di center.
                        let d = dot(sub(v.position, center), n);
                        v.position = sub(v.position, scale_vec(n, d * strength * f));
                        moved = true;
                    }
                }
            }
        }
        Brush::Crease => {
            let n = brush_normal(mesh, center, radius);
            if length(n) > 0.0 {
                let strength = strength.clamp(0.0, 1.0);
                for (i, v) in mesh.vertices.iter_mut().enumerate() {
                    let d2 = dist_sq(v.position, center);
                    if d2 >= radius_sq {
                        continue;
                    }
                    let free = if has_mask { 1.0 - mesh.mask[i] } else { 1.0 };
                    let f = falloff(d2.sqrt(), radius) * free;
                    if f > 0.0 {
                        // Tarik ke bidang singgung (d -> 0) sekaligus tekan
                        // ke dalam: pusat (f=1, d=0) tenggelam paling dalam,
                        // tepi brush nyaris hanya diratakan.
                        let d = dot(sub(v.position, center), n);
                        let depth = d + radius * 0.2;
                        v.position = sub(v.position, scale_vec(n, depth * strength * f));
                        moved = true;
                    }
                }
            }
        }
        Brush::Pinch => {
            let n = brush_normal(mesh, center, radius);
            if length(n) > 0.0 {
                let strength = strength.clamp(0.0, 1.0);
                for (i, v) in mesh.vertices.iter_mut().enumerate() {
                    let d2 = dist_sq(v.position, center);
                    if d2 >= radius_sq {
                        continue;
                    }
                    let free = if has_mask { 1.0 - mesh.mask[i] } else { 1.0 };
                    let f = falloff(d2.sqrt(), radius) * free;
                    if f > 0.0 {
                        // Ke pusat brush, tapi hanya komponen bidang
                        // singgung: permukaan tidak ikut tenggelam/naik.
                        let to_center = sub(center, v.position);
                        let tangent = sub(to_center, scale_vec(n, dot(to_center, n)));
                        v.position =
                            add(v.position, scale_vec(tangent, strength * f));
                        moved = true;
                    }
                }
            }
        }
        Brush::Clay => {
            let n = brush_normal(mesh, center, radius);
            if length(n) > 0.0 {
                let strength = strength.clamp(0.0, 1.0);
                // Tinggi lapisan target di atas bidang singgung.
                let target = radius * 0.3 * strength;
                for (i, v) in mesh.vertices.iter_mut().enumerate() {
                    let d2 = dist_sq(v.position, center);
                    if d2 >= radius_sq {
                        continue;
                    }
                    let free = if has_mask { 1.0 - mesh.mask[i] } else { 1.0 };
                    let f = falloff(d2.sqrt(), radius) * free;
                    if f > 0.0 {
                        let d = dot(sub(v.position, center), n);
                        if d < target {
                            v.position =
                                add(v.position, scale_vec(n, (target - d) * f * 0.5));
                            moved = true;
                        }
                    }
                }
            }
        }
        Brush::Grab => {
            for (i, v) in mesh.vertices.iter_mut().enumerate() {
                let d2 = dist_sq(v.position, center);
                if d2 >= radius_sq {
                    continue;
                }
                let free = if has_mask { 1.0 - mesh.mask[i] } else { 1.0 };
                let f = falloff(d2.sqrt(), radius) * free;
                if f > 0.0 {
                    v.position = add(v.position, scale_vec(grab_delta, f));
                    moved = true;
                }
            }
        }
        Brush::SnakeHook => {
            // Kekuatan mengatur ketajaman falloff, bukan jarak: pusat
            // selalu mengikuti delta penuh, strength besar = daerah
            // tertarik lebih lebar.
            let exponent = 2.0 - strength.clamp(0.0, 1.0);
            for (i, v) in mesh.vertices.iter_mut().enumerate() {
                let d2 = dist_sq(v.position, center);
                if d2 >= radius_sq {
                    continue;
                }
                let free = if has_mask { 1.0 - mesh.mask[i] } else { 1.0 };
                let f = falloff(d2.sqrt(), radius).powf(exponent) * free;
                if f > 0.0 {
                    v.position = add(v.position, scale_vec(grab_delta, f));
                    moved = true;
                }
            }
        }
        Brush::Smooth => {
            // Hanya kumpulkan tetangga untuk vertex yang berada di dalam
            // radius brush (menghindari kerja penuh pada mesh padat).
            let mut weights = vec![0.0f32; mesh.vertices.len()];
            let mut any_in_radius = false;
            for (i, v) in mesh.vertices.iter().enumerate() {
                let d2 = dist_sq(v.position, center);
                if d2 < radius_sq {
                    let free = if has_mask { 1.0 - mesh.mask[i] } else { 1.0 };
                    let f = falloff(d2.sqrt(), radius) * free;
                    if f > 0.0 {
                        weights[i] = f;
                        any_in_radius = true;
                    }
                }
            }
            if any_in_radius {
                let mut sums = vec![[0.0f32; 3]; mesh.vertices.len()];
                let mut counts = vec![0u32; mesh.vertices.len()];
                for tri in mesh.indices.chunks_exact(3) {
                    let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
                    if weights[i0] == 0.0 && weights[i1] == 0.0 && weights[i2] == 0.0 {
                        continue;
                    }
                    let (p0, p1, p2) = (
                        mesh.vertices[i0].position,
                        mesh.vertices[i1].position,
                        mesh.vertices[i2].position,
                    );
                    if weights[i0] > 0.0 {
                        sums[i0] = add(sums[i0], add(p1, p2));
                        counts[i0] += 2;
                    }
                    if weights[i1] > 0.0 {
                        sums[i1] = add(sums[i1], add(p0, p2));
                        counts[i1] += 2;
                    }
                    if weights[i2] > 0.0 {
                        sums[i2] = add(sums[i2], add(p0, p1));
                        counts[i2] += 2;
                    }
                }
                let strength = strength.clamp(0.0, 1.0);
                for (i, v) in mesh.vertices.iter_mut().enumerate() {
                    let f = weights[i];
                    if f > 0.0 && counts[i] > 0 {
                        let avg = scale_vec(sums[i], 1.0 / counts[i] as f32);
                        v.position = add(v.position, scale_vec(sub(avg, v.position), strength * f));
                        moved = true;
                    }
                }
            }
        }
    }
    if moved {
        mesh.recompute_normals();
    }
}

/// Seperti `sculpt`, tapi sapuan yang sama juga diterapkan di titik
/// cermin sumbu X lokal (bidang x=0 ruang mesh): `center` dan
/// `grab_delta` komponen X dinegasikan untuk sapuan cerminnya.
/// Kedua sapuan dihitung dari snapshot posisi yang sama lalu deltanya
/// dijumlah, jadi hasilnya persis simetris dan tidak tergantung urutan
/// (daerah tumpang tindih di dekat bidang cermin menerima kedua delta).
/// shortcut: clone mesh per sapuan demi delta simetris persis; upgrade
/// ke hitung delta tanpa clone bila mesh raksasa terasa lambat di HP.
pub fn sculpt_mirrored_x(
    mesh: &mut Mesh,
    center: Vec3,
    radius: f32,
    strength: f32,
    brush: Brush,
    grab_delta: Vec3,
) {
    if radius <= 0.0 {
        return;
    }
    let before: Vec<Vec3> = mesh.vertices.iter().map(|v| v.position).collect();
    let mut mirrored = mesh.clone();
    sculpt(
        &mut mirrored,
        [-center[0], center[1], center[2]],
        radius,
        strength,
        brush,
        [-grab_delta[0], grab_delta[1], grab_delta[2]],
    );
    sculpt(mesh, center, radius, strength, brush, grab_delta);
    for (v, (m, b)) in mesh
        .vertices
        .iter_mut()
        .zip(mirrored.vertices.iter().zip(&before))
    {
        v.position = add(v.position, sub(m.position, *b));
    }
    mesh.recompute_normals();
}

/// Usap mask: naikkan mask vertex dalam radius sebesar
/// falloff * strength (strength 0..1, dijepit hasil 0..1).
/// Vertex termask terlindungi dari semua brush sculpt.
pub fn paint_mask(mesh: &mut Mesh, center: Vec3, radius: f32, strength: f32) {
    if radius <= 0.0 {
        return;
    }
    mesh.ensure_mask();
    let strength = strength.clamp(0.0, 1.0);
    for (i, v) in mesh.vertices.iter().enumerate() {
        let f = falloff(length(sub(v.position, center)), radius);
        if f > 0.0 {
            mesh.mask[i] = (mesh.mask[i] + f * strength).clamp(0.0, 1.0);
        }
    }
}

/// Usap vertex paint: campur warna vertex ke `color` sebesar
/// falloff * strength (strength 0..1). Vertex yang belum dicat mulai
/// dari `base` (warna material objek). Mask menghormati cat juga:
/// vertex termask penuh tidak berubah warna.
pub fn paint_color(
    mesh: &mut Mesh,
    center: Vec3,
    radius: f32,
    strength: f32,
    color: Vec3,
    base: Vec3,
) {
    paint_color_centers(mesh, &[center], radius, strength, color, base);
}

/// Seperti `paint_color`, tapi stroke dicerminkan terhadap bidang
/// X=0 lokal (Symmetry X). Bobot diambil terbesar dari kedua pusat,
/// jadi hasilnya persis simetris walau daerahnya tumpang tindih.
pub fn paint_color_mirrored_x(
    mesh: &mut Mesh,
    center: Vec3,
    radius: f32,
    strength: f32,
    color: Vec3,
    base: Vec3,
) {
    paint_color_centers(
        mesh,
        &[center, [-center[0], center[1], center[2]]],
        radius,
        strength,
        color,
        base,
    );
}

fn paint_color_centers(
    mesh: &mut Mesh,
    centers: &[Vec3],
    radius: f32,
    strength: f32,
    color: Vec3,
    base: Vec3,
) {
    if radius <= 0.0 {
        return;
    }
    mesh.ensure_colors(base);
    let strength = strength.clamp(0.0, 1.0);
    let color = [
        color[0].clamp(0.0, 1.0),
        color[1].clamp(0.0, 1.0),
        color[2].clamp(0.0, 1.0),
    ];
    for i in 0..mesh.vertices.len() {
        let pos = mesh.vertices[i].position;
        let f = centers
            .iter()
            .map(|c| falloff(length(sub(pos, *c)), radius))
            .fold(0.0f32, f32::max)
            * strength
            * (1.0 - mesh.mask_at(i));
        if f > 0.0 {
            let old = mesh.colors[i];
            mesh.colors[i] = [
                old[0] + (color[0] - old[0]) * f,
                old[1] + (color[1] - old[1]) * f,
                old[2] + (color[2] - old[2]) * f,
            ];
        }
    }
}

fn rot_x(p: Vec3, angle: f32) -> Vec3 {
    let (s, c) = angle.sin_cos();
    [p[0], c * p[1] - s * p[2], s * p[1] + c * p[2]]
}

fn rot_y(p: Vec3, angle: f32) -> Vec3 {
    let (s, c) = angle.sin_cos();
    [c * p[0] + s * p[2], p[1], -s * p[0] + c * p[2]]
}

fn rot_z(p: Vec3, angle: f32) -> Vec3 {
    let (s, c) = angle.sin_cos();
    [c * p[0] - s * p[1], s * p[0] + c * p[1], p[2]]
}

/// Rotasi Euler XYZ: X diterapkan dulu, lalu Y, lalu Z.
fn rotate(p: Vec3, rotation: Vec3) -> Vec3 {
    rot_z(rot_y(rot_x(p, rotation[0]), rotation[1]), rotation[2])
}

/// Kebalikan `rotate`: sudut negatif, urutan sumbu terbalik.
fn rotate_inv(p: Vec3, rotation: Vec3) -> Vec3 {
    rot_x(rot_y(rot_z(p, -rotation[2]), -rotation[1]), -rotation[0])
}

/// Titik lokal -> dunia: scale, lalu rotasi Euler XYZ, lalu position.
pub fn transform_point(obj: &Object, p: Vec3) -> Vec3 {
    let scaled = [p[0] * obj.scale[0], p[1] * obj.scale[1], p[2] * obj.scale[2]];
    add(rotate(scaled, obj.rotation), obj.position)
}

fn inv_scale_component(s: f32) -> f32 {
    if s == 0.0 {
        0.0
    } else {
        1.0 / s
    }
}

/// Ray dunia -> ruang lokal objek (untuk raycast/sculpt di mesh lokal).
/// `dir` hasil ternormalisasi.
pub fn inverse_transform_ray(obj: &Object, origin: Vec3, dir: Vec3) -> (Vec3, Vec3) {
    let inv = [
        inv_scale_component(obj.scale[0]),
        inv_scale_component(obj.scale[1]),
        inv_scale_component(obj.scale[2]),
    ];
    let o = rotate_inv(sub(origin, obj.position), obj.rotation);
    let d = rotate_inv(dir, obj.rotation);
    (
        [o[0] * inv[0], o[1] * inv[1], o[2] * inv[2]],
        normalize([d[0] * inv[0], d[1] * inv[1], d[2] * inv[2]]),
    )
}

/// Export Wavefront OBJ: semua objek, transform diterapkan ke v/vn.
pub fn export_obj(scene: &Scene) -> String {
    let mut out = String::new();
    let mut offset = 0u32;
    for obj in &scene.objects {
        out.push_str(&format!("o {}\n", obj.name));
        // Warna material sederhana: komentar yang bisa dibaca ulang impor
        // kita + usemtl bernama hex (tanpa .mtl, Blender mengabaikannya
        // dengan aman bila materialnya tidak ada).
        let c = obj.color;
        out.push_str(&format!(
            "# taliat3d-color {:.6} {:.6} {:.6}\nusemtl taliat3d_{:02x}{:02x}{:02x}\n",
            c[0],
            c[1],
            c[2],
            (c[0].clamp(0.0, 1.0) * 255.0).round() as u8,
            (c[1].clamp(0.0, 1.0) * 255.0).round() as u8,
            (c[2].clamp(0.0, 1.0) * 255.0).round() as u8,
        ));
        for (i, v) in obj.mesh.vertices.iter().enumerate() {
            let p = transform_point(obj, v.position);
            if obj.mesh.has_colors() {
                // Vertex color gaya Blender/MeshLab: v x y z r g b.
                let c = obj.mesh.color_at(i, obj.color);
                out.push_str(&format!(
                    "v {:.6} {:.6} {:.6} {:.6} {:.6} {:.6}\n",
                    p[0], p[1], p[2], c[0], c[1], c[2]
                ));
            } else {
                out.push_str(&format!("v {:.6} {:.6} {:.6}\n", p[0], p[1], p[2]));
            }
        }
        for v in &obj.mesh.vertices {
            // Normal: bagi scale (normal matrix), rotasi, normalisasi.
            let n = [
                v.normal[0] * inv_scale_component(obj.scale[0]),
                v.normal[1] * inv_scale_component(obj.scale[1]),
                v.normal[2] * inv_scale_component(obj.scale[2]),
            ];
            let n = normalize(rotate(n, obj.rotation));
            out.push_str(&format!("vn {:.6} {:.6} {:.6}\n", n[0], n[1], n[2]));
        }
        if obj.mesh.has_uvs() {
            for uv in &obj.mesh.uvs {
                out.push_str(&format!("vt {:.6} {:.6}\n", uv[0], uv[1]));
            }
        }
        if let Some(texture) = &obj.texture {
            out.push_str(&format!("# taliat3d-texture {}\n", texture.name));
        }
        for tri in obj.mesh.indices.chunks_exact(3) {
            let (a, b, c) = (tri[0] + offset + 1, tri[1] + offset + 1, tri[2] + offset + 1);
            if obj.mesh.has_uvs() {
                out.push_str(&format!("f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}\n"));
            } else {
                out.push_str(&format!("f {a}//{a} {b}//{b} {c}//{c}\n"));
            }
        }
        offset += obj.mesh.vertices.len() as u32;
    }
    out
}

/// Export STL biner: semua objek, transform diterapkan ke vertex,
/// normal segitiga dihitung dari winding hasil transform.
/// Header 80 byte tidak diawali "solid" (itu penanda STL ASCII).
pub fn export_stl(scene: &Scene) -> Vec<u8> {
    let triangles: usize = scene.objects.iter().map(|o| o.mesh.triangle_count()).sum();
    let mut out = Vec::with_capacity(84 + 50 * triangles);
    let mut header = [0u8; 80];
    header[..19].copy_from_slice(b"Taliat3D binary STL");
    out.extend_from_slice(&header);
    out.extend_from_slice(&(triangles as u32).to_le_bytes());
    for obj in &scene.objects {
        for tri in obj.mesh.indices.chunks_exact(3) {
            let p = [
                transform_point(obj, obj.mesh.vertices[tri[0] as usize].position),
                transform_point(obj, obj.mesh.vertices[tri[1] as usize].position),
                transform_point(obj, obj.mesh.vertices[tri[2] as usize].position),
            ];
            let normal = normalize(cross(sub(p[1], p[0]), sub(p[2], p[0])));
            for v in [normal, p[0], p[1], p[2]] {
                for c in v {
                    out.extend_from_slice(&c.to_le_bytes());
                }
            }
            out.extend_from_slice(&0u16.to_le_bytes()); // attribute byte count
        }
    }
    out
}

/// CRC-32 (polinomial PNG) tanpa dependensi luar.
fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, entry) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *entry = c;
    }
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = table[((crc ^ b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc ^ 0xFFFF_FFFF
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &x in chunk {
            a += x as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

/// Encode PNG RGBA 8-bit tanpa dependensi luar. IDAT memakai blok
/// DEFLATE tersimpan (stored, tanpa kompresi): file lebih besar dari
/// PNG terkompresi, tapi encoder-nya kecil dan pasti benar.
/// shortcut: tanpa kompresi, ganti encoder ber-DEFLATE bila ukuran
/// file render mulai mengganggu.
pub fn encode_png_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 {
        return Err("ukuran gambar nol".into());
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or("ukuran gambar terlalu besar")?;
    if rgba.len() != expected {
        return Err(format!(
            "pixel RGBA {} byte, seharusnya {expected}",
            rgba.len()
        ));
    }
    // Data mentah: tiap baris diawali byte filter 0 (None).
    let stride = width as usize * 4;
    let mut raw = Vec::with_capacity((stride + 1) * height as usize);
    for row in rgba.chunks_exact(stride) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    // Stream zlib: header + blok stored maks 65535 byte + Adler-32.
    let mut idat = Vec::with_capacity(raw.len() + raw.len() / 65535 * 5 + 6);
    idat.extend_from_slice(&[0x78, 0x01]);
    let mut chunks = raw.chunks(65535).peekable();
    while let Some(chunk) = chunks.next() {
        idat.push(if chunks.peek().is_none() { 1 } else { 0 });
        let len = chunk.len() as u16;
        idat.extend_from_slice(&len.to_le_bytes());
        idat.extend_from_slice(&(!len).to_le_bytes());
        idat.extend_from_slice(chunk);
    }
    idat.extend_from_slice(&adler32(&raw).to_be_bytes());

    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let mut crc_data = Vec::with_capacity(4 + data.len());
        crc_data.extend_from_slice(kind);
        crc_data.extend_from_slice(data);
        out.extend_from_slice(&crc32(&crc_data).to_be_bytes());
    }
    let mut out = Vec::with_capacity(idat.len() + 64);
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA, tanpa interlace
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &idat);
    chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

/// Encode base64 standar (dengan padding) tanpa dependensi luar.
fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0] as u32,
            *chunk.get(1).unwrap_or(&0) as u32,
            *chunk.get(2).unwrap_or(&0) as u32,
        ];
        let n = (b[0] << 16) | (b[1] << 8) | b[2];
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// Escape string untuk JSON (nama objek/material).
fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Decode base64 standar; None bila ada karakter/padding rusak.
fn base64_decode(text: &str) -> Option<Vec<u8>> {
    fn value(byte: u8) -> Option<u32> {
        match byte {
            b'A'..=b'Z' => Some((byte - b'A') as u32),
            b'a'..=b'z' => Some((byte - b'a' + 26) as u32),
            b'0'..=b'9' => Some((byte - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes = text.as_bytes();
    if bytes.is_empty() || bytes.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for (i, chunk) in bytes.chunks_exact(4).enumerate() {
        let last = (i + 1) * 4 == bytes.len();
        let pad = chunk.iter().filter(|&&b| b == b'=').count();
        if pad > 0 && (!last || pad > 2 || chunk[..4 - pad].contains(&b'=')) {
            return None;
        }
        let mut n = 0u32;
        for &b in &chunk[..4 - pad] {
            n = (n << 6) | value(b)?;
        }
        n <<= 6 * pad;
        out.push((n >> 16) as u8);
        if pad < 2 {
            out.push((n >> 8) as u8);
        }
        if pad < 1 {
            out.push(n as u8);
        }
    }
    Some(out)
}

/// Export glTF 2.0 dasar (.gltf JSON, buffer biner tertanam base64):
/// satu node+mesh+material per objek, transform diterapkan ke vertex
/// (seperti OBJ/STL), warna material jadi baseColorFactor.
/// Tanpa tekstur/UV/animasi.
pub fn export_gltf(scene: &Scene) -> String {
    let mut buffer: Vec<u8> = Vec::new();
    let mut buffer_views = String::new();
    let mut accessors = String::new();
    let mut meshes = String::new();
    let mut materials = String::new();
    let mut nodes = String::new();
    // Tiap objek: 3 bufferView+accessor (posisi, normal, indeks).
    for (i, obj) in scene.objects.iter().enumerate() {
        let sep = if i == 0 { "" } else { "," };
        let positions: Vec<Vec3> = obj
            .mesh
            .vertices
            .iter()
            .map(|v| transform_point(obj, v.position))
            .collect();
        let normals: Vec<Vec3> = obj
            .mesh
            .vertices
            .iter()
            .map(|v| {
                let n = [
                    v.normal[0] * inv_scale_component(obj.scale[0]),
                    v.normal[1] * inv_scale_component(obj.scale[1]),
                    v.normal[2] * inv_scale_component(obj.scale[2]),
                ];
                normalize(rotate(n, obj.rotation))
            })
            .collect();
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for p in &positions {
            for k in 0..3 {
                min[k] = min[k].min(p[k]);
                max[k] = max[k].max(p[k]);
            }
        }
        if positions.is_empty() {
            min = [0.0; 3];
            max = [0.0; 3];
        }
        // Blok data per objek: posisi, normal, [warna COLOR_0], indeks.
        // Offset selalu kelipatan 4 (f32/u32).
        let colors: Vec<Vec3> = if obj.mesh.has_colors() {
            (0..obj.mesh.vertices.len())
                .map(|j| obj.mesh.color_at(j, obj.color))
                .collect()
        } else {
            Vec::new()
        };
        let mut blocks: Vec<&[Vec3]> = vec![&positions, &normals];
        if !colors.is_empty() {
            blocks.push(&colors);
        }
        let mut views: Vec<(usize, usize)> = Vec::new(); // (offset, byteLength)
        for data in blocks {
            let offset = buffer.len();
            for v in data {
                for c in v {
                    buffer.extend_from_slice(&c.to_le_bytes());
                }
            }
            views.push((offset, buffer.len() - offset));
        }
        let index_offset = buffer.len();
        for idx in &obj.mesh.indices {
            buffer.extend_from_slice(&idx.to_le_bytes());
        }
        views.push((index_offset, buffer.len() - index_offset));
        let index_slot = views.len() - 1;

        for (j, (offset, len)) in views.iter().enumerate() {
            let target = if j == index_slot { 34963 } else { 34962 };
            buffer_views.push_str(&format!(
                "{}{{\"buffer\":0,\"byteOffset\":{},\"byteLength\":{},\"target\":{}}}",
                if buffer_views.is_empty() { "" } else { "," },
                offset,
                len,
                target
            ));
        }
        // Indeks accessor global: hitung dari jumlah accessor sejauh ini.
        let base = accessors.matches("\"componentType\"").count();
        accessors.push_str(&format!(
            "{sep}{{\"bufferView\":{},\"componentType\":5126,\"count\":{},\"type\":\"VEC3\",\"min\":[{:?},{:?},{:?}],\"max\":[{:?},{:?},{:?}]}},\
             {{\"bufferView\":{},\"componentType\":5126,\"count\":{},\"type\":\"VEC3\"}}",
            base,
            positions.len(),
            min[0],
            min[1],
            min[2],
            max[0],
            max[1],
            max[2],
            base + 1,
            normals.len(),
        ));
        let color_attr = if colors.is_empty() {
            String::new()
        } else {
            accessors.push_str(&format!(
                ",{{\"bufferView\":{},\"componentType\":5126,\"count\":{},\"type\":\"VEC3\"}}",
                base + 2,
                colors.len(),
            ));
            format!(",\"COLOR_0\":{}", base + 2)
        };
        accessors.push_str(&format!(
            ",{{\"bufferView\":{},\"componentType\":5125,\"count\":{},\"type\":\"SCALAR\"}}",
            base + index_slot,
            obj.mesh.indices.len(),
        ));
        let name = json_escape(&obj.name);
        meshes.push_str(&format!(
            "{sep}{{\"name\":\"{name}\",\"primitives\":[{{\"attributes\":{{\"POSITION\":{},\"NORMAL\":{}{color_attr}}},\"indices\":{},\"material\":{i},\"mode\":4}}]}}",
            base,
            base + 1,
            base + index_slot,
        ));
        // Dengan COLOR_0, baseColorFactor putih supaya warna cat tidak
        // dikalikan warna material lagi (glTF mengalikan keduanya).
        let c = if colors.is_empty() { obj.color } else { [1.0; 3] };
        materials.push_str(&format!(
            "{sep}{{\"name\":\"{name}\",\"pbrMetallicRoughness\":{{\"baseColorFactor\":[{:?},{:?},{:?},1.0],\"metallicFactor\":0.0,\"roughnessFactor\":0.8}},\"doubleSided\":true}}",
            c[0].clamp(0.0, 1.0),
            c[1].clamp(0.0, 1.0),
            c[2].clamp(0.0, 1.0),
        ));
        nodes.push_str(&format!("{sep}{{\"name\":\"{name}\",\"mesh\":{i}}}"));
    }
    let node_indices: Vec<String> = (0..scene.objects.len()).map(|i| i.to_string()).collect();
    format!(
        "{{\"asset\":{{\"version\":\"2.0\",\"generator\":\"Taliat3D\"}},\
         \"scene\":0,\"scenes\":[{{\"nodes\":[{}]}}],\
         \"nodes\":[{nodes}],\"meshes\":[{meshes}],\"materials\":[{materials}],\
         \"accessors\":[{accessors}],\"bufferViews\":[{buffer_views}],\
         \"buffers\":[{{\"byteLength\":{},\"uri\":\"data:application/octet-stream;base64,{}\"}}]}}",
        node_indices.join(","),
        buffer.len(),
        base64_encode(&buffer),
    )
}

// Format proyek teks sederhana. Float ditulis dengan {:?} (representasi
// terpendek yang roundtrip persis untuk f32).
// shortcut: nama objek tidak boleh mengandung newline.
pub fn save_project(scene: &Scene) -> String {
    let mut out = format!("taliat3d-project 1\nactive {}\n", scene.active);
    for obj in &scene.objects {
        out.push_str(&format!("object {} {}\n", obj.name.len(), obj.name));
        for (label, v) in [
            ("position", obj.position),
            ("rotation", obj.rotation),
            ("scale", obj.scale),
            ("color", obj.color),
        ] {
            out.push_str(&format!("{label} {:?} {:?} {:?}\n", v[0], v[1], v[2]));
        }
        // Mask opsional: hanya ditulis bila ada yang > 0, file lama
        // tanpa baris ini tetap terbaca (tanpa mask).
        if obj.mesh.masked_count() > 0 {
            out.push_str(&format!("mask {}\n", obj.mesh.vertices.len()));
            for chunk in (0..obj.mesh.vertices.len()).collect::<Vec<_>>().chunks(12) {
                out.push_str("m");
                for &i in chunk {
                    out.push_str(&format!(" {:?}", obj.mesh.mask_at(i)));
                }
                out.push('\n');
            }
        }
        // Warna cat opsional: hanya ditulis bila mesh dicat, file lama
        // tanpa baris ini tetap terbaca (tanpa vertex paint).
        if obj.mesh.has_colors() {
            out.push_str(&format!("colors {}\n", obj.mesh.vertices.len()));
            for chunk in obj.mesh.colors.chunks(4) {
                out.push_str("c");
                for c in chunk {
                    out.push_str(&format!(" {:?} {:?} {:?}", c[0], c[1], c[2]));
                }
                out.push('\n');
            }
        }
        // UV opsional (v1.5): hanya ditulis bila mesh punya UV.
        if obj.mesh.has_uvs() {
            out.push_str(&format!("uvs {}\n", obj.mesh.uvs.len()));
            for chunk in obj.mesh.uvs.chunks(6) {
                out.push_str("t");
                for uv in chunk {
                    out.push_str(&format!(" {:?} {:?}", uv[0], uv[1]));
                }
                out.push('\n');
            }
        }
        // Tekstur opsional (v1.5): nama + bytes terenkode base64.
        // File lama tanpa blok ini tetap terbaca; file bertekstur
        // tidak bisa dibuka versi aplikasi sebelum v1.5.
        if let Some(texture) = &obj.texture {
            out.push_str(&format!(
                "texture {} {} {}\n",
                texture.name.len(),
                texture.name,
                texture.encoded.len()
            ));
            let encoded = base64_encode(&texture.encoded);
            for chunk in encoded.as_bytes().chunks(100) {
                out.push('x');
                out.push_str(std::str::from_utf8(chunk).unwrap_or(""));
                out.push('\n');
            }
        }
        out.push_str(&format!("vertices {}\n", obj.mesh.vertices.len()));
        for v in &obj.mesh.vertices {
            let (p, n) = (v.position, v.normal);
            out.push_str(&format!(
                "v {:?} {:?} {:?} {:?} {:?} {:?}\n",
                p[0], p[1], p[2], n[0], n[1], n[2]
            ));
        }
        out.push_str(&format!("indices {}\n", obj.mesh.indices.len()));
        for chunk in obj.mesh.indices.chunks(12) {
            out.push_str("i");
            for i in chunk {
                out.push_str(&format!(" {i}"));
            }
            out.push('\n');
        }
    }
    // Rig opsional di akhir file: tulang (nama, induk, head/tail
    // bind, rotasi pose) + binding skinning per objek. File lama
    // tanpa blok ini tetap terbaca (tanpa rig); file dengan rig
    // tidak bisa dibuka versi aplikasi sebelum v0.8.
    if let Some(rig) = &scene.rig {
        out.push_str(&format!("rig {} {}\n", rig.bones.len(), rig.bindings.len()));
        for bone in &rig.bones {
            let parent = bone.parent.map(|i| i as i64).unwrap_or(-1);
            out.push_str(&format!(
                "bone {} {} {} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?}\n",
                bone.name.len(),
                bone.name,
                parent,
                bone.head[0], bone.head[1], bone.head[2],
                bone.tail[0], bone.tail[1], bone.tail[2],
                bone.pose_rotation[0], bone.pose_rotation[1], bone.pose_rotation[2],
            ));
        }
        for binding in &rig.bindings {
            out.push_str(&format!(
                "binding {} {}\n",
                binding.object,
                binding.bind_positions.len()
            ));
            for (pos, weights) in binding.bind_positions.iter().zip(&binding.weights) {
                out.push_str(&format!(
                    "b {:?} {:?} {:?} {} {:?} {} {:?}\n",
                    pos[0], pos[1], pos[2],
                    weights[0].0, weights[0].1,
                    weights[1].0, weights[1].1,
                ));
            }
        }
    }
    // Animasi opsional di akhir file (v0.9+): hanya ditulis bila ada
    // keyframe; file lama tanpa blok ini tetap terbaca (tanpa
    // animasi), file beranimasi tidak bisa dibuka versi < v0.9.
    if let Some(animation) = &scene.animation {
        if animation.has_keyframes() {
            let track_count = animation.tracks.iter().filter(|t| !t.is_empty()).count();
            out.push_str(&format!(
                "animation {} {} {}\n",
                animation.duration_frames,
                u8::from(animation.looping),
                track_count
            ));
            for (bone, track) in animation.tracks.iter().enumerate() {
                if track.is_empty() {
                    continue;
                }
                out.push_str(&format!("track {bone} {}\n", track.len()));
                for key in track {
                    out.push_str(&format!(
                        "key {} {:?} {:?} {:?}\n",
                        key.frame, key.rotation[0], key.rotation[1], key.rotation[2]
                    ));
                }
            }
        }
    }
    out
}

// Batas wajar file proyek: jauh di atas kebutuhan sculpt HP (sphere awal
// ~1,6 ribu vertex), tapi menolak alokasi raksasa dari file rusak/jahat.
const MAX_OBJECTS: usize = 256;
const MAX_VERTICES_PER_OBJECT: usize = 1_000_000;
const MAX_INDICES_PER_OBJECT: usize = 3_000_000;
const MAX_NAME_BYTES: usize = 256;

pub fn load_project(text: &str) -> Result<Scene, String> {
    fn next_line<'a>(lines: &mut std::str::Lines<'a>, what: &str) -> Result<&'a str, String> {
        lines
            .next()
            .ok_or_else(|| format!("file berakhir sebelum {what}"))
    }
    let mut lines = text.lines();
    if next_line(&mut lines, "header")? != "taliat3d-project 1" {
        return Err("header tidak dikenal, bukan proyek Taliat3D v1".into());
    }
    let parse_usize = |line: &str, label: &str| -> Result<usize, String> {
        line.strip_prefix(label)
            .and_then(|rest| rest.trim().parse().ok())
            .ok_or_else(|| format!("baris {label} rusak: {line:?}"))
    };
    let parse_vec3 = |line: &str, label: &str| -> Result<Vec3, String> {
        let mut it = line
            .strip_prefix(label)
            .ok_or_else(|| format!("baris {label} rusak: {line:?}"))?
            .split_whitespace()
            .map(|t| t.parse::<f32>());
        match (it.next(), it.next(), it.next()) {
            (Some(Ok(x)), Some(Ok(y)), Some(Ok(z)))
                if x.is_finite() && y.is_finite() && z.is_finite() =>
            {
                Ok([x, y, z])
            }
            _ => Err(format!("baris {label} rusak: {line:?}")),
        }
    };

    let active = parse_usize(next_line(&mut lines, "active")?, "active")?;
    let mut objects = Vec::new();
    let mut rig_line: Option<String> = None;
    while let Some(line) = lines.next() {
        if line.trim().is_empty() {
            continue;
        }
        if line.starts_with("rig ") || line.starts_with("animation ") {
            rig_line = Some(line.to_string());
            break;
        }
        // "object <panjang byte> <nama>" — nama boleh mengandung spasi.
        let rest = line
            .strip_prefix("object ")
            .ok_or_else(|| format!("baris object rusak: {line:?}"))?;
        let (len, name) = rest
            .split_once(' ')
            .ok_or_else(|| format!("baris object rusak: {line:?}"))?;
        let len: usize = len.parse().map_err(|_| format!("panjang nama rusak: {line:?}"))?;
        if name.len() != len || len > MAX_NAME_BYTES {
            return Err(format!("panjang nama tidak cocok: {line:?}"));
        }
        if objects.len() >= MAX_OBJECTS {
            return Err(format!("objek melebihi batas {MAX_OBJECTS}"));
        }
        let position = parse_vec3(next_line(&mut lines, "position")?, "position")?;
        let rotation = parse_vec3(next_line(&mut lines, "rotation")?, "rotation")?;
        let scale = parse_vec3(next_line(&mut lines, "scale")?, "scale")?;
        // Baris color opsional: file lama (v0.1) langsung "vertices ...".
        // Tanpa color, pakai preset bergiliran seperti tampilan v0.1.
        let after_scale = next_line(&mut lines, "color/vertices")?;
        let (color, vertices_line) = if after_scale.starts_with("color") {
            let c = parse_vec3(after_scale, "color")?;
            (
                [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0)],
                next_line(&mut lines, "vertices")?,
            )
        } else {
            (
                COLOR_PRESETS[objects.len() % COLOR_PRESETS.len()].1,
                after_scale,
            )
        };

        // Baris mask opsional di antara color dan vertices.
        let (mut mask, vertices_line) = if vertices_line.starts_with("mask") {
            let mask_count = parse_usize(vertices_line, "mask")?;
            if mask_count > MAX_VERTICES_PER_OBJECT {
                return Err(format!("mask melebihi batas {MAX_VERTICES_PER_OBJECT}"));
            }
            let mut mask = Vec::with_capacity(mask_count);
            while mask.len() < mask_count {
                let line = next_line(&mut lines, "mask")?;
                let rest = line
                    .strip_prefix("m")
                    .ok_or_else(|| format!("baris mask rusak: {line:?}"))?;
                for token in rest.split_whitespace() {
                    if mask.len() >= mask_count {
                        return Err("mask tidak konsisten dengan vertices".into());
                    }
                    let value: f32 = token
                        .parse()
                        .map_err(|_| format!("baris mask rusak: {line:?}"))?;
                    if !value.is_finite() {
                        return Err(format!("baris mask rusak: {line:?}"));
                    }
                    mask.push(value.clamp(0.0, 1.0));
                }
            }
            (mask, next_line(&mut lines, "vertices")?)
        } else {
            (Vec::new(), vertices_line)
        };

        // Baris colors opsional sesudah mask, sebelum vertices.
        let (colors, vertices_line) = if vertices_line.starts_with("colors") {
            let color_count = parse_usize(vertices_line, "colors")?;
            if color_count > MAX_VERTICES_PER_OBJECT {
                return Err(format!("colors melebihi batas {MAX_VERTICES_PER_OBJECT}"));
            }
            let mut colors: Vec<Vec3> = Vec::with_capacity(color_count);
            while colors.len() < color_count {
                let line = next_line(&mut lines, "colors")?;
                let rest = line
                    .strip_prefix("c")
                    .ok_or_else(|| format!("baris colors rusak: {line:?}"))?;
                let nums: Vec<f32> = rest
                    .split_whitespace()
                    .map(|t| t.parse::<f32>())
                    .collect::<Result<_, _>>()
                    .map_err(|_| format!("baris colors rusak: {line:?}"))?;
                if nums.is_empty() || nums.len() % 3 != 0 || nums.iter().any(|n| !n.is_finite()) {
                    return Err(format!("baris colors rusak: {line:?}"));
                }
                for rgb in nums.chunks_exact(3) {
                    if colors.len() >= color_count {
                        return Err("colors tidak konsisten dengan vertices".into());
                    }
                    colors.push([
                        rgb[0].clamp(0.0, 1.0),
                        rgb[1].clamp(0.0, 1.0),
                        rgb[2].clamp(0.0, 1.0),
                    ]);
                }
            }
            (colors, next_line(&mut lines, "vertices")?)
        } else {
            (Vec::new(), vertices_line)
        };

        // Baris uvs opsional sesudah colors, sebelum vertices (v1.5).
        let (uvs, vertices_line) = if vertices_line.starts_with("uvs") {
            let uv_count = parse_usize(vertices_line, "uvs")?;
            if uv_count > MAX_VERTICES_PER_OBJECT {
                return Err(format!("uvs melebihi batas {MAX_VERTICES_PER_OBJECT}"));
            }
            let mut uvs: Vec<[f32; 2]> = Vec::with_capacity(uv_count);
            while uvs.len() < uv_count {
                let line = next_line(&mut lines, "uvs")?;
                let rest = line
                    .strip_prefix("t")
                    .ok_or_else(|| format!("baris uvs rusak: {line:?}"))?;
                let nums: Vec<f32> = rest
                    .split_whitespace()
                    .map(|t| t.parse::<f32>())
                    .collect::<Result<_, _>>()
                    .map_err(|_| format!("baris uvs rusak: {line:?}"))?;
                if nums.is_empty() || nums.len() % 2 != 0 || nums.iter().any(|n| !n.is_finite()) {
                    return Err(format!("baris uvs rusak: {line:?}"));
                }
                for pair in nums.chunks_exact(2) {
                    if uvs.len() >= uv_count {
                        return Err("uvs tidak konsisten dengan vertices".into());
                    }
                    uvs.push([pair[0], pair[1]]);
                }
            }
            (uvs, next_line(&mut lines, "vertices")?)
        } else {
            (Vec::new(), vertices_line)
        };

        // Blok texture opsional sesudah uvs (v1.5):
        // "texture <panjang nama> <nama> <panjang bytes>" lalu baris
        // "x<base64>" sampai bytes terkumpul.
        let (texture, vertices_line) = if vertices_line.starts_with("texture ") {
            let rest = &vertices_line["texture ".len()..];
            let (name_len, rest) = rest
                .split_once(' ')
                .ok_or_else(|| format!("baris texture rusak: {vertices_line:?}"))?;
            let name_len: usize = name_len
                .parse()
                .map_err(|_| format!("baris texture rusak: {vertices_line:?}"))?;
            if name_len == 0 || name_len > MAX_NAME_BYTES || rest.len() <= name_len {
                return Err(format!("baris texture rusak: {vertices_line:?}"));
            }
            let (name, byte_len) = rest.split_at(name_len);
            let byte_len: usize = byte_len
                .trim()
                .parse()
                .map_err(|_| format!("baris texture rusak: {vertices_line:?}"))?;
            if byte_len == 0 || byte_len > 16 * 1024 * 1024 {
                return Err("tekstur melebihi batas 16 MB".into());
            }
            let mut encoded = String::new();
            let wanted = byte_len.div_ceil(3) * 4;
            while encoded.len() < wanted {
                let line = next_line(&mut lines, "texture")?;
                let chunk = line
                    .strip_prefix('x')
                    .ok_or_else(|| format!("baris texture rusak: {line:?}"))?;
                encoded.push_str(chunk.trim());
                if encoded.len() > wanted {
                    return Err("tekstur tidak konsisten".into());
                }
            }
            let bytes = base64_decode(&encoded)
                .filter(|b| b.len() == byte_len)
                .ok_or("base64 tekstur rusak")?;
            (
                Some(Texture::new(name.to_string(), bytes)),
                next_line(&mut lines, "vertices")?,
            )
        } else {
            (None, vertices_line)
        };

        let vertex_count = parse_usize(vertices_line, "vertices")?;
        if !uvs.is_empty() && uvs.len() != vertex_count {
            return Err("uvs tidak konsisten dengan vertices".into());
        }
        if !colors.is_empty() && colors.len() != vertex_count {
            return Err("colors tidak konsisten dengan vertices".into());
        }
        if !mask.is_empty() && mask.len() != vertex_count {
            return Err("mask tidak konsisten dengan vertices".into());
        }
        if mask.iter().all(|&m| m == 0.0) {
            mask.clear();
        }
        if vertex_count > MAX_VERTICES_PER_OBJECT {
            return Err(format!("vertex melebihi batas {MAX_VERTICES_PER_OBJECT}"));
        }
        let mut vertices = Vec::with_capacity(vertex_count);
        for _ in 0..vertex_count {
            let line = next_line(&mut lines, "vertex")?;
            let nums: Result<Vec<f32>, _> = line
                .strip_prefix("v ")
                .ok_or_else(|| format!("baris vertex rusak: {line:?}"))?
                .split_whitespace()
                .map(|t| t.parse::<f32>())
                .collect();
            let nums = nums.map_err(|_| format!("baris vertex rusak: {line:?}"))?;
            if nums.len() != 6 || nums.iter().any(|n| !n.is_finite()) {
                return Err(format!("baris vertex rusak: {line:?}"));
            }
            vertices.push(Vertex {
                position: [nums[0], nums[1], nums[2]],
                normal: [nums[3], nums[4], nums[5]],
            });
        }

        let index_count = parse_usize(next_line(&mut lines, "indices")?, "indices")?;
        if index_count > MAX_INDICES_PER_OBJECT {
            return Err(format!("index melebihi batas {MAX_INDICES_PER_OBJECT}"));
        }
        let mut indices = Vec::with_capacity(index_count);
        while indices.len() < index_count {
            let line = next_line(&mut lines, "index")?;
            let rest = line
                .strip_prefix("i")
                .ok_or_else(|| format!("baris index rusak: {line:?}"))?;
            for token in rest.split_whitespace() {
                if indices.len() >= index_count {
                    return Err("indices tidak konsisten dengan vertices".into());
                }
                indices.push(
                    token
                        .parse::<u32>()
                        .map_err(|_| format!("baris index rusak: {line:?}"))?,
                );
            }
        }
        if indices.len() != index_count
            || indices.iter().any(|&i| i as usize >= vertices.len())
        {
            return Err("indices tidak konsisten dengan vertices".into());
        }

        objects.push(Object {
            name: name.to_string(),
            mesh: Mesh {
                vertices,
                indices,
                mask,
                colors,
                uvs,
            },
            texture,
            position,
            rotation,
            scale,
            color,
        });
    }

    // Blok rig opsional sesudah semua objek (v0.8+), lalu blok
    // animasi opsional (v0.9+). Animasi tanpa rig tidak bermakna,
    // tapi tetap dibaca supaya file tidak ditolak.
    let mut animation_line: Option<String> = None;
    let rig = match rig_line {
        None => None,
        Some(line) if line.starts_with("animation ") => {
            animation_line = Some(line);
            None
        }
        Some(line) => {
            let mut it = line.split_whitespace();
            let (bone_count, binding_count) = match (it.next(), it.next(), it.next()) {
                (Some("rig"), Some(b), Some(n)) => (
                    b.parse::<usize>().map_err(|_| format!("baris rig rusak: {line:?}"))?,
                    n.parse::<usize>().map_err(|_| format!("baris rig rusak: {line:?}"))?,
                ),
                _ => return Err(format!("baris rig rusak: {line:?}")),
            };
            if bone_count == 0 || bone_count > 128 || binding_count > objects.len() {
                return Err("rig melebihi batas wajar".into());
            }
            let parse_floats = |tokens: &[&str], what: &str| -> Result<Vec<f32>, String> {
                let values: Vec<f32> = tokens
                    .iter()
                    .map(|t| t.parse::<f32>())
                    .collect::<Result<_, _>>()
                    .map_err(|_| format!("baris {what} rusak"))?;
                if values.iter().any(|v| !v.is_finite()) {
                    return Err(format!("baris {what} rusak"));
                }
                Ok(values)
            };
            let mut bones: Vec<Bone> = Vec::with_capacity(bone_count);
            for _ in 0..bone_count {
                let line = next_line(&mut lines, "bone")?;
                // "bone <panjang nama> <nama> <induk|-1> <9 float>"
                let rest = line
                    .strip_prefix("bone ")
                    .ok_or_else(|| format!("baris bone rusak: {line:?}"))?;
                let (len, rest) = rest
                    .split_once(' ')
                    .ok_or_else(|| format!("baris bone rusak: {line:?}"))?;
                let len: usize =
                    len.parse().map_err(|_| format!("baris bone rusak: {line:?}"))?;
                if len > MAX_NAME_BYTES || rest.len() <= len {
                    return Err(format!("baris bone rusak: {line:?}"));
                }
                let (name, tail) = rest.split_at(len);
                let tokens: Vec<&str> = tail.split_whitespace().collect();
                if tokens.len() != 10 {
                    return Err(format!("baris bone rusak: {line:?}"));
                }
                let parent_raw: i64 = tokens[0]
                    .parse()
                    .map_err(|_| format!("baris bone rusak: {line:?}"))?;
                // Induk harus tulang yang sudah dibaca (urutan template).
                let parent = if parent_raw < 0 {
                    None
                } else if (parent_raw as usize) < bones.len() {
                    Some(parent_raw as usize)
                } else {
                    return Err(format!("induk bone tidak valid: {line:?}"));
                };
                let f = parse_floats(&tokens[1..], "bone")?;
                bones.push(Bone {
                    name: name.to_string(),
                    parent,
                    head: [f[0], f[1], f[2]],
                    tail: [f[3], f[4], f[5]],
                    pose_rotation: [f[6], f[7], f[8]],
                });
            }
            let mut bindings: Vec<SkinBinding> = Vec::with_capacity(binding_count);
            for _ in 0..binding_count {
                let line = next_line(&mut lines, "binding")?;
                let mut it = line.split_whitespace();
                let (object, count) = match (it.next(), it.next(), it.next()) {
                    (Some("binding"), Some(o), Some(c)) => (
                        o.parse::<usize>()
                            .map_err(|_| format!("baris binding rusak: {line:?}"))?,
                        c.parse::<usize>()
                            .map_err(|_| format!("baris binding rusak: {line:?}"))?,
                    ),
                    _ => return Err(format!("baris binding rusak: {line:?}")),
                };
                if object >= objects.len()
                    || count != objects[object].mesh.vertices.len()
                    || bindings.iter().any(|b: &SkinBinding| b.object == object)
                {
                    return Err("binding rig tidak konsisten dengan objek".into());
                }
                let mut bind_positions = Vec::with_capacity(count);
                let mut weights = Vec::with_capacity(count);
                for _ in 0..count {
                    let line = next_line(&mut lines, "binding vertex")?;
                    let tokens: Vec<&str> = line.split_whitespace().collect();
                    if tokens.len() != 8 || tokens[0] != "b" {
                        return Err(format!("baris binding rusak: {line:?}"));
                    }
                    let pos = parse_floats(&tokens[1..4], "binding")?;
                    let bone0: usize = tokens[4]
                        .parse()
                        .map_err(|_| format!("baris binding rusak: {line:?}"))?;
                    let bone1: usize = tokens[6]
                        .parse()
                        .map_err(|_| format!("baris binding rusak: {line:?}"))?;
                    let w = parse_floats(&[tokens[5], tokens[7]], "binding")?;
                    if bone0 >= bone_count
                        || bone1 >= bone_count
                        || w.iter().any(|v| !(0.0..=1.0).contains(v))
                        || (w[0] + w[1] - 1.0).abs() > 0.01
                    {
                        return Err(format!("bobot binding tidak valid: {line:?}"));
                    }
                    bind_positions.push([pos[0], pos[1], pos[2]]);
                    weights.push([(bone0, w[0]), (bone1, w[1])]);
                }
                bindings.push(SkinBinding { object, bind_positions, weights });
            }
            Some(Skeleton { bones, bindings })
        }
    };
    if animation_line.is_none() {
        if let Some(line) = lines.next() {
            if !line.trim().is_empty() {
                if line.starts_with("animation ") {
                    animation_line = Some(line.to_string());
                } else {
                    return Err(format!("baris tidak dikenal di akhir file: {line:?}"));
                }
            }
        }
    }
    let animation = match animation_line {
        None => None,
        Some(line) => {
            let mut it = line.split_whitespace();
            let (duration, looping, track_count) = match (it.next(), it.next(), it.next(), it.next()) {
                (Some("animation"), Some(d), Some(l), Some(n)) => (
                    d.parse::<u32>().map_err(|_| format!("baris animation rusak: {line:?}"))?,
                    match l {
                        "0" => false,
                        "1" => true,
                        _ => return Err(format!("baris animation rusak: {line:?}")),
                    },
                    n.parse::<usize>().map_err(|_| format!("baris animation rusak: {line:?}"))?,
                ),
                _ => return Err(format!("baris animation rusak: {line:?}")),
            };
            if duration == 0 || duration > 3600 || track_count > 128 {
                return Err("animasi melebihi batas wajar".into());
            }
            let bone_count = rig.as_ref().map(|r| r.bones.len()).unwrap_or(128);
            let mut animation = Animation::new(duration, bone_count);
            animation.looping = looping;
            for _ in 0..track_count {
                let line = next_line(&mut lines, "track")?;
                let mut it = line.split_whitespace();
                let (bone, key_count) = match (it.next(), it.next(), it.next()) {
                    (Some("track"), Some(b), Some(n)) => (
                        b.parse::<usize>().map_err(|_| format!("baris track rusak: {line:?}"))?,
                        n.parse::<usize>().map_err(|_| format!("baris track rusak: {line:?}"))?,
                    ),
                    _ => return Err(format!("baris track rusak: {line:?}")),
                };
                if bone >= bone_count || key_count == 0 || key_count > 1000
                    || !animation.tracks[bone].is_empty()
                {
                    return Err("track animasi tidak konsisten".into());
                }
                let mut prev_frame: Option<u32> = None;
                for _ in 0..key_count {
                    let line = next_line(&mut lines, "key")?;
                    let tokens: Vec<&str> = line.split_whitespace().collect();
                    if tokens.len() != 5 || tokens[0] != "key" {
                        return Err(format!("baris key rusak: {line:?}"));
                    }
                    let frame: u32 = tokens[1]
                        .parse()
                        .map_err(|_| format!("baris key rusak: {line:?}"))?;
                    let rotation: Vec<f32> = tokens[2..]
                        .iter()
                        .map(|t| t.parse::<f32>())
                        .collect::<Result<_, _>>()
                        .map_err(|_| format!("baris key rusak: {line:?}"))?;
                    if frame > duration
                        || prev_frame.is_some_and(|prev| frame <= prev)
                        || rotation.iter().any(|v| !v.is_finite())
                    {
                        return Err(format!("keyframe tidak valid: {line:?}"));
                    }
                    prev_frame = Some(frame);
                    animation.tracks[bone].push(Keyframe {
                        frame,
                        rotation: [rotation[0], rotation[1], rotation[2]],
                    });
                }
            }
            Some(animation)
        }
    };
    if objects.is_empty() {
        return Err("proyek tanpa objek".into());
    }
    if active >= objects.len() {
        return Err("indeks active di luar jangkauan".into());
    }
    Ok(Scene { objects, active, rig, animation })
}

/// Impor Wavefront OBJ: `v`/`vt` + `f` segitiga/poligon (fan),
/// indeks `a`, `a/b`, `a/b/c`, `a//c`, dan indeks negatif relatif.
/// Vertex dipecah per pasangan (v, vt) unik supaya seam UV benar.
/// Tiap grup `o`/`g` yang punya face jadi objek sendiri (model hasil
/// ekstrak seperti AssetStudio: satu grup per bagian badan, masing-
/// masing bisa dipasangi teksturnya sendiri). Material diabaikan
/// kecuali komentar `# taliat3d-color` dari ekspor kita sendiri.
/// Normal dihitung ulang. Batas & validasi NaN/inf sama seperti
/// load_project.
pub fn import_obj_objects(text: &str) -> Result<Vec<Object>, String> {
    // Satu sudut face: (indeks posisi, indeks UV opsional).
    type Corner = (u32, Option<u32>);
    struct Group {
        name: Option<String>,
        faces: Vec<[Corner; 3]>,
    }
    let mut positions: Vec<Vec3> = Vec::new();
    let mut vertex_colors: Vec<Option<Vec3>> = Vec::new();
    let mut texcoords: Vec<[f32; 2]> = Vec::new();
    let mut groups: Vec<Group> = vec![Group {
        name: None,
        faces: Vec::new(),
    }];
    let mut color: Option<Vec3> = None;
    let mut total_indices = 0usize;
    let resolve = |raw: i64, len: usize, line: &str| -> Result<u32, String> {
        let idx = if raw > 0 {
            raw - 1
        } else if raw < 0 {
            len as i64 + raw
        } else {
            return Err(format!("indeks f nol: {line:?}"));
        };
        if idx < 0 || idx as usize >= len {
            return Err(format!("indeks f di luar jangkauan: {line:?}"));
        }
        Ok(idx as u32)
    };
    for line in text.lines() {
        let line = line.trim();
        let mut parts = line.split_whitespace();
        match parts.next() {
            Some("v") => {
                if positions.len() >= MAX_VERTICES_PER_OBJECT {
                    return Err(format!("vertex melebihi batas {MAX_VERTICES_PER_OBJECT}"));
                }
                let nums: Vec<f32> = parts
                    .take(6)
                    .map(|t| t.parse::<f32>())
                    .collect::<Result<_, _>>()
                    .map_err(|_| format!("baris v rusak: {line:?}"))?;
                if (nums.len() != 3 && nums.len() != 6)
                    || nums.iter().any(|n| !n.is_finite())
                {
                    return Err(format!("baris v rusak: {line:?}"));
                }
                positions.push([nums[0], nums[1], nums[2]]);
                // Vertex color opsional: v x y z r g b (ekspor kita sendiri).
                vertex_colors.push(if nums.len() == 6 {
                    Some([
                        nums[3].clamp(0.0, 1.0),
                        nums[4].clamp(0.0, 1.0),
                        nums[5].clamp(0.0, 1.0),
                    ])
                } else {
                    None
                });
            }
            Some("vt") => {
                if texcoords.len() >= MAX_VERTICES_PER_OBJECT {
                    return Err(format!("uv melebihi batas {MAX_VERTICES_PER_OBJECT}"));
                }
                let nums: Vec<f32> = parts
                    .take(2)
                    .map(|t| t.parse::<f32>())
                    .collect::<Result<_, _>>()
                    .map_err(|_| format!("baris vt rusak: {line:?}"))?;
                if nums.len() != 2 || nums.iter().any(|n| !n.is_finite()) {
                    return Err(format!("baris vt rusak: {line:?}"));
                }
                texcoords.push([nums[0], nums[1]]);
            }
            Some("f") => {
                let mut face: Vec<Corner> = Vec::new();
                for token in parts {
                    let mut seg = token.split('/');
                    let head = seg.next().unwrap_or("");
                    let raw: i64 = head
                        .parse()
                        .map_err(|_| format!("baris f rusak: {line:?}"))?;
                    let v = resolve(raw, positions.len(), line)?;
                    let vt = match seg.next() {
                        Some(t) if !t.is_empty() => {
                            let raw: i64 = t
                                .parse()
                                .map_err(|_| format!("baris f rusak: {line:?}"))?;
                            Some(resolve(raw, texcoords.len(), line)?)
                        }
                        _ => None,
                    };
                    face.push((v, vt));
                }
                if face.len() < 3 {
                    return Err(format!("face kurang dari 3 vertex: {line:?}"));
                }
                total_indices += (face.len() - 2) * 3;
                if total_indices > MAX_INDICES_PER_OBJECT {
                    return Err(format!("index melebihi batas {MAX_INDICES_PER_OBJECT}"));
                }
                let group = groups.last_mut().unwrap();
                for i in 1..face.len() - 1 {
                    group.faces.push([face[0], face[i], face[i + 1]]);
                }
            }
            Some(kind @ ("o" | "g")) => {
                let candidate = line[kind.len()..].trim();
                let name = if !candidate.is_empty() && candidate.len() <= MAX_NAME_BYTES {
                    Some(candidate.to_string())
                } else {
                    None
                };
                // Grup baru hanya bila grup sekarang sudah punya face
                // atau sudah bernama; selain itu ini nama grup awal.
                let current = groups.last_mut().unwrap();
                if current.faces.is_empty() && current.name.is_none() {
                    current.name = name;
                } else if !(current.faces.is_empty() && current.name == name) {
                    groups.push(Group { name, faces: Vec::new() });
                }
            }
            Some("usemtl") => {
                // Nama material jadi nama grup bila grup belum bernama
                // (membantu pencocokan tekstur per bagian).
                let candidate = line["usemtl".len()..].trim();
                let current = groups.last_mut().unwrap();
                if current.name.is_none()
                    && !candidate.is_empty()
                    && candidate.len() <= MAX_NAME_BYTES
                {
                    current.name = Some(candidate.to_string());
                }
            }
            Some("#") if color.is_none() => {
                if let Some(rest) = line.strip_prefix("# taliat3d-color") {
                    let nums: Vec<f32> = rest
                        .split_whitespace()
                        .take(3)
                        .filter_map(|t| t.parse::<f32>().ok())
                        .collect();
                    if nums.len() == 3 && nums.iter().all(|n| n.is_finite()) {
                        color = Some([
                            nums[0].clamp(0.0, 1.0),
                            nums[1].clamp(0.0, 1.0),
                            nums[2].clamp(0.0, 1.0),
                        ]);
                    }
                }
            }
            _ => {} // vn/mtllib/s/komentar lain: abaikan
        }
    }
    if positions.is_empty() || groups.iter().all(|g| g.faces.is_empty()) {
        return Err("OBJ tanpa vertex/face yang bisa diimpor".into());
    }
    let any_colors = vertex_colors.iter().any(|c| c.is_some());
    let mut objects = Vec::new();
    for group in groups.into_iter().filter(|g| !g.faces.is_empty()) {
        // Pecah vertex per pasangan (v, vt) unik, urutan kemunculan.
        use std::collections::HashMap;
        let mut remap: HashMap<Corner, u32> = HashMap::new();
        let mut vertices: Vec<Vertex> = Vec::new();
        let mut colors: Vec<Vec3> = Vec::new();
        let mut uvs: Vec<[f32; 2]> = Vec::new();
        let group_has_uv = group
            .faces
            .iter()
            .flat_map(|f| f.iter())
            .any(|(_, vt)| vt.is_some());
        let mut indices: Vec<u32> = Vec::with_capacity(group.faces.len() * 3);
        for face in &group.faces {
            for &(v, vt) in face {
                let id = *remap.entry((v, vt)).or_insert_with(|| {
                    vertices.push(Vertex {
                        position: positions[v as usize],
                        normal: [0.0; 3],
                    });
                    if any_colors {
                        colors.push(vertex_colors[v as usize].unwrap_or([1.0; 3]));
                    }
                    if group_has_uv {
                        uvs.push(vt.map(|t| texcoords[t as usize]).unwrap_or([0.0; 2]));
                    }
                    vertices.len() as u32 - 1
                });
                indices.push(id);
            }
        }
        let mut mesh = Mesh {
            vertices,
            indices,
            mask: Vec::new(),
            colors,
            uvs,
        };
        mesh.recompute_normals();
        let mut obj = Object::new(group.name.unwrap_or_else(|| "Impor".into()), mesh);
        if let Some(c) = color {
            obj.color = c;
        }
        objects.push(obj);
    }
    Ok(objects)
}

/// Impor OBJ sebagai SATU objek: semua grup digabung (perilaku lama).
/// Untuk model multi-bagian bertekstur pakai `import_obj_objects`.
pub fn import_obj(text: &str) -> Result<Object, String> {
    let mut objects = import_obj_objects(text)?;
    if objects.len() == 1 {
        return Ok(objects.pop().unwrap());
    }
    let any_colors = objects.iter().any(|o| o.mesh.has_colors());
    let any_uvs = objects.iter().any(|o| o.mesh.has_uvs());
    let mut mesh = Mesh::new();
    for obj in &objects {
        let base = mesh.vertices.len() as u32;
        for (i, v) in obj.mesh.vertices.iter().enumerate() {
            mesh.vertices.push(*v);
            if any_colors {
                mesh.colors.push(obj.mesh.color_at(i, [1.0; 3]));
            }
            if any_uvs {
                mesh.uvs.push(obj.mesh.uv_at(i));
            }
        }
        mesh.indices.extend(obj.mesh.indices.iter().map(|&i| i + base));
    }
    let mut merged = Object::new(objects[0].name.clone(), mesh);
    merged.color = objects[0].color;
    Ok(merged)
}

/// Riwayat undo/redo: snapshot scene sebelum perubahan, cap 30 per arah.
#[derive(Debug, Default)]
pub struct History {
    snapshots: Vec<Scene>,
    redo_stack: Vec<Scene>,
}

impl History {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, scene: &Scene) {
        if self.snapshots.len() >= 30 {
            self.snapshots.remove(0); // buang tertua
        }
        self.snapshots.push(scene.clone());
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.snapshots.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Kembalikan scene ke snapshot terakhir. False bila kosong.
    pub fn undo(&mut self, scene: &mut Scene) -> bool {
        match self.snapshots.pop() {
            Some(snapshot) => {
                if self.redo_stack.len() >= 30 {
                    self.redo_stack.remove(0);
                }
                self.redo_stack.push(scene.clone());
                *scene = snapshot;
                true
            }
            None => false,
        }
    }

    /// Ulangi perubahan yang baru di-undo. False bila kosong.
    pub fn redo(&mut self, scene: &mut Scene) -> bool {
        match self.redo_stack.pop() {
            Some(snapshot) => {
                if self.snapshots.len() >= 30 {
                    self.snapshots.remove(0);
                }
                self.snapshots.push(scene.clone());
                *scene = snapshot;
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_approx(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-5, "{a} != {b}");
    }

    #[test]
    fn cube_counts() {
        let m = cube(2.0);
        assert_eq!(m.vertices.len(), 24);
        assert_eq!(m.indices.len(), 36);
        assert_eq!(m.triangle_count(), 12);
    }

    #[test]
    fn cube_vertices_on_surface_and_normals_unit() {
        let m = cube(2.0);
        for v in &m.vertices {
            // Setiap vertex di permukaan: satu komponen = +/-1 (h), sisanya +/-1 juga.
            for c in v.position {
                assert_approx(c.abs(), 1.0);
            }
            assert_approx(length(v.normal), 1.0);
            // Normal menunjuk keluar: searah tanda posisi pada sumbunya.
            let dot = v.position[0] * v.normal[0]
                + v.position[1] * v.normal[1]
                + v.position[2] * v.normal[2];
            assert!(dot > 0.0, "normal harus menunjuk keluar");
        }
    }

    #[test]
    fn cube_indices_in_range() {
        let m = cube(1.0);
        assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
    }

    #[test]
    fn sphere_counts() {
        let m = uv_sphere(1.0, 16, 12);
        assert_eq!(m.vertices.len(), (12 + 1) * (16 + 1));
        assert_eq!(m.indices.len(), 12 * 16 * 6);
        assert_eq!(m.triangle_count(), 12 * 16 * 2);
    }

    #[test]
    fn sphere_vertices_on_radius_and_normals_unit() {
        let radius = 2.5;
        let m = uv_sphere(radius, 24, 18);
        for v in &m.vertices {
            assert_approx(length(v.position), radius);
            assert_approx(length(v.normal), 1.0);
            // Normal sejajar posisi (menunjuk keluar dari pusat).
            let p = normalize(v.position);
            for i in 0..3 {
                assert_approx(v.normal[i], p[i]);
            }
        }
        assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
    }

    #[test]
    fn recompute_normals_keeps_unit_length() {
        let mut m = uv_sphere(1.0, 16, 12);
        for v in &mut m.vertices {
            v.normal = [0.0; 3];
        }
        m.recompute_normals();
        // Vertex jahitan/kutub duplikat boleh beda arah, tapi tetap satuan
        // (kecuali yang degenerat di kutub, yang tidak boleh NaN).
        for v in &m.vertices {
            let l = length(v.normal);
            assert!(l.is_finite());
            assert!(l == 0.0 || (l - 1.0).abs() < 1e-4, "panjang normal {l}");
        }
    }

    #[test]
    fn triangle_winding_faces_outward() {
        for m in [cube(2.0), uv_sphere(1.0, 16, 12)] {
            for tri in m.indices.chunks_exact(3) {
                let p: Vec<Vec3> = tri
                    .iter()
                    .map(|&i| m.vertices[i as usize].position)
                    .collect();
                let face_normal = cross(sub(p[1], p[0]), sub(p[2], p[0]));
                if length(face_normal) < 1e-6 {
                    continue; // segitiga degenerat di kutub sphere (vertex kutub duplikat)
                }
                // Bandingkan dengan rata-rata normal vertex (bukan centroid:
                // segitiga kutub sphere hampir degenerat terhadap centroid).
                let avg_normal = tri.iter().fold([0.0; 3], |acc, &i| {
                    add(acc, m.vertices[i as usize].normal)
                });
                let dot = face_normal[0] * avg_normal[0]
                    + face_normal[1] * avg_normal[1]
                    + face_normal[2] * avg_normal[2];
                assert!(
                    dot > 0.0,
                    "winding segitiga harus menghadap keluar: tri={tri:?} dot={dot}"
                );
            }
        }
    }

    #[test]
    fn normalize_zero_is_zero_not_nan() {
        assert_eq!(normalize([0.0; 3]), [0.0; 3]);
    }

    fn nearest_vertex(mesh: &Mesh, target: Vec3) -> usize {
        mesh.vertices
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                length(sub(a.position, target))
                    .partial_cmp(&length(sub(b.position, target)))
                    .unwrap()
            })
            .unwrap()
            .0
    }

    #[test]
    fn raycast_sphere_hit_and_miss() {
        let m = uv_sphere(1.0, 48, 32);
        let (t, hit) = raycast(&m, [0.0, 0.0, 5.0], [0.0, 0.0, -1.0]).expect("harus kena");
        assert!((t - 4.0).abs() < 0.05, "t={t}");
        assert!((hit[2] - 1.0).abs() < 0.05, "hit={hit:?}");
        assert!(raycast(&m, [5.0, 0.0, 5.0], [0.0, 0.0, -1.0]).is_none());
        // Dua sisi: dari dalam sphere tetap kena dinding jauh.
        let (t, _) = raycast(&m, [0.0, 0.0, 0.0], [0.0, 0.0, -1.0]).expect("harus kena");
        assert!((t - 1.0).abs() < 0.05, "t={t}");
    }

    #[test]
    fn sculpt_draw_enlarges() {
        let mut m = uv_sphere(1.0, 48, 32);
        let top = nearest_vertex(&m, [0.0, 0.0, 1.0]);
        sculpt(&mut m, [0.0, 0.0, 1.0], 0.5, 0.2, Brush::Draw, [0.0; 3]);
        assert!(length(m.vertices[top].position) > 1.15);
        // Sisi jauh tidak berubah.
        let bottom = nearest_vertex(&m, [0.0, 0.0, -1.0]);
        assert!((length(m.vertices[bottom].position) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn sculpt_smooth_flattens_spike() {
        let mut m = uv_sphere(1.0, 48, 32);
        let spike = nearest_vertex(&m, [1.0, 0.0, 0.0]);
        m.vertices[spike].position = [2.0, 0.0, 0.0];
        sculpt(&mut m, [2.0, 0.0, 0.0], 0.6, 1.0, Brush::Smooth, [0.0; 3]);
        assert!(m.vertices[spike].position[0] < 1.2, "{:?}", m.vertices[spike].position);
    }

    #[test]
    fn sculpt_grab_moves() {
        let mut m = uv_sphere(1.0, 48, 32);
        let top = nearest_vertex(&m, [0.0, 0.0, 1.0]);
        sculpt(&mut m, [0.0, 0.0, 1.0], 0.5, 0.0, Brush::Grab, [0.3, 0.0, 0.0]);
        assert!(m.vertices[top].position[0] > 0.25, "{:?}", m.vertices[top].position);
    }

    #[test]
    fn scene_add_cycle_delete() {
        let mut scene = Scene::new();
        assert_eq!(scene.objects[0].name, "Sphere");
        scene.add_sphere();
        assert_eq!(scene.objects[1].name, "Sphere2");
        assert_eq!(scene.active, 1);
        scene.add_cube();
        scene.add_cube();
        assert_eq!(scene.objects[2].name, "Cube");
        assert_eq!(scene.objects[3].name, "Cube2");
        scene.cycle_active();
        assert_eq!(scene.active, 0); // wrap
        scene.delete_active();
        assert_eq!(scene.objects.len(), 3);
    }

    #[test]
    fn delete_active_keeps_last_object() {
        let mut scene = Scene::new();
        scene.delete_active();
        assert_eq!(scene.objects.len(), 1);
        scene.add_cube();
        scene.delete_active();
        assert_eq!(scene.objects.len(), 1);
        assert_eq!(scene.active, 0);
        scene.delete_active();
        assert_eq!(scene.objects.len(), 1);
    }

    #[test]
    fn undo_restores_and_caps() {
        let mut scene = Scene::new();
        let mut history = History::new();
        assert!(!history.undo(&mut scene));
        history.push(&scene);
        scene.add_cube();
        assert_eq!(scene.objects.len(), 2);
        assert!(history.undo(&mut scene));
        assert_eq!(scene.objects.len(), 1);
        assert!(!history.undo(&mut scene));
        for _ in 0..35 {
            history.push(&scene);
        }
        for _ in 0..30 {
            assert!(history.undo(&mut scene));
        }
        assert!(!history.undo(&mut scene));
    }

    #[test]
    fn transform_and_inverse_ray_roundtrip() {
        let mut scene = Scene::new();
        let obj = scene.active_mut();
        obj.position = [1.0, 2.0, 3.0];
        obj.rotation = [0.3, -0.5, 0.8];
        obj.scale = [2.0, 1.0, 0.5];
        let obj = &scene.objects[0];
        // Ray dunia yang menembak pusat objek dari lokal [0,0,5].
        let origin = transform_point(obj, [0.0, 0.0, 5.0]);
        let dir = normalize(sub(transform_point(obj, [0.0, 0.0, 0.0]), origin));
        let (local_origin, local_dir) = inverse_transform_ray(obj, origin, dir);
        for i in 0..3 {
            assert!((local_origin[i] - [0.0, 0.0, 5.0][i]).abs() < 1e-4, "{local_origin:?}");
            assert!((local_dir[i] - [0.0, 0.0, -1.0][i]).abs() < 1e-4, "{local_dir:?}");
        }
        assert_approx(length(local_dir), 1.0);
    }

    #[test]
    fn export_obj_counts_and_offsets() {
        let mut scene = Scene::new();
        scene.add_cube();
        let obj = export_obj(&scene);
        let count = |prefix: &str| obj.lines().filter(|l| l.starts_with(prefix)).count();
        let total_vertices: usize = scene.objects.iter().map(|o| o.mesh.vertices.len()).sum();
        let total_faces: usize = scene.objects.iter().map(|o| o.mesh.triangle_count()).sum();
        assert_eq!(count("o "), 2);
        assert_eq!(count("v "), total_vertices);
        assert_eq!(count("vn "), total_vertices);
        assert_eq!(count("f "), total_faces);
        // Indeks face terbesar = total vertex (offset objek kedua benar).
        let max_index = obj
            .lines()
            .filter(|l| l.starts_with("f "))
            .flat_map(|l| l.split_whitespace().skip(1))
            .map(|t| t.split('/').next().unwrap().parse::<usize>().unwrap())
            .max()
            .unwrap();
        assert_eq!(max_index, total_vertices);
    }

    #[test]
    fn save_load_roundtrip() {
        let mut scene = Scene::new();
        scene.add_cube();
        scene.objects[0].position = [0.1, -2.5, 3.25];
        scene.objects[0].rotation = [0.3, -0.5, 0.8];
        scene.objects[1].scale = [2.0, 0.5, 1.5];
        scene.objects[1].name = "Kubus Saya".into();
        sculpt(
            &mut scene.objects[0].mesh,
            [0.0, 0.0, 1.0],
            0.5,
            0.123456,
            Brush::Draw,
            [0.0; 3],
        );
        scene.active = 0;
        let loaded = load_project(&save_project(&scene)).expect("roundtrip harus berhasil");
        assert_eq!(loaded.active, scene.active);
        assert_eq!(loaded.objects, scene.objects);
        assert!(load_project("bukan proyek").is_err());
    }

    #[test]
    fn load_project_rejects_oversized_counts() {
        // Hitungan raksasa ditolak sebelum alokasi, tanpa perlu file besar.
        let head = "taliat3d-project 1\nactive 0\nobject 4 Cube\n\
                    position 0 0 0\nrotation 0 0 0\nscale 1 1 1\n";
        let err = load_project(&format!("{head}vertices {}\n", MAX_VERTICES_PER_OBJECT + 1))
            .unwrap_err();
        assert!(err.contains("vertex"), "{err}");
        let err = load_project(&format!(
            "{head}vertices 0\nindices {}\n",
            MAX_INDICES_PER_OBJECT + 1
        ))
        .unwrap_err();
        assert!(err.contains("index"), "{err}");
        // Objek ke-257 ditolak (objek kosong yang valid, diulang).
        let obj = "object 1 A\nposition 0 0 0\nrotation 0 0 0\nscale 1 1 1\n\
                   vertices 0\nindices 0\n";
        let many = format!(
            "taliat3d-project 1\nactive 0\n{}",
            obj.repeat(MAX_OBJECTS + 1)
        );
        assert!(load_project(&many).unwrap_err().contains("objek"));
    }

    #[test]
    fn load_project_rejects_non_finite_floats() {
        let scene = Scene::new();
        let saved = save_project(&scene);
        for bad in ["NaN", "inf", "-inf"] {
            // Di transform maupun di vertex.
            let in_transform = saved.replacen("position 0.0 0.0 0.0", &format!("position {bad} 0.0 0.0"), 1);
            assert!(load_project(&in_transform).is_err(), "position {bad}");
            let in_vertex = saved.replacen("\nv ", &format!("\nv {bad} "), 1);
            // Baris vertex kini 7 angka atau NaN di posisi pertama: dua-duanya ditolak.
            assert!(load_project(&in_vertex).is_err(), "vertex {bad}");
            let vertex_only = {
                // Ganti angka pertama baris vertex pertama dengan nilai buruk.
                let mut lines: Vec<String> = saved.lines().map(str::to_string).collect();
                let i = lines.iter().position(|l| l.starts_with("v ")).unwrap();
                let mut parts: Vec<&str> = lines[i].split_whitespace().collect();
                parts[1] = bad;
                lines[i] = parts.join(" ");
                lines.join("\n")
            };
            assert!(load_project(&vertex_only).is_err(), "vertex saja {bad}");
        }
    }

    #[test]
    fn new_primitives_counts_normals_winding() {
        // cylinder: sisi 2*(s+1) + 2 tutup*(1+s+1); segitiga sisi 2s + tutup 2s
        let cyl = cylinder(0.7, 1.6, 32);
        assert_eq!(cyl.vertices.len(), 2 * 33 + 2 * 34);
        assert_eq!(cyl.triangle_count(), 4 * 32);
        // cone: alas s+1 + puncak s+1 + tutup 1+s+1;
        // segitiga sisi 2 per segmen (satu degenerat di puncak) + tutup s.
        let con = cone(0.8, 1.6, 32);
        assert_eq!(con.vertices.len(), 33 + 33 + 34);
        assert_eq!(con.triangle_count(), 3 * 32);
        let pl = plane(2.2, 16);
        assert_eq!(pl.vertices.len(), 17 * 17);
        assert_eq!(pl.triangle_count(), 16 * 16 * 2);
        for m in [&cyl, &con, &pl] {
            assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
            for v in &m.vertices {
                assert_approx(length(v.normal), 1.0);
                assert!(v.position.iter().all(|c| c.is_finite()));
            }
            // Winding menghadap keluar (plane: ke atas).
            for tri in m.indices.chunks_exact(3) {
                let p: Vec<Vec3> = tri.iter().map(|&i| m.vertices[i as usize].position).collect();
                let face = cross(sub(p[1], p[0]), sub(p[2], p[0]));
                if length(face) < 1e-6 {
                    continue;
                }
                let avg = tri.iter().fold([0.0; 3], |acc, &i| add(acc, m.vertices[i as usize].normal));
                assert!(dot(face, avg) > 0.0, "winding salah: {tri:?}");
            }
        }
        // Batas ukuran masuk akal.
        assert!(cyl.vertices.iter().all(|v| v.position[1].abs() <= 0.8 + 1e-6));
        assert!(con.vertices.iter().any(|v| (v.position[1] - 0.8).abs() < 1e-6));
        assert!(pl.vertices.iter().all(|v| v.position[1] == 0.0));
    }

    #[test]
    fn scene_add_new_primitives() {
        let mut scene = Scene::new();
        scene.add_cylinder();
        scene.add_cone();
        scene.add_plane();
        scene.add_plane();
        let names: Vec<&str> = scene.objects.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(names, ["Sphere", "Cylinder", "Cone", "Plane", "Plane2"]);
        assert_eq!(scene.active, 4);
    }

    #[test]
    fn sculpt_inflate_expands_along_normals() {
        let mut m = uv_sphere(1.0, 48, 32);
        let top = nearest_vertex(&m, [0.0, 0.0, 1.0]);
        let side = nearest_vertex(&m, [0.5, 0.0, 0.866]);
        let side_dir_before = normalize(m.vertices[side].position);
        sculpt(&mut m, [0.0, 0.0, 1.0], 0.9, 0.2, Brush::Inflate, [0.0; 3]);
        assert!(length(m.vertices[top].position) > 1.15);
        // Vertex miring bergerak sepanjang normalnya sendiri: arah dari
        // pusat hampir tidak berubah, jaraknya bertambah.
        assert!(length(m.vertices[side].position) > 1.02);
        let side_dir_after = normalize(m.vertices[side].position);
        for i in 0..3 {
            assert!((side_dir_after[i] - side_dir_before[i]).abs() < 0.02);
        }
        // Inflate negatif mengempiskan.
        let mut m2 = uv_sphere(1.0, 48, 32);
        sculpt(&mut m2, [0.0, 0.0, 1.0], 0.6, -0.2, Brush::Inflate, [0.0; 3]);
        assert!(length(m2.vertices[top].position) < 0.85);
    }

    #[test]
    fn sculpt_flatten_levels_to_tangent_plane() {
        let mut m = uv_sphere(1.0, 48, 32);
        // Tonjolan di kutub +Z, lalu ratakan di bidang singgung z=1.
        sculpt(&mut m, [0.0, 0.0, 1.0], 0.5, 0.3, Brush::Draw, [0.0; 3]);
        let top = nearest_vertex(&m, [0.0, 0.0, 1.3]);
        assert!(m.vertices[top].position[2] > 1.2);
        sculpt(&mut m, [0.0, 0.0, 1.0], 1.5, 1.0, Brush::Flatten, [0.0; 3]);
        assert!(
            (m.vertices[top].position[2] - 1.0).abs() < 0.05,
            "z={}",
            m.vertices[top].position[2]
        );
        // Sisi jauh tidak berubah.
        let bottom = nearest_vertex(&m, [0.0, 0.0, -1.0]);
        assert!((length(m.vertices[bottom].position) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn color_roundtrip_and_old_file_compat() {
        let mut scene = Scene::new();
        scene.add_cube();
        scene.objects[0].color = [0.1, 0.2, 0.3];
        scene.objects[1].color = COLOR_PRESETS[4].1;
        let saved = save_project(&scene);
        let loaded = load_project(&saved).expect("roundtrip warna");
        assert_eq!(loaded.objects, scene.objects);
        // File lama tanpa baris color tetap terbaca, warna preset bergiliran.
        let old: String = saved
            .lines()
            .filter(|l| !l.starts_with("color "))
            .collect::<Vec<_>>()
            .join("\n");
        let loaded_old = load_project(&old).expect("file lama harus terbaca");
        assert_eq!(loaded_old.objects.len(), 2);
        assert_eq!(loaded_old.objects[0].color, COLOR_PRESETS[0].1);
        assert_eq!(loaded_old.objects[1].color, COLOR_PRESETS[1].1);
        assert_eq!(loaded_old.objects[0].mesh, scene.objects[0].mesh);
        // Warna NaN ditolak.
        let bad = saved.replacen("color 0.1 0.2 0.3", "color NaN 0.2 0.3", 1);
        assert!(load_project(&bad).is_err());
    }

    #[test]
    fn export_obj_includes_color() {
        let mut scene = Scene::new();
        scene.objects[0].color = [1.0, 0.0, 0.5];
        let obj = export_obj(&scene);
        assert!(obj.contains("# taliat3d-color 1.000000 0.000000 0.500000"), "{obj:.200}");
        assert!(obj.contains("usemtl taliat3d_ff0080"));
    }

    #[test]
    fn import_obj_basic_quad_slash_negative() {
        // Quad (fan -> 2 segitiga), indeks slash, dan indeks negatif.
        let text = "\
# komentar
o Kotak Saya
mtllib x.mtl
v 0 0 0
v 1 0 0
v 1 1 0
v 0 1 0
vt 0 0
vn 0 0 1
usemtl apa
f 1/1/1 2/1/1 3/1/1 4/1/1
f -4//1 -2//1 -1//1
";
        let obj = import_obj(text).expect("impor harus berhasil");
        assert_eq!(obj.name, "Kotak Saya");
        // Vertex dipecah per (v, vt): face pertama ber-vt, face kedua
        // tanpa vt -> 4 + 3 vertex unik.
        assert_eq!(obj.mesh.vertices.len(), 7);
        assert!(obj.mesh.has_uvs());
        assert_eq!(obj.mesh.triangle_count(), 3);
        // Normal hasil hitung ulang menghadap +Z.
        assert!(obj.mesh.vertices[0].normal[2] > 0.9);
    }

    #[test]
    fn import_obj_roundtrip_export() {
        let mut scene = Scene::new();
        scene.objects[0].color = [0.25, 0.5, 0.75];
        let exported = export_obj(&scene);
        let obj = import_obj(&exported).expect("ekspor sendiri harus bisa diimpor");
        assert_eq!(obj.name, "Sphere");
        assert_eq!(obj.mesh.vertices.len(), scene.objects[0].mesh.vertices.len());
        assert_eq!(obj.mesh.triangle_count(), scene.objects[0].mesh.triangle_count());
        for i in 0..3 {
            assert!((obj.color[i] - [0.25, 0.5, 0.75][i]).abs() < 1e-5);
        }
        // Tambah ke scene: nama dibuat unik, warna dipertahankan.
        scene.add_imported(obj);
        assert_eq!(scene.objects[1].name, "Sphere2");
        assert_eq!(scene.active, 1);
    }

    #[test]
    fn import_obj_rejects_bad_input() {
        assert!(import_obj("").is_err());
        assert!(import_obj("v 0 0 0\n").is_err()); // tanpa face
        assert!(import_obj("v NaN 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").is_err());
        assert!(import_obj("v inf 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").is_err());
        assert!(import_obj("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 99\n").is_err());
        assert!(import_obj("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2\n").is_err());
        assert!(import_obj("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 0 1 2\n").is_err());
        assert!(import_obj("v 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").is_err());
    }

    #[test]
    fn subdivide_cube_counts_shared_midpoints_unit_normals() {
        let mut scene = Scene::new();
        scene.objects[0].mesh = cube(2.0); // 24 vertex, 12 segitiga
        // Edge unik per indeks: 6 muka * (4 tepi + 1 diagonal) = 30.
        let total = scene.subdivide_active().expect("subdivisi cube");
        assert_eq!(total, 24 + 30);
        let m = &scene.objects[0].mesh;
        assert_eq!(m.vertices.len(), 54);
        assert_eq!(m.indices.len(), 36 * 4);
        assert_eq!(m.triangle_count(), 48);
        assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
        for v in &m.vertices {
            assert_approx(length(v.normal), 1.0);
        }
        let count_at = |p: Vec3| m.vertices.iter().filter(|v| v.position == p).count();
        // Titik tengah diagonal muka +Z dipakai bersama 2 segitiga muka
        // itu: tepat satu vertex, tidak diduplikat per segitiga.
        assert_eq!(count_at([0.0, 0.0, 1.0]), 1);
        // Titik tengah edge geometris cube ada di 2 muka yang vertexnya
        // memang terduplikat sejak awal (normal datar): dua salinan di
        // posisi persis sama, jadi seam tidak retak.
        assert_eq!(count_at([1.0, 0.0, 1.0]), 2);
        // Mesh berindeks bersama (plane 1x1): 4 vertex + 5 edge = 9,
        // titik tengah diagonal bersama tepat satu.
        let mut scene = Scene::new();
        scene.objects[0].mesh = plane(2.0, 1);
        assert_eq!(scene.subdivide_active().expect("subdivisi plane"), 9);
        let m = &scene.objects[0].mesh;
        assert_eq!(m.triangle_count(), 8);
        assert_eq!(m.vertices.iter().filter(|v| v.position == [0.0; 3]).count(), 1);
    }

    #[test]
    fn subdivide_rejected_over_limit_mesh_unchanged() {
        let mut scene = Scene::new();
        // 301^2 vertex + 270.600 edge unik = 361.201 > batas 250.000.
        scene.objects[0].mesh = plane(2.2, 300);
        let before = scene.objects[0].mesh.clone();
        let err = scene.subdivide_active().unwrap_err();
        assert!(err.contains("Subdivisi ditolak"), "{err}");
        assert!(err.contains(&MAX_SUBDIVIDE_VERTICES.to_string()), "{err}");
        assert_eq!(scene.objects[0].mesh, before);
    }

    #[test]
    fn sculpt_crease_cuts_inward_groove() {
        let mut m = uv_sphere(1.0, 48, 32);
        let top = nearest_vertex(&m, [0.0, 0.0, 1.0]);
        let side = nearest_vertex(&m, [0.4, 0.0, 0.9165]);
        let bottom = nearest_vertex(&m, [0.0, 0.0, -1.0]);
        let (top_before, side_before, bottom_before) = (
            m.vertices[top].position,
            m.vertices[side].position,
            m.vertices[bottom].position,
        );
        sculpt(&mut m, [0.0, 0.0, 1.0], 0.5, 1.0, Brush::Crease, [0.0; 3]);
        // Pusat bergerak ke dalam searah -normal rata-rata (~-Z):
        // tenggelam di bawah bidang singgung z=1.
        assert!(
            m.vertices[top].position[2] < top_before[2] - 0.05,
            "{:?}",
            m.vertices[top].position
        );
        assert!(m.vertices[top].position[0].abs() < 0.02);
        assert!(m.vertices[top].position[1].abs() < 0.02);
        // Dekat tepi brush gerakannya jauh lebih kecil (falloff).
        let side_dz = (m.vertices[side].position[2] - side_before[2]).abs();
        assert!(side_dz < 0.02, "side_dz={side_dz}");
        // Vertex jauh di luar radius tidak berubah sama sekali.
        assert_eq!(m.vertices[bottom].position, bottom_before);
    }

    #[test]
    fn duplicate_active_unique_name_offset_independent() {
        let mut scene = Scene::new();
        scene.objects[0].position = [1.0, 2.0, 3.0];
        assert!(scene.duplicate_active());
        assert_eq!(scene.objects.len(), 2);
        assert_eq!(scene.active, 1);
        assert_eq!(scene.objects[1].name, "Sphere2");
        assert_eq!(scene.objects[1].position, [1.3, 2.0, 3.3]);
        // Mesh awal identik, tapi salinan mandiri: mengubah salinan
        // tidak menyentuh aslinya.
        assert_eq!(scene.objects[1].mesh, scene.objects[0].mesh);
        let original = scene.objects[0].mesh.vertices[0].position;
        scene.objects[1].mesh.vertices[0].position = [9.0; 3];
        assert_eq!(scene.objects[0].mesh.vertices[0].position, original);
        // Duplikat lagi dari objek asal: nama tetap unik.
        scene.active = 0;
        assert!(scene.duplicate_active());
        assert_eq!(scene.objects[2].name, "Sphere3");
        assert_eq!(scene.active, 2);
    }

    #[test]
    fn mirror_active_all_axes_position_name_outward() {
        for (axis, i, label) in [(Axis::X, 0, "X"), (Axis::Y, 1, "Y"), (Axis::Z, 2, "Z")] {
            let mut scene = Scene::new();
            scene.objects[0].position = [2.0, 1.0, -1.0];
            assert!(scene.mirror_active(axis));
            assert_eq!(scene.objects.len(), 2);
            assert_eq!(scene.active, 1);
            let (src, mirrored) = (&scene.objects[0], &scene.objects[1]);
            assert_eq!(mirrored.name, format!("Sphere cermin {label}"));
            // Posisi tercermin terhadap bidang sumbu lewat titik asal.
            let mut expected = src.position;
            expected[i] = -expected[i];
            assert_eq!(mirrored.position, expected);
            // Vertex lokal tercermin per indeks yang sama.
            for (a, b) in src.mesh.vertices.iter().zip(&mirrored.mesh.vertices) {
                let mut p = a.position;
                p[i] = -p[i];
                assert_eq!(b.position, p);
            }
            // Winding dibalik + normal dihitung ulang: normal mengarah
            // keluar (rata-rata dot normal dengan posisi vertex > 0),
            // dan normal muka tiap segitiga non-degenerat searah centroid.
            let mean_dot: f32 = mirrored
                .mesh
                .vertices
                .iter()
                .map(|v| dot(v.normal, v.position))
                .sum::<f32>()
                / mirrored.mesh.vertices.len() as f32;
            assert!(mean_dot > 0.5, "axis {label} mean_dot={mean_dot}");
            for tri in mirrored.mesh.indices.chunks_exact(3) {
                let p: Vec<Vec3> = tri
                    .iter()
                    .map(|&j| mirrored.mesh.vertices[j as usize].position)
                    .collect();
                let face = cross(sub(p[1], p[0]), sub(p[2], p[0]));
                if length(face) < 1e-6 {
                    continue; // segitiga degenerat di kutub sphere
                }
                let centroid = scale_vec(add(add(p[0], p[1]), p[2]), 1.0 / 3.0);
                assert!(dot(face, centroid) > 0.0, "axis {label} winding terbalik");
            }
            // Asli tidak berubah.
            assert_eq!(src.position, [2.0, 1.0, -1.0]);
        }
    }

    #[test]
    fn export_stl_binary_layout_and_transform() {
        let mut scene = Scene::new();
        scene.objects[0].mesh = cube(2.0);
        scene.objects[0].position = [10.0, 0.0, 0.0];
        scene.add_cube(); // 12 + 12 segitiga
        let stl = export_stl(&scene);
        let n: usize = scene.objects.iter().map(|o| o.mesh.triangle_count()).sum();
        assert_eq!(n, 24);
        assert_eq!(stl.len(), 84 + 50 * n);
        assert_ne!(&stl[..5], b"solid");
        assert_eq!(u32::from_le_bytes(stl[80..84].try_into().unwrap()), n as u32);
        // Baca balik: normal satuan, attr 0, dan transform objek pertama
        // terbukti dari vertex x di sekitar 10 +/- 1.
        let f32_at = |off: usize| f32::from_le_bytes(stl[off..off + 4].try_into().unwrap());
        let (mut min_x, mut max_x) = (f32::MAX, f32::MIN);
        for t in 0..n {
            let base = 84 + 50 * t;
            let normal = [f32_at(base), f32_at(base + 4), f32_at(base + 8)];
            assert_approx(length(normal), 1.0);
            assert_eq!(u16::from_le_bytes(stl[base + 48..base + 50].try_into().unwrap()), 0);
            if t < 12 {
                for v in 0..3 {
                    let x = f32_at(base + 12 + 12 * v);
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                }
            }
        }
        assert_approx(min_x, 9.0);
        assert_approx(max_x, 11.0);
    }

    #[test]
    fn sculpt_mirrored_x_symmetric_draw_and_grab() {
        // Draw di +X: vertex di -X ikut mengembang secara simetris persis.
        let mut m = uv_sphere(1.0, 48, 32);
        let right = nearest_vertex(&m, [1.0, 0.0, 0.0]);
        let left = nearest_vertex(&m, [-1.0, 0.0, 0.0]);
        sculpt_mirrored_x(&mut m, [1.0, 0.0, 0.0], 0.5, 0.2, Brush::Draw, [0.0; 3]);
        let (r, l) = (m.vertices[right].position, m.vertices[left].position);
        assert!(length(r) > 1.15, "kanan {r:?}");
        assert!(length(l) > 1.15, "kiri {l:?}");
        assert!(
            (l[0] + r[0]).abs() < 1e-4 && (l[1] - r[1]).abs() < 1e-4 && (l[2] - r[2]).abs() < 1e-4,
            "tidak simetris: kanan {r:?} kiri {l:?}"
        );
        // Grab: delta cermin komponen X-nya terbalik.
        let mut m = uv_sphere(1.0, 48, 32);
        let right = nearest_vertex(&m, [1.0, 0.0, 0.0]);
        let left = nearest_vertex(&m, [-1.0, 0.0, 0.0]);
        sculpt_mirrored_x(&mut m, [1.0, 0.0, 0.0], 0.5, 0.0, Brush::Grab, [0.3, 0.1, 0.0]);
        let (r, l) = (m.vertices[right].position, m.vertices[left].position);
        assert!(r[0] > 1.25 && r[1] > 0.08, "kanan {r:?}");
        assert!(l[0] < -1.25 && l[1] > 0.08, "kiri {l:?}");
        assert!((l[0] + r[0]).abs() < 1e-4 && (l[1] - r[1]).abs() < 1e-4,
            "grab tidak simetris: kanan {r:?} kiri {l:?}");
    }

    #[test]
    fn torus_counts_radius_winding() {
        let m = torus(0.75, 0.32, 40, 24);
        assert_eq!(m.vertices.len(), 41 * 25);
        assert_eq!(m.triangle_count(), 40 * 24 * 2);
        for v in &m.vertices {
            // Jarak ke pusat tabung terdekat = minor_radius, normal satuan.
            let ring = (v.position[0] * v.position[0] + v.position[2] * v.position[2]).sqrt();
            let d = ((ring - 0.75).powi(2) + v.position[1].powi(2)).sqrt();
            assert_approx(d, 0.32);
            assert_approx(length(v.normal), 1.0);
            // Normal menunjuk menjauhi pusat tabung.
            let tube_center = [
                0.75 * v.position[0] / ring.max(1e-6),
                0.0,
                0.75 * v.position[2] / ring.max(1e-6),
            ];
            assert!(dot(v.normal, sub(v.position, tube_center)) > 0.3);
        }
        // Winding: normal muka searah normal vertex rata-rata segitiga.
        for tri in m.indices.chunks_exact(3) {
            let p: Vec<Vec3> = tri.iter().map(|&j| m.vertices[j as usize].position).collect();
            let face = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            let n_avg = tri
                .iter()
                .fold([0.0; 3], |acc, &j| add(acc, m.vertices[j as usize].normal));
            assert!(dot(face, n_avg) > 0.0, "winding torus terbalik");
        }
        let mut scene = Scene::new();
        scene.add_torus();
        assert_eq!(scene.objects[1].name, "Torus");
        assert_eq!(scene.active, 1);
    }

    #[test]
    fn sculpt_pinch_pulls_toward_center_in_tangent_plane() {
        let mut m = plane(2.2, 16);
        let center = [0.0, 0.0, 0.0];
        let probe = nearest_vertex(&m, [0.55, 0.0, 0.0]);
        let before = length(sub(m.vertices[probe].position, center));
        sculpt(&mut m, center, 0.8, 1.0, Brush::Pinch, [0.0; 3]);
        let after = m.vertices[probe].position;
        assert!(
            length(sub(after, center)) < before * 0.8,
            "pinch tidak menarik ke pusat: {after:?}"
        );
        // Bidang singgung plane = XZ: tinggi tidak berubah.
        assert!(after[1].abs() < 1e-5, "pinch mengubah tinggi: {after:?}");
    }

    #[test]
    fn sculpt_clay_builds_capped_flat_layer() {
        let mut m = plane(2.2, 16);
        let center = [0.0, 0.0, 0.0];
        let probe = nearest_vertex(&m, [0.0, 0.0, 0.0]);
        // Target lapisan: radius 0.8 * 0.3 * strength 1.0 = 0.24.
        for _ in 0..30 {
            sculpt(&mut m, center, 0.8, 1.0, Brush::Clay, [0.0; 3]);
        }
        let y = m.vertices[probe].position[1];
        assert!(y > 0.2, "clay tidak membangun lapisan: y={y}");
        assert!(y <= 0.24 + 1e-4, "clay melewati batas lapisan: y={y}");
        // Di luar radius tidak berubah.
        let far = nearest_vertex(&m, [1.1, 0.0, 1.1]);
        assert!(m.vertices[far].position[1].abs() < 1e-5);
    }

    #[test]
    fn export_gltf_structure_buffer_and_color() {
        let mut scene = Scene::new();
        scene.objects[0].mesh = cube(2.0);
        scene.objects[0].position = [10.0, 0.0, 0.0];
        scene.objects[0].color = [1.0, 0.5, 0.0];
        scene.add_torus();
        let gltf = export_gltf(&scene);
        assert!(gltf.starts_with("{\"asset\":{\"version\":\"2.0\""), "{:.80}", gltf);
        for key in [
            "\"scene\":0",
            "\"scenes\":[{\"nodes\":[0,1]}]",
            "\"meshes\":[",
            "\"materials\":[",
            "\"accessors\":[",
            "\"bufferViews\":[",
            "\"buffers\":[",
            "\"baseColorFactor\":[1.0,0.5,0.0,1.0]",
            "\"name\":\"Torus\"",
            "data:application/octet-stream;base64,",
        ] {
            assert!(gltf.contains(key), "glTF kehilangan {key}");
        }
        // 2 objek -> 6 accessor, 6 bufferView, 2 mesh/material/node.
        assert_eq!(gltf.matches("\"componentType\"").count(), 6);
        assert_eq!(gltf.matches("\"byteOffset\"").count(), 6);
        assert_eq!(gltf.matches("\"pbrMetallicRoughness\"").count(), 2);
        // byteLength cocok dengan panjang base64 tertanam.
        let byte_length: usize = gltf
            .split("\"byteLength\":")
            .last()
            .unwrap()
            .split(',')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let expected: usize = scene
            .objects
            .iter()
            .map(|o| (o.mesh.vertices.len() * 6 + o.mesh.indices.len()) * 4)
            .sum();
        assert_eq!(byte_length, expected);
        let encoded = gltf.split("base64,").last().unwrap().trim_end_matches("\"}]}");
        assert_eq!(encoded.len(), byte_length.div_ceil(3) * 4);
        // min/max posisi objek pertama membuktikan transform diterapkan.
        assert!(gltf.contains("\"min\":[9.0,-1.0,-1.0]"), "min posisi salah");
        assert!(gltf.contains("\"max\":[11.0,1.0,1.0]"), "max posisi salah");
        // Kurung kurawal seimbang (JSON tidak terpotong).
        assert_eq!(gltf.matches('{').count(), gltf.matches('}').count());
        assert_eq!(gltf.matches('[').count(), gltf.matches(']').count());
    }

    #[test]
    fn remesh_subdivides_smooths_without_cracks_or_shrink() {
        let mut scene = Scene::new();
        scene.objects[0].mesh = cube(2.0);
        let total = scene.remesh_active().unwrap();
        let mesh = &scene.objects[0].mesh;
        // Cube 24 vertex + 30 edge unik (12 segitiga) sesudah subdivisi.
        assert_eq!(total, mesh.vertices.len());
        assert!(total > 24);
        // Sudut cube membulat (tidak lagi di +-1 semua sumbu) tapi
        // volume tidak menyusut parah: rentang tiap sumbu tetap > 1.7.
        for axis in 0..3 {
            let max = mesh
                .vertices
                .iter()
                .map(|v| v.position[axis])
                .fold(f32::MIN, f32::max);
            let min = mesh
                .vertices
                .iter()
                .map(|v| v.position[axis])
                .fold(f32::MAX, f32::min);
            assert!(max - min > 1.7, "sumbu {axis} menyusut: {}..{}", min, max);
            assert!(max <= 1.001 && min >= -1.001);
        }
        // Tidak retak: vertex yang berposisi sama sebelum remesh tetap
        // berposisi sama persis (digerakkan serempak).
        let mut positions: Vec<Vec3> = mesh.vertices.iter().map(|v| v.position).collect();
        positions.sort_by(|a, b| a.partial_cmp(b).unwrap());
        for pair in positions.windows(2) {
            let d = length(sub(pair[0], pair[1]));
            assert!(d == 0.0 || d > 1e-4, "celah seam kecil: {d}");
        }
        // Normal satuan sesudah remesh.
        for v in &mesh.vertices {
            assert_approx(length(v.normal), 1.0);
        }
    }

    #[test]
    fn remesh_at_limit_only_smooths_and_mask_pins() {
        let mut scene = Scene::new();
        // Mesh padat: subdivisi berikutnya pasti melewati batas.
        scene.objects[0].mesh = uv_sphere(1.0, 400, 300);
        let before = scene.objects[0].mesh.vertices.len();
        paint_mask(&mut scene.objects[0].mesh, [0.0, 1.0, 0.0], 0.3, 1.0);
        let pole_before = scene.objects[0].mesh.vertices[0].position;
        let total = scene.remesh_active().unwrap();
        assert_eq!(total, before, "di batas hanya smooth, tanpa subdivisi");
        assert_eq!(scene.objects[0].mesh.vertices[0].position, pole_before);
    }

    #[test]
    fn mask_protects_vertices_and_roundtrips_project() {
        let mut scene = Scene::new();
        let center = [0.0, 1.0, 0.0];
        paint_mask(&mut scene.objects[0].mesh, center, 0.5, 1.0);
        assert!(scene.objects[0].mesh.masked_count() > 0);
        let masked_before: Vec<Vec3> = scene.objects[0].mesh
            .vertices
            .iter()
            .enumerate()
            .filter(|(i, _)| scene.objects[0].mesh.mask_at(*i) >= 1.0)
            .map(|(_, v)| v.position)
            .collect();
        assert!(!masked_before.is_empty());
        sculpt(
            &mut scene.objects[0].mesh,
            center,
            0.5,
            0.5,
            Brush::Draw,
            [0.0; 3],
        );
        let masked_after: Vec<Vec3> = scene.objects[0].mesh
            .vertices
            .iter()
            .enumerate()
            .filter(|(i, _)| scene.objects[0].mesh.mask_at(*i) >= 1.0)
            .map(|(_, v)| v.position)
            .collect();
        assert_eq!(masked_before, masked_after, "vertex termask penuh bergerak");
        // Mask ikut tersimpan dan terbaca lagi persis.
        let loaded = load_project(&save_project(&scene)).unwrap();
        assert_eq!(loaded.objects[0].mesh.mask, scene.objects[0].mesh.mask);
        // File lama tanpa mask tetap terbaca tanpa mask.
        let mut plain = Scene::new();
        let text = save_project(&plain);
        assert!(!text.contains("mask "));
        assert!(load_project(&text).unwrap().objects[0].mesh.mask.is_empty());
        // Hapus mask.
        assert!(plain.objects[0].mesh.clear_mask() == false);
        assert!(scene.objects[0].mesh.clear_mask());
        assert_eq!(scene.objects[0].mesh.masked_count(), 0);
    }

    #[test]
    fn sculpt_snake_hook_pulls_center_fully_edge_barely() {
        let mut m = plane(2.0, 16);
        let center = [0.0, 0.0, 0.0];
        let before: Vec<Vec3> = m.vertices.iter().map(|v| v.position).collect();
        sculpt(&mut m, center, 0.6, 0.5, Brush::SnakeHook, [0.0, 0.5, 0.0]);
        let mut max_lift = 0.0f32;
        for (v, b) in m.vertices.iter().zip(&before) {
            let lift = v.position[1] - b[1];
            max_lift = max_lift.max(lift);
            // Vertex jauh di luar radius tidak bergerak.
            if length(sub(*b, center)) > 0.6 {
                assert_approx(lift, 0.0);
            }
        }
        // Pusat mengikuti delta penuh (tentakel), bukan setengahnya.
        assert!(max_lift > 0.45, "lift pusat {max_lift}");
    }

    #[test]
    fn join_all_applies_transforms_keeps_active_color_and_mask() {
        let mut scene = Scene::new();
        scene.add_cube();
        scene.objects[1].position = [3.0, 0.0, 0.0];
        scene.objects[1].color = [1.0, 0.0, 0.0];
        scene.active = 1;
        paint_mask(&mut scene.objects[0].mesh, [0.0, 1.0, 0.0], 0.3, 1.0);
        let total_vertices: usize =
            scene.objects.iter().map(|o| o.mesh.vertices.len()).sum();
        let total_indices: usize =
            scene.objects.iter().map(|o| o.mesh.indices.len()).sum();
        assert!(scene.join_all());
        assert_eq!(scene.objects.len(), 1);
        assert_eq!(scene.active, 0);
        let obj = &scene.objects[0];
        assert_eq!(obj.name, "Cube");
        assert_eq!(obj.color, [1.0, 0.0, 0.0]);
        assert_eq!(obj.position, [0.0; 3]);
        assert_eq!(obj.mesh.vertices.len(), total_vertices);
        assert_eq!(obj.mesh.indices.len(), total_indices);
        assert!(obj.mesh.indices.iter().all(|&i| (i as usize) < total_vertices));
        // Transform cube diterapkan: ada vertex di sekitar x=3.
        assert!(obj.mesh.vertices.iter().any(|v| v.position[0] > 3.5));
        // Mask sphere ikut terbawa.
        assert!(obj.mesh.masked_count() > 0);
        // Satu objek: join menolak.
        assert!(!scene.join_all());
    }
    #[test]
    fn paint_color_blends_falloff_mask_and_symmetry() {
        let mut m = uv_sphere(1.0, 48, 32);
        let base = [0.5, 0.5, 0.5];
        paint_color(&mut m, [0.0, 0.0, 1.0], 0.5, 1.0, [1.0, 0.0, 0.0], base);
        assert!(m.has_colors());
        let top = nearest_vertex(&m, [0.0, 0.0, 1.0]);
        let bottom = nearest_vertex(&m, [0.0, 0.0, -1.0]);
        // Pusat stroke jadi warna cat, sisi jauh tetap warna dasar.
        assert!(m.colors[top][0] > 0.9 && m.colors[top][1] < 0.1, "{:?}", m.colors[top]);
        assert_eq!(m.colors[bottom], base);
        // Mask penuh melindungi dari cat.
        let mut m2 = uv_sphere(1.0, 48, 32);
        paint_mask(&mut m2, [0.0, 0.0, 1.0], 0.5, 1.0);
        paint_color(&mut m2, [0.0, 0.0, 1.0], 0.5, 1.0, [1.0, 0.0, 0.0], base);
        assert_eq!(m2.colors[top], base);
        // Symmetry X: kanan dan kiri sama persis.
        let mut m3 = uv_sphere(1.0, 48, 32);
        paint_color_mirrored_x(&mut m3, [1.0, 0.0, 0.0], 0.5, 1.0, [0.0, 0.0, 1.0], base);
        let right = nearest_vertex(&m3, [1.0, 0.0, 0.0]);
        let left = nearest_vertex(&m3, [-1.0, 0.0, 0.0]);
        assert!(m3.colors[right][2] > 0.9);
        assert_eq!(m3.colors[right], m3.colors[left]);
    }

    #[test]
    fn paint_colors_roundtrip_project_and_old_file() {
        let mut scene = Scene::new();
        let base = scene.objects[0].color;
        paint_color(
            &mut scene.objects[0].mesh,
            [0.0, 1.0, 0.0],
            0.6,
            0.8,
            [0.1, 0.9, 0.2],
            base,
        );
        paint_mask(&mut scene.objects[0].mesh, [0.0, -1.0, 0.0], 0.4, 1.0);
        let saved = save_project(&scene);
        assert!(saved.contains("\ncolors "));
        let loaded = load_project(&saved).expect("roundtrip warna cat");
        assert_eq!(loaded.objects, scene.objects);
        // File lama tanpa colors tetap terbaca tanpa vertex paint.
        let mut plain = Scene::new();
        let text = save_project(&plain);
        assert!(!text.contains("\ncolors "));
        assert!(load_project(&text).unwrap().objects[0].mesh.colors.is_empty());
        plain.objects[0].mesh.clear_mask();
        // Warna NaN ditolak.
        let bad = saved.replacen("\nc ", "\nc NaN ", 1);
        assert!(load_project(&bad).is_err());
    }

    #[test]
    fn paint_colors_export_obj_gltf_and_import() {
        let mut scene = Scene::new();
        scene.objects[0].mesh = cube(2.0);
        paint_color(
            &mut scene.objects[0].mesh,
            [1.0, 1.0, 1.0],
            3.0,
            1.0,
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
        );
        let obj = export_obj(&scene);
        // Baris v membawa r g b.
        let v_line = obj.lines().find(|l| l.starts_with("v ")).unwrap();
        assert_eq!(v_line.split_whitespace().count(), 7, "{v_line}");
        // Impor balik membaca vertex color-nya.
        let imported = import_obj(&obj).expect("impor OBJ berwarna");
        assert!(imported.mesh.has_colors());
        assert_eq!(imported.mesh.colors.len(), imported.mesh.vertices.len());
        // glTF membawa COLOR_0 dan baseColorFactor putih.
        let gltf = export_gltf(&scene);
        assert!(gltf.contains("\"COLOR_0\":2"), "{:.300}", gltf);
        assert!(gltf.contains("\"baseColorFactor\":[1.0,1.0,1.0,1.0]"));
        assert_eq!(gltf.matches("\"componentType\"").count(), 4);
        assert_eq!(gltf.matches('{').count(), gltf.matches('}').count());
    }

    #[test]
    fn character_template_parts_names_positions() {
        let mut scene = Scene::new();
        let before = scene.objects.len();
        assert_eq!(scene.add_character(), 6);
        assert_eq!(scene.objects.len(), before + 6);
        let names: Vec<&str> = scene.objects[before..]
            .iter()
            .map(|o| o.name.as_str())
            .collect();
        assert_eq!(
            names,
            ["Kepala", "Badan", "Lengan Kiri", "Lengan Kanan", "Kaki Kiri", "Kaki Kanan"]
        );
        // Kepala aktif dan paling atas; kaki di bawah badan.
        assert_eq!(scene.objects[scene.active].name, "Kepala");
        let y = |name: &str| {
            scene
                .objects
                .iter()
                .find(|o| o.name == name)
                .unwrap()
                .position[1]
        };
        assert!(y("Kepala") > y("Badan") && y("Badan") > y("Kaki Kiri"));
        // Simetris kiri-kanan.
        let x = |name: &str| {
            scene
                .objects
                .iter()
                .find(|o| o.name == name)
                .unwrap()
                .position[0]
        };
        assert_approx(x("Lengan Kiri"), -x("Lengan Kanan"));
        assert_approx(x("Kaki Kiri"), -x("Kaki Kanan"));
        // Template kedua: nama tetap unik.
        scene.add_character();
        assert!(scene.objects.iter().any(|o| o.name == "Kepala2"));
    }

    #[test]
    fn decimate_reduces_vertices_keeps_colors_and_shape() {
        let mut scene = Scene::new();
        scene.subdivide_active().unwrap();
        let before = scene.objects[0].mesh.vertices.len();
        paint_color(
            &mut scene.objects[0].mesh,
            [0.0, 1.0, 0.0],
            0.8,
            1.0,
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
        );
        let total = scene.decimate_active().expect("decimate sphere padat");
        let mesh = &scene.objects[0].mesh;
        assert_eq!(total, mesh.vertices.len());
        assert!(total < before / 2, "{total} vs {before}");
        assert!(mesh.triangle_count() > 100);
        assert!(mesh.indices.iter().all(|&i| (i as usize) < total));
        // Warna cat ikut terbawa, bentuk tetap di sekitar bola r=1.
        assert!(mesh.has_colors());
        for v in &mesh.vertices {
            let r = length(v.position);
            assert!(r > 0.8 && r < 1.05, "r={r}");
            assert_approx(length(v.normal), 1.0);
        }
        // Mesh kecil ditolak tanpa berubah.
        let mut small = Scene::new();
        small.objects[0].mesh = cube(1.0);
        let snapshot = small.objects[0].mesh.clone();
        // Cube 24 vertex: sel grid menggabungkan sudut, boleh berhasil
        // atau ditolak, tapi tidak boleh merusak indeks.
        if small.decimate_active().is_err() {
            assert_eq!(small.objects[0].mesh, snapshot);
        } else {
            let m = &small.objects[0].mesh;
            assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
        }
    }

    #[test]
    fn rig_character_weights_sum_one_and_bones_named() {
        let mut scene = Scene::new();
        scene.add_character();
        let rig = scene.rig.as_ref().expect("template karakter dapat rig");
        let names: Vec<&str> = rig.bones.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Pinggul", "Dada", "Kepala",
                "Lengan Atas Kiri", "Lengan Bawah Kiri",
                "Lengan Atas Kanan", "Lengan Bawah Kanan",
                "Paha Kiri", "Betis Kiri", "Paha Kanan", "Betis Kanan",
            ]
        );
        // Enam bagian karakter terikat, bobot tiap vertex jumlahnya 1.
        assert_eq!(rig.bindings.len(), 6);
        for binding in &rig.bindings {
            assert_eq!(
                binding.weights.len(),
                scene.objects[binding.object].mesh.vertices.len()
            );
            for weights in &binding.weights {
                assert_approx(weights[0].1 + weights[1].1, 1.0);
                assert!(weights[0].1 >= weights[1].1);
            }
        }
    }

    #[test]
    fn rig_arm_rotation_moves_arm_vertices_and_reset_restores() {
        let mut scene = Scene::new();
        scene.add_character();
        // Objek Lengan Kiri adalah bagian ketiga template (indeks
        // sesudah sphere awal + Kepala + Badan).
        let arm = scene
            .objects
            .iter()
            .position(|o| o.name == "Lengan Kiri")
            .unwrap();
        let before: Vec<Vec3> = scene.objects[arm]
            .mesh
            .vertices
            .iter()
            .map(|v| transform_point(&scene.objects[arm], v.position))
            .collect();
        // Putar Lengan Atas Kiri 60 derajat terhadap sumbu Z.
        assert!(scene.set_bone_pose(3, [0.0, 0.0, 60f32.to_radians()]));
        let after: Vec<Vec3> = scene.objects[arm]
            .mesh
            .vertices
            .iter()
            .map(|v| transform_point(&scene.objects[arm], v.position))
            .collect();
        let moved = before
            .iter()
            .zip(&after)
            .map(|(a, b)| length(sub(*a, *b)))
            .fold(0.0f32, f32::max);
        assert!(moved > 0.2, "vertex lengan nyaris tidak bergerak: {moved}");
        // Reset pose mengembalikan persis ke bind.
        assert!(scene.reset_pose());
        for (v, expected) in scene.objects[arm].mesh.vertices.iter().zip(&before) {
            let world = transform_point(&scene.objects[arm], v.position);
            assert!(length(sub(world, *expected)) < 1e-5);
        }
    }

    #[test]
    fn rig_pose_roundtrips_project_and_old_file_has_no_rig() {
        let mut scene = Scene::new();
        scene.add_character();
        assert!(scene.set_bone_pose(2, [0.3, 0.0, 0.0])); // Kepala menunduk
        let text = save_project(&scene);
        assert!(text.contains("rig 11 6"));
        let loaded = load_project(&text).unwrap();
        let rig = loaded.rig.as_ref().expect("rig terbaca");
        assert_eq!(rig.bones.len(), 11);
        assert_eq!(rig.bones[2].name, "Kepala");
        assert_approx(rig.bones[2].pose_rotation[0], 0.3);
        assert_eq!(rig.bindings.len(), 6);
        // Mesh ter-pose ikut tersimpan apa adanya.
        assert_eq!(loaded.objects[1].mesh.vertices, scene.objects[1].mesh.vertices);
        // Reset sesudah load tetap mengembalikan ke bind.
        let mut loaded = loaded;
        assert!(loaded.reset_pose());
        // File lama tanpa blok rig tetap terbaca tanpa rig.
        let plain = Scene::new();
        let text = save_project(&plain);
        assert!(!text.contains("\nrig "));
        assert!(load_project(&text).unwrap().rig.is_none());
    }

    #[test]
    fn rig_auto_from_bounds_and_topology_rebinds() {
        let mut scene = Scene::new();
        assert!(scene.rig_active_auto());
        let rig = scene.rig.as_ref().unwrap();
        assert_eq!(rig.bones.len(), 11);
        assert_eq!(rig.bindings.len(), 1);
        // Kepala tulang teratas di sekitar puncak sphere y=1.
        assert_approx(rig.bones[2].tail[1], 1.0);
        // Pose lalu Detail+: pose di-reset, binding diikat ulang ke
        // jumlah vertex baru, pose berikutnya tetap bekerja.
        assert!(scene.set_bone_pose(1, [0.0, 0.0, 0.5]));
        let total = scene.subdivide_active().unwrap();
        let rig = scene.rig.as_ref().unwrap();
        assert!(!rig.is_posed());
        assert_eq!(rig.bindings[0].bind_positions.len(), total);
        assert!(scene.set_bone_pose(1, [0.0, 0.0, 0.5]));
        assert!(scene.reset_pose());
    }

    #[test]
    fn animation_interpolates_loops_and_deletes() {
        let mut anim = Animation::new(60, 2);
        anim.record(0, &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]]);
        anim.record(20, &[[1.0, 0.0, 0.0], [1.0, 0.0, 0.0]]);
        // Tengah jalan: interpolasi linear.
        assert_approx(anim.sample(10.0)[0][0], 0.5);
        assert_approx(anim.sample(10.0)[1][0], 1.0);
        // Looping: frame 60 kembali ke frame 0, frame 50 di antara
        // keyframe terakhir (20) dan keyframe pertama (0+60).
        assert_approx(anim.sample(60.0)[0][0], 0.0);
        assert_approx(anim.sample(50.0)[0][0], 0.25);
        // Tanpa loop: sesudah keyframe terakhir ditahan.
        anim.looping = false;
        assert_approx(anim.sample(50.0)[0][0], 1.0);
        // Rekam ulang frame sama menimpa, hapus menghilangkan.
        anim.record(20, &[[2.0, 0.0, 0.0], [1.0, 0.0, 0.0]]);
        assert_approx(anim.sample(20.0)[0][0], 2.0);
        assert!(anim.has_keyframe_at(20));
        assert!(anim.delete_at(20));
        assert!(!anim.has_keyframe_at(20));
        assert!(!anim.delete_at(20));
        assert_eq!(anim.keyframe_frames(), vec![0]);
    }

    #[test]
    fn animation_record_apply_and_project_roundtrip() {
        let mut scene = Scene::new();
        scene.add_character();
        assert!(scene.set_bone_pose(3, [0.8, 0.0, 0.0])); // lengan kiri
        assert!(scene.record_keyframe(0));
        assert!(scene.set_bone_pose(3, [-0.8, 0.0, 0.0]));
        assert!(scene.record_keyframe(30));
        // Sample tengah: lengan kembali netral.
        assert!(scene.apply_animation(15.0));
        assert_approx(scene.rig.as_ref().unwrap().bones[3].pose_rotation[0], 0.0);
        // Roundtrip proyek: blok animasi terbaca, sample sama.
        let text = save_project(&scene);
        assert!(text.contains("animation 60 1"));
        let mut loaded = load_project(&text).unwrap();
        let anim = loaded.animation.as_ref().expect("animasi terbaca");
        assert_eq!(anim.duration_frames, 60);
        assert!(anim.looping);
        assert_eq!(anim.keyframe_frames(), vec![0, 30]);
        assert!(loaded.apply_animation(0.0));
        assert_approx(loaded.rig.as_ref().unwrap().bones[3].pose_rotation[0], 0.8);
        // Hapus keyframe lewat scene.
        assert!(loaded.delete_keyframe(30));
        assert_eq!(
            loaded.animation.as_ref().unwrap().keyframe_frames(),
            vec![0]
        );
        // File lama tanpa animasi tetap terbaca tanpa animasi.
        let plain = save_project(&Scene::new());
        assert!(!plain.contains("\nanimation "));
        assert!(load_project(&plain).unwrap().animation.is_none());
        // Keyframe rusak ditolak.
        let bad = text.replace("key 0 ", "key 999 ");
        assert!(load_project(&bad).is_err());
    }

    #[test]
    fn preset_walk_swings_opposite_and_samples_change() {
        let mut scene = Scene::new();
        scene.add_character();
        assert!(scene.preset_walk());
        let anim = scene.animation.as_ref().unwrap();
        assert_eq!(anim.duration_frames, 48);
        assert!(anim.looping);
        assert_eq!(anim.keyframe_frames(), vec![0, 12, 24, 36]);
        // Frame 0: kaki kiri depan, kanan belakang, lengan berlawanan.
        let at0 = anim.sample(0.0);
        let leg_l = scene.rig.as_ref().unwrap().bones.iter().position(|b| b.name == "Paha Kiri").unwrap();
        let leg_r = scene.rig.as_ref().unwrap().bones.iter().position(|b| b.name == "Paha Kanan").unwrap();
        let arm_l = scene.rig.as_ref().unwrap().bones.iter().position(|b| b.name == "Lengan Atas Kiri").unwrap();
        assert!(at0[leg_l][0] > 0.4 && at0[leg_r][0] < -0.4);
        assert!(at0[arm_l][0] < 0.0, "lengan kiri berlawanan kaki kiri");
        // Frame 24 kebalikannya, frame 12 netral: sample berubah.
        let at24 = anim.sample(24.0);
        assert!(at24[leg_l][0] < -0.4 && at24[leg_r][0] > 0.4);
        assert_approx(anim.sample(12.0)[leg_l][0], 0.0);
        // Loop mulus: frame 48 = frame 0, dan pose terapan bergerak.
        assert_approx(anim.sample(48.0)[leg_l][0], at0[leg_l][0]);
        assert!(scene.apply_animation(24.0));
        assert!(scene.rig.as_ref().unwrap().is_posed());
        // Tanpa rig preset menolak.
        assert!(!Scene::new().preset_walk());
    }

    #[test]
    fn png_encoder_writes_valid_chunks_and_pixels() {
        // 2x2: merah, hijau / biru, putih.
        let rgba: [u8; 16] = [
            255, 0, 0, 255, 0, 255, 0, 255, //
            0, 0, 255, 255, 255, 255, 255, 255,
        ];
        let png = encode_png_rgba(2, 2, &rgba).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        // Jalan menyusuri chunk: tipe, CRC cocok, IHDR benar.
        let mut pos = 8;
        let mut idat: Vec<u8> = Vec::new();
        let mut kinds: Vec<&[u8]> = Vec::new();
        while pos < png.len() {
            let len = u32::from_be_bytes(png[pos..pos + 4].try_into().unwrap()) as usize;
            let kind = &png[pos + 4..pos + 8];
            let data = &png[pos + 8..pos + 8 + len];
            let crc = u32::from_be_bytes(png[pos + 8 + len..pos + 12 + len].try_into().unwrap());
            assert_eq!(crc, crc32(&png[pos + 4..pos + 8 + len]), "CRC {kind:?}");
            kinds.push(kind);
            if kind == b"IHDR" {
                assert_eq!(u32::from_be_bytes(data[0..4].try_into().unwrap()), 2);
                assert_eq!(u32::from_be_bytes(data[4..8].try_into().unwrap()), 2);
                assert_eq!(&data[8..13], &[8, 6, 0, 0, 0]);
            }
            if kind == b"IDAT" {
                idat.extend_from_slice(data);
            }
            pos += 12 + len;
        }
        assert_eq!(kinds, [b"IHDR".as_slice(), b"IDAT".as_slice(), b"IEND".as_slice()]);
        // IDAT = zlib blok stored: bongkar dan bandingkan pixel + filter.
        assert_eq!(&idat[..2], &[0x78, 0x01]);
        assert_eq!(idat[2], 1, "satu blok stored terakhir");
        let len = u16::from_le_bytes(idat[3..5].try_into().unwrap()) as usize;
        assert_eq!(len, 18, "2 baris x (1 filter + 8 byte)");
        assert_eq!(u16::from_le_bytes(idat[5..7].try_into().unwrap()), !(len as u16));
        let raw = &idat[7..7 + len];
        assert_eq!(raw[0], 0);
        assert_eq!(&raw[1..9], &rgba[..8]);
        assert_eq!(raw[9], 0);
        assert_eq!(&raw[10..18], &rgba[8..]);
        assert_eq!(
            u32::from_be_bytes(idat[7 + len..11 + len].try_into().unwrap()),
            adler32(raw)
        );
        // Input salah ditolak, bukan panik.
        assert!(encode_png_rgba(0, 2, &rgba).is_err());
        assert!(encode_png_rgba(2, 2, &rgba[..8]).is_err());
        // Gambar lebih besar dari satu blok stored tetap valid strukturnya.
        let big = vec![128u8; 200 * 200 * 4];
        let png = encode_png_rgba(200, 200, &big).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert!(png.len() > big.len(), "stored: sedikit lebih besar dari mentah");
    }

    #[test]
    fn import_obj_uv_groups_and_roundtrip() {
        // Dua grup seperti ekstrak AssetStudio: body + hair, vt penuh.
        let text = "\
o hero_body01
v 0 0 0
v 1 0 0
v 1 1 0
v 0 1 0
vt 0 0
vt 1 0
vt 1 1
vt 0 1
f 1/1 2/2 3/3
f 1/1 3/3 4/4
o hero_hair
v 0 2 0
v 1 2 0
v 0 3 0
vt 0.25 0.75
f 5/5 6/5 7/5
";
        let objects = import_obj_objects(text).expect("multi grup");
        assert_eq!(objects.len(), 2);
        assert_eq!(objects[0].name, "hero_body01");
        assert_eq!(objects[1].name, "hero_hair");
        assert!(objects[0].mesh.has_uvs());
        assert_eq!(objects[0].mesh.uvs.len(), 4);
        assert_eq!(objects[0].mesh.uv_at(2), [1.0, 1.0]);
        // Ekspor -> impor lagi: UV utuh.
        let mut scene = Scene::new();
        scene.objects = objects;
        scene.active = 0;
        let exported = export_obj(&scene);
        assert!(exported.contains("vt 0.250000 0.750000"));
        let again = import_obj_objects(&exported).expect("roundtrip");
        assert_eq!(again.len(), 2);
        assert_eq!(again[0].mesh.uvs, scene.objects[0].mesh.uvs);
        // import_obj gabungan tetap satu objek ber-UV.
        let merged = import_obj(text).expect("gabungan");
        assert_eq!(merged.mesh.triangle_count(), 3);
        assert!(merged.mesh.has_uvs());
        // vt rusak / di luar jangkauan ditolak.
        assert!(import_obj("v 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nf 1/9 2/1 3/1\n").is_err());
        assert!(import_obj("v 0 0 0\nv 1 0 0\nv 0 1 0\nvt NaN 0\nf 1/1 2/1 3/1\n").is_err());
    }

    #[test]
    fn save_load_uv_texture_and_old_format() {
        let mut scene = Scene::new();
        scene.objects[0].texture = Some(Texture::new(
            "hero_body01_d.png".into(),
            vec![0x89, b'P', b'N', b'G', 1, 2, 3, 4, 5],
        ));
        let text = save_project(&scene);
        assert!(text.contains("uvs "));
        assert!(text.contains("texture 17 hero_body01_d.png 9"));
        let loaded = load_project(&text).expect("muat bertekstur");
        assert_eq!(loaded.objects[0].texture, scene.objects[0].texture);
        assert_eq!(loaded.objects[0].mesh.uvs, scene.objects[0].mesh.uvs);
        // Format lama tanpa uvs/texture tetap terbaca.
        let old = "\
taliat3d-project 1
active 0
object 6 Sphere
position 0.0 0.0 0.0
rotation 0.0 0.0 0.0
scale 1.0 1.0 1.0
color 0.85 0.55 0.35
vertices 3
v 0.0 0.0 0.0 0.0 0.0 1.0
v 1.0 0.0 0.0 0.0 0.0 1.0
v 0.0 1.0 0.0 0.0 0.0 1.0
indices 3
i 0 1 2
";
        let loaded = load_project(old).expect("format lama");
        assert!(loaded.objects[0].mesh.uvs.is_empty());
        assert!(loaded.objects[0].texture.is_none());
        // Base64 rusak ditolak, bukan panik.
        let bad = text.replace("x", "x!");
        assert!(load_project(&bad).is_err());
    }

    #[test]
    fn primitives_and_topology_keep_uvs_parallel() {
        for mesh in [
            cube(1.0),
            uv_sphere(1.0, 8, 6),
            cylinder(0.5, 1.0, 8),
            cone(0.5, 1.0, 8),
            plane(1.0, 2),
            torus(1.0, 0.3, 8, 6),
        ] {
            assert!(mesh.has_uvs());
            assert_eq!(mesh.uvs.len(), mesh.vertices.len());
        }
        let mut scene = Scene::new();
        scene.subdivide_active().expect("subdivisi");
        let m = &scene.objects[scene.active].mesh;
        assert_eq!(m.uvs.len(), m.vertices.len());
        scene.decimate_active().expect("decimate");
        let m = &scene.objects[scene.active].mesh;
        assert_eq!(m.uvs.len(), m.vertices.len());
        assert!(scene.join_all() || scene.objects.len() == 1);
    }

    #[test]
    fn redo_restores_undone_state_and_clears_on_push() {
        let mut scene = Scene::new();
        let mut history = History::new();
        assert!(!history.can_undo());
        assert!(!history.can_redo());

        history.push(&scene);
        scene.add_cube();
        assert_eq!(scene.objects.len(), 2);
        assert!(history.can_undo());
        assert!(!history.can_redo());

        assert!(history.undo(&mut scene));
        assert_eq!(scene.objects.len(), 1);
        assert!(!history.can_undo());
        assert!(history.can_redo());

        assert!(history.redo(&mut scene));
        assert_eq!(scene.objects.len(), 2);
        assert!(history.can_undo());
        assert!(!history.can_redo());

        // Undo lagi lalu push perubahan baru -> redo harus kosong.
        assert!(history.undo(&mut scene));
        assert!(history.can_redo());
        history.push(&scene);
        scene.add_cone();
        assert!(!history.can_redo());
        assert!(!history.redo(&mut scene));
    }

    #[test]
    fn texture_arc_shared_across_history_snapshots() {
        let mut scene = Scene::new();
        scene.objects[0].texture = Some(Texture::new("tex.png".into(), vec![1, 2, 3, 4]));
        let mut history = History::new();
        history.push(&scene);
        let original_ptr = std::sync::Arc::as_ptr(&scene.objects[0].texture.as_ref().unwrap().encoded);
        history.undo(&mut scene);
        let restored_ptr = std::sync::Arc::as_ptr(&scene.objects[0].texture.as_ref().unwrap().encoded);
        assert_eq!(original_ptr, restored_ptr);
    }

    #[test]
    fn raycast_aabb_handles_axis_aligned_and_empty() {
        let empty = Mesh {
            vertices: vec![],
            indices: vec![],
            mask: vec![],
            colors: vec![],
            uvs: vec![],
        };
        assert!(raycast(&empty, [0.0, 0.0, 5.0], [0.0, 0.0, -1.0]).is_none());
        let c = cube(2.0);
        // Ray sejajar sumbu tepat di tengah kubus -> kena.
        assert!(raycast(&c, [0.0, 0.0, 5.0], [0.0, 0.0, -1.0]).is_some());
        // Ray di luar AABB -> ditolak cepat.
        assert!(raycast(&c, [5.0, 5.0, 5.0], [0.0, 0.0, -1.0]).is_none());
    }
}
