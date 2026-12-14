struct Uniforms {
    view_proj: mat4x4<f32>,
    prev_view_proj: mat4x4<f32>,
    view: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    // xyz = camera world pos, w = has_architecture (1.0 when stage boxes/props present, 0.0 pure cyclorama)
    cam_pos: vec4<f32>,
    light_dir: vec4<f32>,
    light_target: vec4<f32>,
    // x=bg_grey, y=shadow_strength, z=fill_strength, w=softness
    stage_params: vec4<f32>,
    // x=rim_strength, y=key_strength, z=fade_factor, w=studio_contrast (0=void, 1=studio, 2=rembrandt, 3=noir, 4=overhead)
    mood_params: vec4<f32>,
    // x=depth_near, y=depth_span, z=num_contacts, w=aspect
    extra_params: vec4<f32>,
    // Up to 18 soft ground-contact shadow spheres (6 actors x LFoot/RFoot/Pelvis): xyz = world pos, w = radius
    contacts: array<vec4<f32>, 18>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var<storage, read> bones: array<mat4x4<f32>, 256>;
@group(0) @binding(2) var shadow_tex: texture_depth_2d;
@group(0) @binding(3) var shadow_sampler: sampler_comparison;
@group(0) @binding(4) var<storage, read> prev_bones: array<mat4x4<f32>, 256>;

struct VertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) joints: vec4<u32>,
    @location(4) weights: vec4<f32>,
    @location(5) mat_id: u32,
};

fn skin_matrix(j: vec4<u32>, w: vec4<f32>) -> mat4x4<f32> {
    return bones[j.x] * w.x + bones[j.y] * w.y + bones[j.z] * w.z + bones[j.w] * w.w;
}

fn prev_skin_matrix(j: vec4<u32>, w: vec4<f32>) -> mat4x4<f32> {
    return prev_bones[j.x] * w.x + prev_bones[j.y] * w.y + prev_bones[j.z] * w.z + prev_bones[j.w] * w.w;
}

struct ShadowOut {
    @builtin(position) clip_pos: vec4<f32>,
};

@vertex
fn vs_shadow(v: VertexIn) -> ShadowOut {
    let m = skin_matrix(v.joints, v.weights);
    let world_pos = m * vec4<f32>(v.pos, 1.0);
    var out: ShadowOut;
    out.clip_pos = u.light_view_proj * world_pos;
    return out;
}

// === Fullscreen Studio Cyclorama Cove Backdrop ===
struct BackdropOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_backdrop(@builtin(vertex_index) vid: u32) -> BackdropOut {
    let x = select(-1.0, 3.0, vid == 1u);
    let y = select(-1.0, 3.0, vid == 2u);
    var out: BackdropOut;
    out.clip_pos = vec4<f32>(x, y, 0.9999, 1.0);
    out.ndc = vec2<f32>(x, y);
    return out;
}

struct MrtOut {
    @location(0) clay: vec4<f32>,     // rgb = linear HDR clay, a = linear view_depth (0 for backdrop)
    @location(1) depth: vec4<f32>,    // ControlNet inverse linear depth
    @location(2) normal: vec4<f32>,   // ControlNet camera-space normal
    @location(3) velocity: vec2<f32>, // Screen-space UV velocity (cur_uv - prev_uv) for HDR motion blur
};

fn studio_backdrop_palette(mode: f32, grey_scale: f32) -> vec3<f32> {
    // Returns (floor_pool_lin, wall_center_lin, wall_edge_lin)
    var floor_srgb = 0.89;
    var wall_c_srgb = 0.56;
    var wall_e_srgb = 0.28;
    if (mode > 1.5 && mode < 2.5) {
        // Rembrandt: dramatic photography studio spotlight
        floor_srgb = 0.88;
        wall_c_srgb = 0.46;
        wall_e_srgb = 0.17;
    } else if (mode > 2.5 && mode < 3.5) {
        // RimNoir: rich charcoal cinema studio (keeps floor shadows & architectural depth readable)
        floor_srgb = 0.52;
        wall_c_srgb = 0.26;
        wall_e_srgb = 0.085;
    } else if (mode > 3.5) {
        // Overhead: sculptural gallery top spotlight pool
        floor_srgb = 0.86;
        wall_c_srgb = 0.44;
        wall_e_srgb = 0.16;
    }
    let f = pow(clamp(floor_srgb * grey_scale, 0.05, 0.98), 2.2);
    let c = pow(clamp(wall_c_srgb * grey_scale, 0.035, 0.94), 2.2);
    let e = pow(clamp(wall_e_srgb * grey_scale, 0.012, 0.88), 2.2);
    return vec3<f32>(f, c, e);
}

