use std::f32::consts::{FRAC_PI_4, PI, TAU};

use crate::combat::{
    BossState, CombatState, DODGE_SECS, DodgeDir, SLASH_VISUAL_SECS,
};
use crate::math::{Mat4, Quat, Vec3, ue3_pos_to_gl};
use crate::ue3::anim::{
    ParsedAnimSet, blend_local_poses, compose_bone_globals, evaluate_pose_local,
};
use crate::ue3::material::BlendMode;
use crate::ue3::skeletal_mesh::{ParsedSkeletalMesh, compute_bind_pose_globals, skin_vertices};
use crate::ue3::static_mesh::{LevelDirLight, LevelPointLight, MeshVertex};

pub const MAX_DRAWS: usize = 1024;
pub const MAX_POINT_LIGHTS: usize = 8;

pub const VFX_FALLBACK_FLOOR: u32 = 0;
pub const VFX_SHADOW_DISC: u32 = 1;
pub const VFX_SLASH_RIBBON: u32 = 2;
pub const VFX_PARRY_SPARK: u32 = 3;

pub const TEX_WHITE: u32 = 0;
pub const TEX_FLAT_NORMAL: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 3],
}

impl RenderVertex {
    pub const BYTE_STRIDE: usize = 44;

    pub fn from_mesh_vertex(v: MeshVertex) -> Self {
        Self {
            pos: v.pos,
            normal: v.normal,
            uv: v.uv,
            color: v.color,
        }
    }

