//! Fits a skeleton to a character's silhouette (docs/pixel-art/10-pose-tool-design.md): the neck at
//! the first pinch under the head, the hips where the legs part, the hands at the arms' ends. It's
//! a start to be nudged. An arm lying over the body can't be told from it here.

use crate::document::LayerId;
use crate::skeleton::{Joint, JointId, Limb, Point, Pose, Skeleton, get};

/// A row's solid stretches: from, to (its end not included).
type Stretch = (f64, f64);

/// The character's silhouette, by rows.
struct Shape {
    rows: Vec<Vec<Stretch>>,
    top: i64,
    left: i64,
    right: i64,
    bottom: i64,
}

/// As a half goes up, whichever its sign.
fn round(v: f64) -> i64 {
    (v + 0.5).floor() as i64
}

impl Shape {
    fn new(rgba: &[u8], width: u32, height: u32) -> Option<Shape> {
        let [left, top, right, bottom] = crate::puppet::bounds(rgba, width, height)?;
        let row = |y: u32| {
            let mut out = Vec::new();
            let mut from = None;
            for x in left..=right {
                let on = x < right && x < width && solid(rgba, width, x, y);
                match (on, from) {
                    (true, None) => from = Some(f64::from(x)),
                    (false, Some(f)) => {
                        out.push((f, f64::from(x)));
                        from = None;
                    }
                    _ => {}
                }
            }
            out
        };
        Some(Shape {
            rows: (top..bottom).map(row).collect(),
            top: i64::from(top),
            left: i64::from(left),
            right: i64::from(right),
            bottom: i64::from(bottom),
        })
    }

    fn row(&self, y: i64) -> &[Stretch] {
        usize::try_from(y - self.top).ok().and_then(|i| self.rows.get(i)).map_or(&[], Vec::as_slice)
    }

    fn on(&self, x: f64, y: i64) -> bool {
        let x = x.trunc();
        self.row(y).iter().any(|r| r.0 <= x && x < r.1)
    }

    /// The stretch of row `y` that `x` is in.
    fn round_x(&self, x: f64, y: i64) -> Option<Stretch> {
        self.row(y).iter().copied().find(|r| r.0 <= x && r.1 > x)
    }

    /// Column `x`'s solid stretches.
    fn column(&self, x: f64) -> Vec<Stretch> {
        let mut out = Vec::new();
        let mut from = None;
        for y in self.top..=self.bottom {
            match (self.on(x, y), from) {
                (true, None) => from = Some(y as f64),
                (false, Some(f)) => {
                    out.push((f, y as f64));
                    from = None;
                }
                _ => {}
            }
        }
        out
    }
}

fn solid(rgba: &[u8], width: u32, x: u32, y: u32) -> bool {
    rgba.get((y as usize * width as usize + x as usize) * 4 + 3).is_some_and(|&a| a >= 128)
}

/// The rows from `from` until `to` is reached.
fn rows(from: i64, to: f64) -> impl Iterator<Item = i64> {
    (from..).take_while(move |&y| (y as f64) < to)
}

/// An arm held straight out: where it joins the body, and its tip.
#[derive(Clone, Copy)]
struct ArmOut {
    shoulder: Point,
    tip: Point,
}

