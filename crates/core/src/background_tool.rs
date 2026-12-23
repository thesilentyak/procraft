//! Remove Background: the background is taken away by itself (`procraft_engine::cutout`), then put
//! right by tapping or brushing areas to erase or keep, before Done or Cancel. Here are the tool's
//! touches, its opaque preview over a checkerboard, and the one undo step Done makes.

use procraft_engine::cutout::Cutout;
use procraft_engine::document::{LayerId, LayerKind};
use procraft_engine::geom::{IRect, Vec2};

use crate::puppet::{premultiplied, straight};
use crate::{CanvasSession, State};

/// The brush's radius, points on the screen.
const BRUSH_PT: f32 = 9.0;

/// What a touch does in Remove Background.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum BackgroundTouch {
    Erase,
    Keep,
}

/// What the Remove Background tool shows.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct BackgroundToolView {
    pub layer: u64,
    pub touch: BackgroundTouch,
    pub strength: f32,
    pub found: bool,
    pub can_undo: bool,
}

/// Remove Background while it is open.
pub(crate) struct BackgroundSession {
    layer: LayerId,
    touch: BackgroundTouch,
    cutout: Cutout,
    /// Where the drag being made was last seen, canvas pixels; none when no touch is down.
    last: Option<Vec2>,
    /// The touch down has brushed (so a cancelled one takes it back).
    moved: bool,
    /// The layer's pixels as they were read, straight: what Done compares the picture with.
    original: Vec<u8>,
}

impl BackgroundSession {
    /// The layer the tool works on.
    pub(crate) fn layer(&self) -> LayerId {
        self.layer
    }
}

/// `p` if it is on the canvas `w` × `h`.
fn on_canvas(p: Vec2, w: u32, h: u32) -> Option<Vec2> {
    (p.x.is_finite() && p.y.is_finite() && p.x >= 0.0 && p.y >= 0.0 && p.x < w as f32 && p.y < h as f32).then_some(p)
}

impl State {
    /// Draws the cutout over a grey checkerboard across the whole canvas: opaque, so white kept can
    /// be told from what is gone.
    fn draw_background_overlay(&mut self) {
        let Some(s) = self.background_tool.as_ref() else { return };
        let (w, h) = (self.doc.width(), self.doc.height());
        let picture = s.cutout.picture();
        let longest = w.max(h).max(1);
        let square = (longest / 64).max(1);
        let pixels = picture.as_chunks::<4>().0;
        let mut overlay = Vec::with_capacity(w as usize * h as usize * 4);
        for y in 0..h {
            for x in 0..w {
                let index = y as usize * w as usize + x as usize;
                let [r, g, b, a] = pixels.get(index).copied().unwrap_or([0, 0, 0, 0]);
                let bg = if (x / square + y / square) % 2 == 0 { 0xE6u8 } else { 0xC8u8 };
                let alpha = u32::from(a);
                let back = u32::from(bg);
                let over = |c: u8| ((u32::from(c) * alpha + back * (255 - alpha) + 127) / 255) as u8;
                overlay.extend_from_slice(&[over(r), over(g), over(b), 255]);
            }
        }
        if let (Some(canvas), Some(gpu)) = (self.canvas.as_mut(), self.gpu.as_ref()) {
            let _ = canvas.set_overlay(gpu, Some((IRect::from_size(w, h), &overlay)));
            canvas.invalidate();
        }
    }

    /// Whether nothing painted shows under `layer`: only the canvas's own background.
    fn nothing_under(&mut self, layer: LayerId) -> bool {
        let under: Vec<LayerId> = self
            .doc
            .layers()
            .iter()
            .take_while(|l| l.id != layer)
            .filter(|l| l.kind == LayerKind::Paint && self.doc.shows(l.id))
            .map(|l| l.id)
            .collect();
        under.into_iter().all(|l| self.painted_box(l).is_none())
    }

    /// Clears the canvas overlay, if it has one.
    fn clear_background_overlay(&mut self) {
        if let (Some(canvas), Some(gpu)) = (self.canvas.as_mut(), self.gpu.as_ref()) {
            let _ = canvas.set_overlay(gpu, None);
            canvas.invalidate();
        }
    }
}

