use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::time::Instant;

use ib_web::{ue3, zip};

fn assert_range(file_len: u64, offset: u64, size: u64, ctx: &str) {
    assert!(
        offset.checked_add(size).is_some_and(|end| end <= file_len),
        "{ctx}: range {offset} + {size} exceeds APK size {file_len}"
    );
}

fn read_at(file: &mut File, offset: u64, buf: &mut [u8], ctx: &str) {
    file.seek(SeekFrom::Start(offset))
        .and_then(|_| file.read_exact(buf))
        .unwrap_or_else(|e| panic!("{ctx}: read {} bytes at {offset}: {e}", buf.len()));
}

#[test]
#[ignore = "requires local APK (set IB_APK_PATH)"]
fn inspect_all_apk_packages() {
    let started = Instant::now();
    let path = std::env::var("IB_APK_PATH").unwrap_or_else(|_| "infinity-blade-1-0-12.apk".into());
    let mut file = File::open(&path).unwrap_or_else(|e| panic!("open {path}: {e}"));
    let len = file.metadata().expect("read APK metadata").len();
    assert!(len >= 22, "APK too small: {len} bytes");

    let tail_len = len.min(65_557);
    let mut tail = vec![0u8; usize::try_from(tail_len).unwrap()];
    read_at(&mut file, len - tail_len, &mut tail, "EOCD tail");
    let eocd = zip::find_eocd(&tail).expect("find EOCD");

    assert_range(
        len,
        u64::from(eocd.cd_offset),
        u64::from(eocd.cd_size),
        "central directory",
    );
    let mut cd = vec![0u8; usize::try_from(eocd.cd_size).unwrap()];
    read_at(
        &mut file,
        u64::from(eocd.cd_offset),
        &mut cd,
        "central directory",
    );
    let entries = zip::parse_central_dir(&cd, eocd.entry_count).expect("parse central directory");

    let mut xxx_count = 0usize;
    let mut mp3_count = 0usize;
    let mut total_names = 0usize;
    let mut total_imports = 0usize;
    let mut total_exports = 0usize;
    let mut saw_entry = false;
    let mut saw_sword_game = false;
    let mut header = Vec::new();

    for entry in &entries {
        if entry.name.ends_with(".mp3") {
            mp3_count += 1;
            continue;
        }
        if !entry.name.ends_with(".xxx") {
            continue;
        }
        xxx_count += 1;
        assert_eq!(entry.method, 0, "{}: expected stored entry", entry.name);
        assert_eq!(
            entry.compressed_size, entry.uncompressed_size,
            "{}: stored entry size mismatch",
            entry.name
        );
        assert!(
            entry.uncompressed_size >= 12,
            "{}: entry smaller than 12-byte UE3 prefix ({})",
            entry.name,
            entry.uncompressed_size
        );

        let mut lfh = [0u8; 30];
        assert_range(len, u64::from(entry.local_header_offset), 30, &entry.name);
        read_at(
            &mut file,
            u64::from(entry.local_header_offset),
            &mut lfh,
            &entry.name,
        );
        let data_offset = zip::parse_local_data_offset(&lfh, entry.local_header_offset)
            .unwrap_or_else(|e| panic!("{}: local header: {e}", entry.name));

        let mut prefix = [0u8; 12];
        assert_range(len, u64::from(data_offset), 12, &entry.name);
        read_at(&mut file, u64::from(data_offset), &mut prefix, &entry.name);
        let total_header_size = ue3::parse_total_header_size(&prefix)
            .unwrap_or_else(|e| panic!("{}: UE3 prefix: {e}", entry.name));
        assert!(
            total_header_size <= entry.uncompressed_size,
            "{}: header size {total_header_size} exceeds entry size {}",
            entry.name,
            entry.uncompressed_size
        );
        assert_range(
            len,
            u64::from(data_offset),
            u64::from(total_header_size),
            &entry.name,
        );

        header.resize(usize::try_from(total_header_size).unwrap(), 0);
        read_at(&mut file, u64::from(data_offset), &mut header, &entry.name);
        let pkg = ue3::parse_package(&header)
            .unwrap_or_else(|e| panic!("{}: UE3 package: {e}", entry.name));

        for (i, exp) in pkg.exports.iter().enumerate() {
            pkg.export_path(exp)
                .unwrap_or_else(|e| panic!("{}: export {i} path: {e}", entry.name));
            pkg.class_name(exp.class_index)
                .unwrap_or_else(|e| panic!("{}: export {i} class: {e}", entry.name));
        }
        for (i, imp) in pkg.imports.iter().enumerate() {
            pkg.outer_path(imp.outer_index)
                .unwrap_or_else(|e| panic!("{}: import {i} outer: {e}", entry.name));
        }

        match entry.name.rsplit('/').next().unwrap_or(&entry.name) {
            "Entry.xxx" => {
                saw_entry = true;
                assert_eq!(
                    (pkg.names.len(), pkg.imports.len(), pkg.exports.len()),
                    (0, 0, 0),
                    "{}",
                    entry.name
                );
            }
            "SwordGame.xxx" => {
                saw_sword_game = true;
                assert_eq!(
                    (pkg.names.len(), pkg.imports.len(), pkg.exports.len()),
                    (8268, 881, 13299),
                    "{}",
                    entry.name
                );
            }
            _ => {}
        }

        total_names += pkg.names.len();
        total_imports += pkg.imports.len();
        total_exports += pkg.exports.len();
    }

    assert_eq!(xxx_count, 414);
    assert_eq!(mp3_count, 46);
    assert!(saw_entry, "Entry.xxx not found in APK");
    assert!(saw_sword_game, "SwordGame.xxx not found in APK");

    println!(
        "verified {xxx_count} .xxx and {mp3_count} .mp3 entries: {total_names} names, {total_imports} imports, {total_exports} exports in {:.2?}",
        started.elapsed()
    );
}

fn read_apk_entry(file: &mut File, len: u64, entry: &zip::ZipEntry) -> Vec<u8> {
    assert_eq!(entry.method, 0, "{}: expected STORE", entry.name);
    let mut lfh = [0u8; 30];
    read_at(file, u64::from(entry.local_header_offset), &mut lfh, &entry.name);
    let data_off = zip::parse_local_data_offset(&lfh, entry.local_header_offset).expect("lfh");
    assert_range(len, u64::from(data_off), u64::from(entry.uncompressed_size), &entry.name);
    let mut buf = vec![0u8; usize::try_from(entry.uncompressed_size).unwrap()];
    read_at(file, u64::from(data_off), &mut buf, &entry.name);
    buf
}

