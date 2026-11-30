package io.github.artcraftandroid.procraft.generation

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.Dp
import io.github.artcraftandroid.procraft.canvas.CanvasViewModel

/** Image generation left out of the build (`procraft.generation=false`): nothing shows. */
object GenerationUi {
    const val enabled = false

    @Composable
    fun BarButton(vm: CanvasViewModel, width: Dp, upright: Boolean = false) = Unit

    @Composable
    fun SelectionButton(vm: CanvasViewModel, width: Dp) = Unit

    fun opened(session: io.github.artcraftandroid.procraft.core.CanvasSession, folder: String) = Unit

    fun openServer() = Unit

    fun animateFrame(vm: CanvasViewModel, context: android.content.Context): Boolean = false

    fun inbetweenFrame(vm: CanvasViewModel, context: android.content.Context): Boolean = false

    fun leave(vm: CanvasViewModel) = Unit

    @Composable
    fun Panel(vm: CanvasViewModel, arrowX: Dp, modifier: Modifier) = Unit

    @Composable
    fun ResultsTray(vm: CanvasViewModel, modifier: Modifier) = Unit

    fun trayUp(): Boolean = false

    fun tuck() = Unit

    fun tapped() = Unit

    fun boxEditing(): Boolean = false

    @Composable
    fun StyleStudio(vm: CanvasViewModel) = Unit

    @Composable
    fun BoxOverlay(vm: CanvasViewModel) = Unit
}
