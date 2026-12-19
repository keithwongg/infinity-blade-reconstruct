use crate::math::{Mat4, Quat, Vec3, f16_to_f32};
use crate::ue3::props::{
    get_array, get_bool, get_enum, get_float, get_int, get_name, get_object, parse_object_props,
    parse_struct_props,
};
use crate::ue3::skeletal_mesh::RefBone;
use crate::ue3::{Package, read_fname, to_usize};
use crate::{Error, Reader};

const MAX_TRACKS: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnimNotifyKind {
    Script(String),
    Sound(i32),
    Footstep,
    Other,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AnimNotify {
    pub time: f32,
    pub duration: f32,
    pub kind: AnimNotifyKind,
}

#[derive(Debug, Clone, Default)]
pub struct BoneTrack {
    pub translations: Vec<(f32, Vec3)>,
    pub rotations: Vec<(f32, Quat)>,
}

#[derive(Debug, Clone)]
pub struct ParsedAnimSequence {
    pub name: String,
    pub duration: f32,
    pub num_frames: u32,
    pub tracks: Vec<BoneTrack>,
    pub notifies: Vec<AnimNotify>,
}

#[derive(Debug, Clone)]
pub struct ParsedAnimSet {
    pub name: String,
    pub track_bone_names: Vec<String>,
    pub anim_rotation_only: bool,
    pub use_translation_bones: Vec<String>,
    pub sequences: Vec<ParsedAnimSequence>,
}

impl ParsedAnimSet {
    pub fn find_sequence(&self, name: &str) -> Option<&ParsedAnimSequence> {
        self.sequences
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(name))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeyFormat {
    ConstantKeyLerp,
    VariableKeyLerp,
    PerTrackCompression,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CompFormat {
    None,
    Float96NoW,
    Fixed48NoW,
    IntervalFixed32NoW,
    Fixed32NoW,
    Float32NoW,
    Identity,
}

impl CompFormat {
    fn from_enum(name: Option<&str>) -> Self {
        match name {
            Some("ACF_Float96NoW") => Self::Float96NoW,
            Some("ACF_Fixed48NoW") => Self::Fixed48NoW,
            Some("ACF_IntervalFixed32NoW") => Self::IntervalFixed32NoW,
            Some("ACF_Fixed32NoW") => Self::Fixed32NoW,
            Some("ACF_Float32NoW") => Self::Float32NoW,
            Some("ACF_Identity") => Self::Identity,
            _ => Self::None,
        }
    }

    fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::None,
            1 => Self::Float96NoW,
            2 => Self::Fixed48NoW,
            3 => Self::IntervalFixed32NoW,
            4 => Self::Fixed32NoW,
            5 => Self::Float32NoW,
            _ => Self::Identity,
        }
    }
}

pub fn parse_anim_sets(pkg: &Package, pkg_bytes: &[u8]) -> Result<Vec<ParsedAnimSet>, Error> {
    let mut sets = Vec::new();
    for exp in &pkg.exports {
        if pkg.class_name(exp.class_index)? != "AnimSet" {
            continue;
        }
        let Ok((props, _)) = parse_object_props(pkg, pkg_bytes, exp, false) else {
            continue;
        };
        let track_bone_names = get_array(&props, "TrackBoneNames")
            .and_then(|raw| parse_fname_array(pkg, raw).ok())
            .unwrap_or_default();
        if track_bone_names.is_empty() || track_bone_names.len() > MAX_TRACKS {
            continue;
        }
        let anim_rotation_only = get_bool(&props, "bAnimRotationOnly").unwrap_or(true);
        let use_translation_bones = get_array(&props, "UseTranslationBoneNames")
            .and_then(|raw| parse_fname_array(pkg, raw).ok())
            .unwrap_or_default();
        let seq_refs = get_array(&props, "Sequences")
            .and_then(|raw| parse_i32_array(raw).ok())
            .unwrap_or_default();

        let mut sequences = Vec::with_capacity(seq_refs.len());
        for sref in seq_refs {
            if sref <= 0 {
                continue;
            }
            let sidx = (sref - 1) as usize;
            if let Ok(seq) = parse_anim_sequence(pkg, pkg_bytes, sidx, track_bone_names.len()) {
                sequences.push(seq);
            }
        }
        if !sequences.is_empty() {
            sets.push(ParsedAnimSet {
                name: exp.name.clone(),
                track_bone_names,
                anim_rotation_only,
                use_translation_bones,
                sequences,
            });
        }
    }
    Ok(sets)
}

fn parse_fname_array(pkg: &Package, raw: &[u8]) -> Result<Vec<String>, Error> {
    let mut r = Reader::new(raw);
    let cnt = to_usize(r.read_u32()?)?;
    if cnt > r.remaining() / 8 {
        return Err(Error::new("FName array count exceeds buffer"));
    }
    let mut out = Vec::with_capacity(cnt);
    for _ in 0..cnt {
        out.push(read_fname(&mut r, &pkg.names)?);
    }
    Ok(out)
}

fn parse_i32_array(raw: &[u8]) -> Result<Vec<i32>, Error> {
    let mut r = Reader::new(raw);
    let cnt = to_usize(r.read_u32()?)?;
    if cnt > r.remaining() / 4 {
        return Err(Error::new("i32 array count exceeds buffer"));
    }
    let mut out = Vec::with_capacity(cnt);
    for _ in 0..cnt {
        out.push(r.read_i32()?);
    }
    Ok(out)
}

fn parse_anim_sequence(
    pkg: &Package,
    pkg_bytes: &[u8],
    export_idx: usize,
    num_bones: usize,
) -> Result<ParsedAnimSequence, Error> {
    let export = pkg
        .exports
        .get(export_idx)
        .ok_or_else(|| Error::new("AnimSequence export out of bounds"))?;
    let (_, end) = export.byte_range(pkg_bytes.len())?;
    let (props, after_props) = parse_object_props(pkg, pkg_bytes, export, false)?;

    let name = get_name(&props, "SequenceName")
        .unwrap_or(&export.name)
        .to_owned();
    let duration = get_float(&props, "SequenceLength").unwrap_or(1.0).max(0.0);
    let num_frames = get_int(&props, "NumFrames").unwrap_or(1).max(1) as u32;

    let key_fmt = match get_enum(&props, "KeyEncodingFormat") {
        Some("AKF_PerTrackCompression") => KeyFormat::PerTrackCompression,
        Some("AKF_VariableKeyLerp") => KeyFormat::VariableKeyLerp,
        _ => KeyFormat::ConstantKeyLerp,
    };
    let trn_fmt = CompFormat::from_enum(get_enum(&props, "TranslationCompressionFormat"));
    let rot_fmt = CompFormat::from_enum(get_enum(&props, "RotationCompressionFormat"));

    let cto = get_array(&props, "CompressedTrackOffsets")
        .and_then(|raw| parse_i32_array(raw).ok())
        .unwrap_or_default();

    let notifies = get_array(&props, "Notifies")
        .map(|raw| parse_notifies(pkg, pkg_bytes, raw))
        .unwrap_or_default();

    let mut r = Reader::new(&pkg_bytes[after_props..end]);
    let raw_cnt = r.read_u32()?;
    if raw_cnt > 0 {
        // Cooked Android packages always strip RawAnimData; skip safely if unexpected.
        return Ok(ParsedAnimSequence {
            name,
            duration,
            num_frames,
            tracks: vec![BoneTrack::default(); num_bones],
            notifies,
        });
    }
    let stream_len = to_usize(r.read_u32()?)?;
    let stream = r.read_bytes(stream_len)?;

    let tracks = match key_fmt {
        KeyFormat::PerTrackCompression => decode_per_track(&cto, stream, num_bones, num_frames),
        KeyFormat::ConstantKeyLerp => {
            decode_legacy_tracks(&cto, stream, num_bones, num_frames, trn_fmt, rot_fmt, false)
        }
        KeyFormat::VariableKeyLerp => {
            decode_legacy_tracks(&cto, stream, num_bones, num_frames, trn_fmt, rot_fmt, true)
        }
    };

    Ok(ParsedAnimSequence {
        name,
        duration,
        num_frames,
        tracks,
        notifies,
    })
}

fn parse_notifies(pkg: &Package, pkg_bytes: &[u8], raw: &[u8]) -> Vec<AnimNotify> {
    let mut r = Reader::new(raw);
    let Ok(cnt) = r.read_u32().and_then(to_usize) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(cnt.min(128));
    for _ in 0..cnt {
        let rest = &raw[r.pos()..];
        let Ok((props, consumed)) = parse_struct_props(pkg, rest) else {
            break;
        };
        if r.skip(consumed).is_err() {
            break;
        }
        let time = get_float(&props, "Time").unwrap_or(0.0);
        let duration = get_float(&props, "Duration").unwrap_or(0.0);
        let notify_ref = get_object(&props, "Notify").unwrap_or(0);
        let kind = resolve_notify_kind(pkg, pkg_bytes, notify_ref);
        out.push(AnimNotify {
            time,
            duration,
            kind,
        });
    }
    out
}

fn resolve_notify_kind(pkg: &Package, pkg_bytes: &[u8], obj_ref: i32) -> AnimNotifyKind {
    if obj_ref <= 0 {
        return AnimNotifyKind::Other;
    }
    let Some(exp) = pkg.exports.get((obj_ref - 1) as usize) else {
        return AnimNotifyKind::Other;
    };
    let Ok(cls) = pkg.class_name(exp.class_index) else {
        return AnimNotifyKind::Other;
    };
    match cls {
        "AnimNotify_Script" => {
            if let Ok((props, _)) = parse_object_props(pkg, pkg_bytes, exp, false) {
                if let Some(n) = get_name(&props, "NotifyName") {
                    return AnimNotifyKind::Script(n.to_owned());
                }
            }
            AnimNotifyKind::Other
        }
        "AnimNotify_Sound" => {
            if let Ok((props, _)) = parse_object_props(pkg, pkg_bytes, exp, false) {
                if let Some(cue) = get_object(&props, "SoundCue") {
                    return AnimNotifyKind::Sound(cue);
                }
            }
            AnimNotifyKind::Other
        }
        "AnimNotify_FootStepSound" => AnimNotifyKind::Footstep,
        _ => AnimNotifyKind::Other,
    }
}

fn decode_per_track(
    cto: &[i32],
    stream: &[u8],
    num_bones: usize,
    num_frames: u32,
) -> Vec<BoneTrack> {
    let track_count = (cto.len() / 2).min(num_bones);
    let mut tracks = vec![BoneTrack::default(); num_bones];
    for (i, track) in tracks.iter_mut().enumerate().take(track_count) {
        let to = cto[i * 2];
        let ro = cto[i * 2 + 1];
        if to >= 0 {
            if let Ok(keys) = decode_per_track_trans(stream, to as usize, num_frames) {
                track.translations = keys;
            }
        }
        if ro >= 0 {
            if let Ok(keys) = decode_per_track_rot(stream, ro as usize, num_frames) {
                track.rotations = keys;
            }
        }
    }
    tracks
}

fn align4(r: &mut Reader<'_>) -> Result<(), Error> {
    let rem = r.pos() & 3;
    if rem != 0 {
        r.skip(4 - rem)?;
    }
    Ok(())
}

fn check_key_budget(r: &Reader<'_>, nkeys: usize, min_bytes_per_key: usize) -> Result<(), Error> {
    if min_bytes_per_key == 0 {
        return Ok(());
    }
    if nkeys > r.remaining() / min_bytes_per_key {
        return Err(Error::new(format!(
            "anim key count {nkeys} exceeds remaining {} bytes",
            r.remaining()
        )));
    }
    Ok(())
}

fn read_time_markers(
    r: &mut Reader<'_>,
    nkeys: usize,
    num_frames: u32,
) -> Result<Vec<f32>, Error> {
    align4(r)?;
    let per_key = if num_frames < 256 { 1 } else { 2 };
    check_key_budget(r, nkeys, per_key)?;
    let denom = num_frames.saturating_sub(1).max(1) as f32;
    let mut times = Vec::with_capacity(nkeys);
    if num_frames < 256 {
        for _ in 0..nkeys {
            times.push(f32::from(r.read_u8()?) / denom);
        }
    } else {
        for _ in 0..nkeys {
            times.push(f32::from(r.read_u16()?) / denom);
        }
    }
    Ok(times)
}

fn uniform_time(i: usize, nkeys: usize) -> f32 {
    if nkeys <= 1 {
        0.0
    } else {
        i as f32 / (nkeys - 1) as f32
    }
}

fn decode_per_track_trans(
    stream: &[u8],
    offset: usize,
    num_frames: u32,
) -> Result<Vec<(f32, Vec3)>, Error> {
    if offset + 4 > stream.len() {
        return Err(Error::new("PerTrack trans offset out of bounds"));
    }
    let mut r = Reader::new(&stream[offset..]);
    let hdr = r.read_u32()?;
    let fmt = CompFormat::from_u8(((hdr >> 28) & 0xF) as u8);
    let flags = ((hdr >> 24) & 0xF) as u8;
    let nkeys = (hdr & 0x00FF_FFFF) as usize;
    let has_times = (flags & 0x8) != 0;
    let mask = flags & 0x7;
    if nkeys == 0 || nkeys > 65535 {
        return Ok(Vec::new());
    }

    let active_comps = if mask == 0 { 3usize } else { mask.count_ones() as usize };
    let key_bytes = match fmt {
        CompFormat::Identity => return Ok(Vec::new()),
        CompFormat::None | CompFormat::Float96NoW => active_comps * 4,
        CompFormat::Fixed48NoW => active_comps * 2,
        CompFormat::IntervalFixed32NoW | CompFormat::Fixed32NoW | CompFormat::Float32NoW => 4,
    };
    check_key_budget(&r, nkeys, key_bytes)?;
    let mut vals = Vec::with_capacity(nkeys);
    match fmt {
        CompFormat::Identity => unreachable!(),
        CompFormat::None | CompFormat::Float96NoW => {
            // If mask == 0, UE3 stores all 3 floats; otherwise only active bits.
            let m = if mask == 0 { 7 } else { mask };
            for _ in 0..nkeys {
                let x = if m & 1 != 0 { r.read_f32()? } else { 0.0 };
                let y = if m & 2 != 0 { r.read_f32()? } else { 0.0 };
                let z = if m & 4 != 0 { r.read_f32()? } else { 0.0 };
                vals.push(Vec3::new(x, y, z));
            }
        }
        CompFormat::Fixed48NoW => {
            // PerTrack translation Fixed48 uses 16-bit IEEE half-floats per active component.
            let m = if mask == 0 { 7 } else { mask };
            for _ in 0..nkeys {
                let x = if m & 1 != 0 { f16_to_f32(r.read_u16()?) } else { 0.0 };
                let y = if m & 2 != 0 { f16_to_f32(r.read_u16()?) } else { 0.0 };
                let z = if m & 4 != 0 { f16_to_f32(r.read_u16()?) } else { 0.0 };
                vals.push(Vec3::new(x, y, z));
            }
        }
        CompFormat::IntervalFixed32NoW => {
            let m = if mask == 0 { 7 } else { mask };
            let mut mins = [0.0f32; 3];
            let mut ranges = [0.0f32; 3];
            for c in 0..3 {
                if m & (1 << c) != 0 {
                    mins[c] = r.read_f32()?;
                    ranges[c] = r.read_f32()?;
                }
            }
            for _ in 0..nkeys {
                let pk = r.read_u32()?;
                let xi = ((pk >> 21) & 0x7FF) as f32 / 2047.0;
                let yi = ((pk >> 10) & 0x7FF) as f32 / 2047.0;
                let zi = (pk & 0x3FF) as f32 / 1023.0;
                let x = if m & 1 != 0 { mins[0] + ranges[0] * xi } else { 0.0 };
                let y = if m & 2 != 0 { mins[1] + ranges[1] * yi } else { 0.0 };
                let z = if m & 4 != 0 { mins[2] + ranges[2] * zi } else { 0.0 };
                vals.push(Vec3::new(x, y, z));
            }
        }
        CompFormat::Fixed32NoW | CompFormat::Float32NoW => {
            for _ in 0..nkeys {
                let pk = r.read_u32()?;
                vals.push(unpack_fixed32_vec(pk));
            }
        }
    }

    let times = if has_times && nkeys > 1 {
        read_time_markers(&mut r, nkeys, num_frames)?
    } else {
        (0..nkeys).map(|i| uniform_time(i, nkeys)).collect()
    };

    Ok(times.into_iter().zip(vals).collect())
}

fn decode_per_track_rot(
    stream: &[u8],
    offset: usize,
    num_frames: u32,
) -> Result<Vec<(f32, Quat)>, Error> {
    if offset + 4 > stream.len() {
        return Err(Error::new("PerTrack rot offset out of bounds"));
    }
    let mut r = Reader::new(&stream[offset..]);
    let hdr = r.read_u32()?;
    let fmt = CompFormat::from_u8(((hdr >> 28) & 0xF) as u8);
    let flags = ((hdr >> 24) & 0xF) as u8;
    let nkeys = (hdr & 0x00FF_FFFF) as usize;
    let has_times = (flags & 0x8) != 0;
    let mask = flags & 0x7;
    if nkeys == 0 || nkeys > 65535 {
        return Ok(Vec::new());
    }

    let active_comps = if mask == 0 { 3usize } else { mask.count_ones() as usize };
    let key_bytes = match fmt {
        CompFormat::Identity => return Ok(Vec::new()),
        CompFormat::None => 16,
        CompFormat::Float96NoW => active_comps * 4,
        CompFormat::Fixed48NoW => active_comps * 2,
        CompFormat::IntervalFixed32NoW | CompFormat::Fixed32NoW | CompFormat::Float32NoW => 4,
    };
    check_key_budget(&r, nkeys, key_bytes)?;
    let mut vals = Vec::with_capacity(nkeys);
    match fmt {
        CompFormat::Identity => unreachable!(),
        CompFormat::None => {
            for _ in 0..nkeys {
                let x = r.read_f32()?;
                let y = r.read_f32()?;
                let z = r.read_f32()?;
                let w = r.read_f32()?;
                vals.push(Quat::from_xyzw(x, y, z, w).normalize().conjugate());
            }
        }
        CompFormat::Float96NoW => {
            let m = if mask == 0 { 7 } else { mask };
            for _ in 0..nkeys {
                let x = if m & 1 != 0 { r.read_f32()? } else { 0.0 };
                let y = if m & 2 != 0 { r.read_f32()? } else { 0.0 };
                let z = if m & 4 != 0 { r.read_f32()? } else { 0.0 };
                vals.push(Quat::reconstruct_w(x, y, z).conjugate());
            }
        }
        CompFormat::Fixed48NoW => {
            let m = if mask == 0 { 7 } else { mask };
            for _ in 0..nkeys {
                let x = if m & 1 != 0 { unpack_u16_snorm(r.read_u16()?) } else { 0.0 };
                let y = if m & 2 != 0 { unpack_u16_snorm(r.read_u16()?) } else { 0.0 };
                let z = if m & 4 != 0 { unpack_u16_snorm(r.read_u16()?) } else { 0.0 };
                vals.push(Quat::reconstruct_w(x, y, z).conjugate());
            }
        }
        CompFormat::IntervalFixed32NoW => {
            let m = if mask == 0 { 7 } else { mask };
            let mut mins = [0.0f32; 3];
            let mut ranges = [0.0f32; 3];
            for c in 0..3 {
                if m & (1 << c) != 0 {
                    mins[c] = r.read_f32()?;
                    ranges[c] = r.read_f32()?;
                }
            }
            for _ in 0..nkeys {
                let pk = r.read_u32()?;
                let xi = ((pk >> 21) & 0x7FF) as f32 / 2047.0;
                let yi = ((pk >> 10) & 0x7FF) as f32 / 2047.0;
                let zi = (pk & 0x3FF) as f32 / 1023.0;
                let x = if m & 1 != 0 { mins[0] + ranges[0] * xi } else { 0.0 };
                let y = if m & 2 != 0 { mins[1] + ranges[1] * yi } else { 0.0 };
                let z = if m & 4 != 0 { mins[2] + ranges[2] * zi } else { 0.0 };
                vals.push(Quat::reconstruct_w(x, y, z).conjugate());
            }
        }
        CompFormat::Fixed32NoW => {
            for _ in 0..nkeys {
                let v = unpack_fixed32_vec(r.read_u32()?);
                vals.push(Quat::reconstruct_w(v.x(), v.y(), v.z()).conjugate());
            }
        }
        CompFormat::Float32NoW => {
            for _ in 0..nkeys {
                let v = unpack_float32_vec(r.read_u32()?);
                vals.push(Quat::reconstruct_w(v.x(), v.y(), v.z()).conjugate());
            }
        }
    }

    let times = if has_times && nkeys > 1 {
        read_time_markers(&mut r, nkeys, num_frames)?
    } else {
        (0..nkeys).map(|i| uniform_time(i, nkeys)).collect()
    };

    Ok(times.into_iter().zip(vals).collect())
}

fn decode_legacy_tracks(
    cto: &[i32],
    stream: &[u8],
    num_bones: usize,
    num_frames: u32,
    trn_fmt: CompFormat,
    rot_fmt: CompFormat,
    variable_keys: bool,
) -> Vec<BoneTrack> {
    let track_count = (cto.len() / 4).min(num_bones);
    let mut tracks = vec![BoneTrack::default(); num_bones];
    for (i, track) in tracks.iter_mut().enumerate().take(track_count) {
        let to = cto[i * 4];
        let tn = cto[i * 4 + 1];
        let ro = cto[i * 4 + 2];
        let rn = cto[i * 4 + 3];

        if to >= 0 && tn > 0 && (to as usize) < stream.len() {
            if let Ok(keys) =
                decode_legacy_trans(&stream[to as usize..], tn as usize, num_frames, trn_fmt, variable_keys)
            {
                track.translations = keys;
            }
        }
        if ro >= 0 && rn > 0 && (ro as usize) < stream.len() {
            if let Ok(keys) =
                decode_legacy_rot(&stream[ro as usize..], rn as usize, num_frames, rot_fmt, variable_keys)
            {
                track.rotations = keys;
            }
        }
    }
    tracks
}

fn decode_legacy_trans(
    slice: &[u8],
    nkeys: usize,
    num_frames: u32,
    fmt: CompFormat,
    variable_keys: bool,
) -> Result<Vec<(f32, Vec3)>, Error> {
    let mut r = Reader::new(slice);
    let actual_fmt = if nkeys == 1 { CompFormat::None } else { fmt };
    let key_bytes = match actual_fmt {
        CompFormat::Identity => return Ok(Vec::new()),
        CompFormat::IntervalFixed32NoW => 4,
        _ => 12,
    };
    check_key_budget(&r, nkeys, key_bytes)?;
    let mut vals = Vec::with_capacity(nkeys);
    match actual_fmt {
        CompFormat::Identity => unreachable!(),
        CompFormat::IntervalFixed32NoW => {
            let mins = [r.read_f32()?, r.read_f32()?, r.read_f32()?];
            let ranges = [r.read_f32()?, r.read_f32()?, r.read_f32()?];
            for _ in 0..nkeys {
                let pk = r.read_u32()?;
                let xi = ((pk >> 21) & 0x7FF) as f32 / 2047.0;
                let yi = ((pk >> 10) & 0x7FF) as f32 / 2047.0;
                let zi = (pk & 0x3FF) as f32 / 1023.0;
                vals.push(Vec3::new(
                    mins[0] + ranges[0] * xi,
                    mins[1] + ranges[1] * yi,
                    mins[2] + ranges[2] * zi,
                ));
            }
        }
        _ => {
            for _ in 0..nkeys {
                vals.push(Vec3::new(r.read_f32()?, r.read_f32()?, r.read_f32()?));
            }
        }
    }
    let times = if variable_keys && nkeys > 1 {
        read_time_markers(&mut r, nkeys, num_frames)?
    } else {
        (0..nkeys).map(|i| uniform_time(i, nkeys)).collect()
    };
    Ok(times.into_iter().zip(vals).collect())
}

fn decode_legacy_rot(
    slice: &[u8],
    nkeys: usize,
    num_frames: u32,
    fmt: CompFormat,
    variable_keys: bool,
) -> Result<Vec<(f32, Quat)>, Error> {
    let mut r = Reader::new(slice);
    // In UE3 Constant/VariableKeyLerp, single-key tracks always store Float96NoW (3 f32).
    let actual_fmt = if nkeys == 1 { CompFormat::Float96NoW } else { fmt };
    let key_bytes = match actual_fmt {
        CompFormat::Identity => return Ok(Vec::new()),
        CompFormat::None => 16,
        CompFormat::Float96NoW => 12,
        CompFormat::Fixed48NoW => 6,
        CompFormat::IntervalFixed32NoW | CompFormat::Fixed32NoW | CompFormat::Float32NoW => 4,
    };
    check_key_budget(&r, nkeys, key_bytes)?;
    let mut vals = Vec::with_capacity(nkeys);
    match actual_fmt {
        CompFormat::Identity => unreachable!(),
        CompFormat::None => {
            for _ in 0..nkeys {
                vals.push(
                    Quat::from_xyzw(r.read_f32()?, r.read_f32()?, r.read_f32()?, r.read_f32()?)
                        .normalize()
                        .conjugate(),
                );
            }
        }
        CompFormat::Float96NoW => {
            for _ in 0..nkeys {
                vals.push(Quat::reconstruct_w(r.read_f32()?, r.read_f32()?, r.read_f32()?).conjugate());
            }
        }
        CompFormat::Fixed48NoW => {
            for _ in 0..nkeys {
                let x = unpack_u16_snorm(r.read_u16()?);
                let y = unpack_u16_snorm(r.read_u16()?);
                let z = unpack_u16_snorm(r.read_u16()?);
                vals.push(Quat::reconstruct_w(x, y, z).conjugate());
            }
        }
        CompFormat::IntervalFixed32NoW => {
            let mins = [r.read_f32()?, r.read_f32()?, r.read_f32()?];
            let ranges = [r.read_f32()?, r.read_f32()?, r.read_f32()?];
            for _ in 0..nkeys {
                let pk = r.read_u32()?;
                let xi = ((pk >> 21) & 0x7FF) as f32 / 2047.0;
                let yi = ((pk >> 10) & 0x7FF) as f32 / 2047.0;
                let zi = (pk & 0x3FF) as f32 / 1023.0;
                vals.push(
                    Quat::reconstruct_w(
                        mins[0] + ranges[0] * xi,
                        mins[1] + ranges[1] * yi,
                        mins[2] + ranges[2] * zi,
                    )
                    .conjugate(),
                );
            }
        }
        CompFormat::Fixed32NoW => {
            for _ in 0..nkeys {
                let v = unpack_fixed32_vec(r.read_u32()?);
                vals.push(Quat::reconstruct_w(v.x(), v.y(), v.z()).conjugate());
            }
        }
        CompFormat::Float32NoW => {
            for _ in 0..nkeys {
                let v = unpack_float32_vec(r.read_u32()?);
                vals.push(Quat::reconstruct_w(v.x(), v.y(), v.z()).conjugate());
            }
        }
    }
    let times = if variable_keys && nkeys > 1 {
        read_time_markers(&mut r, nkeys, num_frames)?
    } else {
        (0..nkeys).map(|i| uniform_time(i, nkeys)).collect()
    };
    Ok(times.into_iter().zip(vals).collect())
}

fn unpack_u16_snorm(v: u16) -> f32 {
    (f32::from(v) - 32767.0) / 32767.0
}

fn unpack_fixed32_vec(pk: u32) -> Vec3 {
    let x = (((pk >> 21) & 0x7FF) as f32 - 1023.0) / 1023.0;
    let y = (((pk >> 10) & 0x7FF) as f32 - 1023.0) / 1023.0;
    let z = ((pk & 0x3FF) as f32 - 511.0) / 511.0;
    Vec3::new(x, y, z)
}

fn unpack_float32_vec(pk: u32) -> Vec3 {
    // 11-11-10 custom float (1 sign, 3 exp, 7/6 mantissa)
    let decode = |bits: u32, mant_bits: u32| -> f32 {
        let sign = if (bits >> (3 + mant_bits)) & 1 != 0 { -1.0 } else { 1.0 };
        let exp = ((bits >> mant_bits) & 0x7) as i32 - 3;
        let mant = (bits & ((1 << mant_bits) - 1)) as f32 / (1u32 << mant_bits) as f32;
        if exp == -3 && mant == 0.0 {
            0.0
        } else {
            sign * (1.0 + mant) * 2.0_f32.powi(exp)
        }
    };
    Vec3::new(
        decode((pk >> 21) & 0x7FF, 7),
        decode((pk >> 10) & 0x7FF, 7),
        decode(pk & 0x3FF, 6),
    )
}

fn sample_vec3(keys: &[(f32, Vec3)], t: f32) -> Option<Vec3> {
    if keys.is_empty() {
        return None;
    }
    if keys.len() == 1 || t <= keys[0].0 {
        return Some(keys[0].1);
    }
    let last = keys.len() - 1;
    if t >= keys[last].0 {
        return Some(keys[last].1);
    }
    let idx = keys.partition_point(|k| k.0 < t).clamp(1, last);
    let (t0, v0) = keys[idx - 1];
    let (t1, v1) = keys[idx];
    let span = (t1 - t0).max(1e-6);
    Some(v0.lerp(v1, ((t - t0) / span).clamp(0.0, 1.0)))
}

fn sample_quat(keys: &[(f32, Quat)], t: f32) -> Option<Quat> {
    if keys.is_empty() {
        return None;
    }
    if keys.len() == 1 || t <= keys[0].0 {
        return Some(keys[0].1);
    }
    let last = keys.len() - 1;
    if t >= keys[last].0 {
        return Some(keys[last].1);
    }
    let idx = keys.partition_point(|k| k.0 < t).clamp(1, last);
    let (t0, q0) = keys[idx - 1];
    let (t1, q1) = keys[idx];
    let span = (t1 - t0).max(1e-6);
    Some(q0.slerp(q1, ((t - t0) / span).clamp(0.0, 1.0)))
}

/// Evaluates local `(pos, rot)` bone transforms for a UE3 skeleton pose at `time_secs`.
pub fn evaluate_pose_local(
    bones: &[RefBone],
    anim_set: &ParsedAnimSet,
    seq: &ParsedAnimSequence,
    time_secs: f32,
    looping: bool,
    out_locals: &mut Vec<(Vec3, Quat)>,
) {
    let norm_t = if seq.duration > 1e-5 {
        if looping {
            (time_secs.rem_euclid(seq.duration)) / seq.duration
        } else {
            (time_secs / seq.duration).clamp(0.0, 1.0)
        }
    } else {
        0.0
    };

    out_locals.clear();
    out_locals.reserve(bones.len());

    for (i, bone) in bones.iter().enumerate() {
        let track_idx = anim_set
            .track_bone_names
            .iter()
            .position(|tn| tn.eq_ignore_ascii_case(&bone.name));

        let mut pos = bone.rest_pos;
        let mut rot = bone.rest_rot;

        if let Some(ti) = track_idx {
            if let Some(track) = seq.tracks.get(ti) {
                let allow_trans = !anim_set.anim_rotation_only
                    || i == 0
                    || anim_set
                        .use_translation_bones
                        .iter()
                        .any(|b| b.eq_ignore_ascii_case(&bone.name));
                if allow_trans {
                    if let Some(tpos) = sample_vec3(&track.translations, norm_t) {
                        if tpos.x().is_finite() && tpos.y().is_finite() && tpos.z().is_finite() {
                            pos = tpos;
                        }
                    }
                }
                if let Some(trot) = sample_quat(&track.rotations, norm_t) {
                    if trot.0.iter().all(|v| v.is_finite()) {
                        rot = trot;
                    }
                }
            }
        }

        out_locals.push((pos, rot));
    }
}

/// Blends two local bone poses (`alpha = 0` -> `from`, `alpha = 1` -> `to`) via lerp + shortest-arc slerp.
pub fn blend_local_poses(
    from: &[(Vec3, Quat)],
    to: &[(Vec3, Quat)],
    alpha: f32,
    out: &mut Vec<(Vec3, Quat)>,
) {
    let t = alpha.clamp(0.0, 1.0);
    out.clear();
    let n = to.len();
    out.reserve(n);
    for i in 0..n {
        let (tp, tq) = to[i];
        if let Some(&(fp, fq)) = from.get(i) {
            out.push((fp.lerp(tp, t), fq.slerp(tq, t)));
        } else {
            out.push((tp, tq));
        }
    }
}

/// Composes local `(pos, rot)` transforms into hierarchical UE3-space global matrices.
pub fn compose_bone_globals(
    bones: &[RefBone],
    locals: &[(Vec3, Quat)],
    out_globals: &mut Vec<Mat4>,
) {
    out_globals.clear();
    out_globals.reserve(bones.len());
    for (i, bone) in bones.iter().enumerate() {
        let (pos, rot) = locals
            .get(i)
            .copied()
            .unwrap_or((bone.rest_pos, bone.rest_rot));
        let local = Mat4::from_trs(pos, rot, Vec3::new(1.0, 1.0, 1.0));
        let global = if i == 0 || bone.parent_index < 0 {
            local
        } else if let Some(&pm) = out_globals.get(bone.parent_index as usize) {
            pm.mul(local)
        } else {
            local
        };
        out_globals.push(global);
    }
}

/// Evaluates a full UE3 skeleton pose at `time_secs`, outputting UE3-space bone global matrices.
pub fn evaluate_pose(
    bones: &[RefBone],
    anim_set: &ParsedAnimSet,
    seq: &ParsedAnimSequence,
    time_secs: f32,
    looping: bool,
    out_globals: &mut Vec<Mat4>,
) {
    let mut locals = Vec::with_capacity(bones.len());
    evaluate_pose_local(bones, anim_set, seq, time_secs, looping, &mut locals);
    compose_bone_globals(bones, &locals, out_globals);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ue3::{Export, Import};

    fn push_fname(b: &mut Vec<u8>, idx: i32) {
        b.extend_from_slice(&idx.to_le_bytes());
        b.extend_from_slice(&0i32.to_le_bytes());
    }

    fn build_synthetic_anim_pkg() -> (Package, Vec<u8>) {
        // Names:
        // 0: None, 1: BoolProperty, 2: ArrayProperty, 3: NameProperty, 4: FloatProperty,
        // 5: IntProperty, 6: ByteProperty, 7: ObjectProperty,
        // 8: bAnimRotationOnly, 9: TrackBoneNames, 10: Sequences, 11: UseTranslationBoneNames,
        // 12: SequenceName, 13: SequenceLength, 14: NumFrames, 15: KeyEncodingFormat,
        // 16: AnimationKeyFormat, 17: AKF_PerTrackCompression, 18: CompressedTrackOffsets,
        // 19: Notifies, 20: Time, 21: Duration, 22: Notify, 23: NotifyName,
        // 24: Root, 25: Arm, 26: Attack_Small_Left, 27: ParryStart
        let names = vec![
            "None",
            "BoolProperty",
            "ArrayProperty",
            "NameProperty",
            "FloatProperty",
            "IntProperty",
            "ByteProperty",
            "ObjectProperty",
            "bAnimRotationOnly",
            "TrackBoneNames",
            "Sequences",
            "UseTranslationBoneNames",
            "SequenceName",
            "SequenceLength",
            "NumFrames",
            "KeyEncodingFormat",
            "AnimationKeyFormat",
            "AKF_PerTrackCompression",
            "CompressedTrackOffsets",
            "Notifies",
            "Time",
            "Duration",
            "Notify",
            "NotifyName",
            "Root",
            "Arm",
            "Attack_Small_Left",
            "ParryStart",
        ]
        .into_iter()
        .map(String::from)
        .collect();

        let imports = vec![
            Import {
                class_package: "Core".into(),
                class_name: "Class".into(),
                outer_index: 0,
                name: "AnimSet".into(),
            },
            Import {
                class_package: "Core".into(),
                class_name: "Class".into(),
                outer_index: 0,
                name: "AnimSequence".into(),
            },
            Import {
                class_package: "Core".into(),
                class_name: "Class".into(),
                outer_index: 0,
                name: "AnimNotify_Script".into(),
            },
        ];

        // Export 1: AnimSet with TrackBoneNames=[Root, Arm], UseTranslationBoneNames=[Root], Sequences=[2]
        let mut aset = vec![0u8; 4];
        push_fname(&mut aset, 8);
        push_fname(&mut aset, 1);
        aset.extend_from_slice(&0i32.to_le_bytes());
        aset.extend_from_slice(&0i32.to_le_bytes());
        aset.push(1); // bAnimRotationOnly = true
        // TrackBoneNames (count=2 + 2 FNames = 20B)
        push_fname(&mut aset, 9);
        push_fname(&mut aset, 2);
        aset.extend_from_slice(&20i32.to_le_bytes());
        aset.extend_from_slice(&0i32.to_le_bytes());
        aset.extend_from_slice(&2u32.to_le_bytes());
        push_fname(&mut aset, 24); // Root
        push_fname(&mut aset, 25); // Arm
        // UseTranslationBoneNames ([Root] = 12B)
        push_fname(&mut aset, 11);
        push_fname(&mut aset, 2);
        aset.extend_from_slice(&12i32.to_le_bytes());
        aset.extend_from_slice(&0i32.to_le_bytes());
        aset.extend_from_slice(&1u32.to_le_bytes());
        push_fname(&mut aset, 24);
        // Sequences ([2] = 8B)
        push_fname(&mut aset, 10);
        push_fname(&mut aset, 2);
        aset.extend_from_slice(&8i32.to_le_bytes());
        aset.extend_from_slice(&0i32.to_le_bytes());
        aset.extend_from_slice(&1u32.to_le_bytes());
        aset.extend_from_slice(&2i32.to_le_bytes());
        push_fname(&mut aset, 0);

        // Export 3: AnimNotify_Script with NotifyName = "ParryStart"
        let mut notify_obj = vec![0u8; 4];
        push_fname(&mut notify_obj, 23);
        push_fname(&mut notify_obj, 3);
        notify_obj.extend_from_slice(&8i32.to_le_bytes());
        notify_obj.extend_from_slice(&0i32.to_le_bytes());
        push_fname(&mut notify_obj, 27);
        push_fname(&mut notify_obj, 0);

        // Export 2: AnimSequence (PerTrackCompression, 2 tracks: Root trans=(10,20,30), Arm rot=2 keys Fixed48NoW Z-rot 0 -> 90deg)
        let mut notifies_arr = Vec::new();
        notifies_arr.extend_from_slice(&1u32.to_le_bytes());
        // Time = 0.4
        push_fname(&mut notifies_arr, 20);
        push_fname(&mut notifies_arr, 4);
        notifies_arr.extend_from_slice(&4i32.to_le_bytes());
        notifies_arr.extend_from_slice(&0i32.to_le_bytes());
        notifies_arr.extend_from_slice(&0.4f32.to_le_bytes());
        // Duration = 0.3
        push_fname(&mut notifies_arr, 21);
        push_fname(&mut notifies_arr, 4);
        notifies_arr.extend_from_slice(&4i32.to_le_bytes());
        notifies_arr.extend_from_slice(&0i32.to_le_bytes());
        notifies_arr.extend_from_slice(&0.3f32.to_le_bytes());
        // Notify = Export 3
        push_fname(&mut notifies_arr, 22);
        push_fname(&mut notifies_arr, 7);
        notifies_arr.extend_from_slice(&4i32.to_le_bytes());
        notifies_arr.extend_from_slice(&0i32.to_le_bytes());
        notifies_arr.extend_from_slice(&3i32.to_le_bytes());
        push_fname(&mut notifies_arr, 0);

        // Build CompressedByteStream:
        // offset 0: track 0 trans -> fmt=1 (Float96), flags=0, nkeys=1 -> (10.0, 20.0, 30.0) [16 bytes]
        // offset 16: track 1 rot -> fmt=2 (Fixed48NoW), flags=0x4 (only Z!), nkeys=2 -> z=0.0, z=0.7071 [4 + 4 = 8 bytes]
        let mut stream = Vec::new();
        let hdr_t0: u32 = (1 << 28) | 1;
        stream.extend_from_slice(&hdr_t0.to_le_bytes());
        for f in [10.0f32, 20.0, 30.0] {
            stream.extend_from_slice(&f.to_le_bytes());
        }
        let rot1_off = stream.len() as i32;
        let hdr_r1: u32 = (2 << 28) | (0x4 << 24) | 2;
        stream.extend_from_slice(&hdr_r1.to_le_bytes());
        let z0: u16 = 32767; // 0.0
        let z1: u16 = (32767.0_f32 + 0.70710677_f32 * 32767.0_f32).round() as u16; // sin(45 deg)
        stream.extend_from_slice(&z0.to_le_bytes());
        stream.extend_from_slice(&z1.to_le_bytes());

        let mut cto = Vec::new();
        cto.extend_from_slice(&4u32.to_le_bytes()); // 2 tracks * 2 offsets
        for v in [0i32, -1, -1, rot1_off] {
            cto.extend_from_slice(&v.to_le_bytes());
        }

        let mut aseq = vec![0u8; 4];
        push_fname(&mut aseq, 12);
        push_fname(&mut aseq, 3);
        aseq.extend_from_slice(&8i32.to_le_bytes());
        aseq.extend_from_slice(&0i32.to_le_bytes());
        push_fname(&mut aseq, 26); // Attack_Small_Left
        push_fname(&mut aseq, 13);
        push_fname(&mut aseq, 4);
        aseq.extend_from_slice(&4i32.to_le_bytes());
        aseq.extend_from_slice(&0i32.to_le_bytes());
        aseq.extend_from_slice(&1.0f32.to_le_bytes()); // SequenceLength = 1.0
        push_fname(&mut aseq, 14);
        push_fname(&mut aseq, 5);
        aseq.extend_from_slice(&4i32.to_le_bytes());
        aseq.extend_from_slice(&0i32.to_le_bytes());
        aseq.extend_from_slice(&30i32.to_le_bytes()); // NumFrames = 30
        push_fname(&mut aseq, 15);
        push_fname(&mut aseq, 6);
        aseq.extend_from_slice(&8i32.to_le_bytes());
        aseq.extend_from_slice(&0i32.to_le_bytes());
        push_fname(&mut aseq, 16);
        push_fname(&mut aseq, 17);
        push_fname(&mut aseq, 18);
        push_fname(&mut aseq, 2);
        aseq.extend_from_slice(&(cto.len() as i32).to_le_bytes());
        aseq.extend_from_slice(&0i32.to_le_bytes());
        aseq.extend_from_slice(&cto);
        push_fname(&mut aseq, 19);
        push_fname(&mut aseq, 2);
        aseq.extend_from_slice(&(notifies_arr.len() as i32).to_le_bytes());
        aseq.extend_from_slice(&0i32.to_le_bytes());
        aseq.extend_from_slice(&notifies_arr);
        push_fname(&mut aseq, 0);
        // Binary tail: RawAnimData count=0 + CompressedByteStream count + bytes
        aseq.extend_from_slice(&0u32.to_le_bytes());
        aseq.extend_from_slice(&(stream.len() as u32).to_le_bytes());
        aseq.extend_from_slice(&stream);

        let mut blob = Vec::new();
        let o1 = 0;
        blob.extend_from_slice(&aset);
        let o2 = blob.len();
        blob.extend_from_slice(&aseq);
        let o3 = blob.len();
        blob.extend_from_slice(&notify_obj);

        let mk_exp = |cls: i32, outer: i32, name: &str, off: usize, len: usize| Export {
            class_index: cls,
            super_index: 0,
            outer_index: outer,
            name: name.into(),
            object_flags: 0,
            serial_size: len as i32,
            serial_offset: off as i32,
        };
        let pkg = Package {
            folder: "None".into(),
            package_flags: 0,
            engine_version: 7748,
            cooker_version: 56,
            total_header_size: 12,
            names,
            imports,
            exports: vec![
                mk_exp(-1, 0, "TestAnimSet", o1, aset.len()),
                mk_exp(-2, 1, "AnimSequence_0", o2, aseq.len()),
                mk_exp(-3, 2, "AnimNotify_Script_0", o3, notify_obj.len()),
            ],
        };
        (pkg, blob)
    }

    #[test]
    fn test_parse_per_track_anim_notifies_and_pose() {
        let (pkg, buf) = build_synthetic_anim_pkg();
        let sets = parse_anim_sets(&pkg, &buf).unwrap();
        assert_eq!(sets.len(), 1);
        let set = &sets[0];
        assert_eq!(set.track_bone_names, vec!["Root", "Arm"]);
        assert_eq!(set.sequences.len(), 1);
        let seq = &set.sequences[0];
        assert_eq!(seq.name, "Attack_Small_Left");
        assert_eq!(seq.notifies.len(), 1);
        assert_eq!(seq.notifies[0].kind, AnimNotifyKind::Script("ParryStart".into()));
        assert!((seq.notifies[0].time - 0.4).abs() < 1e-5);

        let bones = vec![
            RefBone {
                name: "Root".into(),
                parent_index: -1,
                rest_pos: Vec3::ZERO,
                rest_rot: Quat::IDENTITY,
            },
            RefBone {
                name: "Arm".into(),
                parent_index: 0,
                rest_pos: Vec3::new(0.0, 0.0, 100.0),
                rest_rot: Quat::IDENTITY,
            },
        ];
        let mut globals = Vec::new();
        evaluate_pose(&bones, set, seq, 1.0, false, &mut globals);
        assert_eq!(globals.len(), 2);
        // Root translated to (10, 20, 30)
        assert!((globals[0].0[3][0] - 10.0).abs() < 1e-4);
        assert!((globals[0].0[3][2] - 30.0).abs() < 1e-4);
        // UE3 AnimSequence rotations are stored conjugated relative to RefSkeleton/column-vector Mat4:
        // raw z=+0.7071 -> conjugated z=-0.7071 -> -90 deg around Z -> local X (1,0,0) maps to (0,-1,0).
        let arm_x = globals[1].transform_dir(Vec3::new(1.0, 0.0, 0.0));
        assert!(arm_x.x().abs() < 1e-3);
        assert!((arm_x.y() + 1.0).abs() < 1e-3);

        // Pose cross-fade blending smoothly interpolates halfway between rest and 90-deg rotated pose.
        let rest_locals = vec![
            (Vec3::ZERO, Quat::IDENTITY),
            (Vec3::new(0.0, 0.0, 100.0), Quat::IDENTITY),
        ];
        let mut end_locals = Vec::new();
        evaluate_pose_local(&bones, set, seq, 1.0, false, &mut end_locals);
        let mut mid_locals = Vec::new();
        blend_local_poses(&rest_locals, &end_locals, 0.5, &mut mid_locals);
        let mut mid_globals = Vec::new();
        compose_bone_globals(&bones, &mid_locals, &mut mid_globals);
        assert!((mid_globals[0].0[3][0] - 5.0).abs() < 1e-4);
        let mid_x = mid_globals[1].transform_dir(Vec3::new(1.0, 0.0, 0.0));
        assert!((mid_x.x() - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3);
        assert!((mid_x.y() + std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3);
    }

    #[test]
    fn test_reject_huge_nkeys_without_oom() {
        // Legacy ConstantKeyLerp with huge nkeys (0x7FFF_FFFF) against a 1-byte stream must return Err, not OOM/panic.
        let tiny = [0u8; 1];
        assert!(decode_legacy_trans(&tiny, i32::MAX as usize, 10, CompFormat::None, false).is_err());
        assert!(decode_legacy_rot(&tiny, i32::MAX as usize, 10, CompFormat::Float96NoW, false).is_err());

        // PerTrack with 65535 keys against an 8-byte stream must return Err before allocating 65535 entries.
        let mut fake_pt = [0u8; 8];
        let hdr: u32 = (1 << 28) | 65535;
        fake_pt[0..4].copy_from_slice(&hdr.to_le_bytes());
        assert!(decode_per_track_trans(&fake_pt, 0, 100).is_err());
        assert!(decode_per_track_rot(&fake_pt, 0, 100).is_err());
    }
}
