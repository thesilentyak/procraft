package io.github.artcraftandroid.procraft.generation

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.canvas.CanvasViewModel
import io.github.artcraftandroid.procraft.canvas.Panel
import io.github.artcraftandroid.procraft.canvas.SelectionKind
import io.github.artcraftandroid.procraft.core.Generation
import io.github.artcraftandroid.procraft.ui.Pc
import io.github.artcraftandroid.procraft.ui.PcIcons
import kotlinx.coroutines.delay

/**
 * The AI panel's MASK & BOX part, and the box over the canvas (docs/generation/12-mask-design.md):
 * the mask is the selection, painted with the selection tool's Mask; the box is what the model is
 * given, Auto unless set by dragging it.
 */
internal object GenerationMask {
    /** The box is being set: the panel tucked away, the box's handles and bar shown. */
    var boxEditing by mutableStateOf(false)

    private val RowFill get() = if (Pc.light) Color(0xFFD8D8D8) else Color(0x0DFFFFFF)
    private val Dim get() = Pc.TextDim
    private val Ink get() = Pc.Text
    private val BoxInk = Color(0xFFFFFFFF)
    private val BoxShade = Color(0x99000000)
    private val Handle = Color(0xFF3B82F6)
    private val Bar = Color(0xEE262626)

    /** Mask (or, with one, Edit mask, Invert and Clear). */
    @Composable
    fun MaskRow(vm: CanvasViewModel) {
        val has = vm.hasSelection
        Row(Modifier.padding(horizontal = 16.dp).fillMaxWidth().height(40.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            if (!has) {
                Choice(Modifier.weight(1f), "Mask · paint what changes", brush = true) { vm.openMask() }
            } else {
                Choice(Modifier.weight(1.3f), "Edit mask", brush = true) { vm.openMask() }
                Choice(Modifier.weight(1f), "Invert") { vm.invertSelection() }
                Choice(Modifier.weight(1f), "Clear") { vm.clearSelection() }
            }
        }
    }

    /** Box: Auto or Set…, and its size. */
    @Composable
    fun BoxRow(vm: CanvasViewModel, g: Generation) {
        val s = vm.session ?: return
        val tick by ticking()
        val box = remember(tick, vm.hasSelection, Workflows.chosen) { g.generationBox(s, Workflows.chosen) }
        Row(Modifier.padding(start = 16.dp, end = 16.dp, top = 6.dp).fillMaxWidth().height(40.dp).clip(RoundedCornerShape(12.dp)).background(RowFill).padding(3.dp)) {
            for ((auto, words) in listOf(true to "Auto", false to "Set…")) {
                val on = box.auto == auto
                Box(
                    Modifier.weight(1f).height(34.dp).clip(RoundedCornerShape(9.dp)).background(if (on) Pc.Accent else Color.Transparent).tap {
                        if (auto) g.autoGenerationBox(s)
                        else {
                            boxEditing = true
                            if (vm.panel == Panel.GENERATE) vm.toggle(Panel.GENERATE)
                        }
                    },
                    contentAlignment = Alignment.Center,
                ) { Text(words, color = if (on) Color.White else Dim, fontSize = 14.sp, fontWeight = FontWeight.Medium) }
            }
        }
        val what = if (box.auto && !vm.hasSelection) "the whole picture" else "${box.width} × ${box.height}"
        Text("The model sees $what", color = Dim, fontSize = 12.sp, modifier = Modifier.padding(start = 20.dp, end = 20.dp, top = 4.dp))
    }

    /** A tap on the canvas while the box is set: it's done (the panel opens again). */
    var finishing by mutableStateOf(false)

    /**
     * The box over the canvas while the AI panel is open (unless it's simply the whole picture),
     * with its handles and bar while it's set. Only the handles take touches: fingers still move,
     * zoom and turn the canvas, and a tap on it is Done.
     */
    @Composable
    fun Overlay(vm: CanvasViewModel, g: Generation) {
        val s = vm.session ?: return
        if (finishing) {
            androidx.compose.runtime.LaunchedEffect(Unit) {
                finishing = false
                boxEditing = false
                if (vm.panel != Panel.GENERATE) vm.toggle(Panel.GENERATE)
            }
        }
        if (vm.panel != Panel.GENERATE && !boxEditing) return
        val tick by ticking()
        var edits by remember { mutableIntStateOf(0) }
        // the box's corners (canvas pixels) as a drag on a handle began
        var dragFrom by remember { mutableStateOf<List<Offset>?>(null) }
        val box = remember(tick, edits, vm.hasSelection, Workflows.chosen) { g.generationBox(s, Workflows.chosen) }
        val editing = boxEditing
        val info = remember(tick) { s.info() }
        val whole = box.x == 0u && box.y == 0u && box.width == info.width && box.height == info.height
        if (!editing && box.auto && whole) return
        val canvasCorners = listOf(
            Offset(box.x.toFloat(), box.y.toFloat()),
            Offset((box.x + box.width).toFloat(), box.y.toFloat()),
            Offset((box.x + box.width).toFloat(), (box.y + box.height).toFloat()),
            Offset(box.x.toFloat(), (box.y + box.height).toFloat()),
        )
        val corners = canvasCorners.map { vm.canvasToWindow(it) }
        Box(Modifier.fillMaxSize()) {
            Canvas(Modifier.fillMaxSize()) {
                val edge = Path().apply {
                    moveTo(corners[0].x, corners[0].y)
                    for (c in corners.drop(1)) lineTo(c.x, c.y)
                    close()
                }
                val dash = 6.dp.toPx()
                val width = 1.5.dp.toPx()
                drawPath(edge, BoxShade, style = Stroke(width, pathEffect = PathEffect.dashPathEffect(floatArrayOf(dash, dash), dash)))
                drawPath(edge, BoxInk, style = Stroke(width, pathEffect = PathEffect.dashPathEffect(floatArrayOf(dash, dash), 0f)))
            }
            if (editing) {
                // a corner sizes it (the opposite one staying); the middle grip moves it; each from
                // the box as it was when the drag began
                for (i in 0..3) {
                    Grip(corners[i], s, onStart = { dragFrom = canvasCorners }) { _, finger ->
                        val p = vm.windowToCanvas(finger) ?: return@Grip
                        val opposite = (dragFrom ?: canvasCorners)[(i + 2) % 4]
                        val (l, r) = minOf(p.x, opposite.x) to maxOf(p.x, opposite.x)
                        val (t, b) = minOf(p.y, opposite.y) to maxOf(p.y, opposite.y)
                        g.setGenerationBox(s, l, t, r - l, b - t)
                        edits++
                    }
                }
                val middle = Offset((corners[0].x + corners[2].x) / 2f, (corners[0].y + corners[2].y) / 2f)
                Grip(middle, s, move = true, onStart = { dragFrom = canvasCorners }) { began, finger ->
                    val was = dragFrom ?: return@Grip
                    val from = vm.windowToCanvas(began) ?: return@Grip
                    val to = vm.windowToCanvas(finger) ?: return@Grip
                    g.setGenerationBox(s, was[0].x + to.x - from.x, was[0].y + to.y - from.y, was[2].x - was[0].x, was[2].y - was[0].y)
                    edits++
                }
                Row(
                    Modifier.align(Alignment.BottomCenter).padding(bottom = 40.dp).clip(RoundedCornerShape(16.dp)).background(Bar).padding(6.dp),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    BarButton("Whole picture") {
                        g.setGenerationBox(s, 0f, 0f, info.width.toFloat(), info.height.toFloat())
                        edits++
                    }
                    BarButton("Auto") {
                        g.autoGenerationBox(s)
                        edits++
                    }
                    BarButton("Done", strong = true) { finishing = true }
                }
                Text(
                    "Drag a corner to size it, the middle to move it; two fingers move the canvas",
                    color = Color.White,
                    fontSize = 13.sp,
                    modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 108.dp).clip(RoundedCornerShape(10.dp)).background(Bar).padding(horizontal = 12.dp, vertical = 6.dp),
                )
            }
        }
    }

