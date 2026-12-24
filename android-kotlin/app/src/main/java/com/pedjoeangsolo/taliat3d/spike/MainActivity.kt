package com.pedjoeangsolo.taliat3d.spike

import android.app.Activity
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.os.Bundle
import android.view.Gravity
import android.view.MotionEvent
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup
import android.widget.ArrayAdapter
import android.widget.Button
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.SeekBar
import android.widget.TextView
import kotlin.math.hypot

/**
 * Kulit Kotlin native di atas inti Rust + viewport wgpu (crates/ffi).
 *
 * Fitur UX: tema gelap, target sentuh >=44dp, bar gulir horizontal,
 * panel bawah lipat (viewport bisa penuh), slider ukuran/kekuatan brush,
 * swatch warna cepat, 2-jari pan + pinch zoom, dan insets layar aman.
 */
class MainActivity : Activity() {

    private var handle: Long = 0
    private var surfaceAttached = false
    private lateinit var status: TextView
    private lateinit var objectList: ListView
    private lateinit var viewport: SurfaceView
    private lateinit var bottomPanel: LinearLayout
    private lateinit var panelToggleBtn: Button
    private lateinit var modeBtn: Button
    private lateinit var brushBtn: Button
    private lateinit var symBtn: Button
    private lateinit var radiusLabel: TextView
    private lateinit var strengthLabel: TextView
    private lateinit var sculptSliders: LinearLayout

    private var statusLine: String = "Siap — 1 jari orbit, 2 jari pan/zoom"
    private var panelExpanded = true
    private var sculptMode = false
    private var activeBrush = "draw"
    private var symmetryX = true
    private var brushRadius = 0.45f
    private var brushStrength = 0.14f
    private var strokeStarted = false

    private var lastX = 0f
    private var lastY = 0f
    private var lastPinchDist = 0f
    private var lastMidX = 0f
    private var lastMidY = 0f
    private var wasPinching = false

