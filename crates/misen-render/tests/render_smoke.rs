use misen_core::AssetRegistry;
use misen_lang::parse_misen;
use misen_render::{export_animated_glb, HeadlessRenderer};
use misen_rig::{load_scene_assets, DefaultMotionProvider, SceneEvaluator};

#[test]
fn ping_pong_mrt_renders_non_blank_clay_depth_normal_and_exports_valid_glb() {
    let src = r#"
stage = cyclorama(grey=0.84) | light(preset=rembrandt) | box(at=(-2.0, 1.5, 0.0), size=(0.4, 3.0, 8.0))
hero  = mannequin("female") | equip("sword", hand=right) | act("Sword_Idle", dur=0.5, hand_pose=fist) | act("Sword_Attack", dur=0.5, blend=0.2)
shot1 = cam(lens=50) | frame(hero, shot=ms, side=front_right) | cut(dur=1.0)
"#;
    let ir = parse_misen(src).expect("parse");
    let reg = AssetRegistry::new(".");
    let assets =
        load_scene_assets(&ir.stage, &ir.actors, &reg).expect("load bundled 53-bone assets");
    let prov = DefaultMotionProvider::new(&reg);
    let eval = SceneEvaluator::compile_with_rigs(ir, assets.actor_rigs, &prov).expect("compile");

    let renderer =
        HeadlessRenderer::new(&assets.mesh, 320, 180, &eval.ir().stage).expect("gpu init");
    let aspect = 320.0 / 180.0;

    let f0 = eval.eval_frame(0.2, aspect);
    let f1 = eval.eval_frame(0.6, aspect); // inside SLERP crossfade window!

    renderer.submit_frame(
        0,
        &f0.camera,
        &f0.bone_palette,
        &f0.actors,
        &eval.ir().stage,
        1.0,
        true,
        true,
    );
    renderer.submit_frame(
        1,
        &f1.camera,
        &f1.bone_palette,
        &f1.actors,
        &eval.ir().stage,
        1.0,
        true,
        true,
    );

    let r0 = renderer.read_slot(0, true, true);
    let r1 = renderer.read_slot(1, true, true);

    let expected = 320 * 180 * 4;
    assert_eq!(r0.clay.len(), expected);
    assert_eq!(r0.depth.len(), expected);
    assert_eq!(r0.normal.len(), expected);
    assert_eq!(r1.clay.len(), expected);

    let depth_nonzero = r0.depth.chunks_exact(4).filter(|p| p[0] > 40).count();
    assert!(
        depth_nonzero > 500,
        "expected visible mannequin in depth pass, got {depth_nonzero} px"
    );

    // Verify animated .glb export is valid binary glTF 2.0 with current generator version
    let tmp_glb = std::env::temp_dir().join("misen_smoke_export.glb");
    let _ = std::fs::remove_file(&tmp_glb);
    export_animated_glb(&assets.mesh, &eval, 15, &tmp_glb).expect("export glb");
    let glb_bytes = std::fs::read(&tmp_glb).expect("read exported glb");
    assert_eq!(&glb_bytes[0..4], b"glTF");
    assert!(glb_bytes.len() > 20_000);
    let json_len = u32::from_le_bytes(glb_bytes[12..16].try_into().unwrap()) as usize;
    let gltf_json: serde_json::Value =
        serde_json::from_slice(&glb_bytes[20..20 + json_len]).expect("valid glTF JSON chunk");
    assert_eq!(
        gltf_json["asset"]["generator"],
        concat!("misen ", env!("CARGO_PKG_VERSION"))
    );
    assert!(gltf_json["animations"][0]["channels"]
        .as_array()
        .map(|a| !a.is_empty())
        .unwrap_or(false));
    let _ = std::fs::remove_file(&tmp_glb);
}

#[test]
fn camera_damping_tau_disables_lag_on_dolly_zoom() {
    use misen_core::{Anchor, CameraMove, RangeVal, ShotSize, TargetRef};
    use misen_render::camera_damping_tau;

    let dz = CameraMove::DollyZoom {
        target: TargetRef::ActorAnchor {
            actor: "hero".into(),
            anchor: Anchor::Chest,
        },
        shot: ShotSize::Ms,
        lens: RangeVal {
            start: 24.0,
            end: 95.0,
        },
    };
    assert_eq!(
        camera_damping_tau(&dz),
        0.0,
        "DollyZoom must have zero camera position lag so FOV and eye distance stay locked"
    );

    let orb = CameraMove::Orbit {
        target: TargetRef::Point(glam::Vec3::ZERO),
        radius: 3.5,
        yaw: RangeVal {
            start: 0.0,
            end: 45.0,
        },
        height: 1.3,
    };
    assert!(camera_damping_tau(&orb) > 0.0);
}

