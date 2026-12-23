//! Taking the background away from a picture (docs/generation/names.md, Remove Background): found by
//! itself, then put right by touching what it got wrong.
//!
//! The background's colours are read from the picture's edge. Each pixel is given its reach: how far
//! from those colours something coming in from outside must go to get to it, so how much is taken can
//! be changed in one pass. On soft-edged art the pixels where the character blends into the
//! background are given the part of them that is the character, and its colour alone.

/// How far apart (as `away` measures) colours at the edge may be and still be one background colour.
const ONE_COLOUR: f32 = 26.0;
/// The most background colours, and how much of the edge they must make up between them.
const MOST_COLOURS: usize = 10;
const EDGE_SHARE: f32 = 0.6;
/// How far in from what's gone soft edges are worked out, and how far a clean colour is looked for.
const EDGE: usize = 2;
const LOOK: usize = 5;
/// How much of a pocket's surroundings must be outline for a pale pocket to be background.
const RINGED: f32 = 0.6;
/// Below this brightness a pixel is outline.
const DARK: f32 = 70.0;

const TAPPED_AWAY: u8 = 1;
const TAPPED_BACK: u8 = 2;
const BRUSHED_AWAY: u8 = 3;
const BRUSHED_BACK: u8 = 4;

type Colour = [u8; 4];

/// How different two colours look, 0 to 255.
fn away(a: Colour, b: Colour) -> f32 {
    let d = |i: usize| {
        let (a, b) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        (f32::from(a) - f32::from(b)).powi(2)
    };
    ((d(0) * 2.0 + d(1) * 4.0 + d(2) * 3.0) / 9.0).sqrt()
}

fn brightness(c: Colour) -> f32 {
    (f32::from(c[0]) * 3.0 + f32::from(c[1]) * 6.0 + f32::from(c[2])) / 10.0
}

fn at(c: &[f32; 3], i: usize) -> f32 {
    c.get(i).copied().unwrap_or(0.0)
}

/// White, or a pale grey: what a character may well wear too.
fn is_pale(c: Colour) -> bool {
    let (low, high) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
    low >= 200 && high - low <= 24
}

/// Each value the most (or the least) of those within `r` of it.
fn spread(from: &[u8], w: usize, h: usize, r: usize, most: bool) -> Vec<u8> {
    let pick = |a: u8, b: u8| if most { a.max(b) } else { a.min(b) };
    let mut across = from.to_vec();
    for (out, row) in across.chunks_mut(w).zip(from.chunks(w)) {
        for k in 1..=r.min(w.saturating_sub(1)) {
            out.iter_mut().zip(row.iter().skip(k)).for_each(|(o, v)| *o = pick(*o, *v));
            out.iter_mut().skip(k).zip(row).for_each(|(o, v)| *o = pick(*o, *v));
        }
    }
    let mut out = across.clone();
    for k in 1..=r.min(h.saturating_sub(1)) {
        out.iter_mut().zip(across.iter().skip(k * w)).for_each(|(o, v)| *o = pick(*o, *v));
        out.iter_mut().skip(k * w).zip(&across).for_each(|(o, v)| *o = pick(*o, *v));
    }
    out
}

/// The pixels at `i`'s sides.
fn beside(i: usize, w: usize, h: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (i % w, i / w);
    [(x > 0).then(|| i - 1), (x + 1 < w).then_some(i + 1), (y > 0).then(|| i - w), (y + 1 < h).then_some(i + w)]
        .into_iter()
        .flatten()
}

/// Which background a picture has.
struct Backdrop {
    colours: Vec<Colour>,
    /// How far a pixel may be from them and be background, to begin with.
    within: f32,
}

/// A picture having its background taken away.
pub struct Cutout {
    rgba: Vec<u8>,
    width: usize,
    height: usize,
    pixel_art: bool,
    strength: f32,
    backdrop: Option<Backdrop>,
    /// Each pixel's difference from the background's colours, and its reach.
    apart: Vec<u8>,
    reach: Vec<u8>,
    /// A panel or floor shadow drawn behind the character.
    behind: Vec<bool>,
    /// What the strength takes, and what was touched.
    base: Vec<bool>,
    touched: Vec<u8>,
    /// Each tap's or stroke's pixels, and what they were.
    history: Vec<Vec<(usize, u8)>>,
    picture: Vec<u8>,
}

impl Cutout {
    /// `rgba` (straight, `width × height`) measured, its background found. `pixel_art`: pixels go or
    /// stay whole, else edges are soft.
    pub fn new(mut rgba: Vec<u8>, width: u32, height: u32, pixel_art: bool) -> Cutout {
        let (width, height) = (width as usize, height as usize);
        let n = width * height;
        rgba.resize(n * 4, 0);
        let mut c = Cutout {
            picture: rgba.clone(),
            rgba,
            width,
            height,
            pixel_art,
            strength: 0.5,
            backdrop: None,
            apart: Vec::new(),
            reach: Vec::new(),
            behind: vec![false; n],
            base: vec![false; n],
            touched: vec![0; n],
            history: Vec::new(),
        };
        if n > 0 {
            c.backdrop = c.find_backdrop();
            c.find_behind();
            c.measure();
            if !pixel_art {
                c.find_soft_shadow();
                c.measure();
            }
            c.base = c.taken();
            c.render([0, 0, width, height]);
        }
        c
    }

    /// Whether a background was found to take away.
    pub fn found(&self) -> bool {
        self.backdrop.is_some()
    }

    /// How much is taken for background, 0 to 1 (0.5 to begin with). What was touched stays touched.
    pub fn strength(&self) -> f32 {
        self.strength
    }

    pub fn set_strength(&mut self, strength: f32) {
        let strength = strength.clamp(0.0, 1.0);
        if (strength - self.strength).abs() > f32::EPSILON {
            self.strength = strength;
            self.base = self.taken();
            self.render([0, 0, self.width, self.height]);
        }
    }

