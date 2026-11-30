# The mask brush: proposal

Status: **final** (agreed 2026-11-29); the design is `12-mask-design.md`. Agreed so far in conversation: the
mask brush paints **what changes** (as in Invoke), and it has an **Invert**. It replaces the
earlier idea "Keep still" (`docs/pixel-art/04-animation-design.md`), which is the same thing seen
from the other side.

## Why

Telling the AI which part to change is the most common thing people do with it. Today that's the
selection tool: drawing a freehand loop or tapping with Automatic, then going back to Generate.
Painting the part instead, with the pen, is quicker and closer to how artists think, and Invoke
showed it works for any model: the painted part is redrawn and blended into the rest, even with
models that were never made for editing.

The first use that asked for it: animating a sprite while its head stays exactly as drawn
(2026-11-29, the monk's walk).

## What it is

- A **Mask** button in the Generate popover, and on the Animate with AI sheet. It turns the pen
  into the **mask brush** until **Done**: painting lays a see-through red over what the AI may
  change. A size slider; **Erase** (a toggle) takes paint away; **Invert** swaps painted and
  unpainted; **Clear** takes it all away.
- **It is the selection.** The brush paints into the canvas's selection, shown in red while the
  popover is open instead of marching ants. So everything that already works with a selection
  works with the mask at once: Generate's Fill, Add, Remove and Expand, every workflow with a
  Krita Selection node, Animate with AI, and the selection tool's own Invert and Feather. Someone
  who prefers the selection tool keeps it; a loop drawn with it shows red in the popover too.
- **Generate** redraws only the red part and blends it in. Anima's selection path already does
  what Invoke does (the mask grown and softened, the edge redrawn into its surroundings, the
  colours matched: 03-design B). The mask brush's own edge is soft, so the blend is gentle.
- **Animate with AI** moves only the red part; every frame keeps the rest pixel for pixel as it
  was drawn. *(Built ahead, 2026-11-29: a selection while animating already does this.)*
- **Pixel art**: the mask is a rough area for the model's attention, not part of the art, so the
  brush is soft here too (the user, 2026-11-29). The blending happens where the model works: the
  sprite goes to it blown up to about a megapixel, the soft mask with it, grown and softened
  there like any picture's, so the redrawn part blends in. Snapping back to the canvas's pixels
  and colours turns that blend into whole pixels on the palette, and where the result is put back
  each pixel is decided whole (the new one where the mask is at least half on, the old one
  elsewhere): no half-transparent pixels.
- Workflows decide their own blending. The starters that take a selection (Z-Image's "paint over",
  MiniMax's "edit") get the same grow, soften and blend-back steps as Anima's path, so they blend
  too.

## What it isn't

- Not a new kind of layer. The mask lasts as long as a selection does: it stays while you
  generate again or try another prompt, and goes when you clear it or select something else.
- No mask opacity, no several masks, no saved masks. These can come later if they're missed.

## Open question for the design

- On the desktop, the same button and brush; Ctrl+I inverts while masking.

## Next

After the user's OK: `12-mask-design.md` (where the button sits on the tablet and the desktop, the
brush's look, how the red is drawn over the canvas, the milestones), then code.
