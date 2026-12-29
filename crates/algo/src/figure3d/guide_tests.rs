use super::*;
use crate::figure3d::body::builtin;

fn fields(across: f64, up: f64, leg: f64, arm: f64) -> [f64; FIELDS] {
    let mut f = [0.0; FIELDS];
    f[ACROSS] = across;
    f[UP] = up;
    f[LEG] = leg;
    f[ARM] = arm;
    f[LIMB_LINE] = 50.0;
    f[ARM_FRONT] = 50.0;
    f
}

#[test]
fn the_builtin_body_carries_guide_lines() {
    let body = builtin().unwrap();
    let g = body.guide.as_ref().expect("the body has guide lines");
    assert_eq!(g.fields.len(), body.positions.len());
    assert!(g.fields.iter().flatten().all(|v| v.is_finite()));
    assert_eq!(g.body_rings.len(), BODY_RINGS.len());
    assert!(g.trunk[0] > 60.0 && g.trunk[0] < g.trunk[1], "{:?}", g.trunk);
    // The arm's rings lie between the shoulder and the wrist, top down.
    assert!(g.arm_rings.windows(2).all(|w| w[0] > w[1]), "{:?}", g.arm_rings);
}

#[test]
fn lines_lie_on_the_middle_and_on_the_rings_only() {
    let g = Guide { fields: Vec::new(), body_rings: vec![100.0], arm_rings: vec![120.0], trunk: [80.0, 140.0], shoulder: [138.0, 146.0], arm_top: 140.0 };
    // The middle of the trunk, away from a ring: the centre line, no section line.
    assert_eq!(g.ink(&fields(0.0, 110.0, 0.0, 0.0)), (1.0, 0.0));
    // Beside the middle: nothing; on the ring: the section line.
    assert_eq!(g.ink(&fields(3.0, 110.0, 0.0, 0.0)), (0.0, 0.0));
    assert_eq!(g.ink(&fields(3.0, 100.0, 0.0, 0.0)), (0.0, 1.0));
    // An arm has its own rings, not the trunk's.
    assert_eq!(g.ink(&fields(3.0, 100.0, 0.0, 1.0)).1, 0.0);
    assert_eq!(g.ink(&fields(3.0, 120.0, 0.0, 1.0)).1, 1.0);
    // A hand has no lines.
    let mut hand = fields(0.0, 120.0, 0.0, 1.0);
    hand[HAND] = 1.0;
    assert_eq!(g.ink(&hand), (0.0, 0.0));
    // Numbers that are not numbers draw nothing rather than panic.
    let (c, s) = g.ink(&[f64::NAN; FIELDS]);
    assert!(c == 0.0 || c.is_nan() || c <= 1.0);
    assert!(s.is_nan() || (0.0..=1.0).contains(&s));
}

#[test]
fn drawing_the_lines_changes_only_points_on_them() {
    let g = Guide { fields: Vec::new(), body_rings: vec![100.0], arm_rings: Vec::new(), trunk: [80.0, 140.0], shoulder: [138.0, 146.0], arm_top: 140.0 };
    let grey = [0.6f32; 3];
    assert_eq!(g.draw(grey, 1.0, &fields(3.0, 110.0, 0.0, 0.0)), grey);
    let on_ring = g.draw(grey, 1.0, &fields(3.0, 100.0, 0.0, 0.0));
    assert!(on_ring[0] < grey[0] && on_ring[0] == on_ring[2]);
    let on_centre = g.draw(grey, 1.0, &fields(0.0, 110.0, 0.0, 0.0));
    assert!(on_centre[0] > on_centre[2] + 0.3, "orange: {on_centre:?}");
}

#[test]
fn an_orange_line_runs_over_the_shoulder() {
    let g = Guide { fields: Vec::new(), body_rings: Vec::new(), arm_rings: Vec::new(), trunk: [80.0, 140.0], shoulder: [138.0, 146.0], arm_top: 140.0 };
    // On the trunk the line lies in front of the arm's line.
    let mut top = fields(12.0, 142.0, 0.0, 0.0);
    top[ARM_FRONT] = 0.0;
    assert_eq!(g.ink(&top).0, 0.0);
    top[ARM_FRONT] = SHOULDER_FORWARD;
    assert_eq!(g.ink(&top).0, 1.0);
    // Down the arm it eases back onto the arm's own line.
    let mut arm = fields(20.0, 140.0 - SHOULDER_EASE, 0.0, 1.0);
    arm[ARM_OUT] = 1.0;
    arm[ARM_FRONT] = 0.0;
    assert_eq!(g.ink(&arm).0, 1.0);
    arm[UP] = 140.0;
    assert_eq!(g.ink(&arm).0, 0.0);
    arm[ARM_FRONT] = SHOULDER_FORWARD;
    assert_eq!(g.ink(&arm).0, 1.0);
    // The same plane lower on the trunk (the flank) carries no line.
    let mut flank = fields(12.0, 120.0, 0.0, 0.0);
    flank[ARM_FRONT] = SHOULDER_FORWARD;
    assert_eq!(g.ink(&flank).0, 0.0);
    let body = builtin().unwrap();
    let s = body.guide.as_ref().unwrap().shoulder;
    assert!(s[0] < s[1] && s[0] > 100.0, "{s:?}");
}