    /// The area of one colour touched at pixel `(x, y)` goes, or (`keep`) comes back. False when
    /// nothing changed.
    pub fn tap(&mut self, x: u32, y: u32, keep: bool) -> bool {
        let (x, y) = (x as usize, y as usize);
        let i = y * self.width + x;
        if x >= self.width || y >= self.height || self.is_clear(i) || self.is_gone(i) != keep {
            return false;
        }
        let Some(area) = (if keep { self.area_back(i) } else { self.area_away(i) }) else { return false };
        self.begin_stroke();
        self.touch(area, if keep { TAPPED_BACK } else { TAPPED_AWAY });
        self.render([0, 0, self.width, self.height]);
        true
    }

    /// The pixels brushed over go, or (`keep`) come back. Calls between a `begin_stroke` and the next
    /// are one change for `undo`.
    pub fn brush(&mut self, pixels: &[(u32, u32)], keep: bool) {
        let inside = |&(x, y): &(u32, u32)| {
            let (x, y) = (x as usize, y as usize);
            (x < self.width && y < self.height).then_some((x, y))
        };
        let pixels: Vec<(usize, usize)> = pixels.iter().filter_map(inside).collect();
        let Some(&(x, y)) = pixels.first() else { return };
        let mut area = [x, y, x + 1, y + 1];
        for &(x, y) in &pixels {
            area = [area[0].min(x), area[1].min(y), area[2].max(x + 1), area[3].max(y + 1)];
        }
        if self.history.is_empty() {
            self.begin_stroke();
        }
        let w = self.width;
        let pixels = pixels.into_iter().map(|(x, y)| y * w + x).collect();
        self.touch(pixels, if keep { BRUSHED_BACK } else { BRUSHED_AWAY });
        self.render(self.widened(area));
    }

    pub fn begin_stroke(&mut self) {
        if self.history.last().is_none_or(|h| !h.is_empty()) {
            self.history.push(Vec::new());
        }
    }

    /// Takes the last tap or stroke back. False when there's none.
    pub fn undo(&mut self) -> bool {
        while let Some(step) = self.history.pop() {
            if step.is_empty() {
                continue;
            }
            for (i, was) in step.into_iter().rev() {
                if let Some(t) = self.touched.get_mut(i) {
                    *t = was;
                }
            }
            self.render([0, 0, self.width, self.height]);
            return true;
        }
        false
    }

    /// Takes back the stroke under way (more fingers came down, say), and nothing before it.
    pub fn cancel_stroke(&mut self) {
        if self.history.last().is_some_and(|h| !h.is_empty()) {
            self.undo();
        } else {
            self.history.pop();
        }
    }

    pub fn can_undo(&self) -> bool {
        self.history.iter().any(|h| !h.is_empty())
    }

    /// The picture without its background (straight RGBA, `width × height`).
    pub fn picture(&self) -> Vec<u8> {
        self.picture.clone()
    }

    fn at(&self, i: usize) -> Colour {
        self.rgba.get(i * 4..i * 4 + 4).and_then(|p| p.try_into().ok()).unwrap_or([0; 4])
    }

    /// Clear in the picture to begin with.
    fn is_clear(&self, i: usize) -> bool {
        self.at(i)[3] < 128
    }

    fn is_gone(&self, i: usize) -> bool {
        match self.touched.get(i).copied().unwrap_or(0) {
            TAPPED_AWAY | BRUSHED_AWAY => true,
            TAPPED_BACK | BRUSHED_BACK => false,
            _ => self.base.get(i).copied().unwrap_or(false),
        }
    }

    fn touch(&mut self, pixels: Vec<usize>, how: u8) {
        for i in pixels {
            if let Some(t) = self.touched.get_mut(i).filter(|t| **t != how) {
                if let Some(step) = self.history.last_mut() {
                    step.push((i, *t));
                }
                *t = how;
            }
        }
    }

    /// The thinnest an area may be before a flood stops there: an outline's width.
    fn line(&self) -> usize {
        if self.pixel_art { 1 } else { (self.width.max(self.height) / 360).clamp(1, 12) }
    }

    /// The colours round the picture's edge, when a few make up most of it. A colour on one side only
    /// is the character's, cut off there.
    fn find_backdrop(&self) -> Option<Backdrop> {
        let (w, h) = (self.width, self.height);
        let sides: [Vec<usize>; 4] = [
            (0..w).collect(),
            ((h - 1) * w..h * w).collect(),
            (0..h).map(|y| y * w).collect(),
            (0..h).map(|y| y * w + w - 1).collect(),
        ];
        let mut groups: Vec<(Colour, [f64; 3], [usize; 4])> = Vec::new();
        let mut solid = 0;
        for (side, pixels) in sides.iter().enumerate() {
            for &i in pixels.iter().filter(|&&i| !self.is_clear(i)) {
                let c = self.at(i);
                solid += 1;
                let found = groups.iter().position(|g| away(g.0, c) <= ONE_COLOUR);
                if found.is_none() {
                    if groups.len() >= 256 {
                        continue;
                    }
                    groups.push((c, [0.0; 3], [0; 4]));
                }
                let at = found.unwrap_or(groups.len() - 1);
                let Some(group) = groups.get_mut(at) else { continue };
                group.1.iter_mut().zip(c).for_each(|(s, v)| *s += f64::from(v));
                if let Some(n) = group.2.get_mut(side) {
                    *n += 1;
                }
            }
        }
        // (mostly clear round the edge already: there is only what may be drawn behind)
        if solid * 2 < 2 * (w + h) {
            return None;
        }
        let count = |g: &(Colour, [f64; 3], [usize; 4])| g.2.iter().sum::<usize>();
        groups.retain(|g| {
            let sides = g.2.iter().zip([w, w, h, h]).filter(|&(&n, long)| n * 50 >= long).count();
            count(g) * 50 >= solid && sides >= 2
        });
        groups.sort_by_key(|g| std::cmp::Reverse(count(g)));
        groups.truncate(MOST_COLOURS);
        if (groups.iter().map(count).sum::<usize>() as f32) < EDGE_SHARE * solid as f32 {
            return None;
        }
        // a scene has many colours that come and go; a plain background has a few, or changes evenly
        let main: usize = groups.iter().take(3).map(count).sum();
        if main * 100 < solid * 85 && !sides.iter().all(|s| self.changes_evenly(s)) {
            return None;
        }
        let mean = |g: &(Colour, [f64; 3], [usize; 4])| {
            let n = count(g) as f64;
            let [r, g, b] = g.1.map(|s| (s / n).round() as u8);
            [r, g, b, 255]
        };
        let colours: Vec<Colour> = groups.iter().map(mean).collect();
        // how much the background varies from its colours says how far off one of its pixels may be
        let mut off: Vec<f32> = sides
            .iter()
            .flatten()
            .filter(|&&i| !self.is_clear(i))
            .map(|&i| colours.iter().map(|&b| away(self.at(i), b)).fold(f32::MAX, f32::min))
            .filter(|&d| d <= ONE_COLOUR)
            .collect();
        off.sort_by(f32::total_cmp);
        let varies = off.get(off.len() * 95 / 100).copied().unwrap_or(0.0);
        Some(Backdrop { colours, within: (varies * 1.4 + 8.0).clamp(12.0, 40.0) })
    }

