use crate::ue3::{Export, Package, RF_HAS_STACK, read_fname, read_fstring};
use crate::{Error, Reader};

#[derive(Debug, Clone, PartialEq)]
pub enum PropValue {
    Int(i32),
    Float(f32),
    Bool(bool),
    Byte(u8),
    Enum(String, String),
    Name(String),
    Str(String),
    Object(i32),
    Struct(String, Vec<u8>),
    Array(Vec<u8>),
    Raw(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Prop {
    pub name: String,
    pub array_index: i32,
    pub value: PropValue,
}

/// Parses a UE3 object's tagged property block starting at `export.serial_offset`,
/// returning `(properties, absolute_offset_after_none_in_pkg_bytes)`.
pub fn parse_object_props(
    pkg: &Package,
    pkg_bytes: &[u8],
    export: &Export,
    is_component: bool,
) -> Result<(Vec<Prop>, usize), Error> {
    let (start, end) = export.byte_range(pkg_bytes.len())?;
    let mut r = Reader::new(&pkg_bytes[start..end]);

    if (export.object_flags & RF_HAS_STACK) != 0 {
        let node = r.read_i32()?;
        let _state_node = r.read_i32()?;
        let _probe_mask = r.read_u64()?;
        let _latent_action = r.read_u16()?;
        if node != 0 {
            let _offset = r.read_i32()?;
        }
    }

    if is_component {
        let template_owner_class = r.read_i32()?;
        if template_owner_class != 0 {
            let _template_name = read_fname(&mut r, &pkg.names)?;
        }
    }

    // Standard UObject NetIndex prefix before tagged properties.
    let _net_index = r.read_i32()?;

    let props = read_prop_list(pkg, &mut r)?;
    Ok((props, start + r.pos()))
}

/// Parses a tagged property list inside a nested struct (no NetIndex prefix),
/// returning `(properties, bytes_consumed)`.
pub fn parse_struct_props(pkg: &Package, data: &[u8]) -> Result<(Vec<Prop>, usize), Error> {
    let mut r = Reader::new(data);
    let props = read_prop_list(pkg, &mut r)?;
    Ok((props, r.pos()))
}

fn read_prop_list(pkg: &Package, r: &mut Reader<'_>) -> Result<Vec<Prop>, Error> {
    let mut props = Vec::new();
    loop {
        let name = read_fname(r, &pkg.names)?;
        if name == "None" {
            return Ok(props);
        }
        let ptype = read_fname(r, &pkg.names)?;
        let size_i32 = r.read_i32()?;
        let size = usize::try_from(size_i32)
            .map_err(|_| Error::new(format!("negative property size {size_i32} for '{name}'")))?;
        let array_index = r.read_i32()?;

        let value = match ptype.as_str() {
            "BoolProperty" => {
                // In UE3 v788, BoolProperty stores its 1-byte value directly in the tag (size == 0).
                let b = r.read_u8()?;
                if size > 0 {
                    r.skip(size)?;
                }
                PropValue::Bool(b != 0)
            }
            "IntProperty" => {
                if size != 4 {
                    return Err(Error::new(format!("IntProperty '{name}' bad size {size}")));
                }
                PropValue::Int(r.read_i32()?)
            }
            "FloatProperty" => {
                if size != 4 {
                    return Err(Error::new(format!("FloatProperty '{name}' bad size {size}")));
                }
                PropValue::Float(r.read_f32()?)
            }
            "ObjectProperty" | "ComponentProperty" | "InterfaceProperty" => {
                if size == 4 {
                    PropValue::Object(r.read_i32()?)
                } else {
                    PropValue::Raw(r.read_bytes(size)?.to_vec())
                }
            }
            "NameProperty" => {
                if size != 8 {
                    return Err(Error::new(format!("NameProperty '{name}' bad size {size}")));
                }
                PropValue::Name(read_fname(r, &pkg.names)?)
            }
            "StrProperty" => {
                let raw = r.read_bytes(size)?;
                let mut sr = Reader::new(raw);
                let s = if raw.is_empty() {
                    String::new()
                } else {
                    read_fstring(&mut sr)?
                };
                PropValue::Str(s)
            }
            "ByteProperty" => {
                let enum_name = read_fname(r, &pkg.names)?;
                if size == 8 {
                    let enum_val = read_fname(r, &pkg.names)?;
                    PropValue::Enum(enum_name, enum_val)
                } else if size == 1 {
                    PropValue::Byte(r.read_u8()?)
                } else {
                    PropValue::Raw(r.read_bytes(size)?.to_vec())
                }
            }
            "StructProperty" => {
                let struct_name = read_fname(r, &pkg.names)?;
                let raw = r.read_bytes(size)?.to_vec();
                PropValue::Struct(struct_name, raw)
            }
            "ArrayProperty" => PropValue::Array(r.read_bytes(size)?.to_vec()),
            _ => PropValue::Raw(r.read_bytes(size)?.to_vec()),
        };

        props.push(Prop {
            name,
            array_index,
            value,
        });
    }
}

pub fn get_int(props: &[Prop], name: &str) -> Option<i32> {
    props.iter().find_map(|p| match (&p.value, p.name.as_str()) {
        (PropValue::Int(v), n) if n == name => Some(*v),
        _ => None,
    })
}

pub fn get_float(props: &[Prop], name: &str) -> Option<f32> {
    props.iter().find_map(|p| match (&p.value, p.name.as_str()) {
        (PropValue::Float(v), n) if n == name => Some(*v),
        _ => None,
    })
}

pub fn get_bool(props: &[Prop], name: &str) -> Option<bool> {
    props.iter().find_map(|p| match (&p.value, p.name.as_str()) {
        (PropValue::Bool(v), n) if n == name => Some(*v),
        _ => None,
    })
}

pub fn get_name<'a>(props: &'a [Prop], name: &str) -> Option<&'a str> {
    props.iter().find_map(|p| match (&p.value, p.name.as_str()) {
        (PropValue::Name(v), n) if n == name => Some(v.as_str()),
        _ => None,
    })
}