// Exact shared cyclorama backdrop wall function used by BOTH fs_backdrop and distant floor -> ZERO horizon seam!
fn eval_studio_cove(ndc: vec2<f32>, mode: f32, bg_srgb: f32) -> vec3<f32> {
    if (mode < 0.5) {
        return vec3<f32>(pow(bg_srgb, 2.2));
    }
    let grey_scale = clamp(bg_srgb / 0.84, 0.28, 1.18);
    let pal = studio_backdrop_palette(mode, grey_scale);
    let wall_c = pal.y;
    let wall_e = pal.z;

    let aspect = u.extra_params.w;
    let p = vec2<f32>(ndc.x * aspect * 0.46, (ndc.y + 0.06) * 0.86);
    let rad = length(p);
    let spot = exp(-rad * rad * 1.15);
    let vert_soft = smoothstep(1.25, -0.85, ndc.y);
    let wall_val = mix(wall_e, wall_c, clamp(spot * (0.72 + 0.28 * vert_soft), 0.0, 1.0));

    return vec3<f32>(wall_val * 1.004, wall_val * 1.000, wall_val * 0.993);
}

@fragment
fn fs_backdrop(in: BackdropOut) -> MrtOut {
    let bg_lin = eval_studio_cove(in.ndc, u.mood_params.w, u.stage_params.x);

    var out: MrtOut;
    out.clay = vec4<f32>(bg_lin, 0.0);
    out.depth = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    out.normal = vec4<f32>(0.5, 0.5, 1.0, 1.0);
    out.velocity = vec2<f32>(0.0, 0.0);
    return out;
}

// === Main Skinned Geometry Pass ===
struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) view_normal: vec3<f32>,
    @location(3) color: vec3<f32>,
    @location(4) @interpolate(flat) mat_id: u32,
    @location(5) view_depth: f32,
    @location(6) cur_clip: vec4<f32>,
    @location(7) prev_clip: vec4<f32>,
};

fn safe_normalize(v: vec3<f32>, fallback: vec3<f32>) -> vec3<f32> {
    let len_sq = dot(v, v);
    if (len_sq > 1e-10) {
        return v * inverseSqrt(len_sq);
    }
    return fallback;
}

@vertex
fn vs_main(v: VertexIn) -> VsOut {
    let m = skin_matrix(v.joints, v.weights);
    let pm = prev_skin_matrix(v.joints, v.weights);
    let world_pos4 = m * vec4<f32>(v.pos, 1.0);
    let prev_world_pos4 = pm * vec4<f32>(v.pos, 1.0);
    let world_n = safe_normalize((m * vec4<f32>(v.normal, 0.0)).xyz, vec3<f32>(0.0, 1.0, 0.0));
    let view_pos = u.view * world_pos4;
    let view_n = safe_normalize((u.view * vec4<f32>(world_n, 0.0)).xyz, vec3<f32>(0.0, 0.0, 1.0));

    var out: VsOut;
    out.clip_pos = u.view_proj * world_pos4;
    out.world_pos = world_pos4.xyz;
    out.world_normal = world_n;
    out.view_normal = view_n;
    out.color = v.color;
    out.mat_id = v.mat_id;
    out.view_depth = -view_pos.z;
    out.cur_clip = out.clip_pos;
    out.prev_clip = u.prev_view_proj * prev_world_pos4;
    return out;
}

struct ClothPrevPosIn {
    @location(6) prev_pos: vec3<f32>,
};

