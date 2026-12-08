pub mod glb_export;
pub mod pose;
pub mod renderer;
pub mod video;

use misen_cloth::{SceneClothSimulator, SolverSettings};
use misen_core::{CameraMove, MisenError};
use misen_rig::{SceneEvaluator, SceneMesh, SkinnedVertex};
use serde::Serialize;
use std::path::PathBuf;
use std::time::Instant;

pub use glb_export::export_animated_glb;
pub use renderer::{HeadlessRenderer, RenderedTargets};
pub use video::find_ffmpeg;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PassKind {
    Clay,
    Depth,
    Normal,
    Pose,
}

impl PassKind {
    pub fn parse_list(raw: &str) -> Result<Vec<Self>, MisenError> {
        let mut out = Vec::new();
        for tok in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let k = match tok {
                "clay" => Self::Clay,
                "depth" => Self::Depth,
                "normal" => Self::Normal,
                "pose" => Self::Pose,
                other => {
                    return Err(MisenError::Render(format!(
                        "unknown render pass '{other}' (expected clay, depth, normal, pose)"
                    )))
                }
            };
            if !out.contains(&k) {
                out.push(k);
            }
        }
        if out.is_empty() {
            out.push(Self::Clay);
        }
        Ok(out)
    }

    pub fn filename(self) -> &'static str {
        match self {
            Self::Clay => "clay.mp4",
            Self::Depth => "depth.mp4",
            Self::Normal => "normal.mp4",
            Self::Pose => "pose.mp4",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct RenderSummary {
    pub adapter: String,
    pub backend: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub frames: usize,
    pub cold_init_ms: f64,
    pub sheet_ms: Option<f64>,
    pub video_total_ms: Option<f64>,
    pub effective_fps: Option<f64>,
    pub outputs: Vec<String>,
}

pub struct RenderJob<'a> {
    pub mesh: &'a SceneMesh,
    pub eval: &'a SceneEvaluator,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub passes: Vec<PassKind>,
    pub sheet_path: Option<PathBuf>,
    pub video_out: Option<PathBuf>,
    pub glb_out: Option<PathBuf>,
    pub ffmpeg_bin: Option<PathBuf>,
    /// Sub-frame shutter samples for cinema motion blur on clay pass (1 = off, 3 = crisp 180-deg shutter)
    pub motion_blur_samples: u32,
}

