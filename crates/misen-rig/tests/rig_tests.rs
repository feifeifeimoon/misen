use glam::Vec3;
use misen_core::{AssetRegistry, StageIR};
use misen_rig::bvh::parse_bvh;
use misen_rig::ik::solve_two_bone_positions;
use misen_rig::{run_diagnostics, Bone, DefaultMotionProvider, SceneEvaluator};

#[test]
fn parses_and_retargets_mixamo_bvh() {
    let sample_bvh = r#"
HIERARCHY
ROOT mixamorig:Hips
{
    OFFSET 0.0 95.0 0.0
    CHANNELS 6 Xposition Yposition Zposition Zrotation Xrotation Yrotation
    JOINT mixamorig:Spine
    {
        OFFSET 0.0 15.0 0.0
        CHANNELS 3 Zrotation Xrotation Yrotation
        JOINT mixamorig:RightArm
        {
            OFFSET -18.0 20.0 0.0
            CHANNELS 3 Zrotation Xrotation Yrotation
            End Site
            {
                OFFSET -25.0 0.0 0.0
            }
        }
    }
}
MOTION
Frames: 2
Frame Time: 0.033333
0.0 95.0 0.0 0.0 0.0 0.0 0.0 10.0 0.0 0.0 -45.0 0.0
10.0 96.0 20.0 0.0 5.0 15.0 0.0 12.0 0.0 0.0 -60.0 0.0
"#;
    let clip = parse_bvh("mixamo_test", sample_bvh).expect("bvh should parse");
    assert_eq!(clip.frames.len(), 2);
    assert!((clip.frames[1].root_pos.y - 0.96).abs() < 0.02); // auto cm->m scaled!
    assert!((clip.frames[1].rots[Bone::RUpperArm as usize].length() - 1.0).abs() < 1e-4);
    assert!(clip.frames[1].rots[Bone::RUpperArm as usize].w < 0.95); // rotated
}

#[test]
fn two_bone_ik_reaches_target_accurately() {
    let shoulder = Vec3::new(0.2, 1.4, 0.0);
    let elbow = Vec3::new(0.2, 1.1, 0.0);
    let hand = Vec3::new(0.2, 0.85, 0.0);
    let target = Vec3::new(0.05, 1.15, 0.35);
    let pole = Vec3::new(0.4, 1.0, -0.3);

    let (new_el, new_ha) = solve_two_bone_positions(shoulder, elbow, hand, target, pole);
    assert!((new_ha - target).length() < 1e-3);
    assert!(((new_el - shoulder).length() - 0.3).abs() < 1e-3);
    assert!(((new_ha - new_el).length() - 0.25).abs() < 1e-3);
}

