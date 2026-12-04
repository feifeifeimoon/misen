use crate::skeleton::{map_bone_name, Bone, Pose, BONES_PER_ACTOR};
use glam::{Quat, Vec3};
use misen_core::MisenError;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct MotionClip {
    pub name: String,
    pub fps: f32,
    pub frames: Vec<Pose>,
    /// World-space delta rotations per Humanoid bone (for axis-independent retargeting onto glTF rigs)
    pub world_deltas: Option<Vec<[Quat; BONES_PER_ACTOR]>>,
    /// Source hip rest height in meters (already normalized to ~0.94m on BVH import)
    pub normalized_hip_y: f32,
}

impl MotionClip {
    pub fn duration(&self) -> f32 {
        if self.frames.len() <= 1 {
            return 0.1;
        }
        (self.frames.len() - 1) as f32 / self.fps.max(1.0)
    }

    pub fn sample(&self, time_s: f32, looped: bool) -> Pose {
        let (i0, i1, frac) = self.frame_indices(time_s, looped);
        if self.frames.is_empty() {
            return Pose::identity(1.0);
        }
        self.frames[i0].lerp(&self.frames[i1], frac)
    }

    pub fn sample_world_deltas(
        &self,
        time_s: f32,
        looped: bool,
    ) -> Option<[Quat; BONES_PER_ACTOR]> {
        let deltas = self.world_deltas.as_ref()?;
        if deltas.is_empty() {
            return None;
        }
        let (i0, i1, frac) = self.frame_indices(time_s, looped);
        let mut out = [Quat::IDENTITY; BONES_PER_ACTOR];
        for b in 0..BONES_PER_ACTOR {
            out[b] = deltas[i0][b].slerp(deltas[i1][b], frac).normalize();
        }
        Some(out)
    }

    /// Mirror a motion clip across the YZ plane (swaps Left<->Right bones, flips X pos & Y/Z rot).
    pub fn mirrored(&self) -> Self {
        let mirror_q = |q: Quat| Quat::from_xyzw(q.x, -q.y, -q.z, q.w).normalize();
        let swap_pairs = [
            (Bone::LShoulder as usize, Bone::RShoulder as usize),
            (Bone::LUpperArm as usize, Bone::RUpperArm as usize),
            (Bone::LForearm as usize, Bone::RForearm as usize),
            (Bone::LHand as usize, Bone::RHand as usize),
            (Bone::LThigh as usize, Bone::RThigh as usize),
            (Bone::LShin as usize, Bone::RShin as usize),
            (Bone::LFoot as usize, Bone::RFoot as usize),
        ];

        let frames = self
            .frames
            .iter()
            .map(|p| {
                let mut rots = [Quat::IDENTITY; BONES_PER_ACTOR];
                for (dst, src) in rots.iter_mut().zip(p.rots.iter()) {
                    *dst = mirror_q(*src);
                }
                for (l, r) in swap_pairs {
                    rots.swap(l, r);
                }
                Pose {
                    root_pos: Vec3::new(-p.root_pos.x, p.root_pos.y, p.root_pos.z),
                    rots,
                }
            })
            .collect();

        let world_deltas = self.world_deltas.as_ref().map(|all| {
            all.iter()
                .map(|arr| {
                    let mut out = [Quat::IDENTITY; BONES_PER_ACTOR];
                    for (dst, src) in out.iter_mut().zip(arr.iter()) {
                        *dst = mirror_q(*src);
                    }
                    for (l, r) in swap_pairs {
                        out.swap(l, r);
                    }
                    out
                })
                .collect()
        });

        Self {
            name: format!("{}_mirrored", self.name),
            fps: self.fps,
            frames,
            world_deltas,
            normalized_hip_y: self.normalized_hip_y,
        }
    }

    fn frame_indices(&self, time_s: f32, looped: bool) -> (usize, usize, f32) {
        if self.frames.len() <= 1 {
            return (0, 0, 0.0);
        }
        let dur = self.duration();
        let t = if looped && dur > 1e-4 {
            time_s.rem_euclid(dur)
        } else {
            time_s.clamp(0.0, dur)
        };
        let f = t * self.fps;
        let i0 = (f.floor() as usize).min(self.frames.len() - 1);
        let i1 = (i0 + 1).min(self.frames.len() - 1);
        let frac = (f - i0 as f32).clamp(0.0, 1.0);
        (i0, i1, frac)
    }
}

