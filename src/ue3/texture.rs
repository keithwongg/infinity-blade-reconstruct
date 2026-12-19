use std::borrow::Cow;

use astc_decode::Footprint;

use crate::ue3::props::{get_bool, get_enum, parse_object_props};
use crate::ue3::{Package, read_bulk_inline, to_usize};
use crate::{Error, Reader};

const MAX_MIP_COUNT: u32 = 32;
const MAX_TEX_DIM: u32 = 4096;
const BULKDATA_COMPRESSED_ZLIB: u32 = 0x2;
const UE3_PACKAGE_TAG: u32 = 0x9E2A_83C1;
const MAX_ZLIB_UNCOMPRESSED: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PixelFormat {
    Astc6x6,
    Astc8x8,
    Bgra8,
    G8,
    V8U8,
    Unknown(String),
}

impl PixelFormat {
    fn from_name(name: Option<&str>) -> Self {
        match name {
            Some("PF_ASTC_6x6") => Self::Astc6x6,
            Some("PF_ASTC_8x8") => Self::Astc8x8,
            None | Some("PF_A8R8G8B8") => Self::Bgra8,
            Some("PF_G8") => Self::G8,
            Some("PF_V8U8") => Self::V8U8,
            Some(other) => Self::Unknown(other.to_owned()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedTexture {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub srgb: bool,
    pub is_normal_map: bool,
    pub rgba8: Vec<u8>,
}

struct RawMip<'a> {
    width: u32,
    height: u32,
    flags: u32,
    data: &'a [u8],
}

pub fn decode_texture2d(
    pkg: &Package,
    pkg_bytes: &[u8],
    export_idx: usize,
    max_dim: u32,
) -> Result<DecodedTexture, Error> {
    let export = pkg
        .exports
        .get(export_idx)
        .ok_or_else(|| Error::new(format!("texture export index {export_idx} out of bounds")))?;
    let (_, end) = export.byte_range(pkg_bytes.len())?;
    let (props, after_props) = parse_object_props(pkg, pkg_bytes, export, false)?;

    let format = PixelFormat::from_name(get_enum(&props, "Format"));
    let is_normal_map = get_enum(&props, "CompressionSettings")
        .is_some_and(|s| s.contains("Normalmap"));
    let srgb = get_bool(&props, "SRGB").unwrap_or(!is_normal_map);

    let mut r = Reader::new(&pkg_bytes[after_props..end]);
    // SourceArt FByteBulkData (empty in cooked Android packages, skip if inline).
    let _ = read_bulk_inline(&mut r)?;

    let mip_count = r.read_u32()?;
    if mip_count == 0 || mip_count > MAX_MIP_COUNT {
        return Err(Error::new(format!(
            "texture '{}' invalid mip count {mip_count}",
            export.name
        )));
    }

    let mut inline_mips = Vec::new();
    for _ in 0..mip_count {
        let (hdr, data) = read_bulk_inline(&mut r)?;
        let sx = r.read_i32()?;
        let sy = r.read_i32()?;
        if !data.is_empty() && sx > 0 && sy > 0 {
            let w = sx as u32;
            let h = sy as u32;
            if w <= MAX_TEX_DIM && h <= MAX_TEX_DIM {
                inline_mips.push(RawMip {
                    width: w,
                    height: h,
                    flags: hdr.flags,
                    data,
                });
            }
        }
    }

    if inline_mips.is_empty() {
        return Err(Error::new(format!(
            "texture '{}' has no inline mips",
            export.name
        )));
    }

    let cap = max_dim.max(1);
    let chosen = inline_mips
        .iter()
        .find(|m| m.width <= cap && m.height <= cap)
        .unwrap_or_else(|| inline_mips.last().unwrap());

    let mip_bytes: Cow<'_, [u8]> = if chosen.flags & BULKDATA_COMPRESSED_ZLIB != 0 {
        Cow::Owned(decompress_ue3_zlib_bulk(chosen.data)?)
    } else {
        Cow::Borrowed(chosen.data)
    };

    let rgba8 = decode_mip_to_rgba8(&format, chosen.width, chosen.height, &mip_bytes)?;

    Ok(DecodedTexture {
        name: export.name.clone(),
        width: chosen.width,
        height: chosen.height,
        srgb,
        is_normal_map,
        rgba8,
    })
}

fn decompress_ue3_zlib_bulk(data: &[u8]) -> Result<Vec<u8>, Error> {
    let mut r = Reader::new(data);
    let tag = r.read_u32()?;
    if tag != UE3_PACKAGE_TAG {
        return Err(Error::new(format!(
            "invalid UE3 compressed bulk tag 0x{tag:08x}"
        )));
    }
    let chunk_size = to_usize(r.read_u32()?)?;
    if chunk_size == 0 {
        return Err(Error::new("UE3 compressed bulk chunk_size is 0"));
    }
    let _total_comp = r.read_u32()?;
    let total_uncomp = to_usize(r.read_u32()?)?;
    if total_uncomp > MAX_ZLIB_UNCOMPRESSED {
        return Err(Error::new(format!(
            "UE3 compressed bulk uncompressed size {total_uncomp} exceeds limit"
        )));
    }
    let num_chunks = total_uncomp.div_ceil(chunk_size);
    if num_chunks > r.remaining() / 8 {
        return Err(Error::new("UE3 compressed bulk chunk table exceeds buffer"));
    }
    let mut chunks = Vec::with_capacity(num_chunks);
    let mut sum_uncomp = 0usize;
    for _ in 0..num_chunks {
        let csize = to_usize(r.read_u32()?)?;
        let usize_exp = to_usize(r.read_u32()?)?;
        sum_uncomp = sum_uncomp
            .checked_add(usize_exp)
            .ok_or_else(|| Error::new("UE3 compressed bulk chunk size overflow"))?;
        if sum_uncomp > total_uncomp {
            return Err(Error::new(format!(
                "UE3 compressed bulk chunk sum {sum_uncomp} exceeds declared total {total_uncomp}"
            )));
        }
        chunks.push((csize, usize_exp));
    }
    if sum_uncomp != total_uncomp {
        return Err(Error::new(format!(
            "UE3 compressed bulk chunk sum {sum_uncomp} != declared total {total_uncomp}"
        )));
    }
    let mut out = Vec::new();
    out.try_reserve_exact(total_uncomp)
        .map_err(|_| Error::new(format!("cannot allocate {total_uncomp} bytes for UE3 bulk")))?;
    for (csize, usize_exp) in chunks {
        let compressed = r.read_bytes(csize)?;
        if usize_exp == 0 {
            continue;
        }
        let decompressed = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(
            compressed,
            usize_exp,
        )
        .map_err(|e| Error::new(format!("UE3 zlib inflate error: {e:?}")))?;
        if decompressed.len() != usize_exp {
            return Err(Error::new(format!(
                "UE3 zlib chunk length mismatch: got {}, expected {usize_exp}",
                decompressed.len()
            )));
        }
        out.extend_from_slice(&decompressed);
    }
    Ok(out)
}

fn decode_mip_to_rgba8(
    format: &PixelFormat,
    width: u32,
    height: u32,
    data: &[u8],
) -> Result<Vec<u8>, Error> {
    let pixel_count = to_usize(width)?
        .checked_mul(to_usize(height)?)
        .ok_or_else(|| Error::new("texture pixel count overflow"))?;
    let out_len = pixel_count
        .checked_mul(4)
        .ok_or_else(|| Error::new("texture RGBA8 byte count overflow"))?;

    // Validate format and input length BEFORE allocating the RGBA8 output buffer.
    let need = match format {
        PixelFormat::Astc6x6 => astc_byte_len(width, height, 6, 6)?,
        PixelFormat::Astc8x8 => astc_byte_len(width, height, 8, 8)?,
        PixelFormat::Bgra8 => out_len,
        PixelFormat::G8 => pixel_count,
        PixelFormat::V8U8 => pixel_count
            .checked_mul(2)
            .ok_or_else(|| Error::new("PF_V8U8 byte length overflow"))?,
        PixelFormat::Unknown(name) => {
            return Err(Error::new(format!("unsupported texture format '{name}'")));
        }
    };
    if data.len() < need {
        return Err(Error::new(format!(
            "texture mip buffer too short for {width}x{height} ({format:?}): {} < {need}",
            data.len()
        )));
    }

    let mut out = Vec::new();
    out.try_reserve_exact(out_len)
        .map_err(|_| Error::new(format!("cannot allocate {out_len} bytes for texture")))?;
    out.resize(out_len, 0);

    match format {
        PixelFormat::Astc6x6 => decode_astc(&data[..need], width, height, Footprint::ASTC_6X6, &mut out)?,
        PixelFormat::Astc8x8 => decode_astc(&data[..need], width, height, Footprint::ASTC_8X8, &mut out)?,
        PixelFormat::Bgra8 => {
            for (dst, src) in out.chunks_exact_mut(4).zip(data[..need].chunks_exact(4)) {
                dst[0] = src[2];
                dst[1] = src[1];
                dst[2] = src[0];
                dst[3] = src[3];
            }
        }
        PixelFormat::G8 => {
            for (dst, &g) in out.chunks_exact_mut(4).zip(data[..need].iter()) {
                dst[0] = g;
                dst[1] = g;
                dst[2] = g;
                dst[3] = 255;
            }
        }
        PixelFormat::V8U8 => {
            for (dst, src) in out.chunks_exact_mut(4).zip(data[..need].chunks_exact(2)) {
                let x = (src[0] as i8) as f32 / 127.0;
                let y = (src[1] as i8) as f32 / 127.0;
                let z = (1.0 - x * x - y * y).max(0.0).sqrt();
                dst[0] = ((x * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[1] = ((y * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[2] = ((z * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[3] = 255;
            }
        }
        PixelFormat::Unknown(_) => unreachable!(),
    }

    Ok(out)
}

fn astc_byte_len(width: u32, height: u32, bw: u32, bh: u32) -> Result<usize, Error> {
    let blocks_x = width.div_ceil(bw);
    let blocks_y = height.div_ceil(bh);
    to_usize(blocks_x)?
        .checked_mul(to_usize(blocks_y)?)
        .and_then(|n| n.checked_mul(16))
        .ok_or_else(|| Error::new("ASTC byte size overflow"))
}

fn decode_astc(
    data: &[u8],
    width: u32,
    height: u32,
    footprint: Footprint,
    out: &mut [u8],
) -> Result<(), Error> {
    let w = width as usize;
    astc_decode::astc_decode(data, width, height, footprint, |x, y, rgba| {
        if x < width && y < height {
            let idx = (y as usize * w + x as usize) * 4;
            out[idx..idx + 4].copy_from_slice(&rgba);
        }
    })
    .map_err(|e| Error::new(format!("ASTC decode error: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ue3::Export;

    fn mk_tex_pkg(format_name: &str, srgb: bool, is_normal: bool, mips: &[(u32, u32, &[u8])]) -> (Package, Vec<u8>) {
        // 0: None, 1: ByteProperty, 2: BoolProperty, 3: Format, 4: EPixelFormat, 5: <fmt>,
        // 6: SRGB, 7: CompressionSettings, 8: TextureCompressionSettings, 9: TC_Normalmap
        let names = vec![
            "None".into(),
            "ByteProperty".into(),
            "BoolProperty".into(),
            "Format".into(),
            "EPixelFormat".into(),
            format_name.into(),
            "SRGB".into(),
            "CompressionSettings".into(),
            "TextureCompressionSettings".into(),
            "TC_Normalmap".into(),
        ];
        let mut buf = Vec::new();
        buf.extend_from_slice(&0u32.to_le_bytes()); // NetIndex
        let pf = |b: &mut Vec<u8>, idx: i32| {
            b.extend_from_slice(&idx.to_le_bytes());
            b.extend_from_slice(&0i32.to_le_bytes());
        };
        // Format
        pf(&mut buf, 3);
        pf(&mut buf, 1);
        buf.extend_from_slice(&8i32.to_le_bytes());
        buf.extend_from_slice(&0i32.to_le_bytes());
        pf(&mut buf, 4);
        pf(&mut buf, 5);
        // SRGB
        pf(&mut buf, 6);
        pf(&mut buf, 2);
        buf.extend_from_slice(&0i32.to_le_bytes());
        buf.extend_from_slice(&0i32.to_le_bytes());
        buf.push(u8::from(srgb));
        if is_normal {
            pf(&mut buf, 7);
            pf(&mut buf, 1);
            buf.extend_from_slice(&8i32.to_le_bytes());
            buf.extend_from_slice(&0i32.to_le_bytes());
            pf(&mut buf, 8);
            pf(&mut buf, 9);
        }
        pf(&mut buf, 0); // None

        // SourceArt empty bulk data (16B)
        buf.extend_from_slice(&[0u8; 16]);
        // Mip count
        buf.extend_from_slice(&(mips.len() as u32).to_le_bytes());
        for &(w, h, data) in mips {
            let sz = data.len() as u32;
            buf.extend_from_slice(&0u32.to_le_bytes()); // flags = inline
            buf.extend_from_slice(&sz.to_le_bytes());
            buf.extend_from_slice(&sz.to_le_bytes());
            buf.extend_from_slice(&0u32.to_le_bytes());
            buf.extend_from_slice(data);
            buf.extend_from_slice(&(w as i32).to_le_bytes());
            buf.extend_from_slice(&(h as i32).to_le_bytes());
        }
        let exp = Export {
            class_index: 0,
            super_index: 0,
            outer_index: 0,
            name: "T_Test".into(),
            object_flags: 0,
            serial_size: buf.len() as i32,
            serial_offset: 0,
        };
        let pkg = Package {
            folder: "None".into(),
            package_flags: 0,
            engine_version: 7748,
            cooker_version: 56,
            total_header_size: 12,
            names,
            imports: vec![],
            exports: vec![exp],
        };
        (pkg, buf)
    }

    #[test]
    fn test_decode_bgra8_g8_v8u8_and_mip_selection() {
        // 4x4 mip + 2x2 mip in PF_A8R8G8B8 (BGRA byte order in memory)
        let mip0 = vec![0x10, 0x20, 0x30, 0xFF].repeat(16);
        let mip1 = vec![0x40, 0x50, 0x60, 0x80].repeat(4);
        let (pkg, buf) = mk_tex_pkg("PF_A8R8G8B8", true, false, &[(4, 4, &mip0), (2, 2, &mip1)]);
        // max_dim = 2 selects mip1
        let t = decode_texture2d(&pkg, &buf, 0, 2).unwrap();
        assert_eq!((t.width, t.height, t.srgb, t.is_normal_map), (2, 2, true, false));
        assert_eq!(&t.rgba8[0..4], &[0x60, 0x50, 0x40, 0x80]);

        // G8 grayscale
        let (pkg_g, buf_g) = mk_tex_pkg("PF_G8", false, false, &[(2, 2, &[10, 20, 30, 40])]);
        let tg = decode_texture2d(&pkg_g, &buf_g, 0, 64).unwrap();
        assert_eq!(&tg.rgba8[0..8], &[10, 10, 10, 255, 20, 20, 20, 255]);

        // V8U8 signed normal pair
        let (pkg_v, buf_v) = mk_tex_pkg("PF_V8U8", false, true, &[(1, 1, &[0u8, 0u8])]);
        let tv = decode_texture2d(&pkg_v, &buf_v, 0, 64).unwrap();
        assert!(tv.is_normal_map);
        assert_eq!(&tv.rgba8[0..4], &[128, 128, 255, 255]);
    }

    #[test]
    fn test_decode_astc_void_extent_and_non_multiple_dims() {
        // ASTC LDR void-extent constant color block:
        // bits 0..9 = 0x1FC (void extent), bit 9 = 0 (LDR), bits 10..12 = 3, coords all 1s,
        // bytes 8..16 = R16, G16, B16, A16 (little endian)
        let mut block = [0u8; 16];
        block[0] = 0xFC;
        block[1] = 0xFD;
        block[2..8].fill(0xFF);
        // R=0xFFFF, G=0x8000, B=0x0000, A=0xFFFF
        block[8..10].copy_from_slice(&0xFFFFu16.to_le_bytes());
        block[10..12].copy_from_slice(&0x8000u16.to_le_bytes());
        block[12..14].copy_from_slice(&0x0000u16.to_le_bytes());
        block[14..16].copy_from_slice(&0xFFFFu16.to_le_bytes());

        // Non-multiple of 8x8 and 6x6 (4x4 mip) must decode without panic!
        let (pkg8, buf8) = mk_tex_pkg("PF_ASTC_8x8", true, false, &[(4, 4, &block)]);
        let t8 = decode_texture2d(&pkg8, &buf8, 0, 512).unwrap();
        assert_eq!((t8.width, t8.height, t8.rgba8.len()), (4, 4, 4 * 4 * 4));
        assert_eq!(t8.rgba8[0], 255);
        assert!((t8.rgba8[1] as i32 - 128).abs() <= 1);
        assert_eq!(t8.rgba8[2], 0);
        assert_eq!(t8.rgba8[3], 255);

        let (pkg6, buf6) = mk_tex_pkg("PF_ASTC_6x6", false, true, &[(4, 4, &block)]);
        let t6 = decode_texture2d(&pkg6, &buf6, 0, 512).unwrap();
        assert_eq!((t6.width, t6.height, t6.rgba8.len()), (4, 4, 64));
        assert_eq!(t6.rgba8[0], 255);
    }

    #[test]
    fn test_reject_empty_mips_and_truncated_astc() {
        let (pkg_empty, buf_empty) = mk_tex_pkg("PF_ASTC_8x8", true, false, &[]);
        assert!(decode_texture2d(&pkg_empty, &buf_empty, 0, 512).is_err());

        // Truncated 8-byte ASTC block for 8x8 mip (needs 16 bytes) & oversized 4096x4096 truncated mip
        let (pkg_bad, buf_bad) = mk_tex_pkg("PF_ASTC_8x8", true, false, &[(8, 8, &[0u8; 8])]);
        assert!(decode_texture2d(&pkg_bad, &buf_bad, 0, 512).is_err());
        let (pkg_huge, buf_huge) = mk_tex_pkg("PF_A8R8G8B8", true, false, &[(4096, 4096, &[0u8; 8])]);
        assert!(decode_texture2d(&pkg_huge, &buf_huge, 0, 4096).is_err());

        // Malicious UE3 zlib bulk declaring chunk uncompressed size > total_uncomp must be rejected before inflate.
        let mut bomb = Vec::new();
        bomb.extend_from_slice(&UE3_PACKAGE_TAG.to_le_bytes());
        bomb.extend_from_slice(&131072u32.to_le_bytes());
        bomb.extend_from_slice(&4u32.to_le_bytes());
        bomb.extend_from_slice(&16u32.to_le_bytes()); // total_uncomp = 16
        bomb.extend_from_slice(&4u32.to_le_bytes()); // chunk csize = 4
        bomb.extend_from_slice(&u32::MAX.to_le_bytes()); // chunk usize_exp = 4 GiB!
        bomb.extend_from_slice(&[0u8; 4]);
        assert!(decompress_ue3_zlib_bulk(&bomb).is_err());
    }
}
