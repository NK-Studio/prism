//! Editing 3D figure layers (CLIP STUDIO's 3D drawing figures) on the canvas and in Properties.
//!
//! With the Move tool on a figure layer (View › Extras on, no transform box), the body is posed
//! by its skin, its controller discs and the manipulators ([`controls`]); as in CLIP STUDIO the
//! body's joints show no dots. Only a hand's finger joints do, once that hand is
//! [`FINGER_HAND_MIN`] screen points long (zoom in on it). Drag a dot: turn the bone ending there
//! in the picture plane (⇧: twist it about itself; ⌘/Ctrl on a fingertip: reach it there with
//! two-bone IK). A click (no drag) on a body part picks its figure, and on a hand or one
//! of its fingers that hand: pose materials then go to the picked figure, hand poses and
//! Properties › Hand Pose to the picked hand (both hands of a picked figure), as with a selection
//! in CLIP STUDIO; a click on empty canvas drops the pick. Drag anywhere else:
//! orbit the camera (⇧: move the figures, ⌥: dolly). Every move runs one `layer.figure.*` command
//! with `draft: true` under one `coalesce` key, and the release re-renders at full quality into
//! the same history step, so a gesture undoes in one go and replays like any command. While the
//! camera or a whole figure turns, the floor shows its grid ([`floor_grid`]).
use egui::{Color32, Stroke};
use prism_algo::figure3d::JointPoint;
use prism_doc::{Document, Layer, LayerId};
use serde::Serialize;
use serde_json::{Value, json};

use crate::PrismApp;
use crate::canvas::ToolEvent;
use crate::state::Tool;
use crate::widgets;

pub mod controls;
mod floor_grid;
use controls::Control;

/// Grab radius in screen points.
pub const HIT: f64 = 8.0;
/// Dots this many screen points further than the nearest still count as under the pointer, and
/// the one in front wins.
pub const OVERLAP: f64 = 3.0;
/// Camera turn per screen point dragged (degrees).
const ORBIT_PER_POINT: f64 = 0.4;
/// Dolly factor per screen point dragged (vertical).
const DOLLY_PER_POINT: f64 = 0.005;
/// Turn of a whole figure per screen point dragged on a turn button (degrees).
const TURN_PER_POINT: f64 = 0.5;
/// Twist per screen point dragged (degrees).
const TWIST_PER_POINT: f64 = 0.6;
/// The pointer must travel this many screen points before a press becomes a drag; less is a
/// click.
const DRAG_START: f64 = 3.0;
/// A hand's finger joints get handles once the hand (wrist to the farthest fingertip) is this
/// many screen points long: then neighbouring knuckles sit about 6 points apart.
pub const FINGER_HAND_MIN: f64 = 90.0;
/// The digits of a CLIP STUDIO / Prism hand, as they appear in joint names.
const DIGITS: [&str; 5] = ["thumb", "index", "middle", "ring", "pinky"];

/// One grabbable joint, in document pixels.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Handle {
    pub figure: usize,
    pub joint: String,
    /// The joint whose bone ends here: what a drag turns.
    pub parent: Option<String>,
    pub x: f64,
    pub y: f64,
    /// A hand, a foot or a fingertip: ⌘/Ctrl-drag reaches it with IK.
    pub end: bool,
    /// A finger joint (shown only on hands zoomed in far enough).
    pub finger: bool,
    /// Distance from the camera (cm): where dots overlap, the nearest one is grabbed.
    pub depth: f64,
}

#[derive(Clone, Debug, PartialEq)]
enum Mode {
    Orbit,
    Pan,
    Dolly,
    /// Turn `parent` about the view axis around `pivot` (document pixels).
    Turn {
        figure: usize,
        parent: String,
        pivot: [f64; 2],
    },
    Twist {
        figure: usize,
        parent: String,
    },
    Reach {
        figure: usize,
        joint: String,
    },
    /// Pull a body part: whole-body IK that keeps fixed joints in place.
    Pull {
        figure: usize,
        joint: String,
        /// From the joint to where the part was grabbed (document pixels): the joint keeps that
        /// distance from the pointer.
        offset: [f64; 2],
        /// Joints that stay put for this pull (a controller's).
        hold: Vec<String>,
        /// An arrow's pull: from this point, along this direction of the picture only, and the
        /// arrow's axis (0: X, 1: Y, 2: Z).
        along: Option<([f64; 2], [f64; 2], usize)>,
    },
    /// Turn `joint` about the world `axis` of one of its rings, round `pivot` on the picture.
    Ring {
        figure: usize,
        joint: String,
        axis: [f64; 3],
        /// The ring's direction where it was grabbed (`controls::ring_at`).
        along: [f64; 2],
        index: usize,
    },
    /// A drag on one of the upper row's buttons.
    Bar(Control),
    /// A ring of the root manipulator: the whole figure turns about a world axis (0: X, 1: Y, 2: Z).
    BaseRing {
        figure: usize,
        axis: usize,
        along: [f64; 2],
    },
    /// An arrow of the root manipulator: the figure slides along `axis`, `step` centimetres for a
    /// document pixel in x and in y.
    Arrow {
        figure: usize,
        index: usize,
        axis: [f64; 3],
        step: [f64; 2],
    },
    /// The root manipulator's outer ring: the figure grows as the pointer leaves `centre`.
    Size {
        figure: usize,
        centre: [f64; 2],
        from: f64,
        height: f64,
    },
}

/// A gesture in progress.
#[derive(Clone, Debug)]
pub struct FigureDrag {
    mode: Mode,
    layer: LayerId,
    last: [f64; 2],
    key: String,
    moved: bool,
    /// Where the press was, and the dot under it (figure, joint).
    start: [f64; 2],
    grabbed: Option<(usize, String)>,
    /// The body part under the press (figure, the joint its rings turn), and the button.
    part: Option<(usize, String)>,
    button: Option<Control>,
}

impl FigureDrag {
    /// The figure a button drag moves.
    fn figure(&self) -> usize {
        self.part.as_ref().map_or(0, |(f, _)| *f)
    }
}

/// A picked figure of a layer, and maybe one of its hands (`Some(left)`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FigurePick {
    #[serde(serialize_with = "layer_id")]
    pub layer: LayerId,
    pub figure: usize,
    #[serde(serialize_with = "hand_side")]
    pub hand: Option<bool>,
}

fn layer_id<S: serde::Serializer>(id: &LayerId, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_u64(id.0)
}

fn hand_side<S: serde::Serializer>(hand: &Option<bool>, s: S) -> Result<S::Ok, S::Error> {
    match hand {
        Some(true) => s.serialize_str("left"),
        Some(false) => s.serialize_str("right"),
        None => s.serialize_none(),
    }
}

impl FigurePick {
    /// `"left"` / `"right"` for a picked hand.
    pub fn side(&self) -> Option<&'static str> {
        self.hand.map(|left| if left { "left" } else { "right" })
    }
}

