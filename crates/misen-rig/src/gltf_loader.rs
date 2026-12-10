use crate::skeleton::{
    compute_bind_world, map_bone_name, Bone, BONES_PER_ACTOR, MAX_SCENE_BONES, STAGE_ROOT_BONE,
};
use bytemuck::{Pod, Zeroable};
use glam::{EulerRot, Mat4, Quat, Vec3};
use misen_core::{
    ActorSpec, AssetKind, AssetRegistry, HandPose, HandSide, MisenError, PropSpec, PropTintMode,
    ResolvedAsset, StageKind, StageSpec,
};
use std::collections::HashMap;
use std::f32::consts::PI;
use std::path::Path;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct SkinnedVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 3],
    pub joints: [u32; 4],
    pub weights: [f32; 4],
    pub mat_id: u32,
    pub _pad: [u32; 3],
}

pub struct SceneMesh {
    pub vertices: Vec<SkinnedVertex>,
    pub indices: Vec<u32>,
}

#[derive(Debug, Clone)]
pub struct JointTrack {
    pub t_times: Vec<f32>,
    pub t_vals: Vec<Vec3>,
    pub r_times: Vec<f32>,
    pub r_vals: Vec<Quat>,
    pub s_times: Vec<f32>,
    pub s_vals: Vec<Vec3>,
}

#[derive(Debug, Clone)]
pub struct GltfClip {
    pub name: String,
    pub duration: f32,
    /// Indexed by skin joint index (0..joint_count)
    pub tracks: Vec<JointTrack>,
}

impl GltfClip {
    pub fn sample_joint(
        &self,
        j: usize,
        t: f32,
        rest_t: Vec3,
        rest_r: Quat,
        rest_s: Vec3,
    ) -> (Vec3, Quat, Vec3) {
        let Some(tr) = self.tracks.get(j) else {
            return (rest_t, rest_r, rest_s);
        };
        let trans = sample_vec3(&tr.t_times, &tr.t_vals, t).unwrap_or(rest_t);
        let rot = sample_quat(&tr.r_times, &tr.r_vals, t).unwrap_or(rest_r);
        let scl = sample_vec3(&tr.s_times, &tr.s_vals, t).unwrap_or(rest_s);
        (trans, rot, scl)
    }
}

fn sample_vec3(times: &[f32], vals: &[Vec3], t: f32) -> Option<Vec3> {
    if times.is_empty() || vals.is_empty() {
        return None;
    }
    if times.len() == 1 || t <= times[0] {
        return Some(vals[0]);
    }
    let last = times.len() - 1;
    if t >= times[last] {
        return Some(vals[last]);
    }
    let idx = times
        .partition_point(|&x| x <= t)
        .saturating_sub(1)
        .min(last - 1);
    let span = (times[idx + 1] - times[idx]).max(1e-6);
    let u = ((t - times[idx]) / span).clamp(0.0, 1.0);
    Some(vals[idx].lerp(vals[idx + 1], u))
}

fn sample_quat(times: &[f32], vals: &[Quat], t: f32) -> Option<Quat> {
    if times.is_empty() || vals.is_empty() {
        return None;
    }
    if times.len() == 1 || t <= times[0] {
        return Some(vals[0].normalize());
    }
    let last = times.len() - 1;
    if t >= times[last] {
        return Some(vals[last].normalize());
    }
    let idx = times
        .partition_point(|&x| x <= t)
        .saturating_sub(1)
        .min(last - 1);
    let span = (times[idx + 1] - times[idx]).max(1e-6);
    let u = ((t - times[idx]) / span).clamp(0.0, 1.0);
    Some(vals[idx].slerp(vals[idx + 1], u).normalize())
}

#[derive(Debug, Clone)]
pub struct NativeGltfRig {
    pub bone_base: usize,
    pub joint_count: usize,
    /// Parent index inside `0..joint_count`, or None if top-level skin joint
    pub parent: Vec<Option<usize>>,
    /// Topological evaluation order (parents always before children)
    pub eval_order: Vec<usize>,
    pub rest_t: Vec<Vec3>,
    pub rest_r: Vec<Quat>,
    pub rest_s: Vec<Vec3>,
    pub inv_bind: Vec<Mat4>,
    pub rest_world: Vec<Mat4>,
    pub rest_world_rot: Vec<Quat>,
    /// Precomputed finger joint rotations for all 5 HandPose presets (Relaxed, Dance, Fist, SwordFinger, Open)
    pub finger_pose_rots: Vec<[Quat; 5]>,
    pub is_finger: Vec<bool>,
    /// Which hand (`Right` or `Left`) each finger joint belongs to, for automatic grip-fist curling
    pub finger_side: Vec<Option<HandSide>>,
    pub mapped_humanoid: Vec<Option<Bone>>,
    /// Symmetric left/right joint index mapping for `mirror=true` on native glTF clips
    pub mirror_map: Vec<usize>,
    pub hip_joint: usize,
    pub hip_height: f32,
    /// Effective uniform scale applied at actor root (keeps bind vertices aligned with inv_bind!)
    pub mesh_scale: f32,
    pub r_hand_joint: Option<usize>,
    pub l_hand_joint: Option<usize>,
    pub embedded_clips: HashMap<String, GltfClip>,
}

impl NativeGltfRig {
    pub fn finger_pose_rot(&self, joint_idx: usize, pose: HandPose) -> Quat {
        let p = match pose {
            HandPose::Relaxed => 0,
            HandPose::Dance => 1,
            HandPose::Fist => 2,
            HandPose::SwordFinger => 3,
            HandPose::Open => 4,
        };
        self.finger_pose_rots
            .get(joint_idx)
            .map(|arr| arr[p])
            .unwrap_or(Quat::IDENTITY)
    }
}

/// Local transform from Rigify hand joint (`DEF-hand.R` / `DEF-hand.L`) to the closed-fist weapon grip socket.
///
/// In Rigify hand local space:
/// - `+Y`: wrist -> knuckles/fingertips (`~0.12m`)
/// - `+Z`: pinky -> thumb (cylinder axis passing straight through a closed fist)
/// - `-X` (Right) / `+X` (Left): inner palm normal
pub fn native_hand_socket_local(hand: HandSide, asset_id: &str) -> Mat4 {
    let palm_x = match hand {
        HandSide::Right => -0.028,
        HandSide::Left => 0.028,
    };
    let palm_pos = Vec3::new(palm_x, 0.088, 0.002);
    // Align weapon +X (cutting edges / crossguard) with hand +Y (forearm/knuckle plane),
    // and weapon +Z (shaft / blade length) along hand +Z (pinky -> thumb across closed fist).
    // Swords angle ~16 deg forward toward the knuckles for a natural Jian/fencing grip;
    // spears/polearms sit straight across the fist so two-hand IK tracks shaft +Z cleanly.
    let rot = if asset_id.eq_ignore_ascii_case("sword") {
        Quat::from_rotation_x(-16.0_f32.to_radians()) * Quat::from_rotation_z(PI * 0.5)
    } else {
        Quat::from_rotation_z(PI * 0.5)
    };
    Mat4::from_rotation_translation(rot, palm_pos)
}

#[derive(Debug, Clone)]
pub enum ActorRigKind {
    Procedural { bone_base: usize },
    NativeGltf(Box<NativeGltfRig>),
}

pub struct LoadedSceneAssets {
    pub mesh: SceneMesh,
    pub actor_rigs: Vec<ActorRigKind>,
}

const WOOD_SHAFT: [f32; 3] = [0.56, 0.42, 0.28];
const GRIP_BLACK: [f32; 3] = [0.14, 0.14, 0.16];
const STEEL_BLADE: [f32; 3] = [0.84, 0.86, 0.90];
const GUARD_BRONZE: [f32; 3] = [0.58, 0.50, 0.36];
const TASSEL_RED: [f32; 3] = [0.62, 0.055, 0.065];

