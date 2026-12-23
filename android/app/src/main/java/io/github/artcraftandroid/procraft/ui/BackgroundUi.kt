package io.github.artcraftandroid.procraft.ui

import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.canvas.CanvasViewModel
import io.github.artcraftandroid.procraft.core.BackgroundToolView
import io.github.artcraftandroid.procraft.core.BackgroundTouch
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.LayerInfo
import kotlin.math.roundToInt

/**
 * The Remove Background tool: the background taken away by itself, then put right by touching what
 * it got wrong. What it shows is the core's [BackgroundToolView], read again after each change.
 */
class BackgroundToolState(private val vm: CanvasViewModel) {
    var view by mutableStateOf<BackgroundToolView?>(null)
        private set

    /** The bar's Strength popover open. */
    var strengthOpen by mutableStateOf(false)

    val open get() = view != null

    /** Read again (after any change, an undo too). */
    fun refresh() {
        view = vm.session?.backgroundView()
        if (view == null) strengthOpen = false
    }

    private fun act(f: (CanvasSession) -> Unit) {
        val s = vm.session ?: return
        f(s)
        vm.refresh()
    }

    /** The layer menu's Remove Background. */
    fun fromLayer(l: LayerInfo) {
        val s = vm.session ?: return
        vm.closePanels()
        val started = s.startRemoveBackground(l.id)
        if (!started) vm.showNotice("There's nothing to take a background from on this layer", warning = true)
        vm.refresh()
        if (started) {
            if (view?.found == false) {
                vm.showDone("No plain background found: tap what should go")
            } else {
                vm.showDone("Tap anything it got wrong")
            }
        }
    }

    fun touch(touch: BackgroundTouch) {
        strengthOpen = false
        act { it.setBackgroundTouch(touch) }
    }

    /** (as it's dragged: only this tool is read again) */
    fun strength(strength: Float) {
        vm.session?.setBackgroundStrength(strength)
        refresh()
    }

    fun undo() {
        strengthOpen = false
        act { it.undoBackgroundTouch() }
    }

    fun done() {
        strengthOpen = false
        val shown = vm.background.visible
        act { it.finishRemoveBackground(true) }
        if (shown && !vm.background.visible) vm.showDone("Background removed, and the canvas background hidden")
    }

    fun cancel() {
        strengthOpen = false
        act { it.finishRemoveBackground(false) }
    }
}

private val BackgroundButtonRoomy = 83.dp
private val BackgroundIcon = 44.dp
private val BackgroundPill = 260.dp
private const val BACKGROUND_BUTTONS = 4
private const val STRENGTH_IN_BACKGROUND = 1

/** The Remove Background tool's floating bar: Erase and Keep, Undo, Strength, Cancel and Done. */
@Composable
fun BackgroundBar(vm: CanvasViewModel) {
    val b = vm.backgroundTool
    val v = b.view ?: return
    if (vm.selecting || vm.barsHidden) return
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val layout = toolbarLayout(maxWidth, BACKGROUND_BUTTONS, BackgroundButtonRoomy, BackgroundIcon, BackgroundPill)
        BackgroundPopover(vm, v, layout, maxWidth, maxHeight)
        FloatingToolbar(
            layout,
            onBackground = { b.strengthOpen = false },
            modifier = Modifier.align(Alignment.BottomCenter),
            segments = {
                Segment(PcIcons.Erase, "Erase", v.touch == BackgroundTouch.ERASE, iconSize = 30.dp) { b.touch(BackgroundTouch.ERASE) }
                Segment(PcIcons.Brush, "Keep", v.touch == BackgroundTouch.KEEP, iconSize = 30.dp) { b.touch(BackgroundTouch.KEEP) }
            },
        ) { w ->
            ToolbarButton(PcIcons.TransformReset, "Undo", enabled = v.canUndo, width = w, iconSize = 30.dp) { b.undo() }
            ToolbarButton(PcIcons.Automatic, "Strength", active = b.strengthOpen, width = w, iconSize = 30.dp) { b.strengthOpen = !b.strengthOpen }
            ToolbarButton(PcIcons.Cross, "Cancel", width = w, iconSize = 30.dp) { b.cancel() }
            ToolbarButton(PcIcons.DoneTick, "Done", width = w, iconSize = 30.dp) { b.done() }
        }
    }
}

@Composable
private fun BackgroundPopover(vm: CanvasViewModel, v: BackgroundToolView, layout: ToolbarLayout, screenWidth: Dp, screenHeight: Dp) {
    val b = vm.backgroundTool
    if (!b.strengthOpen) return
    val centre = toolbarButtonCentre(screenWidth, layout, STRENGTH_IN_BACKGROUND, BACKGROUND_BUTTONS)
    val left = (centre - MenuWidth / 2).coerceIn(0.dp, (screenWidth - MenuWidth).coerceAtLeast(0.dp))
    MenuPopover(centre - left, left, toolbarButtonsTop(screenHeight), MenuWidth) {
        MenuTitle("Strength")
        Spacer(Modifier.height(4.dp))
        var local by remember(v.layer) { mutableFloatStateOf(v.strength) }
        OptionSlider("", local, "${(local * 100).roundToInt()}%", MenuWidth - 20.dp) { value ->
            local = value
            b.strength(value)
        }
    }
}
