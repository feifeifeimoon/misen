pub mod assets;
pub mod check;
pub mod render;
pub mod spec;

use misen_core::MisenError;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

pub fn load_script(input: &str) -> Result<(String, PathBuf), MisenError> {
    if input == "-" {
        let mut buf = String::new();
        io::stdin().read_to_string(&mut buf)?;
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        Ok((buf, cwd))
    } else {
        let p = Path::new(input);
        let text = std::fs::read_to_string(p).map_err(|e| {
            MisenError::Io(std::io::Error::new(
                e.kind(),
                format!("failed to read '{}': {e}", p.display()),
            ))
        })?;
        let base = p
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        Ok((text, base))
    }
}