pub fn load_scene_assets(
    stage: &StageSpec,
    actors: &[ActorSpec],
    registry: &AssetRegistry,
) -> Result<LoadedSceneAssets, MisenError> {
    let mut vertices = Vec::with_capacity(32_000);
    let mut indices = Vec::with_capacity(96_000);
    let mut actor_rigs = Vec::with_capacity(actors.len());
    let mut next_bone_base = 0usize;

    for actor in actors {
        let resolved = registry.resolve(AssetKind::Mannequin, &actor.asset)?;
        let rig_kind = match resolved {
            ResolvedAsset::LocalFile { path, .. } => {
                let native = load_gltf_skinned(
                    &path,
                    &mut vertices,
                    &mut indices,
                    next_bone_base,
                    actor.tint.body,
                    actor.tint.joint,
                    actor.scale,
                )?;
                next_bone_base += native.joint_count;
                if next_bone_base >= STAGE_ROOT_BONE as usize {
                    return Err(MisenError::Render(format!(
                        "scene exceeds MAX_SCENE_BONES ({MAX_SCENE_BONES}); reduce actor count or joint count"
                    )));
                }
                ActorRigKind::NativeGltf(Box::new(native))
            }
            ResolvedAsset::Bundled { id, .. } => {
                if id != "capsule" {
                    let (glb_opt, scale_mul, share_male_anims) = if id == "female" {
                        (misen_assets::bundled_mannequin_female_glb(), 0.95, true)
                    } else {
                        (misen_assets::bundled_mannequin_glb(), 1.0, false)
                    };
                    if let Some(glb_bytes) = glb_opt {
                        let mut native = load_gltf_skinned_from_slice(
                            glb_bytes,
                            &mut vertices,
                            &mut indices,
                            next_bone_base,
                            actor.tint.body,
                            actor.tint.joint,
                            actor.scale * scale_mul,
                        )?;
                        // Female BJD GLB omits duplicate animation tracks to keep binary lean;
                        // share the 12 native 53-bone Rigify clips directly from the bundled base GLB!
                        if share_male_anims && native.embedded_clips.is_empty() {
                            if let Some(anim_glb) = misen_assets::bundled_mannequin_glb() {
                                native.embedded_clips =
                                    load_embedded_clips_from_slice(anim_glb, native.joint_count)?;
                            }
                        }
                        next_bone_base += native.joint_count;
                        if next_bone_base >= STAGE_ROOT_BONE as usize {
                            return Err(MisenError::Render(format!(
                                "scene exceeds MAX_SCENE_BONES ({MAX_SCENE_BONES}); reduce actor count or joint count"
                            )));
                        }
                        ActorRigKind::NativeGltf(Box::new(native))
                    } else {
                        let bone_base = next_bone_base;
                        next_bone_base += BONES_PER_ACTOR;
                        build_procedural_mannequin(
                            &mut vertices,
                            &mut indices,
                            bone_base as u32,
                            actor.scale,
                            1.0,
                            actor.tint.body,
                            actor.tint.joint,
                        );
                        ActorRigKind::Procedural { bone_base }
                    }
                } else {
                    let bone_base = next_bone_base;
                    next_bone_base += BONES_PER_ACTOR;
                    if next_bone_base >= STAGE_ROOT_BONE as usize {
                        return Err(MisenError::Render(format!(
                            "scene exceeds MAX_SCENE_BONES ({MAX_SCENE_BONES})"
                        )));
                    }
                    build_procedural_mannequin(
                        &mut vertices,
                        &mut indices,
                        bone_base as u32,
                        actor.scale,
                        1.0,
                        actor.tint.body,
                        actor.tint.joint,
                    );
                    ActorRigKind::Procedural { bone_base }
                }
            }
        };

        // Attach equipped props onto right/left hand socket (applying optional offset & rot)
        let keep_color = actor.tint.prop_mode == PropTintMode::Keep;
        for eq in &actor.equips {
            let prop_res = registry.resolve(AssetKind::Prop, &eq.asset)?;
            let user_xform = Mat4::from_rotation_translation(
                Quat::from_euler(
                    EulerRot::YXZ,
                    eq.rot_deg.y.to_radians(),
                    eq.rot_deg.x.to_radians(),
                    eq.rot_deg.z.to_radians(),
                ),
                eq.offset,
            );
            match &rig_kind {
                ActorRigKind::Procedural { bone_base } => {
                    let bind_world = compute_bind_world(actor.scale);
                    let bone = match eq.hand {
                        misen_core::HandSide::Right => Bone::WeaponR,
                        misen_core::HandSide::Left => Bone::WeaponL,
                    };
                    let socket = bind_world[bone as usize] * user_xform;
                    match prop_res {
                        ResolvedAsset::LocalFile { path, .. } => {
                            load_gltf_static(
                                &path,
                                &mut vertices,
                                &mut indices,
                                socket,
                                *bone_base as u32 + bone as u32,
                                actor.tint.body,
                                keep_color,
                            )?;
                        }
                        ResolvedAsset::Bundled { id, .. } => {
                            build_equipped_prop(
                                &id,
                                &mut vertices,
                                &mut indices,
                                &bind_world,
                                socket,
                                *bone_base as u32,
                                bone,
                                actor.tint.body,
                                keep_color,
                            );
                        }
                    }
                }
                ActorRigKind::NativeGltf(native) => {
                    let hand_j = match eq.hand {
                        misen_core::HandSide::Right => native.r_hand_joint,
                        misen_core::HandSide::Left => native.l_hand_joint,
                    }
                    .unwrap_or(native.hip_joint);
                    // Attach prop in bind-pose closed-fist palm space of the hand joint so `World[hand] * IBM[hand]`
                    // places the grip cleanly across the curled fingers rather than extending straight out of the fingertips.
                    let hand_bind = native.rest_world[hand_j];
                    let socket =
                        hand_bind * native_hand_socket_local(eq.hand, &eq.asset) * user_xform;
                    let bone_idx = (native.bone_base + hand_j) as u32;
                    match prop_res {
                        ResolvedAsset::LocalFile { path, .. } => {
                            load_gltf_static(
                                &path,
                                &mut vertices,
                                &mut indices,
                                socket,
                                bone_idx,
                                actor.tint.body,
                                keep_color,
                            )?;
                        }
                        ResolvedAsset::Bundled { id, .. } => {
                            build_equipped_prop_single_bone(
                                &id,
                                &mut vertices,
                                &mut indices,
                                socket,
                                bone_idx,
                                actor.tint.body,
                                keep_color,
                            );
                        }
                    }
                }
            }
        }

        actor_rigs.push(rig_kind);
    }

    // Stage props
    for prop in &stage.props {
        build_stage_prop(prop, registry, &mut vertices, &mut indices, stage.grey)?;
    }

    // Stage blocking boxes/walls with crisp architectural edge bevels (mat_id = 6)
    for b in &stage.boxes {
        let xform =
            Mat4::from_rotation_translation(Quat::from_rotation_y(b.yaw_deg.to_radians()), b.at);
        let g = b.grey.unwrap_or((stage.grey - 0.14).max(0.20));
        push_beveled_box(
            &mut vertices,
            &mut indices,
            xform,
            Vec3::ZERO,
            b.size * 0.5,
            [g, g, (g + 0.01).min(0.99)],
            STAGE_ROOT_BONE,
            6,
        );
    }

    // Studio cyclorama floor
    if stage.kind == StageKind::Cyclorama {
        let r = 34.0_f32;
        let base_idx = vertices.len() as u32;
        let fc = [stage.grey, stage.grey, stage.grey];
        for p in [[-r, 0.0, -r], [r, 0.0, -r], [r, 0.0, r], [-r, 0.0, r]] {
            vertices.push(SkinnedVertex {
                pos: p,
                normal: [0.0, 1.0, 0.0],
                color: fc,
                joints: [STAGE_ROOT_BONE, 0, 0, 0],
                weights: [1.0, 0.0, 0.0, 0.0],
                mat_id: 4,
                _pad: [0; 3],
            });
        }
        indices.extend_from_slice(&[
            base_idx,
            base_idx + 2,
            base_idx + 1,
            base_idx,
            base_idx + 3,
            base_idx + 2,
        ]);
    }

    Ok(LoadedSceneAssets {
        mesh: SceneMesh { vertices, indices },
        actor_rigs,
    })
}

/// Backward-compatible helper returning only the SceneMesh.
pub fn build_scene_mesh(
    stage: &StageSpec,
    actors: &[ActorSpec],
    registry: &AssetRegistry,
) -> Result<SceneMesh, MisenError> {
    Ok(load_scene_assets(stage, actors, registry)?.mesh)
}

/// Load glTF 2.0 / GLB document + binary buffers without decoding textures (zero `image` crate bloat).
fn load_gltf_buffers_from_file(path: &Path) -> Result<(gltf::Document, Vec<Vec<u8>>), MisenError> {
    let gltf = gltf::Gltf::open(path)
        .map_err(|e| MisenError::Render(format!("failed to load glTF {}: {e}", path.display())))?;
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let buffers = resolve_gltf_buffers(&gltf.document, gltf.blob, Some(base_dir))?;
    Ok((gltf.document, buffers))
}

fn load_gltf_buffers_from_slice(
    bytes: &[u8],
) -> Result<(gltf::Document, Vec<Vec<u8>>), MisenError> {
    let gltf = gltf::Gltf::from_slice(bytes)
        .map_err(|e| MisenError::Render(format!("failed to load bundled GLB: {e}")))?;
    let buffers = resolve_gltf_buffers(&gltf.document, gltf.blob, None)?;
    Ok((gltf.document, buffers))
}

