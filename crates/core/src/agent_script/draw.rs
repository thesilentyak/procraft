//! What a script's steps do to pixels: shapes drawn over a part of a layer, and changes to all it
//! holds. Pixels are premultiplied RGBA8, as layers keep them; nothing here touches the document.

use procraft_engine::geom::IRect;
use tiny_skia::{FillRule, Paint, Path, PathBuilder, PixmapMut, Shader, Stroke, Transform};

use super::steps::{Area, Colour, Rework, Shape};

/// A part of a layer: where it is on the canvas, and its rows.
#[derive(Debug)]
pub(super) struct Part {
    pub rect: IRect,
    pub pixels: Vec<u8>,
}

/// How far a circle's quarter reaches towards its corner, as a cubic curve.
const ROUND: f32 = 0.552_284_8;

fn premultiplied([r, g, b, a]: Colour) -> [u8; 4] {
    let by = |c: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
    [by(r), by(g), by(b), a]
}

/// `top` laid over `under`, both premultiplied.
fn over(top: [u8; 4], under: [u8; 4]) -> [u8; 4] {
    let left = 255 - u16::from(top[3]);
    let [r, g, b, a] = under.map(|c| (u16::from(c) * left + 127) / 255);
    let [tr, tg, tb, ta] = top.map(u16::from);
    [tr + r, tg + g, tb + b, ta + a].map(|c| c.min(255) as u8)
}

/// `rect` moved by (`dx`, `dy`).
fn moved(rect: IRect, dx: i32, dy: i32) -> IRect {
    let by = |v: i32, d: i32| v.saturating_add(d);
    IRect::new(by(rect.x0, dx), by(rect.y0, dy), by(rect.x1, dx), by(rect.y1, dy))
}

/// `rect` seen in a mirror down (`across`) or across the middle of a `size` canvas.
fn mirrored(rect: IRect, size: (i32, i32), across: bool) -> IRect {
    if across {
        IRect::new(size.0 - rect.x1, rect.y0, size.0 - rect.x0, rect.y1)
    } else {
        IRect::new(rect.x0, size.1 - rect.y1, rect.x1, size.1 - rect.y0)
    }
}

/// The pixels between two corners, with one to spare.
fn round_out(x0: f32, y0: f32, x1: f32, y1: f32) -> IRect {
    IRect::new(x0.floor() as i32 - 1, y0.floor() as i32 - 1, x1.ceil() as i32 + 1, y1.ceil() as i32 + 1)
}

/// The pixels `shape` may touch, on the canvas or off it.
pub(super) fn reach(shape: &Shape) -> IRect {
    let boxed = |a: &Area| round_out(a.x, a.y, a.x + a.w, a.y + a.h);
    let around = |points: &[[f32; 2]], more: f32| {
        let mut to = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for &[x, y] in points {
            to = [to[0].min(x), to[1].min(y), to[2].max(x), to[3].max(y)];
        }
        round_out(to[0] - more, to[1] - more, to[2] + more, to[3] + more)
    };
    match shape {
        Shape::Rect { area, .. } | Shape::Ellipse { area, .. } | Shape::Gradient { area, .. } => boxed(area),
        Shape::Line { points, width, .. } => around(points, width / 2.0 + 1.0),
        Shape::Polygon { points, .. } => around(points, 0.0),
        Shape::Pixels { x, y, rows } => {
            let len = |n: usize| i32::try_from(n).unwrap_or(i32::MAX);
            let widest = rows.iter().map(Vec::len).max().unwrap_or(0);
            IRect::new(*x, *y, x.saturating_add(len(widest)), y.saturating_add(len(rows.len())))
        }
    }
}

/// Draws `shape` over what `part` holds; `crisp` (pixel art) with no soft edges.
pub(super) fn draw(part: &mut Part, shape: &Shape, crisp: bool) {
    match shape {
        Shape::Rect { area, radius, colour } => {
            fill(part, rounded(area, *radius), solid(*colour), crisp);
        }
        Shape::Ellipse { area, colour } => {
            let oval = tiny_skia::Rect::from_xywh(area.x, area.y, area.w, area.h).and_then(PathBuilder::from_oval);
            fill(part, oval, solid(*colour), crisp);
        }
        Shape::Polygon { points, colour } => fill(part, joined(points, true, 0.0), solid(*colour), crisp),
        Shape::Gradient { area, from, to, angle } => {
            if let Some(shader) = blend_across(area, *from, *to, *angle) {
                fill(part, rounded(area, 0.0), shader, crisp);
            }
        }
        // on pixel art a point is a pixel, and a thin line the pixels nearest it
        Shape::Line { points, width, closed, colour } if crisp && *width < 1.5 => {
            pixel_line(part, points, *closed, *colour);
        }
        Shape::Line { points, width, closed, colour } => {
            let at = if crisp { 0.5 } else { 0.0 };
            let Some(path) = joined(points, *closed, at) else { return };
            let stroke = Stroke {
                width: *width,
                line_cap: tiny_skia::LineCap::Round,
                line_join: tiny_skia::LineJoin::Round,
                ..Stroke::default()
            };
            let (paint, by) = (painted_with(solid(*colour), crisp), shift(part));
            if let Some(mut map) = map(part) {
                map.stroke_path(&path, &paint, &stroke, by, None);
            }
        }
        Shape::Pixels { x, y, rows } => {
            for (row, py) in rows.iter().zip(*y..) {
                for (&colour, px) in row.iter().zip(*x..) {
                    if let (Some(c), Some(under)) = (colour, part.at(px, py)) {
                        *under = over(premultiplied(c), *under);
                    }
                }
            }
        }
    }
}

