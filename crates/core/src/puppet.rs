//! Puppet mode (docs/pixel-art/08-puppet-design.md): making a puppet from a layer or a group,
//! splitting a picture into parts, the joints, posing, and each pose drawn into a frame.

use procraft_engine::animation;
use procraft_engine::document::{Document, LayerId, LayerKind, Place};
use procraft_engine::geom::{Affine, IRect, Vec2};
use procraft_engine::puppet::{self as engine, PartKind, PartPicture, Pose, Puppet};
use procraft_engine::selection::Mask;

use crate::{CanvasSession, State};

/// How near (points) a touch must come down to a joint's dot to take it.
const DOT_REACH_PT: f32 = 14.0;
/// The most of the puppet (per cent of its pixels) a tap's pick may take before it's taken as
/// having run over the whole character.
const PICK_MOST: usize = 40;
/// How faint the frame before shows under a pose.
const GHOST: u32 = 77;

/// The steps of puppet mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum PuppetStep {
    Parts,
    Joints,
    Pose,
}

/// A part as the puppet bar and the dots over the canvas show it.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PuppetPartView {
    pub layer: u64,
    pub name: String,
    pub kind: String,
    pub parent: Option<u64>,
    /// The joint, canvas pixels, where the pose shown puts it.
    pub x: f32,
    pub y: f32,
    pub root: bool,
    /// A swap part's drawings (its group's layers, bottom first), and the one showing.
    pub drawings: Vec<u64>,
    pub drawing: Option<u64>,
}

/// What puppet mode shows.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PuppetView {
    pub group: u64,
    pub step: PuppetStep,
    pub picking: bool,
    pub current: Option<u64>,
    pub parts: Vec<PuppetPartView>,
    /// The rest pose's lowest pixel row (where the feet stand), canvas pixels.
    pub ground: Option<f32>,
    /// The last part made left a gap Fill behind can fill.
    pub gap: bool,
    pub has_selection: bool,
    /// The frame poses go after (the current frame when the mode opened, then each one added).
    pub frame: Option<u64>,
    /// That frame was drawn from this puppet's pose (Replace frame can redraw it).
    pub frame_is_pose: bool,
    pub pixel_art: bool,
}

/// A drag on the puppet under way.
#[derive(Clone, Debug)]
enum Grab {
    Joint(LayerId),
    Turn { part: LayerId, joint: Vec2, from: Vec2, turn: f32 },
    Shift { part: LayerId, from: Vec2, shift: [f32; 2], to_local: Affine },
    Nothing,
}

/// Puppet mode while it is open.
pub(crate) struct PuppetSession {
    group: LayerId,
    step: PuppetStep,
    picking: bool,
    current: Option<LayerId>,
    /// The parts' pictures (each drawing of a swap part too), read when the step changes or parts
    /// are made.
    pictures: Vec<PartPicture>,
    /// The frame poses go after, and its pixels as the ghost (straight, the canvas's size).
    frame: Option<LayerId>,
    ghost: Option<Vec<u8>>,
    /// The last part's cut: the layer it came from and the gap it left there.
    gap: Option<(LayerId, Vec<bool>)>,
    grab: Option<Grab>,
    down: Vec2,
    /// Where the touch came down (window pixels), and whether it is painting a part (Parts, Pick).
    down_window: (f32, f32),
    painting: bool,
    /// The pose last drawn into the overlay.
    drawn: Option<Pose>,
}

pub(crate) fn premultiplied(mut rgba: Vec<u8>) -> Vec<u8> {
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = u32::from(px[3]);
        for c in px.iter_mut().take(3) {
            *c = ((u32::from(*c) * a + 127) / 255) as u8;
        }
    }
    rgba
}

pub(crate) fn straight(mut rgba: Vec<u8>) -> Vec<u8> {
    crate::project::straighten(&mut rgba);
    rgba
}

impl State {
    fn puppet_of(&self, group: LayerId) -> Option<&Puppet> {
        self.doc.puppets.iter().find(|p| p.group == group)
    }

    /// The open puppet, as the document has it now.
    fn open_puppet(&self) -> Option<&Puppet> {
        self.puppet.as_ref().and_then(|s| self.puppet_of(s.group))
    }

    /// The layer a part draws now: a swap part's drawing in `pose` (or its first), else the part.
    fn shown_layer(&self, part: LayerId, pose: &Pose) -> LayerId {
        let swap = self.doc.layer(part).is_some_and(|l| l.kind == LayerKind::Group);
        if !swap {
            return part;
        }
        pose.of(part).and_then(|p| p.drawing).or_else(|| self.doc.members(Some(part)).first().copied()).unwrap_or(part)
    }

    /// `pose` with every swap part's drawing filled in.
    fn full_pose(&self, puppet: &Puppet, pose: &Pose) -> Pose {
        let mut out = pose.clone();
        for part in &puppet.parts {
            let shown = self.shown_layer(part.layer, pose);
            if shown != part.layer
                && let Some(p) = out.of_mut(part.layer)
            {
                p.drawing = Some(shown);
            }
        }
        out
    }

    /// Reads the open puppet's pictures again (every part, every drawing).
    fn read_puppet_pictures(&mut self) {
        let Some(group) = self.puppet.as_ref().map(|s| s.group) else { return };
        let (w, h) = (self.doc.width(), self.doc.height());
        let mut layers = Vec::new();
        for m in self.doc.members(Some(group)) {
            match self.doc.layer(m).map(|l| l.kind) {
                Some(LayerKind::Group) => layers.extend(self.doc.members(Some(m))),
                Some(LayerKind::Paint) => layers.push(m),
                _ => {}
            }
        }
        let mut pictures = Vec::new();
        for id in layers {
            if let Some(px) = self.layer_pixels(id)
                && let Some(p) = PartPicture::new(id, &straight(px), w, h)
            {
                pictures.push(p);
            }
        }
        if let Some(s) = self.puppet.as_mut() {
            s.pictures = pictures;
            s.drawn = None;
        }
    }

    /// Guesses the joints and parents of parts not placed yet (from their pictures at rest).
    fn guess_puppet(&mut self) {
        let Some(s) = self.puppet.as_ref() else { return };
        let group = s.group;
        let Some(puppet) = self.puppet_of(group).cloned() else { return };
        if puppet.parts.iter().all(|p| p.placed) {
            return;
        }
        let (w, h) = (self.doc.width(), self.doc.height());
        let full: Vec<(LayerId, PartKind, Vec<u8>)> = puppet
            .parts
            .iter()
            .map(|p| {
                let shown = self.shown_layer(p.layer, &puppet.pose);
                let pixels = s
                    .pictures
                    .iter()
                    .find(|pic| pic.layer == shown)
                    .map(|pic| {
                        engine::on_canvas(
                            &engine::Drawn {
                                x: pic.x,
                                y: pic.y,
                                width: pic.width,
                                height: pic.height,
                                rgba: pic.rgba.clone(),
                            },
                            w,
                            h,
                        )
                    })
                    .unwrap_or_default();
                (p.layer, p.kind, pixels)
            })
            .collect();
        let parts: Vec<(LayerId, PartKind, &[u8])> = full.iter().map(|(l, k, p)| (*l, *k, p.as_slice())).collect();
        let guesses = engine::guess(&parts, w, h, puppet.pixel_steps);
        let placed_root = puppet.parts.iter().find(|p| p.placed && p.parent.is_none()).map(|p| p.layer);
        if let Some(p) = self.doc.puppets.iter_mut().find(|p| p.group == group) {
            for g in guesses {
                if let Some(part) = p.part_mut(g.layer).filter(|part| !part.placed) {
                    part.joint = g.joint;
                    part.parent = g.parent.or(placed_root.filter(|r| *r != g.layer));
                    part.placed = true;
                }
            }
        }
    }