fn resolve_gltf_buffers(
    doc: &gltf::Document,
    mut blob: Option<Vec<u8>>,
    base_dir: Option<&Path>,
) -> Result<Vec<Vec<u8>>, MisenError> {
    let mut out = Vec::new();
    for buf in doc.buffers() {
        let data = match buf.source() {
            gltf::buffer::Source::Bin => blob.take().ok_or_else(|| {
                MisenError::Render("GLB is missing embedded binary buffer chunk".into())
            })?,
            gltf::buffer::Source::Uri(uri) => {
                if let Some((_, b64)) = uri.split_once(";base64,") {
                    decode_base64(b64)?
                } else {
                    let p = match base_dir {
                        Some(dir) => dir.join(uri),
                        None => Path::new(uri).to_path_buf(),
                    };
                    std::fs::read(&p).map_err(|e| {
                        MisenError::Render(format!(
                            "failed to read glTF buffer {}: {e}",
                            p.display()
                        ))
                    })?
                }
            }
        };
        out.push(data);
    }
    Ok(out)
}

fn decode_base64(input: &str) -> Result<Vec<u8>, MisenError> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut val: u32 = 0;
    let mut bits: i32 = -8;
    for b in input.bytes() {
        let d = match b {
            b'A'..=b'Z' => (b - b'A') as u32,
            b'a'..=b'z' => (b - b'a' + 26) as u32,
            b'0'..=b'9' => (b - b'0' + 52) as u32,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' | b'\t' => continue,
            _ => return Err(MisenError::Render("invalid base64 in glTF data URI".into())),
        };
        val = (val << 6) | d;
        bits += 6;
        if bits >= 0 {
            out.push(((val >> bits) & 0xFF) as u8);
            bits -= 8;
        }
    }
    Ok(out)
}

/// Load a real glTF 2.0 / GLB rigged character from a file path.
fn load_gltf_skinned(
    path: &Path,
    vertices: &mut Vec<SkinnedVertex>,
    indices: &mut Vec<u32>,
    bone_base: usize,
    body_g: f32,
    joint_g: f32,
    scale: f32,
) -> Result<NativeGltfRig, MisenError> {
    let (doc, buffers) = load_gltf_buffers_from_file(path)?;
    load_gltf_skinned_doc(
        &doc,
        &buffers,
        &path.display().to_string(),
        vertices,
        indices,
        bone_base,
        body_g,
        joint_g,
        scale,
    )
}

/// Load a real glTF 2.0 / GLB rigged character from embedded bytes (`include_bytes!`).
fn load_gltf_skinned_from_slice(
    bytes: &[u8],
    vertices: &mut Vec<SkinnedVertex>,
    indices: &mut Vec<u32>,
    bone_base: usize,
    body_g: f32,
    joint_g: f32,
    scale: f32,
) -> Result<NativeGltfRig, MisenError> {
    let (doc, buffers) = load_gltf_buffers_from_slice(bytes)?;
    load_gltf_skinned_doc(
        &doc,
        &buffers,
        "<bundled mannequin_cc0.glb>",
        vertices,
        indices,
        bone_base,
        body_g,
        joint_g,
        scale,
    )
}

#[allow(clippy::too_many_arguments)]
fn load_gltf_skinned_doc(
    doc: &gltf::Document,
    buffers: &[Vec<u8>],
    label: &str,
    vertices: &mut Vec<SkinnedVertex>,
    indices: &mut Vec<u32>,
    bone_base: usize,
    body_g: f32,
    joint_g: f32,
    scale: f32,
) -> Result<NativeGltfRig, MisenError> {
    let skin = doc.skins().next().ok_or_else(|| {
        MisenError::Render(format!(
            "glTF {label} has no skin/skeleton (expected rigged character)"
        ))
    })?;

    let joint_nodes: Vec<gltf::Node> = skin.joints().collect();
    let joint_count = joint_nodes.len();
    let mut node_to_skin_idx: HashMap<usize, usize> = HashMap::new();
    for (sj, node) in joint_nodes.iter().enumerate() {
        node_to_skin_idx.insert(node.index(), sj);
    }

    // Build parent lookup across all glTF nodes
    let mut node_parent: HashMap<usize, usize> = HashMap::new();
    for node in doc.nodes() {
        for ch in node.children() {
            node_parent.insert(ch.index(), node.index());
        }
    }

    let mut parent = vec![None; joint_count];
    let mut rest_t = Vec::with_capacity(joint_count);
    let mut rest_r = Vec::with_capacity(joint_count);
    let mut rest_s = Vec::with_capacity(joint_count);
    let mut finger_pose_rots = Vec::with_capacity(joint_count);
    let mut is_finger = Vec::with_capacity(joint_count);
    let mut mapped_humanoid = Vec::with_capacity(joint_count);

    for (sj, node) in joint_nodes.iter().enumerate() {
        let mut p_node = node_parent.get(&node.index()).copied();
        while let Some(pn) = p_node {
            if let Some(&p_sj) = node_to_skin_idx.get(&pn) {
                parent[sj] = Some(p_sj);
                break;
            }
            p_node = node_parent.get(&pn).copied();
        }
        let (t, r, s) = node.transform().decomposed();
        rest_t.push(Vec3::from_array(t));
        rest_r.push(Quat::from_array(r).normalize());
        rest_s.push(Vec3::from_array(s));
        let bname = node.name().unwrap_or("");
        let (is_f, presets) = build_finger_pose_presets(bname);
        is_finger.push(is_f);
        finger_pose_rots.push(presets);
        mapped_humanoid.push(node.name().and_then(map_bone_name));
    }

    // Topological order so parents are always evaluated before children
    let mut eval_order = Vec::with_capacity(joint_count);
    let mut visited = vec![false; joint_count];
    fn visit(j: usize, parent: &[Option<usize>], visited: &mut [bool], order: &mut Vec<usize>) {
        if visited[j] {
            return;
        }
        if let Some(p) = parent[j] {
            visit(p, parent, visited, order);
        }
        visited[j] = true;
        order.push(j);
    }
    for j in 0..joint_count {
        visit(j, &parent, &mut visited, &mut eval_order);
    }

    // Compute exact bind-pose world matrices & rotations
    let mut rest_world = vec![Mat4::IDENTITY; joint_count];
    let mut rest_world_rot = vec![Quat::IDENTITY; joint_count];
    for &j in &eval_order {
        let local = Mat4::from_scale_rotation_translation(rest_s[j], rest_r[j], rest_t[j]);
        rest_world[j] = match parent[j] {
            Some(p) => rest_world[p] * local,
            None => local,
        };
        let (_, wr, _) = rest_world[j].to_scale_rotation_translation();
        rest_world_rot[j] = wr.normalize();
    }

    // Read inverse bind matrices from glTF skin (or fall back to rest_world.inverse())
    let inv_bind: Vec<Mat4> = skin
        .reader(|b| buffers.get(b.index()).map(Vec::as_slice))
        .read_inverse_bind_matrices()
        .map(|it| it.map(|m| Mat4::from_cols_array_2d(&m)).collect())
        .unwrap_or_else(|| rest_world.iter().map(|m| m.inverse()).collect());

    let hip_joint = mapped_humanoid
        .iter()
        .position(|b| *b == Some(Bone::Pelvis))
        .unwrap_or(0);
    let hip_height = rest_world[hip_joint].w_axis.y.abs().max(0.5);
    let r_hand_joint = mapped_humanoid.iter().position(|b| *b == Some(Bone::RHand));
    let l_hand_joint = mapped_humanoid.iter().position(|b| *b == Some(Bone::LHand));
    let finger_side: Vec<Option<HandSide>> = (0..joint_count)
        .map(|j| {
            if !is_finger[j] {
                return None;
            }
            let mut cur = parent[j];
            while let Some(p) = cur {
                if Some(p) == r_hand_joint {
                    return Some(HandSide::Right);
                }
                if Some(p) == l_hand_joint {
                    return Some(HandSide::Left);
                }
                cur = parent[p];
            }
            None
        })
        .collect();

    // Build exact left<->right joint mirror table from glTF joint names (e.g. `.L`<->`.R`, `_L`<->`_R`, `Left`<->`Right`)
    let lower_names: Vec<String> = joint_nodes
        .iter()
        .map(|n| n.name().unwrap_or("").to_ascii_lowercase())
        .collect();
    let name_to_idx: HashMap<&str, usize> = lower_names
        .iter()
        .enumerate()
        .map(|(i, s)| (s.as_str(), i))
        .collect();
    let mirror_map: Vec<usize> = (0..joint_count)
        .map(|j| {
            let n = &lower_names[j];
            let swapped = mirror_joint_name(n);
            swapped
                .as_deref()
                .and_then(|s| name_to_idx.get(s).copied())
                .unwrap_or(j)
        })
        .collect();

    // Parse all embedded animations from glTF
    let mut embedded_clips = HashMap::new();
    for (a_idx, anim) in doc.animations().enumerate() {
        let clip_name = anim
            .name()
            .map(str::to_string)
            .unwrap_or_else(|| format!("anim_{a_idx}"));
        let mut tracks = vec![
            JointTrack {
                t_times: Vec::new(),
                t_vals: Vec::new(),
                r_times: Vec::new(),
                r_vals: Vec::new(),
                s_times: Vec::new(),
                s_vals: Vec::new(),
            };
            joint_count
        ];
        let mut max_t = 0.0_f32;
        for ch in anim.channels() {
            let target_node = ch.target().node().index();
            let Some(&sj) = node_to_skin_idx.get(&target_node) else {
                continue;
            };
            let reader = ch.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
            let Some(inputs) = reader.read_inputs() else {
                continue;
            };
            let times: Vec<f32> = inputs.collect();
            if let Some(&last_t) = times.last() {
                max_t = max_t.max(last_t);
            }
            let Some(outputs) = reader.read_outputs() else {
                continue;
            };
            match outputs {
                gltf::animation::util::ReadOutputs::Translations(it) => {
                    tracks[sj].t_times = times;
                    tracks[sj].t_vals = it.map(Vec3::from_array).collect();
                }
                gltf::animation::util::ReadOutputs::Rotations(it) => {
                    tracks[sj].r_times = times;
                    tracks[sj].r_vals = it
                        .into_f32()
                        .map(|q| Quat::from_array(q).normalize())
                        .collect();
                }
                gltf::animation::util::ReadOutputs::Scales(it) => {
                    tracks[sj].s_times = times;
                    tracks[sj].s_vals = it.map(Vec3::from_array).collect();
                }
                _ => {}
            }
        }
        embedded_clips.insert(
            clip_name.clone(),
            GltfClip {
                name: clip_name,
                duration: max_t.max(0.05),
                tracks,
            },
        );
    }

    // Load mesh primitives with full 4-bone GPU skinning into unified clay material palette
    let clay_body = [body_g, body_g, (body_g + 0.01).min(0.99)];
    let clay_accent = [joint_g, joint_g + 0.01, joint_g + 0.02];

    for mesh in doc.meshes() {
        for (p_idx, prim) in mesh.primitives().enumerate() {
            let reader = prim.reader(|buf| buffers.get(buf.index()).map(Vec::as_slice));
            let Some(positions) = reader.read_positions() else {
                continue;
            };
            let pos_vec: Vec<[f32; 3]> = positions.collect();
            let norm_vec: Vec<[f32; 3]> = reader
                .read_normals()
                .map(|it| it.collect())
                .unwrap_or_else(|| vec![[0.0, 1.0, 0.0]; pos_vec.len()]);
            let joints_vec: Vec<[u16; 4]> = reader
                .read_joints(0)
                .map(|j| j.into_u16().collect())
                .unwrap_or_else(|| vec![[0, 0, 0, 0]; pos_vec.len()]);
            let weights_vec: Vec<[f32; 4]> = reader
                .read_weights(0)
                .map(|w| w.into_f32().collect())
                .unwrap_or_else(|| vec![[1.0, 0.0, 0.0, 0.0]; pos_vec.len()]);

            let color = if p_idx == 0 { clay_body } else { clay_accent };
            let base_v = vertices.len() as u32;
            let b0 = bone_base as u32;

            for i in 0..pos_vec.len() {
                let p = pos_vec[i];
                let n = norm_vec[i];
                let jraw = joints_vec[i];
                let mut w = weights_vec[i];
                let wsum: f32 = w.iter().sum();
                if wsum > 1e-5 {
                    for x in &mut w {
                        *x /= wsum;
                    }
                } else {
                    w = [1.0, 0.0, 0.0, 0.0];
                }
                let j_clamped = [
                    b0 + (jraw[0] as usize).min(joint_count - 1) as u32,
                    b0 + (jraw[1] as usize).min(joint_count - 1) as u32,
                    b0 + (jraw[2] as usize).min(joint_count - 1) as u32,
                    b0 + (jraw[3] as usize).min(joint_count - 1) as u32,
                ];
                // Keep bind-pose vertices unscaled so they remain exact in `inv_bind` space;
                // `native.mesh_scale` is applied uniformly at the actor root transform during skinning!
                vertices.push(SkinnedVertex {
                    pos: p,
                    normal: n,
                    color,
                    joints: j_clamped,
                    weights: w,
                    mat_id: 1,
                    _pad: [0; 3],
                });
            }

            if let Some(idx_iter) = reader.read_indices() {
                for idx in idx_iter.into_u32() {
                    indices.push(base_v + idx);
                }
            } else {
                for i in 0..pos_vec.len() as u32 {
                    indices.push(base_v + i);
                }
            }
        }
    }

    Ok(NativeGltfRig {
        bone_base,
        joint_count,
        parent,
        eval_order,
        rest_t,
        rest_r,
        rest_s,
        inv_bind,
        rest_world,
        rest_world_rot,
        finger_pose_rots,
        is_finger,
        finger_side,
        mapped_humanoid,
        mirror_map,
        hip_joint,
        hip_height,
        mesh_scale: scale,
        r_hand_joint,
        l_hand_joint,
        embedded_clips,
    })
}