impl Part {
    /// Of nowhere yet.
    pub(super) fn empty() -> Part {
        Part { rect: IRect::EMPTY, pixels: Vec::new() }
    }

    /// Where canvas pixel (`x`, `y`) is in it, if it is.
    fn index(&self, x: i32, y: i32) -> Option<usize> {
        let r = self.rect;
        if x < r.x0 || y < r.y0 || x >= r.x1 || y >= r.y1 {
            return None;
        }
        let (across, down) = (usize::try_from(x - r.x0).ok()?, usize::try_from(y - r.y0).ok()?);
        Some(down * r.width() as usize + across)
    }

    fn at(&mut self, x: i32, y: i32) -> Option<&mut [u8; 4]> {
        let i = self.index(x, y)?;
        self.pixels.as_chunks_mut::<4>().0.get_mut(i)
    }

    /// The pixel at (`x`, `y`), clear outside.
    pub(super) fn get(&self, x: i32, y: i32) -> [u8; 4] {
        self.index(x, y).and_then(|i| self.pixels.as_chunks::<4>().0.get(i)).copied().unwrap_or_default()
    }

    /// The pixels with where each is on the canvas, row by row.
    fn each(&mut self) -> impl Iterator<Item = (i32, i32, &mut [u8; 4])> {
        let r = self.rect;
        let places = (r.y0..r.y1).flat_map(move |y| (r.x0..r.x1).map(move |x| (x, y)));
        places.zip(self.pixels.as_chunks_mut::<4>().0).map(|((x, y), px)| (x, y, px))
    }

    /// Puts what `from` holds where the two meet.
    pub(super) fn lay(&mut self, from: &Part) {
        let both = self.rect.intersect(from.rect);
        let len = both.width() as usize * 4;
        for y in both.y0..both.y1 {
            let (Some(to), Some(at)) = (self.index(both.x0, y), from.index(both.x0, y)) else { continue };
            let row = from.pixels.get(at * 4..at * 4 + len);
            if let (Some(to), Some(row)) = (self.pixels.get_mut(to * 4..to * 4 + len), row) {
                to.copy_from_slice(row);
            }
        }
    }
}

/// `part` for tiny-skia to draw on, its pixels as they are.
fn map(part: &mut Part) -> Option<PixmapMut<'_>> {
    let (w, h) = (part.rect.width(), part.rect.height());
    PixmapMut::from_bytes(&mut part.pixels, w, h)
}

/// From the canvas's pixels to `part`'s.
fn shift(part: &Part) -> Transform {
    Transform::from_translate(-(part.rect.x0 as f32), -(part.rect.y0 as f32))
}

fn solid([r, g, b, a]: Colour) -> Shader<'static> {
    Shader::SolidColor(tiny_skia::Color::from_rgba8(r, g, b, a))
}

