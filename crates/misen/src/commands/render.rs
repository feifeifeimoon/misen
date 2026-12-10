use crate::commands::load_script;
use clap::Args;
use misen_core::{AssetRegistry, MisenError};
use misen_lang::parse_misen;
use misen_render::{execute_render_job, PassKind, RenderJob};
use misen_rig::{load_scene_assets, run_diagnostics, DefaultMotionProvider, SceneEvaluator};
use serde::Serialize;
use std::path::PathBuf;

#[derive(Args, Debug)]
pub struct RenderArgs {
    /// Path to .misen script, or '-' to read from stdin (default when omitted)
    #[arg(default_value = "-")]
    pub input: String,

    /// Output MP4 file (for single clay pass) or output directory (for multi-pass)
    #[arg(short = 'o', long = "out")]
    pub out: Option<PathBuf>,

    /// Comma-separated render passes: clay,depth,normal,pose
    #[arg(long, default_value = "clay")]
    pub passes: String,

    /// Output 3x3 storyboard contact sheet PNG for rapid framing review
    #[arg(long)]
    pub sheet: Option<PathBuf>,

    /// Export baked animated scene (mesh + skeleton + camera) to .glb for Blender/Unreal
    #[arg(long)]
    pub glb: Option<PathBuf>,

    /// Resolution as WxH (defaults to stage aspect ratio's 720p size)
    #[arg(long)]
    pub size: Option<String>,

    /// Output video frame rate
    #[arg(long, default_value_t = 30)]
    pub fps: u32,

    /// Abort before GPU rendering if cinematography diagnostics report warnings
    #[arg(long)]
    pub strict: bool,

    /// Emit machine-readable JSON summary
    #[arg(long)]
    pub json: bool,

    /// Optional explicit path to an ffmpeg binary with libx264
    #[arg(long)]
    pub ffmpeg: Option<PathBuf>,

    /// Sub-frame shutter samples for cinema motion blur on clay pass (1=off, 3=cinema 180-deg)
    #[arg(long, default_value_t = 1)]
    pub motion_blur: u32,
}

#[derive(Serialize)]
struct RenderJsonOut {
    diagnostics: misen_rig::DiagnosticReport,
    render: misen_render::RenderSummary,
}

fn parse_size(raw: &str) -> Result<(u32, u32), MisenError> {
    let (w, h) = raw
        .split_once('x')
        .or_else(|| raw.split_once('X'))
        .ok_or_else(|| MisenError::Semantic {
            message: format!("invalid --size '{raw}'"),
            hint: Some("expected WxH like 1280x720".into()),
        })?;
    let w: u32 = w.parse().map_err(|_| MisenError::Semantic {
        message: format!("invalid width in --size '{raw}'"),
        hint: Some("expected WxH like 1280x720".into()),
    })?;
    let h: u32 = h.parse().map_err(|_| MisenError::Semantic {
        message: format!("invalid height in --size '{raw}'"),
        hint: Some("expected WxH like 1280x720".into()),
    })?;
    if w == 0 || h == 0 || w > 8192 || h > 8192 {
        return Err(MisenError::Semantic {
            message: format!("--size '{raw}' out of range (expected 64..=8192 per side)"),
            hint: Some("example: --size 1280x720".into()),
        });
    }
    // Ensure even dimensions for yuv420p H.264
    Ok((w.max(64) & !1, h.max(64) & !1))
}

pub fn run(args: RenderArgs) -> Result<i32, MisenError> {
    if args.fps == 0 || args.fps > 240 {
        return Err(MisenError::Semantic {
            message: format!("invalid --fps {} (expected 1..=240)", args.fps),
            hint: Some("pass e.g. --fps 30".into()),
        });
    }
    if args.out.is_none() && args.sheet.is_none() && args.glb.is_none() {
        return Err(MisenError::Semantic {
            message: "no output target specified".into(),
            hint: Some(
                "specify at least one of `-o clay.mp4`, `-o out/ --passes ...`, `--sheet review.png`, or `--glb previz.glb`"
                    .into(),
            ),
        });
    }

    let (src, base_dir) = load_script(&args.input)?;
    let ir = parse_misen(&src)?;
    let registry = AssetRegistry::new(base_dir);
    let provider = DefaultMotionProvider::new(&registry);

    let (width, height) = match args.size.as_deref() {
        Some(s) => parse_size(s)?,
        None => ir.stage.aspect.default_resolution(),
    };
    let passes = PassKind::parse_list(&args.passes)?;

    let assets = load_scene_assets(&ir.stage, &ir.actors, &registry)?;
    let eval = SceneEvaluator::compile_with_rigs(ir, assets.actor_rigs, &provider)?;
    let diag = run_diagnostics(&eval, args.fps);

    if args.strict && !diag.strict_ok {
        if args.json {
            println!(
                "{}",
                serde_json::to_string_pretty(&diag)
                    .map_err(|e| MisenError::Render(e.to_string()))?
            );
        } else {
            eprintln!("STRICT_FAIL: aborting render before GPU pass:");
            for w in &diag.warnings {
                eprintln!("  - {w}");
            }
        }
        return Ok(2);
    }

    let summary = execute_render_job(RenderJob {
        mesh: &assets.mesh,
        eval: &eval,
        width,
        height,
        fps: args.fps,
        passes,
        sheet_path: args.sheet,
        video_out: args.out,
        glb_out: args.glb,
        ffmpeg_bin: args.ffmpeg,
        motion_blur_samples: args.motion_blur,
    })?;

    if args.json {
        let out = RenderJsonOut {
            diagnostics: diag,
            render: summary,
        };
        println!(
            "{}",
            serde_json::to_string_pretty(&out).map_err(|e| MisenError::Render(e.to_string()))?
        );
    } else {
        println!(
            "OK {} ({}) | {}x{} @ {}fps ({} frames) | init={:.1}ms fk={:.2}ms",
            summary.adapter,
            summary.backend,
            summary.width,
            summary.height,
            summary.fps,
            summary.frames,
            summary.cold_init_ms,
            diag.cpu_fk_ms
        );
        if let Some(ms) = summary.sheet_ms {
            println!("  sheet_time={:.1}ms", ms);
        }
        if let (Some(ms), Some(efps)) = (summary.video_total_ms, summary.effective_fps) {
            println!(
                "  video_time={:.2}s ({:.1} effective FPS, {:.1}x realtime)",
                ms / 1000.0,
                efps,
                efps / summary.fps as f64
            );
        }
        for o in &summary.outputs {
            println!("  out: {o}");
        }
    }

    Ok(0)
}
