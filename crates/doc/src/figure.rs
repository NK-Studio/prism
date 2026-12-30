//! 3D figure layers: posable mannequins, as CLIP STUDIO PAINT's 3D drawing figures. Pure data;
//! the renderer is `prism_algo::figure3d`, the commands `prism_engine::figure_cmds`. A layer with
//! [`Layer::figure`](crate::Layer::figure) keeps its rendered pixels as ordinary raster content,
//! so everything that reads pixels works unchanged; editing the scene re-renders them.
//!
//! Space: centimetres, Y up, right-handed. A joint's `offset` is its position in its parent's
//! frame and `rotation` its local rotation (unit quaternion `[w, x, y, z]`), the convention of
//! CLIP STUDIO's `.pep` pose files, whose joint names Prism keeps so poses map onto the figure.

use prism_geom::Affine;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Largest character model file a figure may carry (bytes).
pub const MAX_MODEL_BYTES: usize = 256 << 20;

/// A character model a figure is drawn with instead of Prism's mannequin: the original VRM /
/// glTF file, kept whole (`.prism` stores it as a blob; it is parsed when drawn). The figure's
/// joints are the model's skeleton.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FigureModel {
    /// The file's name (`character.vrm`), which also tells its kind.
    pub file_name: String,
    #[serde(skip)]
    pub bytes: Arc<Vec<u8>>,
}

impl PartialEq for FigureModel {
    fn eq(&self, other: &Self) -> bool {
        self.file_name == other.file_name && (Arc::ptr_eq(&self.bytes, &other.bytes) || self.bytes == other.bytes)
    }
}

/// Joints one figure may hold (a CLIP STUDIO figure has 67; VRM characters with hair and cloth
/// bones run to a few hundred).
pub const MAX_JOINTS: usize = 1024;
/// Deepest joint nesting accepted.
pub const MAX_DEPTH: usize = 64;
/// Figures one layer may hold.
pub const MAX_FIGURES: usize = 16;
/// Longest kept name (characters).
pub const MAX_NAME: usize = 255;
/// Largest coordinate magnitude accepted (centimetres): far beyond any figure.
pub const MAX_COORD: f64 = 1e6;

/// The figures of one layer, the camera they are seen through and how they are drawn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FigureScene {
    pub figures: Vec<Figure>,
    pub camera: FigureCamera,
    pub look: FigureLook,
    /// Camera image plane (see [`FigureCamera::FOCAL`]) to document pixels. Moving, scaling or
    /// rotating the layer composes into it, so a re-render lands where the pixels were.
    pub placement: Affine,
}

impl Default for FigureScene {
    fn default() -> Self {
        Self { figures: Vec::new(), camera: FigureCamera::default(), look: FigureLook::default(), placement: Affine::IDENTITY }
    }
}

/// One posable figure.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Figure {
    pub name: String,
    /// Where the pose came from (a CLIP STUDIO material name or file), if anywhere.
    pub source: Option<String>,
    pub root: Joint,
    /// The character drawn for this figure (none: Prism's mannequin).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<FigureModel>,
    /// Joints held in place while other parts are dragged (CLIP STUDIO's fixed joints), by name.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pins: Vec<String>,
    /// How tall, how big-headed and how heavily built the figure is.
    #[serde(skip_serializing_if = "BodyShape::is_plain")]
    pub shape: BodyShape,
}

/// A figure's build, as factors of the body it is drawn with (1: as modelled).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BodyShape {
    /// The whole figure's size.
    pub height: f64,
    /// The head's size against the body (a bigger head: fewer heads tall).
    pub head: f64,
    /// How thick the trunk and limbs are.
    pub build: f64,
}

impl Default for BodyShape {
    fn default() -> Self {
        Self { height: 1.0, head: 1.0, build: 1.0 }
    }
}

impl BodyShape {
    pub const HEIGHT: std::ops::RangeInclusive<f64> = 0.5..=1.5;
    pub const HEAD: std::ops::RangeInclusive<f64> = 0.6..=1.8;
    pub const BUILD: std::ops::RangeInclusive<f64> = 0.6..=1.6;

    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }

    /// The shape with every factor inside its range (a factor that is not a number: 1).
    pub fn clamped(self) -> Self {
        let fit = |v: f64, r: &std::ops::RangeInclusive<f64>| if v.is_finite() { v.clamp(*r.start(), *r.end()) } else { 1.0 };
        Self { height: fit(self.height, &Self::HEIGHT), head: fit(self.head, &Self::HEAD), build: fit(self.build, &Self::BUILD) }
    }
}

impl Default for Figure {
    fn default() -> Self {
        Self { name: "Figure".into(), source: None, root: Joint::default(), model: None, pins: Vec::new(), shape: BodyShape::default() }
    }
}

