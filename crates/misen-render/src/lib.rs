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

/// Frame-rate-independent Steadicam camera smoothing time constant (seconds).
/// Returns 0.0 for shots requiring exact synchronization or instant response (Static/Pan/Tilt/Whip/DollyZoom).
pub fn camera_damping_tau(movement: &CameraMove) -> f32 {
    match movement {
        CameraMove::Static { .. }
        | CameraMove::Pan { .. }
        | CameraMove::Tilt { .. }
        | CameraMove::Whip { .. }
        | CameraMove::DollyZoom { .. } => 0.0,
        CameraMove::Track { lag, .. } if *lag > 1e-4 => *lag,
        _ => 0.19,
    }
}

/// Frame-rate-independent Steadicam exponential camera smoother shared by both GPU and CPU-only video paths.
#[derive(Default)]
struct CameraSmoother {
    eye: Option<glam::Vec3>,
    target: Option<glam::Vec3>,
    last_shot_idx: Option<usize>,
}

impl CameraSmoother {
    fn eval(
        &mut self,
        eval: &SceneEvaluator,
        t: f32,
        aspect: f32,
        dt: f32,
    ) -> misen_rig::FrameState {
        let mut st = eval.eval_frame(t, aspect);
        let shot = &eval.ir().shots[st.shot_idx];
        let damping_tau = camera_damping_tau(&shot.movement);
        if damping_tau <= 1e-4 || self.last_shot_idx != Some(st.shot_idx) {
            self.eye = Some(st.camera.eye);
            self.target = Some(st.camera.target);
            self.last_shot_idx = Some(st.shot_idx);
        } else if let (Some(se), Some(stgt)) = (self.eye, self.target) {
            let alpha = (1.0 - (-dt / damping_tau).exp()).clamp(0.02, 1.0);
            let ne = se.lerp(st.camera.eye, alpha);
            let nt = stgt.lerp(st.camera.target, alpha);
            self.eye = Some(ne);
            self.target = Some(nt);
            st.camera.eye = ne;
            st.camera.target = nt;
        }
        st
    }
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

    let active_passes = if job.passes.is_empty() {
        vec![PassKind::Clay]
    } else {
        job.passes.clone()
    };

    let is_single_mp4 = job
        .video_out
        .as_ref()
        .and_then(|p| p.extension())
        .and_then(|s| s.to_str())
        .map(|e| e.eq_ignore_ascii_case("mp4"))
        .unwrap_or(false);

    if let Some(ref video_out) = job.video_out {
        if is_single_mp4 && active_passes.len() > 1 {
            return Err(MisenError::Semantic {
                message: format!(
                    "single-file output '{}' cannot hold {} passes ({:?})",
                    video_out.display(),
                    active_passes.len(),
                    active_passes
                ),
                hint: Some(
                    "pass an output directory (e.g. `-o out/ --passes clay,depth,normal,pose`) for multi-pass export"
                        .into(),
                ),
            });
        }
    }

    let need_gpu_video =
        job.video_out.is_some() && active_passes.iter().any(|&p| p != PassKind::Pose);
    let need_gpu = job.sheet_path.is_some() || need_gpu_video;

