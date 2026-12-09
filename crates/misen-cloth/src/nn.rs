//! Pure-Rust NeDO (Neural Deformable Optimizer) 114K-parameter GNN inference kernel.
//!
//! Architecture faithfully matches `nedo/nn/network.py` (width=96, depth=1):
//! - Per-vertex 9D features: soft_clip(grad / g_rms), soft_clip(last_grad / g_rms), soft_clip(last_upd / scale)
//! - input_encoder: Linear(9 -> 96) + SiLU + Linear(96 -> 96)
//! - blocks[0] (MeanGraphBlock):
//!   `x = x + proj(neighbor_mean(LayerNorm(x)))`
//!   `x = x + Linear(384 -> 96)(GELU(Linear(96 -> 384)(LayerNorm(x))))`
//! - output_norm: LayerNorm(96)
//! - direction_head: tanh(Linear(96 -> 3)(SiLU(Linear(96 -> 96)(h))))
//! - scale_head: 2 * tanh(Linear(96 -> 3)(SiLU(Linear(96 -> 96)(mean_v(h)))) / 2) - 1

use glam::Vec3;

const WIDTH: usize = 96;
const MLP_HIDDEN: usize = 384;
const MIN_LOG_SCALE: f32 = -20.0;
const LAYER_NORM_EPS: f32 = 1e-5;
const INITIAL_SCALE: f32 = 1e-4;

static BUNDLED_WEIGHTS: &[u8] = include_bytes!("../assets/nedo_v1_f16.bin");

#[inline]
fn f16_to_f32(bits: u16) -> f32 {
    let sign = ((bits as u32) & 0x8000) << 16;
    let exp = ((bits as u32) >> 10) & 0x1F;
    let frac = (bits as u32) & 0x03FF;
    let out_bits = if exp == 0 {
        if frac == 0 {
            sign
        } else {
            // Subnormal half -> normal float
            let mut m = frac;
            let mut e: i32 = -14;
            while (m & 0x0400) == 0 {
                m <<= 1;
                e -= 1;
            }
            m &= 0x03FF;
            let f_exp = ((e + 127) as u32) << 23;
            sign | f_exp | (m << 13)
        }
    } else if exp == 31 {
        sign | 0x7F80_0000 | (frac << 13)
    } else {
        let f_exp = (exp + 112) << 23;
        sign | f_exp | (frac << 13)
    };
    f32::from_bits(out_bits)
}

#[inline]
fn silu(x: f32) -> f32 {
    x / (1.0 + (-x).exp())
}

/// High-accuracy `erf(x)` (Abramowitz & Stegun 7.1.26, max error < 1.5e-7) matching PyTorch `nn.GELU()`.
#[inline]
fn erf_approx(x: f32) -> f32 {
    let sign = if x < 0.0 { -1.0 } else { 1.0 };
    let ax = x.abs();
    let t = 1.0 / (1.0 + 0.3275911 * ax);
    let y = 1.0
        - (((((1.061_405_4 * t - 1.453_152_1) * t) + 1.421_413_8) * t - 0.284_496_72) * t
            + 0.254_829_6)
            * t
            * (-ax * ax).exp();
    sign * y
}

#[inline]
fn gelu(x: f32) -> f32 {
    const INV_SQRT_2: f32 = std::f32::consts::FRAC_1_SQRT_2;
    0.5 * x * (1.0 + erf_approx(x * INV_SQRT_2))
}

#[inline]
fn soft_clip(v: Vec3) -> Vec3 {
    Vec3::new(
        10.0 * (v.x * 0.1).tanh(),
        10.0 * (v.y * 0.1).tanh(),
        10.0 * (v.z * 0.1).tanh(),
    )
}

