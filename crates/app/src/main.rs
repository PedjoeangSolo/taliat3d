//! Entry point desktop; Android masuk lewat `android_main` di lib.rs.

#[cfg(not(target_os = "android"))]
fn main() {
    taliat3d_app::run_desktop();
}

#[cfg(target_os = "android")]
fn main() {}
