//! Reading a script: the whole of it is read and checked before any of it runs, so a slip in a
//! late step is said at once and nothing has been touched.

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value};

/// The most steps a script may have, and the most bytes of its text.
const MOST_STEPS: usize = 500;
const MOST_TEXT: usize = 2 << 20;
/// The most points of a line or polygon, and the most rows of pixels.
const MOST_POINTS: usize = 10_000;
/// The furthest from the canvas's corner a step may reach, pixels (canvases are at most 16384).
const FURTHEST: f64 = 40_000.0;
/// The widest line and the widest outline, pixels.
const WIDEST_LINE: f64 = 4096.0;
const WIDEST_OUTLINE: f64 = 256.0;
/// The most letters of a layer's name.
const MOST_NAME: usize = 200;

/// A colour, straight RGBA.
pub(super) type Colour = [u8; 4];

/// The layer a step works on.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum LayerRef {
    Current,
    Id(u64),
    /// The name an earlier step of the script gave with `as`.
    Named(String),
}

/// A box in canvas pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// A figure drawn over what a layer holds.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Shape {
    Rect { area: Area, radius: f32, colour: Colour },
    Ellipse { area: Area, colour: Colour },
    Line { points: Vec<[f32; 2]>, width: f32, closed: bool, colour: Colour },
    Polygon { points: Vec<[f32; 2]>, colour: Colour },
    Gradient { area: Area, from: Colour, to: Colour, angle: f32 },
    Pixels { x: i32, y: i32, rows: Vec<Vec<Option<Colour>>> },
}

/// A change made to all a layer holds.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Rework {
    Clear,
    Replace { from: Colour, to: Colour, tolerance: u8 },
    Outline { width: f32, colour: Colour },
    Shadow { dx: i32, dy: i32, colour: Colour },
    Flip { across: bool },
    Move { dx: i32, dy: i32 },
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Step {
    Info,
    /// A picture of one layer, or (none) of the whole artwork.
    Look {
        layer: Option<LayerRef>,
        max: u32,
    },
    AddLayer {
        name: Option<String>,
        known_as: Option<String>,
    },
    SelectLayer(LayerRef),
    NameLayer(LayerRef, String),
    Opacity(LayerRef, f32),
    Visible(LayerRef, bool),
    Duplicate {
        layer: LayerRef,
        name: Option<String>,
        known_as: Option<String>,
    },
    Draw(LayerRef, Shape),
    Rework(LayerRef, Rework),
}

/// A script read: what it is called, and its steps with the word each began with.
#[derive(Debug)]
pub(super) struct Script {
    pub name: Option<String>,
    pub steps: Vec<(String, Step)>,
}

/// What a failed step's error begins with (`at` from 0).
pub(super) fn at_step(at: usize, word: &str, why: &str) -> String {
    format!("step {} ({word}): {why}", at + 1)
}

/// Reads and checks a whole script; the error is in plain words.
pub(super) fn read(text: &str) -> Result<Script, String> {
    if text.len() > MOST_TEXT {
        return Err("the script is too long (2 MB at most)".to_owned());
    }
    let value: Value = serde_json::from_str(text).map_err(|e| format!("the script isn't JSON that reads: {e}"))?;
    let Value::Object(script) = value else {
        return Err("the script must be an object with \"steps\"".to_owned());
    };
    let name = match script.get("name") {
        None | Some(Value::Null) => None,
        Some(Value::String(name)) => tidy(name),
        Some(_) => return Err("the script's \"name\" must be text".to_owned()),
    };
    let Some(Value::Array(list)) = script.get("steps") else {
        return Err("the script needs \"steps\", a list".to_owned());
    };
    if list.len() > MOST_STEPS {
        return Err(format!("the script has {} steps; {MOST_STEPS} at most", list.len()));
    }
    let mut known = HashSet::new();
    let mut steps = Vec::with_capacity(list.len());
    for (at, value) in list.iter().enumerate() {
        let Value::Object(fields) = value else {
            return Err(format!("step {}: must be an object with \"do\"", at + 1));
        };
        let Some(Value::String(word)) = fields.get("do") else {
            return Err(format!("step {}: needs \"do\", the command's name", at + 1));
        };
        // (a long made-up word isn't said back whole)
        let word: String = word.chars().take(40).collect();
        let step = Fields { fields, known: &known }.step(&word).map_err(|why| at_step(at, &word, &why))?;
        if let Step::AddLayer { known_as: Some(name), .. } | Step::Duplicate { known_as: Some(name), .. } = &step {
            known.insert(name.clone());
        }
        steps.push((word, step));
    }
    Ok(Script { name, steps })
}

