use crate::ue3::props::{get_float, get_int, parse_object_props};
use crate::ue3::{Package, read_bulk_inline};
use crate::{Error, Reader};

#[derive(Debug, Clone, PartialEq)]
pub struct ExtractedWav {
    pub name: String,
    pub duration: f32,
    pub sample_rate: u32,
    pub channels: u16,
    pub wav_bytes: Vec<u8>,
}

pub fn extract_sound_wave(
    pkg: &Package,
    pkg_bytes: &[u8],
    export_idx: usize,
) -> Result<ExtractedWav, Error> {
    let export = pkg
        .exports
        .get(export_idx)
        .ok_or_else(|| Error::new(format!("SoundNodeWave export {export_idx} out of bounds")))?;
    let (_, end) = export.byte_range(pkg_bytes.len())?;
    let (props, after_props) = parse_object_props(pkg, pkg_bytes, export, false)?;

    let duration = get_float(&props, "Duration").unwrap_or(0.0).max(0.0);
    let sample_rate = get_int(&props, "SampleRate").unwrap_or(16000).max(1) as u32;
    let channels = get_int(&props, "NumChannels").unwrap_or(1).clamp(1, 8) as u16;

    let mut r = Reader::new(&pkg_bytes[after_props..end]);
    let (_hdr, data) = read_bulk_inline(&mut r)?;
    if data.len() < 12 || &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return Err(Error::new(format!(
            "SoundNodeWave '{}' does not contain RIFF WAVE data",
            export.name
        )));
    }

    Ok(ExtractedWav {
        name: export.name.clone(),
        duration,
        sample_rate,
        channels,
        wav_bytes: data.to_vec(),
    })
}

pub fn extract_package_wavs(pkg: &Package, pkg_bytes: &[u8]) -> Vec<ExtractedWav> {
    let mut out = Vec::new();
    for (idx, exp) in pkg.exports.iter().enumerate() {
        if pkg.class_name(exp.class_index).ok() == Some("SoundNodeWave") {
            if let Ok(wav) = extract_sound_wave(pkg, pkg_bytes, idx) {
                out.push(wav);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ue3::{Export, Import};

    fn mk_wav_pkg(payload: &[u8]) -> (Package, Vec<u8>) {
        // 0: None, 1: FloatProperty, 2: IntProperty, 3: Duration, 4: SampleRate, 5: NumChannels
        let names = vec![
            "None".into(),
            "FloatProperty".into(),
            "IntProperty".into(),
            "Duration".into(),
            "SampleRate".into(),
            "NumChannels".into(),
        ];
        let imports = vec![Import {
            class_package: "Engine".into(),
            class_name: "Class".into(),
            outer_index: 0,
            name: "SoundNodeWave".into(),
        }];
        let mut b = vec![0u8; 4]; // NetIndex
        let pf = |buf: &mut Vec<u8>, idx: i32| {
            buf.extend_from_slice(&idx.to_le_bytes());
            buf.extend_from_slice(&0i32.to_le_bytes());
        };
        pf(&mut b, 3);
        pf(&mut b, 1);
        b.extend_from_slice(&4i32.to_le_bytes());
        b.extend_from_slice(&0i32.to_le_bytes());
        b.extend_from_slice(&0.5f32.to_le_bytes());
        pf(&mut b, 4);
        pf(&mut b, 2);
        b.extend_from_slice(&4i32.to_le_bytes());
        b.extend_from_slice(&0i32.to_le_bytes());
        b.extend_from_slice(&16000i32.to_le_bytes());
        pf(&mut b, 5);
        pf(&mut b, 2);
        b.extend_from_slice(&4i32.to_le_bytes());
        b.extend_from_slice(&0i32.to_le_bytes());
        b.extend_from_slice(&1i32.to_le_bytes());
        pf(&mut b, 0);

        let sz = payload.len() as u32;
        b.extend_from_slice(&0u32.to_le_bytes()); // flags=inline
        b.extend_from_slice(&sz.to_le_bytes());
        b.extend_from_slice(&sz.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(payload);

        let exp = Export {
            class_index: -1,
            super_index: 0,
            outer_index: 0,
            name: "Sword_Clash_01".into(),
            object_flags: 0,
            serial_size: b.len() as i32,
            serial_offset: 0,
        };
        let pkg = Package {
            folder: "None".into(),
            package_flags: 0,
            engine_version: 7748,
            cooker_version: 56,
            total_header_size: 12,
            names,
            imports,
            exports: vec![exp],
        };
        (pkg, b)
    }

    #[test]
    fn test_extract_riff_wav_and_reject_non_riff() {
        let mut fake_wav = Vec::new();
        fake_wav.extend_from_slice(b"RIFF\x24\x00\x00\x00WAVEfmt ");
        fake_wav.extend_from_slice(&[0u8; 28]);
        let (pkg, buf) = mk_wav_pkg(&fake_wav);
        let w = extract_sound_wave(&pkg, &buf, 0).unwrap();
        assert_eq!(w.name, "Sword_Clash_01");
        assert_eq!(w.sample_rate, 16000);
        assert_eq!(w.channels, 1);
        assert_eq!(w.wav_bytes, fake_wav);
        assert_eq!(extract_package_wavs(&pkg, &buf).len(), 1);

        let (bad_pkg, bad_buf) = mk_wav_pkg(b"OggSnotawav123456");
        assert!(extract_sound_wave(&bad_pkg, &bad_buf, 0).is_err());
    }
}