pub fn execute_render_job(job: RenderJob<'_>) -> Result<RenderSummary, MisenError> {
    let ir = job.eval.ir();
    let duration = ir.total_duration();
    let aspect = job.width as f32 / job.height as f32;
    let fps = job.fps.max(1);
    let num_frames = (duration * fps as f32).round().max(1.0) as usize;

    let mut outputs = Vec::new();
    let mut sheet_ms = None;

    // 0. Optional animated .glb export escape hatch (zero GPU overhead)
    if let Some(ref glb_path) = job.glb_out {
        export_animated_glb(job.mesh, job.eval, fps, glb_path)?;
        outputs.push(glb_path.display().to_string());
    }

    let need_gpu = job.sheet_path.is_some() || job.video_out.is_some();
    if !need_gpu {
        return Ok(RenderSummary {
            adapter: "none (glb-only)".into(),
            backend: "CPU".into(),
            width: job.width,
            height: job.height,
            fps,
            frames: num_frames,
            cold_init_ms: 0.0,
            sheet_ms: None,
            video_total_ms: None,
            effective_fps: None,
            outputs,
        });
    }

    let t_init = Instant::now();
    let mut renderer = HeadlessRenderer::new(job.mesh, job.width, job.height, &ir.stage)?;
    let cold_init_ms = t_init.elapsed().as_secs_f64() * 1000.0;

    let has_cloth = ir.actors.iter().any(|a| !a.garments.is_empty());
    let mut cloth_verts: Vec<SkinnedVertex> = Vec::new();

    // 1. Optional 3x3 storyboard contact sheet
    if let Some(ref sheet_path) = job.sheet_path {
        let ts = Instant::now();
        let mut sheet_cloth = if has_cloth {
            let sim = SceneClothSimulator::from_scene(ir, job.eval, SolverSettings::default());
            if let Some(ref s) = sim {
                renderer.init_cloth_buffers(s.total_vertices(), &s.build_indices());
            }
            sim
        } else {
            None
        };
        let mut frames = Vec::with_capacity(9);
        for k in 0..9 {
            let t = ((k as f32 + 0.5) / 9.0) * duration;
            let fs = job.eval.eval_frame(t, aspect);
            if let Some(ref mut sim) = sheet_cloth {
                sim.step_to(job.eval, fs.world_t);
                sim.build_vertices(&mut cloth_verts);
                renderer.upload_cloth_vertices(&cloth_verts);
            }
            let res = renderer.render_single_sync(
                &fs.camera,
                &fs.bone_palette,
                &fs.actors,
                &ir.stage,
                fs.fade_factor,
                false,
                false,
            );
            frames.push(res.clay);
        }
        let refs: Vec<&[u8]> = frames.iter().map(|v| v.as_slice()).collect();
        let tile_w = 426u32;
        let tile_h = ((tile_w as f32 / aspect).round() as u32).max(120);
        let (gw, gh, rgba) =
            pose::compose_grid(&refs, job.width, job.height, 3, 3, tile_w, tile_h, 8);
        pose::save_png(sheet_path, gw, gh, &rgba)?;
        sheet_ms = Some(ts.elapsed().as_secs_f64() * 1000.0);
        outputs.push(sheet_path.display().to_string());
    }

    // 2. Optional ping-pong dual-buffered multi-pass MP4 export
    let mut video_total_ms = None;
    let mut effective_fps = None;

    if let Some(ref video_out) = job.video_out {
        let ffmpeg = find_ffmpeg(job.ffmpeg_bin.as_deref()).ok_or_else(|| {
            MisenError::Render(
                "no ffmpeg binary with libx264 found; pass --ffmpeg <path> or set FFMPEG_BIN"
                    .into(),
            )
        })?;

        let is_single_mp4 = video_out
            .extension()
            .and_then(|s| s.to_str())
            .map(|e| e.eq_ignore_ascii_case("mp4"))
            .unwrap_or(false);

        let mut active_passes = job.passes.clone();
        if is_single_mp4 {
            active_passes = vec![active_passes[0]];
        } else {
            std::fs::create_dir_all(video_out)?;
        }

        let need_depth = active_passes.contains(&PassKind::Depth);
        let need_normal = active_passes.contains(&PassKind::Normal);
        let need_pose = active_passes.contains(&PassKind::Pose);

        let mut pipes: Vec<(PassKind, video::VideoPipe)> = Vec::new();
        for &pk in &active_passes {
            let p = if is_single_mp4 {
                video_out.clone()
            } else {
                video_out.join(pk.filename())
            };
            let pipe = video::VideoPipe::spawn(&ffmpeg, &p, job.width, job.height, job.fps)?;
            outputs.push(p.display().to_string());
            pipes.push((pk, pipe));
        }

        let tv = Instant::now();
        let mut video_cloth = if has_cloth {
            let sim = SceneClothSimulator::from_scene(ir, job.eval, SolverSettings::default());
            if let Some(ref s) = sim {
                renderer.init_cloth_buffers(s.total_vertices(), &s.build_indices());
            }
            sim
        } else {
            None
        };
        let mut pose_buf = if need_pose {
            vec![0u8; (job.width * job.height * 4) as usize]
        } else {
            Vec::new()
        };
        let mb_samples = job.motion_blur_samples.clamp(1, 8) as usize;
        let dt = 1.0 / fps as f32;
        let shutter_s = 0.5 * dt; // Classic 180-degree cinema shutter

        // Frame-rate-independent Steadicam exponential smoothing (resets cleanly on hard shot cuts;
        // skipped on Static/Pan/Tilt/Whip so fixed shots & whip pans stay crisp; honors Track { lag }).
        let mut smooth_eye: Option<glam::Vec3> = None;
        let mut smooth_target: Option<glam::Vec3> = None;
        let mut last_shot_idx: Option<usize> = None;

        let mut eval_smoothed = |t: f32| {
            let mut st = job.eval.eval_frame(t, aspect);
            let shot = &ir.shots[st.shot_idx];
            let damping_tau = match &shot.movement {
                CameraMove::Static { .. }
                | CameraMove::Pan { .. }
                | CameraMove::Tilt { .. }
                | CameraMove::Whip { .. } => 0.0,
                CameraMove::Track { lag, .. } if *lag > 1e-4 => *lag,
                _ => 0.19, // ~alpha=0.16 at 30fps, now consistent across 24/30/60fps
            };
            if damping_tau <= 1e-4 || last_shot_idx != Some(st.shot_idx) {
                smooth_eye = Some(st.camera.eye);
                smooth_target = Some(st.camera.target);
                last_shot_idx = Some(st.shot_idx);
            } else if let (Some(se), Some(stgt)) = (smooth_eye, smooth_target) {
                let alpha = (1.0 - (-dt / damping_tau).exp()).clamp(0.02, 1.0);
                let ne = se.lerp(st.camera.eye, alpha);
                let nt = stgt.lerp(st.camera.target, alpha);
                smooth_eye = Some(ne);
                smooth_target = Some(nt);
                st.camera.eye = ne;
                st.camera.target = nt;
            }
            st
        };

        if mb_samples > 1 {
            // Symmetric sub-frame cinema motion blur on clay pass across [-0.5*shutter, +0.5*shutter],
            // while keeping depth/normal/pose razor-sharp at frame center!
            let px_len = (job.width * job.height * 4) as usize;
            let mut clay_acc = vec![0u32; px_len];
            let mut clay_out = vec![0u8; px_len];
            let center_sample_idx = mb_samples / 2;

            for f in 0..num_frames {
                let t_center = f as f32 / fps as f32;
                let center_state = eval_smoothed(t_center);
                if let Some(ref mut sim) = video_cloth {
                    sim.step_to(job.eval, center_state.world_t);
                    sim.build_vertices(&mut cloth_verts);
                    renderer.upload_cloth_vertices(&cloth_verts);
                }
                clay_acc.fill(0);
                let mut depth_out = Vec::new();
                let mut normal_out = Vec::new();

                for s in 0..mb_samples {
                    let frac = (s as f32 / (mb_samples - 1) as f32) - 0.5;
                    let is_center = s == center_sample_idx;
                    let (cam, bones, actors_ref) = if is_center && (frac.abs() < 1e-4) {
                        (
                            center_state.camera,
                            center_state.bone_palette,
                            center_state.actors.clone(),
                        )
                    } else {
                        let t_sub = (t_center + frac * shutter_s).clamp(0.0, duration);
                        let mut sub_state = job.eval.eval_frame(t_sub, aspect);
                        if sub_state.shot_idx == center_state.shot_idx {
                            sub_state.camera = center_state.camera;
                        }
                        (sub_state.camera, sub_state.bone_palette, sub_state.actors)
                    };
                    let targets = renderer.render_single_sync(
                        &cam,
                        &bones,
                        &actors_ref,
                        &ir.stage,
                        center_state.fade_factor,
                        is_center && need_depth,
                        is_center && need_normal,
                    );
                    for (a, &v) in clay_acc.iter_mut().zip(targets.clay.iter()) {
                        *a += v as u32;
                    }
                    if is_center {
                        if need_depth {
                            depth_out = targets.depth;
                        }
                        if need_normal {
                            normal_out = targets.normal;
                        }
                    }
                }

                let denom = mb_samples as u32;
                for (o, &a) in clay_out.iter_mut().zip(clay_acc.iter()) {
                    *o = (a / denom) as u8;
                }
                if need_pose {
                    pose::render_pose_frame(
                        &center_state.actors,
                        &center_state.camera,
                        job.width,
                        job.height,
                        &mut pose_buf,
                    );
                }
                for (pk, pipe) in &mut pipes {
                    match pk {
                        PassKind::Clay => pipe.write_frame(&clay_out)?,
                        PassKind::Depth => pipe.write_frame(&depth_out)?,
                        PassKind::Normal => pipe.write_frame(&normal_out)?,
                        PassKind::Pose => pipe.write_frame(&pose_buf)?,
                    }
                }
            }
        } else {
            // Fast ping-pong dual-buffered path (1 sample/frame)
            let mut prev_state = eval_smoothed(0.0);
            if let Some(ref mut sim) = video_cloth {
                sim.step_to(job.eval, prev_state.world_t);
                sim.build_vertices(&mut cloth_verts);
                renderer.upload_cloth_vertices(&cloth_verts);
            }
            renderer.submit_frame(
                0,
                &prev_state.camera,
                &prev_state.bone_palette,
                &prev_state.actors,
                &ir.stage,
                prev_state.fade_factor,
                need_depth,
                need_normal,
            );

            let mut prev_slot = 0usize;
            for f in 1..num_frames {
                let next_slot = f & 1;
                let next_t = f as f32 / fps as f32;
                let next_state = eval_smoothed(next_t);
                if let Some(ref mut sim) = video_cloth {
                    sim.step_to(job.eval, next_state.world_t);
                    sim.build_vertices(&mut cloth_verts);
                    renderer.upload_cloth_vertices(&cloth_verts);
                }

                renderer.submit_frame(
                    next_slot,
                    &next_state.camera,
                    &next_state.bone_palette,
                    &next_state.actors,
                    &ir.stage,
                    next_state.fade_factor,
                    need_depth,
                    need_normal,
                );

                let targets = renderer.read_slot(prev_slot, need_depth, need_normal);
                if need_pose {
                    pose::render_pose_frame(
                        &prev_state.actors,
                        &prev_state.camera,
                        job.width,
                        job.height,
                        &mut pose_buf,
                    );
                }
                for (pk, pipe) in &mut pipes {
                    match pk {
                        PassKind::Clay => pipe.write_frame(&targets.clay)?,
                        PassKind::Depth => pipe.write_frame(&targets.depth)?,
                        PassKind::Normal => pipe.write_frame(&targets.normal)?,
                        PassKind::Pose => pipe.write_frame(&pose_buf)?,
                    }
                }

                prev_state = next_state;
                prev_slot = next_slot;
            }

            let targets = renderer.read_slot(prev_slot, need_depth, need_normal);
            if need_pose {
                pose::render_pose_frame(
                    &prev_state.actors,
                    &prev_state.camera,
                    job.width,
                    job.height,
                    &mut pose_buf,
                );
            }
            for (pk, pipe) in &mut pipes {
                match pk {
                    PassKind::Clay => pipe.write_frame(&targets.clay)?,
                    PassKind::Depth => pipe.write_frame(&targets.depth)?,
                    PassKind::Normal => pipe.write_frame(&targets.normal)?,
                    PassKind::Pose => pipe.write_frame(&pose_buf)?,
                }
            }
        }
        for (_, pipe) in pipes {
            pipe.finish()?;
        }

        let elapsed_ms = tv.elapsed().as_secs_f64() * 1000.0;
        video_total_ms = Some(elapsed_ms);
        effective_fps = Some(num_frames as f64 / (elapsed_ms / 1000.0));
    }

    Ok(RenderSummary {
        adapter: renderer.adapter_name,
        backend: renderer.backend_name,
        width: job.width,
        height: job.height,
        fps,
        frames: num_frames,
        cold_init_ms,
        sheet_ms,
        video_total_ms,
        effective_fps,
        outputs,
    })
}
