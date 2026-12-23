//! Skeletons, the pose tool (docs/pixel-art/10-pose-tool-design.md): a finished character is given
//! joints, every pixel follows the bone it belongs to, and dragging a hand, a foot or the hips
//! poses it. This module keeps the data and moves the joints; `skeleton_draw` moves the pixels and
//! `skeleton_fit` places the joints on a new character.
//!
//! A pose is each joint's turn relative to its parent, not where it is, so poses already made
//! survive joints being moved, added or removed.

use std::collections::{BTreeMap, HashMap};
use std::f64::consts::{PI, TAU};

use crate::document::{Document, LayerId, LayerKind};
use crate::geom::{Affine, Vec2};

/// A point, canvas pixels.
pub type Point = [f64; 2];

pub type JointId = u32;

/// Which limb a joint (and the bone ending at it) is of: limbs draw in front of and behind each
/// other whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Limb {
    /// Hips, chest, neck, head and where the limbs join.
    Core,
    ArmL,
    ArmR,
    LegL,
    LegR,
    /// A tail, a cape, hair: grown by the user.
    Extra(u32),
}

impl Limb {
    pub fn is_arm(self) -> bool {
        matches!(self, Limb::ArmL | Limb::ArmR)
    }

    pub fn is_leg(self) -> bool {
        matches!(self, Limb::LegL | Limb::LegR)
    }

    /// How far forward it draws unless the pose says otherwise.
    pub fn depth(self) -> f32 {
        match self {
            Limb::Core => 1.0,
            Limb::ArmL | Limb::ArmR => 3.0,
            Limb::LegL | Limb::LegR => 0.0,
            Limb::Extra(_) => -1.0,
        }
    }
}

/// A joint, and the bone from its parent to it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Joint {
    pub id: JointId,
    #[serde(default)]
    pub parent: Option<JointId>,
    /// Where it is at rest, canvas pixels.
    pub at: Point,
    pub limb: Limb,
    pub name: String,
    /// The same joint on the other side.
    #[serde(default)]
    pub pair: Option<JointId>,
    /// Bends as a curve (a tail) rather than a hinge (an elbow).
    #[serde(default)]
    pub smooth: bool,
    /// Stays where it is while the body moves (a foot).
    #[serde(default)]
    pub planted: bool,
    /// Keeps its angle on the screen as its parent turns (a toe).
    #[serde(default)]
    pub level: bool,
    /// The joint whose bone this one was put into.
    #[serde(default)]
    pub from: Option<JointId>,
}

/// A pose: the rest with these changes.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Pose {
    /// How far the root has moved, canvas pixels.
    #[serde(default)]
    pub root: Point,
    /// Radians, each relative to the parent.
    #[serde(default)]
    pub turns: BTreeMap<JointId, f64>,
    /// Which way an elbow or knee folds: 1 or -1.
    #[serde(default)]
    pub bends: BTreeMap<JointId, i8>,
    /// Limbs drawn further forward or back than usual.
    #[serde(default)]
    pub depths: Vec<(Limb, f32)>,
}

impl Pose {
    pub fn turn(&self, id: JointId) -> f64 {
        self.turns.get(&id).copied().unwrap_or(0.0)
    }

    pub fn depth(&self, limb: Limb) -> f32 {
        self.depths.iter().find(|(l, _)| *l == limb).map_or(limb.depth(), |(_, d)| *d)
    }

    pub fn set_depth(&mut self, limb: Limb, depth: f32) {
        self.depths.retain(|(l, _)| *l != limb);
        if depth != limb.depth() {
            self.depths.push((limb, depth));
        }
    }
}

/// A frame drawn from a pose, kept so its pose can be taken up again.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PoseFrame {
    pub frame: LayerId,
    pub pose: Pose,
    /// Filled in between two poses, rather than posed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub between: bool,
}

/// Pixels `from..to` of row `y` given to a bone by hand (Paint to correct).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Run {
    pub y: u32,
    pub from: u32,
    pub to: u32,
    pub bone: JointId,
}

/// A bone's flesh the drawing hides, drawn in under its own limb.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Hidden {
    pub bone: JointId,
    pub radius: f64,
    pub light: [u8; 3],
    pub dark: [u8; 3],
    /// The dark side is the bone's other side.
    #[serde(default)]
    pub flip: bool,
    /// How far down the bone it goes, 0 to 1.
    pub to: f64,
}

/// A skeleton: a hidden group holding the character's copy, its joints, the pose being worked on
/// and the frames made.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Skeleton {
    pub group: LayerId,
    /// The character's layer, in the group.
    pub source: LayerId,
    pub joints: Vec<Joint>,
    #[serde(default)]
    pub pose: Pose,
    #[serde(default)]
    pub frames: Vec<PoseFrame>,
    #[serde(default)]
    pub painted: Vec<Run>,
    #[serde(default)]
    pub hidden: Vec<Hidden>,
}

