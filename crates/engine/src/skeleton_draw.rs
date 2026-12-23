//! Moves a character's pixels with its skeleton (docs/pixel-art/10-pose-tool-design.md): each pixel
//! is given to a bone by spreading out from the bones inside the drawing, then drawn from nine
//! points of it where the pose puts them, limb over limb, the outline drawn again where turning
//! broke it. Everything keeps the character's own colours.

use std::collections::{HashMap, HashSet};

use crate::puppet::Drawn;
use crate::skeleton::{Curve, Hidden, JointId, Limb, Point, Pose, Skeleton, dist, get, put};

type Colour = [u8; 4];

fn solid(c: Colour) -> bool {
    c[3] >= 128
}

/// How far apart two colours are, their transparency aside.
fn apart(a: Colour, b: Colour) -> f64 {
    let d = |x: u8, y: u8| (f64::from(x) - f64::from(y)).powi(2);
    (d(a[0], b[0]) + d(a[1], b[1]) + d(a[2], b[2])).sqrt()
}

/// What is drawn whole, in front of or behind the rest.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Sheet {
    /// The body's colours kept behind the limbs that lie over it.
    Behind,
    Limb(Limb),
    /// A limb's flesh the drawing hides.
    Hidden(Limb),
}

impl Sheet {
    fn depth(self, pose: &Pose) -> f32 {
        match self {
            Sheet::Behind => -99.0,
            Sheet::Limb(l) => pose.depth(l),
            Sheet::Hidden(l) => pose.depth(l) - 0.5,
        }
    }
}

struct Bone {
    id: JointId,
    /// The joint it starts at.
    from: JointId,
    limb: Limb,
    /// It's the first of its limb.
    starts: bool,
    rest: Curve,
    length: f64,
    /// How thick the drawing is round it, from its middle.
    thick: f64,
    /// The bones before and after it, that a pixel near its ends bends with.
    before: Option<usize>,
    after: Option<usize>,
    bends_before: bool,
    bends_after: bool,
}

/// Where a point of a pixel is beside a bone.
#[derive(Clone, Copy, Default)]
struct Beside {
    along: f32,
    past: f32,
    side: f32,
}

/// A bone a pixel goes part of the way with, how much, and where it is beside it.
type Near = (usize, f64, Beside);

/// One of a pixel's nine points.
#[derive(Clone, Copy)]
struct Sample {
    bone: usize,
    sheet: usize,
    colour: Colour,
    at: Beside,
    /// A second bone it goes part of the way with, and how much.
    near: Option<Near>,
}

/// A character's pixels, each given to its bone.
pub struct Flesh {
    x: i64,
    y: i64,
    width: usize,
    height: usize,
    pixels: Vec<Colour>,
    bones: Vec<Bone>,
    /// Each pixel's bone.
    owner: Vec<Option<usize>>,
    sheets: Vec<Sheet>,
    samples: Vec<Sample>,
    line: Option<Colour>,
    strokes: HashSet<Colour>,
}

/// Points still to spread from, nearest first.
#[derive(Default)]
struct Nearest(Vec<(f64, usize, usize)>);

impl Nearest {
    fn cost(&self, i: usize) -> f64 {
        self.0.get(i).map_or(f64::MAX, |e| e.0)
    }

    fn push(&mut self, e: (f64, usize, usize)) {
        self.0.push(e);
        let mut i = self.0.len() - 1;
        while i > 0 {
            let up = (i - 1) / 2;
            if self.cost(up) <= self.cost(i) {
                break;
            }
            self.0.swap(up, i);
            i = up;
        }
    }

    fn pop(&mut self) -> Option<(f64, usize, usize)> {
        if self.0.is_empty() {
            return None;
        }
        let first = self.0.swap_remove(0);
        let mut i = 0;
        loop {
            let mut a = 2 * i + 1;
            if a >= self.0.len() {
                break;
            }
            if self.cost(a + 1) < self.cost(a) {
                a += 1;
            }
            if self.cost(i) <= self.cost(a) {
                break;
            }
            self.0.swap(i, a);
            i = a;
        }
        Some(first)
    }
}

/// Counts of colours, in the order they were met.
#[derive(Default)]
struct Tally {
    order: Vec<(Colour, usize)>,
    at: HashMap<Colour, usize>,
}

