use crate::motion::SceneEvaluator;
use crate::skeleton::{Bone, EvaluatedActor};
use glam::{Vec3, Vec4};
use misen_core::{Anchor, CameraMove, InlineQuery, ShotSpec, TargetRef};
use serde::Serialize;

fn shot_subject_actor<'a>(
    shot: &ShotSpec,
    actors: &'a [EvaluatedActor],
) -> Option<&'a EvaluatedActor> {
    let target_name = match &shot.movement {
        CameraMove::Frame { target, .. }
        | CameraMove::Track { target, .. }
        | CameraMove::Orbit { target, .. }
        | CameraMove::Push { target, .. }
        | CameraMove::Truck { target, .. }
        | CameraMove::Crane { target, .. }
        | CameraMove::DollyZoom { target, .. }
        | CameraMove::Static { look: target, .. } => match target {
            TargetRef::ActorAnchor { actor, .. } => Some(actor.as_str()),
            TargetRef::Point(_) => None,
        },
        CameraMove::Ots { look, .. } => Some(look.as_str()),
        CameraMove::Whip { to, .. } => match to {
            TargetRef::ActorAnchor { actor, .. } => Some(actor.as_str()),
            TargetRef::Point(_) => None,
        },
        CameraMove::Pan { .. } | CameraMove::Tilt { .. } => None,
    };
    target_name
        .and_then(|name| actors.iter().find(|a| a.name == name))
        .or_else(|| actors.first())
}

