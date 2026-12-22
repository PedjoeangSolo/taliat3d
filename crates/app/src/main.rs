//! Placeholder Tahap 0 Taliat3D.
//!
//! Nanti: jendela winit + viewport wgpu (cube berputar) + panel egui,
//! lalu dibungkus ke Android via cargo-ndk. Untuk sekarang binary ini
//! hanya membuktikan workspace + crate core terhubung dan bisa dibangun.

fn main() {
    let cube = taliat3d_core::cube(1.0);
    let sphere = taliat3d_core::uv_sphere(0.5, 32, 24);
    println!("Taliat3D (Tahap 0 placeholder)");
    println!(
        "cube:   {} vertex, {} segitiga",
        cube.vertices.len(),
        cube.triangle_count()
    );
    println!(
        "sphere: {} vertex, {} segitiga",
        sphere.vertices.len(),
        sphere.triangle_count()
    );
}