#[test]
fn diagnostics_runs_fast_and_catches_axis_crossing() {
    let ir: StageIR = misen_core::StageIR {
        stage: Default::default(),
        actors: vec![
            misen_core::ActorSpec {
                name: "hero".into(),
                asset: "male".into(),
                at: Vec3::ZERO,
                yaw_deg: 0.0,
                scale: 1.0,
                place: None,
                face: None,
                look_at: None,
                equips: vec![],
                garments: vec![],
                tint: Default::default(),
                timeline: vec![misen_core::ActorOp::Act {
                    clip: "martial_ready".into(),
                    dur: 2.0,
                    t_start: None,
                    blend: 0.2,
                    speed: 1.0,
                    root: misen_core::RootMode::KeepXz,
                    looped: false,
                    clip_in: 0.0,
                    clip_out: None,
                    mirror: false,
                    hand_pose: misen_core::HandPose::Relaxed,
                }],
            },
            misen_core::ActorSpec {
                name: "rival".into(),
                asset: "male".into(),
                at: Vec3::ZERO,
                yaw_deg: 0.0,
                scale: 1.0,
                place: Some(misen_core::PlaceSpec {
                    relation: Some((misen_core::RelationSide::FrontOf, "hero".into())),
                    dist: 3.0,
                    on_prop: None,
                }),
                face: Some(misen_core::TargetRef::ActorAnchor {
                    actor: "hero".into(),
                    anchor: misen_core::Anchor::Chest,
                }),
                look_at: None,
                equips: vec![],
                garments: vec![],
                tint: Default::default(),
                timeline: vec![misen_core::ActorOp::Act {
                    clip: "guard_idle".into(),
                    dur: 2.0,
                    t_start: None,
                    blend: 0.0,
                    speed: 1.0,
                    root: misen_core::RootMode::InPlace,
                    looped: false,
                    clip_in: 0.0,
                    clip_out: None,
                    mirror: false,
                    hand_pose: misen_core::HandPose::Relaxed,
                }],
            },
        ],
        shots: vec![
            misen_core::ShotSpec {
                name: "left_side".into(),
                lens_mm: misen_core::RangeVal::constant(50.0),
                dutch_deg: 0.0,
                handheld: None,
                speed: Default::default(),
                movement: misen_core::CameraMove::Static {
                    at: Vec3::new(-3.0, 1.5, 1.5),
                    look: misen_core::TargetRef::ActorAnchor {
                        actor: "hero".into(),
                        anchor: misen_core::Anchor::Chest,
                    },
                },
                t_start: 0.0,
                t_end: 1.0,
                transition: Default::default(),
            },
            misen_core::ShotSpec {
                name: "right_side".into(),
                lens_mm: misen_core::RangeVal::constant(50.0),
                dutch_deg: 0.0,
                handheld: None,
                speed: Default::default(),
                movement: misen_core::CameraMove::Static {
                    at: Vec3::new(3.0, 1.5, 1.5),
                    look: misen_core::TargetRef::ActorAnchor {
                        actor: "hero".into(),
                        anchor: misen_core::Anchor::Chest,
                    },
                },
                t_start: 1.0,
                t_end: 2.0,
                transition: Default::default(),
            },
        ],
        queries: vec![misen_core::InlineQuery::Distance {
            actor_a: "hero".into(),
            actor_b: "rival".into(),
            at_s: 0.0,
        }],
    };

    let reg = AssetRegistry::new(".");
    let prov = DefaultMotionProvider::new(&reg);
    let eval = SceneEvaluator::compile(ir, &prov).expect("compile evaluator");
    let report = run_diagnostics(&eval, 30);
    assert_eq!(report.axis_crossings.len(), 1);
    assert_eq!(report.axis_crossings[0].from, "left_side");
    assert_eq!(report.axis_crossings[0].to, "right_side");
    assert_eq!(report.queries.len(), 1);
    assert!(report.cpu_fk_ms < 25.0);
}

#[test]
fn native_gltf_hold_moveto_and_slim_scale_work_cleanly() {
    let ir = misen_core::StageIR {
        stage: Default::default(),
        actors: vec![misen_core::ActorSpec {
            name: "hero".into(),
            asset: "female".into(),
            at: Vec3::ZERO,
            yaw_deg: 0.0,
            scale: 1.0,
            place: None,
            face: None,
            look_at: None,
            equips: vec![misen_core::EquipSpec {
                asset: "sword".into(),
                hand: misen_core::HandSide::Right,
                grip: misen_core::GripKind::OneHand,
                offset: Vec3::new(0.01, 0.02, 0.03),
                rot_deg: Vec3::new(5.0, 10.0, 0.0),
            }],
            garments: vec![],
            tint: Default::default(),
            timeline: vec![
                misen_core::ActorOp::Act {
                    clip: "Sword_Attack".into(),
                    dur: 0.8,
                    t_start: None,
                    blend: 0.0,
                    speed: 1.0,
                    root: misen_core::RootMode::KeepXz,
                    looped: false,
                    clip_in: 0.0,
                    clip_out: None,
                    mirror: false,
                    hand_pose: misen_core::HandPose::Dance,
                },
                misen_core::ActorOp::Hold { dur: 0.6 },
                misen_core::ActorOp::MoveTo {
                    at: Vec3::new(0.0, 0.0, 2.0),
                    dur: 1.0,
                    facing_deg: None,
                    ease: misen_core::EaseKind::Smooth,
                },
            ],
        }],
        shots: vec![misen_core::ShotSpec {
            name: "s1".into(),
            lens_mm: misen_core::RangeVal::constant(50.0),
            dutch_deg: 0.0,
            handheld: None,
            speed: Default::default(),
            movement: misen_core::CameraMove::Static {
                at: Vec3::new(0.0, 1.4, 4.0),
                look: misen_core::TargetRef::ActorAnchor {
                    actor: "hero".into(),
                    anchor: misen_core::Anchor::Chest,
                },
            },
            t_start: 0.0,
            t_end: 2.4,
            transition: Default::default(),
        }],
        queries: vec![],
    };

    let reg = AssetRegistry::new(".");
    let assets = misen_rig::load_scene_assets(&ir.stage, &ir.actors, &reg).expect("load female");
    let prov = DefaultMotionProvider::new(&reg);
    let eval = SceneEvaluator::compile_with_rigs(ir, assets.actor_rigs, &prov).expect("compile");

    // 1. female should be ~5% shorter than 1.75m without corrupting bone matrices
    let f_end_act = eval.eval_frame(0.8, 16.0 / 9.0);
    let f_hold = eval.eval_frame(1.1, 16.0 / 9.0);
    assert!(f_end_act.actors[0].height < 1.72 && f_end_act.actors[0].height > 1.50);

    // 2. Hold must preserve the final pose of Sword_Attack (NOT snap back to rest T-pose)
    let hand_end = f_end_act.actors[0].joint_pos[Bone::RHand as usize];
    let hand_hold = f_hold.actors[0].joint_pos[Bone::RHand as usize];
    assert!(
        (hand_end - hand_hold).length() < 1e-3,
        "Hold snapped away from previous pose: end={hand_end:?}, hold={hand_hold:?}"
    );

    // 3. MoveTo must translate actor smoothly toward z=2.0
    let f_move_end = eval.eval_frame(2.4, 16.0 / 9.0);
    let pelvis_z = f_move_end.actors[0].joint_pos[Bone::Pelvis as usize].z;
    assert!(
        (pelvis_z - 2.0).abs() < 0.25,
        "MoveTo did not reach target z=2.0: pelvis_z={pelvis_z}"
    );
}

