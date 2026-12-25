//! Scripts an AI agent (or anything else) hands the app: a JSON list of steps from a fixed set of
//! commands, run on the open artwork as one step undo takes back. See `docs/agent.md`.
//!
//! The history keeps a hundred steps and only so many bytes, fewer than a long script could make,
//! and a step it let go could not be taken back. So a script makes few: what it draws gathers in
//! memory (a [`Part`] a layer) and what it changes of the layers gathers as one change not settled,
//! both written together only when the picture itself is wanted (`look`, a copy) and at the end.

mod draw;
mod steps;

use std::collections::HashMap;

use procraft_engine::document::{LayerId, LayerKind};
use procraft_engine::geom::IRect;
use serde_json::{Value, json};

use crate::layers::{LayerType, ThumbnailImage};
use crate::{CanvasSession, State};
use draw::Part;
use steps::{LayerRef, Rework, Script, Shape, Step};

/// What undo calls a script that has no name.
const UNNAMED: &str = "AI agent";
/// The most steps a script may add to the history, well within the hundred it keeps.
const MOST_RECORDED: u64 = 60;
/// The most bytes of drawing gathered before it is written.
const MOST_GATHERED: usize = 256 << 20;
/// The most bytes of pictures in an answer.
const MOST_PICTURES: usize = 64 << 20;
/// What the part of a layer read is rounded out to, pixels.
const TILE: i32 = 64;

/// One script at a time: two at once would join in one step, and one failing would take back both.
static RUNNING: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

/// Runs `script` on `session` and gives the answer as JSON (`docs/agent.md` has both). It never
/// panics: a script that doesn't read, or a step that fails, is said in the answer. A long call,
/// not for the main thread.
pub fn run_agent_script(session: &CanvasSession, script: &str) -> String {
    let (error, results) = match steps::read(script) {
        Ok(script) => run(session, &script),
        Err(why) => (Some(why), Vec::new()),
    };
    match error {
        None => json!({"ok": true, "results": results}),
        Some(why) => json!({"ok": false, "error": why, "results": results}),
    }
    .to_string()
}

/// Runs a script read; gives what went wrong, if anything did, and each step's result.
fn run(session: &CanvasSession, script: &Script) -> (Option<String>, Vec<Value>) {
    let _one = RUNNING.lock();
    if let Err(why) = ready(session) {
        return (Some(why), Vec::new());
    }
    // no stroke, undo or redo until this goes, which makes what the script did one step
    let step = session.plugin_step();
    let start = {
        let mut st = session.shared.lock();
        st.flush();
        st.canvas.as_ref().map_or(0, |c| c.steps_made())
    };
    let name = script.name.as_deref().unwrap_or(UNNAMED);
    let mut run = Run { session, name, start, gathered: HashMap::new(), known: HashMap::new(), written: 0, sent: 0 };
    let mut results = Vec::new();
    let mut error = None;
    for (at, (word, step)) in script.steps.iter().enumerate() {
        match run.step(step) {
            Ok(result) => results.push(result),
            Err(why) => {
                error = Some(steps::at_step(at, word, &why));
                break;
            }
        }
    }
    if error.is_none() {
        error = run.write().err();
    }
    if error.is_some() {
        run.take_back();
    }
    drop(step);
    (error, results)
}

/// Whether the artwork can be worked on now, what was still open on it kept first.
fn ready(session: &CanvasSession) -> Result<(), String> {
    {
        let st = session.shared.lock();
        if st.canvas.is_none() || st.gpu.is_none() {
            return Err("the artwork isn't shown yet".to_owned());
        }
        if st.scene_shown() || st.plugin_artwork.is_some() {
            return Err("a script can't work on this kind of artwork".to_owned());
        }
        if st.puppet.is_some() || st.pose_tool.is_some() || st.background_tool.is_some() || st.adjusting {
            return Err("a tool is open on the artwork; close it first".to_owned());
        }
        if st.plugin_stepping > 0 {
            return Err("a plugin is changing the artwork; try again".to_owned());
        }
    }
    session.text_end(true);
    session.await_pour();
    let mut st = session.shared.lock();
    st.finish_stroke();
    st.settle();
    Ok(())
}

/// A script being run.
struct Run<'a> {
    session: &'a CanvasSession,
    name: &'a str,
    /// How many steps the history had ever made before it.
    start: u64,
    /// What it drew that isn't on the canvas yet, by layer.
    gathered: HashMap<LayerId, Part>,
    /// The layers it named with `as`.
    known: HashMap<String, LayerId>,
    /// The bytes its steps so far take in the history, and those of the pictures it gave.
    written: u64,
    sent: usize,
}

