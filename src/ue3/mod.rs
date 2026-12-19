use crate::{Error, Reader};

pub mod anim;
pub mod audio;
pub mod material;
pub mod props;
pub mod skeletal_mesh;
pub mod static_mesh;
pub mod texture;

pub const MAGIC: u32 = 0x9E2A_83C1;
pub const FILE_VERSION: u16 = 788;
pub const LICENSEE_VERSION: u16 = 1;
pub const MAX_OUTER_DEPTH: usize = 64;
pub const RF_HAS_STACK: u64 = 0x0200_0000_0000_0000;

pub const BULKDATA_STORE_IN_SEPARATE_FILE: u32 = 0x01;
pub const BULKDATA_UNUSED: u32 = 0x20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BulkDataHeader {
    pub flags: u32,
    pub element_count: u32,
    pub size_on_disk: u32,
    pub offset_in_file: u32,
}

impl BulkDataHeader {
    pub fn is_inline(&self) -> bool {
        (self.flags & (BULKDATA_STORE_IN_SEPARATE_FILE | BULKDATA_UNUSED)) == 0
            && self.size_on_disk > 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    pub class_package: String,
    pub class_name: String,
    pub outer_index: i32,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Export {
    pub class_index: i32,
    pub super_index: i32,
    pub outer_index: i32,
    pub name: String,
    pub object_flags: u64,
    pub serial_size: i32,
    pub serial_offset: i32,
}

impl Export {
    pub fn byte_range(&self, pkg_len: usize) -> Result<(usize, usize), Error> {
        let start = usize::try_from(self.serial_offset)
            .map_err(|_| Error::new(format!("negative serial_offset {}", self.serial_offset)))?;
        let size = usize::try_from(self.serial_size)
            .map_err(|_| Error::new(format!("negative serial_size {}", self.serial_size)))?;
        let end = start
            .checked_add(size)
            .ok_or_else(|| Error::new("export range overflow"))?;
        if end > pkg_len {
            return Err(Error::new(format!(
                "export '{}' range {start}..{end} exceeds package len {pkg_len}",
                self.name
            )));
        }
        Ok((start, end))
    }

    pub fn slice<'a>(&self, pkg_bytes: &'a [u8]) -> Result<&'a [u8], Error> {
        let (start, end) = self.byte_range(pkg_bytes.len())?;
        Ok(&pkg_bytes[start..end])
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub folder: String,
    pub package_flags: u32,
    pub engine_version: u32,
    pub cooker_version: u32,
    pub total_header_size: u32,
    pub names: Vec<String>,
    pub imports: Vec<Import>,
    pub exports: Vec<Export>,
}

pub fn parse_total_header_size(prefix: &[u8]) -> Result<u32, Error> {
    let mut r = Reader::new(prefix);
    let tag = r.read_u32()?;
    if tag != MAGIC {
        return Err(Error::new(format!("invalid UE3 magic 0x{tag:08X}")));
    }
    let ver = r.read_u16()?;
    let lic = r.read_u16()?;
    if ver != FILE_VERSION || lic != LICENSEE_VERSION {
        return Err(Error::new(format!(
            "unsupported UE3 version {ver}/{lic} (expected {FILE_VERSION}/{LICENSEE_VERSION})"
        )));
    }
    let total_header_size = r.read_u32()?;
    if total_header_size < 12 {
        return Err(Error::new(format!(
            "invalid total_header_size {total_header_size}"
        )));
    }
    Ok(total_header_size)
}

pub fn parse_package(header: &[u8]) -> Result<Package, Error> {
    let total_header_size = parse_total_header_size(header)?;
    let header_len = to_usize(total_header_size)?;
    if header_len > header.len() {
        return Err(Error::new(format!(
            "total_header_size {total_header_size} exceeds buffer len {}",
            header.len()
        )));
    }

    let mut r = Reader::new(&header[..header_len]);
    r.seek(12)?;

    let folder = read_fstring(&mut r)?;
    let package_flags = r.read_u32()?;
    let name_count = r.read_u32()?;
    let name_offset = r.read_u32()?;
    let export_count = r.read_u32()?;
    let export_offset = r.read_u32()?;
    let import_count = r.read_u32()?;
    let import_offset = r.read_u32()?;
    // 5 u32 offsets/counts (depends, import/export GUIDs, thumbnails) + 16-byte package GUID.
    r.skip(20 + 16)?;
    // Generations: TArray<FGenerationInfo> (12 bytes each).
    skip_array(&mut r, 12)?;
    let engine_version = r.read_u32()?;
    let cooker_version = r.read_u32()?;
    let compression_flags = r.read_u32()?;
    let compressed_chunks = r.read_u32()?;
    if compression_flags != 0 || compressed_chunks != 0 {
        return Err(Error::new(format!(
            "compressed UE3 packages are unsupported (flags={compression_flags}, chunks={compressed_chunks})"
        )));
    }

    let names = read_table(&mut r, name_count, name_offset, 12, |r| {
        let s = read_fstring(r)?;
        r.skip(8)?; // name flags
        Ok(s)
    })?;
    let imports = read_table(&mut r, import_count, import_offset, 28, |r| {
        Ok(Import {
            class_package: read_fname(r, &names)?,
            class_name: read_fname(r, &names)?,
            outer_index: r.read_i32()?,
            name: read_fname(r, &names)?,
        })
    })?;
    let exports = read_table(&mut r, export_count, export_offset, 68, |r| {
        let class_index = r.read_i32()?;
        let super_index = r.read_i32()?;
        let outer_index = r.read_i32()?;
        let name = read_fname(r, &names)?;
        r.skip(4)?; // archetype
        let object_flags = r.read_u64()?;
        let serial_size = r.read_i32()?;
        let serial_offset = r.read_i32()?;
        r.skip(4)?; // export_flags
        skip_array(r, 4)?; // net_objects: TArray<i32>
        r.skip(16 + 4)?; // package_guid + package_flags
        Ok(Export {
            class_index,
            super_index,
            outer_index,
            name,
            object_flags,
            serial_size,
            serial_offset,
        })
    })?;

    Ok(Package {
        folder,
        package_flags,
        engine_version,
        cooker_version,
        total_header_size,
        names,
        imports,
        exports,
    })
}

impl Package {
    pub fn object_name(&self, idx: i32) -> Result<&str, Error> {
        Ok(self.lookup(idx)?.0)
    }