pub fn get_str<'a>(props: &'a [Prop], name: &str) -> Option<&'a str> {
    props.iter().find_map(|p| match (&p.value, p.name.as_str()) {
        (PropValue::Str(v), n) if n == name => Some(v.as_str()),
        _ => None,
    })
}

pub fn get_object(props: &[Prop], name: &str) -> Option<i32> {
    props.iter().find_map(|p| match (&p.value, p.name.as_str()) {
        (PropValue::Object(v), n) if n == name => Some(*v),
        _ => None,
    })
}

pub fn get_enum<'a>(props: &'a [Prop], name: &str) -> Option<&'a str> {
    props.iter().find_map(|p| match (&p.value, p.name.as_str()) {
        (PropValue::Enum(_, v), n) if n == name => Some(v.as_str()),
        _ => None,
    })
}

pub fn get_struct<'a>(props: &'a [Prop], name: &str) -> Option<(&'a str, &'a [u8])> {
    props.iter().find_map(|p| match (&p.value, p.name.as_str()) {
        (PropValue::Struct(s, b), n) if n == name => Some((s.as_str(), b.as_slice())),
        _ => None,
    })
}

pub fn get_array<'a>(props: &'a [Prop], name: &str) -> Option<&'a [u8]> {
    props.iter().find_map(|p| match (&p.value, p.name.as_str()) {
        (PropValue::Array(b), n) if n == name => Some(b.as_slice()),
        _ => None,
    })
}

pub fn get_vec3(props: &[Prop], name: &str) -> Option<[f32; 3]> {
    let (_, raw) = get_struct(props, name)?;
    if raw.len() < 12 {
        return None;
    }
    Some([
        f32::from_le_bytes(raw[0..4].try_into().ok()?),
        f32::from_le_bytes(raw[4..8].try_into().ok()?),
        f32::from_le_bytes(raw[8..12].try_into().ok()?),
    ])
}

pub fn get_rotator(props: &[Prop], name: &str) -> Option<[i32; 3]> {
    let (_, raw) = get_struct(props, name)?;
    if raw.len() < 12 {
        return None;
    }
    Some([
        i32::from_le_bytes(raw[0..4].try_into().ok()?),
        i32::from_le_bytes(raw[4..8].try_into().ok()?),
        i32::from_le_bytes(raw[8..12].try_into().ok()?),
    ])
}

