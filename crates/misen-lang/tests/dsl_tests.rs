use misen_core::*;
use misen_lang::{parse_misen, SPEC_CONCISE, SPEC_GBNF};

#[test]
fn parses_full_dual_character_cinematography_script() {
    let src = r#"
t_intro  = 1.6
t_leap   = 2.4
t_finish = 2.0

stage = cyclorama(grey=0.82, shadow=0.72)
      | aspect(2.39:1)
      | light(preset=rembrandt, yaw=40, pitch=52, soft=0.65)
      | prop("pillar_low", at=(-2.6, 0, -1.8))

hero  = mannequin("male", at=(0, 0, 0))
      | equip("spear", hand=right, grip=two_hand)
      | tint(body=0.76, prop=keep)
      | act("martial_ready", dur=t_intro)
      | act("spear_spin_jump", dur=t_leap, blend=0.25, root=keep_xz)
      | act("lunge_flourish", dur=t_finish, blend=0.20, hand_pose=fist)

rival = actor("female")
      | place(front_of=hero, dist=3.2)
      | face(hero)
      | tint(body=0.58)
      | act("guard_idle", dur=t_intro, hand_pose=dance)
      | act("step_back_dodge", t=t_intro, dur=t_leap, blend=0.20)
      | hold(dur=t_finish)

shot1 = cam(lens=50)
      | ots(over=rival, look=hero, side=right)
      | cut(dur=t_intro) | fade_in(0.3)

shot2 = cam(lens=35)
      | crane(hero.chest, h=0.9..2.8, dist=3.9, yaw=-25..55)
      | speed(1.0..0.35..1.0)
      | cut(dur=t_leap)

shot3 = cam(lens=50, dutch=6)
      | handheld(amp=0.014, freq=1.8)
      | dolly_zoom(hero.head, shot=mcu, lens=32..75)
      | cut(dur=1.1)

shot4 = cam(lens=85)
      | frame(hero, shot=cu, side=front_right, angle=low, rule=thirds_left)
      | cut(dur=0.9) | fade_out(0.4)

distance(hero, rival, at=t_intro)
framing(shot2, hero)
"#;

    let ir = parse_misen(src).expect("full script should parse cleanly");
    assert_eq!(ir.stage.aspect, AspectRatio::Scope239);
    assert_eq!(ir.stage.light.preset, LightPreset::Rembrandt);
    assert_eq!(ir.stage.props.len(), 1);
    assert_eq!(ir.actors.len(), 2);
    assert_eq!(ir.shots.len(), 4);
    assert_eq!(ir.queries.len(), 2);
    assert!((ir.total_duration() - 6.0).abs() < 1e-4);
    assert!((ir.shots[0].t_start - 0.0).abs() < 1e-4);
    assert!((ir.shots[0].t_end - 1.6).abs() < 1e-4);
    assert!((ir.shots[1].t_start - 1.6).abs() < 1e-4);
    assert!((ir.shots[1].t_end - 4.0).abs() < 1e-4);
    assert!((ir.shots[3].t_end - 6.0).abs() < 1e-4);
}

#[test]
fn rejects_overlapping_cuts_and_unknown_kwargs_with_actionable_errors() {
    let overlap = r#"
hero = mannequin("male") | act("martial_ready", dur=3.0)
s1 = cam(lens=50) | frame(hero, shot=ms) | cut(0.0, 2.0)
s2 = cam(lens=35) | frame(hero, shot=ws) | cut(1.5, 3.0)
"#;
    let err = parse_misen(overlap).unwrap_err();
    assert_eq!(err.exit_code(), 2);
    assert!(err.to_string().contains("overlap"));

    let bad_kw = r#"
hero = mannequin("male", bogus=123)
s1 = cam(lens=50) | frame(hero, shot=ms) | cut(dur=1.0)
"#;
    let err2 = parse_misen(bad_kw).unwrap_err();
    assert_eq!(err2.exit_code(), 2);
    assert!(err2.to_string().contains("2:"));
    assert!(err2
        .to_string()
        .contains("unknown keyword argument 'bogus'"));
}

#[test]
fn embeds_concise_spec_and_gbnf() {
    assert!(SPEC_CONCISE.len() < 2800);
    assert!(SPEC_GBNF.contains("root"));
    assert!(SPEC_GBNF.contains("dolly_zoom"));
    assert!(SPEC_GBNF.contains("hand_pose"));
    assert!(SPEC_GBNF.contains("wear"));
    assert!(SPEC_GBNF.contains("wind"));
}

#[test]
fn parses_wear_and_wind_cloth_operators() {
    let src = r#"
stage = cyclorama(grey=0.84) | wind(dir=(1, 0, -0.5), speed=2.4, gust=0.5)
hero  = mannequin("female")
      | wear("cloak", grey=0.68, stiffness=1.1, length=0.95)
      | wear(skirt)
      | act("baduanjin", dur=2.0)
shot1 = cam(lens=58) | frame(hero, shot=ws) | cut(dur=2.0)
"#;
    let ir = parse_misen(src).expect("wear and wind should parse cleanly");
    assert!((ir.stage.wind.speed - 2.4).abs() < 1e-4);
    assert!((ir.stage.wind.gust - 0.5).abs() < 1e-4);
    assert_eq!(ir.actors[0].garments.len(), 2);
    assert_eq!(ir.actors[0].garments[0].kind, GarmentKind::Cloak);
    assert!((ir.actors[0].garments[0].grey - 0.68).abs() < 1e-4);
    assert_eq!(ir.actors[0].garments[1].kind, GarmentKind::Skirt);
}