    /// Draws the open puppet's pose into the overlay (Pose step), over the frame before shown faint.
    fn draw_puppet_overlay(&mut self, force: bool) {
        let Some(s) = self.puppet.as_ref() else { return };
        if s.step != PuppetStep::Pose {
            if let (Some(canvas), Some(gpu)) = (self.canvas.as_mut(), self.gpu.as_ref())
                && canvas.has_overlay()
            {
                let _ = canvas.set_overlay(gpu, None);
            }
            return;
        }
        let Some(puppet) = self.open_puppet().cloned() else { return };
        if !force && s.drawn.as_ref() == Some(&puppet.pose) {
            return;
        }
        let pose = self.full_pose(&puppet, &puppet.pose);
        let order = self.doc.members(Some(puppet.group));
        let (w, h) = (self.doc.width(), self.doc.height());
        let Some(s) = self.puppet.as_mut() else { return };
        let drawn = engine::draw(&puppet, &pose, &mut s.pictures, &order, puppet.pixel_steps);
        let mut picture = match &s.ghost {
            Some(ghost) => ghost
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2], ((u32::from(p[3]) * GHOST) / 255) as u8])
                .collect(),
            None => vec![0u8; w as usize * h as usize * 4],
        };
        if let Some(d) = &drawn {
            let posed = engine::on_canvas(d, w, h);
            for (o, p) in picture.as_chunks_mut::<4>().0.iter_mut().zip(posed.as_chunks::<4>().0) {
                if p[3] > 0 {
                    *o = *p;
                }
            }
        }
        s.drawn = Some(puppet.pose.clone());
        let picture = premultiplied(picture);
        if let (Some(canvas), Some(gpu)) = (self.canvas.as_mut(), self.gpu.as_ref()) {
            let _ = canvas.set_overlay(gpu, Some((IRect::from_size(w, h), &picture)));
            canvas.invalidate();
        }
    }

    /// The whole puppet at rest, the canvas's size (straight).
    fn puppet_rest_pixels(&mut self) -> Option<Vec<u8>> {
        let puppet = self.open_puppet()?.clone();
        let mut rest = puppet.pose.clone();
        for p in &mut rest.0 {
            p.turn = 0.0;
            p.shift = [0.0, 0.0];
        }
        let pose = self.full_pose(&puppet, &rest);
        let order = self.doc.members(Some(puppet.group));
        let (w, h) = (self.doc.width(), self.doc.height());
        let s = self.puppet.as_mut()?;
        let drawn = engine::draw(&puppet, &pose, &mut s.pictures, &order, puppet.pixel_steps)?;
        Some(engine::on_canvas(&drawn, w, h))
    }

    /// Puppet mode's Parts with Pick on: a drag paints the part with the Mask brush.
    pub(crate) fn puppet_picks(&self) -> bool {
        self.puppet.as_ref().is_some_and(|s| s.step == PuppetStep::Parts && s.picking)
    }

    /// Puppet mode shows the selection as the Mask brush does (a red wash) in Parts.
    pub(crate) fn puppet_washes(&self) -> bool {
        self.puppet.as_ref().is_some_and(|s| s.step == PuppetStep::Parts)
    }

    /// The pose drawn the canvas's size (straight), for a frame; none when nothing shows.
    fn puppet_frame_pixels(&mut self) -> Option<Vec<u8>> {
        let puppet = self.open_puppet()?.clone();
        let pose = self.full_pose(&puppet, &puppet.pose);
        let order = self.doc.members(Some(puppet.group));
        let (w, h) = (self.doc.width(), self.doc.height());
        let s = self.puppet.as_mut()?;
        let drawn = engine::draw(&puppet, &pose, &mut s.pictures, &order, puppet.pixel_steps)?;
        Some(engine::on_canvas(&drawn, w, h))
    }

    /// Where the pose shown would draw, on the canvas.
    fn puppet_reach(&mut self) -> Option<IRect> {
        let puppet = self.open_puppet()?.clone();
        let pose = self.full_pose(&puppet, &puppet.pose);
        let order = self.doc.members(Some(puppet.group));
        let s = self.puppet.as_mut()?;
        let d = engine::draw(&puppet, &pose, &mut s.pictures, &order, puppet.pixel_steps)?;
        let [x0, y0, x1, y1] = engine::bounds(&d.rgba, d.width as u32, d.height as u32)?;
        let (x0, y0) = (d.x + i64::from(x0), d.y + i64::from(y0));
        let (x1, y1) = (d.x + i64::from(x1), d.y + i64::from(y1));
        Some(IRect::new(x0 as i32, y0 as i32, x1 as i32, y1 as i32))
    }

    /// The part under canvas point `p`, topmost first: at rest (`posed` false) or as posed.
    fn part_at(&self, p: Vec2, posed: bool) -> Option<LayerId> {
        let s = self.puppet.as_ref()?;
        let puppet = self.open_puppet()?;
        let pose = self.full_pose(puppet, &puppet.pose);
        let places = engine::places(puppet, &pose, puppet.pixel_steps);
        let order = self.doc.members(Some(puppet.group));
        order.into_iter().rev().find(|layer| {
            let shown = self.shown_layer(*layer, &pose);
            let Some(pic) = s.pictures.iter().find(|pic| pic.layer == shown) else { return false };
            let at = if posed {
                match places.get(layer).and_then(|a| a.inverse()) {
                    Some(back) => back.apply(p),
                    None => return false,
                }
            } else {
                p
            };
            let (x, y) = ((at.x.floor() as i64) - pic.x, (at.y.floor() as i64) - pic.y);
            if x < 0 || y < 0 || x >= pic.width as i64 || y >= pic.height as i64 {
                return false;
            }
            let i = (y as usize * pic.width + x as usize) * 4 + 3;
            pic.rgba.get(i).is_some_and(|&a| a > 0)
        })
    }

    /// Each part's joint where the pose shown puts it (at rest outside the Pose step).
    fn joints_shown(&self) -> Vec<(LayerId, Vec2)> {
        let (Some(s), Some(puppet)) = (self.puppet.as_ref(), self.open_puppet()) else { return Vec::new() };
        let pose = if s.step == PuppetStep::Pose { puppet.pose.clone() } else { Pose::default() };
        let places = engine::places(puppet, &pose, puppet.pixel_steps);
        puppet
            .parts
            .iter()
            .map(|p| {
                let j = Vec2::new(p.joint[0], p.joint[1]);
                (p.layer, places.get(&p.layer).map_or(j, |a| a.apply(j)))
            })
            .collect()
    }

    /// Shows the open puppet alone for drawing: the group seen (at rest in Parts and Joints;
    /// hidden under the overlay's pose in Pose). Returns what to give back after.
    pub(crate) fn puppet_shows(&mut self) -> Option<(Option<LayerId>, LayerId, bool)> {
        let puppet = self.puppet.as_ref().map(|s| (s.group, s.step != PuppetStep::Pose));
        let background = self.background_tool.as_ref().map(|s| (s.layer(), false));
        let (group, rest) = puppet.or_else(|| self.pose_shows()).or(background)?;
        let was = (self.doc.solo, group, self.doc.layer(group).is_some_and(|l| l.visible));
        self.doc.solo = Some(group);
        self.doc.set_visible(group, rest);
        Some(was)
    }

    /// Whether layer `id` takes paint though its puppet's group is hidden: in the open puppet,
    /// outside the Pose step.
    pub(crate) fn puppet_paints(&self, id: LayerId) -> bool {
        self.puppet.as_ref().is_some_and(|s| {
            s.step != PuppetStep::Pose
                && self.doc.is_inside(id, s.group)
                && self.doc.layer(id).is_some_and(|l| l.visible)
        })
    }

    pub(crate) fn puppet_shown(&mut self, was: Option<(Option<LayerId>, LayerId, bool)>) {
        if let Some((solo, group, visible)) = was {
            self.doc.solo = solo;
            self.doc.set_visible(group, visible);
        }
    }
}

/// The name for a new part of `kind` among `taken` ("arm", then "arm 2"…).
fn part_name(kind: PartKind, taken: &[String]) -> String {
    let base = kind.name();
    if !taken.iter().any(|t| t == base) {
        return base.to_owned();
    }
    (2..).map(|n| format!("{base} {n}")).find(|n| !taken.contains(n)).unwrap_or_else(|| base.to_owned())
}

fn kind_from(name: &str) -> PartKind {
    PartKind::ALL.into_iter().find(|k| format!("{k:?}").eq_ignore_ascii_case(name)).unwrap_or(PartKind::Other)
}