/// Where a pose puts every joint, and how far each bone has turned in all.
#[derive(Clone, Debug, Default)]
pub struct Posed {
    pub at: HashMap<JointId, Point>,
    pub turn: HashMap<JointId, f64>,
}

impl Posed {
    pub fn point(&self, id: JointId) -> Point {
        self.at.get(&id).copied().unwrap_or_default()
    }

    pub fn turned(&self, id: JointId) -> f64 {
        self.turn.get(&id).copied().unwrap_or(0.0)
    }
}

/// `v[i]`, or the default past its end.
pub(crate) fn get<T: Copy + Default>(v: &[T], i: usize) -> T {
    v.get(i).copied().unwrap_or_default()
}

pub(crate) fn put<T>(v: &mut [T], i: usize, x: T) {
    if let Some(p) = v.get_mut(i) {
        *p = x;
    }
}

pub(crate) fn dist(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn angle(a: Point, b: Point) -> f64 {
    (b[1] - a[1]).atan2(b[0] - a[0])
}

fn along(from: Point, angle: f64, length: f64) -> Point {
    [from[0] + angle.cos() * length, from[1] + angle.sin() * length]
}

/// `a` within half a turn either way.
fn wrapped(a: f64) -> f64 {
    (a + PI).rem_euclid(TAU) - PI
}

fn cross(a: Point, b: Point, c: Point) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// The steps a bone's line is kept in.
const STEPS: usize = 16;

/// A bone's middle line: straight between hinges, flowing through smooth joints. Each step is a
/// point and the way the line goes there.
#[derive(Clone, Debug)]
pub(crate) struct Curve {
    steps: [[f64; 4]; STEPS + 1],
    curved: bool,
}

/// Where a point is beside a bone.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Beside {
    /// Along the bone, 0 to 1.
    pub along: f64,
    /// Past its end, in the way it goes.
    pub past: f64,
    /// To its side.
    pub side: f64,
    pub distance: f64,
}

impl Curve {
    fn step(&self, i: usize) -> [f64; 4] {
        get(&self.steps, i)
    }

    /// The point `s` (0 to 1) along, and the way the line goes there.
    pub fn at(&self, s: f64) -> [f64; 4] {
        let f = (s * STEPS as f64).clamp(0.0, STEPS as f64);
        let i = (f as usize).min(STEPS - 1);
        let k = f - i as f64;
        let (a, b) = (self.step(i), self.step(i + 1));
        let mix = |p: f64, q: f64| p + (q - p) * k;
        let (tx, ty) = (mix(a[2], b[2]), mix(a[3], b[3]));
        let l = tx.hypot(ty);
        let l = if l == 0.0 { 1.0 } else { l };
        [mix(a[0], b[0]), mix(a[1], b[1]), tx / l, ty / l]
    }

    pub fn beside(&self, p: Point) -> Beside {
        let stride = if self.curved { 1 } else { STEPS };
        let (mut best, mut along) = (1e9, 0.0);
        for i in (0..STEPS).step_by(stride) {
            let (a, b) = (self.step(i), self.step(i + stride));
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l = (dx * dx + dy * dy).max(1e-9);
            let k = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l).clamp(0.0, 1.0);
            let d = (p[0] - a[0] - k * dx).powi(2) + (p[1] - a[1] - k * dy).powi(2);
            if d < best {
                best = d;
                along = (i as f64 + k * stride as f64) / STEPS as f64;
            }
        }
        let f = self.at(along);
        let (ox, oy) = (p[0] - f[0], p[1] - f[1]);
        Beside { along, past: ox * f[2] + oy * f[3], side: oy * f[2] - ox * f[3], distance: best.sqrt() }
    }

    /// Where what was at `along`, `past` and `side` of this line's rest is now.
    pub fn place(&self, along: f64, past: f64, side: f64) -> Point {
        let f = self.at(along);
        [f[0] + past * f[2] - side * f[3], f[1] + past * f[3] + side * f[2]]
    }

    pub fn differs(&self, other: &Curve) -> bool {
        self.steps.iter().flatten().zip(other.steps.iter().flatten()).any(|(a, b)| (a - b).abs() > 0.004)
    }
}

impl Skeleton {
    pub fn joint(&self, id: JointId) -> Option<&Joint> {
        self.joints.iter().find(|j| j.id == id)
    }

    pub fn joint_mut(&mut self, id: JointId) -> Option<&mut Joint> {
        self.joints.iter_mut().find(|j| j.id == id)
    }

    pub fn root(&self) -> Option<&Joint> {
        self.joints.iter().find(|j| j.parent.is_none())
    }

    pub fn children(&self, id: JointId) -> impl Iterator<Item = &Joint> {
        self.joints.iter().filter(move |j| j.parent == Some(id))
    }

    fn rest_at(&self, id: JointId) -> Point {
        self.joint(id).map_or([0.0; 2], |j| j.at)
    }

