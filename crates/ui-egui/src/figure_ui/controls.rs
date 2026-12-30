//! Posing a 3D figure by its body, as CLIP STUDIO's drawing figures: grab any part and pull it
//! (whole-body IK, `layer.figure.dragJoint`), right-click a part to fix its joint in place, click
//! a part for the three rings that turn its joint about one axis each, and two rows of buttons:
//! above the figure the ones to drag on (camera: turn, move, zoom; figure: over the floor, up and
//! down, turn about X, Y, Z), below it the ones to click (flip the pose, reset it, free the fixed
//! joints, next camera angle, fit, stand on the floor).
use super::{HIT, figure_layer, finger_joint, open_hands, picked};
use crate::PrismApp;
use egui::{Color32, Pos2, Stroke};
use prism_algo::figure3d::camera::View;
use prism_algo::figure3d::math::{V3, add, cross, dot, normalize_or, rotate, scale};
use prism_algo::figure3d::pick::SkinHit;
use prism_algo::figure3d::skeleton::pose;
use prism_doc::{Document, FigureScene, LayerId};
use serde::Serialize;
use serde_json::{Value, json};

/// A button's side and the gap between buttons, in screen points.
const SIDE: f64 = 22.0;
const GAP: f64 = 3.0;
/// The rows' distance from the figure's top and bottom joints (screen points).
const ABOVE: f64 = 40.0;
const BELOW: f64 = 16.0;
/// Radius of the rings round a joint (centimetres): a body joint, a finger joint.
const RING: f64 = 9.0;
const FINGER_RING: f64 = 2.2;
const RING_MAX: f64 = 24.0;
/// Points on a ring.
const RING_POINTS: usize = 48;
/// The root manipulator: its rings' radius, cm; its middle handle's, screen points; how far along
/// the radius its arrows start and end; and the size ring's radius over the rings'.
const BASE: f64 = 42.0;
/// The same rings' radius under a hand by itself, cm.
const HAND_BASE: f64 = 4.5;
const BASE_MIDDLE: f64 = 7.0;
const ARROW: (f64, f64) = (0.22, 0.62);
const SIZE_RING: f64 = 1.14;
/// A controller disc's radius, screen points.
/// The least a controller disc is wide (its radius, screen pixels), and its radius on the
/// body, centimetres: CLIP STUDIO's discs are about as wide as the head.
const DISC: f64 = 7.0;
const DISC_CM: f64 = 8.0;
/// The joints with a controller disc: head, chest, hips, hands, feet.
pub const CONTROLLERS: [&str; 7] = ["head_bb_", "spine2_bb_", "hips_bb_", "lefthand_bb_", "righthand_bb_", "leftfoot_bb_", "rightfoot_bb_"];
/// How near a ring the pointer grabs it (screen points).
const RING_HIT: f64 = 6.0;
/// A body part is grabbed within this share of the figure's size on the picture from its bone:
/// the trunk and head, a limb, a finger.
const TRUNK: f64 = 0.075;
const LIMB: f64 = 0.032;
const FINGER: f64 = 0.008;
/// A figure's height, cm, for turning those shares into thicknesses.
const BODY: f64 = 175.0;
/// The camera angles the angle button steps through (turn, tilt): front, three-quarter, side,
/// back, other side, from above.
pub const ANGLES: [(f64, f64); 6] = [(0.0, 0.0), (35.0, 15.0), (90.0, 0.0), (180.0, 0.0), (270.0, 0.0), (0.0, 80.0)];

/// A button of the two rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Control {
    CamOrbit,
    CamPan,
    CamDolly,
    MoveFloor,
    MoveHeight,
    TurnX,
    TurnY,
    TurnZ,
    Previous,
    Next,
    Flip,
    Reset,
    Free,
    Angle,
    Fit,
    Ground,
}

const DRAGGED: [Control; 8] =
    [Control::CamOrbit, Control::CamPan, Control::CamDolly, Control::MoveFloor, Control::MoveHeight, Control::TurnX, Control::TurnY, Control::TurnZ];
const CLICKED: [Control; 8] = [Control::Previous, Control::Next, Control::Flip, Control::Reset, Control::Free, Control::Angle, Control::Fit, Control::Ground];

impl Control {
    /// Dragged on (the upper row), not clicked.
    pub fn dragged(self) -> bool {
        DRAGGED.contains(&self)
    }

    pub fn label(self) -> &'static str {
        match self {
            Control::CamOrbit => tl!("Turn the camera (drag)"),
            Control::CamPan => tl!("Move the camera (drag)"),
            Control::CamDolly => tl!("Move the camera nearer or farther (drag)"),
            Control::MoveFloor => tl!("Move the figure over the floor (drag)"),
            Control::MoveHeight => tl!("Move the figure up or down (drag)"),
            Control::TurnX => tl!("Tip the figure forward or back (drag)"),
            Control::TurnY => tl!("Turn the figure about (drag)"),
            Control::TurnZ => tl!("Tip the figure sideways (drag)"),
            Control::Previous => tl!("Previous figure"),
            Control::Next => tl!("Next figure"),
            Control::Flip => tl!("Flip the pose left to right"),
            Control::Reset => tl!("Reset the pose"),
            Control::Free => tl!("Free every fixed joint"),
            Control::Angle => tl!("Next camera angle"),
            Control::Fit => tl!("Fit the figure to the canvas"),
            Control::Ground => tl!("Stand the figure on the floor"),
        }
    }
}

/// One button on the canvas (document pixels).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Button {
    pub control: Control,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

/// The figure the buttons belong to: the picked one, else the first.
pub fn target(app: &PrismApp, layer: LayerId) -> usize {
    picked(app, layer).map_or(0, |p| p.figure)
}