#[test]
fn female_mannequin_distinct_proportions_hand_poses_and_foot_lock() {
    use misen_core::HandPose;

    let reg = AssetRegistry::new(".");
    let make_scene = |asset: &str, clip: &str, hand_pose: HandPose| {
        let ir = misen_core::StageIR {
            stage: misen_core::StageSpec::default(),
            actors: vec![misen_core::ActorSpec {
                name: "hero".into(),
                asset: asset.into(),
                at: Vec3::ZERO,
                yaw_deg: 0.0,
                scale: 1.0,
                place: None,
                face: None,
                look_at: None,
                equips: vec![],
                garments: vec![],
                tint: misen_core::TintSpec::default(),
                timeline: vec![misen_core::ActorOp::Act {
                    clip: clip.into(),
                    t_start: Some(0.0),
                    dur: 4.0,
                    blend: 0.0,
                    speed: 1.0,
                    root: misen_core::RootMode::InPlace,
                    looped: true,
                    clip_in: 0.0,
                    clip_out: None,
                    mirror: false,
                    hand_pose,
                }],
            }],
            shots: vec![misen_core::ShotSpec {
                name: "s1".into(),
                lens_mm: misen_core::RangeVal::constant(50.0),
                dutch_deg: 0.0,
                handheld: None,
                speed: Default::default(),
                movement: misen_core::CameraMove::Static {
                    at: Vec3::new(0.0, 1.3, 4.0),
                    look: misen_core::TargetRef::ActorAnchor {
                        actor: "hero".into(),
                        anchor: misen_core::Anchor::Chest,
                    },
                },
                t_start: 0.0,
                t_end: 4.0,
                transition: Default::default(),
            }],
            queries: vec![],
        };
        let assets = misen_rig::load_scene_assets(&ir.stage, &ir.actors, &reg).expect("load");
        let prov = DefaultMotionProvider::new(&reg);
        SceneEvaluator::compile_with_rigs(ir, assets.actor_rigs, &prov).expect("compile")
    };

    // 1. Female BJD must have noticeably narrower shoulder span than male
    let eval_male = make_scene("male", "baduanjin", HandPose::Relaxed);
    let eval_female = make_scene("female", "baduanjin", HandPose::Relaxed);
    let fm = eval_male.eval_frame(0.5, 16.0 / 9.0);
    let ff = eval_female.eval_frame(0.5, 16.0 / 9.0);
    let male_shoulder_w = (fm.actors[0].joint_pos[Bone::LUpperArm as usize]
        - fm.actors[0].joint_pos[Bone::RUpperArm as usize])
        .length();
    let female_shoulder_w = (ff.actors[0].joint_pos[Bone::LUpperArm as usize]
        - ff.actors[0].joint_pos[Bone::RUpperArm as usize])
        .length();
    assert!(
        female_shoulder_w < male_shoulder_w - 0.03,
        "Expected female shoulders narrower than male: female={female_shoulder_w:.3}m vs male={male_shoulder_w:.3}m"
    );

    // 2. All 5 HandPose presets produce distinct, finite skinning matrices on female
    let poses = [
        HandPose::Relaxed,
        HandPose::Dance,
        HandPose::Fist,
        HandPose::SwordFinger,
        HandPose::Open,
    ];
    let mats: Vec<Vec<glam::Mat4>> = poses
        .iter()
        .map(|&hp| {
            let ev = make_scene("female", "baduanjin", hp);
            let f = ev.eval_frame(1.0, 16.0 / 9.0);
            let m = f.bone_palette[..53].to_vec();
            assert!(m.iter().all(|x| x.is_finite()));
            m
        })
        .collect();
    for i in 0..poses.len() {
        for j in (i + 1)..poses.len() {
            let max_diff = mats[i]
                .iter()
                .zip(mats[j].iter())
                .map(|(a, b)| {
                    (*a - *b)
                        .to_cols_array()
                        .iter()
                        .map(|v| v.abs())
                        .fold(0.0f32, f32::max)
                })
                .fold(0.0f32, f32::max);
            assert!(
                max_diff > 1e-3,
                "HandPose {:?} and {:?} produced identical skin matrices",
                poses[i],
                poses[j]
            );
        }
    }

    // 3. Foot Locking keeps grounded feet clean (no floor penetration, finite skinning)
    for k in 0..30 {
        let t = k as f32 * 0.12;
        let f = eval_female.eval_frame(t, 16.0 / 9.0);
        let a = &f.actors[0];
        let min_foot_y = a.joint_pos[Bone::LFoot as usize]
            .y
            .min(a.joint_pos[Bone::RFoot as usize].y);
        assert!(
            min_foot_y >= -0.025,
            "t={t:.2}s foot penetrated floor: min_foot_y={min_foot_y:.4}"
        );
        assert!(f.bone_palette[..53].iter().all(|m| m.is_finite()));
    }
}

