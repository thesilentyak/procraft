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
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.canvas.CanvasViewModel
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.LayerInfo
import io.github.artcraftandroid.procraft.core.PoseStep
import io.github.artcraftandroid.procraft.core.PoseToolView
import io.github.artcraftandroid.procraft.core.SkeletonTool

/**
 * The pose tool (docs/pixel-art/10-pose-tool-design.md): a finished character given a skeleton and
 * posed by dragging it. What it shows is the core's [PoseToolView], read again after each change.
 */
class PoseToolState(private val vm: CanvasViewModel) {
    var view by mutableStateOf<PoseToolView?>(null)
        private set

    /** The bar's popover open: what the chosen joint does, how many frames to fill in. */
    var popover by mutableStateOf(Popover.NONE)

    /** Fill between goes from the last pose back to the first too. */
    var around by mutableStateOf(false)

    enum class Popover { NONE, JOINT, FILL }

    val open get() = view != null

    /** Read again (after any change, an undo too). */
    fun refresh() {
        view = vm.session?.poseView()
        if (view == null) popover = Popover.NONE
    }

    private fun act(f: (CanvasSession) -> Unit) {
        val s = vm.session ?: return
        f(s)
        vm.refresh()
    }

    /** The layer menu's Pose or Open Pose. */
    fun fromLayer(l: LayerInfo) {
        val s = vm.session ?: return
        vm.closePanels()
        if (s.poseFromLayer(l.id) == null) {
            vm.showNotice("Pose needs a character on this layer, and room for one more layer", warning = true)
        } else if (s.poseView()?.armsOverBody == true) {
            vm.showDone("The arms are over the body: drag their dots onto them")
        } else {
            vm.showDone("Drag any dot that is off, then tap Pose")
        }
        vm.refresh()
    }

    fun close() {
        popover = Popover.NONE
        act { it.closePose() }
    }

    fun step(step: PoseStep) {
        popover = Popover.NONE
        act { it.setPoseStep(step) }
    }

    fun tool(tool: SkeletonTool) {
        popover = Popover.NONE
        val joint = view?.current
        if (joint == null && (tool == SkeletonTool.EXTEND || tool == SkeletonTool.CORRECT)) {
            vm.showNotice("Tap a joint first", warning = true)
            return
        }
        act { it.setSkeletonTool(tool) }
        when (tool) {
            SkeletonTool.MOVE -> {}
            SkeletonTool.INSERT -> vm.showDone("Tap a bone where it should bend")
            SkeletonTool.EXTEND -> vm.showDone("Tap where the new bone from ${joint?.name} ends")
            SkeletonTool.CORRECT -> vm.showDone("Paint what should move with ${joint?.name}")
        }
    }

    fun show(which: Popover) {
        popover = if (popover == which) Popover.NONE else which
    }

    /** A change to the chosen joint; the popover stays, showing it. */
    fun joint(f: (CanvasSession) -> Unit) = act(f)

    fun removeJoint() {
        popover = Popover.NONE
        act { it.poseRemoveJoint() }
    }

    fun reset() {
        popover = Popover.NONE
        act { it.poseReset() }
    }

    fun addPose() {
        popover = Popover.NONE
        act { if (it.poseAddFrame() == null) vm.showNotice("No room for another frame", warning = true) else vm.showDone("Pose added as a frame") }
    }

    fun updatePose() {
        popover = Popover.NONE
        act { if (it.poseReplaceFrame()) vm.showDone("Pose updated") }
    }

    fun fill(count: UInt) {
        popover = Popover.NONE
        act {
            val made = it.poseFillBetween(count, around)
            if (made == null) vm.showNotice("Not enough room for the frames between", warning = true) else vm.showDone("$made frames filled in")
        }
    }
}

private val PoseButtonRoomy = 83.dp
private val PoseIcon = 44.dp
private val PosePill = 260.dp
private const val POSE_BUTTONS = 6

/** The places of the buttons popovers point at. */
private const val JOINT_IN_SKELETON = 4
private const val JOINT_IN_POSE = 1
private const val FILL_IN_POSE = 4