#[derive(Debug, Clone, Serialize)]
pub struct AxisCrossing {
    pub at_s: f32,
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct QueryResult {
    pub query: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiagnosticReport {
    pub ok: bool,
    pub strict_ok: bool,
    pub duration_s: f32,
    pub aspect: String,
    pub actors: usize,
    pub shots: usize,
    pub frames: usize,
    pub cpu_fk_ms: f64,
    pub in_frame_pct: f32,
    pub head_clipped_frames: usize,
    pub min_foot_y_m: f32,
    pub axis_crossings: Vec<AxisCrossing>,
    pub queries: Vec<QueryResult>,
    pub warnings: Vec<String>,
}

pub fn run_diagnostics(eval: &SceneEvaluator, fps: u32) -> DiagnosticReport {
    let t0 = std::time::Instant::now();
    let ir = eval.ir();
    let duration_s = ir.total_duration();
    let aspect = ir.stage.aspect.ratio();
    let num_frames = (duration_s * fps as f32).round().max(1.0) as usize;

    let mut in_frame_ok = 0usize;
    let mut head_clipped = 0usize;
    let mut min_foot_y = f32::MAX;
    let mut axis_crossings = Vec::new();
    let mut prev_shot: Option<(usize, f32)> = None;

    for f in 0..num_frames {
        let t = f as f32 / fps as f32;
        let frame = eval.eval_frame(t, aspect);
        let vp = frame.camera.proj_matrix(aspect) * frame.camera.view_matrix();

        // Track floor penetration across all actors
        for act in &frame.actors {
            let ly = act.joint_pos[Bone::LFoot as usize].y - 0.04;
            let ry = act.joint_pos[Bone::RFoot as usize].y - 0.04;
            min_foot_y = min_foot_y.min(ly).min(ry);
        }

        // Subject framing check: check the active shot's targeted actor (fallback to actor[0])
        if let Some(subject) = shot_subject_actor(&ir.shots[frame.shot_idx], &frame.actors) {
            let head = subject.anchor_pos(Anchor::Head);
            let chest = subject.anchor_pos(Anchor::Chest);
            let proj = |pt: Vec3| -> Option<Vec3> {
                let c = vp * Vec4::new(pt.x, pt.y, pt.z, 1.0);
                if c.w <= 0.001 {
                    return None;
                }
                Some(c.truncate() / c.w)
            };
            let head_ok = proj(head)
                .map(|n| n.x.abs() <= 0.96 && n.y.abs() <= 0.96 && n.z >= 0.0 && n.z <= 1.0)
                .unwrap_or(false);
            let chest_ok = proj(chest)
                .map(|n| n.x.abs() <= 0.92 && n.y.abs() <= 0.92 && n.z >= 0.0 && n.z <= 1.0)
                .unwrap_or(false);
            if head_ok && chest_ok {
                in_frame_ok += 1;
            }
            if !head_ok {
                head_clipped += 1;
            }

            // 180-degree line of action check:
            // If >= 2 actors, line of action is actor0 -> actor1; else world +Z axis through actor0.
            let hero_chest = frame.actors[0].anchor_pos(Anchor::Chest);
            let line_dir = if frame.actors.len() >= 2 {
                let d = frame.actors[1].anchor_pos(Anchor::Pelvis) - hero_chest;
                Vec3::new(d.x, 0.0, d.z).normalize_or_zero()
            } else {
                Vec3::Z
            };
            let line_normal = Vec3::new(-line_dir.z, 0.0, line_dir.x);
            let cam_rel = frame.camera.eye - hero_chest;
            let dot = cam_rel.dot(line_normal);
            // Apply deadzone so cameras grazing the axis do not flip on floating-point noise
            let side_sign = if dot.abs() > 1e-3 {
                dot.signum()
            } else {
                prev_shot.map(|(_, s)| s).unwrap_or(0.0)
            };

            if let Some((last_idx, last_sign)) = prev_shot {
                if last_idx != frame.shot_idx
                    && side_sign != 0.0
                    && last_sign != 0.0
                    && side_sign * last_sign < 0.0
                {
                    axis_crossings.push(AxisCrossing {
                        at_s: (t * 100.0).round() / 100.0,
                        from: ir.shots[last_idx].name.clone(),
                        to: ir.shots[frame.shot_idx].name.clone(),
                    });
                }
            }
            prev_shot = Some((frame.shot_idx, side_sign));
        }
    }

    // Evaluate inline queries
    let mut queries = Vec::new();
    for q in &ir.queries {
        match q {
            InlineQuery::Distance {
                actor_a,
                actor_b,
                at_s,
            } => {
                let acts = eval.eval_actors_at(*at_s);
                let pa = acts
                    .iter()
                    .find(|a| a.name == *actor_a)
                    .map(|a| a.anchor_pos(Anchor::Pelvis))
                    .unwrap_or(Vec3::ZERO);
                let pb = acts
                    .iter()
                    .find(|a| a.name == *actor_b)
                    .map(|a| a.anchor_pos(Anchor::Pelvis))
                    .unwrap_or(Vec3::ZERO);
                let d3 = pa.distance(pb);
                let dxz = (pa.x - pb.x).hypot(pa.z - pb.z);
                queries.push(QueryResult {
                    query: format!("distance({actor_a}, {actor_b}, at={at_s:.2})"),
                    summary: format!("dist_3d={d3:.2}m dist_xz={dxz:.2}m"),
                });
            }
            InlineQuery::Framing { shot, actor } => {
                if let Some((s_idx, s)) = ir.shots.iter().enumerate().find(|(_, s)| s.name == *shot)
                {
                    let samples = 12usize;
                    let mut ok_cnt = 0usize;
                    for k in 0..samples {
                        let t = s.t_start + ((k as f32 + 0.5) / samples as f32) * s.duration();
                        let fr = eval.eval_frame(t, aspect);
                        if fr.shot_idx == s_idx {
                            let vp = fr.camera.proj_matrix(aspect) * fr.camera.view_matrix();
                            if let Some(a) = fr.actors.iter().find(|a| a.name == *actor) {
                                let c = vp * Vec4::from((a.anchor_pos(Anchor::Head), 1.0));
                                if c.w > 0.001 {
                                    let n = c.truncate() / c.w;
                                    if n.x.abs() <= 0.96
                                        && n.y.abs() <= 0.96
                                        && n.z >= 0.0
                                        && n.z <= 1.0
                                    {
                                        ok_cnt += 1;
                                    }
                                }
                            }
                        }
                    }
                    let pct = (ok_cnt as f32 / samples as f32) * 100.0;
                    queries.push(QueryResult {
                        query: format!("framing({shot}, {actor})"),
                        summary: format!("in_frame={pct:.0}%"),
                    });
                }
            }
        }
    }

    let min_foot_y = if min_foot_y == f32::MAX {
        0.0
    } else {
        min_foot_y
    };
    let in_frame_pct = if ir.actors.is_empty() {
        100.0
    } else {
        (in_frame_ok as f32 / num_frames as f32) * 100.0
    };
    let mut warnings = Vec::new();
    if in_frame_pct < 95.0 {
        warnings.push(format!("primary actor in_frame={in_frame_pct:.1}% (< 95%)"));
    }
    if head_clipped > 0 {
        warnings.push(format!("head clipped in {head_clipped} frame(s)"));
    }
    if min_foot_y < -0.05 {
        warnings.push(format!(
            "foot penetration detected: min_foot_y={min_foot_y:+.3}m"
        ));
    }
    for ac in &axis_crossings {
        warnings.push(format!(
            "{}->{} crosses 180-deg line at {:.2}s",
            ac.from, ac.to, ac.at_s
        ));
    }

    let strict_ok = warnings.is_empty();
    DiagnosticReport {
        ok: true,
        strict_ok,
        duration_s,
        aspect: ir.stage.aspect.label().to_string(),
        actors: ir.actors.len(),
        shots: ir.shots.len(),
        frames: num_frames,
        cpu_fk_ms: t0.elapsed().as_secs_f64() * 1000.0,
        in_frame_pct,
        head_clipped_frames: head_clipped,
        min_foot_y_m: min_foot_y,
        axis_crossings,
        queries,
        warnings,
    }
}
