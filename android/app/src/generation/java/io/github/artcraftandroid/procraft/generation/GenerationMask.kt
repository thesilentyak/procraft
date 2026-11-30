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
import androidx.compose.foundation.layout.padding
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

    /** The box over the canvas while the AI panel is open, with its handles and bar while it's set. */
    @Composable
    fun Overlay(vm: CanvasViewModel, g: Generation) {
        val s = vm.session ?: return
        if (vm.panel != Panel.GENERATE && !boxEditing) return
        val tick by ticking()
        var edits by remember { mutableIntStateOf(0) }
        val box = remember(tick, edits, vm.hasSelection, Workflows.chosen) { g.generationBox(s, Workflows.chosen) }
        val editing = boxEditing
        // a drag: from a corner it resizes (the other corner stays), inside it moves, elsewhere it
        // draws a new box
        val drag = Modifier.pointerInput(s) {
            var grab = 0
            var from = Offset.Zero
            var start = floatArrayOf(0f, 0f, 0f, 0f)
            detectDragGestures(
                onDragStart = { at ->
                    val b = g.generationBox(s, Workflows.chosen)
                    start = floatArrayOf(b.x.toFloat(), b.y.toFloat(), (b.x + b.width).toFloat(), (b.y + b.height).toFloat())
                    val corners = listOf(Offset(start[0], start[1]), Offset(start[2], start[1]), Offset(start[2], start[3]), Offset(start[0], start[3]))
                    val reach = 28.dp.toPx()
                    val near = corners.indexOfFirst { (vm.canvasToWindow(it) - at).getDistance() <= reach }
                    from = vm.windowToCanvas(at) ?: Offset.Zero
                    grab = when {
                        near >= 0 -> near + 1
                        from.x in start[0]..start[2] && from.y in start[1]..start[3] -> 5
                        else -> 6
                    }
                },
                onDrag = { change, _ ->
                    change.consume()
                    val now = vm.windowToCanvas(change.position) ?: return@detectDragGestures
                    val dx = now.x - from.x
                    val dy = now.y - from.y
                    var (x0, y0, x1, y1) = start.toList()
                    when (grab) {
                        1 -> { x0 += dx; y0 += dy }
                        2 -> { x1 += dx; y0 += dy }
                        3 -> { x1 += dx; y1 += dy }
                        4 -> { x0 += dx; y1 += dy }
                        5 -> { x0 += dx; x1 += dx; y0 += dy; y1 += dy }
                        else -> { x0 = from.x; y0 = from.y; x1 = now.x; y1 = now.y }
                    }
                    val (left, right) = minOf(x0, x1) to maxOf(x0, x1)
                    val (top, bottom) = minOf(y0, y1) to maxOf(y0, y1)
                    g.setGenerationBox(s, left, top, right - left, bottom - top)
                    edits++
                },
            )
        }
        Box(Modifier.fillMaxSize()) {
            Canvas(Modifier.fillMaxSize().then(if (editing) drag else Modifier)) {
                val corners = listOf(
                    Offset(box.x.toFloat(), box.y.toFloat()),
                    Offset((box.x + box.width).toFloat(), box.y.toFloat()),
                    Offset((box.x + box.width).toFloat(), (box.y + box.height).toFloat()),
                    Offset(box.x.toFloat(), (box.y + box.height).toFloat()),
                ).map { vm.canvasToWindow(it) }
                val edge = Path().apply {
                    moveTo(corners[0].x, corners[0].y)
                    for (c in corners.drop(1)) lineTo(c.x, c.y)
                    close()
                }
                val dash = 6.dp.toPx()
                val width = 1.5.dp.toPx()
                drawPath(edge, BoxShade, style = Stroke(width, pathEffect = PathEffect.dashPathEffect(floatArrayOf(dash, dash), dash)))
                drawPath(edge, BoxInk, style = Stroke(width, pathEffect = PathEffect.dashPathEffect(floatArrayOf(dash, dash), 0f)))
                if (editing) {
                    for (c in corners) {
                        drawCircle(Color.White, 9.dp.toPx(), c)
                        drawCircle(Handle, 7.dp.toPx(), c)
                    }
                }
            }
            if (editing) {
                Row(
                    Modifier.align(Alignment.BottomCenter).padding(bottom = 40.dp).clip(RoundedCornerShape(16.dp)).background(Bar).padding(6.dp),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    BarButton("Whole picture") {
                        val (w, h) = s.info().let { it.width.toFloat() to it.height.toFloat() }
                        g.setGenerationBox(s, 0f, 0f, w, h)
                        edits++
                    }
                    BarButton("Auto") {
                        g.autoGenerationBox(s)
                        edits++
                    }
                    BarButton("Done", strong = true) {
                        boxEditing = false
                        if (vm.panel != Panel.GENERATE) vm.toggle(Panel.GENERATE)
                    }
                }
                Text(
                    "Drag a corner to size it, inside to move it, or draw a new one",
                    color = Color.White,
                    fontSize = 13.sp,
                    modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 108.dp).clip(RoundedCornerShape(10.dp)).background(Bar).padding(horizontal = 12.dp, vertical = 6.dp),
                )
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
