//! Embedded Sculta GLB models: parse once at startup, upload to GPU buffers.
//!
//! All six GLBs are compiled into the binary with `include_bytes!`, so the
//! installed executable is self-contained (no asset directory lookup at runtime).
//!
//! Sculta exports Y-up scenes (`sculta_yup: true`) with baked/atomic node
//! transforms, POSITION + NORMAL accessors, `baseColorFactor` per material and
//! optional `emissiveFactor` + `KHR_materials_emissive_strength`. We bake node
//! transforms, base color and material emissive into one interleaved vertex
//! stream per model. If parsing ever fails we log a warning and fall back to a
//! tiny procedural sphere so the app keeps rendering.

use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Mat4, Vec3};
use log::{info, warn};
use wgpu::util::DeviceExt;

use crate::scene3d::ModelKind;

/// Interleaved model vertex: position, normal, linear base color, baked emissive.
///
/// Per-instance `tint` / `emissive` from [`crate::scene3d::MeshInstance`] modulate
/// these in `mesh.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct MeshVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 3],
    /// Material emissive (`emissiveFactor * KHR_materials_emissive_strength`), 0 if none.
    pub emissive: [f32; 3],
}

/// Per-instance GPU data for `mesh.wgsl` (96 bytes, 16-byte aligned).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct MeshGpuInstance {
    pub model: [[f32; 4]; 4],
    pub tint: [f32; 4],
    pub emissive: [f32; 4],
}

/// CPU-side parsed geometry ready for GPU upload.
#[derive(Clone, Debug, Default)]
pub struct CpuModel {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
}

impl CpuModel {
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }
}

/// GPU buffers for one model.
pub struct GpuModel {
    pub vertices: wgpu::Buffer,
    pub indices: wgpu::Buffer,
    pub index_count: u32,
}

/// All embedded models, indexed by [`ModelKind::index`].
pub struct ModelStore {
    models: Vec<GpuModel>,
}

impl ModelStore {
    /// Parse and upload every embedded model. Logs one info line per model.
    pub fn load(device: &wgpu::Device, _queue: &wgpu::Queue) -> Self {
        let mut models = Vec::with_capacity(ModelKind::ALL.len());
        for kind in ModelKind::ALL {
            let bytes = embedded_glb(kind);
            let cpu = match parse_glb(bytes) {
                Ok(m) if !m.indices.is_empty() => m,
                Ok(_) => {
                    warn!(
                        "model {} ({}) contained no triangle geometry; using fallback sphere",
                        kind.label(),
                        kind.asset_name()
                    );
                    fallback_model(kind)
                }
                Err(err) => {
                    warn!(
                        "model {} ({}) failed to parse ({err}); using fallback sphere",
                        kind.label(),
                        kind.asset_name()
                    );
                    fallback_model(kind)
                }
            };
            info!(
                "loaded model {} ({}) — {} vertices, {} triangles",
                kind.label(),
                kind.asset_name(),
                cpu.vertices.len(),
                cpu.triangle_count()
            );
            let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(kind.asset_name()),
                contents: bytemuck::cast_slice(&cpu.vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
            let indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(kind.asset_name()),
                contents: bytemuck::cast_slice(&cpu.indices),
                usage: wgpu::BufferUsages::INDEX,
            });
            models.push(GpuModel {
                vertices,
                indices,
                index_count: cpu.indices.len() as u32,
            });
        }
        Self { models }
    }

    /// Model for `kind` (panics only if `ModelStore::load` was bypassed).
    #[allow(dead_code)]
    pub fn get(&self, kind: ModelKind) -> &GpuModel {
        &self.models[kind.index()]
    }

    /// Model by dense [`ModelKind::index`] (used by the draw loop after batching).
    pub fn get_index(&self, index: usize) -> &GpuModel {
        &self.models[index]
    }
}