    /**
     * A handle at [at] (window pixels), 48 dp to touch: dragged, it tells where it was taken hold
     * of and where the finger is now (window pixels). [move] draws it as the middle's grip.
     */
    @Composable
    private fun Grip(at: Offset, key: Any, move: Boolean = false, onStart: () -> Unit, dragged: (Offset, Offset) -> Unit) {
        val reach = 24.dp
        val density = androidx.compose.ui.platform.LocalDensity.current
        val half = with(density) { reach.toPx() }
        // the newest place and callbacks, for the drag going on (its handler is made once)
        val place by androidx.compose.runtime.rememberUpdatedState(at)
        val begin by androidx.compose.runtime.rememberUpdatedState(onStart)
        val told by androidx.compose.runtime.rememberUpdatedState(dragged)
        // where it was taken hold of, and where the finger is, carried from there as it moves
        var began by remember { mutableStateOf(Offset.Zero) }
        var held by remember { mutableStateOf(Offset.Zero) }
        Box(
            Modifier
                .offset { androidx.compose.ui.unit.IntOffset((at.x - half).toInt(), (at.y - half).toInt()) }
                .size(reach * 2)
                .pointerInput(key, move) {
                    detectDragGestures(
                        onDragStart = {
                            began = place
                            held = place
                            begin()
                        },
                        onDrag = { change, amount ->
                            change.consume()
                            held += amount
                            told(began, held)
                        },
                    )
                },
            contentAlignment = Alignment.Center,
        ) {
            Canvas(Modifier.size(if (move) 26.dp else 20.dp)) {
                drawCircle(Color.White, size.minDimension / 2f)
                drawCircle(Handle, size.minDimension / 2f - 2.dp.toPx())
                if (move) {
                    val r = size.minDimension / 4f
                    val c = center
                    drawLine(Color.White, Offset(c.x - r, c.y), Offset(c.x + r, c.y), 2.dp.toPx())
                    drawLine(Color.White, Offset(c.x, c.y - r), Offset(c.x, c.y + r), 2.dp.toPx())
                }
            }
        }
    }