impl Run<'_> {
    fn step(&mut self, step: &Step) -> Result<Value, String> {
        match step {
            Step::Info => return Ok(self.info()),
            Step::Look { layer, max } => return self.look(layer.as_ref(), *max),
            Step::AddLayer { name, known_as } => {
                let added = self.change(|d| {
                    if !d.has_room(1) {
                        return None;
                    }
                    d.clear_picks();
                    let id = d.add_layer();
                    if let Some(name) = name {
                        d.rename(id, name);
                    }
                    Some(id)
                });
                let id = added.ok_or_else(|| "the artwork has no room for another layer".to_owned())?;
                return Ok(self.made(id, known_as.as_ref()));
            }
            Step::Duplicate { layer, name, known_as } => {
                let id = self.layer(layer)?;
                self.write()?;
                self.room_for(0)?;
                let copy = self.session.duplicated(id.0, self.name, |d, copy| {
                    if let Some(name) = name {
                        d.rename(copy, name);
                    }
                });
                let id = copy.ok_or_else(|| "the artwork has no room for a copy of the layer".to_owned())?;
                return Ok(self.made(LayerId(id), known_as.as_ref()));
            }
            Step::SelectLayer(layer) => {
                let id = self.layer(layer)?;
                self.change(|d| {
                    d.clear_picks();
                    d.set_current(id).then_some(())
                })
                .ok_or_else(|| "the layer can't be made the current one".to_owned())?;
            }
            Step::NameLayer(layer, name) => {
                let id = self.layer(layer)?;
                if self.session.shared.lock().doc.is_locked(id) {
                    return Err("the layer is locked".to_owned());
                }
                self.change(|d| d.rename(id, name).then_some(()));
            }
            Step::Opacity(layer, value) => {
                let id = self.layer(layer)?;
                self.change(|d| d.set_opacity(id, *value).then_some(()));
            }
            Step::Visible(layer, on) => {
                let id = self.layer(layer)?;
                self.change(|d| d.set_visible(id, *on).then_some(()));
            }
            Step::Draw(layer, shape) => {
                let id = self.paintable(layer)?;
                self.draw(id, shape)?;
            }
            Step::Rework(layer, rework) => {
                let id = self.paintable(layer)?;
                let changed = self.rework(id, rework)?;
                if matches!(rework, Rework::Replace { .. }) {
                    return Ok(json!({"changed": changed}));
                }
            }
        }
        Ok(json!({}))
    }

    /// A layer made: remembered by the name it was given with `as`, and its id for the answer.
    fn made(&mut self, id: LayerId, known_as: Option<&String>) -> Value {
        if let Some(name) = known_as {
            self.known.insert(name.clone(), id);
        }
        json!({"id": id.0})
    }

    /// The layer a step names, which must be there.
    fn layer(&self, layer: &LayerRef) -> Result<LayerId, String> {
        let st = self.session.shared.lock();
        let id = match layer {
            LayerRef::Current => Some(st.doc.current()),
            LayerRef::Id(id) => Some(LayerId(*id)),
            LayerRef::Named(name) => self.known.get(name).copied(),
        };
        id.filter(|&id| st.doc.layer(id).is_some()).ok_or_else(|| "there is no such layer".to_owned())
    }

    /// The layer a step names, if it can be painted on: one with pixels of its own, not locked.
    fn paintable(&self, layer: &LayerRef) -> Result<LayerId, String> {
        let id = self.layer(layer)?;
        let st = self.session.shared.lock();
        let why = match st.doc.layer(id) {
            None => "there is no such layer",
            Some(_) if st.doc.is_locked(id) => "the layer is locked",
            Some(l) if l.kind == LayerKind::Group => "the layer is a group, which has no pixels of its own",
            Some(l) if l.kind == LayerKind::Mask => "the layer is a mask, which a script can't draw on",
            Some(l) if l.text.is_some() => "the layer is text, which a script can't draw on",
            Some(l) if l.drawn_from_data() => "the layer is a plugin's or a filter, which a script can't draw on",
            Some(_) => return Ok(id),
        };
        Err(why.to_owned())
    }

    /// Changes the document, gathered with the script's other changes of it as one not settled
    /// yet; `f` leaves it alone when it gives none.
    fn change<T>(&self, f: impl FnOnce(&mut procraft_engine::document::Document) -> Option<T>) -> Option<T> {
        let mut out = None;
        self.session.change_live(self.name, false, |d| {
            out = f(d);
            out.is_some()
        });
        out
    }

    fn info(&self) -> Value {
        let layers = self.session.layers();
        let current = layers.iter().find(|l| l.current).map(|l| l.id);
        let list: Vec<Value> = layers
            .iter()
            .rev()
            .map(|l| {
                let kind = match l.kind {
                    LayerType::Group => "group",
                    LayerType::Mask => "mask",
                    LayerType::Paint if l.text => "text",
                    LayerType::Paint if l.filter.is_some() => "filter",
                    LayerType::Paint if l.plugin_kind.is_some() => "plugin",
                    LayerType::Paint => "paint",
                };
                // (as it was set, without the digits an f32 adds)
                let opacity = (f64::from(l.opacity) * 1000.0).round() / 1000.0;
                json!({"id": l.id, "name": l.name, "visible": l.visible, "opacity": opacity, "locked": l.locked,
                    "kind": kind})
            })
            .collect();
        let st = self.session.shared.lock();
        json!({"width": st.doc.width(), "height": st.doc.height(), "pixel_art": st.doc.pixel_art, "current": current,
            "layers": list})
    }

    /// A picture of a layer or of the whole artwork, no side longer than `max`.
    fn look(&mut self, layer: Option<&LayerRef>, max: u32) -> Result<Value, String> {
        let unread = || "the picture couldn't be read".to_owned();
        let layer = layer.map(|l| self.layer(l)).transpose()?;
        self.write()?;
        let (w, h, pixels) = {
            let mut guard = self.session.shared.lock_finished();
            let st = &mut *guard;
            let (w, h) = (st.doc.width(), st.doc.height());
            if layer.and_then(|id| st.doc.layer(id)).is_some_and(|l| l.kind == LayerKind::Group) {
                return Err("the layer is a group; look at a layer in it, or the whole picture".to_owned());
            }
            st.give_layer_filters();
            let (Some(canvas), Some(gpu)) = (st.canvas.as_mut(), st.gpu.as_ref()) else { return Err(unread()) };
            canvas.render_finished(gpu, &mut st.doc);
            let read = match layer {
                Some(id) => canvas.read_layer(gpu, id),
                None => canvas.read_composite(gpu),
            };
            (w, h, read.map_err(|_| unread())?)
        };
        let (width, height, rgba) = crate::project::thumbnail(&pixels, w, h, max);
        let png = crate::clipboard::picture_png(&ThumbnailImage { width, height, rgba }, &[]).ok_or_else(unread)?;
        self.sent += png.len();
        if self.sent > MOST_PICTURES {
            return Err("the pictures asked for are too much for one answer; use a smaller \"max\"".to_owned());
        }
        let scale = f64::from(width.max(height)) / f64::from(w.max(h).max(1));
        Ok(json!({"png": base64(&png), "width": width, "height": height, "scale": scale}))
    }

    /// Draws `shape` over layer `id`.
    fn draw(&mut self, id: LayerId, shape: &Shape) -> Result<(), String> {
        let (size, crisp) = self.canvas();
        let reach = draw::reach(shape).intersect(IRect::new(0, 0, size.0, size.1));
        if reach.is_empty() {
            return Ok(());
        }
        draw::draw(self.part(id, reach)?, shape, crisp);
        self.gather()
    }

    /// Does `rework` to all layer `id` holds; gives how many pixels a replaced colour changed.
    fn rework(&mut self, id: LayerId, rework: &Rework) -> Result<u64, String> {
        let (size, crisp) = self.canvas();
        let whole = IRect::new(0, 0, size.0, size.1);
        let on_canvas = {
            let mut guard = self.session.shared.lock();
            let st = &mut *guard;
            st.flush();
            match (st.canvas.as_ref(), st.gpu.as_ref()) {
                (Some(canvas), Some(gpu)) => match canvas.painted_boxes_or_why(gpu, &[id]).pop() {
                    Some(Ok(painted)) => painted.unwrap_or(IRect::EMPTY),
                    _ => whole,
                },
                _ => whole,
            }
        };
        let painted = self.gathered.get(&id).map_or(on_canvas, |p| p.rect.union(on_canvas));
        if painted.is_empty() {
            return Ok(0);
        }
        let reach = draw::reworked(rework, painted, size).intersect(whole);
        let changed = draw::rework(self.part(id, reach)?, rework, size, crisp);
        self.gather()?;
        Ok(changed)
    }

    /// The canvas's size, and whether it is pixel art, drawn with no soft edges.
    fn canvas(&self) -> ((i32, i32), bool) {
        let st = self.session.shared.lock();
        let edge = |n: u32| i32::try_from(n).unwrap_or(i32::MAX);
        ((edge(st.doc.width()), edge(st.doc.height())), st.doc.pixel_art)
    }

    /// Layer `id` as the script has it so far, `rect` of it (on the canvas) at least.
    fn part(&mut self, id: LayerId, rect: IRect) -> Result<&mut Part, String> {
        let part = self.gathered.entry(id).or_insert_with(Part::empty);
        if part.rect.union(rect) != part.rect {
            let mut guard = self.session.shared.lock();
            let st = &mut *guard;
            // to whole tiles, so that many small steps side by side read the layer few times
            let all = part.rect.union(rect);
            let (down, up) = (|v: i32| v.div_euclid(TILE) * TILE, |v: i32| (v + TILE - 1).div_euclid(TILE) * TILE);
            let all = IRect::new(down(all.x0), down(all.y0), up(all.x1), up(all.y1))
                .intersect(IRect::from_size(st.doc.width(), st.doc.height()));
            // (a layer just added is on the GPU once this has drawn)
            st.flush();
            let pixels = match (st.canvas.as_ref(), st.gpu.as_ref()) {
                (Some(canvas), Some(gpu)) => canvas.read_layer_part(gpu, id, all).ok(),
                _ => None,
            };
            let pixels = pixels.filter(|p| p.len() == all.width() as usize * all.height() as usize * 4);
            let mut grown = Part { rect: all, pixels: pixels.ok_or_else(|| "the layer couldn't be read".to_owned())? };
            grown.lay(part);
            *part = grown;
        }
        Ok(part)
    }

    /// Writes what is gathered once it takes much memory.
    fn gather(&mut self) -> Result<(), String> {
        let bytes: usize = self.gathered.values().map(|p| p.pixels.len()).sum();
        if bytes > MOST_GATHERED { self.write() } else { Ok(()) }
    }

    /// An error if another step taking `bytes` might make the history let go of the script's own
    /// first ones: it could then no longer be taken back whole.
    fn room_for(&mut self, bytes: u64) -> Result<(), String> {
        let st = self.session.shared.lock();
        let Some(canvas) = st.canvas.as_ref() else { return Err("the artwork was closed".to_owned()) };
        let made = canvas.steps_made().saturating_sub(self.start);
        if made >= MOST_RECORDED || (made > 0 && self.written + bytes > canvas.history_most()) {
            return Err("the script does too much for undo to take back at once; split it in two".to_owned());
        }
        self.written += bytes;
        Ok(())
    }

    /// Puts what is gathered, drawing and changes to the layers, on the canvas as one step.
    fn write(&mut self) -> Result<(), String> {
        let parts: Vec<(LayerId, Part)> = self.gathered.drain().filter(|(_, p)| !p.rect.is_empty()).collect();
        if parts.is_empty() && self.session.shared.lock().pending_doc.is_none() {
            return Ok(());
        }
        self.room_for(parts.iter().map(|(_, p)| p.pixels.len() as u64).sum())?;
        let mut guard = self.session.shared.lock();
        let st = &mut *guard;
        st.pending_name = None;
        let before = st.pending_doc.take().unwrap_or_else(|| st.doc.clone());
        if let Some(canvas) = st.canvas.as_mut() {
            canvas.name_next_step(self.name);
            let parts = parts.into_iter().map(|(id, p)| (id, p.rect, p.pixels)).collect();
            canvas.write_layer_parts_and_document(parts, before);
        }
        st.flush();
        self.session.shown(st);
        Ok(())
    }

    /// Takes back all the script did.
    fn take_back(&mut self) {
        self.gathered.clear();
        {
            let mut guard = self.session.shared.lock();
            let st = &mut *guard;
            st.flush();
            // nothing of it in the history: the document as it was, and what could be redone still can
            if st.canvas.as_ref().is_none_or(|c| c.steps_made() == self.start) {
                st.pending_name = None;
                if let Some(before) = st.pending_doc.take() {
                    st.doc = before;
                }
                if let Some(canvas) = st.canvas.as_mut() {
                    canvas.invalidate();
                }
                st.flush();
                self.session.shown(st);
                return;
            }
            st.settle();
            if let Some(canvas) = st.canvas.as_mut() {
                canvas.collapse_steps();
            }
            st.flush();
        }
        // (undo itself waits until the script's step ends, when a stroke could come before it)
        self.session.edit(procraft_gpu::Canvas::undo);
        if let Some(canvas) = self.session.shared.lock().canvas.as_mut() {
            canvas.forget_redo();
        }
    }
}