    pub fn class_name(&self, class_index: i32) -> Result<&str, Error> {
        if class_index == 0 {
            Ok("Class")
        } else {
            self.object_name(class_index)
        }
    }

    pub fn outer_path(&self, outer_index: i32) -> Result<String, Error> {
        let (mut parts, len) = self.outer_parts(outer_index)?;
        parts[..len].reverse();
        Ok(parts[..len].join("."))
    }

    pub(crate) fn outer_parts(
        &self,
        mut outer_index: i32,
    ) -> Result<([&str; MAX_OUTER_DEPTH], usize), Error> {
        let mut parts = [""; MAX_OUTER_DEPTH];
        let mut len = 0;
        while outer_index != 0 {
            if len == MAX_OUTER_DEPTH {
                return Err(Error::new(format!(
                    "outer_index depth exceeds {MAX_OUTER_DEPTH}"
                )));
            }
            let (name, next) = self.lookup(outer_index)?;
            parts[len] = name;
            len += 1;
            outer_index = next;
        }
        Ok((parts, len))
    }

    pub fn export_path(&self, export: &Export) -> Result<String, Error> {
        let outer = self.outer_path(export.outer_index)?;
        if outer.is_empty() {
            Ok(export.name.clone())
        } else {
            Ok(format!("{outer}.{}", export.name))
        }
    }