/// Extract embedded animation clips from a matching 53-bone Rigify GLB so companion meshes
/// (such as `female`) reuse all 12 native animations without duplicating binary animation data.
fn load_embedded_clips_from_slice(
    bytes: &[u8],
    expected_joints: usize,
) -> Result<HashMap<String, GltfClip>, MisenError> {
    let (doc, buffers) = load_gltf_buffers_from_slice(bytes)?;
    let Some(skin) = doc.skins().next() else {
        return Ok(HashMap::new());
    };
    let joint_nodes: Vec<gltf::Node> = skin.joints().collect();
    if joint_nodes.len() != expected_joints {
        return Ok(HashMap::new());
    }
    let mut node_to_skin_idx: HashMap<usize, usize> = HashMap::new();
    for (sj, node) in joint_nodes.iter().enumerate() {
        node_to_skin_idx.insert(node.index(), sj);
    }

    let mut embedded_clips = HashMap::new();
    for (a_idx, anim) in doc.animations().enumerate() {
        let clip_name = anim
            .name()
            .map(str::to_string)
            .unwrap_or_else(|| format!("anim_{a_idx}"));
        let mut tracks = vec![
            JointTrack {
                t_times: Vec::new(),
                t_vals: Vec::new(),
                r_times: Vec::new(),
                r_vals: Vec::new(),
                s_times: Vec::new(),
                s_vals: Vec::new(),
            };
            expected_joints
        ];
        let mut max_t = 0.0_f32;
        for ch in anim.channels() {
            let target_node = ch.target().node().index();
            let Some(&sj) = node_to_skin_idx.get(&target_node) else {
                continue;
            };
            let reader = ch.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
            let Some(inputs) = reader.read_inputs() else {
                continue;
            };
            let times: Vec<f32> = inputs.collect();
            if let Some(&last_t) = times.last() {
                max_t = max_t.max(last_t);
            }
            let Some(outputs) = reader.read_outputs() else {
                continue;
            };
            match outputs {
                gltf::animation::util::ReadOutputs::Translations(it) => {
                    tracks[sj].t_times = times;
                    tracks[sj].t_vals = it.map(Vec3::from_array).collect();
                }
                gltf::animation::util::ReadOutputs::Rotations(it) => {
                    tracks[sj].r_times = times;
                    tracks[sj].r_vals = it
                        .into_f32()
                        .map(|q| Quat::from_array(q).normalize())
                        .collect();
                }
                gltf::animation::util::ReadOutputs::Scales(it) => {
                    tracks[sj].s_times = times;
                    tracks[sj].s_vals = it.map(Vec3::from_array).collect();
                }
                _ => {}
            }
        }
        embedded_clips.insert(
            clip_name.clone(),
            GltfClip {
                name: clip_name,
                duration: max_t.max(0.05),
                tracks,
            },
        );
    }
    Ok(embedded_clips)
}

fn mirror_joint_name(lower: &str) -> Option<String> {
    // Handle suffixes like `.l`/`.r`, `_l`/`_r`, `-l`/`-r`, and substrings like `left`/`right`
    for (a, b) in [(".l", ".r"), ("_l", "_r"), ("-l", "-r")] {
        if let Some(stem) = lower.strip_suffix(a) {
            return Some(format!("{stem}{b}"));
        }
        if let Some(stem) = lower.strip_suffix(b) {
            return Some(format!("{stem}{a}"));
        }
    }
    for (a, b) in [
        (".l.", ".r."),
        ("_l_", "_r_"),
        (".l_", ".r_"),
        ("_l.", "_r."),
        ("left", "right"),
    ] {
        if lower.contains(a) {
            return Some(lower.replacen(a, b, 1));
        }
        if lower.contains(b) {
            return Some(lower.replacen(b, a, 1));
        }
    }
    None
}

