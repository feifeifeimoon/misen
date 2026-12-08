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

    let depth_nonzero = r0
        .depth
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] > 40)
        .count();
    assert!(
        depth_nonzero > 500,
        "expected visible mannequin in depth pass, got {depth_nonzero} px"
    );

    // Verify animated .glb export is valid binary glTF 2.0
    let tmp_glb = std::env::temp_dir().join("misen_smoke_export.glb");
    let _ = std::fs::remove_file(&tmp_glb);
    export_animated_glb(&assets.mesh, &eval, 15, &tmp_glb).expect("export glb");
    let glb_bytes = std::fs::read(&tmp_glb).expect("read exported glb");
    assert_eq!(&glb_bytes[0..4], b"glTF");
    assert!(glb_bytes.len() > 20_000);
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
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] > 18 || p[1] > 18 || p[2] > 18)
        .count();
    assert!(
        non_black > 500,
        "expected visible 3-actor velocity-blurred noir frame, got {non_black} lit px"
    );
}