impl CanvasSession {
    /// The layer menu's puppet row for layer `l`: Open Puppet on a puppet or a layer in one; Make
    /// a Puppet on a paint layer or group of an animation (on pixel art the pose tool took its
    /// place).
    pub(crate) fn puppet_row(&self, l: &crate::LayerInfo) -> Option<crate::LayerOptionRow> {
        let st = self.shared.lock();
        let id = LayerId(l.id);
        let row = |label: &str| crate::LayerOptionRow {
            option: crate::LayerOption::Puppet,
            label: label.to_owned(),
            enabled: true,
            switch_on: None,
        };
        if st.doc.puppets.iter().any(|p| p.group == id || st.doc.is_inside(id, p.group)) {
            return Some(row("Open Puppet"));
        }
        let paint = l.kind == crate::LayerType::Paint && !l.text && l.plugin_kind.is_none() && l.filter.is_none();
        let fits = paint || l.kind == crate::LayerType::Group;
        (fits && !l.locked && !st.doc.pixel_art && st.doc.animation.is_some()).then(|| row("Make a Puppet"))
    }

    /// The open puppet's touches: down at window point `at`.
    pub(crate) fn puppet_down(&self, at: (f32, f32)) {
        if self.background_down(at) {
            return;
        }
        if self.pose_down(at) {
            return;
        }
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let Some(p) = st.window_to_canvas(at.0, at.1) else { return };
        let zoom = st.view.map_or(1.0, |v| v.to_screen().scale_factor()).max(1e-3);
        let reach = DOT_REACH_PT * st.display_scale / zoom;
        let step = st.puppet.as_ref().map(|s| s.step);
        let near_dot = st
            .joints_shown()
            .into_iter()
            .map(|(l, j)| (l, (j - p).length()))
            .filter(|(_, d)| *d <= reach)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(l, _)| l);
        let grab = match step {
            Some(PuppetStep::Joints) => near_dot.map_or(Grab::Nothing, Grab::Joint),
            Some(PuppetStep::Pose) => {
                let Some(puppet) = st.open_puppet().cloned() else { return };
                let places = engine::places(&puppet, &puppet.pose, puppet.pixel_steps);
                let shifting = near_dot.or_else(|| st.part_at(p, true).filter(|l| Some(*l) == puppet.root()));
                match (shifting, st.part_at(p, true)) {
                    (Some(part), _) => {
                        // a nudge, in the parent's own turned frame
                        let parent = puppet.part(part).and_then(|x| x.parent).and_then(|q| places.get(&q).copied());
                        let to_local = parent
                            .map(|a| Affine { e: 0.0, f: 0.0, ..a })
                            .and_then(Affine::inverse)
                            .unwrap_or(Affine::IDENTITY);
                        let shift = puppet.pose.of(part).map_or([0.0, 0.0], |x| x.shift);
                        Grab::Shift { part, from: p, shift, to_local }
                    }
                    (None, Some(part)) => {
                        let joint = puppet.part(part).map_or(p, |x| Vec2::new(x.joint[0], x.joint[1]));
                        let joint = places.get(&part).map_or(joint, |a| a.apply(joint));
                        let turn = puppet.pose.of(part).map_or(0.0, |x| x.turn);
                        Grab::Turn { part, joint, from: p, turn }
                    }
                    (None, None) => Grab::Nothing,
                }
            }
            _ => Grab::Nothing,
        };
        if let Some(s) = st.puppet.as_mut() {
            s.grab = Some(grab);
            s.down = p;
            s.down_window = at;
            s.painting = false;
        }
    }

    /// The touch moved to window point `at`: what it took follows.
    pub(crate) fn puppet_move(&self, at: (f32, f32)) {
        if self.background_move(at) {
            return;
        }
        if self.pose_move(at) {
            return;
        }
        // in Parts, a drag paints the part being picked, as the Mask brush does
        let paint = {
            let mut st = self.shared.lock();
            match st.puppet.as_mut() {
                Some(s) if s.step == PuppetStep::Parts && s.picking => {
                    s.painting = true;
                    Some(s.down_window)
                }
                _ => None,
            }
        };
        match paint {
            Some(start) => self.mask_step(start, at, crate::SelectionJoin::Add, false),
            None => self.puppet_drag(at, false),
        }
    }

    fn puppet_drag(&self, at: (f32, f32), done: bool) {
        let (grab, p, group, whole) = {
            let st = self.shared.lock();
            let Some(s) = st.puppet.as_ref() else { return };
            let Some(p) = st.window_to_canvas(at.0, at.1) else { return };
            (s.grab.clone(), p, s.group, st.doc.pixel_art)
        };
        let snap = |v: f32| if whole { v.round() } else { v };
        let name = match grab {
            Some(Grab::Joint(_)) => "move joint",
            Some(Grab::Turn { .. } | Grab::Shift { .. }) => "pose",
            _ => return,
        };
        self.change_live(name, done, |d| {
            let Some(puppet) = d.puppets.iter_mut().find(|x| x.group == group) else { return false };
            match &grab {
                Some(Grab::Joint(part)) => {
                    let Some(part) = puppet.part_mut(*part) else { return false };
                    part.joint = if whole { [p.x.floor() + 0.5, p.y.floor() + 0.5] } else { [p.x, p.y] };
                    part.placed = true;
                }
                Some(Grab::Turn { part, joint, from, turn }) => {
                    let a0 = (from.y - joint.y).atan2(from.x - joint.x);
                    let a1 = (p.y - joint.y).atan2(p.x - joint.x);
                    let mut t = turn + (a1 - a0).to_degrees();
                    t = (t + 180.0).rem_euclid(360.0) - 180.0;
                    if whole {
                        t = t.round();
                    }
                    let Some(pp) = puppet.pose.of_mut(*part) else { return false };
                    pp.turn = t;
                }
                Some(Grab::Shift { part, from, shift, to_local }) => {
                    let delta = to_local.apply(p - *from);
                    let Some(pp) = puppet.pose.of_mut(*part) else { return false };
                    pp.shift = [snap(shift[0] + delta.x), snap(shift[1] + delta.y)];
                }
                _ => return false,
            }
            true
        });
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.draw_puppet_overlay(false);
        self.shared.frame(st);
    }

    /// The touch lifted at window point `at` (a tap when `tapped`).
    pub(crate) fn puppet_up(&self, at: (f32, f32), tapped: bool, cancelled: bool) {
        if self.background_up(at, tapped, cancelled) {
            return;
        }
        if self.pose_up(at, tapped, cancelled) {
            return;
        }
        let (step, picking, grab, painting, start) = {
            let st = self.shared.lock();
            let Some(s) = st.puppet.as_ref() else { return };
            (s.step, s.picking, s.grab.clone(), s.painting, s.down_window)
        };
        if cancelled {
            if painting {
                self.mask_cancel();
            }
            if let Some(s) = self.shared.lock().puppet.as_mut() {
                s.grab = None;
                s.painting = false;
            }
            return;
        }
        if painting {
            self.mask_step(start, at, crate::SelectionJoin::Add, true);
            if let Some(s) = self.shared.lock().puppet.as_mut() {
                s.painting = false;
            }
        } else if !tapped {
            self.puppet_drag(at, true);
        } else if step == PuppetStep::Parts && picking {
            self.puppet_pick(at);
        } else {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            if let Some(p) = st.window_to_canvas(at.0, at.1) {
                let part = st.part_at(p, step == PuppetStep::Pose);
                if let Some(part) = part {
                    let shown = st.open_puppet().map(|x| x.pose.clone()).map(|pose| st.shown_layer(part, &pose));
                    if let Some(s) = st.puppet.as_mut() {
                        s.current = Some(part);
                    }
                    if let Some(l) = shown {
                        st.doc.set_current(l);
                    }
                }
            }
            self.shared.frame(st);
        }
        let _ = grab;
        if let Some(s) = self.shared.lock().puppet.as_mut() {
            s.grab = None;
        }
    }

    /// Pick: the part under window point `at` (of the whole puppet at rest) joined to the
    /// selection: by its outlines on pixel art, else by its colour, when that finds a part rather
    /// than most of the puppet; otherwise a dab the painting brush's size, so a tap never takes
    /// the whole character.
    fn puppet_pick(&self, at: (f32, f32)) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let Some(p) = st.window_to_canvas(at.0, at.1) else { return };
        let (w, h) = (st.doc.width(), st.doc.height());
        let Some(rest) = st.puppet_rest_pixels() else { return };
        let (x, y) = (p.x.floor() as i64, p.y.floor() as i64);
        if x < 0 || y < 0 || x >= i64::from(w) || y >= i64::from(h) {
            return;
        }
        let solid = rest.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count().max(1);
        let part_sized = |mask: &[u8]| {
            let n = mask.iter().filter(|m| **m >= 128).count();
            n > 0 && n * 100 <= solid * PICK_MOST
        };
        let outlined = st.doc.pixel_art.then(|| engine::pick(&rest, w, h, x, y)).flatten().filter(|m| part_sized(m));
        let shape = match outlined {
            Some(data) => Mask { width: w, height: h, data },
            None => {
                let seed = (x as u32, y as u32);
                let flood = procraft_engine::selection::ColourFlood::new(w, h, &premultiplied(rest), seed)
                    .map(|f| f.mask(0.12))
                    .filter(|m| part_sized(&m.data));
                match flood {
                    Some(m) => m,
                    None => {
                        let mut m = Mask::empty(w, h);
                        crate::mask_brush::dab(&mut m, p, st.mask_stroke_radius(), st.doc.pixel_art, false);
                        m
                    }
                }
            }
        };
        let before = st.selection.clone();
        st.join(shape, crate::SelectionJoin::Add, false);
        st.record_selection(before, "Pick");
        self.shared.frame(st);
    }
}

