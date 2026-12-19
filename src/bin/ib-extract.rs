#![forbid(unsafe_code)]

use std::env;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use ib_web::{game_data, ue3, zip};

fn sanitize_filename(s: &str) -> String {
    let clean: String = s
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect();
    if clean.is_empty() { "unnamed".into() } else { clean }
}

fn read_exact_bounded(file: &mut File, file_len: u64, offset: u64, size: u64, label: &str) -> Result<Vec<u8>, String> {
    let end = offset
        .checked_add(size)
        .ok_or_else(|| format!("{label}: offset overflow"))?;
    if end > file_len {
        return Err(format!("{label}: range {offset}..{end} exceeds APK length {file_len}"));
    }
    let len = usize::try_from(size).map_err(|_| format!("{label}: size exceeds usize"))?;
    let mut buf = Vec::new();
    buf.try_reserve_exact(len)
        .map_err(|_| format!("{label}: cannot allocate {len} bytes"))?;
    buf.resize(len, 0);
    file.seek(SeekFrom::Start(offset))
        .and_then(|_| file.read_exact(&mut buf))
        .map_err(|e| format!("{label}: {e}"))?;
    Ok(buf)
}

fn read_entry(file: &mut File, file_len: u64, entry: &zip::ZipEntry) -> Result<Vec<u8>, String> {
    if entry.method != 0 {
        return Err(format!("{}: compressed method {} unsupported", entry.name, entry.method));
    }
    let lfh = read_exact_bounded(file, file_len, u64::from(entry.local_header_offset), 30, &entry.name)?;
    let data_off = zip::parse_local_data_offset(&lfh, entry.local_header_offset)
        .map_err(|e| e.0)?;
    read_exact_bounded(file, file_len, u64::from(data_off), u64::from(entry.uncompressed_size), &entry.name)
}

fn index_apk(file: &mut File, file_len: u64) -> Result<Vec<zip::ZipEntry>, String> {
    if file_len < 22 {
        return Err("APK too small".into());
    }
    let tail_len = file_len.min(65_557);
    let tail = read_exact_bounded(file, file_len, file_len - tail_len, tail_len, "EOCD")?;
    let eocd = zip::find_eocd(&tail).map_err(|e| e.0)?;
    let cd = read_exact_bounded(file, file_len, u64::from(eocd.cd_offset), u64::from(eocd.cd_size), "CD")?;
    zip::parse_central_dir(&cd, eocd.entry_count).map_err(|e| e.0)
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: ib-extract <path/to/infinity-blade.apk> [extract <out_dir>]");
        std::process::exit(2);
    }
    let apk_path = &args[1];
    let mut file = File::open(apk_path).unwrap_or_else(|e| {
        eprintln!("Failed to open {apk_path}: {e}");
        std::process::exit(1);
    });
    let file_len = file.metadata().map_err(|e| e.to_string()).unwrap_or_else(|e| {
        eprintln!("Failed to stat {apk_path}: {e}");
        std::process::exit(1);
    }).len();
    let entries = index_apk(&mut file, file_len).unwrap_or_else(|e| {
        eprintln!("Failed to index APK: {e}");
        std::process::exit(1);
    });

    let find = |suffix: &str| {
        entries
            .iter()
            .find(|e| e.name.to_ascii_lowercase().ends_with(&suffix.to_ascii_lowercase()))
    };

    let items_ini = find("Cooked/SwordItems.ini")
        .and_then(|e| read_entry(&mut file, file_len, e).ok())
        .unwrap_or_default();
    let boss_ini = find("Cooked/SwordBossItems.ini")
        .and_then(|e| read_entry(&mut file, file_len, e).ok())
        .unwrap_or_default();
    let game_int = find("Localization/INT/SwordGame.int")
        .and_then(|e| read_entry(&mut file, file_len, e).ok())
        .unwrap_or_default();
    let xxx_names: Vec<String> = entries
        .iter()
        .filter(|e| e.name.ends_with(".xxx"))
        .map(|e| e.name.clone())
        .collect();

    let catalog = game_data::parse_game_catalog(&items_ini, &boss_ini, &game_int, &xxx_names);
    println!(
        "APK indexed: {} total entries, {} .xxx packages, {} items, {} bosses, {} arenas",
        entries.len(),
        xxx_names.len(),
        catalog.items.len(),
        catalog.bosses.len(),
        catalog.arenas.len()
    );

    if args.get(2).map(String::as_str) == Some("extract") {
        let out_dir = Path::new(args.get(3).map(String::as_str).unwrap_or("extracted"));
        let wav_dir = out_dir.join("audio");
        let mesh_dir = out_dir.join("meshes");
        fs::create_dir_all(&wav_dir).expect("create audio dir");
        fs::create_dir_all(&mesh_dir).expect("create meshes dir");

        let mut wav_count = 0usize;
        let mut obj_count = 0usize;
        for boss in &catalog.bosses {
            let Some(entry) = find(&format!("/{}", boss.package_name)) else {
                continue;
            };
            let Ok(bytes) = read_entry(&mut file, file_len, entry) else {
                continue;
            };
            let Ok(pkg) = ue3::parse_package(&bytes) else {
                continue;
            };
            let safe_boss = sanitize_filename(&boss.id);
            for (idx, exp) in pkg.exports.iter().enumerate() {
                if pkg.class_name(exp.class_index).ok() == Some("SkeletalMesh") {
                    if let Ok(sk) = ue3::skeletal_mesh::parse_skeletal_mesh(&pkg, &bytes, idx) {
                        let globals = ue3::skeletal_mesh::compute_bind_pose_globals(&sk.bones);
                        let mut verts = Vec::new();
                        ue3::skeletal_mesh::skin_vertices(&sk, &globals, &mut verts);
                        let mut obj = String::new();
                        for v in &verts {
                            obj.push_str(&format!("v {} {} {}\n", v.pos[0], v.pos[1], v.pos[2]));
                            obj.push_str(&format!("vt {} {}\n", v.uv[0], 1.0 - v.uv[1]));
                            obj.push_str(&format!("vn {} {} {}\n", v.normal[0], v.normal[1], v.normal[2]));
                        }
                        for tri in sk.indices.chunks_exact(3) {
                            let (a, b, c) = (tri[0] + 1, tri[1] + 1, tri[2] + 1);
                            obj.push_str(&format!("f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}\n"));
                        }
                        let _ = fs::write(mesh_dir.join(format!("{safe_boss}.obj")), obj);
                        obj_count += 1;
                    }
                }
            }
            for wav in ue3::audio::extract_package_wavs(&pkg, &bytes).into_iter().take(4) {
                let safe_wav = sanitize_filename(&wav.name);
                let _ = fs::write(wav_dir.join(format!("{safe_boss}_{safe_wav}.wav")), wav.wav_bytes);
                wav_count += 1;
            }
        }
        println!("Extracted {obj_count} boss OBJ meshes and {wav_count} sample WAVs to {}", out_dir.display());
    }
}