#[inline]
fn layer_norm(src: &[f32; WIDTH], w: &[f32; WIDTH], b: &[f32; WIDTH], dst: &mut [f32; WIDTH]) {
    let mut sum = 0.0f32;
    for &x in src {
        sum += x;
    }
    let mean = sum / WIDTH as f32;
    let mut var = 0.0f32;
    for &x in src {
        let d = x - mean;
        var += d * d;
    }
    let inv_std = 1.0 / (var / WIDTH as f32 + LAYER_NORM_EPS).sqrt();
    for i in 0..WIDTH {
        dst[i] = (src[i] - mean) * inv_std * w[i] + b[i];
    }
}

/// CSR adjacency list including bidirectional edges AND self-loops (matching `nedo/solver/solver.py`).
#[derive(Debug, Clone)]
pub struct MeshGraph {
    pub neighbors: Vec<u32>,
    pub row_ptr: Vec<u32>,
    pub inv_degree: Vec<f32>,
}

impl MeshGraph {
    pub fn build(num_vertices: usize, edges: &[[u32; 2]]) -> Self {
        let mut adj: Vec<Vec<u32>> = vec![Vec::new(); num_vertices];
        for &[u, v] in edges {
            let ui = u as usize;
            let vi = v as usize;
            if ui < num_vertices && vi < num_vertices {
                adj[ui].push(v);
                adj[vi].push(u);
            }
        }
        for (v, list) in adj.iter_mut().enumerate() {
            list.push(v as u32); // Self-loop matching NeDO's `loops`
            list.sort_unstable();
            list.dedup();
        }
        let mut row_ptr = Vec::with_capacity(num_vertices + 1);
        let mut neighbors = Vec::new();
        let mut inv_degree = Vec::with_capacity(num_vertices);
        row_ptr.push(0);
        for list in &adj {
            neighbors.extend_from_slice(list);
            row_ptr.push(neighbors.len() as u32);
            inv_degree.push(1.0 / (list.len().max(1) as f32));
        }
        Self {
            neighbors,
            row_ptr,
            inv_degree,
        }
    }
}

#[derive(Debug, Clone)]
pub struct NedoHistory {
    pub last_gradient: Vec<Vec3>,
    pub last_update: Vec<Vec3>,
    pub log_scale: Vec3,
}

impl NedoHistory {
    pub fn zeros(num_vertices: usize) -> Self {
        Self {
            last_gradient: vec![Vec3::ZERO; num_vertices],
            last_update: vec![Vec3::ZERO; num_vertices],
            log_scale: Vec3::splat(INITIAL_SCALE.ln()),
        }
    }
}

/// Decoded NeDO 114K weights in fp32 for fast SIMD-friendly CPU inference.
#[derive(Clone)]
pub struct NedoWeights {
    pub enc0_w: Vec<f32>, // [96, 9]
    pub enc0_b: [f32; WIDTH],
    pub enc2_w: Vec<f32>, // [96, 96]
    pub enc2_b: [f32; WIDTH],

    pub ln1_w: [f32; WIDTH],
    pub ln1_b: [f32; WIDTH],
    pub proj_w: Vec<f32>, // [96, 96]
    pub proj_b: [f32; WIDTH],

    pub ln2_w: [f32; WIDTH],
    pub ln2_b: [f32; WIDTH],
    pub mlp0_w: Vec<f32>, // [384, 96]
    pub mlp0_b: [f32; MLP_HIDDEN],
    pub mlp2_w: Vec<f32>, // [96, 384]
    pub mlp2_b: [f32; WIDTH],

    pub out_ln_w: [f32; WIDTH],
    pub out_ln_b: [f32; WIDTH],

    pub dir0_w: Vec<f32>, // [96, 96]
    pub dir0_b: [f32; WIDTH],
    pub dir2_w: Vec<f32>, // [3, 96]
    pub dir2_b: [f32; 3],

    pub scale0_w: Vec<f32>, // [96, 96]
    pub scale0_b: [f32; WIDTH],
    pub scale2_w: Vec<f32>, // [3, 96]
    pub scale2_b: [f32; 3],
}

impl NedoWeights {
    pub fn bundled() -> Self {
        Self::from_bytes(BUNDLED_WEIGHTS).expect("bundled nedo_v1_f16.bin must be valid")
    }