impl CanvasSession {
    /// The layer menu's Remove Background row: on an unlocked paint layer that isn't text, a
    /// plugin's or a filter layer, hidden inside a puppet's or skeleton's group.
    pub(crate) fn background_row(&self, l: &crate::LayerInfo) -> Option<crate::LayerOptionRow> {
        let st = self.shared.lock();
        let id = LayerId(l.id);
        let paint = l.kind == crate::LayerType::Paint && !l.text && l.plugin_kind.is_none() && l.filter.is_none();
        let grouped = st.doc.puppets.iter().any(|p| p.group == id || st.doc.is_inside(id, p.group))
            || st.doc.skeletons.iter().any(|s| s.group == id || st.doc.is_inside(id, s.group));
        (paint && !l.locked && !grouped).then(|| crate::LayerOptionRow {
            option: crate::LayerOption::RemoveBackground,
            label: "Remove Background".to_owned(),
            enabled: true,
            switch_on: None,
        })
    }

    /// A touch down over the canvas at window point `at`. False when the tool isn't open.
    pub(crate) fn background_down(&self, at: (f32, f32)) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if st.background_tool.is_none() {
            return false;
        }
        let (w, h) = (st.doc.width(), st.doc.height());
        let p = st.window_to_canvas(at.0, at.1).and_then(|p| on_canvas(p, w, h));
        if let Some(s) = st.background_tool.as_mut() {
            s.last = p;
            s.moved = false;
            if p.is_some() {
                s.cutout.begin_stroke();
            }
        }
        true
    }

    /// Undo while the tool is open takes back its last touch, never the artwork's steps under it.
    /// False when it isn't open.
    pub(crate) fn background_undo(&self) -> bool {
        let open = self.shared.lock().background_tool.is_some();
        if open {
            self.undo_background_touch();
        }
        open
    }

    /// The touch moved to window point `at`: brushes from where it last was. False when the tool
    /// isn't open.
    pub(crate) fn background_move(&self, at: (f32, f32)) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if st.background_tool.is_none() {
            return false;
        }
        let (w, h) = (st.doc.width(), st.doc.height());
        let Some(p) = st.window_to_canvas(at.0, at.1).and_then(|p| on_canvas(p, w, h)) else { return true };
        let (from, keep) = {
            let Some(s) = st.background_tool.as_ref() else { return true };
            let Some(from) = s.last else { return true };
            (from, s.touch == BackgroundTouch::Keep)
        };
        let pixels = st.brushed(from, p, BRUSH_PT);
        if let Some(s) = st.background_tool.as_mut() {
            s.cutout.brush(&pixels, keep);
            s.last = Some(p);
            s.moved = true;
        }
        st.draw_background_overlay();
        st.revision += 1;
        self.shared.frame(st);
        true
    }

    /// The touch lifted at window point `at`: a tap touches the cutout, a cancelled brush is taken
    /// back. False when the tool isn't open.
    pub(crate) fn background_up(&self, at: (f32, f32), tapped: bool, cancelled: bool) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if st.background_tool.is_none() {
            return false;
        }
        let (w, h) = (st.doc.width(), st.doc.height());
        let at = st.window_to_canvas(at.0, at.1).and_then(|p| on_canvas(p, w, h));
        let (moved, last, keep) = {
            let Some(s) = st.background_tool.as_ref() else { return true };
            (s.moved, s.last, s.touch == BackgroundTouch::Keep)
        };
        let mut changed = false;
        if cancelled {
            if let Some(s) = st.background_tool.as_mut() {
                s.cutout.cancel_stroke();
                changed = moved;
            }
        } else if tapped && !moved {
            if let Some(p) = at {
                let (x, y) = (p.x.floor() as u32, p.y.floor() as u32);
                if let Some(s) = st.background_tool.as_mut() {
                    changed = s.cutout.tap(x, y, keep);
                }
            }
        } else if moved
            && let (Some(from), Some(p)) = (last, at)
            && p != from
        {
            let pixels = st.brushed(from, p, BRUSH_PT);
            if let Some(s) = st.background_tool.as_mut() {
                s.cutout.brush(&pixels, keep);
                s.last = Some(p);
            }
            changed = true;
        }
        if let Some(s) = st.background_tool.as_mut() {
            s.last = None;
            s.moved = false;
        }
        if changed {
            st.draw_background_overlay();
            st.revision += 1;
        }
        self.shared.frame(st);
        true
    }
}

