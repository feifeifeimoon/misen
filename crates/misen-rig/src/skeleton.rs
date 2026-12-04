use glam::{Mat4, Quat, Vec3};
use misen_core::Anchor;

pub const BONES_PER_ACTOR: usize = 24;
pub const MAX_SCENE_BONES: usize = 256; // Supports multiple 53-bone glTF actors + stage root
pub const STAGE_ROOT_BONE: u32 = (MAX_SCENE_BONES - 1) as u32;

#[repr(usize)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Bone {
    Pelvis = 0,
    Spine = 1,
    Chest = 2,
    Neck = 3,
    Head = 4,
    LShoulder = 5,
    LUpperArm = 6,
    LForearm = 7,
    LHand = 8,
    RShoulder = 9,
    RUpperArm = 10,
    RForearm = 11,
    RHand = 12,
    LThigh = 13,
    LShin = 14,
    LFoot = 15,
    RThigh = 16,
    RShin = 17,
    RFoot = 18,
    WeaponR = 19,
    Tassel0 = 20,
    Tassel1 = 21,
    Tassel2 = 22,
    WeaponL = 23,
}

pub const BONE_PARENTS: [Option<usize>; BONES_PER_ACTOR] = [
    None,
    Some(Bone::Pelvis as usize),
    Some(Bone::Spine as usize),
    Some(Bone::Chest as usize),
    Some(Bone::Neck as usize),
    Some(Bone::Chest as usize),
    Some(Bone::LShoulder as usize),
    Some(Bone::LUpperArm as usize),
    Some(Bone::LForearm as usize),
    Some(Bone::Chest as usize),
    Some(Bone::RShoulder as usize),
    Some(Bone::RUpperArm as usize),
    Some(Bone::RForearm as usize),
    Some(Bone::Pelvis as usize),
    Some(Bone::LThigh as usize),
    Some(Bone::LShin as usize),
    Some(Bone::Pelvis as usize),
    Some(Bone::RThigh as usize),
    Some(Bone::RShin as usize),
    Some(Bone::RHand as usize),
    Some(Bone::WeaponR as usize),
    Some(Bone::Tassel0 as usize),
    Some(Bone::Tassel1 as usize),
    Some(Bone::LHand as usize),
];

pub fn rest_offsets(scale: f32) -> [Vec3; BONES_PER_ACTOR] {
    let mut o = [Vec3::ZERO; BONES_PER_ACTOR];
    o[Bone::Pelvis as usize] = Vec3::new(0.0, 0.96, 0.0) * scale;
    o[Bone::Spine as usize] = Vec3::new(0.0, 0.16, 0.0) * scale;
    o[Bone::Chest as usize] = Vec3::new(0.0, 0.22, 0.0) * scale;
    o[Bone::Neck as usize] = Vec3::new(0.0, 0.18, 0.0) * scale;
    o[Bone::Head as usize] = Vec3::new(0.0, 0.10, 0.0) * scale;

    o[Bone::LShoulder as usize] = Vec3::new(0.11, 0.13, 0.0) * scale;
    o[Bone::LUpperArm as usize] = Vec3::new(0.09, -0.02, 0.0) * scale;
    o[Bone::LForearm as usize] = Vec3::new(0.0, -0.29, 0.0) * scale;
    o[Bone::LHand as usize] = Vec3::new(0.0, -0.26, 0.0) * scale;

    o[Bone::RShoulder as usize] = Vec3::new(-0.11, 0.13, 0.0) * scale;
    o[Bone::RUpperArm as usize] = Vec3::new(-0.09, -0.02, 0.0) * scale;
    o[Bone::RForearm as usize] = Vec3::new(0.0, -0.29, 0.0) * scale;
    o[Bone::RHand as usize] = Vec3::new(0.0, -0.26, 0.0) * scale;

    o[Bone::LThigh as usize] = Vec3::new(0.105, -0.05, 0.0) * scale;
    o[Bone::LShin as usize] = Vec3::new(0.0, -0.43, 0.0) * scale;
    o[Bone::LFoot as usize] = Vec3::new(0.0, -0.42, 0.0) * scale;

    o[Bone::RThigh as usize] = Vec3::new(-0.105, -0.05, 0.0) * scale;
    o[Bone::RShin as usize] = Vec3::new(0.0, -0.43, 0.0) * scale;
    o[Bone::RFoot as usize] = Vec3::new(0.0, -0.42, 0.0) * scale;

    o[Bone::WeaponR as usize] = Vec3::new(0.0, -0.05, 0.03) * scale;
    o[Bone::Tassel0 as usize] = Vec3::new(0.0, 0.0, 1.32) * scale;
    o[Bone::Tassel1 as usize] = Vec3::new(0.0, -0.10, -0.04) * scale;
    o[Bone::Tassel2 as usize] = Vec3::new(0.0, -0.10, -0.03) * scale;
    o[Bone::WeaponL as usize] = Vec3::new(0.0, -0.05, 0.03) * scale;
    o
}

