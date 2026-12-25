package io.github.artcraftandroid.procraft.generation

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.viewModelScope
import io.github.artcraftandroid.procraft.canvas.CanvasViewModel
import io.github.artcraftandroid.procraft.core.AgentLink
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.ui.Pc
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * The server page's "AI agent" part (docs/agent.md): the address and code of the helper on the
 * user's computer, and the switch that lets it work on the open artwork. The link is the core's
 * (agent_link.rs); this turns it on and off, tells it which artwork is open, and shows what its
 * scripts did. All of it runs on the main thread.
 */
internal object AgentUi {
    private val Field get() = if (Pc.light) Color(0x12000000) else Color(0x12FFFFFF)
    private val RowFill get() = if (Pc.light) Color(0xFFD8D8D8) else Color(0x0DFFFFFF)
    private val Dim get() = Pc.TextDim
    private val Ink get() = Pc.Text

    // the app's one link, made when first turned on
    private var link: AgentLink? = null
    // follows the link while it is on
    private var watch: Job? = null
    // the artwork the link was last told of
    private var told: CanvasSession? = null

    private var on by mutableStateOf(false)
    private var words by mutableStateOf("")
    private var lastScript by mutableStateOf("")

    // the fields as kept; no address typed yet (null) shows the ComfyUI address's host
    private var fieldsRead = false
    private var address by mutableStateOf<String?>(null)
    private var code by mutableStateOf("")

    private fun prefs(context: Context) = context.getSharedPreferences("generation", Context.MODE_PRIVATE)

    private fun readFields(context: Context) {
        if (fieldsRead) return
        fieldsRead = true
        val p = prefs(context)
        address = p.getString("agent_address", null)?.ifBlank { null }
        code = p.getString("agent_code", "") ?: ""
    }

    /** A field was typed in: kept, and the link turned off (it was on with the old words). */
    private fun typed(context: Context) {
        if (on) turnOff()
        prefs(context).edit().putString("agent_address", address).putString("agent_code", code).apply()
    }

    /** The artwork the link may work on: none in the gallery, nor while one is being left. */
    private fun openArtwork(vm: CanvasViewModel): CanvasSession? = if (vm.leaving || vm.leaveUnsaved != null) null else vm.session

    private fun tell(session: CanvasSession?) {
        if (session === told) return
        told = session
        link?.setSession(session)
    }

    /** An artwork opened. */
    fun opened(session: CanvasSession) {
        if (on) tell(session)
    }

    /** The open artwork is about to be saved and left: the link lets go of it first. */
    fun leave() = tell(null)

    private fun turnOn(vm: CanvasViewModel, where: String) {
        turnOff()
        val l = link ?: AgentLink().also { link = it }
        on = true
        tell(openArtwork(vm))
        l.start(where.trim(), code.trim().uppercase())
        // the view model's, not the popover's: scripts show with the popover closed too
        watch = vm.viewModelScope.launch {
            val me = coroutineContext[Job]
            var seen = l.status().scriptsRun
            try {
                while (true) {
                    // (an artwork that couldn't be saved and stayed open is told again here)
                    tell(openArtwork(vm))
                    val status = l.status()
                    words = status.words
                    lastScript = status.lastScript
                    if (status.scriptsRun != seen) {
                        seen = status.scriptsRun
                        // as after a plugin's action; the Layers panel may be open here
                        vm.refresh()
                        vm.refreshThumbnailsShown()
                    }
                    delay(1000)
                }
            } finally {
                // the view model is gone (the app closed): the link goes off with it
                if (watch === me) turnOff()
            }
        }
    }

    private fun turnOff() {
        on = false
        val watching = watch
        watch = null
        watching?.cancel()
        link?.stop()
        tell(null)
        words = ""
        lastScript = ""
    }

    /** The part itself; [server] is the ComfyUI address ("host:port", or empty). */
    @Composable
    fun Section(vm: CanvasViewModel, context: Context, server: String) {
        readFields(context)
        val focus = LocalFocusManager.current
        val where = address ?: server.substringBeforeLast(':')
        Column(Modifier.fillMaxWidth().padding(top = 8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("AI agent", color = Ink, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
            Text("Lets Claude on your computer see this artwork and work on it. Each change is one undo.", color = Dim, fontSize = 12.5.sp)
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(RowFill)) {
                FieldRow(
                    "Address", where, "192.168.1.10", 220.dp,
                    KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Done),
                    onDone = { focus.clearFocus() },
                ) { address = it; typed(context) }
                Line()
                FieldRow(
                    "Code", code, "", 120.dp,
                    KeyboardOptions(capitalization = KeyboardCapitalization.Characters, autoCorrectEnabled = false, imeAction = ImeAction.Done),
                    onDone = { focus.clearFocus() },
                ) { code = it; typed(context) }
                Line()
                Row(
                    Modifier.fillMaxWidth().height(44.dp)
                        .tap {
                            focus.clearFocus()
                            if (on) turnOff() else turnOn(vm, where)
                        }.padding(horizontal = 16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text("Let it work here", color = Ink, fontSize = 15.sp, modifier = Modifier.weight(1f))
                    Switch(on)
                }
                if (on && (words.isNotEmpty() || lastScript.isNotEmpty())) {
                    Column(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, bottom = 10.dp)) {
                        if (words.isNotEmpty()) Text(words, color = Dim, fontSize = 13.sp)
                        if (lastScript.isNotEmpty()) Text("Last: $lastScript", color = Dim, fontSize = 13.sp)
                    }
                }
            }
        }
    }

    /** A labelled field, as the server's address. */
    @Composable
    private fun FieldRow(label: String, value: String, hint: String, width: Dp, keyboard: KeyboardOptions, onDone: () -> Unit, onChange: (String) -> Unit) {
        Row(Modifier.fillMaxWidth().height(44.dp).padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(label, color = Ink, fontSize = 15.sp, modifier = Modifier.width(68.dp))
            Box(Modifier.width(width).height(30.dp).clip(RoundedCornerShape(9.dp)).background(Field).padding(horizontal = 8.dp), contentAlignment = Alignment.CenterStart) {
                if (value.isEmpty()) Text(hint, color = Pc.Disabled, fontSize = 14.sp)
                BasicTextField(
                    value,
                    onValueChange = onChange,
                    singleLine = true,
                    textStyle = TextStyle(color = Ink, fontSize = 14.sp),
                    cursorBrush = SolidColor(Pc.Accent),
                    keyboardOptions = keyboard,
                    keyboardActions = KeyboardActions(onDone = { onDone() }),
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        }
    }

    @Composable
    private fun Line() {
        Box(Modifier.fillMaxWidth().height(1.dp).background(Pc.ActionsSeparator))
    }

    @Composable
    private fun Switch(on: Boolean) {
        Box(Modifier.width(50.dp).height(30.dp).clip(RoundedCornerShape(15.dp)).background(if (on) Pc.Accent else Pc.SwitchOff), contentAlignment = if (on) Alignment.CenterEnd else Alignment.CenterStart) {
            Box(Modifier.padding(3.dp).size(24.dp).clip(CircleShape).background(Color.White))
        }
    }

    private fun Modifier.tap(onClick: () -> Unit): Modifier = composed {
        clickable(remember { MutableInteractionSource() }, indication = null, onClick = onClick)
    }
}