pub fn get_linear_color(props: &[Prop], name: &str) -> Option<[f32; 4]> {
    let (_, raw) = get_struct(props, name)?;
    if raw.len() < 16 {
        return None;
    }
    Some([
        f32::from_le_bytes(raw[0..4].try_into().ok()?),
        f32::from_le_bytes(raw[4..8].try_into().ok()?),
        f32::from_le_bytes(raw[8..12].try_into().ok()?),
        f32::from_le_bytes(raw[12..16].try_into().ok()?),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_pkg(names: &[&str]) -> Package {
        Package {
            folder: "None".into(),
            package_flags: 0,
            engine_version: 7748,
            cooker_version: 56,
            total_header_size: 12,
            names: names.iter().map(|s| (*s).into()).collect(),
            imports: vec![],
            exports: vec![],
        }
    }

    fn push_fname(buf: &mut Vec<u8>, idx: i32) {
        buf.extend_from_slice(&idx.to_le_bytes());
        buf.extend_from_slice(&0i32.to_le_bytes());
    }

    fn build_sample_props() -> (Package, Vec<u8>) {
        // 0: None, 1: IntProperty, 2: FloatProperty, 3: BoolProperty, 4: ByteProperty,
        // 5: NameProperty, 6: StrProperty, 7: ObjectProperty, 8: StructProperty, 9: ArrayProperty,
        // 10: SizeX, 11: Speed, 12: SRGB, 13: Format, 14: EPixelFormat, 15: PF_ASTC_8x8,
        // 16: Tag, 17: Label, 18: Ref, 19: Location, 20: Vector, 21: Items, 22: ByteVal
        let pkg = mk_pkg(&[
            "None",
            "IntProperty",
            "FloatProperty",
            "BoolProperty",
            "ByteProperty",
            "NameProperty",
            "StrProperty",
            "ObjectProperty",
            "StructProperty",
            "ArrayProperty",
            "SizeX",
            "Speed",
            "SRGB",
            "Format",
            "EPixelFormat",
            "PF_ASTC_8x8",
            "Tag",
            "Label",
            "Ref",
            "Location",
            "Vector",
            "Items",
            "ByteVal",
        ]);
        let mut b = Vec::new();
        // SizeX: IntProperty = 1024
        push_fname(&mut b, 10);
        push_fname(&mut b, 1);
        b.extend_from_slice(&4i32.to_le_bytes());
        b.extend_from_slice(&0i32.to_le_bytes());
        b.extend_from_slice(&1024i32.to_le_bytes());
        // Speed: FloatProperty = 1.5
        push_fname(&mut b, 11);
        push_fname(&mut b, 2);
        b.extend_from_slice(&4i32.to_le_bytes());
        b.extend_from_slice(&0i32.to_le_bytes());
        b.extend_from_slice(&1.5f32.to_le_bytes());
        // SRGB: BoolProperty = true (size 0, 1-byte bool inline)
        push_fname(&mut b, 12);
        push_fname(&mut b, 3);
        b.extend_from_slice(&0i32.to_le_bytes());
        b.extend_from_slice(&0i32.to_le_bytes());
        b.push(1);
        // Format: ByteProperty enum EPixelFormat::PF_ASTC_8x8 (size 8)
        push_fname(&mut b, 13);
        push_fname(&mut b, 4);
        b.extend_from_slice(&8i32.to_le_bytes());
        b.extend_from_slice(&0i32.to_le_bytes());
        push_fname(&mut b, 14);
        push_fname(&mut b, 15);
        // ByteVal: ByteProperty raw u8 = 42 (size 1)
        push_fname(&mut b, 22);
        push_fname(&mut b, 4);
        b.extend_from_slice(&1i32.to_le_bytes());
        b.extend_from_slice(&0i32.to_le_bytes());
        push_fname(&mut b, 0);
        b.push(42);
        // Tag: NameProperty = "Label"
        push_fname(&mut b, 16);
        push_fname(&mut b, 5);
        b.extend_from_slice(&8i32.to_le_bytes());
        b.extend_from_slice(&0i32.to_le_bytes());
        push_fname(&mut b, 17);
        // Label: StrProperty = "Sword"
        push_fname(&mut b, 17);
        push_fname(&mut b, 6);
        b.extend_from_slice(&10i32.to_le_bytes());
        b.extend_from_slice(&0i32.to_le_bytes());
        b.extend_from_slice(&6i32.to_le_bytes());
        b.extend_from_slice(b"Sword\0");
        // Ref: ObjectProperty = -5
        push_fname(&mut b, 18);
        push_fname(&mut b, 7);
        b.extend_from_slice(&4i32.to_le_bytes());
        b.extend_from_slice(&0i32.to_le_bytes());
        b.extend_from_slice(&(-5i32).to_le_bytes());
        // Location: StructProperty(Vector) = (1, 2, 3)
        push_fname(&mut b, 19);
        push_fname(&mut b, 8);
        b.extend_from_slice(&12i32.to_le_bytes());
        b.extend_from_slice(&0i32.to_le_bytes());
        push_fname(&mut b, 20);
        for f in [1.0f32, 2.0, 3.0] {
            b.extend_from_slice(&f.to_le_bytes());
        }
        // Items: ArrayProperty = [0xAA, 0xBB]
        push_fname(&mut b, 21);
        push_fname(&mut b, 9);
        b.extend_from_slice(&2i32.to_le_bytes());
        b.extend_from_slice(&0i32.to_le_bytes());
        b.extend_from_slice(&[0xAA, 0xBB]);
        // Terminator None
        push_fname(&mut b, 0);
        (pkg, b)
    }

    #[test]
    fn test_parse_all_prop_types_and_prefixes() {
        let (pkg, prop_bytes) = build_sample_props();

        // 1. Standard object (4-byte NetIndex prefix) + 4 trailing binary bytes
        let mut buf = vec![0xDE, 0xAD, 0xBE, 0xEF]; // NetIndex
        buf.extend_from_slice(&prop_bytes);
        let expected_after = buf.len();
        buf.extend_from_slice(&[1, 2, 3, 4]);
        let exp = Export {
            class_index: 0,
            super_index: 0,
            outer_index: 0,
            name: "Obj".into(),
            object_flags: 0,
            serial_size: buf.len() as i32,
            serial_offset: 0,
        };
        let (props, after) = parse_object_props(&pkg, &buf, &exp, false).unwrap();
        assert_eq!(after, expected_after);
        assert_eq!(get_int(&props, "SizeX"), Some(1024));
        assert_eq!(get_float(&props, "Speed"), Some(1.5));
        assert_eq!(get_bool(&props, "SRGB"), Some(true));
        assert_eq!(get_enum(&props, "Format"), Some("PF_ASTC_8x8"));
        assert_eq!(get_name(&props, "Tag"), Some("Label"));
        assert_eq!(get_str(&props, "Label"), Some("Sword"));
        assert_eq!(get_object(&props, "Ref"), Some(-5));
        assert_eq!(get_vec3(&props, "Location"), Some([1.0, 2.0, 3.0]));
        assert_eq!(get_array(&props, "Items"), Some(&[0xAA, 0xBB][..]));

        // 2. RF_HasStack actor (22-byte StateFrame with Node != 0 + 4-byte NetIndex)
        let mut stack_buf = Vec::new();
        stack_buf.extend_from_slice(&(-118i32).to_le_bytes()); // Node
        stack_buf.extend_from_slice(&(-118i32).to_le_bytes()); // StateNode
        stack_buf.extend_from_slice(&0u64.to_le_bytes()); // ProbeMask
        stack_buf.extend_from_slice(&0u16.to_le_bytes()); // LatentAction
        stack_buf.extend_from_slice(&(-1i32).to_le_bytes()); // Offset (since Node != 0)
        stack_buf.extend_from_slice(&0u32.to_le_bytes()); // NetIndex
        stack_buf.extend_from_slice(&prop_bytes);
        let stack_exp = Export {
            object_flags: RF_HAS_STACK,
            serial_size: stack_buf.len() as i32,
            ..exp.clone()
        };
        let (props2, after2) = parse_object_props(&pkg, &stack_buf, &stack_exp, false).unwrap();
        assert_eq!(after2, stack_buf.len());
        assert_eq!(get_int(&props2, "SizeX"), Some(1024));

        // 3. Component (8-byte prefix: TemplateOwnerClass + NetIndex)
        let mut comp_buf = vec![0u8; 8];
        comp_buf.extend_from_slice(&prop_bytes);
        let comp_exp = Export {
            serial_size: comp_buf.len() as i32,
            ..exp
        };
        let (props3, after3) = parse_object_props(&pkg, &comp_buf, &comp_exp, true).unwrap();
        assert_eq!(after3, comp_buf.len());
        assert_eq!(get_int(&props3, "SizeX"), Some(1024));

        // 4. Struct props directly
        let (sprops, safter) = parse_struct_props(&pkg, &prop_bytes).unwrap();
        assert_eq!(safter, prop_bytes.len());
        assert_eq!(get_str(&sprops, "Label"), Some("Sword"));
    }

    #[test]
    fn test_reject_malformed_props() {
        let (pkg, _) = build_sample_props();
        // Truncated property tag
        assert!(parse_struct_props(&pkg, &[0, 0, 0]).is_err());
        // Huge property size
        let mut bad = Vec::new();
        push_fname(&mut bad, 10);
        push_fname(&mut bad, 9); // ArrayProperty
        bad.extend_from_slice(&i32::MAX.to_le_bytes());
        bad.extend_from_slice(&0i32.to_le_bytes());
        assert!(parse_struct_props(&pkg, &bad).is_err());
    }
}
