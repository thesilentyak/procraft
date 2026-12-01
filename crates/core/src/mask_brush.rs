//! Mask, the selection tool's fifth way: what would paint paints the selection instead, with a
//! round soft brush (whole pixels on a pixel art canvas), shown as a see-through red over what the
//! AI may change (docs/generation/12-mask-design.md).

use procraft_engine::geom::Vec2;
use procraft_engine::selection::Mask;

use crate::{CanvasSession, SelectionJoin, State};

/// The smallest and largest brush, as shares of the canvas's shorter side.
const SMALLEST: f32 = 0.01;
const LARGEST: f32 = 0.40;
/// The size slider's starting place: about 8 % of the shorter side.
pub const STARTING_SIZE: f32 = 0.43;
/// Solid out to this share of the radius, then fading to nothing at its edge.
const SOLID: f32 = 0.6;
/// Dabs this far apart, as a share of the radius.
const SPACING: f32 = 0.25;
/// A mask shows as this red (sRGB) over what is painted, at this opacity.
pub(crate) const MASK_RED: [f32; 3] = [235.0 / 255.0, 48.0 / 255.0, 48.0 / 255.0];
pub(crate) const MASK_OPACITY: f32 = 0.45;

/// A mask stroke under way, and the brush's size.
pub(crate) struct MaskStroke {
    /// The selection tool is on Mask: the size slider is the mask brush's.
    pub(crate) on: bool,
    /// The size slider (0..1).
    size: f32,
    /// While a stroke goes: the selection before it, and the last place a dab was laid (canvas
    /// pixels).
    before: Option<Option<Mask>>,
    last: Option<Vec2>,
}

impl Default for MaskStroke {
    fn default() -> MaskStroke {
        MaskStroke { on: false, size: STARTING_SIZE, before: None, last: None }
    }
}

impl MaskStroke {
    pub(crate) fn size(&self) -> f32 {
        self.size
    }

    pub(crate) fn set_size(&mut self, size: f32) {
        self.size = size.clamp(0.0, 1.0);
    }
}

/// The brush's radius (canvas pixels) on a canvas `width × height` at size slider `size` (0..1),
/// which climbs slowly at first, so small sizes are easy to pick.
fn radius(size: f32, width: u32, height: u32) -> f32 {
    let share = SMALLEST + (LARGEST - SMALLEST) * size.clamp(0.0, 1.0).powi(2);
    (share * width.min(height) as f32 / 2.0).max(0.5)
}

/// Lays a dab of radius `radius` at `at` (canvas pixels) into `mask`: soft-edged, or the whole
/// pixels whose centres it covers when `hard`; adding (the most of it and what's there), or
/// taking away when `erase` (so erasing along a painted line clears all of it).
pub(crate) fn dab(mask: &mut Mask, at: Vec2, radius: f32, hard: bool, erase: bool) {
    let (w, h) = (mask.width as i64, mask.height as i64);
    let x0 = ((at.x - radius).floor() as i64).max(0);
    let x1 = ((at.x + radius).ceil() as i64).min(w);
    let y0 = ((at.y - radius).floor() as i64).max(0);
    let y1 = ((at.y + radius).ceil() as i64).min(h);
    for y in y0..y1 {
        for x in x0..x1 {
            let d = ((x as f32 + 0.5 - at.x).powi(2) + (y as f32 + 0.5 - at.y).powi(2)).sqrt() / radius;
            let amount = if hard {
                if d <= 1.0 { 1.0 } else { 0.0 }
            } else if d <= SOLID {
                1.0
            } else {
                let t = ((1.0 - d) / (1.0 - SOLID)).clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            };
            if amount <= 0.0 {
                continue;
            }
            let value = (amount * 255.0).round() as u8;
            let Some(px) = mask.data.get_mut((y * w + x) as usize) else { continue };
            *px = if erase { px.saturating_sub(value) } else { (*px).max(value) };
        }
    }
}

/// Dabs from `from` to `to` (canvas pixels), a quarter radius apart, `to` included; returns
/// where the last one went.
fn line(mask: &mut Mask, from: Vec2, to: Vec2, radius: f32, hard: bool, erase: bool) -> Vec2 {
    let step = (radius * SPACING).max(0.5);
    let length = ((to.x - from.x).powi(2) + (to.y - from.y).powi(2)).sqrt();
    let count = (length / step).floor() as u32;
    let mut last = from;
    for i in 1..=count {
        let t = (i as f32 * step) / length.max(1e-6);
        last = Vec2::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
        dab(mask, last, radius, hard, erase);
    }
    last
}