impl Tally {
    fn add(&mut self, c: Colour) {
        let i = *self.at.entry(c).or_insert_with(|| {
            self.order.push((c, 0));
            self.order.len() - 1
        });
        if let Some(e) = self.order.get_mut(i) {
            e.1 += 1;
        }
    }

    fn count(&self, c: Colour) -> usize {
        self.at.get(&c).and_then(|&i| self.order.get(i)).map_or(0, |e| e.1)
    }

    /// The commonest colour (the first met of equals) `wanted` takes.
    fn most(&self, wanted: impl Fn(Colour) -> bool) -> Option<Colour> {
        let mut best: Option<(Colour, usize)> = None;
        for &(c, n) in self.order.iter().filter(|(c, _)| wanted(*c)) {
            if best.is_none_or(|b| n > b.1) {
                best = Some((c, n));
            }
        }
        best.map(|b| b.0)
    }
}

const SIDES: [(i64, i64); 4] = [(-1, 0), (1, 0), (0, -1), (0, 1)];

/// A cut-out of the canvas round the character.
struct Cut {
    x: i64,
    y: i64,
    w: usize,
    h: usize,
    px: Vec<Colour>,
}

impl Cut {
    fn new(rgba: &[u8], width: u32, height: u32, margin: i64) -> Option<Cut> {
        let [x0, y0, x1, y1] = crate::puppet::bounds(rgba, width, height)?.map(i64::from);
        let (x, y) = (x0 - margin, y0 - margin);
        let (w, h) = ((x1 - x0 + 2 * margin) as usize, (y1 - y0 + 2 * margin) as usize);
        let mut px = vec![[0; 4]; w * h];
        let rows = rgba.as_chunks::<4>().0;
        for cy in y0..y1 {
            for cx in x0..x1 {
                let c = get(rows, cy as usize * width as usize + cx as usize);
                if solid(c) {
                    put(&mut px, (cy - y) as usize * w + (cx - x) as usize, [c[0], c[1], c[2], 255]);
                }
            }
        }
        Some(Cut { x, y, w, h, px })
    }

    /// The pixel `(dx, dy)` from `i`, if it's in the cut-out.
    fn beside(&self, i: usize, (dx, dy): (i64, i64)) -> Option<usize> {
        let (x, y) = ((i % self.w) as i64 + dx, (i / self.w) as i64 + dy);
        (x >= 0 && y >= 0 && x < self.w as i64 && y < self.h as i64).then(|| y as usize * self.w + x as usize)
    }

    fn colour(&self, i: usize) -> Colour {
        get(&self.px, i)
    }

    fn is_solid(&self, i: usize) -> bool {
        solid(self.colour(i))
    }

    /// Pixel `i`'s middle, canvas pixels.
    fn middle(&self, i: usize) -> Point {
        [(self.x + (i % self.w) as i64) as f64 + 0.5, (self.y + (i / self.w) as i64) as f64 + 0.5]
    }

    /// The pixel canvas point `p` is in.
    fn at(&self, p: Point) -> Option<usize> {
        let (x, y) = (p[0].floor() as i64 - self.x, p[1].floor() as i64 - self.y);
        (x >= 0 && y >= 0 && x < self.w as i64 && y < self.h as i64).then(|| y as usize * self.w + x as usize)
    }

    /// The colour the character is outlined in, if it is.
    fn outline(&self) -> Option<Colour> {
        let mut tally = Tally::default();
        for i in (0..self.px.len()).filter(|&i| self.is_solid(i)) {
            if SIDES.iter().any(|&d| self.beside(i, d).is_none_or(|j| !self.is_solid(j))) {
                tally.add(self.colour(i));
            }
        }
        let line = tally.most(|_| true)?;
        let (all, near) = tally
            .order
            .iter()
            .fold((0, 0), |(all, near), &(c, n)| (all + n, near + if apart(c, line) < 60.0 { n } else { 0 }));
        (near * 2 >= all).then_some(line)
    }

    /// The colours drawn as line: near the outline's, but not those that mostly fill areas (a dark
    /// dress isn't an outline).
    fn strokes(&self, line: Colour) -> HashSet<Colour> {
        let dark = |c: Colour| solid(c) && apart(c, line) < 48.0;
        let mut fills: HashMap<Colour, (usize, usize)> = HashMap::new();
        for i in (0..self.px.len()).filter(|&i| dark(self.colour(i))) {
            let whole = (-1..2)
                .flat_map(|dy| (-1..2).map(move |dx| (dx, dy)))
                .all(|d| self.beside(i, d).is_some_and(|j| dark(self.colour(j))));
            let f = fills.entry(self.colour(i)).or_default();
            f.0 += 1;
            f.1 += usize::from(whole);
        }
        fills.into_iter().filter(|(_, (n, whole))| !(*n > 40 && *whole * 2 > *n)).map(|(c, _)| c).collect()
    }

