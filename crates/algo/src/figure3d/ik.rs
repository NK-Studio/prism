//! Posing: turning a joint, and two-bone inverse kinematics (upper arm + forearm, thigh + shin).
use super::math::{Q, V3, add, between, cross, dot, len, normalize_or, qconj, qmul, qnorm, rotate, scale, sub};
use super::skeleton::{Posed, find, parent_rotation, pose};
use prism_doc::figure::Figure;

/// Turn joint `name` by the world-space rotation `q` (about its own position), so it and every
/// joint below it move.
pub fn rotate_joint(figure: &mut Figure, name: &str, q: Q) -> Result<(), String> {
    let posed = pose(figure);
    let p = parent_rotation(&posed, name).ok_or_else(|| format!("the figure has no joint {name:?}"))?;
    let j = figure.root.find_mut(name).ok_or_else(|| format!("the figure has no joint {name:?}"))?;
    // World W = P·L; turned W' = q·W, so L' = P⁻¹·q·P·L.
    j.rotation = qnorm(qmul(qmul(qmul(qconj(p), q), p), qnorm(j.rotation)));
    Ok(())
}

fn parent_of<'a>(posed: &'a [Posed], j: &Posed) -> Option<&'a Posed> {
    j.parent.and_then(|p| posed.get(p))
}

/// A limb whose middle joint is nearer its straight line than this share of the upper bone counts
/// as straight.
const STRAIGHT: f64 = 0.2;

/// Move the end joint `end` (a hand, a foot) towards the world point `target` by turning its
/// grandparent (upper arm, thigh) and parent (forearm, shin), keeping the side the chain bends
/// to. Out-of-reach targets stretch the chain straight towards them.
pub fn reach(figure: &mut Figure, end: &str, target: V3) -> Result<(), String> {
    if !target.iter().all(|v| v.is_finite()) {
        return Err("invalid reach target".into());
    }
    let posed = pose(figure);
    let c = find(&posed, end).ok_or_else(|| format!("the figure has no joint {end:?}"))?;
    let b = parent_of(&posed, c).ok_or("the joint has no parent to bend")?;
    let a = parent_of(&posed, b).ok_or("the joint's parent has no parent to bend")?;
    let (pa, pb, pc) = (a.pos, b.pos, c.pos);
    let (l1, l2) = (len(sub(pb, pa)), len(sub(pc, pb)));
    if l1 < 1e-9 || l2 < 1e-9 {
        return Err("the limb has no length to bend".into());
    }
    let to = sub(target, pa);
    let dir = normalize_or(to, normalize_or(sub(pc, pa), [0.0, -1.0, 0.0]));
    let d = len(to).clamp((l1 - l2).abs() + 1e-6, l1 + l2 - 1e-6);
    // Bend towards where the middle joint already is. A limb that is (nearly) straight has no
    // side yet: it bends the way the body does, a knee forwards and an elbow backwards.
    let ab = sub(pb, pa);
    let mut perp = sub(ab, scale(dir, dot(ab, dir)));
    let fade = 1.0 - len(perp) / (STRAIGHT * l1);
    if fade > 0.0 {
        let body = parent_of(&posed, a).map_or([1.0, 0.0, 0.0, 0.0], |j| j.rot);
        let front = rotate(body, [0.0, 0.0, if lower(end).contains("foot") { 1.0 } else { -1.0 }]);
        let pole = sub(front, scale(dir, dot(front, dir)));
        perp = add(perp, scale(pole, fade * STRAIGHT * l1));
    }
    if len(perp) < 1e-9 {
        perp = cross(normalize_or(cross(ab, sub(pc, pb)), [0.0, 0.0, 1.0]), dir);
    }
    let perp = normalize_or(perp, [0.0, 0.0, 1.0]);
    let along = (l1 * l1 - l2 * l2 + d * d) / (2.0 * d);
    let h = (l1 * l1 - along * along).max(0.0).sqrt();
    let mid = add(pa, add(scale(dir, along), scale(perp, h)));
    let end_at = add(pa, scale(dir, d));
    let (a_name, b_name) = (a.name.clone(), b.name.clone());
    rotate_joint(figure, &a_name, between(sub(pb, pa), sub(mid, pa)))?;
    let posed = pose(figure);
    let (nb, nc) = (find(&posed, &b_name).ok_or("lost the limb")?, find(&posed, end).ok_or("lost the limb")?);
    let q = between(sub(nc.pos, nb.pos), sub(end_at, nb.pos));
    rotate_joint(figure, &b_name, q)
}

