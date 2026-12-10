use bytemuck::cast_slice;
use glam::{Mat4, Quat, Vec3};
use misen_core::MisenError;
use misen_rig::{SceneEvaluator, SceneMesh, STAGE_ROOT_BONE};
use serde_json::json;
use std::fs::File;
use std::io::Write;
use std::path::Path;

fn pad4(buf: &mut Vec<u8>, fill: u8) {
    while buf.len() % 4 != 0 {
        buf.push(fill);
    }
}

/// Export the complete animated previz scene (all actors, props, stage boxes, skinned skeletal
/// animation, and animated cinema camera) to a spec-compliant binary glTF 2.0 (`.glb`) file
/// ready for direct import into Blender, Unreal Engine, or Three.js.
pub fn export_animated_glb(
    mesh: &SceneMesh,
    eval: &SceneEvaluator,
    fps: u32,
    out_path: &Path,
) -> Result<(), MisenError> {
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    if mesh.vertices.is_empty() || mesh.indices.is_empty() {
        return Err(MisenError::Render(
            "cannot export GLB: scene mesh has no geometry".into(),
        ));
    }

    let ir = eval.ir();
    let fps = fps.max(1);
    let duration = ir.total_duration();
    let aspect = ir.stage.aspect.ratio();
    let num_frames = (duration * fps as f32).round().max(2.0) as usize;

    // Collect compact set of actually referenced bone indices (e.g. 0..106 + STAGE_ROOT_BONE)
    let mut used_bones: Vec<u32> = Vec::new();
    let mut bone_remap = vec![0u16; STAGE_ROOT_BONE as usize + 1];
    let mut seen = vec![false; STAGE_ROOT_BONE as usize + 1];
    for v in &mesh.vertices {
        for &j in &v.joints {
            let ju = j as usize;
            if ju < seen.len() && !seen[ju] {
                seen[ju] = true;
                bone_remap[ju] = used_bones.len() as u16;
                used_bones.push(j);
            }
        }
    }
    if used_bones.is_empty() {
        used_bones.push(0);
    }
    let joint_count = used_bones.len();

    // Build flat vertex attribute arrays
    let v_count = mesh.vertices.len();
    let mut positions = Vec::with_capacity(v_count);
    let mut normals = Vec::with_capacity(v_count);
    let mut colors = Vec::with_capacity(v_count);
    let mut joints_u16 = Vec::with_capacity(v_count);
    let mut weights = Vec::with_capacity(v_count);
    let mut min_p = if v_count == 0 {
        Vec3::ZERO
    } else {
        Vec3::splat(f32::MAX)
    };
    let mut max_p = if v_count == 0 {
        Vec3::ZERO
    } else {
        Vec3::splat(f32::MIN)
    };

    for v in &mesh.vertices {
        let p = Vec3::from_array(v.pos);
        min_p = min_p.min(p);
        max_p = max_p.max(p);
        positions.push(v.pos);
        normals.push(v.normal);
        // glTF 2.0 COLOR_0 expects linear RGB; Misen vertex colors are sRGB
        colors.push([
            v.color[0].clamp(0.0, 1.0).powf(2.2),
            v.color[1].clamp(0.0, 1.0).powf(2.2),
            v.color[2].clamp(0.0, 1.0).powf(2.2),
        ]);
        let remap = |j: u32| -> u16 { bone_remap.get(j as usize).copied().unwrap_or(0) };
        joints_u16.push([
            remap(v.joints[0]),
            remap(v.joints[1]),
            remap(v.joints[2]),
            remap(v.joints[3]),
        ]);
        weights.push(v.weights);
    }

    // Sample keyframes for all used joints + camera
    let mut times = Vec::with_capacity(num_frames);
    let mut joint_t: Vec<Vec<[f32; 3]>> = vec![Vec::with_capacity(num_frames); joint_count];
    let mut joint_r: Vec<Vec<[f32; 4]>> = vec![Vec::with_capacity(num_frames); joint_count];
    let mut joint_s: Vec<Vec<[f32; 3]>> = vec![Vec::with_capacity(num_frames); joint_count];
    let mut cam_t: Vec<[f32; 3]> = Vec::with_capacity(num_frames);
    let mut cam_r: Vec<[f32; 4]> = Vec::with_capacity(num_frames);
    let mut first_fov = 0.7_f32;

    let mut prev_cam_r: Option<Quat> = None;
    let mut prev_joint_r: Vec<Option<Quat>> = vec![None; joint_count];

    for f in 0..num_frames {
        let t = if duration > 1e-4 {
            (f as f32 / fps as f32).min(duration)
        } else {
            f as f32 / fps as f32
        };
        times.push(t);
        let state = eval.eval_frame(t, aspect);
        if f == 0 {
            first_fov = state.camera.fov_y_rad;
        }
        // Camera node world transform is inverse of view matrix (glTF cameras look down -Z)
        let cam_world = state.camera.view_matrix().inverse();
        let (_, cr, ct) = cam_world.to_scale_rotation_translation();
        let mut cr_norm = cr.normalize();
        if let Some(prev) = prev_cam_r {
            if prev.dot(cr_norm) < 0.0 {
                cr_norm = -cr_norm;
            }
        }
        prev_cam_r = Some(cr_norm);
        cam_t.push(ct.to_array());
        cam_r.push(cr_norm.to_array());

        for (local_j, &palette_j) in used_bones.iter().enumerate() {
            let m = state.bone_palette[palette_j as usize];
            let (s, r, tr) = m.to_scale_rotation_translation();
            let mut r = if r.is_finite() {
                r.normalize()
            } else {
                Quat::IDENTITY
            };
            if let Some(prev) = prev_joint_r[local_j] {
                if prev.dot(r) < 0.0 {
                    r = -r;
                }
            }
            prev_joint_r[local_j] = Some(r);
            let s = if s.is_finite() { s } else { Vec3::ONE };
            let tr = if tr.is_finite() { tr } else { Vec3::ZERO };
            joint_t[local_j].push(tr.to_array());
            joint_r[local_j].push(r.to_array());
            joint_s[local_j].push(s.to_array());
        }
    }

    // Pack binary buffer + bufferViews + accessors
    let mut bin: Vec<u8> = Vec::with_capacity(v_count * 64 + num_frames * joint_count * 44);
    let mut buffer_views = Vec::new();
    let mut accessors = Vec::new();

    let mut push_bv = |bytes: &[u8], target: Option<u32>| -> usize {
        pad4(&mut bin, 0);
        let offset = bin.len();
        bin.extend_from_slice(bytes);
        let idx = buffer_views.len();
        let mut obj = json!({
            "buffer": 0,
            "byteOffset": offset,
            "byteLength": bytes.len(),
        });
        if let Some(t) = target {
            obj["target"] = json!(t);
        }
        buffer_views.push(obj);
        idx
    };

    // Geometry accessors (0..5)
    let bv_pos = push_bv(cast_slice(&positions), Some(34962));
    let acc_pos = accessors.len();
    accessors.push(json!({
        "bufferView": bv_pos, "componentType": 5126, "count": v_count, "type": "VEC3",
        "min": min_p.to_array(), "max": max_p.to_array()
    }));

    let bv_nrm = push_bv(cast_slice(&normals), Some(34962));
    let acc_nrm = accessors.len();
    accessors.push(json!({
        "bufferView": bv_nrm, "componentType": 5126, "count": v_count, "type": "VEC3"
    }));

    let bv_col = push_bv(cast_slice(&colors), Some(34962));
    let acc_col = accessors.len();
    accessors.push(json!({
        "bufferView": bv_col, "componentType": 5126, "count": v_count, "type": "VEC3"
    }));

    let bv_jnt = push_bv(cast_slice(&joints_u16), Some(34962));
    let acc_jnt = accessors.len();
    accessors.push(json!({
        "bufferView": bv_jnt, "componentType": 5123, "count": v_count, "type": "VEC4"
    }));

    let bv_wgt = push_bv(cast_slice(&weights), Some(34962));
    let acc_wgt = accessors.len();
    accessors.push(json!({
        "bufferView": bv_wgt, "componentType": 5126, "count": v_count, "type": "VEC4"
    }));

    let bv_idx = push_bv(cast_slice(&mesh.indices), Some(34963));
    let acc_idx = accessors.len();
    accessors.push(json!({
        "bufferView": bv_idx, "componentType": 5125, "count": mesh.indices.len(), "type": "SCALAR"
    }));

    // Identity inverse bind matrices (since joint nodes directly carry World * IBM)
    let ibms: Vec<[[f32; 4]; 4]> = vec![Mat4::IDENTITY.to_cols_array_2d(); joint_count];
    let bv_ibm = push_bv(cast_slice(&ibms), None);
    let acc_ibm = accessors.len();
    accessors.push(json!({
        "bufferView": bv_ibm, "componentType": 5126, "count": joint_count, "type": "MAT4"
    }));

    // Shared animation timestamps accessor
    let bv_time = push_bv(cast_slice(&times), None);
    let acc_time = accessors.len();
    accessors.push(json!({
        "bufferView": bv_time, "componentType": 5126, "count": num_frames, "type": "SCALAR",
        "min": [times[0]], "max": [*times.last().unwrap_or(&duration)]
    }));

    // Nodes: 0 = SkinnedSceneMesh, 1 = MisenCamera, 2..2+joint_count = BoneNodes
    let mut nodes = vec![
        json!({ "name": "MisenScene", "mesh": 0, "skin": 0 }),
        json!({
            "name": "MisenCamera",
            "camera": 0,
            "translation": cam_t[0],
            "rotation": cam_r[0]
        }),
    ];
    let mut joint_node_indices = Vec::with_capacity(joint_count);
    let mut scene_root_nodes = vec![0usize, 1usize];

    let mut samplers = Vec::new();
    let mut channels = Vec::new();

    // Camera animation channels
    let bv_ct = push_bv(cast_slice(&cam_t), None);
    let acc_ct = accessors.len();
    accessors.push(
        json!({"bufferView": bv_ct, "componentType": 5126, "count": num_frames, "type": "VEC3"}),
    );
    let s_ct = samplers.len();
    samplers.push(json!({"input": acc_time, "output": acc_ct, "interpolation": "LINEAR"}));
    channels.push(json!({"sampler": s_ct, "target": {"node": 1, "path": "translation"}}));

    let bv_cr = push_bv(cast_slice(&cam_r), None);
    let acc_cr = accessors.len();
    accessors.push(
        json!({"bufferView": bv_cr, "componentType": 5126, "count": num_frames, "type": "VEC4"}),
    );
    let s_cr = samplers.len();
    samplers.push(json!({"input": acc_time, "output": acc_cr, "interpolation": "LINEAR"}));
    channels.push(json!({"sampler": s_cr, "target": {"node": 1, "path": "rotation"}}));

    // Joint nodes + baked animation channels
    for j in 0..joint_count {
        let node_idx = nodes.len();
        joint_node_indices.push(node_idx);
        scene_root_nodes.push(node_idx);
        nodes.push(json!({
            "name": format!("bone_{}", used_bones[j]),
            "translation": joint_t[j][0],
            "rotation": joint_r[j][0],
            "scale": joint_s[j][0],
        }));

        // Skip animation channels for static STAGE_ROOT_BONE
        if used_bones[j] == STAGE_ROOT_BONE {
            continue;
        }

        let bv_jt = push_bv(cast_slice(&joint_t[j]), None);
        let acc_jt = accessors.len();
        accessors.push(json!({"bufferView": bv_jt, "componentType": 5126, "count": num_frames, "type": "VEC3"}));
        let st = samplers.len();
        samplers.push(json!({"input": acc_time, "output": acc_jt, "interpolation": "LINEAR"}));
        channels.push(json!({"sampler": st, "target": {"node": node_idx, "path": "translation"}}));

        let bv_jr = push_bv(cast_slice(&joint_r[j]), None);
        let acc_jr = accessors.len();
        accessors.push(json!({"bufferView": bv_jr, "componentType": 5126, "count": num_frames, "type": "VEC4"}));
        let sr = samplers.len();
        samplers.push(json!({"input": acc_time, "output": acc_jr, "interpolation": "LINEAR"}));
        channels.push(json!({"sampler": sr, "target": {"node": node_idx, "path": "rotation"}}));

        let bv_js = push_bv(cast_slice(&joint_s[j]), None);
        let acc_js = accessors.len();
        accessors.push(json!({"bufferView": bv_js, "componentType": 5126, "count": num_frames, "type": "VEC3"}));
        let ss = samplers.len();
        samplers.push(json!({"input": acc_time, "output": acc_js, "interpolation": "LINEAR"}));
        channels.push(json!({"sampler": ss, "target": {"node": node_idx, "path": "scale"}}));
    }

    pad4(&mut bin, 0);

    let gltf_json = json!({
        "asset": { "version": "2.0", "generator": concat!("misen ", env!("CARGO_PKG_VERSION")) },
        "scene": 0,
        "scenes": [{ "name": "MisenPreviz", "nodes": scene_root_nodes }],
        "nodes": nodes,
        "cameras": [{
            "name": "MisenCamera",
            "type": "perspective",
            "perspective": {
                "aspectRatio": aspect,
                "yfov": first_fov,
                "znear": 0.1,
                "zfar": 60.0
            }
        }],
        "materials": [{
            "name": "ClayPreviz",
            "pbrMetallicRoughness": {
                "baseColorFactor": [1.0, 1.0, 1.0, 1.0],
                "metallicFactor": 0.05,
                "roughnessFactor": 0.78
            }
        }],
        "meshes": [{
            "name": "MisenSceneMesh",
            "primitives": [{
                "attributes": {
                    "POSITION": acc_pos,
                    "NORMAL": acc_nrm,
                    "COLOR_0": acc_col,
                    "JOINTS_0": acc_jnt,
                    "WEIGHTS_0": acc_wgt
                },
                "indices": acc_idx,
                "material": 0
            }]
        }],
        "skins": [{
            "name": "MisenSkin",
            "inverseBindMatrices": acc_ibm,
            "joints": joint_node_indices
        }],
        "animations": [{
            "name": "MisenPrevizTake",
            "samplers": samplers,
            "channels": channels
        }],
        "accessors": accessors,
        "bufferViews": buffer_views,
        "buffers": [{ "byteLength": bin.len() }]
    });

    let mut json_bytes = serde_json::to_vec(&gltf_json)
        .map_err(|e| MisenError::Render(format!("serialize glb json: {e}")))?;
    pad4(&mut json_bytes, b' ');

    let total_len = (12 + 8 + json_bytes.len() + 8 + bin.len()) as u32;
    let mut f = File::create(out_path)?;
    f.write_all(&0x46546C67u32.to_le_bytes())?; // 'glTF'
    f.write_all(&2u32.to_le_bytes())?;
    f.write_all(&total_len.to_le_bytes())?;

    f.write_all(&(json_bytes.len() as u32).to_le_bytes())?;
    f.write_all(&0x4E4F534Au32.to_le_bytes())?; // 'JSON'
    f.write_all(&json_bytes)?;

    f.write_all(&(bin.len() as u32).to_le_bytes())?;
    f.write_all(&0x004E4942u32.to_le_bytes())?; // 'BIN\0'
    f.write_all(&bin)?;

    Ok(())
}