    /// Whether the picture's colour changes evenly along `side`, as a gradient's does (what the
    /// character covers of it aside).
    fn changes_evenly(&self, side: &[usize]) -> bool {
        let parts: Vec<[f32; 3]> = side
            .chunks((side.len() / 24).max(1))
            .map(|part| {
                let mut sum = [0.0f32; 3];
                for &i in part {
                    sum.iter_mut().zip(self.at(i)).for_each(|(s, v)| *s += f32::from(v));
                }
                sum.map(|s| s / part.len() as f32)
            })
            .collect();
        let mut bends: Vec<f32> = parts
            .windows(3)
            .filter_map(|w| if let [a, b, c] = w { Some((a, b, c)) } else { None })
            .map(|(a, b, c)| (0..3).map(|i| at(a, i) + at(c, i) - 2.0 * at(b, i)).fold(0.0, |m: f32, v| m.max(v.abs())))
            .collect();
        bends.sort_by(f32::total_cmp);
        bends.get(bends.len() * 7 / 10).is_none_or(|&b| b <= 12.0)
    }

    /// The box round what is kept: left, top, right, bottom (the last two past it).
    fn figure(&self, gone: &[bool]) -> Option<[usize; 4]> {
        let mut b: Option<[usize; 4]> = None;
        for i in (0..gone.len()).filter(|&i| !gone.get(i).is_some_and(|g| *g) && !self.is_clear(i)) {
            let (x, y) = (i % self.width, i / self.width);
            let was = b.unwrap_or([x, y, x + 1, y + 1]);
            b = Some([was[0].min(x), was[1], was[2].max(x + 1), y + 1]);
        }
        b
    }

    /// The soft shadow on the floor under a character, in soft-edged art: the background's own
    /// colour darkened, fading into it, low and wide at the character's feet.
    fn find_soft_shadow(&mut self) {
        let Some(backdrop) = &self.backdrop else { return };
        let (w, h) = (self.width, self.height);
        let gone = self.taken();
        let Some([_, top, _, bottom]) = self.figure(&gone) else { return };
        let floor = bottom.saturating_sub((bottom - top) / 5);
        let shade = |c: Colour| {
            backdrop.colours.iter().filter(|b| brightness(**b) > 90.0).any(|&b| {
                let part = (brightness(c) / brightness(b)).min(1.0);
                let [r, g, bl, _] = b.map(|v| (f32::from(v) * part).round() as u8);
                part >= 0.45 && away(c, [r, g, bl, 255]) <= 9.0
            })
        };
        let mut wanted = vec![0u8; w * h];
        for i in floor * w..w * h {
            if let Some(v) = wanted.get_mut(i) {
                *v = u8::from(!self.is_clear(i) && shade(self.at(i)));
            }
        }
        let is = |v: &[u8], i: usize| v.get(i).is_some_and(|&v| v > 0);
        let thick = spread(&wanted, w, h, 1, false);
        let mut found = vec![0u8; w * h];
        let mut queue: Vec<usize> =
            (floor * w..w * h).filter(|&i| gone.get(i) == Some(&true) && is(&thick, i)).collect();
        while let Some(i) = queue.pop() {
            if is(&found, i) {
                continue;
            }
            if let Some(f) = found.get_mut(i) {
                *f = 1;
            }
            let c = self.at(i);
            queue.extend(beside(i, w, h).filter(|&j| is(&thick, j) && !is(&found, j) && away(self.at(j), c) <= 9.0));
        }
        let new: Vec<usize> = (0..w * h).filter(|&i| is(&found, i) && gone.get(i) == Some(&false)).collect();
        let (left, right) = (new.iter().map(|i| i % w).min(), new.iter().map(|i| i % w).max());
        let (Some(left), Some(right), Some(first), Some(last)) = (left, right, new.first(), new.last()) else { return };
        if (right - left) < 2 * (last / w - first / w) || new.len() < 24 {
            return;
        }
        let full = spread(&found, w, h, 1, true);
        for (i, b) in self.behind.iter_mut().enumerate() {
            *b |= is(&full, i) && is(&wanted, i);
        }
    }