    /// How far each pixel is from a line or the drawing's edge.
    fn depths(&self, strokes: &HashSet<Colour>) -> Vec<f32> {
        let mut d: Vec<f32> =
            self.px.iter().map(|c| if !solid(*c) || strokes.contains(c) { 0.0 } else { 1e6 }).collect();
        let w = self.w;
        let mut relax = |i: usize, near: [(usize, f64); 4]| {
            for (j, cost) in near {
                let v = f64::from(get(&d, j)) + cost;
                if v < f64::from(get(&d, i)) {
                    put(&mut d, i, v as f32);
                }
            }
        };
        for y in 1..self.h.saturating_sub(1) {
            for x in 1..w.saturating_sub(1) {
                let i = y * w + x;
                relax(i, [(i - 1, 1.0), (i - w, 1.0), (i - w - 1, 1.41), (i - w + 1, 1.41)]);
            }
        }
        for y in (1..self.h.saturating_sub(1)).rev() {
            for x in (1..w.saturating_sub(1)).rev() {
                let i = y * w + x;
                relax(i, [(i + 1, 1.0), (i + w, 1.0), (i + w + 1, 1.41), (i + w - 1, 1.41)]);
            }
        }
        d
    }
}

impl Flesh {
    /// Gives the pixels of `rgba` (straight, `width × height`: the character at rest) to
    /// `skeleton`'s bones. None when nothing is drawn.
    pub fn new(skeleton: &Skeleton, rgba: &[u8], width: u32, height: u32) -> Option<Flesh> {
        let widest = skeleton.hidden.iter().map(|h| h.radius).fold(0.0, f64::max);
        let cut = Cut::new(rgba, width, height, 3 + widest.ceil() as i64)?;
        let line = cut.outline();
        let strokes = line.map(|l| cut.strokes(l)).unwrap_or_default();
        let rest = skeleton.rest();
        let mut bones: Vec<Bone> = Vec::new();
        for j in &skeleton.joints {
            let (Some(p), Some(curve)) = (j.parent.and_then(|p| skeleton.joint(p)), skeleton.curve(&rest, j.id)) else {
                continue;
            };
            bones.push(Bone {
                id: j.id,
                from: p.id,
                limb: j.limb,
                starts: p.limb != j.limb,
                rest: curve,
                length: dist(j.at, p.at).max(0.5),
                thick: 1.5,
                before: None,
                after: None,
                bends_before: !(p.smooth && p.limb == j.limb),
                bends_after: !j.smooth,
            });
        }
        if bones.is_empty() {
            return None;
        }
        let index: HashMap<JointId, usize> = bones.iter().enumerate().map(|(i, b)| (b.id, i)).collect();
        for b in &mut bones {
            b.before = skeleton.joint(b.id).and_then(|j| j.parent).and_then(|p| index.get(&p)).copied();
            let limb = b.limb;
            b.after = skeleton.children(b.id).find(|k| k.limb == limb).and_then(|k| index.get(&k.id)).copied();
        }
        let owner = own(skeleton, &cut, &strokes, &mut bones, &index);

        // what is drawn: the character's pixels, the body kept behind its limbs, hidden limbs
        let mut sheets = vec![Sheet::Behind];
        for b in &bones {
            if !sheets.contains(&Sheet::Limb(b.limb)) {
                sheets.push(Sheet::Limb(b.limb));
            }
        }
        let sheet_of = |sheets: &[Sheet], s: Sheet| sheets.iter().position(|x| *x == s).unwrap_or(0);
        let mut drawn: Vec<(usize, usize, Colour, usize)> = Vec::new();
        for (i, o) in owner.iter().enumerate() {
            if let Some((o, b)) = o.and_then(|o| Some((o, bones.get(o)?))) {
                drawn.push((i, o, cut.colour(i), sheet_of(&sheets, Sheet::Limb(b.limb))));
            }
        }
        for (i, from) in behind(&cut, &owner, &bones, &strokes) {
            if let Some(o) = get(&owner, from) {
                drawn.push((i, o, cut.colour(from), 0));
            }
        }
        if let Some(line) = line {
            for h in &skeleton.hidden {
                let Some((o, b)) = index.get(&h.bone).and_then(|&o| Some((o, bones.get(o)?))) else { continue };
                let sheet = Sheet::Hidden(b.limb);
                if !sheets.contains(&sheet) {
                    sheets.push(sheet);
                }
                let sheet = sheet_of(&sheets, sheet);
                for i in 0..cut.px.len() {
                    let at = b.rest.beside(cut.middle(i));
                    if at.distance > h.radius + 1.0 || at.along > h.to {
                        continue;
                    }
                    let side = if h.flip { -at.side } else { at.side };
                    let [r, g, b] = if side > h.radius * 0.3 { h.dark } else { h.light };
                    let colour = if at.distance > h.radius { line } else { [r, g, b, 255] };
                    drawn.push((i, o, colour, sheet));
                }
            }
        }
        let samples = drawn.into_iter().flat_map(|(i, o, colour, sheet)| {
            let [mx, my] = cut.middle(i);
            let bones = &bones;
            (0..9).filter_map(move |k| {
                let p = [mx + f64::from(k % 3 - 1) / 3.0, my + f64::from(k / 3 - 1) / 3.0];
                sample(bones, o, p).map(|(at, near)| Sample { bone: o, sheet, colour, at, near })
            })
        });
        let samples = samples.collect();
        let Cut { x, y, w, h, px } = cut;
        Some(Flesh { x, y, width: w, height: h, pixels: px, bones, owner, sheets, samples, line, strokes })
    }