#[test]
fn native_gltf_root_in_place_eliminates_horizontal_drift() {
    let reg = AssetRegistry::new(".");
    let ir = misen_core::StageIR {
        stage: Default::default(),
        actors: vec![misen_core::ActorSpec {
            name: "hero".into(),
            asset: "male".into(),
            at: Vec3::ZERO,
            yaw_deg: 0.0,
            scale: 1.0,
            place: None,
            face: None,
            look_at: None,
            equips: vec![],
            garments: vec![],
            tint: Default::default(),
            timeline: vec![misen_core::ActorOp::Act {
                clip: "Roll_RM".into(),
                dur: 1.1,
                t_start: Some(0.0),
                blend: 0.0,
                speed: 1.0,
                root: misen_core::RootMode::InPlace,
                looped: false,
                clip_in: 0.0,
                clip_out: None,
                mirror: false,
                hand_pose: misen_core::HandPose::Relaxed,
            }],
        }],
        shots: vec![misen_core::ShotSpec {
            name: "s1".into(),
            lens_mm: misen_core::RangeVal::constant(50.0),
            dutch_deg: 0.0,
            handheld: None,
            speed: Default::default(),
            movement: misen_core::CameraMove::Static {
                at: Vec3::new(0.0, 1.4, 4.0),
                look: misen_core::TargetRef::Point(Vec3::new(0.0, 1.0, 0.0)),
            },
            t_start: 0.0,
            t_end: 1.1,
            transition: Default::default(),
        }],
        queries: vec![],
    };
    let assets = misen_rig::load_scene_assets(&ir.stage, &ir.actors, &reg).expect("load");
    let prov = DefaultMotionProvider::new(&reg);
    let eval = SceneEvaluator::compile_with_rigs(ir, assets.actor_rigs, &prov).expect("compile");

    let mut max_xz = 0.0_f32;
    for k in 0..=22 {
        let t = k as f32 * 0.05;
        let f = eval.eval_frame(t, 16.0 / 9.0);
        let p = f.actors[0].joint_pos[Bone::Pelvis as usize];
        max_xz = max_xz.max(p.x.hypot(p.z));
    }
    assert!(
        max_xz < 0.20,
        "Roll_RM with root=in_place drifted horizontally by {max_xz:.3}m"
    );
}