    pub fn from_bytes(data: &[u8]) -> Result<Self, String> {
        if data.len() < 12 || &data[0..4] != b"NEDO" {
            return Err("invalid NeDO weight header".into());
        }
        let version = u32::from_le_bytes(data[4..8].try_into().unwrap());
        let count = u32::from_le_bytes(data[8..12].try_into().unwrap());
        if version != 1 || count != 24 {
            return Err(format!("unsupported NeDO format v{version}, count={count}"));
        }
        let mut cursor = 12usize;
        let mut tensors: Vec<Vec<f32>> = Vec::with_capacity(24);
        for _ in 0..24 {
            if cursor + 4 > data.len() {
                return Err("truncated NeDO weight tensor length".into());
            }
            let len = u32::from_le_bytes(data[cursor..cursor + 4].try_into().unwrap()) as usize;
            cursor += 4;
            if cursor + len * 2 > data.len() {
                return Err("truncated NeDO weight payload".into());
            }
            let mut vals = Vec::with_capacity(len);
            for i in 0..len {
                let h = u16::from_le_bytes([data[cursor + i * 2], data[cursor + i * 2 + 1]]);
                vals.push(f16_to_f32(h));
            }
            cursor += len * 2;
            tensors.push(vals);
        }

        fn to_arr<const N: usize>(v: Vec<f32>) -> Result<[f32; N], String> {
            v.try_into()
                .map_err(|bad: Vec<f32>| format!("expected {N} elements, got {}", bad.len()))
        }

        fn expect_vec(v: Vec<f32>, expected: usize, name: &str) -> Result<Vec<f32>, String> {
            if v.len() != expected {
                return Err(format!(
                    "tensor {name}: expected {expected} elements, got {}",
                    v.len()
                ));
            }
            Ok(v)
        }

        let mut it = tensors.into_iter();
        let mut next = || it.next().unwrap();

        Ok(Self {
            enc0_w: expect_vec(next(), WIDTH * 9, "enc0_w")?,
            enc0_b: to_arr(next())?,
            enc2_w: expect_vec(next(), WIDTH * WIDTH, "enc2_w")?,
            enc2_b: to_arr(next())?,
            ln1_w: to_arr(next())?,
            ln1_b: to_arr(next())?,
            proj_w: expect_vec(next(), WIDTH * WIDTH, "proj_w")?,
            proj_b: to_arr(next())?,
            ln2_w: to_arr(next())?,
            ln2_b: to_arr(next())?,
            mlp0_w: expect_vec(next(), MLP_HIDDEN * WIDTH, "mlp0_w")?,
            mlp0_b: to_arr(next())?,
            mlp2_w: expect_vec(next(), WIDTH * MLP_HIDDEN, "mlp2_w")?,
            mlp2_b: to_arr(next())?,
            out_ln_w: to_arr(next())?,
            out_ln_b: to_arr(next())?,
            dir0_w: expect_vec(next(), WIDTH * WIDTH, "dir0_w")?,
            dir0_b: to_arr(next())?,
            dir2_w: expect_vec(next(), 3 * WIDTH, "dir2_w")?,
            dir2_b: to_arr(next())?,
            scale0_w: expect_vec(next(), WIDTH * WIDTH, "scale0_w")?,
            scale0_b: to_arr(next())?,
            scale2_w: expect_vec(next(), 3 * WIDTH, "scale2_w")?,
            scale2_b: to_arr(next())?,
        })
    }

    pub fn total_params(&self) -> usize {
        self.enc0_w.len()
            + self.enc0_b.len()
            + self.enc2_w.len()
            + self.enc2_b.len()
            + self.ln1_w.len()
            + self.ln1_b.len()
            + self.proj_w.len()
            + self.proj_b.len()
            + self.ln2_w.len()
            + self.ln2_b.len()
            + self.mlp0_w.len()
            + self.mlp0_b.len()
            + self.mlp2_w.len()
            + self.mlp2_b.len()
            + self.out_ln_w.len()
            + self.out_ln_b.len()
            + self.dir0_w.len()
            + self.dir0_b.len()
            + self.dir2_w.len()
            + self.dir2_b.len()
            + self.scale0_w.len()
            + self.scale0_b.len()
            + self.scale2_w.len()
            + self.scale2_b.len()
    }
}