    /// Every joint where it is at rest.
    pub fn rest(&self) -> Posed {
        Posed {
            at: self.joints.iter().map(|j| (j.id, j.at)).collect(),
            turn: self.joints.iter().map(|j| (j.id, 0.0)).collect(),
        }
    }

    /// Every joint where `pose` puts it.
    pub fn posed(&self, pose: &Pose) -> Posed {
        let mut out = Posed::default();
        let mut next: Vec<&Joint> = self.root().into_iter().collect();
        while let Some(j) = next.pop() {
            // (a loop can't be: each joint is placed once)
            if out.at.contains_key(&j.id) {
                continue;
            }
            match j.parent.and_then(|p| self.joint(p)) {
                None => {
                    out.at.insert(j.id, [j.at[0] + pose.root[0], j.at[1] + pose.root[1]]);
                    out.turn.insert(j.id, pose.turn(j.id));
                }
                Some(p) => {
                    let a = out.turned(p.id) + pose.turn(j.id);
                    let (s, c) = a.sin_cos();
                    let (dx, dy) = (j.at[0] - p.at[0], j.at[1] - p.at[1]);
                    let from = out.point(p.id);
                    out.turn.insert(j.id, a);
                    out.at.insert(j.id, [from[0] + c * dx - s * dy, from[1] + s * dx + c * dy]);
                }
            }
            next.extend(self.children(j.id));
        }
        out
    }

    /// The joints from where joint `id`'s limb starts to `id`.
    pub fn chain(&self, id: JointId) -> Vec<JointId> {
        let mut chain = vec![id];
        let limb = self.joint(id).map(|j| j.limb);
        let mut at = self.joint(id).and_then(|j| j.parent);
        while let Some(p) = at.and_then(|p| self.joint(p)) {
            if chain.len() > self.joints.len() {
                break;
            }
            chain.insert(0, p.id);
            if Some(p.limb) != limb {
                break;
            }
            at = p.parent;
        }
        chain
    }

    /// Turns `pose` so joint `id` reaches for `to`, its limb bending.
    fn reach(&self, pose: &mut Pose, id: JointId, to: Point) {
        let Some(me) = self.joint(id) else { return };
        let Some(parent) = me.parent else { return };
        let chain = if me.limb == Limb::Core || me.level { vec![parent, id] } else { self.chain(id) };
        let was = self.posed(pose);
        let mut at: Vec<Point> = chain.iter().map(|&j| was.point(j)).collect();
        let rest: Vec<Point> = chain.iter().map(|&j| self.rest_at(j)).collect();
        let lengths: Vec<f64> = rest.iter().zip(rest.iter().skip(1)).map(|(&a, &b)| dist(a, b).max(0.001)).collect();
        match (at.as_mut_slice(), lengths.as_slice()) {
            ([a, b], [l]) => *b = along(*a, angle(*a, to), *l),
            ([a, b, c], [l0, l1]) => {
                let Some(&middle) = chain.get(1) else { return };
                let turn = cross(*a, *b, *c);
                let bend = *pose.bends.entry(middle).or_insert_with(|| {
                    let left = get(&rest, 1)[0] < self.root().map_or(0.0, |r| r.at[0]);
                    if turn.abs() > 0.5 {
                        if turn > 0.0 { 1 } else { -1 }
                    } else if left {
                        1
                    } else {
                        -1
                    }
                });
                let way = angle(*a, to);
                let far = dist(*a, to).min(l0 + l1 - 0.001).max((l0 - l1).abs() + 0.01);
                let fold = ((l0 * l0 + far * far - l1 * l1) / (2.0 * l0 * far)).clamp(-1.0, 1.0).acos();
                *b = along(*a, way - f64::from(bend) * fold, *l0);
                *c = along(*a, way, far);
            }
            _ => fold_along(&mut at, &lengths, to),
        }
        let mut up = chain.first().map_or(0.0, |&j| was.turned(j));
        for i in 1..chain.len() {
            let turned = angle(get(&at, i - 1), get(&at, i)) - angle(get(&rest, i - 1), get(&rest, i));
            if let Some(&j) = chain.get(i) {
                pose.turns.insert(j, wrapped(turned - up));
            }
            up = turned;
        }
        for k in self.children(id).filter(|k| k.level) {
            pose.turns.insert(k.id, wrapped(was.turned(k.id) - up));
        }
    }

    /// Moves joint `id` of `pose` towards `to`: the root carries everything, other joints bend
    /// their limb. The `planted` joints then go back to their places, their limbs bending.
    pub fn drag(&self, pose: &mut Pose, id: JointId, to: Point, planted: &[(JointId, Point)]) {
        let Some(j) = self.joint(id) else { return };
        if j.parent.is_none() {
            pose.root = [to[0] - j.at[0], to[1] - j.at[1]];
        } else {
            self.reach(pose, id, to);
        }
        for &(foot, at) in planted {
            // (not the one dragged, nor one whose own limb is)
            if foot != id && self.joint(foot).is_some() && !self.chain(foot).iter().skip(1).any(|&c| c == id) {
                self.reach(pose, foot, at);
            }
        }
    }

