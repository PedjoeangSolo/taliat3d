package com.pedjoeangsolo.taliat3d

import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.provider.OpenableColumns
import androidx.activity.result.contract.ActivityResultContracts
import com.google.androidgamesdk.GameActivity
import java.io.File
import java.util.concurrent.Executors

/**
 * Lapisan Kotlin tipis di atas aplikasi Rust/egui yang sama (v1.3).
 *
 * Tugasnya hanya satu: membuka pemilih file native Android (SAF
 * OpenMultipleDocuments) saat Rust meminta lewat file penanda, lalu
 * menyalin file pilihan ke folder internal aplikasi supaya Rust bisa
 * membacanya. Pengguna memilih 1 file .obj + gambar tekstur
 * pendampingnya (.png/.jpg) sekaligus, atau gambar saja untuk
 * dipasang ke objek aktif.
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
    private val ioExecutor = Executors.newSingleThreadExecutor()
    private var pickerOpen = false

    // SAF tidak mengenal ekstensi .obj secara andal, jadi terima semua
    // tipe; Rust yang memvalidasi isi file-nya.
    private val pickObj =
        registerForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
            pickerOpen = false
            if (uris.isEmpty()) {
                writeMarker("impor-batal.txt", "batal")
            } else {
                ioExecutor.execute { copyPickedFiles(uris) }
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

    override fun onResume() {
        super.onResume()
        handler.removeCallbacks(pollRequest)
        handler.post(pollRequest)
    }

    override fun onPause() {
        handler.removeCallbacks(pollRequest)
        super.onPause()
    }

    override fun onDestroy() {
        handler.removeCallbacks(pollRequest)
        ioExecutor.shutdownNow()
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

    private fun copyPickedFiles(uris: List<Uri>) {
        try {
            val dir = bridgeDir()
            val textureDir = File(dir, "tekstur").apply {
                deleteRecursively()
                mkdirs()
            }
            var objName = ""
            val textureNames = mutableListOf<String>()
            for (uri in uris) {
                val name = displayName(uri)
                val lower = name.lowercase()
                val isImage = lower.endsWith(".png") || lower.endsWith(".jpg") ||
                    lower.endsWith(".jpeg")
                when {
                    isImage -> {
                        val safe = safeFileName(name)
                        copyTo(uri, File(textureDir, safe))
                        textureNames.add(safe)
                    }
                    objName.isEmpty() -> {
                        copyTo(uri, File(dir, "impor-terpilih.obj"))
                        objName = name
                    }
                    // File non-gambar kedua dan seterusnya diabaikan:
                    // satu impor = satu OBJ + tekstur pendampingnya.
                }
            }
            // Manifest ditulis terakhir: itu penanda "selesai" untuk Rust.
            val manifest = (listOf(objName) + textureNames).joinToString("\n")
            writeMarker("impor-terpilih.nama", manifest)
        } catch (_: Exception) {
            writeMarker("impor-batal.txt", "gagal")
        }
    }

    private fun copyTo(uri: Uri, target: File) {
        val tmp = File(target.parentFile, target.name + ".tmp")
        val input = contentResolver.openInputStream(uri)
            ?: throw IllegalStateException("stream kosong")
        try {
            var total = 0L
            val buf = ByteArray(16 * 1024)
            input.use { stream ->
                tmp.outputStream().use { output ->
                    while (true) {
                        val read = stream.read(buf)
                        if (read <= 0) break
                        total += read
                        if (total > MAX_IMPORT_FILE_BYTES) {
                            throw IllegalStateException("file melebihi batas ukuran impor")
                        }
                        output.write(buf, 0, read)
                    }
                }
            }
        } catch (e: Exception) {
            tmp.delete()
            throw e
        }
        if (target.exists()) target.delete()
        if (!tmp.renameTo(target)) {
            tmp.copyTo(target, overwrite = true)
            tmp.delete()
        }
    }

    /** Nama file aman untuk folder jembatan: tanpa pemisah path. */
    private fun safeFileName(name: String): String {
        val base = name.substringAfterLast('/').substringAfterLast('\\')
        val cleaned = base.replace(Regex("[^A-Za-z0-9._-]"), "_")
        return cleaned.ifEmpty { "tekstur.png" }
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
        private const val MAX_IMPORT_FILE_BYTES = 64L * 1024 * 1024

        init {
            System.loadLibrary("taliat3d_app")
        }
    }
}
