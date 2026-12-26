// QUAZAR — instanced additive star / marker billboards (HDR output).
//
// Billboarding happens in view space so sprites stay round; sizes are
// world-space half-extents (cores are ~0.25 × size) clamped to a minimum pixel
// footprint so distant stars stay visible and crisp.
//
// Styles (StarInstance.style):
//   0 = document star     (hot core + soft halo + 4-point diffraction spikes)
//   1 = date/temporal star (soft orb; ring > 0.5 adds a crisp "today" ring)
//   2 = supernova burst   (expanding shockwave ring; ring = age 0..1)
//   3 = hollow ring/pulse (portal aura, selection marker)
//   4 = soft dust/nebula  (large, ultra-soft sprite)

struct StarParams {
    view: mat4x4<f32>,
    proj: mat4x4<f32>,
    viewport_time: vec4<f32>, // w px, h px, time, temporal_glow
};
@group(0) @binding(0) var<uniform> U: StarParams;

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) color_intensity: vec4<f32>,
    @location(2) params: vec4<f32>, // style, ring, phase, _
};

@vertex
fn vs_main(
    @location(0) corner: vec2<f32>,
    @location(1) pos_size: vec4<f32>,       // xyz = pos, w = size
    @location(2) color_intensity: vec4<f32>, // rgb = color, a = intensity
    @location(3) params: vec4<f32>,         // style, ring, phase, pad
) -> VOut {
    var out: VOut;
    let center_v = U.view * vec4<f32>(pos_size.xyz, 1.0);
    let depth = -center_v.z;
    let style = i32(round(params.x));

    // Projected size of one world unit at this depth (half-height in pixels).
    let px_per_world = U.proj[1][1] * 0.5 * U.viewport_time.y / max(depth, 0.05);
    var min_px = 4.0;
    if (style == 2) {
        min_px = 9.0;
    }
    if (style == 4) {
        min_px = 7.0;
    }
    let size_world = max(pos_size.w, min_px / max(px_per_world, 1e-6));

    var center = center_v;
    center.x += corner.x * size_world;
    center.y += corner.y * size_world;

    var clip = U.proj * center;
    if (depth <= 0.02) {
        // Behind the camera: emit a degenerate off-screen triangle instead of
        // letting the perspective divide wrap coordinates around.
        clip = vec4<f32>(2.0, 2.0, 2.0, 1.0);
    }
    out.clip = clip;
    out.local = corner;
    out.color_intensity = color_intensity;
    out.params = params;
    return out;
}

@fragment
fn fs_main(in: VOut) -> @location(0) vec4<f32> {
    let uv = in.local;
    let r = length(uv);
    if (r > 1.0) {
        discard;
    }
    let style = i32(round(in.params.x));
    let ring = in.params.y;
    let phase = in.params.z;
    let col = in.color_intensity.rgb;
    let intensity = in.color_intensity.w;
    let time = U.viewport_time.z;
    // Fade everything out before r = 1 so sprites never show square edges.
    let edge = 1.0 - smoothstep(0.80, 1.0, r);
    var rgb = vec3<f32>(0.0);

    if (style == 0) {
        // Document star: hot core + soft halo + 4-point diffraction spikes.
        let tw = 0.88 + 0.12 * sin(time * (0.9 + fract(phase) * 1.6) + phase * 24.0);
        let core = exp(-r * r * 55.0) * 3.0;
        let glow = exp(-r * r * 9.0) * 0.70;
        let halo = exp(-r * r * 2.6) * 0.22;
        let sx = abs(uv.x);
        let sy = abs(uv.y);
        let spike_h = exp(-sy * sy * 700.0) * exp(-sx * 3.3);
        let spike_v = exp(-sx * sx * 700.0) * exp(-sy * 3.3);
        let spikes = (spike_h + spike_v) * 1.05;
        rgb = (col * (core + glow) + vec3<f32>(1.0) * core * 0.42 + col * (halo + spikes))
            * edge * intensity * tw;
    } else if (style == 1) {
        // Date / temporal star: softer orb, optional crisp "today" ring.
        let tw = 0.90 + 0.10 * sin(time * 0.8 + phase * 6.2831);
        let core = exp(-r * r * 17.0) * 1.55;
        let glow = exp(-r * r * 4.0) * 0.55;
        rgb = (col * (core + glow) + vec3<f32>(1.0) * core * 0.22) * edge * intensity * tw;
        if (ring > 0.5) {
            let rg = exp(-pow((r - 0.68) / 0.055, 2.0));
            rgb += mix(col, vec3<f32>(1.0), 0.35) * rg * 1.35 * intensity * tw * edge;
        }
    } else if (style == 2) {
        // Supernova burst: expanding shockwave ring, central flash, fading core.
        let age = clamp(ring, 0.0, 1.0);
        let rr = mix(0.10, 0.72, pow(age, 0.55));
        let width = mix(0.045, 0.10, age);
        let shock = exp(-pow((r - rr) / width, 2.0));
        let shock_in = exp(-pow((r - rr * 0.78) / (width * 1.9), 2.0)) * 0.35;
        let flash = exp(-r * r * 16.0) * pow(1.0 - age, 2.0) * 1.8;
        let core = exp(-r * r * 46.0) * (1.0 - age) * 1.2;
        let haze = exp(-r * r * 3.2) * 0.22 * (1.0 - age);
        let fade = 1.0 - smoothstep(0.80, 1.0, age);
        rgb = (col * (shock * 1.9 + shock_in + haze)
            + vec3<f32>(1.0, 0.88, 0.70) * (flash + core)
            + col * shock * shock * 0.7) * edge * intensity * fade;
    } else if (style == 3) {
        // Hollow ring / pulse marker.
        let pulse = 0.85 + 0.15 * sin(time * 2.0 + phase * 6.2831);
        let rr = 0.64 + 0.025 * sin(time * 1.7 + phase * 6.2831);
        let rg = exp(-pow((r - rr) / 0.060, 2.0));
        let inner = exp(-r * r * 5.5) * 0.10;
        rgb = (col * rg * 2.1 + col * inner) * edge * intensity * pulse;
    } else {
        // Style 4: ultra-soft dust / nebula sprite.
        let drift = 0.90 + 0.10 * sin(time * 0.35 + phase * 6.2831);
        let soft = exp(-r * r * 3.6) * edge;
        rgb = col * soft * intensity * 0.55 * drift;
    }

    return vec4<f32>(max(rgb, vec3<f32>(0.0)), 1.0);
}