/// The two rows of buttons of figure `figure` of layer `layer`, seen at `zoom`.
pub fn buttons(doc: &Document, layer: LayerId, figure: usize, zoom: f64) -> Vec<Button> {
    let zoom = zoom.max(1e-3);
    let joints = prism_engine::figure_cmds::joints(doc, layer);
    let mine = || joints.iter().filter(|j| j.figure == figure && j.doc.iter().all(|v| v.is_finite()));
    if mine().next().is_none() {
        return Vec::new();
    }
    let (x0, x1) = mine().fold((f64::INFINITY, f64::NEG_INFINITY), |a, j| (a.0.min(j.doc[0]), a.1.max(j.doc[0])));
    let (y0, y1) = mine().fold((f64::INFINITY, f64::NEG_INFINITY), |a, j| (a.0.min(j.doc[1]), a.1.max(j.doc[1])));
    let cx = (x0 + x1) / 2.0;
    let (side, gap) = (SIDE / zoom, GAP / zoom);
    let row = |controls: &[Control], top: f64| -> Vec<Button> {
        let w = controls.len() as f64 * side + controls.len().saturating_sub(1) as f64 * gap;
        controls
            .iter()
            .enumerate()
            .map(|(k, c)| {
                let x = cx - w / 2.0 + k as f64 * (side + gap);
                Button { control: *c, x0: x, y0: top, x1: x + side, y1: top + side }
            })
            .collect()
    };
    let mut out = row(&DRAGGED, y0 - ABOVE / zoom - side);
    out.extend(row(&CLICKED, y1 + BELOW / zoom));
    out
}

/// The button under the document point `p`.
pub fn button_at(buttons: &[Button], p: [f64; 2]) -> Option<Control> {
    buttons.iter().find(|b| p[0] >= b.x0 && p[0] <= b.x1 && p[1] >= b.y0 && p[1] <= b.y1).map(|b| b.control)
}

/// A body part under the pointer.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub figure: usize,
    /// The joint a drag pulls (and a right-click fixes): the far end of the part's bone.
    pub drag: String,
    /// The joint the part turns about: where the rings go.
    pub turn: String,
}

fn is_trunk(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with("hips") || n.starts_with("spine") || n.starts_with("neck") || n.starts_with("head")
}

fn distance(a: V3, b: V3) -> f64 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    dot(d, d).sqrt()
}

fn segment_distance(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> (f64, f64) {
    let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = vx * vx + vy * vy;
    let t = if l2 > 1e-12 { (((p[0] - a[0]) * vx + (p[1] - a[1]) * vy) / l2).clamp(0.0, 1.0) } else { 0.0 };
    ((p[0] - a[0] - vx * t).hypot(p[1] - a[1] - vy * t), t)
}

/// The part whose skin was hit: the joint the skin follows turns it, and a pull moves the far
/// end of its bone (the hips for the pelvis and belly, the wrist for a hand, the ankle for a
/// foot). Skin of a closed hand's fingers, and of a character's hair or cloth, belongs to the
/// body joint above it.
fn part_of(scene: &FigureScene, joints: &[prism_algo::figure3d::JointPoint], hit: &SkinHit, p: [f64; 2], zoom: f64) -> Option<Part> {
    let f = scene.figures.get(hit.figure)?;
    let mine: Vec<&prism_algo::figure3d::JointPoint> = joints.iter().filter(|j| j.figure == hit.figure && j.doc.iter().all(|v| v.is_finite())).collect();
    let by = |n: &str| mine.iter().find(|j| j.name == n).copied();
    let open = open_hands(joints, zoom);
    let character = f.model.is_some();
    let mut name = hit.joint.clone();
    for _ in 0..prism_doc::figure::MAX_DEPTH {
        let closed_finger = finger_joint(&name).is_some_and(|(hand, _)| !open.iter().any(|(of, h)| *of == hit.figure && *h == hand));
        if !(closed_finger || (character && !name.ends_with("_bb_"))) {
            break;
        }
        name = by(&name)?.parent.clone()?;
    }
    let own = by(&name)?;
    let children: Vec<&prism_algo::figure3d::JointPoint> = mine.iter().filter(|j| j.parent.as_deref() == Some(name.as_str())).copied().collect();
    let child = children.iter().find(|c| is_trunk(&c.name)).or_else(|| children.iter().find(|c| !character || c.name.ends_with("_bb_"))).or(children.first());
    let lower = name.to_ascii_lowercase();
    let hips = |n: &str| n.to_ascii_lowercase().starts_with("hips");
    let belly = is_trunk(&name) && own.parent.as_deref().is_some_and(hips) && child.is_some_and(|c| segment_distance(p, own.doc, c.doc).1 < 0.6);
    let drag = if hips(&name) || lower.ends_with("hand_bb_") || lower.ends_with("foot_bb_") {
        name.clone()
    } else if lower.contains("toe") || belly {
        own.parent.clone().unwrap_or_else(|| name.clone())
    } else {
        child.map_or_else(|| name.clone(), |c| c.name.clone())
    };
    Some(Part { figure: hit.figure, drag, turn: name })
}

/// The body part of layer `layer` under the document point `p`: the part whose skin is drawn
/// there (so an arm lying on the body is grabbed, not the body behind it). Figures drawn
/// without a mesh are grabbed by their bones ([`bone_at`]).
pub fn part_at(doc: &Document, layer: LayerId, p: [f64; 2], zoom: f64) -> Option<Part> {
    let zoom = zoom.max(1e-3);
    let scene = figure_layer(doc, layer)?.figure.as_ref()?;
    match prism_engine::figure_cmds::surface_at(doc, layer, p) {
        Some(hit) => {
            let joints = prism_engine::figure_cmds::joints(doc, layer);
            part_of(scene, &joints, &hit, p, zoom).or_else(|| bone_at(doc, layer, p, zoom))
        }
        None if prism_algo::figure3d::body::builtin().is_some() || scene.figures.iter().all(|f| f.model.is_some()) => None,
        None => bone_at(doc, layer, p, zoom),
    }
}

/// The body part under `p` by the bones alone: the bone nearest the camera among those the
/// point is close enough to (a trunk is wide, a limb narrow).
pub fn bone_at(doc: &Document, layer: LayerId, p: [f64; 2], zoom: f64) -> Option<Part> {
    let zoom = zoom.max(1e-3);
    let scene = figure_layer(doc, layer)?.figure.as_ref()?;
    let joints = prism_engine::figure_cmds::joints(doc, layer);
    let open = open_hands(&joints, zoom);
    let mut best: Option<(f64, Part)> = None;
    for (fi, f) in scene.figures.iter().enumerate() {
        let mine: Vec<_> = joints.iter().filter(|j| j.figure == fi && j.doc.iter().all(|v| v.is_finite())).collect();
        let (x0, x1) = mine.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, j| (a.0.min(j.doc[0]), a.1.max(j.doc[0])));
        let (y0, y1) = mine.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, j| (a.0.min(j.doc[1]), a.1.max(j.doc[1])));
        let extent = (x1 - x0).hypot(y1 - y0);
        if !extent.is_finite() || extent <= 0.0 {
            continue;
        }
        for j in &mine {
            let Some(parent) = j.parent.as_ref().and_then(|n| mine.iter().find(|o| &o.name == n)) else { continue };
            // The tree's root has no bone of its own; characters pose by their humanoid joints.
            if parent.parent.is_none() || (f.model.is_some() && !(j.name.ends_with("_bb_") && parent.name.ends_with("_bb_"))) {
                continue;
            }
            let share = match finger_joint(&j.name) {
                Some((hand, _)) if open.iter().any(|(of, h)| *of == fi && *h == hand) => FINGER,
                Some(_) => continue,
                // The pelvis is as wide as its two bones to the thighs are long.
                None if parent.name.to_ascii_lowercase().starts_with("hips") && !is_trunk(&j.name) => LIMB * 1.6,
                None if is_trunk(&parent.name) => TRUNK,
                None => LIMB,
            };
            let (d, t) = segment_distance(p, parent.doc, j.doc);
            let reach = (extent * share).max(HIT / zoom);
            if d > reach {
                continue;
            }
            let thick = share * BODY * (1.0 - (d / reach).powi(2)).max(0.0).sqrt();
            let depth = parent.depth + (j.depth - parent.depth) * t - thick;
            if best.as_ref().is_none_or(|(b, _)| depth < *b) {
                let hips = |n: &str| n.to_ascii_lowercase().starts_with("hips");
                let belly = parent.parent.as_deref().filter(|g| hips(g) && is_trunk(&parent.name) && t < 0.6);
                let drag = match belly {
                    Some(g) => g.to_string(),
                    None if hips(&parent.name) => parent.name.clone(),
                    None => j.name.clone(),
                };
                best = Some((depth, Part { figure: fi, drag, turn: parent.name.clone() }));
            }
        }
    }
    best.map(|(_, p)| p)
}

