//! Procedural garment mesh generators (Cloak, Skirt, Ribbon) with anatomical
//! coordinate-frame pin bindings derived directly from `EvaluatedActor.joint_pos`.

use glam::Vec3;
use misen_core::{GarmentKind, GarmentSpec};
use misen_rig::{Bone, EvaluatedActor};

/// Anatomical local coordinate frame built purely from `joint_pos` so it works identically
/// for both 24-bone procedural mannequins and 53-bone native glTF rigs (`male` / `female`).
#[derive(Debug, Clone, Copy)]
pub struct BodyFrame {
    pub origin: Vec3,
    pub left: Vec3, // +X in character rest pose (towards LShoulder / LThigh)
    pub up: Vec3,   // +Y
    pub fwd: Vec3,  // +Z (character facing direction)
}

impl BodyFrame {
    pub fn transform_point(&self, local: Vec3) -> Vec3 {
        self.origin + self.left * local.x + self.up * local.y + self.fwd * local.z
    }
}

pub fn chest_frame(actor: &EvaluatedActor) -> BodyFrame {
    let jp = &actor.joint_pos;
    let l_ua = jp[Bone::LUpperArm as usize];
    let r_ua = jp[Bone::RUpperArm as usize];
    let l_sh = jp[Bone::LShoulder as usize];
    let r_sh = jp[Bone::RShoulder as usize];

    // Prefer upper-arm span (~0.35m wide, centered at shoulder line) over sternoclavicular `LShoulder/RShoulder`
    let mut left_vec = l_ua - r_ua;
    if left_vec.length_squared() < 1e-4 {
        left_vec = l_sh - r_sh;
    }
    let left = left_vec.normalize_or_zero();
    let left = if left.length_squared() > 0.5 {
        left
    } else {
        Vec3::X
    };

    let up_raw = (jp[Bone::Neck as usize] - jp[Bone::Spine as usize]).normalize_or_zero();
    let up_hint = if up_raw.length_squared() > 0.5 {
        up_raw
    } else {
        Vec3::Y
    };

    // Right-handed: left (+X) x up (+Y) = fwd (+Z)
    let mut fwd = left.cross(up_hint).normalize_or_zero();
    if fwd.length_squared() < 0.5 {
        fwd = Vec3::Z;
    }
    let up = fwd.cross(left).normalize_or_zero();
    // Anchor at the true upper-back shoulder line rather than the anterior sternoclavicular joint
    let ua_mid = (l_ua + r_ua) * 0.5;
    let origin = ua_mid * 0.55 + jp[Bone::Neck as usize] * 0.45;

    BodyFrame {
        origin,
        left,
        up,
        fwd,
    }
}

pub fn pelvis_frame(actor: &EvaluatedActor) -> BodyFrame {
    let jp = &actor.joint_pos;
    let l_th = jp[Bone::LThigh as usize];
    let r_th = jp[Bone::RThigh as usize];
    let left_raw = (l_th - r_th).normalize_or_zero();
    let left = if left_raw.length_squared() > 0.5 {
        left_raw
    } else {
        Vec3::X
    };

    // Use Pelvis -> Chest so the pelvic vertical axis stays upright instead of tilting with sacrum offset
    let up_raw = (jp[Bone::Chest as usize] - jp[Bone::Pelvis as usize]).normalize_or_zero();
    let up_hint = if up_raw.length_squared() > 0.5 {
        up_raw
    } else {
        Vec3::Y
    };

    let mut fwd = left.cross(up_hint).normalize_or_zero();
    if fwd.length_squared() < 0.5 {
        fwd = Vec3::Z;
    }
    let up = fwd.cross(left).normalize_or_zero();

    // Blend `Pelvis` (sacrum) with thigh midpoint so frame origin sits at the true center of the pelvic shell
    let hip_mid = (l_th + r_th) * 0.5;
    let origin = jp[Bone::Pelvis as usize] * 0.35 + hip_mid * 0.65;

    BodyFrame {
        origin,
        left,
        up,
        fwd,
    }
}

#[derive(Debug, Clone, Copy)]
pub enum PinFrameKind {
    Chest,
    Pelvis,
}

#[derive(Debug, Clone, Copy)]
pub struct PinBinding {
    pub vertex: usize,
    pub frame: PinFrameKind,
    pub local_offset: Vec3,
}

impl PinBinding {
    #[inline]
    pub fn eval_world_cached(&self, chest: &BodyFrame, pelvis: &BodyFrame) -> Vec3 {
        let f = match self.frame {
            PinFrameKind::Chest => chest,
            PinFrameKind::Pelvis => pelvis,
        };
        f.transform_point(self.local_offset)
    }

