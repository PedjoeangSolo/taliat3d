package com.pedjoeangsolo.taliat3d.spike

import android.app.Activity
import android.os.Bundle
import android.view.MotionEvent
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.widget.ArrayAdapter
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.TextView
import kotlin.math.hypot

/**
 * Spike kulit Kotlin: panel native sederhana di atas inti Rust + viewport wgpu.
 *
 * SurfaceView menyerahkan android.view.Surface ke Rust (crates/ffi) lewat JNI;
 * Rust menggambar scene 3D langsung dengan wgpu, dan sentuhan 1/2 jari
 * memutar/zoom kamera orbit.
 */
class MainActivity : Activity() {

    private var handle: Long = 0
    private var surfaceAttached = false
    private lateinit var status: TextView
    private lateinit var objectList: ListView
    private lateinit var viewport: SurfaceView
    private var statusLine: String = "Kotlin + wgpu siap"

    private var lastX = 0f
    private var lastY = 0f
    private var lastPinchDist = 0f
    private var sculptMode = false
    private var activeBrush = "draw"
    private var symmetryX = true
    private var strokeStarted = false
    private lateinit var modeBtn: Button
    private lateinit var brushBtn: Button
    private lateinit var symBtn: Button

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        handle = NativeBridge.nativeCreate()

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
        }

        viewport = SurfaceView(this)
        viewport.holder.addCallback(object : SurfaceHolder.Callback {
            override fun surfaceCreated(holder: SurfaceHolder) {
                attachSurface(holder, viewport.width.coerceAtLeast(1), viewport.height.coerceAtLeast(1))
            }

            override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
                if (!surfaceAttached) {
                    attachSurface(holder, width, height)
                } else {
                    NativeBridge.nativeResizeSurface(handle, width, height)
                    renderFrame()
                }
            }

            override fun surfaceDestroyed(holder: SurfaceHolder) {
                surfaceAttached = false
                if (handle != 0L) {
                    NativeBridge.nativeDetachSurface(handle)
                }
            }
        })
        viewport.setOnTouchListener { _, event -> handleTouch(event) }
        root.addView(
            viewport,
            LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, 0, 1.6f,
            ),
        )

        status = TextView(this).apply { textSize = 15f }
        root.addView(status)

        val row1 = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        row1.addView(button("+ Sphere") {
            report(NativeBridge.nativeAddPrimitive(handle, "sphere"))
        })
        row1.addView(button("+ Karakter") {
            val added = NativeBridge.nativeAddCharacter(handle)
            statusLine = "Template karakter: +$added objek"
            refresh()
        })
        row1.addView(button("Subdivide") {
            val n = NativeBridge.nativeSubdivide(handle)
            statusLine = if (n >= 0) "Subdivide: $n vertex" else "Subdivide ditolak"
            refresh()
        })
        row1.addView(button("Remesh") {
            val n = NativeBridge.nativeRemesh(handle)
            statusLine = if (n >= 0) "Remesh: $n vertex" else "Remesh ditolak"
            refresh()
        })
        root.addView(row1)

        val row2 = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        modeBtn = button("Mode: Orbit") {
            sculptMode = !sculptMode
            modeBtn.text = if (sculptMode) "Mode: Sculpt" else "Mode: Orbit"
            statusLine = if (sculptMode) "Sculpt ($activeBrush)" else "Orbit 1 jari"
            refresh()
        }
        val brushes = listOf("draw", "smooth", "inflate", "crease")
        brushBtn = button("Brush: draw") {
            val next = (brushes.indexOf(activeBrush) + 1) % brushes.size
            activeBrush = brushes[next]
            brushBtn.text = "Brush: $activeBrush"
            statusLine = "Brush: $activeBrush"
            refresh()
        }
        symBtn = button("Sym X: ON") {
            symmetryX = !symmetryX
            symBtn.text = if (symmetryX) "Sym X: ON" else "Sym X: OFF"
        }
        row2.addView(modeBtn)
        row2.addView(brushBtn)
        row2.addView(symBtn)
        root.addView(row2)

        val row3 = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        row3.addView(button("Duplikat") {
            statusLine = if (NativeBridge.nativeDuplicate(handle)) "Duplikat OK" else "Duplikat gagal"
            refresh()
        })
        row3.addView(button("Hapus") {
            statusLine = if (NativeBridge.nativeDelete(handle)) "Objek dihapus" else "Objek terakhir"
            refresh()
        })
        row3.addView(button("Undo") {
            statusLine = if (NativeBridge.nativeUndo(handle)) "Undo" else "Tidak ada undo"
            refresh()
        })
        row3.addView(button("Redo") {
            statusLine = if (NativeBridge.nativeRedo(handle)) "Redo" else "Tidak ada redo"
            refresh()
        })
        root.addView(row3)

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
        surfaceAttached = false
        if (handle != 0L) {
            NativeBridge.nativeDetachSurface(handle)
            NativeBridge.nativeDestroy(handle)
            handle = 0
        }
        super.onDestroy()
    }

    private fun attachSurface(holder: SurfaceHolder, width: Int, height: Int) {
        if (handle == 0L) return
        val res = NativeBridge.nativeAttachSurface(
            handle,
            holder.surface,
            width.coerceAtLeast(1),
            height.coerceAtLeast(1),
        )
        surfaceAttached = (res == "OK")
        if (!surfaceAttached) {
            statusLine = "wgpu gagal: $res"
            refresh()
        } else {
            renderFrame()
        }
    }

    private fun handleTouch(event: MotionEvent): Boolean {
        if (handle == 0L || !surfaceAttached) return false
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                lastX = event.x
                lastY = event.y
                lastPinchDist = 0f
                strokeStarted = false
                if (sculptMode) {
                    applySculpt(event.x, event.y)
                }
            }
            MotionEvent.ACTION_POINTER_DOWN -> {
                if (event.pointerCount >= 2) {
                    lastPinchDist = pinchDistance(event)
                }
            }
            MotionEvent.ACTION_MOVE -> {
                if (event.pointerCount >= 2) {
                    val dist = pinchDistance(event)
                    if (lastPinchDist > 1f && dist > 1f) {
                        NativeBridge.nativeZoom(handle, dist / lastPinchDist)
                        renderFrame()
                    }
                    lastPinchDist = dist
                } else {
                    val dx = event.x - lastX
                    val dy = event.y - lastY
                    lastX = event.x
                    lastY = event.y
                    if (lastPinchDist == 0f) {
                        if (sculptMode) {
                            applySculpt(event.x, event.y)
                        } else {
                            NativeBridge.nativeOrbit(handle, dx, dy)
                            renderFrame()
                        }
                    }
                }
            }
            MotionEvent.ACTION_POINTER_UP, MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                lastPinchDist = 0f
                strokeStarted = false
                if (event.pointerCount == 2) {
                    val remaining = if (event.actionIndex == 0) 1 else 0
                    lastX = event.getX(remaining)
                    lastY = event.getY(remaining)
                }
            }
        }
        return true
    }

    private fun applySculpt(x: Float, y: Float) {
        val hit = NativeBridge.nativeSculptAt(
            handle,
            x,
            y,
            viewport.width.coerceAtLeast(1),
            viewport.height.coerceAtLeast(1),
            activeBrush,
            0.45f,
            0.12f,
            symmetryX,
            !strokeStarted,
        )
        if (hit) {
            strokeStarted = true
            renderFrame()
        }
    }

    private fun pinchDistance(event: MotionEvent): Float =
        hypot(event.getX(1) - event.getX(0), event.getY(1) - event.getY(0))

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

    private fun renderFrame() {
        if (handle != 0L && surfaceAttached) {
            NativeBridge.nativeRender(handle)
        }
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
        renderFrame()
    }
}
