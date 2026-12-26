// QUAZAR — additive constellation / link lines (LineList, HDR output).
// Vertex color is (rgb, intensity): the fragment outputs rgb * intensity,
// which is added to the HDR buffer (values > 1 bloom).

struct LineParams {
    view_proj: mat4x4<f32>,
};
@group(0) @binding(0) var<uniform> U: LineParams;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_main(
    @location(0) pos: vec3<f32>,
    @location(1) color: vec4<f32>,
) -> VOut {
    var out: VOut;
    out.pos = U.view_proj * vec4<f32>(pos, 1.0);
    out.color = color;
    return out;
}

@fragment
fn fs_main(in: VOut) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color.rgb * in.color.a, 1.0);
}
