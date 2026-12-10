use crate::bvh::{load_bvh_file, MotionClip};
use crate::gltf_loader::{native_hand_socket_local, ActorRigKind, GltfClip, NativeGltfRig};
use crate::ik::{rotation_between, solve_two_bone_positions};
use crate::skeleton::{
    compute_inverse_binds, eval_actor_fk, Bone, EvaluatedActor, Pose, BONES_PER_ACTOR,
    MAX_SCENE_BONES,
};
use glam::{EulerRot, Mat3, Mat4, Quat, Vec3};
use misen_core::{
    eval_shot_camera, map_shot_time, ActorOp, Anchor, AssetKind, AssetRegistry, CameraState,
    GripKind, HandPose, HandSide, MisenError, RelationSide, ResolvedAsset, RootMode, StageIR,
    TargetRef,
};
use std::collections::HashMap;
use std::f32::consts::PI;

pub trait MotionProvider: Send + Sync {
    fn resolve(&self, clip_id: &str) -> Result<MotionClip, MisenError>;
}

pub struct DefaultMotionProvider<'a> {
    registry: &'a AssetRegistry,
}

impl<'a> DefaultMotionProvider<'a> {
    pub fn new(registry: &'a AssetRegistry) -> Self {
        Self { registry }
    }
}

impl<'a> MotionProvider for DefaultMotionProvider<'a> {
    fn resolve(&self, clip_id: &str) -> Result<MotionClip, MisenError> {
        match self.registry.resolve(AssetKind::Motion, clip_id)? {
            ResolvedAsset::LocalFile { path, .. } => load_bvh_file(&path),
            ResolvedAsset::Bundled { id, .. } => Ok(generate_builtin_clip(&id)),
        }
    }
}