#[test]
#[ignore = "requires local APK (set IB_APK_PATH)"]
fn extract_and_verify_real_apk_assets() {
    let started = Instant::now();
    let path = std::env::var("IB_APK_PATH").unwrap_or_else(|_| "infinity-blade-1-0-12.apk".into());
    let mut file = File::open(&path).unwrap_or_else(|e| panic!("open {path}: {e}"));
    let len = file.metadata().expect("metadata").len();

    let tail_len = len.min(65_557);
    let mut tail = vec![0u8; usize::try_from(tail_len).unwrap()];
    read_at(&mut file, len - tail_len, &mut tail, "EOCD");
    let eocd = zip::find_eocd(&tail).expect("EOCD");
    let mut cd = vec![0u8; usize::try_from(eocd.cd_size).unwrap()];
    read_at(&mut file, u64::from(eocd.cd_offset), &mut cd, "CD");
    let entries = zip::parse_central_dir(&cd, eocd.entry_count).expect("CD");

    let find = |suffix: &str| {
        entries
            .iter()
            .find(|e| e.name.to_ascii_lowercase().ends_with(&suffix.to_ascii_lowercase()))
    };

    // 1. Verify GameCatalog from real SwordItems.ini + SwordBossItems.ini + SwordGame.int
    let items_ini = read_apk_entry(&mut file, len, find("Cooked/SwordItems.ini").expect("SwordItems.ini"));
    let boss_ini = read_apk_entry(&mut file, len, find("Cooked/SwordBossItems.ini").expect("SwordBossItems.ini"));
    let game_int = read_apk_entry(&mut file, len, find("Localization/INT/SwordGame.int").expect("SwordGame.int"));
    let xxx_names: Vec<String> = entries.iter().filter(|e| e.name.ends_with(".xxx")).map(|e| e.name.clone()).collect();
    let catalog = ib_web::game_data::parse_game_catalog(&items_ini, &boss_ini, &game_int, &xxx_names);

    assert!(catalog.items.len() >= 150, "expected >=150 items, got {}", catalog.items.len());
    assert_eq!(catalog.bosses.len(), 30, "expected all 30 bosses");
    assert!(catalog.arenas.len() >= 6, "expected >=6 arenas, got {}", catalog.arenas.len());

    // 2. Verify ALL 30 Boss packages: SkeletalMesh + Material + ASTC Texture + AnimSet + Pose eval + WAVs
    let mut total_boss_verts = 0usize;
    let mut total_boss_anims = 0usize;
    let mut total_boss_wavs = 0usize;
    let mut total_parry_notifies = 0usize;

    for boss in &catalog.bosses {
        let entry = find(&format!("/{}", boss.package_name)).expect(&boss.package_name);
        let bytes = read_apk_entry(&mut file, len, entry);
        let pkg = ib_web::ue3::parse_package(&bytes).expect("parse boss pkg");

        let sk_idx = pkg
            .exports
            .iter()
            .position(|e| pkg.class_name(e.class_index).ok() == Some("SkeletalMesh"))
            .unwrap_or_else(|| panic!("{}: no SkeletalMesh", boss.package_name));
        let sk = ib_web::ue3::skeletal_mesh::parse_skeletal_mesh(&pkg, &bytes, sk_idx)
            .unwrap_or_else(|e| panic!("{}: parse_skeletal_mesh failed: {e}", boss.package_name));
        assert!(!sk.vertices.is_empty() && !sk.indices.is_empty() && !sk.bones.is_empty());
        total_boss_verts += sk.vertices.len();

        // Resolve first material + decode its diffuse ASTC texture!
        let mat_ref = sk.sections.first().map(|s| s.material_ref).unwrap_or(0);
        let mat = ib_web::ue3::material::resolve_material(&pkg, &bytes, mat_ref)
            .expect("resolve_material")
            .unwrap_or_else(|| panic!("{}: missing boss material", boss.package_name));
        let tex_ref = mat.base_texture.unwrap_or_else(|| panic!("{}: missing diffuse tex", boss.package_name));
        let tex = ib_web::ue3::texture::decode_texture2d(&pkg, &bytes, (tex_ref - 1) as usize, 256)
            .unwrap_or_else(|e| panic!("{}: decode_texture2d failed: {e}", boss.package_name));
        assert!(tex.width > 0 && tex.height > 0 && tex.rgba8.len() == (tex.width * tex.height * 4) as usize);

        // Parse AnimSets and evaluate pose + skinning on Move_Stance or first sequence!
        let anim_sets = ib_web::ue3::anim::parse_anim_sets(&pkg, &bytes).expect("parse_anim_sets");
        assert!(!anim_sets.is_empty(), "{}: expected AnimSet", boss.package_name);
        let aset = &anim_sets[0];
        total_boss_anims += aset.sequences.len();
        for seq in &aset.sequences {
            for n in &seq.notifies {
                if let ib_web::ue3::anim::AnimNotifyKind::Script(ref s) = n.kind {
                    if s == "ParryStart" {
                        total_parry_notifies += 1;
                    }
                }
            }
        }
        let sample_seq = aset.find_sequence("Move_Stance").unwrap_or(&aset.sequences[0]);
        let mut globals = Vec::new();
        ib_web::ue3::anim::evaluate_pose(&sk.bones, aset, sample_seq, 0.25, true, &mut globals);
        let mut skinned = Vec::new();
        ib_web::ue3::skeletal_mesh::skin_vertices(&sk, &globals, &mut skinned);
        assert_eq!(skinned.len(), sk.vertices.len());
        assert!(skinned.iter().all(|v| v.pos.iter().all(|c| c.is_finite()) && v.normal.iter().all(|c| c.is_finite())));

        let wavs = ib_web::ue3::audio::extract_package_wavs(&pkg, &bytes);
        assert!(!wavs.is_empty(), "{}: expected WAV SFX", boss.package_name);
        total_boss_wavs += wavs.len();
    }

    assert!(total_parry_notifies > 100, "expected >100 ParryStart notifies across bosses, got {total_parry_notifies}");

    // 3. Verify ALL discovered UE3 Arenas: LevelScene + StaticMeshes + sample ASTC texture
    let mut total_arena_instances = 0usize;
    for arena in &catalog.arenas {
        let entry = find(&format!("/{}", arena.package_name)).expect(&arena.package_name);
        let bytes = read_apk_entry(&mut file, len, entry);
        let pkg = ib_web::ue3::parse_package(&bytes).expect("parse arena pkg");
        let level = ib_web::ue3::static_mesh::parse_level_scene(&pkg, &bytes)
            .unwrap_or_else(|e| panic!("{}: parse_level_scene failed: {e}", arena.package_name));
        assert!(!level.meshes.is_empty() && !level.instances.is_empty(), "{}: empty arena", arena.package_name);
        total_arena_instances += level.instances.len();
    }

    // 4. Verify Hero Starter Gear (Armor, Helmet, Sword, Shield) & SwordGame.xxx Player_Base_Anims + WAVs
    for eq_pkg in [
        "B_Wp_Starter_Sword_SF.xxx",
        "B_Wp_Starter_Shield_SF.xxx",
        "B_Wp_HeroArmor_03b_SF.xxx",
        "B_Wp_HeroHelmet_03b_SF.xxx",
        "B_Wp_GodKing_Sword_SF.xxx",
    ] {
        let entry = find(&format!("/{eq_pkg}")).expect(eq_pkg);
        let bytes = read_apk_entry(&mut file, len, entry);
        let pkg = ib_web::ue3::parse_package(&bytes).expect("parse eq pkg");
        let sk_idx = pkg
            .exports
            .iter()
            .position(|e| pkg.class_name(e.class_index).ok() == Some("SkeletalMesh"))
            .unwrap_or_else(|| panic!("{eq_pkg}: no SkeletalMesh"));
        let sk = ib_web::ue3::skeletal_mesh::parse_skeletal_mesh(&pkg, &bytes, sk_idx).expect("parse eq sk");
        assert!(!sk.vertices.is_empty() && !sk.indices.is_empty());
    }

    let sg_bytes = read_apk_entry(&mut file, len, find("/SwordGame.xxx").expect("SwordGame.xxx"));
    let sg_pkg = ib_web::ue3::parse_package(&sg_bytes).expect("parse SwordGame.xxx");
    let sg_anims = ib_web::ue3::anim::parse_anim_sets(&sg_pkg, &sg_bytes).expect("SwordGame anims");
    let sg_wavs = ib_web::ue3::audio::extract_package_wavs(&sg_pkg, &sg_bytes);
    assert!(!sg_anims.is_empty(), "expected Player_Base_Anims in SwordGame.xxx");
    assert!(sg_wavs.len() >= 100, "expected >=100 WAVs in SwordGame.xxx, got {}", sg_wavs.len());

    println!(
        "FULL APK EXTRACTION VERIFIED in {:.2?}: {} items, {} bosses ({total_boss_verts} skinned verts, {total_boss_anims} anims, {total_parry_notifies} ParryStart notifies, {total_boss_wavs} boss WAVs), {} arenas ({total_arena_instances} placed meshes), SwordGame ({} anim sets, {} WAVs)",
        started.elapsed(),
        catalog.items.len(),
        catalog.bosses.len(),
        catalog.arenas.len(),
        sg_anims.len(),
        sg_wavs.len(),
    );
}