/// One joint and the joints that hang from it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Joint {
    pub name: String,
    /// Local rotation, unit quaternion `[w, x, y, z]`.
    pub rotation: [f64; 4],
    /// Position in the parent's frame (centimetres).
    pub offset: [f64; 3],
    pub children: Vec<Joint>,
}

impl Default for Joint {
    fn default() -> Self {
        Self { name: String::new(), rotation: [1.0, 0.0, 0.0, 0.0], offset: [0.0; 3], children: Vec::new() }
    }
}

/// An orbit camera around `target`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FigureCamera {
    /// The point the camera looks at (centimetres).
    pub target: [f64; 3],
    /// Turn around the vertical axis, degrees (0 = looking along −Z, from the figure's front).
    pub yaw: f64,
    /// Tilt, degrees (positive looks down from above), within ±89.
    pub pitch: f64,
    /// Distance from the target, centimetres.
    pub distance: f64,
    /// Vertical field of view, degrees.
    pub fov_deg: f64,
}

impl FigureCamera {
    /// The image plane spans this many units over the field of view's height, so a figure's
    /// image size does not depend on the document; [`FigureScene::placement`] scales it.
    pub const FOCAL_SPAN: f64 = 1000.0;
    pub const MIN_DISTANCE: f64 = 1.0;
    pub const MAX_DISTANCE: f64 = 1e5;
    pub const MIN_FOV: f64 = 5.0;
    pub const MAX_FOV: f64 = 120.0;
    pub const MAX_PITCH: f64 = 89.0;
}

impl Default for FigureCamera {
    fn default() -> Self {
        Self { target: [0.0, 90.0, 0.0], yaw: 0.0, pitch: 0.0, distance: 400.0, fov_deg: 35.0 }
    }
}

/// How figures are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FigureLook {
    /// Surface colour, linear 0..1 RGB before shading.
    pub color: [f32; 3],
    /// Draw silhouette and crease lines.
    pub outline: bool,
    /// Line width in document pixels.
    pub outline_width: f64,
    /// Where the light comes from, seen from the camera, degrees: round the figure (0 from the
    /// viewer, positive from the right) and its height (positive from above).
    pub light: [f64; 2],
    /// The figures cast a shadow on the floor, away from the light (CLIP STUDIO's floor shadow).
    /// Off in files saved before there was one, so they keep their look.
    #[serde(default)]
    pub shadow: bool,
}

impl FigureLook {
    pub const MAX_OUTLINE: f64 = 64.0;
    /// The light a figure layer starts with: from the upper left, a little towards the viewer.
    pub const LIGHT: [f64; 2] = [-25.0, 33.6];
}

impl Default for FigureLook {
    fn default() -> Self {
        Self { color: [0.82, 0.82, 0.84], outline: true, outline_width: 1.5, light: Self::LIGHT, shadow: true }
    }
}

impl Joint {
    /// Every joint, depth first, with its depth (the root is 0). Stops at [`MAX_DEPTH`].
    pub fn walk(&self) -> Vec<(usize, &Joint)> {
        let mut out = Vec::new();
        let mut stack = vec![(0usize, self)];
        while let Some((d, j)) = stack.pop() {
            out.push((d, j));
            if d < MAX_DEPTH {
                stack.extend(j.children.iter().rev().map(|c| (d + 1, c)));
            }
        }
        out
    }

    /// The joint named `name`, depth first.
    pub fn find(&self, name: &str) -> Option<&Joint> {
        self.walk().into_iter().map(|(_, j)| j).find(|j| j.name == name)
    }

    /// The joint named `name`, mutably (depth first, bounded by [`MAX_DEPTH`]).
    pub fn find_mut(&mut self, name: &str) -> Option<&mut Joint> {
        fn go<'a>(j: &'a mut Joint, name: &str, depth: usize) -> Option<&'a mut Joint> {
            if j.name == name {
                return Some(j);
            }
            if depth >= MAX_DEPTH {
                return None;
            }
            j.children.iter_mut().find_map(|c| go(c, name, depth + 1))
        }
        go(self, name, 0)
    }

    /// The names from the root to `name` (inclusive), or `None` when absent.
    pub fn path_to(&self, name: &str) -> Option<Vec<String>> {
        fn go(j: &Joint, name: &str, depth: usize, path: &mut Vec<String>) -> bool {
            path.push(j.name.clone());
            if j.name == name {
                return true;
            }
            if depth < MAX_DEPTH && j.children.iter().any(|c| go(c, name, depth + 1, path)) {
                return true;
            }
            path.pop();
            false
        }
        let mut path = Vec::new();
        go(self, name, 0, &mut path).then_some(path)
    }
}

