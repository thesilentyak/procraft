//! Puppets: a character split into parts (or drawn in parts), joined at its joints and posed, each
//! pose drawn into a frame exactly as set (docs/pixel-art/08-puppet-design.md). This module keeps
//! the data and does the picture work on plain RGBA buffers the canvas's size: the guesses, the
//! placing, drawing a pose (RotSprite on pixel art), picking a part and filling behind it.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::document::{Document, LayerId, LayerKind};
use crate::geom::{Affine, Vec2};

/// What a part is, as its chip names it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum PartKind {
    Head,
    Body,
    Arm,
    Hand,
    Leg,
    Foot,
    Tail,
    #[default]
    Other,
}

impl PartKind {
    pub const ALL: [PartKind; 8] = [
        PartKind::Head,
        PartKind::Body,
        PartKind::Arm,
        PartKind::Hand,
        PartKind::Leg,
        PartKind::Foot,
        PartKind::Tail,
        PartKind::Other,
    ];

    /// The part's name as its layer starts with ("arm"; a second one is "arm 2").
    pub fn name(self) -> &'static str {
        match self {
            PartKind::Head => "head",
            PartKind::Body => "body",
            PartKind::Arm => "arm",
            PartKind::Hand => "hand",
            PartKind::Leg => "leg",
            PartKind::Foot => "foot",
            PartKind::Tail => "tail",
            PartKind::Other => "part",
        }
    }
}

/// One part: its layer (or swap group), what it is, the point it turns about and what it hangs
/// from.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Part {
    pub layer: LayerId,
    #[serde(default)]
    pub kind: PartKind,
    /// The point it turns about, canvas pixels, at rest.
    pub joint: [f32; 2],
    /// The part it hangs from; none for the root.
    #[serde(default)]
    pub parent: Option<LayerId>,
    /// The joint and parent were set (by the user or a guess) and aren't guessed again.
    #[serde(default)]
    pub placed: bool,
}

/// How one part is posed, relative to its parent.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PartPose {
    pub layer: LayerId,
    /// Degrees, clockwise on the screen, about the part's joint.
    #[serde(default)]
    pub turn: f32,
    /// Canvas pixels.
    #[serde(default)]
    pub shift: [f32; 2],
    /// A swap part's drawing showing (one of its group's layers).
    #[serde(default)]
    pub drawing: Option<LayerId>,
}

impl PartPose {
    pub fn rest(layer: LayerId) -> PartPose {
        PartPose { layer, turn: 0.0, shift: [0.0, 0.0], drawing: None }
    }
}

/// A pose: one [`PartPose`] for every part.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Pose(pub Vec<PartPose>);

impl Pose {
    pub fn of(&self, layer: LayerId) -> Option<&PartPose> {
        self.0.iter().find(|p| p.layer == layer)
    }

    pub fn of_mut(&mut self, layer: LayerId) -> Option<&mut PartPose> {
        self.0.iter_mut().find(|p| p.layer == layer)
    }
}

/// A frame drawn from a pose, kept so its pose can be taken up again.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PoseFrame {
    pub frame: LayerId,
    pub pose: Pose,
}

/// A puppet: a hidden layer group of parts, the pose being worked on and the frames made.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Puppet {
    pub group: LayerId,
    #[serde(default)]
    pub parts: Vec<Part>,
    #[serde(default)]
    pub pose: Pose,
    #[serde(default)]
    pub frames: Vec<PoseFrame>,
    /// Whole pixels and RotSprite (a pixel art canvas's).
    #[serde(default)]
    pub pixel_steps: bool,
}

impl Puppet {
    /// A new puppet of group `group`, its parts at the canvas's middle until guessed.
    pub fn new(group: LayerId, doc: &Document) -> Puppet {
        Puppet { group, parts: Vec::new(), pose: Pose::default(), frames: Vec::new(), pixel_steps: doc.pixel_art }
            .repaired(doc)
            .unwrap_or(Puppet {
                group,
                parts: Vec::new(),
                pose: Pose::default(),
                frames: Vec::new(),
                pixel_steps: doc.pixel_art,
            })
    }

    /// The puppet made to fit `doc` (docs A1): none if its group is gone; parts for its group's
    /// members and no others (a dropped part's children hanging from its parent); a pose for
    /// every part; pose frames whose frame is gone forgotten; no part hanging in a loop.
    pub fn repaired(mut self, doc: &Document) -> Option<Puppet> {
        if doc.layer(self.group).is_none_or(|l| l.kind != LayerKind::Group) {
            return None;
        }
        let members: Vec<LayerId> =
            doc.members(Some(self.group)).into_iter().filter(|id| doc.layer(*id).is_some()).collect();
        // dropped parts: their children hang from their parent
        let gone: Vec<(LayerId, Option<LayerId>)> =
            self.parts.iter().filter(|p| !members.contains(&p.layer)).map(|p| (p.layer, p.parent)).collect();
        for (layer, parent) in &gone {
            for p in &mut self.parts {
                if p.parent == Some(*layer) {
                    p.parent = *parent;
                }
            }
        }
        // a dropped part's parent may have gone too: walk up until one stays
        let gone_parent = |mut at: Option<LayerId>| {
            let mut steps = 0;
            while let Some(a) = at
                && let Some((_, up)) = gone.iter().find(|(g, _)| *g == a)
                && steps < 64
            {
                at = *up;
                steps += 1;
            }
            at
        };
        for p in &mut self.parts {
            p.parent = gone_parent(p.parent);
        }
        self.parts.retain(|p| members.contains(&p.layer));
        let middle = [doc.width() as f32 / 2.0, doc.height() as f32 / 2.0];
        for m in &members {
            if !self.parts.iter().any(|p| p.layer == *m) {
                let kind = guess_kind(doc.layer(*m).map(|l| l.name.as_str()).unwrap_or(""));
                self.parts.push(Part { layer: *m, kind, joint: middle, parent: None, placed: false });
            }
        }
        // parents only among the parts, never itself, no loops
        let ids: Vec<LayerId> = self.parts.iter().map(|p| p.layer).collect();
        for p in &mut self.parts {
            if p.parent.is_some_and(|q| q == p.layer || !ids.contains(&q)) {
                p.parent = None;
            }
            if !p.joint.iter().all(|v| v.is_finite()) {
                p.joint = middle;
            }
        }
        for i in 0..self.parts.len() {
            let mut seen = HashSet::new();
            let mut at = self.parts.get(i).map(|p| p.layer);
            while let Some(a) = at {
                if !seen.insert(a) {
                    if let Some(p) = self.parts.get_mut(i) {
                        p.parent = None;
                    }
                    break;
                }
                at = self.parts.iter().find(|p| p.layer == a).and_then(|p| p.parent);
            }
        }
        self.pose = fitted_pose(&self.pose, &self.parts, doc);
        let frames = std::mem::take(&mut self.frames);
        self.frames = frames
            .into_iter()
            .filter(|f| doc.layer(f.frame).is_some())
            .map(|f| PoseFrame { frame: f.frame, pose: fitted_pose(&f.pose, &self.parts, doc) })
            .collect();
        Some(self)
    }