/// Where the skin of joint `joint` of figure `figure` shows, for marking the selected part: the
/// joint's own skin, and for a hand, a foot or the head everything below it too.
pub fn marked(doc: &Document, layer: LayerId, figure: usize, joint: &str) -> std::sync::Arc<Vec<[[f64; 2]; 3]>> {
    type Kept = Option<(FigureScene, usize, String, std::sync::Arc<Vec<[[f64; 2]; 3]>>)>;
    static KEPT: std::sync::Mutex<Kept> = std::sync::Mutex::new(None);
    let none = || std::sync::Arc::new(Vec::new());
    let Some(scene) = figure_layer(doc, layer).and_then(|l| l.figure.as_ref()) else { return none() };
    let mut kept = KEPT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((s, f, j, out)) = kept.as_ref()
        && *f == figure
        && j == joint
        && s == scene
    {
        return out.clone();
    }
    let lower = joint.to_ascii_lowercase();
    let whole = (lower.ends_with("hand_bb_") || lower.ends_with("foot_bb_") || lower.starts_with("head")) && finger_joint(joint).is_none();
    let names: Vec<String> = match scene.figures.get(figure).and_then(|f| f.root.find(joint)) {
        Some(j) if whole => j.walk().into_iter().map(|(_, c)| c.name.clone()).collect(),
        Some(j) => vec![j.name.clone()],
        None => return none(),
    };
    let out = std::sync::Arc::new(prism_engine::figure_cmds::showing(doc, layer, figure, &names));
    *kept = Some((scene.clone(), figure, joint.to_string(), out.clone()));
    out
}

/// A controller disc: a part of the body to move by itself (CLIP STUDIO's purple discs).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Controller {
    pub figure: usize,
    pub joint: String,
    /// The joint a drag on the disc pulls.
    pub drag: String,
    pub x: f64,
    pub y: f64,
    /// The disc's radius on the body, document pixels (see [`Controller::radius`]).
    pub r: f64,
    #[serde(skip)]
    pub depth: f64,
}

impl Controller {
    /// The disc's radius at this zoom, document pixels: its size on the body, and never too
    /// small to press.
    pub fn radius(&self, zoom: f64) -> f64 {
        self.r.max(DISC / zoom.max(1e-3))
    }
}

/// The controller discs of figure `figure`: on the head, chest, hips, hands and feet (none on a hand
/// by itself: the disc would cover it, and CLIP STUDIO shows none there).
pub fn controllers(doc: &Document, layer: LayerId, figure: usize) -> Vec<Controller> {
    let Some(scene) = figure_layer(doc, layer).and_then(|l| l.figure.as_ref()) else { return Vec::new() };
    if scene.figures.get(figure).is_none_or(super::is_hand_model) {
        return Vec::new();
    }
    let joints = prism_engine::figure_cmds::joints(doc, layer);
    let mine: Vec<_> = joints.iter().filter(|j| j.figure == figure && j.doc.iter().all(|v| v.is_finite())).collect();
    let view = View::new(&scene.camera, scene.placement);
    let posed = scene.figures.get(figure).map(pose).unwrap_or_default();
    // How wide DISC_CM is on the picture at a joint: the widest of its three axes.
    let wide = |name: &str| -> f64 {
        let (Some(view), Some(j)) = (view.as_ref(), posed.iter().find(|p| p.name == name)) else { return 0.0 };
        let Some((c, _)) = view.project(j.pos) else { return 0.0 };
        [[DISC_CM, 0.0, 0.0], [0.0, DISC_CM, 0.0], [0.0, 0.0, DISC_CM]]
            .iter()
            .filter_map(|a| view.project(add(j.pos, *a)).map(|(p, _)| (p[0] - c[0]).hypot(p[1] - c[1])))
            .filter(|d| d.is_finite())
            .fold(0.0, f64::max)
    };
    CONTROLLERS
        .iter()
        .filter_map(|name| {
            let j = mine.iter().find(|j| j.name.eq_ignore_ascii_case(name))?;
            // The head's disc sits in the middle of the head, and pulls the head's top.
            let top = j.name.to_ascii_lowercase().starts_with("head").then(|| mine.iter().find(|c| c.parent.as_deref() == Some(j.name.as_str()))).flatten();
            let (x, y) = top.map_or((j.doc[0], j.doc[1]), |t| ((j.doc[0] + t.doc[0]) / 2.0, (j.doc[1] + t.doc[1]) / 2.0));
            Some(Controller { figure, joint: j.name.clone(), drag: top.map_or_else(|| j.name.clone(), |t| t.name.clone()), x, y, r: wide(&j.name), depth: j.depth })
        })
        .collect()
}