/// How close (centimetres) a dragged joint must come to its target for the solver to stop.
const CLOSE: f64 = 0.05;
/// Share of the turn a joint above the limb (collar, spine) takes per pass: the body leans into
/// a far reach without folding.
const LEAN: f64 = 0.3;
/// Solver passes over the upper chain.
const PASSES: usize = 4;
/// Most joints above the limb that lean into a reach.
const MAX_LEAN: usize = 6;

fn lower(name: &str) -> String {
    name.to_ascii_lowercase()
}

fn is_hips(name: &str) -> bool {
    lower(name).starts_with("hips")
}

/// A hand or a foot: the end of a two-bone limb.
fn is_limb_end(name: &str) -> bool {
    let n = lower(name);
    (n.ends_with("hand_bb_") || n.ends_with("foot_bb_")) && !n.contains("toe")
}

fn is_hand(name: &str) -> bool {
    lower(name).ends_with("hand_bb_")
}

/// How far a joint of the trunk turns from standing straight, degrees: a spine or collar joint,
/// the neck, the head. (Prism's own skeleton stands with every joint unturned.)
fn trunk_limit(name: &str) -> Option<f64> {
    let n = lower(name);
    if n.starts_with("spine") || n.contains("shoulder") {
        Some(30.0)
    } else if n.starts_with("neck") {
        Some(35.0)
    } else if n.starts_with("head") && !n.contains("end") {
        Some(40.0)
    } else {
        None
    }
}

/// How far a joint of an arm or a leg turns from standing straight, degrees.
fn limb_limit(name: &str) -> Option<f64> {
    let n = lower(name);
    let rest = n.strip_prefix("left").or_else(|| n.strip_prefix("right"))?;
    Some(match rest {
        "arm_bb_" => 175.0,
        "forearm_bb_" => 150.0,
        "hand_bb_" => 85.0,
        "upleg_bb_" => 130.0,
        "leg_bb_" => 150.0,
        "foot_bb_" => 60.0,
        "toebase_bb_" => 50.0,
        _ => return None,
    })
}

/// How far an elbow or a knee is bent the way it does not bend (0: not at all): the forearm
/// behind the upper arm, the shin in front of the thigh. Measured in the upper bone's own frame,
/// so a turned arm keeps its elbow's side.
fn overbend(joint: &prism_doc::figure::Joint) -> f64 {
    let n = lower(&joint.name);
    let knee = n.ends_with("leg_bb_") && !n.ends_with("upleg_bb_");
    if !(knee || n.ends_with("forearm_bb_")) {
        return 0.0;
    }
    let Some(child) = joint.children.first() else { return 0.0 };
    let rest = normalize_or(child.offset, [0.0, -1.0, 0.0]);
    let forward = rotate(qnorm(joint.rotation), rest)[2] - rest[2];
    if knee { forward.max(0.0) } else { (-forward).max(0.0) }
}

fn turn_of(q: Q) -> f64 {
    2.0 * qnorm(q)[0].abs().min(1.0).acos().to_degrees()
}

/// Keep the joints of Prism's own skeleton within what a body does, after a pose step that began
/// at `before`: a joint turned past its limit stops there, and an elbow or a knee does not bend
/// backwards. A joint that was already past a limit (a pose from elsewhere) may stay or come
/// back, never go further.
pub fn keep_limits(figure: &mut Figure, before: &Figure) {
    if figure.model.is_some() {
        // A character's own skeleton: its joints' rest turns are not known here.
        return;
    }
    // A hand by itself has no elbow: its stump of forearm turns freely about the cut.
    let alone = super::hand_model::side_of(figure).is_some();
    let free = |n: &str| alone && lower(n).ends_with("forearm_bb_");
    let names: Vec<String> = figure.root.walk().into_iter().map(|(_, j)| j.name.clone()).filter(|n| !free(n)).filter(|n| trunk_limit(n).or_else(|| limb_limit(n)).is_some()).collect();
    for n in names {
        let Some(max) = trunk_limit(&n).or_else(|| limb_limit(&n)) else { continue };
        let was = before.root.find(&n).map(|j| (qnorm(j.rotation), overbend(j)));
        let Some(j) = figure.root.find_mut(&n) else { continue };
        let (now, then) = (turn_of(j.rotation), was.map_or(0.0, |(q, _)| turn_of(q)));
        if now > max && now > then + 1e-6 {
            j.rotation = partial(qnorm(j.rotation), max.max(then) / now);
        }
        let bent = overbend(j);
        if bent > 0.02 && bent > was.map_or(0.0, |(_, o)| o) + 1e-6 {
            j.rotation = was.map_or([1.0, 0.0, 0.0, 0.0], |(q, _)| q);
        }
    }
}