    /// The joint whose bone the pixel canvas point `p` is on follows, at rest.
    pub fn bone_at(&self, p: Point) -> Option<JointId> {
        let (x, y) = (p[0].floor() as i64 - self.x, p[1].floor() as i64 - self.y);
        if x < 0 || y < 0 || x >= self.width as i64 || y >= self.height as i64 {
            return None;
        }
        get(&self.owner, y as usize * self.width + x as usize).and_then(|o| self.bones.get(o)).map(|b| b.id)
    }

    /// Each pixel that follows a bone (canvas pixels), and the joint the bone ends at.
    pub fn owners(&self) -> impl Iterator<Item = (i64, i64, JointId)> {
        self.owner.iter().enumerate().filter_map(|(i, o)| {
            let b = self.bones.get((*o)?)?;
            Some((self.x + (i % self.width) as i64, self.y + (i / self.width) as i64, b.id))
        })
    }

    /// Flesh for the bone ending at joint `id`, which the drawing hides: as thick as the rest of its
    /// limb, or the other side's, and in its colours. None for a bone of the body.
    pub fn hidden(&self, skeleton: &Skeleton, id: JointId) -> Option<Hidden> {
        let bone = self.bones.iter().find(|b| b.id == id)?;
        if bone.limb == Limb::Core {
            return None;
        }
        let pair = skeleton.joint(id).and_then(|j| j.pair);
        let mirrored = pair.and_then(|p| skeleton.joint(p)).map(|j| j.limb);
        // the colours of some bones' pixels, their lines aside; none for too few to go by
        let look = |wanted: &dyn Fn(&Bone) -> bool| {
            let mut tally = Tally::default();
            for (o, c) in self.owner.iter().zip(&self.pixels) {
                if o.and_then(|o| self.bones.get(o)).is_some_and(wanted) && !self.strokes.contains(c) {
                    tally.add(*c);
                }
            }
            (tally.order.iter().map(|e| e.1).sum::<usize>() >= 12).then_some(tally)
        };
        // its own (a thigh over a boot), then its limb's, then the other side's
        let tally = look(&|b| b.id == id)
            .or_else(|| look(&|b| b.limb == bone.limb))
            .or_else(|| look(&|b| Some(b.limb) == mirrored))?;
        let light = tally.most(|_| true)?;
        let bright = |c: Colour| u32::from(c[0]) * 3 + u32::from(c[1]) * 6 + u32::from(c[2]);
        let dark = tally.most(|c| bright(c) < bright(light) && apart(c, light) < 100.0).unwrap_or(light);
        let thick = |limb: Option<Limb>| {
            self.bones.iter().filter(|b| Some(b.limb) == limb && b.thick > 1.5).map(|b| b.thick).fold(0.0, f64::max)
        };
        // (a small sprite's limbs are mostly line, and measure too thin)
        let least = (self.height as f64 * 0.022).max(1.5);
        let radius = thick(Some(bone.limb)).max(thick(mirrored)).max(least).min(bone.length * 0.45);
        let rgb = |c: Colour| [c[0], c[1], c[2]];
        // a thigh is only hidden at its top, under the clothes
        let to = if bone.limb.is_leg() { 0.45 } else { 1.0 };
        Some(Hidden { bone: id, radius, light: rgb(light), dark: rgb(dark), flip: false, to })
    }

