//! Pixel art: what a pixel art canvas ([`crate::document::Document::pixel_art`]) does with whole
//! pixels. Its tools set pixels on the CPU rather than stamping them, so everything here works on
//! RGBA8 rows.

/// The longest side a pixel art canvas may have: its tools read and write the whole layer on the
/// CPU, at most 4 MB.
pub const MOST_EDGE: u32 = 1024;

/// The sizes the New canvas list offers for pixel art (square).
pub const SIZES: [u32; 5] = [16, 32, 64, 128, 256];

/// The scales PNG export offers: each pixel a square of that many.
pub const EXPORT_SCALES: [u32; 5] = [1, 2, 4, 8, 16];

/// The most colours a pixel art palette keeps.
pub const MOST_COLOURS: usize = 256;

/// The palette a new pixel art canvas starts with: sixteen colours (0xRRGGBB), dark to light and
/// round the hues, the set many small games are drawn in.
pub const STARTING_PALETTE: [u32; 16] = [
    0x000000, 0x1D2B53, 0x7E2553, 0x008751, 0xAB5236, 0x5F574F, 0xC2C3C7, 0xFFF1E8, 0xFF004D, 0xFFA300, 0xFFEC27,
    0x00E436, 0x29ADFF, 0x83769C, 0xFF77A8, 0xFFCCAA,
];

/// The colours (0xRRGGBB, in order, each once, at most [`MOST_COLOURS`]) written in `text` as hex
/// codes: `#1a2b3c`, `1a2b3c` or `#abc`, separated by anything else, as Lospec and art programs give
/// them (paint.net's `FF1a2b3c` too).
pub fn parse_palette(text: &str) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    for word in text.split(|c: char| !c.is_ascii_alphanumeric()) {
        let hex = match word.len() {
            3 => word.chars().flat_map(|c| [c, c]).collect::<String>(),
            6 => word.to_owned(),
            8 if word.get(..2).is_some_and(|a| a.eq_ignore_ascii_case("ff")) => {
                word.get(2..).unwrap_or_default().to_owned()
            }
            _ => continue,
        };
        if let Ok(colour) = u32::from_str_radix(&hex, 16)
            && hex.len() == 6
            && !out.contains(&colour)
            && out.len() < MOST_COLOURS
        {
            out.push(colour);
        }
    }
    out
}

/// `colours` each once, in order, at most [`MOST_COLOURS`], every one within 0xRRGGBB.
pub fn tidy_palette(colours: &[u32]) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    for &c in colours {
        let c = c & 0xFF_FFFF;
        if !out.contains(&c) && out.len() < MOST_COLOURS {
            out.push(c);
        }
    }
    out
}

/// `rgba` (`width` × `height`, four bytes a pixel, rows from the top) with each pixel a `scale` ×
/// `scale` square of its colour. None when the result would be past `u32` or `usize` sizes, or
/// `rgba` isn't that size.
pub fn scaled_up(rgba: &[u8], width: u32, height: u32, scale: u32) -> Option<Vec<u8>> {
    let (w, h, n) = (width as usize, height as usize, scale.max(1) as usize);
    if rgba.len() != w.checked_mul(h)?.checked_mul(4)? {
        return None;
    }
    width.checked_mul(scale.max(1))?;
    height.checked_mul(scale.max(1))?;
    let row = w.checked_mul(n)?.checked_mul(4)?;
    let mut out = Vec::with_capacity(row.checked_mul(h)?.checked_mul(n)?);
    for line in rgba.chunks_exact(w * 4) {
        let start = out.len();
        for px in line.chunks_exact(4) {
            for _ in 0..n {
                out.extend_from_slice(px);
            }
        }
        for _ in 1..n {
            out.extend_from_within(start..start + row);
        }
    }
    Some(out)
}

/// The most pixels across the pixel pencil draws.
pub const MOST_PENCIL: u32 = 8;

/// The pencil's width in pixels for the size slider at `size` (0 to 1): 1 to [`MOST_PENCIL`].
pub fn pencil_width(size: f32) -> u32 {
    let size = if size.is_finite() { size.clamp(0.0, 1.0) } else { 0.0 };
    1 + (size * (MOST_PENCIL - 1) as f32).round() as u32
}

/// The pixels a pencil `width` pixels across covers, as offsets from the pixel it's on: a square up
/// to 2 across, a disc of whole pixels from 3. An even width reaches one further right and down.
pub fn footprint(width: u32) -> Vec<(i32, i32)> {
    let n = width.clamp(1, MOST_PENCIL) as i32;
    let lo = -(n - 1) / 2;
    let r = n as f32 / 2.0;
    let mut out = Vec::new();
    for dy in lo..lo + n {
        for dx in lo..lo + n {
            // the pixel's middle from the footprint's
            let (cx, cy) = ((dx - lo) as f32 + 0.5 - r, (dy - lo) as f32 + 0.5 - r);
            if n <= 2 || cx * cx + cy * cy <= (r - 0.25) * (r - 0.25) {
                out.push((dx, dy));
            }
        }
    }
    out
}

/// The pixels on the line from `a` to `b`, both ends included, one per step along its longer way
/// (Bresenham's).
pub fn line(a: (i32, i32), b: (i32, i32)) -> Vec<(i32, i32)> {
    let (mut x, mut y) = a;
    let (dx, dy) = ((b.0 - x).abs(), -(b.1 - y).abs());
    let (sx, sy) = (if x < b.0 { 1 } else { -1 }, if y < b.1 { 1 } else { -1 });
    let mut err = dx + dy;
    let mut out = Vec::with_capacity((dx.max(-dy) + 1) as usize);
    loop {
        out.push((x, y));
        if (x, y) == b {
            return out;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
}

/// A one-pixel line's path as it's drawn, kept *pixel-perfect*: where it turns an L-shaped corner,
/// the corner's middle pixel is taken out, so the line steps diagonally as a pixel artist draws it.
#[derive(Debug, Default)]
pub struct Perfect {
    path: Vec<(i32, i32)>,
}

impl Perfect {
    /// `p` added to the path (nothing if it's where the path is): whether it goes on, and the pixel
    /// to take out again, if adding it made a corner.
    pub fn add(&mut self, p: (i32, i32)) -> (bool, Option<(i32, i32)>) {
        if self.path.last() == Some(&p) {
            return (false, None);
        }
        self.path.push(p);
        let Some(&[a, b, c]) = self.path.last_chunk::<3>() else { return (true, None) };
        let side = |u: (i32, i32), v: (i32, i32)| (u.0 - v.0).abs() + (u.1 - v.1).abs() == 1;
        let diagonal = (a.0 - c.0).abs() == 1 && (a.1 - c.1).abs() == 1;
        let n = self.path.len();
        // the corner's middle goes, unless the path was on it before (it crosses itself there)
        let earlier = self.path.get(..n - 3).unwrap_or_default();
        if side(a, b) && side(b, c) && diagonal && !earlier.contains(&b) {
            self.path.remove(n - 2);
            return (true, Some(b));
        }
        (true, None)
    }
}

/// `mask` (0 to 255 a pixel) made all or nothing: a pixel at least half selected wholly in, the
/// rest out, as a pixel art canvas's selections are.
pub fn harden(mask: &mut [u8]) {
    for v in mask {
        *v = if *v >= 128 { 255 } else { 0 };
    }
}

/// How the pixel pencil changes a pixel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ink {
    /// The colour (RGB 0 to 1) at this opacity over what was there.
    Paint([f32; 3], f32),
    /// This much of what was there taken away.
    Erase(f32),
}

/// A pixel pencil stroke over a layer's pixels (premultiplied RGBA8, `width` × `height`): each pixel
/// it reaches is set once, from what it was as the stroke began, so going over it again doesn't
/// build up. It keeps to `mask` (a pixel in when at least half selected) and, with `alpha_lock`, to
/// the alpha that was there.
pub struct Stroke {
    width: u32,
    height: u32,
    before: Vec<u8>,
    now: Vec<u8>,
    done: Vec<bool>,
    ink: Ink,
    alpha_lock: bool,
    mask: Option<Vec<u8>>,
    changed: Option<[i32; 4]>,
}

impl Stroke {
    /// None when `pixels` or `mask` isn't `width` × `height`.
    pub fn new(
        width: u32,
        height: u32,
        pixels: Vec<u8>,
        ink: Ink,
        alpha_lock: bool,
        mask: Option<Vec<u8>>,
    ) -> Option<Stroke> {
        let count = (width as usize).checked_mul(height as usize)?;
        if pixels.len() != count.checked_mul(4)? || mask.as_ref().is_some_and(|m| m.len() != count) {
            return None;
        }
        Some(Stroke {
            width,
            height,
            now: pixels.clone(),
            before: pixels,
            done: vec![false; count],
            ink,
            alpha_lock,
            mask,
            changed: None,
        })
    }

    fn index(&self, (x, y): (i32, i32)) -> Option<usize> {
        let (x, y) = (u32::try_from(x).ok()?, u32::try_from(y).ok()?);
        (x < self.width && y < self.height).then(|| y as usize * self.width as usize + x as usize)
    }

    fn grow(&mut self, (x, y): (i32, i32)) {
        let [x0, y0, x1, y1] = self.changed.unwrap_or([x, y, x + 1, y + 1]);
        self.changed = Some([x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1)]);
    }

    /// Sets the pixel at `p` (on the canvas, in the mask), once a stroke.
    pub fn set(&mut self, p: (i32, i32)) {
        let Some(i) = self.index(p) else { return };
        if self.done.get(i).copied().unwrap_or(true)
            || self.mask.as_ref().is_some_and(|m| m.get(i).is_none_or(|&v| v < 128))
        {
            return;
        }
        let Some(was) = self.before.get(i * 4..i * 4 + 4).and_then(|b| <[u8; 4]>::try_from(b).ok()) else { return };
        let out = inked(was, self.ink, self.alpha_lock);
        if let (Some(px), Some(d)) = (self.now.get_mut(i * 4..i * 4 + 4), self.done.get_mut(i)) {
            px.copy_from_slice(&out);
            *d = true;
        }
        self.grow(p);
    }

    /// Puts the pixel at `p` back as it was before the stroke (a pixel-perfect corner taken out).
    pub fn unset(&mut self, p: (i32, i32)) {
        let Some(i) = self.index(p) else { return };
        if !self.done.get(i).copied().unwrap_or(false) {
            return;
        }
        let was: Option<[u8; 4]> = self.before.get(i * 4..i * 4 + 4).and_then(|b| b.try_into().ok());
        if let (Some(was), Some(px), Some(d)) = (was, self.now.get_mut(i * 4..i * 4 + 4), self.done.get_mut(i)) {
            px.copy_from_slice(&was);
            *d = false;
        }
        self.grow(p);
    }

    /// Puts every pixel the stroke set back as it was (a shape drawn again in place of the line).
    pub fn reset(&mut self) {
        let w = self.width.max(1) as usize;
        let set: Vec<usize> = self.done.iter().enumerate().filter(|(_, d)| **d).map(|(i, _)| i).collect();
        for i in set {
            self.unset(((i % w) as i32, (i / w) as i32));
        }
    }

    /// The rectangle (x0, y0, x1, y1, ends past) changed since this was last asked, and its pixels
    /// as they are now, row by row; none if nothing changed.
    pub fn take_changed(&mut self) -> Option<([i32; 4], Vec<u8>)> {
        let rect = self.changed.take()?;
        Some((rect, self.part(rect, &self.now)))
    }

    /// The pixels inside `rect` as they were before the stroke, row by row: to put back.
    pub fn before_part(&self, rect: [i32; 4]) -> Vec<u8> {
        self.part(rect, &self.before)
    }

    /// Whether any pixel is set.
    pub fn any(&self) -> bool {
        self.done.contains(&true)
    }

    fn part(&self, [x0, y0, x1, y1]: [i32; 4], from: &[u8]) -> Vec<u8> {
        let w = self.width as usize;
        let mut out = Vec::new();
        for y in y0.max(0)..y1.min(self.height as i32) {
            let row = y as usize * w;
            let (a, b) = (x0.max(0) as usize, (x1.max(0) as usize).min(w));
            out.extend_from_slice(from.get((row + a) * 4..(row + b) * 4).unwrap_or_default());
        }
        out
    }
}

