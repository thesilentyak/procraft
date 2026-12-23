//! The pose tool (docs/pixel-art/10-pose-tool-design.md): a finished character given a skeleton,
//! posed by dragging it, each pose drawn into a frame, and the frames between filled in. The
//! skeleton and the pixels are the engine's (`skeleton`, `skeleton_fit`, `skeleton_draw`); here
//! are the touches, the undo steps and the frames.

use procraft_engine::animation;
use procraft_engine::document::{LayerId, LayerKind, Place};
use procraft_engine::geom::{IRect, Vec2};
use procraft_engine::puppet::{Drawn, bounds, on_canvas};
use procraft_engine::skeleton::{Hidden, Joint, JointId, Limb, Point, Pose, Run, Skeleton};
use procraft_engine::skeleton_draw::Flesh;

use crate::puppet::{premultiplied, straight};
use crate::{CanvasSession, State};

/// How near (points) a touch must come down to a joint's dot to take it.
const DOT_REACH_PT: f32 = 24.0;
/// How near (points) a tap must be to a bone to put a joint into it.
const BONE_REACH_PT: f32 = 24.0;
/// The correcting brush's radius, points.
const BRUSH_PT: f32 = 9.0;
/// How faint the frame before shows under a pose.
const GHOST: u32 = 77;
/// How much of a bone's colour shows over the character while correcting.
const TINT: u32 = 165;
/// The most frames put between two poses.
const MOST_BETWEEN: u32 = 12;

/// Poses whose frames are next to each other.
type PoseRun = Vec<(LayerId, Pose)>;

/// The pose tool's steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum PoseStep {
    Skeleton,
    Pose,
}

/// What a touch does in the Skeleton step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SkeletonTool {
    /// Moves a joint.
    Move,
    /// Puts a joint into the bone tapped.
    Insert,
    /// Grows a bone from the chosen joint to where is tapped.
    Extend,
    /// Paints pixels onto the chosen joint's bone.
    Correct,
}

/// A joint as the dots over the canvas show it.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PoseJointView {
    pub id: u32,
    pub name: String,
    pub parent: Option<u32>,
    /// Where it is now, canvas pixels.
    pub x: f32,
    pub y: f32,
}

/// What can be changed about the chosen joint, and how it is.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PoseJointOptions {
    pub id: u32,
    pub name: String,
    pub smooth: bool,
    pub planted: bool,
    /// It's on a limb: it folds, draws in front or behind, and can be drawn where it's hidden.
    pub limb: bool,
    pub in_front: bool,
    pub hidden_drawn: bool,
    pub removable: bool,
}

/// What the pose tool shows.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PoseToolView {
    pub group: u64,
    pub step: PoseStep,
    pub tool: SkeletonTool,
    pub joints: Vec<PoseJointView>,
    pub current: Option<PoseJointOptions>,
    /// The frame poses go after was drawn from this skeleton (Update pose can redraw it).
    pub frame_is_pose: bool,
    /// How many poses were added as frames (the ones filled in aside).
    pub poses: u32,
    /// The hands were found over the body, where they can't be placed for certain.
    pub arms_over_body: bool,
}

/// What the character's pixels were given to bones by; when it changes they are again.
#[derive(Clone, PartialEq)]
struct Shape {
    size: (u32, u32),
    joints: Vec<Joint>,
    painted: Vec<Run>,
    hidden: Vec<Hidden>,
}

/// A drag under way.
struct Grab {
    joint: Option<JointId>,
    /// Where the touch came down, and the joint then.
    from: Vec2,
    at: Point,
    pose: Pose,
    planted: Vec<(JointId, Point)>,
    moved: bool,
}

/// The pose tool while it is open.
pub(crate) struct PoseSession {
    group: LayerId,
    step: PoseStep,
    tool: SkeletonTool,
    current: Option<JointId>,
    /// The character (straight, the canvas's size) and the size it was read at.
    source: Option<((u32, u32), Vec<u8>)>,
    flesh: Option<(Shape, Flesh)>,
    /// The frame poses go after, and its pixels as the ghost.
    frame: Option<LayerId>,
    ghost: Option<Vec<u8>>,
    grab: Option<Grab>,
    /// The pixels painted by the correction under way.
    stroke: Vec<(u32, u32)>,
    drawn: Option<Pose>,
}

impl PoseSession {
    fn new(group: LayerId, step: PoseStep, frame: Option<LayerId>) -> PoseSession {
        PoseSession {
            group,
            step,
            tool: SkeletonTool::Move,
            current: None,
            source: None,
            flesh: None,
            frame,
            ghost: None,
            grab: None,
            stroke: Vec::new(),
            drawn: None,
        }
    }
}

/// How far along its limb's order a limb is brought in front of the body, or put behind it.
fn depth_for(limb: Limb, front: bool) -> f32 {
    match (limb.depth() > Limb::Core.depth(), front) {
        (true, true) | (false, false) => limb.depth(),
        (true, false) => 0.6,
        (false, true) => 2.0,
    }
}

/// Bone `id`'s colour while correcting.
fn tint(id: JointId) -> [u8; 3] {
    let hue = (f64::from(id) * 137.5).rem_euclid(360.0) / 30.0;
    [0.0, 8.0, 4.0].map(|n| {
        let k: f64 = (n + hue) % 12.0;
        (255.0 * (0.58 - 0.38 * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0))).round() as u8
    })
}