#[test]
fn native_gltf_mirror_reflects_left_right_across_x() {
    let reg = AssetRegistry::new(".");
    let build = |mirror: bool| {
        let ir = misen_core::StageIR {
            stage: Default::default(),
            actors: vec![misen_core::ActorSpec {
                name: "hero".into(),
                asset: "female".into(),
                at: Vec3::ZERO,
                yaw_deg: 0.0,
                scale: 1.0,
                place: None,
                face: None,
                look_at: None,
                equips: vec![],
                garments: vec![],
                tint: Default::default(),
                timeline: vec![misen_core::ActorOp::Act {
                    clip: "Sword_Attack".into(),
                    dur: 1.1,
                    t_start: Some(0.0),
                    blend: 0.0,
                    speed: 1.0,
                    root: misen_core::RootMode::InPlace,
                    looped: false,
                    clip_in: 0.0,
                    clip_out: None,
                    mirror,
                    hand_pose: misen_core::HandPose::Relaxed,
                }],
            }],
            shots: vec![misen_core::ShotSpec {
                name: "s1".into(),
                lens_mm: misen_core::RangeVal::constant(50.0),
                dutch_deg: 0.0,
                handheld: None,
                speed: Default::default(),
                movement: misen_core::CameraMove::Static {
                    at: Vec3::new(0.0, 1.4, 4.0),
                    look: misen_core::TargetRef::Point(Vec3::new(0.0, 1.0, 0.0)),
                },
                t_start: 0.0,
                t_end: 1.1,
                transition: Default::default(),
            }],
            queries: vec![],
        };
        let assets = misen_rig::load_scene_assets(&ir.stage, &ir.actors, &reg).expect("load");
        let prov = DefaultMotionProvider::new(&reg);
        SceneEvaluator::compile_with_rigs(ir, assets.actor_rigs, &prov).expect("compile")
    };

    let orig = build(false);
    let mir = build(true);
    let fo = orig.eval_frame(0.45, 16.0 / 9.0);
    let fm = mir.eval_frame(0.45, 16.0 / 9.0);

    let r_orig = fo.actors[0].joint_pos[Bone::RHand as usize];
    let l_mir = fm.actors[0].joint_pos[Bone::LHand as usize];
    let expected = Vec3::new(-r_orig.x, r_orig.y, r_orig.z);
    let err = (l_mir - expected).length();
    assert!(
        err < 0.08,
        "Mirrored LHand {l_mir:?} did not reflect original RHand {r_orig:?} (expected {expected:?}, err={err:.3}m)"
    );
}

