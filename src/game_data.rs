use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    Sword,
    Shield,
    Armor,
    Helmet,
    Ring,
}

impl ItemKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sword => "sword",
            Self::Shield => "shield",
            Self::Armor => "armor",
            Self::Helmet => "helmet",
            Self::Ring => "ring",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementKind {
    None,
    Fire,
    Ice,
    Shock,
    Poison,
    Light,
    Dark,
    Water,
}

impl ElementKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Fire => "Fire",
            Self::Ice => "Ice",
            Self::Shock => "Shock",
            Self::Poison => "Poison",
            Self::Light => "Light",
            Self::Dark => "Dark",
            Self::Water => "Water",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpellKind {
    Fireball,
    Freeze,
    Shock,
    Poison,
    Heal,
    ShieldRestore,
}

impl SpellKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fireball => "Fireball",
            Self::Freeze => "Blizzard",
            Self::Shock => "Lightning",
            Self::Poison => "Venom",
            Self::Heal => "Heal",
            Self::ShieldRestore => "Aegis",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EquipmentItem {
    pub id: String,
    pub name: String,
    pub kind: ItemKind,
    pub package_name: String,
    pub mesh_name: String,
    pub icon_tex: String,
    pub icon_uv: [u32; 4],
    pub cost: u32,
    pub xp_to_master: u32,
    pub damage: i32,
    pub shield: i32,
    pub health: i32,
    pub magic: i32,
    pub element: ElementKind,
    pub spell: Option<SpellKind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BossArchetype {
    SixFootSnS,
    TenFootSnS,
    TenFootDual,
    FifteenFoot2H,
}

impl BossArchetype {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SixFootSnS => "6ft_SnS",
            Self::TenFootSnS => "10ft_SnS",
            Self::TenFootDual => "10ft_2Sword",
            Self::FifteenFoot2H => "15ft_2H",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BossDef {
    pub id: String,
    pub name: String,
    pub package_name: String,
    pub archetype: BossArchetype,
    pub weapon_package: Option<String>,
    pub shield_package: Option<String>,
    pub base_hp: f32,
    pub base_damage: f32,
    pub anim_speed: f32,
    pub hp_pct: f32,
    pub dmg_pct: f32,
    pub spd_pct: f32,
    pub shield_damage: f32,
    pub scale: f32,
    pub music_track: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArenaDef {
    pub id: String,
    pub name: String,
    pub package_name: String,
    pub music_track: String,
}

#[derive(Debug, Clone)]
pub struct GameCatalog {
    pub items: Vec<EquipmentItem>,
    pub bosses: Vec<BossDef>,
    pub arenas: Vec<ArenaDef>,
}

impl GameCatalog {
    pub fn find_item(&self, id: &str) -> Option<&EquipmentItem> {
        self.items.iter().find(|i| i.id == id)
    }

    pub fn find_boss(&self, id: &str) -> Option<&BossDef> {
        self.bosses.iter().find(|b| b.id == id)
    }

    pub fn find_arena(&self, id: &str) -> Option<&ArenaDef> {
        self.arenas.iter().find(|a| a.id == id)
    }

    pub fn fallback() -> Self {
        Self {
            items: vec![
                EquipmentItem {
                    id: "Sword_1".into(),
                    name: "Steel Sword".into(),
                    kind: ItemKind::Sword,
                    package_name: "B_Wp_Starter_Sword_SF.xxx".into(),
                    mesh_name: "StarterSword".into(),
                    icon_tex: "NewSwords_01".into(),
                    icon_uv: [0, 0, 512, 128],
                    cost: 0,
                    xp_to_master: 540,
                    damage: 12,
                    shield: 0,
                    health: 0,
                    magic: 0,
                    element: ElementKind::None,
                    spell: None,
                },
                EquipmentItem {
                    id: "Shield_1".into(),
                    name: "Iron Shield".into(),
                    kind: ItemKind::Shield,
                    package_name: "B_Wp_Starter_Shield_SF.xxx".into(),
                    mesh_name: "Starter_Shield".into(),
                    icon_tex: "T_Shield_Hero00".into(),
                    icon_uv: [0, 0, 256, 256],
                    cost: 0,
                    xp_to_master: 600,
                    damage: 0,
                    shield: 9,
                    health: 0,
                    magic: 0,
                    element: ElementKind::None,
                    spell: None,
                },
                EquipmentItem {
                    id: "Armor_1".into(),
                    name: "Plate Armor".into(),
                    kind: ItemKind::Armor,
                    package_name: "B_Wp_HeroArmor_03b_SF.xxx".into(),
                    mesh_name: "Player_Armor_3b".into(),
                    icon_tex: "NewArmor_01".into(),
                    icon_uv: [0, 0, 256, 256],
                    cost: 0,
                    xp_to_master: 1200,
                    damage: 0,
                    shield: 0,
                    health: 6,
                    magic: 0,
                    element: ElementKind::None,
                    spell: None,
                },
                EquipmentItem {
                    id: "Helmet_1".into(),
                    name: "Iron Helm".into(),
                    kind: ItemKind::Helmet,
                    package_name: "B_Wp_HeroHelmet_03b_SF.xxx".into(),
                    mesh_name: "Player_Helmet_3b".into(),
                    icon_tex: "T_Helmet_Hero00".into(),
                    icon_uv: [0, 0, 256, 256],
                    cost: 0,
                    xp_to_master: 180,
                    damage: 0,
                    shield: 0,
                    health: 2,
                    magic: 0,
                    element: ElementKind::None,
                    spell: None,
                },
                EquipmentItem {
                    id: "Magic_1".into(),
                    name: "Bronze Band".into(),
                    kind: ItemKind::Ring,
                    package_name: String::new(),
                    mesh_name: String::new(),
                    icon_tex: "T_Ring_BronzeRingRusty".into(),
                    icon_uv: [0, 0, 256, 256],
                    cost: 0,
                    xp_to_master: 940,
                    damage: 0,
                    shield: 0,
                    health: 0,
                    magic: 4,
                    element: ElementKind::None,
                    spell: Some(SpellKind::Heal),
                },
            ],
            bosses: vec![
                BossDef {
                    id: "6ft_SnS_IronGuard".into(),
                    name: "Iron Guard".into(),
                    package_name: "BOSS_6ft_SnS_IronGuard_SF.xxx".into(),
                    archetype: BossArchetype::SixFootSnS,
                    weapon_package: None,
                    shield_package: None,
                    base_hp: 180.0,
                    base_damage: 10.0,
                    anim_speed: 0.85,
                    hp_pct: 0.0,
                    dmg_pct: 0.0,
                    spd_pct: 0.0,
                    shield_damage: 1.0,
                    scale: 1.15,
                    music_track: "Boss1A.mp3".into(),
                },
                BossDef {
                    id: "15ft_2H_Warden".into(),
                    name: "The Warden".into(),
                    package_name: "BOSS_15ft_2H_Warden_SF.xxx".into(),
                    archetype: BossArchetype::FifteenFoot2H,
                    weapon_package: None,
                    shield_package: None,
                    base_hp: 360.0,
                    base_damage: 24.0,
                    anim_speed: 0.82,
                    hp_pct: 0.10,
                    dmg_pct: -0.05,
                    spd_pct: -0.025,
                    shield_damage: 2.0,
                    scale: 1.0,
                    music_track: "Boss2A.mp3".into(),
                },
                BossDef {
                    id: "6ft_SnS_DarkLord".into(),
                    name: "The God King".into(),
                    package_name: "BOSS_6ft_SnS_DarkLord_SF.xxx".into(),
                    archetype: BossArchetype::SixFootSnS,
                    weapon_package: None,
                    shield_package: None,
                    base_hp: 1400.0,
                    base_damage: 75.0,
                    anim_speed: 1.20,
                    hp_pct: 0.0,
                    dmg_pct: 0.0,
                    spd_pct: 0.0,
                    shield_damage: 5.0,
                    scale: 1.15,
                    music_track: "Boss4A.mp3".into(),
                },
            ],
            arenas: vec![ArenaDef {
                id: "CastleArena".into(),
                name: "Castle Arena".into(),
                package_name: "CastleArena.xxx".into(),
                music_track: "Boss1A.mp3".into(),
            }],
        }
    }
}

fn decode_text(bytes: &[u8]) -> String {
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        let units = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]));
        char::decode_utf16(units)
            .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect()
    } else if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF {
        let units = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]));
        char::decode_utf16(units)
            .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect()
    } else {
        let slice = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
        match std::str::from_utf8(slice) {
            Ok(s) => s.to_owned(),
            Err(_) => slice.iter().map(|&b| char::from(b)).collect(),
        }
    }
}