    /// A flat panel and a floor shadow drawn behind a character that is cut out already, or on a
    /// plain background, in pixel art.
    fn find_behind(&mut self) {
        if !self.pixel_art || crate::pixel::colours_of(&self.rgba, crate::pixel::MOST_COLOURS).is_none() {
            return;
        }
        let mut cut = self.rgba.clone();
        let backdrop = self.backdrop.as_ref().and_then(|b| b.colours.first().copied());
        if let Some(b) = &self.backdrop {
            let near = |c: Colour| b.colours.iter().any(|&b| away(c, b) <= 12.0);
            // (from the outside only: what it encloses is looked at later)
            let mut queue: Vec<usize> = Vec::new();
            let (w, h) = (self.width, self.height);
            let edge = (0..w * h).filter(|i| i % w == 0 || i % w == w - 1 || i / w == 0 || i / w == h - 1);
            queue.extend(edge.filter(|&i| near(self.at(i))));
            while let Some(i) = queue.pop() {
                let Some(px) = cut.get_mut(i * 4..i * 4 + 4).filter(|p| p.last().is_some_and(|&a| a > 0)) else {
                    continue;
                };
                px.fill(0);
                queue.extend(beside(i, w, h).filter(|&j| near(self.at(j))));
            }
        }
        let was: Vec<bool> = cut.as_chunks::<4>().0.iter().map(|p| p[3] >= 128).collect();
        let white = backdrop.map_or([255; 3], |[r, g, b, _]| [r, g, b]);
        if crate::pixel::clear_behind(&mut cut, white, self.width as u32, self.height as u32) == 0 {
            return;
        }
        for ((b, was), px) in self.behind.iter_mut().zip(was).zip(cut.as_chunks::<4>().0) {
            *b = was && px[3] < 128;
        }
        if self.backdrop.is_none() {
            let mut counts = std::collections::HashMap::<Colour, usize>::new();
            for i in (0..self.behind.len()).filter(|&i| self.behind.get(i).is_some_and(|b| *b)) {
                *counts.entry(self.at(i)).or_default() += 1;
            }
            let colour = counts.into_iter().max_by_key(|&(c, n)| (n, c)).map(|e| e.0);
            self.backdrop = colour.map(|c| Backdrop { colours: vec![c], within: 12.0 });
        }
    }

    /// Every pixel's difference from the background, and its reach.
    fn measure(&mut self) {
        let Some(backdrop) = &self.backdrop else { return };
        let (w, h) = (self.width, self.height);
        let mut last = ([0u8; 4], 0u8);
        self.apart = (0..w * h)
            .map(|i| {
                let c = self.at(i);
                if c[3] < 128 || self.behind.get(i).is_some_and(|b| *b) {
                    return 0;
                }
                if c != last.0 {
                    let d = backdrop.colours.iter().map(|&b| away(c, b)).fold(f32::MAX, f32::min);
                    last = (c, d.round().min(255.0) as u8);
                }
                last.1
            })
            .collect();
        // through soft-edged art's outline a gap of a pixel or two isn't a way in
        self.reach = if self.pixel_art {
            self.reached(&self.apart)
        } else {
            let wide = self.reached(&spread(&self.apart, w, h, 1, true));
            let near = spread(&wide, w, h, 1, false);
            near.iter().zip(&self.apart).map(|(&r, &d)| r.max(d)).collect()
        };
    }

    /// The least difference by which each pixel is reached from outside, over pixels `apart`.
    fn reached(&self, apart: &[u8]) -> Vec<u8> {
        let (w, h) = (self.width, self.height);
        let mut reach = vec![255u8; w * h];
        let mut seen = vec![false; w * h];
        let mut levels: Vec<Vec<usize>> = vec![Vec::new(); 256];
        for i in 0..w * h {
            let (x, y) = (i % w, i / w);
            let edge = x == 0 || y == 0 || x + 1 == w || y + 1 == h;
            if edge || self.is_clear(i) || self.behind.get(i).is_some_and(|b| *b) {
                let d = apart.get(i).copied().unwrap_or(255);
                if let (Some(s), Some(level)) = (seen.get_mut(i), levels.get_mut(usize::from(d))) {
                    *s = true;
                    level.push(i);
                }
            }
        }
        for at in 0..256 {
            while let Some(i) = levels.get_mut(at).and_then(Vec::pop) {
                if let Some(r) = reach.get_mut(i) {
                    *r = at as u8;
                }
                for j in beside(i, w, h) {
                    if let Some(s) = seen.get_mut(j).filter(|s| !**s) {
                        *s = true;
                        let level = usize::from(apart.get(j).copied().unwrap_or(255)).max(at);
                        if let Some(l) = levels.get_mut(level) {
                            l.push(j);
                        }
                    }
                }
            }
        }
        reach
    }

    /// How far from the background's colours a pixel may be at this strength.
    fn within(&self) -> f32 {
        let start = self.backdrop.as_ref().map_or(0.0, |b| b.within);
        if self.strength <= 0.5 { start * self.strength * 2.0 } else { start + (self.strength - 0.5) * 2.0 * 80.0 }
    }

