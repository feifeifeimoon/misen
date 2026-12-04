use crate::bvh::MotionClip;
use crate::skeleton::{Bone, Pose, BONES_PER_ACTOR};
use glam::{Quat, Vec3};
use std::f32::consts::PI;

/// Keyframe pose defined in T-pose world-space delta rotations for the 53-bone Humanoid rig:
///   - Left arm rest = +X, Right arm rest = -X
///   - Legs rest = -Y, Torso/Head rest = +Y, Character faces +Z
#[derive(Clone, Copy)]
struct KeyPose {
    time_s: f32,
    heel_lift: f32, // 0.0 = feet grounded on y=0; >0 = tiptoe raise (Section 8)
    hip_xz: Vec3,   // Organic lateral/forward center-of-gravity weight shift (meters)
    pelvis: Quat,
    spine: Quat,
    chest: Quat,
    neck: Quat,
    head: Quat,
    l_shoulder: Quat,
    l_upper_arm: Quat,
    l_forearm: Quat,
    l_hand: Quat,
    r_shoulder: Quat,
    r_upper_arm: Quat,
    r_forearm: Quat,
    r_hand: Quat,
    l_thigh: Quat,
    l_shin: Quat,
    l_foot: Quat,
    r_thigh: Quat,
    r_shin: Quat,
    r_foot: Quat,
}

fn rx(deg: f32) -> Quat {
    Quat::from_rotation_x(deg.to_radians())
}
fn ry(deg: f32) -> Quat {
    Quat::from_rotation_y(deg.to_radians())
}
fn rz(deg: f32) -> Quat {
    Quat::from_rotation_z(deg.to_radians())
}

/// Natural poised standing posture with subtle athletic/Qigong S-curve & soft wrists
fn relaxed_stand(time_s: f32) -> KeyPose {
    KeyPose {
        time_s,
        heel_lift: 0.0,
        hip_xz: Vec3::ZERO,
        pelvis: rx(-2.0),
        spine: rx(2.0),
        chest: rx(-2.0),
        neck: Quat::IDENTITY,
        head: rx(2.0),
        l_shoulder: rz(-5.0),
        l_upper_arm: rz(-74.0) * ry(-10.0),
        l_forearm: rz(-78.0) * rx(-14.0),
        l_hand: rz(-72.0) * rx(-12.0),
        r_shoulder: rz(5.0),
        r_upper_arm: rz(74.0) * ry(10.0),
        r_forearm: rz(78.0) * rx(-14.0),
        r_hand: rz(72.0) * rx(-12.0),
        l_thigh: rz(5.0) * rx(-4.0),
        l_shin: rz(2.0) * rx(4.0),
        l_foot: ry(6.0),
        r_thigh: rz(-5.0) * rx(-4.0),
        r_shin: rz(-2.0) * rx(4.0),
        r_foot: ry(-6.0),
    }
}

/// Helper: grounded horse stance (马步) with optional lateral weight shift (-1 = right leg, +1 = left leg)
fn apply_horse_stance(p: &mut KeyPose, depth: f32, shift: f32) {
    let d = depth.clamp(0.0, 1.0);
    let s = shift.clamp(-1.0, 1.0);
    p.hip_xz = Vec3::new(0.14 * s * d, 0.0, -0.04 * d);
    p.pelvis = rx(4.0 * d) * rz(-4.0 * s * d);
    p.l_thigh = rz((28.0 - 6.0 * s) * d) * rx((-42.0 - 8.0 * s.max(0.0)) * d);
    p.l_shin = rz((12.0 - 4.0 * s) * d) * rx((18.0 + 6.0 * s.max(0.0)) * d);
    p.l_foot = ry(18.0 * d);
    p.r_thigh = rz((-28.0 - 6.0 * s) * d) * rx((-42.0 - 8.0 * (-s).max(0.0)) * d);
    p.r_shin = rz((-12.0 - 4.0 * s) * d) * rx((18.0 + 6.0 * (-s).max(0.0)) * d);
    p.r_foot = ry(-18.0 * d);
}

fn smootherstep(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    u * u * u * (u * (u * 6.0 - 15.0) + 10.0)
}

