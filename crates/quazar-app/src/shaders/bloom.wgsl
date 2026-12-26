// QUAZAR — bloom prefilter (bright pass) and downsample chain.
//
// Fullscreen-UV convention used across the renderer: every fullscreen vertex
// shader emits uv = xy where uv.y = 0 is NDC bottom; passes that sample an
// offscreen texture therefore flip v. Four-tap bilinear box filters give a
// smooth tent/box downsample for 2x reductions.

struct BloomParams {
    // xy = 1 / source size in texels, z = bright threshold, w = softness
    data: vec4<f32>,
};
@group(0) @binding(0) var<uniform> B: BloomParams;
@group(0) @binding(1) var src_tex: texture_2d<f32>;
@group(0) @binding(2) var lin: sampler;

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

fn bright(c: vec3<f32>, threshold: f32, soft: f32) -> vec3<f32> {
    let lum = max(c.r, max(c.g, c.b));
    let k = max(lum - threshold, 0.0);
    // Soft rolloff: dim pixels below threshold vanish, HDR highlights survive.
    let w = k / (k + soft + 1e-4);
    return c * w;
}

// Bright pass + 2x downsample: HDR scene -> bloom mip 0 (half resolution).
@fragment
fn fs_bright(in: VOut) -> @location(0) vec4<f32> {
    let uv = vec2<f32>(in.uv.x, 1.0 - in.uv.y);
    let t = B.data.xy;
    let c = (textureSampleLevel(src_tex, lin, uv + t * vec2<f32>(-0.5, -0.5), 0.0)
        + textureSampleLevel(src_tex, lin, uv + t * vec2<f32>(0.5, -0.5), 0.0)
        + textureSampleLevel(src_tex, lin, uv + t * vec2<f32>(-0.5, 0.5), 0.0)
        + textureSampleLevel(src_tex, lin, uv + t * vec2<f32>(0.5, 0.5), 0.0)).rgb * 0.25;
    let b = bright(c, B.data.z, B.data.w);
    return vec4<f32>(b, 1.0);
}

// Plain 2x downsample between bloom mips.
@fragment
fn fs_down(in: VOut) -> @location(0) vec4<f32> {
    let uv = vec2<f32>(in.uv.x, 1.0 - in.uv.y);
    let t = 1.0 / vec2<f32>(textureDimensions(src_tex, 0));
    let c = (textureSampleLevel(src_tex, lin, uv + t * vec2<f32>(-0.5, -0.5), 0.0)
        + textureSampleLevel(src_tex, lin, uv + t * vec2<f32>(0.5, -0.5), 0.0)
        + textureSampleLevel(src_tex, lin, uv + t * vec2<f32>(-0.5, 0.5), 0.0)
        + textureSampleLevel(src_tex, lin, uv + t * vec2<f32>(0.5, 0.5), 0.0)).rgb * 0.25;
    return vec4<f32>(max(c, vec3<f32>(0.0)), 1.0);
}
