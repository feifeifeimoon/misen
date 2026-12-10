use glam::{Vec3, Vec4};
use misen_core::{CameraState, MisenError};
use misen_rig::{Bone, EvaluatedActor};
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

const POSE_EDGES: &[(Bone, Bone, [u8; 3])] = &[
    (Bone::Neck, Bone::Head, [255, 0, 85]),
    (Bone::Pelvis, Bone::Spine, [255, 170, 0]),
    (Bone::Spine, Bone::Chest, [255, 170, 0]),
    (Bone::Chest, Bone::Neck, [255, 85, 0]),
    (Bone::Neck, Bone::LShoulder, [255, 170, 0]),
    (Bone::LShoulder, Bone::LUpperArm, [255, 255, 0]),
    (Bone::LUpperArm, Bone::LForearm, [170, 255, 0]),
    (Bone::LForearm, Bone::LHand, [85, 255, 0]),
    (Bone::Neck, Bone::RShoulder, [255, 0, 0]),
    (Bone::RShoulder, Bone::RUpperArm, [255, 85, 0]),
    (Bone::RUpperArm, Bone::RForearm, [255, 170, 0]),
    (Bone::RForearm, Bone::RHand, [255, 255, 0]),
    (Bone::Pelvis, Bone::LThigh, [0, 255, 85]),
    (Bone::LThigh, Bone::LShin, [0, 255, 170]),
    (Bone::LShin, Bone::LFoot, [0, 255, 255]),
    (Bone::Pelvis, Bone::RThigh, [0, 170, 255]),
    (Bone::RThigh, Bone::RShin, [0, 85, 255]),
    (Bone::RShin, Bone::RFoot, [85, 0, 255]),
];

pub fn render_pose_frame(
    actors: &[EvaluatedActor],
    cam: &CameraState,
    width: u32,
    height: u32,
    out_rgba: &mut [u8],
) {
    for px in out_rgba.chunks_exact_mut(4) {
        px[0] = 0;
        px[1] = 0;
        px[2] = 0;
        px[3] = 255;
    }

    if width == 0 || height == 0 {
        return;
    }

    let aspect = width as f32 / height as f32;
    let view = cam.view_matrix();
    let vp = cam.proj_matrix(aspect) * view;

    let project = |p: Vec3| -> Option<(f32, f32)> {
        let clip = vp * Vec4::new(p.x, p.y, p.z, 1.0);
        if clip.w <= 0.05 {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        Some((
            (ndc.x * 0.5 + 0.5) * width as f32,
            (0.5 - ndc.y * 0.5) * height as f32,
        ))
    };

    let thickness = (height as f32 / 180.0).max(2.0);
    let joint_r = (thickness * 1.35).max(3.0);

    // Sort actors back-to-front by camera-space depth so nearer actors cleanly occlude farther ones
    let mut order: Vec<(usize, f32)> = actors
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let p = a.joint_pos[Bone::Chest as usize];
            let view_z = (view * Vec4::new(p.x, p.y, p.z, 1.0)).z;
            (i, view_z)
        })
        .collect();
    order.sort_by(|a, b| a.1.total_cmp(&b.1)); // more negative view_z = farther away

    for (idx, _) in order {
        let actor = &actors[idx];
        for &(a, b, color) in POSE_EDGES {
            if let (Some(p0), Some(p1)) = (
                project(actor.joint_pos[a as usize]),
                project(actor.joint_pos[b as usize]),
            ) {
                draw_thick_line(out_rgba, width, height, p0, p1, thickness, color);
            }
        }
        for &(a, b, color) in POSE_EDGES {
            for bone in [a, b] {
                if let Some((cx, cy)) = project(actor.joint_pos[bone as usize]) {
                    draw_disc(out_rgba, width, height, cx, cy, joint_r, color);
                }
            }
        }
    }
}

fn draw_thick_line(
    buf: &mut [u8],
    w: u32,
    h: u32,
    p0: (f32, f32),
    p1: (f32, f32),
    radius: f32,
    color: [u8; 3],
) {
    let min_x = (p0.0.min(p1.0) - radius - 1.0).floor().max(0.0) as i32;
    let max_x = (p0.0.max(p1.0) + radius + 1.0).ceil().min((w - 1) as f32) as i32;
    let min_y = (p0.1.min(p1.1) - radius - 1.0).floor().max(0.0) as i32;
    let max_y = (p0.1.max(p1.1) + radius + 1.0).ceil().min((h - 1) as f32) as i32;
    let dx = p1.0 - p0.0;
    let dy = p1.1 - p0.1;
    let len_sq = dx * dx + dy * dy;
    let r_sq = radius * radius;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let fx = x as f32;
            let fy = y as f32;
            let t = if len_sq > 1e-4 {
                (((fx - p0.0) * dx + (fy - p0.1) * dy) / len_sq).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let px = p0.0 + t * dx;
            let py = p0.1 + t * dy;
            if (fx - px) * (fx - px) + (fy - py) * (fy - py) <= r_sq {
                let idx = ((y as u32 * w + x as u32) * 4) as usize;
                buf[idx] = color[0];
                buf[idx + 1] = color[1];
                buf[idx + 2] = color[2];
                buf[idx + 3] = 255;
            }
        }
    }
}

