use clap::Args;
use misen_core::MisenError;
use misen_lang::{SPEC_CONCISE, SPEC_GBNF};

#[derive(Args, Debug)]
pub struct SpecArgs {
    /// Emit formal GBNF grammar for constrained LLM decoding
    #[arg(long)]
    pub gbnf: bool,
}

pub fn run(args: SpecArgs) -> Result<i32, MisenError> {
    if args.gbnf {
        print!("{SPEC_GBNF}");
    } else {
        print!("{SPEC_CONCISE}");
    }
    Ok(0)
}
