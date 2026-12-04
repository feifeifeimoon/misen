use misen_core::MisenError;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};

fn has_libx264(bin: &Path) -> bool {
    let Ok(out) = Command::new(bin)
        .args(["-hide_banner", "-encoders"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
    else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    String::from_utf8_lossy(&out.stdout).contains("libx264")
}

/// Discover an FFmpeg executable verified to support `libx264`.
pub fn find_ffmpeg(explicit: Option<&Path>) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(p) = explicit {
        candidates.push(p.to_path_buf());
    }
    if let Ok(env_p) = std::env::var("FFMPEG_BIN") {
        candidates.push(PathBuf::from(env_p));
    }
    candidates.push(PathBuf::from("ffmpeg"));

    // Also probe local node ffmpeg-static if present on developer machine
    if let Ok(cwd) = std::env::current_dir() {
        for anc in cwd.ancestors().take(5) {
            let p = anc.join(
                "ideas/rog-snow/demos/threejs-showcase/node_modules/ffmpeg-static/ffmpeg.exe",
            );
            if p.exists() {
                candidates.push(p);
            }
        }
    }

    candidates.into_iter().find(|cand| has_libx264(cand))
}

pub struct VideoPipe {
    child: Child,
    stdin: Option<ChildStdin>,
    pub path: PathBuf,
}

impl VideoPipe {
    pub fn spawn(
        ffmpeg: &Path,
        out_path: &Path,
        width: u32,
        height: u32,
        fps: u32,
    ) -> Result<Self, MisenError> {
        if let Some(parent) = out_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let mut child = Command::new(ffmpeg)
            .args([
                "-y",
                "-loglevel",
                "error",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgba",
                "-s",
                &format!("{width}x{height}"),
                "-r",
                &fps.to_string(),
                "-i",
                "pipe:0",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-crf",
                "19",
                "-pix_fmt",
                "yuv420p",
                "-movflags",
                "+faststart",
            ])
            .arg(out_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| MisenError::Render(format!("spawn ffmpeg ({}): {e}", ffmpeg.display())))?;

        let stdin = child.stdin.take();
        Ok(Self {
            child,
            stdin,
            path: out_path.to_path_buf(),
        })
    }

    pub fn write_frame(&mut self, rgba: &[u8]) -> Result<(), MisenError> {
        if let Some(stdin) = self.stdin.as_mut() {
            stdin.write_all(rgba).map_err(|e| {
                MisenError::Render(format!("write frame to {}: {e}", self.path.display()))
            })
        } else {
            Err(MisenError::Render("ffmpeg pipe already closed".into()))
        }
    }

    pub fn finish(mut self) -> Result<(), MisenError> {
        drop(self.stdin.take());
        let out = self
            .child
            .wait_with_output()
            .map_err(|e| MisenError::Render(format!("wait ffmpeg: {e}")))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(MisenError::Render(format!(
                "ffmpeg failed for {}: {err}",
                self.path.display()
            )));
        }
        Ok(())
    }
}
