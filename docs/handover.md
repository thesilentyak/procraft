# ProCraft Diffusion: handover

A synopsis of what's been built, where everything lives, how to get a new build onto the tablet,
what's open, and how another AI (Gemini, or a later Claude) should pick the work up. Written
2026-12-01 (replaces the version of 2026-11-27).

---

## 1. What this is, in one paragraph

**ProCraft Diffusion** is a fork of **ProCraft** (an open-source, Procreate-like painting app for
Android tablets and desktop, written in Rust with a Kotlin/Compose Android front end and an egui
desktop front end). The fork adds AI image generation through **ComfyUI running on the user's
Windows PC**, plus a **pixel art and game-sprite toolset**: a pixel art canvas, AI sprites and
animation, AI in-betweening, named animations, sprite sheet export and import, a mask brush with
an Invoke-style box, and a **puppet pose maker** (split a character into parts, pose it, add the
pose as a frame).

The user is not a programmer. He wants maximum functionality with few options: sensible defaults
chosen for him, rare settings folded away, steps done for him. He tests on an Android tablet.

---

## 2. Where everything is

| What | Where |
|---|---|
| **The user's repository** (work here) | https://github.com/thesilentyak/procraft |
| **The main branch** | `main-diffusion` (the default). Never work on `main` (a plain copy of ProCraft's). |
| **The newest work** | branch `update/puppet` (see §3: `main-diffusion` is behind it) |
| The fork it came from | https://github.com/Hekel1989/procraft (remote `hekel`) |
| ProCraft itself (upstream) | https://github.com/artcraft-android/procraft (remote `upstream`) |
| Agent instructions (read first) | `AGENTS.md` in the repo root (`CLAUDE.md` is an identical copy; its rules apply to any AI) |
| Design documents | `docs/generation/` (AI generation, workflows, mask) and `docs/pixel-art/` (pixel art, animation, puppets) |
| Names of every part | `docs/generation/names.md` (add a name there before using it) |
| The user's plain guide to following ProCraft | `docs/fork-guide.md` |
| ComfyUI workflow starters | `dev/starters/*.json`, made by `dev/starters/make_starters.py` (the tests in `crates/diffusion/tests/workflows/` are their API-format copies) |
| The PC's ComfyUI | ComfyUI Desktop on Windows, `http://127.0.0.1:8188` on the PC; its workflows folder is `ComfyUI/user/default/workflows`, models and outputs in its shared folder |
| The tablet app | package `io.github.hekel1989.procraftdiffusion` (`.debug` for debug builds) |

---

## 3. Branches and builds

### 3.1 Where the branches stand (2026-12-01)

- **`update/puppet`** has everything: `main-diffusion` plus about a dozen commits (puppets P1–P3 and their
  fixes, the still-picture colour fix, the Character in a pose starter, the Backdrop parameter,
  size matching, this handover). The user's tablet runs its newest APK.
- **`main-diffusion`** stops before the puppets. When the user is happy with the test build,
  fast-forward it: `git switch main-diffusion && git merge --ff-only origin/update/puppet && git push`
  (only when he asks).
- Old test branches that can go: `update/mask`, `update/pixel-art`, `update/procraft-v0.0.8`
  (the cloud session couldn't delete them: a 403).

### 3.2 Getting a new build onto the tablet

**Every push to `main-diffusion` or to a branch named `update/…` builds the Android app on
GitHub.** Pushes that change only `docs/` or `.md` files don't build.

1. Push. On GitHub: **Actions** → **Build APK** → the newest run (about 8–11 minutes).
2. Open the run, **Artifacts**, download `procraft-diffusion-arm64-<commit>`, unzip, install the
   `.apk` on the tablet (its own browser works).
3. Every build is signed with the same public debug key (`dev/fork-debug.keystore`), so a new one
   **installs over the old one and keeps the artworks**. Never uninstall first: that deletes them.

A run sometimes fails on a download hiccup ("Could not find com.google.errorprone…"): re-run it
(`gh run rerun <id> -R thesilentyak/procraft --failed`); it isn't the code.

```bash
gh run list -R thesilentyak/procraft -b update/puppet -L 3
gh run watch <run-id> -R thesilentyak/procraft --exit-status
gh run view <run-id> -R thesilentyak/procraft --log-failed     # why it failed
gh workflow run "Build APK" -R thesilentyak/procraft --ref update/puppet
```

**Kotlin is only checked by that run** where there's no Android SDK: push, then watch it.

---

## 4. How to work on the code

### 4.1 The user's rules

- **Process: brainstorm → proposal → design → code**, each step agreed before the next. A bug fix
  or an obvious improvement inside an agreed feature can go straight to code; say what you did.
- **Keep it simple.** Prefer the plain solution that works.
- **The user decides genuine choices**: two or three options with a recommendation, in plain
  words with a concrete example. When the answer is obvious, pick it and say so.
- **Mobile first**: the tablet is the main target; the desktop follows.
- **Commit and push only when he asks.** He has been fine with a push to the `update/…` test
  branch after each built step, since that's how he gets the APK.
- **Keep hooks into ProCraft's own files thin**: new code in new files, connected by a line or two
  (`crates/core/src/lib.rs`, `touch.rs`, `desktop/src/ui.rs`, the layer menus are where they
  conflict).
- **Never put personal details in tracked files**: the repository is public.
- **Check your work before handing it over**: he has asked "did you test it?". Run the code on
  his real pictures where you can (see §6.3), and say plainly what was and wasn't tried.

### 4.2 Hard rules

- **Test generations use explicitly safe subjects** (landscapes, objects, animals) with
  `scenery, no humans` added; never an empty or vague prompt. His own characters (the goblin
  archer) are fine as references with a plain pose prompt.
- Never copy code from krita-ai-diffusion (GPL-3.0). Never host or ship model weights (Anima's
  and SnapRef's are non-commercial).
- The NSFW switch only changes tag suggestions, never what's generated.
- On the tablet: ask before uninstalling the app or changing security settings.
- No iPad support, ever.
- Read any custom node's code before installing it on his PC (SnapRef was read: no network, no
  shell, no file deletion).

### 4.3 Build and check

```bash
cargo fmt --all -- --check
cargo clippy -p procraft-diffusion -p procraft-core --features procraft-core/generation --all-targets -- -D warnings
cargo clippy -p procraft-desktop --all-targets -- -D warnings
cargo test -p procraft-diffusion
cargo test -p procraft-engine --lib
cargo test -p procraft-core --features generation --lib -- generation puppet touch::   # the full run is slow
cargo run --release -p procraft-desktop
```

- **Lints deny** `unwrap`, `expect`, `panic` and indexing (`a[i]`) outside tests: use `.get()`.
- rustfmt width 120. Doc comments are plain prose. Commits are semantic (`feat(pixel-art): …`,
  `fix(…)`, `docs(…)`, `tune(…)`) and end with a `Co-Authored-By` line.
- UniFFI: a `#[uniffi::export]` impl block can hold only `pub fn`s; private helpers go in a plain
  `impl` block. A new `TouchCommand` variant needs a branch in Kotlin's `CanvasSurfaceView.obey`
  and in `desktop/src/ui.rs`.
- Build with `CARGO_INCREMENTAL=0` where disk is tight.

### 4.4 Test failures that were there before (not ours)

- Desktop: `gallery::tests::a_narrow_window_puts_the_buttons_under_more_beside_a_whole_title`,
  `input::tests::a_1000_hz_pen_reaches_the_stroke_whole_once_a_frame`,
  `tests::the_title_is_looked_at_again_each_second_until_saved_and_sets_only_changes`.
- Core: `a_time_lapse_frame_waits_for_an_ended_strokes_end`, `tests::a_transform_s_box_is_found`.
- `ui::tests::an_artwork_left_is_held_by_nothing_in_the_interface` can time out in a full run.

### 4.5 Code layout

| Part | Where |
|---|---|
| Engine (pure, no GPU or UI) | `crates/engine/src/`: `pixel.rs` (palettes, backdrop keying, steadying, `match_size`), `puppet.rs`, `animation.rs`, `sprite_import.rs` |
| GPU renderer | `crates/gpu/src/canvas.rs` (generation and puppets draw into its overlay) |
| Core (UniFFI to Kotlin, used directly by desktop) | `crates/core/src/`: `generation.rs` (results, clean-up in `keep`), `generation_workflows.rs` (running a workflow), `generation_box.rs`, `mask_brush.rs`, `puppet.rs` |
| ComfyUI client and workflows | `crates/diffusion/src/` (`workflow.rs` reads and prepares a workflow) |
| Android UI | `android/app/src/main/java/io/github/artcraftandroid/procraft/` (`ui/PuppetUi.kt`); generation UI in `android/app/src/generation/` (`GenerationWorkflows.kt`, `GenerationMask.kt`) |
| Desktop UI | `desktop/src/` |

---

## 5. What's been built (synopsis)

### 5.1 AI generation (`docs/generation/`)

- **M1–M9**: the ComfyUI client; Generate on the tablet and desktop; sizes; selections; control
  layers (Line art, Scribble, Depth) with tracing; tag autocomplete; the companion CLI; styles as
  files with LoRAs, the Style Studio, trigger words; the results tray.
- **Custom workflows** (`09-…`, `10-…`): any ComfyUI workflow with the Krita marker nodes runs
  from the Generate popover. The **ComfyUI (live)** card follows the workflow open in ComfyUI on
  the PC; hold it and **Keep** to save it as a card. Parameters come from `ETN_Parameter` nodes;
  layers from `ETN_KritaImageLayer`.
- **M10, the mask and the box** (`11-…`, `12-…`): **Mask** is the selection tool's fifth way
  (paint what changes, soft, red); the **box** is what the model sees (Auto or dragged). Both
  work with every style and workflow (the AI panel's MASK & BOX part). Checked on the desktop;
  the box's touch handling was fixed after his tablet test (pinch and rotate now pass through).

### 5.2 Workflow starters (in `dev/starters/`, saved in his ComfyUI)

- Z-Image new picture / paint over; MiniMax new picture / edit.
- Pixel art (RD Flow 64); **Pixel art (Anima)** with a **Strength** slider (60–100 %: 100 % a new
  picture, lower keeps more of the canvas; 75–95 % is the useful range); Pixel art edit (MiniMax).
- **Pixel animation (MiniMax H3)**; **Pixel in-between** and **In-between (MiniMax H3)** (First and
  Last frame, middle frames inserted between them).
- **Character in a pose (Anima)**, new 2026-12-01: a layer with the character goes to **SnapRef**
  (an Anima reference adapter, installed on his PC: `custom_nodes/snapref`,
  `models/loras/snapref_v1a.safetensors`), the prompt says only the pose ("male, walking, side
  view"). Settings: **Keep style** (on: copy the drawing style too; leave on for pixel art),
  **Likeness** (SnapRef's strength, a log scale: 0 as trained, starts at 1, higher holds the
  outfit closer but can fight the pose), Colours, Palette (Auto by default here).
  Tried on his goblin: every pose followed; a cousin rather than an exact copy; Anima sometimes
  makes him female (say "male"); "walking" sometimes adds a ground line.

### 5.3 How the app cleans pixel-art results (matters for every pixel workflow)

On a pixel art canvas the app:
1. Picks a **backdrop colour** clear of the sprite (`pixel::backdrop_colour`: white unless the
   sprite has near-white, else the key colour farthest from it, blue for a green goblin) and lays
   the canvas and every picture layer on it.
2. Fills a hidden **`Backdrop`** text parameter, if the workflow has one, with that colour's name,
   so the prompt asks for "blue background" rather than always green (both Anima starters do).
3. Sends **no palette** to the snapper for stills (Auto and Paste are applied by the app), so
   pockets of backdrop between limbs come back in the backdrop's colour, then **keys the
   backdrop's whole family** (`backdrop_left_in`, `key_backdrop`), pockets included.
4. For a still from a workflow given a picture layer, **matches the size** to that layer's
   character (`pixel::match_size`: scaled to cover as many pixels, feet on the same row; a jump
   comes back standing on the ground) — fixes characters coming back at different sizes.
5. Snaps to the palette (Auto: the canvas's colours; Paste: the hex codes; Off: free).

Animations get the same steps plus steadying (`align_to`, `steady_wobble`, `mend`); see
`docs/pixel-art/04-animation-design.md`'s tuning notes for the history.

### 5.4 Pixel art and animation (`docs/pixel-art/`)

- Pixel art canvas (stage 1), animation parts A–C (AI animation, sprite sheet export with
  Aseprite JSON, named animations, Animate with AI…), sprite sheet import, AI in-betweening.

### 5.5 Puppets, a pose maker (`docs/pixel-art/08-puppet-design.md`; P1–P3 built 2026-11-30)

- Layers panel › a layer's options › **Make a Puppet** (pixel art or animated canvases; the
  puppet is a hidden group "Puppet" holding a copy, the original layer kept). **Open Puppet** on
  that group (or any part) reopens it; Frame options › **Edit Pose** on a frame made from a pose.
- The bar has three steps: **Parts** (paint over a part with a finger, shown red, or tap; **Make
  a part** with its kind; **Fill behind** for the hole; **Add drawing** for a swap part),
  **Joints** (dots guessed, drag to fix; **Hangs from**; the orange dot carries the rest), **Pose**
  (drag a part to turn it, the root to move all, near a dot to nudge; **Rest**, **Mirror**,
  **Drawing**, **Add as frame**, **Replace frame**). **Done** or Back closes.
- Desktop: hidden until P5. Desktop clippy and tests pass.

---

## 6. Where things stand, and what's next

### 6.1 The user's latest feedback

- **Character in a pose** "works decently well"; the size problem is fixed in the newest APK
  (not yet confirmed by him).
- **Puppets** don't work as well as he hoped. His notes (written into `08-puppet-design.md`'s
  "Next, from trying it", **not designed yet**):
  - turned parts **fall apart** (thin outlines break): turn a large copy, majority colour per
    pixel, mend holes;
  - attached pieces should **move together, weighted** (bend at the joints, recommended over
    Spine-style bones);
  - **drag the hips and the rest follows, feet planted** (inverse kinematics on two-piece legs);
  - **Clean up with AI** after Add as frame.
  He said he'd keep playing with it first.

### 6.2 Open items, roughly by priority

0. **The pose tool** (2026-12-22, branch `update/pose-tool`) replaces puppets on pixel art. To try on
   the tablet: does dragging feel right, is it quick enough, how often is the automatic skeleton
   right on new characters. Next: smooth art, Hold, choosing which way a limb swings
   (`docs/pixel-art/10-pose-tool-design.md`).
1. Confirm the newest APK on the tablet: size matching, the still-picture colour fix, the
   Backdrop fix (green characters).
2. Merge `update/puppet` into `main-diffusion` when he's happy (§3.1).
3. Character in a pose, step 2: an **exact-pose guide** (a puppet pose or a stick-figure sketch as
   an Anima LLLite control, so the reference sets who and the guide sets the pose). Needs the
   LLLite models on his PC (none there yet) and a test that SnapRef and LLLite work together.
4. Puppets: design the four wishes above with him, then build. P4 (In-between the poses), P5
   desktop, P6 (Segment Anything, Fill with AI) wait.
5. M10 on the tablet: mask and box checked on the desktop; the tablet is next.
6. His PC has big models (MiniMax H3 ~35 GB): switching between MiniMax and Anima has run Windows
   out of memory before ("hostbuf_file_reader_read failed"). Don't queue test runs while he's
   generating; close other apps if it recurs.
7. Leftovers on his PC he can delete: ComfyUI's `input/snapref_install` (~380 MB), and the test
   outputs `output/srtest`, `output/pupdiag`.

### 6.3 Testing tips that worked

- **Run workflows like the app does**: a small Rust harness using `procraft_diffusion::workflow`
  (`Workflow::parse`, `parameters`, `prepare`) turns a starter plus a PNG into the exact request,
  then post it to ComfyUI's `/api/prompt` with the `ETN_SendImageWebSocket` output swapped for
  `SaveImage`, and look at what comes back.
- **His recent runs**: ComfyUI's `/api/history` holds the graphs he ran (prompts, parameter
  values, seeds); rerun one with the same seed to see exactly what he saw.
- **Real pictures**: his goblin sprites are good test material for pixel-art changes.
- **Installing on his PC** without a direct download: ComfyUI's `/api/upload/image` accepts any
  file into its input folder (up to 100 MB a request: send big files in pieces and join them),
  then move it; check the published SHA-256.

---

## 7. A prompt to start another AI with

> You're continuing work on ProCraft Diffusion, the GitHub repository `thesilentyak/procraft`.
> The newest work is on branch `update/puppet` (`main-diffusion` is behind it). Read
> `AGENTS.md` (its rules apply to you), then `docs/handover.md`. The user is not a programmer:
> explain things in plain words, offer choices with a recommendation, and don't write code for a
> new feature without an agreed design. Commit and push only when he asks; a push to an
> `update/…` branch builds a test APK on GitHub Actions (Build APK), which is also the only check
> of the Kotlin. Start by asking how the newest test APK went (the Character in a pose workflow
> and the size matching), then ask whether he wants to design the puppet improvements in
> `docs/pixel-art/08-puppet-design.md` ("Next, from trying it") or the exact-pose guide for
> Character in a pose.