    fn lookup(&self, idx: i32) -> Result<(&str, i32), Error> {
        let Some(pos) = idx.unsigned_abs().checked_sub(1) else {
            return Ok(("None", 0));
        };
        let i = to_usize(pos)?;
        if idx < 0 {
            self.imports
                .get(i)
                .map(|imp| (imp.name.as_str(), imp.outer_index))
                .ok_or_else(|| Error::new(format!("import index {idx} out of bounds")))
        } else {
            self.exports
                .get(i)
                .map(|exp| (exp.name.as_str(), exp.outer_index))
                .ok_or_else(|| Error::new(format!("export index {idx} out of bounds")))
        }
    }
}

pub(crate) fn to_usize(n: u32) -> Result<usize, Error> {
    usize::try_from(n).map_err(|_| Error::new("integer exceeds usize"))
}

pub(crate) fn read_bulk_header(r: &mut Reader<'_>) -> Result<BulkDataHeader, Error> {
    Ok(BulkDataHeader {
        flags: r.read_u32()?,
        element_count: r.read_u32()?,
        size_on_disk: r.read_u32()?,
        offset_in_file: r.read_u32()?,
    })
}

pub(crate) fn read_bulk_inline<'a>(r: &mut Reader<'a>) -> Result<(BulkDataHeader, &'a [u8]), Error> {
    let hdr = read_bulk_header(r)?;
    let data = if hdr.is_inline() {
        r.read_bytes(to_usize(hdr.size_on_disk)?)?
    } else {
        &[]
    };
    Ok((hdr, data))
}

pub(crate) fn read_bulk_array<'a>(r: &mut Reader<'a>) -> Result<(u32, u32, &'a [u8]), Error> {
    let elem_size = r.read_u32()?;
    let count = r.read_u32()?;
    let total = to_usize(elem_size)?
        .checked_mul(to_usize(count)?)
        .ok_or_else(|| Error::new("bulk array byte length overflow"))?;
    let bytes = r.read_bytes(total)?;
    Ok((elem_size, count, bytes))
}

fn skip_array(r: &mut Reader<'_>, elem_size: usize) -> Result<(), Error> {
    let count = to_usize(r.read_u32()?)?;
    let bytes = count
        .checked_mul(elem_size)
        .ok_or_else(|| Error::new("array byte length overflow"))?;
    r.skip(bytes)
}