/// The pick on layer `layer`, if it still names one of its figures.
pub fn picked(app: &PrismApp, layer: LayerId) -> Option<FigurePick> {
    let pick = app.figure_pick.clone().filter(|p| p.layer == layer)?;
    let st = app.session.active()?;
    let scene = figure_layer(&st.doc, layer)?.figure.as_ref()?;
    (pick.figure < scene.figures.len()).then_some(pick)
}

/// The figure is a hand by itself (a hand pose put on the canvas), not a whole figure.
pub fn is_hand_model(figure: &prism_doc::figure::Figure) -> bool {
    prism_algo::figure3d::hand_model::side_of(figure).is_some()
}

/// `Some(left)` when `joint` is a hand or one of its fingers.
fn hand_of(joint: &str) -> Option<bool> {
    let n = joint.to_ascii_lowercase();
    if let Some((hand, _)) = finger_joint(&n) {
        return Some(hand.starts_with("left"));
    }
    match n.as_str() {
        "lefthand_bb_" => Some(true),
        "righthand_bb_" => Some(false),
        _ => None,
    }
}

/// A click on the editor: pick the figure (or hand) under it, or drop the pick.
fn click(app: &mut PrismApp, layer: LayerId, grabbed: Option<(usize, String)>) {
    let pick = grabbed.map(|(figure, joint)| FigurePick { layer, figure, hand: hand_of(&joint) });
    if pick == app.figure_pick || (pick.is_none() && app.figure_pick.is_none()) {
        return;
    }
    app.ui.status = match &pick {
        Some(p) if p.hand == Some(true) => tl!("Left hand picked: hand poses and Hand Pose go to it; click elsewhere for both hands").to_string(),
        Some(p) if p.hand == Some(false) => tl!("Right hand picked: hand poses and Hand Pose go to it; click elsewhere for both hands").to_string(),
        Some(_) => tl!("Figure picked: poses from the CLIP STUDIO panel go to it; click empty canvas to drop the pick").to_string(),
        None => tl!("Nothing picked").to_string(),
    };
    app.ui.status_error = false;
    app.figure_pick = pick;
}

/// `Some((hand, segment))` for a finger joint such as `lefthandindex3_bb_`: the hand joint's name
/// (`lefthand_bb_`) and the segment number (0 for CLIP STUDIO 5.0's palm bones, 1 at the
/// knuckle, 4 at the tip).
fn finger_joint(name: &str) -> Option<(String, u32)> {
    let n = name.to_ascii_lowercase();
    let at = n.find("hand")?;
    let rest = n.get(at + 4..)?.strip_suffix("_bb_")?;
    let digit = DIGITS.iter().find(|d| rest.starts_with(**d))?;
    let segment = rest.get(digit.len()..)?.parse::<u32>().ok().filter(|s| *s <= 9)?;
    Some((format!("{}hand_bb_", n.get(..at)?), segment))
}

/// Joints that get a handle: the body's main joints, not tips, the root or finger joints (those
/// come per hand, see [`handles`]).
fn shown(j: &JointPoint) -> bool {
    let n = j.name.to_ascii_lowercase();
    j.parent.is_some() && finger_joint(&n).is_none() && !n.contains("end") && !n.contains("root") && !n.starts_with("spine_")
}

fn is_end(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    ((n.ends_with("hand_bb_") || n.ends_with("foot_bb_")) && !n.contains("toe")) || finger_joint(&n).is_some_and(|(_, s)| s >= 4)
}

/// The hands (figure, hand joint) long enough on screen at `zoom` to show their finger joints.
fn open_hands(joints: &[JointPoint], zoom: f64) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    for j in joints {
        let Some((hand, _)) = finger_joint(&j.name) else { continue };
        if out.iter().any(|(f, h)| *f == j.figure && *h == hand) {
            continue;
        }
        let Some(wrist) = joints.iter().find(|w| w.figure == j.figure && w.name.eq_ignore_ascii_case(&hand)) else { continue };
        let reach = joints
            .iter()
            .filter(|t| t.figure == j.figure && finger_joint(&t.name).is_some_and(|(h, _)| h == hand))
            .map(|t| (t.doc[0] - wrist.doc[0]).hypot(t.doc[1] - wrist.doc[1]))
            .filter(|d| d.is_finite())
            .fold(0.0, f64::max);
        if reach * zoom >= FINGER_HAND_MIN {
            out.push((j.figure, hand));
        }
    }
    out
}

/// The figure layer `layer` of `doc`, if it is one.
pub fn figure_layer(doc: &Document, layer: LayerId) -> Option<&Layer> {
    doc.layer(layer).filter(|l| l.figure.is_some() && l.visible)
}

/// The handles of figure layer `layer` seen at `zoom`: the main joints, plus the finger joints
/// of hands at least [`FINGER_HAND_MIN`] screen points long.
pub fn handles(doc: &Document, layer: LayerId, zoom: f64) -> Vec<Handle> {
    let Some(scene) = figure_layer(doc, layer).and_then(|l| l.figure.as_ref()) else { return Vec::new() };
    // Characters (VRM / glTF) carry hair, cloth and helper bones too: only their humanoid
    // joints, which have Prism's names, get dots.
    let character = |i: usize| scene.figures.get(i).is_some_and(|f| f.model.is_some());
    let joints = prism_engine::figure_cmds::joints(doc, layer);
    let open = open_hands(&joints, zoom.max(1e-3));
    joints
        .into_iter()
        .filter(|j| !character(j.figure) || j.name.ends_with("_bb_"))
        .filter_map(|j| {
            let finger = match finger_joint(&j.name) {
                Some((hand, _)) if open.iter().any(|(f, h)| *f == j.figure && *h == hand) => true,
                Some(_) => return None,
                None if shown(&j) => false,
                None => return None,
            };
            Some(Handle { end: is_end(&j.name), finger, depth: j.depth, figure: j.figure, x: j.doc[0], y: j.doc[1], parent: j.parent, joint: j.name })
        })
        .collect()
}

/// The editor is live: Move tool, no transform box, View › Extras on, a figure layer active.
pub fn active(app: &PrismApp) -> bool {
    app.ui.tool == Tool::Move
        && app.ui.view.extras
        && !crate::transform_tool::modal(app)
        && app.session.active().and_then(|st| st.active_layer.and_then(|l| figure_layer(&st.doc, l))).is_some()
}

/// The handles shown now (empty when the editor is not live).
pub fn current(app: &PrismApp) -> Vec<Handle> {
    let Some(st) = app.session.active().filter(|_| active(app)) else { return Vec::new() };
    st.active_layer.map(|l| handles(&st.doc, l, f64::from(app.current_zoom()))).unwrap_or_default()
}

/// The handles that show as dots and are grabbed as such: the finger joints of open hands. The
/// body's joints are not (CLIP STUDIO shows none): a press there takes the skin or a controller.
pub fn dots(handles: &[Handle]) -> Vec<Handle> {
    handles.iter().filter(|h| h.finger).cloned().collect()
}

