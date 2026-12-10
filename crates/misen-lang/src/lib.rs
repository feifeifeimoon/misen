pub mod lexer;
pub mod parser;
pub mod validate;

use misen_core::{MisenError, StageIR};

pub const SPEC_GBNF: &str = include_str!("../../../grammar/misen_pipe.gbnf");

pub const SPEC_CONCISE: &str = r##"# Misen-Pipe v1.0 Quick Reference (Right-handed Y-up, meters, deg, seconds, 35mm lens)
Syntax: `name = expr | op(...) | op(...)` (leading `|` continues line; `#` comments; constants `+ - * /`)
Ranges: `a..b` (2-pt smooth), `a..b..c` (3-pt speed ramp) | Anchors: `actor.head|chest|pelvis|hand_r|hand_l|feet`

STAGE (`cyclorama(...)` or `void(...)`):
  stage = cyclorama(grey=0.84, shadow=0.65)   # or: void(grey=0.84)
        | aspect(16:9 | 9:16 | 2.39:1 | 4:3 | 1:1)
        | light(preset=studio|rembrandt|rim_noir|overhead, yaw=35, pitch=55, soft=0.72, fill=0.48)
        | wind(dir=(1,0,0.25), speed=2.0, gust=0.35)
        | prop("id_or_glb", at=(x,y,z), yaw=0, scale=1.0)
        | box(at=(x,y,z), size=(sx,sy,sz), yaw=0, grey=0.70)   # alias: wall(...)

ACTORS (multi-actor supported; `actor` alias for `mannequin`; built-ins: "male", "female", "capsule"):
  hero = mannequin("female", at=(0,0,0), yaw=0, scale=1.0)
       | place(front_of|behind|left_of|right_of=other, dist=2.0) | face(other) | look_at(other)
       | wear("cloak"|"skirt"|"ribbon", grey=0.72, color="#c83e4d"|crimson|teal|(r,g,b), stiffness=1.0, length=1.0)
       | equip("spear", hand=right|left, grip=one_hand|two_hand, offset=(0,0,0), rot=(0,0,0))
       | tint(body=0.76, joint=0.36, prop=keep|clay)
       | act("clip_or_file://.bvh", dur=2.0, t=auto, blend=0.2, speed=1.0, root=keep_xz|in_place|reset, loop=false, clip_in=0, clip_out=10, mirror=false, hand_pose=relaxed|dance|fist|sword_finger|open)
       | hold(dur=1.0) | wait(dur=1.0) | move_to(at=(x,0,z), dur=1.5, facing=auto, ease=smooth|linear|in|out|in_out)

SHOTS & CINEMATOGRAPHY (one move + one cut/dissolve per shot):
  shot1 = cam(lens=50 | 35..85, dutch=0, roll=0, shake=0.0)
        | handheld(amp=0.015, freq=1.6) | speed(0.35 | 1.0..0.35..1.0)
        | frame(target, shot=ews|ws|mls|ms|mcu|cu|ecu, side=front|front_left|front_right|left|right|back, angle=eye|low|high|birds_eye, rule=center|thirds_left|thirds_right, pitch=0)
        | static(at=(x,y,z), look=target) | track(target, offset=(x,y,z), lag=0.0)
        | orbit(target, r=3.6, yaw=-30..60, h=1.3) | push(target, from=(x,y,z), to=(x,y,z), ease=smooth)
        | truck(target, lateral=-2..2, dist=3.2, h=1.35) | crane(target, h=0.8..3.2, dist=3.8, yaw=0)
        | pan(at=(x,y,z), yaw=-25..25, pitch=0) | tilt(at=(x,y,z), pitch=-20..20, yaw=0)
        | ots(over=a, look=b, side=right|left, dist=1.8, h=1.55)
        | dolly_zoom(target, shot=ms, lens=28..85) | whip(from=a, to=b, at=(x,y,z), ease=smooth)
        | cut(dur=1.8) | cut(t0, t1) | dissolve(dur=2.0, over=0.35) | fade_in(0.4) | fade_out(0.4)

QUERIES: distance(actor_a, actor_b, at=1.6) | framing(shot_name, actor)
"##;

pub fn parse_misen(src: &str) -> Result<StageIR, MisenError> {
    let tokens = lexer::tokenize(src)?;
    let mut parser = parser::Parser::new(tokens);
    let mut ir = parser.parse_stage_ir()?;
    validate::validate_ir(&mut ir)?;
    Ok(ir)
}
