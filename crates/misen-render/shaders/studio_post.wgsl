struct PostUniforms {
    // x=inv_w, y=inv_h, z=fade_factor, w=mode (0=void, >=1=cyclorama)
    params: vec4<f32>,
    // x=ssao_strength, y=vignette_strength, z=exposure, w=tan_half_fov
    grade: vec4<f32>,
    // x=motion_blur_shutter (0=off, 0.5=180-deg cinema), y=focus_dist, z=dof_strength, w=0
    cinema: vec4<f32>,
};

@group(0) @binding(0) var<uniform> p: PostUniforms;
@group(0) @binding(1) var clay_hdr_tex: texture_2d<f32>;
@group(0) @binding(2) var normal_tex: texture_2d<f32>;
@group(0) @binding(3) var lin_sampler: sampler;
@group(0) @binding(4) var vel_tex: texture_2d<f32>;

struct PostVsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_post(@builtin(vertex_index) vid: u32) -> PostVsOut {
    let x = select(-1.0, 3.0, vid == 1u);
    let y = select(-1.0, 3.0, vid == 2u);
    var out: PostVsOut;
    out.clip_pos = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>(x * 0.5 + 0.5, 0.5 - y * 0.5);
    return out;
}

// Smooth studio filmic curve (preserves crisp porcelain ivory highlights without grey muddiness)
fn tonemap_studio(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(max(c, vec3<f32>(0.0001)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return clamp(select(hi, lo, c <= vec3<f32>(0.0031308)), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn ign(xy: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(xy, vec2<f32>(0.06711056, 0.00583715))));
}

// 12-tap Golden-Angle Spiral Screen-Space Cavity/Crevice AO with bilateral normal/depth rejection
fn compute_ssao(uv: vec2<f32>, center_depth: f32, frag_xy: vec2<f32>) -> f32 {
    if (center_depth <= 0.05 || center_depth > 15.0 || p.grade.x <= 0.001) {
        return 1.0;
    }

    let vn_raw = textureSampleLevel(normal_tex, lin_sampler, uv, 0.0).xyz * 2.0 - vec3<f32>(1.0);
    let vn = vn_raw / max(length(vn_raw), 1e-4);
    let texel = p.params.xy;
    let px_radius = clamp((22.0 / max(center_depth, 0.9)) / max(p.grade.w * 2.2, 0.5), 4.0, 16.0);
    let base_angle = ign(frag_xy) * 6.2831853;
    let golden = 2.39996323;

    var occ = 0.0;
    let taps = 12;
    for (var i = 0; i < taps; i = i + 1) {
        let frac = (f32(i) + 0.5) / f32(taps);
        let r = sqrt(frac) * px_radius;
        let ang = base_angle + f32(i) * golden;
        let off_px = vec2<f32>(cos(ang), sin(ang)) * r;
        let suv = clamp(uv + off_px * texel, vec2<f32>(0.001), vec2<f32>(0.999));

        let s_depth = textureSampleLevel(clay_hdr_tex, lin_sampler, suv, 0.0).a;
        if (s_depth <= 0.05) {
            continue;
        }
        let dz = center_depth - s_depth;
        if (dz > 0.015 && dz < 0.28) {
            let range_w = smoothstep(0.28, 0.04, dz);
            let dist_w = 1.0 - frac * 0.45;
            let s_vn_raw = textureSampleLevel(normal_tex, lin_sampler, suv, 0.0).xyz * 2.0 - vec3<f32>(1.0);
            let s_vn = s_vn_raw / max(length(s_vn_raw), 1e-4);
            let crease_w = 0.35 + 0.65 * (1.0 - max(dot(vn, s_vn), 0.0));
            occ = occ + range_w * dist_w * crease_w;
        }
    }

    return 1.0 - clamp((occ / f32(taps)) * 1.85 * p.grade.x, 0.0, 0.46);
}

// 11-tap Linear-HDR Velocity-Buffer Cinema Motion Blur (smooth shutter smear, zero triple-ghosting!)
fn apply_velocity_motion_blur(uv: vec2<f32>, center_rgb: vec3<f32>, center_depth: f32, frag_xy: vec2<f32>) -> vec3<f32> {
    let shutter = p.cinema.x;
    if (shutter <= 0.001) {
        return center_rgb;
    }

    // Check center & 4 small neighborhood taps for dominant foreground velocity (depth-gated so fast
    // background motion cannot bleed onto static foreground pillars/boxes!)
    let texel = p.params.xy;
    var vel = textureSampleLevel(vel_tex, lin_sampler, uv, 0.0).xy;
    var best_speed = dot(vel, vel);
    for (var k = 0; k < 4; k = k + 1) {
        let dx = select(-2.5, 2.5, (k & 1) != 0);
        let dy = select(-2.5, 2.5, (k & 2) != 0);
        let nuv = clamp(uv + vec2<f32>(dx, dy) * texel, vec2<f32>(0.001), vec2<f32>(0.999));
        let n_depth = textureSampleLevel(clay_hdr_tex, lin_sampler, nuv, 0.0).a;
        if (center_depth > 0.05 && n_depth > center_depth + 0.35) {
            continue;
        }
        let nv = textureSampleLevel(vel_tex, lin_sampler, nuv, 0.0).xy;
        let sp = dot(nv, nv);
        if (sp > best_speed) {
            best_speed = sp;
            vel = nv;
        }
    }

    // Skip blur on virtually static pixels
    let vel_len = sqrt(best_speed);
    if (vel_len < 0.0007) {
        return center_rgb;
    }

    // Scale by shutter and softly clamp max blur span to ~2.6% of viewport
    let scaled_vel = vel * shutter;
    let clamped_len = min(length(scaled_vel), 0.026);
    let blur_vec = normalize(scaled_vel) * clamped_len;

    let jitter = (ign(frag_xy + vec2<f32>(7.0, 13.0)) - 0.5) * (1.0 / 10.0);
    var acc = center_rgb;
    var w_sum = 1.0;

    let taps = 10;
    for (var i = 0; i < taps; i = i + 1) {
        let t = ((f32(i) + 0.5) / f32(taps) - 0.5) + jitter;
        let suv = clamp(uv + blur_vec * t, vec2<f32>(0.001), vec2<f32>(0.999));
        let sample_hdr = textureSampleLevel(clay_hdr_tex, lin_sampler, suv, 0.0);
        let s_vel = textureSampleLevel(vel_tex, lin_sampler, suv, 0.0).xy;

        // Depth & velocity weighting: moving foreground blends cleanly without pulling static walls over hero
        let sample_moving = smoothstep(0.0005, 0.0025, length(s_vel));
        let closer_or_same = select(1.0, smoothstep(center_depth + 0.65, center_depth - 0.15, sample_hdr.a), sample_hdr.a > 0.05 && center_depth > 0.05);
        let w = mix(0.20, 1.0, max(sample_moving, closer_or_same));
        acc = acc + sample_hdr.rgb * w;
        w_sum = w_sum + w;
    }
    return acc / w_sum;
}

// Gentle optical cinema Depth-of-Field (softens background behind subject on medium/telephoto lenses)
fn apply_optical_dof(uv: vec2<f32>, center_rgb: vec3<f32>, center_depth: f32, frag_xy: vec2<f32>) -> vec3<f32> {
    let dof_str = p.cinema.z;
    if (dof_str <= 0.001 || center_depth <= 0.05) {
        return center_rgb;
    }
    let focus_dist = max(p.cinema.y, 1.0);
    // Keep a generous focus plane around the hero (±0.55m tack-sharp), gently blurring distant background
    let dist_from_focus = max(abs(center_depth - focus_dist) - 0.55, 0.0);
    let coc = clamp((dist_from_focus / max(center_depth, 1.0)) * dof_str, 0.0, 1.0);
    if (coc < 0.05) {
        return center_rgb;
    }

    let texel = p.params.xy;
    let max_px = 5.5 * coc;
    let base_angle = ign(frag_xy + vec2<f32>(29.0, 11.0)) * 6.2831853;
    let golden = 2.39996323;

    var acc = center_rgb;
    var w_sum = 1.0;
    for (var i = 0; i < 8; i = i + 1) {
        let frac = (f32(i) + 0.5) / 8.0;
        let r = sqrt(frac) * max_px;
        let ang = base_angle + f32(i) * golden;
        let suv = clamp(uv + vec2<f32>(cos(ang), sin(ang)) * r * texel, vec2<f32>(0.001), vec2<f32>(0.999));
        let s = textureSampleLevel(clay_hdr_tex, lin_sampler, suv, 0.0);
        // Prevent blurred background from bleeding across crisp in-focus hero silhouette
        let s_coc = select(1.0, clamp((max(abs(s.a - focus_dist) - 0.55, 0.0) / max(s.a, 1.0)) * dof_str, 0.0, 1.0), s.a > 0.05);
        let w = select(s_coc, 1.0, s.a >= center_depth - 0.25);
        acc = acc + s.rgb * w;
        w_sum = w_sum + w;
    }
    return acc / w_sum;
}

// Pass 3a (only run when motion_blur_shutter > 0): Linear-HDR Velocity-Buffer Motion Blur
// Writes blurred HDR RGB + untouched nearest-sample view_depth so DoF & SSAO operate cleanly on top.
@fragment
fn fs_motion_blur(in: PostVsOut) -> @location(0) vec4<f32> {
    let hdr = textureSampleLevel(clay_hdr_tex, lin_sampler, in.uv, 0.0);
    let blurred = apply_velocity_motion_blur(in.uv, hdr.rgb, hdr.a, in.clip_pos.xy);
    return vec4<f32>(blurred, hdr.a);
}

// Pass 3b: Optical DoF + Sculptural Screen-Space Cavity AO + Vignette + Studio Filmic Tonemap + Dither
@fragment
fn fs_post(in: PostVsOut) -> @location(0) vec4<f32> {
    let hdr = textureSampleLevel(clay_hdr_tex, lin_sampler, in.uv, 0.0);
    let depth = hdr.a;
    var color = hdr.rgb;

    // 1. Subtle optical telephoto Depth-of-Field on distant background (preserves prior motion blur!)
    color = apply_optical_dof(in.uv, color, depth, in.clip_pos.xy);

    // 2. Sculptural Screen-Space Cavity AO on geometry pixels
    if (depth > 0.05) {
        let ao = compute_ssao(in.uv, depth, in.clip_pos.xy);
        color = color * mix(ao, 1.0, 0.20);
    }

    // 3. Gentle optical cinema lens vignette on cyclorama studio mode
    if (p.params.w >= 0.5 && p.grade.y > 0.001) {
        let centered = (in.uv - vec2<f32>(0.5, 0.5)) * vec2<f32>(1.25, 1.0);
        let v = 1.0 - dot(centered, centered) * p.grade.y;
        color = color * clamp(v, 0.72, 1.0);
    }

    var srgb = linear_to_srgb(tonemap_studio(color * p.grade.z)) * p.params.z;

    // 4. Triangular-PDF micro-dither eliminates 8-bit studio gradient banding in H.264 MP4
    let n1 = ign(in.clip_pos.xy);
    let n2 = ign(in.clip_pos.xy + vec2<f32>(17.0, 31.0));
    let dither = (n1 - n2) * (0.75 / 255.0);
    srgb = clamp(srgb + vec3<f32>(dither), vec3<f32>(0.0), vec3<f32>(1.0));

    return vec4<f32>(srgb, 1.0);
}
