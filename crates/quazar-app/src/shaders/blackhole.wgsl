// QUAZAR — analytic Gargantua-style black hole (HDR linear output).
//
// Adapted from the verified prototype shader: shadow, photon ring, turbulent
// accretion disk, lensed upper/lower arcs, Doppler asymmetry and a procedural
// deep-space sky. Camera rays are reconstructed from the real inverse
// view-projection matrix, so orbit / pan / fly-to all work.
//
// Output is linear HDR (no tonemapping, vignette or grain here — those live in
// composite.wgsl after bloom). The equatorial grazing region is filled with a
// smooth disk sample so the near-side and lensed disk images join without the
// dashed seam of the prototype.

struct BhParams {
    inv_view_proj: mat4x4<f32>,
    cam_pos_energy: vec4<f32>,           // xyz = camera position, w = motion energy 0..1
    time_aspect_density_glow: vec4<f32>, // time, aspect, star_density, temporal_glow
    disk_hot: vec4<f32>,
    disk_mid: vec4<f32>,
    disk_cool: vec4<f32>,
    ring: vec4<f32>,
    bg_tint: vec4<f32>,
    nebula_a: vec4<f32>,
    nebula_b: vec4<f32>,
    viewport: vec4<f32>, // render w, render h, 1/w, 1/h
};
@group(0) @binding(0) var<uniform> P: BhParams;

const PI: f32 = 3.14159265;
const R_IN: f32 = 2.7;
const R_OUT: f32 = 12.5;
const B_CRIT: f32 = 2.598;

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

fn hash31(p: vec3<f32>) -> f32 {
    var p3 = fract(p * 0.1031);
    p3 += dot(p3, p3.zyx + 31.32);
    return fract((p3.x + p3.y) * p3.z);
}

fn hash33(p: vec3<f32>) -> vec3<f32> {
    var p3 = fract(p * vec3<f32>(0.1031, 0.1030, 0.0973));
    p3 += dot(p3, p3.yxz + 33.33);
    return fract((p3.xxy + p3.yxx) * p3.zyx);
}