    private val bgRoot = Color.rgb(22, 22, 26)
    private val bgPanel = Color.rgb(32, 32, 38)
    private val bgButton = Color.rgb(48, 48, 56)
    private val bgAccent = Color.rgb(224, 130, 72)
    private val textPrimary = Color.rgb(240, 240, 244)
    private val textMuted = Color.rgb(170, 172, 180)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        handle = NativeBridge.nativeCreate()

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(bgRoot)
            setOnApplyWindowInsetsListener { v, insets ->
                @Suppress("DEPRECATION")
                v.setPadding(
                    insets.systemWindowInsetLeft,
                    insets.systemWindowInsetTop,
                    insets.systemWindowInsetRight,
                    insets.systemWindowInsetBottom,
                )
                insets
            }
        }

        // Bar atas ringkas: mode, brush, symmetry, undo/redo, reset kamera, lipat panel.
        val topBar = HorizontalScrollView(this).apply {
            isHorizontalScrollBarEnabled = false
            setBackgroundColor(bgPanel)
        }
        val topRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(dp(6), dp(6), dp(6), dp(6))
        }
        modeBtn = chipButton("Orbit", active = false) {
            sculptMode = !sculptMode
            updateModeUi()
        }
        val brushes = listOf("draw", "smooth", "inflate", "crease", "flatten", "pinch", "clay")
        brushBtn = chipButton("Brush: draw") {
            activeBrush = brushes[(brushes.indexOf(activeBrush) + 1) % brushes.size]
            brushBtn.text = "Brush: $activeBrush"
            statusLine = "Brush: $activeBrush"
            refresh()
        }
        symBtn = chipButton("Sym X", active = true) {
            symmetryX = !symmetryX
            styleChip(symBtn, symmetryX)
            statusLine = if (symmetryX) "Symmetry X aktif" else "Symmetry X mati"
            refresh()
        }
        topRow.addView(modeBtn)
        topRow.addView(brushBtn)
        topRow.addView(symBtn)
        topRow.addView(chipButton("Undo") {
            statusLine = if (NativeBridge.nativeUndo(handle)) "Undo" else "Tidak ada undo"
            refresh()
        })
        topRow.addView(chipButton("Redo") {
            statusLine = if (NativeBridge.nativeRedo(handle)) "Redo" else "Tidak ada redo"
            refresh()
        })
        topRow.addView(chipButton("Reset Cam") {
            NativeBridge.nativeResetCamera(handle)
            statusLine = "Kamera direset"
            refresh()
        })
        panelToggleBtn = chipButton("Sembunyi") {
            panelExpanded = !panelExpanded
            bottomPanel.visibility = if (panelExpanded) View.VISIBLE else View.GONE
            panelToggleBtn.text = if (panelExpanded) "Sembunyi" else "Panel"
        }
        topRow.addView(panelToggleBtn)
        topBar.addView(topRow)
        root.addView(topBar)

        // Viewport 3D wgpu.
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
                LinearLayout.LayoutParams.MATCH_PARENT, 0, 1.8f,
            ),
        )

        // Baris status tipis.
        status = TextView(this).apply {
            textSize = 13f
            setTextColor(textMuted)
            setBackgroundColor(bgPanel)
            setPadding(dp(10), dp(4), dp(10), dp(4))
        }
        root.addView(status)

        // Panel bawah yang bisa dilipat.
        bottomPanel = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(bgPanel)
            setPadding(dp(6), dp(2), dp(6), dp(6))
        }

        // Slider brush (tampil saat mode Sculpt aktif).
        sculptSliders = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE
        }
        radiusLabel = TextView(this).apply {
            textSize = 12f
            setTextColor(textPrimary)
            text = "Ukuran brush: %.2f".format(brushRadius)
        }
        val radiusSeek = SeekBar(this).apply {
            max = 135
            progress = ((brushRadius - 0.15f) * 100f).toInt().coerceIn(0, 135)
            setOnSeekBarChangeListener(simpleSeek { p ->
                brushRadius = 0.15f + p / 100f
                radiusLabel.text = "Ukuran brush: %.2f".format(brushRadius)
            })
        }
        strengthLabel = TextView(this).apply {
            textSize = 12f
            setTextColor(textPrimary)
            text = "Kekuatan brush: %.2f".format(brushStrength)
        }
        val strengthSeek = SeekBar(this).apply {
            max = 37
            progress = ((brushStrength - 0.03f) * 100f).toInt().coerceIn(0, 37)
            setOnSeekBarChangeListener(simpleSeek { p ->
                brushStrength = 0.03f + p / 100f
                strengthLabel.text = "Kekuatan brush: %.2f".format(brushStrength)
            })
        }
        sculptSliders.addView(radiusLabel)
        sculptSliders.addView(radiusSeek)
        sculptSliders.addView(strengthLabel)
        sculptSliders.addView(strengthSeek)
        bottomPanel.addView(sculptSliders)

        // Baris tambah primitive + operasi mesh.
        val addScroll = HorizontalScrollView(this).apply { isHorizontalScrollBarEnabled = false }
        val addRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        for ((label, kind) in listOf(
            "+ Sphere" to "sphere",
            "+ Cube" to "cube",
            "+ Cyl" to "cylinder",
            "+ Cone" to "cone",
            "+ Torus" to "torus",
        )) {
            addRow.addView(chipButton(label) {
                report(NativeBridge.nativeAddPrimitive(handle, kind))
            })
        }
        addRow.addView(chipButton("+ Karakter") {
            val added = NativeBridge.nativeAddCharacter(handle)
            statusLine = "Template karakter: +$added objek"
            refresh()
        })
        addScroll.addView(addRow)
        bottomPanel.addView(addScroll)

        val meshScroll = HorizontalScrollView(this).apply { isHorizontalScrollBarEnabled = false }
        val meshRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, dp(4), 0, dp(4))
        }
        meshRow.addView(chipButton("Detail+") {
            val n = NativeBridge.nativeSubdivide(handle)
            statusLine = if (n >= 0) "Detail+: $n vertex" else "Detail+ ditolak"
            refresh()
        })
        meshRow.addView(chipButton("Remesh") {
            val n = NativeBridge.nativeRemesh(handle)
            statusLine = if (n >= 0) "Remesh: $n vertex" else "Remesh ditolak"
            refresh()
        })
        meshRow.addView(chipButton("Duplikat") {
            statusLine = if (NativeBridge.nativeDuplicate(handle)) "Duplikat OK" else "Duplikat gagal"
            refresh()
        })
        meshRow.addView(chipButton("Hapus") {
            statusLine = if (NativeBridge.nativeDelete(handle)) "Objek dihapus" else "Objek terakhir"
            refresh()
        })
        // Swatch warna cepat.
        val swatches = listOf(
            Triple(0.85f, 0.55f, 0.35f), // Tanah liat
            Triple(0.45f, 0.65f, 0.85f), // Biru
            Triple(0.55f, 0.80f, 0.50f), // Hijau
            Triple(0.80f, 0.60f, 0.85f), // Ungu
            Triple(0.85f, 0.35f, 0.35f), // Merah
            Triple(0.75f, 0.75f, 0.75f), // Abu
        )
        for ((r, g, b) in swatches) {
            meshRow.addView(colorSwatch(r, g, b))
        }
        meshScroll.addView(meshRow)
        bottomPanel.addView(meshScroll)

        objectList = ListView(this).apply {
            setBackgroundColor(bgRoot)
            dividerHeight = dp(1)
        }
        objectList.setOnItemClickListener { _, _, position, _ ->
            if (NativeBridge.nativeSetActive(handle, position)) {
                statusLine = "Objek aktif: ${position + 1}"
            }
            refresh()
        }
        bottomPanel.addView(
            objectList,
            LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(130)),
        )

        root.addView(bottomPanel)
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

    private fun updateModeUi() {
        modeBtn.text = if (sculptMode) "Sculpt" else "Orbit"
        styleChip(modeBtn, sculptMode)
        sculptSliders.visibility = if (sculptMode) View.VISIBLE else View.GONE
        statusLine = if (sculptMode) {
            "Mode Sculpt ($activeBrush) — 1 jari sculpt, 2 jari pan/zoom"
        } else {
            "Mode Orbit — 1 jari orbit, 2 jari pan/zoom"
        }
        refresh()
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
                wasPinching = false
                strokeStarted = false
                if (sculptMode) {
                    applySculpt(event.x, event.y)
                }
            }
            MotionEvent.ACTION_POINTER_DOWN -> {
                if (event.pointerCount >= 2) {
                    wasPinching = true
                    strokeStarted = false
                    lastPinchDist = pinchDistance(event)
                    lastMidX = (event.getX(0) + event.getX(1)) * 0.5f
                    lastMidY = (event.getY(0) + event.getY(1)) * 0.5f
                }
            }
            MotionEvent.ACTION_MOVE -> {
                if (event.pointerCount >= 2) {
                    val dist = pinchDistance(event)
                    val midX = (event.getX(0) + event.getX(1)) * 0.5f
                    val midY = (event.getY(0) + event.getY(1)) * 0.5f
                    if (lastPinchDist > 1f && dist > 1f) {
                        NativeBridge.nativeZoom(handle, dist / lastPinchDist)
                        NativeBridge.nativePan(handle, midX - lastMidX, midY - lastMidY)
                        renderFrame()
                    }
                    lastPinchDist = dist
                    lastMidX = midX
                    lastMidY = midY
                } else {
                    val dx = event.x - lastX
                    val dy = event.y - lastY
                    lastX = event.x
                    lastY = event.y
                    if (!wasPinching) {
                        if (sculptMode) {
                            applySculpt(event.x, event.y)
                        } else {
                            NativeBridge.nativeOrbit(handle, dx, dy)
                            renderFrame()
                        }
                    }
                }
            }
            MotionEvent.ACTION_POINTER_UP -> {
                lastPinchDist = 0f
                strokeStarted = false
                if (event.pointerCount == 2) {
                    val remaining = if (event.actionIndex == 0) 1 else 0
                    lastX = event.getX(remaining)
                    lastY = event.getY(remaining)
                }
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                lastPinchDist = 0f
                wasPinching = false
                strokeStarted = false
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
            brushRadius,
            brushStrength,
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

    private fun dp(v: Int): Int = (v * resources.displayMetrics.density).toInt()

    private fun chipButton(label: String, active: Boolean = false, onClick: () -> Unit): Button =
        Button(this).apply {
            text = label
            isAllCaps = false
            textSize = 13f
            minHeight = dp(44)
            minimumHeight = dp(44)
            minWidth = dp(52)
            minimumWidth = dp(52)
            setPadding(dp(12), dp(6), dp(12), dp(6))
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply {
                setMargins(dp(3), 0, dp(3), 0)
            }
            styleChip(this, active)
            setOnClickListener { onClick() }
        }

    private fun styleChip(btn: Button, active: Boolean) {
        val bg = GradientDrawable().apply {
            cornerRadius = dp(8).toFloat()
            setColor(if (active) bgAccent else bgButton)
        }
        btn.background = bg
        btn.setTextColor(if (active) Color.rgb(20, 20, 22) else textPrimary)
    }

    private fun colorSwatch(r: Float, g: Float, b: Float): View =
        View(this).apply {
            layoutParams = LinearLayout.LayoutParams(dp(36), dp(36)).apply {
                gravity = Gravity.CENTER_VERTICAL
                setMargins(dp(4), 0, dp(4), 0)
            }
            background = GradientDrawable().apply {
                shape = GradientDrawable.OVAL
                setColor(Color.rgb((r * 255).toInt(), (g * 255).toInt(), (b * 255).toInt()))
                setStroke(dp(1), textMuted)
            }
            setOnClickListener {
                if (NativeBridge.nativeSetColor(handle, r, g, b)) {
                    statusLine = "Warna objek diperbarui"
                    refresh()
                }
            }
        }

    private fun simpleSeek(onChange: (Int) -> Unit): SeekBar.OnSeekBarChangeListener =
        object : SeekBar.OnSeekBarChangeListener {
            override fun onProgressChanged(seekBar: SeekBar?, progress: Int, fromUser: Boolean) {
                onChange(progress)
            }
            override fun onStartTrackingTouch(seekBar: SeekBar?) {}
            override fun onStopTrackingTouch(seekBar: SeekBar?) {}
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
        objectList.adapter = object : ArrayAdapter<String>(
            this, android.R.layout.simple_list_item_1, rows,
        ) {
            override fun getView(position: Int, convertView: View?, parent: ViewGroup): View {
                val view = super.getView(position, convertView, parent) as TextView
                view.setTextColor(textPrimary)
                view.textSize = 14f
                return view
            }
        }
        status.text =
            "$statusLine  •  ${rows.size} objek, ${NativeBridge.nativeTotalVertices(handle)} vertex"
        renderFrame()
    }
}