/// The controller disc under `p`: the nearest the camera of those within reach.
pub fn controller_at(list: &[Controller], p: [f64; 2], zoom: f64) -> Option<Controller> {
    let zoom = zoom.max(1e-3);
    list.iter().filter(|c| (c.x - p[0]).hypot(c.y - p[1]) <= c.radius(zoom)).min_by(|a, b| a.depth.total_cmp(&b.depth)).cloned()
}

/// The joints that stay where they are while a controller's `joint` is pulled: the hands and
/// feet under the hips and the chest (as CLIP STUDIO's waist controller leaves them), so the
/// arms and legs bend instead of the figure sliding.
pub fn held_with(joint: &str) -> Vec<&'static str> {
    let n = joint.to_ascii_lowercase();
    if n.starts_with("hips") || n.starts_with("spine") { vec!["leftfoot_bb_", "rightfoot_bb_", "lefthand_bb_", "righthand_bb_"] } else { Vec::new() }
}

/// One of the three rings round a joint.
#[derive(Clone, Debug, PartialEq)]
pub struct Ring {
    /// The axis it turns the joint about (world).
    pub axis: V3,
    /// Its outline, document pixels: a positive turn about `axis` runs along the points.
    pub points: Vec<[f64; 2]>,
}

/// A ring round the world point `centre`, about `axis`, `radius` centimetres wide.
fn ring(view: &View, centre: V3, axis: V3, radius: f64) -> Ring {
    let u = normalize_or(cross(axis, if axis[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] }), [1.0, 0.0, 0.0]);
    let v = cross(axis, u);
    let points = (0..=RING_POINTS)
        .filter_map(|k| {
            let a = k as f64 / RING_POINTS as f64 * std::f64::consts::TAU;
            view.project(add(centre, add(scale(u, radius * a.cos()), scale(v, radius * a.sin())))).map(|(d, _)| d)
        })
        .collect();
    Ring { axis, points }
}

/// How wide a joint's rings are, centimetres: as wide as its bone is long (CLIP STUDIO's rings
/// reach the next joint), within limits.
fn ring_radius(posed: &[prism_algo::figure3d::skeleton::Posed], joint: &str) -> Option<f64> {
    let index = posed.iter().position(|p| p.name == joint)?;
    let at = posed.get(index)?.pos;
    let bone = posed.iter().filter(|c| c.parent == Some(index)).map(|c| distance(c.pos, at)).fold(0.0, f64::max);
    let wide = if finger_joint(joint).is_some() { FINGER_RING } else { (bone * 0.85).clamp(RING, RING_MAX) };
    // A controller's rings go round its disc.
    Some(if CONTROLLERS.iter().any(|c| c.eq_ignore_ascii_case(joint)) { wide.max(DISC_CM * 1.5) } else { wide })
}

/// The arrows of a selected controller's joint (none for other joints): the part slides along
/// the world's X, Y and Z, as the manipulator of a CLIP STUDIO controller.
pub fn joint_arrows(scene: &FigureScene, figure: usize, joint: &str) -> Vec<Arrow> {
    if !CONTROLLERS.iter().any(|c| c.eq_ignore_ascii_case(joint)) {
        return Vec::new();
    }
    let Some(view) = View::new(&scene.camera, scene.placement) else { return Vec::new() };
    let Some(f) = scene.figures.get(figure) else { return Vec::new() };
    let posed = pose(f);
    let (Some(j), Some(radius)) = (posed.iter().find(|p| p.name == joint), ring_radius(&posed, joint)) else { return Vec::new() };
    arrows(&view, j.pos, radius * 1.5)
}