    /// The character in `pose`, in its own colours; at rest, exactly as drawn.
    pub fn draw(&self, skeleton: &Skeleton, pose: &Pose) -> Drawn {
        let posed = skeleton.posed(pose);
        let lines: Vec<Option<Curve>> = self.bones.iter().map(|b| skeleton.curve(&posed, b.id)).collect();
        let moved: Vec<bool> =
            self.bones.iter().zip(&lines).map(|(b, l)| l.as_ref().is_some_and(|l| l.differs(&b.rest))).collect();
        let whole = |x: i64, y: i64, width: usize, height: usize, px: &[Colour]| Drawn {
            x,
            y,
            width,
            height,
            rgba: px.concat(),
        };
        if !moved.contains(&true) {
            return whole(self.x, self.y, self.width, self.height, &self.pixels);
        }
        // where every point goes, then a picture big enough to hold them
        let place = |bone: usize, b: Beside| {
            lines
                .get(bone)
                .and_then(Option::as_ref)
                .map_or([0.0; 2], |l| l.place(f64::from(b.along), f64::from(b.past), f64::from(b.side)))
        };
        let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
        let placed: Vec<Point> = self
            .samples
            .iter()
            .map(|s| {
                let mut p = place(s.bone, s.at);
                if let Some((bone, k, at)) = s.near {
                    let q = place(bone, at);
                    p = [p[0] + (q[0] - p[0]) * k, p[1] + (q[1] - p[1]) * k];
                }
                low = [low[0].min(p[0]), low[1].min(p[1])];
                high = [high[0].max(p[0]), high[1].max(p[1])];
                p
            })
            .collect();
        let (x0, y0) = (low[0].floor() as i64 - 2, low[1].floor() as i64 - 2);
        let w = (high[0].floor() as i64 - x0 + 3).clamp(1, LARGEST) as usize;
        let h = (high[1].floor() as i64 - y0 + 3).clamp(1, LARGEST) as usize;
        let size = w * h;

        // each sheet's pixels: how many points landed there, and the colour of the nearest its middle
        let mut landed: Vec<(u16, f32, Colour)> = vec![(0, 9.0, [0; 4]); size * self.sheets.len()];
        for (s, p) in self.samples.iter().zip(&placed) {
            let (fx, fy) = (p[0].floor(), p[1].floor());
            let (x, y) = (fx as i64 - x0, fy as i64 - y0);
            if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
                continue;
            }
            let d = (p[0] - fx - 0.5).powi(2) + (p[1] - fy - 0.5).powi(2);
            if let Some(l) = landed.get_mut(s.sheet * size + y as usize * w + x as usize) {
                l.0 = l.0.saturating_add(1);
                if d < f64::from(l.1) {
                    (l.1, l.2) = (d as f32, s.colour);
                }
            }
        }
        let count = |sheet: usize, i: usize| landed.get(sheet * size + i).map_or(0, |l| l.0);
        let depths: Vec<f32> = self.sheets.iter().map(|s| s.depth(pose)).collect();
        let mut order: Vec<usize> = (0..self.sheets.len()).collect();
        order.sort_by(|&a, &b| get(&depths, b).total_cmp(&get(&depths, a)).then(a.cmp(&b)));
        let mut out = vec![[0; 4]; size];
        let mut top: Vec<Option<usize>> = vec![None; size];
        for i in 0..size {
            if let Some(&sheet) = order.iter().find(|&&s| count(s, i) >= 4) {
                put(&mut out, i, landed.get(sheet * size + i).map_or([0; 4], |l| l.2));
                put(&mut top, i, Some(sheet));
            }
        }
        let inner = |i: usize| (1..w - 1).contains(&(i % w)) && i >= w && i + w < size;
        let sides = |i: usize| [i - 1, i + 1, i - w, i + w];
        let middle = |i: usize| [(x0 + (i % w) as i64) as f64 + 0.5, (y0 + (i / w) as i64) as f64 + 0.5];
        // pinholes where a joint has stretched
        let mut mended = Vec::new();
        for i in (0..size).filter(|&i| inner(i) && get(&top, i).is_none()) {
            let near: Vec<usize> = sides(i).into_iter().filter(|&k| get(&top, k).is_some()).collect();
            if near.len() == 4 || (near.len() == 3 && order.iter().any(|&s| count(s, i) > 0)) {
                let from = near.iter().copied().find(|&k| !self.strokes.contains(&get(&out, k)));
                if let Some(from) = from.or(near.first().copied()) {
                    mended.push((i, get(&out, from), get(&top, from)));
                }
            }
        }
        for (i, colour, sheet) in mended {
            put(&mut out, i, colour);
            put(&mut top, i, sheet);
        }
        if let Some(line) = self.line {
            for i in self.broken_outline(&out, &top, &moved, &posed, &depths, inner, sides, middle) {
                put(&mut out, i, line);
            }
        }
        whole(x0, y0, w, h, &out)
    }

    /// The pixels of a drawn pose (`out`, each from sheet `top`) at the edge of something moved
    /// that aren't line: where turning broke the outline.
    fn broken_outline(
        &self,
        out: &[Colour],
        top: &[Option<usize>],
        moved: &[bool],
        posed: &crate::skeleton::Posed,
        depths: &[f32],
        inner: impl Fn(usize) -> bool,
        sides: impl Fn(usize) -> [usize; 4],
        middle: impl Fn(usize) -> Point,
    ) -> Vec<usize> {
        let sheet_moved: Vec<bool> = self
            .sheets
            .iter()
            .map(|s| match s {
                Sheet::Limb(l) => self.bones.iter().zip(moved).any(|(b, m)| *m && b.limb == *l),
                _ => true,
            })
            .collect();
        // round where a limb joins the body it has no line of its own
        let joins: Vec<Option<(Point, f64)>> = self
            .sheets
            .iter()
            .map(|s| {
                let Sheet::Limb(l) = s else { return None };
                if *l == Limb::Core {
                    return None;
                }
                let first = self.bones.iter().find(|b| b.limb == *l && b.starts)?;
                Some((posed.point(first.from), first.thick * 1.6 + 1.5))
            })
            .collect();
        let is_line = |i: usize| self.strokes.contains(&get(out, i));
        (0..out.len())
            .filter(|&i| {
                let Some(sheet) = get(top, i) else { return false };
                if !get(&sheet_moved, sheet) || is_line(i) {
                    return false;
                }
                if !inner(i) {
                    return true;
                }
                sides(i).into_iter().any(|k| {
                    let Some(other) = get(top, k) else { return true };
                    if sheet == 0 || other == sheet || get(depths, other) >= get(depths, sheet) || is_line(k) {
                        return false;
                    }
                    // (its own hidden flesh carries on from it)
                    let own_flesh = matches!((self.sheets.get(sheet), self.sheets.get(other)),
                        (Some(Sheet::Limb(a)), Some(Sheet::Hidden(b))) if a == b);
                    !own_flesh && get(&joins, sheet).is_some_and(|(at, reach)| dist(middle(i), at) > reach)
                })
            })
            .collect()
    }
}