/// The arm held out to side `s` (-1 or 1), if there is one.
fn arm_out(shape: &Shape, s: f64, middle: f64, tall: f64) -> Option<ArmOut> {
    let mut tip: Option<(f64, i64)> = None;
    for y in rows(shape.top, shape.top as f64 + tall * 0.5) {
        for r in shape.row(y) {
            let end = if s < 0.0 { r.0 } else { r.1 - 1.0 };
            if tip.is_none_or(|(x, _)| (end - x) * s > 0.0) {
                tip = Some((end, y));
            }
        }
    }
    let (tip_x, tip_y) = tip?;
    if (tip_x - middle) * s < tall * 0.26 {
        return None;
    }
    // along the arm from its tip until it grows suddenly thicker: the body
    let mut at = tip_y as f64 + 0.5;
    let mut seen_at = at;
    let mut thick: Vec<f64> = Vec::new();
    let mut x = tip_x - s * round(tall * 0.05) as f64;
    while (x - middle) * s > tall * 0.02 {
        let mut near: Option<(f64, Stretch)> = None;
        for c in shape.column(x) {
            let d = if at < c.0 { c.0 - at } else { (at - c.1).max(0.0) };
            if near.is_none_or(|(m, _)| d < m) {
                near = Some((d, c));
            }
        }
        if let Some((_, c)) = near.filter(|(d, _)| *d < tall * 0.05) {
            let t = c.1 - c.0;
            if thick.len() as f64 > tall * 0.08 {
                let mut sorted = thick.clone();
                sorted.sort_by(f64::total_cmp);
                if t > get(&sorted, sorted.len() / 2) * 2.4 {
                    return Some(ArmOut { shoulder: [x + 0.5, seen_at], tip: [tip_x, tip_y as f64] });
                }
            }
            thick.push(t);
            at = (c.0 + c.1) / 2.0;
            if thick.len().is_multiple_of(3) {
                seen_at = at;
            }
        }
        x -= s;
    }
    None
}

