use crate::ir::{Anchor, CameraMove, ComposeRule, HandSide, ShotSpec, SpeedRamp, TargetRef};
use glam::{Mat4, Quat, Vec3};

#[derive(Debug, Clone, Copy)]
pub struct CameraState {
    pub eye: Vec3,
    pub target: Vec3,
    pub fov_y_rad: f32,
    pub roll_rad: f32,
    pub near: f32,
    pub far: f32,
    pub shot_idx: usize,
}

impl CameraState {
    pub fn view_matrix(&self) -> Mat4 {
        let raw_fwd = self.target - self.eye;
        let (fwd, safe_target) = if raw_fwd.length_squared() < 1e-8 {
            (-Vec3::Z, self.eye - Vec3::Z)
        } else {
            (raw_fwd.normalize(), self.target)
        };
        let base_up = if fwd.y.abs() > 0.98 { Vec3::Z } else { Vec3::Y };
        let up = if self.roll_rad.abs() > 1e-5 {
            Quat::from_axis_angle(fwd, self.roll_rad) * base_up
        } else {
            base_up
        };
        Mat4::look_at_rh(self.eye, safe_target, up)
    }

    pub fn proj_matrix(&self, aspect: f32) -> Mat4 {
        Mat4::perspective_rh(self.fov_y_rad, aspect, self.near, self.far)
    }
}

/// 35mm full-frame vertical FOV (24mm sensor height).
pub fn lens_to_fov_y(lens_mm: f32) -> f32 {
    2.0 * (12.0_f32 / lens_mm.clamp(12.0, 250.0)).atan()
}

/// Distance required so a vertical span `frame_height` fills the vertical sensor at `lens_mm`.
pub fn framing_distance(frame_height: f32, lens_mm: f32) -> f32 {
    let half_tan = 12.0_f32 / lens_mm.clamp(12.0, 250.0);
    (frame_height * 0.5) / half_tan
}

/// Evaluate speed ramp instantaneous rate at normalized shot time `u` in [0, 1].
pub fn eval_speed_rate(ramp: &SpeedRamp, u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    match *ramp {
        SpeedRamp::Constant(r) => r.max(0.05),
        SpeedRamp::Two(a, b) => (a + (b - a) * u).max(0.05),
        SpeedRamp::Three(a, b, c) => {
            if u <= 0.5 {
                let s = u * 2.0;
                let e = s * s * (3.0 - 2.0 * s);
                (a + (b - a) * e).max(0.05)
            } else {
                let s = (u - 0.5) * 2.0;
                let e = s * s * (3.0 - 2.0 * s);
                (b + (c - b) * e).max(0.05)
            }
        }
    }
}

/// Integrate a shot's speed ramp from 0..local_u to compute world-time elapsed inside the shot.
pub fn map_shot_time(ramp: &SpeedRamp, local_u: f32, shot_dur: f32) -> f32 {
    let u = local_u.clamp(0.0, 1.0);
    match *ramp {
        SpeedRamp::Constant(r) => r.max(0.05) * u * shot_dur,
        _ => {
            let steps = 32usize;
            let du = u / steps as f32;
            let mut sum = 0.0_f32;
            for i in 0..steps {
                let mid = (i as f32 + 0.5) * du;
                sum += eval_speed_rate(ramp, mid) * du;
            }
            sum * shot_dur
        }
    }
}