fn parse_ini_sections(text: &str) -> Vec<(String, Vec<(String, String)>)> {
    let mut sections: Vec<(String, Vec<(String, String)>)> = Vec::new();
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with("//") {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let hdr = line[1..line.len() - 1].trim().to_owned();
            sections.push((hdr, Vec::new()));
        } else if let Some((k, v)) = line.split_once('=') {
            if let Some((_, kvs)) = sections.last_mut() {
                kvs.push((k.trim().to_owned(), v.trim().to_owned()));
            }
        }
    }
    sections
}

fn resolve_pkg_name(base: &str, available_lower: &BTreeMap<String, String>) -> String {
    if base.is_empty() {
        return String::new();
    }
    let sf = format!("{base}_sf.xxx").to_ascii_lowercase();
    if let Some(real) = available_lower.get(&sf) {
        return real.clone();
    }
    let plain = format!("{base}.xxx").to_ascii_lowercase();
    if let Some(real) = available_lower.get(&plain) {
        return real.clone();
    }
    format!("{base}_SF.xxx")
}

fn parse_spell(s: &str) -> Option<SpellKind> {
    let l = s.to_ascii_lowercase();
    if l.contains("fire") {
        Some(SpellKind::Fireball)
    } else if l.contains("ice") || l.contains("freeze") || l.contains("blizz") {
        Some(SpellKind::Freeze)
    } else if l.contains("elec") || l.contains("shock") || l.contains("light") {
        Some(SpellKind::Shock)
    } else if l.contains("poison") || l.contains("venom") {
        Some(SpellKind::Poison)
    } else if l.contains("shield") {
        Some(SpellKind::ShieldRestore)
    } else if l.contains("heal") {
        Some(SpellKind::Heal)
    } else {
        None
    }
}

