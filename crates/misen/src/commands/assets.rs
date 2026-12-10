use clap::Args;
use misen_core::{AssetKind, AssetRegistry, MisenError};

#[derive(Args, Debug)]
pub struct AssetsArgs {
    /// Optional search query (matches asset id, tags, or description)
    pub query: Option<String>,

    /// Filter by asset kind: mannequin, prop, or motion
    #[arg(long)]
    pub kind: Option<String>,

    /// Emit machine-readable JSON asset list
    #[arg(long)]
    pub json: bool,
}

pub fn run(args: AssetsArgs) -> Result<i32, MisenError> {
    let kind = match args.kind.as_deref() {
        None => None,
        Some("mannequin") => Some(AssetKind::Mannequin),
        Some("prop") => Some(AssetKind::Prop),
        Some("motion") => Some(AssetKind::Motion),
        Some(other) => {
            return Err(MisenError::Semantic {
                message: format!("unknown asset kind '{other}'"),
                hint: Some("expected --kind mannequin, prop, or motion".into()),
            })
        }
    };

    let reg = AssetRegistry::new(".");
    let items = reg.list(kind, args.query.as_deref());

    if args.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&items).map_err(|e| MisenError::Render(e.to_string()))?
        );
    } else if items.is_empty() {
        println!("No matching assets found.");
    } else {
        println!("{:<11} {:<18} {:<6} DESCRIPTION", "KIND", "ID", "DUR");
        for e in items {
            let k = match e.kind {
                AssetKind::Mannequin => "mannequin",
                AssetKind::Prop => "prop",
                AssetKind::Motion => "motion",
            };
            let dur = e
                .duration_s
                .map(|d| format!("{d:.1}s"))
                .unwrap_or_else(|| "-".into());
            println!("{:<11} {:<18} {:<6} {}", k, e.id, dur, e.description);
        }
    }
    Ok(0)
}