/// The widest or tallest a drawn pose may be.
const LARGEST: i64 = 4096;

/// Point `p` of a pixel beside bone `o`, and beside the bone it bends with near `o`'s end.
fn sample(bones: &[Bone], o: usize, p: Point) -> Option<(Beside, Option<Near>)> {
    let b = bones.get(o)?;
    let beside = |b: &Bone| {
        let at = b.rest.beside(p);
        Beside { along: at.along as f32, past: at.past as f32, side: at.side as f32 }
    };
    let along = b.rest.beside(p).along;
    let reach = (b.thick * 0.8).max(1.5);
    let (start, end) = (along * b.length, (1.0 - along) * b.length);
    let (other, d) = if start < reach && start <= end && b.bends_before {
        (b.before, start)
    } else if end < reach && b.bends_after {
        (b.after, end)
    } else {
        (None, 0.0)
    };
    let near = other.and_then(|n| Some((n, 0.5 * (1.0 - d / reach), beside(bones.get(n)?))));
    Some((beside(b), near))
}

/// Gives each solid pixel to a bone, and measures how thick the drawing is round each.
fn own(
    skeleton: &Skeleton,
    cut: &Cut,
    strokes: &HashSet<Colour>,
    bones: &mut [Bone],
    index: &HashMap<JointId, usize>,
) -> Vec<Option<usize>> {
    let depths = cut.depths(strokes);
    let is_line = |i: usize| strokes.contains(&cut.colour(i));
    let mut owner: Vec<Option<usize>> = vec![None; cut.px.len()];
    let mut open = Nearest::default();
    for (k, b) in bones.iter_mut().enumerate() {
        let mut seeds: Vec<usize> = Vec::new();
        let (mut sum, mut n) = (0.0, 0.0);
        for s in 0..=48 {
            let f = b.rest.at(f64::from(s) / 48.0);
            if let Some(q) = cut.at([f[0], f[1]]).filter(|&q| cut.is_solid(q)) {
                if !seeds.contains(&q) {
                    seeds.push(q);
                }
                sum += f64::from(get(&depths, q));
                n += 1.0;
            }
        }
        b.thick = if n > 0.0 { (sum / n).max(1.5) } else { 1.5 };
        // where a limb lies over this bone the colour changes: those pixels are left to the limb
        let mut usual: Option<(usize, usize)> = None;
        for &q in seeds.iter().filter(|&&q| !is_line(q)) {
            let alike = seeds.iter().filter(|&&o| apart(cut.colour(o), cut.colour(q)) < 50.0).count();
            if usual.is_none_or(|(_, m)| alike > m) {
                usual = Some((q, alike));
            }
        }
        for &q in &seeds {
            let other = usual.is_some_and(|(u, _)| apart(cut.colour(q), cut.colour(u)) >= 60.0);
            open.push((if other { 4.0 } else { 0.0 }, q, k));
        }
    }
    // out from the bones, nearest first: across a line or a change of colour is further, along a
    // thick limb quicker
    while let Some((d, i, k)) = open.pop() {
        if get(&owner, i).is_some() {
            continue;
        }
        put(&mut owner, i, Some(k));
        let speed = bones.get(k).map_or(1.0, |b| b.thick.powf(0.8));
        for dy in -1..2 {
            for dx in -1..2 {
                let Some(j) = cut.beside(i, (dx, dy)).filter(|&j| j != i) else { continue };
                if get(&owner, j).is_some() || !cut.is_solid(j) {
                    continue;
                }
                let step = if dx != 0 && dy != 0 { 1.41 } else { 1.0 };
                let line = if is_line(j) { 2.5 } else { 0.0 };
                let change = (apart(cut.colour(i), cut.colour(j)) / 80.0).min(3.0);
                open.push((d + (step + line + change) / speed, j, k));
            }
        }
    }
    let nearest = |bones: &[Bone], among: &[usize], p: Point| {
        let mut best: Option<(f64, usize)> = None;
        for &k in among {
            let Some(b) = bones.get(k) else { continue };
            let d = b.rest.beside(p).distance;
            if best.is_none_or(|(m, _)| d < m) {
                best = Some((d, k));
            }
        }
        best.map(|b| b.1)
    };
    // loose bits go to the nearest bone
    let all: Vec<usize> = (0..bones.len()).collect();
    for i in 0..owner.len() {
        if cut.is_solid(i) && get(&owner, i).is_none() {
            put(&mut owner, i, nearest(bones, &all, cut.middle(i)));
        }
    }
    // what is past the shoulder is the arm's, or a raised arm leaves scraps at the armpit
    for (k, b) in bones.iter().enumerate().filter(|(_, b)| b.limb == Limb::Core) {
        let arm = skeleton.children(b.id).find(|j| j.limb.is_arm()).and_then(|j| index.get(&j.id)).copied();
        if arm.is_none() {
            continue;
        }
        for i in 0..owner.len() {
            if get(&owner, i) == Some(k) {
                let at = b.rest.beside(cut.middle(i));
                if at.along >= 1.0 && at.past > 0.0 {
                    put(&mut owner, i, arm);
                }
            }
        }
    }
    // corrections painted by hand: to the bone, or the nearest of those it was since divided into
    for run in &skeleton.painted {
        let family: Vec<usize> = bones
            .iter()
            .enumerate()
            .filter(|(_, b)| b.id == run.bone || skeleton.joint(b.id).is_some_and(|j| j.from == Some(run.bone)))
            .map(|(k, _)| k)
            .collect();
        for x in run.from..run.to {
            let p = [f64::from(x) + 0.5, f64::from(run.y) + 0.5];
            if let Some(i) = cut.at(p).filter(|&i| get(&owner, i).is_some())
                && let Some(k) = nearest(bones, &family, p)
            {
                put(&mut owner, i, Some(k));
            }
        }
    }
    owner
}