/// Raw embedded GLB bytes for each [`ModelKind`].
pub fn embedded_glb(kind: ModelKind) -> &'static [u8] {
    match kind {
        ModelKind::PlanetTerran => include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/models/planet_terran.glb"
        )),
        ModelKind::PlanetRinged => include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/models/planet_ringed.glb"
        )),
        ModelKind::Comet => include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/models/comet.glb"
        )),
        ModelKind::Beacon => include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/models/beacon.glb"
        )),
        ModelKind::PortalStation => include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/models/portal_station.glb"
        )),
        ModelKind::QuazarEmblem => include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/models/quazar_emblem.glb"
        )),
    }
}

/// Parse a binary glTF (GLB) from memory into interleaved [`MeshVertex`]es.
///
/// Only triangle primitives of the default scene are read (our Sculta exports
/// contain nothing else). Node transforms are baked into vertex positions and
/// normals (inverse-transpose for normals). Missing normals are computed
/// smoothly from the triangles; missing materials default to warm gray.
pub fn parse_glb(bytes: &[u8]) -> Result<CpuModel, String> {
    let gltf = gltf::Gltf::from_slice(bytes).map_err(|e| format!("glTF parse error: {e:?}"))?;
    let blob = gltf
        .blob
        .as_deref()
        .ok_or_else(|| "GLB has no binary chunk".to_string())?;
    let doc = &gltf.document;
    let scene = doc
        .default_scene()
        .or_else(|| doc.scenes().next())
        .ok_or_else(|| "glTF has no scene".to_string())?;

    let mut out = CpuModel::default();
    for node in scene.nodes() {
        collect_node(&node, Mat4::IDENTITY, blob, &mut out);
    }
    if out.vertices.is_empty() || out.indices.is_empty() {
        return Err("no triangle primitives found".to_string());
    }
    // Keep whole triangles only.
    let n = out.indices.len() - out.indices.len() % 3;
    out.indices.truncate(n);
    Ok(out)
}

fn collect_node(node: &gltf::Node<'_>, parent: Mat4, blob: &[u8], out: &mut CpuModel) {
    let local = Mat4::from_cols_array_2d(&node.transform().matrix());
    let world = parent * local;
    let linear = Mat3::from_mat4(world);
    let normal_mat = if linear.determinant().abs() > 1e-12 {
        linear.inverse().transpose()
    } else {
        Mat3::IDENTITY
    };

    if let Some(mesh) = node.mesh() {
        for prim in mesh.primitives() {
            if prim.mode() != gltf::mesh::Mode::Triangles {
                continue;
            }
            let reader = prim.reader(|b| if b.index() == 0 { Some(blob) } else { None });
            let Some(pos_iter) = reader.read_positions() else {
                continue;
            };
            let positions: Vec<[f32; 3]> = pos_iter.collect();
            if positions.is_empty() {
                continue;
            }
            let raw_indices: Vec<u32> = match reader.read_indices() {
                Some(it) => it.into_u32().collect(),
                None => (0..positions.len() as u32).collect(),
            };
            let vertex_count = positions.len();
            let indices: Vec<u32> = raw_indices
                .as_chunks::<3>()
                .0
                .iter()
                .filter(|t| t.iter().all(|&i| (i as usize) < vertex_count))
                .flatten()
                .copied()
                .collect();
            if indices.is_empty() {
                continue;
            }
            let normals: Vec<[f32; 3]> = match reader.read_normals() {
                Some(it) => {
                    let v: Vec<[f32; 3]> = it.collect();
                    if v.len() == vertex_count {
                        v
                    } else {
                        compute_normals(&positions, &indices)
                    }
                }
                None => compute_normals(&positions, &indices),
            };

            let material = prim.material();
            let base = material.pbr_metallic_roughness().base_color_factor();
            let color = [
                base[0].clamp(0.0, 4.0),
                base[1].clamp(0.0, 4.0),
                base[2].clamp(0.0, 4.0),
            ];
            let ef = material.emissive_factor();
            let strength = material.emissive_strength().unwrap_or(1.0).clamp(0.0, 4.0);
            let emissive = [
                (ef[0] * strength).clamp(0.0, 6.0),
                (ef[1] * strength).clamp(0.0, 6.0),
                (ef[2] * strength).clamp(0.0, 6.0),
            ];

            let base_index = out.vertices.len() as u32;
            out.vertices.reserve(vertex_count);
            for (i, p) in positions.iter().enumerate() {
                let wp = world.transform_point3(Vec3::from_array(*p));
                let wn = (normal_mat * Vec3::from_array(normals[i])).normalize_or_zero();
                let normal = if wn.length_squared() > 0.5 {
                    wn.to_array()
                } else {
                    [0.0, 1.0, 0.0]
                };
                out.vertices.push(MeshVertex {
                    pos: wp.to_array(),
                    normal,
                    color,
                    emissive,
                });
            }
            out.indices
                .extend(indices.into_iter().map(|i| i + base_index));
        }
    }

    for child in node.children() {
        collect_node(&child, world, blob, out);
    }
}