fn draw_disc(buf: &mut [u8], w: u32, h: u32, cx: f32, cy: f32, r: f32, color: [u8; 3]) {
    let min_x = (cx - r - 1.0).floor().max(0.0) as i32;
    let max_x = (cx + r + 1.0).ceil().min((w - 1) as f32) as i32;
    let min_y = (cy - r - 1.0).floor().max(0.0) as i32;
    let max_y = (cy + r + 1.0).ceil().min((h - 1) as f32) as i32;
    let r_sq = r * r;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            if dx * dx + dy * dy <= r_sq {
                let idx = ((y as u32 * w + x as u32) * 4) as usize;
                buf[idx] = color[0];
                buf[idx + 1] = color[1];
                buf[idx + 2] = color[2];
                buf[idx + 3] = 255;
            }
        }
    }
}

pub fn save_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), MisenError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let file = File::create(path)?;
    let w = BufWriter::new(file);
    let mut encoder = png::Encoder::new(w, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder
        .write_header()
        .map_err(|e| MisenError::Render(e.to_string()))?;
    writer
        .write_image_data(rgba)
        .map_err(|e| MisenError::Render(e.to_string()))
}

#[allow(clippy::too_many_arguments)]
pub fn compose_grid(
    frames: &[&[u8]],
    src_w: u32,
    src_h: u32,
    cols: u32,
    rows: u32,
    tile_w: u32,
    tile_h: u32,
    gap: u32,
) -> (u32, u32, Vec<u8>) {
    let out_w = cols * tile_w + (cols + 1) * gap;
    let out_h = rows * tile_h + (rows + 1) * gap;
    let mut out = vec![24u8; (out_w * out_h * 4) as usize];
    for px in out.chunks_exact_mut(4) {
        px[3] = 255;
    }
    if cols == 0 || rows == 0 || tile_w == 0 || tile_h == 0 || src_w == 0 || src_h == 0 {
        return (out_w, out_h, out);
    }

    for (idx, frame) in frames.iter().enumerate() {
        let r = (idx as u32) / cols;
        let c = (idx as u32) % cols;
        if r >= rows {
            break;
        }
        let ox = gap + c * (tile_w + gap);
        let oy = gap + r * (tile_h + gap);

        // Smooth bilinear downsampling for crisp, alias-free contact sheet thumbnails
        let scale_x = src_w as f32 / tile_w as f32;
        let scale_y = src_h as f32 / tile_h as f32;
        let max_sx = (src_w.saturating_sub(1)) as usize;
        let max_sy = (src_h.saturating_sub(1)) as usize;
        for ty in 0..tile_h {
            let fy = ((ty as f32 + 0.5) * scale_y - 0.5).clamp(0.0, max_sy as f32);
            let y0 = fy.floor() as usize;
            let y1 = (y0 + 1).min(max_sy);
            let wy = fy - y0 as f32;
            for tx in 0..tile_w {
                let fx = ((tx as f32 + 0.5) * scale_x - 0.5).clamp(0.0, max_sx as f32);
                let x0 = fx.floor() as usize;
                let x1 = (x0 + 1).min(max_sx);
                let wx = fx - x0 as f32;

                let i00 = (y0 * src_w as usize + x0) * 4;
                let i10 = (y0 * src_w as usize + x1) * 4;
                let i01 = (y1 * src_w as usize + x0) * 4;
                let i11 = (y1 * src_w as usize + x1) * 4;
                let d_idx = (((oy + ty) * out_w + (ox + tx)) * 4) as usize;
                for ch in 0..3 {
                    let top = frame[i00 + ch] as f32 * (1.0 - wx) + frame[i10 + ch] as f32 * wx;
                    let bot = frame[i01 + ch] as f32 * (1.0 - wx) + frame[i11 + ch] as f32 * wx;
                    out[d_idx + ch] = (top * (1.0 - wy) + bot * wy).round().clamp(0.0, 255.0) as u8;
                }
                out[d_idx + 3] = 255;
            }
        }
    }
    (out_w, out_h, out)
}