fn painted_with(shader: Shader<'_>, crisp: bool) -> Paint<'_> {
    Paint { shader, anti_alias: !crisp, ..Paint::default() }
}

fn fill(part: &mut Part, path: Option<Path>, shader: Shader<'_>, crisp: bool) {
    let Some(path) = path else { return };
    let (paint, by) = (painted_with(shader, crisp), shift(part));
    if let Some(mut map) = map(part) {
        map.fill_path(&path, &paint, FillRule::Winding, by, None);
    }
}

/// `points` joined up by straight lines, each moved by `by` both ways.
fn joined(points: &[[f32; 2]], closed: bool, by: f32) -> Option<Path> {
    let mut path = PathBuilder::new();
    for (i, [x, y]) in points.iter().enumerate() {
        if i == 0 {
            path.move_to(x + by, y + by);
        } else {
            path.line_to(x + by, y + by);
        }
    }
    if closed {
        path.close();
    }
    path.finish()
}

/// `area` with its corners rounded by `radius` (no more than there is room for).
fn rounded(area: &Area, radius: f32) -> Option<Path> {
    let Area { x, y, w, h } = *area;
    let r = radius.min(w / 2.0).min(h / 2.0);
    if r <= 0.0 {
        return tiny_skia::Rect::from_xywh(x, y, w, h).map(PathBuilder::from_rect);
    }
    let (x1, y1, k) = (x + w, y + h, r * (1.0 - ROUND));
    let mut path = PathBuilder::new();
    path.move_to(x + r, y);
    path.line_to(x1 - r, y);
    path.cubic_to(x1 - k, y, x1, y + k, x1, y + r);
    path.line_to(x1, y1 - r);
    path.cubic_to(x1, y1 - k, x1 - k, y1, x1 - r, y1);
    path.line_to(x + r, y1);
    path.cubic_to(x + k, y1, x, y1 - k, x, y1 - r);
    path.line_to(x, y + r);
    path.cubic_to(x, y + k, x + k, y, x + r, y);
    path.close();
    path.finish()
}

/// From one colour to another across `area`, reaching its far corners at any `angle` (degrees, 0
/// left to right, 90 down).
fn blend_across(area: &Area, from: Colour, to: Colour, angle: f32) -> Option<Shader<'static>> {
    let (sin, cos) = angle.to_radians().sin_cos();
    let half = (area.w * cos).abs() / 2.0 + (area.h * sin).abs() / 2.0;
    let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    let colour = |[r, g, b, a]: Colour| tiny_skia::Color::from_rgba8(r, g, b, a);
    let stops = vec![tiny_skia::GradientStop::new(0.0, colour(from)), tiny_skia::GradientStop::new(1.0, colour(to))];
    tiny_skia::LinearGradient::new(
        tiny_skia::Point::from_xy(cx - cos * half, cy - sin * half),
        tiny_skia::Point::from_xy(cx + cos * half, cy + sin * half),
        stops,
        tiny_skia::SpreadMode::Pad,
        Transform::identity(),
    )
}

/// A line a pixel wide through the pixels `points`, each pixel coloured once however often the
/// line crosses it.
fn pixel_line(part: &mut Part, points: &[[f32; 2]], closed: bool, colour: Colour) {
    let mut on = vec![false; part.pixels.len() / 4];
    let pixel = |[x, y]: [f32; 2]| (x.floor() as i32, y.floor() as i32);
    let ends = points.iter().skip(1).chain(points.first().filter(|_| closed));
    for (&a, &b) in points.iter().zip(ends) {
        let ((mut x, mut y), (x1, y1)) = (pixel(a), pixel(b));
        let (dx, dy) = ((x1 - x).abs(), -(y1 - y).abs());
        let (sx, sy) = ((x1 - x).signum(), (y1 - y).signum());
        let mut error = dx + dy;
        loop {
            if let Some(on) = part.index(x, y).and_then(|i| on.get_mut(i)) {
                *on = true;
            }
            if (x, y) == (x1, y1) {
                break;
            }
            let twice = error * 2;
            if twice >= dy {
                error += dy;
                x += sx;
            }
            if twice <= dx {
                error += dx;
                y += sy;
            }
        }
    }
    let colour = premultiplied(colour);
    for (px, _) in part.pixels.as_chunks_mut::<4>().0.iter_mut().zip(on).filter(|(_, on)| *on) {
        *px = over(colour, *px);
    }
}

/// The part of the layer `rework` reads and writes, its paint being inside `painted`.
pub(super) fn reworked(rework: &Rework, painted: IRect, size: (i32, i32)) -> IRect {
    match rework {
        Rework::Clear | Rework::Replace { .. } => painted,
        Rework::Outline { width, .. } => {
            let by = width.ceil() as i32 + 1;
            IRect::new(painted.x0 - by, painted.y0 - by, painted.x1 + by, painted.y1 + by)
        }
        Rework::Shadow { dx, dy, .. } | Rework::Move { dx, dy } => painted.union(moved(painted, *dx, *dy)),
        Rework::Flip { across } => painted.union(mirrored(painted, size, *across)),
    }
}

