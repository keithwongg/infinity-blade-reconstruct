use std::f32::consts::FRAC_PI_4;

use crate::campaign::{BossCombatStats, PlayerCombatStats};
use crate::game_data::SpellKind;
use crate::ue3::anim::{AnimNotifyKind, ParsedAnimSequence, ParsedAnimSet};

const MAX_DT: f32 = 0.05;
const MIN_SWIPE_PX: f32 = 24.0;

pub(crate) const DODGE_SECS: f32 = 0.56;
const DODGE_COOLDOWN_SECS: f32 = 0.62;
const SWIPE_RECOVERY_SECS: f32 = 0.30;

const INITIAL_IDLE_SECS: f32 = 0.50;
const IDLE_SECS: f32 = 0.32;
const INTRO_SECS: f32 = 2.2;
const CLASH_SECS: f32 = 2.6;
const PARRY_STAGGER_SECS: f32 = 2.2;
const CLASH_WIN_STAGGER_SECS: f32 = 2.8;
const DODGE_BREAK_STAGGER_SECS: f32 = 2.0;
const BLOCK_BREAK_STAGGER_SECS: f32 = 1.8;
const SUPER_STAGGER_SECS: f32 = 2.4;

const PARRY_HITSTOP_SECS: f32 = 0.09;
const MEGA_HITSTOP_SECS: f32 = 0.06;
pub(crate) const SLASH_VISUAL_SECS: f32 = 0.22;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i8)]
pub enum SwipeDir {
    Right = 0,
    DownRight = 1,
    Down = 2,
    DownLeft = 3,
    Left = 4,
    UpLeft = 5,
    Up = 6,
    UpRight = 7,
}

impl SwipeDir {
    pub fn from_delta(dx: f32, dy: f32) -> Option<Self> {
        if !dx.is_finite() || !dy.is_finite() || dx * dx + dy * dy < MIN_SWIPE_PX * MIN_SWIPE_PX {
            return None;
        }
        let octant = ((dy.atan2(dx) / FRAC_PI_4).round() as i32).rem_euclid(8);
        Some(match octant {
            0 => Self::Right,
            1 => Self::DownRight,
            2 => Self::Down,
            3 => Self::DownLeft,
            4 => Self::Left,
            5 => Self::UpLeft,
            6 => Self::Up,
            _ => Self::UpRight,
        })
    }