/// Precompute anatomically verified Rigify finger curl rotations (+X curls inward toward palm)
/// for all 5 HandPose presets: [0=Relaxed, 1=Dance, 2=Fist, 3=SwordFinger, 4=Open].
fn build_finger_pose_presets(name: &str) -> (bool, [Quat; 5]) {
    let n = name.to_ascii_lowercase();
    let phalanx = if n.contains(".01") {
        0
    } else if n.contains(".02") {
        1
    } else {
        2
    };
    let degs: Option<[f32; 5]> = if n.contains("f_index") {
        Some(match phalanx {
            0 => [14.0, 8.0, 76.0, 3.0, 4.0],
            1 => [20.0, 10.0, 88.0, 4.0, 5.0],
            _ => [16.0, 8.0, 70.0, 2.0, 4.0],
        })
    } else if n.contains("f_middle") {
        Some(match phalanx {
            0 => [20.0, 28.0, 78.0, 4.0, 5.0],
            1 => [26.0, 34.0, 90.0, 5.0, 6.0],
            _ => [20.0, 22.0, 72.0, 3.0, 4.0],
        })
    } else if n.contains("f_ring") {
        Some(match phalanx {
            0 => [26.0, 22.0, 80.0, 74.0, 6.0],
            1 => [32.0, 28.0, 90.0, 86.0, 7.0],
            _ => [24.0, 18.0, 72.0, 68.0, 5.0],
        })
    } else if n.contains("f_pinky") {
        Some(match phalanx {
            0 => [32.0, 12.0, 80.0, 78.0, 7.0],
            1 => [38.0, 14.0, 88.0, 88.0, 8.0],
            _ => [28.0, 10.0, 70.0, 68.0, 6.0],
        })
    } else if n.contains("thumb") {
        Some(match phalanx {
            0 => [8.0, 14.0, 42.0, 38.0, 5.0],
            1 => [16.0, 22.0, 52.0, 48.0, 8.0],
            _ => [22.0, 18.0, 48.0, 42.0, 10.0],
        })
    } else {
        None
    };

    match degs {
        Some(arr) => (
            true,
            [
                Quat::from_rotation_x(arr[0].to_radians()),
                Quat::from_rotation_x(arr[1].to_radians()),
                Quat::from_rotation_x(arr[2].to_radians()),
                Quat::from_rotation_x(arr[3].to_radians()),
                Quat::from_rotation_x(arr[4].to_radians()),
            ],
        ),
        None => (false, [Quat::IDENTITY; 5]),
    }
}

fn load_gltf_static(
    path: &Path,
    vertices: &mut Vec<SkinnedVertex>,
    indices: &mut Vec<u32>,
    xform: Mat4,
    bone_idx: u32,
    clay_grey: f32,
    keep_color: bool,
) -> Result<(), MisenError> {
    let (doc, buffers) = load_gltf_buffers_from_file(path)?;

    let mut emit_mesh = |mesh: gltf::Mesh<'_>, world_xf: Mat4| {
        let normal_mat = glam::Mat3::from_mat4(world_xf).inverse().transpose();
        for prim in mesh.primitives() {
            let reader = prim.reader(|buf| buffers.get(buf.index()).map(Vec::as_slice));
            let Some(positions) = reader.read_positions() else {
                continue;
            };
            let pos_vec: Vec<[f32; 3]> = positions.collect();
            let norm_vec: Vec<[f32; 3]> = reader
                .read_normals()
                .map(|it| it.collect())
                .unwrap_or_else(|| vec![[0.0, 1.0, 0.0]; pos_vec.len()]);
            let base_color = if keep_color {
                // glTF 2.0 baseColorFactor is linear RGB; convert to sRGB to match Misen's vertex color convention
                let c = prim.material().pbr_metallic_roughness().base_color_factor();
                [
                    c[0].clamp(0.0, 1.0).powf(1.0 / 2.2),
                    c[1].clamp(0.0, 1.0).powf(1.0 / 2.2),
                    c[2].clamp(0.0, 1.0).powf(1.0 / 2.2),
                ]
            } else {
                [clay_grey, clay_grey, clay_grey]
            };

            let base_v = vertices.len() as u32;
            for i in 0..pos_vec.len() {
                let wp = world_xf.transform_point3(Vec3::from_array(pos_vec[i]));
                let wn = (normal_mat * Vec3::from_array(norm_vec[i])).normalize_or_zero();
                vertices.push(SkinnedVertex {
                    pos: wp.to_array(),
                    normal: wn.to_array(),
                    color: base_color,
                    joints: [bone_idx, 0, 0, 0],
                    weights: [1.0, 0.0, 0.0, 0.0],
                    mat_id: 2,
                    _pad: [0; 3],
                });
            }
            if let Some(idx_iter) = reader.read_indices() {
                for idx in idx_iter.into_u32() {
                    indices.push(base_v + idx);
                }
            } else {
                for i in 0..pos_vec.len() as u32 {
                    indices.push(base_v + i);
                }
            }
        }
    };

    fn walk_node(
        node: gltf::Node<'_>,
        parent_xf: Mat4,
        emit: &mut impl FnMut(gltf::Mesh<'_>, Mat4),
    ) {
        let local = Mat4::from_cols_array_2d(&node.transform().matrix());
        let world = parent_xf * local;
        if let Some(mesh) = node.mesh() {
            emit(mesh, world);
        }
        for child in node.children() {
            walk_node(child, world, emit);
        }
    }

    let mut visited_any = false;
    for scene in doc.scenes() {
        for root in scene.nodes() {
            visited_any = true;
            walk_node(root, xform, &mut emit_mesh);
        }
    }
    if !visited_any {
        for mesh in doc.meshes() {
            emit_mesh(mesh, xform);
        }
    }
    Ok(())
}