#[test]
#[ignore = "requires local APK (set IB_APK_PATH)"]
fn verify_3d_pose_and_arena_framing_sanity() {
    let path = std::env::var("IB_APK_PATH").unwrap_or_else(|_| "infinity-blade-1-0-12.apk".into());
    let mut file = File::open(&path).expect("open APK");
    let len = file.metadata().expect("meta").len();
    let tail_len = len.min(65_557);
    let mut tail = vec![0u8; tail_len as usize];
    read_at(&mut file, len - tail_len, &mut tail, "EOCD");
    let eocd = zip::find_eocd(&tail).expect("EOCD");
    let mut cd = vec![0u8; eocd.cd_size as usize];
    read_at(&mut file, u64::from(eocd.cd_offset), &mut cd, "CD");
    let entries = zip::parse_central_dir(&cd, eocd.entry_count).expect("CD");
    let find = |suffix: &str| {
        entries.iter().find(|e| e.name.to_ascii_lowercase().ends_with(&suffix.to_ascii_lowercase()))
    };

    let bbox = |verts: &[ib_web::ue3::static_mesh::MeshVertex]| {
        let mut mn = [f32::INFINITY; 3];
        let mut mx = [f32::NEG_INFINITY; 3];
        for v in verts {
            for k in 0..3 {
                mn[k] = mn[k].min(v.pos[k]);
                mx[k] = mx[k].max(v.pos[k]);
            }
        }
        (mn, mx)
    };

    for (boss_pkg, wp_pkg, sh_pkg) in [
        ("BOSS_6ft_SnS_IronGuard_SF.xxx", Some("B_Wp_Sword_EnemyKnight_SF.xxx"), Some("B_Wp_Shield_EnemyKnight_SF.xxx")),
        ("BOSS_6ft_SnS_DarkLord_SF.xxx", Some("B_Wp_GodKing_Sword_SF.xxx"), Some("B_Wp_GodKing_Shield_SF.xxx")),
        ("BOSS_15ft_2H_Warden_SF.xxx", None, None),
    ] {
        let bytes = read_apk_entry(&mut file, len, find(&format!("/{boss_pkg}")).unwrap());
        let pkg = ib_web::ue3::parse_package(&bytes).unwrap();
        let sk_idx = pkg.exports.iter().position(|e| pkg.class_name(e.class_index).ok() == Some("SkeletalMesh")).unwrap();
        let sk = ib_web::ue3::skeletal_mesh::parse_skeletal_mesh(&pkg, &bytes, sk_idx).unwrap();
        let asets = ib_web::ue3::anim::parse_anim_sets(&pkg, &bytes).unwrap();
        let aset = &asets[0];

        let bind = ib_web::ue3::skeletal_mesh::compute_bind_pose_globals(&sk.bones);
        let mut verts = Vec::new();
        ib_web::ue3::skeletal_mesh::skin_vertices(&sk, &bind, &mut verts);
        let (bmn, bmx) = bbox(&verts);
        println!("{boss_pkg} BIND: X=[{:.2}..{:.2}] Y=[{:.2}..{:.2}] Z=[{:.2}..{:.2}]", bmn[0], bmx[0], bmn[1], bmx[1], bmn[2], bmx[2]);

        for clip in ["Move_Stance", "Attack_Small_Left"] {
            if let Some(seq) = aset.find_sequence(clip) {
                let mut globals = Vec::new();
                ib_web::ue3::anim::evaluate_pose(&sk.bones, aset, seq, 0.5, true, &mut globals);
                ib_web::ue3::skeletal_mesh::skin_vertices(&sk, &globals, &mut verts);
                let (mn, mx) = bbox(&verts);
                let h = mx[1] - mn[1];
                println!("  {clip}@0.5s: X=[{:.2}..{:.2}] Y=[{:.2}..{:.2}] Z=[{:.2}..{:.2}] (h={:.2}m)", mn[0], mx[0], mn[1], mx[1], mn[2], mx[2], h);
                assert!(h > 0.8 && h < 5.5, "{boss_pkg} {clip} abnormal height {h}");

                if clip == "Move_Stance" {
                    for (label, eq_opt, fb) in [("weapon", wp_pkg, "b_MF_Weapon_R"), ("shield", sh_pkg, "b_MF_Weapon_L")] {
                        if let Some(eq_name) = eq_opt {
                            let eb = read_apk_entry(&mut file, len, find(&format!("/{eq_name}")).unwrap());
                            let ep = ib_web::ue3::parse_package(&eb).unwrap();
                            let ei = ep.exports.iter().position(|e| ep.class_name(e.class_index).ok() == Some("SkeletalMesh")).unwrap();
                            let esk = ib_web::ue3::skeletal_mesh::parse_skeletal_mesh(&ep, &eb, ei).unwrap();
                            let mut ag = Vec::new();
                            ib_web::scene::retarget_attachment_bones(&sk.bones, &globals, &esk, fb, &mut ag);
                            let mut ev = Vec::new();
                            ib_web::ue3::skeletal_mesh::skin_vertices(&esk, &ag, &mut ev);
                            let (emn, emx) = bbox(&ev);
                            println!("    {label} ({eq_name}): X=[{:.2}..{:.2}] Y=[{:.2}..{:.2}] Z=[{:.2}..{:.2}]", emn[0], emx[0], emn[1], emx[1], emn[2], emx[2]);
                        }
                    }
                }
            }
        }
    }

    for arena_pkg in ["CastleArena.xxx", "Birthright_ThroneRoom.xxx", "Birthright_GrandHall.xxx", "Birthright_Courtyard.xxx", "Birthright_OuterWalls.xxx", "Birthright_Lab.xxx"] {
        let bytes = read_apk_entry(&mut file, len, find(&format!("/{arena_pkg}")).unwrap());
        let pkg = ib_web::ue3::parse_package(&bytes).unwrap();
        let level = ib_web::ue3::static_mesh::parse_level_scene(&pkg, &bytes).unwrap();
        let xf = ib_web::scene::compute_arena_stage_transform(level.stage_center, level.floor_y);
        let mut near_stage = 0usize;
        for inst in &level.instances {
            let m = xf.mul(inst.local_to_world);
            let p = m.0[3];
            let d = (p[0]*p[0] + p[1]*p[1] + p[2]*p[2]).sqrt();
            if d < 40.0 { near_stage += 1; }
        }
        println!("ARENA {arena_pkg}: {} instances ({near_stage} within 40m of origin), center={:?}, floor_y={:.2}", level.instances.len(), level.stage_center, level.floor_y);
    }
}

#[test]
#[ignore = "requires local APK (set IB_APK_PATH)"]
fn verify_skeletal_leg_anatomy_not_twisted() {
    let path = std::env::var("IB_APK_PATH").unwrap_or_else(|_| "infinity-blade-1-0-12.apk".into());
    let mut file = File::open(&path).expect("open APK");
    let len = file.metadata().expect("meta").len();
    let tail_len = len.min(65_557);
    let mut tail = vec![0u8; tail_len as usize];
    read_at(&mut file, len - tail_len, &mut tail, "EOCD");
    let eocd = zip::find_eocd(&tail).expect("EOCD");
    let mut cd = vec![0u8; eocd.cd_size as usize];
    read_at(&mut file, u64::from(eocd.cd_offset), &mut cd, "CD");
    let entries = zip::parse_central_dir(&cd, eocd.entry_count).expect("CD");
    let find = |suffix: &str| {
        entries.iter().find(|e| e.name.to_ascii_lowercase().ends_with(&suffix.to_ascii_lowercase()))
    };

    let find_bone = |bones: &[ib_web::ue3::skeletal_mesh::RefBone], sub: &str| -> usize {
        bones
            .iter()
            .position(|b| b.name.to_ascii_lowercase().contains(&sub.to_ascii_lowercase()))
            .unwrap_or_else(|| panic!("missing bone containing '{sub}'"))
    };

    let cases: [(&str, &str, &str, f32); 4] = [
        ("BOSS_6ft_SnS_IronGuard_SF.xxx", "BOSS_6ft_SnS_IronGuard_SF.xxx", "Move_Stance", 20.0),
        ("BOSS_10ft_SnS_BlackKnight_SF.xxx", "BOSS_10ft_SnS_BlackKnight_SF.xxx", "Move_Stance", 30.0),
        ("BOSS_15ft_2H_Executioner_SF.xxx", "BOSS_15ft_2H_Executioner_SF.xxx", "Move_Stance", 50.0),
        ("B_Wp_HeroArmor_01_SF.xxx", "SwordGame.xxx", "Move_Stance", 20.0),
    ];

    for (sk_pkg, anim_pkg, clip_name, max_foot_z_cm) in cases {
        let sk_bytes = read_apk_entry(&mut file, len, find(&format!("/{sk_pkg}")).unwrap());
        let sk_p = ib_web::ue3::parse_package(&sk_bytes).unwrap();
        let sk_idx = sk_p.exports.iter().position(|e| sk_p.class_name(e.class_index).ok() == Some("SkeletalMesh")).unwrap();
        let sk = ib_web::ue3::skeletal_mesh::parse_skeletal_mesh(&sk_p, &sk_bytes, sk_idx).unwrap();

        let anim_bytes = if anim_pkg == sk_pkg {
            sk_bytes
        } else {
            read_apk_entry(&mut file, len, find(&format!("/{anim_pkg}")).unwrap())
        };
        let anim_p = ib_web::ue3::parse_package(&anim_bytes).unwrap();
        let asets = ib_web::ue3::anim::parse_anim_sets(&anim_p, &anim_bytes).unwrap();
        let aset = asets
            .iter()
            .find(|a| a.find_sequence(clip_name).is_some())
            .unwrap_or_else(|| panic!("{anim_pkg}: missing clip {clip_name}"));
        let seq = aset.find_sequence(clip_name).unwrap();

        let i_pelvis = find_bone(&sk.bones, "pelvis");
        let i_head = find_bone(&sk.bones, "head");
        let i_calf_l = find_bone(&sk.bones, "calf_l");
        let i_foot_l = find_bone(&sk.bones, "foot_l");
        let i_calf_r = find_bone(&sk.bones, "calf_r");
        let i_foot_r = find_bone(&sk.bones, "foot_r");

        let mut globals = Vec::new();
        for t in [0.0_f32, 0.25, 0.5, 0.75] {
            ib_web::ue3::anim::evaluate_pose(&sk.bones, aset, seq, t * seq.duration, true, &mut globals);
            let pos = |idx: usize| globals[idx].0[3];
            let pelvis = pos(i_pelvis);
            let head = pos(i_head);
            let calf_l = pos(i_calf_l);
            let foot_l = pos(i_foot_l);
            let calf_r = pos(i_calf_r);
            let foot_r = pos(i_foot_r);

            // Legs must NOT cross over each other (L on +X, R on -X in UE3 space)!
            assert!(
                calf_l[0] > calf_r[0] + 15.0,
                "{sk_pkg}@{t}: knees crossed! calf_l.x={:.1}, calf_r.x={:.1}",
                calf_l[0], calf_r[0]
            );
            assert!(
                foot_l[0] > foot_r[0] + 15.0,
                "{sk_pkg}@{t}: feet crossed! foot_l.x={:.1}, foot_r.x={:.1}",
                foot_l[0], foot_r[0]
            );
            // Knees must stay above feet and feet near ground
            assert!(
                calf_l[2] > foot_l[2] + 10.0 && calf_r[2] > foot_r[2] + 10.0,
                "{sk_pkg}@{t}: knees below feet! calf_z=({:.1},{:.1}) foot_z=({:.1},{:.1})",
                calf_l[2], calf_r[2], foot_l[2], foot_r[2]
            );
            assert!(
                foot_l[2] < max_foot_z_cm && foot_r[2] < max_foot_z_cm,
                "{sk_pkg}@{t}: feet floating! foot_z=({:.1},{:.1})",
                foot_l[2], foot_r[2]
            );
            // Head must stay upright above pelvis
            assert!(
                head[2] > pelvis[2] + 40.0,
                "{sk_pkg}@{t}: head slumped! head_z={:.1}, pelvis_z={:.1}",
                head[2], pelvis[2]
            );
        }
        println!("ANATOMY VERIFIED: {sk_pkg} ({clip_name})");
    }
}