/// The handle within [`HIT`] screen points of `p`. Of dots that overlap there (within
/// [`OVERLAP`] points of the nearest), the one nearest the camera: the finger in front, not the
/// one hidden behind it, as clicking the model picks the part in front.
pub fn at(handles: &[Handle], p: [f64; 2], zoom: f64) -> Option<Handle> {
    let zoom = zoom.max(1e-3);
    let near: Vec<(&Handle, f64)> = handles.iter().map(|h| (h, (h.x - p[0]).hypot(h.y - p[1]))).filter(|(_, d)| d.is_finite() && *d <= HIT / zoom).collect();
    let best = near.iter().map(|(_, d)| *d).fold(f64::INFINITY, f64::min);
    near.into_iter()
        .filter(|(_, d)| *d <= best + OVERLAP / zoom)
        .min_by(|a, b| a.0.depth.total_cmp(&b.0.depth).then(a.1.total_cmp(&b.1)))
        .map(|(h, _)| h.clone())
}

/// Screen-point angle (degrees, clockwise) from `pivot` to `p`.
fn angle(pivot: [f64; 2], p: [f64; 2]) -> Option<f64> {
    let (dx, dy) = (p[0] - pivot[0], p[1] - pivot[1]);
    (dx.hypot(dy) > 1e-6).then(|| dy.atan2(dx).to_degrees())
}

/// The command a gesture step runs; `None` for no change.
fn step(drag: &FigureDrag, p: [f64; 2], zoom: f64, draft: bool) -> Option<(&'static str, Value)> {
    let zoom = zoom.max(1e-3);
    let (dx, dy) = ((p[0] - drag.last[0]) * zoom, (p[1] - drag.last[1]) * zoom);
    let mut v = match &drag.mode {
        Mode::Orbit => json!({ "orbitBy": [-dx * ORBIT_PER_POINT, dy * ORBIT_PER_POINT] }),
        Mode::Pan => json!({ "panBy": [p[0] - drag.last[0], p[1] - drag.last[1]] }),
        Mode::Dolly => json!({ "dollyBy": (dy * DOLLY_PER_POINT).exp() }),
        Mode::Turn { figure, parent, pivot } => {
            let mut d = angle(*pivot, p)? - angle(*pivot, drag.last)?;
            if d > 180.0 {
                d -= 360.0;
            } else if d < -180.0 {
                d += 360.0;
            }
            json!({ "figure": figure, "joint": parent, "rotateBy": {"axis": "view", "degrees": d} })
        }
        Mode::Twist { figure, parent } => json!({ "figure": figure, "joint": parent, "rotateBy": {"axis": "bone", "degrees": dx * TWIST_PER_POINT} }),
        Mode::Reach { figure, joint } => json!({ "figure": figure, "joint": joint, "point": p }),
        Mode::Pull { figure, joint, offset, hold, along } => {
            let p = match along {
                Some((from, dir, _)) => {
                    let t = (p[0] - from[0]) * dir[0] + (p[1] - from[1]) * dir[1];
                    [from[0] + dir[0] * t, from[1] + dir[1] * t]
                }
                None => p,
            };
            json!({ "figure": figure, "joint": joint, "point": [p[0] - offset[0], p[1] - offset[1]], "hold": hold })
        }
        Mode::Ring { figure, joint, axis, along, .. } => {
            let d = controls::ring_turn(*along, [p[0] - drag.last[0], p[1] - drag.last[1]])?;
            json!({ "figure": figure, "joint": joint, "rotateBy": {"axis": axis, "degrees": d} })
        }
        Mode::BaseRing { figure, axis, along } => {
            let d = controls::ring_turn(*along, [p[0] - drag.last[0], p[1] - drag.last[1]])?;
            let name = ["x", "y", "z"].get(*axis).copied().unwrap_or("y");
            json!({ "figure": figure, "rotateBy": {"axis": name, "degrees": d} })
        }
        Mode::Arrow { figure, axis, step, .. } => {
            let cm = (p[0] - drag.last[0]) * step[0] + (p[1] - drag.last[1]) * step[1];
            json!({ "figure": figure, "translate": [axis[0] * cm, axis[1] * cm, axis[2] * cm] })
        }
        Mode::Size { figure, centre, from, height } => {
            let range = prism_doc::figure::BodyShape::HEIGHT;
            let grown = height * (p[0] - centre[0]).hypot(p[1] - centre[1]) / from.max(1e-6);
            json!({ "figure": figure, "height": grown.clamp(*range.start(), *range.end()) })
        }
        Mode::Bar(c) => match c {
            Control::CamOrbit => json!({ "orbitBy": [-dx * ORBIT_PER_POINT, dy * ORBIT_PER_POINT] }),
            Control::CamPan => json!({ "panBy": [p[0] - drag.last[0], p[1] - drag.last[1]] }),
            Control::CamDolly => json!({ "dollyBy": (dy * DOLLY_PER_POINT).exp() }),
            Control::MoveFloor => json!({ "figure": drag.figure(), "moveBy": {"plane": "floor", "delta": [p[0] - drag.last[0], p[1] - drag.last[1]]} }),
            Control::MoveHeight => json!({ "figure": drag.figure(), "moveBy": {"plane": "height", "delta": [0.0, p[1] - drag.last[1]]} }),
            Control::TurnX => json!({ "figure": drag.figure(), "rotateBy": {"axis": "x", "degrees": dy * TURN_PER_POINT} }),
            Control::TurnY => json!({ "figure": drag.figure(), "rotateBy": {"axis": "y", "degrees": dx * TURN_PER_POINT} }),
            Control::TurnZ => json!({ "figure": drag.figure(), "rotateBy": {"axis": "z", "degrees": -dx * TURN_PER_POINT} }),
            _ => return None,
        },
    };
    let cmd = match drag.mode {
        Mode::Orbit | Mode::Pan | Mode::Dolly | Mode::Bar(Control::CamOrbit | Control::CamPan | Control::CamDolly) => "layer.figure.setCamera",
        Mode::Turn { .. } | Mode::Twist { .. } | Mode::Ring { .. } => "layer.figure.setJoint",
        Mode::Reach { .. } => "layer.figure.reachTo",
        Mode::Pull { .. } => "layer.figure.dragJoint",
        Mode::Size { .. } => "layer.figure.setShape",
        Mode::Bar(_) | Mode::BaseRing { .. } | Mode::Arrow { .. } => "layer.figure.moveFigure",
    };
    v["layer"] = json!(drag.layer.0);
    v["coalesce"] = json!(drag.key);
    v["draft"] = json!(draft);
    Some((cmd, v))
}

