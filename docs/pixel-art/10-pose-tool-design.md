# Pose tool: design

A skeleton you place on a finished character and drag. It replaces the puppet tool. It works on pixel
art and on smooth art, and turns a few poses into an animation.

Status: **stages 1 and 2 built 2026-12-22**, with Fill between (stage 3) and painting corrections
(stage 4), on branch `update/pose-tool`. Not yet tried by touch on the tablet. Built differently from
below, or not yet:

- **Smooth art isn't drawn yet** (stage 5), so Pose is offered on pixel art canvases only, and
  animations that aren't pixel art keep Make a Puppet.
- **Hold** (a hand kept on a weapon), **which way a limb swings** between poses and **Both sides** aren't
  built. **Mechanical** joints come with smooth art.
- **The body behind an arm** needs no painting: `body_sides` in `skeleton_draw.rs` carries the body's
  edge on between the rows that show it.
- **Fill between** replaces the frames it filled in before, so it's pressed again after a pose changes.
- The engine gives the test page's results pixel for pixel (19 poses of three characters, before the
  body's edge was improved).

---

## Part 1: How it works for you

### The whole flow

1. **Layer menu › Pose.** The app copies the character, fits a skeleton to it and opens the tool. The
   original layer isn't touched.
2. **Skeleton.** Nudge any dot that is off. Most characters should need a few nudges, once.
3. **Pose.** Drag a hand, foot, the hips or the head. The rest follows, and planted feet stay put.
4. **Add pose** makes a frame. Repeat for each key pose.
5. **Fill between** draws the frames in between. Play it, then export as you do today.

There are no parts to cut out or name, and no holes to fill.

### On the screen

A bar along the bottom, as the puppet tool has now, with two steps instead of three.

| Step | Buttons |
|---|---|
| **Skeleton** | Drag · Insert joint · Extend · Remove joint · Paint to correct · Both sides |
| **Pose** | Drag · Add pose · Update pose · Fill between · Reset |

Tapping a dot shows only what applies to that dot:

- **Bend:** Hinge (elbows, knees), Smooth (tails, hair, capes) or Mechanical (robot joints).
- **Stay put:** keeps a foot or hand where it is while the body moves.
- **Hold:** fixes a hand to a weapon or to the other hand.
- **Flip bend**, and **In front / Behind**.

### Pixel art and smooth art

The app picks the drawing method from the canvas, so there is nothing to choose.

| | Pixel art canvas | Any other canvas |
|---|---|---|
| How it bends | Each pixel follows its bones | A fine mesh over the full-size picture |
| Edges | Crisp, the outline redrawn after turning | Soft, as painted |
| Colours | The character's own | As painted |

### The starting picture

A three-quarter A-pose with empty hands works best: arms a little away from the body, feet apart. When arms cross
the body, the tool still works but needs dots moved, some painting and a drawn-in arm. The app says so
when it opens on such a picture, rather than leaving you to find out.

**Make an open pose** (later) would send the character to your ComfyUI for a version in that pose. You
do this once per character.

---

## Part 2: What the tests showed

| | Goblin with sword | Gold boots | Cyborg | Metal legs |
|---|---|---|---|---|
| Art | Pixel, action pose | Pixel, open pose | Smooth, T-pose | Pixel, three-quarter, arms folded |
| Skeleton | Placed by hand | Automatic, 4 dots moved | Automatic, 8 dots moved | Placed by hand |
| Corrected | 663 of 2,449 pixels | None | 4 areas round the metal knees | Every region outlined by hand |
| Limbs drawn in | 2 | None | None (thigh tops filled by the tool) | 2 upper arms, 2 thigh tops, the dress behind the hands |

**Metal legs is the first three-quarter character** (2026-12-22). The view poses well: idle, talking,
wave, guard, punch and high kick all read. The automatic fit does not cope with it yet: it took the
folded arms for part of the body and put the hips at the knees.

It also showed four things the engine needs:

- **Hidden pieces belong to their limb** and sit just under it, so a thigh top stays under the dress.
- **What's behind an arm must be painted within the body's outline.** Guessing it from the colours to
  either side left streaks outside the body.
- **A waist joint that bends smoothly**, or the dress splits when she leans.
- **The far arm starts behind the body**, as planned.

The automatic fit was improved while testing the last two, so it is tuned on them. **It needs
trying on more characters before we can say how often it gets it right.**

**Known to be rough:** very short limbs in deep bends, tight tail curls, faces hidden behind a weapon,
and shading that turns with the limb.

**Not tested yet:** touch, speed on your tablet, soft painterly art, side and three-quarter views,
animals and other shapes, and AI cleanup of finished frames.

**Can't do:** turn a front view into a side view. That needs another picture.

---

## Part 3: What gets built, in order

Each stage ends in an APK you can try, except the first. We stop and adjust after each one.

| Stage | What you get | Done when |
|---|---|---|
| **1. Engine** | Nothing visible yet: fitting (three-quarter views too), dragging, joints and pixel drawing, moved from the test page into the app's engine | The three test characters give the same results as the test page |
| **2. Pixel art on the tablet** | Pose in the layer menu, both steps, Add pose, Update pose, drawing in a hidden limb | You pose gold boots by touch and it feels right |
| **3. Animation** | Fill between, with planted feet and held weapons staying put, and a way to choose which way a limb swings | A punch and kick made only on the tablet |
| **4. Hard characters** | Paint to correct, Hold | The sword goblin set up without my help |
| **5. Smooth art** | The mesh drawing, Mechanical joints | The cyborg on the tablet, keeping up with your finger |
| **6. Extras** | Hair, skirt and cape bones that swing on their own, then swappable hands (open, fist, grip) | A guard pose with fists |