    /// The planted joints and where `pose` has them.
    pub fn planted(&self, pose: &Pose) -> Vec<(JointId, Point)> {
        let posed = self.posed(pose);
        self.joints.iter().filter(|j| j.planted).map(|j| (j.id, posed.point(j.id))).collect()
    }

    /// Folds the limb joint `id` is on the other way, its end staying put. False if it isn't one
    /// that folds.
    pub fn flip(&self, pose: &mut Pose, id: JointId) -> bool {
        let limb = self.joint(id).map(|j| j.limb);
        let mut chain = self.chain(id);
        if chain.len() == 2
            && let Some(end) = self.children(id).find(|k| Some(k.limb) == limb)
        {
            chain.push(end.id);
        }
        let ([a, middle, end], posed) = (chain.as_slice(), self.posed(pose)) else { return false };
        let turn = cross(posed.point(*a), posed.point(*middle), posed.point(*end));
        pose.bends.insert(*middle, if turn < 0.0 { 1 } else { -1 });
        self.reach(pose, *end, posed.point(*end));
        true
    }

    /// The middle line of the bone ending at joint `id`, the joints being at `at`.
    pub(crate) fn curve(&self, at: &Posed, id: JointId) -> Option<Curve> {
        let c = self.joint(id)?;
        let p = self.joint(c.parent?)?;
        let (a, b) = (at.point(p.id), at.point(c.id));
        let before = p.parent.filter(|_| p.smooth && p.limb == c.limb).map(|q| at.point(q));
        let after =
            if c.smooth { self.children(c.id).find(|k| k.limb == c.limb) } else { None }.map(|k| at.point(k.id));
        let straight = [b[0] - a[0], b[1] - a[1]];
        let start = before.map_or(straight, |q| [(b[0] - q[0]) / 2.0, (b[1] - q[1]) / 2.0]);
        let end = after.map_or(straight, |n| [(n[0] - a[0]) / 2.0, (n[1] - a[1]) / 2.0]);
        let mut steps = [[0.0; 4]; STEPS + 1];
        for (i, step) in steps.iter_mut().enumerate() {
            let s = i as f64 / STEPS as f64;
            let (s2, s3) = (s * s, s * s * s);
            let point = |a: f64, m0: f64, b: f64, m1: f64| {
                (2.0 * s3 - 3.0 * s2 + 1.0) * a + (s3 - 2.0 * s2 + s) * m0 + (3.0 * s2 - 2.0 * s3) * b + (s3 - s2) * m1
            };
            let way = |a: f64, m0: f64, b: f64, m1: f64| {
                (6.0 * s2 - 6.0 * s) * a
                    + (3.0 * s2 - 4.0 * s + 1.0) * m0
                    + (6.0 * s - 6.0 * s2) * b
                    + (3.0 * s2 - 2.0 * s) * m1
            };
            let (tx, ty) = (way(a[0], start[0], b[0], end[0]), way(a[1], start[1], b[1], end[1]));
            let l = tx.hypot(ty);
            let l = if l == 0.0 { 1.0 } else { l };
            *step = [point(a[0], start[0], b[0], end[0]), point(a[1], start[1], b[1], end[1]), tx / l, ty / l];
        }
        Some(Curve { steps, curved: before.is_some() || after.is_some() })
    }

    /// The bone nearest `p` at rest (the joint it ends at), how far along it `p` is, and how far off.
    pub fn nearest_bone(&self, p: Point) -> Option<(JointId, f64, f64)> {
        let rest = self.rest();
        let mut best: Option<(JointId, f64, f64)> = None;
        for j in &self.joints {
            let Some(at) = self.curve(&rest, j.id).map(|c| c.beside(p)) else { continue };
            if best.is_none_or(|b| at.distance < b.2) {
                best = Some((j.id, at.along, at.distance));
            }
        }
        best
    }

    /// Whether either hand is over the body rather than held clear of it: such arms can't be
    /// placed from the silhouette.
    pub fn arms_over_body(&self) -> bool {
        let across = |j: &Joint| {
            let Some(shoulder) = self.chain(j.id).first().and_then(|&s| self.joint(s)) else { return false };
            let Some(chest) = shoulder.parent.and_then(|c| self.joint(c)) else { return false };
            (j.at[0] - chest.at[0]).abs() < 2.0 * (shoulder.at[0] - chest.at[0]).abs()
        };
        self.joints.iter().filter(|j| j.limb.is_arm() && !self.children(j.id).any(|k| k.limb == j.limb)).any(across)
    }

    fn unused_id(&self) -> JointId {
        self.joints.iter().map(|j| j.id).max().map_or(0, |id| id.saturating_add(1))
    }

