use crate::commands::load_script;
use clap::Args;
use misen_core::{AssetRegistry, MisenError};
use misen_lang::parse_misen;
use misen_rig::{load_scene_assets, run_diagnostics, DefaultMotionProvider, SceneEvaluator};

#[derive(Args, Debug)]
pub struct CheckArgs {
    /// Path to .misen script, or '-' to read from stdin (default when omitted)
    #[arg(default_value = "-")]
    pub input: String,

    /// Fail with exit code 2 if any framing, foot penetration, or 180-deg axis warning occurs
    #[arg(long)]
    pub strict: bool,

    /// Emit machine-readable JSON diagnostics
    #[arg(long)]
    pub json: bool,

    /// Frame rate used for zero-render FK sampling
    #[arg(long, default_value_t = 30)]
    pub fps: u32,
}

pub fn run(args: CheckArgs) -> Result<i32, MisenError> {
    if args.fps == 0 || args.fps > 240 {
        return Err(MisenError::Semantic {
            message: format!("invalid --fps {} (expected 1..=240)", args.fps),
            hint: Some("pass e.g. --fps 30".into()),
        });
    }
    let (src, base_dir) = load_script(&args.input)?;
    let ir = parse_misen(&src)?;
    let registry = AssetRegistry::new(base_dir);
    let assets = load_scene_assets(&ir.stage, &ir.actors, &registry)?;
    let provider = DefaultMotionProvider::new(&registry);
    let eval = SceneEvaluator::compile_with_rigs(ir, assets.actor_rigs, &provider)?;
    let report = run_diagnostics(&eval, args.fps);

    if args.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).map_err(|e| MisenError::Render(e.to_string()))?
        );
    } else {
        let status = if !args.strict || report.strict_ok {
            "OK"
        } else {
            "STRICT_FAIL"
        };
        println!(
            "{status} aspect={} dur={:.2}s actors={} shots={} frames={} fk={:.2}ms",
            report.aspect,
            report.duration_s,
            report.actors,
            report.shots,
            report.frames,
            report.cpu_fk_ms
        );
        println!(
            "  in_frame={:.1}% head_clipped={} min_foot_y={:+.3}m axis_crossings={}",
            report.in_frame_pct,
            report.head_clipped_frames,
            report.min_foot_y_m,
            report.axis_crossings.len()
        );
        for q in &report.queries {
            println!("  query {} -> {}", q.query, q.summary);
        }
        for w in &report.warnings {
            eprintln!("  warn: {w}");
        }
    }

    if args.strict && !report.strict_ok {
        Ok(2)
    } else {
        Ok(0)
    }
}
