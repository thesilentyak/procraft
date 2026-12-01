package io.github.artcraftandroid.procraft.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.canvas.CanvasViewModel
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.LayerInfo
import io.github.artcraftandroid.procraft.core.PuppetStep
import io.github.artcraftandroid.procraft.core.PuppetView

/**
 * Puppet mode (docs/pixel-art/08-puppet-design.md): a character split into parts, its joints, and
 * poses drawn into frames. What it shows is the core's [PuppetView], read again after each change.
 */
class PuppetState(private val vm: CanvasViewModel) {
    var view by mutableStateOf<PuppetView?>(null)
        private set

    /** The bar's popover open: what kind of part to make, what a part hangs from, its drawings. */
    var popover by mutableStateOf(Popover.NONE)

    enum class Popover { NONE, MAKE_PART, HANG, DRAWINGS }

    val open get() = view != null

    /** Read again (after any change, an undo too). */
    fun refresh() {
        view = vm.session?.puppetView()
        if (view == null) popover = Popover.NONE
    }

    private fun act(f: (CanvasSession) -> Unit) {
        val s = vm.session ?: return
        f(s)
        vm.refresh()
    }

    /** The layer menu's Make a Puppet or Open Puppet. */
    fun fromLayer(l: LayerInfo) {
        val s = vm.session ?: return
        val was = view
        vm.closePanels()
        if (s.puppetFromLayer(l.id) == null) {
            vm.showNotice("A puppet needs room for two more layers", warning = true)
        } else if (was == null && s.puppetView()?.step == PuppetStep.PARTS) {
            vm.showDone("Paint over a part with your finger, then Make a part")
        }
        vm.refresh()
    }

    /** Frame options' Edit Pose. */
    fun editPose() {
        vm.frameOptionsOpen = false
        vm.closePanels()
        act { it.editCurrentPose() }
    }

    fun close() {
        popover = Popover.NONE
        act { it.closePuppet() }
    }

    fun step(step: PuppetStep) {
        popover = Popover.NONE
        act { it.setPuppetStep(step) }
    }

    fun picking(on: Boolean) = act { it.setPuppetPicking(on) }

    fun makePart(kind: String) {
        popover = Popover.NONE
        act { if (!it.puppetMakePart(kind)) vm.showNotice("Pick a part of the picture first", warning = true) }
    }

    fun fillBehind() = act { it.puppetFillBehind() }

    fun addDrawing() {
        val part = view?.current ?: return
        act { it.puppetAddDrawing(part) }
        vm.showDone("Draw the new drawing; Pose swaps between them")
    }

    fun hang(parent: ULong?) {
        val part = view?.current ?: return
        popover = Popover.NONE
        act { it.puppetSetParent(part, parent) }
    }

    fun showDrawing(drawing: ULong) {
        val part = view?.current ?: return
        popover = Popover.NONE
        act { it.puppetSetDrawing(part, drawing) }
    }

    fun rest() = act { it.puppetRest() }

    fun mirror() = act { it.puppetMirror() }

    fun addFrame() = act {
        if (it.puppetAddFrame() == null) vm.showNotice("No room for another frame", warning = true) else vm.showDone("Pose added as a frame")
    }

    fun replaceFrame() = act { if (it.puppetReplaceFrame()) vm.showDone("Frame redrawn") }

    fun choose(part: ULong) = act { it.setPuppetCurrent(part) }
}

private val PuppetButtonRoomy = 83.dp
private val PuppetIcon = 44.dp
private val PuppetPill = 393.dp
private const val PUPPET_BUTTONS = 6

private val Kinds = listOf("Head", "Body", "Arm", "Hand", "Leg", "Foot", "Tail", "Other")

/** Puppet mode's floating bar: its three steps, and what each does; Done closes it. */
@Composable
fun PuppetBar(vm: CanvasViewModel) {
    val p = vm.puppet
    val v = p.view ?: return
    if (vm.selecting || vm.barsHidden) return
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val layout = toolbarLayout(maxWidth, PUPPET_BUTTONS, PuppetButtonRoomy, PuppetIcon, PuppetPill)
        PuppetPopover(vm, v, layout, maxWidth, maxHeight)
        FloatingToolbar(
            layout,
            onBackground = { p.popover = PuppetState.Popover.NONE },
            modifier = Modifier.align(Alignment.BottomCenter),
            segments = {
                Segment(PcIcons.Selection, "Parts", v.step == PuppetStep.PARTS, iconSize = 30.dp) { p.step(PuppetStep.PARTS) }
                Segment(PcIcons.Person, "Joints", v.step == PuppetStep.JOINTS, iconSize = 30.dp) { p.step(PuppetStep.JOINTS) }
                Segment(PcIcons.Rotate45, "Pose", v.step == PuppetStep.POSE, iconSize = 30.dp) { p.step(PuppetStep.POSE) }
            },
        ) { w ->
            val current = v.parts.firstOrNull { it.layer == v.current }
            when (v.step) {
                PuppetStep.PARTS -> {
                    ToolbarButton(PcIcons.Automatic, "Pick", active = v.picking, width = w, iconSize = 41.dp) { p.picking(!v.picking) }
                    ToolbarButton(PcIcons.ClearSelection, "Clear", enabled = v.hasSelection, width = w, iconSize = 44.dp) { vm.clearSelection() }
                    ToolbarButton(PcIcons.PlusMedium, "Make a part", active = p.popover == PuppetState.Popover.MAKE_PART, enabled = v.hasSelection, width = w, iconSize = 30.dp) {
                        p.popover = PuppetState.Popover.MAKE_PART
                    }
                    ToolbarButton(PcIcons.ColorFill, "Fill behind", enabled = v.gap, width = w, iconSize = 37.dp) { p.fillBehind() }
                    ToolbarButton(PcIcons.MenuDuplicate, "Add drawing", enabled = current != null, width = w, iconSize = 30.dp) { p.addDrawing() }
                }
                PuppetStep.JOINTS -> {
                    ToolbarButton(PcIcons.Link, "Hangs from", active = p.popover == PuppetState.Popover.HANG, enabled = current != null, width = w, iconSize = 30.dp) {
                        p.popover = PuppetState.Popover.HANG
                    }
                }
                PuppetStep.POSE -> {
                    ToolbarButton(PcIcons.TransformReset, "Rest", width = w, iconSize = 30.dp) { p.rest() }
                    ToolbarButton(PcIcons.FlipHorizontal, "Mirror", width = w, iconSize = 30.dp) { p.mirror() }
                    ToolbarButton(PcIcons.CardStack, "Drawing", active = p.popover == PuppetState.Popover.DRAWINGS, enabled = current?.drawings?.isNotEmpty() == true, width = w, iconSize = 30.dp) {
                        p.popover = PuppetState.Popover.DRAWINGS
                    }
                    ToolbarButton(PcIcons.Add, "Add as frame", width = w, iconSize = 30.dp) { p.addFrame() }
                    ToolbarButton(PcIcons.MenuRestore, "Replace frame", enabled = v.frameIsPose, width = w, iconSize = 30.dp) { p.replaceFrame() }
                }
            }
            ToolbarButton(PcIcons.DoneTick, "Done", width = w, iconSize = 30.dp) { p.close() }
        }
    }
}