/// `was` (premultiplied RGBA8) as `ink` leaves it.
fn inked(was: [u8; 4], ink: Ink, alpha_lock: bool) -> [u8; 4] {
    let [r, g, b, a] = was.map(|v| f32::from(v) / 255.0);
    let out = match ink {
        Ink::Paint(colour, opacity) => {
            let o = if opacity.is_finite() { opacity.clamp(0.0, 1.0) } else { 1.0 };
            let c = colour.map(|v| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 });
            if alpha_lock {
                // the colour mixed into what's there, its coverage kept
                let [sr, sg, sb] = [r, g, b].map(|v| if a > 0.0 { v / a } else { 0.0 });
                let mix = |was: f32, to: f32| (was + (to - was) * o) * a;
                [mix(sr, c[0]), mix(sg, c[1]), mix(sb, c[2]), a]
            } else {
                [c[0] * o + r * (1.0 - o), c[1] * o + g * (1.0 - o), c[2] * o + b * (1.0 - o), o + a * (1.0 - o)]
            }
        }
        // an alpha-locked layer keeps its alpha: erasing leaves it as it is
        Ink::Erase(_) if alpha_lock => [r, g, b, a],
        Ink::Erase(amount) => {
            let keep = 1.0 - if amount.is_finite() { amount.clamp(0.0, 1.0) } else { 1.0 };
            [r * keep, g * keep, b * keep, a * keep]
        }
    };
    out.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// The colours of a straight-alpha RGBA picture's solid pixels (alpha at least half), in the
/// order first met; none if there are more than `most` or none at all.
pub fn colours_of(rgba: &[u8], most: usize) -> Option<Vec<[u8; 3]>> {
    let mut seen = std::collections::HashSet::new();
    let mut colours = Vec::new();
    for px in rgba.as_chunks::<4>().0 {
        let [r, g, b, a] = *px;
        if a >= 128 && seen.insert([r, g, b]) {
            colours.push([r, g, b]);
            if colours.len() > most {
                return None;
            }
        }
    }
    (!colours.is_empty()).then_some(colours)
}

/// Puts a straight-alpha RGBA picture on `colours`: each pixel under half alpha becomes clear,
/// every other the nearest of the colours (by red, green and blue, weighted as the eye weighs
/// them), solid. Nothing changes with no colours.
pub fn snap_to(rgba: &mut [u8], colours: &[[u8; 3]]) {
    if colours.is_empty() {
        return;
    }
    let mut known: std::collections::HashMap<[u8; 3], [u8; 3]> = std::collections::HashMap::new();
    for px in rgba.as_chunks_mut::<4>().0 {
        if px[3] < 128 {
            *px = [0; 4];
            continue;
        }
        let here = [px[0], px[1], px[2]];
        let near = *known.entry(here).or_insert_with(|| nearest(here, colours));
        *px = [near[0], near[1], near[2], 255];
    }
}

/// How far apart two straight-alpha pixels look, 0 to 255: clear against clear is 0, clear
/// against solid 255, otherwise their weighted colour difference.
fn apart(a: [u8; 4], b: [u8; 4]) -> u32 {
    match (a[3] >= 128, b[3] >= 128) {
        (false, false) => 0,
        (true, true) => {
            let [dr, dg, db] =
                [(a[0], b[0]), (a[1], b[1]), (a[2], b[2])].map(|(x, y)| (i32::from(x) - i32::from(y)).unsigned_abs());
            let sum = 2 * dr * dr + 4 * dg * dg + 3 * db * db;
            ((f64::from(sum) / 9.0).sqrt()) as u32
        }
        _ => 255,
    }
}

/// How little a pixel and all eight around it may change for a frame to keep the reference's.
pub const STEADY_WITHIN: u32 = 24;

/// Steadies an animation frame against the picture it was made from (both straight-alpha RGBA,
/// `width × height`): wherever a pixel and every pixel around it barely changed, the reference's
/// pixels are put back, so the parts that don't move stay exactly as drawn and only the moving
/// parts come from the frame. Returns how many pixels were put back.
pub fn steady(frame: &mut [u8], reference: &[u8], width: u32, height: u32) -> usize {
    steady_between(frame, reference, reference, width, height)
}

/// Steadies an in-between animation frame against its `first` and `last` key frames (all
/// straight-alpha RGBA, `width × height`): wherever a pixel and all eight around it barely changed
/// between `first` and `last` and barely changed in `frame`, `first`'s pixel is put back, so parts
/// that stayed still stay crisp while moving parts transition freely. Returns how many pixels were
/// put back.
pub fn steady_between(frame: &mut [u8], first: &[u8], last: &[u8], width: u32, height: u32) -> usize {
    let (w, h) = (width as usize, height as usize);
    if frame.len() != w * h * 4 || first.len() != frame.len() || last.len() != frame.len() {
        return 0;
    }
    let pixel = |rgba: &[u8], i: usize| -> [u8; 4] {
        rgba.get(i * 4..i * 4 + 4).and_then(|p| p.try_into().ok()).unwrap_or([0; 4])
    };
    let changed: Vec<u32> = (0..w * h)
        .map(|i| {
            let f = pixel(first, i);
            apart(pixel(frame, i), f).max(apart(f, pixel(last, i)))
        })
        .collect();
    let mut put_back = 0;
    for y in 0..h {
        for x in 0..w {
            let around = (y.saturating_sub(1)..(y + 2).min(h))
                .flat_map(|ny| (x.saturating_sub(1)..(x + 2).min(w)).map(move |nx| ny * w + nx))
                .map(|i| changed.get(i).copied().unwrap_or(255))
                .max()
                .unwrap_or(255);
            if around < STEADY_WITHIN {
                let i = y * w + x;
                let r = pixel(first, i);
                let back = if r[3] >= 128 { [r[0], r[1], r[2], 255] } else { [0; 4] };
                if let Some(px) = frame.get_mut(i * 4..i * 4 + 4) {
                    px.copy_from_slice(&back);
                    put_back += 1;
                }
            }
        }
    }
    put_back
}

/// Reads straight-alpha pixel `i` from `rgba`, or clear if out of bounds.
fn rgba_at(rgba: &[u8], i: usize) -> [u8; 4] {
    rgba.get(i * 4..i * 4 + 4).and_then(|p| p.try_into().ok()).unwrap_or([0; 4])
}

/// Reads straight-alpha pixel `(x, y)` from `rgba` (`w × h`), or clear if out of bounds.
fn rgba_xy(rgba: &[u8], w: usize, h: usize, x: isize, y: isize) -> [u8; 4] {
    if x < 0 || y < 0 || x >= w as isize || y >= h as isize {
        return [0; 4];
    }
    rgba_at(rgba, y as usize * w + x as usize)
}