#[uniffi::export]
impl CanvasSession {
    /// Whether group `layer` is a puppet.
    pub fn is_puppet(&self, layer: u64) -> bool {
        self.shared.lock().puppet_of(LayerId(layer)).is_some()
    }

    /// The puppet holding frame `frame`'s pose, if it was drawn from one (Frame options' Edit
    /// Pose).
    pub fn puppet_of_frame(&self, frame: u64) -> Option<u64> {
        let st = self.shared.lock();
        st.doc.puppets.iter().find(|p| p.frame_pose(LayerId(frame)).is_some()).map(|p| p.group.0)
    }

    /// The layer menu's puppet row: opens the puppet `layer` is or is in, or makes one from it.
    /// The puppet's group, none if none was made.
    pub fn puppet_from_layer(&self, layer: u64) -> Option<u64> {
        let open = {
            let st = self.shared.lock();
            let id = LayerId(layer);
            st.doc.puppets.iter().find(|p| p.group == id || st.doc.is_inside(id, p.group)).map(|p| p.group.0)
        };
        match open {
            Some(group) => self.open_puppet(group, None).then_some(group),
            None => self.make_puppet(layer),
        }
    }

    /// Whether the current frame was drawn from a puppet's pose (Frame options' Edit Pose).
    pub fn current_frame_posed(&self) -> bool {
        if self.frame_has_pose() {
            return true;
        }
        let st = self.shared.lock();
        let frame = animation::current_frame(&st.doc).and_then(|i| animation::frames(&st.doc).get(i).copied());
        frame.is_some_and(|f| st.doc.puppets.iter().any(|p| p.frame_pose(f).is_some()))
    }

    /// Edit Pose: puppet mode on the current frame's puppet at Pose, with its pose; Replace frame
    /// redraws it.
    pub fn edit_current_pose(&self) -> bool {
        if self.edit_frame_pose() {
            return true;
        }
        let (group, frame) = {
            let st = self.shared.lock();
            let Some(frame) =
                animation::current_frame(&st.doc).and_then(|i| animation::frames(&st.doc).get(i).copied())
            else {
                return false;
            };
            let Some(p) = st.doc.puppets.iter().find(|p| p.frame_pose(frame).is_some()) else { return false };
            (p.group, frame)
        };
        self.open_puppet(group.0, Some(frame.0))
    }

    /// Make a Puppet from paint layer or group `layer`: a paint layer's copy goes into a new
    /// hidden group, puppet mode opening at Parts; a group becomes the puppet as it is, opening at
    /// Joints. One undo step. The group's id.
    pub fn make_puppet(&self, layer: u64) -> Option<u64> {
        let layer = LayerId(layer);
        let group = {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            st.finish_stroke();
            st.settle();
            let kind = st.doc.layer(layer)?.kind;
            if st.puppet_of(layer).is_some() || st.doc.group_of(layer).is_some_and(|g| st.puppet_of(g).is_some()) {
                return None;
            }
            let frame = animation::current_frame(&st.doc).and_then(|i| animation::frames(&st.doc).get(i).copied());
            let before = st.doc.clone();
            let group = match kind {
                LayerKind::Paint => {
                    if !st.doc.has_room(2) {
                        return None;
                    }
                    let (copy, pairs) = st.doc.duplicate(layer)?;
                    let after_copy = st.doc.clone();
                    st.doc.set_current(copy);
                    let group = st.doc.group_chosen()?;
                    st.doc.rename(group, "Puppet");
                    st.doc.rename(copy, "body");
                    st.doc.set_visible(group, false);
                    st.doc.set_current(copy);
                    let puppet = Puppet::new(group, &st.doc);
                    st.doc.puppets.push(puppet);
                    if let Some(p) = st.doc.puppets.last_mut()
                        && let Some(part) = p.part_mut(copy)
                    {
                        part.kind = PartKind::Body;
                    }
                    if let Some(canvas) = st.canvas.as_mut() {
                        canvas.mark_steps();
                        canvas.name_next_step("make a puppet");
                        canvas.duplicate_layers(pairs, before);
                        canvas.name_next_step("make a puppet");
                        canvas.record_document(after_copy);
                        canvas.collapse_steps();
                    }
                    group
                }
                LayerKind::Group => {
                    st.doc.set_visible(layer, false);
                    let puppet = Puppet::new(layer, &st.doc);
                    st.doc.puppets.push(puppet);
                    if let Some(first) = st.doc.members(Some(layer)).last().copied() {
                        st.doc.set_current(first);
                    }
                    if let Some(canvas) = st.canvas.as_mut() {
                        canvas.name_next_step("make a puppet");
                        canvas.record_document(before);
                    }
                    layer
                }
                LayerKind::Mask => return None,
            };
            st.revision += 1;
            let step = if kind == LayerKind::Group { PuppetStep::Joints } else { PuppetStep::Parts };
            st.puppet = Some(PuppetSession {
                group,
                step,
                picking: true,
                current: None,
                pictures: Vec::new(),
                frame,
                ghost: None,
                gap: None,
                grab: None,
                down: Vec2::new(0.0, 0.0),
                down_window: (0.0, 0.0),
                painting: false,
                drawn: None,
            });
            group
        };
        self.puppet_opened();
        Some(group.0)
    }

    /// Opens puppet mode on puppet `group` (at Pose with frame `frame`'s pose when it was drawn
    /// from one: Edit Pose). False if it isn't a puppet.
    pub fn open_puppet(&self, group: u64, frame: Option<u64>) -> bool {
        {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            let group = LayerId(group);
            let Some(puppet) = st.puppet_of(group) else { return false };
            let frame_pose = frame.and_then(|f| puppet.frame_pose(LayerId(f)).cloned());
            let at = frame
                .map(LayerId)
                .or_else(|| animation::current_frame(&st.doc).and_then(|i| animation::frames(&st.doc).get(i).copied()));
            if let Some(pose) = frame_pose.clone()
                && let Some(p) = st.doc.puppets.iter_mut().find(|p| p.group == group)
            {
                p.pose = pose;
            }
            if let Some(first) = st.doc.members(Some(group)).last().copied() {
                let shown = st.puppet_of(group).map(|p| p.pose.clone()).map(|pose| st.shown_layer(first, &pose));
                st.doc.set_current(shown.unwrap_or(first));
            }
            let step = if frame_pose.is_some() { PuppetStep::Pose } else { PuppetStep::Joints };
            st.puppet = Some(PuppetSession {
                group,
                step,
                picking: true,
                current: None,
                pictures: Vec::new(),
                frame: at,
                ghost: None,
                gap: None,
                grab: None,
                down: Vec2::new(0.0, 0.0),
                down_window: (0.0, 0.0),
                painting: false,
                drawn: None,
            });
        }
        self.puppet_opened();
        true
    }