/// Keep the trunk joints among `names` within [`trunk_limit`], so a pull leans the body
/// instead of folding it.
fn limit_trunk(figure: &mut Figure, names: &[String]) {
    if figure.model.is_some() {
        // A character's own skeleton: its joints' rest turns are not known here.
        return;
    }
    for n in names {
        let (Some(max), Some(j)) = (trunk_limit(n), figure.root.find_mut(n)) else { continue };
        let q = qnorm(j.rotation);
        let angle = 2.0 * q[0].abs().min(1.0).acos().to_degrees();
        if angle > max {
            j.rotation = partial(q, max / angle);
        }
    }
}

/// `q` applied only `share` of the way (0: none, 1: all).
fn partial(q: Q, share: f64) -> Q {
    let q = qnorm(q);
    let q = if q[0] < 0.0 { [-q[0], -q[1], -q[2], -q[3]] } else { q };
    let half = q[0].min(1.0).acos();
    let axis = [q[1], q[2], q[3]];
    if half < 1e-9 || len(axis) < 1e-12 {
        return [1.0, 0.0, 0.0, 0.0];
    }
    super::math::axis_angle(axis, 2.0 * half * share.clamp(0.0, 1.0))
}

fn place(figure: &Figure, name: &str) -> Option<V3> {
    find(&pose(figure), name).map(|p| p.pos)
}

/// Shift joint `name` by the world vector `delta` (its offset in its parent's frame changes).
fn shift_joint(figure: &mut Figure, name: &str, delta: V3) -> Result<(), String> {
    let posed = pose(figure);
    let p = parent_rotation(&posed, name).ok_or_else(|| format!("the figure has no joint {name:?}"))?;
    // Offsets are in the body's own size (the figure's height scales them when posed).
    let height = figure.shape.clamped().height;
    let j = figure.root.find_mut(name).ok_or_else(|| format!("the figure has no joint {name:?}"))?;
    j.offset = add(j.offset, scale(rotate(qconj(p), delta), 1.0 / height));
    Ok(())
}

/// Turn the parent of `name` so `name` points at `target` from it.
fn aim(figure: &mut Figure, name: &str, target: V3, share: f64) -> Result<(), String> {
    let posed = pose(figure);
    let j = find(&posed, name).ok_or_else(|| format!("the figure has no joint {name:?}"))?;
    let Some(parent) = parent_of(&posed, j) else { return Ok(()) };
    let (from, to) = (sub(j.pos, parent.pos), sub(target, parent.pos));
    if len(from) < 1e-9 || len(to) < 1e-9 {
        return Ok(());
    }
    let parent = parent.name.clone();
    rotate_joint(figure, &parent, partial(between(from, to), share))
}

/// Put a pinned joint back at `saved` (place and facing): a hand or foot by bending its limb,
/// another joint by turning the bone that ends at it. A fixed foot stays flat on the floor as
/// the shin above it tilts.
fn hold(figure: &mut Figure, name: &str, saved: (V3, Q)) {
    let Some(now) = place(figure, name) else { return };
    if len(sub(now, saved.0)) >= 1e-4 {
        let done = if is_limb_end(name) { reach(figure, name, saved.0) } else { aim(figure, name, saved.0, 1.0) };
        // A pin that cannot be held (no bone above it) is left where the drag put it.
        let _ = done;
    }
    if is_limb_end(name) {
        let posed = pose(figure);
        if let (Some(parent), Some(j)) = (parent_rotation(&posed, name), figure.root.find_mut(name)) {
            j.rotation = qnorm(qmul(qconj(parent), saved.1));
        }
    }
}