    /// Every pose kept (the one worked on, then the frames'), changed by `change` once the joints
    /// have been by `edit`: `change` is given where the pose had its joints before.
    fn with_poses(&mut self, edit: impl FnOnce(&mut Self), change: impl Fn(&Self, &mut Pose, &Posed, &Self)) {
        let before = self.clone();
        edit(self);
        let mut pose = std::mem::take(&mut self.pose);
        let mut frames = std::mem::take(&mut self.frames);
        for p in std::iter::once(&mut pose).chain(frames.iter_mut().map(|f| &mut f.pose)) {
            let was = before.posed(p);
            change(self, p, &was, &before);
        }
        (self.pose, self.frames) = (pose, frames);
    }

    /// Turns the bones to `ids` so each ends where `at` says, what hangs from the last staying as
    /// it was turned in `was`.
    fn settle(&self, pose: &mut Pose, at: &Posed, ids: &[JointId], was: &Posed) {
        for &id in ids {
            let Some(p) = self.joint(id).and_then(|j| j.parent) else { continue };
            let up = self.posed(pose).turned(p);
            let turned = angle(at.point(p), at.point(id)) - angle(self.rest_at(p), self.rest_at(id));
            pose.turns.insert(id, wrapped(turned - up));
        }
        if let Some(&last) = ids.last() {
            let up = self.posed(pose).turned(last);
            for k in self.children(last) {
                pose.turns.insert(k.id, wrapped(was.turned(k.id) - up));
            }
        }
    }

    /// A joint put into the bone ending at joint `id`, `along` it (0 to 1): nothing moves, and it
    /// can bend there now. None too near either end.
    pub fn insert(&mut self, id: JointId, along: f64) -> Option<JointId> {
        let child = self.joint(id)?.clone();
        let parent = child.parent?;
        if along.min(1.0 - along) * dist(child.at, self.rest_at(parent)) < 3.0 {
            return None;
        }
        let line = self.curve(&self.rest(), id)?;
        let at = line.at(along);
        let made = self.unused_id();
        let joint = Joint {
            id: made,
            parent: Some(parent),
            at: [at[0], at[1]],
            limb: child.limb,
            name: "New joint".to_owned(),
            pair: None,
            smooth: line.curved || matches!(child.limb, Limb::Extra(_)),
            planted: false,
            level: false,
            from: child.from.or(Some(id)),
        };
        self.with_poses(
            |s| {
                s.joints.push(joint);
                if let Some(c) = s.joint_mut(id) {
                    c.parent = Some(made);
                }
            },
            |s, pose, was, before| {
                let mut at = was.clone();
                if let Some(line) = before.curve(was, id) {
                    let p = line.at(along);
                    at.at.insert(made, [p[0], p[1]]);
                }
                s.settle(pose, &at, &[made, id], was);
            },
        );
        Some(made)
    }

    /// Takes joint `id` out, what hangs from it staying where every pose has it. Not the root.
    pub fn remove(&mut self, id: JointId) -> bool {
        let Some(parent) = self.joint(id).and_then(|j| j.parent) else { return false };
        let children: Vec<JointId> = self.children(id).map(|k| k.id).collect();
        // its pixels go with the bone that takes its place
        let heir = children.first().copied().unwrap_or(parent);
        self.with_poses(
            |s| {
                s.joints.retain(|j| j.id != id);
                for j in &mut s.joints {
                    if j.parent == Some(id) {
                        j.parent = Some(parent);
                    }
                    if j.pair == Some(id) {
                        j.pair = None;
                    }
                    if j.from == Some(id) {
                        j.from = None;
                    }
                }
                s.painted.iter_mut().filter(|r| r.bone == id).for_each(|r| r.bone = heir);
                s.hidden.retain(|h| h.bone != id);
            },
            |s, pose, was, _| {
                pose.turns.remove(&id);
                pose.bends.remove(&id);
                for &k in &children {
                    s.settle(pose, was, &[k], was);
                }
            },
        );
        true
    }

    /// A new joint at rest point `at`, hanging from joint `from`: a limb's end grows longer (a held
    /// weapon), anywhere else a new limb starts (a tail).
    pub fn extend(&mut self, from: JointId, at: Point) -> Option<JointId> {
        let p = self.joint(from)?.clone();
        let tip = p.limb != Limb::Core && self.children(from).next().is_none();
        let limb = if tip {
            p.limb
        } else {
            let taken = |k: u32| self.joints.iter().any(|j| j.limb == Limb::Extra(k));
            Limb::Extra((1..).find(|&k| !taken(k))?)
        };
        let extra = matches!(limb, Limb::Extra(_));
        if tip
            && extra
            && let Some(j) = self.joint_mut(from)
        {
            j.smooth = true;
        }
        let id = self.unused_id();
        self.joints.push(Joint {
            id,
            parent: Some(from),
            at,
            limb,
            name: if extra { "Tip" } else { "Held end" }.to_owned(),
            pair: None,
            smooth: extra,
            planted: false,
            level: false,
            from: None,
        });
        Some(id)
    }