/// The arrows along the world's axes at the world point `middle`, for rings `radius` wide.
fn arrows(view: &View, middle: V3, radius: f64) -> Vec<Arrow> {
    let axes: [V3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    axes.iter()
        .filter_map(|a| {
            let at = |k: f64| view.project(add(middle, scale(*a, radius * k))).map(|(d, _)| d);
            let shafts = [(at(ARROW.0)?, at(ARROW.1)?), (at(-ARROW.0)?, at(-ARROW.1)?)];
            let (tip, tail) = (shafts[0].1, shafts[1].1);
            let (sx, sy) = (tip[0] - tail[0], tip[1] - tail[1]);
            let l2 = sx * sx + sy * sy;
            // An axis that points at the camera has no arrow to pull.
            (l2 > 16.0).then(|| Arrow { axis: *a, shafts, step: [sx * 2.0 * ARROW.1 * radius / l2, sy * 2.0 * ARROW.1 * radius / l2] })
        })
        .collect()
}

/// The arrow (its index) within reach of `p`.
pub fn arrow_at(arrows: &[Arrow], p: [f64; 2], zoom: f64) -> Option<usize> {
    let zoom = zoom.max(1e-3);
    arrows
        .iter()
        .enumerate()
        .map(|(i, a)| (i, a.shafts.iter().map(|(from, tip)| segment_distance(p, *from, *tip).0).fold(f64::INFINITY, f64::min)))
        .filter(|(_, d)| *d <= RING_HIT / zoom)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// The rings round joint `joint` of figure `figure` (about the joint's own X, Y and Z), and the
/// joint's place on the document.
pub fn rings(scene: &FigureScene, figure: usize, joint: &str) -> Option<([f64; 2], Vec<Ring>)> {
    let view = View::new(&scene.camera, scene.placement)?;
    let posed = pose(scene.figures.get(figure)?);
    let j = posed.iter().find(|p| p.name == joint)?;
    let (centre, _) = view.project(j.pos)?;
    let radius = ring_radius(&posed, joint)?;
    let axes: [V3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let out = axes.iter().map(|e| ring(&view, j.pos, normalize_or(rotate(j.rot, *e), *e), radius)).collect();
    Some((centre, out))
}

/// The ring (its index) whose outline passes within [`RING_HIT`] screen points of `p`, and the
/// outline's direction there: document pixels along the ring for a degree of turn.
pub fn ring_at(rings: &[Ring], p: [f64; 2], zoom: f64) -> Option<(usize, [f64; 2])> {
    let zoom = zoom.max(1e-3);
    let per_segment = 360.0 / RING_POINTS as f64;
    rings
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let (d, along) = r
                .points
                .windows(2)
                .filter_map(|w| {
                    let (a, b) = (*w.first()?, *w.get(1)?);
                    Some((segment_distance(p, a, b).0, [(b[0] - a[0]) / per_segment, (b[1] - a[1]) / per_segment]))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))?;
            (d <= RING_HIT / zoom).then_some((i, d, along))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _, along)| (i, along))
}

/// The degrees a ring grabbed where it runs `along` (see [`ring_at`]) turns for the pointer
/// moving by `delta` document pixels: the pointer pulls the ring round.
pub fn ring_turn(along: [f64; 2], delta: [f64; 2]) -> Option<f64> {
    let l2 = along[0] * along[0] + along[1] * along[1];
    (l2 > 1e-12).then(|| (delta[0] * along[0] + delta[1] * along[1]) / l2)
}

/// An arrow of the root manipulator: the figure slides along a world axis.
#[derive(Clone, Debug, PartialEq)]
pub struct Arrow {
    pub axis: V3,
    /// Its two shafts, document pixels: (from, tip) towards +axis and towards −axis.
    pub shafts: [([f64; 2], [f64; 2]); 2],
    /// Centimetres along `axis` for a document pixel of pointer travel in x and in y.
    pub step: [f64; 2],
}

/// The manipulator at a figure's feet (CLIP STUDIO's root manipulator): three rings that turn
/// the whole figure about the world's X, Y and Z, arrows that slide it along them, a middle
/// handle that moves it over the floor, and an outer ring that sizes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Base {
    /// The middle, document pixels.
    pub centre: [f64; 2],
    pub rings: Vec<Ring>,
    pub arrows: Vec<Arrow>,
    /// The size ring's radius, document pixels.
    pub size: f64,
}

/// Which part of the root manipulator is under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BaseHit {
    Middle,
    /// A ring (0: about X, 1: Y, 2: Z) and its direction there (see [`ring_at`]).
    Ring(usize, [f64; 2]),
    /// An arrow, by its index in [`Base::arrows`].
    Arrow(usize),
    Size,
}