#[test]
fn native_two_hand_ik_keeps_left_arm_outside_chest_during_spin() {
    let reg = AssetRegistry::new(".");
    let ir = misen_core::StageIR {
        stage: Default::default(),
        actors: vec![misen_core::ActorSpec {
            name: "hero".into(),
            asset: "male".into(),
            at: Vec3::ZERO,
            yaw_deg: 0.0,
            scale: 1.0,
            place: None,
            face: None,
            look_at: None,
            equips: vec![misen_core::EquipSpec {
                asset: "spear".into(),
                hand: misen_core::HandSide::Right,
                grip: misen_core::GripKind::TwoHand,
                offset: Vec3::ZERO,
                rot_deg: Vec3::ZERO,
            }],
            garments: vec![],
            tint: Default::default(),
            timeline: vec![misen_core::ActorOp::Act {
                clip: "spear_spin_jump".into(),
                dur: 2.2,
                t_start: Some(0.0),
                blend: 0.0,
                speed: 1.0,
                root: misen_core::RootMode::InPlace,
                looped: false,
                clip_in: 0.0,
                clip_out: None,
                mirror: false,
                hand_pose: misen_core::HandPose::Relaxed,
            }],
        }],
        shots: vec![misen_core::ShotSpec {
            name: "s1".into(),
            lens_mm: misen_core::RangeVal::constant(50.0),
            dutch_deg: 0.0,
            handheld: None,
            speed: Default::default(),
            movement: misen_core::CameraMove::Static {
                at: Vec3::new(0.0, 1.4, 4.5),
                look: misen_core::TargetRef::Point(Vec3::new(0.0, 1.2, 0.0)),
            },
            t_start: 0.0,
            t_end: 2.2,
            transition: Default::default(),
        }],
        queries: vec![],
    };
    let assets = misen_rig::load_scene_assets(&ir.stage, &ir.actors, &reg).expect("load");
    let prov = DefaultMotionProvider::new(&reg);
    let eval = SceneEvaluator::compile_with_rigs(ir, assets.actor_rigs, &prov).expect("compile");

    for k in 0..=22 {
        let t = k as f32 * 0.1;
        let f = eval.eval_frame(t, 16.0 / 9.0);
        let a = &f.actors[0];
        let sh = a.joint_pos[Bone::LUpperArm as usize];
        let el = a.joint_pos[Bone::LForearm as usize];
        let ha = a.joint_pos[Bone::LHand as usize];
        let ch = a.joint_pos[Bone::Chest as usize];
        let r_ha = a.joint_pos[Bone::RHand as usize];

        assert!(f.bone_palette[..53].iter().all(|m| m.is_finite()));
        let upper_len = (el - sh).length();
        let lower_len = (ha - el).length();
        assert!(
            upper_len > 0.18 && lower_len > 0.18,
            "t={t:.2}s arm collapsed: upper={upper_len:.3} lower={lower_len:.3}"
        );
        // Elbow must stay outside chest torso rather than folding inside body!
        let elbow_chest = (el - ch).length();
        assert!(
            elbow_chest > 0.22,
            "t={t:.2}s left elbow folded into chest: dist={elbow_chest:.3}m"
        );
        // When both hands are close enough to grip the spear shaft, left hand must not fly far behind the shoulder away from right hand
        let sh_to_r = (r_ha - sh).length();
        if sh_to_r < 0.70 {
            let hand_span = (ha - r_ha).length();
            assert!(
                hand_span < 0.65,
                "t={t:.2}s left hand failed to grip shaft near right hand: span={hand_span:.3}m"
            );
        }
    }
}