@vertex
fn vs_cloth_main(v: VertexIn, p: ClothPrevPosIn) -> VsOut {
    let world_pos4 = vec4<f32>(v.pos, 1.0);
    let prev_world_pos4 = vec4<f32>(p.prev_pos, 1.0);
    let world_n = safe_normalize(v.normal, vec3<f32>(0.0, 1.0, 0.0));
    let view_pos = u.view * world_pos4;
    let view_n = safe_normalize((u.view * vec4<f32>(world_n, 0.0)).xyz, vec3<f32>(0.0, 0.0, 1.0));

    var out: VsOut;
    out.clip_pos = u.view_proj * world_pos4;
    out.world_pos = world_pos4.xyz;
    out.world_normal = world_n;
    out.view_normal = view_n;
    out.color = v.color;
    out.mat_id = v.mat_id;
    out.view_depth = -view_pos.z;
    out.cur_clip = out.clip_pos;
    out.prev_clip = u.prev_view_proj * prev_world_pos4;
    return out;
}

// 16-tap Poisson disk offsets for silky photography softbox shadow penumbra
const POISSON_16: array<vec2<f32>, 16> = array<vec2<f32>, 16>(
    vec2<f32>(-0.94201624, -0.39906216),
    vec2<f32>( 0.94558609, -0.76890725),
    vec2<f32>(-0.09418410, -0.92938870),
    vec2<f32>( 0.34495938,  0.29387760),
    vec2<f32>(-0.91588581,  0.45771432),
    vec2<f32>(-0.81544232, -0.87912464),
    vec2<f32>(-0.38277543,  0.27676845),
    vec2<f32>( 0.97484398,  0.75648379),
    vec2<f32>( 0.44323325, -0.97511554),
    vec2<f32>( 0.53742981, -0.47373420),
    vec2<f32>(-0.26496911, -0.41893023),
    vec2<f32>( 0.79197514,  0.19090188),
    vec2<f32>(-0.24188840,  0.99706507),
    vec2<f32>(-0.81409955,  0.91437590),
    vec2<f32>( 0.19984126,  0.78641367),
    vec2<f32>( 0.14383161, -0.14100790)
);

fn sample_shadow_softbox(world_pos: vec3<f32>, world_n: vec3<f32>, frag_xy: vec2<f32>) -> f32 {
    let biased = world_pos + world_n * 0.012;
    let lclip = u.light_view_proj * vec4<f32>(biased, 1.0);
    let ndc = lclip.xyz / lclip.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if (uv.x < 0.01 || uv.x > 0.99 || uv.y < 0.01 || uv.y > 0.99 || ndc.z < 0.0 || ndc.z > 1.0) {
        return 1.0;
    }

    let ang = fract(52.9829189 * fract(dot(frag_xy, vec2<f32>(0.06711056, 0.00583715)))) * 6.2831853;
    let s = sin(ang);
    let c = cos(ang);
    let rot = mat2x2<f32>(c, -s, s, c);

    let radius = (2.0 + 5.2 * u.stage_params.w) / 2048.0;
    var sum = 0.0;
    for (var i = 0; i < 16; i = i + 1) {
        let off = (rot * POISSON_16[i]) * radius;
        sum = sum + textureSampleCompareLevel(shadow_tex, shadow_sampler, uv + off, ndc.z - 0.0014);
    }
    return sum / 16.0;
}

fn eval_ground_contact_ao(world_pos: vec3<f32>) -> f32 {
    let count = min(i32(u.extra_params.z + 0.5), 18);
    var ao = 1.0;
    for (var i = 0; i < 18; i = i + 1) {
        if (i >= count) {
            break;
        }
        let c = u.contacts[i];
        let h = max(c.y, 0.0);
        let r = c.w + h * 0.85;
        let d = length(world_pos.xz - c.xz);
        let height_fade = exp(-h * 3.4);
        let spread = exp(-(d * d) / max(2.0 * r * r, 0.005));
        let strength = select(0.58, 0.24, c.w > 0.25);
        ao = ao * (1.0 - strength * height_fade * spread);
    }
    return clamp(ao, 0.30, 1.0);
}

