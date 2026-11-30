# The mask brush and the box: design

Status: **final**, agreed 2026-11-29; **built 2026-11-29** (M10), kept up to date as built. From `11-mask-proposal.md` and the
user's notes after the first draft (2026-11-29):

- the brush paints **what changes**, and Invert gives the other way;
- the selection tools all stay: **Mask is added to them**, a fifth way to select, so it works for
  anything a selection does and for every workflow and canvas;
- as in Invoke's canvas, a **box** holds all the model sees, set apart from the mask: the box round
  a face, the mask on one eye, and only the eye changes, drawn to fit the face;
- no Z-Image blending work (not used much).

---

## Part A: what you see

### A1. Mask, the selection tool's fifth way

The Selection toolbar's ways become **Automatic, Freehand, Rectangle, Ellipse, Mask**. With Mask
chosen:

- What would paint now paints the selection instead, shown as a see-through red (about 45 %) over
  what's painted rather than the marching bands. **Add** paints; **Remove** erases. **Invert**,
  **Clear**, **Feather**, **Save & Load**, **Copy & Paste** and the toolbar's Generate button work
  as with any selection.
- The brush is round with a soft edge (solid to 60 % of its radius, fading out from there), with
  no pressure: the same width all along, so a scribble covers an area evenly.
- Its size is the side bar's size slider, as for any brush (remembered on its own).
- Two fingers still move and zoom; undo and redo go stroke by stroke ("Mask").
- On a **pixel art** canvas the brush paints whole pixels, as every selection there has hard
  edges. What the model is given is softened on the way (A4), so the blending still happens.

A selection made with any of the other ways shows red too while the AI panel is open: a mask is
just a selection.

### A2. In the AI panel

The panel's **SELECTION** part becomes **MASK & BOX**, always there:

- **Mask**: a button that opens the selection tool on Mask (the panel tucking away); the
  selection toolbar's Generate button brings it back. With a mask there, beside it: **Invert** and
  **Clear**. For a style, the modes under it as now (Fill, Add, Remove, Expand).
- **Box**: **Auto** (ticked) or **Set…**. While the panel is open, the box shows on the canvas as
  a thin dashed frame, so it's always plain what the model will see.

### A3. The box

