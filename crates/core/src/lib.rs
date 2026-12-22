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
}

impl Mesh {
    pub fn new() -> Self {
        Self::default()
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
        for position in corners {
            mesh.vertices.push(Vertex { position, normal });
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
}
