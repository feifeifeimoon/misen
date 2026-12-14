use misen_core::MisenError;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::thread::JoinHandle;

const MAX_STDERR_BYTES: usize = 64 * 1024;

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
/// If `explicit` is provided, only that binary is checked (no silent fallback to PATH).
pub fn find_ffmpeg(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        return has_libx264(p).then(|| p.to_path_buf());
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(env_p) = std::env::var("FFMPEG_BIN") {
        if !env_p.trim().is_empty() {
            candidates.push(PathBuf::from(env_p));
        }
    }
    candidates.push(PathBuf::from("ffmpeg"));

    candidates.into_iter().find(|cand| has_libx264(cand))
}

pub struct VideoPipe {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    stderr_thread: Option<JoinHandle<String>>,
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
        if width < 2 || height < 2 || width % 2 != 0 || height % 2 != 0 {
            return Err(MisenError::Render(format!(
                "invalid video dimensions {width}x{height} (libx264 yuv420p requires even width/height >= 2)"
            )));
        }
        let fps = fps.max(1);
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
                "-vf",
                "scale=out_color_matrix=bt709:out_range=tv",
                "-c:v",
                "libx264",
                "-preset",
                "fast",
                "-crf",
                "17",
                "-pix_fmt",
                "yuv420p",
                "-colorspace",
                "bt709",
                "-color_primaries",
                "bt709",
                "-color_trc",
                "bt709",
                "-color_range",
                "tv",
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
        // Continuously drain stderr on a background thread so FFmpeg can never deadlock on a full pipe
        let stderr_thread = child.stderr.take().map(|mut err_pipe| {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                while let Ok(n) = err_pipe.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                    if buf.len() < MAX_STDERR_BYTES {
                        let take = (MAX_STDERR_BYTES - buf.len()).min(n);
                        buf.extend_from_slice(&chunk[..take]);
                    }
                }
                String::from_utf8_lossy(&buf).trim().to_string()
            })
        });

        Ok(Self {
            child: Some(child),
            stdin,
            stderr_thread,
            path: out_path.to_path_buf(),
        })
    }

    fn collect_stderr(&mut self) -> String {
        self.stderr_thread
            .take()
            .and_then(|h| h.join().ok())
            .unwrap_or_default()
    }

    pub fn write_frame(&mut self, rgba: &[u8]) -> Result<(), MisenError> {
        let write_res = if let Some(stdin) = self.stdin.as_mut() {
            stdin.write_all(rgba)
        } else {
            return Err(MisenError::Render("ffmpeg pipe already closed".into()));
        };
        if let Err(e) = write_res {
            drop(self.stdin.take());
            if let Some(mut child) = self.child.take() {
                let _ = child.wait();
            }
            let stderr = self.collect_stderr();
            if !stderr.is_empty() {
                return Err(MisenError::Render(format!(
                    "write frame to {} failed ({e}): {stderr}",
                    self.path.display()
                )));
            }
            return Err(MisenError::Render(format!(
                "write frame to {}: {e}",
                self.path.display()
            )));
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<(), MisenError> {
        drop(self.stdin.take());
        let Some(mut child) = self.child.take() else {
            return Ok(());
        };
        let status = child
            .wait()
            .map_err(|e| MisenError::Render(format!("wait ffmpeg: {e}")))?;
        let stderr = self.collect_stderr();
        if !status.success() {
            return Err(MisenError::Render(format!(
                "ffmpeg failed for {}: {stderr}",
                self.path.display()
            )));
        }
        Ok(())
    }
}

impl Drop for VideoPipe {
    fn drop(&mut self) {
        drop(self.stdin.take());
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = self.collect_stderr();
    }
}
