//! Lightweight analytic capsule + floor + stage-box collision representation
//! derived directly from `EvaluatedActor.joint_pos`.

use glam::Vec3;
use misen_core::{PropSpec, StageBoxSpec};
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
            // `StageBoxSpec.at` is the box center (matching `push_beveled_box` in `misen-rig`).
            center: spec.at,
            half: spec.size * 0.5,
            cos_yaw: yaw.cos(),
            sin_yaw: yaw.sin(),
        }
    }

    /// Build a collision box for built-in architectural stage props (`pillar_low`, `box_crate`).
    pub fn from_prop(prop: &PropSpec) -> Option<Self> {
        let id = prop.asset.strip_prefix("builtin://").unwrap_or(&prop.asset);
        let (center_y, half) = match id {
            "pillar_low" => (0.6, Vec3::new(0.35, 0.6, 0.35)),
            "box_crate" => (0.4, Vec3::new(0.4, 0.4, 0.4)),
            _ => return None,
        };
        let yaw = prop.yaw_deg.to_radians();
        let s = prop.scale.max(0.01);
        Some(Self {
            center: prop.at + Vec3::new(0.0, center_y * s, 0.0),
            half: half * s,
            cos_yaw: yaw.cos(),
            sin_yaw: yaw.sin(),
        })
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

    let push_pts =
        |out: &mut Vec<CapsuleCollider>, a: Vec3, b: Vec3, pa: Vec3, pb: Vec3, r: f32| {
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

    let push = |out: &mut Vec<CapsuleCollider>, b0: Bone, b1: Bone, r: f32| {
        push_pts(
            out,
            jc[b0 as usize],
            jc[b1 as usize],
            jp[b0 as usize],
            jp[b1 as usize],
            r,
        );
    };

    // Center pelvis capsule on the anatomical hip midpoint (Rigify `DEF-hips` sits ~5cm behind pelvic center)
    let hip_mid_c = (jc[Bone::LThigh as usize] + jc[Bone::RThigh as usize]) * 0.5;
    let hip_mid_p = (jp[Bone::LThigh as usize] + jp[Bone::RThigh as usize]) * 0.5;
    let pelv_c = jc[Bone::Pelvis as usize] * 0.35 + hip_mid_c * 0.65;
    let pelv_p = jp[Bone::Pelvis as usize] * 0.35 + hip_mid_p * 0.65;

    // Torso (aligned to measured male/female GLB mesh cross-sections)
    push_pts(
        out,
        pelv_c,
        jc[Bone::Spine as usize],
        pelv_p,
        jp[Bone::Spine as usize],
        0.138,
    );
    push(out, Bone::Spine, Bone::Chest, 0.148);
    push(out, Bone::Chest, Bone::Neck, 0.120);

    // Shoulders, deltoid caps & arms
    push(out, Bone::LShoulder, Bone::LUpperArm, 0.072);
    push_pts(
        out,
        jc[Bone::LUpperArm as usize],
        jc[Bone::LUpperArm as usize],
        jp[Bone::LUpperArm as usize],
        jp[Bone::LUpperArm as usize],
        0.092,
    );
    push(out, Bone::LUpperArm, Bone::LForearm, 0.064);
    push(out, Bone::LForearm, Bone::LHand, 0.052);

    push(out, Bone::RShoulder, Bone::RUpperArm, 0.072);
    push_pts(
        out,
        jc[Bone::RUpperArm as usize],
        jc[Bone::RUpperArm as usize],
        jp[Bone::RUpperArm as usize],
        jp[Bone::RUpperArm as usize],
        0.092,
    );
    push(out, Bone::RUpperArm, Bone::RForearm, 0.064);
    push(out, Bone::RForearm, Bone::RHand, 0.052);

    // Legs (crucial for cloak hem & skirt collisions; knee caps prevent shin slicing)
    push_pts(
        out,
        pelv_c,
        jc[Bone::LThigh as usize],
        pelv_p,
        jp[Bone::LThigh as usize],
        0.106,
    );
    push(out, Bone::LThigh, Bone::LShin, 0.100);
    push_pts(
        out,
        jc[Bone::LShin as usize],
        jc[Bone::LShin as usize],
        jp[Bone::LShin as usize],
        jp[Bone::LShin as usize],
        0.092,
    );
    push(out, Bone::LShin, Bone::LFoot, 0.086);

    push_pts(
        out,
        pelv_c,
        jc[Bone::RThigh as usize],
        pelv_p,
        jp[Bone::RThigh as usize],
        0.106,
    );
    push(out, Bone::RThigh, Bone::RShin, 0.100);
    push_pts(
        out,
        jc[Bone::RShin as usize],
        jc[Bone::RShin as usize],
        jp[Bone::RShin as usize],
        jp[Bone::RShin as usize],
        0.092,
    );
    push(out, Bone::RShin, Bone::RFoot, 0.086);

    // Head sphere/capsule oriented along neck -> head axis
    let head_c = jc[Bone::Head as usize];
    let head_p = jp[Bone::Head as usize];
    let head_up_c = (head_c - jc[Bone::Neck as usize]).normalize_or_zero();
    let head_up_c = if head_up_c.length_squared() > 0.5 {
        head_up_c
    } else {
        Vec3::Y
    };
    let head_up_p = (head_p - jp[Bone::Neck as usize]).normalize_or_zero();
    let head_up_p = if head_up_p.length_squared() > 0.5 {
        head_up_p
    } else {
        Vec3::Y
    };
    out.push(CapsuleCollider {
        a: head_c + head_up_c * (0.02 * s),
        b: head_c + head_up_c * (0.12 * s),
        prev_a: head_p + head_up_p * (0.02 * s),
        prev_b: head_p + head_up_p * (0.12 * s),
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

/// Compute a side-coherent outward normal for a penetrating point relative to a moving capsule.
/// If the point crossed past the capsule centerline from its previous position (`prev_p` relative
/// to `cap.prev_a..cap.prev_b`), we project back to the side it came from to prevent fast limbs
/// (such as kicking shins) from slicing through and trapping cloth on the wrong side.
#[inline]
fn coherent_capsule_normal(
    prev_p: Option<Vec3>,
    cap: &CapsuleCollider,
    t: f32,
    diff: Vec3,
    dist: f32,
    min_r: f32,
) -> Vec3 {
    let cur_n = if dist > 1e-6 {
        diff / dist
    } else {
        Vec3::new(0.0, 0.0, -1.0)
    };
    if let Some(pp) = prev_p {
        let (prev_axis, _) = closest_point_on_segment(pp, cap.prev_a, cap.prev_b);
        let prev_diff = pp - prev_axis;
        if prev_diff.length_squared() > 1e-6 {
            let mut prev_n = prev_diff.normalize();
            // Keep radial push orthogonal to cylinder axis when strictly along the barrel
            if t > 0.01 && t < 0.99 {
                let axis = (cap.b - cap.a).normalize_or_zero();
                let rad = prev_n - axis * prev_n.dot(axis);
                if rad.length_squared() > 1e-4 {
                    prev_n = rad.normalize();
                }
            }
            if diff.dot(prev_n) < 0.0 || dist < min_r * 0.45 {
                return prev_n;
            }
        }
    }
    cur_n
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
    project_penetrations_swept(
        positions, None, None, pinned, capsules, boxes, floor_y, margin,
    );
}

#[derive(Default)]
pub struct ProjectionScratch {
    push_sum: Vec<Vec3>,
    push_cnt: Vec<u16>,
}

/// Swept penetration projection with previous-side capsule coherency (prevents fast limb tunneling)
/// and optional edge-midpoint anti-slicing (prevents thin shins/arms from straddling coarse edges).
#[allow(clippy::too_many_arguments)]
pub fn project_penetrations_swept(
    positions: &mut [Vec3],
    prev_positions: Option<&[Vec3]>,
    edges: Option<&[[u32; 2]]>,
    pinned: &[bool],
    capsules: &[CapsuleCollider],
    boxes: &[BoxObstacle],
    floor_y: f32,
    margin: f32,
) {
    let mut scratch = ProjectionScratch::default();
    project_penetrations_swept_with_scratch(
        positions,
        prev_positions,
        edges,
        pinned,
        capsules,
        boxes,
        floor_y,
        margin,
        &mut scratch,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn project_penetrations_swept_with_scratch(
    positions: &mut [Vec3],
    prev_positions: Option<&[Vec3]>,
    edges: Option<&[[u32; 2]]>,
    pinned: &[bool],
    capsules: &[CapsuleCollider],
    boxes: &[BoxObstacle],
    floor_y: f32,
    margin: f32,
    scratch: &mut ProjectionScratch,
) {
    let min_y = floor_y + margin;

    for (i, p) in positions.iter_mut().enumerate() {
        if pinned[i] {
            continue;
        }
        if p.y < min_y {
            p.y = min_y;
        }
        let prev_p = prev_positions.map(|pv| pv[i]);
        // Body capsule & box projection (up to 2 passes; early-exit if pass 1 is already clean)
        for pass in 0..2 {
            let mut hit = false;
            for cap in capsules {
                let (axis_pt, t) = closest_point_on_segment(*p, cap.a, cap.b);
                let diff = *p - axis_pt;
                let dist = diff.length();
                let min_r = cap.radius + margin;
                if dist < min_r {
                    let n = coherent_capsule_normal(prev_p, cap, t, diff, dist, min_r);
                    *p = axis_pt + n * min_r;
                    hit = true;
                }
            }
            for bx in boxes {
                let (gap, pt, n) = query_box_sdf(*p, bx);
                if gap < margin {
                    *p = pt + n * margin;
                    hit = true;
                }
            }
            if !hit || pass == 1 {
                break;
            }
        }
        if p.y < min_y {
            p.y = min_y;
        }
    }

    // Averaged edge-midpoint anti-slicing pass: prevents coarse cloth edges (~6cm) from straddling
    // thin limbs without over-accumulating displacements on shared vertices.
    if let Some(edge_list) = edges {
        if !capsules.is_empty() {
            let n_verts = positions.len();
            scratch.push_sum.resize(n_verts, Vec3::ZERO);
            scratch.push_sum.fill(Vec3::ZERO);
            scratch.push_cnt.resize(n_verts, 0);
            scratch.push_cnt.fill(0);
            let push_sum = &mut scratch.push_sum;
            let push_cnt = &mut scratch.push_cnt;
            let mut any_edge_hit = false;

            for &[u_idx, v_idx] in edge_list {
                let u = u_idx as usize;
                let v = v_idx as usize;
                let pin_u = pinned[u];
                let pin_v = pinned[v];
                if pin_u && pin_v {
                    continue;
                }
                let mid = (positions[u] + positions[v]) * 0.5;
                let prev_mid = prev_positions.map(|pv| (pv[u] + pv[v]) * 0.5);
                for cap in capsules {
                    let (axis_pt, t) = closest_point_on_segment(mid, cap.a, cap.b);
                    let diff = mid - axis_pt;
                    let dist_sq = diff.length_squared();
                    let min_r = cap.radius + margin * 0.65;
                    if dist_sq < min_r * min_r {
                        let dist = dist_sq.sqrt();
                        let n = coherent_capsule_normal(prev_mid, cap, t, diff, dist, min_r);
                        let delta = (axis_pt + n * min_r - mid).clamp_length_max(0.025);
                        if !pin_u {
                            push_sum[u] += delta;
                            push_cnt[u] = push_cnt[u].saturating_add(1);
                        }
                        if !pin_v {
                            push_sum[v] += delta;
                            push_cnt[v] = push_cnt[v].saturating_add(1);
                        }
                        any_edge_hit = true;
                    }
                }
            }

            if any_edge_hit {
                for i in 0..n_verts {
                    if push_cnt[i] > 0 {
                        positions[i] += push_sum[i] / push_cnt[i] as f32;
                        if positions[i].y < min_y {
                            positions[i].y = min_y;
                        }
                    }
                }
            }
        }
    }
}

/// Closest point on triangle `(a, b, c)` to query point `p` (Ericson, Real-Time Collision Detection).
#[inline]
fn closest_point_on_triangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }

    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }

    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3).max(1e-12);
        return a + ab * v;
    }

    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }

    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6).max(1e-12);
        return a + ac * w;
    }

    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6)).max(1e-12);
        return b + (c - b) * w;
    }

    let denom = 1.0 / (va + vb + vc).max(1e-12);
    let v = vb * denom;
    let w = vc * denom;
    a + ab * v + ac * w
}