    /** A counter going up four times a second: the mask may change without telling. */
    @Composable
    private fun ticking() = produceState(0) {
        while (true) {
            delay(250)
            value++
        }
    }

    @Composable
    private fun Choice(modifier: Modifier, words: String, brush: Boolean = false, onClick: () -> Unit) {
        Row(
            modifier.height(40.dp).clip(RoundedCornerShape(12.dp)).background(RowFill).tap(onClick = onClick).padding(horizontal = 10.dp),
            horizontalArrangement = Arrangement.Center,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (brush) {
                Icon(PcIcons.Brush, null, tint = Pc.Accent, modifier = Modifier.width(26.dp).height(26.dp))
                Spacer(Modifier.width(4.dp))
            }
            Text(words, color = Ink, fontSize = 14.sp, maxLines = 1)
        }
    }

    @Composable
    private fun BarButton(words: String, strong: Boolean = false, onClick: () -> Unit) {
        Box(
            Modifier.height(44.dp).clip(RoundedCornerShape(12.dp)).background(if (strong) Pc.Accent else Color(0x22FFFFFF)).tap(onClick = onClick).padding(horizontal = 18.dp),
            contentAlignment = Alignment.Center,
        ) { Text(words, color = Color.White, fontSize = 15.sp, fontWeight = if (strong) FontWeight.SemiBold else FontWeight.Medium) }
    }

    private fun Modifier.tap(enabled: Boolean = true, onClick: () -> Unit): Modifier = composed {
        clickable(remember { MutableInteractionSource() }, indication = null, enabled = enabled, onClick = onClick)
    }
}