#[derive(Debug, Clone, Copy)]
pub struct Pose {
    pub root_pos: Vec3,
    pub rots: [Quat; BONES_PER_ACTOR],
}

impl Pose {
    pub fn identity(scale: f32) -> Self {
        Self {
            root_pos: Vec3::new(0.0, 0.96 * scale, 0.0),
            rots: [Quat::IDENTITY; BONES_PER_ACTOR],
        }
    }

    pub fn lerp(&self, other: &Self, t: f32) -> Self {
        let mut rots = [Quat::IDENTITY; BONES_PER_ACTOR];
        for (dst, (a, b)) in rots
            .iter_mut()
            .zip(self.rots.iter().zip(other.rots.iter()))
        {
            *dst = a.slerp(*b, t);
        }
        Self {
            root_pos: self.root_pos.lerp(other.root_pos, t),
            rots,
        }
    }
}

pub fn compute_bind_world(scale: f32) -> [Mat4; BONES_PER_ACTOR] {
    let offsets = rest_offsets(scale);
    let mut world = [Mat4::IDENTITY; BONES_PER_ACTOR];
    for i in 0..BONES_PER_ACTOR {
        let local = Mat4::from_translation(offsets[i]);
        world[i] = match BONE_PARENTS[i] {
            Some(p) => world[p] * local,
            None => local,
        };
    }
    world
}

pub fn compute_inverse_binds(scale: f32) -> [Mat4; BONES_PER_ACTOR] {
    let bw = compute_bind_world(scale);
    let mut inv = [Mat4::IDENTITY; BONES_PER_ACTOR];
    for i in 0..BONES_PER_ACTOR {
        inv[i] = bw[i].inverse();
    }
    inv
}

#[derive(Debug, Clone)]
pub struct EvaluatedActor {
    pub name: String,
    pub world_mats: [Mat4; BONES_PER_ACTOR],
    pub skin_mats: [Mat4; BONES_PER_ACTOR],
    pub joint_pos: [Vec3; BONES_PER_ACTOR],
    pub height: f32,
}

impl EvaluatedActor {
    pub fn anchor_pos(&self, anchor: Anchor) -> Vec3 {
        match anchor {
            Anchor::Head => self.joint_pos[Bone::Head as usize] + Vec3::new(0.0, 0.10, 0.0),
            Anchor::Chest => self.joint_pos[Bone::Chest as usize],
            Anchor::Pelvis => self.joint_pos[Bone::Pelvis as usize],
            Anchor::HandR => self.joint_pos[Bone::RHand as usize],
            Anchor::HandL => self.joint_pos[Bone::LHand as usize],
            Anchor::Feet => {
                (self.joint_pos[Bone::LFoot as usize] + self.joint_pos[Bone::RFoot as usize]) * 0.5
            }
        }
    }
}