fn resolve_target(tref: &TargetRef, lookup_anchor: &impl Fn(&str, Anchor) -> Vec3) -> Vec3 {
    match tref {
        TargetRef::ActorAnchor { actor, anchor } => lookup_anchor(actor, *anchor),
        TargetRef::Point(p) => *p,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn eval_shot_camera(
    shot: &ShotSpec,
    shot_idx: usize,
    local_u: f32,
    global_t: f32,
    aspect: f32,
    lookup_anchor: impl Fn(&str, Anchor) -> Vec3,
    actor_height: impl Fn(&str) -> f32,
) -> CameraState {
    let u = local_u.clamp(0.0, 1.0);
    let mut lens_mm = shot.lens_mm.sample(u);

    let (mut eye, mut target) = match &shot.movement {
        CameraMove::Frame {
            target: tref,
            shot: size,
            side,
            angle,
            rule,
            pitch_override,
        } => {
            let (actor_h, base_target) = match tref {
                TargetRef::ActorAnchor { actor, anchor } => {
                    let h = actor_height(actor);
                    let pos = lookup_anchor(actor, *anchor);
                    (h, pos)
                }
                TargetRef::Point(p) => (1.75, *p),
            };
            let fh = size.frame_height(actor_h);
            let dist = framing_distance(fh, lens_mm);
            let yaw = side.yaw_deg().to_radians();
            let pitch = pitch_override
                .unwrap_or_else(|| angle.pitch_deg())
                .clamp(-85.0, 85.0)
                .to_radians();
            let horiz = dist * pitch.cos();
            let eye_pos = base_target
                + Vec3::new(
                    horiz * yaw.sin(),
                    (dist * pitch.sin()).max(0.25 - base_target.y),
                    horiz * yaw.cos(),
                );

            // Apply rule-of-thirds horizontal framing shift in camera-right axis
            let fwd = (base_target - eye_pos).normalize_or_zero();
            let right = fwd.cross(Vec3::Y).normalize_or_zero();
            let frame_w = fh * aspect;
            let shift = match rule {
                ComposeRule::Center => 0.0,
                // Place subject on left third line -> shift look target slightly right
                ComposeRule::ThirdsLeft => frame_w * 0.16,
                ComposeRule::ThirdsRight => -frame_w * 0.16,
            };
            (eye_pos, base_target + right * shift)
        }
        CameraMove::Static { at, look } => (*at, resolve_target(look, &lookup_anchor)),
        CameraMove::Track {
            target: tref,
            offset,
            ..
        } => {
            let tgt = resolve_target(tref, &lookup_anchor);
            let e = Vec3::new(tgt.x + offset.x, offset.y.max(0.25), tgt.z + offset.z);
            (e, tgt)
        }
        CameraMove::Orbit {
            target: tref,
            radius,
            yaw,
            height,
        } => {
            let tgt = resolve_target(tref, &lookup_anchor);
            let ang = yaw.sample(u).to_radians();
            let e = Vec3::new(
                tgt.x + radius * ang.sin(),
                height.max(0.25),
                tgt.z + radius * ang.cos(),
            );
            (e, tgt)
        }
        CameraMove::Push {
            target: tref,
            from,
            to,
            ease,
        } => {
            let tgt = resolve_target(tref, &lookup_anchor);
            let rel = from.lerp(*to, ease.apply(u));
            let e = Vec3::new(tgt.x + rel.x, rel.y.max(0.25), tgt.z + rel.z);
            (e, tgt)
        }
        CameraMove::Truck {
            target: tref,
            lateral,
            dist,
            height,
        } => {
            let tgt = resolve_target(tref, &lookup_anchor);
            let lat = lateral.sample(u);
            let e = Vec3::new(tgt.x + lat, height.max(0.25), tgt.z + *dist);
            let look = Vec3::new(tgt.x + lat * 0.25, tgt.y, tgt.z);
            (e, look)
        }
        CameraMove::Crane {
            target: tref,
            height,
            dist,
            yaw,
        } => {
            let tgt = resolve_target(tref, &lookup_anchor);
            let ang = yaw.sample(u).to_radians();
            let h = height.sample(u).max(0.25);
            let e = Vec3::new(tgt.x + dist * ang.sin(), h, tgt.z + dist * ang.cos());
            (e, tgt)
        }
        CameraMove::Pan { at, yaw, pitch } => {
            let y = yaw.sample(u).to_radians();
            let p = pitch.to_radians();
            let dir = Vec3::new(p.cos() * y.sin(), p.sin(), -p.cos() * y.cos());
            (*at, *at + dir * 3.0)
        }
        CameraMove::Tilt { at, pitch, yaw } => {
            let y = yaw.to_radians();
            let p = pitch.sample(u).to_radians();
            let dir = Vec3::new(p.cos() * y.sin(), p.sin(), -p.cos() * y.cos());
            (*at, *at + dir * 3.0)
        }
        CameraMove::Ots {
            over,
            look,
            side,
            dist,
            height,
        } => {
            let over_pos = lookup_anchor(over, Anchor::Head);
            let look_pos = lookup_anchor(look, Anchor::Chest);
            let dir = (look_pos - over_pos).normalize_or_zero();
            let right = dir.cross(Vec3::Y).normalize_or_zero();
            let side_sign = match side {
                HandSide::Right => 1.0,
                HandSide::Left => -1.0,
            };
            let eye_pos = over_pos - dir * *dist + right * (0.48 * side_sign);
            let eye_pos = Vec3::new(eye_pos.x, height.max(0.35), eye_pos.z);
            (eye_pos, look_pos)
        }
        CameraMove::DollyZoom {
            target: tref,
            shot: size,
            lens,
        } => {
            let (actor_h, tgt) = match tref {
                TargetRef::ActorAnchor { actor, anchor } => {
                    (actor_height(actor), lookup_anchor(actor, *anchor))
                }
                TargetRef::Point(p) => (1.75, *p),
            };
            lens_mm = lens.sample(u);
            let dist = framing_distance(size.frame_height(actor_h), lens_mm);
            let e = Vec3::new(tgt.x + dist * 0.25, tgt.y + 0.06, tgt.z + dist * 0.968);
            (e, tgt)
        }
        CameraMove::Whip { from, to, at, ease } => {
            let p0 = resolve_target(from, &lookup_anchor);
            let p1 = resolve_target(to, &lookup_anchor);
            (*at, p0.lerp(p1, ease.apply(u)))
        }
    };

    if let Some(hh) = shot.handheld {
        let f = hh.freq * std::f32::consts::TAU;
        let dx = (global_t * f * 0.71).sin() * hh.amp + (global_t * f * 1.37).cos() * hh.amp * 0.35;
        let dy = (global_t * f * 0.53 + 1.1).cos() * hh.amp * 0.85;
        let fwd = (target - eye).normalize_or_zero();
        let right = {
            let r = fwd.cross(Vec3::Y).normalize_or_zero();
            if r.length_squared() > 0.5 {
                r
            } else {
                Vec3::X
            }
        };
        let shake = right * dx + Vec3::Y * dy;
        eye += shake;
        target += shake * 0.4;
    }

    CameraState {
        eye,
        target,
        fov_y_rad: lens_to_fov_y(lens_mm),
        roll_rad: shot.dutch_deg.to_radians(),
        near: 0.1,
        far: 60.0,
        shot_idx,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::ShotSize;

    #[test]
    fn speed_ramp_slowmo_integrates_smoothly() {
        let ramp = SpeedRamp::Three(1.0, 0.25, 1.0);
        let t0 = map_shot_time(&ramp, 0.0, 2.0);
        let t_mid = map_shot_time(&ramp, 0.5, 2.0);
        let t1 = map_shot_time(&ramp, 1.0, 2.0);
        assert!((t0 - 0.0).abs() < 1e-5);
        assert!(t_mid > 0.0 && t_mid < t1);
        assert!(t1 < 2.0 && t1 > 1.0);
    }

    #[test]
    fn dolly_zoom_preserves_subject_screen_height() {
        let h = ShotSize::Ms.frame_height(1.75);
        let d_wide = framing_distance(h, 28.0);
        let d_tele = framing_distance(h, 85.0);
        let tan_wide = 12.0 / 28.0;
        let tan_tele = 12.0 / 85.0;
        assert!(((d_wide * tan_wide) - (d_tele * tan_tele)).abs() < 1e-4);
    }

    #[test]
    fn framing_cu_closer_than_ws() {
        let d_cu = framing_distance(ShotSize::Cu.frame_height(1.75), 50.0);
        let d_ws = framing_distance(ShotSize::Ws.frame_height(1.75), 50.0);
        assert!(d_cu < d_ws);
    }
}