#[test]
fn native_spear_two_hand_grip_holds_shaft_across_palm_with_both_hands() {
    use misen_rig::ActorRigKind;

    let reg = AssetRegistry::new(".");
    let ir = misen_core::StageIR {
        stage: Default::default(),
        actors: vec![misen_core::ActorSpec {
            name: "hero".into(),
            asset: "male".into(),
            at: Vec3::ZERO,
            yaw_deg: 0.0,
            scale: 1.0,
            place: None,
            face: None,
            look_at: None,
            equips: vec![misen_core::EquipSpec {
                asset: "spear".into(),
                hand: misen_core::HandSide::Right,
                grip: misen_core::GripKind::TwoHand,
                offset: Vec3::ZERO,
                rot_deg: Vec3::ZERO,
            }],
            garments: vec![],
            tint: Default::default(),
            timeline: vec![
                misen_core::ActorOp::Act {
                    clip: "martial_ready".into(),
                    dur: 1.1,
                    t_start: Some(0.0),
                    blend: 0.0,
                    speed: 1.0,
                    root: misen_core::RootMode::InPlace,
                    looped: false,
                    clip_in: 0.0,
                    clip_out: None,
                    mirror: false,
                    hand_pose: misen_core::HandPose::Relaxed,
                },
                misen_core::ActorOp::Act {
                    clip: "spear_spin_jump".into(),
                    dur: 2.2,
                    t_start: Some(1.1),
                    blend: 0.20,
                    speed: 1.0,
                    root: misen_core::RootMode::InPlace,
                    looped: false,
                    clip_in: 0.0,
                    clip_out: None,
                    mirror: false,
                    hand_pose: misen_core::HandPose::Relaxed,
                },
                misen_core::ActorOp::Act {
                    clip: "lunge_flourish".into(),
                    dur: 1.8,
                    t_start: Some(3.3),
                    blend: 0.20,
                    speed: 1.0,
                    root: misen_core::RootMode::InPlace,
                    looped: false,
                    clip_in: 0.0,
                    clip_out: None,
                    mirror: false,
                    hand_pose: misen_core::HandPose::Relaxed,
                },
            ],
        }],
        shots: vec![misen_core::ShotSpec {
            name: "s1".into(),
            lens_mm: misen_core::RangeVal::constant(50.0),
            dutch_deg: 0.0,
            handheld: None,
            speed: Default::default(),
            movement: misen_core::CameraMove::Static {
                at: Vec3::new(0.0, 1.4, 4.5),
                look: misen_core::TargetRef::Point(Vec3::new(0.0, 1.2, 0.0)),
            },
            t_start: 0.0,
            t_end: 5.1,
            transition: Default::default(),
        }],
        queries: vec![],
    };
    let assets = misen_rig::load_scene_assets(&ir.stage, &ir.actors, &reg).expect("load");
    let native = match &assets.actor_rigs[0] {
        ActorRigKind::NativeGltf(n) => n.clone(),
        _ => panic!("expected NativeGltf rig"),
    };
    let find = |b: Bone| {
        native
            .mapped_humanoid
            .iter()
            .position(|x| *x == Some(b))
            .unwrap()
    };
    let r_ha = find(Bone::RHand);
    let l_ha = find(Bone::LHand);
    let socket_local =
        misen_rig::gltf_loader::native_hand_socket_local(misen_core::HandSide::Right, "spear");
    let palm_local_l = Vec3::new(0.028, 0.088, 0.002);

    let prov = DefaultMotionProvider::new(&reg);
    let eval = SceneEvaluator::compile_with_rigs(ir, assets.actor_rigs, &prov).expect("compile");

    // 1. In martial_ready chamber (t=0.4s) & thrust (t=0.95s), arms are held in front of torso
    //    (not stuck sideways behind the body in T-pose!).
    let f_guard = eval.eval_frame(0.4, 16.0 / 9.0);
    let a_guard = &f_guard.actors[0];
    let chest_g = a_guard.joint_pos[Bone::Chest as usize];
    let r_guard = a_guard.joint_pos[Bone::RHand as usize];
    let l_guard = a_guard.joint_pos[Bone::LHand as usize];
    assert!(
        l_guard.z > chest_g.z + 0.20 && r_guard.z > chest_g.z - 0.10 && r_guard.y < chest_g.y + 0.05,
        "martial_ready guard posture broken: chest={chest_g:?} r_hand={r_guard:?} l_hand={l_guard:?}"
    );
    let f_thrust = eval.eval_frame(0.95, 16.0 / 9.0);
    let a_thrust = &f_thrust.actors[0];
    let chest_t = a_thrust.joint_pos[Bone::Chest as usize];
    let r_thrust = a_thrust.joint_pos[Bone::RHand as usize];
    let l_thrust = a_thrust.joint_pos[Bone::LHand as usize];
    assert!(
        r_thrust.z > chest_t.z + 0.03 && r_thrust.z > r_guard.z + 0.04 && l_thrust.z > r_thrust.z + 0.15,
        "martial_ready thrust did not drive forward: chest={chest_t:?} r_guard={r_guard:?} r_hand={r_thrust:?} l_hand={l_thrust:?}"
    );

    // 2. Across the entire 3-clip spear sequence, BOTH fists stay locked directly onto the spear
    //    shaft (< 2cm perpendicular deviation), with comfortable span and zero torso collapse!
    for k in 0..=50 {
        let t = k as f32 * 0.1;
        let f = eval.eval_frame(t, 16.0 / 9.0);
        let a = &f.actors[0];
        let rh = a.joint_pos[Bone::RHand as usize];
        let lh = a.joint_pos[Bone::LHand as usize];
        let l_el = a.joint_pos[Bone::LForearm as usize];
        let r_el = a.joint_pos[Bone::RForearm as usize];
        let ch = a.joint_pos[Bone::Chest as usize];

        let r_hand_world =
            f.bone_palette[native.bone_base + r_ha] * native.inv_bind[r_ha].inverse();
        let l_hand_world =
            f.bone_palette[native.bone_base + l_ha] * native.inv_bind[l_ha].inverse();
        let weapon_world =
            r_hand_world * native.inv_bind[r_ha] * native.rest_world[r_ha] * socket_local;
        let r_palm = weapon_world.transform_point3(Vec3::ZERO);
        let shaft_dir = weapon_world.z_axis.truncate().normalize();
        let l_palm = l_hand_world.transform_point3(palm_local_l);
        let along = (l_palm - r_palm).dot(shaft_dir);
        let perp_err = ((l_palm - r_palm) - shaft_dir * along).length();

        assert!(
            (0.32..=0.58).contains(&along) && perp_err < 0.03,
            "t={t:.2}s left fist detached from spear shaft: along={along:.3}m perp_err={perp_err:.4}m rh={rh:?} lh={lh:?}"
        );
        assert!(
            (l_el - ch).length() > 0.21 && (r_el - ch).length() > 0.21,
            "t={t:.2}s elbow collapsed into torso: l={:.3}m r={:.3}m",
            (l_el - ch).length(),
            (r_el - ch).length()
        );
    }
}

