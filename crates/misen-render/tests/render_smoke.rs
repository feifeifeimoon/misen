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