/// Reusable scratch buffers to keep per-iteration allocations at zero.
pub struct NedoWorkspace {
    hidden: Vec<[f32; WIDTH]>,
    normed: Vec<[f32; WIDTH]>,
    directions: Vec<Vec3>,
}

impl NedoWorkspace {
    pub fn new(num_vertices: usize) -> Self {
        Self {
            hidden: vec![[0.0; WIDTH]; num_vertices],
            normed: vec![[0.0; WIDTH]; num_vertices],
            directions: vec![Vec3::ZERO; num_vertices],
        }
    }

    fn ensure(&mut self, n: usize) {
        if self.hidden.len() != n {
            self.hidden.resize(n, [0.0; WIDTH]);
            self.normed.resize(n, [0.0; WIDTH]);
            self.directions.resize(n, Vec3::ZERO);
        }
    }
}

fn cached_cpu_threads() -> usize {
    static CPUS: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *CPUS.get_or_init(|| {
        std::thread::available_parallelism()
            .map(|p| p.get())
            .unwrap_or(1)
    })
}

/// Compute `free_rms` matching `nedo/nn/network.py`.
fn free_rms(raw_grad: &[Vec3], pinned: &[bool]) -> f32 {
    let mut peak = 0.0f32;
    let mut free_count = 0usize;
    for (i, &g) in raw_grad.iter().enumerate() {
        if !pinned[i] {
            free_count += 1;
            peak = peak.max(g.x.abs()).max(g.y.abs()).max(g.z.abs());
        }
    }
    let denom = (free_count.max(1) * 3) as f32;
    let tiny = f32::MIN_POSITIVE;
    if peak <= 0.0 {
        return tiny;
    }
    let inv_peak = 1.0 / peak;
    let mut sq_sum = 0.0f32;
    for (i, &g) in raw_grad.iter().enumerate() {
        if !pinned[i] {
            let sx = g.x * inv_peak;
            let sy = g.y * inv_peak;
            let sz = g.z * inv_peak;
            sq_sum += sx * sx + sy * sy + sz * sz;
        }
    }
    let ms = (sq_sum / denom).max(tiny);
    (peak * ms.sqrt()).max(tiny)
}

#[inline]
fn dot_slice(a: &[f32], b: &[f32]) -> f32 {
    let mut acc0 = 0.0f32;
    let mut acc1 = 0.0f32;
    let mut acc2 = 0.0f32;
    let mut acc3 = 0.0f32;
    let chunks = a.len() / 4;
    for c in 0..chunks {
        let k = c * 4;
        acc0 += a[k] * b[k];
        acc1 += a[k + 1] * b[k + 1];
        acc2 += a[k + 2] * b[k + 2];
        acc3 += a[k + 3] * b[k + 3];
    }
    let mut sum = (acc0 + acc1) + (acc2 + acc3);
    for k in (chunks * 4)..a.len() {
        sum += a[k] * b[k];
    }
    sum
}

