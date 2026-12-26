// QUAZAR — blit the LDR composition texture into the egui render pass.
// Drawn with the egui-supplied viewport (callback rect) and the target format
// of the window surface; no blending, no depth.

@group(0) @binding(0) var ldr_tex: texture_2d<f32>;
@group(0) @binding(1) var lin: sampler;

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

@fragment
fn fs_main(in: VOut) -> @location(0) vec4<f32> {
    let c = textureSampleLevel(ldr_tex, lin, vec2<f32>(in.uv.x, 1.0 - in.uv.y), 0.0);
    return vec4<f32>(c.rgb, 1.0);
}