fn read_table<T>(
    r: &mut Reader<'_>,
    count: u32,
    offset: u32,
    min_size: usize,
    mut parse_one: impl FnMut(&mut Reader<'_>) -> Result<T, Error>,
) -> Result<Vec<T>, Error> {
    if count == 0 {
        return Ok(Vec::new());
    }
    let count = to_usize(count)?;
    r.seek(to_usize(offset)?)?;
    if count > r.remaining() / min_size {
        return Err(Error::new(format!(
            "table count {count} exceeds remaining {} bytes",
            r.remaining()
        )));
    }
    let mut out = Vec::new();
    out.try_reserve_exact(count)
        .map_err(|_| Error::new(format!("cannot allocate table of {count} entries")))?;
    for _ in 0..count {
        out.push(parse_one(r)?);
    }
    Ok(out)
}

pub(crate) fn read_fstring(r: &mut Reader<'_>) -> Result<String, Error> {
    let len = r.read_i32()?;
    if len == 0 {
        Ok(String::new())
    } else if len > 0 {
        let bytes = r.read_bytes(to_usize(len.unsigned_abs())?)?;
        let bytes = bytes.strip_suffix(&[0]).unwrap_or(bytes);
        Ok(bytes.iter().map(|&b| char::from(b)).collect())
    } else {
        let chars = len
            .checked_neg()
            .ok_or_else(|| Error::new("invalid FString length i32::MIN"))?;
        let byte_len = to_usize(chars.unsigned_abs())?
            .checked_mul(2)
            .ok_or_else(|| Error::new("FString byte length overflow"))?;
        let bytes = r.read_bytes(byte_len)?;
        let bytes = bytes.strip_suffix(&[0, 0]).unwrap_or(bytes);
        Ok(char::decode_utf16(
            bytes
                .as_chunks::<2>()
                .0
                .iter()
                .copied()
                .map(u16::from_le_bytes),
        )
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect())
    }
}

pub(crate) fn read_fname(r: &mut Reader<'_>, names: &[String]) -> Result<String, Error> {
    let index = r.read_i32()?;
    let number = r.read_i32()?;
    let base = usize::try_from(index)
        .ok()
        .and_then(|i| names.get(i))
        .ok_or_else(|| {
            Error::new(format!(
                "FName index {index} out of bounds (len {})",
                names.len()
            ))
        })?;
    if number <= 0 {
        Ok(base.clone())
    } else {
        Ok(format!("{base}_{}", number - 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enc_fstr_latin1(bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(4 + bytes.len() + 1);
        out.extend_from_slice(&i32::try_from(bytes.len() + 1).unwrap().to_le_bytes());
        out.extend_from_slice(bytes);
        out.push(0);
        out
    }

    fn enc_fstr_utf16(s: &str) -> Vec<u8> {
        let mut units: Vec<u16> = s.encode_utf16().collect();
        units.push(0);
        let len = -i32::try_from(units.len()).unwrap();
        let mut out = Vec::with_capacity(4 + units.len() * 2);
        out.extend_from_slice(&len.to_le_bytes());
        for u in units {
            out.extend_from_slice(&u.to_le_bytes());
        }
        out
    }

    fn patch_u32(buf: &mut [u8], at: usize, val: u32) {
        buf[at..at + 4].copy_from_slice(&val.to_le_bytes());
    }

    fn push_fname(buf: &mut Vec<u8>, index: i32, number: i32) {
        buf.extend_from_slice(&index.to_le_bytes());
        buf.extend_from_slice(&number.to_le_bytes());
    }

    struct RawImport {
        class_pkg: i32,
        class_name: i32,
        outer: i32,
        name: i32,
    }

    struct RawExport<'a> {
        class: i32,
        super_idx: i32,
        outer: i32,
        name: (i32, i32),
        serial_size: i32,
        serial_offset: i32,
        net_objects: &'a [i32],
    }

    struct RawPackage<'a> {
        magic: u32,
        ver: u16,
        lic: u16,
        folder: Vec<u8>,
        package_flags: u32,
        generations: u32,
        engine_version: u32,
        cooker_version: u32,
        compression_flags: u32,
        compressed_chunks: u32,
        names: &'a [Vec<u8>],
        imports: &'a [RawImport],
        exports: &'a [RawExport<'a>],
    }

    impl Default for RawPackage<'_> {
        fn default() -> Self {
            Self {
                magic: MAGIC,
                ver: FILE_VERSION,
                lic: LICENSEE_VERSION,
                folder: enc_fstr_latin1(b"None"),
                package_flags: 0x1001,
                generations: 0,
                engine_version: 7748,
                cooker_version: 56,
                compression_flags: 0,
                compressed_chunks: 0,
                names: &[],
                imports: &[],
                exports: &[],
            }
        }
    }

    struct BuiltPackage {
        bytes: Vec<u8>,
        name_count_at: usize,
        name_offset_at: usize,
        export_count_at: usize,
        import_count_at: usize,
        gen_count_at: usize,
    }

    fn build_package(spec: &RawPackage<'_>) -> BuiltPackage {
        let mut buf = Vec::new();
        buf.extend_from_slice(&spec.magic.to_le_bytes());
        buf.extend_from_slice(&spec.ver.to_le_bytes());
        buf.extend_from_slice(&spec.lic.to_le_bytes());
        let total_at = buf.len();
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&spec.folder);
        buf.extend_from_slice(&spec.package_flags.to_le_bytes());

        let name_count_at = buf.len();
        buf.extend_from_slice(&u32::try_from(spec.names.len()).unwrap().to_le_bytes());
        let name_offset_at = buf.len();
        buf.extend_from_slice(&0u32.to_le_bytes());

        let export_count_at = buf.len();
        buf.extend_from_slice(&u32::try_from(spec.exports.len()).unwrap().to_le_bytes());
        let export_offset_at = buf.len();
        buf.extend_from_slice(&0u32.to_le_bytes());

        let import_count_at = buf.len();
        buf.extend_from_slice(&u32::try_from(spec.imports.len()).unwrap().to_le_bytes());
        let import_offset_at = buf.len();
        buf.extend_from_slice(&0u32.to_le_bytes());

        // 5 u32 offsets/counts + 16-byte GUID
        buf.extend_from_slice(&[0xAA; 20]);
        buf.extend_from_slice(&[0xBB; 16]);

        let gen_count_at = buf.len();
        buf.extend_from_slice(&spec.generations.to_le_bytes());
        buf.extend(std::iter::repeat_n(0xCCu8, spec.generations as usize * 12));

        buf.extend_from_slice(&spec.engine_version.to_le_bytes());
        buf.extend_from_slice(&spec.cooker_version.to_le_bytes());
        buf.extend_from_slice(&spec.compression_flags.to_le_bytes());
        buf.extend_from_slice(&spec.compressed_chunks.to_le_bytes());

        if !spec.names.is_empty() {
            let off = u32::try_from(buf.len()).unwrap();
            patch_u32(&mut buf, name_offset_at, off);
            for raw in spec.names {
                buf.extend_from_slice(raw);
                buf.extend_from_slice(&0x0007_0010_0000_0000u64.to_le_bytes());
            }
        }

        if !spec.imports.is_empty() {
            let off = u32::try_from(buf.len()).unwrap();
            patch_u32(&mut buf, import_offset_at, off);
            for imp in spec.imports {
                push_fname(&mut buf, imp.class_pkg, 0);
                push_fname(&mut buf, imp.class_name, 0);
                buf.extend_from_slice(&imp.outer.to_le_bytes());
                push_fname(&mut buf, imp.name, 0);
            }
        }

        if !spec.exports.is_empty() {
            let off = u32::try_from(buf.len()).unwrap();
            patch_u32(&mut buf, export_offset_at, off);
            for exp in spec.exports {
                buf.extend_from_slice(&exp.class.to_le_bytes());
                buf.extend_from_slice(&exp.super_idx.to_le_bytes());
                buf.extend_from_slice(&exp.outer.to_le_bytes());
                push_fname(&mut buf, exp.name.0, exp.name.1);
                buf.extend_from_slice(&0i32.to_le_bytes()); // archetype
                buf.extend_from_slice(&0u64.to_le_bytes()); // object_flags
                buf.extend_from_slice(&exp.serial_size.to_le_bytes());
                buf.extend_from_slice(&exp.serial_offset.to_le_bytes());
                buf.extend_from_slice(&0u32.to_le_bytes()); // export_flags
                buf.extend_from_slice(&u32::try_from(exp.net_objects.len()).unwrap().to_le_bytes());
                for n in exp.net_objects {
                    buf.extend_from_slice(&n.to_le_bytes());
                }
                buf.extend_from_slice(&[0xDD; 16]); // package_guid
                buf.extend_from_slice(&0u32.to_le_bytes()); // package_flags
            }
        }

        let total = u32::try_from(buf.len()).unwrap();
        patch_u32(&mut buf, total_at, total);

        BuiltPackage {
            bytes: buf,
            name_count_at,
            name_offset_at,
            export_count_at,
            import_count_at,
            gen_count_at,
        }
    }

    #[test]
    fn test_parse_empty_package() {
        let mut built = build_package(&RawPackage::default());
        // Unused table offsets are ignored when count == 0.
        patch_u32(&mut built.bytes, built.name_offset_at, u32::MAX);

        let total = parse_total_header_size(&built.bytes[..12]).unwrap();
        assert_eq!(total as usize, built.bytes.len());

        let pkg = parse_package(&built.bytes).unwrap();
        assert_eq!(pkg.folder, "None");
        assert_eq!(pkg.package_flags, 0x1001);
        assert_eq!(pkg.engine_version, 7748);
        assert_eq!(pkg.cooker_version, 56);
        assert_eq!(pkg.total_header_size, total);
        assert!(pkg.names.is_empty());
        assert!(pkg.imports.is_empty());
        assert!(pkg.exports.is_empty());
        assert_eq!(pkg.object_name(0).unwrap(), "None");
        assert_eq!(pkg.class_name(0).unwrap(), "Class");
        assert_eq!(pkg.outer_path(0).unwrap(), "");
    }

    #[test]
    fn test_parse_utf16_and_numbered_fname() {
        let names = [
            0i32.to_le_bytes().to_vec(), // empty FString (len == 0)
            enc_fstr_latin1(b"Core"),
            enc_fstr_latin1(b"Class"),
            enc_fstr_latin1(b"Object"),
            enc_fstr_latin1(b"Outer"),
            enc_fstr_latin1(b"Foo"),
            enc_fstr_latin1(b"Caf\xe9"),
        ];
        let imports = [RawImport {
            class_pkg: 1,
            class_name: 2,
            outer: 0,
            name: 3,
        }];
        let exports = [
            RawExport {
                class: 0,
                super_idx: 0,
                outer: 0,
                name: (4, 0),
                serial_size: 16,
                serial_offset: 1024,
                net_objects: &[],
            },
            RawExport {
                class: -1,
                super_idx: 1,
                outer: 1,
                name: (5, 3),
                serial_size: 64,
                serial_offset: 2048,
                net_objects: &[11, 22],
            },
        ];
        let mut built = build_package(&RawPackage {
            folder: enc_fstr_utf16("Game"),
            generations: 1,
            names: &names,
            imports: &imports,
            exports: &exports,
            ..RawPackage::default()
        });
        let header_len = built.bytes.len();
        // Trailing bytes after total_header_size are tolerated.
        built.bytes.extend_from_slice(&[0xEE; 32]);

        let pkg = parse_package(&built.bytes).unwrap();
        assert_eq!(pkg.total_header_size as usize, header_len);
        assert_eq!(pkg.folder, "Game");
        assert_eq!(
            pkg.names,
            vec!["", "Core", "Class", "Object", "Outer", "Foo", "Café"]
        );
        assert_eq!(
            pkg.imports,
            vec![Import {
                class_package: "Core".into(),
                class_name: "Class".into(),
                outer_index: 0,
                name: "Object".into(),
            }]
        );
        assert_eq!(pkg.exports.len(), 2);
        let outer = &pkg.exports[0];
        let inner = &pkg.exports[1];
        assert_eq!(outer.name, "Outer");
        assert_eq!(outer.serial_size, 16);
        assert_eq!(outer.serial_offset, 1024);
        assert_eq!(inner.class_index, -1);
        assert_eq!(inner.super_index, 1);
        assert_eq!(inner.outer_index, 1);
        assert_eq!(inner.name, "Foo_2");
        assert_eq!(inner.serial_size, 64);
        assert_eq!(inner.serial_offset, 2048);

        assert_eq!(pkg.class_name(-1).unwrap(), "Object");
        assert_eq!(pkg.class_name(0).unwrap(), "Class");
        assert_eq!(pkg.class_name(1).unwrap(), "Outer");
        assert_eq!(pkg.object_name(-1).unwrap(), "Object");
        assert_eq!(pkg.object_name(2).unwrap(), "Foo_2");
        assert_eq!(pkg.outer_path(0).unwrap(), "");
        assert_eq!(pkg.export_path(outer).unwrap(), "Outer");
        assert_eq!(pkg.export_path(inner).unwrap(), "Outer.Foo_2");
    }

    #[test]
    fn test_cyclic_and_oob_indices() {
        let mk_export = |name: &str, outer_index: i32| Export {
            class_index: 0,
            super_index: 0,
            outer_index,
            name: name.into(),
            object_flags: 0,
            serial_size: 0,
            serial_offset: 0,
        };
        let pkg = Package {
            folder: "None".into(),
            package_flags: 0,
            engine_version: 0,
            cooker_version: 0,
            total_header_size: 12,
            names: vec![],
            imports: vec![Import {
                class_package: "Core".into(),
                class_name: "Class".into(),
                outer_index: 0,
                name: "Obj".into(),
            }],
            exports: vec![mk_export("Self", 1), mk_export("A", 3), mk_export("B", 2)],
        };

        assert!(pkg.outer_path(1).is_err());
        assert!(pkg.export_path(&pkg.exports[0]).is_err());
        assert!(pkg.outer_path(2).is_err());
        assert!(pkg.export_path(&pkg.exports[1]).is_err());

        for bad in [i32::MIN, -99, 99, i32::MAX] {
            assert!(pkg.object_name(bad).is_err());
            assert!(pkg.class_name(bad).is_err());
            assert!(pkg.outer_path(bad).is_err());
        }

        // Exact MAX_OUTER_DEPTH succeeds; MAX_OUTER_DEPTH + 1 fails.
        let mut chain = Vec::with_capacity(MAX_OUTER_DEPTH + 1);
        for i in 0..=MAX_OUTER_DEPTH {
            chain.push(mk_export("N", i32::try_from(i).unwrap()));
        }
        let deep = Package {
            exports: chain,
            ..pkg
        };
        assert_eq!(
            deep.outer_path(i32::try_from(MAX_OUTER_DEPTH).unwrap())
                .unwrap()
                .split('.')
                .count(),
            MAX_OUTER_DEPTH
        );
        assert!(
            deep.outer_path(i32::try_from(MAX_OUTER_DEPTH + 1).unwrap())
                .is_err()
        );
    }

    #[test]
    fn test_reject_malformed_ue3() {
        assert!(parse_total_header_size(&[0; 11]).is_err());

        // Bad magic, file version, licensee version.
        assert!(
            parse_package(
                &build_package(&RawPackage {
                    magic: 0xDEAD_BEEF,
                    ..RawPackage::default()
                })
                .bytes
            )
            .is_err()
        );
        assert!(
            parse_package(
                &build_package(&RawPackage {
                    ver: 789,
                    ..RawPackage::default()
                })
                .bytes
            )
            .is_err()
        );
        assert!(
            parse_package(
                &build_package(&RawPackage {
                    lic: 2,
                    ..RawPackage::default()
                })
                .bytes
            )
            .is_err()
        );

        // total_header_size < 12 and > header.len().
        for bad_size in [0u32, 11] {
            let mut b = build_package(&RawPackage::default()).bytes;
            patch_u32(&mut b, 8, bad_size);
            assert!(parse_total_header_size(&b).is_err());
            assert!(parse_package(&b).is_err());
        }
        let mut too_big = build_package(&RawPackage::default()).bytes;
        let len = too_big.len() as u32;
        patch_u32(&mut too_big, 8, len + 1);
        assert!(parse_package(&too_big).is_err());

        // Nonzero compression flags and compressed chunks.
        assert!(
            parse_package(
                &build_package(&RawPackage {
                    compression_flags: 1,
                    ..RawPackage::default()
                })
                .bytes
            )
            .is_err()
        );
        assert!(
            parse_package(
                &build_package(&RawPackage {
                    compressed_chunks: 1,
                    ..RawPackage::default()
                })
                .bytes
            )
            .is_err()
        );

        // FString length i32::MIN and out-of-bounds negative/positive lengths.
        for bad_len in [i32::MIN, i32::MIN + 1, i32::MAX] {
            let b = build_package(&RawPackage {
                folder: bad_len.to_le_bytes().to_vec(),
                ..RawPackage::default()
            })
            .bytes;
            assert!(parse_package(&b).is_err());
        }

        // Out-of-bounds FName indices (-1, i32::MIN, and >= names.len()).
        let names = [enc_fstr_latin1(b"Only")];
        for bad_idx in [-1, i32::MIN, 1] {
            let imports = [RawImport {
                class_pkg: 0,
                class_name: 0,
                outer: 0,
                name: bad_idx,
            }];
            let b = build_package(&RawPackage {
                names: &names,
                imports: &imports,
                ..RawPackage::default()
            })
            .bytes;
            assert!(parse_package(&b).is_err());
        }

        // Huge counts return Err without OOM.
        let base = build_package(&RawPackage::default());
        for at in [
            base.name_count_at,
            base.import_count_at,
            base.export_count_at,
            base.gen_count_at,
        ] {
            let mut b = base.bytes.clone();
            patch_u32(&mut b, at, u32::MAX);
            assert!(parse_package(&b).is_err());
        }

        // Table offset beyond total_header_size is rejected even with trailing bytes.
        let mut with_tail = build_package(&RawPackage {
            names: &names,
            ..RawPackage::default()
        });
        let total = u32::try_from(with_tail.bytes.len()).unwrap();
        with_tail.bytes.extend_from_slice(&[0; 32]);
        patch_u32(&mut with_tail.bytes, with_tail.name_offset_at, total);
        assert!(parse_package(&with_tail.bytes).is_err());
    }
}