#[test]
#[ignore = "requires local APK (set IB_APK_PATH)"]
fn verify_ui_textures_voice_dialog_and_arena_lights() {
    let path = std::env::var("IB_APK_PATH").unwrap_or_else(|_| "infinity-blade-1-0-12.apk".into());
    let mut file = File::open(&path).expect("open APK");
    let len = file.metadata().expect("meta").len();
    let tail_len = len.min(65_557);
    let mut tail = vec![0u8; tail_len as usize];
    read_at(&mut file, len - tail_len, &mut tail, "EOCD");
    let eocd = zip::find_eocd(&tail).expect("EOCD");
    let mut cd = vec![0u8; eocd.cd_size as usize];
    read_at(&mut file, u64::from(eocd.cd_offset), &mut cd, "CD");
    let entries = zip::parse_central_dir(&cd, eocd.entry_count).expect("CD");
    let find = |suffix: &str| {
        entries.iter().find(|e| e.name.to_ascii_lowercase().ends_with(&suffix.to_ascii_lowercase()))
    };

    // 1. Verify authentic UI Texture2D decoding from B_UI.xxx, B_FrontEnd.xxx, B_UI_Boss.xxx, B_ItemIcons_SF.xxx
    for (pkg_name, tex_name) in [
        ("B_FrontEnd.xxx", "T_Title"),
        ("B_UI.xxx", "shield_button"),
        ("B_UI.xxx", "super_attack_full"),
        ("B_UI.xxx", "rage_full"),
        ("B_UI_Boss.xxx", "6ft_SnS_DarkLord"),
        ("B_ItemIcons_SF.xxx", "NewSwords_01"),
    ] {
        let bytes = read_apk_entry(&mut file, len, find(&format!("/{pkg_name}")).unwrap());
        let pkg = ib_web::ue3::parse_package(&bytes).unwrap();
        let idx = pkg
            .exports
            .iter()
            .position(|e| pkg.class_name(e.class_index).ok() == Some("Texture2D") && e.name.eq_ignore_ascii_case(tex_name))
            .unwrap_or_else(|| panic!("{pkg_name}: missing Texture2D {tex_name}"));
        let dt = ib_web::ue3::texture::decode_texture2d(&pkg, &bytes, idx, 512).unwrap();
        assert!(dt.width >= 64 && dt.height >= 64, "{pkg_name}/{tex_name} too small");
        println!("UI TEX VERIFIED: {pkg_name}/{tex_name} ({}x{})", dt.width, dt.height);
    }

    // 2. Verify ALL authentic voiced story, ending & Deathless Vault WAV extractions!
    for (pkg_name, wav_name) in [
        ("Battle_10ft_Scene01_LOC_INT.xxx", "GK_Sc1Ln1"),
        ("Battle_10ft_Scene01_LOC_INT.xxx", "KN_Sc1Ln2"),
        ("Battle_10ft_Scene01_LOC_INT.xxx", "GK_Sc1Ln6"),
        ("Battle_10ft_Scene01_LOC_INT.xxx", "GK_Sc1Ln7"),
        ("Birthright_P_LOC_INT.xxx", "KN_Sc2aLn1-01"),
        ("Battle_6ft_GodKing_LOC_INT.xxx", "GK_Sc2Ln1"),
        ("Battle_6ft_GodKing_LOC_INT.xxx", "GK_Sc3v1Ln1"),
        ("Battle_6ft_GodKing_LOC_INT.xxx", "GK_Sc3v1Ln4"),
        ("Battle_6ft_GodKing_LOC_INT.xxx", "GK_Sc4Ln1"),
        ("Battle_6ft_GodKing_LOC_INT.xxx", "GK_Sc5Ln1"),
        ("Battle_6ft_GodKing_LOC_INT.xxx", "GK_Sc6Ln2"),
        ("Battle_6ft_GodKing_LOC_INT.xxx", "GK_Sc7Ln1"),
        ("Battle_6ft_GodKing_LOC_INT.xxx", "GK_Sc7Ln2"),
        ("Battle_10ft_Deathless_LOC_INT.xxx", "knight_talktofaun_01"),
        ("Birthright_P_LOC_INT.xxx", "faun_introspeech_01"),
        ("Battle_10ft_Deathless_LOC_INT.xxx", "faun_introspeech_02"),
        ("Battle_10ft_Deathless_LOC_INT.xxx", "faun_introspeech_03"),
        ("Battle_10ft2Sw_Deathless_LOC_INT.xxx", "ninja_introspeech_01"),
        ("Birthright_P_LOC_INT.xxx", "mech_introspeech_01"),
        ("Birthright_P_LOC_INT.xxx", "knight_talktozero_01"),
        ("Birthright_P_LOC_INT.xxx", "zero_introspeech_01"),
        ("Birthright_P_LOC_INT.xxx", "zero_introspeech_02"),
        ("Birthright_P_LOC_INT.xxx", "knight_talktozero_02"),
        ("Birthright_P_LOC_INT.xxx", "zero_introspeech_03"),
        ("Birthright_P_LOC_INT.xxx", "knight_talktozero_03"),
        ("Birthright_P_LOC_INT.xxx", "zero_introspeech_04"),
        ("Battle_6ft_Zero_LOC_INT.xxx", "knight_talktozero_04"),
        ("Battle_6ft_Zero_LOC_INT.xxx", "zero_deathspeech"),
        ("Battle_6ft_Zero_LOC_INT.xxx", "knight_talktozero_05"),
    ] {
        let bytes = read_apk_entry(&mut file, len, find(&format!("/{pkg_name}")).unwrap());
        let pkg = ib_web::ue3::parse_package(&bytes).unwrap();
        let wavs = ib_web::ue3::audio::extract_package_wavs(&pkg, &bytes);
        let w = wavs
            .iter()
            .find(|w| w.name.eq_ignore_ascii_case(wav_name))
            .unwrap_or_else(|| panic!("{pkg_name}: missing dialog WAV {wav_name}"));
        assert!(w.wav_bytes.len() > 1024);
        println!("VOICE WAV VERIFIED: {pkg_name}/{wav_name} ({} bytes)", w.wav_bytes.len());
    }

    // 2b. Verify all 4 Deathless Vault bosses, The Infinity Blade (Sword_26), and rotating Bloodlines on the real 30-boss APK catalog!
    let items_ini = read_apk_entry(&mut file, len, find("cooked/sworditems.ini").unwrap());
    let boss_ini = read_apk_entry(&mut file, len, find("cooked/swordbossitems.ini").unwrap());
    let game_int = read_apk_entry(&mut file, len, find("localization/int/swordgame.int").unwrap());
    let xxx_names: Vec<String> = entries
        .iter()
        .filter(|e| e.name.to_ascii_lowercase().ends_with(".xxx"))
        .map(|e| e.name.clone())
        .collect();
    let cat = ib_web::game_data::parse_game_catalog(&items_ini, &boss_ini, &game_int, &xxx_names);
    let ib_sword = cat.find_item(ib_web::campaign::INFINITY_BLADE_ID).expect("Sword_26 Infinity Blade must exist");
    assert_eq!(ib_sword.package_name, "B_Wp_InfinityBlade_Sword_SF.xxx");

    let vault = ib_web::campaign::CampaignState::vault_encounters(&cat);
    assert_eq!(vault.len(), 4);
    assert_eq!(
        vault.iter().map(|e| e.boss_id.as_str()).collect::<Vec<_>>(),
        vec!["10ft_SnS_Faun", "10ft_2Sword_Ninja", "10ft_SnS_Mech", "6ft_SnS_Zero"]
    );
    let mut seen_titans = std::collections::BTreeSet::new();
    for bl in 1..=8 {
        let encs = ib_web::campaign::CampaignState::encounters_for_bloodline(&cat, bl);
        assert_eq!(encs[5].boss_id, "6ft_SnS_DarkLord");
        for e in &encs[..5] {
            let low = e.boss_id.to_ascii_lowercase();
            assert!(
                !low.contains("darklord") && !low.contains("faun") && !low.contains("ninja")
                    && !low.contains("mech") && !low.contains("zero"),
                "special boss {} leaked into Citadel stage {}",
                e.boss_id, e.index
            );
            seen_titans.insert(e.boss_id.clone());
        }
    }
    assert_eq!(
        seen_titans.len(),
        25,
        "expected all 25 distinct rotating Citadel Titans across Bloodlines 1..=8, got {}",
        seen_titans.len()
    );
    println!("STORY & VAULT CATALOG VERIFIED: {} rotating Citadel Titans + 4 Deathless Vault bosses + Infinity Blade", seen_titans.len());

    // 3. Verify real UE3 arena lights & calibrated stages
    for arena_pkg in ["CastleArena.xxx", "Birthright_Courtyard.xxx", "Birthright_ThroneRoom.xxx"] {
        let bytes = read_apk_entry(&mut file, len, find(&format!("/{arena_pkg}")).unwrap());
        let pkg = ib_web::ue3::parse_package(&bytes).unwrap();
        let level = ib_web::ue3::static_mesh::parse_level_scene(&pkg, &bytes).unwrap();
        let (center, floor_y, _yaw, _outdoor) = ib_web::ue3::static_mesh::calibrate_arena_stage(arena_pkg, &level);
        assert!(
            level.dir_light.is_some() || !level.point_lights.is_empty(),
            "{arena_pkg}: expected real UE3 lights"
        );
        println!(
            "ARENA LIGHTS VERIFIED: {arena_pkg} dir={} pts={} calibrated_stage=({:.2},{:.2},{:.2}) floor={:.2}",
            level.dir_light.is_some(),
            level.point_lights.len(),
            center[0], center[1], center[2], floor_y
        );
    }
}

