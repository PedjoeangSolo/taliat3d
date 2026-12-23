package com.pedjoeangsolo.taliat3d.spike

import android.app.Activity
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.os.Bundle
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.widget.ArrayAdapter
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.TextView

/**
 * Spike kulit Kotlin: panel native sederhana di atas inti Rust.
 *
 * Viewport masih PLACEHOLDER (SurfaceView berwarna + teks status);
 * wgpu menggambar ke surface ini adalah fase berikutnya
 * (docs/arsitektur-kotlin.md). Yang dibuktikan di sini: tombol Kotlin
 * benar-benar mengubah scene Rust lewat JNI dan daftar objek/status
 * vertex membacanya kembali.
 */
class MainActivity : Activity() {

    private var handle: Long = 0
    private lateinit var status: TextView
    private lateinit var objectList: ListView
    private lateinit var viewport: SurfaceView
    private var statusLine: String = "Spike Kotlin + inti Rust"

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        handle = NativeBridge.nativeCreate()

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
        }

        viewport = SurfaceView(this)
        viewport.holder.addCallback(object : SurfaceHolder.Callback {
            override fun surfaceCreated(holder: SurfaceHolder) = drawPlaceholder()
            override fun surfaceChanged(h: SurfaceHolder, f: Int, w: Int, ht: Int) =
                drawPlaceholder()
            override fun surfaceDestroyed(holder: SurfaceHolder) {}
        })
        root.addView(
            viewport,
            LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f,
            ),
        )

        status = TextView(this).apply { textSize = 16f }
        root.addView(status)

        val buttons = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
        }
        buttons.addView(button("+ Sphere") {
            report(NativeBridge.nativeAddPrimitive(handle, "sphere"))
        })
        buttons.addView(button("+ Karakter") {
            val added = NativeBridge.nativeAddCharacter(handle)
            statusLine = "Template karakter: +$added objek"
            refresh()
        })
        buttons.addView(button("Subdivide") {
            val n = NativeBridge.nativeSubdivide(handle)
            statusLine = if (n >= 0) "Subdivide: $n vertex" else "Subdivide ditolak"
            refresh()
        })
        buttons.addView(button("Remesh") {
            val n = NativeBridge.nativeRemesh(handle)
            statusLine = if (n >= 0) "Remesh: $n vertex" else "Remesh ditolak"
            refresh()
        })
        root.addView(buttons)

        objectList = ListView(this)
        objectList.setOnItemClickListener { _, _, position, _ ->
            if (NativeBridge.nativeSetActive(handle, position)) {
                statusLine = "Objek aktif: ${position + 1}"
            }
            refresh()
        }
        root.addView(
            objectList,
            LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f,
            ),
        )

        setContentView(root)
        refresh()
    }

    override fun onDestroy() {
        if (handle != 0L) {
            NativeBridge.nativeDestroy(handle)
            handle = 0
        }
        super.onDestroy()
    }

    private fun button(label: String, onClick: () -> Unit): Button =
        Button(this).apply {
            text = label
            layoutParams = LinearLayout.LayoutParams(
                0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f,
            )
            setOnClickListener { onClick() }
        }

    private fun report(result: String) {
        statusLine = if (result == "OK") "OK" else result
        refresh()
    }

    /** Baca ringkasan scene dari Rust (satu panggilan ber-batch). */
    private fun refresh() {
        if (handle == 0L) return
        val rows = NativeBridge.nativeObjectsText(handle)
            .lines()
            .filter { it.isNotBlank() }
            .map { line ->
                val parts = line.split("\t")
                val marker = if (parts.getOrNull(2) == "1") "● " else "○ "
                "$marker${parts[0]} — ${parts.getOrNull(1) ?: "?"} vertex"
            }
        objectList.adapter = ArrayAdapter(
            this, android.R.layout.simple_list_item_1, rows,
        )
        status.text =
            "$statusLine\n${rows.size} objek, " +
                "${NativeBridge.nativeTotalVertices(handle)} vertex total"
        drawPlaceholder()
    }

    private fun drawPlaceholder() {
        val holder = viewport.holder
        var canvas: Canvas? = null
        try {
            canvas = holder.lockCanvas() ?: return
            canvas.drawColor(Color.rgb(35, 35, 35))
            val paint = Paint().apply {
                color = Color.rgb(232, 145, 90) // tanah liat
                textSize = 42f
                isAntiAlias = true
            }
            canvas.drawText("Viewport wgpu menyusul", 40f, 90f, paint)
            paint.textSize = 34f
            paint.color = Color.WHITE
            canvas.drawText(statusLine, 40f, 150f, paint)
        } finally {
            if (canvas != null) holder.unlockCanvasAndPost(canvas)
        }
    }
}