    /// Done: puppet mode closes, the group hidden again.
    pub fn close_puppet(&self) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if st.puppet.take().is_none() {
            return;
        }
        if let (Some(canvas), Some(gpu)) = (st.canvas.as_mut(), st.gpu.as_ref()) {
            let _ = canvas.set_overlay(gpu, None);
            canvas.invalidate();
        }
        // back to the frame worked on
        if let Some(frame) = animation::current_frame(&st.doc).and_then(|i| animation::frames(&st.doc).get(i).copied())
        {
            st.doc.set_current(frame);
        }
        st.revision += 1;
        drop(guard);
        self.set_touch_puppet(false);
        let mut guard = self.shared.lock();
        self.shared.frame(&mut guard);
    }

    /// What puppet mode shows; none when it isn't open.
    pub fn puppet_view(&self) -> Option<PuppetView> {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        // the overlay follows the pose (an undo, say)
        st.draw_puppet_overlay(false);
        let s = st.puppet.as_ref()?;
        let puppet = st.open_puppet()?;
        let pose = st.full_pose(puppet, &puppet.pose);
        let joints = st.joints_shown();
        let parts = st
            .doc
            .members(Some(puppet.group))
            .into_iter()
            .filter_map(|layer| {
                let part = puppet.part(layer)?;
                let swap = st.doc.layer(layer).is_some_and(|l| l.kind == LayerKind::Group);
                let at = joints.iter().find(|(l, _)| *l == layer).map_or(Vec2::new(0.0, 0.0), |(_, j)| *j);
                Some(PuppetPartView {
                    layer: layer.0,
                    name: st.doc.layer(layer).map(|l| l.name.clone()).unwrap_or_default(),
                    kind: format!("{:?}", part.kind),
                    parent: part.parent.map(|p| p.0),
                    x: at.x,
                    y: at.y,
                    root: part.parent.is_none(),
                    drawings: if swap {
                        st.doc.members(Some(layer)).into_iter().map(|l| l.0).collect()
                    } else {
                        Vec::new()
                    },
                    drawing: pose.of(layer).and_then(|p| p.drawing).map(|l| l.0),
                })
            })
            .collect();
        let ground = s.pictures.iter().map(|p| (p.y + p.height as i64) as f32).reduce(f32::max);
        Some(PuppetView {
            group: s.group.0,
            step: s.step,
            picking: s.picking,
            current: s.current.map(|l| l.0),
            parts,
            ground,
            gap: s.gap.as_ref().is_some_and(|(_, g)| g.iter().any(|&v| v)),
            has_selection: st.selection.as_ref().is_some_and(|m| !m.is_empty()),
            frame: s.frame.map(|f| f.0),
            frame_is_pose: s.frame.is_some_and(|f| puppet.frame_pose(f).is_some()),
            pixel_art: puppet.pixel_steps,
        })
    }

    /// Moves to step `step`.
    pub fn set_puppet_step(&self, step: PuppetStep) {
        {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            let Some(s) = st.puppet.as_mut() else { return };
            s.step = step;
            st.read_puppet_pictures();
            st.guess_puppet();
            st.draw_puppet_overlay(true);
            st.revision += 1;
            self.shared.frame(st);
        }
        self.set_touch_puppet(true);
    }

    /// Pick on or off (the Parts step): on, taps pick parts; off, the drawing tools paint.
    pub fn set_puppet_picking(&self, on: bool) {
        if let Some(s) = self.shared.lock().puppet.as_mut() {
            s.picking = on;
        }
        self.set_touch_puppet(true);
    }

    /// Part `part` becomes current (the layer the drawing tools paint on).
    pub fn set_puppet_current(&self, part: u64) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let part = LayerId(part);
        let Some(pose) = st.open_puppet().map(|p| p.pose.clone()) else { return };
        let shown = st.shown_layer(part, &pose);
        if let Some(s) = st.puppet.as_mut() {
            s.current = Some(part);
        }
        st.doc.set_current(shown);
        st.revision += 1;
        self.shared.frame(st);
    }

    /// Make a part: what's selected is cut from the layer it's on (the current part, or the
    /// biggest) into a new part of kind `kind` just above it. One undo step. Whether a part was
    /// made.
    pub fn puppet_make_part(&self, kind: String) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.finish_stroke();
        st.settle();
        let Some(group) = st.puppet.as_ref().map(|s| s.group) else { return false };
        let Some(mask) = st.selection.clone().filter(|m| !m.is_empty()) else { return false };
        // cut from the part holding most of what's selected
        let mut source = None;
        let mut most = 0usize;
        for m in st.doc.members(Some(group)) {
            if st.doc.layer(m).is_none_or(|l| l.kind != LayerKind::Paint || !l.visible) {
                continue;
            }
            let Some(px) = st.layer_pixels(m) else { continue };
            let held = px.as_chunks::<4>().0.iter().zip(&mask.data).filter(|(p, m)| p[3] > 0 && **m >= 128).count();
            if held > most {
                most = held;
                source = Some(m);
            }
        }
        let Some(source) = source else { return false };
        if !st.doc.has_room(1) {
            return false;
        }
        let (w, h) = (st.doc.width(), st.doc.height());
        let Some(pixels) = st.layer_pixels(source) else { return false };
        let hard = st.doc.pixel_art;
        let mut part = pixels.clone();
        let mut rest = pixels;
        let mut cut = vec![0u8; w as usize * h as usize];
        for (i, ((pp, rp), m)) in part
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(rest.as_chunks_mut::<4>().0.iter_mut())
            .zip(&mask.data)
            .enumerate()
        {
            let keep = if hard { if *m >= 128 { 255 } else { 0 } } else { u32::from(*m) };
            if keep > 0
                && rp[3] > 0
                && let Some(c) = cut.get_mut(i)
            {
                *c = 255;
            }
            // premultiplied: scaling every channel scales the alpha with it
            for (pc, rc) in pp.iter_mut().zip(rp.iter_mut()) {
                *pc = ((u32::from(*pc) * keep + 127) / 255) as u8;
                *rc = ((u32::from(*rc) * (255 - keep) + 127) / 255) as u8;
            }
        }
        if !part.as_chunks::<4>().0.iter().any(|p| p[3] > 0) {
            return false;
        }
        let kind = kind_from(&kind);
        let taken: Vec<String> = st.doc.layers().iter().map(|l| l.name.clone()).collect();
        let name = part_name(kind, &taken);
        let before = st.doc.clone();
        st.doc.set_current(source);
        let made = st.doc.add_layer();
        st.doc.rename(made, &name);
        st.doc.puppets = std::mem::take(&mut st.doc.puppets).into_iter().filter_map(|p| p.repaired(&st.doc)).collect();
        if let Some(p) = st.doc.puppets.iter_mut().find(|p| p.group == group)
            && let Some(x) = p.part_mut(made)
        {
            x.kind = kind;
        }
        let full = IRect::from_size(w, h);
        let gap = engine::gap(&straight(rest.clone()), &cut, w, h, hard);
        if let Some(canvas) = st.canvas.as_mut() {
            canvas.name_next_step("make a part");
            canvas.write_layer_parts_and_document(vec![(source, full, rest), (made, full, part)], before);
        }
        // the selection goes, ready for the next part
        st.selection = None;
        if let Some(s) = st.puppet.as_mut() {
            s.gap = Some((source, gap));
            s.current = Some(made);
        }
        st.doc.set_current(made);
        st.revision += 1;
        st.show_selection();
        st.read_puppet_pictures();
        st.guess_puppet();
        self.shared.frame(st);
        true
    }

    /// Fill behind: the gap the last part left, filled from the rest's own colours. One undo step.
    pub fn puppet_fill_behind(&self) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let Some((layer, gap)) = st.puppet.as_mut().and_then(|s| s.gap.take()) else { return false };
        let (w, h) = (st.doc.width(), st.doc.height());
        let Some(pixels) = st.layer_pixels(layer) else { return false };
        let mut rest = straight(pixels);
        if engine::fill(&mut rest, &gap, w, h) == 0 {
            return false;
        }
        if let Some(canvas) = st.canvas.as_mut() {
            canvas.name_next_step("fill behind");
            canvas.write_layer(layer, premultiplied(rest));
        }
        st.revision += 1;
        st.read_puppet_pictures();
        self.shared.frame(st);
        true
    }

    /// The gap the last part left, as the selection (grown by 2 pixels): for Fill with AI.
    pub fn puppet_select_gap(&self) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let Some((layer, gap)) = st.puppet.as_ref().and_then(|s| s.gap.clone()) else { return false };
        let (w, h) = (st.doc.width() as usize, st.doc.height() as usize);
        let mut data = vec![0u8; w * h];
        for y in 0..h {
            for x in 0..w {
                if gap.get(y * w + x) != Some(&true) {
                    continue;
                }
                for dy in -2i64..=2 {
                    for dx in -2i64..=2 {
                        let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                        if nx >= 0
                            && ny >= 0
                            && (nx as usize) < w
                            && (ny as usize) < h
                            && let Some(d) = data.get_mut(ny as usize * w + nx as usize)
                        {
                            *d = 255;
                        }
                    }
                }
            }
        }
        let before = st.selection.clone();
        st.selection = Some(Mask { width: w as u32, height: h as u32, data });
        st.record_selection(before, "Select the gap");
        st.doc.set_current(layer);
        self.shared.frame(st);
        true
    }

    /// Part `part` hangs from `parent` (none: it becomes the root, the old root hanging from it).
    pub fn puppet_set_parent(&self, part: u64, parent: Option<u64>) -> bool {
        let group = self.shared.lock().puppet.as_ref().map(|s| s.group);
        let Some(group) = group else { return false };
        let done = self
            .change("hang a part", |d| {
                let p = d.puppets.iter_mut().find(|p| p.group == group)?;
                match parent {
                    None => p.make_root(LayerId(part)),
                    Some(q) => {
                        // no loops: not from one of its own
                        let mut at = Some(LayerId(q));
                        let mut steps = 0;
                        while let Some(a) = at {
                            if a == LayerId(part) || steps > 256 {
                                return None;
                            }
                            at = p.part(a).and_then(|x| x.parent);
                            steps += 1;
                        }
                        p.part_mut(LayerId(part))?.parent = Some(LayerId(q));
                    }
                }
                if let Some(x) = p.part_mut(LayerId(part)) {
                    x.placed = true;
                }
                Some(())
            })
            .is_some();
        let mut guard = self.shared.lock();
        guard.draw_puppet_overlay(true);
        done
    }

    /// Part `part`'s kind is now `kind`.
    pub fn puppet_set_kind(&self, part: u64, kind: String) -> bool {
        let group = self.shared.lock().puppet.as_ref().map(|s| s.group);
        let Some(group) = group else { return false };
        self.change("part kind", |d| {
            let p = d.puppets.iter_mut().find(|p| p.group == group)?;
            p.part_mut(LayerId(part))?.kind = kind_from(&kind);
            Some(())
        })
        .is_some()
    }

    /// Add a drawing: part `part` becomes a swap part (a group of drawings), its showing drawing
    /// copied as a new one to change, which becomes current. One undo step.
    pub fn puppet_add_drawing(&self, part: u64) -> bool {
        let part = LayerId(part);
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.finish_stroke();
        st.settle();
        let Some(group) = st.puppet.as_ref().map(|s| s.group) else { return false };
        if st.puppet_of(group).and_then(|p| p.part(part)).is_none() || !st.doc.has_room(2) {
            return false;
        }
        let before = st.doc.clone();
        let swap = st.doc.layer(part).is_some_and(|l| l.kind == LayerKind::Group);
        let pose = st.puppet_of(group).map(|p| p.pose.clone()).unwrap_or_default();
        let from = st.shown_layer(part, &pose);
        let Some((copy, pairs)) = st.doc.duplicate(from) else { return false };
        let n = if swap { st.doc.members(Some(part)).len() } else { 2 };
        let base = st.doc.layer(part).map(|l| l.name.clone()).unwrap_or_default();
        st.doc.rename(copy, &format!("{base} {n}"));
        let after_copy = st.doc.clone();
        if !swap {
            // the part's layer and its copy into a group that takes the part's place
            st.doc.set_current(from);
            st.doc.toggle_pick(copy);
            let Some(new_group) = st.doc.group_chosen() else { return false };
            st.doc.rename(new_group, &base);
            if let Some(p) = st.doc.puppets.iter_mut().find(|p| p.group == group) {
                for x in &mut p.parts {
                    if x.layer == part {
                        x.layer = new_group;
                    }
                    if x.parent == Some(part) {
                        x.parent = Some(new_group);
                    }
                }
                let retag = |pose: &mut Pose| {
                    for pp in &mut pose.0 {
                        if pp.layer == part {
                            pp.layer = new_group;
                            pp.drawing = Some(copy);
                        }
                    }
                };
                retag(&mut p.pose);
                for f in &mut p.frames {
                    for pp in &mut f.pose.0 {
                        if pp.layer == part {
                            pp.layer = new_group;
                            pp.drawing = Some(from);
                        }
                    }
                }
            }
            if let Some(s) = st.puppet.as_mut() {
                s.current = Some(new_group);
            }
        } else if let Some(p) = st.doc.puppets.iter_mut().find(|p| p.group == group)
            && let Some(pp) = p.pose.of_mut(part)
        {
            pp.drawing = Some(copy);
        }
        // the drawing shown is the one seen; the others wait hidden in the part
        st.doc.set_visible(from, false);
        st.doc.set_current(copy);
        if let Some(canvas) = st.canvas.as_mut() {
            canvas.mark_steps();
            canvas.name_next_step("add a drawing");
            canvas.duplicate_layers(pairs, before);
            if !swap {
                canvas.name_next_step("add a drawing");
                canvas.record_document(after_copy);
            }
            canvas.collapse_steps();
        }
        st.revision += 1;
        st.read_puppet_pictures();
        self.shared.frame(st);
        true
    }

    /// Swap part `part` shows drawing `drawing` in the pose.
    pub fn puppet_set_drawing(&self, part: u64, drawing: u64) -> bool {
        let group = self.shared.lock().puppet.as_ref().map(|s| s.group);
        let Some(group) = group else { return false };
        let done = self
            .change("pose", |d| {
                if d.group_of(LayerId(drawing)) != Some(LayerId(part)) {
                    return None;
                }
                let p = d.puppets.iter_mut().find(|p| p.group == group)?;
                p.pose.of_mut(LayerId(part))?.drawing = Some(LayerId(drawing));
                for m in d.members(Some(LayerId(part))) {
                    d.set_visible(m, m == LayerId(drawing));
                }
                Some(())
            })
            .is_some();
        let mut guard = self.shared.lock();
        guard.draw_puppet_overlay(true);
        done
    }

    /// Rest: every part back as drawn. One undo step.
    pub fn puppet_rest(&self) -> bool {
        self.puppet_pose_change("rest", |p, _| {
            for pp in &mut p.pose.0 {
                pp.turn = 0.0;
                pp.shift = [0.0, 0.0];
            }
        })
    }

    /// Mirror: left and right swapped (partners by name, "arm" and "arm 2"). One undo step.
    pub fn puppet_mirror(&self) -> bool {
        self.puppet_pose_change("mirror", |p, d| {
            let names: Vec<(LayerId, String)> = p
                .parts
                .iter()
                .map(|x| (x.layer, d.layer(x.layer).map(|l| l.name.clone()).unwrap_or_default()))
                .collect();
            p.pose = engine::mirrored(&p.pose, &engine::partners(&names));
        })
    }

    /// Add as frame: the pose drawn into a new frame after the frame worked on (in the same
    /// animation), which becomes the frame poses go after; kept as a pose frame. The canvas grows
    /// first where the pose reaches past it (its own undo step). The new frame's id.
    pub fn puppet_add_frame(&self) -> Option<u64> {
        self.puppet_grow_to_fit();
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.finish_stroke();
        st.settle();
        let group = st.puppet.as_ref()?.group;
        let pixels = premultiplied(st.puppet_frame_pixels()?);
        if !st.doc.has_room(1) {
            return None;
        }
        let (w, h) = (st.doc.width(), st.doc.height());
        let before = st.doc.clone();
        if st.doc.animation.is_none() {
            st.doc.animation = Some(procraft_engine::animation::Animation::starting(false, st.doc.pixel_art));
        }
        let after = st.puppet.as_ref().and_then(|s| s.frame).filter(|f| st.doc.layer(*f).is_some());
        let made = st.doc.add_layer();
        let place = match after {
            Some(f) => Place::Above(f),
            None => match st.doc.members(None).into_iter().rfind(|l| *l != group && *l != made) {
                Some(top) => Place::Above(top),
                None => Place::Bottom,
            },
        };
        st.doc.move_to(made, place);
        let count = st.puppet_of(group).map_or(0, |p| p.frames.len()) + 1;
        st.doc.rename(made, &format!("Pose {count}"));
        let pose = st.puppet_of(group).map(|p| p.pose.clone()).unwrap_or_default();
        if let Some(p) = st.doc.puppets.iter_mut().find(|p| p.group == group) {
            p.keep_frame(made, pose);
        }
        // the current layer stays the part being posed
        st.doc.set_current(before.current());
        if let Some(canvas) = st.canvas.as_mut() {
            canvas.name_next_step("add pose as frame");
            canvas.write_layer_parts_and_document(vec![(made, IRect::from_size(w, h), pixels)], before);
        }
        if let Some(s) = st.puppet.as_mut() {
            s.frame = Some(made);
        }
        st.revision += 1;
        st.read_puppet_ghost();
        st.draw_puppet_overlay(true);
        self.shared.frame(st);
        Some(made.0)
    }

    /// Replace frame: the frame poses go after, redrawn from the pose (when it was drawn from
    /// this puppet). One undo step.
    pub fn puppet_replace_frame(&self) -> bool {
        self.puppet_grow_to_fit();
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.finish_stroke();
        st.settle();
        let Some(group) = st.puppet.as_ref().map(|s| s.group) else { return false };
        let Some(frame) = st.puppet.as_ref().and_then(|s| s.frame) else { return false };
        if st.puppet_of(group).and_then(|p| p.frame_pose(frame)).is_none() {
            return false;
        }
        let Some(pixels) = st.puppet_frame_pixels().map(premultiplied) else { return false };
        let (w, h) = (st.doc.width(), st.doc.height());
        let before = st.doc.clone();
        let pose = st.puppet_of(group).map(|p| p.pose.clone()).unwrap_or_default();
        if let Some(p) = st.doc.puppets.iter_mut().find(|p| p.group == group) {
            p.keep_frame(frame, pose);
        }
        if let Some(canvas) = st.canvas.as_mut() {
            canvas.name_next_step("replace frame");
            canvas.write_layer_parts_and_document(vec![(frame, IRect::from_size(w, h), pixels)], before);
        }
        st.revision += 1;
        self.shared.frame(st);
        true
    }
}