fn build_stage_prop(
    prop: &PropSpec,
    registry: &AssetRegistry,
    vertices: &mut Vec<SkinnedVertex>,
    indices: &mut Vec<u32>,
    stage_grey: f32,
) -> Result<(), MisenError> {
    let xform = Mat4::from_scale_rotation_translation(
        Vec3::splat(prop.scale),
        Quat::from_rotation_y(prop.yaw_deg.to_radians()),
        prop.at,
    );
    let color = [(stage_grey - 0.14).max(0.25); 3];
    match registry.resolve(AssetKind::Prop, &prop.asset)? {
        ResolvedAsset::LocalFile { path, .. } => {
            load_gltf_static(
                &path,
                vertices,
                indices,
                xform,
                STAGE_ROOT_BONE,
                color[0],
                false,
            )?;
        }
        ResolvedAsset::Bundled { id, .. } => match id.as_str() {
            "pillar_low" => {
                push_beveled_box(
                    vertices,
                    indices,
                    xform,
                    Vec3::new(0.0, 0.6, 0.0),
                    Vec3::new(0.35, 0.6, 0.35),
                    color,
                    STAGE_ROOT_BONE,
                    6,
                );
            }
            _ => {
                push_beveled_box(
                    vertices,
                    indices,
                    xform,
                    Vec3::new(0.0, 0.4, 0.0),
                    Vec3::new(0.4, 0.4, 0.4),
                    color,
                    STAGE_ROOT_BONE,
                    6,
                );
            }
        },
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn build_equipped_prop_single_bone(
    id: &str,
    vertices: &mut Vec<SkinnedVertex>,
    indices: &mut Vec<u32>,
    xform: Mat4,
    bone_idx: u32,
    clay_grey: f32,
    keep_color: bool,
) {
    let pick = |orig: [f32; 3]| if keep_color { orig } else { [clay_grey; 3] };
    match id {
        "sword" => {
            // Weighted pommel + wrapped grip + faceted bronze guard + diamond-section double-edged Jian blade
            push_ellipsoid(
                vertices,
                indices,
                xform,
                Vec3::new(0.0, 0.0, -0.195),
                Vec3::new(0.022, 0.018, 0.022),
                pick(GUARD_BRONZE),
                bone_idx,
                2,
                8,
                12,
            );
            push_tapered_capsule(
                vertices,
                indices,
                xform,
                Vec3::new(0.0, 0.0, -0.18),
                Vec3::new(0.0, 0.0, 0.035),
                0.015,
                0.016,
                pick(GRIP_BLACK),
                bone_idx,
                1,
                12,
            );
            push_beveled_box(
                vertices,
                indices,
                xform,
                Vec3::new(0.0, 0.0, 0.05),
                Vec3::new(0.068, 0.013, 0.014),
                pick(GUARD_BRONZE),
                bone_idx,
                2,
            );
            push_diamond_blade(
                vertices,
                indices,
                xform,
                0.06,
                0.92,
                0.026,
                0.007,
                0.011,
                0.003,
                pick(STEEL_BLADE),
                bone_idx,
                2,
            );
        }
        _ => {
            // Traditional wooden spear shaft + grip wrap + steel collar + diamond spearhead + layered crimson tassel fringe
            push_tapered_capsule(
                vertices,
                indices,
                xform,
                Vec3::new(0.0, 0.0, -0.82),
                Vec3::new(0.0, 0.0, 1.32),
                0.017,
                0.014,
                pick(WOOD_SHAFT),
                bone_idx,
                1,
                14,
            );
            push_tapered_capsule(
                vertices,
                indices,
                xform,
                Vec3::new(0.0, 0.0, -0.85),
                Vec3::new(0.0, 0.0, -0.58),
                0.020,
                0.018,
                pick(GRIP_BLACK),
                bone_idx,
                1,
                12,
            );
            push_tapered_capsule(
                vertices,
                indices,
                xform,
                Vec3::new(0.0, 0.0, 1.30),
                Vec3::new(0.0, 0.0, 1.40),
                0.018,
                0.021,
                pick(GUARD_BRONZE),
                bone_idx,
                2,
                12,
            );
            push_diamond_blade(
                vertices,
                indices,
                xform,
                1.39,
                1.70,
                0.032,
                0.009,
                0.018,
                0.004,
                pick(STEEL_BLADE),
                bone_idx,
                2,
            );
            // Multi-strand draped crimson silk tassel fringe around the collar (replaces single ellipsoid!)
            for k in 0..8 {
                let ang = (k as f32 / 8.0) * 2.0 * PI;
                let rx = ang.cos() * 0.018;
                let ry = ang.sin() * 0.018;
                let flare_x = ang.cos() * 0.036;
                let flare_y = ang.sin() * 0.036 - 0.035;
                let len = if k % 2 == 0 { 0.17 } else { 0.14 };
                push_tapered_capsule(
                    vertices,
                    indices,
                    xform,
                    Vec3::new(rx, ry, 1.31),
                    Vec3::new(flare_x, flare_y, 1.31 - len),
                    0.011,
                    0.003,
                    pick(TASSEL_RED),
                    bone_idx,
                    3,
                    8,
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_equipped_prop(
    id: &str,
    vertices: &mut Vec<SkinnedVertex>,
    indices: &mut Vec<u32>,
    bind_world: &[Mat4; BONES_PER_ACTOR],
    xform: Mat4,
    bone_base: u32,
    bone: Bone,
    clay_grey: f32,
    keep_color: bool,
) {
    let b = bone_base + bone as u32;
    let pick = |orig: [f32; 3]| if keep_color { orig } else { [clay_grey; 3] };

    match id {
        "sword" => {
            push_tapered_capsule(
                vertices,
                indices,
                xform,
                Vec3::new(0.0, 0.0, -0.18),
                Vec3::new(0.0, 0.0, 0.04),
                0.016,
                0.016,
                pick(GRIP_BLACK),
                b,
                2,
                12,
            );
            push_box(
                vertices,
                indices,
                xform,
                Vec3::new(0.0, 0.0, 0.05),
                Vec3::new(0.075, 0.014, 0.012),
                pick(STEEL_BLADE),
                b,
                2,
            );
            push_tapered_capsule(
                vertices,
                indices,
                xform,
                Vec3::new(0.0, 0.0, 0.06),
                Vec3::new(0.0, 0.0, 0.90),
                0.020,
                0.003,
                pick(STEEL_BLADE),
                b,
                2,
                12,
            );
        }
        _ => {
            push_tapered_capsule(
                vertices,
                indices,
                xform,
                Vec3::new(0.0, 0.0, -0.82),
                Vec3::new(0.0, 0.0, 1.32),
                0.017,
                0.014,
                pick(WOOD_SHAFT),
                b,
                2,
                14,
            );
            push_tapered_capsule(
                vertices,
                indices,
                xform,
                Vec3::new(0.0, 0.0, -0.85),
                Vec3::new(0.0, 0.0, -0.58),
                0.021,
                0.019,
                pick(GRIP_BLACK),
                b,
                2,
                12,
            );
            push_tapered_capsule(
                vertices,
                indices,
                xform,
                Vec3::new(0.0, 0.0, 1.32),
                Vec3::new(0.0, 0.0, 1.40),
                0.020,
                0.026,
                pick(STEEL_BLADE),
                b,
                2,
                12,
            );
            push_tapered_capsule(
                vertices,
                indices,
                xform,
                Vec3::new(0.0, 0.0, 1.40),
                Vec3::new(0.0, 0.0, 1.66),
                0.025,
                0.002,
                pick(STEEL_BLADE),
                b,
                2,
                12,
            );
            for tb in [Bone::Tassel0, Bone::Tassel1, Bone::Tassel2] {
                let rad = match tb {
                    Bone::Tassel0 => Vec3::new(0.042, 0.075, 0.038),
                    Bone::Tassel1 => Vec3::new(0.048, 0.078, 0.042),
                    _ => Vec3::new(0.034, 0.072, 0.030),
                };
                push_ellipsoid(
                    vertices,
                    indices,
                    bind_world[tb as usize],
                    Vec3::new(0.0, -0.04, -0.01),
                    rad,
                    pick(TASSEL_RED),
                    bone_base + tb as u32,
                    3,
                    10,
                    14,
                );
            }
        }
    }
}

struct MannequinBuilder<'a> {
    vertices: &'a mut Vec<SkinnedVertex>,
    indices: &'a mut Vec<u32>,
    bw: [Mat4; BONES_PER_ACTOR],
    bone_base: u32,
    s: f32,
}

impl<'a> MannequinBuilder<'a> {
    fn ell(&mut self, bone: Bone, c: Vec3, r: Vec3, col: [f32; 3], st: u32, sl: u32) {
        push_ellipsoid(
            self.vertices,
            self.indices,
            self.bw[bone as usize],
            c * self.s,
            r * self.s,
            col,
            self.bone_base + bone as u32,
            1,
            st,
            sl,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn limb(&mut self, bone: Bone, a: Vec3, b: Vec3, ra: f32, rb: f32, col: [f32; 3], seg: u32) {
        push_tapered_capsule(
            self.vertices,
            self.indices,
            self.bw[bone as usize],
            a * self.s,
            b * self.s,
            ra * self.s,
            rb * self.s,
            col,
            self.bone_base + bone as u32,
            1,
            seg,
        );
    }
}

fn build_procedural_mannequin(
    vertices: &mut Vec<SkinnedVertex>,
    indices: &mut Vec<u32>,
    bone_base: u32,
    scale: f32,
    width_mul: f32,
    body_g: f32,
    joint_g: f32,
) {
    let bw = compute_bind_world(scale);
    let clay_light = [body_g, body_g, (body_g + 0.01).min(0.99)];
    let clay_shirt = [
        (body_g - 0.04).max(0.1),
        (body_g - 0.03).max(0.1),
        (body_g - 0.02).max(0.1),
    ];
    let clay_joint = [joint_g, joint_g + 0.01, joint_g + 0.02];

    let w = width_mul;
    let mut b = MannequinBuilder {
        vertices,
        indices,
        bw,
        bone_base,
        s: scale,
    };

    b.ell(
        Bone::Pelvis,
        Vec3::ZERO,
        Vec3::new(0.155 * w, 0.12, 0.115),
        clay_shirt,
        14,
        20,
    );
    b.limb(
        Bone::Spine,
        Vec3::new(0.0, -0.05, 0.0),
        Vec3::new(0.0, 0.22, 0.0),
        0.132 * w,
        0.145 * w,
        clay_shirt,
        20,
    );
    b.ell(
        Bone::Chest,
        Vec3::new(0.0, 0.09, 0.01),
        Vec3::new(0.185 * w, 0.165, 0.125),
        clay_shirt,
        16,
        22,
    );
    b.limb(
        Bone::Neck,
        Vec3::new(0.0, -0.02, 0.0),
        Vec3::new(0.0, 0.10, 0.0),
        0.055,
        0.050,
        clay_light,
        14,
    );
    b.ell(
        Bone::Head,
        Vec3::new(0.0, 0.11, 0.01),
        Vec3::new(0.088, 0.118, 0.102),
        clay_light,
        18,
        24,
    );
    b.ell(
        Bone::Head,
        Vec3::new(0.0, 0.035, 0.035),
        Vec3::new(0.058, 0.055, 0.068),
        clay_light,
        10,
        16,
    );

    for (sh, ua, fa, ha, sign) in [
        (
            Bone::LShoulder,
            Bone::LUpperArm,
            Bone::LForearm,
            Bone::LHand,
            1.0_f32,
        ),
        (
            Bone::RShoulder,
            Bone::RUpperArm,
            Bone::RForearm,
            Bone::RHand,
            -1.0_f32,
        ),
    ] {
        b.ell(
            sh,
            Vec3::new(0.04 * sign, 0.0, 0.0),
            Vec3::splat(0.066 * w),
            clay_shirt,
            12,
            16,
        );
        b.ell(ua, Vec3::ZERO, Vec3::splat(0.049), clay_joint, 10, 14);
        b.limb(
            ua,
            Vec3::new(0.0, -0.02, 0.0),
            Vec3::new(0.0, -0.27, 0.0),
            0.053 * w,
            0.042 * w,
            clay_light,
            16,
        );
        b.ell(fa, Vec3::ZERO, Vec3::splat(0.038), clay_joint, 10, 14);
        b.limb(
            fa,
            Vec3::new(0.0, -0.015, 0.0),
            Vec3::new(0.0, -0.245, 0.0),
            0.043 * w,
            0.030 * w,
            clay_light,
            16,
        );
        b.ell(ha, Vec3::ZERO, Vec3::splat(0.027), clay_joint, 8, 12);
        b.ell(
            ha,
            Vec3::new(0.0, -0.06, 0.01),
            Vec3::new(0.037, 0.064, 0.024),
            clay_light,
            10,
            14,
        );
    }

    for (th, sh, ft) in [
        (Bone::LThigh, Bone::LShin, Bone::LFoot),
        (Bone::RThigh, Bone::RShin, Bone::RFoot),
    ] {
        b.ell(th, Vec3::ZERO, Vec3::splat(0.065), clay_joint, 10, 14);
        b.limb(
            th,
            Vec3::new(0.0, -0.02, 0.0),
            Vec3::new(0.0, -0.41, 0.0),
            0.080 * w,
            0.055 * w,
            clay_shirt,
            18,
        );
        b.ell(sh, Vec3::ZERO, Vec3::splat(0.050), clay_joint, 10, 14);
        b.limb(
            sh,
            Vec3::new(0.0, -0.02, 0.0),
            Vec3::new(0.0, -0.40, 0.0),
            0.056 * w,
            0.036 * w,
            clay_light,
            16,
        );
        b.ell(ft, Vec3::ZERO, Vec3::splat(0.034), clay_joint, 8, 12);
        b.ell(
            ft,
            Vec3::new(0.0, -0.04, 0.055),
            Vec3::new(0.045, 0.035, 0.112),
            clay_light,
            10,
            14,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn push_box(
    vertices: &mut Vec<SkinnedVertex>,
    indices: &mut Vec<u32>,
    xform: Mat4,
    center: Vec3,
    half: Vec3,
    color: [f32; 3],
    joint_idx: u32,
    mat_id: u32,
) {
    let faces: [([Vec3; 4], Vec3); 6] = [
        (
            [
                Vec3::new(-1.0, -1.0, 1.0),
                Vec3::new(1.0, -1.0, 1.0),
                Vec3::new(1.0, 1.0, 1.0),
                Vec3::new(-1.0, 1.0, 1.0),
            ],
            Vec3::Z,
        ),
        (
            [
                Vec3::new(1.0, -1.0, -1.0),
                Vec3::new(-1.0, -1.0, -1.0),
                Vec3::new(-1.0, 1.0, -1.0),
                Vec3::new(1.0, 1.0, -1.0),
            ],
            Vec3::NEG_Z,
        ),
        (
            [
                Vec3::new(-1.0, 1.0, 1.0),
                Vec3::new(1.0, 1.0, 1.0),
                Vec3::new(1.0, 1.0, -1.0),
                Vec3::new(-1.0, 1.0, -1.0),
            ],
            Vec3::Y,
        ),
        (
            [
                Vec3::new(-1.0, -1.0, -1.0),
                Vec3::new(1.0, -1.0, -1.0),
                Vec3::new(1.0, -1.0, 1.0),
                Vec3::new(-1.0, -1.0, 1.0),
            ],
            Vec3::NEG_Y,
        ),
        (
            [
                Vec3::new(1.0, -1.0, 1.0),
                Vec3::new(1.0, -1.0, -1.0),
                Vec3::new(1.0, 1.0, -1.0),
                Vec3::new(1.0, 1.0, 1.0),
            ],
            Vec3::X,
        ),
        (
            [
                Vec3::new(-1.0, -1.0, -1.0),
                Vec3::new(-1.0, -1.0, 1.0),
                Vec3::new(-1.0, 1.0, 1.0),
                Vec3::new(-1.0, 1.0, -1.0),
            ],
            Vec3::NEG_X,
        ),
    ];
    for (corners, n) in faces {
        let base = vertices.len() as u32;
        let wn = xform.transform_vector3(n).normalize_or_zero();
        for c in corners {
            let wp = xform.transform_point3(center + c * half);
            vertices.push(SkinnedVertex {
                pos: wp.to_array(),
                normal: wn.to_array(),
                color,
                joints: [joint_idx, 0, 0, 0],
                weights: [1.0, 0.0, 0.0, 0.0],
                mat_id,
                _pad: [0; 3],
            });
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

/// Architectural chamfered box (6 inset faces + 12 beveled edge strips + 8 corner facets)
/// so key & rim lights catch crisp specular edge lines instead of raw flat greybox silhouettes.
#[allow(clippy::too_many_arguments)]
fn push_beveled_box(
    vertices: &mut Vec<SkinnedVertex>,
    indices: &mut Vec<u32>,
    xform: Mat4,
    center: Vec3,
    half: Vec3,
    color: [f32; 3],
    joint_idx: u32,
    mat_id: u32,
) {
    let min_h = half.x.min(half.y).min(half.z);
    let b = (min_h * 0.10).clamp(0.003, 0.024).min(min_h * 0.35);
    let i = half - Vec3::splat(b);

    let mut push_tri = |a: Vec3, bb: Vec3, c: Vec3| {
        let wa = xform.transform_point3(center + a);
        let wb = xform.transform_point3(center + bb);
        let wc = xform.transform_point3(center + c);
        let wn = (wb - wa).cross(wc - wa).normalize_or_zero();
        let base = vertices.len() as u32;
        for p in [wa, wb, wc] {
            vertices.push(SkinnedVertex {
                pos: p.to_array(),
                normal: wn.to_array(),
                color,
                joints: [joint_idx, 0, 0, 0],
                weights: [1.0, 0.0, 0.0, 0.0],
                mat_id,
                _pad: [0; 3],
            });
        }
        indices.extend_from_slice(&[base, base + 1, base + 2]);
    };
    let mut push_quad = |p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3, out_hint: Vec3| {
        if (p1 - p0).cross(p2 - p0).dot(out_hint) >= 0.0 {
            push_tri(p0, p1, p2);
            push_tri(p0, p2, p3);
        } else {
            push_tri(p0, p2, p1);
            push_tri(p0, p3, p2);
        }
    };

    // Helper: 3 vertices around each octant corner `(sx, sy, sz)` belonging to the X, Y, Z main faces
    let vx = |sx: f32, sy: f32, sz: f32| Vec3::new(sx * half.x, sy * i.y, sz * i.z);
    let vy = |sx: f32, sy: f32, sz: f32| Vec3::new(sx * i.x, sy * half.y, sz * i.z);
    let vz = |sx: f32, sy: f32, sz: f32| Vec3::new(sx * i.x, sy * i.y, sz * half.z);

    // 6 main inset faces (outward CCW guaranteed)
    push_quad(
        vz(-1.0, -1.0, 1.0),
        vz(1.0, -1.0, 1.0),
        vz(1.0, 1.0, 1.0),
        vz(-1.0, 1.0, 1.0),
        Vec3::Z,
    );
    push_quad(
        vz(1.0, -1.0, -1.0),
        vz(-1.0, -1.0, -1.0),
        vz(-1.0, 1.0, -1.0),
        vz(1.0, 1.0, -1.0),
        Vec3::NEG_Z,
    );
    push_quad(
        vy(-1.0, 1.0, 1.0),
        vy(1.0, 1.0, 1.0),
        vy(1.0, 1.0, -1.0),
        vy(-1.0, 1.0, -1.0),
        Vec3::Y,
    );
    push_quad(
        vy(-1.0, -1.0, -1.0),
        vy(1.0, -1.0, -1.0),
        vy(1.0, -1.0, 1.0),
        vy(-1.0, -1.0, 1.0),
        Vec3::NEG_Y,
    );
    push_quad(
        vx(1.0, -1.0, 1.0),
        vx(1.0, -1.0, -1.0),
        vx(1.0, 1.0, -1.0),
        vx(1.0, 1.0, 1.0),
        Vec3::X,
    );
    push_quad(
        vx(-1.0, -1.0, -1.0),
        vx(-1.0, -1.0, 1.0),
        vx(-1.0, 1.0, 1.0),
        vx(-1.0, 1.0, -1.0),
        Vec3::NEG_X,
    );

    // 12 beveled edge strips (outward orientation guaranteed by dot product)
    push_quad(
        vz(1.0, -1.0, 1.0),
        vx(1.0, -1.0, 1.0),
        vx(1.0, 1.0, 1.0),
        vz(1.0, 1.0, 1.0),
        Vec3::new(1.0, 0.0, 1.0),
    );
    push_quad(
        vx(1.0, -1.0, -1.0),
        vz(1.0, -1.0, -1.0),
        vz(1.0, 1.0, -1.0),
        vx(1.0, 1.0, -1.0),
        Vec3::new(1.0, 0.0, -1.0),
    );
    push_quad(
        vz(-1.0, -1.0, -1.0),
        vx(-1.0, -1.0, -1.0),
        vx(-1.0, 1.0, -1.0),
        vz(-1.0, 1.0, -1.0),
        Vec3::new(-1.0, 0.0, -1.0),
    );
    push_quad(
        vx(-1.0, -1.0, 1.0),
        vz(-1.0, -1.0, 1.0),
        vz(-1.0, 1.0, 1.0),
        vx(-1.0, 1.0, 1.0),
        Vec3::new(-1.0, 0.0, 1.0),
    );
    push_quad(
        vz(-1.0, 1.0, 1.0),
        vz(1.0, 1.0, 1.0),
        vy(1.0, 1.0, 1.0),
        vy(-1.0, 1.0, 1.0),
        Vec3::new(0.0, 1.0, 1.0),
    );
    push_quad(
        vy(-1.0, 1.0, -1.0),
        vy(1.0, 1.0, -1.0),
        vz(1.0, 1.0, -1.0),
        vz(-1.0, 1.0, -1.0),
        Vec3::new(0.0, 1.0, -1.0),
    );
    push_quad(
        vy(-1.0, -1.0, 1.0),
        vy(1.0, -1.0, 1.0),
        vz(1.0, -1.0, 1.0),
        vz(-1.0, -1.0, 1.0),
        Vec3::new(0.0, -1.0, 1.0),
    );
    push_quad(
        vz(-1.0, -1.0, -1.0),
        vz(1.0, -1.0, -1.0),
        vy(1.0, -1.0, -1.0),
        vy(-1.0, -1.0, -1.0),
        Vec3::new(0.0, -1.0, -1.0),
    );
    push_quad(
        vx(1.0, 1.0, 1.0),
        vx(1.0, 1.0, -1.0),
        vy(1.0, 1.0, -1.0),
        vy(1.0, 1.0, 1.0),
        Vec3::new(1.0, 1.0, 0.0),
    );
    push_quad(
        vy(-1.0, 1.0, 1.0),
        vy(-1.0, 1.0, -1.0),
        vx(-1.0, 1.0, -1.0),
        vx(-1.0, 1.0, 1.0),
        Vec3::new(-1.0, 1.0, 0.0),
    );
    push_quad(
        vy(1.0, -1.0, 1.0),
        vy(1.0, -1.0, -1.0),
        vx(1.0, -1.0, -1.0),
        vx(1.0, -1.0, 1.0),
        Vec3::new(1.0, -1.0, 0.0),
    );
    push_quad(
        vx(-1.0, -1.0, 1.0),
        vx(-1.0, -1.0, -1.0),
        vy(-1.0, -1.0, -1.0),
        vy(-1.0, -1.0, 1.0),
        Vec3::new(-1.0, -1.0, 0.0),
    );

    // 8 corner bevel triangles (oriented outward using octant sign)
    for sx in [-1.0_f32, 1.0] {
        for sy in [-1.0_f32, 1.0] {
            for sz in [-1.0_f32, 1.0] {
                let a = vx(sx, sy, sz);
                let bb = vy(sx, sy, sz);
                let c = vz(sx, sy, sz);
                let out_dir = Vec3::new(sx, sy, sz);
                if (bb - a).cross(c - a).dot(out_dir) >= 0.0 {
                    push_tri(a, bb, c);
                } else {
                    push_tri(a, c, bb);
                }
            }
        }
    }
}

/// Faceted diamond-section martial blade (double-edged sword / spearhead with central spine ridge).
#[allow(clippy::too_many_arguments)]
fn push_diamond_blade(
    vertices: &mut Vec<SkinnedVertex>,
    indices: &mut Vec<u32>,
    xform: Mat4,
    z0: f32,
    z_tip: f32,
    w0: f32,
    t0: f32,
    w_mid: f32,
    t_mid: f32,
    color: [f32; 3],
    joint_idx: u32,
    mat_id: u32,
) {
    let z_mid = z0 + (z_tip - z0) * 0.78;
    let ring = |z: f32, w: f32, t: f32| -> [Vec3; 4] {
        [
            Vec3::new(w, 0.0, z),  // right cutting edge
            Vec3::new(0.0, t, z),  // top central spine
            Vec3::new(-w, 0.0, z), // left cutting edge
            Vec3::new(0.0, -t, z), // bottom central spine
        ]
    };
    let r0 = ring(z0, w0, t0);
    let r1 = ring(z_mid, w_mid, t_mid);
    let tip = Vec3::new(0.0, 0.0, z_tip);
    let base_c = Vec3::new(0.0, 0.0, z0);

    let mut push_tri = |a: Vec3, b: Vec3, c: Vec3| {
        let wa = xform.transform_point3(a);
        let wb = xform.transform_point3(b);
        let wc = xform.transform_point3(c);
        let wn = (wb - wa).cross(wc - wa).normalize_or_zero();
        let base = vertices.len() as u32;
        for p in [wa, wb, wc] {
            vertices.push(SkinnedVertex {
                pos: p.to_array(),
                normal: wn.to_array(),
                color,
                joints: [joint_idx, 0, 0, 0],
                weights: [1.0, 0.0, 0.0, 0.0],
                mat_id,
                _pad: [0; 3],
            });
        }
        indices.extend_from_slice(&[base, base + 1, base + 2]);
    };

    for k in 0..4 {
        let kn = (k + 1) % 4;
        // Outward CCW facets (normals point radially away from blade axis)
        push_tri(r0[k], r1[kn], r1[k]);
        push_tri(r0[k], r0[kn], r1[kn]);
        push_tri(r1[k], r1[kn], tip);
        push_tri(base_c, r0[k], r0[kn]);
    }
}

#[allow(clippy::too_many_arguments)]
fn push_ellipsoid(
    vertices: &mut Vec<SkinnedVertex>,
    indices: &mut Vec<u32>,
    xform: Mat4,
    center: Vec3,
    radii: Vec3,
    color: [f32; 3],
    joint_idx: u32,
    mat_id: u32,
    stacks: u32,
    slices: u32,
) {
    let base = vertices.len() as u32;
    for i in 0..=stacks {
        let phi = (i as f32 / stacks as f32) * PI;
        let sin_p = phi.sin();
        let cos_p = phi.cos();
        for j in 0..=slices {
            let theta = (j as f32 / slices as f32) * 2.0 * PI;
            let dir = Vec3::new(sin_p * theta.cos(), cos_p, sin_p * theta.sin());
            let local_pos = center + dir * radii;
            let local_n = Vec3::new(dir.x / radii.x, dir.y / radii.y, dir.z / radii.z).normalize();
            let wp = xform.transform_point3(local_pos);
            let wn = xform.transform_vector3(local_n).normalize_or_zero();
            vertices.push(SkinnedVertex {
                pos: wp.to_array(),
                normal: wn.to_array(),
                color,
                joints: [joint_idx, 0, 0, 0],
                weights: [1.0, 0.0, 0.0, 0.0],
                mat_id,
                _pad: [0; 3],
            });
        }
    }
    let stride = slices + 1;
    for i in 0..stacks {
        for j in 0..slices {
            let a = base + i * stride + j;
            let b = a + stride;
            indices.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn push_tapered_capsule(
    vertices: &mut Vec<SkinnedVertex>,
    indices: &mut Vec<u32>,
    xform: Mat4,
    a: Vec3,
    b: Vec3,
    r_a: f32,
    r_b: f32,
    color: [f32; 3],
    joint_idx: u32,
    mat_id: u32,
    segs: u32,
) {
    let axis = b - a;
    let len = axis.length();
    if len < 1e-5 {
        return;
    }
    let dir = axis / len;
    let up = if dir.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    let t1 = dir.cross(up).normalize();
    let t2 = dir.cross(t1).normalize();
    let rings = 6u32;
    let base = vertices.len() as u32;
    for i in 0..=rings {
        let f = i as f32 / rings as f32;
        let bulge = 1.0 + 0.08 * (f * PI).sin();
        let rad = (r_a + (r_b - r_a) * f) * bulge;
        let center = a.lerp(b, f);
        let slope = (r_a - r_b) / len;
        for j in 0..=segs {
            let theta = (j as f32 / segs as f32) * 2.0 * PI;
            let radial = t1 * theta.cos() + t2 * theta.sin();
            let lp = center + radial * rad;
            let ln = (radial + dir * slope).normalize();
            let wp = xform.transform_point3(lp);
            let wn = xform.transform_vector3(ln).normalize_or_zero();
            vertices.push(SkinnedVertex {
                pos: wp.to_array(),
                normal: wn.to_array(),
                color,
                joints: [joint_idx, 0, 0, 0],
                weights: [1.0, 0.0, 0.0, 0.0],
                mat_id,
                _pad: [0; 3],
            });
        }
    }
    let stride = segs + 1;
    for i in 0..rings {
        for j in 0..segs {
            let p0 = base + i * stride + j;
            let p1 = p0 + stride;
            indices.extend_from_slice(&[p0, p0 + 1, p1, p0 + 1, p1 + 1, p1]);
        }
    }
    push_ellipsoid(
        vertices,
        indices,
        xform,
        a,
        Vec3::splat(r_a),
        color,
        joint_idx,
        mat_id,
        6,
        segs,
    );
    push_ellipsoid(
        vertices,
        indices,
        xform,
        b,
        Vec3::splat(r_b),
        color,
        joint_idx,
        mat_id,
        6,
        segs,
    );
}