/// The pointer path. `true` when the event was the figure editor's.
pub fn pointer(app: &mut PrismApp, ev: ToolEvent, mods: egui::Modifiers) -> bool {
    match ev {
        ToolEvent::Down { x, y, .. } => {
            if app.drag.is_some() || app.ruler_drag.is_some() || app.figure_drag.is_some() || !active(app) {
                return false;
            }
            let Some(layer) = app.session.active().and_then(|st| st.active_layer) else { return false };
            let zoom = f64::from(app.current_zoom());
            let all = current(app);
            let under = at(&dots(&all), [x, y], zoom);
            let grabbed = under.as_ref().map(|h| (h.figure, h.joint.clone()));
            // Buttons first, then the rings of the selected joint, the dots, the body, the camera.
            let figure = controls::target(app, layer);
            let button = app.session.active().and_then(|st| controls::button_at(&controls::buttons(&st.doc, layer, figure, zoom), [x, y]));
            let ring = if button.is_none() {
                controls::selected(app, layer).and_then(|(f, j)| {
                    let st = app.session.active()?;
                    let scene = figure_layer(&st.doc, layer)?.figure.as_ref()?;
                    let (_, rings) = controls::rings(scene, f, &j)?;
                    let (index, along) = controls::ring_at(&rings, [x, y], zoom)?;
                    Some(Mode::Ring { figure: f, joint: j, axis: rings.get(index)?.axis, along, index })
                })
            } else {
                None
            };
            // An arrow of the selected controller: its part slides along one axis.
            let slide = if button.is_none() {
                controls::selected(app, layer).and_then(|(f, j)| {
                    let st = app.session.active()?;
                    let scene = figure_layer(&st.doc, layer)?.figure.as_ref()?;
                    let arrows = controls::joint_arrows(scene, f, &j);
                    let a = arrows.get(controls::arrow_at(&arrows, [x, y], zoom)?)?;
                    let (tip, tail) = (a.shafts[0].1, a.shafts[1].1);
                    let l = (tip[0] - tail[0]).hypot(tip[1] - tail[1]);
                    let c = controls::controllers(&st.doc, layer, f).into_iter().find(|c| c.joint == j)?;
                    let at = prism_engine::figure_cmds::joints(&st.doc, layer).into_iter().find(|p| p.figure == f && p.name == c.drag)?.doc;
                    let hold = controls::held_with(&j).into_iter().map(str::to_string).collect();
                    let along = Some(([x, y], [(tip[0] - tail[0]) / l.max(1e-9), (tip[1] - tail[1]) / l.max(1e-9)], controls::axis_index(a.axis)));
                    Some(Mode::Pull { figure: f, joint: c.drag, offset: [x - at[0], y - at[1]], hold, along })
                })
            } else {
                None
            };
            let ring = slide.or(ring);
            let free = button.is_none() && ring.is_none();
            // A controller disc (a plain press off any finger dot: a zoomed-in hand's dots lie under
            // its disc and keep their own gestures).
            // The manipulator's middle lies between the feet, whose discs reach over it: it wins.
            let middle = free
                && controls::selected(app, layer).is_none()
                && app.session.active().is_some_and(|st| {
                    figure_layer(&st.doc, layer)
                        .and_then(|l| l.figure.as_ref())
                        .and_then(|s| controls::base(s, figure))
                        .is_some_and(|b| controls::base_at(&b, [x, y], zoom) == Some(controls::BaseHit::Middle))
                });
            let disc = if free && !middle && under.is_none() && !(mods.command || mods.shift || mods.alt) {
                app.session.active().and_then(|st| controls::controller_at(&controls::controllers(&st.doc, layer, figure), [x, y], zoom))
            } else {
                None
            };
            // The root manipulator, shown while no part is selected (a finger dot over it keeps its own
            // gestures too).
            let base = if free && disc.is_none() && under.is_none() && controls::selected(app, layer).is_none() {
                app.session.active().and_then(|st| {
                    let scene = figure_layer(&st.doc, layer)?.figure.as_ref()?;
                    let b = controls::base(scene, figure)?;
                    let hit = controls::base_at(&b, [x, y], zoom)?;
                    Some(match hit {
                        controls::BaseHit::Middle => Mode::Bar(Control::MoveFloor),
                        controls::BaseHit::Ring(axis, along) => Mode::BaseRing { figure, axis, along },
                        controls::BaseHit::Arrow(index) => {
                            let a = b.arrows.get(index)?;
                            Mode::Arrow { figure, index, axis: a.axis, step: a.step }
                        }
                        controls::BaseHit::Size => {
                            let from = (x - b.centre[0]).hypot(y - b.centre[1]);
                            Mode::Size { figure, centre: b.centre, from, height: scene.figures.get(figure)?.shape.clamped().height }
                        }
                    })
                })
            } else {
                None
            };
            let under = under.filter(|_| disc.is_none() && base.is_none());
            let body = if free && disc.is_none() && under.is_none() && base.is_none() {
                app.session.active().and_then(|st| controls::part_at(&st.doc, layer, [x, y], zoom))
            } else {
                None
            };
            let button = if matches!(base, Some(Mode::Bar(_))) { Some(Control::MoveFloor) } else { button };
            let mut part = body.as_ref().map(|b| (b.figure, b.turn.clone())).or_else(|| disc.as_ref().map(|c| (c.figure, c.joint.clone())));
            if button.is_some() || base.is_some() {
                part = Some((figure, String::new()));
            }
            let joint_at = |app: &PrismApp, f: usize, name: &str| {
                app.session.active().map(|st| prism_engine::figure_cmds::joints(&st.doc, layer)).and_then(|js| js.into_iter().find(|j| j.figure == f && j.name == name).map(|j| j.doc))
            };
            let mode = match under {
                _ if button.is_some() => Mode::Bar(button.unwrap_or(Control::CamOrbit)),
                _ if ring.is_some() => ring.unwrap_or(Mode::Orbit),
                _ if disc.is_some() => match disc {
                    Some(c) => {
                        let at = joint_at(app, c.figure, &c.drag).unwrap_or([x, y]);
                        let hold = controls::held_with(&c.joint).into_iter().map(str::to_string).collect();
                        Mode::Pull { figure: c.figure, joint: c.drag, offset: [x - at[0], y - at[1]], hold, along: None }
                    }
                    None => Mode::Orbit,
                },
                Some(h) if h.end && mods.command => Mode::Reach { figure: h.figure, joint: h.joint },
                Some(h) => {
                    let Some(parent) = h.parent.clone() else { return false };
                    if mods.shift {
                        Mode::Twist { figure: h.figure, parent }
                    } else {
                        let pivot = joint_at(app, h.figure, &parent).unwrap_or([h.x, h.y]);
                        Mode::Turn { figure: h.figure, parent, pivot }
                    }
                }
                None if base.is_some() => base.unwrap_or(Mode::Orbit),
                None if body.is_some() => match body {
                    Some(b) => {
                        let at = joint_at(app, b.figure, &b.drag).unwrap_or([x, y]);
                        Mode::Pull { figure: b.figure, joint: b.drag, offset: [x - at[0], y - at[1]], hold: Vec::new(), along: None }
                    }
                    None => Mode::Orbit,
                },
                None if mods.shift => Mode::Pan,
                None if mods.alt => Mode::Dolly,
                None => Mode::Orbit,
            };
            app.figure_seq = app.figure_seq.wrapping_add(1);
            app.figure_drag = Some(FigureDrag { mode, layer, last: [x, y], key: format!("figure-{}", app.figure_seq), moved: false, start: [x, y], grabbed, part, button });
            true
        }
        ToolEvent::Move { x, y, .. } | ToolEvent::Up { x, y } => {
            let Some(drag) = app.figure_drag.clone() else { return false };
            let up = matches!(ev, ToolEvent::Up { .. });
            let zoom = f64::from(app.current_zoom());
            let moved = (x - drag.last[0]).abs() > 1e-9 || (y - drag.last[1]).abs() > 1e-9;
            // Within a few points of the press it is still a click: nothing moves yet.
            let clicking = !drag.moved && (x - drag.start[0]).hypot(y - drag.start[1]) * zoom.max(1e-3) < DRAG_START;
            if clicking {
                if up {
                    app.figure_drag = None;
                    if let Some(c) = drag.button {
                        if matches!(c, Control::Previous | Control::Next) {
                            // Step to the figure before or after, round the layer's figures.
                            let count = app.session.active().and_then(|st| figure_layer(&st.doc, drag.layer)).and_then(|l| l.figure.as_ref()).map_or(0, |s| s.figures.len());
                            if count > 0 {
                                let to = if c == Control::Next { (drag.figure() + 1) % count } else { (drag.figure() + count - 1) % count };
                                app.figure_joint = None;
                                click(app, drag.layer, Some((to, String::new())));
                            }
                        } else if let Some((cmd, p)) = controls::click_command(app, c, drag.layer, drag.figure())
                            && let Err(e) = app.run(cmd, p)
                        {
                            app.ui.status = e;
                            app.ui.status_error = true;
                        }
                    } else if matches!(drag.mode, Mode::Ring { .. } | Mode::Pull { along: Some(_), .. }) {
                        // A click on a ring or an arrow keeps the selection.
                    } else if let Some((figure, joint)) = drag.part.clone() {
                        // A click on a body part: its figure is picked and its joint gets the rings.
                        // A hand (or a finger of an open hand) picks that hand, as its dot does.
                        let picked = if hand_of(&joint).is_some() { joint.clone() } else { String::new() };
                        app.figure_joint = Some((drag.layer, figure, joint));
                        click(app, drag.layer, Some((figure, picked)));
                    } else {
                        if drag.grabbed.is_none() {
                            app.figure_joint = None;
                        }
                        click(app, drag.layer, drag.grabbed);
                    }
                }
                return true;
            }
            if drag.button.is_some_and(|c| !c.dragged()) {
                if up {
                    app.figure_drag = None;
                }
                return true;
            }
            if moved && let Some((cmd, p)) = step(&drag, [x, y], zoom, !up) {
                match app.run(cmd, p) {
                    Ok(_) => {
                        if let Some(d) = app.figure_drag.as_mut() {
                            d.moved = true;
                            d.last = [x, y];
                        }
                    }
                    Err(e) => {
                        app.ui.status = e;
                        app.ui.status_error = true;
                    }
                }
            } else if up && drag.moved {
                // The last move was a draft: re-render at full quality into the same step.
                let _ = app.run("layer.figure.setCamera", json!({"layer": drag.layer.0, "coalesce": drag.key}));
                // The part that was pulled stays selected, its rings ready (as in CLIP STUDIO).
                if matches!(drag.mode, Mode::Pull { .. })
                    && let Some((figure, joint)) = drag.part.clone()
                {
                    app.figure_joint = Some((drag.layer, figure, joint));
                }
            }
            if up {
                app.figure_drag = None;
            }
            true
        }
    }
}