fn finite(v: &[f64]) -> bool {
    v.iter().all(|x| x.is_finite() && x.abs() <= MAX_COORD)
}

/// A unit quaternion from any finite one; identity for a zero or non-finite input.
pub fn normalize_quat(q: [f64; 4]) -> [f64; 4] {
    let n = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    if n.is_finite() && n > 1e-12 { q.map(|v| v / n) } else { [1.0, 0.0, 0.0, 0.0] }
}

/// A right-side joint hanging off another right-side joint (everything of the right arm and leg
/// but the shoulder and thigh, which hang off the torso), in any letter case. CLIP STUDIO's
/// frames have its offset's `y` and `z` opposite its left twin's, and some of its files copy the
/// left's instead (docs/sut-analysis.md › Pose materials).
pub fn is_mirrored_joint(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with("right") && n != "rightshoulder_bb_" && n != "rightupleg_bb_"
}

/// How a skeleton in CLIP STUDIO's frames holds its right arm and leg, by its left and right
/// twins' offsets: positive when they copy the left's `y` and `z`, negative when they mirror
/// them (as they lie), 0 when it has no twins to compare.
pub fn right_side_vote<'a>(joints: impl IntoIterator<Item = (&'a str, [f64; 3])>) -> f64 {
    let mut left = std::collections::HashMap::new();
    let mut right = Vec::new();
    for (name, offset) in joints {
        let name = name.to_ascii_lowercase();
        if let Some(rest) = name.strip_prefix("left") {
            left.insert(rest.to_string(), offset);
        } else if is_mirrored_joint(&name) {
            right.push((name.get("right".len()..).unwrap_or("").to_string(), offset));
        }
    }
    right.iter().filter_map(|(rest, [_, ry, rz])| left.get(rest).map(|[_, ly, lz]| ly * ry + lz * rz)).sum()
}

impl Figure {
    /// Put back the right arm and leg of a figure saved while Prism read every CLIP STUDIO pose
    /// as a copied one (before 2026-12-30): their joints were flipped, which turned the right
    /// hand half a turn round on its wrist. Figures on Prism's own skeleton, characters and
    /// figures that are right already are left alone. Returns whether anything changed.
    pub fn restore_right_side(&mut self) -> bool {
        fn flip(j: &mut Joint, depth: usize) {
            if is_mirrored_joint(&j.name) {
                let [x, y, z] = j.offset;
                j.offset = [x, -y, -z];
            }
            if depth < MAX_DEPTH {
                j.children.iter_mut().for_each(|c| flip(c, depth + 1));
            }
        }
        // CLIP STUDIO's bones lie along local X, Prism's spine along Y.
        let csp_frames = self.root.find("spine_bb_").is_some_and(|s| s.offset[0].abs() > s.offset[1].abs());
        let flipped = self.model.is_none() && csp_frames && right_side_vote(self.root.walk().into_iter().map(|(_, j)| (j.name.as_str(), j.offset))) > 0.0;
        if flipped {
            flip(&mut self.root, 0);
        }
        flipped
    }

    /// Check counts, depth, names and numbers; a scene that passes renders without surprises.
    pub fn validate(&self) -> Result<(), String> {
        if self.name.chars().count() > MAX_NAME {
            return Err("figure name is too long".into());
        }
        if let Some(m) = &self.model
            && (m.file_name.chars().count() > MAX_NAME || m.bytes.len() > MAX_MODEL_BYTES)
        {
            return Err("figure model is too large".into());
        }
        let mut count = 0usize;
        let mut stack = vec![(0usize, &self.root)];
        while let Some((d, j)) = stack.pop() {
            count += 1;
            if count > MAX_JOINTS {
                return Err(format!("a figure holds at most {MAX_JOINTS} joints"));
            }
            if d > MAX_DEPTH {
                return Err(format!("figure joints nest deeper than {MAX_DEPTH}"));
            }
            if j.name.chars().count() > MAX_NAME {
                return Err("joint name is too long".into());
            }
            if !finite(&j.offset) || !finite(&j.rotation) {
                return Err(format!("joint {:?} has an invalid value", j.name));
            }
            let n = j.rotation.iter().map(|v| v * v).sum::<f64>();
            if !(1e-6..=1e6).contains(&n) {
                return Err(format!("joint {:?} has a zero rotation", j.name));
            }
            stack.extend(j.children.iter().map(|c| (d + 1, c)));
        }
        Ok(())
    }
}