    /// The pose `t` (0 to 1) of the way from `a` to `b`, planted feet going straight between their
    /// places in each.
    pub fn between(&self, a: &Pose, b: &Pose, t: f64) -> Pose {
        let mix = |p: f64, q: f64| p + (q - p) * t;
        let mut out = if t < 0.5 { a.clone() } else { b.clone() };
        if t <= 0.0 || t >= 1.0 {
            return out;
        }
        out.depths.clone_from(&a.depths);
        out.root = [mix(a.root[0], b.root[0]), mix(a.root[1], b.root[1])];
        for &id in a.turns.keys().chain(b.turns.keys()) {
            out.turns.insert(id, a.turn(id) + wrapped(b.turn(id) - a.turn(id)) * t);
        }
        for ((id, p), (_, q)) in self.planted(a).into_iter().zip(self.planted(b)) {
            self.reach(&mut out, id, [mix(p[0], q[0]), mix(p[1], q[1])]);
        }
        out
    }

    /// Gives `pixels` (x, y) to the bone ending at joint `bone`.
    pub fn paint(&mut self, pixels: impl IntoIterator<Item = (u32, u32)>, bone: JointId) {
        let mut all: BTreeMap<(u32, u32), JointId> =
            self.painted.iter().flat_map(|r| (r.from..r.to).map(|x| ((r.y, x), r.bone))).collect();
        all.extend(pixels.into_iter().map(|(x, y)| ((y, x), bone)));
        self.painted = runs(all);
    }

    pub fn frame_pose(&self, frame: LayerId) -> Option<&Pose> {
        self.frames.iter().find(|f| f.frame == frame).map(|f| &f.pose)
    }

    pub fn keep_frame(&mut self, frame: LayerId, pose: Pose, between: bool) {
        match self.frames.iter_mut().find(|f| f.frame == frame) {
            Some(f) => (f.pose, f.between) = (pose, between),
            None => self.frames.push(PoseFrame { frame, pose, between }),
        }
    }

    /// The skeleton made to fit `doc`: none if its layers are gone or its joints make no tree;
    /// poses whose frame is gone forgotten.
    pub fn repaired(mut self, doc: &Document) -> Option<Skeleton> {
        let group = doc.layer(self.group).is_some_and(|l| l.kind == LayerKind::Group);
        let source = doc.layer(self.source).is_some_and(|l| l.kind == LayerKind::Paint)
            && doc.group_of(self.source) == Some(self.group);
        let reached = self.rest_tree();
        if !group || !source || reached != self.joints.len() || reached < 2 {
            return None;
        }
        self.frames.retain(|f| doc.layer(f.frame).is_some());
        Some(self)
    }

    /// How many joints hang from the one root.
    fn rest_tree(&self) -> usize {
        if self.joints.iter().filter(|j| j.parent.is_none()).count() != 1 {
            return 0;
        }
        self.posed(&Pose::default()).at.len()
    }

    /// Moves everything with the canvas (a crop, a resize).
    pub fn follow(&mut self, to_new: Affine) {
        let apply = |a: Affine, p: Point| {
            let q = a.apply(Vec2::new(p[0] as f32, p[1] as f32));
            [f64::from(q.x), f64::from(q.y)]
        };
        for j in &mut self.joints {
            j.at = apply(to_new, j.at);
        }
        let scale = f64::from(to_new.scale_factor());
        let turned = Affine { e: 0.0, f: 0.0, ..to_new };
        for p in std::iter::once(&mut self.pose).chain(self.frames.iter_mut().map(|f| &mut f.pose)) {
            p.root = apply(turned, p.root);
        }
        self.hidden.iter_mut().for_each(|h| h.radius *= scale);
        // the corrections: each new pixel takes what was where it came from
        let old: HashMap<(i64, i64), JointId> = self
            .painted
            .iter()
            .flat_map(|r| (r.from..r.to).map(|x| ((i64::from(x), i64::from(r.y)), r.bone)))
            .collect();
        let Some(back) = to_new.inverse().filter(|_| !old.is_empty()) else { return };
        let corners = self.painted.iter().flat_map(|r| {
            let (x0, x1, y) = (f64::from(r.from), f64::from(r.to), f64::from(r.y));
            [[x0, y], [x1, y], [x0, y + 1.0], [x1, y + 1.0]]
        });
        let (mut low, mut high) = ([f64::MAX; 2], [0.0_f64; 2]);
        for c in corners {
            let p = apply(to_new, c);
            low = [low[0].min(p[0]), low[1].min(p[1])];
            high = [high[0].max(p[0]), high[1].max(p[1])];
        }
        let mut new = BTreeMap::new();
        for y in low[1].max(0.0) as u32..=high[1] as u32 {
            for x in low[0].max(0.0) as u32..=high[0] as u32 {
                let p = apply(back, [f64::from(x) + 0.5, f64::from(y) + 0.5]);
                if let Some(&bone) = old.get(&(p[0].floor() as i64, p[1].floor() as i64)) {
                    new.insert((y, x), bone);
                }
            }
        }
        self.painted = runs(new);
    }
}