    pub fn eval_world(&self, actor: &EvaluatedActor) -> Vec3 {
        let f = match self.frame {
            PinFrameKind::Chest => chest_frame(actor),
            PinFrameKind::Pelvis => pelvis_frame(actor),
        };
        f.transform_point(self.local_offset)
    }
}

pub struct GeneratedGarment {
    pub rest: Vec<Vec3>,
    pub faces: Vec<[u32; 3]>,
    pub pinned: Vec<bool>,
    pub bindings: Vec<PinBinding>,
}

/// Generate a procedural garment mesh positioned cleanly on `init_actor`.
pub fn generate_garment(spec: &GarmentSpec, init_actor: &EvaluatedActor) -> GeneratedGarment {
    let scale = (init_actor.height / 1.75).clamp(0.65, 1.5);
    match spec.kind {
        GarmentKind::Cloak => build_cloak(init_actor, scale, spec.length.clamp(0.5, 1.5)),
        GarmentKind::Skirt => build_skirt(init_actor, scale, spec.length.clamp(0.4, 1.4)),
        GarmentKind::Ribbon => build_ribbon(init_actor, scale, spec.length.clamp(0.5, 1.6)),
    }
}

/// Heroic martial-arts / fantasy cloak anchored cleanly across the back of the shoulders & collar.
fn build_cloak(actor: &EvaluatedActor, s: f32, len_scale: f32) -> GeneratedGarment {
    let cols = 17usize;
    let rows = 20usize;
    let frame = chest_frame(actor);

    let top_half_w = 0.195 * s;
    let bot_half_w = 0.50 * s;
    let length = 1.18 * s * len_scale;

    let mut rest = Vec::with_capacity(cols * rows);
    let mut pinned = vec![false; cols * rows];
    let mut bindings = Vec::new();

    for r in 0..rows {
        let v = r as f32 / (rows - 1) as f32;
        // Slight trapezoid flare toward the hem
        let half_w = top_half_w + (bot_half_w - top_half_w) * v.powf(0.85);
        for c in 0..cols {
            let u = (c as f32 / (cols - 1) as f32) * 2.0 - 1.0; // -1 (right) .. +1 (left)
                                                                // Gentle curved collar hugging the upper back cleanly behind deltoids
            let collar_curve = 0.015 * s * (u * u);
            let x = u * half_w;
            let y = 0.012 * s - v * length - 0.028 * s * (1.0 - v) * (u * u);
            // Offset cleanly behind the upper-back & deltoid surface (chest_frame.origin.z ≈ -0.04)
            let z = -(0.135 * s + 0.05 * s * v) + collar_curve * (1.0 - 0.7 * v);

            let local = Vec3::new(x, y, z);
            let idx = r * cols + c;
            rest.push(frame.transform_point(local));

            // Pin top collar row (and outer shoulder clasps on row 1)
            if r == 0 || (r == 1 && (c <= 2 || c >= cols - 3)) {
                pinned[idx] = true;
                bindings.push(PinBinding {
                    vertex: idx,
                    frame: PinFrameKind::Chest,
                    local_offset: local,
                });
            }
        }
    }

    let mut faces = Vec::with_capacity((cols - 1) * (rows - 1) * 2);
    for r in 0..(rows - 1) {
        for c in 0..(cols - 1) {
            let i00 = (r * cols + c) as u32;
            let i10 = (r * cols + c + 1) as u32;
            let i01 = ((r + 1) * cols + c) as u32;
            let i11 = ((r + 1) * cols + c + 1) as u32;
            // CCW outward winding (-Z exterior normal) with alternating diagonals
            if (r + c) % 2 == 0 {
                faces.push([i00, i10, i01]);
                faces.push([i10, i11, i01]);
            } else {
                faces.push([i00, i11, i01]);
                faces.push([i00, i10, i11]);
            }
        }
    }

    GeneratedGarment {
        rest,
        faces,
        pinned,
        bindings,
    }
}