pub fn eval_actor_fk(
    name: &str,
    pose: &Pose,
    scale: f32,
    inv_binds: &[Mat4; BONES_PER_ACTOR],
) -> EvaluatedActor {
    let offsets = rest_offsets(scale);
    let mut world_mats = [Mat4::IDENTITY; BONES_PER_ACTOR];
    let mut joint_pos = [Vec3::ZERO; BONES_PER_ACTOR];

    for i in 0..BONES_PER_ACTOR {
        let trans = if i == Bone::Pelvis as usize {
            pose.root_pos
        } else {
            offsets[i]
        };
        let local = Mat4::from_rotation_translation(pose.rots[i], trans);
        world_mats[i] = match BONE_PARENTS[i] {
            Some(p) => world_mats[p] * local,
            None => local,
        };
        joint_pos[i] = world_mats[i].w_axis.truncate();
    }

    let mut skin_mats = [Mat4::IDENTITY; BONES_PER_ACTOR];
    for i in 0..BONES_PER_ACTOR {
        skin_mats[i] = world_mats[i] * inv_binds[i];
    }

    EvaluatedActor {
        name: name.to_string(),
        world_mats,
        skin_mats,
        joint_pos,
        height: 1.75 * scale,
    }
}

/// Map external rig joint names (Mixamo, Rigify DEF-*, VRM, UE Mannequin, CMU BVH) to standard 24-bone Humanoid.
pub fn map_bone_name(raw: &str) -> Option<Bone> {
    let mut s = raw
        .rsplit(':')
        .next()
        .unwrap_or(raw)
        .to_ascii_lowercase();
    if let Some(stripped) = s.strip_prefix("def-") {
        s = stripped.to_string();
    } else if let Some(stripped) = s.strip_prefix("def_") {
        s = stripped.to_string();
    }
    let clean = s.replace(['_', '-', ' ', '.'], "");

    match clean.as_str() {
        "hips" | "pelvis" => Some(Bone::Pelvis),
        "spine" | "spine01" | "spine1" | "spine001" | "lowerback" => Some(Bone::Spine),
        "spine02" | "spine2" | "spine002" | "spine003" | "chest" | "upperchest" | "thorax" => {
            Some(Bone::Chest)
        }
        "neck" | "neck01" | "neck1" => Some(Bone::Neck),
        "head" | "headtop" => Some(Bone::Head),
        "leftshoulder" | "claviclel" | "lclavicle" | "shoulderl" => Some(Bone::LShoulder),
        "leftarm" | "leftupperarm" | "upperarml" | "lupperarm" | "lhumerus" => {
            Some(Bone::LUpperArm)
        }
        "leftforearm" | "leftlowerarm" | "lowerarml" | "forearml" | "llowerarm" | "lradius" => {
            Some(Bone::LForearm)
        }
        "lefthand" | "handl" | "lhand" | "lwrist" => Some(Bone::LHand),
        "rightshoulder" | "clavicler" | "rclavicle" | "shoulderr" => Some(Bone::RShoulder),
        "rightarm" | "rightupperarm" | "upperarmr" | "rupperarm" | "rhumerus" => {
            Some(Bone::RUpperArm)
        }
        "rightforearm" | "rightlowerarm" | "lowerarmr" | "forearmr" | "rlowerarm" | "rradius" => {
            Some(Bone::RForearm)
        }
        "righthand" | "handr" | "rhand" | "rwrist" => Some(Bone::RHand),
        "leftupleg" | "leftthigh" | "thighl" | "lthigh" | "lfemur" => Some(Bone::LThigh),
        "leftleg" | "leftshin" | "leftcalf" | "shinl" | "calfl" | "lshin" | "ltibia" => {
            Some(Bone::LShin)
        }
        "leftfoot" | "footl" | "lfoot" | "lankle" => Some(Bone::LFoot),
        "rightupleg" | "rightthigh" | "thighr" | "rthigh" | "rfemur" => Some(Bone::RThigh),
        "rightleg" | "rightshin" | "rightcalf" | "shinr" | "calfr" | "rshin" | "rtibia" => {
            Some(Bone::RShin)
        }
        "rightfoot" | "footr" | "rfoot" | "rankle" => Some(Bone::RFoot),
        _ => None,
    }
}