/// The cursor over the editor: a hand on a joint, the move cross elsewhere.
pub fn cursor(app: &PrismApp, p: [f64; 2]) -> Option<egui::CursorIcon> {
    if app.figure_drag.is_some() {
        return Some(egui::CursorIcon::Grabbing);
    }
    if !active(app) {
        return None;
    }
    let zoom = f64::from(app.current_zoom());
    if at(&dots(&current(app)), p, zoom).is_some() {
        return Some(egui::CursorIcon::Grab);
    }
    let st = app.session.active()?;
    let layer = st.active_layer?;
    let figure = controls::target(app, layer);
    if controls::button_at(&controls::buttons(&st.doc, layer, figure, zoom), p).is_some() {
        return Some(egui::CursorIcon::PointingHand);
    }
    if controls::controller_at(&controls::controllers(&st.doc, layer, figure), p, zoom).is_some() {
        return Some(egui::CursorIcon::Grab);
    }
    if controls::selected(app, layer).is_none()
        && figure_layer(&st.doc, layer).and_then(|l| l.figure.as_ref()).and_then(|s| controls::base(s, figure)).and_then(|b| controls::base_at(&b, p, zoom)).is_some()
    {
        return Some(egui::CursorIcon::Grab);
    }
    Some(if controls::part_at(&st.doc, layer, p, zoom).is_some() { egui::CursorIcon::Grab } else { egui::CursorIcon::AllScroll })
}