    /// The canvas's origin moved: every joint goes with it (`to_new` maps old canvas pixels to new).
    pub fn follow(&mut self, to_new: Affine) {
        if !to_new.is_finite() {
            return;
        }
        for p in &mut self.parts {
            let at = to_new.apply(Vec2::new(p.joint[0], p.joint[1]));
            p.joint = [at.x, at.y];
        }
    }

    pub fn part(&self, layer: LayerId) -> Option<&Part> {
        self.parts.iter().find(|p| p.layer == layer)
    }

    pub fn part_mut(&mut self, layer: LayerId) -> Option<&mut Part> {
        self.parts.iter_mut().find(|p| p.layer == layer)
    }

    /// The root: the part hanging from nothing (the first, if several do).
    pub fn root(&self) -> Option<LayerId> {
        self.parts.iter().find(|p| p.parent.is_none()).map(|p| p.layer)
    }

    /// Makes `layer` the root: the old root hangs from it.
    pub fn make_root(&mut self, layer: LayerId) {
        // turn the chain from the new root up to the old root round
        let mut chain = vec![layer];
        let mut at = self.part(layer).and_then(|p| p.parent);
        while let Some(a) = at {
            if chain.contains(&a) {
                break;
            }
            chain.push(a);
            at = self.part(a).and_then(|p| p.parent);
        }
        for pair in chain.windows(2) {
            if let [child, parent] = *pair
                && let Some(p) = self.part_mut(parent)
            {
                p.parent = Some(child);
            }
        }
        if let Some(p) = self.part_mut(layer) {
            p.parent = None;
        }
        // any other root hangs from the new one
        for p in &mut self.parts {
            if p.layer != layer && p.parent.is_none() {
                p.parent = Some(layer);
            }
        }
    }

    /// The frame `frame`'s pose, if it was drawn from one.
    pub fn frame_pose(&self, frame: LayerId) -> Option<&Pose> {
        self.frames.iter().find(|f| f.frame == frame).map(|f| &f.pose)
    }

    /// Keeps `pose` as frame `frame`'s.
    pub fn keep_frame(&mut self, frame: LayerId, pose: Pose) {
        match self.frames.iter_mut().find(|f| f.frame == frame) {
            Some(f) => f.pose = pose,
            None => self.frames.push(PoseFrame { frame, pose }),
        }
    }
}

/// `pose` with a pose for every part and no others (a swap part's drawing kept only if it's still
/// one of its group's).
fn fitted_pose(pose: &Pose, parts: &[Part], doc: &Document) -> Pose {
    Pose(
        parts
            .iter()
            .map(|part| {
                let mut p = pose.of(part.layer).cloned().unwrap_or_else(|| PartPose::rest(part.layer));
                if !p.turn.is_finite() {
                    p.turn = 0.0;
                }
                if !p.shift.iter().all(|v| v.is_finite()) {
                    p.shift = [0.0, 0.0];
                }
                let swaps = doc.layer(part.layer).is_some_and(|l| l.kind == LayerKind::Group);
                if p.drawing.is_some_and(|d| !swaps || doc.group_of(d) != Some(part.layer)) {
                    p.drawing = None;
                }
                p
            })
            .collect(),
    )
}

/// A part's kind from its layer's name ("arm 2" is an arm).
pub fn guess_kind(name: &str) -> PartKind {
    let first = name.split_whitespace().next().unwrap_or("").to_lowercase();
    PartKind::ALL.into_iter().find(|k| k.name() == first).unwrap_or(PartKind::Other)
}

/// The partners for Mirror: parts whose names share a first word, in pairs ("arm" and "arm 2").
pub fn partners(names: &[(LayerId, String)]) -> Vec<(LayerId, LayerId)> {
    let mut by_word: HashMap<String, Vec<LayerId>> = HashMap::new();
    let mut words = Vec::new();
    for (id, name) in names {
        let word = name.split_whitespace().next().unwrap_or("").to_lowercase();
        if !by_word.contains_key(&word) {
            words.push(word.clone());
        }
        by_word.entry(word).or_default().push(*id);
    }
    let mut pairs = Vec::new();
    for word in words {
        if let Some(ids) = by_word.get(&word) {
            for pair in ids.chunks_exact(2) {
                if let [a, b] = *pair {
                    pairs.push((a, b));
                }
            }
        }
    }
    pairs
}

