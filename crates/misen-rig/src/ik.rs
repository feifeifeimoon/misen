use glam::{Quat, Vec3};

/// Analytic 2-bone IK solver (e.g. upper arm -> forearm -> hand reaching a spear shaft grip).
/// Returns `(upper_world_rot_delta, lower_world_rot_delta)` as world-space delta quaternions,
/// or directly computes the solved elbow & wrist world positions `(elbow, hand)`.
pub fn solve_two_bone_positions(
    root: Vec3,
    mid: Vec3,
    end: Vec3,
    target: Vec3,
    pole_hint: Vec3,
) -> (Vec3, Vec3) {
    let l1 = (mid - root).length().max(1e-4);
    let l2 = (end - mid).length().max(1e-4);

    let to_target = target - root;
    let raw_dist = to_target.length();
    let max_reach = (l1 + l2) * 0.999;
    let min_reach = (l1 - l2).abs().max(0.02);
    let dist = raw_dist.clamp(min_reach, max_reach);

    let dir = if raw_dist > 1e-5 {
        to_target / raw_dist
    } else {
        Vec3::NEG_Y
    };

    // Law of cosines for angle at root between `dir` and upper bone
    let cos_angle = ((l1 * l1 + dist * dist - l2 * l2) / (2.0 * l1 * dist)).clamp(-1.0, 1.0);
    let sin_angle = (1.0 - cos_angle * cos_angle).max(0.0).sqrt();

    // Bend plane defined by pole_hint orthogonalized against dir
    let mut bend = pole_hint - root;
    bend -= dir * bend.dot(dir);
    let bend_dir = if bend.length_squared() > 1e-6 {
        bend.normalize()
    } else {
        let alt = if dir.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
        dir.cross(alt).normalize()
    };

    let new_mid = root + dir * (l1 * cos_angle) + bend_dir * (l1 * sin_angle);
    let new_end = root + dir * dist;
    (new_mid, new_end)
}

/// Compute rotation quaternion aligning `from_dir` to `to_dir`.
pub fn rotation_between(from_dir: Vec3, to_dir: Vec3) -> Quat {
    let a = from_dir.normalize_or_zero();
    let b = to_dir.normalize_or_zero();
    if a.length_squared() < 1e-6 || b.length_squared() < 1e-6 {
        return Quat::IDENTITY;
    }
    Quat::from_rotation_arc(a, b)
}
