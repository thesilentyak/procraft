//! The box: what the model is given, apart from the mask (as in Invoke's canvas). Auto unless
//! the person sets it: the mask with room round it (or the whole canvas without one); set, it's
//! the part of the canvas every style and workflow is given, results coming back into it, kept
//! only where the mask is (docs/generation/12-mask-design.md, A3).

use procraft_diffusion::plan::context_box;

use crate::CanvasSession;
use crate::generation::Generation;

/// The smallest box, canvas pixels across and down.
const SMALLEST: u32 = 8;

/// The box as the AI panel shows it: where it is on the canvas (pixels), and whether it's Auto.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct GenerationBox {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub auto: bool,
}

/// `[x, y, width, height]` kept inside a `canvas`, at least `SMALLEST` each way (or the canvas's
/// size, if smaller).
fn fitted([x, y, w, h]: [u32; 4], (cw, ch): (u32, u32)) -> [u32; 4] {
    let w = w.clamp(SMALLEST.min(cw), cw.max(1));
    let h = h.clamp(SMALLEST.min(ch), ch.max(1));
    [x.min(cw.saturating_sub(w)), y.min(ch.saturating_sub(h)), w, h]
}

#[uniffi::export]
impl Generation {
    /// The box for `session`'s canvas: the one set, else Auto as a run would work it out, for
    /// workflow card `workflow` (none for a style: Anima's context box round the mask).
    pub fn generation_box(&self, session: &CanvasSession, workflow: Option<String>) -> GenerationBox {
        let (canvas, selection) = {
            let st = session.shared.lock();
            let canvas = (st.doc.width(), st.doc.height());
            (canvas, st.selection.as_ref().filter(|m| !m.is_empty()).map(|m| m.data.clone()))
        };
        if let Some([x, y, width, height]) = self.box_set(session) {
            return GenerationBox { x, y, width, height, auto: false };
        }
        let [x, y, width, height] = match (workflow, selection) {
            (Some(id), selection) => {
                self.workflow_area(&id, selection.as_deref(), canvas).unwrap_or([0, 0, canvas.0, canvas.1])
            }
            (None, Some(mask)) => {
                let bounds = procraft_engine::selection::Mask { width: canvas.0, height: canvas.1, data: mask }
                    .bounds()
                    .unwrap_or([0, 0, canvas.0, canvas.1]);
                context_box(bounds, canvas)
            }
            (None, None) => [0, 0, canvas.0, canvas.1],
        };
        GenerationBox { x, y, width, height, auto: true }
    }

    /// Sets the box (canvas pixels), kept inside the canvas; on a pixel art canvas, whole pixels.
    pub fn set_generation_box(&self, session: &CanvasSession, x: f32, y: f32, width: f32, height: f32) {
        let canvas = {
            let st = session.shared.lock();
            (st.doc.width(), st.doc.height())
        };
        let round = |v: f32| v.max(0.0).round() as u32;
        let fitted = fitted([round(x), round(y), round(width), round(height)], canvas);
        self.keep_box(session, Some((fitted, canvas)));
    }

    /// The box goes back to Auto.
    pub fn auto_generation_box(&self, session: &CanvasSession) {
        self.keep_box(session, None);
    }
}

impl Generation {
    /// The box set for `session`'s canvas, if any (one set on a canvas since resized is Auto again).
    pub(crate) fn box_set(&self, session: &CanvasSession) -> Option<[u32; 4]> {
        let canvas = {
            let st = session.shared.lock();
            (st.doc.width(), st.doc.height())
        };
        self.kept_box(session).filter(|(_, on)| *on == canvas).map(|(b, _)| b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_keeps_inside_the_canvas_and_not_too_small() {
        assert_eq!(fitted([90, 90, 40, 40], (100, 100)), [60, 60, 40, 40]);
        assert_eq!(fitted([0, 0, 2, 300], (100, 100)), [0, 0, 8, 100]);
        assert_eq!(fitted([5, 5, 2, 2], (4, 4)), [0, 0, 4, 4]);
    }
}