/// A person-shaped skeleton for the character on `rgba` (straight, `width × height`), in group
/// `group` on layer `source`. None when nothing is drawn.
pub fn fit(rgba: &[u8], width: u32, height: u32, group: LayerId, source: LayerId) -> Option<Skeleton> {
    let shape = Shape::new(rgba, width, height)?;
    let (top, bottom) = (shape.top as f64, shape.bottom as f64);
    let tall = bottom - top;

    // the body's middle: that of the widest stretch, from the head to the waist
    let (mut sum, mut n) = (0.0, 0.0);
    for y in rows(shape.top + (tall * 0.1) as i64, top + tall * 0.5) {
        let mut widest: Option<Stretch> = None;
        for &r in shape.row(y) {
            if widest.is_none_or(|w| r.1 - r.0 > w.1 - w.0) {
                widest = Some(r);
            }
        }
        if let Some(r) = widest {
            sum += (r.0 + r.1) / 2.0;
            n += 1.0;
        }
    }
    let cx = if n > 0.0 { sum / n } else { (shape.left + shape.right) as f64 / 2.0 };
    let wide = |y: i64| shape.round_x(cx, y).map(|r| r.1 - r.0);
    let wide_or = |y: i64| wide(y).unwrap_or(1e9);

    // the neck: the first pinch under the head
    let mut neck = None;
    let mut head = 0.0_f64;
    for y in rows(shape.top, top + tall * 0.56) {
        let Some(v) = wide(y) else { continue };
        head = head.max(v);
        if y as f64 > top + tall * 0.08 && v < head * 0.62 {
            let mut best = y;
            for k in rows(y, y as f64 + tall * 0.07) {
                if wide_or(k) <= wide_or(best) {
                    best = k;
                }
            }
            neck = Some(best);
            break;
        }
    }
    let mut neck = neck.unwrap_or_else(|| {
        let mut best = (1e9, round(top + tall * 0.4));
        for y in rows(round(top + tall * 0.22), top + tall * 0.56) {
            if wide_or(y) < best.0 {
                best = (wide_or(y), y);
            }
        }
        best.1
    }) as f64;

    // arms held straight out show where the shoulders are, whatever the hair hides
    let mut out = arm_out(&shape, -1.0, cx, tall).zip(arm_out(&shape, 1.0, cx, tall));
    if let Some((l, r)) = out {
        // (hands lower down reaching as far: those were ears or shoulders, not arms)
        let lower = rows(round(l.tip[1].max(r.tip[1]) + tall * 0.12), top + tall * 0.75)
            .any(|y| shape.row(y).iter().any(|s| cx - s.0 > (cx - l.tip[0]) * 0.7 || s.1 - cx > (r.tip[0] - cx) * 0.7));
        if lower {
            out = None;
        } else {
            neck = round((l.shoulder[1] + r.shoulder[1]) / 2.0 - tall * 0.035) as f64;
        }
    }

    // where the legs part
    let mut crotch = 0.0;
    for y in (shape.top..=shape.bottom - 2).rev().take_while(|&y| y as f64 > top + tall * 0.5) {
        if shape.round_x(cx, y).is_some() {
            crotch = y as f64;
            break;
        }
    }
    if crotch == 0.0 || crotch > bottom - tall * 0.08 {
        crotch = top + tall * 0.76;
    }
    let (mut gap, mut missed) = (None, 0.0);
    for y in (shape.top..=round(bottom - tall * 0.1)).rev().take_while(|&y| y as f64 > top + tall * 0.45) {
        let legs: Vec<Stretch> = shape.row(y).iter().copied().filter(|r| r.1 - r.0 > tall * 0.015).collect();
        let parted = legs
            .iter()
            .zip(legs.iter().skip(1))
            .any(|(a, b)| b.0 - a.1 > 0.0 && b.0 > cx - tall * 0.08 && a.1 < cx + tall * 0.08);
        if parted {
            gap = Some(y as f64);
            missed = 0.0;
        } else if gap.is_some_and(|g| g < bottom - tall * 0.3) {
            missed += 1.0;
            if missed > tall * 0.02 {
                break;
            }
        }
    }
    if let Some(g) = gap.filter(|g| *g < bottom - tall * 0.2) {
        crotch = g;
    }

    let hips = (neck + tall * 0.12).max(crotch - tall * 0.05);
    let foot = bottom - (tall * 0.09).max(3.5);
    let at_waist = shape.round_x(cx, round((neck + hips) / 2.0)).unwrap_or((cx - tall * 0.1, cx + tall * 0.1));
    let half = ((at_waist.1 - at_waist.0) / 2.0).max(2.0);
    let across = (half * 0.75).min(tall * 0.12);
    let at_hips = shape.round_x(cx, round(hips)).filter(|_| out.is_some());
    let body_x = out.map_or(cx, |(l, r)| (l.shoulder[0] + r.shoulder[0]) / 2.0);
    let hips_x = at_hips.map_or(cx, |r| (r.0 + r.1) / 2.0);

    let mut joints: Vec<Joint> = Vec::with_capacity(18);
    let mut add = |id: JointId, parent: Option<JointId>, at: Point, limb: Limb, name: String, pair: Option<JointId>| {
        // an ankle stays planted, and the toe past it level
        let (planted, level) = (matches!(id, FOOT_LEFT | FOOT_RIGHT), matches!(id, TOE_LEFT | TOE_RIGHT));
        joints.push(Joint { id, parent, at, limb, name, pair, smooth: false, planted, level, from: None });
    };
    add(HIPS, None, [hips_x, hips], Limb::Core, "Hips".into(), None);
    add(CHEST, Some(HIPS), [body_x, neck + (hips - neck) * 0.3], Limb::Core, "Chest".into(), None);
    add(NECK, Some(CHEST), [(body_x + cx) / 2.0, neck], Limb::Core, "Neck".into(), None);
    add(HEAD, Some(NECK), [cx, top + (neck - top) * 0.35], Limb::Core, "Head".into(), None);

    for (s, side, first, other, arm, leg, held) in [
        (-1.0, "Left", LEFT, RIGHT, Limb::ArmL, Limb::LegL, out.map(|o| o.0)),
        (1.0, "Right", RIGHT, LEFT, Limb::ArmR, Limb::LegR, out.map(|o| o.1)),
    ] {
        // the arm's middle in column `x`, near row `y`
        let arm_at = |x: f64, y: f64| {
            let mut best: Option<(f64, f64)> = None;
            for c in shape.column(x).into_iter().filter(|c| c.1 - c.0 < tall * 0.14) {
                let middle = (c.0 + c.1) / 2.0;
                if best.is_none_or(|(d, _)| (middle - y).abs() < d) {
                    best = Some(((middle - y).abs(), middle));
                }
            }
            best.filter(|(d, _)| *d < tall * 0.12).map(|(_, m)| m)
        };
        let mut shoulder = [cx + s * across, neck + (hips - neck) * 0.2];
        let mut hand = match held {
            Some(a) => [a.tip[0] - s * tall * 0.07, a.tip[1] + 0.5],
            None => {
                let (from, to) = (neck + (hips - neck) * 0.1, crotch + tall * 0.08);
                let mut end = [cx, (from + to) / 2.0];
                for y in rows(from as i64, to) {
                    for r in shape.row(y) {
                        let x = if s < 0.0 { r.0 } else { r.1 - 1.0 };
                        if (x - end[0]) * s > 0.0 {
                            end = [x, y as f64];
                        }
                    }
                }
                [end[0] - s * (tall * 0.03).min(2.0) + 0.5, end[1] + 0.5]
            }
        };
        let far = (hand[0] - cx).abs() > half * 2.2;
        if far {
            if let Some(a) = held {
                shoulder = a.shoulder;
            } else {
                let x = cx + s * half * 1.15;
                if let Some(y) = arm_at(x + s * 2.0, shoulder[1]) {
                    shoulder = [x, y];
                }
            }
        }
        if held.is_some()
            && let Some(y) = arm_at(hand[0], hand[1])
        {
            hand[1] = y;
        }
        let elbow_x = (shoulder[0] + hand[0]) / 2.0;
        let between = (shoulder[1] + hand[1]) / 2.0;
        let elbow_y = if far { arm_at(elbow_x, between).unwrap_or(between) } else { between };

        let (mut sum, mut n) = (0.0, 0.0);
        for y in rows((bottom - tall * 0.12).floor() as i64, bottom) {
            for x in (shape.left..shape.right).map(|x| x as f64 + 0.5) {
                if (x - cx) * s > 0.0 && shape.on(x, y) {
                    sum += x;
                    n += 1.0;
                }
            }
        }
        let foot = [if n > 0.0 { sum / n } else { cx + s * tall * 0.08 }, foot];
        let out_to = at_hips.map_or_else(|| (half * 0.55).min((foot[0] - cx).abs()), |r| (r.1 - r.0) * 0.26);
        let hip = [hips_x + s * out_to, hips + tall * 0.02];
        let knee = [(hip[0] + foot[0]) / 2.0 + s * 0.4, (hip[1] + foot[1]) / 2.0];
        let toe = [foot[0] + s * tall * 0.035, bottom - 1.5];
        for (k, parent, at, limb, name) in [
            (0, CHEST, shoulder, Limb::Core, "shoulder"),
            (1, first, [elbow_x, elbow_y], arm, "elbow"),
            (2, first + 1, hand, arm, "hand"),
            (3, HIPS, hip, Limb::Core, "hip"),
            (4, first + 3, knee, leg, "knee"),
            (5, first + 4, foot, leg, "foot"),
            (6, first + 5, toe, leg, "toe"),
        ] {
            add(first + k, Some(parent), at, limb, format!("{side} {name}"), Some(other + k));
        }
    }
    Some(Skeleton {
        group,
        source,
        joints,
        pose: Pose::default(),
        frames: Vec::new(),
        painted: Vec::new(),
        hidden: Vec::new(),
    })
}

const HIPS: JointId = 0;
const CHEST: JointId = 1;
const NECK: JointId = 2;
const HEAD: JointId = 3;
/// Each side's seven joints, from its shoulder.
const LEFT: JointId = 4;
const RIGHT: JointId = 11;
const FOOT_LEFT: JointId = LEFT + 5;
const TOE_LEFT: JointId = LEFT + 6;
const FOOT_RIGHT: JointId = RIGHT + 5;
const TOE_RIGHT: JointId = RIGHT + 6;