/// From one pose to the next, slow at each end.
fn eased(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

impl State {
    fn skeleton_of(&self, group: LayerId) -> Option<&Skeleton> {
        self.doc.skeletons.iter().find(|s| s.group == group)
    }

    /// The open skeleton, as the document has it now.
    fn open_skeleton(&self) -> Option<&Skeleton> {
        self.pose_tool.as_ref().and_then(|s| self.skeleton_of(s.group))
    }

    /// The frame the canvas is on.
    fn frame_worked_on(&self) -> Option<LayerId> {
        animation::current_frame(&self.doc).and_then(|i| animation::frames(&self.doc).get(i).copied())
    }

    /// Gives the character's pixels to the bones again, if anything they went by has changed.
    fn read_flesh(&mut self) {
        let Some(skeleton) = self.open_skeleton().cloned() else { return };
        let size = (self.doc.width(), self.doc.height());
        let shape = Shape {
            size,
            joints: skeleton.joints.clone(),
            painted: skeleton.painted.clone(),
            hidden: skeleton.hidden.clone(),
        };
        let kept = self.pose_tool.as_ref().is_some_and(|s| s.flesh.as_ref().is_some_and(|(was, _)| *was == shape));
        if kept {
            return;
        }
        if self.pose_tool.as_ref().is_some_and(|s| s.source.as_ref().is_none_or(|(was, _)| *was != size)) {
            let pixels = self.layer_pixels(skeleton.source).map(straight);
            if let Some(s) = self.pose_tool.as_mut() {
                s.source = pixels.map(|p| (size, p));
            }
        }
        if let Some(s) = self.pose_tool.as_mut() {
            let flesh = s.source.as_ref().and_then(|(_, px)| Flesh::new(&skeleton, px, size.0, size.1));
            s.flesh = flesh.map(|f| (shape, f));
            s.drawn = None;
        }
    }

    /// `pose` drawn.
    fn draw_pose(&mut self, pose: &Pose) -> Option<Drawn> {
        self.read_flesh();
        let skeleton = self.open_skeleton()?;
        let (_, flesh) = self.pose_tool.as_ref()?.flesh.as_ref()?;
        Some(flesh.draw(skeleton, pose))
    }

    /// Shows the pose over the frame before (the Pose step), or each bone's pixels in a colour of
    /// their own (while correcting).
    fn draw_pose_overlay(&mut self, force: bool) {
        let Some(s) = self.pose_tool.as_ref() else { return };
        let (w, h) = (self.doc.width(), self.doc.height());
        let correcting = s.step == PoseStep::Skeleton && s.tool == SkeletonTool::Correct;
        let picture = if s.step == PoseStep::Pose {
            let Some(pose) = self.open_skeleton().map(|k| k.pose.clone()) else { return };
            self.read_flesh();
            let Some(s) = self.pose_tool.as_ref() else { return };
            if !force && s.drawn.as_ref() == Some(&pose) {
                return;
            }
            let mut picture = vec![0u8; w as usize * h as usize * 4];
            if let Some(ghost) = s.ghost.as_ref().filter(|g| g.len() == picture.len()) {
                picture.clone_from(ghost);
                for p in picture.as_chunks_mut::<4>().0 {
                    p[3] = ((u32::from(p[3]) * GHOST) / 255) as u8;
                }
            }
            if let Some(drawn) = self.draw_pose(&pose) {
                let posed = on_canvas(&drawn, w, h);
                for (o, p) in picture.as_chunks_mut::<4>().0.iter_mut().zip(posed.as_chunks::<4>().0) {
                    if p[3] > 0 {
                        *o = *p;
                    }
                }
            }
            if let Some(s) = self.pose_tool.as_mut() {
                s.drawn = Some(pose);
            }
            Some(picture)
        } else if correcting {
            self.read_flesh();
            self.bone_colours()
        } else {
            None
        };
        if let (Some(canvas), Some(gpu)) = (self.canvas.as_mut(), self.gpu.as_ref()) {
            match picture.map(premultiplied) {
                Some(p) => _ = canvas.set_overlay(gpu, Some((IRect::from_size(w, h), &p))),
                None if canvas.has_overlay() => _ = canvas.set_overlay(gpu, None),
                None => return,
            }
            canvas.invalidate();
        }
    }

    /// Each pixel in its bone's colour, the correction under way included.
    fn bone_colours(&self) -> Option<Vec<u8>> {
        let s = self.pose_tool.as_ref()?;
        let (w, h) = (self.doc.width() as usize, self.doc.height() as usize);
        let mut out = vec![0u8; w * h * 4];
        let mut lay = |x: i64, y: i64, id: JointId| {
            if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
                return;
            }
            let [r, g, b] = tint(id);
            let i = (y as usize * w + x as usize) * 4;
            if let Some(p) = out.get_mut(i..i + 4) {
                p.copy_from_slice(&[r, g, b, TINT as u8]);
            }
        };
        let (_, flesh) = s.flesh.as_ref()?;
        flesh.owners().for_each(|(x, y, id)| lay(x, y, id));
        if let Some(id) = s.current {
            for &(x, y) in &s.stroke {
                if self.character_at(x, y) {
                    lay(i64::from(x), i64::from(y), id);
                }
            }
        }
        Some(out)
    }

    /// Whether the character at rest is drawn at pixel `(x, y)`.
    fn character_at(&self, x: u32, y: u32) -> bool {
        self.pose_tool.as_ref().and_then(|s| s.source.as_ref()).is_some_and(|((w, _), px)| {
            x < *w && px.get((y as usize * *w as usize + x as usize) * 4 + 3).is_some_and(|&a| a >= 128)
        })
    }

    /// The frame poses go after, read as the ghost under the pose.
    fn read_pose_ghost(&mut self) {
        let frame = self.pose_tool.as_ref().and_then(|s| s.frame).filter(|f| self.doc.layer(*f).is_some());
        let ghost = frame.and_then(|f| self.layer_pixels(f)).map(straight);
        if let Some(s) = self.pose_tool.as_mut() {
            s.ghost = ghost;
            s.drawn = None;
        }
    }

    /// Where the joints show: as posed in the Pose step, else at rest.
    fn pose_joints(&self) -> Vec<(JointId, Point)> {
        let (Some(s), Some(skeleton)) = (self.pose_tool.as_ref(), self.open_skeleton()) else { return Vec::new() };
        let at = if s.step == PoseStep::Pose { skeleton.posed(&skeleton.pose) } else { skeleton.rest() };
        skeleton.joints.iter().map(|j| (j.id, at.point(j.id))).collect()
    }

    /// The open skeleton's group, and whether it's drawn itself (the Skeleton step) rather than
    /// under the overlay's pose: for [`State::puppet_shows`].
    pub(crate) fn pose_shows(&self) -> Option<(LayerId, bool)> {
        self.pose_tool.as_ref().map(|s| (s.group, s.step == PoseStep::Skeleton))
    }

    /// A window length of `points` in canvas pixels.
    fn canvas_length(&self, points: f32) -> f32 {
        points * self.display_scale / self.view.map_or(1.0, |v| v.to_screen().scale_factor()).max(1e-3)
    }

    /// The brush from `a` to `b`, `radius_pt` points on the screen: the pixels it covers.
    pub(crate) fn brushed(&self, a: Vec2, b: Vec2, radius_pt: f32) -> Vec<(u32, u32)> {
        let radius = self.canvas_length(radius_pt).max(0.5);
        let (w, h) = (self.doc.width() as f32, self.doc.height() as f32);
        let steps = ((b - a).length() / (radius * 0.5).max(0.5)).ceil().clamp(1.0, 512.0) as u32;
        let mut out = Vec::new();
        for k in 0..=steps {
            let p = a.lerp(b, k as f32 / steps as f32);
            let (x0, x1) = ((p.x - radius).floor().max(0.0) as u32, (p.x + radius).ceil().clamp(0.0, w) as u32);
            let (y0, y1) = ((p.y - radius).floor().max(0.0) as u32, (p.y + radius).ceil().clamp(0.0, h) as u32);
            // (always the pixel under the finger, however far out the canvas is)
            for y in y0..y1 {
                for x in x0..x1 {
                    if Vec2::new(x as f32 + 0.5, y as f32 + 0.5).distance(p) <= radius.max(0.75) {
                        out.push((x, y));
                    }
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }
}

impl CanvasSession {
    /// The layer menu's row for layer `l`: Open Pose on a posed character's group or a layer in it,
    /// Pose on a paint layer of a pixel art canvas.
    pub(crate) fn pose_row(&self, l: &crate::LayerInfo) -> Option<crate::LayerOptionRow> {
        let st = self.shared.lock();
        let id = LayerId(l.id);
        let row = |label: &str| crate::LayerOptionRow {
            option: crate::LayerOption::Pose,
            label: label.to_owned(),
            enabled: true,
            switch_on: None,
        };
        if st.doc.skeletons.iter().any(|s| s.group == id || st.doc.is_inside(id, s.group)) {
            return Some(row("Open Pose"));
        }
        let puppet = st.doc.puppets.iter().any(|p| st.doc.is_inside(id, p.group));
        let paint = l.kind == crate::LayerType::Paint && !l.text && l.plugin_kind.is_none() && l.filter.is_none();
        (paint && !l.locked && !puppet && st.doc.pixel_art).then(|| row("Pose"))
    }

    /// A touch down at window point `at`. False when the pose tool isn't open.
    pub(crate) fn pose_down(&self, at: (f32, f32)) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if st.pose_tool.is_none() {
            return false;
        }
        let Some(p) = st.window_to_canvas(at.0, at.1) else { return true };
        let reach = st.canvas_length(DOT_REACH_PT);
        let near = st
            .pose_joints()
            .into_iter()
            .map(|(id, j)| (id, j, Vec2::new(j[0] as f32, j[1] as f32).distance(p)))
            .filter(|(_, _, d)| *d <= reach)
            .min_by(|a, b| a.2.total_cmp(&b.2));
        let Some(skeleton) = st.open_skeleton() else { return true };
        let (pose, planted) = (skeleton.pose.clone(), skeleton.planted(&skeleton.pose));
        if let Some(s) = st.pose_tool.as_mut() {
            let moves = s.step == PoseStep::Pose || s.tool == SkeletonTool::Move;
            let joint = near.filter(|_| moves);
            if let Some((id, _, _)) = joint {
                s.current = Some(id);
            }
            s.stroke.clear();
            s.grab = Some(Grab {
                joint: joint.map(|n| n.0),
                from: p,
                at: joint.map_or([0.0; 2], |n| n.1),
                pose,
                planted,
                moved: false,
            });
        }
        true
    }

    /// The touch moved to window point `at`. False when the pose tool isn't open.
    pub(crate) fn pose_move(&self, at: (f32, f32)) -> bool {
        self.pose_drag(at, false)
    }

    fn pose_drag(&self, at: (f32, f32), done: bool) -> bool {
        let (group, step, joint, to, pose, planted) = {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            let p = st.window_to_canvas(at.0, at.1);
            if st.pose_tool.is_none() {
                return false;
            }
            let Some(p) = p else { return true };
            let correcting =
                st.pose_tool.as_ref().is_some_and(|s| s.step == PoseStep::Skeleton && s.tool == SkeletonTool::Correct);
            if correcting {
                let from = st.pose_tool.as_ref().and_then(|s| s.grab.as_ref()).map_or(p, |g| g.from);
                let brushed = st.brushed(from, p, BRUSH_PT);
                if let Some(s) = st.pose_tool.as_mut() {
                    s.stroke.extend(brushed);
                    if let Some(g) = s.grab.as_mut() {
                        (g.from, g.moved) = (p, true);
                    }
                }
                st.draw_pose_overlay(true);
                self.shared.frame(st);
                return true;
            }
            let Some(s) = st.pose_tool.as_mut() else { return true };
            let Some(g) = s.grab.as_mut() else { return true };
            let Some(joint) = g.joint else { return true };
            g.moved = true;
            let to = [g.at[0] + f64::from(p.x - g.from.x), g.at[1] + f64::from(p.y - g.from.y)];
            (s.group, s.step, joint, to, g.pose.clone(), g.planted.clone())
        };
        let name = if step == PoseStep::Pose { "pose" } else { "move joint" };
        self.change_live(name, done, |d| {
            let Some(s) = d.skeletons.iter_mut().find(|s| s.group == group) else { return false };
            if step == PoseStep::Pose {
                // always from the pose the drag began with, so it doesn't drift
                let mut pose = pose;
                s.drag(&mut pose, joint, to, &planted);
                s.pose = pose;
            } else if let Some(j) = s.joint_mut(joint) {
                j.at = to;
            }
            true
        });
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.draw_pose_overlay(false);
        self.shared.frame(st);
        true
    }

    /// The touch lifted at window point `at` (a tap when `tapped`). False when the pose tool isn't
    /// open.
    pub(crate) fn pose_up(&self, at: (f32, f32), tapped: bool, cancelled: bool) -> bool {
        let (step, tool, current, moved, grabbed) = {
            let st = self.shared.lock();
            let Some(s) = st.pose_tool.as_ref() else { return false };
            let g = s.grab.as_ref();
            (s.step, s.tool, s.current, g.is_some_and(|g| g.moved), g.and_then(|g| g.joint))
        };
        let building = step == PoseStep::Skeleton;
        if cancelled {
            // (more fingers came down to move the view: what the first did is put back)
            self.pose_put_back(moved.then_some(grabbed).flatten());
        } else if building && tool == SkeletonTool::Correct {
            if !moved {
                self.pose_drag(at, false);
            }
            let stroke = self.shared.lock().pose_tool.as_mut().map(|s| std::mem::take(&mut s.stroke));
            self.pose_correct(stroke.unwrap_or_default(), current);
        } else if building && tool == SkeletonTool::Insert {
            self.pose_insert(at);
        } else if building && tool == SkeletonTool::Extend {
            self.pose_extend(at, current);
        } else if moved && !tapped {
            self.pose_drag(at, true);
        }
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if let Some(s) = st.pose_tool.as_mut() {
            s.grab = None;
            s.stroke.clear();
        }
        st.draw_pose_overlay(true);
        self.shared.frame(st);
        true
    }

    /// The joint a cancelled drag moved, and the pose, as they were when it began.
    fn pose_put_back(&self, joint: Option<JointId>) {
        let was = {
            let st = self.shared.lock();
            st.pose_tool
                .as_ref()
                .and_then(|s| Some((s.group, s.step, s.grab.as_ref()?.pose.clone(), s.grab.as_ref()?.at)))
        };
        let (Some((group, step, pose, at)), Some(joint)) = (was, joint) else { return };
        let name = if step == PoseStep::Pose { "pose" } else { "move joint" };
        self.change_live(name, true, |d| {
            let Some(s) = d.skeletons.iter_mut().find(|s| s.group == group) else { return false };
            if step == PoseStep::Pose {
                s.pose = pose;
            } else if let Some(j) = s.joint_mut(joint) {
                j.at = at;
            }
            true
        });
    }

    fn pose_correct(&self, stroke: Vec<(u32, u32)>, current: Option<JointId>) {
        let pixels: Vec<(u32, u32)> = {
            let st = self.shared.lock();
            stroke.into_iter().filter(|&(x, y)| st.character_at(x, y)).collect()
        };
        let Some(bone) = current.filter(|_| !pixels.is_empty()) else { return };
        self.pose_change("correct a bone", |s| {
            s.joint(bone)?.parent?;
            s.paint(pixels, bone);
            Some(())
        });
    }

    fn pose_insert(&self, at: (f32, f32)) {
        let near = {
            let st = self.shared.lock();
            let reach = f64::from(st.canvas_length(BONE_REACH_PT));
            st.window_to_canvas(at.0, at.1).and_then(|p| {
                st.open_skeleton()?.nearest_bone([f64::from(p.x), f64::from(p.y)]).filter(|(_, _, d)| *d <= reach)
            })
        };
        let Some((bone, along, _)) = near else { return };
        if let Some(made) = self.pose_change("insert joint", |s| s.insert(bone, along)) {
            self.pose_choose(made);
        }
    }

    fn pose_extend(&self, at: (f32, f32), from: Option<JointId>) {
        let p = self.shared.lock().window_to_canvas(at.0, at.1);
        let (Some(p), Some(from)) = (p, from) else { return };
        let to = [f64::from(p.x), f64::from(p.y)];
        // the new end is chosen, so tapping on grows a chain
        if let Some(made) = self.pose_change("extend", |s| s.extend(from, to)) {
            self.pose_choose(made);
        }
    }

    fn pose_choose(&self, joint: JointId) {
        if let Some(s) = self.shared.lock().pose_tool.as_mut() {
            s.current = Some(joint);
        }
    }

    /// Changes the open skeleton, as one undo step called `name`.
    fn pose_change<T>(&self, name: &str, f: impl FnOnce(&mut Skeleton) -> Option<T>) -> Option<T> {
        let group = self.shared.lock().pose_tool.as_ref().map(|s| s.group)?;
        let out = self.change(name, |d| f(d.skeletons.iter_mut().find(|s| s.group == group)?));
        self.shared.lock().draw_pose_overlay(true);
        out
    }

    /// The chosen joint changed by `f`, as one undo step called `name`.
    fn pose_change_joint(&self, name: &str, f: impl FnOnce(&mut Skeleton, JointId) -> Option<()>) -> bool {
        let current = self.shared.lock().pose_tool.as_ref().and_then(|s| s.current);
        current.is_some_and(|id| self.pose_change(name, |s| f(s, id)).is_some())
    }

    /// The pose tool opened on what [`State::pose_tool`] now holds.
    fn pose_opened(&self) {
        {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            st.read_flesh();
            st.read_pose_ghost();
            st.draw_pose_overlay(true);
            st.revision += 1;
        }
        self.set_touch_puppet_takes(true);
        let mut guard = self.shared.lock();
        self.shared.frame(&mut guard);
    }

    /// Grows the canvas where any of `poses` reaches past it (its own undo step).
    fn pose_grow_to_fit(&self, poses: &[Pose]) {
        const ROOM: i32 = 4;
        let (to, w, h) = {
            let mut st = self.shared.lock();
            let (w, h) = (st.doc.width() as i32, st.doc.height() as i32);
            let mut to = IRect::new(0, 0, w, h);
            for pose in poses {
                let Some(d) = st.draw_pose(pose) else { continue };
                let Some([x0, y0, x1, y1]) = bounds(&d.rgba, d.width as u32, d.height as u32) else { continue };
                let (x0, y0) = (d.x as i32 + x0 as i32, d.y as i32 + y0 as i32);
                let (x1, y1) = (d.x as i32 + x1 as i32, d.y as i32 + y1 as i32);
                let reach = IRect::new(x0, y0, x1, y1);
                to.x0 = to.x0.min(if reach.x0 < 0 { reach.x0 - ROOM } else { 0 });
                to.y0 = to.y0.min(if reach.y0 < 0 { reach.y0 - ROOM } else { 0 });
                to.x1 = to.x1.max(if reach.x1 > w { reach.x1 + ROOM } else { w });
                to.y1 = to.y1.max(if reach.y1 > h { reach.y1 + ROOM } else { h });
            }
            (to, w, h)
        };
        let most = procraft_engine::pixel::MOST_EDGE;
        if to == IRect::new(0, 0, w, h) || to.width() > most || to.height() > most {
            return;
        }
        let (width, height) = (to.width(), to.height());
        if self.crop_canvas(to.x0 as f32, to.y0 as f32, width as f32, height as f32, 0.0, false, width, height) {
            let mut guard = self.shared.lock();
            guard.read_flesh();
            guard.read_pose_ghost();
        }
    }

    /// Frame options' Edit Pose, on a frame drawn from a skeleton. False if it wasn't.
    pub(crate) fn edit_frame_pose(&self) -> bool {
        let found = {
            let st = self.shared.lock();
            st.frame_worked_on().and_then(|f| {
                let s = st.doc.skeletons.iter().find(|s| s.frame_pose(f).is_some())?;
                Some((s.group, f))
            })
        };
        found.is_some_and(|(group, frame)| self.open_pose(group.0, Some(frame.0)))
    }

    /// Whether the current frame was drawn from a skeleton's pose.
    pub(crate) fn frame_has_pose(&self) -> bool {
        let st = self.shared.lock();
        st.frame_worked_on().is_some_and(|f| st.doc.skeletons.iter().any(|s| s.frame_pose(f).is_some()))
    }
}

#[uniffi::export]
impl CanvasSession {
    /// The layer menu's Pose row: opens the skeleton `layer` has or is in, or makes one for it. Its
    /// group; none if none could be made (nothing drawn, or no room for a layer more).
    pub fn pose_from_layer(&self, layer: u64) -> Option<u64> {
        let open = {
            let st = self.shared.lock();
            let id = LayerId(layer);
            st.doc.skeletons.iter().find(|s| s.group == id || st.doc.is_inside(id, s.group)).map(|s| s.group.0)
        };
        match open {
            Some(group) => self.open_pose(group, None).then_some(group),
            None => self.make_pose(layer),
        }
    }

    /// Gives paint layer `layer` a skeleton: a copy of it goes into a new hidden group, the layer
    /// itself untouched, and the tool opens at Skeleton. One undo step. The group's id.
    pub fn make_pose(&self, layer: u64) -> Option<u64> {
        let layer = LayerId(layer);
        let group = {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            st.finish_stroke();
            st.settle();
            if st.doc.layer(layer)?.kind != LayerKind::Paint || !st.doc.has_room(1) {
                return None;
            }
            let pixels = straight(st.layer_pixels(layer)?);
            let (w, h) = (st.doc.width(), st.doc.height());
            let mut skeleton = procraft_engine::skeleton_fit::fit(&pixels, w, h, layer, layer)?;
            let frame = st.frame_worked_on();
            let before = st.doc.clone();
            let (copy, pairs) = st.doc.duplicate(layer)?;
            let after_copy = st.doc.clone();
            st.doc.set_current(copy);
            let group = st.doc.group_chosen()?;
            st.doc.rename(group, "Skeleton");
            st.doc.rename(copy, "character");
            st.doc.set_visible(copy, true);
            st.doc.set_visible(group, false);
            st.doc.set_current(copy);
            (skeleton.group, skeleton.source) = (group, copy);
            st.doc.skeletons.push(skeleton);
            if let Some(canvas) = st.canvas.as_mut() {
                canvas.mark_steps();
                canvas.name_next_step("add a skeleton");
                canvas.duplicate_layers(pairs, before);
                canvas.name_next_step("add a skeleton");
                canvas.record_document(after_copy);
                canvas.collapse_steps();
            }
            st.revision += 1;
            st.pose_tool = Some(Box::new(PoseSession::new(group, PoseStep::Skeleton, frame)));
            group
        };
        self.pose_opened();
        Some(group.0)
    }

    /// Opens the pose tool on skeleton `group`, with frame `frame`'s pose when it was drawn from
    /// one. False if there's no such skeleton.
    pub fn open_pose(&self, group: u64, frame: Option<u64>) -> bool {
        {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            let group = LayerId(group);
            let Some(skeleton) = st.skeleton_of(group) else { return false };
            let source = skeleton.source;
            let pose = frame.and_then(|f| skeleton.frame_pose(LayerId(f)).cloned());
            let at = frame.map(LayerId).or_else(|| st.frame_worked_on());
            let step = if pose.is_some() { PoseStep::Pose } else { PoseStep::Skeleton };
            if let Some(pose) = pose
                && let Some(s) = st.doc.skeletons.iter_mut().find(|s| s.group == group)
            {
                s.pose = pose;
            }
            st.doc.set_current(source);
            st.pose_tool = Some(Box::new(PoseSession::new(group, step, at)));
        }
        self.pose_opened();
        true
    }

    /// Done: the pose tool closes, back on the frame worked on.
    pub fn close_pose(&self) {
        {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            let Some(s) = st.pose_tool.take() else { return };
            if let (Some(canvas), Some(gpu)) = (st.canvas.as_mut(), st.gpu.as_ref()) {
                let _ = canvas.set_overlay(gpu, None);
                canvas.invalidate();
            }
            let frame = s.frame.filter(|f| st.doc.layer(*f).is_some()).or_else(|| st.frame_worked_on());
            if let Some(frame) = frame {
                st.doc.set_current(frame);
            }
            st.revision += 1;
        }
        self.set_touch_puppet_takes(false);
        let mut guard = self.shared.lock();
        self.shared.frame(&mut guard);
    }

    /// What the pose tool shows; none when it isn't open.
    pub fn pose_view(&self) -> Option<PoseToolView> {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        // the overlay follows the skeleton (an undo, say)
        st.draw_pose_overlay(false);
        let s = st.pose_tool.as_ref()?;
        let skeleton = st.open_skeleton()?;
        let joints = st
            .pose_joints()
            .into_iter()
            .filter_map(|(id, at)| {
                let j = skeleton.joint(id)?;
                Some(PoseJointView { id, name: j.name.clone(), parent: j.parent, x: at[0] as f32, y: at[1] as f32 })
            })
            .collect();
        let current = s.current.and_then(|id| skeleton.joint(id)).map(|j| PoseJointOptions {
            id: j.id,
            name: j.name.clone(),
            smooth: j.smooth,
            planted: j.planted,
            limb: j.limb != Limb::Core,
            in_front: skeleton.pose.depth(j.limb) > Limb::Core.depth(),
            hidden_drawn: skeleton.hidden.iter().any(|h| h.bone == j.id),
            // the joints every character has stay: the limbs hang from them
            removable: j.parent.is_some() && (j.from.is_some() || matches!(j.limb, Limb::Extra(_))),
        });
        Some(PoseToolView {
            group: s.group.0,
            step: s.step,
            tool: s.tool,
            joints,
            current,
            frame_is_pose: s.frame.is_some_and(|f| skeleton.frame_pose(f).is_some()),
            poses: skeleton.frames.iter().filter(|f| !f.between).count() as u32,
            arms_over_body: skeleton.arms_over_body(),
        })
    }

    pub fn set_pose_step(&self, step: PoseStep) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let Some(s) = st.pose_tool.as_mut() else { return };
        s.step = step;
        s.tool = SkeletonTool::Move;
        st.draw_pose_overlay(true);
        st.revision += 1;
        self.shared.frame(st);
    }

    pub fn set_skeleton_tool(&self, tool: SkeletonTool) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let Some(s) = st.pose_tool.as_mut() else { return };
        s.tool = tool;
        st.draw_pose_overlay(true);
        self.shared.frame(st);
    }

    /// The chosen joint bends as a curve (`smooth`) or a hinge.
    pub fn pose_set_smooth(&self, smooth: bool) -> bool {
        self.pose_change_joint("bend", |s, id| {
            s.joint_mut(id)?.smooth = smooth;
            Some(())
        })
    }

    /// The chosen joint stays put while the body moves, or not.
    pub fn pose_set_planted(&self, planted: bool) -> bool {
        self.pose_change_joint("stay put", |s, id| {
            s.joint_mut(id)?.planted = planted;
            Some(())
        })
    }

    /// The chosen joint's limb draws in front of the body, or behind it, in this pose.
    pub fn pose_set_in_front(&self, front: bool) -> bool {
        self.pose_change_joint("in front or behind", |s, id| {
            let limb = s.joint(id)?.limb;
            s.pose.set_depth(limb, depth_for(limb, front));
            Some(())
        })
    }

    /// The chosen joint's elbow or knee folds the other way.
    pub fn pose_flip_bend(&self) -> bool {
        self.pose_change_joint("flip bend", |s, id| {
            let mut pose = s.pose.clone();
            let flipped = s.flip(&mut pose, id);
            s.pose = pose;
            flipped.then_some(())
        })
    }

    /// Takes the chosen joint out.
    pub fn pose_remove_joint(&self) -> bool {
        let done = self.pose_change_joint("remove joint", |s, id| s.remove(id).then_some(()));
        if done && let Some(s) = self.shared.lock().pose_tool.as_mut() {
            s.current = None;
        }
        done
    }

    /// The bone to the chosen joint is drawn in where the drawing hides it (`draw`), or not.
    pub fn pose_draw_hidden(&self, draw: bool) -> bool {
        let made = {
            let mut st = self.shared.lock();
            st.read_flesh();
            let s = st.pose_tool.as_ref();
            s.and_then(|s| s.flesh.as_ref()?.1.hidden(st.open_skeleton()?, s.current?))
        };
        self.pose_change_joint("draw a hidden limb", |s, id| {
            s.hidden.retain(|h| h.bone != id);
            if draw {
                s.hidden.push(made?);
            }
            Some(())
        })
    }

    /// Back to the character as drawn. One undo step.
    pub fn pose_reset(&self) -> bool {
        self.pose_change("reset pose", |s| (s.pose != Pose::default()).then(|| s.pose = Pose::default())).is_some()
    }

    /// Add pose: the pose drawn into a new frame after the one worked on (in the same animation),
    /// which poses go after from then on. The canvas grows first where the pose reaches past it.
    /// The new frame's id; none with no room for it.
    pub fn pose_add_frame(&self) -> Option<u64> {
        let pose = self.shared.lock().open_skeleton()?.pose.clone();
        self.pose_grow_to_fit(std::slice::from_ref(&pose));
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.finish_stroke();
        st.settle();
        let group = st.pose_tool.as_ref()?.group;
        let (w, h) = (st.doc.width(), st.doc.height());
        let pixels = premultiplied(on_canvas(&st.draw_pose(&pose)?, w, h));
        if !st.doc.has_room(1) {
            return None;
        }
        let before = st.doc.clone();
        if st.doc.animation.is_none() {
            st.doc.animation = Some(procraft_engine::animation::Animation::starting(false, st.doc.pixel_art));
        }
        let after = st.pose_tool.as_ref().and_then(|s| s.frame).filter(|f| st.doc.layer(*f).is_some());
        let made = st.doc.add_layer();
        let place = match after.or_else(|| st.doc.members(None).into_iter().rfind(|l| *l != group && *l != made)) {
            Some(f) => Place::Above(f),
            None => Place::Bottom,
        };
        st.doc.move_to(made, place);
        if let Some(s) = st.doc.skeletons.iter_mut().find(|s| s.group == group) {
            s.keep_frame(made, pose, false);
            let n = s.frames.iter().filter(|f| !f.between).count();
            st.doc.rename(made, &format!("Pose {n}"));
        }
        st.doc.set_current(before.current());
        if let Some(canvas) = st.canvas.as_mut() {
            canvas.name_next_step("add pose");
            canvas.write_layer_parts_and_document(vec![(made, IRect::from_size(w, h), pixels)], before);
        }
        if let Some(s) = st.pose_tool.as_mut() {
            s.frame = Some(made);
        }
        st.revision += 1;
        st.read_pose_ghost();
        st.draw_pose_overlay(true);
        self.shared.frame(st);
        Some(made.0)
    }

    /// Update pose: the frame poses go after, redrawn from the pose. One undo step. False when it
    /// wasn't drawn from this skeleton.
    pub fn pose_replace_frame(&self) -> bool {
        let Some(pose) = self.shared.lock().open_skeleton().map(|s| s.pose.clone()) else { return false };
        self.pose_grow_to_fit(std::slice::from_ref(&pose));
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.finish_stroke();
        st.settle();
        let Some((group, Some(frame))) = st.pose_tool.as_ref().map(|s| (s.group, s.frame)) else { return false };
        if st.skeleton_of(group).and_then(|s| s.frame_pose(frame)).is_none() {
            return false;
        }
        let (w, h) = (st.doc.width(), st.doc.height());
        let Some(drawn) = st.draw_pose(&pose) else { return false };
        let pixels = premultiplied(on_canvas(&drawn, w, h));
        let before = st.doc.clone();
        if let Some(s) = st.doc.skeletons.iter_mut().find(|s| s.group == group) {
            // (a frame filled in and changed is a pose of its own now)
            s.keep_frame(frame, pose, false);
        }
        if let Some(canvas) = st.canvas.as_mut() {
            canvas.name_next_step("update pose");
            canvas.write_layer_parts_and_document(vec![(frame, IRect::from_size(w, h), pixels)], before);
        }
        st.revision += 1;
        st.read_pose_ghost();
        st.draw_pose_overlay(true);
        self.shared.frame(st);
        true
    }

    /// Fill between: `count` frames drawn between each two poses next to each other, planted feet
    /// staying put; `around`, from the last back to the first too. The frames filled in before are
    /// replaced, so it can be done again after a pose changes. One undo step. How many were drawn;
    /// none when there aren't two poses together, or no room for them.
    pub fn pose_fill_between(&self, count: u32, around: bool) -> Option<u32> {
        let count = count.clamp(1, MOST_BETWEEN);
        let runs = |st: &State| -> Option<(LayerId, Vec<PoseRun>, Vec<LayerId>)> {
            let skeleton = st.open_skeleton()?;
            let mut runs: Vec<PoseRun> = vec![PoseRun::new()];
            let mut old = Vec::new();
            for f in animation::frames(&st.doc) {
                match skeleton.frames.iter().find(|p| p.frame == f) {
                    Some(p) if p.between => old.push(f),
                    Some(p) => runs.last_mut()?.push((f, p.pose.clone())),
                    None => runs.push(Vec::new()),
                }
            }
            runs.retain(|r| r.len() > 1);
            Some((skeleton.group, runs, old))
        };
        // every pose on the way, by the frame it goes after
        let between = |st: &State, runs: &[PoseRun]| -> Vec<(LayerId, Pose)> {
            let Some(skeleton) = st.open_skeleton() else { return Vec::new() };
            let mut out = Vec::new();
            for run in runs {
                let home = run.first().filter(|_| around);
                for ((frame, a), (_, b)) in run.iter().zip(run.iter().skip(1).chain(home)) {
                    out.extend((1..=count).map(|k| {
                        let t = eased(f64::from(k) / f64::from(count + 1));
                        (*frame, skeleton.between(a, b, t))
                    }));
                }
            }
            out
        };
        let poses: Vec<Pose> = {
            let st = self.shared.lock();
            let (_, runs, _) = runs(&st)?;
            between(&st, &runs).into_iter().map(|(_, p)| p).collect()
        };
        if poses.is_empty() {
            return None;
        }
        self.pose_grow_to_fit(&poses);
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.finish_stroke();
        st.settle();
        let (group, runs, old) = runs(st)?;
        // (worked out again: the canvas may have grown)
        let made = between(st, &runs);
        if !st.doc.has_room(made.len().saturating_sub(old.len())) {
            return None;
        }
        let (w, h) = (st.doc.width(), st.doc.height());
        let mut pictures = Vec::with_capacity(made.len());
        for (_, pose) in &made {
            pictures.push(premultiplied(on_canvas(&st.draw_pose(pose)?, w, h)));
        }
        let before = st.doc.clone();
        for f in &old {
            st.doc.delete_layer(*f);
        }
        if let Some(s) = st.doc.skeletons.iter_mut().find(|s| s.group == group) {
            s.frames.retain(|f| !f.between);
        }
        let cleared = st.doc.clone();
        let n = made.len() as u32;
        let (mut last, mut parts) = (None, Vec::with_capacity(made.len()));
        for ((after, pose), pixels) in made.into_iter().zip(pictures) {
            let place = match last {
                Some((from, frame)) if from == after => frame,
                _ => after,
            };
            let frame = st.doc.add_layer();
            st.doc.move_to(frame, Place::Above(place));
            st.doc.rename(frame, "Between");
            if let Some(s) = st.doc.skeletons.iter_mut().find(|s| s.group == group) {
                s.keep_frame(frame, pose, true);
            }
            last = Some((after, frame));
            parts.push((frame, IRect::from_size(w, h), pixels));
        }
        st.doc.set_current(before.current());
        if let Some(canvas) = st.canvas.as_mut() {
            canvas.mark_steps();
            if !old.is_empty() {
                canvas.name_next_step("fill between");
                canvas.record_document(before);
            }
            canvas.name_next_step("fill between");
            canvas.write_layer_parts_and_document(parts, cleared);
            canvas.collapse_steps();
        }
        // poses go on after the last one, not one that is gone
        let kept = st.pose_tool.as_ref().and_then(|s| s.frame).filter(|f| st.doc.layer(*f).is_some());
        let end = kept.or_else(|| runs.last().and_then(|r| r.last()).map(|(f, _)| *f));
        if let Some(s) = st.pose_tool.as_mut() {
            s.frame = end;
        }
        st.revision += 1;
        st.read_pose_ghost();
        st.draw_pose_overlay(true);
        self.shared.frame(st);
        Some(n)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::expect_used)]
    use super::*;
    use crate::tests::session;
    use crate::{LayerOption, PointerKind, TouchCommand};

    const SIDE: u32 = 96;
    const INK: [u8; 4] = [20, 20, 30, 255];
    const SHIRT: [u8; 4] = [200, 60, 50, 255];
    const SKIN: [u8; 4] = [90, 170, 60, 255];

    /// A pixel art canvas with a person in outline on its layer, arms out and legs apart.
    fn person() -> Option<(std::sync::Arc<CanvasSession>, u64)> {
        let s = session(SIDE, SIDE)?;
        let mut px = vec![0u8; (SIDE * SIDE * 4) as usize];
        let boxes: [([u32; 4], [u8; 4]); 6] = [
            ([40, 10, 56, 28], SKIN),
            ([45, 27, 51, 34], SKIN),
            ([40, 33, 56, 58], SHIRT),
            ([14, 35, 82, 42], SKIN),
            ([40, 56, 47, 88], SKIN),
            ([49, 56, 56, 88], SKIN),
        ];
        for grow in [1, 0] {
            for ([x0, y0, x1, y1], c) in boxes {
                for y in y0 - grow..y1 + grow {
                    for x in x0 - grow..x1 + grow {
                        let i = ((y * SIDE + x) * 4) as usize;
                        px[i..i + 4].copy_from_slice(&if grow == 1 { INK } else { c });
                    }
                }
            }
        }
        let layer = {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            st.doc.pixel_art = true;
            let layer = st.doc.current();
            let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
            canvas.upload_layer(gpu, layer, &px).unwrap();
            layer.0
        };
        Some((s, layer))
    }

    fn joint(s: &CanvasSession, name: &str) -> PoseJointView {
        s.pose_view().unwrap().joints.into_iter().find(|j| j.name == name).unwrap()
    }

    fn drag(s: &CanvasSession, from: (f32, f32), to: (f32, f32)) -> Vec<TouchCommand> {
        let sample = |x: f32, y: f32, ms: f64| {
            let st = s.shared.lock();
            let p = st.view.map(|v| v.to_screen().apply(Vec2::new(x, y))).unwrap();
            vec![crate::PenSample {
                x: p.x,
                y: p.y,
                pressure: 1.0,
                tilt: 0.0,
                orientation: 0.0,
                time_ms: ms,
                roll: 0.0,
            }]
        };
        s.touch_down(1, PointerKind::Finger, sample(from.0, from.1, 0.0));
        // (a drag goes out past what still counts as a tap first)
        let mut out = Vec::new();
        if from != to {
            out.extend(s.touch_move(1, sample(from.0, from.1 + 40.0, 200.0)));
        }
        out.extend(s.touch_move(1, sample(to.0, to.1, 400.0)));
        out.extend(s.touch_up(1, sample(to.0, to.1, 600.0)));
        out
    }

    fn pixels(s: &CanvasSession, layer: u64) -> Vec<u8> {
        s.copy_layer_contents(layer).unwrap().rgba
    }

    #[test]
    fn pose_takes_the_puppet_s_place_on_pixel_art() {
        let Some((s, layer)) = person() else { return };
        let options = |s: &CanvasSession| s.layer_options(layer).into_iter().map(|r| r.option).collect::<Vec<_>>();
        assert!(options(&s).contains(&LayerOption::Pose) && !options(&s).contains(&LayerOption::Puppet));
        let before = pixels(&s, layer);
        let group = s.pose_from_layer(layer).unwrap();
        let v = s.pose_view().unwrap();
        assert_eq!((v.step, v.joints.len(), v.poses), (PoseStep::Skeleton, 18, 0));
        assert!(!v.arms_over_body, "its arms are held out");
        assert!(!s.shared.lock().doc.layer(LayerId(group)).unwrap().visible, "hidden: not a frame");
        assert_eq!(pixels(&s, layer), before, "the layer itself isn't touched");
        s.close_pose();
        assert!(s.pose_view().is_none());
        assert_eq!(s.pose_from_layer(group), Some(group), "opened again, not made again");
        s.close_pose();
        s.undo();
        assert!(s.shared.lock().doc.skeletons.is_empty(), "one undo takes it away");
    }

    #[test]
    fn a_hand_dragged_is_one_undo_step_and_the_hips_leave_the_feet() {
        let Some((s, layer)) = person() else { return };
        s.pose_from_layer(layer).unwrap();
        s.set_pose_step(PoseStep::Pose);
        let (hand, foot) = (joint(&s, "Right hand"), joint(&s, "Left foot"));
        let out = drag(&s, (hand.x, hand.y), (hand.x - 9.0, hand.y - 14.0));
        assert!(out.contains(&TouchCommand::PuppetChanged), "{out:?}");
        let up = joint(&s, "Right hand");
        assert!((up.x - hand.x + 9.0).abs() < 1.0 && (up.y - hand.y + 14.0).abs() < 1.0, "{up:?} from {hand:?}");
        assert_eq!(s.pose_view().unwrap().current.unwrap().name, "Right hand");
        s.undo();
        assert_eq!(joint(&s, "Right hand"), hand, "one undo puts it back");
        let hips = joint(&s, "Hips");
        drag(&s, (hips.x, hips.y), (hips.x + 3.0, hips.y + 6.0));
        assert!(joint(&s, "Hips").y > hips.y + 5.0);
        let now = joint(&s, "Left foot");
        assert!((now.x - foot.x).abs() < 0.1 && (now.y - foot.y).abs() < 0.1, "the foot stays: {now:?} was {foot:?}");
    }

    #[test]
    fn poses_become_frames_and_the_frames_between_are_filled_again_when_one_changes() {
        let Some((s, layer)) = person() else { return };
        let group = s.pose_from_layer(layer).unwrap();
        s.set_pose_step(PoseStep::Pose);
        assert_eq!(s.pose_fill_between(2, false), None, "no two poses yet");
        let first = s.pose_add_frame().unwrap();
        let rest = pixels(&s, layer);
        assert_eq!(pixels(&s, first), rest, "the resting pose is the character exactly");
        let hand = joint(&s, "Right hand");
        drag(&s, (hand.x, hand.y), (hand.x - 9.0, hand.y - 14.0));
        let second = s.pose_add_frame().unwrap();
        assert_ne!(pixels(&s, second), rest);
        assert_eq!(s.pose_view().unwrap().poses, 2);
        let order = |s: &CanvasSession| -> Vec<u64> {
            let st = s.shared.lock();
            animation::frames(&st.doc).into_iter().map(|l| l.0).collect()
        };
        assert_eq!(s.pose_fill_between(2, false), Some(2));
        let frames = order(&s);
        assert_eq!(frames.len(), 5, "the layer, two poses and two between: {frames:?}");
        assert_eq!((frames[0], frames[1], frames[4]), (layer, first, second));
        // done again, going round: the old ones replaced
        assert_eq!(s.pose_fill_between(3, true), Some(6));
        let frames = order(&s);
        assert_eq!(frames.len(), 9);
        assert_eq!((frames[1], frames[5]), (first, second));
        assert_eq!(s.pose_view().unwrap().poses, 2, "those filled in aren't poses");
        s.undo();
        assert_eq!(order(&s).len(), 5, "one undo brings the ones before back");
        // a pose taken up again from its frame
        s.close_pose();
        s.shared.lock().doc.set_current(LayerId(second));
        assert!(s.current_frame_posed() && s.edit_current_pose());
        let v = s.pose_view().unwrap();
        assert!(v.group == group && v.step == PoseStep::Pose && v.frame_is_pose);
        assert!((joint(&s, "Right hand").y - hand.y + 14.0).abs() < 1.0);
        assert!(s.pose_reset() && s.pose_replace_frame());
        assert_eq!(pixels(&s, second), rest);
    }

    #[test]
    fn a_pose_past_the_edge_grows_the_canvas_and_keeps_its_joints() {
        let Some((s, layer)) = person() else { return };
        s.pose_from_layer(layer).unwrap();
        s.set_pose_step(PoseStep::Pose);
        let hips = joint(&s, "Hips");
        drag(&s, (hips.x, hips.y), (hips.x - 24.0, hips.y));
        let frame = s.pose_add_frame().unwrap();
        let (w, h) = {
            let st = s.shared.lock();
            (st.doc.width(), st.doc.height())
        };
        assert!(w > SIDE && h == SIDE, "{w} × {h}");
        assert_eq!(pixels(&s, frame).len(), (w * h * 4) as usize);
        assert!((joint(&s, "Hips").x - (hips.x - 24.0 + (w - SIDE) as f32)).abs() < 0.1, "moved with the canvas");
    }

    #[test]
    fn joints_are_put_in_grown_and_taken_out_and_pixels_painted_onto_a_bone() {
        let Some((s, layer)) = person() else { return };
        s.pose_from_layer(layer).unwrap();
        let (elbow, hand) = (joint(&s, "Left elbow"), joint(&s, "Left hand"));
        s.set_skeleton_tool(SkeletonTool::Insert);
        let middle = ((elbow.x + hand.x) / 2.0, (elbow.y + hand.y) / 2.0);
        drag(&s, middle, middle);
        let v = s.pose_view().unwrap();
        assert_eq!(v.joints.len(), 19);
        assert!(v.current.unwrap().removable);
        assert!(s.pose_remove_joint());
        // a tail from the hips
        s.set_skeleton_tool(SkeletonTool::Move);
        let hips = joint(&s, "Hips");
        drag(&s, (hips.x, hips.y), (hips.x, hips.y));
        s.set_skeleton_tool(SkeletonTool::Extend);
        drag(&s, (70.0, 70.0), (70.0, 70.0));
        assert!((joint(&s, "Tip").x - 70.0).abs() < 1.0);
        // the shirt's middle painted onto the left hand's bone
        s.set_skeleton_tool(SkeletonTool::Move);
        drag(&s, (hand.x, hand.y), (hand.x, hand.y));
        s.set_skeleton_tool(SkeletonTool::Correct);
        drag(&s, (44.0, 48.0), (52.0, 48.0));
        let id = joint(&s, "Left hand").id;
        let owner = |s: &CanvasSession| {
            let mut st = s.shared.lock();
            st.read_flesh();
            st.pose_tool.as_ref().unwrap().flesh.as_ref().unwrap().1.bone_at([48.5, 48.5])
        };
        assert_eq!(owner(&s), Some(id));
        s.undo();
        assert_ne!(owner(&s), Some(id));
        // and a limb's hidden part drawn in
        s.set_skeleton_tool(SkeletonTool::Move);
        drag(&s, (hand.x, hand.y), (hand.x, hand.y));
        assert!(s.pose_draw_hidden(true) && s.pose_view().unwrap().current.unwrap().hidden_drawn);
        assert!(s.pose_draw_hidden(false) && !s.pose_view().unwrap().current.unwrap().hidden_drawn);
    }
}