fn eul(x_deg: f32, y_deg: f32, z_deg: f32) -> Quat {
    Quat::from_euler(
        EulerRot::YXZ,
        y_deg.to_radians(),
        x_deg.to_radians(),
        z_deg.to_radians(),
    )
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn generate_builtin_clip(id: &str) -> MotionClip {
    if id == "baduanjin" {
        return crate::baduanjin::generate_baduanjin_clip();
    }
    let fps = 30.0_f32;
    let dur = match id {
        "spear_spin_jump" => 2.2,
        "lunge_flourish" => 2.0,
        "step_back_dodge" => 1.8,
        "guard_idle" | "walk_forward" => 1.6,
        _ => 1.8,
    };
    let n = (dur * fps).round() as usize + 1;
    let mut frames = Vec::with_capacity(n);

    for i in 0..n {
        let u = i as f32 / (n - 1).max(1) as f32;
        let t = u * dur;
        let mut p = Pose::identity(1.0);

        match id {
            "martial_ready" => {
                let crouch = smoothstep(0.0, 0.35, u) * (1.0 - 0.25 * smoothstep(0.6, 1.0, u));
                let thrust = smoothstep(0.45, 0.88, u);
                let yaw = -24.0 + 30.0 * thrust;
                p.root_pos = Vec3::new(-0.08 + 0.14 * thrust, 0.96 - 0.16 * crouch, 0.45 * thrust);
                p.rots[Bone::Pelvis as usize] = eul(12.0 * crouch, yaw, 0.0);
                p.rots[Bone::Spine as usize] = eul(10.0 + 6.0 * crouch, 8.0 * thrust, 0.0);
                p.rots[Bone::Chest as usize] = eul(6.0, 8.0 * thrust, -4.0 * thrust);
                p.rots[Bone::Head as usize] = eul(-12.0 * crouch, -yaw * 0.55, 0.0);
                p.rots[Bone::LThigh as usize] = eul(-40.0 * crouch - 15.0 * thrust, 14.0, 10.0);
                p.rots[Bone::LShin as usize] = eul(52.0 * crouch + 15.0 * thrust, 0.0, 0.0);
                p.rots[Bone::LFoot as usize] = eul(-12.0 * crouch, 0.0, 0.0);
                p.rots[Bone::RThigh as usize] = eul(18.0 * thrust - 28.0 * crouch, -12.0, -10.0);
                p.rots[Bone::RShin as usize] = eul(36.0 * crouch + 12.0, 0.0, 0.0);
                p.rots[Bone::RFoot as usize] = eul(-12.0 * crouch, 0.0, 0.0);
                p.rots[Bone::RUpperArm as usize] =
                    eul(-10.0 - 52.0 * thrust, -12.0 + 16.0 * thrust, -14.0);
                p.rots[Bone::RForearm as usize] = eul(-86.0 + 42.0 * thrust, 0.0, 0.0);
                p.rots[Bone::LUpperArm as usize] =
                    eul(-54.0 - 20.0 * thrust, -18.0 + 6.0 * thrust, 10.0);
                p.rots[Bone::LForearm as usize] = eul(-42.0 + 30.0 * thrust, 0.0, 0.0);
                p.rots[Bone::WeaponR as usize] =
                    eul(-12.0 + 18.0 * thrust, -10.0 + 18.0 * thrust, 0.0);
            }
            "spear_spin_jump" => {
                let air = (u * PI).sin().max(0.0);
                let spin = 26.0 + 360.0 * smoothstep(0.08, 0.92, u);
                let y =
                    0.95 + 0.78 * air.powf(0.85) - 0.14 * (1.0 - air) * smoothstep(0.75, 1.0, u);
                p.root_pos = Vec3::new(0.22 * (u * PI).sin(), y, 0.65 * u);
                p.rots[Bone::Pelvis as usize] = eul(14.0 * air, spin, -15.0 * air);
                p.rots[Bone::Spine as usize] = eul(8.0 * air, 14.0 * air, 6.0 * air);
                p.rots[Bone::Chest as usize] = eul(-10.0 * air, 20.0 * air, 10.0 * air);
                p.rots[Bone::Head as usize] = eul(-6.0, -20.0 * air, 0.0);
                p.rots[Bone::LThigh as usize] =
                    eul(-85.0 * air - 18.0 * (1.0 - air), 10.0, 24.0 * air);
                p.rots[Bone::LShin as usize] = eul(18.0 * air + 40.0 * (1.0 - air), 0.0, 0.0);
                p.rots[Bone::RThigh as usize] =
                    eul(52.0 * air - 20.0 * (1.0 - air), -10.0, -22.0 * air);
                p.rots[Bone::RShin as usize] = eul(70.0 * air + 40.0 * (1.0 - air), 0.0, 0.0);
                let twirl = u * 720.0;
                p.rots[Bone::RUpperArm as usize] = eul(
                    -108.0 * air - 24.0 * (1.0 - air),
                    12.0 * air,
                    -22.0 * air - 14.0 * (1.0 - air),
                );
                p.rots[Bone::RForearm as usize] = eul(-48.0 * air - 78.0 * (1.0 - air), 0.0, 0.0);
                p.rots[Bone::LUpperArm as usize] = eul(
                    -88.0 * air - 66.0 * (1.0 - air),
                    -24.0 * air - 18.0 * (1.0 - air),
                    12.0 * air + 14.0 * (1.0 - air),
                );
                p.rots[Bone::LForearm as usize] = eul(-24.0 * air - 34.0 * (1.0 - air), 0.0, 0.0);
                p.rots[Bone::WeaponR as usize] = eul(twirl * 0.25, 22.0, twirl);
            }
            "lunge_flourish" => {
                let lunge = smoothstep(0.0, 0.35, u) * (1.0 - smoothstep(0.55, 0.85, u));
                let settle = smoothstep(0.55, 0.90, u);
                let neutral = (1.0 - lunge - settle).max(0.0);
                let yaw = 26.0 - 45.0 * lunge + 28.0 * settle;
                p.root_pos = Vec3::new(
                    -0.18 * settle,
                    0.95 - 0.18 * lunge,
                    0.35 * lunge - 0.15 * settle,
                );
                p.rots[Bone::Pelvis as usize] = eul(15.0 * lunge + 3.0 * settle, yaw, 0.0);
                p.rots[Bone::Spine as usize] = eul(
                    14.0 * lunge - 5.0 * settle,
                    -16.0 * lunge + 10.0 * settle,
                    0.0,
                );
                p.rots[Bone::Chest as usize] = eul(
                    8.0 * lunge - 6.0 * settle,
                    -18.0 * lunge + 15.0 * settle,
                    0.0,
                );
                p.rots[Bone::Head as usize] =
                    eul(-10.0 * lunge + 3.0 * settle, -14.0 * settle, 0.0);
                p.rots[Bone::LThigh as usize] = eul(-54.0 * lunge - 12.0 * settle, 12.0, 14.0);
                p.rots[Bone::LShin as usize] = eul(68.0 * lunge + 16.0 * settle, 0.0, 0.0);
                p.rots[Bone::RThigh as usize] = eul(26.0 * lunge - 10.0 * settle, -10.0, -14.0);
                p.rots[Bone::RShin as usize] = eul(34.0 * lunge + 14.0 * settle, 0.0, 0.0);
                p.rots[Bone::RUpperArm as usize] = eul(
                    -46.0 * lunge - 18.0 * settle - 20.0 * neutral,
                    8.0 * lunge - 8.0 * settle,
                    -16.0,
                );
                p.rots[Bone::RForearm as usize] =
                    eul(-48.0 * lunge - 82.0 * settle - 70.0 * neutral, 0.0, 0.0);
                p.rots[Bone::LUpperArm as usize] =
                    eul(-82.0 * lunge - 66.0 * settle - 62.0 * neutral, -22.0, 12.0);
                p.rots[Bone::LForearm as usize] =
                    eul(-16.0 * lunge - 38.0 * settle - 34.0 * neutral, 0.0, 0.0);
                p.rots[Bone::WeaponR as usize] =
                    eul(-22.0 * lunge + 10.0 * settle, 28.0 * settle, 10.0 * lunge);
            }
            "guard_idle" => {
                let breathe = (t * 3.0).sin();
                p.root_pos = Vec3::new(0.0, 0.93 + 0.015 * breathe, 0.0);
                p.rots[Bone::Pelvis as usize] = eul(6.0, -18.0, 0.0);
                p.rots[Bone::Chest as usize] = eul(6.0 + 2.0 * breathe, 12.0, 0.0);
                p.rots[Bone::Head as usize] = eul(-4.0, 6.0, 0.0);
                p.rots[Bone::LThigh as usize] = eul(-22.0, 12.0, 8.0);
                p.rots[Bone::LShin as usize] = eul(28.0, 0.0, 0.0);
                p.rots[Bone::RThigh as usize] = eul(-12.0, -10.0, -8.0);
                p.rots[Bone::RShin as usize] = eul(20.0, 0.0, 0.0);
                p.rots[Bone::RUpperArm as usize] = eul(-55.0 + 3.0 * breathe, 18.0, -14.0);
                p.rots[Bone::RForearm as usize] = eul(-78.0, 0.0, 0.0);
                p.rots[Bone::LUpperArm as usize] = eul(-68.0 - 3.0 * breathe, -14.0, 14.0);
                p.rots[Bone::LForearm as usize] = eul(-72.0, 0.0, 0.0);
            }
            "step_back_dodge" => {
                let evade = smoothstep(0.05, 0.55, u);
                let recover = smoothstep(0.60, 1.0, u);
                let lean = evade * (1.0 - 0.5 * recover);
                p.root_pos = Vec3::new(0.28 * evade, 0.94 - 0.12 * lean, -0.85 * evade);
                p.rots[Bone::Pelvis as usize] =
                    eul(-12.0 * lean, -35.0 * evade + 15.0 * recover, 10.0 * lean);
                p.rots[Bone::Spine as usize] = eul(-16.0 * lean, 12.0 * lean, 0.0);
                p.rots[Bone::Chest as usize] = eul(-10.0 * lean, 18.0 * lean, 0.0);
                p.rots[Bone::LThigh as usize] = eul(-32.0 * lean, 10.0, 12.0);
                p.rots[Bone::LShin as usize] = eul(42.0 * lean, 0.0, 0.0);
                p.rots[Bone::RThigh as usize] = eul(20.0 * lean, -12.0, -12.0);
                p.rots[Bone::RShin as usize] = eul(35.0 * lean, 0.0, 0.0);
                p.rots[Bone::RUpperArm as usize] = eul(-72.0, 24.0, -25.0);
                p.rots[Bone::RForearm as usize] = eul(-85.0, 0.0, 0.0);
                p.rots[Bone::LUpperArm as usize] = eul(-82.0, -22.0, 22.0);
                p.rots[Bone::LForearm as usize] = eul(-70.0, 0.0, 0.0);
            }
            _ => {
                let cyc = u * 4.0 * PI;
                let s = cyc.sin();
                let c = cyc.cos();
                p.root_pos = Vec3::new(0.0, 0.95 + 0.03 * (cyc * 2.0).cos().abs(), 1.45 * u);
                p.rots[Bone::Pelvis as usize] = eul(3.0, 6.0 * s, 3.0 * s);
                p.rots[Bone::Chest as usize] = eul(3.0, -8.0 * s, -3.0 * s);
                p.rots[Bone::LThigh as usize] = eul(-26.0 * s, 0.0, 0.0);
                p.rots[Bone::LShin as usize] = eul(32.0 * (-c).max(0.0) + 8.0, 0.0, 0.0);
                p.rots[Bone::RThigh as usize] = eul(26.0 * s, 0.0, 0.0);
                p.rots[Bone::RShin as usize] = eul(32.0 * c.max(0.0) + 8.0, 0.0, 0.0);
                p.rots[Bone::LUpperArm as usize] = eul(22.0 * s, 0.0, 6.0);
                p.rots[Bone::LForearm as usize] = eul(-20.0, 0.0, 0.0);
                p.rots[Bone::RUpperArm as usize] = eul(-22.0 * s, 0.0, -6.0);
                p.rots[Bone::RForearm as usize] = eul(-20.0, 0.0, 0.0);
            }
        }

        let f1 = (t * 14.0).sin();
        let f2 = (t * 19.0 + 1.1).cos();
        p.rots[Bone::Tassel0 as usize] = eul(22.0 + 18.0 * f1, 14.0 * f2, 12.0 * f1);
        p.rots[Bone::Tassel1 as usize] = eul(18.0 + 24.0 * f2, 18.0 * f1, -18.0 * f2);
        p.rots[Bone::Tassel2 as usize] = eul(14.0 + 26.0 * f1, -20.0 * f2, 20.0 * f1);
        frames.push(p);
    }

    // Built-in clips are authored on the procedural I-pose skeleton (arms hanging straight down `-Y`),
    // whereas glTF/Rigify rigs bind in canonical T-pose (arms horizontal along `+X` / `-X`).
    // Right-multiply arm world deltas by the exact T-pose -> I-pose calibration quaternion so
    // retargeting onto T-pose glTF rigs places both arms accurately in front of the body.
    let arm_rest_cal = |bone_idx: usize| -> Quat {
        if bone_idx == Bone::LUpperArm as usize
            || bone_idx == Bone::LForearm as usize
            || bone_idx == Bone::LHand as usize
        {
            Quat::from_rotation_z(-PI * 0.5)
        } else if bone_idx == Bone::RUpperArm as usize
            || bone_idx == Bone::RForearm as usize
            || bone_idx == Bone::RHand as usize
        {
            Quat::from_rotation_z(PI * 0.5)
        } else {
            Quat::IDENTITY
        }
    };
    let world_deltas: Vec<[Quat; BONES_PER_ACTOR]> = frames
        .iter()
        .map(|p| {
            let mut wr = [Quat::IDENTITY; BONES_PER_ACTOR];
            for i in 0..BONES_PER_ACTOR {
                wr[i] = match crate::skeleton::BONE_PARENTS[i] {
                    Some(par) => (wr[par] * p.rots[i]).normalize(),
                    None => p.rots[i].normalize(),
                };
            }
            for (i, q) in wr.iter_mut().enumerate() {
                *q = (*q * arm_rest_cal(i)).normalize();
            }
            wr
        })
        .collect();

    MotionClip {
        name: id.to_string(),
        fps,
        frames,
        world_deltas: Some(world_deltas),
        normalized_hip_y: 0.96,
    }
}

struct CompiledActor {
    name: String,
    origin: Vec3,
    yaw_rad: f32,
    scale: f32,
    two_hand_right: bool,
    two_hand_socket_local: Mat4,
    grip_right_fist: bool,
    grip_left_fist: bool,
    look_at: Option<TargetRef>,
    rig: ActorRigKind,
    inv_binds: [Mat4; BONES_PER_ACTOR],
    segments: Vec<CompiledSegment>,
}

struct CompiledSegment {
    t_start: f32,
    t_end: f32,
    blend: f32,
    kind: SegmentKind,
}

#[derive(Debug, Clone, Copy, Default)]
struct FootLockSample {
    l_target: Vec3,
    l_weight: f32,
    r_target: Vec3,
    r_weight: f32,
}

#[derive(Debug, Clone)]
struct FootLockTrack {
    fps: f32,
    samples: Vec<FootLockSample>,
}

impl FootLockTrack {
    fn sample(&self, local_t: f32) -> FootLockSample {
        if self.samples.is_empty() {
            return FootLockSample::default();
        }
        if self.samples.len() == 1 || local_t <= 0.0 {
            return self.samples[0];
        }
        let f = local_t * self.fps;
        let last = self.samples.len() - 1;
        let i0 = (f.floor() as usize).min(last);
        let i1 = (i0 + 1).min(last);
        let frac = (f - i0 as f32).clamp(0.0, 1.0);
        let a = self.samples[i0];
        let b = self.samples[i1];
        FootLockSample {
            l_target: a.l_target.lerp(b.l_target, frac),
            l_weight: a.l_weight + (b.l_weight - a.l_weight) * frac,
            r_target: a.r_target.lerp(b.r_target, frac),
            r_weight: a.r_weight + (b.r_weight - a.r_weight) * frac,
        }
    }
}

enum SegmentKind {
    Clip {
        clip: MotionClip,
        speed: f32,
        root: RootMode,
        looped: bool,
        clip_in: f32,
        clip_out: Option<f32>,
        base_xz: Vec3,
        hand_pose: HandPose,
        foot_locks: Option<Box<FootLockTrack>>,
    },
    NativeGltfClip {
        clip: GltfClip,
        speed: f32,
        root: RootMode,
        looped: bool,
        clip_in: f32,
        clip_out: Option<f32>,
        base_xz: Vec3,
        mirror: bool,
        hand_pose: HandPose,
    },
    Hold {
        pose: Box<Pose>,
    },
    MoveTo {
        from_xz: Vec3,
        to_xz: Vec3,
        facing_deg: Option<f32>,
        ease: misen_core::EaseKind,
    },
}

pub struct FrameState {
    pub actors: Vec<EvaluatedActor>,
    pub bone_palette: [Mat4; MAX_SCENE_BONES],
    pub camera: CameraState,
    pub shot_idx: usize,
    pub fade_factor: f32,
    pub world_t: f32,
}

pub struct SceneEvaluator {
    ir: StageIR,
    actors: Vec<CompiledActor>,
    /// Cumulative world-time start of each shot after integrating preceding shots' speed ramps
    shot_world_starts: Vec<f32>,
    /// Pre-cached walk cycle used by `move_to(...)` (avoids per-frame regeneration)
    walk_clip: Option<MotionClip>,
}

impl SceneEvaluator {
    pub fn compile(ir: StageIR, provider: &dyn MotionProvider) -> Result<Self, MisenError> {
        let default_rigs: Vec<ActorRigKind> = (0..ir.actors.len())
            .map(|i| ActorRigKind::Procedural {
                bone_base: i * BONES_PER_ACTOR,
            })
            .collect();
        Self::compile_with_rigs(ir, default_rigs, provider)
    }

    pub fn compile_with_rigs(
        ir: StageIR,
        actor_rigs: Vec<ActorRigKind>,
        provider: &dyn MotionProvider,
    ) -> Result<Self, MisenError> {
        let mut resolved_pos: HashMap<String, Vec3> = HashMap::new();
        let mut resolved_yaw: HashMap<String, f32> = HashMap::new();

        // Pass 1: resolve positions (and initial explicit yaws) in topological order so forward
        // `place(...)` references (e.g. hero placed relative to a later-declared actor) resolve cleanly.
        for a in &ir.actors {
            resolved_yaw.insert(a.name.clone(), a.yaw_deg);
            if a.place.as_ref().and_then(|p| p.relation.as_ref()).is_none() {
                resolved_pos.insert(a.name.clone(), a.at);
            }
        }
        for _ in 0..ir.actors.len() {
            let mut progressed = false;
            for a in &ir.actors {
                if resolved_pos.contains_key(&a.name) {
                    continue;
                }
                if let Some(ref place) = a.place {
                    if let Some((side, ref target_name)) = place.relation {
                        if let Some(&tp) = resolved_pos.get(target_name) {
                            let ty = resolved_yaw
                                .get(target_name)
                                .copied()
                                .unwrap_or(0.0)
                                .to_radians();
                            let fwd = Vec3::new(ty.sin(), 0.0, ty.cos());
                            let right = Vec3::new(ty.cos(), 0.0, -ty.sin());
                            let dir = match side {
                                RelationSide::FrontOf => fwd,
                                RelationSide::Behind => -fwd,
                                RelationSide::RightOf => right,
                                RelationSide::LeftOf => -right,
                            };
                            resolved_pos.insert(a.name.clone(), tp + dir * place.dist);
                            progressed = true;
                        }
                    }
                }
            }
            if !progressed {
                break;
            }
        }
        for a in &ir.actors {
            resolved_pos.entry(a.name.clone()).or_insert(a.at);
        }

        // Pass 2: resolve `face(...)` yaws after all actor positions exist (supports forward refs)
        for a in &ir.actors {
            if let Some(ref face) = a.face {
                let pos = resolved_pos.get(&a.name).copied().unwrap_or(a.at);
                let look_pt = match face {
                    TargetRef::ActorAnchor { actor, .. } => {
                        resolved_pos.get(actor).copied().unwrap_or(Vec3::ZERO)
                    }
                    TargetRef::Point(p) => *p,
                };
                let d = look_pt - pos;
                if d.x.hypot(d.z) > 1e-4 {
                    resolved_yaw.insert(a.name.clone(), d.x.atan2(d.z).to_degrees());
                }
            }
        }

        let mut compiled_actors = Vec::with_capacity(ir.actors.len());
        let mut needs_walk_clip = false;
        for (idx, a) in ir.actors.iter().enumerate() {
            let rig = actor_rigs
                .get(idx)
                .cloned()
                .unwrap_or(ActorRigKind::Procedural {
                    bone_base: idx * BONES_PER_ACTOR,
                });
            let origin = resolved_pos[&a.name];
            let yaw_rad = resolved_yaw[&a.name].to_radians();
            let scale = a.scale;
            let two_hand_equip = a
                .equips
                .iter()
                .find(|e| e.hand == HandSide::Right && e.grip == GripKind::TwoHand);
            let two_hand_right = two_hand_equip.is_some();
            let two_hand_socket_local = two_hand_equip
                .map(|eq| {
                    let user_xform = Mat4::from_rotation_translation(
                        Quat::from_euler(
                            EulerRot::YXZ,
                            eq.rot_deg.y.to_radians(),
                            eq.rot_deg.x.to_radians(),
                            eq.rot_deg.z.to_radians(),
                        ),
                        eq.offset,
                    );
                    native_hand_socket_local(eq.hand, &eq.asset) * user_xform
                })
                .unwrap_or_else(|| native_hand_socket_local(HandSide::Right, "spear"));
            let grip_right_fist = a.equips.iter().any(|e| e.hand == HandSide::Right);
            let grip_left_fist =
                two_hand_right || a.equips.iter().any(|e| e.hand == HandSide::Left);

            let mut segments = Vec::new();
            let mut cursor_t = 0.0_f32;
            let mut accum_xz = Vec3::ZERO;
            let mut last_pose = Pose::identity(scale);

            for op in &a.timeline {
                match op {
                    ActorOp::Act {
                        clip,
                        dur,
                        t_start,
                        blend,
                        speed,
                        root,
                        looped,
                        clip_in,
                        clip_out,
                        mirror,
                        hand_pose,
                    } => {
                        let s = t_start.unwrap_or(cursor_t);
                        let e = s + *dur;

                        // Check if this clip matches an embedded animation on the actor's native glTF rig!
                        let embedded_name = clip.split('#').nth(1).unwrap_or(clip.as_str());
                        if let ActorRigKind::NativeGltf(ref native) = rig {
                            if let Some(gclip) = native.embedded_clips.get(embedded_name) {
                                let base_xz = match root {
                                    RootMode::KeepXz => accum_xz,
                                    RootMode::InPlace | RootMode::Reset => Vec3::ZERO,
                                };
                                if *root == RootMode::KeepXz {
                                    let end_t = sample_window_time(
                                        *dur * *speed,
                                        *clip_in,
                                        *clip_out,
                                        gclip.duration,
                                        *looped,
                                    );
                                    let mut end_local = vec![Mat4::IDENTITY; native.joint_count];
                                    for &j in &native.eval_order {
                                        let (tr, rt, sc) = gclip.sample_joint(
                                            j,
                                            end_t,
                                            native.rest_t[j],
                                            native.rest_r[j],
                                            native.rest_s[j],
                                        );
                                        let tr_use = if j == 0 || j == native.hip_joint {
                                            tr
                                        } else {
                                            native.rest_t[j]
                                        };
                                        let local =
                                            Mat4::from_scale_rotation_translation(sc, rt, tr_use);
                                        end_local[j] = match native.parent[j] {
                                            Some(p) => end_local[p] * local,
                                            None => local,
                                        };
                                    }
                                    let hip_end = end_local[native.hip_joint].w_axis.truncate()
                                        * native.mesh_scale;
                                    let dx = if *mirror { -hip_end.x } else { hip_end.x };
                                    accum_xz += Vec3::new(dx, 0.0, hip_end.z);
                                }
                                segments.push(CompiledSegment {
                                    t_start: s,
                                    t_end: e,
                                    blend: *blend,
                                    kind: SegmentKind::NativeGltfClip {
                                        clip: gclip.clone(),
                                        speed: *speed,
                                        root: *root,
                                        looped: *looped,
                                        clip_in: *clip_in,
                                        clip_out: *clip_out,
                                        base_xz,
                                        mirror: *mirror,
                                        hand_pose: *hand_pose,
                                    },
                                });
                                cursor_t = cursor_t.max(e);
                                continue;
                            }
                        }

                        let mut resolved_clip = provider.resolve(clip)?;
                        if *mirror {
                            resolved_clip = resolved_clip.mirrored();
                        }
                        let base_xz = match root {
                            RootMode::KeepXz => accum_xz,
                            RootMode::InPlace | RootMode::Reset => Vec3::ZERO,
                        };
                        let end_t = sample_window_time(
                            *dur * *speed,
                            *clip_in,
                            *clip_out,
                            resolved_clip.duration(),
                            *looped,
                        );
                        let end_sample = resolved_clip.sample(end_t, *looped);
                        let mut end_pose = end_sample;
                        let xz_scale = match &rig {
                            ActorRigKind::NativeGltf(native) => {
                                (native.hip_height / resolved_clip.normalized_hip_y.max(0.5))
                                    * native.mesh_scale
                            }
                            ActorRigKind::Procedural { .. } => scale,
                        };
                        let delta_xz = Vec3::new(
                            end_sample.root_pos.x * xz_scale,
                            0.0,
                            end_sample.root_pos.z * xz_scale,
                        );
                        if *root == RootMode::KeepXz {
                            accum_xz += delta_xz;
                            end_pose.root_pos = Vec3::new(
                                base_xz.x + delta_xz.x,
                                end_sample.root_pos.y * scale,
                                base_xz.z + delta_xz.z,
                            );
                        } else if *root == RootMode::InPlace {
                            end_pose.root_pos = Vec3::new(0.0, end_sample.root_pos.y * scale, 0.0);
                        }
                        last_pose = end_pose;

                        let foot_locks = if let ActorRigKind::NativeGltf(ref native) = rig {
                            let actor_xform = Mat4::from_scale_rotation_translation(
                                Vec3::splat(native.mesh_scale),
                                Quat::from_rotation_y(yaw_rad),
                                origin,
                            );
                            Some(Box::new(precompute_foot_locks(
                                native,
                                &resolved_clip,
                                *dur,
                                *speed,
                                *root,
                                *looped,
                                *clip_in,
                                *clip_out,
                                base_xz,
                                origin,
                                yaw_rad,
                                actor_xform,
                            )))
                        } else {
                            None
                        };

                        segments.push(CompiledSegment {
                            t_start: s,
                            t_end: e,
                            blend: *blend,
                            kind: SegmentKind::Clip {
                                clip: resolved_clip,
                                speed: *speed,
                                root: *root,
                                looped: *looped,
                                clip_in: *clip_in,
                                clip_out: *clip_out,
                                base_xz,
                                hand_pose: *hand_pose,
                                foot_locks,
                            },
                        });
                        cursor_t = cursor_t.max(e);
                    }
                    ActorOp::Hold { dur } | ActorOp::Wait { dur } => {
                        let s = cursor_t;
                        let e = s + *dur;
                        segments.push(CompiledSegment {
                            t_start: s,
                            t_end: e,
                            blend: 0.0,
                            kind: SegmentKind::Hold {
                                pose: Box::new(last_pose),
                            },
                        });
                        cursor_t = e;
                    }
                    ActorOp::MoveTo {
                        at,
                        dur,
                        facing_deg,
                        ease,
                    } => {
                        needs_walk_clip = true;
                        let s = cursor_t;
                        let e = s + *dur;
                        let from_xz = accum_xz;
                        let inv_rot = Quat::from_rotation_y(-yaw_rad);
                        let local_target = inv_rot * (*at - origin);
                        let to_xz = Vec3::new(local_target.x, 0.0, local_target.z);
                        accum_xz = to_xz;
                        segments.push(CompiledSegment {
                            t_start: s,
                            t_end: e,
                            blend: 0.15,
                            kind: SegmentKind::MoveTo {
                                from_xz,
                                to_xz,
                                facing_deg: *facing_deg,
                                ease: *ease,
                            },
                        });
                        cursor_t = e;
                    }
                }
            }

            compiled_actors.push(CompiledActor {
                name: a.name.clone(),
                origin,
                yaw_rad,
                scale,
                two_hand_right,
                two_hand_socket_local,
                grip_right_fist,
                grip_left_fist,
                look_at: a.look_at.clone(),
                rig,
                inv_binds: compute_inverse_binds(scale),
                segments,
            });
        }

        let mut shot_world_starts = Vec::with_capacity(ir.shots.len());
        let mut world_cursor = 0.0_f32;
        for s in &ir.shots {
            shot_world_starts.push(world_cursor);
            world_cursor += map_shot_time(&s.speed, 1.0, s.duration());
        }

        let walk_clip = if needs_walk_clip {
            Some(generate_builtin_clip("walk_forward"))
        } else {
            None
        };

        Ok(Self {
            ir,
            actors: compiled_actors,
            shot_world_starts,
            walk_clip,
        })
    }

    pub fn ir(&self) -> &StageIR {
        &self.ir
    }

    pub fn eval_actors_at(&self, world_t: f32) -> Vec<EvaluatedActor> {
        let mut dummy_palette = [Mat4::IDENTITY; MAX_SCENE_BONES];
        self.actors
            .iter()
            .map(|a| self.eval_single_actor(a, world_t, &mut dummy_palette))
            .collect()
    }

    pub fn eval_frame(&self, edit_t: f32, aspect: f32) -> FrameState {
        let (shot_idx, shot) = self
            .ir
            .shots
            .iter()
            .enumerate()
            .find(|(_, s)| edit_t >= s.t_start && edit_t < s.t_end)
            .unwrap_or_else(|| (self.ir.shots.len() - 1, self.ir.shots.last().unwrap()));

        let local_u = ((edit_t - shot.t_start) / shot.duration()).clamp(0.0, 1.0);
        let shot_base_world = self
            .shot_world_starts
            .get(shot_idx)
            .copied()
            .unwrap_or(shot.t_start);
        let world_t = shot_base_world + map_shot_time(&shot.speed, local_u, shot.duration());

        let mut bone_palette = [Mat4::IDENTITY; MAX_SCENE_BONES];
        let mut actors: Vec<EvaluatedActor> = self
            .actors
            .iter()
            .map(|a| self.eval_single_actor(a, world_t, &mut bone_palette))
            .collect();

        // Second pass: apply optional `look_at(target)` head gaze tracking onto native glTF rigs
        if self.actors.iter().any(|a| a.look_at.is_some()) {
            for (idx, a) in self.actors.iter().enumerate() {
                if let (Some(ref target_ref), ActorRigKind::NativeGltf(ref native)) =
                    (&a.look_at, &a.rig)
                {
                    let target_pt = match target_ref {
                        TargetRef::ActorAnchor { actor, anchor } => actors
                            .iter()
                            .find(|act| act.name == *actor)
                            .map(|act| act.anchor_pos(*anchor))
                            .unwrap_or(Vec3::new(0.0, 1.5, 0.0)),
                        TargetRef::Point(p) => *p,
                    };
                    apply_native_head_look_at(
                        native,
                        target_pt,
                        &mut bone_palette,
                        &mut actors[idx],
                    );
                }
            }
        }

        let lookup_anchor = |actor_name: &str, anchor: Anchor| -> Vec3 {
            actors
                .iter()
                .find(|a| a.name == actor_name)
                .map(|a| a.anchor_pos(anchor))
                .unwrap_or(Vec3::new(0.0, 1.2, 0.0))
        };
        let actor_height = |actor_name: &str| -> f32 {
            actors
                .iter()
                .find(|a| a.name == actor_name)
                .map(|a| a.height)
                .unwrap_or(1.75)
        };

        let camera = eval_shot_camera(
            shot,
            shot_idx,
            local_u,
            edit_t,
            aspect,
            lookup_anchor,
            actor_height,
        );

        let mut fade_factor = 1.0_f32;
        if shot.transition.fade_in > 1e-4 {
            fade_factor = fade_factor
                .min(((edit_t - shot.t_start) / shot.transition.fade_in).clamp(0.0, 1.0));
        }
        if shot.transition.fade_out > 1e-4 {
            fade_factor =
                fade_factor.min(((shot.t_end - edit_t) / shot.transition.fade_out).clamp(0.0, 1.0));
        }

        FrameState {
            actors,
            bone_palette,
            camera,
            shot_idx,
            fade_factor,
            world_t,
        }
    }

    fn eval_single_actor(
        &self,
        a: &CompiledActor,
        t: f32,
        palette: &mut [Mat4; MAX_SCENE_BONES],
    ) -> EvaluatedActor {
        match &a.rig {
            ActorRigKind::Procedural { bone_base } => {
                let eval = self.eval_procedural_actor(a, t);
                let end = (*bone_base + BONES_PER_ACTOR).min(MAX_SCENE_BONES - 1);
                let count = end.saturating_sub(*bone_base);
                palette[*bone_base..*bone_base + count].copy_from_slice(&eval.skin_mats[..count]);
                eval
            }
            ActorRigKind::NativeGltf(native) => self.eval_native_gltf_actor(a, native, t, palette),
        }
    }

    fn eval_native_gltf_actor(
        &self,
        a: &CompiledActor,
        native: &NativeGltfRig,
        t: f32,
        palette: &mut [Mat4; MAX_SCENE_BONES],
    ) -> EvaluatedActor {
        let jc = native.joint_count;
        let actor_xform = Mat4::from_scale_rotation_translation(
            Vec3::splat(native.mesh_scale),
            Quat::from_rotation_y(a.yaw_rad),
            a.origin,
        );

        // Find active segment and optional preceding segment for smooth SLERP crossfade
        let mut active_idx: Option<usize> = a.segments.len().checked_sub(1);
        for (i, seg) in a.segments.iter().enumerate() {
            if t <= seg.t_end {
                active_idx = Some(i);
                break;
            }
        }

        let mut world_mats = if let Some(idx) = active_idx {
            let seg = &a.segments[idx];
            let cur_mats =
                eval_native_segment_at(a, native, idx, t, actor_xform, self.walk_clip.as_ref());

            if idx > 0
                && seg.blend > 1e-4
                && (t - seg.t_start) >= 0.0
                && (t - seg.t_start) < seg.blend
            {
                let prev_seg = &a.segments[idx - 1];
                // Keep looping predecessors advancing naturally during crossfade instead of freezing momentum
                let prev_t = match &prev_seg.kind {
                    SegmentKind::NativeGltfClip { looped: true, .. }
                    | SegmentKind::Clip { looped: true, .. } => t,
                    _ => prev_seg.t_end,
                };
                let prev_mats = eval_native_segment_at(
                    a,
                    native,
                    idx - 1,
                    prev_t,
                    actor_xform,
                    self.walk_clip.as_ref(),
                );
                let alpha = smoothstep(0.0, seg.blend, t - seg.t_start);
                // Local-space TRS SLERP crossfade + FK (prevents limb stretching during large root turns!)
                let mut blended = vec![Mat4::IDENTITY; jc];
                for &j in &native.eval_order {
                    let prev_local = match native.parent[j] {
                        Some(p) => prev_mats[p].inverse() * prev_mats[j],
                        None => prev_mats[j],
                    };
                    let cur_local = match native.parent[j] {
                        Some(p) => cur_mats[p].inverse() * cur_mats[j],
                        None => cur_mats[j],
                    };
                    let (ps, pr, pt) = prev_local.to_scale_rotation_translation();
                    let (cs, cr, ct) = cur_local.to_scale_rotation_translation();
                    let local_m = Mat4::from_scale_rotation_translation(
                        ps.lerp(cs, alpha),
                        pr.slerp(cr, alpha).normalize(),
                        pt.lerp(ct, alpha),
                    );
                    blended[j] = match native.parent[j] {
                        Some(p) => blended[p] * local_m,
                        None => local_m,
                    };
                }
                // Prevent crossfade leg-arc dip from pushing feet below the lower of the two source clips
                let min_foot_y = |mats: &[Mat4]| -> f32 {
                    mats.iter()
                        .enumerate()
                        .filter(|(j, _)| {
                            matches!(native.mapped_humanoid[*j], Some(Bone::LFoot | Bone::RFoot))
                        })
                        .map(|(_, m)| m.w_axis.y)
                        .fold(f32::MAX, f32::min)
                };
                let floor_y = min_foot_y(&prev_mats).min(min_foot_y(&cur_mats));
                let blend_y = min_foot_y(&blended);
                if floor_y.is_finite() && blend_y.is_finite() && blend_y < floor_y {
                    let lift = floor_y - blend_y;
                    for m in &mut blended {
                        m.w_axis.y += lift;
                    }
                }
                blended
            } else {
                cur_mats
            }
        } else {
            eval_native_rest_pose(native, actor_xform)
        };

        if a.two_hand_right {
            apply_native_two_hand_ik(native, &mut world_mats, a.two_hand_socket_local);
        }

        // Write native skinning matrices directly into the GPU bone palette
        for (j, wm) in world_mats.iter().enumerate() {
            let slot = native.bone_base + j;
            if slot < MAX_SCENE_BONES - 1 {
                palette[slot] = *wm * native.inv_bind[j];
            }
        }

        let mut joint_pos = [a.origin + Vec3::new(0.0, 1.0, 0.0); BONES_PER_ACTOR];
        for (j, wm) in world_mats.iter().enumerate() {
            if let Some(hb) = native.mapped_humanoid[j] {
                joint_pos[hb as usize] = wm.w_axis.truncate();
            }
        }

        EvaluatedActor {
            name: a.name.clone(),
            world_mats: [Mat4::IDENTITY; BONES_PER_ACTOR],
            skin_mats: [Mat4::IDENTITY; BONES_PER_ACTOR],
            joint_pos,
            height: (native.hip_height * 1.9).clamp(1.2, 2.3) * native.mesh_scale,
        }
    }

    fn eval_procedural_actor(&self, a: &CompiledActor, t: f32) -> EvaluatedActor {
        let mut pose = Pose::identity(a.scale);
        let mut prev_pose: Option<Pose> = None;

        for seg in &a.segments {
            let cur = sample_segment(seg, t, a.scale, a.yaw_rad, self.walk_clip.as_ref());
            if t < seg.t_start {
                pose = prev_pose.unwrap_or(cur);
                break;
            }
            if t <= seg.t_end {
                if seg.blend > 1e-4 && (t - seg.t_start) < seg.blend {
                    if let Some(pp) = prev_pose {
                        let alpha = smoothstep(0.0, seg.blend, t - seg.t_start);
                        pose = pp.lerp(&cur, alpha);
                    } else {
                        pose = cur;
                    }
                } else {
                    pose = cur;
                }
                break;
            }
            prev_pose = Some(sample_segment(
                seg,
                seg.t_end,
                a.scale,
                a.yaw_rad,
                self.walk_clip.as_ref(),
            ));
            pose = prev_pose.unwrap();
        }

        let yaw_q = Quat::from_rotation_y(a.yaw_rad);
        pose.root_pos = a.origin + yaw_q * pose.root_pos;
        pose.rots[Bone::Pelvis as usize] = yaw_q * pose.rots[Bone::Pelvis as usize];

        let mut eval = eval_actor_fk(&a.name, &pose, a.scale, &a.inv_binds);

        if a.two_hand_right {
            let weapon_mat = eval.world_mats[Bone::WeaponR as usize];
            let grip_target = weapon_mat.transform_point3(Vec3::new(0.0, 0.0, 0.42 * a.scale));
            let sh_pos = eval.joint_pos[Bone::LUpperArm as usize];
            let el_pos = eval.joint_pos[Bone::LForearm as usize];
            let ha_pos = eval.joint_pos[Bone::LHand as usize];
            let pole = eval.joint_pos[Bone::Chest as usize] + Vec3::new(0.4, -0.3, -0.4);
            let (new_el, new_ha) =
                solve_two_bone_positions(sh_pos, el_pos, ha_pos, grip_target, pole);

            let parent_rot = Quat::from_mat4(&eval.world_mats[Bone::LShoulder as usize]);
            let delta_u = rotation_between(el_pos - sh_pos, new_el - sh_pos);
            pose.rots[Bone::LUpperArm as usize] =
                (parent_rot.inverse() * delta_u * parent_rot * pose.rots[Bone::LUpperArm as usize])
                    .normalize();

            let mid_eval = eval_actor_fk(&a.name, &pose, a.scale, &a.inv_binds);
            let ua_rot = Quat::from_mat4(&mid_eval.world_mats[Bone::LUpperArm as usize]);
            let delta_l = rotation_between(
                mid_eval.joint_pos[Bone::LHand as usize]
                    - mid_eval.joint_pos[Bone::LForearm as usize],
                new_ha - mid_eval.joint_pos[Bone::LForearm as usize],
            );
            pose.rots[Bone::LForearm as usize] =
                (ua_rot.inverse() * delta_l * ua_rot * pose.rots[Bone::LForearm as usize])
                    .normalize();

            eval = eval_actor_fk(&a.name, &pose, a.scale, &a.inv_binds);
        }

        eval
    }
}

fn sample_window_time(
    elapsed: f32,
    clip_in: f32,
    clip_out: Option<f32>,
    clip_dur: f32,
    looped: bool,
) -> f32 {
    let start = clip_in.clamp(0.0, clip_dur);
    let end = clip_out
        .unwrap_or(clip_dur)
        .clamp(start + 1e-4, clip_dur.max(start + 1e-4));
    let win = (end - start).max(1e-4);
    let off = if looped {
        elapsed.rem_euclid(win)
    } else {
        elapsed.clamp(0.0, win)
    };
    start + off
}

fn eval_native_rest_pose(native: &NativeGltfRig, actor_xform: Mat4) -> Vec<Mat4> {
    let mut world_mats = vec![Mat4::IDENTITY; native.joint_count];
    for &j in &native.eval_order {
        let local = Mat4::from_scale_rotation_translation(
            native.rest_s[j],
            native.rest_r[j],
            native.rest_t[j],
        );
        world_mats[j] = match native.parent[j] {
            Some(p) => world_mats[p] * local,
            None => actor_xform * local,
        };
    }
    world_mats
}

#[inline]
fn effective_finger_pose(
    native: &NativeGltfRig,
    j: usize,
    base_pose: HandPose,
    grip_right_fist: bool,
    grip_left_fist: bool,
) -> HandPose {
    if base_pose != HandPose::Relaxed {
        return base_pose;
    }
    match native.finger_side.get(j).copied().flatten() {
        Some(HandSide::Right) if grip_right_fist => HandPose::Fist,
        Some(HandSide::Left) if grip_left_fist => HandPose::Fist,
        _ => HandPose::Relaxed,
    }
}

#[allow(clippy::too_many_arguments)]
fn eval_native_retargeted_clip(
    native: &NativeGltfRig,
    clip: &MotionClip,
    sample_t: f32,
    looped: bool,
    root: RootMode,
    base_xz: Vec3,
    origin: Vec3,
    yaw_rad: f32,
    actor_xform: Mat4,
    hand_pose: HandPose,
    grip_right_fist: bool,
    grip_left_fist: bool,
) -> Vec<Mat4> {
    let jc = native.joint_count;
    let s = native.mesh_scale;
    let mut world_mats = vec![Mat4::IDENTITY; jc];
    let pose = clip.sample(sample_t, looped);
    let deltas = clip
        .sample_world_deltas(sample_t, looped)
        .unwrap_or([Quat::IDENTITY; BONES_PER_ACTOR]);
    let hip_scale = native.hip_height / clip.normalized_hip_y.max(0.5);
    let mut root_pos = pose.root_pos * hip_scale * s;
    match root {
        RootMode::KeepXz => {
            root_pos.x += base_xz.x;
            root_pos.z += base_xz.z;
        }
        RootMode::InPlace => {
            root_pos.x = 0.0;
            root_pos.z = 0.0;
        }
        RootMode::Reset => {}
    }
    let yaw_q = Quat::from_rotation_y(yaw_rad);
    let target_hip_world = origin + yaw_q * root_pos;

    for &j in &native.eval_order {
        if j == native.hip_joint {
            let wrot =
                (yaw_q * deltas[Bone::Pelvis as usize] * native.rest_world_rot[j]).normalize();
            world_mats[j] =
                Mat4::from_scale_rotation_translation(Vec3::splat(s), wrot, target_hip_world);
        } else if let Some(hbone) = native.mapped_humanoid[j] {
            let p_mat = native.parent[j]
                .map(|p| world_mats[p])
                .unwrap_or(actor_xform);
            let pos = p_mat.transform_point3(native.rest_t[j]);
            let wrot = (yaw_q * deltas[hbone as usize] * native.rest_world_rot[j]).normalize();
            world_mats[j] = Mat4::from_scale_rotation_translation(Vec3::splat(s), wrot, pos);
        } else {
            let eff_pose =
                effective_finger_pose(native, j, hand_pose, grip_right_fist, grip_left_fist);
            let posed_r = (native.rest_r[j] * native.finger_pose_rot(j, eff_pose)).normalize();
            let local_posed =
                Mat4::from_scale_rotation_translation(native.rest_s[j], posed_r, native.rest_t[j]);
            world_mats[j] = match native.parent[j] {
                Some(p) => world_mats[p] * local_posed,
                None => actor_xform * local_posed,
            };
        }
    }

    let desired_lift = origin.y + (pose.root_pos.y - clip.normalized_hip_y).max(0.0) * s;
    let mut min_sole_y = f32::MAX;
    for (j, wm) in world_mats.iter().enumerate() {
        if matches!(native.mapped_humanoid[j], Some(Bone::LFoot | Bone::RFoot)) {
            let sole_y = wm.w_axis.y - 0.104 * s;
            min_sole_y = min_sole_y.min(sole_y);
        }
    }
    if min_sole_y.is_finite() {
        let shift_y = desired_lift - min_sole_y;
        for m in &mut world_mats {
            m.w_axis.y += shift_y;
        }
    }
    world_mats
}

/// Precompute 30fps planted-foot anchor intervals for a retargeted clip so standing feet
/// stay nailed to the studio floor via analytic 2-bone leg IK without sliding ("foot locking").
#[allow(clippy::too_many_arguments)]
fn precompute_foot_locks(
    native: &NativeGltfRig,
    clip: &MotionClip,
    dur: f32,
    speed: f32,
    root: RootMode,
    looped: bool,
    clip_in: f32,
    clip_out: Option<f32>,
    base_xz: Vec3,
    origin: Vec3,
    yaw_rad: f32,
    actor_xform: Mat4,
) -> FootLockTrack {
    let fps = 30.0_f32;
    let n = (dur * fps).ceil().max(2.0) as usize + 1;
    let l_foot_j = native
        .mapped_humanoid
        .iter()
        .position(|b| *b == Some(Bone::LFoot));
    let r_foot_j = native
        .mapped_humanoid
        .iter()
        .position(|b| *b == Some(Bone::RFoot));
    let (Some(lf_j), Some(rf_j)) = (l_foot_j, r_foot_j) else {
        return FootLockTrack {
            fps,
            samples: Vec::new(),
        };
    };

    let mut l_pos = Vec::with_capacity(n);
    let mut r_pos = Vec::with_capacity(n);
    for f in 0..n {
        let local_t = f as f32 / fps;
        let sample_t =
            sample_window_time(local_t * speed, clip_in, clip_out, clip.duration(), looped);
        let wm = eval_native_retargeted_clip(
            native,
            clip,
            sample_t,
            looped,
            root,
            base_xz,
            origin,
            yaw_rad,
            actor_xform,
            HandPose::Relaxed,
            false,
            false,
        );
        l_pos.push(wm[lf_j].w_axis.truncate());
        r_pos.push(wm[rf_j].w_axis.truncate());
    }

    let floor_ankle_y = 0.104 * native.mesh_scale;
    let ground_thresh = floor_ankle_y + 0.036 * native.mesh_scale;
    let max_speed = 0.42_f32;

    let build_side = |positions: &[Vec3]| -> (Vec<Vec3>, Vec<f32>) {
        let mut planted = vec![false; n];
        for i in 0..n {
            let p_prev = positions[i.saturating_sub(1)];
            let p_next = positions[(i + 1).min(n - 1)];
            let dt = if i == 0 || i == n - 1 {
                1.0 / fps
            } else {
                2.0 / fps
            };
            let v_xz = (p_next.x - p_prev.x).hypot(p_next.z - p_prev.z) / dt;
            if positions[i].y <= ground_thresh && v_xz <= max_speed {
                planted[i] = true;
            }
        }
        let mut targets = positions.to_vec();
        let mut weights = vec![0.0_f32; n];
        let mut i = 0usize;
        while i < n {
            if !planted[i] {
                i += 1;
                continue;
            }
            let start = i;
            while i < n && planted[i] {
                i += 1;
            }
            let end = i - 1;
            let len = end - start + 1;
            if len < 3 {
                continue;
            }
            let mut sum_x = 0.0_f32;
            let mut sum_z = 0.0_f32;
            for p in &positions[start..=end] {
                sum_x += p.x;
                sum_z += p.z;
            }
            let anchor = Vec3::new(sum_x / len as f32, floor_ankle_y, sum_z / len as f32);
            let ramp = (len / 2).clamp(1, 4);
            for k in start..=end {
                let d_edge = (k - start).min(end - k) + 1;
                let w = smoothstep(0.0, ramp as f32, d_edge as f32);
                targets[k] = anchor;
                weights[k] = w;
            }
        }
        (targets, weights)
    };

    let (lt, lw) = build_side(&l_pos);
    let (rt, rw) = build_side(&r_pos);
    let samples = (0..n)
        .map(|i| FootLockSample {
            l_target: lt[i],
            l_weight: lw[i],
            r_target: rt[i],
            r_weight: rw[i],
        })
        .collect();
    FootLockTrack { fps, samples }
}

/// Apply analytic 2-bone leg IK to lock planted feet smoothly onto their studio-floor anchors.
fn apply_native_foot_ik(native: &NativeGltfRig, world_mats: &mut [Mat4], lock: &FootLockSample) {
    let find = |b: Bone| native.mapped_humanoid.iter().position(|x| *x == Some(b));
    let hip_fwd = {
        let (_, r, _) = world_mats[native.hip_joint].to_scale_rotation_translation();
        let f = r * native.rest_world_rot[native.hip_joint].inverse() * Vec3::Z;
        Vec3::new(f.x, 0.0, f.z).normalize_or_zero()
    };

    let rotate_about = |m: Mat4, pivot: Vec3, q: Quat| -> Mat4 {
        let (s, r, t) = m.to_scale_rotation_translation();
        let nt = pivot + q * (t - pivot);
        Mat4::from_scale_rotation_translation(s, (q * r).normalize(), nt)
    };

    for (th_b, sh_b, ft_b, target, w) in [
        (
            Bone::LThigh,
            Bone::LShin,
            Bone::LFoot,
            lock.l_target,
            lock.l_weight,
        ),
        (
            Bone::RThigh,
            Bone::RShin,
            Bone::RFoot,
            lock.r_target,
            lock.r_weight,
        ),
    ] {
        if w <= 0.01 {
            continue;
        }
        let (Some(th), Some(sh), Some(ft)) = (find(th_b), find(sh_b), find(ft_b)) else {
            continue;
        };
        let th_pos = world_mats[th].w_axis.truncate();
        let sh_pos = world_mats[sh].w_axis.truncate();
        let ft_pos = world_mats[ft].w_axis.truncate();
        let raw_err = (target - ft_pos).length();
        let err_fade = 1.0 - smoothstep(0.24, 0.42, raw_err);
        let eff_w = w * err_fade;
        if eff_w <= 0.01 {
            continue;
        }
        let desired_ft = ft_pos.lerp(target, eff_w);
        let err = (desired_ft - ft_pos).length();
        if err < 1e-4 {
            continue;
        }

        let mut foot_children: Vec<(usize, Mat4)> = Vec::new();
        for &j in &native.eval_order {
            if let Some(p) = native.parent[j] {
                if p == ft || foot_children.iter().any(|(cj, _)| *cj == p) {
                    foot_children.push((j, world_mats[p].inverse() * world_mats[j]));
                }
            }
        }

        let mid = (th_pos + ft_pos) * 0.5;
        let cur_bend = (sh_pos - mid).normalize_or_zero();
        let pole = sh_pos + cur_bend * 0.25 + hip_fwd * 0.35;

        let (new_sh, new_ft) = solve_two_bone_positions(th_pos, sh_pos, ft_pos, desired_ft, pole);
        let delta_u = rotation_between(sh_pos - th_pos, new_sh - th_pos);
        world_mats[th] = rotate_about(world_mats[th], th_pos, delta_u);
        world_mats[sh] = rotate_about(world_mats[sh], th_pos, delta_u);
        world_mats[ft] = rotate_about(world_mats[ft], th_pos, delta_u);

        let mid_sh = world_mats[sh].w_axis.truncate();
        let mid_ft = world_mats[ft].w_axis.truncate();
        let delta_l = rotation_between(mid_ft - mid_sh, new_ft - mid_sh);
        world_mats[sh] = rotate_about(world_mats[sh], mid_sh, delta_l);
        world_mats[ft] = rotate_about(world_mats[ft], mid_sh, delta_l);

        for (j, local_m) in foot_children {
            if let Some(p) = native.parent[j] {
                world_mats[j] = world_mats[p] * local_m;
            }
        }
    }
}

fn eval_native_segment_at(
    a: &CompiledActor,
    native: &NativeGltfRig,
    seg_idx: usize,
    t: f32,
    actor_xform: Mat4,
    walk_clip: Option<&MotionClip>,
) -> Vec<Mat4> {
    let seg = &a.segments[seg_idx];
    let local_t = (t - seg.t_start).max(0.0);

    match &seg.kind {
        SegmentKind::NativeGltfClip {
            clip,
            speed,
            root,
            looped,
            clip_in,
            clip_out,
            base_xz,
            mirror,
            hand_pose,
        } => {
            let sample_t = sample_window_time(
                local_t * *speed,
                *clip_in,
                *clip_out,
                clip.duration,
                *looped,
            );
            // Evaluate character-local pose first so root=in_place and mirror=true are exact regardless of yaw/bone roll
            let mut local_world = vec![Mat4::IDENTITY; native.joint_count];
            for &j in &native.eval_order {
                let (tr, mut rt, sc) = clip.sample_joint(
                    j,
                    sample_t,
                    native.rest_t[j],
                    native.rest_r[j],
                    native.rest_s[j],
                );
                // When mirroring, apply finger poses AFTER mirroring so a weapon-hand fist never leaks to the opposite hand
                if !*mirror {
                    let eff_pose = effective_finger_pose(
                        native,
                        j,
                        *hand_pose,
                        a.grip_right_fist,
                        a.grip_left_fist,
                    );
                    if eff_pose != HandPose::Relaxed && native.is_finger[j] {
                        rt = (native.rest_r[j] * native.finger_pose_rot(j, eff_pose)).normalize();
                    }
                }
                let tr_use = if j == 0 || j == native.hip_joint {
                    tr
                } else {
                    native.rest_t[j]
                };
                let local = Mat4::from_scale_rotation_translation(sc, rt, tr_use);
                local_world[j] = match native.parent[j] {
                    Some(p) => local_world[p] * local,
                    None => local,
                };
            }

            // Clamp horizontal XZ drift in character Y-up space (never touching vertical hip height!)
            if *root == RootMode::InPlace {
                let hip_p = local_world[native.hip_joint].w_axis.truncate();
                for m in &mut local_world {
                    m.w_axis.x -= hip_p.x;
                    m.w_axis.z -= hip_p.z;
                }
            }

            if *mirror {
                // Exact axis-agnostic YZ-plane reflection in character space:
                // mirror_x(q) = (q.x, -q.y, -q.z, q.w) applied to world-space delta of mirror partner `m`.
                let mut raw_wrot = vec![Quat::IDENTITY; native.joint_count];
                for j in 0..native.joint_count {
                    let (_, r, _) = local_world[j].to_scale_rotation_translation();
                    raw_wrot[j] = r.normalize();
                }
                let mirror_quat_x = |q: Quat| Quat::from_xyzw(q.x, -q.y, -q.z, q.w).normalize();
                let mut mir_local = vec![Mat4::IDENTITY; native.joint_count];
                for &j in &native.eval_order {
                    let m = native.mirror_map[j];
                    let delta_m = (raw_wrot[m] * native.rest_world_rot[m].inverse()).normalize();
                    let wrot = (mirror_quat_x(delta_m) * native.rest_world_rot[j]).normalize();
                    let pos = if let Some(p) = native.parent[j] {
                        if j == native.hip_joint {
                            let mp = local_world[m].w_axis.truncate();
                            Vec3::new(-mp.x, mp.y, mp.z)
                        } else {
                            mir_local[p].transform_point3(native.rest_t[j])
                        }
                    } else {
                        let mp = local_world[m].w_axis.truncate();
                        Vec3::new(-mp.x, mp.y, mp.z)
                    };
                    let mut final_wrot = wrot;
                    let eff_pose = effective_finger_pose(
                        native,
                        j,
                        *hand_pose,
                        a.grip_right_fist,
                        a.grip_left_fist,
                    );
                    if eff_pose != HandPose::Relaxed && native.is_finger[j] {
                        if let Some(p) = native.parent[j] {
                            let (_, pr, _) = mir_local[p].to_scale_rotation_translation();
                            final_wrot =
                                (pr * native.rest_r[j] * native.finger_pose_rot(j, eff_pose))
                                    .normalize();
                        }
                    }
                    mir_local[j] =
                        Mat4::from_scale_rotation_translation(native.rest_s[j], final_wrot, pos);
                }
                local_world = mir_local;
            }

            let base_shift = if *root == RootMode::KeepXz {
                Quat::from_rotation_y(a.yaw_rad) * *base_xz
            } else {
                Vec3::ZERO
            };
            let mut world_mats = vec![Mat4::IDENTITY; native.joint_count];
            for j in 0..native.joint_count {
                let mut m = actor_xform * local_world[j];
                m.w_axis.x += base_shift.x;
                m.w_axis.z += base_shift.z;
                world_mats[j] = m;
            }
            world_mats
        }
        SegmentKind::Clip {
            clip,
            speed,
            root,
            looped,
            clip_in,
            clip_out,
            base_xz,
            hand_pose,
            foot_locks,
        } => {
            let sample_t = sample_window_time(
                local_t * *speed,
                *clip_in,
                *clip_out,
                clip.duration(),
                *looped,
            );
            let mut wm = eval_native_retargeted_clip(
                native,
                clip,
                sample_t,
                *looped,
                *root,
                *base_xz,
                a.origin,
                a.yaw_rad,
                actor_xform,
                *hand_pose,
                a.grip_right_fist,
                a.grip_left_fist,
            );
            if let Some(ref fl) = foot_locks {
                let lock = fl.sample(local_t);
                apply_native_foot_ik(native, &mut wm, &lock);
            }
            wm
        }
        SegmentKind::Hold { .. } => {
            // Preserve the final pose of the nearest preceding non-Hold segment instead of snapping to T-pose!
            for prev_idx in (0..seg_idx).rev() {
                if !matches!(a.segments[prev_idx].kind, SegmentKind::Hold { .. }) {
                    let prev_end = a.segments[prev_idx].t_end;
                    return eval_native_segment_at(
                        a,
                        native,
                        prev_idx,
                        prev_end,
                        actor_xform,
                        walk_clip,
                    );
                }
            }
            eval_native_rest_pose(native, actor_xform)
        }
        SegmentKind::MoveTo {
            from_xz,
            to_xz,
            facing_deg,
            ease,
        } => {
            let dur = (seg.t_end - seg.t_start).max(1e-4);
            let u = ease.apply((local_t / dur).clamp(0.0, 1.0));
            let cur_xz = from_xz.lerp(*to_xz, u);
            let base_rot = Quat::from_rotation_y(a.yaw_rad);
            let move_origin = a.origin + base_rot * cur_xz;
            let move_yaw = if let Some(deg) = facing_deg {
                deg.to_radians()
            } else {
                let delta_w = base_rot * (*to_xz - *from_xz);
                if delta_w.x.hypot(delta_w.z) > 1e-3 {
                    delta_w.x.atan2(delta_w.z)
                } else {
                    a.yaw_rad
                }
            };
            let move_xform = Mat4::from_scale_rotation_translation(
                Vec3::splat(native.mesh_scale),
                Quat::from_rotation_y(move_yaw),
                move_origin,
            );
            if let Some(gwalk) = native.embedded_clips.get("Walk_Loop") {
                let mut world_mats = vec![Mat4::IDENTITY; native.joint_count];
                let sample_t = sample_window_time(local_t, 0.0, None, gwalk.duration, true);
                for &j in &native.eval_order {
                    let (tr, mut rt, sc) = gwalk.sample_joint(
                        j,
                        sample_t,
                        native.rest_t[j],
                        native.rest_r[j],
                        native.rest_s[j],
                    );
                    let eff_pose = effective_finger_pose(
                        native,
                        j,
                        HandPose::Relaxed,
                        a.grip_right_fist,
                        a.grip_left_fist,
                    );
                    if eff_pose != HandPose::Relaxed && native.is_finger[j] {
                        rt = (native.rest_r[j] * native.finger_pose_rot(j, eff_pose)).normalize();
                    }
                    let local = Mat4::from_scale_rotation_translation(sc, rt, tr);
                    world_mats[j] = match native.parent[j] {
                        Some(p) => world_mats[p] * local,
                        None => move_xform * local,
                    };
                }
                world_mats
            } else if let Some(wc) = walk_clip {
                eval_native_retargeted_clip(
                    native,
                    wc,
                    local_t,
                    true,
                    RootMode::InPlace,
                    Vec3::ZERO,
                    move_origin,
                    move_yaw,
                    move_xform,
                    HandPose::Relaxed,
                    a.grip_right_fist,
                    a.grip_left_fist,
                )
            } else {
                eval_native_rest_pose(native, move_xform)
            }
        }
    }
}

/// Analytic 2-bone IK + dual-wrist alignment for 53-bone native glTF actors with
/// `equip(..., hand=right, grip=two_hand)`.
///
/// Aims the right fist cleanly along the spear shaft toward a reachable front-hand grip point,
/// then solves left-arm 2-bone IK so the left palm cradles the shaft directly in front of the
/// right fist (authentic overhand/underhand yin-yang spear grip) with zero torso penetration.
fn apply_native_two_hand_ik(native: &NativeGltfRig, world_mats: &mut [Mat4], socket_local: Mat4) {
    let find = |b: Bone| native.mapped_humanoid.iter().position(|x| *x == Some(b));
    let (Some(r_ua), Some(r_fa), Some(r_ha), Some(l_ua), Some(l_fa), Some(l_ha)) = (
        find(Bone::RUpperArm),
        find(Bone::RForearm),
        find(Bone::RHand),
        find(Bone::LUpperArm),
        find(Bone::LForearm),
        find(Bone::LHand),
    ) else {
        return;
    };
    let s = native.mesh_scale.max(0.1);
    let chest_pos = find(Bone::Chest)
        .map(|j| world_mats[j].w_axis.truncate())
        .unwrap_or(world_mats[native.hip_joint].w_axis.truncate() + Vec3::Y * 0.35 * s);
    let r_sh = world_mats[r_ua].w_axis.truncate();
    let l_sh = world_mats[l_ua].w_axis.truncate();
    let l_el = world_mats[l_fa].w_axis.truncate();
    let l_wr = world_mats[l_ha].w_axis.truncate();
    let arm_reach = ((l_el - l_sh).length() + (l_wr - l_el).length()).max(0.35 * s);

    // Character-local orthonormal reference vectors (invariant under 360-degree spins!)
    let (_, hip_rot, _) = world_mats[native.hip_joint].to_scale_rotation_translation();
    let hip_fwd =
        (hip_rot * native.rest_world_rot[native.hip_joint].inverse() * Vec3::Z).normalize_or_zero();
    let left_out = (l_sh - r_sh).normalize_or_zero();

    // Closed-fist palm centers in RHand / LHand local space
    let palm_local_r = socket_local.w_axis.truncate();
    let palm_local_l = Vec3::new(-palm_local_r.x, palm_local_r.y, palm_local_r.z);
    let r_grip = world_mats[r_ha].transform_point3(palm_local_r);
    let l_palm_anim = world_mats[l_ha].transform_point3(palm_local_l);

    // Choose organic two-hand shaft span [0.40..0.52]m anchored at r_grip
    let anim_span = (l_palm_anim - r_grip).length();
    let grip_span = anim_span.clamp(0.40 * s, 0.52 * s);
    let mut dir = if anim_span > 0.08 * s {
        (l_palm_anim - r_grip) / anim_span
    } else {
        (hip_fwd * 0.80 + left_out * 0.50 + Vec3::Y * 0.25).normalize_or_zero()
    };
    let mut l_grip = r_grip + dir * grip_span;

    // Keep front grip in front of the torso plane (never cutting through chest/ribs)
    let fwd_depth = (l_grip - chest_pos).dot(hip_fwd);
    if fwd_depth < 0.16 * s {
        l_grip += hip_fwd * (0.16 * s - fwd_depth);
        dir = (l_grip - r_grip).normalize_or_zero();
        l_grip = r_grip + dir * grip_span;
    }

    // Guarantee exact reachability via 2-sphere intersection between (r_grip, grip_span) and (l_sh, max_l_dist)
    let max_l_dist = arm_reach * 0.88;
    if (l_grip - l_sh).length() > max_l_dist {
        let d_vec = l_sh - r_grip;
        let d = d_vec.length();
        if d > 1e-4 && d < grip_span + max_l_dist - 0.01 * s {
            let d_hat = d_vec / d;
            let a = (grip_span * grip_span - max_l_dist * max_l_dist + d * d) / (2.0 * d);
            let h = (grip_span * grip_span - a * a).max(0.0).sqrt();
            let center = r_grip + d_hat * a;
            let mut perp = (l_grip - center) - d_hat * (l_grip - center).dot(d_hat);
            if perp.length_squared() < 1e-6 {
                perp = hip_fwd - d_hat * hip_fwd.dot(d_hat);
            }
            l_grip = center + perp.normalize_or_zero() * h;
        } else if d > 1e-4 {
            l_grip = r_grip + (d_vec / d) * grip_span;
        }
    }
    let shaft_dir = (l_grip - r_grip).normalize_or_zero();
    if shaft_dir.length_squared() < 0.5 {
        return;
    }

    let collect_descendants = |root_j: usize, mats: &[Mat4]| -> Vec<(usize, Mat4)> {
        let mut out: Vec<(usize, Mat4)> = Vec::new();
        for &j in &native.eval_order {
            if let Some(p) = native.parent[j] {
                if p == root_j || out.iter().any(|(cj, _)| *cj == p) {
                    out.push((j, mats[p].inverse() * mats[j]));
                }
            }
        }
        out
    };

    // Build orthonormal hand rotation with local +Z = `z_axis` (shaft) and local +Y aligned cleanly
    // with `forearm_dir` (wrist -> knuckles) so neither wrist twists backward.
    let build_hand_rot = |z_axis: Vec3, forearm_dir: Vec3, y_fallback: Vec3| -> Quat {
        let mut y_proj = forearm_dir - z_axis * forearm_dir.dot(z_axis);
        if y_proj.length() < 0.25 {
            let fb = y_fallback - z_axis * y_fallback.dot(z_axis);
            y_proj = (y_proj + fb * 0.5).normalize_or_zero();
        }
        let y_axis = if y_proj.length_squared() > 1e-6 {
            y_proj.normalize()
        } else {
            let any = if z_axis.y.abs() < 0.9 {
                Vec3::Y
            } else {
                Vec3::X
            };
            z_axis.cross(any).normalize()
        };
        let x_axis = y_axis.cross(z_axis).normalize();
        Quat::from_mat3(&Mat3::from_cols(x_axis, y_axis, z_axis)).normalize()
    };

    // --- Step A: Aim Right Hand (RHand) cleanly along `shaft_dir` ---
    let r_finger_locals = collect_descendants(r_ha, world_mats);
    let r_wr = world_mats[r_ha].w_axis.truncate();
    let r_el = world_mats[r_fa].w_axis.truncate();
    let r_forearm_dir = (r_wr - r_el).normalize_or_zero();
    let r_y_fallback = (hip_fwd * 0.65 + left_out * 0.45 - Vec3::Y * 0.35).normalize_or_zero();
    let r_hand_rot = build_hand_rot(shaft_dir, r_forearm_dir, r_y_fallback);
    world_mats[r_ha] = Mat4::from_scale_rotation_translation(Vec3::splat(s), r_hand_rot, r_wr);
    for (j, local_m) in r_finger_locals {
        if let Some(p) = native.parent[j] {
            world_mats[j] = world_mats[p] * local_m;
        }
    }

    // Recompute exact world-space spear transform & exact front grip point on the shaft
    let weapon_world =
        world_mats[r_ha] * native.inv_bind[r_ha] * native.rest_world[r_ha] * socket_local;
    let l_grip_exact = weapon_world.transform_point3(Vec3::new(0.0, 0.0, grip_span / s));
    let exact_shaft_dir = weapon_world.z_axis.truncate().normalize_or_zero();

    // --- Step B: Solve Left Arm 2-bone IK so Left Palm Center lands directly on `l_grip_exact` ---
    let l_finger_locals = collect_descendants(l_ha, world_mats);
    let l_y_fallback = (hip_fwd * 0.65 - left_out * 0.50 - Vec3::Y * 0.30).normalize_or_zero();
    let mut l_forearm_dir = (l_wr - l_el).normalize_or_zero();
    let mut l_hand_rot = build_hand_rot(exact_shaft_dir, l_forearm_dir, l_y_fallback);

    let mut pole = l_sh + left_out * 0.65 - Vec3::Y * 0.55 - hip_fwd * 0.25;
    let mut new_el = l_el;
    let mut new_wr = l_wr;
    for _ in 0..2 {
        let palm_off_w = (l_hand_rot * palm_local_l) * s;
        let desired_l_wrist = l_grip_exact - palm_off_w;
        let (el_try, wr_try) = solve_two_bone_positions(l_sh, l_el, l_wr, desired_l_wrist, pole);
        if (el_try - chest_pos).length() < 0.25 * s {
            let away = (l_sh - chest_pos).normalize_or_zero();
            pole = l_sh + (left_out + away).normalize_or_zero() * 0.95 - Vec3::Y * 0.30;
            let solved = solve_two_bone_positions(l_sh, l_el, l_wr, desired_l_wrist, pole);
            new_el = solved.0;
            new_wr = solved.1;
        } else {
            new_el = el_try;
            new_wr = wr_try;
        }
        l_forearm_dir = (new_wr - new_el).normalize_or_zero();
        l_hand_rot = build_hand_rot(exact_shaft_dir, l_forearm_dir, l_y_fallback);
    }

    let rotate_about = |m: Mat4, pivot: Vec3, q: Quat| -> Mat4 {
        let (sc, r, t) = m.to_scale_rotation_translation();
        let nt = pivot + q * (t - pivot);
        Mat4::from_scale_rotation_translation(sc, (q * r).normalize(), nt)
    };

    let delta_u = rotation_between(l_el - l_sh, new_el - l_sh);
    world_mats[l_ua] = rotate_about(world_mats[l_ua], l_sh, delta_u);
    world_mats[l_fa] = rotate_about(world_mats[l_fa], l_sh, delta_u);
    world_mats[l_ha] = rotate_about(world_mats[l_ha], l_sh, delta_u);

    let mid_el = world_mats[l_fa].w_axis.truncate();
    let mid_wr = world_mats[l_ha].w_axis.truncate();
    let delta_l = rotation_between(mid_wr - mid_el, new_wr - mid_el);
    world_mats[l_fa] = rotate_about(world_mats[l_fa], mid_el, delta_l);
    world_mats[l_ha] = Mat4::from_scale_rotation_translation(Vec3::splat(s), l_hand_rot, new_wr);

    // Re-attach all curled left-hand finger joints cleanly onto the solved left hand
    for (j, local_m) in l_finger_locals {
        if let Some(p) = native.parent[j] {
            world_mats[j] = world_mats[p] * local_m;
        }
    }
}

/// Gently distribute gaze across Neck (35%) and Head (65%) clamped to natural anatomical limits (±48°).
fn apply_native_head_look_at(
    native: &NativeGltfRig,
    target_pt: Vec3,
    palette: &mut [Mat4; MAX_SCENE_BONES],
    eval: &mut EvaluatedActor,
) {
    let find = |b: Bone| native.mapped_humanoid.iter().position(|x| *x == Some(b));
    let Some(head_j) = find(Bone::Head) else {
        return;
    };
    let head_slot = native.bone_base + head_j;
    if head_slot >= MAX_SCENE_BONES - 1 {
        return;
    }
    let head_world = palette[head_slot] * native.inv_bind[head_j].inverse();
    let (h_sc, h_wr, h_pos) = head_world.to_scale_rotation_translation();
    let to_tgt = (target_pt - h_pos).normalize_or_zero();
    if to_tgt.length_squared() < 1e-4 {
        return;
    }
    let cur_fwd = (h_wr * native.rest_world_rot[head_j].inverse() * Vec3::Z).normalize_or_zero();
    if cur_fwd.length_squared() < 1e-4 {
        return;
    }
    let full_delta = Quat::from_rotation_arc(cur_fwd, to_tgt);
    let (axis, angle) = full_delta.to_axis_angle();
    let clamped_angle = angle.clamp(-48.0_f32.to_radians(), 48.0_f32.to_radians()) * 0.75;

    let mut head_pos_after = h_pos;
    let mut head_rot_after = h_wr;
    if let Some(neck_j) = find(Bone::Neck) {
        let neck_slot = native.bone_base + neck_j;
        if neck_slot < MAX_SCENE_BONES - 1 {
            let neck_world = palette[neck_slot] * native.inv_bind[neck_j].inverse();
            let (n_sc, n_wr, n_pos) = neck_world.to_scale_rotation_translation();
            let q_neck = Quat::from_axis_angle(axis, clamped_angle * 0.35);
            let new_neck =
                Mat4::from_scale_rotation_translation(n_sc, (q_neck * n_wr).normalize(), n_pos);
            palette[neck_slot] = new_neck * native.inv_bind[neck_j];
            head_pos_after = n_pos + q_neck * (h_pos - n_pos);
            head_rot_after = (q_neck * h_wr).normalize();
        }
    }
    let q_head = Quat::from_axis_angle(axis, clamped_angle * 0.65);
    let new_head = Mat4::from_scale_rotation_translation(
        h_sc,
        (q_head * head_rot_after).normalize(),
        head_pos_after,
    );
    palette[head_slot] = new_head * native.inv_bind[head_j];
    eval.joint_pos[Bone::Head as usize] = head_pos_after;
}

fn sample_segment(
    seg: &CompiledSegment,
    t: f32,
    scale: f32,
    actor_yaw_rad: f32,
    walk_clip: Option<&MotionClip>,
) -> Pose {
    let local_t = (t - seg.t_start).max(0.0);
    let dur = (seg.t_end - seg.t_start).max(1e-4);
    match &seg.kind {
        SegmentKind::Clip {
            clip,
            speed,
            root,
            looped,
            clip_in,
            clip_out,
            base_xz,
            ..
        } => {
            let sample_t = sample_window_time(
                local_t * *speed,
                *clip_in,
                *clip_out,
                clip.duration(),
                *looped,
            );
            let mut p = clip.sample(sample_t, *looped);
            p.root_pos *= scale;
            match root {
                RootMode::KeepXz => {
                    p.root_pos.x += base_xz.x;
                    p.root_pos.z += base_xz.z;
                }
                RootMode::InPlace => {
                    p.root_pos.x = 0.0;
                    p.root_pos.z = 0.0;
                }
                RootMode::Reset => {}
            }
            p
        }
        SegmentKind::NativeGltfClip { .. } => Pose::identity(scale),
        SegmentKind::Hold { pose } => **pose,
        SegmentKind::MoveTo {
            from_xz,
            to_xz,
            facing_deg,
            ease,
        } => {
            let u = ease.apply((local_t / dur).clamp(0.0, 1.0));
            let mut p = walk_clip
                .map(|w| w.sample(local_t, true))
                .unwrap_or_else(|| Pose::identity(1.0));
            let pos = from_xz.lerp(*to_xz, u);
            p.root_pos = Vec3::new(pos.x, p.root_pos.y * scale, pos.z);
            let rel_yaw = if let Some(deg) = facing_deg {
                deg.to_radians() - actor_yaw_rad
            } else {
                let d = *to_xz - *from_xz;
                if d.x.hypot(d.z) > 1e-3 {
                    d.x.atan2(d.z)
                } else {
                    0.0
                }
            };
            if rel_yaw.abs() > 1e-4 {
                p.rots[Bone::Pelvis as usize] =
                    (Quat::from_rotation_y(rel_yaw) * p.rots[Bone::Pelvis as usize]).normalize();
            }
            p
        }
    }
}