/// The root manipulator of figure `figure`.
pub fn base(scene: &FigureScene, figure: usize) -> Option<Base> {
    let view = View::new(&scene.camera, scene.placement)?;
    let f = scene.figures.get(figure)?;
    let posed = pose(f);
    let floor = posed.iter().map(|p| p.pos[1]).fold(f64::INFINITY, f64::min);
    let hips = posed.iter().find(|p| p.name.to_ascii_lowercase().starts_with("hips")).or(posed.first())?;
    let middle = [hips.pos[0], floor, hips.pos[2]];
    if !middle.iter().all(|v| v.is_finite()) {
        return None;
    }
    let (centre, _) = view.project(middle)?;
    let radius = if super::is_hand_model(f) { HAND_BASE } else { BASE } * f.shape.clamped().height;
    let axes: [V3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let rings: Vec<Ring> = axes.iter().map(|a| ring(&view, middle, *a, radius)).collect();
    let arrows = arrows(&view, middle, radius);
    let reach = rings.iter().flat_map(|r| r.points.iter()).map(|p| (p[0] - centre[0]).hypot(p[1] - centre[1])).filter(|d| d.is_finite()).fold(0.0, f64::max);
    Some(Base { centre, rings, arrows, size: reach * SIZE_RING })
}

/// The part of the root manipulator within reach of `p`: an arrow, the middle, a ring, the
/// size ring.
pub fn base_at(base: &Base, p: [f64; 2], zoom: f64) -> Option<BaseHit> {
    let zoom = zoom.max(1e-3);
    if let Some(i) = arrow_at(&base.arrows, p, zoom) {
        return Some(BaseHit::Arrow(i));
    }
    let from_middle = (p[0] - base.centre[0]).hypot(p[1] - base.centre[1]);
    if from_middle <= BASE_MIDDLE / zoom {
        return Some(BaseHit::Middle);
    }
    if let Some((i, along)) = ring_at(&base.rings, p, zoom) {
        return Some(BaseHit::Ring(i, along));
    }
    ((from_middle - base.size).abs() <= RING_HIT / zoom).then_some(BaseHit::Size)
}

/// The joint whose rings show on layer `layer`, if it still exists: (figure, joint).
pub fn selected(app: &PrismApp, layer: LayerId) -> Option<(usize, String)> {
    let (l, figure, joint) = app.figure_joint.clone()?;
    let st = app.session.active()?;
    let scene = figure_layer(&st.doc, layer)?.figure.as_ref()?;
    (l == layer && scene.figures.get(figure).is_some_and(|f| f.root.find(&joint).is_some())).then_some((figure, joint))
}

/// The next of [`ANGLES`] after the camera's `yaw` and `pitch`.
pub fn next_angle(yaw: f64, pitch: f64) -> (f64, f64) {
    let near = |a: &(f64, f64)| {
        let d = (a.0 - yaw).rem_euclid(360.0);
        d.min(360.0 - d) < 1.0 && (a.1 - pitch).abs() < 1.0
    };
    let at = ANGLES.iter().position(near);
    ANGLES.get(at.map_or(0, |i| (i + 1) % ANGLES.len())).copied().unwrap_or((0.0, 0.0))
}

/// What a click on a lower-row button runs.
pub fn click_command(app: &PrismApp, control: Control, layer: LayerId, figure: usize) -> Option<(&'static str, Value)> {
    let id = layer.0;
    Some(match control {
        Control::Flip => ("layer.figure.flipPose", json!({"layer": id, "figure": figure})),
        Control::Reset => ("layer.figure.resetPose", json!({"layer": id, "figure": figure})),
        Control::Free => ("layer.figure.setPin", json!({"layer": id, "figure": figure, "clear": true})),
        Control::Fit => ("layer.figure.frame", json!({"layer": id})),
        Control::Ground => ("layer.figure.moveFigure", json!({"layer": id, "figure": figure, "ground": true})),
        Control::Angle => {
            let st = app.session.active()?;
            let c = figure_layer(&st.doc, layer)?.figure.as_ref()?.camera;
            let (yaw, pitch) = next_angle(c.yaw, c.pitch);
            ("layer.figure.setCamera", json!({"layer": id, "yaw": yaw, "pitch": pitch}))
        }
        _ => return None,
    })
}

/// A right-click at the document point `p`: fix (or free) the joint of the part there. `true`
/// when there was a part.
pub fn secondary(app: &mut PrismApp, p: [f64; 2]) -> bool {
    if !super::active(app) {
        return false;
    }
    let Some(layer) = app.session.active().and_then(|st| st.active_layer) else { return false };
    let zoom = f64::from(app.current_zoom());
    let dot = super::at(&super::dots(&super::current(app)), p, zoom).map(|h| (h.figure, h.joint));
    let part = dot.or_else(|| app.session.active().and_then(|st| part_at(&st.doc, layer, p, zoom)).map(|part| (part.figure, part.drag)));
    let Some((figure, joint)) = part else { return false };
    match app.run("layer.figure.setPin", json!({"layer": layer.0, "figure": figure, "joint": joint})) {
        Ok(r) => {
            let on = r.get("pins").and_then(Value::as_array).is_some_and(|a| a.iter().any(|v| v.as_str() == Some(joint.as_str())));
            app.ui.status = if on { tl!("Joint fixed: it stays put while you drag other parts; right-click it again to free it") } else { tl!("Joint freed") }.to_string();
            app.ui.status_error = false;
        }
        Err(e) => {
            app.ui.status = e;
            app.ui.status_error = true;
        }
    }
    true
}

/// The fixed joints of layer `layer` as handles-like points: (figure, joint, x, y).
pub fn pins(doc: &Document, layer: LayerId) -> Vec<(usize, String, f64, f64)> {
    let Some(scene) = figure_layer(doc, layer).and_then(|l| l.figure.as_ref()) else { return Vec::new() };
    if scene.figures.iter().all(|f| f.pins.is_empty()) {
        return Vec::new();
    }
    prism_engine::figure_cmds::joints(doc, layer)
        .into_iter()
        .filter(|j| scene.figures.get(j.figure).is_some_and(|f| f.pins.contains(&j.name)))
        .map(|j| (j.figure, j.name, j.doc[0], j.doc[1]))
        .collect()
}

fn arrow(painter: &egui::Painter, from: Pos2, to: Pos2, stroke: Stroke) {
    painter.line_segment([from, to], stroke);
    let d = (to - from).normalized();
    let n = egui::vec2(-d.y, d.x);
    painter.line_segment([to, to - d * 3.5 + n * 2.5], stroke);
    painter.line_segment([to, to - d * 3.5 - n * 2.5], stroke);
}

fn arc(painter: &egui::Painter, c: Pos2, rx: f32, ry: f32, from: f32, to: f32, stroke: Stroke) {
    let pts: Vec<Pos2> = (0..=16)
        .map(|k| {
            let a = (from + (to - from) * k as f32 / 16.0).to_radians();
            c + egui::vec2(rx * a.cos(), ry * a.sin())
        })
        .collect();
    if let (Some(a), Some(b)) = (pts.get(pts.len().saturating_sub(2)).copied(), pts.last().copied()) {
        let d = (b - a).normalized();
        let n = egui::vec2(-d.y, d.x);
        painter.line_segment([b, b - d * 3.0 + n * 2.2], stroke);
        painter.line_segment([b, b - d * 3.0 - n * 2.2], stroke);
    }
    painter.add(egui::Shape::line(pts, stroke));
}

/// A button's picture, drawn with lines so it needs no font or image.
fn icon(painter: &egui::Painter, r: egui::Rect, control: Control, color: Color32) {
    let s = Stroke::new(1.4, color);
    let c = r.center();
    let v = |x: f32, y: f32| c + egui::vec2(x, y);
    match control {
        Control::CamOrbit => {
            arc(painter, c, 6.5, 6.5, 200.0, 500.0, s);
            painter.circle_filled(c, 1.6, color);
        }
        Control::CamPan => {
            arrow(painter, c, v(7.0, 0.0), s);
            arrow(painter, c, v(-7.0, 0.0), s);
            arrow(painter, c, v(0.0, 7.0), s);
            arrow(painter, c, v(0.0, -7.0), s);
        }
        Control::CamDolly => {
            painter.circle_stroke(v(-1.5, -1.5), 4.5, s);
            painter.line_segment([v(2.0, 2.0), v(6.5, 6.5)], s);
        }
        Control::MoveFloor => {
            painter.add(egui::Shape::closed_line(vec![v(-7.0, 5.0), v(-3.0, -1.0), v(7.0, -1.0), v(3.0, 5.0)], s));
            arrow(painter, v(0.0, 2.0), v(0.0, -7.0), s);
        }
        Control::MoveHeight => {
            arrow(painter, c, v(0.0, -7.0), s);
            arrow(painter, c, v(0.0, 7.0), s);
            painter.line_segment([v(-5.0, 7.5), v(5.0, 7.5)], s);
        }
        Control::TurnX => {
            painter.line_segment([v(-7.5, 0.0), v(7.5, 0.0)], s);
            arc(painter, c, 3.0, 6.0, -60.0, 240.0, s);
        }
        Control::TurnY => {
            painter.line_segment([v(0.0, -7.5), v(0.0, 7.5)], s);
            arc(painter, c, 6.0, 3.0, -150.0, 150.0, s);
        }
        Control::TurnZ => {
            painter.circle_filled(c, 1.6, color);
            arc(painter, c, 6.0, 6.0, -30.0, 270.0, s);
        }
        Control::Previous => {
            painter.add(egui::Shape::line(vec![v(3.0, -6.0), v(-3.0, 0.0), v(3.0, 6.0)], s));
        }
        Control::Next => {
            painter.add(egui::Shape::line(vec![v(-3.0, -6.0), v(3.0, 0.0), v(-3.0, 6.0)], s));
        }
        Control::Flip => {
            painter.line_segment([v(0.0, -7.0), v(0.0, 7.0)], Stroke::new(1.0, color));
            painter.add(egui::Shape::closed_line(vec![v(-2.0, -5.0), v(-7.0, 4.0), v(-2.0, 4.0)], s));
            painter.add(egui::Shape::closed_line(vec![v(2.0, -5.0), v(7.0, 4.0), v(2.0, 4.0)], s));
        }
        Control::Reset => {
            painter.circle_stroke(v(0.0, -5.0), 2.0, s);
            painter.line_segment([v(0.0, -3.0), v(0.0, 2.5)], s);
            painter.line_segment([v(-4.5, -1.0), v(4.5, -1.0)], s);
            painter.line_segment([v(0.0, 2.5), v(-3.0, 7.5)], s);
            painter.line_segment([v(0.0, 2.5), v(3.0, 7.5)], s);
        }
        Control::Free => {
            painter.circle_stroke(c, 5.5, s);
            painter.line_segment([v(-4.0, 4.0), v(4.0, -4.0)], s);
        }
        Control::Angle => {
            painter.add(egui::Shape::closed_line(vec![v(-6.0, -2.0), v(1.0, -2.0), v(1.0, 5.0), v(-6.0, 5.0)], s));
            painter.add(egui::Shape::line(vec![v(-6.0, -2.0), v(-2.0, -6.0), v(5.0, -6.0), v(5.0, 1.0), v(1.0, 5.0)], s));
            painter.line_segment([v(1.0, -2.0), v(5.0, -6.0)], s);
        }
        Control::Fit => {
            for (sx, sy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                painter.add(egui::Shape::line(vec![v(sx * 6.5, sy * 2.5), v(sx * 6.5, sy * 6.5), v(sx * 2.5, sy * 6.5)], s));
            }
        }
        Control::Ground => {
            painter.line_segment([v(-7.0, 6.5), v(7.0, 6.5)], s);
            arrow(painter, v(0.0, -7.0), v(0.0, 5.0), s);
        }
    }
}

const AXIS_COLORS: [Color32; 3] = [Color32::from_rgb(232, 72, 72), Color32::from_rgb(72, 190, 96), Color32::from_rgb(72, 128, 240)];
const PIN_COLOR: Color32 = Color32::from_rgb(40, 120, 255);
/// The selected part's tint and the controller discs, as CLIP STUDIO colours them.
const MARK: Color32 = Color32::from_rgba_premultiplied(86, 22, 28, 92);
const DISC_COLOR: Color32 = Color32::from_rgba_premultiplied(84, 62, 150, 150);
const SIZE_COLOR: Color32 = Color32::from_rgb(168, 180, 204);

/// What of the controls is in use (drawn lit).
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Held {
    #[default]
    Nothing,
    Button(Control),
    /// A ring of the selected joint.
    Ring(usize),
    /// An arrow of the selected controller, by its axis (0: X, 1: Y, 2: Z).
    Slide(usize),
    Base(BaseHit),
    /// A controller disc, by its joint.
    Controller(String),
}

/// An arrow's two shafts with their heads.
fn shaft(painter: &egui::Painter, at: &dyn Fn([f64; 2]) -> Pos2, a: &Arrow, color: Color32, lit: bool) {
    for (from, tip) in a.shafts {
        let (from, tip) = (at(from), at(tip));
        painter.line_segment([from, tip], Stroke::new(if lit { 4.0 } else { 3.0 }, color));
        let d = (tip - from).normalized();
        let n = egui::vec2(-d.y, d.x);
        painter.add(egui::Shape::convex_polygon(vec![tip + d * 7.0, tip + n * 5.0, tip - n * 5.0], color, Stroke::NONE));
    }
}

pub fn axis_index(axis: V3) -> usize {
    axis.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).map_or(0, |(i, _)| i)
}

