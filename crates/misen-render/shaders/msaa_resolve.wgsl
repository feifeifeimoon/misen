// Custom 4x MSAA Resolve Pass:
// - Averages 4x MSAA samples for smooth anti-aliased `clay.rgb`
// - Selects the nearest foreground hardware-depth sample (`best_s`) for `clay.a` (linear view depth),
//   ControlNet `depth`, camera-space `normal`, and screen-space `velocity`, eliminating silhouette
//   depth-averaging halos (SSAO/DoF) and ControlNet flying depth/normal pixels.

@group(0) @binding(0) var depth_msaa: texture_depth_multisampled_2d;
@group(0) @binding(1) var clay_msaa: texture_multisampled_2d<f32>;
@group(0) @binding(2) var depth_color_msaa: texture_multisampled_2d<f32>;
@group(0) @binding(3) var normal_msaa: texture_multisampled_2d<f32>;
@group(0) @binding(4) var vel_msaa: texture_multisampled_2d<f32>;

struct ResolveVsOut {
    @builtin(position) clip_pos: vec4<f32>,
};

@vertex
fn vs_resolve(@builtin(vertex_index) vid: u32) -> ResolveVsOut {
    let x = select(-1.0, 3.0, vid == 1u);
    let y = select(-1.0, 3.0, vid == 2u);
    var out: ResolveVsOut;
    out.clip_pos = vec4<f32>(x, y, 0.0, 1.0);
    return out;
}

struct ResolveOut {
    @location(0) clay: vec4<f32>,
    @location(1) depth: vec4<f32>,
    @location(2) normal: vec4<f32>,
    @location(3) velocity: vec2<f32>,
};

@fragment
fn fs_resolve(in: ResolveVsOut) -> ResolveOut {
    let coord = vec2<i32>(in.clip_pos.xy);

    let z0 = textureLoad(depth_msaa, coord, 0);
    let z1 = textureLoad(depth_msaa, coord, 1);
    let z2 = textureLoad(depth_msaa, coord, 2);
    let z3 = textureLoad(depth_msaa, coord, 3);

    var best_s: i32 = 0;
    var best_z: f32 = z0;
    if (z1 < best_z) {
        best_z = z1;
        best_s = 1;
    }
    if (z2 < best_z) {
        best_z = z2;
        best_s = 2;
    }
    if (z3 < best_z) {
        best_s = 3;
    }

    let c0 = textureLoad(clay_msaa, coord, 0);
    let c1 = textureLoad(clay_msaa, coord, 1);
    let c2 = textureLoad(clay_msaa, coord, 2);
    let c3 = textureLoad(clay_msaa, coord, 3);
    let clay_rgb = (c0.rgb + c1.rgb + c2.rgb + c3.rgb) * 0.25;
    let clay_depth = select(select(select(c0.a, c1.a, best_s == 1), c2.a, best_s == 2), c3.a, best_s == 3);

    var out: ResolveOut;
    out.clay = vec4<f32>(clay_rgb, clay_depth);
    out.depth = textureLoad(depth_color_msaa, coord, best_s);
    out.normal = textureLoad(normal_msaa, coord, best_s);
    out.velocity = textureLoad(vel_msaa, coord, best_s).xy;
    return out;
}