#[derive(Debug, Clone, Copy)]
enum Channel {
    XPos,
    YPos,
    ZPos,
    XRot,
    YRot,
    ZRot,
}

struct BvhJoint {
    parent: Option<usize>,
    mapped: Option<Bone>,
    offset: Vec3,
    channels: Vec<Channel>,
}

pub fn load_bvh_file(path: &Path) -> Result<MotionClip, MisenError> {
    let text = std::fs::read_to_string(path)?;
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("bvh_clip")
        .to_string();
    parse_bvh(&name, &text)
}

pub fn parse_bvh(name: &str, text: &str) -> Result<MotionClip, MisenError> {
    let mut joints: Vec<BvhJoint> = Vec::new();
    let mut parent_stack: Vec<Option<usize>> = Vec::new(); // None represents an End Site block
    let mut pending_joint: Option<usize> = None;
    let mut pending_end_site = false;

    let mut in_motion = false;
    let mut frame_time = 1.0 / 30.0_f32;
    let mut frame_lines: Vec<&str> = Vec::new();

    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if !in_motion {
            if line.eq_ignore_ascii_case("MOTION") {
                in_motion = true;
                continue;
            }
            if let Some(rest) = line
                .strip_prefix("ROOT ")
                .or_else(|| line.strip_prefix("JOINT "))
            {
                let parent = parent_stack.last().copied().flatten();
                let idx = joints.len();
                joints.push(BvhJoint {
                    parent,
                    mapped: map_bone_name(rest.trim()),
                    offset: Vec3::ZERO,
                    channels: Vec::new(),
                });
                pending_joint = Some(idx);
                pending_end_site = false;
            } else if line.starts_with("End Site") {
                pending_joint = None;
                pending_end_site = true;
            } else if line == "{" {
                if pending_end_site {
                    parent_stack.push(None);
                    pending_end_site = false;
                } else {
                    parent_stack.push(pending_joint.take());
                }
            } else if line == "}" {
                parent_stack.pop();
            } else if let Some(rest) = line.strip_prefix("OFFSET ") {
                if let Some(Some(j_idx)) = parent_stack.last().copied() {
                    let nums: Vec<f32> = rest
                        .split_whitespace()
                        .filter_map(|s| s.parse().ok())
                        .collect();
                    if nums.len() >= 3 {
                        joints[j_idx].offset = Vec3::new(nums[0], nums[1], nums[2]);
                    }
                }
            } else if let Some(rest) = line.strip_prefix("CHANNELS ") {
                if let Some(Some(j_idx)) = parent_stack.last().copied() {
                    for tok in rest.split_whitespace().skip(1) {
                        let ch = match tok {
                            "Xposition" => Channel::XPos,
                            "Yposition" => Channel::YPos,
                            "Zposition" => Channel::ZPos,
                            "Xrotation" => Channel::XRot,
                            "Yrotation" => Channel::YRot,
                            "Zrotation" => Channel::ZRot,
                            _ => continue,
                        };
                        joints[j_idx].channels.push(ch);
                    }
                }
            }
        } else if let Some(rest) = line.strip_prefix("Frame Time:") {
            if let Ok(ft) = rest.trim().parse::<f32>() {
                if ft > 1e-5 {
                    frame_time = ft;
                }
            }
        } else if line.starts_with("Frames:") {
            continue;
        } else {
            frame_lines.push(line);
        }
    }

    if frame_lines.is_empty() {
        return Err(MisenError::Render(format!(
            "BVH clip '{name}' contains no motion frames"
        )));
    }

    // Compute exact BVH leg drop height from HIERARCHY OFFSETs for automatic unit conversion
    // (CMU is ~15.4 units, Mixamo is ~95 cm, metric is ~0.94 m)
    let mut rest_world_y = vec![0.0_f32; joints.len()];
    let mut min_y = 0.0_f32;
    for i in 0..joints.len() {
        rest_world_y[i] = match joints[i].parent {
            Some(p) => rest_world_y[p] + joints[i].offset.y,
            None => 0.0,
        };
        if matches!(joints[i].mapped, Some(Bone::LFoot | Bone::RFoot)) {
            min_y = min_y.min(rest_world_y[i]);
        }
    }
    let leg_height = -min_y;
    let unit_scale = if leg_height > 0.2 {
        0.92 / leg_height
    } else if joints
        .first()
        .map(|j| j.offset.y.abs() > 10.0)
        .unwrap_or(false)
    {
        0.01
    } else {
        1.0
    };

    // Compute each BVH joint's rest-pose world bone direction (from this joint to its primary child)
    // so non-canonical BVH rest poses (e.g. CMU's ±20° outward-angled legs) are calibrated to T-pose!
    let mut first_child_offset: Vec<Option<Vec3>> = vec![None; joints.len()];
    for j in &joints {
        if let Some(p) = j.parent {
            if first_child_offset[p].is_none() && j.offset.length_squared() > 1e-4 {
                first_child_offset[p] = Some(j.offset);
            }
        }
    }
    let mut rest_cal = vec![Quat::IDENTITY; joints.len()];
    for (i, j) in joints.iter().enumerate() {
        let canonical = match j.mapped {
            Some(Bone::LThigh | Bone::RThigh | Bone::LShin | Bone::RShin) => Some(Vec3::NEG_Y),
            _ => None,
        };
        if let (Some(canon), Some(child_off)) = (canonical, first_child_offset[i]) {
            let bvh_dir = child_off.normalize_or_zero();
            if bvh_dir.length_squared() > 0.5 {
                // Rotation that maps canonical T-pose direction onto BVH's rest limb direction
                rest_cal[i] = Quat::from_rotation_arc(canon, bvh_dir);
            }
        }
    }

    let mut frames = Vec::with_capacity(frame_lines.len());
    let mut world_deltas_all = Vec::with_capacity(frame_lines.len());
    let mut frame0_xz: Option<(f32, f32)> = None;

    for fl in frame_lines {
        let vals: Vec<f32> = fl
            .split_whitespace()
            .filter_map(|s| s.parse::<f32>().ok())
            .collect();
        let mut cursor = 0usize;
        let mut pose = Pose::identity(1.0);
        let mut joint_world_rot = vec![Quat::IDENTITY; joints.len()];
        let mut bone_world_deltas = [Quat::IDENTITY; BONES_PER_ACTOR];

        for (j_idx, j) in joints.iter().enumerate() {
            let mut pos = Vec3::ZERO;
            let mut has_pos = false;
            let mut local_rot = Quat::IDENTITY;
            for &ch in &j.channels {
                if cursor >= vals.len() {
                    break;
                }
                let v = vals[cursor];
                cursor += 1;
                match ch {
                    Channel::XPos => {
                        pos.x = v;
                        has_pos = true;
                    }
                    Channel::YPos => {
                        pos.y = v;
                        has_pos = true;
                    }
                    Channel::ZPos => {
                        pos.z = v;
                        has_pos = true;
                    }
                    Channel::XRot => local_rot *= Quat::from_rotation_x(v.to_radians()),
                    Channel::YRot => local_rot *= Quat::from_rotation_y(v.to_radians()),
                    Channel::ZRot => local_rot *= Quat::from_rotation_z(v.to_radians()),
                }
            }
            local_rot = local_rot.normalize();

            let wrot = match j.parent {
                Some(p) => (joint_world_rot[p] * local_rot).normalize(),
                None => local_rot,
            };
            joint_world_rot[j_idx] = wrot;

            if j_idx == 0 && has_pos {
                let s = if leg_height <= 0.2 && pos.y.abs() > 10.0 {
                    0.01
                } else {
                    unit_scale
                };
                let scaled = pos * s;
                let (x0, z0) = *frame0_xz.get_or_insert((scaled.x, scaled.z));
                pose.root_pos = Vec3::new(scaled.x - x0, scaled.y.max(0.25), scaled.z - z0);
            }
            if let Some(bone) = j.mapped {
                pose.rots[bone as usize] = local_rot;
                // Cancel non-canonical BVH rest-pose limb tilt (e.g., CMU ±20° leg pre-angle)
                bone_world_deltas[bone as usize] = (wrot * rest_cal[j_idx]).normalize();
            }
        }
        frames.push(pose);
        world_deltas_all.push(bone_world_deltas);
    }

    Ok(MotionClip {
        name: name.to_string(),
        fps: (1.0 / frame_time).clamp(1.0, 240.0),
        frames,
        world_deltas: Some(world_deltas_all),
        normalized_hip_y: 0.94,
    })
}
