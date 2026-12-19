use std::fmt::Write;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::wasm_bindgen;

use crate::{Error, ue3, zip};

// ponytail: manual JSON avoids serde for 3 payload types; switch to serde_json if payloads grow beyond ~5.

const MAX_JSON_CAP: usize = 16 * 1024 * 1024;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn parse_eocd(tail: &[u8]) -> Result<String, String> {
    zip::find_eocd(tail)
        .map(|e| format_eocd(&e))
        .map_err(|e| e.0)
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn parse_central_dir(cd: &[u8], entry_count: u16) -> Result<String, String> {
    zip::parse_central_dir(cd, entry_count)
        .map(|e| format_entries(&e))
        .map_err(|e| e.0)
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn parse_local_data_offset(lfh: &[u8], local_header_offset: u32) -> Result<u32, String> {
    zip::parse_local_data_offset(lfh, local_header_offset).map_err(|e| e.0)
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn parse_package_header_size(prefix: &[u8]) -> Result<u32, String> {
    ue3::parse_total_header_size(prefix).map_err(|e| e.0)
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn parse_package(header: &[u8]) -> Result<String, String> {
    ue3::parse_package(header)
        .and_then(|p| format_package(&p))
        .map_err(|e| e.0)
}

fn push_json_escaped(out: &mut String, s: &str) {
    if !s.bytes().any(|b| b < 0x20 || b == b'"' || b == b'\\') {
        out.push_str(s);
        return;
    }
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c < '\x20' => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
}

pub(crate) fn push_json_str(out: &mut String, s: &str) {
    out.push('"');
    push_json_escaped(out, s);
    out.push('"');
}

fn push_json_path(
    out: &mut String,
    pkg: &ue3::Package,
    outer_index: i32,
    leaf: Option<&str>,
) -> Result<(), Error> {
    let (parts, len) = pkg.outer_parts(outer_index)?;
    out.push('"');
    for (i, part) in parts[..len].iter().rev().copied().chain(leaf).enumerate() {
        if i > 0 {
            out.push('.');
        }
        push_json_escaped(out, part);
    }
    out.push('"');
    Ok(())
}

fn format_eocd(eocd: &zip::Eocd) -> String {
    format!(
        r#"{{"cd_offset":{},"cd_size":{},"entry_count":{}}}"#,
        eocd.cd_offset, eocd.cd_size, eocd.entry_count,
    )
}

fn format_entries(entries: &[zip::ZipEntry]) -> String {
    let cap = entries
        .len()
        .saturating_mul(128)
        .saturating_add(2)
        .min(MAX_JSON_CAP);
    let mut out = String::with_capacity(cap);
    out.push('[');
    for (i, entry) in entries.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(r#"{"name":"#);
        push_json_str(&mut out, &entry.name);
        let _ = write!(
            out,
            r#","method":{},"compressed_size":{},"uncompressed_size":{},"local_header_offset":{}}}"#,
            entry.method, entry.compressed_size, entry.uncompressed_size, entry.local_header_offset,
        );
    }
    out.push(']');
    out
}

fn format_package(pkg: &ue3::Package) -> Result<String, Error> {
    let cap = pkg
        .exports
        .len()
        .saturating_add(pkg.imports.len())
        .saturating_mul(128)
        .saturating_add(256)
        .min(MAX_JSON_CAP);
    let mut out = String::with_capacity(cap);
    out.push_str(r#"{"folder":"#);
    push_json_str(&mut out, &pkg.folder);
    let _ = write!(
        out,
        r#","package_flags":{},"engine_version":{},"cooker_version":{},"total_header_size":{},"name_count":{},"imports":["#,
        pkg.package_flags,
        pkg.engine_version,
        pkg.cooker_version,
        pkg.total_header_size,
        pkg.names.len(),
    );
    for (i, imp) in pkg.imports.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(r#"{"class_package":"#);
        push_json_str(&mut out, &imp.class_package);
        out.push_str(r#","class_name":"#);
        push_json_str(&mut out, &imp.class_name);
        out.push_str(r#","outer":"#);
        push_json_path(&mut out, pkg, imp.outer_index, None)?;
        out.push_str(r#","name":"#);
        push_json_str(&mut out, &imp.name);
        out.push('}');
    }
    out.push_str(r#"],"exports":["#);
    for (i, exp) in pkg.exports.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let class = pkg.class_name(exp.class_index)?;
        out.push_str(r#"{"class":"#);
        push_json_str(&mut out, class);
        out.push_str(r#","path":"#);
        push_json_path(&mut out, pkg, exp.outer_index, Some(&exp.name))?;
        let _ = write!(
            out,
            r#","size":{},"offset":{}}}"#,
            exp.serial_size, exp.serial_offset,
        );
    }
    out.push_str("]}");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_json_escaping() {
        let mut out = String::new();
        push_json_str(&mut out, "a\"\\\x08\x0c\n\r\t\x00\x0b\x1f Café 🗡");
        assert_eq!(out, r#""a\"\\\b\f\n\r\t\u0000\u000b\u001f Café 🗡""#);

        let mut empty = String::from("k:");
        push_json_str(&mut empty, "");
        assert_eq!(empty, r#"k:"""#);
    }

    #[test]
    fn test_format_eocd_and_entries() {
        let eocd = zip::Eocd {
            cd_offset: 1024,
            cd_size: 256,
            entry_count: 2,
        };
        assert_eq!(
            format_eocd(&eocd),
            r#"{"cd_offset":1024,"cd_size":256,"entry_count":2}"#
        );

        let entry = zip::ZipEntry {
            name: "assets/\"Sword\".xxx".into(),
            method: 0,
            compressed_size: 4096,
            uncompressed_size: 4096,
            local_header_offset: 64,
        };
        assert_eq!(
            format_entries(&[entry]),
            r#"[{"name":"assets/\"Sword\".xxx","method":0,"compressed_size":4096,"uncompressed_size":4096,"local_header_offset":64}]"#
        );

        assert_eq!(format_entries(&[]), "[]");
        assert_eq!(
            format_entries(&[
                zip::ZipEntry {
                    name: "a".into(),
                    method: 0,
                    compressed_size: 1,
                    uncompressed_size: 1,
                    local_header_offset: 0,
                },
                zip::ZipEntry {
                    name: "b".into(),
                    method: 8,
                    compressed_size: 2,
                    uncompressed_size: 5,
                    local_header_offset: 40,
                },
            ]),
            r#"[{"name":"a","method":0,"compressed_size":1,"uncompressed_size":1,"local_header_offset":0},{"name":"b","method":8,"compressed_size":2,"uncompressed_size":5,"local_header_offset":40}]"#
        );
    }

    #[test]
    fn test_format_package() {
        let pkg = ue3::Package {
            folder: "None".into(),
            package_flags: 0x1001,
            engine_version: 7748,
            cooker_version: 56,
            total_header_size: 512,
            names: vec![
                "Core".into(),
                "Class".into(),
                "Object".into(),
                "Hero".into(),
            ],
            imports: vec![ue3::Import {
                class_package: "Core".into(),
                class_name: "Class".into(),
                outer_index: 0,
                name: "Object".into(),
            }],
            exports: vec![ue3::Export {
                class_index: -1,
                super_index: 0,
                outer_index: 0,
                name: "Hero".into(),
                object_flags: 0,
                serial_size: 128,
                serial_offset: 512,
            }],
        };

        assert_eq!(
            format_package(&pkg).unwrap(),
            r#"{"folder":"None","package_flags":4097,"engine_version":7748,"cooker_version":56,"total_header_size":512,"name_count":4,"imports":[{"class_package":"Core","class_name":"Class","outer":"","name":"Object"}],"exports":[{"class":"Object","path":"Hero","size":128,"offset":512}]}"#
        );
    }

    #[test]
    fn test_format_package_nested_empty_and_errors() {
        let nested = ue3::Package {
            folder: "G\\1".into(),
            package_flags: 0,
            engine_version: 1,
            cooker_version: 2,
            total_header_size: 12,
            names: vec![],
            imports: vec![
                ue3::Import {
                    class_package: "Core".into(),
                    class_name: "Package".into(),
                    outer_index: 0,
                    name: "Engine".into(),
                },
                ue3::Import {
                    class_package: "Core".into(),
                    class_name: "Class".into(),
                    outer_index: -1,
                    name: "Actor".into(),
                },
            ],
            exports: vec![
                ue3::Export {
                    class_index: 0,
                    super_index: 0,
                    outer_index: 0,
                    name: "Root".into(),
                    object_flags: 0,
                    serial_size: 0,
                    serial_offset: 12,
                },
                ue3::Export {
                    class_index: -2,
                    super_index: 0,
                    outer_index: 1,
                    name: "A\"B".into(),
                    object_flags: 0,
                    serial_size: -1,
                    serial_offset: 16,
                },
            ],
        };
        assert_eq!(
            format_package(&nested).unwrap(),
            r#"{"folder":"G\\1","package_flags":0,"engine_version":1,"cooker_version":2,"total_header_size":12,"name_count":0,"imports":[{"class_package":"Core","class_name":"Package","outer":"","name":"Engine"},{"class_package":"Core","class_name":"Class","outer":"Engine","name":"Actor"}],"exports":[{"class":"Class","path":"Root","size":0,"offset":12},{"class":"Actor","path":"Root.A\"B","size":-1,"offset":16}]}"#
        );

        let empty = ue3::Package {
            imports: vec![],
            exports: vec![],
            ..nested.clone()
        };
        assert_eq!(
            format_package(&empty).unwrap(),
            r#"{"folder":"G\\1","package_flags":0,"engine_version":1,"cooker_version":2,"total_header_size":12,"name_count":0,"imports":[],"exports":[]}"#
        );

        let mut bad_import_outer = nested.clone();
        bad_import_outer.imports[0].outer_index = -99;
        assert!(format_package(&bad_import_outer).is_err());

        let mut bad_export_class = nested.clone();
        bad_export_class.exports[0].class_index = 99;
        assert!(format_package(&bad_export_class).is_err());

        let mut bad_export_outer = nested;
        bad_export_outer.exports[0].outer_index = 1; // cycle
        assert!(format_package(&bad_export_outer).is_err());
    }
}