/** The pose tool's floating bar: its two steps, and what each does; Done closes it. */
@Composable
fun PoseBar(vm: CanvasViewModel) {
    val p = vm.pose
    val v = p.view ?: return
    if (vm.selecting || vm.barsHidden) return
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val layout = toolbarLayout(maxWidth, POSE_BUTTONS, PoseButtonRoomy, PoseIcon, PosePill)
        PosePopover(vm, v, layout, maxWidth, maxHeight)
        FloatingToolbar(
            layout,
            onBackground = { p.popover = PoseToolState.Popover.NONE },
            modifier = Modifier.align(Alignment.BottomCenter),
            segments = {
                Segment(PcIcons.Person, "Skeleton", v.step == PoseStep.SKELETON, iconSize = 30.dp) { p.step(PoseStep.SKELETON) }
                Segment(PcIcons.Rotate45, "Pose", v.step == PoseStep.POSE, iconSize = 30.dp) { p.step(PoseStep.POSE) }
            },
        ) { w ->
            val joint = p.popover == PoseToolState.Popover.JOINT
            when (v.step) {
                PoseStep.SKELETON -> {
                    ToolbarButton(PcIcons.MoveCanvas, "Move", active = v.tool == SkeletonTool.MOVE, width = w, iconSize = 30.dp) { p.tool(SkeletonTool.MOVE) }
                    ToolbarButton(PcIcons.PlusMedium, "Insert joint", active = v.tool == SkeletonTool.INSERT, width = w, iconSize = 30.dp) { p.tool(SkeletonTool.INSERT) }
                    ToolbarButton(PcIcons.Link, "Extend", active = v.tool == SkeletonTool.EXTEND, width = w, iconSize = 30.dp) { p.tool(SkeletonTool.EXTEND) }
                    ToolbarButton(PcIcons.Brush, "Correct", active = v.tool == SkeletonTool.CORRECT, width = w, iconSize = 37.dp) { p.tool(SkeletonTool.CORRECT) }
                    ToolbarButton(PcIcons.More, "Joint", active = joint, enabled = v.current != null, width = w, iconSize = 30.dp) { p.show(PoseToolState.Popover.JOINT) }
                }
                PoseStep.POSE -> {
                    ToolbarButton(PcIcons.TransformReset, "Reset", width = w, iconSize = 30.dp) { p.reset() }
                    ToolbarButton(PcIcons.More, "Joint", active = joint, enabled = v.current != null, width = w, iconSize = 30.dp) { p.show(PoseToolState.Popover.JOINT) }
                    ToolbarButton(PcIcons.Add, "Add pose", width = w, iconSize = 30.dp) { p.addPose() }
                    ToolbarButton(PcIcons.MenuRestore, "Update pose", enabled = v.frameIsPose, width = w, iconSize = 30.dp) { p.updatePose() }
                    ToolbarButton(PcIcons.CardStack, "Fill between", active = p.popover == PoseToolState.Popover.FILL, enabled = v.poses > 1u, width = w, iconSize = 30.dp) {
                        p.show(PoseToolState.Popover.FILL)
                    }
                }
            }
            ToolbarButton(PcIcons.DoneTick, "Done", width = w, iconSize = 30.dp) { p.close() }
        }
    }
}

@Composable
private fun PosePopover(vm: CanvasViewModel, v: PoseToolView, layout: ToolbarLayout, screenWidth: Dp, screenHeight: Dp) {
    val p = vm.pose
    val index = when (p.popover) {
        PoseToolState.Popover.NONE -> return
        PoseToolState.Popover.JOINT -> if (v.step == PoseStep.SKELETON) JOINT_IN_SKELETON else JOINT_IN_POSE
        PoseToolState.Popover.FILL -> FILL_IN_POSE
    }
    val joint = v.current
    if (p.popover == PoseToolState.Popover.JOINT && joint == null) return
    val centre = toolbarButtonCentre(screenWidth, layout, index, POSE_BUTTONS)
    val left = (centre - MenuWidth / 2).coerceIn(0.dp, (screenWidth - MenuWidth).coerceAtLeast(0.dp))
    MenuPopover(centre - left, left, toolbarButtonsTop(screenHeight), MenuWidth) {
        if (p.popover == PoseToolState.Popover.JOINT && joint != null) {
            MenuTitle(joint.name)
            if (v.step == PoseStep.SKELETON) {
                PoseRow("Bends as a curve", joint.smooth) { p.joint { it.poseSetSmooth(!joint.smooth) } }
                if (joint.limb) PoseRow("Draw the part that's hidden", joint.hiddenDrawn) { p.joint { it.poseDrawHidden(!joint.hiddenDrawn) } }
            } else if (joint.limb) {
                PoseRow("In front of the body", joint.inFront) { p.joint { it.poseSetInFront(!joint.inFront) } }
                PoseRow("Fold the other way") { p.joint { it.poseFlipBend() } }
            }
            PoseRow("Stays put", joint.planted) { p.joint { it.poseSetPlanted(!joint.planted) } }
            if (joint.removable) PoseRow("Remove joint") { p.removeJoint() }
        } else {
            MenuTitle("Fill between")
            PoseRow("Back to the first pose too", p.around) { p.around = !p.around }
            for (n in listOf(1u, 2u, 3u, 5u, 8u)) PoseRow(if (n == 1u) "1 frame" else "$n frames") { p.fill(n) }
        }
    }
}

@Composable
private fun ColumnScope.PoseRow(words: String, ticked: Boolean = false, onClick: () -> Unit) {
    Box(Modifier.fillMaxWidth().height(44.dp).clickable(onClick = onClick).padding(horizontal = 12.dp), contentAlignment = Alignment.CenterStart) {
        MenuLabel(if (ticked) "✓  $words" else words)
    }
}

private val PoseDot = Color(0xFF0A84FF)
private val PoseRoot = Color(0xFFFF9F0A)
private val PoseLine = Color(0xCCFFFFFF)
private val PoseLineEdge = Color(0x66000000)

/**
 * The skeleton over the canvas: a line for each bone and a dot at each joint, the root's orange and
 * the chosen one larger. The touches themselves go to the canvas (the core finds what they land on).
 */
@Composable
fun PoseOverlay(vm: CanvasViewModel) {
    val v = vm.pose.view ?: return
    // (read through the view, so they follow it)
    val dots = v.joints.associate { it.id to vm.canvasToWindow(Offset(it.x, it.y)) }
    Canvas(Modifier.fillMaxSize()) {
        for (j in v.joints) {
            val at = dots[j.id] ?: continue
            val parent = j.parent?.let { dots[it] } ?: continue
            drawLine(PoseLineEdge, at, parent, 3.5.dp.toPx())
            drawLine(PoseLine, at, parent, 1.5.dp.toPx())
        }
        for (j in v.joints) {
            val at = dots[j.id] ?: continue
            val big = j.id == v.current?.id
            drawCircle(Color.White, (if (big) 9 else 6).dp.toPx(), at)
            drawCircle(if (j.parent == null) PoseRoot else PoseDot, (if (big) 7f else 4.5f).dp.toPx(), at)
        }
    }
}