/// The body's colours behind the limbs that lie over it, for when they move away: each pixel of a
/// limb inside the body's own shape, and the body's pixel it takes after.
fn behind(cut: &Cut, owner: &[Option<usize>], bones: &[Bone], strokes: &HashSet<Colour>) -> Vec<(usize, usize)> {
    let body = |i: usize| get(owner, i).and_then(|o| bones.get(o)).is_some_and(|b| b.limb == Limb::Core);
    let mut tones = Tally::default();
    for i in (0..owner.len()).filter(|&i| body(i)) {
        tones.add(cut.colour(i));
    }
    let sides = body_sides(cut, owner, body);
    let mut found: Vec<(usize, f64, usize)> = Vec::new();
    let mut at: HashMap<usize, usize> = HashMap::new();
    let mut take = |line: Vec<usize>| {
        let own: Vec<(usize, usize)> = line.iter().copied().enumerate().filter(|&(_, i)| body(i)).collect();
        for (k, &i) in line.iter().enumerate() {
            let inside = get(&sides, i / cut.w).is_some_and(|(l, r)| (l..=r).contains(&((i % cut.w) as f64)));
            if get(owner, i).is_none() || body(i) || !inside {
                continue;
            }
            for &(b, q) in &own {
                // (a line, or a rare colour such as a buckle's, would spread)
                let odd = if strokes.contains(&cut.colour(q)) {
                    200.0
                } else if tones.count(cut.colour(q)) < 20 {
                    12.0
                } else {
                    0.0
                };
                let d = b.abs_diff(k) as f64 + odd;
                let slot = *at.entry(i).or_insert_with(|| {
                    found.push((i, f64::MAX, q));
                    found.len() - 1
                });
                if let Some(f) = found.get_mut(slot)
                    && d < f.1
                {
                    (f.1, f.2) = (d, q);
                }
            }
        }
    };
    for y in 0..cut.h {
        take((0..cut.w).map(|x| y * cut.w + x).collect());
    }
    for x in 0..cut.w {
        take((0..cut.h).map(|y| y * cut.w + x).collect());
    }
    found.into_iter().map(|(i, _, q)| (i, q)).collect()
}

