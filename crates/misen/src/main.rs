mod commands;

use clap::{Parser, Subcommand};
use std::process;

#[derive(Parser, Debug)]
#[command(
    name = "misen",
    version,
    about = "Headless 3D clay previz and multi-pass AI video control engine"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Validate script & run zero-render framing/axis diagnostics (< 1ms)
    Check(commands::check::CheckArgs),
    /// Render contact sheet PNG or clay/depth/normal/pose MP4 videos
    Render(commands::render::RenderArgs),
    /// List or search built-in mannequins, props, and motion clips
    Assets(commands::assets::AssetsArgs),
    /// Print concise Misen-Pipe syntax reference (or --gbnf grammar)
    Spec(commands::spec::SpecArgs),
}

fn main() {
    let cli = Cli::parse();
    let res = match cli.command {
        Commands::Check(a) => commands::check::run(a),
        Commands::Render(a) => commands::render::run(a),
        Commands::Assets(a) => commands::assets::run(a),
        Commands::Spec(a) => commands::spec::run(a),
    };

    match res {
        Ok(code) => process::exit(code),
        Err(err) => {
            eprintln!("error: {err}");
            process::exit(err.exit_code());
        }
    }
}