struct TriCache {
    a: Vec3,
    b: Vec3,
    c: Vec3,
    n: Vec3,
    min: Vec3,
    max: Vec3,
}

fn build_tri_cache(pos: &[Vec3], faces: &[[u32; 3]], pad: f32) -> (Vec<TriCache>, Vec3, Vec3) {
    let mut g_min = Vec3::splat(f32::MAX);
    let mut g_max = Vec3::splat(f32::MIN);
    let mut out = Vec::with_capacity(faces.len());
    let pad_v = Vec3::splat(pad);
    for &[i, j, k] in faces {
        let a = pos[i as usize];
        let b = pos[j as usize];
        let c = pos[k as usize];
        let n = (b - a).cross(c - a).normalize_or_zero();
        if n.length_squared() < 0.25 {
            continue;
        }
        let min = a.min(b).min(c) - pad_v;
        let max = a.max(b).max(c) + pad_v;
        g_min = g_min.min(min);
        g_max = g_max.max(max);
        out.push(TriCache {
            a,
            b,
            c,
            n,
            min,
            max,
        });
    }
    (out, g_min, g_max)
}

/// Separate two layered garments (`inner` underneath `outer`, both with CCW outward normals)
/// via smooth, bounded, non-accumulating bidirectional vertex-triangle projection so outer
/// layers (e.g. cloak) drape cleanly outside inner layers (e.g. skirt, waist ribbon) without
/// spikes or interpenetration.
#[allow(clippy::too_many_arguments)]
pub fn separate_garment_layers(
    inner_pos: &mut [Vec3],
    inner_faces: &[[u32; 3]],
    inner_pinned: &[bool],
    outer_pos: &mut [Vec3],
    outer_faces: &[[u32; 3]],
    outer_pinned: &[bool],
    min_sep: f32,
) {
    let band = (min_sep * 2.8).max(0.036);
    let max_push = min_sep * 2.4;
    let (inner_tris, in_min, in_max) = build_tri_cache(inner_pos, inner_faces, band);
    let (outer_tris, out_min, out_max) = build_tri_cache(outer_pos, outer_faces, band);
    if inner_tris.is_empty() || outer_tris.is_empty() {
        return;
    }
    if in_max.x < out_min.x
        || in_min.x > out_max.x
        || in_max.y < out_min.y
        || in_min.y > out_max.y
        || in_max.z < out_min.z
        || in_min.z > out_max.z
    {
        return;
    }

    // Pass 1: Push each free `outer` vertex cleanly to the +normal (outside) side of `inner`
    for (idx, p) in outer_pos.iter_mut().enumerate() {
        if outer_pinned[idx] {
            continue;
        }
        if p.x < in_min.x
            || p.x > in_max.x
            || p.y < in_min.y
            || p.y > in_max.y
            || p.z < in_min.z
            || p.z > in_max.z
        {
            continue;
        }
        let mut best_dist_sq = band * band;
        let mut best_push: Option<Vec3> = None;
        for tri in &inner_tris {
            if p.x < tri.min.x
                || p.x > tri.max.x
                || p.y < tri.min.y
                || p.y > tri.max.y
                || p.z < tri.min.z
                || p.z > tri.max.z
            {
                continue;
            }
            let q = closest_point_on_triangle(*p, tri.a, tri.b, tri.c);
            let diff = *p - q;
            let d2 = diff.length_squared();
            if d2 < best_dist_sq {
                let signed = diff.dot(tri.n);
                // Only engage when laterally right above/behind the triangle (avoid edge-snagging)
                let tangent_sq = (d2 - signed * signed).max(0.0);
                if signed < min_sep && signed > -band && tangent_sq < (min_sep * 1.2).powi(2) {
                    best_dist_sq = d2;
                    let mag = (min_sep - signed).min(max_push);
                    best_push = Some(tri.n * mag);
                }
            }
        }
        if let Some(push) = best_push {
            *p += push;
        }
    }

    // Pass 2: Push each free `inner` vertex cleanly to the -normal (underneath) side of `outer`
    // (1-to-1 per vertex; never scatter-adds onto outer triangles so outer cloth stays spike-free!)
    for (idx, p) in inner_pos.iter_mut().enumerate() {
        if inner_pinned[idx] {
            continue;
        }
        if p.x < out_min.x
            || p.x > out_max.x
            || p.y < out_min.y
            || p.y > out_max.y
            || p.z < out_min.z
            || p.z > out_max.z
        {
            continue;
        }
        let mut best_dist_sq = band * band;
        let mut best_push: Option<Vec3> = None;
        for tri in &outer_tris {
            if p.x < tri.min.x
                || p.x > tri.max.x
                || p.y < tri.min.y
                || p.y > tri.max.y
                || p.z < tri.min.z
                || p.z > tri.max.z
            {
                continue;
            }
            let q = closest_point_on_triangle(*p, tri.a, tri.b, tri.c);
            let diff = *p - q;
            let d2 = diff.length_squared();
            if d2 < best_dist_sq {
                let signed = diff.dot(tri.n);
                let tangent_sq = (d2 - signed * signed).max(0.0);
                if signed > -min_sep && signed < band && tangent_sq < (min_sep * 1.2).powi(2) {
                    best_dist_sq = d2;
                    let mag = (signed + min_sep).min(max_push);
                    best_push = Some(-tri.n * mag);
                }
            }
        }
        if let Some(push) = best_push {
            *p += push;
        }
    }
}
