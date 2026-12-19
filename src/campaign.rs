use std::collections::BTreeMap;

use crate::game_data::{BossArchetype, ElementKind, EquipmentItem, GameCatalog, ItemKind, SpellKind};
use crate::Error;

#[derive(Debug, Clone, PartialEq)]
pub struct PlayerCombatStats {
    pub level: u32,
    pub max_hp: f32,
    pub attack: f32,
    pub shield_max: f32,
    pub magic: f32,
    pub element: ElementKind,
    pub spell: SpellKind,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BossCombatStats {
    pub id: String,
    pub name: String,
    pub level: u32,
    pub max_hp: f32,
    pub damage: f32,
    pub shield_damage: f32,
    pub anim_speed: f32,
    pub scale: f32,
    pub archetype: BossArchetype,
    pub music_track: String,
}

pub const INFINITY_BLADE_ID: &str = "Sword_26";
pub const ENDING_GOD_KING: u8 = 1 << 0;
pub const ENDING_DARK_KNEEL: u8 = 1 << 1;
pub const ENDING_TRUE_VAULT: u8 = 1 << 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampaignRoute {
    Citadel,
    DeathlessVault,
}

impl CampaignRoute {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Citadel => "citadel",
            Self::DeathlessVault => "vault",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CitadelEncounter {
    pub index: usize,
    pub arena_id: String,
    pub boss_id: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RewardSummary {
    pub gold_gained: u32,
    pub xp_gained: u32,
    pub leveled_up: bool,
    pub bloodline_completed: bool,
    pub unlocked_infinity_blade: bool,
    pub true_ending_completed: bool,
    pub dark_ending_completed: bool,
    pub mastered_items: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct CampaignState {
    pub bloodline: u32,
    pub encounter_index: usize,
    pub route: CampaignRoute,
    pub vault_stage: usize,
    pub god_king_slain: bool,
    pub endings_mask: u8,
    pub level: u32,
    pub xp: u32,
    pub gold: u32,
    pub skill_points: u32,
    pub stat_hp: u32,
    pub stat_attack: u32,
    pub stat_shield: u32,
    pub stat_magic: u32,
    pub owned_items: Vec<String>,
    pub item_xp: BTreeMap<String, u32>,
    pub equipped_sword: String,
    pub equipped_shield: String,
    pub equipped_armor: String,
    pub equipped_helmet: String,
    pub equipped_ring: String,
}

fn first_item_of(catalog: &GameCatalog, kind: ItemKind, preferred: &str) -> String {
    if catalog.find_item(preferred).is_some() {
        return preferred.to_owned();
    }
    catalog
        .items
        .iter()
        .find(|i| i.kind == kind)
        .map(|i| i.id.clone())
        .unwrap_or_default()
}

impl CampaignState {
    pub fn new(catalog: &GameCatalog) -> Self {
        let sword = first_item_of(catalog, ItemKind::Sword, "Sword_1");
        let shield = first_item_of(catalog, ItemKind::Shield, "Shield_1");
        let armor = first_item_of(catalog, ItemKind::Armor, "Armor_1");
        let helmet = first_item_of(catalog, ItemKind::Helmet, "Helmet_1");
        let ring = first_item_of(catalog, ItemKind::Ring, "Magic_1");
        let mut owned = Vec::new();
        for id in [&sword, &shield, &armor, &helmet, &ring] {
            if !id.is_empty() && !owned.contains(id) {
                owned.push(id.clone());
            }
        }
        Self {
            bloodline: 1,
            encounter_index: 0,
            route: CampaignRoute::Citadel,
            vault_stage: 0,
            god_king_slain: false,
            endings_mask: 0,
            level: 1,
            xp: 0,
            gold: 100,
            skill_points: 0,
            stat_hp: 0,
            stat_attack: 0,
            stat_shield: 0,
            stat_magic: 0,
            owned_items: owned,
            item_xp: BTreeMap::new(),
            equipped_sword: sword,
            equipped_shield: shield,
            equipped_armor: armor,
            equipped_helmet: helmet,
            equipped_ring: ring,
        }
    }

    /// Authentic APK `NextLevelXPTargets` table from `SwordGame.xxx` (`PlayerPawn`).
    pub fn xp_for_next_level(&self) -> u32 {
        const TABLE: [u32; 16] = [
            350, 600, 750, 1000, 1300, 1600, 2000, 2400, 2800, 3200, 3600, 4000, 4500, 5000, 5500,
            5500,
        ];
        let idx = self.level.saturating_sub(1) as usize;
        TABLE.get(idx).copied().unwrap_or(5500)
    }

    pub fn vault_unlocked(&self) -> bool {
        self.god_king_slain || self.owned_items.iter().any(|id| id == INFINITY_BLADE_ID)
    }

    pub fn enter_deathless_vault(&mut self) -> Result<(), Error> {
        if !self.vault_unlocked() {
            return Err(Error::new(
                "defeat the God King or acquire The Infinity Blade to unlock the Secret Vault",
            ));
        }
        self.route = CampaignRoute::DeathlessVault;
        if self.vault_stage >= 4 {
            self.vault_stage = 0;
        }
        Ok(())
    }

    pub fn return_to_citadel_route(&mut self) {
        self.route = CampaignRoute::Citadel;
    }

    pub fn encounters(catalog: &GameCatalog) -> Vec<CitadelEncounter> {
        Self::encounters_for_bloodline(catalog, 1)
    }

    /// Generates the 6-stage Citadel climb for `bloodline`, rotating stages 1..5 across all 25 regular Titans!
    pub fn encounters_for_bloodline(catalog: &GameCatalog, bloodline: u32) -> Vec<CitadelEncounter> {
        let pick_arena = |pref: &str| -> String {
            catalog
                .find_arena(pref)
                .or_else(|| catalog.arenas.first())
                .map(|a| a.id.clone())
                .unwrap_or_else(|| "CastleArena".into())
        };
        let is_special = |id: &str| -> bool {
            let l = id.to_ascii_lowercase();
            l.contains("darklord")
                || l.contains("faun")
                || l.contains("ninja")
                || l.contains("mech")
                || l.contains("zero")
        };
        let find_id = |sub: &str| -> Option<String> {
            catalog
                .bosses
                .iter()
                .find(|b| b.id.to_ascii_lowercase().contains(sub))
                .map(|b| b.id.clone())
        };

        // Ordered pools for stages 1..5 so Bloodline 1 plays the classic iconic climb and Bloodlines 2+ rotate ALL 25 regular Titans!
        let stage_specs: [(&str, &str, &[&str], Option<BossArchetype>); 5] = [
            (
                "Gatehouse Duel",
                "CastleArena",
                &["ironguard", "fencer", "enemyknight", "knightvar01", "knightvar02", "knightvar03"],
                Some(BossArchetype::SixFootSnS),
            ),
            (
                "Outer Courtyard",
                "Birthright_Courtyard",
                &["antler", "mohawk", "ghoul", "rookbane", "ek_fire", "ek_ice"],
                Some(BossArchetype::TenFootSnS),
            ),
            (
                "Citadel Battlements",
                "Birthright_OuterWalls",
                &["blackknight", "jester", "thane", "roman", "statue", "ek_electro", "ek_poison"],
                Some(BossArchetype::TenFootDual),
            ),
            (
                "The Grand Hall",
                "Birthright_GrandHall",
                &["warden", "troll", "golem", "rancor", "golemgold", "executioner"],
                Some(BossArchetype::FifteenFoot2H),
            ),
            (
                "The Dark Dungeon",
                "Birthright_Dungeon",
                &["executioner", "rancor", "golemgold", "ek_poison", "ek_electro", "statue", "thane", "troll"],
                None,
            ),
        ];

        let bl_idx = bloodline.saturating_sub(1) as usize;
        let mut chosen: Vec<String> = Vec::with_capacity(6);
        let mut out = Vec::with_capacity(6);

        for (i, (title, arena, pref_keys, pref_arch)) in stage_specs.iter().enumerate() {
            let mut pool: Vec<String> = Vec::new();
            for key in *pref_keys {
                if let Some(id) = find_id(key) {
                    if !is_special(&id) && !pool.contains(&id) {
                        pool.push(id);
                    }
                }
            }
            if let Some(arch) = pref_arch {
                for b in &catalog.bosses {
                    if b.archetype == *arch && !is_special(&b.id) && !pool.contains(&b.id) {
                        pool.push(b.id.clone());
                    }
                }
            }
            if pool.is_empty() {
                for b in &catalog.bosses {
                    if !is_special(&b.id) && !pool.contains(&b.id) {
                        pool.push(b.id.clone());
                    }
                }
            }
            if pool.is_empty() {
                pool.push(
                    catalog
                        .bosses
                        .first()
                        .map(|b| b.id.clone())
                        .unwrap_or_else(|| "6ft_SnS_IronGuard".into()),
                );
            }

            // Pick deterministically by bloodline, avoiding duplicates within the same climb when possible
            let start = bl_idx % pool.len();
            let boss_id = (0..pool.len())
                .map(|off| &pool[(start + off) % pool.len()])
                .find(|cand| !chosen.contains(*cand))
                .unwrap_or(&pool[start])
                .clone();
            chosen.push(boss_id.clone());
            out.push(CitadelEncounter {
                index: i,
                arena_id: pick_arena(arena),
                boss_id,
                title: (*title).to_owned(),
            });
        }

        // Stage 6 is always The God King in his Throne Room!
        let gk_id = find_id("darklord").unwrap_or_else(|| {
            catalog
                .bosses
                .last()
                .map(|b| b.id.clone())
                .unwrap_or_else(|| "6ft_SnS_DarkLord".into())
        });
        out.push(CitadelEncounter {
            index: 5,
            arena_id: pick_arena("Birthright_ThroneRoom"),
            boss_id: gk_id,
            title: "Throne of the God King".into(),
        });
        out
    }

    /// The 4-stage Secret Underground Vault & Dark Lab finale (Deathless Kings DLC storyline).
    pub fn vault_encounters(catalog: &GameCatalog) -> Vec<CitadelEncounter> {
        let pick_arena = |pref: &str| -> String {
            catalog
                .find_arena(pref)
                .or_else(|| catalog.arenas.first())
                .map(|a| a.id.clone())
                .unwrap_or_else(|| "CastleArena".into())
        };
        let pick_boss = |sub: &str, fb: &str| -> String {
            catalog
                .bosses
                .iter()
                .find(|b| b.id.to_ascii_lowercase().contains(sub))
                .map(|b| b.id.clone())
                .or_else(|| catalog.bosses.last().map(|b| b.id.clone()))
                .unwrap_or_else(|| fb.to_owned())
        };
        let specs: [(&str, &str, &str, &str); 4] = [
            ("Vault of Kuero", "Birthright_Dungeon", "ninja", "10ft_2Sword_Ninja"),
            ("Vault of Ealoseum", "Birthright_Dungeon", "faun", "10ft_SnS_Faun"),
            ("Sanctum of Zero Mech", "Birthright_Dungeon", "mech", "10ft_SnS_Mech"),
            ("The Dark Lab", "Birthright_Lab", "zero", "6ft_SnS_Zero"),
        ];
        specs
            .iter()
            .enumerate()
            .map(|(i, (title, arena, sub, fb))| CitadelEncounter {
                index: i,
                arena_id: pick_arena(arena),
                boss_id: pick_boss(sub, fb),
                title: (*title).to_owned(),
            })
            .collect()
    }

    pub fn equipped_item<'a>(
        &self,
        catalog: &'a GameCatalog,
        kind: ItemKind,
    ) -> Option<&'a EquipmentItem> {
        let id = match kind {
            ItemKind::Sword => &self.equipped_sword,
            ItemKind::Shield => &self.equipped_shield,
            ItemKind::Armor => &self.equipped_armor,
            ItemKind::Helmet => &self.equipped_helmet,
            ItemKind::Ring => &self.equipped_ring,
        };
        catalog.find_item(id)
    }

    pub fn player_stats(&self, catalog: &GameCatalog) -> PlayerCombatStats {
        let sw = self.equipped_item(catalog, ItemKind::Sword);
        let sh = self.equipped_item(catalog, ItemKind::Shield);
        let ar = self.equipped_item(catalog, ItemKind::Armor);
        let hm = self.equipped_item(catalog, ItemKind::Helmet);
        let rg = self.equipped_item(catalog, ItemKind::Ring);

        let item_hp = [sw, sh, ar, hm, rg]
            .into_iter()
            .flatten()
            .map(|i| i.health.max(0) as f32)
            .sum::<f32>();
        let item_atk = [sw, sh, ar, hm, rg]
            .into_iter()
            .flatten()
            .map(|i| i.damage.max(0) as f32)
            .sum::<f32>();
        let item_shd = [sw, sh, ar, hm, rg]
            .into_iter()
            .flatten()
            .map(|i| i.shield.max(0) as f32)
            .sum::<f32>();
        let item_mag = [sw, sh, ar, hm, rg]
            .into_iter()
            .flatten()
            .map(|i| i.magic.max(0) as f32)
            .sum::<f32>();

        PlayerCombatStats {
            level: self.level,
            // Authentic APK-scaled player vitals: starter Lv.1 ~300 HP, 10 ATK, 10 Shield blocks, 60s->10s Magic
            max_hp: 100.0
                + (self.level.saturating_sub(1) as f32) * 12.0
                + (self.stat_hp as f32) * 25.0
                + item_hp * 25.0,
            attack: 4.0 + (self.stat_attack as f32) * 2.0 + item_atk * 1.5,
            shield_max: (1.0 + (self.stat_shield as f32) + item_shd).max(4.0),
            magic: 10.0 + (self.stat_magic as f32) * 2.0 + item_mag * 2.0,
            element: sw.map(|i| i.element).unwrap_or(ElementKind::None),
            spell: rg.and_then(|i| i.spell).unwrap_or(SpellKind::Heal),
        }
    }

    pub fn boss_stats_for(
        &self,
        catalog: &GameCatalog,
        boss_id: &str,
        tier: usize,
    ) -> BossCombatStats {
        let def = catalog
            .find_boss(boss_id)
            .or_else(|| catalog.bosses.first())
            .cloned()
            .unwrap_or_else(|| GameCatalog::fallback().bosses.remove(0));

        let lower = def.id.to_ascii_lowercase();
        let is_god_king = lower.contains("darklord");
        let bl = self.bloodline.max(1);

        // Authentic APK BossLevelData interpolation (SwordGame.xxx + BOSS_*_SF.xxx):
        // - God King: Lv.50 in BL1 (+50 per Bloodline); LD = (50: 1400/75), (100: 3200/150), (150: 5200/300), speed 1.20x
        // - Vault Deathless Kings: Kuero Lv.50, Ealoseum Lv.100, Zero Mech Lv.150, Dark Ancestor Lv.175 (+50 per extra BL clear)
        // - Regular Citadel Titans: BL1 Lv.1, 3, 5, 8, 12 (+5 levels per Bloodline); LD = (1: 180/10), (20: 600/60), (100: 4000/400)
        let (level, raw_hp, raw_dmg, raw_spd) = if is_god_king {
            let lv = bl.saturating_mul(50);
            let (hp, dmg) = interp_god_king_level_data(lv as f32);
            (lv, hp, dmg, 1.20_f32)
        } else if lower.contains("ninja") && tier >= 6 {
            let lv = 50u32.saturating_add(bl.saturating_sub(1).saturating_mul(25));
            let (hp, dmg, spd) = interp_boss_level_data(lv as f32);
            (lv, hp, dmg, spd)
        } else if lower.contains("faun") && tier >= 6 {
            let lv = 100u32.saturating_add(bl.saturating_sub(1).saturating_mul(25));
            let (hp, dmg, spd) = interp_boss_level_data(lv as f32);
            (lv, hp, dmg, spd)
        } else if lower.contains("mech") && tier >= 6 {
            let lv = 150u32.saturating_add(bl.saturating_sub(1).saturating_mul(25));
            let (hp, dmg, spd) = interp_boss_level_data(lv as f32);
            (lv, hp, dmg, spd)
        } else if lower.contains("zero") && tier >= 6 {
            let lv = 175u32.saturating_add(bl.saturating_sub(1).saturating_mul(25));
            let (hp, dmg, spd) = interp_boss_level_data(lv as f32);
            (lv, hp, dmg, spd)
        } else {
            const STAGE_OFFSETS: [u32; 6] = [1, 3, 5, 8, 12, 16];
            let stage_off = STAGE_OFFSETS.get(tier).copied().unwrap_or((tier as u32) * 3 + 1);
            let lv = bl.saturating_sub(1).saturating_mul(5).saturating_add(stage_off).max(1);
            let (hp, dmg, spd) = interp_boss_level_data(lv as f32);
            (lv, hp, dmg, spd)
        };

        let hp = (raw_hp * (1.0 + def.hp_pct)).max(120.0).round();
        let damage = (raw_dmg * (1.0 + def.dmg_pct)).max(8.0).round();
        let anim_speed = (raw_spd * (1.0 + def.spd_pct)).clamp(0.80, 1.24);
        // Authentic APK ShieldDamageLevelScale=25, ShieldDamageMax=5 + per-boss PlayerShieldBaseDamage
        let shield_damage = (def.shield_damage + ((level / 25) as f32)).clamp(1.0, 5.0);

        BossCombatStats {
            id: def.id,
            name: def.name,
            level,
            max_hp: hp,
            damage,
            shield_damage,
            anim_speed,
            scale: def.scale,
            archetype: def.archetype,
            music_track: def.music_track,
        }
    }

    pub fn current_encounter(&self, catalog: &GameCatalog) -> (CitadelEncounter, BossCombatStats) {
        let (all, idx, tier_bias) = match self.route {
            CampaignRoute::DeathlessVault => (Self::vault_encounters(catalog), self.vault_stage, 6usize),
            CampaignRoute::Citadel => (
                Self::encounters_for_bloodline(catalog, self.bloodline),
                self.encounter_index,
                0usize,
            ),
        };
        let enc = all
            .get(idx % all.len().max(1))
            .cloned()
            .unwrap_or(CitadelEncounter {
                index: 0,
                arena_id: "CastleArena".into(),
                boss_id: "6ft_SnS_IronGuard".into(),
                title: "Gatehouse Duel".into(),
            });
        let stats = self.boss_stats_for(catalog, &enc.boss_id, enc.index + tier_bias);
        (enc, stats)
    }

    pub fn choose_kneel_ending(&mut self) -> RewardSummary {
        let gold_gained = 900u32.saturating_add(self.bloodline.saturating_mul(250));
        let xp_gained = 400u32.saturating_add(self.bloodline.saturating_mul(80));
        self.gold = self.gold.saturating_add(gold_gained);
        self.xp = self.xp.saturating_add(xp_gained);
        let mut leveled_up = false;
        while self.level < 999 && self.xp >= self.xp_for_next_level() {
            let need = self.xp_for_next_level();
            self.xp -= need;
            self.level = self.level.saturating_add(1);
            self.skill_points = self.skill_points.saturating_add(2);
            leveled_up = true;
        }
        self.endings_mask |= ENDING_DARK_KNEEL;
        self.route = CampaignRoute::Citadel;
        self.encounter_index = 0;
        self.vault_stage = 0;
        self.bloodline = self.bloodline.saturating_add(1).min(999);
        RewardSummary {
            gold_gained,
            xp_gained,
            leveled_up,
            bloodline_completed: true,
            unlocked_infinity_blade: false,
            true_ending_completed: false,
            dark_ending_completed: true,
            mastered_items: Vec::new(),
        }
    }

    pub fn record_victory(
        &mut self,
        catalog: &GameCatalog,
        boss_level: u32,
        advance_citadel: bool,
    ) -> RewardSummary {
        // Authentic APK BossLevelData Gold & XP scaling (Lv.1: ~180G/200XP -> Lv.20: ~3200G/1000XP -> Lv.50+: ~8500G/4000+XP)
        let (base_gold, base_xp) = interp_boss_rewards(boss_level as f32);
        let mut gold_gained = base_gold.saturating_add(self.bloodline.saturating_mul(120));
        let mut xp_gained = base_xp;

        let mut bloodline_completed = false;
        let mut unlocked_infinity_blade = false;
        let mut true_ending_completed = false;

        if advance_citadel {
            match self.route {
                CampaignRoute::DeathlessVault => {
                    let total = Self::vault_encounters(catalog).len().max(1);
                    if self.vault_stage.saturating_add(1) >= total {
                        self.endings_mask |= ENDING_TRUE_VAULT;
                        self.vault_stage = 0;
                        self.route = CampaignRoute::Citadel;
                        self.encounter_index = 0;
                        self.bloodline = self.bloodline.saturating_add(1).min(999);
                        self.skill_points = self.skill_points.saturating_add(2);
                        gold_gained = gold_gained.saturating_add(1800);
                        xp_gained = xp_gained.saturating_add(600);
                        bloodline_completed = true;
                        true_ending_completed = true;
                    } else {
                        self.vault_stage = self.vault_stage.saturating_add(1);
                    }
                }
                CampaignRoute::Citadel => {
                    let total = Self::encounters_for_bloodline(catalog, self.bloodline).len().max(1);
                    if self.encounter_index.saturating_add(1) >= total {
                        self.god_king_slain = true;
                        self.endings_mask |= ENDING_GOD_KING;
                        if catalog.find_item(INFINITY_BLADE_ID).is_some()
                            && !self.owned_items.iter().any(|id| id == INFINITY_BLADE_ID)
                        {
                            self.owned_items.push(INFINITY_BLADE_ID.to_owned());
                            unlocked_infinity_blade = true;
                        }
                        self.bloodline = self.bloodline.saturating_add(1).min(999);
                        self.encounter_index = 0;
                        bloodline_completed = true;
                    } else {
                        self.encounter_index = self.encounter_index.saturating_add(1);
                    }
                }
            }
        }

        self.gold = self.gold.saturating_add(gold_gained);
        self.xp = self.xp.saturating_add(xp_gained);

        let mut leveled_up = false;
        while self.level < 999 && self.xp >= self.xp_for_next_level() {
            let need = self.xp_for_next_level();
            self.xp -= need;
            self.level = self.level.saturating_add(1);
            self.skill_points = self.skill_points.saturating_add(2);
            leveled_up = true;
        }

        // Award mastery XP to all equipped items; mastering grants +1 bonus skill point!
        let mut mastered_items = Vec::new();
        let equipped_ids = [
            self.equipped_sword.clone(),
            self.equipped_shield.clone(),
            self.equipped_armor.clone(),
            self.equipped_helmet.clone(),
            self.equipped_ring.clone(),
        ];
        for id in equipped_ids {
            if let Some(item) = catalog.find_item(&id) {
                let entry = self.item_xp.entry(id.clone()).or_insert(0);
                let was_mastered = *entry >= item.xp_to_master;
                *entry = (*entry).saturating_add(xp_gained).min(item.xp_to_master);
                if !was_mastered && *entry >= item.xp_to_master {
                    self.skill_points = self.skill_points.saturating_add(1);
                    mastered_items.push(item.name.clone());
                }
            }
        }

        RewardSummary {
            gold_gained,
            xp_gained,
            leveled_up,
            bloodline_completed,
            unlocked_infinity_blade,
            true_ending_completed,
            dark_ending_completed: false,
            mastered_items,
        }
    }

    pub fn record_defeat(&mut self, in_citadel: bool) {
        if in_citadel {
            self.bloodline = self.bloodline.saturating_add(1).min(999);
            self.encounter_index = 0;
            self.vault_stage = 0;
            self.route = CampaignRoute::Citadel;
        }
    }

    pub fn buy_item(&mut self, catalog: &GameCatalog, item_id: &str) -> Result<(), Error> {
        let item = catalog
            .find_item(item_id)
            .ok_or_else(|| Error::new(format!("unknown item '{item_id}'")))?;
        if self.owned_items.iter().any(|id| id == item_id) {
            return Err(Error::new("item already owned"));
        }
        if self.gold < item.cost {
            return Err(Error::new(format!(
                "need {} gold (have {})",
                item.cost, self.gold
            )));
        }
        self.gold -= item.cost;
        self.owned_items.push(item.id.clone());
        Ok(())
    }

    pub fn equip_item(&mut self, catalog: &GameCatalog, item_id: &str) -> Result<(), Error> {
        let item = catalog
            .find_item(item_id)
            .ok_or_else(|| Error::new(format!("unknown item '{item_id}'")))?;
        if !self.owned_items.iter().any(|id| id == item_id) {
            return Err(Error::new("item not owned"));
        }
        match item.kind {
            ItemKind::Sword => self.equipped_sword = item.id.clone(),
            ItemKind::Shield => self.equipped_shield = item.id.clone(),
            ItemKind::Armor => self.equipped_armor = item.id.clone(),
            ItemKind::Helmet => self.equipped_helmet = item.id.clone(),
            ItemKind::Ring => self.equipped_ring = item.id.clone(),
        }
        Ok(())
    }

    pub fn spend_skill_point(&mut self, stat: &str) -> Result<(), Error> {
        if self.skill_points == 0 {
            return Err(Error::new("no skill points available"));
        }
        match stat {
            "hp" | "health" => self.stat_hp = self.stat_hp.saturating_add(1),
            "attack" | "atk" => self.stat_attack = self.stat_attack.saturating_add(1),
            "shield" | "shd" => self.stat_shield = self.stat_shield.saturating_add(1),
            "magic" | "mag" => self.stat_magic = self.stat_magic.saturating_add(1),
            _ => return Err(Error::new(format!("unknown stat '{stat}'"))),
        }
        self.skill_points -= 1;
        Ok(())
    }

    // ponytail: compact line-delimited save format avoids a JSON parser dependency.
    pub fn to_save_str(&self) -> String {
        let mut out = format!(
            "v=1\nbl={}\nenc={}\nroute={}\nvstage={}\ngk={}\nendings={}\nlvl={}\nxp={}\ngold={}\nsp={}\nhp={}\natk={}\nshd={}\nmag={}\nsw={}\nsh={}\nar={}\nhm={}\nrg={}\nowned={}\n",
            self.bloodline,
            self.encounter_index,
            self.route.as_str(),
            self.vault_stage,
            u8::from(self.god_king_slain),
            self.endings_mask,
            self.level,
            self.xp,
            self.gold,
            self.skill_points,
            self.stat_hp,
            self.stat_attack,
            self.stat_shield,
            self.stat_magic,
            self.equipped_sword,
            self.equipped_shield,
            self.equipped_armor,
            self.equipped_helmet,
            self.equipped_ring,
            self.owned_items.join(","),
        );
        for (k, v) in &self.item_xp {
            out.push_str(&format!("ixp={k}:{v}\n"));
        }
        out
    }

    pub fn from_save_str(data: &str, catalog: &GameCatalog) -> Self {
        let mut st = Self::new(catalog);
        let mut saw_v1 = false;
        let mut parsed_owned = Vec::new();
        let mut req_sw: Option<String> = None;
        let mut req_sh: Option<String> = None;
        let mut req_ar: Option<String> = None;
        let mut req_hm: Option<String> = None;
        let mut req_rg: Option<String> = None;
        let max_enc = Self::encounters(catalog).len().saturating_sub(1);
        let max_vault = Self::vault_encounters(catalog).len().saturating_sub(1);
        let mut want_vault = false;

        for line in data.lines() {
            let Some((k, v)) = line.trim().split_once('=') else {
                continue;
            };
            match k {
                "v" if v == "1" => saw_v1 = true,
                "bl" => if let Ok(n) = v.parse::<u32>() { st.bloodline = n.clamp(1, 999); },
                "enc" => if let Ok(n) = v.parse::<usize>() { st.encounter_index = n.min(max_enc); },
                "route" => want_vault = v == "vault",
                "vstage" => if let Ok(n) = v.parse::<usize>() { st.vault_stage = n.min(max_vault); },
                "gk" => st.god_king_slain = v == "1" || v == "true",
                "endings" => if let Ok(n) = v.parse::<u8>() { st.endings_mask = n & 0x07; },
                "lvl" => if let Ok(n) = v.parse::<u32>() { st.level = n.clamp(1, 999); },
                "xp" => if let Ok(n) = v.parse::<u32>() { st.xp = n.min(10_000_000); },
                "gold" => if let Ok(n) = v.parse::<u32>() { st.gold = n.min(100_000_000); },
                "sp" => if let Ok(n) = v.parse::<u32>() { st.skill_points = n.min(9999); },
                "hp" => if let Ok(n) = v.parse::<u32>() { st.stat_hp = n.min(999); },
                "atk" => if let Ok(n) = v.parse::<u32>() { st.stat_attack = n.min(999); },
                "shd" => if let Ok(n) = v.parse::<u32>() { st.stat_shield = n.min(999); },
                "mag" => if let Ok(n) = v.parse::<u32>() { st.stat_magic = n.min(999); },
                "sw" => req_sw = Some(v.to_owned()),
                "sh" => req_sh = Some(v.to_owned()),
                "ar" => req_ar = Some(v.to_owned()),
                "hm" => req_hm = Some(v.to_owned()),
                "rg" => req_rg = Some(v.to_owned()),
                "owned" => {
                    for id in v.split(',').filter(|s| !s.is_empty()) {
                        if catalog.find_item(id).is_some() && !parsed_owned.iter().any(|x| x == id) {
                            parsed_owned.push(id.to_owned());
                        }
                    }
                }
                "ixp" => {
                    if let Some((id, xp_s)) = v.split_once(':') {
                        if let Ok(xp_v) = xp_s.parse::<u32>() {
                            st.item_xp.insert(id.to_owned(), xp_v);
                        }
                    }
                }
                _ => {}
            }
        }
        if !saw_v1 {
            return Self::new(catalog);
        }
        for id in parsed_owned {
            if !st.owned_items.contains(&id) {
                st.owned_items.push(id);
            }
        }
        // Only apply equipped slots that match the slot's ItemKind AND are owned.
        let valid_for = |opt: Option<String>, kind: ItemKind| -> Option<String> {
            let id = opt?;
            let item = catalog.find_item(&id)?;
            if item.kind == kind && st.owned_items.contains(&id) {
                Some(id)
            } else {
                None
            }
        };
        if let Some(id) = valid_for(req_sw, ItemKind::Sword) { st.equipped_sword = id; }
        if let Some(id) = valid_for(req_sh, ItemKind::Shield) { st.equipped_shield = id; }
        if let Some(id) = valid_for(req_ar, ItemKind::Armor) { st.equipped_armor = id; }
        if let Some(id) = valid_for(req_hm, ItemKind::Helmet) { st.equipped_helmet = id; }
        if let Some(id) = valid_for(req_rg, ItemKind::Ring) { st.equipped_ring = id; }
        if want_vault && st.vault_unlocked() {
            st.route = CampaignRoute::DeathlessVault;
        }
        st
    }
}

/// Interpolates regular Titan stats from authentic APK `BossLevelData` keyframes:
/// Lv.1 (180 HP, 10 DMG, 0.85x) -> Lv.20 (600 HP, 60 DMG, 0.90x) -> Lv.100 (4000 HP, 400 DMG, 1.10x).
fn interp_boss_level_data(level: f32) -> (f32, f32, f32) {
    let lv = level.max(1.0);
    if lv <= 20.0 {
        let t = (lv - 1.0) / 19.0;
        (
            180.0 + t * (600.0 - 180.0),
            10.0 + t * (60.0 - 10.0),
            0.85 + t * (0.90 - 0.85),
        )
    } else if lv <= 100.0 {
        let t = (lv - 20.0) / 80.0;
        (
            600.0 + t * (4000.0 - 600.0),
            60.0 + t * (400.0 - 60.0),
            0.90 + t * (1.10 - 0.90),
        )
    } else {
        let extra = lv - 100.0;
        (
            4000.0 + extra * 42.5,
            400.0 + extra * 4.25,
            (1.10 + extra * 0.0012).min(1.22),
        )
    }
}

/// Interpolates God King stats from authentic APK `BOSS_6ft_SnS_DarkLord` `BossLevelData`:
/// Lv.50 (1400 HP, 75 DMG) -> Lv.100 (3200 HP, 150 DMG) -> Lv.150 (5200 HP, 300 DMG).
fn interp_god_king_level_data(level: f32) -> (f32, f32) {
    let lv = level.max(50.0);
    if lv <= 100.0 {
        let t = (lv - 50.0) / 50.0;
        (1400.0 + t * (3200.0 - 1400.0), 75.0 + t * (150.0 - 75.0))
    } else if lv <= 150.0 {
        let t = (lv - 100.0) / 50.0;
        (3200.0 + t * (5200.0 - 3200.0), 150.0 + t * (300.0 - 150.0))
    } else {
        let extra = lv - 150.0;
        (5200.0 + extra * 40.0, 300.0 + extra * 3.0)
    }
}

/// Interpolates victory Gold & XP rewards from authentic APK `BossLevelData`.
fn interp_boss_rewards(level: f32) -> (u32, u32) {
    let lv = level.max(1.0);
    let (gold, xp) = if lv <= 20.0 {
        let t = (lv - 1.0) / 19.0;
        (150.0 + t * (3200.0 - 150.0), 200.0 + t * (1000.0 - 200.0))
    } else if lv <= 100.0 {
        let t = (lv - 20.0) / 80.0;
        (3200.0 + t * (7500.0 - 3200.0), 1000.0 + t * (8000.0 - 1000.0))
    } else {
        let extra = (lv - 100.0).min(400.0);
        (7500.0 + extra * 65.0, 8000.0 + extra * 40.0)
    };
    (gold.round() as u32, xp.round() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_campaign_starter_progression_buy_equip_and_save() {
        let mut cat = GameCatalog::fallback();
        cat.items.push(EquipmentItem {
            id: "Sword_2".into(),
            name: "Talon".into(),
            kind: ItemKind::Sword,
            package_name: "B_Wp_Sword_Hero_12_SF.xxx".into(),
            mesh_name: "HeroSword_12".into(),
            icon_tex: "NewSwords_01".into(),
            icon_uv: [0, 0, 512, 128],
            cost: 450,
            xp_to_master: 620,
            damage: 25,
            shield: 0,
            health: 0,
            magic: 0,
            element: ElementKind::Fire,
            spell: None,
        });

        let mut c = CampaignState::new(&cat);
        assert_eq!(c.bloodline, 1);
        assert_eq!(c.equipped_sword, "Sword_1");
        assert!(c.owned_items.contains(&"Sword_1".to_owned()));

        let base_stats = c.player_stats(&cat);
        assert!(base_stats.max_hp > 100.0);
        assert!(base_stats.attack > 15.0);

        // Cannot buy without enough gold; cannot equip unowned item
        assert!(c.buy_item(&cat, "Sword_2").is_err());
        assert!(c.equip_item(&cat, "Sword_2").is_err());

        // Victory grants gold, XP, mastery, and advances Citadel encounter
        let r = c.record_victory(&cat, 5, true);
        assert!(r.gold_gained > 0 && r.xp_gained > 0);
        assert_eq!(c.encounter_index, 1);

        // Buy & equip Sword_2
        c.gold = 1000;
        c.buy_item(&cat, "Sword_2").unwrap();
        assert_eq!(c.gold, 550);
        c.equip_item(&cat, "Sword_2").unwrap();
        assert_eq!(c.equipped_sword, "Sword_2");
        let upgraded = c.player_stats(&cat);
        assert!(upgraded.attack > base_stats.attack);
        assert_eq!(upgraded.element, ElementKind::Fire);

        // Spend skill point
        c.skill_points = 1;
        c.spend_skill_point("attack").unwrap();
        assert_eq!(c.skill_points, 0);
        assert_eq!(c.stat_attack, 1);
        assert!(c.spend_skill_point("attack").is_err());
        assert!(c.spend_skill_point("bogus").is_err());

        // Defeat increments bloodline and resets Citadel climb while preserving gold & gear
        let saved_gold = c.gold;
        c.record_defeat(true);
        assert_eq!(c.bloodline, 2);
        assert_eq!(c.encounter_index, 0);
        assert_eq!(c.gold, saved_gold);

        // Save/restore round-trip + malformed fallback
        let serialized = c.to_save_str();
        let restored = CampaignState::from_save_str(&serialized, &cat);
        assert_eq!(restored.bloodline, 2);
        assert_eq!(restored.gold, saved_gold);
        assert_eq!(restored.equipped_sword, "Sword_2");
        assert_eq!(restored.stat_attack, 1);

        let broken = CampaignState::from_save_str("corrupted{{{garbage", &cat);
        assert_eq!(broken.bloodline, 1);
        assert_eq!(broken.equipped_sword, "Sword_1");
    }

    #[test]
    fn test_corrupted_save_extreme_levels_and_wrong_slot_kind() {
        let mut cat = GameCatalog::fallback();
        cat.items.push(EquipmentItem {
            id: "Sword_2".into(),
            name: "Talon".into(),
            kind: ItemKind::Sword,
            package_name: String::new(),
            mesh_name: String::new(),
            icon_tex: String::new(),
            icon_uv: [0, 0, 256, 256],
            cost: 9999,
            xp_to_master: 500,
            damage: 99,
            shield: 0,
            health: 0,
            magic: 0,
            element: ElementKind::None,
            spell: None,
        });
        // Malicious save: puts Armor_1 in sword slot, unowned Sword_2 in shield slot, u32::MAX level/bloodline
        let evil = "v=1\nbl=4294967295\nlvl=4294967295\nxp=999999\nsw=Armor_1\nsh=Sword_2\nowned=Sword_1,Armor_1\n";
        let mut c = CampaignState::from_save_str(evil, &cat);
        // Wrong-kind item and unowned item must be rejected back to valid owned defaults!
        assert_eq!(c.equipped_sword, "Sword_1");
        assert_eq!(c.equipped_shield, "Shield_1");
        // Extreme level/bloodline must be clamped and never panic/overflow on xp_for_next_level or record_victory!
        assert!(c.xp_for_next_level() > 0);
        let r = c.record_victory(&cat, 999, true);
        assert!(r.gold_gained > 0);
    }

    #[test]
    fn test_rotating_bloodlines_vault_unlock_endings_and_save_compat() {
        let mut cat = GameCatalog::fallback();
        // Add The Infinity Blade (Sword_26) + extra Citadel Titans + 4 Deathless Vault bosses
        cat.items.push(EquipmentItem {
            id: "Sword_26".into(),
            name: "The Infinity Blade".into(),
            kind: ItemKind::Sword,
            package_name: "B_Wp_InfinityBlade_Sword_SF.xxx".into(),
            mesh_name: "InfinityBlade".into(),
            icon_tex: "NewSwords_08".into(),
            icon_uv: [0, 256, 512, 128],
            cost: 514900,
            xp_to_master: 15000,
            damage: 200,
            shield: 0,
            health: 0,
            magic: 0,
            element: ElementKind::Light,
            spell: None,
        });
        for (id, arch) in [
            ("6ft_SnS_Fencer", BossArchetype::SixFootSnS),
            ("6ft_SnS_EnemyKnight", BossArchetype::SixFootSnS),
            ("10ft_SnS_Antler", BossArchetype::TenFootSnS),
            ("10ft_SnS_BlackKnight", BossArchetype::TenFootSnS),
            ("10ft_SnS_Mohawk", BossArchetype::TenFootSnS),
            ("10ft_2Sword_Jester", BossArchetype::TenFootDual),
            ("10ft_2Sword_Roman", BossArchetype::TenFootDual),
            ("15ft_2H_Executioner", BossArchetype::FifteenFoot2H),
            ("15ft_2H_Troll", BossArchetype::FifteenFoot2H),
            ("10ft_SnS_Faun", BossArchetype::TenFootSnS),
            ("10ft_2Sword_Ninja", BossArchetype::TenFootDual),
            ("10ft_SnS_Mech", BossArchetype::TenFootSnS),
            ("6ft_SnS_Zero", BossArchetype::SixFootSnS),
        ] {
            cat.bosses.push(crate::game_data::BossDef {
                id: id.into(),
                name: id.into(),
                package_name: format!("BOSS_{id}_SF.xxx"),
                archetype: arch,
                weapon_package: None,
                shield_package: None,
                base_hp: 260.0,
                base_damage: 18.0,
                anim_speed: 0.9,
                hp_pct: 0.0,
                dmg_pct: 0.0,
                spd_pct: 0.0,
                shield_damage: if id.contains("Zero") { 5.0 } else { 1.0 },
                scale: 1.05,
                music_track: "Boss1A.mp3".into(),
            });
        }
        for id in ["Birthright_Dungeon", "Birthright_Lab", "Birthright_ThroneRoom"] {
            cat.arenas.push(crate::game_data::ArenaDef {
                id: id.into(),
                name: id.into(),
                package_name: format!("{id}.xxx"),
                music_track: "Boss3A.mp3".into(),
            });
        }

        // 1. Rotating Bloodlines must vary Citadel stages 1..5 while keeping God King at stage 6
        let bl1 = CampaignState::encounters_for_bloodline(&cat, 1);
        let bl2 = CampaignState::encounters_for_bloodline(&cat, 2);
        let bl3 = CampaignState::encounters_for_bloodline(&cat, 3);
        assert_eq!(bl1.len(), 6);
        assert_eq!(bl1[5].boss_id, "6ft_SnS_DarkLord");
        assert_eq!(bl2[5].boss_id, "6ft_SnS_DarkLord");
        assert_ne!(
            bl1[..5].iter().map(|e| &e.boss_id).collect::<Vec<_>>(),
            bl2[..5].iter().map(|e| &e.boss_id).collect::<Vec<_>>(),
            "Bloodline 2 should rotate fresh Titans!"
        );
        // Vault bosses must NOT appear in regular Citadel stages 1..5
        for list in [&bl1, &bl2, &bl3] {
            for e in &list[..5] {
                assert!(!matches!(
                    e.boss_id.as_str(),
                    "6ft_SnS_DarkLord" | "10ft_SnS_Faun" | "10ft_2Sword_Ninja" | "10ft_SnS_Mech" | "6ft_SnS_Zero"
                ));
            }
        }

        // 1b. Authentic APK BossLevelData scaling: God King is Lv.50 (1400 HP, 75 DMG, 5 shield drain) in BL1!
        let c_bl1 = CampaignState::new(&cat);
        let gk1 = c_bl1.boss_stats_for(&cat, "6ft_SnS_DarkLord", 5);
        assert_eq!(gk1.level, 50);
        assert_eq!(gk1.max_hp, 1400.0);
        assert_eq!(gk1.damage, 75.0);
        assert_eq!(gk1.shield_damage, 5.0);
        let ig1 = c_bl1.boss_stats_for(&cat, "6ft_SnS_IronGuard", 0);
        assert_eq!(ig1.level, 1);
        assert_eq!(ig1.max_hp, 180.0);
        assert_eq!(ig1.damage, 10.0);

        // 2. Vault locked initially; slaying God King unlocks Infinity Blade, ending bit 0, and Vault!
        let mut c = CampaignState::new(&cat);
        assert!(!c.vault_unlocked());
        assert!(c.enter_deathless_vault().is_err());
        c.encounter_index = 5;
        let gk_reward = c.record_victory(&cat, 15, true);
        assert!(gk_reward.bloodline_completed);
        assert!(gk_reward.unlocked_infinity_blade);
        assert!(c.god_king_slain);
        assert!(c.vault_unlocked());
        assert!(c.owned_items.contains(&"Sword_26".to_owned()));
        assert_eq!(c.endings_mask & ENDING_GOD_KING, ENDING_GOD_KING);
        assert_eq!(c.bloodline, 2);

        // 3. Kneel Dark Ending sets ending bit 1 and advances bloodline
        c.encounter_index = 5;
        let kneel_r = c.choose_kneel_ending();
        assert!(kneel_r.bloodline_completed);
        assert_eq!(c.endings_mask & ENDING_DARK_KNEEL, ENDING_DARK_KNEEL);
        assert_eq!(c.bloodline, 3);
        assert_eq!(c.encounter_index, 0);

        // 4. Secret Underground Vault route: 4 escalating bosses (Kuero Lv.50, Ealoseum Lv.100, Zero Mech Lv.150, Dark Ancestor Lv.175) -> True Ending!
        c.enter_deathless_vault().unwrap();
        assert_eq!(c.route, CampaignRoute::DeathlessVault);
        let v_bosses: Vec<String> = (0..4)
            .map(|_| {
                let (enc, _) = c.current_encounter(&cat);
                let id = enc.boss_id.clone();
                let r = c.record_victory(&cat, 20, true);
                if id == "6ft_SnS_Zero" {
                    assert!(r.true_ending_completed);
                } else {
                    assert!(!r.true_ending_completed);
                }
                id
            })
            .collect();
        assert_eq!(
            v_bosses,
            vec!["10ft_2Sword_Ninja", "10ft_SnS_Faun", "10ft_SnS_Mech", "6ft_SnS_Zero"]
        );
        assert_eq!(c.endings_mask & ENDING_TRUE_VAULT, ENDING_TRUE_VAULT);
        assert_eq!(c.route, CampaignRoute::Citadel);
        assert_eq!(c.vault_stage, 0);
        assert_eq!(c.bloodline, 4);

        // 5. Save/restore preserves route/vault/endings AND loads legacy v1 saves cleanly
        c.enter_deathless_vault().unwrap();
        c.vault_stage = 2;
        let saved = c.to_save_str();
        let restored = CampaignState::from_save_str(&saved, &cat);
        assert_eq!(restored.route, CampaignRoute::DeathlessVault);
        assert_eq!(restored.vault_stage, 2);
        assert!(restored.god_king_slain);
        assert_eq!(restored.endings_mask, ENDING_GOD_KING | ENDING_DARK_KNEEL | ENDING_TRUE_VAULT);

        let legacy = "v=1\nbl=3\nenc=2\nlvl=7\nxp=100\ngold=2500\nsw=Sword_1\nowned=Sword_1\n";
        let leg = CampaignState::from_save_str(legacy, &cat);
        assert_eq!(leg.bloodline, 3);
        assert_eq!(leg.encounter_index, 2);
        assert_eq!(leg.gold, 2500);
        assert_eq!(leg.route, CampaignRoute::Citadel);
        assert_eq!(leg.endings_mask, 0);
    }
}