fn lerp_key(a: &KeyPose, b: &KeyPose, u: f32) -> [Quat; BONES_PER_ACTOR] {
    // Organic follow-through: torso leads slightly, forearms/hands trail gently for fluid Tai Chi wave!
    let s_core = smootherstep((u * 1.06).min(1.0));
    let s_arm = smootherstep(u);
    let s_wrist = smootherstep((u * 1.08 - 0.08).clamp(0.0, 1.0));

    let mut out = [Quat::IDENTITY; BONES_PER_ACTOR];
    out[Bone::Pelvis as usize] = a.pelvis.slerp(b.pelvis, s_core);
    out[Bone::Spine as usize] = a.spine.slerp(b.spine, s_core);
    out[Bone::Chest as usize] = a.chest.slerp(b.chest, s_arm);
    out[Bone::Neck as usize] = a.neck.slerp(b.neck, s_arm);
    out[Bone::Head as usize] = a.head.slerp(b.head, s_wrist);
    out[Bone::LShoulder as usize] = a.l_shoulder.slerp(b.l_shoulder, s_core);
    out[Bone::LUpperArm as usize] = a.l_upper_arm.slerp(b.l_upper_arm, s_arm);
    out[Bone::LForearm as usize] = a.l_forearm.slerp(b.l_forearm, s_wrist);
    out[Bone::LHand as usize] = a.l_hand.slerp(b.l_hand, s_wrist);
    out[Bone::RShoulder as usize] = a.r_shoulder.slerp(b.r_shoulder, s_core);
    out[Bone::RUpperArm as usize] = a.r_upper_arm.slerp(b.r_upper_arm, s_arm);
    out[Bone::RForearm as usize] = a.r_forearm.slerp(b.r_forearm, s_wrist);
    out[Bone::RHand as usize] = a.r_hand.slerp(b.r_hand, s_wrist);
    out[Bone::LThigh as usize] = a.l_thigh.slerp(b.l_thigh, s_core);
    out[Bone::LShin as usize] = a.l_shin.slerp(b.l_shin, s_core);
    out[Bone::LFoot as usize] = a.l_foot.slerp(b.l_foot, s_core);
    out[Bone::RThigh as usize] = a.r_thigh.slerp(b.r_thigh, s_core);
    out[Bone::RShin as usize] = a.r_shin.slerp(b.r_shin, s_core);
    out[Bone::RFoot as usize] = a.r_foot.slerp(b.r_foot, s_core);
    out
}