fn ggx_specular(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, roughness: f32, f0: f32) -> f32 {
    let vl = v + l;
    if (dot(vl, vl) <= 1e-8) {
        return 0.0;
    }
    let h = normalize(vl);
    let ndh = max(dot(n, h), 0.0);
    let ndv = max(dot(n, v), 0.001);
    let ndl = max(dot(n, l), 0.001);
    let vdh = max(dot(v, h), 0.0);

    let a = roughness * roughness;
    let a2 = a * a;
    let denom = ndh * ndh * (a2 - 1.0) + 1.0;
    let d = a2 / max(3.14159265 * denom * denom, 1e-5);

    let k = (roughness + 1.0) * (roughness + 1.0) * 0.125;
    let gv = ndv / (ndv * (1.0 - k) + k);
    let gl = ndl / (ndl * (1.0 - k) + k);
    let g = gv * gl;

    let fresnel = f0 + (1.0 - f0) * pow(1.0 - vdh, 5.0);
    return (d * g * fresnel) / max(4.0 * ndv * ndl, 1e-4);
}

// Estevez & Kulla (2017) Charlie microfacet sheen BRDF for woven fabric grazing highlights
fn charlie_sheen(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, roughness: f32) -> f32 {
    let vl = v + l;
    if (dot(vl, vl) <= 1e-8) {
        return 0.0;
    }
    let h = normalize(vl);
    let ndh = clamp(dot(n, h), 0.0, 1.0);
    let ndv = max(dot(n, v), 0.001);
    let ndl = max(dot(n, l), 0.001);
    let inv_r = 1.0 / max(roughness * roughness, 0.08);
    let sin2h = max(1.0 - ndh * ndh, 0.001);
    let d = (2.0 + inv_r) * pow(sin2h, inv_r * 0.5) / 6.2831853;
    let vis = 1.0 / (4.0 * (ndl + ndv - ndl * ndv));
    return clamp(d * vis, 0.0, 2.2);
}

// Analytic overhead photography softbox specular reflection for porcelain/architectural polish
fn studio_softbox_ibl(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, rough: f32) -> vec3<f32> {
    let r = reflect(-v, n);
    // Overhead softbox panel + cool opposing rim strip
    let top_box = smoothstep(0.32, 0.94, r.y) * mix(0.28, 0.08, rough);
    let side_dir = normalize(vec3<f32>(-l.x, 0.35, -l.z));
    let rim_strip = pow(max(dot(r, side_dir), 0.0), mix(10.0, 3.0, rough)) * mix(0.24, 0.06, rough);
    return vec3<f32>(1.01, 1.00, 0.98) * top_box + vec3<f32>(0.88, 0.93, 1.02) * rim_strip;
}