#[uniffi::export]
impl CanvasSession {
    /// Opens Remove Background on paint layer `layer`. False if it can't: locked, not a paint
    /// layer, text, a plugin's or filter layer, nothing drawn, or another tool is open.
    pub fn start_remove_background(&self, layer: u64) -> bool {
        let layer = LayerId(layer);
        {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            if st.pose_tool.is_some() || st.puppet.is_some() {
                return false;
            }
            st.finish_stroke();
            st.settle();
            let Some(l) = st.doc.layer(layer).cloned() else { return false };
            let paint = l.kind == LayerKind::Paint && l.text.is_none() && l.plugin.is_none() && l.filter.is_none();
            if !paint || st.doc.is_locked(layer) {
                return false;
            }
            let Some(pixels) = st.layer_pixels(layer) else { return false };
            let pixels = straight(pixels);
            if !pixels.as_chunks::<4>().0.iter().any(|p| p[3] > 0) {
                return false;
            }
            let (w, h) = (st.doc.width(), st.doc.height());
            let pixel_art = st.doc.pixel_art;
            let cutout = Cutout::new(pixels.clone(), w, h, pixel_art);
            st.doc.clear_picks();
            st.doc.set_current(layer);
            st.background_tool = Some(Box::new(BackgroundSession {
                layer,
                touch: BackgroundTouch::Erase,
                cutout,
                last: None,
                moved: false,
                original: pixels,
            }));
            st.revision += 1;
            st.draw_background_overlay();
        }
        self.set_touch_puppet_takes(true);
        let mut guard = self.shared.lock();
        self.shared.frame(&mut guard);
        true
    }

    /// What Remove Background shows; none when it isn't open. Closes the tool if its layer is gone.
    pub fn background_view(&self) -> Option<BackgroundToolView> {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let s = st.background_tool.as_ref()?;
        if st.doc.layer(s.layer).is_none() {
            st.background_tool = None;
            st.clear_background_overlay();
            st.revision += 1;
            drop(guard);
            self.set_touch_puppet_takes(false);
            let mut guard = self.shared.lock();
            self.shared.frame(&mut guard);
            return None;
        }
        let s = st.background_tool.as_ref()?;
        Some(BackgroundToolView {
            layer: s.layer.0,
            touch: s.touch,
            strength: s.cutout.strength(),
            found: s.cutout.found(),
            can_undo: s.cutout.can_undo(),
        })
    }