/// Drag joint `name` towards the world point `target`, as pulling a part of a drawing figure:
/// a hand or foot bends its limb and, past its reach, the collar and spine lean after it (a
/// foot pulls the hips along); the hips carry the whole body; any other joint turns the bone
/// that ends at it. Joints in [`Figure::pins`] stay where they are: the chain above a pinned
/// joint does not move, and pinned hands and feet bend their limbs to stay put.
pub fn drag(figure: &mut Figure, name: &str, target: V3) -> Result<(), String> {
    drag_holding(figure, name, target, &[])
}

/// [`drag`], with the joints `held` kept where they are as far as their limbs reach (a hand or
/// a foot bends its limb to stay put, and lets go once the limb is straight: unlike a pinned
/// joint it does not hold the body back). CLIP STUDIO's controllers move the hips this way.
pub fn drag_holding(figure: &mut Figure, name: &str, target: V3, held: &[String]) -> Result<(), String> {
    if !target.iter().all(|v| v.is_finite()) {
        return Err("invalid drag target".into());
    }
    let before = figure.clone();
    let posed = pose(figure);
    let (index, start) = posed.iter().enumerate().find(|(_, p)| p.name == name).map(|(i, p)| (i, p.pos)).ok_or_else(|| format!("the figure has no joint {name:?}"))?;
    let pins: Vec<(String, (V3, Q))> = figure.pins.iter().filter(|p| p.as_str() != name).filter_map(|p| find(&posed, p).map(|j| (p.clone(), (j.pos, j.rot)))).collect();
    let pinned = |n: &str| pins.iter().any(|(p, _)| p == n);
    let soft: Vec<(String, (V3, Q))> =
        held.iter().filter(|h| h.as_str() != name && !pinned(h)).filter_map(|h| find(&posed, h).map(|j| (h.clone(), (j.pos, j.rot)))).collect();
    // The joints above, nearest first, without the tree's root.
    let mut above: Vec<String> = Vec::new();
    let mut at = posed.get(index).and_then(|p| p.parent);
    while let Some(i) = at {
        let Some(j) = posed.get(i) else { break };
        if j.parent.is_some() {
            above.push(j.name.clone());
        }
        at = j.parent;
        if above.len() > prism_doc::figure::MAX_DEPTH {
            break;
        }
    }
    if above.is_empty() || is_hips(name) {
        // The hips, or the joint the whole tree hangs from: the body moves.
        shift_joint(figure, name, sub(target, start))?;
        // A fixed hand or foot holds the body back once its limb is straight: the body gives
        // way by what the limb cannot cover.
        for _ in 0..PASSES {
            let mut held = true;
            for (pin, saved) in &pins {
                hold(figure, pin, *saved);
                if let Some(now) = place(figure, pin) {
                    let short = sub(saved.0, now);
                    if len(short) > 1e-3 {
                        shift_joint(figure, name, short)?;
                        held = false;
                    }
                }
            }
            if held {
                break;
            }
        }
        for (joint, saved) in &soft {
            hold(figure, joint, *saved);
        }
        return Ok(());
    }
    let limb = if is_limb_end(name) && above.len() >= 2 { 2 } else { 1 };
    let exact = |figure: &mut Figure| if limb == 2 { reach(figure, name, target) } else { aim(figure, name, target, 1.0) };
    // Above a pinned joint nothing turns; the pinned joint itself may (it stays in place).
    let fixed_at = above.iter().position(|n| pinned(n));
    let finger = !is_limb_end(name) && above.iter().any(|n| is_hand(n));
    let upper: Vec<String> = above
        .iter()
        .enumerate()
        .skip(limb)
        .take_while(|(k, n)| fixed_at.is_none_or(|f| *k <= f) && !is_hips(n) && !(finger && is_hand(n)))
        .map(|(_, n)| n.clone())
        .take(MAX_LEAN)
        .collect();
    let limb_free = fixed_at.is_none_or(|f| f + 1 >= limb);
    // Every joint a pull may turn, for the trunk's limits.
    let turned: Vec<String> = above.iter().take(limb).chain(upper.iter()).cloned().collect();
    if limb_free {
        exact(figure)?;
        limit_trunk(figure, &turned);
    }
    for _ in 0..PASSES {
        let Some(now) = place(figure, name) else { break };
        if len(sub(now, target)) < CLOSE {
            break;
        }
        for u in &upper {
            let posed = pose(figure);
            let (Some(j), Some(end)) = (find(&posed, u), find(&posed, name)) else { continue };
            let (from, to) = (sub(end.pos, j.pos), sub(target, j.pos));
            if len(from) > 1e-9 && len(to) > 1e-9 {
                rotate_joint(figure, u, partial(between(from, to), if finger { 0.6 } else { LEAN }))?;
            }
        }
        limit_trunk(figure, &turned);
        if limb_free {
            exact(figure)?;
            limit_trunk(figure, &turned);
        }
    }
    // A leg pulled past its reach takes the hips with it; so does a part of the trunk pulled
    // further than the trunk leans (the body follows, and fixed feet bend the knees).
    let hips = above.iter().find(|n| is_hips(n)).filter(|h| !pinned(h) && fixed_at.is_none());
    let carries = above.get(limb).is_some_and(|n| is_hips(n)) || (limb == 1 && trunk_limit(name).is_some() && figure.model.is_none());
    if carries && let (Some(now), Some(hips)) = (place(figure, name), hips) {
        let rest = sub(target, now);
        if len(rest) > CLOSE {
            let hips = hips.clone();
            shift_joint(figure, &hips, rest)?;
            for _ in 0..PASSES {
                let mut held = true;
                for (pin, saved) in &pins {
                    hold(figure, pin, *saved);
                    if let Some(at) = place(figure, pin) {
                        let short = sub(saved.0, at);
                        if len(short) > 1e-3 {
                            shift_joint(figure, &hips, short)?;
                            held = false;
                        }
                    }
                }
                if held {
                    break;
                }
            }
        }
    }
    keep_limits(figure, &before);
    for (pin, saved) in pins.iter().chain(&soft) {
        hold(figure, pin, *saved);
    }
    Ok(())
}