impl FigureScene {
    /// Check every figure, the camera, the look and the placement.
    pub fn validate(&self) -> Result<(), String> {
        if self.figures.len() > MAX_FIGURES {
            return Err(format!("a layer holds at most {MAX_FIGURES} figures"));
        }
        for f in &self.figures {
            f.validate()?;
        }
        let c = &self.camera;
        if !finite(&c.target)
            || !(FigureCamera::MIN_DISTANCE..=FigureCamera::MAX_DISTANCE).contains(&c.distance)
            || !(FigureCamera::MIN_FOV..=FigureCamera::MAX_FOV).contains(&c.fov_deg)
            || !c.yaw.is_finite()
            || !(-FigureCamera::MAX_PITCH..=FigureCamera::MAX_PITCH).contains(&c.pitch)
        {
            return Err("invalid figure camera".into());
        }
        let l = &self.look;
        if !l.color.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)) || !(0.0..=FigureLook::MAX_OUTLINE).contains(&l.outline_width) {
            return Err("invalid figure look".into());
        }
        if !self.placement.m.iter().all(|v| v.is_finite() && v.abs() <= 1e9) || self.placement.determinant().abs() < 1e-12 {
            return Err("invalid figure placement".into());
        }
        Ok(())
    }
}

/// Prism's default figure: a standing person about 170 cm tall facing +Z (its left on +X), with
/// CLIP STUDIO's joint names (so poses map onto it) and Prism's own proportions. Every rotation is
/// the identity; the offsets point each bone where it hangs.
pub fn standing_figure() -> Figure {
    use crate::figure_standing::STANDING;
    // Parents come before their children in the table, so building it backwards finds every
    // joint's children already built.
    let mut built: Vec<Option<Joint>> = STANDING.iter().map(|_| None).collect();
    let mut tops = Vec::new();
    for i in (0..STANDING.len()).rev() {
        let Some((name, parent, offset)) = STANDING.get(i).copied() else { continue };
        let mut children: Vec<Joint> =
            STANDING.iter().enumerate().filter(|(_, row)| row.1 == i + 1).filter_map(|(k, _)| built.get_mut(k).and_then(Option::take)).collect();
        children.shrink_to_fit();
        let joint = Joint { name: name.into(), rotation: [1.0, 0.0, 0.0, 0.0], offset, children };
        if parent == 0 {
            tops.push(joint);
        } else if let Some(slot) = built.get_mut(i) {
            *slot = Some(joint);
        }
    }
    tops.reverse();
    let root = Joint { name: "root_group_".into(), rotation: [1.0, 0.0, 0.0, 0.0], offset: [0.0; 3], children: tops };
    Figure { name: "Figure".into(), source: None, root, model: None, pins: Vec::new(), shape: BodyShape::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standing_figure_is_valid_and_named_like_clip_studio() {
        let f = standing_figure();
        f.validate().unwrap();
        for name in ["hips_bb_", "head_bb_", "lefthand_bb_", "righthandindex3_bb_", "leftfoot_bb_", "righttoebase_end_bb_"] {
            assert!(f.root.find(name).is_some(), "{name}");
        }
        assert_eq!(f.root.walk().len(), 67, "as many joints as a CLIP STUDIO figure");
        assert_eq!(
            f.root.path_to("leftforearm_bb_").unwrap(),
            ["root_group_", "hips_bb_", "spine_bb_", "spine1_bb_", "spine2_bb_", "leftshoulder_bb_", "leftarm_bb_", "leftforearm_bb_"]
        );
        assert!(f.root.path_to("tail_bb_").is_none());
    }

    #[test]
    fn hostile_scenes_fail_validation() {
        let ok = FigureScene { figures: vec![standing_figure()], ..Default::default() };
        ok.validate().unwrap();
        let mut bad = ok.clone();
        bad.figures[0].root.offset[0] = f64::NAN;
        assert!(bad.validate().is_err());
        let mut bad = ok.clone();
        bad.figures[0].root.rotation = [0.0; 4];
        assert!(bad.validate().is_err());
        let mut bad = ok.clone();
        bad.camera.distance = 0.0;
        assert!(bad.validate().is_err());
        let mut bad = ok.clone();
        bad.placement = Affine { m: [0.0; 6] };
        assert!(bad.validate().is_err());
        let mut bad = ok.clone();
        bad.figures = vec![standing_figure(); MAX_FIGURES + 1];
        assert!(bad.validate().is_err());
        // Deep nesting is refused, and walking it stays bounded.
        let mut deep = Joint::default();
        for _ in 0..(MAX_DEPTH + 5) {
            deep = Joint { children: vec![deep], ..Default::default() };
        }
        assert!(Figure { root: deep.clone(), ..Default::default() }.validate().is_err());
        assert!(deep.walk().len() <= MAX_DEPTH + 1);
        assert_eq!(normalize_quat([0.0; 4]), [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(normalize_quat([2.0, 0.0, 0.0, 0.0]), [1.0, 0.0, 0.0, 0.0]);
    }
}