/// Run one NeDO neural optimization iteration.
///
/// Writes raw masked gradient into `raw_grad_out`, predicted per-vertex displacement into `update_out`,
/// and returns the new `log_scale`.
#[allow(clippy::too_many_arguments, clippy::needless_range_loop)]
pub fn nedo_forward(
    w: &NedoWeights,
    graph: &MeshGraph,
    gradient: &[Vec3],
    history: &NedoHistory,
    pinned: &[bool],
    ws: &mut NedoWorkspace,
    raw_grad_out: &mut [Vec3],
    update_out: &mut [Vec3],
) -> Vec3 {
    let n = gradient.len();
    ws.ensure(n);

    // 1. Mask pinned vertices & compute RMS / update scale
    for i in 0..n {
        raw_grad_out[i] = if pinned[i] { Vec3::ZERO } else { gradient[i] };
    }
    let g_rms = free_rms(raw_grad_out, pinned);
    let inv_g_rms = 1.0 / g_rms;
    let tiny = f32::MIN_POSITIVE;
    let u_scale = Vec3::new(
        history.log_scale.x.exp().max(tiny),
        history.log_scale.y.exp().max(tiny),
        history.log_scale.z.exp().max(tiny),
    );
    let inv_u_scale = Vec3::ONE / u_scale;

    // 2. Input encoder: 9 -> 96 (SiLU) -> 96 (parallelized across cached CPU cores)
    let workers = cached_cpu_threads().min((n / 64).max(1));

    if workers <= 1 {
        let mut tmp96 = [0.0f32; WIDTH];
        for i in 0..n {
            let g0 = soft_clip(raw_grad_out[i] * inv_g_rms);
            let lg = if pinned[i] {
                Vec3::ZERO
            } else {
                soft_clip(history.last_gradient[i] * inv_g_rms)
            };
            let lu = if pinned[i] {
                Vec3::ZERO
            } else {
                soft_clip(history.last_update[i] * inv_u_scale)
            };
            let feat = [g0.x, g0.y, g0.z, lg.x, lg.y, lg.z, lu.x, lu.y, lu.z];

            for o in 0..WIDTH {
                let row = &w.enc0_w[o * 9..(o + 1) * 9];
                tmp96[o] = silu(dot_slice(row, &feat) + w.enc0_b[o]);
            }
            let h = &mut ws.hidden[i];
            for o in 0..WIDTH {
                let row = &w.enc2_w[o * WIDTH..(o + 1) * WIDTH];
                h[o] = dot_slice(row, &tmp96) + w.enc2_b[o];
            }
            layer_norm(h, &w.ln1_w, &w.ln1_b, &mut ws.normed[i]);
        }
    } else {
        let chunk = n.div_ceil(workers);
        let last_grad = &history.last_gradient;
        let last_upd = &history.last_update;
        let hidden_chunks = ws.hidden.chunks_mut(chunk);
        let normed_chunks = ws.normed.chunks_mut(chunk);
        std::thread::scope(|s| {
            for (c_idx, (h_chunk, n_chunk)) in hidden_chunks.zip(normed_chunks).enumerate() {
                let base = c_idx * chunk;
                let rg_slice = &raw_grad_out[base..base + h_chunk.len()];
                let pin_slice = &pinned[base..base + h_chunk.len()];
                let lg_slice = &last_grad[base..base + h_chunk.len()];
                let lu_slice = &last_upd[base..base + h_chunk.len()];
                s.spawn(move || {
                    let mut tmp96 = [0.0f32; WIDTH];
                    for local_i in 0..h_chunk.len() {
                        let g0 = soft_clip(rg_slice[local_i] * inv_g_rms);
                        let lg = if pin_slice[local_i] {
                            Vec3::ZERO
                        } else {
                            soft_clip(lg_slice[local_i] * inv_g_rms)
                        };
                        let lu = if pin_slice[local_i] {
                            Vec3::ZERO
                        } else {
                            soft_clip(lu_slice[local_i] * inv_u_scale)
                        };
                        let feat = [g0.x, g0.y, g0.z, lg.x, lg.y, lg.z, lu.x, lu.y, lu.z];
                        for o in 0..WIDTH {
                            let row = &w.enc0_w[o * 9..(o + 1) * 9];
                            tmp96[o] = silu(dot_slice(row, &feat) + w.enc0_b[o]);
                        }
                        let h = &mut h_chunk[local_i];
                        for o in 0..WIDTH {
                            let row = &w.enc2_w[o * WIDTH..(o + 1) * WIDTH];
                            h[o] = dot_slice(row, &tmp96) + w.enc2_b[o];
                        }
                        layer_norm(h, &w.ln1_w, &w.ln1_b, &mut n_chunk[local_i]);
                    }
                });
            }
        });
    }

    // 3. MeanGraphBlock: neighbor_mean -> projection -> residual -> LN2 -> MLP(96->384->96) -> residual -> out_ln
    let mut global_mean = [0.0f32; WIDTH];
    let directions = &mut ws.directions;

    if workers <= 1 {
        let mut mean_buf = [0.0f32; WIDTH];
        let mut ln2_buf = [0.0f32; WIDTH];
        let mut mlp_mid = [0.0f32; MLP_HIDDEN];
        let mut dir_mid = [0.0f32; WIDTH];

        for i in 0..n {
            let start = graph.row_ptr[i] as usize;
            let end = graph.row_ptr[i + 1] as usize;
            let inv_deg = graph.inv_degree[i];
            mean_buf.fill(0.0);
            for &nb in &graph.neighbors[start..end] {
                let src = &ws.normed[nb as usize];
                for c in 0..WIDTH {
                    mean_buf[c] += src[c];
                }
            }
            for val in &mut mean_buf {
                *val *= inv_deg;
            }

            let h = &mut ws.hidden[i];
            for o in 0..WIDTH {
                let row = &w.proj_w[o * WIDTH..(o + 1) * WIDTH];
                h[o] += dot_slice(row, &mean_buf) + w.proj_b[o];
            }

            layer_norm(h, &w.ln2_w, &w.ln2_b, &mut ln2_buf);
            for o in 0..MLP_HIDDEN {
                let row = &w.mlp0_w[o * WIDTH..(o + 1) * WIDTH];
                mlp_mid[o] = gelu(dot_slice(row, &ln2_buf) + w.mlp0_b[o]);
            }
            for o in 0..WIDTH {
                let row = &w.mlp2_w[o * MLP_HIDDEN..(o + 1) * MLP_HIDDEN];
                h[o] += dot_slice(row, &mlp_mid) + w.mlp2_b[o];
            }

            layer_norm(h, &w.out_ln_w, &w.out_ln_b, &mut ln2_buf);
            for c in 0..WIDTH {
                global_mean[c] += ln2_buf[c];
            }

            for o in 0..WIDTH {
                let row = &w.dir0_w[o * WIDTH..(o + 1) * WIDTH];
                dir_mid[o] = silu(dot_slice(row, &ln2_buf) + w.dir0_b[o]);
            }
            let dx = (dot_slice(&w.dir2_w[0..WIDTH], &dir_mid) + w.dir2_b[0]).tanh();
            let dy = (dot_slice(&w.dir2_w[WIDTH..2 * WIDTH], &dir_mid) + w.dir2_b[1]).tanh();
            let dz = (dot_slice(&w.dir2_w[2 * WIDTH..3 * WIDTH], &dir_mid) + w.dir2_b[2]).tanh();
            directions[i] = Vec3::new(dx, dy, dz);
        }
    } else {
        let chunk = n.div_ceil(workers);
        let normed_all: &[[f32; WIDTH]] = &ws.normed;
        let partials: Vec<[f32; WIDTH]> = std::thread::scope(|s| {
            let mut handles = Vec::with_capacity(workers);
            for (c_idx, (h_chunk, d_chunk)) in ws
                .hidden
                .chunks_mut(chunk)
                .zip(directions.chunks_mut(chunk))
                .enumerate()
            {
                let base = c_idx * chunk;
                handles.push(s.spawn(move || {
                    let mut mean_buf = [0.0f32; WIDTH];
                    let mut ln2_buf = [0.0f32; WIDTH];
                    let mut mlp_mid = [0.0f32; MLP_HIDDEN];
                    let mut dir_mid = [0.0f32; WIDTH];
                    let mut local_sum = [0.0f32; WIDTH];

                    for local_i in 0..h_chunk.len() {
                        let i = base + local_i;
                        let start = graph.row_ptr[i] as usize;
                        let end = graph.row_ptr[i + 1] as usize;
                        let inv_deg = graph.inv_degree[i];
                        mean_buf.fill(0.0);
                        for &nb in &graph.neighbors[start..end] {
                            let src = &normed_all[nb as usize];
                            for c in 0..WIDTH {
                                mean_buf[c] += src[c];
                            }
                        }
                        for val in &mut mean_buf {
                            *val *= inv_deg;
                        }

                        let h = &mut h_chunk[local_i];
                        for o in 0..WIDTH {
                            let row = &w.proj_w[o * WIDTH..(o + 1) * WIDTH];
                            h[o] += dot_slice(row, &mean_buf) + w.proj_b[o];
                        }

                        layer_norm(h, &w.ln2_w, &w.ln2_b, &mut ln2_buf);
                        for o in 0..MLP_HIDDEN {
                            let row = &w.mlp0_w[o * WIDTH..(o + 1) * WIDTH];
                            mlp_mid[o] = gelu(dot_slice(row, &ln2_buf) + w.mlp0_b[o]);
                        }
                        for o in 0..WIDTH {
                            let row = &w.mlp2_w[o * MLP_HIDDEN..(o + 1) * MLP_HIDDEN];
                            h[o] += dot_slice(row, &mlp_mid) + w.mlp2_b[o];
                        }

                        layer_norm(h, &w.out_ln_w, &w.out_ln_b, &mut ln2_buf);
                        for c in 0..WIDTH {
                            local_sum[c] += ln2_buf[c];
                        }

                        for o in 0..WIDTH {
                            let row = &w.dir0_w[o * WIDTH..(o + 1) * WIDTH];
                            dir_mid[o] = silu(dot_slice(row, &ln2_buf) + w.dir0_b[o]);
                        }
                        let dx = (dot_slice(&w.dir2_w[0..WIDTH], &dir_mid) + w.dir2_b[0]).tanh();
                        let dy =
                            (dot_slice(&w.dir2_w[WIDTH..2 * WIDTH], &dir_mid) + w.dir2_b[1]).tanh();
                        let dz = (dot_slice(&w.dir2_w[2 * WIDTH..3 * WIDTH], &dir_mid)
                            + w.dir2_b[2])
                            .tanh();
                        d_chunk[local_i] = Vec3::new(dx, dy, dz);
                    }
                    local_sum
                }));
            }
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        for part in partials {
            for c in 0..WIDTH {
                global_mean[c] += part[c];
            }
        }
    }

    // 4. Global scale controller
    let mut dir_mid = [0.0f32; WIDTH];
    let inv_n = 1.0 / (n.max(1) as f32);
    for val in &mut global_mean {
        *val *= inv_n;
    }
    for o in 0..WIDTH {
        let row = &w.scale0_w[o * WIDTH..(o + 1) * WIDTH];
        dir_mid[o] = silu(dot_slice(row, &global_mean) + w.scale0_b[o]);
    }
    let sx = dot_slice(&w.scale2_w[0..WIDTH], &dir_mid) + w.scale2_b[0];
    let sy = dot_slice(&w.scale2_w[WIDTH..2 * WIDTH], &dir_mid) + w.scale2_b[1];
    let sz = dot_slice(&w.scale2_w[2 * WIDTH..3 * WIDTH], &dir_mid) + w.scale2_b[2];
    let ctrl = Vec3::new(
        2.0 * (sx * 0.5).tanh() - 1.0,
        2.0 * (sy * 0.5).tanh() - 1.0,
        2.0 * (sz * 0.5).tanh() - 1.0,
    );
    let new_log_scale = (history.log_scale + ctrl).max(Vec3::splat(MIN_LOG_SCALE));
    let step_scale = Vec3::new(
        new_log_scale.x.exp(),
        new_log_scale.y.exp(),
        new_log_scale.z.exp(),
    );

    for i in 0..n {
        update_out[i] = if pinned[i] {
            Vec3::ZERO
        } else {
            directions[i] * step_scale
        };
    }

    new_log_scale
}