/// `pose` with left and right swapped: each partner takes the other's turn and shift.
pub fn mirrored(pose: &Pose, pairs: &[(LayerId, LayerId)]) -> Pose {
    let mut out = pose.clone();
    for &(a, b) in pairs {
        if let (Some(pa), Some(pb)) = (pose.of(a), pose.of(b)) {
            let (ta, sa, tb, sb) = (pa.turn, pa.shift, pb.turn, pb.shift);
            if let Some(p) = out.of_mut(a) {
                p.turn = tb;
                p.shift = sb;
            }
            if let Some(p) = out.of_mut(b) {
                p.turn = ta;
                p.shift = sa;
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Pictures: plain straight RGBA the canvas's size.

fn px(rgba: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
    let i = (y * w + x) * 4;
    rgba.get(i..i + 4).and_then(|s| <[u8; 4]>::try_from(s).ok()).unwrap_or([0; 4])
}

fn set_px(rgba: &mut [u8], w: usize, x: usize, y: usize, c: [u8; 4]) {
    let i = (y * w + x) * 4;
    if let Some(s) = rgba.get_mut(i..i + 4) {
        s.copy_from_slice(&c);
    }
}

fn solid(rgba: &[u8], w: usize, x: usize, y: usize) -> bool {
    px(rgba, w, x, y)[3] > 0
}

/// The box `[x0, y0, x1, y1)` round a picture's pixels with any alpha; none if it has none.
pub fn bounds(rgba: &[u8], width: u32, height: u32) -> Option<[u32; 4]> {
    let (w, h) = (width as usize, height as usize);
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if solid(rgba, w, x, y) {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    (x1 > x0).then_some([x0 as u32, y0 as u32, x1 as u32, y1 as u32])
}

// ---------------------------------------------------------------------------------------------
// The guesses (docs C3).

/// How far apart (pixels, each way) two parts' pixels may be and still touch.
const TOUCH: i64 = 2;

/// What the guesses settle for one part.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Guess {
    pub layer: LayerId,
    pub parent: Option<LayerId>,
    pub joint: [f32; 2],
}

/// The root, each part's parent and its joint, from the parts' pixels (`(layer, kind, rgba)`, each
/// the canvas's size `width × height`). The root is the Body (or the part with the most pixels);
/// the rest are hung in turn from the part already hung that they touch most, nearest the root
/// first; a joint is the middle of where a part touches its parent, or its point nearest the
/// parent when they don't touch. On pixel art (`whole`) joints land on pixel middles.
pub fn guess(parts: &[(LayerId, PartKind, &[u8])], width: u32, height: u32, whole: bool) -> Vec<Guess> {
    let (w, h) = (width as usize, height as usize);
    // each part's pixels, as a set of (x, y), and its box
    let pixels: Vec<Vec<(i64, i64)>> = parts
        .iter()
        .map(|(_, _, rgba)| {
            let mut v = Vec::new();
            for y in 0..h {
                for x in 0..w {
                    if solid(rgba, w, x, y) {
                        v.push((x as i64, y as i64));
                    }
                }
            }
            v
        })
        .collect();
    let n = parts.len();
    if n == 0 {
        return Vec::new();
    }
    // touching: for each pair, the pixels of a within TOUCH of b
    let near: Vec<HashSet<(i64, i64)>> = pixels
        .iter()
        .map(|ps| {
            let mut s = HashSet::new();
            for &(x, y) in ps {
                for dy in -TOUCH..=TOUCH {
                    for dx in -TOUCH..=TOUCH {
                        s.insert((x + dx, y + dy));
                    }
                }
            }
            s
        })
        .collect();
    let touching = |a: usize, b: usize| -> Vec<(i64, i64)> {
        match (pixels.get(a), near.get(b)) {
            (Some(pa), Some(nb)) => pa.iter().copied().filter(|p| nb.contains(p)).collect(),
            _ => Vec::new(),
        }
    };
    let root = parts
        .iter()
        .position(|(_, k, _)| *k == PartKind::Body)
        .or_else(|| (0..n).max_by_key(|&i| pixels.get(i).map_or(0, Vec::len)))
        .unwrap_or(0);
    let mut hung = vec![root];
    let mut parent: Vec<Option<usize>> = vec![None; n];
    while hung.len() < n {
        // the unhung part touching a hung one most (ties to the one nearer the root)
        let mut best: Option<(usize, usize, usize)> = None; // (part, parent, touches)
        for i in (0..n).filter(|i| !hung.contains(i)) {
            for (depth, &j) in hung.iter().enumerate() {
                let t = touching(i, j).len();
                let better = match best {
                    None => true,
                    Some((_, bj, bt)) => {
                        t > bt || (t == bt && depth < hung.iter().position(|&h| h == bj).unwrap_or(usize::MAX))
                    }
                };
                if better {
                    best = Some((i, j, t));
                }
            }
        }
        let Some((i, j, t)) = best else { break };
        // nothing touches: hang it from the root
        let j = if t == 0 { root } else { j };
        if let Some(p) = parent.get_mut(i) {
            *p = Some(j);
        }
        hung.push(i);
    }
    let snap = |v: f64| -> f32 { if whole { (v.floor() + 0.5) as f32 } else { v as f32 } };
    (0..n)
        .filter_map(|i| {
            let (layer, _, _) = parts.get(i)?;
            let ps = pixels.get(i)?;
            let joint = match parent.get(i).copied().flatten() {
                Some(j) => {
                    let t = touching(i, j);
                    if !t.is_empty() {
                        let (sx, sy) = t.iter().fold((0i64, 0i64), |(a, b), &(x, y)| (a + x, b + y));
                        let c = t.len() as f64;
                        [snap(sx as f64 / c + 0.5), snap(sy as f64 / c + 0.5)]
                    } else {
                        // its point nearest the parent's middle
                        let pj = pixels.get(j).map(Vec::as_slice).unwrap_or(&[]);
                        let (mx, my) = middle(pj);
                        let p = ps.iter().min_by_key(|&&(x, y)| {
                            let (dx, dy) = (x as f64 - mx, y as f64 - my);
                            (dx * dx + dy * dy) as i64
                        });
                        p.map_or([width as f32 / 2.0, height as f32 / 2.0], |&(x, y)| {
                            [snap(x as f64 + 0.5), snap(y as f64 + 0.5)]
                        })
                    }
                }
                None => {
                    let (mx, my) = middle(ps);
                    [snap(mx + 0.5), snap(my + 0.5)]
                }
            };
            Some(Guess {
                layer: *layer,
                parent: parent.get(i).copied().flatten().and_then(|j| parts.get(j)).map(|p| p.0),
                joint,
            })
        })
        .collect()
}

fn middle(ps: &[(i64, i64)]) -> (f64, f64) {
    if ps.is_empty() {
        return (0.0, 0.0);
    }
    let (sx, sy) = ps.iter().fold((0i64, 0i64), |(a, b), &(x, y)| (a + x, b + y));
    (sx as f64 / ps.len() as f64, sy as f64 / ps.len() as f64)
}

// ---------------------------------------------------------------------------------------------
// Placing (docs E1).

/// Where each part goes in `pose`: an affine from rest canvas pixels to posed ones, chained from
/// the root (its parent's place, then a turn about its rest joint, then its shift). On pixel art
/// (`whole`) each place is moved so its joint lands where a whole number of pixels takes it.
pub fn places(puppet: &Puppet, pose: &Pose, whole: bool) -> HashMap<LayerId, Affine> {
    let mut out: HashMap<LayerId, Affine> = HashMap::new();
    let mut pending: Vec<&Part> = puppet.parts.iter().collect();
    let mut guard = 0;
    while !pending.is_empty() && guard <= puppet.parts.len() {
        guard += 1;
        pending.retain(|part| {
            let parent = match part.parent {
                None => Affine::IDENTITY,
                Some(p) => match out.get(&p) {
                    Some(a) => *a,
                    None if puppet.part(p).is_none() => Affine::IDENTITY,
                    None => return true,
                },
            };
            let pp = pose.of(part.layer).cloned().unwrap_or_else(|| PartPose::rest(part.layer));
            let j = Vec2::new(part.joint[0], part.joint[1]);
            let local = Affine::translate(Vec2::new(-j.x, -j.y))
                .then(Affine::rotate(pp.turn.to_radians()))
                .then(Affine::translate(Vec2::new(j.x + pp.shift[0], j.y + pp.shift[1])));
            let mut place = local.then(parent);
            if whole {
                let at = place.apply(j);
                place.e += (at.x - j.x).round() - (at.x - j.x);
                place.f += (at.y - j.y).round() - (at.y - j.y);
            }
            out.insert(part.layer, place);
            false
        });
    }
    // anything left (a loop the repair missed) stays at rest
    for part in pending {
        out.insert(part.layer, Affine::IDENTITY);
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Drawing (docs E2).

/// A part's pixels, cut to its box, read once and kept while posing (with its ×8 RotSprite
/// picture made on first need).
#[derive(Clone, Debug)]
pub struct PartPicture {
    pub layer: LayerId,
    /// Where its box starts on the canvas.
    pub x: i64,
    pub y: i64,
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
    big: Option<Vec<u8>>,
}

impl PartPicture {
    /// Part `layer`'s pixels from its layer `rgba` (the canvas's size `width × height`), see-through
    /// pixels made fully clear (so a colour hidden under zero alpha never shows); none if empty.
    pub fn new(layer: LayerId, rgba: &[u8], width: u32, height: u32) -> Option<PartPicture> {
        let [x0, y0, x1, y1] = bounds(rgba, width, height)?;
        let (w, bw, bh) = (width as usize, (x1 - x0) as usize, (y1 - y0) as usize);
        let mut out = vec![0u8; bw * bh * 4];
        for y in 0..bh {
            for x in 0..bw {
                let c = px(rgba, w, x + x0 as usize, y + y0 as usize);
                set_px(&mut out, bw, x, y, if c[3] == 0 { [0; 4] } else { c });
            }
        }
        Some(PartPicture { layer, x: i64::from(x0), y: i64::from(y0), width: bw, height: bh, rgba: out, big: None })
    }

    fn big(&mut self) -> &[u8] {
        if self.big.is_none() {
            let mut img = self.rgba.clone();
            let (mut w, mut h) = (self.width, self.height);
            for _ in 0..3 {
                img = scale2x(&img, w, h);
                w *= 2;
                h *= 2;
            }
            self.big = Some(img);
        }
        self.big.as_deref().unwrap_or(&[])
    }
}

/// Scale2x (EPX): each pixel becomes four, its corners taking a neighbour's colour where two
/// neighbours agree; no new colours.
fn scale2x(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 16];
    let at = |x: isize, y: isize| -> [u8; 4] {
        let x = x.clamp(0, w as isize - 1) as usize;
        let y = y.clamp(0, h as isize - 1) as usize;
        px(rgba, w, x, y)
    };
    for y in 0..h {
        for x in 0..w {
            let (xi, yi) = (x as isize, y as isize);
            let p = at(xi, yi);
            let (a, b, c, d) = (at(xi, yi - 1), at(xi + 1, yi), at(xi - 1, yi), at(xi, yi + 1));
            let mut e = [p; 4];
            if c == a && c != d && a != b {
                e[0] = a;
            }
            if a == b && a != c && b != d {
                e[1] = b;
            }
            if d == c && d != b && c != a {
                e[2] = c;
            }
            if b == d && b != a && d != c {
                e[3] = d;
            }
            let (ox, oy) = (x * 2, y * 2);
            set_px(&mut out, w * 2, ox, oy, e[0]);
            set_px(&mut out, w * 2, ox + 1, oy, e[1]);
            set_px(&mut out, w * 2, ox, oy + 1, e[2]);
            set_px(&mut out, w * 2, ox + 1, oy + 1, e[3]);
        }
    }
    out
}

/// A drawn pose: its pixels and where they go on the canvas.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    pub x: i64,
    pub y: i64,
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// Lays `src` over `dst` (straight alpha).
fn over(dst: [u8; 4], src: [u8; 4]) -> [u8; 4] {
    let sa = u32::from(src[3]);
    if sa == 255 || dst[3] == 0 {
        return if sa == 0 { dst } else { src };
    }
    if sa == 0 {
        return dst;
    }
    let da = u32::from(dst[3]);
    let oa = sa * 255 + da * (255 - sa);
    let mix = |s: u8, d: u8| ((u32::from(s) * sa * 255 + u32::from(d) * da * (255 - sa)) / oa.max(1)) as u8;
    [mix(src[0], dst[0]), mix(src[1], dst[1]), mix(src[2], dst[2]), (oa / 255) as u8]
}

/// How near (degrees) a turn must be to a quarter turn to be one.
const QUARTER_NEAR: f32 = 0.01;

/// Pose `pose` drawn from the parts' pictures, back to front in `order` (the parts' layers,
/// bottom first): unturned parts moved by whole pixels, quarter turns as plain pixel turns, other
/// turns by RotSprite on pixel art (`whole`) or bilinear otherwise. None when nothing shows.
pub fn draw(
    puppet: &Puppet,
    pose: &Pose,
    pictures: &mut [PartPicture],
    order: &[LayerId],
    whole: bool,
) -> Option<Drawn> {
    let places = places(puppet, pose, whole);
    // each part's place and its posed box
    let mut boxes: Vec<(usize, Affine, [i64; 4])> = Vec::new();
    for layer in order {
        // a swap part draws its drawing's picture, placed as the part
        let shown = pose.of(*layer).and_then(|p| p.drawing).unwrap_or(*layer);
        let Some(i) = pictures.iter().position(|p| p.layer == shown) else { continue };
        let Some(pic) = pictures.get(i) else { continue };
        let mut place = places.get(layer).copied().unwrap_or(Affine::IDENTITY);
        // a quarter turn (or none) takes pixel middles to pixel middles exactly
        let turn = place.rotation().to_degrees().rem_euclid(360.0);
        if (turn - (turn / 90.0).round() * 90.0).abs() < QUARTER_NEAR {
            let c = place.apply(Vec2::new(0.5, 0.5));
            place.e += (c.x - 0.5).round() + 0.5 - c.x;
            place.f += (c.y - 0.5).round() + 0.5 - c.y;
        }
        let corners = [
            (pic.x as f32, pic.y as f32),
            ((pic.x + pic.width as i64) as f32, pic.y as f32),
            (pic.x as f32, (pic.y + pic.height as i64) as f32),
            ((pic.x + pic.width as i64) as f32, (pic.y + pic.height as i64) as f32),
        ]
        .map(|(x, y)| place.apply(Vec2::new(x, y)));
        let x0 = corners.iter().map(|c| c.x).fold(f32::MAX, f32::min).floor() as i64 - 1;
        let y0 = corners.iter().map(|c| c.y).fold(f32::MAX, f32::min).floor() as i64 - 1;
        let x1 = corners.iter().map(|c| c.x).fold(f32::MIN, f32::max).ceil() as i64 + 1;
        let y1 = corners.iter().map(|c| c.y).fold(f32::MIN, f32::max).ceil() as i64 + 1;
        boxes.push((i, place, [x0, y0, x1, y1]));
    }
    let x0 = boxes.iter().map(|b| b.2[0]).min()?;
    let y0 = boxes.iter().map(|b| b.2[1]).min()?;
    let x1 = boxes.iter().map(|b| b.2[2]).max()?;
    let y1 = boxes.iter().map(|b| b.2[3]).max()?;
    let (w, h) = ((x1 - x0).max(1) as usize, (y1 - y0).max(1) as usize);
    let mut out = vec![0u8; w * h * 4];
    for (i, place, [bx0, by0, bx1, by1]) in boxes {
        let Some(pic) = pictures.get_mut(i) else { continue };
        let turn = place.rotation().to_degrees().rem_euclid(360.0);
        let quarter = (turn / 90.0).round();
        let is_quarter = (turn - quarter * 90.0).abs() < QUARTER_NEAR;
        let Some(back) = place.inverse() else { continue };
        let big = if whole && !is_quarter { Some(pic.big().to_vec()) } else { None };
        let (pw, ph, sx, sy) = (pic.width as i64, pic.height as i64, pic.x, pic.y);
        for y in by0.max(y0)..by1.min(y1) {
            for x in bx0.max(x0)..bx1.min(x1) {
                // where this pixel's middle comes from, in rest canvas pixels
                let s = back.apply(Vec2::new(x as f32 + 0.5, y as f32 + 0.5));
                let (lx, ly) = (s.x - sx as f32, s.y - sy as f32);
                let c = if is_quarter || !whole && turn.abs() < QUARTER_NEAR {
                    // whole-pixel moves and quarter turns: the pixel it lands on exactly
                    let (ix, iy) = (lx.floor() as i64, ly.floor() as i64);
                    if (0..pw).contains(&ix) && (0..ph).contains(&iy) {
                        px(&pic.rgba, pic.width, ix as usize, iy as usize)
                    } else {
                        [0; 4]
                    }
                } else if let Some(big) = &big {
                    let (ix, iy) = ((lx * 8.0).floor() as i64, (ly * 8.0).floor() as i64);
                    if (0..pw * 8).contains(&ix) && (0..ph * 8).contains(&iy) {
                        px(big, pic.width * 8, ix as usize, iy as usize)
                    } else {
                        [0; 4]
                    }
                } else {
                    bilinear(&pic.rgba, pic.width, pic.height, lx - 0.5, ly - 0.5)
                };
                if c[3] == 0 {
                    continue;
                }
                let (ox, oy) = ((x - x0) as usize, (y - y0) as usize);
                let was = px(&out, w, ox, oy);
                set_px(&mut out, w, ox, oy, over(was, c));
            }
        }
    }
    Some(Drawn { x: x0, y: y0, width: w, height: h, rgba: out })
}

/// The picture at `(x, y)` (pixel middles at whole numbers), mixed from its four nearest pixels,
/// premultiplied.
fn bilinear(rgba: &[u8], w: usize, h: usize, x: f32, y: f32) -> [u8; 4] {
    let (fx, fy) = (x.floor(), y.floor());
    let (tx, ty) = (x - fx, y - fy);
    let mut acc = [0f32; 4];
    for (dx, dy, k) in
        [(0, 0, (1.0 - tx) * (1.0 - ty)), (1, 0, tx * (1.0 - ty)), (0, 1, (1.0 - tx) * ty), (1, 1, tx * ty)]
    {
        let (ix, iy) = (fx as i64 + dx, fy as i64 + dy);
        if ix < 0 || iy < 0 || ix >= w as i64 || iy >= h as i64 || k <= 0.0 {
            continue;
        }
        let c = px(rgba, w, ix as usize, iy as usize);
        let a = f32::from(c[3]) / 255.0 * k;
        acc[0] += f32::from(c[0]) * a;
        acc[1] += f32::from(c[1]) * a;
        acc[2] += f32::from(c[2]) * a;
        acc[3] += a;
    }
    if acc[3] <= 1e-4 {
        return [0; 4];
    }
    let un = |v: f32| (v / acc[3]).round().clamp(0.0, 255.0) as u8;
    [un(acc[0]), un(acc[1]), un(acc[2]), (acc[3] * 255.0).round().clamp(0.0, 255.0) as u8]
}

/// `drawn` laid on a transparent picture the canvas's size (`width × height`), what reaches past
/// it cut off.
pub fn on_canvas(drawn: &Drawn, width: u32, height: u32) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let mut out = vec![0u8; w * h * 4];
    for y in 0..drawn.height {
        for x in 0..drawn.width {
            let (cx, cy) = (drawn.x + x as i64, drawn.y + y as i64);
            if cx < 0 || cy < 0 || cx >= w as i64 || cy >= h as i64 {
                continue;
            }
            let c = px(&drawn.rgba, drawn.width, x, y);
            if c[3] > 0 {
                set_px(&mut out, w, cx as usize, cy as usize, c);
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Picking a part (docs D1).

/// The colours making up most of a sprite's silhouette edge (pixels beside transparency or the
/// canvas's edge): the commonest, and a second if it makes at least a quarter of the edge.
pub fn outline_colours(rgba: &[u8], width: u32, height: u32) -> Vec<[u8; 3]> {
    let (w, h) = (width as usize, height as usize);
    let mut counts: HashMap<[u8; 3], usize> = HashMap::new();
    let mut total = 0;
    for y in 0..h {
        for x in 0..w {
            if !solid(rgba, w, x, y) {
                continue;
            }
            let edge = x == 0
                || y == 0
                || x + 1 == w
                || y + 1 == h
                || !solid(rgba, w, x - 1, y)
                || !solid(rgba, w, x + 1, y)
                || !solid(rgba, w, x, y - 1)
                || !solid(rgba, w, x, y + 1);
            if edge {
                let c = px(rgba, w, x, y);
                *counts.entry([c[0], c[1], c[2]]).or_default() += 1;
                total += 1;
            }
        }
    }
    let mut v: Vec<([u8; 3], usize)> = counts.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut out: Vec<[u8; 3]> = v.first().map(|f| f.0).into_iter().collect();
    if let Some(second) = v.get(1)
        && second.1 * 4 >= total
    {
        out.push(second.0);
    }
    out
}

/// The part of pixel art `rgba` under `(x, y)`: a flood through pixels not of an outline colour
/// (from the tapped pixel, or the nearest such within 3), then the outline pixels touching it.
/// A mask the canvas's size (255 picked); none if nothing is there.
pub fn pick(rgba: &[u8], width: u32, height: u32, x: i64, y: i64) -> Option<Vec<u8>> {
    let (w, h) = (width as usize, height as usize);
    let outline = outline_colours(rgba, width, height);
    let is_outline = |x: usize, y: usize| {
        let c = px(rgba, w, x, y);
        outline.contains(&[c[0], c[1], c[2]])
    };
    let inside = |x: i64, y: i64| x >= 0 && y >= 0 && x < w as i64 && y < h as i64;
    let fillable =
        |x: i64, y: i64| inside(x, y) && solid(rgba, w, x as usize, y as usize) && !is_outline(x as usize, y as usize);
    // the start: the tap, or the nearest fillable pixel within 3
    let mut start = None;
    'find: for r in 0..=3i64 {
        let mut best: Option<(i64, (i64, i64))> = None;
        for dy in -r..=r {
            for dx in -r..=r {
                if dx.abs().max(dy.abs()) != r || !fillable(x + dx, y + dy) {
                    continue;
                }
                let d = dx * dx + dy * dy;
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, (x + dx, y + dy)));
                }
            }
        }
        if let Some((_, p)) = best {
            start = Some(p);
            break 'find;
        }
    }
    let mut mask = vec![0u8; w * h];
    match start {
        Some((sx, sy)) => {
            let mut queue = VecDeque::from([(sx, sy)]);
            if let Some(m) = mask.get_mut(sy as usize * w + sx as usize) {
                *m = 255;
            }
            while let Some((cx, cy)) = queue.pop_front() {
                for (nx, ny) in [(cx + 1, cy), (cx - 1, cy), (cx, cy + 1), (cx, cy - 1)] {
                    if fillable(nx, ny)
                        && let Some(m) = mask.get_mut(ny as usize * w + nx as usize)
                        && *m == 0
                    {
                        *m = 255;
                        queue.push_back((nx, ny));
                    }
                }
            }
            // the outline round what was reached
            let reached: Vec<(i64, i64)> = (0..h)
                .flat_map(|yy| (0..w).map(move |xx| (xx, yy)))
                .filter(|&(xx, yy)| mask.get(yy * w + xx).is_some_and(|&m| m == 255))
                .map(|(xx, yy)| (xx as i64, yy as i64))
                .collect();
            for (cx, cy) in reached {
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let (nx, ny) = (cx + dx, cy + dy);
                        if inside(nx, ny)
                            && solid(rgba, w, nx as usize, ny as usize)
                            && is_outline(nx as usize, ny as usize)
                            && let Some(m) = mask.get_mut(ny as usize * w + nx as usize)
                        {
                            *m = 255;
                        }
                    }
                }
            }
        }
        None => {
            // on an outline with nothing fillable near: the outline pixel alone
            if !inside(x, y) || !solid(rgba, w, x as usize, y as usize) {
                return None;
            }
            if let Some(m) = mask.get_mut(y as usize * w + x as usize) {
                *m = 255;
            }
        }
    }
    Some(mask)
}

// ---------------------------------------------------------------------------------------------
// Filling behind (docs D2).

/// Grows (`grow`) or shrinks a mask by `r` pixels (a square reach).
fn morph(mask: &[bool], w: usize, h: usize, r: usize, grow: bool) -> Vec<bool> {
    // across, then down
    let pass = |src: &[bool], across: bool| -> Vec<bool> {
        let mut out = vec![false; w * h];
        for y in 0..h {
            for x in 0..w {
                let mut any = !grow;
                let (lo, hi, at) = if across {
                    (x.saturating_sub(r), (x + r).min(w - 1), y)
                } else {
                    (y.saturating_sub(r), (y + r).min(h - 1), x)
                };
                for k in lo..=hi {
                    let i = if across { at * w + k } else { k * w + at };
                    let v = src.get(i).copied().unwrap_or(false);
                    if grow && v {
                        any = true;
                        break;
                    }
                    if !grow && !v {
                        any = false;
                        break;
                    }
                }
                if let Some(o) = out.get_mut(y * w + x) {
                    *o = any;
                }
            }
        }
        out
    };
    let across = pass(mask, true);
    pass(&across, false)
}

/// What a part cut from a layer left that the rest of that layer would have covered: the cut
/// pixels (`cut`, the canvas's size, 255 cut) within the rest's silhouette (`rest`, the layer
/// after the cut) once it's closed and its holes filled. True where Fill behind should paint.
pub fn gap(rest: &[u8], cut: &[u8], width: u32, height: u32, pixel_art: bool) -> Vec<bool> {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 {
        return Vec::new();
    }
    let r = if pixel_art { 3 } else { ((w.max(h) as f32) * 0.01).round().max(1.0) as usize };
    let silhouette: Vec<bool> = (0..w * h).map(|i| rest.get(i * 4 + 3).is_some_and(|&a| a > 0)).collect();
    let closed = morph(&morph(&silhouette, w, h, r, true), w, h, r, false);
    // holes: what the outside can't reach
    let mut outside = vec![false; w * h];
    let mut queue = VecDeque::new();
    for y in 0..h {
        for x in 0..w {
            if (x == 0 || y == 0 || x + 1 == w || y + 1 == h) && !closed.get(y * w + x).copied().unwrap_or(true) {
                if let Some(o) = outside.get_mut(y * w + x) {
                    *o = true;
                }
                queue.push_back((x, y));
            }
        }
    }
    while let Some((x, y)) = queue.pop_front() {
        let mut next = Vec::with_capacity(4);
        if x > 0 {
            next.push((x - 1, y));
        }
        if y > 0 {
            next.push((x, y - 1));
        }
        if x + 1 < w {
            next.push((x + 1, y));
        }
        if y + 1 < h {
            next.push((x, y + 1));
        }
        for (nx, ny) in next {
            let i = ny * w + nx;
            if !closed.get(i).copied().unwrap_or(true) && outside.get(i) == Some(&false) {
                if let Some(o) = outside.get_mut(i) {
                    *o = true;
                }
                queue.push_back((nx, ny));
            }
        }
    }
    (0..w * h)
        .map(|i| {
            let covered = !outside.get(i).copied().unwrap_or(true);
            let was_cut = cut.get(i).is_some_and(|&c| c >= 128);
            let empty = !silhouette.get(i).copied().unwrap_or(false);
            covered && was_cut && empty
        })
        .collect()
}

/// How near (pixels) a colour not of the outline must be for it to be used before an outline's.
const FILL_PREFER: u32 = 6;

/// Fills the `gap` in `rest` (the canvas's size) with the colour of the nearest pixel of the rest
/// that isn't an outline colour (an outline's only where none is within `FILL_PREFER`), nearest
/// first, so the body's own colours run in. Only the rest's own colours are used. Returns how many
/// pixels were filled.
pub fn fill(rest: &mut [u8], gap: &[bool], width: u32, height: u32) -> usize {
    let (w, h) = (width as usize, height as usize);
    let outline = outline_colours(rest, width, height);
    // nearest seeds of each sort, by a breadth-first walk over the gap (8 neighbours)
    let spread = |want_outline: bool| -> Vec<Option<(u32, [u8; 4])>> {
        let mut got: Vec<Option<(u32, [u8; 4])>> = vec![None; w * h];
        let mut queue = VecDeque::new();
        for y in 0..h {
            for x in 0..w {
                let c = px(rest, w, x, y);
                if c[3] == 0 || outline.contains(&[c[0], c[1], c[2]]) != want_outline {
                    continue;
                }
                // a seed next to the gap
                let mut by_gap = false;
                for dy in -1i64..=1 {
                    for dx in -1i64..=1 {
                        let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                        if nx >= 0
                            && ny >= 0
                            && (nx as usize) < w
                            && (ny as usize) < h
                            && gap.get(ny as usize * w + nx as usize) == Some(&true)
                        {
                            by_gap = true;
                        }
                    }
                }
                if by_gap {
                    queue.push_back((x, y, 0u32, c));
                }
            }
        }
        while let Some((x, y, d, c)) = queue.pop_front() {
            for dy in -1i64..=1 {
                for dx in -1i64..=1 {
                    let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                    if nx < 0 || ny < 0 || nx as usize >= w || ny as usize >= h {
                        continue;
                    }
                    let i = ny as usize * w + nx as usize;
                    if gap.get(i) == Some(&true)
                        && let Some(slot) = got.get_mut(i)
                        && slot.is_none()
                    {
                        *slot = Some((d + 1, c));
                        queue.push_back((nx as usize, ny as usize, d + 1, c));
                    }
                }
            }
        }
        got
    };
    let plain = spread(false);
    let lines = spread(true);
    let mut filled = 0;
    for i in 0..w * h {
        if gap.get(i) != Some(&true) {
            continue;
        }
        let pick = match (plain.get(i).copied().flatten(), lines.get(i).copied().flatten()) {
            (Some((dp, cp)), Some((dl, cl))) => Some(if dp <= FILL_PREFER || dp <= dl { cp } else { cl }),
            (Some((_, c)), None) | (None, Some((_, c))) => Some(c),
            (None, None) => None,
        };
        if let Some(c) = pick {
            set_px(rest, w, i % w, i / w, c);
            filled += 1;
        }
    }
    filled
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::expect_used)]
    use super::*;

    const INK: [u8; 4] = [20, 20, 30, 255];
    const SKIN: [u8; 4] = [90, 170, 60, 255];
    const SHIRT: [u8; 4] = [200, 60, 50, 255];

    fn canvas(w: usize, h: usize) -> Vec<u8> {
        vec![0; w * h * 4]
    }

    fn rect(img: &mut [u8], w: usize, x0: usize, y0: usize, x1: usize, y1: usize, c: [u8; 4]) {
        for y in y0..y1 {
            for x in x0..x1 {
                set_px(img, w, x, y, c);
            }
        }
    }

    /// An outlined box: ink round its edge, `fill` inside.
    fn boxed(img: &mut [u8], w: usize, x0: usize, y0: usize, x1: usize, y1: usize, fill: [u8; 4]) {
        rect(img, w, x0, y0, x1, y1, INK);
        rect(img, w, x0 + 1, y0 + 1, x1 - 1, y1 - 1, fill);
    }

    fn colours(img: &[u8]) -> HashSet<[u8; 4]> {
        img.chunks_exact(4).filter(|c| c[3] > 0).map(|c| [c[0], c[1], c[2], c[3]]).collect()
    }

    #[test]
    fn a_tap_inside_an_outlined_arm_picks_the_arm_and_its_outline() {
        let w = 40;
        let mut img = canvas(w, 40);
        boxed(&mut img, w, 10, 10, 22, 30, SHIRT); // body
        boxed(&mut img, w, 22, 12, 34, 17, SKIN); // arm, its outline against the body's
        let mask = pick(&img, 40, 40, 28, 14).unwrap();
        assert_eq!(mask[14 * w + 28], 255, "the arm");
        assert_eq!(mask[12 * w + 30], 255, "its outline");
        assert_eq!(mask[20 * w + 15], 0, "not the body");
        assert_eq!(mask[0], 0);
        // a tap on the outline itself starts from the nearest inside pixel
        let on_line = pick(&img, 40, 40, 33, 14).unwrap();
        assert_eq!(on_line[14 * w + 28], 255);
    }

    #[test]
    fn a_gap_is_left_only_where_the_rest_would_have_covered() {
        let w = 40;
        // an arm across the body: cutting it leaves a hole inside the body's silhouette
        let mut rest = canvas(w, 40);
        boxed(&mut rest, w, 10, 10, 30, 30, SHIRT);
        let mut cut = vec![0u8; w * 40];
        for y in 18..22 {
            for x in 12..28 {
                set_px(&mut rest, w, x, y, [0; 4]);
                cut[y * w + x] = 255;
            }
        }
        let g = gap(&rest, &cut, 40, 40, true);
        assert!(g[20 * w + 20], "inside the body");
        assert_eq!(g.iter().filter(|&&v| v).count(), 16 * 4);
        // an arm beside the body leaves none
        let mut beside = canvas(w, 40);
        boxed(&mut beside, w, 10, 10, 20, 30, SHIRT);
        let mut cut2 = vec![0u8; w * 40];
        for y in 12..16 {
            for x in 24..36 {
                cut2[y * w + x] = 255;
            }
        }
        assert!(!gap(&beside, &cut2, 40, 40, true).iter().any(|&v| v));
        // filling uses the rest's own colours, the body's before its outline
        let before = colours(&rest);
        assert_eq!(fill(&mut rest, &g, 40, 40), 64);
        assert_eq!(px(&rest, w, 20, 20), SHIRT);
        assert!(colours(&rest).is_subset(&before));
    }

    fn figure() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        // a body, an arm touching its right side, a head on top
        let w = 48;
        let mut body = canvas(w, 48);
        boxed(&mut body, w, 16, 16, 28, 36, SHIRT);
        let mut arm = canvas(w, 48);
        boxed(&mut arm, w, 28, 18, 40, 22, SKIN);
        let mut head = canvas(w, 48);
        boxed(&mut head, w, 18, 6, 26, 16, SKIN);
        (body, arm, head)
    }

    #[test]
    fn the_guesses_hang_the_arm_and_head_from_the_body_where_they_touch() {
        let (body, arm, head) = figure();
        let (b, a, h) = (LayerId(1), LayerId(2), LayerId(3));
        let g =
            guess(&[(a, PartKind::Arm, &arm), (b, PartKind::Other, &body), (h, PartKind::Head, &head)], 48, 48, true);
        let of = |id| g.iter().find(|x| x.layer == id).unwrap();
        assert_eq!(of(b).parent, None, "the biggest is the root");
        assert_eq!(of(a).parent, Some(b));
        assert_eq!(of(h).parent, Some(b));
        let j = of(a).joint;
        assert!((26.0..31.0).contains(&j[0]) && (18.0..23.0).contains(&j[1]), "where the arm meets the body: {j:?}");
        assert_eq!(j[0].fract(), 0.5, "a pixel's middle");
        let j = of(h).joint;
        assert!((14.0..19.0).contains(&j[1]), "the neck: {j:?}");
    }

    fn puppet_of(parts: &[(LayerId, Option<LayerId>, [f32; 2])]) -> Puppet {
        Puppet {
            group: LayerId(100),
            parts: parts
                .iter()
                .map(|&(layer, parent, joint)| Part { layer, kind: PartKind::Other, joint, parent, placed: true })
                .collect(),
            pose: Pose(parts.iter().map(|p| PartPose::rest(p.0)).collect()),
            frames: Vec::new(),
            pixel_steps: true,
        }
    }

    #[test]
    fn places_chain_from_the_root() {
        let (b, a, hnd) = (LayerId(1), LayerId(2), LayerId(3));
        let p = puppet_of(&[(b, None, [10.0, 10.0]), (a, Some(b), [20.0, 10.0]), (hnd, Some(a), [30.0, 10.0])]);
        let mut pose = p.pose.clone();
        pose.of_mut(b).unwrap().shift = [5.0, 0.0];
        pose.of_mut(a).unwrap().turn = 90.0;
        let pl = places(&p, &pose, true);
        // the hand's joint: moved with the body, then swung down about the shoulder
        let at = pl[&hnd].apply(Vec2::new(30.0, 10.0));
        assert!((at.x - 25.0).abs() < 1e-3 && (at.y - 20.0).abs() < 1e-3, "{at:?}");
    }

    #[test]
    fn rotsprite_keeps_a_one_pixel_outline_thin_and_adds_no_colours() {
        // an arm: a 1-pixel ink line round skin, turned 30° about its left end
        let w = 64;
        let mut arm = canvas(w, 64);
        boxed(&mut arm, w, 20, 30, 44, 34, SKIN);
        let mut pics = vec![PartPicture::new(LayerId(2), &arm, 64, 64).unwrap()];
        let mut p = puppet_of(&[(LayerId(2), None, [20.5, 32.0])]);
        p.pose.of_mut(LayerId(2)).unwrap().turn = 30.0;
        let drawn = draw(&p, &p.pose.clone(), &mut pics, &[LayerId(2)], true).unwrap();
        let got = colours(&drawn.rgba);
        assert!(got.is_subset(&HashSet::from([INK, SKIN])), "{got:?}");
        // the long side stays one pixel thick: no row across the middle has two ink pixels in a
        // run between skin
        let has_skin = got.contains(&SKIN);
        assert!(has_skin);
        // quarter turns are exact
        p.pose.of_mut(LayerId(2)).unwrap().turn = 90.0;
        let q = draw(&p, &p.pose.clone(), &mut pics, &[LayerId(2)], true).unwrap();
        let ink = q.rgba.chunks_exact(4).filter(|c| *c == INK).count();
        let skin = q.rgba.chunks_exact(4).filter(|c| *c == SKIN).count();
        assert_eq!((ink, skin), (24 * 2 + 2 * 2, 22 * 2), "every pixel kept, none added");
        let [x0, y0, x1, y1] = bounds(&q.rgba, q.width as u32, q.height as u32).unwrap();
        assert_eq!((x1 - x0, y1 - y0), (4, 24), "turned on its end");
    }

    #[test]
    fn a_colour_hidden_under_zero_alpha_never_shows() {
        let w = 16;
        let mut img = canvas(w, 16);
        rect(&mut img, w, 0, 0, 16, 16, [255, 0, 255, 0]); // magenta with no alpha
        boxed(&mut img, w, 4, 4, 12, 12, SKIN);
        let mut pics = vec![PartPicture::new(LayerId(1), &img, 16, 16).unwrap()];
        let mut p = puppet_of(&[(LayerId(1), None, [8.0, 8.0])]);
        p.pose.of_mut(LayerId(1)).unwrap().turn = 20.0;
        let d = draw(&p, &p.pose.clone(), &mut pics, &[LayerId(1)], true).unwrap();
        assert!(!d.rgba.chunks_exact(4).any(|c| c[0] == 255 && c[2] == 255), "no magenta");
    }

    #[test]
    fn unturned_parts_move_by_whole_pixels_and_draw_in_order() {
        let w = 32;
        let mut back = canvas(w, 32);
        rect(&mut back, w, 4, 4, 12, 12, SHIRT);
        let mut front = canvas(w, 32);
        rect(&mut front, w, 8, 8, 16, 16, SKIN);
        let (b, f) = (LayerId(1), LayerId(2));
        let mut pics = vec![PartPicture::new(b, &back, 32, 32).unwrap(), PartPicture::new(f, &front, 32, 32).unwrap()];
        let mut p = puppet_of(&[(b, None, [8.0, 8.0]), (f, Some(b), [12.0, 12.0])]);
        p.pose.of_mut(b).unwrap().shift = [2.3, 0.0];
        let d = draw(&p, &p.pose.clone(), &mut pics, &[b, f], true).unwrap();
        let full = on_canvas(&d, 32, 32);
        assert_eq!(px(&full, w, 6, 6), SHIRT, "moved 2 pixels right");
        assert_eq!(px(&full, w, 5, 6), [0; 4]);
        assert_eq!(px(&full, w, 11, 11), SKIN, "the front over the back");
    }

    #[test]
    fn mirror_swaps_partners_turns() {
        let names =
            vec![(LayerId(1), "body".to_owned()), (LayerId(2), "leg".to_owned()), (LayerId(3), "leg 2".to_owned())];
        let pairs = partners(&names);
        assert_eq!(pairs, vec![(LayerId(2), LayerId(3))]);
        let mut pose = Pose(vec![PartPose::rest(LayerId(1)), PartPose::rest(LayerId(2)), PartPose::rest(LayerId(3))]);
        pose.of_mut(LayerId(2)).unwrap().turn = 20.0;
        pose.of_mut(LayerId(3)).unwrap().turn = -15.0;
        let m = mirrored(&pose, &pairs);
        assert_eq!((m.of(LayerId(2)).unwrap().turn, m.of(LayerId(3)).unwrap().turn), (-15.0, 20.0));
    }

    #[test]
    fn joints_follow_the_canvas_and_the_root_can_change() {
        let (b, a, h) = (LayerId(1), LayerId(2), LayerId(3));
        let mut p = puppet_of(&[(b, None, [10.0, 10.0]), (a, Some(b), [20.0, 10.0]), (h, Some(a), [30.0, 10.0])]);
        p.follow(Affine::translate(Vec2::new(4.0, -2.0)));
        assert_eq!(p.part(a).unwrap().joint, [24.0, 8.0]);
        p.make_root(h);
        assert_eq!(p.root(), Some(h));
        assert_eq!(p.part(a).unwrap().parent, Some(h));
        assert_eq!(p.part(b).unwrap().parent, Some(a));
    }

    #[test]
    fn a_puppet_mends_to_its_group() {
        let mut doc = Document::new(32, 32);
        let first = doc.current();
        let a = doc.add_layer();
        let b = doc.add_layer();
        // a group of the three
        for id in [first, a, b] {
            doc.toggle_pick(id);
        }
        let group = doc.group_chosen().expect("grouped");
        let mut p =
            puppet_of(&[(first, None, [1.0, 1.0]), (a, Some(first), [2.0, 2.0]), (LayerId(999), Some(a), [3.0, 3.0])]);
        p.group = group;
        p.frames.push(PoseFrame { frame: LayerId(777), pose: Pose::default() });
        let p = p.repaired(&doc).unwrap();
        let ids: HashSet<LayerId> = p.parts.iter().map(|x| x.layer).collect();
        assert_eq!(ids, HashSet::from([first, a, b]), "the gone part dropped, the new member made one");
        assert!(!p.part(b).unwrap().placed);
        assert_eq!(p.pose.0.len(), 3);
        assert!(p.frames.is_empty());
        // its group gone: the puppet goes too
        assert!(p.clone().repaired(&Document::new(32, 32)).is_none());
    }
}