/// Area-weighted smooth vertex normals for indexed triangles.
fn compute_normals(positions: &[[f32; 3]], indices: &[u32]) -> Vec<[f32; 3]> {
    let mut acc = vec![Vec3::ZERO; positions.len()];
    for tri in indices.as_chunks::<3>().0 {
        let [i0, i1, i2] = *tri;
        let (i0, i1, i2) = (i0 as usize, i1 as usize, i2 as usize);
        let a = Vec3::from_array(positions[i0]);
        let b = Vec3::from_array(positions[i1]);
        let c = Vec3::from_array(positions[i2]);
        let n = (b - a).cross(c - a);
        acc[i0] += n;
        acc[i1] += n;
        acc[i2] += n;
    }
    acc.into_iter()
        .map(|n| {
            let v = n.normalize_or_zero();
            if v.length_squared() > 0.5 {
                v.to_array()
            } else {
                [0.0, 1.0, 0.0]
            }
        })
        .collect()
}

/// Minimal procedural stand-in used only if a GLB fails to parse: a small
/// lat/long sphere (stretched for the comet) with kind-appropriate colors.
fn fallback_model(kind: ModelKind) -> CpuModel {
    let (color, emissive, scale, offset): ([f32; 3], [f32; 3], Vec3, Vec3) = match kind {
        ModelKind::PlanetTerran => ([0.08, 0.32, 0.55], [0.0, 0.0, 0.0], Vec3::ONE, Vec3::ZERO),
        ModelKind::PlanetRinged => (
            [0.70, 0.50, 0.30],
            [0.0, 0.0, 0.0],
            Vec3::splat(1.1),
            Vec3::ZERO,
        ),
        ModelKind::Comet => (
            [0.45, 0.80, 1.0],
            [0.20, 0.42, 0.55],
            Vec3::new(1.1, 0.30, 0.30),
            Vec3::new(0.45, 0.0, 0.0),
        ),
        ModelKind::Beacon => (
            [0.85, 0.70, 0.40],
            [0.30, 0.25, 0.12],
            Vec3::new(0.22, 0.60, 0.22),
            Vec3::ZERO,
        ),
        ModelKind::PortalStation => (
            [0.80, 0.52, 0.24],
            [0.15, 0.10, 0.04],
            Vec3::new(1.0, 0.25, 1.0),
            Vec3::ZERO,
        ),
        ModelKind::QuazarEmblem => (
            [0.10, 0.10, 0.12],
            [0.10, 0.08, 0.05],
            Vec3::ONE,
            Vec3::ZERO,
        ),
    };

    let (rings, segs) = (10u32, 18u32);
    let mut vertices = Vec::new();
    for r in 0..=rings {
        let v = r as f32 / rings as f32;
        let phi = v * std::f32::consts::PI;
        let (sp, cp) = phi.sin_cos();
        for s in 0..=segs {
            let u = s as f32 / segs as f32;
            let theta = u * std::f32::consts::TAU;
            let (st, ct) = theta.sin_cos();
            let n = Vec3::new(sp * ct, cp, sp * st);
            let p = n * scale + offset;
            vertices.push(MeshVertex {
                pos: p.to_array(),
                normal: n.to_array(),
                color,
                emissive,
            });
        }
    }
    let stride = segs + 1;
    let mut indices = Vec::new();
    for r in 0..rings {
        for s in 0..segs {
            let a = r * stride + s;
            let b = a + stride;
            indices.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    CpuModel { vertices, indices }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertex_and_instance_sizes() {
        assert_eq!(std::mem::size_of::<MeshVertex>(), 48);
        assert_eq!(std::mem::size_of::<MeshGpuInstance>(), 96);
    }

    #[test]
    fn all_embedded_models_parse_with_geometry() {
        for kind in ModelKind::ALL {
            let bytes = embedded_glb(kind);
            assert!(
                bytes.len() > 1000,
                "{} is suspiciously small",
                kind.asset_name()
            );
            let cpu = parse_glb(bytes)
                .unwrap_or_else(|e| panic!("{} failed to parse: {e}", kind.asset_name()));
            assert!(
                cpu.vertices.len() > 16 && cpu.triangle_count() > 16,
                "{} parsed almost empty",
                kind.asset_name()
            );
            assert_eq!(cpu.indices.len() % 3, 0);
            // All vertices must be finite and normals unit-ish.
            for v in &cpu.vertices {
                assert!(v.pos.iter().all(|c| c.is_finite()));
                assert!(v.normal.iter().all(|c| c.is_finite()));
                let len = (v.normal[0] * v.normal[0]
                    + v.normal[1] * v.normal[1]
                    + v.normal[2] * v.normal[2])
                    .sqrt();
                assert!(len > 0.9 && len < 1.1, "normal not normalized: {len}");
            }
            // Indices in range.
            let n = cpu.vertices.len() as u32;
            assert!(cpu.indices.iter().all(|&i| i < n));
        }
    }

    #[test]
    fn known_model_stats_and_orientation() {
        // Counts taken from the generated Sculta GLBs after baking node
        // instancing (e.g. planet_terran reuses the ice-cap mesh at both poles,
        // portal_station reuses node/spoke meshes) — a sanity check that the
        // embedded bytes are the real assets, not fallbacks.
        let terran = parse_glb(embedded_glb(ModelKind::PlanetTerran)).unwrap();
        assert_eq!(terran.triangle_count(), 6944);
        let ringed = parse_glb(embedded_glb(ModelKind::PlanetRinged)).unwrap();
        assert_eq!(ringed.triangle_count(), 7600);
        let comet = parse_glb(embedded_glb(ModelKind::Comet)).unwrap();
        assert_eq!(comet.triangle_count(), 2794);
        let beacon = parse_glb(embedded_glb(ModelKind::Beacon)).unwrap();
        assert_eq!(beacon.triangle_count(), 2100);
        let portal = parse_glb(embedded_glb(ModelKind::PortalStation)).unwrap();
        assert_eq!(portal.triangle_count(), 6716);
        let emblem = parse_glb(embedded_glb(ModelKind::QuazarEmblem)).unwrap();
        assert_eq!(emblem.triangle_count(), 7568);

        // Sculta models are Y-up: terran radius ≈ 1.0 on all axes.
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for v in &terran.vertices {
            let p = Vec3::from_array(v.pos);
            min = min.min(p);
            max = max.max(p);
        }
        assert!(
            (max.y - min.y - 2.0).abs() < 0.15,
            "terran height {min:?}..{max:?}"
        );
        assert!(
            (max.x - min.x - 2.0).abs() < 0.15,
            "terran width {min:?}..{max:?}"
        );

        // Comet tail extends along +X (x max well above x min).
        let mut cx0 = f32::INFINITY;
        let mut cx1 = f32::NEG_INFINITY;
        for v in &comet.vertices {
            cx0 = cx0.min(v.pos[0]);
            cx1 = cx1.max(v.pos[0]);
        }
        assert!(
            cx1 > 1.2 && cx0 > -0.8 && cx1 - cx0 > 1.6,
            "comet x range {cx0}..{cx1}"
        );
    }

    #[test]
    fn bad_input_returns_error_and_fallback_is_valid() {
        assert!(parse_glb(b"not a glb").is_err());
        for kind in ModelKind::ALL {
            let fb = fallback_model(kind);
            assert!(fb.triangle_count() > 20);
            assert!(fb
                .vertices
                .iter()
                .all(|v| v.pos.iter().all(|c| c.is_finite())));
        }
    }
}
