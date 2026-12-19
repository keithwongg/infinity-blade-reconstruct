#[cfg(target_arch = "wasm32")]
use std::collections::BTreeMap;
use std::fmt::Write;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::wasm_bindgen;

use crate::campaign::{CampaignState, RewardSummary};
use crate::combat::{BossAnimClips, BossState, CombatEvent, CombatState, FightOutcome};
#[cfg(target_arch = "wasm32")]
use crate::combat::DodgeDir;
use crate::game_data::{GameCatalog, ItemKind};
#[cfg(target_arch = "wasm32")]
use crate::math::{Mat4, Quat, Vec3};
#[cfg(target_arch = "wasm32")]
use crate::renderer::Renderer;
#[cfg(target_arch = "wasm32")]
use crate::scene::{
    self, ArenaDraw, CameraMode, DuelRenderInputs, LoadedArena, RenderVertex, SectionBinding,
    SkinnedPart, TEX_FLAT_NORMAL, TEX_WHITE,
};
#[cfg(target_arch = "wasm32")]
use crate::ue3::{
    self,
    anim::ParsedAnimSet,
    audio::ExtractedWav,
    material::BlendMode,
    skeletal_mesh::{compute_bind_pose_globals, skin_vertices},
    static_mesh::MeshVertex,
};
use crate::wasm::push_json_str;

#[cfg(target_arch = "wasm32")]
const POSE_BLEND_SECS: f32 = 0.14;

/// Decodes a named `Texture2D` export from a UE3 `.xxx` package into `[width:u32 LE, height:u32 LE, rgba8...]`.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn decode_pkg_texture(pkg_bytes: &[u8], tex_name: &str, max_dim: u32) -> Result<Vec<u8>, String> {
    let pkg = crate::ue3::parse_package(pkg_bytes).map_err(|e| e.0)?;
    let exp_idx = pkg
        .exports
        .iter()
        .position(|e| {
            pkg.class_name(e.class_index).ok() == Some("Texture2D")
                && e.name.eq_ignore_ascii_case(tex_name)
        })
        .ok_or_else(|| format!("Texture2D '{tex_name}' not found"))?;
    let dt = crate::ue3::texture::decode_texture2d(&pkg, pkg_bytes, exp_idx, max_dim.clamp(16, 2048))
        .map_err(|e| e.0)?;
    let mut out = Vec::with_capacity(8 + dt.rgba8.len());
    out.extend_from_slice(&dt.width.to_le_bytes());
    out.extend_from_slice(&dt.height.to_le_bytes());
    out.extend_from_slice(&dt.rgba8);
    Ok(out)
}

/// Extracts a named RIFF `SoundNodeWave` export (case-insensitive substring or exact match) from a UE3 `.xxx` package.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn extract_pkg_wav(pkg_bytes: &[u8], wav_name: &str) -> Option<Vec<u8>> {
    let pkg = crate::ue3::parse_package(pkg_bytes).ok()?;
    let wavs = crate::ue3::audio::extract_package_wavs(&pkg, pkg_bytes);
    wavs.iter()
        .find(|w| w.name.eq_ignore_ascii_case(wav_name))
        .or_else(|| {
            let low = wav_name.to_ascii_lowercase();
            wavs.iter().find(|w| w.name.to_ascii_lowercase().contains(&low))
        })
        .map(|w| w.wav_bytes.clone())
}

#[cfg(target_arch = "wasm32")]
struct ResourceBag {
    meshes: Vec<u32>,
    textures: Vec<u32>,
}

#[cfg(target_arch = "wasm32")]
impl ResourceBag {
    fn new() -> Self {
        Self {
            meshes: Vec::new(),
            textures: Vec::new(),
        }
    }