/// Slides `frame` by a small whole-pixel offset `(dx, dy)` in `-2..=2` if doing so meaningfully
/// lowers its total colour/alpha difference from `reference` (at least 8% better than staying put),
/// undoing whole-sprite 1–2 px pops from video decoding. Newly exposed border pixels become clear.
/// Returns the applied `(dx, dy)`.
pub fn align_to(frame: &mut [u8], reference: &[u8], width: u32, height: u32) -> (i32, i32) {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || frame.len() != w * h * 4 || reference.len() != frame.len() {
        return (0, 0);
    }
    let score_shift = |dx: isize, dy: isize| -> u64 {
        let mut total = 0u64;
        for y in 0..h {
            for x in 0..w {
                let a = rgba_xy(frame, w, h, x as isize - dx, y as isize - dy);
                let b = rgba_at(reference, y * w + x);
                total += u64::from(apart(a, b));
            }
        }
        total
    };
    let zero_score = score_shift(0, 0);
    if zero_score == 0 {
        return (0, 0);
    }
    let mut best_score = zero_score;
    let mut best = (0isize, 0isize);
    for dy in -2..=2 {
        for dx in -2..=2 {
            if dx == 0 && dy == 0 {
                continue;
            }
            let sc = score_shift(dx, dy);
            if sc < best_score && sc.saturating_mul(100) < zero_score.saturating_mul(92) {
                best_score = sc;
                best = (dx, dy);
            }
        }
    }
    let (bdx, bdy) = best;
    if bdx == 0 && bdy == 0 {
        return (0, 0);
    }
    let src = frame.to_vec();
    for y in 0..h {
        for x in 0..w {
            let px = rgba_xy(&src, w, h, x as isize - bdx, y as isize - bdy);
            let i = (y * w + x) * 4;
            if let Some(dst) = frame.get_mut(i..i + 4) {
                dst.copy_from_slice(&px);
            }
        }
    }
    (bdx as i32, bdy as i32)
}

/// Steadies an animation frame against `first` and `last` (pass `first` twice for a single-sprite
/// loop), locking down both tiny shading jitter and 1-pixel micro-wobble (e.g. a leg or outline
/// popping 1 pixel left/down due to video scaling): wherever `first` and `last` agree in a 3×3
/// neighbourhood and a 5×5 patch of `frame` shifted by at most ±1 pixel matches `first` closely,
/// `first`'s exact pixel is put back, while genuinely moving parts and new effects pass through
/// untouched. Returns how many pixels were put back.
pub fn steady_wobble(frame: &mut [u8], first: &[u8], last: &[u8], width: u32, height: u32) -> usize {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || frame.len() != w * h * 4 || first.len() != frame.len() || last.len() != frame.len() {
        return 0;
    }
    let count = w * h;
    let endpoint_diff: Vec<u32> = (0..count).map(|i| apart(rgba_at(first, i), rgba_at(last, i))).collect();
    let mut still_between = vec![false; count];
    for y in 0..h {
        for x in 0..w {
            let around = (y.saturating_sub(1)..(y + 2).min(h))
                .flat_map(|ny| (x.saturating_sub(1)..(x + 2).min(w)).map(move |nx| ny * w + nx))
                .map(|i| endpoint_diff.get(i).copied().unwrap_or(255))
                .max()
                .unwrap_or(255);
            if let Some(slot) = still_between.get_mut(y * w + x) {
                *slot = around < STEADY_WITHIN;
            }
        }
    }
    let mut wobble = vec![false; count];
    let mut ap = vec![0u32; count];
    let mut horiz = vec![0u32; count];
    let limit = STEADY_WITHIN * 25;
    let max_x = (w - 1) as isize;
    let max_y = (h - 1) as isize;
    for dy in -1isize..=1 {
        for dx in -1isize..=1 {
            for y in 0..h {
                for x in 0..w {
                    let i = y * w + x;
                    let a = rgba_xy(frame, w, h, x as isize - dx, y as isize - dy);
                    let b = rgba_at(first, i);
                    if let Some(slot) = ap.get_mut(i) {
                        *slot = apart(a, b);
                    }
                }
            }
            for y in 0..h {
                let row = y * w;
                for x in 0..w {
                    let mut sum = 0u32;
                    for kx in -2isize..=2 {
                        let cx = (x as isize + kx).clamp(0, max_x) as usize;
                        sum += ap.get(row + cx).copied().unwrap_or(255);
                    }
                    if let Some(slot) = horiz.get_mut(row + x) {
                        *slot = sum;
                    }
                }
            }
            for y in 0..h {
                for x in 0..w {
                    let i = y * w + x;
                    if !still_between.get(i).copied().unwrap_or(false) || wobble.get(i).copied().unwrap_or(false) {
                        continue;
                    }
                    if ap.get(i).copied().unwrap_or(255) >= 36 {
                        continue;
                    }
                    let mut sum = 0u32;
                    for ky in -2isize..=2 {
                        let cy = (y as isize + ky).clamp(0, max_y) as usize;
                        sum += horiz.get(cy * w + x).copied().unwrap_or(255 * 5);
                    }
                    if sum < limit
                        && let Some(slot) = wobble.get_mut(i)
                    {
                        *slot = true;
                    }
                }
            }
        }
    }
    let mut put_back = 0;
    for (i, &lock) in wobble.iter().enumerate() {
        if !lock {
            continue;
        }
        let r = rgba_at(first, i);
        let back = if r[3] >= 128 { [r[0], r[1], r[2], 255] } else { [0; 4] };
        if let Some(px) = frame.get_mut(i * 4..i * 4 + 4) {
            px.copy_from_slice(&back);
            put_back += 1;
        }
    }
    put_back
}

/// The colour of `colours` nearest `c`.
fn nearest(c: [u8; 3], colours: &[[u8; 3]]) -> [u8; 3] {
    let distance = |o: &[u8; 3]| {
        let d = |a: u8, b: u8| i32::from(a) - i32::from(b);
        let (dr, dg, db) = (d(c[0], o[0]), d(c[1], o[1]), d(c[2], o[2]));
        2 * dr * dr + 4 * dg * dg + 3 * db * db
    };
    colours.iter().min_by_key(|o| distance(o)).copied().unwrap_or(c)
}

/// High-contrast chroma-key backdrops tried in order when a sprite has near-white pixels.
const KEY_BACKDROPS: [[u8; 3]; 6] =
    [[0, 255, 0], [255, 0, 255], [0, 255, 255], [255, 255, 0], [255, 0, 0], [0, 0, 255]];

/// How many of `rgba`'s pixels are solid, and where it stands: the middle of its bottom few rows'
/// solid pixels and the bottom edge (in pixel edges, so a sprite whose last row is 9 stands at 10).
fn stance(rgba: &[u8], width: usize, height: usize) -> Option<(usize, f32, f32)> {
    let solid = |x: usize, y: usize| rgba.get((y * width + x) * 4 + 3).is_some_and(|&a| a >= 128);
    let count = (0..width * height).filter(|i| solid(i % width, i / width)).count();
    let bottom = (0..height).rev().find(|&y| (0..width).any(|x| solid(x, y)))? + 1;
    let rows = (height / 10).clamp(1, 4);
    let (mut sum, mut n) = (0.0f32, 0usize);
    for y in bottom.saturating_sub(rows)..bottom {
        for x in (0..width).filter(|&x| solid(x, y)) {
            sum += x as f32 + 0.5;
            n += 1;
        }
    }
    (n > 0).then(|| (count, sum / n as f32, bottom as f32))
}

/// Puts `frame`'s character (straight RGBA) at `reference`'s scale, standing where it stands: the
/// one is scaled so it covers as many pixels as the other (which barely changes with the pose: a
/// crouch is shorter but wider, raised arms taller but thinner) and moved so their feet meet. Each
/// pixel takes the commonest colour of nine points across it, so whole pixels stay whole. The scale
/// used, none when either is empty.
pub fn match_size(frame: &mut [u8], reference: &[u8], width: u32, height: u32) -> Option<f32> {
    let (w, h) = (width as usize, height as usize);
    if frame.len() != w * h * 4 || reference.len() != w * h * 4 {
        return None;
    }
    let (want, rx, ry) = stance(reference, w, h)?;
    let (have, fx, fy) = stance(frame, w, h)?;
    let scale = ((want as f32 / have as f32).sqrt()).clamp(0.5, 2.0);
    let source = frame.to_vec();
    let at = |x: f32, y: f32| -> [u8; 4] {
        if x < 0.0 || y < 0.0 || x >= w as f32 || y >= h as f32 {
            return [0; 4];
        }
        let p = rgba_at(&source, y as usize * w + x as usize);
        if p[3] >= 128 { p } else { [0; 4] }
    };
    for y in 0..h {
        for x in 0..w {
            let mut votes: Vec<([u8; 4], u32)> = Vec::with_capacity(9);
            for sy in 0..3 {
                for sx in 0..3 {
                    let ox = x as f32 + (sx as f32 + 0.5) / 3.0;
                    let oy = y as f32 + (sy as f32 + 0.5) / 3.0;
                    let c = at((ox - rx) / scale + fx, (oy - ry) / scale + fy);
                    match votes.iter_mut().find(|(v, _)| *v == c) {
                        Some((_, n)) => *n += 1,
                        None => votes.push((c, 1)),
                    }
                }
            }
            let best = votes.iter().max_by_key(|(_, n)| *n).map_or([0; 4], |(c, _)| *c);
            if let Some(out) = frame.get_mut((y * w + x) * 4..(y * w + x) * 4 + 4) {
                out.copy_from_slice(&best);
            }
        }
    }
    Some(scale)
}

/// The plain word for a backdrop colour [`backdrop_colour`] picks, as a prompt would say it.
pub fn backdrop_word(colour: [u8; 3]) -> &'static str {
    match colour {
        [255, 255, 255] => "white",
        [0, 255, 0] => "green",
        [255, 0, 255] => "magenta",
        [0, 255, 255] => "cyan",
        [255, 255, 0] => "yellow",
        [255, 0, 0] => "red",
        [0, 0, 255] => "blue",
        _ => "plain",
    }
}

