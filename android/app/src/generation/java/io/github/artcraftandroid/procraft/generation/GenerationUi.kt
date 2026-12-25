package io.github.artcraftandroid.procraft.generation

import android.content.Context
import android.graphics.Bitmap
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.canvas.CanvasViewModel
import io.github.artcraftandroid.procraft.canvas.Panel
import io.github.artcraftandroid.procraft.core.Generation
import io.github.artcraftandroid.procraft.core.GenerationException
import io.github.artcraftandroid.procraft.core.GenerationSettings
import io.github.artcraftandroid.procraft.core.GenerationState
import io.github.artcraftandroid.procraft.core.RunSettings
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.GenerationResolution
import io.github.artcraftandroid.procraft.core.GenerationMode
import io.github.artcraftandroid.procraft.core.SelectionInfo
import io.github.artcraftandroid.procraft.ui.ToolbarButton
import io.github.artcraftandroid.procraft.core.SizeInfo
import io.github.artcraftandroid.procraft.core.ServerConnection
import io.github.artcraftandroid.procraft.core.ServerStatus
import io.github.artcraftandroid.procraft.core.ThumbnailImage
import io.github.artcraftandroid.procraft.core.generationAddress
import io.github.artcraftandroid.procraft.ui.ActionButton
import io.github.artcraftandroid.procraft.ui.Pc
import io.github.artcraftandroid.procraft.ui.Popover
import io.github.artcraftandroid.procraft.ui.SliderRow
import kotlinx.coroutines.delay
import java.nio.ByteBuffer

/**
 * Image generation, as the desktop's (generation.rs): the Generate button on the top bar (ringed
 * with a run's progress), its popover (the styles, the prompt, strength, seed and count, and
 * Generate; and its server view: the address, what the server has, NSFW), and the results bar at
 * the foot of the screen while a run goes or there are results. What runs is the core's
 * (generation.rs); this shows it and polls it. Built only with `procraft.generation`.
 */
object GenerationUi {
    const val enabled = true

    private val OK = Color(0xFF3CCF6E)
    private val WARN = Color(0xFFF2B440)
    private val BAD = Color(0xFFE84F51)
    private val Field get() = if (Pc.light) Color(0x12000000) else Color(0x12FFFFFF)
    private val RowFill get() = if (Pc.light) Color(0xFFD8D8D8) else Color(0x0DFFFFFF)
    private val Card get() = if (Pc.light) Color(0xFFD7D7D7) else Color(0x2E5B5B5B)
    private val Dim get() = Pc.TextDim
    private val Ink get() = Pc.Text

    /** "AI", drawn from the style guide's capsules: A's legs and the I 3 units thick, its bar 2.4. */
    val Icon: ImageVector by lazy {
        fun ImageVector.Builder.capsules(width: Float, draw: androidx.compose.ui.graphics.vector.PathBuilder.() -> Unit) =
            path(fill = null, stroke = SolidColor(Color.White), strokeLineWidth = width, strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round, pathBuilder = draw)
        ImageVector.Builder("generate", 44.dp, 44.dp, 44f, 44f).apply {
            capsules(3f) { moveTo(14.2f, 30f); lineTo(19.2f, 14f); lineTo(24.2f, 30f) }
            capsules(2.4f) { moveTo(16.4f, 24.4f); lineTo(22f, 24.4f) }
            capsules(3f) { moveTo(29.6f, 14f); lineTo(29.6f, 30f) }
        }.build()
    }

    /** Trace: a drawn line and a four-point sparkle, "lines, made for you" (24-unit grid). */
    private val TraceIcon: ImageVector by lazy {
        ImageVector.Builder("trace", 24.dp, 24.dp, 24f, 24f).apply {
            path(fill = null, stroke = SolidColor(Color.White), strokeLineWidth = 2.4f, strokeLineCap = StrokeCap.Round) {
                moveTo(3.2f, 19.5f); curveTo(5.4f, 13.9f, 7.8f, 12.1f, 9.8f, 14.9f); curveTo(11.8f, 17.7f, 13.8f, 18.3f, 16.2f, 12.7f)
            }
            path(fill = SolidColor(Color.White)) {
                moveTo(17.4f, 2f); quadTo(18.08f, 5.12f, 21.2f, 5.8f); quadTo(18.08f, 6.48f, 17.4f, 9.6f)
                quadTo(16.72f, 6.48f, 13.6f, 5.8f); quadTo(16.72f, 5.12f, 17.4f, 2f); close()
            }
        }.build()
    }

    /** Again: a round arrow coming back on itself (24-unit grid). */
    private val AgainIcon: ImageVector by lazy {
        ImageVector.Builder("again", 24.dp, 24.dp, 24f, 24f).apply {
            path(fill = null, stroke = SolidColor(Color.White), strokeLineWidth = 2.4f, strokeLineCap = StrokeCap.Round) {
                moveTo(18.6f, 9.6f); arcTo(7f, 7f, 0f, true, true, 12f, 5f)
            }
            path(fill = SolidColor(Color.White)) { moveTo(11f, 1.6f); lineTo(16.4f, 5f); lineTo(11f, 8.4f); close() }
        }.build()
    }

    private enum class View { FORM, SERVER }

    // the app's Generation, made with the settings kept, and the form's and bar's state
    private var generation: Generation? = null
    private var settings by mutableStateOf(GenerationSettings("", false))
    private var view by mutableStateOf(View.FORM)
    // the prompt with its caret (the tag suggestions need where it is)
    private var promptField by mutableStateOf(androidx.compose.ui.text.input.TextFieldValue(""))
    private var prompt: String
        get() = promptField.text
        set(value) { promptField = androidx.compose.ui.text.input.TextFieldValue(value, androidx.compose.ui.text.TextRange(value.length)) }
    private var promptFocused by mutableStateOf(false)
    private var style by mutableStateOf("")
    // the style chosen last time, until it's among the styles (then it's chosen) or another is
    private var keptStyle: String? = null
    private var strength by mutableStateOf(1f)
    private var seed by mutableStateOf<ULong?>(null)
    private var count by mutableStateOf(1)
    private var resolution by mutableStateOf(GenerationResolution.QUALITY)
    // the selection's mode as picked (none: the guess), and the selection it was picked for
    private var mode by mutableStateOf<GenerationMode?>(null)
    private var modeFor: SelectionInfo? = null
    // how closely to follow each control layer while the app runs, by layer id (else Balanced)
    private val controlSteps = mutableStateMapOf<ULong, io.github.artcraftandroid.procraft.core.ControlStep>()
    // the result held down, showing its Delete
    private var deleting by mutableStateOf<ULong?>(null)
    // the results tray is up (else tucked into its tab); its ··· menu is open; "Clear all results…"
    // is being asked (how many); a run was going at the last look (its first picture brings the tray up)
    private var trayUpState by mutableStateOf(false)
    private var trayMenu by mutableStateOf(false)
    private var clearing by mutableStateOf<Int?>(null)
    private var wasRunning = false
    private var address by mutableStateOf("")
    private var state by mutableStateOf(GenerationState(null, emptyList(), null, null))
    // counts the times the styles folder was read, so the cards follow it
    private var stylesRead by mutableStateOf(0)
    // a style card's menu (its id; "+" for the + button's), the dropdown picker open state, and a style being deleted
    private var styleMenu by mutableStateOf<String?>(null)
    private var pickerOpen by mutableStateOf(false)
    private var styleDeleting by mutableStateOf<io.github.artcraftandroid.procraft.core.StyleInfo?>(null)
    private var server by mutableStateOf<ServerStatus?>(null)
    private var last: RunSettings? = null
    private var error by mutableStateOf<String?>(null)
    private val bitmaps = mutableStateMapOf<ULong, ImageBitmap>()
    /** An animation result's frames, to play in the tray. */
    private val frameBitmaps = mutableStateMapOf<ULong, List<ImageBitmap>>()
    private var preview by mutableStateOf<Pair<Long, ImageBitmap>?>(null)

    private fun prefs(context: Context) = context.getSharedPreferences("generation", Context.MODE_PRIVATE)

    // the open artwork's refresh, for a layer made on the server
    private var refreshLayers: (() -> Unit)? = null

    // the app's context, for keeping the recent prompts after a run
    private var appContext: Context? = null

    private fun generation(context: Context): Generation = generation ?: run {
        appContext = context.applicationContext
        val p = prefs(context)
        val largest = p.getFloat("largest", 0f).takeIf { it > 0f }
        settings = GenerationSettings(p.getString("address", "") ?: "", p.getBoolean("nsfw", false), largest)
        resolution = GenerationResolution.entries.firstOrNull { it.name == p.getString("resolution", null) } ?: GenerationResolution.QUALITY
        address = settings.address
        // the form as it was left: the prompt, the style and how many pictures
        prompt = p.getString("prompt", "") ?: ""
        style = p.getString("style", "") ?: ""
        keptStyle = style.ifEmpty { null }
        count = p.getInt("count", 1).coerceIn(1, 4)
        Generation(settings).also { g ->
            generation = g
            g.setRecentPrompts(p.getString("recent", "")?.split('\n')?.filter { it.isNotBlank() } ?: emptyList())
            opened?.let { (s, f) -> g.setFolder(s, f) }
            Workflows.start(context, g)
        }
    }

    private fun keep(context: Context) {
        prefs(context).edit().putString("address", settings.address).putBoolean("nsfw", settings.nsfw)
            .putFloat("largest", settings.largestMegapixels ?: 0f).putString("resolution", resolution.name).apply()
        generation(context).setSettings(settings)
    }