#[test]
#[ignore = "requires local APK (set IB_APK_PATH)"]
fn verify_titan_faces_camera_and_skydome_loads() {
    let path = std::env::var("IB_APK_PATH").unwrap_or_else(|_| "infinity-blade-1-0-12.apk".into());
    let mut file = File::open(&path).expect("open APK");
    let len = file.metadata().expect("meta").len();
    let tail_len = len.min(65_557);
    let mut tail = vec![0u8; tail_len as usize];
    read_at(&mut file, len - tail_len, &mut tail, "EOCD");
    let eocd = zip::find_eocd(&tail).expect("EOCD");
    let mut cd = vec![0u8; eocd.cd_size as usize];
    read_at(&mut file, u64::from(eocd.cd_offset), &mut cd, "CD");
    let entries = zip::parse_central_dir(&cd, eocd.entry_count).expect("CD");
    let find = |suffix: &str| {
        entries.iter().find(|e| e.name.to_ascii_lowercase().ends_with(&suffix.to_ascii_lowercase()))
    };

    // 1. IronGuard front (LoinCloth_Front) must have greater +Z_gl than back (facing camera at +Z_gl!),
    //    and right-hand sword must sit on -X_gl (screen left when facing the player).
    let ig_bytes = read_apk_entry(&mut file, len, find("/BOSS_6ft_SnS_IronGuard_SF.xxx").unwrap());
    let ig_pkg = ib_web::ue3::parse_package(&ig_bytes).unwrap();
    let sk_idx = ig_pkg.exports.iter().position(|e| ig_pkg.class_name(e.class_index).ok() == Some("SkeletalMesh")).unwrap();
    let sk = ib_web::ue3::skeletal_mesh::parse_skeletal_mesh(&ig_pkg, &ig_bytes, sk_idx).unwrap();
    let bind = ib_web::ue3::skeletal_mesh::compute_bind_pose_globals(&sk.bones);
    let bone_gl = |sub: &str| -> [f32; 3] {
        let i = sk.bones.iter().position(|b| b.name.eq_ignore_ascii_case(sub)).unwrap();
        let g = bind[i].0[3];
        ib_web::math::ue3_pos_to_gl([g[0], g[1], g[2]])
    };
    let front = bone_gl("b_MF_LoinCloth_Front");
    let back = bone_gl("b_MF_LoinCloth_Back");
    let hand_r = bone_gl("b_MF_Hand_R");
    let hand_l = bone_gl("b_MF_Hand_L");
    assert!(
        front[2] > back[2] + 0.15,
        "Titan must face +Z_gl toward camera! front.z={:.3}, back.z={:.3}",
        front[2], back[2]
    );
    assert!(
        hand_r[0] < -0.3 && hand_l[0] > 0.3,
        "Titan right sword hand must be -X_gl (screen left) and left shield +X_gl: R={:.2}, L={:.2}",
        hand_r[0], hand_l[0]
    );

    // 2. Real SkyDome (SM_ShaneSky_01) must load, cover the sky above the fight stage, and resolve T_Sky_04!
    for arena_pkg in ["CastleArena.xxx", "Birthright_Courtyard.xxx", "Birthright_OuterWalls.xxx", "Birthright_ThroneRoom.xxx"] {
        let bytes = read_apk_entry(&mut file, len, find(&format!("/{arena_pkg}")).unwrap());
        let pkg = ib_web::ue3::parse_package(&bytes).unwrap();
        let level = ib_web::ue3::static_mesh::parse_level_scene(&pkg, &bytes).unwrap();
        let (stage_c, floor_y, stage_yaw, is_outdoor) =
            ib_web::ue3::static_mesh::calibrate_arena_stage(arena_pkg, &level);
        let stage_xf = ib_web::scene::compute_arena_stage_transform_yaw(stage_c, floor_y, stage_yaw);
        let mesh_map: std::collections::BTreeMap<usize, &ib_web::ue3::static_mesh::ParsedStaticMesh> =
            level.meshes.iter().map(|(i, m)| (*i, m)).collect();

        let mut sky_count = 0usize;
        let mut sky_tex_ok = false;
        for inst in &level.instances {
            let m = mesh_map[&inst.static_mesh_export];
            if m.name.to_ascii_lowercase().contains("sky") {
                sky_count += 1;
                let xf = stage_xf.mul(inst.local_to_world);
                let mut mn = [f32::INFINITY; 3];
                let mut mx = [f32::NEG_INFINITY; 3];
                for v in &m.vertices {
                    let p = xf.transform_point(ib_web::math::Vec3(v.pos));
                    for k in 0..3 {
                        mn[k] = mn[k].min(p.0[k]);
                        mx[k] = mx[k].max(p.0[k]);
                    }
                }
                let mat_ref = inst.material_overrides.first().copied().filter(|&r| r > 0)
                    .or_else(|| m.sections.first().map(|s| s.material_ref))
                    .unwrap_or(0);
                let mat = ib_web::ue3::material::resolve_material(&pkg, &bytes, mat_ref).ok().flatten();
                let mut tex_info = String::from("none");
                if let Some(ref mt) = mat {
                    if let Some(tref) = mt.base_texture.filter(|&r| r > 0) {
                        if let Ok(dt) = ib_web::ue3::texture::decode_texture2d(&pkg, &bytes, (tref - 1) as usize, 512) {
                            let mut sum = [0u64; 3];
                            let n = (dt.width * dt.height) as u64;
                            for px in dt.rgba8.chunks_exact(4) {
                                sum[0] += u64::from(px[0]);
                                sum[1] += u64::from(px[1]);
                                sum[2] += u64::from(px[2]);
                            }
                            let avg = [sum[0] / n.max(1), sum[1] / n.max(1), sum[2] / n.max(1)];
                            tex_info = format!("{}x{} srgb={} unlit={} avgRGB={:?}", dt.width, dt.height, dt.srgb, mt.unlit, avg);
                            if avg[0] + avg[1] + avg[2] > 60 {
                                sky_tex_ok = true;
                            }
                        }
                    }
                }
                println!(
                    "SKY {arena_pkg} ({}): X=[{:.0}..{:.0}] Y=[{:.0}..{:.0}] Z=[{:.0}..{:.0}] tex={tex_info}",
                    m.name, mn[0], mx[0], mn[1], mx[1], mn[2], mx[2]
                );
            }
        }
        assert!(sky_count > 0, "{arena_pkg}: expected SM_ShaneSky_01 sky dome in LevelScene!");
        if is_outdoor {
            assert!(sky_tex_ok, "{arena_pkg}: expected valid non-black sky texture!");
        }

        // Check nearby non-sky meshes around duel camera (+0.62, 1.24, +2.65) and behind titan (-Z)
        let mut cam_blockers = Vec::new();
        let mut backdrop_meshes = 0usize;
        for inst in &level.instances {
            let m = mesh_map[&inst.static_mesh_export];
            if m.name.to_ascii_lowercase().contains("sky") {
                continue;
            }
            let xf = stage_xf.mul(inst.local_to_world);
            let mut mn = [f32::INFINITY; 3];
            let mut mx = [f32::NEG_INFINITY; 3];
            for v in m.vertices.iter().step_by((m.vertices.len() / 64).max(1)) {
                let p = xf.transform_point(ib_web::math::Vec3(v.pos));
                for k in 0..3 {
                    mn[k] = mn[k].min(p.0[k]);
                    mx[k] = mx[k].max(p.0[k]);
                }
            }
            if mn[2] < -1.5 && mx[1] > 1.5 && mn[0] < 18.0 && mx[0] > -18.0 {
                backdrop_meshes += 1;
            }
            // Flag vertical walls/props intersecting camera-to-hero zone (y > 0.65, z in [1.3..3.1], x in [-0.2..1.4])
            if mx[1] > 0.65 && mn[1] < 2.2 && mn[2] < 3.1 && mx[2] > 1.3 && mn[0] < 1.4 && mx[0] > -0.2 {
                cam_blockers.push(format!("{} Y=[{:.1}..{:.1}] Z=[{:.1}..{:.1}]", m.name, mn[1], mx[1], mn[2], mx[2]));
            }
        }
        println!(
            "STAGE {arena_pkg} (outdoor={is_outdoor}, yaw={:.2}): {} inst, backdrop={backdrop_meshes}, cam_zone={:?}",
            stage_yaw, level.instances.len(), &cam_blockers[..cam_blockers.len().min(6)]
        );
    }

    // 3. Verify exact screen-space framing [u, v] of Titan (center-left) AND Foreground Hero Siris (lower-right)!
    let sg_bytes = read_apk_entry(&mut file, len, find("/SwordGame.xxx").unwrap());
    let sg_pkg = ib_web::ue3::parse_package(&sg_bytes).unwrap();
    let sg_sets = ib_web::ue3::anim::parse_anim_sets(&sg_pkg, &sg_bytes).unwrap();
    let hero_aset = sg_sets.iter().find(|s| s.name.eq_ignore_ascii_case("Player_Base_Anims")).unwrap();
    let ha_bytes = read_apk_entry(&mut file, len, find("/B_Wp_HeroArmor_01_SF.xxx").unwrap());
    let ha_pkg = ib_web::ue3::parse_package(&ha_bytes).unwrap();
    let ha_idx = ha_pkg.exports.iter().position(|e| ha_pkg.class_name(e.class_index).ok() == Some("SkeletalMesh")).unwrap();
    let ha_sk = ib_web::ue3::skeletal_mesh::parse_skeletal_mesh(&ha_pkg, &ha_bytes, ha_idx).unwrap();
    let ha_part = ib_web::scene::SkinnedPart::new(ha_sk.clone(), 10, Vec::new());

    let ig_part = ib_web::scene::SkinnedPart::new(sk.clone(), 11, Vec::new());
    let ig_sets = ib_web::ue3::anim::parse_anim_sets(&ig_pkg, &ig_bytes).unwrap();
    let mut ig_globals = Vec::new();
    ib_web::ue3::anim::evaluate_pose(
        &sk.bones,
        &ig_sets[0],
        ig_sets[0].find_sequence("Move_Stance").unwrap(),
        0.5,
        true,
        &mut ig_globals,
    );
    let mut hero_globals = Vec::new();
    ib_web::ue3::anim::evaluate_pose(
        &ha_sk.bones,
        hero_aset,
        hero_aset.find_sequence("Move_Stance").unwrap(),
        0.5,
        true,
        &mut hero_globals,
    );

    let st = ib_web::combat::CombatState::new(
        ib_web::campaign::PlayerCombatStats {
            level: 1, max_hp: 150.0, attack: 22.0, shield_max: 100.0, magic: 24.0,
            element: ib_web::game_data::ElementKind::None, spell: ib_web::game_data::SpellKind::Heal,
        },
        ib_web::campaign::BossCombatStats {
            id: "6ft_SnS_IronGuard".into(), name: "Dark Knight".into(), level: 1, max_hp: 300.0,
            damage: 20.0, shield_damage: 1.0, anim_speed: 1.0, scale: 1.15, archetype: ib_web::game_data::BossArchetype::SixFootSnS,
            music_track: "Boss1A.mp3".into(),
        },
        ib_web::combat::BossAnimClips::from_anim_set(&ig_sets[0]),
    );
    let frame = ib_web::scene::build_duel_frame(&ib_web::scene::DuelRenderInputs {
        state: &st, mode: ib_web::scene::CameraMode::Duel, phase_time: 1.0,
        explore_step: 0, explore_pan_t: 0.0, look_yaw: 0.0, look_pitch: 0.0, aspect: 16.0 / 9.0,
        arena: None, boss_body: Some(&ig_part), boss_weapon: None, boss_shield: None,
        hero_armor: Some(&ha_part), hero_helmet: None, hero_sword: None, hero_shield: None,
    });
    let boss_m = ib_web::scene::boss_world_model(Some(&ig_part), 1.15);
    let hero_m = ib_web::scene::hero_duel_model_for(Some(&ha_part), Some(&ig_part), 1.15, 16.0 / 9.0, 0.0, false);
    let proj_bone = |part: &ib_web::scene::SkinnedPart, globs: &[ib_web::math::Mat4], m: ib_web::math::Mat4, sub: &str| {
        let p = ib_web::scene::bone_world_pos_gl(part, globs, m, sub).unwrap();
        ib_web::scene::project_world_to_screen(frame.view_proj, p)
    };
    let t_head = proj_bone(&ig_part, &ig_globals, boss_m, "head");
    let t_chest = proj_bone(&ig_part, &ig_globals, boss_m, "spine");
    let t_hand_r = proj_bone(&ig_part, &ig_globals, boss_m, "hand_r");
    let t_hand_l = proj_bone(&ig_part, &ig_globals, boss_m, "hand_l");
    let h_head = proj_bone(&ha_part, &hero_globals, hero_m, "head");
    let h_chest = proj_bone(&ha_part, &hero_globals, hero_m, "spine");
    let h_hand_l = proj_bone(&ha_part, &hero_globals, hero_m, "hand_l");
    let h_hand_r = proj_bone(&ha_part, &hero_globals, hero_m, "hand_r");
    println!(
        "DUEL POV (16:9): Titan head=({:.2},{:.2}) chest=({:.2},{:.2}) swordR=({:.2},{:.2}) shieldL=({:.2},{:.2}) | Hero head=({:.2},{:.2}) chest=({:.2},{:.2}) shieldL=({:.2},{:.2}) swordR=({:.2},{:.2})",
        t_head[0], t_head[1], t_chest[0], t_chest[1], t_hand_r[0], t_hand_r[1], t_hand_l[0], t_hand_l[1],
        h_head[0], h_head[1], h_chest[0], h_chest[1], h_hand_l[0], h_hand_l[1], h_hand_r[0], h_hand_r[1],
    );
    assert!(t_head[2] == 1.0 && t_chest[2] == 1.0, "Titan must be visible on screen");
    assert!(h_head[2] == 1.0 && h_chest[2] == 1.0, "Hero must be visible in lower-right foreground");
    assert!(h_head[1] > 0.05 && h_head[1] < 0.65, "Hero head must not clip off top edge: v={:.2}", h_head[1]);
    assert!(t_hand_r[0] < t_hand_l[0], "Titan right sword must be screen-left of Titan left shield!");
    assert!(h_chest[0] > t_chest[0] + 0.12, "Hero must sit in right foreground relative to Titan!");

    // Also verify 9:16 mobile portrait keeps BOTH Titan and foreground Hero cleanly inside [0..1]
    let frame_mob = ib_web::scene::build_duel_frame(&ib_web::scene::DuelRenderInputs {
        state: &st, mode: ib_web::scene::CameraMode::Duel, phase_time: 1.0,
        explore_step: 0, explore_pan_t: 0.0, look_yaw: 0.0, look_pitch: 0.0, aspect: 9.0 / 16.0,
        arena: None, boss_body: Some(&ig_part), boss_weapon: None, boss_shield: None,
        hero_armor: Some(&ha_part), hero_helmet: None, hero_sword: None, hero_shield: None,
    });
    let hero_m_mob = ib_web::scene::hero_duel_model_for(Some(&ha_part), Some(&ig_part), 1.15, 9.0 / 16.0, 0.0, false);
    let h_chest_mob = ib_web::scene::project_world_to_screen(
        frame_mob.view_proj,
        ib_web::scene::bone_world_pos_gl(&ha_part, &hero_globals, hero_m_mob, "spine").unwrap(),
    );
    assert!(
        h_chest_mob[2] == 1.0 && h_chest_mob[0] > 0.5 && h_chest_mob[0] < 0.98,
        "Hero must stay visible on 9:16 portrait! got {:?}",
        h_chest_mob
    );
    println!("DUEL POV (9:16 portrait): Hero chest=({:.2},{:.2})", h_chest_mob[0], h_chest_mob[1]);
}