@fragment
fn fs_main(in: VsOut, @builtin(front_facing) is_front: bool) -> MrtOut {
    let raw_n = safe_normalize(in.world_normal, vec3<f32>(0.0, 1.0, 0.0));
    let n = select(-raw_n, raw_n, is_front);
    let raw_vn = safe_normalize(in.view_normal, vec3<f32>(0.0, 0.0, 1.0));
    let vn_oriented = select(-raw_vn, raw_vn, is_front);
    let v = safe_normalize(u.cam_pos.xyz - in.world_pos, vec3<f32>(0.0, 0.0, 1.0));
    let l = safe_normalize(u.light_dir.xyz, vec3<f32>(0.0, 1.0, 0.0));
    let has_arch = u.cam_pos.w > 0.5;

    let bg_srgb = u.stage_params.x;
    let grey_scale = clamp(bg_srgb / 0.84, 0.28, 1.18);
    let shadow_str = u.stage_params.y;
    let fill_str = u.stage_params.z;
    let soft = u.stage_params.w;
    let rim_str = u.mood_params.x;
    let key_str = u.mood_params.y;
    let mode = u.mood_params.w;

    let shadow = sample_shadow_softbox(in.world_pos, n, in.clip_pos.xy);
    let ndc = in.cur_clip.xy / max(in.cur_clip.w, 1e-4);
    let backdrop_match = eval_studio_cove(ndc, mode, bg_srgb);

    var shaded: vec3<f32>;
    var out_ssao_depth = in.view_depth;
    if (in.mat_id == 4u) {
        let pal = studio_backdrop_palette(mode, grey_scale);
        let floor_pool = pal.x;
        let rel_xz = in.world_pos.xz - u.light_target.xz;
        let to_subj = u.light_target.xz - u.cam_pos.xz;
        let to_len = max(length(to_subj), 1e-4);
        let cam_fwd = to_subj / to_len;
        let cam_right = vec2<f32>(-cam_fwd.y, cam_fwd.x);
        let d_depth = dot(rel_xz, cam_fwd);
        let d_side = dot(rel_xz, cam_right);

        // Decouple pure cyclorama vs architectural stage: when boxes/corridors exist, extend the floor
        // smoothly out to 16m with subtle satin reflection so pillars never float over a hard black cutoff!
        let sweep_d = select(
            length(vec2<f32>(d_side * 0.26, max(d_depth, 0.0) * 0.95 + max(-d_depth, 0.0) * 0.18)),
            length(rel_xz) * 0.32,
            has_arch,
        );
        let pool_w = select(
            exp(-sweep_d * sweep_d * 0.16),
            exp(-sweep_d * sweep_d * 0.065),
            has_arch,
        );
        let cove_fade = select(
            smoothstep(1.3, 4.1, sweep_d),
            smoothstep(3.2, 6.2, sweep_d),
            has_arch,
        );

        // Subtle satin studio floor reflection catching the key light at grazing angles
        let floor_spec = ggx_specular(n, v, l, 0.36, 0.032) * max(dot(n, l), 0.0) * 0.28 * shadow;
        let floor_rgb = vec3<f32>(floor_pool * 1.006, floor_pool * 1.001, floor_pool * 0.992) + vec3<f32>(floor_spec);
        let base_floor = mix(backdrop_match, floor_rgb, clamp(pool_w * 1.08, 0.0, 1.0));

        let contact_ao = eval_ground_contact_ao(in.world_pos);
        let shadow_darken = mix(1.0 - shadow_str * 0.48, 1.0, shadow);
        let lit_floor = base_floor * mix(shadow_darken * contact_ao, 1.0, cove_fade);

        shaded = mix(lit_floor, backdrop_match, cove_fade);
        out_ssao_depth = select(in.view_depth, 0.0, cove_fade > 0.72);
    } else {
        let is_cloth = in.mat_id == 5u;
        let is_metal = in.mat_id == 2u;
        let is_arch_box = in.mat_id == 6u;
        let wrap = select(0.14 + 0.14 * soft, 0.16 + 0.10 * soft, is_cloth);
        let ndl_raw = dot(n, l);
        let ndl_wrap = clamp((ndl_raw + wrap) / (1.0 + wrap), 0.0, 1.0);
        let ndl = max(ndl_raw, 0.0);

        let fill_dir = normalize(vec3<f32>(-l.x * 0.85, 0.30, l.z * 0.55));
        let ndf = clamp((dot(n, fill_dir) + 0.25) / 1.25, 0.0, 1.0);

        let shadow_term = mix(1.0 - shadow_str * 0.82, 1.0, shadow);
        let key_light = vec3<f32>(1.04, 1.02, 0.99) * key_str * ndl_wrap * shadow_term;

        let sky_fill = mix(vec3<f32>(0.16, 0.17, 0.20), vec3<f32>(0.54, 0.56, 0.60), n.y * 0.5 + 0.5) * fill_str;
        let card_fill = vec3<f32>(0.62, 0.65, 0.70) * (fill_str * 0.28) * ndf;
        let floor_bounce = vec3<f32>(0.86, 0.85, 0.82) * max(-n.y, 0.0) * (0.20 * smoothstep(2.2, 0.0, in.world_pos.y));

        let ndv = max(dot(n, v), 0.0);
        let rim_back = clamp(dot(n, normalize(vec3<f32>(-l.x, 0.42, -l.z))) * 0.5 + 0.55, 0.28, 1.0);
        let rim_pow = select(2.75, 2.35, is_cloth);
        let rim_mul = select(select(1.0, 0.55, is_arch_box), 0.90, is_cloth);
        let rim = pow(1.0 - ndv, rim_pow) * rim_str * rim_mul * (0.55 + 0.45 * max(n.y * 0.5 + 0.5, 0.22)) * rim_back;

        // Dual-lobe sculpted porcelain sheen (matte plaster base + delicate satin glaze catchlight)
        let rough = select(select(select(0.44, 0.56, is_arch_box), 0.22, is_metal), 0.80, is_cloth);
        let f0 = select(select(select(0.036, 0.025, is_arch_box), 0.22, is_metal), 0.018, is_cloth);
        let spec_scale = select(select(select(0.58, 0.34, is_arch_box), 1.25, is_metal), 0.14, is_cloth);
        let spec_broad = ggx_specular(n, v, l, rough, f0) * ndl * spec_scale * shadow_term;
        let spec_glaze = select(ggx_specular(n, v, l, 0.16, 0.022) * ndl * 0.22 * shadow_term, 0.0, is_cloth || is_arch_box);
        let softbox_env = studio_softbox_ibl(n, v, l, rough) * select(select(0.28, 0.12, is_arch_box), 0.045, is_cloth);

        // Ground-contact gradient at base of architectural blocks & feet
        let ground_ao = clamp(0.72 + 0.28 * smoothstep(0.0, 0.60, in.world_pos.y), 0.72, 1.0);
        let albedo = pow(in.color, vec3<f32>(2.2));
        if (is_cloth) {
            let side_shade = select(0.84, 1.0, is_front);
            let sheen_tint = mix(albedo, vec3<f32>(1.0, 0.99, 0.98), 0.30);
            let sheen = charlie_sheen(n, v, l, 0.52) * ndl_wrap * key_str * shadow_term * 0.52;
            let cloth_diffuse = albedo * side_shade * (key_light + (sky_fill * 0.82 + card_fill + floor_bounce) * ground_ao);
            shaded = cloth_diffuse
                   + sheen_tint * (sheen + rim)
                   + vec3<f32>(1.01, 1.00, 0.99) * spec_broad
                   + softbox_env;
        } else {
            shaded = albedo * (key_light + (sky_fill + card_fill + floor_bounce) * ground_ao)
                   + vec3<f32>(1.01, 1.00, 0.99) * (rim + spec_broad + spec_glaze)
                   + softbox_env;
        }

        // Smooth atmospheric depth haze on architectural stages (creates instant cinematic corridor depth!)
        if (has_arch && mode >= 0.5) {
            let fog_start = select(5.5, 4.2, mode > 2.5 && mode < 3.5);
            let fog_rate = select(0.045, 0.072, mode > 2.5 && mode < 3.5);
            let fog_w = clamp(1.0 - exp(-max(in.view_depth - fog_start, 0.0) * fog_rate), 0.0, 0.78);
            shaded = mix(shaded, backdrop_match, fog_w);
        }
    }

    // Adaptive ControlNet Depth (inverse linear, white near -> black far)
    let d_near = u.extra_params.x;
    let d_span = u.extra_params.y;
    let d_norm = clamp(1.0 - (in.view_depth - d_near) / max(d_span, 1.0), 0.0, 1.0);
    let depth_val = select(d_norm, d_norm * 0.50, in.mat_id == 4u);

    // ControlNet Normal (camera space [-1,1] -> [0,1])
    let vn = vn_oriented * 0.5 + vec3<f32>(0.5);

    // Per-pixel screen-space UV velocity (cur_uv - prev_uv), guarded against behind-camera near-plane flips
    var vel = vec2<f32>(0.0, 0.0);
    if (in.cur_clip.w > 1e-4 && in.prev_clip.w > 1e-4) {
        let cur_ndc = in.cur_clip.xy / in.cur_clip.w;
        let prev_ndc = in.prev_clip.xy / in.prev_clip.w;
        let cur_uv = vec2<f32>(cur_ndc.x * 0.5 + 0.5, 0.5 - cur_ndc.y * 0.5);
        let prev_uv = vec2<f32>(prev_ndc.x * 0.5 + 0.5, 0.5 - prev_ndc.y * 0.5);
        let raw_vel = cur_uv - prev_uv;
        let v_len = length(raw_vel);
        vel = select(raw_vel, raw_vel * (0.08 / v_len), v_len > 0.08);
    }

    var out: MrtOut;
    out.clay = vec4<f32>(shaded, out_ssao_depth);
    out.depth = vec4<f32>(vec3<f32>(depth_val), 1.0);
    out.normal = vec4<f32>(vn, 1.0);
    out.velocity = vel;
    return out;
}
