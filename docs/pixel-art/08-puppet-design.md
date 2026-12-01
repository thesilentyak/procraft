# Pixel art in ProCraft: puppets (design)

How the [puppet proposal](07-puppet-proposal.md) is built, as a **pose maker**: a character split
into parts (or drawn in parts), joined at its joints, and posed; each pose becomes a frame, exactly
as set, and **In-between with AI** ([09-inbetween-design](09-inbetween-design.md)) fills the motion
between the poses. The user's aim (2026-11-30): rig a character to pose its key moments precisely,
then let the AI animate between them, so the whole animation goes where he wants.

The proposal's principles hold: new files with thin hooks, mobile first, the steps done for the
user, every guess changeable afterwards.

Status: **agreed** 2026-11-30 (rewritten as the pose maker, option A, from the first draft of
2026-11-27 with its timeline and baking; Gemini's review folded in). P1–P3 built 2026-11-30 (engine, core,
Android; see "As built" below); P4 (In-between the poses) waits, as the user asked, the frame strip's
In-between with AI… doing each pair meanwhile. Parts A–F are
written to go to ProCraft; G and H (the AI and the PC's help) are this fork's.

## A. What's kept, and where

### A1. The puppet in the artwork

- A puppet is a **layer group** (the **puppet group**) and an entry in the document's new
  `puppets` list (`Document::puppets`, saved in the artwork's JSON like `animation`; a file
  without it has none). The group is **hidden** while not being worked on, so it isn't a frame
  (Animation Assist's frames are the visible top-level layers) and doesn't show in the picture.
- Its **parts** are the group's members: a paint layer is a part; a group inside it is a **swap
  part**, each of its layers an alternative drawing (a fist, shut eyes). The parts' order in the
  group is their drawing order.
- New engine module `crates/engine/src/puppet.rs`:

```rust
pub struct Puppet {
    pub group: LayerId,
    pub parts: Vec<Part>,
    pub pose: Pose,                // the pose being worked on, kept so the mode reopens on it
    pub frames: Vec<PoseFrame>,    // the frames made from poses, so a frame's pose can be taken up again
    pub pixel_steps: bool,         // whole pixels and RotSprite (set from the canvas when made)
}
pub struct Part {
    pub layer: LayerId,            // the part's layer, or its swap group
    pub kind: PartKind,            // Head, Body, Arm, Hand, Leg, Foot, Tail, Other (its name)
    pub joint: [f32; 2],           // the point it turns about, in canvas pixels, at rest
    pub parent: Option<LayerId>,   // the part it hangs from; none for the root
}
pub struct Pose(pub Vec<PartPose>); // one for every part
pub struct PartPose {
    pub layer: LayerId,
    pub turn: f32,                 // degrees, about the joint, relative to its parent
    pub shift: [f32; 2],           // canvas pixels, relative to its parent
    pub drawing: Option<LayerId>,  // a swap part's drawing showing
}
pub struct PoseFrame {
    pub frame: LayerId,            // the frame's layer
    pub pose: Pose,
}
```

- **Repairs on reading** (as `Animation::repaired`): parts whose layer is gone are dropped (their
  children hang from the dropped part's parent); a group member without a part gets one (kind
  Other, joint its centre, parent guessed); a pose's missing parts are made at rest; pose frames
  whose layer is gone are dropped; a puppet whose group is gone is dropped.
- Layers made, deleted or moved in and out of the group by the layers panel are picked up by the
  same repair, so the panel stays the place to reorder or remove parts.
- **The canvas resized or cropped**: joints are kept in canvas pixels, so when the canvas's origin
  moves (Crop & Resize, or grown for a pose, E2) every puppet's joints move by the same amount
  (`Puppet::offset`, one line in the document's resize). Turns and shifts are relative and stay as
  they are.

### A2. Names

`names.md` gets: **Puppet**, **Puppet group**, **Part**, **Swap part**, **Joint**, **Root**,
**Pose**, **Pose frame**, **Puppet mode** with its three steps **Parts**, **Joints**, **Pose**,
**Fill behind**, **Add as frame**, **Replace frame**, **In-between the poses**.

## B. Making a puppet

- The **layer options menu** (`LayersPanel.kt`, `desktop/src/layers.rs`) gets **Make a Puppet**,
  for a paint layer or a group (not a mask, a text layer, or a group already a puppet). A puppet
  group's menu has **Open Puppet** in its place.
- **From a paint layer** (a finished character): a new group named "Puppet" takes a copy of the
  layer, renamed "body" inside it (the layer itself stays, the frame it was), and puppet mode
  opens at **Parts**.
- **From a group** (drawn in parts): it becomes the puppet group as it is, its members parts,
  joints and parents guessed (C3), and puppet mode opens at **Joints** to check them.
- One undo step: Make a Puppet undoes the group, the entry and the mode together.
- **A frame's Frame options** gets **Edit Pose** when the frame is a pose frame: puppet mode opens
  at Pose with that frame's pose, so changing it and tapping **Replace frame** redoes the frame.

## C. Puppet mode

A mode over the canvas, like the transform tool's: the side bar and the top bar's tools stay, the
frame strip makes way for the **puppet bar** along the bottom. At the bar's left, the three steps
as segments: **Parts · Joints · Pose**, any of them chosen at any time; at its right, **Done**,
which hides the group again and leaves the mode. The canvas shows the puppet alone: the artwork's
solo is set to the puppet group while the mode is open (and given back after).

### C1. Parts

The picture at rest; the drawing tools work on the current part as anywhere else (the group made
visible for the step).

- **Pick**: the bar's first button, on by default in this step. A tap selects the part under the
  finger (D1), joined to what's selected (more taps add; the selection tools' Subtract, the
  Freehand lasso and the Mask brush tidy it, or paint a part outright). **Clear** beside it drops
  the selection to start the next part afresh.
- **Make a part**: what's selected moves (cut) from the layer it's on to a new layer inside the
  puppet just above it, and a small sheet asks what it is: chips **Head, Body, Arm, Hand, Leg,
  Foot, Tail, Other**, a part named e.g. "arm 2" if there's an "arm" already. Then the gap it left
  is shown (D2) and **Fill behind** is offered.
- **Fill behind**: fills the gap the last part left in the layer under it (D2). With the
  generation feature and a server, a second button **Fill with AI…** opens the Generate popover
  with the gap selected (H2).
- **Add a drawing** (a part's menu, from its chip in the bar or a long press on it): makes the
  part a swap part, its layer copied as a second drawing to change. More drawings the same way.
- The bar's **parts list** (a chip per part, in drawing order, tap to make it current) shows
  what's been made; the layers panel shows the same layers.

### C2. Joints

The picture at rest with a dot at each joint and a thin line from each part's joint to its
parent's; the current part's outline lit.

- **Guessed** when parts are made or the step opens with parts that have none (C3), never changed
  by later guesses once the user has moved them.
- **Drag a dot** to move the joint (snapped to pixel corners and middles on pixel art).
- **Tap a part** to make it current; the bar shows its name, kind and **Hangs from**: a chip row of
  the other parts (and **Nothing** for the root). One part is the root; making another the root
  hangs the old root from it.

### C3. The guesses

- **Root**: the part with the most pixels (or the kind Body, if one is).
- **Parent**: for each other part, the part it touches most along its edge (pixels within 2 of each
  other), preferring parts nearer the root; ties to the root. No loops: parts are hung in order of
  their distance (in touches) from the root.
- **Joint**: the middle of where it touches its parent; with nothing touching, the point of the
  part nearest the parent.
- The guesses don't use kinds beyond the root, so a creature's tail or a balloon works as well as
  an arm.

### C4. Pose

The posed puppet, drawn live (E), its joints as dots.

- **Posing**: a drag on a part turns it about its joint (the angle between where the drag started
  and where it is, seen from the joint); a drag on the **root** moves the whole puppet; a drag on a
  part's **dot** shifts that part (a nudge, whole pixels on pixel art). A swap part's tap shows its
  drawings as chips; picking one sets it. Two fingers still move and zoom the canvas.
- **Rest** on the bar puts every part back at rest; **Mirror** swaps left and right (each part
  takes its partner's turn, partners found by name: "arm" and "arm 2"), handy for a walk's second
  step.
- **Ground line and ghost**: a dashed line at the rest pose's lowest pixel (where the feet stand),
  so a crouch or a jump is easy to judge; and the frame before the current one shown faint under
  the pose (Animation Assist's onion skin), so each pose follows on from the last.
- **Add as frame**: the pose drawn into a new frame after the current one (inside the same
  animation), which becomes current, so the next pose is set against it; kept as a pose frame.
  The notice says "Pose 3 added".
- **Replace frame** (when the current frame is a pose frame): the frame redrawn from the pose.
- **Undo**: every posing drag, joint drag, part made, Add as frame and Replace frame is one undo
  step (the document's own), so the usual two-finger tap and the undo button work.

## D. Splitting a picture

### D1. Picking a part (engine: `puppet::pick`)

- **Pixel art**: the sprite's **outline colours** are those making up most of its silhouette's edge
  (pixels beside transparency): usually the one dark outline colour, sometimes two. From the tapped
  pixel (or the nearest pixel not of an outline colour, within 3 pixels) a flood spreads through
  pixels not of an outline colour (4 neighbours); then the outline pixels touching what it reached
  (8 neighbours) are added. So a tap inside an outlined arm takes the arm and its outline. Where an
  arm lies over the body with no outline between them, the flood runs into the body: Subtract or
  the Mask brush's erase cuts it back.
- **Other pictures**: Automatic Selection at the tap (`ColourFlood`, threshold 20%), or the PC's
  segmenting when there is one (H1).

### D2. Filling behind (engine: `puppet::gap`, `puppet::fill`)

- **The gap** is what the part took out of the layer under it that the rest of that layer would
  have covered: the cut area, within the rest's silhouette once that's closed (a dilation then an
  erosion by 3 pixels on pixel art, by 1% of the picture's side otherwise) with its holes filled.
  An arm hanging beside the body leaves no gap; an arm across the chest leaves one.
- **Fill behind** gives each gap pixel the colour of the nearest pixel of the rest that isn't an
  outline colour (outline colours only where there's no other within 6 pixels), nearest first, so
  the body's own shading runs into the gap. On pixel art it uses the sprite's colours only. One undo
  step. It's rough on purpose: the hidden part only shows when the part turns, and the user can
  touch it up or use the AI.

## E. Drawing a pose (engine: `puppet::draw`)

### E1. Where each part goes

Each part's **place** is its parent's place, then a turn of `turn` about its rest joint, then
`shift`: a 2 × 3 matrix chained from the root. On pixel art each part's place is rounded so its
joint lands on a whole pixel.

### E2. Drawing

- Each part's pixels (its layer, or its swap drawing's) read once when the mode opens or the part
  changes, kept on the CPU; drawn into one RGBA picture the size of the puppet's reach (the union
  of every part's posed box), back to front in drawing order.
- **Not turned**: copied as they are, moved by whole pixels.
- **Turned, pixel art**: **RotSprite**, our own code from its published description: the part
  scaled up ×8 by three passes of Scale2x (EPX), turned with nearest sampling about its joint, then
  brought down ×8 by taking each 8 × 8 block's middle. Scale2x and nearest sampling make no new
  colours, so a turned part keeps the sprite's colours exactly. Cached per part and angle (to 0.5°).
  Before it, every see-through pixel is made fully clear (`[0, 0, 0, 0]`), so colours hidden under
  zero alpha don't count as edges or leak out when turned. Turns of exactly 90°, 180° and 270° are
  plain pixel turns.
- **Turned, other art**: bilinear sampling, premultiplied.
- **Live**: the picture goes to the canvas as its **overlay** (`set_overlay`, as a generated
  result's preview), in canvas pixels at the reach's place; the puppet group stays hidden under
  it. Redrawn on each posing drag event: for a 64-pixel sprite well under a millisecond, for a
  1000-pixel part a few milliseconds.
- **Into a frame** (Add as frame, Replace frame): the same picture, laid on a new transparent
  layer the canvas's size. If the pose reaches past the canvas, the canvas **grows** on the sides
  it passes, with 4 pixels to spare (as a sprite sheet import does, within `pixel::MOST_EDGE` on
  pixel art; past it, what reaches beyond is cut off and the notice says so), the puppets' joints
  moving with it (A1).

## F. Poses and frames

- Pose frames are ordinary frames: they play, export and take Animation Assist's onion skin as any
  other. Painting on one is fine; Replace frame redraws it from the pose (asking first when the
  frame has been painted on since).
- A pose frame keeps its pose until the frame is deleted (A1's repair forgets it then).

## G. In-between the poses (this fork, with the generation feature)

The step the pose maker is for. On the puppet bar (Pose step) and in the frame strip's Frame
options, **In-between the poses…**:

- **Which frames**: the pose frames of the animation holding the current frame, in order (other
  frames in that animation, if any, are left as they are). With fewer than two, it says so.
- A small sheet: **Frames between** (1 to 8, starting at 3), **Loop back to the first** (on: for
  an idle or a walk, the last pose leads round to the first; off: an attack or a jump ends on its
  last pose), the prompt (optional, a short move hint such as "walks forward"), and **Start**.
- It uses the in-between card (Pixel in-between on a pixel art canvas, In-between otherwise; the
  kept card, else the live one; with none, it says to keep one first, as Animate with AI does).
- **Runs one after another**, a pair at a time, each with the pair's two frames as First frame and
  Last frame. Each result is **applied as it comes** (inserted between its pair, as Apply does
  today) and also kept in the results tray, so any pair can be looked at, undone (one undo step a
  pair) and run again on its own with In-between with AI… The notice shows "In-betweening 2 of 4".
  Cancel stops after the pair running.
- Core: `Generation::inbetween_poses(session, card, pairs, frames, prompt)` keeps the list and
  starts the next run when one is applied, so both apps share it.

## H. The PC's help (this fork, with the generation feature)

### H1. Segmenting

- When the server has `Sam2Segmentation` (kijai's `ComfyUI-segment-anything-2`, whose loader
  downloads its model by itself), a tap on a picture that isn't pixel art sends a small graph
  (`crates/diffusion/src/segment.rs`, as the depth tracer's): the picture (the layer, at most 1024
  on its longest side), `DownloadAndLoadSAM2Model`, and the tap as `coordinates_positive`; the mask
  comes back and is joined to the selection as a pick is. "Finding the part…" shows meanwhile.
  Without the node, or with no server, D1's way is used.
- Pixel art keeps D1's way even with the node: outlines are a surer guide on small sprites.

### H2. Fill with AI

- **Fill with AI…** selects the gap (grown by 2 pixels) and opens the Generate popover on the
  layer under the part, as Generate on a mask does today (the mask and box of M10), the prompt left
  as the user had it. No new workflow.

### As built (P2–P3, 2026-11-30)

Where the build differs from the sections above, or settles what they left open:

- **Make a Puppet** shows in the layer menu on a pixel art canvas or one with an animation (a
  plain painting's menu stays as ProCraft's). The desktop hides the row until P5.
- **The canvas shows the puppet alone** only while drawing the screen: the document's own solo and
  the group's hidden switch are left as they are (so nothing about the artwork changes by opening
  the mode), and strokes go into the puppet's layers while the mode is open (Parts and Joints).
- **The bar** (`PuppetUi.kt`, the selection toolbar's look): Parts has Pick, Clear, Make a part
  (its kinds in a popover, chosen before the cut), Fill behind and Add drawing; Joints has Hangs
  from (a popover of the other parts and "Nothing (it carries the rest)"); Pose has Rest, Mirror,
  Drawing (a swap part's drawings), Add as frame and Replace frame. Done is last; Back closes too.
  The bar steps aside while the selection tool is open, so a lasso can tidy a part.
- **The current part** is the one last made, or the one tapped in Joints and Pose (a tap in Parts
  picks). There's no chip row of parts yet: the layers panel lists them.
- **Dots** take a touch within 14 points; in Pose a drag near a dot shifts that part, elsewhere on
  a part turns it, on the root moves the puppet. Whole degrees and whole pixels on pixel art.
- **Painting a part** (found trying it on an AI goblin, whose arm, body and face run together
  with no outlines between them: a tap took the whole character). With Pick on, a drag paints
  the part as the Mask brush does (red, the side bar's size), and a tap picks by outlines, then by
  colour, only when that finds a part (under 40 % of the puppet), else adds a dab. Picking reads
  the whole puppet at rest, and Make a part cuts from the part holding most of what's selected.
- **Fill with AI** (H2) waits for P6; the core already selects the gap (`puppet_select_gap`).
- **Edit Pose** opens with the frame itself as the ghost, so the old pose shows faint under the
  new one.

### Next, from trying it (2026-12-01, not yet designed)

The user's notes after posing his own sprites; to be designed together before building:

- **Pixels fall apart when a part turns**: thin lines (one-pixel outlines) break up. Turn a large
  copy and give each pixel the colour covering most of its square, then mend one-pixel holes.
- **Attached pieces should move together, weighted**: near a joint the pixels blend between the
  two pieces (a rubber elbow), so a part bends out of the one it hangs from instead of swinging as
  a cut-out, and the seam behind it mostly goes ("bend at the joints", recommended over full
  Spine-style bones, which tend to drag the wrong pixels on small AI sprites).
- **Drag the hips and the rest follows, feet planted**: inverse kinematics on two-piece legs
  (thigh and shin), so dragging the hips down bends the knees instead of sinking the feet.
- **Clean up with AI**: after Add as frame, the AI redraws the posed frame at a moderate strength
  on the sprite's colours, hiding what's left of the cut-out look.

## I. Milestones

- **P1, engine** (`puppet.rs`, with tests): the data and its repairs and offset; the guesses;
  placing and `draw` with RotSprite and bilinear; `pick`; `gap` and `fill`.
- **P2, core** (`puppet.rs` in `crates/core`, exported): make, open and close (solo, overlay), pick,
  make a part, fill, joints, posing, rest, mirror, Add as frame, Replace frame, Edit Pose, the
  canvas growing; `Document`'s `puppets` field (the one hook into `document.rs`).
- **P3, Android**: Make a Puppet / Open Puppet in the layer menu, Edit Pose in Frame options; the
  puppet bar and its steps (`android/.../ui/PuppetUi.kt`), drags on the canvas routed to the puppet
  while the mode is open.
- **P4, In-between the poses** (core and Android): the sheet, the runs one after another.
- **P5, desktop**: the same (`desktop/src/puppet.rs`).
- **P6, the PC's help**: segmenting and Fill with AI.

## J. Checks

- Engine: a puppet's repairs (a deleted part, a new layer in the group, a deleted pose frame);
  joints moved with the canvas's origin; the guesses on a drawn figure (body root, arms and legs
  hung from it, joints where they touch); placing chained from the root; RotSprite turning a
  1-pixel outline line keeps it one pixel thick and adds no colours, 90°, 180° and 270° match plain
  pixel turns exactly, and a colour hidden under zero alpha never shows; `pick` takes an outlined
  arm whole; `gap` empty for an arm beside the body, filled for one across it; `fill` uses only the
  sprite's colours.
- Core: make from a layer and from a group (one undo each); Add as frame makes a frame after the
  current one in its animation with the pose drawn; Replace frame redraws it; Edit Pose takes the
  frame's pose up again; a pose reaching past the canvas grows it, joints moving with it; Mirror
  swaps the partners' turns.
- In-between the poses: the pairs (and the loop pair) found from the pose frames; each result
  inserted between its pair; Cancel stops after the pair running.
- On the tablet: the goblin split into head, body, arms and legs, four poses of a walk added as
  frames, then In-between the poses with Loop back on; played and exported as a sprite sheet.

## K. Decisions

| Date | Decision |
|---|---|
| 2026-11-27 | Flat 2D; joined parts; swaps in the first version (brainstorm, 06) |
| 2026-11-27 | Parts can come from an existing picture: tap to pick, Make a part, Fill behind (proposal, 07) |
| 2026-11-27 | The puppet is a hidden group plus a `puppets` entry in the document; the layers panel stays the place to reorder and remove parts |
| 2026-11-27 | Live posing draws on the CPU into the canvas overlay; RotSprite on pixel art, bilinear otherwise |
| 2026-11-30 | **A pose maker** (the user's option A): poses become frames exactly as set, and AI in-betweening fills the motion between them; the first draft's move timeline, easing and baking are left out for now |
| 2026-11-30 | In-between the poses runs a pair at a time, applying each as it comes; Loop back to the first is a switch, on by default |
| 2026-11-30 | From Gemini's review: a ground line and the frame before shown faint while posing; the canvas grows when a pose reaches past it; joints move with the canvas's origin; Clear beside Pick; RotSprite clears hidden colours first and turns right angles exactly |
| 2026-11-30 | The Mask brush (M10) works for picking parts too: paint a part, then Make a part |
| 2026-11-30 | Agreed; build P1–P3 first, P4 (In-between the poses) later |
| 2026-11-30 | Built P1–P3; Make a Puppet only on pixel art or animated canvases; the puppet shown alone at draw time, the document untouched |