fn ray_tri_hit(orig: [f32; 3], dir: [f32; 3], v0: [f32; 3], v1: [f32; 3], v2: [f32; 3]) -> Option<f32> {
    let sub = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let cross = |a: [f32; 3], b: [f32; 3]| [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];

    let e1 = sub(v1, v0);
    let e2 = sub(v2, v0);
    let p = cross(dir, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-7 {
        return None;
    }
    let inv = 1.0 / det;
    let tvec = sub(orig, v0);
    let u = dot(tvec, p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross(tvec, e1);
    let v = dot(dir, q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = dot(e2, q) * inv;
    if t > 0.02 && t < 0.98 {
        Some(t)
    } else {
        None
    }
}

#[test]
#[ignore = "requires local APK (set IB_APK_PATH)"]
fn verify_all_arenas_camera_sightline_unobstructed() {
    let path = std::env::var("IB_APK_PATH").unwrap_or_else(|_| "infinity-blade-1-0-12.apk".into());
    let mut file = File::open(&path).expect("open APK");
    let len = file.metadata().expect("meta").len();
    let tail_len = len.min(65_557);
    let mut tail = vec![0u8; tail_len as usize];
    read_at(&mut file, len - tail_len, &mut tail, "EOCD");
    let eocd = zip::find_eocd(&tail).expect("EOCD");
    let mut cd = vec![0u8; eocd.cd_size as usize];
    read_at(&mut file, u64::from(eocd.cd_offset), &mut cd, "CD");
    let entries = zip::parse_central_dir(&cd, eocd.entry_count).expect("CD");
    let find = |suffix: &str| {
        entries.iter().find(|e| e.name.to_ascii_lowercase().ends_with(&suffix.to_ascii_lowercase()))
    };

    // Raycast Explore, BossIntro, 6ft Duel (center + dodge L/R), 15ft Duel, and VictoryPan across ALL 7 playable arenas!
    let mut total_blocked = Vec::new();
    for arena_pkg in [
        "CastleArena.xxx",
        "Birthright_Courtyard.xxx",
        "Birthright_OuterWalls.xxx",
        "Birthright_GrandHall.xxx",
        "Birthright_Dungeon.xxx",
        "Birthright_Lab.xxx",
        "Birthright_ThroneRoom.xxx",
    ] {
        let bytes = read_apk_entry(&mut file, len, find(&format!("/{arena_pkg}")).unwrap());
        let pkg = ib_web::ue3::parse_package(&bytes).unwrap();
        let level = ib_web::ue3::static_mesh::parse_level_scene(&pkg, &bytes).unwrap();
        let (stage_c, floor_y, stage_yaw, is_outdoor) =
            ib_web::ue3::static_mesh::calibrate_arena_stage(arena_pkg, &level);
        let stage_xf = ib_web::scene::compute_arena_stage_transform_yaw(stage_c, floor_y, stage_yaw);
        let mesh_map: std::collections::BTreeMap<usize, &ib_web::ue3::static_mesh::ParsedStaticMesh> =
            level.meshes.iter().map(|(i, m)| (*i, m)).collect();

        // Pre-transform all non-sky mesh triangles in nearby stage radius (12m) for fast exact raycasting
        let mut tris: Vec<(&str, [f32; 3], [f32; 3], [f32; 3])> = Vec::new();
        for inst in &level.instances {
            let m = mesh_map[&inst.static_mesh_export];
            if m.name.to_ascii_lowercase().contains("sky") {
                continue;
            }
            let xf = stage_xf.mul(inst.local_to_world);
            let pts: Vec<[f32; 3]> = m
                .vertices
                .iter()
                .map(|v| xf.transform_point(ib_web::math::Vec3(v.pos)).0)
                .collect();
            for tri in m.indices.chunks_exact(3) {
                let a = pts[tri[0] as usize];
                let b = pts[tri[1] as usize];
                let c = pts[tri[2] as usize];
                let mnx = a[0].min(b[0]).min(c[0]);
                let mxx = a[0].max(b[0]).max(c[0]);
                let mny = a[1].min(b[1]).min(c[1]);
                let mxy = a[1].max(b[1]).max(c[1]);
                let mnz = a[2].min(b[2]).min(c[2]);
                let mxz = a[2].max(b[2]).max(c[2]);
                if mxx < -4.0 || mnx > 4.0 || mxy < -1.0 || mny > 6.0 || mxz < -5.0 || mnz > 12.0 {
                    continue;
                }
                tris.push((m.name.as_str(), a, b, c));
            }
        }

        // Test Explore, BossIntro, 6ft Duel (center + dodge L/R), 15ft Duel (incl. 3.2m giant head), and VictoryPan sightlines!
        let configs: [(&str, [f32; 3], f32, f32, f32); 8] = [
            ("explore0", [1.40, 1.95, 9.20], -0.63, 0.79, 1.70),
            ("explore1", [0.35, 1.50, 4.80], -0.63, 0.79, 1.70),
            ("intro", [0.28, 1.42, 3.92], -0.63, 0.79, 1.70),
            ("6ft", [0.08, 1.06, 2.07], -0.63, 0.79, 1.70),
            ("6ft_dodgeL", [-0.33, 1.06, 2.07], -0.63, 0.79, 1.70),
            ("6ft_dodgeR", [0.49, 1.06, 2.07], -0.63, 0.79, 1.70),
            ("15ft", [0.08, 1.28, 2.68], -1.80, 1.40, 3.15),
            ("victory", [2.10, 1.65, 2.10], -0.63, 0.79, 1.70),
        ];
        let mut arena_hits = Vec::new();
        for (tag, eye, bz, hz, head_y) in configs {
            let targets: [(&str, [f32; 3]); 7] = [
                ("titan_pelvis", [-0.24, 0.85, bz]),
                ("titan_chest", [-0.24, 1.30, bz]),
                ("titan_head", [-0.24, head_y, bz]),
                ("titan_sword", [-0.68, 1.20, bz]),
                ("titan_shield", [0.18, 1.15, bz]),
                ("hero_chest", [0.44, 1.05, hz]),
                ("hero_head", [0.44, 1.48, hz]),
            ];
            for (tname, tgt) in targets {
                let dir = [tgt[0] - eye[0], tgt[1] - eye[1], tgt[2] - eye[2]];
                let mut closest: Option<(f32, &str)> = None;
                for &(mname, a, b, c) in &tris {
                    if let Some(t) = ray_tri_hit(eye, dir, a, b, c) {
                        if closest.map(|(ct, _)| t < ct).unwrap_or(true) {
                            closest = Some((t, mname));
                        }
                    }
                }
                if let Some((t, mname)) = closest {
                    arena_hits.push(format!("{tag}:{tname} blocked by {mname} @t={t:.2}"));
                }
            }
        }
        // Also check actual floor height directly beneath Titan (-0.24, -0.63) and Hero (0.44, 0.79)
        let floor_at = |x: f32, z: f32| -> Option<(f32, &str)> {
            let orig = [x, 3.0, z];
            let dir = [0.0, -8.0, 0.0];
            let mut best: Option<(f32, &str)> = None;
            for &(mname, a, b, c) in &tris {
                if let Some(t) = ray_tri_hit(orig, dir, a, b, c) {
                    let y = orig[1] + dir[1] * t;
                    if y <= 2.5 && best.map(|(by, _)| y > by).unwrap_or(true) {
                        best = Some((y, mname));
                    }
                }
            }
            best
        };
        let fl_titan = floor_at(-0.24, -0.63);
        let fl_hero = floor_at(0.44, 0.79);
        let fl_cam = floor_at(0.08, 2.07);
        println!(
            "SIGHTLINE {arena_pkg} (stage=({:.2},{:.2},{:.2}) yaw={:.2} out={is_outdoor}): tris={} fl_titan={:?} fl_hero={:?} fl_cam={:?} hits={}",
            stage_c[0], stage_c[1], stage_c[2], stage_yaw, tris.len(), fl_titan, fl_hero, fl_cam, arena_hits.len()
        );
        for h in &arena_hits {
            println!("  BLOCKED: {h}");
        }
        if let Some((fy, mname)) = fl_titan {
            assert!(
                fy.abs() < 0.25,
                "{arena_pkg}: Titan floor offset too large ({fy:.2}m on {mname})"
            );
        }
        if let Some((fy, mname)) = fl_hero {
            assert!(
                fy.abs() < 0.25,
                "{arena_pkg}: Hero floor offset too large ({fy:.2}m on {mname})"
            );
        }
        if !arena_hits.is_empty() {
            total_blocked.push(format!("{arena_pkg}: {} blocked rays", arena_hits.len()));
        }
    }
    assert!(
        total_blocked.is_empty(),
        "Camera sightline obstructed in arenas: {:?}",
        total_blocked
    );
}

#[test]
#[ignore = "requires local APK (set IB_APK_PATH)"]
fn verify_boss_weapon_attachment_no_double_swords() {
    let path = std::env::var("IB_APK_PATH").unwrap_or_else(|_| "infinity-blade-1-0-12.apk".into());
    let mut file = File::open(&path).expect("open APK");
    let len = file.metadata().expect("meta").len();
    let tail_len = len.min(65_557);
    let mut tail = vec![0u8; tail_len as usize];
    read_at(&mut file, len - tail_len, &mut tail, "EOCD");
    let eocd = zip::find_eocd(&tail).expect("EOCD");
    let mut cd = vec![0u8; eocd.cd_size as usize];
    read_at(&mut file, u64::from(eocd.cd_offset), &mut cd, "CD");
    let entries = zip::parse_central_dir(&cd, eocd.entry_count).expect("CD");

    let items_ini = read_apk_entry(&mut file, len, entries.iter().find(|e| e.name.to_ascii_lowercase().ends_with("cooked/sworditems.ini")).unwrap());
    let boss_ini = read_apk_entry(&mut file, len, entries.iter().find(|e| e.name.to_ascii_lowercase().ends_with("cooked/swordbossitems.ini")).unwrap());
    let game_int = read_apk_entry(&mut file, len, entries.iter().find(|e| e.name.to_ascii_lowercase().ends_with("localization/int/swordgame.int")).unwrap());
    let xxx_names: Vec<String> = entries
        .iter()
        .filter(|e| e.name.to_ascii_lowercase().ends_with(".xxx"))
        .map(|e| e.name.clone())
        .collect();
    let cat = ib_web::game_data::parse_game_catalog(&items_ini, &boss_ini, &game_int, &xxx_names);

    let mut double_weapon = Vec::new();
    for b in &cat.bosses {
        let ent = entries
            .iter()
            .find(|e| e.name.to_ascii_lowercase().ends_with(&format!("/{}", b.package_name.to_ascii_lowercase())))
            .unwrap();
        let bytes = read_apk_entry(&mut file, len, ent);
        let pkg = ib_web::ue3::parse_package(&bytes).unwrap();
        let sk_exports: Vec<(usize, &str)> = pkg
            .exports
            .iter()
            .enumerate()
            .filter(|(_, e)| pkg.class_name(e.class_index).ok() == Some("SkeletalMesh"))
            .map(|(i, e)| (i, e.name.as_str()))
            .collect();
        let sk = ib_web::ue3::skeletal_mesh::parse_skeletal_mesh(&pkg, &bytes, sk_exports[0].0).unwrap();
        let is_wp_r = |name: &str| {
            let l = name.to_ascii_lowercase();
            l == "b_mf_weapon_r" || l == "b_mf_weapon_r_end"
        };
        let is_wp_l = |name: &str| {
            let l = name.to_ascii_lowercase();
            l == "b_mf_weapon_l" || l == "b_mf_weapon_l_end"
        };
        let mut cnt_r = 0usize;
        let mut cnt_l = 0usize;
        for v in &sk.vertices {
            for k in 0..4 {
                if v.weights[k] > 0 {
                    if let Some(bn) = sk.bones.get(v.bones[k] as usize) {
                        if is_wp_r(&bn.name) {
                            cnt_r += 1;
                        }
                        if is_wp_l(&bn.name) {
                            cnt_l += 1;
                        }
                    }
                }
            }
        }
        assert!(
            cnt_r >= 100,
            "{}: expected baked right-hand weapon vertices, got {cnt_r}",
            b.id
        );
        if cnt_r > 10 && b.weapon_package.is_some() {
            double_weapon.push(format!("{}: baked_R={cnt_r} AND external {:?}", b.id, b.weapon_package));
        }
        if cnt_l > 10 && b.shield_package.is_some() {
            double_weapon.push(format!("{}: baked_L={cnt_l} AND external {:?}", b.id, b.shield_package));
        }
    }
    assert!(
        double_weapon.is_empty(),
        "Bosses holding duplicate weapons/shields: {:#?}",
        double_weapon
    );

    // Also verify Hero Armor has 0 baked weapon vertices (so Siris holds only his single equipped sword & shield!)
    let ha_ent = entries
        .iter()
        .find(|e| e.name.to_ascii_lowercase().ends_with("/b_wp_heroarmor_01_sf.xxx"))
        .unwrap();
    let ha_bytes = read_apk_entry(&mut file, len, ha_ent);
    let ha_pkg = ib_web::ue3::parse_package(&ha_bytes).unwrap();
    let ha_idx = ha_pkg
        .exports
        .iter()
        .position(|e| ha_pkg.class_name(e.class_index).ok() == Some("SkeletalMesh"))
        .unwrap();
    let ha_sk = ib_web::ue3::skeletal_mesh::parse_skeletal_mesh(&ha_pkg, &ha_bytes, ha_idx).unwrap();
    let hero_baked_wp = ha_sk
        .vertices
        .iter()
        .filter(|v| {
            (0..4).any(|k| {
                v.weights[k] > 0
                    && ha_sk
                        .bones
                        .get(v.bones[k] as usize)
                        .is_some_and(|bn| bn.name.to_ascii_lowercase().contains("weapon"))
            })
        })
        .count();
    assert_eq!(hero_baked_wp, 0, "Hero armor should not have baked weapon vertices");
}

#[test]
#[ignore = "requires local APK (set IB_APK_PATH)"]
fn verify_boss_attack_parry_directions_match_animations() {
    let path = std::env::var("IB_APK_PATH").unwrap_or_else(|_| "infinity-blade-1-0-12.apk".into());
    let mut file = File::open(&path).expect("open APK");
    let len = file.metadata().expect("meta").len();
    let tail_len = len.min(65_557);
    let mut tail = vec![0u8; tail_len as usize];
    read_at(&mut file, len - tail_len, &mut tail, "EOCD");
    let eocd = zip::find_eocd(&tail).expect("EOCD");
    let mut cd = vec![0u8; eocd.cd_size as usize];
    read_at(&mut file, u64::from(eocd.cd_offset), &mut cd, "CD");
    let entries = zip::parse_central_dir(&cd, eocd.entry_count).expect("CD");

    let view = ib_web::math::Mat4::look_at_rh(
        ib_web::math::Vec3::new(0.08, 1.06, 2.07),
        ib_web::math::Vec3::new(-0.24, 1.25, -0.63),
        ib_web::math::Vec3::new(0.0, 1.0, 0.0),
    );
    let proj = ib_web::math::Mat4::perspective_rh(52.0_f32.to_radians(), 16.0 / 9.0, 0.1, 200.0);
    let vp = proj.mul(view);

    for pkg_name in [
        "BOSS_6ft_SnS_IronGuard_SF.xxx",
        "BOSS_6ft_SnS_DarkLord_SF.xxx",
        "BOSS_10ft_SnS_BlackKnight_SF.xxx",
        "BOSS_10ft_2Sword_Ninja_SF.xxx",
        "BOSS_15ft_2H_Warden_SF.xxx",
    ] {
        let ent = entries
            .iter()
            .find(|e| e.name.to_ascii_lowercase().ends_with(&format!("/{}", pkg_name.to_ascii_lowercase())))
            .unwrap();
        let bytes = read_apk_entry(&mut file, len, ent);
        let pkg = ib_web::ue3::parse_package(&bytes).unwrap();
        let sk_idx = pkg.exports.iter().position(|e| pkg.class_name(e.class_index).ok() == Some("SkeletalMesh")).unwrap();
        let sk = ib_web::ue3::skeletal_mesh::parse_skeletal_mesh(&pkg, &bytes, sk_idx).unwrap();
        let aset = ib_web::ue3::anim::parse_anim_sets(&pkg, &bytes).unwrap().into_iter().next().unwrap();
        let part = ib_web::scene::SkinnedPart::new(sk, 0, vec![]);
        let model = ib_web::scene::boss_world_model(Some(&part), 1.0);
        let curated = ib_web::combat::BossAnimClips::from_anim_set(&aset);
        assert!(curated.attacks.len() >= 4, "{pkg_name}: expected >=4 curated attacks");

        let mut globals = Vec::new();
        for atk in &curated.attacks {
            assert!(
                atk.impact_time > atk.parry_start + 0.20 && atk.impact_time < atk.duration,
                "{pkg_name}/{}: bad parry window {:.2}..{:.2} (dur={:.2})",
                atk.clip_name, atk.parry_start, atk.impact_time, atk.duration
            );
            let seq = aset.find_sequence(&atk.clip_name).unwrap();
            let raw_ps = seq.notifies.iter().find_map(|n| match &n.kind {
                ib_web::ue3::anim::AnimNotifyKind::Script(s) if s.eq_ignore_ascii_case("ParryStart") => Some(n.time),
                _ => None,
            }).unwrap_or(atk.parry_start);
            ib_web::ue3::anim::evaluate_pose(&part.mesh.bones, &aset, seq, raw_ps, false, &mut globals);
            let p0_r = ib_web::scene::bone_world_pos_gl(&part, &globals, model, "weapon_r")
                .map(|w| ib_web::scene::project_world_to_screen(vp, w))
                .unwrap();
            let p0_l = ib_web::scene::bone_world_pos_gl(&part, &globals, model, "weapon_l")
                .map(|w| ib_web::scene::project_world_to_screen(vp, w))
                .unwrap();
            ib_web::ue3::anim::evaluate_pose(&part.mesh.bones, &aset, seq, atk.impact_time, false, &mut globals);
            let p1_r = ib_web::scene::bone_world_pos_gl(&part, &globals, model, "weapon_r")
                .map(|w| ib_web::scene::project_world_to_screen(vp, w))
                .unwrap();
            let p1_l = ib_web::scene::bone_world_pos_gl(&part, &globals, model, "weapon_l")
                .map(|w| ib_web::scene::project_world_to_screen(vp, w))
                .unwrap();
            // Dual-wield bosses attack with either hand; SnS/2H bosses swing weapon_r
            let dr = (p1_r[0] - p0_r[0], p1_r[1] - p0_r[1]);
            let dl = (p1_l[0] - p0_l[0], p1_l[1] - p0_l[1]);
            let is_dual = pkg_name.contains("2Sword");
            let (du, dv) = if is_dual && dl.0 * dl.0 + dl.1 * dl.1 > dr.0 * dr.0 + dr.1 * dr.1 {
                dl
            } else {
                dr
            };
            println!(
                "  {pkg_name} {:20} {:?} win={:.2}..{:.2} motion=({:+.2},{:+.2}) -> {}",
                atk.clip_name, atk.kind, atk.parry_start, atk.impact_time, du, dv, atk.kind.hint()
            );
            // Verify counter-swipe opposes the primary weapon motion on first clip of each directional kind!
            match atk.kind {
                ib_web::combat::AttackKind::SwingRightToLeft if atk.clip_name == "Attack_Small_Left" => {
                    assert!(du < -0.05, "{pkg_name}/{}: expected right->left motion (du<0), got {du:+.3}", atk.clip_name);
                }
                ib_web::combat::AttackKind::SwingLeftToRight if atk.clip_name == "Attack_Small_Right" => {
                    assert!(du > 0.04, "{pkg_name}/{}: expected left->right motion (du>0), got {du:+.3}", atk.clip_name);
                }
                ib_web::combat::AttackKind::OverheadSlam => {
                    assert!(dv > 0.15, "{pkg_name}/{}: expected downward motion (dv>0), got {dv:+.3}", atk.clip_name);
                }
                ib_web::combat::AttackKind::RisingSlash => {
                    assert!(dv < -0.05, "{pkg_name}/{}: expected upward motion (dv<0), got {dv:+.3}", atk.clip_name);
                }
                _ => {}
            }
        }
    }
}