/// Squared Euclidean RGB distance between two colours.
fn rgb_dist_sq(a: [u8; 3], b: [u8; 3]) -> u32 {
    let d = |x: u8, y: u8| {
        let diff = i32::from(x) - i32::from(y);
        (diff * diff) as u32
    };
    d(a[0], b[0]) + d(a[1], b[1]) + d(a[2], b[2])
}

/// Picks a solid chroma-key backdrop colour for animating pixel-art `frames` (straight-alpha RGBA)
/// while also staying clear of any extra `palette` colours. Returns white (`[255, 255, 255]`) when
/// no opaque pixel or palette colour is near white; otherwise the chroma-key colour farthest from
/// every colour used.
pub fn backdrop_colour(frames: &[&[u8]], palette: &[[u8; 3]]) -> [u8; 3] {
    const WHITE: [u8; 3] = [255, 255, 255];
    const SAFE_WHITE_SQ: u32 = 72 * 72;

    let min_dist_sq = |candidate: [u8; 3]| -> u32 {
        let mut best = u32::MAX;
        for &frame in frames {
            for px in frame.as_chunks::<4>().0 {
                if px[3] >= 128 {
                    let dist = rgb_dist_sq(candidate, [px[0], px[1], px[2]]);
                    if dist < best {
                        best = dist;
                    }
                }
            }
        }
        for &c in palette {
            let dist = rgb_dist_sq(candidate, c);
            if dist < best {
                best = dist;
            }
        }
        best
    };

    if min_dist_sq(WHITE) >= SAFE_WHITE_SQ {
        return WHITE;
    }
    // the key colour furthest from every colour used, not the first far enough: a green sprite
    // would pass on green, and the video's blends between its greens and the backdrop would then
    // be hard to tell from either (the goblin, 2026-11-29); ties go to the earlier
    KEY_BACKDROPS.into_iter().rev().max_by_key(|&c| min_dist_sq(c)).unwrap_or([0, 255, 0])
}

/// How far (as `apart` measures) a colour of the backdrop's family must be from every sprite colour.
const FAMILY_CLEAR_OF: u32 = 40;

/// The backdrop's family: its shades towards black (the shadows a video model gives it) and its
/// tints towards white (its blends with highlights), keeping only those well clear of every
/// colour in `colours`, so none of the sprite's own colours can be taken for it.
fn backdrop_family(backdrop: [u8; 3], colours: &[[u8; 3]]) -> Vec<[u8; 4]> {
    let mut family = Vec::new();
    for k in 0..=20_u16 {
        let shade = backdrop.map(|c| ((u16::from(c) * (3 + 17 * k / 20)) / 20) as u8);
        let tint = backdrop.map(|c| (u16::from(c) + (255 - u16::from(c)) * 3 * k / 100) as u8);
        for c in [shade, tint] {
            let px = [c[0], c[1], c[2], 255];
            if colours.iter().all(|&s| apart(px, [s[0], s[1], s[2], 255]) > FAMILY_CLEAR_OF) {
                family.push(px);
            }
        }
    }
    family
}

/// Clears every solid pixel of `frame` nearer the backdrop's family than any of the sprite's
/// `colours`: the backdrop where it touches the edge, and also pockets of it trapped between
/// limbs, the shadows a video model casts on it, and its blends with highlights. The backdrop
/// was picked clear of the sprite's colours, so they're safe. Returns how many were cleared.
pub fn key_backdrop(frame: &mut [u8], backdrop: [u8; 3], colours: &[[u8; 3]]) -> usize {
    let family = backdrop_family(backdrop, colours);
    if family.is_empty() || colours.is_empty() {
        return 0;
    }
    let mut cleared = 0;
    for px in frame.as_chunks_mut::<4>().0 {
        if px[3] < 128 {
            continue;
        }
        let here = [px[0], px[1], px[2], 255];
        let near = |list: &mut dyn Iterator<Item = [u8; 4]>| list.map(|c| apart(here, c)).min().unwrap_or(u32::MAX);
        let to_sprite = near(&mut colours.iter().map(|s| [s[0], s[1], s[2], 255]));
        let to_backdrop = near(&mut family.iter().copied());
        if to_backdrop < to_sprite {
            *px = [0; 4];
            cleared += 1;
        }
    }
    cleared
}

/// How near (as `apart` measures) a pixel must be to a white backdrop to be it: the palest shading
/// on white clothes is 30 or so away, and cream highlights 20.
const WHITE_WITHIN: u32 = 12;
/// The fewest pixels a pocket of white has: smaller ones may be the whites of the eyes.
const LEAST_POCKET: usize = 12;
/// How near a pixel must be to a flat area's colour to belong to it.
const FLAT_WITHIN: u32 = 12;
/// Below this brightness a pixel is taken for outline.
const OUTLINE_BELOW: u32 = 60;

/// Whether a backdrop is white or a pale grey, which a character may well wear, unlike a key colour.
pub fn backdrop_is_pale(backdrop: [u8; 3]) -> bool {
    let (low, high) = (backdrop.iter().min(), backdrop.iter().max());
    low.zip(high).is_some_and(|(&low, &high)| low >= 200 && high - low <= 24)
}

/// Takes the backdrop from a still picture of a character (straight RGBA, `width × height`): the
/// panel and floor shadow a model may draw behind it, then the backdrop itself. A key colour goes
/// wherever it is ([`key_backdrop`]). White goes where it reaches the outside, and from a pocket
/// only when the pocket is a small one ringed by outline (a gap between the legs): one ringed by
/// the character's own shading is white clothing, and stays, as do the whites of the eyes. Returns how many were cleared.
pub fn key_still(frame: &mut [u8], backdrop: [u8; 3], colours: &[[u8; 3]], width: u32, height: u32) -> usize {
    let mut still = Still::new(frame, width as usize, height as usize);
    if still.width * still.height * 4 != still.rgba.len() || still.rgba.is_empty() {
        return 0;
    }
    let pale = backdrop_is_pale(backdrop);
    let before = still.solid();
    if pale {
        still.clear_reaching_outside(backdrop);
    }
    still.clear_panel(backdrop);
    if pale {
        still.clear_reaching_outside(backdrop);
    }
    still.clear_floor_shadow();
    if pale {
        still.clear_reaching_outside(backdrop);
        let most = still.solid() * 6 / 100;
        for area in still.areas(|c| apart(c, solid(backdrop)) <= WHITE_WITHIN) {
            if (LEAST_POCKET..=most).contains(&area.pixels.len()) && still.ringed_by_outline(&area, backdrop) {
                still.clear(&area);
            }
        }
    }
    let cleared = before - still.solid();
    if pale { cleared } else { cleared + key_backdrop(frame, backdrop, colours) }
}

/// Takes a flat panel and a floor shadow drawn behind a character from a picture already clear
/// round it, and, where there was a panel, what was left of the `backdrop` it stood on. Returns
/// how many pixels were cleared.
pub fn clear_behind(frame: &mut [u8], backdrop: [u8; 3], width: u32, height: u32) -> usize {
    let mut still = Still::new(frame, width as usize, height as usize);
    if still.width * still.height * 4 != still.rgba.len() || still.rgba.is_empty() {
        return 0;
    }
    let before = still.solid();
    still.clear_panel(backdrop);
    if still.solid() < before && backdrop_is_pale(backdrop) {
        still.clear_reaching_outside(backdrop);
    }
    still.clear_floor_shadow();
    before - still.solid()
}

fn solid(c: [u8; 3]) -> [u8; 4] {
    [c[0], c[1], c[2], 255]
}

fn is_outline(c: [u8; 4]) -> bool {
    c[3] >= 128 && (u32::from(c[0]) * 3 + u32::from(c[1]) * 6 + u32::from(c[2])) / 10 < OUTLINE_BELOW
}

/// Pixels joined by their sides, and the box round them (its far sides included).
struct Area {
    pixels: Vec<usize>,
    left: usize,
    top: usize,
    right: usize,
    bottom: usize,
}

impl Area {
    fn width(&self) -> usize {
        self.right + 1 - self.left
    }

    fn height(&self) -> usize {
        self.bottom + 1 - self.top
    }
}

/// A still picture having its backdrop taken away.
struct Still<'a> {
    rgba: &'a mut [u8],
    width: usize,
    height: usize,
}