/// The finger dots of open hands and the bones between them, the pick, and the controls, while
/// the editor is live.
pub fn draw(app: &PrismApp, painter: &egui::Painter, xf: &crate::canvas::ViewXform) {
    // Under the controls, and also while a camera slider in Properties turns it with another tool.
    if floor_grid::shown(app, painter.ctx()) {
        floor_grid::draw(app, painter, xf);
    }
    if !active(app) {
        return;
    }
    let t = crate::theme::Tokens::get(painter.ctx());
    let color = t.accent;
    let all = current(app);
    for h in all.iter().filter(|h| h.finger) {
        if let Some(p) = h.parent.as_ref().and_then(|n| all.iter().find(|o| o.figure == h.figure && &o.joint == n)) {
            painter.line_segment([xf.to_screen(p.x as f32, p.y as f32), xf.to_screen(h.x as f32, h.y as f32)], Stroke::new(1.0, color.gamma_multiply(0.7)));
        }
    }
    let hot = app.figure_drag.as_ref().and_then(|d| match &d.mode {
        Mode::Turn { parent, figure, .. } | Mode::Twist { parent, figure } => Some((*figure, parent.clone(), true)),
        Mode::Reach { figure, joint } | Mode::Pull { figure, joint, .. } => Some((*figure, joint.clone(), false)),
        _ => None,
    });
    // The pick: a picked hand gets a ring round its wrist and its finger dots filled (a picked
    // figure shows by its manipulator).
    let picked = app.session.active().and_then(|st| st.active_layer).and_then(|l| picked(app, l));
    let in_pick = |h: &Handle| picked.as_ref().is_some_and(|p| p.figure == h.figure && p.hand.is_some() && hand_of(&h.joint) == p.hand);
    if let Some(p) = &picked
        && let Some(side) = p.side()
        && let Some(w) = all.iter().find(|h| h.figure == p.figure && h.joint.eq_ignore_ascii_case(&format!("{side}hand_bb_")))
    {
        painter.circle_stroke(xf.to_screen(w.x as f32, w.y as f32), 10.0, Stroke::new(2.0, color));
    }
    // Far dots first, so the ones in front are drawn over them.
    let mut order: Vec<&Handle> = all.iter().filter(|h| h.finger).collect();
    order.sort_by(|a, b| b.depth.total_cmp(&a.depth));
    for h in order {
        let at = xf.to_screen(h.x as f32, h.y as f32);
        let grabbed = hot.as_ref().is_some_and(|(f, n, by_parent)| *f == h.figure && if *by_parent { h.parent.as_ref() == Some(n) } else { &h.joint == n });
        let fill = if grabbed || in_pick(h) { color } else { Color32::WHITE };
        let r = if h.end { 3.0 } else { 2.5 };
        painter.circle(at, r, fill, Stroke::new(1.5, color));
    }
    let disc = |joint: &str| {
        let st = app.session.active()?;
        let layer = st.active_layer?;
        controls::controllers(&st.doc, layer, controls::target(app, layer)).into_iter().find(|c| c.drag == joint).map(|c| c.joint)
    };
    let held = match app.figure_drag.as_ref().map(|d| &d.mode) {
        Some(Mode::Bar(Control::MoveFloor)) if app.figure_drag.as_ref().is_some_and(|d| d.button == Some(Control::MoveFloor) && d.part.as_ref().is_some_and(|(_, j)| j.is_empty())) => {
            controls::Held::Button(Control::MoveFloor)
        }
        Some(Mode::Bar(c)) => controls::Held::Button(*c),
        Some(Mode::BaseRing { axis, along, .. }) => controls::Held::Base(controls::BaseHit::Ring(*axis, *along)),
        Some(Mode::Arrow { index, .. }) => controls::Held::Base(controls::BaseHit::Arrow(*index)),
        Some(Mode::Size { .. }) => controls::Held::Base(controls::BaseHit::Size),
        Some(Mode::Ring { index, .. }) => controls::Held::Ring(*index),
        Some(Mode::Pull { along: Some((_, _, axis)), .. }) => controls::Held::Slide(*axis),
        Some(Mode::Pull { joint, .. }) => disc(joint).map_or(controls::Held::Nothing, controls::Held::Controller),
        _ => controls::Held::Nothing,
    };
    controls::draw(app, painter, xf, &held);
}

/// What agents see of the editor (`ui.inspect` › `figureHandles`).
pub fn inspect(app: &PrismApp) -> Value {
    json!(current(app))
}

/// The pick for `ui.inspect` › `figurePick`: `{layer, figure, hand: "left" | "right" | null}`, or
/// `null` when nothing is picked.
pub fn inspect_pick(app: &PrismApp) -> Value {
    app.session.active().and_then(|st| st.active_layer).and_then(|l| picked(app, l)).map_or(Value::Null, |p| json!(p))
}

/// Run a Properties edit: live drafts while a slider drags, the final render on release.
fn run_edit(app: &mut PrismApp, cmd: &str, mut p: Value, restore: Value, r: &egui::Response, key: &str) {
    if let Some(typed) = widgets::typed(r) {
        let _ = match typed {
            widgets::Typed::Changed(n) => crate::typed_edit::keep(app, &r.ctx, n, &crate::typed_edit::key(key, n), cmd, p, restore).map(|_| ()),
            widgets::Typed::Restored(n) => crate::typed_edit::end(app, &r.ctx, n, &crate::typed_edit::key(key, n)),
        };
        return;
    }
    if r.dragged() && r.changed() {
        p["draft"] = json!(true);
        p["coalesce"] = json!(key);
        let _ = app.run(cmd, p);
    } else if r.drag_stopped() || (r.changed() && !r.dragged()) {
        p["coalesce"] = json!(key);
        let _ = app.run(cmd, p);
    }
}

/// Properties section of a figure layer: the figures, camera and look, and its actions.
pub fn properties(app: &mut PrismApp, ui: &mut egui::Ui, layer: &Layer) {
    use crate::props_layout::section;
    let Some(scene) = layer.figure.clone() else { return };
    let id = layer.id.0;
    if section(ui, "figure-figures", "3D Figures") {
        for f in &scene.figures {
            ui.label(egui::RichText::new(&f.name).small());
        }
        ui.add_space(crate::theme::ROW_GAP);
        ui.horizontal_wrapped(|ui| {
            let w = (ui.available_width() / 3.0 - 4.0).max(40.0);
            if widgets::secondary_button(ui, "Fit Figures", w).on_hover_text(tl!("Aim at every figure and fit them to the canvas")).clicked() {
                let _ = app.run("layer.figure.frame", json!({"layer": id, "faceFront": true}));
            }
            if widgets::secondary_button(ui, "Reset Pose", w).on_hover_text(tl!("Prism's standing pose, where each figure stands (a hand: at ease)")).clicked() {
                let _ = app.run("layer.figure.resetPose", json!({"layer": id}));
            }
            if widgets::secondary_button(ui, "Rasterize", w).on_hover_text(tl!("Keep the pixels and drop the 3D figures, to paint on them")).clicked() {
                let _ = app.run("layer.rasterize.figure", json!({"layer": id}));
            }
        });
        ui.add_space(crate::theme::ROW_GAP);
    }
    if section(ui, "figure-camera", "Camera") {
        let c = scene.camera;
        let mut yaw = c.yaw as f32;
        let r = widgets::slider_row(ui, tl!("Turn"), &mut yaw, 0.0..=360.0, "°", None);
        run_edit(app, "layer.figure.setCamera", json!({"layer": id, "yaw": yaw}), json!({"layer": id, "yaw": c.yaw}), &r, &format!("figure-yaw-{id}"));
        floor_grid::slider(&r);
        let mut pitch = c.pitch as f32;
        let r = widgets::slider_row(ui, tl!("Tilt"), &mut pitch, -89.0..=89.0, "°", None);
        run_edit(
            app,
            "layer.figure.setCamera",
            json!({"layer": id, "pitch": pitch}),
            json!({"layer": id, "pitch": c.pitch}),
            &r,
            &format!("figure-pitch-{id}"),
        );
        floor_grid::slider(&r);
        let mut fov = c.fov_deg as f32;
        let r = widgets::slider_row(ui, tl!("Field of view"), &mut fov, 5.0..=120.0, "°", None);
        run_edit(app, "layer.figure.setCamera", json!({"layer": id, "fov": fov}), json!({"layer": id, "fov": c.fov_deg}), &r, &format!("figure-fov-{id}"));
        ui.label(egui::RichText::new(tl!("Drag on the canvas with the Move tool: orbit; ⇧ move; ⌥ zoom; drag a joint to pose it")).small());
        ui.label(egui::RichText::new(tl!("Zoom in on a hand to pose its fingers")).small());
        ui.add_space(crate::theme::ROW_GAP);
    }
    shape_section(app, ui, id, &scene);
    hand_section(app, ui, id, &scene);
    if section(ui, "figure-look", "Look") {
        let l = scene.look;
        let mut outline = l.outline;
        if widgets::checkbox(ui, &mut outline, "Outline").changed() {
            let _ = app.run("layer.figure.setLook", json!({"layer": id, "outline": outline}));
        }
        let mut w = l.outline_width as f32;
        let r = widgets::slider_row(ui, tl!("Line width"), &mut w, 0.0..=8.0, "px", None);
        run_edit(
            app,
            "layer.figure.setLook",
            json!({"layer": id, "outlineWidth": w}),
            json!({"layer": id, "outlineWidth": l.outline_width}),
            &r,
            &format!("figure-line-{id}"),
        );
        // The light, as CLIP STUDIO's light source: where it comes from round the figure and
        // how high.
        for (k, label, range) in [(0usize, tl!("Light direction"), -180.0..=180.0), (1, tl!("Light height"), -90.0..=90.0)] {
            let mut to = l.light;
            let mut v = to.get(k).copied().unwrap_or(0.0) as f32;
            let r = widgets::slider_row(ui, label, &mut v, range, "°", None);
            if let Some(slot) = to.get_mut(k) {
                *slot = f64::from(v);
            }
            run_edit(app, "layer.figure.setLook", json!({"layer": id, "light": to}), json!({"layer": id, "light": l.light}), &r, &format!("figure-light{k}-{id}"));
        }
        let mut shadow = l.shadow;
        if widgets::checkbox(ui, &mut shadow, "Floor shadow").changed() {
            let _ = app.run("layer.figure.setLook", json!({"layer": id, "shadow": shadow}));
        }
        ui.add_space(crate::theme::ROW_GAP);
    }
}