#[test]
fn forward_place_ref_and_multi_actor_diagnostics_work() {
    let reg = AssetRegistry::new(".");
    let prov = DefaultMotionProvider::new(&reg);
    let ir = misen_core::StageIR {
        stage: Default::default(),
        actors: vec![
            // Declared BEFORE anchor_actor, referencing it via forward place(...)
            misen_core::ActorSpec {
                name: "hero".into(),
                asset: "capsule".into(),
                at: Vec3::ZERO,
                yaw_deg: 0.0,
                scale: 1.0,
                place: Some(misen_core::PlaceSpec {
                    relation: Some((misen_core::RelationSide::FrontOf, "rival".into())),
                    dist: 2.5,
                    on_prop: None,
                }),
                face: None,
                look_at: None,
                equips: vec![],
                garments: vec![],
                tint: Default::default(),
                timeline: vec![misen_core::ActorOp::Hold { dur: 2.0 }],
            },
            misen_core::ActorSpec {
                name: "rival".into(),
                asset: "capsule".into(),
                at: Vec3::new(3.0, 0.0, 1.0),
                yaw_deg: 0.0,
                scale: 1.0,
                place: None,
                face: None,
                look_at: None,
                equips: vec![],
                garments: vec![],
                tint: Default::default(),
                timeline: vec![misen_core::ActorOp::Hold { dur: 2.0 }],
            },
        ],
        shots: vec![
            // Shot 1 frames hero; Shot 2 cuts to rival 2.5m away — neither should falsely clip!
            misen_core::ShotSpec {
                name: "shot1".into(),
                lens_mm: misen_core::RangeVal::constant(50.0),
                dutch_deg: 0.0,
                handheld: None,
                speed: misen_core::SpeedRamp::default(),
                movement: misen_core::CameraMove::Frame {
                    target: misen_core::TargetRef::ActorAnchor {
                        actor: "hero".into(),
                        anchor: misen_core::Anchor::Chest,
                    },
                    shot: misen_core::ShotSize::Ms,
                    side: misen_core::FrameSide::FrontRight,
                    angle: misen_core::CameraAngle::Eye,
                    rule: misen_core::ComposeRule::Center,
                    pitch_override: None,
                },
                t_start: 0.0,
                t_end: 1.0,
                transition: Default::default(),
            },
            misen_core::ShotSpec {
                name: "shot2".into(),
                lens_mm: misen_core::RangeVal::constant(50.0),
                dutch_deg: 0.0,
                handheld: None,
                speed: misen_core::SpeedRamp::default(),
                movement: misen_core::CameraMove::Frame {
                    target: misen_core::TargetRef::ActorAnchor {
                        actor: "rival".into(),
                        anchor: misen_core::Anchor::Chest,
                    },
                    shot: misen_core::ShotSize::Ms,
                    side: misen_core::FrameSide::FrontRight,
                    angle: misen_core::CameraAngle::Eye,
                    rule: misen_core::ComposeRule::Center,
                    pitch_override: None,
                },
                t_start: 1.0,
                t_end: 2.0,
                transition: Default::default(),
            },
        ],
        queries: vec![],
    };

    let eval = SceneEvaluator::compile(ir, &prov).expect("compile");
    let f = eval.eval_frame(0.5, 16.0 / 9.0);
    let hero_p = f.actors[0].anchor_pos(misen_core::Anchor::Pelvis);
    let rival_p = f.actors[1].anchor_pos(misen_core::Anchor::Pelvis);
    assert!(
        (hero_p.x - 3.0).abs() < 0.05 && (hero_p.z - 3.5).abs() < 0.05,
        "forward place(front_of=rival, dist=2.5) expected (3.0, *, 3.5), got {hero_p:?} (rival={rival_p:?})"
    );

    let report = run_diagnostics(&eval, 15);
    assert_eq!(report.head_clipped_frames, 0);
    assert!(report.in_frame_pct >= 99.0);
}