pub fn parse_game_catalog(
    sword_items_ini: &[u8],
    sword_boss_items_ini: &[u8],
    sword_game_int: &[u8],
    available_xxx: &[String],
) -> GameCatalog {
    let mut avail_lower: BTreeMap<String, String> = BTreeMap::new();
    for path in available_xxx {
        let base = path.rsplit('/').next().unwrap_or(path).to_owned();
        avail_lower.insert(base.to_ascii_lowercase(), base);
    }

    // 1. Parse localized FriendlyName map from SwordGame.int
    let int_text = decode_text(sword_game_int);
    let mut friendly_names: BTreeMap<String, String> = BTreeMap::new();
    for (hdr, kvs) in parse_ini_sections(&int_text) {
        let id = hdr.split_whitespace().next().unwrap_or(&hdr).to_owned();
        for (k, v) in kvs {
            if k.eq_ignore_ascii_case("FriendlyName") && !v.is_empty() {
                friendly_names.insert(id.clone(), v.trim_matches('"').to_owned());
            }
        }
    }

    // 2. Parse SwordItems.ini
    let items_text = decode_text(sword_items_ini);
    let mut items = Vec::new();
    for (hdr, kvs) in parse_ini_sections(&items_text) {
        let id = hdr.split_whitespace().next().unwrap_or(&hdr).to_owned();
        let mut item_type = 0i32;
        let mut mesh_path = String::new();
        let mut icon_path = String::new();
        let mut icon_uv = [0u32, 0, 256, 256];
        let mut cost = 0u32;
        let mut xp = 500u32;
        let mut damage = 0i32;
        let mut shield = 0i32;
        let mut health = 0i32;
        let mut magic = 0i32;
        let mut element = ElementKind::None;
        let mut spell = None;

        for (k, v) in kvs {
            match k.as_str() {
                "ItemType" => item_type = v.parse().unwrap_or(0),
                "MeshPath" => mesh_path = v,
                "IconPath" => icon_path = v,
                "IconUV" => icon_uv = parse_icon_uv(&v),
                "Cost" => cost = v.parse().unwrap_or(0),
                "XP" => xp = v.parse().unwrap_or(500),
                "DamageBonus" => damage = v.parse().unwrap_or(0),
                "ShieldBonus" => shield = v.parse().unwrap_or(0),
                "HealthBonus" => health = v.parse().unwrap_or(0),
                "MagicBonus" => magic = v.parse().unwrap_or(0),
                "FireBonus" if v.parse::<i32>().unwrap_or(0) > 0 => element = ElementKind::Fire,
                "IceBonus" if v.parse::<i32>().unwrap_or(0) > 0 => element = ElementKind::Ice,
                "ElecBonus" if v.parse::<i32>().unwrap_or(0) > 0 => element = ElementKind::Shock,
                "PoisonBonus" if v.parse::<i32>().unwrap_or(0) > 0 => element = ElementKind::Poison,
                "LightBonus" if v.parse::<i32>().unwrap_or(0) > 0 => element = ElementKind::Light,
                "DarkBonus" if v.parse::<i32>().unwrap_or(0) > 0 => element = ElementKind::Dark,
                "WaterBonus" if v.parse::<i32>().unwrap_or(0) > 0 => element = ElementKind::Water,
                _ if k.starts_with("MagicSpells") && spell.is_none() => {
                    spell = parse_spell(&v);
                }
                _ => {}
            }
        }

        let kind = match item_type {
            1 => ItemKind::Sword,
            2 => ItemKind::Shield,
            3 => ItemKind::Armor,
            4 => ItemKind::Helmet,
            5 => ItemKind::Ring,
            _ => continue,
        };

        let pkg_stem = mesh_path.split('.').next().unwrap_or("");
        let mesh_name = mesh_path.rsplit('.').next().unwrap_or("").to_owned();
        let icon_tex = icon_path.rsplit('.').next().unwrap_or("").to_owned();
        let package_name = resolve_pkg_name(pkg_stem, &avail_lower);
        let name = friendly_names
            .get(&id)
            .cloned()
            .unwrap_or_else(|| id.replace('_', " "));

        items.push(EquipmentItem {
            id,
            name,
            kind,
            package_name,
            mesh_name,
            icon_tex,
            icon_uv,
            cost,
            xp_to_master: xp.max(100),
            damage,
            shield,
            health,
            magic,
            element,
            spell: if kind == ItemKind::Ring {
                spell.or(Some(SpellKind::Heal))
            } else {
                None
            },
        });
    }

    // 3. Parse boss bonus overrides from SwordBossItems.ini
    let boss_ini_text = decode_text(sword_boss_items_ini);
    let mut boss_dmg_bonus: BTreeMap<String, i32> = BTreeMap::new();
    let mut boss_spd_bonus: BTreeMap<String, i32> = BTreeMap::new();
    for (hdr, kvs) in parse_ini_sections(&boss_ini_text) {
        let id = hdr.split_whitespace().next().unwrap_or(&hdr).to_ascii_lowercase();
        for (k, v) in kvs {
            if k == "DamageBonus" {
                boss_dmg_bonus.insert(id.clone(), v.parse().unwrap_or(0));
            } else if k == "SpeedBonus" {
                boss_spd_bonus.insert(id.clone(), v.parse().unwrap_or(0));
            }
        }
    }

    // 4. Discover all BOSS_*_SF.xxx packages
    let mut bosses = Vec::new();
    for pkg in avail_lower.values() {
        if !pkg.starts_with("BOSS_") || !pkg.ends_with(".xxx") {
            continue;
        }
        let stem = pkg
            .strip_prefix("BOSS_")
            .unwrap_or(pkg)
            .trim_end_matches(".xxx")
            .trim_end_matches("_SF");
        let lower = stem.to_ascii_lowercase();

        let archetype = if lower.starts_with("15ft_") {
            BossArchetype::FifteenFoot2H
        } else if lower.contains("2sword") {
            BossArchetype::TenFootDual
        } else if lower.starts_with("10ft_") {
            BossArchetype::TenFootSnS
        } else {
            BossArchetype::SixFootSnS
        };

        let (base_hp, base_dmg, scale, music) = match archetype {
            BossArchetype::SixFootSnS => (180.0, 10.0, 1.15, "Boss1A.mp3"),
            BossArchetype::TenFootSnS => (240.0, 14.0, 1.05, "Boss2A.mp3"),
            BossArchetype::TenFootDual => (260.0, 16.0, 1.05, "Boss3A.mp3"),
            BossArchetype::FifteenFoot2H => (320.0, 20.0, 1.0, "Boss2A.mp3"),
        };

        let bonus_d = boss_dmg_bonus.get(&lower).copied().unwrap_or(0) as f32;
        let bonus_s = boss_spd_bonus.get(&lower).copied().unwrap_or(0) as f32;
        let is_god_king = lower.contains("darklord");

        // Authentic APK BossDiffPct_* and PlayerShieldBaseDamage extracted from BOSS_*_SF.xxx
        let (hp_pct, dmg_pct, spd_pct, shield_damage) = if is_god_king {
            (0.0, 0.0, 0.0, 5.0)
        } else if lower.contains("zero") {
            (0.125, 0.125, 0.10, 5.0)
        } else if lower.contains("mech") {
            (0.20, 0.10, 0.10, 2.0)
        } else if lower.contains("faun") {
            (0.15, 0.10, 0.10, 2.0)
        } else if lower.contains("ninja") {
            (0.10, 0.10, 0.10, 2.0)
        } else if lower.contains("blackknight") {
            (0.0, 0.10, -0.05, 1.0)
        } else if archetype == BossArchetype::FifteenFoot2H {
            (0.10, -0.05, -0.025, 2.0)
        } else {
            (0.0, 0.0, 0.0, 1.0)
        };

        // All 30 BOSS_*_SF.xxx SkeletalMeshes bake their signature weapons & shields directly onto b_MF_Weapon_R/L;
        // attaching external B_Wp_* packages duplicates a second sword/shield in the boss's hand.
        bosses.push(BossDef {
            id: stem.to_owned(),
            name: humanize_boss_name(stem),
            package_name: pkg.clone(),
            archetype,
            weapon_package: None,
            shield_package: None,
            base_hp: if is_god_king { 1400.0 } else { base_hp + bonus_d * 2.0 },
            base_damage: if is_god_king { 75.0 } else { base_dmg + bonus_d * 0.25 },
            anim_speed: if is_god_king { 1.20 } else { (0.85 + bonus_s * 0.04).clamp(0.78, 1.15) },
            hp_pct,
            dmg_pct,
            spd_pct,
            shield_damage,
            scale,
            music_track: if is_god_king {
                "Boss4A.mp3".into()
            } else {
                music.into()
            },
        });
    }

    // 5. Discover authentic playable UE3 arenas in canonical Citadel order
    const ARENA_SPECS: [(&str, &str, &str, &str); 7] = [
        ("CastleArena", "Castle Arena", "CastleArena.xxx", "Boss1A.mp3"),
        ("Birthright_Courtyard", "Outer Courtyard", "Birthright_Courtyard.xxx", "Boss1B.mp3"),
        ("Birthright_OuterWalls", "Citadel Battlements", "Birthright_OuterWalls.xxx", "Boss2A.mp3"),
        ("Birthright_GrandHall", "Grand Hall", "Birthright_GrandHall.xxx", "Boss2B.mp3"),
        ("Birthright_Dungeon", "Dark Dungeon", "Birthright_Dungeon.xxx", "Boss3A.mp3"),
        ("Birthright_Lab", "The Dark Lab", "Birthright_Lab.xxx", "Boss3B.mp3"),
        ("Birthright_ThroneRoom", "God King's Throne Room", "Birthright_ThroneRoom.xxx", "Boss4A.mp3"),
    ];
    let mut arenas = Vec::new();
    for (id, name, pkg_name, track) in ARENA_SPECS {
        if let Some(real) = avail_lower.get(&pkg_name.to_ascii_lowercase()) {
            arenas.push(ArenaDef {
                id: id.into(),
                name: name.into(),
                package_name: real.clone(),
                music_track: track.into(),
            });
        }
    }

    GameCatalog {
        items,
        bosses,
        arenas,
    }
}