/// The closed shapes at the triangle's bottom corner, as `layer.figure.setHand` names them.
pub const CLOSED: [(&str, &str); 4] = [("fist", "Fist"), ("catPaw", "Cat Paw"), ("tube", "Tube"), ("grip", "Grip")];
/// Which hands the setup poses.
pub const SIDES: [(&str, &str); 3] = [("both", "Both Hands"), ("left", "Left Hand"), ("right", "Right Hand")];
/// The fingers, thumb first, as `layer.figure.setHand` names them.
pub const FINGERS: [(&str, &str); 5] = [("thumb", "Thumb"), ("index", "Index"), ("middle", "Middle"), ("ring", "Ring"), ("pinky", "Little")];

/// Hand setup state of one layer (kept in the UI, as CLIP STUDIO keeps its pad): blend weights
/// (flat, spread, closed), the closed shape, the locked fingers, the side, and a gesture counter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandPad {
    pub weights: [f32; 3],
    pub closed: usize,
    pub locked: [bool; 5],
    pub side: usize,
    seq: u64,
}

impl Default for HandPad {
    fn default() -> Self {
        Self { weights: [1.0, 0.0, 0.0], closed: 0, locked: [false; 5], side: 0, seq: 0 }
    }
}

impl HandPad {
    /// The `layer.figure.setHand` params for layer `layer`.
    pub fn params(&self, layer: u64) -> Value {
        let locked: Vec<&str> = FINGERS.iter().zip(self.locked).filter(|(_, l)| *l).map(|((id, _), _)| *id).collect();
        json!({
            "layer": layer,
            "weights": self.weights,
            "closed": CLOSED.get(self.closed).map_or("fist", |c| c.0),
            "side": SIDES.get(self.side).map_or("both", |c| c.0),
            "locked": locked,
        })
    }
}

/// Room above and below the pad's triangle for the corner names.
const PAD_LABEL: f32 = 16.0;

/// The pad's corners: flat hand top left, spread hand top right, closed hand at the bottom
/// (the names sit above and below them, outside the triangle).
pub fn pad_corners(r: egui::Rect) -> [egui::Pos2; 3] {
    let inset = 8.0;
    [
        egui::pos2(r.left() + inset, r.top() + PAD_LABEL + inset),
        egui::pos2(r.right() - inset, r.top() + PAD_LABEL + inset),
        egui::pos2(r.center().x, r.bottom() - PAD_LABEL - inset),
    ]
}

/// Blend weights for a point on the pad: its barycentric coordinates, clamped into the triangle.
pub fn pad_weights(c: [egui::Pos2; 3], p: egui::Pos2) -> [f32; 3] {
    let (a, b, d) = (c[0], c[1], c[2]);
    let det = (b.y - d.y) * (a.x - d.x) + (d.x - b.x) * (a.y - d.y);
    if det.abs() < 1e-6 {
        return [1.0, 0.0, 0.0];
    }
    let w0 = ((b.y - d.y) * (p.x - d.x) + (d.x - b.x) * (p.y - d.y)) / det;
    let w1 = ((d.y - a.y) * (p.x - d.x) + (a.x - d.x) * (p.y - d.y)) / det;
    let w = [w0.max(0.0), w1.max(0.0), (1.0 - w0 - w1).max(0.0)];
    let sum: f32 = w.iter().sum();
    if sum > 1e-6 && sum.is_finite() { w.map(|v| v / sum) } else { [1.0, 0.0, 0.0] }
}

/// Where weights `w` sit on the pad.
pub fn pad_point(c: [egui::Pos2; 3], w: [f32; 3]) -> egui::Pos2 {
    let sum: f32 = w.iter().sum();
    let w = if sum > 1e-6 && sum.is_finite() { w.map(|v| v / sum) } else { [1.0, 0.0, 0.0] };
    egui::pos2(c[0].x * w[0] + c[1].x * w[1] + c[2].x * w[2], c[0].y * w[0] + c[1].y * w[1] + c[2].y * w[2])
}