impl CanvasSession {
    /// The pictures read, the joints guessed and the frame before read as the ghost.
    fn puppet_opened(&self) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.read_puppet_pictures();
        st.guess_puppet();
        st.read_puppet_ghost();
        st.draw_puppet_overlay(true);
        st.revision += 1;
        drop(guard);
        self.set_touch_puppet(true);
        let mut guard = self.shared.lock();
        self.shared.frame(&mut guard);
    }

    fn puppet_pose_change(&self, name: &str, f: impl FnOnce(&mut Puppet, &Document)) -> bool {
        let group = self.shared.lock().puppet.as_ref().map(|s| s.group);
        let Some(group) = group else { return false };
        let done = self
            .change(name, |d| {
                let doc = d.clone();
                let p = d.puppets.iter_mut().find(|p| p.group == group)?;
                let was = p.pose.clone();
                f(p, &doc);
                (p.pose != was).then_some(())
            })
            .is_some();
        let mut guard = self.shared.lock();
        guard.draw_puppet_overlay(true);
        done
    }

    /// The canvas grown where the pose shown reaches past it (with room to spare; within a pixel
    /// art canvas's largest size). Whether it grew.
    fn puppet_grow_to_fit(&self) -> bool {
        let (reach, w, h, pixel_art) = {
            let mut st = self.shared.lock();
            let Some(reach) = st.puppet_reach() else { return false };
            (reach, st.doc.width() as i32, st.doc.height() as i32, st.doc.pixel_art)
        };
        const ROOM: i32 = 4;
        let full = IRect::new(0, 0, w, h);
        if reach.intersect(full) == reach {
            return false;
        }
        let mut to = full;
        if reach.x0 < 0 {
            to.x0 = reach.x0 - ROOM;
        }
        if reach.y0 < 0 {
            to.y0 = reach.y0 - ROOM;
        }
        if reach.x1 > w {
            to.x1 = reach.x1 + ROOM;
        }
        if reach.y1 > h {
            to.y1 = reach.y1 + ROOM;
        }
        if pixel_art {
            let most = procraft_engine::pixel::MOST_EDGE;
            if to.width() > most || to.height() > most {
                return false;
            }
        }
        let grew = self.crop_canvas(
            to.x0 as f32,
            to.y0 as f32,
            to.width() as f32,
            to.height() as f32,
            0.0,
            false,
            to.width(),
            to.height(),
        );
        if grew {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            st.read_puppet_pictures();
            st.read_puppet_ghost();
        }
        grew
    }

    /// Sets whether the canvas's touches go to the open puppet: in Joints and Pose, and in Parts
    /// while Pick is on.
    fn set_touch_puppet(&self, open: bool) {
        let takes =
            open && self.shared.lock().puppet.as_ref().is_some_and(|s| s.step != PuppetStep::Parts || s.picking);
        self.set_touch_puppet_takes(takes);
    }
}