/// Seamless A-line dance / hanfu skirt anchored around the pelvis/waist.
fn build_skirt(actor: &EvaluatedActor, s: f32, len_scale: f32) -> GeneratedGarment {
    let segs = 28usize;
    let rows = 15usize;
    let frame = pelvis_frame(actor);

    // Snug high-waisted fit around anatomical waist (female/male waist x≈±0.125..0.155),
    // smoothly easing out over the iliac crest / hips (x≈±0.17) before flaring to the A-line hem.
    let waist_rx = 0.144 * s;
    let waist_rz = 0.118 * s;
    let hem_rx = 0.48 * s;
    let hem_rz = 0.44 * s;
    let length = 0.86 * s * len_scale;

    let mut rest = Vec::with_capacity(segs * rows);
    let mut pinned = vec![false; segs * rows];
    let mut bindings = Vec::new();

    for r in 0..rows {
        let v = r as f32 / (rows - 1) as f32;
        // Hip bell curve clears hip shell by r=2 while keeping r=0 tailored snugly to the waist
        let hip_ease = (v / 0.18).clamp(0.0, 1.0);
        let hip_s = hip_ease * hip_ease * (3.0 - 2.0 * hip_ease);
        let rx = waist_rx + 0.056 * s * hip_s + (hem_rx - waist_rx - 0.056 * s) * v.powf(0.95);
        let rz = waist_rz + 0.050 * s * hip_s + (hem_rz - waist_rz - 0.050 * s) * v.powf(0.95);
        let y = 0.105 * s - v * length;

        for c in 0..segs {
            let theta = (c as f32 / segs as f32) * std::f32::consts::TAU;
            // Subtle natural pleat ripple at hem (zero at waist so waistband stays smooth)
            let pleat = 1.0 + 0.030 * v * (theta * 7.0).sin();
            let local = Vec3::new(theta.cos() * rx * pleat, y, theta.sin() * rz * pleat);
            let idx = r * segs + c;
            rest.push(frame.transform_point(local));

            if r == 0 {
                pinned[idx] = true;
                bindings.push(PinBinding {
                    vertex: idx,
                    frame: PinFrameKind::Pelvis,
                    local_offset: local,
                });
            }
        }
    }

    let mut faces = Vec::with_capacity(segs * (rows - 1) * 2);
    for r in 0..(rows - 1) {
        for c in 0..segs {
            let cn = (c + 1) % segs;
            let i00 = (r * segs + c) as u32;
            let i10 = (r * segs + cn) as u32;
            let i01 = ((r + 1) * segs + c) as u32;
            let i11 = ((r + 1) * segs + cn) as u32;
            // CCW outward winding (+radial exterior normal)
            faces.push([i00, i10, i01]);
            faces.push([i10, i11, i01]);
        }
    }

    GeneratedGarment {
        rest,
        faces,
        pinned,
        bindings,
    }
}

/// Twin martial-arts waist sash ribbons anchored at the back-sides of the pelvis.
fn build_ribbon(actor: &EvaluatedActor, s: f32, len_scale: f32) -> GeneratedGarment {
    let cols = 4usize;
    let rows = 18usize;
    let frame = pelvis_frame(actor);
    let width = 0.085 * s;
    let length = 0.92 * s * len_scale;

    let mut rest = Vec::with_capacity(cols * rows * 2);
    let mut pinned = vec![false; cols * rows * 2];
    let mut bindings = Vec::new();
    let mut faces = Vec::with_capacity((cols - 1) * (rows - 1) * 4);

    for (strip, side) in [-1.0f32, 1.0f32].into_iter().enumerate() {
        let base = strip * cols * rows;
        for r in 0..rows {
            let v = r as f32 / (rows - 1) as f32;
            for c in 0..cols {
                let u = (c as f32 / (cols - 1) as f32) - 0.5;
                let x = side * (0.135 * s + 0.045 * s * v) + u * width;
                let y = 0.06 * s - v * length;
                let z = -(0.122 * s + 0.03 * s * v);
                let local = Vec3::new(x, y, z);
                let idx = base + r * cols + c;
                rest.push(frame.transform_point(local));
                if r == 0 {
                    pinned[idx] = true;
                    bindings.push(PinBinding {
                        vertex: idx,
                        frame: PinFrameKind::Pelvis,
                        local_offset: local,
                    });
                }
            }
        }
        for r in 0..(rows - 1) {
            for c in 0..(cols - 1) {
                let i00 = (base + r * cols + c) as u32;
                let i10 = (base + r * cols + c + 1) as u32;
                let i01 = (base + (r + 1) * cols + c) as u32;
                let i11 = (base + (r + 1) * cols + c + 1) as u32;
                // CCW outward winding (-Z exterior normal)
                faces.push([i00, i10, i01]);
                faces.push([i10, i11, i01]);
            }
        }
    }

    GeneratedGarment {
        rest,
        faces,
        pinned,
        bindings,
    }
}