    /** Looks at the run and the server; makes bitmaps for new results. */
    private fun poll(g: Generation) {
        val newest = state.results.lastOrNull()?.id
        val failed = state.error != null
        state = g.state()
        // a run's first picture, or its failure, brings the tray up (results read back from the
        // artwork's folder don't)
        if (wasRunning && (state.results.lastOrNull()?.id != newest || (state.error != null && !failed))) trayUpState = true
        wasRunning = state.running != null
        // a trace landed in a control layer: the layers panel shows it
        if (state.madeLayer != null) refreshLayers?.invoke()
        server = g.server()
        Workflows.poll(appContext, g)
        // the trigger words couldn't be kept on the server: said under Generate
        g.takeNotesError()?.let { error = it }
        val ids = state.results.map { it.id }.toSet()
        bitmaps.keys.retainAll(ids)
        for (r in state.results) if (r.id !in bitmaps) bitmaps[r.id] = r.thumbnail.bitmap()
        frameBitmaps.keys.retainAll(ids)
        for (r in state.results) if (r.frames.isNotEmpty() && r.id !in frameBitmaps) frameBitmaps[r.id] = r.frames.map { it.bitmap() }
        val run = state.running
        val p = run?.preview
        if (run != null && p != null) {
            val key = (run.id.toLong() shl 32) or run.previews.toLong()
            if (preview?.first != key) preview = key to p.bitmap()
        }
    }

    private fun ThumbnailImage.bitmap(): ImageBitmap {
        val b = Bitmap.createBitmap(width.toInt(), height.toInt(), Bitmap.Config.ARGB_8888)
        b.copyPixelsFromBuffer(ByteBuffer.wrap(rgba))
        return b.asImageBitmap()
    }

    /** The top bar's Generate button: lit while its popover is open, ringed while a run goes. */
    @Composable
    fun BarButton(vm: CanvasViewModel, width: Dp, upright: Boolean = false) {
        val g = generation(LocalContext.current)
        refreshLayers = { vm.refresh() }
        // the run and the server looked at often while something is under way, else now and then
        LaunchedEffect(g) {
            while (true) {
                poll(g)
                val busy = state.running != null || server?.connection == ServerConnection.CONNECTING
                delay(if (busy || vm.panel == Panel.GENERATE) 100 else 1000)
            }
        }
        Box(contentAlignment = Alignment.Center) {
            ActionButton(Icon, "Generate", width, selected = vm.panel == Panel.GENERATE, glyph = 40.dp, upright = upright) { vm.toggle(Panel.GENERATE) }
            state.running?.let { ProgressRing(it.progress, Modifier.size(Pc.ActionDiscSize + 5.dp)) }
        }
    }

    /** The Selection toolbar's Generate button: closes the tool and opens the popover. */
    @Composable
    fun SelectionButton(vm: CanvasViewModel, width: Dp) {
        val masking = vm.selectionKind == io.github.artcraftandroid.procraft.canvas.SelectionKind.MASK
        ToolbarButton(Icon, "Generate", enabled = vm.hasSelection || masking, width = width, iconSize = 40.dp) {
            vm.closeSelecting()
            if (vm.panel != Panel.GENERATE) vm.toggle(Panel.GENERATE)
        }
    }

    /** The box over the canvas while the panel is open or the box is set. */
    @Composable
    fun BoxOverlay(vm: CanvasViewModel) {
        GenerationMask.Overlay(vm, generation(LocalContext.current))
    }

    /** The artwork just opened and its folder, where its results are kept. */
    private var opened: Pair<CanvasSession, String>? = null

    /** An artwork opened (or was made) in `folder`: its results, kept there, come back. */
    fun opened(session: CanvasSession, folder: String) {
        opened = session to folder
        generation?.setFolder(session, folder)
        AgentUi.opened(session)
        tuck()
    }

    /** The results tray is up: the canvas takes a touch on it as one outside an open panel. */
    fun trayUp(): Boolean = trayUpState && hasResults()

    /** A tap on the canvas with nothing open: the tray tucks away, and a box being set is done. */
    fun tapped() {
        tuck()
        if (GenerationMask.boxEditing) GenerationMask.finishing = true
    }

    /** The box is being set: the canvas's touches only move and zoom it (its handles take theirs). */
    fun boxEditing(): Boolean = GenerationMask.boxEditing

    /** Tucks the results tray into its tab (a tap on the canvas, ⌄). */
    fun tuck() {
        trayUpState = false
        trayMenu = false
        deleting = null
    }

    /** Traces the visible picture into control layer `layer`, on the server; errors show in the bar. */
    private fun trace(vm: CanvasViewModel, g: Generation, layer: ULong) {
        val s = vm.session ?: return
        error = try {
            g.traceControl(s, layer)
            null
        } catch (e: GenerationException) {
            e.message
        }
        poll(g)
    }

    /** Opens the server view (from the Prefs tab). */
    fun openServer() {
        view = View.SERVER
    }

    /**
     * The frame strip's Animate with AI…: the current frame to the workflow card that makes
     * loop animations (a kept one first, else the live one), Generate opened on it. False without one.
     */
    fun animateFrame(vm: CanvasViewModel, context: android.content.Context): Boolean {
        val g = generation ?: return false
        val cards = g.workflowCards().filter { it.animates && !it.inbetweens && it.reason == null }
        val card = cards.firstOrNull { !it.live } ?: cards.firstOrNull() ?: return false
        Workflows.choose(context, card.id)
        view = View.FORM
        vm.frameOptionsOpen = false
        if (vm.panel != Panel.GENERATE) vm.toggle(Panel.GENERATE)
        return true
    }

    /**
     * The frame strip's In-between with AI…: the current frame and the next frame to the workflow
     * card that makes in-betweens (preferring a pixel-art card on a pixel art canvas, a kept one
     * first, else the live one), Generate opened on it. False without one or a next frame.
     */
    fun inbetweenFrame(vm: CanvasViewModel, context: android.content.Context): Boolean {
        val g = generation ?: return false
        val index = vm.currentFrame ?: return false
        val first = vm.animationFrames.getOrNull(index) ?: return false
        val last = vm.animationFrames.getOrNull(index + 1) ?: return false
        val cards = g.workflowCards().filter { it.inbetweens && it.reason == null }
        val pixel = vm.session?.isPixelArt() == true
        val preferred = cards.filter { it.name.contains("pixel", ignoreCase = true) == pixel }
        val pool = preferred.ifEmpty { cards }
        val card = pool.firstOrNull { !it.live } ?: pool.firstOrNull() ?: return false
        Workflows.choose(context, card.id)
        val imageParams = g.workflowParameters(card.id).filter { it.kind == io.github.artcraftandroid.procraft.core.ParameterKind.IMAGE_LAYER }
        val firstName = imageParams.firstOrNull { it.name.trim().equals("first frame", true) }?.name
            ?: imageParams.getOrNull(0)?.name
        val lastName = imageParams.firstOrNull { it.name.trim().equals("last frame", true) }?.name
            ?: imageParams.getOrNull(1)?.name
        val prefill = buildMap {
            if (firstName != null) put(firstName, first.toString())
            if (lastName != null) put(lastName, last.toString())
        }
        Workflows.prefill(context, g, card.id, prefill)
        view = View.FORM
        vm.frameOptionsOpen = false
        if (vm.panel != Panel.GENERATE) vm.toggle(Panel.GENERATE)
        return true
    }

    /** The artwork is closing: its run is cancelled and its results dropped. */
    fun leave(vm: CanvasViewModel) {
        AgentUi.leave()
        val s = vm.session ?: return
        generation?.leave(s)
        Workflows.clearLayers()
        state = GenerationState(null, emptyList(), null, null)
        tuck()
        wasRunning = false
    }

    /** The popover hanging from the Generate button. */
    @Composable
    fun Panel(vm: CanvasViewModel, arrowX: Dp, modifier: Modifier) {
        val context = LocalContext.current
        val g = generation(context)
        // above the keyboard while it's up: the form scrolls, Generate stays in view
        val ime = WindowInsets.ime.asPaddingValues().calculateBottomPadding()
        val screen = LocalConfiguration.current.screenHeightDp.dp
        // above the results tray too while it shows (96 tall, 22 above the screen's foot), or its
        // tab (42), not under them
        val room = when {
            ime > 0.dp -> Modifier.heightIn(max = screen - Pc.BarHeight - ime - 12.dp)
            trayUp() -> Modifier.heightIn(max = screen - Pc.BarHeight - 96.dp - 22.dp - 34.dp)
            hasResults() -> Modifier.heightIn(max = screen - Pc.BarHeight - 42.dp - 22.dp - 34.dp)
            else -> Modifier
        }
        // the styles folder, read again each time the popover opens: a style edited elsewhere shows
        LaunchedEffect(Unit) {
            val files = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { StylesFolder.read(context) }
            g.setStyleFiles(files)
            stylesRead++
            Workflows.reread(context, g)
        }
        // while it's open the selection shows as the mask, in red
        androidx.compose.runtime.DisposableEffect(vm) {
            // opened again however it was, the box is no longer being set
            GenerationMask.boxEditing = false
            vm.aiShowsMask = true
            onDispose {
                vm.aiShowsMask = false
                pickerOpen = false
                styleMenu = null
                Workflows.closeMenu()
            }
        }
        Popover(400.dp, arrowX, modifier.then(room)) {
            when {
                view == View.SERVER -> ServerView(vm, context, g)
                server?.connection == ServerConnection.NOT_SET -> NotSetUp()
                else -> Form(vm, g)
            }
        }
    }