impl CanvasSession {
    /// The artwork was changed by a script: shown, and to be saved.
    fn shown(&self, st: &mut State) {
        st.revision += 1;
        self.shared.frame(st);
    }
}

/// `bytes` in base64, as JSON carries them.
fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let byte = |i: usize| three.get(i).copied().map_or(0, u32::from);
        let all = byte(0) << 16 | byte(1) << 8 | byte(2);
        for i in 0..4 {
            let letter = LETTERS.get((all >> (18 - 6 * i)) as usize & 63).copied().unwrap_or(b'=');
            out.push(if i <= three.len() { char::from(letter) } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{pixel, session};

    fn answer(s: &CanvasSession, script: &Value) -> Value {
        serde_json::from_str(&run_agent_script(s, &script.to_string())).unwrap()
    }

    /// Runs `steps`, which must go well, and gives their results.
    fn ran(s: &CanvasSession, steps: Value) -> Vec<Value> {
        let answer = answer(s, &json!({"name": "Test", "steps": steps}));
        assert_eq!(answer["ok"], true, "{answer}");
        assert_eq!(answer["results"].as_array().unwrap().len(), steps_in(&steps));
        answer["results"].as_array().unwrap().clone()
    }

    fn steps_in(steps: &Value) -> usize {
        steps.as_array().unwrap().len()
    }

    /// Runs `steps`, which must fail, and gives why.
    fn failed(s: &CanvasSession, steps: Value) -> String {
        let answer = answer(s, &json!({"steps": steps}));
        assert_eq!(answer["ok"], false, "{answer}");
        answer["error"].as_str().unwrap().to_owned()
    }

    fn pixel_art(side: u32) -> Option<std::sync::Arc<CanvasSession>> {
        let s = session(side, side)?;
        assert!(s.make_pixel_art());
        s.shared.lock().canvas.as_mut().unwrap().invalidate();
        Some(s)
    }

    /// Every layer as it is listed, and its pixels.
    fn all(s: &CanvasSession) -> Vec<(crate::LayerInfo, Vec<u8>)> {
        s.layers()
            .into_iter()
            .map(|l| (l.clone(), s.copy_layer_contents(l.id).map_or(Vec::new(), |c| c.rgba)))
            .collect()
    }

    fn unbase64(text: &str) -> Vec<u8> {
        let six = |c: u8| match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            _ => 63,
        };
        let mut out = Vec::new();
        for four in text.as_bytes().chunks(4) {
            let kept: Vec<u32> = four.iter().filter(|c| **c != b'=').map(|&c| u32::from(six(c))).collect();
            let all = kept.iter().fold(0, |a, v| a << 6 | v) << (6 * (4 - kept.len()));
            out.extend_from_slice(&all.to_be_bytes()[1..kept.len()]);
        }
        out
    }

    /// The picture a look gave: its size and straight RGBA.
    fn seen(result: &Value) -> (u32, u32, Vec<u8>) {
        let png = unbase64(result["png"].as_str().unwrap());
        let mut reader = png::Decoder::new(std::io::Cursor::new(png)).read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut pixels).unwrap();
        assert_eq!(json!([info.width, info.height]), json!([result["width"], result["height"]]));
        (info.width, info.height, pixels)
    }

    #[test]
    fn base64_is_as_its_standard_has_it() {
        for (plain, coded) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(base64(plain.as_bytes()), coded);
            assert_eq!(unbase64(coded), plain.as_bytes());
        }
    }

    #[test]
    fn a_script_draws_on_a_layer_it_adds_and_one_undo_takes_it_all_back() {
        let Some(s) = session(100, 100) else { return };
        // a step of the user's before it, which stays
        s.rename_layer(s.layers()[0].id, "Mine".to_owned());
        let before = all(&s);
        let results = ran(
            &s,
            json!([
                {"do": "add_layer", "name": "Sky", "as": "sky"},
                {"do": "rect", "layer": "sky", "x": 10, "y": 10, "w": 50, "h": 20, "colour": "#1a1c4c"},
                {"do": "look"},
                {"do": "add_layer", "name": "Sun"},
                {"do": "ellipse", "x": 60, "y": 60, "w": 30, "h": 30, "colour": "#ff8000"},
                {"do": "opacity", "layer": "sky", "value": 0.5},
                {"do": "info"}
            ]),
        );
        let info = &results[6];
        assert_eq!((&info["width"], &info["pixel_art"]), (&json!(100), &json!(false)));
        let names: Vec<&str> = info["layers"].as_array().unwrap().iter().map(|l| l["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["Mine", "Sky", "Sun"], "bottom first");
        assert_eq!(info["layers"][1]["id"], results[0]["id"]);
        assert_eq!(info["layers"][1]["opacity"], 0.5);
        assert_eq!(info["layers"][1]["kind"], "paint");
        assert_eq!(info["current"], results[3]["id"]);
        assert_eq!(pixel(&s, 75, 75), [255, 128, 0, 255]);
        let [r, .., a] = pixel(&s, 20, 20);
        assert!((140..=142).contains(&r) && a == 255, "half of it over white: {r}");
        assert_eq!(pixel(&s, 70, 20), [255; 4], "only inside the shape");
        let after = all(&s);
        assert!(s.undo().is_some());
        assert_eq!(all(&s), before);
        assert_eq!(pixel(&s, 75, 75), [255; 4]);
        s.redo();
        assert_eq!(all(&s), after, "and one redo brings it back");
    }

    #[test]
    fn a_step_that_fails_leaves_everything_as_it_was() {
        let Some(s) = session(64, 64) else { return };
        ran(&s, json!([{"do": "rect", "x": 0, "y": 0, "w": 30, "h": 30, "colour": "#00ff00"}]));
        let before = all(&s);
        // only gathered so far, and with some of it in the history already (a look, a copy)
        for middle in [json!({"do": "info"}), json!({"do": "look"}), json!({"do": "duplicate_layer", "layer": "a"})] {
            let mut steps = vec![
                json!({"do": "rect", "x": 5, "y": 5, "w": 50, "h": 50, "colour": "#ff0000"}),
                json!({"do": "add_layer", "name": "Gone", "as": "a"}),
            ];
            steps.push(middle);
            steps.push(json!({"do": "rect", "layer": "a", "x": 0, "y": 0, "w": 9, "h": 9, "colour": "#0000ff"}));
            steps.push(json!({"do": "select_layer", "layer": 987_654}));
            let answer = answer(&s, &json!({"steps": steps}));
            assert_eq!(answer["error"], "step 5 (select_layer): there is no such layer");
            assert_eq!(answer["results"].as_array().unwrap().len(), 4, "those before it");
            assert_eq!(all(&s), before);
            assert_eq!(pixel(&s, 40, 40), [255; 4]);
            assert_eq!(pixel(&s, 10, 10), [0, 255, 0, 255]);
        }
        // nothing left to redo, and undo goes to the script before
        s.redo();
        assert_eq!(all(&s), before);
        s.undo();
        assert_eq!(pixel(&s, 10, 10), [255; 4]);
    }

    #[test]
    fn a_long_script_is_still_one_step_of_undo() {
        let Some(s) = session(64, 64) else { return };
        let before = all(&s);
        let mut steps = Vec::new();
        for i in 0..250 {
            steps.push(json!({"do": "rect", "x": i % 60, "y": i / 60, "w": 1, "h": 1, "colour": "#ff0000"}));
            steps.push(json!({"do": "opacity", "value": f64::from(i) / 250.0}));
        }
        ran(&s, Value::Array(steps));
        assert_ne!(all(&s), before);
        s.undo();
        assert_eq!(all(&s), before);
        // one that would make more steps than the history keeps is refused, and taken back
        let steps: Vec<Value> = (0..250)
            .flat_map(|i| {
                let rect = json!({"do": "rect", "x": i % 60, "y": 0, "w": 1, "h": 1, "colour": "#ff0000"});
                [rect, json!({"do": "look", "max": 8})]
            })
            .collect();
        assert!(failed(&s, Value::Array(steps)).contains("split it"));
        assert_eq!(all(&s), before);
    }

    #[test]
    fn a_look_is_a_png_of_the_right_size() {
        let Some(s) = session(200, 200) else { return };
        let results = ran(
            &s,
            json!([
                {"do": "add_layer", "as": "a"},
                {"do": "rect", "x": 0, "y": 0, "w": 100, "h": 200, "colour": "#ff0000"},
                {"do": "look"},
                {"do": "look", "layer": "a", "max": 50}
            ]),
        );
        let (w, h, pixels) = seen(&results[2]);
        assert_eq!((w, h, &results[2]["scale"]), (200, 200, &json!(1.0)));
        assert_eq!(&pixels[..4], &[255, 0, 0, 255]);
        assert_eq!(&pixels[199 * 4..200 * 4], &[255; 4], "the canvas's own white");
        let (w, h, pixels) = seen(&results[3]);
        assert_eq!((w, h, &results[3]["scale"]), (50, 50, &json!(0.25)));
        assert_eq!(&pixels[..4], &[255, 0, 0, 255]);
        assert_eq!(pixels[49 * 4 + 3], 0, "the layer alone is clear there");
    }

    #[test]
    fn pixels_and_shapes_on_pixel_art_are_exact() {
        let Some(s) = pixel_art(16) else { return };
        let (red, blue) = ([255, 0, 0, 255], [18, 52, 86, 255]);
        ran(
            &s,
            json!([
                {"do": "pixels", "x": 2, "y": 3, "rows": ["ab.", ".a", "", "a"],
                    "palette": {"a": "#ff0000", "b": "#123456"}},
                {"do": "pixels", "x": 15, "y": 15, "rows": ["ab", "bb"], "palette": {"a": "#ff0000", "b": "#123456"}},
                {"do": "line", "points": [[8, 0], [11, 3]], "colour": "#123456"},
                {"do": "rect", "x": 8, "y": 8, "w": 3, "h": 2, "colour": "#ff0000"},
                {"do": "ellipse", "x": 1, "y": 9, "w": 6, "h": 6, "colour": "#ff0000"}
            ]),
        );
        let part =
            Part { rect: IRect::new(0, 0, 16, 16), pixels: s.copy_layer_contents(s.layers()[0].id).unwrap().rgba };
        for (at, is) in [((2, 3), red), ((3, 3), blue), ((3, 4), red), ((2, 6), red), ((15, 15), red)] {
            assert_eq!(part.get(at.0, at.1), is, "{at:?}");
            assert_eq!(pixel(&s, at.0 as u32, at.1 as u32), is, "{at:?}");
        }
        for at in [(4, 3), (2, 4), (2, 5)] {
            assert_eq!(part.get(at.0, at.1), [0; 4], "{at:?}");
        }
        for i in 0..4 {
            assert_eq!(part.get(8 + i, i), blue);
            assert_eq!(part.get(9 + i, i), [0; 4]);
        }
        let boxed = (0..16).flat_map(|y| (7..12).map(move |x| (x, y))).filter(|(_, y)| *y > 6 && *y < 12);
        assert_eq!(boxed.filter(|&(x, y)| part.get(x, y) == red).count(), 6);
        assert!(part.pixels.chunks(4).all(|p| p[3] == 0 || p[3] == 255), "no soft edges");
        assert_eq!((part.get(1, 9), part.get(3, 11)), ([0; 4], red), "round");
        // a colour let through lies over what is there
        let half = json!([{"do": "rect", "x": 8, "y": 8, "w": 1, "h": 1, "colour": "#0000ff80"}]);
        ran(&s, half);
        let [r, _, b, a] = pixel(&s, 8, 8);
        assert!(r.abs_diff(127) <= 1 && b.abs_diff(128) <= 1 && a == 255, "{r} {b} {a}");
    }

    #[test]
    fn what_a_layer_holds_is_worked_on() {
        let Some(s) = pixel_art(16) else { return };
        let at = |x, y| pixel(&s, x, y);
        let (red, blue, clear) = ([255, 0, 0, 255], [0, 0, 255, 255], [0; 4]);
        ran(
            &s,
            json!([
                {"do": "rect", "x": 2, "y": 2, "w": 2, "h": 2, "colour": "#fa0000"},
                {"do": "outline", "colour": "#0000ff"},
            ]),
        );
        assert_eq!([at(2, 2), at(1, 2), at(2, 4), at(1, 1), at(0, 2)], [[250, 0, 0, 255], blue, blue, clear, clear]);
        let results = ran(
            &s,
            json!([{"do": "replace_colour", "from": "#ff0000", "to": "#ff0000", "tolerance": 4},
            {"do": "replace_colour", "from": "#ff0000", "to": "#ff0000", "tolerance": 5}]),
        );
        assert_eq!((&results[0]["changed"], &results[1]["changed"]), (&json!(0), &json!(4)));
        ran(&s, json!([{"do": "move", "dx": 3, "dy": 1}]));
        assert_eq!([at(5, 3), at(4, 3), at(2, 2)], [red, blue, clear]);
        ran(&s, json!([{"do": "flip", "across": true}]));
        assert_eq!([at(10, 3), at(11, 3), at(5, 3)], [red, blue, clear]);
        ran(&s, json!([{"do": "flip", "across": false}]));
        assert_eq!([at(10, 12), at(10, 3)], [red, clear]);
        ran(
            &s,
            json!([{"do": "duplicate_layer", "name": "Twin", "as": "twin"}, {"do": "clear", "layer": "twin"},
            {"do": "rect", "layer": "twin", "x": 0, "y": 0, "w": 2, "h": 2, "colour": "#ff0000"},
            {"do": "shadow", "layer": "twin", "dx": 1, "dy": 1, "colour": "#0000ff"},
            {"do": "name_layer", "layer": "twin", "name": "Other"}]),
        );
        assert_eq!([at(1, 1), at(2, 2), at(2, 0), at(10, 12)], [red, blue, clear, red]);
        assert_eq!(s.layers()[0].name, "Other");
        ran(&s, json!([{"do": "visible", "on": false}]));
        assert_eq!(at(1, 1), clear);
        s.undo();
        s.undo();
        assert_eq!((s.layers().len(), at(1, 1)), (1, clear), "the copy gone with its script");
    }

    #[test]
    fn a_gradient_runs_from_one_colour_to_the_other() {
        let Some(s) = session(100, 100) else { return };
        for (angle, first, last) in [(0, (0, 50), (99, 50)), (90, (50, 0), (50, 99)), (180, (99, 50), (0, 50))] {
            ran(
                &s,
                json!([{"do": "gradient", "x": 0, "y": 0, "w": 100, "h": 100, "from": "#000000", "to": "#ffffff",
                "angle": angle}]),
            );
            assert!(pixel(&s, first.0, first.1)[0] < 5 && pixel(&s, last.0, last.1)[0] > 250, "{angle}");
            assert!((120..136).contains(&pixel(&s, 50, 50)[0]));
        }
    }

    /// A smooth outline goes all round a shape whatever its size, as wide as it was asked.
    #[test]
    fn an_outline_is_as_wide_as_asked() {
        let mut part = Part { rect: IRect::new(0, 0, 41, 41), pixels: vec![0; 41 * 41 * 4] };
        draw::draw(&mut part, &Shape::Pixels { x: 20, y: 20, rows: vec![vec![Some([9, 9, 9, 255])]] }, true);
        let outline = Rework::Outline { width: 10.0, colour: [255, 0, 0, 255] };
        draw::rework(&mut part, &outline, (41, 41), true);
        for y in 0..41 {
            for x in 0..41 {
                let far = (x - 20) * (x - 20) + (y - 20) * (y - 20);
                assert_eq!(part.get(x, y)[3], if far <= 100 { 255 } else { 0 }, "{x} {y}");
            }
        }
    }

    #[test]
    fn a_locked_layer_and_one_without_pixels_are_refused() {
        let Some(s) = session(32, 32) else { return };
        let id = s.layers()[0].id;
        s.set_layer_locked(id, true);
        let rect = |id: u64| json!([{"do": "rect", "layer": id, "x": 0, "y": 0, "w": 9, "h": 9, "colour": "#ff0000"}]);
        assert_eq!(failed(&s, rect(id)), "step 1 (rect): the layer is locked");
        assert_eq!(failed(&s, json!([{"do": "clear"}])), "step 1 (clear): the layer is locked");
        assert_eq!(pixel(&s, 3, 3), [255; 4]);
        s.set_layer_locked(id, false);
        let mask = s.add_mask(id).unwrap();
        assert!(failed(&s, rect(mask)).contains("mask"));
        ran(&s, rect(id));
    }

    #[test]
    fn a_script_that_does_not_hold_up_is_said_and_runs_nothing() {
        let Some(s) = session(32, 32) else { return };
        let before = all(&s);
        for bad in ["", "{", "[]", "{}", "{\"steps\": 3}", "{\"steps\": [1]}", "{\"steps\": [{}]}", "null"] {
            let answer: Value = serde_json::from_str(&run_agent_script(&s, bad)).unwrap();
            assert_eq!((&answer["ok"], &answer["results"]), (&json!(false), &json!([])), "{bad}");
            assert!(!answer["error"].as_str().unwrap().is_empty());
        }
        for (step, says) in [
            (json!({"do": "delete_file"}), "no such command"),
            (json!({"do": "rect", "x": 1, "y": 1, "w": 5, "h": 5, "color": "#ffffff"}), "\"color\""),
            (json!({"do": "rect", "x": 1, "y": 1, "w": -5, "h": 5, "colour": "#ffffff"}), "\"w\""),
            (json!({"do": "rect", "x": 1e300, "y": 1, "w": 5, "h": 5, "colour": "#ffffff"}), "\"x\""),
            (json!({"do": "rect", "x": 1, "y": 1, "w": 5, "h": 5, "colour": "red"}), "#rrggbb"),
            (json!({"do": "line", "points": [[1, 2]], "colour": "#ffffff"}), "\"points\""),
            (json!({"do": "polygon", "points": vec![[1, 2]; 10_001], "colour": "#ffffff"}), "10001"),
            (json!({"do": "pixels", "x": 0, "y": 0, "rows": ["q"], "palette": {}}), "\"q\""),
            (json!({"do": "opacity", "value": 2}), "from 0 to 1"),
            (json!({"do": "clear", "layer": "later"}), "\"later\""),
        ] {
            let rect = json!({"do": "rect", "x": 0, "y": 0, "w": 9, "h": 9, "colour": "#ff0000"});
            let error = failed(&s, json!([rect, step]));
            assert!(error.starts_with("step 2 (") && error.contains(says), "{error}");
        }
        assert!(failed(&s, Value::Array(vec![json!({"do": "info"}); 501])).contains("500"));
        assert!(run_agent_script(&s, &" ".repeat(3 << 20)).contains("too long"));
        assert_eq!(all(&s), before);
        // what lies off the canvas is left out
        ran(
            &s,
            json!([
                {"do": "rect", "x": -900, "y": 0, "w": 5, "h": 5, "colour": "#ff0000"},
                {"do": "line", "points": [[-30000, -30000], [30000, 30000]], "width": 4000, "colour": "#00ff00"},
                {"do": "move", "dx": 500, "dy": 0}
            ]),
        );
        assert_eq!(pixel(&s, 9, 9), [255; 4]);
        // no window yet: said, not a crash
        let unshown = CanvasSession::new(8, 8);
        assert!(failed(&unshown, json!([{"do": "info"}])).contains("shown"));
    }
}