fn noise2(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fbm2(p: vec2<f32>) -> f32 {
    var q = p;
    var amp = 0.5;
    var sum = 0.0;
    for (var i = 0; i < 4; i = i + 1) {
        sum += amp * noise2(q);
        q = q * 2.03 + vec2<f32>(11.7, 5.3);
        amp *= 0.5;
    }
    return sum;
}

// Cheaper 3-octave fbm for the faint background nebula.
fn fbm3(p: vec2<f32>) -> f32 {
    var q = p;
    var amp = 0.5;
    var sum = 0.0;
    for (var i = 0; i < 3; i = i + 1) {
        sum += amp * noise2(q);
        q = q * 2.03 + vec2<f32>(11.7, 5.3);
        amp *= 0.5;
    }
    return sum;
}

// Returns rgb = emitted disk radiance, a = opacity.
fn disk_sample(pos: vec3<f32>, ro: vec3<f32>, time: f32, gain: f32) -> vec4<f32> {
    let r = length(pos.xz);
    if (r < R_IN || r > R_OUT) {
        return vec4<f32>(0.0);
    }
    let t = (r - R_IN) / (R_OUT - R_IN);
    let ang = time * 2.2 / pow(r, 1.35);
    let ca = cos(ang);
    let sa = sin(ang);
    let q = vec2<f32>(ca * pos.x - sa * pos.z, sa * pos.x + ca * pos.z);
    let n_big = fbm2(q * 0.95 + vec2<f32>(1.3, time * 0.015));
    let n_streak = fbm2(vec2<f32>(q.x * 2.6, q.y * 0.7) + vec2<f32>(7.1, 2.4));
    let n_ring = fbm2(vec2<f32>(r * 2.2, 0.4) + vec2<f32>(0.0, time * 0.02));
    let fine = noise2(q * 5.5 + vec2<f32>(0.0, time * 0.05));
    let turb = n_big * 0.55 + n_streak * 0.35 + n_ring * 0.28;
    let inner_boost = exp(-t * 3.2) * 1.7;
    let rim = exp(-pow((r - R_IN - 0.12) / 0.20, 2.0)) * 2.6;
    let outer_fade = (1.0 - smoothstep(0.58, 1.0, t)) * smoothstep(0.0, 0.05, t);
    let dens = (0.30 + 1.35 * turb + 0.30 * fine) * outer_fade;

    let hot = P.disk_hot.rgb;
    let mid = P.disk_mid.rgb;
    let cool = P.disk_cool.rgb;
    let c1 = mix(mid, hot, exp(-t * 2.8));
    let col = mix(cool, c1, 1.0 - smoothstep(0.12, 0.80, t));

    let vel = normalize(vec3<f32>(-pos.z, 0.0, pos.x));
    let to_rel = ro - pos;
    let to_cam = to_rel / max(length(to_rel), 1e-4);
    let beaming = dot(vel, to_cam);
    let dopp = clamp(1.0 + 0.9 * beaming, 0.30, 2.3);
    // Palette-aware redshift (outer/cool side) ↔ blueshift (approaching side).
    let red_shift = mix(mid, vec3<f32>(1.0, 0.36, 0.18), 0.40) * 0.85;
    let blue_shift = mix(hot, vec3<f32>(0.72, 0.86, 1.25), 0.45);
    let dopp_col = mix(red_shift, blue_shift, smoothstep(-0.5, 0.5, beaming));

    let lum = dens * (0.34 + inner_boost * 0.45 + rim) * dopp * gain;
    return vec4<f32>(col * dopp_col * lum, clamp(dens * 0.85, 0.0, 0.95));
}

fn background(rd: vec3<f32>, density: f32, time: f32) -> vec3<f32> {
    let d = clamp(density, 0.0, 1.0);
    var col = P.bg_tint.rgb * (0.35 + 0.65 * smoothstep(0.0, 0.25, d));
    if (d > 0.001) {
        // two shells of procedural stars in direction space
        for (var l = 0; l < 2; l = l + 1) {
            let fl = f32(l);
            let scale = 70.0 + fl * 55.0;
            let p = rd * scale;
            let cell = floor(p);
            let f = fract(p);
            let rnd = hash33(cell + vec3<f32>(fl * 13.7, 3.1, 7.7));
            let star_pos = 0.25 + 0.5 * rnd;
            let dd = length(f - star_pos);
            let thresh = mix(0.42, 0.12, d);
            let exists = step(thresh, hash31(cell + vec3<f32>(fl * 5.3 + 2.0, 9.1, 1.7)));
            let size = mix(0.035, 0.075, rnd.x) * (1.0 + 0.15 * (1.0 - fl));
            let core = 1.0 - smoothstep(0.0, size, dd);
            let halo = (1.0 - smoothstep(0.0, size * 4.0, dd)) * 0.22;
            let twinkle = 0.75 + 0.25 * sin(time * (0.7 + rnd.y * 2.0) + rnd.z * 30.0);
            let cool_star = mix(
                vec3<f32>(0.65, 0.80, 1.25),
                P.disk_hot.rgb * 0.8 + vec3<f32>(0.2),
                0.25
            );
            let warm_star = mix(
                vec3<f32>(1.35, 0.92, 0.55),
                P.disk_mid.rgb * 0.7 + vec3<f32>(0.3),
                0.35
            );
            let tint = mix(cool_star, warm_star, smoothstep(0.35, 0.95, rnd.y));
            col += tint * (core * 2.6 + halo) * exists * twinkle * (0.55 + 0.9 * rnd.z)
                * (0.5 + 0.5 * d);
        }
        // Faint nebula / dust (skipped at very low density to save GPU time).
        if (d > 0.02) {
            let sp = rd.xz / (abs(rd.y) + 0.55);
            let n = fbm3(sp * 1.2 + vec2<f32>(3.0, 1.0));
            let neb = pow(max(n, 0.0), 2.5) * d;
            col += P.nebula_a.rgb * neb * 0.55;
            col += P.nebula_b.rgb * pow(max(fbm3(sp * 2.3 + vec2<f32>(9.0, 4.0)), 0.0), 3.0)
                * d * 0.35;
        }
    }
    return col;
}

@fragment
fn fs_main(in: VOut) -> @location(0) vec4<f32> {
    let time = P.time_aspect_density_glow.x;
    let aspect = P.time_aspect_density_glow.y;
    let density = P.time_aspect_density_glow.z;
    let glow = P.time_aspect_density_glow.w;
    let ro = P.cam_pos_energy.xyz;
    let energy = P.cam_pos_energy.w;

    // World-space ray from the camera through this pixel (far plane at depth 1).
    let ndc = vec2<f32>((in.uv.x * 2.0 - 1.0) * aspect, in.uv.y * 2.0 - 1.0);
    let far_h = P.inv_view_proj * vec4<f32>(ndc, 1.0, 1.0);
    let far_w = far_h.xyz / far_h.w;
    let rd = normalize(far_w - ro);

    // Camera-driven subtle disk brightness: closer camera + faster motion glow slightly more.
    let cam_dist = length(ro);
    let gain = (1.0 + 0.10 * (1.0 - smoothstep(9.0, 38.0, cam_dist)))
        * (1.0 + 0.16 * clamp(energy, 0.0, 1.0))
        * (1.0 + 0.05 * clamp(glow, 0.0, 1.0));

    let hvec = cross(ro, rd);
    let b = length(hvec);
    let t0 = -dot(ro, rd);
    let p = ro + rd * t0;

    // Near-side disk: the unbent ray crosses the equatorial plane at t1.
    // The analytic model uses the straight-ray crossing before closest approach
    // and the gravitationally lensed crossing after it. A hard `t1 < t0` test
    // left a thin dashed seam across the disk at p.y = 0; instead we crossfade
    // both images over a narrow band of CROSS world units along the ray, and
    // add a wide grazing sample at the end of the shader.
    const CROSS: f32 = 1.6;
    let ayd = abs(rd.y);
    let w_ay = smoothstep(0.0, 0.03, ayd);
    var t1 = 0.0;
    var have_t1 = false;
    var g = 0.0; // > 0: plane crossing happens before closest approach
    if (ayd > 1e-4) {
        t1 = -ro.y / rd.y;
    }
    var fg = vec4<f32>(0.0);
    if (t1 > 0.05) {
        have_t1 = true;
        g = t0 - t1;
        let pos1 = ro + rd * t1;
        let w_fg = smoothstep(-CROSS, 0.0, g);
        fg = disk_sample(pos1, ro, time, gain) * w_fg * w_ay;
    }

    var back = vec3<f32>(0.0);
    let ring_col = mix(P.ring.rgb, P.disk_hot.rgb, 0.25);
    let halo_col = mix(P.disk_mid.rgb, P.ring.rgb, 0.35);

    if (b < B_CRIT) {
        // Shadow interior: pure dark, photon ring at the critical impact parameter.
        let ring = exp(-pow((b - (B_CRIT - 0.035)) / 0.050, 2.0));
        let glow_r = exp(-abs(b - (B_CRIT - 0.12)) * 14.0) * 0.10;
        let halo = exp(-(B_CRIT - b) * 7.0) * 0.025;
        let flick = 0.78 + 0.22 * fbm2(vec2<f32>(atan2(p.y, p.x) * 2.5, b * 4.0 - time * 0.25));
        back = ring_col * (ring * 2.4 + glow_r + halo) * flick;
    } else {
        // Light bending outside the photon sphere: deflect the ray and sample sky + far disk.
        let defl = min(2.0 / max(b, B_CRIT), 2.35);
        let pn = normalize(p);
        let rd2 = normalize(rd - pn * defl);
        var bg = background(rd2, density, time);
        let ayd2 = abs(rd2.y);
        if (ayd2 > 1e-4) {
            let t2 = -p.y / rd2.y;
            if (t2 >= 0.0 && t2 < 40.0) {
                let pos2 = p + rd2 * t2;
                // Complementary weight to w_fg: full lensed image after the
                // crossfade band, smoothly handing over to the near-side disk.
                var w_lens = 1.0;
                if (have_t1) {
                    w_lens = 1.0 - smoothstep(-CROSS, 0.0, g);
                }
                let w_tail = 1.0 - smoothstep(28.0, 40.0, t2);
                let w2 = w_lens * smoothstep(0.0, 0.035, ayd2) * w_tail;
                let d2 = disk_sample(pos2, ro, time, gain) * w2;
                if (d2.a > 0.0) {
                    bg = bg * (1.0 - d2.a * 0.8) + d2.rgb;
                }
            }
        }
        let halo = exp(-(b - B_CRIT) * 2.4) * 0.55;
        back = bg + halo_col * halo * 0.55 * gain;
    }

    var col = back * (1.0 - fg.a * 0.82) + fg.rgb;

    // Wide grazing fill: rays whose closest approach skims the equatorial plane
    // travel through a long path of disk material. This soft (~10 px) gaussian
    // at p.y = 0 smooths the hand-off between the near-side and lensed images.
    let graze = exp(-abs(p.y) * 2.6);
    if (graze > 0.01) {
        let gp = vec3<f32>(p.x, 0.0, p.z);
        let dg = disk_sample(gp, ro, time, gain);
        if (dg.a > 0.0) {
            col += dg.rgb * graze * 0.30;
            col += ring_col * dg.a * graze * 0.05;
        }
    }

    // Gentle global breathing with temporal_glow.
    col *= 1.0 + 0.06 * clamp(glow, 0.0, 1.0);

    // Guard against degenerate rays (NaN / negative HDR).
    if (!(col.r == col.r) || !(col.g == col.g) || !(col.b == col.b)) {
        col = vec3<f32>(0.0);
    }
    col = max(col, vec3<f32>(0.0));
    return vec4<f32>(col, 1.0);
}