/// The body's left and right side in each row, as columns. Where a limb hides a side it's carried
/// on straight between the rows above and below that show it. None above and below the body.
fn body_sides(cut: &Cut, owner: &[Option<usize>], body: impl Fn(usize) -> bool) -> Vec<Option<(f64, f64)>> {
    let ends: Vec<Option<(usize, usize)>> = (0..cut.h)
        .map(|y| {
            let mut own = (0..cut.w).filter(|x| body(y * cut.w + x));
            let first = own.next()?;
            Some((first, own.next_back().unwrap_or(first)))
        })
        .collect();
    // a side shows where nothing is drawn past it
    let clear = |x: Option<usize>, y: usize| x.is_none_or(|x| x >= cut.w || get(owner, y * cut.w + x).is_none());
    let shown = |left: bool| -> Vec<(usize, f64)> {
        let mut out = Vec::new();
        for (y, e) in ends.iter().enumerate() {
            let Some((l, r)) = *e else { continue };
            let (x, past) = if left { (l, l.checked_sub(1)) } else { (r, Some(r + 1)) };
            if clear(past, y) {
                out.push((y, x as f64));
            }
        }
        out
    };
    let carried = |shown: &[(usize, f64)], y: usize| -> Option<f64> {
        let above = shown.iter().rev().find(|s| s.0 <= y)?;
        let below = shown.iter().find(|s| s.0 >= y)?;
        let t = if below.0 == above.0 { 0.0 } else { (y - above.0) as f64 / (below.0 - above.0) as f64 };
        Some(above.1 + (below.1 - above.1) * t)
    };
    let (left, right) = (shown(true), shown(false));
    (0..cut.h).map(|y| carried(&left, y).zip(carried(&right, y))).collect()
}
