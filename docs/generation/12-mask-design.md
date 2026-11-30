# The mask brush: design

Status: **design, waiting for the user's OK** (2026-11-29). From `11-mask-proposal.md` (agreed
2026-11-29): the brush paints **what changes**, it has an **Invert**, its edge is soft (on pixel
art too: the mask is an area for the model's attention, not art), and it **is the selection**.

---

## Part A: what you see

### A1. In the Generate popover

The popover's **SELECTION** part becomes **MASK**, and it's always there (today it shows only with
a selection):

- **No mask yet:** one full-width button, a brush icon and "Mask · paint what changes". A tap
  starts masking (A2).
- **A mask:** a row of three: **Edit** (back to masking), **Invert**, **Clear**. Under it, for a
  style, the modes as now (Fill, Add, Remove, Expand); a workflow card has no modes.

Animate with AI opens this same popover on the animation card, so the mask is there for it too:
paint what moves; the rest of every frame stays as drawn (already built, A5).

While the popover is open, the selection shows as the mask: a see-through red (about 45 %) over
what's painted, with no marching bands. Closed, the selection looks as it always does.

### A2. Masking

A tap on **Mask** (or **Edit**) tucks the popover away and puts the **mask bar** at the bottom
centre, where the Selection toolbar sits:

| Paint · Erase | Size slider | Invert | Clear | **Done** |
|---|---|---|---|---|

- What would paint now paints the mask instead (the pen; a finger too when fingers paint), in
  red. **Erase** takes red away. Two fingers still move and zoom the canvas; undo and redo work as
  ever, each stroke being one undo step called "Mask".
- The brush is round with a soft edge (solid to 60 % of its radius, then fading out), with no
  pressure: the same width all along, so a quick scribble covers an area evenly.
- **Size**: a slider, from 1 % to 40 % of the canvas's shorter side, starting at 8 % (on a 128 ×
  128 sprite that's about 10 pixels across; on a 2048 picture, 160). The circle shows on the
  canvas while it's dragged. It's remembered.
- **Invert** and **Clear** are the selection's own.
- **Done**, the AI button or Esc on the desktop brings the popover back.

### A3. Generate with a mask

As with a selection now: only the red part is redrawn; the result's edge fades with the mask's
soft edge. Anima's own path already grows, softens and blends the edge and matches the colours
(03-design B). The workflow starters that redraw part of a picture blend as A6 says.

### A4. Pixel art

The brush and the red are soft here too. When a result comes back onto a pixel art canvas, each
pixel is decided whole: the new pixel where the mask is at least half on, the old one elsewhere.
No half-transparent pixels, ever.

### A5. Animate with AI with a mask

Built 2026-11-29 (`04-animation-design`'s tuning notes): every frame keeps the sprite's own pixels
outside the mask, and the mask's red part moves. On pixel art, decided whole as A4 says. An
in-between is still only cut to the mask (its two ends differ).

### A6. Blending in the workflow starters

- **Z-Image "paint over"** (a real inpaint, `SetLatentNoiseMask`): the mask is grown by 2 % of the
  area's longer side (at least 8 pixels) and softened by half that before the noise mask, then the
  result is laid back over the original through that softened mask, as Invoke does, so the
  redrawn part runs into what's around it. Core ComfyUI nodes only (`GrowMask`, `MaskToImage`,
  `ImageBlur`, `ImageToMask`, `ImageCompositeMasked`), so nothing new to install.
- **MiniMax "edit"** and **"Pixel art edit"** redraw the whole area round the mask, seeing all of
  it, so they already fit together; the app keeps only the red part, its soft edge fading in.
- Anyone's own workflow does whatever it does with its Krita Selection node, as now.

### A7. Desktop

The same MASK part and mask bar in the egui popover. While masking: **[** and **]** change the
size, **X** swaps Paint and Erase, **Ctrl+I** inverts, **Enter** or **Esc** is Done.

---

## Part B: how it's built

### B1. Core: `crates/core/src/mask_brush.rs` (new)

- `#[derive(uniffi::Record)] pub struct MaskBrush { size: f32, erase: bool }`: size as a share of
  the canvas's shorter side.
- `#[uniffi::export] impl CanvasSession { fn set_mask_brush(&self, brush: Option<MaskBrush>) }`:
  on while masking, `None` when Done. Read by touch (B2).
- A stroke: dabs every quarter radius along the samples, each one laid into the selection's mask
  on the CPU (`max` to paint, `min` with its inverse to erase), with the falloff above; the
  touched rows sent to the GPU as the stroke goes (`Canvas::set_selection` with the dirty rows,
  or the whole coverage when that's simpler and fast enough on a 2048 canvas; measured on the
  tablet). An empty selection becomes a new one.
- Stroke end: one undo step through `Canvas::change_selection` with the coverage from before it,
  named "Mask".
- Tests: a dab's falloff; painting then erasing gives back nothing; a stroke is one undo step.

### B2. Hooks into ProCraft's files (kept thin)

- `crates/core/src/touch.rs`: `t.masking: Option<MaskBrush>` beside `t.selecting`; a new
  `Mode::Mask`, entered on down where a stroke would start when `masking` is set; move and up call
  `mask_brush`'s `stroke_to` and `stroke_end`. A line or two at each.
- `crates/core/src/selection.rs`: `SelectionDisplay::Mask`; `frame.rs` maps it to
  `SelectionLook::Wash(MASK_RED, 0.45)`.
- `crates/gpu/src/canvas.rs` + its shaders (`selection.wgsl`, `gles_shaders.rs`) and `scene.rs`:
  `SelectionLook::Wash(colour, opacity)`, drawn as Fill's mode with its colour and coverage times
  `opacity` (`v.w`, which Fill keeps at 1, so Fill doesn't change).
- `CanvasViewModel.kt` (where the selection's display is picked): the Generate popover open or
  masking → `SelectionDisplay.MASK`. `desktop/src/selection.rs` the same.

### B3. Results on pixel art

`Generation::start_run` makes the run's mask (the one results are cut by) whole on a pixel art
canvas: 255 from 128 up, else 0. What goes to the server stays soft. So `keep`'s cut and
`keep_outside` (A5) both decide each pixel whole, from one place.

### B4. Android: `GenerationUi.kt` and a new `GenerationMask.kt`

- The MASK part (A1) in the form, replacing the SELECTION label.
- `GenerationMask.kt`: the mask bar (Compose, in ProCraft's toolbar style), its state (masking,
  size, erase) kept in the generation UI object; size in `SharedPreferences("generation")`.
- Masking: the popover's panel closed, `session.setMaskBrush(...)`, the bar shown; Done clears it
  and opens Generate again. The no-op stub in `src/noGeneration/` gets nothing new.

### B5. Desktop: `desktop/src/generation.rs` and a new `desktop/src/generation_mask.rs`

The MASK part and the mask bar in egui, the keys in A7.

### B6. Starters: `dev/starters/make_starters.py`

Z-Image "paint over" gets A6's nodes; its fixture is made again; `workflow.rs`'s tests still find
what they look for.

---

## Part C: building it

### C1. Milestone M10, the mask brush, in steps

| Step | What | Checked by |
|---|---|---|
| 1 | Core: `mask_brush.rs`, the touch hook, undo, pixel art results decided whole | Unit tests |
| 2 | The red: `SelectionLook::Wash`, `SelectionDisplay::Mask` | The desktop by eye; GPU tests where ProCraft has them |
| 3 | Android: the MASK part, the mask bar | The tablet: a mask painted, inverted, cleared; Generate and Animate with it; a pixel art sprite |
| 4 | Desktop: the same, with keys | The desktop |
| 5 | The Z-Image starter's blending | A paint-over on the PC with a safe subject (a landscape: "a red barn, scenery, no humans") |

### C2. Decisions

- 2026-11-29: paint **what changes**, as Invoke does; Invert for the other way.
- 2026-11-29: the mask **is the selection**: no new layer, works with everything a selection
  works with, lasts as long as it does.
- 2026-11-29: soft everywhere, pixel art included; results on pixel art decided whole at half.
- 2026-11-29: no pressure, no opacity, one mask. Later if missed.
- 2026-11-29: Animate with AI already keeps the sprite outside the selection (built ahead).