impl State {
    /// Whether the side bar's size is the Mask brush's: with Mask chosen, or painting a puppet's
    /// part.
    pub(crate) fn mask_sized(&self) -> bool {
        self.mask_stroke.on || self.puppet_picks()
    }

    /// The Mask brush's radius now (canvas pixels).
    pub(crate) fn mask_stroke_radius(&self) -> f32 {
        radius(self.mask_stroke.size, self.doc.width(), self.doc.height())
    }

    /// The mask brush across, canvas pixels.
    pub(crate) fn mask_diameter(&self) -> f32 {
        radius(self.mask_stroke.size, self.doc.width(), self.doc.height()) * 2.0
    }

    /// A mask stroke goes on to window point `at` (beginning at `start` if none is under way).
    fn mask_stroke_to(&mut self, start: (f32, f32), at: (f32, f32), erase: bool) {
        if self.scene_shown() {
            return;
        }
        let (w, h) = (self.doc.width(), self.doc.height());
        let r = radius(self.mask_stroke.size, w, h);
        let hard = self.doc.pixel_art;
        let Some(to) = self.window_to_canvas(at.0, at.1) else { return };
        if self.mask_stroke.before.is_none() {
            let Some(first) = self.window_to_canvas(start.0, start.1) else { return };
            self.feather_base = None;
            self.mask_stroke.before = Some(self.selection.clone());
            let mask = self.selection.get_or_insert_with(|| Mask::empty(w, h));
            dab(mask, first, r, hard, erase);
            self.mask_stroke.last = Some(first);
        }
        let from = self.mask_stroke.last.unwrap_or(to);
        let mask = self.selection.get_or_insert_with(|| Mask::empty(w, h));
        self.mask_stroke.last = Some(line(mask, from, to, r, hard, erase));
        self.show_mask_stroke();
    }

    /// The selection as the stroke has it so far, on the GPU (kept even while empty).
    fn show_mask_stroke(&mut self) {
        let mask = self.selection.as_ref().map(|m| m.data.as_slice());
        if let (Some(canvas), Some(gpu)) = (self.canvas.as_mut(), self.gpu.as_ref()) {
            canvas.set_selection(gpu, mask.filter(|m| m.iter().any(|&v| v > 0)));
        }
    }

    /// The mask stroke ends: one undo step, "Mask".
    fn mask_stroke_end(&mut self, at: (f32, f32), erase: bool) {
        if let Some(to) = self.window_to_canvas(at.0, at.1)
            && let Some(from) = self.mask_stroke.last
        {
            let (w, h) = (self.doc.width(), self.doc.height());
            let r = radius(self.mask_stroke.size, w, h);
            let hard = self.doc.pixel_art;
            if let Some(mask) = self.selection.as_mut() {
                line(mask, from, to, r, hard, erase);
                dab(mask, to, r, hard, erase);
            }
        }
        self.mask_stroke.last = None;
        let Some(before) = self.mask_stroke.before.take() else { return };
        self.record_selection(before, "Mask");
        self.show_selection();
    }

    /// The mask stroke is taken back with its touch.
    fn mask_stroke_cancel(&mut self) {
        self.mask_stroke.last = None;
        if let Some(before) = self.mask_stroke.before.take() {
            self.selection = before;
            self.show_selection();
        }
    }
}

impl CanvasSession {
    /// The selection tool's Mask touch: a stroke from `start` to `at` (window points), ended when
    /// `done`; `join` Remove erases.
    pub(crate) fn mask_step(&self, start: (f32, f32), at: (f32, f32), join: SelectionJoin, done: bool) {
        let erase = join == SelectionJoin::Remove;
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if done {
            if st.mask_stroke.before.is_none() {
                st.mask_stroke_to(start, start, erase);
            }
            st.mask_stroke_end(at, erase);
        } else {
            st.mask_stroke_to(start, at, erase);
        }
        self.shared.frame(st);
    }

    /// The Mask touch was taken back.
    pub(crate) fn mask_cancel(&self) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.mask_stroke_cancel();
        self.shared.frame(st);
    }
}