impl<'a> Still<'a> {
    fn new(rgba: &'a mut [u8], width: usize, height: usize) -> Still<'a> {
        Still { rgba, width, height }
    }

    fn at(&self, i: usize) -> [u8; 4] {
        rgba_at(self.rgba, i)
    }

    fn is_clear(&self, i: usize) -> bool {
        self.at(i)[3] < 128
    }

    fn solid(&self) -> usize {
        self.rgba.as_chunks::<4>().0.iter().filter(|p| p[3] >= 128).count()
    }

    fn clear(&mut self, area: &Area) {
        for &i in &area.pixels {
            if let Some(px) = self.rgba.get_mut(i * 4..i * 4 + 4) {
                px.fill(0);
            }
        }
    }

    /// The pixels at `i`'s sides; none for a side on the picture's edge.
    fn beside(&self, i: usize) -> [Option<usize>; 4] {
        let (x, y) = (i % self.width, i / self.width);
        [
            (x > 0).then(|| i - 1),
            (x + 1 < self.width).then(|| i + 1),
            (y > 0).then(|| i - self.width),
            (y + 1 < self.height).then(|| i + self.width),
        ]
    }

    /// Whether `i` is beside a clear pixel or the picture's edge.
    fn at_outside(&self, i: usize) -> bool {
        self.beside(i).into_iter().any(|j| j.is_none_or(|j| self.is_clear(j)))
    }

    /// Whether a corner of `i` touches a clear pixel.
    fn at_outside_corner(&self, i: usize) -> bool {
        let (x, y) = (i % self.width, i / self.width);
        [(0, 0), (2, 0), (0, 2), (2, 2)].into_iter().any(|(dx, dy)| {
            let (nx, ny) = ((x + dx).wrapping_sub(1), (y + dy).wrapping_sub(1));
            nx < self.width && ny < self.height && self.is_clear(ny * self.width + nx)
        })
    }

    /// The areas of solid pixels whose colour `wanted` takes.
    fn areas(&self, wanted: impl Fn([u8; 4]) -> bool) -> Vec<Area> {
        let mut left: Vec<bool> = self.rgba.as_chunks::<4>().0.iter().map(|&px| px[3] >= 128 && wanted(px)).collect();
        let mut areas = Vec::new();
        for start in 0..left.len() {
            if !left.get_mut(start).is_some_and(std::mem::take) {
                continue;
            }
            let (x, y) = (start % self.width, start / self.width);
            let mut area = Area { pixels: vec![start], left: x, top: y, right: x, bottom: y };
            let mut next = 0;
            while let Some(&i) = area.pixels.get(next) {
                next += 1;
                let (x, y) = (i % self.width, i / self.width);
                area.left = area.left.min(x);
                area.right = area.right.max(x);
                area.top = area.top.min(y);
                area.bottom = area.bottom.max(y);
                for j in self.beside(i).into_iter().flatten() {
                    if left.get_mut(j).is_some_and(std::mem::take) {
                        area.pixels.push(j);
                    }
                }
            }
            areas.push(area);
        }
        areas
    }

    /// Whether what is round `area` is mostly outline (or clear, or a rim of the backdrop), not the
    /// character's shading.
    fn ringed_by_outline(&self, area: &Area, backdrop: [u8; 3]) -> bool {
        let inside: std::collections::HashSet<usize> = area.pixels.iter().copied().collect();
        let ring: std::collections::HashSet<usize> = area
            .pixels
            .iter()
            .flat_map(|&i| self.beside(i).into_iter().flatten())
            .filter(|j| !inside.contains(j))
            .collect();
        let not_shading = |c: [u8; 4]| c[3] < 128 || is_outline(c) || apart(c, solid(backdrop)) <= WHITE_WITHIN;
        let dark = ring.iter().filter(|&&j| not_shading(self.at(j))).count();
        dark * 10 >= ring.len() * 6
    }

    /// Whether the solid pixels for which `part` holds are drawn with an outline: most of those
    /// with anything else beside them are dark, or within two pixels of dark (a thin rim of
    /// backdrop often runs round the outline).
    fn is_outlined(&self, part: impl Fn(usize) -> bool) -> bool {
        let part = |i: usize| !self.is_clear(i) && part(i);
        let (mut edge, mut dark) = (0, 0);
        for i in (0..self.width * self.height).filter(|&i| part(i)) {
            if self.beside(i).into_iter().any(|j| j.is_none_or(|j| !part(j))) {
                edge += 1;
                let mut near = std::iter::once(i)
                    .chain(self.beside(i).into_iter().flatten())
                    .chain(self.beside(i).into_iter().flatten().flat_map(|j| self.beside(j).into_iter().flatten()));
                dark += usize::from(near.any(|j| is_outline(self.at(j))));
            }
        }
        dark * 10 >= edge * 6
    }

    /// Clears the backdrop's colour where it reaches the outside; a speck of it, by a corner too.
    fn clear_reaching_outside(&mut self, backdrop: [u8; 3]) {
        for area in self.areas(|c| apart(c, solid(backdrop)) <= WHITE_WITHIN) {
            let speck = area.pixels.len() < 6;
            if area.pixels.iter().any(|&i| self.at_outside(i) || (speck && self.at_outside_corner(i))) {
                self.clear(&area);
            }
        }
    }

    /// Clears a flat panel drawn behind the character: one colour, a good part of the picture,
    /// meeting the outside with no outline, an outlined character standing in front of it with
    /// some of it to either side. Small spots of its colour on the character stay.
    fn clear_panel(&mut self, backdrop: [u8; 3]) {
        let total = self.solid();
        let mut counts = std::collections::HashMap::<[u8; 4], usize>::new();
        for &px in self.rgba.as_chunks::<4>().0.iter().filter(|p| p[3] >= 128 && !is_outline(**p)) {
            *counts.entry(px).or_default() += 1;
        }
        let Some((colour, count)) = counts.into_iter().max_by_key(|&(c, n)| (n, c)) else { return };
        if count * 5 < total {
            return;
        }
        let flat = |c: [u8; 4]| c[3] >= 128 && apart(c, colour) <= FLAT_WITHIN;
        let panel = self.areas(flat);
        let at_outside = panel.iter().flat_map(|a| &a.pixels).filter(|&&i| self.at_outside(i)).count();
        if at_outside * at_outside < 4 * count {
            return;
        }
        let Some(character) = self.areas(|c| !flat(c)).into_iter().max_by_key(|a| a.pixels.len()) else { return };
        let big = || panel.iter().filter(|a| a.pixels.len() * 20 >= count);
        let (Some(left), Some(right), Some(top), Some(bottom)) = (
            big().map(|a| a.left).min(),
            big().map(|a| a.right).max(),
            big().map(|a| a.top).min(),
            big().map(|a| a.bottom).max(),
        ) else {
            return;
        };
        let behind = left < character.left && right > character.right;
        if !behind || character.height() * 10 < (bottom + 1 - top) * 6 {
            return;
        }
        let standing: std::collections::HashSet<usize> = character.pixels.iter().copied().collect();
        if !self.is_outlined(|i| standing.contains(&i)) {
            return;
        }
        let reaching: Vec<bool> = panel.iter().map(|a| a.pixels.iter().any(|&i| self.at_outside(i))).collect();
        for (area, reaches) in panel.iter().zip(reaching) {
            let n = area.pixels.len();
            if n * 20 >= count || (n >= 8 && (reaches || self.ringed_by_outline(area, backdrop))) {
                self.clear(area);
            }
        }
        // specks where the panel's edge was blended with the backdrop
        let blends: Vec<[u8; 4]> = (1..=8_u16)
            .map(|k| {
                let mix = |p: u8, b: u8| ((u16::from(p) * (10 - k) + u16::from(b) * k) / 10) as u8;
                let ([pr, pg, pb, _], [br, bg, bb]) = (colour, backdrop);
                [mix(pr, br), mix(pg, bg), mix(pb, bb), 255]
            })
            .collect();
        for area in self.areas(|c| !flat(c) && blends.iter().any(|&b| apart(c, b) <= FLAT_WITHIN)) {
            if area.pixels.len() < 6 && area.pixels.iter().any(|&i| self.at_outside(i) || self.at_outside_corner(i)) {
                self.clear(&area);
            }
        }
    }

    /// Clears a flat floor shadow: one colour, wide and low, at the feet of an outlined character
    /// and with no outline of its own.
    fn clear_floor_shadow(&mut self) {
        let Some(bottom) = (0..self.width * self.height).rev().find(|&i| !self.is_clear(i)).map(|i| i / self.width)
        else {
            return;
        };
        let top = (0..self.width * self.height).find(|&i| !self.is_clear(i)).map_or(0, |i| i / self.width);
        let (tall, total) = (bottom + 1 - top, self.solid());
        let mut colours: Vec<[u8; 4]> = Vec::new();
        for y in (bottom + 1).saturating_sub(tall / 8 + 1)..=bottom {
            for x in 0..self.width {
                let c = self.at(y * self.width + x);
                if c[3] >= 128 && !is_outline(c) && !colours.contains(&c) {
                    colours.push(c);
                }
            }
        }
        for colour in colours {
            for area in self.areas(|c| apart(c, colour) <= FLAT_WITHIN) {
                let n = area.pixels.len();
                let low = area.width() >= area.height() * 2 && area.top + tall / 5 >= bottom;
                if n < 24 || n * 200 < total || !low {
                    continue;
                }
                let inside: std::collections::HashSet<usize> = area.pixels.iter().copied().collect();
                let edge = area
                    .pixels
                    .iter()
                    .filter(|&&i| self.beside(i).into_iter().any(|j| j.is_none_or(|j| !inside.contains(&j))));
                let (edge, open) = edge.fold((0, 0), |(e, o), &i| (e + 1, o + usize::from(self.at_outside(i))));
                if open * 10 >= edge * 4 && self.is_outlined(|i| !inside.contains(&i)) {
                    self.clear(&area);
                }
            }
        }
    }
}

/// The solid colours of `frame` (straight RGBA) other than those near `backdrop`: what keeps the
/// sprite's own colours from being keyed when there's no palette to go by.
pub fn colours_clear_of(frame: &[u8], backdrop: [u8; 3]) -> Vec<[u8; 3]> {
    let b = [backdrop[0], backdrop[1], backdrop[2], 255];
    colours_of(frame, usize::MAX)
        .unwrap_or_default()
        .into_iter()
        .filter(|c| apart([c[0], c[1], c[2], 255], b) > FAMILY_CLEAR_OF)
        .collect()
}

/// The backdrop colour a frame really came back on, read from the pixels the snapper already
/// cleared (it keeps their colour under a zero alpha): the video model sometimes lets the backdrop
/// drift mid-clip (blue to cyan, orange, yellow…), and pockets of the drifted colour must be
/// keyed with it, not with the colour that was sent. `None` when too little is clear, or the
/// clear pixels kept no colour.
pub fn backdrop_left_in(frame: &[u8]) -> Option<[u8; 3]> {
    let mut buckets = std::collections::HashMap::<[u8; 3], (u32, [u32; 3])>::new();
    let mut clear = 0u32;
    for px in frame.as_chunks::<4>().0 {
        if px[3] >= 128 || px[..3] == [0, 0, 0] {
            continue;
        }
        clear += 1;
        let entry = buckets.entry([px[0] >> 4, px[1] >> 4, px[2] >> 4]).or_insert((0, [0; 3]));
        entry.0 += 1;
        for (sum, &c) in entry.1.iter_mut().zip(&px[..3]) {
            *sum += u32::from(c);
        }
    }
    let (count, sums) = buckets.into_values().max_by_key(|(count, _)| *count)?;
    (count >= 16 && count * 4 >= clear).then(|| sums.map(|s| (s / count) as u8))
}

/// Clears solid areas of `frame` (`width × height`) that touch its edge and lie mostly more than
/// 3 pixels from anything solid in `reference`: a floor or a shadow strip the video model drew,
/// which the sprite never had. Returns how many pixels were cleared.
pub fn clear_strays_at_edge(frame: &mut [u8], reference: &[u8], width: u32, height: u32) -> usize {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || frame.len() != w * h * 4 || reference.len() != frame.len() {
        return 0;
    }
    let solid = |v: &[u8], i: usize| v.get(i * 4 + 3).is_some_and(|&a| a >= 128);
    // the reference's solid pixels, grown by 3
    let mut near = vec![false; w * h];
    for y in 0..h {
        for x in 0..w {
            if solid(reference, y * w + x) {
                for ny in y.saturating_sub(3)..(y + 4).min(h) {
                    for nx in x.saturating_sub(3)..(x + 4).min(w) {
                        if let Some(n) = near.get_mut(ny * w + nx) {
                            *n = true;
                        }
                    }
                }
            }
        }
    }
    let mut seen = vec![false; w * h];
    let mut cleared = 0;
    for start in 0..w * h {
        if seen.get(start).copied().unwrap_or(true) || !solid(frame, start) {
            continue;
        }
        let mut region = vec![start];
        if let Some(s) = seen.get_mut(start) {
            *s = true;
        }
        let mut next = 0;
        while let Some(&i) = region.get(next) {
            next += 1;
            let (x, y) = (i % w, i / w);
            for ny in y.saturating_sub(1)..(y + 2).min(h) {
                for nx in x.saturating_sub(1)..(x + 2).min(w) {
                    let n = ny * w + nx;
                    if !seen.get(n).copied().unwrap_or(true) && solid(frame, n) {
                        if let Some(s) = seen.get_mut(n) {
                            *s = true;
                        }
                        region.push(n);
                    }
                }
            }
        }
        let at_edge = region.iter().any(|&i| i % w == 0 || i / w == 0 || i % w == w - 1 || i / w == h - 1);
        let strays = region.iter().filter(|&&i| !near.get(i).copied().unwrap_or(false)).count();
        if at_edge && strays * 2 > region.len() {
            for &i in &region {
                if let Some(px) = frame.get_mut(i * 4..i * 4 + 4) {
                    px.copy_from_slice(&[0; 4]);
                }
            }
            cleared += region.len();
        }
    }
    cleared
}

/// Mends small gaps in `frame` against the sprite: a clear pixel that `first` and `last` (the same
/// picture for a loop) both have solid and alike, at least 7 of whose 8 neighbours match `first`,
/// gets `first`'s pixel back (a thin line the snapping broke, a speck lost from a still part).
/// Returns how many were mended.
pub fn mend(frame: &mut [u8], first: &[u8], last: &[u8], width: u32, height: u32) -> usize {
    let (w, h) = (width as usize, height as usize);
    if w < 3 || h < 3 || frame.len() != w * h * 4 || first.len() != frame.len() || last.len() != frame.len() {
        return 0;
    }
    let src = frame.to_vec();
    let alike = |a: [u8; 4], b: [u8; 4]| (a[3] >= 128) == (b[3] >= 128) && (a[3] < 128 || apart(a, b) < STEADY_WITHIN);
    let mut mended = 0;
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = y * w + x;
            let (f, r) = (rgba_at(&src, i), rgba_at(first, i));
            if f[3] >= 128 || r[3] < 128 || !alike(r, rgba_at(last, i)) {
                continue;
            }
            let matching = (y - 1..=y + 1)
                .flat_map(|ny| (x - 1..=x + 1).map(move |nx| ny * w + nx))
                .filter(|&n| n != i && alike(rgba_at(&src, n), rgba_at(first, n)))
                .count();
            if matching >= 7
                && let Some(px) = frame.get_mut(i * 4..i * 4 + 4)
            {
                px.copy_from_slice(&[r[0], r[1], r[2], 255]);
                mended += 1;
            }
        }
    }
    mended
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palettes_read_hex_codes_as_lospec_gives_them() {
        assert_eq!(parse_palette("#1a1c2c\n#5d275d, b13e53 ef7d57"), vec![0x1A1C2C, 0x5D275D, 0xB13E53, 0xEF7D57]);
        assert_eq!(parse_palette("#abc #ABC"), vec![0xAABBCC], "short codes, each once");
        assert_eq!(parse_palette("FF1a2b3c ;paint.net"), vec![0x1A2B3C]);
        assert_eq!(parse_palette("not a colour 12345 #12"), Vec::<u32>::new());
        assert_eq!(tidy_palette(&[0xFF_000000 | 0x123456, 0x123456, 0xABCDEF]), vec![0x123456, 0xABCDEF]);
    }

    #[test]
    fn the_pencil_is_one_to_eight_pixels() {
        assert_eq!(pencil_width(0.0), 1);
        assert_eq!(pencil_width(1.0), 8);
        assert_eq!(pencil_width(f32::NAN), 1);
        assert_eq!(footprint(1), vec![(0, 0)]);
        assert_eq!(footprint(2), vec![(0, 0), (1, 0), (0, 1), (1, 1)]);
        // three across: a plus, its corners outside the disc
        assert_eq!(footprint(3).len(), 5);
        assert!(footprint(3).contains(&(-1, 0)) && !footprint(3).contains(&(-1, -1)));
        // a disc, as wide as it says
        let five = footprint(5);
        assert_eq!(five.iter().map(|p| p.0).min(), Some(-2));
        assert_eq!(five.iter().map(|p| p.0).max(), Some(2));
    }

    #[test]
    fn lines_have_a_pixel_a_step() {
        assert_eq!(line((0, 0), (3, 0)), vec![(0, 0), (1, 0), (2, 0), (3, 0)]);
        assert_eq!(line((0, 0), (2, 2)), vec![(0, 0), (1, 1), (2, 2)]);
        assert_eq!(line((3, 1), (0, 0)).len(), 4);
        assert_eq!(line((5, 5), (5, 5)), vec![(5, 5)]);
    }

    #[test]
    fn pixel_perfect_takes_out_l_corners() {
        let mut p = Perfect::default();
        assert_eq!(p.add((0, 0)), (true, None));
        assert_eq!(p.add((1, 0)), (true, None));
        // right then down: the corner pixel (1, 0) goes, the line steps diagonally
        assert_eq!(p.add((1, 1)), (true, Some((1, 0))));
        assert_eq!(p.add((1, 1)), (false, None), "the same pixel again");
        // straight on: nothing taken out
        let mut q = Perfect::default();
        for x in 0..4 {
            assert_eq!(q.add((x, 0)).1, None);
        }
    }

    #[test]
    fn a_stroke_sets_each_pixel_once() {
        let clear = vec![0u8; 4 * 4 * 4];
        let mut s = Stroke::new(4, 4, clear, Ink::Paint([1.0, 0.0, 0.0], 0.5), false, None).unwrap();
        s.set((1, 1));
        s.set((1, 1));
        let (rect, part) = s.take_changed().unwrap();
        assert_eq!(rect, [1, 1, 2, 2]);
        // half red over clear, once: not built up by going over it again
        assert_eq!(part, vec![128, 0, 0, 128]);
        assert!(s.take_changed().is_none());
        // off the canvas: nothing
        s.set((-1, 0));
        s.set((4, 0));
        assert!(s.take_changed().is_none());
        // taken back out, as it was
        s.unset((1, 1));
        assert_eq!(s.take_changed().unwrap().1, vec![0, 0, 0, 0]);
        assert!(!s.any());
    }

    #[test]
    fn a_fill_that_isnt_contiguous_takes_every_pixel_of_the_colour() {
        let (red, blue) = ([255u8, 0, 0, 255], [0u8, 0, 255, 255]);
        let pixels = [red, blue, red].concat();
        let flood = crate::fill::Flood::new(3, 1, &pixels, (0, 0)).unwrap();
        // joined: the blue between stops it
        assert_eq!(flood.mask(0.0).data, vec![255, 0, 0]);
        assert_eq!(flood.everywhere(0.0).data, vec![255, 0, 255]);
    }

    #[test]
    fn masks_harden_at_half_and_strokes_reset() {
        let mut m = vec![0, 127, 128, 255];
        harden(&mut m);
        assert_eq!(m, vec![0, 0, 255, 255]);
        let mut s = Stroke::new(3, 1, vec![0; 12], Ink::Paint([1.0; 3], 1.0), false, None).unwrap();
        s.set((0, 0));
        s.set((2, 0));
        let _ = s.take_changed();
        s.reset();
        let (rect, part) = s.take_changed().unwrap();
        assert_eq!(rect, [0, 0, 3, 1]);
        assert_eq!(part, vec![0; 12]);
        assert!(!s.any());
    }

    #[test]
    fn a_stroke_keeps_to_the_selection_and_the_alpha_lock() {
        let grey = [100u8, 100, 100, 255].repeat(4);
        let mask = vec![255, 0, 255, 100];
        let mut s = Stroke::new(2, 2, grey.clone(), Ink::Paint([1.0, 1.0, 1.0], 1.0), false, Some(mask)).unwrap();
        for p in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            s.set(p);
        }
        // only the selected pixels, (0, 0) and (0, 1), changed; (1, 0) isn't selected and (1, 1)
        // less than half
        let (rect, part) = s.take_changed().unwrap();
        assert_eq!(rect, [0, 0, 1, 2]);
        assert_eq!(part, [255u8, 255, 255, 255].repeat(2));
        // alpha locked over half-clear: the colour changes, the coverage doesn't
        let half = vec![50u8, 50, 50, 128];
        let mut locked = Stroke::new(1, 1, half.clone(), Ink::Paint([1.0, 0.0, 0.0], 1.0), true, None).unwrap();
        locked.set((0, 0));
        assert_eq!(locked.take_changed().unwrap().1, vec![128, 0, 0, 128]);
        let mut erased = Stroke::new(1, 1, half.clone(), Ink::Erase(1.0), false, None).unwrap();
        erased.set((0, 0));
        assert_eq!(erased.take_changed().unwrap().1, vec![0, 0, 0, 0]);
        let mut kept = Stroke::new(1, 1, half.clone(), Ink::Erase(1.0), true, None).unwrap();
        kept.set((0, 0));
        assert_eq!(kept.take_changed().unwrap().1, half, "alpha locked: nothing erased");
    }

    #[test]
    fn scaling_up_makes_each_pixel_a_square() {
        let red = [255, 0, 0, 255];
        let clear = [0, 0, 0, 0];
        let picture = [red, clear].concat();
        let out = scaled_up(&picture, 2, 1, 3).unwrap();
        assert_eq!(out.len(), 6 * 3 * 4);
        for y in 0..3 {
            for x in 0..6 {
                let px = &out[(y * 6 + x) * 4..(y * 6 + x) * 4 + 4];
                assert_eq!(px, if x < 3 { &red } else { &clear }, "at {x}, {y}");
            }
        }
        assert_eq!(scaled_up(&picture, 2, 1, 1).unwrap(), picture);
        assert_eq!(scaled_up(&picture, 3, 1, 2), None, "the wrong size");
    }

    #[test]
    fn a_picture_s_colours_are_its_solid_pixels_and_too_many_are_none() {
        let rgba = [10, 20, 30, 255, 10, 20, 30, 255, 1, 2, 3, 0, 200, 0, 0, 128];
        assert_eq!(colours_of(&rgba, 8), Some(vec![[10, 20, 30], [200, 0, 0]]));
        assert_eq!(colours_of(&rgba, 1), None);
        assert_eq!(colours_of(&[0, 0, 0, 0], 8), None);
    }

    #[test]
    fn snapping_puts_each_pixel_on_the_nearest_colour_solid_or_clear() {
        let colours = [[0, 0, 0], [250, 120, 40]];
        let mut rgba = [240, 130, 50, 200, 20, 10, 5, 255, 240, 130, 50, 100];
        snap_to(&mut rgba, &colours);
        assert_eq!(rgba, [250, 120, 40, 255, 0, 0, 0, 255, 0, 0, 0, 0]);
        let mut same = [9, 9, 9, 255];
        snap_to(&mut same, &[]);
        assert_eq!(same, [9, 9, 9, 255]);
    }

    #[test]
    fn a_frame_keeps_the_reference_where_it_barely_changed_and_its_own_where_it_moved() {
        // a 5 × 1 row: the reference grey, the frame a shade off on the left, red on the right
        let grey = [100u8, 100, 100, 255];
        let reference: Vec<u8> = grey.repeat(5);
        let mut frame: Vec<u8> =
            [[104, 98, 101, 255], [104, 98, 101, 255], [104, 98, 101, 255], [220, 0, 0, 255], [220, 0, 0, 255]]
                .concat();
        assert_eq!(steady(&mut frame, &reference, 5, 1), 2);
        assert_eq!(&frame[..8], &[grey, grey].concat()[..]);
        // the third pixel is next to the red: it keeps its own
        assert_eq!(&frame[8..12], &[104, 98, 101, 255]);
        assert_eq!(&frame[12..], &[[220, 0, 0, 255], [220, 0, 0, 255]].concat()[..]);
        // clear stays clear; a size mismatch changes nothing
        let mut clear = [0u8; 4];
        assert_eq!(steady(&mut clear, &[5, 5, 5, 0], 1, 1), 1);
        assert_eq!(clear, [0; 4]);
        assert_eq!(steady(&mut clear, &[0; 8], 2, 1), 0);
    }

    #[test]
    fn steady_between_keeps_shared_still_pixels_and_leaves_moving_ones() {
        // 5 × 1: left two pixels are grey in both first and last; right two move to blue in last
        let grey = [100u8, 100, 100, 255];
        let blue = [0u8, 80, 220, 255];
        let first: Vec<u8> = grey.repeat(5);
        let last: Vec<u8> = [grey, grey, grey, blue, blue].concat();
        let off = [104u8, 98, 101, 255];
        let mut frame: Vec<u8> = off.repeat(5);
        // only pixels 0 and 1 have a still 3×3 neighbourhood across first and last
        assert_eq!(steady_between(&mut frame, &first, &last, 5, 1), 2);
        assert_eq!(&frame[..8], &[grey, grey].concat()[..]);
        assert_eq!(&frame[8..], &[off, off, off].concat()[..]);
    }

    #[test]
    fn backdrop_colour_stays_white_until_white_is_used_then_takes_the_key_colour_furthest_off() {
        let orange = [230u8, 120, 40, 255];
        let white = [255u8, 255, 255, 255];
        let clear = [255u8, 255, 255, 0];
        // non-white sprite (plus transparent white pixels ignored): keeps white
        let f_orange = [orange, clear].concat();
        assert_eq!(backdrop_colour(&[&f_orange], &[]), [255, 255, 255]);
        // palette containing white turns white away even if the frame has no white
        assert_ne!(backdrop_colour(&[&f_orange], &[[250, 250, 250]]), [255, 255, 255]);
        // a green sprite with white (the goblin): not the green it would pass on, but the key
        // colour furthest from all its colours
        let olive = [150u8, 170, 60, 255];
        let dark = [60u8, 70, 30, 255];
        let goblin = [white, olive, dark, orange].concat();
        let picked = backdrop_colour(&[&goblin], &[]);
        assert_ne!(picked, [0, 255, 0]);
        let nearest = |c: [u8; 3]| {
            [white, olive, dark, orange].iter().map(|p| rgb_dist_sq(c, [p[0], p[1], p[2]])).min().unwrap_or(0)
        };
        assert!(KEY_BACKDROPS.iter().all(|&c| nearest(c) <= nearest(picked)));
    }

    #[test]
    fn a_character_drawn_bigger_is_put_back_at_the_reference_s_size_standing_where_it_stood() {
        let (w, h) = (32u32, 32u32);
        let block = |x0: usize, y0: usize, side: usize| {
            let mut px = vec![0u8; 32 * 32 * 4];
            for y in y0..y0 + side {
                for x in x0..x0 + side {
                    px[(y * 32 + x) * 4..(y * 32 + x) * 4 + 4].copy_from_slice(&[200, 40, 40, 255]);
                }
            }
            px
        };
        // the reference: 8 x 8 standing on row 28 around x 12; the new picture: 16 x 16 elsewhere
        let reference = block(8, 20, 8);
        let mut frame = block(14, 2, 16);
        let scale = match_size(&mut frame, &reference, w, h).unwrap();
        assert!((scale - 0.5).abs() < 0.01, "{scale}");
        let solid: Vec<(usize, usize)> =
            (0..32 * 32).filter(|i| frame[i * 4 + 3] == 255).map(|i| (i % 32, i / 32)).collect();
        assert_eq!(solid.len(), 64, "the same size as the reference");
        assert_eq!(solid.iter().map(|p| p.1).max(), Some(27), "standing on the same row");
        assert_eq!(solid.iter().map(|p| p.0).min(), Some(8));
        assert!(frame.as_chunks::<4>().0.iter().all(|p| p[3] == 0 || *p == [200, 40, 40, 255]), "whole colours");
    }

    #[test]
    fn the_backdrop_picked_has_a_word_for_the_prompt() {
        // a green goblin gets a backdrop far from green, named so the model can be asked for it
        let goblin: Vec<u8> = [[60, 160, 40, 255], [250, 250, 240, 255]].concat().repeat(8);
        let bg = backdrop_colour(&[&goblin], &[]);
        assert_ne!(backdrop_word(bg), "green");
        assert_ne!(backdrop_word(bg), "plain");
        assert_eq!(backdrop_word([255, 255, 255]), "white");
    }

    #[test]
    fn a_drifted_backdrop_is_read_from_what_the_snapper_cleared() {
        // 40 cleared pixels that kept the drifted orange, 10 that kept nothing, 30 solid
        let mut frame = Vec::new();
        for i in 0..40u8 {
            frame.extend_from_slice(&[250, 90 + i % 3, 4, 0]);
        }
        frame.extend_from_slice(&[0; 40]);
        for _ in 0..30 {
            frame.extend_from_slice(&[120, 150, 60, 255]);
        }
        assert_eq!(backdrop_left_in(&frame), Some([250, 90, 4]));
        // nothing kept its colour: no answer
        assert_eq!(backdrop_left_in(&[0; 400]), None);
        // the orange pocket the snapper left solid goes; the goblin's green stays
        let mut pocket = vec![251, 92, 5, 255, 120, 150, 60, 255];
        key_backdrop(&mut pocket, [250, 90, 4], &[[120, 150, 60], [90, 50, 30]]);
        assert_eq!(pocket, [0, 0, 0, 0, 120, 150, 60, 255]);
    }

    #[test]
    fn the_backdrop_s_family_goes_pockets_and_shadows_too_and_the_sprite_s_colours_stay() {
        let colours = [[150u8, 170, 60], [60, 70, 30], [255, 255, 255]];
        let magenta = [255u8, 0, 255];
        // a pocket of backdrop, its shadow, a pale blend, then the sprite's own colours
        let mut frame = [
            [255u8, 0, 255, 255],
            [110, 0, 110, 255],
            [255, 150, 255, 255],
            [150, 170, 60, 255],
            [60, 70, 30, 255],
            [255, 255, 255, 255],
            [148, 168, 64, 255],
        ]
        .concat();
        assert_eq!(key_backdrop(&mut frame, magenta, &colours), 3);
        let solid: Vec<bool> = frame.as_chunks::<4>().0.iter().map(|p| p[3] >= 128).collect();
        assert_eq!(solid, [false, false, false, true, true, true, true]);
    }

    /// A character in outline, 20 × 36 at (22, 14) of 64 × 64, on `ground`: a white dress with grey
    /// shading at its edges, and two legs with a closed gap between them.
    fn in_a_white_dress(ground: impl Fn(usize, usize) -> [u8; 4]) -> Vec<u8> {
        let (line, skin, shade, white) =
            ([10, 8, 12, 255], [180, 100, 80, 255], [190, 200, 225, 255], [255, 255, 255, 255]);
        let mut px: Vec<[u8; 4]> = (0..64 * 64).map(|i| ground(i % 64, i / 64)).collect();
        for y in 14..50 {
            for x in 22..42 {
                let edge = x == 22 || x == 41 || y == 14 || y == 49;
                let gap = (30..34).contains(&x) && (38..47).contains(&y);
                let gap_line = (29..35).contains(&x) && (37..48).contains(&y);
                px[y * 64 + x] = match () {
                    () if edge => line,
                    () if gap => ground(x, y),
                    () if gap_line => line,
                    () if y >= 36 || y < 18 => skin,
                    () if x < 25 || x > 38 || y == 18 || y == 35 => shade,
                    () => white,
                };
            }
        }
        px.concat()
    }

    fn solid_at(rgba: &[u8], x: usize, y: usize) -> bool {
        rgba[(y * 64 + x) * 4 + 3] >= 128
    }

    #[test]
    fn a_white_backdrop_goes_from_between_the_legs_and_a_white_dress_stays() {
        let mut frame = in_a_white_dress(|_, _| [255; 4]);
        // the white of an eye, in its outline
        for (x, y, c) in [
            (27, 15, 10),
            (28, 15, 10),
            (26, 16, 10),
            (29, 16, 10),
            (27, 17, 10),
            (28, 17, 10),
            (27, 16, 255),
            (28, 16, 255),
        ] {
            frame[(y * 64 + x) * 4..][..3].fill(c);
        }
        let keep = colours_clear_of(&frame, [255; 3]);
        key_still(&mut frame, [255; 3], &keep, 64, 64);
        assert!(solid_at(&frame, 31, 25), "the dress stays");
        assert!(solid_at(&frame, 27, 16) && solid_at(&frame, 28, 16), "the white of the eye stays");
        assert!(!solid_at(&frame, 31, 42), "the gap between the legs goes");
        assert!(!solid_at(&frame, 2, 2), "the outside goes");
    }

    #[test]
    fn a_panel_and_a_floor_shadow_drawn_behind_a_character_go() {
        let green = [173, 247, 124, 255];
        let ground = |x: usize, y: usize| match () {
            () if (8..56).contains(&x) && (6..46).contains(&y) => green,
            () if (18..48).contains(&x) && (47..53).contains(&y) => [206, 216, 252, 255],
            () => [255; 4],
        };
        let mut frame = in_a_white_dress(ground);
        frame[(24 * 64 + 31) * 4..][..4].copy_from_slice(&green); // a badge of the panel's colour
        let keep = colours_clear_of(&frame, [255; 3]);
        key_still(&mut frame, [255; 3], &keep, 64, 64);
        assert!(!solid_at(&frame, 10, 20) && !solid_at(&frame, 50, 20), "the panel goes");
        assert!(!solid_at(&frame, 31, 42), "and between the legs");
        assert!(!solid_at(&frame, 45, 50), "the shadow goes");
        assert!(solid_at(&frame, 31, 25) && solid_at(&frame, 31, 24), "the dress and its badge stay");
        assert_eq!(frame.as_chunks::<4>().0.iter().filter(|p| p[3] >= 128).count(), 20 * 36 - 4 * 9);
    }

    #[test]
    fn a_one_coloured_sprite_isn_t_taken_for_a_panel() {
        // a flat blob with no outline and a small face, then a wide flat body with dark clothes on it
        for face in [(30..34, 28..30), (24..40, 14..50)] {
            let mut frame: Vec<u8> = (0..64 * 64)
                .flat_map(|i| {
                    let (x, y) = (i % 64, i / 64);
                    match () {
                        () if face.0.contains(&x) && face.1.contains(&y) => [120, 70, 60, 255],
                        () if (14..50).contains(&x) && (12..52).contains(&y) => [90, 200, 120, 255],
                        () => [255; 4],
                    }
                })
                .collect();
            let keep = colours_clear_of(&frame, [255; 3]);
            key_still(&mut frame, [255; 3], &keep, 64, 64);
            assert_eq!(frame.as_chunks::<4>().0.iter().filter(|p| p[3] >= 128).count(), 36 * 40);
        }
    }

    #[test]
    fn a_key_coloured_backdrop_still_goes_wherever_it_is() {
        let mut frame = in_a_white_dress(|_, _| [255, 0, 255, 255]);
        let keep = colours_clear_of(&frame, [255, 0, 255]);
        key_still(&mut frame, [255, 0, 255], &keep, 64, 64);
        assert!(solid_at(&frame, 31, 25) && !solid_at(&frame, 31, 42) && !solid_at(&frame, 2, 2));
    }

    #[test]
    fn a_floor_stuck_to_the_edge_goes_and_a_limb_reaching_it_stays() {
        let (w, h) = (12_usize, 12_usize);
        let mut reference = vec![0u8; w * h * 4];
        let mut frame = vec![0u8; w * h * 4];
        let put = |v: &mut [u8], x: usize, y: usize| {
            if let Some(p) = v.get_mut((y * w + x) * 4..(y * w + x) * 4 + 4) {
                p.copy_from_slice(&[90, 60, 30, 255]);
            }
        };
        // the sprite: a block in the middle reaching down to the bottom edge (a leg)
        for y in 3..12 {
            for x in 5..7 {
                put(&mut reference, x, y);
                put(&mut frame, x, y);
            }
        }
        // the frame adds a floor strip along the bottom-left, away from the sprite
        for x in 0..2 {
            for y in 10..12 {
                put(&mut frame, x, y);
            }
        }
        assert_eq!(clear_strays_at_edge(&mut frame, &reference, 12, 12), 4);
        assert_eq!(frame.as_chunks::<4>().0.iter().filter(|p| p[3] >= 128).count(), 18, "the leg stays");
    }

    #[test]
    fn a_gap_in_a_still_line_is_mended_and_a_moved_part_is_left() {
        let (w, h) = (5_usize, 5_usize);
        let ink = [20u8, 20, 30, 255];
        let mut first = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                if let Some(p) = first.get_mut((y * w + x) * 4..(y * w + x) * 4 + 4) {
                    p.copy_from_slice(&ink);
                }
            }
        }
        let mut frame = first.clone();
        // one pixel lost in the middle: mended
        if let Some(p) = frame.get_mut((2 * w + 2) * 4..(2 * w + 2) * 4 + 4) {
            p.copy_from_slice(&[0; 4]);
        }
        assert_eq!(mend(&mut frame, &first, &first, 5, 5), 1);
        assert_eq!(frame, first);
        // a whole column gone (a part that moved away): not put back
        for y in 0..h {
            if let Some(p) = frame.get_mut((y * w + 2) * 4..(y * w + 2) * 4 + 4) {
                p.copy_from_slice(&[0; 4]);
            }
        }
        assert_eq!(mend(&mut frame, &first, &first, 5, 5), 0);
    }

    #[test]
    fn align_to_slides_back_a_one_pixel_pop() {
        let (w, h) = (8, 8);
        let mut reference = vec![0u8; w * h * 4];
        let mut shifted = vec![0u8; w * h * 4];
        for y in 2..6 {
            for x in 3..6 {
                reference[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[80, 180, 60, 255]);
                // frame popped 1 px left (x - 1)
                shifted[(y * w + (x - 1)) * 4..(y * w + (x - 1)) * 4 + 4].copy_from_slice(&[80, 180, 60, 255]);
            }
        }
        let delta = align_to(&mut shifted, &reference, w as u32, h as u32);
        assert_eq!(delta, (1, 0));
        assert_eq!(shifted, reference);
    }

    #[test]
    fn steady_wobble_locks_shifted_body_and_keeps_new_effect() {
        let (w, h) = (12, 12);
        let mut reference = vec![0u8; w * h * 4];
        for y in 2..10 {
            for x in 2..10 {
                reference[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[60, 160, 50, 255]);
            }
        }
        // bottom half shifted 1 px down, plus a bright white 3×3 flash in the middle
        let mut frame = reference.clone();
        for y in (6..11).rev() {
            for x in 2..10 {
                let src = ((y - 1) * w + x) * 4;
                let dst = (y * w + x) * 4;
                let px = [reference[src], reference[src + 1], reference[src + 2], reference[src + 3]];
                frame[dst..dst + 4].copy_from_slice(&px);
            }
        }
        for y in 3..6 {
            for x in 4..7 {
                frame[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        steady_wobble(&mut frame, &reference, &reference, w as u32, h as u32);
        // the shifted bottom edge (y=10) snapped back to clear, while the white flash center survived
        assert_eq!(&frame[(10 * w + 5) * 4..(10 * w + 5) * 4 + 4], &[0, 0, 0, 0]);
        assert_eq!(&frame[(4 * w + 5) * 4..(4 * w + 5) * 4 + 4], &[255, 255, 255, 255]);
    }
}