Later, each with its own short design: Make an open pose, AI cleanup, the desktop version, and
controlling the tool through MCP.

**Fill between doesn't use AI**, so it needs no PC and works anywhere. In-between with AI stays for
motion a skeleton can't do.

---

## Part 4: Decisions for you

1. **What happens to the puppet tool?** I recommend that Pose replaces Make a Puppet in the menu.
   Puppets already in your artworks still open. Its code is removed later, once you don't need it.
2. **Merge ProCraft v0.0.9 first?** I recommend not yet. Users are reporting stylus and lag problems
   with it, and most of this work is in new files that can't clash. We merge a later release after
   stage 2 or 3.

**Decided 2026-12-22: three-quarter view**, standing on a side-on stage, as in the user's reference
(a *Unicorn Overlord* dialogue scene). Characters face left or right, mirrored to face the other way.
What that changes:

- **Fitting** is built and tested on three-quarter characters in stage 1. It has only seen front views.
- **Near and far limbs:** the far arm and leg start behind the body, the near ones in front, and the
  app works out which is which from the way the character faces.
- **The far arm is partly hidden** in this view, so drawing in a hidden limb moves from stage 4 to
  stage 2.
- **Skirts, capes, hair and shields** matter more in this style than for the test characters, so their
  bones come before swappable hands in stage 6.

---

## Part 5: For whoever writes the code

### Names (to add to `docs/generation/names.md`)

**Pose tool**, **Skeleton**, **Joint**, **Bone**, **Bend** (Hinge, Smooth, Mechanical), **Stay put**,
**Hold**, **Paint to correct**, **Fill between**. "Joint" and "Pose" exist for puppets; their entries
change to this meaning.

### Data

A new `skeletons` list in `Document`, saved in the artwork's JSON as `puppets` is, and empty for files
without it.

- **Skeleton:** the hidden source layer, its joints, the current pose, the poses kept with their
  frames, painted corrections and hidden limbs.
- **Joint:** id, parent, rest position, limb, bend type, mirrored partner, stay put.
- **Pose:** the root's offset, and for each joint its turn **relative to its parent**, plus bend
  direction and front/behind order. Turns, not positions, so saved poses survive joint edits and
  inserting a joint in a straight bone is exact.
- **Repairs on reading**, as for puppets: a skeleton whose layer is gone is dropped, as are poses whose
  frame is gone. Joints follow the canvas when it is cropped or resized (`Document`'s existing
  `follow` call).

### Where the code goes

| Part | File |
|---|---|
| Data, dragging, joint edits, in-betweens | `crates/engine/src/skeleton.rs` (new) |
| Fitting to a silhouette | `crates/engine/src/skeleton_fit.rs` (new) |
| Which pixel follows which bone, pixel drawing | `crates/engine/src/skeleton_draw.rs` (new) |
| Building the mesh and its weights | `crates/engine/src/skeleton_mesh.rs` (new, stage 5) |
| Drawing the mesh | `crates/gpu/src/skeleton.rs` and a shader (new, stage 5) |
| The session, exported to Kotlin | `crates/core/src/skeleton.rs` (new) |
| Android bar and dots | `android/.../ui/PoseUi.kt` (new) |

**Hooks into ProCraft's own files** follow the puppet tool's, which already touch the right places:
`document.rs`, `touch.rs`, `frame.rs`, `layers.rs`, `lib.rs`, `LayersPanel.kt`, `AppRoot.kt` and
`AnimationUi.kt`. No new kinds of hook are needed until stage 5.

### Drawing

- **Pixel art:** on the CPU into the canvas overlay (`set_overlay`), as puppets are now. The method is
  the test page's: spread outward from the bones, sample each pixel 3 × 3, layer by limb, then redraw
  the outline. This also replaces RotSprite's centre sampling, which broke diagonal outlines.
- **Smooth art:** on the GPU, since a full-size picture is too much to redraw on the CPU for each
  touch. Body and arms are one sheet and each leg is its own, with the thigh carried on under the
  clothes. A finished frame is read back into a layer.
- **Resting pose:** pixel art must match the source exactly. Smooth art may differ slightly at edges
  (15 of about 148,000 solid pixels in the test).
- Fitting and assigning pixels run off the interface's thread. On the PC they took about a second for
  the cyborg; the tablet is unmeasured.

### Checks

- **Engine:** bone lengths never change; planted feet don't move; inserting a joint in a straight bone
  moves no other joint; removing it restores the pose; every solid pixel follows a bone; the resting
  pixel pose is exact; a redrawn outline has no gaps.
- **Fitting:** a set of test characters with agreed joint positions, checked on every change. Changing
  one rule for one character has already moved the fit on others.
- **Core:** Pose, Add pose, Update pose and Fill between are each one undo step; saving and reopening
  keeps the skeleton and its poses.
- **CI:** the APK build runs no tests today. Add the engine's tests to it in stage 1.
- **By hand, on the tablet, each stage:** the characters named in Part 3.