/// Pin (`Some(true)`), free (`Some(false)`) or toggle (`None`) joint `name`. Returns whether it
/// is pinned now.
pub fn set_pin(figure: &mut Figure, name: &str, on: Option<bool>) -> Result<bool, String> {
    if figure.root.find(name).is_none() {
        return Err(format!("the figure has no joint {name:?}"));
    }
    let was = figure.pins.iter().any(|p| p == name);
    let now = on.unwrap_or(!was);
    figure.pins.retain(|p| p != name);
    if now {
        figure.pins.push(name.to_string());
    }
    Ok(now)
}

/// The other side's name of a `left…` / `right…` joint.
fn other_side(name: &str) -> Option<String> {
    let n = lower(name);
    if n.starts_with("left") {
        name.get(4..).map(|rest| format!("right{rest}"))
    } else if n.starts_with("right") {
        name.get(5..).map(|rest| format!("left{rest}"))
    } else {
        None
    }
}

/// Mirror the pose left to right (the figure's own left and right), in place: every joint takes
/// the mirrored turn of its opposite, so a raised left arm becomes a raised right arm. The figure
/// stays where it stands, facing the mirrored way. A hand by itself becomes the other hand.
pub fn flip(figure: &mut Figure) {
    if let Some(other) = super::hand_model::mirrored(figure) {
        *figure = other;
        return;
    }
    fn collect(j: &prism_doc::figure::Joint, out: &mut Vec<(String, Q)>, depth: usize) {
        out.push((j.name.clone(), j.rotation));
        if depth < prism_doc::figure::MAX_DEPTH {
            for c in &j.children {
                collect(c, out, depth + 1);
            }
        }
    }
    let mut all = Vec::new();
    collect(&figure.root, &mut all, 0);
    all.truncate(prism_doc::figure::MAX_JOINTS);
    let mirrored = |q: Q| qnorm([q[0], q[1], -q[2], -q[3]]);
    for (name, _) in &all {
        let from = other_side(name).filter(|o| all.iter().any(|(n, _)| n == o)).unwrap_or_else(|| name.clone());
        let Some((_, q)) = all.iter().find(|(n, _)| *n == from) else { continue };
        if let Some(j) = figure.root.find_mut(name) {
            j.rotation = mirrored(*q);
        }
    }
    for p in &mut figure.pins {
        if let Some(o) = other_side(p) {
            *p = o;
        }
    }
}