#[test]
fn parses_garment_rgb_colors() {
    let src = r##"
stage = cyclorama(grey=0.28)
hero  = mannequin("female")
      | wear("skirt", color="#c83e4d")
      | wear("cloak", color=teal)
      | wear("ribbon", color=(0.78, 0.58, 0.20))
      | act("baduanjin", dur=2.0)
shot1 = cam(lens=58) | frame(hero, shot=ws) | cut(dur=2.0)
"##;
    let ir = parse_misen(src).expect("garment colors should parse cleanly");
    let g0 = ir.actors[0].garments[0].resolved_color();
    let g1 = ir.actors[0].garments[1].resolved_color();
    let g2 = ir.actors[0].garments[2].resolved_color();
    assert!((g0[0] - 200.0 / 255.0).abs() < 1e-3);
    assert!((g0[1] - 62.0 / 255.0).abs() < 1e-3);
    assert!((g0[2] - 77.0 / 255.0).abs() < 1e-3);
    assert!(g1[2] > g1[0], "teal should have more blue than red");
    assert!((g2[0] - 0.78).abs() < 1e-4);

    // Non-ASCII 3-byte color must return clean syntax error, never panic
    let bad_utf8 = r#"
hero  = mannequin("female") | wear("cloak", color="红") | act("baduanjin", dur=1.0)
shot1 = cam() | frame(hero, shot=ws) | cut(dur=1.0)
"#;
    assert!(parse_misen(bad_utf8).is_err());

    // act(..., t=auto) and arithmetic inside ranges (0..a*2) must parse cleanly
    let expr_src = r#"
a = 30
hero  = mannequin("female") | act("baduanjin", dur=2.0, t=auto)
shot1 = cam(lens=50) | orbit(hero, r=4.0, yaw=0..a*2) | cut(dur=2.0)
"#;
    let ir2 = parse_misen(expr_src).expect("t=auto and arithmetic in ranges should parse");
    assert_eq!(ir2.shots.len(), 1);
}

#[test]
fn rejects_wrong_types_extra_pos_duplicate_kwargs_cycles_and_supports_multiline_calls() {
    // Wrong-typed enum kwarg must error instead of silently falling back to default
    let bad_preset = r#"
stage = cyclorama() | light(preset=123)
hero  = mannequin("male") | act("Idle_Loop", dur=1.0)
shot1 = cam() | frame(hero, shot=ms) | cut(dur=1.0)
"#;
    assert_eq!(parse_misen(bad_preset).unwrap_err().exit_code(), 2);

    // Extra positional arguments must be rejected (prevents silent LLM mistakes like cam(85))
    let bad_cam_pos = r#"
hero  = mannequin("male") | act("Idle_Loop", dur=1.0)
shot1 = cam(85) | frame(hero, shot=ms) | cut(dur=1.0)
"#;
    assert_eq!(parse_misen(bad_cam_pos).unwrap_err().exit_code(), 2);

    let bad_frame_pos = r#"
hero  = mannequin("male") | act("Idle_Loop", dur=1.0)
shot1 = cam() | frame(hero, cu) | cut(dur=1.0)
"#;
    assert_eq!(parse_misen(bad_frame_pos).unwrap_err().exit_code(), 2);

    // Duplicate kwargs must error
    let dup_kw = r#"
hero  = mannequin("male") | act("Idle_Loop", dur=1.0, dur=2.0)
shot1 = cam() | frame(hero, shot=ms) | cut(dur=1.0)
"#;
    assert!(parse_misen(dup_kw)
        .unwrap_err()
        .to_string()
        .contains("duplicate"));

    // Non-positive box size must error
    let bad_box = r#"
stage = cyclorama() | box(at=(0, 1, 0), size=(1.0, 0.0, 1.0))
hero  = mannequin("male") | act("Idle_Loop", dur=1.0)
shot1 = cam() | frame(hero, shot=ms) | cut(dur=1.0)
"#;
    assert_eq!(parse_misen(bad_box).unwrap_err().exit_code(), 2);

    // Cyclic place(...) dependency must error
    let cycle = r#"
a = mannequin("male") | place(front_of=b, dist=2.0) | act("Idle_Loop", dur=1.0)
b = mannequin("female") | place(front_of=a, dist=2.0) | act("Idle_Loop", dur=1.0)
shot1 = cam() | frame(a, shot=ms) | cut(dur=1.0)
"#;
    assert!(parse_misen(cycle)
        .unwrap_err()
        .to_string()
        .contains("cyclic"));

    // Multiline formatted calls must parse cleanly
    let multiline = r#"
stage = cyclorama(
    grey=0.84,
    shadow=0.70
)
hero  = mannequin("female") | act(
    "baduanjin",
    dur=2.0,
    root=in_place
)
shot1 = cam(lens=50) | frame(
    hero,
    shot=ms,
    side=front_right
) | cut(dur=2.0)
"#;
    let ir = parse_misen(multiline).expect("multiline call args should parse cleanly");
    assert_eq!(ir.actors.len(), 1);
    assert_eq!(ir.shots.len(), 1);
}