/// A label of the hand setup, translated in its own context ("Ring" is a finger here).
fn hand_label(s: &'static str) -> &'static str {
    crate::i18n::tr_ctx(crate::i18n::current(), "hand", s)
}

fn pad_id(layer: u64) -> egui::Id {
    egui::Id::new(("figure-hand-pad", layer))
}

/// The hand setup state of layer `layer` (defaults until the pad is used).
pub fn pad_state(ctx: &egui::Context, layer: u64) -> HandPad {
    ctx.data(|d| d.get_temp::<HandPad>(pad_id(layer))).unwrap_or_default()
}

/// Run the hand setup; `draft` while the pad drags, under the gesture's one history step. A hand
/// picked on the canvas narrows it to that figure's hand.
fn run_hand(app: &mut PrismApp, pad: &HandPad, layer: u64, draft: bool) {
    let mut p = pad.params(layer);
    if let Some(pick) = picked(app, LayerId(layer)) {
        p["figure"] = json!(pick.figure);
        if let Some(side) = pick.side() {
            p["side"] = json!(side);
        }
    }
    p["coalesce"] = json!(format!("figure-hand-{layer}-{}", pad.seq));
    p["draft"] = json!(draft);
    if let Err(e) = app.run("layer.figure.setHand", p) {
        app.ui.status = e;
        app.ui.status_error = true;
    }
}

/// Properties › Hand Pose: CLIP STUDIO's hand setup. Drag in the triangle to blend the hand
/// between flat, spread and the closed shape picked below it; locked fingers keep their pose.
/// Body shape of the picked figure (every figure when none is picked): height, head size, build.
fn shape_section(app: &mut PrismApp, ui: &mut egui::Ui, layer: u64, scene: &prism_doc::FigureScene) {
    use crate::props_layout::section;
    use prism_doc::figure::BodyShape;
    if !section(ui, "figure-shape", "Body Shape") {
        return;
    }
    let pick = picked(app, LayerId(layer)).map(|p| p.figure);
    let Some(shape) = scene.figures.get(pick.unwrap_or(0)).map(|f| f.shape) else { return };
    // A hand by itself has a size, but no head or build.
    let hand = pick.map_or_else(|| scene.figures.iter().all(is_hand_model), |i| scene.figures.get(i).is_some_and(is_hand_model));
    let with = |mut p: Value| {
        if let Some(i) = pick {
            p["figure"] = json!(i);
        }
        p
    };
    let rows: [(&str, &str, f64, std::ops::RangeInclusive<f64>); 3] = [
        (if hand { tl!("Size") } else { tl!("Height") }, "height", shape.height, BodyShape::HEIGHT),
        (tl!("Head size"), "head", shape.head, BodyShape::HEAD),
        (tl!("Build"), "build", shape.build, BodyShape::BUILD),
    ];
    for (label, key, now, range) in rows.into_iter().take(if hand { 1 } else { 3 }) {
        let mut v = (now * 100.0) as f32;
        let r = widgets::slider_row(ui, label, &mut v, (*range.start() * 100.0) as f32..=(*range.end() * 100.0) as f32, "%", None);
        let value = (f64::from(v) / 100.0).clamp(*range.start(), *range.end());
        run_edit(app, "layer.figure.setShape", with(json!({"layer": layer, key: value})), with(json!({"layer": layer, key: now})), &r, &format!("figure-shape-{key}-{layer}"));
    }
    if widgets::secondary_button(ui, "Reset Shape", 110.0).on_hover_text(tl!("The body as it is modelled")).clicked() {
        let _ = app.run("layer.figure.setShape", with(json!({"layer": layer, "reset": true})));
    }
    ui.add_space(crate::theme::ROW_GAP);
}

fn hand_section(app: &mut PrismApp, ui: &mut egui::Ui, layer: u64, scene: &prism_doc::FigureScene) {
    use crate::props_layout::section;
    if !section(ui, "figure-hands", "Hand Pose") {
        return;
    }
    let t = crate::theme::Tokens::get(ui.ctx());
    let mut pad = pad_state(ui.ctx(), layer);
    let before = pad;
    // A hand picked on the canvas decides the side (and a picked figure the figure).
    let pick = picked(app, LayerId(layer));
    let side_now = pick.as_ref().and_then(|p| p.hand).map_or(pad.side, |left| if left { 1 } else { 2 });
    if scene.figures.iter().all(is_hand_model) {
        // Hands by themselves: there is no side to choose.
        pad.side = 0;
    } else {
        ui.horizontal_wrapped(|ui| {
            for (k, (_, label)) in SIDES.iter().enumerate() {
                if widgets::pill_tab(ui, hand_label(label), side_now == k).clicked() {
                    pad.side = k;
                    // Choosing here replaces a picked hand: one side of the same figure, or both.
                    if let Some(p) = &pick {
                        app.figure_pick = Some(FigurePick { hand: matches!(k, 1 | 2).then_some(k == 1), ..p.clone() });
                    }
                }
            }
        });
    }
    ui.label(egui::RichText::new(tl!("Lock Fingers")).small());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (k, (_, label)) in FINGERS.iter().enumerate() {
            let on = pad.locked.get(k).copied().unwrap_or(false);
            let r = widgets::pill_tab(ui, hand_label(label), on).on_hover_text(tl!("A locked finger keeps its pose"));
            if r.clicked()
                && let Some(l) = pad.locked.get_mut(k)
            {
                *l = !on;
            }
        }
    });
    // The triangle pad, centred: CLIP STUDIO's is about as wide as it is tall.
    ui.add_space(crate::theme::ROW_GAP);
    let avail = ui.available_width();
    let w = avail.min(200.0);
    let (row, _) = ui.allocate_exact_size(egui::vec2(avail, 150.0), egui::Sense::hover());
    let r = egui::Rect::from_center_size(row.center(), egui::vec2(w, 150.0));
    let resp = ui.interact(r, pad_id(layer).with("pad"), egui::Sense::click_and_drag());
    let c = pad_corners(r);
    let painter = ui.painter_at(r.expand(6.0));
    painter.add(egui::Shape::convex_polygon(c.to_vec(), t.field, Stroke::new(1.0, t.text_dim)));
    let font = egui::FontId::proportional(11.0);
    let closed_label = CLOSED.get(pad.closed).map_or("Fist", |c| c.1);
    painter.text(egui::pos2(c[0].x - 4.0, r.top()), egui::Align2::LEFT_TOP, hand_label("Flat"), font.clone(), t.text_dim);
    painter.text(egui::pos2(c[1].x + 4.0, r.top()), egui::Align2::RIGHT_TOP, hand_label("Spread"), font.clone(), t.text_dim);
    painter.text(egui::pos2(c[2].x, r.bottom()), egui::Align2::CENTER_BOTTOM, hand_label(closed_label), font, t.text_dim);
    if resp.drag_started() || resp.clicked() {
        pad.seq = pad.seq.wrapping_add(1);
    }
    let mut run = None;
    if (resp.dragged() || resp.clicked() || resp.drag_started())
        && let Some(p) = resp.interact_pointer_pos()
    {
        let nw = pad_weights(c, p);
        if nw != pad.weights || resp.clicked() {
            pad.weights = nw;
            run = Some(!resp.clicked());
        }
    }
    if resp.drag_stopped() {
        run = Some(false);
    }
    let at = pad_point(c, pad.weights);
    painter.circle(at, 5.0, t.accent, Stroke::new(1.5, Color32::WHITE));
    let label = format!(
        "{} {:.0}% · {} {:.0}% · {} {:.0}%",
        hand_label("Flat"),
        pad.weights[0] * 100.0,
        hand_label("Spread"),
        pad.weights[1] * 100.0,
        hand_label(closed_label),
        pad.weights[2] * 100.0
    );
    resp.on_hover_text(tl!("Drag in the triangle to blend the hands between flat, spread and closed"))
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Slider, true, &label));
    ui.horizontal_wrapped(|ui| {
        for (k, (_, label)) in CLOSED.iter().enumerate() {
            if widgets::pill_tab(ui, hand_label(label), pad.closed == k).clicked() && pad.closed != k {
                pad.closed = k;
                pad.seq = pad.seq.wrapping_add(1);
                run = Some(false);
            }
        }
    });
    if pad != before {
        ui.data_mut(|d| d.insert_temp(pad_id(layer), pad));
    }
    if let Some(draft) = run {
        run_hand(app, &pad, layer, draft);
    }
    ui.add_space(crate::theme::ROW_GAP);
}

#[cfg(test)]
mod tests;
