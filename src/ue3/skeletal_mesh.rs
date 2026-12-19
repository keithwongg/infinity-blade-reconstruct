use crate::math::{
    Mat4, Quat, UE3_TO_METERS, Vec3, f16_to_f32, ue3_dir_to_gl, ue3_pos_to_gl, ue3_rotator_to_quat,
};
use crate::ue3::props::{get_array, get_name, get_rotator, get_vec3, parse_object_props};
use crate::ue3::static_mesh::{MeshSection, MeshVertex, unpack_packed_normal};
use crate::ue3::{Package, read_bulk_array, read_bulk_inline, read_fname, to_usize};
use crate::{Error, Reader};

const MAX_BONES: u32 = 512;
const MAX_CHUNKS: u32 = 256;
const MAX_SECTIONS: u32 = 256;

#[derive(Debug, Clone, PartialEq)]
pub struct RefBone {
    pub name: String,
    pub parent_index: i32,
    pub rest_pos: Vec3,
    pub rest_rot: Quat,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MeshSocket {
    pub name: String,
    pub bone_name: String,
    pub rel_pos: Vec3,
    pub rel_rot: Quat,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkinnedVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub bones: [u8; 4],
    pub weights: [u8; 4],
}

#[derive(Debug, Clone)]
pub struct ParsedSkeletalMesh {
    pub name: String,
    pub bounds_center: [f32; 3],
    pub bounds_extent: [f32; 3],
    pub materials: Vec<i32>,
    pub bones: Vec<RefBone>,
    pub inv_bind_pose: Vec<Mat4>,
    pub sockets: Vec<MeshSocket>,
    pub vertices: Vec<SkinnedVertex>,
    pub indices: Vec<u16>,
    pub sections: Vec<MeshSection>,
}

struct ChunkRange {
    base_vertex: usize,
    vertex_count: usize,
    bone_map: Vec<u16>,
}

pub fn parse_skeletal_mesh(
    pkg: &Package,
    pkg_bytes: &[u8],
    export_idx: usize,
) -> Result<ParsedSkeletalMesh, Error> {
    let export = pkg
        .exports
        .get(export_idx)
        .ok_or_else(|| Error::new(format!("SkeletalMesh export {export_idx} out of bounds")))?;
    let (_, end) = export.byte_range(pkg_bytes.len())?;
    let (props, after_props) = parse_object_props(pkg, pkg_bytes, export, false)?;

    // Parse attached SkeletalMeshSocket exports referenced by the `Sockets` property.
    let sockets = parse_sockets(pkg, pkg_bytes, get_array(&props, "Sockets"));

    let mut r = Reader::new(&pkg_bytes[after_props..end]);

    // FBoxSphereBounds: Origin(12) + BoxExtent(12) + SphereRadius(4)
    let bx = r.read_f32()?;
    let by = r.read_f32()?;
    let bz = r.read_f32()?;
    let ex = r.read_f32()?;
    let ey = r.read_f32()?;
    let ez = r.read_f32()?;
    let _radius = r.read_f32()?;

    // Materials: TArray<i32>
    let mat_count = to_usize(r.read_u32()?)?;
    if mat_count > r.remaining() / 4 {
        return Err(Error::new("SkeletalMesh materials count exceeds buffer"));
    }
    let mut materials = Vec::with_capacity(mat_count);
    for _ in 0..mat_count {
        materials.push(r.read_i32()?);
    }

    // Origin(12) + RotOrigin(12)
    r.skip(24)?;

    // RefSkeleton: TArray<FMeshBone>
    let bone_count = r.read_u32()?;
    if bone_count == 0 || bone_count > MAX_BONES {
        return Err(Error::new(format!(
            "SkeletalMesh '{}' invalid bone count {bone_count}",
            export.name
        )));
    }
    let mut bones = Vec::with_capacity(bone_count as usize);
    for i in 0..bone_count as usize {
        let name = read_fname(&mut r, &pkg.names)?;
        let _flags = r.read_u32()?;
        let qx = r.read_f32()?;
        let qy = r.read_f32()?;
        let qz = r.read_f32()?;
        let qw = r.read_f32()?;
        let px = r.read_f32()?;
        let py = r.read_f32()?;
        let pz = r.read_f32()?;
        let _num_children = r.read_i32()?;
        let parent_index = r.read_i32()?;
        let _bone_color = r.read_u32()?;
        let q = Quat::from_xyzw(qx, qy, qz, qw).normalize();
        bones.push(RefBone {
            name,
            parent_index: if i == 0 { -1 } else { parent_index },
            rest_pos: Vec3::new(px, py, pz),
            rest_rot: q,
        });
    }

    let _skeletal_depth = r.read_i32()?;
    let lod_count = r.read_u32()?;
    if lod_count == 0 {
        return Err(Error::new(format!(
            "SkeletalMesh '{}' has 0 LOD models",
            export.name
        )));
    }

    // Parse LOD0 only.
    let sec_count = r.read_u32()?;
    if sec_count > MAX_SECTIONS {
        return Err(Error::new("SkeletalMesh section count too large"));
    }
    let mut sections = Vec::with_capacity(sec_count as usize);
    for _ in 0..sec_count {
        let mat_idx = u32::from(r.read_u16()?);
        let _chunk_idx = r.read_u16()?;
        let first_index = r.read_u32()?;
        let num_tris = u32::from(r.read_u16()?);
        let _tri_sort = r.read_u8()?;
        let material_ref = materials.get(mat_idx as usize).copied().unwrap_or(0);
        if num_tris > 0 {
            sections.push(MeshSection {
                material_ref,
                material_index: mat_idx,
                first_index,
                index_count: num_tris * 3,
            });
        }
    }

    // MultiSizeIndexContainer: BulkArray(elem_sz, count, bytes)
    let (idx_elem_sz, idx_cnt, idx_bytes) = read_bulk_array(&mut r)?;
    if idx_elem_sz != 2 && idx_elem_sz != 4 {
        return Err(Error::new(format!(
            "SkeletalMesh '{}' unsupported index elem_sz {idx_elem_sz}",
            export.name
        )));
    }
    let mut indices = Vec::with_capacity(to_usize(idx_cnt)?);
    if idx_elem_sz == 2 {
        for c in idx_bytes.chunks_exact(2) {
            indices.push(u16::from_le_bytes([c[0], c[1]]));
        }
    } else {
        for c in idx_bytes.chunks_exact(4) {
            let v = u32::from_le_bytes(c.try_into().unwrap());
            if v > u32::from(u16::MAX) {
                return Err(Error::new("SkeletalMesh index exceeds u16"));
            }
            indices.push(v as u16);
        }
    }
    // Raw UE3 CW indices become WebGPU CCW directly under the det=-1 LH->RH remap `(x, z, y)`.

    // ActiveBoneIndices: TArray<u16>
    let active_bones = to_usize(r.read_u32()?)?;
    r.skip(active_bones.checked_mul(2).ok_or_else(|| Error::new("overflow"))?)?;

    // Chunks: TArray<FSkelMeshChunk>
    let chunk_count = r.read_u32()?;
    if chunk_count > MAX_CHUNKS {
        return Err(Error::new("SkeletalMesh chunk count too large"));
    }
    let mut chunks = Vec::with_capacity(chunk_count as usize);
    for _ in 0..chunk_count {
        let base_vertex = to_usize(r.read_u32()?)?;
        let rigid_cnt = to_usize(r.read_u32()?)?;
        if rigid_cnt > 0 {
            // Cooked Android packages always strip CPU rigid/soft vertex arrays (count == 0).
            return Err(Error::new("non-empty RigidVertices array unsupported"));
        }
        let soft_cnt = to_usize(r.read_u32()?)?;
        if soft_cnt > 0 {
            return Err(Error::new("non-empty SoftVertices array unsupported"));
        }
        let bmap_cnt = to_usize(r.read_u32()?)?;
        if bmap_cnt > r.remaining() / 2 {
            return Err(Error::new("SkeletalMesh BoneMap exceeds buffer"));
        }
        let mut bone_map = Vec::with_capacity(bmap_cnt);
        for _ in 0..bmap_cnt {
            bone_map.push(r.read_u16()?);
        }
        let num_rigid = to_usize(r.read_u32()?)?;
        let num_soft = to_usize(r.read_u32()?)?;
        let _max_bone_influences = r.read_i32()?;
        chunks.push(ChunkRange {
            base_vertex,
            vertex_count: num_rigid.saturating_add(num_soft),
            bone_map,
        });
    }

    // Size(4), NumVertices(4)
    let _lod_size = r.read_u32()?;
    let _lod_num_verts = r.read_u32()?;

    // RequiredBones: TArray<u8>
    let req_bones = to_usize(r.read_u32()?)?;
    r.skip(req_bones)?;

    // RawPointIndices: FIntBulkData
    let _ = read_bulk_inline(&mut r)?;

    // LOD NumTexCoords(4)
    let _lod_num_tc = r.read_u32()?;

    // VertexBufferGPUSkin
    let vb_num_tc = r.read_u32()?;
    let full_precision_uvs = r.read_u32()? != 0;
    let packed_position = r.read_u32()? != 0;
    let mesh_ext = [r.read_f32()?, r.read_f32()?, r.read_f32()?];
    let mesh_orig = [r.read_f32()?, r.read_f32()?, r.read_f32()?];
    let (vstride, vcount, vbytes) = read_bulk_array(&mut r)?;

    let step = to_usize(vstride)?;
    let nverts = to_usize(vcount)?;
    let min_stride = if packed_position { 20 } else { 28 };
    if step < min_stride {
        return Err(Error::new(format!(
            "SkeletalMesh '{}' GPUSkin stride {step} too small",
            export.name
        )));
    }

    let bone_limit = bones.len();
    let mut vertices = Vec::with_capacity(nverts);

    for vi in 0..nverts {
        let vo = vi * step;
        let tz = [vbytes[vo + 4], vbytes[vo + 5], vbytes[vo + 6], vbytes[vo + 7]];
        let normal = unpack_packed_normal(tz);

        let raw_bones = [
            vbytes[vo + 8],
            vbytes[vo + 9],
            vbytes[vo + 10],
            vbytes[vo + 11],
        ];
        let weights = [
            vbytes[vo + 12],
            vbytes[vo + 13],
            vbytes[vo + 14],
            vbytes[vo + 15],
        ];

        let chunk = chunks
            .iter()
            .find(|c| vi >= c.base_vertex && vi < c.base_vertex.saturating_add(c.vertex_count))
            .or_else(|| chunks.first());

        let mut mapped_bones = [0u8; 4];
        for k in 0..4 {
            if weights[k] == 0 {
                continue;
            }
            let skel_idx = chunk
                .and_then(|c| c.bone_map.get(usize::from(raw_bones[k])).copied())
                .map(usize::from)
                .unwrap_or_else(|| usize::from(raw_bones[k]));
            mapped_bones[k] = skel_idx.min(bone_limit.saturating_sub(1)).min(255) as u8;
        }

        let (pos, uv_off) = if packed_position {
            let packed = u32::from_le_bytes(vbytes[vo + 16..vo + 20].try_into().unwrap());
            let px = unpack_11bit(packed & 0x7FF) * mesh_ext[0] + mesh_orig[0];
            let py = unpack_11bit((packed >> 11) & 0x7FF) * mesh_ext[1] + mesh_orig[1];
            let pz = unpack_10bit((packed >> 22) & 0x3FF) * mesh_ext[2] + mesh_orig[2];
            ([px, py, pz], vo + 20)
        } else {
            let px = f32::from_le_bytes(vbytes[vo + 16..vo + 20].try_into().unwrap());
            let py = f32::from_le_bytes(vbytes[vo + 20..vo + 24].try_into().unwrap());
            let pz = f32::from_le_bytes(vbytes[vo + 24..vo + 28].try_into().unwrap());
            ([px, py, pz], vo + 28)
        };

        let uv = if vb_num_tc > 0 {
            if full_precision_uvs && uv_off + 8 <= vo + step {
                let u = f32::from_le_bytes(vbytes[uv_off..uv_off + 4].try_into().unwrap());
                let v = f32::from_le_bytes(vbytes[uv_off + 4..uv_off + 8].try_into().unwrap());
                [u, v]
            } else if !full_precision_uvs && uv_off + 4 <= vo + step {
                let u = f16_to_f32(u16::from_le_bytes(vbytes[uv_off..uv_off + 2].try_into().unwrap()));
                let v = f16_to_f32(u16::from_le_bytes(vbytes[uv_off + 2..uv_off + 4].try_into().unwrap()));
                [u, v]
            } else {
                [0.0, 0.0]
            }
        } else {
            [0.0, 0.0]
        };

        vertices.push(SkinnedVertex {
            pos,
            normal,
            uv,
            bones: mapped_bones,
            weights,
        });
    }

    let total_indices = indices.len() as u32;
    sections.retain(|s| {
        s.first_index < total_indices
            && s.first_index.saturating_add(s.index_count) <= total_indices
    });

    let bind_globals = compute_bind_pose_globals(&bones);
    let inv_bind_pose = bind_globals.iter().map(|m| m.inverse_rigid()).collect();

    Ok(ParsedSkeletalMesh {
        name: export.name.clone(),
        bounds_center: ue3_pos_to_gl([bx, by, bz]),
        bounds_extent: [
            ex.abs() * UE3_TO_METERS,
            ez.abs() * UE3_TO_METERS,
            ey.abs() * UE3_TO_METERS,
        ],
        materials,
        bones,
        inv_bind_pose,
        sockets,
        vertices,
        indices,
        sections,
    })
}

fn unpack_11bit(v: u32) -> f32 {
    let signed = if v & 0x400 != 0 {
        (v | 0xFFFF_F800) as i32
    } else {
        v as i32
    };
    signed as f32 / 1023.0
}

fn unpack_10bit(v: u32) -> f32 {
    let signed = if v & 0x200 != 0 {
        (v | 0xFFFF_FC00) as i32
    } else {
        v as i32
    };
    signed as f32 / 511.0
}

fn parse_sockets(pkg: &Package, pkg_bytes: &[u8], raw_opt: Option<&[u8]>) -> Vec<MeshSocket> {
    let Some(raw) = raw_opt else {
        return Vec::new();
    };
    let mut r = Reader::new(raw);
    let Ok(cnt) = r.read_u32().and_then(to_usize) else {
        return Vec::new();
    };
    if cnt > r.remaining() / 4 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(cnt);
    for _ in 0..cnt {
        let Ok(obj_ref) = r.read_i32() else { break };
        if obj_ref <= 0 {
            continue;
        }
        let Some(exp) = pkg.exports.get((obj_ref - 1) as usize) else {
            continue;
        };
        let Ok((props, _)) = parse_object_props(pkg, pkg_bytes, exp, false) else {
            continue;
        };
        let Some(name) = get_name(&props, "SocketName") else {
            continue;
        };
        let Some(bone_name) = get_name(&props, "BoneName") else {
            continue;
        };
        let rel_pos = Vec3(get_vec3(&props, "RelativeLocation").unwrap_or([0.0; 3]));
        let rel_rot = get_rotator(&props, "RelativeRotation")
            .map(|[p, y, roll]| ue3_rotator_to_quat(p, y, roll))
            .unwrap_or(Quat::IDENTITY);
        out.push(MeshSocket {
            name: name.to_owned(),
            bone_name: bone_name.to_owned(),
            rel_pos,
            rel_rot,
        });
    }
    out
}

pub fn compute_bind_pose_globals(bones: &[RefBone]) -> Vec<Mat4> {
    let mut globals: Vec<Mat4> = Vec::with_capacity(bones.len());
    for (i, bone) in bones.iter().enumerate() {
        let local = Mat4::from_trs(bone.rest_pos, bone.rest_rot, Vec3::new(1.0, 1.0, 1.0));
        let global = if i == 0 || bone.parent_index < 0 {
            local
        } else if let Some(&parent_m) = globals.get(bone.parent_index as usize) {
            parent_m.mul(local)
        } else {
            local
        };
        globals.push(global);
    }
    globals
}

// ponytail: CPU skinning (~6k verts <0.3ms); move to GPU joint palette if crowd >20k verts.
pub fn skin_vertices(
    mesh: &ParsedSkeletalMesh,
    bone_globals: &[Mat4],
    out: &mut Vec<MeshVertex>,
) {
    let bone_count = mesh.bones.len().min(bone_globals.len()).min(mesh.inv_bind_pose.len());
    let mut palette = Vec::with_capacity(bone_count);
    for i in 0..bone_count {
        palette.push(bone_globals[i].mul(mesh.inv_bind_pose[i]));
    }

    out.clear();
    out.reserve(mesh.vertices.len());

    for v in &mesh.vertices {
        let mut p = Vec3::ZERO;
        let mut n = Vec3::ZERO;
        let mut w_sum = 0.0_f32;
        let vp = Vec3(v.pos);
        let vn = Vec3(v.normal);

        for k in 0..4 {
            let wb = v.weights[k];
            if wb == 0 {
                continue;
            }
            let w = f32::from(wb) * (1.0 / 255.0);
            let bi = usize::from(v.bones[k]);
            let m = palette.get(bi).copied().unwrap_or(Mat4::IDENTITY);
            p = p.add(m.transform_point(vp).scale(w));
            n = n.add(m.transform_dir(vn).scale(w));
            w_sum += w;
        }

        if w_sum > 1e-4 {
            let inv = 1.0 / w_sum;
            p = p.scale(inv);
        } else {
            p = vp;
            n = vn;
        }
        let n_unit = n.normalize_or_zero();
        let n_ue = if n_unit == Vec3::ZERO { [0.0, 0.0, 1.0] } else { n_unit.0 };

        out.push(MeshVertex {
            pos: ue3_pos_to_gl(p.0),
            normal: ue3_dir_to_gl(n_ue),
            uv: v.uv,
            color: [1.0, 1.0, 1.0],
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::ue3_pos_to_gl;
    use crate::ue3::Export;
    use std::f32::consts::FRAC_PI_2;

    fn push_fname(b: &mut Vec<u8>, idx: i32) {
        b.extend_from_slice(&idx.to_le_bytes());
        b.extend_from_slice(&0i32.to_le_bytes());
    }

    fn build_synthetic_skel_pkg() -> (Package, Vec<u8>) {
        // Names: 0=None, 1=Root, 2=Arm
        let names = vec!["None".into(), "Root".into(), "Arm".into()];
        let mut b = vec![0u8; 4]; // NetIndex
        push_fname(&mut b, 0); // end props
        // Bounds (7 f32)
        for f in [0.0f32, 0.0, 50.0, 50.0, 50.0, 50.0, 86.0] {
            b.extend_from_slice(&f.to_le_bytes());
        }
        // Materials: [5]
        b.extend_from_slice(&1i32.to_le_bytes());
        b.extend_from_slice(&5i32.to_le_bytes());
        // Origin(3f) + RotOrigin(3i)
        b.extend_from_slice(&[0u8; 24]);
        // RefSkeleton: 2 bones (Root at (0,0,0), Arm child of Root at (0, 0, 100))
        b.extend_from_slice(&2i32.to_le_bytes());
        // Bone 0: Root
        push_fname(&mut b, 1);
        b.extend_from_slice(&0u32.to_le_bytes()); // flags
        for f in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0] {
            b.extend_from_slice(&f.to_le_bytes());
        }
        b.extend_from_slice(&1i32.to_le_bytes()); // num_children
        b.extend_from_slice(&0i32.to_le_bytes()); // parent = 0
        b.extend_from_slice(&0u32.to_le_bytes()); // color
        // Bone 1: Arm
        push_fname(&mut b, 2);
        b.extend_from_slice(&0u32.to_le_bytes());
        for f in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 100.0] {
            b.extend_from_slice(&f.to_le_bytes());
        }
        b.extend_from_slice(&0i32.to_le_bytes());
        b.extend_from_slice(&0i32.to_le_bytes()); // parent = 0
        b.extend_from_slice(&0u32.to_le_bytes());
        // SkeletalDepth=2, LODModels=1
        b.extend_from_slice(&2i32.to_le_bytes());
        b.extend_from_slice(&1i32.to_le_bytes());
        // LOD0 Sections=1: mat=0, chunk=0, base=0, tris=1, sort=0
        b.extend_from_slice(&1i32.to_le_bytes());
        b.extend_from_slice(&0u16.to_le_bytes());
        b.extend_from_slice(&0u16.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.push(0);
        // MultiSizeIndexContainer: elem_sz=2, count=3 -> [0, 1, 2]
        b.extend_from_slice(&2u32.to_le_bytes());
        b.extend_from_slice(&3u32.to_le_bytes());
        for idx in [0u16, 1, 2] {
            b.extend_from_slice(&idx.to_le_bytes());
        }
        // ActiveBoneIndices: [1]
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        // Chunks=1: base_v=0, rigid=0, soft=0, bone_map=[1], num_r=3, num_s=0, max_bi=1
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes()); // chunk bone 0 -> skeleton bone 1 (Arm)!
        b.extend_from_slice(&3u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
        // Size(0), NumVertices(3)
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&3u32.to_le_bytes());
        // RequiredBones: [0, 1]
        b.extend_from_slice(&2u32.to_le_bytes());
        b.extend_from_slice(&[0u8, 1u8]);
        // RawPointIndices empty bulk (16B)
        b.extend_from_slice(&[0u8; 16]);
        // LOD NumTexCoords(1) + VertexBufferGPUSkin header
        b.extend_from_slice(&1u32.to_le_bytes()); // LOD NumTexCoords
        b.extend_from_slice(&1u32.to_le_bytes()); // VB NumTexCoords
        b.extend_from_slice(&0u32.to_le_bytes()); // bUseFullPrecisionUVs = 0
        b.extend_from_slice(&0u32.to_le_bytes()); // bUsePackedPosition = 0
        for f in [1.0f32, 1.0, 1.0, 0.0, 0.0, 0.0] {
            b.extend_from_slice(&f.to_le_bytes());
        }
        b.extend_from_slice(&32u32.to_le_bytes()); // stride
        b.extend_from_slice(&3u32.to_le_bytes()); // count
        // 3 vertices bound to chunk-local bone 0 (-> skeleton bone 1 Arm at (0,0,100))
        let pts = [[0.0f32, 0.0, 100.0], [0.0, 100.0, 100.0], [0.0, 0.0, 200.0]];
        for p in pts {
            b.extend_from_slice(&[255, 128, 128, 128]); // TangentX
            b.extend_from_slice(&[128, 128, 255, 255]); // TangentZ (+Z)
            b.extend_from_slice(&[0, 0, 0, 0]); // chunk-local bone 0 -> mapped to bone 1!
            b.extend_from_slice(&[255, 0, 0, 0]); // 100% weight
            for c in p {
                b.extend_from_slice(&c.to_le_bytes());
            }
            b.extend_from_slice(&0x3C00u16.to_le_bytes()); // u=1.0
            b.extend_from_slice(&0x0000u16.to_le_bytes()); // v=0.0
        }

        let exp = Export {
            class_index: 0,
            super_index: 0,
            outer_index: 0,
            name: "SK_Test".into(),
            object_flags: 0,
            serial_size: b.len() as i32,
            serial_offset: 0,
        };
        let pkg = Package {
            folder: "None".into(),
            package_flags: 0,
            engine_version: 7748,
            cooker_version: 56,
            total_header_size: 12,
            names,
            imports: vec![],
            exports: vec![exp],
        };
        (pkg, b)
    }

    #[test]
    fn test_skeletal_mesh_parse_bind_pose_and_skinning() {
        let (pkg, buf) = build_synthetic_skel_pkg();
        let mesh = parse_skeletal_mesh(&pkg, &buf, 0).unwrap();
        assert_eq!(mesh.bones.len(), 2);
        assert_eq!(mesh.vertices.len(), 3);
        assert_eq!(mesh.indices, vec![0, 1, 2]);
        // Chunk bone 0 must be remapped via BoneMap to skeleton bone 1!
        assert_eq!(mesh.vertices[0].bones[0], 1);
        assert_eq!(mesh.sections[0].material_ref, 5);

        // At bind pose, skinned vertices must match rest positions exactly (converted to GL)
        let globals = compute_bind_pose_globals(&mesh.bones);
        let mut skinned = Vec::new();
        skin_vertices(&mesh, &globals, &mut skinned);
        let want2 = ue3_pos_to_gl([0.0, 0.0, 200.0]);
        assert!((skinned[2].pos[0] - want2[0]).abs() < 1e-4);
        assert!((skinned[2].pos[1] - want2[1]).abs() < 1e-4);
        assert!((skinned[2].pos[2] - want2[2]).abs() < 1e-4);

        // Rotate bone 1 (Arm at Z=100) by +90 deg around UE3 X:
        // local offset (0, 0, +100) rotates to (0, -100, 0) -> UE3 world (0, -100, 100) -> GL (-1, 1, 0)
        let mut posed = globals;
        posed[1] = Mat4::from_trs(
            Vec3::new(0.0, 0.0, 100.0),
            Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), FRAC_PI_2),
            Vec3::new(1.0, 1.0, 1.0),
        );
        skin_vertices(&mesh, &posed, &mut skinned);
        let want_rot = ue3_pos_to_gl([0.0, -100.0, 100.0]);
        assert!((skinned[2].pos[0] - want_rot[0]).abs() < 1e-4);
        assert!((skinned[2].pos[1] - want_rot[1]).abs() < 1e-4);
        assert!((skinned[2].pos[2] - want_rot[2]).abs() < 1e-4);
    }
}
