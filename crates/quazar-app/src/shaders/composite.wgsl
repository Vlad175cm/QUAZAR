// QUAZAR — final HDR composite: scene + bloom -> exposure -> ACES -> vignette
// (palette-aware tint) -> lock glow -> film grain + dither -> optional gamma.
//
// Output goes to the LDR texture that `paint.wgsl` blits into the egui pass.
// If the egui target is sRGB we write linear values into an Rgba8UnormSrgb LDR
// texture (hardware encodes); otherwise the LDR texture is Rgba8Unorm and we
// apply gamma 2.2 manually (gamma_flag = 1).

struct CompositeParams {
    time_exposure_bloom_vignette: vec4<f32>, // time, exposure, bloom strength, vignette
    grain_gamma_lock_glow: vec4<f32>,        // grain, gamma_flag, lock_glow, temporal_glow
    vignette_tint: vec4<f32>,                // rgb = palette-aware corner multiplier
    inv_ldr_res: vec4<f32>,                  // 1/w, 1/h, w, h (native screen px)
};
@group(0) @binding(0) var<uniform> C: CompositeParams;
@group(0) @binding(1) var scene_tex: texture_2d<f32>;
@group(0) @binding(2) var lin: sampler;
@group(0) @binding(3) var bloom0: texture_2d<f32>;
@group(0) @binding(4) var bloom1: texture_2d<f32>;
@group(0) @binding(5) var bloom2: texture_2d<f32>;
@group(0) @binding(6) var bloom3: texture_2d<f32>;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> VOut {
    var out: VOut;
    let xy = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    out.uv = xy;
    out.pos = vec4<f32>(xy * 2.0 - 1.0, 0.0, 1.0);
    return out;
}

fn hash21(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn aces(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

// 4-tap tent upsample of one bloom mip (offsets are half a texel of that mip).
fn tap4(tex: texture_2d<f32>, uv: vec2<f32>, texel: vec2<f32>) -> vec3<f32> {
    let d = texel * 0.5;
    return (textureSampleLevel(tex, lin, uv + vec2<f32>(-d.x, -d.y), 0.0).rgb
        + textureSampleLevel(tex, lin, uv + vec2<f32>(d.x, -d.y), 0.0).rgb
        + textureSampleLevel(tex, lin, uv + vec2<f32>(-d.x, d.y), 0.0).rgb
        + textureSampleLevel(tex, lin, uv + vec2<f32>(d.x, d.y), 0.0).rgb) * 0.25;
}

@fragment
fn fs_main(in: VOut) -> @location(0) vec4<f32> {
    let time = C.time_exposure_bloom_vignette.x;
    let exposure = C.time_exposure_bloom_vignette.y;
    let bloom_strength = C.time_exposure_bloom_vignette.z;
    let vignette = C.time_exposure_bloom_vignette.w;
    let grain = C.grain_gamma_lock_glow.x;
    let manual_gamma = C.grain_gamma_lock_glow.y;
    let lock_glow = C.grain_gamma_lock_glow.z;

    let uv_b = in.uv; // bottom-origin NDC uv
    let uv = vec2<f32>(in.uv.x, 1.0 - in.uv.y); // texture-space uv

    // Bloom: tight -> wide mips with tent-smoothed coarse levels.
    let b0 = textureSampleLevel(bloom0, lin, uv, 0.0).rgb;
    let b1 = tap4(bloom1, uv, 1.0 / vec2<f32>(textureDimensions(bloom1, 0)));
    let b2 = tap4(bloom2, uv, 1.0 / vec2<f32>(textureDimensions(bloom2, 0)));
    let b3 = tap4(bloom3, uv, 1.0 / vec2<f32>(textureDimensions(bloom3, 0)));
    let bloom = b0 * 0.42 + b1 * 0.30 + b2 * 0.18 + b3 * 0.10;

    let scene = textureSampleLevel(scene_tex, lin, uv, 0.0).rgb;
    var hdr = (scene + bloom * bloom_strength) * exposure;
    hdr *= 1.0 + 0.10 * lock_glow;
    var c = aces(hdr);

    // Vignette with palette-aware corner tint.
    let q = uv_b * 2.0 - 1.0;
    let v = length(q);
    let vmask = smoothstep(0.55, 1.42, v) * vignette;
    c = mix(c, c * C.vignette_tint.rgb, vmask);

    // Subtle cold rim lift for the lock screen.
    if (lock_glow > 0.001) {
        c += vec3<f32>(0.20, 0.26, 0.38) * lock_glow * smoothstep(0.55, 1.25, v) * 0.35;
    }

    // Film grain + dither (screen-space, animated), tiny amplitude in linear.
    let gpos = uv_b * C.inv_ldr_res.zw;
    let n1 = hash21(gpos + vec2<f32>(fract(time) * 73.1, fract(time * 1.37) * 41.7));
    let n2 = hash21(gpos * 1.7 + vec2<f32>(fract(time * 0.71) * 17.3, 5.1));
    c += (n1 - 0.5) * grain + (n2 - 0.5) * grain * 0.55;
    c += (n1 - 0.5) / 255.0;
    c = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));

    if (manual_gamma > 0.5) {
        c = pow(c, vec3<f32>(1.0 / 2.2));
        c += (n1 - 0.5) / 255.0; // display-space dither avoids banding in shadows
        c = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    return vec4<f32>(c, 1.0);
}