    pub fn append_le_bytes(&self, out: &mut Vec<u8>) {
        for v in self
            .pos
            .into_iter()
            .chain(self.normal)
            .chain(self.uv)
            .chain(self.color)
        {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
}

#[derive(Debug, Clone)]
pub struct MeshData {
    pub vertices: Vec<RenderVertex>,
    pub indices: Vec<u16>,
}

#[derive(Debug, Clone, Copy)]
pub struct SectionBinding {
    pub first_index: u32,
    pub index_count: u32,
    pub diffuse_tex: u32,
    pub normal_tex: u32,
    pub blend: BlendMode,
    pub spec_color: [f32; 3],
    pub spec_power: f32,
    pub emissive: f32,
    pub unlit: bool,
}

#[derive(Debug, Clone)]
pub struct ArenaDraw {
    pub mesh_handle: u32,
    pub sections: Vec<SectionBinding>,
    pub model: Mat4,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScenePointLight {
    pub pos: [f32; 3],
    pub radius: f32,
    pub color: [f32; 3],
}

#[derive(Debug, Clone)]
pub struct LoadedArena {
    pub name: String,
    pub stage_transform: Mat4,
    pub draws: Vec<ArenaDraw>,
    pub dir_light: Option<LevelDirLight>,
    pub point_lights: Vec<ScenePointLight>,
    pub is_outdoor: bool,
}

/// Converts UE3 arena point lights into stage-normalized space and selects the closest/brightest 8.
pub fn select_stage_point_lights(
    raw: &[LevelPointLight],
    stage_transform: Mat4,
) -> Vec<ScenePointLight> {
    let mut scored: Vec<(f32, ScenePointLight)> = raw
        .iter()
        .filter_map(|l| {
            let p = stage_transform.transform_point(Vec3(l.pos));
            let d2 = p.x() * p.x() + p.y() * p.y() + p.z() * p.z();
            if !d2.is_finite() || d2 > 36.0 * 36.0 {
                return None;
            }
            let lum = l.color[0] + l.color[1] + l.color[2];
            let score = lum * l.radius / (1.0 + d2 * 0.08);
            Some((
                score,
                ScenePointLight {
                    pos: p.0,
                    radius: l.radius,
                    color: l.color,
                },
            ))
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored.into_iter().take(MAX_POINT_LIGHTS).map(|(_, l)| l).collect()
}

#[derive(Debug, Clone)]
pub struct SkinnedPart {
    pub mesh: ParsedSkeletalMesh,
    pub gpu_handle: u32,
    pub sections: Vec<SectionBinding>,
    pub height_m: f32,
    pub min_y_m: f32,
}

impl SkinnedPart {
    pub fn new(mesh: ParsedSkeletalMesh, gpu_handle: u32, sections: Vec<SectionBinding>) -> Self {
        let bind = compute_bind_pose_globals(&mesh.bones);
        let mut verts = Vec::new();
        skin_vertices(&mesh, &bind, &mut verts);
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for v in &verts {
            if v.pos[1].is_finite() {
                min_y = min_y.min(v.pos[1]);
                max_y = max_y.max(v.pos[1]);
            }
        }
        if !min_y.is_finite() || !max_y.is_finite() {
            min_y = 0.0;
            max_y = 1.8;
        }
        let height_m = (max_y - min_y).clamp(0.4, 6.0);
        Self {
            mesh,
            gpu_handle,
            sections,
            height_m,
            min_y_m: min_y,
        }
    }
}

/// Evaluates an attachment's bone globals by matching bone names to a host skeleton's animated globals.
pub fn retarget_attachment_bones(
    host_bones: &[crate::ue3::skeletal_mesh::RefBone],
    host_globals: &[Mat4],
    part: &ParsedSkeletalMesh,
    fallback_host_bone: &str,
    out_globals: &mut Vec<Mat4>,
) {
    out_globals.clear();
    out_globals.reserve(part.bones.len());

    let fallback_mat = host_bones
        .iter()
        .position(|b| b.name.eq_ignore_ascii_case(fallback_host_bone))
        .and_then(|i| host_globals.get(i).copied());

    for (i, bone) in part.bones.iter().enumerate() {
        if let Some(hi) = host_bones
            .iter()
            .position(|hb| hb.name.eq_ignore_ascii_case(&bone.name))
        {
            if let Some(&gm) = host_globals.get(hi) {
                out_globals.push(gm);
                continue;
            }
        }
        let local = Mat4::from_trs(bone.rest_pos, bone.rest_rot, Vec3::new(1.0, 1.0, 1.0));
        let g = if i == 0 || bone.parent_index < 0 {
            fallback_mat.map(|fm| fm.mul(local)).unwrap_or(local)
        } else if let Some(&pm) = out_globals.get(bone.parent_index as usize) {
            pm.mul(local)
        } else {
            local
        };
        out_globals.push(g);
    }
}

/// Evaluates `anim_set`'s `clip_name` with optional pose cross-fade blending and skins `part`.
#[allow(clippy::too_many_arguments)]
pub fn skin_part_blended(
    part: &SkinnedPart,
    anim_set: Option<&ParsedAnimSet>,
    clip_name: &str,
    time_secs: f32,
    looping: bool,
    blend_from: Option<&[(Vec3, Quat)]>,
    blend_alpha: f32,
    cur_locals: &mut Vec<(Vec3, Quat)>,
    blended_locals: &mut Vec<(Vec3, Quat)>,
    out_globals: &mut Vec<Mat4>,
    scratch_mesh: &mut Vec<MeshVertex>,
    out_verts: &mut Vec<RenderVertex>,
) {
    if let Some(aset) = anim_set {
        let seq = aset
            .find_sequence(clip_name)
            .or_else(|| aset.find_sequence("Move_Stance"))
            .or_else(|| aset.sequences.first());
        if let Some(seq) = seq {
            evaluate_pose_local(
                &part.mesh.bones,
                aset,
                seq,
                time_secs,
                looping,
                cur_locals,
            );
            if let Some(prev) = blend_from {
                if prev.len() == cur_locals.len() && blend_alpha < 0.999 {
                    blend_local_poses(prev, cur_locals, blend_alpha, blended_locals);
                    compose_bone_globals(&part.mesh.bones, blended_locals, out_globals);
                } else {
                    compose_bone_globals(&part.mesh.bones, cur_locals, out_globals);
                }
            } else {
                compose_bone_globals(&part.mesh.bones, cur_locals, out_globals);
            }
        } else {
            *out_globals = compute_bind_pose_globals(&part.mesh.bones);
        }
    } else {
        *out_globals = compute_bind_pose_globals(&part.mesh.bones);
    }
    skin_vertices(&part.mesh, out_globals, scratch_mesh);
    out_verts.clear();
    out_verts.extend(scratch_mesh.iter().copied().map(RenderVertex::from_mesh_vertex));
}

/// Computes the world-space GL position of a named bone on a posed boss/hero character.
pub fn bone_world_pos_gl(
    part: &SkinnedPart,
    bone_globals: &[Mat4],
    model: Mat4,
    bone_substring: &str,
) -> Option<[f32; 3]> {
    let idx = part
        .mesh
        .bones
        .iter()
        .position(|b| b.name.to_ascii_lowercase().contains(&bone_substring.to_ascii_lowercase()))?;
    let g = bone_globals.get(idx)?;
    let p_ue = [g.0[3][0], g.0[3][1], g.0[3][2]];
    let p_gl = Vec3(ue3_pos_to_gl(p_ue));
    let w = model.transform_point(p_gl);
    if w.0.iter().all(|v| v.is_finite()) {
        Some(w.0)
    } else {
        None
    }
}

/// Projects a 3D world point to normalized screen space `[u, v, visible]` where `u, v in [0, 1]`
/// (top-left origin, matching HTML canvas coordinates).
pub fn project_world_to_screen(view_proj: Mat4, world: [f32; 3]) -> [f32; 3] {
    let clip = view_proj.mul_vec4([world[0], world[1], world[2], 1.0]);
    if !clip[3].is_finite() || clip[3] <= 0.05 {
        return [0.5, 0.5, 0.0];
    }
    let inv_w = 1.0 / clip[3];
    let ndc_x = clip[0] * inv_w;
    let ndc_y = clip[1] * inv_w;
    let ndc_z = clip[2] * inv_w;
    let u = ndc_x * 0.5 + 0.5;
    let v = 0.5 - ndc_y * 0.5;
    let vis = if (0.0..=1.0).contains(&ndc_z) && (-0.15..=1.15).contains(&u) && (-0.15..=1.15).contains(&v) {
        1.0
    } else {
        0.0
    };
    [u.clamp(-0.2, 1.2), v.clamp(-0.2, 1.2), vis]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraMode {
    TitlePan,
    Prologue,
    Explore,
    BossIntro,
    Duel,
    Armory,
    VictoryPan,
}

impl CameraMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TitlePan => "title",
            Self::Prologue => "prologue",
            Self::Explore => "explore",
            Self::BossIntro => "intro",
            Self::Duel => "duel",
            Self::Armory => "armory",
            Self::VictoryPan => "victory",
        }
    }

    pub fn from_str_name(s: &str) -> Self {
        match s {
            "title" => Self::TitlePan,
            "prologue" => Self::Prologue,
            "explore" => Self::Explore,
            "intro" => Self::BossIntro,
            "armory" => Self::Armory,
            "victory" => Self::VictoryPan,
            _ => Self::Duel,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct CameraPose {
    pub eye: Vec3,
    pub target: Vec3,
    pub fov_deg: f32,
}

fn smoothstep(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

#[derive(Debug, Clone, Copy)]
pub struct DrawCall {
    pub mesh_handle: u32,
    pub first_index: u32,
    pub index_count: u32,
    pub diffuse_tex: u32,
    pub normal_tex: u32,
    pub model: Mat4,
    pub tint: [f32; 4],
    pub spec_color: [f32; 3],
    pub spec_power: f32,
    pub emissive: f32,
    pub unlit: bool,
    pub blend: BlendMode,
}

#[derive(Debug, Clone)]
pub struct FrameScene {
    pub view_proj: Mat4,
    pub camera_pos: [f32; 3],
    pub key_light_dir: [f32; 3],
    pub key_light_color: [f32; 3],
    pub fog_color: [f32; 3],
    pub ambient_boost: f32,
    pub point_lights: Vec<ScenePointLight>,
    pub flash_tint: [f32; 4],
    pub draws: Vec<DrawCall>,
}

pub fn build_vfx_meshes() -> Vec<MeshData> {
    vec![
        build_fallback_plinth_mesh(),
        build_shadow_disc_mesh(),
        build_slash_ribbon_mesh(),
        build_parry_spark_mesh(),
    ]
}

struct VfxBuilder {
    vertices: Vec<RenderVertex>,
    indices: Vec<u16>,
}

impl VfxBuilder {
    fn new() -> Self {
        Self {
            vertices: Vec::new(),
            indices: Vec::new(),
        }
    }

    fn finish(self) -> MeshData {
        MeshData {
            vertices: self.vertices,
            indices: self.indices,
        }
    }

    fn push_quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, color: [f32; 3]) {
        let normal = b.sub(a).cross(c.sub(a)).normalize_or_zero();
        if normal == Vec3::ZERO {
            return;
        }
        let base = self.vertices.len() as u16;
        let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        for (p, uv) in [a, b, c, d].into_iter().zip(uvs) {
            self.vertices.push(RenderVertex {
                pos: p.0,
                normal: normal.0,
                uv,
                color,
            });
        }
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    fn add_curved_ribbon(
        &mut self,
        radius: f32,
        angles: [f32; 2],
        segments: usize,
        size: [f32; 2],
        color: [f32; 3],
    ) {
        let ([start_angle, end_angle], [max_half_w, half_thick]) = (angles, size);
        let mut ring = Vec::with_capacity(segments + 1);
        for i in 0..=segments {
            let t = i as f32 / segments as f32;
            let angle = start_angle + (end_angle - start_angle) * t;
            let (s, c) = angle.sin_cos();
            let profile = 0.15 + 0.85 * (t * PI).sin();
            let w = max_half_w * profile;
            let z = half_thick * (0.35 + 0.65 * (t * PI).sin());
            let r_in = (radius - w).max(0.05);
            let r_out = radius + w;
            ring.push([
                Vec3::new(r_in * c, r_in * s, z),
                Vec3::new(r_out * c, r_out * s, z),
                Vec3::new(r_out * c, r_out * s, -z),
                Vec3::new(r_in * c, r_in * s, -z),
            ]);
        }
        for k in 0..segments {
            let a = ring[k];
            let b = ring[k + 1];
            self.push_quad(a[0], a[1], b[1], b[0], color);
            self.push_quad(a[2], a[3], b[3], b[2], color);
            self.push_quad(a[1], a[2], b[2], b[1], color);
            self.push_quad(a[3], a[0], b[0], b[3], color);
        }
    }
}

fn build_fallback_plinth_mesh() -> MeshData {
    let mut b = VfxBuilder::new();
    let y = 0.0;
    let r = 10.0;
    b.push_quad(
        Vec3::new(-r, y, r),
        Vec3::new(r, y, r),
        Vec3::new(r, y, -r),
        Vec3::new(-r, y, -r),
        [0.16, 0.17, 0.21],
    );
    b.finish()
}

/// Ground contact shadow disc (16-segment fan on XZ plane) grounding characters on stone floors.
fn build_shadow_disc_mesh() -> MeshData {
    let segs = 16usize;
    let mut vertices = Vec::with_capacity(segs + 1);
    let mut indices = Vec::with_capacity(segs * 3);
    vertices.push(RenderVertex {
        pos: [0.0, 0.02, 0.0],
        normal: [0.0, 1.0, 0.0],
        uv: [0.5, 0.5],
        color: [0.02, 0.02, 0.03],
    });
    for i in 0..segs {
        let a = (i as f32 / segs as f32) * TAU;
        let (s, c) = a.sin_cos();
        vertices.push(RenderVertex {
            pos: [c, 0.02, s],
            normal: [0.0, 1.0, 0.0],
            uv: [c * 0.5 + 0.5, s * 0.5 + 0.5],
            color: [0.02, 0.02, 0.03],
        });
    }
    for i in 0..segs {
        let next = if i + 1 < segs { i + 2 } else { 1 };
        indices.extend_from_slice(&[0u16, (i + 1) as u16, next as u16]);
    }
    MeshData { vertices, indices }
}

fn build_slash_ribbon_mesh() -> MeshData {
    let mut b = VfxBuilder::new();
    b.add_curved_ribbon(0.68, [-0.95, 0.95], 12, [0.05, 0.02], [1.0, 0.96, 0.85]);
    b.finish()
}

fn build_parry_spark_mesh() -> MeshData {
    let mut b = VfxBuilder::new();
    for i in 0..8 {
        let theta = i as f32 * FRAC_PI_4;
        let (s, c) = theta.sin_cos();
        let len = if i % 2 == 0 { 0.65 } else { 0.40 };
        let hw = 0.045;
        let tip = Vec3::new(c * len, s * len, 0.0);
        let p1 = Vec3::new(-s * hw, c * hw, 0.025);
        let p2 = Vec3::new(s * hw, -c * hw, 0.025);
        let p3 = Vec3::new(-s * hw, c * hw, -0.025);
        b.push_quad(Vec3::ZERO, p1, tip, p2, [1.0, 0.95, 0.72]);
        b.push_quad(Vec3::ZERO, p2, tip, p3, [1.0, 0.95, 0.72]);
    }
    b.finish()
}

/// Computes an arena's normalization transform so its stage sits at `(0, 0, 0)` oriented by `stage_yaw`.
pub fn compute_arena_stage_transform(stage_center: [f32; 3], floor_y: f32) -> Mat4 {
    Mat4::translation(Vec3::new(-stage_center[0], -floor_y, -stage_center[2]))
}

pub fn compute_arena_stage_transform_yaw(
    stage_center: [f32; 3],
    floor_y: f32,
    stage_yaw: f32,
) -> Mat4 {
    Mat4::rotation_y(stage_yaw).mul(Mat4::translation(Vec3::new(
        -stage_center[0],
        -floor_y,
        -stage_center[2],
    )))
}

pub struct DuelRenderInputs<'a> {
    pub state: &'a CombatState,
    pub mode: CameraMode,
    pub phase_time: f32,
    pub explore_step: u8,
    pub explore_pan_t: f32,
    pub look_yaw: f32,
    pub look_pitch: f32,
    pub aspect: f32,
    pub arena: Option<&'a LoadedArena>,
    pub boss_body: Option<&'a SkinnedPart>,
    pub boss_weapon: Option<&'a SkinnedPart>,
    pub boss_shield: Option<&'a SkinnedPart>,
    pub hero_armor: Option<&'a SkinnedPart>,
    pub hero_helmet: Option<&'a SkinnedPart>,
    pub hero_sword: Option<&'a SkinnedPart>,
    pub hero_shield: Option<&'a SkinnedPart>,
}

/// Smooth 0..1 portrait adaptation factor (0 on desktop/landscape >= 1.15, ~1 on tall phone viewports).
fn portrait_factor(aspect: f32) -> f32 {
    ((1.15 - aspect.max(0.35)) / 0.70).clamp(0.0, 1.0)
}

/// Computes the Titan's Z position scaled cleanly by boss height so 6ft, 10ft, and 15ft Titans all tower heroically.
pub fn boss_duel_z(boss_body: Option<&SkinnedPart>, scale: f32) -> f32 {
    let boss_h = boss_body.map(|b| b.height_m).unwrap_or(1.8) * scale;
    (-0.62 - (boss_h - 1.75).max(0.0) * 0.65).clamp(-2.80, -0.62)
}

fn duel_cam_z(boss_h: f32, aspect: f32) -> f32 {
    let base = (2.06 + (boss_h - 1.75).max(0.0) * 0.34).clamp(2.06, 3.15);
    base + portrait_factor(aspect) * 0.78
}

fn duel_hero_xz(boss_h: f32, boss_z: f32, aspect: f32, dodge_x: f32, clash: bool) -> (f32, f32) {
    let p = portrait_factor(aspect);
    let cam_z = duel_cam_z(boss_h, aspect);
    let aspect_scale = (aspect / (16.0 / 9.0)).clamp(0.45, 1.0);
    let hx = 0.44 * aspect_scale + dodge_x * 0.60;
    let hz = if clash {
        (boss_z + 0.95).min(cam_z - 1.15)
    } else {
        cam_z - 1.28 - p * 0.14
    };
    (hx, hz)
}

/// Titan stands slightly left-of-center (`x=-0.24`) facing directly at Siris/camera (+Z_gl).
pub fn boss_world_model(boss_body: Option<&SkinnedPart>, scale: f32) -> Mat4 {
    let boss_y_off = boss_body.map(|b| -b.min_y_m * scale).unwrap_or(0.0);
    let bz = boss_duel_z(boss_body, scale);
    Mat4::translation(Vec3::new(-0.24, boss_y_off, bz))
        .mul(Mat4::rotation_y(0.16))
        .mul(Mat4::scale(Vec3::new(scale, scale, scale)))
}

/// Computes Siris's foreground 3rd-person world matrix facing the Titan (`-Z_gl`) on lower-right!
pub fn hero_duel_model_for(
    hero_armor: Option<&SkinnedPart>,
    boss_body: Option<&SkinnedPart>,
    boss_scale: f32,
    aspect: f32,
    dodge_x: f32,
    clash: bool,
) -> Mat4 {
    let p = portrait_factor(aspect);
    let scale = 1.06;
    let min_y = hero_armor.map(|h| -h.min_y_m * scale).unwrap_or(0.0) - p * 0.14;
    let boss_h = boss_body.map(|b| b.height_m).unwrap_or(1.8) * boss_scale;
    let boss_z = boss_duel_z(boss_body, boss_scale);
    let (hx, hz) = duel_hero_xz(boss_h, boss_z, aspect, dodge_x, clash);
    Mat4::translation(Vec3::new(hx, min_y, hz))
        .mul(Mat4::rotation_y(PI + 0.28))
        .mul(Mat4::scale(Vec3::new(scale, scale, scale)))
}

pub fn hero_duel_model(hero_armor: Option<&SkinnedPart>, dodge_x: f32, clash: bool) -> Mat4 {
    hero_duel_model_for(hero_armor, None, 1.0, 16.0 / 9.0, dodge_x, clash)
}

/// Computes cinematic/interactive camera pose matching authentic Infinity Blade over-the-shoulder POV!
pub fn compute_camera_pose(inputs: &DuelRenderInputs<'_>) -> CameraPose {
    let state = inputs.state;
    let t = state.elapsed;
    let pt = inputs.phase_time;
    let p = portrait_factor(inputs.aspect);
    let fov_boost = p * 16.0;
    let boss_h = inputs.boss_body.map(|b| b.height_m).unwrap_or(1.8) * state.boss_stats.scale;
    let boss_z = boss_duel_z(inputs.boss_body, state.boss_stats.scale);
    // Authentic low-angle heroic over-the-shoulder duel framing (auto-widens FOV & centers Titan on portrait phones!):
    let cam_z = duel_cam_z(boss_h, inputs.aspect);
    let cam_x = 0.08 * (1.0 - 0.55 * p);
    let cam_y = (1.06 + (boss_h - 1.75).max(0.0) * 0.12).clamp(1.06, 1.44);
    let target_x = -0.10 - 0.10 * p;
    let target_y = (boss_h * 0.58 - p * 0.10).clamp(1.04, 2.75);

    let apply_look = |eye: Vec3, base_target: Vec3, yaw: f32, pitch: f32| -> Vec3 {
        let dir = base_target.sub(eye);
        let len = dir.len().max(0.5);
        let yaw_q = Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), yaw.clamp(-0.55, 0.55));
        let d1 = yaw_q.rotate_vec3(dir);
        let right = d1.cross(Vec3::new(0.0, 1.0, 0.0)).normalize_or_zero();
        let d2 = if right != Vec3::ZERO {
            Quat::from_axis_angle(right, pitch.clamp(-0.28, 0.28)).rotate_vec3(d1)
        } else {
            d1
        };
        eye.add(d2.normalize_or_zero().scale(len))
    };

    match inputs.mode {
        CameraMode::TitlePan => {
            let orbit = (pt * 0.16).sin() * 0.65;
            let eye = Vec3::new(orbit.sin() * 7.5, 3.0 + (pt * 0.25).sin() * 0.45, 7.6 + orbit.cos() * 2.2);
            let target = Vec3::new(-0.15, 1.85, -1.2);
            CameraPose { eye, target, fov_deg: 50.0 + fov_boost * 0.85 }
        }
        CameraMode::Prologue => {
            let u = smoothstep((pt / 18.0).clamp(0.0, 1.0));
            let eye = Vec3::new(
                (1.0 - u) * 3.4 + (pt * 0.22).sin() * 0.4,
                2.1 - u * 0.85,
                9.0 - u * 5.0 + p * 0.9,
            );
            let target = Vec3::new(-0.15, 1.65 - u * 0.12, boss_z);
            CameraPose { eye, target, fov_deg: 48.0 + fov_boost * 0.85 }
        }
        CameraMode::Explore => {
            let p0_eye = Vec3::new(1.4, 1.95, 9.2);
            let p0_tgt = Vec3::new(-0.24, 1.65, boss_z);
            let p1_eye = Vec3::new(0.35, 1.50, 4.8 + p * 0.6);
            let p1_tgt = Vec3::new(-0.22, target_y, boss_z);
            let (base_eye, base_tgt) = if inputs.explore_step == 0 {
                let u = smoothstep(inputs.explore_pan_t);
                (p0_eye.lerp(p1_eye, u), p0_tgt.lerp(p1_tgt, u))
            } else {
                let u = smoothstep(inputs.explore_pan_t);
                let duel_eye = Vec3::new(cam_x, cam_y, cam_z);
                let duel_tgt = Vec3::new(target_x, target_y, boss_z);
                (p1_eye.lerp(duel_eye, u), p1_tgt.lerp(duel_tgt, u))
            };
            let breath = (t * 1.1).sin() * 0.04;
            let eye = Vec3::new(base_eye.x(), base_eye.y() + breath, base_eye.z());
            let target = apply_look(eye, base_tgt, inputs.look_yaw, inputs.look_pitch);
            CameraPose { eye, target, fov_deg: 52.0 + fov_boost * 0.85 }
        }
        CameraMode::BossIntro => {
            let u = smoothstep((pt / 2.2).clamp(0.0, 1.0));
            let start_eye = Vec3::new(0.28 * (1.0 - 0.5 * p), cam_y + 0.36, cam_z + 1.85);
            let end_eye = Vec3::new(cam_x, cam_y, cam_z);
            let eye = start_eye.lerp(end_eye, u);
            let start_tgt = Vec3::new(-0.22, target_y + 0.15, boss_z);
            let end_tgt = Vec3::new(target_x, target_y, boss_z);
            let target = start_tgt.lerp(end_tgt, u);
            CameraPose { eye, target, fov_deg: 50.0 - u * 2.0 + fov_boost }
        }
        CameraMode::VictoryPan => {
            let a = (pt * 0.36).min(0.85);
            let rad = cam_z + 1.15;
            let eye = Vec3::new(0.15 + a.sin() * rad, cam_y + 0.55, a.cos() * rad);
            let target = Vec3::new(-0.12, target_y * 0.92, boss_z + 0.35);
            CameraPose { eye, target, fov_deg: 50.0 + fov_boost * 0.85 }
        }
        CameraMode::Duel | CameraMode::Armory => {
            let dodge_x = match state.dodge {
                Some(dir) if state.dodge_timer > 0.0 => {
                    let u = (state.dodge_timer / DODGE_SECS).clamp(0.0, 1.0);
                    let arc = (u * PI).sin();
                    let sign = if dir == DodgeDir::Left { -1.0 } else { 1.0 };
                    sign * 0.85 * arc
                }
                _ => 0.0,
            };
            let clash_zoom = if state.boss_state == BossState::Clash {
                -0.42
            } else {
                0.0
            };
            let shake = state.camera_shake * 0.075;
            let shake_x = (t * 62.0).sin() * shake;
            let shake_y = (t * 77.0).cos() * shake * 0.7;
            let breath = (t * 1.4).sin() * 0.02;
            let eye = Vec3::new(
                cam_x + dodge_x * 0.48 + shake_x,
                cam_y + shake_y + breath,
                (cam_z + clash_zoom).max(1.55),
            );
            let target = Vec3::new(target_x + dodge_x * 0.20, target_y, boss_z);
            CameraPose { eye, target, fov_deg: 48.0 + fov_boost }
        }
    }
}

pub fn build_duel_frame(inputs: &DuelRenderInputs<'_>) -> FrameScene {
    let state = inputs.state;
    let t = state.elapsed;
    let boss_h = inputs.boss_body.map(|b| b.height_m).unwrap_or(1.8) * state.boss_stats.scale;
    let boss_z = boss_duel_z(inputs.boss_body, state.boss_stats.scale);
    let target_y = (boss_h * 0.58).clamp(1.12, 2.75);
    let dodge_x = match state.dodge {
        Some(dir) if state.dodge_timer > 0.0 => {
            let u = (state.dodge_timer / DODGE_SECS).clamp(0.0, 1.0);
            let arc = (u * PI).sin();
            let sign = if dir == DodgeDir::Left { -1.0 } else { 1.0 };
            sign * 0.85 * arc
        }
        _ => 0.0,
    };

    let cam = compute_camera_pose(inputs);
    let view = Mat4::look_at_rh(cam.eye, cam.target, Vec3::new(0.0, 1.0, 0.0));
    // Far plane = 4000m so real UE3 SM_ShaneSky_01 sky domes (rad ~1125m-1800m) are NEVER clipped!
    let proj = Mat4::perspective_rh(cam.fov_deg.to_radians(), inputs.aspect, 0.10, 4000.0);
    let view_proj = proj.mul(view);

    let mut draws = Vec::with_capacity(160);

    // 1. Real UE3 Arena + SkyDome (linear color space; outdoor bright daylight vs indoor torchlit citadel)
    let is_outdoor = inputs.arena.map(|a| a.is_outdoor).unwrap_or(true);
    let mut key_dir = if is_outdoor {
        Vec3::new(-0.35, 0.72, -0.58).normalize_or_zero().0
    } else {
        Vec3::new(0.42, 0.78, 0.46).normalize_or_zero().0
    };
    let mut key_col = if is_outdoor {
        [1.45, 1.32, 1.10]
    } else {
        [1.15, 0.98, 0.80]
    };
    // Linear fog colors (sRGB-encoded to bright blue-silver sky ~#82a2b8 outdoors, atmospheric slate indoors)
    let fog_color = if is_outdoor {
        [0.22, 0.34, 0.44]
    } else {
        [0.015, 0.019, 0.028]
    };
    let ambient_boost = if is_outdoor { 1.25 } else { 0.85 };
    let mut point_lights = Vec::new();

    if let Some(arena) = inputs.arena {
        if let Some(dl) = arena.dir_light {
            key_dir = dl.dir;
            let boost = if is_outdoor { 1.25 } else { 1.0 };
            key_col = [
                (dl.color[0] * boost).clamp(0.65, 1.75),
                (dl.color[1] * boost).clamp(0.62, 1.65),
                (dl.color[2] * boost).clamp(0.58, 1.65),
            ];
        }
        point_lights = arena.point_lights.clone();
        for ad in &arena.draws {
            let model = arena.stage_transform.mul(ad.model);
            for sec in &ad.sections {
                if draws.len() >= MAX_DRAWS - 48 {
                    break;
                }
                draws.push(DrawCall {
                    mesh_handle: ad.mesh_handle,
                    first_index: sec.first_index,
                    index_count: sec.index_count,
                    diffuse_tex: sec.diffuse_tex,
                    normal_tex: sec.normal_tex,
                    model,
                    tint: [1.0, 1.0, 1.0, 1.0],
                    spec_color: sec.spec_color,
                    spec_power: sec.spec_power,
                    emissive: if sec.blend == BlendMode::Additive {
                        0.85
                    } else {
                        sec.emissive
                    },
                    unlit: sec.unlit,
                    blend: sec.blend,
                });
            }
        }
    } else {
        draws.push(DrawCall {
            mesh_handle: VFX_FALLBACK_FLOOR,
            first_index: 0,
            index_count: 6,
            diffuse_tex: TEX_WHITE,
            normal_tex: TEX_FLAT_NORMAL,
            model: Mat4::IDENTITY,
            tint: [1.0, 1.0, 1.0, 1.0],
            spec_color: [0.25, 0.25, 0.28],
            spec_power: 16.0,
            emissive: 0.0,
            unlit: false,
            blend: BlendMode::Opaque,
        });
    }

    // Add warm sun-bounce / dramatic rim lights so Titan & Siris armor pop clearly against the sky
    if point_lights.len() < 2 {
        point_lights.push(ScenePointLight {
            pos: [2.4, 2.8, 2.2],
            radius: 14.0,
            color: if is_outdoor { [1.15, 1.02, 0.85] } else { [1.1, 0.72, 0.42] },
        });
        point_lights.push(ScenePointLight {
            pos: [-2.8, 3.2, -2.6],
            radius: 15.0,
            color: if is_outdoor { [1.25, 1.15, 0.95] } else { [0.42, 0.58, 0.95] },
        });
    }

    // 2. Ground contact shadow discs under Titan and Siris
    let shadow_r = (0.88 * state.boss_stats.scale).clamp(0.75, 2.2);
    draws.push(DrawCall {
        mesh_handle: VFX_SHADOW_DISC,
        first_index: 0,
        index_count: 16 * 3,
        diffuse_tex: TEX_WHITE,
        normal_tex: TEX_FLAT_NORMAL,
        model: Mat4::translation(Vec3::new(-0.24, 0.0, boss_z))
            .mul(Mat4::scale(Vec3::new(shadow_r, 1.0, shadow_r))),
        tint: [0.02, 0.02, 0.04, 0.48],
        spec_color: [0.0, 0.0, 0.0],
        spec_power: 4.0,
        emissive: 0.0,
        unlit: false,
        blend: BlendMode::Translucent,
    });

    // 3. Real Animated Titan + Boss Weapon + Boss Shield (facing straight toward Hero/Camera!)
    let boss_model = boss_world_model(inputs.boss_body, state.boss_stats.scale);
    let hurt = state.boss_hurt_flash;
    let boss_tint = [
        1.0 + hurt * 0.5,
        1.0 - hurt * 0.35,
        1.0 - hurt * 0.4,
        1.0,
    ];
    let boss_emissive = if state.boss_state == BossState::Staggered {
        0.14 + 0.07 * (t * 8.0).sin().abs()
    } else {
        hurt * 0.4
    };

    for part in [inputs.boss_body, inputs.boss_weapon, inputs.boss_shield]
        .into_iter()
        .flatten()
    {
        for sec in &part.sections {
            if draws.len() >= MAX_DRAWS {
                break;
            }
            draws.push(DrawCall {
                mesh_handle: part.gpu_handle,
                first_index: sec.first_index,
                index_count: sec.index_count,
                diffuse_tex: sec.diffuse_tex,
                normal_tex: sec.normal_tex,
                model: boss_model,
                tint: boss_tint,
                spec_color: sec.spec_color,
                spec_power: sec.spec_power,
                emissive: boss_emissive.max(sec.emissive),
                unlit: sec.unlit,
                blend: sec.blend,
            });
        }
    }

    // 4. Real 3D Animated Foreground Hero (Siris in Armor, Helmet, Sword & Shield facing the Titan!)
    let show_hero = matches!(
        inputs.mode,
        CameraMode::Duel | CameraMode::BossIntro | CameraMode::VictoryPan
    ) || (inputs.mode == CameraMode::Explore && inputs.explore_step >= 1 && inputs.explore_pan_t > 0.2);
    if show_hero {
        let is_clash = state.boss_state == BossState::Clash;
        let hero_model = hero_duel_model_for(
            inputs.hero_armor,
            inputs.boss_body,
            state.boss_stats.scale,
            inputs.aspect,
            dodge_x,
            is_clash,
        );
        let (hx, hz) = duel_hero_xz(boss_h, boss_z, inputs.aspect, dodge_x, is_clash);
        let h_hurt = state.player_hurt_flash;
        let hero_tint = [
            1.0 + h_hurt * 0.45,
            1.0 - h_hurt * 0.3,
            1.0 - h_hurt * 0.3,
            1.0,
        ];
        if draws.len() < MAX_DRAWS {
            draws.push(DrawCall {
                mesh_handle: VFX_SHADOW_DISC,
                first_index: 0,
                index_count: 16 * 3,
                diffuse_tex: TEX_WHITE,
                normal_tex: TEX_FLAT_NORMAL,
                model: Mat4::translation(Vec3::new(hx, 0.0, hz))
                    .mul(Mat4::scale(Vec3::new(0.72, 1.0, 0.72))),
                tint: [0.02, 0.02, 0.04, 0.45],
                spec_color: [0.0; 3],
                spec_power: 4.0,
                emissive: 0.0,
                unlit: false,
                blend: BlendMode::Translucent,
            });
        }
        for part in [
            inputs.hero_armor,
            inputs.hero_helmet,
            inputs.hero_sword,
            inputs.hero_shield,
        ]
        .into_iter()
        .flatten()
        {
            for sec in &part.sections {
                if draws.len() >= MAX_DRAWS {
                    break;
                }
                draws.push(DrawCall {
                    mesh_handle: part.gpu_handle,
                    first_index: sec.first_index,
                    index_count: sec.index_count,
                    diffuse_tex: sec.diffuse_tex,
                    normal_tex: sec.normal_tex,
                    model: hero_model,
                    tint: hero_tint,
                    spec_color: sec.spec_color,
                    spec_power: sec.spec_power,
                    emissive: (h_hurt * 0.35).max(sec.emissive),
                    unlit: sec.unlit,
                    blend: sec.blend,
                });
            }
        }
    }

    // 5. Player 3D Slash Ribbon (subtle depth accent synced with 2D curved VFX canvas trail)
    if inputs.mode == CameraMode::Duel && state.slash_timer > 0.0 {
        if let Some(dir) = state.slash_dir {
            let u = (state.slash_timer / SLASH_VISUAL_SECS).clamp(0.0, 1.0);
            let angle = -(dir as i8 as f32) * FRAC_PI_4;
            let ribbon_model = Mat4::translation(Vec3::new(-0.15 + dodge_x * 0.3, target_y, boss_z + 0.95))
                .mul(Mat4::rotation_z(angle))
                .mul(Mat4::scale(Vec3::new(1.05, 1.05, 1.0)));
            draws.push(DrawCall {
                mesh_handle: VFX_SLASH_RIBBON,
                first_index: 0,
                index_count: 12 * 4 * 6,
                diffuse_tex: TEX_WHITE,
                normal_tex: TEX_FLAT_NORMAL,
                model: ribbon_model,
                tint: [1.0, 0.92, 0.68, u * 0.7],
                spec_color: [1.0, 1.0, 1.0],
                spec_power: 16.0,
                emissive: 1.8,
                unlit: true,
                blend: BlendMode::Additive,
            });
        }
    }

    // 6. 3D Parry / Clash / Magic Starburst Spark Accent
    let burst = state.parry_flash.max(state.magic_flash);
    if inputs.mode == CameraMode::Duel && burst > 0.02 {
        let burst_col = if state.magic_flash > state.parry_flash {
            [state.magic_color[0], state.magic_color[1], state.magic_color[2], burst * 0.85]
        } else {
            [1.0, 0.90, 0.52, burst * 0.85]
        };
        let sp_scale = 0.65 + (1.0 - burst) * 1.25;
        let spark_model = Mat4::translation(Vec3::new(-0.1, target_y, boss_z + 0.95))
            .mul(Mat4::rotation_z(t * 6.0))
            .mul(Mat4::scale(Vec3::new(sp_scale, sp_scale, sp_scale)));
        draws.push(DrawCall {
            mesh_handle: VFX_PARRY_SPARK,
            first_index: 0,
            index_count: 8 * 2 * 6,
            diffuse_tex: TEX_WHITE,
            normal_tex: TEX_FLAT_NORMAL,
            model: spark_model,
            tint: burst_col,
            spec_color: [1.0, 1.0, 1.0],
            spec_power: 16.0,
            emissive: 2.2,
            unlit: true,
            blend: BlendMode::Additive,
        });
    }

    let flash_tint = if state.parry_flash > 0.01 {
        [1.0, 0.88, 0.45, state.parry_flash * 0.7]
    } else if state.magic_flash > 0.01 {
        [
            state.magic_color[0],
            state.magic_color[1],
            state.magic_color[2],
            state.magic_flash * 0.65,
        ]
    } else if state.player_hurt_flash > 0.01 {
        [0.95, 0.14, 0.16, state.player_hurt_flash * 0.85]
    } else {
        [0.0, 0.0, 0.0, 0.0]
    };

    FrameScene {
        view_proj,
        camera_pos: cam.eye.0,
        key_light_dir: key_dir,
        key_light_color: key_col,
        fog_color,
        ambient_boost,
        point_lights,
        flash_tint,
        draws,
    }
}

/// 3D Turntable Armory preview showing the Hero in real equipped Armor, Helmet, Sword, and Shield!
pub fn build_armory_frame(
    aspect: f32,
    yaw_rad: f32,
    arena: Option<&LoadedArena>,
    hero_parts: &[Option<&SkinnedPart>],
) -> FrameScene {
    let hero_h = hero_parts
        .first()
        .and_then(|p| *p)
        .map(|p| p.height_m)
        .unwrap_or(1.75);
    let min_y = hero_parts
        .first()
        .and_then(|p| *p)
        .map(|p| -p.min_y_m)
        .unwrap_or(0.0);

    // On desktop, offset Siris left to clear the right-hand drawer; on portrait mobile, center Siris in the top 42% above the bottom sheet!
    let p = portrait_factor(aspect);
    let cam_pos = Vec3::new(0.65 * (1.0 - p), hero_h * (0.62 - 0.04 * p), 2.85 + p * 0.95);
    let cam_target = Vec3::new(0.42 * (1.0 - p), hero_h * (0.52 - 0.34 * p), 0.0);
    let view = Mat4::look_at_rh(cam_pos, cam_target, Vec3::new(0.0, 1.0, 0.0));
    let proj = Mat4::perspective_rh((46.0 + p * 14.0).to_radians(), aspect, 0.10, 4000.0);

    let is_outdoor = arena.map(|a| a.is_outdoor).unwrap_or(true);
    let mut draws = Vec::with_capacity(64);
    if let Some(arena) = arena {
        for ad in &arena.draws {
            let model = arena.stage_transform.mul(ad.model);
            for sec in &ad.sections {
                if draws.len() >= MAX_DRAWS - 16 {
                    break;
                }
                draws.push(DrawCall {
                    mesh_handle: ad.mesh_handle,
                    first_index: sec.first_index,
                    index_count: sec.index_count,
                    diffuse_tex: sec.diffuse_tex,
                    normal_tex: sec.normal_tex,
                    model,
                    tint: if sec.unlit { [0.85, 0.85, 0.9, 1.0] } else { [0.7, 0.72, 0.78, 1.0] },
                    spec_color: sec.spec_color,
                    spec_power: sec.spec_power,
                    emissive: 0.0,
                    unlit: sec.unlit,
                    blend: sec.blend,
                });
            }
        }
    } else {
        draws.push(DrawCall {
            mesh_handle: VFX_FALLBACK_FLOOR,
            first_index: 0,
            index_count: 6,
            diffuse_tex: TEX_WHITE,
            normal_tex: TEX_FLAT_NORMAL,
            model: Mat4::IDENTITY,
            tint: [0.8, 0.8, 0.85, 1.0],
            spec_color: [0.25, 0.25, 0.28],
            spec_power: 16.0,
            emissive: 0.0,
            unlit: false,
            blend: BlendMode::Opaque,
        });
    }

    draws.push(DrawCall {
        mesh_handle: VFX_SHADOW_DISC,
        first_index: 0,
        index_count: 16 * 3,
        diffuse_tex: TEX_WHITE,
        normal_tex: TEX_FLAT_NORMAL,
        model: Mat4::scale(Vec3::new(0.75, 1.0, 0.75)),
        tint: [0.02, 0.02, 0.04, 0.55],
        spec_color: [0.0; 3],
        spec_power: 4.0,
        emissive: 0.0,
        unlit: false,
        blend: BlendMode::Translucent,
    });

    let hero_model = Mat4::translation(Vec3::new(0.0, min_y, 0.0))
        .mul(Mat4::rotation_y(yaw_rad.rem_euclid(TAU)));
    for part in hero_parts.iter().flatten() {
        for sec in &part.sections {
            draws.push(DrawCall {
                mesh_handle: part.gpu_handle,
                first_index: sec.first_index,
                index_count: sec.index_count,
                diffuse_tex: sec.diffuse_tex,
                normal_tex: sec.normal_tex,
                model: hero_model,
                tint: [1.04, 1.02, 1.0, 1.0],
                spec_color: sec.spec_color,
                spec_power: sec.spec_power,
                emissive: 0.04_f32.max(sec.emissive),
                unlit: sec.unlit,
                blend: sec.blend,
            });
        }
    }

    FrameScene {
        view_proj: proj.mul(view),
        camera_pos: cam_pos.0,
        key_light_dir: Vec3::new(0.5, 0.75, 0.55).normalize_or_zero().0,
        key_light_color: [1.35, 1.24, 1.10],
        fog_color: if is_outdoor { [0.22, 0.34, 0.44] } else { [0.015, 0.019, 0.028] },
        ambient_boost: if is_outdoor { 1.2 } else { 0.9 },
        point_lights: vec![
            ScenePointLight {
                pos: [2.2, 2.2, 2.4],
                radius: 10.0,
                color: [1.1, 0.85, 0.58],
            },
            ScenePointLight {
                pos: [-2.4, 2.0, -1.6],
                radius: 10.0,
                color: [0.48, 0.68, 1.0],
            },
        ],
        flash_tint: [0.0; 4],
        draws,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign::{BossCombatStats, PlayerCombatStats};
    use crate::combat::{BossAnimClips, CombatState};
    use crate::game_data::{BossArchetype, ElementKind, SpellKind};

    #[test]
    fn test_vfx_meshes_arena_normalization_camera_modes_and_projection() {
        let vfx = build_vfx_meshes();
        assert_eq!(vfx.len(), 4);
        for m in &vfx {
            assert!(!m.vertices.is_empty() && !m.indices.is_empty());
            assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
        }

        let xf = compute_arena_stage_transform([58.8, -340.5, 336.0], -350.0);
        let p = xf.transform_point(Vec3::new(58.8, -350.0, 336.0));
        assert!(p.x().abs() < 1e-4 && p.y().abs() < 1e-4 && p.z().abs() < 1e-4);

        let st = CombatState::new(
            PlayerCombatStats {
                level: 1,
                max_hp: 150.0,
                attack: 22.0,
                shield_max: 100.0,
                magic: 24.0,
                element: ElementKind::None,
                spell: SpellKind::Heal,
            },
            BossCombatStats {
                id: "6ft_SnS_DarkLord".into(),
                name: "The God King".into(),
                level: 10,
                max_hp: 500.0,
                damage: 28.0,
                shield_damage: 5.0,
                anim_speed: 1.0,
                scale: 1.15,
                archetype: BossArchetype::SixFootSnS,
                music_track: "Boss4A.mp3".into(),
            },
            BossAnimClips::fallback(),
        );

        for aspect in [16.0 / 9.0, 390.0 / 844.0] {
            for mode in [
                CameraMode::TitlePan,
                CameraMode::Prologue,
                CameraMode::Explore,
                CameraMode::BossIntro,
                CameraMode::Duel,
                CameraMode::VictoryPan,
            ] {
                let frame = build_duel_frame(&DuelRenderInputs {
                    state: &st,
                    mode,
                    phase_time: 1.2,
                    explore_step: 1,
                    explore_pan_t: 0.4,
                    look_yaw: 0.15,
                    look_pitch: -0.05,
                    aspect,
                    arena: None,
                    boss_body: None,
                    boss_weapon: None,
                    boss_shield: None,
                    hero_armor: None,
                    hero_helmet: None,
                    hero_sword: None,
                    hero_shield: None,
                });
                assert!(!frame.draws.is_empty());
                assert!(frame.view_proj.0.iter().flatten().all(|v| v.is_finite()));
                // Boss center in front of camera projects cleanly onto visible screen area on BOTH desktop and portrait mobile!
                let proj = project_world_to_screen(frame.view_proj, [-0.18, 1.1, -0.95]);
                assert_eq!(proj[2], 1.0, "mode {mode:?} aspect {aspect:.2} should see boss");
                assert!(proj[0] > 0.1 && proj[0] < 0.9, "mode {mode:?} aspect {aspect:.2} u={}", proj[0]);
                assert!(proj[1] > 0.1 && proj[1] < 0.9, "mode {mode:?} aspect {aspect:.2} v={}", proj[1]);
            }

            let armory = build_armory_frame(aspect, 0.5, None, &[]);
            assert!(!armory.draws.is_empty());
        }
        assert!(MAX_DRAWS >= 1024);
    }
}