/// Folds a limb of many joints towards `to`, each bone keeping its length.
fn fold_along(at: &mut [Point], lengths: &[f64], to: Point) {
    let (Some(&start), Some(last)) = (at.first(), at.len().checked_sub(1)) else { return };
    let whole: f64 = lengths.iter().sum();
    let far = dist(start, to);
    let to = if far > whole - 0.01 {
        let k = (whole - 0.01) / far;
        [start[0] + (to[0] - start[0]) * k, start[1] + (to[1] - start[1]) * k]
    } else {
        to
    };
    // so a dead straight limb can still fold
    for (i, p) in at.iter_mut().enumerate().take(last).skip(1) {
        if i % 2 == 0 {
            p[0] += 0.02;
        } else {
            p[1] += 0.02;
        }
    }
    let pulled = |a: Point, b: Point, l: f64| {
        let k = l / dist(a, b).max(0.001);
        [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]
    };
    for _ in 0..24 {
        put(at, last, to);
        for i in (0..last).rev() {
            let p = pulled(get(at, i + 1), get(at, i), get(lengths, i));
            put(at, i, p);
        }
        put(at, 0, start);
        for i in 0..last {
            let p = pulled(get(at, i), get(at, i + 1), get(lengths, i));
            put(at, i + 1, p);
        }
        if dist(get(at, last), to) < 0.02 {
            break;
        }
    }
}

