//! The guide lines a drawing mannequin carries on its surface: an orange line down the middle of
//! the body, of each leg, and from the neck over each shoulder along the outside of the arm, and grey lines that cut the body
//! into sections (rings around the trunk and the limbs, two lines up the trunk).
//!
//! The lines are not geometry or a texture. Every vertex of the built-in body carries a few
//! numbers measured on the rest pose ([`FIELDS`] of them: where it is across the body, how far
//! up, how much it belongs to an arm or a leg). The renderer interpolates them over each
//! triangle like texture coordinates, and [`Guide::ink`] says from them whether a point lies on a
//! line. The lines therefore bend with the skin and stay sharp at any zoom.
use super::math::{V3, dot, normalize_or, sub};
use super::skeleton::pose;
use prism_doc::figure::{Figure, Joint};

/// Numbers per vertex.
pub const FIELDS: usize = 8;
const ACROSS: usize = 0; // x: 0 on the body's middle
const UP: usize = 1; // height; on an arm, the height its points would have if it hung straight down
const LEG: usize = 2; // 0..1: how much of the vertex follows a leg
const ARM: usize = 3; // 0..1: an arm (hand included)
const ARM_FRONT: usize = 4; // on an arm: 0 along its outside and inside, positive in front
const HAND: usize = 5; // 0..1: a hand or a finger
const LIMB_LINE: usize = 6; // 0 on the line down each leg, continued up the trunk
const ARM_OUT: usize = 7; // on an arm: positive on its outer half

/// Half the width of a line and the soft edge beyond it, centimetres on the body.
const HALF_WIDTH: f64 = 0.16;
const SOFT: f64 = 0.14;
/// The colours of the centre lines and of the section lines (the latter darkens the body).
const CENTRE: [f32; 3] = [0.93, 0.46, 0.14];
const SECTION_DARKEN: f32 = 0.5;
/// How far in front of the arm's line the shoulder line lies (centimetres), so it shows from the
/// front, and the length of arm over which it comes back to the arm's line.
const SHOULDER_FORWARD: f64 = 3.0;
const SHOULDER_EASE: f64 = 12.0;

/// Section rings around the trunk, the head and the legs, as shares of the body's height.
const BODY_RINGS: [f64; 9] = [0.936, 0.715, 0.655, 0.595, 0.505, 0.425, 0.256, 0.171, 0.062];

/// The guide lines of a model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Guide {
    /// Per vertex of the model.
    pub fields: Vec<[f32; FIELDS]>,
    /// Heights of the rings around the trunk, the head and the legs.
    pub body_rings: Vec<f64>,
    /// Heights (in the arm's own measure, see `UP`) of the rings around each arm.
    pub arm_rings: Vec<f64>,
    /// The trunk's two section lines run between these heights (crotch to the base of the neck).
    pub trunk: [f64; 2],
    /// The orange line over each shoulder, from the neck to the arm, lies between these heights.
    pub shoulder: [f64; 2],
    /// The height of the shoulder joints: below it the shoulder line eases back onto the arm's line.
    pub arm_top: f64,
}

fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How much of a point `d` centimetres from a line's middle the line covers (0..1).
fn line(d: f64) -> f64 {
    1.0 - smoothstep(HALF_WIDTH, HALF_WIDTH + SOFT, d.abs())
}