- **Auto** (the starting point, and back to it with a tap): the mask with room around it (as
  today's context box), or the whole canvas when there's no mask.
- **Set…** tucks the panel away and shows the box with handles at its corners and a grip in its
  middle: drag a corner to size it, the grip to move it. Only the handles take touches: two fingers
  still move, zoom and turn the canvas, one finger or the pen does nothing, and a tap on the canvas
  is Done (`CanvasSession::set_touch_view_only`). A small bar: **Whole picture**, **Auto**,
  **Done** (Esc on the desktop). It keeps inside the canvas; on pixel art it moves in whole pixels.
- The dashed box shows only when it isn't simply the whole picture (Auto with nothing masked
  isn't shown). Opening the panel again ends setting it.
- The box stays as set while the panel is used again and again, until Auto, or the canvas size
  changes.
- **Every** style and workflow uses it: the model is given only what's in the box, made at its
  best size (so a small box round a face gives the face the model's full detail), and the result
  comes back into the box, kept only where the mask is (the whole box without a mask).
- Animate with AI: the frames are the box's; outside the mask they keep the sprite's own pixels
  (A5).

### A4. Blending

- The model is given the mask softened: its edge grown by 2 % of the box's longer side (at least 8
  pixels) and blurred by half that. Anima's own path already does this and also blends the edge
  back and matches the colours (03-design B); the app does the softening for workflows, so every
  workflow's Krita Selection node gets a soft mask.
- The result is laid on through the mask, its soft edge fading in. On pixel art each pixel is
  decided whole: the new pixel where the mask is at least half on, the old one elsewhere.
- MiniMax's edit workflows see the whole box and redraw it to fit, so what's kept matches round
  it.

### A5. Animate with AI

Built 2026-11-29 (`04-animation-design`'s tuning notes): every frame keeps the sprite's own pixels
outside the mask, and the red part moves. With a set box, the same within the box. An in-between
is still only cut to the mask (its two ends differ).

### A6. Desktop

The same: Mask as the selection's fifth way (with its key, as the others have), the panel's MASK &
BOX part, the box's handles. **[** and **]** change the brush size, as for any brush.

---

## Part B: how it's built

### B1. Core: `crates/core/src/mask_brush.rs` (new)

- A stroke: dabs every quarter radius along the samples, laid into the selection's coverage on the
  CPU (`max` to add, `min` with its inverse to remove), with the falloff above; on pixel art each
  dab is the pixels its circle covers, at full. The changed rows go to the GPU as the stroke goes
  (`Canvas::set_selection`; measured on the tablet at 2048 × 2048, sent by the rows touched if the
  whole is too slow).
- Stroke end: one undo step through `Canvas::change_selection`, named "Mask".
- Its own size, kept in the app's prefs like a brush's.
- Tests: a dab's falloff; add then remove gives back nothing; pixel art dabs are whole; one undo
  step a stroke.

### B2. The box: `crates/core/src/generation_box.rs` (new)

- Per artwork, beside its results: `None` (Auto) or `[x, y, w, h]`.
- `Generation::box_of(session) -> GenerationBox { x, y, width, height, auto }` (Auto works it out
  as the run would), `set_box(session, Option<..>)`.
- Runs: the Anima path's context box and a workflow's `area` become the set box when there is one
  (`Workflow::area` takes it in place of its Krita Selection node's context and padding); the
  canvas picture, the layers and the mask are cut to it (`crop`, as today's area); results are
  placed at it. `keep`'s steadying and `keep_outside` take the reference cut to the box too (today
  they need the area at 0, 0).
- The softened mask for workflows (A4): grown and blurred in `generation_workflows.rs` before it
  goes as the Krita Selection's mask.
- Pixel art: the run's cut mask made whole (255 from 128 up), in `start_run`, from one place.

### B3. Hooks into ProCraft's files (kept thin)

- `touch.rs`: `SelectKind::Mask`; `Mode::Select`'s move and up call `mask_brush`'s `stroke_to`
  and `stroke_end` for it. The box's handles: while it's being set, a touch goes to
  `generation_box`'s drag first (a line, as the transform's touch does).
- `selection.rs` and `frame.rs`: `SelectionDisplay::Mask` → `SelectionLook::Wash(MASK_RED, 0.45)`.
- `gpu/src/canvas.rs`, its selection shaders and `scene.rs`: `SelectionLook::Wash(colour,
  opacity)`, Fill's mode with its colour and coverage times `opacity`. The box's frame and
  handles: drawn the way the transform box's are, from the rectangle core gives.
- Android: `SelectionKind.MASK` and its icon in `CanvasViewModel.kt` / `SelectionUi.kt`; the
  display picked as `MASK` with Mask chosen or the AI panel open; the side bar's size slider sets
  the mask's size with Mask chosen. Desktop: `desktop/src/selection.rs` the same.

### B4. Android: `GenerationUi.kt`, and `GenerationBox.kt` (new)

The MASK & BOX part; the box's bar while it's set. The no-op stub gets nothing new.

### B5. Desktop: `desktop/src/generation.rs`, and `desktop/src/generation_box.rs` (new)

The same in egui.

---

## Part C: building it

### C1. Milestone M10, in steps

| Step | What | Checked by |
|---|---|---|
| 1 | Core: the mask brush as a selection way, its undo, pixel art dabs | Unit tests |
| 2 | The red: `SelectionLook::Wash`, `SelectionDisplay::Mask` | The desktop by eye |
| 3 | The box in core: runs, crops, placing, the softened mask, animation within a box | Unit tests; a run on the PC with a safe subject |
| 4 | Android: Mask in the Selection toolbar, the panel's MASK & BOX part, setting the box | The tablet: a face boxed and one eye masked; a sprite's walk with its head unmasked |
| 5 | Desktop: the same | The desktop |

### C2. Decisions

- 2026-11-29: paint **what changes**, as Invoke does; Invert for the other way.
- 2026-11-29: Mask is **a fifth way of selecting**: the old ways all stay; it works wherever a
  selection does.
- 2026-11-29: **a box** for what the model sees, apart from the mask, used by every style and
  workflow; Auto unless set.
- 2026-11-29: soft brush; hard on pixel art like its other selections, the model given it softened;
  results on pixel art decided whole at half.
- 2026-11-29: no pressure, no opacity, one mask. Later if missed.
- 2026-11-29: no Z-Image blending work.
- 2026-11-29: Animate with AI already keeps the sprite outside the selection (built ahead).
- 2026-11-29, built: erasing takes away what it covers (painting keeps the most of the dab and
  what's there), so erasing along a painted stroke clears it. With Mask chosen, core reports the
  mask brush's size and width as the side bar's slider (`CanvasInfo`), so both apps' sliders and
  the desktop's [ and ] size it with no hooks of their own. A box set on a canvas since resized is
  Auto again. The box is drawn and dragged in the apps (Compose and egui overlays), not by core.
  Workflows are given the mask softened in `Workflow::prepare` (`soften`). The desktop's split top
  bar (Edit layout) had no AI button: fixed in `chrome.rs`.