/// Pixels (by row, then column) joined into runs.
fn runs(pixels: BTreeMap<(u32, u32), JointId>) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    for ((y, x), bone) in pixels {
        match out.last_mut() {
            Some(r) if r.y == y && r.to == x && r.bone == bone => r.to = x + 1,
            _ => out.push(Run { y, from: x, to: x + 1, bone }),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::expect_used)]
    use super::*;
    use crate::skeleton_draw::Flesh;
    use crate::skeleton_fit::fit;

    const W: u32 = 96;
    const INK: [u8; 4] = [20, 20, 30, 255];
    const SKIN: [u8; 4] = [90, 170, 60, 255];

    /// A person in outline: a head, a body, arms held out and two legs.
    fn person() -> (Vec<u8>, Skeleton) {
        let mut px = vec![0u8; (W * W * 4) as usize];
        let boxes: [([u32; 4], [u8; 4]); 6] = [
            ([40, 10, 56, 28], SKIN),
            ([45, 27, 51, 34], SKIN),
            ([40, 33, 56, 58], [200, 60, 50, 255]),
            ([14, 35, 82, 42], SKIN),
            ([40, 56, 47, 88], SKIN),
            ([49, 56, 56, 88], SKIN),
        ];
        for grow in [1, 0] {
            for ([x0, y0, x1, y1], c) in boxes {
                for y in y0 - grow..y1 + grow {
                    for x in x0 - grow..x1 + grow {
                        let i = ((y * W + x) * 4) as usize;
                        px[i..i + 4].copy_from_slice(&if grow == 1 { INK } else { c });
                    }
                }
            }
        }
        let s = fit(&px, W, W, LayerId(1), LayerId(2)).unwrap();
        (px, s)
    }

    fn id(s: &Skeleton, name: &str) -> JointId {
        s.joints.iter().find(|j| j.name == name).unwrap().id
    }

    fn near(a: Point, b: Point) -> bool {
        dist(a, b) < 0.01
    }

    /// A crouch with the right hand up.
    fn crouch(s: &Skeleton) -> Pose {
        let mut pose = Pose::default();
        let planted = s.planted(&pose);
        let (hips, hand) = (id(s, "Hips"), id(s, "Right hand"));
        let (h, r) = (s.rest_at(hips), s.rest_at(hand));
        s.drag(&mut pose, hips, [h[0] + 3.0, h[1] + 7.0], &planted);
        s.drag(&mut pose, hand, [r[0] - 6.0, r[1] - 20.0], &planted);
        pose
    }

    #[test]
    fn the_joints_land_on_the_limbs() {
        let (_, s) = person();
        let at = |name: &str| s.rest_at(id(&s, name));
        assert!(at("Head")[1] < 28.0 && (27.0..38.0).contains(&at("Neck")[1]), "{:?} {:?}", at("Head"), at("Neck"));
        assert!(at("Left hand")[0] < 26.0 && at("Right hand")[0] > 70.0);
        for name in ["Left hand", "Left elbow", "Right hand", "Right elbow"] {
            assert!((34.0..43.0).contains(&at(name)[1]), "{name}: {:?}", at(name));
        }
        assert!(at("Left foot")[0] < 48.0 && at("Right foot")[0] > 48.0 && at("Left foot")[1] > 78.0);
        // (its legs' outlines touch, so where they part is a guess)
        assert!((50.0..68.0).contains(&at("Hips")[1]), "{:?}", at("Hips"));
        assert!(!s.arms_over_body());
    }

    #[test]
    fn bones_keep_their_length_and_planted_feet_their_place() {
        let (_, s) = person();
        let posed = s.posed(&crouch(&s));
        for j in &s.joints {
            let Some(p) = j.parent else { continue };
            let (rest, now) = (dist(j.at, s.rest_at(p)), dist(posed.point(j.id), posed.point(p)));
            assert!((rest - now).abs() < 1e-6, "{}: {rest} then {now}", j.name);
        }
        for name in ["Left foot", "Right foot", "Left toe", "Right toe"] {
            assert!(near(posed.point(id(&s, name)), s.rest_at(id(&s, name))), "{name} moved");
        }
    }

    #[test]
    fn a_joint_put_into_a_bone_moves_nothing_and_taken_out_leaves_the_pose() {
        let (_, mut s) = person();
        s.pose = crouch(&s);
        let was = s.posed(&s.pose);
        let hand = id(&s, "Right hand");
        let made = s.insert(hand, 0.4).unwrap();
        let now = s.posed(&s.pose);
        assert!(s.joints.iter().filter(|j| j.id != made).all(|j| near(was.point(j.id), now.point(j.id))));
        assert_eq!(s.joint(hand).unwrap().parent, Some(made));
        assert!(s.insert(hand, 0.01).is_none(), "too near the end");
        assert!(s.remove(made));
        let now = s.posed(&s.pose);
        assert!(s.joints.iter().all(|j| near(was.point(j.id), now.point(j.id))));
        assert!(!s.remove(id(&s, "Hips")), "the root stays");
    }

    #[test]
    fn every_pixel_follows_a_bone_and_rest_is_the_drawing_exactly() {
        let (px, s) = person();
        let flesh = Flesh::new(&s, &px, W, W).unwrap();
        assert_eq!(flesh.owners().count(), px.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count());
        assert_eq!(crate::puppet::on_canvas(&flesh.draw(&s, &Pose::default()), W, W), px);
        assert_eq!(flesh.bone_at([20.5, 38.5]), Some(id(&s, "Left hand")));
        assert_eq!(flesh.bone_at([43.5, 80.5]), Some(id(&s, "Left foot")));
    }

    #[test]
    fn a_posed_outline_has_no_gaps_and_no_colours_are_added() {
        let (px, s) = person();
        let flesh = Flesh::new(&s, &px, W, W).unwrap();
        let d = flesh.draw(&s, &crouch(&s));
        let out = d.rgba.as_chunks::<4>().0;
        let own: std::collections::HashSet<[u8; 4]> = px.as_chunks::<4>().0.iter().copied().collect();
        assert!(out.iter().all(|c| own.contains(c)));
        let on = |x: usize, y: usize| out[y * d.width + x];
        for y in 1..d.height - 1 {
            for x in 1..d.width - 1 {
                let open = [on(x - 1, y), on(x + 1, y), on(x, y - 1), on(x, y + 1)].iter().any(|c| c[3] == 0);
                assert!(!open || on(x, y)[3] == 0 || on(x, y) == INK, "a gap at {x}, {y}");
            }
        }
    }

    #[test]
    fn in_between_poses_keep_the_feet_down_and_meet_both_ends() {
        let (_, s) = person();
        let (a, b) = (Pose::default(), crouch(&s));
        assert_eq!((s.between(&a, &b, 0.0), s.between(&a, &b, 1.0)), (a.clone(), b.clone()));
        let foot = id(&s, "Left foot");
        for t in [0.2, 0.5, 0.8] {
            let posed = s.posed(&s.between(&a, &b, t));
            assert!(near(posed.point(foot), s.rest_at(foot)), "at {t}: {:?}", posed.point(foot));
        }
    }

    #[test]
    fn a_skeleton_follows_the_canvas_with_what_was_painted_on_it() {
        let (_, mut s) = person();
        let hand = id(&s, "Left hand");
        s.paint([(50, 40), (51, 40), (52, 40), (50, 41)], hand);
        assert_eq!(s.painted.len(), 2, "kept by rows");
        let at = s.rest_at(hand);
        s.follow(Affine::translate(Vec2::new(10.0, -4.0)));
        assert!(near(s.rest_at(hand), [at[0] + 10.0, at[1] - 4.0]));
        assert_eq!(s.painted[0], Run { y: 36, from: 60, to: 63, bone: hand });
        let text = serde_json::to_string(&s).unwrap();
        let kept = serde_json::from_str::<Skeleton>(&text).unwrap();
        assert_eq!((&kept.painted, kept.joints.len()), (&s.painted, 18), "kept in the artwork's file");
        assert!(kept.joints.iter().zip(&s.joints).all(|(a, b)| a.name == b.name && near(a.at, b.at)));
    }
}