    if !need_gpu {
        // CPU-only path: GLB-only or pose-only video (zero GPU startup overhead!)
        if let Some(ref video_out) = job.video_out {
            let ffmpeg = find_ffmpeg(job.ffmpeg_bin.as_deref()).ok_or_else(|| {
                MisenError::Render(
                    "no ffmpeg binary with libx264 found; pass --ffmpeg <path> or set FFMPEG_BIN"
                        .into(),
                )
            })?;
            let out_mp4 = if is_single_mp4 {
                video_out.clone()
            } else {
                std::fs::create_dir_all(video_out)?;
                video_out.join(PassKind::Pose.filename())
            };
            let tv = Instant::now();
            let mut pipe = video::VideoPipe::spawn(&ffmpeg, &out_mp4, job.width, job.height, fps)?;
            let mut pose_buf = vec![0u8; (job.width * job.height * 4) as usize];
            let dt = 1.0 / fps as f32;
            let mut smoother = CameraSmoother::default();
            for f in 0..num_frames {
                let t = f as f32 / fps as f32;
                let st = smoother.eval(job.eval, t, aspect, dt);
                pose::render_pose_frame(
                    &st.actors,
                    &st.camera,
                    job.width,
                    job.height,
                    &mut pose_buf,
                );
                pipe.write_frame(&pose_buf)?;
            }
            pipe.finish()?;
            outputs.push(out_mp4.display().to_string());
            let elapsed_ms = tv.elapsed().as_secs_f64() * 1000.0;
            return Ok(RenderSummary {
                adapter: "none (cpu-pose)".into(),
                backend: "CPU".into(),
                width: job.width,
                height: job.height,
                fps,
                frames: num_frames,
                cold_init_ms: 0.0,
                sheet_ms: None,
                video_total_ms: Some(elapsed_ms),
                effective_fps: Some(num_frames as f64 / (elapsed_ms / 1000.0)),
                outputs,
            });
        }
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

        if !is_single_mp4 {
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
            let pipe = video::VideoPipe::spawn(&ffmpeg, &p, job.width, job.height, fps)?;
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
        // Convert legacy `--motion-blur N` flag into per-pixel velocity shutter angle (0.0=off, 0.50=180-deg cinema)
        let motion_blur_shutter = if mb_samples > 1 {
            (0.45 + 0.05 * (mb_samples.saturating_sub(2) as f32)).min(0.75)
        } else {
            0.0
        };
        let dt = 1.0 / fps as f32;

        // Frame-rate-independent Steadicam exponential smoothing (resets cleanly on hard shot cuts;
        // skipped on Static/Pan/Tilt/Whip/DollyZoom so fixed shots, whip pans, & dolly-zooms stay locked).
        let mut smoother = CameraSmoother::default();

        // Single-pass ping-pong dual-buffered GPU path with per-pixel HDR Velocity-Buffer Motion Blur!
        // Reset previous frame motion on frame 0 and across hard shot cuts so cuts never smear.
        let mut prev_state = smoother.eval(job.eval, 0.0, aspect, dt);
        let mut prev_cloth_pos: Vec<[f32; 3]> = Vec::new();
        if let Some(ref mut sim) = video_cloth {
            sim.step_to(job.eval, prev_state.world_t);
            sim.build_vertices(&mut cloth_verts);
            renderer.upload_cloth_vertices(&cloth_verts);
            prev_cloth_pos.clear();
            prev_cloth_pos.extend(cloth_verts.iter().map(|v| v.pos));
        }
        renderer.submit_frame_with_motion(
            0,
            &prev_state.camera,
            &prev_state.camera,
            &prev_state.bone_palette,
            &prev_state.bone_palette,
            &prev_state.actors,
            &ir.stage,
            prev_state.fade_factor,
            0.0,
            need_depth,
            need_normal,
        );

        let mut prev_slot = 0usize;
        for f in 1..num_frames {
            let next_slot = f & 1;
            let next_t = f as f32 / fps as f32;
            let next_state = smoother.eval(job.eval, next_t, aspect, dt);
            let same_shot = next_state.shot_idx == prev_state.shot_idx;
            if let Some(ref mut sim) = video_cloth {
                sim.step_to(job.eval, next_state.world_t);
                sim.build_vertices(&mut cloth_verts);
                if same_shot && prev_cloth_pos.len() == cloth_verts.len() {
                    renderer.upload_cloth_vertices_with_prev(&cloth_verts, &prev_cloth_pos);
                } else {
                    renderer.upload_cloth_vertices(&cloth_verts);
                }
                prev_cloth_pos.clear();
                prev_cloth_pos.extend(cloth_verts.iter().map(|v| v.pos));
            }

            let (p_cam, p_bones, shutter) = if same_shot {
                (
                    &prev_state.camera,
                    &prev_state.bone_palette,
                    motion_blur_shutter,
                )
            } else {
                (&next_state.camera, &next_state.bone_palette, 0.0)
            };

            renderer.submit_frame_with_motion(
                next_slot,
                &next_state.camera,
                p_cam,
                &next_state.bone_palette,
                p_bones,
                &next_state.actors,
                &ir.stage,
                next_state.fade_factor,
                shutter,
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