@Composable
private fun PuppetPopover(vm: CanvasViewModel, v: PuppetView, layout: ToolbarLayout, screenWidth: androidx.compose.ui.unit.Dp, screenHeight: androidx.compose.ui.unit.Dp) {
    val p = vm.puppet
    val index = when (p.popover) {
        PuppetState.Popover.NONE -> return
        PuppetState.Popover.MAKE_PART -> 2
        PuppetState.Popover.HANG -> 0
        PuppetState.Popover.DRAWINGS -> 2
    }
    val width = MenuWidth
    val centre = toolbarButtonCentre(screenWidth, layout, index, PUPPET_BUTTONS)
    val left = (centre - width / 2).coerceIn(0.dp, screenWidth - width)
    val current = v.parts.firstOrNull { it.layer == v.current }
    MenuPopover(centre - left, left, toolbarButtonsTop(screenHeight), width) {
        when (p.popover) {
            PuppetState.Popover.MAKE_PART -> {
                MenuTitle("Make a part")
                for (k in Kinds) PuppetRow(k) { p.makePart(k) }
            }
            PuppetState.Popover.HANG -> {
                MenuTitle("${current?.name ?: "Part"} hangs from")
                for (other in v.parts) {
                    if (other.layer == current?.layer) continue
                    PuppetRow(other.name, ticked = current?.parent == other.layer) { p.hang(other.layer) }
                }
                PuppetRow("Nothing (it carries the rest)", ticked = current?.root == true) { p.hang(null) }
            }
            PuppetState.Popover.DRAWINGS -> {
                MenuTitle("Drawing")
                current?.drawings?.forEachIndexed { i, d ->
                    PuppetRow("${current.name} ${i + 1}", ticked = current.drawing == d) { p.showDrawing(d) }
                }
            }
            PuppetState.Popover.NONE -> {}
        }
    }
}

@Composable
private fun ColumnScope.PuppetRow(words: String, ticked: Boolean = false, onClick: () -> Unit) {
    Box(Modifier.fillMaxWidth().height(44.dp).clickable(onClick = onClick).padding(start = 12.dp, end = 12.dp), contentAlignment = Alignment.CenterStart) {
        MenuLabel(if (ticked) "✓  $words" else words)
    }
}

private val JointDot = Color(0xFF0A84FF)
private val JointRoot = Color(0xFFFF9F0A)
private val JointLine = Color(0xCCFFFFFF)
private val Ground = Color(0x9930D158)

/**
 * The joints over the canvas in Joints and Pose: a dot at each, a line to the one it hangs from,
 * the root's orange and the current part's larger; in Pose, the ground line where the feet stand
 * at rest. The touches themselves go to the canvas (the core finds what they land on).
 */
@Composable
fun PuppetOverlay(vm: CanvasViewModel) {
    val v = vm.puppet.view ?: return
    if (v.step == PuppetStep.PARTS) return
    // (read through the view, so they follow it)
    val dots = v.parts.associate { it.layer to vm.canvasToWindow(Offset(it.x, it.y)) }
    val width = vm.session?.info()?.width?.toFloat() ?: 0f
    Canvas(Modifier.fillMaxSize()) {
        if (v.step == PuppetStep.POSE) {
            v.ground?.let { y ->
                val dash = 6.dp.toPx()
                drawLine(Ground, vm.canvasToWindow(Offset(0f, y)), vm.canvasToWindow(Offset(width, y)), 2.dp.toPx(), pathEffect = PathEffect.dashPathEffect(floatArrayOf(dash, dash)))
            }
        }
        for (part in v.parts) {
            val at = dots[part.layer] ?: continue
            val parent = part.parent?.let { dots[it] } ?: continue
            drawLine(JointLine, at, parent, 1.5.dp.toPx())
        }
        for (part in v.parts) {
            val at = dots[part.layer] ?: continue
            val big = part.layer == v.current
            drawCircle(Color.White, (if (big) 9 else 7).dp.toPx(), at)
            drawCircle(if (part.root) JointRoot else JointDot, (if (big) 7 else 5).dp.toPx(), at)
        }
    }
}
