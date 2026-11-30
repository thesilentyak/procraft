//! The box over the canvas: what the model is given, shown dashed while the Generate popover is
//! open; while it's being set, its corners as handles and a bar of Whole picture, Auto and Done
//! (docs/generation/12-mask-design.md, A3).

use egui::{Align2, Color32, Id, LayerId, Order, Pos2, Rect, Sense, Shape, Stroke, pos2, vec2};
use procraft_core::{CanvasSession, Generation};

use crate::look::{Look, Weight, argb, pc, text};

/// How near a corner (points) a drag must start to take it.
const REACH: f32 = 14.0;
const BAR: u32 = 0xEE262626;

/// What a drag on the box does: a corner (0 to 3, clockwise from the top left), the whole box, or
/// a new box from where it began.
#[derive(Clone, Copy)]
enum Grab {
    Corner(usize),
    Move,
    New,
}

#[derive(Default)]
pub struct BoxEditor {
    /// The box is being set: the popover tucked away, the handles and bar shown.
    pub editing: bool,
    /// A drag under way: what it took, the box as it began, and where it began (canvas pixels).
    drag: Option<(Grab, [f32; 4], Pos2)>,
}

impl BoxEditor {
    /// Shows the box while `popover_open` or being set; true when Done was tapped.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        look: &Look,
        session: &CanvasSession,
        generation: &Generation,
        popover_open: bool,
    ) -> bool {
        if !popover_open && !self.editing {
            return false;
        }
        let _ = look;
        let ppp = ctx.pixels_per_point();
        let view = session.view_matrix();
        let [a, b, c, d, e, f] =
            view.get(..6).and_then(|v| <[f32; 6]>::try_from(v).ok()).unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        let to_window = |x: f32, y: f32| pos2(a * x + c * y + e, b * x + d * y + f) / ppp;
        let det = a * d - b * c;
        let to_canvas = |p: Pos2| {
            let (x, y) = (p.x * ppp - e, p.y * ppp - f);
            (det.abs() > 1e-9).then(|| pos2((d * x - c * y) / det, (a * y - b * x) / det))
        };
        let shown = generation.generation_box(session, None);
        // Auto with nothing masked is simply the whole picture: nothing to show
        let info = session.info();
        let whole = shown.x == 0 && shown.y == 0 && (shown.width, shown.height) == (info.width, info.height);
        if !self.editing && shown.auto && whole {
            return false;
        }
        // Esc is Done
        if self.editing && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.editing = false;
            self.drag = None;
            return true;
        }
        let (x0, y0) = (shown.x as f32, shown.y as f32);
        let (x1, y1) = (x0 + shown.width as f32, y0 + shown.height as f32);
        let corners = [to_window(x0, y0), to_window(x1, y0), to_window(x1, y1), to_window(x0, y1)];
        let mut done = false;
        if self.editing {
            // the whole screen takes the drags while the box is set
            let screen = ctx.content_rect();
            egui::Area::new(Id::unique("generation box")).fixed_pos(screen.min).order(Order::Middle).show(ctx, |ui| {
                let response = ui.allocate_rect(screen, Sense::drag());
                if response.drag_started()
                    && let Some(at) = response.interact_pointer_pos()
                    && let Some(from) = to_canvas(at)
                {
                    let near = corners.iter().position(|c| c.distance(at) <= REACH);
                    let grab = match near {
                        Some(i) => Grab::Corner(i),
                        None if (x0..=x1).contains(&from.x) && (y0..=y1).contains(&from.y) => Grab::Move,
                        None => Grab::New,
                    };
                    self.drag = Some((grab, [x0, y0, x1, y1], from));
                }
                if response.dragged()
                    && let (Some((grab, [mut l, mut t, mut r, mut b], from)), Some(at)) =
                        (self.drag, response.interact_pointer_pos())
                    && let Some(now) = to_canvas(at)
                {
                    let (dx, dy) = (now.x - from.x, now.y - from.y);
                    match grab {
                        Grab::Corner(0) => (l, t) = (l + dx, t + dy),
                        Grab::Corner(1) => (r, t) = (r + dx, t + dy),
                        Grab::Corner(2) => (r, b) = (r + dx, b + dy),
                        Grab::Corner(_) => (l, b) = (l + dx, b + dy),
                        Grab::Move => (l, t, r, b) = (l + dx, t + dy, r + dx, b + dy),
                        Grab::New => (l, t, r, b) = (from.x, from.y, now.x, now.y),
                    }
                    let (left, right) = (l.min(r), l.max(r));
                    let (top, bottom) = (t.min(b), t.max(b));
                    generation.set_generation_box(session, left, top, right - left, bottom - top);
                }
                if response.drag_stopped() {
                    self.drag = None;
                }
            });
        }
        let painter = ctx.layer_painter(LayerId::new(Order::Middle, Id::unique("generation box drawn")));
        let mut edge = corners.to_vec();
        edge.extend(corners.first());
        painter.extend(Shape::dashed_line_with_offset(
            &edge,
            Stroke::new(1.5, Color32::from_black_alpha(150)),
            &[6.0],
            &[6.0],
            6.0,
        ));
        painter.extend(Shape::dashed_line_with_offset(&edge, Stroke::new(1.5, Color32::WHITE), &[6.0], &[6.0], 0.0));
        if self.editing {
            for corner in corners {
                crate::transform::node(&painter, corner, argb(crate::transform::NODE_BLUE), 1.3);
            }
            // the bar: Whole picture, Auto, Done
            let screen = ctx.content_rect();
            let words = ["Whole picture", "Auto", "Done"];
            let widths = [130.0, 80.0, 90.0];
            let total: f32 = widths.iter().sum::<f32>() + 6.0 * 4.0;
            let bar = Rect::from_center_size(pos2(screen.center().x, screen.bottom() - 62.0), vec2(total, 56.0));
            egui::Area::new(Id::unique("generation box bar")).fixed_pos(bar.min).order(Order::Foreground).show(
                ctx,
                |ui| {
                    ui.painter().rect_filled(bar, 16.0, argb(BAR));
                    let mut x = bar.left() + 6.0;
                    for (i, (w, word)) in widths.iter().zip(words).enumerate() {
                        let cell = Rect::from_min_size(pos2(x, bar.top() + 6.0), vec2(*w, 44.0));
                        x += w + 6.0;
                        let strong = word == "Done";
                        let fill = if strong { argb(pc::ACCENT) } else { Color32::from_white_alpha(34) };
                        ui.painter().rect_filled(cell, 12.0, fill);
                        let weight = if strong { Weight::Medium } else { Weight::Regular };
                        text(ui.painter(), cell.center(), Align2::CENTER_CENTER, word, 15.0, weight, Color32::WHITE);
                        if ui.interact(cell, ui.scope_id().with(("generation box button", i)), Sense::click()).clicked()
                        {
                            match word {
                                "Whole picture" => {
                                    let info = session.info();
                                    generation.set_generation_box(
                                        session,
                                        0.0,
                                        0.0,
                                        info.width as f32,
                                        info.height as f32,
                                    );
                                }
                                "Auto" => generation.auto_generation_box(session),
                                _ => {
                                    self.editing = false;
                                    done = true;
                                }
                            }
                        }
                    }
                },
            );
            let hint = "Drag a corner to size it, inside to move it, or draw a new one";
            let pill = Rect::from_center_size(pos2(screen.center().x, bar.top() - 26.0), vec2(470.0, 30.0));
            painter.rect_filled(pill, 10.0, argb(BAR));
            text(&painter, pill.center(), Align2::CENTER_CENTER, hint, 13.0, Weight::Regular, Color32::WHITE);
            ctx.request_repaint();
        }
        done
    }
}
