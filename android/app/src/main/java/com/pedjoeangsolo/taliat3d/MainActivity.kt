package com.pedjoeangsolo.taliat3d

import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.OpenableColumns
import androidx.activity.result.contract.ActivityResultContracts
import com.google.androidgamesdk.GameActivity
import java.io.File

/**
 * Lapisan Kotlin tipis di atas aplikasi Rust/egui yang sama (v1.3).
 *
 * Tugasnya hanya satu: membuka pemilih file native Android (SAF
 * OpenDocument) saat Rust meminta lewat file penanda, lalu menyalin
 * file pilihan ke folder internal aplikasi supaya Rust bisa membacanya.
 * Core, UI, dan rendering tetap Rust; tidak ada yang dibongkar.
 *
 * Protokol penanda di filesDir/Taliat3D (folder yang sama dengan
 * internal_data_path Rust):
 *   Rust menulis   minta-impor.txt     -> buka pemilih file
 *   Kotlin menulis impor-terpilih.obj  (salinan file pilihan)
 *   Kotlin menulis impor-terpilih.nama (nama asli, ditulis terakhir
 *                                       sebagai penanda selesai)
 *   Kotlin menulis impor-batal.txt     -> pengguna membatalkan
 */
class MainActivity : GameActivity() {

    private val handler = Handler(Looper.getMainLooper())
    private var pickerOpen = false

    // SAF tidak mengenal ekstensi .obj secara andal, jadi terima semua
    // tipe; Rust yang memvalidasi isi OBJ-nya.
    private val pickObj =
        registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
            pickerOpen = false
            if (uri == null) {
                writeMarker("impor-batal.txt", "batal")
            } else {
                copyPickedFile(uri)
            }
        }

    private val pollRequest = object : Runnable {
        override fun run() {
            val request = File(bridgeDir(), "minta-impor.txt")
            if (!pickerOpen && request.exists()) {
                request.delete()
                pickerOpen = true
                pickObj.launch(arrayOf("*/*"))
            }
            handler.postDelayed(this, 300)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        handler.post(pollRequest)
    }

    override fun onDestroy() {
        handler.removeCallbacks(pollRequest)
        super.onDestroy()
    }

    private fun bridgeDir(): File = File(filesDir, "Taliat3D").apply { mkdirs() }

    private fun writeMarker(name: String, content: String) {
        try {
            File(bridgeDir(), name).writeText(content)
        } catch (_: Exception) {
            // Rust akan tetap menunggu; pengguna bisa tap Impor lagi.
        }
    }

    private fun copyPickedFile(uri: Uri) {
        try {
            val dir = bridgeDir()
            val tmp = File(dir, "impor-terpilih.obj.tmp")
            val input = contentResolver.openInputStream(uri)
                ?: throw IllegalStateException("stream kosong")
            input.use { stream ->
                tmp.outputStream().use { output -> stream.copyTo(output) }
            }
            val target = File(dir, "impor-terpilih.obj")
            if (target.exists()) target.delete()
            if (!tmp.renameTo(target)) {
                tmp.copyTo(target, overwrite = true)
                tmp.delete()
            }
            // Nama asli ditulis terakhir: itu penanda "selesai" untuk Rust.
            writeMarker("impor-terpilih.nama", displayName(uri))
        } catch (_: Exception) {
            writeMarker("impor-batal.txt", "gagal")
        }
    }

    private fun displayName(uri: Uri): String {
        try {
            contentResolver.query(uri, null, null, null, null)?.use { cursor ->
                val index = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                if (index >= 0 && cursor.moveToFirst()) {
                    cursor.getString(index)?.let { return it }
                }
            }
        } catch (_: Exception) {
            // Pakai nama cadangan di bawah.
        }
        return uri.lastPathSegment ?: "file terpilih"
    }

    companion object {
        init {
            System.loadLibrary("taliat3d_app")
        }
    }
}
