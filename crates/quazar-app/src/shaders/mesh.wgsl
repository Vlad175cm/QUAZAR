// QUAZAR — lit Sculta GLB meshes (planets, comets, beacons, portal, emblem).
//
// Vertex: pos, normal, linear base color, baked material emissive.
// Instance: model matrix (4 columns), tint (rgb multiplier, a = baked emissive
// scale), extra emissive (rgb, strength).
//
// Lighting: warm point light at the black hole (world origin), attenuated with
// 1 / (1 + 0.015 d²), plus a weak cool camera/top fill and ambient. Opaque,
// depth-tested and depth-writing so planets occlude stars behind them.

struct MeshParams {
    view_proj: mat4x4<f32>,
    cam_pos_time: vec4<f32>, // xyz = camera position, w = time
    light_col: vec4<f32>,    // rgb = BH light radiance, w = ambient
    fill_col: vec4<f32>,     // rgb = cool fill radiance
    glow: vec4<f32>,         // x = temporal_glow, y = lock_glow
};
@group(0) @binding(0) var<uniform> M: MeshParams;

struct VIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) emissive: vec3<f32>,
    @location(4) m0: vec4<f32>,
    @location(5) m1: vec4<f32>,
    @location(6) m2: vec4<f32>,
    @location(7) m3: vec4<f32>,
    @location(8) tint: vec4<f32>,
    @location(9) inst_emissive: vec4<f32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) emissive: vec3<f32>,
    @location(4) tint: vec4<f32>,
    @location(5) inst_emissive: vec4<f32>,
};

@vertex
fn vs_main(v: VIn) -> VOut {
    var out: VOut;
    let model = mat4x4<f32>(v.m0, v.m1, v.m2, v.m3);
    let world = model * vec4<f32>(v.pos, 1.0);
    out.clip = M.view_proj * world;
    out.world_pos = world.xyz;
    // Upper-3x3 transform; non-uniform scale distorts slightly (normalized in FS).
    out.normal = (model * vec4<f32>(v.normal, 0.0)).xyz;
    out.color = v.color;
    out.emissive = v.emissive;
    out.tint = v.tint;
    out.inst_emissive = v.inst_emissive;
    return out;
}

@fragment
fn fs_main(in: VOut) -> @location(0) vec4<f32> {
    let time = M.cam_pos_time.w;
    let n_raw = in.normal;
    let n = n_raw / max(length(n_raw), 1e-5);

    // Point light at the black hole (origin).
    let to_light = -in.world_pos;
    let dist = length(to_light);
    let l = to_light / max(dist, 1e-4);
    let atten = clamp(1.0 / (1.0 + 0.015 * dist * dist), 0.0, 6.0);
    let ndl = max(dot(n, l), 0.0);
    let wrap = clamp(dot(n, l) * 0.5 + 0.5, 0.0, 1.0);
    let diffuse = ndl * 0.85 + wrap * wrap * 0.15;

    // Cool fill from the camera/top so the night side stays readable.
    let view_dir = normalize(M.cam_pos_time.xyz - in.world_pos);
    let fill_dir = normalize(view_dir + vec3<f32>(0.0, 0.65, 0.0));
    let fill = 0.35 + 0.65 * max(dot(n, fill_dir), 0.0);

    let base = in.color * in.tint.rgb;
    let lit = base * (vec3<f32>(M.light_col.w)
        + M.light_col.rgb * atten * diffuse
        + M.fill_col.rgb * fill);

    // Baked material emissive (scaled by instance tint.a) + instance glow.
    let emis_baked = in.emissive * in.tint.a;
    let emis_inst = in.inst_emissive.rgb * in.inst_emissive.a * (0.5 + 0.5 * in.color);
    let shimmer = 0.92 + 0.08 * sin(time * 1.3 + in.world_pos.y * 1.7 + in.world_pos.x * 0.6);

    let col = lit + (emis_baked + emis_inst) * shimmer;
    return vec4<f32>(max(col, vec3<f32>(0.0)), 1.0);
}