/// Does `rework` to `part` (of a `size` canvas); gives how many pixels a replaced colour changed.
pub(super) fn rework(part: &mut Part, rework: &Rework, size: (i32, i32), crisp: bool) -> u64 {
    match rework {
        Rework::Clear => part.pixels.fill(0),
        Rework::Replace { from, to, tolerance } => return replace(part, *from, *to, *tolerance),
        Rework::Outline { width, colour } => outline(part, *width, *colour, crisp),
        Rework::Shadow { dx, dy, colour } => {
            let was = Part { rect: part.rect, pixels: part.pixels.clone() };
            let [r, g, b, a] = *colour;
            for (x, y, px) in part.each() {
                let cast = u16::from(was.get(x - dx, y - dy)[3]);
                if cast > 0 {
                    let shade = ((u16::from(a) * cast + 127) / 255) as u8;
                    *px = over(*px, premultiplied([r, g, b, shade]));
                }
            }
        }
        Rework::Flip { across } => {
            let was = Part { rect: part.rect, pixels: part.pixels.clone() };
            for (x, y, px) in part.each() {
                *px = if *across { was.get(size.0 - 1 - x, y) } else { was.get(x, size.1 - 1 - y) };
            }
        }
        Rework::Move { dx, dy } => {
            let was = Part { rect: part.rect, pixels: part.pixels.clone() };
            for (x, y, px) in part.each() {
                *px = was.get(x - dx, y - dy);
            }
        }
    }
    0
}

/// Pixels within `tolerance` of `from` (each of red, green and blue) take the colour `to`, as
/// see-through as they were; gives how many changed.
fn replace(part: &mut Part, from: Colour, to: Colour, tolerance: u8) -> u64 {
    let mut changed = 0;
    for px in part.pixels.as_chunks_mut::<4>().0 {
        let [.., a] = *px;
        if a == 0 {
            continue;
        }
        let alpha = u32::from(a);
        let straight = px.map(|c| ((u32::from(c) * 255 + alpha / 2) / alpha).min(255) as u8);
        if straight.iter().zip(&from).take(3).any(|(c, f)| c.abs_diff(*f) > tolerance) {
            continue;
        }
        let [r, g, b, ta] = to;
        let new = premultiplied([r, g, b, ((u32::from(ta) * alpha + 127) / 255) as u8]);
        if new != *px {
            *px = new;
            changed += 1;
        }
    }
    changed
}

/// A band of `colour` `width` pixels wide around what `part` holds, laid under it.
fn outline(part: &mut Part, width: f32, colour: Colour, crisp: bool) {
    let across = part.rect.width() as usize;
    let far = nearest_paint(&part.pixels, across);
    let [r, g, b, a] = colour;
    for (px, far) in part.pixels.as_chunks_mut::<4>().0.iter_mut().zip(far) {
        let far = far.sqrt();
        let covers = if crisp { f32::from(u8::from(far <= width)) } else { (width + 1.0 - far).clamp(0.0, 1.0) };
        if covers > 0.0 {
            let shade = (f32::from(a) * covers).round() as u8;
            *px = over(*px, premultiplied([r, g, b, shade]));
        }
    }
}

/// How far each pixel is from the nearest one at least half there, squared (rows `across` long):
/// down each column first, then along each row.
fn nearest_paint(pixels: &[u8], across: usize) -> Vec<f32> {
    const NONE: f32 = 1e12;
    let mut far: Vec<f32> = pixels.as_chunks::<4>().0.iter().map(|px| if px[3] >= 128 { 0.0 } else { NONE }).collect();
    if across == 0 {
        return far;
    }
    let step = |above: f32| if above >= NONE { NONE } else { above + 1.0 };
    let down = |far: &mut Vec<f32>, up: bool| {
        let rows = far.len() / across;
        let mut last = vec![NONE; across];
        for i in 0..rows {
            let y = if up { rows - 1 - i } else { i };
            let row = far.get_mut(y * across..(y + 1) * across).unwrap_or_default();
            for (v, last) in row.iter_mut().zip(&mut last) {
                *v = v.min(step(*last));
                *last = *v;
            }
        }
    };
    down(&mut far, false);
    down(&mut far, true);
    for row in far.chunks_exact_mut(across) {
        along(row);
    }
    far
}

/// One row of [`nearest_paint`]: `row` holds how far paint is straight up or down, and gets the
/// square of how far it is any way (the lowest of the parabolas standing on each pixel).
fn along(row: &mut [f32]) {
    // each parabola that is lowest somewhere: its middle, its height there, where it begins
    let mut low: Vec<(f32, f32, f32)> = Vec::new();
    for (x, &v) in row.iter().enumerate() {
        if v >= 1e12 {
            continue;
        }
        let (x, height) = (x as f32, v * v);
        let mut begins = f32::NEG_INFINITY;
        while let Some(&(px, ph, pb)) = low.last() {
            begins = (x + px) / 2.0 + (height - ph) / (2.0 * (x - px));
            if begins > pb {
                break;
            }
            low.pop();
            begins = f32::NEG_INFINITY;
        }
        low.push((x, height, begins));
    }
    let mut at = 0;
    for (x, v) in row.iter_mut().enumerate() {
        let x = x as f32;
        while low.get(at + 1).is_some_and(|&(_, _, begins)| begins <= x) {
            at += 1;
        }
        *v = low.get(at).map_or(1e12, |&(px, height, _)| (x - px) * (x - px) + height);
    }
}
