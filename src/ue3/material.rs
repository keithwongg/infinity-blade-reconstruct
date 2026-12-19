use crate::ue3::props::{
    get_enum, get_float, get_linear_color, get_object, parse_object_props,
};
use crate::ue3::Package;
use crate::Error;

const MAX_PARENT_DEPTH: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendMode {
    Opaque,
    Masked,
    Translucent,
    Additive,
}

impl BlendMode {
    fn from_enum(name: Option<&str>) -> Option<Self> {
        match name? {
            "BLEND_Opaque" => Some(Self::Opaque),
            "BLEND_Masked" => Some(Self::Masked),
            "BLEND_Translucent" | "BLEND_Modulate" | "BLEND_SoftMasked" => Some(Self::Translucent),
            "BLEND_Additive" => Some(Self::Additive),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedMaterial {
    pub name: String,
    pub base_texture: Option<i32>,
    pub normal_texture: Option<i32>,
    pub emissive_texture: Option<i32>,
    pub specular_color: [f32; 3],
    pub specular_power: f32,
    pub blend_mode: BlendMode,
    pub unlit: bool,
}

pub fn resolve_material(
    pkg: &Package,
    pkg_bytes: &[u8],
    obj_ref: i32,
) -> Result<Option<ResolvedMaterial>, Error> {
    if obj_ref <= 0 {
        return Ok(None);
    }
    let root_idx = (obj_ref - 1) as usize;
    let Some(root_exp) = pkg.exports.get(root_idx) else {
        return Ok(None);
    };

    let mut base_texture = None;
    let mut normal_texture = None;
    let mut emissive_texture = None;
    let mut specular_color = None;
    let mut specular_power = None;
    let mut blend_mode = None;
    let mut unlit = None;

    let mut cur_ref = obj_ref;
    for _ in 0..MAX_PARENT_DEPTH {
        if cur_ref <= 0 {
            break;
        }
        let idx = (cur_ref - 1) as usize;
        let Some(exp) = pkg.exports.get(idx) else {
            break;
        };
        let (props, _) = parse_object_props(pkg, pkg_bytes, exp, false)?;

        if base_texture.is_none() {
            base_texture = get_object(&props, "MobileBaseTexture")
                .filter(|&v| v > 0)
                .or_else(|| get_object(&props, "FlattenedTexture").filter(|&v| v > 0));
        }
        if normal_texture.is_none() {
            normal_texture = get_object(&props, "MobileNormalTexture").filter(|&v| v > 0);
        }
        if emissive_texture.is_none() {
            emissive_texture = get_object(&props, "MobileEmissiveTexture").filter(|&v| v > 0);
        }
        if specular_color.is_none() {
            specular_color = get_linear_color(&props, "MobileSpecularColor")
                .map(|c| [c[0], c[1], c[2]]);
        }
        if specular_power.is_none() {
            specular_power = get_float(&props, "MobileSpecularPower");
        }
        if blend_mode.is_none() {
            blend_mode = BlendMode::from_enum(get_enum(&props, "BlendMode"));
        }
        if unlit.is_none() {
            if let Some(lm) = get_enum(&props, "LightingModel") {
                unlit = Some(lm.eq_ignore_ascii_case("MLM_Unlit"));
            }
        }

        match get_object(&props, "Parent") {
            Some(parent) if parent > 0 && parent != cur_ref => cur_ref = parent,
            _ => break,
        }
    }

    let is_sky_name = root_exp.name.to_ascii_lowercase().contains("sky");

    Ok(Some(ResolvedMaterial {
        name: root_exp.name.clone(),
        base_texture,
        normal_texture,
        emissive_texture,
        specular_color: specular_color.unwrap_or([0.45, 0.45, 0.48]),
        specular_power: specular_power.unwrap_or(16.0).clamp(2.0, 128.0),
        blend_mode: blend_mode.unwrap_or(BlendMode::Opaque),
        unlit: unlit.unwrap_or(is_sky_name),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ue3::Export;

    fn mk_mat_bytes(parent: Option<i32>, base_tex: Option<i32>, norm_tex: Option<i32>, additive: bool) -> Vec<u8> {
        // Name table:
        // 0: None, 1: ObjectProperty, 2: ByteProperty, 3: Parent, 4: MobileBaseTexture,
        // 5: MobileNormalTexture, 6: BlendMode, 7: EBlendMode, 8: BLEND_Additive
        let mut b = vec![0u8; 4]; // NetIndex
        let pf = |buf: &mut Vec<u8>, idx: i32| {
            buf.extend_from_slice(&idx.to_le_bytes());
            buf.extend_from_slice(&0i32.to_le_bytes());
        };
        if let Some(p) = parent {
            pf(&mut b, 3);
            pf(&mut b, 1);
            b.extend_from_slice(&4i32.to_le_bytes());
            b.extend_from_slice(&0i32.to_le_bytes());
            b.extend_from_slice(&p.to_le_bytes());
        }
        if let Some(t) = base_tex {
            pf(&mut b, 4);
            pf(&mut b, 1);
            b.extend_from_slice(&4i32.to_le_bytes());
            b.extend_from_slice(&0i32.to_le_bytes());
            b.extend_from_slice(&t.to_le_bytes());
        }
        if let Some(n) = norm_tex {
            pf(&mut b, 5);
            pf(&mut b, 1);
            b.extend_from_slice(&4i32.to_le_bytes());
            b.extend_from_slice(&0i32.to_le_bytes());
            b.extend_from_slice(&n.to_le_bytes());
        }
        if additive {
            pf(&mut b, 6);
            pf(&mut b, 2);
            b.extend_from_slice(&8i32.to_le_bytes());
            b.extend_from_slice(&0i32.to_le_bytes());
            pf(&mut b, 7);
            pf(&mut b, 8);
        }
        pf(&mut b, 0);
        b
    }

    #[test]
    fn test_material_instance_inheritance_and_cycle_guard() {
        let names = vec![
            "None".into(),
            "ObjectProperty".into(),
            "ByteProperty".into(),
            "Parent".into(),
            "MobileBaseTexture".into(),
            "MobileNormalTexture".into(),
            "BlendMode".into(),
            "EBlendMode".into(),
            "BLEND_Additive".into(),
        ];
        // Export 1: Parent Material (base=10, norm=11, additive)
        // Export 2: MIC overriding base=12, inheriting norm=11 & additive
        // Export 3: Self-cyclic Parent=3
        let b1 = mk_mat_bytes(None, Some(10), Some(11), true);
        let b2 = mk_mat_bytes(Some(1), Some(12), None, false);
        let b3 = mk_mat_bytes(Some(3), None, None, false);

        let mut blob = Vec::new();
        let off1 = 0;
        blob.extend_from_slice(&b1);
        let off2 = blob.len();
        blob.extend_from_slice(&b2);
        let off3 = blob.len();
        blob.extend_from_slice(&b3);

        let mk_exp = |name: &str, off: usize, len: usize| Export {
            class_index: 0,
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
            imports: vec![],
            exports: vec![
                mk_exp("M_Parent", off1, b1.len()),
                mk_exp("M_Inst", off2, b2.len()),
                mk_exp("M_Cycle", off3, b3.len()),
            ],
        };

        let m = resolve_material(&pkg, &blob, 2).unwrap().unwrap();
        assert_eq!(m.name, "M_Inst");
        assert_eq!(m.base_texture, Some(12));
        assert_eq!(m.normal_texture, Some(11));
        assert_eq!(m.blend_mode, BlendMode::Additive);

        // Cyclic parent must terminate cleanly without infinite loop
        let cyc = resolve_material(&pkg, &blob, 3).unwrap().unwrap();
        assert_eq!(cyc.base_texture, None);

        // Non-positive or OOB ref returns Ok(None)
        assert_eq!(resolve_material(&pkg, &blob, 0).unwrap(), None);
        assert_eq!(resolve_material(&pkg, &blob, -1).unwrap(), None);
        assert!(!m.unlit);
    }

    #[test]
    fn test_material_unlit_lighting_model_and_sky_fallback() {
        let pf = |buf: &mut Vec<u8>, idx: i32| {
            buf.extend_from_slice(&idx.to_le_bytes());
            buf.extend_from_slice(&0i32.to_le_bytes());
        };
        let names = vec![
            "None".into(),
            "ByteProperty".into(),
            "LightingModel".into(),
            "EMaterialLightingModel".into(),
            "MLM_Unlit".into(),
        ];
        let mut unlit_bytes = vec![0u8; 4];
        pf(&mut unlit_bytes, 2); // LightingModel
        pf(&mut unlit_bytes, 1); // ByteProperty
        unlit_bytes.extend_from_slice(&8i32.to_le_bytes());
        unlit_bytes.extend_from_slice(&0i32.to_le_bytes());
        pf(&mut unlit_bytes, 3); // EMaterialLightingModel
        pf(&mut unlit_bytes, 4); // MLM_Unlit
        pf(&mut unlit_bytes, 0);

        let mut empty_bytes = vec![0u8; 4];
        pf(&mut empty_bytes, 0);

        let mut blob = Vec::new();
        let o1 = 0;
        blob.extend_from_slice(&unlit_bytes);
        let o2 = blob.len();
        blob.extend_from_slice(&empty_bytes);

        let mk_exp = |name: &str, off: usize, len: usize| Export {
            class_index: 0,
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
            imports: vec![],
            exports: vec![
                mk_exp("M_CustomUnlit", o1, unlit_bytes.len()),
                mk_exp("M_SkyDome_04", o2, empty_bytes.len()),
            ],
        };
        assert!(resolve_material(&pkg, &blob, 1).unwrap().unwrap().unlit);
        assert!(resolve_material(&pkg, &blob, 2).unwrap().unwrap().unlit);
    }
}