/// Move the whole figure by the world vector `by`.
pub fn translate(figure: &mut Figure, by: V3) -> Result<(), String> {
    if !by.iter().all(|v| v.is_finite()) {
        return Err("invalid move".into());
    }
    figure.root.offset = add(figure.root.offset, by);
    Ok(())
}

/// Turn the whole figure by `q` (world) about the world point `pivot`.
pub fn turn(figure: &mut Figure, q: Q, pivot: V3) {
    figure.root.offset = add(pivot, super::math::rotate(q, sub(figure.root.offset, pivot)));
    figure.root.rotation = qnorm(qmul(q, qnorm(figure.root.rotation)));
}

/// Where a figure turns and is measured from: its hips, else its root.
pub fn centre(figure: &Figure) -> V3 {
    let posed = pose(figure);
    posed.iter().find(|p| is_hips(&p.name)).or(posed.first()).map_or([0.0; 3], |p| p.pos)
}

/// Stand the figure on the floor: its lowest joint as high above `y = 0` as the lowest joint of
/// `rest` (the same skeleton standing) is.
pub fn ground(figure: &mut Figure, rest: &Figure) {
    let lowest = |f: &Figure| pose(f).iter().map(|p| p.pos[1]).fold(f64::INFINITY, f64::min);
    let rest = Figure { shape: figure.shape, ..rest.clone() };
    let (now, want) = (lowest(figure), lowest(&rest));
    if now.is_finite() && want.is_finite() {
        figure.root.offset[1] += want - now;
    }
}

#[cfg(test)]
#[path = "ik_drag_tests.rs"]
mod drag_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::figure3d::math::axis_angle;
    use prism_doc::figure::standing_figure;

    fn at(f: &Figure, name: &str) -> V3 {
        find(&pose(f), name).unwrap().pos
    }

    #[test]
    fn turning_a_joint_moves_what_hangs_from_it() {
        let mut f = standing_figure();
        let (elbow, hand) = (at(&f, "leftforearm_bb_"), at(&f, "lefthand_bb_"));
        // Turn the forearm a quarter about the forward axis: the hand swings, the elbow stays.
        rotate_joint(&mut f, "leftforearm_bb_", axis_angle([0.0, 0.0, 1.0], std::f64::consts::FRAC_PI_2)).unwrap();
        assert!(len(sub(at(&f, "leftforearm_bb_"), elbow)) < 1e-9);
        let moved = at(&f, "lefthand_bb_");
        assert!((len(sub(moved, elbow)) - len(sub(hand, elbow))).abs() < 1e-9, "bone length kept");
        assert!(len(sub(moved, hand)) > 10.0);
        assert!(rotate_joint(&mut f, "tail_bb_", axis_angle([0.0, 1.0, 0.0], 1.0)).is_err());
    }

    #[test]
    fn reaching_moves_the_hand_to_reachable_points_and_stretches_towards_far_ones() {
        let mut f = standing_figure();
        let shoulder = at(&f, "leftarm_bb_");
        let goal = add(shoulder, [-20.0, -15.0, 25.0]);
        reach(&mut f, "lefthand_bb_", goal).unwrap();
        assert!(len(sub(at(&f, "lefthand_bb_"), goal)) < 1e-6, "reached");
        assert!(len(sub(at(&f, "leftarm_bb_"), shoulder)) < 1e-9, "the shoulder stays");
        let far = add(shoulder, [0.0, 200.0, 0.0]);
        reach(&mut f, "lefthand_bb_", far).unwrap();
        let hand = at(&f, "lefthand_bb_");
        let straight = normalize_or(sub(hand, shoulder), [0.0; 3]);
        assert!(dot(straight, [0.0, 1.0, 0.0]) > 0.999, "pointing at the far target");
        assert!(reach(&mut f, "lefthand_bb_", [f64::NAN, 0.0, 0.0]).is_err());
        assert!(reach(&mut f, "root_group_", goal).is_err());
        // Legs too.
        let knee_before = at(&f, "rightleg_bb_");
        let foot_goal = add(at(&f, "rightupleg_bb_"), [0.0, -50.0, 40.0]);
        reach(&mut f, "rightfoot_bb_", foot_goal).unwrap();
        assert!(len(sub(at(&f, "rightfoot_bb_"), foot_goal)) < 1e-6);
        assert!(len(sub(at(&f, "rightleg_bb_"), knee_before)) > 1.0);
    }
}