    pub fn is_counter_combo(self, prev: Self) -> bool {
        let diff = (self as i8 - prev as i8).abs();
        diff.min(8 - diff) >= 2
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DodgeDir {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttackKind {
    /// UE3 `Attack_Small_Left*`: blade sweeps right→left across screen (`←`). Parry against it by swiping right (`→`).
    SwingRightToLeft,
    /// UE3 `Attack_Small_Right*`: blade sweeps left→right across screen (`→`). Parry against it by swiping left (`←`).
    SwingLeftToRight,
    /// UE3 `Attack_Small_Center*`: overhead downward chop (`↓`). Parry against it by swiping up (`↑`).
    OverheadSlam,
    /// UE3 `Attack_Small_Down*`: rising upward slash (`↑`). Parry against it by swiping down (`↓`).
    RisingSlash,
    /// UE3 `Attack_Big_*` / `Attack_Super`: unblockable heavy strike; must dodge.
    UnblockableHeavy,
}

impl AttackKind {
    pub fn parry_matches(self, dir: SwipeDir) -> bool {
        match self {
            Self::SwingRightToLeft => {
                matches!(dir, SwipeDir::Right | SwipeDir::UpRight | SwipeDir::DownRight)
            }
            Self::SwingLeftToRight => {
                matches!(dir, SwipeDir::Left | SwipeDir::UpLeft | SwipeDir::DownLeft)
            }
            Self::OverheadSlam => {
                matches!(dir, SwipeDir::Up | SwipeDir::UpLeft | SwipeDir::UpRight)
            }
            Self::RisingSlash => {
                matches!(dir, SwipeDir::Down | SwipeDir::DownLeft | SwipeDir::DownRight)
            }
            Self::UnblockableHeavy => false,
        }
    }

    pub fn is_blockable(self) -> bool {
        !matches!(self, Self::UnblockableHeavy)
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::SwingRightToLeft => "PARRY →",
            Self::SwingLeftToRight => "PARRY ←",
            Self::OverheadSlam => "PARRY ↑",
            Self::RisingSlash => "PARRY ↓",
            Self::UnblockableHeavy => "DODGE!",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::SwingRightToLeft => "parry_right",
            Self::SwingLeftToRight => "parry_left",
            Self::OverheadSlam => "parry_up",
            Self::RisingSlash => "parry_down",
            Self::UnblockableHeavy => "unblockable",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AttackClip {
    pub clip_name: String,
    pub kind: AttackKind,
    pub duration: f32,
    pub parry_start: f32,
    pub parry_end: f32,
    pub impact_time: f32,
    pub damage_mult: f32,
}

#[derive(Debug, Clone)]
pub struct BossAnimClips {
    pub idle: String,
    pub waiting: String,
    pub intro: String,
    pub clash_win: String,
    pub clash_lose: String,
    pub stagger_enter: String,
    pub stagger_loop: String,
    pub parried_left: String,
    pub parried_right: String,
    pub parried_center: String,
    pub hit_left: String,
    pub hit_right: String,
    pub hit_big: String,
    pub block: String,
    pub death: String,
    pub attacks: Vec<AttackClip>,
}

impl BossAnimClips {
    pub fn fallback() -> Self {
        Self {
            idle: "Move_Stance".into(),
            waiting: "Waiting_Stance".into(),
            intro: "Intro".into(),
            clash_win: "SwordGrind_PlayerWinning".into(),
            clash_lose: "SwordGrind_BossWinning".into(),
            stagger_enter: "React_Dizzy_Start".into(),
            stagger_loop: "Move_Stance_Dizzy".into(),
            parried_left: "React_Parried_Left".into(),
            parried_right: "React_Parried_Right".into(),
            parried_center: "React_Parried_Center".into(),
            hit_left: "React_Small_Left".into(),
            hit_right: "React_Small_Right".into(),
            hit_big: "React_Big_Center".into(),
            block: "Block_Center".into(),
            death: "Death".into(),
            attacks: vec![
                AttackClip {
                    clip_name: "Attack_Small_Left".into(),
                    kind: AttackKind::SwingRightToLeft,
                    duration: 1.7,
                    parry_start: 0.35,
                    parry_end: 0.69,
                    impact_time: 0.69,
                    damage_mult: 1.0,
                },
                AttackClip {
                    clip_name: "Attack_Small_Right".into(),
                    kind: AttackKind::SwingLeftToRight,
                    duration: 1.7,
                    parry_start: 0.35,
                    parry_end: 0.69,
                    impact_time: 0.69,
                    damage_mult: 1.0,
                },
                AttackClip {
                    clip_name: "Attack_Small_Center".into(),
                    kind: AttackKind::OverheadSlam,
                    duration: 1.7,
                    parry_start: 0.38,
                    parry_end: 0.72,
                    impact_time: 0.72,
                    damage_mult: 1.1,
                },
                AttackClip {
                    clip_name: "Attack_Small_Down".into(),
                    kind: AttackKind::RisingSlash,
                    duration: 1.7,
                    parry_start: 0.34,
                    parry_end: 0.68,
                    impact_time: 0.68,
                    damage_mult: 1.0,
                },
                AttackClip {
                    clip_name: "Attack_Big_Center".into(),
                    kind: AttackKind::UnblockableHeavy,
                    duration: 2.7,
                    parry_start: 0.74,
                    parry_end: 1.08,
                    impact_time: 1.08,
                    damage_mult: 1.4,
                },
            ],
        }
    }

    pub fn from_anim_set(anim_set: &ParsedAnimSet) -> Self {
        let pick = |candidates: &[&str], default: &str| -> String {
            for c in candidates {
                if let Some(seq) = anim_set.find_sequence(c) {
                    return seq.name.clone();
                }
            }
            default.to_owned()
        };

        let mut attacks = Vec::new();
        for seq in &anim_set.sequences {
            if let Some(clip) = classify_attack_sequence(seq) {
                attacks.push(clip);
            }
        }
        // Keep a well-paced, varied rotation of directional + heavy attacks.
        attacks.sort_by(|a, b| a.clip_name.cmp(&b.clip_name));
        let curated = curate_attack_rotation(&attacks);

        Self {
            idle: pick(&["Move_Stance", "Move_Stance_GuardUp", "Move_Stance_GuardDown"], "Move_Stance"),
            waiting: pick(&["Waiting_Stance", "Waiting_Stance_02", "Move_Stance"], "Move_Stance"),
            intro: pick(&["Intro", "Intro_02", "Intro_Walk", "Move_Stance"], "Intro"),
            clash_win: pick(&["SwordGrind_PlayerWinning", "Block_Center", "Move_Stance"], "SwordGrind_PlayerWinning"),
            clash_lose: pick(&["SwordGrind_BossWinning", "Block_Center", "Move_Stance"], "SwordGrind_BossWinning"),
            stagger_enter: pick(&["React_Dizzy_Start", "Move_Stance_Dizzy"], "React_Dizzy_Start"),
            stagger_loop: pick(&["Move_Stance_Dizzy", "Move_Stance"], "Move_Stance_Dizzy"),
            parried_left: pick(&["React_Parried_Left", "Attack_Parried_Left", "React_Dizzy_Start"], "React_Parried_Left"),
            parried_right: pick(&["React_Parried_Right", "Attack_Parried_Right", "React_Dizzy_Start"], "React_Parried_Right"),
            parried_center: pick(&["React_Parried_Center", "React_Parried_Down", "React_Dizzy_Start"], "React_Parried_Center"),
            hit_left: pick(&["React_Small_Left", "React_Small_Center"], "React_Small_Left"),
            hit_right: pick(&["React_Small_Right", "React_Small_Center"], "React_Small_Right"),
            hit_big: pick(&["React_Big_Center", "React_Big_Left", "React_Big_Down"], "React_Big_Center"),
            block: pick(&["Block_Center", "React_Blocked_Center", "Block_Left"], "Block_Center"),
            death: pick(&["Death", "Death_Fall", "Death_Universal"], "Death"),
            attacks: if curated.is_empty() {
                Self::fallback().attacks
            } else {
                curated
            },
        }
    }
}

fn classify_attack_sequence(seq: &ParsedAnimSequence) -> Option<AttackClip> {
    let lower = seq.name.to_ascii_lowercase();
    if !lower.starts_with("attack_") || lower.contains("parried") || lower.contains("special") {
        return None;
    }
    let is_big = lower.contains("big") || lower.contains("super");
    let kind = if is_big {
        AttackKind::UnblockableHeavy
    } else if lower.contains("left") {
        AttackKind::SwingRightToLeft
    } else if lower.contains("right") {
        AttackKind::SwingLeftToRight
    } else if lower.contains("center") {
        AttackKind::OverheadSlam
    } else if lower.contains("down") {
        AttackKind::RisingSlash
    } else {
        return None;
    };

    let duration = if seq.duration.is_finite() && seq.duration >= 0.4 {
        seq.duration.min(3.5)
    } else {
        1.7
    };

    let mut parry_start: Option<f32> = None;
    let mut parry_end: Option<f32> = None;
    let mut hit_reaction: Option<f32> = None;

    for n in &seq.notifies {
        if let AnimNotifyKind::Script(ref s) = n.kind {
            if s.eq_ignore_ascii_case("ParryStart") && parry_start.is_none() {
                parry_start = Some(n.time);
            } else if s.eq_ignore_ascii_case("ParryEnd") {
                parry_end = Some(n.time);
            } else if s.eq_ignore_ascii_case("EnemyStartHitReaction") && hit_reaction.is_none() {
                hit_reaction = Some(n.time);
            }
        }
    }

    // Non-heavy UE3 clips without ParryStart (e.g. kicks/shield bashes) are not parryable blade swings.
    if !is_big && parry_start.is_none() && !seq.notifies.is_empty() {
        return None;
    }

    // Authentic UE3 notifies mark ParryStart (~0.20s before hit) and EnemyStartHitReaction (exact impact).
    // Open the playable parry window slightly ahead of ParryStart (~0.14s) and close it right on impact!
    let raw_ps = parry_start
        .filter(|t| t.is_finite() && *t > 0.12 && *t < duration * 0.80)
        .unwrap_or(duration * 0.30);
    let raw_imp = hit_reaction
        .or(parry_end)
        .filter(|t| t.is_finite() && *t > raw_ps + 0.08 && *t < duration * 0.92)
        .unwrap_or((raw_ps + 0.22).min(duration * 0.88));
    let ps = (raw_ps - 0.14).max(0.20).min(raw_imp - 0.22);
    let imp = raw_imp.max(ps + 0.28).min(duration * 0.92);
    let pe = parry_end
        .filter(|t| t.is_finite() && *t >= ps + 0.20 && *t <= imp)
        .unwrap_or(imp);

    Some(AttackClip {
        clip_name: seq.name.clone(),
        kind,
        duration,
        parry_start: ps,
        parry_end: pe,
        impact_time: imp,
        damage_mult: if is_big { 1.35 } else { 1.0 },
    })
}

fn curate_attack_rotation(all: &[AttackClip]) -> Vec<AttackClip> {
    let pick_kind = |k: AttackKind, skip: usize| {
        all.iter().filter(|a| a.kind == k).nth(skip).cloned()
    };
    let mut out = Vec::new();
    for (k, skip) in [
        (AttackKind::SwingRightToLeft, 0),
        (AttackKind::SwingLeftToRight, 0),
        (AttackKind::OverheadSlam, 0),
        (AttackKind::UnblockableHeavy, 0),
        (AttackKind::SwingLeftToRight, 1),
        (AttackKind::RisingSlash, 0),
        (AttackKind::SwingRightToLeft, 1),
        (AttackKind::UnblockableHeavy, 1),
    ] {
        if let Some(c) = pick_kind(k, skip) {
            out.push(c);
        }
    }
    if out.is_empty() {
        all.iter().take(6).cloned().collect()
    } else {
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BossState {
    Intro,
    Idle,
    Telegraph,
    Strike,
    Clash,
    Recovery,
    Staggered,
    Defeated,
}

impl BossState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Intro => "Intro",
            Self::Idle => "Idle",
            Self::Telegraph => "Telegraph",
            Self::Strike => "Strike",
            Self::Clash => "Clash",
            Self::Recovery => "Recovery",
            Self::Staggered => "Staggered",
            Self::Defeated => "Defeated",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FightOutcome {
    Ongoing,
    Victory,
    Defeat,
}

impl FightOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ongoing => "Ongoing",
            Self::Victory => "Victory",
            Self::Defeat => "Defeat",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CombatEvent {
    Slash,
    Hit,
    MegaHit,
    UltraHit,
    GuardClang,
    PerfectParry,
    Blocked,
    ShieldBreak,
    Dodged,
    PlayerHit,
    BossStaggered,
    SwordClash,
    ClashWin,
    SuperCast,
    MagicCast,
    BossVictory,
    PlayerDefeat,
}

impl CombatEvent {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Slash => "Slash",
            Self::Hit => "Hit",
            Self::MegaHit => "MegaHit",
            Self::UltraHit => "UltraHit",
            Self::GuardClang => "GuardClang",
            Self::PerfectParry => "PerfectParry",
            Self::Blocked => "Blocked",
            Self::ShieldBreak => "ShieldBreak",
            Self::Dodged => "Dodged",
            Self::PlayerHit => "PlayerHit",
            Self::BossStaggered => "BossStaggered",
            Self::SwordClash => "SwordClash",
            Self::ClashWin => "ClashWin",
            Self::SuperCast => "SuperCast",
            Self::MagicCast => "MagicCast",
            Self::BossVictory => "BossVictory",
            Self::PlayerDefeat => "PlayerDefeat",
        }
    }
}

#[derive(Debug, Clone)]
pub struct CombatState {
    pub boss_stats: BossCombatStats,
    pub player_stats: PlayerCombatStats,
    pub clips: BossAnimClips,

    pub boss_hp: f32,
    pub player_hp: f32,
    pub shield: f32,
    pub blocking: bool,
    pub shield_broken_timer: f32,
    pub dodge: Option<DodgeDir>,
    pub dodge_timer: f32,
    pub dodge_cooldown: f32,
    pub dodge_chain: u8,
    pub block_chain: u8,
    pub combo_count: u32,
    pub super_charge: f32,
    pub magic_charge: f32,
    pub magic_flash: f32,
    pub magic_color: [f32; 3],

    pub slash_timer: f32,
    pub slash_dir: Option<SwipeDir>,
    pub hitstop: f32,
    pub camera_shake: f32,
    pub parry_flash: f32,
    pub player_hurt_flash: f32,
    pub boss_hurt_flash: f32,

    pub boss_state: BossState,
    pub current_attack: AttackClip,
    pub active_clip: String,
    pub clip_time: f32,
    pub clip_looping: bool,
    pub hero_clip: String,
    pub hero_clip_time: f32,
    pub hero_clip_looping: bool,
    hero_action_timer: f32,
    pub outcome: FightOutcome,
    pub callout: &'static str,
    pub callout_timer: f32,
    pub elapsed: f32,
    pub clash_meter: f32,

    state_timer: f32,
    stagger_total: f32,
    parry_count: u32,
    strike_resolved: bool,
    parry_locked: bool,
    swipe_cooldown: f32,
    attack_seq: usize,
    combo_attacks_left: u8,
    last_combo_dir: Option<SwipeDir>,
    hit_react_timer: f32,
    events: Vec<CombatEvent>,
}

impl CombatState {
    pub fn new(
        player_stats: PlayerCombatStats,
        boss_stats: BossCombatStats,
        clips: BossAnimClips,
    ) -> Self {
        let first_attack = clips
            .attacks
            .first()
            .cloned()
            .unwrap_or_else(|| BossAnimClips::fallback().attacks.remove(0));
        let idle_clip = clips.idle.clone();
        Self {
            boss_hp: boss_stats.max_hp,
            player_hp: player_stats.max_hp,
            shield: player_stats.shield_max,
            boss_stats,
            player_stats,
            clips,
            blocking: false,
            shield_broken_timer: 0.0,
            dodge: None,
            dodge_timer: 0.0,
            dodge_cooldown: 0.0,
            dodge_chain: 0,
            block_chain: 0,
            combo_count: 0,
            super_charge: 0.0,
            magic_charge: 0.0,
            magic_flash: 0.0,
            magic_color: [0.4, 0.75, 1.0],
            slash_timer: 0.0,
            slash_dir: None,
            hitstop: 0.0,
            camera_shake: 0.0,
            parry_flash: 0.0,
            player_hurt_flash: 0.0,
            boss_hurt_flash: 0.0,
            boss_state: BossState::Idle,
            current_attack: first_attack,
            active_clip: idle_clip,
            clip_time: 0.0,
            clip_looping: true,
            hero_clip: "Move_Stance".into(),
            hero_clip_time: 0.0,
            hero_clip_looping: true,
            hero_action_timer: 0.0,
            outcome: FightOutcome::Ongoing,
            callout: "",
            callout_timer: 0.0,
            elapsed: 0.0,
            clash_meter: 0.5,
            state_timer: INITIAL_IDLE_SECS,
            stagger_total: PARRY_STAGGER_SECS,
            parry_count: 0,
            strike_resolved: false,
            parry_locked: false,
            swipe_cooldown: 0.0,
            attack_seq: 0,
            combo_attacks_left: 0,
            last_combo_dir: None,
            hit_react_timer: 0.0,
            events: Vec::new(),
        }
    }

    pub fn set_clips(&mut self, clips: BossAnimClips) {
        let idle = clips.idle.clone();
        if let Some(first) = clips.attacks.first() {
            self.current_attack = first.clone();
        }
        self.clips = clips;
        if self.boss_state == BossState::Idle {
            self.active_clip = idle;
            self.clip_time = 0.0;
            self.clip_looping = true;
        }
    }

    pub fn start_intro(&mut self) {
        self.boss_state = BossState::Intro;
        self.state_timer = INTRO_SECS;
        self.active_clip = self.clips.intro.clone();
        self.clip_time = 0.0;
        self.clip_looping = false;
    }

    pub fn set_waiting_pose(&mut self) {
        self.active_clip = self.clips.waiting.clone();
        self.clip_looping = true;
    }

    pub fn heal_player(&mut self, amount: f32) {
        if amount.is_finite() && amount > 0.0 {
            self.player_hp = (self.player_hp + amount).min(self.player_stats.max_hp);
        }
    }

    fn resolve_clash_win(&mut self) {
        self.hitstop = self.hitstop.max(PARRY_HITSTOP_SECS);
        self.parry_flash = 1.0;
        self.boss_hurt_flash = 1.0;
        self.camera_shake = 0.65;
        self.super_charge = (self.super_charge + 35.0).min(100.0);
        self.events.push(CombatEvent::ClashWin);
        let dmg = self.player_stats.attack * 1.4;
        self.apply_boss_damage(dmg);
        if self.outcome == FightOutcome::Ongoing {
            let react = self.clips.hit_big.clone();
            self.enter_staggered(CLASH_WIN_STAGGER_SECS, "CLASH BREAK!", &react);
        }
    }

    pub fn on_clash_tap(&mut self) {
        if self.outcome != FightOutcome::Ongoing || self.boss_state != BossState::Clash {
            return;
        }
        self.clash_meter = (self.clash_meter + 0.14).clamp(0.0, 1.0);
        self.parry_flash = self.parry_flash.max(0.45);
        self.camera_shake = self.camera_shake.max(0.28);
        self.hero_action_timer = 0.0;
        let want_hero = if self.clash_meter >= 0.45 {
            "SwordGrind_PlayerWinning"
        } else {
            "SwordGrind_BossWinning"
        };
        if self.hero_clip != want_hero {
            self.set_hero_clip(want_hero, true, 0.0);
        }
        self.events.push(CombatEvent::GuardClang);
        if self.clash_meter >= 0.99 {
            self.resolve_clash_win();
        }
    }

    pub fn stagger_fraction(&self) -> f32 {
        if self.boss_state == BossState::Staggered && self.stagger_total > 1e-4 {
            (self.state_timer / self.stagger_total).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    pub fn tick_idle(&mut self, dt: f32) {
        let dt = clamp_dt(dt);
        self.elapsed += dt;
        self.clip_time += dt * self.boss_stats.anim_speed;
        self.hero_clip_time += dt;
        self.camera_shake = (self.camera_shake - dt * 2.4).max(0.0);
        self.parry_flash = (self.parry_flash - dt * 3.2).max(0.0);
        self.player_hurt_flash = (self.player_hurt_flash - dt * 3.0).max(0.0);
        self.boss_hurt_flash = (self.boss_hurt_flash - dt * 3.8).max(0.0);
        self.magic_flash = (self.magic_flash - dt * 2.2).max(0.0);
        if self.dodge_timer > 0.0 {
            self.dodge_timer = (self.dodge_timer - dt).max(0.0);
            if self.dodge_timer == 0.0 {
                self.dodge = None;
            }
        }
    }

    pub fn step(&mut self, dt: f32) {
        let dt = clamp_dt(dt);
        if dt == 0.0 {
            return;
        }
        self.elapsed += dt;

        self.camera_shake = (self.camera_shake - dt * 2.4).max(0.0);
        self.parry_flash = (self.parry_flash - dt * 3.2).max(0.0);
        self.player_hurt_flash = (self.player_hurt_flash - dt * 3.0).max(0.0);
        self.boss_hurt_flash = (self.boss_hurt_flash - dt * 3.8).max(0.0);
        self.magic_flash = (self.magic_flash - dt * 2.2).max(0.0);
        if self.slash_timer > 0.0 {
            self.slash_timer = (self.slash_timer - dt).max(0.0);
            if self.slash_timer == 0.0 {
                self.slash_dir = None;
            }
        }
        if self.callout_timer > 0.0 {
            self.callout_timer = (self.callout_timer - dt).max(0.0);
            if self.callout_timer == 0.0 {
                self.callout = "";
            }
        }

        if self.outcome != FightOutcome::Ongoing {
            self.hitstop = (self.hitstop - dt).max(0.0);
            self.clip_time += dt * self.boss_stats.anim_speed;
            self.hero_clip_time += dt;
            if self.dodge_timer > 0.0 {
                self.dodge_timer = (self.dodge_timer - dt).max(0.0);
                if self.dodge_timer == 0.0 {
                    self.dodge = None;
                }
            }
            return;
        }

        let sim_dt = if self.hitstop > 0.0 {
            if dt <= self.hitstop {
                self.hitstop -= dt;
                return;
            }
            let rem = dt - self.hitstop;
            self.hitstop = 0.0;
            rem
        } else {
            dt
        };

        self.hero_clip_time += sim_dt;

        // Return Siris smoothly back to stance/block/clash once one-shot hero action finishes
        if self.hero_action_timer > 0.0 {
            self.hero_action_timer = (self.hero_action_timer - sim_dt).max(0.0);
            if self.hero_action_timer == 0.0 {
                if self.boss_state == BossState::Clash {
                    let want = if self.clash_meter >= 0.45 {
                        "SwordGrind_PlayerWinning"
                    } else {
                        "SwordGrind_BossWinning"
                    };
                    self.set_hero_clip(want, true, 0.0);
                } else if self.blocking {
                    self.set_hero_clip("Block_Loop", true, 0.0);
                } else {
                    self.set_hero_clip("Move_Stance", true, 0.0);
                }
            }
        } else if self.boss_state == BossState::Clash {
            let want = if self.clash_meter >= 0.45 {
                "SwordGrind_PlayerWinning"
            } else {
                "SwordGrind_BossWinning"
            };
            if self.hero_clip != want {
                self.set_hero_clip(want, true, 0.0);
            }
        } else if self.dodge_timer > 0.0 {
            let want = match self.dodge {
                Some(DodgeDir::Left) => "Dodge_Left_Loop",
                _ => "Dodge_Right_Loop",
            };
            if self.hero_clip != want {
                self.set_hero_clip(want, true, 0.0);
            }
        } else if self.blocking {
            if self.hero_clip != "Block_Loop" {
                self.set_hero_clip("Block_Loop", true, 0.0);
            }
        } else if self.hero_clip != "Move_Stance" {
            self.set_hero_clip("Move_Stance", true, 0.0);
        }

        // Authentic APK MaxMagicTime=60s -> MinMagicTime=10s scaled by Magic stat (no mid-fight shield regen!)
        let magic_cd = (60.0 - (self.player_stats.magic * 0.5).min(50.0)).max(10.0);
        self.magic_charge = (self.magic_charge + (100.0 / magic_cd) * sim_dt).min(100.0);

        if self.dodge_timer > 0.0 {
            self.dodge_timer = (self.dodge_timer - sim_dt).max(0.0);
            if self.dodge_timer == 0.0 {
                self.dodge = None;
            }
        }
        self.dodge_cooldown = (self.dodge_cooldown - sim_dt).max(0.0);
        self.swipe_cooldown = (self.swipe_cooldown - sim_dt).max(0.0);

        if self.shield <= 0.0 {
            self.blocking = false;
        }

        self.advance_boss(sim_dt);
    }

    pub fn on_swipe(&mut self, dx: f32, dy: f32) {
        if self.outcome != FightOutcome::Ongoing || self.boss_state == BossState::Intro {
            return;
        }
        let Some(dir) = SwipeDir::from_delta(dx, dy) else {
            return;
        };

        if self.boss_state == BossState::Clash {
            self.on_clash_tap();
            return;
        }

        // Cannot slash or fish for parries while mid-dodge, holding block, or still in swing recovery.
        // Once the boss is Staggered (e.g. after a Dodge Break), allow immediate counter-slashes!
        if self.boss_state == BossState::Staggered {
            self.dodge_timer = 0.0;
            self.dodge = None;
            self.blocking = false;
            self.swipe_cooldown = 0.0;
        } else if self.dodge_timer > 0.0 || self.blocking || self.swipe_cooldown > 0.0 {
            return;
        } else {
            self.swipe_cooldown = SWIPE_RECOVERY_SECS;
        }

        self.slash_timer = SLASH_VISUAL_SECS;
        self.slash_dir = Some(dir);
        let slash_clip = match dir {
            SwipeDir::Left | SwipeDir::UpLeft | SwipeDir::DownLeft => "Attack_Small_Left_Mid",
            SwipeDir::Right | SwipeDir::UpRight | SwipeDir::DownRight => "Attack_Small_Right_Mid",
            SwipeDir::Up => "Attack_Small_Center_Mid",
            SwipeDir::Down => "Attack_Small_Down_Mid",
        };
        self.set_hero_clip(slash_clip, false, 0.48);
        self.events.push(CombatEvent::Slash);

        // One committed directional parry attempt per incoming Strike window (must swipe AGAINST the blade).
        if self.boss_state == BossState::Strike && !self.strike_resolved {
            if !self.parry_locked && self.current_attack.kind.parry_matches(dir) {
                self.strike_resolved = true;
                self.parry_locked = true;
                self.swipe_cooldown = 0.0;
                self.parry_count = self.parry_count.saturating_add(1);
                self.hitstop = self.hitstop.max(PARRY_HITSTOP_SECS);
                self.parry_flash = 1.0;
                self.camera_shake = self.camera_shake.max(0.48);
                self.super_charge = (self.super_charge + 18.0).min(100.0);
                self.magic_charge = (self.magic_charge + 5.0).min(100.0);
                self.events.push(CombatEvent::PerfectParry);
                let parry_hero = match self.current_attack.kind {
                    AttackKind::SwingRightToLeft => "Parry_Small_Left",
                    AttackKind::SwingLeftToRight => "Parry_Small_Right",
                    _ => "Parry_Small_Center",
                };
                self.set_hero_clip(parry_hero, false, 0.55);

                // Trigger authentic Infinity Blade Sword Clash on every 3rd parry!
                if self.parry_count >= 3 && self.parry_count.is_multiple_of(3) {
                    self.boss_state = BossState::Clash;
                    self.state_timer = CLASH_SECS;
                    self.clash_meter = 0.45;
                    self.active_clip = self.clips.clash_win.clone();
                    self.clip_time = 0.0;
                    self.clip_looping = true;
                    self.set_hero_clip("SwordGrind_PlayerWinning", true, 0.0);
                    self.set_callout("SWORD CLASH! TAP FAST!", CLASH_SECS);
                    self.events.push(CombatEvent::SwordClash);
                    return;
                }

                let react_clip = match self.current_attack.kind {
                    AttackKind::SwingRightToLeft => self.clips.parried_left.clone(),
                    AttackKind::SwingLeftToRight => self.clips.parried_right.clone(),
                    _ => self.clips.parried_center.clone(),
                };
                self.enter_staggered(PARRY_STAGGER_SECS, "PERFECT PARRY!", &react_clip);
                return;
            }

            // Wrong angle or attempting to parry an unblockable burns the parry attempt for this strike.
            self.parry_locked = true;
            if !self.current_attack.kind.is_blockable() {
                self.set_callout("DODGE ONLY!", 0.55);
            } else {
                self.set_callout("WRONG ANGLE!", 0.55);
            }
            self.events.push(CombatEvent::GuardClang);
            return;
        }

        if self.boss_state == BossState::Staggered {
            self.combo_count = match self.last_combo_dir {
                Some(prev) if dir.is_counter_combo(prev) => self.combo_count.saturating_add(1),
                _ => 1,
            };
            self.last_combo_dir = Some(dir);

            let is_ultra = self.combo_count >= 5 && self.combo_count.is_multiple_of(5);
            let is_mega = !is_ultra && (self.combo_count == 4 || self.combo_count.is_multiple_of(3));
            let mult = if is_ultra {
                3.0
            } else if self.combo_count == 4 {
                2.5
            } else if is_mega {
                2.0
            } else {
                1.0
            };
            let dmg = self.player_stats.attack * mult;
            self.super_charge = (self.super_charge + 6.0).min(100.0);
            self.boss_hurt_flash = 1.0;

            // Play real directional hit reaction animation on the boss!
            let react = if is_ultra || is_mega {
                self.clips.hit_big.clone()
            } else if matches!(dir, SwipeDir::Left | SwipeDir::UpLeft | SwipeDir::DownLeft) {
                self.clips.hit_left.clone()
            } else {
                self.clips.hit_right.clone()
            };
            self.active_clip = react;
            self.clip_time = 0.0;
            self.clip_looping = false;
            self.hit_react_timer = 0.35;

            if is_ultra {
                self.hitstop = self.hitstop.max(MEGA_HITSTOP_SECS * 1.4);
                self.camera_shake = self.camera_shake.max(0.55);
                self.set_hero_clip("Attack_Big_Center", false, 0.62);
                self.set_callout("ULTRA HIT!", 0.9);
                self.events.push(CombatEvent::UltraHit);
            } else if is_mega {
                self.hitstop = self.hitstop.max(MEGA_HITSTOP_SECS);
                self.camera_shake = self.camera_shake.max(0.4);
                self.set_hero_clip("Attack_Big_Left", false, 0.56);
                self.set_callout("MEGA HIT!", 0.75);
                self.events.push(CombatEvent::MegaHit);
            } else {
                self.camera_shake = self.camera_shake.max(0.18);
                self.events.push(CombatEvent::Hit);
            }
            self.apply_boss_damage(dmg);
            return;
        }

        if self.boss_state == BossState::Telegraph {
            self.set_callout("TOO EARLY!", 0.45);
        } else {
            self.set_callout("CLANG!", 0.45);
        }
        self.events.push(CombatEvent::GuardClang);
    }

    pub fn on_dodge(&mut self, dir: DodgeDir) {
        if self.outcome != FightOutcome::Ongoing
            || matches!(self.boss_state, BossState::Intro | BossState::Clash)
            || self.dodge_cooldown > 0.0
        {
            return;
        }
        self.dodge = Some(dir);
        self.dodge_timer = DODGE_SECS;
        self.dodge_cooldown = DODGE_COOLDOWN_SECS;
        self.blocking = false;
        self.set_hero_clip(
            if dir == DodgeDir::Left {
                "Dodge_Left_Loop"
            } else {
                "Dodge_Right_Loop"
            },
            true,
            0.0,
        );
    }

    pub fn set_block(&mut self, active: bool) {
        if self.outcome != FightOutcome::Ongoing
            || matches!(self.boss_state, BossState::Intro | BossState::Clash)
        {
            self.blocking = false;
            return;
        }
        self.blocking = active
            && self.shield > 0.0
            && self.shield_broken_timer <= 0.0
            && self.dodge_timer <= 0.0;
    }

    pub fn trigger_super(&mut self) -> bool {
        if self.outcome != FightOutcome::Ongoing
            || self.boss_state == BossState::Intro
            || self.super_charge < 100.0
        {
            return false;
        }
        self.super_charge = 0.0;
        self.hitstop = self.hitstop.max(PARRY_HITSTOP_SECS);
        self.parry_flash = 1.0;
        self.boss_hurt_flash = 1.0;
        self.camera_shake = 0.6;
        self.events.push(CombatEvent::SuperCast);
        self.set_hero_clip("Attack_ShieldBash", false, 0.85);
        let dmg = self.player_stats.attack * 2.5;
        self.apply_boss_damage(dmg);
        if self.outcome == FightOutcome::Ongoing {
            let react = self.clips.hit_big.clone();
            self.enter_staggered(SUPER_STAGGER_SECS, "SUPER STRIKE!", &react);
        }
        true
    }

    pub fn cast_magic(&mut self) -> bool {
        if self.outcome != FightOutcome::Ongoing
            || self.boss_state == BossState::Intro
            || self.magic_charge < 100.0
        {
            return false;
        }
        self.magic_charge = 0.0;
        self.magic_flash = 1.0;
        self.events.push(CombatEvent::MagicCast);
        self.set_hero_clip("Magic_Attack_Start", false, 0.85);

        match self.player_stats.spell {
            SpellKind::Heal => {
                self.magic_color = [0.28, 0.95, 0.52];
                let heal = self.player_stats.max_hp * 0.35 + self.player_stats.magic * 0.65;
                self.player_hp = (self.player_hp + heal).min(self.player_stats.max_hp);
                self.set_callout("HEAL!", 0.95);
            }
            SpellKind::ShieldRestore => {
                self.magic_color = [0.42, 0.78, 1.0];
                self.shield = self.player_stats.shield_max;
                self.shield_broken_timer = 0.0;
                self.set_callout("AEGIS SHIELD!", 0.95);
            }
            SpellKind::Fireball | SpellKind::Freeze | SpellKind::Shock | SpellKind::Poison => {
                self.magic_color = match self.player_stats.spell {
                    SpellKind::Fireball => [1.0, 0.38, 0.12],
                    SpellKind::Freeze => [0.45, 0.85, 1.0],
                    SpellKind::Shock => [0.85, 0.72, 1.0],
                    _ => [0.32, 0.92, 0.28],
                };
                self.camera_shake = 0.45;
                self.boss_hurt_flash = 1.0;
                let dmg = self.player_stats.magic * 2.2;
                self.apply_boss_damage(dmg);
                if self.outcome == FightOutcome::Ongoing {
                    let react = self.clips.stagger_enter.clone();
                    self.enter_staggered(2.0, "MAGIC BREAK!", &react);
                }
            }
        }
        true
    }

    pub fn drain_events(&mut self) -> Vec<CombatEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn telegraph_progress(&self) -> f32 {
        if self.boss_state == BossState::Telegraph && self.current_attack.parry_start > 1e-4 {
            (self.clip_time / self.current_attack.parry_start).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    pub fn strike_progress(&self) -> f32 {
        let span = (self.current_attack.impact_time - self.current_attack.parry_start).max(1e-4);
        if self.boss_state == BossState::Strike {
            ((self.clip_time - self.current_attack.parry_start) / span).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    fn combo_len(&self) -> u8 {
        let base = match self.boss_stats.archetype {
            crate::game_data::BossArchetype::SixFootSnS => 2,
            crate::game_data::BossArchetype::TenFootSnS => 3,
            crate::game_data::BossArchetype::TenFootDual => 4,
            crate::game_data::BossArchetype::FifteenFoot2H => 2,
        };
        let bonus = if self.boss_stats.level >= 50 {
            2
        } else if self.boss_stats.level >= 15 {
            1
        } else {
            0
        };
        (base + bonus).min(5)
    }

    fn advance_boss(&mut self, dt: f32) {
        if self.boss_state == BossState::Defeated {
            self.clip_time += dt * self.boss_stats.anim_speed;
            return;
        }
        let anim_dt = dt * self.boss_stats.anim_speed;
        self.clip_time += anim_dt;

        match self.boss_state {
            BossState::Intro => {
                self.state_timer = (self.state_timer - dt).max(0.0);
                if self.state_timer == 0.0 {
                    self.enter_idle(INITIAL_IDLE_SECS);
                }
            }
            BossState::Idle => {
                self.state_timer = (self.state_timer - dt).max(0.0);
                if self.state_timer == 0.0 {
                    self.combo_attacks_left = self.combo_len().saturating_sub(1);
                    self.start_next_attack();
                }
            }
            BossState::Telegraph => {
                if self.clip_time >= self.current_attack.parry_start {
                    self.boss_state = BossState::Strike;
                    self.strike_resolved = false;
                }
            }
            BossState::Strike => {
                if !self.strike_resolved && self.clip_time >= self.current_attack.impact_time {
                    self.resolve_strike();
                    if self.boss_state != BossState::Strike || self.outcome != FightOutcome::Ongoing
                    {
                        return;
                    }
                    self.boss_state = BossState::Recovery;
                }
            }
            BossState::Clash => {
                self.state_timer = (self.state_timer - dt).max(0.0);
                self.clash_meter = (self.clash_meter - dt * 0.22).clamp(0.0, 1.0);
                let want_clip = if self.clash_meter >= 0.45 {
                    &self.clips.clash_win
                } else {
                    &self.clips.clash_lose
                };
                if &self.active_clip != want_clip {
                    self.active_clip = want_clip.clone();
                }
                if self.state_timer == 0.0 || self.clash_meter <= 0.01 {
                    if self.clash_meter >= 0.55 {
                        self.resolve_clash_win();
                    } else {
                        self.events.push(CombatEvent::PlayerHit);
                        self.apply_player_damage(self.boss_stats.damage * 0.85);
                        if self.outcome == FightOutcome::Ongoing {
                            self.enter_idle(IDLE_SECS);
                        }
                    }
                }
            }
            BossState::Recovery => {
                if self.clip_time >= self.current_attack.duration {
                    if self.combo_attacks_left > 0 {
                        self.combo_attacks_left -= 1;
                        self.start_next_attack();
                    } else {
                        self.enter_idle(IDLE_SECS);
                    }
                }
            }
            BossState::Staggered => {
                self.state_timer = (self.state_timer - dt).max(0.0);
                if self.hit_react_timer > 0.0 {
                    self.hit_react_timer = (self.hit_react_timer - dt).max(0.0);
                    if self.hit_react_timer == 0.0 {
                        self.active_clip = self.clips.stagger_loop.clone();
                        self.clip_time = 0.0;
                        self.clip_looping = true;
                    }
                }
                if self.state_timer == 0.0 {
                    self.combo_count = 0;
                    self.last_combo_dir = None;
                    self.dodge_chain = 0;
                    self.block_chain = 0;
                    self.enter_idle(IDLE_SECS);
                }
            }
            BossState::Defeated => {}
        }
    }

    fn resolve_strike(&mut self) {
        self.strike_resolved = true;

        if self.dodge_timer > 0.0 {
            self.block_chain = 0;
            self.dodge_chain = self.dodge_chain.saturating_add(1);
            self.super_charge = (self.super_charge + 10.0).min(100.0);
            self.magic_charge = (self.magic_charge + 3.0).min(100.0);
            self.events.push(CombatEvent::Dodged);
            if self.current_attack.kind == AttackKind::UnblockableHeavy
                || self.dodge_chain >= self.combo_len()
            {
                let react = self.clips.stagger_enter.clone();
                self.enter_staggered(DODGE_BREAK_STAGGER_SECS, "DODGE BREAK!", &react);
            } else {
                self.set_callout("DODGED!", 0.55);
            }
            return;
        }

        if self.blocking && self.shield_broken_timer <= 0.0 && self.current_attack.kind.is_blockable() {
            self.dodge_chain = 0;
            // Authentic APK discrete shield points: no mid-fight regen; God King & Zero drain 5 per block!
            let cost = self.boss_stats.shield_damage.max(1.0);
            self.shield = (self.shield - cost).max(0.0);
            self.magic_charge = (self.magic_charge + 3.0).min(100.0);
            if self.shield <= 0.0 {
                self.shield = 0.0;
                self.blocking = false;
                self.shield_broken_timer = 9999.0;
                self.block_chain = 0;
                self.events.push(CombatEvent::ShieldBreak);
                self.set_callout("SHIELD BREAK!", 0.9);
                self.apply_player_damage(self.boss_stats.damage * 0.5);
            } else {
                self.camera_shake = self.camera_shake.max(0.2);
                self.block_chain = self.block_chain.saturating_add(1);
                self.set_hero_clip("Block_Center", false, 0.36);
                self.events.push(CombatEvent::Blocked);
                if self.block_chain > self.combo_len() {
                    let react = self.clips.block.clone();
                    self.enter_staggered(BLOCK_BREAK_STAGGER_SECS, "BLOCK BREAK!", &react);
                } else {
                    self.set_callout("BLOCKED", 0.5);
                }
            }
            return;
        }

        self.dodge_chain = 0;
        self.block_chain = 0;
        self.events.push(CombatEvent::PlayerHit);
        self.apply_player_damage(self.boss_stats.damage * self.current_attack.damage_mult);
    }

    fn apply_boss_damage(&mut self, dmg: f32) {
        self.boss_hp = (self.boss_hp - dmg).max(0.0);
        if self.boss_hp <= 0.0 {
            self.boss_hp = 0.0;
            self.boss_state = BossState::Defeated;
            self.outcome = FightOutcome::Victory;
            self.blocking = false;
            self.active_clip = self.clips.death.clone();
            self.clip_time = 0.0;
            self.clip_looping = false;
            self.set_hero_clip("Move_Stance", true, 0.0);
            self.set_callout("VICTORY!", 2.0);
            self.events.push(CombatEvent::BossVictory);
        }
    }

    fn apply_player_damage(&mut self, dmg: f32) {
        self.player_hp = (self.player_hp - dmg).max(0.0);
        self.player_hurt_flash = 1.0;
        self.camera_shake = self.camera_shake.max(0.55);
        if self.player_hp <= 0.0 {
            self.player_hp = 0.0;
            self.outcome = FightOutcome::Defeat;
            self.blocking = false;
            self.set_hero_clip("Death_Right", false, 0.0);
            self.set_callout("DEFEAT", 2.0);
            self.events.push(CombatEvent::PlayerDefeat);
        } else {
            self.set_hero_clip("React_Small_Left", false, 0.45);
        }
    }

    fn set_hero_clip(&mut self, clip: &str, looping: bool, action_secs: f32) {
        self.hero_clip = clip.to_owned();
        self.hero_clip_time = 0.0;
        self.hero_clip_looping = looping;
        self.hero_action_timer = action_secs;
    }

    fn enter_idle(&mut self, duration: f32) {
        self.boss_state = BossState::Idle;
        self.state_timer = duration;
        self.active_clip = self.clips.idle.clone();
        self.clip_time = 0.0;
        self.clip_looping = true;
    }

    fn start_next_attack(&mut self) {
        let idx = self.attack_seq % self.clips.attacks.len().max(1);
        self.attack_seq = self.attack_seq.wrapping_add(1);
        self.current_attack = self
            .clips
            .attacks
            .get(idx)
            .cloned()
            .unwrap_or_else(|| BossAnimClips::fallback().attacks.remove(0));
        self.boss_state = BossState::Telegraph;
        self.strike_resolved = false;
        self.parry_locked = false;
        self.active_clip = self.current_attack.clip_name.clone();
        self.clip_time = 0.0;
        self.clip_looping = false;
    }

    fn enter_staggered(&mut self, duration: f32, callout: &'static str, enter_clip: &str) {
        self.boss_state = BossState::Staggered;
        self.state_timer = duration;
        self.stagger_total = duration.max(0.1);
        self.strike_resolved = true;
        self.parry_locked = false;
        self.swipe_cooldown = 0.0;
        self.combo_count = 0;
        self.last_combo_dir = None;
        self.dodge_chain = 0;
        self.block_chain = 0;
        self.active_clip = enter_clip.to_owned();
        self.clip_time = 0.0;
        self.clip_looping = false;
        self.hit_react_timer = 0.55;
        self.set_callout(callout, 1.0);
        self.events.push(CombatEvent::BossStaggered);
    }

    fn set_callout(&mut self, text: &'static str, duration: f32) {
        self.callout = text;
        self.callout_timer = duration;
    }
}

fn clamp_dt(dt: f32) -> f32 {
    if dt.is_finite() && dt > 0.0 {
        dt.min(MAX_DT)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_data::{BossArchetype, ElementKind};
    use crate::ue3::anim::AnimNotify;

    fn test_player(spell: SpellKind) -> PlayerCombatStats {
        PlayerCombatStats {
            level: 1,
            max_hp: 150.0,
            attack: 25.0,
            shield_max: 100.0,
            magic: 30.0,
            element: ElementKind::Fire,
            spell,
        }
    }

    fn test_boss() -> BossCombatStats {
        BossCombatStats {
            id: "6ft_SnS_IronGuard".into(),
            name: "Iron Guard".into(),
            level: 2,
            max_hp: 500.0,
            damage: 18.0,
            shield_damage: 1.0,
            anim_speed: 1.0,
            scale: 1.15,
            archetype: BossArchetype::SixFootSnS,
            music_track: "Boss1A.mp3".into(),
        }
    }

    fn advance_until(state: &mut CombatState, max_steps: usize, pred: impl Fn(&CombatState) -> bool) -> bool {
        for _ in 0..max_steps {
            if pred(state) {
                return true;
            }
            state.step(0.05);
        }
        pred(state)
    }

    #[test]
    fn test_anim_set_notify_clip_extraction_and_fallback() {
        let aset = ParsedAnimSet {
            name: "TestSet".into(),
            track_bone_names: vec!["Root".into()],
            anim_rotation_only: true,
            use_translation_bones: vec![],
            sequences: vec![
                ParsedAnimSequence {
                    name: "Move_Stance".into(),
                    duration: 2.0,
                    num_frames: 60,
                    tracks: vec![],
                    notifies: vec![],
                },
                ParsedAnimSequence {
                    name: "Attack_Small_Left".into(),
                    duration: 1.7,
                    num_frames: 51,
                    tracks: vec![],
                    notifies: vec![
                        AnimNotify { time: 0.14, duration: 0.0, kind: AnimNotifyKind::Script("AttackCommited".into()) },
                        AnimNotify { time: 0.49, duration: 0.0, kind: AnimNotifyKind::Script("ParryStart".into()) },
                        AnimNotify { time: 0.68, duration: 0.0, kind: AnimNotifyKind::Script("ParryEnd".into()) },
                        AnimNotify { time: 0.69, duration: 0.0, kind: AnimNotifyKind::Script("EnemyStartHitReaction".into()) },
                    ],
                },
                ParsedAnimSequence {
                    name: "Attack_Small_Down_b".into(), // kick/bash without ParryStart -> must be skipped
                    duration: 1.7,
                    num_frames: 51,
                    tracks: vec![],
                    notifies: vec![
                        AnimNotify { time: 0.14, duration: 0.0, kind: AnimNotifyKind::Script("AttackCommited".into()) },
                        AnimNotify { time: 0.67, duration: 0.0, kind: AnimNotifyKind::Script("EnemyStartHitReaction".into()) },
                    ],
                },
                ParsedAnimSequence {
                    name: "Attack_Big_Center".into(),
                    duration: 0.0, // degenerate duration -> safe fallback
                    num_frames: 1,
                    tracks: vec![],
                    notifies: vec![],
                },
            ],
        };
        let clips = BossAnimClips::from_anim_set(&aset);
        assert_eq!(clips.idle, "Move_Stance");
        let left = clips.attacks.iter().find(|a| a.clip_name == "Attack_Small_Left").unwrap();
        assert_eq!(left.kind, AttackKind::SwingRightToLeft);
        assert!((left.parry_start - 0.35).abs() < 1e-4);
        assert!((left.impact_time - 0.69).abs() < 1e-4);
        assert!(clips.attacks.iter().all(|a| a.clip_name != "Attack_Small_Down_b"));
        let big = clips.attacks.iter().find(|a| a.clip_name == "Attack_Big_Center").unwrap();
        assert_eq!(big.kind, AttackKind::UnblockableHeavy);
        assert!(big.duration >= 1.0 && big.parry_end > big.parry_start);
    }

    #[test]
    fn test_parry_combos_mega_ultra_super_and_magic() {
        let mut st = CombatState::new(test_player(SpellKind::Fireball), test_boss(), BossAnimClips::fallback());
        assert!(advance_until(&mut st, 80, |s| s.boss_state == BossState::Strike && s.current_attack.kind == AttackKind::SwingRightToLeft));
        st.drain_events();
        // Attack_Small_Left swings right->left; counter against it by swiping RIGHT (+dx)!
        st.on_swipe(80.0, 0.0);
        assert_eq!(st.boss_state, BossState::Staggered);
        assert!(st.drain_events().contains(&CombatEvent::PerfectParry));
        assert!(st.super_charge > 0.0);

        // 5 alternating swipes -> Hit, Hit, MegaHit, Hit, UltraHit!
        let mut saw_mega = false;
        let mut saw_ultra = false;
        for i in 0..5 {
            let dx = if i % 2 == 0 { 80.0 } else { -80.0 };
            st.on_swipe(dx, 0.0);
            for ev in st.drain_events() {
                if ev == CombatEvent::MegaHit { saw_mega = true; }
                if ev == CombatEvent::UltraHit { saw_ultra = true; }
            }
        }
        assert!(saw_mega && saw_ultra);

        // Super attack at 100% charge
        st.super_charge = 100.0;
        let hp_before = st.boss_hp;
        assert!(st.trigger_super());
        assert!(st.boss_hp < hp_before);
        assert_eq!(st.super_charge, 0.0);

        // Magic Fireball at 100% charge
        st.magic_charge = 100.0;
        let hp_before_m = st.boss_hp;
        assert!(st.cast_magic());
        assert!(st.boss_hp < hp_before_m);

        // Heal ring restores player HP
        let mut heal_st = CombatState::new(test_player(SpellKind::Heal), test_boss(), BossAnimClips::fallback());
        heal_st.player_hp = 50.0;
        heal_st.magic_charge = 100.0;
        assert!(heal_st.cast_magic());
        assert!(heal_st.player_hp > 100.0);
    }

    #[test]
    fn test_parry_direction_anti_spam_and_no_parry_while_dodging() {
        // 1. Directional counter rules strictly match opposite of incoming blade
        assert!(AttackKind::SwingRightToLeft.parry_matches(SwipeDir::Right));
        assert!(!AttackKind::SwingRightToLeft.parry_matches(SwipeDir::Left));
        assert!(AttackKind::SwingLeftToRight.parry_matches(SwipeDir::Left));
        assert!(!AttackKind::SwingLeftToRight.parry_matches(SwipeDir::Right));
        assert!(AttackKind::OverheadSlam.parry_matches(SwipeDir::Up));
        assert!(!AttackKind::OverheadSlam.parry_matches(SwipeDir::Left));
        assert!(!AttackKind::OverheadSlam.parry_matches(SwipeDir::Right));
        assert!(AttackKind::RisingSlash.parry_matches(SwipeDir::Down));
        assert!(!AttackKind::RisingSlash.parry_matches(SwipeDir::Up));

        // 2. Dodging + spamming swipes MUST NOT trigger PerfectParry!
        let mut st = CombatState::new(test_player(SpellKind::Heal), test_boss(), BossAnimClips::fallback());
        assert!(advance_until(&mut st, 80, |s| s.boss_state == BossState::Strike && s.current_attack.kind == AttackKind::SwingRightToLeft));
        st.drain_events();
        st.on_dodge(DodgeDir::Left);
        st.on_swipe(80.0, 0.0);
        st.on_swipe(-80.0, 0.0);
        assert_eq!(st.boss_state, BossState::Strike);
        assert!(!st.drain_events().contains(&CombatEvent::PerfectParry));
        // Strike resolves cleanly as a dodge, never a parry
        assert!(advance_until(&mut st, 20, |s| s.boss_state != BossState::Strike));
        let evs = st.drain_events();
        assert!(evs.contains(&CombatEvent::Dodged));
        assert!(!evs.contains(&CombatEvent::PerfectParry));

        // 3. Swiping the wrong angle during Strike burns the parry attempt (spamming opposite direction fails!)
        let mut st2 = CombatState::new(test_player(SpellKind::Heal), test_boss(), BossAnimClips::fallback());
        assert!(advance_until(&mut st2, 80, |s| s.boss_state == BossState::Strike && s.current_attack.kind == AttackKind::SwingRightToLeft));
        st2.drain_events();
        st2.on_swipe(-80.0, 0.0); // Wrong direction (same as incoming blade!)
        assert_eq!(st2.callout, "WRONG ANGLE!");
        assert_eq!(st2.boss_state, BossState::Strike);
        st2.on_swipe(80.0, 0.0); // Spam correct direction right after -> rejected!
        assert_eq!(st2.boss_state, BossState::Strike);
        assert!(!st2.drain_events().contains(&CombatEvent::PerfectParry));

        // 4. Holding block prevents simultaneous parry swipe
        let mut st3 = CombatState::new(test_player(SpellKind::Heal), test_boss(), BossAnimClips::fallback());
        assert!(advance_until(&mut st3, 80, |s| s.boss_state == BossState::Strike && s.current_attack.kind == AttackKind::SwingRightToLeft));
        st3.drain_events();
        st3.set_block(true);
        st3.on_swipe(80.0, 0.0);
        assert_eq!(st3.boss_state, BossState::Strike);
        assert!(!st3.drain_events().contains(&CombatEvent::PerfectParry));

        // 5. After a Dodge Break enters Staggered, swiping works immediately even while dodge_timer > 0!
        let mut st4 = CombatState::new(test_player(SpellKind::Heal), test_boss(), BossAnimClips::fallback());
        assert!(advance_until(&mut st4, 300, |s| s.boss_state == BossState::Strike && s.current_attack.kind == AttackKind::UnblockableHeavy));
        st4.on_dodge(DodgeDir::Left);
        assert!(advance_until(&mut st4, 40, |s| s.boss_state == BossState::Staggered));
        assert!(st4.dodge_timer > 0.0);
        let hp0 = st4.boss_hp;
        st4.on_swipe(80.0, 0.0);
        assert!(st4.boss_hp < hp0);
        assert_eq!(st4.dodge_timer, 0.0);
    }

    #[test]
    fn test_unblockable_dodge_break_and_shield_break() {
        let mut st = CombatState::new(test_player(SpellKind::ShieldRestore), test_boss(), BossAnimClips::fallback());
        // Wait for UnblockableHeavy
        assert!(advance_until(&mut st, 300, |s| s.boss_state == BossState::Strike && s.current_attack.kind == AttackKind::UnblockableHeavy));
        st.on_dodge(DodgeDir::Left);
        assert!(advance_until(&mut st, 40, |s| s.boss_state == BossState::Staggered));
        assert_eq!(st.callout, "DODGE BREAK!");

        // Shield break (discrete non-regenerating shield drained by boss.shield_damage)
        let mut b = CombatState::new(test_player(SpellKind::ShieldRestore), test_boss(), BossAnimClips::fallback());
        b.shield = 1.0;
        b.set_block(true);
        assert!(advance_until(&mut b, 100, |s| s.shield_broken_timer > 0.0));
        assert_eq!(b.shield, 0.0);
        // Shield does NOT regenerate passively mid-fight
        for _ in 0..20 { b.step(0.05); }
        assert_eq!(b.shield, 0.0);
        // ShieldRestore magic immediately repairs broken shield!
        b.magic_charge = 100.0;
        assert!(b.cast_magic());
        assert_eq!(b.shield_broken_timer, 0.0);
        assert_eq!(b.shield, b.player_stats.shield_max);
    }

    #[test]
    fn test_boss_intro_and_sword_clash_pushback() {
        let mut st = CombatState::new(test_player(SpellKind::Heal), test_boss(), BossAnimClips::fallback());
        st.start_intro();
        assert_eq!(st.boss_state, BossState::Intro);
        // Combat inputs must be ignored during BossState::Intro
        st.super_charge = 100.0;
        st.magic_charge = 100.0;
        assert!(!st.trigger_super());
        assert!(!st.cast_magic());
        st.on_dodge(DodgeDir::Left);
        assert!(st.dodge.is_none());
        st.set_block(true);
        assert!(!st.blocking);
        st.on_swipe(80.0, 0.0);
        assert!(st.drain_events().is_empty());
        assert!(advance_until(&mut st, 80, |s| s.boss_state == BossState::Idle));

        // 3rd parry triggers authentic Sword Clash with SwordGrind hero animation (even when swiping!)
        st.parry_count = 2;
        assert!(advance_until(&mut st, 80, |s| s.boss_state == BossState::Strike && s.current_attack.kind == AttackKind::SwingRightToLeft));
        st.on_swipe(80.0, 0.0);
        assert_eq!(st.boss_state, BossState::Clash);
        assert_eq!(st.hero_clip, "SwordGrind_PlayerWinning");
        st.on_swipe(80.0, 0.0);
        assert_eq!(st.hero_clip, "SwordGrind_PlayerWinning");
        let hp0 = st.boss_hp;
        for _ in 0..6 {
            st.on_clash_tap();
        }
        assert_eq!(st.boss_state, BossState::Staggered);
        assert!(st.boss_hp < hp0);
        assert!(st.stagger_fraction() > 0.5);
        assert!(st.drain_events().contains(&CombatEvent::ClashWin));

        // Immediate dodge right after a swipe must switch hero clip to Dodge_Left_Loop immediately!
        st.on_swipe(80.0, 0.0);
        assert!(st.hero_clip.starts_with("Attack_"));
        st.on_dodge(DodgeDir::Left);
        assert_eq!(st.hero_clip, "Dodge_Left_Loop");
    }
}
