use std::collections::BTreeMap;

use crate::math::{
    Mat4, UE3_TO_METERS, Vec3, f16_to_f32, ue3_dir_to_gl, ue3_matrix_to_gl, ue3_pos_to_gl,
    ue3_rotator_to_quat,
};
use crate::ue3::props::{
    get_array, get_bool, get_float, get_object, get_rotator, get_struct, get_vec3,
    parse_object_props,
};
use crate::ue3::{Package, read_bulk_array, read_bulk_inline, to_usize};
use crate::{Error, Reader};

const MAX_ELEMENTS: u32 = 256;
const MAX_LODS: u32 = 16;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeshVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 3],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelDirLight {
    /// Unit direction pointing TOWARD the light source in GL space.
    pub dir: [f32; 3],
    pub color: [f32; 3],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelPointLight {
    pub pos: [f32; 3],
    pub radius: f32,
    pub color: [f32; 3],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeshSection {
    pub material_ref: i32,
    pub material_index: u32,
    pub first_index: u32,
    pub index_count: u32,
}

#[derive(Debug, Clone)]
pub struct ParsedStaticMesh {
    pub name: String,
    pub bounds_center: [f32; 3],
    pub bounds_extent: [f32; 3],
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u16>,
    pub sections: Vec<MeshSection>,
}

#[derive(Debug, Clone)]
pub struct LevelInstance {
    pub static_mesh_export: usize,
    pub material_overrides: Vec<i32>,
    pub local_to_world: Mat4,
}

#[derive(Debug, Clone)]
pub struct LevelScene {
    pub meshes: Vec<(usize, ParsedStaticMesh)>,
    pub instances: Vec<LevelInstance>,
    pub stage_center: [f32; 3],
    pub floor_y: f32,
    pub dir_light: Option<LevelDirLight>,
    pub point_lights: Vec<LevelPointLight>,
}

pub(crate) fn unpack_packed_normal(bytes: [u8; 4]) -> [f32; 3] {
    let v = Vec3::new(
        (f32::from(bytes[0]) / 127.5) - 1.0,
        (f32::from(bytes[1]) / 127.5) - 1.0,
        (f32::from(bytes[2]) / 127.5) - 1.0,
    )
    .normalize_or_zero();
    if v == Vec3::ZERO {
        [0.0, 0.0, 1.0]
    } else {
        v.0
    }
}

pub fn parse_static_mesh(
    pkg: &Package,
    pkg_bytes: &[u8],
    export_idx: usize,
) -> Result<ParsedStaticMesh, Error> {
    let export = pkg
        .exports
        .get(export_idx)
        .ok_or_else(|| Error::new(format!("StaticMesh export {export_idx} out of bounds")))?;
    let (_, end) = export.byte_range(pkg_bytes.len())?;
    let (_props, after_props) = parse_object_props(pkg, pkg_bytes, export, false)?;

    let mut r = Reader::new(&pkg_bytes[after_props..end]);

    // FBoxSphereBounds: Origin(12) + BoxExtent(12) + SphereRadius(4)
    let bx = r.read_f32()?;
    let by = r.read_f32()?;
    let bz = r.read_f32()?;
    let ex = r.read_f32()?;
    let ey = r.read_f32()?;
    let ez = r.read_f32()?;
    let _radius = r.read_f32()?;
    let _body_setup = r.read_i32()?;

    // kDOPTreeNew: RootBound(24) + Nodes bulk array + Triangles bulk array
    r.skip(24)?;
    let _ = read_bulk_array(&mut r)?;
    let _ = read_bulk_array(&mut r)?;

    let _internal_version = r.read_i32()?;
    let lod_count = r.read_u32()?;
    if lod_count == 0 || lod_count > MAX_LODS {
        return Err(Error::new(format!(
            "StaticMesh '{}' invalid LOD count {lod_count}",
            export.name
        )));
    }

    // Parse LOD0 only.
    let _ = read_bulk_inline(&mut r)?; // RawTriangles
    let elem_count = r.read_u32()?;
    if elem_count > MAX_ELEMENTS {
        return Err(Error::new(format!(
            "StaticMesh '{}' invalid element count {elem_count}",
            export.name
        )));
    }

    let mut sections = Vec::with_capacity(elem_count as usize);
    for _ in 0..elem_count {
        let material_ref = r.read_i32()?;
        r.skip(12)?; // EnableCollision, OldEnableCollision, bEnableShadowCasting
        let first_index = r.read_u32()?;
        let num_tris = r.read_u32()?;
        r.skip(8)?; // MinVertexIndex, MaxVertexIndex
        let material_index = r.read_i32()?.max(0) as u32;
        let frag_count = to_usize(r.read_u32()?)?;
        let frag_bytes = frag_count
            .checked_mul(8)
            .ok_or_else(|| Error::new("StaticMesh fragments overflow"))?;
        r.skip(frag_bytes)?;
        let _load_platform_data = r.read_u8()?;

        if num_tris > 0 {
            sections.push(MeshSection {
                material_ref,
                material_index,
                first_index,
                index_count: num_tris.saturating_mul(3),
            });
        }
    }

    // PositionVertexBuffer: Stride(4), NumVertices(4), BulkArray
    let _pos_stride = r.read_u32()?;
    let pos_num_verts = r.read_u32()?;
    let (pos_elem_sz, pos_cnt, pos_bytes) = read_bulk_array(&mut r)?;
    if pos_elem_sz < 12 || pos_cnt != pos_num_verts {
        return Err(Error::new(format!(
            "StaticMesh '{}' invalid PositionVertexBuffer ({pos_cnt}x{pos_elem_sz})",
            export.name
        )));
    }

    // StaticMeshVertexBuffer: NumTexCoords(4), Stride(4), NumVertices(4), FullPrecisionUVs(4), BulkArray
    let num_tex_coords = r.read_u32()?;
    let _vb_stride = r.read_u32()?;
    let vb_num_verts = r.read_u32()?;
    let full_precision_uvs = r.read_u32()? != 0;
    let (vb_elem_sz, vb_cnt, vb_bytes) = read_bulk_array(&mut r)?;
    if vb_cnt != pos_cnt || vb_cnt != vb_num_verts || vb_elem_sz < 8 {
        return Err(Error::new(format!(
            "StaticMesh '{}' invalid StaticMeshVertexBuffer ({vb_cnt}x{vb_elem_sz})",
            export.name
        )));
    }

    // ColorVertexBuffer: Stride(4), NumVertices(4), optional BulkArray if NumVertices > 0
    let _col_stride = r.read_u32()?;
    let col_num_verts = r.read_u32()?;
    let col_data = if col_num_verts > 0 {
        let (col_elem_sz, col_cnt, col_bytes) = read_bulk_array(&mut r)?;
        if col_cnt == pos_cnt && col_elem_sz >= 4 {
            Some((to_usize(col_elem_sz)?, col_bytes))
        } else {
            None
        }
    } else {
        None
    };

    let _lod_num_verts = r.read_u32()?;
    let (idx_elem_sz, idx_cnt, idx_bytes) = read_bulk_array(&mut r)?;
    if idx_elem_sz != 2 && idx_elem_sz != 4 {
        return Err(Error::new(format!(
            "StaticMesh '{}' unsupported index elem size {idx_elem_sz}",
            export.name
        )));
    }

    let nverts = to_usize(pos_cnt)?;
    let mut vertices = Vec::with_capacity(nverts);
    let pos_step = to_usize(pos_elem_sz)?;
    let vb_step = to_usize(vb_elem_sz)?;
    let uv_size = if full_precision_uvs { 8 } else { 4 };

    // Check if vertex colors carry meaningful lighting/AO (skip all-black channel masks).
    let use_vertex_colors = col_data.is_some_and(|(cstep, cbytes)| {
        let samples = nverts.min(64);
        if samples == 0 {
            return false;
        }
        let sum: f32 = (0..samples)
            .map(|i| {
                let co = i * cstep;
                (f32::from(cbytes[co]) + f32::from(cbytes[co + 1]) + f32::from(cbytes[co + 2]))
                    / (3.0 * 255.0)
            })
            .sum();
        sum / samples as f32 > 0.12
    });

    for i in 0..nverts {
        let po = i * pos_step;
        let px = f32::from_le_bytes(pos_bytes[po..po + 4].try_into().unwrap());
        let py = f32::from_le_bytes(pos_bytes[po + 4..po + 8].try_into().unwrap());
        let pz = f32::from_le_bytes(pos_bytes[po + 8..po + 12].try_into().unwrap());

        let vo = i * vb_step;
        let tz = [
            vb_bytes[vo + 4],
            vb_bytes[vo + 5],
            vb_bytes[vo + 6],
            vb_bytes[vo + 7],
        ];
        let n_ue = unpack_packed_normal(tz);

        let uv = if num_tex_coords > 0 && vb_step >= 8 + uv_size {
            if full_precision_uvs {
                let u = f32::from_le_bytes(vb_bytes[vo + 8..vo + 12].try_into().unwrap());
                let v = f32::from_le_bytes(vb_bytes[vo + 12..vo + 16].try_into().unwrap());
                [u, v]
            } else {
                let u = f16_to_f32(u16::from_le_bytes(vb_bytes[vo + 8..vo + 10].try_into().unwrap()));
                let v = f16_to_f32(u16::from_le_bytes(vb_bytes[vo + 10..vo + 12].try_into().unwrap()));
                [u, v]
            }
        } else {
            [0.0, 0.0]
        };

        // UE3 FColor is BGRA8; keep a floor of 0.35 so vertex-color blend channels never crush stone to black.
        let color = if use_vertex_colors {
            if let Some((cstep, cbytes)) = col_data {
                let co = i * cstep;
                let r = (f32::from(cbytes[co + 2]) / 255.0).max(0.35);
                let g = (f32::from(cbytes[co + 1]) / 255.0).max(0.35);
                let b = (f32::from(cbytes[co]) / 255.0).max(0.35);
                [r, g, b]
            } else {
                [1.0, 1.0, 1.0]
            }
        } else {
            [1.0, 1.0, 1.0]
        };

        vertices.push(MeshVertex {
            pos: ue3_pos_to_gl([px, py, pz]),
            normal: ue3_dir_to_gl(n_ue),
            uv,
            color,
        });
    }

    let nidx = to_usize(idx_cnt)?;
    let mut indices = Vec::with_capacity(nidx);
    if idx_elem_sz == 2 {
        for chunk in idx_bytes.chunks_exact(2) {
            indices.push(u16::from_le_bytes([chunk[0], chunk[1]]));
        }
    } else {
        for chunk in idx_bytes.chunks_exact(4) {
            let v = u32::from_le_bytes(chunk.try_into().unwrap());
            if v > u32::from(u16::MAX) {
                return Err(Error::new(format!(
                    "StaticMesh '{}' index {v} exceeds u16",
                    export.name
                )));
            }
            indices.push(v as u16);
        }
    }

    // Raw UE3 CW indices become WebGPU CCW directly under the det=-1 LH->RH remap `(x, z, y)`.

    // Clamp/validate section index ranges against actual indices.
    let total_indices = indices.len() as u32;
    sections.retain(|s| {
        s.first_index < total_indices
            && s.first_index.saturating_add(s.index_count) <= total_indices
    });

    Ok(ParsedStaticMesh {
        name: export.name.clone(),
        bounds_center: ue3_pos_to_gl([bx, by, bz]),
        bounds_extent: [
            ex.abs() * crate::math::UE3_TO_METERS,
            ez.abs() * crate::math::UE3_TO_METERS,
            ey.abs() * crate::math::UE3_TO_METERS,
        ],
        vertices,
        indices,
        sections,
    })
}

fn is_collision_mesh_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("collision")
        || lower.contains("blocking")
        || lower.contains("shadowbox")
        || lower.contains("shadow_box")
        || lower == "mech_dead"
}

fn parse_i32_array(raw: &[u8]) -> Result<Vec<i32>, Error> {
    let mut r = Reader::new(raw);
    let count = to_usize(r.read_u32()?)?;
    if count > r.remaining() / 4 {
        return Err(Error::new("i32 array count exceeds buffer"));
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        out.push(r.read_i32()?);
    }
    Ok(out)
}

pub fn parse_level_scene(pkg: &Package, pkg_bytes: &[u8]) -> Result<LevelScene, Error> {
    // 1. Parse every StaticMeshComponent's (static_mesh_export, material_overrides).
    let mut smc_map: BTreeMap<usize, (usize, Vec<i32>)> = BTreeMap::new();
    for (idx, exp) in pkg.exports.iter().enumerate() {
        if pkg.class_name(exp.class_index)? != "StaticMeshComponent" {
            continue;
        }
        let Ok((props, _)) = parse_object_props(pkg, pkg_bytes, exp, true) else {
            continue;
        };
        if get_bool(&props, "HiddenGame") == Some(true) {
            continue;
        }
        let Some(sm_ref) = get_object(&props, "StaticMesh") else {
            continue;
        };
        if sm_ref <= 0 {
            continue;
        }
        let sm_idx = (sm_ref - 1) as usize;
        let Some(sm_exp) = pkg.exports.get(sm_idx) else {
            continue;
        };
        if is_collision_mesh_name(&sm_exp.name) {
            continue;
        }
        let mats = get_array(&props, "Materials")
            .and_then(|raw| parse_i32_array(raw).ok())
            .unwrap_or_default();
        smc_map.insert(idx, (sm_idx, mats));
    }

    // 2. Collect instances from StaticMeshCollectionActor (LocalToWorld FMatrix array after props).
    let mut instances = Vec::new();
    let mut needed_meshes: BTreeMap<usize, ParsedStaticMesh> = BTreeMap::new();

    for exp in &pkg.exports {
        if pkg.class_name(exp.class_index)? != "StaticMeshCollectionActor" {
            continue;
        }
        let (_, end) = exp.byte_range(pkg_bytes.len())?;
        let Ok((props, after_props)) = parse_object_props(pkg, pkg_bytes, exp, false) else {
            continue;
        };
        let Some(comp_raw) = get_array(&props, "StaticMeshComponents") else {
            continue;
        };
        let Ok(comp_refs) = parse_i32_array(comp_raw) else {
            continue;
        };

        let mut mr = Reader::new(&pkg_bytes[after_props..end]);
        for comp_ref in comp_refs {
            if mr.remaining() < 64 {
                break;
            }
            let mut m = [0.0f32; 16];
            for slot in &mut m {
                *slot = mr.read_f32()?;
            }
            if comp_ref <= 0 {
                continue;
            }
            let comp_idx = (comp_ref - 1) as usize;
            let Some((sm_idx, mats)) = smc_map.get(&comp_idx) else {
                continue;
            };
            if !needed_meshes.contains_key(sm_idx) {
                if let Ok(parsed) = parse_static_mesh(pkg, pkg_bytes, *sm_idx) {
                    if !parsed.vertices.is_empty() && !parsed.indices.is_empty() {
                        needed_meshes.insert(*sm_idx, parsed);
                    }
                }
            }
            if needed_meshes.contains_key(sm_idx) {
                instances.push(LevelInstance {
                    static_mesh_export: *sm_idx,
                    material_overrides: mats.clone(),
                    local_to_world: ue3_matrix_to_gl(m),
                });
            }
        }
    }

    // 2b. Collect standalone InterpActor & StaticMeshActor placements (e.g., SM_ShaneSky_01 sky domes, GodKing_StaticMesh).
    for exp in &pkg.exports {
        let Ok(cls) = pkg.class_name(exp.class_index) else {
            continue;
        };
        if !matches!(cls, "InterpActor" | "StaticMeshActor") {
            continue;
        }
        let Ok((props, _)) = parse_object_props(pkg, pkg_bytes, exp, false) else {
            continue;
        };
        if get_bool(&props, "bHidden") == Some(true) {
            continue;
        }
        let Some(comp_ref) = get_object(&props, "StaticMeshComponent").filter(|&r| r > 0) else {
            continue;
        };
        let comp_idx = (comp_ref - 1) as usize;
        let Some((sm_idx, mats)) = smc_map.get(&comp_idx) else {
            continue;
        };
        if !needed_meshes.contains_key(sm_idx) {
            if let Ok(parsed) = parse_static_mesh(pkg, pkg_bytes, *sm_idx) {
                if !parsed.vertices.is_empty() && !parsed.indices.is_empty() {
                    needed_meshes.insert(*sm_idx, parsed);
                }
            }
        }
        if needed_meshes.contains_key(sm_idx) {
            let loc = get_vec3(&props, "Location").unwrap_or([0.0; 3]);
            let rot = get_rotator(&props, "Rotation")
                .map(|[p, y, r]| ue3_rotator_to_quat(p, y, r))
                .unwrap_or(crate::math::Quat::IDENTITY);
            let draw_scale = get_float(&props, "DrawScale").unwrap_or(1.0);
            let scale3d = get_vec3(&props, "DrawScale3D").unwrap_or([1.0, 1.0, 1.0]);
            let s = Vec3::new(
                scale3d[0] * draw_scale,
                scale3d[1] * draw_scale,
                scale3d[2] * draw_scale,
            );
            // Build UE3 column-vector matrix T*R*S, then transpose to UE3 row-major FMatrix and convert to GL.
            let m_col = Mat4::from_trs(Vec3(loc), rot, s).0;
            let fmat = [
                m_col[0][0], m_col[0][1], m_col[0][2], 0.0,
                m_col[1][0], m_col[1][1], m_col[1][2], 0.0,
                m_col[2][0], m_col[2][1], m_col[2][2], 0.0,
                m_col[3][0], m_col[3][1], m_col[3][2], 1.0,
            ];
            instances.push(LevelInstance {
                static_mesh_export: *sm_idx,
                material_overrides: mats.clone(),
                local_to_world: ue3_matrix_to_gl(fmat),
            });
        }
    }

    // 3. Extract real UE3 StaticLightCollectionActor directional & point lights.
    let (dir_light, point_lights) = parse_level_lights(pkg, pkg_bytes);

    // 4. Compute stage center and floor height in GL space (snapping to real upward-facing floor polygons).
    let (stage_center, floor_y) = compute_stage_frame(&needed_meshes, &instances);

    Ok(LevelScene {
        meshes: needed_meshes.into_iter().collect(),
        instances,
        stage_center,
        floor_y,
        dir_light,
        point_lights,
    })
}

/// Exact vertical-ray vs triangle intersection returning hit `y` if `(rx, rz)` falls inside triangle `(a,b,c)`
/// and the triangle is roughly horizontal (`|normal.y| >= 0.60`).
fn vertical_tri_floor_y(rx: f32, rz: f32, a: Vec3, b: Vec3, c: Vec3) -> Option<f32> {
    let e1 = b.sub(a);
    let e2 = c.sub(a);
    let n = e1.cross(e2);
    let nlen = n.len();
    if nlen < 1e-6 || (n.y().abs() / nlen) < 0.60 {
        return None;
    }
    // 2D barycentric test in XZ plane
    let det = (b.z() - c.z()) * (a.x() - c.x()) + (c.x() - b.x()) * (a.z() - c.z());
    if det.abs() < 1e-7 {
        return None;
    }
    let inv = 1.0 / det;
    let w0 = ((b.z() - c.z()) * (rx - c.x()) + (c.x() - b.x()) * (rz - c.z())) * inv;
    let w1 = ((c.z() - a.z()) * (rx - c.x()) + (a.x() - c.x()) * (rz - c.z())) * inv;
    let w2 = 1.0 - w0 - w1;
    if w0 >= -1e-4 && w1 >= -1e-4 && w2 >= -1e-4 {
        let y = w0 * a.y() + w1 * b.y() + w2 * c.y();
        if y.is_finite() { Some(y) } else { None }
    } else {
        None
    }
}

/// Real `Birthright_P.xxx` `SwordBossSpawnPoint` GL coordinates `(x, y_spawn, z)` under `(x, z, +y) * 0.01`,
/// refined against actual top-surface floor triangles directly beneath `(x, z)` so characters stand flush on stone.
/// Returns `(stage_center, floor_y, stage_yaw_rad, is_outdoor)`.
pub fn calibrate_arena_stage(
    arena_name: &str,
    level: &LevelScene,
) -> ([f32; 3], f32, f32, bool) {
    let low = arena_name.to_ascii_lowercase();
    let (anchor, yaw, outdoor): (Option<[f32; 3]>, f32, bool) = if low.contains("castlearena") {
        (Some([-0.46, -145.6, -173.5]), std::f32::consts::PI, true)
    } else if low.contains("courtyard") {
        (Some([0.0, -145.92, -145.92]), 0.0, true)
    } else if low.contains("outerwalls") {
        (Some([-8.32, -148.48, -231.04]), std::f32::consts::PI, true)
    } else if low.contains("grandhall") {
        (Some([-5.12, -270.08, -311.68]), 0.0, false)
    } else if low.contains("throneroom") {
        (Some([58.88, -341.76, -336.5]), 0.0, false)
    } else if low.contains("dungeon") {
        (Some([-51.20, -382.88, -383.36]), std::f32::consts::PI, false)
    } else if low.contains("lab") {
        (Some([-51.20, -382.72, -485.12]), 0.0, false)
    } else {
        (None, 0.0, true)
    };

    let Some(a) = anchor else {
        return (level.stage_center, level.floor_y, yaw, outdoor);
    };

    let mesh_map: BTreeMap<usize, &ParsedStaticMesh> =
        level.meshes.iter().map(|(idx, m)| (*idx, m)).collect();
    let samples = [
        (a[0], a[2]),
        (a[0] + 0.55, a[2]),
        (a[0] - 0.55, a[2]),
        (a[0], a[2] + 0.65),
        (a[0], a[2] - 0.65),
    ];
    let mut best_y = [f32::NEG_INFINITY; 5];

    for inst in &level.instances {
        let Some(mesh) = mesh_map.get(&inst.static_mesh_export) else {
            continue;
        };
        let ml = mesh.name.to_ascii_lowercase();
        if ml.contains("sky") || ml.contains("dead") {
            continue;
        }
        let c = inst.local_to_world.transform_point(Vec3(mesh.bounds_center));
        let max_rx = mesh.bounds_extent[0].max(mesh.bounds_extent[2]) + 8.0;
        if (c.x() - a[0]).abs() > max_rx || (c.z() - a[2]).abs() > max_rx {
            continue;
        }
        let pts: Vec<Vec3> = mesh
            .vertices
            .iter()
            .map(|v| inst.local_to_world.transform_point(Vec3(v.pos)))
            .collect();
        for tri in mesh.indices.chunks_exact(3) {
            let va = pts[tri[0] as usize];
            let vb = pts[tri[1] as usize];
            let vc = pts[tri[2] as usize];
            let mnx = va.x().min(vb.x()).min(vc.x());
            let mxx = va.x().max(vb.x()).max(vc.x());
            let mnz = va.z().min(vb.z()).min(vc.z());
            let mxz = va.z().max(vb.z()).max(vc.z());
            if mxx < a[0] - 0.7 || mnx > a[0] + 0.7 || mxz < a[2] - 0.8 || mnz > a[2] + 0.8 {
                continue;
            }
            for (si, &(sx, sz)) in samples.iter().enumerate() {
                if let Some(y) = vertical_tri_floor_y(sx, sz, va, vb, vc) {
                    if y <= a[1] + 0.55 && y >= a[1] - 3.2 && y > best_y[si] {
                        best_y[si] = y;
                    }
                }
            }
        }
    }

    let mut floor_ys: Vec<f32> = best_y.into_iter().filter(|y| y.is_finite()).collect();
    let floor_y = if !floor_ys.is_empty() {
        floor_ys.sort_by(f32::total_cmp);
        floor_ys[floor_ys.len() / 2]
    } else {
        a[1] - 1.1
    };

    ([a[0], floor_y, a[2]], floor_y, yaw, outdoor)
}

fn parse_fcolor_rgb(raw: &[u8]) -> [f32; 3] {
    if raw.len() >= 4 {
        [
            f32::from(raw[2]) / 255.0,
            f32::from(raw[1]) / 255.0,
            f32::from(raw[0]) / 255.0,
        ]
    } else {
        [1.0, 0.96, 0.9]
    }
}

fn parse_level_lights(
    pkg: &Package,
    pkg_bytes: &[u8],
) -> (Option<LevelDirLight>, Vec<LevelPointLight>) {
    let mut comp_info: BTreeMap<usize, (&str, f32, f32, [f32; 3])> = BTreeMap::new();
    for (idx, exp) in pkg.exports.iter().enumerate() {
        let Ok(cls) = pkg.class_name(exp.class_index) else {
            continue;
        };
        if !matches!(
            cls,
            "DirectionalLightComponent" | "PointLightComponent" | "SpotLightComponent"
        ) {
            continue;
        }
        let Ok((props, _)) = parse_object_props(pkg, pkg_bytes, exp, true) else {
            continue;
        };
        let brightness = get_float(&props, "Brightness").unwrap_or(1.0);
        let radius = get_float(&props, "Radius").unwrap_or(900.0) * UE3_TO_METERS;
        let rgb = get_struct(&props, "LightColor")
            .map(|(_, bytes)| parse_fcolor_rgb(bytes))
            .unwrap_or([1.0, 0.96, 0.9]);
        comp_info.insert(idx, (cls, brightness, radius.clamp(2.0, 35.0), rgb));
    }

    let mut best_dir: Option<(f32, LevelDirLight)> = None;
    let mut points = Vec::new();

    for exp in &pkg.exports {
        if pkg.class_name(exp.class_index).ok() != Some("StaticLightCollectionActor") {
            continue;
        }
        let Ok((_, end)) = exp.byte_range(pkg_bytes.len()) else {
            continue;
        };
        let Ok((props, after_props)) = parse_object_props(pkg, pkg_bytes, exp, false) else {
            continue;
        };
        let Some(comp_raw) = get_array(&props, "LightComponents") else {
            continue;
        };
        let Ok(comp_refs) = parse_i32_array(comp_raw) else {
            continue;
        };
        let mut mr = Reader::new(&pkg_bytes[after_props..end]);
        for comp_ref in comp_refs {
            if mr.remaining() < 64 {
                break;
            }
            let mut m = [0.0f32; 16];
            for slot in &mut m {
                let Ok(v) = mr.read_f32() else { break };
                *slot = v;
            }
            if comp_ref <= 0 {
                continue;
            }
            let Some(&(cls, brightness, radius, rgb)) = comp_info.get(&((comp_ref - 1) as usize)) else {
                continue;
            };
            if !brightness.is_finite() || brightness <= 0.05 {
                continue;
            }
            if cls == "DirectionalLightComponent" {
                // UE3 directional light emits along local +X (row 0); shader key_dir points toward light (-row 0).
                let d_gl = ue3_dir_to_gl([-m[0], -m[1], -m[2]]);
                let dir = Vec3(d_gl).normalize_or_zero();
                if dir != Vec3::ZERO {
                    let scale = brightness.clamp(0.4, 2.2) * 0.72;
                    let cand = LevelDirLight {
                        dir: dir.0,
                        color: [rgb[0] * scale, rgb[1] * scale, rgb[2] * scale],
                    };
                    if best_dir.is_none_or(|(b, _)| brightness > b) {
                        best_dir = Some((brightness, cand));
                    }
                }
            } else {
                let pos = ue3_pos_to_gl([m[12], m[13], m[14]]);
                if pos.iter().all(|v| v.is_finite()) {
                    let scale = brightness.clamp(0.3, 3.0) * 0.55;
                    points.push(LevelPointLight {
                        pos,
                        radius,
                        color: [rgb[0] * scale, rgb[1] * scale, rgb[2] * scale],
                    });
                }
            }
        }
    }

    (best_dir.map(|(_, l)| l), points)
}

fn compute_stage_frame(
    meshes: &BTreeMap<usize, ParsedStaticMesh>,
    instances: &[LevelInstance],
) -> ([f32; 3], f32) {
    let mut xs = Vec::with_capacity(instances.len());
    let mut ys = Vec::with_capacity(instances.len());
    let mut zs = Vec::with_capacity(instances.len());
    let mut min_ys = Vec::with_capacity(instances.len());

    for inst in instances {
        let Some(mesh) = meshes.get(&inst.static_mesh_export) else {
            continue;
        };
        if mesh.name.to_ascii_lowercase().contains("sky") {
            continue;
        }
        let c = inst.local_to_world.transform_point(Vec3(mesh.bounds_center));
        if c.x().is_finite() && c.y().is_finite() && c.z().is_finite() {
            xs.push(c.x());
            ys.push(c.y());
            zs.push(c.z());
            min_ys.push(c.y() - mesh.bounds_extent[1].min(12.0));
        }
    }

    if xs.is_empty() {
        return ([0.0, 0.0, 0.0], 0.0);
    }

    xs.sort_by(f32::total_cmp);
    ys.sort_by(f32::total_cmp);
    zs.sort_by(f32::total_cmp);
    min_ys.sort_by(f32::total_cmp);

    let mid = xs.len() / 2;
    let floor_idx = min_ys.len() / 3;
    ([xs[mid], ys[mid], zs[mid]], min_ys[floor_idx])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ue3::{Export, Import};

    fn push_fname(b: &mut Vec<u8>, idx: i32) {
        b.extend_from_slice(&idx.to_le_bytes());
        b.extend_from_slice(&0i32.to_le_bytes());
    }

    fn build_synthetic_static_mesh_bytes(mat_ref: i32) -> Vec<u8> {
        let mut b = vec![0u8; 4]; // NetIndex
        push_fname(&mut b, 0); // None (end props)
        // Bounds: origin(0,0,0), extent(100,100,100), radius(173)
        for f in [0.0f32, 0.0, 0.0, 100.0, 100.0, 100.0, 173.0] {
            b.extend_from_slice(&f.to_le_bytes());
        }
        b.extend_from_slice(&0i32.to_le_bytes()); // BodySetup
        // kDOP RootBound (6 f32) + empty Nodes bulk array + empty Tris bulk array
        b.extend_from_slice(&[0u8; 24]);
        b.extend_from_slice(&6u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&8u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&18i32.to_le_bytes()); // InternalVersion
        b.extend_from_slice(&1i32.to_le_bytes()); // LODModels.Num = 1
        // RawTriangles empty bulk data (16B)
        b.extend_from_slice(&[0u8; 16]);
        // Elements.Num = 1
        b.extend_from_slice(&1i32.to_le_bytes());
        // FStaticMeshElement: mat, ec, oec, shadow, first_idx, num_tris, min_v, max_v, mat_idx
        b.extend_from_slice(&mat_ref.to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes()); // FirstIndex
        b.extend_from_slice(&1u32.to_le_bytes()); // NumTriangles
        b.extend_from_slice(&0u32.to_le_bytes()); // MinVertex
        b.extend_from_slice(&2u32.to_le_bytes()); // MaxVertex
        b.extend_from_slice(&0i32.to_le_bytes()); // MaterialIndex
        b.extend_from_slice(&0u32.to_le_bytes()); // Fragments.Num = 0
        b.push(0); // bLoadPlatformData
        // PositionVertexBuffer: stride=12, nverts=3, bulk(12, 3)
        b.extend_from_slice(&12u32.to_le_bytes());
        b.extend_from_slice(&3u32.to_le_bytes());
        b.extend_from_slice(&12u32.to_le_bytes());
        b.extend_from_slice(&3u32.to_le_bytes());
        for p in [[0.0f32, 0.0, 0.0], [0.0, 100.0, 0.0], [0.0, 0.0, 100.0]] {
            for c in p {
                b.extend_from_slice(&c.to_le_bytes());
            }
        }
        // StaticMeshVertexBuffer: ntc=1, stride=12, nverts=3, full_uv=0, bulk(12, 3)
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&12u32.to_le_bytes());
        b.extend_from_slice(&3u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&12u32.to_le_bytes());
        b.extend_from_slice(&3u32.to_le_bytes());
        for uv in [[0x0000u16, 0x0000], [0x3C00, 0x0000], [0x0000, 0x3C00]] {
            b.extend_from_slice(&[255, 128, 128, 128]); // TangentX (+X)
            b.extend_from_slice(&[128, 128, 255, 255]); // TangentZ (+Z -> GL +Y)
            b.extend_from_slice(&uv[0].to_le_bytes());
            b.extend_from_slice(&uv[1].to_le_bytes());
        }
        // ColorVertexBuffer: stride=0, nverts=0
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        // NumVertices = 3
        b.extend_from_slice(&3u32.to_le_bytes());
        // IndexBuffer: bulk(2, 3) -> [0, 1, 2]
        b.extend_from_slice(&2u32.to_le_bytes());
        b.extend_from_slice(&3u32.to_le_bytes());
        for idx in [0u16, 1, 2] {
            b.extend_from_slice(&idx.to_le_bytes());
        }
        b
    }

    #[test]
    fn test_parse_static_mesh_and_level_collection() {
        let names = vec![
            "None".into(),
            "ObjectProperty".into(),
            "ArrayProperty".into(),
            "StaticMesh".into(),
            "Materials".into(),
            "StaticMeshComponents".into(),
        ];
        let imports = vec![
            Import {
                class_package: "Core".into(),
                class_name: "Class".into(),
                outer_index: 0,
                name: "StaticMesh".into(),
            },
            Import {
                class_package: "Core".into(),
                class_name: "Class".into(),
                outer_index: 0,
                name: "StaticMeshComponent".into(),
            },
            Import {
                class_package: "Core".into(),
                class_name: "Class".into(),
                outer_index: 0,
                name: "StaticMeshCollectionActor".into(),
            },
        ];

        // Export 1: StaticMesh
        let sm_bytes = build_synthetic_static_mesh_bytes(0);
        // Export 2: StaticMeshComponent referencing export 1 with material override [7]
        let mut smc_bytes = vec![0u8; 8]; // TemplateOwnerClass(0) + NetIndex(0)
        push_fname(&mut smc_bytes, 3); // StaticMesh
        push_fname(&mut smc_bytes, 1); // ObjectProperty
        smc_bytes.extend_from_slice(&4i32.to_le_bytes());
        smc_bytes.extend_from_slice(&0i32.to_le_bytes());
        smc_bytes.extend_from_slice(&1i32.to_le_bytes());
        push_fname(&mut smc_bytes, 4); // Materials
        push_fname(&mut smc_bytes, 2); // ArrayProperty
        smc_bytes.extend_from_slice(&8i32.to_le_bytes());
        smc_bytes.extend_from_slice(&0i32.to_le_bytes());
        smc_bytes.extend_from_slice(&1i32.to_le_bytes());
        smc_bytes.extend_from_slice(&7i32.to_le_bytes());
        push_fname(&mut smc_bytes, 0);
        // Export 3: StaticMeshCollectionActor referencing export 2 + 1 identity-translated FMatrix at UE3 (0, 200, 300)
        let mut col_bytes = vec![0u8; 4]; // NetIndex
        push_fname(&mut col_bytes, 5); // StaticMeshComponents
        push_fname(&mut col_bytes, 2); // ArrayProperty
        col_bytes.extend_from_slice(&8i32.to_le_bytes());
        col_bytes.extend_from_slice(&0i32.to_le_bytes());
        col_bytes.extend_from_slice(&1i32.to_le_bytes());
        col_bytes.extend_from_slice(&2i32.to_le_bytes());
        push_fname(&mut col_bytes, 0);
        let mat_ue: [f32; 16] = [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 200.0, 300.0, 1.0,
        ];
        for f in mat_ue {
            col_bytes.extend_from_slice(&f.to_le_bytes());
        }

        let mut blob = Vec::new();
        let o1 = 0;
        blob.extend_from_slice(&sm_bytes);
        let o2 = blob.len();
        blob.extend_from_slice(&smc_bytes);
        let o3 = blob.len();
        blob.extend_from_slice(&col_bytes);

        let mk_exp = |cls: i32, name: &str, off: usize, len: usize| Export {
            class_index: cls,
            super_index: 0,
            outer_index: 0,
            name: name.into(),
            object_flags: 0,
            serial_size: len as i32,
            serial_offset: off as i32,
        };
        let pkg = Package {
            folder: "None".into(),
            package_flags: 0,
            engine_version: 7748,
            cooker_version: 56,
            total_header_size: 12,
            names,
            imports,
            exports: vec![
                mk_exp(-1, "SM_Floor", o1, sm_bytes.len()),
                mk_exp(-2, "SMC_0", o2, smc_bytes.len()),
                mk_exp(-3, "SMCA_0", o3, col_bytes.len()),
            ],
        };

        let mesh = parse_static_mesh(&pkg, &blob, 0).unwrap();
        assert_eq!(mesh.vertices.len(), 3);
        // Raw UE3 indices stay [0, 1, 2] under the det=-1 LH->RH remap `(x, z, y)`.
        assert_eq!(mesh.indices, vec![0, 1, 2]);
        // UE3 (0, 100, 0) -> GL (0.0, 0.0, +1.0)
        assert!((mesh.vertices[1].pos[2] - 1.0).abs() < 1e-5);
        // UE3 normal (0, 0, +1) -> GL (0, +1, 0)
        assert!((mesh.vertices[0].normal[1] - 1.0).abs() < 0.02);
        assert_eq!(mesh.vertices[1].uv, [1.0, 0.0]);

        let level = parse_level_scene(&pkg, &blob).unwrap();
        assert_eq!(level.meshes.len(), 1);
        assert_eq!(level.instances.len(), 1);
        assert_eq!(level.instances[0].material_overrides, vec![7]);
        // UE3 translation (0, 200, 300) -> GL (0.0, 3.0, +2.0)
        let t = level.instances[0].local_to_world.0[3];
        assert!((t[2] - 2.0).abs() < 1e-5);
        assert!((t[1] - 3.0).abs() < 1e-5);
        assert!(level.dir_light.is_none());
        assert!(level.point_lights.is_empty());
    }

    #[test]
    fn test_parse_static_light_collection_and_color_vertex_buffer() {
        // Build a synthetic package with 1 PointLightComponent + 1 StaticLightCollectionActor
        let names = vec![
            "None".into(),
            "FloatProperty".into(),
            "ArrayProperty".into(),
            "StructProperty".into(),
            "Brightness".into(),
            "Radius".into(),
            "LightColor".into(),
            "Color".into(),
            "LightComponents".into(),
        ];
        let imports = vec![
            Import {
                class_package: "Engine".into(),
                class_name: "Class".into(),
                outer_index: 0,
                name: "PointLightComponent".into(),
            },
            Import {
                class_package: "Engine".into(),
                class_name: "Class".into(),
                outer_index: 0,
                name: "StaticLightCollectionActor".into(),
            },
        ];

        // Export 1: PointLightComponent (Brightness=2.0, Radius=600.0, LightColor=BGRA(50,150,250,255))
        let mut plc = vec![0u8; 8]; // template + net
        push_fname(&mut plc, 4); // Brightness
        push_fname(&mut plc, 1); // FloatProperty
        plc.extend_from_slice(&4i32.to_le_bytes());
        plc.extend_from_slice(&0i32.to_le_bytes());
        plc.extend_from_slice(&2.0f32.to_le_bytes());
        push_fname(&mut plc, 5); // Radius
        push_fname(&mut plc, 1);
        plc.extend_from_slice(&4i32.to_le_bytes());
        plc.extend_from_slice(&0i32.to_le_bytes());
        plc.extend_from_slice(&600.0f32.to_le_bytes());
        push_fname(&mut plc, 6); // LightColor
        push_fname(&mut plc, 3); // StructProperty
        plc.extend_from_slice(&4i32.to_le_bytes());
        plc.extend_from_slice(&0i32.to_le_bytes());
        push_fname(&mut plc, 7); // Color
        plc.extend_from_slice(&[50u8, 150, 250, 255]); // BGRA
        push_fname(&mut plc, 0);

        // Export 2: StaticLightCollectionActor with LightComponents=[1] and FMatrix at UE3 (100, -200, 300)
        let mut slca = vec![0u8; 4]; // net
        push_fname(&mut slca, 8); // LightComponents
        push_fname(&mut slca, 2); // ArrayProperty
        slca.extend_from_slice(&8i32.to_le_bytes());
        slca.extend_from_slice(&0i32.to_le_bytes());
        slca.extend_from_slice(&1i32.to_le_bytes());
        slca.extend_from_slice(&1i32.to_le_bytes());
        push_fname(&mut slca, 0);
        let m: [f32; 16] = [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 100.0, -200.0, 300.0, 1.0,
        ];
        for f in m {
            slca.extend_from_slice(&f.to_le_bytes());
        }

        let mut blob = Vec::new();
        let o1 = 0;
        blob.extend_from_slice(&plc);
        let o2 = blob.len();
        blob.extend_from_slice(&slca);
        let mk_exp = |cls: i32, name: &str, off: usize, len: usize| Export {
            class_index: cls,
            super_index: 0,
            outer_index: 0,
            name: name.into(),
            object_flags: 0,
            serial_size: len as i32,
            serial_offset: off as i32,
        };
        let pkg = Package {
            folder: "None".into(),
            package_flags: 0,
            engine_version: 7748,
            cooker_version: 56,
            total_header_size: 12,
            names,
            imports,
            exports: vec![
                mk_exp(-1, "PL_0", o1, plc.len()),
                mk_exp(-2, "SLCA_0", o2, slca.len()),
            ],
        };

        let (dir, pts) = parse_level_lights(&pkg, &blob);
        assert!(dir.is_none());
        assert_eq!(pts.len(), 1);
        assert!((pts[0].pos[0] - 1.0).abs() < 1e-4);
        assert!((pts[0].pos[1] - 3.0).abs() < 1e-4);
        assert!((pts[0].pos[2] + 2.0).abs() < 1e-4);
        assert!((pts[0].radius - 6.0).abs() < 1e-4);
        assert!(pts[0].color[0] > pts[0].color[2]); // R(250) > B(50)
    }

    #[test]
    fn test_parse_interp_actor_skydome_transform() {
        let names = vec![
            "None".into(),
            "ObjectProperty".into(),
            "StructProperty".into(),
            "FloatProperty".into(),
            "StaticMesh".into(),
            "StaticMeshComponent".into(),
            "Location".into(),
            "Vector".into(),
            "DrawScale".into(),
            "DrawScale3D".into(),
        ];
        let imports = vec![
            Import { class_package: "Engine".into(), class_name: "Class".into(), outer_index: 0, name: "StaticMesh".into() },
            Import { class_package: "Engine".into(), class_name: "Class".into(), outer_index: 0, name: "StaticMeshComponent".into() },
            Import { class_package: "Engine".into(), class_name: "Class".into(), outer_index: 0, name: "InterpActor".into() },
        ];
        let sm_bytes = build_synthetic_static_mesh_bytes(0);

        let mut smc = vec![0u8; 8];
        push_fname(&mut smc, 4); // StaticMesh
        push_fname(&mut smc, 1); // ObjectProperty
        smc.extend_from_slice(&4i32.to_le_bytes());
        smc.extend_from_slice(&0i32.to_le_bytes());
        smc.extend_from_slice(&1i32.to_le_bytes()); // export 1
        push_fname(&mut smc, 0);

        let mut ia = vec![0u8; 4]; // net_index
        push_fname(&mut ia, 5); // StaticMeshComponent
        push_fname(&mut ia, 1); // ObjectProperty
        ia.extend_from_slice(&4i32.to_le_bytes());
        ia.extend_from_slice(&0i32.to_le_bytes());
        ia.extend_from_slice(&2i32.to_le_bytes()); // export 2
        push_fname(&mut ia, 6); // Location
        push_fname(&mut ia, 2); // StructProperty
        ia.extend_from_slice(&12i32.to_le_bytes());
        ia.extend_from_slice(&0i32.to_le_bytes());
        push_fname(&mut ia, 7); // Vector
        for f in [100.0_f32, 200.0, 300.0] {
            ia.extend_from_slice(&f.to_le_bytes());
        }
        push_fname(&mut ia, 8); // DrawScale
        push_fname(&mut ia, 3); // FloatProperty
        ia.extend_from_slice(&4i32.to_le_bytes());
        ia.extend_from_slice(&0i32.to_le_bytes());
        ia.extend_from_slice(&2.0_f32.to_le_bytes());
        push_fname(&mut ia, 9); // DrawScale3D
        push_fname(&mut ia, 2); // StructProperty
        ia.extend_from_slice(&12i32.to_le_bytes());
        ia.extend_from_slice(&0i32.to_le_bytes());
        push_fname(&mut ia, 7); // Vector
        for f in [-1.5_f32, 1.5, 0.5] {
            ia.extend_from_slice(&f.to_le_bytes());
        }
        push_fname(&mut ia, 0);

        let mut blob = Vec::new();
        let o1 = 0;
        blob.extend_from_slice(&sm_bytes);
        let o2 = blob.len();
        blob.extend_from_slice(&smc);
        let o3 = blob.len();
        blob.extend_from_slice(&ia);

        let mk_exp = |cls: i32, name: &str, off: usize, len: usize| Export {
            class_index: cls,
            super_index: 0,
            outer_index: 0,
            name: name.into(),
            object_flags: 0,
            serial_size: len as i32,
            serial_offset: off as i32,
        };
        let pkg = Package {
            folder: "None".into(),
            package_flags: 0,
            engine_version: 7748,
            cooker_version: 56,
            total_header_size: 12,
            names,
            imports,
            exports: vec![
                mk_exp(-1, "SM_ShaneSky_01", o1, sm_bytes.len()),
                mk_exp(-2, "SMC_Sky", o2, smc.len()),
                mk_exp(-3, "InterpActor_0", o3, ia.len()),
            ],
        };
        let scene = parse_level_scene(&pkg, &blob).unwrap();
        assert_eq!(scene.instances.len(), 1);
        let origin_gl = scene.instances[0].local_to_world.transform_point(Vec3::ZERO);
        assert!((origin_gl.x() - 1.0).abs() < 1e-4);
        assert!((origin_gl.y() - 3.0).abs() < 1e-4);
        assert!((origin_gl.z() - 2.0).abs() < 1e-4);
        let tip_gl = scene.instances[0].local_to_world.transform_point(Vec3::new(1.0, 1.0, 1.0));
        // Scale: X = -3.0 (ue X), Y = +1.0 (ue Z = 0.5*2), Z = +3.0 (ue Y = 1.5*2)
        assert!((tip_gl.x() - (1.0 - 3.0)).abs() < 1e-4);
        assert!((tip_gl.y() - (3.0 + 1.0)).abs() < 1e-4);
        // Also verify non-zero Rotation (Pitch=0, Yaw=0, Roll=+90° = 16384 in UE3 -> -90° RH around X: +Y -> -Z, +Z -> +Y)
        let q_roll = crate::math::ue3_rotator_to_quat(0, 0, 16384);
        let rotated_y = q_roll.rotate_vec3(Vec3::new(0.0, 1.0, 0.0));
        assert!(rotated_y.x().abs() < 1e-4 && rotated_y.y().abs() < 1e-4 && (rotated_y.z() + 1.0).abs() < 1e-4);

        // Verify shadow-proxy / collision / hidden mesh filters
        assert!(is_collision_mesh_name("Rancor_ShadowBox"));
        assert!(is_collision_mesh_name("Wall_Collision_01"));
        assert!(is_collision_mesh_name("Mech_Dead"));
        assert!(!is_collision_mesh_name("DungeonPrison_Floor"));
    }
}