impl Guide {
    /// The guide lines of a body bound to `joints` (names of `rest`'s joints), from its rest
    /// positions. `None` when the skeleton lacks the arm or leg joints the lines follow.
    pub fn of_body(positions: &[V3], influences: &[[(u16, f32); 4]], joints: &[String], rest: &Joint) -> Option<Guide> {
        let posed = pose(&Figure { root: rest.clone(), ..Default::default() });
        let at = |name: &str| posed.iter().find(|p| p.name == name).map(|p| p.pos);
        let (shoulder, wrist, elbow) = (at("leftarm_bb_")?, at("lefthand_bb_")?, at("leftforearm_bb_")?);
        let (hip, knee, ankle) = (at("leftupleg_bb_")?, at("leftleg_bb_")?, at("leftfoot_bb_")?);
        let neck = at("neck_bb_")?;
        let height = positions.iter().map(|p| p[1]).fold(0.0, f64::max);
        if !(height > 1.0 && height.is_finite()) {
            return None;
        }
        let along = normalize_or(sub(wrist, shoulder), [0.0, -1.0, 0.0]);
        let outward = [-along[1], along[0], 0.0];
        // What each joint is to the lines: a leg, an arm, a hand.
        let kinds: Vec<(bool, bool, bool)> = joints
            .iter()
            .map(|n| {
                let leg = n.contains("leg_bb_") || n.contains("foot") || n.contains("toebase");
                let hand = n.contains("hand");
                (leg, hand || n.contains("arm_bb_"), hand)
            })
            .collect();
        // The line down a leg: through the hip, the knee and the ankle; straight up above the hip.
        let leg_x = |y: f64| -> f64 {
            let between = |a: V3, b: V3| if (a[1] - b[1]).abs() < 1e-6 { a[0] } else { a[0] + (b[0] - a[0]) * ((y - a[1]) / (b[1] - a[1])).clamp(0.0, 1.0) };
            if y >= hip[1] {
                hip[0]
            } else if y >= knee[1] {
                between(hip, knee)
            } else {
                between(knee, ankle)
            }
        };
        let mut lowest_trunk = f64::INFINITY;
        let fields = positions
            .iter()
            .zip(influences)
            .map(|(p, inf)| {
                let (mut leg, mut arm, mut hand) = (0.0f64, 0.0f64, 0.0f64);
                for (j, w) in inf {
                    if let Some((l, a, h)) = kinds.get(usize::from(*j)) {
                        let w = f64::from(*w);
                        leg += if *l { w } else { 0.0 };
                        arm += if *a { w } else { 0.0 };
                        hand += if *h { w } else { 0.0 };
                    }
                }
                // The right side mirrors the left.
                let m = [p[0].abs(), p[1], p[2]];
                let from = sub(m, shoulder);
                let t = dot(from, along);
                let up = arm * (shoulder[1] - t) + (1.0 - arm) * p[1];
                if leg < 0.25 && arm < 0.25 && p[0].abs() < 0.5 {
                    lowest_trunk = lowest_trunk.min(p[1]);
                }
                [p[0], up, leg, arm, p[2] - shoulder[2], hand, m[0] - leg_x(p[1]), dot(from, outward)].map(|v| v as f32)
            })
            .collect();
        let upper = dot(sub(elbow, shoulder), along);
        let reach = dot(sub(wrist, shoulder), along);
        let arm_rings = [upper * 0.5, upper, upper + (reach - upper) * 0.5, reach - 0.6].iter().map(|t| shoulder[1] - t).collect();
        let crotch = if lowest_trunk.is_finite() { lowest_trunk } else { hip[1] - 8.0 };
        Some(Guide { fields, body_rings: BODY_RINGS.iter().map(|h| h * height).collect(), arm_rings, trunk: [crotch, neck[1]], shoulder: [shoulder[1] - 3.0, neck[1] + 6.0], arm_top: shoulder[1] })
    }

    /// The lines at a surface point with the interpolated numbers `f`: how much the centre
    /// (orange) and the section (grey) lines cover it, 0..1 each.
    pub fn ink(&self, f: &[f64; FIELDS]) -> (f64, f64) {
        let (on_arm, on_leg, on_hand) = (f[ARM] >= 0.5, f[LEG] >= 0.5, f[HAND] >= 0.5);
        let rings = |levels: &[f64]| levels.iter().map(|l| line(f[UP] - l)).fold(0.0, f64::max);
        if on_arm {
            if on_hand {
                return (0.0, 0.0);
            }
            let forward = SHOULDER_FORWARD * smoothstep(self.arm_top - SHOULDER_EASE, self.arm_top, f[UP]);
            let centre = if f[ARM_OUT] > 0.0 { line(f[ARM_FRONT] - forward) } else { 0.0 };
            return (centre, rings(&self.arm_rings));
        }
        if on_leg {
            return (line(f[LIMB_LINE]), rings(&self.body_rings));
        }
        let trunk = if f[UP] > self.trunk[0] && f[UP] < self.trunk[1] { line(f[LIMB_LINE]) } else { 0.0 };
        // Over the shoulder: where the plane through the arm's line cuts the top of the trunk.
        let over = if f[UP] > self.shoulder[0] && f[UP] < self.shoulder[1] { line(f[ARM_FRONT] - SHOULDER_FORWARD) } else { 0.0 };
        (line(f[ACROSS]).max(over), rings(&self.body_rings).max(trunk))
    }

    /// `rgb` (the lit body colour) with the lines at `f` drawn over it; `shade` is the light there.
    pub fn draw(&self, rgb: [f32; 3], shade: f32, f: &[f64; FIELDS]) -> [f32; 3] {
        let (centre, section) = self.ink(f);
        let mut out = rgb;
        let section = section as f32;
        let centre = centre as f32;
        // The orange stays readable in the shade.
        let lit = 0.55 + 0.45 * shade;
        for k in 0..3 {
            if let (Some(o), Some(c)) = (out.get_mut(k), CENTRE.get(k)) {
                *o *= 1.0 - section * (1.0 - SECTION_DARKEN);
                *o += (c * lit - *o) * centre;
            }
        }
        out
    }
}

#[cfg(test)]
#[path = "guide_tests.rs"]
mod tests;