/// The selected part's tint and rings, the controller discs, the root manipulator, the fixed
/// joints and the buttons, over the editor's dots.
pub fn draw(app: &PrismApp, painter: &egui::Painter, xf: &crate::canvas::ViewXform, held: &Held) {
    let Some(st) = app.session.active() else { return };
    let Some(layer) = st.active_layer else { return };
    let t = crate::theme::Tokens::get(painter.ctx());
    let zoom = f64::from(app.current_zoom());
    let at = |p: [f64; 2]| xf.to_screen(p[0] as f32, p[1] as f32);
    let figure = target(app, layer);
    let scene = figure_layer(&st.doc, layer).and_then(|l| l.figure.as_ref());
    let chosen = selected(app, layer);
    // The selected part, tinted where its skin shows.
    if let Some((f, joint)) = &chosen {
        let tris = marked(&st.doc, layer, *f, joint);
        if !tris.is_empty() {
            let mut mesh = egui::Mesh::default();
            for tri in tris.iter() {
                let i = u32::try_from(mesh.vertices.len()).unwrap_or(0);
                for p in tri {
                    mesh.colored_vertex(at(*p), MARK);
                }
                mesh.add_triangle(i, i + 1, i + 2);
            }
            painter.add(egui::Shape::mesh(mesh));
        }
    }
    // The controller discs.
    for c in controllers(&st.doc, layer, figure) {
        let lit = *held == Held::Controller(c.joint.clone());
        painter.circle(at([c.x, c.y]), (c.radius(zoom) * zoom) as f32, if lit { DISC_COLOR.gamma_multiply(1.5) } else { DISC_COLOR }, Stroke::new(1.0, Color32::from_white_alpha(if lit { 230 } else { 120 })));
    }
    // The selected joint's rings.
    if let Some((f, joint)) = &chosen
        && let Some((centre, rings)) = scene.and_then(|s| rings(s, *f, joint))
    {
        for (i, r) in rings.iter().enumerate() {
            let color = AXIS_COLORS.get(i).copied().unwrap_or(t.accent);
            let width = if *held == Held::Ring(i) { 3.0 } else { 1.8 };
            painter.add(egui::Shape::line(r.points.iter().map(|p| at(*p)).collect(), Stroke::new(width, color)));
        }
        for a in scene.map(|s| joint_arrows(s, *f, joint)).unwrap_or_default() {
            let k = axis_index(a.axis);
            shaft(painter, &at, &a, AXIS_COLORS.get(k).copied().unwrap_or(t.accent), *held == Held::Slide(k));
        }
        painter.circle(at(centre), 3.5, t.accent, Stroke::new(1.0, Color32::WHITE));
    }
    // The root manipulator of the figure the buttons act on, while no part is selected (as CLIP
    // STUDIO swaps it for the part's rings).
    if chosen.is_none()
        && let Some(b) = scene.and_then(|s| base(s, figure))
    {
        let c = at(b.centre);
        let radius = (at([b.centre[0] + b.size, b.centre[1]]) - c).length();
        let lit = *held == Held::Base(BaseHit::Size);
        painter.circle_stroke(c, radius, Stroke::new(if lit { 4.5 } else { 3.0 }, SIZE_COLOR));
        for (sx, sy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let corner = c + egui::vec2(sx, sy) * radius * std::f32::consts::FRAC_1_SQRT_2;
            painter.rect_filled(egui::Rect::from_center_size(corner, egui::vec2(9.0, 9.0)), 1.0, SIZE_COLOR);
        }
        for (i, r) in b.rings.iter().enumerate() {
            let color = AXIS_COLORS.get(i).copied().unwrap_or(t.accent);
            let lit = matches!(held, Held::Base(BaseHit::Ring(k, _)) if *k == i);
            painter.add(egui::Shape::line(r.points.iter().map(|p| at(*p)).collect(), Stroke::new(if lit { 3.2 } else { 2.0 }, color)));
        }
        for (i, a) in b.arrows.iter().enumerate() {
            shaft(painter, &at, a, AXIS_COLORS.get(axis_index(a.axis)).copied().unwrap_or(t.accent), *held == Held::Base(BaseHit::Arrow(i)));
        }
        let lit = *held == Held::Base(BaseHit::Middle);
        painter.circle(c, BASE_MIDDLE as f32, if lit { t.accent } else { Color32::from_gray(150) }, Stroke::new(1.5, Color32::from_gray(70)));
    }
    // Fixed joints: a blue square round the joint, as CLIP STUDIO marks them.
    for (_, _, x, y) in pins(&st.doc, layer) {
        let r = egui::Rect::from_center_size(at([x, y]), egui::vec2(18.0, 18.0));
        painter.rect_stroke(r.expand(1.0), 1.0, Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Outside);
        painter.rect_stroke(r, 1.0, Stroke::new(2.0, PIN_COLOR), egui::StrokeKind::Inside);
    }
    // The two rows of buttons.
    let all = buttons(&st.doc, layer, figure, zoom);
    let hover = painter.ctx().pointer_hover_pos().map(|p| xf.to_doc(p)).and_then(|d| button_at(&all, d));
    let pressed = match held {
        Held::Button(c) => Some(*c),
        _ => None,
    };
    for b in &all {
        let r = egui::Rect::from_two_pos(at([b.x0, b.y0]), at([b.x1, b.y1]));
        let lit = pressed == Some(b.control) || hover == Some(b.control);
        painter.rect_filled(r, 4.0, if lit { t.accent } else { t.dock.gamma_multiply(0.92) });
        painter.rect_stroke(r, 4.0, Stroke::new(1.0, t.text_dim.gamma_multiply(0.6)), egui::StrokeKind::Inside);
        icon(painter, r, b.control, if lit { Color32::WHITE } else { t.text });
    }
    if let Some(c) = hover.or(pressed)
        && let Some(b) = all.iter().find(|b| b.control == c)
    {
        let r = egui::Rect::from_two_pos(at([b.x0, b.y0]), at([b.x1, b.y1]));
        let pos = egui::pos2(r.center().x, if c.dragged() { r.top() - 4.0 } else { r.bottom() + 4.0 });
        let align = if c.dragged() { egui::Align2::CENTER_BOTTOM } else { egui::Align2::CENTER_TOP };
        let galley = painter.layout_no_wrap(c.label().to_string(), egui::FontId::proportional(11.0), t.text);
        let bg = align.anchor_size(pos, galley.size()).expand(3.0);
        painter.rect_filled(bg, 3.0, t.dock);
        painter.galley(bg.min + egui::vec2(3.0, 3.0), galley, t.text);
    }
}