    /// What this strength takes for background.
    fn taken(&self) -> Vec<bool> {
        let (w, h) = (self.width, self.height);
        let Some(backdrop) = self.backdrop.as_ref().filter(|_| self.strength > 0.0) else { return vec![false; w * h] };
        let within = self.within();
        let cut = within as u8;
        let mut gone: Vec<bool> = self.reach.iter().map(|&r| r <= cut).collect();
        let kept = gone.iter().filter(|g| !**g).count();
        // what else is its colour: slivers the way in was too narrow for, and pockets
        let pale = backdrop.colours.first().is_some_and(|&c| is_pale(c));
        let mut left: Vec<bool> = gone.iter().zip(&self.apart).map(|(g, &d)| !g && d <= cut).collect();
        let least = if self.pixel_art { 12 } else { (w.max(h) / 90).pow(2).max(12) };
        // (white smaller than this is more likely an eye or a tooth than a gap)
        let least_pale = if self.pixel_art { 12 } else { least.max(kept / 500) };
        // a gap between the legs goes down to the floor, and may be large
        let feet = self.figure(&gone).map_or(0, |[_, top, _, bottom]| bottom.saturating_sub((bottom - top) / 8));
        for start in 0..w * h {
            if !left.get_mut(start).is_some_and(std::mem::take) {
                continue;
            }
            let (mut area, mut next, mut open) = (vec![start], 0, false);
            while let Some(&i) = area.get(next) {
                next += 1;
                for j in beside(i, w, h) {
                    open |= gone.get(j).copied().unwrap_or(false);
                    if left.get_mut(j).is_some_and(std::mem::take) {
                        area.push(j);
                    }
                }
            }
            let n = area.len();
            let off = area.iter().map(|&i| f32::from(self.apart.get(i).copied().unwrap_or(0))).sum::<f32>() / n as f32;
            let goes = if open {
                n * 100 <= kept
            } else if pale {
                let to_floor = off <= 2.0 && area.iter().any(|&i| i / w >= feet);
                n >= least_pale && (to_floor || n * 100 <= kept * 6) && off <= within / 2.0 && self.ringed(&area, &gone)
            } else {
                n >= least && off <= within / 1.5
            };
            if goes {
                for i in area {
                    if let Some(g) = gone.get_mut(i) {
                        *g = true;
                    }
                }
            }
        }
        gone
    }

    /// Whether `area` is ringed by outline rather than by the character's shading, with something
    /// else beyond it: with more of the same there, it's part of what the character wears.
    fn ringed(&self, area: &[usize], gone: &[bool]) -> bool {
        let (w, h) = (self.width, self.height);
        let inside: std::collections::HashSet<usize> = area.iter().copied().collect();
        let room = if self.pixel_art { 1 } else { self.line() + 1 };
        let beyond = if self.pixel_art { 3 } else { self.line() * 3 + 3 };
        let (mut ring, mut dark, mut same) = (0usize, 0usize, 0usize);
        for &i in area.iter().filter(|&&i| beside(i, w, h).any(|j| !inside.contains(&j))) {
            ring += 1;
            let (x, y) = (i % w, i / w);
            let near = (y.saturating_sub(room)..(y + room + 1).min(h))
                .flat_map(|y| (x.saturating_sub(room)..(x + room + 1).min(w)).map(move |x| y * w + x));
            dark += usize::from(near.into_iter().any(|j| self.is_clear(j) || brightness(self.at(j)) < DARK));
            // straight across the line, each way
            let ways = [(1isize, 0isize), (-1, 0), (0, 1), (0, -1)];
            same += usize::from(ways.into_iter().any(|(dx, dy)| {
                let mut crossed = false;
                (1..=beyond as isize).any(|k| {
                    let (u, v) = (x.wrapping_add_signed(dx * k), y.wrapping_add_signed(dy * k));
                    let j = v.wrapping_mul(w).wrapping_add(u);
                    if u >= w || v >= h || inside.contains(&j) {
                        return false;
                    }
                    let worn = crossed
                        && !gone.get(j).is_some_and(|g| *g)
                        && !self.is_clear(j)
                        && self.apart.get(j).is_some_and(|&d| d <= 36);
                    crossed |= brightness(self.at(j)) < 160.0;
                    worn
                })
            }));
        }
        dark as f32 >= RINGED * ring as f32 && same * 6 <= ring
    }

    /// The pixels joined to `from` for which `wanted` holds, by way of places wider than `r` each side.
    fn flood(&self, from: usize, wanted: &[u8], r: usize) -> Option<Vec<usize>> {
        let (w, h) = (self.width, self.height);
        let thick = spread(wanted, w, h, r, false);
        let is = |v: &[u8], i: usize| v.get(i).is_some_and(|&v| v > 0);
        let (x, y) = (from % w, from / w);
        // (touched near the area's edge: from the nearest place that's wide enough)
        let start = (y.saturating_sub(r)..(y + r + 1).min(h))
            .flat_map(|y| (x.saturating_sub(r)..(x + r + 1).min(w)).map(move |x| (x, y)))
            .filter(|&(x, y)| is(&thick, y * w + x))
            .min_by_key(|&(a, b)| a.abs_diff(x).pow(2) + b.abs_diff(y).pow(2))
            .map(|(x, y)| y * w + x)?;
        let mut core = vec![0u8; w * h];
        let mut queue = vec![start];
        while let Some(i) = queue.pop() {
            if !is(&thick, i) || is(&core, i) {
                continue;
            }
            if let Some(c) = core.get_mut(i) {
                *c = 1;
            }
            queue.extend(beside(i, w, h));
        }
        // back out to where it was narrowed from
        let full = spread(&core, w, h, r, true);
        Some((0..w * h).filter(|&i| is(&full, i) && is(wanted, i)).collect())
    }

    /// The pixels still there (or, `gone`, those taken) near `i`'s colour.
    fn like(&self, i: usize, gone: bool, within: f32) -> Vec<u8> {
        let c = self.at(i);
        let fits = |j: usize| !self.is_clear(j) && self.is_gone(j) == gone && away(self.at(j), c) <= within;
        (0..self.width * self.height).map(|j| u8::from(fits(j))).collect()
    }