impl State {
    /// The frame poses go after, read as the ghost under the pose.
    fn read_puppet_ghost(&mut self) {
        let frame = self.puppet.as_ref().and_then(|s| s.frame).filter(|f| self.doc.layer(*f).is_some());
        let ghost = frame.and_then(|f| self.layer_pixels(f)).map(straight);
        if let Some(s) = self.puppet.as_mut() {
            s.ghost = ghost;
            s.drawn = None;
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::expect_used)]
    use super::*;
    use crate::tests::session;

    fn paint(s: &CanvasSession, layer: u64, rects: &[([u32; 4], [u8; 4])]) {
        let (w, h) = {
            let st = s.shared.lock();
            (st.doc.width(), st.doc.height())
        };
        let mut px = vec![0u8; (w * h * 4) as usize];
        for &([x0, y0, x1, y1], c) in rects {
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * w + x) * 4) as usize;
                    px[i..i + 4].copy_from_slice(&c);
                }
            }
        }
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        canvas.upload_layer(gpu, LayerId(layer), &px).unwrap();
    }

    const INK: [u8; 4] = [20, 20, 30, 255];
    const SHIRT: [u8; 4] = [200, 60, 50, 255];
    const SKIN: [u8; 4] = [90, 170, 60, 255];

    #[test]
    fn a_puppet_from_a_layer_splits_poses_and_adds_frames() {
        let Some(s) = session(48, 48) else { return };
        s.shared.lock().doc.pixel_art = true;
        let layer = s.shared.lock().doc.current().0;
        // a body with an outlined arm on its right
        paint(
            &s,
            layer,
            &[([16, 16, 28, 36], INK), ([17, 17, 27, 35], SHIRT), ([28, 18, 40, 22], INK), ([29, 19, 39, 21], SKIN)],
        );
        let layers_before = s.shared.lock().doc.layers().len();
        let group = s.make_puppet(layer).unwrap();
        assert!(s.is_puppet(group));
        assert_eq!(s.shared.lock().doc.layers().len(), layers_before + 2, "a group and the copy");
        assert!(!s.shared.lock().doc.layer(LayerId(group)).unwrap().visible, "hidden: not a frame");
        let view = s.puppet_view().unwrap();
        assert_eq!(view.step, PuppetStep::Parts);
        assert_eq!(view.parts.len(), 1);
        // pick the arm by tapping it (the view is the canvas's own pixels in a test session)
        let at = {
            let st = s.shared.lock();
            st.view.map(|v| v.to_screen().apply(Vec2::new(34.5, 20.5))).unwrap()
        };
        s.puppet_pick((at.x, at.y));
        assert!(s.puppet_view().unwrap().has_selection);
        assert!(s.puppet_make_part("Arm".to_owned()));
        let view = s.puppet_view().unwrap();
        assert_eq!(view.parts.len(), 2);
        let arm = view.parts.iter().find(|p| p.name == "arm").unwrap();
        let body = view.parts.iter().find(|p| p.name == "body").unwrap();
        assert_eq!(arm.parent, Some(body.layer), "the arm hangs from the body");
        assert!((26.0..31.0).contains(&arm.x), "its joint where they meet: {}", arm.x);
        // pose: the arm turned down, added as a frame
        s.set_puppet_step(PuppetStep::Pose);
        let group_id = LayerId(group);
        {
            let mut st = s.shared.lock();
            let p = st.doc.puppets.iter_mut().find(|p| p.group == group_id).unwrap();
            p.pose.of_mut(LayerId(arm.layer)).unwrap().turn = 90.0;
        }
        let frame = s.puppet_add_frame().unwrap();
        assert_eq!(s.puppet_of_frame(frame), Some(group));
        let px = s.copy_layer_contents(frame).unwrap().rgba;
        let at = |x: usize, y: usize| px[(y * 48 + x) * 4 + 3];
        assert!(at(34, 20) == 0, "the arm no longer sticks out");
        assert!(at(29, 30) > 0, "it hangs down");
        // one undo takes the frame away
        s.undo();
        assert!(s.shared.lock().doc.layer(LayerId(frame)).is_none());
        s.close_puppet();
        assert!(s.puppet_view().is_none());
    }

    fn screen(s: &CanvasSession, x: f32, y: f32) -> (f32, f32) {
        let st = s.shared.lock();
        let p = st.view.map(|v| v.to_screen().apply(Vec2::new(x, y))).unwrap();
        (p.x, p.y)
    }

    fn touch(x: f32, y: f32, ms: f64) -> Vec<crate::PenSample> {
        vec![crate::PenSample { x, y, pressure: 1.0, tilt: 0.0, orientation: 0.0, time_ms: ms, roll: 0.0 }]
    }

    /// A body high on the canvas with an arm out to its right, the arm made a part.
    fn armed() -> Option<(std::sync::Arc<CanvasSession>, u64, u64)> {
        let s = session(48, 960)?;
        s.shared.lock().doc.pixel_art = true;
        let layer = s.shared.lock().doc.current().0;
        paint(
            &s,
            layer,
            &[([16, 4, 28, 24], INK), ([17, 5, 27, 23], SHIRT), ([28, 5, 40, 9], INK), ([29, 6, 39, 8], SKIN)],
        );
        let group = s.make_puppet(layer)?;
        let at = screen(&s, 35.5, 6.5);
        s.puppet_pick(at);
        assert!(s.puppet_make_part("Arm".to_owned()));
        let arm = s.puppet_view()?.parts.iter().find(|p| p.name == "arm")?.layer;
        Some((s, group, arm))
    }

    #[test]
    fn on_a_sprite_without_outlines_a_tap_takes_a_patch_and_a_drag_paints_the_part() {
        let Some(s) = session(48, 960) else { return };
        s.shared.lock().doc.pixel_art = true;
        let layer = s.shared.lock().doc.current().0;
        // one colour throughout: nothing tells the arm from the body
        paint(&s, layer, &[([16, 4, 28, 24], SKIN), ([28, 5, 40, 9], SKIN)]);
        s.make_puppet(layer).unwrap();
        let selected = |s: &CanvasSession| {
            s.shared.lock().selection.as_ref().map_or(0, |m| m.data.iter().filter(|v| **v >= 128).count())
        };
        let at = screen(&s, 36.5, 6.5);
        s.puppet_pick(at);
        let tapped = selected(&s);
        assert!(tapped > 0 && tapped * 100 <= (12 * 20 + 12 * 4) * 40, "a patch, not the whole: {tapped}");
        s.shared.lock().selection = None;
        // a drag along the arm paints it
        let (a, b) = (screen(&s, 30.0, 7.0), screen(&s, 39.0, 7.0));
        s.touch_down(1, crate::PointerKind::Finger, touch(a.0, a.1, 0.0));
        s.touch_move(1, touch((a.0 + b.0) / 2.0, a.1, 30.0));
        s.touch_move(1, touch(b.0, b.1, 60.0));
        s.touch_up(1, touch(b.0, b.1, 90.0));
        let mask = s.shared.lock().selection.clone().unwrap();
        assert!(mask.data[7 * 48 + 35] >= 128 && mask.data[20 * 48 + 20] == 0, "the arm, not the body");
        assert!(s.puppet_make_part("Arm".to_owned()));
        assert_eq!(s.puppet_view().unwrap().parts.len(), 2);
    }

    #[test]
    fn a_drag_turns_a_part_round_its_joint_as_one_undo_step() {
        let Some((s, group, arm)) = armed() else { return };
        s.set_puppet_step(PuppetStep::Pose);
        let joint = {
            let v = s.puppet_view().unwrap();
            let a = v.parts.iter().find(|p| p.layer == arm).unwrap();
            (a.x, a.y)
        };
        // from the arm's tip round to straight below its joint
        let from = screen(&s, 38.5, 6.5);
        let to = screen(&s, joint.0, joint.1 + 10.0);
        s.touch_down(1, crate::PointerKind::Finger, touch(from.0, from.1, 0.0));
        let mut out = s.touch_move(1, touch((from.0 + to.0) / 2.0 + 4.0, (from.1 + to.1) / 2.0, 30.0));
        out.extend(s.touch_move(1, touch(to.0, to.1, 60.0)));
        out.extend(s.touch_up(1, touch(to.0, to.1, 90.0)));
        assert!(out.contains(&crate::TouchCommand::PuppetChanged), "{out:?}");
        let turn = {
            let st = s.shared.lock();
            st.puppet_of(LayerId(group)).unwrap().pose.of(LayerId(arm)).unwrap().turn
        };
        assert!((turn - 90.0).abs() < 8.0, "turned down: {turn}");
        assert_eq!(turn, turn.round(), "whole degrees on pixel art");
        s.undo();
        let turn = s.shared.lock().puppet_of(LayerId(group)).unwrap().pose.of(LayerId(arm)).unwrap().turn;
        assert_eq!(turn, 0.0, "one undo puts it back");
    }

    #[test]
    fn a_drawing_added_swaps_and_a_pose_past_the_edge_grows_the_canvas() {
        let Some((s, group, arm)) = armed() else { return };
        assert!(s.puppet_add_drawing(arm));
        let view = s.puppet_view().unwrap();
        let swap = view.parts.iter().find(|p| p.name == "arm").unwrap();
        assert_eq!(swap.drawings.len(), 2, "{swap:?}");
        assert_ne!(swap.layer, arm, "the part is now a group of drawings");
        let (first, second) = (swap.drawings[0], swap.drawings[1]);
        assert_eq!(swap.drawing, Some(second), "the new drawing shows");
        assert!(s.puppet_set_drawing(swap.layer, first));
        {
            let st = s.shared.lock();
            assert!(st.doc.layer(LayerId(first)).unwrap().visible && !st.doc.layer(LayerId(second)).unwrap().visible);
        }
        // the arm turned up past the top: the canvas grows to take it
        s.set_puppet_step(PuppetStep::Pose);
        {
            let mut st = s.shared.lock();
            let p = st.doc.puppets.iter_mut().find(|p| p.group == LayerId(group)).unwrap();
            p.pose.of_mut(LayerId(swap.layer)).unwrap().turn = -90.0;
        }
        let frame = s.puppet_add_frame().unwrap();
        let (w, h) = {
            let st = s.shared.lock();
            (st.doc.width(), st.doc.height())
        };
        assert_eq!(w, 48);
        assert!(h > 48, "grew upwards: {h}");
        let px = s.copy_layer_contents(frame).unwrap().rgba;
        let top = (0..h as usize).find(|y| (0..w as usize).any(|x| px[(y * w as usize + x) * 4 + 3] > 0)).unwrap();
        assert!(top <= 4, "the arm reaches near the new top: {top}");
        assert_eq!(s.puppet_of_frame(frame), Some(group));
    }
}