fn parse_icon_uv(s: &str) -> [u32; 4] {
    let mut uv = [0u32, 0, 256, 256];
    let inner = s.trim().trim_start_matches('(').trim_end_matches(')');
    for part in inner.split(',') {
        if let Some((k, v)) = part.trim().split_once('=') {
            let val = v.trim().parse::<f32>().ok().map(|f| f.max(0.0).round() as u32);
            if let Some(n) = val {
                match k.trim() {
                    "U" => uv[0] = n,
                    "V" => uv[1] = n,
                    "UL" => uv[2] = n.max(1),
                    "VL" => uv[3] = n.max(1),
                    _ => {}
                }
            }
        }
    }
    uv
}

fn humanize_boss_name(stem: &str) -> String {
    let lower = stem.to_ascii_lowercase();
    if lower.contains("darklord") {
        return "The God King".into();
    }
    if lower.contains("faun") {
        return "Ealoseum".into();
    }
    if lower.contains("ninja") {
        return "Kuero".into();
    }
    if lower.contains("mech") {
        return "Zero Mech".into();
    }
    if lower.contains("zero") {
        return "The Dark Ancestor".into();
    }
    if lower.contains("ironguard") {
        return "Iron Guard".into();
    }
    if lower.contains("enemyknight") {
        return "Dark Knight".into();
    }
    if lower.contains("knightvar01") {
        return "Iron Sentinel".into();
    }
    if lower.contains("knightvar02") {
        return "Crimson Guard".into();
    }
    if lower.contains("knightvar03") {
        return "Obsidian Knight".into();
    }
    if lower.contains("blackknight") {
        return "Black Knight".into();
    }
    if lower.contains("statue") {
        return "Aegis Statue".into();
    }
    if lower.contains("warden") {
        return "The Warden".into();
    }
    if lower.contains("rookbane") {
        return "Rookbane".into();
    }
    if lower.contains("golemgold") {
        return "Gilded Golem".into();
    }
    if lower.contains("ek_fire") {
        return "Pyre Knight".into();
    }
    if lower.contains("ek_ice") {
        return "Frost Knight".into();
    }
    if lower.contains("ek_electro") {
        return "Storm Knight".into();
    }
    if lower.contains("ek_poison") {
        return "Blight Knight".into();
    }
    let tail = stem.rsplit('_').next().unwrap_or(stem);
    tail.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_catalog_utf16_crlf_items_bosses_and_arenas() {
        let items_ini = b"[Sword_1 SwordInventoryItem]\r\nItemType=1\r\nMeshPath=B_Wp_Starter_Sword.Mesh.StarterSword\r\nIconPath=B_ItemIcons.Materials.NewSwords_01\r\nIconUV=(U=0,V=128,UL=512,VL=128)\r\nXP=540\r\nDamageBonus=4\r\nCost=320\r\n\r\n[Shield_1 SwordInventoryItem]\r\nItemType=2\r\nMeshPath=B_Wp_Starter_Shield.Mesh.Starter_Shield\r\nXP=600\r\nShieldBonus=9\r\nCost=60\r\n\r\n[Armor_1 SwordInventoryItem]\r\nItemType=3\r\nMeshPath=B_Wp_HeroArmor_03b.Mesh.Player_Armor_3b\r\nHealthBonus=6\r\nCost=1900\r\n\r\n[Helmet_1 SwordInventoryItem]\r\nItemType=4\r\nMeshPath=B_Wp_HeroHelmet_03b.Mesh.Player_Helmet_3b\r\nHealthBonus=2\r\nCost=210\r\n\r\n[Magic_3 SwordInventoryItem]\r\nItemType=5\r\nXP=1600\r\nMagicBonus=3\r\nMagicSpells[0]=PoisonSpell\r\nCost=5990";
        let boss_ini = b"[15ft_2H_Warden SwordInventoryBossItem]\r\nDamageBonus=65\r\nSpeedBonus=2\r\n";

        // UTF-16LE with BOM for SwordGame.int
        let int_str = "[Sword_1 SwordInventoryItem]\r\nFriendlyName=Steel Sword\r\n[Magic_3 SwordInventoryItem]\r\nFriendlyName=Ring of Venom\r\n";
        let mut int_utf16 = vec![0xFFu8, 0xFE];
        for u in int_str.encode_utf16() {
            int_utf16.extend_from_slice(&u.to_le_bytes());
        }

        let avail = vec![
            "B_Wp_Starter_Sword_SF.xxx".into(),
            "B_Wp_Starter_Shield_SF.xxx".into(),
            "B_Wp_HeroArmor_03b_SF.xxx".into(),
            "B_Wp_HeroHelmet_03b_SF.xxx".into(),
            "BOSS_6ft_SnS_IronGuard_SF.xxx".into(),
            "BOSS_6ft_SnS_DarkLord_SF.xxx".into(),
            "BOSS_15ft_2H_Warden_SF.xxx".into(),
            "CastleArena.xxx".into(),
            "Birthright_ThroneRoom.xxx".into(),
        ];

        let cat = parse_game_catalog(items_ini, boss_ini, &int_utf16, &avail);
        assert_eq!(cat.items.len(), 5);
        assert_eq!(cat.items[0].name, "Steel Sword");
        assert_eq!(cat.items[0].package_name, "B_Wp_Starter_Sword_SF.xxx");
        assert_eq!(cat.items[0].icon_tex, "NewSwords_01");
        assert_eq!(cat.items[0].icon_uv, [0, 128, 512, 128]);
        assert_eq!(cat.items[0].damage, 4);
        assert_eq!(cat.items[4].name, "Ring of Venom");
        assert_eq!(cat.items[4].spell, Some(SpellKind::Poison));
        assert_eq!(cat.bosses.len(), 3);
        assert_eq!(cat.arenas.len(), 2);
    }
}