    /// The area tapped at `i` to take away: not on along the outlines that meet it.
    fn area_away(&self, i: usize) -> Option<Vec<usize>> {
        let wanted = self.like(i, false, if self.pixel_art { 10.0 } else { 24.0 });
        let area = self.flood(i, &wanted, self.line()).or_else(|| self.flood(i, &wanted, 0))?;
        if self.pixel_art {
            return Some(area);
        }
        // its soft edge goes with it, else a line of it would be left
        let (w, h) = (self.width, self.height);
        let mut mask = vec![0u8; w * h];
        for &i in &area {
            if let Some(m) = mask.get_mut(i) {
                *m = 1;
            }
        }
        let c = self.at(i);
        let on = |v: &[u8], j: usize| v.get(j).is_some_and(|&v| v > 0);
        let (beside, round) = (spread(&mask, w, h, 1, true), spread(&mask, w, h, 3, true));
        let gone: Vec<u8> = (0..w * h).map(|j| u8::from(self.is_gone(j))).collect();
        let out = spread(&gone, w, h, 3, true);
        // and the thin line where it was blended into what's gone already
        let blend = |d: Colour| {
            away(d, c) > 24.0
                && self.backdrop.iter().flat_map(|b| &b.colours).any(|&b| {
                    (0..=10u8).any(|k| {
                        let mix = |i: usize| {
                            let get = |c: Colour| f32::from(c.get(i).copied().unwrap_or(0));
                            (get(c) + (get(b) - get(c)) * f32::from(k) / 10.0).round() as u8
                        };
                        away(d, [mix(0), mix(1), mix(2), 255]) <= 14.0
                    })
                })
        };
        // a black shadow runs into the outline of what stands on it: that much is left beside it
        let lined = if brightness(c) < DARK {
            let stands = |j: usize| {
                let d = self.at(j);
                !self.is_clear(j) && !on(&gone, j) && !on(&mask, j) && brightness(d) >= DARK
            };
            let stands: Vec<u8> = (0..w * h).map(|j| u8::from(stands(j))).collect();
            // (what the shadow fades through is thin)
            let thin = if self.pixel_art { 1 } else { 2 };
            spread(&spread(&stands, w, h, thin, false), w, h, thin + self.line() + 1, true)
        } else {
            Vec::new()
        };
        let goes = |&j: &usize| {
            let d = self.at(j);
            if on(&lined, j) {
                return false;
            }
            on(&mask, j)
                || (!self.is_clear(j)
                    && !on(&gone, j)
                    && ((on(&beside, j) && away(d, c) <= 60.0) || (on(&round, j) && on(&out, j) && blend(d))))
        };
        Some((0..w * h).filter(goes).collect())
    }

    /// The area tapped at `i` to bring back: as much as doesn't run out into the background.
    fn area_back(&self, i: usize) -> Option<Vec<usize>> {
        let (w, h) = (self.width, self.height);
        let wanted = self.like(i, true, if self.pixel_art { 10.0 } else { 24.0 });
        let runs_out = |area: &[usize]| {
            area.iter().any(|&i| i % w == 0 || i % w == w - 1 || i / w == 0 || i / w == h - 1)
                || area.iter().any(|&i| beside(i, w, h).any(|j| self.is_clear(j)))
        };
        let mut r = 0;
        while r <= w.max(h) / 12 {
            match self.flood(i, &wanted, r) {
                Some(area) if !runs_out(&area) => return Some(self.with_soft_edge(area)),
                Some(_) => r = (r * 3 / 2).max(r + 1),
                None => return None,
            }
        }
        None
    }

    /// `area` with the soft edge that went with it when it was tapped away.
    fn with_soft_edge(&self, mut area: Vec<usize>) -> Vec<usize> {
        let (w, h) = (self.width, self.height);
        let mut mask = vec![0u8; w * h];
        for &i in &area {
            if let Some(m) = mask.get_mut(i) {
                *m = 1;
            }
        }
        let near = spread(&mask, w, h, 3, true);
        let on = |v: &[u8], j: usize| v.get(j).is_some_and(|&v| v > 0);
        area.extend((0..w * h).filter(|&j| on(&near, j) && !on(&mask, j) && self.touched.get(j) == Some(&TAPPED_AWAY)));
        area
    }

    /// `area` with room for the soft edges it changes.
    fn widened(&self, [x0, y0, x1, y1]: [usize; 4]) -> [usize; 4] {
        let room = EDGE + LOOK;
        [x0.saturating_sub(room), y0.saturating_sub(room), (x1 + room).min(self.width), (y1 + room).min(self.height)]
    }

    /// The picture made again within `area` (left, top, right, bottom).
    fn render(&mut self, area: [usize; 4]) {
        let [x0, y0, x1, y1] = self.widened(area);
        let (w, h) = (x1 - x0, y1 - y0);
        if w == 0 || h == 0 {
            return;
        }
        let place = |k: usize| (y0 + k / w) * self.width + x0 + k % w;
        let gone: Vec<u8> = (0..w * h).map(|k| u8::from(self.is_gone(place(k)))).collect();
        let near = if self.pixel_art { Vec::new() } else { spread(&gone, w, h, EDGE, true) };
        let [ax0, ay0, ax1, ay1] = area;
        let mut out = Vec::new();
        for k in 0..w * h {
            let (x, y) = (x0 + k % w, y0 + k / w);
            if x < ax0 || x >= ax1 || y < ay0 || y >= ay1 {
                continue;
            }
            let i = place(k);
            let c = self.at(i);
            let on = |v: &[u8]| v.get(k).is_some_and(|&v| v > 0);
            let brushed = matches!(self.touched.get(i), Some(&(BRUSHED_AWAY | BRUSHED_BACK)));
            out.push((
                i,
                if on(&gone) {
                    [0; 4]
                } else if !on(&near) || brushed || c[3] == 0 {
                    c
                } else {
                    self.edge_pixel(c, k, w, h, &gone, &near, &place)
                },
            ));
        }
        for (i, c) in out {
            if let Some(p) = self.picture.get_mut(i * 4..i * 4 + 4) {
                p.copy_from_slice(&c);
            }
        }
    }