#[test]
fn velocity_motion_blur_and_three_actor_architecture_render_cleanly() {
    let src = r#"
stage = cyclorama(grey=0.34, shadow=0.88)
      | aspect(2.39:1)
      | light(preset=rim_noir)
      | box(at=(-2.2, 2.2, -3.0), size=(0.5, 4.4, 0.5), grey=0.38)
      | box(at=(-2.2, 2.2,  3.0), size=(0.5, 4.4, 0.5), grey=0.38)
hero  = mannequin("male", at=(0.0, 0.0, -1.5)) | act("Sword_Attack", dur=1.0)
mid   = mannequin("male", at=(-0.3, 0.0, 0.2)) | act("Hit_Chest", dur=1.0)
boss  = mannequin("female", at=(0.4, 0.0, 2.4)) | equip("sword", hand=right) | act("Sword_Attack_RM", dur=1.0, root=in_place)
shot1 = cam(lens=62) | orbit((0.0, 1.1, 0.2), r=4.2, yaw=70..110, h=1.25) | cut(dur=1.0)
"#;
    let ir = parse_misen(src).expect("parse");
    let reg = AssetRegistry::new(".");
    let assets = load_scene_assets(&ir.stage, &ir.actors, &reg).expect("load");
    let prov = DefaultMotionProvider::new(&reg);
    let eval = SceneEvaluator::compile_with_rigs(ir, assets.actor_rigs, &prov).expect("compile");

    let renderer =
        HeadlessRenderer::new(&assets.mesh, 320, 134, &eval.ir().stage).expect("gpu init");
    let aspect = 320.0 / 134.0;
    let f0 = eval.eval_frame(0.30, aspect);
    let f1 = eval.eval_frame(0.333, aspect);

    // Must support velocity-buffer motion blur via submit_frame_with_motion!
    renderer.submit_frame_with_motion(
        0,
        &f1.camera,
        &f0.camera,
        &f1.bone_palette,
        &f0.bone_palette,
        &f1.actors,
        &eval.ir().stage,
        1.0,
        0.5,
        true,
        true,
    );
    let out = renderer.read_slot(0, true, true);
    assert_eq!(out.clay.len(), 320 * 134 * 4);
    let non_black = out
        .clay
        .chunks_exact(4)
        .filter(|p| p[0] > 18 || p[1] > 18 || p[2] > 18)
        .count();
    assert!(
        non_black > 500,
        "expected visible 3-actor velocity-blurred noir frame, got {non_black} lit px"
    );
}

#[test]
fn cloth_gpu_render_pose_guard_and_single_mp4_multi_pass_rejection() {
    use misen_render::{execute_render_job, find_ffmpeg, pose, PassKind, RenderJob};

    // 1. GPU cloth rendering with RGB garment color + wind + 180-deg rim_noir backlight (no NaN!)
    let src = r#"
stage = cyclorama(grey=0.40) | light(preset=rim_noir, yaw=180, pitch=20) | wind(speed=2.0)
hero  = mannequin("female") | wear("cloak", color=crimson) | act("baduanjin", dur=0.1, root=in_place)
shot1 = cam(lens=55) | static(at=(0, 1.2, 3.5), look=hero.chest) | cut(dur=0.1)
"#;
    let ir = parse_misen(src).expect("parse cloth scene");
    let reg = AssetRegistry::new(".");
    let assets = load_scene_assets(&ir.stage, &ir.actors, &reg).expect("load");
    let prov = DefaultMotionProvider::new(&reg);
    let eval = SceneEvaluator::compile_with_rigs(ir, assets.actor_rigs, &prov).expect("compile");

    let tmp_sheet = std::env::temp_dir().join("misen_cloth_smoke_sheet.png");
    let _ = std::fs::remove_file(&tmp_sheet);
    let summary = execute_render_job(RenderJob {
        mesh: &assets.mesh,
        eval: &eval,
        width: 256,
        height: 144,
        fps: 15,
        passes: vec![PassKind::Clay],
        sheet_path: Some(tmp_sheet.clone()),
        video_out: None,
        glb_out: None,
        ffmpeg_bin: None,
        motion_blur_samples: 1,
    })
    .expect("cloth sheet render should succeed");
    assert!(summary.sheet_ms.is_some());
    assert!(tmp_sheet.exists() && std::fs::metadata(&tmp_sheet).unwrap().len() > 2000);
    let _ = std::fs::remove_file(&tmp_sheet);

    // 2. Single .mp4 file with multiple passes must return an actionable error (never drop passes silently)
    let err = execute_render_job(RenderJob {
        mesh: &assets.mesh,
        eval: &eval,
        width: 256,
        height: 144,
        fps: 15,
        passes: vec![PassKind::Clay, PassKind::Depth],
        sheet_path: None,
        video_out: Some(std::env::temp_dir().join("should_fail.mp4")),
        glb_out: None,
        ffmpeg_bin: None,
        motion_blur_samples: 1,
    })
    .unwrap_err();
    assert_eq!(err.exit_code(), 2);

    // 3. Explicit nonexistent --ffmpeg path must return None (no silent fallback to PATH)
    assert!(find_ffmpeg(Some(std::path::Path::new(
        "nonexistent_misen_ffmpeg_binary_12345"
    )))
    .is_none());

    // 4. Pose zero-dimension safety (must not panic/underflow)
    let mut empty = Vec::new();
    let f = eval.eval_frame(0.1, 16.0 / 9.0);
    pose::render_pose_frame(&f.actors, &f.camera, 0, 0, &mut empty);
    let (gw, gh, _) = pose::compose_grid(&[], 0, 0, 0, 0, 0, 0, 0);
    assert_eq!((gw, gh), (0, 0));
}