/// A name on one line, its ends trimmed and not too long; none if nothing is left.
fn tidy(name: &str) -> Option<String> {
    let name: String = name.trim().chars().filter(|c| !c.is_control()).take(MOST_NAME).collect();
    (!name.trim().is_empty()).then_some(name)
}

/// `#rrggbb` or `#rrggbbaa`.
pub(super) fn colour(text: &str) -> Option<Colour> {
    let hex = text.trim().strip_prefix('#')?;
    if !matches!(hex.len(), 6 | 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let all = u32::from_str_radix(hex, 16).ok()?;
    Some(if hex.len() == 6 { ((all << 8) | 0xFF).to_be_bytes() } else { all.to_be_bytes() })
}

/// A step's fields, and the names given with `as` before it.
struct Fields<'a> {
    fields: &'a Map<String, Value>,
    known: &'a HashSet<String>,
}

impl Fields<'_> {
    fn step(&self, word: &str) -> Result<Step, String> {
        let takes: &[&str] = match word {
            "info" => &[],
            "look" => &["layer", "max"],
            "add_layer" => &["name", "as"],
            "select_layer" | "clear" => &["layer"],
            "name_layer" => &["layer", "name"],
            "opacity" => &["layer", "value"],
            "visible" => &["layer", "on"],
            "duplicate_layer" => &["layer", "name", "as"],
            "rect" => &["layer", "x", "y", "w", "h", "colour", "radius"],
            "ellipse" => &["layer", "x", "y", "w", "h", "colour"],
            "line" => &["layer", "points", "width", "colour", "closed"],
            "polygon" => &["layer", "points", "colour"],
            "gradient" => &["layer", "x", "y", "w", "h", "from", "to", "angle"],
            "pixels" => &["layer", "x", "y", "rows", "palette"],
            "replace_colour" => &["layer", "from", "to", "tolerance"],
            "outline" => &["layer", "width", "colour"],
            "shadow" => &["layer", "dx", "dy", "colour"],
            "flip" => &["layer", "across"],
            "move" => &["layer", "dx", "dy"],
            _ => return Err("there is no such command".to_owned()),
        };
        // a field misspelt is said, rather than left out unseen
        if let Some(odd) = self.fields.keys().find(|k| *k != "do" && !takes.contains(&k.as_str())) {
            let odd: String = odd.chars().take(40).collect();
            let list = if takes.is_empty() { "none".to_owned() } else { takes.join(", ") };
            return Err(format!("doesn't know the field \"{odd}\" (it takes: {list})"));
        }
        let draw = |shape| -> Result<Step, String> { Ok(Step::Draw(self.layer()?, shape)) };
        let rework = |rework| -> Result<Step, String> { Ok(Step::Rework(self.layer()?, rework)) };
        match word {
            "info" => Ok(Step::Info),
            "look" => {
                let layer = if self.get("layer").is_some() { Some(self.layer()?) } else { None };
                let max = self.number_or("max", 1024.0, 1.0, FURTHEST)?;
                Ok(Step::Look { layer, max: max as u32 })
            }
            "add_layer" => Ok(Step::AddLayer { name: self.name()?, known_as: self.known_as()? }),
            "select_layer" => Ok(Step::SelectLayer(self.layer()?)),
            "name_layer" => {
                Ok(Step::NameLayer(self.layer()?, self.name()?.ok_or_else(|| "needs \"name\", some text".to_owned())?))
            }
            "opacity" => Ok(Step::Opacity(self.layer()?, self.number("value", 0.0, 1.0)? as f32)),
            "visible" => Ok(Step::Visible(self.layer()?, self.yes("on", None)?)),
            "duplicate_layer" => {
                Ok(Step::Duplicate { layer: self.layer()?, name: self.name()?, known_as: self.known_as()? })
            }
            "rect" => {
                let radius = self.number_or("radius", 0.0, 0.0, FURTHEST)? as f32;
                draw(Shape::Rect { area: self.area()?, radius, colour: self.colour("colour")? })
            }
            "ellipse" => draw(Shape::Ellipse { area: self.area()?, colour: self.colour("colour")? }),
            "line" => draw(Shape::Line {
                points: self.points(2)?,
                width: self.number_or("width", 1.0, 0.01, WIDEST_LINE)? as f32,
                closed: self.yes("closed", Some(false))?,
                colour: self.colour("colour")?,
            }),
            "polygon" => draw(Shape::Polygon { points: self.points(3)?, colour: self.colour("colour")? }),
            "gradient" => draw(Shape::Gradient {
                area: self.area()?,
                from: self.colour("from")?,
                to: self.colour("to")?,
                angle: self.number_or("angle", 0.0, -36_000.0, 36_000.0)? as f32,
            }),
            "pixels" => draw(Shape::Pixels { x: self.whole("x")?, y: self.whole("y")?, rows: self.rows()? }),
            "clear" => rework(Rework::Clear),
            "replace_colour" => rework(Rework::Replace {
                from: self.colour("from")?,
                to: self.colour("to")?,
                tolerance: self.number_or("tolerance", 0.0, 0.0, 255.0)?.round() as u8,
            }),
            "outline" => rework(Rework::Outline {
                width: self.number_or("width", 1.0, 0.5, WIDEST_OUTLINE)? as f32,
                colour: self.colour("colour")?,
            }),
            "shadow" => {
                rework(Rework::Shadow { dx: self.whole("dx")?, dy: self.whole("dy")?, colour: self.colour("colour")? })
            }
            "flip" => rework(Rework::Flip { across: self.yes("across", Some(true))? }),
            "move" => rework(Rework::Move { dx: self.whole("dx")?, dy: self.whole("dy")? }),
            _ => Err("there is no such command".to_owned()),
        }
    }

    /// The field `key`; one that is null is as one left out.
    fn get(&self, key: &str) -> Option<&Value> {
        self.fields.get(key).filter(|v| !v.is_null())
    }

    fn layer(&self) -> Result<LayerRef, String> {
        match self.get("layer") {
            None => Ok(LayerRef::Current),
            Some(Value::Number(id)) => {
                id.as_u64().map(LayerRef::Id).ok_or_else(|| "\"layer\" isn't an id from info".to_owned())
            }
            Some(Value::String(name)) if self.known.contains(name) => Ok(LayerRef::Named(name.clone())),
            Some(Value::String(name)) => name.trim().parse().map(LayerRef::Id).map_err(|_| {
                let name: String = name.chars().take(60).collect();
                format!("no earlier step made a layer \"as\" \"{name}\" (use that, or an id from info)")
            }),
            Some(_) => Err("\"layer\" must be an id or a name given with \"as\"".to_owned()),
        }
    }

    fn name(&self) -> Result<Option<String>, String> {
        match self.get("name") {
            None => Ok(None),
            Some(Value::String(name)) => Ok(tidy(name)),
            Some(_) => Err("\"name\" must be text".to_owned()),
        }
    }

    fn known_as(&self) -> Result<Option<String>, String> {
        match self.get("as") {
            None => Ok(None),
            Some(Value::String(name)) if !name.trim().is_empty() && name.len() <= MOST_NAME => Ok(Some(name.clone())),
            Some(_) => Err("\"as\" must be a short name".to_owned()),
        }
    }

    fn number(&self, key: &str, least: f64, most: f64) -> Result<f64, String> {
        let Some(value) = self.get(key) else { return Err(format!("needs \"{key}\", a number")) };
        in_range(value, least, most).map_err(|why| format!("\"{key}\" {why}"))
    }

    fn number_or(&self, key: &str, otherwise: f64, least: f64, most: f64) -> Result<f64, String> {
        if self.get(key).is_none() { Ok(otherwise) } else { self.number(key, least, most) }
    }

    /// A whole number of pixels.
    fn whole(&self, key: &str) -> Result<i32, String> {
        let n = self.number(key, -FURTHEST, FURTHEST)?;
        if n.fract() == 0.0 { Ok(n as i32) } else { Err(format!("\"{key}\" must be a whole number of pixels")) }
    }

    fn yes(&self, key: &str, otherwise: Option<bool>) -> Result<bool, String> {
        match (self.get(key), otherwise) {
            (Some(Value::Bool(on)), _) => Ok(*on),
            (None, Some(on)) => Ok(on),
            _ => Err(format!("\"{key}\" must be true or false")),
        }
    }

    fn colour(&self, key: &str) -> Result<Colour, String> {
        let read = self.get(key).and_then(Value::as_str).and_then(colour);
        read.ok_or_else(|| format!("\"{key}\" must be a colour, #rrggbb or #rrggbbaa"))
    }

    fn area(&self) -> Result<Area, String> {
        let at = |key| self.number(key, -FURTHEST, FURTHEST).map(|n| n as f32);
        let size = |key| match self.number(key, 0.0, 2.0 * FURTHEST) {
            Ok(n) if n > 0.0 => Ok(n as f32),
            Ok(_) => Err(format!("\"{key}\" must be more than 0")),
            Err(why) => Err(why),
        };
        Ok(Area { x: at("x")?, y: at("y")?, w: size("w")?, h: size("h")? })
    }

    fn points(&self, least: usize) -> Result<Vec<[f32; 2]>, String> {
        let Some(Value::Array(list)) = self.get("points") else {
            return Err("needs \"points\", a list of [x, y]".to_owned());
        };
        if list.len() < least || list.len() > MOST_POINTS {
            return Err(format!("\"points\" has {}; it takes {least} to {MOST_POINTS}", list.len()));
        }
        let read = |(at, point): (usize, &Value)| {
            let one = |v: &Value| {
                in_range(v, -FURTHEST, FURTHEST).map(|n| n as f32).map_err(|why| format!("point {} {why}", at + 1))
            };
            match point.as_array().map(Vec::as_slice) {
                Some([x, y]) => Ok([one(x)?, one(y)?]),
                _ => Err(format!("point {} must be [x, y]", at + 1)),
            }
        };
        list.iter().enumerate().map(read).collect()
    }

    /// The rows of `pixels`, each letter as its colour in the palette, `.` as none.
    fn rows(&self) -> Result<Vec<Vec<Option<Colour>>>, String> {
        let mut letters = HashMap::new();
        match self.get("palette") {
            Some(Value::Object(palette)) => {
                for (key, value) in palette {
                    let mut chars = key.chars();
                    let (Some(letter), None) = (chars.next(), chars.next()) else {
                        return Err("each key of \"palette\" must be one letter".to_owned());
                    };
                    if letter == '.' {
                        return Err("\".\" leaves a pixel as it is and can't be in \"palette\"".to_owned());
                    }
                    let Some(c) = value.as_str().and_then(colour) else {
                        return Err(format!("\"{letter}\" in \"palette\" must be a colour, #rrggbb or #rrggbbaa"));
                    };
                    letters.insert(letter, c);
                }
            }
            _ => return Err("needs \"palette\", a letter for each colour".to_owned()),
        }
        let Some(Value::Array(rows)) = self.get("rows") else {
            return Err("needs \"rows\", a list of texts".to_owned());
        };
        if rows.is_empty() || rows.len() > MOST_POINTS {
            return Err(format!("\"rows\" has {}; it takes 1 to {MOST_POINTS}", rows.len()));
        }
        let read = |(at, row): (usize, &Value)| {
            let Some(row) = row.as_str() else { return Err(format!("row {} must be text", at + 1)) };
            let pixel = |letter: char| match letters.get(&letter) {
                Some(&c) => Ok(Some(c)),
                None if letter == '.' => Ok(None),
                None => Err(format!("row {} has \"{letter}\", which isn't in \"palette\"", at + 1)),
            };
            row.chars().map(pixel).collect()
        };
        rows.iter().enumerate().map(read).collect()
    }
}

fn in_range(value: &Value, least: f64, most: f64) -> Result<f64, String> {
    match value.as_f64() {
        Some(n) if n.is_finite() && (least..=most).contains(&n) => Ok(n),
        Some(n) if n.is_finite() => Err(format!("must be from {least} to {most}")),
        _ => Err("must be a number".to_owned()),
    }
}