    /// Pixel `k` (of the area being made, `w × h`), at the character's edge: how much of it is the
    /// character, going by the clean colours on either side, and the colour of that part alone.
    #[allow(clippy::too_many_arguments)]
    fn edge_pixel(
        &self,
        c: Colour,
        k: usize,
        w: usize,
        h: usize,
        gone: &[u8],
        near: &[u8],
        place: &dyn Fn(usize) -> usize,
    ) -> Colour {
        let (x, y) = (k % w, k / w);
        let on = |v: &[u8], j: usize| v.get(j).is_some_and(|&v| v > 0);
        let (mut back, mut n) = ([0.0f32; 3], 0.0f32);
        let mut inner: Option<(usize, Colour)> = None;
        let mut round: Vec<Colour> = Vec::new();
        for v in y.saturating_sub(LOOK)..(y + LOOK + 1).min(h) {
            for u in x.saturating_sub(LOOK)..(x + LOOK + 1).min(w) {
                let j = v * w + u;
                let far = u.abs_diff(x).pow(2) + v.abs_diff(y).pow(2);
                let d = self.at(place(j));
                if d[3] < 128 {
                    continue;
                }
                if on(gone, j) {
                    if far <= 18 {
                        back.iter_mut().zip(d).for_each(|(s, v)| *s += f32::from(v));
                        n += 1.0;
                    }
                } else if on(near, j) {
                    if far <= 8 {
                        round.push(d);
                    }
                } else if inner.is_none_or(|i| far < i.0) {
                    inner = Some((far, d));
                }
            }
        }
        if n < 1.0 {
            return c;
        }
        let [r, g, b] = back.map(|s| (s / n).round() as u8);
        let back = [r, g, b, 255];
        // the character's own colour: just inside, or the strongest here (a thin line, an outline)
        let strongest = round.into_iter().max_by(|a, b| away(*a, back).total_cmp(&away(*b, back)));
        let own = match (inner, strongest) {
            (Some((_, i)), Some(s)) if away(s, back) <= away(i, back) => i,
            (_, Some(s)) => s,
            (Some((_, i)), None) => i,
            (None, None) => return c,
        };
        let apart = away(own, back);
        if apart < 24.0 {
            return c;
        }
        let line = |i: usize| {
            let get = |c: Colour| f32::from(c.get(i).copied().unwrap_or(0));
            (get(c) - get(back), get(own) - get(back))
        };
        let (mut along, mut whole) = (0.0, 0.0);
        for i in 0..3 {
            let (d, o) = line(i);
            along += d * o;
            whole += o * o;
        }
        let part = (along / whole).clamp(0.0, 1.0);
        // a colour well off the line between the two is the character's own, not a blend
        let off: f32 = (0..3).map(line).map(|(d, o)| (d - part * o).powi(2)).sum::<f32>().sqrt();
        if part > 0.96 || off > 40.0 {
            return c;
        }
        if part < 0.04 {
            return [0; 4];
        }
        let clean = |i: usize| {
            let get = |c: Colour| f32::from(c.get(i).copied().unwrap_or(0));
            ((get(c) - (1.0 - part) * get(back)) / part).round().clamp(0.0, 255.0) as u8
        };
        [clean(0), clean(1), clean(2), (f32::from(c[3]) * part).round() as u8]
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::expect_used)]
    use super::*;

    const W: usize = 200;
    const INK: [f32; 3] = [15.0, 15.0, 20.0];

    /// How much of pixel `(x, y)` a disc covers.
    fn disc(x: usize, y: usize, cx: f32, cy: f32, r: f32) -> f32 {
        (r + 0.5 - ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt()).clamp(0.0, 1.0)
    }

    fn picture(at: impl Fn(usize, usize) -> [f32; 3]) -> Vec<u8> {
        (0..W * W)
            .flat_map(|i| {
                let [r, g, b] = at(i % W, i / W).map(|v| v.round().clamp(0.0, 255.0) as u8);
                [r, g, b, 255]
            })
            .collect()
    }

    fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
        [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
    }

    /// An outlined ring (a hole through it: a small one, as a large white one may be clothes) of `colour` over `back`.
    fn ring(colour: [f32; 3], back: impl Fn(usize, usize) -> [f32; 3]) -> Vec<u8> {
        picture(|x, y| {
            let b = back(x, y);
            let c = mix(b, INK, disc(x, y, 100.0, 100.0, 70.0));
            let c = mix(c, colour, disc(x, y, 100.0, 100.0, 66.0));
            let c = mix(c, INK, disc(x, y, 100.0, 100.0, 16.0));
            mix(c, b, disc(x, y, 100.0, 100.0, 12.0))
        })
    }

    fn alpha(c: &Cutout, x: usize, y: usize) -> u8 {
        c.picture()[(y * W + x) * 4 + 3]
    }

    /// The outside and the hole gone, the ring whole.
    fn assert_cut(c: &Cutout, what: &str) {
        assert!(c.found(), "{what}: found");
        let off = (0..W * W)
            .filter(|i| {
                let far = ((i % W) as f32 - 100.0).hypot((i / W) as f32 - 100.0);
                let a = c.picture()[i * 4 + 3];
                (!(10.0..=72.0).contains(&far) && a > 0) || ((18.0..=68.0).contains(&far) && a < 255)
            })
            .count();
        assert_eq!(off, 0, "{what}: pixels wrong");
    }

    #[test]
    fn plain_changing_and_grainy_backgrounds_go_with_what_shows_through() {
        let red = [200.0, 70.0, 60.0];
        assert_cut(&Cutout::new(ring(red, |_, _| [255.0; 3]), 200, 200, false), "white");
        assert_cut(&Cutout::new(ring(red, |_, _| [60.0, 130.0, 220.0]), 200, 200, false), "blue");
        let sky = |_, y: usize| mix([250.0, 225.0, 190.0], [120.0, 160.0, 210.0], y as f32 / 200.0);
        assert_cut(&Cutout::new(ring(red, sky), 200, 200, false), "a gradient");
        let grain = |x: usize, y: usize| [200.0 + ((x * 7 + y * 13) % 11) as f32; 3];
        assert_cut(&Cutout::new(ring(red, grain), 200, 200, false), "grain");
    }

    #[test]
    fn a_soft_edge_keeps_none_of_the_background() {
        let c = Cutout::new(ring([200.0, 70.0, 60.0], |_, _| [255.0; 3]), 200, 200, false);
        let mut soft = 0;
        for p in c.picture().as_chunks::<4>().0.iter().filter(|p| p[3] > 0 && p[3] < 255) {
            soft += 1;
            assert!(brightness(*p) < 60.0 || p[3] < 40, "the outline's own colour, no white in it: {p:?}");
        }
        assert!(soft > 100, "the edge is soft: {soft}");
    }

    #[test]
    fn white_clothes_on_white_stay() {
        // white, with a line across it that makes a closed panel of it
        let c = Cutout::new(
            picture(|x, y| {
                let c = mix([255.0; 3], INK, disc(x, y, 100.0, 100.0, 70.0));
                let c = mix(c, [255.0; 3], disc(x, y, 100.0, 100.0, 66.0));
                if x.abs_diff(120) < 2 && disc(x, y, 100.0, 100.0, 66.0) > 0.0 { INK } else { c }
            }),
            200,
            200,
            false,
        );
        assert_eq!((alpha(&c, 5, 5), alpha(&c, 90, 100), alpha(&c, 145, 100)), (0, 255, 255));
    }

    #[test]
    fn a_soft_floor_shadow_goes() {
        let c = Cutout::new(
            picture(|x, y| {
                let s = (-(((x as f32 - 100.0) / 45.0).powi(2) + ((y as f32 - 172.0) / 6.0).powi(2))).exp();
                let b = [255.0 * (1.0 - 0.4 * s); 3];
                let on = (70..130).contains(&x) && (30..172).contains(&y);
                let line = on && !((73..127).contains(&x) && (33..169).contains(&y));
                if line {
                    INK
                } else if on {
                    [90.0, 140.0, 60.0]
                } else {
                    b
                }
            }),
            200,
            200,
            false,
        );
        assert_eq!((alpha(&c, 60, 174), alpha(&c, 100, 176), alpha(&c, 100, 100)), (0, 0, 255));
    }

    #[test]
    fn a_busy_scene_is_left_alone() {
        let c = Cutout::new(
            picture(|x, y| {
                let v = |k: usize| ((x / 9 * 37 + y / 9 * 91 + k * 53) * 29 % 256) as f32;
                [v(0), v(1), v(2)]
            }),
            200,
            200,
            false,
        );
        assert!(!c.found());
        assert!(c.picture().as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    }

    #[test]
    fn a_tap_takes_an_area_a_tap_back_restores_it_and_undo_steps_back() {
        let mut c = Cutout::new(ring([200.0, 70.0, 60.0], |_, _| [255.0; 3]), 200, 200, false);
        let first = c.picture();
        assert!(!c.can_undo() && !c.tap(5, 5, false), "it's gone already");
        assert!(!c.tap(5, 5, true), "the background doesn't come back as an area");
        assert!(c.tap(100, 50, false));
        assert_eq!(alpha(&c, 100, 150), 0, "all of the ring's colour");
        assert!(alpha(&c, 100, 32) > 200, "not its outline");
        assert!(c.tap(100, 150, true));
        assert_eq!(c.picture(), first, "back as it was");
        assert!(c.undo() && c.undo() && !c.undo());
        assert_eq!(c.picture(), first);
    }

    #[test]
    fn the_brush_goes_over_everything_and_the_strength_leaves_it() {
        let mut c = Cutout::new(ring([200.0, 70.0, 60.0], |_, _| [255.0; 3]), 200, 200, false);
        c.begin_stroke();
        c.brush(&[(100, 50), (101, 50), (500, 3)], false);
        c.brush(&[(5, 5)], false);
        c.begin_stroke();
        c.brush(&[(3, 3)], true);
        assert_eq!((alpha(&c, 100, 50), alpha(&c, 102, 50), alpha(&c, 3, 3)), (0, 255, 255));
        c.set_strength(0.0);
        assert_eq!((alpha(&c, 100, 50), alpha(&c, 8, 8)), (0, 255), "nothing taken but what was brushed");
        c.set_strength(0.5);
        assert!(c.undo());
        assert_eq!((alpha(&c, 3, 3), alpha(&c, 100, 50)), (0, 0));
        c.begin_stroke();
        c.brush(&[(5, 5)], false);
        c.cancel_stroke();
        assert_eq!(alpha(&c, 100, 50), 0, "only the stroke cancelled is taken back");
        assert!(c.undo() && !c.can_undo());
        assert_eq!(alpha(&c, 100, 50), 255);
    }

    #[test]
    fn pixel_art_goes_by_whole_pixels() {
        let hard = |x: usize, y: usize| {
            let far = (x as f32 - 100.0).hypot(y as f32 - 100.0);
            if !(14.0..70.0).contains(&far) {
                [255.0; 3]
            } else if !(17.0..67.0).contains(&far) {
                INK
            } else {
                [200.0, 70.0, 60.0]
            }
        };
        let was = picture(hard);
        let c = Cutout::new(was.clone(), 200, 200, true);
        for (i, (p, w)) in c.picture().as_chunks::<4>().0.iter().zip(was.as_chunks::<4>().0).enumerate() {
            let far = ((i % W) as f32 - 100.0).hypot((i / W) as f32 - 100.0);
            assert_eq!(*p, if (14.0..70.0).contains(&far) { *w } else { [0; 4] }, "pixel {i}");
        }
    }

    #[test]
    fn nothing_and_empty_pictures_are_fine() {
        assert!(!Cutout::new(Vec::new(), 0, 0, false).found());
        let mut c = Cutout::new(vec![0; 16 * 16 * 4], 16, 16, true);
        assert!(!c.found() && !c.tap(3, 3, false) && !c.undo());
        c.set_strength(1.0);
    }
}