#[test]
fn custom_msaa_resolve_and_per_vertex_cloth_motion_blur_work_end_to_end() {
    use misen_cloth::{SceneClothSimulator, SolverSettings};

    // Telephoto lens=65 + architectural wall triggers optical DoF in Pass 3b,
    // verifying that Pass 3a (motion blur) is preserved through Pass 3b (DoF)
    // and that custom 4x MSAA resolve preserves unit-length ControlNet normals.
    let src = r#"
stage = cyclorama(grey=0.45) | light(preset=rembrandt) | wind(speed=2.5) | box(at=(0.0, 1.5, -2.5), size=(4.0, 3.0, 0.3))
hero  = mannequin("female") | wear("cloak", color=crimson) | act("baduanjin", dur=0.2, root=in_place)
shot1 = cam(lens=65) | static(at=(0.0, 1.25, 3.2), look=hero.chest) | cut(dur=0.2)
"#;
    let ir = parse_misen(src).expect("parse");
    let reg = AssetRegistry::new(".");
    let assets = load_scene_assets(&ir.stage, &ir.actors, &reg).expect("load");
    let prov = DefaultMotionProvider::new(&reg);
    let eval = SceneEvaluator::compile_with_rigs(ir, assets.actor_rigs, &prov).expect("compile");

    let mut renderer =
        HeadlessRenderer::new(&assets.mesh, 256, 144, &eval.ir().stage).expect("gpu init");
    let mut sim = SceneClothSimulator::from_scene(eval.ir(), &eval, SolverSettings::default())
        .expect("cloth sim");
    renderer.init_cloth_buffers(sim.total_vertices(), &sim.build_indices());

    let aspect = 256.0 / 144.0;
    let f = eval.eval_frame(0.1, aspect);
    sim.step_to(&eval, f.world_t);
    let mut cloth_verts = Vec::new();
    sim.build_vertices(&mut cloth_verts);
    assert!(!cloth_verts.is_empty());

    // Synthetic lateral cloth velocity while camera & skeleton remain 100% static
    let shifted_prev_pos: Vec<[f32; 3]> = cloth_verts
        .iter()
        .map(|v| [v.pos[0] - 0.25, v.pos[1], v.pos[2]])
        .collect();
    renderer.upload_cloth_vertices_with_prev(&cloth_verts, &shifted_prev_pos);

    // Slot 0: shutter = 0.0 (Pass 3a skipped)
    renderer.submit_frame_with_motion(
        0,
        &f.camera,
        &f.camera,
        &f.bone_palette,
        &f.bone_palette,
        &f.actors,
        &eval.ir().stage,
        1.0,
        0.0,
        true,
        true,
    );
    // Slot 1: shutter = 0.6 (Pass 3a velocity motion blur -> Pass 3b DoF/SSAO/tonemap)
    renderer.submit_frame_with_motion(
        1,
        &f.camera,
        &f.camera,
        &f.bone_palette,
        &f.bone_palette,
        &f.actors,
        &eval.ir().stage,
        1.0,
        0.6,
        true,
        true,
    );

    let r_sharp = renderer.read_slot(0, true, true);
    let r_blur = renderer.read_slot(1, true, true);

    // 1. Verify custom 4x MSAA resolve preserves unit-length ControlNet normals (no silhouette averaging collapse)
    let mut short_normals = 0usize;
    for px in r_sharp.normal.chunks_exact(4) {
        let nx = px[0] as f32 / 127.5 - 1.0;
        let ny = px[1] as f32 / 127.5 - 1.0;
        let nz = px[2] as f32 / 127.5 - 1.0;
        let len = (nx * nx + ny * ny + nz * nz).sqrt();
        if len < 0.88 {
            short_normals += 1;
        }
    }
    assert_eq!(
        short_normals, 0,
        "custom 4x MSAA resolve should never produce averaged non-unit ControlNet normals, found {short_normals} px"
    );

    // 2. Verify per-vertex cloth motion blur visibly alters the rendered clay output even with DoF active
    let changed_px = r_sharp
        .clay
        .chunks_exact(4)
        .zip(r_blur.clay.chunks_exact(4))
        .filter(|(a, b)| {
            a[0].abs_diff(b[0]) > 4 || a[1].abs_diff(b[1]) > 4 || a[2].abs_diff(b[2]) > 4
        })
        .count();
    assert!(
        changed_px > 50,
        "expected per-vertex cloth motion blur to visibly blur moving garment under static camera + DoF, got only {changed_px} changed px"
    );
}
