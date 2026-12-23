package com.pedjoeangsolo.taliat3d.spike

/**
 * Jembatan JNI ke crates/ffi (libtaliat3d_ffi.so).
 *
 * Kotlin hanya memegang handle buram (Long); scene dimiliki Rust.
 * Satu panggilan = satu aksi/ringkasan (kasar ber-batch), tidak ada
 * panggilan per-vertex. Nama fungsi harus persis sama dengan simbol
 * Java_com_pedjoeangsolo_taliat3d_spike_NativeBridge_* di Rust.
 */
object NativeBridge {
    init {
        System.loadLibrary("taliat3d_ffi")
    }

    external fun nativeCreate(): Long
    external fun nativeDestroy(handle: Long)

    /** "OK" bila berhasil, selain itu pesan error. */
    external fun nativeAddPrimitive(handle: Long, kind: String): String

    /** Jumlah objek template karakter yang ditambah. */
    external fun nativeAddCharacter(handle: Long): Int

    /** Satu baris per objek: `nama<TAB>vertex<TAB>1 bila aktif`. */
    external fun nativeObjectsText(handle: Long): String

    external fun nativeTotalVertices(handle: Long): Int
    external fun nativeSetActive(handle: Long, index: Int): Boolean

    /** Posisi xyz, rotasi DERAJAT xyz, skala xyz. */
    external fun nativeSetTransform(
        handle: Long,
        px: Float, py: Float, pz: Float,
        rx: Float, ry: Float, rz: Float,
        sx: Float, sy: Float, sz: Float,
    ): Boolean

    /** Warna material objek aktif, komponen 0..1. */
    external fun nativeSetColor(handle: Long, r: Float, g: Float, b: Float): Boolean

    /** Vertex baru sesudah subdivisi, -1 bila ditolak. */
    external fun nativeSubdivide(handle: Long): Int

    /** Vertex baru sesudah remesh, -1 bila ditolak. */
    external fun nativeRemesh(handle: Long): Int

    external fun nativeExportObj(handle: Long): String
    external fun nativeSaveProject(handle: Long): String

    /** "OK" bila berhasil; scene lama utuh bila gagal. */
    external fun nativeLoadProject(handle: Long, text: String): String
}