#[uniffi::export]
impl CanvasSession {
    /// Sets the Mask brush's size from its slider (0..1): from 1 % to 40 % of the canvas's
    /// shorter side across.
    pub fn set_mask_size(&self, size: f32) {
        self.shared.lock().mask_stroke.set_size(size);
    }

    /// The Mask brush's size slider (0..1).
    pub fn mask_size(&self) -> f32 {
        self.shared.lock().mask_stroke.size
    }

    /// The Mask brush across, canvas pixels.
    pub fn mask_diameter(&self) -> f32 {
        self.shared.lock().mask_diameter()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;

    #[test]
    fn a_dab_is_solid_in_the_middle_and_fades_at_its_edge() {
        let mut mask = Mask::empty(41, 41);
        dab(&mut mask, Vec2::new(20.5, 20.5), 20.0, false, false);
        assert_eq!(mask.data[20 * 41 + 20], 255, "the middle");
        assert_eq!(mask.data[20 * 41 + 30], 255, "half way out");
        let near_edge = mask.data[20 * 41 + 38];
        assert!(near_edge > 0 && near_edge < 128, "fading near the edge: {near_edge}");
        assert_eq!(mask.data[0], 0, "a corner, outside");
    }

    #[test]
    fn a_pixel_art_dab_is_whole_pixels() {
        let mut mask = Mask::empty(16, 16);
        dab(&mut mask, Vec2::new(8.0, 8.0), 3.0, true, false);
        assert!(mask.data.iter().all(|&v| v == 0 || v == 255));
        assert!(mask.data.iter().filter(|&&v| v == 255).count() > 20);
    }

    #[test]
    fn painting_then_erasing_the_same_leaves_nothing() {
        let mut mask = Mask::empty(64, 64);
        line(&mut mask, Vec2::new(10.0, 10.0), Vec2::new(50.0, 40.0), 6.0, false, false);
        assert!(mask.data.contains(&255));
        line(&mut mask, Vec2::new(10.0, 10.0), Vec2::new(50.0, 40.0), 6.0, false, true);
        assert!(mask.data.iter().all(|&v| v == 0));
    }

    #[test]
    fn the_size_slider_runs_from_a_hundredth_to_two_fifths() {
        assert!((radius(0.0, 1000, 2000) - 5.0).abs() < 1e-3);
        assert!((radius(1.0, 1000, 2000) - 200.0).abs() < 1e-3);
        let start = radius(STARTING_SIZE, 1000, 1000) * 2.0 / 1000.0;
        assert!((start - 0.08).abs() < 0.01, "starts at about 8 %: {start}");
    }
}

#[cfg(test)]
mod session_tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use crate::tests::{sample, session};
    use crate::touch::{SelectKind, SelectTouch};
    use crate::{PointerKind, SelectionJoin};

    #[test]
    fn a_mask_stroke_paints_the_selection_erases_it_and_undoes_in_one_step() {
        let Some(s) = session(200, 200) else { return };
        let tool = |join| Some(SelectTouch { kind: SelectKind::Mask, join, threshold: 0.5 });
        s.set_touch_selecting(tool(SelectionJoin::Add));
        s.touch_down(1, PointerKind::Stylus, vec![sample(40.0, 100.0, 0.0)]);
        s.touch_move(1, vec![sample(100.0, 100.0, 20.0), sample(160.0, 100.0, 40.0)]);
        s.touch_up(1, vec![sample(160.0, 100.0, 60.0)]);
        assert!(s.has_selection());
        let at = |x: usize, y: usize| s.shared.lock().selection.as_ref().map_or(0, |m| m.data[y * 200 + x]);
        assert_eq!(at(100, 100), 255, "under the stroke");
        assert_eq!(at(100, 20), 0, "far from it");
        // erasing a tap's worth in the middle
        s.set_touch_selecting(tool(SelectionJoin::Remove));
        s.touch_down(1, PointerKind::Stylus, vec![sample(100.0, 100.0, 100.0)]);
        s.touch_up(1, vec![sample(100.0, 100.0, 130.0)]);
        assert_eq!(at(100, 100), 0, "erased");
        assert_eq!(at(45, 100), 255, "the rest kept");
        // each stroke one step
        s.undo();
        assert_eq!(at(100, 100), 255, "the erase undone");
        s.undo();
        assert!(!s.has_selection(), "the stroke undone");
        s.set_touch_selecting(None);
    }
}