    @Composable
    private fun Title() {
        Row(Modifier.fillMaxWidth().height(56.dp).padding(start = 24.dp, end = 24.dp, top = 18.dp), verticalAlignment = Alignment.Top) {
            Text("Generate", color = Pc.PanelTitle, fontSize = 24.sp, fontWeight = FontWeight.Bold, maxLines = 1, modifier = Modifier.weight(1f))
            val s = server
            val (colour, words) = when (s?.connection) {
                ServerConnection.CONNECTED -> (if (s.features.all { it.ready }) OK else WARN) to s.address
                ServerConnection.CONNECTING -> WARN to "connecting"
                ServerConnection.FAILED -> BAD to s.address
                else -> BAD to "not set up"
            }
            // the server, as a button: its settings (address, NSFW, largest picture) behind it
            Row(
                Modifier.clip(RoundedCornerShape(10.dp)).background(RowFill).tap { view = View.SERVER }.padding(start = 10.dp, end = 8.dp, top = 6.dp, bottom = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(Modifier.size(9.dp).clip(CircleShape).background(colour))
                Spacer(Modifier.width(7.dp))
                Text(words, color = Ink, fontSize = 13.sp, maxLines = 1)
                Text("  ›", color = Dim, fontSize = 17.sp, maxLines = 1)
            }
        }
    }

    @Composable
    private fun Label(words: String) {
        Text(words, color = Dim, fontSize = 12.sp, fontWeight = FontWeight.Medium, modifier = Modifier.padding(start = 18.dp, top = 12.dp, bottom = 6.dp))
    }

    @Composable
    private fun ColumnScope.Form(vm: CanvasViewModel, g: Generation) {
        val focus = LocalFocusManager.current
        // the prompt, style and count kept across restarts, a moment after they settle
        val formContext = LocalContext.current
        LaunchedEffect(prompt, style, count) {
            delay(500)
            // while the kept style waits to be found, it stays the one kept
            prefs(formContext).edit().putString("prompt", prompt).putString("style", keptStyle ?: style).putInt("count", count).apply()
        }
        val importInForm = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.OpenDocument()) { uri ->
            if (uri != null) error = importStyle(formContext, g, uri)
        }
        Title()
        val styles = remember(server, stylesRead) { g.styles() }
        Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())) {
            // full-width dropdown selector for workflows and styles, plus ⋯ actions and + button
            Label("WORKFLOW / STYLE")
            // the style kept from last time, once it's among the styles (the styles folder may be read
            // after the first look)
            keptStyle?.let { k -> if (styles.any { it.id == k }) { style = k; keptStyle = null } }
            if (styles.none { it.id == style }) (styles.firstOrNull { it.reason == null } ?: styles.firstOrNull())?.let { style = it.id }
            val workflowCards = remember(Workflows.read, g.liveWorkflowRevision(), g.server().connection) { g.workflowCards() }
            if (Workflows.chosen != null && workflowCards.none { it.id == Workflows.chosen }) Workflows.chosen = null
            val activeWorkflow = Workflows.chosen?.let { id -> workflowCards.firstOrNull { it.id == id } }
            val activeStyle = styles.firstOrNull { it.id == style }
            val selectorShape = RoundedCornerShape(12.dp)
            Row(Modifier.padding(horizontal = 16.dp).fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                Row(
                    Modifier.weight(1f).heightIn(min = 56.dp).clip(selectorShape).background(Card)
                        .then(if (pickerOpen) Modifier.border(1.5.dp, Pc.Accent, selectorShape) else Modifier)
                        .tap {
                            pickerOpen = !pickerOpen
                            styleMenu = null
                            Workflows.closeMenu()
                        }
                        .padding(horizontal = 12.dp, vertical = 9.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(Modifier.weight(1f)) {
                        when {
                            activeWorkflow != null -> {
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    Text(activeWorkflow.name, color = Ink, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, maxLines = 2, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                                    Workflows.Badge()
                                }
                                val sub = if (activeWorkflow.reason != null) (if (activeWorkflow.live) "Waiting for ComfyUI" else "Can't be read") else if (activeWorkflow.live) "Follows ComfyUI" else "Kept"
                                Text(sub, color = if (activeWorkflow.reason != null) WARN else Dim, fontSize = 11.sp, maxLines = 1)
                            }
                            activeStyle != null -> {
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    Text(activeStyle.name, color = Ink, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, maxLines = 2, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                                    FamilyBadge(activeStyle.family)
                                }
                                val note = activeStyle.note
                                if (note != null) Text(note, color = WARN, fontSize = 11.sp, maxLines = 1)
                                else Text("${activeStyle.steps} steps · CFG ${activeStyle.cfg}", color = Dim, fontSize = 11.sp, maxLines = 1)
                            }
                            else -> {
                                Text("No style or workflow", color = Ink, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
                                Text("No Anima model on the server", color = Dim, fontSize = 11.sp, maxLines = 1)
                            }
                        }
                    }
                    Spacer(Modifier.width(8.dp))
                    Chevron(up = pickerOpen, Dim)
                }
                // actions for the currently selected workflow or style (Keep / Export / Delete / Edit / Duplicate)
                if (activeWorkflow != null || activeStyle != null) {
                    Box {
                        Box(
                            Modifier.size(44.dp, 56.dp).clip(selectorShape).background(Card).tap {
                                pickerOpen = false
                                if (activeWorkflow != null) {
                                    styleMenu = null
                                    if (Workflows.isMenuOpen(activeWorkflow.id)) Workflows.closeMenu() else Workflows.openMenu(activeWorkflow.id)
                                } else if (activeStyle != null) {
                                    Workflows.closeMenu()
                                    styleMenu = if (styleMenu == activeStyle.id) null else activeStyle.id
                                }
                            },
                            contentAlignment = Alignment.Center,
                        ) {
                            Text("⋯", color = Ink, fontSize = 20.sp, fontWeight = FontWeight.SemiBold)
                        }
                        if (activeWorkflow != null && Workflows.isMenuOpen(activeWorkflow.id)) Workflows.MenuPopup(g, activeWorkflow)
                        if (activeWorkflow == null && activeStyle != null && styleMenu == activeStyle.id) StyleMenu(g, activeStyle)
                    }
                }
                // the + button: New style or Import… (a style or workflow file)
                Box {
                    Box(
                        Modifier.size(44.dp, 56.dp).clip(selectorShape).background(Card).tap {
                            pickerOpen = false
                            Workflows.closeMenu()
                            styleMenu = if (styleMenu == "+") null else "+"
                        },
                        contentAlignment = Alignment.Center,
                    ) {
                        Text("+", color = Dim, fontSize = 24.sp)
                    }
                    if (styleMenu == "+") PlusMenu(g) { importInForm.launch(arrayOf("*/*")) }
                }
            }
            if (pickerOpen) {
                val listBg = if (Pc.light) Color(0xFFF3F3F5) else Color(0xFF232327)
                val listBorder = if (Pc.light) Color(0x22000000) else Color(0x22FFFFFF)
                val selectedTint = Pc.Accent.copy(alpha = if (Pc.light) 0.12f else 0.20f)
                Column(
                    Modifier.padding(start = 16.dp, end = 16.dp, top = 6.dp).fillMaxWidth().heightIn(max = 320.dp)
                        .clip(selectorShape).background(listBg).border(1.dp, listBorder, selectorShape)
                        .verticalScroll(rememberScrollState()).padding(vertical = 6.dp),
                ) {
                    if (workflowCards.isNotEmpty()) {
                        Text("WORKFLOWS", color = Dim, fontSize = 11.sp, fontWeight = FontWeight.Medium, modifier = Modifier.padding(horizontal = 12.dp, vertical = 4.dp))
                        for (card in workflowCards) {
                            val selected = card.id == Workflows.chosen
                            Row(
                                Modifier.fillMaxWidth().padding(horizontal = 6.dp, vertical = 2.dp).clip(RoundedCornerShape(9.dp))
                                    .background(if (selected) selectedTint else Color.Transparent)
                                    .combinedClickable(
                                        remember { MutableInteractionSource() }, indication = null,
                                        onLongClick = {
                                            Workflows.choose(formContext, card.id)
                                            error = null
                                            pickerOpen = false
                                            Workflows.openMenu(card.id)
                                        },
                                        onClick = {
                                            Workflows.choose(formContext, card.id)
                                            error = null
                                            pickerOpen = false
                                        },
                                    )
                                    .padding(horizontal = 10.dp, vertical = 8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Column(Modifier.weight(1f)) {
                                    Text(card.name, color = Ink, fontSize = 14.sp, fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal, maxLines = 2, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
                                    val sub = if (card.reason != null) (if (card.live) "Waiting for ComfyUI" else "Can't be read") else if (card.live) "Follows ComfyUI" else "Kept"
                                    Text(sub, color = if (card.reason != null) WARN else Dim, fontSize = 11.sp, maxLines = 1)
                                }
                                if (selected) Text("✓", color = Pc.Accent, fontSize = 15.sp, fontWeight = FontWeight.Bold, modifier = Modifier.padding(horizontal = 6.dp))
                                Box(
                                    Modifier.size(30.dp).clip(RoundedCornerShape(8.dp)).tap {
                                        Workflows.choose(formContext, card.id)
                                        error = null
                                        pickerOpen = false
                                        Workflows.openMenu(card.id)
                                    },
                                    contentAlignment = Alignment.Center,
                                ) { Text("⋯", color = Dim, fontSize = 16.sp) }
                            }
                        }
                    }
                    if (workflowCards.isNotEmpty() && styles.isNotEmpty()) {
                        Box(Modifier.padding(horizontal = 12.dp, vertical = 6.dp).fillMaxWidth().height(1.dp).background(listBorder))
                    }
                    if (styles.isNotEmpty()) {
                        Text("STYLES", color = Dim, fontSize = 11.sp, fontWeight = FontWeight.Medium, modifier = Modifier.padding(horizontal = 12.dp, vertical = 4.dp))
                        for (s in styles) {
                            val selected = s.id == style && Workflows.chosen == null
                            Row(
                                Modifier.fillMaxWidth().padding(horizontal = 6.dp, vertical = 2.dp).clip(RoundedCornerShape(9.dp))
                                    .background(if (selected) selectedTint else Color.Transparent)
                                    .combinedClickable(
                                        remember { MutableInteractionSource() }, indication = null,
                                        onLongClick = {
                                            keptStyle = null
                                            style = s.id
                                            Workflows.choose(formContext, null)
                                            pickerOpen = false
                                            styleMenu = s.id
                                        },
                                        onClick = {
                                            keptStyle = null
                                            style = s.id
                                            Workflows.choose(formContext, null)
                                            pickerOpen = false
                                        },
                                    )
                                    .padding(horizontal = 10.dp, vertical = 8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Column(Modifier.weight(1f)) {
                                    Row(verticalAlignment = Alignment.CenterVertically) {
                                        Text(s.name, color = Ink, fontSize = 14.sp, fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal, maxLines = 2, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                                        FamilyBadge(s.family)
                                    }
                                    val note = s.note
                                    if (note != null) Text(note, color = WARN, fontSize = 11.sp, maxLines = 1)
                                    else Text("${s.steps} steps · CFG ${s.cfg}", color = Dim, fontSize = 11.sp, maxLines = 1)
                                }
                                if (selected) Text("✓", color = Pc.Accent, fontSize = 15.sp, fontWeight = FontWeight.Bold, modifier = Modifier.padding(horizontal = 6.dp))
                                Box(
                                    Modifier.size(30.dp).clip(RoundedCornerShape(8.dp)).tap {
                                        keptStyle = null
                                        style = s.id
                                        Workflows.choose(formContext, null)
                                        pickerOpen = false
                                        styleMenu = s.id
                                    },
                                    contentAlignment = Alignment.Center,
                                ) { Text("⋯", color = Dim, fontSize = 16.sp) }
                            }
                        }
                    }
                }
            }
            // the prompt
            Label("PROMPT")
            Box(Modifier.padding(horizontal = 16.dp).fillMaxWidth().heightIn(min = 82.dp).clip(RoundedCornerShape(12.dp)).background(Field).padding(horizontal = 12.dp, vertical = 10.dp)) {
                if (prompt.isEmpty()) Text("Describe it, or type tags…", color = Pc.Disabled, fontSize = 15.sp)
                BasicTextField(
                    promptField,
                    onValueChange = { promptField = it },
                    modifier = Modifier.fillMaxWidth().onFocusChanged { promptFocused = it.isFocused },
                    textStyle = TextStyle(color = Ink, fontSize = 15.sp),
                    cursorBrush = SolidColor(Pc.Accent),
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = { focus.clearFocus() }),
                    maxLines = 6,
                )
            }
            // suggestions for the tag being typed, or (field empty) the recent prompts
            if (promptFocused) TagStrip(g)
            Spacer(Modifier.height(8.dp))
            // a workflow: its other rows (folded under More but the prompts); a style: strength, the
            // last stretch snapping to a new image
            if (Workflows.chosen != null) Workflows.Parameters(vm, g)
            else Box(Modifier.padding(horizontal = 6.dp)) {
                val shown = if (strength >= 1f) "New image" else "${(strength * 100).toInt()}% · Refine"
                SliderRow("Strength", strength, shown) { t -> strength = if (t > 0.97f) 1f else Math.round(t * 100) / 100f }
            }
            // seed and count
            Row(Modifier.padding(horizontal = 16.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                Row(Modifier.weight(1f).height(40.dp).clip(RoundedCornerShape(12.dp)).background(RowFill).padding(horizontal = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text("Seed", color = Ink, fontSize = 14.sp, modifier = Modifier.weight(1f))
                    val s = seed
                    if (s == null) {
                        Text("Random", color = Dim, fontSize = 14.sp, modifier = Modifier.tap { seed = state.results.lastOrNull()?.seed ?: 1uL })
                    } else {
                        BasicTextField(
                            s.toString(),
                            onValueChange = { t -> seed = t.filter(Char::isDigit).take(18).toULongOrNull() ?: 0uL },
                            modifier = Modifier.width(110.dp),
                            singleLine = true,
                            textStyle = TextStyle(color = Ink, fontSize = 14.sp, textAlign = androidx.compose.ui.text.style.TextAlign.End),
                            cursorBrush = SolidColor(Pc.Accent),
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Done),
                            keyboardActions = KeyboardActions(onDone = { focus.clearFocus() }),
                        )
                        Text("  ×", color = Dim, fontSize = 18.sp, modifier = Modifier.tap { seed = null })
                    }
                }
                Spacer(Modifier.width(8.dp))
                Row(Modifier.height(40.dp).clip(RoundedCornerShape(12.dp)).background(RowFill).padding(3.dp)) {
                    for (n in 1..4) {
                        val on = count == n
                        Box(Modifier.width(36.dp).height(34.dp).clip(RoundedCornerShape(9.dp)).background(if (on) Pc.Accent else Color.Transparent).tap { count = n }, contentAlignment = Alignment.Center) {
                            Text("$n", color = if (on) Color.White else Dim, fontSize = 14.sp, fontWeight = FontWeight.Medium)
                        }
                    }
                }
            }
            // a style's own parts: control layers, the selection's mode, resolution
            if (Workflows.chosen == null) {
            // control layers: one row each (trace, × to make it a plain layer again, how closely to
            // follow it), hidden ones too (they still guide), then + Line art, + Scribble and + Depth
            // to add an empty one to draw on or trace into
            val controls = vm.session?.let { s -> g.controlLayers(s) } ?: emptyList()
            Label("CONTROL")
            for (c in controls) {
                val step = controlSteps[c.id] ?: io.github.artcraftandroid.procraft.core.ControlStep.BALANCED
                val tracing = state.running?.extractLayer == c.id
                Row(Modifier.padding(horizontal = 16.dp).fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Image(c.thumbnail.bitmap(), null, contentScale = ContentScale.Crop, modifier = Modifier.size(36.dp).clip(RoundedCornerShape(7.dp)).background(Color.White))
                    Spacer(Modifier.width(10.dp))
                    Column(Modifier.weight(1f)) {
                        Text(c.name, color = Ink, fontSize = 14.sp, maxLines = 1)
                        val kind = when (c.kind) {
                            io.github.artcraftandroid.procraft.core.LayerControl.LINE_ART -> "Line art"
                            io.github.artcraftandroid.procraft.core.LayerControl.SCRIBBLE -> "Scribble"
                            io.github.artcraftandroid.procraft.core.LayerControl.DEPTH -> if (c.visible) "Depth · lighter is nearer" else "Depth"
                        }
                        Text(if (c.visible) kind else "$kind · hidden", color = Dim, fontSize = 12.sp, maxLines = 1)
                    }
                    // trace the picture into it; a ring while it goes
                    Box(
                        Modifier.size(36.dp).clip(RoundedCornerShape(10.dp)).background(RowFill).tap(enabled = state.running == null) { trace(vm, g, c.id) },
                        contentAlignment = Alignment.Center,
                    ) {
                        if (tracing) ProgressRing(state.running?.progress ?: 0f, Modifier.size(22.dp))
                        else Icon(TraceIcon, "Trace the picture", tint = Ink.copy(alpha = if (state.running == null) 0.9f else 0.35f), modifier = Modifier.size(22.dp))
                    }
                    Text("×", color = Dim, fontSize = 22.sp, modifier = Modifier.tap { vm.session?.setLayerControl(c.id, null); vm.refresh() }.padding(horizontal = 10.dp))
                }
                // how closely to follow it: four steps, Balanced at first
                Row(Modifier.padding(start = 16.dp, end = 16.dp, top = 6.dp, bottom = 8.dp).fillMaxWidth().height(36.dp).clip(RoundedCornerShape(11.dp)).background(RowFill).padding(3.dp)) {
                    for ((choice, words) in listOf(io.github.artcraftandroid.procraft.core.ControlStep.LOOSE to "Loose", io.github.artcraftandroid.procraft.core.ControlStep.BALANCED to "Balanced", io.github.artcraftandroid.procraft.core.ControlStep.CLOSE to "Close", io.github.artcraftandroid.procraft.core.ControlStep.STRICT to "Strict")) {
                        val on = step == choice
                        Box(
                            Modifier.weight(1f).height(30.dp).clip(RoundedCornerShape(8.dp)).background(if (on) Pc.Accent else Color.Transparent).tap { controlSteps[c.id] = choice },
                            contentAlignment = Alignment.Center,
                        ) { Text(words, color = if (on) Color.White else Dim, fontSize = 13.sp, fontWeight = FontWeight.Medium) }
                    }
                }
            }
            // + Depth greyed while the server can't follow depth, a tap saying what it needs
            val depthMissing = g.depthMissing()
            Row(Modifier.padding(horizontal = 16.dp).fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for ((kind, words) in listOf(io.github.artcraftandroid.procraft.core.LayerControl.LINE_ART to "Line art", io.github.artcraftandroid.procraft.core.LayerControl.SCRIBBLE to "Scribble", io.github.artcraftandroid.procraft.core.LayerControl.DEPTH to "Depth")) {
                    val missing = if (kind == io.github.artcraftandroid.procraft.core.LayerControl.DEPTH) depthMissing else null
                    Row(
                        Modifier.weight(1f).height(40.dp).clip(RoundedCornerShape(12.dp)).background(RowFill).tap {
                            if (missing != null) error = missing
                            else vm.session?.let { s -> if (s.addControlLayer(kind) == 0uL) error = "No room for another layer" }
                            vm.refresh()
                        },
                        horizontalArrangement = Arrangement.Center,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text("+", color = if (missing != null) Dim else Pc.Accent, fontSize = 18.sp)
                        Spacer(Modifier.width(6.dp))
                        Text(words, color = if (missing != null) Dim else Ink, fontSize = 14.sp, maxLines = 1)
                    }
                }
            }
            // with a selection: how to fill it, the guess picked until another is
            val selection = vm.session?.let { g.selection(it) }
            if (selection != null && (modeFor?.x != selection.x || modeFor?.y != selection.y || modeFor?.width != selection.width || modeFor?.height != selection.height)) {
                mode = null
                modeFor = selection
            }
            // the mask (the selection, painted with the selection tool's Mask) and the box (what
            // the model is given): docs/generation/12-mask-design.md
            Label("MASK & BOX")
            GenerationMask.MaskRow(vm)
            if (selection != null && Workflows.chosen == null) {
                Spacer(Modifier.height(6.dp))
                val chosen = mode ?: selection.mode
                Row(Modifier.padding(horizontal = 16.dp).fillMaxWidth().height(40.dp).clip(RoundedCornerShape(12.dp)).background(RowFill).padding(3.dp)) {
                    for ((choice, words) in listOf(GenerationMode.FILL to "Fill", GenerationMode.ADD to "Add", GenerationMode.REMOVE to "Remove", GenerationMode.EXPAND to "Expand")) {
                        val on = chosen == choice
                        Box(
                            Modifier.weight(1f).height(34.dp).clip(RoundedCornerShape(9.dp)).background(if (on) Pc.Accent else Color.Transparent).tap { mode = choice },
                            contentAlignment = Alignment.Center,
                        ) { Text(words, color = if (on) Color.White else Dim, fontSize = 14.sp, fontWeight = FontWeight.Medium) }
                    }
                }
            }
            GenerationMask.BoxRow(vm, g)
            Spacer(Modifier.height(4.dp))
            // resolution: Draft, Normal, Quality, and what that makes in small text
            val context = LocalContext.current
            Row(Modifier.padding(horizontal = 16.dp, vertical = 6.dp).fillMaxWidth().height(40.dp).clip(RoundedCornerShape(12.dp)).background(RowFill).padding(3.dp)) {
                for ((choice, words) in listOf(GenerationResolution.DRAFT to "Draft", GenerationResolution.NORMAL to "Normal", GenerationResolution.QUALITY to "Quality")) {
                    val on = resolution == choice
                    Box(
                        Modifier.weight(1f).height(34.dp).clip(RoundedCornerShape(9.dp)).background(if (on) Pc.Accent else Color.Transparent)
                            .tap { resolution = choice; keep(context) },
                        contentAlignment = Alignment.Center,
                    ) { Text(words, color = if (on) Color.White else Dim, fontSize = 14.sp, fontWeight = FontWeight.Medium) }
                }
            }
            vm.session?.let { session ->
                val size = g.sizeFor(session, resolution, style)
                Text(planText(size), color = Dim, fontSize = 12.sp, modifier = Modifier.padding(start = 20.dp, end = 20.dp, bottom = 4.dp))
            }
            } else {
                // a workflow: the mask and the box too (it's given the box, cut to the mask)
                Label("MASK & BOX")
                GenerationMask.MaskRow(vm)
                GenerationMask.BoxRow(vm, g)
                Spacer(Modifier.height(4.dp))
            }
        }
        Column(Modifier.padding(bottom = 16.dp)) {
            // Generate, or Cancel while a run goes
            val running = state.running
            val selection = vm.session?.let { g.selection(it) }
            val picked = selection?.let { mode ?: it.mode }
            val workflow = Workflows.chosen != null
            val needsPrompt = !workflow && picked == GenerationMode.ADD && prompt.isBlank()
            val blocked = if (workflow) Workflows.reason(g) else styles.firstOrNull { it.id == style }?.reason
            val ready = server?.connection == ServerConnection.CONNECTED && (workflow || styles.isNotEmpty()) && !needsPrompt && blocked == null
            val words = when {
                running != null -> "Cancel · ${(running.progress * 100).toInt()}%"
                count > 1 -> "Generate $count"
                else -> "Generate"
            }
            val fill = if (running != null) Color(0xFF5A5A5A) else Pc.Accent
            Box(
                Modifier.padding(start = 16.dp, end = 16.dp, top = 6.dp).fillMaxWidth().height(48.dp).clip(RoundedCornerShape(14.dp))
                    .background(if (ready || running != null) fill else fill.copy(alpha = 0.4f))
                    .tap {
                        focus.clearFocus()
                        if (running != null) g.cancel()
                        else if (ready && workflow) { error = Workflows.run(vm, g, prompt, seed, count); poll(g) }
                        else if (ready) run(vm, g, RunSettings(prompt, style, strength, seed, count.toUInt(), resolution, picked, controlSteps.map { (id, v) -> io.github.artcraftandroid.procraft.core.ControlSetting(id, v) }))
                    },
                contentAlignment = Alignment.Center,
            ) { Text(words, color = Color.White, fontSize = 16.sp, fontWeight = FontWeight.SemiBold) }
            if (needsPrompt && running == null) Text("Add needs a prompt: say what to put there.", color = Dim, fontSize = 13.sp, modifier = Modifier.padding(start = 18.dp, end = 18.dp, top = 10.dp))
            (error ?: Workflows.problem ?: state.error ?: blocked?.takeIf { running == null })?.let { Text(it, color = WARN, fontSize = 13.sp, modifier = Modifier.padding(start = 18.dp, end = 18.dp, top = 10.dp)) }
        }
    }

    /** A style card's menu under it: Edit, Duplicate, Export, Delete for the person's own, Duplicate for the rest. */
    @Composable
    private fun StyleMenu(g: Generation, s: io.github.artcraftandroid.procraft.core.StyleInfo) {
        val context = LocalContext.current
        val items = when {
            s.file != null && s.note == "Can't be read" -> listOf("Delete…")
            s.file != null -> listOf("Edit", "Duplicate", "Export…", "Delete…")
            else -> listOf("Duplicate")
        }
        val down = with(LocalDensity.current) { (56.dp + 6.dp).roundToPx() }
        androidx.compose.ui.window.Popup(
            alignment = Alignment.TopEnd,
            offset = androidx.compose.ui.unit.IntOffset(0, down),
            onDismissRequest = { styleMenu = null },
            properties = androidx.compose.ui.window.PopupProperties(focusable = true),
        ) {
            Column(Modifier.width(220.dp).clip(RoundedCornerShape(14.dp)).background(if (Pc.light) Color(0xF7FAFAFA) else Color(0xF7313135))) {
                items.forEachIndexed { i, item ->
                    if (i > 0) Box(Modifier.fillMaxWidth().height(1.dp).background(if (Pc.light) Color(0x1F000000) else Color(0x1FFFFFFF)))
                    Text(
                        item, color = if (item.startsWith("Delete")) Color(0xFFE84F51) else Ink, fontSize = 15.sp,
                        modifier = Modifier.fillMaxWidth().tap {
                            styleMenu = null
                            val id = s.id
                            when (item) {
                                "Edit" -> {
                                    val file = s.file
                                    val old = file?.let { f -> StylesFolder.read(context).firstOrNull { it.name == f }?.text }
                                    g.styleEdit(id)?.let { StyleStudio.start(g, it, file, old) }
                                }
                                "Delete…" -> styleDeleting = s
                                "Export…" -> s.file?.let { f -> StylesFolder.export(context, f)?.let { error = "Couldn't export the style: $it" } }
                                else -> g.duplicateStyle(id)?.let { StyleStudio.start(g, it, null, null) }
                            }
                        }.padding(horizontal = 16.dp, vertical = 13.dp),
                    )
                }
            }
        }
    }

    /** The + card's menu under it: New style, Import…. */
    @Composable
    private fun PlusMenu(g: Generation, import: () -> Unit) {
        val down = with(LocalDensity.current) { (56.dp + 6.dp).roundToPx() }
        androidx.compose.ui.window.Popup(
            alignment = Alignment.TopEnd,
            offset = androidx.compose.ui.unit.IntOffset(0, down),
            onDismissRequest = { styleMenu = null },
            properties = androidx.compose.ui.window.PopupProperties(focusable = true),
        ) {
            Column(Modifier.width(220.dp).clip(RoundedCornerShape(14.dp)).background(if (Pc.light) Color(0xF7FAFAFA) else Color(0xF7313135))) {
                listOf("New style", "Import…").forEachIndexed { i, item ->
                    if (i > 0) Box(Modifier.fillMaxWidth().height(1.dp).background(if (Pc.light) Color(0x1F000000) else Color(0x1FFFFFFF)))
                    Text(
                        item, color = Ink, fontSize = 15.sp,
                        modifier = Modifier.fillMaxWidth().tap {
                            styleMenu = null
                            if (item == "New style") g.newStyle()?.let { StyleStudio.start(g, it, null, null) } else import()
                        }.padding(horizontal = 16.dp, vertical = 13.dp),
                    )
                }
            }
        }
    }

    /** The Style Studio over everything while it's open; after the first save without a folder, the question about it. */
    @Composable
    fun StyleStudio(vm: CanvasViewModel) {
        val context = LocalContext.current
        val g = generation(context)
        fun reread() {
            g.setStyleFiles(StylesFolder.read(context))
            stylesRead++
        }
        val pick = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.OpenDocumentTree()) { tree ->
            if (tree != null) StylesFolder.chosen(context, tree)
            reread()
        }
        io.github.artcraftandroid.procraft.ui.Alert(
            styleDeleting,
            title = { s -> "Delete \u201c${s.name}\u201d?" },
            message = { "Its file is removed from the styles folder." },
            action = "Delete",
            onCancel = { styleDeleting = null },
            onAction = { s ->
                styleDeleting = null
                s.file?.let { f -> StylesFolder.delete(context, f)?.let { error = "Couldn't delete the style: $it" } }
                reread()
            },
        )
        io.github.artcraftandroid.procraft.ui.Alert(
            if (StyleStudio.asking) Unit else null,
            title = { "Keep your styles in Documents › ProCraft Diffusion › Styles?" },
            message = { "Android will ask you to let ProCraft Diffusion use that folder, so it sees styles you add there yourself." },
            action = "Continue",
            cancel = "Not now",
            destructive = false,
            onCancel = { StyleStudio.asking = false },
            onAction = { StyleStudio.asking = false; pick.launch(StylesFolder.prepare(context)) },
        )
        androidx.compose.animation.AnimatedVisibility(
            StyleStudio.isOpen,
            enter = androidx.compose.animation.slideInVertically { it },
            exit = androidx.compose.animation.slideOutVertically { it },
        ) {
            StyleStudio.Screen(vm, g) { saved ->
                if (saved != null) { keptStyle = null; style = "user:$saved" }
                reread()
            }
        }
    }

    /** A style card's badge: its model family's short name in a small pill, in the family's tint. */
    @Composable
    private fun FamilyBadge(family: String) {
        val (ink, fill) = when (family) {
            "Anima" -> if (Pc.light) Color(0xFF5B3FC4) to Color(0x268E6CEF) else Color(0xFFC3B2FF) to Color(0x338E6CEF)
            else -> if (Pc.light) Color(0xFF4A4A4A) to Color(0x1F000000) else Color(0xFFCFCFCF) to Color(0x33FFFFFF)
        }
        Box(Modifier.padding(start = 4.dp).height(16.dp).clip(RoundedCornerShape(8.dp)).background(fill).padding(horizontal = 6.dp), contentAlignment = Alignment.Center) {
            Text(family, color = ink, fontSize = 10.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
        }
    }

    /** The server view's Styles folder row: where the styles are, Import to copy a style file in,
     *  and the picker to choose the folder; under it, why the last Import didn't work. */
    @Composable
    private fun StylesFolderRow(context: Context, g: Generation) {
        var shown by remember { mutableStateOf(StylesFolder.shownName(context)) }
        var problem by remember { mutableStateOf<String?>(null) }
        val pick = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.OpenDocumentTree()) { tree ->
            if (tree != null) {
                StylesFolder.chosen(context, tree)
                shown = StylesFolder.shownName(context)
                g.setStyleFiles(StylesFolder.read(context))
                stylesRead++
            }
        }
        val import = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.OpenDocument()) { uri ->
            if (uri != null) problem = importStyle(context, g, uri)
        }
        Row(
            Modifier.fillMaxWidth().height(56.dp).clip(RoundedCornerShape(14.dp)).background(RowFill).padding(start = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text("Styles folder", color = Ink, fontSize = 15.sp)
                Text(shown ?: "Not chosen yet", color = Dim, fontSize = 12.sp, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
            }
            Text("Import", color = Pc.Accent, fontSize = 15.sp, fontWeight = FontWeight.Medium, modifier = Modifier.fillMaxHeight().tap { import.launch(arrayOf("*/*")) }.wrapContentHeight().padding(horizontal = 10.dp))
            Text(if (shown == null) "Choose" else "Change", color = Pc.Accent, fontSize = 15.sp, fontWeight = FontWeight.Medium, modifier = Modifier.fillMaxHeight().tap { pick.launch(StylesFolder.prepare(context)) }.wrapContentHeight().padding(start = 10.dp, end = 16.dp))
        }
        problem?.let { Text(it, color = WARN, fontSize = 13.sp, modifier = Modifier.padding(start = 4.dp, top = 6.dp)) }
    }

    /** Copies a picked style file into the styles folder, chooses it and goes back to the form; why
     *  it couldn't, or null. */
    private fun importStyle(context: Context, g: Generation, uri: android.net.Uri): String? {
        val (fileName, text) = StylesFolder.imported(context, uri) ?: return "Couldn't import it: the file can't be read"
        // a workflow (ComfyUI's API format): kept beside the styles as a .json, its card chosen
        if (fileName.endsWith(".json", ignoreCase = true) || text.trimStart().startsWith("{")) {
            g.checkWorkflowFile(text)?.let { return "Couldn't import it: $it" }
            val name = fileName.substringBeforeLast('.').ifBlank { "Workflow" } + ".json"
            StylesFolder.write(context, name, text, null)?.let { return "Couldn't import it: $it" }
            Workflows.reread(context, g)
            Workflows.choose(context, "file:$name")
            view = View.FORM
            if (!StylesFolder.granted(context)) StyleStudio.asking = true
            return null
        }
        g.styleFileProblem(text)?.let { return "Couldn't import it: $it" }
        g.setStyleFiles(StylesFolder.read(context))
        val name = g.styleFileName(fileName.substringBeforeLast('.'), null)
        StylesFolder.write(context, name, text, null)?.let { return "Couldn't import it: $it" }
        g.setStyleFiles(StylesFolder.read(context))
        stylesRead++
        keptStyle = null
        style = "user:$name"
        view = View.FORM
        // the first save without a folder given: ask for it
        if (!StylesFolder.granted(context)) StyleStudio.asking = true
        return null
    }

    private fun run(vm: CanvasViewModel, g: Generation, run: RunSettings) {
        val s = vm.session ?: return
        error = try {
            g.generate(s, run)
            last = run
            appContext?.let { c -> prefs(c).edit().putString("recent", g.recentPrompts().joinToString("\n") { it.replace('\n', ' ') }).apply() }
            null
        } catch (e: GenerationException) {
            e.message
        }
        poll(g)
    }

    @Composable
    private fun NotSetUp() {
        Title()
        Column(Modifier.fillMaxWidth().padding(bottom = 20.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Icon(Icon, null, tint = Dim, modifier = Modifier.size(54.dp))
            Spacer(Modifier.height(8.dp))
            Text("Generate needs ComfyUI running on a PC.", color = Ink, fontSize = 14.sp)
            Text("Set its address to connect.", color = Ink, fontSize = 14.sp)
            Spacer(Modifier.height(16.dp))
            Box(Modifier.width(200.dp).height(42.dp).clip(RoundedCornerShape(14.dp)).background(Pc.Accent).tap { view = View.SERVER }, contentAlignment = Alignment.Center) {
                Text("Set up", color = Color.White, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
            }
        }
    }

    /** The server: its address, what it has and what that's enough for, NSFW, and the notes. */
    @Composable
    private fun ServerView(vm: CanvasViewModel, context: Context, g: Generation) {
        val focus = LocalFocusManager.current
        Row(Modifier.fillMaxWidth().height(56.dp).padding(start = 12.dp, top = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("‹", color = Pc.Accent, fontSize = 30.sp, modifier = Modifier.tap { view = View.FORM }.padding(horizontal = 8.dp))
            Text("Image generation", color = Pc.PanelTitle, fontSize = 22.sp, fontWeight = FontWeight.Bold)
        }
        fun connect() {
            focus.clearFocus()
            val a = generationAddress(address) ?: ""
            address = a
            if (a == settings.address) g.connect() else {
                settings = settings.copy(address = a)
                keep(context)
            }
            poll(g)
        }
        Column(Modifier.verticalScroll(rememberScrollState()).padding(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(RowFill)) {
                Row(Modifier.fillMaxWidth().height(44.dp).padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text("Server", color = Ink, fontSize = 15.sp, modifier = Modifier.width(68.dp))
                    Box(Modifier.weight(1f).height(30.dp).clip(RoundedCornerShape(9.dp)).background(Field).padding(horizontal = 8.dp), contentAlignment = Alignment.CenterStart) {
                        if (address.isEmpty()) Text("192.168.1.10:8188", color = Pc.Disabled, fontSize = 14.sp)
                        BasicTextField(
                            address,
                            onValueChange = { address = it },
                            singleLine = true,
                            textStyle = TextStyle(color = Ink, fontSize = 14.sp),
                            cursorBrush = SolidColor(Pc.Accent),
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go),
                            keyboardActions = KeyboardActions(onGo = { connect() }),
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }
                }
                Box(Modifier.fillMaxWidth().height(1.dp).background(Pc.ActionsSeparator))
                Box(Modifier.fillMaxWidth().height(44.dp).tap { connect() }, contentAlignment = Alignment.Center) {
                    Text("Connect", color = Pc.Accent, fontSize = 15.sp, fontWeight = FontWeight.Medium)
                }
            }
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(RowFill).padding(horizontal = 16.dp, vertical = 8.dp)) {
                for ((name, mark, colour, details) in statusLines()) {
                    Row(Modifier.fillMaxWidth().height(26.dp), verticalAlignment = Alignment.CenterVertically) {
                        Text(name, color = Ink, fontSize = 14.sp, modifier = Modifier.weight(1f))
                        Text(mark, color = colour, fontSize = 14.sp, fontWeight = FontWeight.Medium)
                    }
                    for (d in details) Text(d, color = Dim, fontSize = 12.sp, modifier = Modifier.padding(start = 12.dp, bottom = 4.dp))
                }
            }
            Row(Modifier.fillMaxWidth().height(44.dp).clip(RoundedCornerShape(14.dp)).background(RowFill).padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("Largest picture", color = Ink, fontSize = 15.sp, modifier = Modifier.weight(1f))
                val current = settings.largestMegapixels ?: server?.largestMegapixels ?: 2f
                fun set(mp: Float?) { settings = settings.copy(largestMegapixels = mp); keep(context); poll(g) }
                Text("−", color = Dim, fontSize = 22.sp, modifier = Modifier.tap { set((current - 0.5f).coerceAtLeast(1f)) }.padding(horizontal = 10.dp))
                Text(
                    if (settings.largestMegapixels == null) "${megapixels(current)} MP · GPU" else "${megapixels(current)} MP",
                    color = Ink, fontSize = 14.sp, textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                    modifier = Modifier.width(96.dp).tap { if (settings.largestMegapixels != null) set(null) },
                )
                Text("+", color = Dim, fontSize = 22.sp, modifier = Modifier.tap { set((current + 0.5f).coerceAtMost(16f)) }.padding(horizontal = 10.dp))
            }
            Row(
                Modifier.fillMaxWidth().height(44.dp).clip(RoundedCornerShape(14.dp)).background(RowFill)
                    .tap { settings = settings.copy(nsfw = !settings.nsfw); keep(context) }.padding(horizontal = 16.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text("Show NSFW tags", color = Ink, fontSize = 15.sp, modifier = Modifier.weight(1f))
                Switch(settings.nsfw)
            }
            StylesFolderRow(context, g)
            Text("Pictures and prompts go to this server and nowhere else.", color = Dim, fontSize = 12.5.sp)
            server?.licence?.takeIf { it.isNotEmpty() }?.let { Text("Anima: $it", color = Dim, fontSize = 12.5.sp) }
            AgentUi.Section(vm, context, settings.address)
        }
    }

    /** Chips under the prompt: tags for the word being typed (tap to complete), else recent prompts. */
    @Composable
    private fun TagStrip(g: Generation) {
        val caret = promptField.selection.end
        val suggestions = remember(promptField.text, caret, settings.nsfw) { g.suggestTags(promptField.text, caret.toUInt()) }
        val recent = if (prompt.isEmpty()) remember(prompt) { g.recentPrompts() } else emptyList()
        if (suggestions.isEmpty() && recent.isEmpty()) return
        // a new word's chips start from the first
        val scroll = remember(suggestions.firstOrNull()?.from, suggestions.firstOrNull()?.tag) { ScrollState(0) }
        Row(Modifier.padding(top = 8.dp).horizontalScroll(scroll).padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            suggestions.forEachIndexed { i, t ->
                Row(
                    Modifier.height(32.dp).clip(RoundedCornerShape(10.dp)).background(RowFill)
                        .tap {
                            val done = g.completeTag(promptField.text, caret.toUInt(), i.toUInt())
                            promptField = androidx.compose.ui.text.input.TextFieldValue(done.text, androidx.compose.ui.text.TextRange(done.caret.toInt()))
                        }.padding(horizontal = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(Modifier.size(7.dp).clip(CircleShape).background(kindColour(t.kind)))
                    Spacer(Modifier.width(6.dp))
                    // through an alias, it says which: "housecat → domestic cat"
                    t.alias?.let { Text("$it → ", color = Dim, fontSize = 13.sp, maxLines = 1) }
                    Text(t.tag, color = Ink, fontSize = 13.sp, maxLines = 1)
                    Spacer(Modifier.width(6.dp))
                    Text(t.count, color = Dim, fontSize = 11.sp, maxLines = 1)
                }
            }
            for (r in recent) {
                Box(Modifier.height(32.dp).widthIn(max = 220.dp).clip(RoundedCornerShape(10.dp)).background(RowFill).tap { prompt = r }.padding(horizontal = 10.dp), contentAlignment = Alignment.CenterStart) {
                    Text(r, color = Ink, fontSize = 13.sp, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
                }
            }
        }
    }

    private fun kindColour(kind: io.github.artcraftandroid.procraft.core.TagKind) = when (kind) {
        io.github.artcraftandroid.procraft.core.TagKind.GENERAL -> Color(0xFF8E8E93)
        io.github.artcraftandroid.procraft.core.TagKind.ARTIST -> Color(0xFFE85D75)
        io.github.artcraftandroid.procraft.core.TagKind.COPYRIGHT -> Color(0xFFF2B440)
        io.github.artcraftandroid.procraft.core.TagKind.CHARACTER -> Color(0xFF55C98A)
        io.github.artcraftandroid.procraft.core.TagKind.META -> Color(0xFFA57BFF)
    }

    /** The small text under the resolution row: what will be made, and how. */
    private fun planText(size: SizeInfo): String {
        var words = "${size.width} × ${size.height}"
        words += when {
            size.passes > 1u -> " · ${size.passes} passes"
            size.scaledUp -> " → scaled up"
            else -> " · 1 pass"
        }
        if (size.capped) words += " · capped at ${megapixels(size.largestMegapixels)} MP"
        return words
    }

    private fun megapixels(mp: Float) = if (Math.abs(mp - Math.round(mp)) < 0.01f) "${Math.round(mp)}" else "%.1f".format(mp)

    private data class Line(val name: String, val mark: String, val colour: Color, val details: List<String>)

    private fun statusLines(): List<Line> {
        val s = server ?: return emptyList()
        return when (s.connection) {
            ServerConnection.NOT_SET -> listOf(Line("Not set up", "", OK, emptyList()))
            ServerConnection.CONNECTING -> listOf(Line("Connecting…", "", OK, emptyList()))
            ServerConnection.FAILED -> listOf(Line("Can't connect", "✕", BAD, listOfNotNull(s.problem)))
            ServerConnection.CONNECTED -> listOf(
                Line("ComfyUI", "${s.version} ✓", OK, emptyList()),
                Line("Anima models", "${s.checkpoints} found", if (s.checkpoints > 0u) OK else BAD, emptyList()),
            ) + s.features.map { f -> Line(f.label, if (f.ready) "✓" else "✕", if (f.ready) OK else BAD, f.missing.map { "needs $it" }) }
        }
    }

    @Composable
    private fun Switch(on: Boolean) {
        Box(Modifier.width(50.dp).height(30.dp).clip(RoundedCornerShape(15.dp)).background(if (on) Pc.Accent else Pc.SwitchOff), contentAlignment = if (on) Alignment.CenterEnd else Alignment.CenterStart) {
            Box(Modifier.padding(3.dp).size(24.dp).clip(CircleShape).background(Color.White))
        }
    }

    /** Whether the results tray has anything to show. */
    private fun hasResults() = state.running != null || state.results.isNotEmpty() || state.error != null

    /**
     * The results tray at the foot of the screen (the results, the run going, ↻, Apply, ··· and ⌄),
     * or, tucked, its tab; "Clear all results…" asks first.
     */
    @OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
    @Composable
    fun ResultsTray(vm: CanvasViewModel, modifier: Modifier) {
        val g = generation(LocalContext.current)
        val session = vm.session ?: return
        io.github.artcraftandroid.procraft.ui.Alert(
            clearing,
            title = { n -> if (n == 1) "Clear the result?" else "Clear all $n results?" },
            message = { "They can't be brought back." },
            action = "Clear",
            onCancel = { clearing = null },
            onAction = { clearing = null; g.discardResults(session); tuck(); poll(g) },
        )
        if (!hasResults()) return
        if (!trayUpState) {
            TrayTab(modifier)
            return
        }
        val shown = state.shown
        val target = shown ?: state.results.lastOrNull()?.id
        Row(
            modifier.padding(bottom = 22.dp).widthIn(max = 900.dp).fillMaxWidth(0.84f).height(96.dp)
                .clip(RoundedCornerShape(22.dp)).background(if (Pc.light) Color(0xF7F1F1F1) else Color(0xF0202020)).padding(horizontal = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            val scroll = rememberScrollState()
            // animations play in their thumbnails, 10 frames a second
            val playing = state.results.any { it.frames.isNotEmpty() }
            val tick by androidx.compose.runtime.produceState(0, playing) {
                while (playing) { kotlinx.coroutines.delay(100); value++ }
            }
            Box(Modifier.weight(1f), contentAlignment = Alignment.CenterStart) {
            Row(Modifier.horizontalScroll(scroll, reverseScrolling = true), horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                for (r in state.results) {
                    val frames = frameBitmaps[r.id]
                    val bitmap = frames?.let { f -> f.getOrNull(tick % f.size) } ?: bitmaps[r.id] ?: continue
                    val shape = RoundedCornerShape(10.dp)
                    Box {
                        Image(
                            bitmap, if (frames != null) "Animation" else "Result",
                            contentScale = if (frames != null) ContentScale.Fit else ContentScale.Crop,
                            // an animation's frames are small sprites: crisp pixels
                            filterQuality = if (frames != null) androidx.compose.ui.graphics.FilterQuality.None else androidx.compose.ui.graphics.drawscope.DrawScope.DefaultFilterQuality,
                            modifier = Modifier.size(66.dp).clip(shape)
                                .then(if (shown == r.id) Modifier.border(2.5.dp, Pc.Accent, shape) else Modifier)
                                .combinedClickable(
                                    remember { MutableInteractionSource() }, indication = null,
                                    onLongClick = { deleting = r.id },
                                    onClick = { g.showResult(session, if (shown == r.id) null else r.id) },
                                ),
                        )
                        if (frames != null) {
                            Text(
                                "${frames.size}", color = Color.White, fontSize = 10.sp, fontWeight = FontWeight.SemiBold,
                                modifier = Modifier.align(Alignment.BottomEnd).padding(3.dp)
                                    .clip(RoundedCornerShape(5.dp)).background(Color(0xB0000000)).padding(horizontal = 4.dp),
                            )
                        }
                        // held: a small Delete above it, for the pictures nobody wants
                        if (deleting == r.id) {
                            val up = with(LocalDensity.current) { 48.dp.roundToPx() }
                            androidx.compose.ui.window.Popup(
                                alignment = Alignment.TopCenter,
                                offset = androidx.compose.ui.unit.IntOffset(0, -up),
                                onDismissRequest = { deleting = null },
                                properties = androidx.compose.ui.window.PopupProperties(focusable = true),
                            ) {
                                Box(
                                    Modifier.clip(RoundedCornerShape(10.dp)).background(Color(0xFFE84F51))
                                        .tap { g.deleteResult(session, r.id); deleting = null; bitmaps.remove(r.id); poll(g) }
                                        .padding(horizontal = 14.dp, vertical = 8.dp),
                                ) { Text("Delete", color = Color.White, fontSize = 14.sp, fontWeight = FontWeight.SemiBold) }
                            }
                        }
                    }
                }
                state.running?.let { run ->
                    Box(Modifier.size(66.dp).clip(RoundedCornerShape(10.dp)).background(Color(0xFF2A2A2A)).tap { g.cancel() }, contentAlignment = Alignment.Center) {
                        preview?.takeIf { run.preview != null }?.let { Image(it.second, null, contentScale = ContentScale.Crop, alpha = 0.65f, modifier = Modifier.size(66.dp)) }
                        ProgressRing(run.progress, Modifier.size(34.dp))
                    }
                    if (run.extracting) {
                        val what = when (run.extractKind) { io.github.artcraftandroid.procraft.core.LayerControl.SCRIBBLE -> "scribble"; io.github.artcraftandroid.procraft.core.LayerControl.DEPTH -> "depth"; else -> "line art" }
                        Text("Tracing $what…", color = Dim, fontSize = 13.sp, maxLines = 1)
                    }
                }
                state.error?.let { Text(it, color = WARN, fontSize = 12.sp, maxLines = 2, modifier = Modifier.widthIn(max = 260.dp)) }
            }
            // older results off to the left: a fade and a ‹ say so (newest are at the right)
            if (scroll.value < scroll.maxValue) {
                val bar = if (Pc.light) Color(0xF7F1F1F1) else Color(0xF0202020)
                Box(
                    Modifier.width(44.dp).height(66.dp).background(androidx.compose.ui.graphics.Brush.horizontalGradient(listOf(bar, bar.copy(alpha = 0f)))),
                    contentAlignment = Alignment.CenterStart,
                ) { Text("‹", color = Ink, fontSize = 26.sp, modifier = Modifier.padding(start = 2.dp)) }
            }
            }
            state.results.firstOrNull { it.id == target }?.let { r ->
                if (r.scaledFromWidth > 0u) Text("scaled up from\n${r.scaledFromWidth} × ${r.scaledFromHeight}", color = Dim, fontSize = 11.sp, lineHeight = 13.sp)
            }
            val againReady = last != null && state.running == null
            RoundButton("Again", againReady, { last?.let { run(vm, g, it) } }) {
                Icon(AgainIcon, null, tint = Ink.copy(alpha = if (againReady) 1f else 0.4f), modifier = Modifier.size(22.dp))
            }
            Pill("Apply", primary = true, enabled = target != null) {
                target?.let {
                    val frames = state.results.firstOrNull { r -> r.id == it }?.frames?.size ?: 0
                    val added = g.applyResult(session, it) != null
                    when {
                        frames > 1 && added -> vm.showNotice("Added $frames frames")
                        frames > 1 -> vm.showNotice("No room for $frames more layers", warning = true)
                        added -> vm.showNotice("Added as a layer")
                        else -> vm.showNotice("No room for another layer", warning = true)
                    }
                    // the new layer in the view-model's list
                    vm.refresh()
                }
            }
            Box {
                RoundButton("More", true, { trayMenu = !trayMenu }) {
                    Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) { repeat(3) { Box(Modifier.size(5.dp).clip(CircleShape).background(Ink)) } }
                }
                if (trayMenu) TrayMenu(state.results.firstOrNull { it.id == target }?.seed)
            }
            RoundButton("Tuck the results away", true, { tuck() }) { Chevron(up = false, Ink) }
        }
    }

    /** The tray's ··· menu over its button: the result's seed into the popover, and clearing all. */
    @Composable
    private fun TrayMenu(seedOf: ULong?) {
        // its foot 10 above the tray's top: the button (40) sits in the middle of the tray (96)
        val up = with(LocalDensity.current) { (40.dp + 28.dp + 10.dp).roundToPx() }
        androidx.compose.ui.window.Popup(
            alignment = Alignment.BottomEnd,
            offset = androidx.compose.ui.unit.IntOffset(0, -up),
            onDismissRequest = { trayMenu = false },
            properties = androidx.compose.ui.window.PopupProperties(focusable = true),
        ) {
            Column(Modifier.width(240.dp).clip(RoundedCornerShape(14.dp)).background(if (Pc.light) Color(0xF7FAFAFA) else Color(0xF7313135))) {
                val words = seedOf?.let { "Use the seed $it" } ?: "Use the seed"
                Text(
                    words, color = Ink.copy(alpha = if (seedOf != null) 1f else 0.4f), fontSize = 15.sp,
                    modifier = Modifier.fillMaxWidth().tap(seedOf != null) { seed = seedOf; trayMenu = false }.padding(horizontal = 16.dp, vertical = 14.dp),
                )
                Box(Modifier.fillMaxWidth().height(1.dp).background(if (Pc.light) Color(0x1F000000) else Color(0x1FFFFFFF)))
                Text(
                    "Clear all results…", color = Color(0xFFE84F51), fontSize = 15.sp,
                    modifier = Modifier.fillMaxWidth().tap { clearing = state.results.size; trayMenu = false }.padding(horizontal = 16.dp, vertical = 14.dp),
                )
            }
        }
    }

    /** The tray tucked away: its tab at the bottom centre, the shown (or newest) result and how many, or the run going. */
    @Composable
    private fun TrayTab(modifier: Modifier) {
        val run = state.running
        if (state.results.isEmpty() && run == null) return
        val words = when {
            run == null -> "Results · ${state.results.size}"
            run.extracting -> "Tracing ${when (run.extractKind) { io.github.artcraftandroid.procraft.core.LayerControl.SCRIBBLE -> "scribble"; io.github.artcraftandroid.procraft.core.LayerControl.DEPTH -> "depth"; else -> "line art" }}…"
            else -> "Generating · ${(run.progress * 100).toInt()}%"
        }
        val picture = (state.shown ?: state.results.lastOrNull()?.id)?.let { bitmaps[it] }
        Row(
            modifier.padding(bottom = 22.dp).height(42.dp).clip(RoundedCornerShape(21.dp))
                .background(if (Pc.light) Color(0xF7F1F1F1) else Color(0xF0202020)).tap { trayUpState = true }
                .padding(start = 7.dp, end = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            when {
                run != null -> ProgressRing(run.progress, Modifier.size(26.dp))
                picture != null -> Image(picture, null, contentScale = ContentScale.Crop, modifier = Modifier.size(28.dp).clip(RoundedCornerShape(6.dp)))
            }
            Text(words, color = Ink, fontSize = 14.5.sp, fontWeight = FontWeight.Medium, maxLines = 1)
            Chevron(up = true, Dim)
        }
    }

    /** One of the tray's round buttons (40 across), its glyph inside. */
    @Composable
    private fun RoundButton(label: String, enabled: Boolean, onClick: () -> Unit, glyph: @Composable () -> Unit) {
        Box(
            Modifier.size(40.dp).clip(CircleShape).background(RowFill).tap(enabled) { onClick() }
                .semantics { contentDescription = label },
            contentAlignment = Alignment.Center,
        ) { glyph() }
    }

    /** A small chevron, pointing up or down. */
    @Composable
    private fun Chevron(up: Boolean, colour: Color) {
        Canvas(Modifier.size(16.dp, 10.dp)) {
            val w = 2.2.dp.toPx()
            val (top, bottom) = if (up) size.height - w to w else w to size.height - w
            drawLine(colour, Offset(w, top), Offset(size.width / 2, bottom), w, StrokeCap.Round)
            drawLine(colour, Offset(size.width / 2, bottom), Offset(size.width - w, top), w, StrokeCap.Round)
        }
    }

    @Composable
    private fun Pill(words: String, primary: Boolean, enabled: Boolean, onClick: () -> Unit) {
        val alpha = if (enabled) 1f else 0.4f
        Box(
            Modifier.height(38.dp).clip(RoundedCornerShape(12.dp)).background((if (primary) Pc.Accent else RowFill).let { it.copy(alpha = it.alpha * alpha) })
                .tap(enabled) { onClick() }.padding(horizontal = 16.dp),
            contentAlignment = Alignment.Center,
        ) { Text(words, color = (if (primary) Color.White else Ink).copy(alpha = alpha), fontSize = 14.sp, fontWeight = FontWeight.Medium) }
    }

    @Composable
    private fun ProgressRing(done: Float, modifier: Modifier) {
        Canvas(modifier) {
            val w = 2.4.dp.toPx()
            val r = Size(size.width - w, size.height - w)
            drawArc(Color(0x55FFFFFF), 0f, 360f, false, Offset(w / 2, w / 2), r, style = Stroke(w))
            drawArc(Pc.Accent, -90f, 360f * done.coerceIn(0.02f, 1f), false, Offset(w / 2, w / 2), r, style = Stroke(w, cap = StrokeCap.Round))
        }
    }

    private fun Modifier.tap(enabled: Boolean = true, onClick: () -> Unit): Modifier = composed {
        clickable(remember { MutableInteractionSource() }, indication = null, enabled = enabled, onClick = onClick)
    }
}