/// Generate a fluid, sculptural 24.0-second 30fps Eight Brocades (八段锦完整八式) clip
/// with organic weight transfer, spinal S-curve, shoulder->wrist follow-through, and grounded stances.
pub fn generate_baduanjin_clip() -> MotionClip {
    let mut keys: Vec<KeyPose> = Vec::new();

    // === 起势 Opening Stance (0.0s - 1.6s) ===
    let mut k0 = relaxed_stand(0.0);
    k0.pelvis = ry(-6.0);
    k0.chest = ry(4.0);
    k0.head = ry(4.0);

    let mut k_open = relaxed_stand(1.2);
    k_open.hip_xz = Vec3::new(0.0, 0.0, 0.02);
    k_open.l_upper_arm = ry(-68.0) * rz(-28.0);
    k_open.l_forearm = ry(-80.0) * rz(-14.0);
    k_open.l_hand = ry(-78.0) * rz(-22.0);
    k_open.r_upper_arm = ry(68.0) * rz(28.0);
    k_open.r_forearm = ry(80.0) * rz(14.0);
    k_open.r_hand = ry(78.0) * rz(22.0);
    k_open.l_thigh = rz(10.0) * rx(-16.0);
    k_open.l_shin = rz(5.0) * rx(10.0);
    k_open.r_thigh = rz(-10.0) * rx(-16.0);
    k_open.r_shin = rz(-5.0) * rx(10.0);
    keys.push(k0);
    keys.push(k_open);

    // === 第一式：双手托天理三焦 Holding Up the Sky (1.6s - 4.8s) ===
    let mut k1_gather = relaxed_stand(2.0);
    k1_gather.spine = rx(4.0);
    k1_gather.l_upper_arm = rz(-54.0) * ry(-48.0);
    k1_gather.l_forearm = ry(-122.0) * rz(-24.0);
    k1_gather.l_hand = ry(-126.0) * rz(-18.0);
    k1_gather.r_upper_arm = rz(54.0) * ry(48.0);
    k1_gather.r_forearm = ry(122.0) * rz(24.0);
    k1_gather.r_hand = ry(126.0) * rz(18.0);

    let mut k1_sky = relaxed_stand(3.3);
    k1_sky.spine = rx(-6.0);
    k1_sky.chest = rx(-9.0);
    k1_sky.neck = rx(-10.0);
    k1_sky.head = rx(-18.0);
    k1_sky.l_shoulder = rz(14.0);
    k1_sky.l_upper_arm = rz(82.0) * ry(-10.0);
    k1_sky.l_forearm = rz(94.0);
    k1_sky.l_hand = rz(55.0); // palms pressed flat upward toward sky
    k1_sky.r_shoulder = rz(-14.0);
    k1_sky.r_upper_arm = rz(-82.0) * ry(10.0);
    k1_sky.r_forearm = rz(-94.0);
    k1_sky.r_hand = rz(-55.0);

    let mut k1_wide = relaxed_stand(4.3);
    k1_wide.chest = rx(-3.0);
    k1_wide.l_upper_arm = rz(10.0) * ry(-6.0);
    k1_wide.l_forearm = rz(4.0) * ry(-8.0);
    k1_wide.l_hand = rz(-10.0); // graceful downward-drifting wrist trailing the sweep
    k1_wide.r_upper_arm = rz(-10.0) * ry(6.0);
    k1_wide.r_forearm = rz(-4.0) * ry(8.0);
    k1_wide.r_hand = rz(10.0);
    keys.push(k1_gather);
    keys.push(k1_sky);
    keys.push(k1_wide);

    // === 第二式：左右开弓似射雕 Drawing the Bow Left & Right (4.8s - 8.4s) ===
    let mut k2_left = relaxed_stand(5.8);
    apply_horse_stance(&mut k2_left, 0.92, 0.35);
    k2_left.spine = ry(-6.0) * rz(4.0);
    k2_left.chest = ry(-10.0) * rz(5.0);
    k2_left.neck = ry(28.0);
    k2_left.head = ry(62.0);
    k2_left.l_upper_arm = rz(6.0) * ry(-8.0);
    k2_left.l_forearm = rz(4.0) * ry(-4.0);
    k2_left.l_hand = rz(28.0); // crisp vertical sword-finger / archer palm
    k2_left.r_shoulder = ry(-16.0);
    k2_left.r_upper_arm = rz(8.0) * ry(-28.0);
    k2_left.r_forearm = ry(126.0) * rz(10.0);
    k2_left.r_hand = ry(118.0) * rz(8.0);

    let mut k2_mid = relaxed_stand(6.6);
    apply_horse_stance(&mut k2_mid, 0.35, 0.0);
    k2_mid.l_upper_arm = ry(-72.0) * rz(-22.0);
    k2_mid.l_forearm = ry(-114.0) * rz(-12.0);
    k2_mid.l_hand = k2_mid.l_forearm;
    k2_mid.r_upper_arm = ry(72.0) * rz(22.0);
    k2_mid.r_forearm = ry(114.0) * rz(12.0);
    k2_mid.r_hand = k2_mid.r_forearm;

    let mut k2_right = relaxed_stand(7.7);
    apply_horse_stance(&mut k2_right, 0.92, -0.35);
    k2_right.spine = ry(6.0) * rz(-4.0);
    k2_right.chest = ry(10.0) * rz(-5.0);
    k2_right.neck = ry(-28.0);
    k2_right.head = ry(-62.0);
    k2_right.r_upper_arm = rz(-6.0) * ry(8.0);
    k2_right.r_forearm = rz(-4.0) * ry(4.0);
    k2_right.r_hand = rz(-28.0);
    k2_right.l_shoulder = ry(16.0);
    k2_right.l_upper_arm = rz(-8.0) * ry(28.0);
    k2_right.l_forearm = ry(-126.0) * rz(-10.0);
    k2_right.l_hand = ry(-118.0) * rz(-8.0);
    keys.push(k2_left);
    keys.push(k2_mid);
    keys.push(k2_right);

    // === 第三式：调理脾胃须单举 Separating Heaven and Earth (8.4s - 11.4s) ===
    let mut k3_left = relaxed_stand(9.5);
    k3_left.hip_xz = Vec3::new(0.06, 0.0, 0.0);
    k3_left.pelvis = rz(-4.0);
    k3_left.spine = rz(-4.0) * rx(-3.0);
    k3_left.chest = rz(-7.0) * rx(-4.0);
    k3_left.head = ry(12.0) * rx(-10.0);
    k3_left.l_shoulder = rz(14.0);
    k3_left.l_upper_arm = rz(82.0) * ry(-8.0);
    k3_left.l_forearm = rz(94.0);
    k3_left.l_hand = rz(52.0); // upper palm supporting sky
    k3_left.r_upper_arm = rz(72.0) * ry(10.0);
    k3_left.r_forearm = rz(80.0);
    k3_left.r_hand = rz(28.0); // lower palm pressing earth

    let mut k3_right = relaxed_stand(10.9);
    k3_right.hip_xz = Vec3::new(-0.06, 0.0, 0.0);
    k3_right.pelvis = rz(4.0);
    k3_right.spine = rz(4.0) * rx(-3.0);
    k3_right.chest = rz(7.0) * rx(-4.0);
    k3_right.head = ry(-12.0) * rx(-10.0);
    k3_right.r_shoulder = rz(-14.0);
    k3_right.r_upper_arm = rz(-82.0) * ry(8.0);
    k3_right.r_forearm = rz(-94.0);
    k3_right.r_hand = rz(-52.0);
    k3_right.l_upper_arm = rz(-72.0) * ry(-10.0);
    k3_right.l_forearm = rz(-80.0);
    k3_right.l_hand = rz(-28.0);
    keys.push(k3_left);
    keys.push(k3_right);

    // === 第四式：五劳七伤往后瞧 Wise Owl Gazes Backwards (11.4s - 14.2s) ===
    let mut k4_left = relaxed_stand(12.4);
    k4_left.hip_xz = Vec3::new(-0.04, 0.0, 0.0);
    k4_left.pelvis = ry(-6.0);
    k4_left.spine = ry(12.0) * rx(-4.0);
    k4_left.chest = ry(20.0) * rx(-5.0);
    k4_left.neck = ry(36.0);
    k4_left.head = ry(72.0);
    // Open chest outward rotation with graceful trailing wrists
    k4_left.l_shoulder = ry(10.0);
    k4_left.l_upper_arm = rz(-62.0) * ry(24.0);
    k4_left.l_forearm = rz(-60.0) * ry(30.0);
    k4_left.l_hand = rz(-48.0) * ry(28.0);
    k4_left.r_shoulder = ry(-10.0);
    k4_left.r_upper_arm = rz(62.0) * ry(-24.0);
    k4_left.r_forearm = rz(60.0) * ry(-30.0);
    k4_left.r_hand = rz(48.0) * ry(-28.0);

    let mut k4_right = relaxed_stand(13.8);
    k4_right.hip_xz = Vec3::new(0.04, 0.0, 0.0);
    k4_right.pelvis = ry(6.0);
    k4_right.spine = ry(-12.0) * rx(-4.0);
    k4_right.chest = ry(-20.0) * rx(-5.0);
    k4_right.neck = ry(-36.0);
    k4_right.head = ry(-72.0);
    k4_right.l_shoulder = ry(10.0);
    k4_right.l_upper_arm = rz(-62.0) * ry(24.0);
    k4_right.l_forearm = rz(-60.0) * ry(30.0);
    k4_right.l_hand = rz(-48.0) * ry(28.0);
    k4_right.r_shoulder = ry(-10.0);
    k4_right.r_upper_arm = rz(62.0) * ry(-24.0);
    k4_right.r_forearm = rz(60.0) * ry(-30.0);
    k4_right.r_hand = rz(48.0) * ry(-28.0);
    keys.push(k4_left);
    keys.push(k4_right);

    // === 第五式：摇头摆尾去心火 Sway the Head and Shake the Tail (14.2s - 17.2s) ===
    // Authentic posture: wide horse stance with hands braced firmly on inner thighs (NOT dangling!)
    let mut k5_left = relaxed_stand(15.3);
    apply_horse_stance(&mut k5_left, 0.95, 0.55);
    k5_left.spine = rx(24.0) * rz(16.0) * ry(20.0);
    k5_left.chest = rx(30.0) * rz(20.0) * ry(26.0);
    k5_left.neck = rx(10.0) * ry(24.0);
    k5_left.head = rx(8.0) * ry(34.0);
    // Elbows bent gently forward & inward, palms braced cleanly onto outer-front thighs!
    k5_left.l_upper_arm = rz(-48.0) * ry(-38.0);
    k5_left.l_forearm = rz(-92.0) * ry(-62.0);
    k5_left.l_hand = rz(-78.0) * ry(-58.0);
    k5_left.r_upper_arm = rz(48.0) * ry(38.0);
    k5_left.r_forearm = rz(92.0) * ry(62.0);
    k5_left.r_hand = rz(78.0) * ry(58.0);

    let mut k5_right = relaxed_stand(16.8);
    apply_horse_stance(&mut k5_right, 0.95, -0.55);
    k5_right.spine = rx(24.0) * rz(-16.0) * ry(-20.0);
    k5_right.chest = rx(30.0) * rz(-20.0) * ry(-26.0);
    k5_right.neck = rx(10.0) * ry(-24.0);
    k5_right.head = rx(8.0) * ry(-34.0);
    k5_right.l_upper_arm = rz(-48.0) * ry(-38.0);
    k5_right.l_forearm = rz(-92.0) * ry(-62.0);
    k5_right.l_hand = rz(-78.0) * ry(-58.0);
    k5_right.r_upper_arm = rz(48.0) * ry(38.0);
    k5_right.r_forearm = rz(92.0) * ry(62.0);
    k5_right.r_hand = rz(78.0) * ry(58.0);
    keys.push(k5_left);
    keys.push(k5_right);

    // === 第六式：两手攀足固肾腰 Two Hands Hold the Feet (17.2s - 20.0s) ===
    let mut k6_reach = relaxed_stand(17.9);
    k6_reach.spine = rx(-6.0);
    k6_reach.chest = rx(-10.0);
    k6_reach.head = rx(-14.0);
    k6_reach.l_shoulder = rz(12.0);
    k6_reach.l_upper_arm = rz(78.0) * ry(-8.0);
    k6_reach.l_forearm = rz(88.0);
    k6_reach.l_hand = rz(76.0);
    k6_reach.r_shoulder = rz(-12.0);
    k6_reach.r_upper_arm = rz(-78.0) * ry(8.0);
    k6_reach.r_forearm = rz(-88.0);
    k6_reach.r_hand = rz(-76.0);

    let mut k6_fold = relaxed_stand(19.1);
    k6_fold.hip_xz = Vec3::new(0.0, 0.0, -0.08);
    k6_fold.pelvis = rx(26.0);
    k6_fold.spine = rx(56.0);
    k6_fold.chest = rx(78.0);
    k6_fold.neck = rx(64.0);
    k6_fold.head = rx(52.0);
    k6_fold.l_upper_arm = rz(-82.0) * rx(10.0);
    k6_fold.l_forearm = rz(-86.0) * rx(6.0);
    k6_fold.l_hand = k6_fold.l_forearm;
    k6_fold.r_upper_arm = rz(82.0) * rx(10.0);
    k6_fold.r_forearm = rz(86.0) * rx(6.0);
    k6_fold.r_hand = k6_fold.r_forearm;
    k6_fold.l_thigh = rx(-6.0);
    k6_fold.r_thigh = rx(-6.0);
    keys.push(k6_reach);
    keys.push(k6_fold);

    // === 第七式：攒拳怒目增气力 Clench the Fists and Glare Fiercely (20.0s - 22.4s) ===
    let mut k7_left = relaxed_stand(20.9);
    apply_horse_stance(&mut k7_left, 0.88, 0.28);
    k7_left.spine = ry(-6.0);
    k7_left.chest = ry(-14.0);
    k7_left.head = ry(12.0);
    k7_left.l_upper_arm = ry(-88.0) * rz(-4.0);
    k7_left.l_forearm = ry(-90.0) * rz(-2.0);
    k7_left.l_hand = k7_left.l_forearm;
    k7_left.r_upper_arm = rz(58.0) * ry(-28.0);
    k7_left.r_forearm = ry(92.0) * rz(14.0);
    k7_left.r_hand = k7_left.r_forearm;

    let mut k7_right = relaxed_stand(22.0);
    apply_horse_stance(&mut k7_right, 0.88, -0.28);
    k7_right.spine = ry(6.0);
    k7_right.chest = ry(14.0);
    k7_right.head = ry(-12.0);
    k7_right.r_upper_arm = ry(88.0) * rz(4.0);
    k7_right.r_forearm = ry(90.0) * rz(2.0);
    k7_right.r_hand = k7_right.r_forearm;
    k7_right.l_upper_arm = rz(-58.0) * ry(28.0);
    k7_right.l_forearm = ry(-92.0) * rz(-14.0);
    k7_right.l_hand = k7_right.l_forearm;
    keys.push(k7_left);
    keys.push(k7_right);

    // === 第八式：背后七颠百病消 + 收势 Seven Heaves & Closing (22.4s - 24.0s) ===
    let mut k8_rise1 = relaxed_stand(22.9);
    k8_rise1.heel_lift = 0.085;
    k8_rise1.chest = rx(-4.0);
    k8_rise1.l_foot = rx(24.0);
    k8_rise1.r_foot = rx(24.0);

    let k8_drop1 = relaxed_stand(23.25);

    let mut k8_rise2 = relaxed_stand(23.55);
    k8_rise2.heel_lift = 0.085;
    k8_rise2.chest = rx(-4.0);
    k8_rise2.l_foot = rx(24.0);
    k8_rise2.r_foot = rx(24.0);

    let mut k_close = relaxed_stand(24.0);
    k_close.l_upper_arm = rz(-60.0) * ry(-34.0);
    k_close.l_forearm = ry(-118.0) * rz(-30.0);
    k_close.l_hand = k_close.l_forearm;
    k_close.r_upper_arm = rz(60.0) * ry(34.0);
    k_close.r_forearm = ry(118.0) * rz(30.0);
    k_close.r_hand = k_close.r_forearm;
    keys.push(k8_rise1);
    keys.push(k8_drop1);
    keys.push(k8_rise2);
    keys.push(k_close);

    // Sample at 30fps with subtle continuous Qigong breathing & spinal vitality
    let fps = 30.0_f32;
    let total_dur = 24.0_f32;
    let num_frames = (total_dur * fps).round() as usize + 1;
    let mut frames = Vec::with_capacity(num_frames);
    let mut world_deltas = Vec::with_capacity(num_frames);

    for f in 0..num_frames {
        let t = f as f32 / fps;
        let idx = keys
            .partition_point(|k| k.time_s <= t)
            .saturating_sub(1)
            .min(keys.len() - 2);
        let a = &keys[idx];
        let b = &keys[idx + 1];
        let span = (b.time_s - a.time_s).max(1e-4);
        let u = ((t - a.time_s) / span).clamp(0.0, 1.0);

        let mut wd = lerp_key(a, b, u);
        // Gentle rhythmic breathing expansion in chest + tiny micro-sway vitality (0.25 Hz)
        let breath = (t * 0.25 * 2.0 * PI).sin();
        wd[Bone::Chest as usize] = (rx(-1.8 * breath) * wd[Bone::Chest as usize]).normalize();

        let s = smootherstep(u);
        let heel_lift = a.heel_lift + (b.heel_lift - a.heel_lift) * s;
        let hip_xz = a.hip_xz.lerp(b.hip_xz, s);

        let mut pose = Pose::identity(1.0);
        pose.root_pos = Vec3::new(hip_xz.x, 0.94 + heel_lift, hip_xz.z);
        pose.rots = wd;
        frames.push(pose);
        world_deltas.push(wd);
    }

    MotionClip {
        name: "baduanjin".to_string(),
        fps,
        frames,
        world_deltas: Some(world_deltas),
        normalized_hip_y: 0.94,
    }
}