    fn clear(&mut self, renderer: &mut Renderer) {
        for h in self.meshes.drain(..) {
            renderer.free_mesh(h);
        }
        for t in self.textures.drain(..) {
            renderer.free_texture(t);
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct HotspotScreen {
    kind: &'static str,
    uv: [f32; 3],
}

#[derive(Debug, Clone)]
struct FrameTracking {
    camera_mode: &'static str,
    explore_step: u8,
    explore_panning: bool,
    weapon_uv: [f32; 3],
    chest_uv: [f32; 3],
    hotspots: Vec<HotspotScreen>,
}

impl Default for FrameTracking {
    fn default() -> Self {
        Self {
            camera_mode: "duel",
            explore_step: 0,
            explore_panning: false,
            weapon_uv: [0.5, 0.45, 0.0],
            chest_uv: [0.5, 0.48, 0.0],
            hotspots: Vec::new(),
        }
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub struct GameRuntime {
    renderer: Renderer,
    catalog: GameCatalog,
    campaign: CampaignState,
    state: CombatState,
    mobile_quality: bool,
    in_citadel: bool,
    outcome_recorded: bool,
    last_reward: Option<RewardSummary>,

    camera_mode: CameraMode,
    phase_time: f32,
    explore_step: u8,
    explore_pan_t: f32,
    explore_panning: bool,
    look_yaw: f32,
    look_pitch: f32,
    explore_gold_taken: bool,
    explore_potion_taken: bool,
    armory_yaw: f32,

    arena: Option<LoadedArena>,
    arena_res: ResourceBag,

    boss_body: Option<SkinnedPart>,
    boss_anim_set: Option<ParsedAnimSet>,
    boss_res: ResourceBag,

    boss_weapon: Option<SkinnedPart>,
    boss_weapon_res: ResourceBag,
    boss_shield: Option<SkinnedPart>,
    boss_shield_res: ResourceBag,

    hero_anim_set: Option<ParsedAnimSet>,
    hero_armor: Option<SkinnedPart>,
    hero_armor_res: ResourceBag,
    hero_helmet: Option<SkinnedPart>,
    hero_helmet_res: ResourceBag,
    hero_sword: Option<SkinnedPart>,
    hero_sword_res: ResourceBag,
    hero_shield: Option<SkinnedPart>,
    hero_shield_res: ResourceBag,

    boss_wavs: Vec<ExtractedWav>,
    core_wavs: Vec<ExtractedWav>,
    sfx_cursor: usize,

    // Reusable CPU-skinning & pose cross-fade buffers (zero per-frame heap churn).
    boss_last_clip: String,
    boss_blend_timer: f32,
    boss_prev_locals: Vec<(Vec3, Quat)>,
    boss_cur_locals: Vec<(Vec3, Quat)>,
    boss_blend_locals: Vec<(Vec3, Quat)>,
    boss_globals: Vec<Mat4>,

    hero_last_clip: String,
    hero_blend_timer: f32,
    hero_prev_locals: Vec<(Vec3, Quat)>,
    hero_cur_locals: Vec<(Vec3, Quat)>,
    hero_blend_locals: Vec<(Vec3, Quat)>,
    hero_globals: Vec<Mat4>,

    attach_globals: Vec<Mat4>,
    mesh_scratch: Vec<MeshVertex>,
    vert_scratch: Vec<RenderVertex>,
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl GameRuntime {
    pub async fn create(canvas: web_sys::HtmlCanvasElement) -> Result<GameRuntime, String> {
        let vfx = scene::build_vfx_meshes();
        let renderer = Renderer::new(canvas, &vfx).await.map_err(|e| e.0)?;
        let catalog = GameCatalog::fallback();
        let campaign = CampaignState::new(&catalog);
        let (_, boss_stats) = campaign.current_encounter(&catalog);
        let player_stats = campaign.player_stats(&catalog);
        let state = CombatState::new(player_stats, boss_stats, BossAnimClips::fallback());

        Ok(Self {
            renderer,
            catalog,
            campaign,
            state,
            mobile_quality: false,
            in_citadel: true,
            outcome_recorded: false,
            last_reward: None,
            camera_mode: CameraMode::TitlePan,
            phase_time: 0.0,
            explore_step: 0,
            explore_pan_t: 0.0,
            explore_panning: false,
            look_yaw: 0.0,
            look_pitch: 0.0,
            explore_gold_taken: false,
            explore_potion_taken: false,
            armory_yaw: 0.35,
            arena: None,
            arena_res: ResourceBag::new(),
            boss_body: None,
            boss_anim_set: None,
            boss_res: ResourceBag::new(),
            boss_weapon: None,
            boss_weapon_res: ResourceBag::new(),
            boss_shield: None,
            boss_shield_res: ResourceBag::new(),
            hero_anim_set: None,
            hero_armor: None,
            hero_armor_res: ResourceBag::new(),
            hero_helmet: None,
            hero_helmet_res: ResourceBag::new(),
            hero_sword: None,
            hero_sword_res: ResourceBag::new(),
            hero_shield: None,
            hero_shield_res: ResourceBag::new(),
            boss_wavs: Vec::new(),
            core_wavs: Vec::new(),
            sfx_cursor: 0,
            boss_last_clip: String::new(),
            boss_blend_timer: 0.0,
            boss_prev_locals: Vec::new(),
            boss_cur_locals: Vec::new(),
            boss_blend_locals: Vec::new(),
            boss_globals: Vec::new(),
            hero_last_clip: String::new(),
            hero_blend_timer: 0.0,
            hero_prev_locals: Vec::new(),
            hero_cur_locals: Vec::new(),
            hero_blend_locals: Vec::new(),
            hero_globals: Vec::new(),
            attach_globals: Vec::new(),
            mesh_scratch: Vec::new(),
            vert_scratch: Vec::new(),
        })
    }

    pub fn backend_name(&self) -> String {
        self.renderer.backend_name().to_owned()
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.renderer.resize(width, height);
    }

    pub fn set_mobile_quality(&mut self, mobile: bool) {
        self.mobile_quality = mobile;
    }

    pub fn load_game_data(
        &mut self,
        sword_items_ini: &[u8],
        sword_boss_items_ini: &[u8],
        sword_game_int: &[u8],
        xxx_names_nl: &str,
    ) -> Result<String, String> {
        let xxx_names: Vec<String> = xxx_names_nl
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
        let cat = crate::game_data::parse_game_catalog(
            sword_items_ini,
            sword_boss_items_ini,
            sword_game_int,
            &xxx_names,
        );
        if !cat.items.is_empty() && !cat.bosses.is_empty() {
            let saved = self.campaign.to_save_str();
            self.catalog = cat;
            self.campaign = CampaignState::from_save_str(&saved, &self.catalog);
        }
        Ok(format_catalog_json(&self.catalog))
    }

    pub fn load_arena_package(&mut self, arena_name: &str, bytes: &[u8]) -> Result<String, String> {
        let pkg = ue3::parse_package(bytes).map_err(|e| e.0)?;
        let level = ue3::static_mesh::parse_level_scene(&pkg, bytes).map_err(|e| e.0)?;

        let mut next_bag = ResourceBag::new();
        let mut sm_handles: BTreeMap<usize, u32> = BTreeMap::new();
        let mut sm_sections: BTreeMap<usize, Vec<ue3::static_mesh::MeshSection>> = BTreeMap::new();
        let mut total_verts = 0usize;

        for (sm_idx, mesh) in &level.meshes {
            let rverts: Vec<RenderVertex> = mesh
                .vertices
                .iter()
                .copied()
                .map(RenderVertex::from_mesh_vertex)
                .collect();
            total_verts += rverts.len();
            let handle = self.renderer.upload_static_mesh(&rverts, &mesh.indices);
            next_bag.meshes.push(handle);
            sm_handles.insert(*sm_idx, handle);
            sm_sections.insert(*sm_idx, mesh.sections.clone());
        }

        // Decode & upload referenced textures (desktop: 2048 sky / 1024 diffuse / 512 normal; mobile: halved for 4x faster ASTC decode)
        let sky_cap: u32 = if self.mobile_quality { 1024 } else { 2048 };
        let diff_cap_lit: u32 = if self.mobile_quality { 512 } else { 1024 };
        let norm_cap: u32 = if self.mobile_quality { 256 } else { 512 };
        let mut tex_cache: BTreeMap<i32, u32> = BTreeMap::new();
        let mut mat_cache: BTreeMap<i32, (u32, u32, BlendMode, [f32; 3], f32, f32, bool)> =
            BTreeMap::new();

        let mut resolve_mat_gpu = |mat_ref: i32,
                                   renderer: &mut Renderer,
                                   bag: &mut ResourceBag|
         -> (u32, u32, BlendMode, [f32; 3], f32, f32, bool) {
            if mat_ref <= 0 {
                return (
                    TEX_WHITE,
                    TEX_FLAT_NORMAL,
                    BlendMode::Opaque,
                    [0.35, 0.35, 0.38],
                    18.0,
                    0.0,
                    false,
                );
            }
            if let Some(&cached) = mat_cache.get(&mat_ref) {
                return cached;
            }
            let mut d_handle = TEX_WHITE;
            let mut n_handle = TEX_FLAT_NORMAL;
            let mut blend = BlendMode::Opaque;
            let mut spec_col = [0.38, 0.38, 0.42];
            let mut spec_pow = 20.0_f32;
            let mut emissive = 0.0_f32;
            let mut unlit = false;

            if let Ok(Some(mat)) = ue3::material::resolve_material(&pkg, bytes, mat_ref) {
                blend = mat.blend_mode;
                spec_col = mat.specular_color;
                spec_pow = mat.specular_power;
                unlit = mat.unlit;
                if mat.emissive_texture.is_some() {
                    emissive = 0.42;
                }
                let diff_cap = if unlit { sky_cap } else { diff_cap_lit };
                if let Some(tref) = mat.base_texture {
                    d_handle = *tex_cache.entry(tref).or_insert_with(|| {
                        if tref > 0 {
                            if let Ok(dt) = ue3::texture::decode_texture2d(
                                &pkg,
                                bytes,
                                (tref - 1) as usize,
                                diff_cap,
                            ) {
                                let h = renderer.upload_texture(dt.width, dt.height, &dt.rgba8, dt.srgb);
                                bag.textures.push(h);
                                return h;
                            }
                        }
                        TEX_WHITE
                    });
                }
                if !unlit {
                    if let Some(nref) = mat.normal_texture {
                        n_handle = *tex_cache.entry(nref).or_insert_with(|| {
                            if nref > 0 {
                                if let Ok(dt) = ue3::texture::decode_texture2d(
                                    &pkg,
                                    bytes,
                                    (nref - 1) as usize,
                                    norm_cap,
                                ) {
                                    let h = renderer.upload_texture(dt.width, dt.height, &dt.rgba8, false);
                                    bag.textures.push(h);
                                    return h;
                                }
                            }
                            TEX_FLAT_NORMAL
                        });
                    }
                }
            }
            let res = (d_handle, n_handle, blend, spec_col, spec_pow, emissive, unlit);
            mat_cache.insert(mat_ref, res);
            res
        };

        let mut draws = Vec::with_capacity(level.instances.len());
        for inst in &level.instances {
            let Some(&mesh_handle) = sm_handles.get(&inst.static_mesh_export) else {
                continue;
            };
            let Some(secs) = sm_sections.get(&inst.static_mesh_export) else {
                continue;
            };
            let is_sky_mesh = level
                .meshes
                .iter()
                .find(|(idx, _)| *idx == inst.static_mesh_export)
                .is_some_and(|(_, m)| m.name.to_ascii_lowercase().contains("sky"));
            let mut bound_secs = Vec::with_capacity(secs.len());
            for sec in secs {
                let mat_ref = inst
                    .material_overrides
                    .get(sec.material_index as usize)
                    .copied()
                    .filter(|&m| m > 0)
                    .unwrap_or(sec.material_ref);
                let (diffuse_tex, normal_tex, blend, spec_color, spec_power, emissive, unlit) =
                    resolve_mat_gpu(mat_ref, &mut self.renderer, &mut next_bag);
                bound_secs.push(SectionBinding {
                    first_index: sec.first_index,
                    index_count: sec.index_count,
                    diffuse_tex,
                    normal_tex,
                    blend,
                    spec_color,
                    spec_power,
                    emissive,
                    unlit: unlit || is_sky_mesh,
                });
            }
            if !bound_secs.is_empty() {
                draws.push(ArenaDraw {
                    mesh_handle,
                    sections: bound_secs,
                    model: inst.local_to_world,
                });
            }
        }

        // Swap cleanly now that arena loaded without error
        self.arena_res.clear(&mut self.renderer);
        self.arena_res = next_bag;

        let (stage_center, floor_y, stage_yaw, is_outdoor) =
            ue3::static_mesh::calibrate_arena_stage(arena_name, &level);
        let stage_transform =
            scene::compute_arena_stage_transform_yaw(stage_center, floor_y, stage_yaw);
        let point_lights = scene::select_stage_point_lights(&level.point_lights, stage_transform);
        // Rotate directional light by stage_yaw so sunlight stays synced with sky/geometry!
        let dir_light = level.dir_light.map(|dl| {
            let r = Mat4::rotation_y(stage_yaw).transform_dir(Vec3(dl.dir)).normalize_or_zero();
            ue3::static_mesh::LevelDirLight {
                dir: if r == Vec3::ZERO { dl.dir } else { r.0 },
                color: dl.color,
            }
        });
        let tex_count = self.arena_res.textures.len();
        let draw_count = draws.len();
        let light_count = point_lights.len();
        self.arena = Some(LoadedArena {
            name: arena_name.to_owned(),
            stage_transform,
            draws,
            dir_light,
            point_lights,
            is_outdoor,
        });

        let mut out = String::with_capacity(128);
        out.push_str(r#"{"arena":"#);
        push_json_str(&mut out, arena_name);
        let _ = write!(
            out,
            r#","instances":{},"vertices":{},"textures":{},"lights":{}}}"#,
            draw_count, total_verts, tex_count, light_count
        );
        Ok(out)
    }

    pub fn load_boss_package(&mut self, boss_id: &str, bytes: &[u8]) -> Result<String, String> {
        let pkg = ue3::parse_package(bytes).map_err(|e| e.0)?;
        let anim_sets = ue3::anim::parse_anim_sets(&pkg, bytes).map_err(|e| e.0)?;
        let wavs = ue3::audio::extract_package_wavs(&pkg, bytes);

        let max_tex_dim = if self.mobile_quality { 512 } else { 1024 };
        let mut next_bag = ResourceBag::new();
        let part = match load_skinned_part_from_pkg(&pkg, bytes, max_tex_dim, &mut self.renderer, &mut next_bag) {
            Ok(p) => p,
            Err(e) => {
                next_bag.clear(&mut self.renderer);
                return Err(e);
            }
        };

        self.boss_res.clear(&mut self.renderer);
        self.boss_res = next_bag;
        self.boss_last_clip.clear();
        self.boss_prev_locals.clear();
        self.boss_cur_locals.clear();
        self.boss_blend_timer = 0.0;

        let verts = part.mesh.vertices.len();
        let bones = part.mesh.bones.len();
        let anim_set = anim_sets.into_iter().next();
        let anim_count = anim_set.as_ref().map(|a| a.sequences.len()).unwrap_or(0);
        let clips = anim_set
            .as_ref()
            .map(BossAnimClips::from_anim_set)
            .unwrap_or_else(BossAnimClips::fallback);
        self.state.set_clips(clips);
        if matches!(
            self.camera_mode,
            CameraMode::TitlePan | CameraMode::Prologue | CameraMode::Explore
        ) {
            self.state.set_waiting_pose();
        }

        let wav_count = wavs.len();
        self.boss_wavs = wavs;
        self.boss_body = Some(part);
        self.boss_anim_set = anim_set;

        let mut out = String::with_capacity(128);
        out.push_str(r#"{"boss":"#);
        push_json_str(&mut out, boss_id);
        let _ = write!(
            out,
            r#","vertices":{},"bones":{},"animations":{},"wavs":{}}}"#,
            verts, bones, anim_count, wav_count
        );
        Ok(out)
    }

    pub fn load_equipment_package(&mut self, slot: &str, bytes: &[u8]) -> Result<String, String> {
        let pkg = ue3::parse_package(bytes).map_err(|e| e.0)?;
        if !matches!(
            slot,
            "boss_weapon" | "boss_shield" | "hero_armor" | "hero_helmet" | "hero_sword" | "hero_shield"
        ) {
            return Err(format!("unknown equipment slot '{slot}'"));
        }
        let max_tex_dim = if self.mobile_quality { 512 } else { 1024 };
        let mut next_bag = ResourceBag::new();
        let part = match load_skinned_part_from_pkg(&pkg, bytes, max_tex_dim, &mut self.renderer, &mut next_bag) {
            Ok(p) => p,
            Err(e) => {
                next_bag.clear(&mut self.renderer);
                return Err(e);
            }
        };
        let verts = part.mesh.vertices.len();
        if slot == "hero_armor" {
            self.reset_hero_blend();
        }
        let (target_opt, bag) = match slot {
            "boss_weapon" => (&mut self.boss_weapon, &mut self.boss_weapon_res),
            "boss_shield" => (&mut self.boss_shield, &mut self.boss_shield_res),
            "hero_armor" => (&mut self.hero_armor, &mut self.hero_armor_res),
            "hero_helmet" => (&mut self.hero_helmet, &mut self.hero_helmet_res),
            "hero_sword" => (&mut self.hero_sword, &mut self.hero_sword_res),
            _ => (&mut self.hero_shield, &mut self.hero_shield_res),
        };
        bag.clear(&mut self.renderer);
        *bag = next_bag;
        *target_opt = Some(part);
        let mut out = String::with_capacity(64);
        out.push_str(r#"{"slot":"#);
        push_json_str(&mut out, slot);
        let _ = write!(out, r#","vertices":{}}}"#, verts);
        Ok(out)
    }

    pub fn clear_equipment_slot(&mut self, slot: &str) {
        if slot == "hero_armor" {
            self.reset_hero_blend();
        }
        let (target_opt, bag) = match slot {
            "boss_weapon" => (&mut self.boss_weapon, &mut self.boss_weapon_res),
            "boss_shield" => (&mut self.boss_shield, &mut self.boss_shield_res),
            "hero_armor" => (&mut self.hero_armor, &mut self.hero_armor_res),
            "hero_helmet" => (&mut self.hero_helmet, &mut self.hero_helmet_res),
            "hero_sword" => (&mut self.hero_sword, &mut self.hero_sword_res),
            "hero_shield" => (&mut self.hero_shield, &mut self.hero_shield_res),
            _ => return,
        };
        bag.clear(&mut self.renderer);
        *target_opt = None;
    }

    pub fn load_hero_anims(&mut self, sword_game_bytes: &[u8]) -> Result<String, String> {
        let pkg = ue3::parse_package(sword_game_bytes).map_err(|e| e.0)?;
        let sets = ue3::anim::parse_anim_sets(&pkg, sword_game_bytes).map_err(|e| e.0)?;
        self.hero_anim_set = sets
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case("Player_Base_Anims"))
            .cloned()
            .or_else(|| sets.into_iter().next());
        self.core_wavs = ue3::audio::extract_package_wavs(&pkg, sword_game_bytes);
        Ok(format!(
            r#"{{"hero_anims":{},"core_wavs":{}}}"#,
            self.hero_anim_set.as_ref().map(|a| a.sequences.len()).unwrap_or(0),
            self.core_wavs.len()
        ))
    }

    /// Returns a real RIFF WAV extracted from the APK for a combat event, if available.
    pub fn take_sfx_wav(&mut self, event_name: &str) -> Option<Vec<u8>> {
        self.sfx_cursor = self.sfx_cursor.wrapping_add(1);
        let keywords: &[&str] = match event_name {
            "Slash" => &["whoosh", "swing", "swoosh", "slash", "sword_sw"],
            "Hit" | "MegaHit" | "UltraHit" => &["hit", "impact", "flesh", "slice", "pain", "hurt"],
            "PerfectParry" | "SwordClash" | "ClashWin" => &["parry", "clash", "clang", "ring", "metal"],
            "GuardClang" | "Blocked" => &["block", "shield", "clang", "metal", "parry"],
            "ShieldBreak" => &["break", "shatter", "crash", "heavy"],
            "Dodged" => &["dodge", "step", "whoosh", "evade"],
            "PlayerHit" => &["attack", "vo_attack", "grunt", "impact"],
            "BossStaggered" => &["dizzy", "stagger", "hurt", "pain", "groan", "vo_"],
            "BossVictory" => &["death", "die", "kill", "fall"],
            "PlayerDefeat" => &["laugh", "taunt", "win", "roar", "vo_"],
            "SuperCast" | "MagicCast" => &["magic", "spell", "fire", "super", "power", "roar"],
            _ => &["sword", "hit"],
        };
        let pick_from = |wavs: &[ExtractedWav], cursor: usize| -> Option<Vec<u8>> {
            let matches: Vec<&ExtractedWav> = wavs
                .iter()
                .filter(|w| {
                    let l = w.name.to_ascii_lowercase();
                    keywords.iter().any(|k| l.contains(k))
                })
                .collect();
            if !matches.is_empty() {
                Some(matches[cursor % matches.len()].wav_bytes.clone())
            } else {
                None
            }
        };
        pick_from(&self.boss_wavs, self.sfx_cursor)
            .or_else(|| pick_from(&self.core_wavs, self.sfx_cursor))
    }

    pub fn get_campaign_json(&self) -> String {
        format_campaign_json(&self.campaign, &self.catalog, self.last_reward.as_ref())
    }

    pub fn get_save_str(&self) -> String {
        self.campaign.to_save_str()
    }

    pub fn restore_save_str(&mut self, data: &str) -> String {
        self.campaign = CampaignState::from_save_str(data, &self.catalog);
        self.get_campaign_json()
    }

    pub fn start_citadel_fight(&mut self) -> String {
        self.in_citadel = true;
        self.outcome_recorded = false;
        self.last_reward = None;
        self.explore_step = 0;
        self.explore_pan_t = 0.0;
        self.explore_panning = false;
        self.look_yaw = 0.0;
        self.look_pitch = 0.0;
        self.explore_gold_taken = false;
        self.explore_potion_taken = false;
        let (enc, boss_stats) = self.campaign.current_encounter(&self.catalog);
        let player_stats = self.campaign.player_stats(&self.catalog);
        let clips = self
            .boss_anim_set
            .as_ref()
            .map(BossAnimClips::from_anim_set)
            .unwrap_or_else(BossAnimClips::fallback);
        self.state = CombatState::new(player_stats, boss_stats, clips);
        self.state.set_waiting_pose();
        self.reset_hero_blend();
        format_fight_plan_json(
            &self.catalog,
            &enc.boss_id,
            &enc.arena_id,
            &enc.title,
            self.campaign.route.as_str(),
            true,
        )
    }

    pub fn enter_deathless_vault(&mut self) -> Result<String, String> {
        self.campaign.enter_deathless_vault().map_err(|e| e.0)?;
        Ok(self.start_citadel_fight())
    }

    pub fn return_to_citadel(&mut self) -> String {
        self.campaign.return_to_citadel_route();
        self.get_campaign_json()
    }

    pub fn choose_kneel_ending(&mut self) -> Result<String, String> {
        if !self.in_citadel
            || self.outcome_recorded
            || self.campaign.route != crate::campaign::CampaignRoute::Citadel
            || !self
                .state
                .boss_stats
                .id
                .to_ascii_lowercase()
                .contains("darklord")
        {
            return Err("kneel ending is only available when facing The God King in the Throne Room".into());
        }
        let reward = self.campaign.choose_kneel_ending();
        self.outcome_recorded = true;
        self.last_reward = Some(reward);
        Ok(self.get_campaign_json())
    }

    pub fn start_free_duel(&mut self, boss_id: &str, arena_id: &str) -> String {
        self.in_citadel = false;
        self.outcome_recorded = false;
        self.last_reward = None;
        self.explore_panning = false;
        self.explore_pan_t = 0.0;
        self.look_yaw = 0.0;
        self.look_pitch = 0.0;
        let boss_stats = self.campaign.boss_stats_for(&self.catalog, boss_id, 1);
        let player_stats = self.campaign.player_stats(&self.catalog);
        let clips = self
            .boss_anim_set
            .as_ref()
            .map(BossAnimClips::from_anim_set)
            .unwrap_or_else(BossAnimClips::fallback);
        self.state = CombatState::new(player_stats, boss_stats, clips);
        self.reset_hero_blend();
        format_fight_plan_json(&self.catalog, boss_id, arena_id, "Free Duel", "free", false)
    }

    pub fn set_camera_mode(&mut self, mode: &str) {
        let next = CameraMode::from_str_name(mode);
        if next != self.camera_mode {
            let prev = self.camera_mode;
            self.camera_mode = next;
            if prev == CameraMode::Explore {
                self.explore_panning = false;
                self.explore_pan_t = 0.0;
                self.look_yaw = 0.0;
                self.look_pitch = 0.0;
            }
            if next != CameraMode::BossIntro || self.state.boss_state != BossState::Intro {
                self.phase_time = 0.0;
            }
            if next == CameraMode::Explore {
                self.explore_panning = false;
                self.explore_pan_t = 0.0;
                self.look_yaw = 0.0;
                self.look_pitch = 0.0;
                self.state.set_waiting_pose();
            } else if next == CameraMode::BossIntro && self.state.boss_state != BossState::Intro {
                self.state.start_intro();
            }
        }
    }

    pub fn start_boss_intro(&mut self) {
        self.camera_mode = CameraMode::BossIntro;
        self.phase_time = 0.0;
        self.look_yaw = 0.0;
        self.look_pitch = 0.0;
        self.state.start_intro();
    }

    /// Triggers smooth camera traversal along the current Citadel stage.
    /// Returns true if moving to BossIntro (already at Titan approach), false if advancing vista.
    pub fn advance_explore_step(&mut self) -> bool {
        if self.camera_mode != CameraMode::Explore || self.explore_panning {
            return false;
        }
        self.explore_panning = true;
        self.explore_pan_t = 0.0;
        self.look_yaw = 0.0;
        self.look_pitch = 0.0;
        self.explore_step >= 1
    }

    pub fn add_look_delta(&mut self, dyaw: f32, dpitch: f32) {
        if self.camera_mode == CameraMode::Explore && !self.explore_panning {
            if dyaw.is_finite() {
                self.look_yaw = (self.look_yaw + dyaw).clamp(-0.55, 0.55);
            }
            if dpitch.is_finite() {
                self.look_pitch = (self.look_pitch + dpitch).clamp(-0.25, 0.25);
            }
        }
    }

    pub fn collect_explore_gold(&mut self, amount: u32) -> String {
        if !self.explore_gold_taken {
            self.explore_gold_taken = true;
            let capped = amount.clamp(10, 5000);
            self.campaign.gold = self.campaign.gold.saturating_add(capped);
        }
        self.get_campaign_json()
    }

    pub fn collect_explore_potion(&mut self) -> bool {
        if !self.explore_potion_taken {
            self.explore_potion_taken = true;
            let heal = self.state.player_stats.max_hp * 0.45;
            self.state.heal_player(heal);
            return true;
        }
        false
    }

    pub fn buy_item(&mut self, item_id: &str) -> Result<String, String> {
        self.campaign
            .buy_item(&self.catalog, item_id)
            .map_err(|e| e.0)?;
        Ok(self.get_campaign_json())
    }

    pub fn equip_item(&mut self, item_id: &str) -> Result<String, String> {
        self.campaign
            .equip_item(&self.catalog, item_id)
            .map_err(|e| e.0)?;
        Ok(self.get_campaign_json())
    }

    pub fn spend_skill_point(&mut self, stat: &str) -> Result<String, String> {
        self.campaign.spend_skill_point(stat).map_err(|e| e.0)?;
        Ok(self.get_campaign_json())
    }

    pub fn set_view_mode(&mut self, mode: &str) {
        if mode == "armory" {
            self.camera_mode = CameraMode::Armory;
        } else if self.camera_mode == CameraMode::Armory {
            self.camera_mode = CameraMode::Explore;
        }
    }

    pub fn rotate_armory(&mut self, delta_rad: f32) {
        if delta_rad.is_finite() {
            self.armory_yaw += delta_rad;
        }
    }

    pub fn on_swipe(&mut self, dx: f32, dy: f32) {
        if self.camera_mode == CameraMode::Duel {
            self.state.on_swipe(dx, dy);
        }
    }

    pub fn on_clash_tap(&mut self) {
        if self.camera_mode == CameraMode::Duel {
            self.state.on_clash_tap();
        }
    }

    pub fn on_dodge(&mut self, dir: i8) {
        if self.camera_mode != CameraMode::Duel {
            return;
        }
        if dir < 0 {
            self.state.on_dodge(DodgeDir::Left);
        } else if dir > 0 {
            self.state.on_dodge(DodgeDir::Right);
        }
    }

    pub fn set_block(&mut self, active: bool) {
        if self.camera_mode == CameraMode::Duel {
            self.state.set_block(active);
        } else {
            self.state.set_block(false);
        }
    }

    pub fn trigger_super(&mut self) -> bool {
        self.camera_mode == CameraMode::Duel && self.state.trigger_super()
    }

    pub fn cast_magic(&mut self) -> bool {
        self.camera_mode == CameraMode::Duel && self.state.cast_magic()
    }

    pub fn step_and_render(&mut self, dt: f32, active: bool) -> Result<String, String> {
        let safe_dt = if dt.is_finite() && dt > 0.0 {
            dt.min(0.05)
        } else {
            0.0
        };
        self.phase_time += safe_dt;

        if self.camera_mode == CameraMode::Armory {
            self.state.tick_idle(safe_dt);
            self.armory_yaw += safe_dt * 0.35;
            self.update_hero_skinning(safe_dt, true);
            let parts = [
                self.hero_armor.as_ref(),
                self.hero_helmet.as_ref(),
                self.hero_sword.as_ref(),
                self.hero_shield.as_ref(),
            ];
            let frame = scene::build_armory_frame(
                self.renderer.aspect(),
                self.armory_yaw,
                self.arena.as_ref(),
                &parts,
            );
            self.renderer.render(&frame).map_err(|e| e.0)?;
            let tr = FrameTracking {
                camera_mode: "armory",
                ..FrameTracking::default()
            };
            return Ok(format_game_snapshot(
                &self.state,
                &[],
                self.last_reward.as_ref(),
                &tr,
            ));
        }

        // Advance smooth exploration pan between vistas or into BossIntro
        if self.camera_mode == CameraMode::Explore && self.explore_panning {
            self.explore_pan_t = (self.explore_pan_t + safe_dt * 0.62).min(1.0);
            if self.explore_pan_t >= 1.0 {
                self.explore_panning = false;
                if self.explore_step == 0 {
                    self.explore_step = 1;
                    self.explore_pan_t = 0.0;
                } else {
                    self.explore_pan_t = 0.0;
                    self.start_boss_intro();
                }
            }
        }

        // BossIntro automatically transitions seamlessly into Duel when buildup finishes!
        if self.camera_mode == CameraMode::BossIntro {
            self.state.step(safe_dt);
            if self.phase_time >= 2.25 && self.state.boss_state != BossState::Intro {
                self.camera_mode = CameraMode::Duel;
                self.phase_time = 0.0;
            }
        } else if active && self.camera_mode == CameraMode::Duel {
            self.state.step(safe_dt);
        } else {
            self.state.tick_idle(safe_dt);
        }

        if active
            && self.camera_mode == CameraMode::Duel
            && !self.outcome_recorded
            && self.state.outcome != FightOutcome::Ongoing
        {
            self.outcome_recorded = true;
            if self.state.outcome == FightOutcome::Victory {
                let reward = self.campaign.record_victory(
                    &self.catalog,
                    self.state.boss_stats.level,
                    self.in_citadel,
                );
                self.last_reward = Some(reward);
                self.camera_mode = CameraMode::VictoryPan;
                self.phase_time = 0.0;
            } else {
                self.campaign.record_defeat(self.in_citadel);
            }
        }

        self.update_boss_skinning(safe_dt);
        if matches!(
            self.camera_mode,
            CameraMode::Duel | CameraMode::BossIntro | CameraMode::VictoryPan
        ) || (self.camera_mode == CameraMode::Explore && self.explore_step >= 1 && self.explore_pan_t > 0.2)
        {
            self.update_hero_skinning(safe_dt, false);
        }
        let frame = scene::build_duel_frame(&DuelRenderInputs {
            state: &self.state,
            mode: self.camera_mode,
            phase_time: self.phase_time,
            explore_step: self.explore_step,
            explore_pan_t: self.explore_pan_t,
            look_yaw: self.look_yaw,
            look_pitch: self.look_pitch,
            aspect: self.renderer.aspect(),
            arena: self.arena.as_ref(),
            boss_body: self.boss_body.as_ref(),
            boss_weapon: self.boss_weapon.as_ref(),
            boss_shield: self.boss_shield.as_ref(),
            hero_armor: self.hero_armor.as_ref(),
            hero_helmet: self.hero_helmet.as_ref(),
            hero_sword: self.hero_sword.as_ref(),
            hero_shield: self.hero_shield.as_ref(),
        });

        // Compute live projected 2D screen positions for weapon glint, chest stagger target & exploration hotspots
        let boss_model = scene::boss_world_model(self.boss_body.as_ref(), self.state.boss_stats.scale);
        let boss_z = scene::boss_duel_z(self.boss_body.as_ref(), self.state.boss_stats.scale);
        let boss_h = self.boss_body.as_ref().map(|b| b.height_m).unwrap_or(1.8) * self.state.boss_stats.scale;
        let wp_world = self
            .boss_body
            .as_ref()
            .and_then(|b| scene::bone_world_pos_gl(b, &self.boss_globals, boss_model, "weapon_r"))
            .or_else(|| {
                self.boss_body
                    .as_ref()
                    .and_then(|b| scene::bone_world_pos_gl(b, &self.boss_globals, boss_model, "hand_r"))
            })
            .unwrap_or([-0.55, boss_h * 0.62, boss_z + 0.3]);
        let chest_world = self
            .boss_body
            .as_ref()
            .and_then(|b| scene::bone_world_pos_gl(b, &self.boss_globals, boss_model, "spine"))
            .unwrap_or([-0.24, boss_h * 0.56, boss_z]);

        let mut hotspots = Vec::new();
        if self.camera_mode == CameraMode::Explore && !self.explore_panning {
            if self.explore_step == 0 {
                hotspots.push(HotspotScreen {
                    kind: "waypoint",
                    uv: scene::project_world_to_screen(frame.view_proj, [-0.24, 1.15, 2.6]),
                });
            } else {
                hotspots.push(HotspotScreen {
                    kind: "engage",
                    uv: scene::project_world_to_screen(frame.view_proj, [-0.24, boss_h * 0.65, boss_z]),
                });
            }
            if !self.explore_gold_taken {
                let gx = if self.explore_step == 0 { -2.8 } else { -1.9 };
                let gz = if self.explore_step == 0 { 4.8 } else { 1.4 };
                hotspots.push(HotspotScreen {
                    kind: "gold",
                    uv: scene::project_world_to_screen(frame.view_proj, [gx, 0.85, gz]),
                });
            }
            if !self.explore_potion_taken {
                let px = if self.explore_step == 0 { 2.6 } else { 1.9 };
                let pz = if self.explore_step == 0 { 4.2 } else { 1.2 };
                hotspots.push(HotspotScreen {
                    kind: "potion",
                    uv: scene::project_world_to_screen(frame.view_proj, [px, 0.9, pz]),
                });
            }
        }

        let tracking = FrameTracking {
            camera_mode: self.camera_mode.as_str(),
            explore_step: self.explore_step,
            explore_panning: self.explore_panning,
            weapon_uv: scene::project_world_to_screen(frame.view_proj, wp_world),
            chest_uv: scene::project_world_to_screen(frame.view_proj, chest_world),
            hotspots,
        };

        self.renderer.render(&frame).map_err(|e| e.0)?;
        let events = self.state.drain_events();
        Ok(format_game_snapshot(
            &self.state,
            &events,
            self.last_reward.as_ref(),
            &tracking,
        ))
    }
}

#[cfg(target_arch = "wasm32")]
impl GameRuntime {
    fn reset_hero_blend(&mut self) {
        self.hero_last_clip.clear();
        self.hero_prev_locals.clear();
        self.hero_cur_locals.clear();
        self.hero_blend_timer = 0.0;
    }

    fn update_boss_skinning(&mut self, dt: f32) {
        let Some(ref boss) = self.boss_body else {
            return;
        };

        if self.boss_last_clip != self.state.active_clip {
            if !self.boss_cur_locals.is_empty() {
                self.boss_prev_locals.clone_from(&self.boss_cur_locals);
                self.boss_blend_timer = POSE_BLEND_SECS;
            }
            self.boss_last_clip.clone_from(&self.state.active_clip);
        }
        if self.boss_blend_timer > 0.0 {
            self.boss_blend_timer = (self.boss_blend_timer - dt).max(0.0);
        }
        let blend_alpha = if self.boss_blend_timer > 0.0 {
            1.0 - (self.boss_blend_timer / POSE_BLEND_SECS)
        } else {
            1.0
        };
        let blend_from = if blend_alpha < 0.999 && !self.boss_prev_locals.is_empty() {
            Some(self.boss_prev_locals.as_slice())
        } else {
            None
        };

        scene::skin_part_blended(
            boss,
            self.boss_anim_set.as_ref(),
            &self.state.active_clip,
            self.state.clip_time,
            self.state.clip_looping,
            blend_from,
            blend_alpha,
            &mut self.boss_cur_locals,
            &mut self.boss_blend_locals,
            &mut self.boss_globals,
            &mut self.mesh_scratch,
            &mut self.vert_scratch,
        );
        self.renderer
            .update_dynamic_mesh(boss.gpu_handle, &self.vert_scratch);

        if let Some(ref wp) = self.boss_weapon {
            scene::retarget_attachment_bones(
                &boss.mesh.bones,
                &self.boss_globals,
                &wp.mesh,
                "b_MF_Weapon_R",
                &mut self.attach_globals,
            );
            skin_vertices(&wp.mesh, &self.attach_globals, &mut self.mesh_scratch);
            self.vert_scratch.clear();
            self.vert_scratch
                .extend(self.mesh_scratch.iter().copied().map(RenderVertex::from_mesh_vertex));
            self.renderer
                .update_dynamic_mesh(wp.gpu_handle, &self.vert_scratch);
        }

        if let Some(ref sh) = self.boss_shield {
            scene::retarget_attachment_bones(
                &boss.mesh.bones,
                &self.boss_globals,
                &sh.mesh,
                "b_MF_Weapon_L",
                &mut self.attach_globals,
            );
            skin_vertices(&sh.mesh, &self.attach_globals, &mut self.mesh_scratch);
            self.vert_scratch.clear();
            self.vert_scratch
                .extend(self.mesh_scratch.iter().copied().map(RenderVertex::from_mesh_vertex));
            self.renderer
                .update_dynamic_mesh(sh.gpu_handle, &self.vert_scratch);
        }
    }

    fn update_hero_skinning(&mut self, dt: f32, force_stance: bool) {
        let Some(ref armor) = self.hero_armor else {
            return;
        };
        let clip_name: &str = if force_stance {
            "Move_Stance"
        } else {
            &self.state.hero_clip
        };
        let looping = force_stance || self.state.hero_clip_looping;

        if self.hero_last_clip != clip_name {
            if !self.hero_cur_locals.is_empty() {
                self.hero_prev_locals.clone_from(&self.hero_cur_locals);
                self.hero_blend_timer = 0.10;
            }
            self.hero_last_clip = clip_name.to_owned();
        }
        if self.hero_blend_timer > 0.0 {
            self.hero_blend_timer = (self.hero_blend_timer - dt).max(0.0);
        }
        let blend_alpha = if self.hero_blend_timer > 0.0 {
            1.0 - (self.hero_blend_timer / 0.10)
        } else {
            1.0
        };
        let blend_from = if blend_alpha < 0.999 && !self.hero_prev_locals.is_empty() {
            Some(self.hero_prev_locals.as_slice())
        } else {
            None
        };

        scene::skin_part_blended(
            armor,
            self.hero_anim_set.as_ref(),
            clip_name,
            self.state.hero_clip_time,
            looping,
            blend_from,
            blend_alpha,
            &mut self.hero_cur_locals,
            &mut self.hero_blend_locals,
            &mut self.hero_globals,
            &mut self.mesh_scratch,
            &mut self.vert_scratch,
        );
        self.renderer
            .update_dynamic_mesh(armor.gpu_handle, &self.vert_scratch);

        for (part_opt, fallback_bone) in [
            (self.hero_helmet.as_ref(), "b_MF_Head"),
            (self.hero_sword.as_ref(), "b_MF_Weapon_R"),
            (self.hero_shield.as_ref(), "b_MF_Weapon_L"),
        ] {
            if let Some(part) = part_opt {
                scene::retarget_attachment_bones(
                    &armor.mesh.bones,
                    &self.hero_globals,
                    &part.mesh,
                    fallback_bone,
                    &mut self.attach_globals,
                );
                skin_vertices(&part.mesh, &self.attach_globals, &mut self.mesh_scratch);
                self.vert_scratch.clear();
                self.vert_scratch
                    .extend(self.mesh_scratch.iter().copied().map(RenderVertex::from_mesh_vertex));
                self.renderer
                    .update_dynamic_mesh(part.gpu_handle, &self.vert_scratch);
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn load_skinned_part_from_pkg(
    pkg: &ue3::Package,
    bytes: &[u8],
    max_tex_dim: u32,
    renderer: &mut Renderer,
    bag: &mut ResourceBag,
) -> Result<SkinnedPart, String> {
    let sk_idx = pkg
        .exports
        .iter()
        .position(|e| pkg.class_name(e.class_index).ok() == Some("SkeletalMesh"))
        .ok_or_else(|| "no SkeletalMesh found in package".to_owned())?;
    let sk = ue3::skeletal_mesh::parse_skeletal_mesh(pkg, bytes, sk_idx).map_err(|e| e.0)?;

    let bind = compute_bind_pose_globals(&sk.bones);
    let mut mesh_verts = Vec::new();
    skin_vertices(&sk, &bind, &mut mesh_verts);
    let rverts: Vec<RenderVertex> = mesh_verts
        .into_iter()
        .map(RenderVertex::from_mesh_vertex)
        .collect();
    let gpu_handle = renderer.upload_dynamic_mesh(&rverts, &sk.indices);
    bag.meshes.push(gpu_handle);

    let mut tex_cache: BTreeMap<i32, u32> = BTreeMap::new();
    let mut sections = Vec::with_capacity(sk.sections.len());
    for sec in &sk.sections {
        let mut d_handle = TEX_WHITE;
        let mut n_handle = TEX_FLAT_NORMAL;
        let mut blend = BlendMode::Opaque;
        let mut spec_color = [0.62, 0.60, 0.58];
        let mut spec_power = 28.0_f32;
        let mut emissive = 0.0_f32;
        let mut unlit = false;
        if let Ok(Some(mat)) = ue3::material::resolve_material(pkg, bytes, sec.material_ref) {
            blend = mat.blend_mode;
            spec_color = mat.specular_color;
            spec_power = mat.specular_power;
            unlit = mat.unlit;
            if mat.emissive_texture.is_some() {
                emissive = 0.25;
            }
            if let Some(tref) = mat.base_texture {
                d_handle = *tex_cache.entry(tref).or_insert_with(|| {
                    if tref > 0 {
                        if let Ok(dt) = ue3::texture::decode_texture2d(
                            pkg,
                            bytes,
                            (tref - 1) as usize,
                            max_tex_dim,
                        ) {
                            let h = renderer.upload_texture(dt.width, dt.height, &dt.rgba8, dt.srgb);
                            bag.textures.push(h);
                            return h;
                        }
                    }
                    TEX_WHITE
                });
            }
            if let Some(nref) = mat.normal_texture {
                let norm_cap = (max_tex_dim / 2).clamp(128, 512);
                n_handle = *tex_cache.entry(nref).or_insert_with(|| {
                    if nref > 0 {
                        if let Ok(dt) = ue3::texture::decode_texture2d(
                            pkg,
                            bytes,
                            (nref - 1) as usize,
                            norm_cap,
                        ) {
                            let h = renderer.upload_texture(dt.width, dt.height, &dt.rgba8, false);
                            bag.textures.push(h);
                            return h;
                        }
                    }
                    TEX_FLAT_NORMAL
                });
            }
        }
        sections.push(SectionBinding {
            first_index: sec.first_index,
            index_count: sec.index_count,
            diffuse_tex: d_handle,
            normal_tex: n_handle,
            blend,
            spec_color,
            spec_power,
            emissive,
            unlit,
        });
    }

    Ok(SkinnedPart::new(sk, gpu_handle, sections))
}

fn finite_f32(v: f32) -> f32 {
    if v.is_finite() && v != 0.0 { v } else { 0.0 }
}

fn format_fight_plan_json(
    catalog: &GameCatalog,
    boss_id: &str,
    arena_id: &str,
    title: &str,
    route: &str,
    in_campaign: bool,
) -> String {
    let boss = catalog
        .find_boss(boss_id)
        .or_else(|| catalog.bosses.first());
    let arena = catalog
        .find_arena(arena_id)
        .or_else(|| catalog.arenas.first());
    let mut out = String::with_capacity(320);
    out.push_str(r#"{"title":"#);
    push_json_str(&mut out, title);
    out.push_str(r#","route":"#);
    push_json_str(&mut out, route);
    let _ = write!(out, r#","in_campaign":{in_campaign},"boss_id":"#);
    push_json_str(&mut out, boss.map(|b| b.id.as_str()).unwrap_or(""));
    out.push_str(r#","boss_name":"#);
    push_json_str(&mut out, boss.map(|b| b.name.as_str()).unwrap_or(""));
    out.push_str(r#","boss_package":"#);
    push_json_str(&mut out, boss.map(|b| b.package_name.as_str()).unwrap_or(""));
    out.push_str(r#","weapon_package":"#);
    push_json_str(
        &mut out,
        boss.and_then(|b| b.weapon_package.as_deref()).unwrap_or(""),
    );
    out.push_str(r#","shield_package":"#);
    push_json_str(
        &mut out,
        boss.and_then(|b| b.shield_package.as_deref()).unwrap_or(""),
    );
    out.push_str(r#","arena_id":"#);
    push_json_str(&mut out, arena.map(|a| a.id.as_str()).unwrap_or(""));
    out.push_str(r#","arena_package":"#);
    push_json_str(&mut out, arena.map(|a| a.package_name.as_str()).unwrap_or(""));
    out.push_str(r#","music":"#);
    push_json_str(
        &mut out,
        boss.map(|b| b.music_track.as_str()).unwrap_or("Boss1A.mp3"),
    );
    out.push('}');
    out
}

fn format_catalog_json(cat: &GameCatalog) -> String {
    let mut out = String::with_capacity(cat.items.len() * 190 + cat.bosses.len() * 140 + 512);
    out.push_str(r#"{"items":["#);
    for (i, it) in cat.items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(r#"{"id":"#);
        push_json_str(&mut out, &it.id);
        out.push_str(r#","name":"#);
        push_json_str(&mut out, &it.name);
        out.push_str(r#","kind":"#);
        push_json_str(&mut out, it.kind.as_str());
        out.push_str(r#","package":"#);
        push_json_str(&mut out, &it.package_name);
        out.push_str(r#","icon_tex":"#);
        push_json_str(&mut out, &it.icon_tex);
        let _ = write!(
            out,
            r#","icon_uv":[{},{},{},{}],"cost":{},"xp":{},"damage":{},"shield":{},"health":{},"magic":{},"element":"#,
            it.icon_uv[0],
            it.icon_uv[1],
            it.icon_uv[2],
            it.icon_uv[3],
            it.cost,
            it.xp_to_master,
            it.damage,
            it.shield,
            it.health,
            it.magic
        );
        push_json_str(&mut out, it.element.as_str());
        out.push_str(r#","spell":"#);
        push_json_str(&mut out, it.spell.map(|s| s.as_str()).unwrap_or(""));
        out.push('}');
    }
    out.push_str(r#"],"bosses":["#);
    for (i, b) in cat.bosses.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(r#"{"id":"#);
        push_json_str(&mut out, &b.id);
        out.push_str(r#","name":"#);
        push_json_str(&mut out, &b.name);
        out.push_str(r#","package":"#);
        push_json_str(&mut out, &b.package_name);
        out.push_str(r#","archetype":"#);
        push_json_str(&mut out, b.archetype.as_str());
        let _ = write!(out, r#","hp":{},"music":"#, finite_f32(b.base_hp));
        push_json_str(&mut out, &b.music_track);
        out.push('}');
    }
    out.push_str(r#"],"arenas":["#);
    for (i, a) in cat.arenas.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(r#"{"id":"#);
        push_json_str(&mut out, &a.id);
        out.push_str(r#","name":"#);
        push_json_str(&mut out, &a.name);
        out.push_str(r#","package":"#);
        push_json_str(&mut out, &a.package_name);
        out.push('}');
    }
    out.push_str(r#"],"encounters":["#);
    let encs = CampaignState::encounters(cat);
    for (i, e) in encs.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, r#"{{"index":{},"title":"#, e.index);
        push_json_str(&mut out, &e.title);
        out.push_str(r#","arena_id":"#);
        push_json_str(&mut out, &e.arena_id);
        out.push_str(r#","boss_id":"#);
        push_json_str(&mut out, &e.boss_id);
        out.push('}');
    }
    out.push_str("]}");
    out
}

fn push_encounters_json(out: &mut String, encs: &[crate::campaign::CitadelEncounter]) {
    out.push('[');
    for (i, e) in encs.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, r#"{{"index":{},"title":"#, e.index);
        push_json_str(out, &e.title);
        out.push_str(r#","arena_id":"#);
        push_json_str(out, &e.arena_id);
        out.push_str(r#","boss_id":"#);
        push_json_str(out, &e.boss_id);
        out.push('}');
    }
    out.push(']');
}

fn push_reward_json(out: &mut String, r: &RewardSummary) {
    let _ = write!(
        out,
        r#"{{"gold":{},"xp":{},"leveled_up":{},"bloodline_completed":{},"unlocked_infinity_blade":{},"true_ending_completed":{},"dark_ending_completed":{}}}"#,
        r.gold_gained,
        r.xp_gained,
        r.leveled_up,
        r.bloodline_completed,
        r.unlocked_infinity_blade,
        r.true_ending_completed,
        r.dark_ending_completed
    );
}

fn format_campaign_json(
    c: &CampaignState,
    cat: &GameCatalog,
    last_reward: Option<&RewardSummary>,
) -> String {
    let stats = c.player_stats(cat);
    let (enc, boss) = c.current_encounter(cat);
    let mut out = String::with_capacity(900 + c.owned_items.len() * 16);
    let _ = write!(
        out,
        r#"{{"bloodline":{},"encounter_index":{},"route":"#,
        c.bloodline, c.encounter_index
    );
    push_json_str(&mut out, c.route.as_str());
    let _ = write!(
        out,
        r#","vault_stage":{},"vault_unlocked":{},"god_king_slain":{},"endings_mask":{},"encounter_title":"#,
        c.vault_stage,
        c.vault_unlocked(),
        c.god_king_slain,
        c.endings_mask
    );
    push_json_str(&mut out, &enc.title);
    out.push_str(r#","next_boss":"#);
    push_json_str(&mut out, &boss.name);
    out.push_str(r#","next_boss_id":"#);
    push_json_str(&mut out, &boss.id);
    let _ = write!(
        out,
        r#","next_boss_level":{},"level":{},"xp":{},"xp_next":{},"gold":{},"skill_points":{},"stat_hp":{},"stat_attack":{},"stat_shield":{},"stat_magic":{},"max_hp":{},"attack":{},"shield_max":{},"magic":{},"spell":"#,
        boss.level,
        c.level,
        c.xp,
        c.xp_for_next_level(),
        c.gold,
        c.skill_points,
        c.stat_hp,
        c.stat_attack,
        c.stat_shield,
        c.stat_magic,
        finite_f32(stats.max_hp),
        finite_f32(stats.attack),
        finite_f32(stats.shield_max),
        finite_f32(stats.magic),
    );
    push_json_str(&mut out, stats.spell.as_str());
    out.push_str(r#","citadel_encounters":"#);
    push_encounters_json(&mut out, &CampaignState::encounters_for_bloodline(cat, c.bloodline));
    out.push_str(r#","vault_encounters":"#);
    push_encounters_json(&mut out, &CampaignState::vault_encounters(cat));
    out.push_str(r#","equipped":{"sword":"#);
    push_json_str(&mut out, &c.equipped_sword);
    out.push_str(r#","shield":"#);
    push_json_str(&mut out, &c.equipped_shield);
    out.push_str(r#","armor":"#);
    push_json_str(&mut out, &c.equipped_armor);
    out.push_str(r#","helmet":"#);
    push_json_str(&mut out, &c.equipped_helmet);
    out.push_str(r#","ring":"#);
    push_json_str(&mut out, &c.equipped_ring);
    out.push_str(r#"},"equipped_packages":{"sword":"#);
    push_json_str(&mut out, c.equipped_item(cat, ItemKind::Sword).map(|i| i.package_name.as_str()).unwrap_or(""));
    out.push_str(r#","shield":"#);
    push_json_str(&mut out, c.equipped_item(cat, ItemKind::Shield).map(|i| i.package_name.as_str()).unwrap_or(""));
    out.push_str(r#","armor":"#);
    push_json_str(&mut out, c.equipped_item(cat, ItemKind::Armor).map(|i| i.package_name.as_str()).unwrap_or(""));
    out.push_str(r#","helmet":"#);
    push_json_str(&mut out, c.equipped_item(cat, ItemKind::Helmet).map(|i| i.package_name.as_str()).unwrap_or(""));
    out.push_str(r#"},"owned":["#);
    for (i, id) in c.owned_items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_json_str(&mut out, id);
    }
    out.push_str(r#"],"item_xp":{"#);
    for (i, (id, xp)) in c.item_xp.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_json_str(&mut out, id);
        let _ = write!(out, ":{xp}");
    }
    out.push('}');
    if let Some(r) = last_reward {
        out.push_str(r#","last_reward":"#);
        push_reward_json(&mut out, r);
    }
    out.push('}');
    out
}

fn format_game_snapshot(
    state: &CombatState,
    events: &[CombatEvent],
    reward: Option<&RewardSummary>,
    tracking: &FrameTracking,
) -> String {
    let hint = if state.outcome == FightOutcome::Ongoing {
        match state.boss_state {
            BossState::Telegraph | BossState::Strike => state.current_attack.kind.hint(),
            BossState::Clash => "TAP FAST!",
            _ => "",
        }
    } else {
        ""
    };

    let mut out = String::with_capacity(640 + events.len() * 16);
    out.push_str(r#"{"boss":"#);
    push_json_str(&mut out, &state.boss_stats.name);
    out.push_str(r#","boss_id":"#);
    push_json_str(&mut out, &state.boss_stats.id);
    let _ = write!(
        out,
        r#","boss_level":{},"boss_hp":{},"boss_max_hp":{},"player_hp":{},"player_max_hp":{},"shield":{},"shield_max":{},"shield_broken":{},"blocking":{},"super_charge":{},"magic_charge":{},"spell":"#,
        state.boss_stats.level,
        finite_f32(state.boss_hp),
        finite_f32(state.boss_stats.max_hp),
        finite_f32(state.player_hp),
        finite_f32(state.player_stats.max_hp),
        finite_f32(state.shield),
        finite_f32(state.player_stats.shield_max),
        state.shield_broken_timer > 0.0,
        state.blocking,
        finite_f32(state.super_charge),
        finite_f32(state.magic_charge),
    );
    push_json_str(&mut out, state.player_stats.spell.as_str());
    out.push_str(r#","boss_state":"#);
    push_json_str(&mut out, state.boss_state.as_str());
    out.push_str(r#","attack_kind":"#);
    push_json_str(&mut out, state.current_attack.kind.as_str());
    let _ = write!(
        out,
        r#","telegraph_t":{},"strike_t":{},"stagger_t":{},"clash_meter":{},"camera_mode":"#,
        finite_f32(state.telegraph_progress()),
        finite_f32(state.strike_progress()),
        finite_f32(state.stagger_fraction()),
        finite_f32(state.clash_meter),
    );
    push_json_str(&mut out, tracking.camera_mode);
    let _ = write!(
        out,
        r#","explore_step":{},"explore_panning":{},"weapon_uv":[{:.4},{:.4},{:.0}],"chest_uv":[{:.4},{:.4},{:.0}],"hotspots":["#,
        tracking.explore_step,
        tracking.explore_panning,
        finite_f32(tracking.weapon_uv[0]),
        finite_f32(tracking.weapon_uv[1]),
        finite_f32(tracking.weapon_uv[2]),
        finite_f32(tracking.chest_uv[0]),
        finite_f32(tracking.chest_uv[1]),
        finite_f32(tracking.chest_uv[2]),
    );
    for (i, hs) in tracking.hotspots.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(r#"{"kind":"#);
        push_json_str(&mut out, hs.kind);
        let _ = write!(
            out,
            r#","u":{:.4},"v":{:.4},"vis":{:.0}}}"#,
            finite_f32(hs.uv[0]),
            finite_f32(hs.uv[1]),
            finite_f32(hs.uv[2]),
        );
    }
    out.push_str(r#"],"active_clip":"#);
    push_json_str(&mut out, &state.active_clip);
    out.push_str(r#","hint":"#);
    push_json_str(&mut out, hint);
    out.push_str(r#","callout":"#);
    push_json_str(&mut out, state.callout);
    let _ = write!(out, r#","combo":{},"outcome":"#, state.combo_count);
    push_json_str(&mut out, state.outcome.as_str());
    out.push_str(r#","music":"#);
    push_json_str(&mut out, &state.boss_stats.music_track);
    if let Some(r) = reward {
        out.push_str(r#","reward":"#);
        push_reward_json(&mut out, r);
    }
    out.push_str(r#","events":["#);
    for (i, ev) in events.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_json_str(&mut out, ev.as_str());
    }
    out.push_str("]}");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_snapshots_and_catalog_json() {
        let cat = GameCatalog::fallback();
        let camp = CampaignState::new(&cat);
        let (_, boss) = camp.current_encounter(&cat);
        let player = camp.player_stats(&cat);
        let mut st = CombatState::new(player, boss, BossAnimClips::fallback());

        let tr = FrameTracking {
            camera_mode: "explore",
            explore_step: 1,
            explore_panning: false,
            weapon_uv: [0.42, 0.38, 1.0],
            chest_uv: [0.5, 0.48, 1.0],
            hotspots: vec![HotspotScreen {
                kind: "engage",
                uv: [0.5, 0.45, 1.0],
            }],
        };
        let snap = format_game_snapshot(&st, &[CombatEvent::PerfectParry], None, &tr);
        assert!(snap.contains(r#""boss":"Iron Guard""#));
        assert!(snap.contains(r#""events":["PerfectParry"]"#));
        assert!(snap.contains(r#""camera_mode":"explore""#));
        assert!(snap.contains(r#""kind":"engage""#));
        assert!(snap.contains(r#""weapon_uv":[0.4200,0.3800,1]"#));

        // NaN / -0.0 sanitization keeps JSON strictly valid
        st.player_hp = f32::NAN;
        st.shield = -0.0;
        let clean = format_game_snapshot(&st, &[], None, &FrameTracking::default());
        assert!(clean.contains(r#""player_hp":0,"#));
        assert!(clean.contains(r#""shield":0,"#));
        assert!(!clean.contains("NaN"));

        let cjson = format_catalog_json(&cat);
        assert!(cjson.contains(r#""icon_tex":"NewSwords_01""#));

        let camp_json = format_campaign_json(&camp, &cat, None);
        assert!(camp_json.contains(r#""route":"citadel""#));
        assert!(camp_json.contains(r#""vault_unlocked":false"#));
        assert!(camp_json.contains(r#""citadel_encounters":["#));
        assert!(camp_json.contains(r#""vault_encounters":["#));
        assert!(cjson.contains(r#""icon_uv":[0,0,512,128]"#));
        assert!(cjson.contains(r#""bosses":["#));
        assert!(cjson.contains(r#""arenas":["#));

        let camp_json = format_campaign_json(&camp, &cat, None);
        assert!(camp_json.contains(r#""bloodline":1"#));
        assert!(camp_json.contains(r#""next_boss_id":"#));

        let plan_json = format_fight_plan_json(&cat, "6ft_SnS_DarkLord", "CastleArena", "Duel", "citadel", true);
        assert!(plan_json.contains("BOSS_6ft_SnS_DarkLord_SF.xxx"));
        assert!(plan_json.contains(r#""weapon_package":""#));
        assert!(plan_json.contains(r#""in_campaign":true"#));
    }
}