    /// What a tap or brush does: erase more or keep.
    pub fn set_background_touch(&self, touch: BackgroundTouch) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let Some(s) = st.background_tool.as_mut() else { return };
        s.touch = touch;
    }

    /// How much the cutout takes for background, 0 to 1.
    pub fn set_background_strength(&self, strength: f32) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        {
            let Some(s) = st.background_tool.as_mut() else { return };
            s.cutout.set_strength(strength);
        }
        st.draw_background_overlay();
        st.revision += 1;
        self.shared.frame(st);
    }

    /// Takes the last tap or brush back. False when there is none or the tool isn't open.
    pub fn undo_background_touch(&self) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let undone = match st.background_tool.as_mut() {
            Some(s) => s.cutout.undo(),
            None => return false,
        };
        if undone {
            st.draw_background_overlay();
            st.revision += 1;
            self.shared.frame(st);
        }
        undone
    }

    /// Finishes Remove Background: Done (`keep`) writes the layer as one undo step named "remove
    /// background" when the picture changed, hiding the canvas's own background with it when that
    /// is all there is under the layer; Cancel leaves the layer untouched. False if it wasn't
    /// open.
    pub fn finish_remove_background(&self, keep: bool) -> bool {
        {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            let Some(s) = st.background_tool.take() else { return false };
            if keep && st.doc.layer(s.layer).is_some() {
                let picture = s.cutout.picture();
                if picture != s.original {
                    let before = st.doc.clone();
                    // the canvas's own background (white, to begin with) would show where the
                    // picture's was, as if nothing had gone
                    if st.nothing_under(s.layer) {
                        st.doc.background_visible = false;
                    }
                    let full = IRect::from_size(st.doc.width(), st.doc.height());
                    if let Some(canvas) = st.canvas.as_mut() {
                        canvas.name_next_step("remove background");
                        canvas.write_layer_parts_and_document(vec![(s.layer, full, premultiplied(picture))], before);
                    }
                }
            }
            st.clear_background_overlay();
            st.revision += 1;
        }
        self.set_touch_puppet_takes(false);
        let mut guard = self.shared.lock();
        self.shared.frame(&mut guard);
        true
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::expect_used)]
    use super::*;
    use crate::tests::session;
    use crate::{LayerOption, PenSample, PointerKind, TouchCommand};
    use std::sync::Arc;

    const SIDE: u32 = 48;

    /// A session with a paint layer holding a block of colour.
    fn painted() -> Option<(Arc<CanvasSession>, u64)> {
        let s = session(SIDE, SIDE)?;
        let mut px = vec![0u8; (SIDE * SIDE * 4) as usize];
        for y in 10..30 {
            for x in 10..30 {
                let i = ((y * SIDE + x) * 4) as usize;
                px[i..i + 4].copy_from_slice(&[200, 60, 50, 255]);
            }
        }
        let layer = {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let layer = st.doc.current();
            let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
            canvas.upload_layer(gpu, layer, &px).unwrap();
            layer.0
        };
        Some((s, layer))
    }

    fn options(s: &CanvasSession, layer: u64) -> Vec<LayerOption> {
        s.layer_options(layer).into_iter().map(|r| r.option).collect()
    }

    fn pixels(s: &CanvasSession, layer: u64) -> Vec<u8> {
        s.copy_layer_contents(layer).unwrap().rgba
    }

    fn screen(s: &CanvasSession, x: f32, y: f32) -> (f32, f32) {
        let st = s.shared.lock();
        let p = st.view.map(|v| v.to_screen().apply(Vec2::new(x, y))).unwrap();
        (p.x, p.y)
    }

    fn touch(x: f32, y: f32, ms: f64) -> Vec<PenSample> {
        vec![PenSample { x, y, pressure: 1.0, tilt: 0.0, orientation: 0.0, time_ms: ms, roll: 0.0 }]
    }

    #[test]
    fn the_row_is_offered_on_an_unlocked_paint_layer() {
        let Some((s, layer)) = painted() else { return };
        let rows = s.layer_options(layer);
        let row = rows.iter().find(|r| r.option == LayerOption::RemoveBackground).unwrap();
        assert_eq!(row.label, "Remove Background");
        assert!(row.enabled && row.switch_on.is_none());
        assert!(s.set_layer_locked(layer, true));
        assert!(!options(&s, layer).contains(&LayerOption::RemoveBackground), "locked: not offered");
        assert!(s.set_layer_locked(layer, false));
        assert!(options(&s, layer).contains(&LayerOption::RemoveBackground));
        let empty = s.add_layer();
        assert!(options(&s, empty).contains(&LayerOption::RemoveBackground), "an empty paint layer offers it");
        assert!(!s.start_remove_background(empty), "but nothing drawn can't open it");
    }

    #[test]
    fn the_row_is_hidden_inside_a_puppets_group() {
        let Some((s, layer)) = painted() else { return };
        let group = {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            st.doc.set_current(LayerId(layer));
            st.doc.group_chosen().unwrap().0
        };
        assert!(s.make_puppet(group).is_some());
        assert!(!options(&s, layer).contains(&LayerOption::RemoveBackground), "inside a puppet's group");
        s.close_puppet();
    }

    #[test]
    fn the_tool_opens_and_cancel_leaves_the_layer_as_it_was() {
        let Some((s, layer)) = painted() else { return };
        let before = pixels(&s, layer);
        assert!(!s.start_remove_background(9999));
        assert!(s.background_view().is_none());
        assert!(s.start_remove_background(layer));
        let v = s.background_view().unwrap();
        assert_eq!((v.layer, v.touch), (layer, BackgroundTouch::Erase));
        assert!((v.strength - 0.5).abs() < 1e-6 && !v.found && !v.can_undo);
        assert_eq!(s.shared.lock().doc.current(), LayerId(layer));
        s.set_background_touch(BackgroundTouch::Keep);
        assert_eq!(s.background_view().unwrap().touch, BackgroundTouch::Keep);
        s.set_background_strength(0.8);
        assert!((s.background_view().unwrap().strength - 0.8).abs() < 1e-6);
        assert!(s.finish_remove_background(false));
        assert!(s.background_view().is_none());
        assert_eq!(pixels(&s, layer), before, "cancel leaves the pixels as they were");
        assert!(!s.finish_remove_background(false), "already closed");
    }

    #[test]
    fn done_closes_the_tool() {
        let Some((s, layer)) = painted() else { return };
        assert!(s.start_remove_background(layer));
        assert!(s.finish_remove_background(true));
        assert!(s.background_view().is_none());
    }

    #[test]
    fn a_touch_while_open_goes_to_the_background_tool() {
        let Some((s, layer)) = painted() else { return };
        assert!(s.start_remove_background(layer));
        let before = pixels(&s, layer);
        let (a, b) = (screen(&s, 12.5, 12.5), screen(&s, 35.5, 35.5));
        let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let _ = s.touch_down(1, PointerKind::Finger, touch(a.0, a.1, 0.0));
        assert!(s.shared.lock().stroke.is_none(), "no paint stroke begins");
        let mut out = s.touch_move(1, touch(mid.0, mid.1, 30.0));
        out.extend(s.touch_move(1, touch(b.0, b.1, 60.0)));
        out.extend(s.touch_up(1, touch(b.0, b.1, 90.0)));
        assert!(out.contains(&TouchCommand::PuppetChanged), "{out:?}");
        assert!(s.background_view().is_some(), "still open");
        assert_eq!(pixels(&s, layer), before, "the layer itself isn't painted on");
        // a tap is taken too
        let _ = s.touch_down(1, PointerKind::Finger, touch(a.0, a.1, 200.0));
        let out = s.touch_up(1, touch(a.0, a.1, 240.0));
        assert!(out.contains(&TouchCommand::PuppetChanged), "{out:?}");
        assert!(s.background_view().is_some());
    }

    #[test]
    fn a_white_background_goes_in_one_undo_step_and_undo_while_open_is_the_tools() {
        let Some((s, layer)) = painted() else { return };
        // the block on white
        {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let mut px = vec![255u8; (SIDE * SIDE * 4) as usize];
            for y in 10..30 {
                for x in 10..30 {
                    let i = ((y * SIDE + x) * 4) as usize;
                    px[i..i + 4].copy_from_slice(&[200, 60, 50, 255]);
                }
            }
            let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
            canvas.upload_layer(gpu, LayerId(layer), &px).unwrap();
        }
        let before = pixels(&s, layer);
        let solid = |px: &[u8]| px.as_chunks::<4>().0.iter().filter(|p| p[3] == 255).count();
        assert!(s.start_remove_background(layer) && s.background_view().unwrap().found);
        // the block tapped away, and undo brings it back rather than touching the artwork
        let at = screen(&s, 20.5, 20.5);
        let tap = |ms: f64| {
            let _ = s.touch_down(1, PointerKind::Finger, touch(at.0, at.1, ms));
            let _ = s.touch_up(1, touch(at.0, at.1, ms + 40.0));
        };
        tap(0.0);
        assert!(s.background_view().unwrap().can_undo);
        s.undo();
        assert!(!s.background_view().unwrap().can_undo);
        assert_eq!(pixels(&s, layer), before);
        assert!(s.finish_remove_background(true));
        let after = pixels(&s, layer);
        assert_eq!(solid(&after), 400, "the block alone");
        assert_eq!(after.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count(), 400);
        s.undo();
        assert_eq!(pixels(&s, layer), before, "one undo puts the background back");
    }

    /// What is seen counts, not only the layer: a white canvas under a white background taken away
    /// looks as if nothing happened.
    #[test]
    fn what_is_gone_is_seen_to_be_gone() {
        let Some(s) = session(SIDE, SIDE) else { return };
        let picture = |back: [u8; 4]| {
            let block = |i: u32| (10..30).contains(&(i % SIDE)) && (10..30).contains(&(i / SIDE));
            let rgba = (0..SIDE * SIDE).flat_map(|i| if block(i) { [200, 60, 50, 255] } else { back }).collect();
            crate::ThumbnailImage { width: SIDE, height: SIDE, rgba }
        };
        let seen = |x, y| crate::tests::pixel(&s, x, y);
        // over the empty layer a new artwork has
        let layer = s.insert_image(picture([255; 4]), false).unwrap();
        assert!(s.background().visible);
        assert!(s.start_remove_background(layer) && s.finish_remove_background(true));
        assert_eq!((seen(3, 3), seen(20, 20)), ([0; 4], [200, 60, 50, 255]));
        assert!(!s.background().visible);
        s.undo();
        assert_eq!(seen(3, 3), [255; 4]);
        assert!(s.background().visible, "one undo puts both back");
        s.redo();
        assert_eq!(seen(3, 3), [0; 4]);
        // with something painted under it, that shows and the canvas's background stays as it is
        s.set_background_visible(true);
        let over = s.insert_image(picture([255, 255, 255, 255]), false).unwrap();
        assert!(s.start_remove_background(over) && s.finish_remove_background(true));
        assert!(s.background().visible);
        // and Cancel leaves it too
        assert!(s.start_remove_background(layer) && s.finish_remove_background(false));
        assert!(s.background().visible);
    }
}
