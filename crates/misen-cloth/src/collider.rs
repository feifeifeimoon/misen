//! Lightweight analytic capsule + floor + stage-box collision representation
//! derived directly from `EvaluatedActor.joint_pos`.

use glam::Vec3;
use misen_core::StageBoxSpec;
use misen_rig::{Bone, EvaluatedActor};

use crate::energy::ContactPlane;

#[derive(Debug, Clone, Copy)]
pub struct CapsuleCollider {
    pub a: Vec3,
    pub b: Vec3,
    pub prev_a: Vec3,
    pub prev_b: Vec3,
    pub radius: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct BoxObstacle {
    pub center: Vec3,
    pub half: Vec3,
    pub cos_yaw: f32,
    pub sin_yaw: f32,
}

impl BoxObstacle {
    pub fn from_spec(spec: &StageBoxSpec) -> Self {
        let yaw = spec.yaw_deg.to_radians();
        Self {
            center: spec.at + Vec3::new(0.0, spec.size.y * 0.5, 0.0),
            half: spec.size * 0.5,
            cos_yaw: yaw.cos(),
            sin_yaw: yaw.sin(),
        }
    }
}

/// Build an anatomical set of smooth capsules covering torso, head, arms, and legs
/// for a single actor, using previous & current `EvaluatedActor` joint positions for friction displacement.
pub fn build_actor_capsules(
    cur: &EvaluatedActor,
    prev: &EvaluatedActor,
    out: &mut Vec<CapsuleCollider>,
) {
    let s = (cur.height / 1.75).clamp(0.65, 1.5);
    let jc = &cur.joint_pos;
    let jp = &prev.joint_pos;

    let mut push = |b0: Bone, b1: Bone, r: f32| {
        let a = jc[b0 as usize];
        let b = jc[b1 as usize];
        let pa = jp[b0 as usize];
        let pb = jp[b1 as usize];
        if a.length_squared() + b.length_squared() > 1e-6 {
            out.push(CapsuleCollider {
                a,
                b,
                prev_a: pa,
                prev_b: pb,
                radius: r * s,
            });
        }
    };

    // Torso (slightly generous radii so cloth glides cleanly outside mesh)
    push(Bone::Pelvis, Bone::Spine, 0.145);
    push(Bone::Spine, Bone::Chest, 0.155);
    push(Bone::Chest, Bone::Neck, 0.125);

    // Shoulders & arms
    push(Bone::LShoulder, Bone::LUpperArm, 0.072);
    push(Bone::LUpperArm, Bone::LForearm, 0.062);
    push(Bone::LForearm, Bone::LHand, 0.052);

    push(Bone::RShoulder, Bone::RUpperArm, 0.072);
    push(Bone::RUpperArm, Bone::RForearm, 0.062);
    push(Bone::RForearm, Bone::RHand, 0.052);

    // Legs (crucial for cloak hem & skirt collisions)
    push(Bone::Pelvis, Bone::LThigh, 0.105);
    push(Bone::LThigh, Bone::LShin, 0.095);
    push(Bone::LShin, Bone::LFoot, 0.072);

    push(Bone::Pelvis, Bone::RThigh, 0.105);
    push(Bone::RThigh, Bone::RShin, 0.095);
    push(Bone::RShin, Bone::RFoot, 0.072);

    // Head sphere/capsule
    let head_c = jc[Bone::Head as usize];
    let head_p = jp[Bone::Head as usize];
    out.push(CapsuleCollider {
        a: head_c + Vec3::new(0.0, 0.02 * s, 0.0),
        b: head_c + Vec3::new(0.0, 0.12 * s, 0.0),
        prev_a: head_p + Vec3::new(0.0, 0.02 * s, 0.0),
        prev_b: head_p + Vec3::new(0.0, 0.12 * s, 0.0),
        radius: 0.115 * s,
    });
}

#[inline]
fn closest_point_on_segment(p: Vec3, a: Vec3, b: Vec3) -> (Vec3, f32) {
    let ab = b - a;
    let len_sq = ab.length_squared();
    if len_sq < 1e-10 {
        return (a, 0.0);
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    (a + ab * t, t)
}

#[inline]
fn query_box_sdf(p: Vec3, b: &BoxObstacle) -> (f32, Vec3, Vec3) {
    let d = p - b.center;
    // Rotate into box local space (-yaw)
    let lx = d.x * b.cos_yaw - d.z * b.sin_yaw;
    let lz = d.x * b.sin_yaw + d.z * b.cos_yaw;
    let local = Vec3::new(lx, d.y, lz);

    let clamped = local.clamp(-b.half, b.half);
    let diff = local - clamped;
    let dist_sq = diff.length_squared();
    let (signed_dist, local_n, local_pt) = if dist_sq > 1e-10 {
        let dist = dist_sq.sqrt();
        (dist, diff / dist, clamped)
    } else {
        // Inside box: push to nearest face
        let px = b.half.x - local.x.abs();
        let py = b.half.y - local.y.abs();
        let pz = b.half.z - local.z.abs();
        if px <= py && px <= pz {
            let sx = if local.x >= 0.0 { 1.0 } else { -1.0 };
            (
                -px,
                Vec3::new(sx, 0.0, 0.0),
                Vec3::new(sx * b.half.x, local.y, local.z),
            )
        } else if py <= pz {
            let sy = if local.y >= 0.0 { 1.0 } else { -1.0 };
            (
                -py,
                Vec3::new(0.0, sy, 0.0),
                Vec3::new(local.x, sy * b.half.y, local.z),
            )
        } else {
            let sz = if local.z >= 0.0 { 1.0 } else { -1.0 };
            (
                -pz,
                Vec3::new(0.0, 0.0, sz),
                Vec3::new(local.x, local.y, sz * b.half.z),
            )
        }
    };

    // Rotate normal & point back to world (+yaw)
    let wn = Vec3::new(
        local_n.x * b.cos_yaw + local_n.z * b.sin_yaw,
        local_n.y,
        -local_n.x * b.sin_yaw + local_n.z * b.cos_yaw,
    );
    let wp = b.center
        + Vec3::new(
            local_pt.x * b.cos_yaw + local_pt.z * b.sin_yaw,
            local_pt.y,
            -local_pt.x * b.sin_yaw + local_pt.z * b.cos_yaw,
        );
    (signed_dist, wp, wn)
}

/// Query closest active contact plane for every cloth vertex (for NeDO contact & friction gradient).
pub fn query_contacts(
    positions: &[Vec3],
    pinned: &[bool],
    capsules: &[CapsuleCollider],
    boxes: &[BoxObstacle],
    query_margin: f32,
    floor_y: f32,
    out_contacts: &mut [ContactPlane],
) {
    for (i, &p) in positions.iter().enumerate() {
        if pinned[i] {
            out_contacts[i] = ContactPlane::default();
            continue;
        }
        let mut best_gap = query_margin;
        let mut best = ContactPlane::default();

        // 1. Floor plane y = floor_y
        let floor_gap = p.y - floor_y;
        if floor_gap < best_gap {
            best_gap = floor_gap;
            best = ContactPlane {
                active: true,
                point: Vec3::new(p.x, floor_y, p.z),
                displacement: Vec3::ZERO,
                normal: Vec3::Y,
            };
        }

        // 2. Body capsules
        for cap in capsules {
            let (axis_pt, t) = closest_point_on_segment(p, cap.a, cap.b);
            let diff = p - axis_pt;
            let dist = diff.length();
            let gap = dist - cap.radius;
            if gap < best_gap {
                best_gap = gap;
                let normal = if dist > 1e-6 {
                    diff / dist
                } else {
                    Vec3::new(0.0, 0.0, -1.0)
                };
                let prev_axis_pt = cap.prev_a + (cap.prev_b - cap.prev_a) * t;
                best = ContactPlane {
                    active: true,
                    point: axis_pt + normal * cap.radius,
                    displacement: axis_pt - prev_axis_pt,
                    normal,
                };
            }
        }

        // 3. Static stage boxes
        for bx in boxes {
            let (gap, pt, n) = query_box_sdf(p, bx);
            if gap < best_gap {
                best_gap = gap;
                best = ContactPlane {
                    active: true,
                    point: pt,
                    displacement: Vec3::ZERO,
                    normal: n,
                };
            }
        }

        out_contacts[i] = best;
    }
}

/// Interleaved penetration projection (lightweight analog of NeDO's DAT truncation)
/// ensuring strict penetration-free cloth against body capsules, floor, and stage boxes.
pub fn project_penetrations(
    positions: &mut [Vec3],
    pinned: &[bool],
    capsules: &[CapsuleCollider],
    boxes: &[BoxObstacle],
    floor_y: f32,
    margin: f32,
) {
    for (i, p) in positions.iter_mut().enumerate() {
        if pinned[i] {
            continue;
        }
        // Floor clamp
        let min_y = floor_y + margin;
        if p.y < min_y {
            p.y = min_y;
        }
        // Body capsule projection (2 passes handle crotch / underarm crease cleanly)
        for _ in 0..2 {
            for cap in capsules {
                let (axis_pt, _) = closest_point_on_segment(*p, cap.a, cap.b);
                let diff = *p - axis_pt;
                let dist = diff.length();
                let min_r = cap.radius + margin;
                if dist < min_r {
                    let n = if dist > 1e-6 {
                        diff / dist
                    } else {
                        Vec3::new(0.0, 0.0, -1.0)
                    };
                    *p = axis_pt + n * min_r;
                }
            }
            for bx in boxes {
                let (gap, pt, n) = query_box_sdf(*p, bx);
                if gap < margin {
                    *p = pt + n * margin;
                }
            }
        }
    }
}