/// What agents see of the controls (`ui.inspect` › `figureControls`).
pub fn inspect(app: &PrismApp) -> Value {
    let Some(st) = app.session.active().filter(|_| super::active(app)) else { return Value::Null };
    let Some(layer) = st.active_layer else { return Value::Null };
    let zoom = f64::from(app.current_zoom());
    let figure = target(app, layer);
    let pins: Vec<Value> = pins(&st.doc, layer).into_iter().map(|(f, j, x, y)| json!({"figure": f, "joint": j, "x": x, "y": y})).collect();
    let rings = selected(app, layer).and_then(|(f, j)| {
        let scene = figure_layer(&st.doc, layer)?.figure.as_ref()?;
        let (centre, rings) = rings(scene, f, &j)?;
        let rings: Vec<Value> = rings.iter().map(|r| json!({"axis": r.axis, "points": r.points.iter().step_by(6).collect::<Vec<_>>()})).collect();
        Some(json!({"figure": f, "joint": j, "x": centre[0], "y": centre[1], "rings": rings}))
    });
    let scene = figure_layer(&st.doc, layer).and_then(|l| l.figure.as_ref());
    let base = scene.and_then(|scene| base(scene, figure)).map(|b| {
        let rings: Vec<Value> = b.rings.iter().map(|r| json!({"axis": r.axis, "points": r.points.iter().step_by(6).collect::<Vec<_>>()})).collect();
        let arrows: Vec<Value> = b.arrows.iter().map(|a| json!({"axis": a.axis, "tips": [a.shafts[0].1, a.shafts[1].1]})).collect();
        json!({"x": b.centre[0], "y": b.centre[1], "rings": rings, "arrows": arrows, "size": b.size})
    });
    json!({"figure": figure, "buttons": buttons(&st.doc, layer, figure, zoom), "pins": pins, "selected": rings, "base": base, "controllers": controllers(&st.doc, layer, figure), "floorGrid": super::floor_grid::turning(app)})
}

