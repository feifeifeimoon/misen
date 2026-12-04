struct PostUniforms {
    // x=inv_w, y=inv_h, z=fade_factor, w=mode (0=void, >=1=cyclorama)
    params: vec4<f32>,
    // x=ssao_strength, y=vignette_strength, z=exposure, w=tan_half_fov
    grade: vec4<f32>,
};

@group(0) @binding(0) var<uniform> p: PostUniforms;
@group(0) @binding(1) var clay_hdr_tex: texture_2d<f32>;
@group(0) @binding(2) var normal_tex: texture_2d<f32>;
@group(0) @binding(3) var lin_sampler: sampler;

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

// 12-tap Golden-Angle Spiral Screen-Space Cavity/Crevice AO
fn compute_ssao(uv: vec2<f32>, center_depth: f32, frag_xy: vec2<f32>) -> f32 {
    if (center_depth <= 0.05 || center_depth > 14.0 || p.grade.x <= 0.001) {
        return 1.0;
    }

    let vn = normalize(textureSampleLevel(normal_tex, lin_sampler, uv, 0.0).xyz * 2.0 - vec3<f32>(1.0));
    let texel = p.params.xy;
    // Scale screen-space sampling radius inversely with distance so crevices stay consistent across Wide & MCU
    let px_radius = clamp((24.0 / max(center_depth, 0.9)) / max(p.grade.w * 2.2, 0.5), 4.0, 18.0);
    let base_angle = fract(52.9829189 * fract(dot(frag_xy, vec2<f32>(0.06711056, 0.00583715)))) * 6.2831853;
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
        let dz = center_depth - s_depth; // positive when neighbor is closer (occluding)
        // Reject silhouette halos (huge depth jumps) while capturing anatomical crevices (0.015m..0.28m)
        if (dz > 0.012 && dz < 0.32) {
            let range_w = smoothstep(0.32, 0.04, dz);
            // Weight softly by horizon elevation
            let dist_w = 1.0 - frac * 0.45;
            let s_vn = normalize(textureSampleLevel(normal_tex, lin_sampler, suv, 0.0).xyz * 2.0 - vec3<f32>(1.0));
            let crease_w = 0.45 + 0.55 * (1.0 - max(dot(vn, s_vn), 0.0));
            occ = occ + range_w * dist_w * crease_w;
        }
    }

    let ao_raw = 1.0 - clamp((occ / f32(taps)) * 2.1 * p.grade.x, 0.0, 0.52);
    return ao_raw;
}

@fragment
fn fs_post(in: PostVsOut) -> @location(0) vec4<f32> {
    let hdr = textureSampleLevel(clay_hdr_tex, lin_sampler, in.uv, 0.0);
    let depth = hdr.a;
    var color = hdr.rgb;

    // Apply subtle sculptural SSAO only to geometry pixels (depth > 0)
    if (depth > 0.05) {
        let ao = compute_ssao(in.uv, depth, in.clip_pos.xy);
        // Protect bright specular highlights while deepening joint/armpit/waist crevices
        color = color * mix(ao, 1.0, 0.18);
    }

    // Gentle optical cinema lens vignette on cyclorama studio mode
    if (p.params.w >= 0.5 && p.grade.y > 0.001) {
        let centered = (in.uv - vec2<f32>(0.5, 0.5)) * vec2<f32>(1.25, 1.0);
        let v = 1.0 - dot(centered, centered) * p.grade.y;
        color = color * clamp(v, 0.72, 1.0);
    }

    var srgb = linear_to_srgb(tonemap_studio(color * p.grade.z)) * p.params.z;

    // Triangular-PDF micro-dither (±0.6/255) eliminates 8-bit studio gradient banding in H.264 MP4!
    let n1 = fract(52.9829189 * fract(dot(in.clip_pos.xy, vec2<f32>(0.06711056, 0.00583715))));
    let n2 = fract(52.9829189 * fract(dot(in.clip_pos.xy + vec2<f32>(17.0, 31.0), vec2<f32>(0.06711056, 0.00583715))));
    let dither = (n1 - n2) * (0.75 / 255.0);
    srgb = clamp(srgb + vec3<f32>(dither), vec3<f32>(0.0), vec3<f32>(1.0));

    return vec4<f32>(srgb, 1.0);
}
